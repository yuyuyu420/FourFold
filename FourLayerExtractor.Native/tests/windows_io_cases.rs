#![cfg(windows)]

use fourlayer_native::{ffi, platform};
use std::{
    ffi::{CStr, CString},
    fs,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::Interface,
    Win32::{
        Foundation::E_NOINTERFACE,
        System::Com::{
            CoCreateInstance, CoGetApartmentType, CoInitializeEx, CoUninitialize, APTTYPE,
            APTTYPEQUALIFIER, APTTYPE_MTA, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
            COINIT_MULTITHREADED,
        },
        UI::Shell::{
            FileOpenDialog, FileSaveDialog, IFileDialog, IFileOpenDialog, IFileSaveDialog,
        },
    },
};
use windows_sys::Win32::{
    Foundation::{BOOL, HWND, LPARAM},
    System::{
        LibraryLoader::GetModuleHandleW,
        Threading::{GetCurrentProcessId, GetCurrentThreadId},
    },
    UI::WindowsAndMessaging::*,
};

fn artifacts() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join(".task-artifacts/fourfold-245-io")
}

fn fixture() -> PathBuf {
    let path = artifacts().join(format!("fixtures/四层 IO 😀-{}", std::process::id()));
    fs::create_dir_all(&path).unwrap();
    path
}

fn owned_dialogs() -> Vec<HWND> {
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == GetCurrentProcessId() {
            let mut class = [0u16; 64];
            let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
            if String::from_utf16_lossy(&class[..len as usize]) == "#32770" {
                (*(data as *mut Vec<HWND>)).push(hwnd);
            }
        }
        1
    }
    let mut result = Vec::new();
    unsafe {
        EnumWindows(Some(collect), &mut result as *mut _ as LPARAM);
    }
    result
}

unsafe fn take_json(raw: *mut std::ffi::c_char) -> Option<serde_json::Value> {
    if raw.is_null() {
        return None;
    }
    let text = CStr::from_ptr(raw).to_string_lossy().into_owned();
    ffi::fl_free(raw);
    Some(serde_json::from_str(&text).expect("FFI JSON"))
}

fn legacy_interfaces() {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        let wrong =
            CoCreateInstance::<_, IFileOpenDialog>(&FileSaveDialog, None, CLSCTX_INPROC_SERVER);
        let code = wrong.unwrap_err().code();
        println!(
            "old FileSaveDialog -> IFileOpenDialog HRESULT=0x{:08X}",
            code.0 as u32
        );
        assert_eq!(code, E_NOINTERFACE);
        {
            let open: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).unwrap();
            let _: IFileDialog = open.cast().unwrap();
            let save: IFileSaveDialog =
                CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).unwrap();
            let _: IFileDialog = save.cast().unwrap();
            println!("correct open/folder/save interfaces: created");
        }
        CoUninitialize();
    }
}

fn cancel_picker(kind: &str, apartment: &str) {
    let root = fixture();
    let class: Vec<u16> = "FLUTTER_RUNNER_WIN32_WINDOW"
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let owner = unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(DefWindowProcW);
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        assert_ne!(RegisterClassW(&wc), 0);
        let window = CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            100,
            100,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        assert!(!window.is_null());
        assert_eq!(FindWindowW(class.as_ptr(), std::ptr::null()), window);
        window
    };
    let owner_value = owner as usize;
    let caller_thread = unsafe { GetCurrentThreadId() };
    let stop = Arc::new(AtomicBool::new(false));
    let signal = stop.clone();
    let cancel = thread::spawn(move || {
        let mut seen = Vec::new();
        while !signal.load(Ordering::Acquire) {
            for hwnd in owned_dialogs() {
                let tid = unsafe { GetWindowThreadProcessId(hwnd, std::ptr::null_mut()) };
                let dialog_owner = unsafe { GetWindow(hwnd, GW_OWNER) } as usize;
                if !seen.contains(&(tid, dialog_owner)) {
                    seen.push((tid, dialog_owner));
                }
                unsafe {
                    PostMessageW(hwnd, WM_COMMAND, 2, 0);
                }
            }
            thread::sleep(Duration::from_millis(25));
        }
        seen
    });
    unsafe {
        if apartment != "plain" {
            let mode = if apartment == "mta" {
                COINIT_MULTITHREADED
            } else {
                COINIT_APARTMENTTHREADED
            };
            CoInitializeEx(None, mode).ok().unwrap();
        }
        let kind_c = CString::new(kind).unwrap();
        let initial = CString::new(root.to_str().unwrap()).unwrap();
        let suggested = CString::new("结果 😀.json").unwrap();
        let response = take_json(ffi::fl_pick(
            kind_c.as_ptr(),
            initial.as_ptr(),
            suggested.as_ptr(),
        ));
        stop.store(true, Ordering::Release);
        let seen = cancel.join().unwrap();
        println!("{kind}/{apartment}: {response:?}; dialog_threads_and_owners={seen:?}; caller={caller_thread}; owner={owner_value}");
        if apartment == "mta" {
            let mut ty = APTTYPE::default();
            let mut qualifier = APTTYPEQUALIFIER::default();
            CoGetApartmentType(&mut ty, &mut qualifier)
                .expect("caller MTA must remain initialized");
            assert_eq!(ty, APTTYPE_MTA);
            println!("caller MTA remains initialized");
        } else if apartment == "sta" {
            let mut ty = APTTYPE::default();
            let mut qualifier = APTTYPEQUALIFIER::default();
            CoGetApartmentType(&mut ty, &mut qualifier)
                .expect("caller STA must remain initialized");
        }
        // Shell helper threads may leave an implicit MTA. A fresh STA init must
        // still return S_OK; an explicit caller apartment must return S_FALSE.
        let mode = if apartment == "mta" {
            COINIT_MULTITHREADED
        } else {
            COINIT_APARTMENTTHREADED
        };
        let initialized = CoInitializeEx(None, mode);
        assert_eq!(
            initialized.0,
            if apartment == "plain" { 0 } else { 1 },
            "COM init ownership"
        );
        CoUninitialize();
        if apartment != "plain" {
            CoUninitialize();
        }
        assert_eq!(response, Some(serde_json::json!({"cancelled": true})));
        assert!(!seen.is_empty(), "real native dialog must have been shown");
        for (tid, dialog_owner) in seen {
            assert_eq!(
                dialog_owner, owner_value,
                "picker must retain its application owner"
            );
            assert_eq!(
                tid == caller_thread,
                apartment != "mta",
                "Show must execute in STA"
            );
        }
        DestroyWindow(owner);
        UnregisterClassW(class.as_ptr(), GetModuleHandleW(std::ptr::null()));
    }
    fs::remove_dir_all(root).unwrap();
}

