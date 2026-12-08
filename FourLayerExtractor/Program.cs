using System.Diagnostics;
using System.IO.Compression;
using System.Reflection;
using System.Drawing;
using System.Windows.Forms;
using System.Text.Json;
using System.Text;
using System.Runtime.InteropServices;

namespace FourLayerExtractor;

internal static class Program
{
    [STAThread]
    private static void Main()
    {
        ApplicationConfiguration.Initialize();
        Application.Run(new ExtractorForm());
    }
}

internal sealed class ExtractorForm : Form
{
    private const string EngineResourceName = "FourLayerExtractor.peazip_portable.zip";
    private const string EngineVersion = "11.4.0";
    private readonly TextBox _inputPath = new();
    private readonly TextBox _outputPath = new();
    private readonly TextBox _tempPath = new();
    private readonly CheckBox _deleteOuter = new();
    private readonly CheckBox _useRamDisk = new();
    private readonly Label _ramState = new();
    private string? _createdRamDrive;
    private const int MaxLayers = 8;

    private enum LayerEngine
    {
        Auto = 0,
        PeaZip = 1,
        SevenZip = 2,
        Paranoia = 3
    }

    private sealed record LayerPlan(int Number, LayerEngine Engine, string Password);
    private readonly CheckBox[] _layerEnabled = new CheckBox[MaxLayers];
    private readonly ComboBox[] _layerEngine = new ComboBox[MaxLayers];
    private readonly ComboBox[] _passwords = new ComboBox[MaxLayers];
    private PasswordVault _passwordVault;
    private string? _vaultLoadError;
    private bool _vaultCanSave = true;
    private bool _vaultWriteWarningShown;
    private readonly Button _startButton = new();
    private readonly Label _statusLabel = new();
    private readonly ProgressBar _progressBar = new();
    private readonly TextBox _log = new();
    private readonly DateTimeOffset _sessionStartedAt = DateTimeOffset.Now;
    private readonly ListView _taskList = new();
    private readonly ComboBox _parallel = new();
    private int _parallelism = 1;
    private static readonly SemaphoreSlim PeaGate = new(1, 1);
    private readonly List<string> _batchInputs = new();
    private bool _suppressInputChange;
    private int _batchIndex;
    private int _batchTotal = 1;

    public ExtractorForm()
    {
        try { _passwordVault = PasswordVaultStore.Load(); }
        catch (Exception ex) { _passwordVault = PasswordVault.CreateDefault(); _vaultLoadError = ex.Message; _vaultCanSave = false; }

        Text = "四层一键解压";
        StartPosition = FormStartPosition.CenterScreen;
        FormBorderStyle = FormBorderStyle.FixedDialog;
        MaximizeBox = false;
        ClientSize = new Size(820, 912);
        Font = new Font("Microsoft YaHei UI", 9F);
        AutoScaleMode = AutoScaleMode.Font;

        var title = AddLabel("四层一键解压", 20, 15, 640, 32);
        var manageVault = AddButton("密码库…", 681, 16, 117, 30);
        manageVault.Click += (_, _) => ManagePasswordVault();
        title.Font = new Font("Microsoft YaHei UI", 16F, FontStyle.Bold);
        AddLabel("PEA / Paranoia .enc → ZIP（支持 MP4 扩展名）→ ZIP → 7z", 22, 50, 760, 24);
        AddLabel("临时目录可另选硬盘或 RAM 盘；中间层和引擎都写入所选目录。", 22, 74, 776, 20);

        AddLabel("外层压缩文件（可多选批量解压，也可直接拖进来）", 22, 100, 420, 22);
        _inputPath.Location = new Point(22, 123);
        _inputPath.Size = new Size(648, 26);
        Controls.Add(_inputPath);
        var chooseFile = AddButton("选择文件…", 681, 121, 117, 30);
        chooseFile.Click += (_, _) => ChooseArchive();

        AddLabel("解压到", 22, 159, 150, 22);
        _outputPath.Location = new Point(22, 182);
        _outputPath.Size = new Size(648, 26);
        Controls.Add(_outputPath);
        var chooseFolder = AddButton("选择文件夹…", 681, 180, 117, 30);
        chooseFolder.Click += (_, _) => ChooseOutputFolder();

        AddLabel("中间临时目录", 22, 218, 150, 22);
        _tempPath.Location = new Point(22, 241);
        _tempPath.Size = new Size(648, 26);
        Controls.Add(_tempPath);
        var chooseTempFolder = AddButton("选择临时盘…", 681, 239, 117, 30);
        chooseTempFolder.Click += (_, _) => ChooseTempFolder();

        _useRamDisk.Text = "使用 RAM 盘存放中间文件（自动创建，退出时删除）";
        _useRamDisk.Location = new Point(22, 274);
        _useRamDisk.Size = new Size(480, 24);
        Controls.Add(_useRamDisk);
        _ramState.Location = new Point(505, 277);
        _ramState.Size = new Size(170, 20);
        _ramState.ForeColor = System.Drawing.Color.DimGray;
        Controls.Add(_ramState);
        var ramButton = AddButton("RAM 盘…", 681, 272, 117, 28);
        ramButton.Click += (_, _) => ManageRamDisk();

        var passwordGroup = new GroupBox
        {
            Text = "解压层设置（勾选=启用该层；引擎可选自动/PEA/7-Zip/Paranoia）",
            Location = new Point(22, 306),
            Size = new Size(776, 158)
        };
        Controls.Add(passwordGroup);
        for (var i = 0; i < MaxLayers; i++)
        {
            var column = i / 4;
            var row = i % 4;
            var x = 12 + column * 380;
            var y = 24 + row * 30;

            _layerEnabled[i] = new CheckBox
            {
                Text = "第" + (i + 1) + "层",
                Location = new Point(x, y + 2),
                Size = new Size(62, 22)
            };
            passwordGroup.Controls.Add(_layerEnabled[i]);

            _layerEngine[i] = new ComboBox
            {
                Location = new Point(x + 64, y),
                Size = new Size(86, 25),
                DropDownStyle = ComboBoxStyle.DropDownList
            };
            _layerEngine[i].Items.AddRange(new object[] { "自动", "PEA", "7-Zip", "Paranoia" });
            _layerEngine[i].SelectedIndex = 0;
            passwordGroup.Controls.Add(_layerEngine[i]);

            _passwords[i] = new ComboBox
            {
                Location = new Point(x + 154, y),
                Size = new Size(198, 25),
                DropDownStyle = ComboBoxStyle.DropDown
            };
            passwordGroup.Controls.Add(_passwords[i]);
        }

        _startButton.Text = "开始解压";
        _deleteOuter.Text = "成功后删除最外层原文件";
        _deleteOuter.Location = new Point(22, 474);
        _deleteOuter.Size = new Size(210, 24);
        Controls.Add(_deleteOuter);

        AddLabel("同时解压", 244, 477, 66, 22);
        _parallel.Location = new Point(312, 473);
        _parallel.Size = new Size(56, 25);
        _parallel.DropDownStyle = ComboBoxStyle.DropDownList;
        _parallel.Items.AddRange(new object[] { "1", "2", "3", "4" });
        _parallel.SelectedIndex = 1;
        Controls.Add(_parallel);
        AddLabel("个文件（第 1 层 PEA 排队执行）", 376, 477, 280, 22);

        _startButton.Location = new Point(665, 468);
        _startButton.Size = new Size(133, 36);
        _startButton.Font = new Font("Microsoft YaHei UI", 10F, FontStyle.Bold);
        _startButton.Click += async (_, _) => await StartExtractionAsync();
        Controls.Add(_startButton);

        _statusLabel.Text = "就绪。解压引擎已内置在程序中。";
        _statusLabel.Location = new Point(22, 511);
        _statusLabel.Size = new Size(625, 25);
        Controls.Add(_statusLabel);

        _progressBar.Location = new Point(22, 543);
        _progressBar.Size = new Size(776, 18);
        _progressBar.Minimum = 0;
        _progressBar.Maximum = 100;
        Controls.Add(_progressBar);

        AddLabel("任务列表（✔ = 解压成功，右侧是解压出来的文件夹）", 22, 571, 560, 22);
        _taskList.Location = new Point(22, 595);
        _taskList.Size = new Size(776, 150);
        _taskList.View = View.Details;
        _taskList.FullRowSelect = true;
        _taskList.GridLines = true;
        _taskList.HeaderStyle = ColumnHeaderStyle.Nonclickable;
        _taskList.MultiSelect = false;
        _taskList.HideSelection = false;
        _taskList.Columns.Add("状态", 84);
        _taskList.Columns.Add("外层文件", 250);
        _taskList.Columns.Add("解压出来的文件夹", 438);
        Controls.Add(_taskList);

        AddLabel("运行日志", 22, 753, 200, 22);
        var exportLog = AddButton("导出日志…", 681, 747, 117, 28);
        exportLog.Click += (_, _) => ExportLog();
        _log.Location = new Point(22, 777);
        _log.Size = new Size(776, 110);
        _log.Multiline = true;
        _log.ReadOnly = true;
        _log.ScrollBars = ScrollBars.Vertical;
        _log.Font = new Font("Consolas", 9F);
        Controls.Add(_log);

        _inputPath.TextChanged += (_, _) =>
        {
            if (_suppressInputChange) return;
            _batchInputs.Clear();
            _taskList.Items.Clear();
        };
        AllowDrop = true;
        DragEnter += (_, e) =>
        {
            if (e.Data?.GetDataPresent(DataFormats.FileDrop) == true) e.Effect = DragDropEffects.Copy;
        };
        DragDrop += (_, e) =>
        {
            if (e.Data?.GetData(DataFormats.FileDrop) is string[] files && files.Length > 0) ApplyInputs(files);
        };

        RefreshPasswordPresets(restoreCurrentValues: false);
        for (var i = 0; i < MaxLayers; i++)
        {
            var enabled = _passwordVault.LayerEnabled;
            var engines = _passwordVault.LayerEngines;
            var passwords = _passwordVault.LastPasswords;
            _layerEnabled[i].Checked = enabled is not null && i < enabled.Length && enabled[i];
            _layerEngine[i].SelectedIndex = Math.Clamp(
                engines is not null && i < engines.Length ? engines[i] : 0, 0, 3);
            _passwords[i].Text = passwords is not null && i < passwords.Length ? passwords[i] ?? string.Empty : string.Empty;
        }

        _parallel.SelectedIndex = Math.Clamp(_passwordVault.Parallelism, 1, 4) - 1;
        _useRamDisk.Checked = _passwordVault.UseRamDisk;
        _tempPath.Text = _passwordVault.TempPath;
        UpdateRamStateLabel();
        FormClosing += (_, _) =>
        {
            SavePasswordVault();
            ReleaseRamDiskIfCreated();
        };
        if (_vaultLoadError is not null)
            Shown += (_, _) => MessageBox.Show(this, "现有密码库无法解密，本次不会自动覆盖原文件。可在密码库中确认后重建。", "密码库提示", MessageBoxButtons.OK, MessageBoxIcon.Warning);
    }

    private Label AddLabel(string text, int x, int y, int width, int height)
    {
        var label = new Label { Text = text, Location = new Point(x, y), Size = new Size(width, height) };
        Controls.Add(label);
        return label;
    }

    private Button AddButton(string text, int x, int y, int width, int height)
    {
        var button = new Button { Text = text, Location = new Point(x, y), Size = new Size(width, height) };
        Controls.Add(button);
        return button;
    }

