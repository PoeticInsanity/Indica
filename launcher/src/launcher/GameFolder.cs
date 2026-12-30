// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Xml.Linq;

namespace Coroq {
internal static class GameFolder {
    internal const string Switch = "COROQ_GAME_FOLDER_CHECK";
    internal static bool Enabled { get { return Product.Enabled(Switch); } }
    internal const string Manifest = "MicrosoftGame.Config", ManifestText = "MicrosoftGame.Config.txt";
    internal const int Depth = 3, MostFolders = 400;
    internal static readonly string[] Needed = { "Bink2Scarlett.dll", "libHttpClient.GDK.dll", "XboxBvhBuilder.dll", "amd_fidelityfx_loader_xbox.dll" };
    internal const string Ttpf = @"data\ttdb\graphics\ttdb_graphics.ttpf";
    internal const long TtpfBytes = 34411776;

    internal sealed class Contents {
        internal readonly List<string> Missing = new List<string>();
        internal long? TtpfLength;
        internal TrueKeys TrueKeys;
        internal List<string> Lacking { get { return TtpfLength.HasValue ? Missing : Missing.Concat(new[]{ Ttpf }).ToList(); } }
    }
    internal static string RootOf(string image) {
        try {
            var folder = String.IsNullOrEmpty(image) ? null : new DirectoryInfo(Path.GetDirectoryName(image));
            for (int level = 0; folder != null && level <= Depth; level++, folder = folder.Parent)
                if (ManifestIn(folder.FullName) != null) return folder.FullName;
        } catch (Exception e) { if (!(Expected(e) || e is PathTooLongException || e is System.Security.SecurityException)) throw; }
        return null;
    }
    internal static string ManifestIn(string folder) {
        if (String.IsNullOrEmpty(folder)) return null;
        string primary = Path.Combine(folder,Manifest);
        if (File.Exists(primary)) return primary;
        string text = Path.Combine(folder,ManifestText);
        string fallback = File.Exists(text) ? text : null;
        try {
            if (!Directory.Exists(folder)) return fallback;
            foreach (string file in Directory.EnumerateFiles(folder,"MicrosoftGame.*")) {
                string name = FileName(file);
                if (String.Equals(name,Manifest,StringComparison.OrdinalIgnoreCase)) return file;
                if (fallback == null && String.Equals(name,ManifestText,StringComparison.OrdinalIgnoreCase)) fallback = file;
            }
        } catch (Exception e) { if (!(Expected(e) || e is PathTooLongException || e is System.Security.SecurityException)) throw; }
        return fallback;
    }
    internal static Contents Inspect(string root) {
        var found = new Contents();
        if (String.IsNullOrEmpty(root)) return null;
        try {
            if (!Directory.Exists(root)) return null;
            found.Missing.AddRange(Needed.Where(name => !File.Exists(Path.Combine(root,name))));
            var ttpf = new FileInfo(Path.Combine(root,Ttpf));
            found.TtpfLength = ttpf.Exists ? (long?)ttpf.Length : null;
            found.TrueKeys = TrueKeys.In(root);
        } catch (Exception e) {
            if (!(Expected(e) || e is PathTooLongException || e is System.Security.SecurityException)) throw;
            return null;
        }
        return found;
    }
    internal static List<HardwareCheck> Rows(Contents c,Locale l) {
        var rows = new List<HardwareCheck>();
        if (c == null) return rows;
        var lacking = c.Lacking;
        if (lacking.Count > 0)
            rows.Add(new HardwareCheck { Key = "gameFiles", Glyph = "\uE8B7", Label = l.T("checkGameFiles"), Value = l.T("gameFilesMissing",l.Series(lacking)),
                State = CheckState.Fail, Advice = l.T("adviceGameFiles") });
        if (c.TrueKeys != null && !c.TrueKeys.LoaderKept)
            rows.Add(new HardwareCheck { Key = TrueKeys.Key, Glyph = "\uE8B7", Label = ProductNames.KeysTool, Value = l.T("gameFilesMissing",TrueKeys.GameLoader),
                State = CheckState.Warn, Advice = l.T("truekeysLoader") });
        if (c.TtpfLength.HasValue && c.TtpfLength != TtpfBytes)
            rows.Add(new HardwareCheck { Key = "gameBuild", Glyph = "\uE8B7", Label = l.T("checkGameBuild"), Value = l.T("gameBuildOther"), State = CheckState.Warn,
                Advice = l.T("adviceGameBuild",Ttpf,c.TtpfLength.Value.ToString("N0",l.Culture),TtpfBytes.ToString("N0",l.Culture)) });
        return rows;
    }
    internal static string Report(Contents c) {
        if (c == null) return "not read";
        return (c.Missing.Count == 0 ? "the GDK files present" : "missing " + String.Join(", ",c.Missing)) + ", " + Ttpf + " "
            + (c.TtpfLength.HasValue ? c.TtpfLength.Value.ToString(CultureInfo.InvariantCulture) + " bytes" : "missing")
            + (c.TtpfLength == TtpfBytes ? " (supported)" : " (supported: " + TtpfBytes.ToString(CultureInfo.InvariantCulture) + ")");
    }

