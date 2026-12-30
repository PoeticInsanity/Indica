// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;

namespace Coroq {
internal sealed class CoroqImportExcluded {
    internal string Path, Reason, Detail;
    internal long Size;
}
internal sealed class CoroqImportSave {
    internal SaveSlot Slot;
    internal string Target, Source, Label;
    internal long Size;
    internal int Files { get { return Slot.Blobs.Count; } }
}
internal sealed class CoroqImportStorage {
    internal string Source, Target, Relative;
    internal long Size;
}
internal sealed class CoroqImportPlan {
    internal string Source, SourceStamp;
    internal readonly List<CoroqImportSave> Saves = new List<CoroqImportSave>();
    internal readonly List<CoroqImportStorage> Storage = new List<CoroqImportStorage>();
    internal readonly List<CoroqImportExcluded> Excluded = new List<CoroqImportExcluded>();
    internal readonly Dictionary<string,string> Hashes = new Dictionary<string,string>(StringComparer.OrdinalIgnoreCase);
    internal long Bytes;
    internal int Count { get { return Saves.Count + Storage.Count; } }
}

// Explicitly opted-in, Coroq-only save/storage import. It never scans or
// locates a source folder by itself: the caller supplies a manually chosen
// folder. Planning is read-only; import creates a new profile without
// switching to it, writes a pre-import settings backup and rollback journal,
// and removes only the new profile and restores settings on any failure.
// Source files are never written.
internal static class CoroqImport {
    internal const string DefaultProfileName = "Imported profile";
    internal const string JournalName = "coroq-import.journal";
    internal const string JournalFormat = "indica-coroq-import-journal";
    internal const int MostEntries = 20000, MostPath = 320;
    internal const long MostBytes = 4L << 30;
    internal static Action<string> ImportStep;
    static readonly string[] BinaryExt = { ".exe",".dll",".asi",".com",".msi",".bat",".cmd",".ps1",".vbs",".vbe",".scr",".sys",".so",".dylib",".jar",".class",".py",".pyc",".pyd",".sh",".pdb",".lib",".obj",".o" };
    static readonly string[] CredentialExt = { ".key",".pem",".pfx",".p12",".crt",".cer",".token",".secret",".cred",".kdbx" };

    sealed class SourceFile {
        internal string Relative, Full;
        internal long Size, Ticks;
    }

    static void Step(string name) { var action = ImportStep; if (action != null) action(name); }
    static void Held(Func<bool> held) { if (held != null && held()) throw new Problem("savesHeld"); }
    static Problem Unsafe() { return new Problem("coroqImportUnsafe"); }
    static Problem Empty() { return new Problem("coroqImportEmpty"); }
    static Problem TooLarge() { return new Problem("coroqImportTooLarge"); }
    static Problem Changed() { return new Problem("coroqImportChanged"); }

    static bool Hex(string name,int length) {
        if (name == null || name.Length != length) return false;
        foreach (char c in name) if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F'))) return false;
        return true;
    }
    static bool Hex8(string name) { return Hex(name,8); }
    static bool Hex12(string name) {
        if (name == null || name.Length != 12) return false;
        foreach (char c in name) if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f'))) return false;
        return true;
    }

    static bool SafeRelative(string relative) {
        if (String.IsNullOrEmpty(relative) || relative.Length > MostPath) return false;
        string error;
        return ReliabilityContract.ValidRelativePath(relative,out error);
    }

    static string Hex(byte[] bytes) { return BitConverter.ToString(bytes).Replace("-","").ToLowerInvariant(); }

    static string HashFile(string path) {
        using (var sha = SHA256.Create())
        using (var stream = new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.Read)) {
            var buffer = new byte[131072]; int n;
            while ((n = stream.Read(buffer,0,buffer.Length)) > 0) sha.TransformBlock(buffer,0,n,null,0);
            sha.TransformFinalBlock(buffer,0,0);
            return Hex(sha.Hash);
        }
    }

