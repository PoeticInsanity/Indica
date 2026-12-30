// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows.Threading;

namespace Coroq {
internal sealed partial class Shell {
    GameEntry warmAgain, warmResumed;
    DateTime? warmStopAt;
    bool warmAborted, warmYield, launchAfterWarmNow, launchBegan;
    bool WarmBarren { get { return warmEngine && warmValue.Done == 0; } }
    DispatcherTimer warmLater;
    readonly HashSet<string> readForPlay = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
    bool readThenPlay, readWasQueued;
    BenchRun readThenPlayRun;

    void OpenShaders(GameEntry g) {
        if (g == null) { if (page != "library") Go("library"); return; }
        scrollKept.Remove(TabKey(g,"overview"));
        if (page != "details" || current != g || detailsTab != "overview") OpenTab(g,"overview");
        PointAtShaders();
    }

    internal void DoShaders(GameEntry g,ShaderAct act) {
        if (demo || g == null || !ShadersOf(g).Offers(act)) return;
        switch (act) {
            case ShaderAct.Play: Launch(g); break;
            case ShaderAct.PlayNow: Launch(g,true); break;
            case ShaderAct.PrepareThenPlay: PrepareThenPlay(g); break;
            case ShaderAct.Prepare: StartWarmup(g); break;
            case ShaderAct.PrepareRest: StartComplete(g); break;
            case ShaderAct.Pause: PauseShaders(g); break;
            case ShaderAct.Resume: ResumeShaders(g); break;
            case ShaderAct.Cancel: CancelShaders(g); break;
            case ShaderAct.Retry: RetryShaders(g); break;
        }
    }
    internal void PrepareAllShaders() { if (!demo) WarmAll(false); }
    internal void PauseAllShaders() {
        if (demo) return;
        foreach (var g in ShaderQueue().Select(s => s.Game).ToList()) PauseShaders(g);
    }

    void Unhold(GameEntry g) {
        g.prepPaused = false;
        bgHeld.Remove(g);
        prepFailures.Remove(g);
    }
    void Unqueue(GameEntry g) {
        if (warmThenPlay == g) warmThenPlay = null;
        if (warmAgain == g) warmAgain = null;
        warmQueue.Remove(g);
    }
    void ShadersLog(string line) { if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,line); }

