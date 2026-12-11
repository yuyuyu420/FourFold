# FourFold 2.4.5 发布说明

构建 2.4.5+6，验收批次 rawtree-final-5129-245-b6-20261212-04。发布结果由后续实际发布收据记录。

## 结果树与进度

启用按第三层归档名建目录时，只有最后实际层的结果树进入第三层归档名目录。多个终止归档保留现有分支目录，单分支直接放入目标目录；归档内相对路径、名称和合法空目录保持原样。只对外层目标目录的碰撞编号，内部同名冲突使任务明确失败并保留原内容。发布内容以最后实际解压层的结果树为准，前层附件不进入该结果。

解密按明文字节报告速度，解压按引擎实际进度和进程家族逻辑读写报告速度；扫描和整理按实际项数报告进度。
未知总量显示不定进度。测试桥接使用每个 stage 独立的 fixture root，旧失败证据原样保留。

## 本次样本和独立对照

| 指标 | 当前构建实际结果 |
| --- | ---: |
| 样本 | 5129 |
| 第四层终止归档分支 | 32 |
| 输出文件数 | 1,148 |
| 输出总字节 | 100,677,286 |
| 结果目录数 | 104 |
| 总处理耗时 | 145.904675 秒 |
| 整理输出耗时 | 0.800000 秒 |
| 独立完整参考文件/字节/目录 | 1,148 / 100,677,286 / 104 |
| 缺失/多余文件、字节与哈希差异 | 0 / 0 / 0 / 0 |
| 缺失/多余目录 | 0 / 0 |
| 空目录参考/实际/缺失/多余 | 0 / 0 / 0 / 0 |


原生测试 125 通过、0 失败、3 忽略（9 suites）；Flutter 59 通过、0 跳过，包含 10 项生产 DLL 桥接；analyze 退出码 0。单任务和多任务布局收据均已绑定本构建。GUI 启动方式为 isolated-extracted-runtime，主 GUI 为隔离 runtime，DLL 一致、输入保留、逐任务精确路径打开及 scratch 清理均通过。独立便携入口两次启动通过：旧缓存替换、热缓存复用、16 个 payload 成员逐一匹配，运行 DLL 一致且两次正常退出。本轮图像工具实际调用失败，当前截图未完成视觉审阅；采用当前单任务/多任务布局与 overflow 数值断言及截图哈希的替代证据，未声称实际视觉审阅。

## 验证范围和限制

- 计时来自本次 5129 样本的一次运行，使用普通 Windows 缓存，处理结束后的哈希计算不计入耗时。
- 逻辑进程家族 IO 速度与物理磁盘带宽分别计量；当前阶段百分比和整批任务完成数分别显示。
- 主 GUI 使用当前 EXE 中精确 payload 解出的隔离 runtime；独立便携启动器另行完成旧缓存替换与热缓存复用两次真实启动。
- 完整逐路径清单和真实样本成员名称仅留本地；公开对照仅含文件/目录总量和差异计数。
- Independent from the Rust pipeline: ManagedBench decrypt uses its existing legacy C# FourLayerExtractor.dll ParanoiaV4 implementation; this is not a separately reimplemented cryptographic oracle.
- Archive restoration uses the SHA256-bound historical 7-Zip engine, with its Windows filename behavior. One ZIP member containing invalid Windows question marks is materialized with underscores; both raw and filesystem names are preserved internally.
- The reference includes only the 32 fourth-layer archive branches. Earlier-layer files, tutorial attachments, and three ordinary DOCX ZIP containers are excluded.
- No ZIP/ZIP64 comment or offset repair was needed for this input; original independently decrypted archives were accepted by 7-Zip.
- The file comparison proves byte length and SHA256 equality, path equality, full directory equality and empty-directory equality. Timestamps, ACLs and application behavior are outside this comparison.

公开源码由当前已验收 audit package 派生；产品和测试成员保持原字节，原根 README 保存为 BUILD-SNAPSHOT.md。
SHA256 清单提供六项资产的校验值；本地 delivery-sha256.json 另含清单自身在内的七项资产。
