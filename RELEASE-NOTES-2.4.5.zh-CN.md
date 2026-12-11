# FourFold 2.4.5 发布说明

构建 2.4.5+6，验收批次 penultimate-final-5129-245-b6-20261212-05。发布结果由后续实际发布收据记录。

## 倒数第二层命名、按钮与结果树

启用“按倒数第二层归档名建文件夹”后，按实际处理的倒数第二层归档名命名结果目录；四层为第三层、六层为第五层、八层为第七层；提前结束按实际层数，仅处理一层时回退到该层归档名。只有最后实际解压层的结果树进入该目录。多个终止归档保留现有分支目录，单分支直接放入目标目录；归档内相对路径、名称和合法空目录保持原样。外层目标目录碰撞按既有规则编号；分支包装目录保留既有名称和编号。归档结果树内部不自动改名，内部路径冲突使任务明确失败并保留原内容。发布内容以最后实际解压层的结果树为准，前层附件不进入该结果。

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
| 总处理耗时 | 158.386006 秒 |
| 整理输出耗时 | 0.800000 秒 |
| 独立完整参考文件/字节/目录 | 1,148 / 100,677,286 / 104 |
| 缺失/多余文件、字节与哈希差异 | 0 / 0 / 0 / 0 |
| 缺失/多余目录 | 0 / 0 |
| 空目录参考/实际/缺失/多余 | 0 / 0 / 0 / 0 |


原生测试 129 通过、0 失败、3 忽略（9 suites）；Flutter 59 通过、0 跳过，包含 10 项生产 DLL 桥接；analyze 退出码 0。命名按钮与动态层数回归覆盖实际处理1–8层、提前结束及仅一层回退；生产DLL另验证6/8层分别使用第5/7层归档名并保留原始树和空目录。单任务和多任务布局收据均已绑定本构建。GUI 启动方式为 isolated-extracted-runtime，主 GUI 为隔离 runtime，DLL 一致、输入保留、逐任务精确路径打开及 scratch 清理均通过。独立便携入口两次启动通过：旧缓存替换、热缓存复用、16 个 payload 成员逐一匹配，运行 DLL 一致且两次正常退出。本轮图像工具实际调用失败，当前截图未完成视觉审阅；采用当前单任务/多任务布局与 overflow 数值断言及截图哈希的替代证据，未声称实际视觉审阅。

## 验证范围和限制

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

公开源码由当前已验收 audit package 派生；产品和测试成员保持原字节，原根 README 保存为 BUILD-SNAPSHOT.md。
SHA256 清单提供六项资产的校验值；本地 delivery-sha256.json 另含清单自身在内的七项资产。
