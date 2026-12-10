//! C ABI 供 Flutter（dart:ffi）调用：一次 DllImport，JSON 进出。
use crate::model::{Event, Layer, Request, Settings, Engine};
use crate::{pipeline, platform, vault};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::ffi::{c_char, CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;

const NORMAL_EVENTS: usize = 16_000;
const IMPORTANT_EVENTS: usize = 4_000;
const EARLY_EVENTS: usize = 128;

#[derive(Default)]
struct Job {
    normal: VecDeque<(u64, Value)>,
    early: Vec<(u64, Value)>,
    recent: VecDeque<(u64, Value)>,
    sequence: u64,
    bytes: u64,
    bytes_sequence: u64,
    progress: Option<(u64, Value)>,
    task_outputs: HashMap<u64, (u64, Value)>,
    work_progress: HashMap<u64, (u64, Value)>,
    latest_work_progress: HashMap<u64, Value>,
    omitted: u64,
    done: bool,
    report: Option<Value>,
}

impl Job {
    fn push(&mut self, value: Value) {
        self.sequence += 1;
        let sequence = self.sequence;
        match value["kind"].as_str() {
            Some("bytes") => {
                self.bytes = self.bytes.saturating_add(value["delta"].as_u64().unwrap_or(0));
                self.bytes_sequence = sequence;
                return;
            }
            Some("progress") => { self.progress = Some((sequence, value)); return; }
            Some("work_progress") => {
                if let Some(index) = value["index"].as_u64() {
                    let stale = self.latest_work_progress.get(&index).is_some_and(|previous| {
                        let operation = value["operation"].as_u64().unwrap_or(0);
                        let previous_operation = previous["operation"].as_u64().unwrap_or(0);
                        if operation != previous_operation { return operation < previous_operation; }
                        value["elapsed_ms"].as_u64().unwrap_or(0) < previous["elapsed_ms"].as_u64().unwrap_or(0)
                            || value["completed"].as_u64().unwrap_or(0) < previous["completed"].as_u64().unwrap_or(0)
                            || (previous["finished"].as_bool().unwrap_or(false) && !value["finished"].as_bool().unwrap_or(false))
                            || ["read_bytes", "written_bytes"].iter().any(|field| {
                                matches!((value[*field].as_u64(), previous[*field].as_u64()),
                                    (Some(current), Some(before)) if current < before)
                            })
                    });
                    if !stale {
                        self.latest_work_progress.insert(index, value.clone());
                        self.work_progress.insert(index, (sequence, value));
                    }
                }
                return;
            }
            Some("task_outputs") => {
                if let Some(index) = value["index"].as_u64() { self.task_outputs.insert(index, (sequence, value)); }
                return;
            }
            _ => {}
        }
        let text = value["text"].as_str().unwrap_or_default();
        let lower = text.to_ascii_lowercase();
        let engine_output = text.starts_with("[引擎输出]");
        let diagnostic = ["error", "fail", "fatal", "hresult", "失败", "错误", "异常"]
            .iter().any(|token| lower.contains(token));
        if !engine_output || diagnostic {
            if self.early.len() < EARLY_EVENTS {
                self.early.push((sequence, value));
            } else {
                if self.recent.len() == IMPORTANT_EVENTS - EARLY_EVENTS {
                    self.recent.pop_front(); self.omitted += 1;
                }
                self.recent.push_back((sequence, value));
            }
        } else {
            if self.normal.len() == NORMAL_EVENTS { self.normal.pop_front(); self.omitted += 1; }
            self.normal.push_back((sequence, value));
        }
    }

    fn poll(&mut self) -> Value {
        let mut pending: Vec<_> = self.normal.drain(..).chain(self.early.drain(..))
            .chain(self.recent.drain(..)).collect();
        if self.bytes != 0 {
            pending.push((self.bytes_sequence, json!({"kind":"bytes", "delta":std::mem::take(&mut self.bytes)})));
        }
        if let Some(progress) = self.progress.take() { pending.push(progress); }
        pending.extend(self.task_outputs.drain().map(|(_, event)| event));
        pending.extend(self.work_progress.drain().map(|(_, event)| event));
        pending.sort_unstable_by_key(|event| event.0);
        let mut events: Vec<Value> = pending.into_iter().map(|event| event.1).collect();
        let omitted = std::mem::take(&mut self.omitted);
        if omitted != 0 {
            events.push(json!({"kind":"log", "text":format!("原生事件缓冲已省略 {omitted} 条较早回调；保留早期诊断和近期状态，字节计数与最终报告完整。"), "omitted":omitted}));
        }
        json!({"events":events, "omittedEvents":omitted, "done":self.done, "report":self.report.take()})
    }
}

struct State {
    settings: Settings,
    path: PathBuf,
    base: PathBuf,
    jobs: HashMap<u64, Arc<Mutex<Job>>>,
    next_id: u64,
    init_error: Option<String>,
}

fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| {
        let base = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));
        let path = base.join("passwords.json");
        Mutex::new(State { settings: Settings::default(), path, base, jobs: HashMap::new(), next_id: 1, init_error: None })
    })
}

