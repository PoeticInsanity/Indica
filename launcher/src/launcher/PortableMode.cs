// Copyright (C) 2026 the Indica contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;

namespace Coroq {
internal static class PortableMode {
    internal const string Switch = "COROQ_PORTABLE", LeaveArgument = "--leave-portable", Since = "0.4.0-alpha.1";
    internal const string FolderName = "portable", PartName = "portable-part", OffName = "portable-off";
    const string RoamingPart = @"Roaming\Indica", LocalPart = @"Local\Indica";
    const int LongestPath = 248, MostPasses = 5;
    static string install = Product.Base, root;
    static bool looked, copying;
    static readonly object staging = new object();

    internal static string Root { get { if (!looked) Look(install); return root; } }
    internal static bool On { get { return Root != null; } }
    internal static bool Enabled { get { return Product.Enabled(Switch); } }
    internal static string Folder { get { return Beside(FolderName); } }
    static string Beside(string name) { return Path.Combine(Path.GetFullPath(install),name); }
    internal static void Look(string at) {
        install = at;
        root = Enabled && !Reserved && Ours(Folder) ? Folder : null;
        looked = true;
    }
    static bool Ours(string folder) {
        try { return Directory.Exists(folder) && (new[]{ "Roaming","Local" }.Any(name => Directory.Exists(Path.Combine(folder,name))) || !Directory.EnumerateFileSystemEntries(folder).Any()); }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return false; }
    }
    internal static bool Reserved {
        get {
            string at = Path.GetFullPath(install).TrimEnd('\\');
            return new[]{ Environment.SpecialFolder.Windows,Environment.SpecialFolder.ProgramFiles,Environment.SpecialFolder.ProgramFilesX86 }
                .Select(key => Environment.GetFolderPath(key)).Any(folder => folder.Length > 0 && Files.Within(at,folder));
        }
    }

    internal static bool Holds(string path) {
        if (!On) return false;
        string full = Files.Full(path);
        return new[]{ root,Confined.FinalFolder(root) }.Any(folder => folder != null && !Files.Names.Equals(full,folder) && Files.Within(full,folder));
    }
    internal static bool Knows(string version) { return !On || ReleaseNumber.Parse(version) >= ReleaseNumber.Parse(Since); }
    internal static bool Overlaps(string path) { return !Holds(path) && Files.Overlap(path,install); }
    internal static void Separate(string path) { if (!Holds(path)) FolderPath.Separate(path,install); }

    static readonly Regex Known = new Regex(
        @"\\(?:(?<carried>portable)\\(?<rest>(?:Local|Roaming)\\Indica(?:\\.*)?)|AppData\\(?<rest>(?:Local\\Indica\\(?:cache|data|mods|profiles)|Roaming\\Indica)(?:\\.*)?))\z",
        RegexOptions.IgnoreCase | RegexOptions.CultureInvariant | RegexOptions.Singleline);
    internal static string Followed(string path,string now) {
        if (String.IsNullOrEmpty(path) || Files.Within(path,now)) return path;
        var known = Known.Match(path);
        if (!known.Success || !known.Groups["carried"].Success && (Directory.Exists(path) || File.Exists(path))) return path;
        return Path.Combine(now,known.Groups["rest"].Value);
    }
    internal static void Follow(Preferences prefs) {
        string now = Root;
        if (now == null) return;
        string before = new[]{ prefs.cache,prefs.data }.FirstOrDefault(p => p != null && p.IndexOf("\\" + FolderName + "\\",StringComparison.OrdinalIgnoreCase) > 0 && Followed(p,now) != p);
        Repath(prefs,p => Followed(p,now));
        if (before == null || !Confined.Plain(before)) return;
        string was = Path.GetPathRoot(before), drive = Path.GetPathRoot(now);
        if (Files.Names.Equals(was,drive)) return;
        foreach (var game in prefs.library ?? new List<GameEntry>()) {
            if (game == null || game.path == null || !game.path.StartsWith(was,StringComparison.OrdinalIgnoreCase) || File.Exists(game.path)) continue;
            string there = drive + game.path.Substring(was.Length);
            if (File.Exists(there)) game.path = there;
        }
    }
    static List<string> Each(List<string> paths,Func<string,string> to) { return paths == null ? null : paths.Select(to).ToList(); }
    static void Repath(Preferences prefs,Func<string,string> to) {
        prefs.cache = to(prefs.cache); prefs.data = to(prefs.data); prefs.saveCopy = to(prefs.saveCopy);
        prefs.scriptHooks = Each(prefs.scriptHooks,to); prefs.scriptHooksOff = Each(prefs.scriptHooksOff,to);
        foreach (var profile in prefs.profiles ?? new List<PlayerProfile>()) if (profile != null) profile.folder = to(profile.folder);
        foreach (var game in prefs.library ?? new List<GameEntry>()) if (game != null) {
            game.scriptHooks = Each(game.scriptHooks,to); game.scriptHooksOff = Each(game.scriptHooksOff,to);
            game.mfgFile = to(game.mfgFile);
        }
    }

