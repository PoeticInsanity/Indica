// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Security.Cryptography;

namespace Coroq {
// Archive verification/extraction/publish helpers extracted mechanically from
// QolDownload. Error keys, messages, ordering and publish/rollback semantics
// are preserved for the existing download-on-toggle installer and shared with
// the opt-in update recovery path.
internal sealed class QolArchiveFailure : Exception {
    internal readonly string Key;
    internal QolArchiveFailure(string key,string detail) : base(detail) { Key = key; }
}

internal sealed class QolArchiveFile {
    internal string Rel, Sha256;
    internal long Size;
}

internal static class QolArchive {
    internal static void Report(Action<int> progress,int percent) {
        if (progress == null) return;
        if (percent < 0) percent = 0;
        if (percent > 100) percent = 100;
        progress(percent);
    }
    internal static string Hex(byte[] bytes) { return BitConverter.ToString(bytes).Replace("-","").ToLowerInvariant(); }
    internal static string HashFile(string path) {
        using (var stream = File.OpenRead(path)) return Files.Hash(stream).ToLowerInvariant();
    }

    internal static void ValidateItem(QolCatalogItem item,long maxArchiveBytes) {
        if (item == null || !item.DownloadOnly) throw new QolArchiveFailure("qolErrorManifest","not a download-only QoL entry");
        if (!item.RuntimePinValid || item.RuntimeFiles.Count == 0) throw new QolArchiveFailure("qolErrorManifest","manifest runtime pins are missing or invalid");
        if (item.AssetSize <= 0 || item.AssetSize > maxArchiveBytes) throw new QolArchiveFailure("qolErrorManifest","manifest archive size is missing or out of bounds");
        if (String.IsNullOrEmpty(item.AssetSha256) || item.AssetSha256.Length != 64) throw new QolArchiveFailure("qolErrorManifest","manifest archive SHA-256 is missing or invalid");
        string official = item.Id == Qol.MotelsId ? QolCatalog.MotelsOfficialUrl : item.Id == Qol.HomesteadId ? QolCatalog.HomesteadOfficialUrl : null;
        if (official == null || !String.Equals(item.AssetUrl,official,StringComparison.Ordinal)) throw new QolArchiveFailure("qolErrorManifest","asset URL is not the pinned official release asset");
        string pinProblem = QolCatalog.PinMismatch(item);
        if (pinProblem != null) throw new QolArchiveFailure("qolErrorManifest",pinProblem);
    }

    internal static void VerifyArchive(string archive,QolCatalogItem item) {
        var info = new FileInfo(archive);
        if (!info.Exists || info.Length != item.AssetSize) throw new QolArchiveFailure("qolErrorMismatch","archive size " + (info.Exists ? info.Length.ToString(CultureInfo.InvariantCulture) : "missing") + " does not match " + item.AssetSize);
        string got = HashFile(archive);
        if (!String.Equals(got,item.AssetSha256,StringComparison.OrdinalIgnoreCase)) throw new QolArchiveFailure("qolErrorMismatch","archive SHA-256 " + got + " does not match " + item.AssetSha256);
    }

    internal static string CleanEntryPath(string raw) {
        if (String.IsNullOrEmpty(raw)) return "";
        string rel = raw.Replace('\\','/');
        if (rel.EndsWith("/",StringComparison.Ordinal)) rel = rel.TrimEnd('/');
        if (rel.Length == 0) return "";
        if (rel[0] == '/' || rel.IndexOf(':') >= 0 || rel.IndexOf('\0') >= 0) throw new QolArchiveFailure("qolErrorArchive","unsafe archive path: " + raw);
        foreach (string part in rel.Split('/')) {
            if (part.Length == 0 || part == "." || part == ".." || part != part.Trim()) throw new QolArchiveFailure("qolErrorArchive","unsafe archive path: " + raw);
            try { Files.ValidPart(part); }
            catch (Problem) { throw new QolArchiveFailure("qolErrorArchive","unsafe archive path: " + raw); }
        }
        return rel;
    }
    static bool IsSymlink(ZipArchiveEntry entry) {
        int unix = (entry.ExternalAttributes >> 16) & 0xFFFF;
        return (unix & 0xF000) == 0xA000;
    }