fn to_c(text: String) -> *mut c_char {
    CString::new(text.replace('\0', " ")).map(|c| c.into_raw()).unwrap_or(std::ptr::null_mut())
}

unsafe fn from_c(ptr: *const c_char) -> String {
    if ptr.is_null() { String::new() } else { CStr::from_ptr(ptr).to_string_lossy().into_owned() }
}

fn error(message: impl std::fmt::Display) -> *mut c_char {
    to_c(json!({ "error": message.to_string() }).to_string())
}

fn push(job: &Arc<Mutex<Job>>, value: Value) {
    if let Ok(mut job) = job.lock() {
        job.push(value);
    }
}

fn event_value(event: Event) -> Value {
    match event {
        Event::Log(text) => json!({ "kind": "log", "text": text }),
        Event::Status(text) => json!({ "kind": "status", "text": text }),
        Event::Progress { finished, total } => json!({ "kind": "progress", "finished": finished, "total": total }),
        Event::Task { index, state, detail } => json!({ "kind": "task", "index": index, "state": state, "detail": detail }),
        Event::TaskOutputs { index, input, outputs } => json!({ "kind": "task_outputs", "index": index, "input": input.to_string_lossy(), "outputs": outputs.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>() }),
        Event::WorkProgress(progress) => {
            let mut value = serde_json::to_value(progress).expect("WorkProgress serializes primitive fields");
            value["kind"] = json!("work_progress");
            value
        },
        Event::Bytes { delta } => json!({ "kind": "bytes", "delta": delta }),
    }
}

#[no_mangle]
pub extern "C" fn fl_version() -> *mut c_char {
    to_c(env!("CARGO_PKG_VERSION").to_string())
}

/// 返回 {"settings": {...}, "path": "...", "presets": [...]}，失败返回 {"error": "..."}。
#[no_mangle]
pub extern "C" fn fl_init(config_dir: *const c_char) -> *mut c_char {
    let dir = unsafe { from_c(config_dir) };
    let mut guard = match state().lock() { Ok(g) => g, Err(_) => return error("状态锁异常") };
    let base = if dir.is_empty() { guard.base.clone() } else { PathBuf::from(dir) };
    guard.base = base.clone();
    match vault::load(&base) {
        Ok((settings, path)) => {
            guard.settings = settings;
            guard.path = path;
            guard.init_error = None;
        }
        Err(e) => {
            let message = format!("读取设置失败：{e:#}");
            guard.settings = Settings::default();
            guard.init_error = Some(message.clone());
            return error(message);
        }
    }
    to_c(json!({
        "settings": guard.settings,
        "path": guard.path.to_string_lossy(),
        "presets": guard.settings.entries,
    }).to_string())
}

#[no_mangle]
pub extern "C" fn fl_settings_save(payload: *const c_char) -> *mut c_char {
    let text = unsafe { from_c(payload) };
    let mut settings: Settings = match vault::parse(text.as_bytes()) {
        Ok(s) => s,
        Err(e) => return error(format!("设置的 JSON 无法解析：{e}")),
    };
    settings.normalize();
    let mut guard = match state().lock() { Ok(g) => g, Err(_) => return error("状态锁异常") };
    if let Some(message) = &guard.init_error { return error(message); }
    match vault::save(&settings, &guard.path) {
        Ok(()) => {
            guard.settings = settings;
            std::ptr::null_mut()
        }
        Err(e) => error(format!("保存设置失败：{e:#}")),
    }
}