    private void ExportLog()
    {
        using var dialog = new SaveFileDialog
        {
            Title = "导出诊断日志",
            Filter = "文本日志 (*.txt)|*.txt|所有文件 (*.*)|*.*",
            DefaultExt = "txt",
            AddExtension = true,
            FileName = $"FourLayerExtractor-log-{DateTime.Now:yyyyMMdd-HHmmss}.txt",
            RestoreDirectory = true,
            OverwritePrompt = true
        };
        if (dialog.ShowDialog(this) != DialogResult.OK) return;
        try
        {
            WriteLogReport(dialog.FileName);
            Log("已导出日志：" + dialog.FileName);
            MessageBox.Show(this, "日志已导出，可将该文本文件发送给排查人员。" + Environment.NewLine + dialog.FileName,
                "导出日志", MessageBoxButtons.OK, MessageBoxIcon.Information);
        }
        catch (Exception ex)
        {
            LogException("日志导出失败", ex);
            MessageBox.Show(this, "日志导出失败：" + ex.Message, "导出日志", MessageBoxButtons.OK, MessageBoxIcon.Error);
        }
    }

    private void WriteLogReport(string path) => File.WriteAllText(path, BuildLogReport(), new UTF8Encoding(true));

    private string BuildLogReport()
    {
        var assembly = Assembly.GetExecutingAssembly();
        var report = new StringBuilder();
        report.AppendLine("FourLayerExtractor 诊断日志");
        report.AppendLine($"导出时间：{DateTimeOffset.Now:O}");
        report.AppendLine($"会话开始：{_sessionStartedAt:O}");
        report.AppendLine("程序版本：" + (assembly.GetCustomAttribute<AssemblyInformationalVersionAttribute>()?.InformationalVersion ?? assembly.GetName().Version?.ToString()));
        report.AppendLine("构建标识：" + assembly.ManifestModule.ModuleVersionId);
        report.AppendLine("操作系统：" + RuntimeInformation.OSDescription);
        report.AppendLine("运行环境：" + RuntimeInformation.FrameworkDescription);
        report.AppendLine("系统架构：" + RuntimeInformation.OSArchitecture + "；进程架构：" + RuntimeInformation.ProcessArchitecture);
        report.AppendLine("管理员权限：" + (RamDiskManager.IsElevated ? "是" : "否"));
        report.AppendLine("ImDisk：" + (RamDiskManager.FindImDisk() ?? "未检测到"));
        report.AppendLine("本报告省略密码字段和密码库，保留文件路径以便定位问题。");
        report.AppendLine();
        report.AppendLine("=== 当前界面设置（导出时） ===");
        report.AppendLine("输入：" + (_batchInputs.Count > 0 ? string.Join(Environment.NewLine, _batchInputs) : _inputPath.Text));
        report.AppendLine("输出目录：" + _outputPath.Text);
        report.AppendLine("中间临时目录：" + _tempPath.Text);
        report.AppendLine($"使用 RAM 盘：{_useRamDisk.Checked}；设置大小：{_passwordVault.RamDiskSizeMb} MB；已创建盘符：{_createdRamDrive ?? "无"}");
        report.AppendLine($"并行数：{_parallel.SelectedItem}；成功后删除原文件：{_deleteOuter.Checked}");
        for (var i = 0; i < MaxLayers; i++)
            report.AppendLine($"第 {i + 1} 层：{(_layerEnabled[i].Checked ? "启用" : "停用")}，引擎：{_layerEngine[i].SelectedItem}");
        report.AppendLine();
        report.AppendLine("=== 任务列表 ===");
        foreach (ListViewItem item in _taskList.Items)
            report.AppendLine(string.Join(" | ", item.SubItems.Cast<ListViewItem.ListViewSubItem>().Select(x => x.Text)));
        report.AppendLine();
        report.AppendLine("=== 运行日志 ===");
        report.AppendLine(_log.TextLength == 0 ? "本次会话暂无运行日志。" : _log.Text);
        return report.ToString();
    }

    private void LogException(string context, Exception exception)
    {
        var codes = new List<string>();
        for (Exception? error = exception; error is not null; error = error.InnerException)
        {
            var nativeCode = error is System.ComponentModel.Win32Exception win32 ? win32.NativeErrorCode
                : (error.HResult & unchecked((int)0xffff0000)) == unchecked((int)0x80070000) ? error.HResult & 0xffff : (int?)null;
            codes.Add($"{error.GetType().Name}: HResult=0x{error.HResult:X8}" + (nativeCode is null ? string.Empty : $", Win32={nativeCode}"));
        }
        Log(context + " [" + string.Join("; ", codes) + "]" + Environment.NewLine + exception);
    }

    private void ChooseArchive()
    {
        using var dialog = new OpenFileDialog
        {
            Title = "选择最外层压缩文件（可按住 Ctrl / Shift 多选，批量解压）",
            Filter = "所有文件 (*.*)|*.*",
            Multiselect = true
        };
        if (dialog.ShowDialog(this) != DialogResult.OK) return;
        ApplyInputs(dialog.FileNames);
    }

    private void ApplyInputs(string[] files)
    {
        _suppressInputChange = true;
        try
        {
            _batchInputs.Clear();
            if (files.Length > 1) _batchInputs.AddRange(files);
            _inputPath.Text = files.Length > 1
                ? $"批量：{files.Length} 个文件（{Path.GetFileName(files[0])} 等）"
                : files[0];
        }
        finally
        {
            _suppressInputChange = false;
        }

        if (string.IsNullOrWhiteSpace(_outputPath.Text))
            _outputPath.Text = Path.GetDirectoryName(files[0]) ?? string.Empty;
        if (string.IsNullOrWhiteSpace(_tempPath.Text)) _tempPath.Text = _outputPath.Text;
        ShowPendingTasks(files);
    }

    private void ChooseOutputFolder()
    {
        var previousOutput = _outputPath.Text;
        using var dialog = new FolderBrowserDialog { Description = "选择最终输出位置" };
        if (dialog.ShowDialog(this) != DialogResult.OK) return;
        _outputPath.Text = dialog.SelectedPath;
        if (string.IsNullOrWhiteSpace(_tempPath.Text) || string.Equals(_tempPath.Text, previousOutput, StringComparison.OrdinalIgnoreCase))
        {
            var onSystemDrive = string.Equals(Path.GetPathRoot(dialog.SelectedPath), "C:" + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase);
            _tempPath.Text = onSystemDrive ? string.Empty : dialog.SelectedPath;
        }
    }

    private void ChooseTempFolder()
    {
        using var dialog = new FolderBrowserDialog { Description = "选择中间层临时目录；可选择另一块硬盘或已挂载的 RAM 盘" };
        if (dialog.ShowDialog(this) == DialogResult.OK) _tempPath.Text = dialog.SelectedPath;
    }

    private void ManageRamDisk()
    {
        if (RamDiskManager.FindImDisk() is null)
        {
            RamDiskManager.ShowMissingImDiskError(this);
            SetStatus("未安装 RAM 盘驱动");
            Log("未找到 imdisk.exe，请先安装 ImDisk Toolkit。下载页：" + RamDiskManager.DownloadUrl);
            return;
        }

        using var dialog = new RamDiskForm(_passwordVault.RamDiskSizeMb, _createdRamDrive);
        dialog.ShowDialog(this);
        _passwordVault.RamDiskSizeMb = dialog.SizeMb;
        _createdRamDrive = dialog.CreatedDrive;
        if (_createdRamDrive is not null)
        {
            _useRamDisk.Checked = true;
            _passwordVault.TempPath = _tempPath.Text.Trim();
        }
        UpdateRamStateLabel();
    }

    private void UpdateRamStateLabel()
    {
        _ramState.Text = _createdRamDrive is null ? "未挂载 RAM 盘" : "RAM 盘 " + _createdRamDrive + " 已挂载";
    }

    private async Task<string?> EnsureRamDiskAsync()
    {
        if (_createdRamDrive is not null) return _createdRamDrive;

        var imDisk = RamDiskManager.FindImDisk();
        if (imDisk is null)
        {
            RamDiskManager.ShowMissingImDiskError(this);
            SetStatus("未安装 RAM 盘驱动");
            Log("未找到 imdisk.exe，RAM 盘不可用。下载页：" + RamDiskManager.DownloadUrl);
            return null;
        }

        var free = RamDiskManager.FreeLetters();
        if (free.Count == 0)
        {
            MessageBox.Show(this, "没有可用的盘符。", "RAM 盘", MessageBoxButtons.OK, MessageBoxIcon.Warning);
            return null;
        }

        var sizeMb = _passwordVault.RamDiskSizeMb > 0 ? _passwordVault.RamDiskSizeMb : 4096;
        SetStatus($"正在创建 {sizeMb} MB RAM 盘，如弹出 UAC 请允许…");
        Log($"正在创建 {sizeMb} MB RAM 盘（盘符 {free[0]}）。");
        var result = await Task.Run(() => RamDiskManager.Create(imDisk, sizeMb, free[0]));
        if (!result.Ok)
        {
            SetStatus("RAM 盘创建失败");
            Log("RAM 盘创建失败：" + result.Error);
            MessageBox.Show(this, "RAM 盘创建失败：" + result.Error, "RAM 盘", MessageBoxButtons.OK, MessageBoxIcon.Error);
            return null;
        }

        _createdRamDrive = result.Drive;
        UpdateRamStateLabel();
        Log("RAM 盘已就绪：" + _createdRamDrive);
        return _createdRamDrive;
    }

    private void ReleaseRamDiskIfCreated()
    {
        var drive = _createdRamDrive;
        if (drive is null) return;
        var imDisk = RamDiskManager.FindImDisk();
        if (imDisk is null) return;
        var result = RamDiskManager.Release(imDisk, drive);
        if (result.Ok) _createdRamDrive = null;
        UpdateRamStateLabel();
    }

    private void ManagePasswordVault()
    {
        if (_vaultLoadError is not null)
        {
            var answer = MessageBox.Show(this, "现有密码库无法解密。是否新建默认密码库并覆盖该文件？", "重建密码库", MessageBoxButtons.YesNo, MessageBoxIcon.Warning);
            if (answer != DialogResult.Yes) return;
            _passwordVault = PasswordVault.CreateDefault();
            _vaultLoadError = null;
            _vaultCanSave = true;
        }

        using var dialog = new PasswordVaultForm(_passwordVault);
        dialog.ShowDialog(this);
        RefreshPasswordPresets(restoreCurrentValues: true);
        SavePasswordVault();
    }

    private void RefreshPasswordPresets(bool restoreCurrentValues)
    {
        var values = _passwords.Select(x => x.Text).ToArray();
        for (var i = 0; i < MaxLayers; i++)
        {
            var combo = _passwords[i];
            combo.BeginUpdate();
            combo.Items.Clear();
            foreach (var entry in _passwordVault.Entries.OrderBy(x => x.Name, StringComparer.OrdinalIgnoreCase))
                combo.Items.Add(entry);
            combo.EndUpdate();
            var stored = _passwordVault.LastPasswords;
            combo.Text = restoreCurrentValues
                ? values[i]
                : (stored is not null && i < stored.Length ? stored[i] ?? string.Empty : string.Empty);
        }
    }

