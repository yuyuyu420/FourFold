use crate::{
    crypto,
    model::{BatchReport, Emit, Engine, Event, Layer, Request},
    platform::{EngineCacheLock, PasswordWindows, ProcessFamily},
    progress::{self, ConsoleFrames, Reporter},
};
use anyhow::{anyhow, bail, ensure, Context, Result};
use std::{
    collections::{BTreeMap, HashSet},
    ffi::{OsStr, OsString},
    fs::{self, File, OpenOptions},
    io::{self, BufReader, Cursor, Read, Seek, SeekFrom, Write},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant, SystemTime},
};
use uuid::Uuid;

static ENGINE_GATE: Mutex<()> = Mutex::new(());
static PUBLISH_GATE: Mutex<()> = Mutex::new(());
const PORTABLE: &str = "peazip_portable-11.4.0.WIN64";
const EMBEDDED: &[u8] =
    include_bytes!("../../FourLayerExtractor/vendor/peazip_portable-11.4.0.WIN64.zip");

#[derive(Clone, Debug)]
pub struct Engines {
    pub pea_zip: PathBuf,
    pub seven_zip: PathBuf,
}

struct Scratch {
    path: PathBuf,
    emit: Option<Emit>,
}
impl Scratch {
    fn new(base: &Path, prefix: &str, emit: Option<Emit>) -> Result<Self> {
        fs::create_dir_all(base).with_context(|| format!("创建临时目录 {}", base.display()))?;
        loop {
            let path = base.join(format!("{prefix}{}", Uuid::new_v4().simple()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self { path, emit }),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e).context("创建独立任务目录失败"),
            }
        }
    }
}
fn remove_tree(path: &Path) -> io::Result<()> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if metadata.permissions().readonly() {
        let mut permissions = metadata.permissions();
        permissions.set_readonly(false);
        fs::set_permissions(path, permissions)?;
    }
    if metadata.is_dir() && metadata.file_attributes() & 0x400 == 0 {
        for entry in fs::read_dir(path)? {
            remove_tree(&entry?.path())?;
        }
        fs::remove_dir(path)
    } else {
        if metadata.is_dir() {
            fs::remove_dir(path)
        } else {
            fs::remove_file(path)
        }
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        for attempt in 0..4 {
            match remove_tree(&self.path) {
                Ok(()) => return,
                Err(e) if attempt == 3 => {
                    if let Some(emit) = &self.emit {
                        emit(Event::Log(format!(
                            "临时目录清理失败 {}：{e}",
                            self.path.display()
                        )));
                    }
                }
                Err(_) => thread::sleep(Duration::from_millis(50)),
            }
        }
    }
}

fn unpack_embedded(bytes: &[u8], destination: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).context("读取内置 ZIP 引擎失败")?;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).context("读取内置引擎条目失败")?;
        let relative = entry.enclosed_name().context("内置 ZIP 含越界路径")?;
        ensure!(!relative.as_os_str().is_empty(), "内置 ZIP 含空路径");
        ensure!(
            entry
                .unix_mode()
                .map(|m| m & 0o170000 != 0o120000)
                .unwrap_or(true),
            "内置 ZIP 含符号链接"
        );
        let target = destination.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&target)?;
        } else {
            fs::create_dir_all(target.parent().context("内置文件缺少父目录")?)?;
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target)
                .with_context(|| format!("释放内置文件 {}", target.display()))?;
            io::copy(&mut entry, &mut file).context("释放内置引擎失败")?;
        }
    }
    Ok(())
}
impl Engines {
    pub fn prepare(temp_base: &Path) -> Result<Self> {
        let _guard = ENGINE_GATE.lock().map_err(|_| anyhow!("引擎缓存锁异常"))?;
        let base = std::path::absolute(temp_base)?;
        fs::create_dir_all(&base)?;
        let _cache_lock = EngineCacheLock::acquire(&base)?;
        let cache = base.join(".FourLayerExtractor-engine");
        let root = cache.join(PORTABLE);
        let result = Self {
            pea_zip: root.join("peazip.exe"),
            seven_zip: root.join("res/bin/7z/7z.exe"),
        };
        let ready = || {
            cache.join(".native-ready").is_file()
                && result.pea_zip.is_file()
                && result.seven_zip.is_file()
                && root.join("res/bin/7z/7z.dll").is_file()
                && root.join("pea.exe").is_file()
        };
        if ready() {
            return Ok(result);
        }
        if cache.exists() {
            remove_tree(&cache).context("清理不完整的内置引擎缓存失败")?;
        }
        let stage = Scratch::new(&base, ".FourLayerExtractor-engine-stage-", None)?;
        unpack_embedded(EMBEDDED, &stage.path)?;
        fs::write(stage.path.join(".native-ready"), b"PeaZip 11.4.0 native\n")?;
        match fs::rename(&stage.path, &cache) {
            Ok(()) => (),
            Err(_) if ready() => (),
            Err(e) => return Err(e).context("发布内置引擎缓存失败"),
        }
        ensure!(ready(), "内置 PeaZip / 7-Zip 文件缺失");
        Ok(result)
    }
}

fn redact(text: &str, secrets: &[String]) -> String {
    let mut clean = text.to_owned();
    for secret in secrets {
        if !secret.is_empty() {
            clean = clean.replace(secret, "[已隐藏]");
        }
    }
    clean
}
fn protected_emit(emit: &Emit, layers: &[Layer], vault: &[String]) -> Emit {
    let mut secrets: Vec<_> = layers
        .iter()
        .map(|l| l.password.clone())
        .chain(vault.iter().cloned())
        .filter(|p| !p.is_empty())
        .collect();
    secrets.sort_by_key(|p| std::cmp::Reverse(p.len()));
    secrets.dedup();
    let emit = emit.clone();
    Arc::new(move |event| {
        emit(match event {
            Event::Log(s) => Event::Log(redact(&s, &secrets)),
            Event::Status(s) => Event::Status(redact(&s, &secrets)),
            Event::Task {
                index,
                state,
                detail,
            } => Event::Task {
                index,
                state: redact(&state, &secrets),
                detail: redact(&detail, &secrets),
            },
            Event::Bytes { delta } => Event::Bytes { delta },
            other => other,
        })
    })
}
fn validate_layers(layers: &[Layer]) -> Result<()> {
    ensure!((1..=8).contains(&layers.len()), "请选择 1 至 8 层解压步骤");
    Ok(())
}
fn archive_name(path: &Path) -> String {
    let name = path
        .file_stem()
        .unwrap_or(OsStr::new("archive"))
        .to_string_lossy()
        .into_owned();
    if name.trim().is_empty() {
        "archive".into()
    } else {
        name
    }
}
fn reserve_target(parent: &Path, name: &str) -> Result<PathBuf> {
    for suffix in 1usize.. {
        let path = parent.join(if suffix == 1 {
            name.to_owned()
        } else {
            format!("{name} ({suffix})")
        });
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).with_context(|| format!("预留输出目录 {}", path.display())),
        }
    }
    unreachable!()
}

pub fn run_batch(request: Request, emit: Emit) -> Result<BatchReport> {
    validate_layers(&request.layers)?;
    ensure!(!request.inputs.is_empty(), "没有输入文件");
    fs::create_dir_all(&request.output).context("创建批量输出目录失败")?;
    let emit = protected_emit(&emit, &request.layers, &request.vault_passwords);
    emit(Event::Status("正在准备内置解压引擎…".into()));
    let engines = Engines::prepare(&request.temp_base)?;
    let total = request.inputs.len();
    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::new());
    let progress = Mutex::new(0usize);
    let workers = request.parallelism.clamp(1, 4).min(total);
    emit(Event::Progress { finished: 0, total });
    thread::scope(|scope| -> Result<()> {
        let mut handles = Vec::new();
        for _ in 0..workers {
            handles.push(scope.spawn(|| loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                if index >= total {
                    break;
                }
                let input = &request.inputs[index];
                emit(Event::Task {
                    index,
                    state: "解压中".into(),
                    detail: input.display().to_string(),
                });
                let result = run_chain_outputs(
                    &engines,
                    input,
                    &request.output,
                    &request.temp_base,
                    &request.layers,
                    &request.vault_passwords,
                    request.delete_outer,
                    request.folder_per_archive,
                    &emit,
                    index,
                );
                match &result {
                    Ok(outputs) => {
                        emit(Event::TaskOutputs {
                            index,
                            input: input.clone(),
                            outputs: outputs.clone(),
                        });
                        emit(Event::Task {
                            index,
                            state: "完成".into(),
                            detail: outputs
                                .iter()
                                .map(|p| p.display().to_string())
                                .collect::<Vec<_>>()
                                .join("；"),
                        });
                    }
                    Err(e) => {
                        emit(Event::Task {
                            index,
                            state: "失败".into(),
                            detail: format!("{e:#}"),
                        });
                    }
                }
                results
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push((index, result.map_err(|e| format!("{e:#}"))));
                let mut finished = progress.lock().unwrap_or_else(|e| e.into_inner());
                *finished += 1;
                emit(Event::Progress {
                    finished: *finished,
                    total,
                });
            }));
        }
        for handle in handles {
            if handle.join().is_err() {
                bail!("批量解压线程异常退出");
            }
        }
        Ok(())
    })?;
    let mut rows = results
        .into_inner()
        .map_err(|_| anyhow!("批量结果锁异常"))?;
    rows.sort_by_key(|r| r.0);
    let mut report = BatchReport::default();
    let mut secrets: Vec<_> = request
        .layers
        .iter()
        .map(|l| l.password.clone())
        .chain(request.vault_passwords.iter().cloned())
        .collect();
    secrets.sort_by_key(|p| std::cmp::Reverse(p.len()));
    for (index, result) in rows {
        match result {
            Ok(outputs) => {
                report.succeeded += 1;
                report.outputs.extend(outputs);
            }
            Err(e) => report
                .failures
                .push((request.inputs[index].clone(), redact(&e, &secrets))),
        }
    }
    emit(Event::Status(format!(
        "解压结束：成功 {}，失败 {}",
        report.succeeded,
        report.failures.len()
    )));
    Ok(report)
}

fn tree(path: &Path) -> Result<Vec<PathBuf>> {
    tree_reported(path, None)
}

fn tree_reported(path: &Path, progress: Option<&Arc<Reporter>>) -> Result<Vec<PathBuf>> {
    let mut result = Vec::new();
    let mut pending = vec![path.to_owned()];
    while let Some(directory) = pending.pop() {
        for item in
            fs::read_dir(&directory).with_context(|| format!("读取目录 {}", directory.display()))?
        {
            let item = item?;
            let path = item.path();
            let metadata = fs::symlink_metadata(&path)?;
            ensure!(
                metadata.file_attributes() & 0x400 == 0,
                "解压结果含重解析点：{}",
                path.display()
            );
            if metadata.is_dir() {
                pending.push(path.clone());
            }
            result.push(path);
            if let Some(progress) = progress { progress.advance(1); }
        }
    }
    result.sort();
    Ok(result)
}
fn archives(roots: &[PathBuf], emit: &Emit) -> Result<Vec<PathBuf>> {
    let progress = Reporter::new(emit, "scan", "items", None);
    let mut found = Vec::new();
    for root in roots {
        for path in tree_reported(root, Some(&progress))? {
            if !path.is_file() {
                continue;
            }
            let extension = path
                .extension()
                .and_then(OsStr::to_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            let candidate = match extension.as_str() {
                "mp4" => zip_prefix(&path)?.is_some(),
                "zip" | "7z" | "pea" | "enc" | "rar" | "tar" | "gz" | "bz2" | "xz" => true,
                _ => false,
            };
            if candidate {
                found.push(path);
            }
        }
    }
    found.sort();
    progress.finish();
    Ok(found)
}

struct FolderAnchor {
    source: PathBuf,
    name: String,
}

struct StageRoot {
    path: PathBuf,
    anchor: Arc<FolderAnchor>,
}

fn stage_archive(
    archive: &Path,
    work: &Path,
    processed_layer: usize,
    emit: &Emit,
) -> Result<(PathBuf, Option<Scratch>)> {
    if !matches!(processed_layer, 2 | 3)
        || !archive
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("mp4"))
    {
        return Ok((archive.to_path_buf(), None));
    }
    ensure!(archive.starts_with(work), "MP4 改名仅限私有任务目录");
    let holder = Scratch::new(work, "zip-stage-", Some(emit.clone()))?;
    let normalized = holder
        .path
        .join(archive.file_name().context("临时归档缺少名称")?)
        .with_extension("zip");
    fs::rename(archive, &normalized).context("私有 MP4 归档改名为 ZIP 失败")?;
    emit(Event::Log(format!(
        "第 {processed_layer} 层临时归档仅改扩展名 .mp4 → .zip：{}",
        normalized.display()
    )));
    Ok((normalized, Some(holder)))
}

fn keep_completed_root(mut root: StageRoot, scratch: &Path) -> Result<StageRoot> {
    let holder = scratch.join(format!("completed-{}", Uuid::new_v4().simple()));
    fs::create_dir(&holder)?;
    let destination = holder.join(root.path.file_name().context("完成分支缺少目录名")?);
    fs::rename(&root.path, &destination).context("保留已完成解压分支失败")?;
    root.path = destination;
    Ok(root)
}

#[derive(Default)]
struct FinalFolders {
    paths: Vec<PathBuf>,
    committed: bool,
}
impl Drop for FinalFolders {
    fn drop(&mut self) {
        if !self.committed {
            // Remove only our empty reservations. Never remove content added by another process.
            for path in self.paths.iter().rev() {
                let _ = fs::remove_dir(path);
            }
        }
    }
}

pub fn run_chain(
    engines: &Engines,
    input: &Path,
    output: &Path,
    temp_base: &Path,
    layers: &[Layer],
    vault_passwords: &[String],
    delete_outer: bool,
    emit: &Emit,
) -> Result<()> {
    run_chain_folder(
        engines,
        input,
        output,
        temp_base,
        layers,
        vault_passwords,
        delete_outer,
        true,
        emit,
    )
}

/// folder_per_archive：true 时在输出目录按第三层归档名新建文件夹存放最终文件；
/// false 时直接把最终文件放进输出目录。
pub fn run_chain_folder(
    engines: &Engines,
    input: &Path,
    output: &Path,
    temp_base: &Path,
    layers: &[Layer],
    vault_passwords: &[String],
    delete_outer: bool,
    folder_per_archive: bool,
    emit: &Emit,
) -> Result<()> {
    run_chain_outputs(
        engines,
        input,
        output,
        temp_base,
        layers,
        vault_passwords,
        delete_outer,
        folder_per_archive,
        emit,
        0,
    )
    .map(|_| ())
}

