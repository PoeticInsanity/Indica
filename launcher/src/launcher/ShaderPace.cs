// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;

namespace Coroq {
internal struct ShaderTime {
    internal double Low, High;
    internal bool Measured;
    internal bool Known { get { return High > 0; } }
    internal static ShaderTime Of(double low,double high,bool measured) {
        return new ShaderTime { Low = Math.Max(0,low), High = Math.Max(0,high), Measured = measured };
    }
    internal ShaderTime Plus(ShaderTime next) {
        if (!Known) return next;
        if (!next.Known) return this;
        return Of(Low + next.Low,High + next.High,Measured && next.Measured);
    }
}

internal static class ShaderPace {
    internal const double EssentialThread = 1.4, CompleteThread = 11, Spread = 1.5, LearnShare = 0.1;
    internal const int TypicalEssential = 10000, TypicalPipelines = 104000, LeastMade = 50;
    internal const double ReadLow = 20, ReadHigh = 60;

    internal static int Threads(string mode,int processors) {
        int all = Math.Max(1,processors), workers = Precompile.Workers(mode,all);
        return workers <= 0 ? all : Math.Min(all,workers);
    }
    static bool Known(double measured) { return measured > 0 && !Double.IsInfinity(measured); }
    internal static double Rate(bool complete,double measured,int processors) {
        return Known(measured) ? measured : (complete ? CompleteThread : EssentialThread) * Math.Max(1,processors);
    }
    internal static ShaderTime Time(int pipelines,bool complete,double measured,int threads,int processors) {
        if (pipelines <= 0) return default(ShaderTime);
        int all = Math.Max(1,processors);
        double seconds = pipelines / (Rate(complete,measured,all) * Math.Max(1,Math.Min(all,threads)) / all);
        return ShaderTime.Of(seconds,Known(measured) ? seconds : seconds * Spread,Known(measured));
    }
    internal static double Learn(double measured,bool complete,int made,double threadSeconds,int processors) {
        if (made < LeastMade || threadSeconds <= 0) return measured;
        double before = Rate(complete,measured,processors), seen = made / threadSeconds * Math.Max(1,processors);
        double weight = made / (made + LearnShare * (complete ? TypicalPipelines : TypicalEssential));
        return before + (seen - before) * weight;
    }
    internal static ShaderTime Left(ShaderTime before,double? seen,int left,double share) {
        if (left <= 0) return default(ShaderTime);
        if (!seen.HasValue || seen.Value <= 0) return before;
        double now = left / seen.Value, weight = Math.Max(0,Math.Min(1,share / LearnShare));
        return ShaderTime.Of(before.Low + (now - before.Low) * weight,before.High + (now - before.High) * weight,before.Measured || weight >= 1);
    }

    internal static int EssentialLeft(GameEntry g) {
        if (g == null) return TypicalEssential;
        if (g.shaders == "ready") return 0;
        int total = ShaderState.EssentialTotal(g);
        return total > 0 ? total - ShaderState.EssentialDone(g) : TypicalEssential;
    }
    internal static int RestOf(GameEntry g) {
        int total = ShaderState.CompleteTotal(g), essential = ShaderState.EssentialTotal(g);
        if (total <= 0) total = TypicalPipelines;
        return Math.Max(0,total - (essential > 0 ? essential : TypicalEssential));
    }
    internal static int CompleteLeft(GameEntry g) { return g != null && g.fullChecked ? Math.Max(0,g.fullLeft) : RestOf(g); }
}

internal sealed class PaceMeter {
    double at = -1;
    int first, last;
    internal double ThreadSeconds { get; private set; }
    internal int Made { get { return at < 0 ? 0 : last - first; } }
    internal void Add(double seconds,int done,int threads) {
        if (at < 0) {
            if (done <= 0) return;
            at = seconds; first = last = done;
            return;
        }
        if (done <= last || seconds < at) return;
        ThreadSeconds += (seconds - at) * Math.Max(1,threads);
        at = seconds; last = done;
    }
}

internal sealed partial class Shell {
    PaceMeter warmPace = new PaceMeter();

