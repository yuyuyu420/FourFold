use fourlayer_native::crypto::{decrypt_to_file, is_paranoia};
use std::{
    fs::{self, File, OpenOptions},
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex,
};

const PASSWORD: &str = "A爱坤😀\u{1}~";
// Captured from ParanoiaV4.cs + BouncyCastle SicBlockCipher, salt bytes 0..31,
// check code 0123456789abcdefghijklmnopqrstuv, payload bytes 0..64.
const VECTORS: [(&str, &str); 4] = [
    ("aes-v3", concat!(
        "5353454645030000000102030405060708090A0B0C0D0E0F101112131415161718191A1B1C1D1E1F",
        "300EF69A3F1F7904C51E7B59D5B430BB60281BE4FE07E8C7C7F973CAAEB1E520245D5ECB17260D5CCC708AC1757E226517BEE90441B7FB2C242067E6196520512A4418EDE787777D6F8173A2078865DCD668DAA91E4AA6E929AC1B9532049B210E",
        "1278CD38FB669B5E60F8D2330AE61AF1744F296C0FCF363C3A44AA16D6989E90")),
    ("aes-v4", concat!(
        "5353454645040000000102030405060708090A0B0C0D0E0F101112131415161718191A1B1C1D1E1F",
        "300EF69A3F1F7904C51E7B59D5B430BB60281BE4FE07E8C7C7F973CAAEB1E520245D5ECB17260D5CCC708AC1757E226517BEE90441B7FB2C242067E6196520512A4418EDE787777D6F8173A2078865DCD668DAA91E4AA6E929AC1B9532049B210E",
        "718FC049E6271D3FF843110470AD4E95E4A9E3DC1492BB5AF1DDE7E74EA74786")),
    ("blowfish-v3", concat!(
        "5353454645030600000102030405060708090A0B0C0D0E0F101112131415161718191A1B1C1D1E1F",
        "400A7F061C105CEAF5658D9D307DDCFD945C6BD871CAA4D1450FCBF8871A652047EB4B6AD4E19005CB6C039A4B6DFB5EBDE71A7C80C6F7040D56C61CB7AE7DB63834513239DC3B8D56F9F501C0C716EDA3F228C083AE82D13F88C81AFEF1137B28",
        "3FF046BD7BD0B9078F99B89D5EE0AC7C15BADAF7F16AB2D76A80C14306D2190B")),
    ("blowfish-v4", concat!(
        "5353454645040600000102030405060708090A0B0C0D0E0F101112131415161718191A1B1C1D1E1F",
        "400A7F061C105CEAF5658D9D307DDCFD945C6BD871CAA4D1450FCBF8871A652047EB4B6AD4E19005CB6C039A4B6DFB5EBDE71A7C80C6F7040D56C61CB7AE7DB63834513239DC3B8D56F9F501C0C716EDA3F228C083AE82D13F88C81AFEF1137B28",
        "9454C207B33D25C6A5E1488D3FA97ACB9C77D456C350988C2752F56CEE8F7E22")),
];

fn hex(text: &str) -> Vec<u8> {
    assert_eq!(text.len() % 2, 0);
    text.as_bytes()
        .chunks_exact(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

struct TestDir(PathBuf);
impl TestDir {
    fn new() -> Self {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target/crypto-tests")
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    fn assert_clean(&self) {
        assert!(fs::read_dir(&self.0).unwrap().all(|entry| !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".unverified")));
    }
}
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn assert_unlocked(path: &Path) {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0);
    }
    drop(options.open(path).unwrap());
}

#[test]
fn csharp_unicode_vectors_all_versions_and_algorithms() {
    for (name, encoded) in VECTORS {
        let temporary = TestDir::new();
        let input = temporary.file("密文.enc");
        let output = temporary.file("已解密😀.zip");
        fs::write(&input, hex(encoded)).unwrap();
        fs::write(&output, b"previous output").unwrap();
        assert!(is_paranoia(&input));
        let messages = Mutex::new(Vec::new());
        decrypt_to_file(&input, PASSWORD, &output, &|message| {
            messages.lock().unwrap().push(message.to_owned());
            if message.contains("校验通过") {
                assert_unlocked(&input);
                assert_unlocked(&output);
            }
        })
        .unwrap();
        assert_eq!(
            fs::read(&output).unwrap(),
            (0u8..65).collect::<Vec<_>>(),
            "{name}"
        );
        assert!(messages
            .lock()
            .unwrap()
            .iter()
            .all(|message| !message.contains(PASSWORD)));
        assert_eq!(
            messages
                .lock()
                .unwrap()
                .iter()
                .filter(|message| message.contains("校验通过"))
                .count(),
            1
        );
        assert_unlocked(&input);
        assert_unlocked(&output);
        temporary.assert_clean();
        let moved = temporary.file("moved.zip");
        fs::rename(&output, &moved).unwrap();
        fs::remove_file(moved).unwrap();
        println!("{name}: 65 reference bytes match, input/output unlocked at success callback");
    }
}

