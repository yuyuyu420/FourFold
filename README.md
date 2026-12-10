<p align="center"><img src="docs/images/fourfold-logo.png" alt="FourFold" width="120"></p>

<h1 align="center">FourFold · 四层归档解压</h1>

<p align="center">把四层嵌套的加密归档一次点开：PEA / Paranoia → ZIP → ZIP → 7z</p>

<p align="center">
  <a href="https://github.com/yuyuyu420/FourLayerExtractor/releases/latest"><img alt="release" src="https://img.shields.io/github/v/release/yuyuyu420/FourLayerExtractor?label=release"></a>
  <img alt="platform" src="https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D4">
  <img alt="ui" src="https://img.shields.io/badge/UI-Flutter%203.50-02569B">
  <img alt="core" src="https://img.shields.io/badge/core-Rust-000000">
</p>

Windows 桌面工具，用于处理**四层连续嵌套、带加密**的归档：最外层是加密文件（AES-256 或 Blowfish-448-CTR），
里面是 PEA / Paranoia 归档，再套 ZIP、再套 ZIP，最后一层 7z。FourFold 把这些步骤合成一次任务：
逐层解密、逐层解压、失败即清理，结果按**第三层归档名**归档。

2.3.0 起界面用 **Flutter** 重写（macOS 质感的双栏布局、深浅色、8pt 栅格），
加密与解压管线沿用原有 **Rust** 实现，编译为 `fourlayer_native.dll` 通过 C ABI 调用，两边只交换 JSON。
2.4.0 起项目更名为 **FourFold**。

## 界面

<p><img src="docs/images/fourfold-light.png" alt="浅色主题主界面" width="49%"> <img src="docs/images/fourfold-dark.png" alt="深色主题主界面" width="49%"></p>

<p align="center"><img src="docs/images/fourfold-window.png" alt="实际运行窗口" width="80%"></p>

## 功能

- **四层一键**：一次选择多个最外层文件，逐层解密 + 解压，最多可配置 8 层。
- **加密文件**：`SSEFE` 容器，AES-256 / Blowfish-448-CTR，密钥链 Skein1024-HKDF → Argon2id(t=20, m=20480kB, p=4) → SHA3-512-HKDF，BLAKE3 校验 MAC。
- **解压引擎**：自动选择、PEA、7-Zip、Paranoia，逐层独立配置。
- **第三层命名**：结果写入以第三层归档名命名的目录；同名自动递增（`作品合集 (2)`）。
- **密码库**：兼容 PascalCase 的 `passwords.json`，支持条目增删改、逐层引用、备用密码。
- **并发与临时目录**：1–4 个任务并行，各任务隔离临时目录；可选 RAM 盘（ImDisk）。
- **性能**：Blowfish 走 16 线程 CTR 分片（8 MiB 切片）、`FILE_FLAG_SEQUENTIAL_SCAN`、预分配 `set_len`；1421 MiB 解密 1.16 s，7.83 GB 5.71 s。
- **失败即清理**：先写临时结果、校验通过再提交，失败清理不留垃圾。
- **日志导出**：UTF-8 日志，密码字段与正文中的密码自动打码。
- **层级自由组合**：8 个层位任意启用/排序，每层可选自动 / PEA / 7-Zip / Paranoia；自动模式先按 ZIP/7z 解、失败再试 PEA，`enc → PEA → ZIP → ZIP → 7z` 这类结构无需手工指定。
- **单文件分发**：发布物是一个自解压 exe（约 28 MB），双击即用，不需要安装目录。
- **单实例**：同一时间只允许一个实例在跑，再次双击不会重新解压，而是把已打开的窗口提到前台。
- **残留清理**：启动时清掉 `%TEMP%` 里旧版本的运行目录，退出后连空目录一起删。
- **可选缓存模式**：exe 旁放 `FourFold.ini` 写 `KeepRuntime=1`，运行包缓存在 `<数据目录>\runtime\<版本>` 并复用，冷启动省掉解压那一步。
- **U 盘模式**：exe 放在移动磁盘上时，配置自动存到 exe 同目录跟着盘走，不在宿主机留下密码库；本地固定磁盘仍用 `%LOCALAPPDATA%\FourFold`，也可用 `DataDir` 强制指定。
- **设置不再靠拷贝**：启动器通过 `FOURFOLD_DATA` 把数据目录交给应用，原生侧直接读写，强杀进程也不会丢这次会话的改动。
- **实时进度与速度**：进度条下方显示「已完成 / 总数 文件」与「已解密 1.4 GB · 96.0 MB/s」，速度取自解密写盘线程的真实字节，未解密时显示占位符。
- **开关化选项**：第三层归档名文件夹、删除最外层原文件、RAM 盘均为同一套开关交互，右侧跟随灰色状态说明。
- **深浅色**：跟随系统 / 浅色 / 深色三档，标题栏与内容区同步。
- **命令行**：`fourlayer-cli.exe` 复用同一管线，便于脚本化复现。

