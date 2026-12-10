use crate::model::Settings;
use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

const FILE_NAME: &str = "passwords.json";

fn local_app_data() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

/// 现行默认位置：%LOCALAPPDATA%\FourFold\passwords.json
fn app_path() -> PathBuf {
    local_app_data().join("FourFold").join(FILE_NAME)
}

/// 旧版位置，仅用于读取迁移：%LOCALAPPDATA%\FourLayerExtractor\passwords.json
fn fallback_path() -> PathBuf {
    local_app_data().join("FourLayerExtractor").join(FILE_NAME)
}

/// 显式数据目录：启动器注入的 FOURFOLD_DATA 优先（U 盘 / 绿色版）。
fn data_root(base: &Path) -> PathBuf {
    std::env::var_os("FOURFOLD_DATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| base.to_path_buf())
}

pub(crate) fn parse(bytes: &[u8]) -> Result<Settings> {
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    let mut value: Value =
        serde_json::from_slice(bytes).context("密码库 JSON 格式错误；原文件已保留")?;
    let object = value
        .as_object_mut()
        .context("密码库根节点应为对象；原文件已保留")?;
    if object.get("Entries").is_some_and(Value::is_null) {
        object.insert("Entries".into(), Value::Array(vec![]));
    }
    for key in [
        "LastPasswords",
        "LastPresetNames",
        "LayerEngines",
        "LayerEnabled",
        "TempPath",
        "OutputPath",
        "DeleteOuter",
    ] {
        if object.get(key).is_some_and(Value::is_null) {
            object.remove(key);
        }
    }
    let defaults = Settings::default();
    if let Some(entries) = object.get_mut("Entries").and_then(Value::as_array_mut) {
        entries.retain(|entry| !entry.is_null());
        for entry in entries {
            if let Some(entry) = entry.as_object_mut() {
                if entry.get("Name").is_none_or(Value::is_null) {
                    entry.insert("Name".into(), Value::String(String::new()));
                }
                if entry.get("Password").is_none_or(Value::is_null) {
                    let password = defaults.entries.iter()
                        .find(|preset| Some(preset.name.as_str()) == entry["Name"].as_str())
                        .map(|preset| preset.password.clone()).unwrap_or_default();
                    entry.insert("Password".into(), Value::String(password));
                }
            }
        }
    }
    for key in ["LastPasswords", "LastPresetNames", "LayerEnabled", "LayerEngines"] {
        if object.get(key).is_some_and(|value| !value.is_array()) {
            bail!("密码库字段 {key} 应为数组；原文件已保留");
        }
    }
    let slot = |key: &str, index: usize| object.get(key)
        .and_then(Value::as_array).and_then(|items| items.get(index))
        .filter(|value| !value.is_null()).cloned();
    let names: Vec<Value> = (0..8).map(|i| slot("LastPresetNames", i)
        .unwrap_or_else(|| Value::from(defaults.last_preset_names[i].clone()))).collect();
    let mut entries: Vec<crate::model::PasswordEntry> = object.get("Entries")
        .map(|value| serde_json::from_value(value.clone()))
        .transpose().context("密码库预设字段类型错误；原文件已保留")?
        .unwrap_or_else(|| defaults.entries.clone());
    entries.retain(|entry| !entry.name.trim().is_empty());
    for preset in &defaults.entries {
        if !entries.iter().any(|entry| entry.name == preset.name) { entries.push(preset.clone()); }
    }
    let passwords: Vec<Value> = (0..8).map(|i| slot("LastPasswords", i).unwrap_or_else(|| {
        let selected = names[i].as_str();
        let entry = entries.iter().find(|entry| Some(entry.name.as_str()) == selected)
            .or_else(|| entries.iter().find(|entry| entry.name == defaults.last_preset_names[i]));
        Value::from(entry.map(|entry| entry.password.clone()).unwrap_or_default())
    })).collect();
    let enabled: Vec<Value> = (0..8).map(|i| slot("LayerEnabled", i)
        .unwrap_or_else(|| Value::from(defaults.layer_enabled[i]))).collect();
    let engines: Vec<Value> = (0..8).map(|i| {
        let value = slot("LayerEngines", i).unwrap_or_else(|| Value::from(0));
        value.as_i64().map(|number| Value::from(number.clamp(0, 3))).unwrap_or(value)
    }).collect();
    object.insert("LastPresetNames".into(), Value::Array(names));
    object.insert("LastPasswords".into(), Value::Array(passwords));
    object.insert("LayerEnabled".into(), Value::Array(enabled));
    object.insert("LayerEngines".into(), Value::Array(engines));
    let mut settings: Settings =
        serde_json::from_value(value).context("密码库字段类型错误；原文件已保留")?;
    settings.normalize();
    Ok(settings)
}

fn read(path: &Path) -> Result<Settings> {
    let bytes = fs::read(path).with_context(|| format!("读取密码库 {}", path.display()))?;
    parse(&bytes).with_context(|| format!("密码库 {} 未修改", path.display()))
}

fn writable(path: &Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    if fs::create_dir_all(parent).is_err() {
        return false;
    }
    if path.exists() && OpenOptions::new().write(true).open(path).is_err() {
        return false;
    }
    let probe = parent.join(format!(
        ".FourLayerExtractor-write-{}.tmp",
        uuid::Uuid::new_v4()
    ));
    match OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(file) => {
            drop(file);
            fs::remove_file(&probe).is_ok()
        }
        Err(_) => false,
    }
}