#[test]
fn csharp_empty_payload_and_nondefault_kdf_vectors() {
    // Read-only C# Hkdf/Argon2id + BouncyCastle SicBlockCipher + Blake3.Hasher;
    // salt bytes 0..31 and the same 32-byte check code as VECTORS.
    let cases: [(&str, &str, &[u8], &str); 2] = [
        (
            "aes-v3-empty",
            "",
            &[],
            concat!(
                "5353454645030000000102030405060708090A0B0C0D0E0F101112131415161718191A1B1C1D1E1F",
                "93BD52ADB31789DEE95C2C7A0AC3FECEC700F8768E34C11F4D273950EDC45F0F",
                "8D117507815E70CA12B366B6B449C4D91BA0326C098F52F10732A7E769F3CE34"
            ),
        ),
        // Config 0x11 changes both KDF multipliers: t=20, m=20480 KiB, p=4.
        (
            "blowfish-v4-kdf11-one",
            PASSWORD,
            &[0xa5],
            concat!(
                "5353454645040611000102030405060708090A0B0C0D0E0F101112131415161718191A1B1C1D1E1F",
                "07C381430B6111BA244552FE2671145F320B14BEB03203977EFBF7914D54683FEC9",
                "282F0682F17F52714E0C21DFA5CC88E3EE4C1ABE3B8709131B5F074761104CF"
            ),
        ),
    ];
    for (name, password, expected, encoded) in cases {
        let temporary = TestDir::new();
        let input = temporary.file("边界密文.enc");
        let output = temporary.file("边界归档😀.zip");
        let bytes = hex(encoded);
        assert_eq!(bytes.len(), 104 + expected.len(), "{name}");
        fs::write(&input, bytes).unwrap();
        fs::write(&output, b"previous verified bytes").unwrap();
        assert!(is_paranoia(&input));
        decrypt_to_file(&input, password, &output, &|_| {}).unwrap();
        assert_eq!(fs::read(&output).unwrap().as_slice(), expected, "{name}");
        assert_unlocked(&input);
        assert_unlocked(&output);
        temporary.assert_clean();
    }
}

fn expect_failure(bytes: &[u8], password: &str, expected_message: &str) {
    let temporary = TestDir::new();
    let input = temporary.file("input.enc");
    let output = temporary.file("invalid.zip");
    fs::write(&input, bytes).unwrap();
    let messages = Mutex::new(Vec::new());
    let error = decrypt_to_file(&input, password, &output, &|message| {
        messages.lock().unwrap().push(message.to_owned())
    })
    .unwrap_err();
    assert!(
        format!("{error:#}").contains(expected_message),
        "unexpected error: {error:#}"
    );
    assert!(!output.exists(), "unverified plaintext escaped to output");
    temporary.assert_clean();
    assert_unlocked(&input);
    assert!(messages
        .lock()
        .unwrap()
        .iter()
        .all(|message| !message.contains("校验通过") && !message.contains(password)));
    fs::remove_file(input).unwrap();
}

#[test]
fn wrong_password_and_integrity_errors_remove_unverified_plaintext() {
    for (_, vector) in [VECTORS[1], VECTORS[3]] {
        let bytes = hex(vector);
        expect_failure(&bytes, "distinct-wrong-password", "快速校验未通过");
        for (offset, message) in [
            (40, "快速校验未通过"),
            (76, "校验失败"),
            (bytes.len() - 1, "校验失败"),
        ] {
            let mut changed = bytes.clone();
            changed[offset] ^= 0xff;
            expect_failure(&changed, PASSWORD, message);
        }
        let mut changed_header = bytes;
        changed_header[5] = 3;
        expect_failure(&changed_header, PASSWORD, "校验失败");
    }
}

