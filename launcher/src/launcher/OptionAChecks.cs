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
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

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
            Need(Shell.OptionANoForeignAutoScan(shell),"Option A launch does not scan for foreign saves, keep hidden state or show an offer");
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
            string foreignRunner = Path.Combine(profile,"Local","OtherRunner"), foreignData = Path.Combine(foreignRunner,"data");
            SaveChecks.Story(Path.Combine(foreignData,"7952987A","saves","0009000000000001","00000000-0000-0000-0000-00007952987a"),
                "SARC0000","Foreign runner",12,1,DateTime.UtcNow.AddDays(-2),0.3);
            Need(ForeignSaves.Candidates(new[]{ Path.Combine(profile,"Local") },new string[0]).Contains(foreignData,Files.Names),
                "a controlled scan can find the synthetic foreign fixture before Option A disables automatic discovery");
            foreach (string name in Legacy) Put(Path.Combine(decoy,name,"settings"),"{\"schema_version\":2}");
            Put(Path.Combine(decoy,"Coroq-data","7952987A","saves","x","v1","slot"),"save");
            Put(Path.Combine(decoy,"old-indica","settings"),"{\"schema_version\":2}");
            Put(Path.Combine(decoy,"Indica-old","settings"),"{}");
            Environment.SetEnvironmentVariable("COROQ_PROFILE_DIR",profile);
            string roaming = Path.Combine(profile,"Roaming"), local = Path.Combine(profile,"Local"), home = Path.Combine(roaming,"Indica");
            Directory.CreateDirectory(home);
            string legacy0 = LegacyPrint(profile), top0 = TopPrint(profile), outside0 = Print(decoy), foreign0 = Print(foreignRunner);
            Func<bool> unchanged = () => LegacyPrint(profile) == legacy0 && TopPrint(profile) == top0 && Print(decoy) == outside0 && Print(foreignRunner) == foreign0;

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

            // 5. Normal launcher flows in the isolated profile: settings, screenshots path, mods,
            //    storage/update cleanup, player profiles and save snapshots only use Indica folders.
            prefs = Preferences.Load(home);
            prefs.language = "en"; prefs.theme = "dark"; prefs.Write(home);
            string screenshots = Environment.GetEnvironmentVariable("COROQ_SCREENSHOTS");
            Environment.SetEnvironmentVariable("COROQ_SCREENSHOTS",null);
            try { Need(Path.GetFileName(Shell.ScreenshotsFolder()) == "Indica","screenshots folder is Pictures\\Indica (" + Shell.ScreenshotsFolder() + ")"); }
            finally { Environment.SetEnvironmentVariable("COROQ_SCREENSHOTS",screenshots); }
            var modFolders = Mods.Folders();
            Need(modFolders.Length == 1 && Files.Names.Equals(modFolders[0],Path.Combine(local,"Indica","mods")),"mods folder is %LOCALAPPDATA%\\Indica\\mods (" + String.Join(",",modFolders) + ")");
            Directory.CreateDirectory(modFolders[0]);
            File.WriteAllBytes(Path.Combine(modFolders[0],"probe.dll"),new byte[0]);
            Need(Mods.Scan(modFolders).Count == 1 && Mods.Scan(modFolders)[0].Name == "probe.dll","Mods.Scan reads the Indica mods folder");
            Need(unchanged(),"settings write, screenshots path and Mods.Scan leave the legacy folders untouched");

            var places = StoreClean.Places.Of(prefs,home);
            Need(Files.Names.Equals(places.Home,home) && Files.Names.Equals(places.Cache,prefs.ActiveCache) && Files.Names.Equals(places.Data,prefs.ActiveData) &&
                Files.Names.Equals(places.Updates,Path.Combine(local,"Indica","updates")),"StoreClean places resolve under Indica (" + places.Updates + ")");
            string isolatedTemp = Directory.CreateDirectory(Path.Combine(profile,"Temp")).FullName;
            var isolated = new StoreClean.Places { Home = home, Logs = home, Updates = Path.Combine(local,"Indica","updates"),
                Install = Path.Combine(local,"Programs","Indica"), Cache = prefs.ActiveCache, Data = prefs.ActiveData, Temp = isolatedTemp, Version = Product.Version };
            StoreClean.Run(isolated,() => false,DateTime.UtcNow,line => {});
            StoreClean.Measure(isolated,DateTime.UtcNow);
            Need(unchanged(),"StoreClean.Run and Measure leave the legacy folders untouched");

            var made = PlayerProfiles.Create(prefs,home,"Decoy flow",PlayerProfiles.Player,null,null,DateTime.UtcNow);
            Need(Files.Names.Equals(PlayerProfiles.Root(prefs),Path.Combine(local,"Indica","profiles")) &&
                made.folder.StartsWith(Path.Combine(local,"Indica","profiles") + "\\",StringComparison.OrdinalIgnoreCase) && Directory.Exists(PlayerProfiles.DataIn(made)),
                "a new profile lives under %LOCALAPPDATA%\\Indica\\profiles (" + made.folder + ")");
            PlayerProfiles.Rename(prefs,home,made.id,"Decoy flow 2");
            Need(Preferences.Load(home).profiles.Any(x => x.id == made.id && x.name == "Decoy flow 2"),"profile rename persisted");
            Need(unchanged(),"profile create and rename leave the legacy folders untouched");
            PlayerProfiles.Remove(prefs,home,made.id,Product.Version,() => false);
            Need(!Directory.Exists(made.folder) && Preferences.Load(home).profiles.All(x => x.id != made.id),"profile removal deletes only the Indica profile folder");
            Need(unchanged(),"profile removal leaves the legacy folders untouched");

            string saveData = Path.Combine(prefs.ActiveData,"7E3B2A41");
            Put(Path.Combine(saveData,"saves","slot"),"decoy save probe");
            string history = Path.Combine(home,"snapshots");
            string snapshot = Archives.Write(prefs.ActiveData,history,Product.Version,"manual","decoy probe");
            Need(snapshot != null && File.Exists(snapshot) && snapshot.StartsWith(history + "\\",StringComparison.OrdinalIgnoreCase) &&
                Archives.History(history).Any(s => Files.Names.Equals(s.Path,snapshot)),"save snapshot written under the Indica home");
            string copy = SaveCopy.Put(snapshot,Path.Combine(local,"Indica","saves-copies"));
            Need(copy != null && File.Exists(copy) && copy.StartsWith(Path.Combine(local,"Indica","saves-copies") + "\\",StringComparison.OrdinalIgnoreCase),"save copy written under %LOCALAPPDATA%\\Indica");
            Need(unchanged(),"save snapshot and copy leave the legacy folders untouched");

            // 5b. Option A: no automatic foreign-save discovery or offer; Saves > Import is the only way in and
            //     only works through its explicit file/folder dialogs, leaving the synthetic foreign fixture untouched.
            Shell.OptionAManualImportChecks(home);
            Need(unchanged(),"manual Saves > Import surface leaves the synthetic foreign fixture and legacy folders untouched");

            // 6. Decoys outside the profile root stay untouched.
            Need(Print(decoy) == outside0,"the outside decoy folder is unchanged");
        } finally {
            Environment.SetEnvironmentVariable("COROQ_PROFILE_DIR",previous);
            Motion.Still = still;
            Shell.ReopenedCount = 0; Shell.ReopenPage = null; Shell.ReopenQuiet = false;
        }
        Console.WriteLine(Suite + ": Option A decoys: fresh Indica folders; launch, relaunch, update store, CLI, settings, screenshots path, mods, storage cleanup, profiles and save snapshots never create, modify or delete Coroq, Kelvaroq or VODKA folders; synthetic foreign saves are never discovered or offered automatically, only the manual Saves > Import actions are shown");
    }
}

