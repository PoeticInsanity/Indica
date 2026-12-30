// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed class LostCard {
    internal const string Mark = "dred-next-session.txt", ByItself = "COROQ_DRED_SESSIONS", LeftForLater = "COROQ_AFTER_LOSS";
    const string Ours = "ours: ";
    static readonly char[] Between = { ' ' };
    internal string Line;
    internal bool Flow = true, Shaders = true;
    internal static LostCard Read(string home) {
        if (String.IsNullOrEmpty(home) || GpuMarkers.EngineRuns()) return null;
        string path = Path.Combine(home,Mark);
        string[] lines;
        try {
            if (!File.Exists(path)) return null;
            Files.NoLinks(path);
            lines = File.ReadLines(path).Take(2).Select(l => l.Trim()).ToArray();
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return null; }
        string line = lines.FirstOrDefault() ?? "";
        if (line.Contains(", traced ") && !line.EndsWith(", traced 0",StringComparison.Ordinal)) return null;
        var lost = new LostCard { Line = line.Length == 0 ? "(empty)" : line.Length > 120 ? line.Substring(0,120) : line };
        if (lines.Length > 1 && lines[1].StartsWith(Ours,StringComparison.Ordinal)) {
            var ran = lines[1].Substring(Ours.Length).Split(Between,StringSplitOptions.RemoveEmptyEntries);
            if (ran.Length > 0 && ran.All(w => w == "flow" || w == "shaders" || w == "none")) { lost.Flow = ran.Contains("flow"); lost.Shaders = ran.Contains("shaders"); }
        }
        return lost;
    }
    internal static bool TracedAnyway(Gpu card) { return card != null && card.vendor == 0x8086; }
    internal static void LeaveForLater(ProcessStartInfo start) {
        if (String.IsNullOrEmpty(start.EnvironmentVariables[LeftForLater])) start.EnvironmentVariables[LeftForLater] = "0";
    }
}
internal sealed partial class Shell {
    string lostCardAnswered;
    bool LossGate(GameEntry g,bool playNow,BenchRun run) {
        if (demo || run != null || CliRun != null || overlay == null || prefs.cardDiagnostics || Product.CleanEngineEnvironment
            || !String.IsNullOrEmpty(Environment.GetEnvironmentVariable(LostCard.ByItself))) return false;
        var lost = LostCard.Read(home);
        var card = SettingsGpu;
        if (lost == null || lost.Line == lostCardAnswered || LostCard.TracedAnyway(card)) return false;
        bool flow = lost.Flow && GraphicsSettings.Load(TitleHome(g)).SwitchWord(SwitchKeys.MiddleImage) == "auto"
            && !ExtraFramesLostTwice(home,card == null ? null : card.driver);
        AskAfterLoss(flow,lost.Shaders,GenerationPaused(home,card,GraphicsSettings.Load(TitleHome(g))),traced => {
            lostCardAnswered = lost.Line;
            if (traced) { prefs.cardDiagnostics = true; Persist(); }
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"The last session lost the graphics card (" + lost.Line + "): the player chose "
                + (traced ? "one session with diagnostics" : "to play normally"));
            Launch(g,playNow,run);
        });
        return true;
    }
    void AskAfterLoss(bool flow,bool shaders,bool generation,Action<bool> answer) {
        var paused = new[]{ flow ? M("menu.sw.middle_image") : null, shaders ? T("lostCardShaders") : null }.Where(s => s != null).ToArray();
        string body = T("lostCardBody");
        if (paused.Length > 0) body = T("lostCardPaused",String.Join(Comma,paused)) + "\n" + body;
        if (generation) body = T("pair",M("panel.frame_generation"),M("menu.fg_lost")) + "\n" + body;
        Ask(T("lostCardTitle"),body,T("lostCardPlay"),() => answer(false),false,() => answer(true),T("lostCardTrace"),null,false,560);
    }
    internal const string RunningMark = "session-running.txt";
    internal const string ExtraFramesMark = "extra-frames-lost.txt", GenerationMark = "generation-lost.txt";
    internal static bool ExtraFramesLostTwice(string home,string driver) { return LostTwice(home,driver,ExtraFramesMark,"COROQ_MIDDLE_IMAGE_LOSSES",""); }
    internal static bool GenerationPaused(string home,Gpu card,GraphicsSettings g) {
        return card != null && g.FrameGeneration != "off" && LostTwice(home,card.driver,GenerationMark,"COROQ_FG_LOSSES",", with " + (g.FrameGenerator ?? "auto"));
    }
    static bool LostTwice(string home,string driver,string mark,string variable,string with) {
        int lost, enough;
        if (!Int32.TryParse((Environment.GetEnvironmentVariable(variable) ?? "").Trim(),out enough) || enough < 0) enough = 2;
        if (String.IsNullOrEmpty(home) || String.IsNullOrEmpty(driver) || enough == 0) return false;
        string path = Path.Combine(home,mark);
        try {
            if (!File.Exists(path)) return false;
            Files.NoLinks(path);
            string line = (File.ReadLines(path).FirstOrDefault() ?? "").Trim(), pc = "coroq " + Product.Version + ", driver " + driver + ", lost ";
            if (!line.StartsWith(pc,StringComparison.Ordinal) || !line.EndsWith(with,StringComparison.Ordinal)) return false;
            string times = with.Length > 0 ? line.Substring(pc.Length).Split(',')[0] : line.Substring(pc.Length);
            return Int32.TryParse(times,out lost) && lost >= Math.Max(2,enough);
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return false; }
    }
    string unfinishedSaid;
    internal static string UnfinishedSession(string home) {
        if (String.IsNullOrEmpty(home) || GpuMarkers.EngineRuns()) return null;
        string path = Path.Combine(home,RunningMark);
        try {
            if (!File.Exists(path)) return null;
            Files.NoLinks(path);
            string line = File.ReadLines(path).FirstOrDefault();
            line = (line ?? "").Trim();
            if (line.Length > 120) line = line.Substring(0,120);
            return line.Length > 0 ? line : "(empty)";
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return null; }
    }
    void CheckUnfinished(bool atStart) {
        if (demo) return;
        string line = UnfinishedSession(home);
        if (line == null || line == unfinishedSaid) return;
        unfinishedSaid = line;
        Diagnostics.LauncherLog(home,"The last session did not end cleanly (" + RunningMark + ": " + line
            + "): its engine.1.log and gpu-markers-previous.txt go with the next report");
        if (!atStart) return;
        string advice = TimeoutAdvice(PcReadiness.Timeouts(),locale);
        Toast(T("lastSessionUnfinished"),advice,"info",Btn(T("reportIssue"),delegate { ShowReport(null,true); },"Button",GlyphOf(0xE9D9)),advice != null);
    }
    internal static string TimeoutAdvice(PcFacts facts,Locale l) {
        var row = PcReadiness.Rows(facts,l,null,null,new string[0]).FirstOrDefault(r => r.Key == "tdr");
        return row == null ? null : row.Advice;
    }
}
}
