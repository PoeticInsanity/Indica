// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Threading.Tasks;

namespace Coroq {
internal static class WindowsCache {
    internal const string Switch = "COROQ_PREP_WINDOWS_CACHE", Cause = "emptied";
    static readonly string[] Answers = {"check-answer-essential.txt","check-answer.txt"};
    const string Least = "least ";

    internal static DateTime? Emptied(string cache,string console) {
        if (!Product.Enabled(Switch)) return null;
        try {
            string folder = Path.Combine(Engine.CacheFor(cache,console),"pipelines",console);
            var last = Answers.Select(name => new FileInfo(Path.Combine(folder,name))).Where(f => f.Exists).OrderByDescending(f => f.LastWriteTimeUtc).FirstOrDefault();
            string least = last == null ? null : File.ReadLines(last.FullName).FirstOrDefault(line => line.StartsWith(Least,StringComparison.Ordinal));
            return least != null && HoldsLess(least.Substring(Least.Length)) ? last.LastWriteTimeUtc : (DateTime?)null;
        } catch (Exception e) {
            if (Diagnostics.Unavailable(e) || e is ArgumentException || e is NotSupportedException) return null;
            throw;
        }
    }
    static bool HoldsLess(string least) {
        int at = least.IndexOf(' ');
        long bytes;
        if (at < 0 || !Int64.TryParse(least.Substring(0,at),NumberStyles.None,CultureInfo.InvariantCulture,out bytes)) return false;
        var now = new FileInfo(Confined.Unprefixed(least.Substring(at + 1)));
        return !now.Exists || now.Length < bytes;
    }
}

internal sealed partial class Shell {
    static readonly TimeSpan EmptiedEvery = TimeSpan.FromMinutes(1);
    readonly Dictionary<string,DateTime> emptiedSeen = new Dictionary<string,DateTime>();
    readonly List<GameEntry> emptied = new List<GameEntry>();
    GameEntry emptiedLook;
    DateTime emptiedAt = DateTime.MinValue;

    async void LookForEmptied(bool now = false) {
        if (demo || CliRun != null || startsGame || playing || (BackgroundProbe == null && !(Product.PreloadAllowed && Precompile.Available))) return;
        if (!now && DateTime.UtcNow - emptiedAt < EmptiedEvery) return;
        var consoles = prefs.library.Where(g => g.shaders == "ready").Select(g => PrepConsole(g)).Distinct().ToList();
        if (consoles.Count == 0) return;
        emptiedAt = DateTime.UtcNow;
        string cache = prefs.ActiveCache;
        Dictionary<string,DateTime?> found;
        try { found = await Task.Run(() => consoles.ToDictionary(c => c,c => WindowsCache.Emptied(cache,c))); }
        catch (Exception e) { ShadersLog("Windows' shader cache not looked at (" + e.GetType().Name + "): " + e.Message); return; }
        foreach (string console in consoles.Where(c => found[c].HasValue)) {
            DateTime seen;
            if (emptiedSeen.TryGetValue(console,out seen) && seen == found[console].Value) continue;
            emptiedSeen[console] = found[console].Value;
            emptied.AddRange(prefs.library.Where(g => g.shaders == "ready" && PrepConsole(g) == console && !emptied.Contains(g)).ToList());
        }
        if (emptied.Count > 0) Guard(delegate { GoOnPreparing(); });
    }
    GameEntry NextEmptied() {
        emptied.RemoveAll(g => g.shaders != "ready" || !prefs.library.Contains(g));
        return emptied.FirstOrDefault(g => !g.prepPaused && !bgHeld.Contains(g) && !WarmRetry.Blocked(g,false,Product.Version) && File.Exists(g.path));
    }
    void TakeEmptied(GameEntry g) {
        emptiedLook = g;
        if (g == null) return;
        emptied.Remove(g);
        ShadersLog("Windows' shader cache holds less than when the shaders of " + g.Title + " were prepared: what is left to prepare is counted (" + WindowsCache.Switch + "=0: not looked at)");
    }
    bool TellEmptied(GameEntry g,int left) {
        bool mine = AutoPrepareAllowed && g.preload;
        var games = new List<GameEntry> { g };
        Outdate(g,WindowsCache.Cause); g.autoPrepare = mine;
        Guard(Persist);
        ShadersLog("Windows emptied its shader cache: " + left + " shaders of " + g.Title + (mine ? " prepared again in the background" : " to prepare again"));
        ReportOutdated(mine ? new List<GameEntry>() : games,true,mine ? games : null);
        return mine;
    }
}
}
