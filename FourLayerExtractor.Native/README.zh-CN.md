# FourLayerExtractor — Rust + Win32 原生版

适用 Windows 10/11 x64。主界面、任务编排、密码库和 Paranoia/S.S.E. `.enc` 解密由 Rust 实现，运行程序直接双击 `FourLayerExtractor.exe`，无需安装 .NET、Python 或 Rust。

## 深浅主题与 DWM

工作区顶部设有圆形外观按钮，可选“跟随 Windows / 浅色 / 深色”。按钮边界保持正圆，系统、浅色、深色图标均以圆心定位，并提供悬停与键盘焦点反馈。默认跟随 Windows 应用明暗设置，系统设置变化时自动同步；手动选择浅色或深色后维持该模式。即时更新主界面、输入框、下拉列表、任务表头、进度与密码库 / RAM 盘窗口的配色。解压过程中仍可选择外观，保留已填写内容、任务和日志。设置仅作用于当前运行，不修改 Windows 全局主题或密码库格式。

主窗口与应用对话框使用 Windows DWM 请求圆角及匹配的标题栏明暗；实际效果取决于 Windows 版本、窗口状态和系统策略。不支持的视觉属性自动回退为标准窗口外观，不影响解压。高对比度使用系统配色。

本次图形验收覆盖 Windows 11 单一桌面环境。Windows 10、系统全局高对比度及不同显示 DPI/缩放组合的实机验收仍有限；附带的几何检查覆盖部分窗口尺寸和缩放参数。

本次结合 `apple-design` 审查可读性、层级、控件状态和键盘焦点，保留 Windows 原生操作方式。运行包与源码包附带深浅主题截图、审查报告及验收结果。

## 界面更新

主界面采用浅色背景、白色分区卡片和蓝色主操作按钮；文件路径与八层配置位于左侧，任务列表与运行日志位于右侧。统一字体、留白、按钮状态和密码库 / RAM 盘对话框样式，窗口按桌面工作区缩放。保留原来的拖放输入、密码库、并发解压、日志导出和按倒数第二层归档名建文件夹的输出规则。

直接运行发布包中的 `FourLayerExtractor.exe` 即可，也可使用运行压缩包内的同名程序。解压引擎仍内嵌在 EXE 中。

## 使用

1. 选择一个或多个最外层文件、最终输出目录和中间临时目录。临时目录沿用原程序的限制，选择非系统盘路径。
2. 勾选启用层作为处理上限，最多8层；遇到内容目录提前停止，内部素材 ZIP 保留；每层可以指定自动、PEA、7-Zip 或 Paranoia，并填写密码或选择密码库条目。
3. 选择1–4个并发任务后开始解压。成功后删除原文件是可选项，仅在最终文件写入成功后执行。
4. 遇到问题使用“导出日志…”。导出使用 UTF-8 BOM，密码字段会隐藏；输入输出路径会保留。

### 2.4.6 自动停止与完整分支树

启用层为处理上限，仍按启用顺序使用各层配置；只检查当前解压根目录的直属成员，不深入实际内容目录。遇到任意实际子目录（包括空目录），或归档与普通内容文件混合时，该分支停止，完整保留目录树及内部素材 ZIP、DOCX 等文件。只有根目录含受支持的候选归档，且其余文件全是包装说明附件时才继续；附件白名单为“解压教程.txt、解压说明.txt、解压密码.txt、密码.txt、readme.txt、readme.md”（不区分大小写）。MP4 须通过 ZIP/ZIP64 检测才作为候选；归档损坏或密码错误会明确失败。多个直属归档分支独立停止，浅层和深层的全部终止结果都会发布；仅继续解包的前层包装附件不进入最终结果。

开启“按倒数第二层归档名建文件夹”时，按实际处理层数选择名称：四层取第三层、六层取第五层、八层取第七层；提前结束按实际层数，仅一层用该层名。行内路径为“输出目录 / 倒数第二层归档名 / …”。目标内只发布最后实际解压层的原始结果树，保留相对路径、名称和显式空目录；多个终止归档保留已有分支目录，单分支直接放入。仅继续解包的前层包装附件不进入最终结果；停止分支的附件完整保留，只对外层目标目录的碰撞编号。名称只去掉最后一个扩展名；只有外层目标目录重名时编号，分支内部路径冲突会使任务失败并保留原输入。

原来的 `passwords.json` 可复制到新程序旁边继续使用，沿用 C# 的 PascalCase JSON。密码库仍为明文文件。交付包中不包含用户的密码库。

## 原生实现范围

- `.enc`：SSEFE v3/v4、算法0 AES-256-CTR、算法6 Blowfish-448-CTR。
- 密码 Unicode 码点处理、HKDF-Skein1024、Argon2id v1.3、HKDF-SHA3-512、大端 CTR 计数器、BLAKE3 keyed MAC 保持原协议。
- 先写入独立待校验文件，校验成功后提交；错误密码、截断、MAC错误等失败路径清理待校验内容并保留已有结果。
- ZIP/ZIP64、7z、PEA 继续使用内置 PeaZip 11.4.0 / 7-Zip 原生工具。引擎已内嵌主程序，首次处理时释放到指定临时目录的引擎缓存。
- 支持视频前缀 MP4/ZIP、嵌套归档、并发同名输入隔离、密码库备用密码和失败清理。
- RAM 盘使用单独安装的 ImDisk Toolkit；程序保留检测、下载入口、创建和释放界面。此次测试没有实际挂载 RAM 盘。