    private void SavePasswordVault()
    {
        if (!_vaultCanSave) return;
        _passwordVault.LastPasswords = _passwords.Select(x => x.Text).ToArray();
        _passwordVault.LayerEngines = _layerEngine.Select(x => x.SelectedIndex).ToArray();
        _passwordVault.LayerEnabled = _layerEnabled.Select(x => x.Checked).ToArray();
        _passwordVault.UseRamDisk = _useRamDisk.Checked;
        _passwordVault.Parallelism = Math.Clamp(_parallel.SelectedIndex + 1, 1, 4);
        _passwordVault.TempPath = _tempPath.Text.Trim();
        try
        {
            var warning = PasswordVaultStore.Save(_passwordVault);
            if (warning is not null && !_vaultWriteWarningShown)
            {
                _vaultWriteWarningShown = true;
                Log(warning);
                MessageBox.Show(this, warning, "密码库", MessageBoxButtons.OK, MessageBoxIcon.Information);
            }
        }
        catch (Exception ex)
        {
            MessageBox.Show(this, "密码库保存失败：" + ex.Message, "密码库", MessageBoxButtons.OK, MessageBoxIcon.Error);
        }
    }

    private async Task StartExtractionAsync()
    {
        var output = _outputPath.Text.Trim();
        if (!Directory.Exists(output))
        {
            MessageBox.Show(this, "请选择一个存在的输出文件夹。", "缺少输出位置", MessageBoxButtons.OK, MessageBoxIcon.Warning);
            return;
        }
        output = Path.GetFullPath(output);

        var inputs = _batchInputs.Count > 0
            ? new List<string>(_batchInputs)
            : ParseInputPaths(_inputPath.Text);
        if (inputs.Count == 0)
        {
            MessageBox.Show(this, "请选择一个存在的外层压缩文件。", "缺少压缩文件", MessageBoxButtons.OK, MessageBoxIcon.Warning);
            return;
        }
        var missing = inputs.Where(x => !File.Exists(x)).ToList();
        if (missing.Count > 0)
        {
            MessageBox.Show(this, "请选择一个存在的外层压缩文件。" + Environment.NewLine + string.Join(Environment.NewLine, missing.Take(3)),
                "缺少压缩文件", MessageBoxButtons.OK, MessageBoxIcon.Warning);
            return;
        }

        var layers = CollectLayers();
        if (layers.Count == 0)
        {
            MessageBox.Show(this, "至少要勾选一层解压（层设置里点“第1层”前面的框）。", "没有启用的层",
                MessageBoxButtons.OK, MessageBoxIcon.Warning);
            return;
        }

        _startButton.Enabled = false;
        _progressBar.Value = 0;
        _log.Clear();
        Log("任务开始：" + DateTimeOffset.Now.ToString("O"));
        foreach (var input in inputs) Log("输入文件：" + input);
        Log("输出目录：" + output);
        Log("临时目录设置：" + _tempPath.Text + "；使用 RAM 盘：" + _useRamDisk.Checked);
        _batchTotal = inputs.Count;
        ShowPendingTasks(inputs);
        var failures = new List<string>();
        var succeeded = 0;
        string? engineRoot = null;
        try
        {
            string temporaryBase;
            if (_useRamDisk.Checked)
            {
                var ramDrive = await EnsureRamDiskAsync();
                if (ramDrive is null) throw new OperationCanceledException();
                temporaryBase = ramDrive + Path.DirectorySeparatorChar;
            }
            else
            {
                temporaryBase = _tempPath.Text.Trim();
                if (string.IsNullOrWhiteSpace(temporaryBase)) temporaryBase = output;
                if (!Directory.Exists(temporaryBase))
                    throw new InvalidOperationException("请选择一个存在的中间临时目录。");
                temporaryBase = Path.GetFullPath(temporaryBase);
            }

            var cDriveRoot = "C:" + Path.DirectorySeparatorChar;
            if (string.Equals(Path.GetPathRoot(temporaryBase), cDriveRoot, StringComparison.OrdinalIgnoreCase))
                throw new InvalidOperationException("中间数据不会写入 C 盘。请选择 D 盘、其他非 C 盘或已挂载的 RAM 盘作为临时目录。");

            engineRoot = Path.Combine(temporaryBase, ".FourLayerExtractor-engine");
            SetStatus("正在准备内置解压引擎…");
            var peaZip = await Task.Run(() => EnsurePeaZipAvailable(engineRoot));
            var sevenZip = Path.Combine(Path.GetDirectoryName(peaZip)!, "res", "bin", "7z", "7z.exe");
            if (!File.Exists(sevenZip)) throw new FileNotFoundException("内置 7-Zip 引擎缺失。", sevenZip);

            _parallelism = inputs.Count == 1 ? 1 : Math.Clamp(_parallel.SelectedIndex + 1, 1, 4);
            Log($"本次共 {layers.Count} 层：" + string.Join(" → ", layers.Select(x => $"第{x.Number}层({DescribeEngine(x.Engine)})")));
            if (inputs.Count > 1)
                Log(_parallelism > 1
                    ? $"批量模式：共 {inputs.Count} 个外层文件，同时并行 {_parallelism} 个；每个文件输出到输出目录下自己的同名子文件夹。"
                    : $"批量模式：共 {inputs.Count} 个外层文件，逐个解压；每个文件输出到输出目录下自己的同名子文件夹。");

            var usedTargets = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            var finishedCount = 0;
            using (var slots = new SemaphoreSlim(_parallelism, _parallelism))
            {
                var workers = new List<Task>();
                for (var i = 0; i < inputs.Count; i++)
                {
                    var index = i;
                    var input = inputs[index];
                    var name = Path.GetFileName(input);
                    var target = inputs.Count > 1
                        ? UniqueTargetPath(output, ArchiveBaseName(input), usedTargets)
                        : output;

                    workers.Add(Task.Run(async () =>
                    {
                        await slots.WaitAsync().ConfigureAwait(false);
                        try
                        {
                            Ui(() =>
                            {
                                _batchIndex = index;
                                if (inputs.Count > 1) Log($"=== [{index + 1}/{inputs.Count}] {name} ===");
                                SetStatus($"正在解压 {index + 1}/{inputs.Count}：{name}");
                                UpdateTaskRow(index, "解压中…", System.Drawing.Color.DimGray, "正在解压");
                            });

                            await ExtractChainAsync(peaZip, sevenZip, input, target, temporaryBase, layers).ConfigureAwait(false);

                            var doneCount = Interlocked.Increment(ref finishedCount);
                            Ui(() =>
                            {
                                UpdateTaskRow(index, "✔ 完成", System.Drawing.Color.ForestGreen, target);
                                Log("✔ 完成：" + name + "  →  " + target);
                                _progressBar.Value = Math.Min(100, doneCount * 100 / inputs.Count);
                                SetStatus($"已完成 {doneCount}/{inputs.Count}：{name}");
                            });
                        }
                        catch (Exception ex)
                        {
                            Interlocked.Increment(ref finishedCount);
                            lock (failures) failures.Add(name + "：" + ex.Message);
                            Ui(() =>
                            {
                                UpdateTaskRow(index, "✘ 失败", System.Drawing.Color.Firebrick, ex.Message);
                                LogException("✘ 失败：" + name, ex);
                            });
                        }
                        finally
                        {
                            slots.Release();
                        }
                    }));
                }

                await Task.WhenAll(workers);
            }
            succeeded = inputs.Count - failures.Count;

            _progressBar.Value = 100;
            if (failures.Count == 0)
            {
                SetStatus(inputs.Count > 1 ? $"批量完成：{succeeded}/{inputs.Count} 个文件全部成功" : $"解压完成（{layers.Count} 层）");
                Log(inputs.Count > 1
                    ? $"批量完成：{succeeded} 个文件全部成功。输出位置：{output}"
                    : "完成。最终文件已写入：" + output);
                MessageBox.Show(this, inputs.Count > 1
                        ? $"批量解压完成：{succeeded} 个文件全部成功。{Environment.NewLine}{Environment.NewLine}输出位置：{output}"
                        : $"解压完成（{layers.Count} 层）：{Environment.NewLine}{output}",
                    "完成", MessageBoxButtons.OK, MessageBoxIcon.Information);
            }
            else
            {
                SetStatus($"批量结束：成功 {succeeded} 个，失败 {failures.Count} 个");
                Log($"结束：成功 {succeeded} 个，失败 {failures.Count} 个。");
                MessageBox.Show(this,
                    $"成功 {succeeded} 个，失败 {failures.Count} 个。{Environment.NewLine}{Environment.NewLine}" +
                    string.Join(Environment.NewLine, failures.Take(10)),
                    "部分文件失败", MessageBoxButtons.OK, MessageBoxIcon.Warning);
            }
        }
        catch (OperationCanceledException)
        {
            SetStatus("已取消");
        }
        catch (Exception ex)
        {
            SetStatus("解压中止，请查看日志");
            LogException("解压中止", ex);
            MessageBox.Show(this, ex.Message, "解压失败", MessageBoxButtons.OK, MessageBoxIcon.Error);
        }
        finally
        {
            if (engineRoot is not null) TryDeleteDirectory(engineRoot);
            _startButton.Enabled = true;
        }
    }

    private static readonly string[] SupportedArchiveExtensions = { ".zip", ".mp4", ".7z", ".pea", ".enc" };

    private async Task ExtractChainAsync(string peaZip, string sevenZip, string input, string output, string temporaryBase, IReadOnlyList<LayerPlan> plan)
    {
        var workPath = Path.Combine(temporaryBase, ".FourLayerExtractor-" + Guid.NewGuid().ToString("N"));
        var temporaryFiles = Directory.CreateDirectory(workPath);
        temporaryFiles.Attributes |= FileAttributes.Hidden;
        Log("中间文件目录：" + temporaryFiles.FullName);
        try
        {
            var threadSafeLog = new Action<string>(message =>
            {
                if (InvokeRequired) BeginInvoke(new Action(() => Log(message)));
                else Log(message);
            });

            var roots = new List<string>();
            var completedLayers = 0;
            for (var index = 0; index < plan.Count; index++)
            {
                var layer = plan[index];
                var stage = Path.Combine(temporaryFiles.FullName, $"layer{index + 1}");
                Directory.CreateDirectory(stage);

                List<string> produced;
                if (index == 0)
                {
                    Log($"第 1/{plan.Count} 层：{Path.GetFileName(input)}（{DescribeEngine(layer.Engine)}）");
                    await ExtractLayerAsync(peaZip, sevenZip, input, stage, layer, temporaryFiles.FullName, threadSafeLog);
                    produced = new List<string> { stage };
                }
                else
                {
                    var candidates = FindArchives(roots, SupportedArchiveExtensions);
                    if (candidates.Count == 0)
                    {
                        Log($"第 {index + 1} 层没有找到可解压的压缩包，按 {completedLayers} 层结束（这个文件的层数少于设置）。");
                        break;
                    }

                    Log($"第 {index + 1}/{plan.Count} 层：找到 {candidates.Count} 个压缩包（{DescribeEngine(layer.Engine)}）");
                    produced = new List<string>();
                    foreach (var archive in candidates)
                    {
                        var name = Path.GetFileNameWithoutExtension(archive);
                        var destination = UniqueDirectoryPath(stage, name + "_解压结果");
                        await ExtractLayerAsync(peaZip, sevenZip, archive, destination, layer, temporaryFiles.FullName, threadSafeLog);
                        produced.Add(destination);
                    }
                }

                completedLayers = index + 1;
                roots = produced;
                ReportProgress(completedLayers * 100.0 / plan.Count);

                var hasMore = index + 1 < plan.Count && FindArchives(roots, SupportedArchiveExtensions).Count > 0;
                if (!hasMore)
                {
                    if (index + 1 < plan.Count)
                        Log($"第 {completedLayers} 层之后没有发现新的压缩包，按 {completedLayers} 层结束。");
                    break;
                }

                if (index >= 1) TryDeleteDirectory(Path.Combine(temporaryFiles.FullName, $"layer{index}"));
            }

            SetStatus("正在整理最终文件…");
            await Task.Run(() =>
            {
                if (roots.Count == 1) CopyFinalOutput(roots[0], output);
                else foreach (var root in roots)
                    CopyFinalOutput(root, Path.Combine(output, Path.GetFileName(root.TrimEnd(Path.DirectorySeparatorChar))));
            });

            if (_deleteOuter.Checked)
            {
                try
                {
                    File.Delete(input);
                    Log("已按设置删除最外层原文件。");
                }
                catch (Exception ex)
                {
                    Log("最终文件已完成，但最外层原文件未能删除：" + ex.Message);
                }
            }

            LogFinalFolder(output);
        }
        finally
        {
            TryDeleteDirectory(temporaryFiles.FullName);
        }
    }

