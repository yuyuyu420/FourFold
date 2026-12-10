<p align="center"><img src="docs/images/fourfold-logo.png" alt="FourFold" width="112"></p>

<h1 align="center">FourFold · 多层归档一键解压</h1>

<p align="center">Windows 桌面工具：逐层解密、逐层解压，把最终内容和附带文件整理到一个结果目录。</p>

<p align="center">
  <a href="https://github.com/yuyuyu420/FourFold/releases/tag/v2.4.5"><img alt="release" src="https://img.shields.io/github/v/release/yuyuyu420/FourFold?label=release"></a>
  <img alt="platform" src="https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D4">
  <img alt="UI" src="https://img.shields.io/badge/UI-Flutter-02569B">
  <img alt="core" src="https://img.shields.io/badge/core-Rust-000000">
</p>

FourFold 将常见的 PEA / Paranoia → ZIP → ZIP → 7z 流程合成一次任务，最多可配置八层，每层独立选择引擎与密码。界面采用 Flutter，解密、解压和文件整理由 Rust 核心处理；运行成品无需安装 Flutter、Rust、Python 或 .NET。

当前版本为 **2.4.5（构建 2.4.5+6，原版本覆盖更新）**。本次恢复外层文件 Ctrl / Shift 多选和完整批量提交，修复同版本运行缓存复用旧程序及重复输出目录，增加逐任务结果路径，并让解密、解压、扫描和整理都有对应的阶段进度与速度。完整记录见 [更新日志](CHANGELOG.md) 和 [2.4.5 发布说明](RELEASE-NOTES-2.4.5.zh-CN.md)。

## 下载

| 文件 | 用途 |
| --- | --- |
| [FourFold-2.4.5.exe](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.5/FourFold-2.4.5.exe) | 单文件程序，直接运行 |
| [FourFold-2.4.5-portable.zip](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.5/FourFold-2.4.5-portable.zip) | EXE、便携配置、默认预设、说明和公开验证报告 |
| [FourFold-2.4.5-source.zip](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.5/FourFold-2.4.5-source.zip) | 已验收产品/测试源码、依赖锁、引擎与合成夹具，附校准文档 |
| [FourFold-2.4.5-sha256.json](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.5/FourFold-2.4.5-sha256.json) | 所有发布资产的字节数和 SHA256（清单自身除外） |
| [FourFold-2.4.5-verification.json](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.5/FourFold-2.4.5-verification.json) | 构建摘要、测试计数、样本结果及验证范围 |
| [FourFold-2.4.5-evidence.zip](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.5/FourFold-2.4.5-evidence.zip) | 公开测试日志、遥测、布局记录与示例截图 |

运行环境：Windows 10 1809+ / Windows 11 x64。升级时先退出旧程序，备份自己的 `passwords.json`，再替换 EXE。已有便携目录中的密码库继续使用自己的版本，ZIP 内的 `passwords.json` 是默认预设。

本次 r3 EXE（构建 `2.4.5+6`，29,507,072 字节）的 SHA256：

~~~text
b0db2c27ad0057899e5dd91a2e85801546fce4c55bd7850e569573b2fed515d7
~~~

可用 PowerShell 检查：

~~~powershell
Get-FileHash .\FourFold-2.4.5.exe -Algorithm SHA256
~~~

## 界面与进度

<p><img src="docs/images/fourfold-light.png" alt="浅色主题，解压阶段百分比与读写速度的测试场景" width="49%"> <img src="docs/images/fourfold-dark.png" alt="深色主题，解压阶段百分比与读写速度的测试场景" width="49%"></p>

图中为合成测试场景，示例数值用于展示布局。任务运行时显示实际测量值，真实双文件 GUI 的验证结果见下方“实测与验证”。

| 阶段 | 进度依据 | 速度 |
| --- | --- | --- |
| 解密 | 已输出明文字节 / 已知明文总量 | 明文字节/秒 |
| 解压 | 7-Zip 实际百分比；其他引擎按可用信息显示 | 引擎进程家族逻辑读取、写入字节/秒 |
| 扫描 | 已扫描项；总量未知时显示不定进度 | 项/秒 |
| 整理输出 | 实际校验与放置步骤的已完成项 / 总项数 | 项/秒 |

**百分比表示当前阶段**。后续嵌套归档在处理中逐步发现，因此阶段进度与“已完成任务 / 总任务数”分别显示。未知总量显示“计算中”和不定进度；重试开始新的阶段计量。逻辑 IO 统计与物理磁盘带宽是不同指标。

## 开始使用

1. 点击“外层文件”的“选择…”，用 Ctrl / Shift 一次选择多个文件，界面显示所选数量；取消重选保留原列表。按需要选择输出和临时目录。输出留空时跟随输入所在目录，临时目录留空时跟随有效输出目录。
2. 勾选需要的层，为每层选择 Auto、PEA、7-Zip 或 Paranoia，再填写密码或引用密码库。
3. 设置并发数和“按第三层归档名建文件夹”等选项，点击“开始解压”。
4. 运行区域显示当前任务、层、阶段、百分比和速度。完成后，在每项任务的“最终输出目录”下打开该任务的实际路径。
5. 排查问题时点击“导出日志…”。失败日志和手动导出使用同一诊断格式，对已知密码进行脱敏。

默认开启前四层，八个层位的引擎均为 Auto；前四层密码顺序为 `ikun → 爱坤 → 爱坤 → ikun`。后四层默认关闭，输出和临时路径留空，“成功后删除原文件”默认关闭。手动引擎、显式空密码、自定义预设和额外启用层均可配置。

### 输出目录规则

