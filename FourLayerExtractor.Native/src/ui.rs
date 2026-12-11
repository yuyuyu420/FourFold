use crate::{
    model::{BatchReport, Emit, Engine, Event, Layer, PasswordEntry, Request, Settings},
    pipeline, platform, vault,
};
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Local};
use std::{
    cell::Cell,
    ffi::OsString,
    fmt::Write as _,
    fs,
    io::Write as _,
    mem::{size_of, zeroed},
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    rc::Rc,
    sync::{
        mpsc::{self, Receiver, Sender},
        Arc,
    },
    thread::{self, JoinHandle},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    Storage::FileSystem::GetLogicalDrives,
    System::{
        Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED},
        LibraryLoader::GetModuleHandleW,
        Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD},
        SystemInformation::OSVERSIONINFOW,
    },
    UI::{
        Controls::{Dialogs::*, *},
        HiDpi::*,
        Input::KeyboardAndMouse::{EnableWindow, GetFocus, IsWindowEnabled, SetFocus, VK_RETURN},
        Shell::*,
        WindowsAndMessaging::*,
    },
};

const INPUT: usize = 100;
const OUTPUT: usize = 101;
const TEMP: usize = 102;
const CHOOSE_INPUT: usize = 110;
const CHOOSE_OUTPUT: usize = 111;
const CHOOSE_TEMP: usize = 112;
const VAULT: usize = 120;
const RAM: usize = 121;
const USE_RAM: usize = 122;
const DELETE: usize = 123;
const PARALLEL: usize = 124;
const START: usize = 125;
// 必须避开 EXPORT(126) 等命令 ID，否则点击复选框会触发导出日志。
const FOLDER: usize = 140;
/// 左栏卡片内宽（卡片 24..604，两侧各留 20）：选项文字必须落在内部，超出会画到卡片外。
const CARD_INNER_WIDTH: i32 = 540;
const FOLDER_BOX: [i32; 4] = [44, 282, CARD_INNER_WIDTH, 24];
/// 左栏“文件与目录”卡片底部的三行：卡片到 408 结束，最后一行必须留出下边距。
const TEMP_LABEL_Y: i32 = 304;
const TEMP_ROW_Y: i32 = 324;
const RAM_ROW_Y: i32 = 360;
/// 表单控件统一高度（编辑框与按钮同高，形成一条基线）。
const CONTROL_H: i32 = 32;
const EXPORT: usize = 126;
const TOGGLE_THEME: usize = 127;
const THEME_SYSTEM: usize = 128;
const THEME_LIGHT: usize = 129;
const THEME_DARK: usize = 130;
const ENABLE: usize = 200;
const ENGINE: usize = 220;
const PASSWORD: usize = 240;
const STARTUP: u32 = WM_APP + 1;
const APPLY_PRESET: u32 = WM_APP + 2;
const REFRESH_THEME: u32 = WM_APP + 3;
thread_local! {
    static MAIN_HANDLING: Cell<bool> = const { Cell::new(false) };
    static DIALOG_HANDLING: Cell<bool> = const { Cell::new(false) };
    static MAIN_THEME_PENDING: Cell<bool> = const { Cell::new(false) };
    static DIALOG_THEME_PENDING: Cell<bool> = const { Cell::new(false) };
}
const CLASS: &str = "FourLayerExtractor.Native.Main";
const DIALOG_CLASS: &str = "FourLayerExtractor.Native.Dialog";

const CLIENT_WIDTH: i32 = 1120;
const CLIENT_HEIGHT: i32 = 800;
const THEME_PROP: &str = "FourLayerExtractor.Theme";
const SURFACE_PROP: &str = "FourLayerExtractor.Surface";
const MUTED_PROP: &str = "FourLayerExtractor.Muted";
const MAIN_SURFACE: usize = 1;
const VAULT_SURFACE: usize = 2;
const RAM_SURFACE: usize = 3;
const MAIN_CARDS: [[i32; 4]; 5] = [
    [24, 108, 580, 300],
    [24, 424, 580, 352],
    [624, 108, 472, 200],
    [624, 328, 472, 220],
    [624, 568, 472, 208],
];
const VAULT_CARDS: [[i32; 4]; 2] = [[24, 100, 212, 356], [252, 100, 404, 356]];
const RAM_CARDS: [[i32; 4]; 1] = [[24, 100, 512, 288]];

