// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

namespace Coroq {
internal sealed partial class Shell {
    internal static bool PrepIncomplete(GameEntry g,GameEntry warming = null,bool essentialOnly = false) {
        return g != null && (PrepHoldsBench(g) || g.PartlyPrepared || (!essentialOnly && (g == warming || CompleteDue(g))));
    }
    internal const string AllowEssentialVariable = "COROQ_BENCH_ALLOW_ESSENTIAL";
    internal static bool AllowEssential { get { return Environment.GetEnvironmentVariable(AllowEssentialVariable) == "1"; } }
    string PrepLeftTime(GameEntry g) {
        double seconds = 0;
        bool running = g == warmGame && warmValue.Total > 0 && !warmChecking && !warmReading;
        if (PrepHoldsBench(g) || g.PartlyPrepared) {
            int left = running && !warmFull ? warmValue.Total - warmValue.Done : Math.Max(0,g.pipelines - g.prepared);
            if (left <= 0 || prefs.essentialRate <= 0) return null;
            seconds += PrepSeconds(left,true)[0];
        }
        if (CompleteDue(g)) {
            int left = running && warmFull ? warmValue.Total - warmValue.Done : g.fullLeft;
            if (left <= 0 || prefs.prepRate <= 0) return null;
            seconds += PrepSeconds(left,false)[0];
        }
        return seconds > 0 ? T("aboutTime",Duration(seconds)) : null;
    }
    string PrepLeft(GameEntry g) {
        string left = Outstanding(g);
        if (left != null) return left;
        if (g.PartlyPrepared) return T("shadersPartial");
        if (CompleteDue(g) && CompleteLine(g) != null) return CompleteLine(g);
        return T(warmGame == g ? "prepPill" : "warmupNeeded");
    }
    void FinishPrepFirst(GameEntry g) {
        if (warmGame == g) Precompile.Hurry(WorkersFor(warmFull,true));
        else if (PrepHoldsBench(g) || g.PartlyPrepared) {
            if (warmGame != null) Ahead(g); else StartWarmup(g);
        }
        else {
            StartComplete(g);
        }
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Benchmark: the preparation of " + g.Title + " finished first (" + (warmGame == g ? "under way" : g.shaders ?? "never") + ")");
        OpenShaders(g);
    }
    void KeepPrepMark(GameEntry g,string run) {
        if (!PrepIncomplete(g,warmGame)) return;
        try { BenchPrepMark.Write(RunNote.Home(run),g); }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; Diagnostics.LauncherLog(home,"Benchmark: the incomplete preparation not noted beside the run: " + e.Message); }
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Benchmark: started with the preparation incomplete (" + PrepLeft(g) + "), the run marked");
    }

    internal static void BenchPrepGateChecks(string root,string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("benchPrepGate: " + what); };
        UiContext();
        Func<GameEntry> ready = () => new GameEntry { title = "Stand-in", shaders = "ready", essentialTotal = 5792, pipelines = 5792, prepared = 5792 };
        var other = ready();
        var cases = new List<Tuple<string,GameEntry,GameEntry,bool>>();
        Action<string,Action<GameEntry>,bool,bool> row = (name,set,warming,expected) => {
            var x = ready(); set(x); cases.Add(Tuple.Create(name,x,warming ? x : other,expected));
        };
        row("never prepared",x => { x.shaders = "never"; x.prepared = 0; },false,true);
        row("to prepare (a new cache key)",x => { x.shaders = "needed"; x.prepared = 0; },false,true);
        row("waiting for world entry",x => { x.prepMissing = 3244; x.prepared = 2548; },false,!WarmRetry.Enabled);
        row("its preparation under way",x => {},true,true);
        row("Complete asked, its rest left",x => { x.fullWanted = true; x.fullLeft = 96602; x.fullChecked = true; },false,true);
        row("Complete asked, its rest not counted yet",x => { x.fullWanted = true; x.fullLeft = 0; x.fullChecked = false; },false,true);
        row("Complete asked and done",x => { x.fullWanted = true; x.fullLeft = 0; x.fullChecked = true; },false,false);
        row("Essential ready, Complete never asked",x => { x.fullLeft = 96602; x.fullChecked = true; },false,false);
        row("another game's preparation under way",x => {},false,false);
        foreach (var c in cases) need(PrepIncomplete(c.Item2,c.Item3) == c.Item4,c.Item1 + ": " + !c.Item4);
        var completeOnly = new[]{ "its preparation under way", "Complete asked, its rest left", "Complete asked, its rest not counted yet" };
        foreach (var c in cases) need(PrepIncomplete(c.Item2,c.Item3,true) == (c.Item4 && !completeOnly.Contains(c.Item1)),c.Item1 + ", Essential only: " + !c.Item4);
        need(!PrepIncomplete(null) && PrepIncomplete(new GameEntry()),"no game; a game never prepared");