fn run_chain_outputs(
    engines: &Engines,
    input: &Path,
    output: &Path,
    temp_base: &Path,
    layers: &[Layer],
    vault_passwords: &[String],
    delete_outer: bool,
    folder_per_archive: bool,
    emit: &Emit,
    task_index: usize,
) -> Result<Vec<PathBuf>> {
    validate_layers(layers)?;
    let emit = progress::scoped(&protected_emit(emit, layers, vault_passwords), task_index, None);
    let preparing = Reporter::new(&emit, "prepare", "items", None);
    let input = std::path::absolute(input)?;
    let output = std::path::absolute(output)?;
    ensure!(input.is_file(), "输入文件不存在：{}", input.display());
    let scratch = Scratch::new(
        &std::path::absolute(temp_base)?,
        ".FourLayerExtractor-",
        Some(emit.clone()),
    )?;
    emit(Event::Log(format!(
        "中间文件目录：{}",
        scratch.path.display()
    )));
    preparing.finish();
    let mut roots: Vec<StageRoot> = Vec::new();
    let mut completed = Vec::new();
    let mut third_anchors = Vec::new();
    for (index, layer) in layers.iter().enumerate() {
        let mut candidates = Vec::new();
        let mut continuing_roots = Vec::new();
        if index == 0 {
            candidates.push((input.clone(), None));
        } else {
            for root in std::mem::take(&mut roots) {
                let scan_emit = progress::scoped(&emit, task_index, Some(layers[index - 1].number));
                let next = archives(std::slice::from_ref(&root.path), &scan_emit)?;
                if next.is_empty() {
                    completed.push(keep_completed_root(root, &scratch.path)?);
                } else {
                    for archive in &next {
                        candidates.push((archive.clone(), Some(root.anchor.clone())));
                    }
                    continuing_roots.push((root, next));
                }
            }
            candidates.sort_by(|left, right| left.0.cmp(&right.0));
        }
        if candidates.is_empty() {
            emit(Event::Log(format!("已完成 {index} 层，未发现后续归档")));
            break;
        }
        let stage = scratch.path.join(format!("layer{}", index + 1));
        fs::create_dir(&stage)?;
        let mut produced = Vec::new();
        for (archive, inherited) in candidates {
            // Freeze the third processed archive's identity before any MP4/ZIP repair.
            // Shorter chains use the last archive actually processed instead.
            let anchor = if index < 3 {
                Arc::new(FolderAnchor {
                    source: archive.clone(),
                    name: archive_name(&archive),
                })
            } else {
                inherited.context("后续解压层缺少第三层归档名称")?
            };
            let destination = if index == 0 {
                stage.clone()
            } else {
                reserve_target(
                    &stage,
                    &format!(
                        "{}_解压结果",
                        archive
                            .file_stem()
                            .unwrap_or(OsStr::new("archive"))
                            .to_string_lossy()
                    ),
                )?
            };
            emit(Event::Log(format!(
                "第 {} 层（{}）：{}",
                layer.number,
                layer.engine.label(),
                archive.display()
            )));
            let layer_started = Instant::now();
            let layer_emit = progress::scoped(&emit, task_index, Some(layer.number));
            let (engine_archive, _archive_holder) =
                stage_archive(&archive, &scratch.path, index + 1, &layer_emit)?;
            extract_layer(
                engines,
                &engine_archive,
                &destination,
                layer,
                vault_passwords,
                &scratch.path,
                &layer_emit,
            )
            .with_context(|| format!("第 {} 层处理失败：{}", layer.number, archive.display()))?;
            emit(Event::Log(format!(
                "第 {} 层耗时 {:.1} 秒",
                layer.number,
                layer_started.elapsed().as_secs_f64()
            )));
            if index == 2 {
                third_anchors.push(anchor.clone());
            }
            produced.push(StageRoot {
                path: destination,
                anchor,
            });
        }
        for (root, consumed) in continuing_roots {
            for archive in consumed {
                remove_tree(&archive).context("清理已处理归档失败")?;
                for parent in archive
                    .ancestors()
                    .skip(1)
                    .take_while(|parent| *parent != root.path)
                {
                    if fs::read_dir(parent)?.next().transpose()?.is_some() {
                        break;
                    }
                    remove_tree(parent).context("清理已处理归档空目录失败")?;
                }
            }
            if fs::read_dir(&root.path)?.next().transpose()?.is_some() {
                completed.push(keep_completed_root(root, &scratch.path)?);
            }
        }
        roots = produced;
        if index > 0 {
            remove_tree(&scratch.path.join(format!("layer{index}")))
                .context("清理上一层临时内容失败")?;
        }
    }
    roots.extend(completed);
    ensure!(!roots.is_empty(), "没有完成的解压层");
    emit(Event::Status("正在整理最终文件…".into()));
    let sole_third = match (folder_per_archive, third_anchors.as_slice()) {
        (true, [anchor]) => Some(anchor),
        _ => None,
    };
    let mut groups: BTreeMap<PathBuf, (String, Vec<PathBuf>)> = BTreeMap::new();
    for root in roots {
        let anchor = sole_third.unwrap_or(&root.anchor);
        groups
            .entry(anchor.source.clone())
            .or_insert_with(|| (anchor.name.clone(), Vec::new()))
            .1
            .push(root.path);
    }
    safe_ancestors(&output)?;
    fs::create_dir_all(&output).context("创建最终输出父目录失败")?;
    let mut folders = FinalFolders::default();
    let mut mappings = Vec::new();
    for (name, roots) in groups.into_values() {
        // 关闭“按第三层归档名建文件夹”时，最终文件直接落在输出目录里。
        let target = if folder_per_archive {
            let target = reserve_target(&output, &name)?;
            folders.paths.push(target.clone());
            target
        } else {
            output.clone()
        };
        for root in roots {
            mappings.push((root, target.clone()));
        }
    }
    let publish_started = Instant::now();
    publish_reported(&mappings, &output, &emit)?;
    emit(Event::Log(format!(
        "整理输出耗时 {:.1} 秒",
        publish_started.elapsed().as_secs_f64()
    )));
    folders.committed = true;
    if delete_outer {
        match fs::remove_file(&input) {
            Ok(()) => emit(Event::Log("已删除最外层原文件".into())),
            Err(e) => emit(Event::Log(format!("最终文件已完成，原文件保留：{e}"))),
        }
    }
    for folder in &folders.paths {
        emit(Event::Log(format!("最终文件已写入：{}", folder.display())));
    }
    Ok(if folder_per_archive {
        folders.paths.clone()
    } else {
        vec![output]
    })
}

fn publish_attributes(path: &Path) -> io::Result<u32> {
    use std::path::{Component, Prefix};
    use windows_sys::Win32::Storage::FileSystem::{GetFileAttributesW, INVALID_FILE_ATTRIBUTES};
    let prefix = match path.components().next() {
        Some(Component::Prefix(prefix)) if path.is_absolute() => prefix.kind(),
        _ => return fs::symlink_metadata(path).map(|metadata| metadata.file_attributes()),
    };
    if !matches!(prefix, Prefix::Disk(_) | Prefix::UNC(_, _) | Prefix::VerbatimDisk(_) | Prefix::VerbatimUNC(_, _)) {
        return fs::symlink_metadata(path).map(|metadata| metadata.file_attributes());
    }
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    if wide.contains(&0) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "path contains a nul byte"));
    }
    if wide.len() > 247 && !matches!(prefix, Prefix::VerbatimDisk(_) | Prefix::VerbatimUNC(_, _)) {
        let absolute = std::path::absolute(path)?;
        let name: Vec<u16> = absolute.as_os_str().encode_wide().collect();
        wide = if matches!(prefix, Prefix::UNC(_, _)) {
            let mut verbatim: Vec<u16> = r"\\?\UNC\".encode_utf16().collect();
            verbatim.extend_from_slice(&name[2..]);
            verbatim
        } else {
            let mut verbatim: Vec<u16> = r"\\?\".encode_utf16().collect();
            verbatim.extend(name);
            verbatim
        };
    }
    wide.push(0);
    let attributes = unsafe { GetFileAttributesW(wide.as_ptr()) };
    if attributes == INVALID_FILE_ATTRIBUTES {
        Err(io::Error::last_os_error())
    } else {
        Ok(attributes)
    }
}

fn safe_ancestors(path: &Path) -> Result<()> {
    for part in path.ancestors() {
        match publish_attributes(part) {
            Ok(attributes) => ensure!(
                attributes & 0x10 != 0 && attributes & 0x400 == 0,
                "输出路径含文件或重解析点：{}",
                part.display()
            ),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e).with_context(|| format!("检查输出路径 {}", part.display())),
        }
    }
    Ok(())
}

fn lock_publish_directory(
    path: &Path,
    handles: &mut BTreeMap<PathBuf, File>,
    created: &mut Vec<OwnedPublishEntry>,
) -> Result<()> {
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    let parts: Vec<_> = path.ancestors().collect();
    for directory in parts.into_iter().rev() {
        if handles.contains_key(directory) {
            continue;
        }
        let mut owned = false;
        if !directory.try_exists()? {
            match fs::create_dir(directory) {
                Ok(()) => owned = true,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
                Err(error) => return Err(error).context("创建最终结果目录失败"),
            }
        }
        // Deny directory replacement while paths below it are published or rolled back.
        let handle = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(directory)
            .with_context(|| format!("锁定输出目录 {}", directory.display()))?;
        let metadata = handle.metadata()?;
        ensure!(
            metadata.is_dir() && metadata.file_attributes() & 0x400 == 0,
            "输出路径含文件或重解析点：{}",
            directory.display()
        );
        if owned {
            created.push(OwnedPublishEntry {
                path: directory.to_path_buf(),
                identity: publish_identity(&handle)?,
                directory: true,
            });
        }
        handles.insert(directory.to_path_buf(), handle);
    }
    Ok(())
}

fn move_publish_entry(source: &Path, target: &Path) -> io::Result<bool> {
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
    let parent = source
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "源内容缺少父目录"))?;
    safe_ancestors(parent).map_err(io::Error::other)?;
    // Resolve only the parent: canonicalizing the entry itself could follow a racing reparse point.
    let source = fs::canonicalize(parent)?.join(
        source
            .file_name()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "源内容缺少名称"))?,
    );
    let target = fs::canonicalize(
        target
            .parent()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "结果文件缺少父目录"))?,
    )?
    .join(
        target
            .file_name()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "结果文件缺少名称"))?,
    );
    let source: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let target: Vec<u16> = target.as_os_str().encode_wide().chain(Some(0)).collect();
    // Same-volume renames keep validated file data and identities without a per-file durability
    // barrier. This favors publication latency over crash durability; copied data is flushed below.
    // No REPLACE_EXISTING or COPY_ALLOWED: collisions fail and cross-volume copying stays explicit.
    if unsafe { MoveFileExW(source.as_ptr(), target.as_ptr(), 0) } != 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(17) {
        Ok(false)
    } else {
        Err(error)
    }
}