    internal static Dictionary<string,QolArchiveFile> Extract(string archive,string extracted,QolCatalogItem item,Action<int> progress,long maxFileBytes,long maxTotalBytes,int maxFiles,int maxEntries) {
        var files = new Dictionary<string,QolArchiveFile>(StringComparer.OrdinalIgnoreCase);
        using (var stream = new FileStream(archive,FileMode.Open,FileAccess.Read,FileShare.Read))
        using (var zip = new ZipArchive(stream,ZipArchiveMode.Read)) {
            if (zip.Entries.Count > maxEntries) throw new QolArchiveFailure("qolErrorArchive","archive has too many entries");
            var dirs = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            var names = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            var planned = new List<KeyValuePair<string,ZipArchiveEntry>>();
            long declaredTotal = 0;
            foreach (ZipArchiveEntry entry in zip.Entries) {
                string raw = entry.FullName ?? "";
                bool isDir = raw.EndsWith("/",StringComparison.Ordinal) || raw.EndsWith("\\",StringComparison.Ordinal);
                string rel = CleanEntryPath(raw);
                if (rel.Length == 0) { if (isDir) continue; throw new QolArchiveFailure("qolErrorArchive","empty archive entry name"); }
                if (isDir) { dirs.Add(rel); continue; }
                if (!names.Add(rel)) throw new QolArchiveFailure("qolErrorArchive","duplicate archive entry: " + rel);
                if (IsSymlink(entry)) throw new QolArchiveFailure("qolErrorArchive","symlink entry in archive: " + rel);
                if (planned.Count >= maxFiles) throw new QolArchiveFailure("qolErrorArchive","archive has too many files");
                if (entry.Length < 0 || entry.Length > maxFileBytes) throw new QolArchiveFailure("qolErrorArchive","archive entry is too large: " + rel);
                if (entry.Length > maxTotalBytes - declaredTotal) throw new QolArchiveFailure("qolErrorArchive","archive expands beyond the size cap");
                declaredTotal += entry.Length;
                planned.Add(new KeyValuePair<string,ZipArchiveEntry>(rel,entry));
            }
            var fileSet = new HashSet<string>(planned.Select(p => p.Key),StringComparer.OrdinalIgnoreCase);
            foreach (string file in fileSet) {
                int slash = file.IndexOf('/');
                while (slash >= 0) {
                    string parent = file.Substring(0,slash);
                    if (fileSet.Contains(parent)) throw new QolArchiveFailure("qolErrorArchive","archive entry conflicts with a file: " + file);
                    slash = file.IndexOf('/',slash + 1);
                }
            }
            foreach (string dir in dirs) if (fileSet.Contains(dir)) throw new QolArchiveFailure("qolErrorArchive","archive file and folder share a name: " + dir);
            string root = Path.GetFullPath(extracted).TrimEnd('\\','/') + Path.DirectorySeparatorChar;
            var buffer = new byte[131072];
            long totalWritten = 0;
            int done = 0;
            foreach (var pair in planned) {
                string rel = pair.Key;
                ZipArchiveEntry entry = pair.Value;
                string dest = Path.GetFullPath(Path.Combine(extracted,rel.Replace('/',Path.DirectorySeparatorChar)));
                if (!dest.StartsWith(root,StringComparison.OrdinalIgnoreCase)) throw new QolArchiveFailure("qolErrorArchive","archive entry escapes staging: " + rel);
                Directory.CreateDirectory(Path.GetDirectoryName(dest));
                long written = 0;
                string sha;
                using (var input = entry.Open())
                using (var output = new FileStream(dest,FileMode.CreateNew,FileAccess.Write,FileShare.None))
                using (var hash = SHA256.Create()) {
                    int n;
                    while ((n = input.Read(buffer,0,buffer.Length)) > 0) {
                        if (n > entry.Length - written) throw new QolArchiveFailure("qolErrorArchive","archive entry is larger than declared: " + rel);
                        if (n > maxFileBytes - written || n > maxTotalBytes - totalWritten) throw new QolArchiveFailure("qolErrorArchive","archive expands beyond the size cap");
                        written += n; totalWritten += n;
                        hash.TransformBlock(buffer,0,n,buffer,0);
                        output.Write(buffer,0,n);
                    }
                    hash.TransformFinalBlock(buffer,0,0);
                    sha = Hex(hash.Hash);
                    output.Flush(true);
                }
                if (written != entry.Length) throw new QolArchiveFailure("qolErrorArchive","archive entry size mismatch: " + rel);
                files[rel] = new QolArchiveFile { Rel = rel, Size = written, Sha256 = sha };
                done++;
                if (progress != null) Report(progress,70 + (int)(done * 20L / Math.Max(1,planned.Count)));
            }
        }
        return files;
    }

