<div align="center">

<img src="docs/images/fourfold-logo.png" width="112" alt="FourFold" />

# FourFold

**多层归档 · 一键解开 · 自动识别 Paranoia / PEA / ZIP / 7z**

把一个层层嵌套的加密归档，变成一次点击。

[![Release](https://img.shields.io/github/v/release/yuyuyu420/FourFold?style=flat-square&label=release&color=2f81f7)](https://github.com/yuyuyu420/FourFold/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/yuyuyu420/FourFold/total?style=flat-square&color=3fb950)](https://github.com/yuyuyu420/FourFold/releases)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011%20x64-0078D6?style=flat-square&logo=windows)](https://github.com/yuyuyu420/FourFold/releases/latest)
[![Flutter](https://img.shields.io/badge/UI-Flutter%203.50-02569B?style=flat-square&logo=flutter)](FourFold)
[![Rust](https://img.shields.io/badge/core-Rust-000000?style=flat-square&logo=rust)](FourLayerExtractor.Native)
[![Last commit](https://img.shields.io/github/last-commit/yuyuyu420/FourFold?style=flat-square&color=8b949e)](https://github.com/yuyuyu420/FourFold/commits/main)

[下载](#-下载) · [界面与菜单](#-界面与菜单) · [功能](#-功能) · [使用](#-三步开始) · [构建](#-从源码构建) · [验证](#-验证与已知边界)

</div>

---

## 它解决什么

很多资源是**四层嵌套**的：最外层是加密文件（`.enc` / PEA / Paranoia），里面套 ZIP，ZIP 里再套 ZIP，最后一层是 7z。
手动处理要逐层猜格式、找密码、建目录、改名，一步错就前功尽弃。

FourFold 把这件事收敛成三步：**选文件 → 设层与密码 → 开始**。它自动识别每层引擎、按预设解密、逐层解压，最后只发布**最内层**的干净结果树。

```mermaid
flowchart LR
    A["外层 .enc / .pea"] --> B["第 1 层<br/>解密 / PEA"]
    B --> C["第 2 层<br/>ZIP"]
    C --> D["第 3 层<br/>ZIP"]
    D --> E["第 4 层<br/>7z"]
    E --> F["输出<br/>按第 3 层归档名建目录"]
```

> 当前版本 **2.4.5**（构建 2.4.5+6）· Windows 10 1809+ / Windows 11 x64 · 成品无需安装 Flutter、Rust、Python 或 .NET。

---

## 界面与菜单

主界面是双栏布局：左边是**文件与目录**、**解压层设置**，右边是**运行设置**、**任务列表**、**运行日志**。窗口小于 900px 时自动堆叠。

<p align="center">
  <img src="docs/images/fourfold-window.png" width="860" alt="FourFold 主界面" />
</p>

<details>
<summary><b>浅色 / 深色主题截图</b></summary>

| 浅色 | 深色 |
| :---: | :---: |
| <img src="docs/images/fourfold-light.png" alt="浅色主题" /> | <img src="docs/images/fourfold-dark.png" alt="深色主题" /> |

</details>

### 顶栏

| 控件 | 说明 |
| --- | --- |
| **外观** ☀︎ | 下拉选择 **跟随系统 / 浅色 / 深色**，立即切换并记住 |
| **密码库…** 🔑 | 打开密码预设管理，统一维护各层可选密码 |

### 左栏 · 文件与目录

| 控件 | 说明 |
| --- | --- |
| **外层文件** | 支持 Ctrl / Shift **多选**，也可直接拖入；识别 `.enc` / `.zip` / `.7z` 等 |
| **解压到** | 输出目录；留空时**跟随输入文件所在目录**，可一键「同级」 |
| **按倒数第二层归档名建文件夹** | 开启后按实际层数取名（四层取第三层、六层取第五层、八层取第七层），只发布最后实际解压层的原始结果树 |
| **临时目录** | 留空时跟随有效输出目录，适合大文件或多任务并行 |
| **使用 RAM 盘** | 依赖 ImDisk，可选；打开 **RAM 盘…** 面板管理 |

### 左栏 · 解压层设置

八行层位，每行三个控件：

| 列 | 可选值 |
| --- | --- |
| **启用层** | 第 1–8 层复选框，默认开启前四层、关闭后四层 |
| **解压引擎** | **自动** / **PEA** / **7-Zip** / **Paranoia** |
| **密码 / 预设** | 手动输入（密文显示），或从下拉里选密码库预设 |

> 常见结构是 `enc → ZIP → ZIP → 7z` 或 `PEA → ZIP → ZIP → 7z`，四层全部保持「自动」即可。
> 默认密码顺序：`ikun → 爱坤 → 爱坤 → ikun`。

### 右栏 · 运行设置

| 控件 | 说明 |
| --- | --- |
| **成功后删除最外层原文件** | 默认关闭；开启后成功即删原 `.enc` |
| **同时解压** | 并行任务数 **1–4** |
| **开始解压** | 主操作按钮，运行中变为「正在解压…」 |
| 状态区 | 状态点、当前阶段、**阶段百分比**、进度条、文件进度、处理量、**实时速度** |

### 右栏 · 任务列表

每个任务显示：**状态**、**外层文件**、**最终输出目录**（可多个），以及每行的 **打开** 按钮，直接跳到精确结果路径。

### 右栏 · 运行日志

实时日志（等宽字体、可选中），右上角提供 **打开输出目录** 与 **导出日志…**。

### 两个面板

| 面板 | 功能 |
| --- | --- |
| **密码库** | 名称 / 密码预设的列表，支持新增、编辑、删除、保存；逐层设置里直接下拉引用 |
| **RAM 盘** | 输入大小（MB）→ **创建并挂载**；退出时自动释放，也可手动 **释放 RAM 盘** |

---

## 功能

| | 能力 | 说明 |
| --- | --- | --- |
| 🗂 | **最多 8 层嵌套** | 任意层级顺序，逐层启用；提前结束按实际层数处理 |
| 🔍 | **引擎自动识别** | PEA / Paranoia / ZIP / 7z，也可对单层强制指定 |
| 🔑 | **逐层密码 + 密码库** | 每层独立密码，支持预设与快捷下拉 |
| ⚡ | **批量与并行** | 多选外层文件，1–4 个任务同时跑 |
| 📁 | **倒数第二层归档名归位** | 输出目录按实际层级命名，内部相对路径 / 名称 / 空目录原样保留 |
| 🧠 | **RAM 盘加速** | 临时目录放到内存盘，减少磁盘往返 |
| 📊 | **分段进度与速度** | 解密 / 解压 / 扫描 / 发布分阶段显示百分比与 MB/s |
| 🧾 | **精确结果定位** | 任务列表直接给出最终输出目录并一键打开 |
| 🪵 | **可导出日志** | 每秒级日志、可复制、可保存为文件 |
| 🎨 | **浅色 / 深色 / 跟随系统** | Flutter 自绘控件，整页 golden 测试覆盖 |

---

## 📥 下载

| 文件 | 用途 |
| --- | --- |
| [**FourFold-2.4.5.exe**](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.5/FourFold-2.4.5.exe) | 单文件 Windows x64 程序 |
| [FourFold-2.4.5-portable.zip](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.5/FourFold-2.4.5-portable.zip) | EXE + 便携默认配置 + 公开说明 |
| [FourFold-2.4.5-source.zip](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.5/FourFold-2.4.5-source.zip) | 已验收源码（逐字节不变） |
| [FourFold-2.4.5-sha256.json](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.5/FourFold-2.4.5-sha256.json) | 发布资产 SHA256 清单 |
| [FourFold-2.4.5-verification.json](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.5/FourFold-2.4.5-verification.json) | 公开计数、绑定摘要与范围说明 |
| [FourFold-2.4.5-evidence.zip](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.5/FourFold-2.4.5-evidence.zip) | 脱敏日志、数值遥测、当前 GUI 截图 |
| [RELEASE-NOTES-2.4.5.zh-CN.md](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.5/RELEASE-NOTES-2.4.5.zh-CN.md) | 本次发布说明 |

**EXE**：29,514,752 字节

```text
SHA256  dca4552f42ea106bd802e9d66a217e9a5f341295d2d11ccebe1dad7719ab9a19
```

> 升级前先退出旧程序并备份自己的 `passwords.json`；保留原配置，再替换 EXE 即可。

---

## 🚀 三步开始

1. **选文件**：Ctrl / Shift 多选一个或多个外层文件（或拖入）。
2. **设层**：需要时调整层数、引擎、密码；一般保持默认即可。
3. **开始**：点击 **开始解压**，按阶段看百分比与速度；完成后在任务列表点 **打开**。

**默认行为**

- 前四层开启、八层位均为 **自动**，后四层关闭。
- 前四层密码预设：`ikun → 爱坤 → 爱坤 → ikun`。
- 输出留空 → 跟随输入目录；临时目录留空 → 跟随有效输出目录。
- 成功后删除原文件：**关闭**。
- 便携版由 `FourFold.ini` 指定 `DataDir=exe/portable`；`FOURFOLD_DATA` 可显式覆盖数据目录。

---

## 📦 输出结果规则

开启「按倒数第二层归档名建文件夹」后：

- 按**实际处理层数**取名：四层取第三层、六层取第五层、八层取第七层；提前结束按实际层数，仅一层时回退到该层归档名。
- **只有最后实际解压层的结果树**进入目标目录，前层附件不进入。
- 归档内相对路径、名称和合法**空目录**保持原样；树内不自动改名。
- 多个终止归档保留各自分支目录；单分支直接放入目标目录。
- 外层目标目录碰撞按既有规则编号；内部路径冲突使任务**明确失败**并保留原内容。

---

## 🔧 从源码构建

需要：Windows x64、Flutter/Dart（Dart 3.9+）、Rust stable、`x86_64-pc-windows-gnullvm`、LLVM-MinGW、
Visual Studio C++ Build Tools、PowerShell 7。

```powershell
# 1) 前端依赖
cd FourFold
flutter pub get
cd ..

# 2) 打包（生成 dist/local-build）
pwsh -File portable/tools/build-release.ps1 -FlutterPath flutter -OutputDir dist/local-build

# 3) Rust 核心测试
pwsh -File FourLayerExtractor.Native/tools/native-build.ps1 -CargoArgs @('test','--locked')

# 4) Flutter 分析与测试
cd FourFold
flutter analyze
flutter test
```

**生产 DLL 桥接测试**（opt-in）：设置 `FOURFOLD_NATIVE_BRIDGE_TEST=1`、`FOURFOLD_NATIVE_BRIDGE_ROOT` 指向新的 stage 根、
`FOURFOLD_DATA` 指向 `fixtures/native-settings-bridge`、`LOCALAPPDATA` 指向其 `local-appdata`；普通测试默认跳过。

详细变化见 [更新日志](CHANGELOG.md) 与 [发布说明](RELEASE-NOTES-2.4.5.zh-CN.md)。

### 目录结构

```
FourFold/                  Flutter 壳（页面、主题、控件、FFI 绑定、golden 测试）
FourLayerExtractor.Native/ Rust 核心（cdylib + CLI，C ABI 交换 JSON）
FourLayerExtractor/        C# 参考实现与 PeaZip 引擎
portable/                  便携启动器与发布脚本
e2e/                       端到端脚本与固定样本
docs/images/               README 截图
```

---

## ✅ 验证与已知边界

<details>
<summary><b>5129 样本实测与测试计数（点击展开）</b></summary>

当前构建在 5129 样本上只发布**第四层 32 个终止归档分支**的结果树，共 1,148 个文件；第三层原始树及前层附件不进入结果。

| 指标 | 结果 |
| --- | ---: |
| 样本 | 5129 |
| 第四层终止归档分支 | 32 |
| 输出文件数 | 1,148 |
| 输出总字节 | 100,677,286 |
| 结果目录数 | 104 |
| 总处理耗时 | 158.386006 秒 |
| 整理输出耗时 | 0.800000 秒 |
| 独立参考文件 / 字节 / 目录 | 1,148 / 100,677,286 / 104 |
| 缺失 / 多余文件、字节、哈希差异 | 0 / 0 / 0 / 0 |
| 缺失 / 多余目录 | 0 / 0 |
| 空目录参考 / 实际 / 缺失 / 多余 | 0 / 0 / 0 / 0 |

- 原生测试 **129 通过**、0 失败、3 忽略（9 suites）；Flutter **59 通过**、0 跳过（含 10 项生产 DLL 桥接）；`flutter analyze` 退出码 0。
- 命名按钮与动态层数回归覆盖 **1–8 层**、提前结束、仅一层回退；生产 DLL 另验证 6/8 层分别使用第 5/7 层归档名并保留原始树和空目录。
- 计时来自共享主机上的一次运行，使用普通 Windows 缓存；处理结束后的哈希计算不计入耗时。
- 逻辑进程家族 IO 速度与物理磁盘带宽分别计量。
- Windows 无法表示的原归档字符由 7-Zip 在解出时映射（如非法问号映射为下划线），一致性针对引擎实际落地的结果树。
- 完整逐路径清单与真实样本成员名称仅留本地；公开对照仅含文件/目录总量与差异计数。
- 本轮图像工具调用失败，当前截图未完成人工视觉审阅，改用布局 / overflow 数值断言与截图哈希作为替代证据。

</details>

---

## 版本

- **2.4.5**（2.4.5+6）：外层文件 Ctrl / Shift 多选并提交完整输入数组；每项任务显示并打开真实输出目录；补齐解密、解压、扫描与发布阶段进度/速度；倒数第二层归档名目录只发布最后实际解压层的原始树。
- **2.4.1**：选项改为开关；进度条下显示文件进度与实时解密速度；修复「选择…」无法弹出对话框；深色模式标题栏同步变暗。
- **2.4.0**：更名 FourFold，新增 Logo 与位图顶栏。
- **2.3.0**：Flutter 壳上线（双栏、深色模式、密码库、RAM 盘、golden 测试）。
- **2.2.2**：解密性能优化（16 线程 CTR 分片、顺序扫描、预分配）。

完整记录见 [CHANGELOG.md](CHANGELOG.md)。

<div align="center">

**[⬆ 回到顶部](#fourfold)** · [Releases](https://github.com/yuyuyu420/FourFold/releases) · [Issues](https://github.com/yuyuyu420/FourFold/issues)

</div>
