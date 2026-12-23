// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;
using System.Threading;

namespace Coroq {
internal static class StartOptionsChecks {
    internal static void Run(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("startOptions: " + what); };
        string home = Path.Combine(root,"start-home"); Directory.CreateDirectory(home);
        string request = Path.Combine(home,Shell.ShowRequest);
        need(Shell.StartOptions.SequenceEqual(new[]{"--minimized","--tray"}) && Shell.StartOptions.All(o => o.StartsWith("--",StringComparison.Ordinal)),"two start options");
        need(!Shell.AskShow(home) && !File.Exists(request),"no window to answer: refused, the request taken back");
        int looks = 0;
        need(!Shell.AskShow(home,() => ++looks == 2) && looks == 2 && !File.Exists(request),"the other launcher closes in the meantime: no answer, the request taken back at once");
        bool shown = false;
        var answered = new ManualResetEvent(false);
        var window = new Thread(() => {
            bool taken = false;
            while (!taken && !answered.WaitOne(5)) {
                if (!File.Exists(request)) continue;
                try { File.Delete(request); taken = true; } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
            }
        });
        window.Start();
        for (int i = 0; i < 5 && !shown; i++) shown = Shell.AskShow(home);
        answered.Set(); window.Join();
        need(shown && !File.Exists(request),"a window that takes the request shows itself");
        Console.WriteLine("startOptions: --minimized and --tray, a second start asks the hidden window to show itself and takes its request back when none answers");
    }
}
}
