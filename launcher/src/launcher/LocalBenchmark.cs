// SPDX-License-Identifier: GPL-3.0-or-later
// Selective port of Candy's local benchmark tooling (Candy source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852, Candy project, GPL-3.0-or-later),
// adapted to Indica's versioning/packaging. Developer-only, separate entry point.
using System;
using System.Drawing;
using System.Linq;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace Coroq {
// A separate, fixed-purpose local entry point. The normal launcher and MCP
// cannot select this mode via an option, environment variable or profile.
internal static class LocalBenchmark {
    internal static bool Active { get; private set; }
    internal static string[] Arguments() {
        return new[]{"--cli","bench","Grand Theft Auto VI","--zones","2,6","--origin","agent",
            "--owner",Guid.NewGuid().ToString("N"),"--json"};
    }

#if LOCAL_BENCH
    [STAThread] static int Main(string[] args) {
        if (args.Length != 1) return Cli.Usage;
        if (args[0] == "--check") {
            var state = AgentPolicy.NotificationState();
            bool blocked = Blocked(state,ClearDesktop);
            Console.WriteLine("Notification state {0}, display blocked {1}",state,blocked);
            return blocked ? Cli.Busy : Cli.Ok;
        }
        if (args[0] != "--run" || Product.TestHeadless || Product.ProfileDir != null) return Cli.Usage;
        var folder = new System.IO.DirectoryInfo(AppDomain.CurrentDomain.BaseDirectory);
        string desktop = System.IO.Path.Combine(Product.Base,"coroq-desktop.exe");
        string selfVersion = System.Diagnostics.FileVersionInfo.GetVersionInfo(System.Reflection.Assembly.GetExecutingAssembly().Location).FileVersion;
        if (folder.Name != "bench-local" || !System.IO.File.Exists(desktop)
            || System.Diagnostics.FileVersionInfo.GetVersionInfo(desktop).FileVersion != selfVersion
            || !System.IO.File.Exists(System.IO.Path.Combine(Product.Base,"native","coroq-engine.exe"))) return Cli.Refused;
        string simd = System.IO.Path.Combine(folder.FullName,"coroq_simd.dll");
        string installed = System.IO.Path.Combine(Product.Base,"coroq_simd.dll");
        if (!System.IO.File.Exists(simd) || !System.IO.File.Exists(installed)
            || !System.IO.File.ReadAllBytes(simd).SequenceEqual(System.IO.File.ReadAllBytes(installed))) return Cli.Refused;
        Active = true;
        return App.Main(Arguments());
    }
#endif

    internal static bool Blocked(int? state,Func<bool> clear) {
        // QUNS_BUSY is only a hint. Never override exclusive D3D, presentations,
        // lock/absence, an unknown state, or an incomplete window inventory.
        return (state != 2 && state != 5) || !clear();
    }

    delegate bool Visit(IntPtr hwnd,IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumWindows(Visit visit,IntPtr data);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern IntPtr GetShellWindow();
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h,out Rectangle client);
    [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr h,ref Point point);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h,System.Text.StringBuilder text,int length);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h,out int pid);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h,int id,out int value,int size);

    static bool Desktop(IntPtr h) {
        if (h == GetShellWindow()) return true;
        var name = new System.Text.StringBuilder(64);
        if (GetClassName(h,name,name.Capacity) == 0 || name.ToString() != "Progman") return false;
        int pid;
        if (GetWindowThreadProcessId(h,out pid) == 0) return false;
        try {
            using (var p = System.Diagnostics.Process.GetProcessById(pid))
                return String.Equals(p.MainModule.FileName,System.IO.Path.Combine(
                    Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),"rust-explorer","rust-explorer.exe"),
                    StringComparison.OrdinalIgnoreCase);
        } catch (Exception ex) {
            if (!(ex is System.ComponentModel.Win32Exception || ex is InvalidOperationException || ex is ArgumentException)) throw;
            return false;
        }
    }

    internal static bool Covers(Rectangle client,Rectangle[] screens) {
        return screens.Any(screen => client.Contains(screen));
    }

    internal static bool ClearDesktop() {
        var screens = Screen.AllScreens.Select(s => s.Bounds).ToArray();
        IntPtr front = GetForegroundWindow();
        if (front == IntPtr.Zero || screens.Length == 0) return false;
        Visit check = delegate(IntPtr h,IntPtr unused) {
            if (!IsWindowVisible(h) || IsIconic(h)) return h != front;
            int cloaked;
            if (DwmGetWindowAttribute(h,14,out cloaked,sizeof(int)) == 0 && cloaked != 0) return h != front;
            Point origin = Point.Empty;
            Rectangle client;
            // A client RECT always starts at (0,0), so right/bottom are its size.
            if (!GetClientRect(h,out client) || !ClientToScreen(h,ref origin)) return false;
            client.Location = origin;
            return !Covers(client,screens) || Desktop(h);
        };
        return check(front,IntPtr.Zero) && EnumWindows(check,IntPtr.Zero) && front == GetForegroundWindow();
    }
}
}
