// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Security.Cryptography;
using System.Text;

namespace Coroq {
/// <summary>Automatic snapshots of the launcher's own configuration: preferences,
/// each game's graphics.json and overlay.toml, saved presets, and the QoL
/// store's small text configuration. Never copies saves, caches or payload
/// binaries. One file per snapshot under %APPDATA%\Indica\settings-backups.</summary>
internal static class SettingsBackup {
    internal const string Format = "indica-settings-backup";
    internal const int Version = 1, Keep = 12;
    internal const long MostFile = 512 * 1024, MostWhole = 16 * 1024 * 1024;
    internal const string FolderName = "settings-backups";
    internal sealed class Item {
        internal string File, Name, Created, Reason, Label;
        internal int Entries;
        internal long Bytes;
        internal bool Valid;
    }
    internal sealed class Entry {
        public string path { get; set; }
        public long size { get; set; }
        public string sha256 { get; set; }
    }
    internal sealed class Manifest {
        public string format { get; set; }
        public int version { get; set; }
        public string created_at { get; set; }
        public string reason { get; set; }
        public string label { get; set; }
        public List<Entry> entries { get; set; }
    }

    internal static string Folder(string home) { return Path.Combine(home,FolderName); }

    static void Sources(string home,string localRoot,List<KeyValuePair<string,string>> found) {
        Action<string,string> add = (name,path) => {
            try { if (File.Exists(path) && new FileInfo(path).Length <= MostFile) found.Add(new KeyValuePair<string,string>(name,path)); }
            catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        };
        add("roaming/settings",Path.Combine(home,"settings"));
        string games = Path.Combine(home,"games");
        if (Directory.Exists(games)) foreach (string dir in Directory.GetDirectories(games).OrderBy(x => x,StringComparer.OrdinalIgnoreCase)) {
            string key = Path.GetFileName(dir);
            if (!SafeSegment(key)) continue;
            add("roaming/games/" + key + "/graphics.json",Path.Combine(dir,"graphics.json"));
            add("roaming/games/" + key + "/overlay.toml",Path.Combine(dir,"overlay.toml"));
        }
        string presets = Path.Combine(home,"presets");
        if (Directory.Exists(presets)) foreach (string file in Directory.GetFiles(presets,"*.json").OrderBy(x => x,StringComparer.OrdinalIgnoreCase))
            if (SafeSegment(Path.GetFileName(file))) add("roaming/presets/" + Path.GetFileName(file),file);
        add("roaming/keybinds/" + KeybindProfiles.FileName,Path.Combine(home,KeybindProfiles.FolderName,KeybindProfiles.FileName));
        string local = String.IsNullOrEmpty(localRoot) ? Product.Local : localRoot;
        AddTree("local/qol",Path.Combine(local,"Indica","qol"),found,add,true);
        AddTree("local/mods",Path.Combine(local,"Indica","mods"),found,add,false);
    }
    static void AddTree(string zipPrefix,string folder,List<KeyValuePair<string,string>> found,Action<string,string> add,bool skipRemoved) {
        if (!Directory.Exists(folder)) return;
        var pending = new Stack<string>();
        pending.Push(folder);
        while (pending.Count > 0) {
            string dir = pending.Pop();
            foreach (string sub in Directory.GetDirectories(dir)) {
                string name = Path.GetFileName(sub);
                if (skipRemoved && name.Equals("removed",StringComparison.OrdinalIgnoreCase)) continue;
                if ((File.GetAttributes(sub) & FileAttributes.ReparsePoint) != 0) continue;
                pending.Push(sub);
            }
            foreach (string file in Directory.GetFiles(dir)) {
                string ext = Path.GetExtension(file).ToLowerInvariant();
                if (!(ext == ".ini" || ext == ".toml" || ext == ".json" || ext == ".md" || ext == ".txt")) continue;
                string rel = file.Substring(folder.Length).TrimStart('\\','/').Replace('\\','/');
                bool safe = rel.Split('/').All(SafeSegment);
                if (!safe) continue;
                add(zipPrefix + "/" + rel,file);
            }
        }
    }
    static bool SafeSegment(string name) {
        return !String.IsNullOrEmpty(name) && name != "." && name != ".." && name.IndexOfAny(new[]{'/','\\',':','\0'}) < 0 && name.Length <= 160;
    }
    static bool Managed(string name) {
        if (name == "roaming/settings") return true;
        string[] parts = name.Split('/');
        if (parts.Length == 4 && parts[0] == "roaming" && parts[1] == "games" && SafeSegment(parts[2]) && (parts[3] == "graphics.json" || parts[3] == "overlay.toml")) return true;
        if (parts.Length == 3 && parts[0] == "roaming" && parts[1] == "presets" && parts[2].EndsWith(".json",StringComparison.OrdinalIgnoreCase) && SafeSegment(parts[2])) return true;
        if (parts.Length == 3 && parts[0] == "roaming" && parts[1] == "keybinds" && parts[2] == KeybindProfiles.FileName) return true;
        if (parts.Length >= 3 && parts[0] == "local" && (parts[1] == "qol" || parts[1] == "mods")) {
            if (parts.Skip(2).All(SafeSegment) && parts.Skip(2).Any(p => p.Equals("removed",StringComparison.OrdinalIgnoreCase) && parts[1] == "mods")) return false;
            string ext = Path.GetExtension(name).ToLowerInvariant();
            return ext == ".ini" || ext == ".toml" || ext == ".json" || ext == ".md" || ext == ".txt";
        }
        return false;
    }
    internal static string Hash(byte[] data) {
        using (var sha = SHA256.Create()) return BitConverter.ToString(sha.ComputeHash(data)).Replace("-","").ToLowerInvariant();
    }
    static byte[] ReadBytes(string path) {
        using (var stream = new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.ReadWrite | FileShare.Delete)) {
            if (stream.Length > MostFile) throw new InvalidDataException("too large");
            var bytes = new byte[stream.Length];
            int got = 0, n;
            while (got < bytes.Length && (n = stream.Read(bytes,got,bytes.Length - got)) > 0) got += n;
            if (got != bytes.Length) throw new IOException("short read");
            return bytes;
        }
    }
    static void WriteBytesAtomic(string path,byte[] bytes) {
        string folder = Path.GetDirectoryName(path);
        Directory.CreateDirectory(folder);
        string temp = Files.Unique(folder);
        try {
            using (var stream = new FileStream(temp,FileMode.CreateNew,FileAccess.Write,FileShare.None)) {
                stream.Write(bytes,0,bytes.Length); stream.Flush(true);
            }
            Files.Publish(temp,path);
        } finally { if (File.Exists(temp)) File.Delete(temp); }
    }
    internal static string Write(string home,Preferences prefs,string reason,string label = null,string localRoot = null) {
        if (String.IsNullOrEmpty(home)) throw new ArgumentException("home");
        string folder = Folder(home);
        Directory.CreateDirectory(folder);
        var list = new List<KeyValuePair<string,string>>();
        Sources(home,localRoot,list);
        long total = 0;
        var entries = new List<Entry>();
        foreach (var pair in list) { entries.Add(new Entry { path = pair.Key }); total += new FileInfo(pair.Value).Length; }
        if (total > MostWhole) throw new InvalidDataException("backup too large");
        string stamp = DateTime.UtcNow.ToString("yyyyMMdd-HHmmss-fff",CultureInfo.InvariantCulture) + "-" + Guid.NewGuid().ToString("N").Substring(0,8);
        string target = Path.Combine(folder,stamp + ".zip"), temp = Files.Unique(folder);
        try {
            using (var disk = new FileStream(temp,FileMode.CreateNew,FileAccess.Write,FileShare.None))
            using (var archive = new ZipArchive(disk,ZipArchiveMode.Create,true)) {
                var manifest = new Manifest { format = Format, version = Version, created_at = DateTime.UtcNow.ToString("o",CultureInfo.InvariantCulture),
                    reason = reason ?? "manual", label = label, entries = entries };
                foreach (var pair in list) {
                    byte[] bytes = ReadBytes(pair.Value);
                    var entry = entries.First(e => e.path == pair.Key);
                    entry.size = bytes.Length; entry.sha256 = Hash(bytes);
                    using (var output = archive.CreateEntry(pair.Key,CompressionLevel.Optimal).Open()) output.Write(bytes,0,bytes.Length);
                }
                using (var writer = new StreamWriter(archive.CreateEntry("backup.json").Open(),new UTF8Encoding(false))) writer.Write(Files.Json.Serialize(manifest));
                disk.Flush(true);
            }
            Files.Publish(temp,target);
        } finally { if (File.Exists(temp)) File.Delete(temp); }
        Prune(home);
        return target;
    }
    internal static Manifest ReadManifest(ZipArchive archive) {
        var entry = archive.GetEntry("backup.json");
        if (entry == null) throw new InvalidDataException("no manifest");
        if (entry.Length > 512 * 1024) throw new InvalidDataException("manifest too large");
        string text;
        using (var reader = new StreamReader(entry.Open(),Encoding.UTF8)) text = reader.ReadToEnd();
        var m = Files.Json.Deserialize<Manifest>(text);
        if (m == null || m.format != Format || m.version != Version || m.entries == null) throw new InvalidDataException("bad manifest");
        var seen = new HashSet<string>(StringComparer.Ordinal);
        foreach (var e in m.entries) {
            if (e == null || String.IsNullOrEmpty(e.path) || !Managed(e.path) || !seen.Add(e.path) || e.size < 0 || e.size > MostFile || String.IsNullOrEmpty(e.sha256) || e.sha256.Length != 64)
                throw new InvalidDataException("bad entry " + (e == null ? "?" : e.path));
        }
        var zipNames = archive.Entries.Where(z => z.Name.Length > 0).Select(z => z.FullName).ToHashSet(StringComparer.Ordinal);
        if (zipNames.Count != m.entries.Count + 1 || !zipNames.Contains("backup.json") || m.entries.Any(e => !zipNames.Contains(e.path)))
            throw new InvalidDataException("entries do not match manifest");
        return m;
    }
    static void Verify(ZipArchive archive,Manifest m) {
        long total = 0;
        foreach (var e in m.entries) {
            var zipEntry = archive.GetEntry(e.path);
            if (zipEntry == null || zipEntry.Length != e.size) throw new InvalidDataException("size mismatch");
            total += e.size;
            if (total > MostWhole) throw new InvalidDataException("too large");
            byte[] bytes;
            using (var stream = zipEntry.Open()) using (var memory = new MemoryStream()) { stream.CopyTo(memory); bytes = memory.ToArray(); }
            if (bytes.Length != e.size || Hash(bytes) != e.sha256) throw new InvalidDataException("checksum mismatch");
        }
    }
    internal static bool Inspect(string file,out Manifest manifest) {
        manifest = null;
        try {
            if (!File.Exists(file) || new FileInfo(file).Length > MostWhole || (File.GetAttributes(file) & FileAttributes.ReparsePoint) != 0) return false;
            using (var disk = new FileStream(file,FileMode.Open,FileAccess.Read,FileShare.Read))
            using (var archive = new ZipArchive(disk,ZipArchiveMode.Read)) {
                manifest = ReadManifest(archive);
                Verify(archive,manifest);
                return true;
            }
        } catch (Exception e) {
            if (!(e is InvalidDataException || e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is InvalidOperationException || e is FormatException || e is OverflowException)) throw;
            manifest = null; return false;
        }
    }
    internal static List<Item> List(string home) {
        var found = new List<Item>();
        string folder = Folder(home);
        if (!Directory.Exists(folder)) return found;
        foreach (string file in Directory.GetFiles(folder,"*.zip")) {
            var item = new Item { File = file, Name = Path.GetFileNameWithoutExtension(file), Bytes = new FileInfo(file).Length };
            Manifest m;
            if (Inspect(file,out m) && m != null) {
                item.Valid = true; item.Created = m.created_at; item.Reason = m.reason; item.Label = m.label; item.Entries = m.entries.Count;
            }
            found.Add(item);
        }
        return found.OrderByDescending(i => i.Valid).ThenByDescending(i => i.Name,StringComparer.Ordinal).ToList();
    }
    static void Prune(string home) {
        var all = List(home).Where(i => i.Valid).OrderByDescending(i => i.Name,StringComparer.Ordinal).ToList();
        foreach (var old in all.Skip(Keep)) try { File.Delete(old.File); } catch (IOException) {} catch (UnauthorizedAccessException) {}
    }
    static string Target(string home,string localRoot,string name) {
        string local = String.IsNullOrEmpty(localRoot) ? Product.Local : localRoot;
        if (name == "roaming/settings") return Path.Combine(home,"settings");
        if (name.StartsWith("roaming/games/",StringComparison.Ordinal)) return Path.Combine(home,"games",name.Substring("roaming/games/".Length).Replace('/','\\'));
        if (name.StartsWith("roaming/presets/",StringComparison.Ordinal)) return Path.Combine(home,"presets",name.Substring("roaming/presets/".Length));
        if (name == "roaming/keybinds/" + KeybindProfiles.FileName) return Path.Combine(home,KeybindProfiles.FolderName,KeybindProfiles.FileName);
        if (name.StartsWith("local/qol/",StringComparison.Ordinal)) return Path.Combine(local,"Indica","qol",name.Substring("local/qol/".Length).Replace('/','\\'));
        if (name.StartsWith("local/mods/",StringComparison.Ordinal)) return Path.Combine(local,"Indica","mods",name.Substring("local/mods/".Length).Replace('/','\\'));
        throw new InvalidDataException("unknown target " + name);
    }
    internal static Action<int,string> RestoreStep;
    internal static Preferences Restore(string home,Preferences prefs,string file,string localRoot = null) {
        Manifest m;
        if (!Inspect(file,out m) || m == null) throw new InvalidDataException("backupBad");
        var contents = new Dictionary<string,byte[]>();
        using (var disk = new FileStream(file,FileMode.Open,FileAccess.Read,FileShare.Read))
        using (var archive = new ZipArchive(disk,ZipArchiveMode.Read)) {
            foreach (var e in m.entries) {
                var zipEntry = archive.GetEntry(e.path);
                if (zipEntry == null) throw new InvalidDataException("missing entry");
                using (var stream = zipEntry.Open()) using (var memory = new MemoryStream()) { stream.CopyTo(memory); contents[e.path] = memory.ToArray(); }
                if (Hash(contents[e.path]) != e.sha256) throw new InvalidDataException("checksum mismatch");
            }
        }
        var targets = new List<string>();
        var bytes = new List<byte[]>();
        foreach (var e in m.entries) {
            string target = Target(home,localRoot,e.path);
            if (Directory.Exists(target)) throw new IOException("settings backup target is a folder");
            targets.Add(target);
            bytes.Add(contents[e.path]);
        }
        var before = new List<byte[]>();
        foreach (string target in targets) before.Add(File.Exists(target) ? File.ReadAllBytes(target) : null);
        Write(home,prefs,"beforeRestore",Path.GetFileNameWithoutExtension(file),localRoot);
        var createdDirs = new List<string>();
        int written = 0;
        try {
            for (int i = 0; i < targets.Count; i++) {
                var step = RestoreStep;
                if (step != null) step(i,targets[i]);
                RememberFolder(Path.GetDirectoryName(targets[i]),createdDirs);
                WriteBytesAtomic(targets[i],bytes[i]);
                written++;
            }
        } catch {
            for (int i = written - 1; i >= 0; i--) {
                try {
                    if (before[i] == null) { if (File.Exists(targets[i])) File.Delete(targets[i]); }
                    else WriteBytesAtomic(targets[i],before[i]);
                } catch (Exception e) { if (e is OutOfMemoryException) throw; }
            }
            foreach (string dir in createdDirs.OrderByDescending(d => d.Length)) {
                try { if (Directory.Exists(dir) && !Directory.EnumerateFileSystemEntries(dir).Any()) Directory.Delete(dir); }
                catch (Exception e) {
                    if (e is OutOfMemoryException) throw;
                    if (!(e is IOException || e is UnauthorizedAccessException)) throw;
                }
            }
            throw;
        }
        return contents.ContainsKey("roaming/settings") ? Preferences.Load(home) : prefs;
    }
    static void RememberFolder(string folder,List<string> created) {
        if (String.IsNullOrEmpty(folder)) return;
        string full = Files.Full(folder);
        while (!String.IsNullOrEmpty(full) && !Directory.Exists(full)) {
            created.Add(full);
            string parent = Path.GetDirectoryName(full);
            if (parent == null || Files.Names.Equals(parent,full)) break;
            full = parent;
        }
    }
}
}
