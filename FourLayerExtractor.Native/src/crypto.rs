use aes::Aes256;
use anyhow::{anyhow, bail, Context, Result};
use argon2::{Algorithm, Argon2, Params, Version};
use blowfish::Blowfish;
use cipher::{Block, BlockEncrypt, KeyInit};
use sha3::Sha3_512;
use skein::{consts::U128, Digest, Skein1024};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

const HEADER_SIZE: usize = 8;
const SALT_SIZE: usize = 32;
const CHECK_SIZE: usize = 32;
const MAC_SIZE: usize = 32;
const SEGMENT_SIZE: usize = 8 << 20;
const MAX_WORKERS: usize = 16;
const PIPELINE_BUFFERS: usize = 3;

pub(crate) fn plaintext_length(total_length: u64) -> Option<u64> {
    total_length.checked_sub((HEADER_SIZE + SALT_SIZE + CHECK_SIZE + MAC_SIZE) as u64)
}

pub fn is_paranoia(path: &Path) -> bool {
    let mut header = [0; HEADER_SIZE];
    File::open(path)
        .and_then(|mut file| file.read_exact(&mut header))
        .is_ok()
        && &header[..5] == b"SSEFE"
        && matches!(header[5], 3 | 4)
}

/// 擦除明文临时文件的首尾各 1 MiB 后再由调用方删除。
///
/// 外部 7z / PEA 引擎以独立进程按路径读取，无法在解包期间持有删除句柄
/// （会造成共享冲突），所以在解包结束后先把文件头尾抹掉，再 unlink，
/// 让常见的文件恢复工具无法还原完整内容。
pub fn scrub_plaintext(path: &Path) {
    use std::io::{Seek, SeekFrom, Write};
    const CHUNK: usize = 1 << 20;
    let Ok(metadata) = std::fs::metadata(path) else {
        return;
    };
    let length = metadata.len();
    if length == 0 {
        return;
    }
    let Ok(mut file) = std::fs::OpenOptions::new().write(true).open(path) else {
        return;
    };
    let zeros = vec![0u8; CHUNK.min(length as usize)];
    for offset in [0u64, length.saturating_sub(CHUNK as u64)] {
        let size = CHUNK.min((length - offset) as usize);
        if file.seek(SeekFrom::Start(offset)).is_err() {
            continue;
        }
        if file.write_all(&zeros[..size]).is_ok() {
            let _ = file.flush();
        }
    }
}

pub fn decrypt_to_file(
    input: &Path,
    password: &str,
    output: &Path,
    log: &(dyn Fn(&str) + Sync),
) -> Result<()> {
    decrypt_to_file_with_progress(input, password, output, log, None)
}

