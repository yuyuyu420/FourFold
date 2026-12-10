use crate::{
    crypto,
    model::{BatchReport, Emit, Engine, Event, Layer, Request},
    platform::{EngineCacheLock, PasswordWindows, ProcessFamily},
};
use anyhow::{anyhow, bail, ensure, Context, Result};
use std::{
    collections::{BTreeMap, HashSet},
    ffi::{OsStr, OsString},
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, Cursor, Read, Seek, SeekFrom, Write},
    os::windows::{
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
    if metadata.is_dir() && metadata.file_attributes() & 0x400 == 0 {
        for entry in fs::read_dir(path)? {
            remove_tree(&entry?.path())?;
        }
        fs::remove_dir(path)
    } else {
        if metadata.permissions().readonly() {
            let mut p = metadata.permissions();
            p.set_readonly(false);
            fs::set_permissions(path, p)?;
        }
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
                );
                match &result {
                    Ok(outputs) => emit(Event::Task {
                        index,
                        state: "完成".into(),
                        detail: outputs
                            .iter()
                            .map(|p| p.display().to_string())
                            .collect::<Vec<_>>()
                            .join("；"),
                    }),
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
        }
    }
    result.sort();
    Ok(result)
}
fn archives(roots: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for root in roots {
        for path in tree(root)? {
            if path.is_file()
                && path
                    .extension()
                    .and_then(OsStr::to_str)
                    .map(|s| {
                        [
                            "zip", "7z", "pea", "mp4", "enc", "rar", "tar", "gz", "bz2", "xz",
                        ]
                        .contains(&s.to_lowercase().as_str())
                    })
                    .unwrap_or(false)
            {
                found.push(path);
            }
        }
    }
    found.sort();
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
) -> Result<Vec<PathBuf>> {
    validate_layers(layers)?;
    let emit = protected_emit(emit, layers, vault_passwords);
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
    let mut roots: Vec<StageRoot> = Vec::new();
    let mut completed = Vec::new();
    for (index, layer) in layers.iter().enumerate() {
        let mut candidates = Vec::new();
        if index == 0 {
            candidates.push((input.clone(), None));
        } else {
            for mut root in std::mem::take(&mut roots) {
                let next = archives(std::slice::from_ref(&root.path))?;
                if next.is_empty() {
                    // Keep completed branches outside the stage that the next layer cleans.
                    let holder = scratch
                        .path
                        .join(format!("completed-{}", Uuid::new_v4().simple()));
                    fs::create_dir(&holder)?;
                    let destination =
                        holder.join(root.path.file_name().context("完成分支缺少目录名")?);
                    fs::rename(&root.path, &destination).context("保留已完成解压分支失败")?;
                    root.path = destination;
                    completed.push(root);
                } else {
                    for archive in next {
                        candidates.push((archive, Some(root.anchor.clone())));
                    }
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
            extract_layer(
                engines,
                &archive,
                &destination,
                layer,
                vault_passwords,
                &scratch.path,
                &emit,
            )
            .with_context(|| format!("第 {} 层处理失败：{}", layer.number, archive.display()))?;
            emit(Event::Log(format!(
                "第 {} 层耗时 {:.1} 秒",
                layer.number,
                layer_started.elapsed().as_secs_f64()
            )));
            produced.push(StageRoot {
                path: destination,
                anchor,
            });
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
    let mut groups: BTreeMap<PathBuf, (String, Vec<PathBuf>)> = BTreeMap::new();
    for root in roots {
        groups
            .entry(root.anchor.source.clone())
            .or_insert_with(|| (root.anchor.name.clone(), Vec::new()))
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
        let multiple = roots.len() > 1;
        let mut child_names = HashSet::new();
        for root in roots {
            let destination = if multiple {
                let base = root
                    .file_name()
                    .context("结果目录缺少名称")?
                    .to_string_lossy();
                let mut suffix = 1usize;
                loop {
                    let name = if suffix == 1 {
                        base.to_string()
                    } else {
                        format!("{base} ({suffix})")
                    };
                    if child_names.insert(name.to_lowercase()) {
                        break target.join(name);
                    }
                    suffix += 1;
                }
            } else {
                target.clone()
            };
            mappings.push((root, destination));
        }
    }
    let publish_started = Instant::now();
    publish(&mappings, &output)?;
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
    Ok(folders.paths.clone())
}

fn safe_ancestors(path: &Path) -> Result<()> {
    for part in path.ancestors() {
        match fs::symlink_metadata(part) {
            Ok(metadata) => ensure!(
                metadata.is_dir() && metadata.file_attributes() & 0x400 == 0,
                "输出路径含文件或重解析点：{}",
                part.display()
            ),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e).with_context(|| format!("检查输出路径 {}", part.display())),
        }
    }
    Ok(())
}
fn publish(mappings: &[(PathBuf, PathBuf)], output: &Path) -> Result<()> {
    let _guard = PUBLISH_GATE.lock().map_err(|_| anyhow!("最终输出锁异常"))?;
    let mut directories = vec![output.to_path_buf()];
    let mut files = Vec::new();
    let mut seen = HashSet::new();
    for (root, target) in mappings {
        directories.push(target.clone());
        for source in tree(root)? {
            let path = target.join(source.strip_prefix(root)?);
            ensure!(
                seen.insert(path.to_string_lossy().to_lowercase()),
                "归档结果有重复输出路径：{}",
                path.display()
            );
            if source.is_dir() {
                directories.push(path);
            } else {
                files.push((source, path));
            }
        }
    }
    directories.sort_by_key(|p| p.components().count());
    directories.dedup();
    for directory in &directories {
        safe_ancestors(directory)?;
    }
    for (_, file) in &files {
        ensure!(
            !file.try_exists()?,
            "输出位置已有同名内容：{}",
            file.display()
        );
        safe_ancestors(file.parent().context("结果文件缺少父目录")?)?;
    }
    let mut created_files = Vec::new();
    let mut created_dirs = Vec::new();
    let result = (|| -> Result<()> {
        for directory in &directories {
            let mut missing = Vec::new();
            for ancestor in directory.ancestors() {
                if ancestor.exists() {
                    break;
                }
                missing.push(ancestor.to_owned());
            }
            for directory in missing.into_iter().rev() {
                match fs::create_dir(&directory) {
                    Ok(()) => created_dirs.push(directory),
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                        safe_ancestors(&directory)?
                    }
                    Err(e) => return Err(e).context("创建最终结果目录失败"),
                }
            }
        }
        for (source, target) in &files {
            let mut from =
                File::open(source).with_context(|| format!("读取最终文件 {}", source.display()))?;
            let mut to = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(target)
                .with_context(|| format!("创建最终文件 {}", target.display()))?;
            created_files.push(target.clone());
            io::copy(&mut from, &mut to).context("写入最终结果失败")?;
            to.sync_all().context("刷新最终结果失败")?;
        }
        Ok(())
    })();
    if let Err(error) = result {
        let mut rollback_errors = Vec::new();
        for file in created_files.iter().rev() {
            if let Err(e) = fs::remove_file(file) {
                rollback_errors.push(format!("{}：{e}", file.display()));
            }
        }
        for directory in created_dirs.iter().rev() {
            if let Err(e) = fs::remove_dir(directory) {
                rollback_errors.push(format!("{}：{e}", directory.display()));
            }
        }
        if rollback_errors.is_empty() {
            return Err(error);
        }
        return Err(error.context(format!("输出回滚有残留：{}", rollback_errors.join("；"))));
    }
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
        if index + 22 + u16_at(&tail, index + 20).unwrap_or(0) as usize != size {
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
        if prefix == 0 {
            return Ok(None);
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
        fs::copy(path, &copy)
            .with_context(|| format!("复制待修复归档 {}", path.display()))?;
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
    if let Some(prefix) = zip_prefix(source)? {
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
) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut reader = BufReader::new(reader);
        let mut capture = String::new();
        let mut line = Vec::new();
        loop {
            line.clear();
            match reader.by_ref().take(16384).read_until(b'\n', &mut line) {
                Ok(0) => break,
                Ok(_) => {
                    let text = String::from_utf8_lossy(&line).trim_end().to_owned();
                    if !text.trim().is_empty() {
                        emit(Event::Log(format!("[{label}] {text}")));
                    }
                    if capture.len() < 65536 {
                        capture.push_str(&text);
                        capture.push('\n');
                    }
                }
                Err(e) => {
                    emit(Event::Log(format!("[{label}] 读取失败：{e}")));
                    break;
                }
            }
        }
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
    );
    let stderr = pipe_reader(
        process.child.stderr.take().context("引擎错误句柄缺失")?,
        "引擎错误",
        emit.clone(),
    );
    let mut windows = PasswordWindows::default();
    let started = Instant::now();
    let mut gone = None;
    let mut worker_error = None;
    let result = (|| -> Result<i32> {
        loop {
            family.refresh()?;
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
    let mut args: Vec<OsString> = [operation, "-y", "-bd", "-sccUTF-8", "-bb1"]
        .into_iter()
        .map(OsString::from)
        .collect();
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
    let archive = prepared_archive(archive, work, emit)?;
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
        let args = if destination_first {
            vec![
                OsString::from("-ext2simplei"),
                destination.as_os_str().to_owned(),
                source.as_os_str().to_owned(),
            ]
        } else {
            vec![
                OsString::from("-ext2simplei"),
                source.as_os_str().to_owned(),
                destination.as_os_str().to_owned(),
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
                    let on_bytes: Arc<dyn Fn(u64) + Send + Sync> = {
                        let emit = emit.clone();
                        Arc::new(move |delta| emit(Event::Bytes { delta }))
                    };
                    let result =
                        crypto::decrypt_to_file_with_progress(archive, password, &payload, &log, Some(on_bytes))
                        .and_then(|_| {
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
                Engine::SevenZip => seven_extract(engines, archive, destination, password, work, emit),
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
    let last = failures.pop().unwrap_or_else(|| "没有可用的密码候选".into());
    bail!("{}", redact(&last, &secrets))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn zip_comment_truncation_is_repaired() {
        let stage = Scratch::new(
            Path::new(env!("CARGO_MANIFEST_DIR")),
            ".pipeline-unit-",
            None,
        )
        .unwrap();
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
    fn embedded_extractor_rejects_parent_paths() {
        let stage = Scratch::new(
            Path::new(env!("CARGO_MANIFEST_DIR")),
            ".pipeline-unit-",
            None,
        )
        .unwrap();
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("../escape", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"bad").unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        assert!(unpack_embedded(&bytes, &stage.path).is_err());
        assert!(!stage.path.parent().unwrap().join("escape").exists());
    }
}
