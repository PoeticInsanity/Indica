// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;

namespace Coroq {
internal enum ShaderPhase { Unavailable, ToPrepare, Rebuild, Queued, Preparing, Paused, Stalled, Stopped, Renewed, World, Partial, Rest, Ready }
internal enum ShaderStep { None, Counting, Reading, Compiling, Finishing }

[Flags]
internal enum ShaderAct { None = 0, Play = 1, PlayNow = 2, PrepareThenPlay = 4, Prepare = 8, PrepareRest = 16, Pause = 32, Resume = 64, Cancel = 128, Retry = 256 }

internal sealed class ShaderFacts {
    internal GameEntry Game;
    internal bool Available, CompleteChosen, Queued, ThenPlay, WaitsBoth, Blocked, Closed;
    internal bool Running, Full, HadRead, Stopping, Renews, Held;
    internal ShaderStep Step;
    internal int Before, Done, Total, Still;
    internal string Failure;
}

internal sealed class ShaderState {
    internal const int StillAfter = 15, StalledAfter = 90;
    internal const double MostWhileRunning = 0.99;

    internal GameEntry Game;
    internal ShaderPhase Phase;
    internal ShaderStep Step;
    internal int Pass, Passes, Done, Total, Rest, Renewed, World, Later, Failed, Still;
    internal bool Complete, EssentialReady, ThenPlay, Stopping, Renews, Held;
    internal double? Percent;
    internal ShaderTime Left, UntilPlay, Wait;
    internal string Cause, Failure;
    internal ShaderAct Can, Main;

    internal bool Running { get { return Phase == ShaderPhase.Preparing || Phase == ShaderPhase.Stalled; } }
    internal bool Offers(ShaderAct act) { return act != ShaderAct.None && (Can & act) == act; }
    internal bool CanWait { get { return Running && EssentialReady && !ThenPlay && !Stopping; } }

    internal static int EssentialTotal(GameEntry g) { return g == null ? 0 : Math.Max(g.essentialTotal,g.pipelines); }
    internal static int EssentialDone(GameEntry g) {
        if (g == null || (g.shaders != "ready" && g.prepared <= 0)) return 0;
        return Math.Max(0,EssentialTotal(g) - Math.Max(0,g.pipelines - g.prepared));
    }
    internal static int CompleteTotal(GameEntry g) { return g == null ? 0 : g.manifestBuildable > 0 ? g.manifestBuildable : g.manifestTotal; }
    internal static bool CompleteDone(GameEntry g) { return g != null && g.fullChecked && g.fullLeft == 0; }

    internal static ShaderState Of(ShaderFacts f) {
        var g = f.Game;
        var s = new ShaderState { Game = g, EssentialReady = g.shaders == "ready", ThenPlay = f.ThenPlay, Stopping = f.Running && f.Stopping, Renews = f.Running && f.Renews, Failure = f.Failure };
        if (s.EssentialReady) {
            s.Rest = g.fullChecked ? Math.Max(0,g.fullLeft) : 0;
            s.Renewed = Math.Max(0,g.renewed);
            s.World = g.WorldSincePrep ? g.prepMissing : 0;
            s.Later = g.prepMissing - s.World;
            s.Failed = g.prepFailed;
        }
        bool wants = f.CompleteChosen || g.fullWanted;
        s.Phase = PhaseOf(f,s,wants);
        if (s.Phase == ShaderPhase.Rebuild) s.Cause = g.staleBy;
        s.Held = f.Held && s.Running && s.Step == ShaderStep.Compiling && !s.Stopping;
        if (f.Running) CountRun(f,s); else CountRest(g,s,wants);
        s.Can = Offer(f,s);
        s.Main = First(s);
        return s;
    }

    internal static string WordKey(ShaderPhase phase) {
        switch (phase) {
            case ShaderPhase.Unavailable: return "shadersUnavailable";
            case ShaderPhase.ToPrepare: return "shadersToPrepare";
            case ShaderPhase.Rebuild: return "shadersToRebuild";
            case ShaderPhase.Queued: return "queued";
            case ShaderPhase.Preparing: case ShaderPhase.Stalled: return "shadersPreparing";
            case ShaderPhase.Paused: return "shadersPaused";
            case ShaderPhase.Stopped: return "shadersStopped";
            case ShaderPhase.Partial: return "shadersPartial";
            default: return "shadersReady";
        }
    }

    internal static string RowKey(ShaderPhase phase) {
        string word = WordKey(phase);
        switch (word) {
            case "shadersUnavailable": return "shadersRowUnavailable";
            case "shadersToPrepare": return "shadersRowPrepare";
            case "shadersToRebuild": return "shadersRowRebuild";
            case "shadersReady": return "shadersFit";
            default: return word;
        }
    }

