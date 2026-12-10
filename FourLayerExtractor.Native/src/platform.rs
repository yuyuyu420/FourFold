use anyhow::{anyhow, bail, ensure, Context, Result};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ffi::OsStr,
    fs,
    mem::{size_of, zeroed},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Security::*,
    Storage::FileSystem::GetLogicalDrives,
    System::{Diagnostics::ToolHelp::*, Threading::*},
    UI::{Input::KeyboardAndMouse::IsWindowEnabled, Shell::*, WindowsAndMessaging::*},
};

pub const IMDISK_DOWNLOAD_URL: &str = "https://sourceforge.net/projects/imdisk-toolkit/files/";
static DISK_GATE: Mutex<()> = Mutex::new(());
fn wide(value: impl AsRef<OsStr>) -> Vec<u16> {
    value.as_ref().encode_wide().chain(Some(0)).collect()
}

pub fn find_imdisk() -> Option<PathBuf> {
    let mut paths = Vec::new();
    for variable in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(root) = std::env::var_os(variable) {
            paths.push(PathBuf::from(root).join("ImDisk Toolkit/imdisk.exe"));
        }
    }
    if let Some(root) = std::env::var_os("SystemRoot") {
        paths.push(PathBuf::from(&root).join("System32/imdisk.exe"));
        paths.push(PathBuf::from(root).join("Sysnative/imdisk.exe"));
    }
    if let Some(path) = std::env::var_os("PATH") {
        paths.extend(std::env::split_paths(&path).map(|p| p.join("imdisk.exe")));
    }
    paths.into_iter().find(|p| p.is_file())
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

pub fn is_elevated() -> bool {
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let token = Handle(token);
        let mut elevation: TOKEN_ELEVATION = zeroed();
        let mut returned = 0;
        GetTokenInformation(
            token.0,
            TokenElevation,
            &mut elevation as *mut _ as _,
            size_of::<TOKEN_ELEVATION>() as _,
            &mut returned,
        ) != 0
            && elevation.TokenIsElevated != 0
    }
}

pub fn open_url(url: &str) -> Result<()> {
    ensure!(
        (url.starts_with("https://") || url.starts_with("http://")) && !url.contains('\0'),
        "下载地址格式无效"
    );
    let operation = wide("open");
    let target = wide(url);
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            operation.as_ptr(),
            target.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    ensure!(
        result as isize > 32,
        "打开下载页失败：ShellExecute={}",
        result as isize
    );
    Ok(())
}

pub fn open_path(path: &Path) -> Result<()> {
    let target = wide(path);
    ensure!(
        !path.as_os_str().is_empty() && !target[..target.len() - 1].contains(&0),
        "本地目录路径无效：{}", path.display()
    );
    let metadata = fs::metadata(path)
        .with_context(|| format!("读取本地目录失败：{}", path.display()))?;
    ensure!(metadata.is_dir(), "路径不是目录：{}", path.display());
    let absolute = std::path::absolute(path)
        .with_context(|| format!("解析本地目录失败：{}", path.display()))?;
    let target = wide(&absolute);
    let operation = wide("open");
    unsafe {
        let mut info: SHELLEXECUTEINFOW = zeroed();
        info.cbSize = size_of::<SHELLEXECUTEINFOW>() as _;
        info.fMask = SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC;
        info.lpVerb = operation.as_ptr();
        info.lpFile = target.as_ptr();
        info.nShow = SW_SHOWNORMAL;
        if ShellExecuteExW(&mut info) == 0 {
            return Err(std::io::Error::last_os_error())
                .with_context(|| format!("打开本地目录失败：{}", absolute.display()));
        }
    }
    Ok(())
}