#[no_mangle]
pub extern "C" fn fl_open_path(path: *const c_char) -> *mut c_char {
    let target = unsafe { from_c(path) };
    if target.is_empty() { return error("路径为空"); }
    match platform::open_path(Path::new(&target)) {
        Ok(()) => std::ptr::null_mut(),
        Err(e) => error(format!("{e:#}")),
    }
}

fn picker_response(kind: &str, paths: Option<Vec<String>>) -> Value {
    match paths {
        Some(paths) if !paths.is_empty() => {
            if kind == "files" {
                json!({ "path": paths[0], "paths": paths })
            } else {
                json!({ "path": paths[0] })
            }
        }
        _ => json!({ "cancelled": true }),
    }
}

/// 原生文件对话框：kind = file | files | folder | save。
#[no_mangle]
pub extern "C" fn fl_pick(kind: *const c_char, initial: *const c_char, suggested: *const c_char) -> *mut c_char {
    let kind = unsafe { from_c(kind) };
    let initial = unsafe { from_c(initial) };
    let suggested = unsafe { from_c(suggested) };
    match crate::picker::pick_paths(&kind, &initial, &suggested) {
        Ok(paths) => to_c(picker_response(&kind, paths).to_string()),
        Err(e) => error(format!("{e:#}")),
    }
}

#[no_mangle]
pub extern "C" fn fl_ram_create(size_mb: u32) -> *mut c_char {
    match platform::create_ram_disk(size_mb, None) {
        Ok(drive) => to_c(json!({ "drive": drive }).to_string()),
        Err(e) => error(format!("{e:#}")),
    }
}

#[no_mangle]
pub extern "C" fn fl_ram_release(drive: *const c_char) -> *mut c_char {
    let drive = unsafe { from_c(drive) };
    match platform::release_ram_disk(&drive) {
        Ok(()) => std::ptr::null_mut(),
        Err(e) => error(format!("{e:#}")),
    }
}

#[derive(Deserialize)]
struct LayerSpec {
    #[serde(default)] enabled: bool,
    #[serde(default)] engine: u8,
    #[serde(default)] password: String,
}

#[derive(Deserialize)]
struct StartSpec {
    #[serde(default)] inputs: Vec<String>,
    #[serde(default)] output: String,
    #[serde(default)] temp: String,
    #[serde(default)] layers: Vec<LayerSpec>,
    #[serde(default)] parallelism: usize,
    #[serde(default)] delete_outer: bool,
    #[serde(default)] folder_per_archive: bool,
    #[serde(default)] vault: Vec<String>,
}

/// 启动批量任务，返回 job id；参数错误返回 0。
#[no_mangle]
pub extern "C" fn fl_start(payload: *const c_char) -> u64 {
    let text = unsafe { from_c(payload) };
    let spec: StartSpec = match serde_json::from_str(&text) {
        Ok(s) => s,
        Err(_) => return 0,
    };
    let mut layers: Vec<Layer> = Vec::new();
    for (index, layer) in spec.layers.iter().enumerate() {
        if !layer.enabled { continue; }
        layers.push(Layer {
            number: index + 1,
            engine: Engine::from_u8(layer.engine),
            password: layer.password.clone(),
        });
    }
    if layers.is_empty() { return 0; }
    let request = Request {
        inputs: spec.inputs.iter().map(PathBuf::from).collect(),
        output: PathBuf::from(&spec.output),
        temp_base: PathBuf::from(if spec.temp.trim().is_empty() { &spec.output } else { &spec.temp }),
        layers,
        parallelism: spec.parallelism.clamp(1, 4),
        delete_outer: spec.delete_outer,
        vault_passwords: spec.vault.clone(),
        folder_per_archive: spec.folder_per_archive,
    };
    let job = Arc::new(Mutex::new(Job::default()));
    let id = {
        let mut guard = match state().lock() { Ok(g) => g, Err(_) => return 0 };
        let id = guard.next_id;
        guard.next_id += 1;
        guard.jobs.insert(id, job.clone());
        id
    };
    let sink = job.clone();
    thread::spawn(move || {
        let emit_sink = sink.clone();
        let emit: crate::model::Emit = Arc::new(move |event: Event| {
            push(&emit_sink, event_value(event));
        });
        let result = pipeline::run_batch(request, emit);
        let mut job = match sink.lock() { Ok(j) => j, Err(_) => return };
        match result {
            Ok(report) => {
                job.report = Some(json!({
                    "succeeded": report.succeeded,
                    "failures": report.failures.iter().map(|(p, e)| json!({ "path": p.to_string_lossy(), "error": e })).collect::<Vec<_>>(),
                    "outputs": report.outputs.iter().map(|p| p.to_string_lossy().to_string()).collect::<Vec<_>>(),
                }));
            }
            Err(e) => {
                job.report = Some(json!({ "error": format!("{e:#}") }));
            }
        }
        job.done = true;
    });
    id
}

