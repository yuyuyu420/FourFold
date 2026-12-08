using System.Security.Cryptography;
using System.Text;
using Blake3;
using Org.BouncyCastle.Crypto;
using Org.BouncyCastle.Crypto.Digests;
using Org.BouncyCastle.Crypto.Engines;
using Org.BouncyCastle.Crypto.Parameters;

namespace FourLayerExtractor;

internal static class ParanoiaV4
{
    public const int HeaderSize = 8;
    public const int SaltSize = 32;
    public const int CheckCodeSize = 32;
    public const int MacSize = 32;

    private static readonly byte[] Magic = Encoding.ASCII.GetBytes("SSEFE");

    public static bool IsParanoia(string path)
    {
        try
        {
            using var stream = File.OpenRead(path);
            var header = new byte[HeaderSize];
            if (stream.Read(header, 0, HeaderSize) < HeaderSize) return false;
            if (!header.AsSpan(0, 5).SequenceEqual(Magic)) return false;
            var version = header[5];
            return version == 3 || version == 4;
        }
        catch
        {
            return false;
        }
    }

    public static void DecryptToFile(string encryptedPath, string password, string outputPath, Action<string>? log = null)
    {
        using var input = new FileStream(encryptedPath, FileMode.Open, FileAccess.Read, FileShare.Read, 1 << 20);
        var totalLength = input.Length;
        if (totalLength < HeaderSize + SaltSize + CheckCodeSize + MacSize)
            throw new InvalidDataException("文件太小，不是有效的 Paranoia / S.S.E. 加密文件。");

        var header = new byte[HeaderSize];
        ReadExactly(input, header);
        if (!header.AsSpan(0, 5).SequenceEqual(Magic))
            throw new InvalidDataException("不是 Paranoia / S.S.E. 加密文件。");
        var version = header[5];
        if (version != 3 && version != 4)
            throw new InvalidDataException("不支持的 Paranoia 格式版本：" + version);
        var algorithmCode = header[6];
        var (keySize, nonceSize, algorithmName) = algorithmCode switch
        {
            0 => (32, 16, "AES-256"),
            6 => (56, 8, "Blowfish-448"),
            _ => throw new InvalidDataException(
                $"暂不支持该 Paranoia 算法（代码 {algorithmCode}）。当前支持：0=AES-256、6=Blowfish-448。")
        };

        var salt = new byte[SaltSize];
        ReadExactly(input, salt);
        var (iterations, memoryKb, parallelism) = ParseKdfConfig(header[7]);
        log?.Invoke($"Paranoia v{version} · {algorithmName}-CTR · Argon2id t={iterations} m={memoryKb}kB");

        var passwordBytes = PasswordToBytes(password);
        var l0 = Hkdf(new Skein1024DigestFactory(), 128, 128, passwordBytes, Encoding.UTF8.GetBytes("memorySalt"), Encoding.UTF8.GetBytes("memoryInfo"), 256);
        log?.Invoke("正在进行 Argon2id 密钥推导，内存型 KDF 需要一点时间…");
        var argon = Argon2id(l0, salt, iterations, memoryKb, parallelism, 256);

        var encKey = Hkdf(new Sha3512DigestFactory(), 72, 64, argon, Encoding.UTF8.GetBytes("encKeySalt"), Encoding.UTF8.GetBytes("encKeyInfo"), keySize);
        var macKey = Hkdf(new Sha3512DigestFactory(), 72, 64, argon, Encoding.UTF8.GetBytes("authKeySalt"), Encoding.UTF8.GetBytes("authKeyInfo"), 32);
        var nonce = Hkdf(new Sha3512DigestFactory(), 72, 64, argon, Encoding.UTF8.GetBytes("nonceSalt"), Encoding.UTF8.GetBytes("nonceInfo"), nonceSize);

        var ciphertextLength = totalLength - HeaderSize - SaltSize - MacSize;
        using ICtrCipher cipher = algorithmCode == 0
            ? new AesCtrCipher(encKey, nonce)
            : new BlockCtrCipher(new BlowfishEngine(), encKey, nonce);
        var hasher = Hasher.NewKeyed(macKey);
        hasher.Update(nonce);
        hasher.Update(header);
        hasher.Update(salt);

        var buffer = new byte[1 << 20];
        long remaining = ciphertextLength;
        var checkCode = new byte[CheckCodeSize];
        var checkCodeFilled = 0;

        using (var output = new FileStream(outputPath, FileMode.Create, FileAccess.Write, FileShare.None, 1 << 20))
        {
            while (remaining > 0)
            {
                var wanted = (int)Math.Min(buffer.Length, remaining);
                var read = input.Read(buffer, 0, wanted);
                if (read <= 0) throw new EndOfStreamException("加密文件被截断。");

                hasher.Update(buffer.AsSpan(0, read));
                cipher.Transform(buffer.AsSpan(0, read), buffer.AsSpan(0, read));

                var consumed = 0;
                if (checkCodeFilled < CheckCodeSize)
                {
                    consumed = Math.Min(CheckCodeSize - checkCodeFilled, read);
                    Buffer.BlockCopy(buffer, 0, checkCode, checkCodeFilled, consumed);
                    checkCodeFilled += consumed;
                    if (checkCodeFilled == CheckCodeSize) ValidateCheckCode(checkCode);
                }
                if (read > consumed) output.Write(buffer, consumed, read - consumed);
                remaining -= read;
            }

            var storedMac = new byte[MacSize];
            ReadExactly(input, storedMac);
            var computed = hasher.Finalize().AsSpan().ToArray();
            if (!CryptographicEquals(computed, storedMac))
                throw new InvalidDataException("校验失败：密码错误或文件已损坏。");
            output.Flush();
        }

        if (checkCodeFilled != CheckCodeSize)
            throw new InvalidDataException("加密文件不完整。");

        log?.Invoke("Paranoia 校验通过，已还原内部 ZIP 归档。");
    }

