use fourlayer_native::{
    model::{PasswordEntry, Settings},
    vault,
};
use std::{fs, path::PathBuf, sync::Mutex};

static ENVIRONMENT: Mutex<()> = Mutex::new(());
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "fourlayer-ui-cases-四层😀-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn csharp_pascal_case_vault_roundtrips_unicode_and_normalizes_arrays() {
    let scratch = Scratch::new();
    let path = scratch.0.join("passwords.json");
    fs::write(&path, r#"{"Entries":[{"Name":"测试 项😀","Password":"密码🔒"},null,{"Name":" ","Password":"unused"}],"LastPasswords":["中文",null],"LastPresetNames":[null,"测试 项😀"],"LayerEngines":[-2,1,999],"LayerEnabled":[false,true],"RamDiskSizeMb":0,"TempPath":null,"Parallelism":99}"#).unwrap();
    let (settings, active) = vault::load(&scratch.0).unwrap();
    assert_eq!(active, path);
    assert_eq!(settings.entries.len(), 3);
    assert_eq!(settings.entries[0].password, "密码🔒");
    assert_eq!(settings.last_passwords.len(), 8);
    assert_eq!(settings.last_passwords[0], "中文");
    assert_eq!(settings.last_passwords[1], "密码🔒");
    assert_eq!(settings.last_passwords[2], "爱坤");
    assert_eq!(&settings.layer_engines[..3], &[0, 1, 3]);
    assert!(!settings.layer_enabled[0]);
    assert!(settings.layer_enabled[2]);
    assert_eq!(settings.parallelism, 2);
    assert_eq!(settings.ram_disk_size_mb, 4096);
    vault::save(&settings, &active).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&fs::read(&active).unwrap()).unwrap();
    assert!(json.get("LastPasswords").is_some());
    assert!(json.get("last_passwords").is_none());
    assert_eq!(json["Entries"][0]["Password"], "密码🔒");
    let (restored, _) = vault::load(&scratch.0).unwrap();
    assert_eq!(restored.last_passwords, settings.last_passwords);
    assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 1);
}

#[test]
fn utf8_bom_and_nullable_legacy_arrays_are_accepted() {
    let scratch = Scratch::new();
    let mut json = vec![0xef, 0xbb, 0xbf];
    json.extend_from_slice(br#"{"Entries":null,"LastPasswords":null,"LastPresetNames":null,"LayerEngines":null,"LayerEnabled":null}"#);
    fs::write(scratch.0.join("passwords.json"), json).unwrap();
    let (settings, _) = vault::load(&scratch.0).unwrap();
    assert_eq!(settings.entries.iter().map(|entry| entry.name.as_str()).collect::<Vec<_>>(), vec!["爱坤", "ikun"]);
    assert_eq!(settings.last_passwords.len(), 8);
    assert_eq!(settings.layer_enabled, Settings::default().layer_enabled);
}

#[test]
fn malformed_vault_is_never_silently_replaced_on_load_or_save() {
    let scratch = Scratch::new();
    let path = scratch.0.join("passwords.json");
    for bytes in [
        b"{broken".as_slice(),
        b"null",
        br#"{"LastPasswords":42}"#,
        b"",
    ] {
        fs::write(&path, bytes).unwrap();
        assert!(vault::load(&scratch.0).is_err());
        assert!(vault::save(&Settings::default(), &path).is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
    assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 1);
}

#[test]
fn successful_atomic_updates_keep_pascal_case_and_no_staging_files() {
    let scratch = Scratch::new();
    let path = scratch.0.join("passwords.json");
    let mut settings = Settings::default();
    vault::save(&settings, &path).unwrap();
    settings.entries.push(PasswordEntry {
        name: "新增".into(),
        password: "P@ss中文😀".into(),
    });
    settings.parallelism = 4;
    settings.use_ram_disk = true;
    settings.temp_path = "R:\\工作目录".into();
    settings.output_path = "D:\\解压 输出😀".into();
    settings.delete_outer = true;
    vault::save(&settings, &path).unwrap();
    let (loaded, _) = vault::load(&scratch.0).unwrap();
    assert_eq!(loaded.entries.last().unwrap().name, "新增");
    assert_eq!(loaded.parallelism, 4);
    assert!(loaded.use_ram_disk);
    assert_eq!(loaded.temp_path, "R:\\工作目录");
    assert_eq!(loaded.output_path, "D:\\解压 输出😀");
    assert!(loaded.delete_outer);
    assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 1);
}

#[test]
fn full_legacy_schema_preserves_password_codepoints_and_user_choices() {
    let scratch = Scratch::new();
    let path = scratch.0.join("passwords.json");
    // Keep spaces and decomposed Unicode: crypto consumes the exact password codepoints.
    let password = "  e\u{301} 密码🔒\t ";
    let legacy = serde_json::json!({
        "Entries": [{"Name": "组合字符 😀", "Password": password}],
        "LastPasswords": [password, "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "discard"],
        "LastPresetNames": ["组合字符 😀", "", "", "", "", "", "", "末层"],
        "LayerEngines": [0, 1, 2, 3, 3, 2, 1, 0, 1],
        "LayerEnabled": [false, true, false, true, false, true, false, true, false],
        "UseRamDisk": true,
        "RamDiskSizeMb": 8192,
        "TempPath": "R:\\临时 目录😀",
        "PeaZipForm": 17,
        "Parallelism": 4
    });
    fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
    let (settings, active) = vault::load(&scratch.0).unwrap();
    assert_eq!(settings.entries[0].password, password);
    assert_eq!(settings.last_passwords[0], password);
    assert_eq!(settings.last_passwords.len(), 8);
    assert_eq!(settings.last_passwords[7], "eighth");
    assert_eq!(settings.last_preset_names[7], "末层");
    assert_eq!(settings.layer_engines, [0, 1, 2, 3, 3, 2, 1, 0]);
    assert_eq!(settings.layer_enabled, [false, true, false, true, false, true, false, true]);
    assert!(settings.use_ram_disk);
    assert_eq!(settings.ram_disk_size_mb, 8192);
    assert_eq!(settings.pea_zip_form, 17);
    // 旧版密码库没有该字段时保持原行为：按第三层归档名新建文件夹。
    assert!(settings.folder_per_archive);
    vault::save(&settings, &active).unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&active).unwrap()).unwrap();
    assert_eq!(saved, serde_json::to_value(&settings).unwrap());
    assert_eq!(saved["Entries"][0]["Password"], password);
    assert_eq!(saved["LastPasswords"][0], password);
    assert_eq!(saved["TempPath"], "R:\\临时 目录😀");
    assert_eq!(saved["Parallelism"], 4);
    assert_eq!(saved["FolderPerArchive"], true);
    assert_eq!(saved["OutputPath"], "");
    assert_eq!(saved["DeleteOuter"], false);
    assert_eq!(saved.as_object().unwrap().len(), 13);
    assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 1);
}