    static void Walk(string source,out List<SourceFile> files,out List<string> dirs,out string stamp) {
        files = new List<SourceFile>(); dirs = new List<string>();
        string root = Path.GetFullPath(source).TrimEnd('\\');
        try { Files.NoLinks(root); } catch (Problem) { throw Unsafe(); }
        int entries = 0; long totalBytes = 0;
        try {
            foreach (string path in Files.Tree(root)) {
                if (++entries > MostEntries) throw TooLarge();
                string rel = path.Substring(root.Length + 1).Replace('\\','/');
                if (!SafeRelative(rel)) throw Unsafe();
                if (Directory.Exists(path)) { dirs.Add(rel); continue; }
                var info = new FileInfo(path);
                if (!info.Exists) throw Unsafe();
                totalBytes += info.Length;
                if (totalBytes > MostBytes) throw TooLarge();
                files.Add(new SourceFile { Relative = rel, Full = path, Size = info.Length, Ticks = info.LastWriteTimeUtc.Ticks });
            }
        } catch (Problem p) {
            if (p.Message == "coroqImportUnsafe" || p.Message == "coroqImportTooLarge") throw;
            throw Unsafe();
        } catch (Exception e) {
            if (e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException || e is ArgumentException || e is NotSupportedException) throw Unsafe();
            throw;
        }
        files.Sort((a,b) => StringComparer.Ordinal.Compare(a.Relative,b.Relative));
        dirs.Sort(StringComparer.Ordinal);
        var text = new StringBuilder();
        foreach (var file in files) text.Append('F').Append(file.Relative).Append('|').Append(file.Size.ToString(CultureInfo.InvariantCulture)).Append('|').Append(file.Ticks.ToString(CultureInfo.InvariantCulture)).Append('\n');
        foreach (var dir in dirs) text.Append('D').Append(dir).Append('\n');
        using (var sha = SHA256.Create()) stamp = Hex(sha.ComputeHash(Encoding.UTF8.GetBytes(text.ToString())));
    }

    static string ExcludeReason(string relative) {
        string[] parts = relative.Split('/');
        string file = parts[parts.Length - 1];
        string ext = Path.GetExtension(file).ToLowerInvariant();
        foreach (string part in parts) {
            string low = part.ToLowerInvariant();
            if (low.StartsWith("session",StringComparison.Ordinal)) return "session";
            if (low == "live") return "live";
            if (low == "logs" || low == "log") return "log";
            if (low.IndexOf("crash",StringComparison.Ordinal) >= 0 || low == "dumps" || low == "minidumps") return "crash";
            if (low == "mods" || low == "mod" || low == "plugins" || low == "plugin") return "mod";
            if (low == "qol" || low == "qol_store" || low == "qol-store") return "qol";
            if (low == "cache" || low == "caches" || low == "shadercache" || low == "shader_cache" || low == "shader-cache" ||
                low.StartsWith("cache-",StringComparison.Ordinal) || low.StartsWith("cache_",StringComparison.Ordinal)) return "cache";
            if (low == "credentials" || low == "credential" || low == "tokens" || low == "token" || low == "secrets" || low == "secret" ||
                low == "keys" || low == "key" || low == ".env") return "credentials";
            if (low == "downloads" || low == "download" || low == "updates" || low == "update-cache" || low == "installer" || low == "installers") return "download";
        }
        if (BinaryExt.Contains(ext)) return "binary";
        if (CredentialExt.Contains(ext)) return "credentials";
        if (ext == ".cache" || ext == ".shadercache") return "cache";
        if (ext == ".log") return "log";
        if (ext == ".dmp" || ext == ".mdmp") return "crash";
        if (ext == ".lock") return "session";
        return null;
    }

