// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;

namespace Coroq {
internal static class KelvaroqImport {
    internal const string Tool = "Kelvaroq", Marker = ".kelvaroq-imported", Title = "Import from Kelvaroq", StageName = ".kelvaroq-import", AsideName = ".before-import";
    internal const int MostTries = 5;
    const string SessionLock = "session.lock", SettingsName = "settings", TriesLine = "tries ", MissingLine = "missing ";
    static readonly string[] LeftFolders = {"cache","updates","outbox",StageName};
    static readonly string[] LeftFiles = {"enroll-code","send-consent.json"};
    static readonly string[] LeftKinds = {".log",".dmp"};
    static readonly string[] LeftHeads = {"crash-","launcher-crash-","exit-origin"};
    internal static readonly List<string> Said = new List<string>();
    internal static bool Imported, Library, Elsewhere;
    internal static int SavesKept;
    internal static volatile bool Stopped;
    internal static Problem Trouble;
    internal static Func<string,long> FreeSpace = FormerFolders.Free;
    internal static Func<bool> Playing = () => EngineNames.Any(Runs);
    internal static Action Step;
    static readonly string[] EngineNames = {"kelvaroq-engine","kelvaroq-engine-znver5","kelvaroq-engine-znver4"};

    sealed class Unit { internal string Rel; internal long Bytes; internal bool Folder; }
    sealed class Root {
        internal string From, To, Source, Target;
        internal List<string> Missing;
        internal readonly List<string> Lost = new List<string>();
        internal List<Unit> Units;
        internal int Tries, Kept, Links;
        internal bool Fresh;
        internal string MarkerPath { get { return Path.Combine(To,Marker); } }
        internal string Stage { get { return Path.Combine(To,StageName); } }
        internal bool Due() {
            Missing = null; Tries = 0;
            if (!Directory.Exists(From)) return false;
            if (!File.Exists(MarkerPath)) return true;
            var lines = File.ReadAllLines(MarkerPath,Encoding.UTF8);
            var missing = lines.Where(l => l.StartsWith(MissingLine,StringComparison.Ordinal)).Select(l => l.Substring(MissingLine.Length)).Where(Inside).ToList();
            string tries = lines.FirstOrDefault(l => l.StartsWith(TriesLine,StringComparison.Ordinal));
            if (missing.Count == 0 || tries == null || !Int32.TryParse(tries.Substring(TriesLine.Length),NumberStyles.None,CultureInfo.InvariantCulture,out Tries) || Tries >= MostTries) return false;
            Missing = missing;
            return true;
        }
        static bool Inside(string rel) { return rel.Length > 0 && !Path.IsPathRooted(rel) && !rel.Split('\\','/').Contains(".."); }
        internal void Mark() {
            var lines = new List<string>{ "from " + Source };
            if (Lost.Count > 0) { lines.Add(TriesLine + (Tries + 1).ToString(CultureInfo.InvariantCulture)); lines.AddRange(Lost.Select(m => MissingLine + m)); }
            Files.WriteAtomic(MarkerPath,String.Join("\n",lines) + "\n");
        }
        internal bool There(string rel) { string to = Path.Combine(To,rel); return File.Exists(to) || Directory.Exists(to); }
        internal string Shown(string rel) { return Path.Combine(Source,rel); }
    }
    sealed class Quit : Exception {}

    static void Say(string line) { Said.Add(Title + ": " + line); }
    static Root Of(string root,string shown) {
        if (String.IsNullOrEmpty(root) || !Path.IsPathRooted(root)) return null;
        return new Root { From = Path.Combine(root,Tool), To = Path.Combine(root,ProductNames.Product), Source = shown + "\\" + Tool, Target = shown + "\\" + ProductNames.Product };
    }
    static List<Root> Due(string roaming,string local) {
        var due = new List<Root>();
        foreach (var root in new[]{ Of(local,"%LOCALAPPDATA%"), Of(roaming,"%APPDATA%") }) {
            try { if (root != null && root.Due()) due.Add(root); }
            catch (Exception e) { if (!Expected(e)) throw; Say(root.Source + " could not be read (" + Files.Reason(e) + "); the import is tried again at the next start"); }
        }
        return due;
    }
    static bool Runs(string name) {
        var found = Process.GetProcessesByName(name);
        foreach (var p in found) p.Dispose();
        return found.Length > 0;
    }
    static bool Open(params string[] roots) {
        return Playing() || roots.Where(r => !String.IsNullOrEmpty(r) && Path.IsPathRooted(r)).Select(r => Path.Combine(r,Tool)).Any(f => ProfileFile.Held(f) || ProfileFile.Held(Path.Combine(f,SettingsName)));
    }