#[test]
fn builtin_presets_and_original_four_layer_defaults_are_ready_without_config() {
    let settings = Settings::default();
    assert_eq!(&settings.last_passwords[..4], &["ikun", "爱坤", "爱坤", "ikun"]);
    assert_eq!(&settings.last_preset_names[..4], &["ikun", "爱坤", "爱坤", "ikun"]);
    assert_eq!(settings.layer_enabled, [true, true, true, true, false, false, false, false]);
    for name in ["爱坤", "ikun"] {
        let matches: Vec<_> = settings.entries.iter().filter(|entry| entry.name == name).collect();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].password, name);
    }
}

#[test]
fn missing_builtin_presets_are_restored_without_overwriting_custom_data() {
    let mut settings: Settings = serde_json::from_value(serde_json::json!({
        "Entries": [
            {"Name":"personal preset", "Password":"custom value"},
            {"Name":"ikun", "Password":"user edited builtin"}
        ],
        "LastPasswords": ["custom layer", ""],
        "LastPresetNames": ["personal preset", ""],
        "LayerEnabled": [false, true]
    })).unwrap();
    settings.normalize();
    settings.normalize();
    assert_eq!(settings.entries.len(), 3);
    assert_eq!(settings.entries[0].password, "custom value");
    assert_eq!(settings.entries[1].password, "user edited builtin");
    assert_eq!(settings.entries[2].name, "爱坤");
    assert_eq!(&settings.last_passwords[..4], &["custom layer", "", "爱坤", "ikun"]);
    assert_eq!(&settings.last_preset_names[..2], &["personal preset", ""]);
    assert_eq!(settings.layer_enabled, [false, true, true, true, false, false, false, false]);
}

#[test]
fn inaccessible_portable_parent_uses_localappdata_and_preserves_bad_fallback() {
    let _guard = ENVIRONMENT.lock().unwrap();
    let scratch = Scratch::new();
    let previous = std::env::var_os("LOCALAPPDATA");
    std::env::set_var("LOCALAPPDATA", &scratch.0);
    struct Restore(Option<std::ffi::OsString>);
    impl Drop for Restore {
        fn drop(&mut self) {
            match self.0.take() {
                Some(value) => std::env::set_var("LOCALAPPDATA", value),
                None => std::env::remove_var("LOCALAPPDATA"),
            }
        }
    }
    let _restore = Restore(previous);
    let base = scratch.0.join("blocked-base");
    fs::write(&base, "parent is a file").unwrap();
    let (mut settings, active) = vault::load(&base).unwrap();
    assert_eq!(active, scratch.0.join("FourFold/passwords.json"));
    settings.parallelism = 3;
    vault::save(&settings, &base.join("passwords.json")).unwrap();
    let (restored, _) = vault::load(&base).unwrap();
    assert_eq!(restored.parallelism, 3);
    fs::write(&active, "corrupt fallback").unwrap();
    assert!(vault::save(&settings, &base.join("passwords.json")).is_err());
    assert_eq!(fs::read_to_string(&active).unwrap(), "corrupt fallback");
}