    static void CheckOwned(string full,Preferences prefs,string home) {
        var roots = new List<string>();
        Action<string> add = path => {
            if (String.IsNullOrEmpty(path)) return;
            try { roots.Add(Files.Full(path)); } catch (Problem) {}
        };
        if (prefs != null) {
            add(prefs.data); add(prefs.cache);
            foreach (var profile in prefs.profiles ?? new List<PlayerProfile>()) if (profile != null) add(profile.folder);
            if (!String.IsNullOrEmpty(prefs.data)) {
                try { add(PlayerProfiles.Root(prefs)); } catch (Problem) {}
            }
        }
        add(home);
        if (!String.IsNullOrEmpty(Product.Local)) add(Path.Combine(Product.Local,"Indica"));
        if (!String.IsNullOrEmpty(Product.Roaming)) add(Path.Combine(Product.Roaming,"Indica"));
        foreach (string owned in roots) if (Files.Within(full,owned) || Files.Within(owned,full)) throw Unsafe();
    }

    internal static CoroqImportPlan Plan(string source,Preferences prefs,string home) {
        if (String.IsNullOrWhiteSpace(source)) throw Empty();
        string full;
        try { full = Files.Full(source); } catch (Problem) { throw Unsafe(); }
        if (!Directory.Exists(full)) throw Empty();
        string drive = Path.GetPathRoot(full);
        if (String.IsNullOrEmpty(drive) || Files.Names.Equals(full,drive.TrimEnd('\\'))) throw Unsafe();
        CheckOwned(full,prefs,home);
        List<SourceFile> files; List<string> dirs; string stamp;
        Walk(full,out files,out dirs,out stamp);
        var plan = new CoroqImportPlan { Source = full, SourceStamp = stamp };
        var handled = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var targets = new HashSet<string>(Files.Names);
        var saveTitles = new HashSet<string>(Files.Names);
        var storageTitles = new HashSet<string>(Files.Names);
        foreach (string dir in dirs) {
            string[] parts = dir.Split('/');
            if (parts.Length != 2 || !Hex8(parts[0])) continue;
            if (String.Equals(parts[1],"saves",StringComparison.OrdinalIgnoreCase)) saveTitles.Add(parts[0]);
            if (String.Equals(parts[1],"storage",StringComparison.OrdinalIgnoreCase)) storageTitles.Add(parts[0]);
        }
        var saveVersions = new List<string>();
        var saveChosen = new List<string>();
        Problem firstUnread = null;
        foreach (string title in saveTitles.OrderBy(t => t.ToUpperInvariant(),StringComparer.Ordinal)) {
            string savesDir = Path.Combine(full,title,"saves");
            if (!Directory.Exists(savesDir)) continue;
            var unread = new List<KeyValuePair<string,Problem>>();
            List<SaveSlot> slots;
            try { slots = SaveFiles.Scan(savesDir,true,false,false,unread); }
            catch (Problem p) {
                if (p.Message == "saveLinked" || p.Message == "unsafePath" || p.Message == "saveSameFolder") throw Unsafe();
                if (p.Message == "saveTooMany" || p.Message == "saveTooLarge") throw TooLarge();
                throw;
            }
            foreach (var slot in slots) {
                if (slot.Damaged || slot.Title == null || slot.Config == null) throw Unsafe();
                string into = slot.Title;
                string config = slot.Config;
                if (into != SaveFiles.ZeroTitle && config == "00000000-0000-0000-0000-000000000000")
                    config = "00000000-0000-0000-0000-0000" + into.ToLowerInvariant();
                string target = into + "/saves/" + SaveFiles.User + "/" + config + "/" + SaveFiles.Folder(slot.Name);
                if (!SafeRelative(target) || !targets.Add(target)) throw Unsafe();
                string containerRel = slot.Folder.Substring(full.Length + 1).Replace('\\','/');
                if (!SafeRelative(containerRel)) throw Unsafe();
                var save = new CoroqImportSave { Slot = slot, Source = containerRel, Target = target, Label = slot.Label, Size = slot.Size };
                plan.Saves.Add(save);
                foreach (var blob in slot.Blobs) {
                    string blobFull;
                    try { blobFull = Files.Full(blob.Value); } catch (Problem) { throw Unsafe(); }
                    if (!Files.Within(blobFull,full) || Files.Names.Equals(blobFull,full)) throw Unsafe();
                    string rel = blobFull.Substring(full.Length + 1).Replace('\\','/');
                    if (!SafeRelative(rel) || !handled.Add(rel)) throw Unsafe();
                    try { plan.Hashes[rel] = HashFile(blobFull); }
                    catch (Exception e) { if (e is IOException || e is UnauthorizedAccessException) throw Unsafe(); throw; }
                }
                if (slot.Version != null) {
                    string versionFull;
                    try { versionFull = Files.Full(slot.Version); } catch (Problem) { throw Unsafe(); }
                    if (!Files.Within(versionFull,full)) throw Unsafe();
                    string versionRel = versionFull.Substring(full.Length + 1).Replace('\\','/');
                    if (!SafeRelative(versionRel)) throw Unsafe();
                    string manifestFull = Path.Combine(versionFull,"manifest");
                    if (File.Exists(manifestFull)) handled.Add(manifestFull.Substring(full.Length + 1).Replace('\\','/'));
                    saveChosen.Add(versionRel + "/");
                } else {
                    string containerFull = Path.Combine(full,containerRel.Replace('/',Path.DirectorySeparatorChar));
                    string displayFull = Path.Combine(containerFull,".display");
                    if (File.Exists(displayFull)) handled.Add(displayFull.Substring(full.Length + 1).Replace('\\','/'));
                    saveChosen.Add(containerRel + "/");
                }
                saveVersions.Add(containerRel + "/");
            }
            foreach (var item in unread) {
                if (firstUnread == null) firstUnread = item.Value;
                plan.Excluded.Add(new CoroqImportExcluded { Path = title.ToUpperInvariant() + "/saves/" + item.Key, Reason = "damaged", Detail = item.Value.Message });
            }
        }
        long storageBytes = 0;
        foreach (string title in storageTitles.OrderBy(t => t.ToUpperInvariant(),StringComparer.Ordinal)) {
            string prefix = title + "/storage/";
            foreach (var file in files) {
                if (!file.Relative.StartsWith(prefix,StringComparison.OrdinalIgnoreCase)) continue;
                string rel = file.Relative.Substring(prefix.Length);
                if (rel.Length == 0 || !SafeRelative(rel) || ExcludeReason(file.Relative) != null) continue;
                storageBytes += file.Size;
                if (storageBytes > SaveFiles.ImportLimit) throw TooLarge();
                string target = title.ToUpperInvariant() + "/storage/" + rel;
                if (!SafeRelative(target) || !targets.Add(target) || !handled.Add(file.Relative)) throw Unsafe();
                try { plan.Hashes[file.Relative] = HashFile(file.Full); }
                catch (Exception e) { if (e is IOException || e is UnauthorizedAccessException) throw Unsafe(); throw; }
                plan.Storage.Add(new CoroqImportStorage { Source = file.Full, Target = target, Relative = rel, Size = file.Size });
            }
        }
        foreach (var file in files) {
            if (handled.Contains(file.Relative)) continue;
            string reason = ExcludeReason(file.Relative);
            if (reason == null) {
                bool inSave = saveVersions.Any(prefix => file.Relative.StartsWith(prefix,StringComparison.OrdinalIgnoreCase));
                bool inChosen = saveChosen.Any(prefix => file.Relative.StartsWith(prefix,StringComparison.OrdinalIgnoreCase));
                reason = inSave && !inChosen ? "older-version" : "unsupported";
            }
            plan.Excluded.Add(new CoroqImportExcluded { Path = file.Relative, Size = file.Size, Reason = reason });
        }
        plan.Excluded.Sort((a,b) => {
            int byPath = StringComparer.OrdinalIgnoreCase.Compare(a.Path,b.Path);
            return byPath != 0 ? byPath : StringComparer.Ordinal.Compare(a.Reason,b.Reason);
        });
        plan.Bytes = plan.Storage.Sum(s => s.Size) + plan.Saves.Sum(s => s.Size);
        if (plan.Count == 0) {
            if (firstUnread != null) throw firstUnread;
            throw Empty();
        }
        return plan;
    }

