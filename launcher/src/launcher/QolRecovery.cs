// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;

namespace Coroq {
// Journal written under <qol store>\updates\<addon>.json before the first
// mutation of a recovery transaction and removed only on commit/rollback.
internal sealed class QolUpdateJournal {
    internal const string FormatName = "indica-qol-update-journal";
    public string format { get; set; }
    public int schema { get; set; }
    public string addonId { get; set; }
    public string mode { get; set; }
    public string fromVersion { get; set; }
    public string toVersion { get; set; }
    public string startedUtc { get; set; }
}

internal sealed class RetainedSnapshot {
    internal string AddonId, Version, Directory, RecordRaw;
    internal InstalledModRelease Record;

    internal string ReleaseFile { get { return Path.Combine(Directory,"release.json"); } }
    internal string FilesRoot { get { return Path.Combine(Directory,"files"); } }

    internal string FileSource(string relative) {
        string root = Path.GetFullPath(FilesRoot).TrimEnd('\\','/') + Path.DirectorySeparatorChar;
        string full = Path.GetFullPath(Path.Combine(FilesRoot,relative.Replace('/',Path.DirectorySeparatorChar)));
        if (!full.StartsWith(root,StringComparison.OrdinalIgnoreCase)) throw new QolArchiveFailure("qolErrorArchive","retained path escapes snapshot: " + relative);
        return full;
    }
}

// Transactional core for official native QoL add-on installs, updates and
// rollback. Uses built-in pinned OfficialModRelease descriptors and a local
// verified archive path only: no HTTP/URL fetch path exists here.
// Retains one previous verified managed release per add-on under
// <qol store>\retained\<id>\<version>\ (bounded), never touches user files or
// extra packs, and keeps a .partial-<id> marker + update journal fail-closed
// whenever an apply/rollback fails.
internal static class QolRecovery {
    internal const long RetentionBudgetBytes = 128L * 1024 * 1024;
    internal const long MaxArchiveBytes = 256L * 1024 * 1024;
    internal const long MaxExtractFileBytes = 128L * 1024 * 1024;
    internal const long MaxExtractTotalBytes = 256L * 1024 * 1024;
    internal const int MaxExtractFiles = 20000;
    internal const int MaxExtractEntries = 40000;

    // Test seams for simulated publish/rollback failures.
    internal static Action<string,int> PublishProbe;
    internal static Action RollbackProbe;

    internal static long ManagedBytes(OfficialModRelease release) { return release == null ? 0 : release.ManagedBytes; }
    internal static long ManagedBytes(InstalledModRelease record) { return record == null ? 0 : record.runtimeDllSize + record.runtimeDataBytes; }
    internal static bool WithinRetentionBudget(OfficialModRelease release) { return release != null && release.ManagedBytes <= RetentionBudgetBytes; }
    internal static bool WithinRetentionBudget(InstalledModRelease record) {
        if (record == null || record.files == null || record.runtimeDllSize < 0 || record.runtimeDataBytes < 0 || record.runtimeDllSize + record.runtimeDataBytes > RetentionBudgetBytes) return false;
        long total = 0;
        foreach (QolReleaseFile file in record.files) {
            if (file == null || file.size < 0 || file.size > RetentionBudgetBytes - total) return false;
            total += file.size;
        }
        return true;
    }

    internal static string NativeRoot(string store) { return Path.Combine(store,"native"); }
    internal static string UpdatesRoot(string store) { return Path.Combine(store,"updates"); }
    internal static string JournalPath(string store,string addonId) {
        CheckAddonId(addonId);
        return Path.Combine(UpdatesRoot(store),addonId + ".json");
    }
    internal static string RetainedAddonRoot(string store,string addonId) {
        CheckAddonId(addonId);
        return Path.Combine(store,"retained",addonId);
    }
    internal static string RetainedVersionDir(string store,string addonId,string version) {
        if (!OfficialModUpdates.SafeVersion(version)) throw new QolArchiveFailure("qolErrorManifest","unsafe release version: " + version);
        return Path.Combine(RetainedAddonRoot(store,addonId),version);
    }
    internal static string PartialMarker(string store,string addonId) {
        CheckAddonId(addonId);
        return Path.Combine(store,".partial-" + addonId);
    }

    internal static void CheckAddonId(string addonId) {
        if (String.IsNullOrEmpty(addonId) || addonId.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0 || addonId == "." || addonId == "..")
            throw new QolArchiveFailure("qolErrorManifest","unsafe add-on id");
    }