/// 与 decrypt_to_file 相同，但每写出约 64 MiB 或每 120 ms 回调一次增量字节数，
/// 供界面显示实时解密速度。回调在写盘线程上调用，必须可跨线程。
pub fn decrypt_to_file_with_progress(
    input: &Path,
    password: &str,
    output: &Path,
    log: &(dyn Fn(&str) + Sync),
    progress: Option<Arc<dyn Fn(u64) + Send + Sync>>,
) -> Result<()> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1);
        options.custom_flags(0x0800_0000);
    }
    let mut input = options
        .open(input)
        .with_context(|| format!("打开 Paranoia 加密文件：{}", input.display()))?;
    let total_length = input.metadata().context("读取加密文件长度")?.len();
    if total_length < (HEADER_SIZE + SALT_SIZE + CHECK_SIZE + MAC_SIZE) as u64 {
        bail!("文件太小，不是有效的 Paranoia / S.S.E. 加密文件。");
    }
    let mut header = [0; HEADER_SIZE];
    input.read_exact(&mut header).context("加密文件头被截断")?;
    if &header[..5] != b"SSEFE" {
        bail!("不是 Paranoia / S.S.E. 加密文件。");
    }
    let version = header[5];
    if !matches!(version, 3 | 4) {
        bail!("不支持的 Paranoia 格式版本：{version}");
    }
    let (key_size, nonce_size, algorithm_name) = match header[6] {
        0 => (32, 16, "AES-256"),
        6 => (56, 8, "Blowfish-448"),
        code => {
            bail!("暂不支持该 Paranoia 算法（代码 {code}）。当前支持：0=AES-256、6=Blowfish-448。")
        }
    };
    let (iterations, memory_kb) = parse_kdf_config(header[7])?;
    let mut salt = [0; SALT_SIZE];
    input.read_exact(&mut salt).context("加密文件盐被截断")?;
    log(&format!(
        "Paranoia v{version} · {algorithm_name}-CTR · Argon2id t={iterations} m={memory_kb}kB"
    ));
    let material = hkdf(
        Hash::Skein1024,
        &password_to_bytes(password),
        b"memorySalt",
        b"memoryInfo",
        256,
    );
    log("正在进行 Argon2id 密钥推导，内存型 KDF 需要一点时间…");
    let argon = argon2id(&material, &salt, iterations, memory_kb)?;
    let key = hkdf(
        Hash::Sha3512,
        &argon,
        b"encKeySalt",
        b"encKeyInfo",
        key_size,
    );
    let mac_key = hkdf(Hash::Sha3512, &argon, b"authKeySalt", b"authKeyInfo", 32);
    let nonce = hkdf(
        Hash::Sha3512,
        &argon,
        b"nonceSalt",
        b"nonceInfo",
        nonce_size,
    );
    let algorithm = header[6];
    let block_size = nonce_size as u64;
    let mut hasher = blake3::Hasher::new_keyed(mac_key.as_slice().try_into().unwrap());
    hasher.update(&nonce);
    hasher.update(&header);
    hasher.update(&salt);

    let pending = PendingOutput::new(
        output,
        total_length - (HEADER_SIZE + SALT_SIZE + CHECK_SIZE + MAC_SIZE) as u64,
    )?;
    let data_length = total_length - (HEADER_SIZE + SALT_SIZE + MAC_SIZE) as u64;
    let workers = thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(1)
        .clamp(1, MAX_WORKERS);
    let buffer_size = SEGMENT_SIZE * workers;
    // 三段流水线：读盘线程 -> 校验/解密线程(本线程) -> 写盘线程。
    // 缓冲区在三条线程间循环使用，读、算、写互不阻塞。
    let (free_tx, free_rx) = std::sync::mpsc::channel::<Vec<u8>>();
    for _ in 0..PIPELINE_BUFFERS {
        free_tx.send(vec![0u8; buffer_size])?;
    }
    let (read_tx, read_rx) = std::sync::mpsc::sync_channel::<(Vec<u8>, usize)>(1);
    let (work_tx, work_rx) = std::sync::mpsc::sync_channel::<(Vec<u8>, usize, usize)>(1);
    let writer_free = free_tx.clone();
    let writer = thread::spawn(move || {
        let mut pending = pending;
        let mut last = Instant::now();
        let mut accrued = 0u64;
        let result = (|| -> Result<()> {
            for (buffer, start, end) in work_rx {
                pending.write_all(&buffer[start..end])?;
                if let Some(callback) = &progress {
                    accrued += (end - start) as u64;
                    if last.elapsed() >= Duration::from_millis(120) || accrued >= 64 << 20 {
                        let delta = std::mem::take(&mut accrued);
                        last = Instant::now();
                        callback(delta);
                    }
                }
                let _ = writer_free.send(buffer);
            }
            if let Some(callback) = &progress {
                if accrued > 0 {
                    callback(std::mem::take(&mut accrued));
                }
            }
            Ok(())
        })();
        (result, pending)
    });
    let reader = thread::spawn(move || -> Result<[u8; MAC_SIZE]> {
        let mut remaining = data_length;
        while remaining > 0 {
            let mut buffer = match free_rx.recv() {
                Ok(buffer) => buffer,
                Err(_) => break,
            };
            let wanted = (remaining as usize).min(buffer.len());
            input
                .read_exact(&mut buffer[..wanted])
                .context("加密文件被截断")?;
            remaining -= wanted as u64;
            if read_tx.send((buffer, wanted)).is_err() {
                break;
            }
        }
        let mut mac = [0; MAC_SIZE];
        input
            .read_exact(&mut mac)
            .context("加密文件校验码被截断")?;
        Ok(mac)
    });
    let mut check = [0; CHECK_SIZE];
    let mut check_filled = 0usize;
    let mut skip = CHECK_SIZE as u64;
    let mut offset = 0u64;
    let mut streaming: Result<()> = Ok(());
    while let Ok((mut buffer, wanted)) = read_rx.recv() {
        let outcome = (|| -> Result<()> {
            let chunk = &mut buffer[..wanted];
            if chunk.len() >= 1 << 20 {
                hasher.update_rayon(chunk);
            } else {
                hasher.update(chunk);
            }
            let segments = chunk.len().div_ceil(SEGMENT_SIZE);
            let ciphers = (0..segments)
                .map(|index| {
                    cipher_at(
                        algorithm,
                        &key,
                        &nonce,
                        offset / block_size + (index * SEGMENT_SIZE) as u64 / block_size,
                    )
                })
                .collect::<Result<Vec<_>>>()?;
            thread::scope(|scope| {
                for (segment, mut cipher) in chunk.chunks_mut(SEGMENT_SIZE).zip(ciphers) {
                    scope.spawn(move || cipher.apply(segment));
                }
            });
            if check_filled < CHECK_SIZE {
                let consumed = (CHECK_SIZE - check_filled).min(wanted);
                check[check_filled..check_filled + consumed].copy_from_slice(&chunk[..consumed]);
                check_filled += consumed;
                if check_filled == CHECK_SIZE
                    && !check
                        .iter()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                {
                    bail!("密码不正确（快速校验未通过）。");
                }
            }
            Ok(())
        })();
        if let Err(error) = outcome {
            streaming = Err(error);
            break;
        }
        let skipped = skip.min(wanted as u64) as usize;
        skip -= skipped as u64;
        if work_tx.send((buffer, skipped, wanted)).is_err() {
            break;
        }
        offset += wanted as u64;
    }
    drop(work_tx);
    drop(read_rx);
    let (writer_result, pending) = writer.join().map_err(|_| anyhow!("写盘线程异常"))?;
    writer_result?;
    let stored_mac = reader.join().map_err(|_| anyhow!("读取线程异常"))??;
    if let Err(error) = streaming {
        return Err(error);
    }
    let computed = hasher.finalize();
    let difference = computed
        .as_bytes()
        .iter()
        .zip(stored_mac.iter())
        .fold(0u8, |difference, (left, right)| difference | (left ^ right));
    if difference != 0 {
        bail!("校验失败：密码错误或文件已损坏。");
    }
    if check_filled != CHECK_SIZE {
        bail!("加密文件不完整。");
    }
    pending.commit(output)?;
    log("Paranoia 校验通过，已还原内部 ZIP 归档。");
    Ok(())
}

