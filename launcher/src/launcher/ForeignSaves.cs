// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;

namespace Coroq {
internal sealed class ForeignSource {
    internal string Name, Data, Install;
    internal int Slots, Fresh, NewerHere;
    internal DateTime Newest;
    internal double? Progress;
    internal bool Settings, Further;
    internal bool Offered { get { return Fresh > 0 || NewerHere > 0 && Further; } }
}

internal static class ForeignSaves {
    internal static bool Enabled { get { return Product.Enabled("COROQ_FOREIGN_SAVES"); } }
    const int VisitLimit = 6000;
    static readonly string[] Skipped = {"Windows","Program Files","Program Files (x86)","ProgramData","$Recycle.Bin","System Volume Information",
        "Recovery","PerfLogs","AppData","node_modules",".git","Microsoft","Packages","Temp"};

    static bool Hex(string name,int length) { return name != null && name.Length == length && name.All(Uri.IsHexDigit); }
    static bool Hidden(DirectoryInfo d) {
        try { return (d.Attributes & (FileAttributes.Hidden | FileAttributes.System | FileAttributes.ReparsePoint)) != 0; }
        catch (Exception e) { if (e is IOException || e is UnauthorizedAccessException) return true; throw; }
    }
    static IEnumerable<string> Children(string folder,ref int visits) {
        var list = new List<string>();
        if (visits > VisitLimit) return list;
        try {
            foreach (var d in new DirectoryInfo(folder).EnumerateDirectories()) {
                if (++visits > VisitLimit) break;
                if (Hidden(d) || Skipped.Any(s => String.Equals(s,d.Name,StringComparison.OrdinalIgnoreCase))) continue;
                list.Add(d.FullName);
            }
        } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException)) throw; }
        return list;
    }
    internal static bool Looks(string data) {
        try {
            if (!Directory.Exists(data)) return false;
            foreach (var title in Directory.EnumerateDirectories(data))
                if (Hex(Path.GetFileName(title),8) && Directory.Exists(Path.Combine(title,"saves"))) return true;
        } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException)) throw; }
        return false;
    }
    internal static List<string> Candidates(IEnumerable<string> apps,IEnumerable<string> places) {
        var found = new List<string>();
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        int visits = 0;
        Action<string> data = folder => { if (seen.Add(folder) && Looks(folder)) found.Add(folder); };
        Action<string> consider = folder => data(Path.Combine(folder,"data"));
        foreach (var app in apps.Where(a => !String.IsNullOrEmpty(a) && Directory.Exists(a)))
            foreach (var child in Children(app,ref visits)) {
                consider(child); data(child);
                foreach (var named in Pointers(child)) { data(named); consider(named); }
                if (String.Equals(Path.GetFileName(child),"Programs",StringComparison.OrdinalIgnoreCase))
                    foreach (var program in Children(child,ref visits)) consider(program);
            }
        foreach (var place in places.Where(p => !String.IsNullOrEmpty(p) && Directory.Exists(p))) {
            consider(place);
            foreach (var child in Children(place,ref visits)) {
                consider(child);
                foreach (var grand in Children(child,ref visits)) consider(grand);
            }
        }
        return found;
    }
    internal static List<string> Pointers(string folder) {
        var list = new List<string>();
        Action<string> take = text => {
            text = (text ?? "").Trim().Trim('"');
            if (text.Length < 4 || text.Length > 260 || !(Char.IsLetter(text[0]) && text[1] == ':' && (text[2] == '\\' || text[2] == '/'))) return;
            try { list.Add(Path.GetFullPath(text).TrimEnd('\\')); } catch (Exception e) { if (!(e is ArgumentException || e is NotSupportedException || e is PathTooLongException)) throw; }
        };
        try {
            foreach (string name in new[]{"launcher.ini","install.txt"}) {
                string file = Path.Combine(folder,name);
                if (!File.Exists(file) || new FileInfo(file).Length > 8192) continue;
                var lines = File.ReadAllLines(file,Encoding.UTF8);
                if (name == "install.txt") { if (lines.Length > 0) take(lines[0]); continue; }
                foreach (var line in lines) {
                    int eq = line.IndexOf('=');
                    if (eq > 0 && String.Equals(line.Substring(0,eq).Trim(),"data_dir",StringComparison.OrdinalIgnoreCase)) take(line.Substring(eq + 1));
                }
            }
        } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException)) throw; }
        return list;
    }
    internal static List<string> Apps() {
        var apps = new List<string> { Product.Local, Product.Roaming };
        string user = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        if (!String.IsNullOrEmpty(user) && Product.ProfileDir == null) apps.Add(Path.Combine(user,"AppData","LocalLow"));
        return apps;
    }
    internal static List<string> Places(IEnumerable<string> games) {
        var places = new List<string>();
        foreach (var special in new[]{Environment.SpecialFolder.DesktopDirectory,Environment.SpecialFolder.MyDocuments}) {
            string path = Environment.GetFolderPath(special);
            if (!String.IsNullOrEmpty(path)) places.Add(path);
        }
        string user = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        if (!String.IsNullOrEmpty(user)) { places.Add(Path.Combine(user,"Downloads")); places.Add(user); }
        foreach (var game in games ?? new string[0]) {
            try {
                var folder = new DirectoryInfo(Path.GetDirectoryName(game));
                places.Add(folder.FullName);
                for (int up = 0; up < 2 && folder.Parent != null; up++) { folder = folder.Parent; places.Add(folder.FullName); }
            } catch (Exception e) { if (!(e is ArgumentException || e is PathTooLongException || e is NotSupportedException || e is System.Security.SecurityException)) throw; }
        }
        try {
            foreach (var drive in DriveInfo.GetDrives())
                if (drive.DriveType == DriveType.Fixed && drive.IsReady) places.Add(drive.RootDirectory.FullName);
        } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException)) throw; }
        return places.Where(p => !String.IsNullOrEmpty(p)).Distinct(StringComparer.OrdinalIgnoreCase).ToList();
    }
    internal static string NameOf(string install) {
        try {
            string build = Path.Combine(install,"BUILD.txt");
            if (File.Exists(build) && new FileInfo(build).Length <= 65536) {
                string first = File.ReadLines(build,Encoding.UTF8).FirstOrDefault() ?? "";
                int cut = first.IndexOf(" for ",StringComparison.OrdinalIgnoreCase);
                if (cut > 0) first = first.Substring(0,cut);
                first = SaveFiles.Shown(first.Trim());
                if (first.Length >= 3 && first != "?") return first;
            }
        } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is ArgumentException)) throw; }
        return SaveFiles.Shown(Path.GetFileName(install.TrimEnd('\\')));
    }
    internal static List<string> Ours(Preferences prefs,string home,string history) {
        var list = new List<string>();
        Action<string> add = p => { try { if (!String.IsNullOrEmpty(p)) list.Add(Files.Full(p)); } catch (Problem) {} };
        add(prefs.data); add(prefs.ActiveData); add(prefs.cache); add(home); add(history);
        foreach (var x in prefs.profiles ?? new List<PlayerProfile>()) if (x != null && x.folder != null) add(PlayerProfiles.DataIn(x));
        return list;
    }
    internal static ForeignSource Read(string data,string active,string game = null) {
        SaveImport plan = null;
        try {
            plan = SaveFiles.Plan(new[]{data},true,active,game);
            var all = SaveFiles.List(data,true).Where(s => !s.Damaged).ToList();
            var source = new ForeignSource { Data = data, Install = Path.GetDirectoryName(data), Slots = all.Count };
            source.Name = NameOf(source.Install);
            var newest = all.OrderByDescending(s => s.Saved ?? s.Time).FirstOrDefault();
            if (newest != null) { source.Newest = newest.Saved ?? newest.Time; source.Progress = all.Select(s => s.Progress).Max(); }
            source.Settings = plan.Storage.Any(f => Files.Names.Equals(Path.GetFileName(f.Key),"settings.xml"));
            Weigh(plan,active);
            source.NewerHere = plan.NewerHere; source.Fresh = plan.Fresh; source.Further = plan.Further;
            return source;
        } catch (Exception e) {
            if (e is Problem || e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException) return null;
            throw;
        } finally { if (plan != null) plan.Discard(); }
    }
    internal static SaveImport Weigh(SaveImport plan,string active) {
        Compare(plan,out plan.NewerHere,out plan.Fresh);
        plan.Foremost = Foremost(plan.Slots.Select(s => s.Key));
        plan.ForemostHere = Foremost(SaveFiles.List(active).Where(s => !s.Damaged));
        return plan;
    }
    static SaveSlot Foremost(IEnumerable<SaveSlot> slots) { return slots.OrderByDescending(s => s.Progress ?? 0).ThenByDescending(s => s.Saved ?? s.Time).FirstOrDefault(); }
    internal static int KeepNewer(SaveImport plan) {
        int kept = 0;
        for (int i = plan.Slots.Count - 1; i >= 0; i--) {
            var pair = plan.Slots[i];
            if (!Directory.Exists(pair.Value)) continue;
            try {
                var here = SaveFiles.Scan(pair.Value,false,false).FirstOrDefault();
                if (here == null || here.Damaged) continue;
                DateTime mine = here.Saved ?? here.Time, theirs = pair.Key.Saved ?? pair.Key.Time;
                if (mine > theirs.AddMinutes(1)) { plan.Slots.RemoveAt(i); kept++; }
            } catch (Exception e) { if (!(e is Problem || e is IOException || e is UnauthorizedAccessException)) throw; }
        }
        for (int i = plan.Storage.Count - 1; i >= 0; i--) {
            var file = plan.Storage[i];
            try {
                if (File.Exists(file.Value) && File.GetLastWriteTimeUtc(file.Value) > File.GetLastWriteTimeUtc(file.Key).AddMinutes(1)) plan.Storage.RemoveAt(i);
            } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException)) throw; }
        }
        return kept;
    }
    internal static void Compare(SaveImport plan,out int newer,out int fresh) {
        newer = 0; fresh = 0;
        foreach (var pair in plan.Slots) {
            if (!Directory.Exists(pair.Value)) { fresh++; continue; }
            try {
                var here = SaveFiles.Scan(pair.Value,false,false).FirstOrDefault();
                if (here == null || here.Damaged) { fresh++; continue; }
                DateTime mine = here.Saved ?? here.Time, theirs = pair.Key.Saved ?? pair.Key.Time;
                if (mine > theirs.AddMinutes(1)) newer++;
                else if (theirs > mine.AddMinutes(1)) fresh++;
            } catch (Exception e) { if (!(e is Problem || e is IOException || e is UnauthorizedAccessException)) throw; fresh++; }
        }
    }
    internal static List<ForeignSource> Find(List<string> ours,string active,IEnumerable<string> games,string game = null) {
        var sources = new List<ForeignSource>();
        foreach (var data in Candidates(Apps(),Places(games))) {
            string full;
            try { full = Files.Full(data); } catch (Problem) { continue; }
            if (ours.Any(o => Files.Within(full,o) || Files.Within(o,full))) continue;
            var source = Read(full,active,game);
            if (source != null && source.Slots > 0) sources.Add(source);
        }
        return sources.OrderByDescending(s => s.Newest).ToList();
    }
}
}
