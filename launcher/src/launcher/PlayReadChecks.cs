// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Threading;

namespace Coroq {
internal sealed partial class Shell {
    internal static void PlayReadChecks(string root,string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("playRead: " + what); };
        UiContext();
        const string scope = "COROQ_PRECOMPILE_SCOPE", skip = "COROQ_SKIP_PRELOAD";
        const int essential = 5000;
        string manifests = Path.Combine(Engine.Folder,"manifest"); Directory.CreateDirectory(manifests);
        File.WriteAllText(Path.Combine(manifests,"pipelines-series-s.cqm"),"a stand-in manifest");
        string title = Directory.CreateDirectory(Path.Combine(root,"title-read")).FullName;
        File.WriteAllText(Path.Combine(title,"MicrosoftGame.config"),"<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(Path.Combine(title,"title.exe"),"a stand-in, not a title");
        var saved = new[]{scope,skip,Precompile.NeededVariable,Precompile.MeasuredVariable}.ToDictionary(key => key,key => Environment.GetEnvironmentVariable(key));
        bool still = Motion.Still, quiet = NoWindowsNotice, held = false;
        int readExit = 0;
        var steps = new List<string>();
        var reading = new ManualResetEventSlim(false); var go = new ManualResetEventSlim(false);
        ProcessStartInfo play = null;
        LaunchProbe = start => play = start;
        Precompile.ReadProbe = (console,report) => {
            bool waits; int exit;
            lock (steps) { steps.Add("read"); waits = held; exit = readExit; }
            report.Report(26000);
            if (!waits) return exit;
            reading.Set();
            if (!go.Wait(30000)) throw new TimeoutException("playRead: the reading was never let go");
            return exit;
        };
        Precompile.CheckProbe = (console,level) => { lock (steps) steps.Add("check"); return essential; };
        Precompile.ScopeProbe = console => essential;
        Precompile.RunProbe = (console,total) => { lock (steps) steps.Add("run"); return new WarmupProgress { Total = total, Done = total, Listed = essential }; };
        BackgroundProbe = delegate {};
        EngineRunningProbe = () => false;
        EnginePidsProbe = () => new int[0];
        try {
            foreach (var key in saved.Keys) Environment.SetEnvironmentVariable(key,null);
            Motion.Still = true; NoWindowsNotice = true;
            var p = new Preferences { onboarded = true, console = "series-s", language = "en", prepLevel = "essential", data = Path.Combine(root,"data"), cache = Path.Combine(root,"cache") };
            var shell = new Shell(home,p,false);
            shell.commitAccepted = true;
            var g = shell.AddGame(Path.Combine(title,"title.exe"));
            g.console = "series-s"; g.preload = true; g.shaders = "needed"; g.prepared = 0; g.pipelines = essential;
            Action<string,Action,Action> run = (name,begin,during) => {
                lock (steps) { steps.Clear(); held = during != null; }
                play = null; reading.Reset(); go.Reset(); g.autoPrepare = false;
                begin();
                if (during != null) {
                    Pump(() => reading.IsSet,30000);
                    need(reading.IsSet && play == null,name + ": the game started before its shaders were read");
                    during(); go.Set();
                }
                Pump(() => shell.warmGame == null,30000);
                need(shell.warmGame == null,name + ": the reading never ended");
            };
            Action now = () => shell.Launch(g,true);
            Action<string,bool,int> started = (name,needed,read) => {
                var env = play == null ? null : play.EnvironmentVariables;
                need(env != null && env[scope] == (needed ? "needed" : null) && env[skip] == (needed ? null : "1"),name + ": the game's start");
                lock (steps) need(steps.Count == read && steps.All(s => s == "read"),name + ": " + String.Join(", ",steps));
                need(!shell.bgHeld.Contains(g) && !shell.prepFailures.ContainsKey(g) && shell.warmThenPlay == null && g.autoPrepare == needed,name + ": what is left to make after the game");
                shell.warmQueue.Clear(); shell.launchAfterWarm = null;
            };

            need(shell.ReadsFirst(g,false),"a blank cache: its shaders are not read first");
            run("off",now,null); started("off",false,0);

            Environment.SetEnvironmentVariable(Precompile.NeededVariable,"1");
            run("first",now,() => {
                var s = shell.ShadersOf(g);
                need(s.Step == ShaderStep.Reading && s.ThenPlay && s.Offers(ShaderAct.PlayNow) && s.Offers(ShaderAct.Pause),"first: the pane while the shaders are read");
                need(s.UntilPlay.Known && s.UntilPlay.High < shell.ShaderTimeFor(g,false,"fast").High,"first: the time until the game is the whole preparation's");
                p.prepLevel = null;
                need(Math.Round(shell.ShadersOf(g).UntilPlay.High) == Math.Round(s.UntilPlay.High),"first, Complete by default: the time until the game counts the rest");
                p.prepLevel = "essential";
                need(shell.FaceOf(g).Sub == shell.T("playStartsIn",shell.ShaderTimeBrief(s.UntilPlay)),"first: the button says " + shell.FaceOf(g).Sub);
            });
            started("first",true,1);
            run("again",now,null); started("again",true,0);

            shell.readForPlay.Clear(); readExit = 9;
            run("failed",now,null); started("failed",true,1);
            readExit = 0;

            shell.readForPlay.Clear();
            run("at once",now,() => { now(); need(shell.warmSkip && shell.launchAfterWarm == g,"at once: a second click still waits"); });
            started("at once",true,1);

            shell.readForPlay.Clear();
            run("joined",() => shell.DoShaders(g,ShaderAct.PrepareThenPlay),() => {
                shell.DoShaders(g,ShaderAct.PlayNow);
                need(!shell.warmSkip && shell.ReadsForPlay(g),"joined: the reading under way is thrown away");
            });
            started("joined",true,1);

            shell.readForPlay.Clear();
            run("paused",now,() => shell.DoShaders(g,ShaderAct.Pause));
            need(play == null && g.prepPaused && shell.warmThenPlay == null,"paused: the game starts all the same");
            g.prepPaused = false; shell.bgHeld.Clear();

            string recipes = Directory.CreateDirectory(Path.Combine(Engine.CacheFor(p.ActiveCache,"series-s"),"pipelines","series-s")).FullName;
            File.WriteAllText(Path.Combine(recipes,Engine.PipelinesFile),"VICPSOS1 with records");
            shell.readForPlay.Clear();
            run("known",now,null); started("known",true,0);

            need(!Precompile.NeededFor(true) && Precompile.NeededFor(false),"a run that measures reads first");
            Environment.SetEnvironmentVariable(Precompile.MeasuredVariable,"1");
            need(Precompile.NeededFor(true),"a run that measures Play now does not read first");
        } finally {
            foreach (var pair in saved) Environment.SetEnvironmentVariable(pair.Key,pair.Value);
            LaunchProbe = null; BackgroundProbe = null; EngineRunningProbe = null; EnginePidsProbe = null;
            Precompile.ReadProbe = null; Precompile.CheckProbe = null; Precompile.ScopeProbe = null; Precompile.RunProbe = null;
            Motion.Still = still; NoWindowsNotice = quiet;
        }
        Console.WriteLine("playRead: Play now at the very first start reads the game's shaders, then starts with the most useful ones to make; a second click, a pause and a failed reading");
    }
}
}
