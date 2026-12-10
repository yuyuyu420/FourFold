//! FourFold 单文件启动器：运行包只在临时目录短暂展开，退出后自动清理。
#![windows_subsystem = "windows"]

use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::Duration;

const PAYLOAD: &[u8] = include_bytes!(env!("FOURFOLD_BUNDLE"));
const VERSION: &str = env!("FOURFOLD_BUNDLE_VERSION");
const EXE_NAME: &str = env!("FOURFOLD_BUNDLE_EXE");

fn work_dir() -> PathBuf {
    std::env::temp_dir().join("FourFold-portable").join(VERSION)
}

fn config_file() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join("FourFold").join("passwords.json"))
}

fn extract(dest: &Path) -> std::io::Result<()> {
    let mut archive = zip::ZipArchive::new(Cursor::new(PAYLOAD))
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let Some(rel) = entry.enclosed_name() else { continue };
        let path = dest.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&path)?;
            continue;
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = fs::File::create(&path)?;
        let mut buffer = [0u8; 64 * 1024];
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
    let dir = work_dir();
    let _ = fs::remove_dir_all(&dir);
    if extract(&dir).is_err() {
        return;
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
    for _ in 0..15 {
        if fs::remove_dir_all(&dir).is_ok() {
            break;
        }
        sleep(Duration::from_millis(200));
    }
}