## 下载与安装

前往 [Releases](https://github.com/yuyuyu420/FourFold/releases/latest) 下载单个 `FourFold-<版本>.exe`：

1. 双击即可运行，无需解压、无需安装。
2. 运行文件默认只在系统临时目录短暂展开，关闭后自动删除；设置退出时写回 `%LOCALAPPDATA%\FourFold\passwords.json`。
3. 同一时间只允许一个实例：已经打开时再双击，只会把窗口提到前台。
4. 想跳过每次解压，可在 exe 同目录放 `FourFold.ini`，内容 `KeepRuntime=1`（缓存模式，磁盘常驻约 44 MB）。
5. 想把配置一起带走，把 exe 放到 U 盘即可：移动磁盘上配置自动存在 exe 旁边，拔盘换机器设置照旧。
6. 需要环境：Windows 10 1809+ / Windows 11 x64，无需 .NET、Python 或 Rust 运行时。

校验：发布页同时提供 `FourFold-<版本>-sha256.json`（exe 与源码包的 bytes / sha256）。

覆盖新版 exe 即可升级，密码库与设置从 `%LOCALAPPDATA%\FourFold\passwords.json` 自动带入，不会丢。

## 使用

1. 选择**待解压文件**（可多选）与**输出目录**、**临时目录**。
2. 在层列表中勾选要处理的层，为每层选择引擎并填密码（或点「密码库…」引用条目）。
3. 设置并发数与选项（含「按第三层归档名建文件夹」），点**开始解压**。
4. 任务卡片显示每层进度；完成后在输出目录看到以第三层归档名命名的文件夹。
5. 出问题点「导出日志…」，日志中的密码会被替换。

### 输出目录规则

`输出目录 / 第三层归档名 / …`。例如第三层是 `作品合集.zip`，结果落在 `输出目录\作品合集\`；
若该目录已存在则生成 `作品合集 (2)`，不覆盖既有结果。

### 命令行

密码通过标准输入 JSON 传入，不放进命令行参数：

```powershell
'{"password":"YOUR_PASSWORD"}' | .\fourlayer-cli.exe decrypt 'D:\input.enc' 'D:\output.zip'
'{"password":"YOUR_PASSWORD"}' | .\fourlayer-cli.exe extract 'D:\input.enc' 'D:\out' 'D:\temp' 2
```

## 构建

需要 Flutter 3.50+（Dart 3.14+）、Rust（`x86_64-pc-windows-gnullvm` 工具链脚本见下）、VS 2022 Build Tools。

```powershell
# 1) Rust 核心 → fourlayer_native.dll（同时产出 CLI 与旧 Win32 界面）
cd FourLayerExtractor.Native
.\tools\native-build.ps1

# 2) Flutter 界面
cd ..\FourFold
flutter pub get
flutter build windows --release

# 3) DLL 放到 exe 旁边
Copy-Item ..\FourLayerExtractor.Native\target\x86_64-pc-windows-gnullvm\release\fourlayer_native.dll `
          build\windows\x64\runner\Release\
```

测试：

```powershell
cd FourFold; flutter analyze; flutter test          # widget + 深浅色整页 golden
cd ../FourLayerExtractor.Native; cargo test          # 50 项：加密向量、管线、UI 布局
```

## 源码结构

```
FourFold/                    Flutter 应用
  lib/ffi/core.dart          dart:ffi 绑定（UTF-8 + fl_free）
  lib/state.dart             AppState：设置、任务、日志、120ms 轮询
  lib/theme.dart             调色板 / 字号 / 圆角 / 间距令牌
  lib/widgets.dart           卡片、按钮、输入框、复选框、开关、下拉、进度
  lib/pages/home.dart        双栏主界面（<900px 堆叠）
  lib/dialogs.dart           密码库、RAM 盘
  test/golden_home_test.dart 浅色/深色整页快照
  windows/runner/            窗口 1180×840、标题 FourFold、图标
FourLayerExtractor.Native/   Rust 核心
  src/crypto.rs              SSEFE 容器、KDF、CTR 分片解密
  src/pipeline.rs            分层管线、临时目录、失败清理
  src/ffi.rs                 C ABI（fl_init / fl_start / fl_poll …）
  src/picker.rs              COM IFileOpenDialog / IFileSaveDialog
  src/ui.rs                  旧 Win32 owner-draw 界面（≤2.2.2）
FourLayerExtractor/          C# 参考实现（Paranoia / PEA 密码推导）
docs/images/                 截图
```

## C ABI

| 函数 | 说明 |
| --- | --- |
| `fl_version()` | 版本字符串 |
| `fl_init(dir)` | 读 `passwords.json`，返回 `{settings, path, presets}` |
| `fl_settings_save(json)` | 保存设置，失败返回 `{error}` |
| `fl_pick(kind, initial, suggested)` | 原生文件 / 文件夹 / 保存对话框 |
| `fl_start(json)` | 启动批量任务，返回 job id |
| `fl_poll(id)` | 取事件队列 `{events, done, report}` |
| `fl_open_path(path)` | 资源管理器打开 |
| `fl_ram_create(mb)` / `fl_ram_release(drive)` | RAM 盘 |
| `fl_free(ptr)` | 释放返回字符串 |

字符串统一 UTF-8；DLL 调用在主 isolate，只有原生对话框走 `Isolate.run`，不阻塞 UI 线程。

## 设置文件

`passwords.json`（PascalCase）：`Entries / LastPasswords / LastPresetNames / LayerEngines / LayerEnabled / UseRamDisk / RamDiskSizeMb / TempPath / PeaZipForm / Parallelism / FolderPerArchive`。
查找顺序：exe 同目录 → `%LOCALAPPDATA%\FourLayerExtractor\passwords.json`。
明文保存，请自行保护；发布附件不含用户密码库。

## 变更记录

| 版本 | 内容 |
| --- | --- |
| **2.4.1** | 两个复选框改为开关；实时解密速度；修复「选择…」无法弹出文件对话框；深色标题栏；发布物改为单文件自解压 exe；版本 2.4.1+1 |
| 2.4.0 | 更名 FourFold；新 Logo 与图标；顶栏改用位图 Logo；版本 2.4.0+1 |
| 2.3.0 | Flutter 界面（双栏、深浅色、密码库、RAM 盘）；Rust 编译为 DLL 经 C ABI 调用；golden 测试 |
| 2.2.2 | Blowfish 解密提速（16 线程 CTR 分片、顺序扫描、预分配）；「按第三层归档名建文件夹」开关；修复导出日志误触发 |
| 2.2.1 | 层表与卡片排版修正，消除文字越界 |
| 2.2.0 | 多任务并行、日志打码、RAM 盘入口 |

完整说明见各版本的 release notes。

## 说明

- 加密容器格式（`SSEFE` v1）与 `passwords.json` 在 2.2.2 / 2.3.0 / 2.4.0 之间保持不变，可跨版本复用。
- 界面验收以 Windows 10/11 桌面为主，高 DPI 与高对比度模式覆盖有限。
