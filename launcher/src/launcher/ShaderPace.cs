// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Threading.Tasks;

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
    internal ShaderTime Part(double share) { return Of(Low * share,High * share,Measured); }
    internal ShaderTime Under(ShaderTime shown) { return !Known || !shown.Known || Low > 2 * shown.High ? this : Of(Math.Min(Low,shown.Low),Math.Min(High,shown.High),Measured); }
}

internal static class ShaderPace {
    internal const double EssentialThread = 0.85, EssentialMade = 0.83, CompleteThread = 11, Spread = 1.5, LearnShare = 0.1, ModelShare = 0.3, FollowSlack = 30;
    internal const double LongestRest = 600, SlowestPart = 0.2, FastestPart = 1.25;
    internal const int TypicalEssential = 11100, TypicalPipelines = 104000, LeastMade = 50;
    internal const double ReadLow = 20, ReadHigh = 60, NeededShare = 0.38, NeededWork = 0.5;
    static readonly double[] Made = { 0, 0.0002, 0.0025, 0.006, 0.011, 0.0215, 0.032, 0.0445, 0.069, 0.175, 0.45, 0.77, 0.95, 1 };
    static readonly double[] Spent = { 0, 0.04, 0.085, 0.127, 0.167, 0.25, 0.334, 0.417, 0.5, 0.665, 0.79, 0.89, 0.985, 1 };

    internal static int Threads(string mode,int processors) {
        int all = Math.Max(1,processors), workers = Precompile.Workers(mode,all);
        return workers <= 0 ? all : Math.Min(all,workers);
    }
    internal static int CardThreads(int vendor,long ram,int threads,int processors) {
        long gib = ram <= 0 ? 32 : (ram + (1L << 30) - 1) >> 30;
        if (vendor == 0x8086) return Math.Min(threads,gib <= 16 ? 3 : gib <= 24 ? 4 : 6);
        if (vendor != 0x1002) return threads;
        int programs = gib <= 16 ? 2 : gib <= 24 ? 3 : Math.Max(2,Math.Min(8,processors / 4));
        return Math.Min(threads,programs * Shell.AmdThreadCap);
    }
    static bool Known(double measured) { return measured > 0 && !Double.IsInfinity(measured); }
    internal static double Rate(bool complete,double measured,int processors,double rest = 0) {
        if (Known(measured)) return measured;
        return complete && Known(rest) ? rest : (complete ? CompleteThread : EssentialThread) * Math.Max(1,processors);
    }
    internal static double RestAfter(double essential,int processors) {
        if (!Known(essential)) return 0;
        int all = Math.Max(1,processors);
        return CompleteThread * all * Math.Max(SlowestPart,Math.Min(FastestPart,essential / (EssentialMade * all)));
    }
    internal static ShaderTime Time(int pipelines,bool complete,double measured,int threads,int processors,double rest = 0) {
        if (pipelines <= 0) return default(ShaderTime);
        int all = Math.Max(1,processors);
        double seconds = pipelines / (Rate(complete,measured,all,rest) * Math.Max(1,Math.Min(all,threads)) / all);
        return ShaderTime.Of(seconds,Known(measured) ? seconds : seconds * Spread,Known(measured));
    }
    internal static ShaderTime Renewed(long work,int longest,int threads) {
        double seconds = Math.Max((double)longest,(double)work / Math.Max(1,threads)) / 1000;
        return ShaderTime.Of(seconds,seconds * Spread,false);
    }
    internal static double Learn(double measured,bool complete,int made,double threadSeconds,int processors,double rest = 0) {
        if (made < LeastMade || threadSeconds <= 0) return measured;
        double before = Rate(complete,measured,processors,rest), seen = made / threadSeconds * Math.Max(1,processors);
        double weight = made / (made + LearnShare * (complete ? TypicalPipelines : TypicalEssential));
        return before + (seen - before) * weight;
    }
    internal static ShaderTime Left(ShaderTime before,double? seen,int left,double share) {
        if (left <= 0) return default(ShaderTime);
        if (!seen.HasValue || seen.Value <= 0) return before;
        double now = left / seen.Value, weight = Math.Max(0,Math.Min(1,share / LearnShare));
        return ShaderTime.Of(before.Low + (now - before.Low) * weight,before.High + (now - before.High) * weight,before.Measured || weight >= 1);
    }
    internal static double SpentAt(double made) {
        if (!(made > 0)) return 0;
        if (made >= 1) return 1;
        int i = 1;
        while (made > Made[i]) i++;
        return Spent[i - 1] + (Spent[i] - Spent[i - 1]) * (made - Made[i - 1]) / (Made[i] - Made[i - 1]);
    }
    internal static double Share(bool complete,int done,int total) {
        double made = total <= 0 ? 0 : (double)done / total;
        return complete ? made : SpentAt(made);
    }
    internal static ShaderTime LongestFirst(ShaderTime whole,double seconds,double from,double now) {
        if (!whole.Known) return whole;
        double at = SpentAt(now), seen = Math.Max(0,at - SpentAt(from));
        Func<double,double> left = all => (all * ModelShare + Math.Max(0,seconds)) / (ModelShare + seen) * (1 - at);
        return ShaderTime.Of(left(whole.Low),left(whole.High),whole.Measured || seen >= 0.5);
    }
    internal static bool Follows(ShaderTime whole,double seconds,double from,double now) {
        return from <= 0 || seconds <= FollowSlack + 2 * whole.High * Math.Max(0,SpentAt(now) - SpentAt(from));
    }
    internal static int Worth(int whole,int from,int now) {
        return whole <= 0 || now <= from ? 0 : (int)Math.Round(whole * (SpentAt((double)now / whole) - SpentAt((double)from / whole)));
    }