fn parse_kdf_config(config: u8) -> Result<(u32, u32)> {
    let iterations = 10u32 << (config & 0x0f);
    let memory_kb = 10240u32 << (config >> 4);
    if memory_kb > 262144 || iterations > 2048 {
        bail!("KDF 参数超出支持上限，文件可能已损坏。");
    }
    Ok((iterations, memory_kb))
}

fn password_to_bytes(password: &str) -> Vec<u8> {
    let mut encoded = String::with_capacity(password.len());
    for character in password.chars() {
        if (' '..='~').contains(&character) {
            encoded.push(character);
        } else {
            encoded.push_str(&(character as u32).to_string());
        }
    }
    encoded.into_bytes()
}

fn argon2id(material: &[u8], salt: &[u8], iterations: u32, memory_kb: u32) -> Result<[u8; 256]> {
    let params = Params::new(memory_kb, iterations, 4, Some(256))
        .map_err(|error| anyhow!("Argon2id 参数错误：{error}"))?;
    let mut output = [0; 256];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(material, salt, &mut output)
        .map_err(|error| anyhow!("Argon2id 推导失败：{error}"))?;
    Ok(output)
}

#[derive(Clone, Copy)]
enum Hash {
    Skein1024,
    Sha3512,
}

impl Hash {
    fn block_size(self) -> usize {
        match self {
            Self::Skein1024 => 128,
            Self::Sha3512 => 72,
        }
    }