        var started = new List<GameEntry>();
        var p = new Preferences { onboarded = true, language = "en" };
        var shell = new Shell(home,p,true);
        Demo.Fill(p);
        Func<int,GameEntry> demoGame = i => {
            var x = p.library[i];
            x.shaders = "ready"; x.essentialTotal = 5792; x.pipelines = 5792; x.prepared = 5792; x.prepMissing = 0; x.prepFailed = 0; x.prepPartial = false;
            x.fullWanted = false; x.fullLeft = 0; x.fullChecked = true;
            return x;
        };
        WarmProbe = x => started.Add(x);
        shell.warmGame = null; shell.warmQueue.Clear();
        try {
            shell.BenchPrepDetailChecks(root,demoGame(1),need);
            need(started.Count == 0,"preparation details never start a pass");
            Func<string,Button> named = name => LogicalAll<Button>(shell.overlay).LastOrDefault(b => NameOf(b) == name);
            Action<Button> click = b => b.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
            Func<bool> asks = () => shell.TopLayer != null && LogicalTexts(shell.TopLayer.Face).Contains(shell.T("benchPrepIncomplete"));
            int runs = 0;
            Action run = delegate { runs++; };
            var g = demoGame(0); g.fullWanted = true; g.fullLeft = 96602;
            shell.StartBenchmark(g);
            need(shell.TopLayer != null && !asks() && named(shell.T("benchStart")) != null,"the options first");
            click(named(shell.T("benchStart")));
            need(asks() && shell.bench == null && started.Count == 0 && shell.nextRun == null,"then what is left to prepare, nothing started");
            var buttons = LogicalAll<Button>(shell.TopLayer.Face).ToList();
            need(buttons.Select(b => NameOf(b)).SequenceEqual(new[]{ shell.T("cancel"), shell.T("benchPrepAnyway"), shell.T("benchPrepFinish") }),"its buttons: " + String.Join(", ",buttons.Select(b => NameOf(b))));
            need(buttons[2].Style == shell.S("Primary") && buttons[1].Style == shell.S("Button") && buttons[0].Style == shell.S("Ghost"),"one filled button, Cancel discreet");
            need(shell.TopLayer.Enter() == buttons[2],"Enter prepares first");
            need(p.prepRate <= 0 && LogicalTexts(shell.TopLayer.Face).Contains(shell.T("perfGate")),"what a run now would count");
            need(shell.CloseTop() && shell.TopLayer == null,"Escape leaves it");
            p.prepRate = 30;
            string time = shell.PrepLeftTime(g);
            shell.WhenPrepared(g,run);
            need(time == shell.T("aboutTime",shell.Duration(shell.PrepSeconds(96602,false)[0])) && LogicalTexts(shell.TopLayer.Face).Contains(shell.Cap(shell.T("perfGateTime",time)) + " " + shell.T("perfGate")),
                "the time it still takes on this PC: " + String.Join(" | ",LogicalTexts(shell.TopLayer.Face)));
            p.prepRate = 0;
            click(named(shell.T("benchPrepAnyway")));
            need(runs == 1 && shell.TopLayer == null && started.Count == 0 && shell.nextRun == null,"Start anyway: the run starts");
            string kept = Path.Combine(root,"bench-prep-gate","20261209-190000");
            Directory.CreateDirectory(kept);
            shell.KeepPrepMark(g,kept);
            need(BenchPrepMark.Read(kept),"Start anyway: the run marked");
            var done = demoGame(1);
            shell.WhenPrepared(done,run);
            need(runs == 2 && shell.TopLayer == null,"complete: no question");
            string clean = Path.Combine(root,"bench-prep-gate","20261209-191500");
            Directory.CreateDirectory(clean);
            shell.KeepPrepMark(done,clean);
            need(!BenchPrepMark.Read(clean) && !File.Exists(Path.Combine(clean,BenchPrepMark.FileName)),"complete: no mark");
            string session = Path.Combine(root,"bench-prep-gate","20261209-193000");
            string round = Benchmark.RoundFolder(session,2);
            Directory.CreateDirectory(round);
            File.WriteAllText(Path.Combine(session,Benchmark.PlanFile),"{}");
            shell.KeepPrepMark(g,round);
            need(BenchPrepMark.Read(RunNote.Home(round)) && File.Exists(Path.Combine(session,BenchPrepMark.FileName)),"a run of a series: its session marked");
            Benchmark.Save(kept,new Benchmark.Result { Status = "complete", Overall = new Benchmark.Stats { Samples = 100, Fps = 40, P50 = 25, P95 = 30, P99 = 35, Worst = 50 } });
            Benchmark.Save(clean,new Benchmark.Result { Status = "complete", Overall = new Benchmark.Stats { Samples = 100, Fps = 40, P50 = 25, P95 = 30, P99 = 35, Worst = 50 } });
            var marked = BenchHistory.Read(kept); var unmarked = BenchHistory.Read(clean);
            need(marked != null && marked.PrepIncomplete && unmarked != null && !unmarked.PrepIncomplete,"read again: marked " + (marked != null && marked.PrepIncomplete) + ", clean " + (unmarked != null && unmarked.PrepIncomplete));
            string allow = Environment.GetEnvironmentVariable(AllowEssentialVariable);
            try {
                Environment.SetEnvironmentVariable(AllowEssentialVariable,"1");
                need(AllowEssential,"the variable read");
                shell.WhenPrepared(g,run);
                need(runs == 3 && shell.TopLayer == null && CompleteDue(g),"COROQ_BENCH_ALLOW_ESSENTIAL=1: the run starts, the Complete left");
                var unprepared = demoGame(3); unprepared.shaders = "needed"; unprepared.prepared = 0;
                shell.WhenPrepared(unprepared,run);
                need(runs == 3 && asks(),"COROQ_BENCH_ALLOW_ESSENTIAL=1: Essential to make still asks first");
                shell.CloseTop();
            } finally { Environment.SetEnvironmentVariable(AllowEssentialVariable,allow); }
            need(!AllowEssential,"off by default");
            Action<GameEntry> finishFor = x => {
                shell.page = "details";
                shell.WhenPrepared(x,run);
                click(named(shell.T("benchPrepFinish")));
            };
            var needed = demoGame(2); needed.shaders = "needed"; needed.prepared = 0;
            finishFor(needed);
            need(started.Count == 1 && started[0] == needed && shell.page == "details" && shell.warmThenPlay == null && shell.bench == null && shell.nextRun != null && shell.nextRun.Game == needed,
                "Prepare first: its preparation started, the run waits for it");
            shell.warmGame = needed; shell.NextRunTick();
            need(runs == 3 && shell.nextRun != null && !shell.nextRun.Idle.HasValue,"under way: the run waits");
            shell.warmGame = null; shell.NextRunTick();
            need(runs == 3 && shell.nextRun.Idle.HasValue,"stopped before its end: a moment to take it up again");
            needed.shaders = "ready"; needed.prepared = 5792; shell.NextRunTick();
            need(runs == 4 && shell.nextRun == null,"ready: the run starts by itself");
            var stopped = demoGame(3); stopped.shaders = "needed"; stopped.prepared = 0;
            finishFor(stopped);
            shell.NextRunTick(); shell.nextRun.Idle = DateTime.UtcNow.AddSeconds(-NextGraceSeconds - 1); shell.NextRunTick();
            need(shell.nextRun == null,"the run that waited is dropped");
            need(runs == 4,"a preparation stopped: no run");
            started.Clear();
            shell.bgHeld.Add(g);
            finishFor(g);
            need(!shell.bgHeld.Contains(g) && started.Count == 0 && shell.page == "details" && shell.warmThenPlay == null,"Prepare first, Complete: taken up again in the background");
            shell.warmGame = g; shell.warmStart = Demo.Clock.AddSeconds(-30);
            finishFor(g);
            need(started.Count == 0 && shell.page == "details" && shell.warmThenPlay == null && shell.warmGame == g,"Prepare first, under way: joined");
            shell.warmGame = null; shell.DropNextRun();
        } finally { WarmProbe = null; }
        var en = new Locale("en");
        foreach (string code in Locale.Codes) {
            var words = new Locale(code);
            foreach (var key in new[]{ "benchPrepIncomplete", "benchPrepFinish", "benchPrepAnyway", "perfGate", "skipStutter" })
                need(words.Strings.ContainsKey(key) && words.T(key).Trim().Length > 0 && (code == "en" || words.T(key) != en.T(key)),code + ": " + key);
            need(words.T("perfGateTime","x").Contains("x"),code + ": the time left");
        }
        Console.WriteLine("benchPrepGate: " + cases.Count + " cases of an incomplete preparation, Essential only for our tools; the options first, then the question with its time left; Prepare first (started, taken up, joined, the run after it, none when it stops), Start anyway marked; COROQ_BENCH_ALLOW_ESSENTIAL; the mark read again; the words in " + Locale.Codes.Length + " languages");
    }
}

