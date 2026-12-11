//! FourFold 单文件启动器。
//!
//! 数据目录（passwords.json 与运行包缓存）按以下优先级解析：
//!   1. 环境变量 FOURFOLD_DATA
//!   2. exe 同目录 FourFold.ini 的 DataDir=exe|appdata|<绝对路径>
//!   3. exe 所在卷是移动磁盘（U 盘）→ 用 exe 目录
//!   4. 兜底 %LOCALAPPDATA%\FourFold
//!
//! 运行包：默认解到 %TEMP%\FourFold-portable\<版本> 并在退出后删除；
//! 缓存模式（KeepRuntime=1）解到 <数据目录>\runtime\<版本> 并保留。
#![windows_subsystem = "windows"]

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::Duration;

use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE,
};

const PAYLOAD: &[u8] = include_bytes!(env!("FOURFOLD_BUNDLE"));
const VERSION: &str = env!("FOURFOLD_BUNDLE_VERSION");
const EXE_NAME: &str = env!("FOURFOLD_BUNDLE_EXE");
const WINDOW_CLASS: &str = "FLUTTER_RUNNER_WIN32_WINDOW";
const READY_MARK: &str = ".fourfold-ready";
const CONFIG: &str = "passwords.json";

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn appdata_root() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|base| PathBuf::from(base).join("FourFold"))
}

fn temp_root() -> PathBuf {
    std::env::temp_dir().join("FourFold-portable")
}

