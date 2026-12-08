# Frozen module contract

Native application: Rust + Win32, separate from the original C# tree. Preserve existing UI controls and behaviors, 8 configurable layers, 1–4 batch concurrency, JSON password vault schema, per-task temp isolation, cleanup on failure, original-file deletion only after success, ImDisk separately installed, diagnostic export without passwords.

Output naming (v2.0.1): create a fresh child directory under the selected output parent, named after the third processed archive with only its last extension removed. Later layers inherit that archive identity. Short chains use their last processed archive. Distinct third archives and concurrent tasks never merge: reserve names atomically with (2), (3), etc. BatchReport.outputs and completion events expose actual final child directories. Roll back empty reservations on failure. Preserve completed branches of mixed depth outside stages that later layers clean; publish them with the final roots.

Shared types: src/model.rs (frozen; send hand_back if a change is needed). Anyhow Result is used for rich errors; preserve Windows error codes through contexts. All paths Unicode via Path/PathBuf.

## crypto.rs

`pub fn is_paranoia(path: &std::path::Path) -> bool`

`pub fn decrypt_to_file(input: &std::path::Path, password: &str, output: &std::path::Path, log: &(dyn Fn(&str) + Sync)) -> anyhow::Result<()>`

Must match FourLayerExtractor/ParanoiaV4.cs byte-for-byte: v3/v4, algorithms 0 AES-256 / 6 Blowfish-448, exact password code point encoding, Skein1024/HKDF, Argon2id v1.3 output 256 bytes, SHA3-512 HKDF, CTR big-endian counter, keyed BLAKE3 order nonce/header/salt/ciphertext, 32-byte check code + 32-byte MAC. Release handles on every path; clean invalid plaintext on error. Never log passwords.

## pipeline.rs

`pub struct Engines { pub pea_zip: PathBuf, pub seven_zip: PathBuf }`
`impl Engines { pub fn prepare(temp_base: &Path) -> anyhow::Result<Self>; }`
`pub fn run_batch(request: Request, emit: Emit) -> anyhow::Result<BatchReport>`
`pub fn run_chain(engines: &Engines, input: &Path, output: &Path, temp_base: &Path, layers: &[Layer], vault_passwords: &[String], delete_outer: bool, emit: &Emit) -> anyhow::Result<()>`

Embed ../FourLayerExtractor/vendor/peazip_portable-11.4.0.WIN64.zip using include_bytes! relative from src; extract safely under temp_base. Existing .mp4 prefix ZIP/ZIP64 repair behavior and Unicode passwords preserved. External process stdout/stderr and exit codes to events, never password values or raw password args.

## platform.rs

`pub const IMDISK_DOWNLOAD_URL: &str`; `pub fn find_imdisk() -> Option<PathBuf>`; `pub fn is_elevated() -> bool`; `pub fn open_url(url: &str) -> anyhow::Result<()>`; `pub fn create_ram_disk(size_mb: u32, letter: Option<char>) -> anyhow::Result<String>`; `pub fn release_ram_disk(drive: &str) -> anyhow::Result<()>`. Return drive like Z:. UAC if needed. Never install a driver or touch unrelated disks in tests.

## ui.rs / vault.rs

`pub fn ui::run() -> anyhow::Result<()>`. Win32 Unicode desktop GUI maintaining current layout/features. Keep UI responsive; background run_batch feeds Event through channel. Export UTF-8 BOM report with app version/build tag, environment, paths, task/layer state, logs, error chains; omit password fields. Close while running must defer cleanup until workers release handles.

`pub fn vault::load(base: &Path) -> anyhow::Result<(Settings,PathBuf)>`; `pub fn vault::save(settings: &Settings, path: &Path) -> anyhow::Result<()>`. Preserve PascalCase JSON from model; normalize arrays. Atomic save, adjacent passwords.json preferred with LOCALAPPDATA fallback; malformed data not silently overwritten.

## Ownership

Lead owns Cargo.toml/Cargo.lock, model.rs/lib.rs/main.rs/bin CLI, build tooling and benchmarks. Crypto executor owns src/crypto.rs + tests/crypto_*.rs. Pipeline executor owns src/pipeline.rs + src/platform.rs + tests/pipeline_*.rs. UI executor owns src/ui.rs + src/vault.rs + tests/ui_*.rs. Other modules may be read only.

The session skill/tool catalog must be read by each executor, and matching skills/MCP/CLI used. No coding skill matches this task. Tools through run_code/pwsh. Build tools will be under e2e/native-migration/toolchain; use tools/native-build.ps1 when ready.
