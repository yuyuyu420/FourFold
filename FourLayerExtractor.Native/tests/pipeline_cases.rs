use fourlayer_native::{
    model::{Emit, Engine, Event, Layer, Request},
    pipeline::{run_batch, run_chain, run_chain_folder, Engines},
    platform,
};
use std::{
    fs::{self, File},
    io::{Cursor, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex, OnceLock,
    },
};
use uuid::Uuid;

struct Case(PathBuf);
impl Case {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("pipeline-case-{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn dir(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(&path).unwrap();
        path
    }
}
impl Drop for Case {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn engines() -> &'static Engines {
    static ENGINES: OnceLock<Engines> = OnceLock::new();
    ENGINES
        .get_or_init(|| Engines::prepare(&std::env::temp_dir().join("pipeline-engines")).unwrap())
}
fn quiet() -> Emit {
    Arc::new(|_| ())
}
fn layer(number: usize, engine: Engine, password: &str) -> Layer {
    Layer {
        number,
        engine,
        password: password.to_owned(),
    }
}
fn zip(name: &str, bytes: &[u8]) -> Vec<u8> {
    zip_entries(&[(name, bytes)])
}
fn zip_entries(entries: &[(&str, &[u8])]) -> Vec<u8> {
    zip_entries_with_directories(&[], entries)
}
fn zip_entries_with_directories(directories: &[&str], entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for directory in directories {
        writer
            .add_directory(*directory, zip::write::SimpleFileOptions::default())
            .unwrap();
    }
    for (name, bytes) in entries {
        writer
            .start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap().into_inner()
}
fn children(root: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    paths.sort();
    paths
}
fn assert_only_folder(output: &Path, name: &str) -> PathBuf {
    let folder = output.join(name);
    assert_eq!(children(output), vec![folder.clone()]);
    assert!(folder.is_dir());
    folder
}
fn assert_clean(temp: &Path) {
    assert_eq!(
        fs::read_dir(temp).unwrap().count(),
        0,
        "task temporary content remained"
    );
}
fn all_files(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_owned()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}
fn zip64(bytes: Vec<u8>, extension: usize) -> Vec<u8> {
    let eocd = bytes.len() - 22;
    let size = u32::from_le_bytes(bytes[eocd + 12..eocd + 16].try_into().unwrap()) as u64;
    let offset = u32::from_le_bytes(bytes[eocd + 16..eocd + 20].try_into().unwrap()) as u64;
    let mut output = bytes[..eocd].to_vec();
    output.extend(0x06064b50u32.to_le_bytes());
    output.extend((44u64 + extension as u64).to_le_bytes());
    output.extend(45u16.to_le_bytes());
    output.extend(45u16.to_le_bytes());
    output.extend(0u32.to_le_bytes());
    output.extend(0u32.to_le_bytes());
    output.extend(1u64.to_le_bytes());
    output.extend(1u64.to_le_bytes());
    output.extend(size.to_le_bytes());
    output.extend(offset.to_le_bytes());
    output.extend(vec![0; extension]);
    output.extend(0x07064b50u32.to_le_bytes());
    output.extend(0u32.to_le_bytes());
    output.extend((eocd as u64).to_le_bytes());
    output.extend(1u32.to_le_bytes());
    output.extend(0x06054b50u32.to_le_bytes());
    output.extend(0u32.to_le_bytes());
    output.extend(u16::MAX.to_le_bytes());
    output.extend(u16::MAX.to_le_bytes());
    output.extend(u32::MAX.to_le_bytes());
    output.extend(u32::MAX.to_le_bytes());
    output.extend(0u16.to_le_bytes());
    output
}

#[test]
fn real_seven_zip_extracts_unicode_and_video_prefix_zip_zip64() {
    let case = Case::new();
    let temp = case.dir("临时目录");
    for (index, bytes) in [
        zip("中文 名称.txt", "解压成功\n".as_bytes()),
        zip64(zip("中文 名称.txt", "解压成功\n".as_bytes()), 0),
        zip64(zip("中文 名称.txt", "解压成功\n".as_bytes()), 32),
    ]
    .into_iter()
    .enumerate()
    {
        let source = case.0.join(format!("视频 {index}.mp4"));
        let output = case.dir(&format!("结果 {index}"));
        let mut video = b"ftypisom-video-PK\x03\x04-decoy\0".repeat(601);
        video.extend(bytes);
        fs::write(&source, video).unwrap();
        run_chain(
            engines(),
            &source,
            &output,
            &temp,
            &[layer(1, Engine::SevenZip, "")],
            &[],
            false,
            &quiet(),
        )
        .unwrap();
        let final_folder = assert_only_folder(&output, &format!("视频 {index}"));
        assert_eq!(
            fs::read(final_folder.join("中文 名称.txt")).unwrap(),
            "解压成功\n".as_bytes()
        );
        assert!(source.exists());
        assert_clean(&temp);
    }
}

#[test]
fn real_sample_terminal_mp4_is_not_a_nested_archive() {
    let case = Case::new();
    let temp = case.dir("temporary");
    let output = case.dir("output");
    let video = b"ftypisom-video-PK\x03\x04-decoy-PK\x05\x06-not-a-zip".repeat(128);
    let third = zip_entries(&[
        ("game/video/intro.mp4", &video),
        ("game/readme.txt", b"keep me"),
    ]);
    let source = case.0.join("outer.zip");
    fs::write(&source, zip("second.zip", &zip("game.zip", &third))).unwrap();
    let plan: Vec<_> = (1..=4).map(|n| layer(n, Engine::SevenZip, "")).collect();
    run_chain(
        engines(),
        &source,
        &output,
        &temp,
        &plan,
        &[],
        false,
        &quiet(),
    )
    .unwrap();
    let folder = assert_only_folder(&output, "second");
    assert_eq!(
        fs::read(folder.join("game/video/intro.mp4")).unwrap(),
        video
    );
    assert_eq!(
        fs::read(folder.join("game/readme.txt")).unwrap(),
        b"keep me"
    );
    assert_eq!(all_files(&folder).len(), 2);
    assert!(source.exists());
    assert_clean(&temp);
}

#[test]
fn real_sample_stops_at_complete_third_tree_and_keeps_internal_wrappers() {
    let case = Case::new();
    let temp = case.dir("temporary");
    let output = case.dir("output");
    let fifth = zip("marker.txt", b"terminal at fifth layer");
    let fourth = zip_entries(&[
        ("marker.txt", b"terminal at fourth layer"),
        ("nested/fifth.zip", &fifth),
    ]);
    let video = b"ftypisom-ordinary-video-PK\x03\x04-decoy".repeat(128);
    let third = zip_entries(&[
        ("game/marker.txt", b"terminal at third layer"),
        ("game/video/intro.mp4", &video),
        ("assets/fourth.zip", &fourth),
    ]);
    let source = case.0.join("outer.zip");
    fs::write(&source, zip("second.zip", &zip("game.zip", &third))).unwrap();
    let plan: Vec<_> = (1..=5).map(|n| layer(n, Engine::SevenZip, "")).collect();
    run_chain(
        engines(),
        &source,
        &output,
        &temp,
        &plan,
        &[],
        false,
        &quiet(),
    )
    .unwrap();
    let folder = assert_only_folder(&output, "second");
    assert_eq!(fs::read(folder.join("game/marker.txt")).unwrap(), b"terminal at third layer");
    assert_eq!(fs::read(folder.join("game/video/intro.mp4")).unwrap(), video);
    assert_eq!(fs::read(folder.join("assets/fourth.zip")).unwrap(), fourth);
    assert_eq!(all_files(&folder).len(), 3);
    assert!(source.exists());
    assert_clean(&temp);
}

#[test]
fn real_sample_nested_mp4_archives_keep_zip_zip64_compatibility() {
    let case = Case::new();
    let temp = case.dir("temporary");
    for (index, bytes) in [
        zip("payload.txt", b"embedded zip"),
        zip64(zip("payload.txt", b"embedded zip"), 0),
        zip64(zip("payload.txt", b"embedded zip"), 32),
    ]
    .into_iter()
    .enumerate()
    {
        for prefixed in [false, true] {
            let mut archive = if prefixed {
                b"ftypisom-PK\x03\x04-decoy".repeat(601)
            } else {
                Vec::new()
            };
            archive.extend_from_slice(&bytes);
            let source = case.0.join(format!("outer-{index}-{prefixed}.zip"));
            let output = case.dir(&format!("output-{index}-{prefixed}"));
            fs::write(&source, zip("payload.MP4", &archive)).unwrap();
            run_chain(
                engines(),
                &source,
                &output,
                &temp,
                &[
                    layer(1, Engine::SevenZip, ""),
                    layer(2, Engine::SevenZip, ""),
                ],
                &[],
                false,
                &quiet(),
            )
            .unwrap();
            let folder = assert_only_folder(&output, &format!("outer-{index}-{prefixed}"));
            assert_eq!(
                fs::read(folder.join("payload.txt")).unwrap(),
                b"embedded zip"
            );
            assert_clean(&temp);
        }
    }
}

#[test]
fn real_sample_nested_mp4_keeps_truncated_zip_comment_repair() {
    let case = Case::new();
    let temp = case.dir("temporary");
    let output = case.dir("output");
    let mut archive = zip("payload.txt", b"repaired zip");
    let comment_length = archive.len() - 2;
    archive[comment_length..].copy_from_slice(&100u16.to_le_bytes());
    let source = case.0.join("outer.zip");
    fs::write(&source, zip("payload.mp4", &archive)).unwrap();
    run_chain(
        engines(),
        &source,
        &output,
        &temp,
        &[
            layer(1, Engine::SevenZip, ""),
            layer(2, Engine::SevenZip, ""),
        ],
        &[],
        false,
        &quiet(),
    )
    .unwrap();
    let folder = assert_only_folder(&output, "outer");
    assert_eq!(
        fs::read(folder.join("payload.txt")).unwrap(),
        b"repaired zip"
    );
    assert_clean(&temp);
}

#[test]
fn real_sample_corrupt_explicit_archive_is_not_skipped() {
    let case = Case::new();
    let temp = case.dir("temporary");
    let output = case.dir("output");
    let source = case.0.join("outer.zip");
    fs::write(
        &source,
        zip_entries(&[
            ("a wrapped.mp4", &zip("leaf.txt", b"valid sibling")),
            ("z broken.zip", b"corrupt explicit archive"),
        ]),
    )
    .unwrap();
    let error = run_chain(
        engines(),
        &source,
        &output,
        &temp,
        &[
            layer(1, Engine::SevenZip, ""),
            layer(2, Engine::SevenZip, ""),
        ],
        &[],
        true,
        &quiet(),
    )
    .unwrap_err();
    assert!(format!("{error:#}").contains("z broken.zip"), "{error:#}");
    assert!(source.exists());
    assert!(children(&output).is_empty());
    assert_clean(&temp);
}

#[test]
fn eight_layers_stop_early_and_delete_outer_only_after_final_commit() {
    let case = Case::new();
    let temp = case.dir("temp");
    let output = case.dir("out");
    let mut bytes = zip("final.txt", b"eight real layers");
    for number in (2..=8).rev() {
        bytes = zip(&format!("layer{number}.zip"), &bytes);
    }
    let source = case.0.join("outer.zip");
    fs::write(&source, bytes).unwrap();
    let plan: Vec<_> = (1..=8).map(|n| layer(n, Engine::Auto, "")).collect();
    run_chain(
        engines(),
        &source,
        &output,
        &temp,
        &plan,
        &[],
        true,
        &quiet(),
    )
    .unwrap();
    let final_folder = assert_only_folder(&output, "layer7");
    let files = all_files(&final_folder);
    assert_eq!(files.len(), 1);
    assert_eq!(fs::read(&files[0]).unwrap(), b"eight real layers");
    assert!(!source.exists());
    assert_clean(&temp);
    let source = case.0.join("early.zip");
    fs::write(&source, zip("leaf.txt", b"one layer")).unwrap();
    let output = case.dir("early");
    run_chain(
        engines(),
        &source,
        &output,
        &temp,
        &plan,
        &[],
        false,
        &quiet(),
    )
    .unwrap();
    let final_folder = assert_only_folder(&output, "early");
    assert_eq!(
        fs::read(final_folder.join("leaf.txt")).unwrap(),
        b"one layer"
    );
    assert_clean(&temp);
}

#[test]
fn concurrent_same_names_are_isolated_and_auto_passwords_are_redacted() {
    let case = Case::new();
    let temp = case.dir("temporary");
    let output = case.dir("output");
    let data = case.dir("source");
    let password = "中文 密码🦀";
    fs::write(data.join("marker.txt"), b"concurrent content").unwrap();
    let archive = data.join("protected.7z");
    let result = Command::new(&engines().seven_zip)
        .current_dir(&data)
        .args(["a", "-t7z", "-mhe=on", &format!("-p{password}"), "-y"])
        .arg(&archive)
        .arg("marker.txt")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let mut inputs = Vec::new();
    for index in 0..4 {
        let directory = case.dir(&format!("input {index}"));
        let path = directory.join("相同 名称.zip");
        fs::copy(&archive, &path).unwrap();
        inputs.push(path);
    }
    let logs = Arc::new(Mutex::new(Vec::new()));
    let store = logs.clone();
    let active = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let active_events = active.clone();
    let peak_events = peak.clone();
    let emit: Emit = Arc::new(move |event| {
        if let Event::Task { index, state, .. } = &event {
            assert!(*index < 4);
            if state == "解压中" {
                let count = active_events.fetch_add(1, Ordering::SeqCst) + 1;
                peak_events.fetch_max(count, Ordering::SeqCst);
            } else {
                active_events.fetch_sub(1, Ordering::SeqCst);
            }
        }
        if let Event::Progress { finished, total } = &event {
            assert!(*finished <= *total);
            assert_eq!(*total, 4);
        }
        store.lock().unwrap().push(format!("{event:?}"));
    });
    let report = run_batch(
        Request {
            inputs: inputs.clone(),
            output: output.clone(),
            temp_base: temp.clone(),
            layers: vec![layer(1, Engine::Auto, "wrong-first")],
            parallelism: 99,
            delete_outer: false,
            folder_per_archive: true,
            vault_passwords: vec![password.to_owned(), password.to_owned()],
        },
        emit,
    )
    .unwrap();
    assert_eq!(report.succeeded, 4, "{:?}", report.failures);
    assert_eq!(report.outputs.len(), 4);
    assert_eq!(
        report
            .outputs
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        4
    );
    let mut reported = report.outputs.clone();
    reported.sort();
    let mut expected: Vec<_> = [
        "相同 名称",
        "相同 名称 (2)",
        "相同 名称 (3)",
        "相同 名称 (4)",
    ]
    .into_iter()
    .map(|name| output.join(name))
    .collect();
    expected.sort();
    assert_eq!(reported, expected);
    assert_eq!(children(&output), expected);
    for target in report.outputs {
        assert_eq!(target.parent(), Some(output.as_path()));
        assert_eq!(
            fs::read(target.join("marker.txt")).unwrap(),
            b"concurrent content"
        );
    }
    for source in inputs {
        assert!(source.exists());
    }
    assert_eq!(active.load(Ordering::SeqCst), 0);
    assert!((2..=4).contains(&peak.load(Ordering::SeqCst)));
    let logs = logs.lock().unwrap().join("\n");
    assert!(!logs.contains(password));
    assert!(!logs.contains("wrong-first"));
    assert!(fs::read_dir(temp)
        .unwrap()
        .all(|e| e.unwrap().file_name() == ".FourLayerExtractor-engine"));
}

#[test]
fn existing_result_folder_gets_a_numbered_sibling_and_failure_leaves_no_task_content() {
    let case = Case::new();
    let temp = case.dir("temp");
    let output = case.dir("out");
    let source = case.0.join("source.zip");
    fs::write(&source, zip("same.txt", b"new content")).unwrap();
    let existing = output.join("source");
    fs::create_dir(&existing).unwrap();
    fs::write(existing.join("same.txt"), b"existing content").unwrap();
    run_chain(
        engines(),
        &source,
        &output,
        &temp,
        &[layer(1, Engine::SevenZip, "")],
        &[],
        true,
        &quiet(),
    )
    .unwrap();
    let numbered = output.join("source (2)");
    let mut expected = vec![existing.clone(), numbered.clone()];
    expected.sort();
    assert_eq!(children(&output), expected);
    assert_eq!(
        fs::read(existing.join("same.txt")).unwrap(),
        b"existing content"
    );
    assert_eq!(fs::read(numbered.join("same.txt")).unwrap(), b"new content");
    assert!(
        !source.exists(),
        "original is deleted after numbered result is committed"
    );
    assert_clean(&temp);
    let broken = case.0.join("broken.zip");
    fs::write(&broken, b"not an archive").unwrap();
    let output = case.dir("failure");
    assert!(run_chain(
        engines(),
        &broken,
        &output,
        &temp,
        &[layer(1, Engine::SevenZip, "secret")],
        &[],
        true,
        &quiet()
    )
    .is_err());
    assert!(broken.exists());
    assert!(
        children(&output).is_empty(),
        "failed run leaves no reserved final folder"
    );
    assert_clean(&temp);
}

#[test]
fn auto_enc_probe_extracts_zip_and_real_pea_four_layer_fixture() {
    let case = Case::new();
    let temp = case.dir("temp");
    let source = case.0.join("归档.enc");
    fs::write(&source, zip("probe.txt", b"ENC is ZIP")).unwrap();
    let output = case.dir("enc");
    run_chain(
        engines(),
        &source,
        &output,
        &temp,
        &[layer(1, Engine::Auto, "")],
        &[],
        false,
        &quiet(),
    )
    .unwrap();
    let final_folder = assert_only_folder(&output, "归档");
    assert_eq!(
        fs::read(final_folder.join("probe.txt")).unwrap(),
        b"ENC is ZIP"
    );
    assert_clean(&temp);
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../e2e/src/layer1.pea");
    assert!(fixture.is_file(), "real PEA fixture missing");
    let pea_logs = Arc::new(Mutex::new(Vec::new()));
    let capture = pea_logs.clone();
    let pea_emit: Emit = Arc::new(move |event| {
        capture.lock().unwrap().push(format!("{event:?}"));
    });
    let output = case.dir("pea");
    let plan: Vec<_> = (1..=4)
        .map(|number| layer(number, Engine::Auto, if number == 1 { "爱坤" } else { "" }))
        .collect();
    run_chain(
        engines(),
        &fixture,
        &output,
        &temp,
        &plan,
        &[],
        false,
        &pea_emit,
    )
    .unwrap();
    let final_folder = assert_only_folder(&output, "layer3");
    let files = all_files(&final_folder);
    assert_eq!(files.len(), 1);
    assert_eq!(
        fs::read(&files[0]).unwrap(),
        fs::read(fixture.parent().unwrap().join("final.txt")).unwrap()
    );
    assert_clean(&temp);
    eprintln!(
        "PEA evidence: {}",
        pea_logs
            .lock()
            .unwrap()
            .iter()
            .filter(|s| s.contains("退出码") || s.contains("自动填写"))
            .cloned()
            .collect::<Vec<_>>()
            .join(" | ")
    );
    let renamed = case.0.join("pea-disguised.enc");
    fs::copy(&fixture, &renamed).unwrap();
    let output = case.dir("pea-enc");
    run_chain(
        engines(),
        &renamed,
        &output,
        &temp,
        &[layer(1, Engine::Auto, "爱坤")],
        &[],
        false,
        &pea_emit,
    )
    .unwrap();
    let final_folder = assert_only_folder(&output, "pea-disguised");
    let files = all_files(&final_folder);
    assert_eq!(files.len(), 1);
    assert_eq!(
        fs::read(&files[0]).unwrap(),
        fs::read(fixture.parent().unwrap().join("layer2.zip")).unwrap()
    );
    assert_clean(&temp);
}

#[test]
fn pea_extracts_real_four_layer_fixture_beyond_windows_max_path() {
    let case = Case::new();
    let mut deep = case.0.clone();
    for index in 0..8 {
        deep.push(format!("deep-selected-work-volume-{index}-四层归档"));
    }
    let input_dir = deep.join("input");
    let output = deep.join("output");
    let temp = deep.join("selected-temp");
    for directory in [&input_dir, &output, &temp] {
        fs::create_dir_all(directory).unwrap();
        assert!(directory.to_string_lossy().encode_utf16().count() > 260);
    }
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../e2e/src/layer1.pea");
    let source = input_dir.join("layer1.pea");
    fs::copy(&fixture, &source).unwrap();
    let original = fs::read(&source).unwrap();
    let plan: Vec<_> = (1..=4)
        .map(|number| layer(number, Engine::Auto, if number == 1 { "爱坤" } else { "" }))
        .collect();
    run_chain(
        engines(),
        &source,
        &output,
        &temp,
        &plan,
        &[],
        false,
        &quiet(),
    )
    .unwrap();
    let final_folder = assert_only_folder(&output, "layer3");
    let files = all_files(&final_folder);
    assert_eq!(files.len(), 1);
    assert_eq!(
        fs::read(&files[0]).unwrap(),
        fs::read(fixture.parent().unwrap().join("final.txt")).unwrap()
    );
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_clean(&temp);
}

#[test]
fn native_paranoia_two_layer_enc_matches_csharp_fixture() {
    let case = Case::new();
    let temp = case.dir("temp");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../e2e/native-migration/fixtures");
    let fixtures: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("fixtures.json")).unwrap()).unwrap();
    let entries = fixtures
        .as_array()
        .or_else(|| fixtures.get("Fixtures").and_then(|v| v.as_array()))
        .or_else(|| fixtures.get("fixtures").and_then(|v| v.as_array()))
        .expect("fixture array");
    let fixture = entries
        .iter()
        .find(|v| v.to_string().contains("two-layer-aes-8m"))
        .unwrap();
    let password = fixture
        .get("password")
        .or_else(|| fixture.get("Password"))
        .and_then(|v| v.as_str())
        .expect("fixture password");
    let output = case.dir("native enc");
    run_chain(
        engines(),
        &root.join("two-layer-aes-8m.enc"),
        &output,
        &temp,
        &[
            layer(1, Engine::Auto, "wrong password"),
            layer(2, Engine::Auto, ""),
        ],
        &[password.to_owned()],
        false,
        &quiet(),
    )
    .unwrap();
    let final_folder = assert_only_folder(&output, "two-layer-aes-8m");
    let files = all_files(&final_folder);
    assert_eq!(files.len(), 1);
    let payload = fs::read(&files[0]).unwrap();
    let expected_zip = File::open(root.join("two-layer-aes-8m.zip")).unwrap();
    let mut outer = zip::ZipArchive::new(expected_zip).unwrap();
    let mut inner_bytes = Vec::new();
    std::io::Read::read_to_end(&mut outer.by_index(0).unwrap(), &mut inner_bytes).unwrap();
    let mut inner = zip::ZipArchive::new(Cursor::new(inner_bytes)).unwrap();
    let mut expected = Vec::new();
    std::io::Read::read_to_end(&mut inner.by_index(0).unwrap(), &mut expected).unwrap();
    assert_eq!(
        payload, expected,
        "native payload differs from independently generated C# archive"
    );
    assert_clean(&temp);
}

