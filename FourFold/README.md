# FourFold

FourFold is a Windows desktop tool that opens nested encrypted archives
(PEA / Paranoia, ZIP and 7z) in one click. Enabled layers set an upper limit:
it unwraps outer archives in order and stops when a content directory appears,
preserving the complete final tree, including internal asset ZIP files.

Since 2.3.0 the UI is **Flutter 3.50** on top of the original Rust crypto/extraction
pipeline, compiled to `fourlayer_native.dll` and driven through a small C ABI that
exchanges JSON. Renamed to **FourFold** in 2.4.0.

## Automatic stopping and output layout (2.4.6+7)

Only direct members of the current extraction root are checked. An actual subdirectory, or an archive mixed with ordinary content files, ends that branch; nested directories are never searched for more wrappers. Unwrapping continues only when the root contains supported archive candidates and all other files are wrapper notes (`解压教程.txt`, `解压说明.txt`, `解压密码.txt`, `密码.txt`, `readme.txt`, `readme.md`, case insensitive). MP4 candidates must pass ZIP/ZIP64 detection; documents such as DOCX stay intact. Damaged archives and wrong passwords report failure. Each archive branch stops independently; all terminal branches, including shallower ones, are published.

The option is “按倒数第二层归档名建文件夹” (use the penultimate layer archive name). The inline path is “输出目录 / 倒数第二层归档名 / …”. Naming follows the actual processed layer count: four layers use layer three, six use layer five, eight use layer seven; early termination uses the actual count, and a one-layer job uses that layer's name. The folder contains only the original result tree from the last layer actually extracted. Relative paths, filenames and explicit empty directories are preserved; sidecars from wrappers that were continued are not collected, while all files and directories in stopped branches are kept. A single terminal branch is placed directly in the target folder. If multiple branches terminate at different depths, each uses its own actual penultimate layer name. Multiple archives extracted in the same layer keep their branch structure; each keeps its existing `<archive>_解压结果` branch directory so same-named files from different archives are not merged or renamed. A conflict that cannot be represented inside a single branch (such as a case-only directory collision on Windows) fails and preserves the input. If the outer result folder already exists, a numbered sibling avoids overwriting it.

## Build

```powershell
cd FourLayerExtractor.Native
.\tools\native-build.ps1

cd ..\FourFold
flutter build windows --release
Copy-Item ..\FourLayerExtractor.Native\target\x86_64-pc-windows-gnullvm\release\fourlayer_native.dll `
          build\windows\x64\runner\Release\
```

See `README.zh-CN.md` for the full ABI table, settings format and test commands.

## Layout

- `FourFold/` - Flutter app (lib/, assets/, windows/, test/)
- `FourLayerExtractor.Native/` - Rust core (crypto, pipeline, vault, FFI, COM pickers)

Historical 2.4.5+6 introduced terminal-tree output naming; 2.4.6+7 adds structure-based early stopping and independent branch completion.

## Releases

Win64 zip, source zip, SHA256 manifest, release notes and design notes are attached to
each GitHub release. Keep `passwords.json` next to `FourFold.exe` to carry settings over.
