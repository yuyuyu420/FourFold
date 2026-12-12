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

[下载](#-下载) · [界面与菜单](#-界面与菜单) · [功能](#-功能) · [使用](#-三步开始) · [构建](#-从源码构建) · [验证](#-验证与已知边界) · [文档](docs/README.md) · [许可](#-许可与第三方组件)

</div>

---

## 它解决什么

很多资源是**四层嵌套**的：最外层是加密文件（`.enc` / PEA / Paranoia），里面套 ZIP，ZIP 里再套 ZIP，最后一层是 7z。
手动处理要逐层猜格式、找密码、建目录、改名，一步错就前功尽弃。

FourFold 把这件事收敛成三步：**选文件 → 设层与密码 → 开始**。它自动识别每层引擎、按预设解密、逐层解开外包装；遇到完整内容时自动停止，保留每个分支的完整结果树。

```mermaid
flowchart LR
    A["外层 .enc / .pea"] --> B["第 1 层<br/>解密 / PEA"]
    B --> C["第 2 层<br/>ZIP"]
    C --> D["下一层外包装<br/>ZIP / 7z"]
    D --> E{"出现内容目录<br/>或普通内容？"}
    E -->|是| F["保留完整树<br/>按实际倒数第二层归档名建目录"]
    E -->|否且未达层数上限| D
    E -->|达到层数上限| F
```

> 当前版本 **2.4.6**（构建 2.4.6+7）· Windows 10 1809+ / Windows 11 x64 · 成品无需安装 Flutter、Rust、Python 或 .NET。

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
| <img src="docs/images/fourfold-window.png" alt="浅色主题" /> | <img src="docs/images/fourfold-dark.png" alt="深色主题" /> |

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
| **按倒数第二层归档名建文件夹** | 开启后按各分支实际层数取名（四层取第三层、六层取第五层、八层取第七层），保留所有已停止分支的完整结果树 |
| **临时目录** | 留空时跟随有效输出目录，适合大文件或多任务并行 |
| **使用 RAM 盘** | 依赖 ImDisk，可选；打开 **RAM 盘…** 面板管理 |

### 左栏 · 解压层设置

八行层位，每行三个控件：

| 列 | 可选值 |
| --- | --- |
| **启用层** | 第 1–8 层复选框，默认开启前四层、关闭后四层；启用层是处理上限，可提前停止 |
| **解压引擎** | **自动** / **PEA** / **7-Zip** / **Paranoia** |
| **密码 / 预设** | 手动输入（密文显示），或从下拉里选密码库预设 |

> 常见结构是 `enc → ZIP → ZIP → 7z` 或 `PEA → ZIP → ZIP → 7z`，四层全部保持「自动」即可。
> 层数是上限：只查看当前解压根目录的直属外包装，出现内容目录或普通内容即停止；游戏目录里的素材 ZIP 原样保留。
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
| [**FourFold-2.4.6.exe**](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.6/FourFold-2.4.6.exe) | 单文件 Windows x64 程序 |
| [FourFold-2.4.6-portable.zip](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.6/FourFold-2.4.6-portable.zip) | EXE + 便携默认配置 + 公开说明 |
| [FourFold-2.4.6-source.zip](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.6/FourFold-2.4.6-source.zip) | 已验收源码（逐字节不变） |
| [FourFold-2.4.6-sha256.json](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.6/FourFold-2.4.6-sha256.json) | 发布资产 SHA256 清单 |
| [FourFold-2.4.6-verification.json](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.6/FourFold-2.4.6-verification.json) | 公开计数、绑定摘要与范围说明 |
| [FourFold-2.4.6-evidence.zip](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.6/FourFold-2.4.6-evidence.zip) | 脱敏日志、数值遥测、当前 GUI 截图 |
| [RELEASE-NOTES-2.4.6.zh-CN.md](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.6/RELEASE-NOTES-2.4.6.zh-CN.md) | 本次发布说明 |

**EXE**：29,515,776 字节

SHA256：`008214070623a954974550dbae61994a123bf6c8772502adc55a03cc796407a0`

> 升级前先退出旧程序并备份自己的 `passwords.json`；保留原配置，再替换 EXE 即可。

---

## 🚀 三步开始

1. **选文件**：Ctrl / Shift 多选一个或多个外层文件（或拖入）。
2. **设层**：设置处理层数上限、引擎和密码；一般保持默认，出现内容树时会提前停止。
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
- 每个分支独立停止，**所有终止分支的完整结果树**进入目标目录；较浅结束的分支也会保留。继续解包的前层教程附件不进入终点。
- 只查看解压根目录的直属成员；出现任何真实子目录（含空目录），或归档与普通内容混放时停止。子目录里的归档作为内容保留。
- 只有直属受支持归档与固定教程附件混放时继续。附件名大小写不敏感，仅包含 解压教程.txt、解压说明.txt、解压密码.txt、密码.txt、readme.txt、readme.md。明确归档损坏或密码错误会报告失败。
- 归档内相对路径、名称和合法**空目录**保持原样；树内不自动改名。
- 多个终止归档保留各自分支目录；单分支直接放入目标目录。
- 外层目标目录碰撞按既有规则编号；内部路径冲突使任务**明确失败**并保留原内容。

---

## 🔧 从源码构建

需要 Windows x64、Flutter 3.50、Rust stable（`x86_64-pc-windows-gnullvm`）、LLVM-MinGW、VS C++ Build Tools 与 PowerShell 7。

```powershell
cd FourFold; flutter pub get; cd ..
pwsh -File portable/tools/build-release.ps1 -FlutterPath flutter -OutputDir dist/local-build
pwsh -File FourLayerExtractor.Native/tools/native-build.ps1 -CargoArgs @('test','--locked')
cd FourFold; flutter analyze; flutter test
```

完整环境、测试开关与产物说明见 [docs/BUILD.md](docs/BUILD.md)；架构与 C ABI 见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。
详细变化见 [更新日志](CHANGELOG.md) 与 [发布说明](docs/releases/RELEASE-NOTES-2.4.6.zh-CN.md)。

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

本次 2.4.6 使用独立冻结的完整第三层参考树，分别开启 4 层和 8 层；两次均实际止于第 3 层，完整路径、字节、SHA256、目录和空目录逐项匹配。

| 验证 | 开启 4 层 | 开启 8 层 |
| --- | ---: | ---: |
| 实际处理层数 | 3 | 3 |
| 第 4 层及以后解压事件 | 0 | 0 |
| 文件 | 22,805 | 22,805 |
| 总字节 | 16,647,864,767 | 16,647,864,767 |
| 归档内部目录 | 2,083 | 2,083 |
| 输出包装目录（另计） | 1 | 1 |
| 空目录 | 20 | 20 |
| 文件 / 字节 / 哈希 / 目录差异 | 0 | 0 |
| 处理耗时（秒） | 162.872852 | 150.899458 |

两次均保留 32 个内部归档（18 ZIP、11 RAR、3 个 7z）及 3 个 DOCX 的原路径和字节。输入 SHA256 保持一致，任务临时目录已清理。

原生 **136 通过、0 失败、3 项既有忽略**；portable **6 通过**；Flutter **60 通过、0 跳过**，包含 **10 项生产 DLL 桥接、2 项 golden**；analyze exit 0。真实 GUI 双选双任务、精确目录打开、Unicode 日志导出和清理通过；便携入口的旧缓存替换与热缓存复用均正常退出，16 个 payload 文件逐一匹配。

计时来自共享主机上的两次实际运行，使用正常 Windows 缓存，结束后的哈希计算不计入处理耗时。

旧 2.4.5 的 1,148 文件对照仅覆盖 32 个内部素材归档，遗漏了用户期望的游戏目录与 JPG；该历史对照不证明完整游戏输出正确。2.4.6 使用新的完整参考，旧版本与原记录保留。

- 完整逐路径清单与真实样本成员名称仅留本地；公开报告仅含总量、差异计数和来源摘要。
- 参考解密来自历史 C# ParanoiaV4，实现独立于 Rust 管线；归档恢复使用绑定 SHA256 的 7-Zip 及其 Windows 文件名映射。它不构成独立重写的密码学验证器。
- 比较覆盖文件路径、大小、内容哈希、目录及空目录；时间戳、ACL 和游戏运行行为另行判断。
- WorkBuddy DeepSeek 4.1 Flash 已实际查看生产窗口与深浅色 golden，完成前后对照及最终视觉审阅。辅助文字对比度最低 4.53:1，控件边框／轨道最低 3.02:1；图标和中文日志字形正常。文档三图来自本次生产运行窗口。
- 最终界面批次为 `terminal-246-b7-visual-02`。4/8 层大样本未在界面修复后重跑；28 项 Native／引擎输入及 DLL 与原样本运行版本逐字节一致，公开报告通过等价证明保留原始样本来源。
- 视觉审阅覆盖静态窗口；键盘遍历、屏幕阅读器、200% 文本缩放和对话框内容另行验收。

---

## 📄 许可与第三方组件

- 本项目代码以 **MIT** 许可发布，见 [LICENSE](LICENSE)。
- 随包分发 PeaZip 11.4.0（LGPL-3.0）与内置 7-Zip（LGPL-2.1-or-later + unRAR 限制），均以**独立进程**调用，不修改二进制。
- Rust / Dart / NuGet 依赖及各自许可、再分发检查清单见 [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)。
- LGPL-3.0、7-Zip（含 unRAR 限制）、Apache-2.0、BSD-3-Clause 的**许可全文**见 [licenses/](licenses/)。
- PeaZip / 7-Zip / Flutter / Windows 为各自所有者的商标，本项目与它们无隶属或背书关系；文档仅作兼容性说明。

---

## 版本

- **2.4.6**（2.4.6+7）：只解直属外包装，出现完整内容时停止，保留各深度终止分支及其原始目录树；层设置明确为处理上限。
- **2.4.5**（2.4.5+6，历史）：外层文件多选、逐任务目录打开与阶段进度/速度；其递归扫描素材归档的问题由 2.4.6 修复。
- **2.4.1**：选项改为开关；进度条下显示文件进度与实时解密速度；修复「选择…」无法弹出对话框；深色模式标题栏同步变暗。
- **2.4.0**：更名 FourFold，新增 Logo 与位图顶栏。
- **2.3.0**：Flutter 壳上线（双栏、深色模式、密码库、RAM 盘、golden 测试）。
- **2.2.2**：解密性能优化（16 线程 CTR 分片、顺序扫描、预分配）。

完整记录见 [CHANGELOG.md](CHANGELOG.md)。

<div align="center">

**[⬆ 回到顶部](#fourfold)** · [Releases](https://github.com/yuyuyu420/FourFold/releases) · [Issues](https://github.com/yuyuyu420/FourFold/issues)

</div>