    private static void ValidateCheckCode(byte[] checkCode)
    {
        foreach (var value in checkCode)
        {
            var lower = value >= (byte)'a' && value <= (byte)'z';
            var digit = value >= (byte)'0' && value <= (byte)'9';
            if (!lower && !digit)
                throw new InvalidDataException("密码不正确（快速校验未通过）。");
        }
    }

    private static bool CryptographicEquals(byte[] left, byte[] right)
    {
        if (left.Length != right.Length) return false;
        var difference = 0;
        for (var i = 0; i < left.Length; i++) difference |= left[i] ^ right[i];
        return difference == 0;
    }

    private static (int Iterations, int MemoryKb, int Parallelism) ParseKdfConfig(byte config)
    {
        var tMultiplier = config & 0x0F;
        var mMultiplier = (config >> 4) & 0x0F;
        var iterations = 10 * (1 << tMultiplier);
        var memoryKb = 10240 * (1 << mMultiplier);
        if (memoryKb > 262144 || iterations > 2048)
            throw new InvalidDataException("KDF 参数超出安全上限，文件可能已损坏。");
        return (iterations, memoryKb, 4);
    }

    private static byte[] PasswordToBytes(string password)
    {
        var builder = new StringBuilder(password.Length);
        for (var i = 0; i < password.Length; i++)
        {
            var codePoint = char.ConvertToUtf32(password, i);
            if (codePoint < 32 || codePoint > 126) builder.Append(codePoint.ToString(System.Globalization.CultureInfo.InvariantCulture));
            else builder.Append((char)codePoint);
            if (codePoint > 0xFFFF) i++;
        }
        return Encoding.UTF8.GetBytes(builder.ToString());
    }

    private static byte[] Argon2id(byte[] material, byte[] salt, int iterations, int memoryKb, int parallelism, int length)
    {
        var argon = new Konscious.Security.Cryptography.Argon2id(material)
        {
            Salt = salt,
            Iterations = iterations,
            MemorySize = memoryKb,
            DegreeOfParallelism = parallelism
        };
        return argon.GetBytes(length);
    }

    private static byte[] Hkdf(IDigestFactory factory, int blockSize, int hashLength, byte[] ikm, byte[] salt, byte[] info, int outputLength)
    {
        var prk = Hmac(factory, blockSize, salt, ikm);
        var blocks = (outputLength + hashLength - 1) / hashLength;
        var okm = new byte[blocks * hashLength];
        var previous = Array.Empty<byte>();
        for (var i = 1; i <= blocks; i++)
        {
            var input = new byte[previous.Length + info.Length + 1];
            Buffer.BlockCopy(previous, 0, input, 0, previous.Length);
            Buffer.BlockCopy(info, 0, input, previous.Length, info.Length);
            input[^1] = (byte)i;
            previous = Hmac(factory, blockSize, prk, input);
            Buffer.BlockCopy(previous, 0, okm, (i - 1) * hashLength, hashLength);
        }
        return okm.AsSpan(0, outputLength).ToArray();
    }

    private static byte[] Hmac(IDigestFactory factory, int blockSize, byte[] key, byte[] data)
    {
        if (key.Length > blockSize) key = Hash(factory, key);
        var padded = new byte[blockSize];
        Buffer.BlockCopy(key, 0, padded, 0, key.Length);
        var inner = new byte[blockSize + data.Length];
        var outer = new byte[blockSize + 64];
        for (var i = 0; i < blockSize; i++)
        {
            inner[i] = (byte)(padded[i] ^ 0x36);
            outer[i] = (byte)(padded[i] ^ 0x5C);
        }
        Buffer.BlockCopy(data, 0, inner, blockSize, data.Length);
        var innerHash = Hash(factory, inner);
        var outerInput = new byte[blockSize + innerHash.Length];
        Buffer.BlockCopy(outer, 0, outerInput, 0, blockSize);
        Buffer.BlockCopy(innerHash, 0, outerInput, blockSize, innerHash.Length);
        return Hash(factory, outerInput);
    }