pub fn load(base: &Path) -> Result<(Settings, PathBuf)> {
    let root = data_root(base);
    let portable = root.join(FILE_NAME);
    let app = app_path();
    let legacy = fallback_path();
    fn existing(path: &Path) -> Result<Option<Settings>> {
        match fs::metadata(path) {
            Ok(metadata) if metadata.is_file() => read(path).map(Some),
            Ok(_) => bail!("密码库路径不是文件：{}", path.display()),
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) =>
            {
                Ok(None)
            }
            Err(error) => Err(error).with_context(|| format!("检查密码库 {}", path.display())),
        }
    }
    let mut settings = None;
    for candidate in [&portable, &app, &legacy] {
        if let Some(found) = existing(candidate)? {
            settings = Some(found);
            break;
        }
    }
    let target = if writable(&portable) { portable } else { app };
    Ok((settings.unwrap_or_default(), target))
}

fn write_atomic(settings: &Settings, path: &Path) -> Result<()> {
    if path.exists() {
        read(path).context("现有密码库校验失败，保存已停止")?;
    }
    let parent = path.parent().context("密码库路径缺少父目录")?;
    fs::create_dir_all(parent).with_context(|| format!("创建密码库目录 {}", parent.display()))?;
    let temp = parent.join(format!(".passwords-{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| -> Result<()> {
        let mut settings = settings.clone();
        settings.normalize();
        let json = serde_json::to_vec_pretty(&settings).context("序列化密码库")?;
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temp)
            .with_context(|| format!("创建密码库临时文件 {}", temp.display()))?;
        file.write_all(&json).context("写入密码库临时文件")?;
        file.sync_all().context("同步密码库临时文件")?;
        drop(file);
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            use windows_sys::Win32::Storage::FileSystem::{
                MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
            };
            let source: Vec<u16> = temp.as_os_str().encode_wide().chain(Some(0)).collect();
            let target: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
            if unsafe {
                MoveFileExW(
                    source.as_ptr(),
                    target.as_ptr(),
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                )
            } == 0
            {
                return Err(std::io::Error::last_os_error())
                    .with_context(|| format!("原子替换密码库 {}", path.display()));
            }
        }
        #[cfg(not(windows))]
        fs::rename(&temp, path).context("原子替换密码库")?;
        Ok(())
    })();
    let _ = fs::remove_file(&temp);
    result
}

pub fn save(settings: &Settings, path: &Path) -> Result<()> {
    // Validate before considering an IO fallback: corrupt data is never replaced.
    if path.exists() {
        read(path)?;
    }
    match write_atomic(settings, path) {
        Ok(()) => Ok(()),
        Err(error) => {
            let fallback = app_path();
            if fallback == path
                || !error
                    .chain()
                    .any(|e| e.downcast_ref::<std::io::Error>().is_some())
            {
                return Err(error);
            }
            write_atomic(settings, &fallback).with_context(|| {
                format!("主路径保存失败：{error:#}；备用路径 {}", fallback.display())
            })
        }
    }
}
