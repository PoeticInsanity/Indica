// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Security.Cryptography;
using System.Threading;
using System.Threading.Tasks;

namespace Coroq {
internal sealed class QolJobView {
    internal bool Busy;
    internal int Percent;
    internal string ErrorKey, ErrorArg, Detail;
}

internal static class QolJobs {
    sealed class State {
        internal bool Busy;
        internal int Percent, Reported;
        internal string ErrorKey, ErrorArg, Detail;
    }
    static readonly object gate = new object();
    static readonly Dictionary<string,State> states = new Dictionary<string,State>(StringComparer.OrdinalIgnoreCase);

    internal static void Reset() { lock (gate) states.Clear(); }

    internal static QolJobView Get(string id) {
        lock (gate) {
            State s;
            if (id == null || !states.TryGetValue(id,out s) || (!s.Busy && s.ErrorKey == null)) return null;
            return new QolJobView { Busy = s.Busy, Percent = s.Percent, ErrorKey = s.ErrorKey, ErrorArg = s.ErrorArg, Detail = s.Detail };
        }
    }

    internal static bool Busy(string id) {
        lock (gate) {
            State s;
            return id != null && states.TryGetValue(id,out s) && s.Busy;
        }
    }

    internal static void Fail(string id,string errorKey,string errorArg,string detail) {
        lock (gate) {
            State s;
            if (!states.TryGetValue(id,out s)) states[id] = s = new State();
            s.Busy = false; s.Percent = 0; s.Reported = 0;
            s.ErrorKey = errorKey; s.ErrorArg = errorArg; s.Detail = detail;
        }
    }

    internal static void ClearError(string id) {
        lock (gate) {
            State s;
            if (id != null && states.TryGetValue(id,out s) && !s.Busy) states.Remove(id);
        }
    }

    internal static bool Start(string id,QolCatalogItem item,Action<int> onChange,Action<QolInstallOutcome> onDone) {
        lock (gate) {
            State s;
            if (states.TryGetValue(id,out s) && s.Busy) return false;
            states[id] = s = new State { Busy = true, Percent = 0, Reported = 0 };
        }
        Task.Run(delegate {
            QolInstallOutcome outcome;
            try {
                outcome = QolDownload.Install(item,delegate(int percent) {
                    if (percent < 0) percent = 0;
                    if (percent > 100) percent = 100;
                    bool report = false;
                    lock (gate) {
                        State s;
                        if (states.TryGetValue(id,out s) && s.Busy) {
                            s.Percent = percent;
                            if (percent >= 100 || percent - s.Reported >= 2) { s.Reported = percent; report = true; }
                        }
                    }
                    if (report && onChange != null) {
                        try { onChange(percent); } catch (Exception e) { if (e is OutOfMemoryException) throw; }
                    }
                });
            } catch (Exception e) {
                if (e is OutOfMemoryException) throw;
                outcome = QolInstallOutcome.Error("qolErrorDownload",e.GetType().Name + ": " + e.Message);
            }
            try { QolStore.ApplyInstallOutcome(id,outcome.Ok); }
            catch (Exception e) { if (e is OutOfMemoryException) throw; outcome = QolInstallOutcome.Error("qolErrorWrite",e.Message); }
            lock (gate) {
                State s;
                if (!states.TryGetValue(id,out s)) states[id] = s = new State();
                s.Busy = false;
                if (outcome.Ok) { s.Percent = 100; s.ErrorKey = s.ErrorArg = s.Detail = null; }
                else { s.ErrorKey = outcome.ErrorKey; s.ErrorArg = outcome.ErrorArg; s.Detail = outcome.Detail; }
            }
            if (onDone != null) {
                try { onDone(outcome); } catch (Exception e) { if (e is OutOfMemoryException) throw; }
            }
        });
        return true;
    }
}

internal sealed class QolInstallOutcome {
    internal bool Ok;
    internal string ErrorKey, ErrorArg, Detail;
    internal static QolInstallOutcome Success() { return new QolInstallOutcome { Ok = true }; }
    internal static QolInstallOutcome Error(string key,string detail,string arg = null) {
        return new QolInstallOutcome { Ok = false, ErrorKey = key, Detail = detail, ErrorArg = arg };
    }
}

// Download-on-toggle installer for the two native QoL add-ons. Only the pinned
// official release asset URL is accepted. The archive is fetched into a
// temporary staging folder inside the hidden store, verified by size and
// SHA-256, extracted with zip-slip/path-traversal/reparse/size/file-count
// guards, verified against the runtime pins, then each file is published
// atomically into qol\native. Staging (including the archive) is always removed.
internal static class QolDownload {
    internal static Action<string,string,long,string,Action<long>> Fetcher;
    // Test seams for simulated AV/IO lock failures in the publish phase.
    internal static Action<string,int> PublishProbe;
    internal static Action RollbackProbe;