    internal static void Run(string roaming,string local,Action<long,long> progress = null,int wait = 30) {
        if (Due(roaming,local).Count == 0) return;
        string at = new[]{ roaming,local }.First(r => !String.IsNullOrEmpty(r) && Path.IsPathRooted(r));
        try {
            using (var held = Hold(Path.Combine(at,ProductNames.Product + "-import.lock"),wait)) {
                if (held == null) { Elsewhere = !Stopped; Say("another Coroq is importing; the import is tried again at the next start"); return; }
                var due = Due(roaming,local);
                if (due.Count == 0) return;
                if (Open(roaming,local)) {
                    Say(Tool + " is open; the import is tried again at the next start");
                    Trouble = new Problem("kelvaroqImportOpen");
                    return;
                }
                All(due,progress);
            }
        } catch (Quit) { Stopped = true; Say("stopped; the import goes on at the next start"); }
        catch (Exception e) {
            if (!Expected(e)) throw;
            Say("not finished (" + Files.Reason(e) + "); the import is tried again at the next start");
            Trouble = new Problem("kelvaroqImportFailed",Files.Reason(e));
        }
    }

    static void All(List<Root> due,Action<long,long> progress) {
        var failed = new List<string>();
        foreach (var root in due) {
            root.Fresh = root.Missing == null && Unused(root);
            root.Units = Units(root,failed);
            var there = root.Units.Where(u => root.There(u.Rel) && !(root.Fresh && OwnFiles.Contains(u.Rel,Files.Names))).ToList();
            root.Units = root.Units.Except(there).ToList();
            root.Kept = there.Count;
            SavesKept += there.Count(u => u.Folder && SaveFiles.Differs(Path.Combine(root.From,u.Rel),Path.Combine(root.To,u.Rel)));
        }
        if (!Room(due)) return;
        long total = due.Sum(r => r.Units.Sum(u => u.Bytes)), done = 0;
        foreach (var root in due) {
            Files.RemoveTree(root.Stage);
            Directory.CreateDirectory(root.Stage);
            try {
                if (root.Fresh) SetAside(root);
                foreach (var unit in root.Units) {
                    long before = done;
                    try {
                        Take(root,unit,bytes => { done += bytes; if (progress != null) progress(Math.Min(done,total),total); });
                        if (unit.Rel == SettingsName) Library = true;
                    } catch (Exception e) {
                        if (!Expected(e) || Files.DiskFull(e)) throw;
                        root.Lost.Add(unit.Rel);
                        failed.Add(root.Shown(unit.Rel) + ": " + Files.Reason(e));
                    }
                    done = before + unit.Bytes;
                }
                root.Mark();
                if (root.Missing == null) Imported = true;
                Say((root.Missing == null ? "settings, library and saves" : "files left out before") + " copied from " + root.Source + " to " + root.Target
                    + (root.Fresh ? "; Coroq's own settings, without a game, set aside" : "") + (root.Kept > 0 ? "; already there and left as they are: " + root.Kept : "")
                    + (root.Links > 0 ? "; links left out: " + root.Links : ""));
            } finally { try { Files.RemoveTree(root.Stage); } catch (Exception e) { if (!Expected(e)) throw; } }
        }
        if (failed.Count == 0) return;
        Say(failed.Count + " files could not be copied (first: " + failed[0] + "); they are tried again at the next start");
        var first = due.First(r => r.Lost.Count > 0);
        Trouble = new Problem("kelvaroqImportPartly",failed.Count,first.Shown(first.Lost[0]));
    }
    static bool Room(List<Root> due) {
        foreach (var disk in due.GroupBy(r => Path.GetPathRoot(r.To),Files.Names)) {
            long need = disk.Sum(r => r.Units.Sum(u => u.Bytes)) + FormerFolders.Margin, free = FreeSpace(disk.First().To);
            if (need == FormerFolders.Margin || free < 0 || free >= need) continue;
            Trouble = new Problem("kelvaroqImportNoRoom",disk.Key.TrimEnd('\\'),need >> 20,free >> 20);
            Say("not enough room on " + disk.Key + ": " + (need >> 20) + " MB needed, " + (free >> 20) + " MB free; the import is tried again at the next start");
            return false;
        }
        return true;
    }

