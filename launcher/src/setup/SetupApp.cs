// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace Coroq {
internal static class SetupApp {
    static readonly string[] Silent = {"/s","/silent","/verysilent"};

    [STAThread] static int Main(string[] args) {
        TempFolder.Settle();
        FontPlace.Temporary = true;
        var words = Split(args);
        Func<string,bool> has = flag => words.Any(a => String.Equals(a,flag,StringComparison.OrdinalIgnoreCase));
        Func<string,string> value = prefix => {
            var a = words.FirstOrDefault(w => w.StartsWith(prefix,StringComparison.OrdinalIgnoreCase));
            return a == null ? null : a.Substring(prefix.Length).Trim('"');
        };
        string language = value("/lang=") ?? SetupText.FromSystem();
        if (String.Equals(language,"zhCN",StringComparison.OrdinalIgnoreCase)) language = "zh-CN";
        try {
            if (words.Count >= 2 && words[0] == "--self-test") return SetupSimulation.Run(words[1],language);
            if (words.Count >= 2 && words[0] == "--capture") return Capture(words[1]);
            if (words.Count >= 2 && words[0] == "--frames") return Frames(words[1]);
            if (value("/shortcuts=") != null) {
                var which = value("/shortcuts=").Split(',');
                SetupPlaces.RemoveShortcuts(which.Contains("desktop"),which.Contains("startmenu"),true);
                return 0;
            }
            bool silent = words.Any(w => Silent.Contains(w.ToLowerInvariant()));
            if (has("/uninstall")) return Uninstall(words,language,silent);
            var payload = Payload.Find(value("/payload="));
            if (silent) return SilentInstall(payload,words,language);
            var user = Installed.Find(false);
            var machine = Installed.Find(true);
            var target = SetupTarget.Resolve(words,user,machine,() =>
                SetupWindow.ChooseCopy(language,payload,user,machine));
            if (target == null) return 2;
            if (target.Existing != null && target.Existing.Uncertain &&
                !SetupWindow.ConfirmUncertain(null,language,target,payload != null && !String.IsNullOrEmpty(payload.version) ? payload.version : SetupVersion.AssemblyDisplay))
                return 2;
            var window = new SetupWindow(language,payload,target.Existing,false);
            window.Preset(target.Folder,target.AllUsers);
            new Application().Run(window);
            return window.ExitStatus;
        } catch (Exception ex) {
            if (words.Count >= 2 && words[0] == "--capture") { File.WriteAllText(Path.Combine(words[1],"capture-error.txt"),ex.ToString()); return 1; }
            if (SetupPlaces.Diagnostics) {
                var problem = ex as SetupProblem;
                SetupPlaces.Refusal(problem != null ? problem.Message : ex.GetType().Name);
                var messages = new SetupText(language);
                string message = problem != null ? messages.T(problem.Message,problem.Args) :
                    ex is InvalidDataException ? messages.T("failPayload",ProductNames.LatestShown) : messages.T("failError",1);
                if (words.Any(w => Silent.Contains(w.ToLowerInvariant()))) Console.Error.WriteLine(message);
                else Tell(messages,message);
                return 1;
            }
            if (words.Any(w => Silent.Contains(w.ToLowerInvariant()))) { Console.Error.WriteLine(ex.Message); return 1; }
            Tell(new SetupText(language),ex.ToString());
            return 1;
        }
    }

    static void DialogShot(string shot,string lang,bool night,string file) {
        var text = new SetupText(lang);
        GlassFrame.Words.Close = text.T("close");
        var words = shot == "dialog-question"
            ? GlassDialog.Words.Of(text.T("installAsk","1.2.7") + "\n" + SetupPlaces.DefaultFolder(true) + "\n" + text.T("allUsersHint"),text.T("install"),text.T("cancel"))
            : shot == "dialog-remove" ? SetupWindow.RemovalWords(text,SetupWindow.SampleRemoval(ProfileRemoval.Why.Chosen)) : GlassDialog.Words.Of(text.T("failPayload",ProductNames.LatestShown),text.T("ok"));
        var view = GlassDialog.Build(night,shot != "dialog-error" ? GlassDialog.Tone.Question : GlassDialog.Tone.Error,words);
        var size = new Size(880,620);
        var element = new System.Windows.Controls.Border { Background = new Palette(night).Brush("Base"), Child = view.Picture(500) };
        for (int pass = 0; pass < 2; pass++) { element.Measure(size); element.Arrange(new Rect(size)); element.UpdateLayout(); }
        var bmp = new RenderTargetBitmap(880,620,96,96,PixelFormats.Pbgra32);
        bmp.Render(element);
        var png = new PngBitmapEncoder(); png.Frames.Add(BitmapFrame.Create(bmp));
        using (var stream = File.Create(file)) png.Save(stream);
    }

