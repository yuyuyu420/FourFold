param(
    [string[]]$CargoArgs = @('build', '--release'),
    [string]$ToolchainRoot = $env:FOURLAYER_TOOLCHAIN_ROOT,
    [string]$LlvmMingwBin = $env:FOURLAYER_LLVM_MINGW_BIN
)
$ErrorActionPreference = 'Stop'
$project = Split-Path $PSScriptRoot -Parent
$workspace = Split-Path $project -Parent
$cached = Join-Path $workspace 'e2e/native-migration/toolchain'
if (-not $ToolchainRoot -and (Test-Path (Join-Path $cached 'cargo/bin/cargo.exe'))) {
    $ToolchainRoot = $cached
}
if ($ToolchainRoot) {
    $ToolchainRoot = (Resolve-Path $ToolchainRoot).Path
    $env:CARGO_HOME = Join-Path $ToolchainRoot 'cargo'
    $env:RUSTUP_HOME = Join-Path $ToolchainRoot 'rustup'
    $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnullvm'
    $cargo = Join-Path $env:CARGO_HOME 'bin/cargo.exe'
    if (-not (Test-Path $cargo)) { throw "Cargo not found: $cargo" }
    if (-not $LlvmMingwBin) {
        $installed = @(Get-ChildItem -LiteralPath $ToolchainRoot -Directory -Filter 'llvm-mingw*' | Sort-Object Name -Descending)
        if ($installed.Count -gt 0) { $LlvmMingwBin = Join-Path $installed[0].FullName 'bin' }
    }
} else {
    $cargo = (Get-Command cargo.exe -ErrorAction Stop).Source
}
if (-not $LlvmMingwBin) {
    $linker = Get-Command x86_64-w64-mingw32-clang.exe -ErrorAction SilentlyContinue
    if ($linker) { $LlvmMingwBin = Split-Path $linker.Source -Parent }
}
if (-not $LlvmMingwBin) {
    throw 'Install LLVM-MinGW and set FOURLAYER_LLVM_MINGW_BIN to its bin directory.'
}
$compilerDir = (Resolve-Path $LlvmMingwBin).Path
foreach ($tool in @('clang.exe', 'clang++.exe', 'llvm-ar.exe', 'x86_64-w64-mingw32-clang.exe', 'x86_64-w64-mingw32-windres.exe')) {
    if (-not (Test-Path (Join-Path $compilerDir $tool))) { throw "Missing LLVM-MinGW tool: $tool" }
}
$env:PATH = $compilerDir + ';' + (Split-Path $cargo -Parent) + ';' + $env:PATH
$env:CC = Join-Path $compilerDir 'clang.exe'
$env:CXX = Join-Path $compilerDir 'clang++.exe'
$env:AR = Join-Path $compilerDir 'llvm-ar.exe'
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER = Join-Path $compilerDir 'x86_64-w64-mingw32-clang.exe'
Push-Location $project
try {
    & $cargo @CargoArgs
    $result = $LASTEXITCODE
} finally {
    Pop-Location
}
exit $result
