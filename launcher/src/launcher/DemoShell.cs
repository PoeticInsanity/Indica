// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

namespace Coroq {
internal static partial class Demo {
    const string ShownGame = "COROQ_CAPTURE_GAME";
    static GamePackage shown;
    static GamePackage Shown {
        get {
            string folder = Environment.GetEnvironmentVariable(ShownGame);
            if (shown == null && !String.IsNullOrEmpty(folder)) shown = GamePackage.Read(folder);
            return shown;
        }
    }
}

internal sealed partial class Shell {
    static readonly string[] GameStates = { "game","game-menu","game-play-menu","game-play-menu-nomods","game-mods-on","game-running","game-running-menu","game-starting","game-prepare","game-prepare-menu",
        "game-play-gate","game-rebuild","game-counting","game-reading","game-preparing","game-preparing-menu","game-preparing-then-play","game-finalizing","game-paused","game-stalled","game-recovery",
        "game-handover","game-shaders-rest","game-shaders-partial","game-shaders-world","game-queued","game-repair","game-update","game-update-shaders","game-benchmark","game-stop","game-other","game-missing","game-copy","toast" };
    static readonly string[] LibraryStates = { "library","library-one","library-play-menu","library-queue","library-preparing","library-search" };
    const int DemoEssential = 6977, DemoEverything = 104329;
    static readonly Dictionary<string,string> DesignNames = new Dictionary<string,string> {
        { "setup-game-found","setup-game-added" }, { "setup-goal","setup-look" }, { "setup-shaders-discreet","setup-shaders" }, { "setup-shaders-running","setup-running" },
        { "library-empty","empty-library" }, { "library-drop","drop" }, { "game-crash","crash-report" }, { "game-memory","ask-commit" }, { "game-remove","ask-remove" },
        { "game-settings","game-settings-quick" }, { "game-settings-fold","game-settings-shadows" }, { "game-settings-row","game-settings-help" }, { "game-settings-changes","game-settings-changed" },
        { "game-settings-running","game-settings-waiting" }, { "game-settings-search-empty","game-settings-search-none" }, { "game-settings-setups","game-settings-presets" },
        { "game-settings-goal","game-settings-undo" }, { "game-settings-save-as","game-settings-save" },
        { "game-performance","perf-runs" }, { "game-performance-all","perf-runs-end" }, { "game-performance-ticked","perf-runs-ticked" }, { "game-performance-empty","perf-empty" },
        { "game-bench-run","perf-run" }, { "game-bench-run-more","perf-run-end" }, { "game-bench-run-failed","perf-crashed" }, { "game-bench-shot","perf-shot" }, { "game-bench-series","perf-series" },
        { "game-bench-start","perf-start" }, { "game-bench-prep-gate","perf-gate" }, { "game-bench-live","perf-running" }, { "game-bench-waiting","perf-waiting" },
        { "game-compare","perf-compare" }, { "game-compare-settings","perf-ask" }, { "game-compare-settings-results","perf-settings" }, { "game-compare-blind","perf-blind" }, { "game-compare-blind-reveal","perf-blind-chosen" },
        { "game-sessions","perf-sessions" }, { "game-saves","details-saves" }, { "game-saves-restore","details-saves-restore" }, { "game-mods","mods-empty" }, { "game-mods-list","mods" },
        { "settings","settings-general" }, { "updates","news" }, { "updates-available","news-waiting" }, { "updates-downloading","news-downloading" }, { "help-report","report-problem" } };
    static string ShotNamed(string asked) { string own; return DesignNames.TryGetValue(asked,out own) ? own : asked; }

