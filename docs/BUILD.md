# 构建

## 环境

| 依赖 | 版本 / 说明 |
| --- | --- |
| Windows | 10 1809+ / 11 x64 |
| Flutter / Dart | Flutter 3.50，Dart 3.9+ |
| Rust | stable，目标 `x86_64-pc-windows-gnullvm` |
| LLVM-MinGW | 提供 gnullvm 链接器 |
| Visual Studio | C++ Build Tools（Windows SDK） |
| PowerShell | 7.x |

## 步骤

```powershell
# 1) Flutter 依赖
cd FourFold
flutter pub get
cd ..

# 2) 一次性构建：Rust DLL + Flutter + 启动器，输出到 dist/local-build
pwsh -File portable/tools/build-release.ps1 -FlutterPath flutter -OutputDir dist/local-build

# 3) Rust 测试
pwsh -File FourLayerExtractor.Native/tools/native-build.ps1 -CargoArgs @('test','--locked')

# 4) Flutter 分析与测试
cd FourFold
flutter analyze
flutter test
```

## 生产 DLL 桥接测试（opt-in）

默认跳过。需要时设置：

```powershell
$env:FOURFOLD_NATIVE_BRIDGE_TEST = '1'
$env:FOURFOLD_NATIVE_BRIDGE_ROOT = '<新的 stage 根>'
$env:FOURFOLD_DATA = '<stage>/fixtures/native-settings-bridge'
$env:LOCALAPPDATA = '<stage>/local-appdata'
flutter test
```

## golden 更新

```powershell
flutter test --update-goldens
```

基准图位于 `FourFold/test/goldens/`；`test/failures/` 是失败时的诊断输出，已从仓库移除并加入忽略列表。

## 产物

| 路径 | 内容 |
| --- | --- |
| `dist/local-build/FourFold-<版本>.exe` | 单文件运行版 |
| `dist/local-build/FourFold-<版本>-portable.zip` | 便携包 |
| `dist/local-build/FourFold-<版本>-source.zip` | 源码包 |

发布流程与校验清单见 [发布说明](releases/)。
