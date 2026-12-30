// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Text;

namespace Coroq {
internal sealed class SavedFile {
    public string path { get; set; }
    public long size { get; set; }
    public string sha256 { get; set; }
}
internal sealed class Manifest {
    public int format_version { get; set; }
    public string launcher_version { get; set; }
    public string engine_build { get; set; }
    public string created_at { get; set; }
    public string label { get; set; }
    public string reason { get; set; }
    public List<SavedFile> files { get; set; }
    public List<string> directories { get; set; }
    public string save_label { get; set; }
    public double? save_progress { get; set; }
}
internal sealed class Snapshot {
    internal string Path;
    internal Manifest Info;
    internal bool Damaged;
    internal DateTime Time { get { return DateTime.ParseExact(Info.created_at,"o",CultureInfo.InvariantCulture,DateTimeStyles.RoundtripKind).ToUniversalTime(); } }
}

internal static class Archives {
    const long MaxBytes = 64L * 1024 * 1024 * 1024;
    internal static string Write(string folder, string history, string build, string reason, string label) {
        Files.Separate(folder,history);
        if (FolderPath.Enabled) Files.SafeRoot(history);
        Directory.CreateDirectory(history);
        var now = DateTime.UtcNow;
        var m = new Manifest { format_version = 1, launcher_version = Product.Version, engine_build = build,
            created_at = now.ToString("o"), reason = reason, label = label, files = new List<SavedFile>(), directories = new List<string>() };
        string temp = Files.Unique(history), final = Path.Combine(history,now.ToString("yyyyMMdd-HHmmss-fffffff",CultureInfo.InvariantCulture) + "-" + Guid.NewGuid().ToString("N") + ".zip");
        try {
            using (var disk = new FileStream(temp,FileMode.CreateNew))
            {
                using (var archive = new ZipArchive(disk,ZipArchiveMode.Create,true)) {
                    foreach (string path in Files.Tree(folder)) {
                        string rel = path.Substring(folder.TrimEnd('\\').Length + 1).Replace('\\','/');
                        ValidateName(rel);
                        if (Directory.Exists(path)) { m.directories.Add(rel); continue; }
                        var entry = archive.CreateEntry("data/" + rel,CompressionLevel.Fastest);
                        using (var input = File.OpenRead(path))
                        using (var output = entry.Open()) {
                            var item = new SavedFile { path = rel, size = input.Length, sha256 = Files.Hash(input) };
                            input.Position = 0; input.CopyTo(output); m.files.Add(item);
                        }
                    }
                    Newest(folder,m);
                    using (var w = new StreamWriter(archive.CreateEntry("manifest.json").Open(),new UTF8Encoding(false))) w.Write(Files.Json.Serialize(m));
                }
                disk.Flush(true);
            }
            Inspect(temp,null); File.Move(temp,final);
            return final;
        } finally { File.Delete(temp); }
    }
    static void Newest(string folder,Manifest m) {
        try {
            var newest = SaveFiles.List(folder).FirstOrDefault(s => !s.Damaged && s.Progress.HasValue);
            if (newest == null) return;
            m.save_label = SaveFiles.Shown(newest.Label);
            m.save_progress = Math.Round(newest.Progress.Value,4);
        } catch (Exception e) { if (!(e is Problem || e is IOException || e is UnauthorizedAccessException)) throw; }
    }
    internal static bool Unchanged(string folder,string history) {
        var newest = History(history).FirstOrDefault(s => !s.Damaged);
        if (newest == null || !Directory.Exists(folder)) return false;
        var now = new Dictionary<string,string>(StringComparer.Ordinal);
        foreach (string path in Files.Tree(folder)) {
            if (Directory.Exists(path)) continue;
            string rel = path.Substring(folder.TrimEnd('\\').Length + 1).Replace('\\','/');
            using (var input = File.OpenRead(path)) now[rel] = Files.Hash(input);
        }
        string hash;
        return now.Count == newest.Info.files.Count
            && newest.Info.files.All(f => now.TryGetValue(f.path,out hash) && String.Equals(hash,f.sha256,StringComparison.OrdinalIgnoreCase));
    }
    internal const string PinsFile = "pinned.json";
    internal static HashSet<string> Pinned(string history) { return ReadPins(history) ?? new HashSet<string>(); }
    static HashSet<string> ReadPins(string history) {
        var pins = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        string file = Path.Combine(history,PinsFile);
        if (!File.Exists(file)) return pins;
        List<string> names = null;
        try { if (new FileInfo(file).Length <= 1 << 20) names = Files.Json.Deserialize<List<string>>(File.ReadAllText(file)); }
        catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is InvalidOperationException)) throw; }
        if (names == null) return null;
        foreach (string name in names) if (name != null && name.EndsWith(".zip",StringComparison.OrdinalIgnoreCase) && name.IndexOfAny(new[]{'\\','/'}) < 0) pins.Add(name);
        return pins;
    }
    internal static void Pin(string history,string snapshot,bool on) {
        var pins = ReadPins(history);
        if (pins == null) throw new Problem("pinsUnreadable");
        string name = Path.GetFileName(snapshot);
        if (on) pins.Add(name); else pins.Remove(name);
        pins.RemoveWhere(n => !File.Exists(Path.Combine(history,n)));
        Files.WriteAtomic(Path.Combine(history,PinsFile),Files.Json.Serialize(pins.OrderBy(n => n,StringComparer.Ordinal).ToList()));
    }
    internal static void Delete(string history,string snapshot) {
        var pins = ReadPins(history);
        if (pins == null) throw new Problem("pinsUnreadable");
        File.Delete(snapshot);
        if (pins.Contains(Path.GetFileName(snapshot))) Pin(history,snapshot,false);
    }
    internal static void ValidateName(string rel) {
        try {
            if (String.IsNullOrEmpty(rel) || rel.Contains('\\')) throw new Problem("unsafePath");
            foreach (string part in rel.Split('/')) Files.ValidPart(part);
        } catch (Problem e) {
            if (FolderPath.Enabled) e.Folder = new FolderIssue("saveFilesFilter",rel,"folderEntry");
            throw;
        }
    }
    static Manifest Header(ZipArchive z) {
        var e = z.GetEntry("manifest.json");
        if (e == null || e.Length > 8 * 1024 * 1024) throw new Problem("badArchive");
        Manifest m;
        using (var stream = e.Open()) {
            byte[] raw = new byte[(int)e.Length];
            for (int pos = 0; pos < raw.Length;) {
                int count = stream.Read(raw,pos,raw.Length - pos);
                if (count == 0) throw new Problem("badArchive");
                pos += count;
            }
            if (stream.ReadByte() != -1) throw new Problem("badArchive");
            m = Files.Json.Deserialize<Manifest>(new UTF8Encoding(false,true).GetString(raw).TrimStart('\uFEFF'));
        }
        if (m == null || m.format_version != 1) throw new Problem("archiveVersion");
        DateTime time;
        if (m.files == null || m.directories == null || m.files.Count + m.directories.Count > 100000 ||
            m.files.Any(f => f == null || f.size < 0 || String.IsNullOrEmpty(f.path) || f.sha256 == null || f.sha256.Length != 64) ||
            String.IsNullOrEmpty(m.engine_build) || String.IsNullOrEmpty(m.launcher_version) ||
            !DateTime.TryParseExact(m.created_at,"o",CultureInfo.InvariantCulture,DateTimeStyles.RoundtripKind,out time)) throw new Problem("badArchive");
        return m;
    }
    internal static Manifest Inspect(string file, string stage) {
        using (var disk = File.OpenRead(file))
        using (var z = new ZipArchive(disk,ZipArchiveMode.Read)) {
            var m = Header(z);
            if (z.Entries.Count != m.files.Count + 1) throw new Problem("badArchive");
            var used = new HashSet<string>(Files.Names);
            var entries = z.Entries.ToDictionary(e => e.FullName,StringComparer.Ordinal);
            foreach (var d in m.directories) {
                ValidateName(d);
                if (!used.Add(d)) throw new Problem("badArchive");
                if (stage != null) Directory.CreateDirectory(Path.Combine(stage,d));
            }
            var directories = new HashSet<string>(used,Files.Names);
            foreach (var rel in m.directories.Concat(m.files.Select(f => f == null ? null : f.path))) {
                ValidateName(rel);
                int separator = rel.LastIndexOf('/');
                if (separator >= 0 && !directories.Contains(rel.Substring(0,separator))) throw new Problem("badArchive");
            }
            long total = 0;
            var buffer = new byte[131072];
            foreach (var f in m.files) {
                ValidateName(f.path);
                ZipArchiveEntry e;
                if (!used.Add(f.path) || !entries.TryGetValue("data/" + f.path,out e) || f.size < 0 ||
                    f.size > MaxBytes - total || e.Length != f.size) throw new Problem("badArchive");
                total += f.size;
                var dest = stage == null ? null : Path.Combine(stage,f.path);
                if (dest != null) Directory.CreateDirectory(Path.GetDirectoryName(dest));
                using (var source = e.Open())
                using (var output = dest == null ? Stream.Null : new FileStream(dest,FileMode.CreateNew))
                using (var hash = System.Security.Cryptography.SHA256.Create()) {
                    long written = 0;
                    int n;
                    while ((n = source.Read(buffer,0,buffer.Length)) > 0) {
                        if ((written += n) > f.size) throw new Problem("badArchive");
                        hash.TransformBlock(buffer,0,n,buffer,0); output.Write(buffer,0,n);
                    }
                    hash.TransformFinalBlock(buffer,0,0);
                    if (written != f.size || !String.Equals(BitConverter.ToString(hash.Hash).Replace("-",""),f.sha256,StringComparison.OrdinalIgnoreCase)) throw new Problem("checksum");
                }
            }
            return m;
        }
    }
    internal static List<Snapshot> History(string history) {
        var list = new List<Snapshot>();
        if (Directory.Exists(history)) foreach (string path in Directory.EnumerateFiles(history,"*.zip")) {
            try {
                using (var disk = File.OpenRead(path))
                using (var z = new ZipArchive(disk,ZipArchiveMode.Read)) list.Add(new Snapshot { Path = path, Info = Header(z) });
            } catch (Exception ex) {
                if (!(ex is Problem || ex is InvalidDataException || ex is ArgumentException || ex is InvalidOperationException || ex is IOException)) throw;
                list.Add(new Snapshot { Path = path, Damaged = true, Info = new Manifest {
                    created_at = File.GetLastWriteTimeUtc(path).ToString("o"), reason = "badArchive", files = new List<SavedFile>(),
                    launcher_version = "?", engine_build = "unknown" } });
            }
        }
        return list.OrderByDescending(s => s.Time).ThenByDescending(s => s.Path,StringComparer.Ordinal).ToList();
    }
    internal static IEnumerable<Snapshot> Expired(IEnumerable<Snapshot> snapshots, DateTime now, int recent, int days) {
        int index = 0; var daily = new HashSet<DateTime>();
        foreach (var s in snapshots.OrderByDescending(v => v.Time)) {
            bool keepDay = days > 0 && s.Time.Date > now.Date.AddDays(-days) && daily.Add(s.Time.Date);
            if (++index > recent && !keepDay) yield return s;
        }
    }
    static bool Chosen(Snapshot s) { return s.Info.reason == "manual" || !String.IsNullOrEmpty(s.Info.label); }
    internal static void Prune(string history, Preferences prefs) {
        var pins = ReadPins(history);
        if (pins == null) return;
        foreach (var item in Expired(History(history).Where(s => !s.Damaged && !Chosen(s) && !pins.Contains(Path.GetFileName(s.Path))),DateTime.UtcNow,prefs.recent,prefs.days)) {
            try { File.Delete(item.Path); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        }
    }
    internal sealed class Replacement {
        public string destination { get; set; }
        public string token { get; set; }
        internal string Previous { get { return Beside(".previous"); } }
        internal string Incoming { get { return Beside(".incoming"); } }
        string Beside(string kind) { return Path.Combine(Path.GetDirectoryName(destination),".indica-" + token + kind); }
    }
    internal const string MarkerFile = "replacement.json", LeftFiles = "replacement-*.json";
    // Test seam for simulated failures at transactional restore boundaries.
    internal static Action<string> RestoreStep;
    static void Step(string name) { var action = RestoreStep; if (action != null) action(name); }
    static string LeftFile(string history,Replacement r) { return Path.Combine(history,LeftFiles.Replace("*",r.token)); }
    static Replacement Noted(string file) {
        if (FolderPath.Enabled) Files.NoLinks(file);
        var noted = Files.Json.Deserialize<Replacement>(File.ReadAllText(file));
        Guid token;
        if (noted == null || !Guid.TryParseExact(noted.token,"N",out token)) throw new Problem("badSettings");
        noted.token = token.ToString("N");
        return noted;
    }
    static void Clear(string note) {
        var done = Noted(note);
        Files.RemoveTree(done.Previous); Files.RemoveTree(done.Incoming); File.Delete(note);
    }
    static void Spare(Action clean) {
        try { clean(); }
        catch (Exception e) {
            if (!(FolderPath.Expected(e) || e is InvalidOperationException)) throw;
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(LogFiles.Folder,"Saves: a folder left by saves that were replaced could not be deleted (" + Files.Reason(e) + "); the next start tries again");
        }
    }
    internal static void Recover(string dest,string history) {
        string marker = Path.Combine(history,MarkerFile);
        if (File.Exists(marker)) {
            var pending = Noted(marker);
            if (!Files.Names.Equals(Files.Full(dest),pending.destination)) throw new Problem("badSettings");
            Files.NoLinks(dest); Files.NoLinks(pending.Previous); Files.NoLinks(pending.Incoming);
            if (!Directory.Exists(dest) && Directory.Exists(pending.Previous)) Files.MoveFolder(pending.Previous,dest);
            Spare(() => File.Move(marker,LeftFile(history,pending)));
        }
        if (Directory.Exists(history)) Spare(delegate { foreach (string left in Directory.GetFiles(history,LeftFiles)) Spare(() => Clear(left)); });
    }
    internal sealed class RestoreTransaction : IRecoveryTransaction {
        readonly Preferences prefs;
        readonly string destination, history, build;
        readonly Replacement pending;
        bool applied, finished, incomingMoved, hadDestination;

        internal RestoreTransaction(Preferences prefs,string destination,string history,string build,Replacement pending) {
            this.prefs = prefs; this.destination = destination; this.history = history; this.build = build; this.pending = pending;
        }
        public bool Applied { get { return applied; } }
        public void Apply() {
            if (finished) throw new InvalidOperationException("save restore is finished");
            if (applied) throw new InvalidOperationException("save restore is already applied");
            applied = true;
            hadDestination = Directory.Exists(destination);
            Step("beforeSnapshot");
            Write(destination,history,build,"beforeRestore",null);
            Step("afterSnapshot");
            File.Move(LeftFile(history,pending),Path.Combine(history,MarkerFile));
            Step("beforeLiveMove");
            if (Directory.Exists(destination)) Files.MoveFolder(destination,pending.Previous,Updater.JournalTries);
            Step("afterLiveAside");
            Files.MoveFolder(pending.Incoming,destination,Updater.JournalTries);
            incomingMoved = true;
            Step("afterLiveIn");
        }
        public void Commit() {
            if (finished) throw new InvalidOperationException("save restore is finished");
            if (!applied) throw new InvalidOperationException("save restore was not applied");
            Recover(destination,history);
            Prune(history,prefs);
            applied = false; finished = true;
        }
        public void Rollback() {
            if (finished) throw new InvalidOperationException("save restore is finished");
            if (!applied) { Recover(destination,history); finished = true; return; }
            if (Directory.Exists(pending.Previous)) {
                if (Directory.Exists(destination)) Files.RemoveTree(destination);
                Updater.Retry(pending.destination,() => Directory.Move(pending.Previous,destination));
            } else if (incomingMoved && !hadDestination && Directory.Exists(destination)) {
                Files.RemoveTree(destination);
            }
            Recover(destination,history);
            applied = false; finished = true;
        }
    }
    internal static IRecoveryTransaction PrepareRestore(string file,Preferences prefs,string history,string build) {
        if (file == null) throw new ArgumentNullException("file");
        return PrepareReplace(prefs,history,build,stage => { Inspect(file,stage); SaveFiles.KeepDates(stage); });
    }
    internal static IRecoveryTransaction PrepareClear(Preferences prefs,string history,string build) {
        return PrepareReplace(prefs,history,build,stage => {});
    }
    static IRecoveryTransaction PrepareReplace(Preferences prefs,string history,string build,Action<string> prepare) {
        string dest = prefs.ActiveData;
        Files.SafeRoot(dest); Files.Separate(dest,history);
        Recover(dest,history);
        if (FolderPath.Enabled) Files.SafeRoot(history);
        var pending = new Replacement { destination = Files.Full(dest), token = Guid.NewGuid().ToString("N") };
        Directory.CreateDirectory(Path.GetDirectoryName(pending.destination));
        Files.WriteAtomic(LeftFile(history,pending),Files.Json.Serialize(pending));
        try {
            Directory.CreateDirectory(pending.Incoming);
            prepare(pending.Incoming);
        } catch {
            Recover(dest,history);
            throw;
        }
        return new RestoreTransaction(prefs,pending.destination,history,build,pending);
    }
    static void RunRestore(IRecoveryTransaction transaction) {
        try { transaction.Apply(); transaction.Commit(); }
        catch { if (transaction.Applied) transaction.Rollback(); throw; }
    }
    internal static void Restore(string file,Preferences prefs,string history,string build) {
        RunRestore(PrepareRestore(file,prefs,history,build));
    }
    internal static void ClearData(Preferences prefs,string history,string build) {
        RunRestore(PrepareClear(prefs,history,build));
    }
    internal static void Relabel(string file,string label) {
        string temp = Files.Unique(Path.GetDirectoryName(file));
        try {
            using (var disk = File.OpenRead(file))
            using (var from = new ZipArchive(disk,ZipArchiveMode.Read))
            using (var made = new FileStream(temp,FileMode.CreateNew)) {
                var m = Header(from);
                m.label = String.IsNullOrEmpty(label) ? null : label;
                using (var to = new ZipArchive(made,ZipArchiveMode.Create,true)) {
                    foreach (var entry in from.Entries.Where(e => e.FullName != "manifest.json"))
                        using (var input = entry.Open())
                        using (var output = to.CreateEntry(entry.FullName,CompressionLevel.Fastest).Open()) input.CopyTo(output);
                    using (var w = new StreamWriter(to.CreateEntry("manifest.json").Open(),new UTF8Encoding(false))) w.Write(Files.Json.Serialize(m));
                }
                made.Flush(true);
            }
            Inspect(temp,null);
            DateTime written = File.GetLastWriteTimeUtc(file);
            Files.Publish(temp,file);
            File.SetLastWriteTimeUtc(file,written);
        } finally { File.Delete(temp); }
    }
    internal static void Export(string source, string dest) {
        if (Files.Names.Equals(Files.Full(source),Files.Full(dest))) throw new Problem("overlap");
        string tmp = Files.Unique(Path.GetDirectoryName(dest));
        try { File.Copy(source,tmp); Inspect(tmp,null); Files.Publish(tmp,dest); }
        finally { File.Delete(tmp); }
    }
}
}
