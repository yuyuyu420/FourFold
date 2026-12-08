using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows.Forms;

namespace FourLayerExtractor;

/// <summary>
/// 把密码送进 PeaZip / PEA 引擎自己弹出的密码框。
/// 填写走 WM_SETTEXT（不需要前台、支持中文），提交走“点确定按钮”——
/// PeaZip 的对话框不认回车，只认按钮点击。
/// </summary>
internal static class PeaZipPassword
{
    private const int GWL_STYLE = -16;
    private const int ES_PASSWORD = 0x0020;

    private const uint WM_SETTEXT = 0x000C;
    private const uint WM_GETTEXTLENGTH = 0x000E;
    private const uint WM_KEYDOWN = 0x0100;
    private const uint WM_KEYUP = 0x0101;
    private const uint WM_PASTE = 0x0302;
    private const uint BM_CLICK = 0x00F5;
    private const uint EM_SETSEL = 0x00B1;
    private const uint EM_GETPASSWORDCHAR = 0x00D2;
    private const int VK_RETURN = 0x0D;

    private static readonly string[] TitleHints =
    {
        "password", "passphrase", "passwd", "encrypted", "unreadable", "protected",
        "密码", "口令", "加密", "解压密码"
    };

    private static readonly string[] OkTexts = { "ok", "&ok", "确定", "解压", "extract", "retry", "重试" };

    internal readonly struct Target
    {
        public Target(IntPtr dialog, IntPtr edit, string title)
        {
            Dialog = dialog;
            Edit = edit;
            Title = title;
        }

        public IntPtr Dialog { get; }
        public IntPtr Edit { get; }
        public string Title { get; }
    }

    private readonly struct ButtonInfo
    {
        public ButtonInfo(IntPtr handle, int left, int top, int right, string text)
        {
            Handle = handle;
            Left = left;
            Top = top;
            Right = right;
            Text = text;
        }

        public IntPtr Handle { get; }
        public int Left { get; }
        public int Top { get; }
        public int Right { get; }
        public string Text { get; }
    }

    // 并行解压时会有多个 PeaZip 实例同时弹密码框；被别的任务认领的窗口先跳过，
    // 免得两个任务抢同一个框、另一个框没人填。所有文件用的是同一组密码，认领错也不算错。
    private static readonly HashSet<IntPtr> Claimed = new();
    private static readonly object ClaimLock = new();

    public static bool TryClaim(Target target)
    {
        lock (ClaimLock) return Claimed.Add(target.Dialog);
    }

    public static void ReleaseSoon(Target target, int delayMs = 10000)
    {
        _ = Task.Delay(delayMs).ContinueWith(_ =>
        {
            lock (ClaimLock) Claimed.Remove(target.Dialog);
        }, TaskScheduler.Default);
    }

    /// <summary>找当前需要填密码的窗口。找不到就返回 false。</summary>
    public static bool TryFind(Process started, out Target target)
    {
        var pids = new HashSet<int>();
        var names = new List<string> { "peazip", "pea" };
        try { if (!started.HasExited) pids.Add(started.Id); } catch { }
        try { names.Add(started.ProcessName); } catch { }

        var found = new List<Target>();
        EnumWindows((window, _) =>
        {
            if (!IsWindowVisible(window)) return true;
            GetWindowThreadProcessId(window, out var owner);
            if (!IsFamily((int)owner, pids, names)) return true;

            var edit = FindPasswordField(window);
            if (edit == IntPtr.Zero) return true;
            lock (ClaimLock)
            {
                if (Claimed.Contains(window)) return true;
            }

            found.Add(new Target(window, edit, WindowText(window)));
            return true;
        }, IntPtr.Zero);

        if (found.Count == 0)
        {
            target = default;
            return false;
        }

        target = found.OrderByDescending(Score).First();
        return true;
    }

    private static int Score(Target target)
    {
        var score = 10;
        var title = target.Title ?? string.Empty;
        foreach (var hint in TitleHints)
        {
            if (title.Contains(hint, StringComparison.OrdinalIgnoreCase))
            {
                score += 20;
                break;
            }
        }
        if (IsWindowEnabled(target.Edit)) score += 5;
        return score;
    }

    private static bool IsFamily(int pid, HashSet<int> pids, List<string> names)
    {
        if (pids.Contains(pid)) return true;
        try
        {
            using var other = Process.GetProcessById(pid);
            var name = other.ProcessName;
            foreach (var candidate in names)
            {
                if (string.IsNullOrEmpty(candidate)) continue;
                if (name.StartsWith(candidate, StringComparison.OrdinalIgnoreCase))
                {
                    pids.Add(pid);
                    return true;
                }
            }
        }
        catch
        {
        }
        return false;
    }

    private static IntPtr FindPasswordField(IntPtr parent)
    {
        var passwordEdit = IntPtr.Zero;
        var firstEdit = IntPtr.Zero;

        EnumChildWindows(parent, (child, _) =>
        {
            if (!IsWindowVisible(child) || !IsWindowEnabled(child)) return true;

            var className = WindowClass(child);
            if (className.IndexOf("edit", StringComparison.OrdinalIgnoreCase) < 0) return true;

            var style = GetWindowLong(child, GWL_STYLE);
            var passwordChar = SendMessage(child, EM_GETPASSWORDCHAR, IntPtr.Zero, IntPtr.Zero).ToInt64();
            if ((style & ES_PASSWORD) != 0 || passwordChar != 0)
            {
                passwordEdit = child;
                return false;
            }

            if (firstEdit == IntPtr.Zero) firstEdit = child;
            return true;
        }, IntPtr.Zero);

        if (passwordEdit != IntPtr.Zero) return passwordEdit;

        // 没有 ES_PASSWORD 标记时，只有标题明显像密码框才退回第一个输入框，
        // 否则会把密码灌进主窗口的地址栏。
        foreach (var hint in TitleHints)
        {
            if (WindowText(parent).Contains(hint, StringComparison.OrdinalIgnoreCase)) return firstEdit;
        }
        return IntPtr.Zero;
    }

