// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.IO;
using System.Linq;

namespace Coroq {
// Post-session work shared by the launcher window (Shell.Launch) and headless --play:
// crash report discovery, crash fallbacks, session history, prep cadence and the games key.
internal static class SessionFollowUp {
    internal static void FindCrashReport(Shell.Crash crash,string home,DateTime started,JournalSession journal) {
        try {
            string path = null;
            if (journal != null)
                foreach (var line in journal.Lines.AsEnumerable().Reverse().Take(400)) {
                    int at = line.Text.IndexOf("crash report: ",StringComparison.OrdinalIgnoreCase);
                    if (at >= 0) { path = line.Text.Substring(at + 14).Trim().Trim('"'); break; }
                }
            if (path == null || !File.Exists(path)) {
                path = null;
                if (Directory.Exists(home)) {
                    var newest = new DirectoryInfo(home).GetFiles("crash-*.txt").Where(f => f.LastWriteTimeUtc >= started.AddSeconds(-5))
                        .OrderByDescending(f => f.LastWriteTimeUtc).FirstOrDefault();
                    if (newest != null) path = newest.FullName;
                }
            }
            if (path == null) return;
            crash.ReportPath = path;
            using (var reader = new StreamReader(new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.ReadWrite | FileShare.Delete),System.Text.Encoding.UTF8))
                Shell.ReadReport(crash,reader);
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
    }

    internal static bool MfgFallBack(Shell.Crash crash,string titleHome,bool on,bool forced,JournalSession journal,DateTime started,string home,Hardware hardware,Action touched) {
        var gpu = hardware == null ? null : hardware.Preferred;
        if (gpu != null && (DlssFgRtx2030.Card(null,gpu.RtxSeries) || gpu.RtxSeries >= 50)) return false;
        string cause = MfgUnlocker.FallbackCause(true,on,forced,journal.MfgAsked,journal.SceneAt,started + crash.Duration);
        if (cause == null) return false;
        try {
            if (!MfgUnlocker.TurnOff(titleHome,crash.Game,crash.EngineCode ?? crash.Code,crash.Status,cause,crash.ReportPath,home,DateTime.UtcNow)) return false;
        } catch (Exception e) {
            if (!Diagnostics.Unavailable(e)) throw;
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"MFG Unlocker could not be turned off after the stop: " + e.Message);
            return false;
        } finally { if (touched != null) touched(); }
        crash.MfgFallback = cause;
        return true;
    }

    internal static bool RouteFallBack(Shell.Crash crash,string titleHome,bool on,bool forced,JournalSession journal,DateTime started,string home,Action touched) {
        string cause = DlssFgRtx2030.FallbackCause(true,on,forced,journal.RouteTaken,journal.SceneAt,started + crash.Duration);
        if (cause == null) return false;
        try {
            if (!DlssFgRtx2030.TurnOff(titleHome,crash.Game,crash.EngineCode ?? crash.Code,crash.Status,cause,crash.ReportPath,home,DateTime.UtcNow)) return false;
        } catch (Exception e) {
            if (!Diagnostics.Unavailable(e)) throw;
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"DLSS frame generation on an RTX 20 or 30 could not be turned off after the stop: " + e.Message);
            return false;
        } finally { if (touched != null) touched(); }
        crash.RouteFallback = cause;
        return true;
    }

    internal static bool Fsr4FallBack(Shell.Crash crash,string titleHome,bool on,JournalSession journal,DateTime started,string home,Action touched) {
        string cause = MfgUnlocker.FallbackCause(true,on,Fsr4Fallback.Forced,journal.Fsr4Early,journal.SceneAt,started + crash.Duration);
        if (cause == null) return false;
        try {
            if (!Fsr4Fallback.TurnOff(titleHome,crash.Game,crash.EngineCode ?? crash.Code,crash.Status,cause,crash.ReportPath,home,DateTime.UtcNow)) return false;
        } catch (Exception e) {
            if (!Diagnostics.Unavailable(e)) throw;
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"FSR 4 could not be set back to Auto after the stop: " + e.Message);
            return false;
        } finally { if (touched != null) touched(); }
        crash.Fsr4Fallback = cause;
        return true;
    }

    static string ProgramVersion(string program) {
        try { return File.Exists(program) ? FileVersionInfo.GetVersionInfo(program).ProductVersion : null; }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return null; }
    }

    internal static string EngineVersion(Product.Receipt build,bool demo,string unknown) {
        if (demo) return "a8639551";
        try {
            string note = Path.Combine(Engine.Folder,"COMMIT.txt");
            if (File.Exists(note)) {
                var words = File.ReadAllText(note).Split(new[]{' ','\t','\r','\n'},StringSplitOptions.RemoveEmptyEntries);
                if (words.Length > 0 && System.Text.RegularExpressions.Regex.IsMatch(words[0],"^[0-9a-f]{7,40}$")) {
                    string commit = words[0].Substring(0,Math.Min(8,words[0].Length));
                    return words.Length > 1 && System.Text.RegularExpressions.Regex.IsMatch(words[1],"^kv[0-9]+[a-z]?$") ? words[1] + ", " + commit : commit;
                }
            }
        } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException)) throw; }
        string id = build != null ? build.patched_tree ?? "unknown" : "unknown";
        if (build != null && !String.IsNullOrEmpty(build.revision)) return (String.IsNullOrEmpty(build.name) ? "" : build.name + ", ") + build.revision.Substring(0,Math.Min(8,build.revision.Length));
        string version = id == "unknown" ? ProgramVersion(Product.EngineIn(Engine.Folder)) : null;
        return String.IsNullOrEmpty(version) ? (id == "unknown" ? unknown : id.Substring(0,Math.Min(12,id.Length))) : version;
    }

    internal static string GamesKey(Preferences prefs,Hardware hardware,string engineVersion) {
        var gpu = hardware != null ? hardware.Preferred : null;
        string cache = null;
        try { cache = CacheKeeper.Recorded(prefs.ActiveCache); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        return Product.Version + "|" + engineVersion + "|" + (gpu != null ? gpu.driver : "") + "|" + cache;
    }

    internal static void CountGame(GameEntry g,string console,string key) {
        if (g == null) return;
        g.On(console,delegate {
            if (g.gamesKey != key) { g.gamesKey = key; g.gamesSincePrep = 0; }
            g.gamesSincePrep++;
        });
    }

    internal static void RecordSession(string home,GameEntry g,DateTime started,bool crashed,int code,bool world,string console,GraphicsSettings graphics) {
        if (!SessionHistory.Enabled || g == null) return;
        SessionHistory.Add(LaunchDefaults.TitleFolder(home,g),SessionHistory.Of(started,DateTime.UtcNow - started,crashed,code,world,console,graphics));
    }
}
}