    private List<LayerPlan> CollectLayers()
    {
        var plan = new List<LayerPlan>();
        for (var i = 0; i < MaxLayers; i++)
        {
            if (!_layerEnabled[i].Checked) continue;
            var engine = (LayerEngine)Math.Clamp(_layerEngine[i].SelectedIndex, 0, 3);
            plan.Add(new LayerPlan(plan.Count + 1, engine, _passwords[i].Text));
        }
        return plan;
    }

    private async Task ExtractLayerAsync(string peaZip, string sevenZip, string archive, string destination, LayerPlan layer, string workDirectory, Action<string> threadSafeLog)
    {
        Log($"第 {layer.Number} 层源文件：{archive}");
        Log($"第 {layer.Number} 层输出目录：{destination}");
        var engine = layer.Engine;
        if (engine == LayerEngine.Auto)
        {
            var extension = Path.GetExtension(archive);
            if (string.Equals(extension, ".enc", StringComparison.OrdinalIgnoreCase) && !ParanoiaV4.IsParanoia(archive))
            {
                SetStatus("正在识别 ENC 文件格式…");
                var sevenZipWorks = await IsSupportedBySevenZipAsync(sevenZip, archive, layer.Password);
                Log(sevenZipWorks ? "ENC 识别为 ZIP/7z 兼容归档。" : "ENC 不是 Paranoia v3/v4 容器，尝试按 PEA 处理。");
                engine = sevenZipWorks ? LayerEngine.SevenZip : LayerEngine.PeaZip;
            }
            else
            {
                engine = DetectEngine(archive);
            }
        }

        switch (engine)
        {
            case LayerEngine.Paranoia:
                SetStatus("正在解密 Paranoia .enc…");
                Log("检测到 Paranoia / S.S.E. 加密容器，使用内置解密器。");
                var attempts = new List<string> { layer.Password };
                if (layer.Engine == LayerEngine.Auto) attempts.AddRange(OtherVaultPasswords(layer.Password));
                InvalidDataException? decryptError = null;
                for (var attempt = 0; attempt < attempts.Count; attempt++)
                {
                    var candidate = attempts[attempt];
                    var payloadZip = Path.Combine(workDirectory, "paranoia-" + Guid.NewGuid().ToString("N") + ".zip");
                    try
                    {
                        if (attempt > 0) Log($"解密失败，改用密码库里的第 {attempt + 1} 个密码重试…");
                        await Task.Run(() => ParanoiaV4.DecryptToFile(archive, candidate, payloadZip, threadSafeLog));
                        Log("Paranoia 解密完成，开始解出内部归档。");
                        await ExtractOneAsync(peaZip, sevenZip, true, payloadZip, destination, string.Empty, workDirectory);
                        decryptError = null;
                        break;
                    }
                    catch (InvalidDataException ex)
                    {
                        decryptError = ex;
                        Log("解密未通过：" + ex.Message);
                    }
                    finally
                    {
                        try { File.Delete(payloadZip); } catch { }
                    }
                }
                if (decryptError is not null) throw decryptError;
                break;

            case LayerEngine.PeaZip:
                await ExtractOneAsync(peaZip, sevenZip, false, archive, destination, layer.Password, workDirectory);
                break;

            default:
                try
                {
                    await ExtractOneAsync(peaZip, sevenZip, true, archive, destination, layer.Password, workDirectory);
                }
                catch (InvalidDataException) when (layer.Engine == LayerEngine.Auto)
                {
                    var recovered = false;
                    foreach (var alternative in OtherVaultPasswords(layer.Password))
                    {
                        ClearDirectory(destination);
                        try
                        {
                            await ExtractOneAsync(peaZip, sevenZip, true, archive, destination, alternative, workDirectory);
                            Log($"第 {layer.Number} 层当前密码解不开，已自动改用密码库里的另一个密码并成功。");
                            recovered = true;
                            break;
                        }
                        catch (InvalidDataException)
                        {
                        }
                    }
                    if (!recovered) throw;
                }
                break;
        }
    }

    private IEnumerable<string> OtherVaultPasswords(string current)
    {
        var seen = new HashSet<string>(StringComparer.Ordinal);
        if (!string.IsNullOrEmpty(current)) seen.Add(current);
        foreach (var entry in _passwordVault.Entries)
            if (!string.IsNullOrEmpty(entry.Password) && seen.Add(entry.Password)) yield return entry.Password;
        if (_passwordVault.LastPasswords is not null)
            foreach (var value in _passwordVault.LastPasswords)
                if (!string.IsNullOrEmpty(value) && seen.Add(value)) yield return value;
    }

    private static LayerEngine DetectEngine(string archive)
    {
        var extension = Path.GetExtension(archive);
        if (string.Equals(extension, ".enc", StringComparison.OrdinalIgnoreCase))
            return ParanoiaV4.IsParanoia(archive) ? LayerEngine.Paranoia : LayerEngine.SevenZip;
        if (string.Equals(extension, ".pea", StringComparison.OrdinalIgnoreCase)) return LayerEngine.PeaZip;
        return LayerEngine.SevenZip;
    }

    private static string DescribeEngine(LayerEngine engine) => engine switch
    {
        LayerEngine.PeaZip => "指定 PEA",
        LayerEngine.SevenZip => "指定 7-Zip",
        LayerEngine.Paranoia => "指定 Paranoia",
        _ => "引擎自动"
    };

    private static string EnsurePeaZipAvailable(string cacheRoot)
    {
        const string portableFolder = "peazip_portable-11.4.0.WIN64";
        var executable = Path.Combine(cacheRoot, portableFolder, "peazip.exe");
        if (File.Exists(executable)) return executable;

        Directory.CreateDirectory(cacheRoot);
        using var resource = Assembly.GetExecutingAssembly().GetManifestResourceStream(EngineResourceName)
            ?? throw new InvalidOperationException("程序内置的解压引擎资源缺失。");
        using var archive = new ZipArchive(resource, ZipArchiveMode.Read);
        archive.ExtractToDirectory(cacheRoot, overwriteFiles: true);
        if (!File.Exists(executable)) throw new InvalidOperationException("无法从程序中释放 PeaZip 解压引擎。");
        return executable;
    }

    private static async Task<bool> IsSupportedBySevenZipAsync(string sevenZip, string archivePath, string password)
    {
        var startInfo = new ProcessStartInfo
        {
            FileName = sevenZip,
            WorkingDirectory = Path.GetDirectoryName(sevenZip)!,
            UseShellExecute = false,
            CreateNoWindow = true,
            WindowStyle = ProcessWindowStyle.Hidden,
            RedirectStandardOutput = true,
            RedirectStandardError = true
        };
        startInfo.ArgumentList.Add("l");
        startInfo.ArgumentList.Add("-bd");
        startInfo.ArgumentList.Add("-y");
        if (!string.IsNullOrEmpty(password)) startInfo.ArgumentList.Add("-p" + password);
        startInfo.ArgumentList.Add(archivePath);

        using var process = new Process { StartInfo = startInfo };
        process.OutputDataReceived += (_, _) => { };
        process.ErrorDataReceived += (_, _) => { };
        if (!process.Start()) return false;
        process.BeginOutputReadLine();
        process.BeginErrorReadLine();
        await process.WaitForExitAsync();
        process.WaitForExit();
        return process.ExitCode is 0 or 1;
    }

    private async Task ExtractOneAsync(string peaZip, string sevenZip, bool useSevenZip, string archivePath, string destination, string password, string temporaryDirectory)
    {
        var isMp4 = string.Equals(Path.GetExtension(archivePath), ".mp4", StringComparison.OrdinalIgnoreCase);
        var toolArchive = archivePath;
        var temporaryArchiveCopy = string.Empty;
        var retryDirectory = string.Empty;
        try
        {
            Directory.CreateDirectory(destination);

            // 中间层的 .mp4 其实就是 ZIP：在临时目录里直接改后缀，零拷贝。
            if (isMp4 && IsInside(archivePath, temporaryDirectory))
            {
                var renamed = Path.ChangeExtension(archivePath, ".zip");
                try
                {
                    File.Move(archivePath, renamed, overwrite: true);
                    toolArchive = renamed;
                    Log("已把中间层 .mp4 后缀改为 .zip：" + Path.GetFileName(renamed));
                }
                catch (Exception ex)
                {
                    Log("改后缀失败，直接按内容尝试解压：" + ex.Message);
                }
            }

            // “视频 + 追加 ZIP”的中间层：mp4 改名为 .zip 之后，7-Zip 仍然认为不是归档
            // （ZIP 内部的偏移是相对 ZIP 起点算的，前面多了一段视频）。把内嵌 ZIP 切出来再解压。
            if (useSevenZip && TryCutPrependedZip(toolArchive, out var cutPath, out var prefixLength))
            {
                Log($"检测到 ZIP 前面有 {prefixLength / 1024.0 / 1024.0:F1} MB 视频数据，已切出内嵌 ZIP：{Path.GetFileName(cutPath)}");
                toolArchive = cutPath;
                temporaryArchiveCopy = cutPath;
            }

            var exitCode = await RunExtractorAsync(useSevenZip ? sevenZip : peaZip, useSevenZip, toolArchive, destination, password, false);

            if (exitCode != 0 && useSevenZip)
            {
                Log("直接解压失败，改为复制临时 ZIP 重试（原文件不动）。");
                var copyPath = Path.Combine(temporaryDirectory, Guid.NewGuid().ToString("N") + ".zip");
                File.Copy(toolArchive, copyPath, overwrite: true);
                exitCode = await RunExtractorAsync(sevenZip, true, copyPath, destination, password, false);
                if (temporaryArchiveCopy != copyPath)
                {
                    try { File.Delete(copyPath); } catch { }
                }
            }
            else if (exitCode != 0 && !useSevenZip)
            {
                // 路径里如果有空格、特殊字符或位于网络盘，PeaZip 有时直接拒绝；复制到一个独立子目录再试一次。
                Log("PEA 直接解压失败，复制到临时子目录短路径后重试（原文件不动）。");
                retryDirectory = Path.Combine(temporaryDirectory, "pea-retry-" + Guid.NewGuid().ToString("N"));
                Directory.CreateDirectory(retryDirectory);
                temporaryArchiveCopy = Path.Combine(retryDirectory, "archive" + Path.GetExtension(toolArchive));
                File.Copy(toolArchive, temporaryArchiveCopy, overwrite: true);
                exitCode = await RunExtractorAsync(peaZip, false, temporaryArchiveCopy, destination, password, true);
            }

            if (exitCode != 0)
            {
                var engine = useSevenZip ? "7-Zip" : "PeaZip";
                var hint = useSevenZip ? string.Empty : "（已自动尝试多种调用方式；工作目录里的 pea-debug.txt 记录了每次调用结果）";
                throw new InvalidDataException($"{engine} 返回错误代码 {exitCode}：{Path.GetFileName(archivePath)}{hint}");
            }
            if (!Directory.Exists(destination) || !Directory.EnumerateFileSystemEntries(destination, "*", SearchOption.AllDirectories).Any())
                throw new InvalidDataException("解压结果为空，请检查密码和压缩包：" + Path.GetFileName(archivePath));
        }
        finally
        {
            if (!string.IsNullOrEmpty(temporaryArchiveCopy))
            {
                try { File.Delete(temporaryArchiveCopy); }
                catch (Exception ex) { Log("临时归档未能立即清理：" + ex.Message); }
            }
            if (!string.IsNullOrEmpty(retryDirectory)) TryDeleteDirectory(retryDirectory);
        }
    }