    void PrepareThenPlay(GameEntry g,bool essential = false) {
        if (demo || working) return;
        Unhold(g);
        readThenPlay = false;
        essential |= !RestWaited(g);
        warmThenPlay = g; warmSoon = essential; warmBoth = !essential && g.shaders != "ready";
        if (CompleteChosen) RequestComplete(g);
        Guard(Persist);
        ShadersLog("Prepare, then play: " + g.Title + " (the level chosen " + PrepStateLog.Level(prefs) + (essential && CompleteChosen ? ", the game after the essential part, the rest about " + Math.Ceiling(RestTime(g).High / 60) + " min" : "") + "); " + PrepStateLog.Game(g));
        if (warmGame == g && !warmSkip) {
            Precompile.Hurry(WorkersFor(warmFull,true));
            RefreshWarm(); UpdateWarm();
        } else if (warmGame != null) Ahead(g);
        else if (g.shaders == "ready" && !RenewedShaders.Left(g)) WaitComplete(g);
        else StartWarmup(g);
        if (warmGame == null && !warmQueue.Contains(g) && afterEnding == null) warmThenPlay = null;
        else OpenShaders(g);
    }
    bool ReadsForPlay(GameEntry g) { return readThenPlay && g != null && warmThenPlay == g; }
    string ReadKey(GameEntry g) { return PrepConsole(g) + "|" + g.path; }
    void ThenPlayRead(GameEntry g,BenchRun run) {
        readThenPlay = true; readThenPlayRun = run;
        warmThenPlay = g; warmSoon = warmBoth = false;
    }
    bool ReadThenPlay(GameEntry g,BenchRun run) {
        string console = PrepConsole(g), next = run != null && run.Console != null ? run.Console : cliConsole ?? g.console;
        if (!Precompile.NeededFor(run != null) || (CliRun != null && run == null) || next != console || !g.preload || !Product.PreloadAllowed || !Precompile.Available
            || !ReadsFirst(g,false) || PrepShort() != null || !readForPlay.Add(ReadKey(g))) return false;
        PlayLog(g,"Play now: the game's shaders are read first, for the most useful ones to be made before the game");
        readWasQueued = warmQueue.Remove(g);
        ThenPlayRead(g,run);
        RunWarmup(g);
        if (run == null) OpenShaders(g);
        return true;
    }
    bool ReadOnThenPlay(GameEntry g,bool playNow,BenchRun run) {
        if (!playNow || warmGame != g || !warmReading || warmSkip || autoWarm == g || ReadsForPlay(g) || !Precompile.NeededFor(run != null)) return false;
        PlayLog(g,"Play now: the reading under way goes on, the most useful shaders are made after it");
        readWasQueued = false;
        ThenPlayRead(g,run);
        RefreshWarm();
        return true;
    }
    bool PlayRead(GameEntry g) {
        if (closeAfterWarmup || warmQueue.Contains(g)) return false;
        var run = readThenPlayRun;
        readThenPlay = false; readThenPlayRun = null; warmThenPlay = null;
        if (readWasQueued) warmQueue.Insert(0,g);
        RefreshWarm(); LaunchAfterWarm(g,true,run);
        return true;
    }
    void Ahead(GameEntry g) {
        warmQueue.Remove(g); warmQueue.Insert(0,g);
        if (!warmSkip) { warmYield = true; warmSkip = true; }
        RefreshWarm(); UpdateWarm();
    }
    void GiveWay(GameEntry g,bool playNow,BenchRun run) {
        launchAfterWarm = g; launchAfterWarmNow = playNow; launchAfterWarmRun = run;
        warmThenPlay = null; warmAgain = null; warmSkip = true; closeAfterWarmup = false;
        ShadersLog("The preparation of " + warmGame.Title + " gives way to " + g.Title);
        RefreshWarm(); UpdateWarm();
    }
    void PauseShaders(GameEntry g) {
        g.prepPaused = true;
        Unqueue(g);
        Guard(Persist);
        if (warmGame == g) warmSkip = true;
        ShadersLog("Preparation of " + g.Title + " paused by the player, until Resume; " + PrepStateLog.Game(g));
        RefreshWarm(); UpdateWarm();
    }
    void CancelShaders(GameEntry g) {
        Unqueue(g);
        if (warmGame == g) warmSkip = true; else bgHeld.Add(g);
        ShadersLog("Preparation of " + g.Title + " cancelled by the player, what is made is kept; " + PrepStateLog.Game(g));
        RefreshWarm(); UpdateWarm();
    }
    void ResumeShaders(GameEntry g) {
        bool complete = g.shaders == "ready" && !RenewedShaders.Left(g) && !RenewedDue(g);
        WarmRetry.Finish(g,complete);
        ShadersLog("Preparation of " + g.Title + " resumed by the player; " + PrepStateLog.Game(g));
        if (complete) StartComplete(g); else StartWarmup(g);
    }
    void RetryShaders(GameEntry g) {
        if (warmGame != g || warmSkip) return;
        warmAgain = g; warmSkip = true;
        ShadersLog("Preparation of " + g.Title + ": nothing for " + StillNow() + " s, started again by the player");
        RefreshWarm(); UpdateWarm();
    }
    string RunFailure(Exception e) {
        var refused = e as Problem;
        if (refused != null && refused.Cause != null) return Follow(T(refused.Cause) + Period.TrimEnd(),locale.Error(e));
        if (refused == null || refused.Message != "warmupUnsupported") return locale.Error(e);
        string reason = (string)refused.Args[0];
        ShadersLog("The engine cannot prepare shaders on this PC: " + reason);
        return StopWords.Why(locale,reason) ?? locale.Error(e);
    }
    void EndStuck() {
        if (warmGame == null || !warmSkip || warmAborted) return;
        if (!warmStopAt.HasValue) { warmStopAt = DateTime.UtcNow; return; }
        double waited = (DateTime.UtcNow - warmStopAt.Value).TotalSeconds;
        bool silent = !warmReading && (warmChecking || warmValue.Total <= 0);
        if (silent ? waited < ShaderState.StalledAfter : WarmFinishing || StillNow() < ShaderState.StalledAfter || waited < EngineGuardSeconds) return;
        warmAborted = true;
        Precompile.Abort();
        ShadersLog("Preparation of " + warmGame.Title + ": its engine did not stop by itself, ended " + (int)waited + " s after the stop was asked");
    }
    void KeepRun(GameEntry g,bool full) {
        if (warmValue.Total <= 0) return;
        int left = Math.Max(0,warmValue.Total - warmValue.Done);
        if (full) { g.fullLeft = left; return; }
        if (g.shaders == "ready") return;
        g.shaders = "needed"; g.prepPartial = false; g.waiting = 0;
        g.pipelines = warmBefore + warmValue.Total; g.prepared = g.pipelines - left;
    }

    bool StopForClose() {
        if (warmGame == null || working) return false;
        foreach (var g in warmQueue.Where(x => x.shaders != "ready")) g.autoPrepare = true;
        warmQueue.Clear();
        warmThenPlay = null; warmAgain = null; launchAfterWarm = null; launchAfterWarmRun = null;
        warmSkip = true; closeAfterWarmup = true;
        UpdateWarm();
        return true;
    }
    void LaunchAfterWarm(GameEntry next,bool playNow,BenchRun run) {
        Guard(delegate { Launch(next,run != null || playNow,run); });
        if (!launchBegan && !playing) GoOnLater();
    }
    void GoOnLater() {
        if (warmLater == null) {
            warmLater = new DispatcherTimer { Interval = TimeSpan.FromSeconds(5) };
            warmLater.Tick += delegate {
                if (overlay != null && overlay.Children.Count > 0) return;
                warmLater.Stop();
                Guard(delegate { GoOnPreparing(); });
            };
        }
        warmLater.Start();
    }
    bool GoOnPreparing() {
        if (warmGame != null || working || playing || RepairHolds) return false;
        if (warmQueue.Count == 0) return ResumeBackground();
        NextWarm();
        return warmGame != null;
    }
}
}