#[cfg(test)]
fn publish(mappings: &[(PathBuf, PathBuf)], output: &Path) -> Result<()> {
    publish_with_hook(mappings, output, || Ok(()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PublishIdentity(u32, u64);

struct OwnedPublishEntry {
    path: PathBuf,
    identity: PublishIdentity,
    directory: bool,
}

fn publish_identity(handle: &File) -> io::Result<PublishIdentity> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(handle.as_raw_handle() as _, &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(PublishIdentity(
        info.dwVolumeSerialNumber,
        ((info.nFileIndexHigh as u64) << 32) | info.nFileIndexLow as u64,
    ))
}

fn open_publish_metadata(path: &Path, access: u32, share: u32) -> io::Result<File> {
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    };
    OpenOptions::new()
        .access_mode(access)
        .share_mode(share)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

fn publish_path_identity(path: &Path) -> io::Result<PublishIdentity> {
    use windows_sys::Win32::Storage::FileSystem::FILE_READ_ATTRIBUTES;
    publish_identity(&open_publish_metadata(
        path,
        FILE_READ_ATTRIBUTES,
        1 | 2 | 4,
    )?)
}

fn restore_publish_entry(handle: &File, source: &Path) -> Result<()> {
    use windows_sys::Win32::Storage::FileSystem::{
        FileRenameInfo, SetFileInformationByHandle, FILE_RENAME_INFO,
    };
    safe_ancestors(source.parent().context("恢复源路径缺少父目录")?)?;
    let target = fs::canonicalize(source.parent().context("恢复源路径缺少父目录")?)?
        .join(source.file_name().context("恢复源路径缺少名称")?);
    let name: Vec<u16> = target.as_os_str().encode_wide().collect();
    let size = std::mem::offset_of!(FILE_RENAME_INFO, FileName) + (name.len() + 1) * 2;
    let mut storage = vec![0usize; size.div_ceil(std::mem::size_of::<usize>())];
    let info = storage.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    unsafe {
        (*info).Anonymous.Flags = 0;
        (*info).RootDirectory = std::ptr::null_mut();
        (*info).FileNameLength = (name.len() * 2).try_into()?;
        std::ptr::copy_nonoverlapping(name.as_ptr(), (*info).FileName.as_mut_ptr(), name.len());
        ensure!(
            SetFileInformationByHandle(
                handle.as_raw_handle() as _,
                FileRenameInfo,
                info.cast(),
                size.try_into()?
            ) != 0,
            "保留被替换的源内容失败：{}",
            io::Error::last_os_error()
        );
    }
    Ok(())
}

fn remove_owned_publish_entry(entry: &OwnedPublishEntry) -> Result<()> {
    use windows_sys::Win32::Storage::FileSystem::{
        FileDispositionInfo, SetFileInformationByHandle, DELETE, FILE_DISPOSITION_INFO,
        FILE_READ_ATTRIBUTES, FILE_WRITE_ATTRIBUTES,
    };
    safe_ancestors(entry.path.parent().context("回滚路径缺少父目录")?)?;
    let handle = match open_publish_metadata(
        &entry.path,
        DELETE | FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES,
        1 | 2,
    ) {
        Ok(handle) => handle,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error).context("锁定待回滚条目失败"),
    };
    let metadata = handle.metadata()?;
    ensure!(
        publish_identity(&handle)? == entry.identity
            && metadata.is_dir() == entry.directory
            && metadata.file_attributes() & 0x400 == 0,
        "回滚路径已被替换，保留外部内容：{}",
        entry.path.display()
    );
    if metadata.permissions().readonly() {
        let mut permissions = metadata.permissions();
        permissions.set_readonly(false);
        handle.set_permissions(permissions)?;
    }
    let info = FILE_DISPOSITION_INFO { DeleteFile: 1 };
    ensure!(
        unsafe {
            SetFileInformationByHandle(
                handle.as_raw_handle() as _,
                FileDispositionInfo,
                (&info as *const FILE_DISPOSITION_INFO).cast(),
                std::mem::size_of_val(&info) as u32,
            )
        } != 0,
        "删除已拥有的输出条目失败：{}",
        io::Error::last_os_error()
    );
    Ok(())
}

struct PublishDirectory {
    path: PathBuf,
    sources: Vec<PathBuf>,
}

struct PublishFile {
    source: PathBuf,
    target: PathBuf,
    length: u64,
    identity: PublishIdentity,
}

fn publish_key(path: &Path) -> String {
    path.components()
        .collect::<PathBuf>()
        .to_string_lossy()
        .to_lowercase()
}

fn open_publish_source(file: &PublishFile) -> Result<File> {
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
    safe_ancestors(file.source.parent().context("源文件缺少父目录")?)?;
    let from = OpenOptions::new()
        .read(true)
        .share_mode(1 | 4)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&file.source)
        .with_context(|| format!("读取最终文件 {}", file.source.display()))?;
    let metadata = from.metadata()?;
    ensure!(
        metadata.is_file() && metadata.file_attributes() & 0x400 == 0,
        "最终文件含重解析点或类型变化：{}",
        file.source.display()
    );
    ensure!(
        metadata.len() == file.length && publish_identity(&from)? == file.identity,
        "最终文件身份或长度变化：{}",
        file.source.display()
    );
    Ok(from)
}

#[cfg(test)]
fn publish_with_hook(
    mappings: &[(PathBuf, PathBuf)],
    output: &Path,
    before_files: impl FnOnce() -> Result<()>,
) -> Result<()> {
    publish_with_move(mappings, output, before_files, move_publish_entry)
}

fn publish_reported(mappings: &[(PathBuf, PathBuf)], output: &Path, emit: &Emit) -> Result<()> {
    publish_with_move_reported(mappings, output, || Ok(()), move_publish_entry, Some(emit))
}

#[cfg(test)]
fn publish_with_move(
    mappings: &[(PathBuf, PathBuf)],
    output: &Path,
    before_files: impl FnOnce() -> Result<()>,
    move_entry: impl Fn(&Path, &Path) -> io::Result<bool>,
) -> Result<()> {
    publish_with_move_reported(mappings, output, before_files, move_entry, None)
}

fn publish_with_move_reported(
    mappings: &[(PathBuf, PathBuf)],
    output: &Path,
    before_files: impl FnOnce() -> Result<()>,
    move_entry: impl Fn(&Path, &Path) -> io::Result<bool>,
    emit: Option<&Emit>,
) -> Result<()> {
    let scanning = emit.map(|emit| Reporter::new(emit, "scan", "items", None));
    let _guard = PUBLISH_GATE.lock().map_err(|_| anyhow!("最终输出锁异常"))?;
    let mut directories = BTreeMap::<String, PublishDirectory>::new();
    directories.insert(
        publish_key(output),
        PublishDirectory {
            path: output.to_path_buf(),
            sources: Vec::new(),
        },
    );
    let mut candidates = Vec::new();
    let mut source_directories = BTreeMap::new();
    for (root_index, (root, target)) in mappings.iter().enumerate() {
        let metadata = fs::symlink_metadata(root)?;
        ensure!(
            metadata.is_dir() && metadata.file_attributes() & 0x400 == 0,
            "最终结果目录含重解析点或类型变化：{}",
            root.display()
        );
        source_directories.insert(root.clone(), publish_path_identity(root)?);
        directories
            .entry(publish_key(target))
            .or_insert_with(|| PublishDirectory {
                path: target.clone(),
                sources: Vec::new(),
            })
            .sources
            .push(root.clone());
        for source in tree(root)? {
            if let Some(progress) = &scanning { progress.advance(1); }
            let metadata = fs::symlink_metadata(&source)?;
            let relative = source.strip_prefix(root)?;
            let parent = target.join(relative.parent().context("结果内容缺少父目录")?);
            let parent = &directories
                .get(&publish_key(&parent))
                .context("结果父目录缺失")?
                .path;
            let path = parent.join(source.file_name().context("结果内容缺少名称")?);
            if metadata.is_dir() {
                source_directories.insert(source.clone(), publish_path_identity(&source)?);
                directories
                    .entry(publish_key(&path))
                    .or_insert_with(|| PublishDirectory {
                        path,
                        sources: Vec::new(),
                    })
                    .sources
                    .push(source);
            } else {
                ensure!(metadata.is_file(), "结果含非常规文件：{}", source.display());
                candidates.push((
                    root_index,
                    PublishFile {
                        identity: publish_path_identity(&source)?,
                        source,
                        target: path,
                        length: metadata.len(),
                    },
                ));
            }
        }
    }
    // Reserve every original name before numbering collisions so a generated name never steals
    // an archive-owned name that occurs later in another root.
    let reserved: HashSet<_> = directories
        .keys()
        .cloned()
        .chain(candidates.iter().map(|(_, file)| publish_key(&file.target)))
        .collect();
    let mut origins = BTreeMap::new();
    let mut assigned = HashSet::new();
    let mut renamed = HashSet::new();
    let mut files = Vec::new();
    for (root_index, mut file) in candidates {
        let key = publish_key(&file.target);
        if let Some(previous) = origins.insert(key.clone(), root_index) {
            ensure!(
                previous != root_index,
                "归档结果有重复输出路径：{}",
                file.target.display()
            );
        }
        if directories.contains_key(&key) || !assigned.insert(key) {
            let parent = file.target.parent().context("结果文件缺少父目录")?;
            let stem = file.target.file_stem().context("结果文件缺少名称")?;
            let mut suffix = 2usize;
            loop {
                let mut name = stem.to_os_string();
                name.push(format!(" ({suffix})"));
                if let Some(extension) = file.target.extension() {
                    name.push(".");
                    name.push(extension);
                }
                let numbered = parent.join(name);
                let key = publish_key(&numbered);
                if !reserved.contains(&key) && assigned.insert(key) {
                    file.target = numbered;
                    break;
                }
                suffix += 1;
            }
            // A subtree containing a renamed file must be merged entry by entry.
            renamed.extend(file.source.ancestors().skip(1).map(Path::to_path_buf));
        }
        files.push(file);
    }
    let mut directories: Vec<_> = directories.into_values().collect();
    directories.sort_by(|a, b| {
        a.path
            .components()
            .count()
            .cmp(&b.path.components().count())
            .then(a.path.cmp(&b.path))
    });
    let mut existing = HashSet::new();
    for directory in &directories {
        safe_ancestors(&directory.path)?;
        if directory.path.try_exists()? {
            existing.insert(publish_key(&directory.path));
        }
    }
    for file in &files {
        ensure!(
            !file.target.try_exists()?,
            "输出位置已有同名内容：{}",
            file.target.display()
        );
    }
    if let Some(progress) = &scanning { progress.finish(); }
    let publishing = emit.map(|emit| Reporter::new(emit, "publish", "items",
        Some((files.len() as u64).saturating_mul(2).saturating_add(directories.len() as u64))));
    let mut created_files = Vec::new();
    let mut created_dirs = Vec::new();
    let mut directory_handles = BTreeMap::new();
    let mut moved = Vec::<PathBuf>::new();
    let mut copying = Vec::<PathBuf>::new();
    let mut progress_validated = HashSet::new();
    let result = (|| -> Result<()> {
        lock_publish_directory(output, &mut directory_handles, &mut created_dirs)?;
        for directory in &directories {
            if existing.contains(&publish_key(&directory.path)) {
                lock_publish_directory(&directory.path, &mut directory_handles, &mut created_dirs)?;
            }
        }
        before_files()?;
        for directory in &directories {
            if let Some(progress) = &publishing { progress.advance(1); }
            if directory
                .sources
                .iter()
                .any(|source| moved.iter().any(|root| source.starts_with(root)))
            {
                continue;
            }
            if !directory_handles.contains_key(&directory.path) && directory.sources.len() == 1 {
                let source = &directory.sources[0];
                if !renamed.contains(source) && !copying.iter().any(|root| source.starts_with(root))
                {
                    let subtree: Vec<_> = files
                        .iter()
                        .filter(|file| file.source.starts_with(source))
                        .collect();
                    safe_ancestors(source)?;
                    let expected: HashSet<_> = subtree
                        .iter()
                        .map(|file| file.source.clone())
                        .chain(
                            directories
                                .iter()
                                .flat_map(|directory| directory.sources.iter())
                                .filter(|path| *path != source && path.starts_with(source))
                                .cloned(),
                        )
                        .collect();
                    ensure!(
                        tree(source)?.into_iter().collect::<HashSet<_>>() == expected,
                        "最终目录内容在发布前变化：{}",
                        source.display()
                    );
                    // Windows blocks a directory rename while a child file handle is open,
                    // even with FILE_SHARE_DELETE. Validate and close each source first.
                    for file in &subtree {
                        open_publish_source(file)?;
                        if progress_validated.insert(file.source.clone()) {
                            if let Some(progress) = &publishing { progress.advance(1); }
                        }
                    }
                    let owned_directories = directories
                        .iter()
                        .filter(|child| child.path.starts_with(&directory.path))
                        .map(|child| {
                            Ok(OwnedPublishEntry {
                                path: child.path.clone(),
                                identity: source_directories[child
                                    .sources
                                    .iter()
                                    .find(|path| path.starts_with(source))
                                    .context("移动目录缺少源身份")?],
                                directory: true,
                            })
                        })
                        .collect::<Result<Vec<_>>>()?;
                    if move_entry(source, &directory.path)
                        .with_context(|| format!("移动最终目录 {}", directory.path.display()))?
                    {
                        use windows_sys::Win32::Storage::FileSystem::{
                            DELETE, FILE_READ_ATTRIBUTES,
                        };
                        let file_checkpoint = created_files.len();
                        let directory_checkpoint = created_dirs.len();
                        created_files.extend(subtree.iter().map(|file| OwnedPublishEntry {
                            path: file.target.clone(),
                            identity: file.identity,
                            directory: false,
                        }));
                        created_dirs.extend(owned_directories);
                        let held = open_publish_metadata(
                            &directory.path,
                            DELETE | FILE_READ_ATTRIBUTES,
                            1 | 2,
                        )?;
                        let verified = (|| -> Result<()> {
                            ensure!(
                                publish_identity(&held)? == source_directories[source],
                                "移动后目录身份变化：{}",
                                directory.path.display()
                            );
                            let expected: HashSet<_> = expected
                                .iter()
                                .map(|path| directory.path.join(path.strip_prefix(source).unwrap()))
                                .collect();
                            ensure!(
                                tree(&directory.path)?.into_iter().collect::<HashSet<_>>()
                                    == expected,
                                "移动后目录清单变化：{}",
                                directory.path.display()
                            );
                            for child in &directories {
                                for original in
                                    child.sources.iter().filter(|path| path.starts_with(source))
                                {
                                    ensure!(
                                        publish_path_identity(&child.path)?
                                            == source_directories[original],
                                        "移动后目录身份变化：{}",
                                        child.path.display()
                                    );
                                }
                            }
                            for file in &subtree {
                                let metadata = fs::symlink_metadata(&file.target)?;
                                ensure!(
                                    metadata.is_file()
                                        && metadata.file_attributes() & 0x400 == 0
                                        && metadata.len() == file.length
                                        && publish_path_identity(&file.target)? == file.identity,
                                    "移动后文件身份、类型或长度变化：{}",
                                    file.target.display()
                                );
                                if let Some(progress) = &publishing { progress.advance(1); }
                            }
                            Ok(())
                        })();
                        if let Err(error) = verified {
                            restore_publish_entry(&held, source)
                                .context("恢复未认领的目录内容失败")?;
                            created_files.truncate(file_checkpoint);
                            created_dirs.truncate(directory_checkpoint);
                            return Err(error);
                        }
                        drop(held);
                        moved.push(source.clone());
                        for child in &directories {
                            if child.path.starts_with(&directory.path) {
                                lock_publish_directory(
                                    &child.path,
                                    &mut directory_handles,
                                    &mut created_dirs,
                                )?;
                                let original = child
                                    .sources
                                    .iter()
                                    .find(|path| path.starts_with(source))
                                    .context("移动目录缺少源身份")?;
                                ensure!(
                                    publish_identity(&directory_handles[&child.path])?
                                        == source_directories[original],
                                    "锁定后目录身份变化：{}",
                                    child.path.display()
                                );
                            }
                        }
                        continue;
                    }
                    copying.push(source.clone());
                }
            }
            if !directory_handles.contains_key(&directory.path) {
                // The preflight did not authorize merging into a newly appeared directory.
                // Atomically claim it before locking; AlreadyExists is a publication race.
                fs::create_dir(&directory.path).with_context(|| {
                    format!(
                        "创建最终目录失败，路径可能在检查后出现：{}",
                        directory.path.display()
                    )
                })?;
                lock_publish_directory(&directory.path, &mut directory_handles, &mut created_dirs)?;
                created_dirs.push(OwnedPublishEntry {
                    path: directory.path.clone(),
                    identity: publish_identity(&directory_handles[&directory.path])?,
                    directory: true,
                });
            }
            lock_publish_directory(&directory.path, &mut directory_handles, &mut created_dirs)?;
        }
        for file in &files {
            if moved.iter().any(|root| file.source.starts_with(root)) {
                continue;
            }
            let mut from = open_publish_source(file)?;
            if progress_validated.insert(file.source.clone()) {
                if let Some(progress) = &publishing { progress.advance(1); }
            }
            if move_entry(&file.source, &file.target)
                .with_context(|| format!("移动最终文件 {}", file.target.display()))?
            {
                use windows_sys::Win32::Storage::FileSystem::{DELETE, FILE_READ_ATTRIBUTES};
                created_files.push(OwnedPublishEntry {
                    path: file.target.clone(),
                    identity: file.identity,
                    directory: false,
                });
                let held =
                    open_publish_metadata(&file.target, DELETE | FILE_READ_ATTRIBUTES, 1 | 2)?;
                let metadata = held.metadata()?;
                if !metadata.is_file()
                    || metadata.file_attributes() & 0x400 != 0
                    || metadata.len() != file.length
                    || publish_identity(&held)? != file.identity
                {
                    restore_publish_entry(&held, &file.source)
                        .context("恢复未认领的文件内容失败")?;
                    created_files.pop();
                    bail!("移动后文件身份、类型或长度变化：{}", file.target.display());
                }
                ensure!(
                    from.metadata()?.len() == file.length,
                    "移动后文件长度变化：{}",
                    file.target.display()
                );
            } else {
                ensure!(
                    publish_path_identity(&file.source)? == file.identity,
                    "复制前源文件身份变化：{}",
                    file.source.display()
                );
                let mut to = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .share_mode(1)
                    .open(&file.target)
                    .with_context(|| format!("创建最终文件 {}", file.target.display()))?;
                created_files.push(OwnedPublishEntry {
                    path: file.target.clone(),
                    identity: publish_identity(&to)?,
                    directory: false,
                });
                let copied = io::copy(&mut from, &mut to).context("写入最终结果失败")?;
                ensure!(
                    copied == file.length
                        && from.metadata()?.len() == file.length
                        && to.metadata()?.len() == file.length,
                    "最终文件复制长度不完整：{}",
                    file.target.display()
                );
                to.sync_all().context("刷新最终结果失败")?;
                to.set_permissions(from.metadata()?.permissions())?;
            }
            if let Some(progress) = &publishing { progress.advance(1); }
        }
        Ok(())
    })();
    if let Err(error) = result {
        let mut rollback_errors = Vec::new();
        for file in created_files.iter().rev() {
            if let Err(error) = remove_owned_publish_entry(file) {
                rollback_errors.push(format!("{}：{error:#}", file.path.display()));
            }
        }
        drop(directory_handles);
        for directory in created_dirs.iter().rev() {
            if let Err(error) = remove_owned_publish_entry(directory) {
                rollback_errors.push(format!("{}：{error:#}", directory.path.display()));
            }
        }
        if rollback_errors.is_empty() {
            return Err(error);
        }
        return Err(error.context(format!("输出回滚有残留：{}", rollback_errors.join("；"))));
    }
    if let Some(progress) = &publishing { progress.finish(); }
    Ok(())
}

fn u16_at(data: &[u8], index: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        data.get(index..index + 2)?.try_into().ok()?,
    ))
}
fn u32_at(data: &[u8], index: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        data.get(index..index + 4)?.try_into().ok()?,
    ))
}
fn u64_at(data: &[u8], index: usize) -> Option<u64> {
    Some(u64::from_le_bytes(
        data.get(index..index + 8)?.try_into().ok()?,
    ))
}
fn signature(file: &mut File, offset: u64, expected: u32) -> io::Result<bool> {
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = [0u8; 4];
    match file.read_exact(&mut bytes) {
        Ok(()) => Ok(u32::from_le_bytes(bytes) == expected),
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(false),
        Err(e) => Err(e),
    }
}
fn zip_prefix(source: &Path) -> Result<Option<u64>> {
    let mut file = File::open(source)?;
    let length = file.metadata()?.len();
    if length < 22 {
        return Ok(None);
    }
    let size = length.min(2 * 1024 * 1024) as usize;
    let base = length - size as u64;
    let mut tail = vec![0u8; size];
    file.seek(SeekFrom::Start(base))?;
    file.read_exact(&mut tail)?;
    for index in (0..=size - 22).rev() {
        if u32_at(&tail, index) != Some(0x06054b50) {
            continue;
        }
        let comment_end = index + 22 + u16_at(&tail, index + 20).unwrap_or(0) as usize;
        if comment_end < size {
            continue;
        }
        if u16_at(&tail, index + 4) != Some(0) || u16_at(&tail, index + 6) != Some(0) {
            continue;
        }
        let mut cd_size = u32_at(&tail, index + 12).unwrap() as u64;
        let mut cd_offset = u32_at(&tail, index + 16).unwrap() as u64;
        let mut cd_end = base + index as u64;
        let zip64 = index >= 20 && u32_at(&tail, index - 20) == Some(0x07064b50);
        if zip64 {
            let locator = index - 20;
            if u32_at(&tail, locator + 4) != Some(0) || u32_at(&tail, locator + 16) != Some(1) {
                continue;
            }
            let record = (0..locator.saturating_sub(11)).rev().find(|&position| {
                u32_at(&tail, position) == Some(0x06064b50)
                    && u64_at(&tail, position + 4).and_then(|n| n.checked_add(position as u64 + 12))
                        == Some(locator as u64)
            });
            let Some(record) = record else {
                continue;
            };
            if u64_at(&tail, record + 4).unwrap_or(0) < 44
                || u32_at(&tail, record + 16) != Some(0)
                || u32_at(&tail, record + 20) != Some(0)
            {
                continue;
            }
            let (Some(size64), Some(offset64)) =
                (u64_at(&tail, record + 40), u64_at(&tail, record + 48))
            else {
                continue;
            };
            cd_size = size64;
            cd_offset = offset64;
            cd_end = base + record as u64;
        } else if cd_size == u32::MAX as u64 || cd_offset == u32::MAX as u64 {
            continue;
        }
        let Some(cd_start) = cd_end.checked_sub(cd_size) else {
            continue;
        };
        let Some(prefix) = cd_start.checked_sub(cd_offset) else {
            continue;
        };
        // Preserve the existing repair for truncated comments on unprefixed classic ZIPs.
        if comment_end > size && (prefix != 0 || zip64) {
            continue;
        }
        if cd_size == 0 {
            if !signature(
                &mut file,
                prefix,
                if zip64 { 0x06064b50 } else { 0x06054b50 },
            )? {
                continue;
            }
        } else {
            if cd_start >= length || !signature(&mut file, cd_start, 0x02014b50)? {
                continue;
            }
            if !signature(&mut file, prefix, 0x04034b50)? {
                continue;
            }
        }
        if zip64 {
            let locator_offset = u64_at(&tail, index - 12).unwrap();
            if locator_offset.checked_add(prefix) != Some(cd_end) {
                continue;
            }
        }
        return Ok(Some(prefix));
    }
    Ok(None)
}
/// EOCD 里声明的归档注释长度若超出文件末尾，7-Zip 会整体拒绝解压
/// （"Unexpected end of archive"）。这里把注释长度改写为实际剩余字节数。
fn zip_comment_overrun(source: &Path) -> Result<Option<(u64, u16, u16)>> {
    let mut file = File::open(source)?;
    let length = file.metadata()?.len();
    if length < 22 {
        return Ok(None);
    }
    let size = length.min(65_557) as usize;
    let base = length - size as u64;
    let mut tail = vec![0u8; size];
    file.seek(SeekFrom::Start(base))?;
    file.read_exact(&mut tail)?;
    for index in (0..=size - 22).rev() {
        if u32_at(&tail, index) != Some(0x06054b50) {
            continue;
        }
        let cd_size = u32_at(&tail, index + 12).unwrap_or(0) as u64;
        let cd_offset = u32_at(&tail, index + 16).unwrap_or(0) as u64;
        if cd_size == u32::MAX as u64 || cd_offset == u32::MAX as u64 {
            return Ok(None);
        }
        let eocd = base + index as u64;
        if cd_offset.checked_add(cd_size) != Some(eocd) {
            return Ok(None);
        }
        let declared = u16_at(&tail, index + 20).unwrap_or(0) as u64;
        let available = length - (eocd + 22);
        if declared <= available {
            return Ok(None);
        }
        if available > u16::MAX as u64 {
            return Ok(None);
        }
        return Ok(Some((eocd, declared as u16, available as u16)));
    }
    Ok(None)
}