    fn digest(self, parts: &[&[u8]]) -> Vec<u8> {
        match self {
            Self::Skein1024 => {
                let mut hash = Skein1024::<U128>::new();
                for part in parts {
                    hash.update(part);
                }
                hash.finalize().to_vec()
            }
            Self::Sha3512 => {
                let mut hash = Sha3_512::new();
                for part in parts {
                    hash.update(part);
                }
                hash.finalize().to_vec()
            }
        }
    }

    fn hmac(self, key: &[u8], parts: &[&[u8]]) -> Vec<u8> {
        let block_size = self.block_size();
        let hashed;
        let key = if key.len() > block_size {
            hashed = self.digest(&[key]);
            hashed.as_slice()
        } else {
            key
        };
        let mut inner_pad = [0x36; 128];
        let mut outer_pad = [0x5c; 128];
        for (index, byte) in key.iter().enumerate() {
            inner_pad[index] ^= byte;
            outer_pad[index] ^= byte;
        }
        let mut inner_parts = Vec::with_capacity(parts.len() + 1);
        inner_parts.push(&inner_pad[..block_size]);
        inner_parts.extend_from_slice(parts);
        let inner = self.digest(&inner_parts);
        self.digest(&[&outer_pad[..block_size], &inner])
    }
}

fn hkdf(hash: Hash, ikm: &[u8], salt: &[u8], info: &[u8], length: usize) -> Vec<u8> {
    let prk = hash.hmac(salt, &[ikm]);
    let mut previous = Vec::new();
    let mut output = Vec::with_capacity(length);
    let mut index = 1u8;
    while output.len() < length {
        previous = hash.hmac(&prk, &[&previous, info, &[index]]);
        let wanted = previous.len().min(length - output.len());
        output.extend_from_slice(&previous[..wanted]);
        index = index.wrapping_add(1);
    }
    output
}

struct Ctr<C: BlockEncrypt> {
    cipher: C,
    counter: Block<C>,
    pending: Block<C>,
    used: usize,
}

impl<C: BlockEncrypt + KeyInit> Ctr<C> {
    fn new(key: &[u8], nonce: &[u8]) -> Result<Self> {
        let cipher = C::new_from_slice(key).map_err(|_| anyhow!("CTR 密钥长度错误"))?;
        let mut counter = Block::<C>::default();
        if nonce.len() != counter.len() {
            bail!("CTR nonce 长度错误");
        }
        counter.copy_from_slice(nonce);
        let used = counter.len();
        Ok(Self {
            cipher,
            counter,
            pending: Block::<C>::default(),
            used,
        })
    }

    /// Builds a keystream state positioned at an absolute 64-bit block offset.
    fn at(key: &[u8], nonce: &[u8], block: u64) -> Result<Self> {
        let mut state = Self::new(key, nonce)?;
        state.seek_blocks(block);
        Ok(state)
    }

    /// Advances the big-endian counter by `blocks` blocks.
    fn seek_blocks(&mut self, mut blocks: u64) {
        let mut carry = 0u16;
        for byte in self.counter.iter_mut().rev() {
            let sum = u16::from(*byte) + (blocks & 0xff) as u16 + carry;
            *byte = sum as u8;
            carry = sum >> 8;
            blocks >>= 8;
            if blocks == 0 && carry == 0 {
                break;
            }
        }
        self.used = self.counter.len();
    }

    fn apply(&mut self, mut data: &mut [u8]) {
        let block_size = self.counter.len();
        if self.used < block_size {
            let take = (block_size - self.used).min(data.len());
            for (byte, key) in data[..take]
                .iter_mut()
                .zip(&self.pending[self.used..self.used + take])
            {
                *byte ^= key;
            }
            self.used += take;
            data = &mut data[take..];
        }
        let mut blocks: [Block<C>; 64] = std::array::from_fn(|_| Block::<C>::default());
        while !data.is_empty() {
            let bytes = data.len().min(block_size * blocks.len());
            let count = (bytes + block_size - 1) / block_size;
            for block in &mut blocks[..count] {
                block.copy_from_slice(&self.counter);
                for byte in self.counter.iter_mut().rev() {
                    *byte = byte.wrapping_add(1);
                    if *byte != 0 {
                        break;
                    }
                }
            }
            self.cipher.encrypt_blocks(&mut blocks[..count]);
            for (chunk, block) in data[..bytes].chunks_mut(block_size).zip(&blocks[..count]) {
                for (byte, key) in chunk.iter_mut().zip(block) {
                    *byte ^= key;
                }
            }
            let tail = bytes % block_size;
            if tail != 0 {
                self.pending.copy_from_slice(&blocks[count - 1]);
                self.used = tail;
            } else {
                self.used = block_size;
            }
            data = &mut data[bytes..];
        }
    }
}