    /// <summary>
    /// 中间层常见“视频 + 追加 ZIP”：ZIP 内部所有偏移都相对 ZIP 起点，
    /// 前面多了视频数据，7-Zip（含改名后的 .zip）会直接判定“不是归档”。
    /// 这里把 [内嵌 ZIP 起点, 文件末尾] 切出来存成干净 .zip，再交给 7-Zip。支持 Zip64。
    /// </summary>
    private bool TryCutPrependedZip(string source, out string cutPath, out long prefixLength)
    {
        cutPath = string.Empty;
        prefixLength = 0;
        try
        {
            using var input = new FileStream(source, FileMode.Open, FileAccess.Read, FileShare.Read, 1 << 16);
            var length = input.Length;
            if (length < 22) return false;

            var tailSize = (int)Math.Min(length, 512 * 1024);
            var tail = new byte[tailSize];
            input.Position = length - tailSize;
            input.ReadExactly(tail);
            var tailBase = length - tailSize;

            var eocdIndex = -1;
            for (var i = tailSize - 22; i >= 0; i--)
            {
                if (tail[i] == 0x50 && tail[i + 1] == 0x4B && tail[i + 2] == 0x05 && tail[i + 3] == 0x06)
                {
                    eocdIndex = i;
                    break;
                }
            }
            if (eocdIndex < 0) return false;

            long cdSize = BitConverter.ToUInt32(tail, eocdIndex + 12);
            long cdOffset = BitConverter.ToUInt32(tail, eocdIndex + 16);
            var cdEnd = tailBase + eocdIndex;

            // Zip64：EOCD 前 20 字节是 locator，再前 56 字节是 zip64 EOCD 记录，中央目录到那里为止。
            if (eocdIndex >= 76
                && BitConverter.ToUInt32(tail, eocdIndex - 20) == 0x07064B50
                && BitConverter.ToUInt32(tail, eocdIndex - 76) == 0x06064B50)
            {
                cdSize = (long)BitConverter.ToUInt64(tail, eocdIndex - 76 + 40);
                cdOffset = (long)BitConverter.ToUInt64(tail, eocdIndex - 76 + 48);
                cdEnd = tailBase + eocdIndex - 76;
            }

            var cdStart = cdEnd - cdSize;
            if (cdStart < 0 || cdStart >= length) return false;

            var prefix = cdStart - cdOffset;
            if (prefix <= 0) return false;              // 没有前缀，正常 ZIP，不用处理

            input.Position = cdStart;
            var signature = new byte[4];
            input.ReadExactly(signature);
            if (signature[0] != 0x50 || signature[1] != 0x4B || signature[2] != 0x01 || signature[3] != 0x02) return false;

            cutPath = Path.Combine(Path.GetDirectoryName(source) ?? Path.GetTempPath(),
                "inner-" + Guid.NewGuid().ToString("N") + ".zip");
            input.Position = prefix;
            using (var output = new FileStream(cutPath, FileMode.Create, FileAccess.Write, FileShare.None, 1 << 20))
            {
                input.CopyTo(output, 4 << 20);
            }

            prefixLength = prefix;
            return true;
        }
        catch (Exception ex)
        {
            Log("切出内嵌 ZIP 失败：" + ex.Message);
            cutPath = string.Empty;
            return false;
        }
    }

    private static bool IsInside(string path, string root)
    {
        var full = Path.GetFullPath(path);
        var fullRoot = Path.GetFullPath(root).TrimEnd(Path.DirectorySeparatorChar) + Path.DirectorySeparatorChar;
        return full.StartsWith(fullRoot, StringComparison.OrdinalIgnoreCase);
    }

    private async Task<int> RunExtractorAsync(string executable, bool useSevenZip, string archivePath, string destination, string password, bool allowStrayHarvest)
    {
        if (useSevenZip)
        {
            var args = new List<string> { "x", archivePath, "-o" + destination, "-y" };
            // 密码一律照传：7-Zip 26 的命令行走 Unicode，中文密码实测可用；
            // 不传反而会卡在交互式输入那里。
            if (!string.IsNullOrEmpty(password)) args.Add("-p" + password);
            Log("引擎：7-Zip CLI");
            Log("正在解压：" + Path.GetFileName(archivePath));
            var code = await RunProcessAsync(executable, args, hidden: true);
            if (code == 0) Log("完成：" + Path.GetFileName(destination));
            return code;
        }

        // 密码框靠 UI 自动化填；并行的多个 PeaZip 各弹各的框，由 PeaZipPassword 认领区分。
        return await ExtractPeaAsync(executable, archivePath, destination, password).ConfigureAwait(false);
    }