    static void Tell(SetupText messages,string message) {
        GlassFrame.Words.Close = messages.T("close");
        GlassDialog.Show(null,SetupWindow.SystemDark(),GlassDialog.Tone.Error,GlassDialog.Words.Of(message,messages.T("ok")));
    }

    static int SilentInstall(Payload payload,List<string> words,string language,bool workerCopy = false) {
        if (payload == null) { Console.Error.WriteLine(ProductNames.Product + " Setup: no installer is embedded in this program."); return 1; }
        string folder = BackendRun.NewFolder();
        SetupProfile profile = null;
        InstallBackup backup = null;
        try {
            bool confirmed = words.Contains("/confirm",StringComparer.OrdinalIgnoreCase);
            var pass = words.Where(w => !Silent.Contains(w.ToLowerInvariant()) && !w.StartsWith("/payload=",StringComparison.OrdinalIgnoreCase) &&
                !w.StartsWith("/lang=",StringComparison.OrdinalIgnoreCase) && !String.Equals(w,"/confirm",StringComparison.OrdinalIgnoreCase)).ToList();
            pass.Add("/LANG=" + new SetupText(SetupText.Codes.Contains(language) ? language : language == "ptBR" ? "pt-BR" : "en").Backend);
            var choice = SetupTarget.Resolve(words,Installed.Find(false),Installed.Find(true),null);
            if (choice == null) return 2;
            if (choice.Existing != null && choice.Existing.Uncertain && !confirmed)
                throw new SetupProblem("failUncertain",SetupPlaces.Shown(choice.Folder));
            var expected = pass.Where(w => w.StartsWith("/expected=",StringComparison.OrdinalIgnoreCase)).ToArray();
            if (workerCopy && (expected.Length != 1 || expected[0] != choice.Expected)) throw new SetupProblem("failTarget");
            pass.RemoveAll(w => w.StartsWith("/expected=",StringComparison.OrdinalIgnoreCase));
            choice.Pin(pass);
            var destination = choice.Folder;
            if (workerCopy) {
                Installed.PrepareUpgrade(destination,running => {
                    foreach (var program in running) program.Dispose();
                    return running.Count == 0;
                },true);
            } else profile = SetupProfile.Open(choice);
            string exe = payload.Extract(folder,v => {});
            bool relaunch = pass.RemoveAll(w => String.Equals(w,"/relaunch",StringComparison.OrdinalIgnoreCase)) != 0;
            string arguments = "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART " + String.Join(" ",pass.Select(Pass));
            var start = new ProcessStartInfo(exe,arguments) { UseShellExecute = false };
            choice.Recheck();
            if (profile != null) profile.BeforeCopy();
            if (choice.Existing != null) backup = InstallBackup.Capture(destination,payload.version);
            using (var p = Process.Start(start)) {
                if (p == null) throw new SetupProblem("failStart","");
                p.WaitForExit();
                if (p.ExitCode != 0) {
                    if (backup != null) backup.Rollback();
                    return p.ExitCode;
                }
                Installed target;
                try {
                    target = Installed.Find(choice.AllUsers);
                    choice.Verify(target);
                } catch {
                    if (backup != null) backup.Rollback();
                    throw;
                }
                if (backup != null) { backup.Discard(); backup = null; }
                try {
                    if (profile != null) profile.Retire(target,payload.version);
                    if (profile != null) profile.Dispose();
                    if (relaunch && !SetupPlaces.TestMode && !SetupPlaces.Elevated) {
                        Installed.RequireIdleProfile();
                        Process.Start(new ProcessStartInfo(Path.Combine(target.Location,ProductNames.Launcher)) {
                            UseShellExecute = false, WorkingDirectory = target.Location
                        });
                    }
                }
                catch (SetupProblem) { throw; }
                return 0;
            }
        } finally {
            if (backup != null) backup.Discard();
            if (profile != null) profile.Dispose();
            TryRemove(folder);
        }
    }
    static string Pass(string w) {
        int eq = w.IndexOf('=');
        if (eq > 0 && w.IndexOf(' ') > eq && !w.Substring(eq + 1).StartsWith("\"")) return w.Substring(0,eq + 1) + "\"" + w.Substring(eq + 1) + "\"";
        return w;
    }
    static List<string> Split(string[] args) {
        var list = new List<string>();
        foreach (var a in args) {
            if (!a.StartsWith("/") || a.StartsWith("//")) { list.Add(a); continue; }
            int eq = a.IndexOf('=');
            string head = eq < 0 ? a : a.Substring(0,eq), tail = eq < 0 ? "" : a.Substring(eq);
            var parts = head.Substring(1).Split(new[]{'/'},StringSplitOptions.RemoveEmptyEntries);
            for (int i = 0; i < parts.Length; i++) list.Add("/" + parts[i] + (i == parts.Length - 1 ? tail : ""));
        }
        return list;
    }
    static int SilentUninstall(Installed installed) {
        if (!Installed.Close(installed.Running())) return 1;
        DriverCacheGiveBack.Run(installed,false);
        var run = new BackendRun(BackendRun.NewFolder());
        try {
            run.Start(installed.Uninstaller,run.UninstallArguments(),true);
            while (!run.Finished) { Thread.Sleep(200); run.Poll(); }
            if (run.ExitCode.Value == 0) installed.Forget();
            return run.ExitCode.Value;
        } finally { TryRemove(run.Folder); }
    }
    static int Uninstall(List<string> words,string language,bool silent) {
        if (silent && words.Contains("/removedata",StringComparer.OrdinalIgnoreCase)) return 1;
        string self = Assembly.GetExecutingAssembly().Location;
        bool fromCopy = words.Any(w => String.Equals(w,"/fromcopy",StringComparison.OrdinalIgnoreCase));
        Func<string,string> option = prefix => {
            var word = words.SingleOrDefault(w => w.StartsWith(prefix,StringComparison.OrdinalIgnoreCase));
            return word == null ? null : word.Substring(prefix.Length).Trim('"');
        };
        var scope = option("/scope=");
        var installed = Installed.Resolve(scope,option("/target="),fromCopy ? null : Path.GetDirectoryName(self),
            Installed.Find(false),Installed.Find(true));
        if (!fromCopy) {
            if (scope == null) {
                words.Add("/scope=" + (installed.AllUsers ? "machine" : "user"));
                words.Add("/target=" + installed.Location);
            }
            string copy = Path.Combine(Path.GetTempPath(),Path.GetFileNameWithoutExtension(ProductNames.Setup) + "-" + Guid.NewGuid().ToString("N").Substring(0,8) + ".exe");
            File.Copy(self,copy);
            string args = String.Join(" ",words.Select(Pass)) + " /fromcopy /parent=" + Process.GetCurrentProcess().Id;
            using (var worker = Process.Start(new ProcessStartInfo(copy,args) { UseShellExecute = false })) {
                if (worker == null) return 1;
                return SetupPlaces.HandoffStatus(silent);
            }
        }
        var parentArg = words.FirstOrDefault(w => w.StartsWith("/parent=",StringComparison.OrdinalIgnoreCase));
        int parent;
        if (parentArg != null && Int32.TryParse(parentArg.Substring(8),out parent)) {
            try { using (var p = Process.GetProcessById(parent)) p.WaitForExit(30000); } catch (ArgumentException) {} catch (InvalidOperationException) {}
        }
        int status;
        if (silent) status = SilentUninstall(installed);
        else {
            var window = new SetupWindow(language,null,installed,true);
            new Application().Run(window);
            status = window.ExitStatus;
        }
        if (fromCopy) {
            try {
                Process.Start(new ProcessStartInfo("cmd.exe","/c ping 127.0.0.1 -n 3 > nul & del /f /q \"" + self + "\"") { UseShellExecute = false, CreateNoWindow = true, WindowStyle = ProcessWindowStyle.Hidden });
            } catch (Exception) {}
        }
        return status;
    }
    static void TryRemove(string folder) {
        try { if (Directory.Exists(folder)) Directory.Delete(folder,true); } catch (IOException) {} catch (UnauthorizedAccessException) {}
    }