enum CtrCipher {
    Aes(Ctr<Aes256>),
    Blowfish(Box<Ctr<Blowfish>>),
}

fn cipher_at(algorithm: u8, key: &[u8], nonce: &[u8], block: u64) -> Result<CtrCipher> {
    Ok(match algorithm {
        0 => CtrCipher::Aes(Ctr::<Aes256>::at(key, nonce, block)?),
        _ => CtrCipher::Blowfish(Box::new(Ctr::<Blowfish>::at(key, nonce, block)?)),
    })
}

impl CtrCipher {
    fn apply(&mut self, bytes: &mut [u8]) {
        match self {
            Self::Aes(cipher) => cipher.apply(bytes),
            Self::Blowfish(cipher) => cipher.apply(bytes),
        }
    }
}

struct PendingOutput {
    path: PathBuf,
    file: Option<File>,
    committed: bool,
    written: u64,
}

impl PendingOutput {
    fn new(output: &Path, expected: u64) -> Result<Self> {
        let mut name = output
            .file_name()
            .context("输出路径缺少文件名")?
            .to_os_string();
        name.push(format!(".{}.unverified", uuid::Uuid::new_v4()));
        let path = output.with_file_name(name);
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // FILE_FLAG_SEQUENTIAL_SCAN：一次性顺序写，提示系统提前回收缓存。
            options.custom_flags(0x0800_0000);
        }
        let file = options
            .open(&path)
            .with_context(|| format!("创建待校验输出：{}", output.display()))?;
        // 预分配最终长度，避免 NTFS 在写入过程中反复扩展文件。
        let _ = file.set_len(expected);
        Ok(Self {
            path,
            file: Some(file),
            committed: false,
            written: 0,
        })
    }

    fn write_all(&mut self, bytes: &[u8]) -> Result<()> {
        self.file
            .as_mut()
            .unwrap()
            .write_all(bytes)
            .context("写入待校验归档")?;
        self.written += bytes.len() as u64;
        Ok(())
    }

    fn commit(mut self, output: &Path) -> Result<()> {
        {
            let file = self.file.as_mut().unwrap();
            let _ = file.set_len(self.written);
            file.flush().context("刷新已校验归档")?;
        }
        drop(self.file.take());
        fs::rename(&self.path, output)
            .with_context(|| format!("保存已校验归档：{}", output.display()))?;
        self.committed = true;
        Ok(())
    }
}