    // Read-only archive inspection for update checks/manifests: validates the
    // same entry paths and caps and hashes every entry without writing files.
    internal static Dictionary<string,QolArchiveFile> InspectEntries(string archive,QolCatalogItem item,long maxFileBytes,long maxTotalBytes,int maxFiles,int maxEntries) {
        var files = new Dictionary<string,QolArchiveFile>(StringComparer.OrdinalIgnoreCase);
        using (var stream = new FileStream(archive,FileMode.Open,FileAccess.Read,FileShare.Read))
        using (var zip = new ZipArchive(stream,ZipArchiveMode.Read)) {
            if (zip.Entries.Count > maxEntries) throw new QolArchiveFailure("qolErrorArchive","archive has too many entries");
            var dirs = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            var names = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            var planned = new List<KeyValuePair<string,ZipArchiveEntry>>();
            long declaredTotal = 0;
            foreach (ZipArchiveEntry entry in zip.Entries) {
                string raw = entry.FullName ?? "";
                bool isDir = raw.EndsWith("/",StringComparison.Ordinal) || raw.EndsWith("\\",StringComparison.Ordinal);
                string rel = CleanEntryPath(raw);
                if (rel.Length == 0) { if (isDir) continue; throw new QolArchiveFailure("qolErrorArchive","empty archive entry name"); }
                if (isDir) { dirs.Add(rel); continue; }
                if (!names.Add(rel)) throw new QolArchiveFailure("qolErrorArchive","duplicate archive entry: " + rel);
                if (IsSymlink(entry)) throw new QolArchiveFailure("qolErrorArchive","symlink entry in archive: " + rel);
                if (planned.Count >= maxFiles) throw new QolArchiveFailure("qolErrorArchive","archive has too many files");
                if (entry.Length < 0 || entry.Length > maxFileBytes) throw new QolArchiveFailure("qolErrorArchive","archive entry is too large: " + rel);
                if (entry.Length > maxTotalBytes - declaredTotal) throw new QolArchiveFailure("qolErrorArchive","archive expands beyond the size cap");
                declaredTotal += entry.Length;
                planned.Add(new KeyValuePair<string,ZipArchiveEntry>(rel,entry));
            }
            var fileSet = new HashSet<string>(planned.Select(p => p.Key),StringComparer.OrdinalIgnoreCase);
            foreach (string file in fileSet) {
                int slash = file.IndexOf('/');
                while (slash >= 0) {
                    string parent = file.Substring(0,slash);
                    if (fileSet.Contains(parent)) throw new QolArchiveFailure("qolErrorArchive","archive entry conflicts with a file: " + file);
                    slash = file.IndexOf('/',slash + 1);
                }
            }
            foreach (string dir in dirs) if (fileSet.Contains(dir)) throw new QolArchiveFailure("qolErrorArchive","archive file and folder share a name: " + dir);
            var buffer = new byte[131072];
            long totalRead = 0;
            foreach (var pair in planned) {
                string rel = pair.Key;
                ZipArchiveEntry entry = pair.Value;
                long read = 0;
                string sha;
                using (var input = entry.Open())
                using (var hash = SHA256.Create()) {
                    int n;
                    while ((n = input.Read(buffer,0,buffer.Length)) > 0) {
                        if (n > entry.Length - read) throw new QolArchiveFailure("qolErrorArchive","archive entry is larger than declared: " + rel);
                        if (n > maxFileBytes - read || n > maxTotalBytes - totalRead) throw new QolArchiveFailure("qolErrorArchive","archive expands beyond the size cap");
                        read += n; totalRead += n;
                        hash.TransformBlock(buffer,0,n,buffer,0);
                    }
                    hash.TransformFinalBlock(buffer,0,0);
                    sha = Hex(hash.Hash);
                }
                if (read != entry.Length) throw new QolArchiveFailure("qolErrorArchive","archive entry size mismatch: " + rel);
                files[rel] = new QolArchiveFile { Rel = rel, Size = read, Sha256 = sha };
            }
        }
        return files;
    }

