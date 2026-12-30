// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Security.Cryptography;
using System.Text;

namespace Coroq {
internal sealed class ProfileBundleProfileInfo {
    internal string Name, Kind;
    internal long Created;
}
internal sealed class ProfileBundleFileInfo {
    internal string Path, Sha256;
    internal long Size;
}
internal sealed class ProfileBundleManifest {
    internal string Format, CreatedAt;
    internal int Version;
    internal ProfileBundleProfileInfo Profile;
    internal readonly List<ProfileBundleFileInfo> Files = new List<ProfileBundleFileInfo>();
}

// Portable player-profile bundle, first slice: saves, profile metadata and
// per-profile graphics snippets only. Global presets/keybinds/mods/QoL/state,
// user libraries and outside paths are never included. The archive is a strict
// ZIP with a manifest and verified entries; import always creates a new profile
// and rolls back only that new profile/graphics/settings on failure.
internal static class ProfileBundle {
    internal const string Format = "indica-profile-bundle";
    internal const int Version = 1;
    internal const int MostFiles = 8192, MostGraphics = 128, MostName = 40, MostPath = 240, MostSegment = 160;
    internal const long MostFile = 1L << 30, MostTotal = 4L << 30, MostArchive = 4L << 30, MostManifest = 256 * 1024;
    const long MostCreated = 253402300799L; // 9999-12-31T23:59:59Z
    internal static Action<string> ImportStep;

    static void Step(string name) { var action = ImportStep; if (action != null) action(name); }
    static Problem BadArchive() { return new Problem("profileBundleBadArchive"); }
    static Problem BadManifest() { return new Problem("profileBundleBadManifest"); }
    static Problem TooLarge() { return new Problem("profileBundleTooLarge"); }
    static void Held(Func<bool> held) { if (held != null && held()) throw new Problem("savesHeld"); }

    internal static string SuggestedFileName(string name) {
        string clean = Presets.Clean(name) ?? ProductNames.Product;
        var invalid = Path.GetInvalidFileNameChars();
        var chars = clean.Select(c => invalid.Contains(c) ? '_' : c).ToArray();
        string safe = new string(chars).Trim();
        if (safe.Length == 0) safe = ProductNames.Product;
        return safe + "-" + SaveFiles.DayStamp(DateTime.Today);
    }

    static string Hex(byte[] bytes) { return BitConverter.ToString(bytes).Replace("-","").ToLowerInvariant(); }

    static string CopyHash(Stream input,Stream output,long limit,long remaining,out long count) {
        using (var sha = SHA256.Create()) {
            var buffer = new byte[131072];
            long total = 0; int n;
            while ((n = input.Read(buffer,0,buffer.Length)) > 0) {
                total += n;
                if (total > limit || total > remaining) throw new InvalidDataException();
                if (output != null) output.Write(buffer,0,n);
                sha.TransformBlock(buffer,0,n,null,0);
            }
            sha.TransformFinalBlock(buffer,0,0);
            count = total;
            return Hex(sha.Hash);
        }
    }

    static string TempPath(string folder) {
        for (int n = 0; n < 32; n++) {
            string candidate = Path.Combine(folder,".pb-" + Guid.NewGuid().ToString("N").Substring(0,8) + ".tmp");
            if (!File.Exists(candidate) && !Directory.Exists(candidate)) return candidate;
        }
        throw new IOException("profile bundle temporary file");
    }

    static void WriteBytesAtomic(string path,byte[] bytes) {
        string folder = Path.GetDirectoryName(path);
        Directory.CreateDirectory(folder);
        string temp = TempPath(folder);
        try {
            using (var stream = new FileStream(temp,FileMode.CreateNew,FileAccess.Write,FileShare.None)) {
                stream.Write(bytes,0,bytes.Length);
                stream.Flush(true);
            }
            Files.Publish(temp,path);
        } finally { if (File.Exists(temp)) File.Delete(temp); }
    }

    static bool ExactKeys(Dictionary<string,object> doc,params string[] keys) {
        if (doc == null || doc.Count != keys.Length) return false;
        foreach (string key in keys) if (!doc.ContainsKey(key)) return false;
        return true;
    }