fn execute_imdisk(executable: &Path, arguments: &str) -> Result<()> {
    let file = wide(executable);
    let parameters = wide(arguments);
    let verb = wide(if is_elevated() { "open" } else { "runas" });
    unsafe {
        let mut info: SHELLEXECUTEINFOW = zeroed();
        info.cbSize = size_of::<SHELLEXECUTEINFOW>() as _;
        info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = parameters.as_ptr();
        info.nShow = SW_HIDE;
        if ShellExecuteExW(&mut info) == 0 {
            return Err(std::io::Error::last_os_error()).context("启动 ImDisk / UAC 失败");
        }
        ensure!(!info.hProcess.is_null(), "ImDisk 未返回进程句柄");
        let process = Handle(info.hProcess);
        ensure!(
            WaitForSingleObject(process.0, INFINITE) == WAIT_OBJECT_0,
            "等待 ImDisk 失败：{}",
            std::io::Error::last_os_error()
        );
        let mut code = 0;
        if GetExitCodeProcess(process.0, &mut code) == 0 {
            return Err(std::io::Error::last_os_error()).context("读取 ImDisk 退出码失败");
        }
        ensure!(code == 0, "ImDisk 退出码 {code}");
    }
    Ok(())
}

fn valid_drive(drive: &str) -> Result<String> {
    let bytes = drive.as_bytes();
    ensure!(
        bytes.len() == 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic(),
        "盘符格式应为 Z:"
    );
    let letter = (bytes[0] as char).to_ascii_uppercase();
    ensure!(('D'..='Z').contains(&letter), "RAM 盘请选择 D: 至 Z:");
    Ok(format!("{letter}:"))
}

pub fn create_ram_disk(size_mb: u32, letter: Option<char>) -> Result<String> {
    ensure!(
        (128..=262144).contains(&size_mb),
        "RAM 盘大小应为 128 至 262144 MB"
    );
    let _guard = DISK_GATE.lock().map_err(|_| anyhow!("RAM 盘操作锁异常"))?;
    let executable = find_imdisk().context("未找到 imdisk.exe，请单独安装 ImDisk Toolkit")?;
    let used = unsafe { GetLogicalDrives() };
    ensure!(
        used != 0,
        "读取已用盘符失败：{}",
        std::io::Error::last_os_error()
    );
    let letter = match letter {
        Some(c) => c.to_ascii_uppercase(),
        None => ('D'..='Z')
            .rev()
            .find(|c| used & (1u32 << (*c as u8 - b'A')) == 0)
            .context("没有空闲盘符")?,
    };
    let drive = valid_drive(&format!("{letter}:"))?;
    ensure!(
        used & (1u32 << (letter as u8 - b'A')) == 0,
        "盘符 {drive} 已被占用"
    );
    execute_imdisk(
        &executable,
        &format!("-a -t vm -s {size_mb}M -m {drive} -p \"/fs:ntfs /q /y /v:FourLayerRAM\""),
    )?;
    let root = PathBuf::from(format!("{drive}\\"));
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if fs::read_dir(&root).is_ok() {
            return Ok(drive);
        }
        thread::sleep(Duration::from_millis(250));
    }
    let rollback = execute_imdisk(&executable, &format!("-D -m {drive}"));
    bail!(
        "RAM 盘 {drive} 未就绪；回收结果：{}",
        rollback
            .map(|_| "完成".to_string())
            .unwrap_or_else(|e| format!("{e:#}"))
    )
}

pub fn release_ram_disk(drive: &str) -> Result<()> {
    let drive = valid_drive(drive)?;
    let _guard = DISK_GATE.lock().map_err(|_| anyhow!("RAM 盘操作锁异常"))?;
    let executable = find_imdisk().context("未找到 imdisk.exe")?;
    let output = std::process::Command::new(&executable)
        .args(["-l", "-m", &drive])
        .output()
        .context("查询 ImDisk 设备失败")?;
    ensure!(
        output.status.success(),
        "{drive} 未被识别为 ImDisk 设备，查询退出码 {:?}",
        output.status.code()
    );
    execute_imdisk(&executable, &format!("-D -m {drive}"))?;
    let deadline = Instant::now() + Duration::from_secs(10);
    let mask = 1u32 << (drive.as_bytes()[0] - b'A');
    while Instant::now() < deadline {
        if unsafe { GetLogicalDrives() } & mask == 0 {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(250));
    }
    bail!("RAM 盘 {drive} 的盘符仍存在")
}