    internal static void VerifyRuntime(QolCatalogItem item,Dictionary<string,QolArchiveFile> files) {
        foreach (var spec in item.RuntimeFiles) {
            if (spec.IsDir) {
                string prefix = spec.Path.TrimEnd('/') + "/";
                int count = 0; long bytes = 0;
                foreach (var file in files.Values) {
                    if (file.Rel.StartsWith(prefix,StringComparison.OrdinalIgnoreCase)) { count++; bytes += file.Size; }
                }
                if (count == 0) throw new QolArchiveFailure("qolErrorMismatch","runtime data folder is missing or empty: " + spec.Path);
                if (spec.FileCount > 0 && count != spec.FileCount) throw new QolArchiveFailure("qolErrorMismatch","runtime data folder file count " + count + " does not match " + spec.FileCount);
                if (spec.TotalBytes > 0 && bytes != spec.TotalBytes) throw new QolArchiveFailure("qolErrorMismatch","runtime data folder size " + bytes + " does not match " + spec.TotalBytes);
            } else {
                QolArchiveFile found;
                if (!files.TryGetValue(spec.Path,out found)) throw new QolArchiveFailure("qolErrorMismatch","runtime file is missing: " + spec.Path);
                if (found.Size != spec.Size || !String.Equals(found.Sha256,spec.Sha256,StringComparison.OrdinalIgnoreCase))
                    throw new QolArchiveFailure("qolErrorMismatch","runtime file does not match pinned size/SHA-256: " + spec.Path);
            }
        }
    }

    internal static void RequireNoReparse(string path) {
        try {
            string full = Path.GetFullPath(path);
            string root = Path.GetPathRoot(full);
            string rest = full.Substring(root.Length);
            string at = root;
            foreach (string part in rest.Split(new[]{ Path.DirectorySeparatorChar,Path.AltDirectorySeparatorChar },StringSplitOptions.RemoveEmptyEntries)) {
                at = Path.Combine(at,part);
                if (File.Exists(at) || Directory.Exists(at)) {
                    if ((File.GetAttributes(at) & FileAttributes.ReparsePoint) != 0) throw new QolArchiveFailure("qolErrorArchive","reparse point in the store path");
                }
            }
        } catch (QolArchiveFailure) { throw; }
        catch (Exception e) { if (e is OutOfMemoryException) throw; }
    }

    sealed class Published {
        internal string Target, Backup;
    }

    static bool Rollback(List<Published> done,Action rollbackProbe,out string error) {
        error = null;
        try { if (rollbackProbe != null) rollbackProbe(); }
        catch (Exception e) { if (e is OutOfMemoryException) throw; error = "rollback failed: " + e.Message; return false; }
        bool ok = true;
        for (int i = done.Count - 1; i >= 0; i--) {
            var op = done[i];
            try {
                if (op.Backup != null) {
                    if (File.Exists(op.Backup)) {
                        if (File.Exists(op.Target)) File.Replace(op.Backup,op.Target,null,true);
                        else File.Move(op.Backup,op.Target);
                    } else if (File.Exists(op.Target)) { ok = false; error = "backup missing for " + Path.GetFileName(op.Target); }
                } else if (File.Exists(op.Target)) {
                    File.Delete(op.Target);
                }
            } catch (Exception e) {
                if (e is OutOfMemoryException) throw;
                ok = false; error = e.Message;
            }
        }
        return ok;
    }