    internal sealed class Part {
        internal string From, To, Role = "settings";
        internal Func<string,bool> Skip;
        internal string Moved(string path,string into) {
            string at = path.TrimEnd('\\');
            return Files.Within(at,From) ? Path.Combine(into,To) + at.Substring(From.Length) : null;
        }
    }
    sealed class Entry { internal string From; internal bool Folder; internal long Bytes; internal DateTime Time; }

    static bool Passing(string name) {
        return new[]{ "settings","session.lock",EarlyCode.Folder }.Contains(name,Files.Names) || name.EndsWith(".request",StringComparison.OrdinalIgnoreCase);
    }
    static List<Part> Parts(Preferences prefs,string home) {
        string profiles = Path.Combine(LocalPart,"profiles");
        var parts = new List<Part> {
            new Part { From = home, To = RoamingPart, Skip = Passing },
            new Part { From = prefs.cache, To = Path.Combine(LocalPart,"cache"), Role = "cache", Skip = name => Files.Names.Equals(name,CacheKeeper.OldFolder) },
            new Part { From = prefs.data, To = Path.Combine(LocalPart,"data"), Role = "data" },
            new Part { From = Mods.Folders()[0], To = Path.Combine(LocalPart,"mods") },
            new Part { From = PlayerProfiles.Removed(prefs), To = Path.Combine(profiles,"removed"), Role = "profiles" } };
        parts.AddRange((prefs.profiles ?? new List<PlayerProfile>()).Select(p => new Part { From = p.folder, To = Path.Combine(profiles,p.id), Role = "profiles" }));
        foreach (var part in parts) part.From = Files.Full(part.From);
        return parts;
    }
    static Dictionary<string,Entry> Listed(List<Part> parts) {
        for (int pass = 1; ; pass++) {
            try { return ListedOnce(parts); }
            catch (IOException e) { if (pass == MostPasses || !(e is FileNotFoundException || e is DirectoryNotFoundException)) throw; }
        }
    }
    static Dictionary<string,Entry> ListedOnce(List<Part> parts) {
        var found = new Dictionary<string,Entry>(Files.Names);
        foreach (var part in parts) {
            foreach (string path in Files.Tree(part.From)) {
                string name = path.Substring(part.From.Length + 1);
                if (part.Skip != null && part.Skip(name.Split('\\')[0])) continue;
                var file = new FileInfo(path);
                if (file.Exists) found[Path.Combine(part.To,name)] = new Entry { From = path, Bytes = file.Length, Time = file.LastWriteTimeUtc };
                else if (Directory.Exists(path)) found[Path.Combine(part.To,name)] = new Entry { From = path, Folder = true };
            }
            if (!Directory.Exists(Path.GetPathRoot(part.From))) throw FolderIssue.Describe(new Problem("unsafePath") { FolderReason = FolderPath.Away },part.Role,part.From);
        }
        return found;
    }
    static bool Same(Entry a,Entry b) { return a.Folder == b.Folder && a.Bytes == b.Bytes && a.Time == b.Time; }

