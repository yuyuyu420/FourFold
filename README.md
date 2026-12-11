# FourFold · 多层归档一键解压

Windows 10 1809+ / Windows 11 x64 桌面工具，Flutter 界面与 Rust 核心协作处理最多八层归档。
当前版本 2.4.5（构建 2.4.5+6）。运行成品无需安装 Flutter、Rust、Python 或 .NET。

## 下载

| 文件 | 用途 |
| --- | --- |
| [FourFold-2.4.5.exe](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.5/FourFold-2.4.5.exe) | 单文件 Windows x64 程序 |
| [FourFold-2.4.5-portable.zip](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.5/FourFold-2.4.5-portable.zip) | EXE、便携默认配置与公开说明 |
| [FourFold-2.4.5-source.zip](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.5/FourFold-2.4.5-source.zip) | 已验收源码逐字节不变，刷新根文档 |
| [FourFold-2.4.5-sha256.json](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.5/FourFold-2.4.5-sha256.json) | 发布资产 SHA256，清单自身除外 |
| [FourFold-2.4.5-verification.json](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.5/FourFold-2.4.5-verification.json) | 仅公开计数、绑定摘要和范围说明 |
| [FourFold-2.4.5-evidence.zip](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.5/FourFold-2.4.5-evidence.zip) | 脱敏日志、数值遥测和当前合成 GUI 截图 |
| [RELEASE-NOTES-2.4.5.zh-CN.md](https://github.com/yuyuyu420/FourFold/releases/download/v2.4.5/RELEASE-NOTES-2.4.5.zh-CN.md) | 本次发布说明 |

EXE 为 29,514,752 字节，SHA256：

~~~text
dca4552f42ea106bd802e9d66a217e9a5f341295d2d11ccebe1dad7719ab9a19
~~~

升级前退出旧程序并备份自己的 passwords.json；保留自己的配置，再替换 EXE。

## 使用和默认配置

1. 用 Ctrl / Shift 选择一个或多个外层文件，设置需要的层、引擎与密码预设。
2. 输出留空时跟随输入目录，临时目录留空时跟随有效输出目录。
3. 点击开始，按当前阶段查看百分比与速度；完成后从每项任务的最终输出目录打开精确路径。

默认开启前四层，八个层位均选 Auto，后四层默认关闭；前四层默认密码顺序为 ikun → 爱坤 → 爱坤 → ikun。
成功后删除原文件默认关闭。便携 ZIP 内 FourFold.ini 指定 DataDir=exe/portable 并保留运行缓存；
已有配置持续使用自己的版本。FOURFOLD_DATA 可显式指定数据目录，RAM 盘为依赖 ImDisk 的可选功能。

## 输出结果规则

启用“按倒数第二层归档名建文件夹”后，按实际处理的倒数第二层归档名命名结果目录；四层为第三层、六层为第五层、八层为第七层；提前结束按实际层数，仅处理一层时回退到该层归档名。只有最后实际解压层的结果树进入该目录。多个终止归档保留现有分支目录，单分支直接放入目标目录；归档内相对路径、名称和合法空目录保持原样。外层目标目录碰撞按既有规则编号；分支包装目录保留既有名称和编号。归档结果树内部不自动改名，内部路径冲突使任务明确失败并保留原内容。发布内容以最后实际解压层的结果树为准，前层附件不进入该结果。

## 当前构建验证

5129 当前实测只发布第四层 32 个终止归档分支的结果树，共 1,148 个文件；第三层原始树及前层附件不进入该结果。
Windows 文件系统无法表示的原归档字符由 7-Zip 在解出时映射；这里的名称与相对路径一致性针对引擎实际落地的结果树，
不声称原归档中的 Windows 非法名称逐码点相同。独立参考 provenance 已记录归档分支与实际落地树的来源绑定，完整清单仅留本地。

| 指标 | 当前构建实际结果 |
| --- | ---: |
| 样本 | 5129 |
| 第四层终止归档分支 | 32 |
| 输出文件数 | 1,148 |
| 输出总字节 | 100,677,286 |
| 结果目录数 | 104 |
| 总处理耗时 | 158.386006 秒 |
| 整理输出耗时 | 0.800000 秒 |
| 独立完整参考文件/字节/目录 | 1,148 / 100,677,286 / 104 |
| 缺失/多余文件、字节与哈希差异 | 0 / 0 / 0 / 0 |
| 缺失/多余目录 | 0 / 0 |
| 空目录参考/实际/缺失/多余 | 0 / 0 / 0 / 0 |


原生测试 129 通过、0 失败、3 忽略（9 suites）；Flutter 59 通过、0 跳过，包含 10 项生产 DLL 桥接；analyze 退出码 0。命名按钮与动态层数回归覆盖实际处理1–8层、提前结束及仅一层回退；生产DLL另验证6/8层分别使用第5/7层归档名并保留原始树和空目录。单任务和多任务布局收据均已绑定本构建。GUI 启动方式为 isolated-extracted-runtime，主 GUI 为隔离 runtime，DLL 一致、输入保留、逐任务精确路径打开及 scratch 清理均通过。独立便携入口两次启动通过：旧缓存替换、热缓存复用、16 个 payload 成员逐一匹配，运行 DLL 一致且两次正常退出。本轮图像工具实际调用失败，当前截图未完成视觉审阅；采用当前单任务/多任务布局与 overflow 数值断言及截图哈希的替代证据，未声称实际视觉审阅。

- 计时来自本次 5129 样本在共享主机上的一次运行，使用普通 Windows 缓存，同期有其他验收工作；处理结束后的哈希计算不计入耗时。
- 逻辑进程家族 IO 速度与物理磁盘带宽分别计量；当前阶段百分比和整批任务完成数分别显示。
- 主 GUI 使用当前 EXE 中精确 payload 解出的隔离 runtime；独立便携启动器另行完成旧缓存替换与热缓存复用两次真实启动。
- 完整逐路径清单和真实样本成员名称仅留本地；公开对照仅含文件/目录总量和差异计数。
- 补充桌面悬停截图未能完成指针定位；开关名称、Tooltip文本与交互由本轮Flutter控件测试和golden比较验证，未声称取得展开的Tooltip截图。
- Independent from the Rust pipeline: the existing ManagedBench uses the legacy C# ParanoiaV4 implementation; this is not a separately reimplemented cryptographic oracle.
- Archive restoration uses the SHA256-bound historical 7-Zip engine and its Windows filename mapping, including invalid question marks mapped to underscores.
- Reference covers only the 32 terminal fourth-layer branches. Earlier-layer files and attachments, including three ordinary DOCX ZIP containers, are excluded.
- The independent reference was frozen before this 05 run; decrypt/extract provenance is retained and current source/engine hashes were verified. No independent decrypt was rerun for 05.
- Comparison covers paths, byte lengths, SHA256, directories and empty directories. Timestamps, ACLs and application behavior are outside this comparison.

## 源码和构建

需要 Windows x64、Flutter/Dart（Dart 3.9+）、Rust stable、x86_64-pc-windows-gnullvm、LLVM-MinGW、
Visual Studio C++ Build Tools 和 PowerShell 7。先在 FourFold 下执行 flutter pub get，再从仓库根目录运行：

~~~powershell
pwsh -File portable/tools/build-release.ps1 -FlutterPath flutter -OutputDir dist/local-build
pwsh -File FourLayerExtractor.Native/tools/native-build.ps1 -CargoArgs @('test','--locked')
cd FourFold
flutter analyze
flutter test
~~~

生产 DLL 桥接显式设置 FOURFOLD_NATIVE_BRIDGE_TEST=1、FOURFOLD_NATIVE_BRIDGE_ROOT 为工作区 .task-artifacts 下的新 stage 根，
FOURFOLD_DATA 为其 fixtures/native-settings-bridge、LOCALAPPDATA 为其 local-appdata。普通测试默认跳过 opt-in 桥接。
公开源码包的产品/测试成员与已验收快照逐字节一致；根文档刷新，原构建 README 保存在 BUILD-SNAPSHOT.md。
详细变化见 [更新日志](CHANGELOG.md) 和 [发布说明](RELEASE-NOTES-2.4.5.zh-CN.md)。