struct Member {
    handle: Handle,
    created: u64,
    reported: bool,
}
fn ticks(time: FILETIME) -> u64 {
    ((time.dwHighDateTime as u64) << 32) | time.dwLowDateTime as u64
}
fn process_times(handle: HANDLE) -> Result<(u64, u64)> {
    unsafe {
        let (mut created, mut exited, mut kernel, mut user) =
            (zeroed(), zeroed(), zeroed(), zeroed());
        if GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) == 0 {
            return Err(std::io::Error::last_os_error()).context("读取解压进程时间失败");
        }
        Ok((ticks(created), ticks(exited)))
    }
}

pub(crate) struct ProcessFamily {
    members: BTreeMap<u32, Member>,
}
impl ProcessFamily {
    pub(crate) fn new(pid: u32, root: HANDLE) -> Result<Self> {
        unsafe {
            let mut duplicate = null_mut();
            if DuplicateHandle(
                GetCurrentProcess(),
                root,
                GetCurrentProcess(),
                &mut duplicate,
                0,
                0,
                DUPLICATE_SAME_ACCESS,
            ) == 0
            {
                return Err(std::io::Error::last_os_error()).context("保存解压进程句柄失败");
            }
            let handle = Handle(duplicate);
            let created = process_times(handle.0)?.0;
            Ok(Self {
                members: BTreeMap::from([(
                    pid,
                    Member {
                        handle,
                        created,
                        reported: false,
                    },
                )]),
            })
        }
    }
    pub(crate) fn refresh(&mut self) -> Result<()> {
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snapshot == INVALID_HANDLE_VALUE {
                return Err(std::io::Error::last_os_error()).context("枚举解压子进程失败");
            }
            let snapshot = Handle(snapshot);
            let mut entry: PROCESSENTRY32W = zeroed();
            entry.dwSize = size_of::<PROCESSENTRY32W>() as _;
            let mut pending = Vec::new();
            if Process32FirstW(snapshot.0, &mut entry) != 0 {
                loop {
                    pending.push((entry.th32ProcessID, entry.th32ParentProcessID));
                    if Process32NextW(snapshot.0, &mut entry) == 0 {
                        break;
                    }
                }
            }
            loop {
                let mut added = false;
                for &(pid, parent) in &pending {
                    if self.members.contains_key(&pid) {
                        continue;
                    }
                    let Some(owner) = self.members.get(&parent) else {
                        continue;
                    };
                    let handle = OpenProcess(
                        PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE,
                        0,
                        pid,
                    );
                    if handle.is_null() {
                        continue;
                    }
                    let handle = Handle(handle);
                    let Ok((created, _)) = process_times(handle.0) else {
                        continue;
                    };
                    let (_, parent_exit) = process_times(owner.handle.0)?;
                    if created < owner.created || (parent_exit != 0 && created > parent_exit) {
                        continue;
                    }
                    self.members.insert(
                        pid,
                        Member {
                            handle,
                            created,
                            reported: false,
                        },
                    );
                    added = true;
                }
                if !added {
                    break;
                }
            }
        }
        Ok(())
    }
    pub(crate) fn io_counts(&self) -> Option<(u64, u64)> {
        let mut read = 0u64;
        let mut written = 0u64;
        for member in self.members.values() {
            let mut counters: IO_COUNTERS = unsafe { zeroed() };
            if unsafe { GetProcessIoCounters(member.handle.0, &mut counters) } == 0 {
                return None;
            }
            read = read.saturating_add(counters.ReadTransferCount);
            written = written.saturating_add(counters.WriteTransferCount);
        }
        Some((read, written))
    }
    pub(crate) fn live_pids(&self) -> HashSet<u32> {
        self.members
            .iter()
            .filter_map(|(&pid, p)| {
                (unsafe { WaitForSingleObject(p.handle.0, 0) } == WAIT_TIMEOUT).then_some(pid)
            })
            .collect()
    }
    pub(crate) fn completed(&mut self) -> Vec<(u32, u32)> {
        let mut completed = Vec::new();
        for (&pid, member) in &mut self.members {
            if member.reported
                || unsafe { WaitForSingleObject(member.handle.0, 0) } != WAIT_OBJECT_0
            {
                continue;
            }
            let mut code = 0;
            if unsafe { GetExitCodeProcess(member.handle.0, &mut code) } != 0 {
                completed.push((pid, code));
                member.reported = true;
            }
        }
        completed
    }
    pub(crate) fn terminate(&mut self) {
        let _ = self.refresh();
        for member in self.members.values().rev() {
            unsafe {
                if WaitForSingleObject(member.handle.0, 0) == WAIT_TIMEOUT {
                    TerminateProcess(member.handle.0, 1);
                }
            }
        }
        for member in self.members.values() {
            unsafe {
                WaitForSingleObject(member.handle.0, 5000);
            }
        }
    }
}
impl Drop for ProcessFamily {
    fn drop(&mut self) {
        self.terminate();
    }
}

