// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;
using System.Threading.Tasks;

namespace Coroq {
internal static class StartOptionsChecks {
    internal static void Run(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("startOptions: " + what); };
        string home = Path.Combine(root,"start-home"); Directory.CreateDirectory(home);
        string request = Path.Combine(home,Shell.ShowRequest);
        need(Shell.StartOptions.SequenceEqual(new[]{"--minimized","--tray"}) && Shell.StartOptions.All(o => o.StartsWith("--",StringComparison.Ordinal)),"two start options");
        need(!Shell.AskShow(home) && !File.Exists(request),"no window to answer: refused, the request taken back");
        var answer = Task.Run(() => {
            for (int i = 0; i < 40 && !File.Exists(request); i++) System.Threading.Thread.Sleep(25);
            if (File.Exists(request)) File.Delete(request);
        });
        need(Shell.AskShow(home) && !File.Exists(request),"a window that takes the request shows itself");
        answer.Wait();
        Console.WriteLine("startOptions: --minimized and --tray, a second start asks the hidden window to show itself and takes its request back when none answers");
    }
}
}