fn local_paths() {
    let root = fixture();
    let path = CString::new(root.to_str().unwrap()).unwrap();
    let result = unsafe { take_json(ffi::fl_open_path(path.as_ptr())) };
    println!(
        "open existing Unicode directory {}: {result:?}",
        root.display()
    );
    assert!(
        result.is_none(),
        "existing folder should open through native shell"
    );
    let missing = root.join("缺失 😀");
    let path = CString::new(missing.to_str().unwrap()).unwrap();
    let result = unsafe { take_json(ffi::fl_open_path(path.as_ptr())) }.unwrap();
    let error = result["error"].as_str().unwrap();
    println!("missing directory: {error}");
    assert!(error.contains(missing.to_str().unwrap()));
    assert!(!error.contains("下载"));
    let file = root.join("普通文件.txt");
    fs::write(&file, "fixture").unwrap();
    let path = CString::new(file.to_str().unwrap()).unwrap();
    let result = unsafe { take_json(ffi::fl_open_path(path.as_ptr())) }.unwrap();
    assert!(result["error"]
        .as_str()
        .unwrap()
        .contains(file.to_str().unwrap()));
    assert!(unsafe { take_json(ffi::fl_open_path(std::ptr::null())) }.is_some());
    assert!(platform::open_url(root.to_str().unwrap()).is_err());
    assert!(platform::open_url("https://example.invalid/\0suffix").is_err());
    println!("missing/file/empty paths rejected; URL action still separate");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn io_child() {
    let Ok(case) = std::env::var("FOURLAYER_IO_CASE") else {
        return;
    };
    if case == "legacy_interfaces" {
        legacy_interfaces();
    } else if case == "local_paths" {
        local_paths();
    } else {
        let (kind, apartment) = case.split_once("_").unwrap();
        cancel_picker(kind, apartment);
    }
}

#[test]
fn windows_io_regressions() {
    let all = [
        "legacy_interfaces",
        "save_sta",
        "local_paths",
        "file_plain",
        "folder_plain",
        "save_plain",
        "file_sta",
        "folder_sta",
        "file_mta",
        "folder_mta",
        "save_mta",
    ];
    let selection = std::env::var("FOURLAYER_IO_CASES").ok();
    let phase = std::env::var("FOURLAYER_IO_PHASE").unwrap_or_else(|_| "green".into());
    fs::create_dir_all(artifacts()).unwrap();
    let mut failures = Vec::new();
    for case in all {
        if selection
            .as_ref()
            .is_some_and(|s| !s.split(",").any(|x| x == case))
        {
            continue;
        }
        let log = artifacts().join(format!("{phase}-{case}.log"));
        let output = fs::File::create(&log).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "io_child", "--nocapture", "--test-threads=1"])
            .env("FOURLAYER_IO_CASE", case)
            .stdout(Stdio::from(output.try_clone().unwrap()))
            .stderr(Stdio::from(output))
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(25);
        let success = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status.success();
            }
            if Instant::now() >= deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                eprintln!("{case}: child killed at 25-second deadline");
                break false;
            }
            thread::sleep(Duration::from_millis(25));
        };
        println!(
            "{case}: {}\n{}",
            if success { "PASS" } else { "FAIL" },
            fs::read_to_string(log).unwrap()
        );
        if !success {
            failures.push(case);
        }
    }
    assert!(failures.is_empty(), "failed cases: {failures:?}");
}
