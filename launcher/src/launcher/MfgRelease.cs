// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;
using System.Windows;

namespace Coroq {
internal sealed class MfgTried {
    public string release { get; set; }
    public int missed { get; set; }
    public string at { get; set; }
    internal bool Over { get { return missed >= MfgRelease.TriesOf(release); } }
    internal bool Valid { get { return MfgRelease.Judged(release) && missed >= 1 && missed <= MfgRelease.TriesOf(release) && at != null && at.Length <= 40; } }
}

internal static class MfgRelease {
    internal const string Field = "mfg_unlocker_version", Auto = "auto", Own = "own";
    internal const string Env = "COROQ_MFG_UNLOCKER_VERSION", GivenUpVariable = "COROQ_MFG_UNLOCKER_GIVEN_UP", FileVariable = "COROQ_MFG_UNLOCKER_FILE";
    internal const string Label = "menu.sw." + Field, GivenUpKey = Label + ".given_up", BuiltInKey = Label + ".built_in";
    internal const string OwnKey = Label + "." + Own, OwnNoteKey = OwnKey + ".note", OwnGivenUpKey = OwnKey + ".given_up";
    internal const string StreamlineEnv = "COROQ_FG_STREAMLINE", OwnStreamlineKey = OwnKey + ".streamline";
    internal static readonly string[] Releases = {"1.7.3","1.8.1"};
    const string Instead = ", chosen instead of ", OwnSaid = "the player's own file";
    static readonly Regex Taken = new Regex(@"^mfg unlocker\s+(?:(loading) (?:MFG Unlocker (\S+)|the player's (own) file) \(unofficial\) on this [^:,]+, chosen instead of \S+: "
        + @"|(?:MFG Unlocker (\S+)|the player's (own) file), chosen instead of \S+, was not loaded \()",RegexOptions.Compiled);

