use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=resources/launcher.ico");
    println!("cargo:rerun-if-env-changed=WINDRES");
    println!("cargo:rerun-if-env-changed=FOURFOLD_BUNDLE_VERSION");

    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let icon = manifest.join("resources").join("launcher.ico");
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let bundle_version = std::env::var("FOURFOLD_BUNDLE_VERSION").expect("set FOURFOLD_BUNDLE_VERSION");
    assert_eq!(bundle_version, version, "launcher and bundle versions must match");
    let build = std::env::var("FOURFOLD_BUILD_NUMBER").unwrap_or_else(|_| "0".into());
    build.parse::<u16>().expect("FOURFOLD_BUILD_NUMBER must be a Windows version component");
    println!("cargo:rerun-if-env-changed=FOURFOLD_BUILD_NUMBER");
    let parts: Vec<&str> = version.split('.').collect();
    let major = parts.first().copied().unwrap_or("0");
    let minor = parts.get(1).copied().unwrap_or("0");
    let patch = parts.get(2).copied().unwrap_or("0");

    let rc = format!(
        "#pragma code_page(65001)\n\
1 ICON \"{icon}\"\n\
1 VERSIONINFO\n\
FILEVERSION {major},{minor},{patch},{build}\n\
PRODUCTVERSION {major},{minor},{patch},{build}\n\
FILEFLAGSMASK 0x3fL\n\
FILEFLAGS 0x0L\n\
FILEOS 0x40004L\n\
FILETYPE 0x1L\n\
FILESUBTYPE 0x0L\n\
BEGIN\n\
  BLOCK \"StringFileInfo\"\n\
  BEGIN\n\
    BLOCK \"080404B0\"\n\
    BEGIN\n\
      VALUE \"CompanyName\", \"yuyuyu420\"\n\
      VALUE \"FileDescription\", \"FourFold 四层归档解压\"\n\
      VALUE \"FileVersion\", \"{version}\"\n\
      VALUE \"InternalName\", \"FourFold\"\n\
      VALUE \"LegalCopyright\", \"Copyright (C) 2026 yuyuyu420\"\n\
      VALUE \"OriginalFilename\", \"FourFold-{version}.exe\"\n\
      VALUE \"ProductName\", \"FourFold\"\n\
      VALUE \"ProductVersion\", \"{version}\"\n\
    END\n\
  END\n\
  BLOCK \"VarFileInfo\"\n\
  BEGIN\n\
    VALUE \"Translation\", 0x804, 1200\n\
  END\n\
END\n",
        icon = icon.display().to_string().replace('\\', "/"),
        version = version,
        major = major,
        minor = minor,
        patch = patch
    );

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let rc_path = out_dir.join("launcher.rc");
    std::fs::write(&rc_path, rc.as_bytes()).unwrap();

    let res = out_dir.join("launcher.res");
    let windres = std::env::var("WINDRES").unwrap_or_else(|_| "windres".into());
    let status = Command::new(windres)
        .arg("--codepage=65001")
        .arg("--input")
        .arg(&rc_path)
        .arg("--output-format=coff")
        .arg("--output")
        .arg(&res)
        .status()
        .expect("run windres");
    assert!(status.success(), "windres failed");
    println!("cargo:rustc-link-arg={}", res.display());
}
