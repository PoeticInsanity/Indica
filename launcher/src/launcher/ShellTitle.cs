// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;

namespace Coroq {
internal sealed partial class Shell {
    string detailsTab = "overview";

    internal static string TitleKey(GameEntry g) {
        string name = Path.GetFileName(g.path ?? "").ToLowerInvariant();
        using (var sha = SHA256.Create())
            return BitConverter.ToString(sha.ComputeHash(Encoding.UTF8.GetBytes(name))).Replace("-","").Substring(0,16).ToLowerInvariant();
    }
    string TitleFolder(GameEntry g) { return LaunchDefaults.TitleFolder(home,g); }
    string TitleHome(GameEntry g) { return LaunchDefaults.TitleHome(home,prefs,hardware,Monitors(),g,PcForLaunch,SharedWritten,demo); }
    void RecommendFresh(string dir,GameEntry game) { LaunchDefaults.RecommendFresh(home,prefs,hardware,Monitors(),dir,PcForLaunch,SharedWritten,demo); }
    string SettingsHome { get { return current != null && !demo ? TitleHome(current) : home; } }
    string LatestHome {
        get {
            var last = prefs.library.Where(x => x.lastPlayed > 0).OrderByDescending(x => x.lastPlayed).FirstOrDefault();
            return last != null && !demo ? TitleFolder(last) : home;
        }
    }
    IEnumerable<string> AllSettingsHomes() {
        yield return home;
        string games = Path.Combine(home,"games");
        string[] dirs;
        try { dirs = Directory.Exists(games) ? Directory.GetDirectories(games) : new string[0]; }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; dirs = new string[0]; }
        foreach (var dir in dirs) if (File.Exists(Path.Combine(dir,GraphicsSettings.FileName))) yield return dir;
    }
}
}