    int ShaderThreads(int workers) {
        int all = Math.Max(1,Environment.ProcessorCount), n = workers <= 0 ? all : Math.Min(all,workers);
        var card = demo || CurrentHardware() == null ? null : CurrentHardware().Preferred;
        return card != null && card.vendor == 0x1002 ? Math.Min(n,AmdThreadCap) : n;
    }
    int ThreadsNow() {
        int n = ShaderThreads(WorkersFor(warmFull,warmThenPlay == warmGame));
        return warmValue.ThreadsAllowed.HasValue && warmValue.ThreadsAllowed.Value > 0 ? Math.Min(n,warmValue.ThreadsAllowed.Value) : n;
    }
    ShaderTime TimeOf(int pipelines,bool complete,int threads) {
        return ShaderPace.Time(pipelines,complete,complete ? prefs.prepRate : prefs.essentialRate,threads,Environment.ProcessorCount);
    }
    ShaderTime ReadTime(GameEntry g) {
        return g != null && !demo && g.shaders != "ready" && Kept("reads|" + g.path,() => ReadsFirst(g,false)) ? ShaderTime.Of(ShaderPace.ReadLow,ShaderPace.ReadHigh,true) : default(ShaderTime);
    }
    ShaderTime ShaderTimeFor(GameEntry g,bool complete,int threads) {
        var time = ReadTime(g).Plus(TimeOf(ShaderPace.EssentialLeft(g),false,threads));
        return complete ? time.Plus(TimeOf(ShaderPace.CompleteLeft(g),true,threads)) : time;
    }
    internal ShaderTime ShaderTimeFor(GameEntry g,bool complete,string mode) {
        return ShaderTimeFor(g,complete,ShaderThreads(Precompile.Workers(Precompile.Intensity(mode),Environment.ProcessorCount)));
    }
    ShaderTime RunTime() {
        int threads = ThreadsNow();
        if (warmReading || warmChecking || warmValue.Total <= 0) return warmFull ? TimeOf(ShaderPace.CompleteLeft(warmGame),true,threads) : ShaderTimeFor(warmGame,false,threads);
        int left = Math.Max(0,warmValue.Total - warmValue.Done);
        if (WarmFinishing || warmValue.Done >= ShaderState.MostWhileRunning * warmValue.Total || StillNow() >= ShaderState.StillAfter) return default(ShaderTime);
        return ShaderPace.Left(TimeOf(left,warmFull,threads),warmClock.Rate,left,(double)warmValue.Done / warmValue.Total);
    }
    void TimeShaders(ShaderState s) {
        var g = s.Game;
        int calm = ShaderThreads(WorkersFor(s.EssentialReady,false));
        if (s.Running) s.Left = RunTime();
        else if (!s.EssentialReady) s.Left = ShaderTimeFor(g,false,calm);
        else if (s.Phase == ShaderPhase.World) s.Left = TimeOf(s.World,false,calm);
        else if (!ShaderState.CompleteDone(g)) s.Left = TimeOf(ShaderPace.CompleteLeft(g),true,calm);
        s.Wait = ShaderTimeFor(g,CompleteChosen,prefs.warmMode);
        if (!s.ThenPlay) { if (!s.EssentialReady) s.UntilPlay = s.Left; }
        else if (!s.Running) s.UntilPlay = warmSoon ? ShaderTimeFor(g,false,prefs.warmMode) : s.Wait;
        else if (s.Left.Known) s.UntilPlay = s.Complete || !CompleteChosen || warmSoon || ShaderState.CompleteDone(g) ? s.Left : s.Left.Plus(TimeOf(ShaderPace.CompleteLeft(g),true,ShaderThreads(WorkersFor(false,true))));
    }
    void LearnPace(bool complete) {
        double before = complete ? prefs.prepRate : prefs.essentialRate;
        double rate = ShaderPace.Learn(before,complete,warmPace.Made,warmPace.ThreadSeconds,Environment.ProcessorCount);
        if (complete) prefs.prepRate = rate; else prefs.essentialRate = rate;
    }
}
}