    internal static string RootPath(string store) {
        if (String.IsNullOrWhiteSpace(store) || !Path.IsPathRooted(store) || store.StartsWith(@"\\?\") || store.StartsWith(@"\\.\"))
            throw new QolArchiveFailure("qolErrorArchive","QoL recovery store path is not an absolute drive path");
        string full = Path.GetFullPath(store).TrimEnd('\\');
        if (full.Length <= Path.GetPathRoot(full).TrimEnd('\\').Length) throw new QolArchiveFailure("qolErrorArchive","QoL recovery store may not be a drive root");
        QolArchive.RequireNoReparse(full);
        return full;
    }

    internal static string NativePath(string store,string relative) {
        string root = Path.GetFullPath(NativeRoot(store)).TrimEnd('\\') + Path.DirectorySeparatorChar;
        string full = Path.GetFullPath(Path.Combine(NativeRoot(store),relative.Replace('/',Path.DirectorySeparatorChar)));
        if (!full.StartsWith(root,StringComparison.OrdinalIgnoreCase)) throw new QolArchiveFailure("qolErrorArchive","release path escapes native store: " + relative);
        return full;
    }

    internal static string ArchivePath(string artifact) {
        if (String.IsNullOrWhiteSpace(artifact) || !Path.IsPathRooted(artifact) || artifact.StartsWith(@"\\?\") || artifact.StartsWith(@"\\.\"))
            throw new QolArchiveFailure("qolErrorArchive","archive path is not absolute");
        string full = Path.GetFullPath(artifact);
        QolArchive.RequireNoReparse(full);
        if (!File.Exists(full)) throw new QolArchiveFailure("qolErrorArchive","archive is missing");
        return full;
    }

    internal static void ValidateRelease(OfficialModRelease release) {
        if (release == null) throw new QolArchiveFailure("qolErrorManifest","release descriptor is missing");
        CheckAddonId(release.AddonId);
        if (!OfficialModUpdates.SafeVersion(release.Version) || ReleaseNumber.Parse(release.Version) == null)
            throw new QolArchiveFailure("qolErrorManifest","release version is not a safe release number");
        OfficialModRelease pinned = OfficialModUpdates.Descriptor(release.AddonId);
        if (pinned == null || !SameRelease(release,pinned)) throw new QolArchiveFailure("qolErrorManifest","release does not match the built-in pinned official descriptor");
        if (!WithinRetentionBudget(release)) throw new QolArchiveFailure("qolErrorRetentionBudget","official release exceeds the bounded retained-release budget");
        QolArchive.ValidateItem(release.CatalogItem(),MaxArchiveBytes);
    }

    internal static bool SameRelease(OfficialModRelease a,OfficialModRelease b) {
        return String.Equals(a.AddonId,b.AddonId,StringComparison.OrdinalIgnoreCase)
            && String.Equals(a.Version,b.Version,StringComparison.Ordinal)
            && String.Equals(a.AssetName,b.AssetName,StringComparison.Ordinal)
            && String.Equals(a.AssetUrl,b.AssetUrl,StringComparison.Ordinal)
            && String.Equals(a.LicenseName,b.LicenseName,StringComparison.Ordinal)
            && a.AssetSize == b.AssetSize && String.Equals(a.AssetSha256,b.AssetSha256,StringComparison.OrdinalIgnoreCase)
            && String.Equals(a.RuntimeDll,b.RuntimeDll,StringComparison.OrdinalIgnoreCase) && a.RuntimeDllSize == b.RuntimeDllSize
            && String.Equals(a.RuntimeDllSha256,b.RuntimeDllSha256,StringComparison.OrdinalIgnoreCase)
            && String.Equals(a.RuntimeDataDir ?? "",b.RuntimeDataDir ?? "",StringComparison.OrdinalIgnoreCase)
            && a.RuntimeDataCount == b.RuntimeDataCount && a.RuntimeDataBytes == b.RuntimeDataBytes;
    }

    internal static void CheckProtectedFiles(Dictionary<string,QolArchiveFile> files) {
        foreach (string rel in files.Keys) {
            if (HomesteadSettingsPolicy.IsProtectedUserFile(rel))
                throw new QolArchiveFailure("qolErrorArchive","official release attempts to include protected user data: " + rel);
        }
    }

    internal static void CheckNoFileAncestor(string store,string relative) {
        string[] parts = relative.Split('/');
        string current = NativeRoot(store);
        for (int i = 0; i < parts.Length - 1; i++) {
            current = Path.Combine(current,parts[i]);
            if (File.Exists(current)) throw new QolArchiveFailure("qolErrorArchive","release path collides with an existing file: " + relative);
        }
    }

    internal static RecoveryManifest ManifestFromFiles(string format,string reason,string label,string addonId,Dictionary<string,QolArchiveFile> files,string createdUtc) {
        var manifest = new RecoveryManifest {
            Format = format, Version = 1, Scope = RecoveryScope.QolStore, ScopeId = addonId, CreatedUtc = createdUtc, Reason = reason, Label = label
        };
        foreach (QolArchiveFile file in files.Values.OrderBy(f => f.Rel,StringComparer.OrdinalIgnoreCase))
            manifest.Entries.Add(new RecoveryEntry { Path = file.Rel, Size = file.Size, Sha256 = file.Sha256.ToLowerInvariant() });
        string error;
        if (!ReliabilityContract.ValidManifest(manifest,out error)) throw new QolArchiveFailure("qolErrorManifest",error);
        return manifest;
    }

    internal static RecoveryManifest ManifestFromRecord(string reason,InstalledModRelease record,string createdUtc) {
        var files = new Dictionary<string,QolArchiveFile>(StringComparer.OrdinalIgnoreCase);
        foreach (QolReleaseFile file in record.files)
            files[file.path] = new QolArchiveFile { Rel = file.path, Size = file.size, Sha256 = file.sha256.ToLowerInvariant() };
        return ManifestFromFiles("indica-qol-release",reason,record.version,record.addonId,files,createdUtc);
    }

    internal static void VerifyRecordFiles(InstalledModRelease record) {
        if (record == null || !OfficialModUpdates.ValidateInstalled(record,record.addonId))
            throw new QolArchiveFailure("qolErrorManifest","installed release record is invalid");
    }

    internal static void VerifyNativeRecord(string store,InstalledModRelease record) {
        VerifyRecordFiles(record);
        foreach (QolReleaseFile file in record.files) {
            string path = NativePath(store,file.path);
            if (!File.Exists(path)) throw new QolArchiveFailure("qolErrorArchive","installed release file is missing: " + file.path);
            if (new FileInfo(path).Length != file.size) throw new QolArchiveFailure("qolErrorMismatch","installed release file size changed: " + file.path);
            string got;
            using (var stream = File.OpenRead(path)) got = Files.Hash(stream);
            if (!String.Equals(got,file.sha256,StringComparison.OrdinalIgnoreCase)) throw new QolArchiveFailure("qolErrorMismatch","installed release file hash changed: " + file.path);
        }
    }

    internal static byte[] ReadBytesOrNull(string path) {
        return File.Exists(path) ? File.ReadAllBytes(path) : null;
    }

    internal static void CopyTree(string from,string to) {
        string root = Path.GetFullPath(from).TrimEnd('\\','/');
        foreach (string entry in Files.Tree(root)) {
            if (!File.Exists(entry)) continue;
            string rel = entry.Substring(root.Length + 1);
            string target = Path.Combine(to,rel);
            string dir = Path.GetDirectoryName(target);
            if (!String.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
            File.Copy(entry,target,false);
        }
    }

    internal static void WriteBytesAtomic(string path,byte[] bytes) {
        string dir = Path.GetDirectoryName(path);
        Directory.CreateDirectory(dir);
        string temp = Files.Unique(dir);
        try {
            using (var stream = new FileStream(temp,FileMode.CreateNew,FileAccess.Write,FileShare.None)) {
                stream.Write(bytes,0,bytes.Length); stream.Flush(true);
            }
            Files.Publish(temp,path);
        } finally { if (File.Exists(temp)) File.Delete(temp); }
    }

    internal static void WriteTextAtomic(string path,string text) {
        WriteBytesAtomic(path,new UTF8Encoding(false).GetBytes(text));
    }

    internal static void PublishFile(string source,string target,int index,bool probe) {
        QolArchive.RequireNoReparse(target);
        string dir = Path.GetDirectoryName(target);
        Directory.CreateDirectory(dir);
        QolArchive.RequireNoReparse(dir);
        if (Directory.Exists(target)) throw new QolArchiveFailure("qolErrorWrite","target is a folder: " + target);
        if (probe && PublishProbe != null) PublishProbe(target,index);
        string temp = target + ".qol-" + Guid.NewGuid().ToString("N") + ".tmp";
        try {
            File.Copy(source,temp,false);
            if (File.Exists(target)) File.Replace(temp,target,null,true);
            else File.Move(temp,target);
            temp = null;
        } finally {
            if (temp != null && File.Exists(temp)) try { File.Delete(temp); } catch (Exception) { }
        }
    }

    internal static QolArchiveFailure MapException(Exception e) {
        if (e is QolArchiveFailure) return (QolArchiveFailure)e;
        if (e is IOException || e is UnauthorizedAccessException || e is Problem) return new QolArchiveFailure("qolErrorWrite",e.Message);
        if (e is InvalidDataException) return new QolArchiveFailure("qolErrorArchive",e.Message);
        return new QolArchiveFailure("qolErrorManifest",e.GetType().Name + ": " + e.Message);
    }

    internal static void RequireNoPending(string root,string addonId) {
        if (File.Exists(PartialMarker(root,addonId)) || File.Exists(JournalPath(root,addonId)))
            throw new QolArchiveFailure("qolErrorPartial",addonId + " has a pending or partial update marker/journal");
    }

    internal static InstalledModRelease ReadInstalledStrict(string store,string addonId) {
        CheckAddonId(addonId);
        string path = OfficialModUpdates.InstalledPath(store,addonId);
        if (!File.Exists(path)) return null;
        try {
            var record = Files.Json.Deserialize<InstalledModRelease>(File.ReadAllText(path,Encoding.UTF8));
            return OfficialModUpdates.ValidateInstalled(record,addonId) ? record : null;
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return null;
        }
    }

    // Finds the single retained previous release under retained\<id>\<version>\
    // and verifies its record and file bytes. Null when none is present; throws
    // fail-closed when the retained area is ambiguous or damaged.
    internal static RetainedSnapshot FindRetained(string root,string addonId) {
        string addonRoot = RetainedAddonRoot(root,addonId);
        if (!Directory.Exists(addonRoot)) return null;
        try {
            QolArchive.RequireNoReparse(addonRoot);
            string[] entries = Directory.GetFileSystemEntries(addonRoot);
            if (entries.Length == 0) return null;
            if (entries.Length != 1) throw new QolArchiveFailure("qolErrorArchive","retained area has more than one release");
            string dir = entries[0];
            if (!Directory.Exists(dir)) throw new QolArchiveFailure("qolErrorArchive","retained area contains a non-release file");
            QolArchive.RequireNoReparse(dir);
            string version = Path.GetFileName(dir);
            if (!OfficialModUpdates.SafeVersion(version)) throw new QolArchiveFailure("qolErrorArchive","retained version folder is unsafe");
            string releaseFile = Path.Combine(dir,"release.json");
            if (!File.Exists(releaseFile)) throw new QolArchiveFailure("qolErrorArchive","retained release record is missing");
            string raw = File.ReadAllText(releaseFile,Encoding.UTF8);
            InstalledModRelease record;
            try { record = Files.Json.Deserialize<InstalledModRelease>(raw); }
            catch (Exception e) { if (e is OutOfMemoryException) throw; throw new QolArchiveFailure("qolErrorManifest","retained release record is unreadable"); }
            if (record == null || !OfficialModUpdates.ValidateInstalled(record,addonId)
                || !String.Equals(record.version,version,StringComparison.Ordinal))
                throw new QolArchiveFailure("qolErrorManifest","retained release record is invalid");
            if (!WithinRetentionBudget(record)) throw new QolArchiveFailure("qolErrorRetentionBudget","retained release exceeds the bounded budget");
            string filesRoot = Path.Combine(dir,"files");
            if (!Directory.Exists(filesRoot)) throw new QolArchiveFailure("qolErrorArchive","retained release files are missing");
            QolArchive.RequireNoReparse(filesRoot);
            var expected = new Dictionary<string,QolReleaseFile>(Files.Names);
            foreach (QolReleaseFile file in record.files) expected[file.path] = file;
            string fileRoot = Path.GetFullPath(filesRoot).TrimEnd('\\');
            foreach (string entry in Files.Tree(fileRoot)) {
                if (!File.Exists(entry)) continue;
                string rel = entry.Substring(fileRoot.Length + 1).Replace('\\','/');
                QolReleaseFile pinned;
                if (!expected.TryGetValue(rel,out pinned)) throw new QolArchiveFailure("qolErrorArchive","retained release has extra files: " + rel);
                if (new FileInfo(entry).Length != pinned.size) throw new QolArchiveFailure("qolErrorMismatch","retained release file size changed: " + rel);
                string got;
                using (var stream = File.OpenRead(entry)) got = Files.Hash(stream);
                if (!String.Equals(got,pinned.sha256,StringComparison.OrdinalIgnoreCase)) throw new QolArchiveFailure("qolErrorMismatch","retained release file hash changed: " + rel);
                expected.Remove(rel);
            }
            if (expected.Count != 0) throw new QolArchiveFailure("qolErrorArchive","retained release is missing files");
            return new RetainedSnapshot { AddonId = addonId, Version = version, Directory = dir, RecordRaw = raw, Record = record };
        } catch (OutOfMemoryException) { throw; }
        catch (QolArchiveFailure) { throw; }
        catch (Problem e) { throw new QolArchiveFailure("qolErrorArchive",e.Message); }
        catch (IOException e) { throw new QolArchiveFailure("qolErrorWrite",e.Message); }
        catch (UnauthorizedAccessException e) { throw new QolArchiveFailure("qolErrorWrite",e.Message); }
    }

    internal static RetainedSnapshot InspectRetained(string store,string addonId) {
        string root = RootPath(store);
        return FindRetained(root,addonId);
    }

    internal static QolUpdateSource UpdateSource(string store,OfficialModRelease release) { return new QolUpdateSource(store,release); }
    internal static QolRollbackSource RollbackSource(string store,string addonId) { return new QolRollbackSource(store,addonId); }

    internal static void TryRemoveEmptyDirectory(string path) {
        try { if (Directory.Exists(path) && Directory.GetFileSystemEntries(path).Length == 0) Directory.Delete(path); }
        catch (Exception e) { if (e is OutOfMemoryException) throw; }
    }
}

internal sealed class QolUpdateSource : IRecoverySource {
    readonly string store;
    readonly OfficialModRelease release;
    internal QolUpdateSource(string qolStore,OfficialModRelease descriptor) { store = qolStore; release = descriptor; }
    public string Name { get { return "qol-update"; } }
    public RecoveryScope Scope { get { return RecoveryScope.QolStore; } }

    public RecoveryManifest Inspect(string artifact) {
        string root = QolRecovery.RootPath(store);
        QolRecovery.ValidateRelease(release);
        string archive = QolRecovery.ArchivePath(artifact);
        QolCatalogItem item = release.CatalogItem();
        QolArchive.VerifyArchive(archive,item);
        Dictionary<string,QolArchiveFile> files;
        try {
            files = QolArchive.InspectEntries(archive,item,QolRecovery.MaxExtractFileBytes,QolRecovery.MaxExtractTotalBytes,QolRecovery.MaxExtractFiles,QolRecovery.MaxExtractEntries);
            QolArchive.VerifyRuntime(item,files);
            QolRecovery.CheckProtectedFiles(files);
        } catch (OutOfMemoryException) { throw; }
        catch (QolArchiveFailure) { throw; }
        catch (InvalidDataException e) { throw new QolArchiveFailure("qolErrorArchive",e.Message); }
        catch (IOException e) { throw new QolArchiveFailure("qolErrorWrite",e.Message); }
        catch (UnauthorizedAccessException e) { throw new QolArchiveFailure("qolErrorWrite",e.Message); }
        string created = new DateTimeOffset(File.GetLastWriteTimeUtc(archive),TimeSpan.Zero).ToString("o");
        return QolRecovery.ManifestFromFiles("indica-qol-release","update",release.Version,release.AddonId,files,created);
    }

    public IRecoveryTransaction Prepare(string artifact) {
        string root = QolRecovery.RootPath(store);
        QolRecovery.ValidateRelease(release);
        string archive = QolRecovery.ArchivePath(artifact);
        QolRecovery.RequireNoPending(root,release.AddonId);
        string recordPath = OfficialModUpdates.InstalledPath(root,release.AddonId);
        InstalledModRelease oldRecord = QolRecovery.ReadInstalledStrict(root,release.AddonId);
        if (File.Exists(recordPath) && oldRecord == null) throw new QolArchiveFailure("qolErrorManifest","existing installed release record is invalid");
        if (oldRecord != null) {
            if (!QolRecovery.WithinRetentionBudget(oldRecord)) throw new QolArchiveFailure("qolErrorRetentionBudget","installed release exceeds the bounded retained-release budget");
            QolRecovery.VerifyNativeRecord(root,oldRecord);
            ReleaseNumber oldNumber = ReleaseNumber.Parse(oldRecord.version), newNumber = ReleaseNumber.Parse(release.Version);
            if (oldNumber == null || newNumber == null || newNumber <= oldNumber)
                throw new QolArchiveFailure("qolErrorManifest","update release must be newer than the installed release");
        }
        if (!QolRecovery.WithinRetentionBudget(release)) throw new QolArchiveFailure("qolErrorRetentionBudget","official release exceeds the bounded retained-release budget");
        QolCatalogItem item = release.CatalogItem();
        QolArchive.VerifyArchive(archive,item);
        string staging = null;
        try {
            string stagingParent = Path.Combine(root,".staging");
            Directory.CreateDirectory(stagingParent);
            QolArchive.RequireNoReparse(stagingParent);
            staging = Path.Combine(stagingParent,"update-" + release.AddonId + "-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(staging);
            QolArchive.RequireNoReparse(staging);
            string extracted = Path.Combine(staging,"extracted");
            Directory.CreateDirectory(extracted);
            QolArchive.RequireNoReparse(extracted);
            Dictionary<string,QolArchiveFile> files = QolArchive.Extract(archive,extracted,item,null,QolRecovery.MaxExtractFileBytes,QolRecovery.MaxExtractTotalBytes,QolRecovery.MaxExtractFiles,QolRecovery.MaxExtractEntries);
            QolArchive.VerifyRuntime(item,files);
            QolRecovery.CheckProtectedFiles(files);
            var oldPaths = oldRecord == null ? new HashSet<string>(Files.Names) : new HashSet<string>(oldRecord.files.Select(f => f.path),Files.Names);
            foreach (string rel in files.Keys) {
                string target = QolRecovery.NativePath(root,rel);
                QolRecovery.CheckNoFileAncestor(root,rel);
                QolArchive.RequireNoReparse(target);
                if (Directory.Exists(target)) throw new QolArchiveFailure("qolErrorArchive","release file collides with a folder: " + rel);
                if (File.Exists(target) && !oldPaths.Contains(rel))
                    throw new QolArchiveFailure("qolErrorArchive","existing unmanaged file would be overwritten: " + rel);
            }
            string beforeFiles = Path.Combine(staging,"before-files");
            byte[] beforeRaw = null;
            if (oldRecord != null) {
                if (!File.Exists(recordPath)) throw new QolArchiveFailure("qolErrorManifest","installed release record is missing");
                beforeRaw = File.ReadAllBytes(recordPath);
                Directory.CreateDirectory(beforeFiles);
                foreach (QolReleaseFile file in oldRecord.files) {
                    string source = QolRecovery.NativePath(root,file.path);
                    string dest = Path.Combine(beforeFiles,file.path.Replace('/',Path.DirectorySeparatorChar));
                    string dir = Path.GetDirectoryName(dest);
                    Directory.CreateDirectory(dir);
                    File.Copy(source,dest,false);
                }
            }
            InstalledModRelease newRecord = OfficialModUpdates.RecordFor(release,files,oldRecord);
            if (!OfficialModUpdates.ValidateInstalled(newRecord,release.AddonId)) throw new QolArchiveFailure("qolErrorManifest","new installation record failed validation");
            string newRaw = Files.Json.Serialize(newRecord);
            var sources = new Dictionary<string,string>(StringComparer.OrdinalIgnoreCase);
            foreach (QolReleaseFile file in newRecord.files)
                sources[file.path] = Path.Combine(extracted,file.path.Replace('/',Path.DirectorySeparatorChar));
            var transaction = new QolRecoveryTransaction(root,release.AddonId,release,oldRecord,beforeRaw,newRecord,newRaw,sources,staging,beforeFiles,true,null);
            staging = null;
            return transaction;
        } catch (OutOfMemoryException) { throw; }
        catch (QolArchiveFailure) { throw; }
        catch (Exception e) { throw QolRecovery.MapException(e); }
        finally { if (staging != null) QolArchive.Cleanup(staging); }
    }
}

internal sealed class QolRollbackSource : IRecoverySource {
    readonly string store, addonId;
    internal QolRollbackSource(string qolStore,string id) { store = qolStore; addonId = id; }
    public string Name { get { return "qol-rollback"; } }
    public RecoveryScope Scope { get { return RecoveryScope.QolStore; } }

    public RecoveryManifest Inspect(string artifact) {
        string root = QolRecovery.RootPath(store);
        QolRecovery.CheckAddonId(addonId);
        RetainedSnapshot previous = QolRecovery.FindRetained(root,addonId);
        if (previous == null) throw new QolArchiveFailure("qolErrorArchive","no retained previous release is present");
        string created = new DateTimeOffset(File.GetLastWriteTimeUtc(previous.ReleaseFile),TimeSpan.Zero).ToString("o");
        return QolRecovery.ManifestFromRecord("rollback",previous.Record,created);
    }

    public IRecoveryTransaction Prepare(string artifact) {
        string root = QolRecovery.RootPath(store);
        QolRecovery.CheckAddonId(addonId);
        QolRecovery.RequireNoPending(root,addonId);
        RetainedSnapshot previous = QolRecovery.FindRetained(root,addonId);
        if (previous == null) throw new QolArchiveFailure("qolErrorArchive","no retained previous release is present");
        string recordPath = OfficialModUpdates.InstalledPath(root,addonId);
        InstalledModRelease current = QolRecovery.ReadInstalledStrict(root,addonId);
        if (File.Exists(recordPath) && current == null) throw new QolArchiveFailure("qolErrorManifest","current installed release record is invalid");
        if (current == null) throw new QolArchiveFailure("qolErrorManifest","current installed release record is missing");
        if (!QolRecovery.WithinRetentionBudget(current)) throw new QolArchiveFailure("qolErrorRetentionBudget","current release exceeds the bounded retained-release budget");
        QolRecovery.VerifyNativeRecord(root,current);
        if (String.Equals(previous.Record.version,current.version,StringComparison.Ordinal))
            throw new QolArchiveFailure("qolErrorManifest","retained previous release matches the installed version");
        var currentPaths = new HashSet<string>(current.files.Select(f => f.path),Files.Names);
        foreach (QolReleaseFile file in previous.Record.files) {
            string target = QolRecovery.NativePath(root,file.path);
            QolRecovery.CheckNoFileAncestor(root,file.path);
            QolArchive.RequireNoReparse(target);
            if (Directory.Exists(target)) throw new QolArchiveFailure("qolErrorArchive","rollback target is a folder: " + file.path);
            if (File.Exists(target) && !currentPaths.Contains(file.path))
                throw new QolArchiveFailure("qolErrorArchive","rollback would overwrite an unmanaged user file: " + file.path);
        }
        string staging = null;
        try {
            string stagingParent = Path.Combine(root,".staging");
            Directory.CreateDirectory(stagingParent);
            QolArchive.RequireNoReparse(stagingParent);
            staging = Path.Combine(stagingParent,"rollback-" + addonId + "-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(staging);
            QolArchive.RequireNoReparse(staging);
            string beforeFiles = Path.Combine(staging,"before-files");
            Directory.CreateDirectory(beforeFiles);
            foreach (QolReleaseFile file in current.files) {
                string source = QolRecovery.NativePath(root,file.path);
                string dest = Path.Combine(beforeFiles,file.path.Replace('/',Path.DirectorySeparatorChar));
                string dir = Path.GetDirectoryName(dest);
                Directory.CreateDirectory(dir);
                File.Copy(source,dest,false);
            }
            byte[] beforeRaw = File.ReadAllBytes(recordPath);
            var sources = new Dictionary<string,string>(StringComparer.OrdinalIgnoreCase);
            foreach (QolReleaseFile file in previous.Record.files) sources[file.path] = previous.FileSource(file.path);
            var transaction = new QolRecoveryTransaction(root,addonId,null,current,beforeRaw,previous.Record,previous.RecordRaw,sources,staging,beforeFiles,false,previous.Directory);
            staging = null;
            return transaction;
        } catch (OutOfMemoryException) { throw; }
        catch (QolArchiveFailure) { throw; }
        catch (Exception e) { throw QolRecovery.MapException(e); }
        finally { if (staging != null) QolArchive.Cleanup(staging); }
    }
}

internal sealed class QolRecoveryTransaction : IRecoveryTransaction {
    readonly string store, addonId, staging, beforeFiles;
    readonly OfficialModRelease targetRelease; // non-null for update
    readonly InstalledModRelease beforeRecord, targetRecord;
    readonly byte[] beforeRaw;
    readonly string targetRawText;
    readonly Dictionary<string,string> targetSources;
    readonly bool updateMode;
    readonly string rollbackSnapshotDir;
    string retainedCreatedDir;
    bool applied, committed;

    internal QolRecoveryTransaction(string qolStore,string id,OfficialModRelease release,InstalledModRelease before,byte[] beforeBytes,
        InstalledModRelease target,string targetText,Dictionary<string,string> sources,string stagingDir,string beforeDir,bool isUpdate,string rollbackSourceDir) {
        store = qolStore; addonId = id; targetRelease = release; beforeRecord = before; beforeRaw = beforeBytes;
        targetRecord = target; targetRawText = targetText; targetSources = sources; staging = stagingDir; beforeFiles = beforeDir;
        updateMode = isUpdate; rollbackSnapshotDir = rollbackSourceDir;
    }
    public bool Applied { get { return applied; } }

    public void Apply() {
        if (committed) throw new InvalidOperationException("transaction already committed");
        if (applied) throw new InvalidOperationException("transaction already applied");
        applied = true;
        try {
            Directory.CreateDirectory(QolRecovery.NativeRoot(store));
            QolArchive.RequireNoReparse(QolRecovery.NativeRoot(store));
            var journal = new QolUpdateJournal {
                format = QolUpdateJournal.FormatName, schema = 1, addonId = addonId, mode = updateMode ? "update" : "rollback",
                fromVersion = beforeRecord == null ? "" : beforeRecord.version, toVersion = targetRecord.version,
                startedUtc = DateTime.UtcNow.ToString("o")
            };
            QolRecovery.WriteTextAtomic(QolRecovery.JournalPath(store,addonId),Files.Json.Serialize(journal));
            Files.WriteAtomic(QolRecovery.PartialMarker(store,addonId),addonId + " " + targetRecord.version + " " + DateTime.UtcNow.ToString("o"));
            int index = 0;
            foreach (string rel in targetRecord.files.Select(f => f.path).OrderBy(p => p,StringComparer.OrdinalIgnoreCase)) {
                string source;
                if (!targetSources.TryGetValue(rel,out source) || !File.Exists(source))
                    throw new QolArchiveFailure("qolErrorArchive","release source file is missing: " + rel);
                string target = QolRecovery.NativePath(store,rel);
                QolRecovery.PublishFile(source,target,index++,true);
            }
            var targetPaths = new HashSet<string>(targetRecord.files.Select(f => f.path),Files.Names);
            if (beforeRecord != null) {
                foreach (QolReleaseFile file in beforeRecord.files) {
                    if (targetPaths.Contains(file.path)) continue;
                    string target = QolRecovery.NativePath(store,file.path);
                    if (!File.Exists(target)) continue;
                    if (new FileInfo(target).Length != file.size)
                        throw new QolArchiveFailure("qolErrorMismatch","old managed file size changed during update: " + file.path);
                    string got;
                    using (var stream = File.OpenRead(target)) got = Files.Hash(stream);
                    if (!String.Equals(got,file.sha256,StringComparison.OrdinalIgnoreCase))
                        throw new QolArchiveFailure("qolErrorMismatch","old managed file hash changed during update: " + file.path);
                    File.Delete(target);
                }
            }
            QolRecovery.WriteTextAtomic(OfficialModUpdates.InstalledPath(store,addonId),targetRawText);
        } catch (OutOfMemoryException) { throw; }
        catch (QolArchiveFailure) { throw; }
        catch (Exception e) { throw QolRecovery.MapException(e); }
    }

    void RestoreBefore() {
        var targetPaths = new HashSet<string>(targetRecord.files.Select(f => f.path),Files.Names);
        var beforePaths = beforeRecord == null ? new HashSet<string>(Files.Names) : new HashSet<string>(beforeRecord.files.Select(f => f.path),Files.Names);
        var all = new HashSet<string>(targetPaths,Files.Names);
        foreach (string path in beforePaths) all.Add(path);
        int index = 0;
        foreach (string rel in all.OrderBy(p => p,StringComparer.OrdinalIgnoreCase)) {
            string target = QolRecovery.NativePath(store,rel);
            if (beforePaths.Contains(rel)) {
                string source = Path.Combine(beforeFiles,rel.Replace('/',Path.DirectorySeparatorChar));
                if (!File.Exists(source)) throw new QolArchiveFailure("qolErrorArchive","pre-apply backup file is missing: " + rel);
                QolRecovery.PublishFile(source,target,index++,false);
            } else if (File.Exists(target)) {
                File.Delete(target);
            }
        }
        string recordPath = OfficialModUpdates.InstalledPath(store,addonId);
        if (beforeRaw != null) QolRecovery.WriteBytesAtomic(recordPath,beforeRaw);
        else if (File.Exists(recordPath)) File.Delete(recordPath);
    }

    public void Rollback() {
        if (!applied) return;
        string marker = QolRecovery.PartialMarker(store,addonId);
        string journal = QolRecovery.JournalPath(store,addonId);
        try {
            if (QolRecovery.RollbackProbe != null) QolRecovery.RollbackProbe();
            RestoreBefore();
            if (!String.IsNullOrEmpty(retainedCreatedDir) && Directory.Exists(retainedCreatedDir)) {
                QolArchive.RequireNoReparse(retainedCreatedDir);
                Files.RemoveTree(retainedCreatedDir);
                retainedCreatedDir = null;
            }
            if (File.Exists(journal)) File.Delete(journal);
            if (File.Exists(marker)) File.Delete(marker);
            applied = false;
            if (Directory.Exists(staging)) QolArchive.Cleanup(staging);
        } catch (OutOfMemoryException) { throw; }
        catch (QolArchiveFailure) { throw; }
        catch (Exception e) {
            QolArchiveFailure mapped = QolRecovery.MapException(e);
            throw new QolArchiveFailure(mapped.Key,"rollback failed: " + mapped.Message);
        }
    }

    public void Commit() {
        if (!applied || committed) throw new InvalidOperationException("transaction is not applied");
        string marker = QolRecovery.PartialMarker(store,addonId);
        string journal = QolRecovery.JournalPath(store,addonId);
        try {
            if (updateMode) {
                if (beforeRecord != null) {
                    if (beforeRaw == null) throw new QolArchiveFailure("qolErrorArchive","pre-apply installation record bytes are missing");
                    string addonRoot = QolRecovery.RetainedAddonRoot(store,addonId);
                    Directory.CreateDirectory(addonRoot);
                    QolArchive.RequireNoReparse(addonRoot);
                    foreach (string entry in Directory.GetFileSystemEntries(addonRoot)) {
                        QolArchive.RequireNoReparse(entry);
                        if (Directory.Exists(entry)) Files.RemoveTree(entry);
                        else File.Delete(entry);
                    }
                    string stagedRetained = Path.Combine(staging,"retained-previous");
                    string stagedFiles = Path.Combine(stagedRetained,"files");
                    Directory.CreateDirectory(stagedFiles);
                    QolRecovery.CopyTree(beforeFiles,stagedFiles);
                    QolRecovery.WriteBytesAtomic(Path.Combine(stagedRetained,"release.json"),beforeRaw);
                    string finalDir = QolRecovery.RetainedVersionDir(store,addonId,beforeRecord.version);
                    Directory.Move(stagedRetained,finalDir);
                    retainedCreatedDir = finalDir;
                }
            } else {
                if (!String.IsNullOrEmpty(rollbackSnapshotDir) && Directory.Exists(rollbackSnapshotDir)) {
                    QolArchive.RequireNoReparse(rollbackSnapshotDir);
                    Files.RemoveTree(rollbackSnapshotDir);
                }
                QolRecovery.TryRemoveEmptyDirectory(QolRecovery.RetainedAddonRoot(store,addonId));
                QolRecovery.TryRemoveEmptyDirectory(Path.Combine(store,"retained"));
            }
            if (File.Exists(journal)) File.Delete(journal);
            if (File.Exists(marker)) File.Delete(marker);
            applied = false; committed = true; retainedCreatedDir = null;
            if (Directory.Exists(staging)) QolArchive.Cleanup(staging);
        } catch (OutOfMemoryException) { throw; }
        catch (QolArchiveFailure) { throw; }
        catch (Exception e) { throw QolRecovery.MapException(e); }
    }
}
}