fn repair_zip_comment(path: &Path, work: &Path, emit: &Emit) -> Result<PathBuf> {
    let Some((eocd, declared, available)) = zip_comment_overrun(path)? else {
        return Ok(path.to_owned());
    };
    let target = if path.starts_with(work) {
        path.to_owned()
    } else {
        let copy = work.join(format!("zipfix-{}.zip", Uuid::new_v4().simple()));
        fs::copy(path, &copy).with_context(|| format!("复制待修复归档 {}", path.display()))?;
        copy
    };
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&target)
        .with_context(|| format!("打开待修复归档 {}", target.display()))?;
    file.seek(SeekFrom::Start(eocd + 20))?;
    file.write_all(&available.to_le_bytes())?;
    file.flush()?;
    emit(Event::Log(format!(
        "已修复 ZIP 尾部注释长度 {declared} → {available}（归档缺少 {} 字节注释）",
        u64::from(declared) - u64::from(available)
    )));
    Ok(target)
}

fn prepared_archive(source: &Path, work: &Path, emit: &Emit) -> Result<PathBuf> {
    let source = &repair_zip_comment(source, work, emit)?;
    if let Some(prefix) = zip_prefix(source)?.filter(|prefix| *prefix > 0) {
        let path = work.join(format!("inner-{}.zip", Uuid::new_v4().simple()));
        let mut source = File::open(source)?;
        source.seek(SeekFrom::Start(prefix))?;
        let mut output = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)?;
        io::copy(&mut source, &mut output)?;
        drop(output);
        emit(Event::Log(format!(
            "已切出视频前缀后的 ZIP / ZIP64：{prefix} 字节前缀"
        )));
        return Ok(path);
    }
    Ok(source.to_owned())
}

struct ProcessOutput {
    code: i32,
    stdout: String,
    stderr: String,
}
fn pipe_reader<R: Read + Send + 'static>(
    reader: R,
    label: &'static str,
    emit: Emit,
    progress: Option<Arc<Reporter>>,
) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut reader = BufReader::new(reader);
        let mut capture = String::new();
        let mut frames = ConsoleFrames::default();
        let mut buffer = [0u8; 4096];
        let mut consume = |line: Vec<u8>| {
            if let Some(progress) = &progress {
                if let Some(percent) = progress::percent_frame(&line) {
                    progress.percent(percent);
                    return;
                }
            }
            let text = String::from_utf8_lossy(&line).trim_end().to_owned();
            if !text.trim().is_empty() { emit(Event::Log(format!("[{label}] {text}"))); }
            if capture.len() < 65536 {
                capture.push_str(&text);
                capture.push('\n');
            }
        };
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => for frame in frames.push(&buffer[..count]) { consume(frame); },
                Err(error) => {
                    emit(Event::Log(format!("[{label}] 读取失败：{error}")));
                    break;
                }
            }
        }
        if let Some(frame) = frames.finish() { consume(frame); }
        capture
    })
}

