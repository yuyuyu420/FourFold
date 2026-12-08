using System.Diagnostics;
using System.IO.Compression;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;
using System.Windows.Forms;
using Blake3;
using Org.BouncyCastle.Crypto;
using Org.BouncyCastle.Crypto.Engines;
using Org.BouncyCastle.Crypto.Modes;
using Org.BouncyCastle.Crypto.Parameters;

internal static class EncSharingSmoke
{
    private const string Password = "enc-sharing-fixture-2026";
    private static readonly Assembly Production = Assembly.Load("FourLayerExtractor");
    private static readonly Type Decryptor = Production.GetType("FourLayerExtractor.ParanoiaV4")!;
    private static readonly Type FormType = Production.GetType("FourLayerExtractor.ExtractorForm")!;
    private static readonly string Root = Path.GetFullPath(Path.Combine("e2e", "enc-sharing", "artifacts", DateTime.UtcNow.ToString("yyyyMMdd-HHmmss")));
    private static readonly List<object> Results = new();
    private static int _checks;
    private static string _band = "";
    private static string _sevenZip = "";
    private static int _exit;

    [STAThread]
    public static int Main(string[] args)
    {
        _band = args[0];
        _sevenZip = args[1];
        Directory.CreateDirectory(Root);
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        using var form = (Form)Activator.CreateInstance(FormType, nonPublic: true)!;
        form.Shown += async (_, _) =>
        {
            try
            {
                await Run(form);
                Console.WriteLine($"PASS: {_checks} assertions. Evidence: {Root}");
            }
            catch (Exception ex)
            {
                _exit = 1;
                Console.Error.WriteLine(ex);
                Results.Add(new { failure = ex.ToString() });
            }
            finally
            {
                File.WriteAllText(Path.Combine(Root, "results.json"), JsonSerializer.Serialize(new { assertions = _checks, exitCode = _exit, results = Results }, new JsonSerializerOptions { WriteIndented = true }));
                File.WriteAllText(Path.Combine(Root, "pipeline.log"), ((TextBox)FormType.GetField("_log", BindingFlags.Instance | BindingFlags.NonPublic)!.GetValue(form)!).Text);
                form.Close();
            }
        };
        Application.Run(form);
        return _exit;
    }