    static void WriteBytesAtomic(string path,byte[] bytes) {
        string folder = Path.GetDirectoryName(path);
        Directory.CreateDirectory(folder);
        string temp = Files.Unique(folder);
        try {
            using (var stream = new FileStream(temp,FileMode.CreateNew,FileAccess.Write,FileShare.None)) {
                stream.Write(bytes,0,bytes.Length);
                stream.Flush(true);
            }
            Files.Publish(temp,path);
        } finally { if (File.Exists(temp)) File.Delete(temp); }
    }

    internal static void WriteJournal(string path,string source,string backup,List<string> profilesBefore,List<string> foldersBefore,bool hadProfiles,bool hadSettings,string active,string localRoot,PlayerProfile created) {
        var doc = new Dictionary<string,object> {
            { "format",JournalFormat }, { "version",1 }, { "source",source }, { "backup",backup },
            { "profiles",profilesBefore ?? new List<string>() }, { "folders",foldersBefore ?? new List<string>() },
            { "hadProfiles",hadProfiles }, { "hadSettings",hadSettings }, { "active",active },
            { "profile",created == null ? null : created.id },
            { "local",String.IsNullOrEmpty(localRoot) ? Product.Local : localRoot }
        };
        Files.WriteAtomic(path,Files.Json.Serialize(doc));
    }

