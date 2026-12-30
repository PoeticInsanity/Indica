// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Threading;

namespace Coroq {
internal sealed partial class Shell {
    internal static void WarmPauseChecks(string root,string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("warmPause: " + what); };
        UiContext();
        string manifests = Path.Combine(Engine.Folder,"manifest"); Directory.CreateDirectory(manifests);
        File.WriteAllText(Path.Combine(manifests,"pipelines-series-s.cqm"),"a stand-in manifest");
        string title = Path.Combine(root,"title-pause"); Directory.CreateDirectory(title);
        File.WriteAllText(Path.Combine(title,"MicrosoftGame.config"),"<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(Path.Combine(title,"title.exe"),"a stand-in, not a title");

        const int essential = 5000, madeBeforePause = 1200;
        int made = 0;
        var steps = new List<string>();
        string waitAt = null, at = null;
        var go = new ManualResetEventSlim(false);
        Action<string> step = name => {
            bool hold;
            lock (steps) { steps.Add(name); hold = waitAt == name; if (hold) { go.Reset(); at = name; } }
            if (!hold) return;
            bool released = go.Wait(30000);
            lock (steps) at = null;
            if (!released) throw new TimeoutException("warmPause: the window never let the " + name + " go");
        };
        Precompile.ReadProbe = (console,report) => { report.Report(26000); step("read"); return 9; };
        Precompile.CheckProbe = (console,scope) => { step("check"); return Math.Max(0,essential - made); };
        Precompile.ScopeProbe = console => essential;
        Precompile.RunProbe = (console,total) => {
            step("run");
            bool paused = Volatile.Read(ref pausedByButton);
            int done = paused ? madeBeforePause : total;
            made += done;
            return new WarmupProgress { Total = total, Done = done, Listed = essential, Skipped = paused };
        };
        var started = new List<GameEntry>();
        BackgroundProbe = x => started.Add(x);
        EngineRunningProbe = () => false;
        EnginePidsProbe = () => new int[0];
        bool still = Motion.Still, quiet = NoWindowsNotice;
        try {
            Motion.Still = true; NoWindowsNotice = true;
            var p = new Preferences { onboarded = true, language = "en", data = Path.Combine(root,"data"), cache = Path.Combine(root,"cache") };
            var shell = new Shell(home,p,false);
            var g = shell.AddGame(Path.Combine(title,"title.exe"));
            g.preload = true; g.autoPrepare = true; g.shaders = "needed"; g.prepared = 0; g.pipelines = essential;
            Action<Func<bool>,string> pump = (over,what) => {
                var until = DateTime.UtcNow.AddSeconds(60);
                while (!over() && started.Count == 0) {
                    if (DateTime.UtcNow > until) throw new TimeoutException("warmPause: " + what);
                    var frame = new DispatcherFrame();
                    Dispatcher.CurrentDispatcher.BeginInvoke(DispatcherPriority.Background,new Action(delegate { frame.Continue = false; }));
                    Dispatcher.PushFrame(frame);
                    if (!over()) Thread.Sleep(15);
                }
            };
            Func<string> engineAt = () => { lock (steps) return at; };
            Func<List<string>> seen = () => { lock (steps) return new List<string>(steps); };
            Action<string,Action,bool,Action> run = (name,begin,pause,look) => {
                lock (steps) { steps.Clear(); waitAt = name; }
                pausedByButton = false;
                begin();
                pump(() => engineAt() == name,"the run never came to its " + name);
                need(started.Count == 0,name + ": a background preparation started during the player's run");
                need(shell.ShadersOf(g).Offers(ShaderAct.Pause) && LogicalAll<Button>(shell.ShaderPane(g)).Any(b => NameOf(b) == shell.T("pause") && b.IsEnabled),name + ": no Pause while it works");
                if (look != null) look();
                if (pause) {
                    pausedByButton = true;
                    var button = LogicalAll<Button>(shell.ShaderPane(g)).First(b => NameOf(b) == shell.T("pause"));
                    button.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
                    var now = shell.ShadersOf(g);
                    need(shell.warmSkip && now.Stopping && !now.Offers(ShaderAct.Pause),name + ": Pause did nothing");
                    need(shell.PaneMade(now) == shell.T("shaderPaneSaving"),name + ": the pane does not say it stops: " + shell.PaneMade(now));
                }
                lock (steps) waitAt = null;
                go.Set();
                pump(() => shell.warmGame == null,"the run never ended after its " + name);
            };
            Action<string,string[]> pausedAt = (name,expected) => {
                var did = seen();
                need(did.SequenceEqual(expected),name + ": the engine's steps after the pause: " + String.Join(", ",did));
                need(started.Count == 0 && shell.warmGame == null,name + ": taken up again by itself at once (" + started.Count + " background run)");
                need(!shell.ResumeBackground() && started.Count == 0,name + ": taken up again by the background preparation");
                need(shell.bgHeld.Contains(g) && g.shaders != "ready",name + ": not left for the player");
            };

            g.console = "series-s";
            need(shell.ReadsFirst(g,false),"Series S on a blank cache does not read first");
            run("read",() => shell.RunWarmup(g),true,() => need(shell.ShadersOf(g).Step == ShaderStep.Reading,"read: wrong phase"));
            pausedAt("read",new[]{ "read" });
            need(made == 0,"read: something compiled");
            string part = Directory.CreateDirectory(Path.Combine(Engine.CacheFor(p.ActiveCache,"series-s"),"pipelines","series-s")).FullName;
            File.WriteAllText(Path.Combine(part,Engine.PipelinesFile),"VICPSOS1 with a part of the records");
            need(shell.ReadsFirst(g,false) && Preferences.Load(home).library[0].ReadCut,"read: cut by the pause, what it left passes for the whole");

            string read = Directory.CreateDirectory(Path.Combine(Engine.CacheFor(p.ActiveCache,"series-x"),"pipelines","series-x")).FullName;
            File.WriteAllText(Path.Combine(read,Engine.PipelinesFile),"VICPSOS1 with records");
            g.console = "series-x"; g.readCutAt = 0; shell.bgHeld.Clear();
            need(!shell.ReadsFirst(g,false),"Series X reads first");
            run("check",() => shell.RunWarmup(g),true,() => need(shell.ShadersOf(g).Step == ShaderStep.Counting,"check: wrong phase"));
            pausedAt("check",new[]{ "check" });
            need(made == 0,"check: the compiling ran after the pause");

            shell.bgHeld.Clear();
            run("run",() => shell.RunWarmup(g),true,() => need(shell.ShadersOf(g).Step == ShaderStep.Compiling,"run: wrong phase"));
            pausedAt("run",new[]{ "check", "run" });
            need(made == madeBeforePause && g.prepared == madeBeforePause && g.shaders == "needed","run: what was made not kept (" + g.prepared + ")");

            need(shell.ShadersOf(g).Phase == ShaderPhase.Paused && shell.ShadersOf(g).Main == ShaderAct.Resume && shell.FaceOf(g).Label == shell.T("resume"),"the paused game's Play does not say Resume");
            double from = ShaderPace.SpentAt((double)madeBeforePause / essential);
            run("run",() => shell.RunWarmup(g),false,() => {
                var now = shell.ShadersOf(g);
                need(now.Percent.HasValue && Math.Abs(now.Percent.Value - from) < 1e-9,"resumed: the bar at " + now.Percent + ", not at what was made (" + from + ")");
                need(shell.PaneMade(now) == shell.T("shaderPanePart",shell.Grouped(madeBeforePause),shell.Grouped(essential)),"resumed: the count " + shell.PaneMade(now));
            });
            var last = seen();
            need(last.SequenceEqual(new[]{ "check", "run", "check" }),"resumed: the engine's steps " + String.Join(", ",last));
            need(made == essential && g.shaders == "ready" && !g.autoPrepare && started.Count == 0,"resumed: not to its end (" + made + ", " + g.shaders + ")");

            bool closed = false; shell.Closed += delegate { closed = true; };
            Action<Action> after = look => {
                made = 0; g.shaders = "needed"; g.prepared = 0; g.autoPrepare = g.prepPaused = false; shell.bgHeld.Clear();
                shell.autoWarm = g;
                run("run",() => shell.RunWarmup(g),false,() => {
                    shell.Close(); pausedByButton = true;
                    need(!closed && shell.warmSkip,"closed after a game: the preparation is not asked to stop first");
                    if (look != null) look();
                });
            };
            after(() => {
                shell.GiveWay(g,true,null);
                need(!shell.closeAfterWarmup,"closed, then Play: the launcher still means to close, after the game");
                shell.launchAfterWarm = null;
            });
            need(!closed && started.Count == 0,"closed, then Play: the launcher closes");
            after(() => { shell.working = true; });
            shell.working = false;
            need(!closed && !shell.closeAfterWarmup,"a close refused during other work: the launcher would close by itself later");
            after(null);
            pump(() => closed,"closed after a game: the launcher stays open");
            need(started.Count == 0,"closed after a game: another preparation starts instead (" + started.Count + ")");
            need(g.autoPrepare && made == madeBeforePause,"closed after a game: the next start does not take up what is left (" + g.autoPrepare + ", " + made + ")");
        } finally {
            Precompile.ReadProbe = null; Precompile.CheckProbe = null; Precompile.ScopeProbe = null; Precompile.RunProbe = null;
            BackgroundProbe = null; EngineRunningProbe = null; EnginePidsProbe = null;
            Motion.Still = still; NoWindowsNotice = quiet; pausedByButton = false;
        }
        Console.WriteLine("warmPause: Pause while estimating (reading, counting, compiling) pauses there, nothing taken up by itself; Resume goes on from what was made; the launcher closed after a game closes");
    }
    static bool pausedByButton;
}
}
