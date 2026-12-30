// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;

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
    const int VisitLimit = 8000, WidthLimit = 400, Levels = 3, DeepMs = 10000;
    static readonly string[] Skipped = {"Windows","Program Files","Program Files (x86)","ProgramData","$Recycle.Bin","System Volume Information",
        "Recovery","PerfLogs","AppData","node_modules",".git","Microsoft","Packages","Temp","Coroq","Kelvaroq","VODKA"};

    static bool Hex(string name,int length) { return name != null && name.Length == length && name.All(Uri.IsHexDigit); }
    static bool Hidden(DirectoryInfo d) {
        try { return (d.Attributes & (FileAttributes.Hidden | FileAttributes.System)) != 0 || FolderPath.Linked(d.FullName,d.Attributes); }
        catch (Exception e) { if (e is IOException || e is UnauthorizedAccessException) return true; throw; }
    }
    static IEnumerable<string> Children(string folder,ref int visits,int most = VisitLimit) {
        var list = new List<string>();
        if (visits > VisitLimit) return list;
        int seen = 0;
        try {
            foreach (var d in new DirectoryInfo(folder).EnumerateDirectories()) {
                if (++visits > VisitLimit || ++seen > most) break;
                if (Hidden(d) || Skipped.Any(s => String.Equals(s,d.Name,StringComparison.OrdinalIgnoreCase))) continue;
                list.Add(d.FullName);
            }
        } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException)) throw; }
        return list;
    }
    internal static bool OnlineOnly(FileAttributes attributes) { return ((int)attributes & 0x441000) != 0; }
    internal static bool Looks(string data) {
        try {
            if (!Directory.Exists(data)) return false;
            foreach (var title in Directory.EnumerateDirectories(data)) {
                var saves = new DirectoryInfo(Path.Combine(title,"saves"));
                if (Hex(Path.GetFileName(title),8) && saves.Exists && !saves.EnumerateFiles("*",SearchOption.AllDirectories).Any(f => OnlineOnly(f.Attributes))) return true;
            }
        } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException)) throw; }
        return false;
    }
    internal static List<string> Candidates(IEnumerable<string> apps,IEnumerable<string> places,IEnumerable<string> named = null) {
        var found = new List<string>();
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        int visits = 0;
        Action<string> data = folder => { if (seen.Add(folder) && Looks(folder)) found.Add(folder); };
        Action<string> consider = folder => data(Path.Combine(folder,"data"));
        foreach (var folder in named ?? new string[0]) { data(folder); consider(folder); }
        foreach (var app in apps.Where(a => !String.IsNullOrEmpty(a) && Directory.Exists(a)))
            foreach (var child in Children(app,ref visits)) {
                consider(child); data(child); data(Path.Combine(child,"data-2"));
                foreach (var pointed in Pointers(child)) { data(pointed); consider(pointed); }
                if (String.Equals(Path.GetFileName(child),"Programs",StringComparison.OrdinalIgnoreCase))
                    foreach (var program in Children(child,ref visits)) consider(program);
                string profiles = Path.Combine(child,"profiles");
                if (Directory.Exists(profiles)) foreach (var profile in Children(profiles,ref visits)) consider(profile);
            }
        var next = new Queue<KeyValuePair<string,int>>(places.Where(p => !String.IsNullOrEmpty(p) && Directory.Exists(p)).Select(p => new KeyValuePair<string,int>(p,0)));
        var walked = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        visits = 0;
        var clock = System.Diagnostics.Stopwatch.StartNew();
        while (next.Count > 0) {
            var place = next.Dequeue();
            if (!walked.Add(place.Key.TrimEnd('\\'))) continue;
            consider(place.Key);
            if (place.Key.EndsWith("data",StringComparison.OrdinalIgnoreCase)) data(place.Key);
            foreach (var pointed in Pointers(place.Key)) { data(pointed); consider(pointed); }
            if (place.Value < Levels - 1 || place.Value < Levels && clock.ElapsedMilliseconds < DeepMs) foreach (var child in Children(place.Key,ref visits,WidthLimit)) next.Enqueue(new KeyValuePair<string,int>(child,place.Value + 1));
        }
        return found;
    }
    static readonly Regex Folders = new Regex("\"(data|folder|dataDir|dataBefore)\"\\s*:\\s*(\"(?:[^\"\\\\]|\\\\.){4,1024}\")",RegexOptions.CultureInvariant);
    static IEnumerable<string> Named(string file,int most,string tail) {
        var list = new List<string>();
        try {
            if (!File.Exists(file) || new FileInfo(file).Length > most) return list;
            foreach (Match m in Folders.Matches(File.ReadAllText(file,Encoding.UTF8))) {
                bool profile = m.Groups[1].Value == "folder";
                if (profile && tail == null) continue;
                try { string path = Files.Full(Files.Json.Deserialize<string>(m.Groups[2].Value)); list.Add(profile ? Path.Combine(path,tail) : path); }
                catch (Exception e) { if (!(e is Problem || e is ArgumentException || e is InvalidOperationException || e is NotSupportedException || e is PathTooLongException)) throw; }
            }
        } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException)) throw; }
        return list;
    }
    internal static List<string> Named(string roaming) {
        var list = new List<string>();
        if (String.IsNullOrEmpty(roaming)) return list;
        foreach (string tool in new[]{ ProductNames.Product }) {
            string folder = Path.Combine(roaming,tool);
            try {
                if (!Directory.Exists(folder)) continue;
                foreach (string file in Directory.GetFiles(folder,"settings*").OrderByDescending(f => File.GetLastWriteTimeUtc(f)).Take(8)) list.AddRange(Named(file,4 << 20,"data"));
            } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException)) throw; }
        }
        return list.Distinct(StringComparer.OrdinalIgnoreCase).ToList();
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
            list.AddRange(Named(Path.Combine(folder,"launcher-config.json"),65536,null));
        } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException)) throw; }
        return list;
    }
    internal static List<string> Apps() {
        var apps = new List<string> { Product.PcLocal, Product.PcRoaming };
        string user = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        if (!String.IsNullOrEmpty(user) && Product.ProfileDir == null) apps.Add(Path.Combine(user,"AppData","LocalLow"));
        return apps;
    }
    internal static Func<IEnumerable<string>,List<string>> PlacesProbe;
    internal static List<string> Places(IEnumerable<string> games) {
        if (PlacesProbe != null) return PlacesProbe(games);
        var places = new List<string>();
        foreach (var special in new[]{Environment.SpecialFolder.DesktopDirectory,Environment.SpecialFolder.MyDocuments}) {
            string path = Environment.GetFolderPath(special);
            if (!String.IsNullOrEmpty(path)) places.Add(path);
        }
        string user = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        if (!String.IsNullOrEmpty(user)) { places.Add(Path.Combine(user,"Downloads")); places.Add(user); }
        string home = Product.Base.TrimEnd('\\');
        places.Add(home); places.Add(Path.GetDirectoryName(home));
        foreach (var game in games ?? new string[0]) {
            try {
                var folder = new DirectoryInfo(Path.GetDirectoryName(game));
                places.Add(folder.FullName);
                for (int up = 0; up < 2 && folder.Parent != null; up++) { folder = folder.Parent; places.Add(folder.FullName); }
            } catch (Exception e) { if (!(e is ArgumentException || e is PathTooLongException || e is NotSupportedException || e is System.Security.SecurityException)) throw; }
        }
        try {
            foreach (var drive in DriveInfo.GetDrives())
                if ((drive.DriveType == DriveType.Fixed || drive.DriveType == DriveType.Removable) && drive.IsReady) places.Add(drive.RootDirectory.FullName);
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
    internal static string Called(string data) {
        string own = Path.GetFileName(data), install = Path.GetDirectoryName(data);
        if (!own.StartsWith("data",StringComparison.OrdinalIgnoreCase)) return SaveFiles.Shown(own);
        if (install == null || Path.GetFileName(install).Length == 0) return SaveFiles.Shown(data);
        string holder = Path.GetDirectoryName(install), held = holder == null ? "" : Path.GetFileName(holder);
        if (String.Equals(held,"profiles",StringComparison.OrdinalIgnoreCase)) return NameOf(Path.GetDirectoryName(holder));
        return held.EndsWith("-profiles",StringComparison.OrdinalIgnoreCase) ? SaveFiles.Shown(held) : NameOf(install);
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
            var source = new ForeignSource { Data = data, Install = Path.GetFileName(data).StartsWith("data",StringComparison.OrdinalIgnoreCase) ? Path.GetDirectoryName(data) : data, Slots = all.Count };
            source.Name = Called(data);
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
        var newer = new List<SaveSlot>();
        Compare(plan,newer,out plan.Fresh);
        plan.NewerHere = newer.Count; plan.AtStake = Foremost(newer);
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
    static void Compare(SaveImport plan,List<SaveSlot> newer,out int fresh) {
        fresh = 0;
        foreach (var pair in plan.Slots) {
            if (!Directory.Exists(pair.Value)) { fresh++; continue; }
            try {
                var here = SaveFiles.Scan(pair.Value,false,false).FirstOrDefault();
                if (here == null || here.Damaged) { fresh++; continue; }
                DateTime mine = here.Saved ?? here.Time, theirs = pair.Key.Saved ?? pair.Key.Time;
                if (mine > theirs.AddMinutes(1)) newer.Add(here);
                else if (theirs > mine.AddMinutes(1)) fresh++;
            } catch (Exception e) { if (!(e is Problem || e is IOException || e is UnauthorizedAccessException)) throw; fresh++; }
        }
    }
    static bool Taken(string data,List<string> ours) {
        string holder = Path.GetDirectoryName(Path.GetDirectoryName(data)), here = KelvaroqImport.Repoint(data,Product.Local,Product.Roaming);
        return holder != null && String.Equals(Path.GetFileName(holder),"profiles",StringComparison.OrdinalIgnoreCase) && ours.Contains(here,Files.Names);
    }
    internal static List<string> Kept(IEnumerable<string> folders) { return folders.Where(x => !String.IsNullOrWhiteSpace(x) && x.Length <= 1024).Distinct(Files.Names).Take(32).ToList(); }
    internal static List<ForeignSource> Find(List<string> ours,string active,IEnumerable<string> games,List<string> known,string game = null) {
        return Sources(Candidates(Apps(),Places(games),known.Concat(Named(Product.PcRoaming))),ours,active,game);
    }
    internal static List<ForeignSource> Again(List<string> ours,string active,List<string> known,string game = null) { return Sources(known.Where(Looks),ours,active,game); }
    static List<ForeignSource> Sources(IEnumerable<string> folders,List<string> ours,string active,string game) {
        var sources = new List<ForeignSource>();
        var seen = new HashSet<string>(Files.Names);
        foreach (var data in folders) {
            string full;
            try { full = Files.Full(data); } catch (Problem) { continue; }
            if (!seen.Add(full) || ours.Any(o => Files.Within(full,o) || Files.Within(o,full)) || Taken(full,ours)) continue;
            var source = Read(full,active,game);
            if (source != null && source.Slots > 0) sources.Add(source);
        }
        return sources.OrderByDescending(s => s.Newest).ToList();
    }
}
}
