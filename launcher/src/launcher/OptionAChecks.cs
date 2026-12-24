// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Windows;

namespace Coroq {
internal static class OptionAChecks {
    const string Suite = "optionA", CliEnv = "INDICA_OPTIONA_CLI";
    static readonly string[] Legacy = { "Coroq", "Kelvaroq", "VODKA" };
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException(Suite + ": " + what); }
    static void Put(string path,string text) { Directory.CreateDirectory(Path.GetDirectoryName(path)); File.WriteAllText(path,text); }
    static string Digest(string file) {
        using (var sha = SHA256.Create())
        using (var stream = File.OpenRead(file))
            return String.Concat(sha.ComputeHash(stream).Select(b => b.ToString("x2")));
    }
    internal static string Print(string root) {
        if (!Directory.Exists(root)) return "<none>";
        var lines = new List<string>();
        foreach (string folder in Directory.GetDirectories(root,"*",SearchOption.AllDirectories).OrderBy(p => p,StringComparer.OrdinalIgnoreCase))
            lines.Add("D " + folder.Substring(root.Length));
        foreach (string file in Directory.GetFiles(root,"*",SearchOption.AllDirectories).OrderBy(p => p,StringComparer.OrdinalIgnoreCase)) {
            var info = new FileInfo(file);
            lines.Add("F " + file.Substring(root.Length) + "|" + info.Length + "|" + info.LastWriteTimeUtc.Ticks + "|" + Digest(file));
        }
        return String.Join("\n",lines);
    }
    internal static void SeedDecoys(string profile) {
        foreach (string place in new[]{ Path.Combine(profile,"Roaming"), Path.Combine(profile,"Local") }) {
            Directory.CreateDirectory(place);
            foreach (string name in Legacy) {
                string folder = Path.Combine(place,name);
                Put(Path.Combine(folder,"settings"),"{\"schema_version\":2,\"library\":[{\"title\":\"" + name + "\"}],\"cache\":\"" +
                    Path.Combine(place,name,"cache").Replace("\\","\\\\") + "\",\"data\":\"" + Path.Combine(place,name,"data").Replace("\\","\\\\") + "\"}");
                Put(Path.Combine(folder,"graphics.json"),"{\"format\":\"coroq-graphics\",\"version\":1,\"product\":\"coroq\"}");
                Put(Path.Combine(folder,"games","a.json"),"{\"format\":\"kelvaroq-graphics\",\"product\":\"kelvaroq\"}");
                Put(Path.Combine(folder,"data","7952987A","saves","SARC0000~0","v1","slot"),"save-" + name);
                Put(Path.Combine(folder,"data","7952987A","storage","settings","s"),"settings");
                Put(Path.Combine(folder,"cache","series-x","pipelines","created-pipelines.bin"),"VICPSOS1" + name);
                Put(Path.Combine(folder,"cache","cache-key.txt"),new string('a',64) + "\n");
                Put(Path.Combine(folder,"updates","update.json"),"{}");
                Put(Path.Combine(folder,"session.lock"),"");
            }
        }
        Put(Path.Combine(profile,"Local","Programs","Coroq","Coroq.exe"),"decoy");
        Put(Path.Combine(profile,"Local","Programs","Kelvaroq","Kelvaroq.exe"),"decoy");
        Put(Path.Combine(profile,"Local","Programs","VODKA","vodka.exe"),"decoy");
    }
    static string LegacyPrint(string profile) {
        var lines = new List<string>();
        foreach (string place in new[]{ Path.Combine(profile,"Roaming"), Path.Combine(profile,"Local"), Path.Combine(profile,"Local","Programs") })
            foreach (string name in Legacy) {
                string folder = Path.Combine(place,name);
                lines.Add(folder.Substring(profile.Length) + "\n" + Print(folder));
            }
        return String.Join("\n",lines);
    }
    static string TopPrint(string profile) {
        var lines = new List<string>();
        foreach (string place in new[]{ Path.Combine(profile,"Roaming"), Path.Combine(profile,"Local") }) {
            if (!Directory.Exists(place)) continue;
            foreach (string entry in Directory.GetFileSystemEntries(place).OrderBy(x => x,StringComparer.OrdinalIgnoreCase)) {
                string name = Path.GetFileName(entry);
                if (String.Equals(name,"Indica",StringComparison.OrdinalIgnoreCase) && Directory.Exists(entry)) continue;
                if (String.Equals(name,"Programs",StringComparison.OrdinalIgnoreCase) && Directory.Exists(entry)) {
                    lines.Add(place.Substring(profile.Length) + "\\Programs: " + String.Join(",",Directory.GetDirectories(entry).Select(Path.GetFileName).OrderBy(x => x)));
                    continue;
                }
                lines.Add(place.Substring(profile.Length) + "\\" + name);
            }
        }
        return String.Join("\n",lines);
    }
    static void UiContext() {
        if (!(System.Threading.SynchronizationContext.Current is System.Windows.Threading.DispatcherSynchronizationContext))
            System.Threading.SynchronizationContext.SetSynchronizationContext(
                new System.Windows.Threading.DispatcherSynchronizationContext(System.Windows.Threading.Dispatcher.CurrentDispatcher));
    }
    static void Pump(int ms) {
        var until = DateTime.UtcNow.AddMilliseconds(ms);
        while (DateTime.UtcNow < until) {
            var frame = new System.Windows.Threading.DispatcherFrame();
            System.Windows.Threading.Dispatcher.CurrentDispatcher.BeginInvoke(System.Windows.Threading.DispatcherPriority.Background,
                new System.Windows.Threading.DispatcherOperationCallback(f => { ((System.Windows.Threading.DispatcherFrame)f).Continue = false; return null; }),frame);
            System.Windows.Threading.Dispatcher.PushFrame(frame);
            System.Threading.Thread.Sleep(20);
        }
    }
    internal static void CliChild() {
        string words = Environment.GetEnvironmentVariable(CliEnv);
        Need(!String.IsNullOrWhiteSpace(words),CliEnv + " names the command line");
        int code = App.Main(new[]{"--cli"}.Concat(words.Split(new[]{' '},StringSplitOptions.RemoveEmptyEntries)).ToArray());
        Console.Out.Flush();
        if (code != Cli.Ok) Environment.Exit(code);
    }
    static void RunCli(string profile,string options) {
        var start = new ProcessStartInfo(Assembly.GetExecutingAssembly().Location,"--self-test optionACliChild") {
            UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, RedirectStandardError = true,
            StandardOutputEncoding = Encoding.UTF8, StandardErrorEncoding = Encoding.UTF8
        };
        start.EnvironmentVariables["COROQ_PROFILE_DIR"] = profile;
        start.EnvironmentVariables["COROQ_TEST_HEADLESS"] = "1";
        start.EnvironmentVariables[CliEnv] = options;
        using (var child = Process.Start(start)) {
            var output = child.StandardOutput.ReadToEndAsync();
            var error = child.StandardError.ReadToEndAsync();
            if (!child.WaitForExit(60000)) { child.Kill(); throw new TimeoutException("optionA CLI child"); }
            Need(child.ExitCode == Cli.Ok && error.Result == "","the CLI run exits 0 with no error (" + child.ExitCode + ": " + error.Result + ")");
            Need(output.Result.Length > 0,"the CLI run says something");
        }
    }
    static void Launch(string home,bool relaunch) {
        var prefs = Preferences.Load(home);
        prefs.onboarded = true; prefs.language = "en"; prefs.updateChecks = false; prefs.updateDownload = false;
        prefs.lastVersion = Product.Version; prefs.whatsNewSeen = Product.Version;
        prefs.Write(home);
        try { File.Delete(GraphicsSettings.PathIn(home)); } catch (IOException) {} catch (UnauthorizedAccessException) {}
        if (relaunch) { Shell.ReopenedCount = 1; Shell.ReopenPage = "saves"; Shell.ReopenQuiet = true; }
        var shell = new Shell(home,prefs,false);
        try {
            shell.RaiseEvent(new RoutedEventArgs(FrameworkElement.LoadedEvent));
            Pump(400);
        } finally {
            try { shell.Close(); } catch (Exception) {}
            Shell.ReopenedCount = 0; Shell.ReopenPage = null; Shell.ReopenQuiet = false;
        }
        Pump(100);
    }
    internal static void Run(string root) {
        UiContext();
        bool still = Motion.Still; Motion.Still = true;
        string previous = Environment.GetEnvironmentVariable("COROQ_PROFILE_DIR");
        string area = Directory.CreateDirectory(Path.Combine(root,"optiona")).FullName;
        string profile = Directory.CreateDirectory(Path.Combine(area,"profile")).FullName;
        string decoy = Path.Combine(area,"decoys");
        try {
            SeedDecoys(profile);
            foreach (string name in Legacy) Put(Path.Combine(decoy,name,"settings"),"{\"schema_version\":2}");
            Put(Path.Combine(decoy,"Coroq-data","7952987A","saves","x","v1","slot"),"save");
            Put(Path.Combine(decoy,"old-indica","settings"),"{\"schema_version\":2}");
            Put(Path.Combine(decoy,"Indica-old","settings"),"{}");
            Environment.SetEnvironmentVariable("COROQ_PROFILE_DIR",profile);
            string roaming = Path.Combine(profile,"Roaming"), local = Path.Combine(profile,"Local"), home = Path.Combine(roaming,"Indica");
            Directory.CreateDirectory(home);
            string legacy0 = LegacyPrint(profile), top0 = TopPrint(profile), outside0 = Print(decoy);
            Func<bool> unchanged = () => LegacyPrint(profile) == legacy0 && TopPrint(profile) == top0 && Print(decoy) == outside0;

            // 1. Fresh Indica folders, no legacy read/move/import.
            var prefs = Preferences.Load(home);
            Need(Files.Names.Equals(prefs.cache,Path.Combine(local,"Indica","cache"))
                && Files.Names.Equals(prefs.data,Path.Combine(local,"Indica","data")),"fresh Indica cache and data folders");
            KelvaroqImport.Run(roaming,local);
            FormerFolders.Run(prefs,home,local,() => false,(a,b) => true,p => 1L << 40,DateTime.UtcNow);
            Need(unchanged(),"no import or former-folder move reads, moves or writes any decoy");

            // 2. Launch and relaunch (startup guards and Loaded handlers, including the reopen path).
            Launch(home,false);
            Need(unchanged(),"first launch leaves Coroq, Kelvaroq and VODKA folders byte for byte unchanged");
            Launch(home,true);
            Need(unchanged(),"relaunch after an update leaves the legacy folders unchanged");
            Need(!Directory.EnumerateFileSystemEntries(local,"saves-before-move-*",SearchOption.TopDirectoryOnly).Any(),"no saves-before-move backup is made");

            // 3. Update store and helpers resolve under %LOCALAPPDATA%\Indica, not the legacy folders.
            string updates = Path.Combine(local,"Indica","updates");
            Need(Files.Names.Equals(Updater.Root,updates),"updates live in the fresh Indica folder (" + Updater.Root + ")");
            Need(UpdateStore.Current.Root.StartsWith(updates + "\\",StringComparison.OrdinalIgnoreCase) || Files.Names.Equals(UpdateStore.Current.Root,updates),
                "the update store lives in the fresh Indica folder (" + UpdateStore.Current.Root + ")");
            UpdateStore.Current.Load();
            Need(unchanged(),"the update store does not touch the legacy folders");

            // 4. CLI path in a child process (same isolated profile).
            RunCli(profile,"settings catalogue --json");
            Need(unchanged(),"the CLI leaves Coroq, Kelvaroq and VODKA folders untouched");

            // 5. Decoys outside the profile root stay untouched.
            Need(Print(decoy) == outside0,"the outside decoy folder is unchanged");
        } finally {
            Environment.SetEnvironmentVariable("COROQ_PROFILE_DIR",previous);
            Motion.Still = still;
            Shell.ReopenedCount = 0; Shell.ReopenPage = null; Shell.ReopenQuiet = false;
        }
        Console.WriteLine(Suite + ": Option A decoys: fresh Indica folders; launch, relaunch, update store and CLI never create, modify or delete Coroq, Kelvaroq or VODKA folders");
    }
}
}