#[test]
fn truncation_and_bad_headers_release_files() {
    let bytes = hex(VECTORS[0].1);
    for length in [0, 7, 39, 71, 103] {
        expect_failure(&bytes[..length], PASSWORD, "文件太小");
    }
    for length in [104, 112, bytes.len() - 1] {
        expect_failure(&bytes[..length], PASSWORD, "校验失败");
    }
    for (offset, value, message) in [
        (0, 0, "不是 Paranoia"),
        (5, 5, "格式版本"),
        (6, 1, "算法"),
        (7, 0xff, "KDF 参数"),
    ] {
        let mut changed = bytes.clone();
        changed[offset] = value;
        expect_failure(&changed, PASSWORD, message);
    }
    let temporary = TestDir::new();
    let path = temporary.file("probe.enc");
    assert!(!is_paranoia(&path));
    fs::write(&path, b"SSEFE\x04\x00").unwrap();
    assert!(!is_paranoia(&path));
    fs::write(&path, b"SSEFE\x05\x00\x00").unwrap();
    assert!(!is_paranoia(&path));
    fs::write(&path, b"SSEFE\x04\x06\x00").unwrap();
    assert!(is_paranoia(&path));
    assert_unlocked(&path);
}

#[test]
fn io_failures_and_wrong_password_preserve_verified_destination() {
    let temporary = TestDir::new();
    let input = temporary.file("input.enc");
    let bytes = hex(VECTORS[0].1);
    let mut bad_mac = bytes.clone();
    *bad_mac.last_mut().unwrap() ^= 0xff;
    let output = temporary.file("existing.zip");
    fs::write(&output, b"previous verified bytes").unwrap();
    // Unlike the fast password rejection, MAC and truncation errors happen
    // after plaintext has already been written to the pending destination.
    for (encrypted, password) in [
        (bytes.as_slice(), "wrong password"),
        (bad_mac.as_slice(), PASSWORD),
        (&bytes[..bytes.len() - 1], PASSWORD),
    ] {
        fs::write(&input, encrypted).unwrap();
        assert!(decrypt_to_file(&input, password, &output, &|_| {}).is_err());
        assert_eq!(fs::read(&output).unwrap(), b"previous verified bytes");
        temporary.assert_clean();
        assert_unlocked(&input);
        assert_unlocked(&output);
    }
    fs::write(&input, &bytes).unwrap();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let locked = OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&output)
            .unwrap();
        // The MAC passes, but committing to an occupied destination fails.
        assert!(decrypt_to_file(&input, PASSWORD, &output, &|_| {}).is_err());
        drop(locked);
        assert_eq!(fs::read(&output).unwrap(), b"previous verified bytes");
        temporary.assert_clean();
        assert_unlocked(&input);
        assert_unlocked(&output);
    }
    let directory = temporary.file("existing-directory");
    fs::create_dir(&directory).unwrap();
    assert!(decrypt_to_file(&input, PASSWORD, &directory, &|_| {}).is_err());
    let missing_parent = temporary.file("missing/parent/output.zip");
    assert!(decrypt_to_file(&input, PASSWORD, &missing_parent, &|_| {}).is_err());
    assert!(!missing_parent.exists());
    temporary.assert_clean();
    assert_unlocked(&input);
    assert_unlocked(&output);
}

fn compare_files(actual: &Path, expected: &Path) -> (u64, blake3::Hash) {
    let mut actual = File::open(actual).unwrap();
    let mut expected = File::open(expected).unwrap();
    assert_eq!(
        actual.metadata().unwrap().len(),
        expected.metadata().unwrap().len()
    );
    let mut left = [0; 65536];
    let mut right = [0; 65536];
    let mut hasher = blake3::Hasher::new();
    let mut bytes = 0;
    loop {
        let count = actual.read(&mut left).unwrap();
        if count == 0 {
            break;
        }
        expected.read_exact(&mut right[..count]).unwrap();
        assert!(
            left[..count] == right[..count],
            "reference mismatch at offset {bytes}"
        );
        hasher.update(&left[..count]);
        bytes += count as u64;
    }
    (bytes, hasher.finalize())
}

