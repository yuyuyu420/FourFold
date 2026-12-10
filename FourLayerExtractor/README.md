# 四层一键解压（Windows x64）

## 下载运行

运行 [FourLayerExtractor.exe](dist/FourLayerExtractor.exe)。Windows x64 自包含单文件，内嵌 PeaZip、7-Zip 与 Paranoia 解密器，无需预装 Python、.NET、PeaZip 或 Paranoia。

1. 选择最外层文件与最终输出文件夹。
2. 在“中间临时目录”选择中间层存放位置，可指向另一块硬盘或已挂载的 RAM 盘；不能选 C 盘。
3. 每层密码可直接编辑，也可从下拉框选择密码库条目。
4. 点击“开始解压”。第四层内容写入输出文件夹。

## 外层格式

- `.pea` / PEA 内容：PeaZip 引擎。
- `.enc`：识别到 `SSEFE` 头时，用内置 Paranoia / S.S.E. v4 解密器处理（AES-256-CTR，Argon2id + HKDF-Skein1024 + HKDF-SHA3-512，BLAKE3 校验），解密出内部 ZIP 后继续后续层。
- 其他 `.enc`：先探测是否为 ZIP/7z 兼容归档，最后按 PEA 尝试。

Paranoia 解密使用**第一层密码**。若该文件设置了非 AES 算法（Pro 版的 Threefish / SHACAL-2 / Paranoia C4），当前会明确报算法不支持。

## RAM 盘

RAM 盘需要单独安装免费的 ImDisk Toolkit，主程序不内置 ImDisk 安装包。官方下载：https://sourceforge.net/projects/imdisk-toolkit/files/

点击“RAM 盘…”或使用自动创建 RAM 盘功能时，如果未检测到 `imdisk.exe`，会弹出错误提示并显示官方下载链接；选择“是”可在浏览器打开下载页。安装完成后回到程序重试即可。

- “RAM 盘…” 里可设置大小（MB）与盘符，手动创建/挂载，也可随时释放。
- 勾选“使用 RAM 盘存放中间文件”后，开始解压时自动创建 RAM 盘，中间层全部写入该盘。
- 程序自动创建的 RAM 盘在退出时删除；也可在“RAM 盘…”中手动释放。
- 创建/卸载需要管理员权限，会弹 UAC；未安装 ImDisk 或取消 UAC 时会明确提示。

## 性能相关

- 中间层的 `.mp4` 会在临时目录里直接把后缀改成 `.zip`（重命名，零拷贝）再解压；改名失败才回退为按内容直接解压。外层原始文件绝不改名。
- 中间层常见“MP4 外壳”：ZIP 追加在视频后面，中央目录偏移按 ZIP 自身起点算，7-Zip 直接打不开。程序会自动检测前缀并把嵌套的 ZIP 尾已切出来再解压（日志里显示“检测到 ZIP 前面有 N MB 视频数据”）。
- 第 4 层结果落到输出目录时，同卷内用重命名（近零成本），仅跨卷才真正复制。
- Paranoia 解密改为批量生成 AES 密钥流（AES-NI），40 MB 容器实测约 0.17 s（含 Argon2id）。
- ZIP/7z 层走 `7z.exe`，PEA 层走 PeaZip；`pea.exe` 是 PeaZip 内部后端（EXTRACT2DIR 一类参数），不是稳定 CLI，因此未替换。

## 临时文件

中间层与解压引擎写入所选临时目录下的隐藏文件夹 `.FourLayerExtractor-*`；下一层成功后清理上一层，流程结束或失败时清理剩余内容。程序被强制结束时可能残留，日志会显示路径。

引擎使用文件路径而非内存流，因此 RAM 盘上会实际存放中间文件，容量需大于各层解压后的大小。不勾选 RAM 盘时，中间层写入所选临时目录。

## 密码库

密码库是程序同目录的明文 `passwords.json`：可新增、修改、删除条目，关闭程序时记住四层当前密码，下次打开恢复。

删除软件文件夹（含该 JSON）即一并删除密码库，不在系统其他位置留副本。若程序放在无写入权限的目录（如 Program Files），会提示并改存到 `%LOCALAPPDATA%\FourLayerExtractor\passwords.json`。

## 导出日志

遇到报错后保持程序打开，点击“运行日志”右侧的“导出日志…”，选择保存位置，再把生成的 `FourLayerExtractor-log-日期-时间.txt` 发送给排查人员。

日志包含程序版本与构建标识、Windows/.NET 环境、输入输出路径、层设置、任务状态、带毫秒时间戳的运行记录、解压引擎输出、异常堆栈与 Windows 错误码。密码字段和密码库不导出，文件路径会保留。运行中和尚未解压时也可导出当前诊断信息；开始新任务会清空上一任务的运行记录。

## 常见报错

- **PeaZip 第一层需要密码**：PeaZip 11.4.0 解压时不接受命令行密码（实测 8 种写法：`-p密码`、`-p 密码`、放最前，全部无效；其中只有“目录在前”能走到密码框，其余返回 7 或静默无产出）。因此程序固定用 `-ext2simplei <目录> <归档>`，然后**自动把密码粘进它的密码框并回车**。日志里出现“已填写密码并回车：<窗口标题>”即表示生效。
- **自动填写失败**：程序先用 `WM_SETTEXT` 直写密码框，不行再用剪贴板 + `WM_PASTE`，然后回车；同一窗口重试三次仍不行才弹提示让你手动输入一次。全程不需要 PeaZip 在前台。
- **PeaZip 返回错误代码 7**：参数顺序反了（归档在前）。程序只用目录在前的形式，正常不会出现；若出现请把 `pea-debug.txt` 发回。
- **7-Zip 返回错误代码 2**：通常是密码不对，或这一层不是标准 ZIP/7z。
- **解压结果为空**：前一层产物不是预期的 ZIP，检查密码与层数。

## 构建

需要 .NET 8 SDK。依赖：BouncyCastle.Cryptography、Blake3、Konscious.Security.Cryptography.Argon2；PeaZip portable 包作为嵌入资源。

```sh
dotnet publish FourLayerExtractor.csproj -c Release -r win-x64 --self-contained true -p:PublishSingleFile=true -p:EnableCompressionInSingleFile=true -p:EnableWindowsTargeting=true -o dist
```

## 第三方组件

PeaZip 11.4.0 portable package：https://github.com/peazip/PeaZip/releases/tag/11.4.0 ，原始包与许可文本在 vendor 目录。
