// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class RenewedShaders {
    internal const string Switch = "COROQ_SHADER_GENERATION", FileName = "shader-generation.txt";
    internal static bool Enabled { get { return Environment.GetEnvironmentVariable(Switch) == "1"; } }
    internal static bool In(string engineFolder) {
        return Enabled && !String.IsNullOrEmpty(engineFolder) && File.Exists(Path.Combine(engineFolder,FileName));
    }
    internal static bool Left(GameEntry g) { return g != null && g.shaders == "ready" && g.renewed > 0; }

    internal static bool Only(GameEntry g,ScopeCount scoped,int left) {
        if (scoped == null || !scoped.Renewed.HasValue) return false;
        int others = Others(scoped,left);
        return others == 0 || (g.shaders == "ready" && (g.WorldSincePrep || others <= Math.Max(Precompile.KeptFailing(g),scoped.Total / 100)));
    }
    internal static int Others(ScopeCount scoped,int left) {
        return scoped == null || !scoped.Renewed.HasValue ? left : Math.Max(0,left - scoped.Renewed.Value);
    }
    internal static void Note(GameEntry g,ScopeCount scoped) {
        bool counted = scoped != null && scoped.Renewed.HasValue;
        g.renewed = counted ? scoped.Renewed.Value : 0;
        g.renewedWork = counted ? scoped.RenewedWork : 0;
        g.renewedLongest = counted ? scoped.RenewedLongest : 0;
    }
    internal static void Leave(GameEntry g,int left) {
        int before = g.renewed, now = Math.Max(0,Math.Min(before,left));
        g.renewed = now;
        g.renewedWork = before > 0 ? g.renewedWork * now / before : 0;
        g.renewedLongest = now == 0 ? 0 : (int)Math.Min(g.renewedLongest,g.renewedWork);
    }
}

internal sealed partial class Shell {
    readonly HashSet<string> renewedSeen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
    GameEntry renewedLook;
    bool warmRenews;

    bool RenewedDue(GameEntry g) {
        return g != null && g.shaders == "ready" && g.shaderBuild != null && BuildId != "unknown" && g.shaderBuild != BuildId
            && ShaderKeys.In(build,g.shaderCache) && RenewedShaders.In(Engine.Folder);
    }
    GameEntry NextRenewed() {
        if (demo || CliRun != null || !RenewedShaders.Enabled || (BackgroundProbe == null && !(Product.PreloadAllowed && Precompile.Available))) return null;
        return prefs.library.FirstOrDefault(g => RenewedDue(g) && !renewedSeen.Contains(ReadKey(g)) && !g.prepPaused && !bgHeld.Contains(g)
            && !WarmRetry.Blocked(g,false,Product.Version) && File.Exists(g.path));
    }
    void TakeLook(GameEntry g) {
        if (g == null || !RenewedDue(g) || emptied.Contains(g)) { TakeEmptied(g); return; }
        renewedLook = g; renewedSeen.Add(ReadKey(g));
        ShadersLog("Another engine with the same shader cache key: what it makes again of the shaders of " + g.Title + " is counted");
    }
    void EndLook(GameEntry g,string console,ScopeCount scoped,int left) {
        if (RenewedShaders.Only(g,scoped,left) || Precompile.AlreadyPrepared(g,left)) {
            ShadersLog("The shaders of " + g.Title + " stay ready: " + (g.renewed > 0 ? g.renewed + " are made again, the game keeps the former ones until then" : "none is made again"));
            Persist();
            return;
        }
        bool mine = AutoPrepareAllowed && g.preload;
        var games = new List<GameEntry> { g };
        g.On(console,delegate { Outdate(g,"engine"); g.autoPrepare = mine; });
        Guard(Persist);
        ShadersLog("The new engine keeps none of the shaders of " + g.Title + ": " + left + (mine ? " prepared again in the background" : " to prepare again"));
        ReportOutdated(mine ? new List<GameEntry>() : games,false,mine ? games : null,true);
    }
    string EndRenewed(GameEntry g,string console,ScopeCount scoped,int asked,PrepRestarts runs,WarmupProgress made) {
        var seen = made ?? warmValue;
        int done = Math.Min(seen.Done,asked);
        bool ended = made != null && !made.Skipped, whole = Precompile.Whole(made);
        g.On(console,delegate {
            RenewedShaders.Leave(g,ended ? 0 : asked - done);
            if (whole) Precompile.Record(g,made,Math.Max(0,scoped.Total - asked));
        });
        autoMade = done;
        ShadersLog("Shaders of " + g.Title + " made again: " + done + " of " + asked + ", " + seen.Failed + " failed; " + (ended ? "the game takes the new ones" : g.renewed + " left, the game keeps the former ones until then"));
        Persist();
        if (made == null) throw GaveUp(runs,seen,asked);
        return ended && bgWarm != g ? "warmupDone" : null;
    }
    ShaderTime RenewedTime(GameEntry g,int threads) {
        if (!RenewedShaders.Left(g)) return default(ShaderTime);
        return g.renewedWork > 0 ? ShaderPace.Renewed(g.renewedWork,g.renewedLongest,threads) : TimeOf(g.renewed,false,threads);
    }
}
}
