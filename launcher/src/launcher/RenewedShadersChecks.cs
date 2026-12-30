// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void RenewedShadersChecks(string root,string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("renewedShaders: " + what); };
        UiContext();
        string kept = Environment.GetEnvironmentVariable(RenewedShaders.Switch);
        try {
            RenewedReadChecks(home,need);
            foreach (string console in GameEntry.Consoles) RenewedRunChecks(root,home,console,need);
        } finally { Environment.SetEnvironmentVariable(RenewedShaders.Switch,kept); }
        Console.WriteLine("renewedShaders: another engine with the same key makes only its renewed shaders again, in the background, the game ready and played with the former ones meanwhile;"
            + " none renewed: one count, nothing made nor said; an engine that keeps nothing: prepared again and said; Play, pause, cancel, a failed count, a crash, the preparation turned off, the command line, the driver's cache left alone; off without its switch or its file");
    }
    static void RenewedReadChecks(string home,Action<bool,string> need) {
        Func<string,ScopeCount> read = text => { var s = new ScopeCount { Left = 64, Total = 6000 }; Precompile.ParseRenewed(text,s); return s; };
        var said = read("precompile-check 64\r\nprecompile scope essential 64 6000\r\nprecompile-renewed 60 412000 21500\r\n");
        need(said.Renewed == 60 && said.RenewedWork == 412000 && said.RenewedLongest == 21500,"the count read: " + said.Renewed + ", " + said.RenewedWork + ", " + said.RenewedLongest);
        need(read("precompile-renewed 0 0 0\n").Renewed == 0,"none to make again");
        foreach (string odd in new[]{ "", null, "precompile-renewed 60", "precompile-renewed 60 1", "precompile-renewed -1 0 0", "precompile-renewed 60 1 2 3", "said precompile-renewed 60 1 2" })
            need(!read(odd).Renewed.HasValue,"a count taken from \"" + odd + "\"");

        var g = new GameEntry { title = "Stand-in", shaders = "ready", pipelines = 6000, prepared = 6000, essentialTotal = 6000, fullChecked = true };
        need(RenewedShaders.Only(g,said,64) && RenewedShaders.Only(g,said,120) && !RenewedShaders.Only(g,said,121) && !RenewedShaders.Only(g,new ScopeCount { Total = 6000 },0) && !RenewedShaders.Only(g,null,0),"what else may be left beside the renewed ones");
        g.shaders = "needed"; need(RenewedShaders.Only(g,said,60) && !RenewedShaders.Only(g,said,61),"a game not ready: nothing else may be left");
        g.shaders = "ready";
        RenewedShaders.Note(g,said);
        need(g.renewed == 60 && RenewedShaders.Left(g) && PrepIncomplete(g) && !PrepIncomplete(g,null,true),"what is left makes the preparation incomplete, never the essential part");
        var again = Files.Json.Deserialize<GameEntry>(Files.Json.Serialize(g)); again.path = @"C:\Games\Stand-in\title.exe"; again.Validate();
        need(again.renewed == 60 && again.renewedWork == 412000 && again.renewedLongest == 21500,"lost by a restart of the launcher");
        again.renewed = -1; again.renewedWork = -1; again.renewedLongest = -1; again.Validate();
        need(again.renewed == 0 && again.renewedWork == 0 && again.renewedLongest == 0,"numbers below zero kept");
        RenewedShaders.Leave(g,64); need(g.renewed == 60 && g.renewedWork == 412000,"more left than there were: " + g.renewed);
        RenewedShaders.Leave(g,15); need(g.renewed == 15 && g.renewedWork == 103000 && g.renewedLongest == 21500,"a quarter left: " + g.renewed + ", " + g.renewedWork + ", " + g.renewedLongest);
        RenewedShaders.Leave(g,0); need(g.renewed == 0 && g.renewedWork == 0 && g.renewedLongest == 0,"none left");

        var six = ShaderPace.Renewed(412000,21500,6); var many = ShaderPace.Renewed(412000,21500,32);
        need(Math.Abs(six.Low - 412 / 6.0) < 0.01 && Math.Abs(six.High - six.Low * 1.5) < 0.01 && !six.Measured,"the time on six threads: " + six.Low + " to " + six.High);
        need(Math.Abs(many.Low - 21.5) < 0.01,"never less than the longest one: " + many.Low);
        RenewedShaders.Note(g,said);
        foreach (string code in Locale.Codes) {
            var words = new Shell(home,new Preferences { onboarded = true, language = code },true);
            var s = ShaderState.Of(new ShaderFacts { Game = g, Available = true });
            words.TimeShaders(s);
            need(s.Phase == ShaderPhase.Renewed && s.Done == 5940 && s.Total == 6000 && s.Main == ShaderAct.Play && s.Offers(ShaderAct.Prepare) && s.Offers(ShaderAct.PrepareThenPlay),code + ": " + s.Phase + ", " + s.Done + " of " + s.Total + ", " + s.Can);
            var lines = new[]{ words.ShaderWord(s), words.ShaderRow(s), words.PaneMade(s), words.PaneTime(s) };
            need(lines.All(line => line.Length > 0 && Tidy(line)) && lines[0].Contains("60") && lines[0] == lines[1] && lines[2].Contains("60") && words.ShaderSub(s) == "",code + ": " + String.Join(" | ",lines));
            need(code == "en" || lines[2] != new Shell(home,new Preferences { onboarded = true, language = "en" },true).PaneMade(s),code + ": the words in English");
        }
    }

    static void RenewedRunChecks(string root,string home,string console,Action<bool,string> need) {
        const int essential = 6000;
        File.WriteAllText(Path.Combine(Engine.Folder,"manifest","pipelines-" + console + ".cqm"),"a stand-in manifest");
        string cache = Path.Combine(root,"renewed-run"), folder = AnswerFolder(cache,console), file = Path.Combine(Engine.Folder,RenewedShaders.FileName);
        File.WriteAllText(Path.Combine(folder,Engine.PipelinesFile),"VICPSOS1 a stand-in");
        bool quiet = NoWindowsNotice, json = Cli.AsJson, counted = true, keeps = true, crashes = false;
        int renewed = 0, others = 0, rest = 0, checks = 0, titles = 0;
        ProcessStartInfo play = null;
        var runs = new List<int>();
        var during = new List<string>();
        Shell shell = null; GameEntry g = null;
        Action meanwhile = null;
        LaunchProbe = start => play = start; EngineRunningProbe = () => false; EnginePidsProbe = () => new int[0];
        Precompile.ReadProbe = (on,progress) => 0;
        Precompile.CountProbe = (on,level) => {
            if (level == null) return "precompile-check " + (renewed + others + rest) + "\n";
            checks++;
            if (!counted || on != console) return "";
            int left = renewed + others;
            return "precompile-check " + left + "\nprecompile scope essential " + Math.Min(left,essential) + " " + essential + "\nprecompile-waiting 0\n"
                + (keeps ? "precompile-renewed " + renewed + " " + renewed * 7000L + " " + (renewed > 0 ? 21500 : 0) + "\n" : "") + "precompile-manifest 104400 104400 0\n";
        };
        Precompile.RunProbe = (on,total) => {
            runs.Add(total);
            shell.Dispatcher.Invoke(new Action(delegate {
                var s = shell.ShadersOf(g);
                during.Add(g.shaders + " " + (g.staleBy ?? "kept") + " " + g.renewed + " " + s.Phase + (s.Offers(ShaderAct.Play) ? " Play" : "") + (s.Offers(ShaderAct.PlayNow) ? " PlayNow" : ""));
                if (meanwhile != null) { var act = meanwhile; meanwhile = null; act(); }
            }));
            if (crashes) throw new Problem("warmupFailed");
            if (shell.warmSkip) { renewed = Math.Max(0,renewed - 20); return new WarmupProgress { Done = 20, Total = total, Skipped = true }; }
            renewed = others = 0; if (total > essential + 1000 || shell.warmFull) rest = 0;
            return new WarmupProgress { Done = total, Total = total };
        };
        Action<bool,string> open = (ahead,level) => {
            var p = new Preferences { onboarded = true, console = console, language = "en", prepLevel = level, preload = ahead, data = Path.Combine(root,"data"), cache = cache };
            shell = new Shell(home,p,false) { commitAccepted = true };
            g = shell.AddGame(PrepTitle(root,"title-renewed-" + console + "-" + titles++));
            g.shaders = "ready"; g.essentialTotal = g.pipelines = g.prepared = essential; g.fullChecked = true; g.shaderCache = shell.CacheKey; g.shaderBuild = "engine-a";
            g.fullWanted = level != "essential";
            runs.Clear(); during.Clear(); checks = 0; counted = keeps = true; crashes = false; play = null; renewed = 60; others = 4; rest = 0;
        };
        Action settle = () => {
            var until = DateTime.UtcNow.AddMilliseconds(300);
            Pump(() => shell.warmGame == null && DateTime.UtcNow > until,30000);
            need(shell.warmGame == null,console + ": the preparation goes on");
        };
        Action begin = () => { shell.ResumeBackground(); settle(); };
        Func<string> state = () => g.shaders + ", " + g.renewed + " to make again, cause " + (g.staleBy ?? "none") + ", made by " + (g.shaderBuild ?? "none") + ", " + checks + " counts, runs " + String.Join(" ",runs) + ", during " + String.Join(" / ",during)
            + ", phase " + shell.ShadersOf(g).Phase + ", title " + (shell.outdatedTitle ?? "none") + ", toasts: " + String.Join(" | ",LogicalTexts(shell.toastHost));
        Func<bool> silent = () => g.shaders == "ready" && g.prepared == essential && g.staleBy == null && shell.toastHost.Children.Count == 0 && shell.outdatedTitle == null && !shell.prepFailures.ContainsKey(g);
        Func<bool> done = () => g.shaders == "ready" && g.renewed == 0 && g.shaderBuild == shell.BuildId && g.staleBy == null && !shell.RenewedDue(g);
        try {
            NoWindowsNotice = true;
            Environment.SetEnvironmentVariable(RenewedShaders.Switch,"1");
            File.WriteAllText(file,"a stand-in list");

            open(true,"essential");
            need(shell.RenewedDue(g) && shell.BuildId != "engine-a",console + ": nothing due after another engine");
            string drivers = Directory.CreateDirectory(Path.Combine(root,"renewed-driver-" + console)).FullName;
            shell.prefs.driverCacheFiles = new List<string>{ "00000000000000d1.nvph" };
            File.WriteAllBytes(Path.Combine(drivers,"00000000000000d1.nvph"),new byte[4096]);
            begin();
            need(done() && silent() && checks == 2 && runs.SequenceEqual(new[]{ 64 }) && during[0] == "ready kept 60 Preparing Play",console + ", 60 renewed: " + state());
            need(g.prepLast == null && shell.prefs.essentialRate == 0,console + ": the few made again taken for this PC's pace");
            need(shell.DriverCacheNewKey(drivers).Count == 0 && File.Exists(Path.Combine(drivers,"00000000000000d1.nvph")),console + ": the driver's cache emptied for a few shaders");
            begin();
            need(checks == 2 && runs.Count == 1,console + ", once done: " + state());

            open(true,"essential"); renewed = others = 0;
            begin(); need(done() && silent() && checks == 1 && runs.Count == 0,console + ", none renewed: " + state());
            begin(); need(checks == 1,console + ", none renewed, counted again: " + state());
            open(true,"essential"); renewed = 0;
            begin(); need(done() && silent() && checks == 1 && runs.Count == 0,console + ", none renewed, a few others left: " + state());

            open(true,"essential"); keeps = false; renewed = 0; others = essential;
            begin();
            need(done() && runs.SequenceEqual(new[]{ essential }) && during[0].StartsWith("needed engine 0 Preparing",StringComparison.Ordinal) && shell.outdatedTitle == shell.T("engineUpdatedTitle"),console + ", an engine that keeps nothing: " + state());
            open(true,"essential"); others = 3000;
            begin();
            need(done() && runs.SequenceEqual(new[]{ 3060 }) && during[0].StartsWith("needed engine",StringComparison.Ordinal),console + ", many others missing: " + state());
            open(true,"essential"); others = 3000; g.prepMissing = 3000; g.prepAt = 10; g.worldAt = 20;
            begin();
            need(done() && silent() && runs.SequenceEqual(new[]{ 3060 }) && during[0] == "ready kept 60 Preparing Play" && !g.WorldSincePrep,console + ", the world reached since: " + state());

            foreach (string value in new[]{ null, "0", "yes" }) {
                open(true,"essential"); Environment.SetEnvironmentVariable(RenewedShaders.Switch,value);
                begin(); need(silent() && checks == 0 && runs.Count == 0 && g.shaderBuild == "engine-a",console + ", " + RenewedShaders.Switch + "=" + (value ?? "nothing") + ": " + state());
                Environment.SetEnvironmentVariable(RenewedShaders.Switch,"1");
            }
            open(true,"essential"); File.Delete(file);
            begin(); need(silent() && checks == 0 && runs.Count == 0,console + ", a package without the list: " + state());
            File.WriteAllText(file,"a stand-in list");

            foreach (bool all in new[]{ true, false }) {
                open(!all,"essential"); if (!all) g.preload = false;
                begin();
                need(silent() && checks == 1 && runs.Count == 0 && g.renewed == 60 && shell.ShadersOf(g).Phase == ShaderPhase.Renewed && !shell.RenewedDue(g),console + ", the preparation turned off" + (all ? "" : " for the game") + ": " + state());
                shell.DoShaders(g,ShaderAct.Prepare); settle();
                need(done() && runs.SequenceEqual(new[]{ 64 }) && LogicalTexts(shell.toastHost).Contains(shell.T("warmupDone")),console + ", prepared by hand: " + state());
            }

            open(true,"essential"); meanwhile = delegate { shell.Launch(g); };
            shell.ResumeBackground(); Pump(() => play != null,30000);
            need(play != null && g.shaders == "ready" && g.renewed == 44 && g.staleBy == null,console + ", Play while they are made: " + (play == null ? "not started, " : "") + state());

            open(true,"essential"); meanwhile = delegate { shell.DoShaders(g,ShaderAct.Pause); };
            begin(); begin();
            need(g.shaders == "ready" && g.renewed == 44 && runs.Count == 1 && shell.ShadersOf(g).Phase == ShaderPhase.Paused && shell.ShadersOf(g).Offers(ShaderAct.Play),console + ", paused: " + state());
            shell.DoShaders(g,ShaderAct.Resume); settle();
            need(done() && runs.SequenceEqual(new[]{ 64, 44 }),console + ", resumed: " + state());

            open(true,"essential"); meanwhile = delegate { shell.DoShaders(g,ShaderAct.Cancel); };
            begin(); begin();
            need(silent() && g.renewed == 44 && runs.Count == 1 && shell.bgHeld.Contains(g) && shell.ShadersOf(g).Phase == ShaderPhase.Renewed,console + ", cancelled: " + state());

            open(true,"essential"); counted = false;
            begin(); begin();
            need(silent() && checks == 1 && runs.Count == 0 && g.renewed == 0 && g.shaderBuild == "engine-a",console + ", the count failed: " + state());

            open(true,"essential"); crashes = true;
            begin(); begin();
            need(g.shaders == "ready" && g.renewed == 60 && runs.SequenceEqual(new[]{ 64, 64 }) && shell.ShadersOf(g).Phase == ShaderPhase.Stopped && shell.ShadersOf(g).Offers(ShaderAct.Play) && WarmRetry.Blocked(g,false,Product.Version),
                console + ", the engine ended twice: " + state());

            open(true,"complete");
            shell.DoShaders(g,ShaderAct.PrepareThenPlay); Pump(() => play != null,30000); settle();
            need(play == null && !shell.ShadersOf(g).Offers(ShaderAct.PrepareThenPlay) && runs.Count == 0,console + ", all made and nothing counted yet: prepared before the game: " + state());
            begin(); need(done() && runs.SequenceEqual(new[]{ 64 }),console + ", at the level Complete: " + state());
            open(true,"complete"); g.shaderBuild = shell.BuildId; g.renewed = 60; g.renewedWork = 420000; g.renewedLongest = 21500;
            shell.DoShaders(g,ShaderAct.PrepareThenPlay); Pump(() => play != null,30000);
            need(play != null && runs.SequenceEqual(new[]{ 64 }) && g.renewed == 0,console + ", prepared, then played: " + state());
            open(true,"complete"); g.fullLeft = rest = 3000;
            begin();
            need(done() && AllMade(g) && runs.SequenceEqual(new[]{ 64, 3000 }),console + ", the rest after them: " + state());

            open(true,"essential");
            string log = Path.Combine(home,"precompile.log");
            File.WriteAllText(log,"precompile done=72 total=72 failed=0");
            shell.Preloaded(g,DateTime.UtcNow.AddMinutes(-1));
            need(shell.RenewedDue(g),console + ": a game played before the count, the count forgotten");
            Environment.SetEnvironmentVariable(RenewedShaders.Switch,null);
            shell.Preloaded(g,DateTime.UtcNow.AddMinutes(-1));
            need(g.shaderBuild == shell.BuildId,console + ": switched off, a game played no longer notes its engine");
            Environment.SetEnvironmentVariable(RenewedShaders.Switch,"1");
            File.Delete(log);

            foreach (bool cut in new[]{ false, true }) {
                open(true,"essential");
                if (cut) meanwhile = delegate { shell.warmSkip = true; };
                var stdout = Console.Out; var said = new StringWriter();
                int code;
                try {
                    Cli.AsJson = true; Console.SetOut(said);
                    var run = shell.CliPrepare(new Cli.Request { Command = "prepare", Game = "1", Level = "essential", Console = console });
                    Pump(() => run.IsCompleted && shell.warmGame == null,30000);
                    code = run.Result;
                } finally { Console.SetOut(stdout); Cli.AsJson = json; }
                var result = said.ToString().Split(new[]{'\r','\n'},StringSplitOptions.RemoveEmptyEntries).Where(line => line.StartsWith("{",StringComparison.Ordinal))
                    .Select(line => Files.Json.Deserialize<Dictionary<string,object>>(line)).Last(d => (d["event"] as string) == "result");
                need(runs.SequenceEqual(new[]{ 64 }) && code == (cut ? Cli.Interrupted : Cli.Ok) && (result["status"] as string) == (cut ? "paused" : "done") && result.ContainsKey("renewed_left") == cut
                    && (!cut || Convert.ToInt32(result["renewed_left"]) == 44) && g.renewed == (cut ? 44 : 0),console + ", the command line" + (cut ? ", cut short" : "") + " (" + code + "): " + state() + ": " + said);
            }
        } finally {
            LaunchProbe = null; EngineRunningProbe = null; EnginePidsProbe = null; NoWindowsNotice = quiet; Cli.AsJson = json;
            Precompile.ReadProbe = null; Precompile.CountProbe = null; Precompile.RunProbe = null;
            File.Delete(file);
        }
    }
    static bool AllMade(GameEntry g) { return g.fullChecked && g.fullLeft == 0 && ShaderState.CompleteDone(g); }
}
}
