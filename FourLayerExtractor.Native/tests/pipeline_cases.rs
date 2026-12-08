use fourlayer_native::{
    model::{Emit, Engine, Event, Layer, Request},
    pipeline::{run_batch, run_chain, Engines},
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
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("pipeline-case-{}", Uuid::new_v4().simple()));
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
    ENGINES.get_or_init(|| {
        Engines::prepare(&Path::new(env!("CARGO_MANIFEST_DIR")).join("target/pipeline-engines"))
            .unwrap()
    })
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
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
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
    let final_folder = assert_only_folder(&output, "layer3");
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
    let final_folder = assert_only_folder(&output, "second");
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
fn third_layer_branches_with_duplicate_names_stay_separate_and_keep_descendant_groups() {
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
        ("left/同名 第三层😀.zip", &third_a),
        ("right/同名 第三层😀.zip", &third_b),
        ("独立 第三层.tar.zip", &distinct),
    ]);
    let second_b = zip("同名 第三层😀.zip", &third_c);
    let source = case.0.join("outer.zip");
    fs::write(
        &source,
        zip_entries(&[("第二层甲.zip", &second_a), ("第二层乙.zip", &second_b)]),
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
fn concurrent_batch_uses_shared_parent_and_numbers_duplicate_third_layer_names() {
    let case = Case::new();
    let temp = case.dir("temporary");
    let output = case.dir("output");
    let existing = output.join("第三层 包😀");
    fs::create_dir(&existing).unwrap();
    fs::write(existing.join("keep.txt"), b"pre-existing result").unwrap();
    let mut inputs = Vec::new();
    for index in 0..4 {
        let source = case.0.join(format!("最外层任务{index}.zip"));
        let third = zip("最终.txt", format!("task payload {index}").as_bytes());
        let second = zip("第三层 包😀.zip", &third);
        fs::write(&source, zip(&format!("第二层{index}.zip"), &second)).unwrap();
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
        .map(|suffix| output.join(format!("第三层 包😀 ({suffix})")))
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
fn mixed_depth_third_layer_sources_keep_both_terminal_and_continuing_results() {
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
            vault_passwords: vec![],
        },
        quiet(),
    )
    .unwrap();
    assert_eq!(report.succeeded, 1, "{:?}", report.failures);
    assert!(report.failures.is_empty());
    let mut expected = vec![
        output.join("第三层 已完成😀"),
        output.join("第三层 继续处理"),
    ];
    expected.sort();
    let mut reported = report.outputs;
    reported.sort();
    assert_eq!(reported, expected);
    assert_eq!(children(&output), expected);
    assert_eq!(
        fs::read(output.join("第三层 已完成😀/done.txt")).unwrap(),
        b"terminal at third layer"
    );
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
fn one_third_layer_keeps_mixed_fourth_and_fifth_layer_results_with_local_name_collisions() {
    let case = Case::new();
    let temp = case.dir("temporary");
    let output = case.dir("output");
    let fourth_done = zip("marker.txt", b"terminal at fourth layer");
    let fifth = zip("marker.txt", b"terminal at fifth layer");
    let fourth_continues = zip("重复 名字😀.zip", &fifth);
    let third = zip_entries(&[
        ("ended/重复 名字😀.zip", &fourth_done),
        ("continuing/不同第四层.zip", &fourth_continues),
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
    let folder = assert_only_folder(&output, "第三层 总归档");
    let branches = children(&folder);
    assert_eq!(
        branches.len(),
        2,
        "terminal roots get distinct local subfolders"
    );
    assert!(branches.iter().all(|path| path.is_dir()));
    let files = all_files(&folder);
    assert_eq!(files.len(), 2);
    assert!(files
        .iter()
        .all(|path| path.file_name().unwrap() == "marker.txt"));
    let mut payloads: Vec<_> = files
        .into_iter()
        .map(|path| fs::read(path).unwrap())
        .collect();
    payloads.sort();
    let mut expected = vec![
        b"terminal at fourth layer".to_vec(),
        b"terminal at fifth layer".to_vec(),
    ];
    expected.sort();
    assert_eq!(payloads, expected, "neither branch is lost or overwritten");
    assert!(source.exists());
    assert_clean(&temp);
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