    private static byte[] Hash(IDigestFactory factory, byte[] data)
    {
        var digest = factory.Create();
        var result = new byte[digest.GetDigestSize()];
        digest.BlockUpdate(data, 0, data.Length);
        digest.DoFinal(result, 0);
        return result;
    }

    private static void ReadExactly(Stream stream, byte[] buffer)
    {
        var offset = 0;
        while (offset < buffer.Length)
        {
            var read = stream.Read(buffer, offset, buffer.Length - offset);
            if (read <= 0) throw new EndOfStreamException("加密文件被截断。");
            offset += read;
        }
    }

    internal interface IDigestFactory
    {
        IDigest Create();
    }

    private sealed class Skein1024DigestFactory : IDigestFactory
    {
        public IDigest Create() => new SkeinDigest(1024, 1024);
    }

    private sealed class Sha3512DigestFactory : IDigestFactory
    {
        public IDigest Create() => new Sha3Digest(512);
    }

    private interface ICtrCipher : IDisposable
    {
        void Transform(ReadOnlySpan<byte> input, Span<byte> output);
    }

    /// <summary>任意分组长度分组密码的 CTR 模式（大端计数器），用于 Blowfish-448 等非 AES 算法。</summary>
    private sealed class BlockCtrCipher : ICtrCipher
    {
        private readonly IBlockCipher _engine;
        private readonly byte[] _counter;
        private readonly int _blockSize;
        private byte[] _counters = Array.Empty<byte>();
        private byte[] _keyStream = Array.Empty<byte>();

        public BlockCtrCipher(IBlockCipher engine, byte[] key, byte[] nonce)
        {
            _engine = engine;
            _engine.Init(true, new KeyParameter(key));
            _blockSize = engine.GetBlockSize();
            if (nonce.Length != _blockSize)
                throw new InvalidDataException("Paranoia 文件的 nonce 长度与算法分组长度不一致。");
            _counter = (byte[])nonce.Clone();
        }

        public void Transform(ReadOnlySpan<byte> input, Span<byte> output)
        {
            var blocks = (input.Length + _blockSize - 1) / _blockSize;
            if (blocks == 0) return;
            EnsureCapacity(blocks);

            for (var i = 0; i < blocks; i++)
            {
                Buffer.BlockCopy(_counter, 0, _counters, i * _blockSize, _blockSize);
                Increment();
            }

            for (var i = 0; i < blocks; i++)
                _engine.ProcessBlock(_counters, i * _blockSize, _keyStream, i * _blockSize);

            for (var i = 0; i < input.Length; i++)
                output[i] = (byte)(input[i] ^ _keyStream[i]);
        }

        private void Increment()
        {
            for (var i = _blockSize - 1; i >= 0; i--)
                if (++_counter[i] != 0) break;
        }

        private void EnsureCapacity(int blocks)
        {
            var bytes = blocks * _blockSize;
            if (_counters.Length >= bytes) return;
            _counters = new byte[bytes];
            _keyStream = new byte[bytes];
        }

        public void Dispose()
        {
        }
    }

    private sealed class AesCtrCipher : ICtrCipher
    {
        private readonly Aes _aes;
        private readonly ICryptoTransform _encryptor;
        private byte[] _counter;
        private byte[] _counters = Array.Empty<byte>();
        private byte[] _keyStream = Array.Empty<byte>();

        public AesCtrCipher(byte[] key, byte[] nonce)
        {
            _aes = Aes.Create();
            _aes.Key = key;
            _aes.Mode = CipherMode.ECB;
            _aes.Padding = PaddingMode.None;
            _encryptor = _aes.CreateEncryptor();
            _counter = (byte[])nonce.Clone();
        }

        public void Transform(ReadOnlySpan<byte> input, Span<byte> output)
        {
            var blocks = (input.Length + 15) / 16;
            if (blocks == 0) return;
            EnsureCapacity(blocks);

            for (var i = 0; i < blocks; i++)
            {
                Buffer.BlockCopy(_counter, 0, _counters, i * 16, 16);
                Increment();
            }

            _encryptor.TransformBlock(_counters, 0, blocks * 16, _keyStream, 0);
            for (var i = 0; i < input.Length; i++)
                output[i] = (byte)(input[i] ^ _keyStream[i]);
        }

        private void Increment()
        {
            for (var i = 15; i >= 0; i--)
                if (++_counter[i] != 0) break;
        }

        private void EnsureCapacity(int blocks)
        {
            var bytes = blocks * 16;
            if (_counters.Length >= bytes) return;
            _counters = new byte[bytes];
            _keyStream = new byte[bytes];
        }

        public void Dispose()
        {
            _encryptor.Dispose();
            _aes.Dispose();
        }
    }
}