    static List<string> ProfileFolders(string root) {
        var names = new List<string>();
        if (String.IsNullOrEmpty(root) || !Directory.Exists(root)) return names;
        foreach (string dir in Directory.GetDirectories(root)) {
            string name = Path.GetFileName(dir);
            if (Hex12(name)) names.Add(name);
        }
        return names;
    }

    internal static PlayerProfile Import(CoroqImportPlan plan,Preferences prefs,string home,string build,Func<bool> held,string localRoot = null,string profileName = null) {
        if (plan == null) throw new ArgumentNullException("plan");
        if (prefs == null) throw new ArgumentNullException("prefs");
        if (String.IsNullOrEmpty(home)) throw new ArgumentException("home");
        if (plan.Count == 0) throw Empty();
        Held(held);
        string sourceFull;
        try { sourceFull = Files.Full(plan.Source); } catch (Problem) { throw Unsafe(); }
        if (!Files.Names.Equals(sourceFull,plan.Source)) throw Unsafe();
        if (!Directory.Exists(sourceFull)) throw Changed();
        List<SourceFile> files; List<string> dirs; string stamp;
        try { Walk(sourceFull,out files,out dirs,out stamp); }
        catch (Problem p) { if (p.Message == "coroqImportTooLarge") throw TooLarge(); throw Unsafe(); }
        if (!String.Equals(stamp,plan.SourceStamp,StringComparison.Ordinal)) throw Changed();
        var seenTargets = new HashSet<string>(Files.Names);
        foreach (var save in plan.Saves) {
            if (save == null || save.Slot == null || !SafeRelative(save.Target) || !seenTargets.Add(save.Target)) throw Unsafe();
            foreach (var blob in save.Slot.Blobs) {
                string blobFull;
                try { blobFull = Files.Full(blob.Value); } catch (Problem) { throw Unsafe(); }
                if (!Files.Within(blobFull,sourceFull) || Files.Names.Equals(blobFull,sourceFull)) throw Unsafe();
                string rel = blobFull.Substring(sourceFull.Length + 1).Replace('\\','/');
                if (!SafeRelative(rel)) throw Unsafe();
                string expected;
                if (!plan.Hashes.TryGetValue(rel,out expected)) throw Unsafe();
                string actual;
                try { actual = HashFile(blobFull); }
                catch (Exception e) { if (e is IOException || e is UnauthorizedAccessException) throw Changed(); throw; }
                if (!String.Equals(actual,expected,StringComparison.OrdinalIgnoreCase)) throw Changed();
            }
        }
        foreach (var item in plan.Storage) {
            if (item == null || !SafeRelative(item.Target) || !SafeRelative(item.Relative) || !seenTargets.Add(item.Target)) throw Unsafe();
            string storageFull;
            try { storageFull = Files.Full(item.Source); } catch (Problem) { throw Unsafe(); }
            if (!Files.Within(storageFull,sourceFull) || Files.Names.Equals(storageFull,sourceFull)) throw Unsafe();
            string rel = storageFull.Substring(sourceFull.Length + 1).Replace('\\','/');
            if (!SafeRelative(rel)) throw Unsafe();
            string expected;
            if (!plan.Hashes.TryGetValue(rel,out expected)) throw Unsafe();
            string actual;
            try { actual = HashFile(storageFull); }
            catch (Exception e) { if (e is IOException || e is UnauthorizedAccessException) throw Changed(); throw; }
            if (!String.Equals(actual,expected,StringComparison.OrdinalIgnoreCase)) throw Changed();
        }
        if ((prefs.profiles == null ? 0 : prefs.profiles.Count) >= PlayerProfiles.Most) throw new Problem("profilesFull",PlayerProfiles.Most);
        string desired = Presets.Clean(profileName ?? DefaultProfileName);
        if (desired == null) throw new Problem("profileNameEmpty");
        string newName = PlayerProfiles.Free(prefs,desired);
        if (newName == null) throw new Problem("profileNameEmpty");
        string fullHome = Files.Full(home);
        string profileRoot = PlayerProfiles.Root(prefs);
        var foldersBefore = ProfileFolders(profileRoot);
        string settingsPath = Path.Combine(fullHome,"settings");
        bool hadSettings = File.Exists(settingsPath);
        byte[] settingsBefore = hadSettings ? File.ReadAllBytes(settingsPath) : null;
        bool hadProfiles = prefs.profiles != null;
        string activeBefore = prefs.profile;
        var profilesBefore = (prefs.profiles ?? new List<PlayerProfile>()).Where(x => x != null && x.id != null).Select(x => x.id).ToList();
        string journalPath = Path.Combine(fullHome,JournalName);
        PlayerProfile created = null;
        try {
            Held(held);
            string backup = SettingsBackup.Write(fullHome,prefs,"beforeCoroqImport",Path.GetFileName(sourceFull),localRoot);
            Step("afterBackup");
            WriteJournal(journalPath,sourceFull,backup,profilesBefore,foldersBefore,hadProfiles,hadSettings,activeBefore,localRoot,null);
            Step("afterJournal");
            Held(held);
            created = PlayerProfiles.Create(prefs,fullHome,newName,PlayerProfiles.Player,null,null,DateTime.UtcNow);
            WriteJournal(journalPath,sourceFull,backup,profilesBefore,foldersBefore,hadProfiles,hadSettings,activeBefore,localRoot,created);
            Step("afterCreate");
            Held(held);
            string dataRoot = PlayerProfiles.DataIn(created), history = PlayerProfiles.HistoryIn(created);
            var apply = new SaveImport();
            foreach (var save in plan.Saves)
                apply.Slots.Add(new KeyValuePair<SaveSlot,string>(save.Slot,Path.Combine(dataRoot,save.Target.Replace('/',Path.DirectorySeparatorChar))));
            foreach (var storage in plan.Storage)
                apply.Storage.Add(new KeyValuePair<string,string>(storage.Source,Path.Combine(dataRoot,storage.Target.Replace('/',Path.DirectorySeparatorChar))));
            SaveFiles.Apply(apply,dataRoot,history,build,prefs,held);
            Step("afterApply");
            if (File.Exists(journalPath)) File.Delete(journalPath);
            return created;
        } catch {
            bool rollbackOk = true;
            if (created != null) {
                try { prefs.profiles.RemoveAll(x => x != null && x.id == created.id); } catch (Exception e) { if (e is OutOfMemoryException) throw; rollbackOk = false; }
                try { Files.RemoveTree(created.folder); } catch (Exception e) { if (e is OutOfMemoryException) throw; rollbackOk = false; }
                try { Files.RemoveTree(ProfileGraphics.Folder(fullHome,created.id)); } catch (Exception e) { if (e is OutOfMemoryException) throw; rollbackOk = false; }
            }
            prefs.profile = activeBefore;
            if (!hadProfiles && prefs.profiles != null && prefs.profiles.Count == 0) prefs.profiles = null;
            try {
                if (hadSettings) WriteBytesAtomic(settingsPath,settingsBefore);
                else if (File.Exists(settingsPath)) File.Delete(settingsPath);
            } catch (Exception e) { if (e is OutOfMemoryException) throw; rollbackOk = false; }
            if (rollbackOk) try { if (File.Exists(journalPath)) File.Delete(journalPath); } catch (Exception e) { if (e is OutOfMemoryException) throw; }
            throw;
        }
    }