    internal static void Check() {
        string final = Folder;
        try {
            if (Reserved) throw new Problem("storageProgram");
            FolderPath.Root(final,Path.GetFullPath(install).TrimEnd('\\'));
            if (Directory.Exists(final) || File.Exists(final)) throw new Problem("destinationExists");
        } catch (Exception e) {
            if (!FolderPath.Expected(e)) throw;
            throw FolderIssue.Describe(e,"portable",final);
        }
        Files.Probe(install,"destinationUnwritable");
    }
    internal static List<Part> Copy(Preferences prefs,string home,Func<string,long> free,Action<int> progress) {
        Check();
        string stage = Beside(PartName);
        lock (staging) { copying = true; Files.NoLinks(stage); Files.RemoveTree(stage); }
        var parts = Parts(prefs,home);
        var left = Listed(parts);
        if (left.Keys.Any(name => stage.Length + 1 + name.Length >= LongestPath)) throw FolderIssue.Describe(new PathTooLongException(),"portable",Folder);
        Relocation.Sizes(left.Values.Select(e => e.Bytes),install);
        long total = left.Values.Sum(e => e.Bytes), copied = 0, need = total + FormerFolders.Margin, have = free(install);
        if (have >= 0 && have < need) throw new Problem("moveNoRoom",FormerFolders.Drive(install),(need + (1 << 20) - 1) >> 20,have >> 20);
        var done = new Dictionary<string,Entry>(Files.Names);
        var buffer = new byte[Relocation.CopyBuffer];
        int said = -1;
        Action<int> read = n => {
            copied += n;
            int percent = (int)Math.Min(100,copied * 100 / Math.Max(total,1));
            if (percent != said) progress(said = percent);
        };
        try {
            Directory.CreateDirectory(Path.Combine(stage,RoamingPart));
            for (int pass = 1; left.Count > 0; pass++) {
                if (pass > MostPasses) throw new Problem("sourceChanged");
                foreach (var pair in left) {
                    string to = Path.Combine(stage,pair.Key);
                    if (pair.Value.Folder) Directory.CreateDirectory(to);
                    else {
                        Directory.CreateDirectory(Path.GetDirectoryName(to));
                        string from = pair.Value.From;
                        try { Files.Patiently(from,() => { File.Delete(to); Relocation.CopyChecked(from,to,buffer,read); },Updater.JournalTries); }
                        catch (FileNotFoundException) { continue; }
                        catch (DirectoryNotFoundException) { continue; }
                    }
                    done[pair.Key] = pair.Value;
                }
                var now = Listed(parts);
                foreach (string gone in done.Keys.Where(name => !now.ContainsKey(name)).ToList()) {
                    string to = Path.Combine(stage,gone);
                    if (File.Exists(to)) File.Delete(to); else Files.RemoveTree(to);
                    done.Remove(gone);
                }
                left = now.Where(pair => !done.ContainsKey(pair.Key) || !Same(done[pair.Key],pair.Value)).ToDictionary(pair => pair.Key,pair => pair.Value,Files.Names);
            }
        } catch { Files.RemoveTree(stage); throw; }
        return parts;
    }
    internal static void Finish(List<Part> parts,string settings) {
        string stage = Beside(PartName), final = Folder;
        try {
            var next = Files.Json.Deserialize<Preferences>(settings);
            Repath(next,path => String.IsNullOrEmpty(path) ? path : parts.Select(part => part.Moved(path,final)).FirstOrDefault(moved => moved != null) ?? path);
            next.dataBefore = null; next.defenderRoot = null; next.defenderFolders = null;
            Files.WriteAtomic(Path.Combine(stage,RoamingPart,"settings"),next.Snapshot());
            Files.MoveFolder(stage,final,Updater.JournalTries);
        } finally { Files.RemoveTree(stage); }
    }
    internal static string Aside() {
        string aside = Beside(OffName);
        for (int n = 2; Directory.Exists(aside) || File.Exists(aside); n++) aside = Beside(OffName + "-" + n);
        return aside;
    }
    internal static Exception Leave() {
        if (!On) return null;
        try { Files.MoveFolder(root,Aside(),Updater.JournalTries); }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return e; }
        Look(install);
        return null;
    }
    internal static void Sweep() {
        lock (staging) {
            if (copying) return;
            try { Files.RemoveTree(Beside(PartName)); }
            catch (Exception e) { if (!FolderPath.Expected(e)) throw; }
        }
    }
    internal static List<string> Saves() {
        var found = new List<string>();
        if (On) return found;
        try {
            foreach (string folder in Directory.EnumerateDirectories(Path.GetFullPath(install),FolderName + "*")) {
                string data = Path.Combine(folder,LocalPart,"data");
                if (!Files.Names.Equals(Path.GetFileName(folder),PartName) && Directory.Exists(data)) found.Add(data);
            }
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        return found;
    }
}
}
