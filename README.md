# FourLayerExtractor

Windows 原生多层解压工具，适用于需要处理嵌套归档、加密文件和批量任务的用户。

项目采用 Rust 与 Win32 原生实现，提供图形界面和命令行入口，将多层解压、密码管理、并发任务、日志导出和主题外观整合在一个桌面工具中。

下载文件、校验清单和发行说明请前往本仓库的 **Releases** 页面。

## 项目介绍

FourLayerExtractor 用于处理最多八层的连续解压任务。每层都可以单独启用、选择解压引擎并指定密码来源，适合 ZIP、7z、PEA、Paranoia 以及加密文件的组合流程。

程序保留第三层目录命名、并发任务、同名输出处理、密码库格式和任务日志等既有行为，同时提供原生 Windows 桌面界面。

## 功能介绍

- **多层解压**：按层配置最多八层归档的处理流程。
- **多种解压引擎**：支持自动选择、PEA、7-Zip 和 Paranoia。
- **加密文件**：支持 Paranoia/S.S.E. 加密文件及 AES、Blowfish 等兼容算法。
- **第三层命名**：解压内容统一写入以第三层归档名称命名的目录。
- **重名处理**：自动为同名任务或目录生成递增名称，保留已有结果。
- **并发任务**：支持一至四个任务并行处理，并隔离各任务的临时文件。
- **密码库**：兼容 PascalCase 格式的 passwords.json，支持条目编辑、选择和备用密码。
- **Unicode 路径**：支持中文及其他 Unicode 文件名、路径和密码。
- **失败清理**：先写入待校验结果，验证成功后再提交；失败时清理临时内容。
- **日志导出**：导出 UTF-8 日志，并隐藏密码字段及日志中出现的密码内容。
- **主题外观**：提供“跟随 Windows / 浅色 / 深色”菜单，默认跟随 Windows。
- **DWM 标题栏**：主题变化同步更新内容区、标题栏和窗口圆角效果。
- **原生运行**：主程序无需预装 .NET、Python 或 Rust；解压引擎随运行程序提供。
- **命令行入口**：提供 fourlayer-cli.exe，便于脚本化解密和流程复现。
- **RAM 盘管理**：提供 ImDisk Toolkit 检查、创建和释放入口；实际使用需安装 ImDisk Toolkit。

密码库文件 passwords.json 使用本地明文格式，请妥善保护。发布附件不包含用户的密码库。

## 使用方法

### 图形界面

1. 打开本仓库的 **Releases** 页面，下载运行压缩包并解压。
2. 双击 FourLayerExtractor.exe 启动程序。
3. 选择一个或多个最外层文件、输出目录和中间临时目录。
4. 勾选要处理的层，为每层选择自动、PEA、7-Zip 或 Paranoia，并填写密码或选择密码库条目。
5. 设置并发任务数量后开始解压。
6. 完成后，到输出目录查看以第三层归档名称命名的结果文件夹。
7. 如需诊断问题，使用“导出日志…”保存日志；导出的日志会隐藏密码。

### 输出目录规则

结果写入“所选输出目录 / 第三层压缩包名称”对应的新文件夹。例如第三层归档名为“作品合集.zip”，程序会创建“作品合集”文件夹，并把后续层级的内容放入其中。遇到同名目录时会自动生成递增名称，例如“作品合集 (2)”。

### 命令行

密码通过标准输入 JSON 传入，不放在命令行参数中：

~~~powershell
'{"password":"YOUR_PASSWORD"}' | .\fourlayer-cli.exe decrypt 'D:\input.enc' 'D:\output.zip'
'{"password":"YOUR_PASSWORD"}' | .\fourlayer-cli.exe extract 'D:\input.enc' 'D:\out' 'D:\temp' 2
~~~

解密单个文件或复现后续解压流程可使用命令行入口；交互式多文件、多层任务请使用图形界面。

## 界面预览

### 主窗口

<p><img src="docs/images/main-light.png" alt="浅色主题下的 FourLayerExtractor 主窗口" width="49%"> <img src="docs/images/main-dark.png" alt="深色主题下的 FourLayerExtractor 主窗口" width="49%"></p>

浅色与深色主题可即时切换；默认跟随 Windows 外观设置。

### 主题菜单

![主题菜单截图，仅展示软件主窗口与主题选项](docs/images/theme-menu.png)

主题选项可在主窗口右上角打开。截图只保留软件主窗口和菜单，不包含窗口外的桌面或其他窗口。

### 密码库与 RAM 盘

<p><img src="docs/images/vault.png" alt="密码库窗口，显示条目管理界面" width="49%"> <img src="docs/images/ram-disk.png" alt="RAM 盘管理窗口" width="49%"></p>

界面验收以 Windows 桌面环境为主；Windows 10、全局高对比度及其他 DPI/缩放配置的实际桌面覆盖仍有限。

## 源码结构

源码包包含 Rust 原生工程、Win32 界面、加密实现、测试、C# 参考实现、合成样本和性能基准脚本。源码构建与测试说明见 Releases 中的源码包文档。