    void NoteFaults(string shot,string folder) {
        string asked = Environment.GetEnvironmentVariable("COROQ_CAPTURE_FAULTS");
        if (asked == "2") File.WriteAllLines(Path.Combine(folder,shot + ".words"),PageWords(this));
        else if (asked != "1") return;
        var found = PageFaults(this,shot);
        if (lastPageFailure != null) found.Insert(0,shot + ": " + lastPageFailure);
        lastPageFailure = null;
        if (found.Count > 0) File.WriteAllLines(Path.Combine(folder,shot + ".txt"),found);
    }
    partial void FrameShots(List<string> names) { names.AddRange(GameStates); names.AddRange(LibraryStates); }
    partial void FrameShot(string shot,bool drawn) {
        if (drawn) { FrameDrawn(shot); return; }
        feedReady = null; demoProblem = null; demoMissing = shot == "game-missing"; demoCopy = shot == "game-copy"; journalSession = null; bench = null; benchSaid = null; launchAfterWarm = null; homeFacts.Clear();
        if (LibraryStates.Contains(shot)) { LibraryState(shot); return; }
        prefs.library.RemoveRange(1,prefs.library.Count - 1);
        var g = current = prefs.library[0];
        page = "details"; detailsTab = "overview";
        DemoShaders(g,true,0);
        GameState(shot,g);
    }
    void DemoShaders(GameEntry g,bool essential,int left) {
        g.essentialTotal = g.pipelines = DemoEssential; g.manifestTotal = g.manifestBuildable = DemoEverything;
        g.shaders = essential ? "ready" : "needed"; g.prepared = essential ? DemoEssential : 0;
        g.fullWanted = true; g.fullChecked = essential; g.fullLeft = left;
        g.prepMissing = g.waiting = g.prepFailed = 0; g.prepPaused = false; g.staleBy = null; g.prepRetries = null;
        prefs.essentialRate = 60; prefs.prepRate = 160;
    }
    void DemoRun(GameEntry g,bool full,int done,int total,double seconds,double advance) {
        warmGame = g; warmFull = full; warmScoped = !full; warmHadRead = !full;
        warmStart = Demo.Clock.AddSeconds(-seconds); warmClock = new WarmClock();
        warmValue = new WarmupProgress { Done = done, Total = total };
        warmClock.Add(advance / 2,done / 2); warmClock.Add(advance,done);
    }
    void GameState(string shot,GameEntry g) {
        bool needs = new[]{ "game-prepare","game-prepare-menu","game-play-gate","game-rebuild","game-counting","game-reading","game-preparing-then-play","game-paused","game-stalled","game-recovery","game-queued" }.Contains(shot);
        if (needs) DemoShaders(g,false,0);
        switch (shot) {
            case "game-play-menu-nomods": prefs.mods.Clear(); prefs.scriptHooks.Clear(); break;
            case "game-running": case "game-running-menu": case "game-starting": case "game-stop":
                playing = true; playGame = g; playStarted = Demo.Clock.AddMinutes(shot == "game-starting" ? -0.4 : -47);
                journalSession = new JournalSession { Title = g.Title };
                journalSession.Push("coroq-state starting");
                if (shot == "game-starting") journalSession.Push("coroq-state startup shaders 1204 2913");
                else journalSession.Push(Demo.Clock.AddMinutes(-46).ToString("yyyy-MM-ddTHH:mm:ss.fffZ",System.Globalization.CultureInfo.InvariantCulture) + "  INFO coroq_gpu::presentation::curtain: world curtain: down");
                journalSession.Take();
                break;
            case "game-rebuild": g.staleBy = "driver"; break;
            case "game-counting": DemoRun(g,false,0,0,3,0); warmHadRead = false; warmChecking = true; break;
            case "game-reading": DemoRun(g,false,0,0,12,0); warmReading = true; warmRead = 26431; break;
            case "game-handover": GameState("game-preparing",g); warmSkip = true; launchAfterWarm = g; break;
            case "game-preparing": case "game-preparing-menu": g.fullLeft = DemoEverything - 1957; DemoRun(g,true,41861,DemoEverything - 1957,266,262); warmBefore = 1957; break;
            case "game-preparing-then-play": DemoRun(g,false,2236,DemoEssential,58,56); warmThenPlay = g; warmBoth = false; break;
            case "game-finalizing": DemoRun(g,true,DemoEverything,DemoEverything,640,638); warmValue.Finishing = true; break;
            case "game-paused": g.prepared = 2236; g.prepPaused = true; break;
            case "game-stalled": DemoRun(g,false,2236,DemoEssential,400,100); break;
            case "game-recovery": g.prepared = 2236; g.prepRetries = new Dictionary<string,WarmRetry> { {Product.Version,new WarmRetry { essentialPending = true, retried = true }} }; break;
            case "game-shaders-rest": g.fullLeft = 60511; break;
            case "game-shaders-partial": g.prepMissing = 0; g.prepFailed = 12; g.prepared = DemoEssential - 12; g.prepAt = 1765224000; break;
            case "game-shaders-world": g.prepared = 3734; g.prepMissing = 3243; g.prepAt = 1765224000; g.worldAt = 1765227600; break;
            case "game-queued": DemoOthers(1); DemoRun(prefs.library[1],true,41861,DemoEverything,266,262); warmQueue.Add(g); break;
            case "game-repair": demoProblem = T("engineAgilityMissing","D3D12Core.dll"); break;
            case "game-update": case "game-update-shaders": feedReady = DemoNext(); updateRebuilds = shot == "game-update-shaders"; break;
            case "game-benchmark": playing = true; playGame = g; playStarted = Demo.Clock.AddMinutes(-2); bench = new BenchRun(); benchSaid = T("benchRunOf","2","6"); break;
            case "game-other": DemoOthers(1); playing = true; playGame = prefs.library[1]; playStarted = Demo.Clock.AddMinutes(-12); break;
        }
    }
    void DemoOthers(int count) {
        var fresh = new Preferences(); Demo.Fill(fresh);
        prefs.library.AddRange(fresh.library.Skip(1).Take(count));
    }
    void LibraryState(string shot) {
        page = "library"; current = null;
        foreach (var g in prefs.library) DemoShaders(g,g.shaders == "ready",0);
        if (shot == "library-one") prefs.library.RemoveRange(1,prefs.library.Count - 1);
        if (shot == "library-queue" || shot == "library-preparing") {
            foreach (var g in prefs.library) { g.shaders = "needed"; g.prepared = 0; }
            DemoRun(prefs.library[0],false,2236,DemoEssential,58,56);
            if (shot == "library-queue") warmQueue.AddRange(new[]{ prefs.library[1],prefs.library[3] });
        }
        if (shot == "library-search") { DemoOthers(4); query = "er"; }
    }
    void FrameDrawn(string shot) {
        root.Measure(WindowSize); root.Arrange(new Rect(WindowSize)); root.UpdateLayout();
        var play = Below<PlaySplit>(stage).FirstOrDefault();
        Action<Button> press = b => b.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
        switch (shot) {
            case "game-menu": press((Button)tourTargets["menu"]); break;
            case "game-play-menu": case "game-play-menu-nomods": case "game-prepare-menu": case "game-preparing-menu": case "game-running-menu": case "library-play-menu": if (play.Face.Menu) press(play.More); break;
            case "game-play-gate": ShowGate(current); break;
            case "game-stop": AskStop(current,null); break;
            case "toast": Say(T("gameFilesSound")); break;
        }
    }
}
}