    /// <summary>填密码并点确定。返回是否成功写入密码框。</summary>
    public static bool Submit(Target target, string password, Action<string>? log)
    {
        if (!IsWindow(target.Dialog) || !IsWindow(target.Edit)) return false;

        SendMessage(target.Edit, EM_SETSEL, IntPtr.Zero, new IntPtr(-1));
        SendMessage(target.Edit, WM_SETTEXT, IntPtr.Zero, password);
        var length = TextLength(target.Edit);

        if (length <= 0)
        {
            // LCL 的 TEdit 偶尔不吃 WM_SETTEXT，退回剪贴板 + WM_PASTE。
            PasteInto(target.Edit, password);
            length = TextLength(target.Edit);
            if (length <= 0) log?.Invoke("密码框没有接受文本，仍尝试提交一次。");
        }

        if (!ClickOkButton(target.Dialog)) PostEnter(target.Edit);
        return length > 0;
    }

    private static long TextLength(IntPtr edit) =>
        SendMessage(edit, WM_GETTEXTLENGTH, IntPtr.Zero, IntPtr.Zero).ToInt64();

    /// <summary>
    /// PeaZip 的对话框是 Lazarus/LCL 自绘窗口，标题为空、不响应回车，
    /// 只能点按钮。确定按钮的规律：和“取消”同一行、同尺寸、靠右对齐，
    /// 确定在左边那个；品牌按钮和“…”按钮带文字，先排除。
    /// </summary>
    private static bool ClickOkButton(IntPtr dialog)
    {
        var buttons = new List<ButtonInfo>();
        EnumChildWindows(dialog, (child, _) =>
        {
            if (!IsWindowVisible(child) || !IsWindowEnabled(child)) return true;
            if (WindowClass(child).IndexOf("button", StringComparison.OrdinalIgnoreCase) < 0) return true;

            if (!GetWindowRect(child, out var rect)) return true;
            buttons.Add(new ButtonInfo(child, rect.Left, rect.Top, rect.Right, WindowText(child).Trim()));
            return true;
        }, IntPtr.Zero);

        if (buttons.Count == 0) return false;

        var candidates = buttons.Where(b => b.Text.Length == 0).ToList();
        if (candidates.Count == 0)
            candidates = buttons.Where(b => OkTexts.Contains(b.Text.ToLowerInvariant())).ToList();
        if (candidates.Count == 0) candidates = buttons;

        // 同一行（±4px）里最靠右的那一组，取最左边那个 = 确定。
        var row = candidates
            .GroupBy(b => b.Top / 4)
            .OrderByDescending(g => g.Max(b => b.Right))
            .ThenByDescending(g => g.Count())
            .First();
        var pick = row.OrderBy(b => b.Left).First();

        SendMessage(pick.Handle, BM_CLICK, IntPtr.Zero, IntPtr.Zero);
        return true;
    }

    private static void PostEnter(IntPtr edit)
    {
        PostMessage(edit, WM_KEYDOWN, new IntPtr(VK_RETURN), new IntPtr(0x001C0001));
        PostMessage(edit, WM_KEYUP, new IntPtr(VK_RETURN), new IntPtr(unchecked((int)0xC01C0001)));
    }

    private static void PasteInto(IntPtr edit, string password)
    {
        string? backup = null;
        try { if (Clipboard.ContainsText()) backup = Clipboard.GetText(); } catch { }
        try
        {
            Clipboard.SetText(password);
            SendMessage(edit, WM_PASTE, IntPtr.Zero, IntPtr.Zero);
        }
        catch
        {
        }
        finally
        {
            try
            {
                if (backup != null) Clipboard.SetText(backup);
                else Clipboard.Clear();
            }
            catch
            {
            }
        }
    }

    private static string WindowText(IntPtr window)
    {
        var buffer = new StringBuilder(512);
        SendMessage(window, 0x000D, new IntPtr(buffer.Capacity), buffer);
        return buffer.ToString();
    }

    private static string WindowClass(IntPtr window)
    {
        var buffer = new StringBuilder(128);
        GetClassName(window, buffer, buffer.Capacity);
        return buffer.ToString();
    }

    private delegate bool EnumWindowsProc(IntPtr window, IntPtr parameter);

    [StructLayout(LayoutKind.Sequential)]
    private struct Rect
    {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    [DllImport("user32.dll")]
    private static extern bool EnumWindows(EnumWindowsProc callback, IntPtr parameter);

    [DllImport("user32.dll")]
    private static extern bool EnumChildWindows(IntPtr parent, EnumWindowsProc callback, IntPtr parameter);

    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);

    [DllImport("user32.dll")]
    private static extern bool IsWindowVisible(IntPtr window);

    [DllImport("user32.dll")]
    private static extern bool IsWindowEnabled(IntPtr window);

    [DllImport("user32.dll")]
    private static extern bool IsWindow(IntPtr window);

    [DllImport("user32.dll")]
    private static extern int GetWindowLong(IntPtr window, int index);

    [DllImport("user32.dll")]
    private static extern bool GetWindowRect(IntPtr window, out Rect rect);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetClassName(IntPtr window, StringBuilder name, int capacity);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr SendMessage(IntPtr window, uint message, IntPtr wParam, string lParam);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr SendMessage(IntPtr window, uint message, IntPtr wParam, StringBuilder lParam);

    [DllImport("user32.dll")]
    private static extern IntPtr SendMessage(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);

    [DllImport("user32.dll")]
    private static extern bool PostMessage(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);
}