    static bool TryLong(object value,out long number) {
        number = 0;
        if (value is int) { number = (int)value; return true; }
        if (value is long) { number = (long)value; return true; }
        return false;
    }

    static bool ValidBundlePath(string path) {
        if (String.IsNullOrEmpty(path) || path.Length > MostPath || path[0] == '/' || path.IndexOf('\\') >= 0 || path.IndexOf(':') >= 0 || path.IndexOf('\0') >= 0) return false;
        foreach (char c in path) if (c < 0x20 || c == 0x7F) return false;
        foreach (string part in path.Split('/')) {
            if (part.Length == 0 || part.Length > MostSegment || part == "." || part == ".." || part != part.Trim() || part.EndsWith(".",StringComparison.Ordinal) || part.EndsWith(" ",StringComparison.Ordinal)) return false;
            try { Files.ValidPart(part); } catch (Problem) { return false; }
        }
        if (path.StartsWith("saves/",StringComparison.Ordinal)) return path.Length > "saves/".Length;
        if (path.StartsWith("graphics/",StringComparison.Ordinal)) {
            if (path.IndexOf('/',"graphics/".Length) >= 0) return false;
            string name = path.Substring("graphics/".Length);
            if (!name.EndsWith(".json",StringComparison.Ordinal)) return false;
            string key = name.Substring(0,name.Length - ".json".Length);
            return key.Length == 16 && key.All(c => (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f'));
        }
        return false;
    }

    static void CheckEntryShape(ZipArchiveEntry entry) {
        if (entry == null || String.IsNullOrEmpty(entry.FullName) || entry.Name.Length == 0
            || entry.FullName.EndsWith("/",StringComparison.Ordinal) || entry.FullName.EndsWith("\\",StringComparison.Ordinal)) throw BadArchive();
        uint external = unchecked((uint)entry.ExternalAttributes);
        uint unix = (external >> 16) & 0xFFFF;
        if ((unix & 0xF000) == 0xA000 || (unix & 0xF000) == 0x4000 || (external & 0x10) != 0) throw BadArchive();
    }

    static byte[] ReadBounded(ZipArchiveEntry entry,long max,string errorKey) {
        if (entry.Length < 0 || entry.Length > max) throw new Problem(errorKey);
        var bytes = new byte[(int)entry.Length];
        using (var input = entry.Open()) {
            int got = 0, n;
            while (got < bytes.Length && (n = input.Read(bytes,got,bytes.Length - got)) > 0) got += n;
            if (got != bytes.Length || input.ReadByte() != -1) throw BadArchive();
        }
        return bytes;
    }

    static ProfileBundleManifest ParseManifest(string text,int length) {
        if (length > MostManifest) throw TooLarge();
        if (text == null || !StrictJson.IsObject(text)) throw BadManifest();
        Dictionary<string,object> doc;
        try { doc = Files.Json.Deserialize<Dictionary<string,object>>(text); }
        catch (Exception e) { if (e is OutOfMemoryException) throw; throw BadManifest(); }
        if (!ExactKeys(doc,"format","version","created_at","profile","files")) throw BadManifest();
        if (!(doc["format"] is string) || !String.Equals((string)doc["format"],Format,StringComparison.Ordinal)) throw BadManifest();
        long version;
        if (!TryLong(doc["version"],out version) || version != Version) throw BadManifest();
        string createdText = doc["created_at"] as string;
        DateTimeOffset created;
        if (String.IsNullOrEmpty(createdText) || !DateTimeOffset.TryParse(createdText,CultureInfo.InvariantCulture,DateTimeStyles.RoundtripKind,out created)) throw BadManifest();
        var profile = doc["profile"] as Dictionary<string,object>;
        if (!ExactKeys(profile,"name","kind","created")) throw BadManifest();
        string name = profile["name"] as string, kind = profile["kind"] as string;
        long profileCreated;
        if (name == null || name.Length > MostName || !String.Equals(Presets.Clean(name),name,StringComparison.Ordinal)
            || !String.Equals(kind,PlayerProfiles.Player,StringComparison.Ordinal)
            || !TryLong(profile["created"],out profileCreated) || profileCreated < 0 || profileCreated > MostCreated) throw BadManifest();

        var manifest = new ProfileBundleManifest { Format = Format, Version = Version, CreatedAt = createdText,
            Profile = new ProfileBundleProfileInfo { Name = name, Kind = kind, Created = profileCreated } };
        var files = doc["files"] as ArrayList;
        if (files == null) throw BadManifest();
        if (files.Count > MostFiles) throw TooLarge();
        var seen = new HashSet<string>(Files.Names);
        long total = 0; int graphics = 0;
        foreach (object item in files) {
            var entry = item as Dictionary<string,object>;
            if (!ExactKeys(entry,"path","size","sha256")) throw BadManifest();
            string path = entry["path"] as string, sha = entry["sha256"] as string;
            long size;
            if (!ValidBundlePath(path) || !seen.Add(path)) throw BadManifest();
            if (!TryLong(entry["size"],out size) || size < 0) throw BadManifest();
            if (size > MostFile) throw TooLarge();
            if (!ReliabilityContract.IsSha256(sha)) throw BadManifest();
            if (path.StartsWith("graphics/",StringComparison.Ordinal)) {
                graphics++;
                if (graphics > MostGraphics) throw TooLarge();
            }
            total += size;
            if (total > MostTotal) throw TooLarge();
            manifest.Files.Add(new ProfileBundleFileInfo { Path = path, Size = size, Sha256 = sha.ToLowerInvariant() });
        }
        foreach (var file in manifest.Files) {
            int slash = file.Path.IndexOf('/');
            while (slash >= 0) {
                if (seen.Contains(file.Path.Substring(0,slash))) throw BadManifest();
                slash = file.Path.IndexOf('/',slash + 1);
            }
        }
        return manifest;
    }

    static string SerializeManifest(ProfileBundleManifest manifest) {
        var files = new ArrayList();
        foreach (var file in manifest.Files)
            files.Add(new Dictionary<string,object> { { "path",file.Path }, { "size",file.Size }, { "sha256",file.Sha256 } });
        return Files.Json.Serialize(new Dictionary<string,object> {
            { "format",Format }, { "version",Version }, { "created_at",manifest.CreatedAt },
            { "profile",new Dictionary<string,object> { { "name",manifest.Profile.Name }, { "kind",manifest.Profile.Kind }, { "created",manifest.Profile.Created } } },
            { "files",files }
        });
    }

    static ProfileBundleManifest ValidateZip(ZipArchive zip) {
        var entries = zip.Entries;
        if (entries == null || entries.Count == 0) throw BadArchive();
        if (entries.Count > MostFiles + 1) throw TooLarge();
        var names = new HashSet<string>(Files.Names);
        var byName = new Dictionary<string,ZipArchiveEntry>(StringComparer.Ordinal);
        ZipArchiveEntry manifestEntry = null;
        foreach (var entry in entries) {
            CheckEntryShape(entry);
            string name = entry.FullName;
            if (!ValidBundlePath(name) && !String.Equals(name,"manifest.json",StringComparison.Ordinal)) throw BadArchive();
            if (!names.Add(name)) throw BadArchive();
            if (String.Equals(name,"manifest.json",StringComparison.Ordinal)) { manifestEntry = entry; continue; }
            byName[name] = entry;
        }
        if (manifestEntry == null) throw BadManifest();
        if (manifestEntry.Length > MostManifest) throw TooLarge();
        byte[] raw;
        try { raw = ReadBounded(manifestEntry,MostManifest,"profileBundleTooLarge"); }
        catch (InvalidDataException) { throw BadManifest(); }
        string text;
        try { text = new UTF8Encoding(false,true).GetString(raw); }
        catch (DecoderFallbackException) { throw BadManifest(); }
        var manifest = ParseManifest(text,raw.Length);
        if (manifest.Files.Count + 1 != entries.Count) throw BadArchive();
        long total = 0;
        foreach (var file in manifest.Files) {
            ZipArchiveEntry entry;
            if (!byName.TryGetValue(file.Path,out entry) || entry.Length != file.Size) throw BadArchive();
            long read; string sha;
            try {
                using (var input = entry.Open()) sha = CopyHash(input,null,file.Size,MostTotal - total,out read);
            } catch (InvalidDataException) { throw BadArchive(); }
            if (read != file.Size || !String.Equals(sha,file.Sha256,StringComparison.OrdinalIgnoreCase)) throw BadArchive();
            total += read;
        }
        return manifest;
    }

    internal static ProfileBundleManifest Inspect(string archive) {
        if (String.IsNullOrEmpty(archive)) throw BadArchive();
        FileInfo info;
        try {
            string full = Files.Full(archive);
            info = new FileInfo(full);
            if (!info.Exists || (info.Attributes & FileAttributes.ReparsePoint) != 0) throw BadArchive();
            if (info.Length > MostArchive) throw TooLarge();
            using (var disk = new FileStream(info.FullName,FileMode.Open,FileAccess.Read,FileShare.Read))
            using (var zip = new ZipArchive(disk,ZipArchiveMode.Read)) return ValidateZip(zip);
        } catch (Problem) { throw; }
        catch (InvalidDataException) { throw BadArchive(); }
        catch (ArgumentException) { throw BadArchive(); }
        catch (NotSupportedException) { throw BadArchive(); }
    }

    internal static void Export(Preferences prefs,string home,string profileId,string target,Func<bool> held) {
        if (prefs == null) throw new ArgumentNullException("prefs");
        if (String.IsNullOrEmpty(home) || String.IsNullOrEmpty(profileId) || String.IsNullOrEmpty(target)) throw new ArgumentException("profile bundle export");
        var profile = PlayerProfiles.Find(prefs,profileId);
        if (profile == null) throw new Problem("profileMissing");
        if (!String.Equals(profile.kind,PlayerProfiles.Player,StringComparison.Ordinal)) throw new Problem("profileBundleOnlyPlayer");
        Held(held);
        if (!Directory.Exists(profile.folder)) throw new Problem("profileMissing");
        Files.NoLinks(profile.folder);
        string data = PlayerProfiles.DataIn(profile), graphics = ProfileGraphics.Folder(home,profile.id);
        string fullTarget = Files.Full(target);
        Files.Separate(fullTarget,profile.folder);
        Files.Separate(fullTarget,PlayerProfiles.Root(prefs));
        Files.Separate(fullTarget,home);
        Files.Separate(fullTarget,prefs.data);
        Files.Separate(fullTarget,prefs.cache);
        Files.Separate(fullTarget,graphics);

        var source = new List<KeyValuePair<string,string>>();
        if (Directory.Exists(data)) {
            string root = Path.GetFullPath(data).TrimEnd('\\');
            Files.NoLinks(data);
            foreach (string file in Files.Tree(data)) {
                if (!File.Exists(file)) continue;
                string rel = file.Substring(root.Length + 1).Replace('\\','/');
                string path = "saves/" + rel;
                if (!ValidBundlePath(path)) throw new Problem("unsafePath");
                source.Add(new KeyValuePair<string,string>(path,file));
            }
        }
        if (Directory.Exists(graphics)) {
            string root = Path.GetFullPath(graphics).TrimEnd('\\');
            Files.NoLinks(graphics);
            foreach (string file in Files.Tree(graphics)) {
                if (!File.Exists(file)) continue;
                string rel = file.Substring(root.Length + 1).Replace('\\','/');
                if (rel.IndexOf('/') >= 0 || !ValidBundlePath("graphics/" + rel)) continue;
                source.Add(new KeyValuePair<string,string>("graphics/" + rel,file));
            }
        }
        if (source.Count > MostFiles) throw TooLarge();
        source.Sort((a,b) => StringComparer.Ordinal.Compare(a.Key,b.Key));
        var seen = new HashSet<string>(Files.Names);
        long planned = 0; int graphicsCount = 0;
        foreach (var pair in source) {
            if (!seen.Add(pair.Key)) throw new Problem("unsafePath");
            if (pair.Key.StartsWith("graphics/",StringComparison.Ordinal)) { graphicsCount++; if (graphicsCount > MostGraphics) throw TooLarge(); }
            long length = new FileInfo(pair.Value).Length;
            if (length > MostFile || planned + length > MostTotal) throw TooLarge();
            planned += length;
        }
        foreach (var pair in source) {
            int slash = pair.Key.IndexOf('/');
            while (slash >= 0) {
                if (seen.Contains(pair.Key.Substring(0,slash))) throw new Problem("unsafePath");
                slash = pair.Key.IndexOf('/',slash + 1);
            }
        }

        string folder = Path.GetDirectoryName(fullTarget);
        if (String.IsNullOrEmpty(folder) || Directory.Exists(fullTarget)) throw new IOException("profile bundle target is not a file path");
        Directory.CreateDirectory(folder);
        string temp = TempPath(folder);
        var manifest = new ProfileBundleManifest { Format = Format, Version = Version, CreatedAt = DateTime.UtcNow.ToString("o",CultureInfo.InvariantCulture),
            Profile = new ProfileBundleProfileInfo { Name = profile.name, Kind = profile.kind, Created = profile.created } };
        try {
            using (var disk = new FileStream(temp,FileMode.CreateNew,FileAccess.Write,FileShare.None))
            using (var zip = new ZipArchive(disk,ZipArchiveMode.Create,true)) {
                long total = 0;
                foreach (var pair in source) {
                    var info = new FileInfo(pair.Value);
                    if (info.Length > MostFile || total + info.Length > MostTotal) throw TooLarge();
                    var entry = zip.CreateEntry(pair.Key,CompressionLevel.Optimal);
                    long read; string sha;
                    using (var input = new FileStream(pair.Value,FileMode.Open,FileAccess.Read,FileShare.Read))
                    using (var output = entry.Open()) {
                        try { sha = CopyHash(input,output,MostFile,MostTotal - total,out read); }
                        catch (InvalidDataException) { throw TooLarge(); }
                        output.Flush();
                    }
                    if (read != info.Length) throw new IOException("profile file changed during export");
                    total += read;
                    manifest.Files.Add(new ProfileBundleFileInfo { Path = pair.Key, Size = read, Sha256 = sha });
                }
                using (var writer = new StreamWriter(zip.CreateEntry("manifest.json",CompressionLevel.Optimal).Open(),new UTF8Encoding(false)))
                    writer.Write(SerializeManifest(manifest));
                disk.Flush(true);
            }
            Held(held);
            Files.Publish(temp,fullTarget);
        } catch (Problem) { throw; }
        catch (IOException) { throw; }
        catch (UnauthorizedAccessException) { throw; }
        finally { try { if (File.Exists(temp)) File.Delete(temp); } catch (Exception e) { if (e is OutOfMemoryException) throw; } }
    }

    static void WriteEntry(ZipArchive zip,ProfileBundleFileInfo file,string root) {
        string prefix = file.Path.StartsWith("saves/",StringComparison.Ordinal) ? "saves/" : "graphics/";
        string rel = file.Path.Substring(prefix.Length);
        var entry = zip.GetEntry(file.Path);
        if (entry == null) throw BadArchive();
        string rootFull = Path.GetFullPath(root).TrimEnd('\\') + "\\";
        string dest = Path.GetFullPath(Path.Combine(root,rel.Replace('/',Path.DirectorySeparatorChar)));
        if (!dest.StartsWith(rootFull,StringComparison.OrdinalIgnoreCase)) throw BadArchive();
        string folder = Path.GetDirectoryName(dest);
        Directory.CreateDirectory(folder);
        string temp = TempPath(folder);
        try {
            using (var input = entry.Open())
            using (var output = new FileStream(temp,FileMode.CreateNew,FileAccess.Write,FileShare.None)) {
                long read; string sha = CopyHash(input,output,file.Size,file.Size,out read);
                if (read != file.Size || !String.Equals(sha,file.Sha256,StringComparison.OrdinalIgnoreCase)) throw new InvalidDataException();
                output.Flush(true);
            }
            if (File.Exists(dest) || Directory.Exists(dest)) throw BadArchive();
            Files.Publish(temp,dest);
        } finally { try { if (File.Exists(temp)) File.Delete(temp); } catch (Exception e) { if (e is OutOfMemoryException) throw; } }
    }

    internal static PlayerProfile Import(Preferences prefs,string home,string archive,Func<bool> held,string localRoot = null) {
        if (prefs == null) throw new ArgumentNullException("prefs");
        if (String.IsNullOrEmpty(home) || String.IsNullOrEmpty(archive)) throw new ArgumentException("profile bundle import");
        Held(held);
        string fullArchive = Files.Full(archive);
        FileInfo info = new FileInfo(fullArchive);
        if (!info.Exists || (info.Attributes & FileAttributes.ReparsePoint) != 0) throw BadArchive();
        if (info.Length > MostArchive) throw TooLarge();
        try {
            using (var disk = new FileStream(fullArchive,FileMode.Open,FileAccess.Read,FileShare.Read))
            using (var zip = new ZipArchive(disk,ZipArchiveMode.Read)) {
                var manifest = ValidateZip(zip);
                Held(held);
                string fullHome = Files.Full(home);
                string settingsPath = Path.Combine(fullHome,"settings");
                string newName = PlayerProfiles.Free(prefs,manifest.Profile.Name);
                if (newName == null) throw BadManifest();
                if ((prefs.profiles == null ? 0 : prefs.profiles.Count) >= PlayerProfiles.Most) throw new Problem("profilesFull",PlayerProfiles.Most);
                bool hadProfiles = prefs.profiles != null;
                bool hadSettings = File.Exists(settingsPath);
                byte[] settingsBefore = hadSettings ? File.ReadAllBytes(settingsPath) : null;
                string activeBefore = prefs.profile;
                PlayerProfile created = null;
                try {
                    SettingsBackup.Write(fullHome,prefs,"beforeProfileImport",manifest.Profile.Name,localRoot);
                    Step("afterBackup");
                    DateTime createdUtc = DateTimeOffset.FromUnixTimeSeconds(manifest.Profile.Created).UtcDateTime;
                    created = PlayerProfiles.Create(prefs,fullHome,newName,PlayerProfiles.Player,null,null,createdUtc);
                    Step("afterCreate");
                    string dataRoot = PlayerProfiles.DataIn(created);
                    foreach (var file in manifest.Files)
                        if (file.Path.StartsWith("saves/",StringComparison.Ordinal)) WriteEntry(zip,file,dataRoot);
                    Step("afterSaves");
                    string graphicsRoot = ProfileGraphics.Folder(fullHome,created.id);
                    foreach (var file in manifest.Files)
                        if (file.Path.StartsWith("graphics/",StringComparison.Ordinal)) WriteEntry(zip,file,graphicsRoot);
                    Step("afterGraphics");
                    return created;
                } catch {
                    if (created != null) {
                        try { prefs.profiles.RemoveAll(x => x != null && x.id == created.id); } catch (Exception e) { if (e is OutOfMemoryException) throw; }
                        try { Files.RemoveTree(created.folder); } catch (Exception e) { if (e is OutOfMemoryException) throw; }
                        try { Files.RemoveTree(ProfileGraphics.Folder(fullHome,created.id)); } catch (Exception e) { if (e is OutOfMemoryException) throw; }
                    }
                    prefs.profile = activeBefore;
                    if (!hadProfiles && prefs.profiles != null && prefs.profiles.Count == 0) prefs.profiles = null;
                    try {
                        if (hadSettings) WriteBytesAtomic(settingsPath,settingsBefore);
                        else if (File.Exists(settingsPath)) File.Delete(settingsPath);
                    } catch (Exception e) { if (e is OutOfMemoryException) throw; }
                    throw;
                }
            }
        } catch (Problem) { throw; }
        catch (InvalidDataException) { throw BadArchive(); }
        catch (ArgumentException) { throw BadArchive(); }
        catch (NotSupportedException) { throw BadArchive(); }
    }
}
}