    private async Task<int> ExtractPeaAsync(string executable, string archivePath, string destination, string password)
    {
        Log("引擎：PeaZip PEA");
        Log("正在解压：" + Path.GetFileName(archivePath));

        // 这一版 PeaZip 解压时不认命令行里的 -p，会弹密码框。
        // 做法：照常带 -p 启动，同时盯住它的窗口，一旦出现密码输入框就自动填密码并回车。
        var orders = new[] { true, false };
        if (_passwordVault.PeaZipForm == 1) orders = new[] { false, true };

        var report = new List<string>();
        var lastCode = -1;

        async Task<bool> AttemptAsync(string archiveForPea, bool destinationFirst, bool isolated)
        {
            var args = new List<string> { "-ext2simplei" };
            if (destinationFirst) { args.Add(destination); args.Add(archiveForPea); }
            else { args.Add(archiveForPea); args.Add(destination); }
            if (!string.IsNullOrEmpty(password)) args.Add("-p" + password);

            ClearDirectory(destination);
            var outputRoot = Path.GetDirectoryName(Path.GetFullPath(archiveForPea)) ?? destination;
            var outcome = await RunPeaZipAsync(
                executable,
                args,
                () => HasAnyFile(destination) || (isolated && HasAnyFile(outputRoot)),
                password);
            lastCode = outcome.ExitCode;
            report.Add($"{string.Join(" ", MaskPassword(args))}  ->  退出码 {outcome.ExitCode}，自动填密码 {outcome.Injected} 次");

            if (await WaitForContentAsync(destination, outcome.ExitCode == 0 ? 30000 : 5000)) return true;
            return isolated && TryHarvestStrayOutput(archiveForPea, destination, report);
        }

        var success = false;
        var usedDestinationFirst = orders[0];
        foreach (var destinationFirst in orders)
        {
            usedDestinationFirst = destinationFirst;
            if (await AttemptAsync(archivePath, destinationFirst, false)) { success = true; break; }
        }

        if (!success)
        {
            Log("直接解压没有产出，改用隔离副本重试一次（原文件不动）。");
            var folder = Path.Combine(Path.GetDirectoryName(destination) ?? Path.GetTempPath(), "pea-copy-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(folder);
            var isolatedArchive = Path.Combine(folder, "archive" + Path.GetExtension(archivePath));
            File.Copy(archivePath, isolatedArchive, overwrite: true);
            foreach (var destinationFirst in orders)
            {
                usedDestinationFirst = destinationFirst;
                if (await AttemptAsync(isolatedArchive, destinationFirst, true)) { success = true; break; }
            }
        }

        if (success)
        {
            RememberPeaForm(usedDestinationFirst ? 0 : 1);
            Log("完成：" + Path.GetFileName(destination));
            return 0;
        }

        var manual = false;
        await PeaGate.WaitAsync().ConfigureAwait(false);
        try
        {
            manual = await TryManualPeaAsync(destination, archivePath, executable).ConfigureAwait(false);
        }
        finally
        {
            PeaGate.Release();
        }
        if (manual)
        {
            Log("完成：" + Path.GetFileName(destination));
            return 0;
        }

        try
        {
            var reportPath = Path.Combine(Path.GetDirectoryName(destination) ?? destination, "pea-debug.txt");
            Log("PeaZip 调用诊断：" + Environment.NewLine + string.Join(Environment.NewLine, report));
            File.WriteAllLines(reportPath, report);
            Log("PeaZip 解压失败，诊断记录：" + reportPath);
        }
        catch
        {
        }

        return lastCode;
    }

    private async Task<bool> TryManualPeaAsync(string destination, string archivePath, string peaZip)
    {
        var answer = MessageBox.Show(
            this,
            "自动填写密码没有成功。点“确定”后 PeaZip 会打开，请手动输入第 1 层密码，" +
            "输入后让它解压，本程序检测到文件出现会继续跑剩下 3 层。",
            "需要手动输入一次密码",
            MessageBoxButtons.OKCancel,
            MessageBoxIcon.Information);
        if (answer != DialogResult.OK) return false;

        ClearDirectory(destination);
        Log("已打开 PeaZip，请手动输入第 1 层密码…");
        var args = new List<string> { "-ext2simplei", destination, archivePath };
        var run = RunPeaZipAsync(peaZip, args, () => false, string.Empty);

        var waited = 0;
        while (waited < 1200)
        {
            if (HasAnyFile(destination)) break;
            if (run.IsCompleted && !HasAnyFile(destination)) break;
            await Task.Delay(1000);
            waited++;
            if (waited % 30 == 0) Log($"等待手动解压… 已等 {waited} 秒");
        }

        if (!HasAnyFile(destination))
        {
            Log("手动模式没有产生文件，先停在这里。");
            return false;
        }

        await Task.Delay(3000);
        Log("检测到第 1 层已解出，继续后续层。");
        return true;
    }

    private static bool IsAsciiOnly(string text)
    {
        foreach (var ch in text)
            if (ch > 126 || ch < 32) return false;
        return true;
    }

    private void RememberPeaForm(int form)
    {
        if (_passwordVault.PeaZipForm == form) return;
        _passwordVault.PeaZipForm = form;
        SavePasswordVault();
    }

    private static List<string> BuildPeaZipArguments(string peaSwitch, bool destinationFirst, int placement, string destination, string archivePath, string password)
    {
        var positional = peaSwitch.StartsWith("-ext2here", StringComparison.Ordinal)
            ? new[] { "-o" + destination, archivePath }
            : destinationFirst ? new[] { destination, archivePath } : new[] { archivePath, destination };
        var args = new List<string> { peaSwitch };
        if (string.IsNullOrEmpty(password))
        {
            args.AddRange(positional);
            return args;
        }

        switch (placement)
        {
            case 1:
                args.Add("-p" + password);
                args.AddRange(positional);
                break;
            case 2:
                args.AddRange(positional);
                args.Add("-p");
                args.Add(password);
                break;
            case 3:
                args.Add("-p");
                args.Add(password);
                args.AddRange(positional);
                break;
            default:
                args.AddRange(positional);
                args.Add("-p" + password);
                break;
        }
        return args;
    }

    private void ClearDirectory(string directory)
    {
        try
        {
            if (!Directory.Exists(directory)) return;
            foreach (var entry in Directory.EnumerateFileSystemEntries(directory))
            {
                try
                {
                    if (Directory.Exists(entry)) Directory.Delete(entry, true);
                    else File.Delete(entry);
                }
                catch
                {
                }
            }
        }
        catch
        {
        }
    }

    private bool TryHarvestStrayOutput(string archivePath, string destination, List<string> report)
    {
        try
        {
            var archiveDirectory = Path.GetDirectoryName(Path.GetFullPath(archivePath))!;
            if (!Directory.Exists(archiveDirectory) || !Directory.Exists(destination)) return false;

            var archiveFull = Path.GetFullPath(archivePath);
            var destinationFull = Path.GetFullPath(destination);
            var strays = Directory.EnumerateFileSystemEntries(archiveDirectory)
                .Where(item => !string.Equals(Path.GetFullPath(item), archiveFull, StringComparison.OrdinalIgnoreCase)
                            && !string.Equals(Path.GetFullPath(item), Path.GetFullPath(destination), StringComparison.OrdinalIgnoreCase))
                .ToList();

            if (strays.Count == 0) return false;

            report.Add("检测到压缩包旁边的产物：" + string.Join(", ", strays.Select(Path.GetFileName)));
            foreach (var stray in strays)
            {
                var target = Path.Combine(destinationFull, Path.GetFileName(stray));
                if (File.Exists(target) || Directory.Exists(target)) continue;
                if (Directory.Exists(stray)) Directory.Move(stray, target);
                else File.Move(stray, target);
            }

            return HasAnyFile(destinationFull);
        }
        catch (Exception ex)
        {
            report.Add("搬运产物失败：" + ex.Message);
            return false;
        }
    }

    private static IEnumerable<string> MaskPassword(List<string> arguments)
    {
        foreach (var argument in arguments)
            yield return argument.StartsWith("-p", StringComparison.Ordinal) && argument.Length > 2 ? "-p***" : argument;
    }

    private async Task<(int ExitCode, int Injected)> RunPeaZipAsync(string executable, List<string> arguments, Func<bool> produced, string password)
    {
        var startInfo = new ProcessStartInfo
        {
            FileName = executable,
            WorkingDirectory = Path.GetDirectoryName(executable)!,
            UseShellExecute = false,
            WindowStyle = ProcessWindowStyle.Normal
        };
        foreach (var argument in arguments) startInfo.ArgumentList.Add(argument);

        using var process = new Process { StartInfo = startInfo };
        if (!process.Start()) throw new InvalidOperationException("无法启动 PeaZip。");

        var attempts = new Dictionary<(IntPtr Dialog, IntPtr Edit), int>();
        var lastAttempt = new Dictionary<(IntPtr Dialog, IntPtr Edit), DateTime>();
        var injections = 0;
        var ticks = 0;
        var clock = Stopwatch.StartNew();
        DateTime? exitedAt = null;

        while (true)
        {
            await Task.Delay(400);
            ticks++;

            // PeaZip 与它的 PEA 后端（pea.exe）都可能弹密码框，所以按进程族找窗口。
            if (!string.IsNullOrEmpty(password) && injections < 24
                && PeaZipPassword.TryFind(process, out var target) && !produced())
            {
                var key = (target.Dialog, target.Edit);
                attempts.TryGetValue(key, out var used);
                lastAttempt.TryGetValue(key, out var last);
                var cooled = last == default || (DateTime.UtcNow - last).TotalSeconds >= 8;
                if (used < 2 && cooled && PeaZipPassword.TryClaim(target))
                {
                    var filled = PeaZipPassword.Submit(target, password, Log);
                    PeaZipPassword.ReleaseSoon(target);
                    attempts[key] = used + 1;
                    lastAttempt[key] = DateTime.UtcNow;
                    injections++;
                    var where = string.IsNullOrWhiteSpace(target.Title) ? "PeaZip 密码框" : target.Title;
                    Log(filled
                        ? $"已填写密码并点击确定：{where}（第 {used + 1} 次）"
                        : $"已尝试填写密码：{where}（第 {used + 1} 次，未读回文本）");
                }
            }

            if (process.HasExited)
            {
                // PeaZip 可能把任务转给已有实例后自己先退出：再盯 30 秒，等那个实例的密码框和产物。
                exitedAt ??= DateTime.UtcNow;
                if (produced()) break;
                if ((DateTime.UtcNow - exitedAt.Value).TotalSeconds >= 30) break;
            }
            else
            {
                if (ticks % 150 == 0) Log($"PeaZip 仍在解压… 已等待 {(int)clock.Elapsed.TotalSeconds} 秒");
                if (clock.Elapsed.TotalMinutes >= 60)
                {
                    Log("PeaZip 超过 60 分钟没有结束，已强制关闭。");
                    try { process.Kill(true); } catch { }
                    break;
                }
            }
        }

        var exitCode = process.HasExited ? process.ExitCode : -1;
        return (exitCode, injections);
    }



    private static async Task<bool> WaitForContentAsync(string directory, int timeoutMs)
    {
        var deadline = DateTime.UtcNow.AddMilliseconds(timeoutMs);
        while (true)
        {
            if (HasAnyFile(directory)) return true;
            if (DateTime.UtcNow >= deadline) return false;
            await Task.Delay(300);
        }
    }

    private static bool HasAnyFile(string directory)
    {
        try
        {
            return Directory.Exists(directory)
                && Directory.EnumerateFileSystemEntries(directory, "*", SearchOption.AllDirectories).Any();
        }
        catch
        {
            return false;
        }
    }

    private async Task<int> RunProcessAsync(string executable, List<string> arguments, bool hidden)
    {
        var startInfo = new ProcessStartInfo
        {
            FileName = executable,
            WorkingDirectory = Path.GetDirectoryName(executable)!,
            UseShellExecute = false,
            CreateNoWindow = hidden,
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            WindowStyle = hidden ? ProcessWindowStyle.Hidden : ProcessWindowStyle.Normal
        };
        foreach (var argument in arguments) startInfo.ArgumentList.Add(argument);

        using var process = new Process { StartInfo = startInfo };
        process.OutputDataReceived += (_, e) => { if (!string.IsNullOrWhiteSpace(e.Data)) Log("[引擎输出] " + e.Data); };
        process.ErrorDataReceived += (_, e) => { if (!string.IsNullOrWhiteSpace(e.Data)) Log("[引擎错误] " + e.Data); };
        if (!process.Start()) throw new InvalidOperationException("无法启动解压引擎。");
        Log($"解压引擎进程：{Path.GetFileName(executable)}，PID={process.Id}");
        process.BeginOutputReadLine();
        process.BeginErrorReadLine();
        // 把 stdin 关掉：万一没传密码，7-Zip 会当场报错，而不是卡在输入提示上。
        try { process.StandardInput.Close(); } catch { }
        await process.WaitForExitAsync();
        process.WaitForExit();
        Log($"解压引擎进程退出：PID={process.Id}，退出码={process.ExitCode}");
        return process.ExitCode;
    }

    private static void CopyFinalOutput(string stagedOutput, string destination)
    {
        var files = Directory.EnumerateFiles(stagedOutput, "*", SearchOption.AllDirectories).ToList();
        var directories = Directory.EnumerateDirectories(stagedOutput, "*", SearchOption.AllDirectories).ToList();

        foreach (var directory in directories)
        {
            var target = Path.Combine(destination, Path.GetRelativePath(stagedOutput, directory));
            if (File.Exists(target)) throw new IOException("输出位置已有同名文件：" + target);
        }
        foreach (var file in files)
        {
            var target = Path.Combine(destination, Path.GetRelativePath(stagedOutput, file));
            if (File.Exists(target) || Directory.Exists(target)) throw new IOException("输出位置已有同名内容：" + target);
        }

        foreach (var directory in directories.OrderBy(x => x.Length))
            Directory.CreateDirectory(Path.Combine(destination, Path.GetRelativePath(stagedOutput, directory)));
        foreach (var file in files)
        {
            var target = Path.Combine(destination, Path.GetRelativePath(stagedOutput, file));
            Directory.CreateDirectory(Path.GetDirectoryName(target)!);
            try
            {
                // 同一卷内是重命名，几乎零成本；跨卷时 File.Move 会抛 IOException 再回退复制。
                File.Move(file, target, overwrite: false);
            }
            catch (IOException)
            {
                File.Copy(file, target, overwrite: false);
                File.Delete(file);
            }
        }
    }

    private void TryDeleteDirectory(string path)
    {
        if (!Directory.Exists(path)) return;
        try
        {
            var directory = new DirectoryInfo(path);
            directory.Attributes &= ~FileAttributes.Hidden;
            directory.Delete(recursive: true);
            Log("已清理临时内容：" + Path.GetFileName(path));
        }
        catch (Exception ex)
        {
            Log("临时内容清理未完成：" + ex.Message);
        }
    }

    private static List<string> FindArchives(IEnumerable<string> roots, string[] extensions)
    {
        var allowed = new HashSet<string>(extensions, StringComparer.OrdinalIgnoreCase);
        var found = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var root in roots)
        {
            if (!Directory.Exists(root)) continue;
            foreach (var file in Directory.EnumerateFiles(root, "*", SearchOption.AllDirectories))
                if (allowed.Contains(Path.GetExtension(file))) found.Add(file);
        }
        return found.OrderBy(x => x, StringComparer.OrdinalIgnoreCase).ToList();
    }

    private static string ArchiveBaseName(string path)
    {
        var name = Path.GetFileNameWithoutExtension(path);
        foreach (var suffix in new[] { ".mp4", ".enc", ".zip", ".7z", ".pea" })
            if (name.EndsWith(suffix, StringComparison.OrdinalIgnoreCase))
                name = name[..^suffix.Length];
        return string.IsNullOrWhiteSpace(name) ? Path.GetFileNameWithoutExtension(path) : name;
    }

    private static string UniqueTargetPath(string parent, string name, HashSet<string> used)
    {
        var candidate = Path.Combine(parent, name);
        for (var suffix = 2; used.Contains(candidate) || Directory.Exists(candidate) || File.Exists(candidate); suffix++)
            candidate = Path.Combine(parent, $"{name} ({suffix})");
        used.Add(candidate);
        return candidate;
    }

    private static string UniqueDirectoryPath(string parent, string name)
    {
        var candidate = Path.Combine(parent, name);
        for (var suffix = 2; Directory.Exists(candidate) || File.Exists(candidate); suffix++)
            candidate = Path.Combine(parent, $"{name} ({suffix})");
        return candidate;
    }

    private static List<string> ParseInputPaths(string text)
    {
        var result = new List<string>();
        var trimmed = text.Trim();
        if (trimmed.Length == 0) return result;

        // 支持把资源管理器里复制的一串带引号路径直接粘进来，也支持用 ; 或 | 分隔。
        if (trimmed.Contains('"'))
        {
            var parts = trimmed.Split('"');
            for (var i = 1; i < parts.Length; i += 2)
                if (parts[i].Trim().Length > 0) result.Add(parts[i].Trim());
            return result;
        }

        if (trimmed.Contains(';') || trimmed.Contains('|'))
        {
            foreach (var part in trimmed.Split(new[] { ';', '|' }, StringSplitOptions.RemoveEmptyEntries))
                if (part.Trim().Length > 0) result.Add(part.Trim());
            return result;
        }

        result.Add(trimmed);
        return result;
    }