fn ini_value(key: &str) -> Option<String> {
    let text = fs::read_to_string(exe_dir().join("FourFold.ini")).ok()?;
    for line in text.lines() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        if name.trim().eq_ignore_ascii_case(key) {
            let value = value.trim().trim_matches('"');
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn ini_flag(key: &str) -> bool {
    ini_value(key)
        .map(|value| matches!(value.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
        .unwrap_or(false)
}

fn writable(dir: &Path) -> bool {
    if fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(format!(".fourfold-write-{}.tmp", std::process::id()));
    match fs::OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn is_removable(dir: &Path) -> bool {
    let Some(first) = dir.components().next() else {
        return false;
    };
    let mut root = first.as_os_str().to_string_lossy().to_string();
    if !root.ends_with('\\') {
        root.push('\\');
    }
    let wide_root = wide(&root);
    // DRIVE_REMOVABLE = 2
    unsafe { GetDriveTypeW(wide_root.as_ptr()) == 2 }
}

fn data_dir() -> PathBuf {
    if let Some(explicit) = std::env::var_os("FOURFOLD_DATA") {
        if !explicit.is_empty() {
            return PathBuf::from(explicit);
        }
    }
    let exe = exe_dir();
    if let Some(choice) = ini_value("DataDir") {
        let lower = choice.to_ascii_lowercase();
        let want_exe = matches!(lower.as_str(), "exe" | "portable" | "auto");
        if matches!(lower.as_str(), "appdata" | "roaming" | "localappdata") {
            return appdata_root().unwrap_or(exe);
        }
        if want_exe {
            if writable(&exe) {
                return exe;
            }
            return appdata_root().unwrap_or(exe);
        }
        let custom = PathBuf::from(&choice);
        if writable(&custom) {
            return custom;
        }
        return appdata_root().unwrap_or(exe);
    }
    if is_removable(&exe) && writable(&exe) {
        return exe;
    }
    appdata_root().unwrap_or(exe)
}

fn acquire_single_instance() -> bool {
    let name = wide("Local\\FourFold-portable");
    unsafe {
        let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if handle.is_null() {
            return true;
        }
        GetLastError() != ERROR_ALREADY_EXISTS
    }
}

fn focus_existing() {
    let class = wide(WINDOW_CLASS);
    for _ in 0..60 {
        unsafe {
            let window = FindWindowW(class.as_ptr(), std::ptr::null());
            if !window.is_null() {
                ShowWindow(window, SW_RESTORE);
                SetForegroundWindow(window);
                return;
            }
        }
        sleep(Duration::from_millis(100));
    }
}

fn clean_stale(root: &Path) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name == VERSION {
            continue;
        }
        let path = entry.path();
        let trash = root.join(format!(".trash-{name}"));
        let _ = fs::remove_dir_all(&trash);
        // 改名成功说明没有进程占着它；改名失败通常意味着旧实例还在用，跳过。
        if fs::rename(&path, &trash).is_err() {
            continue;
        }
        for _ in 0..5 {
            if fs::remove_dir_all(&trash).is_ok() {
                break;
            }
            sleep(Duration::from_millis(80));
        }
    }
}

fn runtime_marker(version: &str, payload: &[u8]) -> String {
    let mut hasher = DefaultHasher::new();
    payload.hash(&mut hasher);
    format!("{version}:{:016x}", hasher.finish())
}

fn cache_is_ready(marker: Option<&str>, expected: &str, executable_exists: bool) -> bool {
    marker.map(str::trim) == Some(expected) && executable_exists
}

fn is_ready(dir: &Path, expected: &str) -> bool {
    let marker = fs::read_to_string(dir.join(READY_MARK)).ok();
    cache_is_ready(marker.as_deref(), expected, dir.join(EXE_NAME).is_file())
}

fn extract(dest: &Path) -> std::io::Result<()> {
    let mut archive = zip::ZipArchive::new(Cursor::new(PAYLOAD))
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let mut buffer = vec![0u8; 256 * 1024];
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let Some(rel) = entry.enclosed_name() else {
            continue;
        };
        let path = dest.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&path)?;
            continue;
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = fs::File::create(&path)?;
        loop {
            let read = entry.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            file.write_all(&buffer[..read])?;
        }
    }
    Ok(())
}

/// 首次迁移：目标没有配置、但 %LOCALAPPDATA% 里有一份旧配置时搬过去。
fn migrate_config(target: &Path) {
    if target.join(CONFIG).is_file() {
        return;
    }
    let Some(root) = appdata_root() else {
        return;
    };
    if root == target {
        return;
    }
    let source = root.join(CONFIG);
    if source.is_file() {
        let _ = fs::create_dir_all(target);
        let _ = fs::copy(&source, target.join(CONFIG));
    }
}

fn main() {
    if !acquire_single_instance() {
        focus_existing();
        return;
    }

    let data = data_dir();
    let keep = ini_flag("KeepRuntime");
    let cache_ok = keep && writable(&data);

    let runtime_root = if cache_ok {
        data.join("runtime")
    } else {
        temp_root()
    };
    clean_stale(&runtime_root);
    let dir = runtime_root.join(VERSION);

    let marker = runtime_marker(VERSION, PAYLOAD);
    if !(cache_ok && is_ready(&dir, &marker)) {
        let _ = fs::remove_dir_all(&dir);
        if extract(&dir).is_err() {
            return;
        }
        let _ = fs::write(dir.join(READY_MARK), &marker);
    }

    let exe = dir.join(EXE_NAME);
    if !exe.is_file() {
        return;
    }

    migrate_config(&data);
    if data != dir {
        let source = data.join(CONFIG);
        if source.is_file() {
            let _ = fs::copy(&source, dir.join(CONFIG));
        }
    }

    let _ = Command::new(&exe)
        .current_dir(&dir)
        .env("FOURFOLD_DATA", &data)
        .status();

    if !cache_ok {
        for _ in 0..15 {
            if fs::remove_dir_all(&dir).is_ok() {
                break;
            }
            sleep(Duration::from_millis(200));
        }
        let _ = fs::remove_dir(&temp_root());
    }
}

#[cfg(test)]
mod tests {
    use super::{cache_is_ready, runtime_marker};

    const VERSION: &str = "2.4.6";
    const PAYLOAD: &[u8] = b"runtime build A";

    #[test]
    fn legacy_version_only_marker_requires_refresh() {
        let expected = runtime_marker(VERSION, PAYLOAD);
        assert!(!cache_is_ready(Some(VERSION), &expected, true));
    }

    #[test]
    fn same_version_changed_payload_requires_refresh() {
        let cached = runtime_marker(VERSION, PAYLOAD);
        let expected = runtime_marker(VERSION, b"runtime build B");
        assert!(!cache_is_ready(Some(&cached), &expected, true));
    }

    #[test]
    fn matching_version_and_payload_reuses_runtime() {
        let cached = runtime_marker(VERSION, PAYLOAD);
        let expected = runtime_marker(VERSION, PAYLOAD);
        assert!(cache_is_ready(Some(&cached), &expected, true));
        assert!(cache_is_ready(
            Some(&format!("{cached}\r\n")),
            &expected,
            true
        ));
    }

    #[test]
    fn matching_marker_without_executable_requires_refresh() {
        let expected = runtime_marker(VERSION, PAYLOAD);
        assert!(!cache_is_ready(Some(&expected), &expected, false));
    }

    #[test]
    fn different_version_requires_refresh() {
        let cached = runtime_marker("2.4.4", PAYLOAD);
        let expected = runtime_marker(VERSION, PAYLOAD);
        assert!(!cache_is_ready(Some(&cached), &expected, true));
    }

    #[test]
    fn missing_marker_requires_refresh() {
        let expected = runtime_marker(VERSION, PAYLOAD);
        assert!(!cache_is_ready(None, &expected, true));
    }
}
