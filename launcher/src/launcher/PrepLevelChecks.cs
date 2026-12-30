// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void PrepLevelChecks(string home) {
        UiContext();
        var p = new Preferences { onboarded = true, language = "en" };
        var shell = new Shell(home,p,true);
        Demo.Fill(p);
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("prepLevel: " + what); };
        need(p.prepLevel == null && shell.CompleteChosen && p.library.Count > 1,"Complete by default");
        shell.SetPrepLevel(false);
        need(p.prepLevel == "essential" && !shell.CompleteChosen && p.library.All(g => !g.fullWanted),"Essential asks none");
        shell.SetPrepLevel(true);
        need(p.prepLevel == "complete" && shell.CompleteChosen && p.library.All(g => g.fullWanted),"Complete asks every game's rest");
        foreach (string level in new[]{ null, "essential" }) {
            string folder = Path.Combine(home,"level-" + (level ?? "default")); Directory.CreateDirectory(folder);
            var q = new Preferences { onboarded = true, language = "en", prepLevel = level };
            q.library.Add(new GameEntry { path = Path.Combine(folder,"before.exe"), shaders = "ready", essentialTotal = 5792, fullLeft = 96602, fullChecked = true });
            var start = new Shell(folder,q,false);
            bool asked = q.library.All(g => g.fullWanted);
            need(q.prepLevel == level && start.CompleteChosen == (level == null) && asked == (level == null),"a library from before, " + (level ?? "no level chosen") + ": rest asked " + asked);
        }
        p.essentialRate = 0; p.prepRate = 0;
        need(shell.LevelNotes().All(n => n == null),"no length before this PC measured its pace");
        p.essentialRate = 4.6; p.prepRate = 30;
        var notes = shell.LevelNotes();
        need(notes[0] != null && notes[1] != null && notes[1].StartsWith("+ "),"both lengths once measured, Complete's after Essential's");
        foreach (string code in Locale.Codes) {
            var words = new Locale(code);
            need(words.T("prepLevel").Length > 0 && (code == "en" || words.T("prepLevel") != new Locale("en").T("prepLevel")),"the words in " + code);
        }
        Console.WriteLine("prepLevel: Complete by default, a library from before asks every game's rest, Essential kept when chosen, lengths from this PC's pace only, the words in every language");
    }
}
}