勾选第三层归档名目录时，最终内容和前层教程等附带文件统一收进该目录。例如第三层归档名是 `作品合集.zip`：

~~~text
输出目录/
└─ 作品合集/
   ├─ 最终文件.txt
   ├─ 教程.txt
   └─ 归档真实子目录/
      └─ 内容.txt
~~~

保留归档真实子目录和合法空目录；已有同名结果使用编号处理，例如 `作品合集 (2)`。每项任务保存自己的结果路径，任务上的打开按钮使用该精确路径。关闭第三层目录选项时，内容直接整理到输出目录。

### 便携配置与启动缓存

便携 ZIP 附带：

~~~ini
DataDir=portable
KeepRuntime=1
~~~

在目录可写时，配置与运行缓存存于 EXE 同目录。缓存标记同时检查版本与内嵌运行包内容，同版本覆盖 EXE 后也会刷新旧运行包。单独下载 EXE、未附带 INI 时，固定磁盘默认使用 `%LOCALAPPDATA%\FourFold`，可写移动磁盘默认使用 EXE 同目录。`FOURFOLD_DATA` 可显式指定数据目录。配置直接读写所选目录中的 `passwords.json`。

密码库以 JSON 保存，升级时保留自己的文件。RAM 盘为可选功能，依赖已安装的 ImDisk。

## 2.4.5 实测与验证

本节数据绑定构建批次 `multiselect-245-b6-r3-20261211`（`2.4.5+6`，r3），构建、原生测试、Flutter 测试、实样本和原始源码快照收据均指向同一 EXE、DLL 与源码指纹。样本为 `12-2-4919.mp4.enc`，以下为该 r3 DLL 的一次标准 harness 测量：

| 指标 | 最终结果 |
| --- | ---: |
| 总处理耗时 | **43.7070511 秒** |
| 整理输出耗时（日志） | **11.2 秒** |
| 输出文件 | **15,330** |
| 输出字节 | **2,210,447,950** |
| 结果目录内目录数 | **223** |
| 文件路径及 SHA256 | 全部一致，缺失 / 多余 / 变更均为 0 |
| 顶层结果目录 | 仅 `12-1-4919` |

与历史单目录记录 55.1758012 秒、整理 22.8 秒相比，总耗时约减少 **20.8%**，整理约减少 **50.9%**。本轮未重跑历史基线；采用普通 Windows 缓存，哈希计算位于处理计时之外，数据仅代表本次样本和环境。

- 原生：9 个测试 suite，122 通过、0 失败、3 忽略。
- Flutter：59 通过、0 跳过，含全部 10 项生产 DLL 配置桥接及 golden 测试；analyze 无问题。
- 当前 r3 源码单任务/双任务数值布局检查通过，视口为 1164 × 801、浅色主题；布局收据与本轮构建指纹一致。
- 真实 GUI：从 r3 EXE 的精确 payload 解出隔离 runtime，核对新 PID 和所加载 DLL；原生选择器一次提交两个文件，两项四层合成任务均成功、失败 0。两个任务各自的精确目录打开、含两个输入的日志导出、原文件保留和 scratch 清理通过。
- 同版本缓存 helper：6/6 通过；仅版本标记的负对照使两项回归按预期失败。这是 helper 级验证。

本轮未执行便携启动器入口，完整启动流程尚未验收；EXE 中的精确 payload 与最终 DLL 已独立校验。r3 截图已留存并核对 SHA256，数值布局检查已通过；实际截图视觉审阅尚未完成，当前图像工具调用失败已记录。物理跨卷发布未实测，复制回退与回滚有回归覆盖。

## 源码与构建

~~~text
FourFold/                    Flutter 界面、状态、诊断和测试
FourLayerExtractor.Native/   Rust 核心、FFI、进度、解密与整理管线
portable/                    单文件启动器和打包脚本
FourLayerExtractor/          C# 参考实现与内置解压引擎
~~~

需要 Windows x64、Flutter/Dart（项目 SDK 下限 Dart 3.9）、Rust stable、`x86_64-pc-windows-gnullvm`、LLVM-MinGW、Visual Studio C++ Build Tools 和 PowerShell 7。构建入口：

~~~powershell
cd FourFold
flutter pub get
cd ..
pwsh -File portable/tools/build-release.ps1 -FlutterPath flutter -OutputDir dist/local-build
~~~

Rust 工具链位置由 `FOURLAYER_TOOLCHAIN_ROOT`、`FOURLAYER_LLVM_MINGW_BIN` 或脚本参数提供，详见 [原生构建脚本](FourLayerExtractor.Native/tools/native-build.ps1)。

公开 `FourFold-2.4.5-source.zip` 在 r3 已验收源码快照上刷新文档，含产品源码、测试、依赖锁、引擎和完整合成加密夹具；产品/测试源码与验收快照逐成员一致。包内根 README、更新日志、发布说明和图片使用校准文档，原构建说明保存在 `BUILD-SNAPSHOT.md`。公开源码包哈希见发布 SHA256 清单。依赖合成夹具的原生测试使用该源码快照；默认分支与 `v2.4.5` 标签的产品源码同步在发布时复核。

~~~powershell
pwsh -File FourLayerExtractor.Native/tools/native-build.ps1 -CargoArgs @('test','--locked')
cd FourFold
flutter analyze
flutter test
~~~

生产 DLL 配置桥接需显式启用并按 [测试文件](FourFold/test/native_settings_bridge_test.dart) 指定的隔离路径布置夹具；普通 `flutter test` 默认跳过这些 opt-in 用例。上述 59 项成绩来自启用生产桥接的 r3 验收。

完整变更见 [CHANGELOG.md](CHANGELOG.md)。
