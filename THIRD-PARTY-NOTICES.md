# 第三方组件与许可

FourFold 自身代码以 [MIT](LICENSE) 发布。本文件列出仓库内直接使用、随包分发或运行时调用的第三方组件及其许可，便于再分发时履行告知义务。

> 完整传递依赖见 `FourLayerExtractor.Native/Cargo.lock`、`portable/Cargo.lock` 与 `FourFold/pubspec.lock`。

## 1. 随安装包分发的可执行组件

| 组件 | 版本 | 许可 | 使用方式 | 合规要点 |
| --- | --- | --- | --- | --- |
| PeaZip Portable | 11.4.0 | LGPL-3.0 | 以独立进程调用 `peazip.exe` 解包 PEA | 保留许可证与版权声明；提供对应源码获取方式；不得限制反向工程 |
| 7-Zip（PeaZip 内置） | 随 PeaZip | LGPL-2.1-or-later + unRAR 限制 | 独立进程调用 `res/bin/7z/7z.exe` | 保留 `7z License.txt`；不得用其 unRAR 代码开发 RAR 压缩器 |
| Flutter Engine | 3.50 | BSD-3-Clause | Windows 桌面运行时 | 保留版权与许可文本 |
| .NET Runtime | 8.0 | MIT | C# 参考实现运行时 | 保留版权与许可文本 |

PeaZip 便携包已自带许可文本：

- `res/share/copying/copying.txt`（LGPL-3.0）
- `res/share/copying/third-parties/7z License.txt`（7-Zip 许可与 unRAR 限制）

FourFold 不修改 PeaZip / 7-Zip 二进制，只在独立进程中按命令行调用，因此二者与 MIT 代码属于不同程序，不改变本项目代码的许可。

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

- **Blowfish**：算法公开发表，无专利限制，参考实现属公有领域。
- **Argon2**：参考实现以 CC0 / Apache-2.0 发布。
- **BLAKE3**：CC0-1.0 / Apache-2.0。
- **AES / SHA-3 / Skein**：公开标准，无专利许可费。
- **PEA、ZIP、7z、RAR 解压**：格式本身不受版权保护；FourFold 只做互操作读取，不实现、不分发他人的压缩器。

## 6. 再分发检查清单

1. `LICENSE`、本文件、PeaZip 的 `copying.txt`、`7z License.txt` 必须随安装包或仓库提供。
2. 若修改 PeaZip / 7-Zip，必须按 LGPL 公开修改后的对应源码。
3. 不使用 PeaZip / 7-Zip 的名称与图标作为产品标识；"支持 PEA 格式 / 内置 PeaZip 引擎" 属于事实性说明。
4. 不把第三方示例归档、密码库或密钥提交进仓库；测试固定样本须为自建或已获授权。
5. 若要完全避免再分发义务，可改为运行时由用户提供 PeaZip / 7-Zip，而不是随包内置。
