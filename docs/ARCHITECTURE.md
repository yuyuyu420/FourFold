# 架构

FourFold 由 UI 外壳、Rust 核心、启动器与参考实现组成，各层通过进程边界或 C ABI 解耦。

```text
FourFold/ (Flutter)  ── dart:ffi / JSON ──▶  fourlayer_native.dll (Rust)
        │                                        │
        │ 启动                            Command::new ──▶ peazip.exe / 7z.exe（独立进程）
        ▼
fourfold-portable.exe（自解压 + 单实例 + 数据目录解析）

FourLayerExtractor/ (C#)  ── 历史参考实现，供对照与 e2e 使用
```

## 组件

| 目录 | 职责 |
| --- | --- |
| `FourFold/` | Flutter 界面：主页、主题、自绘控件、状态机、FFI 绑定、golden 测试 |
| `FourLayerExtractor.Native/` | Rust 核心：解密、扫描、解压管线、进度、发布、FFI、Win32 备用界面 |
| `portable/` | 启动器：嵌入运行包、单实例互斥、数据目录、缓存模式 |
| `FourLayerExtractor/` | C# 参考实现，内嵌 PeaZip 引擎，用于互操作对照 |
| `e2e/` | 端到端脚本、固定样本与验收工具 |

## 数据流

1. 界面把设置序列化为 JSON，经 `fl_start` 提交批量任务。
2. 核心按层执行：探测格式 → 解密（Blowfish / Paranoia）→ 调用 PEA 或 7-Zip → 扫描下一层。
3. `fl_poll` 返回事件队列：阶段进度、字节增量、日志、最终报告。
4. 发布阶段只保留最后实际解压层的结果树，按倒数第二层归档名建立目标目录。
5. 界面按任务展示状态与最终输出路径，并可调用 `fl_open_path` 打开。

## C ABI

| 函数 | 说明 |
| --- | --- |
| `fl_version()` | 版本字符串 |
| `fl_init(dir)` | 读取密码库与设置，返回 `{settings, path, presets}` |
| `fl_settings_save(json)` | 保存设置 |
| `fl_pick(kind, initial, suggested)` | 原生文件 / 文件夹 / 保存对话框 |
| `fl_start(json)` | 启动批量任务，返回 job id |
| `fl_poll(id)` | 取出事件与最终报告 |
| `fl_open_path(path)` | 资源管理器打开路径 |
| `fl_ram_create(mb)` / `fl_ram_release(drive)` | RAM 盘 |
| `fl_free(ptr)` | 释放返回字符串 |

字符串统一 UTF-8；参数与结果都是 JSON。DLL 调用在主 isolate，原生对话框在 `Isolate.run` 中执行。

## 引擎

| 引擎 | 实现 |
| --- | --- |
| 自动 | 先按 ZIP / 7z 探测，失败回退 PEA |
| PEA | 独立进程调用 `peazip.exe` |
| 7-Zip | 独立进程调用 `res/bin/7z/7z.exe` |
| Paranoia | 内置解密管线（Argon2id + Blowfish CTR + BLAKE3 MAC） |

PEA / 7-Zip 均为独立进程，FourFold 不静态链接、不修改其二进制；许可信息见 [THIRD-PARTY-NOTICES.md](../THIRD-PARTY-NOTICES.md)。

## 设置与数据目录

`passwords.json`（PascalCase）保存设置与密码预设。查找顺序：

1. `FOURFOLD_DATA` 指定的目录；
2. 可执行文件同目录（便携 / U 盘模式）；
3. `%LOCALAPPDATA%\FourFold\`；
4. `%LOCALAPPDATA%\FourLayerExtractor\`（旧版本兼容）。

## 输出规则

启用「按倒数第二层归档名建文件夹」后：

- 四层取第三层、六层取第五层、八层取第七层；提前结束按实际层数，仅一层回退该层名。
- 只发布最后实际解压层的结果树，保留相对路径、名称与合法空目录。
- 多分支保留各自目录；单分支直接放入目标目录。
- 外层目录碰撞按规则编号；内部路径冲突使任务失败并保留原内容。