fn cards(surface: usize) -> &'static [[i32; 4]] {
    match surface {
        VAULT_SURFACE => &VAULT_CARDS,
        RAM_SURFACE => &RAM_CARDS,
        _ => &MAIN_CARDS,
    }
}
fn fit_scale(
    work_width: i32,
    work_height: i32,
    dpi: f64,
    frame_width: i32,
    frame_height: i32,
) -> f64 {
    dpi.min((work_width - frame_width - 32).max(1) as f64 / CLIENT_WIDTH as f64)
        .min((work_height - frame_height - 32).max(1) as f64 / CLIENT_HEIGHT as f64)
}
fn theme_button_bounds([x, y, width, height]: [i32; 4]) -> [i32; 4] {
    let side = width.max(height).max(36);
    [x + width - side, y + (height - side) / 2, side, side]
}
fn theme_button_circle(bounds: RECT, inset: i32) -> RECT {
    let width = bounds.right.saturating_sub(bounds.left).max(0);
    let height = bounds.bottom.saturating_sub(bounds.top).max(0);
    let side = width
        .min(height)
        .saturating_sub(inset.max(0).saturating_mul(2))
        .max(1);
    let left = bounds.left + (width - side) / 2;
    let top = bounds.top + (height - side) / 2;
    RECT {
        left,
        top,
        right: left + side,
        bottom: top + side,
    }
}
fn theme_button_center(bounds: RECT) -> (i32, i32) {
    (
        bounds.left + (bounds.right - bounds.left) / 2,
        bounds.top + (bounds.bottom - bounds.top) / 2,
    )
}
const fn rgb(red: u32, green: u32, blue: u32) -> COLORREF {
    red | (green << 8) | (blue << 16)
}
#[derive(Clone, Copy)]
struct Palette {
    background: COLORREF,
    card: COLORREF,
    field: COLORREF,
    text: COLORREF,
    muted: COLORREF,
    border: COLORREF,
    shadow: COLORREF,
    primary: COLORREF,
    pressed: COLORREF,
    on_primary: COLORREF,
    disabled: COLORREF,
    disabled_text: COLORREF,
    secondary_pressed: COLORREF,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ThemeMode {
    System,
    Light,
    Dark,
}
impl ThemeMode {
    fn command_id(self) -> usize {
        match self {
            Self::System => THEME_SYSTEM,
            Self::Light => THEME_LIGHT,
            Self::Dark => THEME_DARK,
        }
    }
    fn from_command(id: usize) -> Option<Self> {
        match id {
            THEME_SYSTEM => Some(Self::System),
            THEME_LIGHT => Some(Self::Light),
            THEME_DARK => Some(Self::Dark),
            _ => None,
        }
    }
    fn description(self, effective: Self, high_contrast: bool) -> String {
        let name = match self {
            Self::System => "跟随 Windows",
            Self::Light => "浅色",
            Self::Dark => "深色",
        };
        let detail = if high_contrast {
            "（高对比度）"
        } else if self == Self::System {
            if effective == Self::Dark {
                "（深色）"
            } else {
                "（浅色）"
            }
        } else {
            ""
        };
        format!("外观：{name}{detail}，点击选择主题")
    }
}
fn windows_mode_from_value(value: Option<u32>) -> ThemeMode {
    if value == Some(0) {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    }
}
fn windows_theme_mode() -> ThemeMode {
    unsafe {
        let mut value = 1u32;
        let mut bytes = size_of::<u32>() as u32;
        let result = RegGetValueW(
            HKEY_CURRENT_USER,
            wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize").as_ptr(),
            wide("AppsUseLightTheme").as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            &mut value as *mut _ as _,
            &mut bytes,
        );
        windows_mode_from_value(
            (result == ERROR_SUCCESS && bytes == size_of::<u32>() as u32).then_some(value),
        )
    }
}
struct ThemeFonts {
    normal: HFONT,
    title: HFONT,
    section: HFONT,
    small: HFONT,
}
struct Theme {
    scale: f64,
    mode: ThemeMode,
    effective_mode: ThemeMode,
    label: Vec<u16>,
    fonts: Rc<ThemeFonts>,
    high_contrast: bool,
    colors: Palette,
    font: HFONT,
    title_font: HFONT,
    section_font: HFONT,
    small_font: HFONT,
    background: HBRUSH,
    card: HBRUSH,
    field: HBRUSH,
    disabled: HBRUSH,
}
impl Theme {
    fn new(scale: f64) -> Self {
        Self::with_mode(scale, ThemeMode::System, None)
    }
    fn with_mode(scale: f64, mode: ThemeMode, fonts: Option<Rc<ThemeFonts>>) -> Self {
        let effective_mode = if mode == ThemeMode::System {
            windows_theme_mode()
        } else {
            mode
        };
        #[repr(C)]
        struct HighContrast {
            size: u32,
            flags: u32,
            scheme: *mut u16,
        }
        unsafe {
            let mut contrast = HighContrast {
                size: size_of::<HighContrast>() as u32,
                flags: 0,
                scheme: null_mut(),
            };
            SystemParametersInfoW(
                SPI_GETHIGHCONTRAST,
                contrast.size,
                &mut contrast as *mut _ as _,
                0,
            );
            let high_contrast = contrast.flags & 1 != 0;
            let colors = if high_contrast {
                Palette {
                    background: GetSysColor(COLOR_BTNFACE),
                    card: GetSysColor(COLOR_WINDOW),
                    field: GetSysColor(COLOR_WINDOW),
                    text: GetSysColor(COLOR_WINDOWTEXT),
                    muted: GetSysColor(COLOR_WINDOWTEXT),
                    border: GetSysColor(COLOR_WINDOWTEXT),
                    shadow: GetSysColor(COLOR_BTNFACE),
                    primary: GetSysColor(COLOR_HIGHLIGHT),
                    pressed: GetSysColor(COLOR_HIGHLIGHT),
                    on_primary: GetSysColor(COLOR_HIGHLIGHTTEXT),
                    disabled: GetSysColor(COLOR_BTNFACE),
                    disabled_text: GetSysColor(COLOR_GRAYTEXT),
                    secondary_pressed: GetSysColor(COLOR_BTNFACE),
                }
            } else if effective_mode == ThemeMode::Dark {
                Palette {
                    background: rgb(18, 24, 34),
                    card: rgb(28, 36, 49),
                    field: rgb(22, 29, 40),
                    text: rgb(232, 238, 247),
                    muted: rgb(169, 184, 204),
                    border: rgb(72, 88, 111),
                    shadow: rgb(12, 17, 25),
                    primary: rgb(37, 99, 235),
                    pressed: rgb(29, 78, 216),
                    on_primary: rgb(255, 255, 255),
                    disabled: rgb(34, 44, 59),
                    disabled_text: rgb(151, 166, 188),
                    secondary_pressed: rgb(45, 60, 82),
                }
            } else {
                Palette {
                    background: rgb(242, 245, 249),
                    card: rgb(255, 255, 255),
                    field: rgb(255, 255, 255),
                    text: rgb(28, 39, 57),
                    muted: rgb(91, 105, 125),
                    border: rgb(215, 223, 234),
                    shadow: rgb(229, 234, 241),
                    primary: rgb(37, 99, 235),
                    pressed: rgb(29, 78, 216),
                    on_primary: rgb(255, 255, 255),
                    disabled: rgb(240, 243, 247),
                    disabled_text: rgb(121, 133, 151),
                    secondary_pressed: rgb(230, 237, 247),
                }
            };
            let font = |height: i32, weight: u32| {
                CreateFontW(
                    -(height as f64 * scale).round() as i32,
                    0,
                    0,
                    0,
                    weight as i32,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    0,
                    0,
                    CLEARTYPE_QUALITY as u32,
                    0,
                    wide("Microsoft YaHei UI").as_ptr(),
                )
            };
            let fonts = fonts.unwrap_or_else(|| {
                Rc::new(ThemeFonts {
                    normal: font(14, FW_NORMAL),
                    title: font(26, FW_SEMIBOLD),
                    section: font(16, FW_SEMIBOLD),
                    small: font(12, FW_NORMAL),
                })
            });
            Self {
                scale,
                mode,
                effective_mode,
                label: wide(&mode.description(effective_mode, high_contrast)),
                high_contrast,
                font: fonts.normal,
                title_font: fonts.title,
                section_font: fonts.section,
                small_font: fonts.small,
                fonts,
                background: CreateSolidBrush(colors.background),
                card: CreateSolidBrush(colors.card),
                field: CreateSolidBrush(colors.field),
                disabled: CreateSolidBrush(colors.disabled),
                colors,
            }
        }
    }
    fn px(&self, value: i32) -> i32 {
        (value as f64 * self.scale).round() as i32
    }
    fn caption(&self) -> String {
        String::from_utf16_lossy(&self.label[..self.label.len() - 1])
    }
    fn is_dark(&self) -> bool {
        self.effective_mode == ThemeMode::Dark && !self.high_contrast
    }
    unsafe fn attach(self: &Rc<Self>, hwnd: HWND, surface: usize) {
        SetPropW(hwnd, wide(THEME_PROP).as_ptr(), Rc::as_ptr(self) as HANDLE);
        SetPropW(hwnd, wide(SURFACE_PROP).as_ptr(), surface as HANDLE);
        self.request_appearance(|attribute, value| {
            DwmSetWindowAttribute(
                hwnd,
                attribute as u32,
                &value as *const _ as _,
                size_of::<u32>() as u32,
            )
        });
    }
    fn request_appearance(&self, mut request: impl FnMut(i32, u32) -> i32) {
        let _ = request(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND as u32);
        let _ = request(DWMWA_USE_IMMERSIVE_DARK_MODE, self.is_dark() as u32);
        let (caption, text) = if self.high_contrast {
            (DWMWA_COLOR_DEFAULT, DWMWA_COLOR_DEFAULT)
        } else {
            (self.colors.background, self.colors.text)
        };
        // Explicit colors also cover hosts that lack the immersive-title attribute.
        let caption_result = request(DWMWA_CAPTION_COLOR, caption);
        let text_result = request(DWMWA_TEXT_COLOR, text);
        if caption_result < 0 || text_result < 0 {
            // A partial color override must not pair native text with the wrong background.
            let _ = request(DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT);
            let _ = request(DWMWA_TEXT_COLOR, DWMWA_COLOR_DEFAULT);
        }
    }
    unsafe fn apply_controls(&self, hwnd: HWND) {
        EnumChildWindows(hwnd, Some(configure_themed_child), hwnd as LPARAM);
        RedrawWindow(
            hwnd,
            null(),
            null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_FRAME,
        );
    }
    unsafe fn rounded(&self, dc: HDC, rect: &RECT, fill: COLORREF, border: COLORREF, radius: i32) {
        SelectObject(dc, GetStockObject(DC_BRUSH));
        SelectObject(dc, GetStockObject(DC_PEN));
        SetDCBrushColor(dc, fill);
        SetDCPenColor(dc, border);
        RoundRect(
            dc,
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
            radius,
            radius,
        );
    }
    unsafe fn paint(&self, hwnd: HWND, dc: HDC, surface: usize) {
        let saved = SaveDC(dc);
        let mut client: RECT = zeroed();
        GetClientRect(hwnd, &mut client);
        FillRect(dc, &client, self.background);
        for &[x, y, width, height] in cards(surface) {
            let mut rect = RECT {
                left: self.px(x),
                top: self.px(y),
                right: self.px(x + width),
                bottom: self.px(y + height),
            };
            if !self.high_contrast {
                rect.top += self.px(2);
                rect.bottom += self.px(2);
                self.rounded(
                    dc,
                    &rect,
                    self.colors.shadow,
                    self.colors.shadow,
                    self.px(12),
                );
                rect.top -= self.px(2);
                rect.bottom -= self.px(2);
            }
            self.rounded(
                dc,
                &rect,
                self.colors.card,
                self.colors.border,
                if self.high_contrast { 0 } else { self.px(12) },
            );
        }
        RestoreDC(dc, saved);
    }
    unsafe fn control_color(&self, hwnd: HWND, child: HWND, dc: HDC, surface: usize) -> LRESULT {
        let mut class = [0u16; 32];
        let length = GetClassNameW(child, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
        let class = String::from_utf16_lossy(&class[..length]);
        let field = matches!(
            class.as_str(),
            "Edit" | "EDIT" | "ComboBox" | "COMBOBOX" | "ListBox" | "LISTBOX" | "ComboLBox"
        );
        let enabled = windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(child) != 0;
        let mut rect: RECT = zeroed();
        GetWindowRect(child, &mut rect);
        let mut point = POINT {
            x: rect.left,
            y: rect.top,
        };
        ScreenToClient(hwnd, &mut point);
        let on_card = cards(surface).iter().any(|&[x, y, width, height]| {
            point.x >= self.px(x)
                && point.x < self.px(x + width)
                && point.y >= self.px(y)
                && point.y < self.px(y + height)
        });
        let (color, brush) = if field {
            if enabled {
                (self.colors.field, self.field)
            } else {
                (self.colors.disabled, self.disabled)
            }
        } else if on_card {
            (self.colors.card, self.card)
        } else {
            (self.colors.background, self.background)
        };
        SetBkColor(dc, color);
        SetBkMode(dc, OPAQUE as i32);
        SetTextColor(
            dc,
            if !enabled {
                self.colors.disabled_text
            } else if !GetPropW(child, wide(MUTED_PROP).as_ptr()).is_null() {
                self.colors.muted
            } else {
                self.colors.text
            },
        );
        brush as LRESULT
    }
    unsafe fn draw_button(&self, item: &DRAWITEMSTRUCT, surface: usize) -> LRESULT {
        if item.CtlType != ODT_BUTTON {
            return 0;
        }
        if surface == MAIN_SURFACE && item.CtlID as usize == TOGGLE_THEME {
            return self.draw_theme_button(item);
        }
        let saved = SaveDC(item.hDC);
        let primary = (surface == MAIN_SURFACE && item.CtlID as usize == START)
            || (surface == VAULT_SURFACE && item.CtlID == 306)
            || (surface == RAM_SURFACE && item.CtlID == 403);
        let disabled = item.itemState & ODS_DISABLED != 0;
        let pressed = item.itemState & ODS_SELECTED != 0;
        let focused = item.itemState & ODS_FOCUS != 0;
        let (fill, foreground, border) = if disabled {
            (
                self.colors.disabled,
                self.colors.disabled_text,
                self.colors.border,
            )
        } else if primary {
            (
                if pressed {
                    self.colors.pressed
                } else {
                    self.colors.primary
                },
                self.colors.on_primary,
                self.colors.primary,
            )
        } else {
            (
                if pressed {
                    self.colors.secondary_pressed
                } else {
                    self.colors.card
                },
                self.colors.text,
                if focused {
                    self.colors.primary
                } else {
                    self.colors.border
                },
            )
        };
        let mut bounds: RECT = zeroed();
        GetWindowRect(item.hwndItem, &mut bounds);
        let mut point = POINT {
            x: bounds.left,
            y: bounds.top,
        };
        ScreenToClient(GetParent(item.hwndItem), &mut point);
        let on_card = cards(surface).iter().any(|&[x, y, width, height]| {
            point.x >= self.px(x)
                && point.x < self.px(x + width)
                && point.y >= self.px(y)
                && point.y < self.px(y + height)
        });
        FillRect(
            item.hDC,
            &item.rcItem,
            if on_card { self.card } else { self.background },
        );
        self.rounded(
            item.hDC,
            &item.rcItem,
            fill,
            border,
            if self.high_contrast { 0 } else { self.px(8) },
        );
        SelectObject(item.hDC, self.font);
        SetBkMode(item.hDC, TRANSPARENT as i32);
        SetTextColor(item.hDC, foreground);
        let mut caption = wide(&text(item.hwndItem));
        let mut rect = item.rcItem;
        if pressed {
            OffsetRect(&mut rect, self.px(1), self.px(1));
        }
        DrawTextW(
            item.hDC,
            caption.as_mut_ptr(),
            (caption.len() - 1) as i32,
            &mut rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        if focused && item.itemState & ODS_NOFOCUSRECT == 0 {
            let mut focus = item.rcItem;
            InflateRect(&mut focus, -self.px(4).max(2), -self.px(4).max(2));
            DrawFocusRect(item.hDC, &focus);
        }
        RestoreDC(item.hDC, saved);
        1
    }
}
fn class_name(hwnd: HWND) -> String {
    unsafe {
        let mut class = [0u16; 64];
        let length = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
        String::from_utf16_lossy(&class[..length])
    }
}
unsafe extern "system" fn configure_themed_child(hwnd: HWND, owner: LPARAM) -> BOOL {
    let owner = owner as HWND;
    let Some(theme) = theme_snapshot(owner) else {
        return 1;
    };
    let class = class_name(hwnd);
    let native_colors = !theme.is_dark();
    let empty = wide("");
    let explorer = wide("Explorer");
    let theme_name = if native_colors {
        null()
    } else {
        empty.as_ptr()
    };
    match class.as_str() {
        "Button" | "BUTTON" => {
            if GetDlgCtrlID(hwnd) == TOGGLE_THEME as i32 {
                SetWindowSubclass(hwnd, Some(themed_control_proc), 1, owner as usize);
            }
            if GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & BS_TYPEMASK as u32
                == BS_AUTOCHECKBOX as u32
            {
                SetWindowSubclass(hwnd, Some(themed_control_proc), 1, owner as usize);
                SetWindowTheme(hwnd, theme_name, theme_name);
            }
        }
        "ComboBox" | "COMBOBOX" => {
            SetWindowSubclass(hwnd, Some(themed_control_proc), 1, owner as usize);
            SetWindowTheme(hwnd, theme_name, theme_name);
            let mut info: COMBOBOXINFO = zeroed();
            info.cbSize = size_of::<COMBOBOXINFO>() as u32;
            if GetComboBoxInfo(hwnd, &mut info) != 0 {
                SetWindowTheme(info.hwndItem, theme_name, theme_name);
                SetWindowTheme(info.hwndList, theme_name, theme_name);
            }
        }
        "Edit" | "EDIT" | "ListBox" | "LISTBOX" | "ComboLBox" => {
            SetWindowTheme(hwnd, theme_name, theme_name);
        }
        "SysListView32" => {
            SetWindowTheme(
                hwnd,
                if native_colors && !theme.high_contrast {
                    explorer.as_ptr()
                } else {
                    theme_name
                },
                theme_name,
            );
            SendMessageW(hwnd, LVM_SETBKCOLOR, 0, theme.colors.field as isize);
            SendMessageW(hwnd, LVM_SETTEXTBKCOLOR, 0, theme.colors.field as isize);
            SendMessageW(hwnd, LVM_SETTEXTCOLOR, 0, theme.colors.text as isize);
            let header = SendMessageW(hwnd, LVM_GETHEADER, 0, 0) as HWND;
            SetWindowSubclass(header, Some(themed_control_proc), 1, owner as usize);
            SetWindowTheme(header, theme_name, theme_name);
        }
        "msctls_progress32" => {
            SetWindowTheme(hwnd, empty.as_ptr(), empty.as_ptr());
            SendMessageW(hwnd, PBM_SETBARCOLOR, 0, theme.colors.primary as isize);
            SendMessageW(hwnd, PBM_SETBKCOLOR, 0, theme.colors.disabled as isize);
        }
        _ => (),
    }
    1
}
unsafe extern "system" fn themed_control_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    owner: usize,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        RemoveWindowSubclass(hwnd, Some(themed_control_proc), id);
        return DefSubclassProc(hwnd, msg, wparam, lparam);
    }
    let Some(theme) = theme_snapshot(owner as HWND) else {
        return DefSubclassProc(hwnd, msg, wparam, lparam);
    };
    let appearance_button =
        GetDlgCtrlID(hwnd) == TOGGLE_THEME as i32 && GetParent(hwnd) == owner as HWND;
    if appearance_button && wparam == VK_RETURN as usize {
        if msg == WM_GETDLGCODE {
            return DefSubclassProc(hwnd, msg, wparam, lparam) | DLGC_WANTMESSAGE as isize;
        }
        if msg == WM_KEYDOWN {
            if lparam & (1 << 30) == 0 {
                SendMessageW(owner as HWND, WM_COMMAND, TOGGLE_THEME, hwnd as isize);
            }
            return 0;
        }
        if msg == WM_KEYUP {
            return 0;
        }
    }
    if theme.is_dark() && !appearance_button {
        if matches!(
            msg,
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX
        ) {
            let surface = GetPropW(owner as HWND, wide(SURFACE_PROP).as_ptr()) as usize;
            return theme.control_color(owner as HWND, lparam as HWND, wparam as HDC, surface);
        }
        if matches!(msg, WM_PAINT | WM_PRINTCLIENT | WM_ERASEBKGND) {
            let mut paint: PAINTSTRUCT = zeroed();
            let dc = if msg == WM_PAINT {
                BeginPaint(hwnd, &mut paint)
            } else {
                wparam as HDC
            };
            if !dc.is_null() {
                let saved = SaveDC(dc);
                match class_name(hwnd).as_str() {
                    "Button" | "BUTTON" => theme.paint_checkbox(hwnd, dc),
                    "ComboBox" | "COMBOBOX" => theme.paint_combo(hwnd, dc),
                    "SysHeader32" => theme.paint_header(hwnd, dc),
                    _ => (),
                }
                RestoreDC(dc, saved);
            }
            if msg == WM_PAINT {
                EndPaint(hwnd, &paint);
            }
            return if msg == WM_ERASEBKGND { 1 } else { 0 };
        }
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}
impl Theme {
    unsafe fn draw_theme_button(&self, item: &DRAWITEMSTRUCT) -> LRESULT {
        let dc = item.hDC;
        let saved = SaveDC(dc);
        let disabled = item.itemState & ODS_DISABLED != 0;
        let pressed = item.itemState & ODS_SELECTED != 0;
        let hovered = item.itemState & ODS_HOTLIGHT != 0;
        let focused = item.itemState & ODS_FOCUS != 0 && item.itemState & ODS_NOFOCUSRECT == 0;
        let fill = if disabled {
            self.colors.disabled
        } else if pressed || hovered {
            self.colors.secondary_pressed
        } else {
            self.colors.card
        };
        let foreground = if disabled {
            self.colors.disabled_text
        } else {
            self.colors.text
        };
        FillRect(dc, &item.rcItem, self.background);
        let mut circle = theme_button_circle(item.rcItem, 1);
        let emphasized = focused || hovered;
        let pen = CreatePen(
            PS_SOLID,
            if focused { self.px(2).max(1) } else { 1 },
            if emphasized {
                self.colors.primary
            } else {
                self.colors.border
            },
        );
        SelectObject(dc, pen);
        SelectObject(dc, GetStockObject(DC_BRUSH));
        SetDCBrushColor(dc, fill);
        Ellipse(dc, circle.left, circle.top, circle.right, circle.bottom);
        SelectObject(dc, GetStockObject(DC_PEN));
        SetDCPenColor(dc, foreground);
        SetDCBrushColor(dc, foreground);
        let (x, y) = theme_button_center(circle);
        let px = |v: i32| self.px(v);
        match self.mode {
            ThemeMode::System => {
                SelectObject(dc, GetStockObject(HOLLOW_BRUSH));
                Rectangle(dc, x - px(8), y - px(6), x + px(8), y + px(3));
                MoveToEx(dc, x, y + px(3), null_mut());
                LineTo(dc, x, y + px(6));
                MoveToEx(dc, x - px(5), y + px(6), null_mut());
                LineTo(dc, x + px(5), y + px(6));
            }
            ThemeMode::Light => {
                Ellipse(dc, x - px(4), y - px(4), x + px(4), y + px(4));
                for (ax, ay, bx, by) in [
                    (-9, 0, -6, 0),
                    (6, 0, 9, 0),
                    (0, -9, 0, -6),
                    (0, 6, 0, 9),
                    (-7, -7, -5, -5),
                    (5, 5, 7, 7),
                    (-7, 7, -5, 5),
                    (5, -5, 7, -7),
                ] {
                    MoveToEx(dc, x + px(ax), y + px(ay), null_mut());
                    LineTo(dc, x + px(bx), y + px(by));
                }
            }
            ThemeMode::Dark => {
                Ellipse(dc, x - px(8), y - px(8), x + px(8), y + px(8));
                SetDCBrushColor(dc, fill);
                SetDCPenColor(dc, fill);
                Ellipse(dc, x - px(3), y - px(10), x + px(10), y + px(3));
            }
        }
        if focused {
            SelectObject(dc, GetStockObject(HOLLOW_BRUSH));
            SetDCPenColor(dc, foreground);
            InflateRect(&mut circle, -self.px(3), -self.px(3));
            Ellipse(dc, circle.left, circle.top, circle.right, circle.bottom);
        }
        RestoreDC(dc, saved);
        DeleteObject(pen);
        1
    }
    unsafe fn paint_checkbox(&self, hwnd: HWND, dc: HDC) {
        let owner = GetAncestor(hwnd, GA_ROOT);
        let surface = GetPropW(owner, wide(SURFACE_PROP).as_ptr()) as usize;
        let brush = self.control_color(owner, hwnd, dc, surface) as HBRUSH;
        let mut rect: RECT = zeroed();
        GetClientRect(hwnd, &mut rect);
        FillRect(dc, &rect, brush);
        let enabled = IsWindowEnabled(hwnd) != 0;
        let state = SendMessageW(hwnd, BM_GETSTATE, 0, 0) as u32;
        let marked = checked(hwnd);
        let side = self.px(15).max(11).min(rect.bottom - rect.top - 2);
        let bounds = RECT {
            left: 1,
            top: (rect.bottom - side) / 2,
            right: side + 1,
            bottom: (rect.bottom + side) / 2,
        };
        let fill = if !enabled {
            self.colors.disabled
        } else if marked {
            self.colors.primary
        } else if state & BST_PUSHED != 0 {
            self.colors.secondary_pressed
        } else {
            self.colors.field
        };
        self.rounded(
            dc,
            &bounds,
            fill,
            if enabled && marked {
                self.colors.primary
            } else {
                self.colors.border
            },
            self.px(3),
        );
        if marked {
            let pen = CreatePen(
                PS_SOLID,
                self.px(2).max(1),
                if enabled {
                    self.colors.on_primary
                } else {
                    self.colors.disabled_text
                },
            );
            let old = SelectObject(dc, pen);
            let points = [
                POINT {
                    x: bounds.left + side / 5,
                    y: bounds.top + side / 2,
                },
                POINT {
                    x: bounds.left + side * 2 / 5,
                    y: bounds.top + side * 3 / 4,
                },
                POINT {
                    x: bounds.left + side * 4 / 5,
                    y: bounds.top + side / 4,
                },
            ];
            Polyline(dc, points.as_ptr(), points.len() as i32);
            SelectObject(dc, old);
            DeleteObject(pen);
        }
        rect.left = bounds.right + self.px(7);
        SelectObject(dc, self.font);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(
            dc,
            if enabled {
                self.colors.text
            } else {
                self.colors.disabled_text
            },
        );
        let ui_state = SendMessageW(hwnd, WM_QUERYUISTATE, 0, 0) as u32;
        let mut caption = wide(&text(hwnd));
        DrawTextW(
            dc,
            caption.as_mut_ptr(),
            (caption.len() - 1) as i32,
            &mut rect,
            DT_SINGLELINE
                | DT_VCENTER
                | if ui_state & UISF_HIDEACCEL != 0 {
                    DT_HIDEPREFIX
                } else {
                    0
                },
        );
        if GetFocus() == hwnd && ui_state & UISF_HIDEFOCUS == 0 {
            InflateRect(&mut rect, -1, -2);
            DrawFocusRect(dc, &rect);
        }
    }
    unsafe fn paint_combo(&self, hwnd: HWND, dc: HDC) {
        let mut info: COMBOBOXINFO = zeroed();
        info.cbSize = size_of::<COMBOBOXINFO>() as u32;
        if GetComboBoxInfo(hwnd, &mut info) == 0 {
            return;
        }
        let enabled = IsWindowEnabled(hwnd) != 0;
        let editable = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & 3 == CBS_DROPDOWN as u32;
        let focus = GetFocus();
        let focused = focus == hwnd || (!focus.is_null() && GetParent(focus) == hwnd);
        let mut rect: RECT = zeroed();
        GetClientRect(hwnd, &mut rect);
        if editable {
            ExcludeClipRect(
                dc,
                info.rcItem.left,
                info.rcItem.top,
                info.rcItem.right,
                info.rcItem.bottom,
            );
        }
        let fill = if enabled {
            self.colors.field
        } else {
            self.colors.disabled
        };
        self.rounded(
            dc,
            &rect,
            fill,
            if focused {
                self.colors.primary
            } else {
                self.colors.border
            },
            0,
        );
        let mut button = info.rcButton;
        InflateRect(&mut button, -1, -1);
        SelectObject(dc, GetStockObject(DC_BRUSH));
        SetDCBrushColor(
            dc,
            if SendMessageW(hwnd, CB_GETDROPPEDSTATE, 0, 0) != 0 {
                self.colors.secondary_pressed
            } else {
                fill
            },
        );
        FillRect(dc, &button, GetStockObject(DC_BRUSH));
        let foreground = if enabled {
            self.colors.text
        } else {
            self.colors.disabled_text
        };
        SelectObject(dc, GetStockObject(DC_PEN));
        SetDCBrushColor(dc, foreground);
        SetDCPenColor(dc, foreground);
        let x = (button.left + button.right) / 2;
        let y = (button.top + button.bottom) / 2;
        let half = self.px(4).max(2);
        let arrow = [
            POINT {
                x: x - half,
                y: y - half / 2,
            },
            POINT {
                x: x + half,
                y: y - half / 2,
            },
            POINT {
                x,
                y: y + half / 2 + 1,
            },
        ];
        Polygon(dc, arrow.as_ptr(), arrow.len() as i32);
        if !editable {
            let mut item = info.rcItem;
            if focused && enabled {
                FillRect(dc, &item, GetSysColorBrush(COLOR_HIGHLIGHT));
                SetTextColor(dc, GetSysColor(COLOR_HIGHLIGHTTEXT));
            } else {
                SetTextColor(dc, foreground);
            }
            item.left += self.px(5);
            item.right -= self.px(3);
            SelectObject(dc, self.font);
            SetBkMode(dc, TRANSPARENT as i32);
            let mut caption = wide(&text(hwnd));
            DrawTextW(
                dc,
                caption.as_mut_ptr(),
                (caption.len() - 1) as i32,
                &mut item,
                DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
            if focused && SendMessageW(hwnd, WM_QUERYUISTATE, 0, 0) as u32 & UISF_HIDEFOCUS == 0 {
                DrawFocusRect(dc, &info.rcItem);
            }
        }
    }
    unsafe fn paint_header(&self, hwnd: HWND, dc: HDC) {
        let mut client: RECT = zeroed();
        GetClientRect(hwnd, &mut client);
        FillRect(dc, &client, self.disabled);
        SelectObject(dc, self.font);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(
            dc,
            if IsWindowEnabled(hwnd) != 0 {
                self.colors.text
            } else {
                self.colors.disabled_text
            },
        );
        let count = SendMessageW(hwnd, HDM_GETITEMCOUNT, 0, 0).max(0) as usize;
        for index in 0..count {
            let mut bounds: RECT = zeroed();
            let mut caption = [0u16; 256];
            let mut item: HDITEMW = zeroed();
            item.mask = HDI_TEXT | HDI_FORMAT;
            item.pszText = caption.as_mut_ptr();
            item.cchTextMax = caption.len() as i32;
            if SendMessageW(hwnd, HDM_GETITEMRECT, index, &mut bounds as *mut _ as isize) == 0
                || SendMessageW(hwnd, HDM_GETITEMW, index, &mut item as *mut _ as isize) == 0
            {
                continue;
            }
            SelectObject(dc, GetStockObject(DC_PEN));
            SetDCPenColor(dc, self.colors.border);
            MoveToEx(dc, bounds.right - 1, bounds.top + self.px(3), null_mut());
            LineTo(dc, bounds.right - 1, bounds.bottom - self.px(3));
            InflateRect(&mut bounds, -self.px(6), 0);
            let align = match item.fmt & HDF_JUSTIFYMASK {
                HDF_RIGHT => DT_RIGHT,
                HDF_CENTER => DT_CENTER,
                _ => DT_LEFT,
            };
            DrawTextW(
                dc,
                caption.as_mut_ptr(),
                -1,
                &mut bounds,
                DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX | align,
            );
        }
    }
}

impl Drop for ThemeFonts {
    fn drop(&mut self) {
        unsafe {
            for font in [self.normal, self.title, self.section, self.small] {
                if !font.is_null() {
                    DeleteObject(font);
                }
            }
        }
    }
}
impl Drop for Theme {
    fn drop(&mut self) {
        unsafe {
            for object in [self.background, self.card, self.field, self.disabled] {
                if !object.is_null() {
                    DeleteObject(object);
                }
            }
        }
    }
}
// Each message holds its own snapshot, including across synchronous native callbacks.
unsafe fn theme_snapshot(hwnd: HWND) -> Option<Rc<Theme>> {
    let theme = GetPropW(hwnd, wide(THEME_PROP).as_ptr()) as *const Theme;
    if theme.is_null() {
        return None;
    }
    Rc::increment_strong_count(theme);
    Some(Rc::from_raw(theme))
}
unsafe fn surface_message(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    if msg == WM_NCDESTROY {
        RemovePropW(hwnd, wide(THEME_PROP).as_ptr());
        RemovePropW(hwnd, wide(SURFACE_PROP).as_ptr());
        return None;
    }
    let theme = theme_snapshot(hwnd)?;
    let surface = GetPropW(hwnd, wide(SURFACE_PROP).as_ptr()) as usize;
    match msg {
        WM_PAINT => {
            let mut paint: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hwnd, &mut paint);
            theme.paint(hwnd, dc, surface);
            EndPaint(hwnd, &paint);
            Some(0)
        }
        WM_ERASEBKGND | WM_PRINTCLIENT => {
            theme.paint(hwnd, wparam as HDC, surface);
            Some(1)
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORBTN | WM_CTLCOLORLISTBOX => {
            Some(theme.control_color(hwnd, lparam as HWND, wparam as HDC, surface))
        }
        WM_DRAWITEM if lparam != 0 => {
            Some(theme.draw_button(&*(lparam as *const DRAWITEMSTRUCT), surface))
        }
        _ => None,
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}
fn text(hwnd: HWND) -> String {
    unsafe {
        let mut buffer = vec![0; GetWindowTextLengthW(hwnd).max(0) as usize + 1];
        let length = GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32).max(0) as usize;
        String::from_utf16_lossy(&buffer[..length])
    }
}
fn set_text(hwnd: HWND, value: &str) {
    unsafe {
        SetWindowTextW(hwnd, wide(value).as_ptr());
    }
}
fn checked(hwnd: HWND) -> bool {
    unsafe { SendMessageW(hwnd, BM_GETCHECK, 0, 0) == BST_CHECKED as isize }
}
fn check(hwnd: HWND, value: bool) {
    unsafe {
        SendMessageW(
            hwnd,
            BM_SETCHECK,
            if value { BST_CHECKED } else { BST_UNCHECKED } as usize,
            0,
        );
    }
}
fn selection(hwnd: HWND) -> usize {
    unsafe { SendMessageW(hwnd, CB_GETCURSEL, 0, 0).max(0) as usize }
}
fn select(hwnd: HWND, index: usize) {
    unsafe {
        SendMessageW(hwnd, CB_SETCURSEL, index, 0);
    }
}
fn combo_add(hwnd: HWND, value: &str) {
    unsafe {
        SendMessageW(hwnd, CB_ADDSTRING, 0, wide(value).as_ptr() as isize);
    }
}
fn message(hwnd: HWND, title: &str, body: &str, flags: u32) -> i32 {
    unsafe { MessageBoxW(hwnd, wide(body).as_ptr(), wide(title).as_ptr(), flags) }
}
fn error_details(error: &anyhow::Error) -> String {
    let mut output = format!("{error:?}");
    for (index, cause) in error.chain().enumerate() {
        let _ = write!(output, "\r\n  [{index}] {cause}");
        if let Some(code) = cause
            .downcast_ref::<std::io::Error>()
            .and_then(std::io::Error::raw_os_error)
        {
            let _ = write!(output, " (Win32={code}, 0x{code:08X})");
        }
    }
    output
}
fn redact(value: &str, secrets: &[String]) -> String {
    let mut secrets: Vec<&str> = secrets
        .iter()
        .map(String::as_str)
        .filter(|s| !s.is_empty())
        .collect();
    secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
    secrets.dedup();
    let mut result = String::with_capacity(value.len());
    let mut offset = 0;
    while offset < value.len() {
        let remaining = &value[offset..];
        if let Some(secret) = secrets
            .iter()
            .find(|secret| remaining.starts_with(**secret))
        {
            result.push_str("[密码已省略]");
            offset += secret.len();
        } else {
            let character = remaining.chars().next().unwrap();
            result.push(character);
            offset += character.len_utf8();
        }
    }
    result
}
fn write_report(path: &Path, report: &str) -> Result<()> {
    let mut file =
        fs::File::create(path).with_context(|| format!("创建诊断日志 {}", path.display()))?;
    file.write_all(&[0xef, 0xbb, 0xbf])
        .context("写入 UTF-8 BOM")?;
    file.write_all(report.as_bytes()).context("写入诊断日志")?;
    file.flush().context("刷新诊断日志")
}

#[derive(Clone)]
struct TaskRow {
    input: PathBuf,
    state: String,
    detail: String,
}
enum WorkerMessage {
    Event(Event),
    OwnedDrive(String),
    BatchDone(Result<BatchReport>),
    Released(Result<()>),
}
struct App {
    hwnd: HWND,
    font: HFONT,
    title_font: HFONT,
    theme: Rc<Theme>,
    theme_tooltip: HWND,
    scale: f64,
    settings: Settings,
    base: PathBuf,
    vault_path: PathBuf,
    vault_error: Option<String>,
    input: HWND,
    output: HWND,
    temp: HWND,
    use_ram: HWND,
    folder: HWND,
    ram_state: HWND,
    delete: HWND,
    parallel: HWND,
    enabled: [HWND; 8],
    engines: [HWND; 8],
    passwords: [HWND; 8],
    preset_order: Vec<usize>,
    start: HWND,
    status: HWND,
    progress: HWND,
    tasks: HWND,
    log_control: HWND,
    mutable: Vec<HWND>,
    inputs: Vec<PathBuf>,
    rows: Vec<TaskRow>,
    logs: Vec<String>,
    session: DateTime<Local>,
    sender: Sender<WorkerMessage>,
    receiver: Receiver<WorkerMessage>,
    worker: Option<JoinHandle<()>>,
    completion: Option<WorkerMessage>,
    busy: bool,
    closing: bool,
    owned_drive: Option<String>,
    secrets: Vec<String>,
}

impl Drop for App {
    fn drop(&mut self) {
        unsafe {
            if !self.theme_tooltip.is_null() && IsWindow(self.theme_tooltip) != 0 {
                DestroyWindow(self.theme_tooltip);
            }
            if !self.hwnd.is_null() && IsWindow(self.hwnd) != 0 {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                DestroyWindow(self.hwnd);
            }
        }
    }
}

impl App {
    fn new(base: PathBuf, scale: f64) -> Self {
        let (settings, vault_path, vault_error) = match vault::load(&base) {
            Ok((settings, path)) => (settings, path, None),
            Err(error) => {
                let portable = base.join("passwords.json");
                let fallback = std::env::var_os("LOCALAPPDATA")
                    .map(PathBuf::from)
                    .unwrap_or_else(std::env::temp_dir)
                    .join("FourLayerExtractor/passwords.json");
                (
                    Settings::default(),
                    if portable.exists() {
                        portable
                    } else {
                        fallback
                    },
                    Some(error_details(&error)),
                )
            }
        };
        let (sender, receiver) = mpsc::channel();
        let theme = Rc::new(Theme::new(scale));
        Self {
            hwnd: null_mut(),
            font: theme.font,
            title_font: theme.title_font,
            theme,
            theme_tooltip: null_mut(),
            scale,
            settings,
            base,
            vault_path,
            vault_error,
            input: null_mut(),
            output: null_mut(),
            temp: null_mut(),
            use_ram: null_mut(),
            folder: null_mut(),
            ram_state: null_mut(),
            delete: null_mut(),
            parallel: null_mut(),
            enabled: [null_mut(); 8],
            engines: [null_mut(); 8],
            passwords: [null_mut(); 8],
            preset_order: vec![],
            start: null_mut(),
            status: null_mut(),
            progress: null_mut(),
            tasks: null_mut(),
            log_control: null_mut(),
            mutable: vec![],
            inputs: vec![],
            rows: vec![],
            logs: vec![],
            session: Local::now(),
            sender,
            receiver,
            worker: None,
            completion: None,
            busy: false,
            closing: false,
            owned_drive: None,
            secrets: vec![],
        }
    }
    fn px(&self, value: i32) -> i32 {
        (value as f64 * self.scale).round() as i32
    }
    fn control(
        &self,
        class: &str,
        caption: &str,
        style: u32,
        id: usize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> HWND {
        let bounds = [self.px(x), self.px(y), self.px(width), self.px(height)];
        let [x, y, width, height] = if id == TOGGLE_THEME {
            theme_button_bounds(bounds)
        } else {
            bounds
        };
        unsafe {
            let hwnd = CreateWindowExW(
                0,
                wide(class).as_ptr(),
                wide(caption).as_ptr(),
                WS_CHILD
                    | WS_VISIBLE
                    | style
                    | if class == "EDIT" || class == "SysListView32" {
                        WS_BORDER
                    } else {
                        0
                    },
                x,
                y,
                width,
                height,
                self.hwnd,
                id as HMENU,
                GetModuleHandleW(null()),
                null(),
            );
            SendMessageW(hwnd, WM_SETFONT, self.font as usize, 1);
            if class == "EDIT" {
                SendMessageW(
                    hwnd,
                    EM_SETMARGINS,
                    (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
                    (self.px(7) | (self.px(7) << 16)) as isize,
                );
            }
            hwnd
        }
    }
    fn label(&self, caption: &str, x: i32, y: i32, width: i32, height: i32) -> HWND {
        self.control("STATIC", caption, 0, 0, x, y, width, height)
    }
    fn heading(&self, caption: &str, x: i32, y: i32, width: i32, height: i32) -> HWND {
        let hwnd = self.label(caption, x, y, width, height);
        unsafe {
            SendMessageW(hwnd, WM_SETFONT, self.theme.section_font as usize, 1);
        }
        hwnd
    }
    fn muted(&self, caption: &str, x: i32, y: i32, width: i32, height: i32) -> HWND {
        let hwnd = self.label(caption, x, y, width, height);
        unsafe {
            SendMessageW(hwnd, WM_SETFONT, self.theme.small_font as usize, 1);
            SetPropW(hwnd, wide(MUTED_PROP).as_ptr(), 1 as HANDLE);
        }
        hwnd
    }
    fn button(
        &mut self,
        caption: &str,
        id: usize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> HWND {
        let hwnd = self.control(
            "BUTTON",
            caption,
            WS_TABSTOP | BS_OWNERDRAW as u32,
            id,
            x,
            y,
            width,
            height,
        );
        if id != EXPORT && id != TOGGLE_THEME {
            self.mutable.push(hwnd);
        }
        hwnd
    }
    fn initialize(&mut self) -> Result<()> {
        if self.font.is_null() || self.title_font.is_null() || self.theme.card.is_null() {
            return Err(std::io::Error::last_os_error()).context("创建界面绘制资源");
        }
        unsafe {
            self.theme.attach(self.hwnd, MAIN_SURFACE);
        }
        let title = self.label("四层一键解压", 24, 23, 740, 36);
        unsafe {
            SendMessageW(title, WM_SETFONT, self.title_font as usize, 1);
        }
        self.muted(
            "PEA / Paranoia → ZIP（支持 MP4 扩展名）→ ZIP → 7z",
            26,
            67,
            800,
            22,
        );
        let appearance = self.button(&self.theme.caption(), TOGGLE_THEME, 916, 30, 40, 40);
        self.initialize_theme_tooltip(appearance);
        self.button("密码库…", VAULT, 970, 30, 126, 40);

        self.heading("文件与目录", 44, 124, 260, 26);
        self.muted("外层文件支持多选，也可直接拖入", 44, 158, 420, 22);
        self.input = self.control(
            "EDIT",
            "",
            WS_TABSTOP | ES_AUTOHSCROLL as u32,
            INPUT,
            44,
            184,
            424,
            CONTROL_H,
        );
        self.button("选择文件…", CHOOSE_INPUT, 478, 184, 106, CONTROL_H);
        self.label("解压到", 44, 222, 400, 22);
        self.output = self.control(
            "EDIT",
            &self.settings.output_path,
            WS_TABSTOP | ES_AUTOHSCROLL as u32,
            OUTPUT,
            44,
            246,
            424,
            CONTROL_H,
        );
        self.button("选择文件夹…", CHOOSE_OUTPUT, 478, 246, 106, CONTROL_H);
        self.folder = self.control(
            "BUTTON",
            "按倒数第二层归档名建文件夹（不勾选则直接放输出目录）",
            WS_TABSTOP | BS_AUTOCHECKBOX as u32,
            FOLDER,
            FOLDER_BOX[0],
            FOLDER_BOX[1],
            FOLDER_BOX[2],
            FOLDER_BOX[3],
        );
        check(self.folder, self.settings.folder_per_archive);
        self.label("中间临时目录", 44, TEMP_LABEL_Y, 400, 16);
        self.temp = self.control(
            "EDIT",
            &self.settings.temp_path,
            WS_TABSTOP | ES_AUTOHSCROLL as u32,
            TEMP,
            44,
            TEMP_ROW_Y,
            424,
            CONTROL_H,
        );
        self.button("选择临时盘…", CHOOSE_TEMP, 478, TEMP_ROW_Y, 106, CONTROL_H);
        self.use_ram = self.control(
            "BUTTON",
            "使用 RAM 盘存放中间文件",
            WS_TABSTOP | BS_AUTOCHECKBOX as u32,
            USE_RAM,
            44,
            RAM_ROW_Y + 4,
            200,
            24,
        );
        check(self.use_ram, self.settings.use_ram_disk);
        self.ram_state = self.muted("未挂载 RAM 盘", 250, RAM_ROW_Y + 6, 220, 20);
        self.button("RAM 盘…", RAM, 478, RAM_ROW_Y, 106, CONTROL_H);

        self.heading("解压层设置", 44, 440, 170, 26);
        self.muted("启用层为上限 · 内容目录停止 · 素材 ZIP 保留", 228, 444, 356, 22);
        self.muted("启用层", 44, 478, 78, 20);
        self.muted("解压引擎", 136, 478, 132, 20);
        self.muted("密码 / 预设", 284, 478, 300, 20);
        for i in 0..8 {
            let y = 504 + i as i32 * 32;
            self.enabled[i] = self.control(
                "BUTTON",
                &format!("第{}层", i + 1),
                WS_TABSTOP | BS_AUTOCHECKBOX as u32,
                ENABLE + i,
                44,
                y + 1,
                78,
                25,
            );
            check(self.enabled[i], self.settings.layer_enabled[i]);
            self.engines[i] = self.control(
                "COMBOBOX",
                "",
                WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
                ENGINE + i,
                136,
                y,
                132,
                180,
            );
            for label in ["自动", "PEA", "7-Zip", "Paranoia"] {
                combo_add(self.engines[i], label);
            }
            select(self.engines[i], self.settings.layer_engines[i] as usize);
            self.passwords[i] = self.control(
                "COMBOBOX",
                "",
                WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWN as u32 | CBS_AUTOHSCROLL as u32,
                PASSWORD + i,
                284,
                y,
                300,
                200,
            );
        }
        self.refresh_presets(false);

        self.heading("运行设置", 644, 124, 400, 26);
        self.delete = self.control(
            "BUTTON",
            "成功后删除最外层原文件",
            WS_TABSTOP | BS_AUTOCHECKBOX as u32,
            DELETE,
            644,
            160,
            270,
            24,
        );
        check(self.delete, self.settings.delete_outer);
        self.label("同时解压", 644, 198, 66, 24);
        self.parallel = self.control(
            "COMBOBOX",
            "",
            WS_TABSTOP | CBS_DROPDOWNLIST as u32,
            PARALLEL,
            716,
            194,
            56,
            150,
        );
        for value in ["1", "2", "3", "4"] {
            combo_add(self.parallel, value);
        }
        select(self.parallel, self.settings.parallelism - 1);
        self.muted("个文件 · PEA 首层排队", 782, 200, 280, 20);
        self.start = self.button("开始解压", START, 924, 152, 152, 40);
        self.status = self.label("就绪。解压引擎已内置在程序中。", 644, 234, 432, 38);
        self.progress = self.control("msctls_progress32", "", 0, 0, 644, 280, 432, 8);
        unsafe {
            SetWindowTheme(self.progress, wide("").as_ptr(), wide("").as_ptr());
            SendMessageW(self.progress, PBM_SETRANGE32, 0, 100);
            SendMessageW(
                self.progress,
                PBM_SETBARCOLOR,
                0,
                self.theme.colors.primary as isize,
            );
            SendMessageW(
                self.progress,
                PBM_SETBKCOLOR,
                0,
                self.theme.colors.disabled as isize,
            );
        }

        self.heading("任务列表", 644, 344, 130, 26);
        self.muted("状态、源文件与输出目录", 794, 348, 282, 20);
        self.tasks = self.control(
            "SysListView32",
            "",
            WS_TABSTOP | LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS | LVS_NOSORTHEADER,
            0,
            644,
            380,
            432,
            148,
        );
        unsafe {
            SetWindowTheme(self.tasks, wide("Explorer").as_ptr(), null());
            SendMessageW(
                self.tasks,
                LVM_SETEXTENDEDLISTVIEWSTYLE,
                0,
                (LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER) as isize,
            );
            SendMessageW(
                self.tasks,
                LVM_SETBKCOLOR,
                0,
                self.theme.colors.field as isize,
            );
            SendMessageW(
                self.tasks,
                LVM_SETTEXTBKCOLOR,
                0,
                self.theme.colors.field as isize,
            );
            SendMessageW(
                self.tasks,
                LVM_SETTEXTCOLOR,
                0,
                self.theme.colors.text as isize,
            );
            for (index, (caption, width)) in [("状态", 64), ("外层文件", 128), ("输出文件夹", 240)]
                .into_iter()
                .enumerate()
            {
                let mut caption = wide(caption);
                let mut column: LVCOLUMNW = zeroed();
                column.mask = LVCF_TEXT | LVCF_WIDTH | LVCF_SUBITEM;
                column.cx = self.px(width);
                column.pszText = caption.as_mut_ptr();
                column.iSubItem = index as i32;
                SendMessageW(
                    self.tasks,
                    LVM_INSERTCOLUMNW,
                    index,
                    &column as *const _ as isize,
                );
            }
        }
        self.heading("运行日志", 644, 584, 250, 26);
        self.button("导出日志…", EXPORT, 970, 578, 106, 32);
        self.log_control = self.control(
            "EDIT",
            "",
            WS_TABSTOP
                | WS_VSCROLL
                | ES_MULTILINE as u32
                | ES_READONLY as u32
                | ES_AUTOVSCROLL as u32,
            0,
            644,
            624,
            432,
            132,
        );
        unsafe {
            SendMessageW(self.log_control, EM_SETLIMITTEXT, 0x7ffffffe, 0);
        }
        self.mutable.extend([
            self.input,
            self.output,
            self.temp,
            self.use_ram,
            self.folder,
            self.delete,
            self.parallel,
        ]);
        self.mutable.extend(self.enabled);
        self.mutable.extend(self.engines);
        self.mutable.extend(self.passwords);
        self.set_busy(false);
        unsafe {
            self.theme.apply_controls(self.hwnd);
        }
        if self.mutable.iter().any(|control| control.is_null())
            || self.tasks.is_null()
            || self.log_control.is_null()
        {
            return Err(std::io::Error::last_os_error()).context("创建原生界面控件");
        }
        Ok(())
    }
    fn refresh_presets(&mut self, keep_values: bool) {
        self.preset_order = (0..self.settings.entries.len()).collect();
        self.preset_order
            .sort_by_key(|&index| self.settings.entries[index].name.to_lowercase());
        for i in 0..8 {
            let value = if keep_values {
                text(self.passwords[i])
            } else {
                self.settings.last_passwords[i].clone()
            };
            unsafe {
                SendMessageW(self.passwords[i], CB_RESETCONTENT, 0, 0);
            }
            for &entry in &self.preset_order {
                combo_add(self.passwords[i], &self.settings.entries[entry].name);
            }
            set_text(self.passwords[i], &value);
        }
    }
    fn sync_settings(&mut self) {
        for i in 0..8 {
            self.settings.last_passwords[i] = text(self.passwords[i]);
            self.settings.layer_enabled[i] = checked(self.enabled[i]);
            self.settings.layer_engines[i] = selection(self.engines[i]) as u8;
        }
        self.settings.use_ram_disk = checked(self.use_ram);
        self.settings.output_path = text(self.output).trim().to_owned();
        self.settings.delete_outer = checked(self.delete);
        self.settings.folder_per_archive = checked(self.folder);
        self.settings.parallelism = selection(self.parallel) + 1;
        self.settings.temp_path = text(self.temp).trim().to_owned();
    }
    fn all_secrets(&self) -> Vec<String> {
        let mut values = self.secrets.clone();
        values.extend(self.settings.entries.iter().map(|e| e.password.clone()));
        values.extend(self.settings.last_passwords.clone());
        values.extend(self.passwords.iter().map(|&hwnd| text(hwnd)));
        values
    }
    fn log(&mut self, value: &str) {
        let line = format!(
            "{}  {}\r\n",
            Local::now().format("%Y-%m-%d %H:%M:%S%.3f"),
            redact(value, &self.all_secrets())
        );
        self.logs.push(line.clone());
        unsafe {
            SendMessageW(self.log_control, EM_SETSEL, usize::MAX, -1);
            SendMessageW(
                self.log_control,
                EM_REPLACESEL,
                0,
                wide(&line).as_ptr() as isize,
            );
            SendMessageW(self.log_control, EM_SCROLLCARET, 0, 0);
        }
    }
    fn show_error(&mut self, title: &str, error: &anyhow::Error) {
        let value = redact(&error_details(error), &self.all_secrets());
        self.log(&format!("{title}：{value}"));
        message(self.hwnd, title, &value, MB_OK | MB_ICONERROR);
    }
    fn persist(&mut self) -> bool {
        self.sync_settings();
        if self.vault_error.is_some() {
            return true;
        }
        match vault::save(&self.settings, &self.vault_path) {
            Ok(()) => {
                if let Ok((_, active)) = vault::load(&self.base) {
                    if active != self.vault_path {
                        self.log(&format!("密码库保存位置：{}", active.display()));
                        self.vault_path = active;
                    }
                }
                true
            }
            Err(error) => {
                self.show_error("密码库保存失败", &error);
                false
            }
        }
    }
    fn set_busy(&mut self, busy: bool) {
        self.busy = busy;
        unsafe {
            for &hwnd in &self.mutable {
                EnableWindow(hwnd, (!busy) as i32);
            }
            for i in 0..8 {
                let enable = !busy && checked(self.enabled[i]);
                EnableWindow(self.engines[i], enable as i32);
                EnableWindow(self.passwords[i], enable as i32);
            }
            DragAcceptFiles(self.hwnd, (!busy) as i32);
        }
        set_text(
            self.start,
            if busy {
                "正在解压…"
            } else {
                "开始解压"
            },
        );
    }
    fn apply_inputs(&mut self, paths: Vec<PathBuf>) {
        let paths: Vec<PathBuf> = paths.into_iter().filter(|path| path.is_file()).collect();
        if paths.is_empty() {
            return;
        }
        set_text(
            self.input,
            &if paths.len() == 1 {
                paths[0].to_string_lossy().into_owned()
            } else {
                format!(
                    "批量：{} 个文件（{} 等）",
                    paths.len(),
                    paths[0].file_name().unwrap_or_default().to_string_lossy()
                )
            },
        );
        if text(self.output).trim().is_empty() {
            if let Some(parent) = paths[0].parent() {
                set_text(self.output, &parent.to_string_lossy());
            }
        }
        if text(self.temp).trim().is_empty() && !on_c_drive(&text(self.output)) {
            set_text(self.temp, &text(self.output));
        }
        self.inputs = paths;
        self.pending_tasks();
    }
    fn pending_tasks(&mut self) {
        self.rows = self
            .inputs
            .iter()
            .map(|input| TaskRow {
                input: input.clone(),
                state: "等待".into(),
                detail: String::new(),
            })
            .collect();
        unsafe {
            SendMessageW(self.tasks, LVM_DELETEALLITEMS, 0, 0);
        }
        for index in 0..self.rows.len() {
            let mut value = wide(&self.rows[index].state);
            let mut item: LVITEMW = unsafe { zeroed() };
            item.mask = LVIF_TEXT;
            item.iItem = index as i32;
            item.pszText = value.as_mut_ptr();
            unsafe {
                SendMessageW(self.tasks, LVM_INSERTITEMW, 0, &item as *const _ as isize);
            }
            self.task_cell(
                index,
                1,
                &self.rows[index]
                    .input
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy(),
            );
        }
    }
    fn task_cell(&self, row: usize, column: usize, value: &str) {
        let mut value = wide(value);
        let mut item: LVITEMW = unsafe { zeroed() };
        item.iSubItem = column as i32;
        item.pszText = value.as_mut_ptr();
        unsafe {
            SendMessageW(
                self.tasks,
                LVM_SETITEMTEXTW,
                row,
                &item as *const _ as isize,
            );
        }
    }
    fn choose_input(&mut self) {
        match file_dialog(self.hwnd, false) {
            Ok(Some(paths)) => self.apply_inputs(paths),
            Ok(None) => (),
            Err(error) => self.show_error("选择文件失败", &error),
        }
    }
    fn choose_folder(&mut self, temporary: bool) {
        let caption = if temporary {
            "选择中间层临时目录；可选择另一块硬盘或已挂载的 RAM 盘"
        } else {
            "选择最终输出位置"
        };
        if let Some(path) = folder_dialog(self.hwnd, caption) {
            let path = path.to_string_lossy();
            if temporary {
                set_text(self.temp, &path);
            } else {
                let previous = text(self.output);
                set_text(self.output, &path);
                if text(self.temp).trim().is_empty()
                    || text(self.temp).eq_ignore_ascii_case(&previous)
                {
                    set_text(self.temp, if on_c_drive(&path) { "" } else { &path });
                }
            }
        }
    }
    fn missing_imdisk(&mut self) {
        let body = format!("未找到 ImDisk（imdisk.exe），请先安装 ImDisk Toolkit 再使用 RAM 盘。\r\nImDisk 安装包需单独下载。\r\n\r\n官方下载链接：\r\n{}\r\n\r\n是否打开官方下载页？安装完成后回到本程序重试即可。", platform::IMDISK_DOWNLOAD_URL);
        self.log(&body);
        set_text(self.status, "未安装 RAM 盘驱动");
        if message(self.hwnd, "缺少 ImDisk", &body, MB_YESNO | MB_ICONERROR) == IDYES {
            if let Err(error) = platform::open_url(platform::IMDISK_DOWNLOAD_URL) {
                self.show_error("打开下载页失败", &error);
            }
        }
    }
    fn manage_vault(&mut self) {
        self.sync_settings();
        if self.vault_error.is_some() {
            if message(
                self.hwnd,
                "重建密码库",
                "现有密码库内容有误。是否先保留 .bak 备份，再重建默认密码库？",
                MB_YESNO | MB_ICONWARNING,
            ) != IDYES
            {
                return;
            }
            let backup = self
                .vault_path
                .with_extension(format!("invalid-{}.bak", uuid::Uuid::new_v4()));
            if let Err(error) = fs::rename(&self.vault_path, &backup).context("保留原密码库备份")
            {
                self.show_error("重建密码库失败", &error);
                return;
            }
            self.log(&format!("原密码库已备份：{}", backup.display()));
            self.vault_error = None;
            self.settings = Settings::default();
        }
        match show_dialog(self, DialogKind::Vault) {
            Ok(dialog) => {
                self.settings.entries = dialog.settings.entries;
                self.refresh_presets(true);
                self.persist();
            }
            Err(error) => self.show_error("密码库窗口", &error),
        }
    }
    fn manage_ram(&mut self) {
        if platform::find_imdisk().is_none() {
            self.missing_imdisk();
            return;
        }
        match show_dialog(self, DialogKind::Ram) {
            Ok(dialog) => {
                self.settings.ram_disk_size_mb = dialog.settings.ram_disk_size_mb;
                self.owned_drive = dialog.drive;
                if self.owned_drive.is_some() {
                    check(self.use_ram, true);
                }
                self.update_ram_label();
                self.persist();
                for value in dialog.logs {
                    self.log(&value);
                }
            }
            Err(error) => self.show_error("RAM 盘窗口", &error),
        }
    }
    fn update_ram_label(&self) {
        set_text(
            self.ram_state,
            &self
                .owned_drive
                .as_ref()
                .map(|d| format!("RAM 盘 {d} 已挂载"))
                .unwrap_or_else(|| "未挂载 RAM 盘".into()),
        );
    }
    fn start_batch(&mut self) -> Result<()> {
        if self.busy {
            return Ok(());
        }
        self.sync_settings();
        if self.inputs.is_empty() {
            let input = text(self.input);
            let input = input.trim().trim_matches('"');
            if input.is_empty() {
                bail!("请选择最外层压缩文件。");
            }
            self.inputs = vec![PathBuf::from(input)];
        }
        for input in &self.inputs {
            if !input.is_file() {
                bail!("外层文件不存在：{}", input.display());
            }
        }
        let output = text(self.output).trim().to_owned();
        if output.is_empty() {
            bail!("请选择最终输出文件夹。");
        }
        let temp = text(self.temp).trim().to_owned();
        if !self.settings.use_ram_disk && (temp.is_empty() || on_c_drive(&temp)) {
            bail!("请选择 C 盘以外的中间临时目录，或使用 RAM 盘。");
        }
        if self.settings.use_ram_disk
            && self.owned_drive.is_none()
            && platform::find_imdisk().is_none()
        {
            self.missing_imdisk();
            return Ok(());
        }
        let layers: Vec<Layer> = (0..8)
            .filter(|&i| self.settings.layer_enabled[i])
            .map(|i| Layer {
                number: i + 1,
                engine: Engine::from_u8(self.settings.layer_engines[i]),
                password: self.settings.last_passwords[i].clone(),
            })
            .collect();
        if layers.is_empty() {
            bail!("请至少启用一层。");
        }
        self.persist();
        self.secrets = self.all_secrets();
        self.logs.clear();
        set_text(self.log_control, "");
        self.pending_tasks();
        unsafe {
            SendMessageW(self.progress, PBM_SETPOS, 0, 0);
        }
        let mut request = Request {
            inputs: self.inputs.clone(),
            output: PathBuf::from(output),
            temp_base: PathBuf::from(temp),
            layers,
            parallelism: self.settings.parallelism,
            delete_outer: checked(self.delete),
            folder_per_archive: self.settings.folder_per_archive,
            vault_passwords: self
                .settings
                .entries
                .iter()
                .map(|e| e.password.clone())
                .collect(),
        };
        let ram = self.settings.use_ram_disk;
        let drive = self.owned_drive.clone();
        let size = self.settings.ram_disk_size_mb;
        let sender = self.sender.clone();
        let emit_sender = sender.clone();
        let emit: Emit = Arc::new(move |event| {
            let _ = emit_sender.send(WorkerMessage::Event(event));
        });
        self.set_busy(true);
        set_text(self.status, "正在准备解压…");
        let worker = thread::Builder::new()
            .name("fourlayer-batch".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                    || -> Result<BatchReport> {
                        if ram {
                            let drive = match drive {
                                Some(drive) => drive,
                                None => {
                                    let drive = platform::create_ram_disk(size, None)?;
                                    let _ = sender.send(WorkerMessage::OwnedDrive(drive.clone()));
                                    drive
                                }
                            };
                            request.temp_base = PathBuf::from(format!("{drive}\\"));
                        }
                        pipeline::run_batch(request, emit)
                    },
                ))
                .unwrap_or_else(|_| {
                    Err(anyhow::anyhow!("解压工作线程出现异常；已等待该线程结束。"))
                });
                let _ = sender.send(WorkerMessage::BatchDone(result));
            });
        match worker {
            Ok(worker) => {
                self.worker = Some(worker);
                Ok(())
            }
            Err(error) => {
                self.set_busy(false);
                Err(error).context("启动解压工作线程")
            }
        }
    }
    fn tick(&mut self) {
        for _ in 0..512 {
            let Ok(event) = self.receiver.try_recv() else {
                break;
            };
            match event {
                WorkerMessage::Event(Event::Log(value)) => self.log(&value),
                WorkerMessage::Event(Event::Status(value)) => {
                    set_text(self.status, &redact(&value, &self.all_secrets()))
                }
                WorkerMessage::Event(Event::Progress { finished, total }) => unsafe {
                    SendMessageW(
                        self.progress,
                        PBM_SETPOS,
                        if total == 0 {
                            0
                        } else {
                            finished.saturating_mul(100) / total
                        }
                        .min(100),
                        0,
                    );
                },
                WorkerMessage::Event(Event::Bytes { .. } | Event::TaskOutputs { .. } | Event::WorkProgress(_)) => {}
                WorkerMessage::Event(Event::Task {
                    index,
                    state,
                    detail,
                }) => {
                    let state = redact(&state, &self.all_secrets());
                    let detail = redact(&detail, &self.all_secrets());
                    if let Some(row) = self.rows.get_mut(index) {
                        row.state = state.clone();
                        row.detail = detail.clone();
                        self.task_cell(index, 0, &state);
                        self.task_cell(index, 2, &detail);
                    }
                }
                WorkerMessage::OwnedDrive(drive) => {
                    self.owned_drive = Some(drive);
                    self.update_ram_label();
                }
                completion => self.completion = Some(completion),
            }
        }
        if self.completion.is_none() || !self.worker.as_ref().is_some_and(JoinHandle::is_finished) {
            return;
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        let completion = self.completion.take().unwrap();
        self.set_busy(false);
        match completion {
            WorkerMessage::BatchDone(Ok(report)) => {
                let status = format!(
                    "完成：成功 {} 个，失败 {} 个。",
                    report.succeeded,
                    report.failures.len()
                );
                set_text(self.status, &status);
                self.log(&status);
                for (path, error) in report.failures {
                    self.log(&format!("任务失败 {}：{error}", path.display()));
                }
            }
            WorkerMessage::BatchDone(Err(error)) => {
                set_text(self.status, "解压失败，详细信息见日志。");
                if self.closing {
                    self.log(&error_details(&error));
                } else {
                    self.show_error("解压失败", &error);
                }
            }
            WorkerMessage::Released(result) => {
                match result {
                    Ok(()) => {
                        self.owned_drive = None;
                    }
                    Err(error) => {
                        self.closing = false;
                        self.show_error("释放 RAM 盘失败，请重试关闭", &error);
                    }
                }
                self.update_ram_label();
            }
            _ => (),
        }
        if self.closing {
            self.request_close();
        }
    }
    fn request_close(&mut self) {
        self.closing = true;
        if self.busy {
            set_text(
                self.status,
                "正在等待工作线程结束；随后释放本程序创建的 RAM 盘并退出…",
            );
            return;
        }
        self.persist();
        if let Some(drive) = self.owned_drive.clone() {
            let sender = self.sender.clone();
            self.set_busy(true);
            set_text(self.status, "正在释放本程序创建的 RAM 盘…");
            match thread::Builder::new()
                .name("fourlayer-release".into())
                .spawn(move || {
                    let result = platform::release_ram_disk(&drive);
                    let _ = sender.send(WorkerMessage::Released(result));
                }) {
                Ok(worker) => self.worker = Some(worker),
                Err(error) => {
                    self.closing = false;
                    self.set_busy(false);
                    self.show_error("启动 RAM 盘清理失败", &error.into());
                }
            }
        } else {
            unsafe {
                DestroyWindow(self.hwnd);
            }
        }
    }
    fn report(&self) -> String {
        let mut version: OSVERSIONINFOW = unsafe { zeroed() };
        version.dwOSVersionInfoSize = size_of::<OSVERSIONINFOW>() as u32;
        #[link(name = "ntdll")]
        extern "system" {
            fn RtlGetVersion(info: *mut OSVERSIONINFOW) -> i32;
        }
        unsafe {
            RtlGetVersion(&mut version);
        }
        let executable = std::env::current_exe().unwrap_or_default();
        let build_time = fs::metadata(&executable)
            .and_then(|m| m.modified())
            .map(DateTime::<Local>::from)
            .map(|t| t.to_rfc3339())
            .unwrap_or_else(|_| "unknown".into());
        let mut report = format!("FourLayerExtractor 诊断日志\r\n导出时间：{}\r\n会话开始：{}\r\n程序版本：{}\r\n构建标识：{}；EXE 修改时间 {}\r\n操作系统：Windows {}.{}.{}\r\n运行环境：Rust / Win32 native\r\n系统架构：{}；进程架构：{}\r\n进程 ID：{}\r\n管理员权限：{}\r\nImDisk：{}\r\n程序路径：{}\r\n密码库保存位置：{}\r\n本报告省略密码字段和密码库，保留文件路径以便定位问题。\r\n\r\n=== 当前界面设置（导出时） ===\r\n", Local::now().to_rfc3339(), self.session.to_rfc3339(), env!("CARGO_PKG_VERSION"), option_env!("FOURLAYER_BUILD_TAG").unwrap_or("fourlayer-native-win32"), build_time, version.dwMajorVersion, version.dwMinorVersion, version.dwBuildNumber, std::env::var("PROCESSOR_ARCHITEW6432").or_else(|_| std::env::var("PROCESSOR_ARCHITECTURE")).unwrap_or_else(|_| std::env::consts::ARCH.into()), std::env::consts::ARCH, std::process::id(), platform::is_elevated(), platform::find_imdisk().map(|p| p.display().to_string()).unwrap_or_else(|| "未检测到".into()), executable.display(), self.vault_path.display());
        if self.inputs.is_empty() {
            let _ = writeln!(report, "输入：{}\r", text(self.input));
        } else {
            for input in &self.inputs {
                let _ = writeln!(report, "输入：{}\r", input.display());
            }
        }
        let _ = write!(report, "输出目录：{}\r\n中间临时目录：{}\r\n使用 RAM 盘：{}；设置大小：{} MB；已创建盘符：{}\r\n并行数：{}；成功后删除原文件：{}；按倒数第二层归档名建文件夹：{}\r\n当前状态：{}\r\n", text(self.output), text(self.temp), checked(self.use_ram), self.settings.ram_disk_size_mb, self.owned_drive.as_deref().unwrap_or("无"), selection(self.parallel) + 1, checked(self.delete), checked(self.folder), text(self.status));
        for i in 0..8 {
            let _ = write!(
                report,
                "第 {} 层：{}，引擎：{}\r\n",
                i + 1,
                if checked(self.enabled[i]) {
                    "启用"
                } else {
                    "停用"
                },
                Engine::from_u8(selection(self.engines[i]) as u8).label()
            );
        }
        report.push_str("\r\n=== 任务列表 ===\r\n");
        for row in &self.rows {
            let _ = write!(
                report,
                "{} | {} | {}\r\n",
                row.state,
                row.input.display(),
                row.detail
            );
        }
        report.push_str("\r\n=== 运行日志（含异常链和 Win32 错误码） ===\r\n");
        if self.logs.is_empty() {
            report.push_str("本次会话暂无运行日志。\r\n");
        } else {
            for line in &self.logs {
                report.push_str(line);
            }
        }
        redact(&report, &self.all_secrets())
    }
    fn export(&mut self) {
        match file_dialog(self.hwnd, true) {
            Ok(Some(paths)) => {
                if let Some(path) = paths.first() {
                    self.tick();
                    match write_report(path, &self.report()) {
                        Ok(()) => {
                            self.log(&format!("已导出日志：{}", path.display()));
                            message(
                                self.hwnd,
                                "导出日志",
                                &format!(
                                    "日志已导出，可将该文本文件发送给排查人员。\r\n{}",
                                    path.display()
                                ),
                                MB_OK | MB_ICONINFORMATION,
                            );
                        }
                        Err(error) => self.show_error("日志导出失败", &error),
                    }
                }
            }
            Ok(None) => (),
            Err(error) => self.show_error("日志导出失败", &error),
        }
    }
    fn tooltip_tool(&self) -> TTTOOLINFOW {
        unsafe {
            let mut tool: TTTOOLINFOW = zeroed();
            tool.cbSize = size_of::<TTTOOLINFOW>() as u32;
            tool.uFlags = TTF_IDISHWND | TTF_SUBCLASS;
            tool.hwnd = self.hwnd;
            tool.uId = GetDlgItem(self.hwnd, TOGGLE_THEME as i32) as usize;
            tool.lpszText = self.theme.label.as_ptr() as *mut u16;
            tool
        }
    }
    fn initialize_theme_tooltip(&mut self, button: HWND) {
        unsafe {
            self.theme_tooltip = CreateWindowExW(
                WS_EX_TOPMOST,
                wide("tooltips_class32").as_ptr(),
                null(),
                WS_POPUP | TTS_ALWAYSTIP as u32 | TTS_NOPREFIX as u32,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                self.hwnd,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            if !self.theme_tooltip.is_null() && !button.is_null() {
                let tool = self.tooltip_tool();
                SendMessageW(
                    self.theme_tooltip,
                    TTM_ADDTOOLW,
                    0,
                    &tool as *const _ as isize,
                );
                SendMessageW(
                    self.theme_tooltip,
                    TTM_SETMAXTIPWIDTH,
                    0,
                    self.px(420) as isize,
                );
            }
        }
    }
    fn update_theme_tooltip(&self) {
        if !self.theme_tooltip.is_null() {
            unsafe {
                let tool = self.tooltip_tool();
                SendMessageW(
                    self.theme_tooltip,
                    TTM_UPDATETIPTEXTW,
                    0,
                    &tool as *const _ as isize,
                );
            }
        }
    }
    fn choose_theme(&mut self) {
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return;
            }
            for (mode, label) in [
                (ThemeMode::System, "跟随 Windows"),
                (ThemeMode::Light, "浅色"),
                (ThemeMode::Dark, "深色"),
            ] {
                AppendMenuW(menu, MF_STRING, mode.command_id(), wide(label).as_ptr());
            }
            CheckMenuRadioItem(
                menu,
                THEME_SYSTEM as u32,
                THEME_DARK as u32,
                self.theme.mode.command_id() as u32,
                MF_BYCOMMAND,
            );
            let mut rect: RECT = zeroed();
            GetWindowRect(GetDlgItem(self.hwnd, TOGGLE_THEME as i32), &mut rect);
            let command = TrackPopupMenuEx(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_RIGHTALIGN,
                rect.right,
                rect.bottom + self.px(4),
                self.hwnd,
                null(),
            ) as usize;
            DestroyMenu(menu);
            if let Some(mode) = ThemeMode::from_command(command) {
                self.refresh_theme(mode);
            }
        }
    }
    fn refresh_theme(&mut self, mode: ThemeMode) {
        let next = Rc::new(Theme::with_mode(
            self.scale,
            mode,
            Some(self.theme.fonts.clone()),
        ));
        let previous = std::mem::replace(&mut self.theme, next);
        unsafe {
            let focus = GetFocus();
            self.theme.attach(self.hwnd, MAIN_SURFACE);
            set_text(
                GetDlgItem(self.hwnd, TOGGLE_THEME as i32),
                &self.theme.caption(),
            );
            self.update_theme_tooltip();
            self.theme.apply_controls(self.hwnd);
            if !focus.is_null() && IsWindow(focus) != 0 && GetFocus() != focus {
                SetFocus(focus);
            }
        }
        drop(previous);
    }
    fn command(&mut self, id: usize, notification: u32) {
        if id == TOGGLE_THEME {
            self.choose_theme();
            return;
        }
        if let Some(mode) = ThemeMode::from_command(id) {
            self.refresh_theme(mode);
            return;
        }
        if id == EXPORT {
            self.export();
            return;
        }
        if self.busy {
            return;
        }
        match id {
            INPUT if notification == EN_CHANGE => {
                self.inputs.clear();
                self.rows.clear();
                unsafe {
                    SendMessageW(self.tasks, LVM_DELETEALLITEMS, 0, 0);
                }
            }
            CHOOSE_INPUT => self.choose_input(),
            CHOOSE_OUTPUT => self.choose_folder(false),
            CHOOSE_TEMP => self.choose_folder(true),
            VAULT => {
                self.manage_vault();
                self.refresh_theme(self.theme.mode);
            }
            RAM => {
                self.manage_ram();
                self.refresh_theme(self.theme.mode);
            }
            START => {
                if let Err(error) = self.start_batch() {
                    self.show_error("开始解压", &error);
                }
            }
            id if (ENABLE..ENABLE + 8).contains(&id) => self.set_busy(false),
            id if (PASSWORD..PASSWORD + 8).contains(&id) && notification == CBN_SELCHANGE => {
                let layer = id - PASSWORD;
                if self
                    .preset_order
                    .get(selection(self.passwords[layer]))
                    .is_some()
                {
                    unsafe {
                        PostMessageW(
                            self.hwnd,
                            APPLY_PRESET,
                            layer,
                            selection(self.passwords[layer]) as isize,
                        );
                    }
                }
            }
            id if (PASSWORD..PASSWORD + 8).contains(&id) && notification == CBN_EDITCHANGE => {
                self.settings.last_preset_names[id - PASSWORD].clear();
            }
            _ => (),
        }
    }
}

fn on_c_drive(path: &str) -> bool {
    let path = path.trim().trim_start_matches(r"\\?\");
    path.as_bytes()
        .get(..2)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"c:"))
}
fn parse_selection(buffer: &[u16]) -> Vec<PathBuf> {
    let mut values = buffer
        .split(|&character| character == 0)
        .take_while(|part| !part.is_empty())
        .map(|part| PathBuf::from(OsString::from_wide(part)));
    let Some(first) = values.next() else {
        return vec![];
    };
    let remaining: Vec<_> = values.collect();
    if remaining.is_empty() {
        vec![first]
    } else {
        remaining.into_iter().map(|path| first.join(path)).collect()
    }
}
fn file_dialog(owner: HWND, save: bool) -> Result<Option<Vec<PathBuf>>> {
    let mut buffer = vec![0u16; 65536];
    if save {
        let default = wide(&format!(
            "FourLayerExtractor-log-{}.txt",
            Local::now().format("%Y%m%d-%H%M%S")
        ));
        buffer[..default.len()].copy_from_slice(&default);
    }
    let filter = if save {
        wide("文本日志 (*.txt)\0*.txt\0所有文件 (*.*)\0*.*\0")
    } else {
        wide("所有文件 (*.*)\0*.*\0")
    };
    let title = wide(if save {
        "导出诊断日志"
    } else {
        "选择最外层压缩文件（可按住 Ctrl / Shift 多选，批量解压）"
    });
    let extension = wide("txt");
    let mut dialog: OPENFILENAMEW = unsafe { zeroed() };
    dialog.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    dialog.hwndOwner = owner;
    dialog.lpstrFilter = filter.as_ptr();
    dialog.nFilterIndex = 1;
    dialog.lpstrFile = buffer.as_mut_ptr();
    dialog.nMaxFile = buffer.len() as u32;
    dialog.lpstrTitle = title.as_ptr();
    dialog.Flags = OFN_EXPLORER
        | OFN_NOCHANGEDIR
        | OFN_PATHMUSTEXIST
        | if save {
            OFN_OVERWRITEPROMPT
        } else {
            OFN_FILEMUSTEXIST | OFN_ALLOWMULTISELECT
        };
    if save {
        dialog.lpstrDefExt = extension.as_ptr();
    }
    let result = unsafe {
        if save {
            GetSaveFileNameW(&mut dialog)
        } else {
            GetOpenFileNameW(&mut dialog)
        }
    };
    if result != 0 {
        return Ok(Some(parse_selection(&buffer)));
    }
    let code = unsafe { CommDlgExtendedError() };
    if code != 0 {
        bail!("Windows 文件对话框错误：CommDlgExtendedError={code} (0x{code:08X})");
    }
    Ok(None)
}
fn folder_dialog(owner: HWND, title: &str) -> Option<PathBuf> {
    let title = wide(title);
    let mut display = vec![0u16; 260];
    let mut info: BROWSEINFOW = unsafe { zeroed() };
    info.hwndOwner = owner;
    info.pszDisplayName = display.as_mut_ptr();
    info.lpszTitle = title.as_ptr();
    info.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_EDITBOX;
    unsafe {
        let item = SHBrowseForFolderW(&info);
        if item.is_null() {
            return None;
        }
        let mut path = vec![0u16; 32768];
        let success =
            SHGetPathFromIDListEx(item, path.as_mut_ptr(), path.len() as u32, GPFIDL_DEFAULT);
        CoTaskMemFree(item as _);
        if success != 0 {
            let length = path
                .iter()
                .position(|&character| character == 0)
                .unwrap_or(path.len());
            Some(PathBuf::from(OsString::from_wide(&path[..length])))
        } else {
            None
        }
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if matches!(msg, WM_SETTINGCHANGE | WM_SYSCOLORCHANGE | WM_THEMECHANGED) {
        MAIN_THEME_PENDING.with(|pending| pending.set(true));
        PostMessageW(hwnd, REFRESH_THEME, 0, 0);
    }
    if msg == WM_DESTROY {
        KillTimer(hwnd, 1);
        DragAcceptFiles(hwnd, 0);
        PostQuitMessage(0);
        return 0;
    }
    if let Some(result) = surface_message(hwnd, msg, wparam, lparam) {
        return result;
    }
    let app = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
    if app.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    if msg == WM_QUERYENDSESSION {
        return if MAIN_HANDLING.with(Cell::get) {
            0
        } else {
            (!(*app).busy) as isize
        };
    }
    if !matches!(
        msg,
        WM_COMMAND | WM_TIMER | WM_CLOSE | WM_DROPFILES | STARTUP | APPLY_PRESET | REFRESH_THEME
    ) {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    if MAIN_HANDLING.with(|handling| handling.replace(true)) {
        return if msg == WM_CLOSE {
            0
        } else {
            DefWindowProcW(hwnd, msg, wparam, lparam)
        };
    }
    let app = &mut *app;
    match msg {
        WM_COMMAND => app.command(wparam & 0xffff, ((wparam >> 16) & 0xffff) as u32),
        REFRESH_THEME => {
            MAIN_THEME_PENDING.with(|pending| pending.set(false));
            app.refresh_theme(app.theme.mode);
        }
        WM_TIMER => app.tick(),
        WM_CLOSE => app.request_close(),
        WM_DROPFILES => {
            let drop = wparam as HDROP;
            let count = DragQueryFileW(drop, u32::MAX, null_mut(), 0);
            let mut paths = Vec::new();
            for i in 0..count {
                let length = DragQueryFileW(drop, i, null_mut(), 0);
                let mut buffer = vec![0u16; length as usize + 1];
                DragQueryFileW(drop, i, buffer.as_mut_ptr(), buffer.len() as u32);
                paths.push(PathBuf::from(OsString::from_wide(
                    &buffer[..length as usize],
                )));
            }
            DragFinish(drop);
            if !app.busy {
                app.apply_inputs(paths);
            }
        }
        APPLY_PRESET => {
            let layer = wparam;
            if layer < 8 && !app.busy {
                if let Some(&entry) = app.preset_order.get(lparam as usize) {
                    app.settings.last_preset_names[layer] =
                        app.settings.entries[entry].name.clone();
                    set_text(app.passwords[layer], &app.settings.entries[entry].password);
                }
            }
        }
        STARTUP => {
            if let Some(error) = app.vault_error.clone() {
                app.log(&error);
                message(hwnd, "密码库提示", "现有密码库读取出错，原文件已保留，本次自动保存已停用。可在“密码库…”中保留备份后重建。", MB_OK | MB_ICONWARNING);
            } else if app.vault_path != app.base.join("passwords.json") {
                app.log(&format!(
                    "程序目录不可写，密码库保存到：{}",
                    app.vault_path.display()
                ));
            }
        }
        _ => (),
    }
    if MAIN_THEME_PENDING.with(|pending| pending.replace(false)) {
        app.refresh_theme(app.theme.mode);
    }
    MAIN_HANDLING.with(|handling| handling.set(false));
    0
}

pub fn run() -> Result<()> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
        let com = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let result = (|| -> Result<()> {
            let common = INITCOMMONCONTROLSEX {
                dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_LISTVIEW_CLASSES | ICC_PROGRESS_CLASS,
            };
            if InitCommonControlsEx(&common) == 0 {
                return Err(std::io::Error::last_os_error()).context("初始化 Win32 控件");
            }
            let instance = GetModuleHandleW(null());
            for (name, procedure) in [
                (
                    CLASS,
                    Some(window_proc as unsafe extern "system" fn(_, _, _, _) -> _),
                ),
                (
                    DIALOG_CLASS,
                    Some(dialog_proc as unsafe extern "system" fn(_, _, _, _) -> _),
                ),
            ] {
                let class_name = wide(name);
                let class = WNDCLASSW {
                    style: CS_HREDRAW | CS_VREDRAW,
                    lpfnWndProc: procedure,
                    hInstance: instance,
                    hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                    hIcon: LoadIconW(null_mut(), IDI_APPLICATION),
                    hbrBackground: null_mut(),
                    lpszClassName: class_name.as_ptr(),
                    ..zeroed()
                };
                if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                    return Err(std::io::Error::last_os_error()).context("注册 Win32 窗口");
                }
            }
            let mut work: RECT = zeroed();
            if SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut work as *mut _ as _, 0) == 0 {
                work.right = GetSystemMetrics(SM_CXSCREEN);
                work.bottom = GetSystemMetrics(SM_CYSCREEN);
            }
            let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
            let mut frame: RECT = zeroed();
            AdjustWindowRectEx(&mut frame, style, 0, WS_EX_CONTROLPARENT);
            let dpi_scale = GetDpiForSystem().max(96) as f64 / 96.0;
            let scale = fit_scale(
                work.right - work.left,
                work.bottom - work.top,
                dpi_scale,
                frame.right - frame.left,
                frame.bottom - frame.top,
            );
            let base = std::env::current_exe()
                .context("定位程序路径")?
                .parent()
                .context("程序路径缺少父目录")?
                .to_owned();
            let mut app = Box::new(App::new(base, scale));
            let mut rect = RECT {
                left: 0,
                top: 0,
                right: app.px(CLIENT_WIDTH),
                bottom: app.px(CLIENT_HEIGHT),
            };
            AdjustWindowRectEx(&mut rect, style, 0, WS_EX_CONTROLPARENT);
            app.hwnd = CreateWindowExW(
                WS_EX_CONTROLPARENT,
                wide(CLASS).as_ptr(),
                wide("四层一键解压").as_ptr(),
                style,
                work.left + ((work.right - work.left) - (rect.right - rect.left)) / 2,
                work.top + ((work.bottom - work.top) - (rect.bottom - rect.top)) / 2,
                rect.right - rect.left,
                rect.bottom - rect.top,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if app.hwnd.is_null() {
                return Err(std::io::Error::last_os_error()).context("创建主窗口");
            }
            if let Err(error) = app.initialize() {
                DestroyWindow(app.hwnd);
                return Err(error);
            }
            SetWindowLongPtrW(app.hwnd, GWLP_USERDATA, &mut *app as *mut App as isize);
            if SetTimer(app.hwnd, 1, 50, None) == 0 {
                DestroyWindow(app.hwnd);
                bail!(
                    "创建界面事件计时器失败：{}",
                    std::io::Error::last_os_error()
                );
            }
            ShowWindow(app.hwnd, SW_SHOW);
            UpdateWindow(app.hwnd);
            PostMessageW(app.hwnd, STARTUP, 0, 0);
            let mut msg: MSG = zeroed();
            loop {
                let result = GetMessageW(&mut msg, null_mut(), 0, 0);
                if result == 0 {
                    break;
                }
                if result == -1 {
                    return Err(std::io::Error::last_os_error()).context("读取窗口消息");
                }
                if IsDialogMessageW(app.hwnd, &msg) == 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            Ok(())
        })();
        if com >= 0 {
            CoUninitialize();
        }
        result
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DialogKind {
    Vault,
    Ram,
}
struct DialogResult {
    settings: Settings,
    drive: Option<String>,
    logs: Vec<String>,
}
enum RamResult {
    Created(Result<String>),
    Released(Result<()>),
}
struct Dialog {
    hwnd: HWND,
    font: HFONT,
    theme: Rc<Theme>,
    scale: f64,
    kind: DialogKind,
    settings: Settings,
    path: PathBuf,
    list: HWND,
    name: HWND,
    password: HWND,
    show: HWND,
    order: Vec<usize>,
    selected: Option<usize>,
    size: HWND,
    letters: HWND,
    create: HWND,
    release: HWND,
    status: HWND,
    drive: Option<String>,
    worker: Option<JoinHandle<()>>,
    receiver: Option<Receiver<RamResult>>,
    pending: Option<RamResult>,
    close_pending: bool,
    closed: bool,
    logs: Vec<String>,
}
impl Dialog {
    fn control(
        &self,
        class: &str,
        caption: &str,
        style: u32,
        id: usize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> HWND {
        let px = |v: i32| (v as f64 * self.scale).round() as i32;
        unsafe {
            let hwnd = CreateWindowExW(
                0,
                wide(class).as_ptr(),
                wide(caption).as_ptr(),
                WS_CHILD
                    | WS_VISIBLE
                    | style
                    | if class == "EDIT" || class == "LISTBOX" {
                        WS_BORDER
                    } else {
                        0
                    },
                px(x),
                px(y),
                px(width),
                px(height),
                self.hwnd,
                id as HMENU,
                GetModuleHandleW(null()),
                null(),
            );
            SendMessageW(hwnd, WM_SETFONT, self.font as usize, 1);
            if class == "EDIT" {
                SendMessageW(
                    hwnd,
                    EM_SETMARGINS,
                    (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
                    (px(7) | (px(7) << 16)) as isize,
                );
            }
            hwnd
        }
    }
    fn label(&self, caption: &str, x: i32, y: i32, width: i32, height: i32) -> HWND {
        self.control("STATIC", caption, 0, 0, x, y, width, height)
    }
    fn heading(&self, caption: &str, x: i32, y: i32, width: i32, height: i32) -> HWND {
        let hwnd = self.label(caption, x, y, width, height);
        unsafe {
            SendMessageW(hwnd, WM_SETFONT, self.theme.section_font as usize, 1);
        }
        hwnd
    }
    fn muted(&self, caption: &str, x: i32, y: i32, width: i32, height: i32) -> HWND {
        let hwnd = self.label(caption, x, y, width, height);
        unsafe {
            SendMessageW(hwnd, WM_SETFONT, self.theme.small_font as usize, 1);
            SetPropW(hwnd, wide(MUTED_PROP).as_ptr(), 1 as HANDLE);
        }
        hwnd
    }
    fn button(&self, caption: &str, id: usize, x: i32, y: i32, width: i32, height: i32) -> HWND {
        self.control(
            "BUTTON",
            caption,
            WS_TABSTOP | BS_OWNERDRAW as u32,
            id,
            x,
            y,
            width,
            height,
        )
    }
    fn initialize(&mut self) {
        let theme = self.theme.clone();
        let surface = if self.kind == DialogKind::Vault {
            VAULT_SURFACE
        } else {
            RAM_SURFACE
        };
        unsafe {
            theme.attach(self.hwnd, surface);
        }
        if self.kind == DialogKind::Vault {
            let title = self.label("密码库", 24, 23, 632, 36);
            unsafe {
                SendMessageW(title, WM_SETFONT, theme.title_font as usize, 1);
            }
            self.muted(
                "统一管理各层的密码预设，选择密码项后即可编辑。",
                26,
                67,
                630,
                22,
            );
            self.heading("密码项", 44, 118, 172, 26);
            self.list = self.control(
                "LISTBOX",
                "",
                WS_TABSTOP | WS_VSCROLL | LBS_NOTIFY as u32 | LBS_NOINTEGRALHEIGHT as u32,
                301,
                44,
                156,
                172,
                280,
            );
            self.heading("编辑密码项", 272, 118, 364, 26);
            self.label("名称", 272, 156, 364, 22);
            self.name = self.control(
                "EDIT",
                "",
                WS_TABSTOP | ES_AUTOHSCROLL as u32,
                302,
                272,
                180,
                364,
                30,
            );
            self.label("密码", 272, 222, 364, 22);
            self.password = self.control(
                "EDIT",
                "",
                WS_TABSTOP | ES_AUTOHSCROLL as u32 | ES_PASSWORD as u32,
                303,
                272,
                246,
                364,
                30,
            );
            self.show = self.control(
                "BUTTON",
                "显示密码",
                WS_TABSTOP | BS_AUTOCHECKBOX as u32,
                304,
                272,
                286,
                180,
                24,
            );
            self.button("新增", 305, 272, 324, 104, 34);
            self.button("保存", 306, 388, 324, 116, 34);
            self.button("删除", 307, 516, 324, 120, 34);
            self.muted("明文保存 · 密码库位置", 272, 374, 364, 20);
            let path = self.control(
                "EDIT",
                &self.path.to_string_lossy(),
                ES_READONLY as u32 | ES_MULTILINE as u32,
                0,
                272,
                400,
                364,
                36,
            );
            unsafe {
                SendMessageW(path, WM_SETFONT, theme.small_font as usize, 1);
            }
            self.refresh_entries(None);
        } else {
            let title = self.label("RAM 盘", 24, 23, 512, 36);
            unsafe {
                SendMessageW(title, WM_SETFONT, theme.title_font as usize, 1);
            }
            self.muted("自动创建，退出时释放；也可在此手动管理。", 26, 67, 510, 22);
            self.heading("容量与盘符", 44, 118, 472, 26);
            self.label("大小（MB）", 44, 156, 230, 22);
            self.size = self.control(
                "EDIT",
                &self.settings.ram_disk_size_mb.to_string(),
                WS_TABSTOP | ES_NUMBER as u32 | ES_AUTOHSCROLL as u32,
                401,
                44,
                182,
                230,
                30,
            );
            self.label("盘符", 294, 156, 222, 22);
            self.letters = self.control(
                "COMBOBOX",
                "",
                WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
                402,
                294,
                182,
                222,
                200,
            );
            combo_add(self.letters, "自动");
            let drives = unsafe { GetLogicalDrives() };
            for byte in (b'D'..=b'Z').rev() {
                if drives & (1 << (byte - b'A')) == 0 {
                    combo_add(self.letters, &format!("{}:", byte as char));
                }
            }
            select(self.letters, 0);
            self.create = self.button("创建并挂载", 403, 44, 232, 156, 36);
            self.release = self.button("释放 RAM 盘", 404, 212, 232, 156, 36);
            self.button("关闭", 2, 380, 232, 136, 36);
            self.status = self.control("STATIC", "", 0, 0, 44, 284, 472, 40);
            self.button("打开 ImDisk 下载页…", 405, 44, 336, 180, 32);
            self.muted(
                "需安装 ImDisk Toolkit；创建时可能弹出 UAC。",
                238,
                334,
                278,
                40,
            );
            self.update_ram();
        }
        unsafe {
            theme.apply_controls(self.hwnd);
        }
    }
    fn refresh_entries(&mut self, selected: Option<usize>) {
        self.order = (0..self.settings.entries.len()).collect();
        self.order
            .sort_by_key(|&index| self.settings.entries[index].name.to_lowercase());
        unsafe {
            SendMessageW(self.list, LB_RESETCONTENT, 0, 0);
        }
        for &index in &self.order {
            unsafe {
                SendMessageW(
                    self.list,
                    LB_ADDSTRING,
                    0,
                    wide(&self.settings.entries[index].name).as_ptr() as isize,
                );
            }
        }
        self.selected = selected;
        if let Some(index) = selected {
            if let Some(row) = self.order.iter().position(|&entry| entry == index) {
                unsafe {
                    SendMessageW(self.list, LB_SETCURSEL, row, 0);
                }
            }
            set_text(self.name, &self.settings.entries[index].name);
            set_text(self.password, &self.settings.entries[index].password);
        } else {
            self.clear_editor();
        }
    }
    fn clear_editor(&mut self) {
        self.selected = None;
        unsafe {
            SendMessageW(self.list, LB_SETCURSEL, usize::MAX, 0);
            SetFocus(self.name);
        }
        set_text(self.name, "");
        set_text(self.password, "");
    }
    fn entry_selected(&mut self) {
        let row = unsafe { SendMessageW(self.list, LB_GETCURSEL, 0, 0) };
        if row < 0 {
            return;
        }
        if let Some(&index) = self.order.get(row as usize) {
            self.selected = Some(index);
            set_text(self.name, &self.settings.entries[index].name);
            set_text(self.password, &self.settings.entries[index].password);
        }
    }
    fn save_entry(&mut self) {
        let name = text(self.name).trim().to_owned();
        let password = text(self.password);
        if name.is_empty() || password.is_empty() {
            message(
                self.hwnd,
                "密码库",
                "请填写名称和密码。",
                MB_OK | MB_ICONWARNING,
            );
            return;
        }
        if self
            .settings
            .entries
            .iter()
            .enumerate()
            .any(|(index, entry)| {
                entry.name.to_lowercase() == name.to_lowercase() && self.selected != Some(index)
            })
        {
            message(
                self.hwnd,
                "密码库",
                "该名称已存在，请使用其他名称。",
                MB_OK | MB_ICONWARNING,
            );
            return;
        }
        let entry = PasswordEntry { name, password };
        let index = match self.selected {
            Some(index) => {
                self.settings.entries[index] = entry;
                index
            }
            None => {
                self.settings.entries.push(entry);
                self.settings.entries.len() - 1
            }
        };
        self.refresh_entries(Some(index));
    }
    fn delete_entry(&mut self) {
        let Some(index) = self.selected else {
            return;
        };
        if message(
            self.hwnd,
            "确认删除",
            &format!("删除密码项“{}”？", self.settings.entries[index].name),
            MB_YESNO | MB_ICONQUESTION,
        ) != IDYES
        {
            return;
        }
        self.settings.entries.remove(index);
        self.refresh_entries(None);
    }
    fn save_size(&mut self) -> bool {
        let size = text(self.size).parse::<u32>();
        if let Ok(size @ 128..=262144) = size {
            self.settings.ram_disk_size_mb = size;
            true
        } else {
            message(
                self.hwnd,
                "RAM 盘",
                "大小应为 128–262144 MB。",
                MB_OK | MB_ICONWARNING,
            );
            false
        }
    }
    fn update_ram(&self) {
        let busy = self.worker.is_some();
        unsafe {
            EnableWindow(self.create, (!busy && self.drive.is_none()) as i32);
            EnableWindow(self.release, (!busy && self.drive.is_some()) as i32);
            EnableWindow(self.size, (!busy && self.drive.is_none()) as i32);
            EnableWindow(self.letters, (!busy && self.drive.is_none()) as i32);
        }
        if !busy {
            set_text(
                self.status,
                &self
                    .drive
                    .as_ref()
                    .map(|d| format!("已挂载：{d}（退出程序时会自动释放）"))
                    .unwrap_or_else(|| "当前没有由本程序挂载的 RAM 盘。".into()),
            );
        }
    }
    fn start_ram(&mut self, release: bool) {
        if self.worker.is_some() {
            return;
        }
        if !release && !self.save_size() {
            return;
        }
        if platform::find_imdisk().is_none() {
            let body = format!("未找到 ImDisk（imdisk.exe）。请先安装 ImDisk Toolkit。\r\n{}\r\n\r\n是否打开官方下载页？", platform::IMDISK_DOWNLOAD_URL);
            if message(self.hwnd, "缺少 ImDisk", &body, MB_YESNO | MB_ICONERROR) == IDYES {
                let _ = platform::open_url(platform::IMDISK_DOWNLOAD_URL);
            }
            return;
        }
        let drive = self.drive.clone();
        if release {
            let Some(drive) = &drive else {
                return;
            };
            if message(
                self.hwnd,
                "RAM 盘",
                &format!("释放本程序创建的 {drive}？盘上内容会丢失。"),
                MB_YESNO | MB_ICONQUESTION,
            ) != IDYES
            {
                return;
            }
        } else if drive.is_some() {
            return;
        }
        let letter = if selection(self.letters) == 0 {
            None
        } else {
            text(self.letters).chars().next()
        };
        let size = self.settings.ram_disk_size_mb;
        let (sender, receiver) = mpsc::channel();
        match thread::Builder::new()
            .name("fourlayer-ram".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if release {
                        RamResult::Released(platform::release_ram_disk(drive.as_deref().unwrap()))
                    } else {
                        RamResult::Created(platform::create_ram_disk(size, letter))
                    }
                }))
                .unwrap_or_else(|_| {
                    if release {
                        RamResult::Released(Err(anyhow::anyhow!("RAM 盘工作线程异常")))
                    } else {
                        RamResult::Created(Err(anyhow::anyhow!("RAM 盘工作线程异常")))
                    }
                });
                let _ = sender.send(result);
            }) {
            Ok(worker) => {
                self.worker = Some(worker);
                self.receiver = Some(receiver);
                self.update_ram();
                set_text(
                    self.status,
                    if release {
                        "正在释放 RAM 盘…"
                    } else {
                        "正在创建 RAM 盘，如弹出 UAC 请允许…"
                    },
                );
            }
            Err(error) => {
                message(
                    self.hwnd,
                    "RAM 盘",
                    &error_details(&error.into()),
                    MB_OK | MB_ICONERROR,
                );
            }
        }
    }
    fn tick(&mut self) {
        if let Some(receiver) = &self.receiver {
            if let Ok(result) = receiver.try_recv() {
                self.pending = Some(result);
            }
        }
        if self.pending.is_none() || !self.worker.as_ref().is_some_and(JoinHandle::is_finished) {
            return;
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        self.receiver = None;
        let result = self.pending.take().unwrap();
        let error = match result {
            RamResult::Created(Ok(drive)) => {
                self.logs.push(format!("RAM 盘已创建：{drive}"));
                self.drive = Some(drive);
                None
            }
            RamResult::Released(Ok(())) => {
                self.logs.push(format!(
                    "RAM 盘已释放：{}",
                    self.drive.as_deref().unwrap_or("")
                ));
                self.drive = None;
                None
            }
            RamResult::Created(Err(error)) | RamResult::Released(Err(error)) => Some(error),
        };
        self.update_ram();
        if let Some(error) = error {
            let detail = error_details(&error);
            self.logs.push(detail.clone());
            set_text(self.status, &detail);
            message(self.hwnd, "RAM 盘操作失败", &detail, MB_OK | MB_ICONERROR);
        }
        if self.close_pending {
            self.closed = true;
        }
    }
    fn close(&mut self) {
        if self.worker.is_some() {
            self.close_pending = true;
            set_text(self.status, "正在等待 RAM 盘操作结束…");
            return;
        }
        if self.kind == DialogKind::Ram && !self.save_size() {
            return;
        }
        self.closed = true;
    }
    fn command(&mut self, id: usize, notification: u32) {
        match id {
            2 => self.close(),
            301 if notification == LBN_SELCHANGE => self.entry_selected(),
            304 => unsafe {
                SendMessageW(
                    self.password,
                    EM_SETPASSWORDCHAR,
                    if checked(self.show) { 0 } else { 0x25cf },
                    0,
                );
                InvalidateRect(self.password, null(), 1);
            },
            305 => self.clear_editor(),
            306 => self.save_entry(),
            307 => self.delete_entry(),
            403 => self.start_ram(false),
            404 => self.start_ram(true),
            405 => {
                if let Err(error) = platform::open_url(platform::IMDISK_DOWNLOAD_URL) {
                    message(
                        self.hwnd,
                        "ImDisk 下载",
                        &error_details(&error),
                        MB_OK | MB_ICONERROR,
                    );
                }
            }
            1 if self.kind == DialogKind::Vault => self.save_entry(),
            _ => (),
        }
    }
}
unsafe extern "system" fn dialog_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if matches!(msg, WM_SETTINGCHANGE | WM_SYSCOLORCHANGE | WM_THEMECHANGED) {
        DIALOG_THEME_PENDING.with(|pending| pending.set(true));
        PostMessageW(hwnd, REFRESH_THEME, 0, 0);
    }
    if let Some(result) = surface_message(hwnd, msg, wparam, lparam) {
        return result;
    }
    let dialog = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Dialog;
    if dialog.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    if !matches!(msg, WM_COMMAND | WM_TIMER | WM_CLOSE | REFRESH_THEME) {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    if DIALOG_HANDLING.with(|handling| handling.replace(true)) {
        return 0;
    }
    let dialog = &mut *dialog;
    match msg {
        WM_COMMAND => dialog.command(wparam & 0xffff, ((wparam >> 16) & 0xffff) as u32),
        REFRESH_THEME => {
            DIALOG_THEME_PENDING.with(|pending| pending.set(false));
            let next = Rc::new(Theme::with_mode(
                dialog.scale,
                dialog.theme.mode,
                Some(dialog.theme.fonts.clone()),
            ));
            let previous = std::mem::replace(&mut dialog.theme, next);
            dialog.theme.attach(
                hwnd,
                if dialog.kind == DialogKind::Vault {
                    VAULT_SURFACE
                } else {
                    RAM_SURFACE
                },
            );
            dialog.theme.apply_controls(hwnd);
            drop(previous);
        }
        WM_TIMER => dialog.tick(),
        WM_CLOSE => dialog.close(),
        _ => (),
    }
    let refresh_pending = DIALOG_THEME_PENDING.with(|pending| pending.get());
    DIALOG_HANDLING.with(|handling| handling.set(false));
    if refresh_pending {
        PostMessageW(hwnd, REFRESH_THEME, 0, 0);
    }
    0
}
fn show_dialog(app: &App, kind: DialogKind) -> Result<DialogResult> {
    unsafe {
        let mut dialog = Box::new(Dialog {
            hwnd: null_mut(),
            font: app.font,
            theme: Rc::new(Theme::with_mode(
                app.scale,
                app.theme.mode,
                Some(app.theme.fonts.clone()),
            )),
            scale: app.scale,
            kind,
            settings: app.settings.clone(),
            path: app.vault_path.clone(),
            list: null_mut(),
            name: null_mut(),
            password: null_mut(),
            show: null_mut(),
            order: vec![],
            selected: None,
            size: null_mut(),
            letters: null_mut(),
            create: null_mut(),
            release: null_mut(),
            status: null_mut(),
            drive: app.owned_drive.clone(),
            worker: None,
            receiver: None,
            pending: None,
            close_pending: false,
            closed: false,
            logs: vec![],
        });
        let (width, height, caption) = if kind == DialogKind::Vault {
            (680, 480, "密码库")
        } else {
            (560, 412, "RAM 盘")
        };
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: app.px(width),
            bottom: app.px(height),
        };
        AdjustWindowRectEx(
            &mut rect,
            style,
            0,
            WS_EX_DLGMODALFRAME | WS_EX_CONTROLPARENT,
        );
        let mut parent: RECT = zeroed();
        GetWindowRect(app.hwnd, &mut parent);
        dialog.hwnd = CreateWindowExW(
            WS_EX_DLGMODALFRAME | WS_EX_CONTROLPARENT,
            wide(DIALOG_CLASS).as_ptr(),
            wide(caption).as_ptr(),
            style,
            parent.left + (parent.right - parent.left - (rect.right - rect.left)) / 2,
            parent.top + (parent.bottom - parent.top - (rect.bottom - rect.top)) / 2,
            rect.right - rect.left,
            rect.bottom - rect.top,
            app.hwnd,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if dialog.hwnd.is_null() {
            return Err(std::io::Error::last_os_error()).context("创建设置窗口");
        }
        dialog.initialize();
        SetWindowLongPtrW(
            dialog.hwnd,
            GWLP_USERDATA,
            &mut *dialog as *mut Dialog as isize,
        );
        if SetTimer(dialog.hwnd, 1, 50, None) == 0 {
            DestroyWindow(dialog.hwnd);
            return Err(std::io::Error::last_os_error()).context("创建设置窗口计时器");
        }
        EnableWindow(app.hwnd, 0);
        ShowWindow(dialog.hwnd, SW_SHOW);
        SetForegroundWindow(dialog.hwnd);
        let mut msg: MSG = zeroed();
        let mut message_error = None;
        while !dialog.closed {
            let status = GetMessageW(&mut msg, null_mut(), 0, 0);
            if status <= 0 {
                if status == 0 {
                    PostQuitMessage(msg.wParam as i32);
                } else {
                    message_error = Some(std::io::Error::last_os_error());
                }
                break;
            }
            if IsDialogMessageW(dialog.hwnd, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        KillTimer(dialog.hwnd, 1);
        SetWindowLongPtrW(dialog.hwnd, GWLP_USERDATA, 0);
        DestroyWindow(dialog.hwnd);
        EnableWindow(app.hwnd, 1);
        SetForegroundWindow(app.hwnd);
        if let Some(worker) = dialog.worker.take() {
            let _ = worker.join();
        }
        if let Some(error) = message_error {
            return Err(error).context("读取设置窗口消息");
        }
        Ok(DialogResult {
            settings: dialog.settings,
            drive: dialog.drive,
            logs: dialog.logs,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_preference_uses_documented_light_fallback_and_explicit_choices() {
        assert_eq!(windows_mode_from_value(None), ThemeMode::Light);
        assert_eq!(windows_mode_from_value(Some(0)), ThemeMode::Dark);
        assert_eq!(windows_mode_from_value(Some(1)), ThemeMode::Light);
        assert_eq!(windows_mode_from_value(Some(42)), ThemeMode::Light);
        let system = Theme::new(1.0);
        assert_eq!(system.mode, ThemeMode::System);
        assert_eq!(system.effective_mode, windows_theme_mode());
        assert!(system.caption().contains("跟随 Windows"));
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let manual = Theme::with_mode(1.0, mode, Some(system.fonts.clone()));
            assert_eq!(manual.mode, mode);
            assert_eq!(manual.effective_mode, mode);
            assert_eq!(ThemeMode::from_command(mode.command_id()), Some(mode));
            assert!(manual.caption().contains("点击选择主题"));
        }
    }

    #[test]
    fn dwm_unsupported_attributes_fall_back_without_losing_other_requests() {
        let mut theme = Theme::with_mode(1.0, ThemeMode::Dark, None);
        theme.high_contrast = false;
        let mut requests = Vec::new();
        theme.request_appearance(|attribute, value| {
            requests.push((attribute, value));
            if matches!(
                attribute,
                DWMWA_WINDOW_CORNER_PREFERENCE | DWMWA_USE_IMMERSIVE_DARK_MODE
            ) {
                -1
            } else {
                0
            }
        });
        assert_eq!(
            requests,
            vec![
                (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND as u32),
                (DWMWA_USE_IMMERSIVE_DARK_MODE, 1),
                (DWMWA_CAPTION_COLOR, theme.colors.background),
                (DWMWA_TEXT_COLOR, theme.colors.text),
            ]
        );
        requests.clear();
        theme.request_appearance(|attribute, value| {
            requests.push((attribute, value));
            if attribute == DWMWA_TEXT_COLOR {
                -1
            } else {
                0
            }
        });
        assert_eq!(
            &requests[4..],
            &[
                (DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT),
                (DWMWA_TEXT_COLOR, DWMWA_COLOR_DEFAULT),
            ]
        );
        theme.high_contrast = true;
        requests.clear();
        theme.request_appearance(|attribute, value| {
            requests.push((attribute, value));
            0
        });
        assert_eq!(requests[1], (DWMWA_USE_IMMERSIVE_DARK_MODE, 0));
        assert_eq!(requests[2], (DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT));
        assert_eq!(requests[3], (DWMWA_TEXT_COLOR, DWMWA_COLOR_DEFAULT));
    }
    #[test]
    fn palettes_keep_text_readable_on_fields_cards_and_disabled_controls() {
        fn luminance(color: COLORREF) -> f64 {
            let channel = |shift: u32| {
                let value = ((color >> shift) & 255u32) as f64 / 255.0;
                if value <= 0.04045 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * channel(0) + 0.7152 * channel(8) + 0.0722 * channel(16)
        }
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let theme = Theme::with_mode(1.0, mode, None);
            if theme.high_contrast {
                continue;
            }
            for (foreground, background, minimum) in [
                (theme.colors.text, theme.colors.field, 4.5),
                (theme.colors.text, theme.colors.card, 4.5),
                (theme.colors.muted, theme.colors.card, 4.5),
                (theme.colors.on_primary, theme.colors.primary, 4.5),
                (theme.colors.disabled_text, theme.colors.disabled, 3.0),
            ] {
                let first = luminance(foreground);
                let second = luminance(background);
                assert!(
                    (first.max(second) + 0.05) / (first.min(second) + 0.05) >= minimum,
                    "{mode:?}: {foreground:06x} on {background:06x}"
                );
            }
        }
    }
    #[test]
    fn live_theme_roundtrip_preserves_native_controls_and_busy_state() {
        unsafe {
            let common = INITCOMMONCONTROLSEX {
                dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_LISTVIEW_CLASSES | ICC_PROGRESS_CLASS,
            };
            assert_ne!(InitCommonControlsEx(&common), 0);
            let name = wide(&format!(
                "FourLayerExtractor.ThemeTest.{}",
                uuid::Uuid::new_v4()
            ));
            let class = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: GetModuleHandleW(null()),
                lpszClassName: name.as_ptr(),
                ..zeroed()
            };
            assert_ne!(RegisterClassW(&class), 0);
            let mut app = Box::new(App::new(PathBuf::from(env!("CARGO_MANIFEST_DIR")), 1.0));
            app.settings = Settings::default();
            app.hwnd = CreateWindowExW(
                WS_EX_CONTROLPARENT,
                name.as_ptr(),
                wide("theme test").as_ptr(),
                WS_OVERLAPPED | WS_CLIPCHILDREN,
                0,
                0,
                CLIENT_WIDTH,
                CLIENT_HEIGHT,
                null_mut(),
                null_mut(),
                class.hInstance,
                null(),
            );
            assert!(!app.hwnd.is_null());
            app.initialize().unwrap();
            set_text(app.input, "D:\\输入😀.zip");
            set_text(app.output, "D:\\输出 文件");
            set_text(app.passwords[0], "保留密码😀");
            set_text(app.log_control, "保留日志\r\nsecond line");
            select(app.engines[0], 2);
            check(app.delete, true);
            app.inputs.push(PathBuf::from("D:/任务😀.zip"));
            app.pending_tasks();
            app.task_cell(0, 2, "保留任务输出😀");
            let mut selected: LVITEMW = zeroed();
            selected.stateMask = LVIS_SELECTED | LVIS_FOCUSED;
            selected.state = selected.stateMask;
            SendMessageW(
                app.tasks,
                LVM_SETITEMSTATE,
                0,
                &selected as *const _ as isize,
            );
            let handles = [
                app.input,
                app.output,
                app.passwords[0],
                app.engines[0],
                app.tasks,
                app.log_control,
            ];
            let font = app.font;
            app.set_busy(true);
            let toggle = GetDlgItem(app.hwnd, TOGGLE_THEME as i32);
            assert!(!app.mutable.contains(&toggle));
            for expected in [ThemeMode::Dark, ThemeMode::Light] {
                app.command(expected.command_id(), BN_CLICKED);
                assert_eq!(app.theme.mode, expected);
                assert_eq!(text(toggle), app.theme.caption());
                assert_ne!(IsWindowEnabled(toggle), 0);
                assert!(app.busy);
                assert_eq!(IsWindowEnabled(app.input), 0);
                assert_eq!(text(app.input), "D:\\输入😀.zip");
                assert_eq!(text(app.output), "D:\\输出 文件");
                assert_eq!(text(app.passwords[0]), "保留密码😀");
                assert_eq!(text(app.log_control), "保留日志\r\nsecond line");
                assert_eq!(selection(app.engines[0]), 2);
                assert!(checked(app.delete));
                assert_eq!(app.font, font);
                assert_eq!(SendMessageW(app.tasks, LVM_GETITEMCOUNT, 0, 0), 1);
                assert_eq!(
                    SendMessageW(
                        app.tasks,
                        LVM_GETITEMSTATE,
                        0,
                        (LVIS_SELECTED | LVIS_FOCUSED) as isize
                    ),
                    (LVIS_SELECTED | LVIS_FOCUSED) as isize
                );
                let mut task_text = [0u16; 64];
                let mut item: LVITEMW = zeroed();
                item.iSubItem = 2;
                item.pszText = task_text.as_mut_ptr();
                item.cchTextMax = task_text.len() as i32;
                let count =
                    SendMessageW(app.tasks, LVM_GETITEMTEXTW, 0, &mut item as *mut _ as isize)
                        as usize;
                assert_eq!(
                    String::from_utf16_lossy(&task_text[..count]),
                    "保留任务输出😀"
                );
                assert_eq!(app.rows.len(), 1);
                assert_eq!(
                    handles,
                    [
                        app.input,
                        app.output,
                        app.passwords[0],
                        app.engines[0],
                        app.tasks,
                        app.log_control
                    ]
                );
                let snapshot = theme_snapshot(app.hwnd).unwrap();
                assert!(Rc::ptr_eq(&snapshot, &app.theme));
            }
            app.command(THEME_SYSTEM, BN_CLICKED);
            assert_eq!(app.theme.mode, ThemeMode::System);
            assert_eq!(app.theme.effective_mode, windows_theme_mode());
            assert!(text(toggle).contains("跟随 Windows"));
            assert!(!app.theme_tooltip.is_null());
            let snapshot = theme_snapshot(app.hwnd).unwrap();
            let previous = Rc::downgrade(&snapshot);
            app.command(THEME_DARK, BN_CLICKED);
            assert!(previous.upgrade().is_some());
            assert_eq!(snapshot.font, app.theme.font);
            drop(snapshot);
            assert!(previous.upgrade().is_none());
            let hwnd = app.hwnd;
            drop(app);
            assert_eq!(IsWindow(hwnd), 0);
            assert_ne!(UnregisterClassW(name.as_ptr(), class.hInstance), 0);
        }
    }

    #[test]
    fn window_scale_fits_both_work_area_dimensions_without_upscaling() {
        for (width, height, dpi, frame_width, frame_height) in [
            (1920, 1032, 1.0, 16, 39),
            (1280, 720, 1.0, 16, 39),
            (1024, 768, 1.0, 16, 39),
            (1920, 1032, 1.5, 24, 58),
            (2560, 1400, 1.5, 24, 58),
        ] {
            let scale = fit_scale(width, height, dpi, frame_width, frame_height);
            assert!(scale > 0.0 && scale <= dpi);
            assert!((CLIENT_WIDTH as f64 * scale).round() as i32 + frame_width <= width - 31);
            assert!((CLIENT_HEIGHT as f64 * scale).round() as i32 + frame_height <= height - 31);
        }
        assert_eq!(fit_scale(1920, 1032, 1.0, 16, 39), 1.0);
        assert_eq!(fit_scale(2560, 1400, 1.5, 24, 58), 1.5);
    }
    #[test]
    fn theme_button_circle_stays_round_and_centers_its_glyph() {
        for bounds in [
            RECT {
                left: 10,
                top: 20,
                right: 50,
                bottom: 60,
            },
            RECT {
                left: 10,
                top: 20,
                right: 50,
                bottom: 56,
            },
            RECT {
                left: 10,
                top: 20,
                right: 47,
                bottom: 58,
            },
            RECT {
                left: 10,
                top: 20,
                right: 46,
                bottom: 57,
            },
        ] {
            let circle = theme_button_circle(bounds, 1);
            let width = circle.right - circle.left;
            let height = circle.bottom - circle.top;
            assert_eq!(width, height);
            assert!((circle.left + circle.right - bounds.left - bounds.right).abs() <= 1);
            assert!((circle.top + circle.bottom - bounds.top - bounds.bottom).abs() <= 1);
            let (x, y) = theme_button_center(circle);
            assert!((2 * x - circle.left - circle.right).abs() <= 1);
            assert!((2 * y - circle.top - circle.bottom).abs() <= 1);
        }
    }
    #[test]
    fn theme_button_minimum_preserves_header_anchors_and_icon_room() {
        for (width, height, dpi, frame_width, frame_height) in [
            (1280, 720, 1.0, 16, 39),
            (1024, 768, 1.0, 16, 39),
            (1280, 768, 1.0, 16, 39),
            (1920, 1032, 1.0, 16, 39),
            (1920, 1032, 1.5, 24, 58),
            (2560, 1400, 1.5, 24, 58),
        ] {
            let scale = fit_scale(width, height, dpi, frame_width, frame_height);
            let px = |value: i32| (value as f64 * scale).round() as i32;
            let original = [px(916), px(30), px(40), px(40)];
            let [x, y, side, height] = theme_button_bounds(original);
            assert_eq!(side, px(40).max(36));
            assert_eq!(height, side);
            assert_eq!(x + side, original[0] + original[2]);
            assert!((2 * y + side - 2 * original[1] - original[3]).abs() <= 1);
            let vault = [px(970), px(30), px(126), px(40)];
            assert_eq!(vault[0] - x - side, vault[0] - original[0] - original[2]);
            assert!(vault[0] > x + side);
            assert!((2 * y + side - 2 * vault[1] - vault[3]).abs() <= 1);
            for [left, top, w, h] in [
                [px(24), px(23), px(740), px(36)],
                [px(26), px(67), px(800), px(22)],
                vault,
            ] {
                assert!(x >= left + w || x + side <= left || y >= top + h || y + side <= top);
            }
            assert!(x >= 0 && y >= 0 && x + side <= px(CLIENT_WIDTH));
            assert!(y + side < px(MAIN_CARDS[0][1]));
            let center = side / 2;
            assert!((2 * center - side).abs() <= 1);
            assert!(center - px(10) >= 1);
            assert!(center + px(10) < side - 1);
        }
        assert_eq!(theme_button_bounds([916, 30, 40, 40]), [916, 30, 40, 40]);
        let scale = fit_scale(1280, 720, 1.0, 16, 39);
        assert_eq!(scale, 0.81125);
        let px = |value: i32| (value as f64 * scale).round() as i32;
        assert_eq!(
            theme_button_bounds([px(916), px(30), px(40), px(40)]),
            [739, 22, 36, 36]
        );
    }
    #[test]
    fn left_card_rows_stay_inside_its_card() {
        let [_, card_y, card_w, card_h] = MAIN_CARDS[0];
        let card_bottom = card_y + card_h;
        assert_eq!(CONTROL_H, 32);
        assert!(TEMP_LABEL_Y >= card_y + 16 && TEMP_LABEL_Y + 16 < TEMP_ROW_Y);
        assert!(TEMP_ROW_Y > FOLDER_BOX[1] + FOLDER_BOX[3]);
        assert!(TEMP_ROW_Y + CONTROL_H < RAM_ROW_Y);
        assert!(RAM_ROW_Y + CONTROL_H <= card_bottom - 16);
        assert!(250 + 220 <= 44 + card_w - 20);
    }
    #[test]
    fn folder_checkbox_stays_inside_its_card() {
        let [x, y, w, h] = FOLDER_BOX;
        let [card_x, card_y, card_w, card_h] = MAIN_CARDS[0];
        assert!(x >= card_x + 20 && y >= card_y && y + h <= card_y + card_h);
        assert_eq!(w, CARD_INNER_WIDTH);
        assert!(x + w <= card_x + card_w - 20);
        for &[other_x, other_y, other_w, other_h] in &MAIN_CARDS[1..] {
            assert!(x >= other_x + other_w || x + w <= other_x || y >= other_y + other_h || y + h <= other_y);
        }
    }
    #[test]
    fn section_cards_fit_their_clients_with_comfortable_gaps() {
        for (surface, width, height) in [
            (MAIN_SURFACE, CLIENT_WIDTH, CLIENT_HEIGHT),
            (VAULT_SURFACE, 680, 480),
            (RAM_SURFACE, 560, 412),
        ] {
            for (index, &[x, y, w, h]) in cards(surface).iter().enumerate() {
                assert!(x >= 24 && y >= 100 && x + w <= width - 24 && y + h <= height - 24);
                for &[other_x, other_y, other_w, other_h] in &cards(surface)[..index] {
                    assert!(
                        x >= other_x + other_w + 16
                            || other_x >= x + w + 16
                            || y >= other_y + other_h + 16
                            || other_y >= y + h + 16
                    );
                }
            }
        }
    }
    #[test]
    fn multi_select_preserves_unicode_paths() {
        let buffer = wide("D:\\压缩 文件\0一.enc\0二.mp4\0");
        assert_eq!(
            parse_selection(&buffer),
            vec![
                PathBuf::from("D:\\压缩 文件\\一.enc"),
                PathBuf::from("D:\\压缩 文件\\二.mp4")
            ]
        );
        assert_eq!(
            parse_selection(&wide("D:\\单个 enc.enc\0")),
            vec![PathBuf::from("D:\\单个 enc.enc")]
        );
    }
    #[test]
    fn diagnostics_preserve_error_chain_and_native_codes() {
        let error = anyhow::Error::new(std::io::Error::from_raw_os_error(5))
            .context("outer operation")
            .context("batch failed");
        let detail = error_details(&error);
        assert!(detail.contains("batch failed"));
        assert!(detail.contains("outer operation"));
        assert!(detail.contains("Win32=5"));
        assert!(detail.contains("0x00000005"));
    }
    #[test]
    fn diagnostics_redact_overlapping_and_unicode_secrets() {
        let text = redact(
            "run -pabc password=abc长密码 abc",
            &["abc".into(), "abc长密码".into()],
        );
        assert!(!text.contains("abc"));
        assert!(!text.contains("长密码"));
        assert_eq!(text.matches("[密码已省略]").count(), 3);
        assert_eq!(redact("hello", &[String::new()]), "hello");
    }
    #[test]
    fn export_is_utf8_with_bom_and_real_io_errors() {
        let path =
            std::env::temp_dir().join(format!("fourlayer-ui-export-{}.txt", uuid::Uuid::new_v4()));
        write_report(&path, "诊断日志\r\nWin32=5").unwrap();
        let bytes = fs::read(&path).unwrap();
        assert!(bytes.starts_with(&[0xef, 0xbb, 0xbf]));
        assert_eq!(
            std::str::from_utf8(&bytes[3..]).unwrap(),
            "诊断日志\r\nWin32=5"
        );
        fs::remove_file(&path).unwrap();
        let error = write_report(&path.join("missing"), "report").unwrap_err();
        assert!(error
            .chain()
            .any(|e| e.downcast_ref::<std::io::Error>().is_some()));
    }
}