#[test]
fn third_layer_unicode_name_is_frozen_before_repair_and_only_last_extension_is_removed() {
    let case = Case::new();
    let temp = case.dir("临时");
    let output = case.dir("最终");
    let fourth = zip("最终 内容.txt", "保留第三层名称\n".as_bytes());
    let third = zip("第四层 不同名字.zip", &fourth);
    let second = zip("第三层 归档😀.zip.mp4", &third);
    let source = case.0.join("第一层 不同名字.zip");
    fs::write(&source, zip("第二层 不同名字.zip", &second)).unwrap();
    let plan: Vec<_> = (1..=4).map(|n| layer(n, Engine::SevenZip, "")).collect();
    run_chain(
        engines(),
        &source,
        &output,
        &temp,
        &plan,
        &[],
        false,
        &quiet(),
    )
    .unwrap();
    let folder = assert_only_folder(&output, "第三层 归档😀.zip");
    assert_eq!(
        fs::read(folder.join("最终 内容.txt")).unwrap(),
        "保留第三层名称\n".as_bytes()
    );
    assert!(source.exists());
    assert_clean(&temp);
}

#[test]
fn folder_per_archive_off_writes_final_files_directly_into_output() {
    let case = Case::new();
    let temp = case.dir("temporary");
    let output = case.dir("output");
    let inner = zip("inside.txt", b"payload");
    let source = case.0.join("outer.zip");
    fs::write(&source, zip_entries(&[("第二层.zip", &inner)])).unwrap();
    let plan = vec![
        layer(1, Engine::SevenZip, ""),
        layer(2, Engine::SevenZip, ""),
    ];
    run_chain_folder(
        engines(),
        &source,
        &output,
        &temp,
        &plan,
        &[],
        false,
        false,
        &quiet(),
    )
    .unwrap();
    assert_eq!(fs::read(output.join("inside.txt")).unwrap(), b"payload");
    assert_eq!(children(&output), vec![output.join("inside.txt")]);
    assert_clean(&temp);
}

