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
        return s.Percent.HasValue ? Percent(s.Percent.Value >= 1 ? 100 : Math.Floor(Math.Min(0.99,s.Percent.Value) * 100 + 1e-9)) : "";
    }
    string At(ShaderState s,string plain,string at) { return s.Percent.HasValue && s.Percent.Value >= 0.01 ? T(at,ShaderPercent(s)) : T(plain); }
    string ShaderTimeBrief(ShaderTime t) { return t.High >= 3600 ? MinutesText(Minutes(t.High)) : ShaderTimeText(t); }
    string ShaderTimeBare(ShaderTime t) { return t.High >= 3600 ? MinutesText(Minutes(t.High)) : ShaderTimeShort(t); }

    internal string ShaderWord(ShaderState s) {
        string plain = ShaderState.WordKey(s.Phase);
        switch (s.Phase) {
            case ShaderPhase.Preparing: return s.Step == ShaderStep.Finishing && !s.Percent.HasValue ? T("shadersFinishing") : At(s,plain,"playPreparing");
            case ShaderPhase.Paused: return At(s,plain,"shadersPausedAt");
            case ShaderPhase.Stalled: return T("warmIdle",Lasted(s.Still));
            case ShaderPhase.Stopped: return At(s,plain,"shadersStoppedAt");
            case ShaderPhase.Renewed: return T("shadersRenewed",Grouped(s.Renewed));
            case ShaderPhase.World: return T("shadersMore",Grouped(s.World));
            default: return T(plain);
        }
    }
    internal string ShaderRow(ShaderState s) {
        string key = ShaderState.RowKey(s.Phase);
        return s.Phase == ShaderPhase.Renewed || s.Phase == ShaderPhase.World || key == ShaderState.WordKey(s.Phase) ? ShaderWord(s) : T(key);
    }
    internal string ShaderSub(ShaderState s) {
        if (s.EssentialReady) return "";
        switch (s.Phase) {
            case ShaderPhase.ToPrepare: case ShaderPhase.Rebuild: case ShaderPhase.Queued:
                return s.UntilPlay.Known ? T("shadersFirstTime",ShaderTimeBare(s.UntilPlay)) : T("shadersFirst");
            case ShaderPhase.Preparing:
                return !s.ThenPlay || s.Stopping ? RunStep(s) : s.UntilPlay.Known ? T("playStartsIn",ShaderTimeBrief(s.UntilPlay)) : T("playStartsReady");
            case ShaderPhase.Stalled: case ShaderPhase.Paused: case ShaderPhase.Stopped: return ShaderWord(s);
            default: return "";
        }
    }
    string RunStep(ShaderState s) {
        if (s.Stopping || s.Step == ShaderStep.Finishing) return T("shadersFinishing");
        if (s.Step == ShaderStep.Reading || s.Step == ShaderStep.Counting) return Cap(T(s.Step == ShaderStep.Reading ? "shadersReading" : "shadersCounting"));
        return s.Still > 0 ? T("warmIdle",Lasted(s.Still)) : s.Left.Known ? Cap(T("shadersLeft",ShaderTimeBrief(s.Left))) : "";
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
    string NowNote { get { return T(Precompile.NeededFirst ? "playNowNeeded" : "playNowSub"); } }
    internal string ShaderActNote(ShaderAct act,GameEntry g) {
        switch (act) {
            case ShaderAct.PlayNow: return NowNote;
            case ShaderAct.PrepareThenPlay: return T(RestWaited(g) ? "prepareThenPlayComplete" : "prepareThenPlayEssential");
            case ShaderAct.PrepareRest: return T("prepareCompleteHint");
            case ShaderAct.Pause: return T("pauseHint");
            case ShaderAct.Cancel: return T("cancelShadersNote");
            default: return "";
        }
    }
}
}
