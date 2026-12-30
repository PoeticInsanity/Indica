// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class PrepStateLog {
    internal static string Level(Preferences p) { return p != null && p.prepLevel == "essential" ? "Essential" : "Complete"; }
    internal static string Game(GameEntry g) {
        return g.shaders + " (" + g.prepared + " of " + g.pipelines + "), Complete " + (g.fullChecked ? g.fullLeft + " left" : "not counted");
    }
    internal static string RunEnd(string who,string title,bool full,string outcome,WarmupProgress run,string chosen,GameEntry g) {
        return "Preparation of " + title + " " + who + " (" + (full ? "Complete" : "Essential") + ", the level chosen " + chosen + "): " + outcome
            + (run != null && run.Total > 0 ? ", " + run.Done + " of " + run.Total + " made in this run" : "") + "; the game " + Game(g);
    }
    internal static string Counted(string title,bool full,int left,ScopeCount scoped) {
        return "Shaders of " + title + " counted (" + (full ? "Complete" : "Essential") + "): " + left + " to make"
            + (scoped == null ? "" : (scoped.Waiting.HasValue ? ", " + scoped.Waiting.Value + " waiting for the game to give them" : "") + ", " + scoped.Total + " in all");
    }
    internal static string Play(string title,string decision,string chosen,GameEntry g) {
        return "Play: " + title + ": " + decision + " (the level chosen " + chosen + "); the game " + Game(g);
    }
}

internal sealed partial class Shell {
    void PlayLog(GameEntry g,string decision) {
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,PrepStateLog.Play(g.Title,decision,PrepStateLog.Level(prefs),g));
    }
}
}