    internal static void InstallFiles(string extracted,Dictionary<string,QolArchiveFile> files,QolCatalogItem item,string staging,Action<int> progress,Action<string,int> publishProbe,Action rollbackProbe) {
        string native = Qol.NativeFolder;
        RequireNoReparse(Qol.StoreRoot);
        RequireNoReparse(native);
        string root = Path.GetFullPath(native).TrimEnd('\\','/') + Path.DirectorySeparatorChar;
        var targets = new List<KeyValuePair<string,string>>();
        foreach (var file in files.Values.OrderBy(f => f.Rel,StringComparer.OrdinalIgnoreCase)) {
            string source = Path.Combine(extracted,file.Rel.Replace('/',Path.DirectorySeparatorChar));
            string target = Path.GetFullPath(Path.Combine(native,file.Rel.Replace('/',Path.DirectorySeparatorChar)));
            if (!target.StartsWith(root,StringComparison.OrdinalIgnoreCase)) throw new QolArchiveFailure("qolErrorArchive","target escapes native store: " + file.Rel);
            RequireNoReparse(target);
            if (Directory.Exists(target)) throw new QolArchiveFailure("qolErrorWrite","target is a folder: " + file.Rel);
            targets.Add(new KeyValuePair<string,string>(source,target));
        }
        Directory.CreateDirectory(native);
        RequireNoReparse(native);
        var temps = new List<KeyValuePair<string,string>>();
        try {
            int copied = 0;
            foreach (var pair in targets) {
                string dir = Path.GetDirectoryName(pair.Value);
                try {
                    Directory.CreateDirectory(dir);
                    RequireNoReparse(dir);
                    string temp = pair.Value + ".qol-" + Guid.NewGuid().ToString("N") + ".tmp";
                    File.Copy(pair.Key,temp,false);
                    temps.Add(new KeyValuePair<string,string>(temp,pair.Value));
                } catch (QolArchiveFailure) { throw; }
                catch (Exception e) {
                    if (e is OutOfMemoryException) throw;
                    throw new QolArchiveFailure("qolErrorWrite",e.Message);
                }
                copied++;
                if (progress != null) Report(progress,90 + (int)(copied * 5L / Math.Max(1,targets.Count)));
            }
            var done = new List<Published>();
            string marker = QolStore.PartialMarker(item.Id);
            bool markerWritten = false;
            try {
                try {
                    Files.WriteAtomic(marker,item.Id + " " + item.Version + " " + DateTime.UtcNow.ToString("o"));
                    markerWritten = true;
                } catch (Exception e) {
                    if (e is OutOfMemoryException) throw;
                    throw new QolArchiveFailure("qolErrorWrite","install marker could not be written: " + e.Message);
                }
                int index = 0;
                foreach (var pair in temps) {
                    string temp = pair.Key, target = pair.Value; int at = index++;
                    try {
                        if (publishProbe != null) publishProbe(target,at);
                        RequireNoReparse(target);
                        if (Directory.Exists(target)) throw new QolArchiveFailure("qolErrorWrite","target is a folder: " + target);
                        bool exists = File.Exists(target);
                        string backup = exists ? Path.Combine(staging,"backup-" + at + "-" + Guid.NewGuid().ToString("N")) : null;
                        if (exists) File.Replace(temp,target,backup,true);
                        else File.Move(temp,target);
                        done.Add(new Published { Target = target, Backup = backup });
                    } catch (QolArchiveFailure) { throw; }
                    catch (Exception e) {
                        if (e is OutOfMemoryException) throw;
                        throw new QolArchiveFailure("qolErrorWrite",e.Message);
                    }
                    if (progress != null) Report(progress,95 + (int)(done.Count * 5L / Math.Max(1,temps.Count)));
                }
                try {
                    if (File.Exists(marker)) File.Delete(marker);
                    markerWritten = false;
                } catch (Exception e) {
                    if (e is OutOfMemoryException) throw;
                    throw new QolArchiveFailure("qolErrorWrite","install marker could not be cleared: " + e.Message);
                }
                temps.Clear();
            } catch (QolArchiveFailure f) {
                string rollbackError;
                bool rolled = Rollback(done,rollbackProbe,out rollbackError);
                if (rolled && markerWritten) {
                    try { if (File.Exists(marker)) File.Delete(marker); markerWritten = false; }
                    catch (Exception e) { if (e is OutOfMemoryException) throw; rolled = false; rollbackError = e.Message; }
                }
                throw new QolArchiveFailure(f.Key,f.Message + (rolled ? " (changes rolled back)" : " (partial install marker retained" + (String.IsNullOrEmpty(rollbackError) ? "" : ": " + rollbackError) + ")"));
            }
        } finally {
            foreach (var pair in temps) {
                try { if (File.Exists(pair.Key)) File.Delete(pair.Key); } catch (Exception) { }
            }
        }
    }

    internal static void Cleanup(string staging) {
        try { if (Directory.Exists(staging)) Directory.Delete(staging,true); } catch (Exception e) { if (e is OutOfMemoryException) throw; }
        try {
            string parent = Path.GetDirectoryName(staging);
            if (!String.IsNullOrEmpty(parent) && Directory.Exists(parent) && Directory.GetFileSystemEntries(parent).Length == 0) Directory.Delete(parent);
        } catch (Exception e) { if (e is OutOfMemoryException) throw; }
    }
}
}