    internal static bool Judged(string release) { return release == Own || Releases.Contains(release); }
    internal static int TriesOf(string release) { return release == Own ? 1 : 2; }
    internal static bool StreamlineAsked(string value) { return new[]{"1","on","true","yes"}.Contains((value ?? "").Trim().ToLowerInvariant()); }
    internal static string OwnFile(GameEntry game) { return game != null && game.mfgFile != null && File.Exists(game.mfgFile) ? game.mfgFile : null; }
    internal static string Named(string words) { return (words ?? "").Split(',').Select(word => word.Trim()).LastOrDefault(word => Releases.Contains(word)); }
    internal static string HeldBy(Func<string,string> variable) {
        if (Named(variable(MfgUnlocker.Env)) != null) return MfgUnlocker.Env;
        return String.IsNullOrWhiteSpace(variable(Env)) ? null : Env;
    }
    internal static string Said(string raw,out bool loaded) {
        loaded = false;
        if (raw == null || raw.IndexOf(Instead,StringComparison.Ordinal) < 0) return null;
        string text = Journal.Clean(raw).Trim();
        var traced = MfgUnlocker.Traced.Match(text);
        if (traced.Success) text = traced.Groups[1].Value.Trim();
        var m = Taken.Match(text);
        if (!m.Success) return null;
        loaded = m.Groups[1].Success;
        string release = Enumerable.Range(2,4).Select(i => m.Groups[i]).First(found => found.Success).Value;
        return Judged(release) ? release : null;
    }
    internal static bool? Held(string tried,bool loaded,bool abnormal,DateTime? sceneAt,DateTime endedAt) {
        if (tried == null) return null;
        if (!loaded || abnormal && tried == Own || MfgUnlocker.FallbackCause(abnormal,true,false,true,sceneAt,endedAt) != null) return false;
        return sceneAt.HasValue ? (bool?)true : null;
    }
    internal static string ReportLine(string release,int missed,string why) {
        int tries = TriesOf(release);
        return "mfg unlocker version: " + (release == Own ? OwnSaid : release) + ", chosen in the settings, did not hold (" + missed + " of " + tries + ": " + why + ")"
            + (missed == tries ? ", set back to Auto for the next session by the launcher" : "");
    }
    internal static int Missed(string settingsHome,GameEntry game,string release,string why,string report,string logHome,DateTime now) {
        var g = GraphicsSettings.Load(settingsHome);
        if (g.ReadOnly || g.SwitchWord(Field) != release) return 0;
        var before = game.mfgTried;
        int tries = TriesOf(release), missed = before != null && before.release == release ? Math.Min(tries,before.missed + 1) : 1;
        if (missed == tries) { g.SetSwitch(Field,null); g.Save(settingsHome,"launcher"); }
        game.mfgTried = new MfgTried { release = release, missed = missed, at = now.ToUniversalTime().ToString("yyyy-MM-dd'T'HH:mm:ss'Z'",CultureInfo.InvariantCulture) };
        string line = ReportLine(release,missed,why);
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(logHome,line);
        MfgUnlocker.AppendToReport(report,line);
        return missed;
    }
    internal static string GivenUp(GameEntry game,GraphicsSettings g) {
        var mark = game == null ? null : game.mfgTried;
        return mark != null && mark.Over && g.SwitchWord(Field) == Auto ? mark.release : null;
    }
    internal static string Prepare(ProcessStartInfo start,GameEntry game,GraphicsSettings g) {
        string chosen = g.SwitchWord(Field);
        var mark = game.mfgTried;
        if (mark != null && (chosen == Auto ? !mark.Over : chosen != mark.release || mark.Over)) game.mfgTried = null;
        string release = GivenUp(game,g), file = OwnFile(game);
        if (release != null) start.EnvironmentVariables[GivenUpVariable] = release;
        else start.EnvironmentVariables.Remove(GivenUpVariable);
        if (file != null) start.EnvironmentVariables[FileVariable] = file;
        return release;
    }
    internal static bool FileGone(ProcessStartInfo start,GameEntry game,GraphicsSettings g) {
        return g.SwitchWord(Field) == Own && OwnFile(game) == null && String.IsNullOrWhiteSpace(start.EnvironmentVariables[FileVariable]);
    }
}

internal sealed partial class Shell {
    bool MfgReleaseEnded(Crash crash,GameEntry game,string titleHome,JournalSession journal,DateTime started) {
        string release = journal.MfgChosen;
        var ended = crash == null ? DateTime.UtcNow : started + crash.Duration;
        bool? held = MfgRelease.Held(release,journal.MfgChosenLoaded,crash != null,journal.SceneAt,ended);
        if (held != false) {
            if (held == true && game.mfgTried != null) { game.mfgTried = null; Persist(); }
            return false;
        }
        bool within = journal.SceneAt.HasValue && ended - journal.SceneAt.Value >= MfgUnlocker.AfterScene;
        string why = !journal.MfgChosenLoaded ? "not loaded" : "exit " + crash.Status + ", " + (within ? "in the world" : MfgUnlocker.Words(journal.SceneAt.HasValue ? "entering_world" : "before_world"));
        int missed = 0;
        try { missed = MfgRelease.Missed(titleHome,game,release,why,crash == null ? null : crash.ReportPath,home,DateTime.UtcNow); }
        catch (Exception e) {
            if (!Diagnostics.Unavailable(e)) throw;
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"MFG Unlocker's version could not be set back to Auto after the stop: " + e.Message);
        } finally { SharedWritten(); }
        if (missed == MfgRelease.TriesOf(release) && crash != null) crash.MfgGivenUp = release;
        if (missed > 0) Persist();
        return true;
    }
    void GenerationFallBack(Crash crash,string titleHome,bool mfgOn,bool mfgForced,bool routeOn,bool routeForced,bool releaseForced,JournalSession journal,DateTime started) {
        if (!releaseForced && MfgReleaseEnded(crash,crash.Game,titleHome,journal,started)) return;
        MfgFallBack(crash,titleHome,mfgOn,mfgForced,journal,started);
        RouteFallBack(crash,titleHome,routeOn,routeForced,journal,started);
    }
    string MfgGivenUpText(string release) { return release == MfgRelease.Own ? M(MfgRelease.OwnGivenUpKey) : GameMenu.Format(M(MfgRelease.GivenUpKey),release); }
    FrameworkElement MfgGivenUpNote(Crash crash) { return FallbackNote(M(MfgRelease.Label),MfgGivenUpText(crash.MfgGivenUp),null,null); }
    bool MfgReleaseFits(RowsNow n) {
        return UnlockerLine(n) != null || RouteLine(n) != null || MultipliesByItself(n) && n.Made.Dlss;
    }
    static bool MultipliesByItself(RowsNow n) { return n.Made.RtxSeries >= 50; }
    SettingRow MfgReleaseLine(RowsNow n,SwitchKey s) {
        if (!MultipliesByItself(n)) return KeyedLine(n,s.Key,s.Label);
        bool off = MfgUnlocker.ForcedOn(Environment.GetEnvironmentVariable(MfgUnlocker.Env)) == false;
        return Line(n,s.Key,M(s.Label),M(MfgRelease.BuiltInKey),EffectOf(s.Key)).Locked(off ? ForcedBy(MfgUnlocker.Env) : null);
    }
    bool MfgOwnFits { get { return CardHas(SwitchKeys.Find(MfgRelease.Field)); } }
    bool MfgOwnKnown { get { return MfgOwnFits && current != null && current.mfgFile != null; } }
    string[] MfgReleaseWords(RowsNow n,string[] words) {
        bool own = MfgOwnKnown || n.G.SwitchWord(MfgRelease.Field) == MfgRelease.Own, builtIn = MultipliesByItself(n);
        return words.Where(word => word == MfgRelease.Own ? own : word == MfgRelease.Auto || !builtIn).ToArray();
    }
    void MfgOwnSaid(RowsNow n,SettingRow row) {
        if (MfgOwnKnown && n.G.SwitchWord(MfgRelease.Field) == MfgRelease.Own) {
            row.Note(GameMenu.Format(M(MfgRelease.OwnNoteKey),Path.GetFileName(current.mfgFile)));
            if (n.Made.RtxSeries >= 40 && MfgRelease.StreamlineAsked(Environment.GetEnvironmentVariable(MfgRelease.StreamlineEnv))) row.Warns(GameMenu.Format(M(MfgRelease.OwnStreamlineKey),MfgRelease.StreamlineEnv));
        }
        if (MfgOwnFits && row.Lock == null && HeldApart(MfgRelease.Field,n) == null) row.Fixes(T("chooseFile"),delegate { ChooseUnlockerFile(n.G); });
    }
    internal static Func<string> UnlockerFileProbe;
    void ChooseUnlockerFile(GraphicsSettings g) {
        if (demo && UnlockerFileProbe == null || current == null) return;
        string path = null;
        if (UnlockerFileProbe != null) path = UnlockerFileProbe();
        else {
            var dialog = new Microsoft.Win32.OpenFileDialog { Filter = T("dllFilter") + " (*.dll)|*.dll", CheckFileExists = true, Title = M(MfgRelease.OwnKey) };
            if (dialog.ShowDialog(this) == true) path = dialog.FileName;
        }
        if (path == null) return;
        path = Files.Full(path);
        if (!Preferences.HookPath(path)) throw new Problem("folderLocal");
        string loader;
        var kind = Mods.Library(path) ? Mods.KindOf(path,out loader) : DllKind.Wrong;
        if (kind == DllKind.Wrong || kind == DllKind.Narrow) throw new Problem("modsRefusal",Path.GetFileName(path),T(kind == DllKind.Narrow ? "modsNarrow" : "modsBroken"));
        current.mfgFile = path; current.mfgTried = null; Persist();
        g.SetSwitch(MfgRelease.Field,MfgRelease.Own); SaveGraphics(g);
    }
    void MfgReleaseChosen() {
        if (current == null || current.mfgTried == null) return;
        current.mfgTried = null; Persist();
    }
}
}
