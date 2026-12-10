//! FourFold 单文件启动器。
//!
//! 默认：运行包解到 %TEMP%\FourFold-portable\<版本>，退出后删除。
//! 缓存模式：exe 同目录放 FourFold.ini 写 KeepRuntime=1，则解到
//! %LOCALAPPDATA%\FourFold\runtime\<版本> 并保留，下次启动跳过解压。
#![windows_subsystem = "windows"]

use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::Duration;

use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE,
};

const PAYLOAD: &[u8] = include_bytes!(env!("FOURFOLD_BUNDLE"));
const VERSION: &str = env!("FOURFOLD_BUNDLE_VERSION");
const EXE_NAME: &str = env!("FOURFOLD_BUNDLE_EXE");
const WINDOW_CLASS: &str = "FLUTTER_RUNNER_WIN32_WINDOW";
const READY_MARK: &str = ".fourfold-ready";

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn temp_root() -> PathBuf {
    std::env::temp_dir().join("FourFold-portable")
}

fn cache_root() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|base| {
        PathBuf::from(base)
            .join("FourFold")
            .join("runtime")
    })
}

fn config_file() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join("FourFold").join("passwords.json"))
}

fn keep_runtime(dir: &Path) -> bool {
    let Ok(text) = fs::read_to_string(dir.join("FourFold.ini")) else {
        return false;
    };
    for line in text.lines() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim().eq_ignore_ascii_case("KeepRuntime") {
            let value = value.trim().trim_matches('"').to_ascii_lowercase();
            return matches!(value.as_str(), "1" | "true" | "yes" | "on");
        }
    }
    false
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
        if entry.file_name().to_string_lossy() == VERSION {
            continue;
        }
        let _ = fs::remove_dir_all(entry.path());
    }
}

fn is_ready(dir: &Path) -> bool {
    let marked = fs::read_to_string(dir.join(READY_MARK))
        .map(|text| text.trim() == VERSION)
        .unwrap_or(false);
    marked && dir.join(EXE_NAME).is_file()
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

fn main() {
    if !acquire_single_instance() {
        focus_existing();
        return;
    }

    let temp = temp_root();
    clean_stale(&temp);

    let keep = keep_runtime(&exe_dir());
    let dir = match (keep, cache_root()) {
        (true, Some(root)) => {
            clean_stale(&root);
            root.join(VERSION)
        }
        _ => temp.join(VERSION),
    };

    if !(keep && is_ready(&dir)) {
        let _ = fs::remove_dir_all(&dir);
        if extract(&dir).is_err() {
            return;
        }
        let _ = fs::write(dir.join(READY_MARK), VERSION);
    }

    let exe = dir.join(EXE_NAME);
    if !exe.is_file() {
        return;
    }

    let config = config_file();
    if let Some(path) = &config {
        if path.is_file() {
            let _ = fs::copy(path, dir.join("passwords.json"));
        }
    }

    let _ = Command::new(&exe).current_dir(&dir).status();

    if let Some(path) = &config {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::copy(dir.join("passwords.json"), path);
    }

    if !keep {
        for _ in 0..15 {
            if fs::remove_dir_all(&dir).is_ok() {
                break;
            }
            sleep(Duration::from_millis(200));
        }
        let _ = fs::remove_dir(&temp);
    }
}
