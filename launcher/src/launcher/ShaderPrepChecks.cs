// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    static readonly string[] OwnOfTheGame = {"path","title","added","lastPlayed","playSeconds","console","goal","preload","ownMods","mods","scriptHooks","scriptHooksOff","prepLast","fullWanted",
        "benchFps","benchAt","benchPartial","benchFg","mfgFallback","routeFallback","fsr4Fallback","mfgTried","mfgFile","driverWork","preps"};
    static string OtherConsole(string console) { return GameEntry.Consoles.First(c => c != console); }
    static string PrepText(GameEntry g) { return Files.Json.Serialize(ShaderPrep.Of(g)); }
    static void FillPrep(GameEntry g,int seed) {
        foreach (string name in ShaderPrep.Names) {
            var field = typeof(GameEntry).GetProperty(name);
            object value = null;
            if (field.PropertyType == typeof(int)) value = seed;
            else if (field.PropertyType == typeof(long)) value = (long)seed;
            else if (field.PropertyType == typeof(bool)) value = true;
            else if (field.PropertyType == typeof(string)) value = name == "shaders" ? "ready" : name == "staleBy" ? "driver" : name + seed;
            else value = new Dictionary<string,WarmRetry> { {"r" + seed,new WarmRetry { completePending = true }} };
            field.SetValue(g,value,null);
        }
    }

    internal static void ConsolePrepChecks(string root,string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("consolePrep: " + what); };
        PrepRecordChecks(need);
        PrepSwitchOffChecks(need);
        PrepWindowChecks(root,home,need);
        PrepRunChecks(root,home,need);
        PrepBenchChecks(home,need);
        Console.WriteLine("consolePrep: each console keeps the state of its own shaders, over a restart too; a switch back finds them ready, and what is left for the console chosen is taken up;"
            + " a run under way when the console changes is kept for its own console, and the game goes on with the other; the standard benchmark looks at Series X");
    }
    static void PrepRecordChecks(Action<bool,string> need) {
        var all = typeof(GameEntry).GetProperties().Select(p => p.Name).ToList();
        need(ShaderPrep.Names.All(all.Contains) && OwnOfTheGame.All(all.Contains) && !ShaderPrep.Names.Intersect(OwnOfTheGame).Any() && ShaderPrep.Names.Count() + OwnOfTheGame.Length == all.Count,
            "a field neither the game's nor a console's: " + String.Join(", ",all.Except(OwnOfTheGame).Except(ShaderPrep.Names)));
        foreach (string first in GameEntry.Consoles) {
            string second = OtherConsole(first);
            var g = new GameEntry { path = @"C:\stand-in\title.exe", console = first };
            FillPrep(g,7);
            string there = PrepText(g);
            g.TakeConsole(second);
            need(g.console == second && g.shaders == "never" && ShaderPrep.Of(g).Blank && !g.ReadyOn(second) && g.ReadyOn(first),"the state of " + first + " shown for " + second + ": " + PrepText(g));
            FillPrep(g,9);
            string here = PrepText(g);
            g = Files.Json.Deserialize<GameEntry>(Files.Json.Serialize(g)); g.Validate();
            g.TakeConsole(first);
            need(g.console == first && PrepText(g) == there,"back to " + first + " after a restart: " + PrepText(g) + ", not " + there);
            g.On(second,delegate { need(g.console == second && PrepText(g) == here,"the state of " + second + " from " + first + ": " + PrepText(g)); g.prepared = 11; });
            need(g.console == first && PrepText(g) == there,"a line written for " + second + " changed " + first);
            bool said = false;
            try { g.On(second,delegate { throw new IOException("stand-in"); }); } catch (IOException) { said = true; }
            need(said && g.console == first && PrepText(g) == there,"a failure left the game on " + g.console);
            g.On(second,delegate { need(g.prepared == 11,"what was written for " + second + ": " + g.prepared); });

            var run = g.For(second);
            need(run != g && run.console == second && run.prepared == 11 && g.For(first) == g && g.For(null) == g,"an entry for a run on " + second);
            run.prepared = 12; run.shaders = "needed"; run.fullWanted = true;
            need(g.console == first && PrepText(g) == there && g.ReadyOn(second) && !g.fullWanted,"a run on " + second + " changed the game before its end");
            g.Keep(run); g.Keep(g);
            need(g.console == first && PrepText(g) == there && !g.ReadyOn(second) && g.fullWanted,"a run on " + second + " kept: " + g.console);

            g.Forget(second);
            need(PrepText(g) == there && (g.preps == null || !g.preps.ContainsKey(second)),"the shaders of " + second + " deleted");
            g.TakeConsole(second); g.shaders = "ready"; g.TakeConsole(first);
            g.Forget(first);
            need(ShaderPrep.Of(g).Blank && g.ReadyOn(second),"the shaders of " + first + " deleted: " + PrepText(g));

            g.preps = new Dictionary<string,ShaderPrep> { {first,new ShaderPrep { shaders = "ready" }}, {"series-z",new ShaderPrep()}, {second,new ShaderPrep { shaders = "melted" }} };
            g.Validate();
            need(g.preps == null,"records that mean nothing kept");
            g.preps = new Dictionary<string,ShaderPrep> { {second,new ShaderPrep { shaders = "ready", pipelines = 3 }} };
            g.Validate();
            need(g.preps.Count == 1 && g.ReadyOn(second),"a good record dropped");
        }
    }
    static void PrepSwitchOffChecks(Action<bool,string> need) {
        string was = Environment.GetEnvironmentVariable(ShaderPrep.Switch);
        try {
            Environment.SetEnvironmentVariable(ShaderPrep.Switch,"0");
            foreach (string first in GameEntry.Consoles) {
                string second = OtherConsole(first);
                var g = new GameEntry { console = first, shaders = "ready", pipelines = 6000, prepared = 6000, fullChecked = true };
                g.TakeConsole(second);
                need(g.console == second && g.shaders == "never" && g.prepared == 0 && g.pipelines == 6000 && g.fullChecked && g.preps == null,"switched off: not as before");
                g.BackTo(first,"ready",6000);
                need(g.console == first && g.shaders == "ready" && g.prepared == 6000 && g.For(second) == g,"switched off: undone, not as before");
            }
        } finally { Environment.SetEnvironmentVariable(ShaderPrep.Switch,was); }
    }
    static string PrepTitle(string root,string name) {
        string folder = Directory.CreateDirectory(Path.Combine(root,name)).FullName;
        File.WriteAllText(Path.Combine(folder,"MicrosoftGame.config"),"<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(Path.Combine(folder,"title.exe"),"a stand-in, not a title");
        return Path.Combine(folder,"title.exe");
    }
    static void PrepWindowChecks(string root,string home,Action<bool,string> need) {
        UiContext();
        var started = new List<GameEntry>();
        WarmProbe = x => started.Add(x); BackgroundProbe = x => started.Add(x);
        try {
            foreach (string first in GameEntry.Consoles) {
                string second = OtherConsole(first);
                var shell = ShellIn(home,new Preferences { onboarded = true, language = "en", console = first });
                var g = shell.AddGame(PrepTitle(root,"title-prep-" + first));
                Action rest = delegate { shell.warmGame = null; shell.bgWarm = null; started.Clear(); };
                g.shaders = "ready"; g.essentialTotal = g.pipelines = g.prepared = 5792; g.fullChecked = true; g.manifestTotal = g.manifestBuildable = 104000; g.shaderCache = shell.CacheKey;
                need(g.console == first && g.fullWanted && ShaderState.CompleteDone(g) && !CompleteDue(g),"the stand-in on " + first);
                shell.ChooseConsole(g,second);
                need(g.console == second && g.shaders == "never" && !ShaderState.CompleteDone(g) && ShaderState.CompleteTotal(g) == 0 && started.Count == 0,"first time on " + second + ": the shaders of " + first + " said its own");
                g.shaders = "ready"; g.essentialTotal = g.pipelines = g.prepared = 5100; g.fullChecked = true; g.fullLeft = 90000; g.manifestTotal = g.manifestBuildable = 95100; g.shaderCache = shell.CacheKey;
                shell.ChooseConsole(g,first);
                need(g.shaders == "ready" && g.prepared == 5792 && ShaderState.CompleteDone(g) && started.Count == 0,"back to " + first + ", all ready: " + PrepText(g) + ", " + started.Count + " started");
                shell.ChooseConsole(g,second);
                need(g.shaders == "ready" && g.prepared == 5100 && g.fullLeft == 90000 && CompleteDue(g) && started.Count == 1 && shell.bgWarm == g && shell.warmFull,"back to " + second + ": its rest is not taken up");
                rest();

                need(shell.Outdated(null).Count == 0 && g.ReadyOn(first),"the same engine: something to prepare again");
                g.preps[first].shaderCache = "cache-key-1";
                need(shell.Outdated(null).Count == 0 && g.shaders == "ready" && !g.ReadyOn(first),"another engine: the shaders of the other console still said ready");
                need(g.preps[first].staleBy == "engine" && !g.preps[first].fullChecked && g.preps[first].autoPrepare,"another engine: not to prepare again on the other console");
                shell.ChooseConsole(g,first);
                need(g.shaders == "needed" && started.Count == 1 && shell.bgWarm == g && !shell.warmFull,"back to " + first + " after a new engine: not taken up");
                rest();

                string titleHome = shell.TitleHome(g);
                var asked = GraphicsSettings.Load(titleHome); asked.ConsoleRequest = second; asked.Save(titleHome,"engine");
                shell.TakeAskedConsole(g);
                need(g.console == second && g.shaders == "ready" && g.prepared == 5100 && started.Count == 0 && GraphicsSettings.Load(titleHome).ConsoleRequest == null,"asked in the game: " + g.console + ", " + g.shaders);

                var pro = GraphicsPresets.BuiltIn.First(x => x.Id == GraphicsPresets.Ps5Pro);
                shell.hardware = Hardware.Sample(); shell.current = g; shell.page = "details"; shell.detailsTab = "settings";
                g.TakeConsole("series-x"); g.shaders = "ready"; string onX = PrepText(g);
                g.TakeConsole("series-s"); g.shaders = "ready"; string onS = PrepText(g);
                shell.PickPreset(g,pro);
                need(g.console == "series-x" && PrepText(g) == onX,"the preset that asks for Series X: " + g.console + ", " + PrepText(g));
                rest();
                shell.UndoPreset(g);
                need(g.console == "series-s" && PrepText(g) == onS,"the preset undone: " + g.console + ", " + PrepText(g));
                rest();
            }
        } finally { WarmProbe = null; BackgroundProbe = null; }
    }
    static void PrepRunChecks(string root,string home,Action<bool,string> need) {
        const int essential = 6000, rest = 30000;
        foreach (string console in GameEntry.Consoles) File.WriteAllText(Path.Combine(Engine.Folder,"manifest","pipelines-" + console + ".cqm"),"a stand-in manifest");
        bool quiet = NoWindowsNotice;
        ProcessStartInfo play = null;
        var made = new Dictionary<string,int>();
        var runs = new List<string>();
        Shell shell = null;
        Action during = null;
        Func<string,int> done = console => { int n; return made.TryGetValue(console,out n) ? n : 0; };
        LaunchProbe = start => play = start; EngineRunningProbe = () => false; EnginePidsProbe = () => new int[0];
        Precompile.ReadProbe = (console,progress) => 0;
        Precompile.ScopeProbe = console => essential;
        Precompile.CheckProbe = (console,level) => level == "essential" ? Math.Max(0,essential - done(console)) : Math.Max(0,essential + rest - done(console));
        Precompile.RunProbe = (console,total) => {
            bool stopped = false;
            shell.Dispatcher.Invoke(new Action(delegate {
                runs.Add(console + (shell.warmFull ? " complete" : " essential"));
                if (during != null) { var act = during; during = null; act(); }
                stopped = shell.warmSkip;
            }));
            int n = stopped ? total / 4 : total;
            made[console] = done(console) + n;
            return new WarmupProgress { Done = n, Total = total, Skipped = stopped };
        };
        try {
            NoWindowsNotice = true;
            foreach (string first in GameEntry.Consoles)
            foreach (bool thenPlay in new[]{ false, true }) {
                string second = OtherConsole(first), what = first + (thenPlay ? ", then play" : "") + ": ";
                made.Clear(); runs.Clear(); play = null;
                var p = new Preferences { onboarded = true, console = first, language = "en", prepLevel = "essential", data = Path.Combine(root,"data"), cache = Path.Combine(root,"cache") };
                shell = new Shell(home,p,false) { commitAccepted = true };
                shell.Go("library");
                var g = shell.AddGame(PrepTitle(root,"title-run-" + first + (thenPlay ? "-play" : "")));
                during = delegate {
                    shell.ChooseConsole(g,second);
                    need(shell.warmSkip && shell.warmYield && g.console == second && g.shaders == "never","the console changed while its shaders are made: the run goes on for " + first);
                };
                if (thenPlay) shell.PrepareThenPlay(g); else shell.StartWarmup(g);
                Pump(() => runs.Count > 1 && shell.warmGame == null && shell.warmQueue.Count == 0 && (!thenPlay || play != null),30000);
                need(runs.SequenceEqual(new[]{ first + " essential", second + " essential" }),what + "the runs: " + String.Join(", ",runs));
                need(g.console == second && g.shaders == "ready" && g.prepared == essential && g.pipelines == essential,what + second + " not ready: " + PrepText(g));
                g.On(first,delegate { need(g.shaders == "needed" && g.prepared == essential / 4 && g.pipelines == essential && g.shaderCache == shell.CacheKey,what + "what was made is not kept: " + PrepText(g)); });
                need(!shell.bgHeld.Contains(g) && !shell.prepFailures.ContainsKey(g),what + "held");
                need(thenPlay == (play != null) && (play == null || play.Arguments.Contains("--console " + second)),what + "the game: " + (play == null ? "not started" : play.Arguments));
                shell.ChooseConsole(g,first);
                if (!thenPlay) {
                    shell.StartWarmup(g);
                    Pump(() => runs.Count > 2 && shell.warmGame == null,30000);
                    need(runs.Count == 3 && runs[2] == first + " essential" && made[first] == essential && g.shaders == "ready" && g.prepared == essential,what + "taken up again: " + String.Join(", ",runs) + "; " + PrepText(g));
                }

                if (thenPlay) continue;
                p.prepLevel = "complete"; shell.RequestComplete(g);
                during = delegate { shell.ChooseConsole(g,second); };
                need(shell.ResumeBackground(),what + "the rest does not start");
                Pump(() => runs.Count > 4 && shell.warmGame == null && shell.warmQueue.Count == 0,30000);
                need(runs.Count == 5 && runs[3] == first + " complete" && runs[4] == second + " complete",what + "the rest: " + String.Join(", ",runs));
                need(ShaderState.CompleteDone(g) && g.console == second,what + "the rest of " + second + ": " + PrepText(g));
                g.On(first,delegate { need(g.shaders == "ready" && !ShaderState.CompleteDone(g) && g.fullLeft > 0,what + "the rest of " + first + " said made: " + PrepText(g)); });
            }

            made.Clear(); runs.Clear();
            var q = new Preferences { onboarded = true, console = "series-x", language = "en", prepLevel = "essential", data = Path.Combine(root,"data"), cache = Path.Combine(root,"cache") };
            shell = new Shell(home,q,false) { commitAccepted = true };
            var asked = shell.AddGame(PrepTitle(root,"title-run-cli"));
            var said = Console.Out;
            System.Threading.Tasks.Task<int> command;
            try {
                Console.SetOut(TextWriter.Null);
                command = shell.CliPrepare(new Cli.Request { Command = "prepare", Game = "1", Level = "essential", Console = "series-s" });
                Pump(() => command.IsCompleted && shell.warmGame == null,30000);
            } finally { Console.SetOut(said); }
            need(command.IsCompleted && command.Result == Cli.Ok && runs.SequenceEqual(new[]{ "series-s essential" }),"the command for Series S: " + String.Join(", ",runs));
            need(asked.console == "series-x" && asked.shaders == "never" && asked.ReadyOn("series-s"),"the command for Series S: Series X said " + asked.shaders);
        } finally {
            LaunchProbe = null; EngineRunningProbe = null; EnginePidsProbe = null; NoWindowsNotice = quiet;
            Precompile.ReadProbe = null; Precompile.ScopeProbe = null; Precompile.CheckProbe = null; Precompile.RunProbe = null;
        }
    }
    static void PrepBenchChecks(string home,Action<bool,string> need) {
        Motion.Still = true;
        foreach (string code in Locale.Codes) {
            var p = new Preferences { onboarded = true, language = code };
            var shell = new Shell(home,p,true);
            Demo.Fill(p);
            shell.view = new System.Windows.Size(1440,900); shell.Draw();
            int runs = 0;
            Action run = delegate { runs++; };
            var g = p.library[0];
            g.console = "series-s"; g.preps = null;
            g.shaders = "ready"; g.essentialTotal = g.pipelines = g.prepared = 5792; g.fullChecked = true; g.fullLeft = 0; g.prepPartial = false; g.prepFailed = 0; g.prepMissing = 0;
            need(shell.BenchConsole(g) == "series-s","the player's own settings: his console");
            shell.WhenPrepared(g,run,shell.BenchConsole(g));
            need(runs == 1 && shell.TopLayer == null,code + ": Series S ready, its own settings: a question");
            p.benchStandard = "gpu";
            need(shell.BenchConsole(g) == "series-x","the standard benchmark: Series X");
            shell.WhenPrepared(g,run,shell.BenchConsole(g));
            string asks = shell.T("benchPrepOther",shell.ConsoleName("series-x"));
            need(runs == 1 && shell.TopLayer != null && LogicalTexts(shell.TopLayer.Face).Any(t => t != null && t.StartsWith(asks,StringComparison.Ordinal)) && !asks.Contains("{"),code + ": Series X not ready, the standard benchmark: no question");
            need(LogicalAll<Button>(shell.TopLayer.Face).Select(b => NameOf(b)).SequenceEqual(new[]{ shell.T("cancel"), shell.T("benchPrepAnyway") }),code + ": its buttons");
            shell.CloseTop();
            g.On("series-x",delegate { g.shaders = "ready"; g.fullChecked = true; });
            shell.WhenPrepared(g,run,shell.BenchConsole(g));
            need(runs == 2 && shell.TopLayer == null && g.console == "series-s",code + ": both ready, the standard benchmark: a question");
        }
    }
}
}
