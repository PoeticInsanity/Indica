// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void NvKeptChecks(string root) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("nvCheck: " + what); };
        string folder = Path.Combine(root,"nv-kept"), home = Path.Combine(folder,"home");
        Directory.CreateDirectory(home);
        var files = new[]{"nvdrsdb0.bin","nvdrsdb1.bin","nvdrssel.bin","nvapi64.dll","coroq-nvprofile.exe"}.Select(n => Path.Combine(folder,n)).ToArray();
        foreach (string file in files) File.WriteAllText(file,"one");
        var games = new List<GameEntry> { new GameEntry { path = @"C:\A\Game.exe" } };
        var drs = new FakeDrs();
        int code = 0; var asked = new List<string>();
        NvToolProbe = line => {
            asked.Add(line.Split(' ')[0]);
            if (line.StartsWith("apply",StringComparison.Ordinal)) {
                var made = NvProfile.Apply(drs,new[]{"Game.exe"},NvProfile.Recommended,false);
                File.AppendAllText(files[0],"x");
                return new NvRun { Code = made.Code, Output = made.Text() };
            }
            return new NvRun { Code = code, Output = code == 0 ? NvProfile.Show(drs,new[]{"Game.exe"}).Text() : "error: NVAPI status -3" };
        };
        NvKept.FilesProbe = tool => files;
        string switchWas = Environment.GetEnvironmentVariable(NvKept.Switch);
        Environment.SetEnvironmentVariable(NvKept.Switch,null);
        var shell = new Shell(home,new Preferences { onboarded = true, language = "en", library = games, nvGlobalCache = false, cache = Path.Combine(folder,"cache"), data = Path.Combine(folder,"data") },false) { hardware = Hardware.Sample() };
        shell.NvRebarSettle();
        NvProfile.Apply(drs,new[]{"Game.exe"},NvProfile.Recommended,false);
        shell.prefs.nvProfileApplied = NvFingerprint(shell.prefs.library);
        Action<string,string,string> start = (calls,action,what) => {
            asked.Clear(); shell.nvAction = null;
            shell.NvBeforeLaunch();
            need(String.Join(" ",asked) == calls && shell.nvAction == action,what + ": the tool asked for \"" + String.Join(" ",asked) + "\", then \"" + shell.nvAction + "\"");
        };
        try {
            start("show","none","the first start");
            var first = shell.nvRead;
            start("","none","nothing changed");
            need(shell.nvRead != first && shell.nvRead.Verdict(NvProfile.Recommended) == "ok" && shell.nvRead.Engine == "in","what was read then is taken again");
            foreach (string file in files) {
                File.AppendAllText(file,"x");
                start("show","none",Path.GetFileName(file) + " longer");
                File.SetLastWriteTimeUtc(file,new DateTime(2026,12,23,0,0,0,DateTimeKind.Utc));
                start("show","none",Path.GetFileName(file) + " of another time");
                start("","none",Path.GetFileName(file) + " as it was read");
            }
            drs.Profiles.Clear(); File.AppendAllText(files[1],"x");
            Func<bool> told = () => { Pump(TimeSpan.FromMilliseconds(30)); return LogicalTexts(shell.toastHost).Any(t => t == shell.T("nvMissing")); };
            need(!told(),"nothing lost: nothing said");
            start("show apply","applied","another tool took the profile away");
            need(told(),"a lost profile put back: said");
            start("show","none","after an application");
            start("","none","after an application, once read");
            File.WriteAllText(NvKept.PathIn(home),File.ReadAllText(NvKept.PathIn(home)).Substring(0,40));
            start("show","none","the reading cut short");
            code = 1; File.AppendAllText(files[2],"x");
            start("show","none","a tool that fails");
            start("show","none","a failure is not kept");
            code = 0;
            start("show","none","the tool answers again");
            Environment.SetEnvironmentVariable(NvKept.Switch,"0");
            start("show","none","switched off");
            Environment.SetEnvironmentVariable(NvKept.Switch,null);
            start("","none","switched on again");
            File.Delete(files[0]);
            start("show","none","a file of the driver missing");
            start("show","none","a file of the driver still missing");
        } finally {
            NvToolProbe = null; NvKept.FilesProbe = null; Environment.SetEnvironmentVariable(NvKept.Switch,switchWas); shell.Close();
        }
        Console.WriteLine("nvCheck: the driver's profile is read again only once its files have changed");
    }
}
}
