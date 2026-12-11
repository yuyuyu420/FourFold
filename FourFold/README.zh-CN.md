# FourFold · 四层归档解压（Flutter 壳 + Rust 核心）

FourFold 是一个 Windows 桌面工具：一键解开 PEA / Paranoia、ZIP、7z 等多层加密外包装。
启用层为上限，遇到内容目录提前停止；保留最终完整目录树和内部素材 ZIP，并按各分支实际倒数第二层归档名归档。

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

## 自动停止与输出目录规则（2.4.6+7）

启用层为处理上限，仍按启用顺序使用各层配置；只检查当前解压根目录的直属成员，不深入实际内容目录。遇到任意实际子目录（包括空目录），或归档与普通内容文件混合时，该分支停止，完整保留目录树及内部素材 ZIP、DOCX 等文件。只有根目录含受支持的候选归档，且其余文件全是包装说明附件时才继续；附件白名单为“解压教程.txt、解压说明.txt、解压密码.txt、密码.txt、readme.txt、readme.md”（不区分大小写）。MP4 须通过 ZIP/ZIP64 检测才作为候选；归档损坏或密码错误会明确失败。多个直属归档分支独立停止，浅层和深层的全部终止结果都会发布；仅继续解包的前层包装附件不进入最终结果。

开启“按倒数第二层归档名建文件夹”时，按实际处理层数选择名称：四层取第三层、六层取第五层、八层取第七层；提前结束按实际层数，仅一层用该层名。行内路径为“输出目录 / 倒数第二层归档名 / …”。目标内只发布最后实际解压层的原始结果树，保留相对路径、名称和显式空目录；多个终止归档保留已有分支目录，单分支直接放入。仅继续解包的前层包装附件不进入最终结果；停止分支的附件完整保留，只对外层目标目录的碰撞编号。文件相对路径、名称和显式空目录按解压结果保留；不收集继续解包的前层附件，不扁平化或改写停止分支的树内文件名。各分支按自身实际处理层数命名；同层若有多个归档分支，分别保留其现有的“归档名_解压结果”分支目录，避免不同归档中的同名路径互相合并。单个分支内部若有 Windows 无法同时表示的大小写等价目录或文件/目录路径冲突，该任务会失败并保留原输入。目标归档名文件夹已存在时，外层结果目录使用编号名避免覆盖。关闭该选项时，沿用直接输出模式。

## 测试

```powershell
flutter analyze
flutter test                      # widget + golden
flutter test --update-goldens     # 更新 test/goldens/*.png
```

## 版本

- 2.4.6（2.4.6+7）按直属外包装结构提前停止，启用层只作上限；内容目录及素材 ZIP 原样保留，多分支独立结束并完整发布。
- 历史 2.4.5（2.4.5+6）外层文件支持 Ctrl / Shift 多选并提交完整输入数组；每项任务显示并打开真实输出目录；补齐解密、解压、扫描和发布阶段的进度/速度；倒数第二层归档名目录仅发布最后实际解压层的原始树，按实际处理层数确定名称，保留相对路径与空目录，路径冲突不改名。
- 2.4.1 选项改为开关；进度条下显示文件进度与实时解密速度；修复「选择…」无法弹出文件对话框；深色模式标题栏同步变暗
- 2.4.0 更名 FourFold + Logo + 顶栏改用位图 Logo
- 2.3.0 Flutter 壳上线（双栏、深色模式、密码库、RAM 盘、golden 测试）
- 2.2.2 解密性能（16 线程 CTR 分片、顺序扫描、预分配）