#[test]
fn final_layer_publication_preserves_explicit_empty_directories_and_relative_paths() {
    let case = Case::new();
    let temp = case.dir("temporary");
    let output = case.dir("output");
    let third = zip_entries_with_directories(
        &["empty-root/", "nested/empty-leaf/"],
        &[("nested/keep.txt", b"final layer payload")],
    );
    let source = case.0.join("outer.zip");
    fs::write(&source, zip("second.zip", &zip("第三层归档.zip", &third))).unwrap();
    let plan: Vec<_> = (1..=3).map(|n| layer(n, Engine::SevenZip, "")).collect();
    run_chain(engines(), &source, &output, &temp, &plan, &[], false, &quiet()).unwrap();
    let folder = assert_only_folder(&output, "second");
    assert!(folder.join("empty-root").is_dir());
    assert!(folder.join("nested/empty-leaf").is_dir());
    assert!(children(&folder.join("empty-root")).is_empty());
    assert!(children(&folder.join("nested/empty-leaf")).is_empty());
    assert_eq!(fs::read(folder.join("nested/keep.txt")).unwrap(), b"final layer payload");
    assert_eq!(all_files(&folder).len(), 1);
    assert!(source.exists());
    assert_clean(&temp);
}

#[test]
fn single_third_archive_stops_at_real_content_for_every_enabled_limit() {
    let case = Case::new();
    let temp = case.dir("temporary");
    let fifth = zip("game/bin/content.dat", b"fifth layer payload");
    let fourth = zip("fifth.zip", &fifth);
    let third = zip_entries(&[
        ("真实子目录/keep.txt", b"real third-layer directory"),
        ("解压教程.txt", b"third-layer guide"),
        ("解压教程 (2).txt", b"archive-owned numbered guide"),
        ("fourth.zip", &fourth),
    ]);
    let second = zip_entries(&[
        ("third.zip", &third),
        ("解压教程.txt", b"second-layer guide"),
    ]);
    let original = zip_entries(&[
        ("second.zip", &second),
        ("readme.txt", b"first-layer companion"),
    ]);
    let source = case.0.join("outer.zip");
    fs::write(&source, &original).unwrap();
    for count in [3, 5, 8] {
        let output = case.dir(&format!("output-{count}"));
        let events = Arc::new(Mutex::new(Vec::<Event>::new()));
        let captured = events.clone();
        let report = run_batch(
            Request {
                inputs: vec![source.clone()],
                output: output.clone(),
                temp_base: temp.clone(),
                layers: (1..=count).map(|n| layer(n, Engine::SevenZip, "")).collect(),
                parallelism: 1,
                delete_outer: false,
                folder_per_archive: true,
                vault_passwords: vec![],
            },
            Arc::new(move |event| captured.lock().unwrap().push(event)),
        ).unwrap();
        assert_eq!(report.succeeded, 1, "{:?}", report.failures);
        assert!(report.failures.is_empty());
        let folder = assert_only_folder(&output, "second");
        assert_eq!(report.outputs, vec![folder.clone()]);
        assert_eq!(fs::read(folder.join("真实子目录/keep.txt")).unwrap(), b"real third-layer directory");
        assert_eq!(fs::read(folder.join("解压教程.txt")).unwrap(), b"third-layer guide");
        assert_eq!(fs::read(folder.join("解压教程 (2).txt")).unwrap(), b"archive-owned numbered guide");
        assert_eq!(fs::read(folder.join("fourth.zip")).unwrap(), fourth);
        assert!(!folder.join("readme.txt").exists());
        assert!(!folder.join("真实子目录/外层说明.txt").exists());
        assert!(!folder.join("解压教程 (3).txt").exists());
        assert_eq!(all_files(&folder).len(), 4);
        let events = events.lock().unwrap();
        let outputs: Vec<_> = events.iter().filter_map(|event| match event {
            Event::TaskOutputs { index, input, outputs } => Some((*index, input.clone(), outputs.clone())),
            _ => None,
        }).collect();
        assert_eq!(outputs, vec![(0, source.clone(), vec![folder])]);
        let telemetry: Vec<_> = events.iter().filter_map(|event| match event {
            Event::WorkProgress(progress) => Some(progress),
            _ => None,
        }).collect();
        assert!(telemetry.iter().all(|progress| progress.index == 0));
        assert!(telemetry.iter().any(|progress| progress.phase == "extract"
            && progress.unit == "percent" && progress.total == Some(100)
            && progress.layer == Some(3) && progress.finished));
        assert!(telemetry.iter().any(|progress| progress.phase == "scan" && progress.total.is_none()));
        let publication = telemetry.iter().find(|progress| progress.phase == "publish" && progress.finished).unwrap();
        assert_eq!(Some(publication.completed), publication.total);
        assert!(publication.completed > 0);
        assert!(publication.layer.is_none());
        assert_eq!(fs::read(&source).unwrap(), original);
        assert_eq!(children(&temp), vec![temp.join(".FourLayerExtractor-engine")]);
    }
}