    private static async Task Run(Form form)
    {
        Console.WriteLine("Production assembly: " + Production.Location);
        var payload = new byte[2 * 1024 * 1024 + 113];
        RandomNumberGenerator.Fill(payload);
        var ordinaryZip = Zip("marker.bin", payload);
        var prefix = new byte[128 * 1024];
        RandomNumberGenerator.Fill(prefix);
        Encoding.ASCII.GetBytes("fixture-video-prefix").CopyTo(prefix, 0);
        var prefixedZip = prefix.Concat(ordinaryZip).ToArray();
        foreach (var fixture in new[] { (Name: "aes-v3-plain", Version: (byte)3, Algorithm: (byte)0, Inner: ordinaryZip), (Name: "aes-v4-prefix", Version: (byte)4, Algorithm: (byte)0, Inner: prefixedZip), (Name: "blowfish-v4-prefix", Version: (byte)4, Algorithm: (byte)6, Inner: prefixedZip) })
        {
            var directory = Path.Combine(Root, fixture.Name);
            Directory.CreateDirectory(directory);
            var outerZip = Zip("second.mp4", fixture.Inner);
            var encrypted = Path.Combine(directory, "first.enc");
            EncryptFixture(encrypted, outerZip, fixture.Version, fixture.Algorithm);
            for (var repeat = 0; repeat < 3; repeat++)
            {
                var decrypted = Path.Combine(directory, "decrypted-" + repeat + ".zip");
                bool callbackUnlocked = false;
                Decrypt(encrypted, Password, decrypted, message =>
                {
                    if (!message.Contains("校验通过")) return;
                    using var probe = new FileStream(decrypted, FileMode.Open, FileAccess.ReadWrite, FileShare.None);
                    callbackUnlocked = true;
                });
                Check(callbackUnlocked, fixture.Name + ": output already unlocked at success notification #" + repeat);
                AssertUnlocked(encrypted);
                AssertUnlocked(decrypted);
                Check(File.ReadAllBytes(decrypted).SequenceEqual(outerZip), fixture.Name + ": decrypted ZIP matches input #" + repeat);
                File.Move(decrypted, decrypted + ".moved");
                File.Delete(decrypted + ".moved");
            }
            var failedOutput = Path.Combine(directory, "wrong-password.zip");
            try { Decrypt(encrypted, Password + "-wrong", failedOutput, null); throw new InvalidOperationException("Wrong password accepted"); }
            catch (TargetInvocationException ex) when (ex.InnerException is InvalidDataException) { }
            AssertUnlocked(encrypted);
            if (File.Exists(failedOutput)) AssertUnlocked(failedOutput);
            Check(true, fixture.Name + ": decryption failure releases input and output");

            var firstOutput = Path.Combine(directory, "first-only");
            await Chain(form, encrypted, firstOutput, Path.Combine(directory, "temp-one"), 1);
            var second = Path.Combine(firstOutput, "second.mp4");
            AssertUnlocked(second);
            Check(File.ReadAllBytes(second).SequenceEqual(fixture.Inner), fixture.Name + ": first-layer handoff archive matches input");
            var bandOutput = Path.Combine(directory, "band-output");
            var band = await BandExtract(second, bandOutput, fixture.Name + "-band");
            Check(band.Exit == 0, fixture.Name + ": Bandizip second-layer extraction, exit=" + band.Exit + " " + band.Text);
            Check(File.ReadAllBytes(Path.Combine(bandOutput, "marker.bin")).SequenceEqual(payload), fixture.Name + ": Bandizip extracted bytes match input");
            AssertUnlocked(second);
            File.Move(second, second + ".moved");
            File.Move(second + ".moved", second);
            Check(true, fixture.Name + ": Bandizip releases the source after extraction");

            var fullOutput = Path.Combine(directory, "two-layer-output");
            await Chain(form, encrypted, fullOutput, Path.Combine(directory, "temp-two"), 2);
            Check(File.ReadAllBytes(Path.Combine(fullOutput, "marker.bin")).SequenceEqual(payload), fixture.Name + ": production two-layer pipeline matches input");
            AssertUnlocked(Path.Combine(fullOutput, "marker.bin"));
            Check(!Directory.EnumerateDirectories(Path.Combine(directory, "temp-two")).Any(), fixture.Name + ": pipeline leaves no temporary directory");
        }

        var controls = Path.Combine(Root, "lock-controls");
        Directory.CreateDirectory(controls);
        var source = Path.Combine(controls, "source.zip");
        File.WriteAllBytes(source, ordinaryZip);
        using (var held = new FileStream(source, FileMode.Open, FileAccess.Read, FileShare.None))
        {
            try { using var blocked = new FileStream(source, FileMode.Open, FileAccess.Read, FileShare.Read); throw new InvalidOperationException("Lock control did not block access"); }
            catch (IOException ex) { Check((ex.HResult & 0xffff) == 32, "controlled source lock is Win32 error 32"); }
            var band = await BandExtract(source, Path.Combine(controls, "held-source-out"), "held-source");
            Check(band.Exit != 0 && ReportsSharingError(band.Text), "controlled locked source reproduces error 32");
        }
        var target = Path.Combine(controls, "held-target-out");
        Directory.CreateDirectory(target);
        var targetFile = Path.Combine(target, "marker.bin");
        File.WriteAllBytes(targetFile, new byte[] { 1 });
        using (var held = new FileStream(targetFile, FileMode.Open, FileAccess.ReadWrite, FileShare.None))
        {
            var band = await BandExtract(source, target, "held-target");
            Check(band.Exit != 0 && ReportsSharingError(band.Text), "controlled locked destination reproduces error 32");
        }
        var self = Path.Combine(controls, "self.zip");
        File.WriteAllBytes(self, Zip("self.zip", new byte[] { 1, 2, 3 }));
        var selfResult = await BandExtract(self, controls, "self-overwrite");
        Results.Add(new { scenario = "archive-overwrites-itself", selfResult.Exit, sharingError = ReportsSharingError(selfResult.Text), output = selfResult.Text });
        Console.WriteLine("INFO: self-overwrite exit=" + selfResult.Exit + "; error32=" + ReportsSharingError(selfResult.Text));
    }

    private static async Task Chain(Form form, string encrypted, string output, string temporary, int count)
    {
        Directory.CreateDirectory(temporary);
        var layerType = FormType.GetNestedType("LayerPlan", BindingFlags.NonPublic)!;
        var engineType = FormType.GetNestedType("LayerEngine", BindingFlags.NonPublic)!;
        var plan = Array.CreateInstance(layerType, count);
        for (var i = 0; i < count; i++)
            plan.SetValue(Activator.CreateInstance(layerType, new object[] { i + 1, Enum.ToObject(engineType, i == 0 ? 3 : 2), i == 0 ? Password : "" }), i);
        var method = FormType.GetMethod("ExtractChainAsync", BindingFlags.Instance | BindingFlags.NonPublic)!;
        await (Task)method.Invoke(form, new object[] { _sevenZip, _sevenZip, encrypted, output, temporary, plan })!;
    }