    private void ShowPendingTasks(IReadOnlyList<string> inputs)
    {
        _taskList.BeginUpdate();
        try
        {
            _taskList.Items.Clear();
            foreach (var input in inputs)
            {
                var item = new ListViewItem("等待");
                item.SubItems.Add(Path.GetFileName(input));
                item.SubItems.Add(inputs.Count > 1 ? "解压后建同名子文件夹" : "解压完成后显示");
                item.ForeColor = System.Drawing.Color.DimGray;
                _taskList.Items.Add(item);
            }
        }
        finally
        {
            _taskList.EndUpdate();
        }
    }

    private void UpdateTaskRow(int index, string status, System.Drawing.Color color, string folder)
    {
        if (index < 0 || index >= _taskList.Items.Count) return;
        var item = _taskList.Items[index];
        item.Text = status;
        item.SubItems[2].Text = folder;
        item.ForeColor = color;
        item.EnsureVisible();
    }

    private void Ui(Action action)
    {
        if (!IsHandleCreated || IsDisposed) return;
        try
        {
            if (InvokeRequired) BeginInvoke(action);
            else action();
        }
        catch (ObjectDisposedException)
        {
        }
        catch (InvalidOperationException)
        {
        }
    }

    private void ReportProgress(double percent)
    {
        // 并行时进度按“完成的文件数”走，单文件阶段百分比会互相覆盖。
        if (_parallelism > 1) return;
        var total = Math.Max(1, _batchTotal);
        var value = (int)Math.Round((_batchIndex + Math.Clamp(percent, 0, 100) / 100.0) * 100.0 / total);
        Ui(() => _progressBar.Value = Math.Clamp(value, 0, 100));
    }

    private void LogFinalFolder(string output)
    {
        long bytes = 0;
        var count = 0;
        try
        {
            foreach (var file in Directory.EnumerateFiles(output, "*", SearchOption.AllDirectories))
            {
                count++;
                try { bytes += new FileInfo(file).Length; } catch { }
            }
        }
        catch (Exception ex)
        {
            Log("统计最终文件时出错：" + ex.Message);
        }

        Log("最终文件夹：" + output);
        Log($"最终文件：{count} 个，共 {FormatSize(bytes)}");
    }

    private static string FormatSize(long bytes)
    {
        string[] units = { "B", "KB", "MB", "GB", "TB" };
        double value = bytes;
        var unit = 0;
        while (value >= 1024 && unit < units.Length - 1) { value /= 1024; unit++; }
        return unit == 0 ? $"{bytes} B" : $"{value:F2} {units[unit]}";
    }

    private void SetStatus(string text) => Ui(() => _statusLabel.Text = text);

    private void Log(string message)
    {
        if (!IsHandleCreated || IsDisposed) return;
        if (InvokeRequired)
        {
            Ui(() => Log(message));
            return;
        }

        _log.AppendText($"{DateTime.Now:yyyy-MM-dd HH:mm:ss.fff}  {message}{Environment.NewLine}");
        _log.SelectionStart = _log.TextLength;
        _log.ScrollToCaret();
    }
}


internal sealed class PasswordVault
{
    public List<PasswordEntry> Entries { get; set; } = new();
    public string[] LastPasswords { get; set; } = new[] { "爱坤", "ikun", "ikun", "爱坤", "", "", "", "" };
    public string[] LastPresetNames { get; set; } = new string[8];
    public int[] LayerEngines { get; set; } = new int[8];
    public bool[] LayerEnabled { get; set; } = new[] { true, true, true, true, false, false, false, false };
    public bool UseRamDisk { get; set; }
    public int RamDiskSizeMb { get; set; } = 4096;
    public string TempPath { get; set; } = string.Empty;
    public int PeaZipForm { get; set; } = -1;
    public int Parallelism { get; set; } = 2;

    private static string[] FitStrings(string[]? values, string[] defaults)
    {
        var result = new string[8];
        for (var i = 0; i < result.Length; i++) result[i] = i < defaults.Length ? defaults[i] : string.Empty;
        if (values is not null)
            for (var i = 0; i < result.Length && i < values.Length; i++) result[i] = values[i] ?? string.Empty;
        return result;
    }

    public static PasswordVault CreateDefault()
    {
        var vault = new PasswordVault
        {
            Entries = new List<PasswordEntry>
            {
                new() { Name = "爱坤", Password = "爱坤" },
                new() { Name = "ikun", Password = "ikun" }
            },
            LastPasswords = new[] { "爱坤", "ikun", "ikun", "爱坤" },
            LastPresetNames = new string[8]
        };
        vault.Normalize();
        return vault;
    }

    public void Normalize()
    {
        Entries ??= new List<PasswordEntry>();
        Entries = Entries.Where(x => x is not null && !string.IsNullOrWhiteSpace(x.Name)).ToList();
        LastPasswords = FitStrings(LastPasswords, new[] { "爱坤", "ikun", "ikun", "爱坤" });
        LastPresetNames = FitStrings(LastPresetNames, Array.Empty<string>());

        var engines = new int[8];
        if (LayerEngines is not null)
            for (var i = 0; i < 8 && i < LayerEngines.Length; i++) engines[i] = Math.Clamp(LayerEngines[i], 0, 3);
        LayerEngines = engines;

        var enabled = new[] { true, true, true, true, false, false, false, false };
        if (LayerEnabled is not null)
            for (var i = 0; i < 8 && i < LayerEnabled.Length; i++) enabled[i] = LayerEnabled[i];
        LayerEnabled = enabled;
        TempPath ??= string.Empty;
        if (RamDiskSizeMb < 128 || RamDiskSizeMb > 262144) RamDiskSizeMb = 4096;
        if (Parallelism < 1 || Parallelism > 4) Parallelism = 2;
    }
}

internal sealed class PasswordEntry
{
    public string Name { get; set; } = string.Empty;
    public string Password { get; set; } = string.Empty;
    public override string ToString() => Name;
}

internal static class PasswordVaultStore
{
    public const string FileName = "passwords.json";
    private static string? _fallbackPath;

    public static string PortablePath => Path.Combine(AppContext.BaseDirectory, FileName);

    public static string ActivePath => _fallbackPath ?? PortablePath;

    private static string FallbackPath
    {
        get
        {
            var profile = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
            if (string.IsNullOrWhiteSpace(profile)) profile = Path.GetTempPath();
            return Path.Combine(profile, "FourLayerExtractor", FileName);
        }
    }

    public static PasswordVault Load()
    {
        if (File.Exists(PortablePath)) return Read(PortablePath);
        if (File.Exists(FallbackPath))
        {
            _fallbackPath = FallbackPath;
            return Read(FallbackPath);
        }
        return PasswordVault.CreateDefault();
    }

    private static PasswordVault Read(string path)
    {
        var json = File.ReadAllText(path);
        var vault = JsonSerializer.Deserialize<PasswordVault>(json)
            ?? throw new InvalidDataException("密码库文件内容无效。");
        vault.Normalize();
        return vault;
    }

    public static string? Save(PasswordVault vault)
    {
        var json = JsonSerializer.Serialize(vault, JsonOptions);
        try
        {
            WriteAtomic(PortablePath, json);
            _fallbackPath = null;
            return null;
        }
        catch (Exception ex) when (ex is UnauthorizedAccessException or IOException or NotSupportedException)
        {
            var directory = Path.GetDirectoryName(FallbackPath)!;
            Directory.CreateDirectory(directory);
            WriteAtomic(FallbackPath, json);
            _fallbackPath = FallbackPath;
            return "程序所在文件夹不可写，密码库已改存到：" + FallbackPath;
        }
    }

    private static void WriteAtomic(string path, string json)
    {
        var temporaryPath = path + ".tmp";
        try
        {
            File.WriteAllText(temporaryPath, json);
            File.Move(temporaryPath, path, overwrite: true);
        }
        finally
        {
            if (File.Exists(temporaryPath)) File.Delete(temporaryPath);
        }
    }

    private static readonly JsonSerializerOptions JsonOptions = new() { WriteIndented = true };
}

internal sealed class PasswordVaultForm : Form
{
    private readonly PasswordVault _vault;
    private readonly ListBox _entries = new();
    private readonly TextBox _name = new();
    private readonly TextBox _password = new();
    private readonly CheckBox _showPassword = new();
    private PasswordEntry? _selectedEntry;

    public PasswordVaultForm(PasswordVault vault)
    {
        _vault = vault;
        Text = "密码库";
        StartPosition = FormStartPosition.CenterParent;
        FormBorderStyle = FormBorderStyle.FixedDialog;
        MaximizeBox = false;
        ClientSize = new Size(560, 340);
        Font = new Font("Microsoft YaHei UI", 9F);

        _entries.Location = new Point(18, 18);
        _entries.Size = new Size(195, 302);
        _entries.SelectedIndexChanged += (_, _) => LoadSelectedEntry();
        Controls.Add(_entries);

        AddLabel("名称", 232, 24, 300, 22);
        _name.Location = new Point(232, 47);
        _name.Size = new Size(310, 26);
        Controls.Add(_name);

        AddLabel("密码", 232, 85, 300, 22);
        _password.Location = new Point(232, 108);
        _password.Size = new Size(310, 26);
        _password.UseSystemPasswordChar = true;
        Controls.Add(_password);

        _showPassword.Text = "显示密码";
        _showPassword.Location = new Point(232, 140);
        _showPassword.Size = new Size(130, 24);
        _showPassword.CheckedChanged += (_, _) => _password.UseSystemPasswordChar = !_showPassword.Checked;
        Controls.Add(_showPassword);

        var add = AddButton("新增", 232, 180, 88, 32);
        add.Click += (_, _) => ClearEditor();
        var save = AddButton("保存", 330, 180, 88, 32);
        save.Click += (_, _) => SaveEntry();
        var delete = AddButton("删除", 428, 180, 114, 32);
        delete.Click += (_, _) => DeleteEntry();

        AddLabel("明文保存，删除软件文件夹时一并删除：", 232, 228, 310, 22);
        AddLabel(PasswordVaultStore.ActivePath, 232, 250, 310, 44);
        RefreshEntries(null);
    }

    private void AddLabel(string text, int x, int y, int width, int height)
    {
        Controls.Add(new Label { Text = text, Location = new Point(x, y), Size = new Size(width, height) });
    }

    private Button AddButton(string text, int x, int y, int width, int height)
    {
        var button = new Button { Text = text, Location = new Point(x, y), Size = new Size(width, height) };
        Controls.Add(button);
        return button;
    }

    private void RefreshEntries(string? selectedName)
    {
        _entries.BeginUpdate();
        _entries.Items.Clear();
        foreach (var entry in _vault.Entries.OrderBy(x => x.Name, StringComparer.OrdinalIgnoreCase))
            _entries.Items.Add(entry);
        _entries.EndUpdate();
        _selectedEntry = selectedName is null
            ? null
            : _vault.Entries.FirstOrDefault(x => string.Equals(x.Name, selectedName, StringComparison.OrdinalIgnoreCase));
        _entries.SelectedItem = _selectedEntry;
        if (_selectedEntry is null && selectedName is null) ClearEditor();
    }

    private void LoadSelectedEntry()
    {
        if (_entries.SelectedItem is not PasswordEntry entry) return;
        _selectedEntry = entry;
        _name.Text = entry.Name;
        _password.Text = entry.Password;
    }