#[test]
fn distinct_third_layer_sources_keep_numbered_folders_and_separate_terminal_branches() {
    let case = Case::new();
    let temp = case.dir("temporary");
    let output = case.dir("output");
    let a = zip("a.txt", b"branch A, descendant one");
    let b = zip("b.txt", b"branch A, descendant two");
    let c = zip("c.txt", b"branch B");
    let d = zip("d.txt", b"branch C");
    let e = zip("e.txt", b"distinct third source");
    let third_a = zip_entries(&[("下一层甲.zip", &a), ("下一层乙.zip", &b)]);
    let third_b = zip("不同四层B.zip", &c);
    let third_c = zip("不同四层C.zip", &d);
    let distinct = zip("不同四层D.zip", &e);
    let second_a = zip_entries(&[
        ("同名 第三层😀.zip", &third_a),
        ("独立 第三层.tar.zip", &distinct),
    ]);
    let second_b = zip("同名 第三层😀.zip", &third_b);
    let second_c = zip("同名 第三层😀.zip", &third_c);
    let source = case.0.join("outer.zip");
    fs::write(
        &source,
        zip_entries(&[("第二层甲.zip", &second_a), ("第二层乙.zip", &second_b), ("第二层丙.zip", &second_c)]),
    )
    .unwrap();
    let report = run_batch(
        Request {
            inputs: vec![source.clone()],
            output: output.clone(),
            temp_base: temp.clone(),
            layers: (1..=4).map(|n| layer(n, Engine::SevenZip, "")).collect(),
            parallelism: 1,
            delete_outer: false,
            folder_per_archive: true,
            vault_passwords: vec![],
        },
        quiet(),
    )
    .unwrap();
    assert_eq!(report.succeeded, 1, "{:?}", report.failures);
    assert!(report.failures.is_empty());
    let mut expected: Vec<_> = [
        "同名 第三层😀",
        "同名 第三层😀 (2)",
        "同名 第三层😀 (3)",
        "独立 第三层.tar",
    ]
    .into_iter()
    .map(|name| output.join(name))
    .collect();
    expected.sort();
    let mut reported = report.outputs;
    reported.sort();
    assert_eq!(
        reported, expected,
        "report must list each actual third-layer folder"
    );
    assert_eq!(children(&output), expected);
    let mut duplicate_payloads = Vec::new();
    for folder in reported
        .iter()
        .filter(|path| path.file_name().unwrap() != "独立 第三层.tar")
    {
        assert_eq!(folder.parent(), Some(output.as_path()));
        let mut payloads: Vec<_> = all_files(folder)
            .into_iter()
            .map(|file| fs::read(file).unwrap())
            .collect();
        payloads.sort();
        if payloads.len() == 2 {
            assert_eq!(
                children(folder),
                {
                    let mut branches = vec![
                        folder.join("下一层甲_解压结果"),
                        folder.join("下一层乙_解压结果"),
                    ];
                    branches.sort();
                    branches
                }
            );
            assert_eq!(
                fs::read(folder.join("下一层甲_解压结果/a.txt")).unwrap(),
                b"branch A, descendant one"
            );
            assert_eq!(
                fs::read(folder.join("下一层乙_解压结果/b.txt")).unwrap(),
                b"branch A, descendant two"
            );
        }
        duplicate_payloads.push(payloads);
    }
    duplicate_payloads.sort();
    let mut expected_payloads = vec![
        vec![
            b"branch A, descendant one".to_vec(),
            b"branch A, descendant two".to_vec(),
        ],
        vec![b"branch B".to_vec()],
        vec![b"branch C".to_vec()],
    ];
    expected_payloads.sort();
    assert_eq!(duplicate_payloads, expected_payloads);
    assert_eq!(
        fs::read(output.join("独立 第三层.tar/e.txt")).unwrap(),
        b"distinct third source"
    );
    assert!(source.exists());
    assert_eq!(
        children(&temp),
        vec![temp.join(".FourLayerExtractor-engine")]
    );
}

#[test]
fn concurrent_batch_uses_shared_parent_and_numbers_duplicate_penultimate_archive_names() {
    let case = Case::new();
    let temp = case.dir("temporary");
    let output = case.dir("output");
    let existing = output.join("第二层 包😀");
    fs::create_dir(&existing).unwrap();
    fs::write(existing.join("keep.txt"), b"pre-existing result").unwrap();
    let mut inputs = Vec::new();
    for index in 0..4 {
        let source = case.0.join(format!("最外层任务{index}.zip"));
        let third = zip("最终.txt", format!("task payload {index}").as_bytes());
        let second = zip("第三层 包😀.zip", &third);
        fs::write(&source, zip("第二层 包😀.zip", &second)).unwrap();
        inputs.push(source);
    }
    let report = run_batch(
        Request {
            inputs: inputs.clone(),
            output: output.clone(),
            temp_base: temp.clone(),
            layers: (1..=3).map(|n| layer(n, Engine::SevenZip, "")).collect(),
            parallelism: 4,
            delete_outer: false,
            folder_per_archive: true,
            vault_passwords: vec![],
        },
        quiet(),
    )
    .unwrap();
    assert_eq!(report.succeeded, 4, "{:?}", report.failures);
    assert!(report.failures.is_empty());
    let mut reported = report.outputs;
    reported.sort();
    let mut expected: Vec<_> = (2..=5)
        .map(|suffix| output.join(format!("第二层 包😀 ({suffix})")))
        .collect();
    expected.sort();
    assert_eq!(reported, expected);
    let mut all_expected = expected.clone();
    all_expected.push(existing.clone());
    all_expected.sort();
    assert_eq!(
        children(&output),
        all_expected,
        "no outer-input wrapper folders"
    );
    let mut payloads = Vec::new();
    for folder in &reported {
        assert_eq!(folder.parent(), Some(output.as_path()));
        assert_eq!(children(folder), vec![folder.join("最终.txt")]);
        payloads.push(fs::read_to_string(folder.join("最终.txt")).unwrap());
    }
    payloads.sort();
    assert_eq!(
        payloads,
        (0..4)
            .map(|n| format!("task payload {n}"))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        fs::read(existing.join("keep.txt")).unwrap(),
        b"pre-existing result"
    );
    assert!(inputs.iter().all(|source| source.exists()));
    assert_eq!(
        children(&temp),
        vec![temp.join(".FourLayerExtractor-engine")]
    );
}

#[test]
fn mixed_depth_third_layer_sources_keep_both_actual_terminal_leaves() {
    let case = Case::new();
    let temp = case.dir("temporary");
    let output = case.dir("output");
    let third_done = zip("done.txt", b"terminal at third layer");
    let fourth = zip("continued.txt", b"terminal at fourth layer");
    let third_continues = zip("第四层不同名.zip", &fourth);
    let second = zip_entries(&[
        ("第三层 已完成😀.zip", &third_done),
        ("第三层 继续处理.zip", &third_continues),
    ]);
    let source = case.0.join("outer.zip");
    fs::write(&source, zip("second.zip", &second)).unwrap();
    let report = run_batch(
        Request {
            inputs: vec![source.clone()],
            output: output.clone(),
            temp_base: temp.clone(),
            layers: (1..=5).map(|n| layer(n, Engine::SevenZip, "")).collect(),
            parallelism: 1,
            delete_outer: false,
            folder_per_archive: true,
            vault_passwords: vec![],
        },
        quiet(),
    )
    .unwrap();
    assert_eq!(report.succeeded, 1, "{:?}", report.failures);
    assert!(report.failures.is_empty());
    let mut expected = vec![output.join("second"), output.join("第三层 继续处理")];
    expected.sort();
    let mut reported = report.outputs;
    reported.sort();
    assert_eq!(reported, expected);
    assert_eq!(children(&output), expected);
    assert_eq!(fs::read(output.join("second/done.txt")).unwrap(), b"terminal at third layer");
    assert_eq!(
        fs::read(output.join("第三层 继续处理/continued.txt")).unwrap(),
        b"terminal at fourth layer"
    );
    assert!(source.exists());
    assert_eq!(
        children(&temp),
        vec![temp.join(".FourLayerExtractor-engine")]
    );
}

#[test]
fn one_third_layer_keeps_shallow_and_deep_leaves_when_names_collide() {
    let case = Case::new();
    let temp = case.dir("temporary");
    let output = case.dir("output");
    let fourth_done = zip("marker.txt", b"terminal at fourth layer");
    let fifth = zip("marker.txt", b"terminal at fifth layer");
    let fourth_continues = zip("重复 名字😀.zip", &fifth);
    let third = zip_entries(&[
        ("重复 名字😀.zip", &fourth_done),
        ("不同第四层.zip", &fourth_continues),
    ]);
    let second = zip("第三层 总归档.zip", &third);
    let source = case.0.join("outer.zip");
    fs::write(&source, zip("second.zip", &second)).unwrap();
    let plan: Vec<_> = (1..=5).map(|n| layer(n, Engine::SevenZip, "")).collect();
    run_chain(
        engines(),
        &source,
        &output,
        &temp,
        &plan,
        &[],
        false,
        &quiet(),
    )
    .unwrap();
    let folder = output.join("不同第四层");
    let shallow = output.join("第三层 总归档");
    let mut expected = vec![folder.clone(), shallow.clone()];
    expected.sort();
    assert_eq!(children(&output), expected);
    assert_eq!(fs::read(shallow.join("marker.txt")).unwrap(), b"terminal at fourth layer");
    let files = children(&folder);
    assert_eq!(files, vec![folder.join("marker.txt")]);
    assert_eq!(fs::read(folder.join("marker.txt")).unwrap(), b"terminal at fifth layer");
    assert!(source.exists());
    assert_clean(&temp);
}