    static ShaderPhase PhaseOf(ShaderFacts f,ShaderState s,bool wants) {
        var g = f.Game;
        if (f.Running) {
            s.Step = f.Step;
            if (f.HadRead) { s.Passes = 2; s.Pass = f.Step == ShaderStep.Reading ? 1 : 2; }
            s.Still = f.Still >= StillAfter ? f.Still : 0;
            bool moves = f.Step == ShaderStep.Compiling || f.Step == ShaderStep.Reading;
            return moves && !f.Stopping && f.Still >= StalledAfter ? ShaderPhase.Stalled : ShaderPhase.Preparing;
        }
        if (!f.Available) return ShaderPhase.Unavailable;
        if (f.Queued) return ShaderPhase.Queued;
        bool due = !s.EssentialReady || s.Renewed > 0 || Shell.CompleteDue(g);
        if (due && (f.Blocked || f.Failure != null)) return ShaderPhase.Stopped;
        if (due && g.prepPaused) return ShaderPhase.Paused;
        if (!s.EssentialReady) return g.staleBy != null && g.prepared <= 0 ? ShaderPhase.Rebuild : ShaderPhase.ToPrepare;
        if (s.Renewed > 0) return ShaderPhase.Renewed;
        if (s.World > 0) return ShaderPhase.World;
        if (g.PartlyPrepared) return ShaderPhase.Partial;
        return !wants || CompleteDone(g) ? ShaderPhase.Ready : ShaderPhase.Rest;
    }

    static void CountRun(ShaderFacts f,ShaderState s) {
        s.Complete = f.Full;
        if (f.Total <= 0 || (f.Step != ShaderStep.Compiling && f.Step != ShaderStep.Finishing)) return;
        s.Done = f.Before + f.Done; s.Total = f.Before + f.Total;
        double part = ShaderPace.Share(f.Full,s.Done,s.Total);
        if (f.ThenPlay && f.WaitsBoth) {
            double essential = EssentialTotal(f.Game) / ShaderPace.EssentialThread, rest = ShaderPace.RestOf(f.Game) / ShaderPace.CompleteThread;
            if (essential > 0 && rest > 0) part = (f.Full ? essential + rest * f.Done / f.Total : essential * part) / (essential + rest);
        }
        if (f.Step != ShaderStep.Finishing || (f.ThenPlay && f.WaitsBoth && !f.Full)) s.Percent = Math.Min(MostWhileRunning,part);
    }
    static void CountRest(GameEntry g,ShaderState s,bool wants) {
        s.Complete = s.EssentialReady && wants && g.fullChecked && CompleteTotal(g) > 0 && s.Phase != ShaderPhase.Renewed && s.Phase != ShaderPhase.World && s.Phase != ShaderPhase.Partial;
        s.Total = s.Complete ? Math.Max(CompleteTotal(g),g.fullLeft) : EssentialTotal(g);
        s.Done = s.Complete ? s.Total - Math.Max(0,g.fullLeft) : Math.Max(0,EssentialDone(g) - s.Renewed);
        bool uncounted = s.EssentialReady && !s.Complete && (s.Phase == ShaderPhase.Paused || s.Phase == ShaderPhase.Stopped);
        if (s.Phase == ShaderPhase.Ready) s.Percent = 1;
        else if (s.Total > 0 && !uncounted) s.Percent = ShaderPace.Share(s.Complete,s.Done,s.Total);
    }

    static ShaderAct Offer(ShaderFacts f,ShaderState s) {
        if (f.Closed || s.Stopping) return ShaderAct.None;
        var can = s.EssentialReady ? ShaderAct.Play : ShaderAct.Play | ShaderAct.PlayNow;
        if (!f.Available && !f.Running) return can;
        if (!s.ThenPlay && (!s.EssentialReady || s.Renewed > 0 || (f.CompleteChosen && !CompleteDone(f.Game)))) can |= ShaderAct.PrepareThenPlay;
        switch (s.Phase) {
            case ShaderPhase.Preparing: return can | ShaderAct.Pause | ShaderAct.Cancel;
            case ShaderPhase.Stalled: return can | ShaderAct.Pause | ShaderAct.Cancel | ShaderAct.Retry;
            case ShaderPhase.Queued: return can | ShaderAct.Cancel;
            case ShaderPhase.Paused: case ShaderPhase.Stopped: return can | ShaderAct.Resume;
            default: return s.EssentialReady && !CompleteDone(f.Game) ? can | ShaderAct.Prepare | ShaderAct.PrepareRest : can | ShaderAct.Prepare;
        }
    }
    static ShaderAct First(ShaderState s) {
        if (s.Can == ShaderAct.None) return ShaderAct.None;
        if (s.EssentialReady) return ShaderAct.Play;
        switch (s.Phase) {
            case ShaderPhase.Preparing: return ShaderAct.None;
            case ShaderPhase.Stalled: return ShaderAct.Retry;
            case ShaderPhase.Paused: case ShaderPhase.Stopped: return ShaderAct.Resume;
            default: return ShaderAct.Play;
        }
    }

