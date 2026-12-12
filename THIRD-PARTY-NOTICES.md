# 第三方组件与许可

FourFold 自身代码以 [MIT](LICENSE) 发布。本文件列出仓库内直接使用、随包分发或运行时调用的第三方组件及其许可，并说明再分发义务。

> 完整许可原文见 [licenses/](licenses/)；传递依赖版本见 `FourLayerExtractor.Native/Cargo.lock`、`portable/Cargo.lock`、`FourFold/pubspec.lock`。

## 1. 随安装包分发的可执行组件

| 组件 | 版本 | 许可 | 使用方式 | 义务 |
| --- | --- | --- | --- | --- |
| PeaZip Portable | 11.4.0 | LGPL-3.0 | 独立进程调用 `peazip.exe` 解包 PEA | 附许可与版权声明；提供源码获取方式；不限制反向工程 |
| 7-Zip（PeaZip 内置） | 随 PeaZip | LGPL-2.1-or-later + unRAR 限制 | 独立进程调用 `res/bin/7z/7z.exe` | 附 `7z License.txt`；不得用 unRAR 代码开发 RAR 压缩器 |
| PeaZip 第三方编解码器 | 随 PeaZip | 见 `licenses/peazip/third-parties/` | 由 7-Zip / PeaZip 加载 | 保留各 note 与许可文件 |
| Flutter Engine | 3.50 | BSD-3-Clause | Windows 桌面运行时 | 保留版权与许可；Flutter 构建会生成 `NOTICES` |
| .NET Runtime | 8.0 | MIT | C# 参考实现运行时 | 保留版权与许可声明 |

PeaZip 便携包内已包含 `res/share/copying/copying.txt` 与 `res/share/copying/third-parties/`；仓库另在 [licenses/](licenses/) 保留同一份文本，避免上游包结构变化导致缺失。

FourFold 不修改 PeaZip / 7-Zip 二进制，只通过命令行在独立进程中调用，二者与本项目 MIT 代码构成不同程序，不改变本项目代码的许可。

## 2. Rust 直接依赖

| crate | 版本 | 许可 |
| --- | --- | --- |
| anyhow | 1.0.105 | MIT OR Apache-2.0 |
| serde / serde_json | 1.0.229 / 1.0.156 | MIT OR Apache-2.0 |
| chrono | 0.4.45 | MIT OR Apache-2.0 |
| uuid | 1.29.3 | Apache-2.0 OR MIT |
| zip | 2.6.1 | MIT |
| argon2 | 0.5.3 | MIT OR Apache-2.0 |
| skein | 0.1.1 | MIT OR Apache-2.0 |
| sha3 | 0.10.9 | MIT OR Apache-2.0 |
| aes | 0.8.4 | MIT OR Apache-2.0 |
| blowfish | 0.9.1 | MIT OR Apache-2.0 |
| cipher | 0.4.4 | MIT OR Apache-2.0 |
| blake3 | 1.8.9 | CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception |
| windows / windows-sys | 0.58.0 / 0.59.0 | MIT OR Apache-2.0 |
| rayon（经 blake3 启用） | 1.12.0 | MIT OR Apache-2.0 |

`portable` 启动器使用 `zip 2.6.1` 与 `windows-sys 0.59.0`，许可同上。

## 3. Flutter / Dart 依赖

| 包 | 版本 | 许可 |
| --- | --- | --- |
| Flutter SDK / flutter_test / flutter_lints | 3.50 / 6.0.0 | BSD-3-Clause |
| material_ui | 1.13.0 | BSD-3-Clause（Flutter Authors） |
| cupertino_ui | 1.1.8 | BSD-3-Clause（Flutter Authors） |
| ffi | 2.2.0 | BSD-3-Clause |
| cupertino_icons | 1.0.9 | MIT |
| intl | 0.20.3 | BSD-3-Clause |

## 4. C# / NuGet 依赖

| 包 | 版本 | 许可 |
| --- | --- | --- |
| BouncyCastle.Cryptography | 2.4.0 | MIT |
| Blake3 | 2.0.0 | BSD-2-Clause |
| Konscious.Security.Cryptography.Argon2 | 1.3.1 | MIT |

## 5. 算法与文件格式

- **Blowfish**：算法公开、无专利限制，参考实现属公有领域。
- **Argon2**：参考实现以 CC0 / Apache-2.0 发布。
- **BLAKE3**：CC0-1.0 / Apache-2.0。
- **AES / SHA-3 / Skein**：公开标准，无专利许可费。
- **PEA / ZIP / 7z / RAR 解压**：格式本身不受版权保护；本项目只做互操作读取，不实现、不分发他人的压缩器。
- **Paranoia / S.S.E.**：指加密文件格式与内置解密管线。本项目为独立实现，仅解密用户自行提供的文件，与任何第三方产品无隶属或授权关系。

## 6. 商标与非关联声明

PeaZip、7-Zip、Flutter、Windows 等名称与标识归各自所有者。FourFold 与上述项目无隶属、赞助或背书关系；文档中的名称仅用于说明格式兼容性与依赖来源，不使用其图标作为产品标识。

## 7. 再分发检查清单

1. 随发布物附带 `LICENSE`、`THIRD-PARTY-NOTICES.md` 与 [licenses/](licenses/) 全文。
2. 不删除 PeaZip 包内的 `copying.txt` 与 `third-parties/`。
3. 若修改 PeaZip / 7-Zip，必须按 LGPL 公开修改后的对应源码。
4. 不使用第三方名称与图标作为产品品牌；仅作事实性兼容说明。
5. 不把第三方示例归档、密码库或密钥提交进仓库；测试固定样本须为自建或已获授权。
6. 如需完全免除再分发义务，可改为运行时由用户提供 PeaZip / 7-Zip，而不随包内置。
