// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Text;

namespace Coroq {
// Synthetic checks for the verified installation record wired into
// QolCatalog/QolStore.Health: matching descriptor pin verification, legacy
// 0.3.3 stores without a record, invalid/mismatched records, .partial
// fail-closed markers and read-only behavior. No live store or network.
internal static class QolHealthChecks {
    const string HomesteadLicense = "Homestead license (personal play and share links only)";

    static void Need(bool ok,string what) {
        if (!ok) throw new InvalidOperationException("qolHealth: " + what);
    }

    static string Sha(byte[] bytes) {
        using (var stream = new MemoryStream(bytes)) return Files.Hash(stream);
    }

    static byte[] Bytes(string text) { return Encoding.UTF8.GetBytes(text); }

    static void MakeZip(string path,List<KeyValuePair<string,byte[]>> entries) {
        string dir = Path.GetDirectoryName(path);
        if (!String.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
        using (var stream = new FileStream(path,FileMode.Create,FileAccess.Write,FileShare.None))
        using (var zip = new ZipArchive(stream,ZipArchiveMode.Create)) {
            foreach (var pair in entries.OrderBy(e => e.Key,StringComparer.OrdinalIgnoreCase)) {
                ZipArchiveEntry entry = zip.CreateEntry(pair.Key,CompressionLevel.Optimal);
                using (var output = entry.Open()) output.Write(pair.Value,0,pair.Value.Length);
            }
        }
    }

    static OfficialModRelease BuildRelease(ReliabilityFixture fx,string addonId,string version,string zipRel,byte[] dllBytes,
        List<KeyValuePair<string,byte[]>> dataFiles) {
        string dllName = addonId == Qol.MotelsId ? Qol.MotelsDll : Qol.HomesteadDll;
        var entries = new List<KeyValuePair<string,byte[]>>();
        entries.Add(new KeyValuePair<string,byte[]>(dllName,dllBytes));
        int dataCount = 0; long dataBytes = 0;
        if (dataFiles != null) {
            foreach (var pair in dataFiles) {
                entries.Add(pair);
                dataCount++;
                dataBytes += pair.Value.Length;
            }
        }
        string zipPath = fx.Resolve(zipRel);
        MakeZip(zipPath,entries);
        byte[] archive = File.ReadAllBytes(zipPath);
        return new OfficialModRelease {
            AddonId = addonId,
            RowId = addonId == Qol.MotelsId ? "qol.leonida_motels" : "qol.homestead",
            Name = addonId == Qol.MotelsId ? "Leonida Motels" : "Homestead",
            Version = version,
            AssetName = "test-" + addonId + "-" + version + ".zip",
            AssetUrl = addonId == Qol.MotelsId ? QolCatalog.MotelsOfficialUrl : QolCatalog.HomesteadOfficialUrl,
            LicenseName = addonId == Qol.MotelsId ? "All rights reserved" : HomesteadLicense,
            AssetSize = archive.Length, AssetSha256 = Sha(archive),
            RuntimeDll = dllName, RuntimeDllSize = dllBytes.Length, RuntimeDllSha256 = Sha(dllBytes),
            RuntimeDataDir = addonId == Qol.HomesteadId ? Qol.HomesteadData : null,
            RuntimeDataCount = dataCount, RuntimeDataBytes = dataBytes
        };
    }

    static QolBuiltInPin PinOf(OfficialModRelease r) {
        return new QolBuiltInPin {
            Id = r.AddonId, AssetSize = r.AssetSize, AssetSha256 = r.AssetSha256,
            RuntimeDll = r.RuntimeDll, RuntimeDllSize = r.RuntimeDllSize, RuntimeDllSha256 = r.RuntimeDllSha256,
            RuntimeDataDir = r.RuntimeDataDir, RuntimeDataCount = r.RuntimeDataCount, RuntimeDataBytes = r.RuntimeDataBytes
        };
    }

    static void Activate(params OfficialModRelease[] releases) {
        var pins = new Dictionary<string,QolBuiltInPin>(Files.Names);
        var descriptors = new Dictionary<string,OfficialModRelease>(Files.Names);
        foreach (OfficialModRelease release in releases) {
            pins[release.AddonId] = PinOf(release);
            descriptors[release.AddonId] = release;
        }
        QolCatalog.TestPins = pins;
        OfficialModUpdates.TestDescriptors = descriptors;
        QolCatalog.ResetCache();
    }

    static void WriteManifest(string path,OfficialModRelease release) {
        var runtime = new ArrayList();
        runtime.Add(new Dictionary<string,object> { { "path",release.RuntimeDll }, { "size",release.RuntimeDllSize }, { "sha256",release.RuntimeDllSha256 } });
        if (!String.IsNullOrEmpty(release.RuntimeDataDir))
            runtime.Add(new Dictionary<string,object> { { "path",release.RuntimeDataDir + "/" }, { "file_count",release.RuntimeDataCount }, { "total_bytes",release.RuntimeDataBytes } });
        var entry = new Dictionary<string,object> {
            { "id",release.AddonId }, { "name",release.Name }, { "version",release.Version }, { "default_enabled",false },
            { "license",new Dictionary<string,object> { { "name",release.LicenseName } } },
            { "official",new Dictionary<string,object> {
                { "asset_url",release.AssetUrl }, { "asset_name",release.AssetName }, { "asset_size",release.AssetSize }, { "asset_sha256",release.AssetSha256 } } },
            { "download",new Dictionary<string,object> {
                { "filename",release.AssetName }, { "expected_size",release.AssetSize }, { "expected_sha256",release.AssetSha256 }, { "runtime_files",runtime } } }
        };
        var entries = new ArrayList(); entries.Add(entry);
        var doc = new Dictionary<string,object> {
            { "schema",1 }, { "files",new ArrayList() }, { "components",new ArrayList() },
            { "download_only",new Dictionary<string,object> { { "entries",entries } } }
        };
        string dir = Path.GetDirectoryName(path);
        if (!String.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
        File.WriteAllText(path,Files.Json.Serialize(doc),new UTF8Encoding(false));
    }

    static void WriteState(string store,bool homesteadEnabled,bool motelsEnabled) {
        string items = "{\"id\":\"fairraces\",\"enabled\":false},{\"id\":\"kerosene\",\"enabled\":false},{\"id\":\"spotify_radio\",\"enabled\":false},"
            + "{\"id\":\"leonida_motels\",\"enabled\":" + (motelsEnabled ? "true" : "false") + "},"
            + "{\"id\":\"homestead\",\"enabled\":" + (homesteadEnabled ? "true" : "false") + "}";
        Directory.CreateDirectory(store);
        File.WriteAllText(Path.Combine(store,"state.json"),"{\"schema\":1,\"items\":[" + items + "]}",new UTF8Encoding(false));
    }

    static QolSnapshot RefreshReadOnly(string store,string home) {
        Qol.StoreOverride = store;
        QolCatalog.ResetCache();
        QolJobs.Reset();
        return QolStore.Refresh(false,home,false);
    }

    static void InstallFresh(string store,OfficialModRelease release,string zipPath) {
        IRecoveryTransaction txn = QolRecovery.UpdateSource(store,release).Prepare(zipPath);
        txn.Apply();
        txn.Commit();
        Need(!txn.Applied,"fresh install transaction committed");
    }

    static void TestMatchingRecord(string parent) {
        using (var fx = new ReliabilityFixture(parent,"matching")) {
            string store = fx.QolStore, manifest = fx.Resolve("manifest.json");
            Qol.ManifestOverride = manifest; Qol.SeedOverride = fx.Resolve("seed");
            byte[] dll = Bytes("synthetic homestead 0.4.1 dll");
            byte[] dataA = Bytes("data-a-041");
            byte[] dataB = Bytes("data-b-041");
            byte[] readme = Bytes("Homestead 0.4.1 readme");
            var dataFiles = new List<KeyValuePair<string,byte[]>> {
                new KeyValuePair<string,byte[]>("Homestead/data/a.bin",dataA),
                new KeyValuePair<string,byte[]>("Homestead/data/b.bin",dataB),
                new KeyValuePair<string,byte[]>("Homestead/README.md",readme)
            };
            OfficialModRelease release = BuildRelease(fx,Qol.HomesteadId,"0.4.1","archives/homestead-041.zip",dll,dataFiles);
            Activate(release);
            WriteManifest(manifest,release);
            InstallFresh(store,release,fx.Resolve("archives/homestead-041.zip"));
            WriteState(store,true,false);
            string native = Path.Combine(store,"native");
            fx.WriteText(Path.Combine(native,Qol.HomesteadData,"homestead-settings.tsv"),"controller_shortcut=Off\n");
            fx.WriteText(Path.Combine(native,Qol.HomesteadData,"Christmas-1.hsp"),"christmas pack bytes");
            fx.WriteText(Path.Combine(native,Qol.HomesteadData,"logs","main.log"),"log\n");
            string recordPath = OfficialModUpdates.InstalledPath(store,Qol.HomesteadId);
            byte[] recordBefore = File.ReadAllBytes(recordPath);
            string digestBefore = fx.DigestText(store);
            Need(!Directory.Exists(Path.Combine(store,"live")),"fixture starts without a live folder");

            QolSnapshot snap = RefreshReadOnly(store,fx.Home);
            QolStatus status = snap.Get(Qol.HomesteadId);
            Need(status != null && status.Enabled && status.Installed && status.Healthy && status.ErrorKey == null,
                "matching installation record verifies all managed files as healthy");
            Need(fx.DigestText(store) == digestBefore && File.ReadAllBytes(recordPath).SequenceEqual(recordBefore),
                "health refresh with matching record is read-only");
            Need(!Directory.Exists(Path.Combine(store,"live")) && !File.Exists(QolRecovery.JournalPath(store,Qol.HomesteadId))
                && !File.Exists(QolRecovery.PartialMarker(store,Qol.HomesteadId)),"health refresh creates no live/journal/marker files");
            InstalledModRelease verified = QolCatalog.VerifiedInstalledRecord(store,snap.Catalog.ById[Qol.HomesteadId]);
            Need(verified != null && verified.version == "0.4.1","QolCatalog exposes the matching verified record");

            // Extra user files in Homestead stay tolerated; a managed non-DLL file must match its record pin.
            fx.WriteText(Path.Combine(native,Qol.HomesteadData,"extra-pack","user.pak"),"user pack\n");
            string readmePath = Path.Combine(native,Qol.HomesteadData,"README.md");
            File.WriteAllBytes(readmePath,Bytes("tampered readme"));
            digestBefore = fx.DigestText(store);
            snap = RefreshReadOnly(store,fx.Home);
            status = snap.Get(Qol.HomesteadId);
            Need(status != null && status.Installed && !status.Healthy && status.ErrorKey == "qolStatusDamaged",
                "tampered managed record file is Damaged while matching record is active");
            Need(fx.DigestText(store) == digestBefore,"damaged health check is read-only");
            File.WriteAllBytes(readmePath,readme);
            Need(RefreshReadOnly(store,fx.Home).Get(Qol.HomesteadId).Healthy,"restored managed file is healthy again");

            // .partial marker fails closed even with valid record and healthy files.
            File.WriteAllText(QolRecovery.PartialMarker(store,Qol.HomesteadId),"partial update");
            snap = RefreshReadOnly(store,fx.Home);
            status = snap.Get(Qol.HomesteadId);
            Need(status != null && status.Installed && !status.Healthy && status.ErrorKey == "qolStatusDamaged"
                && File.Exists(QolRecovery.PartialMarker(store,Qol.HomesteadId)),".partial marker stays fail-closed and is not cleared by health");
            File.Delete(QolRecovery.PartialMarker(store,Qol.HomesteadId));
            Need(RefreshReadOnly(store,fx.Home).Get(Qol.HomesteadId).Healthy,"healthy returns after partial marker is cleared");

            // Invalid record falls back to built-in catalog pins without rewriting/deleting the record.
            File.WriteAllText(recordPath,"{ not a record");
            byte[] invalidBytes = File.ReadAllBytes(recordPath);
            snap = RefreshReadOnly(store,fx.Home);
            status = snap.Get(Qol.HomesteadId);
            Need(status != null && status.Healthy && QolCatalog.VerifiedInstalledRecord(store,snap.Catalog.ById[Qol.HomesteadId]) == null,
                "invalid record is ignored and health falls back to matching catalog pins");
            Need(File.ReadAllBytes(recordPath).SequenceEqual(invalidBytes),"invalid record is left untouched by health");
            File.WriteAllBytes(recordPath,recordBefore);
            Need(RefreshReadOnly(store,fx.Home).Get(Qol.HomesteadId).Healthy,"valid record restored");

            // Missing manifest keeps existing manifest-missing behavior even with a matching record.
            string oldManifest = Qol.ManifestOverride;
            Qol.ManifestOverride = fx.Resolve("missing-manifest.json");
            QolCatalog.ResetCache();
            snap = RefreshReadOnly(store,fx.Home);
            status = snap.Get(Qol.HomesteadId);
            Need(status != null && status.Installed && !status.Healthy && status.ErrorKey == "qolStatusManifestMissing",
                "missing manifest keeps the existing manifest-missing health behavior");
            Qol.ManifestOverride = oldManifest;
            QolCatalog.ResetCache();
            Need(RefreshReadOnly(store,fx.Home).Get(Qol.HomesteadId).Healthy,"valid manifest + record healthy again");
        }
    }

    static InstalledModRelease OldMismatchedRecord(byte[] oldDll,byte[] oldA,byte[] oldB,byte[] oldArchive) {
        var record = new InstalledModRelease {
            format = InstalledModRelease.FormatName, schema = InstalledModRelease.FormatSchema,
            addonId = Qol.HomesteadId, version = "0.4.0",
            archiveSize = oldArchive.Length, archiveSha256 = Sha(oldArchive),
            sourceUrl = QolCatalog.HomesteadOfficialUrl, licenseName = HomesteadLicense,
            runtimeDll = Qol.HomesteadDll, runtimeDllSize = oldDll.Length, runtimeDllSha256 = Sha(oldDll),
            runtimeDataDir = Qol.HomesteadData, runtimeDataCount = 2, runtimeDataBytes = oldA.Length + oldB.Length,
            provenanceVerified = true, licenseVerified = true,
            files = new List<QolReleaseFile> {
                new QolReleaseFile { path = Qol.HomesteadDll, size = oldDll.Length, sha256 = Sha(oldDll) },
                new QolReleaseFile { path = "Homestead/data/a.bin", size = oldA.Length, sha256 = Sha(oldA) },
                new QolReleaseFile { path = "Homestead/data/b.bin", size = oldB.Length, sha256 = Sha(oldB) }
            }
        };
        return record;
    }

    static void TestLegacyFallback(string parent) {
        using (var fx = new ReliabilityFixture(parent,"legacy")) {
            string store = fx.QolStore, manifest = fx.Resolve("manifest.json");
            Qol.ManifestOverride = manifest; Qol.SeedOverride = fx.Resolve("seed");
            byte[] dll = Bytes("legacy homestead 0.4.1 dll");
            byte[] dataA = Bytes("legacy data a");
            byte[] dataB = Bytes("legacy data b");
            byte[] readme = Bytes("legacy readme");
            var dataFiles = new List<KeyValuePair<string,byte[]>> {
                new KeyValuePair<string,byte[]>("Homestead/data/a.bin",dataA),
                new KeyValuePair<string,byte[]>("Homestead/data/b.bin",dataB),
                new KeyValuePair<string,byte[]>("Homestead/README.md",readme)
            };
            OfficialModRelease release = BuildRelease(fx,Qol.HomesteadId,"0.4.1","archives/homestead-041.zip",dll,dataFiles);
            Activate(release);
            WriteManifest(manifest,release);
            string native = Path.Combine(store,"native");
            Directory.CreateDirectory(Path.Combine(native,Qol.HomesteadData,"data"));
            File.WriteAllBytes(Path.Combine(native,Qol.HomesteadDll),dll);
            File.WriteAllBytes(Path.Combine(native,Qol.HomesteadData,"data","a.bin"),dataA);
            File.WriteAllBytes(Path.Combine(native,Qol.HomesteadData,"data","b.bin"),dataB);
            File.WriteAllBytes(Path.Combine(native,Qol.HomesteadData,"README.md"),readme);
            WriteState(store,true,false);
            Need(!Directory.Exists(Path.Combine(store,"installed")),"legacy store has no installed record");
            string digest = fx.DigestText(store);

            QolSnapshot snap = RefreshReadOnly(store,fx.Home);
            QolStatus status = snap.Get(Qol.HomesteadId);
            Need(status != null && status.Healthy && QolCatalog.VerifiedInstalledRecord(store,snap.Catalog.ById[Qol.HomesteadId]) == null,
                "legacy 0.3.3-style store without record stays healthy via built-in catalog pins");
            Need(fx.DigestText(store) == digest && !Directory.Exists(Path.Combine(store,"installed")),
                "legacy health refresh creates no installed record or other files");

            byte[] oldDll = Bytes("old 0.4.0 dll"), oldA = Bytes("old a"), oldB = Bytes("old b");
            byte[] oldArchive = Bytes("old archive bytes");
            string oldDllPath = Path.Combine(native,Qol.HomesteadDll);
            File.WriteAllBytes(oldDllPath,oldDll);
            File.WriteAllBytes(Path.Combine(native,Qol.HomesteadData,"data","a.bin"),oldA);
            File.WriteAllBytes(Path.Combine(native,Qol.HomesteadData,"data","b.bin"),oldB);
            string recordPath = OfficialModUpdates.InstalledPath(store,Qol.HomesteadId);
            Directory.CreateDirectory(Path.GetDirectoryName(recordPath));
            string oldRecordText = Files.Json.Serialize(OldMismatchedRecord(oldDll,oldA,oldB,oldArchive));
            File.WriteAllText(recordPath,oldRecordText,new UTF8Encoding(false));
            byte[] oldRecordBytes = File.ReadAllBytes(recordPath);
            Need(QolCatalog.VerifiedInstalledRecord(store,snap.Catalog.ById[Qol.HomesteadId]) == null,
                "old-version record does not match the current official descriptor");
            digest = fx.DigestText(store);
            snap = RefreshReadOnly(store,fx.Home);
            status = snap.Get(Qol.HomesteadId);
            Need(status != null && !status.Healthy && status.ErrorKey == "qolStatusDamaged",
                "old files under new catalog pins stay Damaged when record mismatches the current descriptor");
            Need(fx.DigestText(store) == digest && File.ReadAllBytes(recordPath).SequenceEqual(oldRecordBytes),
                "mismatched old record is left untouched by fallback health");

            // Restore current managed files; mismatched record is still ignored and catalog pins heal health.
            File.WriteAllBytes(oldDllPath,dll);
            File.WriteAllBytes(Path.Combine(native,Qol.HomesteadData,"data","a.bin"),dataA);
            File.WriteAllBytes(Path.Combine(native,Qol.HomesteadData,"data","b.bin"),dataB);
            File.WriteAllBytes(Path.Combine(native,Qol.HomesteadData,"README.md"),readme);
            Need(RefreshReadOnly(store,fx.Home).Get(Qol.HomesteadId).Healthy,
                "matching catalog pins remain healthy despite an older mismatched record");
            Need(File.ReadAllBytes(recordPath).SequenceEqual(oldRecordBytes),"mismatched record remains unmodified");

            // Invalid JSON record also falls back to catalog pins.
            File.WriteAllText(recordPath,"{ broken");
            Need(RefreshReadOnly(store,fx.Home).Get(Qol.HomesteadId).Healthy,"invalid record falls back to catalog pins");

            // Legacy partial marker is fail-closed without a record.
            File.WriteAllText(QolRecovery.PartialMarker(store,Qol.HomesteadId),"partial");
            status = RefreshReadOnly(store,fx.Home).Get(Qol.HomesteadId);
            Need(status != null && !status.Healthy && status.ErrorKey == "qolStatusDamaged","partial marker is Damaged on legacy store");
            File.Delete(QolRecovery.PartialMarker(store,Qol.HomesteadId));
            Need(RefreshReadOnly(store,fx.Home).Get(Qol.HomesteadId).Healthy,"legacy store heals after partial marker removal");
        }
    }

    static void TestMotelsRecord(string parent) {
        using (var fx = new ReliabilityFixture(parent,"motels")) {
            string store = fx.QolStore, manifest = fx.Resolve("manifest.json");
            Qol.ManifestOverride = manifest; Qol.SeedOverride = fx.Resolve("seed");
            byte[] dll = Bytes("synthetic motels 0.8.0 dll");
            OfficialModRelease release = BuildRelease(fx,Qol.MotelsId,"0.8.0","archives/motels-080.zip",dll,null);
            Activate(release);
            WriteManifest(manifest,release);
            InstallFresh(store,release,fx.Resolve("archives/motels-080.zip"));
            WriteState(store,false,true);
            fx.WriteText(Path.Combine(store,"native","Motels.ini"),"user=1\n");
            string recordPath = OfficialModUpdates.InstalledPath(store,Qol.MotelsId);
            byte[] recordBefore = File.ReadAllBytes(recordPath);
            string digest = fx.DigestText(store);
            QolSnapshot snap = RefreshReadOnly(store,fx.Home);
            QolStatus status = snap.Get(Qol.MotelsId);
            Need(status != null && status.Enabled && status.Installed && status.Healthy
                && QolCatalog.VerifiedInstalledRecord(store,snap.Catalog.ById[Qol.MotelsId]) != null,
                "Motels matching record verifies the no-data-folder release as healthy");
            Need(fx.DigestText(store) == digest && File.ReadAllBytes(recordPath).SequenceEqual(recordBefore),"Motels health refresh is read-only");
            string dllPath = Path.Combine(store,"native",Qol.MotelsDll);
            File.WriteAllBytes(dllPath,Bytes("tampered motels"));
            status = RefreshReadOnly(store,fx.Home).Get(Qol.MotelsId);
            Need(status != null && !status.Healthy && status.ErrorKey == "qolStatusDamaged","tampered Motels DLL is Damaged under matching record");
            File.WriteAllBytes(dllPath,dll);
            Need(RefreshReadOnly(store,fx.Home).Get(Qol.MotelsId).Healthy,"restored Motels DLL is healthy again");
        }
    }

    internal static void Run(string root) {
        Need(!String.IsNullOrEmpty(root) && Path.IsPathRooted(root),"test root is rooted");
        string parent = Path.Combine(root,"qol-health");
        Directory.CreateDirectory(parent);
        string oldStore = Qol.StoreOverride, oldSeed = Qol.SeedOverride, oldManifest = Qol.ManifestOverride;
        Dictionary<string,QolBuiltInPin> oldPins = QolCatalog.TestPins;
        Dictionary<string,OfficialModRelease> oldDescriptors = OfficialModUpdates.TestDescriptors;
        try {
            TestMatchingRecord(parent);
            TestLegacyFallback(parent);
            TestMotelsRecord(parent);
        } finally {
            Qol.StoreOverride = oldStore; Qol.SeedOverride = oldSeed; Qol.ManifestOverride = oldManifest;
            QolCatalog.TestPins = oldPins;
            OfficialModUpdates.TestDescriptors = oldDescriptors;
            QolCatalog.ResetCache();
            QolJobs.Reset();
        }
        Console.WriteLine("qolHealth: verified installation record matched to built-in official descriptor for full managed file health; legacy 0.3.3 stores, invalid/mismatched records fallback, .partial fail-closed markers, missing manifest and read-only refresh checked");
    }
}
}