    static bool Near(ShaderTime a,ShaderTime b) {
        return a.Measured == b.Measured && Math.Round(a.Low) == Math.Round(b.Low) && Math.Round(a.High) == Math.Round(b.High);
    }
    internal bool Same(ShaderState o) {
        return o != null && Game == o.Game && Phase == o.Phase && Step == o.Step && Pass == o.Pass && Passes == o.Passes && Done == o.Done && Total == o.Total
            && Rest == o.Rest && Renewed == o.Renewed && Renews == o.Renews && Held == o.Held && World == o.World && Later == o.Later && Failed == o.Failed && Still == o.Still && Complete == o.Complete
            && EssentialReady == o.EssentialReady && ThenPlay == o.ThenPlay && Stopping == o.Stopping && Percent == o.Percent
            && Near(Left,o.Left) && Near(UntilPlay,o.UntilPlay) && Near(Wait,o.Wait) && Cause == o.Cause && Failure == o.Failure && Can == o.Can && Main == o.Main;
    }
}

internal sealed partial class Shell {
    internal event Action<ShaderState> ShadersChanged;
    readonly Dictionary<GameEntry,ShaderState> shadersSaid = new Dictionary<GameEntry,ShaderState>();
    readonly Dictionary<GameEntry,string> prepFailures = new Dictionary<GameEntry,string>();
    int readSaid = -1;
    DateTime readSaidAt;
    bool warmBoth, warmSoon;

    internal ShaderState ShadersOf(GameEntry g) {
        if (g == null) return new ShaderState { Phase = ShaderPhase.Unavailable };
        ShaderState s;
        if (passStates != null && passStates.TryGetValue(g,out s)) return s;
        s = ShaderState.Of(ShaderFactsOf(g));
        TimeShaders(s);
        if (passStates != null) passStates[g] = s;
        return s;
    }
    internal List<ShaderState> ShaderQueue() {
        var games = new List<GameEntry>();
        if (warmGame != null) games.Add(warmGame);
        games.AddRange(warmQueue.Where(g => g != warmGame));
        return games.Select(ShadersOf).ToList();
    }

    ShaderFacts ShaderFactsOf(GameEntry g) {
        bool running = g == warmGame, full = running ? warmFull : g.shaders == "ready" && !RenewedShaders.Left(g);
        string failure = null;
        if (!running) prepFailures.TryGetValue(g,out failure);
        return new ShaderFacts {
            Game = g, Available = (demo || Precompile.Available) && CopyIssue(g) == null && (g.shaders == "ready" || FirstStateOf(g) != "launchOnce"),
            CompleteChosen = CompleteChosen, Queued = warmQueue.Contains(g), ThenPlay = warmThenPlay == g, WaitsBoth = warmBoth,
            Blocked = WarmRetry.Blocked(g,full,Product.Version), Closed = playing || working,
            Running = running, Full = full, Renews = running && warmRenews, Held = running && warmValue.MemoryHeld, HadRead = running && warmHadRead, Stopping = running && warmSkip, Step = running ? StepNow() : ShaderStep.None,
            Before = running && warmValue.Total > 0 ? warmBefore : 0, Done = running ? warmValue.Done : 0, Total = running ? warmValue.Total : 0,
            Still = running ? StillNow() : 0, Failure = failure };
    }
    ShaderStep StepNow() {
        if (warmReading) return ShaderStep.Reading;
        if (warmChecking || warmValue.Total <= 0) return ShaderStep.Counting;
        return WarmFinishing ? ShaderStep.Finishing : ShaderStep.Compiling;
    }
    int StillNow() {
        if (warmReading) return readSaid < 0 ? 0 : (int)Math.Max(0,(Now - readSaidAt).TotalSeconds);
        if (warmChecking || warmValue.Total <= 0) return 0;
        return (int)Math.Max(0,(Now - warmStart).TotalSeconds - warmClock.LastAdvance);
    }

    bool SayShaders(GameEntry only = null) {
        if (!warmReading) readSaid = -1;
        else if (warmRead != readSaid) { readSaid = warmRead; readSaidAt = Now; }
        var tell = ShadersChanged;
        bool changed = false;
        foreach (var gone in shadersSaid.Keys.Where(g => !prefs.library.Contains(g)).ToList()) shadersSaid.Remove(gone);
        foreach (var g in only != null ? new List<GameEntry> { only } : prefs.library.ToList()) {
            var now = ShadersOf(g);
            ShaderState said;
            if (shadersSaid.TryGetValue(g,out said) && now.Same(said)) continue;
            shadersSaid[g] = now; changed = true;
            if (tell != null) tell(now);
        }
        if (changed) SayPlay();
        return changed;
    }
}
}
