use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=resources/app.manifest");
    let project = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let cc =
        PathBuf::from(env::var_os("CC").expect("Build through tools/native-build.ps1 or set CC"));
    let windres = cc.parent().unwrap().join("x86_64-w64-mingw32-windres.exe");
    let manifest = project
        .join("resources/app.manifest")
        .display()
        .to_string()
        .replace('\\', "/");
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let major = env::var("CARGO_PKG_VERSION_MAJOR").unwrap();
    let minor = env::var("CARGO_PKG_VERSION_MINOR").unwrap();
    let patch = env::var("CARGO_PKG_VERSION_PATCH").unwrap();
    let rc = out.join("native.rc");
    let object = out.join("native-resource.o");
    fs::write(
        &rc,
        format!(
            r#"1 24 "{manifest}"
1 VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEOS 0x40004
FILETYPE 1
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904b0"
  BEGIN
   VALUE "FileDescription", "FourLayerExtractor Rust native\0"
   VALUE "FileVersion", "{version}\0"
   VALUE "ProductName", "FourLayerExtractor\0"
   VALUE "ProductVersion", "{version}\0"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x0409, 1200
 END
END
"#
        ),
    )
    .unwrap();
    let result = Command::new(windres)
        .args(["-i"])
        .arg(&rc)
        .args(["-o"])
        .arg(&object)
        .args(["-O", "coff"])
        .status()
        .expect("Run Windows resource compiler");
    assert!(result.success(), "Windows resource compiler failed");
    println!("cargo:rustc-link-arg-bins={}", object.display());
}
