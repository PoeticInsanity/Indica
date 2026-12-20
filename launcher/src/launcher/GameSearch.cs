// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;

namespace Coroq {
internal static class GameSearch {
    internal static readonly TimeSpan Budget = TimeSpan.FromSeconds(10);
    internal const int Depth = 3;
    internal const string Manifest = "MicrosoftGame.Config";
    static readonly Regex LibraryPath = new Regex("\"path\"\\s+\"((?:[^\"\\\\]|\\\\.)+)\"",RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);

    internal static List<string> SteamLibraries(string vdf) {
        var found = new List<string>();
        foreach (Match m in LibraryPath.Matches(vdf ?? "")) {
            string path = m.Groups[1].Value.Replace("\\\\","\\");
            if (Mods.FullPath(path) && !found.Contains(path,StringComparer.OrdinalIgnoreCase)) found.Add(path);
        }
        return found;
    }
    internal static List<string> Roots() {
        var roots = new List<string>();
        foreach (var drive in DriveInfo.GetDrives()) {
            try { if (drive.DriveType != DriveType.Fixed || !drive.IsReady) continue; }
            catch (IOException) { continue; }
            foreach (string name in new[]{"XboxGames","Games"}) roots.Add(Path.Combine(drive.RootDirectory.FullName,name));
        }
        string steam = Steam.Root();
        if (steam != null) {
            string vdf = Path.Combine(steam,"steamapps","libraryfolders.vdf");
            try {
                if (File.Exists(vdf) && new FileInfo(vdf).Length < 1 << 20)
                    roots.AddRange(SteamLibraries(File.ReadAllText(vdf)).Select(l => Path.Combine(l,"steamapps","common")));
            } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException)) throw; }
            roots.Add(Path.Combine(steam,"steamapps","common"));
        }
        return roots.Where(Directory.Exists).Distinct(StringComparer.OrdinalIgnoreCase).ToList();
    }
    internal static List<string> Find(IEnumerable<string> roots,Func<bool> late) {
        var found = new List<string>();
        var pending = new Queue<KeyValuePair<string,int>>();
        foreach (string root in roots) pending.Enqueue(new KeyValuePair<string,int>(root,0));
        while (pending.Count > 0 && !late()) {
            var top = pending.Dequeue();
            try {
                if ((File.GetAttributes(top.Key) & FileAttributes.ReparsePoint) != 0) continue;
                if (File.Exists(Path.Combine(top.Key,Manifest))) { found.Add(top.Key); continue; }
                if (top.Value >= Depth) continue;
                foreach (string sub in Directory.GetDirectories(top.Key)) pending.Enqueue(new KeyValuePair<string,int>(sub,top.Value + 1));
            } catch (Exception e) {
                if (!(e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is NotSupportedException)) throw;
            }
        }
        return found;
    }
    internal static List<string> Find() {
        var clock = Stopwatch.StartNew();
        return Find(Roots(),() => clock.Elapsed > Budget);
    }
}
}
