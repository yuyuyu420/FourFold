//! FourFold 单文件启动器：把内置的发布包解到 LOCALAPPDATA 后启动真正的界面。
#![windows_subsystem = "windows"]

use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

const PAYLOAD: &[u8] = include_bytes!(env!("FOURFOLD_BUNDLE"));
const VERSION: &str = env!("FOURFOLD_BUNDLE_VERSION");
const EXE_NAME: &str = env!("FOURFOLD_BUNDLE_EXE");

fn target_dir() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join("FourFold").join("portable").join(VERSION))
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
            std::fs::create_dir_all(&path)?;
            continue;
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut file = std::fs::File::create(&path)?;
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
    let Some(dir) = target_dir() else { return };
    let exe = dir.join(EXE_NAME);
    if !exe.is_file() {
        let _ = extract(&dir);
    }
    if exe.is_file() {
        let _ = Command::new(&exe).current_dir(&dir).spawn();
    }
}