internal static class BenchPrepMark {
    internal const string FileName = "bench-prep.json", Format = "coroq-bench-prep";
    internal const string Key = "preparation_incomplete";
    internal static void Write(string folder,GameEntry g) {
        if (String.IsNullOrEmpty(folder) || g == null) return;
        Directory.CreateDirectory(folder);
        Files.WriteAtomic(Path.Combine(folder,FileName),Files.Json.Serialize(new Dictionary<string,object> { {"format",Format}, {"version",1}, {Key,true},
            {"shaders",g.shaders ?? "never"}, {"prepared",g.prepared}, {"pipelines",g.pipelines}, {"partial",g.PartlyPrepared},
            {"complete_wanted",g.fullWanted}, {"complete_left",g.fullChecked ? (object)g.fullLeft : null},
            {"written_utc",DateTime.UtcNow.ToString("o",CultureInfo.InvariantCulture)} }));
    }
    internal static bool Read(string folder) { return Read(folder,Benchmark.ReadJson); }
    internal static bool Read(string folder,Func<string,Dictionary<string,object>> json) {
        if (String.IsNullOrEmpty(folder)) return false;
        var doc = json(Path.Combine(folder,FileName));
        return doc != null && object.Equals(doc.Get("format"),Format) && doc.Get(Key) is bool && (bool)doc[Key];
    }
}
}