    internal static long MaxArchiveBytes = 256L * 1024 * 1024;
    internal static long MaxExtractFileBytes = 128L * 1024 * 1024;
    internal static long MaxExtractTotalBytes = 256L * 1024 * 1024;
    internal static int MaxExtractFiles = 20000;
    internal static int MaxExtractEntries = 40000;

    sealed class Failure : Exception {
        internal readonly string Key;
        internal Failure(string key,string detail) : base(detail) { Key = key; }
    }
    sealed class ExtractedFile {
        internal string Rel, Sha256;
        internal long Size;
    }

    static void Report(Action<int> progress,int percent) {
        if (progress == null) return;
        if (percent < 0) percent = 0;
        if (percent > 100) percent = 100;
        progress(percent);
    }
    static string Hex(byte[] bytes) { return BitConverter.ToString(bytes).Replace("-","").ToLowerInvariant(); }
    static string HashFile(string path) {
        using (var stream = File.OpenRead(path)) return Files.Hash(stream).ToLowerInvariant();
    }

    internal static QolInstallOutcome Install(QolCatalogItem item,Action<int> progress) {
        string staging = null;
        try {
            ValidateItem(item);
            string store = Qol.StoreRoot;
            RequireNoReparse(store);
            string stagingParent = Path.Combine(store,".staging");
            RequireNoReparse(stagingParent);
            staging = Path.Combine(stagingParent,item.Id + "-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(staging);
            RequireNoReparse(staging);
            string archive = Path.Combine(staging,"download.zip");
            Report(progress,0);
            Fetch(item,archive,delegate(long bytes) {
                int percent = item.AssetSize > 0 ? (int)Math.Min(70L,bytes * 70L / item.AssetSize) : 0;
                Report(progress,percent);
            });
            var info = new FileInfo(archive);
            if (!info.Exists || info.Length != item.AssetSize) throw new Failure("qolErrorMismatch","archive size " + (info.Exists ? info.Length.ToString(CultureInfo.InvariantCulture) : "missing") + " does not match " + item.AssetSize);
            string got = HashFile(archive);
            if (!String.Equals(got,item.AssetSha256,StringComparison.OrdinalIgnoreCase)) throw new Failure("qolErrorMismatch","archive SHA-256 " + got + " does not match " + item.AssetSha256);
            string extracted = Path.Combine(staging,"files");
            Directory.CreateDirectory(extracted);
            RequireNoReparse(extracted);
            Dictionary<string,ExtractedFile> files = Extract(archive,extracted,item,progress);
            VerifyRuntime(item,files);
            InstallFiles(extracted,files,item,staging,progress);
            Report(progress,100);
            return QolInstallOutcome.Success();
        } catch (Failure f) {
            return QolInstallOutcome.Error(f.Key,f.Message);
        } catch (WebException e) {
            return QolInstallOutcome.Error("qolErrorOffline",e.Message);
        } catch (HttpRequestException e) {
            return QolInstallOutcome.Error("qolErrorOffline",e.Message);
        } catch (System.Net.Sockets.SocketException e) {
            return QolInstallOutcome.Error("qolErrorOffline",e.Message);
        } catch (TaskCanceledException e) {
            return QolInstallOutcome.Error("qolErrorOffline",e.Message);
        } catch (AggregateException e) {
            Exception inner = e.GetBaseException();
            if (inner is WebException || inner is HttpRequestException || inner is System.Net.Sockets.SocketException || inner is TaskCanceledException)
                return QolInstallOutcome.Error("qolErrorOffline",inner.Message);
            if (inner is IOException || inner is UnauthorizedAccessException) return QolInstallOutcome.Error("qolErrorWrite",inner.Message);
            if (inner is InvalidDataException) return QolInstallOutcome.Error("qolErrorArchive",inner.Message);
            return QolInstallOutcome.Error("qolErrorDownload",inner.GetType().Name + ": " + inner.Message);
        } catch (IOException e) {
            return QolInstallOutcome.Error("qolErrorWrite",e.Message);
        } catch (UnauthorizedAccessException e) {
            return QolInstallOutcome.Error("qolErrorWrite",e.Message);
        } catch (InvalidDataException e) {
            return QolInstallOutcome.Error("qolErrorArchive",e.Message);
        } catch (Problem e) {
            return QolInstallOutcome.Error("qolErrorArchive",e.Message);
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return QolInstallOutcome.Error("qolErrorDownload",e.GetType().Name + ": " + e.Message);
        } finally {
            if (staging != null) Cleanup(staging);
        }
    }

    static void ValidateItem(QolCatalogItem item) {
        if (item == null || !item.DownloadOnly) throw new Failure("qolErrorManifest","not a download-only QoL entry");
        if (!item.RuntimePinValid || item.RuntimeFiles.Count == 0) throw new Failure("qolErrorManifest","manifest runtime pins are missing or invalid");
        if (item.AssetSize <= 0 || item.AssetSize > MaxArchiveBytes) throw new Failure("qolErrorManifest","manifest archive size is missing or out of bounds");
        if (String.IsNullOrEmpty(item.AssetSha256) || item.AssetSha256.Length != 64) throw new Failure("qolErrorManifest","manifest archive SHA-256 is missing or invalid");
        string official = item.Id == Qol.MotelsId ? QolCatalog.MotelsOfficialUrl : item.Id == Qol.HomesteadId ? QolCatalog.HomesteadOfficialUrl : null;
        if (official == null || !String.Equals(item.AssetUrl,official,StringComparison.Ordinal)) throw new Failure("qolErrorManifest","asset URL is not the pinned official release asset");
        string pinProblem = QolCatalog.PinMismatch(item);
        if (pinProblem != null) throw new Failure("qolErrorManifest",pinProblem);
    }

    static void Fetch(QolCatalogItem item,string dest,Action<long> progress) {
        if (Fetcher != null) { Fetcher(item.AssetUrl,dest,item.AssetSize,item.AssetSha256,progress); return; }
        HttpFetch(item.AssetUrl,dest,item.AssetSize,progress);
    }

    static void HttpFetch(string url,string dest,long expectedSize,Action<long> progress) {
        using (var client = new HttpClient()) {
            client.Timeout = TimeSpan.FromMinutes(30);
            try { client.DefaultRequestHeaders.UserAgent.ParseAdd("Indica/" + Product.Version); } catch (FormatException) { }
            using (var response = client.GetAsync(url,HttpCompletionOption.ResponseHeadersRead).GetAwaiter().GetResult()) {
                response.EnsureSuccessStatusCode();
                long? declared = response.Content.Headers.ContentLength;
                if (declared.HasValue && declared.Value != expectedSize) throw new Failure("qolErrorMismatch","server content length " + declared.Value + " does not match " + expectedSize);
                using (var input = response.Content.ReadAsStreamAsync().GetAwaiter().GetResult())
                using (var output = new FileStream(dest,FileMode.CreateNew,FileAccess.Write,FileShare.None)) {
                    var buffer = new byte[131072];
                    long total = 0, reported = 0;
                    int n;
                    while ((n = input.Read(buffer,0,buffer.Length)) > 0) {
                        total += n;
                        if (total > expectedSize) throw new Failure("qolErrorMismatch","download exceeded expected size");
                        output.Write(buffer,0,n);
                        if (progress != null && (total - reported >= 65536 || total == expectedSize)) { reported = total; progress(total); }
                    }
                    output.Flush(true);
                    if (progress != null) progress(total);
                }
            }
        }
    }

    static string CleanEntryPath(string raw) {
        if (String.IsNullOrEmpty(raw)) return "";
        string rel = raw.Replace('\\','/');
        if (rel.EndsWith("/",StringComparison.Ordinal)) rel = rel.TrimEnd('/');
        if (rel.Length == 0) return "";
        if (rel[0] == '/' || rel.IndexOf(':') >= 0 || rel.IndexOf('\0') >= 0) throw new Failure("qolErrorArchive","unsafe archive path: " + raw);
        foreach (string part in rel.Split('/')) {
            if (part.Length == 0 || part == "." || part == ".." || part != part.Trim()) throw new Failure("qolErrorArchive","unsafe archive path: " + raw);
            try { Files.ValidPart(part); }
            catch (Problem) { throw new Failure("qolErrorArchive","unsafe archive path: " + raw); }
        }
        return rel;
    }
    static bool IsSymlink(ZipArchiveEntry entry) {
        int unix = (entry.ExternalAttributes >> 16) & 0xFFFF;
        return (unix & 0xF000) == 0xA000;
    }

    static Dictionary<string,ExtractedFile> Extract(string archive,string extracted,QolCatalogItem item,Action<int> progress) {
        var files = new Dictionary<string,ExtractedFile>(StringComparer.OrdinalIgnoreCase);
        using (var stream = new FileStream(archive,FileMode.Open,FileAccess.Read,FileShare.Read))
        using (var zip = new ZipArchive(stream,ZipArchiveMode.Read)) {
            if (zip.Entries.Count > MaxExtractEntries) throw new Failure("qolErrorArchive","archive has too many entries");
            var dirs = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            var names = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            var planned = new List<KeyValuePair<string,ZipArchiveEntry>>();
            long declaredTotal = 0;
            foreach (ZipArchiveEntry entry in zip.Entries) {
                string raw = entry.FullName ?? "";
                bool isDir = raw.EndsWith("/",StringComparison.Ordinal) || raw.EndsWith("\\",StringComparison.Ordinal);
                string rel = CleanEntryPath(raw);
                if (rel.Length == 0) { if (isDir) continue; throw new Failure("qolErrorArchive","empty archive entry name"); }
                if (isDir) { dirs.Add(rel); continue; }
                if (!names.Add(rel)) throw new Failure("qolErrorArchive","duplicate archive entry: " + rel);
                if (IsSymlink(entry)) throw new Failure("qolErrorArchive","symlink entry in archive: " + rel);
                if (planned.Count >= MaxExtractFiles) throw new Failure("qolErrorArchive","archive has too many files");
                if (entry.Length < 0 || entry.Length > MaxExtractFileBytes) throw new Failure("qolErrorArchive","archive entry is too large: " + rel);
                if (entry.Length > MaxExtractTotalBytes - declaredTotal) throw new Failure("qolErrorArchive","archive expands beyond the size cap");
                declaredTotal += entry.Length;
                planned.Add(new KeyValuePair<string,ZipArchiveEntry>(rel,entry));
            }
            var fileSet = new HashSet<string>(planned.Select(p => p.Key),StringComparer.OrdinalIgnoreCase);
            foreach (string file in fileSet) {
                int slash = file.IndexOf('/');
                while (slash >= 0) {
                    string parent = file.Substring(0,slash);
                    if (fileSet.Contains(parent)) throw new Failure("qolErrorArchive","archive entry conflicts with a file: " + file);
                    slash = file.IndexOf('/',slash + 1);
                }
            }
            foreach (string dir in dirs) if (fileSet.Contains(dir)) throw new Failure("qolErrorArchive","archive file and folder share a name: " + dir);
            string root = Path.GetFullPath(extracted).TrimEnd('\\','/') + Path.DirectorySeparatorChar;
            var buffer = new byte[131072];
            long totalWritten = 0;
            int done = 0;
            foreach (var pair in planned) {
                string rel = pair.Key;
                ZipArchiveEntry entry = pair.Value;
                string dest = Path.GetFullPath(Path.Combine(extracted,rel.Replace('/',Path.DirectorySeparatorChar)));
                if (!dest.StartsWith(root,StringComparison.OrdinalIgnoreCase)) throw new Failure("qolErrorArchive","archive entry escapes staging: " + rel);
                Directory.CreateDirectory(Path.GetDirectoryName(dest));
                long written = 0;
                string sha;
                using (var input = entry.Open())
                using (var output = new FileStream(dest,FileMode.CreateNew,FileAccess.Write,FileShare.None))
                using (var hash = SHA256.Create()) {
                    int n;
                    while ((n = input.Read(buffer,0,buffer.Length)) > 0) {
                        if (n > entry.Length - written) throw new Failure("qolErrorArchive","archive entry is larger than declared: " + rel);
                        if (n > MaxExtractFileBytes - written || n > MaxExtractTotalBytes - totalWritten) throw new Failure("qolErrorArchive","archive expands beyond the size cap");
                        written += n; totalWritten += n;
                        hash.TransformBlock(buffer,0,n,buffer,0);
                        output.Write(buffer,0,n);
                    }
                    hash.TransformFinalBlock(buffer,0,0);
                    sha = Hex(hash.Hash);
                    output.Flush(true);
                }
                if (written != entry.Length) throw new Failure("qolErrorArchive","archive entry size mismatch: " + rel);
                files[rel] = new ExtractedFile { Rel = rel, Size = written, Sha256 = sha };
                done++;
                if (progress != null) Report(progress,70 + (int)(done * 20L / Math.Max(1,planned.Count)));
            }
        }
        return files;
    }

    static void VerifyRuntime(QolCatalogItem item,Dictionary<string,ExtractedFile> files) {
        foreach (var spec in item.RuntimeFiles) {
            if (spec.IsDir) {
                string prefix = spec.Path.TrimEnd('/') + "/";
                int count = 0; long bytes = 0;
                foreach (var file in files.Values) {
                    if (file.Rel.StartsWith(prefix,StringComparison.OrdinalIgnoreCase)) { count++; bytes += file.Size; }
                }
                if (count == 0) throw new Failure("qolErrorMismatch","runtime data folder is missing or empty: " + spec.Path);
                if (spec.FileCount > 0 && count != spec.FileCount) throw new Failure("qolErrorMismatch","runtime data folder file count " + count + " does not match " + spec.FileCount);
                if (spec.TotalBytes > 0 && bytes != spec.TotalBytes) throw new Failure("qolErrorMismatch","runtime data folder size " + bytes + " does not match " + spec.TotalBytes);
            } else {
                ExtractedFile found;
                if (!files.TryGetValue(spec.Path,out found)) throw new Failure("qolErrorMismatch","runtime file is missing: " + spec.Path);
                if (found.Size != spec.Size || !String.Equals(found.Sha256,spec.Sha256,StringComparison.OrdinalIgnoreCase))
                    throw new Failure("qolErrorMismatch","runtime file does not match pinned size/SHA-256: " + spec.Path);
            }
        }
    }

    static void RequireNoReparse(string path) {
        try {
            string full = Path.GetFullPath(path);
            string root = Path.GetPathRoot(full);
            string rest = full.Substring(root.Length);
            string at = root;
            foreach (string part in rest.Split(new[]{ Path.DirectorySeparatorChar,Path.AltDirectorySeparatorChar },StringSplitOptions.RemoveEmptyEntries)) {
                at = Path.Combine(at,part);
                if (File.Exists(at) || Directory.Exists(at)) {
                    if ((File.GetAttributes(at) & FileAttributes.ReparsePoint) != 0) throw new Failure("qolErrorArchive","reparse point in the store path");
                }
            }
        } catch (Failure) { throw; }
        catch (Exception e) { if (e is OutOfMemoryException) throw; }
    }

    sealed class Published {
        internal string Target, Backup;
    }

    static bool Rollback(List<Published> done,out string error) {
        error = null;
        try { if (RollbackProbe != null) RollbackProbe(); }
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

    static void InstallFiles(string extracted,Dictionary<string,ExtractedFile> files,QolCatalogItem item,string staging,Action<int> progress) {
        string native = Qol.NativeFolder;
        RequireNoReparse(Qol.StoreRoot);
        RequireNoReparse(native);
        string root = Path.GetFullPath(native).TrimEnd('\\','/') + Path.DirectorySeparatorChar;
        var targets = new List<KeyValuePair<string,string>>();
        foreach (var file in files.Values.OrderBy(f => f.Rel,StringComparer.OrdinalIgnoreCase)) {
            string source = Path.Combine(extracted,file.Rel.Replace('/',Path.DirectorySeparatorChar));
            string target = Path.GetFullPath(Path.Combine(native,file.Rel.Replace('/',Path.DirectorySeparatorChar)));
            if (!target.StartsWith(root,StringComparison.OrdinalIgnoreCase)) throw new Failure("qolErrorArchive","target escapes native store: " + file.Rel);
            RequireNoReparse(target);
            if (Directory.Exists(target)) throw new Failure("qolErrorWrite","target is a folder: " + file.Rel);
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
                } catch (Failure) { throw; }
                catch (Exception e) {
                    if (e is OutOfMemoryException) throw;
                    throw new Failure("qolErrorWrite",e.Message);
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
                    throw new Failure("qolErrorWrite","install marker could not be written: " + e.Message);
                }
                int index = 0;
                foreach (var pair in temps) {
                    string temp = pair.Key, target = pair.Value; int at = index++;
                    try {
                        if (PublishProbe != null) PublishProbe(target,at);
                        RequireNoReparse(target);
                        if (Directory.Exists(target)) throw new Failure("qolErrorWrite","target is a folder: " + target);
                        bool exists = File.Exists(target);
                        string backup = exists ? Path.Combine(staging,"backup-" + at + "-" + Guid.NewGuid().ToString("N")) : null;
                        if (exists) File.Replace(temp,target,backup,true);
                        else File.Move(temp,target);
                        done.Add(new Published { Target = target, Backup = backup });
                    } catch (Failure) { throw; }
                    catch (Exception e) {
                        if (e is OutOfMemoryException) throw;
                        throw new Failure("qolErrorWrite",e.Message);
                    }
                    if (progress != null) Report(progress,95 + (int)(done.Count * 5L / Math.Max(1,temps.Count)));
                }
                try {
                    if (File.Exists(marker)) File.Delete(marker);
                    markerWritten = false;
                } catch (Exception e) {
                    if (e is OutOfMemoryException) throw;
                    throw new Failure("qolErrorWrite","install marker could not be cleared: " + e.Message);
                }
                temps.Clear();
            } catch (Failure f) {
                string rollbackError;
                bool rolled = Rollback(done,out rollbackError);
                if (rolled && markerWritten) {
                    try { if (File.Exists(marker)) File.Delete(marker); markerWritten = false; }
                    catch (Exception e) { if (e is OutOfMemoryException) throw; rolled = false; rollbackError = e.Message; }
                }
                throw new Failure(f.Key,f.Message + (rolled ? " (changes rolled back)" : " (partial install marker retained" + (String.IsNullOrEmpty(rollbackError) ? "" : ": " + rollbackError) + ")"));
            }
        } finally {
            foreach (var pair in temps) {
                try { if (File.Exists(pair.Key)) File.Delete(pair.Key); } catch (Exception) { }
            }
        }
    }

    static void Cleanup(string staging) {
        try { if (Directory.Exists(staging)) Directory.Delete(staging,true); } catch (Exception e) { if (e is OutOfMemoryException) throw; }
        try {
            string parent = Path.GetDirectoryName(staging);
            if (!String.IsNullOrEmpty(parent) && Directory.Exists(parent) && Directory.GetFileSystemEntries(parent).Length == 0) Directory.Delete(parent);
        } catch (Exception e) { if (e is OutOfMemoryException) throw; }
    }
}
}