#[test]
#[ignore = "requires local e2e/native-migration/fixtures generated by C# reference"]
fn migration_fixture_differential() {
    let manifest = std::env::var_os("ENC_MIGRATION_FIXTURES")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../e2e/native-migration/fixtures/fixtures.json")
        });
    let fixtures: serde_json::Value = serde_json::from_slice(&fs::read(manifest).unwrap()).unwrap();
    let temporary = TestDir::new();
    for fixture in fixtures.as_array().unwrap() {
        let name = fixture["name"].as_str().unwrap();
        let input = Path::new(fixture["input"].as_str().unwrap());
        let expected = Path::new(fixture["expected"].as_str().unwrap());
        let output = temporary.file(&format!("{name}.zip"));
        decrypt_to_file(
            input,
            fixture["password"].as_str().unwrap(),
            &output,
            &|_| {},
        )
        .unwrap();
        let (bytes, hash) = compare_files(&output, expected);
        assert_eq!(bytes, fixture["bytes"].as_u64().unwrap());
        assert_unlocked(input);
        assert_unlocked(&output);
        println!("{name}: {bytes} reference bytes identical; BLAKE3 {hash}");
        fs::remove_file(output).unwrap();
    }
    temporary.assert_clean();
}

#[cfg(windows)]
#[test]
#[ignore = "requires local enc-sharing artifacts, read-only C# baseline runtime, and pwsh"]
fn existing_enc_sharing_differential() {
    let project = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = std::env::var_os("ENC_SHARING_FIXTURES")
        .map(PathBuf::from)
        .unwrap_or_else(|| project.join("../e2e/enc-sharing/artifacts"));
    let reference = std::env::var_os("ENC_REFERENCE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            project.join("../FourLayerExtractor/bin/Release/net8.0-windows/win-x64")
        });
    let reference = reference.canonicalize().unwrap();
    let names = ["aes-v3-plain", "aes-v4-prefix", "blowfish-v4-prefix"];
    let mut runs: Vec<_> = fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    runs.sort();
    let run = runs
        .into_iter()
        .rev()
        .find(|run| {
            names
                .iter()
                .all(|name| run.join(name).join("first.enc").is_file())
        })
        .expect("a complete C# enc-sharing fixture set");
    let temporary = TestDir::new();
    let script = r#"
$ErrorActionPreference = 'Stop'
foreach ($name in @('BouncyCastle.Cryptography.dll','Konscious.Security.Cryptography.Blake2.dll','Konscious.Security.Cryptography.Argon2.dll','Blake3.dll')) {
    [void][Reflection.Assembly]::LoadFrom((Join-Path $env:ENC_REFERENCE_DIR $name))
}
$assembly = [Reflection.Assembly]::LoadFrom((Join-Path $env:ENC_REFERENCE_DIR 'FourLayerExtractor.dll'))
$type = $assembly.GetType('FourLayerExtractor.ParanoiaV4')
[void]$type.GetMethod('DecryptToFile').Invoke($null, [object[]]@($env:ENC_INPUT, $env:ENC_PASSWORD, $env:ENC_OUTPUT, $null))
"#;
    for name in names {
        let input = run.join(name).join("first.enc").canonicalize().unwrap();
        let expected = temporary.file(&format!("{name}-reference.zip"));
        let output = temporary.file(&format!("{name}-native.zip"));
        let process = std::process::Command::new("pwsh")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .env("ENC_REFERENCE_DIR", &reference)
            .env("ENC_INPUT", &input)
            .env("ENC_PASSWORD", "enc-sharing-fixture-2026")
            .env("ENC_OUTPUT", &expected)
            .env(
                "PATH",
                format!(
                    "{};{}",
                    reference.display(),
                    std::env::var("PATH").unwrap_or_default()
                ),
            )
            .output()
            .unwrap();
        assert!(
            process.status.success(),
            "C# reference failed: {}",
            String::from_utf8_lossy(&process.stderr)
        );
        decrypt_to_file(&input, "enc-sharing-fixture-2026", &output, &|_| {}).unwrap();
        let (bytes, hash) = compare_files(&output, &expected);
        assert_unlocked(&input);
        assert_unlocked(&output);
        assert_unlocked(&expected);
        println!("{name}: {bytes} C# reference bytes identical; BLAKE3 {hash}; input and both outputs unlocked");
    }
    temporary.assert_clean();
}
