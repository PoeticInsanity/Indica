// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Security.AccessControl;
using System.Security.Principal;

namespace Coroq {
internal static class TempFolderChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("tempFolder: " + what); }
    static void Set(string folder) { foreach (string name in TempFolder.Names) Environment.SetEnvironmentVariable(name,folder); }
    static string Child() {
        var start = new ProcessStartInfo(Path.Combine(Environment.SystemDirectory,"cmd.exe"),"/d /c echo %TEMP%") { UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true };
        using (var child = Process.Start(start)) { string said = child.StandardOutput.ReadToEnd().Trim(); child.WaitForExit(); return said; }
    }

    internal static void Run(string root) {
        string usual = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"Temp");
        var before = TempFolder.Names.Select(Environment.GetEnvironmentVariable).ToArray();
        string off = Environment.GetEnvironmentVariable(TempFolder.Switch);
        string missing = Path.Combine(root,"missing","temp"), closed = Path.Combine(root,"closed");
        var letter = "ZYXWVUTSRQ".Where(c => !Directory.GetLogicalDrives().Any(d => Char.ToUpperInvariant(d[0]) == c)).Select(c => c + @":\Temp").FirstOrDefault();
        Directory.CreateDirectory(closed);
        var access = Directory.GetAccessControl(closed);
        var deny = new FileSystemAccessRule(WindowsIdentity.GetCurrent().User,FileSystemRights.CreateFiles,AccessControlType.Deny);
        access.AddAccessRule(deny); Directory.SetAccessControl(closed,access);
        try {
            Environment.SetEnvironmentVariable(TempFolder.Switch,null);
            Set(root);
            Need(TempFolder.Settle() == null && Environment.GetEnvironmentVariable("TEMP") == root && Directory.GetFiles(root,"coroq-*.tmp").Length == 0,"a folder that works is kept, and stays clean");
            Set(missing);
            Need(TempFolder.Settle() == null && Directory.Exists(missing),"a folder that was deleted is made again");
            foreach (string bad in new[]{ letter, closed }.Where(b => b != null)) {
                Set(bad);
                Environment.SetEnvironmentVariable(TempFolder.Switch,"0");
                Need(TempFolder.Settle() == null && Child() == bad,"switch off: " + bad);
                Environment.SetEnvironmentVariable(TempFolder.Switch,null);
                string said = TempFolder.Settle();
                Need(said != null && said.TrimEnd('\\') == bad && Child() == usual && Files.Names.Equals(Path.GetTempPath().TrimEnd('\\'),usual),bad + ": " + Path.GetTempPath() + ", its programs " + Child());
                Need(TempFolder.Settle() == null,"settled once");
            }
        } finally {
            Environment.SetEnvironmentVariable(TempFolder.Switch,off);
            for (int i = 0; i < before.Length; i++) Environment.SetEnvironmentVariable(TempFolder.Names[i],before[i]);
            access.RemoveAccessRule(deny); Directory.SetAccessControl(closed,access);
        }
        Console.WriteLine("tempFolder: a temporary folder gone with its drive (" + (letter ?? "no free letter") + "), refused, or deleted; Coroq and the programs it starts take the usual one");
    }
}
}