    static readonly string[] OwnFiles = {SettingsName,GraphicsSettings.FileName};
    static bool Unused(Root root) {
        string ours = Path.Combine(root.To,SettingsName), theirs = Path.Combine(root.From,SettingsName);
        return File.Exists(ours) && File.Exists(theirs) && Games(ours) == 0 && Games(theirs) > 0;
    }
    static void SetAside(Root root) {
        foreach (string file in OwnFiles.Where(n => File.Exists(Path.Combine(root.From,n))).Select(n => Path.Combine(root.To,n)).Where(File.Exists)) {
            if (File.Exists(file + AsideName)) File.Delete(file + AsideName);
            File.Move(file,file + AsideName);
        }
    }
    static int Games(string settings) {
        try {
            var doc = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(settings,Encoding.UTF8));
            object games;
            return doc != null && doc.TryGetValue("library",out games) && games is ICollection ? ((ICollection)games).Count : -1;
        } catch (Exception e) { if (Expected(e) || e is InvalidOperationException) return -1; throw; }
    }

    static bool Hex(string name) { return name.Length == 8 && name.All(Uri.IsHexDigit); }
    static bool Container(string rel) {
        var parts = rel.Split('\\');
        int n = parts.Length;
        return n >= 5 && Files.Names.Equals(parts[n - 4],"saves") && Hex(parts[n - 5]);
    }
    static long Weight(string folder) {
        try {
            return new DirectoryInfo(folder).GetFileSystemInfos().Where(e => (e.Attributes & FileAttributes.ReparsePoint) == 0)
                .Sum(e => e is DirectoryInfo ? Weight(e.FullName) : ((FileInfo)e).Length);
        } catch (Exception e) { if (!Expected(e)) throw; return 0; }
    }
    static List<Unit> Units(Root root,List<string> failed) {
        var found = new List<Unit>();
        foreach (string rel in root.Missing ?? new List<string>{ "" }) Add(root,rel,found,failed);
        return found.OrderBy(u => u.Rel == SettingsName).ToList();
    }
    static void Add(Root root,string rel,List<Unit> found,List<string> failed) {
        string from = Path.Combine(root.From,rel);
        if (File.Exists(from)) found.Add(new Unit { Rel = rel, Bytes = new FileInfo(from).Length });
        else if (!Directory.Exists(from)) return;
        else if (Container(rel)) found.Add(new Unit { Rel = rel, Folder = true, Bytes = Weight(from) });
        else Walk(root,rel,found,failed);
    }
    static void Walk(Root root,string rel,List<Unit> found,List<string> failed) {
        string folder = Path.Combine(root.From,rel);
        bool top = rel.Length == 0;
        FileSystemInfo[] entries;
        try { entries = new DirectoryInfo(folder).GetFileSystemInfos(); }
        catch (Exception e) {
            if (!Expected(e) || top) throw;
            root.Lost.Add(rel); failed.Add(root.Shown(rel) + ": " + Files.Reason(e));
            return;
        }
        foreach (var entry in entries) {
            if (Left(entry,top)) continue;
            if ((entry.Attributes & FileAttributes.ReparsePoint) != 0 && !(top && entry is DirectoryInfo && Outside(entry.FullName,folder))) { root.Links++; continue; }
            Add(root,Path.Combine(rel,entry.Name),found,failed);
        }
    }
    static bool Outside(string link,string folder) {
        try {
            string target = Confined.FinalFolder(link), here = Confined.FinalFolder(folder);
            return target != null && here != null && !Files.Within(here,target) && !Files.Within(target,here);
        } catch (Exception e) { if (!Expected(e)) throw; return false; }
    }
    static bool Left(FileSystemInfo entry,bool top) {
        string name = entry.Name;
        if (String.Equals(name,SessionLock,StringComparison.OrdinalIgnoreCase)) return true;
        if (!top) return false;
        if (entry is DirectoryInfo) return LeftFolders.Contains(name,StringComparer.OrdinalIgnoreCase);
        return LeftFiles.Contains(name,StringComparer.OrdinalIgnoreCase)
            || LeftKinds.Any(kind => name.EndsWith(kind,StringComparison.OrdinalIgnoreCase))
            || LeftHeads.Any(head => name.StartsWith(head,StringComparison.OrdinalIgnoreCase));
    }