    static int Frames(string directory) {
        Motion.Still = true;
        var app = new Application();
        var payload = new Payload { version = "0.2.2", installed_bytes = 1843L << 20 };
        Directory.CreateDirectory(directory);
        var window = new SetupWindow("fr",payload,null,false,true,true);
        Action<double> at;
        var intro = window.IntroScene(out at);
        intro.Resources.MergedDictionaries.Add(window.Resources);
        at(0); Save(intro,Path.Combine(directory,"intro-000.png"));
        for (int i = 0; i <= 52; i++) { at(i / 20.0); Save(intro,Path.Combine(directory,"intro-" + i.ToString("000") + ".png")); }
        for (int i = 0; i <= 60; i++) {
            var w = new SetupWindow("fr",payload,null,false,true,true);
            w.ShowSample("progress",""); w.SampleDone = (long)(1840 * Math.Min(1.0,i / 60.0)); w.ShowSample("progress-frame","fr");
            w.Content = null;
            var root = (System.Windows.Controls.Panel)w.Root; root.Resources.MergedDictionaries.Add(w.Resources);
            Save(root,Path.Combine(directory,"progress-" + i.ToString("000") + ".png"));
        }
        return 0;
    }
    static void Save(FrameworkElement element,string file) {
        var size = new Size(880,620);
        for (int pass = 0; pass < 2; pass++) { element.Measure(size); element.Arrange(new Rect(size)); element.UpdateLayout(); }
        var bmp = new RenderTargetBitmap(880,620,96,96,PixelFormats.Pbgra32);
        bmp.Render(element);
        var png = new PngBitmapEncoder(); png.Frames.Add(BitmapFrame.Create(bmp));
        using (var stream = File.Create(file)) png.Save(stream);
    }
    static int Capture(string directory) {
        RenderOptions.ProcessRenderMode = System.Windows.Interop.RenderMode.SoftwareOnly;
        Motion.Still = true;
        var shots = new[]{"intro","welcome","welcome-license","welcome-update","progress","progress-cancel","done","failed","cancelled",
                          "uninstall-confirm","uninstall-admin","uninstall-playing","uninstall-running","uninstall-progress","uninstalled","uninstalled-removed","uninstalled-partly","uninstalled-locked",
                          "dialog-question","dialog-remove","dialog-error"};
        string version = Assembly.GetExecutingAssembly().GetCustomAttributes(typeof(AssemblyInformationalVersionAttribute),false)
            .Cast<AssemblyInformationalVersionAttribute>().Single().InformationalVersion;
        if (Environment.GetEnvironmentVariable("COROQ_CAPTURE_INSTALL") == "1")
            shots = new[]{"choose","welcome","welcome-user","welcome-all","welcome-standard","welcome-reinstall",
                          "welcome-from39","welcome-from40","progress-cancel-update","cancelled-update","done"};
        var payload = new Payload { version = version, installed_bytes = 1843L << 20, size = 612L << 20 };
        var app = new Application();
        var tags = (Environment.GetEnvironmentVariable("COROQ_CAPTURE_LANGS") ?? "fr,en").Split(',');
        foreach (var lang in tags.Where(tag => SetupText.Codes.Contains(tag))) foreach (var night in new[]{true,false}) {
            string dest = Path.Combine(directory,lang,night ? "dark" : "light");
            Directory.CreateDirectory(dest);
            foreach (var shot in shots) {
                if (shot.StartsWith("dialog-")) { DialogShot(shot,lang,night,Path.Combine(dest,shot + ".png")); continue; }
                bool unin = shot.StartsWith("uninstall");
                string previous = shot == "welcome-from39" ? "0.3.1-test.39" : (shot == "welcome-from40" || shot == "progress-cancel-update" || shot == "cancelled-update") ? "0.3.1-test.40" :
                    shot == "welcome-reinstall" ? version : shot == "welcome-update" || unin ? "0.2.1" : null;
                var installed = previous == null ? null : new Installed { Location = SetupPlaces.DefaultFolder(false), Version = previous };
                var window = shot == "choose"
                    ? new SetupWindow(lang,payload,null,false,true,night,
                        new Installed { Location = SetupPlaces.DefaultFolder(false) },
                        new Installed { Location = SetupPlaces.DefaultFolder(true), AllUsers = true })
                    : new SetupWindow(lang,payload,installed,unin,true,night);
                window.ShowSample(shot,lang);
                window.Content = null;
                FrameworkElement element = shot == "intro" ? window.IntroStill() : window.Root;
                ((System.Windows.Controls.Panel)element).Resources.MergedDictionaries.Add(window.Resources);
                var size = new Size(880,620);
                for (int pass = 0; pass < 2; pass++) { element.Measure(size); element.Arrange(new Rect(size)); element.UpdateLayout(); }
                var bmp = new RenderTargetBitmap(880,620,96,96,PixelFormats.Pbgra32);
                bmp.Render(element);
                var png = new PngBitmapEncoder(); png.Frames.Add(BitmapFrame.Create(bmp));
                using (var stream = File.Create(Path.Combine(dest,shot + ".png"))) png.Save(stream);
                CopyCount.Write(element,Path.Combine(dest,shot + ".png"),size,3);
            }
        }
        return 0;
    }
}
}
