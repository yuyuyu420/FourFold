use fourlayer_native::ffi;
use serde_json::{json, Value};
use std::{ffi::{CStr, CString}, fs, path::PathBuf};

fn take(pointer: *mut std::ffi::c_char) -> Value {
    assert!(!pointer.is_null());
    let text = unsafe { CStr::from_ptr(pointer).to_string_lossy().into_owned() };
    unsafe { ffi::fl_free(pointer); }
    serde_json::from_str(&text).unwrap()
}

#[test]
fn production_init_roundtrip_preserves_nullable_slots_and_reports_corrupt_config() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
        .join(".task-artifacts/fourfold-245-lead/settings-ffi");
    fs::create_dir_all(&root).unwrap();
    std::env::set_var("FOURFOLD_DATA", &root);
    std::env::set_var("LOCALAPPDATA", root.join("isolated-appdata"));
    let path = root.join("passwords.json");
    let directory = CString::new(root.to_string_lossy().as_bytes()).unwrap();
    let cases = [
        ("orphan-blank-name", json!({"Entries":[{"Name":"","Password":"fixture-orphan"}],"LastPresetNames":[""]}), json!(["ikun","爱坤","爱坤","ikun","","","",""])),
        ("orphan-missing-name", json!({"Entries":[{"Password":"fixture-orphan"}]}), json!(["ikun","爱坤","爱坤","ikun","","","",""])), 
        ("blank-builtin", json!({"Entries":[{"Name":"ikun","Password":""}]}), json!(["","爱坤","爱坤","","","","",""])),
        ("null-builtin", json!({"Entries":[{"Name":"ikun","Password":null}],"LastPasswords":null,"LastPresetNames":null,"LayerEnabled":null,"LayerEngines":null}), json!(["ikun","爱坤","爱坤","ikun","","","",""])),
        ("custom-null-slots", json!({"Entries":[{"Name":"custom","Password":"fixture-custom"},{"Name":"ikun","Password":"fixture-builtin-override"}],"LastPasswords":["",null,"fixture-layer",null,"later-secret"],"LastPresetNames":["","custom","","ikun"],"LayerEnabled":[false,null,true,null,true,false],"LayerEngines":[3,null,2,99,-1]}), json!(["","fixture-custom","fixture-layer","fixture-builtin-override","later-secret","","",""])),
    ];
    let mut captures = Vec::new();
    for (label, input, expected) in cases {
        let original = serde_json::to_vec(&input).unwrap();
        fs::write(&path, &original).unwrap();
        let loaded = take(ffi::fl_init(directory.as_ptr()));
        assert!(loaded.get("error").is_none(), "{loaded}");
        assert_eq!(loaded["settings"]["LastPasswords"], expected, "{label}");
        if label == "custom-null-slots" {
            assert_eq!(loaded["settings"]["LayerEnabled"], json!([false,true,true,true,true,false,false,false]));
            assert_eq!(loaded["settings"]["LayerEngines"], json!([3,0,2,3,0,0,0,0]));
            assert_eq!(loaded["settings"]["LastPresetNames"], json!(["","custom","","ikun","","","",""]));
        }
        assert_eq!(fs::read(&path).unwrap(), original);
        let payload = CString::new(loaded["settings"].to_string()).unwrap();
        assert!(ffi::fl_settings_save(payload.as_ptr()).is_null());
        assert_eq!(take(ffi::fl_init(directory.as_ptr()))["settings"], loaded["settings"]);
        captures.push(json!({"label":label,"input":input,"native":loaded}));
    }
    fs::write(&path, b"{broken").unwrap();
    let failed = take(ffi::fl_init(directory.as_ptr()));
    assert!(failed["error"].as_str().unwrap().contains("JSON"));
    assert!(failed.get("settings").is_none());
    let payload = CString::new("{}").unwrap();
    assert!(take(ffi::fl_settings_save(payload.as_ptr()))["error"].is_string());
    assert_eq!(fs::read(&path).unwrap(), b"{broken");
    fs::write(root.join("production-captures.json"), serde_json::to_vec_pretty(&captures).unwrap()).unwrap();
    fs::remove_file(path).unwrap();
}