    private void ClearEditor()
    {
        _selectedEntry = null;
        _entries.ClearSelected();
        _name.Clear();
        _password.Clear();
        _name.Focus();
    }

    private void SaveEntry()
    {
        var name = _name.Text.Trim();
        var password = _password.Text;
        if (name.Length == 0 || password.Length == 0)
        {
            MessageBox.Show(this, "请填写名称和密码。", "密码库", MessageBoxButtons.OK, MessageBoxIcon.Warning);
            return;
        }

        var duplicate = _vault.Entries.FirstOrDefault(x => string.Equals(x.Name, name, StringComparison.OrdinalIgnoreCase));
        if (duplicate is not null && !ReferenceEquals(duplicate, _selectedEntry))
        {
            MessageBox.Show(this, "该名称已存在，请使用其他名称。", "密码库", MessageBoxButtons.OK, MessageBoxIcon.Warning);
            return;
        }

        if (_selectedEntry is null)
        {
            _selectedEntry = new PasswordEntry { Name = name, Password = password };
            _vault.Entries.Add(_selectedEntry);
        }
        else
        {
            _selectedEntry.Name = name;
            _selectedEntry.Password = password;
        }
        RefreshEntries(name);
    }

    private void DeleteEntry()
    {
        if (_entries.SelectedItem is not PasswordEntry entry) return;
        if (MessageBox.Show(this, $"删除密码项“{entry.Name}”？", "确认删除", MessageBoxButtons.YesNo, MessageBoxIcon.Question) != DialogResult.Yes) return;
        _vault.Entries.Remove(entry);
        ClearEditor();
        RefreshEntries(null);
    }
}

internal static class RamDiskManager
{
    public static string? FindImDisk()
    {
        var candidates = new List<string>();
        foreach (var root in new[] { Environment.GetEnvironmentVariable("ProgramFiles"), Environment.GetEnvironmentVariable("ProgramFiles(x86)") })
            if (!string.IsNullOrWhiteSpace(root)) candidates.Add(Path.Combine(root, "ImDisk Toolkit", "imdisk.exe"));
        candidates.Add(Path.Combine(Environment.SystemDirectory, "imdisk.exe"));
        return candidates.FirstOrDefault(File.Exists);
    }

    public const string DownloadUrl = "https://sourceforge.net/projects/imdisk-toolkit/files/";

    public static void ShowMissingImDiskError(IWin32Window owner)
    {
        var answer = MessageBox.Show(owner,
            "未找到 ImDisk（imdisk.exe），请先安装 ImDisk Toolkit 再使用 RAM 盘。" +
            Environment.NewLine + "ImDisk 安装包需单独下载。" +
            Environment.NewLine + Environment.NewLine + "官方下载链接：" + Environment.NewLine + DownloadUrl +
            Environment.NewLine + Environment.NewLine + "是否打开官方下载页？安装完成后回到本程序重试即可。",
            "缺少 ImDisk", MessageBoxButtons.YesNo, MessageBoxIcon.Error);
        if (answer == DialogResult.Yes) OpenDownloadPage();
    }

    public static void OpenDownloadPage()
    {
        try
        {
            Process.Start(new ProcessStartInfo(DownloadUrl) { UseShellExecute = true });
        }
        catch (Exception ex)
        {
            MessageBox.Show("无法打开浏览器：" + ex.Message + Environment.NewLine + DownloadUrl,
                "ImDisk 下载", MessageBoxButtons.OK, MessageBoxIcon.Warning);
        }
    }

    public static bool IsElevated
    {
        get
        {
            try
            {
                using var identity = System.Security.Principal.WindowsIdentity.GetCurrent();
                return new System.Security.Principal.WindowsPrincipal(identity)
                    .IsInRole(System.Security.Principal.WindowsBuiltInRole.Administrator);
            }
            catch
            {
                return false;
            }
        }
    }

    public static List<string> FreeLetters()
    {
        var used = DriveInfo.GetDrives()
            .Select(d => char.ToUpperInvariant(d.Name[0]))
            .ToHashSet();
        var letters = new List<string>();
        for (var letter = 'Z'; letter >= 'D'; letter--)
            if (!used.Contains(letter)) letters.Add(letter + ":");
        return letters;
    }

    public static (bool Ok, string Drive, string Error) Create(string imDisk, int sizeMb, string letter)
    {
        var arguments = $"-a -t vm -s {sizeMb}M -m {letter} -p \"/fs:ntfs /q /y /v:FourLayerRAM\"";
        var (ok, message) = Execute(imDisk, arguments);
        if (!ok) return (false, string.Empty, message);

        for (var i = 0; i < 60; i++)
        {
            Thread.Sleep(250);
            try
            {
                var info = new DriveInfo(letter);
                if (info.IsReady) return (true, letter, string.Empty);
            }
            catch (IOException) { }
        }
        return (false, string.Empty, "RAM 盘创建后未在预期时间内就绪。");
    }

    public static (bool Ok, string Error) Release(string imDisk, string drive)
    {
        var (ok, message) = Execute(imDisk, $"-D -m {drive}");
        if (!ok) return (false, message);

        for (var i = 0; i < 40; i++)
        {
            Thread.Sleep(250);
            if (!Directory.Exists(drive + Path.DirectorySeparatorChar)) return (true, string.Empty);
        }
        return (false, "RAM 盘卸载请求已发送，但盘符仍存在。");
    }

    private static (bool Ok, string Message) Execute(string executable, string arguments)
    {
        try
        {
            var startInfo = new ProcessStartInfo
            {
                FileName = executable,
                Arguments = arguments,
                UseShellExecute = true,
                WindowStyle = ProcessWindowStyle.Hidden
            };
            if (!IsElevated) startInfo.Verb = "runas";

            using var process = Process.Start(startInfo);
            if (process is null) return (false, "无法启动 ImDisk。");
            process.WaitForExit();
            if (!IsElevated) return (true, string.Empty);
            return process.ExitCode == 0
                ? (true, string.Empty)
                : (false, "ImDisk 返回代码 " + process.ExitCode);
        }
        catch (System.ComponentModel.Win32Exception ex)
        {
            return (false, "未获得管理员权限或操作被取消：" + ex.Message);
        }
        catch (Exception ex)
        {
            return (false, ex.Message);
        }
    }
}

internal sealed class RamDiskForm : Form
{
    private readonly NumericUpDown _size = new();
    private readonly ComboBox _letters = new();
    private readonly Label _status = new();
    private readonly Button _release = new();

    public int SizeMb => (int)_size.Value;
    public string? CreatedDrive { get; private set; }

    public RamDiskForm(int sizeMb, string? existingDrive)
    {
        CreatedDrive = existingDrive;
        Text = "RAM 盘";
        StartPosition = FormStartPosition.CenterParent;
        FormBorderStyle = FormBorderStyle.FixedDialog;
        MaximizeBox = false;
        MinimizeBox = false;
        ClientSize = new Size(460, 306);
        Font = new Font("Microsoft YaHei UI", 9F);

        Controls.Add(new Label { Text = "大小（MB）", Location = new Point(20, 24), Size = new Size(100, 22) });
        _size.Location = new Point(126, 21);
        _size.Size = new Size(130, 26);
        _size.Minimum = 128;
        _size.Maximum = 262144;
        _size.Increment = 512;
        _size.Value = Math.Clamp(sizeMb, 128, 262144);
        Controls.Add(_size);

        Controls.Add(new Label { Text = "盘符", Location = new Point(280, 24), Size = new Size(50, 22) });
        _letters.Location = new Point(330, 21);
        _letters.Size = new Size(108, 26);
        _letters.DropDownStyle = ComboBoxStyle.DropDownList;
        _letters.Items.Add("自动");
        foreach (var letter in RamDiskManager.FreeLetters()) _letters.Items.Add(letter);
        _letters.SelectedIndex = 0;
        Controls.Add(_letters);

        var create = new Button { Text = "创建并挂载", Location = new Point(20, 68), Size = new Size(140, 34) };
        create.Click += (_, _) => CreateRamDisk();
        Controls.Add(create);

        _release.Text = "释放 RAM 盘";
        _release.Location = new Point(176, 68);
        _release.Size = new Size(140, 34);
        _release.Click += (_, _) => ReleaseRamDisk();
        Controls.Add(_release);

        var close = new Button { Text = "关闭", Location = new Point(332, 68), Size = new Size(106, 34) };
        close.Click += (_, _) => Close();
        Controls.Add(close);

        var install = new Button { Text = "打开 ImDisk 下载页…", Location = new Point(20, 112), Size = new Size(250, 30) };
        install.Click += (_, _) => DownloadImDisk();
        Controls.Add(install);

        _status.Location = new Point(20, 154);
        _status.Size = new Size(418, 44);
        Controls.Add(_status);

        Controls.Add(new Label
        {
            Text = "没装驱动时点上面的按钮打开官方下载页（ImDisk Toolkit，免费），装完再建盘，创建时会弹一次 UAC。程序自动创建的 RAM 盘在退出时删除；也可在此手动释放。",
            Location = new Point(20, 206),
            Size = new Size(418, 84),
            ForeColor = System.Drawing.Color.DimGray
        });

        UpdateState();
    }

    private void DownloadImDisk()
    {
        if (RamDiskManager.FindImDisk() is not null)
        {
            MessageBox.Show(this, "已经检测到 imdisk.exe，无需再安装。", "ImDisk", MessageBoxButtons.OK, MessageBoxIcon.Information);
            UpdateState();
            return;
        }

        RamDiskManager.ShowMissingImDiskError(this);
    }

    private void CreateRamDisk()
    {
        var imDisk = RamDiskManager.FindImDisk();
        if (imDisk is null)
        {
            RamDiskManager.ShowMissingImDiskError(this);
            return;
        }

        var letter = _letters.SelectedIndex <= 0 ? RamDiskManager.FreeLetters().FirstOrDefault() : (string)_letters.SelectedItem!;
        if (letter is null)
        {
            MessageBox.Show(this, "没有可用盘符。", "RAM 盘", MessageBoxButtons.OK, MessageBoxIcon.Warning);
            return;
        }

        var result = RamDiskManager.Create(imDisk, SizeMb, letter);
        if (!result.Ok)
        {
            _status.Text = "创建失败：" + result.Error;
            MessageBox.Show(this, result.Error, "RAM 盘", MessageBoxButtons.OK, MessageBoxIcon.Error);
            return;
        }

        CreatedDrive = result.Drive;
        UpdateState();
    }

    private void ReleaseRamDisk()
    {
        if (CreatedDrive is null) return;
        var imDisk = RamDiskManager.FindImDisk();
        if (imDisk is null) return;
        if (MessageBox.Show(this, $"释放 {CreatedDrive} ？盘上内容会丢失。", "RAM 盘", MessageBoxButtons.YesNo, MessageBoxIcon.Question) != DialogResult.Yes) return;

        var result = RamDiskManager.Release(imDisk, CreatedDrive);
        if (result.Ok) CreatedDrive = null;
        else MessageBox.Show(this, result.Error, "RAM 盘", MessageBoxButtons.OK, MessageBoxIcon.Error);
        UpdateState();
    }

    private void UpdateState()
    {
        _release.Enabled = CreatedDrive is not null;
        _status.Text = CreatedDrive is null
            ? "当前没有由本程序挂载的 RAM 盘。"
            : "已挂载：" + CreatedDrive + "（退出程序时会自动释放）";
    }
}