#[test]
fn terminal_branches_keep_original_trees_when_relative_paths_collide() {
    let case = Case::new();
    let temp = case.dir("temporary");
    let output = case.dir("output");
    let first = zip_entries(&[("game/bin/marker.txt", b"first bin"), ("marker.txt", b"first marker")]);
    let second = zip_entries(&[("game/bin/marker.txt", b"second bin"), ("marker.txt", b"second marker")]);
    let third = zip_entries(&[("a fourth.zip", &first), ("b fourth.zip", &second)]);
    let source = case.0.join("outer.zip");
    fs::write(&source, zip("second.zip", &zip("third.zip", &third))).unwrap();
    let plan: Vec<_> = (1..=4).map(|n| layer(n, Engine::SevenZip, "")).collect();
    run_chain(engines(), &source, &output, &temp, &plan, &[], false, &quiet()).unwrap();
    let folder = assert_only_folder(&output, "third");
    for (branch, marker, bin) in [
        ("a fourth_解压结果", b"first marker".as_slice(), b"first bin".as_slice()),
        ("b fourth_解压结果", b"second marker".as_slice(), b"second bin".as_slice()),
    ] {
        assert_eq!(fs::read(folder.join(branch).join("marker.txt")).unwrap(), marker);
        assert_eq!(fs::read(folder.join(branch).join("game/bin/marker.txt")).unwrap(), bin);
    }
    assert!(source.exists());
    assert_clean(&temp);
}
#[test]
fn terminal_branches_keep_case_distinct_directories_separate() {
    let case = Case::new();
    let temp = case.dir("temporary");
    let output = case.dir("output");
    let upper = zip("Folder/first.txt", b"upper");
    let lower = zip("folder/second.txt", b"lower");
    let third = zip_entries(&[("a fourth.zip", &upper), ("b fourth.zip", &lower)]);
    let source = case.0.join("outer.zip");
    fs::write(&source, zip("second.zip", &zip("third.zip", &third))).unwrap();
    let plan: Vec<_> = (1..=4).map(|n| layer(n, Engine::SevenZip, "")).collect();
    run_chain(engines(), &source, &output, &temp, &plan, &[], false, &quiet()).unwrap();
    let folder = assert_only_folder(&output, "third");
    assert_eq!(fs::read(folder.join("a fourth_解压结果/Folder/first.txt")).unwrap(), b"upper");
    assert_eq!(fs::read(folder.join("b fourth_解压结果/folder/second.txt")).unwrap(), b"lower");
    assert!(source.exists());
    assert_clean(&temp);
}

#[test]
fn terminal_branches_keep_file_and_directory_paths_separate() {
    let case = Case::new();
    let temp = case.dir("temporary");
    let output = case.dir("output");
    let file = zip("payload", b"file payload");
    let directory = zip("payload/child.txt", b"directory payload");
    let third = zip_entries(&[("a fourth.zip", &file), ("b fourth.zip", &directory)]);
    let source = case.0.join("outer.zip");
    fs::write(&source, zip("second.zip", &zip("third.zip", &third))).unwrap();
    let plan: Vec<_> = (1..=4).map(|n| layer(n, Engine::SevenZip, "")).collect();
    run_chain(engines(), &source, &output, &temp, &plan, &[], false, &quiet()).unwrap();
    let folder = assert_only_folder(&output, "third");
    assert_eq!(fs::read(folder.join("a fourth_解压结果/payload")).unwrap(), b"file payload");
    assert_eq!(fs::read(folder.join("b fourth_解压结果/payload/child.txt")).unwrap(), b"directory payload");
    assert!(source.exists());
    assert_clean(&temp);
}

#[test]
fn task_outputs_events_match_each_successful_index_and_actual_report_paths() {
    let case = Case::new();
    let temp = case.dir("temporary");
    let inputs: Vec<_> = ["输入；甲.zip", "broken.zip", "输入 乙😀.zip"]
        .into_iter()
        .map(|name| case.0.join(name))
        .collect();
    fs::write(&inputs[0], zip("first.txt", b"first task")).unwrap();
    fs::write(&inputs[1], b"not an archive").unwrap();
    fs::write(&inputs[2], zip("second.txt", b"second task")).unwrap();
    for folder_per_archive in [true, false] {
        let output = case.dir(if folder_per_archive {
            "folders"
        } else {
            "direct"
        });
        let events = Arc::new(Mutex::new(Vec::<Event>::new()));
        let captured = events.clone();
        let report = run_batch(
            Request {
                inputs: inputs.clone(),
                output: output.clone(),
                temp_base: temp.clone(),
                layers: vec![layer(1, Engine::SevenZip, "")],
                parallelism: 3,
                delete_outer: false,
                folder_per_archive,
                vault_passwords: vec![],
            },
            Arc::new(move |event| captured.lock().unwrap().push(event)),
        )
        .unwrap();
        assert_eq!(report.succeeded, 2, "{:?}", report.failures);
        assert_eq!(report.failures.len(), 1);
        assert_eq!(report.failures[0].0, inputs[1]);
        let events = events.lock().unwrap();
        let mut published = Vec::new();
        for (position, event) in events.iter().enumerate() {
            if let Event::TaskOutputs {
                index,
                input,
                outputs,
            } = event
            {
                assert!([0, 2].contains(index));
                assert_eq!(input, &inputs[*index]);
                let actual = if folder_per_archive {
                    output.join(inputs[*index].file_stem().unwrap())
                } else {
                    output.clone()
                };
                assert_eq!(outputs, &vec![actual.clone()]);
                assert!(actual.is_dir());
                let started = events
                    .iter()
                    .position(|event| {
                        matches!(event,
                    Event::Task { index: task, state, .. } if task == index && state == "解压中")
                    })
                    .unwrap();
                let completed = events
                    .iter()
                    .position(|event| {
                        matches!(event,
                    Event::Task { index: task, state, .. } if task == index && state == "完成")
                    })
                    .unwrap();
                assert!(started < position && position < completed);
                published.push((*index, actual));
            }
        }
        published.sort_by_key(|(index, _)| *index);
        assert_eq!(published.len(), 2, "one outputs event per successful task");
        assert_eq!(
            report.outputs,
            published
                .iter()
                .map(|(_, path)| path.clone())
                .collect::<Vec<_>>()
        );
        for (index, folder) in published {
            let (file, bytes) = if index == 0 {
                ("first.txt", b"first task".as_slice())
            } else {
                ("second.txt", b"second task".as_slice())
            };
            assert_eq!(fs::read(folder.join(file)).unwrap(), bytes);
        }
    }
}

#[test]
fn later_branch_failure_keeps_original_and_publishes_no_partial_third_layer_folders() {
    let case = Case::new();
    let temp = case.dir("temp");
    let output = case.dir("output");
    let preserved = output.join("keep.txt");
    fs::write(&preserved, b"previous result").unwrap();
    let fourth_good = zip("good.txt", b"completed branch");
    let third_good = zip("a fourth.zip", &fourth_good);
    let third_bad = zip("z fourth.zip", b"broken fourth archive");
    let second = zip_entries(&[("a third.zip", &third_good), ("z third.zip", &third_bad)]);
    let source = case.0.join("outer.zip");
    fs::write(&source, zip("second.zip", &second)).unwrap();
    let plan: Vec<_> = (1..=4).map(|n| layer(n, Engine::SevenZip, "")).collect();
    assert!(run_chain(
        engines(),
        &source,
        &output,
        &temp,
        &plan,
        &[],
        true,
        &quiet(),
    )
    .is_err());
    assert!(source.exists());
    assert_eq!(children(&output), vec![preserved.clone()]);
    assert_eq!(fs::read(preserved).unwrap(), b"previous result");
    assert_clean(&temp);
}

#[cfg(windows)]
#[test]
fn locked_final_source_rolls_back_reserved_result_folder_and_preserves_original() {
    use std::os::windows::fs::OpenOptionsExt;
    let case = Case::new();
    let temp = case.dir("temp");
    let output = case.dir("output");
    let source = case.0.join("rollback.zip");
    fs::write(
        &source,
        zip_entries(&[
            ("a copied first.txt", b"first result"),
            ("z locked.txt", b"locked result"),
        ]),
    )
    .unwrap();
    let held = Arc::new(Mutex::new(None::<File>));
    let captured = held.clone();
    let observed = Arc::new(AtomicUsize::new(0));
    let on_status = observed.clone();
    let scratch = temp.clone();
    let emit: Emit = Arc::new(move |event| {
        if matches!(event, Event::Status(ref text) if text == "正在整理最终文件…") {
            let leaf = all_files(&scratch)
                .into_iter()
                .find(|path| path.file_name().unwrap() == "z locked.txt")
                .expect("completed final source before publish");
            // Deny other reads, but allow task cleanup to delete this source.
            *captured.lock().unwrap() = Some(
                fs::OpenOptions::new()
                    .read(true)
                    .share_mode(2 | 4)
                    .open(leaf)
                    .unwrap(),
            );
            on_status.fetch_add(1, Ordering::SeqCst);
        }
    });
    assert!(run_chain(
        engines(),
        &source,
        &output,
        &temp,
        &[layer(1, Engine::SevenZip, "")],
        &[],
        true,
        &emit,
    )
    .is_err());
    assert_eq!(observed.load(Ordering::SeqCst), 1);
    drop(held.lock().unwrap().take());
    assert!(source.exists());
    assert!(
        children(&output).is_empty(),
        "empty reservation and partial results rolled back"
    );
    assert_clean(&temp);
}