    internal static List<string> Below(string folder) {
        var level = new List<string> { folder };
        int opened = 0;
        for (int depth = 1; depth <= Depth && level.Count > 0; depth++) {
            var next = new List<string>();
            var found = new List<string>();
            foreach (string parent in level) {
                string[] children;
                try { children = Directory.GetDirectories(parent); }
                catch (Exception e) { if (Expected(e)) continue; throw; }
                children = children.OrderBy(c => c,Files.Names).ToArray();
                foreach (string child in children) {
                    if (++opened > MostFolders) return found;
                    try {
                        if (Installation.Protected(child) || (File.GetAttributes(child) & FileAttributes.ReparsePoint) != 0) continue;
                        if (ManifestIn(child) != null) found.Add(child);
                        else next.Add(child);
                    } catch (Exception e) { if (!Expected(e)) throw; }
                }
            }
            if (found.Count > 0) return found;
            level = next;
        }
        return new List<string>();
    }

    internal static bool Expected(Exception e) {
        return Diagnostics.Unavailable(e) || e is ArgumentException || e is NotSupportedException || e is System.Xml.XmlException;
    }

    internal static string FileName(string path) {
        if (String.IsNullOrEmpty(path)) return "";
        int cut = path.LastIndexOfAny(new[]{'\\','/'});
        return cut < 0 ? path : path.Substring(cut + 1);
    }
    static string Stem(string path) {
        string name = FileName(path).Trim();
        return name.EndsWith(".exe",StringComparison.OrdinalIgnoreCase) ? name.Substring(0,name.Length - 4) : name;
    }
    internal static bool SameExecutable(string a,string b) {
        return !String.IsNullOrEmpty(a) && !String.IsNullOrEmpty(b) && Files.Names.Equals(FileName(a),FileName(b));
    }

    internal static bool ExecutableName(XDocument doc,string name) {
        if (doc == null || doc.Root == null || String.IsNullOrWhiteSpace(name)) return false;
        foreach (var list in doc.Root.Elements().Where(e => e.Name.LocalName == "ExecutableList"))
            foreach (var entry in list.Elements().Where(e => e.Name.LocalName == "Executable")) {
                string file = (string)entry.Attribute("Name");
                if (!String.IsNullOrWhiteSpace(file) && Files.Names.Equals(Stem(file),name.Trim())) return true;
            }
        return false;
    }

    internal static string FallbackTitle(string path) {
        if (String.IsNullOrWhiteSpace(path)) return "";
        try {
            string folder = Path.GetDirectoryName(path);
            return (String.IsNullOrEmpty(folder) ? null : GamePackage.FolderTitle(folder)) ?? RootTitle(path);
        } catch (Exception e) {
            if (e is ArgumentException || e is NotSupportedException || e is PathTooLongException || e is System.Security.SecurityException) return "";
            throw;
        }
    }
    internal static string RootTitle(string path) {
        string root;
        try { root = Path.GetPathRoot(path); }
        catch (ArgumentException) { return ""; }
        return String.IsNullOrEmpty(root) ? "" : root.TrimEnd('\\','/');
    }

    internal static bool Recognized(string path) {
        if (String.IsNullOrEmpty(path)) return false;
        try { Installation.Select(path); return true; }
        catch (Exception e) { if (Expected(e)) return false; throw; }
    }
    internal static void Apart(string root,Preferences p) {
        if (Files.Overlap(root,p.ActiveData) || Files.Overlap(root,p.ActiveCache)) throw new Problem("gameHoldsCoroq");
    }
    internal static bool Unused(GameEntry g) {
        return g.lastPlayed == 0 && g.playSeconds == 0 && g.benchAt == 0 && g.prepared == 0 && g.pipelines == 0 && g.shaders == "never";
    }
    internal static List<GameEntry> Stale(Preferences p,string image,GameEntry existing) {
        return p.library.Where(g => g != null && g != existing && !Files.Names.Equals(g.path,image) && SameExecutable(g.path,image)
            && !Recognized(g.path)).ToList();
    }

    internal static bool Adopt(Preferences p,GameEntry entry) {
        Installation game;
        try { game = Installation.Select(entry.path); }
        catch (Exception e) { if (Expected(e)) return false; throw; }
        if (Library.Find(p,game.Image) != null) return false;
        entry.path = game.Image;
        try { entry.title = GamePackage.Read(game.Root).Title; } catch (Exception e) { if (!Expected(e)) throw; }
        return true;
    }
    internal static bool Tidy(Preferences p) {
        bool removed = false;
        var twins = p.library.Where(g => g != null && !String.IsNullOrEmpty(g.path)).GroupBy(g => FileName(g.path),Files.Names)
            .Where(group => group.Count() > 1).Select(group => group.ToList()).ToList();
        foreach (var group in twins) {
            var ghosts = group.Where(g => String.IsNullOrWhiteSpace(g.title) && Unused(g)).ToList();
            if (ghosts.Count == 0) continue;
            var known = group.FirstOrDefault(g => Recognized(g.path));
            if (known == null) continue;
            foreach (var g in ghosts.Where(g => g != known && !Recognized(g.path))) {
                p.library.Remove(g);
                removed = true;
            }
        }
        return removed;
    }
}
}
