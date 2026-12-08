#![windows_subsystem = "windows"]
fn main() {
    if let Err(error) = fourlayer_native::ui::run() {
        let text: Vec<u16> = format!("程序启动失败：{error:#}").encode_utf16().chain(Some(0)).collect();
        let title: Vec<u16> = "FourLayerExtractor".encode_utf16().chain(Some(0)).collect();
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), 0x10); }
        std::process::exit(1);
    }
}