#[test]
fn publication_merge_off_collision_preserves_original_and_existing_files() {
    let case = Case::new();
    let temp = case.dir("temporary");
    let output = case.dir("output");
    let source = case.0.join("outer.zip");
    fs::write(
        &source,
        zip_entries(&[
            ("a new.txt", b"new content"),
            ("z existing.txt", b"replacement"),
        ]),
    )
    .unwrap();
    fs::write(output.join("z existing.txt"), b"existing content").unwrap();
    assert!(run_chain_folder(
        engines(),
        &source,
        &output,
        &temp,
        &[layer(1, Engine::SevenZip, "")],
        &[],
        true,
        false,
        &quiet()
    )
    .is_err());
    assert!(source.exists());
    assert!(!output.join("a new.txt").exists());
    assert_eq!(
        fs::read(output.join("z existing.txt")).unwrap(),
        b"existing content"
    );
    assert_eq!(children(&output).len(), 1);
    assert_clean(&temp);
}

#[test]
fn stage_two_three_mp4_zip_names_and_four_sevenzip_keep_default_terminal_payload() {
    let case = Case::new();
    let temp = case.dir("temporary");
    let payload = case.dir("payload");
    let video = b"ftypisom ordinary terminal video";
    let nested = zip("inner.txt", b"explicit fifth layer");
    fs::write(payload.join("intro.mp4"), video).unwrap();
    fs::write(payload.join("nested.zip"), &nested).unwrap();
    let fourth = case.0.join("fourth.7z");
    let packed = Command::new(&engines().seven_zip)
        .current_dir(&payload)
        .args(["a", "-t7z", "-mx=0"])
        .arg(&fourth)
        .arg(".")
        .output()
        .unwrap();
    assert!(
        packed.status.success(),
        "{}",
        String::from_utf8_lossy(&packed.stderr)
    );
    let third = zip("fourth.7z", &fs::read(&fourth).unwrap());
    let second = zip("third.mp4", &third);
    let original = zip("second.mp4", &second);
    let source = case.0.join("outer.enc");
    fs::write(&source, &original).unwrap();
    for depth in [4, 5] {
        let output = case.dir(&format!("output-{depth}"));
        let messages = Arc::new(Mutex::new(Vec::<String>::new()));
        let captured = messages.clone();
        let emit: Emit = Arc::new(move |event| {
            if let Event::Log(text) = event {
                captured.lock().unwrap().push(text);
            }
        });
        let plan: Vec<_> = (1..=depth)
            .map(|number| layer(number, Engine::Auto, ""))
            .collect();
        run_chain(engines(), &source, &output, &temp, &plan, &[], false, &emit).unwrap();
        let folder = assert_only_folder(&output, "third");
        let files = all_files(&folder);
        assert_eq!(fs::read(folder.join("intro.mp4")).unwrap(), video);
        assert_eq!(fs::read(folder.join("nested.zip")).unwrap(), nested);
        assert!(!folder.join("inner.txt").exists());
        assert_eq!(files.len(), 2);
        let logs = messages.lock().unwrap();
        assert_eq!(
            logs.iter()
                .filter(|line| line.contains("临时归档仅改扩展名 .mp4 → .zip"))
                .count(),
            2
        );
        assert_eq!(
            logs.iter()
                .filter(|line| line.as_str() == "选用引擎：7-Zip")
                .count(),
            4
        );
        assert_eq!(fs::read(&source).unwrap(), original);
        assert_clean(&temp);
    }
}

#[test]
fn explicit_paranoia_choice_wins_over_common_zip_flow_at_every_layer() {
    let case = Case::new();
    let temp = case.dir("temporary");
    for explicit_layer in 1..=8 {
        let mut archive = zip("payload.txt", b"valid ZIP payload");
        for number in (2..=explicit_layer).rev() {
            archive = zip(&format!("stage-{number}.mp4"), &archive);
        }
        let source = case.0.join(format!("explicit-{explicit_layer}.zip"));
        let output = case.dir(&format!("output-{explicit_layer}"));
        fs::write(&source, &archive).unwrap();
        let messages = Arc::new(Mutex::new(Vec::<String>::new()));
        let captured = messages.clone();
        let emit: Emit = Arc::new(move |event| {
            if let Event::Log(text) = event {
                captured.lock().unwrap().push(text);
            }
        });
        let plan: Vec<_> = (1..=explicit_layer)
            .map(|number| {
                layer(
                    number,
                    if number == explicit_layer {
                        Engine::Paranoia
                    } else {
                        Engine::Auto
                    },
                    "",
                )
            })
            .collect();
        let error =
            run_chain(engines(), &source, &output, &temp, &plan, &[], true, &emit).unwrap_err();
        assert!(
            format!("{error:#}").contains(&format!("第 {explicit_layer} 层处理失败")),
            "{error:#}"
        );
        let logs = messages.lock().unwrap();
        let selections: Vec<_> = logs
            .iter()
            .filter(|line| line.starts_with("选用引擎："))
            .collect();
        assert_eq!(selections.len(), explicit_layer);
        assert_eq!(
            selections.last().unwrap().as_str(),
            format!("选用引擎：{}", Engine::Paranoia.label())
        );
        assert!(selections[..selections.len() - 1]
            .iter()
            .all(|line| line.as_str() == "选用引擎：7-Zip"));
        assert_eq!(
            fs::read(&source).unwrap(),
            archive,
            "original archive must survive explicit-engine failure"
        );
        assert!(children(&output).is_empty());
        assert_clean(&temp);
    }
}

#[test]
fn invalid_layer_and_ram_disk_parameters_do_not_touch_disks() {
    let case = Case::new();
    assert!(run_chain(
        engines(),
        &case.0.join("missing"),
        &case.0,
        &case.0,
        &[],
        &[],
        false,
        &quiet()
    )
    .is_err());
    assert!(platform::create_ram_disk(0, Some('Z')).is_err());
    assert!(platform::release_ram_disk("C:").is_err());
    assert!(platform::release_ram_disk("Z:\\").is_err());
    assert!(platform::open_url("not-a-url").is_err());
    let _ = platform::find_imdisk();
    let _ = platform::is_elevated();
}

#[test]
fn real_encrypted_pea_uses_process_scoped_unicode_password_windows() {
    let case = Case::new();
    let temp = case.dir("密码窗口临时");
    let pea = engines().pea_zip.parent().unwrap().join("pea.exe");
    let mut inputs = Vec::new();
    let passwords = ["中文 密码甲", "中文 密码乙"];
    for (index, password) in passwords.iter().enumerate() {
        let source = case.dir(&format!("source{index}"));
        let marker = source.join("marker.txt");
        fs::write(&marker, format!("PEA authenticated payload {index}")).unwrap();
        let mut child = Command::new(&pea)
            .current_dir(&source)
            .arg("PEA")
            .arg(source.join("encrypted"))
            .args([
                "0",
                "PCOMPRESS0",
                "NOALGO",
                "SHA256",
                "EAX256",
                "HIDDEN",
                password,
                "",
                "FROMCL",
            ])
            .arg(&marker)
            .spawn()
            .unwrap();
        let started = std::time::Instant::now();
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(
                    status.success(),
                    "PEA encrypted fixture creation failed: {status}"
                );
                break;
            }
            if started.elapsed() > std::time::Duration::from_secs(30) {
                let _ = child.kill();
                let _ = child.wait();
                panic!("PEA encrypted fixture creation timed out");
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        let archive = all_files(&source)
            .into_iter()
            .find(|p| {
                p.extension()
                    .map(|e| e.eq_ignore_ascii_case("pea"))
                    .unwrap_or(false)
            })
            .expect("encrypted PEA fixture missing");
        let bytes = fs::read(&archive).unwrap();
        assert!(!bytes.windows(10).any(|b| b == b"PEA authen"));
        inputs.push(archive);
    }
    let logs = Arc::new(Mutex::new(Vec::new()));
    let capture = logs.clone();
    let emit: Emit = Arc::new(move |event| capture.lock().unwrap().push(format!("{event:?}")));
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for index in 0..2 {
            let input = &inputs[index];
            let temp = &temp;
            let emit = &emit;
            let output = case.dir(&format!("result{index}"));
            let password = passwords[index];
            handles.push(scope.spawn(move || {
                run_chain(
                    engines(),
                    input,
                    &output,
                    temp,
                    &[layer(1, Engine::PeaZip, password)],
                    &[],
                    false,
                    emit,
                )
                .unwrap();
                let final_folder = assert_only_folder(&output, "encrypted");
                let files = all_files(&final_folder);
                assert_eq!(files.len(), 1);
                assert_eq!(
                    fs::read(&files[0]).unwrap(),
                    format!("PEA authenticated payload {index}").as_bytes()
                );
            }));
        }
        for handle in handles {
            handle.join().unwrap();
        }
    });
    let fallback = case.dir("PEA fallback");
    run_chain(
        engines(),
        &inputs[0],
        &fallback,
        &temp,
        &[layer(1, Engine::Auto, "wrong-pea-password")],
        &[passwords[0].to_owned()],
        false,
        &emit,
    )
    .unwrap();
    let final_folder = assert_only_folder(&fallback, "encrypted");
    let files = all_files(&final_folder);
    assert_eq!(files.len(), 1);
    assert_eq!(fs::read(&files[0]).unwrap(), b"PEA authenticated payload 0");
    let failed = case.dir("PEA failure");
    assert!(run_chain(
        engines(),
        &inputs[0],
        &failed,
        &temp,
        &[layer(1, Engine::PeaZip, "wrong-pea-password")],
        &[],
        true,
        &emit
    )
    .is_err());
    assert!(inputs[0].exists());
    assert_eq!(fs::read_dir(&failed).unwrap().count(), 0);
    assert_clean(&temp);
    let logs = logs.lock().unwrap().join("\n");
    assert!(
        logs.contains("自动填写密码 1 次"),
        "password automation was not observed: {logs}"
    );
    for password in passwords {
        assert!(!logs.contains(password));
    }
    eprintln!(
        "encrypted PEA evidence: {}",
        logs.lines()
            .filter(|s| s.contains("自动填写密码") || s.contains("引擎进程"))
            .collect::<Vec<_>>()
            .join(" | ")
    );
    assert_clean(&temp);
}