internal sealed partial class Shell {
    internal static bool OptionANoForeignAutoScan(Shell shell) {
        return shell.foreign == null && !shell.foreignLooking && shell.foreignAt == default(DateTime) && shell.foreignOurs == -1
            && shell.ForeignOffered().Count == 0 && shell.ForeignStrip() == null && !shell.ForeignLines().Any();
    }

    internal static void OptionAManualImportChecks(string home) {
        UiContext();
        bool still = Motion.Still;
        Motion.Still = true;
        string asked = Environment.GetEnvironmentVariable("COROQ_SCREENSHOTS");
        try {
            Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("optionA: " + what); };
            string area = Directory.CreateDirectory(Path.Combine(home,"manual-import")).FullName;
            string shots = Directory.CreateDirectory(Path.Combine(area,"shots")).FullName;
            Environment.SetEnvironmentVariable("COROQ_SCREENSHOTS",shots);
            string exe = Path.Combine(area,"runner.exe");
            File.WriteAllText(exe,"stand-in");
            var g = new GameEntry { path = exe, title = "Runner", shaders = "never" };
            var shell = new Shell(home,Preferences.Load(home),false) { view = new Size(1280,800) };
            try {
                shell.prefs.library.Add(g);
                shell.current = g; shell.page = "details"; shell.detailsTab = "saves"; shell.Draw();
                shell.root.Measure(shell.view); shell.root.Arrange(new Rect(shell.view)); shell.root.UpdateLayout();
                PumpUntil(() => shell.photoMore != null && shell.shotEmpty != null
                    && shell.photoMore.Text == shell.T("photosMore",shell.Grouped(0)) && shell.photoMore.Visibility == Visibility.Collapsed
                    && shell.shotEmpty.Visibility == Visibility.Visible,8000,"optionA: manual import Saves tab");
                need(OptionANoForeignAutoScan(shell),"rendering Saves starts no automatic foreign-save discovery and shows no offer");
                var import = Below<Button>(shell.stage).FirstOrDefault(b => NameOf(b) == shell.T("foreignImport"));
                need(import != null && import.IsEnabled,"the manual Saves > Import action is shown");
                import.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                need(shell.TopLayer != null,"the manual Saves > Import menu opens");
                var items = LogicalAll<Button>(shell.TopLayer.Face).Select(NameOf).ToList();
                need(items.Contains(shell.T("saveImportFiles")) && items.Contains(shell.T("saveImportFolder")),
                    "the manual Saves > Import menu offers files/archive and folder actions: " + String.Join(" | ",items));
                need(OptionANoForeignAutoScan(shell),"opening the manual Saves > Import menu starts no foreign-save discovery or offer");
                shell.CloseTop();
                need(shell.TopLayer == null,"the manual Saves > Import menu closes");
            } finally { shell.Close(); }
        } finally {
            Environment.SetEnvironmentVariable("COROQ_SCREENSHOTS",asked);
            Motion.Still = still;
        }
    }
}
}
