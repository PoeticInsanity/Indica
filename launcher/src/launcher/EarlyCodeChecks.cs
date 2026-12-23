// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Runtime;

namespace Coroq {
internal sealed partial class Shell {
    internal static void EarlyCodeChecks(string home) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("earlyCode: " + what); };
        string folder = Path.Combine(home,EarlyCode.Folder), last = Path.Combine(folder,EarlyCode.Last), most = Path.Combine(folder,EarlyCode.Most), other = Path.Combine(folder,"of-another-build");
        string taken = Path.Combine(home,"taken"), was = Environment.GetEnvironmentVariable(EarlyCode.Switch);
        Func<string,long> size = file => new FileInfo(file).Length;
        long whole;
        try {
            Environment.SetEnvironmentVariable(EarlyCode.Switch,"0");
            need(!EarlyCode.Start(home) && !Directory.Exists(folder),EarlyCode.Switch + "=0 keeps nothing");
            Environment.SetEnvironmentVariable(EarlyCode.Switch,null);
            File.WriteAllText(taken,"");
            need(!EarlyCode.Start(taken),"a folder that cannot be made stops nothing");
            need(EarlyCode.Start(home) && !File.Exists(most),"the code of this start is kept");
            var shell = KitWindow(home,"en");
            try { foreach (string tab in GameTabs) { shell.OpenTab(shell.prefs.library[0],tab); Settle(); } } finally { shell.Close(); }
            ProfileOptimization.StartProfile(null);
            need(File.Exists(last) && size(last) > 1000,"the pages opened are not in " + last);
            whole = size(last);
            File.WriteAllText(other,"");
            need(EarlyCode.Start(home) && size(most) == whole && !File.Exists(other),"the fullest start is set apart, and the one of another build leaves");
            ProfileOptimization.StartProfile(null);
            File.WriteAllBytes(last,new byte[100]);
            need(EarlyCode.Start(home) && size(most) == whole && size(last) == whole,"a short start does not take the place of a fuller one (" + size(last) + ", " + whole + ")");
            ProfileOptimization.StartProfile(null);
        } finally { Environment.SetEnvironmentVariable(EarlyCode.Switch,was); }
        Console.WriteLine("earlyCode: the code of the pages opened is kept for the next start (" + whole + " bytes), a short start keeps the fuller one, another build starts afresh, " + EarlyCode.Switch + "=0 keeps nothing");
    }
}
}