    static bool TryLong(object value,out long number) {
        number = 0;
        if (value is int) { number = (int)value; return true; }
        if (value is long) { number = (long)value; return true; }
        return false;
    }

    static List<string> JournalIds(object value) {
        var array = value as ArrayList;
        if (array == null) return null;
        var ids = new List<string>();
        foreach (object item in array) {
            if (item == null) continue;
            string id = item as string;
            if (!Hex12(id)) return null;
            ids.Add(id);
        }
        return ids;
    }

    // Undo an import that was interrupted after its journal was written: restore
    // the pre-import settings backup when valid, otherwise remove only profiles
    // not present before the import, restore the active profile, remove the new
    // profile/graphics folders, and clear the journal.
    internal static Preferences Recover(Preferences prefs,string home) {
        if (prefs == null) throw new ArgumentNullException("prefs");
        if (String.IsNullOrEmpty(home)) return prefs;
        string fullHome;
        try { fullHome = Files.Full(home); } catch (Problem) { return prefs; }
        string journalPath = Path.Combine(fullHome,JournalName);
        if (!File.Exists(journalPath)) return prefs;
        Dictionary<string,object> doc;
        try { doc = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(journalPath,Encoding.UTF8)); }
        catch (Exception e) { if (e is OutOfMemoryException) throw; return prefs; }
        if (doc == null || !doc.ContainsKey("format") || !(doc["format"] is string) ||
            !String.Equals((string)doc["format"],JournalFormat,StringComparison.Ordinal)) return prefs;
        long version;
        if (!doc.ContainsKey("version") || !TryLong(doc["version"],out version) || version != 1) return prefs;
        if (!doc.ContainsKey("profiles")) return prefs;
        var originals = JournalIds(doc["profiles"]);
        if (originals == null) return prefs;
        if (!doc.ContainsKey("folders")) return prefs;
        var folderList = JournalIds(doc["folders"]);
        if (folderList == null) return prefs;
        if (!doc.ContainsKey("hadProfiles") || !(doc["hadProfiles"] is bool)) return prefs;
        bool hadProfiles = (bool)doc["hadProfiles"];
        bool hadSettings = true;
        if (doc.ContainsKey("hadSettings")) {
            if (!(doc["hadSettings"] is bool)) return prefs;
            hadSettings = (bool)doc["hadSettings"];
        }
        string active = doc.ContainsKey("active") ? doc["active"] as string : null;
        if (active != null && active.Length > 64) return prefs;
        string local = doc.ContainsKey("local") ? doc["local"] as string : null;
        if (String.IsNullOrWhiteSpace(local)) local = Product.Local;
        string backup = doc.ContainsKey("backup") ? doc["backup"] as string : null;
        string profileId = doc.ContainsKey("profile") ? doc["profile"] as string : null;
        if (profileId != null && !Hex12(profileId)) profileId = null;
        bool restoredSettings = false;
        if (!String.IsNullOrEmpty(backup)) {
            try {
                string backupFull = null;
                try { backupFull = Files.Full(backup); } catch (Problem) {}
                if (backupFull != null && Files.Within(backupFull,Files.Full(SettingsBackup.Folder(fullHome))) && File.Exists(backupFull)) {
                    SettingsBackup.Manifest manifest;
                    if (SettingsBackup.Inspect(backupFull,out manifest) && manifest != null) {
                        bool hasSettings = manifest.entries.Any(e => e.path == "roaming/settings");
                        var restored = SettingsBackup.Restore(fullHome,prefs,backupFull,local);
                        if (restored != null) { prefs = restored; restoredSettings = hasSettings; }
                    }
                }
            } catch (Exception e) { if (e is OutOfMemoryException) throw; }
        }
        var original = new HashSet<string>(originals,StringComparer.Ordinal);
        var removeIds = new HashSet<string>(StringComparer.Ordinal);
        if (profileId != null) removeIds.Add(profileId);
        bool prefsExact = restoredSettings;
        if (prefs.profiles != null) {
            foreach (var profile in prefs.profiles) if (profile != null && profile.id != null && !original.Contains(profile.id)) removeIds.Add(profile.id);
            if (prefs.profiles.RemoveAll(x => x == null || x.id == null || !original.Contains(x.id)) > 0) prefsExact = false;
        }
        if (!String.Equals(prefs.profile,active,StringComparison.Ordinal)) { prefs.profile = active; prefsExact = false; }
        if (!hadProfiles && prefs.profiles != null && prefs.profiles.Count == 0) { prefs.profiles = null; prefsExact = false; }
        bool written = true;
        if (hadSettings && !prefsExact) {
            try { prefs.Write(fullHome); }
            catch (Exception e) { if (e is OutOfMemoryException) throw; written = false; }
        }
        bool complete = written;
        string root = null;
        try { root = PlayerProfiles.Root(prefs); }
        catch (Exception e) { if (e is OutOfMemoryException) throw; complete = false; }
        if (root != null) {
            var knownFolders = new HashSet<string>(folderList,StringComparer.Ordinal);
            try {
                if (Directory.Exists(root)) foreach (string dir in Directory.GetDirectories(root)) {
                    string name = Path.GetFileName(dir);
                    if (Hex12(name) && !knownFolders.Contains(name)) removeIds.Add(name);
                }
            } catch (Exception e) { if (e is OutOfMemoryException) throw; complete = false; }
        }
        if (root != null) foreach (string id in removeIds) {
            if (!Hex12(id)) continue;
            try { Files.RemoveTree(Path.Combine(root,id)); }
            catch (Exception e) { if (e is OutOfMemoryException) throw; complete = false; }
            try { Files.RemoveTree(ProfileGraphics.Folder(fullHome,id)); }
            catch (Exception e) { if (e is OutOfMemoryException) throw; complete = false; }
        }
        if (!hadSettings) {
            string settingsPath = Path.Combine(fullHome,"settings");
            try { if (File.Exists(settingsPath)) File.Delete(settingsPath); }
            catch (Exception e) { if (e is OutOfMemoryException) throw; complete = false; }
        }
        if (complete) try { File.Delete(journalPath); } catch (Exception e) { if (e is OutOfMemoryException) throw; }
        return prefs;
    }
}
}