## 命令行入口

`fourlayer-cli.exe` 是原生解密及端到端复现入口。密码从标准输入 JSON 读取，避免放入命令行。

```powershell
'{"password":"YOUR_PASSWORD"}' | .\fourlayer-cli.exe decrypt 'D:\input.enc' 'D:\output.zip'
'{"password":"YOUR_PASSWORD"}' | .\fourlayer-cli.exe extract 'D:\input.enc' 'D:\out' 'D:\temp' 2
```

CLI 输出 JSON 计时结果。`extract` 的首层使用 Paranoia，之后自动选择引擎；交互式多文件、多层配置请用主界面。`extract` 用于独立复现，每次结束会清理其独立临时目录中的引擎缓存。

## 源码构建

源码包保留以下相邻目录关系：

```text
FourLayerExtractor.Native/       Rust工程、Win32界面、enc实现、测试
FourLayerExtractor/              只读C#参考实现及vendor压缩工具包
  vendor/peazip_portable-11.4.0.WIN64.zip
e2e/native-migration/            C#参考入口、样本生成器、性能脚本
e2e/src/                        小型PEA/ZIP/7z合成样本
e2e/enc-sharing/artifacts/       合成enc兼容样本
```

依赖 Rust 的 `x86_64-pc-windows-gnullvm` 目标和 LLVM-MinGW。可使用工作区已缓存工具链；在其他机器上安装 Rust 与 LLVM-MinGW 后：

```powershell
rustup target add x86_64-pc-windows-gnullvm
$env:FOURLAYER_LLVM_MINGW_BIN = 'D:\tools\llvm-mingw\bin'
& .\FourLayerExtractor.Native\tools\native-build.ps1 -CargoArgs @('build','--release','--locked')
```

也可用 `-ToolchainRoot 'D:\path\to\toolchain'` 指定当前工作区格式的工具链缓存根目录。缓存布局含 `cargo/bin/cargo.exe`、`rustup/` 和 `llvm-mingw*/bin/`。脚本仅设置当前进程的环境，不修改系统 PATH。

默认目标与静态运行库参数保存在 `.cargo/config.toml`。构建结果位于 `FourLayerExtractor.Native/target/x86_64-pc-windows-gnullvm/release/`。对比所用工具链版本记录在交付报告中。

## 复现测试和五轮性能对比

需要 .NET 8 SDK、Python 3（标准库即可）、PowerShell 7，以及上面的 Rust/LLVM-MinGW 工具链。以下命令从源码包根目录执行；先生成大样本，再运行全套测试。源码包使用生成器复建大样本，避免重复附带约160MiB的随机测试数据。

```powershell
# 准备 C# 参考程序与基准入口
 dotnet publish .\FourLayerExtractor\FourLayerExtractor.csproj -c Release -o .\dist\csharp-baseline
 dotnet build .\e2e\native-migration\ManagedBench.csproj -c Release
 dotnet .\e2e\native-migration\bin\Release\net8.0-windows\win-x64\ManagedBench.dll generate .\e2e\native-migration\fixtures

# 编译原生程序并准备基准脚本需要的目录
 & .\FourLayerExtractor.Native\tools\native-build.ps1 -CargoArgs @('build','--release','--locked')
 New-Item -ItemType Directory -Force .\dist\native
 Copy-Item .\FourLayerExtractor.Native\target\x86_64-pc-windows-gnullvm\release\FourLayerExtractor.exe .\dist\native\
 Copy-Item .\FourLayerExtractor.Native\target\x86_64-pc-windows-gnullvm\release\fourlayer-cli.exe .\dist\native\

# 全部测试，含依赖合成样本和C#参考的可选差分用例
 & .\FourLayerExtractor.Native\tools\native-build.ps1 -CargoArgs @('test','--release','--locked','--','--include-ignored','--test-threads=1')
 python .\e2e\native-migration\ui_acceptance.py .\dist\native\FourLayerExtractor.exe
 python .\e2e\native-migration\benchmark.py --rounds 5 --mode all
 python .\e2e\native-migration\summarize.py .\e2e\native-migration\results\RUN_TIMESTAMP\benchmark.json
```

GUI验收需要交互式 Windows 桌面，会启动隔离副本并自动操作该副本。基准结果逐轮写入新目录，记录原始计时、进程树内存采样、程序哈希、负载哈希。运行时应避免同时编译或进行重负载任务。

## 第三方组件

PeaZip 11.4.0 portable 的原始许可证随其内嵌包提供：https://github.com/peazip/PeaZip/releases/tag/11.4.0 。Rust依赖的版本固定在 `Cargo.lock`；参考C#项目保留原来的NuGet依赖。请保留第三方组件附带的许可文本。