    internal static int EssentialLeft(GameEntry g) {
        if (g == null) return TypicalEssential;
        if (g.shaders == "ready") return 0;
        int total = ShaderState.EssentialTotal(g);
        return total > 0 ? total - ShaderState.EssentialDone(g) : TypicalEssential;
    }
    internal static int NeededLeft(GameEntry g) {
        int left = EssentialLeft(g), total = Math.Max(left,ShaderState.EssentialTotal(g));
        return Math.Max(0,(int)Math.Ceiling((total * NeededShare - (total - left)) * NeededWork / NeededShare));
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
    internal int Worth(int before,int total) { return at < 0 ? 0 : ShaderPace.Worth(before + total,before + first,before + last); }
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
    internal static Func<int> ProcessorsProbe;
    static int Processors { get { return ProcessorsProbe != null ? ProcessorsProbe() : Environment.ProcessorCount; } }

    int ShaderThreads(int workers) {
        int all = Math.Max(1,Processors), n = workers <= 0 ? all : Math.Min(all,workers);
        var pc = demo ? null : CurrentHardware();
        return pc == null || pc.Preferred == null ? n : ShaderPace.CardThreads(pc.Preferred.vendor,pc.ram ?? 0,n,all);
    }
    int ThreadsNow() {
        int n = ShaderThreads(WorkersFor(warmFull,warmThenPlay == warmGame));
        return warmValue.ThreadsAllowed.HasValue && warmValue.ThreadsAllowed.Value > 0 ? Math.Min(n,warmValue.ThreadsAllowed.Value) : n;
    }
    ShaderTime TimeOf(int pipelines,bool complete,int threads) {
        return ShaderPace.Time(pipelines,complete,complete ? prefs.prepRate : prefs.essentialRate,threads,Processors,prefs.restRate);
    }
    ShaderTime ReadTime(GameEntry g) {
        return g != null && !demo && g.shaders != "ready" && Kept("reads|" + g.path,() => ReadsFirst(g,false)) ? ShaderTime.Of(ShaderPace.ReadLow,ShaderPace.ReadHigh,true) : default(ShaderTime);
    }
    ShaderTime LongestFirstTime(int whole,int from,int done,double seconds,int threads) {
        return whole <= 0 || done >= whole ? default(ShaderTime) : ShaderPace.LongestFirst(TimeOf(whole,false,threads),seconds,(double)from / whole,(double)done / whole);
    }
    bool LongestAreFirst(int whole,int from,int done,double seconds,int threads) {
        return warmScoped && whole > 0 && ShaderPace.Follows(TimeOf(whole,false,threads),seconds,(double)from / whole,(double)done / whole);
    }
    ShaderTime EssentialTimeFor(GameEntry g,int threads) {
        int left = ShaderPace.EssentialLeft(g), whole = Math.Max(left,ShaderState.EssentialTotal(g));
        return LongestFirstTime(whole,whole - left,whole - left,0,threads);
    }
    ShaderTime ShaderTimeFor(GameEntry g,bool complete,int threads) {
        var time = ReadTime(g).Plus(EssentialTimeFor(g,threads)).Plus(RenewedTime(g,threads));
        return complete ? time.Plus(TimeOf(ShaderPace.CompleteLeft(g),true,threads)) : time;
    }
    internal ShaderTime ShaderTimeFor(GameEntry g,bool complete,string mode) {
        return ShaderTimeFor(g,complete,ShaderThreads(Precompile.Workers(Precompile.Intensity(mode),Processors)));
    }
    ShaderTime RestTime(GameEntry g) { return TimeOf(ShaderPace.CompleteLeft(g),true,ShaderThreads(WorkersFor(false,true))); }
    internal bool RestWaited(GameEntry g) {
        return CompleteChosen && (prefs.prepLevel == "complete" || (g.shaders == "ready" && !RenewedShaders.Left(g)) || RestTime(g).High <= ShaderPace.LongestRest);
    }
    ShaderTime NeededTimeFor(GameEntry g) {
        return ReadTime(g).Plus(TimeOf(ShaderPace.NeededLeft(g),false,ShaderThreads(0)));
    }
    ShaderTime warmShown;
    WarmClock warmShownOn;
    int warmShownThreads;
    ShaderTime RunTime() {
        int threads = ThreadsNow();
        var time = RunTime(threads);
        if (!time.Known || warmValue.Total <= 0) return time;
        if (warmClock != warmShownOn || threads != warmShownThreads) warmShown = default(ShaderTime);
        warmShownOn = warmClock; warmShownThreads = threads;
        return warmShown = time.Under(warmShown);
    }
    ShaderTime RunTime(int threads) {
        if (ReadsForPlay(warmGame)) return NeededTimeFor(warmGame);
        if (warmReading || warmChecking || warmValue.Total <= 0) return warmFull ? TimeOf(ShaderPace.CompleteLeft(warmGame),true,threads) : ShaderTimeFor(warmGame,false,threads);
        int left = Math.Max(0,warmValue.Total - warmValue.Done);
        if (WarmFinishing || warmValue.Done >= ShaderState.MostWhileRunning * warmValue.Total || StillNow() >= ShaderState.StillAfter) return default(ShaderTime);
        double share = (double)warmValue.Done / warmValue.Total;
        if (warmRenews) return ShaderPace.Left(RenewedTime(warmGame,threads).Part(1 - share),warmClock.Rate,left,share);
        int whole = warmBefore + warmValue.Total, done = warmBefore + warmValue.Done;
        double seconds = (Now - warmStart).TotalSeconds;
        if (LongestAreFirst(whole,warmBefore,done,seconds,threads)) return LongestFirstTime(whole,warmBefore,done,seconds,threads);
        return ShaderPace.Left(TimeOf(left,warmFull,threads),warmClock.Rate,left,share);
    }
    void TimeShaders(ShaderState s) {
        var g = s.Game;
        int calm = ShaderThreads(WorkersFor(s.EssentialReady,false));
        if (s.Running) s.Left = RunTime();
        else if (!s.EssentialReady) s.Left = ShaderTimeFor(g,false,calm);
        else if (s.Phase == ShaderPhase.Renewed) s.Left = RenewedTime(g,calm).Plus(TimeOf(s.World,false,calm));
        else if (s.Phase == ShaderPhase.World) s.Left = TimeOf(s.World,false,calm);
        else if (!ShaderState.CompleteDone(g)) s.Left = TimeOf(ShaderPace.CompleteLeft(g),true,calm);
        s.Wait = ShaderTimeFor(g,s.ThenPlay ? CompleteChosen && !warmSoon : RestWaited(g),prefs.warmMode);
        if (!s.ThenPlay) { if (!s.EssentialReady) s.UntilPlay = s.Left; }
        else if (!s.Running) s.UntilPlay = s.Wait;
        else if (s.Left.Known) s.UntilPlay = s.Complete || !CompleteChosen || warmSoon || ReadsForPlay(g) || ShaderState.CompleteDone(g) ? s.Left : s.Left.Plus(RestTime(g));
    }
    void LearnPace(bool complete,bool ended) {
        double before = complete ? prefs.prepRate : prefs.essentialRate;
        int made = complete ? warmPace.Made : warmPace.Worth(warmBefore,warmValue.Total);
        double rate = ShaderPace.Learn(before,complete,made,warmPace.ThreadSeconds,Processors,prefs.restRate);
        if (complete) prefs.prepRate = rate; else prefs.essentialRate = rate;
        if (!complete && ended && made >= ShaderPace.LeastMade) prefs.restRate = ShaderPace.RestAfter(rate,Processors);
        if (made >= ShaderPace.LeastMade && warmPace.ThreadSeconds > 0) ShadersLog(ThreadPace.Ended(complete,made,warmPace.ThreadSeconds,warmTrial));
    }
    ThreadPace.Trial warmTrial;
    async Task TryThread() {
        warmTrial = default(ThreadPace.Trial);
        if (demo || !Diagnostics.Enabled || ThreadPace.Probe == null && Precompile.RunProbe != null) return;
        warmTrial = await Task.Run(ThreadPace.Probe ?? ThreadPace.Measure);
        ShadersLog(ThreadPace.Began(warmTrial,Environment.ProcessorCount));
    }
}
}
