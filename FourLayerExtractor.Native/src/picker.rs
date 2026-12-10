//! Windows 原生文件对话框（IFileOpenDialog / IFileSaveDialog），避免 Flutter 插件依赖。
use anyhow::{anyhow, Context, Result};
use std::{os::windows::io::AsRawHandle, thread};
use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HANDLE, HWND, RPC_E_CHANGED_MODE, WAIT_FAILED, WAIT_OBJECT_0};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::{
    FileOpenDialog, FileSaveDialog, IFileDialog, IFileOpenDialog, IFileSaveDialog, IShellItem,
    IShellItemArray, FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT,
    FOS_PATHMUSTEXIST,
    FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, MsgWaitForMultipleObjectsEx, PeekMessageW, MSG, MWMO_INPUTAVAILABLE, PM_NOREMOVE,
    QS_SENDMESSAGE,
};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

struct ShellString(PWSTR);
impl Drop for ShellString {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0 .0.cast())) };
    }
}

unsafe fn display_name(item: &IShellItem) -> Result<String> {
    let raw = ShellString(
        item.GetDisplayName(SIGDN_FILESYSPATH)
            .context("读取所选路径失败")?,
    );
    raw.0.to_string().context("读取所选路径字符失败")
}

/// 打开对话框的属主窗口：有属主时对话框才会跑到前台并正常获得焦点。
unsafe fn owner() -> HWND {
    for class in ["FLUTTER_RUNNER_WIN32_WINDOW", "FourFold"] {
        let name = wide(class);
        let handle = FindWindowW(PCWSTR(name.as_ptr()), PCWSTR::null());
        if let Ok(handle) = handle {
            if !handle.is_invalid() {
                return handle;
            }
        }
    }
    HWND::default()
}

/// 返回首个所选路径，保留单路径调用接口。
pub fn pick(kind: &str, initial: &str, suggested: &str) -> Result<Option<String>> {
    Ok(pick_paths(kind, initial, suggested)?.and_then(|paths| paths.into_iter().next()))
}

/// kind: "file" | "files" | "folder" | "save"。
pub fn pick_paths(kind: &str, initial: &str, suggested: &str) -> Result<Option<Vec<String>>> {
    unsafe {
        let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if initialized == RPC_E_CHANGED_MODE {
            let (kind, initial, suggested) =
                (kind.to_owned(), initial.to_owned(), suggested.to_owned());
            let worker = thread::Builder::new()
                .name("fourfold-picker-sta".into())
                .spawn(move || pick_paths(&kind, &initial, &suggested))
                .context("启动文件对话框 STA 线程失败")?;
            let handles = [HANDLE(worker.as_raw_handle())];
            loop {
                let status = MsgWaitForMultipleObjectsEx(
                    Some(&handles),
                    u32::MAX,
                    QS_SENDMESSAGE,
                    MWMO_INPUTAVAILABLE,
                );
                if status == WAIT_OBJECT_0 {
                    break;
                }
                if status == WAIT_FAILED {
                    return Err(std::io::Error::last_os_error()).context("等待文件对话框线程失败");
                }
                // Show may send synchronous messages to an owner on this caller thread.
                // Dispatch sent messages without consuming the caller's posted messages.
                let mut message = MSG::default();
                let _ = PeekMessageW(&mut message, HWND::default(), 0, 0, PM_NOREMOVE);
            }
            return worker
                .join()
                .map_err(|_| anyhow!("文件对话框 STA 线程异常"))?;
        }
        initialized.ok().context("初始化文件对话框 COM 失败")?;
        let _apartment = Apartment;
        pick_inner(kind, initial, suggested)
    }
}

unsafe fn create_dialog(kind: &str, initial: &str, suggested: &str) -> Result<IFileDialog> {
    let folder = kind == "folder";
    let save = kind == "save";
    let dialog: IFileDialog = if save {
        let save: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)
            .context("创建保存对话框失败")?;
        save.cast().context("读取保存对话框接口失败")?
    } else {
        let open: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
            .context("创建打开对话框失败")?;
        open.cast().context("读取打开对话框接口失败")?
    };
    let mut options = dialog.GetOptions().context("读取对话框选项失败")?;
    options |= FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST;
    if kind == "files" {
        options |= FOS_ALLOWMULTISELECT;
    } else {
        options &= !FOS_ALLOWMULTISELECT;
    }
    if folder {
        options |= FOS_PICKFOLDERS;
    } else if save {
        options |= FOS_OVERWRITEPROMPT;
    } else {
        options |= FOS_FILEMUSTEXIST;
    }
    dialog.SetOptions(options).context("设置对话框选项失败")?;
    if !suggested.is_empty() {
        let name = wide(suggested);
        dialog
            .SetFileName(PCWSTR(name.as_ptr()))
            .context("设置建议文件名失败")?;
    }
    if !initial.is_empty() {
        let start = wide(&initial.replace('/', "\\"));
        let item = windows::Win32::UI::Shell::SHCreateItemFromParsingName::<_, _, IShellItem>(
            PCWSTR(start.as_ptr()),
            None,
        );
        if let Ok(item) = item {
            dialog.SetFolder(&item).context("设置对话框初始目录失败")?;
        }
    }
    Ok(dialog)
}

