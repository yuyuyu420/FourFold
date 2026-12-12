#Requires -Version 7.0
[CmdletBinding()]
param(
    [string]$FlutterPath = 'flutter',
    [string]$OutputDir,
    [string]$ToolchainRoot = $env:FOURLAYER_TOOLCHAIN_ROOT,
    [string]$LlvmMingwBin = $env:FOURLAYER_LLVM_MINGW_BIN
)
$ErrorActionPreference = 'Stop'
$launcher = Split-Path $PSScriptRoot -Parent
$workspace = Split-Path $launcher -Parent
$app = Join-Path $workspace 'FourFold'
$native = Join-Path $workspace 'FourLayerExtractor.Native'
$pubspec = Get-Content (Join-Path $app 'pubspec.yaml') -Raw
if ($pubspec -notmatch '(?m)^version:\s*(\d+\.\d+\.\d+)\+(\d+)\s*$') {
    throw 'Expected pubspec version MAJOR.MINOR.PATCH+BUILD'
}
$version = $Matches[1]
$build = $Matches[2]
foreach ($project in @($launcher, $native)) {
    $cargoVersion = Select-String -Path (Join-Path $project 'Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
    if (-not $cargoVersion -or $cargoVersion.Matches[0].Groups[1].Value -ne $version) {
        throw "Cargo and Flutter versions differ: $project"
    }
}
if (-not $OutputDir) { $OutputDir = Join-Path $workspace "dist/releases/current/$version" }
$OutputDir = [IO.Path]::GetFullPath($OutputDir)
New-Item -ItemType Directory -Force $OutputDir | Out-Null
& (Join-Path $native 'tools/native-build.ps1') -CargoArgs @('build', '--release', '--locked') -ToolchainRoot $ToolchainRoot -LlvmMingwBin $LlvmMingwBin
if ($LASTEXITCODE -ne 0) { throw 'Native release build failed' }
Push-Location $app
try {
    & $FlutterPath build windows --release
    if ($LASTEXITCODE -ne 0) { throw 'Flutter release build failed' }
} finally { Pop-Location }
$runtime = Join-Path $app 'build/windows/x64/runner/Release'
Copy-Item (Join-Path $native 'target/x86_64-pc-windows-gnullvm/release/fourlayer_native.dll') $runtime -Force
$payload = Join-Path $OutputDir "payload-$version.zip"
$payloadTemp = Join-Path $OutputDir ('.payload-' + [guid]::NewGuid().ToString('N') + '.zip')
$archive = [IO.Compression.ZipFile]::Open($payloadTemp, [IO.Compression.ZipArchiveMode]::Create)
try {
    foreach ($item in @('FourFold.exe', 'flutter_windows.dll', 'fourlayer_native.dll', 'native_assets.json', 'data')) {
        $path = Join-Path $runtime $item
        if (-not (Test-Path $path)) {
            if ($item -eq 'native_assets.json') { continue }
            throw "Missing runtime file: $item"
        }
        $files = if (Test-Path $path -PathType Container) { Get-ChildItem $path -Recurse -File } else { Get-Item $path }
        foreach ($file in $files) {
            $relative = [IO.Path]::GetRelativePath($runtime, $file.FullName).Replace('\', '/')
            [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $file.FullName, $relative, [IO.Compression.CompressionLevel]::Optimal) | Out-Null
        }
    }
} finally { $archive.Dispose() }
Move-Item $payloadTemp $payload -Force
$compiler = Split-Path $env:CC -Parent
$env:WINDRES = Join-Path $compiler 'x86_64-w64-mingw32-windres.exe'
$env:FOURFOLD_BUNDLE = $payload
$env:FOURFOLD_BUNDLE_VERSION = $version
$env:FOURFOLD_BUNDLE_EXE = 'FourFold.exe'
$env:FOURFOLD_BUILD_NUMBER = $build
Push-Location $launcher
try {
    & cargo build --release --locked --target x86_64-pc-windows-gnullvm
    if ($LASTEXITCODE -ne 0) { throw 'Portable launcher build failed' }
} finally { Pop-Location }
$exe = Join-Path $OutputDir "FourFold-$version.exe"
Copy-Item (Join-Path $launcher 'target/x86_64-pc-windows-gnullvm/release/fourfold-portable.exe') $exe -Force
foreach ($doc in @('LICENSE', 'THIRD-PARTY-NOTICES.md')) {
    Copy-Item (Join-Path $workspace $doc) (Join-Path $OutputDir $doc) -Force
}
Copy-Item (Join-Path $workspace 'licenses') (Join-Path $OutputDir 'licenses') -Recurse -Force
$vi = (Get-Item $exe).VersionInfo
if ($vi.ProductName -ne 'FourFold' -or $vi.FileVersion -ne $version -or $vi.FilePrivatePart -ne [int]$build) {
    throw 'Portable EXE metadata does not match the release'
}
[pscustomobject]@{ version = $version; build = $build; exe = $exe; bytes = (Get-Item $exe).Length; sha256 = (Get-FileHash $exe -Algorithm SHA256).Hash.ToLowerInvariant() }
