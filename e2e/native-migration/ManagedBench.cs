using System.Diagnostics;
using System.IO.Compression;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Windows.Forms;
using Blake3;
using Org.BouncyCastle.Crypto;
using Org.BouncyCastle.Crypto.Engines;
using Org.BouncyCastle.Crypto.Modes;
using Org.BouncyCastle.Crypto.Parameters;

internal static class ManagedBench
{
    private static readonly Assembly Production = Assembly.LoadFrom(Path.Combine(AppContext.BaseDirectory, "FourLayerExtractor.dll"));
    private static readonly Type Crypto = Production.GetType("FourLayerExtractor.ParanoiaV4")!;
    private static readonly Type FormType = Production.GetType("FourLayerExtractor.ExtractorForm")!;
    private static int _exit;
    [STAThread]
    public static int Main(string[] args)
    {
        Console.InputEncoding = new UTF8Encoding(false);
        Console.OutputEncoding = new UTF8Encoding(false);
        try
        {
            if (args[0] == "generate") { Generate(args[1]); return 0; }
            using var options = JsonDocument.Parse(Console.In.ReadToEnd());
            var password = options.RootElement.TryGetProperty("password", out var passwordValue) ? passwordValue.GetString() ?? "" : "";
            var repeat = options.RootElement.TryGetProperty("repeat", out var repeatValue) ? repeatValue.GetInt32() : 1;
            if (args[0] == "decrypt")
            {
                var times = new List<double>();
                for (var i = 0; i < repeat; i++)
                {
                    var watch = Stopwatch.StartNew();
                    Crypto.GetMethod("DecryptToFile")!.Invoke(null, new object?[] { args[1], password, args[2], null });
                    times.Add(watch.Elapsed.TotalMilliseconds);
                }
                Console.WriteLine(JsonSerializer.Serialize(new { implementation = "C# .NET 8", milliseconds = times, bytes = new FileInfo(args[2]).Length }));
                return 0;
            }
            if (args[0] == "extract")
            {
                Application.EnableVisualStyles();
                using var form = (Form)Activator.CreateInstance(FormType, true)!;
                form.Shown += async (_, _) =>
                {
                    try
                    {
                        Directory.CreateDirectory(args[3]);
                        var total = Stopwatch.StartNew();
                        var engineRoot = Path.Combine(args[3], ".FourLayerExtractor-engine");
                        var pea = (string)FormType.GetMethod("EnsurePeaZipAvailable", BindingFlags.Static | BindingFlags.NonPublic)!.Invoke(null, new object[] { engineRoot })!;
                        var seven = Path.Combine(Path.GetDirectoryName(pea)!, "res", "bin", "7z", "7z.exe");
                        var prepareMs = total.Elapsed.TotalMilliseconds;
                        var layerType = FormType.GetNestedType("LayerPlan", BindingFlags.NonPublic)!;
                        var engineType = FormType.GetNestedType("LayerEngine", BindingFlags.NonPublic)!;
                        var count = int.Parse(args[4]);
                        var plan = Array.CreateInstance(layerType, count);
                        for (var i = 0; i < count; i++) plan.SetValue(Activator.CreateInstance(layerType, new object[] { i + 1, Enum.ToObject(engineType, i == 0 ? 3 : 0), i == 0 ? password : "" }), i);
                        var stage = Stopwatch.StartNew();
                        await (Task)FormType.GetMethod("ExtractChainAsync", BindingFlags.Instance | BindingFlags.NonPublic)!.Invoke(form, new object[] { pea, seven, args[1], args[2], args[3], plan })!;
                        var extractMs = stage.Elapsed.TotalMilliseconds;
                        var cleanup = Stopwatch.StartNew();
                        Directory.Delete(engineRoot, true);
                        Console.WriteLine(JsonSerializer.Serialize(new { implementation = "C# .NET 8", prepare_ms = prepareMs, extract_ms = extractMs, cleanup_ms = cleanup.Elapsed.TotalMilliseconds, total_ms = total.Elapsed.TotalMilliseconds }));
                    }
                    catch (Exception ex) { _exit = 1; Console.Error.WriteLine(ex); }
                    finally { form.Close(); }
                };
                Application.Run(form); return _exit;
            }
            throw new ArgumentException("Unknown mode");
        }
        catch (Exception ex) { Console.Error.WriteLine(ex.InnerException ?? ex); return 1; }
    }
    private static void Generate(string directory)
    {
        directory = Path.GetFullPath(directory);
        Directory.CreateDirectory(directory);
        var cases = new List<object>();
        foreach (var fixture in new[] {
            (Name:"aes-v3-unicode-2m",Version:(byte)3,Algorithm:(byte)0,Mib:2,Password:"中文🔑 测试密码",Prefix:false),
            (Name:"aes-v4-64m",Version:(byte)4,Algorithm:(byte)0,Mib:64,Password:"native-benchmark-2026",Prefix:false),
            (Name:"blowfish-v4-8m",Version:(byte)4,Algorithm:(byte)6,Mib:8,Password:"native-benchmark-2026",Prefix:false),
            (Name:"two-layer-aes-8m",Version:(byte)4,Algorithm:(byte)0,Mib:8,Password:"native-benchmark-2026",Prefix:true) })
        {
            var payload = new byte[fixture.Mib * 1024 * 1024 + 113]; RandomNumberGenerator.Fill(payload);
            var inner = Zip("最终内容.bin", payload);
            if (fixture.Prefix) { var prefix = new byte[131072]; RandomNumberGenerator.Fill(prefix); inner = Zip("second.mp4", prefix.Concat(inner).ToArray()); }
            var plaintext = Path.Combine(directory, fixture.Name + ".zip"); File.WriteAllBytes(plaintext, inner);
            var encrypted = Path.Combine(directory, fixture.Name + ".enc");
            Encrypt(encrypted, inner, fixture.Password, fixture.Version, fixture.Algorithm);
            var hash = Convert.ToHexString(SHA256.HashData(inner)).ToLowerInvariant();
            cases.Add(new { name=fixture.Name, input=encrypted, expected=plaintext, password=fixture.Password, sha256=hash, payload_sha256=Convert.ToHexString(SHA256.HashData(payload)).ToLowerInvariant(), bytes=inner.Length, version=fixture.Version, algorithm=fixture.Algorithm, chain=fixture.Prefix });
            Console.WriteLine("Generated " + fixture.Name);
        }
        File.WriteAllText(Path.Combine(directory, "fixtures.json"), JsonSerializer.Serialize(cases, new JsonSerializerOptions { WriteIndented = true }));
    }
    private static byte[] Zip(string name, byte[] content)
    {
        using var memory = new MemoryStream();
        using (var archive = new ZipArchive(memory, ZipArchiveMode.Create, true)) using (var stream = archive.CreateEntry(name, CompressionLevel.NoCompression).Open()) stream.Write(content);
        return memory.ToArray();
    }
    private static byte[] Invoke(string method, params object[] arguments) => (byte[])Crypto.GetMethod(method, BindingFlags.NonPublic | BindingFlags.Static)!.Invoke(null, arguments)!;
    private static void Encrypt(string file, byte[] content, string password, byte version, byte algorithm)
    {
        var header = new byte[] { (byte)'S',(byte)'S',(byte)'E',(byte)'F',(byte)'E',version,algorithm,0 };
        var salt=RandomNumberGenerator.GetBytes(32);
        var skein=Activator.CreateInstance(Crypto.GetNestedType("Skein1024DigestFactory",BindingFlags.NonPublic)!,true)!;
        var sha3=Activator.CreateInstance(Crypto.GetNestedType("Sha3512DigestFactory",BindingFlags.NonPublic)!,true)!;
        var l0=Invoke("Hkdf",skein,128,128,Invoke("PasswordToBytes",password),Encoding.UTF8.GetBytes("memorySalt"),Encoding.UTF8.GetBytes("memoryInfo"),256);
        var argon=Invoke("Argon2id",l0,salt,10,10240,4,256);
        byte[] Derive(string label,int size)=>Invoke("Hkdf",sha3,72,64,argon,Encoding.UTF8.GetBytes(label+"Salt"),Encoding.UTF8.GetBytes(label+"Info"),size);
        var key=Derive("encKey",algorithm==0?32:56);var macKey=Derive("authKey",32);var nonce=Derive("nonce",algorithm==0?16:8);
        var plain=Encoding.ASCII.GetBytes("0123456789abcdefghijklmnopqrstuv").Concat(content).ToArray();
        IBlockCipher block=algorithm==0?new AesEngine():new BlowfishEngine();var cipher=new SicBlockCipher(block);cipher.Init(true,new ParametersWithIV(new KeyParameter(key),nonce));
        var size=block.GetBlockSize();var padded=new byte[(plain.Length+size-1)/size*size];plain.CopyTo(padded,0);var encrypted=new byte[padded.Length];
        for(var offset=0;offset<padded.Length;offset+=size)cipher.ProcessBlock(padded,offset,encrypted,offset);
        var ciphertext=encrypted.AsSpan(0,plain.Length).ToArray();var mac=Hasher.NewKeyed(macKey);mac.Update(nonce);mac.Update(header);mac.Update(salt);mac.Update(ciphertext);
        using var output=File.Create(file);output.Write(header);output.Write(salt);output.Write(ciphertext);output.Write(mac.Finalize().AsSpan());
    }
}
