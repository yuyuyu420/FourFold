# FourFold · 四层归档解压（Flutter 壳 + Rust 核心）

FourFold 是一个 Windows 桌面工具：把一个 **四层嵌套** 的加密归档（PEA / Paranoia → ZIP → ZIP → 7z）
一次点开，自动按层解密、逐层解压，并把结果按第三层归档名归档。

界面自 2.3.0 起由 Win32 自绘改为 **Flutter 3.50**，加密与解压管线仍然是 Rust，
编译成 `fourlayer_native.dll` 通过 C ABI 调用；两边只交换 JSON。2.4.0 起应用更名为 **FourFold**。

## 目录

```
FourFold/
  assets/                Logo（1024 / 512 / 256 / 顶栏 128）
  lib/
    main.dart            应用入口、主题模式、窗口标题
    theme.dart           调色板 / 字号 / 圆角 / 间距令牌（浅色、深色）
    widgets.dart         自绘控件：卡片、按钮、输入框、复选框、开关、下拉、进度条
    state.dart           应用状态：设置、任务、日志、轮询、RAM 盘
    ffi/core.dart        dart:ffi 绑定（UTF-8 字符串、Isolate 中弹原生对话框）
    pages/home.dart      主界面（双栏，<900px 堆叠）
    dialogs.dart         密码库、RAM 盘两个面板
  test/
    golden_home_test.dart  浅色/深色整页快照（真人可看的渲染图）
  windows/runner/main.cpp  窗口 1180×840、标题 FourFold
FourLayerExtractor.Native/  Rust 核心（cdylib + rlib）
```

## 构建

```powershell
# 1) Rust 核心（输出 fourlayer_native.dll）
cd ..\FourLayerExtractor.Native
.\tools\native-build.ps1

# 2) Flutter 应用
cd ..\FourFold
flutter build windows --release

# 3) 把 DLL 放到 exe 旁边
Copy-Item ..\FourLayerExtractor.Native\target\x86_64-pc-windows-gnullvm\release\fourlayer_native.dll `
          build\windows\x64\runner\Release\
```

## C ABI（`src/ffi.rs`）

| 函数 | 说明 |
| --- | --- |
| `fl_version() -> *mut u8` | 版本号字符串 |
| `fl_init(dir) -> *mut u8` | 读取 `passwords.json`，返回 `{settings, path, presets}` |
| `fl_settings_save(json) -> *mut u8` | 保存设置，成功返回 NULL，失败返回 `{error}` |
| `fl_pick(kind, initial, suggested)` | 原生文件/文件夹/保存对话框（COM IFileDialog） |
| `fl_start(json) -> u64` | 启动批量任务，返回 job id |
| `fl_poll(id) -> *mut u8` | 取出事件队列：`{events, done, report}` |
| `fl_open_path(path)` | 资源管理器打开 |
| `fl_ram_create(mb)` / `fl_ram_release(drive)` | RAM 盘 |
| `fl_free(ptr)` | 释放返回的字符串 |

字符串统一 UTF-8，Dart 侧用 `Pointer<Utf8>` 读写；所有 DLL 调用都在主 isolate，
只有原生对话框走 `Isolate.run`，避免阻塞 UI 线程。

## 设置文件

沿用 `passwords.json`（PascalCase 字段）。查找顺序：exe 同目录 → `%LOCALAPPDATA%\FourLayerExtractor\passwords.json`。
从 2.2.2 / 2.3.0 升级时把旧的 `passwords.json` 放到 exe 旁边即可。

## 测试

```powershell
flutter analyze
flutter test                      # widget + golden
flutter test --update-goldens     # 更新 test/goldens/*.png
```

## 版本

- 2.4.3 深色模式下 Windows 标题栏同步变暗（DWM 沉浸式深色，属性 20/19）
- 2.4.2 修复「选择…」无法弹出文件对话框（去掉 SetFileTypes、指定属主窗口、失败写日志）
- 2.4.1 选项改为开关；进度条下显示文件进度与实时解密速度
- 2.4.0 更名 FourFold + Logo + 顶栏改用位图 Logo
- 2.3.0 Flutter 壳上线（双栏、深色模式、密码库、RAM 盘、golden 测试）
- 2.2.2 解密性能（16 线程 CTR 分片、顺序扫描、预分配）