    static void Take(Root root,Unit unit,Action<long> copied) {
        string from = Path.Combine(root.From,unit.Rel), to = Path.Combine(root.To,unit.Rel), stage = Path.Combine(root.Stage,"next");
        Files.RemoveTree(stage);
        if (File.Exists(stage)) File.Delete(stage);
        if (unit.Folder) Tree(from,stage,copied);
        else Carry(from,stage,unit.Rel.IndexOf('\\') < 0,copied);
        Directory.CreateDirectory(Path.GetDirectoryName(to));
        if (unit.Folder) Directory.Move(stage,to); else File.Move(stage,to);
    }
    static void Tree(string from,string to,Action<long> copied) {
        Directory.CreateDirectory(to);
        foreach (var entry in new DirectoryInfo(from).GetFileSystemInfos()) {
            if ((entry.Attributes & FileAttributes.ReparsePoint) != 0) throw new IOException(entry.Name + " is a link");
            string target = Path.Combine(to,entry.Name);
            if (entry is DirectoryInfo) Tree(entry.FullName,target,copied); else Carry(entry.FullName,target,true,copied);
        }
    }
    static void Carry(string from,string to,bool flush,Action<long> copied) {
        var time = File.GetLastWriteTimeUtc(from);
        using (var input = new FileStream(from,FileMode.Open,FileAccess.Read,FileShare.Read | FileShare.Delete))
        using (var output = new FileStream(to,FileMode.Create,FileAccess.Write,FileShare.None)) {
            var buffer = new byte[1 << 18];
            for (int n; (n = input.Read(buffer,0,buffer.Length)) > 0; ) {
                if (Step != null) Step();
                if (Stopped) throw new Quit();
                output.Write(buffer,0,n);
                copied(n);
            }
        }
        if (from.EndsWith(".json",StringComparison.OrdinalIgnoreCase)) Ours(to);
        File.SetLastWriteTimeUtc(to,time);
        if (flush) Files.Settle(to);
    }

    internal static string Repoint(string path,params string[] roots) {
        if (String.IsNullOrEmpty(path)) return path;
        string trimmed = path.TrimEnd('\\');
        foreach (string root in roots) {
            if (String.IsNullOrEmpty(root)) continue;
            string from = Path.Combine(root,Tool);
            if (!Files.Names.Equals(trimmed,from) && !trimmed.StartsWith(from + "\\",StringComparison.OrdinalIgnoreCase)) continue;
            return Path.Combine(root,ProductNames.Product) + trimmed.Substring(from.Length);
        }
        return path;
    }

    static FileStream Hold(string path,int wait) {
        var started = DateTime.UtcNow;
        while (true) {
            try { return new FileStream(path,FileMode.OpenOrCreate,FileAccess.ReadWrite,FileShare.None,1,FileOptions.DeleteOnClose); }
            catch (Exception e) {
                double waited = (DateTime.UtcNow - started).TotalSeconds;
                if (!(e is IOException) && (!(e is UnauthorizedAccessException) || waited > 2)) throw;
                if (Stopped || (wait >= 0 && waited > wait)) return null;
                Thread.Sleep(250);
            }
        }
    }

    static readonly Regex TheirFormat = new Regex("(\"format\"\\s*:\\s*\")kelvaroq-",RegexOptions.CultureInvariant);
    static readonly Regex TheirProduct = new Regex("(\"product\"\\s*:\\s*\")kelvaroq(\")",RegexOptions.CultureInvariant);

    internal static bool Ours(string path) {
        var info = new FileInfo(path);
        if (!info.Exists || info.Length > 8 << 20) return false;
        string text = File.ReadAllText(path,Encoding.UTF8);
        string next = TheirProduct.Replace(TheirFormat.Replace(text,"$1coroq-"),"$1coroq$2");
        if (next == text) return false;
        File.WriteAllText(path,next,new UTF8Encoding(false));
        return true;
    }

    static bool Expected(Exception e) {
        return Diagnostics.Unavailable(e) || e is ArgumentException || e is NotSupportedException;
    }
}
}
