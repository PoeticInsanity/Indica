// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Threading.Tasks;

namespace Coroq {
internal sealed partial class Shell {
    static int Minutes(double seconds) { return (int)Math.Max(1,Math.Round(seconds / 60)); }
    string ShaderTimeShort(ShaderTime t) {
        if (!t.Known) return "";
        if (t.High < 60) return T("shaderUnderMinute");
        int low = Minutes(t.Low), high = Math.Max(low,Minutes(t.High));
        if (low == high) return MinutesText(high);
        return high < 60 ? T("shaderMinutes",low,high) : T("timeRange",MinutesText(low),MinutesText(high));
    }
    string MinutesText(int minutes) { return minutes < 60 ? T("shaderMinute",minutes) : Played(minutes * 60L); }
    internal string ShaderTimeText(ShaderTime t) {
        if (!t.Known) return "";
        return t.High < 60 || Minutes(t.Low) != Minutes(t.High) ? ShaderTimeShort(t) : T("aboutTime",ShaderTimeShort(t));
    }
    internal string ShaderPercent(ShaderState s) {
        return s.Percent.HasValue ? ((s.Percent.Value >= 1 ? 100 : Math.Floor(Math.Min(0.99,s.Percent.Value) * 100 + 1e-9)) / 100).ToString("P0",locale.Culture) : "";
    }
    string At(ShaderState s,string plain,string at) { return s.Percent.HasValue && s.Percent.Value >= 0.01 ? T(at,ShaderPercent(s)) : T(plain); }
    string Timed(ShaderTime t,string plain,string timed) { return t.Known ? T(timed,ShaderTimeText(t)) : T(plain); }

    internal string ShaderWord(ShaderState s) {
        switch (s.Phase) {
            case ShaderPhase.Unavailable: return T("shadersUnavailable");
            case ShaderPhase.ToPrepare: return T("shadersToPrepare");
            case ShaderPhase.Rebuild: return T("shadersToRebuild");
            case ShaderPhase.Queued: return T("queued");
            case ShaderPhase.Preparing: return s.Step == ShaderStep.Finishing && !s.Percent.HasValue ? T("shadersFinishing") : At(s,"shadersPreparing","playPreparing");
            case ShaderPhase.Paused: return At(s,"shadersPaused","shadersPausedAt");
            case ShaderPhase.Stalled: return T("warmIdle",Lasted(s.Still));
            case ShaderPhase.Stopped: return At(s,"shadersStopped","shadersStoppedAt");
            case ShaderPhase.World: return T("shadersMore",Grouped(s.World));
            case ShaderPhase.Partial: return T("shadersPartial");
            default: return T("shadersReady");
        }
    }
    internal string ShaderSub(ShaderState s) {
        switch (s.Phase) {
            case ShaderPhase.ToPrepare: return Timed(s.UntilPlay,"shadersFirst","shadersFirstTime");
            case ShaderPhase.Rebuild: return Timed(s.UntilPlay,"shadersAgainFirst","shadersAgainFirstTime");
            case ShaderPhase.Queued: return T("shadersTurn");
            case ShaderPhase.Preparing: return RunSub(s);
            case ShaderPhase.Stalled: return s.EssentialReady ? T("shadersRestOn") : ShaderWord(s);
            case ShaderPhase.Paused: return s.EssentialReady ? T("shadersRestPaused") : ShaderWord(s);
            case ShaderPhase.Stopped: return s.EssentialReady ? T("shadersRestStopped") : ShaderWord(s);
            case ShaderPhase.World: return ShaderWord(s);
            default: return "";
        }
    }
    string RunSub(ShaderState s) {
        if (s.Stopping || (s.Step == ShaderStep.Finishing && s.EssentialReady && !s.ThenPlay)) return T("shadersFinishing");
        if (s.ThenPlay) return Timed(s.UntilPlay,"shadersThenPlay","shadersThenPlayIn");
        if (s.EssentialReady) return s.Left.Known ? T("shadersCompleteIn",ShaderTimeShort(s.Left)) : T("shadersRestOn");
        string pass = s.Passes > 0 ? T("shadersPass",s.Pass,s.Passes) : null;
        string what = s.Step == ShaderStep.Reading ? T("shadersReading") : s.Step == ShaderStep.Counting ? T("shadersCounting")
            : s.Still > 0 ? T("warmIdle",Lasted(s.Still)) : s.Left.Known ? T("shadersLeft",ShaderTimeText(s.Left)) : null;
        return Cap(pass == null ? what ?? "" : what == null ? pass : pass + ", " + what);
    }
    string Lasted(int seconds) {
        if (seconds < 60) return T("etaSeconds",seconds);
        string whole = MinutesText(seconds / 60);
        return seconds % 60 == 0 || seconds >= 600 ? whole : whole + " " + T("etaSeconds",seconds % 60);
    }
    internal string ShaderActWord(ShaderAct act) {
        switch (act) {
            case ShaderAct.Play: return T("play");
            case ShaderAct.PlayNow: return T("playNow");
            case ShaderAct.PrepareThenPlay: return T("prepareThenPlay");
            case ShaderAct.Prepare: return T("prepareShaders");
            case ShaderAct.PrepareRest: return T("prepareComplete");
            case ShaderAct.Pause: return T("pause");
            case ShaderAct.Resume: return T("resume");
            case ShaderAct.Cancel: return T("cancel");
            case ShaderAct.Retry: return T("shadersRetry");
            default: return "";
        }
    }
    internal string ShaderActNote(ShaderAct act) {
        switch (act) {
            case ShaderAct.PlayNow: return T("playNowNote");
            case ShaderAct.PrepareThenPlay: return T(CompleteChosen ? "prepareThenPlayComplete" : "prepareThenPlayEssential");
            case ShaderAct.PrepareRest: return T("prepareCompleteHint");
            case ShaderAct.Pause: return T("pauseHint");
            case ShaderAct.Cancel: return T("cancelShadersNote");
            default: return "";
        }
    }

    internal long? ShaderCacheBytes { get; private set; }
    internal event Action ShaderCacheMeasured;
    Task<long> cacheWeighing;
    internal async void MeasureShaderCache() {
        if (demo || cacheWeighing != null) return;
        string cache = prefs.ActiveCache;
        cacheWeighing = Task.Run(() => StoreClean.ShadersIn(cache));
        try { ShaderCacheBytes = await cacheWeighing; }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        finally { cacheWeighing = null; }
        if (ShaderCacheMeasured != null) ShaderCacheMeasured();
    }
}
}
