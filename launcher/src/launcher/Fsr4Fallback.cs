// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Globalization;
using System.Linq;
using System.Windows;

namespace Coroq {
internal static class Fsr4Fallback {
    internal const string Field = "fsr_version";
    internal const string Four = "4", Light = "4-light";
    internal const string Line = ProductNames.State + "fsr4 early", Refused = ProductNames.State + "fsr4 refused";

    internal static bool Asks(string word) { return word == Four || word == Light; }
    internal static bool On(GraphicsSettings g) { return Asks(g.SwitchWord(Field)); }
    internal static bool Forced { get { return SwitchKeys.Forced(SwitchKeys.Find(Field)) != null; } }
    internal static string ReportLine(string status,string cause) {
        return "fsr 4 fallback: the FSR version set back to Auto for the next session by the launcher (exit " + status + ", " + MfgUnlocker.Words(cause) + ")";
    }
    internal static bool TurnOff(string settingsHome,GameEntry game,int code,string status,string cause,string report,string logHome,DateTime now) {
        var g = GraphicsSettings.Load(settingsHome);
        if (g.ReadOnly || !On(g)) return false;
        string choice = g.SwitchWord(Field);
        g.SetSwitch(Field,null); g.Save(settingsHome,"launcher");
        if (game != null) game.fsr4Fallback = new MfgFallback { at = now.ToUniversalTime().ToString("yyyy-MM-dd'T'HH:mm:ss'Z'",CultureInfo.InvariantCulture), code = code, cause = cause, choice = choice };
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(logHome,"FSR 4 set back to Auto for the next session of this game: the session with it stopped " + MfgUnlocker.Words(cause) + " (exit " + status + ")");
        MfgUnlocker.AppendToReport(report,ReportLine(status,cause));
        return true;
    }
    internal static string Chosen(GameEntry game) { return game != null && game.fsr4Fallback != null && game.fsr4Fallback.choice != null ? game.fsr4Fallback.choice : Four; }
    internal static void Reactivate(string settingsHome,GameEntry game) {
        var g = GraphicsSettings.Load(settingsHome);
        if (!g.ReadOnly) { g.SetSwitch(Field,Chosen(game)); g.Save(settingsHome,"launcher"); }
        if (game != null) game.fsr4Fallback = null;
    }
    internal static MfgFallback Shown(GameEntry game,GraphicsSettings g) {
        return game != null && game.fsr4Fallback != null && !On(g) ? game.fsr4Fallback : null;
    }
}

internal sealed partial class Shell {
    static string Fsr4FallbackKey(string cause) { return cause == "entering_world" ? "fsr4FallbackEntering" : "fsr4FallbackBefore"; }
    void Fsr4FallBack(Crash crash,string titleHome,bool on,JournalSession journal,DateTime started) {
        string cause = MfgUnlocker.FallbackCause(true,on,Fsr4Fallback.Forced,journal.Fsr4Early,journal.SceneAt,started + crash.Duration);
        if (cause == null) return;
        try {
            if (!Fsr4Fallback.TurnOff(titleHome,crash.Game,crash.EngineCode ?? crash.Code,crash.Status,cause,crash.ReportPath,home,DateTime.UtcNow)) return;
        } catch (Exception e) {
            if (!Diagnostics.Unavailable(e)) throw;
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"FSR 4 could not be set back to Auto after the stop: " + e.Message);
            return;
        } finally { SharedWritten(); }
        crash.Fsr4Fallback = cause;
        Persist();
    }
    void Fsr4Reactivate(GameEntry game) {
        if (demo) { if (demoGraphics != null) demoGraphics.SetSwitch(Fsr4Fallback.Field,Fsr4Fallback.Chosen(game)); if (game != null) game.fsr4Fallback = null; return; }
        try { Fsr4Fallback.Reactivate(game != null ? TitleHome(game) : SettingsHome,game); } finally { SharedWritten(); }
        Persist();
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"FSR 4 turned on again by the player for the next session");
    }
    FrameworkElement Fsr4FallbackNote(Crash crash) {
        return FallbackNote("FSR 4",T(Fsr4FallbackKey(crash.Fsr4Fallback)),"fsr4Reactivated",delegate { Fsr4Reactivate(crash.Game); crash.Fsr4Fallback = null; });
    }
    void Fsr4Kept(SettingRow row,GraphicsSettings g) {
        var mark = Fsr4Fallback.Shown(current,g);
        if (mark == null) return;
        row.Warns(T(Fsr4FallbackKey(mark.cause)));
        if (!Fsr4Fallback.Forced) row.Fixes(T("mfgReactivate"),delegate { Fsr4Reactivate(current); RefreshSection(); });
    }
    void Fsr4Chosen() {
        if (current == null || current.fsr4Fallback == null) return;
        current.fsr4Fallback = null; Persist();
    }
    bool Fsr4Elsewhere(RowsNow n,string key) {
        return key == Fsr4Fallback.Field && (n.G.SwitchWord(key) != "auto" || ConfigReasons.Fsr4Runs(n.Caps,Fsr4Fallback.Light) == true);
    }
    void Fsr4Models(RowsNow n,SettingRow row,SwitchKey s,string[] order) {
        string advised = ConfigReasons.Fsr4Advised(SettingsGpu,n.Caps);
        if (Fsr4Fallback.Shown(current,n.G) == null) {
            if (advised != null) row.Note(GameMenu.Format(M("menu.sw.fsr_version.advice"),SwitchChoice(s,advised)));
            else if (ConfigReasons.Fsr4Untried(n.Caps)) row.Note(M("menu.sw.fsr_version.untried"));
        }
        row.Without(order.Select(w => ConfigReasons.Fsr4Runs(n.Caps,w) == false ? M("menu.dlss_rr.why.not_available") : null).ToArray());
    }
    void Fsr4ToChoose(RowsNow n,SettingRow row) {
        var s = SwitchKeys.Find(Fsr4Fallback.Field);
        string model = ConfigReasons.Fsr4Advised(SettingsGpu,n.Caps) ?? Fsr4Fallback.Four;
        row.Note(GameMenu.Format(M("upscaler.status.fsr4_to_choose"),M(s.Label)));
        if (!Fsr4Fallback.Forced) row.Fixes(T("fsr4Use",SwitchChoice(s,model)),delegate { n.G.SetSwitch(s.Key,model); SaveGraphics(n.G); });
    }
}
}
