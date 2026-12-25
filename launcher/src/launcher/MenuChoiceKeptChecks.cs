// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    static string StandInTitle(string root,string name) {
        string folder = Directory.CreateDirectory(Path.Combine(root,name)).FullName;
        File.WriteAllText(Path.Combine(folder,"MicrosoftGame.config"),
            "<Game><ExecutableList><Executable Name='" + name + ".exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(Path.Combine(folder,name + ".exe"),"a stand-in, not a title");
        return Path.Combine(folder,name + ".exe");
    }
    internal static void MenuChoiceKeptChecks(string root) {
        UiContext();
        bool still = Motion.Still; Motion.Still = true;
        int scenes = 0;
        var failed = new List<string>();
        Action<Action> play = scene => {
            try { scene(); }
            catch (Exception e) { if (!(e is InvalidOperationException || e is TimeoutException)) throw; failed.Add(e.Message); }
        };
        try {
            foreach (bool rests in new[]{true,false})
            foreach (bool language in new[]{false,true})
            foreach (string at in new[]{"the settings","another page of the settings","the games","another game's settings","the list open","a slider moving","a slider written first","a sheet open"}) {
                string folder = Directory.CreateDirectory(Path.Combine(root,"scene-" + ++scenes)).FullName;
                play(() => MenuChoiceKept(folder,at,rests,language));
            }
            foreach (bool rests in new[]{true,false})
            foreach (string at in new[]{"its page","the games","its page, with a file left in that language"}) {
                string folder = Directory.CreateDirectory(Path.Combine(root,"again-" + ++scenes)).FullName;
                play(() => MenuLanguageAgain(folder,at,rests));
            }
        } finally { Motion.Still = still; }
        if (failed.Count > 0) throw new InvalidOperationException(failed.Count + " of " + scenes + ": " + String.Join(" | ",failed));
        Console.WriteLine("menuChoiceKept: " + scenes + " ends of a game: what the menu wrote during it stays in the file and on the page, whatever the window showed, at rest or not, with a new language or not; a game started again from its menu speaks the language chosen there");
    }
    static void MenuLanguageAgain(string root,string at,bool rests) {
        string scene = "menuChoiceKept (started from " + at + ", then again from the menu" + (rests ? ", at rest" : ", left open") + "): ";
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException(scene + what); };
        System.Diagnostics.ProcessStartInfo started = null;
        bool quiet = NoWindowsNotice;
        LaunchProbe = start => started = start; EngineRunningProbe = () => false; EnginePidsProbe = () => new int[0]; NoWindowsNotice = true;
        try {
            string home = Directory.CreateDirectory(Path.Combine(root,"home")).FullName, title = StandInTitle(root,"title");
            Func<Shell> open = () => new Shell(home,new Preferences { onboarded = true, language = "en", lastVersion = Product.Version, whatsNewSeen = Product.Version,
                data = Path.Combine(root,"data"), cache = Path.Combine(root,"cache") },false);
            if (at == "its page, with a file left in that language") {
                var before = open(); string left = before.TitleHome(before.AddGame(title)); before.Close();
                ChangeFields(GraphicsSettings.PathIn(left),f => { f["language"] = "fr"; f["updated_by"] = "launcher"; });
            }
            var shell = open();
            var game = shell.AddGame(title); game.shaders = "ready"; game.preload = false;
            shell.commitAccepted = true;
            if (at == "the games") { shell.current = null; shell.Go("home"); }
            else { shell.current = game; shell.RowsShown(MenuMap.Quick); }
            shell.Launch(game);
            need(started != null && started.EnvironmentVariables["COROQ_LANGUAGE"] == "en","the first start");
            started = null;
            shell.current = game; shell.ShowSession(game,DateTime.UtcNow);
            if (rests) shell.Hush();
            ChangeFields(GraphicsSettings.PathIn(shell.TitleHome(game)),f => { f["language"] = "fr"; f["updated_by"] = "overlay"; f["updated_at"] = "2099-01-01T00:00:00Z"; });
            PumpUntil(() => rests ? shell.deferShared : shell.sharedTimer.IsEnabled || shell.prefs.language == "fr",10000,scene + "the window told of the change");
            shell.EndSessionView(true); shell.Launch(game);
            need(started != null && started.EnvironmentVariables["COROQ_LANGUAGE"] == "fr","the game starts in " + (started == null ? "nothing" : started.EnvironmentVariables["COROQ_LANGUAGE"]));
            need(shell.prefs.language == "fr" && shell.locale.Code == "fr","the launcher stays in " + shell.prefs.language);
            shell.Close();
        } finally { LaunchProbe = null; EngineRunningProbe = null; EnginePidsProbe = null; NoWindowsNotice = quiet; }
    }
    static void MenuChoiceKept(string root,string at,bool rests,bool language) {
        string scene = at + (rests ? ", at rest" : ", left open") + (language ? ", a new language" : "");
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("menuChoiceKept (" + scene + "): " + what); };
        string home = Directory.CreateDirectory(Path.Combine(root,"home")).FullName;
        var shell = new Shell(home,new Preferences { onboarded = true, language = "en", lastVersion = Product.Version, whatsNewSeen = Product.Version },false);
        var game = shell.AddGame(StandInTitle(root,"title")); var other = shell.AddGame(StandInTitle(root,"other"));
        string path = GraphicsSettings.PathIn(shell.TitleHome(game));
        var mine = GraphicsSettings.Ensure(shell.TitleHome(game),"en");
        mine.ChooseUpscaler("dlss"); mine.ChooseMode("quality"); mine.FrameGeneration = "off"; mine.Save(shell.TitleHome(game),"launcher");
        GraphicsSettings.Ensure(shell.TitleHome(other),"en");
        Func<string,object> disk = key => Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path)).Get(key);
        shell.current = game;
        bool first = at == "a slider written first", moving = first || at == "a slider moving";
        if (at == "the games") shell.Go("home");
        else if (at == "another game's settings") { shell.current = other; shell.RowsShown(MenuMap.Quick); }
        else shell.RowsShown(at == "another page of the settings" ? "sound" : MenuMap.Quick);
        using (var over = new ManualResetEvent(false)) {
            bool ended = false;
            shell.playing = true; shell.playGame = game;
            shell.Work(() => Task.Run(() => over.WaitOne()),null,delegate { shell.EndSessionView(false); },delegate { ended = true; },null,true);
            int crowd = GraphicsSettings.LoadFile(path).CrowdDensity;
            if (at == "the list open") ((ComboBox)shell.pane.Rows["upscaler_mode"].Control).IsDropDownOpen = true;
            if (at == "a sheet open") shell.BuildReport(null,Diagnostics.Parts.Names.ToDictionary(n => n,n => n == "system" ? 1 : 0),true);
            if (rests) shell.Hush();
            if (moving && !first) {
                Motion.Still = false;
                try { var row = shell.RowDrawn("crowd_density"); shell.Slid(row,row.Now.At == 0 ? 1 : 0); } finally { Motion.Still = true; }
                need(shell.sliding != null && GraphicsSettings.LoadFile(path).CrowdDensity == crowd,"a slider waits before it writes");
            }
            var fields = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
            fields["dlss_mode"] = "dlaa"; fields["frame_generation"] = "2x"; fields["frame_generation_multiplier"] = 2; fields["updated_by"] = "overlay";
            if (language) fields["language"] = "fr";
            Files.WriteAtomic(path,Files.Json.Serialize(fields));
            if (first) { var row = shell.RowDrawn("crowd_density"); shell.Slid(row,row.Now.At == 0 ? 1 : 0); need(GraphicsSettings.LoadFile(path).CrowdDensity != crowd,"the slider writes at once"); }
            string left = File.ReadAllText(path);
            if (!rests && at != "another game's settings") PumpUntil(() => (shell.sharedSeen ?? "").Contains("\"dlaa\""),10000,scene + ": the window reads the menu's choice during the game");
            over.Set(); PumpUntil(() => ended,20000,scene + ": the end of the game");
            if (at == "a sheet open") shell.CloseTop();
            PumpUntil(() => !shell.sharedTimer.IsEnabled && !shell.deferShared && !shell.drawOwed && shell.sliding == null,10000,scene + ": the window settled after the game");
            var until = DateTime.UtcNow.AddMilliseconds(600);
            PumpUntil(() => DateTime.UtcNow > until,5000,"a moment after the game");
            need(disk("dlss_mode") as string == "dlaa" && disk("frame_generation") as string == "2x","the menu's choice in the file: " + disk("dlss_mode") + ", " + disk("frame_generation"));
            if (moving) need(GraphicsSettings.LoadFile(path).CrowdDensity != crowd,"the slider's value written");
            else need(File.ReadAllText(path) == left,"the file written again without a choice of the player");
            if (language) PumpUntil(() => shell.prefs.language == "fr" && shell.locale.Code == "fr",10000,"menuChoiceKept (" + scene + "): the menu's language");
        }
        Func<string> name = () => shell.UpscalerModeName(shell.pane.Now,"dlaa");
        if (at == "the settings" || at == "the list open" || moving) {
            ShownRow drawn;
            need(shell.pane.Rows.TryGetValue("upscaler_mode",out drawn) && drawn.Now.Value == name() && Entries((ComboBox)drawn.Control).IndexOf((ComboBoxItem)((ComboBox)drawn.Control).SelectedItem) == Array.IndexOf(ModeOrder,"dlaa"),
                "the page after the game shows " + (shell.pane.Rows.TryGetValue("upscaler_mode",out drawn) ? drawn.Now.Value : "no mode"));
        }
        shell.current = game;
        shell.RowsShown(MenuMap.Quick);
        need(shell.pane.Rows["upscaler_mode"].Now.Value == name(),"the page opened after the game shows " + shell.pane.Rows["upscaler_mode"].Now.Value);

        ChangeFields(path,f => { f["dlss_mode"] = "performance"; f["updated_by"] = "overlay"; });
        shell.ChooseDrawn(shell.pane.Rows["frame_rate"],0);
        need(disk("dlss_mode") as string == "performance" && disk("updated_by") as string == "launcher","another setting chosen on a page that has not read the menu's choice yet: " + disk("dlss_mode"));
        shell.Close();
    }
    static void ChangeFields(string path,Action<Dictionary<string,object>> change) {
        var fields = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
        change(fields);
        Files.WriteAtomic(path,Files.Json.Serialize(fields));
    }
}
}
