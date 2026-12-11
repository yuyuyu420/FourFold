# FourFold

FourFold is a Windows desktop tool that opens a **four-layer nested** encrypted archive
(PEA / Paranoia -> ZIP -> ZIP -> 7z) in one click: it decrypts each layer, extracts them
in sequence, and files the final result under the penultimate processed layer's archive name.

Since 2.3.0 the UI is **Flutter 3.50** on top of the original Rust crypto/extraction
pipeline, compiled to `fourlayer_native.dll` and driven through a small C ABI that
exchanges JSON. Renamed to **FourFold** in 2.4.0.

## Output layout (2.4.5+6)

The option is “按倒数第二层归档名建文件夹” (use the penultimate layer archive name). The inline path is “输出目录 / 倒数第二层归档名 / …”. Naming follows the actual processed layer count: four layers use layer three, six use layer five, eight use layer seven; early termination uses the actual count, and a one-layer job uses that layer's name. The folder contains only the original result tree from the last layer actually extracted. Relative paths, filenames and explicit empty directories are preserved; earlier-layer sidecars are not collected. A single terminal branch is placed directly in the target folder. If that layer yields multiple archive branches, each keeps its existing `<archive>_解压结果` branch directory so same-named files from different archives are not merged or renamed. A conflict that cannot be represented inside a single branch (such as a case-only directory collision on Windows) fails and preserves the input. If the outer result folder already exists, a numbered sibling avoids overwriting it.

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

## Releases

Win64 zip, source zip, SHA256 manifest, release notes and design notes are attached to
each GitHub release. Keep `passwords.json` next to `FourFold.exe` to carry settings over.