struct ChildGuard {
    child: Child,
}
impl Drop for ChildGuard {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
fn run_process(
    executable: &Path,
    args: &[OsString],
    pea: bool,
    password: &str,
    emit: &Emit,
) -> Result<ProcessOutput> {
    let extracting = pea || args.first().is_some_and(|operation| operation == "x");
    let progress = Reporter::new(emit, if extracting { "extract" } else { "prepare" },
        if extracting && !pea { "percent" } else { "items" },
        (extracting && !pea).then_some(100));
    let mut command = Command::new(executable);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(parent) = executable.parent() {
        command.current_dir(parent);
    }
    if !pea {
        command.creation_flags(0x08000000);
    }
    let mut process = ChildGuard {
        child: command
            .spawn()
            .with_context(|| format!("启动解压引擎 {}", executable.display()))?,
    };
    emit(Event::Log(format!(
        "已启动解压引擎，进程 {}",
        process.child.id()
    )));
    let mut family = ProcessFamily::new(process.child.id(), process.child.as_raw_handle() as _)?;
    let stdout = pipe_reader(
        process
            .child
            .stdout
            .take()
            .context("引擎标准输出句柄缺失")?,
        "引擎输出",
        emit.clone(),
        (extracting && !pea).then(|| progress.clone()),
    );
    let stderr = pipe_reader(
        process.child.stderr.take().context("引擎错误句柄缺失")?,
        "引擎错误",
        emit.clone(),
        None,
    );
    let mut windows = PasswordWindows::default();
    let started = Instant::now();
    let mut gone = None;
    let mut worker_error = None;
    let result = (|| -> Result<i32> {
        loop {
            family.refresh()?;
            progress.io(family.io_counts());
            let live = family.live_pids();
            if pea {
                windows.step(&live, password)?;
            }
            for (pid, code) in family.completed() {
                emit(Event::Log(format!("引擎进程 {pid} 退出码 {code}")));
                if code != 0 {
                    worker_error = Some(code);
                }
            }
            let root = process.child.try_wait().context("读取引擎退出状态失败")?;
            if root.is_some() && live.is_empty() {
                let since = gone.get_or_insert_with(Instant::now);
                if since.elapsed() >= Duration::from_millis(if pea { 750 } else { 0 }) {
                    let code = root.unwrap().code().unwrap_or(-1);
                    return Ok(if code == 0 {
                        worker_error.map(|c| c as i32).unwrap_or(0)
                    } else {
                        code
                    });
                }
            } else {
                gone = None;
            }
            ensure!(
                started.elapsed() < Duration::from_secs(3600),
                "解压引擎运行超过 60 分钟"
            );
            thread::sleep(Duration::from_millis(if pea { 30 } else { 50 }));
        }
    })();
    if result.is_err() {
        family.terminate();
        let _ = process.child.kill();
    }
    let _ = process.child.wait();
    for (pid, code) in family.completed() {
        emit(Event::Log(format!("引擎进程 {pid} 退出码 {code}")));
    }
    let stdout = stdout
        .join()
        .unwrap_or_else(|_| "引擎输出读取线程异常".into());
    let stderr = stderr
        .join()
        .unwrap_or_else(|_| "引擎错误读取线程异常".into());
    progress.io(family.io_counts());
    if result.as_ref().is_ok_and(|code| *code == 0) { progress.finish(); } else { progress.flush(); }
    let code = result?;
    emit(Event::Log(format!(
        "{} 退出码 {code}；自动填写密码 {} 次",
        if pea { "PEA" } else { "7-Zip" },
        windows.injections
    )));
    Ok(ProcessOutput {
        code,
        stdout,
        stderr,
    })
}
fn seven_args(
    operation: &str,
    archive: &Path,
    destination: Option<&Path>,
    password: &str,
) -> Vec<OsString> {
    let mut args: Vec<OsString> = [operation, "-y", "-sccUTF-8", "-bb0", "-bsp1", "-bso1", "-bse2"]
        .into_iter()
        .map(OsString::from)
        .collect();
    if operation != "x" { args.push(OsString::from("-bd")); }
    args.push(OsString::from(format!("-p{password}")));
    if let Some(destination) = destination {
        let mut output = OsString::from("-o");
        output.push(destination);
        args.push(output);
    }
    args.push(OsString::from("--"));
    args.push(archive.as_os_str().to_owned());
    args
}
fn seven_extract(
    engines: &Engines,
    archive: &Path,
    destination: &Path,
    password: &str,
    work: &Path,
    emit: &Emit,
) -> Result<()> {
    let prepare_started = Instant::now();
    let preparing = Reporter::new(emit, "prepare", "items", None);
    let archive = prepared_archive(archive, work, emit)?;
    preparing.finish();
    emit(Event::Log(format!(
        "准备归档耗时 {:.1} 秒",
        prepare_started.elapsed().as_secs_f64()
    )));
    let extract_started = Instant::now();
    let mut outcome = run_process(
        &engines.seven_zip,
        &seven_args("x", &archive, Some(destination), password),
        false,
        password,
        emit,
    )?;
    if outcome.code != 0
        && archive
            .extension()
            .map(|e| !e.eq_ignore_ascii_case("zip"))
            .unwrap_or(true)
    {
        remove_tree(destination)?;
        fs::create_dir_all(destination)?;
        let copy = work.join(format!("retry-{}.zip", Uuid::new_v4().simple()));
        fs::copy(&archive, &copy)?;
        outcome = run_process(
            &engines.seven_zip,
            &seven_args("x", &copy, Some(destination), password),
            false,
            password,
            emit,
        )?;
    }
    ensure!(
        outcome.code == 0,
        "7-Zip 解压失败，退出码 {}：{} {}",
        outcome.code,
        outcome.stdout.trim(),
        outcome.stderr.trim()
    );
    emit(Event::Log(format!(
        "7-Zip 解压耗时 {:.1} 秒",
        extract_started.elapsed().as_secs_f64()
    )));
    tree(destination)?;
    Ok(())
}

fn ready_output(destination: &Path) -> Result<()> {
    let started = Instant::now();
    let mut previous = Vec::new();
    let mut stable = None;
    loop {
        let mut current = Vec::new();
        for path in tree(destination)? {
            let metadata = fs::metadata(&path)?;
            current.push((
                path.clone(),
                metadata.len(),
                metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            ));
            if metadata.is_file() {
                OpenOptions::new()
                    .read(true)
                    .share_mode(0)
                    .open(&path)
                    .with_context(|| format!("解压输出仍被占用：{}", path.display()))?;
            }
        }
        ensure!(!current.is_empty(), "PEA 完成后没有解压内容");
        if current == previous {
            let since = stable.get_or_insert_with(Instant::now);
            if since.elapsed() >= Duration::from_millis(500) {
                return Ok(());
            }
        } else {
            previous = current;
            stable = None;
        }
        ensure!(
            started.elapsed() < Duration::from_secs(30),
            "PEA 结果在预期时间内未就绪"
        );
        thread::sleep(Duration::from_millis(100));
    }
}
fn pea_short_path(path: &Path) -> Result<PathBuf> {
    use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;
    let absolute = fs::canonicalize(path)?;
    let wide: Vec<u16> = absolute.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut buffer = vec![0u16; 32768];
    let length =
        unsafe { GetShortPathNameW(wide.as_ptr(), buffer.as_mut_ptr(), buffer.len() as u32) };
    ensure!(
        length > 0 && (length as usize) < buffer.len(),
        "获取 PEA 短路径失败：{}",
        io::Error::last_os_error()
    );
    let short = &buffer[..length as usize];
    let prefix: Vec<u16> = r"\\?\".encode_utf16().collect();
    let short = short.strip_prefix(prefix.as_slice()).unwrap_or(short);
    let unc: Vec<u16> = "UNC\\".encode_utf16().collect();
    let short = if let Some(relative) = short.strip_prefix(unc.as_slice()) {
        let mut normal: Vec<u16> = r"\\".encode_utf16().collect();
        normal.extend_from_slice(relative);
        normal
    } else {
        short.to_vec()
    };
    Ok(PathBuf::from(OsString::from_wide(&short)))
}

fn pea_extract(
    engines: &Engines,
    archive: &Path,
    destination: &Path,
    password: &str,
    work: &Path,
    emit: &Emit,
) -> Result<()> {
    let isolated = Scratch::new(work, "pea-", Some(emit.clone()))?;
    let source = isolated.path.join("archive.pea");
    fs::copy(archive, &source)?;
    let source_arg = pea_short_path(&source)?;
    let mut failures = Vec::new();
    for destination_first in [true, false] {
        remove_tree(destination)?;
        fs::create_dir_all(destination)?;
        for entry in fs::read_dir(&isolated.path)? {
            let path = entry?.path();
            if path != source {
                remove_tree(&path)?;
            }
        }
        let destination_arg = pea_short_path(destination)?;
        let args = if destination_first {
            vec![
                OsString::from("-ext2simplei"),
                destination_arg.as_os_str().to_owned(),
                source_arg.as_os_str().to_owned(),
            ]
        } else {
            vec![
                OsString::from("-ext2simplei"),
                source_arg.as_os_str().to_owned(),
                destination_arg.as_os_str().to_owned(),
            ]
        };
        emit(Event::Log(format!(
            "PEA 参数顺序：{}",
            if destination_first {
                "输出目录 / 归档"
            } else {
                "归档 / 输出目录"
            }
        )));
        let result =
            run_process(&engines.pea_zip, &args, true, password, emit).and_then(|outcome| {
                ensure!(
                    outcome.code == 0,
                    "PEA 退出码 {}：{} {}",
                    outcome.code,
                    outcome.stdout.trim(),
                    outcome.stderr.trim()
                );
                for entry in fs::read_dir(&isolated.path)? {
                    let path = entry?.path();
                    if path == source {
                        continue;
                    }
                    let target = destination.join(path.file_name().context("PEA 结果缺少名称")?);
                    ensure!(
                        !target.try_exists()?,
                        "PEA 隔离结果名称冲突：{}",
                        target.display()
                    );
                    fs::rename(&path, &target).context("整理 PEA 隔离结果失败")?;
                }
                ready_output(destination)
            });
        match result {
            Ok(()) => return Ok(()),
            Err(e) => {
                emit(Event::Log(format!("PEA 尝试失败：{e:#}")));
                failures.push(format!("{e:#}"));
            }
        }
    }
    bail!("PEA 解压失败：{}", failures.join("；"))
}
fn extract_layer(
    engines: &Engines,
    archive: &Path,
    destination: &Path,
    layer: &Layer,
    vault: &[String],
    work: &Path,
    emit: &Emit,
) -> Result<()> {
    let mut passwords = vec![layer.password.clone()];
    if layer.engine == Engine::Auto {
        for password in vault {
            if !passwords.contains(password) {
                passwords.push(password.clone());
            }
        }
    }
    let mut failures = Vec::new();
    for (attempt, password) in passwords.iter().enumerate() {
        if attempt > 0 {
            emit(Event::Log(format!(
                "第 {} 层尝试密码库备用项 {attempt}",
                layer.number
            )));
        }
        remove_tree(destination)?;
        fs::create_dir_all(destination)?;
        let result = (|| -> Result<()> {
            let engine = if layer.engine != Engine::Auto {
                layer.engine
            } else if crypto::is_paranoia(archive) {
                Engine::Paranoia
            } else if archive
                .extension()
                .map(|e| e.eq_ignore_ascii_case("pea"))
                .unwrap_or(false)
            {
                Engine::PeaZip
            } else if archive
                .extension()
                .map(|e| e.eq_ignore_ascii_case("enc"))
                .unwrap_or(false)
            {
                emit(Event::Log("正在探测 ENC 容器格式".into()));
                let prepared = prepared_archive(archive, work, emit)?;
                let probe = run_process(
                    &engines.seven_zip,
                    &seven_args("l", &prepared, None, password),
                    false,
                    password,
                    emit,
                )?;
                let combined = format!("{} {}", probe.stdout, probe.stderr).to_lowercase();
                if probe.code == 0
                    || combined.contains("wrong password")
                    || combined.contains("encrypted archive")
                {
                    Engine::SevenZip
                } else {
                    Engine::PeaZip
                }
            } else {
                Engine::SevenZip
            };
            emit(Event::Log(format!("选用引擎：{}", engine.label())));
            match engine {
                Engine::Paranoia => {
                    let payload = work.join(format!("paranoia-{}.zip", Uuid::new_v4().simple()));
                    let log = |text: &str| emit(Event::Log(text.to_owned()));
                    let started = Instant::now();
                    let decrypt_progress = Reporter::new(emit, "decrypt", "bytes", crypto::plaintext_length(fs::metadata(archive)?.len()));
                    let on_bytes: Arc<dyn Fn(u64) + Send + Sync> = {
                        let emit = emit.clone();
                        let progress = decrypt_progress.clone();
                        let completed = 0u64;
                        let completed = Arc::new(Mutex::new(completed));
                        Arc::new(move |delta| {
                            emit(Event::Bytes { delta });
                            let mut completed = completed.lock().unwrap_or_else(|error| error.into_inner());
                            *completed = completed.saturating_add(delta);
                            progress.bytes(*completed);
                        })
                    };
                    let result = crypto::decrypt_to_file_with_progress(
                        archive,
                        password,
                        &payload,
                        &log,
                        Some(on_bytes),
                    )
                    .and_then(|_| {
                        decrypt_progress.finish();
                        emit(Event::Log(format!(
                            "Paranoia 解密耗时 {:.1} 秒",
                            started.elapsed().as_secs_f64()
                        )));
                        // 解密出来的可能是 ZIP / 7z / RAR，也可能是 PEA 归档：
                        // 先用 7-Zip 解，失败再按 PEA 试一次，保证任意层级组合都能继续。
                        match seven_extract(engines, &payload, destination, "", work, emit) {
                            Ok(()) => Ok(()),
                            Err(error) => {
                                emit(Event::Log(format!(
                                    "解密内容按 ZIP / 7z 解包失败，改用 PEA 尝试：{error:#}"
                                )));
                                remove_tree(destination)?;
                                fs::create_dir_all(destination)?;
                                pea_extract(engines, &payload, destination, password, work, emit)
                            }
                        }
                    });
                    crypto::scrub_plaintext(&payload);
                    let _ = fs::remove_file(payload);
                    result
                }
                Engine::PeaZip => pea_extract(engines, archive, destination, password, work, emit),
                Engine::SevenZip => {
                    seven_extract(engines, archive, destination, password, work, emit)
                }
                // 自动模式：先按 ZIP / 7z 解，失败再试 PEA，兼容被改名或扩展名不符的 PEA 归档。
                _ => match seven_extract(engines, archive, destination, password, work, emit) {
                    Ok(()) => Ok(()),
                    Err(error) => {
                        emit(Event::Log(format!(
                            "按 ZIP / 7z 解包失败，改用 PEA 尝试：{error:#}"
                        )));
                        remove_tree(destination)?;
                        fs::create_dir_all(destination)?;
                        pea_extract(engines, archive, destination, password, work, emit)
                    }
                },
            }
        })();
        match result {
            Ok(()) => return Ok(()),
            Err(e) => {
                emit(Event::Log(format!("第 {} 层尝试失败：{e:#}", layer.number)));
                failures.push(format!("{e:#}"));
            }
        }
    }
    let mut secrets: Vec<_> = passwords;
    secrets.sort_by_key(|p| std::cmp::Reverse(p.len()));
    // 每次尝试的失败都已写入日志；这里只保留最后一次，避免把"密码不正确"之类的
    // 中间尝试混进最终错误，掩盖真正的失败原因。
    let last = failures
        .pop()
        .unwrap_or_else(|| "没有可用的密码候选".into());
    bail!("{}", redact(&last, &secrets))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn zip_comment_truncation_is_repaired() {
        let stage = Scratch::new(&std::env::temp_dir(), ".pipeline-unit-", None).unwrap();
        let path = stage.path.join("commented.zip");
        let comment = "p".repeat(10_325);
        {
            let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
            zip.start_file("payload.mp4", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(b"0123456789").unwrap();
            zip.set_comment(comment.clone());
            zip.finish().unwrap();
        }
        let full = fs::read(&path).unwrap();
        fs::write(&path, &full[..full.len() - comment.len()]).unwrap();
        assert_eq!(
            zip_comment_overrun(&path).unwrap(),
            Some(((full.len() - comment.len() - 22) as u64, 10_325, 0))
        );
        let emit: Emit = Arc::new(|_| {});
        let repaired = repair_zip_comment(&path, &stage.path, &emit).unwrap();
        assert_eq!(repaired, path);
        assert_eq!(zip_comment_overrun(&path).unwrap(), None);
        let mut archive = zip::ZipArchive::new(File::open(&repaired).unwrap()).unwrap();
        assert_eq!(archive.len(), 1);
        let mut data = Vec::new();
        archive.by_index(0).unwrap().read_to_end(&mut data).unwrap();
        assert_eq!(data, b"0123456789");
    }

    #[test]
    fn real_sample_cleanup_removes_readonly_directories() {
        let stage = Scratch::new(&std::env::temp_dir(), "pipeline-readonly-", None).unwrap();
        let directory = stage.path.join("readonly");
        fs::create_dir(&directory).unwrap();
        fs::write(directory.join("payload.txt"), b"temporary payload").unwrap();
        let mut permissions = fs::metadata(&directory).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&directory, permissions).unwrap();
        let result = remove_tree(&directory);
        if directory.exists() {
            let mut permissions = fs::metadata(&directory).unwrap().permissions();
            permissions.set_readonly(false);
            fs::set_permissions(&directory, permissions).unwrap();
        }
        assert!(
            result.is_ok(),
            "readonly task directory cleanup failed: {result:?}"
        );
        assert!(!directory.exists());
    }

    fn publication_identity(path: &Path) -> (u32, u64) {
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        };
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)
            .unwrap();
        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        assert_ne!(
            unsafe { GetFileInformationByHandle(file.as_raw_handle() as _, &mut info) },
            0
        );
        (
            info.dwVolumeSerialNumber,
            ((info.nFileIndexHigh as u64) << 32) | info.nFileIndexLow as u64,
        )
    }

    #[test]
    fn publication_same_volume_preserves_identity_and_payload() {
        let stage = Scratch::new(&std::env::temp_dir(), "publication-synthetic-", None).unwrap();
        let source = stage.path.join("source");
        let output = stage.path.join("output");
        fs::create_dir_all(source.join("files")).unwrap();
        fs::create_dir(&output).unwrap();
        let small = vec![0x5a; 64 * 1024];
        for index in 0..128 {
            fs::write(source.join(format!("files/{index:04}.bin")), &small).unwrap();
        }
        let big = source.join("large.bin");
        let payload = vec![0xa5; 32 * 1024 * 1024];
        fs::write(&big, &payload).unwrap();
        let identity = publication_identity(&big);
        let directory_identity = publication_identity(&source.join("files"));
        let started = Instant::now();
        let result = publish(&[(source.clone(), output.clone())], &output);
        let elapsed = started.elapsed();
        result.unwrap();
        let target = output.join("large.bin");
        let same_identity = publication_identity(&target) == identity;
        assert_eq!(
            publication_identity(&output.join("files")),
            directory_identity,
            "validated subtree was copied or recreated"
        );
        assert_eq!(fs::read(&target).unwrap(), payload);
        for index in 0..128 {
            assert_eq!(
                fs::read(output.join(format!("files/{index:04}.bin"))).unwrap(),
                small
            );
        }
        println!("publication synthetic: bytes=41943040 files=129 elapsed_ms={:.3} identity_preserved={same_identity}", elapsed.as_secs_f64() * 1000.0);
        assert!(
            same_identity,
            "same-volume publication copied the payload into a different file"
        );
    }


    fn legacy_safe_ancestors(path: &Path) -> Result<()> {
        for part in path.ancestors() {
            match fs::symlink_metadata(part) {
                Ok(metadata) => ensure!(metadata.is_dir() && metadata.file_attributes() & 0x400 == 0, "输出路径含文件或重解析点：{}",part.display()),
                Err(e) if e.kind()==io::ErrorKind::NotFound => (),
                Err(e) => return Err(e).with_context(|| format!("检查输出路径 {}",part.display())),
            }
        }
        Ok(())
    }
    fn attributes_equivalent(path: &Path) {
        let old=fs::symlink_metadata(path).map(|m|m.file_attributes());let new=publish_attributes(path);
        match (&old,&new) { (Ok(a),Ok(b))=>assert_eq!(a&0x410,b&0x410,"attribute predicate: {}",path.display()), (Err(a),Err(b))=>assert_eq!(a.kind(),b.kind(),"error kind: {} old={a} new={b}",path.display()), _=>panic!("attribute result differs: {} old={old:?} new={new:?}",path.display()) }
        let old=legacy_safe_ancestors(path);let new=safe_ancestors(path);
        assert_eq!(old.is_ok(),new.is_ok(),"ancestor outcome differs: {} old={old:?} new={new:?}",path.display());
        let kind=|r:&Result<()>|r.as_ref().err().and_then(|e|e.chain().find_map(|e|e.downcast_ref::<io::Error>().map(|e|e.kind())));
        assert_eq!(kind(&old),kind(&new),"ancestor error kind differs: {}",path.display());
    }
    #[test]
    fn publication_attribute_predicates_match_legacy_for_paths_errors_and_locks() {
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;
        let stage=Scratch::new(&std::env::temp_dir(),"attribute-equivalence-",None).unwrap();
        let dir=stage.path.join("目录 😀");fs::create_dir(&dir).unwrap();let file=dir.join("file.txt");fs::write(&file,b"payload").unwrap();
        for path in [&dir,&file,&dir.join("missing"),&file.join("child"),Path::new(""),Path::new("."),Path::new("absent-relative/child")] { attributes_equivalent(path); }
        let invalid=PathBuf::from(OsString::from_wide(&[68,58,92,0,120]));attributes_equivalent(&invalid);
        let _held=OpenOptions::new().read(true).share_mode(0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(&dir).unwrap();
        attributes_equivalent(&dir);
        drop(_held);
        let held=OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();attributes_equivalent(&file);drop(held);
        let long=stage.path.join("long".repeat(48)).join("unicode目录".repeat(8));fs::create_dir_all(&long).unwrap();assert!(long.as_os_str().encode_wide().count()>260);attributes_equivalent(&long);attributes_equivalent(&long.join("missing"));
        let extended=fs::canonicalize(&long).unwrap();attributes_equivalent(&extended);
        let displaced=stage.path.join("saved-directory");fs::rename(&dir,&displaced).unwrap();fs::write(&dir,b"now a file").unwrap();attributes_equivalent(&dir.join("descendant"));assert!(safe_ancestors(&dir.join("descendant")).is_err());
    }
    #[test]
    fn publication_attribute_junction_ancestors_match_legacy_and_reject() {
        let stage=Scratch::new(&std::env::temp_dir(),"attribute-junction-",None).unwrap();let target=stage.path.join("external");let link=stage.path.join("junction");fs::create_dir(&target).unwrap();fs::write(target.join("keep.txt"),b"external-data").unwrap();
        let status=Command::new("cmd.exe").args(["/c","mklink","/J"]).arg(&link).arg(&target).stdout(Stdio::null()).status().unwrap();assert!(status.success());
        attributes_equivalent(&link);attributes_equivalent(&link.join("descendant"));assert!(safe_ancestors(&link).is_err());assert!(safe_ancestors(&link.join("descendant")).is_err());
        assert_eq!(fs::read(target.join("keep.txt")).unwrap(),b"external-data");fs::remove_dir(&link).unwrap();
    }
    #[test]
    fn publication_attribute_unc_error_and_long_unc_match_legacy() {
        let stage=Scratch::new(&std::env::temp_dir(),"attribute-unc-",None).unwrap();
        let drive=stage.path.components().next().unwrap().as_os_str().to_string_lossy();let tail=stage.path.strip_prefix(format!("{drive}\\")).unwrap();
        let local_unc=PathBuf::from(format!(r"\\localhost\{}$",drive.trim_end_matches(':'))).join(tail);
        let long_tail=PathBuf::from("segment".repeat(16)).join("unicode目录".repeat(8));fs::create_dir_all(stage.path.join(&long_tail)).unwrap();
        for path in [&local_unc,&local_unc.join("missing"),&local_unc.join("deep".repeat(70)),&local_unc.join(&long_tail)] { attributes_equivalent(path); }
        if fs::symlink_metadata(&local_unc).is_ok() {assert!(publish_attributes(&local_unc.join(&long_tail)).is_ok());assert!(local_unc.join(&long_tail).as_os_str().encode_wide().count()>260);}
        eprintln!("UNC_EQUIVALENCE {}",serde_json::json!({"path":local_unc.display().to_string(),"reachable":fs::symlink_metadata(&local_unc).is_ok(),"note":"If administrative share unavailable, equal error-kind path is checked; physical UNC success not claimed."}));
    }

    #[test]
    fn publication_attribute_access_denied_matches_legacy_and_propagates() {
        let stage=Scratch::new(&std::env::temp_dir(),"attribute-denied-",None).unwrap();let parent=stage.path.join("denied");let denied=parent.join("child");fs::create_dir_all(&denied).unwrap();
        let status=Command::new("icacls.exe").arg(&parent).args(["/deny","*S-1-1-0:(OI)(CI)(F)","/q"]).stdout(Stdio::null()).status().unwrap();assert!(status.success());
        let old=fs::symlink_metadata(&denied);let new=publish_attributes(&denied);let old_safe=legacy_safe_ancestors(&denied);let new_safe=safe_ancestors(&denied);
        let restore=Command::new("icacls.exe").arg(&parent).args(["/remove:d","*S-1-1-0","/t","/q"]).stdout(Stdio::null()).status().unwrap();assert!(restore.success());
        eprintln!("ACL_EQUIVALENCE old={old:?} new={new:?} old_safe={old_safe:?} new_safe={new_safe:?}");
        assert!(old.as_ref().is_err_and(|e|e.kind()==io::ErrorKind::PermissionDenied),"ACL fixture did not deny metadata access");
        assert!(new.is_err_and(|e|e.kind()==io::ErrorKind::PermissionDenied));assert!(old_safe.is_err() && new_safe.is_err());
    }


    #[test]
    #[ignore = "bounded publication benchmark; run explicitly"]
    fn publication_many_files_benchmark() {
        let stage = Scratch::new(&std::env::temp_dir(), "publication-many-", None).unwrap();
        let source = stage.path.join("source");
        let output = stage.path.join("output");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&output).unwrap();
        let mut expected = Vec::new();
        for index in 0..1536usize {
            let relative = PathBuf::from(format!("game/dir{:02}/file{index:04}.bin", index / 64));
            let file = source.join(&relative);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            let data = format!("fourfold fixture {index:04}\n")
                .repeat(64)
                .into_bytes();
            fs::write(&file, &data).unwrap();
            expected.push((relative, publication_identity(&file), data));
        }
        let started = Instant::now();
        publish(&[(source, output.clone())], &output).unwrap();
        let elapsed = started.elapsed();
        for (relative, identity, data) in &expected {
            let file = output.join(relative);
            assert_eq!(publication_identity(&file), *identity);
            assert_eq!(fs::read(file).unwrap(), *data);
        }
        println!("publication many-files: files={} elapsed_ms={:.3} all_identities_and_data_verified=true", expected.len(), elapsed.as_secs_f64() * 1000.0);
    }

    #[test]
    fn publication_subtree_race_rolls_back_only_owned_entries() {
        let stage = Scratch::new(&std::env::temp_dir(), "publication-subtree-race-", None).unwrap();
        let source = stage.path.join("source");
        let output = stage.path.join("output");
        let nested = source.join("game/bin");
        fs::create_dir_all(&nested).unwrap();
        fs::create_dir(&output).unwrap();
        fs::write(nested.join("payload.txt"), b"our nested payload").unwrap();
        fs::write(source.join("z.txt"), b"our last file").unwrap();
        for path in [&nested, &nested.join("payload.txt")] {
            let mut permissions = fs::metadata(path).unwrap().permissions();
            permissions.set_readonly(true);
            fs::set_permissions(path, permissions).unwrap();
        }
        let result = publish_with_hook(&[(source.clone(), output.clone())], &output, || {
            fs::write(output.join("z.txt"), b"racing external file")?;
            Ok(())
        });
        assert!(result.is_err());
        assert!(
            !source.join("game").exists(),
            "subtree rename was not exercised"
        );
        assert!(
            !output.join("game").exists(),
            "owned subtree survived rollback"
        );
        assert_eq!(
            fs::read(output.join("z.txt")).unwrap(),
            b"racing external file"
        );
        assert_eq!(fs::read_dir(&output).unwrap().count(), 1);
    }

    #[test]
    fn publication_racing_directory_is_never_merged_or_replaced() {
        let stage = Scratch::new(
            &std::env::temp_dir(),
            "publication-directory-collision-",
            None,
        )
        .unwrap();
        let source = stage.path.join("source");
        let output = stage.path.join("output");
        fs::create_dir_all(source.join("game")).unwrap();
        fs::create_dir(&output).unwrap();
        fs::write(source.join("game/payload.txt"), b"our payload").unwrap();
        let result = publish_with_hook(&[(source.clone(), output.clone())], &output, || {
            fs::create_dir(output.join("game"))?;
            fs::write(output.join("game/sentinel.txt"), b"external tree")?;
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(
            fs::read(source.join("game/payload.txt")).unwrap(),
            b"our payload"
        );
        assert_eq!(
            fs::read(output.join("game/sentinel.txt")).unwrap(),
            b"external tree"
        );
        assert!(!output.join("game/payload.txt").exists());
    }

    #[test]
    fn publication_racing_multi_root_merge_directory_is_never_adopted() {
        let stage = Scratch::new(
            &std::env::temp_dir(),
            "publication-merge-directory-race-",
            None,
        )
        .unwrap();
        let first = stage.path.join("first");
        let second = stage.path.join("second");
        let output = stage.path.join("output");
        fs::create_dir_all(first.join("nested")).unwrap();
        fs::create_dir_all(second.join("nested")).unwrap();
        fs::create_dir(&output).unwrap();
        fs::write(first.join("nested/a.txt"), b"first root").unwrap();
        fs::write(second.join("nested/b.txt"), b"second root").unwrap();
        let result = publish_with_hook(
            &[
                (first.clone(), output.clone()),
                (second.clone(), output.clone()),
            ],
            &output,
            || {
                fs::create_dir(output.join("nested"))?;
                fs::write(
                    output.join("nested/external.txt"),
                    b"racing external content",
                )?;
                Ok(())
            },
        );
        assert!(result.is_err(), "new external merge directory was adopted");
        assert_eq!(fs::read(first.join("nested/a.txt")).unwrap(), b"first root");
        assert_eq!(
            fs::read(second.join("nested/b.txt")).unwrap(),
            b"second root"
        );
        assert_eq!(
            fs::read(output.join("nested/external.txt")).unwrap(),
            b"racing external content"
        );
        assert_eq!(fs::read_dir(output.join("nested")).unwrap().count(), 1);
        assert_eq!(fs::read_dir(output).unwrap().count(), 1);
    }

    #[test]
    fn publication_preexisting_multi_root_merge_directory_is_preserved_and_locked() {
        let stage =
            Scratch::new(&std::env::temp_dir(), "publication-existing-merge-", None).unwrap();
        let first = stage.path.join("first");
        let second = stage.path.join("second");
        let output = stage.path.join("output");
        fs::create_dir_all(first.join("nested")).unwrap();
        fs::create_dir_all(second.join("nested")).unwrap();
        fs::create_dir_all(output.join("nested")).unwrap();
        fs::write(first.join("nested/a.txt"), b"first root").unwrap();
        fs::write(second.join("nested/b.txt"), b"second root").unwrap();
        fs::write(
            output.join("nested/external.txt"),
            b"preexisting external content",
        )
        .unwrap();
        let identity = publication_identity(&output.join("nested"));
        publish_with_hook(
            &[(first, output.clone()), (second, output.clone())],
            &output,
            || {
                ensure!(
                    fs::rename(output.join("nested"), stage.path.join("replaced")).is_err(),
                    "preexisting merge directory was replaceable"
                );
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(publication_identity(&output.join("nested")), identity);
        assert_eq!(
            fs::read(output.join("nested/a.txt")).unwrap(),
            b"first root"
        );
        assert_eq!(
            fs::read(output.join("nested/b.txt")).unwrap(),
            b"second root"
        );
        assert_eq!(
            fs::read(output.join("nested/external.txt")).unwrap(),
            b"preexisting external content"
        );
        assert_eq!(fs::read_dir(output.join("nested")).unwrap().count(), 3);
        assert_eq!(fs::read_dir(output).unwrap().count(), 1);
    }

    fn publication_moved_validation_open_failure_probe(directory: bool, replacement: bool) {
        use std::cell::{Cell, RefCell};
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;

        let stage = Scratch::new(&std::env::temp_dir(), "publication-f01-", None).unwrap();
        let source = stage.path.join("source");
        let output = stage.path.join("output");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&output).unwrap();
        fs::write(output.join("keep.txt"), b"existing external data").unwrap();
        let relative = if directory { "game" } else { "a.txt" };
        let original = source.join(relative);
        if directory {
            fs::create_dir_all(original.join("bin")).unwrap();
            fs::write(original.join("bin/a.txt"), b"archive-data").unwrap();
        } else {
            fs::write(&original, b"archive-data").unwrap();
        }
        let identity = publish_path_identity(&original).unwrap();
        let target = output.join(relative);
        let saved = stage.path.join("moved-original");
        let held = RefCell::new(None::<File>);
        let moved_count = Cell::new(0);
        let result = publish_with_move(
            &[(source.clone(), output.clone())],
            &output,
            || Ok(()),
            |from, to| {
                let moved = move_publish_entry(from, to)?;
                if moved {
                    assert_eq!(to, target);
                    moved_count.set(moved_count.get() + 1);
                    if replacement {
                        fs::rename(to, &saved)?;
                        if directory {
                            fs::create_dir_all(to.join("bin"))?;
                            fs::write(to.join("bin/a.txt"), b"foreign-data")?;
                        } else {
                            fs::write(to, b"foreign-data")?;
                        }
                    }
                    *held.borrow_mut() = Some(
                        OpenOptions::new()
                            .read(true)
                            .share_mode(1 | 2)
                            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                            .open(to)?,
                    );
                }
                Ok(moved)
            },
        );
        assert_eq!(moved_count.get(), 1, "real move was not exercised");
        assert!(!original.exists());
        assert!(held.borrow().is_some(), "external lock was not retained");
        let error = result.expect_err("locked target passed DELETE-access validation");
        assert!(error.chain().any(|cause| cause
            .downcast_ref::<io::Error>()
            .is_some_and(|error| error.raw_os_error() == Some(32))));
        let diagnostic = format!("{error:#}");
        assert!(target.exists());
        if replacement {
            assert_ne!(publish_path_identity(&target).unwrap(), identity);
            let (saved_payload, foreign_payload) = if directory {
                (saved.join("bin/a.txt"), target.join("bin/a.txt"))
            } else {
                (saved.clone(), target.clone())
            };
            assert_eq!(fs::read(saved_payload).unwrap(), b"archive-data");
            assert_eq!(fs::read(foreign_payload).unwrap(), b"foreign-data");
        } else {
            assert_eq!(publish_path_identity(&target).unwrap(), identity);
            if directory {
                assert!(
                    !target.join("bin").exists(),
                    "unlocked owned descendants survived rollback"
                );
            } else {
                assert_eq!(fs::read(&target).unwrap(), b"archive-data");
            }
        }
        assert_eq!(
            fs::read(output.join("keep.txt")).unwrap(),
            b"existing external data"
        );
        println!(
            "F01 kind={} replacement={replacement} real_moves={} source_missing=true residual={} diagnostic={diagnostic}",
            if directory { "tree" } else { "file" },
            moved_count.get(),
            target.display(),
        );
        drop(held.into_inner());
        assert!(
            diagnostic.contains("输出回滚有残留"),
            "moved entry has no residual diagnostic: {diagnostic}"
        );
        let remaining = if directory {
            tree(&target).unwrap()
        } else {
            Vec::new()
        };
        for residual in std::iter::once(&target).chain(remaining.iter()) {
            assert!(
                diagnostic.contains(&format!("{}：", residual.display())),
                "residual target is missing: {}: {diagnostic}",
                residual.display()
            );
        }
    }

    #[test]
    fn publication_moved_file_validation_open_failure_reports_locked_residual() {
        publication_moved_validation_open_failure_probe(false, false);
    }

    #[test]
    fn publication_moved_subtree_validation_open_failure_reports_locked_residual() {
        publication_moved_validation_open_failure_probe(true, false);
    }

    #[test]
    fn publication_moved_file_validation_open_failure_preserves_replacement() {
        publication_moved_validation_open_failure_probe(false, true);
    }

    #[test]
    fn publication_moved_subtree_validation_open_failure_preserves_replacement() {
        publication_moved_validation_open_failure_probe(true, true);
    }

    fn publication_source_replacement_probe(directory: bool) {
        let stage = Scratch::new(&std::env::temp_dir(), "publication-source-swap-", None).unwrap();
        let source = stage.path.join("source");
        let output = stage.path.join("output");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&output).unwrap();
        let file = source.join("a.txt");
        let saved = source.join("saved.txt");
        fs::write(&file, b"archive-data").unwrap();
        let result = publish_with_move(
            &[(source.clone(), output.clone())],
            &output,
            || Ok(()),
            |from, target| {
                if from == file {
                    fs::rename(from, &saved)?;
                    if directory {
                        fs::create_dir(from)?;
                        fs::write(from.join("sentinel.txt"), b"external directory")?;
                    } else {
                        fs::write(from, b"foreign-data")?;
                    }
                }
                move_publish_entry(from, target)
            },
        );
        assert!(
            result.is_err(),
            "source replacement was accepted as validated output"
        );
        assert!(
            !output.join("a.txt").exists(),
            "replacement was published as a payload: {result:?}"
        );
        assert_eq!(fs::read(&saved).unwrap(), b"archive-data");
        if directory {
            assert_eq!(
                fs::read(file.join("sentinel.txt")).unwrap(),
                b"external directory"
            );
        } else {
            assert_eq!(fs::read(&file).unwrap(), b"foreign-data");
        }
    }

    #[test]
    fn publication_source_replaced_by_directory_is_detected_and_preserved() {
        publication_source_replacement_probe(true);
    }

    #[test]
    fn publication_source_replaced_by_same_length_file_is_detected_and_preserved() {
        publication_source_replacement_probe(false);
    }

    fn publication_replaced_output_rollback_probe(directory: bool) {
        let stage = Scratch::new(&std::env::temp_dir(), "publication-owned-swap-", None).unwrap();
        let source = stage.path.join("source");
        let output = stage.path.join("output");
        let saved = stage.path.join("saved-payload.txt");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&output).unwrap();
        fs::write(source.join("a.txt"), b"archive-data").unwrap();
        fs::write(source.join("z.txt"), b"last payload").unwrap();
        let result = publish_with_move(
            &[(source, output.clone())],
            &output,
            || Ok(()),
            |from, target| {
                if from.file_name().unwrap() == "z.txt" {
                    let first = output.join("a.txt");
                    fs::rename(&first, &saved)?;
                    if directory {
                        fs::create_dir(&first)?;
                        fs::write(first.join("external.txt"), b"external directory")?;
                    } else {
                        fs::write(first, b"foreign-data")?;
                    }
                    return Err(io::Error::other("injected second-move failure"));
                }
                move_publish_entry(from, target)
            },
        );
        assert!(result.is_err());
        assert_eq!(fs::read(saved).unwrap(), b"archive-data");
        assert!(!output.join("z.txt").exists());
        if directory {
            assert_eq!(
                fs::read(output.join("a.txt/external.txt")).unwrap(),
                b"external directory"
            );
        } else {
            assert_eq!(fs::read(output.join("a.txt")).unwrap(), b"foreign-data");
        }
    }

    #[test]
    fn publication_rollback_preserves_replacement_directory() {
        publication_replaced_output_rollback_probe(true);
    }

    #[test]
    fn publication_rollback_preserves_same_length_replacement_file() {
        publication_replaced_output_rollback_probe(false);
    }

    fn publication_subtree_source_replacement_probe(directory: bool) {
        let stage = Scratch::new(
            &std::env::temp_dir(),
            "publication-subtree-source-swap-",
            None,
        )
        .unwrap();
        let source = stage.path.join("source");
        let output = stage.path.join("output");
        let game = source.join("game");
        let saved = stage.path.join("saved-payload.txt");
        fs::create_dir_all(&game).unwrap();
        fs::create_dir(&output).unwrap();
        fs::write(game.join("payload.txt"), b"archive-data").unwrap();
        let result = publish_with_move(
            &[(source, output.clone())],
            &output,
            || Ok(()),
            |from, target| {
                if from == game {
                    let file = from.join("payload.txt");
                    fs::rename(&file, &saved)?;
                    if directory {
                        fs::create_dir(&file)?;
                        fs::write(file.join("sentinel.txt"), b"external directory")?;
                    } else {
                        fs::write(file, b"foreign-data")?;
                    }
                }
                move_publish_entry(from, target)
            },
        );
        assert!(result.is_err());
        assert_eq!(fs::read(saved).unwrap(), b"archive-data");
        assert!(fs::read_dir(output).unwrap().next().is_none());
        if directory {
            assert_eq!(
                fs::read(game.join("payload.txt/sentinel.txt")).unwrap(),
                b"external directory"
            );
        } else {
            assert_eq!(fs::read(game.join("payload.txt")).unwrap(), b"foreign-data");
        }
    }

    #[test]
    fn publication_subtree_source_replaced_by_directory_is_detected_and_restored() {
        publication_subtree_source_replacement_probe(true);
    }

    #[test]
    fn publication_subtree_source_replaced_by_same_length_file_is_detected_and_restored() {
        publication_subtree_source_replacement_probe(false);
    }

    #[test]
    fn publication_subtree_root_replacement_is_detected_and_restored() {
        let stage = Scratch::new(
            &std::env::temp_dir(),
            "publication-subtree-root-swap-",
            None,
        )
        .unwrap();
        let source = stage.path.join("source");
        let output = stage.path.join("output");
        let game = source.join("game");
        let saved = stage.path.join("saved-tree");
        fs::create_dir_all(&game).unwrap();
        fs::create_dir(&output).unwrap();
        fs::write(game.join("payload.txt"), b"archive-data").unwrap();
        let result = publish_with_move(
            &[(source, output.clone())],
            &output,
            || Ok(()),
            |from, target| {
                if from == game {
                    fs::rename(from, &saved)?;
                    fs::create_dir(from)?;
                    fs::write(from.join("payload.txt"), b"foreign-data")?;
                }
                move_publish_entry(from, target)
            },
        );
        assert!(result.is_err());
        assert_eq!(
            fs::read(saved.join("payload.txt")).unwrap(),
            b"archive-data"
        );
        assert_eq!(fs::read(game.join("payload.txt")).unwrap(), b"foreign-data");
        assert!(fs::read_dir(output).unwrap().next().is_none());
    }

    #[test]
    fn publication_same_length_source_replacement_after_preflight_is_rejected() {
        let stage = Scratch::new(
            &std::env::temp_dir(),
            "publication-source-before-swap-",
            None,
        )
        .unwrap();
        let source = stage.path.join("source");
        let output = stage.path.join("output");
        let saved = stage.path.join("saved-payload.txt");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&output).unwrap();
        fs::write(source.join("payload.txt"), b"archive-data").unwrap();
        let result = publish_with_hook(&[(source.clone(), output.clone())], &output, || {
            fs::rename(source.join("payload.txt"), &saved)?;
            fs::write(source.join("payload.txt"), b"foreign-data")?;
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(fs::read(saved).unwrap(), b"archive-data");
        assert_eq!(
            fs::read(source.join("payload.txt")).unwrap(),
            b"foreign-data"
        );
        assert!(fs::read_dir(output).unwrap().next().is_none());
    }

    #[test]
    fn publication_readonly_direct_file_keeps_identity_and_attributes() {
        let stage =
            Scratch::new(&std::env::temp_dir(), "publication-readonly-direct-", None).unwrap();
        let source = stage.path.join("source");
        let output = stage.path.join("output");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&output).unwrap();
        let file = source.join("payload.txt");
        fs::write(&file, b"archive-data").unwrap();
        let identity = publication_identity(&file);
        let mut permissions = fs::metadata(&file).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&file, permissions).unwrap();
        publish(&[(source, output.clone())], &output).unwrap();
        assert_eq!(publication_identity(&output.join("payload.txt")), identity);
        assert!(fs::metadata(output.join("payload.txt"))
            .unwrap()
            .permissions()
            .readonly());
        assert_eq!(
            fs::read(output.join("payload.txt")).unwrap(),
            b"archive-data"
        );
    }

    #[test]
    fn publication_source_replaced_by_junction_never_moves_external_target() {
        let stage = Scratch::new(
            &std::env::temp_dir(),
            "publication-source-junction-swap-",
            None,
        )
        .unwrap();
        let source = stage.path.join("source");
        let output = stage.path.join("output");
        let external = stage.path.join("external");
        let saved = stage.path.join("saved-payload.txt");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&output).unwrap();
        fs::create_dir(&external).unwrap();
        fs::write(source.join("a.txt"), b"archive-data").unwrap();
        fs::write(external.join("sentinel.txt"), b"external target").unwrap();
        let identity = publication_identity(&external);
        let result = publish_with_move(
            &[(source.clone(), output.clone())],
            &output,
            || Ok(()),
            |from, target| {
                fs::rename(from, &saved)?;
                let created = Command::new("cmd.exe")
                    .args(["/d", "/c", "mklink", "/J"])
                    .arg(from)
                    .arg(&external)
                    .output()?;
                if !created.status.success() {
                    return Err(io::Error::other("junction fixture creation failed"));
                }
                move_publish_entry(from, target)
            },
        );
        assert!(result.is_err());
        assert_eq!(fs::read(saved).unwrap(), b"archive-data");
        assert_eq!(publication_identity(&external), identity);
        assert_eq!(
            fs::read(external.join("sentinel.txt")).unwrap(),
            b"external target"
        );
        assert!(fs::read_dir(output).unwrap().next().is_none());
        assert_ne!(
            fs::symlink_metadata(source.join("a.txt"))
                .unwrap()
                .file_attributes()
                & 0x400,
            0
        );
    }

    #[test]
    fn publication_rechecks_source_directories_for_reparse_points() {
        let stage =
            Scratch::new(&std::env::temp_dir(), "publication-source-reparse-", None).unwrap();
        let source = stage.path.join("source");
        let output = stage.path.join("output");
        let external = stage.path.join("external");
        fs::create_dir_all(source.join("game")).unwrap();
        fs::create_dir(&output).unwrap();
        fs::create_dir(&external).unwrap();
        fs::write(source.join("game/payload.txt"), b"our payload").unwrap();
        fs::write(external.join("payload.txt"), b"external payload").unwrap();
        let result = publish_with_hook(&[(source.clone(), output.clone())], &output, || {
            fs::rename(source.join("game"), source.join("saved"))?;
            let created = Command::new("cmd.exe")
                .args(["/d", "/c", "mklink", "/J"])
                .arg(source.join("game"))
                .arg(&external)
                .output()?;
            ensure!(created.status.success(), "junction creation failed");
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(
            fs::read(external.join("payload.txt")).unwrap(),
            b"external payload"
        );
        assert_eq!(
            fs::read(source.join("saved/payload.txt")).unwrap(),
            b"our payload"
        );
        assert_eq!(fs::read_dir(output).unwrap().count(), 0);
    }

    #[test]
    fn publication_rejects_source_length_changes_before_move() {
        let stage =
            Scratch::new(&std::env::temp_dir(), "publication-source-growth-", None).unwrap();
        let source = stage.path.join("source");
        let output = stage.path.join("output");
        fs::create_dir_all(source.join("game")).unwrap();
        fs::create_dir(&output).unwrap();
        fs::write(source.join("game/payload.txt"), b"original").unwrap();
        let result = publish_with_hook(&[(source.clone(), output.clone())], &output, || {
            fs::write(source.join("game/payload.txt"), b"changed after planning")?;
            Ok(())
        });
        assert!(result.is_err());
        assert!(source.join("game/payload.txt").exists());
        assert_eq!(fs::read_dir(output).unwrap().count(), 0);
    }

    #[test]
    fn publication_copy_fallback_validates_data_and_preserves_readonly_source() {
        let stage = Scratch::new(&std::env::temp_dir(), "publication-copy-", None).unwrap();
        let source = stage.path.join("source");
        let output = stage.path.join("output");
        fs::create_dir_all(source.join("game/bin")).unwrap();
        fs::create_dir(&output).unwrap();
        let file = source.join("game/bin/payload.bin");
        let data: Vec<_> = (0..131071).map(|index| (index % 251) as u8).collect();
        fs::write(&file, &data).unwrap();
        let identity = publication_identity(&file);
        let mut permissions = fs::metadata(&file).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&file, permissions).unwrap();
        publish_with_move(
            &[(source, output.clone())],
            &output,
            || Ok(()),
            |_, _| Ok(false),
        )
        .unwrap();
        let target = output.join("game/bin/payload.bin");
        assert_eq!(fs::read(&target).unwrap(), data);
        assert_eq!(fs::read(&file).unwrap(), data);
        assert_ne!(publication_identity(&target), identity);
        assert!(fs::metadata(&target).unwrap().permissions().readonly());
    }

    #[test]
    fn publication_copy_fallback_failure_rolls_back_only_owned_entries() {
        let stage = Scratch::new(&std::env::temp_dir(), "publication-copy-failure-", None).unwrap();
        let source = stage.path.join("source");
        let output = stage.path.join("output");
        fs::create_dir_all(source.join("game")).unwrap();
        fs::create_dir(&output).unwrap();
        fs::write(source.join("game/a.txt"), b"copied first").unwrap();
        let locked = source.join("z.txt");
        fs::write(&locked, b"locked last").unwrap();
        fs::write(output.join("sentinel.txt"), b"pre-existing").unwrap();
        let _held = OpenOptions::new()
            .read(true)
            .share_mode(2 | 4)
            .open(&locked)
            .unwrap();
        assert!(publish_with_move(
            &[(source.clone(), output.clone())],
            &output,
            || Ok(()),
            |_, _| Ok(false)
        )
        .is_err());
        assert_eq!(
            fs::read(source.join("game/a.txt")).unwrap(),
            b"copied first"
        );
        assert_eq!(
            fs::read(output.join("sentinel.txt")).unwrap(),
            b"pre-existing"
        );
        assert_eq!(fs::read_dir(output).unwrap().count(), 1);
    }

    #[test]
    fn publication_existing_output_is_never_overwritten() {
        let stage = Scratch::new(&std::env::temp_dir(), "publication-collision-", None).unwrap();
        let source = stage.path.join("source");
        let output = stage.path.join("output");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&output).unwrap();
        fs::write(source.join("a.txt"), b"new a").unwrap();
        fs::write(source.join("z.txt"), b"new z").unwrap();
        fs::write(output.join("z.txt"), b"existing z").unwrap();
        assert!(publish(&[(source.clone(), output.clone())], &output).is_err());
        assert_eq!(fs::read(output.join("z.txt")).unwrap(), b"existing z");
        assert!(!output.join("a.txt").exists());
        assert_eq!(fs::read_dir(&output).unwrap().count(), 1);
    }

    #[test]
    fn publication_failure_rolls_back_readonly_payload_only() {
        let stage = Scratch::new(&std::env::temp_dir(), "publication-rollback-", None).unwrap();
        let source = stage.path.join("source");
        let output = stage.path.join("output");
        fs::create_dir_all(source.join("nested")).unwrap();
        fs::create_dir(&output).unwrap();
        fs::write(output.join("existing.txt"), b"preserve existing").unwrap();
        let first = source.join("nested/a-readonly.txt");
        let locked = source.join("z-locked.txt");
        fs::write(&first, b"first result").unwrap();
        fs::write(&locked, b"locked result").unwrap();
        let mut permissions = fs::metadata(&first).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&first, permissions).unwrap();
        let _held = OpenOptions::new()
            .read(true)
            .share_mode(2 | 4)
            .open(&locked)
            .unwrap();
        assert!(publish(&[(source, output.clone())], &output).is_err());
        assert_eq!(
            fs::read(output.join("existing.txt")).unwrap(),
            b"preserve existing"
        );
        assert_eq!(
            fs::read_dir(&output).unwrap().count(),
            1,
            "partial output survived rollback"
        );
    }

    #[test]
    fn publication_cross_volume_copies_and_flushes_owned_payload() {
        let Some(cross_root) =
            std::env::var_os("FOURFOLD_CROSS_VOLUME_TEST_ROOT").filter(|root| !root.is_empty())
        else {
            println!("cross-volume fixture not requested");
            return;
        };
        let cross_root = PathBuf::from(cross_root);
        assert_eq!(cross_root.parent(), Some(Path::new("E:/FourFoldBench")));
        assert!(cross_root
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("245-tests-"));
        let stage = Scratch::new(&std::env::temp_dir(), "publication-cross-", None).unwrap();
        let destination = Scratch::new(&cross_root, "owned-", None).unwrap();
        let source = stage.path.join("source");
        let output = destination.path.join("output");
        fs::create_dir_all(source.join("nested")).unwrap();
        fs::create_dir(&output).unwrap();
        let file = source.join("nested/payload.bin");
        let data: Vec<u8> = (0..2 * 1024 * 1024)
            .map(|index| (index % 251) as u8)
            .collect();
        fs::write(&file, &data).unwrap();
        let source_identity = publication_identity(&file);
        let started = Instant::now();
        publish(&[(source.clone(), output.clone())], &output).unwrap();
        let target = output.join("nested/payload.bin");
        let target_identity = publication_identity(&target);
        assert_ne!(
            source_identity.0, target_identity.0,
            "fixture did not cross volumes"
        );
        assert_eq!(fs::read(&target).unwrap(), data);
        assert_eq!(fs::read(&file).unwrap(), data);
        println!(
            "publication cross-volume: bytes={} elapsed_ms={:.3} source_volume={} output_volume={}",
            data.len(),
            started.elapsed().as_secs_f64() * 1000.0,
            source_identity.0,
            target_identity.0
        );
    }

    #[test]
    fn publication_racing_collision_rolls_back_only_our_files() {
        let stage = Scratch::new(&std::env::temp_dir(), "publication-race-", None).unwrap();
        let source = stage.path.join("source");
        let output = stage.path.join("output");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&output).unwrap();
        fs::write(source.join("a.txt"), b"our first file").unwrap();
        fs::write(source.join("z.txt"), b"our last file").unwrap();
        let result = publish_with_hook(&[(source, output.clone())], &output, || {
            fs::write(output.join("z.txt"), b"racing external file")?;
            Ok(())
        });
        assert!(result.is_err());
        assert!(!output.join("a.txt").exists());
        assert_eq!(
            fs::read(output.join("z.txt")).unwrap(),
            b"racing external file"
        );
        assert_eq!(fs::read_dir(&output).unwrap().count(), 1);
    }

    #[test]
    fn publication_output_directory_replacement_is_blocked() {
        let stage =
            Scratch::new(&std::env::temp_dir(), "publication-directory-race-", None).unwrap();
        let source = stage.path.join("source");
        let output = stage.path.join("output");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&output).unwrap();
        fs::write(source.join("payload.txt"), b"payload").unwrap();
        publish_with_hook(&[(source, output.clone())], &output, || {
            ensure!(
                fs::rename(&output, stage.path.join("replaced")).is_err(),
                "output directory was replaceable during publication"
            );
            Ok(())
        })
        .unwrap();
        assert_eq!(fs::read(output.join("payload.txt")).unwrap(), b"payload");
    }

    #[test]
    fn publication_reparse_output_is_never_followed() {
        let stage = Scratch::new(&std::env::temp_dir(), "publication-reparse-", None).unwrap();
        let source = stage.path.join("source");
        let external = stage.path.join("external");
        let output = stage.path.join("junction");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&external).unwrap();
        fs::write(source.join("payload.txt"), b"new payload").unwrap();
        fs::write(external.join("sentinel.txt"), b"preserve external").unwrap();
        let created = Command::new("cmd.exe")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&output)
            .arg(&external)
            .output()
            .unwrap();
        assert!(
            created.status.success(),
            "junction creation failed: {}",
            String::from_utf8_lossy(&created.stderr)
        );
        assert!(publish(&[(source, output.clone())], &output).is_err());
        assert!(!external.join("payload.txt").exists());
        assert_eq!(
            fs::read(external.join("sentinel.txt")).unwrap(),
            b"preserve external"
        );
    }

    #[test]
    fn publication_readonly_payload_moves_without_copying() {
        let stage = Scratch::new(&std::env::temp_dir(), "publication-readonly-", None).unwrap();
        let source = stage.path.join("source");
        let output = stage.path.join("output");
        let nested = source.join("nested");
        fs::create_dir_all(&nested).unwrap();
        fs::create_dir(&output).unwrap();
        let file = nested.join("payload.txt");
        fs::write(&file, b"readonly payload").unwrap();
        let identity = publication_identity(&file);
        for path in [&file, &nested] {
            let mut permissions = fs::metadata(path).unwrap().permissions();
            permissions.set_readonly(true);
            fs::set_permissions(path, permissions).unwrap();
        }
        publish(&[(source, output.clone())], &output).unwrap();
        let target = output.join("nested/payload.txt");
        assert_eq!(publication_identity(&target), identity);
        assert_eq!(fs::read(&target).unwrap(), b"readonly payload");
        assert!(fs::metadata(target).unwrap().permissions().readonly());
    }

    #[test]
    fn publication_distinct_roots_number_case_insensitive_file_collisions() {
        let stage = Scratch::new(&std::env::temp_dir(), "publication-duplicates-", None).unwrap();
        let first = stage.path.join("first");
        let second = stage.path.join("second");
        let output = stage.path.join("output");
        for path in [&first, &second, &output] {
            fs::create_dir(path).unwrap();
        }
        fs::write(first.join("Payload.txt"), b"first").unwrap();
        fs::write(second.join("payload.TXT"), b"second").unwrap();
        publish(
            &[(first, output.clone()), (second, output.clone())],
            &output,
        )
        .unwrap();
        assert_eq!(fs::read(output.join("Payload.txt")).unwrap(), b"first");
        assert_eq!(fs::read(output.join("payload (2).TXT")).unwrap(), b"second");
        assert_eq!(fs::read_dir(output).unwrap().count(), 2);
    }

    #[test]
    fn publication_cross_volume_rollback_preserves_existing_output() {
        let Some(cross_root) =
            std::env::var_os("FOURFOLD_CROSS_VOLUME_TEST_ROOT").filter(|root| !root.is_empty())
        else {
            return;
        };
        let cross_root = PathBuf::from(cross_root);
        assert_eq!(cross_root.parent(), Some(Path::new("E:/FourFoldBench")));
        assert!(cross_root
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("245-tests-"));
        let stage = Scratch::new(&std::env::temp_dir(), "publication-cross-fail-", None).unwrap();
        let destination = Scratch::new(&cross_root, "owned-", None).unwrap();
        let source = stage.path.join("source");
        let output = destination.path.join("output");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&output).unwrap();
        fs::write(source.join("a.txt"), b"copied first").unwrap();
        let locked = source.join("z.txt");
        fs::write(&locked, b"locked second").unwrap();
        fs::write(output.join("sentinel.txt"), b"existing").unwrap();
        let _held = OpenOptions::new()
            .read(true)
            .share_mode(2 | 4)
            .open(&locked)
            .unwrap();
        assert!(publish(&[(source, output.clone())], &output).is_err());
        assert_eq!(fs::read_dir(&output).unwrap().count(), 1);
        assert_eq!(fs::read(output.join("sentinel.txt")).unwrap(), b"existing");
    }

    #[test]
    fn stage_zip_alias_only_changes_private_extension_and_preserves_file_identity() {
        let stage = Scratch::new(&std::env::temp_dir(), "stage-alias-", None).unwrap();
        let source = stage.path.join("第二层.MP4");
        let bytes = b"PK\x03\x04 byte-identical ZIP content";
        fs::write(&source, bytes).unwrap();
        let identity = publication_identity(&source);
        let emit: Emit = Arc::new(|_| {});
        let (unchanged, holder) = stage_archive(&source, &stage.path, 1, &emit).unwrap();
        assert_eq!(unchanged, source);
        assert!(holder.is_none());
        let (normalized, holder) = stage_archive(&source, &stage.path, 2, &emit).unwrap();
        assert_eq!(normalized.file_name().unwrap(), "第二层.zip");
        assert_eq!(publication_identity(&normalized), identity);
        assert_eq!(fs::read(&normalized).unwrap(), bytes);
        assert!(!source.exists());
        drop(holder);
        assert!(!normalized.exists());
    }

    #[test]
    fn embedded_extractor_rejects_parent_paths() {
        let stage = Scratch::new(&std::env::temp_dir(), ".pipeline-unit-", None).unwrap();
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("../escape", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"bad").unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        assert!(unpack_embedded(&bytes, &stage.path).is_err());
        assert!(!stage.path.parent().unwrap().join("escape").exists());
    }
}