unsafe fn result_paths(items: &IShellItemArray) -> Result<Vec<String>> {
    let count = items.GetCount().context("读取所选文件数量失败")?;
    (0..count)
        .map(|index| {
            let item = items.GetItemAt(index).context("读取所选文件失败")?;
            display_name(&item)
        })
        .collect()
}

unsafe fn pick_inner(kind: &str, initial: &str, suggested: &str) -> Result<Option<Vec<String>>> {
    let dialog = create_dialog(kind, initial, suggested)?;
    if let Err(error) = dialog.Show(owner()) {
        if error.code().0 == 0x8007_04C7u32 as i32 {
            return Ok(None);
        }
        return Err(anyhow!("打开文件对话框失败：{error}"));
    }
    let paths = if kind == "files" {
        let open: IFileOpenDialog = dialog.cast().context("读取打开对话框接口失败")?;
        let items = open.GetResults().context("读取对话框结果失败")?;
        result_paths(&items)?
    } else {
        let item = dialog.GetResult().context("读取对话框结果失败")?;
        let path = display_name(&item)?;
        if path.is_empty() {
            return Ok(None);
        }
        vec![path]
    };
    Ok((!paths.is_empty()).then_some(paths))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialog_configuration_preserves_unicode_paths_and_mode_flags() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join(".task-artifacts/fourfold-multiselect/native/fixtures")
            .join(format!("初始目录 😀-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            let _apartment = Apartment;
            for kind in ["file", "files", "folder", "save"] {
                let dialog = create_dialog(kind, root.to_str().unwrap(), "建议 😀.json").unwrap();
                let options = dialog.GetOptions().unwrap();
                assert!(options.contains(FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST));
                assert_eq!(options.contains(FOS_PICKFOLDERS), kind == "folder");
                assert_eq!(options.contains(FOS_ALLOWMULTISELECT), kind == "files");
                if matches!(kind, "file" | "files") {
                    assert!(options.contains(FOS_FILEMUSTEXIST));
                }
                if kind == "save" {
                    assert!(options.contains(FOS_OVERWRITEPROMPT));
                }
                let item = dialog.GetFolder().unwrap();
                assert_eq!(std::path::Path::new(&display_name(&item).unwrap()), root);
                let suggested = ShellString(dialog.GetFileName().unwrap());
                assert_eq!(suggested.0.to_string().unwrap(), "建议 😀.json");
                println!("{kind}: Unicode folder and suggested name retained; options={options:?}");
            }
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn shell_result_array_preserves_selection_order_and_unicode_paths() {
        use windows::Win32::UI::Shell::{
            Common::ITEMIDLIST, SHCreateItemFromParsingName, SHCreateShellItemArrayFromIDLists,
            SHGetIDListFromObject,
        };

        struct ShellIdList(*mut ITEMIDLIST);
        impl Drop for ShellIdList {
            fn drop(&mut self) {
                unsafe { CoTaskMemFree(Some(self.0.cast())) };
            }
        }

        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join(".task-artifacts/fourfold-multiselect/native/fixtures")
            .join(format!("结果顺序 😀-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let expected: Vec<_> = ["z-last.fixture", "中文；😀.fixture", "a-first.fixture"]
            .iter()
            .map(|name| root.join(name).to_str().unwrap().replace('/', "\\"))
            .collect();
        for path in &expected {
            std::fs::write(path, []).unwrap();
        }
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            let _apartment = Apartment;
            let id_lists: Vec<_> = expected
                .iter()
                .map(|path| {
                    let name = wide(path);
                    let item: IShellItem =
                        SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None)
                            .unwrap_or_else(|error| panic!("parse {path:?}: {error}"));
                    ShellIdList(SHGetIDListFromObject(&item).unwrap())
                })
                .collect();
            let pointers: Vec<_> = id_lists.iter().map(|item| item.0.cast_const()).collect();
            let items = SHCreateShellItemArrayFromIDLists(&pointers).unwrap();
            assert_eq!(result_paths(&items).unwrap(), expected);
            println!(
                "Shell array retained {} paths in selection order: {expected:?}",
                expected.len()
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