impl Drop for PendingOutput {
    fn drop(&mut self) {
        drop(self.file.take());
        if !self.committed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(text: &str) -> Vec<u8> {
        assert_eq!(text.len() % 2, 0);
        text.as_bytes()
            .chunks_exact(2)
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect()
    }

    #[test]
    fn codepoint_password_encoding_matches_reference() {
        assert_eq!(password_to_bytes("A爱坤😀\u{1}~"), b"A29233223721285121~");
        assert_eq!(
            password_to_bytes("\0\n\r\t\u{7f}\u{80}\u{10ffff}"),
            b"0101391271281114111"
        );
        assert_eq!(password_to_bytes(" ~!abc123"), b" ~!abc123");
        assert!(password_to_bytes("").is_empty());
    }

    #[test]
    fn kdf_limits_match_reference() {
        // The read-only C# ParseKdfConfig API was checked for all 256 bytes:
        // exactly 40 configurations are accepted, with fixed parallelism 4.
        let mut accepted = 0;
        for config in 0..=u8::MAX {
            let iterations = 10 * 2u32.pow(u32::from(config & 0x0f));
            let memory_kb = 10240 * 2u32.pow(u32::from(config >> 4));
            if iterations <= 2048 && memory_kb <= 262144 {
                assert_eq!(parse_kdf_config(config).unwrap(), (iterations, memory_kb));
                accepted += 1;
            } else {
                assert!(parse_kdf_config(config).is_err());
            }
        }
        assert_eq!(accepted, 40);
    }

    // Known answers captured from the read-only C# ParanoiaV4 reflection API.
    #[test]
    fn reference_skein_argon_and_sha3_derivation() {
        let material = hkdf(
            Hash::Skein1024,
            &password_to_bytes("A爱坤😀\u{1}~"),
            b"memorySalt",
            b"memoryInfo",
            256,
        );
        assert_eq!(material, hex(concat!(
            "321828B87F32978220446CA16D518B0AB6D03717099155DFBBD94296FE7F01D0EAD73E3B13662000CA42220EA498AFD55A4A0670F85A5DADB81912222EA0547A68",
            "DC68A30DF1D45CBAB82A7983F20F897F5FA4BC665772477FC1317E11EE63A259D9F8512D7376868E14D19703B760B746665E48C31E91A6E945CD10E2F2EBA168",
            "98F126936E453D861B1478EE75BDE106BAC47F80FB061365158F3E33878481121BB1D236BCAF4EC0E75BAACDEFD6E321E59978F78F9135A568E85FBE17733B9FB6F",
            "B767F7358CDC2C0DD54B90FCC0846BE305D6FBA90D81C81490327136FF317FF80CA492EDE0A8F64F3898DAFAA3647C9D43EA913A1E88435DCE86F21EEB5"
        )));
        let salt: Vec<u8> = (0..32).collect();
        let argon = argon2id(&material, &salt, 10, 10240).unwrap();
        assert_eq!(argon.as_slice(), hex(concat!(
            "96AEE8265B633DF0A43D4DBBE1AE997E2CAA6ADAB379EEA95F1B54CE5AB9FCA2519628E8EA1411AB0ADA3BC747052A5C21CAF61CBF1E71623C259B7734ADD722",
            "178094ED18266F2B10A6A2A74125AA8A9381583F08FC476AEC6EEC2839ADE6EE5B9D26DAD27483533C8B811804A6A5ED675EE0BEB0978B2D5ED4791B4F6C47F",
            "68A05A1954D82AD712A555184ED21B522542518B259A8FDC645B90E39BC0A75E2DCF3B72C350877FC8010C678863480FFAA5CC781543AEA6C490CFE422FF5CC7F",
            "889CE3630ADA5B23C6D3539524B7039DB84FAFA8A08D627E2D45B11239248681F4DBEEADF05059DAABF691AF643F595F2F639F7AAEB340AD1AE554DDCA8F110B"
        )));
        assert_eq!(
            hkdf(Hash::Sha3512, &argon, b"encKeySalt", b"encKeyInfo", 32),
            hex("92FFBEDF729DBF8655459D2BCAF8F53AE3FA1A29EFF2288829163F40719E0FDD")
        );
        assert_eq!(
            hkdf(Hash::Sha3512, &argon, b"nonceSalt", b"nonceInfo", 16),
            hex("9723B3E148C7E6CB7A387E603A96CC41")
        );
    }

    #[test]
    fn reference_long_unicode_password() {
        let material = hkdf(
            Hash::Skein1024,
            &password_to_bytes(&"爱😀".repeat(40)),
            b"memorySalt",
            b"memoryInfo",
            256,
        );
        assert_eq!(material, hex(concat!(
            "55737D43171888112452288E2BF9B6F14A90DC21FF3F2014EEC237972C48DBB62A5CAECA8CB9A40CE4691CA615866D172FFF7786B9E39EC466410345158293D89",
            "4C029D54EDBDBABCDF5C7F02C3E10BF54A7B9879EBDA73BE17652C3F08E69917C502B8AA30AF477FF7DBC749524DD889FC3A42EC482B7B12F3094D9FA33F636F0",
            "43FBFC3C8E736D9E16380D297216F75252098D5B2732E8FF9F1B521C725C47F18104CF605C481F12AC59BC89B418263D715728BD1798A8766A016FDD8CDBD50D6",
            "1FFDDDAAAD39CDC7B9F90772998A1EC9D82040A0B72FE3520CB013221192BD8A525DED0C5BB85BC5B45F8F8AC44BCF3A7FFDE5806532CAE41434094E2D01B"
        )));
    }

    #[test]
    fn nist_aes256_ctr_big_endian_and_fragmented_reads() {
        let key = hex("603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4");
        let nonce = hex("f0f1f2f3f4f5f6f7f8f9fafbfcfdfeff");
        let plain = hex(concat!(
            "6bc1bee22e409f96e93d7e117393172a",
            "ae2d8a571e03ac9c9eb76fac45af8e51",
            "30c81c46a35ce411e5fbc1191a0a52ef",
            "f69f2445df4f9b17ad2b417be66c3710"
        ));
        let expected = hex(concat!(
            "601ec313775789a5b7a7f504bbf3d228",
            "f443e3ca4d62b59aca84e990cacaf5c5",
            "2b0930daa23de94ce87017ba2d84988d",
            "dfc9c58db67aada613c2dd08457941a6"
        ));
        let mut whole = plain.clone();
        Ctr::<Aes256>::new(&key, &nonce).unwrap().apply(&mut whole);
        assert_eq!(whole, expected);
        for chunk_size in [1, 3, 7, 15, 16, 17, 31, 64] {
            let mut chunks = plain.clone();
            let mut ctr = Ctr::<Aes256>::new(&key, &nonce).unwrap();
            for chunk in chunks.chunks_mut(chunk_size) {
                ctr.apply(chunk);
                ctr.apply(&mut []);
            }
            assert_eq!(chunks, expected);
        }
    }

    #[test]
    fn reference_ctr_wrap_and_batch_boundaries() {
        fn verify<C: BlockEncrypt + KeyInit>(
            key_size: usize,
            block_size: usize,
            expected_hash: &str,
        ) {
            // BouncyCastle SicBlockCipher reference: key bytes 0..key_size,
            // a full-width FF nonce, and 65 blocks + 3 bytes of i mod 256.
            // The first increment wraps the entire big-endian counter.
            let key: Vec<u8> = (0..key_size).map(|index| index as u8).collect();
            let nonce = vec![0xff; block_size];
            let plain: Vec<u8> = (0..block_size * 65 + 3).map(|index| index as u8).collect();
            let mut whole = plain.clone();
            Ctr::<C>::new(&key, &nonce).unwrap().apply(&mut whole);
            assert_eq!(Hash::Sha3512.digest(&[&whole]), hex(expected_hash));
            for chunk_size in [
                1,
                3,
                7,
                block_size - 1,
                block_size,
                block_size + 1,
                block_size * 64 - 1,
                block_size * 64,
                block_size * 64 + 1,
            ] {
                let mut chunks = plain.clone();
                let mut ctr = Ctr::<C>::new(&key, &nonce).unwrap();
                for chunk in chunks.chunks_mut(chunk_size) {
                    ctr.apply(chunk);
                    ctr.apply(&mut []);
                }
                assert_eq!(chunks, whole, "CTR chunk size {chunk_size}");
            }
        }
        verify::<Aes256>(
            32,
            16,
            concat!(
                "E656C5F36FB0F3F0788D651350FDF21AB7C259B5B4C8E0E0D5BD9760B54B93C84",
                "7837DBA8A42C989653EADF7D465323F94CE586B058936C245499E742DE58275"
            ),
        );
        verify::<Blowfish>(
            56,
            8,
            concat!(
                "BE8D9F7C4E8C85BAE155539A5F466761AC1D775D14628005D67764814A4C1BB7",
                "897C2932E8019E1B0453E4498492B056C7799FA99A6F519D7906CADE412956E5"
            ),
        );
    }

    #[test]
    fn ctr_seek_matches_sequential_stream() {
        let key: Vec<u8> = (0..56).map(|index| index as u8).collect();
        let nonce: Vec<u8> = (0..8).map(|index| index as u8).collect();
        let mut whole = vec![0u8; 8 * 9 + 3];
        Ctr::<Blowfish>::new(&key, &nonce)
            .unwrap()
            .apply(&mut whole);
        for block in 0..9u64 {
            let end = ((block + 1) as usize * 8).min(whole.len());
            let start = block as usize * 8;
            let mut part = vec![0u8; end - start];
            Ctr::<Blowfish>::at(&key, &nonce, block)
                .unwrap()
                .apply(&mut part);
            assert_eq!(part, whole[start..end], "block {block}");
        }
    }
}
