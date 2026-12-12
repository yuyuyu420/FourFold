# 许可文本

本目录保存随仓库与发布物分发的第三方许可原文。

| 文件 | 对应组件 | 许可 |
| --- | --- | --- |
| [PeaZip-LGPL-3.0.txt](PeaZip-LGPL-3.0.txt) | PeaZip Portable 11.4.0 | LGPL-3.0 |
| [peazip/copying.txt](peazip/copying.txt) | 同上（原始位置副本） | LGPL-3.0 |
| [7-Zip-LICENSE.txt](7-Zip-LICENSE.txt) | PeaZip 内置 7-Zip | LGPL-2.1-or-later + unRAR 限制 |
| [peazip/third-parties/](peazip/third-parties/) | 7-Zip codecs、BCM、Brotli、LPAQ/PAQ、UPX、ZPAQ、Zstandard、ARC 等 | 见各文件 |
| [Apache-2.0.txt](Apache-2.0.txt) | 双许可 Rust crate（MIT OR Apache-2.0） | Apache-2.0 |
| [BSD-3-Clause.txt](BSD-3-Clause.txt) | Flutter / Dart 生态 | BSD-3-Clause |
| [MIT.txt](MIT.txt) | 项目自身与 MIT 依赖 | MIT |

## 源码获取

LGPL 组件要求提供对应源码。FourFold 不修改 PeaZip / 7-Zip 二进制，源码请从上游获取：

- PeaZip：<https://github.com/peazip/PeaZip>（对应 11.4.0 标签）
- 7-Zip：<https://www.7-zip.org/download.html>
- PeaZip 内置第三方组件的说明与版本：`peazip/third-parties/* note.txt`

如上游链接失效，可通过仓库 Issues 索取，FourFold 承诺在分发后三年内提供对应源码或获取方式。