    private static async Task<(int Exit, string Text)> BandExtract(string source, string output, string name)
    {
        Directory.CreateDirectory(output);
        var info = new ProcessStartInfo(_band) { UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, RedirectStandardError = true, RedirectStandardInput = true };
        foreach (var arg in new[] { "x", "-y", "-aoa", "-o:" + output, source }) info.ArgumentList.Add(arg);
        using var process = Process.Start(info)!;
        process.StandardInput.Close();
        var stdout = process.StandardOutput.ReadToEndAsync();
        var stderr = process.StandardError.ReadToEndAsync();
        using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(30));
        try { await process.WaitForExitAsync(timeout.Token); }
        catch { process.Kill(true); throw; }
        var text = await stdout + await stderr;
        File.WriteAllText(Path.Combine(Root, name + ".log"), text);
        Results.Add(new { scenario = name, process.ExitCode, output = text });
        return (process.ExitCode, text);
    }

    private static bool ReportsSharingError(string text) => Regex.IsMatch(text, @"\(32\)|另一个程序正在使用|being used by another (?:process|program)", RegexOptions.IgnoreCase);
    private static void AssertUnlocked(string file) { using var stream = new FileStream(file, FileMode.Open, FileAccess.ReadWrite, FileShare.None); }
    private static void Check(bool passed, string name)
    {
        if (!passed) throw new InvalidOperationException(name);
        _checks++;
        Console.WriteLine("PASS: " + name);
        Results.Add(new { scenario = name, passed });
    }
    private static byte[] Zip(string name, byte[] content)
    {
        using var memory = new MemoryStream();
        using (var archive = new ZipArchive(memory, ZipArchiveMode.Create, leaveOpen: true))
        using (var stream = archive.CreateEntry(name, CompressionLevel.NoCompression).Open()) stream.Write(content);
        return memory.ToArray();
    }
    private static byte[] InvokeBytes(string method, params object[] arguments) => (byte[])Decryptor.GetMethod(method, BindingFlags.Static | BindingFlags.NonPublic)!.Invoke(null, arguments)!;
    private static void Decrypt(string source, string password, string output, Action<string>? log) => Decryptor.GetMethod("DecryptToFile")!.Invoke(null, new object?[] { source, password, output, log });
    private static void EncryptFixture(string path, byte[] content, byte version, byte algorithm)
    {
        var header = new byte[] { (byte)'S', (byte)'S', (byte)'E', (byte)'F', (byte)'E', version, algorithm, 0 };
        var salt = RandomNumberGenerator.GetBytes(32);
        var skein = Activator.CreateInstance(Decryptor.GetNestedType("Skein1024DigestFactory", BindingFlags.NonPublic)!, nonPublic: true)!;
        var sha3 = Activator.CreateInstance(Decryptor.GetNestedType("Sha3512DigestFactory", BindingFlags.NonPublic)!, nonPublic: true)!;
        var material = InvokeBytes("Hkdf", skein, 128, 128, InvokeBytes("PasswordToBytes", Password), Encoding.UTF8.GetBytes("memorySalt"), Encoding.UTF8.GetBytes("memoryInfo"), 256);
        var argon = InvokeBytes("Argon2id", material, salt, 10, 10240, 4, 256);
        byte[] Derive(string label, int size) => InvokeBytes("Hkdf", sha3, 72, 64, argon, Encoding.UTF8.GetBytes(label + "Salt"), Encoding.UTF8.GetBytes(label + "Info"), size);
        var key = Derive("encKey", algorithm == 0 ? 32 : 56);
        var macKey = Derive("authKey", 32);
        var nonce = Derive("nonce", algorithm == 0 ? 16 : 8);
        var plain = Encoding.ASCII.GetBytes("0123456789abcdefghijklmnopqrstuv").Concat(content).ToArray();
        IBlockCipher block = algorithm == 0 ? new AesEngine() : new BlowfishEngine();
        var cipher = new SicBlockCipher(block);
        cipher.Init(true, new ParametersWithIV(new KeyParameter(key), nonce));
        var blockSize = block.GetBlockSize();
        var padded = new byte[(plain.Length + blockSize - 1) / blockSize * blockSize];
        plain.CopyTo(padded, 0);
        var encrypted = new byte[padded.Length];
        for (var offset = 0; offset < padded.Length; offset += blockSize) cipher.ProcessBlock(padded, offset, encrypted, offset);
        var ciphertext = encrypted.AsSpan(0, plain.Length).ToArray();
        var mac = Hasher.NewKeyed(macKey);
        mac.Update(nonce); mac.Update(header); mac.Update(salt); mac.Update(ciphertext);
        File.WriteAllBytes(path, header.Concat(salt).Concat(ciphertext).Concat(mac.Finalize().AsSpan().ToArray()).ToArray());
    }
}