#[derive(Default)]
pub(crate) struct PasswordWindows {
    submitted: HashMap<(isize, isize), Instant>,
    pub(crate) injections: usize,
}
struct Windows {
    handles: Vec<HWND>,
    pids: Option<HashSet<u32>>,
}
unsafe extern "system" fn collect_window(window: HWND, context: LPARAM) -> BOOL {
    let data = &mut *(context as *mut Windows);
    if IsWindowVisible(window) == 0 || IsWindowEnabled(window) == 0 {
        return 1;
    }
    if let Some(pids) = &data.pids {
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
        if !pids.contains(&pid) {
            return 1;
        }
    }
    data.handles.push(window);
    1
}
fn window_text(window: HWND, class: bool) -> String {
    let mut text = [0u16; 1024];
    let length = unsafe {
        if class {
            GetClassNameW(window, text.as_mut_ptr(), text.len() as _)
        } else {
            GetWindowTextW(window, text.as_mut_ptr(), text.len() as _)
        }
    };
    String::from_utf16_lossy(&text[..length.max(0) as usize])
}
fn message(window: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<usize> {
    let mut value = 0;
    (unsafe {
        SendMessageTimeoutW(
            window,
            msg,
            wparam,
            lparam,
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            1000,
            &mut value,
        )
    } != 0)
        .then_some(value)
}
impl PasswordWindows {
    pub(crate) fn step(&mut self, pids: &HashSet<u32>, password: &str) -> Result<()> {
        let mut windows = Windows {
            handles: Vec::new(),
            pids: Some(pids.clone()),
        };
        unsafe {
            EnumWindows(Some(collect_window), &mut windows as *mut _ as _);
        }
        let mut observed = HashSet::new();
        for dialog in windows.handles {
            let mut children = Windows {
                handles: Vec::new(),
                pids: None,
            };
            unsafe {
                EnumChildWindows(dialog, Some(collect_window), &mut children as *mut _ as _);
            }
            let title = window_text(dialog, false).to_lowercase();
            let hinted = [
                "password",
                "passphrase",
                "passwd",
                "encrypted",
                "unreadable",
                "protected",
                "密码",
                "口令",
                "加密",
            ]
            .iter()
            .any(|h| title.contains(h));
            let edits: Vec<_> = children
                .handles
                .iter()
                .copied()
                .filter(|h| window_text(*h, true).to_lowercase().contains("edit"))
                .collect();
            let edit = edits.iter().copied().find(|h| unsafe { GetWindowLongW(*h, GWL_STYLE) } & 0x20 != 0 || message(*h, 0x00d2, 0, 0).unwrap_or(0) != 0).or_else(|| hinted.then(|| edits.first().copied()).flatten());
            if let Some(edit) = edit {
                let key = (dialog as isize, edit as isize);
                observed.insert(key);
                if let Some(submitted) = self.submitted.get(&key) {
                    ensure!(
                        submitted.elapsed() < Duration::from_secs(8),
                        "PEA 密码窗口提交后未关闭"
                    );
                    continue;
                }
                ensure!(self.injections < 24, "PEA 密码窗口重复出现超过预期次数");
                let text = wide(password);
                message(edit, 0x00b1, 0, -1);
                ensure!(
                    message(edit, WM_SETTEXT, 0, text.as_ptr() as _).is_some(),
                    "填写 PEA 密码窗口超时"
                );
                ensure!(
                    message(edit, WM_GETTEXTLENGTH, 0, 0).unwrap_or(0) == text.len() - 1,
                    "PEA 密码窗口未接受完整文本"
                );
                let mut buttons: Vec<(HWND, RECT, String)> = children
                    .handles
                    .iter()
                    .copied()
                    .filter_map(|h| {
                        if !window_text(h, true).to_lowercase().contains("button") {
                            return None;
                        }
                        let mut rect: RECT = unsafe { zeroed() };
                        (unsafe { GetWindowRect(h, &mut rect) } != 0)
                            .then(|| (h, rect, window_text(h, false).trim().to_lowercase()))
                    })
                    .collect();
                let explicit = buttons
                    .iter()
                    .find(|b| {
                        ["ok", "&ok", "确定", "解压", "extract", "retry", "重试"]
                            .contains(&b.2.as_str())
                    })
                    .map(|b| b.0);
                buttons.retain(|b| b.2.is_empty());
                buttons.sort_by_key(|b| (-(b.1.right as i64), -(b.1.top as i64)));
                let blank = buttons.first().and_then(|rightmost| {
                    buttons
                        .iter()
                        .filter(|b| (b.1.top - rightmost.1.top).abs() <= 4)
                        .min_by_key(|b| b.1.left)
                        .map(|b| b.0)
                });
                if let Some(button) = explicit.or(blank) {
                    unsafe {
                        PostMessageW(button, 0x00f5, 0, 0);
                    }
                } else {
                    unsafe {
                        PostMessageW(edit, WM_KEYDOWN, 13, 0x001c0001);
                        PostMessageW(edit, WM_KEYUP, 13, 0xc01c0001u32 as isize);
                    }
                }
                self.submitted.insert(key, Instant::now());
                self.injections += 1;
            } else if ["error", "错误", "wrong password", "decryption failed"]
                .iter()
                .any(|h| title.contains(h))
            {
                let detail = children
                    .handles
                    .iter()
                    .filter(|h| !window_text(**h, true).to_lowercase().contains("edit"))
                    .map(|h| window_text(*h, false))
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
                bail!("PEA 错误窗口：{title} {detail}");
            }
        }
        self.submitted.retain(|key, _| observed.contains(key));
        Ok(())
    }
}

pub(crate) struct EngineCacheLock(Handle);
impl EngineCacheLock {
    pub(crate) fn acquire(base: &Path) -> Result<Self> {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        base.to_string_lossy().to_lowercase().hash(&mut hash);
        let name = wide(format!(
            "Local\\FourLayerExtractor-engine-{:016x}",
            hash.finish()
        ));
        unsafe {
            let handle = CreateMutexW(null(), 0, name.as_ptr());
            if handle.is_null() {
                return Err(std::io::Error::last_os_error()).context("创建引擎缓存互斥体失败");
            }
            let lock = Self(Handle(handle));
            let result = WaitForSingleObject(lock.0 .0, INFINITE);
            ensure!(
                result == WAIT_OBJECT_0 || result == WAIT_ABANDONED,
                "等待引擎缓存锁失败：{}",
                std::io::Error::last_os_error()
            );
            Ok(lock)
        }
    }
}
impl Drop for EngineCacheLock {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.0 .0);
        }
    }
}
