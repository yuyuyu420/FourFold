# FourFold 2.4.6 外包装停止修复实现计划

> 面向执行代理：按 briefs 中的单项契约实现；使用 subagent-driven-development，规格与代码质量均需独立审查。无需等待用户再次确认。

目标：发布保留最终游戏树的2.4.6+7新版本。
架构：归档发现仅当前根直属成员；终止分支集合累计所有叶子。FFI schema与设置键不变。
技术栈：Rust stable-gnullvm、Flutter/Dart、PowerShell7、现有Python/C#参考。
规格：docs/superpowers/specs/2026-12-12-archive-wrapper-stop-design.md

全局约束：不改用户配置；不删除输入；不重装工具链；所有旧run/发布保留；2.4.6+7新增release v2.4.6；远端写必须最终验收后执行；密码不进日志。

审查重点：游戏子目录内ZIP不可处理；根目录有真正内容即停止；混深分支不遗漏；损坏外包装须失败不伪成功；包装附件不能导致空终止分支发布或污染结果。

### 任务1：发现与终止（core-stop246）
文件：FourLayerExtractor.Native/src/pipeline.rs；tests/pipeline_cases.rs。
- [ ] 先新增复现完整内容目录+JPG+嵌套ZIP仍继续的失败测试及浅/深混分支遗漏测试，记录红灯。
- [ ] 最小实现直属成员/固定附件白名单发现、停止原因日志、终止叶集合累计；两种folder路径保持合同。
- [ ] 调整旧夹具中明确与新合同冲突部分，保留其余内容/cleanup/rollback/Unicode断言及记录理由。
- [ ] 运行定向新用例、完整pipeline_cases及原生完整测试；保存before/diff/log/报告。不commit。

### 任务2：新版本和产品说明（version-ui246）
文件：Native和portable Cargo.toml/lock、portable/src/main.rs版本测试、FourFold/pubspec.yaml/state.dart/native桥接期望、home.dart及相关widget/golden、三个子README。根发布文档最终由Lead生成。
- [ ] 同步2.4.6+7；不要误改第三方pubspec.lock中2.4.3依赖版本。
- [ ] 保留倒数第二层开关名，解释启用层为上限、只解直属外包装、完整内容自动停止；不新增开关/设置键。
- [ ] 测试生产版本期望与说明；真实golden更新后再比较、analyze；主build前不跑opt-in桥接。
- [ ] 保存精确diff/before/after/报告。不commit。

### 任务3：正确独立参考（reference246）
文件：仅 .task-artifacts/fourfold-terminal-246/reference/，读取既有独立第三层树和原来源。
- [ ] 在当前fix输出出现前，重算冻结第三层完整路径/bytes/SHA256/dirs/empty、32ZIP及3DOCX记录，绑定原始输入和C#/7zip来源；禁止从当前输出创建expected。
- [ ] 写明确scope修正：旧1148参考不验证本次意图；新参考22805文件/16647864767字节/2083目录/20空目录。
- [ ] 提供4/8层样本compare接口，结果需绑定本轮实际DLL/manifest/result，不复用旧样本顶层元数据。

### 任务4：独立审查、构建与整体验收（Lead协调）
- [ ] 对任务1/2各review与diff，处理所有确定问题再冻结source。
- [ ] 新隔离run构建2.4.6；完整native、portable cargo tests、Flutter59+新增、10桥接、2golden、analyze。
- [ ] 原始5129分别4层/8层实跑，完整新参考逐文件/目录/empty比较；GUI双选原始树、准确目录打开、日志脱敏/cleanup、portable冷/热启动。
- [ ] Lead独立读取最终diff/收据/hash，视觉状态真实记录。

### 任务5：文档、七资产及新增发布
- [ ] 生成README/CHANGELOG/RELEASE-NOTES-2.4.6、新源码/便携/evidence/verification/hash/EXE七资产；旧2.4.5成绩不冒充。
- [ ] github-release技能verify七项全match=true；新建v2.4.6与release，默认不碰v2.4.5；main更新按用户发布授权执行。
- [ ] 七项下载并哈希复核、独立GET main/tag/release/树复核、本地current/2.4.6推广，保留所有旧件。