#[no_mangle]
pub extern "C" fn fl_poll(job: u64) -> *mut c_char {
    let sink = {
        let guard = match state().lock() { Ok(g) => g, Err(_) => return error("状态锁异常") };
        guard.jobs.get(&job).cloned()
    };
    let sink = match sink { Some(s) => s, None => return error("任务不存在") };
    let mut job = match sink.lock() { Ok(j) => j, Err(_) => return error("任务锁异常") };
    to_c(job.poll().to_string())
}

#[no_mangle]
pub unsafe extern "C" fn fl_free(text: *mut c_char) {
    if !text.is_null() { drop(CString::from_raw(text)); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_files_response_preserves_all_paths_in_order_and_first_path() {
        let paths = vec![
            r"D:\输入\z-last.fixture".to_owned(),
            r"D:\输入\中文；😀.fixture".to_owned(),
            r"D:\输入\a-first.fixture".to_owned(),
        ];
        let response = picker_response("files", Some(paths.clone()));
        let encoded = to_c(response.to_string());
        let decoded: Value = unsafe {
            let text = from_c(encoded);
            drop(CString::from_raw(encoded));
            serde_json::from_str(&text).unwrap()
        };
        assert_eq!(decoded, json!({ "paths": paths, "path": paths[0] }));
    }

    #[test]
    fn picker_single_path_responses_preserve_legacy_shape() {
        let path = r"D:\输入\中文；😀.fixture".to_owned();
        for kind in ["file", "folder", "save", ""] {
            assert_eq!(
                picker_response(kind, Some(vec![path.clone()])),
                json!({ "path": path }),
                "{kind}",
            );
        }
    }

    #[test]
    fn picker_cancelled_and_empty_results_preserve_legacy_shape() {
        for kind in ["file", "files", "folder", "save", ""] {
            assert_eq!(picker_response(kind, None), json!({ "cancelled": true }), "{kind}");
            assert_eq!(picker_response(kind, Some(Vec::new())), json!({ "cancelled": true }), "{kind}");
        }
    }

    #[test]
    fn task_outputs_preserve_paths_and_survive_progress_flood() {
        let mut job = Job::default();
        let input = PathBuf::from(r"D:/输入；原始😀.enc");
        let outputs = vec![PathBuf::from(r"D:/目标/第三层；😀"), PathBuf::from(r"D:/目标/另一分支")];
        for _ in 0..128 { job.push(event_value(Event::Log("early diagnostic".into()))); }
        job.push(event_value(Event::TaskOutputs { index: 0, input: PathBuf::from("first.enc"), outputs: vec![PathBuf::from("first-output")] }));
        job.push(event_value(Event::TaskOutputs { index: 2, input: input.clone(), outputs: outputs.clone() }));
        for _ in 0..25_000 { job.push(event_value(Event::Log("recent diagnostic error".into()))); }
        let poll = job.poll();
        let event = poll["events"].as_array().unwrap().iter().find(|event| event["kind"] == "task_outputs" && event["index"] == 2).unwrap();
        assert_eq!(event["index"], 2);
        assert_eq!(event["input"], input.to_string_lossy().as_ref());
        assert_eq!(event["outputs"], json!(outputs.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>()));
        let results: Vec<_> = poll["events"].as_array().unwrap().iter().filter(|event| event["kind"] == "task_outputs").collect();
        assert_eq!(results.len(), 2);
        assert!(results.iter().any(|event| event["index"] == 0 && event["outputs"] == json!(["first-output"])));
        assert!(job.poll()["events"].as_array().unwrap().is_empty());
    }

    #[test]
    fn work_progress_coalescing_ignores_delayed_older_operation_or_elapsed() {
        let mut job = Job::default();
        for (operation, elapsed, completed) in [(10, 100, 40), (10, 200, 60), (10, 150, 50), (9, 900, 99)] {
            job.push(json!({"kind":"work_progress","index":0,"operation":operation,
                "elapsed_ms":elapsed,"completed":completed}));
        }
        let poll = job.poll();
        let events = poll["events"].as_array().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["operation"], 10);
        assert_eq!(events[0]["elapsed_ms"], 200);
        assert_eq!(events[0]["completed"], 60);
    }

    #[test]
    fn work_progress_same_millisecond_rejects_each_regressing_io_counter() {
        let mut job = Job::default();
        let snapshot = |read, written| json!({"kind":"work_progress","index":0,"operation":10,
            "elapsed_ms":200,"completed":60,"read_bytes":read,"written_bytes":written,"finished":false});
        job.push(snapshot(4096, 8192));
        job.push(snapshot(2048, 8192));
        job.push(snapshot(4096, 4096));
        let poll = job.poll();
        let events = poll["events"].as_array().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["read_bytes"], 4096);
        assert_eq!(events[0]["written_bytes"], 8192);
        job.push(snapshot(2048, 8192));
        assert!(job.poll()["events"].as_array().unwrap().is_empty());
        job.push(snapshot(8192, 16384));
        assert_eq!(job.poll()["events"][0]["written_bytes"], 16384);
    }

    #[test]
    fn work_progress_high_watermark_survives_poll_and_finished_is_terminal() {
        let mut job = Job::default();
        let snapshot = |operation, elapsed, completed, finished| json!({"kind":"work_progress","index":0,
            "operation":operation,"elapsed_ms":elapsed,"completed":completed,"finished":finished});
        job.push(snapshot(10, 200, 60, false));
        assert_eq!(job.poll()["events"][0]["completed"], 60);
        for old in [snapshot(9, 900, 100, true), snapshot(10, 150, 60, false), snapshot(10, 250, 50, false)] {
            job.push(old);
            assert!(job.poll()["events"].as_array().unwrap().is_empty());
        }
        job.push(snapshot(10, 300, 100, true));
        assert_eq!(job.poll()["events"][0]["finished"], true);
        for old in [snapshot(10, 300, 100, false), snapshot(10, 400, 100, false)] {
            job.push(old);
            assert!(job.poll()["events"].as_array().unwrap().is_empty());
        }
        job.push(snapshot(11, 0, 0, false));
        let next = job.poll();
        assert_eq!(next["events"][0]["operation"], 11);
        assert_eq!(next["events"][0]["completed"], 0);
        assert_eq!(next["events"][0]["finished"], false);
    }

    #[test]
    fn work_progress_same_millisecond_preserves_null_availability_and_finish_order() {
        let mut job = Job::default();
        let snapshot = |read: Option<u64>, written: Option<u64>, finished| json!({"kind":"work_progress",
            "index":0,"operation":10,"elapsed_ms":200,"completed":60,
            "read_bytes":read,"written_bytes":written,"finished":finished});
        job.push(snapshot(Some(4096), Some(8192), false));
        job.push(snapshot(None, None, false));
        let unavailable = job.poll();
        assert!(unavailable["events"][0]["read_bytes"].is_null());
        assert!(unavailable["events"][0]["written_bytes"].is_null());
        job.push(snapshot(Some(4096), Some(8192), false));
        job.push(snapshot(Some(8192), Some(16384), true));
        job.push(snapshot(None, None, false));
        let finished = job.poll();
        assert_eq!(finished["events"][0]["read_bytes"], 8192);
        assert_eq!(finished["events"][0]["written_bytes"], 16384);
        assert_eq!(finished["events"][0]["finished"], true);
        job.push(snapshot(None, None, false));
        assert!(job.poll()["events"].as_array().unwrap().is_empty());
    }

    #[test]
    fn work_progress_survives_flood_and_keeps_latest_per_task_with_null_unknowns() {
        use crate::model::WorkProgress;
        let mut job = Job::default();
        for step in 0..25_000 {
            for index in [0, 3] {
                job.push(event_value(Event::WorkProgress(WorkProgress {
                    index, layer: Some(5), operation: index as u64 + 40,
                    phase: "extract", unit: "percent", completed: (step / 250).min(100),
                    total: if index == 0 { Some(100) } else { None },
                    read_bytes: Some(step * 4096), written_bytes: None,
                    elapsed_ms: step * 120, finished: false,
                })));
            }
            job.push(event_value(Event::Log("important diagnostic".into())));
        }
        assert_eq!(job.work_progress.len(), 2);
        let poll = job.poll();
        let pending: Vec<_> = poll["events"].as_array().unwrap().iter()
            .filter(|value| value["kind"] == "work_progress").collect();
        assert_eq!(pending.len(), 2);
        let first = pending.iter().find(|value| value["index"] == 0).unwrap();
        let second = pending.iter().find(|value| value["index"] == 3).unwrap();
        assert_eq!(first["elapsed_ms"], 24_999 * 120);
        assert_eq!(first["completed"], (24_999u64 / 250).min(100));
        assert_eq!(first["total"], 100);
        assert!(second["total"].is_null() && second["written_bytes"].is_null());
        assert_eq!(second["layer"], 5);
        assert!(job.poll()["events"].as_array().unwrap().is_empty());
    }

    #[test]
    fn saturated_queue_retains_root_cause_final_status_task_and_exact_bytes() {
        let mut job = Job::default();
        job.push(event_value(Event::Log("early root HRESULT 0x80004002".into())));
        for index in 0..25_000 {
            job.push(event_value(Event::Log(format!("[引擎输出] - ordinary {index}"))));
            job.push(event_value(Event::Bytes { delta: 37 }));
            job.push(event_value(Event::Progress { finished: index, total: 25_000 }));
        }
        job.push(event_value(Event::Log("unique error HRESULT 0x80004005".into())));
        job.push(event_value(Event::Status("解压结束：失败 1".into())));
        job.push(event_value(Event::Task { index: 0, state: "失败".into(), detail: "unique failure detail".into() }));
        job.done = true;
        job.report = Some(json!({"succeeded":0,"failures":[{"error":"final failure"}]}));
        let poll = job.poll();
        let events = poll["events"].as_array().unwrap();
        assert!(events.len() <= NORMAL_EVENTS + IMPORTANT_EVENTS + 3);
        assert!(events.iter().any(|event| event["text"] == "early root HRESULT 0x80004002"));
        assert!(events.iter().any(|event| event["text"] == "unique error HRESULT 0x80004005"));
        assert!(events.iter().any(|event| event["kind"] == "status" && event["text"] == "解压结束：失败 1"));
        assert!(events.iter().any(|event| event["kind"] == "task" && event["detail"] == "unique failure detail"));
        assert_eq!(events.iter().filter_map(|event| event["delta"].as_u64()).sum::<u64>(), 25_000 * 37);
        assert_eq!(events.iter().find(|event| event["kind"] == "progress").unwrap()["finished"], 24_999);
        assert_eq!(poll["omittedEvents"], 9_000);
        assert_eq!(poll["report"]["failures"][0]["error"], "final failure");
        assert_eq!(poll["done"], true);
        assert!(job.poll()["events"].as_array().unwrap().is_empty());
    }

    #[test]
    fn diagnostic_flood_preserves_early_and_recent_evidence_with_a_marker() {
        let mut job = Job::default();
        for index in 0..25_000 {
            job.push(event_value(Event::Log(format!("diagnostic error {index}"))));
        }
        let poll = job.poll();
        let events = poll["events"].as_array().unwrap();
        assert_eq!(events.len(), IMPORTANT_EVENTS + 1);
        assert_eq!(events.first().unwrap()["text"], "diagnostic error 0");
        assert_eq!(events[IMPORTANT_EVENTS - 1]["text"], "diagnostic error 24999");
        assert_eq!(poll["omittedEvents"], 21_000);
        assert_eq!(events.last().unwrap()["omitted"], 21_000);
    }
}