fn assert_fixture_penultimate_name(actual_depth: usize, configured_numbers: &[usize]) {
    assert!((1..=8).contains(&actual_depth));
    assert!(configured_numbers.len() >= actual_depth);
    let case = Case::new();
    let temp = case.dir("temporary");
    let output = case.dir("output");
    let archive_names: Vec<_> = (1..=actual_depth)
        .map(|number| format!("归档 第{number}层😀.tar.zip"))
        .collect();
    let mut original = zip_entries_with_directories(
        &["empty-root/", "raw tree/empty-leaf/"],
        &[
            ("raw tree/leaf.txt", b"terminal leaf"),
            ("top.txt", b"terminal root"),
        ],
    );
    for index in (1..actual_depth).rev() {
        original = zip_entries(&[
            (&archive_names[index], &original),
            ("readme.txt", b"earlier layer attachment"),
        ]);
    }
    let source = case.0.join(&archive_names[0]);
    fs::write(&source, &original).unwrap();
    let plan: Vec<_> = configured_numbers
        .iter()
        .map(|&number| layer(number, Engine::SevenZip, ""))
        .collect();
    let events = Arc::new(Mutex::new(Vec::<Event>::new()));
    let captured = events.clone();
    let emit: Emit = Arc::new(move |event| captured.lock().unwrap().push(event));
    run_chain(engines(), &source, &output, &temp, &plan, &[], false, &emit).unwrap();

    let parent_name = &archive_names[actual_depth.saturating_sub(2)];
    let expected_name = Path::new(parent_name)
        .file_stem()
        .unwrap()
        .to_str()
        .unwrap();
    let folder = assert_only_folder(&output, expected_name);
    assert_eq!(
        children(&folder),
        vec![
            folder.join("empty-root"),
            folder.join("raw tree"),
            folder.join("top.txt")
        ],
        "only the final tree may be published at actual depth {actual_depth}"
    );
    assert_eq!(
        all_files(&folder),
        vec![folder.join("raw tree/leaf.txt"), folder.join("top.txt")]
    );
    assert_eq!(
        fs::read(folder.join("raw tree/leaf.txt")).unwrap(),
        b"terminal leaf"
    );
    assert_eq!(fs::read(folder.join("top.txt")).unwrap(), b"terminal root");
    assert!(children(&folder.join("empty-root")).is_empty());
    assert!(children(&folder.join("raw tree/empty-leaf")).is_empty());
    assert!(!folder.join("readme.txt").exists());
    let processed: std::collections::BTreeSet<_> = events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|event| match event {
            Event::WorkProgress(progress)
                if progress.phase == "extract"
                    && progress.unit == "percent"
                    && progress.finished =>
            {
                progress.layer
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        processed,
        configured_numbers[..actual_depth].iter().copied().collect(),
        "configured labels must not manufacture extra processed layers"
    );
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_clean(&temp);
}

#[test]
fn penultimate_archive_name_tracks_each_depth_one_through_eight() {
    for actual_depth in 1..=8 {
        let numbers: Vec<_> = (1..=actual_depth).collect();
        assert_fixture_penultimate_name(actual_depth, &numbers);
    }
}

#[test]
fn eight_enabled_layers_use_actual_second_and_fifth_termination_depth() {
    let numbers: Vec<_> = (1..=8).collect();
    for actual_depth in [2, 5] {
        assert_fixture_penultimate_name(actual_depth, &numbers);
    }
}

#[test]
fn non_contiguous_layer_numbers_use_archive_processing_sequence() {
    for (actual_depth, numbers) in [
        (3, vec![1, 3, 5]),
        (3, vec![2, 4, 6, 8]),
        (4, vec![2, 4, 6, 8]),
    ] {
        assert_fixture_penultimate_name(actual_depth, &numbers);
    }
}

#[test]
fn multiple_penultimate_parents_keep_each_terminal_branch_tree_separate() {
    for depth in [4, 6, 8] {
        let case = Case::new();
        let temp = case.dir("temporary");
        let output = case.dir("output");
        let terminal = |payload: &[u8]| {
            zip_entries_with_directories(
                &["empty/", "game/empty/"],
                &[("game/bin/marker.txt", payload), ("marker.txt", payload)],
            )
        };
        let alpha_first = terminal(b"alpha first");
        let alpha_second = terminal(b"alpha second");
        let beta_first = terminal(b"beta first");
        let beta_second = terminal(b"beta second");
        let parent = |first: &[u8], second: &[u8]| {
            zip_entries(&[
                ("first.zip", first),
                ("second.zip", second),
                ("解压说明.txt", b"must not survive publication"),
            ])
        };
        let alpha = parent(&alpha_first, &alpha_second);
        let beta = parent(&beta_first, &beta_second);
        let alpha_name = format!("父归档甲 第{}层😀.tar.zip", depth - 1);
        let beta_name = format!("父归档乙 第{}层😀.tar.zip", depth - 1);
        let mut original = zip_entries(&[(&alpha_name, &alpha), (&beta_name, &beta)]);
        for number in (2..depth - 1).rev() {
            original = zip_entries(&[
                (&format!("wrapper-layer-{number}.zip"), &original),
                ("readme.txt", b"must not publish"),
            ]);
        }
        let source = case.0.join("outer.zip");
        fs::write(&source, &original).unwrap();
        let plan: Vec<_> = (1..=depth)
            .map(|number| layer(number, Engine::SevenZip, ""))
            .collect();
        run_chain(
            engines(),
            &source,
            &output,
            &temp,
            &plan,
            &[],
            false,
            &quiet(),
        )
        .unwrap();

        let alpha_folder = output.join(Path::new(&alpha_name).file_stem().unwrap());
        let beta_folder = output.join(Path::new(&beta_name).file_stem().unwrap());
        let mut expected_folders = vec![alpha_folder.clone(), beta_folder.clone()];
        expected_folders.sort();
        assert_eq!(
            children(&output),
            expected_folders,
            "separate parents at actual depth {depth}"
        );
        let mut parents = vec![
            (
                alpha_name.as_str(),
                &alpha_folder,
                b"alpha first".as_slice(),
                b"alpha second".as_slice(),
            ),
            (
                beta_name.as_str(),
                &beta_folder,
                b"beta first".as_slice(),
                b"beta second".as_slice(),
            ),
        ];
        parents.sort_by_key(|parent| parent.0);
        for (index, (_, folder, first, second)) in parents.into_iter().enumerate() {
            let suffix = if index == 0 {
                String::new()
            } else {
                format!(" ({})", index + 1)
            };
            let first_branch = format!("first_解压结果{suffix}");
            let second_branch = format!("second_解压结果{suffix}");
            assert_eq!(
                children(folder),
                vec![folder.join(&first_branch), folder.join(&second_branch)]
            );
            for (branch, payload) in [(first_branch, first), (second_branch, second)] {
                let tree = folder.join(branch);
                assert_eq!(
                    children(&tree),
                    vec![
                        tree.join("empty"),
                        tree.join("game"),
                        tree.join("marker.txt")
                    ]
                );
                assert_eq!(fs::read(tree.join("marker.txt")).unwrap(), payload);
                assert_eq!(fs::read(tree.join("game/bin/marker.txt")).unwrap(), payload);
                assert!(children(&tree.join("empty")).is_empty());
                assert!(children(&tree.join("game/empty")).is_empty());
                assert_eq!(all_files(&tree).len(), 2);
                assert!(!tree.join("解压说明.txt").exists());
            }
            assert_eq!(all_files(folder).len(), 4);
        }
        assert_eq!(fs::read(&source).unwrap(), original);
        assert_clean(&temp);
    }
}

// These regressions detect recursive discovery and loss of shallow terminal branches.
#[test]
fn stop246_content_tree_keeps_internal_archives_at_third_layer() {
    for enabled in [4, 8] {
        let case = Case::new();
        let temp = case.dir("temporary");
        let output = case.dir("output");
        let internal = zip("asset.dat", b"internal asset");
        let content = zip_entries_with_directories(
            &["game/empty/"],
            &[("game/content.dat", b"game content"), ("game/assets.zip", &internal), ("cover.jpg", b"image")],
        );
        let original = zip("second.zip", &zip("third.zip", &content));
        let source = case.0.join("outer.zip");
        fs::write(&source, &original).unwrap();
        let events = Arc::new(Mutex::new(Vec::<Event>::new()));
        let captured = events.clone();
        let emit: Emit = Arc::new(move |event| captured.lock().unwrap().push(event));
        let plan: Vec<_> = (1..=enabled).map(|n| layer(n, Engine::SevenZip, "")).collect();
        run_chain(engines(), &source, &output, &temp, &plan, &[], false, &emit).unwrap();
        let folder = assert_only_folder(&output, "second");
        assert_eq!(fs::read(folder.join("game/assets.zip")).unwrap(), internal);
        assert_eq!(fs::read(folder.join("game/content.dat")).unwrap(), b"game content");
        assert_eq!(fs::read(folder.join("cover.jpg")).unwrap(), b"image");
        assert!(children(&folder.join("game/empty")).is_empty());
        assert_eq!(all_files(&folder).len(), 3);
        let processed: std::collections::BTreeSet<_> = events.lock().unwrap().iter().filter_map(|e| match e {
            Event::WorkProgress(p) if p.phase == "extract" && p.unit == "percent" && p.finished => p.layer,
            _ => None,
        }).collect();
        assert_eq!(processed, [1, 2, 3].into_iter().collect());
        assert_eq!(fs::read(&source).unwrap(), original);
        assert_clean(&temp);
    }
}

#[test]
fn stop246_plain_content_and_numbered_guides_block_root_archive() {
    for name in ["content.dat", "photo.jpg", "other.txt", "解压教程 (2).txt", "video.mp4", "document.docx"] {
        for folder_mode in [true, false] {
            let case = Case::new();
            let temp = case.dir("temporary");
            let output = case.dir("output");
            let next = zip("leaf.txt", b"do not unpack");
            let original = zip_entries(&[("next.zip", &next), (name, b"ordinary content")]);
            let source = case.0.join("outer.zip");
            fs::write(&source, &original).unwrap();
            let plan: Vec<_> = (1..=4).map(|n| layer(n, Engine::SevenZip, "")).collect();
            run_chain_folder(engines(), &source, &output, &temp, &plan, &[], false, folder_mode, &quiet()).unwrap();
            let root = if folder_mode { assert_only_folder(&output, "outer") } else { output };
            assert_eq!(fs::read(root.join("next.zip")).unwrap(), next);
            assert_eq!(fs::read(root.join(name)).unwrap(), b"ordinary content");
            assert_eq!(all_files(&root).len(), 2);
            assert_eq!(fs::read(&source).unwrap(), original);
            assert_clean(&temp);
        }
    }
}

#[test]
fn stop246_exact_case_insensitive_guides_allow_wrapper_without_leaking() {
    let case = Case::new();
    let temp = case.dir("temporary");
    let output = case.dir("output");
    let next = zip("leaf.txt", b"terminal content");
    let original = zip_entries(&[("next.zip", &next), ("README.TXT", b"guide"), ("ReadMe.Md", b"guide"), ("解压教程.txt", b"guide"), ("解压说明.txt", b"guide"), ("解压密码.txt", b"guide"), ("密码.txt", b"guide")]);
    let source = case.0.join("outer.zip");
    fs::write(&source, &original).unwrap();
    let plan: Vec<_> = (1..=8).map(|n| layer(n, Engine::SevenZip, "")).collect();
    run_chain(engines(), &source, &output, &temp, &plan, &[], false, &quiet()).unwrap();
    let root = assert_only_folder(&output, "outer");
    assert_eq!(children(&root), vec![root.join("leaf.txt")]);
    assert_eq!(fs::read(root.join("leaf.txt")).unwrap(), b"terminal content");
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_clean(&temp);
}

#[test]
fn stop246_real_directory_is_not_transparent_even_when_empty() {
    for empty in [true, false] {
        let case = Case::new();
        let temp = case.dir("temporary");
        let output = case.dir("output");
        let next = zip("leaf.txt", b"not reached");
        let original = if empty {
            zip_entries_with_directories(&["empty/"], &[("next.zip", &next)])
        } else {
            zip("wrapper/next.zip", &next)
        };
        let source = case.0.join("outer.zip");
        fs::write(&source, &original).unwrap();
        let plan: Vec<_> = (1..=4).map(|n| layer(n, Engine::SevenZip, "")).collect();
        run_chain(engines(), &source, &output, &temp, &plan, &[], false, &quiet()).unwrap();
        let root = assert_only_folder(&output, "outer");
        let path = if empty { "next.zip" } else { "wrapper/next.zip" };
        assert_eq!(fs::read(root.join(path)).unwrap(), next);
        if empty { assert!(children(&root.join("empty")).is_empty()); }
        assert_eq!(fs::read(&source).unwrap(), original);
        assert_clean(&temp);
    }
}

#[test]
fn stop246_mixed_depth_leaves_and_task_outputs_survive_in_both_modes() {
    for folder_mode in [true, false] {
        let case = Case::new();
        let temp = case.dir("temporary");
        let output = case.dir("output");
        let shallow = zip("shallow.txt", b"shallow leaf");
        let deep = zip("deep.txt", b"deep leaf");
        let middle = zip_entries(&[("deep.zip", &deep), ("readme.txt", b"wrapper only")]);
        let second = zip_entries(&[("shallow.zip", &shallow), ("middle.zip", &middle)]);
        let original = zip("second.zip", &second);
        let source = case.0.join("outer.zip");
        fs::write(&source, &original).unwrap();
        let events = Arc::new(Mutex::new(Vec::<Event>::new()));
        let captured = events.clone();
        let report = run_batch(Request {
            inputs: vec![source.clone()], output: output.clone(), temp_base: temp.clone(),
            layers: (1..=8).map(|n| layer(n, Engine::SevenZip, "")).collect(),
            parallelism: 1, delete_outer: false, folder_per_archive: folder_mode, vault_passwords: vec![],
        }, Arc::new(move |event| captured.lock().unwrap().push(event))).unwrap();
        assert_eq!(report.succeeded, 1, "{:?}", report.failures);
        assert!(report.failures.is_empty());
        let mut expected = if folder_mode { vec![output.join("second"), output.join("middle")] } else { vec![output.clone()] };
        expected.sort();
        let mut actual = report.outputs.clone(); actual.sort();
        assert_eq!(actual, expected);
        let shallow_root = if folder_mode { output.join("second") } else { output.clone() };
        let deep_root = if folder_mode { output.join("middle") } else { output.clone() };
        assert_eq!(fs::read(shallow_root.join("shallow.txt")).unwrap(), b"shallow leaf");
        assert_eq!(fs::read(deep_root.join("deep.txt")).unwrap(), b"deep leaf");
        assert_eq!(all_files(&output).len(), 2);
        let outputs: Vec<_> = events.lock().unwrap().iter().filter_map(|e| match e { Event::TaskOutputs {index, input, outputs} => Some((*index, input.clone(), outputs.clone())), _ => None }).collect();
        assert_eq!(outputs, vec![(0, source.clone(), report.outputs)]);
        assert_eq!(fs::read(&source).unwrap(), original);
        assert_eq!(children(&temp), vec![temp.join(".FourLayerExtractor-engine")]);
    }
}

#[test]
fn stop246_all_root_archives_continue_and_corrupt_explicit_archive_fails() {
    for corrupt in [false, true] {
        let case = Case::new();
        let temp = case.dir("temporary");
        let output = case.dir("output");
        let a = zip("a.txt", b"branch a");
        let b = if corrupt { b"broken explicit archive".to_vec() } else { zip("b.txt", b"branch b") };
        let original = zip_entries(&[("a.zip", &a), ("b.zip", &b)]);
        let source = case.0.join("outer.zip");
        fs::write(&source, &original).unwrap();
        let plan: Vec<_> = (1..=8).map(|n| layer(n, Engine::SevenZip, "")).collect();
        let result = run_chain(engines(), &source, &output, &temp, &plan, &[], true, &quiet());
        if corrupt {
            assert!(result.is_err());
            assert_eq!(fs::read(&source).unwrap(), original);
            assert!(children(&output).is_empty());
        } else {
            result.unwrap();
            let root = assert_only_folder(&output, "outer");
            assert_eq!(fs::read(root.join("a_解压结果/a.txt")).unwrap(), b"branch a");
            assert_eq!(fs::read(root.join("b_解压结果/b.txt")).unwrap(), b"branch b");
            assert_eq!(all_files(&root).len(), 2);
            assert!(!source.exists());
        }
        assert_clean(&temp);
    }
}

#[test]
fn stop246_pea_generated_wrapper_is_removed_once_but_real_archive_directory_stops() {
    let case = Case::new();
    let temp = case.dir("temporary");
    let source = case.dir("source");
    let content = source.join("archive");
    fs::create_dir_all(content.join("empty")).unwrap();
    let next = zip("leaf.txt", b"internal archive stays packed");
    fs::write(content.join("next.zip"), &next).unwrap();
    fs::write(content.join("content.dat"), b"real PEA content").unwrap();
    let pea = engines().pea_zip.parent().unwrap().join("pea.exe");
    let mut child = Command::new(pea).current_dir(&source)
        .arg("PEA").arg(source.join("content"))
        .args(["0", "PCOMPRESS0", "NOALGO", "SHA256", "EAX256", "HIDDEN", "fixture-password", "", "FROMCL"])
        .arg(&content).spawn().unwrap();
    let started = std::time::Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "PEA fixture creation failed: {status}");
            break;
        }
        if started.elapsed() > std::time::Duration::from_secs(30) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("PEA fixture creation timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    let input = source.join("content.pea");
    let original = fs::read(&input).unwrap();
    for enabled in [4, 8] {
        let output = case.dir(&format!("output-{enabled}"));
        let plan: Vec<_> = (1..=enabled).map(|n| layer(n, Engine::Auto, "fixture-password")).collect();
        let events = Arc::new(Mutex::new(Vec::<Event>::new()));
        let captured = events.clone();
        let emit: Emit = Arc::new(move |event| captured.lock().unwrap().push(event));
        run_chain(engines(), &input, &output, &temp, &plan, &[], false, &emit).unwrap();
        let root = assert_only_folder(&output, "content");
        assert_eq!(children(&root), vec![root.join("archive")]);
        assert_eq!(fs::read(root.join("archive/next.zip")).unwrap(), next);
        assert_eq!(fs::read(root.join("archive/content.dat")).unwrap(), b"real PEA content");
        assert!(children(&root.join("archive/empty")).is_empty());
        assert_eq!(all_files(&root).len(), 2);
        assert!(events.lock().unwrap().iter().any(|e| matches!(e, Event::Log(text) if text.contains("内容目录"))));
        assert!(!events.lock().unwrap().iter().any(|e| matches!(e, Event::WorkProgress(p) if p.phase == "extract" && p.layer == Some(2))));
        assert_eq!(fs::read(&input).unwrap(), original);
        assert_clean(&temp);
    }
}
