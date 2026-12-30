// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal static void PrepareWaitChecks(string root,string home) {
        System.Windows.Media.RenderOptions.ProcessRenderMode = System.Windows.Interop.RenderMode.SoftwareOnly;
        UiContext();
        Action<bool,string> need = (ok,why) => { if (!ok) throw new InvalidOperationException("prepareWait: " + why); };
        const int essential = 11144, rest = 93185;
        var saved = new[]{"COROQ_PRECOMPILE_SCOPE","COROQ_SKIP_PRELOAD","COROQ_PIPELINE_PRECOMPILE",Precompile.PlayScopeVariable,Precompile.NeededVariable}
            .ToDictionary(key => key,key => Environment.GetEnvironmentVariable(key));
        bool quiet = NoWindowsNotice;
        int made = 0, processors = 0, folder = 0, plays = 0;
        Shell shell = null;
        Action during = null;
        LaunchProbe = start => plays++; EngineRunningProbe = () => false; EnginePidsProbe = () => new int[0];
        ProcessorsProbe = () => processors;
        Precompile.ReadProbe = (console,progress) => 0;
        Precompile.ScopeProbe = console => essential;
        Precompile.CheckProbe = (console,level) => level == "essential" ? Math.Max(0,essential - made) : Math.Max(0,essential + rest - made);
        Precompile.RunProbe = (console,total) => {
            shell.Dispatcher.Invoke(new Action(delegate { if (during != null) during(); }));
            made += total;
            return new WarmupProgress { Done = total, Total = total };
        };
        Func<int,string,double,GameEntry> open = (cores,level,rate) => {
            string dir = Directory.CreateDirectory(Path.Combine(root,"title-" + folder)).FullName, own = Directory.CreateDirectory(Path.Combine(home,"own-" + folder)).FullName, kept = Path.Combine(root,"kept-" + folder++);
            File.WriteAllText(Path.Combine(dir,"MicrosoftGame.config"),"<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
            File.WriteAllText(Path.Combine(dir,"title.exe"),"stand-in");
            processors = 2 * cores; made = plays = 0; during = null;
            shell = new Shell(own,new Preferences { onboarded = true, console = "series-s", language = "en", prepLevel = level, prepRate = rate,
                data = Path.Combine(kept,"data"), cache = Path.Combine(kept,"cache") },false) { commitAccepted = true };
            return shell.AddGame(Path.Combine(dir,"title.exe"));
        };
        Action<string> settle = what => {
            Pump(() => plays > 0 || (shell.warmGame == null && shell.warmThenPlay == null),30000);
            need(plays == 1,what + ": the game started " + plays + " times");
        };
        try {
            foreach (var key in saved.Keys) Environment.SetEnvironmentVariable(key,null);
            NoWindowsNotice = true;
            foreach (var x in new[]{ Tuple.Create(6,18), Tuple.Create(8,13), Tuple.Create(16,7) }) foreach (string level in new[]{ null, "complete", "essential" }) {
                string what = x.Item1 + " cores, " + (level ?? "no level chosen");
                bool all = level == "complete" || (level == null && x.Item1 == 16);
                var g = open(x.Item1,level,0);
                int minutes = Minutes(shell.RestTime(g).High);
                need(minutes == x.Item2,what + ": the rest said to take up to " + minutes + " min");
                var entry = shell.PlayMenu(g,false).Single(e => e.Label == shell.T("prepareThenPlay"));
                need(entry.Line == shell.T(all ? "prepareThenPlayComplete" : "prepareThenPlayEssential"),what + ": the line under the button is " + entry.Line);

                string first = shell.ShaderTimeText(shell.ShaderTimeFor(g,false,shell.prefs.warmMode)), whole = shell.ShaderTimeText(shell.ShaderTimeFor(g,true,shell.prefs.warmMode));
                need(shell.GateText(g) == (all ? shell.T("gateBodyTwo",whole,first) : shell.T("gateBodyTime",first)),what + ": the question says " + shell.GateText(g));
                Environment.SetEnvironmentVariable(Precompile.NeededVariable,"1");
                need(shell.GateText(g).EndsWith(shell.T("gateAllTwo",whole,first),StringComparison.Ordinal),what + ", the most useful ones first: the question says " + shell.GateText(g));
                Environment.SetEnvironmentVariable(Precompile.NeededVariable,null);

                int runs = 0;
                during = delegate {
                    var s = shell.ShadersOf(g);
                    if (runs++ == 0) {
                        need(s.ThenPlay && !s.Complete && s.Left.Known && Math.Round(s.UntilPlay.High - s.Left.High) == Math.Round(all ? shell.RestTime(g).High : 0),
                            what + ": the game said to start in " + s.UntilPlay.High + " s, with " + s.Left.High + " s of the essential part left");
                        shell.prefs.prepRate = all ? 1 : 10000;
                        need(shell.RestWaited(g) == (level == "complete" || level == null && !all),what + ": the next choice does not follow the new measure");
                        s = shell.ShadersOf(g);
                        need(Math.Round(s.UntilPlay.High - s.Left.High) == Math.Round(all ? shell.RestTime(g).High : 0),what + ": a new measure changes what is waited for");
                    } else need(all && s.Complete && s.ThenPlay && made == essential,what + ": the rest made before the game");
                };
                shell.DoShaders(g,ShaderAct.PrepareThenPlay);
                settle(what);
                need(made == (all ? essential + rest : essential) && runs == (all ? 2 : 1),what + ": the game started with " + made + " shaders made");
                need(g.shaders == "ready" && CompleteDue(g) == (level == null && !all) && !g.prepPaused && !shell.bgHeld.Contains(g),what + ": the rest is " + (CompleteDue(g) ? "" : "not ") + "due after the game");
                during = null;
                need(shell.GoOnPreparing() == CompleteDue(g),what + ": after the game");
                Pump(() => shell.warmGame == null,30000);
                need(plays == 1 && made == (level == "essential" ? essential : essential + rest),what + ": after the game, " + made + " shaders made, " + plays + " games started");
            }

            foreach (var x in new[]{ Tuple.Create(6,300.0,true), Tuple.Create(16,1200.0,false), Tuple.Create(8,599.0,true), Tuple.Create(8,601.0,false) }) {
                var g = open(x.Item1,null,ShaderPace.RestOf(null) / x.Item2);
                need(shell.RestTime(g).Measured && shell.RestWaited(g) == x.Item3,x.Item1 + " cores, the rest measured at " + shell.RestTime(g).High + " s: " + (x.Item3 ? "not " : "") + "waited for");
            }

            var ready = open(6,null,0);
            ready.shaders = "ready"; ready.essentialTotal = ready.pipelines = ready.prepared = essential; made = essential; ready.fullWanted = true; ready.fullChecked = true; ready.fullLeft = rest;
            ready.shaderCache = shell.CacheKey; ready.shaderBuild = shell.BuildId;
            ready.renewed = 60;
            need(!shell.RestWaited(ready),"60 shaders an update makes again: the rest waited for with them");
            ready.renewed = 0;
            need(shell.RestWaited(ready) && shell.PlayMenu(ready,false).Single(e => e.Label == shell.T("prepareThenPlay")).Line == shell.T("prepareThenPlayComplete"),"the essential part ready: the button has only the rest to wait for");
            shell.DoShaders(ready,ShaderAct.PrepareThenPlay); settle("the essential part ready");
            need(made == essential + rest,"the essential part ready: the game started with " + made + " shaders made");

            open(6,null,0);
            Func<string,PickButton> choice = name => LogicalAll<PickButton>(shell.stage).Single(b => System.Windows.Automation.AutomationProperties.GetName(b).StartsWith(shell.T(name),StringComparison.Ordinal)
                || b.Content as string == shell.T(name));
            foreach (string where in new[]{ "settings", "setup" }) {
                shell.prefs.prepLevel = null;
                shell.page = where;
                if (where == "settings") shell.section = "storage"; else shell.setupStep = SetupIndex("shaders");
                shell.RenderPage(false);
                var picked = choice("levelComplete");
                need(picked.IsChecked == true && shell.prefs.prepLevel == null,where + ": Complete shown without a choice");
                picked.Press();
                need(shell.prefs.prepLevel == "complete" && shell.RestWaited(shell.prefs.library[0]),where + ": Complete clicked while it was already the one shown: " + (shell.prefs.prepLevel ?? "not kept"));
            }
            shell.prefs.prepLevel = null; shell.SetPrepLevel(true);
            need(shell.prefs.prepLevel == "complete","Complete asked again");
            Console.WriteLine("prepareWait: on 6 and 8 cores Prepare, then play waits for the essential part and the rest comes after the game, on 16 it waits for both; a level chosen by the player is kept; decided once, and said the same everywhere");
        } finally {
            foreach (var pair in saved) Environment.SetEnvironmentVariable(pair.Key,pair.Value);
            LaunchProbe = null; EngineRunningProbe = null; EnginePidsProbe = null; ProcessorsProbe = null;
            Precompile.ReadProbe = null; Precompile.ScopeProbe = null; Precompile.CheckProbe = null; Precompile.RunProbe = null;
            NoWindowsNotice = quiet;
        }
    }
}
}
