// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Text;

namespace Coroq {
// Synthetic checks for the opt-in official add-on update core: archive
// extraction/inspection, injected official source validation, explicit gate,
// read-only preflight, transactional update/rollback, bounded retention and
// Homestead/user-data preservation. No network or live store is used.
internal static class ModUpdateChecks {
    const string HomesteadLicense = "Homestead license (personal play and share links only)";
    const string MotelsLicense = "All rights reserved";

    static void Need(bool ok,string what) {
        if (!ok) throw new InvalidOperationException("modUpdates: " + what);
    }

    static string Sha(byte[] bytes) {
        using (var stream = new MemoryStream(bytes)) return Files.Hash(stream);
    }

    static string FileSha(string path) {
        return Sha(File.ReadAllBytes(path));
    }

    sealed class FakeOfficialSource : IOfficialUpdateSource {
        internal OfficialUpdateOffer Offer;
        internal Func<string,string,OfficialUpdateOffer> OnCheck;
        internal int Calls;
        public OfficialUpdateOffer Check(string addonId,string installedVersion) {
            Calls++;
            return OnCheck != null ? OnCheck(addonId,installedVersion) : Offer;
        }
    }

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

    static void MakeSymlinkZip(string path,string entryName) {
        string dir = Path.GetDirectoryName(path);
        if (!String.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
        using (var stream = new FileStream(path,FileMode.Create,FileAccess.Write,FileShare.None))
        using (var zip = new ZipArchive(stream,ZipArchiveMode.Create)) {
            ZipArchiveEntry entry = zip.CreateEntry(entryName,CompressionLevel.NoCompression);
            entry.ExternalAttributes = unchecked((int)(0xA1FFu << 16));
            using (var output = entry.Open()) {
                byte[] bytes = Encoding.UTF8.GetBytes("link-target");
                output.Write(bytes,0,bytes.Length);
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
            LicenseName = addonId == Qol.MotelsId ? MotelsLicense : HomesteadLicense,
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

    static void AddTree(SortedDictionary<string,string> map,ReliabilityFixture fx,string folder,string prefix) {
        SortedDictionary<string,string> digest = fx.Digest(folder);
        foreach (var pair in digest) map[prefix + pair.Key] = pair.Value;
    }

    static string TargetDigest(ReliabilityFixture fx,string store,bool includeRetained) {
        var map = new SortedDictionary<string,string>(StringComparer.OrdinalIgnoreCase);
        AddTree(map,fx,Path.Combine(store,"native"),"native/");
        AddTree(map,fx,Path.Combine(store,"installed"),"installed/");
        AddTree(map,fx,Path.Combine(store,"updates"),"updates/");
        if (includeRetained) AddTree(map,fx,Path.Combine(store,"retained"),"retained/");
        string state = Path.Combine(store,"state.json");
        if (File.Exists(state)) map["state.json"] = new FileInfo(state).Length + ":" + FileSha(state);
        if (Directory.Exists(store)) {
            foreach (string file in Directory.GetFiles(store)) {
                string name = Path.GetFileName(file);
                if (name.StartsWith(".partial",StringComparison.OrdinalIgnoreCase)) map[name] = new FileInfo(file).Length + ":" + FileSha(file);
            }
        }
        return ReliabilityFixture.Text(map);
    }

    static Dictionary<string,byte[]> SnapshotFiles(IEnumerable<string> paths) {
        var result = new Dictionary<string,byte[]>(Files.Names);
        foreach (string path in paths) result[path] = File.ReadAllBytes(path);
        return result;
    }

    static void NeedFilesUnchanged(Dictionary<string,byte[]> baseline,string what) {
        foreach (var pair in baseline) {
            Need(File.Exists(pair.Key),what + " (missing " + Path.GetFileName(pair.Key) + ")");
            Need(File.ReadAllBytes(pair.Key).SequenceEqual(pair.Value),what + " (" + Path.GetFileName(pair.Key) + " changed)");
        }
    }

    static void InstallRelease(string store,OfficialModRelease release,string zipPath) {
        var source = QolRecovery.UpdateSource(store,release);
        IRecoveryTransaction txn = source.Prepare(zipPath);
        Need(!txn.Applied,"fresh prepare does not mark applied");
        txn.Apply();
        Need(txn.Applied,"fresh install applied");
        txn.Commit();
        Need(!txn.Applied,"fresh install committed");
    }

    static void NeedBlocked(OfficialUpdateOffer offer,string blocker,string what) {
        Need(offer != null && offer.State == UpdateOfferState.Blocked && offer.Blockers.Contains(blocker),what + " (" + blocker + ")");
    }

    internal static void Run(string root) {
        Need(!String.IsNullOrEmpty(root) && Path.IsPathRooted(root),"test root is rooted");
        string parent = Path.Combine(root,"mod-updates");
        Directory.CreateDirectory(parent);
        string oldFlag = Environment.GetEnvironmentVariable(OfficialModUpdates.FeatureVariable);
        string oldManifest = Qol.ManifestOverride;
        Dictionary<string,QolBuiltInPin> oldPins = QolCatalog.TestPins;
        Dictionary<string,OfficialModRelease> oldDescriptors = OfficialModUpdates.TestDescriptors;
        Action<string,int> oldPublish = QolRecovery.PublishProbe;
        Action oldRollback = QolRecovery.RollbackProbe;
        try {
            Environment.SetEnvironmentVariable(OfficialModUpdates.FeatureVariable,null);
            Need(!OfficialModUpdates.Enabled,"feature flag defaults to false when unset");
            Environment.SetEnvironmentVariable(OfficialModUpdates.FeatureVariable,"0");
            Need(!OfficialModUpdates.Enabled,"feature flag stays false for value 0");

            // Built-in production descriptors are pinned metadata only.
            QolCatalog.TestPins = null;
            OfficialModUpdates.TestDescriptors = null;
            QolCatalog.ResetCache();
            OfficialModRelease prodMotels = OfficialModUpdates.Descriptor(Qol.MotelsId);
            OfficialModRelease prodHomestead = OfficialModUpdates.Descriptor(Qol.HomesteadId);
            Need(prodMotels != null && prodMotels.Version == "0.8.0" && prodMotels.AssetSize == QolCatalog.MotelsAssetSize
                && prodMotels.AssetSha256 == QolCatalog.MotelsAssetSha256 && prodMotels.AssetUrl == QolCatalog.MotelsOfficialUrl
                && prodMotels.RuntimeDll == Qol.MotelsDll && prodMotels.RuntimeDllSize == QolCatalog.MotelsDllSize
                && prodMotels.LicenseName == MotelsLicense,"built-in Motels descriptor matches pinned catalog");
            Need(prodHomestead != null && prodHomestead.Version == "0.4.1" && prodHomestead.AssetSize == QolCatalog.HomesteadAssetSize
                && prodHomestead.AssetSha256 == QolCatalog.HomesteadAssetSha256 && prodHomestead.AssetUrl == QolCatalog.HomesteadOfficialUrl
                && prodHomestead.RuntimeDll == Qol.HomesteadDll && prodHomestead.RuntimeDllSize == QolCatalog.HomesteadDllSize
                && prodHomestead.RuntimeDataDir == Qol.HomesteadData && prodHomestead.RuntimeDataCount == QolCatalog.HomesteadDataCount
                && prodHomestead.RuntimeDataBytes == QolCatalog.HomesteadDataBytes && prodHomestead.LicenseName == HomesteadLicense,
                "built-in Homestead descriptor matches pinned catalog");
            Need(OfficialModUpdates.Descriptor("unknown") == null,"unknown add-on has no official descriptor");

            Environment.SetEnvironmentVariable(OfficialModUpdates.FeatureVariable,"1");
            Need(OfficialModUpdates.Enabled,"feature flag enables explicitly for checks");
            using (var fx = new ReliabilityFixture(parent,"case")) {
                Qol.ManifestOverride = fx.Resolve("qol/manifest.json");
                string store = fx.QolStore;
                string native = Path.Combine(store,"native");
                string installedPath = OfficialModUpdates.InstalledPath(store,Qol.HomesteadId);
                string statePath = Path.Combine(store,"state.json");
                fx.WriteText(statePath,"{\"schema\":1,\"items\":[{\"id\":\"homestead\",\"enabled\":true,\"version\":\"0.4.0\"}]}\n");
                byte[] stateBefore = File.ReadAllBytes(statePath);

                byte[] oldDll = new byte[]{ 0x4D,0x5A,0x10,0x20,0x30,0x40 };
                byte[] oldA = new byte[]{ 1,2,3,4 };
                byte[] oldB = new byte[]{ 5,6,7 };
                byte[] oldReadme = Encoding.UTF8.GetBytes("old readme\n");
                byte[] newDll = new byte[]{ 0x4D,0x5A,0x90,0x80,0x70,0x60,0x50 };
                byte[] newA = new byte[]{ 9,9,9,9,9 };
                byte[] newC = new byte[]{ 3,3,3 };
                byte[] newReadme = Encoding.UTF8.GetBytes("new readme\n");

                var oldData = new List<KeyValuePair<string,byte[]>> {
                    new KeyValuePair<string,byte[]>("Homestead/data/a.bin",oldA),
                    new KeyValuePair<string,byte[]>("Homestead/data/b.bin",oldB),
                    new KeyValuePair<string,byte[]>("Homestead/README.md",oldReadme)
                };
                var newData = new List<KeyValuePair<string,byte[]>> {
                    new KeyValuePair<string,byte[]>("Homestead/data/a.bin",newA),
                    new KeyValuePair<string,byte[]>("Homestead/data/c.bin",newC),
                    new KeyValuePair<string,byte[]>("Homestead/README.md",newReadme)
                };
                OfficialModRelease oldRelease = BuildRelease(fx,Qol.HomesteadId,"0.4.0","archives/homestead-0.4.0.zip",oldDll,oldData);
                string oldZip = fx.Resolve("archives/homestead-0.4.0.zip");

                // User data inside the native add-on folder must survive every operation byte-for-byte.
                var userPaths = new List<string> {
                    Path.Combine(native,Qol.HomesteadData,"homestead-settings.tsv"),
                    Path.Combine(native,Qol.HomesteadData,"Christmas-1.hsp"),
                    Path.Combine(native,Qol.HomesteadData,"logs","main.log"),
                    Path.Combine(native,Qol.HomesteadData,"layouts","player-layout.dat"),
                    Path.Combine(native,Qol.HomesteadData,"owned","owned-vehicles.json"),
                    Path.Combine(native,Qol.HomesteadData,"saves","slot1.sav"),
                    Path.Combine(native,Qol.HomesteadData,"extra-pack","user-pack.pak")
                };
                fx.WriteBytes(userPaths[0],new byte[]{ 0x63,0x74,0x72,0x6C,0x09,0x4F,0x66,0x66,0x0A });
                fx.WriteBytes(userPaths[1],new byte[]{ 0x43,0x48,0x52,0x49,0x53,0x54,0x4D,0x41,0x53,0x2D,0x31,0x00,0xFF });
                fx.WriteBytes(userPaths[2],Encoding.UTF8.GetBytes("log line\n"));
                fx.WriteBytes(userPaths[3],new byte[]{ 1,2,3,4,5 });
                fx.WriteBytes(userPaths[4],Encoding.UTF8.GetBytes("{\"owned\":true}\n"));
                fx.WriteBytes(userPaths[5],new byte[]{ 8,8,8,8 });
                fx.WriteBytes(userPaths[6],new byte[]{ 7,7,6,6 });
                Dictionary<string,byte[]> userFiles = SnapshotFiles(userPaths);

                Activate(oldRelease);
                Qol.ManifestOverride = fx.Resolve("qol/manifest.json");
                QolCatalog.ResetCache();

                // Inspect is read-only; Prepare stages without mutating targets.
                var oldSource = QolRecovery.UpdateSource(store,oldRelease);
                string initialDigest = TargetDigest(fx,store,true);
                RecoveryManifest preview = oldSource.Inspect(oldZip);
                string manifestError;
                Need(ReliabilityContract.ValidManifest(preview,out manifestError),"update preview maps to a valid recovery manifest: " + manifestError);
                Need(preview.Scope == RecoveryScope.QolStore && preview.ScopeId == Qol.HomesteadId && preview.Reason == "update" && preview.Label == "0.4.0"
                    && preview.Entries.Count == 4,"update preview metadata and entry count are correct");
                Need(TargetDigest(fx,store,true) == initialDigest,"update Inspect does not mutate target files");
                Need(!Directory.Exists(Path.Combine(store,".staging")),"update Inspect creates no staging folder");
                NeedFilesUnchanged(userFiles,"Inspect leaves user files unchanged");

                IRecoveryTransaction failedInstall = oldSource.Prepare(oldZip);
                Need(!failedInstall.Applied,"Prepare does not mark transaction applied");
                Need(TargetDigest(fx,store,true) == initialDigest,"Prepare does not mutate target files");
                Need(!File.Exists(QolRecovery.PartialMarker(store,Qol.HomesteadId)) && !File.Exists(QolRecovery.JournalPath(store,Qol.HomesteadId)),
                    "Prepare writes no marker or journal");
                QolRecovery.PublishProbe = delegate(string target,int index) { if (index == 0) throw new IOException("AV lock"); };
                bool applyFailed = false;
                try { failedInstall.Apply(); }
                catch (QolArchiveFailure f) { applyFailed = true; Need(f.Key == "qolErrorWrite","publish failure reports write error key"); }
                Need(applyFailed && failedInstall.Applied,"failed Apply reports Applied for rollback");
                Need(File.Exists(QolRecovery.PartialMarker(store,Qol.HomesteadId)) && File.Exists(QolRecovery.JournalPath(store,Qol.HomesteadId)),
                    "failed Apply leaves marker and journal fail-closed");
                NeedFilesUnchanged(userFiles,"failed fresh Apply leaves user files unchanged");
                QolRecovery.PublishProbe = null;
                failedInstall.Rollback();
                Need(!failedInstall.Applied,"rollback clears Applied after failed fresh Apply");
                Need(!File.Exists(QolRecovery.PartialMarker(store,Qol.HomesteadId)) && !File.Exists(QolRecovery.JournalPath(store,Qol.HomesteadId))
                    && !File.Exists(installedPath),"rollback removes marker, journal and fresh record");
                Need(TargetDigest(fx,store,true) == initialDigest,"failed fresh install rolls back to initial state");

                IRecoveryTransaction install = oldSource.Prepare(oldZip);
                install.Apply();
                Need(install.Applied,"install Apply succeeds");
                Need(File.Exists(QolRecovery.PartialMarker(store,Qol.HomesteadId)) && File.Exists(QolRecovery.JournalPath(store,Qol.HomesteadId)),
                    "marker and journal remain until Commit");
                QolUpdateJournal installJournal = Files.Json.Deserialize<QolUpdateJournal>(File.ReadAllText(QolRecovery.JournalPath(store,Qol.HomesteadId)));
                Need(installJournal != null && installJournal.format == QolUpdateJournal.FormatName && installJournal.schema == 1
                    && installJournal.addonId == Qol.HomesteadId && installJournal.mode == "update" && installJournal.fromVersion == ""
                    && installJournal.toVersion == "0.4.0","install journal records update mode and versions");
                install.Commit();
                Need(!install.Applied,"install Commit clears Applied");
                Need(!File.Exists(QolRecovery.PartialMarker(store,Qol.HomesteadId)) && !File.Exists(QolRecovery.JournalPath(store,Qol.HomesteadId)),
                    "install Commit clears marker and journal");
                Need(!Directory.Exists(Path.Combine(store,".staging")),"install Commit cleans staging");
                Need(File.ReadAllBytes(Path.Combine(native,Qol.HomesteadDll)).SequenceEqual(oldDll)
                    && File.ReadAllBytes(Path.Combine(native,Qol.HomesteadData,"data","a.bin")).SequenceEqual(oldA)
                    && File.ReadAllBytes(Path.Combine(native,Qol.HomesteadData,"data","b.bin")).SequenceEqual(oldB)
                    && File.ReadAllBytes(Path.Combine(native,Qol.HomesteadData,"README.md")).SequenceEqual(oldReadme),
                    "initial install writes exact managed release files");
                InstalledModRelease oldRecord = QolRecovery.ReadInstalledStrict(store,Qol.HomesteadId);
                Need(oldRecord != null && oldRecord.format == InstalledModRelease.FormatName && oldRecord.schema == 1
                    && oldRecord.addonId == Qol.HomesteadId && oldRecord.version == "0.4.0" && oldRecord.provenanceVerified
                    && oldRecord.licenseVerified && oldRecord.archiveSize == oldRelease.AssetSize
                    && oldRecord.archiveSha256 == oldRelease.AssetSha256 && oldRecord.runtimeDataCount == 3
                    && oldRecord.runtimeDataBytes == oldA.Length + oldB.Length + oldReadme.Length
                    && oldRecord.files.Count == 4 && oldRecord.previousVersion == null,
                    "installed record stores strict format, pins and files");
                Need(QolRecovery.InspectRetained(store,Qol.HomesteadId) == null,"fresh install keeps no retained previous release");
                NeedFilesUnchanged(userFiles,"fresh install preserves existing user files");
                Need(File.ReadAllBytes(statePath).SequenceEqual(stateBefore),"fresh install leaves state.json untouched");
                byte[] oldRecordBytes = File.ReadAllBytes(installedPath);
                string oldStateDigest = TargetDigest(fx,store,true);

                // Prepare the newer release and switch injected descriptors (read-only metadata).
                OfficialModRelease newRelease = BuildRelease(fx,Qol.HomesteadId,"0.4.1","archives/homestead-0.4.1.zip",newDll,newData);
                string newZip = fx.Resolve("archives/homestead-0.4.1.zip");
                Activate(newRelease);
                QolCatalog.ResetCache();

                // Official update check through an injected source only.
                OfficialUpdateOffer validOffer = OfficialModUpdates.Offer(newRelease,"0.4.0",oldRelease.ArchivePin(),true,true);
                Need(validOffer.State == UpdateOfferState.Available && validOffer.ProvenanceVerified && validOffer.LicenseVerified
                    && validOffer.Archive.Size == newRelease.AssetSize && validOffer.Previous.Size == oldRelease.AssetSize
                    && validOffer.Warnings.Contains(HomesteadSettingsPolicy.ControllerShortcutWarning)
                    && validOffer.Warnings.Contains(HomesteadSettingsPolicy.SaveBackupWarning)
                    && validOffer.Warnings.Contains(HomesteadSettingsPolicy.VehicleCollectionWarning),
                    "deterministic built-in offer is available with Homestead warnings");
                var fake = new FakeOfficialSource { Offer = validOffer };
                string beforeCheckDigest = TargetDigest(fx,store,true);
                OfficialUpdateOffer checkedOffer = OfficialModUpdates.Check(fake,Qol.HomesteadId,"0.4.0",store);
                Need(checkedOffer.State == UpdateOfferState.Available && checkedOffer.Blockers.Count == 0 && fake.Calls == 1
                    && checkedOffer.InstalledVersion == "0.4.0" && checkedOffer.OfficialVersion == "0.4.1"
                    && checkedOffer.SourceUrl == QolCatalog.HomesteadOfficialUrl && checkedOffer.LicenseName == HomesteadLicense
                    && checkedOffer.Previous.Size == oldRelease.AssetSize && checkedOffer.Previous.Sha256 == oldRelease.AssetSha256,
                    "Check accepts a source offer matching the pinned official descriptor and installed record");
                Need(TargetDigest(fx,store,true) == beforeCheckDigest && File.ReadAllBytes(statePath).SequenceEqual(stateBefore),
                    "Check is read-only for store and state");
                NeedFilesUnchanged(userFiles,"Check leaves user files unchanged");

                Environment.SetEnvironmentVariable(OfficialModUpdates.FeatureVariable,null);
                fake.Calls = 0; fake.Offer = validOffer;
                OfficialUpdateOffer disabledFlag = OfficialModUpdates.Check(fake,Qol.HomesteadId,"0.4.0",store);
                NeedBlocked(disabledFlag,"feature-disabled","feature flag false blocks checks before calling the source");
                Need(fake.Calls == 0,"disabled feature flag does not invoke the injected source");
                Environment.SetEnvironmentVariable(OfficialModUpdates.FeatureVariable,"1");

                fake.Calls = 0;
                OfficialUpdateOffer unmanagedNull = OfficialModUpdates.Check(fake,Qol.HomesteadId,null,store);
                Need(unmanagedNull.State == UpdateOfferState.Unmanaged && unmanagedNull.Blockers.Contains("unmanaged-entry") && fake.Calls == 0,
                    "missing installed version is reported unmanaged without source call");
                string emptyStore = fx.Resolve("empty-qol-store");
                fake.Calls = 0;
                OfficialUpdateOffer unmanagedStore = OfficialModUpdates.Check(fake,Qol.HomesteadId,"0.4.0",emptyStore);
                Need(unmanagedStore.State == UpdateOfferState.Unmanaged && unmanagedStore.Blockers.Contains("unmanaged-entry")
                    && fake.Calls == 0 && !Directory.Exists(emptyStore),"missing installed record is unmanaged and does not create the store");
                fake.Calls = 0;
                OfficialUpdateOffer noSource = OfficialModUpdates.Check(null,Qol.HomesteadId,"0.4.0",store);
                NeedBlocked(noSource,"official-source-missing","missing injected source is blocked");

                fake.Calls = 0; fake.Offer = null;
                OfficialUpdateOffer nullOffer = OfficialModUpdates.Check(fake,Qol.HomesteadId,"0.4.0",store);
                NeedBlocked(nullOffer,"no-offer","null source offer is blocked");
                fake.Offer = validOffer;
                fake.OnCheck = delegate(string id,string version) { throw new InvalidOperationException("source boom"); };
                fake.Calls = 0;
                OfficialUpdateOffer sourceError = OfficialModUpdates.Check(fake,Qol.HomesteadId,"0.4.0",store);
                NeedBlocked(sourceError,"source-error","source exception becomes a blocked offer");
                fake.OnCheck = null;
                fake.Calls = 0;
                OfficialUpdateOffer unknownAddon = OfficialModUpdates.Check(fake,"unknown","1.0.0",store);
                NeedBlocked(unknownAddon,"unknown-official-addon","unknown add-on is blocked");
                Need(fake.Calls == 0,"unknown add-on does not call source");

                OfficialUpdateOffer badPinOffer = OfficialModUpdates.Offer(newRelease,"0.4.0",oldRelease.ArchivePin(),true,true);
                badPinOffer.Archive = new RecoveryPin { Size = newRelease.AssetSize + 1, Sha256 = newRelease.AssetSha256 };
                fake.Offer = badPinOffer; fake.Calls = 0;
                OfficialUpdateOffer badPin = OfficialModUpdates.Check(fake,Qol.HomesteadId,"0.4.0",store);
                NeedBlocked(badPin,"official-descriptor-mismatch","mismatched archive pin is blocked");
                Need(!badPin.ProvenanceVerified && !badPin.LicenseVerified,"descriptor mismatch clears verification flags");

                OfficialUpdateOffer badUrlOffer = OfficialModUpdates.Offer(newRelease,"0.4.0",oldRelease.ArchivePin(),true,true);
                badUrlOffer.SourceUrl = QolCatalog.MotelsOfficialUrl;
                fake.Offer = badUrlOffer;
                OfficialUpdateOffer badUrl = OfficialModUpdates.Check(fake,Qol.HomesteadId,"0.4.0",store);
                NeedBlocked(badUrl,"official-descriptor-mismatch","mismatched official URL is blocked");

                OfficialUpdateOffer sourceBlockedOffer = OfficialModUpdates.Offer(newRelease,"0.4.0",oldRelease.ArchivePin(),true,true);
                sourceBlockedOffer.State = UpdateOfferState.Blocked;
                fake.Offer = sourceBlockedOffer;
                OfficialUpdateOffer sourceBlocked = OfficialModUpdates.Check(fake,Qol.HomesteadId,"0.4.0",store);
                NeedBlocked(sourceBlocked,"source-blocked","source-declared blocked state stays blocked");
                OfficialUpdateOffer sourceUnmanagedOffer = OfficialModUpdates.Offer(newRelease,"0.4.0",oldRelease.ArchivePin(),true,true);
                sourceUnmanagedOffer.State = UpdateOfferState.Unmanaged;
                fake.Offer = sourceUnmanagedOffer;
                OfficialUpdateOffer sourceUnmanaged = OfficialModUpdates.Check(fake,Qol.HomesteadId,"0.4.0",store);
                Need(sourceUnmanaged.State == UpdateOfferState.Unmanaged && sourceUnmanaged.Blockers.Contains("unmanaged-entry"),
                    "source-declared unmanaged state stays unmanaged");

                OfficialUpdateOffer badPreviousOffer = OfficialModUpdates.Offer(newRelease,"0.4.0",
                    new RecoveryPin { Size = oldRelease.AssetSize, Sha256 = new string('0',64) },true,true);
                fake.Offer = badPreviousOffer;
                OfficialUpdateOffer badPrevious = OfficialModUpdates.Check(fake,Qol.HomesteadId,"0.4.0",store);
                NeedBlocked(badPrevious,"previous-pin-mismatch","previous pin must match installed record");
                fake.Offer = validOffer;

                // Explicit confirmation gate.
                var gate = new OfficialModUpdateGate();
                string refusal;
                Need(!gate.Allow(null,true,out refusal) && refusal == "missing-offer","gate refuses missing offer");
                OfficialUpdateOffer gateOffer = OfficialModUpdates.Offer(newRelease,"0.4.0",oldRelease.ArchivePin(),true,true);
                Need(!gate.Allow(gateOffer,false,out refusal) && refusal == "user-confirmation-required","gate requires explicit confirmation");
                Need(gate.Allow(gateOffer,true,out refusal) && refusal == null,"gate allows verified compatible confirmed offer");
                OfficialUpdateOffer gateDisabled = OfficialModUpdates.Offer(newRelease,"0.4.0",oldRelease.ArchivePin(),false,true);
                Need(!gate.Allow(gateDisabled,true,out refusal) && refusal == "disabled-mod-preserved","gate refuses disabled row");
                OfficialUpdateOffer gateBlocked = OfficialModUpdates.Offer(newRelease,"0.4.0",oldRelease.ArchivePin(),true,true);
                gateBlocked.State = UpdateOfferState.Blocked;
                Need(!gate.Allow(gateBlocked,true,out refusal) && refusal == "no-available-update","gate refuses non-available state");
                OfficialUpdateOffer gateProvenance = OfficialModUpdates.Offer(newRelease,"0.4.0",oldRelease.ArchivePin(),true,true);
                gateProvenance.ProvenanceVerified = false;
                Need(!gate.Allow(gateProvenance,true,out refusal) && refusal == "provenance-unverified","gate refuses unverified provenance");
                OfficialUpdateOffer gateLicense = OfficialModUpdates.Offer(newRelease,"0.4.0",oldRelease.ArchivePin(),true,true);
                gateLicense.LicenseVerified = false;
                Need(!gate.Allow(gateLicense,true,out refusal) && refusal == "license-unverified","gate refuses unverified license");
                OfficialUpdateOffer gateCompat = OfficialModUpdates.Offer(newRelease,"0.4.0",oldRelease.ArchivePin(),true,true);
                gateCompat.Compatible = false;
                Need(!gate.Allow(gateCompat,true,out refusal) && refusal == "compatibility-blocked","gate refuses incompatible offer");
                OfficialUpdateOffer gateArchivePin = OfficialModUpdates.Offer(newRelease,"0.4.0",oldRelease.ArchivePin(),true,true);
                gateArchivePin.Archive = new RecoveryPin();
                Need(!gate.Allow(gateArchivePin,true,out refusal) && refusal.StartsWith("archive-pin:",StringComparison.Ordinal),"gate refuses invalid archive pin");
                OfficialUpdateOffer gatePrevPin = OfficialModUpdates.Offer(newRelease,"0.4.0",null,true,true);
                Need(!gate.Allow(gatePrevPin,true,out refusal) && refusal.StartsWith("previous-pin:",StringComparison.Ordinal),"gate refuses missing previous pin");
                OfficialUpdateOffer gateBlocker = OfficialModUpdates.Offer(newRelease,"0.4.0",oldRelease.ArchivePin(),true,true);
                gateBlocker.Blockers.Add("custom-blocker");
                Need(!gate.Allow(gateBlocker,true,out refusal) && refusal == "blockers-present","gate refuses residual blockers");
                OfficialUpdateOffer gateMismatch = OfficialModUpdates.Offer(newRelease,"0.4.0",oldRelease.ArchivePin(),true,true);
                gateMismatch.SourceUrl = QolCatalog.MotelsOfficialUrl;
                Need(!gate.Allow(gateMismatch,true,out refusal) && refusal == "official-descriptor-mismatch","gate refuses descriptor mismatch");
                OfficialUpdateOffer gateSame = OfficialModUpdates.Offer(newRelease,"0.4.1",oldRelease.ArchivePin(),true,true);
                Need(gateSame.State == UpdateOfferState.UpToDate && !gate.Allow(gateSame,true,out refusal) && refusal == "no-available-update",
                    "up-to-date offer is not actionable");
                OfficialUpdateOffer gateDisabledCompat = OfficialModUpdates.Offer(newRelease,"0.4.0",oldRelease.ArchivePin(),true,false);
                Need(gateDisabledCompat.State == UpdateOfferState.Blocked && !gate.Allow(gateDisabledCompat,true,out refusal)
                    && refusal == "no-available-update","blocked incompatible offer is not actionable");

                // Read-only preflight over effective ownMods conflicts and warnings.
                var conflictPrefs = new Preferences {
                    mods = new List<string> { "homestead.dll" }, scriptHooks = new List<string> { Path.Combine(store,"native","custom.dll") },
                    scriptHooksOff = new List<string>()
                };
                var conflictGame = new GameEntry { ownMods = false };
                string prefsBefore = Files.Json.Serialize(conflictPrefs);
                string preflightDigest = TargetDigest(fx,store,true);
                ModInventory preflightInv = ModInventory.Scan(conflictPrefs,conflictGame,fx.Local,store,QolCatalog.Load());
                ModUpdatePreflightResult blockedPreflight = ModUpdatePreflight.Evaluate(checkedOffer,preflightInv,conflictPrefs,conflictGame,true,false);
                Need(!blockedPreflight.Ok && blockedPreflight.Blockers.Contains("conflict:user-mod:homestead.dll")
                    && blockedPreflight.Blockers.Contains("conflict:user-hook:" + Path.Combine(store,"native","custom.dll"))
                    && blockedPreflight.Warnings.Contains(HomesteadSettingsPolicy.ControllerShortcutWarning),
                    "preflight reports effective mod/hook conflicts and Homestead warnings");
                Need(Files.Json.Serialize(conflictPrefs) == prefsBefore && TargetDigest(fx,store,true) == preflightDigest,
                    "preflight is read-only for preferences and store");
                conflictPrefs.mods.Clear(); conflictPrefs.scriptHooks.Clear();
                string cleanPrefsBefore = Files.Json.Serialize(conflictPrefs);
                ModUpdatePreflightResult cleanPreflight = ModUpdatePreflight.Evaluate(checkedOffer,preflightInv,conflictPrefs,conflictGame,true,false);
                Need(cleanPreflight.Ok && cleanPreflight.Blockers.Count == 0 && cleanPreflight.Warnings.Count >= 3
                    && cleanPreflight.Warnings.Contains(HomesteadSettingsPolicy.SaveBackupWarning)
                    && cleanPreflight.Warnings.Contains(HomesteadSettingsPolicy.VehicleCollectionWarning),
                    "clean preflight passes with Homestead warnings only");
                Need(Files.Json.Serialize(conflictPrefs) == cleanPrefsBefore,"clean preflight leaves preferences untouched");
                Need(ModUpdatePreflight.Evaluate(checkedOffer,preflightInv,conflictPrefs,conflictGame,false,false).Blockers.Contains("installed-release-unhealthy"),
                    "preflight reports unhealthy installed release");
                Need(ModUpdatePreflight.Evaluate(checkedOffer,preflightInv,conflictPrefs,conflictGame,true,true).Blockers.Contains("partial-marker-present"),
                    "preflight reports partial marker");
                Need(ModUpdatePreflight.Evaluate(gateDisabled,preflightInv,conflictPrefs,conflictGame,true,false).Blockers.Contains("disabled-mod-preserved"),
                    "preflight reports disabled add-on");
                OfficialUpdateOffer preflightBad = OfficialModUpdates.Offer(newRelease,"0.4.0",oldRelease.ArchivePin(),true,true);
                preflightBad.ProvenanceVerified = false;
                Need(ModUpdatePreflight.Evaluate(preflightBad,preflightInv,conflictPrefs,conflictGame,true,false).Blockers.Contains("provenance-unverified"),
                    "preflight reports unverified provenance");
                preflightBad = OfficialModUpdates.Offer(newRelease,"0.4.0",oldRelease.ArchivePin(),true,true);
                preflightBad.Compatible = false;
                Need(ModUpdatePreflight.Evaluate(preflightBad,preflightInv,conflictPrefs,conflictGame,true,false).Blockers.Contains("compatibility-blocked"),
                    "preflight reports compatibility block");
                Need(ModUpdatePreflight.Evaluate(null,preflightInv,conflictPrefs,conflictGame,true,false).Blockers.Contains("missing-offer"),
                    "preflight reports missing offer");

                // Update transaction failures, rollback and fail-closed marker/journal.
                var newSource = QolRecovery.UpdateSource(store,newRelease);
                string collision = Path.Combine(native,Qol.HomesteadData,"data","c.bin");
                fx.WriteBytes(collision,new byte[]{ 7,7 });
                bool collisionRefused = false;
                try { newSource.Prepare(newZip); }
                catch (QolArchiveFailure f) {
                    collisionRefused = true;
                    Need(f.Key == "qolErrorArchive" && f.Message.Contains("unmanaged"),"update refuses unmanaged target collision");
                }
                Need(collisionRefused,"update Prepare refuses to overwrite an unmanaged file");
                File.Delete(collision);
                Need(TargetDigest(fx,store,true) == oldStateDigest,"refused update leaves target state unchanged");
                Need(!File.Exists(QolRecovery.PartialMarker(store,Qol.HomesteadId)) && !File.Exists(QolRecovery.JournalPath(store,Qol.HomesteadId)),
                    "refused update leaves no marker or journal");

                RecoveryManifest updateManifest = newSource.Inspect(newZip);
                Need(updateManifest.Reason == "update" && updateManifest.Label == "0.4.1" && updateManifest.Entries.Count == 4,
                    "new release Inspect reports entries");
                Need(TargetDigest(fx,store,true) == oldStateDigest,"update Inspect of new archive is read-only");

                IRecoveryTransaction updateFailed = newSource.Prepare(newZip);
                Need(!updateFailed.Applied && TargetDigest(fx,store,true) == oldStateDigest,"update Prepare leaves target state unchanged");
                QolRecovery.PublishProbe = delegate(string target,int index) { if (index == 1) throw new IOException("AV lock"); };
                bool updateApplyFailed = false;
                try { updateFailed.Apply(); }
                catch (QolArchiveFailure f) { updateApplyFailed = true; Need(f.Key == "qolErrorWrite","update publish failure reports write error"); }
                Need(updateApplyFailed && updateFailed.Applied,"failed update Apply leaves Applied set");
                Need(File.Exists(QolRecovery.PartialMarker(store,Qol.HomesteadId)) && File.Exists(QolRecovery.JournalPath(store,Qol.HomesteadId)),
                    "failed update Apply keeps marker and journal");
                NeedFilesUnchanged(userFiles,"failed update Apply preserves user files");
                QolRecovery.PublishProbe = null;
                updateFailed.Rollback();
                Need(!updateFailed.Applied,"failed update rollback clears Applied");
                Need(!File.Exists(QolRecovery.PartialMarker(store,Qol.HomesteadId)) && !File.Exists(QolRecovery.JournalPath(store,Qol.HomesteadId)),
                    "successful update rollback clears marker and journal");
                Need(TargetDigest(fx,store,true) == oldStateDigest && File.ReadAllBytes(installedPath).SequenceEqual(oldRecordBytes),
                    "failed update rolls back exact native files and record bytes");
                Need(QolRecovery.InspectRetained(store,Qol.HomesteadId) == null,"failed update creates no retained snapshot");
                NeedFilesUnchanged(userFiles,"rolled back update preserves user files");

                IRecoveryTransaction updateLocked = newSource.Prepare(newZip);
                QolRecovery.PublishProbe = delegate(string target,int index) { if (index == 1) throw new IOException("AV lock"); };
                bool lockedApplyFailed = false;
                try { updateLocked.Apply(); }
                catch (QolArchiveFailure) { lockedApplyFailed = true; }
                Need(lockedApplyFailed && updateLocked.Applied,"second failed update Apply leaves Applied set");
                QolRecovery.RollbackProbe = delegate { throw new IOException("rollback locked"); };
                bool rollbackLocked = false;
                try { updateLocked.Rollback(); }
                catch (QolArchiveFailure f) {
                    rollbackLocked = true;
                    Need(f.Key == "qolErrorWrite" && f.Message.Contains("rollback failed"),"rollback failure reports write error with detail");
                }
                Need(rollbackLocked && updateLocked.Applied,"failed rollback leaves Applied set");
                Need(File.Exists(QolRecovery.PartialMarker(store,Qol.HomesteadId)) && File.Exists(QolRecovery.JournalPath(store,Qol.HomesteadId)),
                    "failed rollback leaves marker and journal fail-closed");
                NeedFilesUnchanged(userFiles,"failed rollback preserves user files");
                QolRecovery.RollbackProbe = null; QolRecovery.PublishProbe = null;
                updateLocked.Rollback();
                Need(!updateLocked.Applied && TargetDigest(fx,store,true) == oldStateDigest,
                    "retry rollback restores exact pre-update managed state");
                Need(!File.Exists(QolRecovery.PartialMarker(store,Qol.HomesteadId)) && !File.Exists(QolRecovery.JournalPath(store,Qol.HomesteadId)),
                    "retry rollback clears marker and journal");

                // Successful update, bounded single retained previous release.
                IRecoveryTransaction update = newSource.Prepare(newZip);
                update.Apply();
                Need(update.Applied,"successful update Apply");
                Need(File.Exists(QolRecovery.PartialMarker(store,Qol.HomesteadId)) && File.Exists(QolRecovery.JournalPath(store,Qol.HomesteadId)),
                    "successful update keeps marker/journal until Commit");
                Need(File.ReadAllBytes(Path.Combine(native,Qol.HomesteadDll)).SequenceEqual(newDll)
                    && File.ReadAllBytes(Path.Combine(native,Qol.HomesteadData,"data","a.bin")).SequenceEqual(newA)
                    && File.ReadAllBytes(Path.Combine(native,Qol.HomesteadData,"data","c.bin")).SequenceEqual(newC)
                    && File.ReadAllBytes(Path.Combine(native,Qol.HomesteadData,"README.md")).SequenceEqual(newReadme)
                    && !File.Exists(Path.Combine(native,Qol.HomesteadData,"data","b.bin")),
                    "applied update replaces managed files and removes retired managed files");
                NeedFilesUnchanged(userFiles,"applied update preserves user files");
                update.Commit();
                Need(!update.Applied,"update Commit clears Applied");
                Need(!File.Exists(QolRecovery.PartialMarker(store,Qol.HomesteadId)) && !File.Exists(QolRecovery.JournalPath(store,Qol.HomesteadId)),
                    "update Commit clears marker and journal");
                Need(!Directory.Exists(Path.Combine(store,".staging")),"update Commit cleans staging");
                InstalledModRelease newRecord = QolRecovery.ReadInstalledStrict(store,Qol.HomesteadId);
                Need(newRecord != null && newRecord.version == "0.4.1" && newRecord.previousVersion == "0.4.0"
                    && newRecord.previousArchiveSize == oldRelease.AssetSize && newRecord.previousArchiveSha256 == oldRelease.AssetSha256
                    && newRecord.archiveSha256 == newRelease.AssetSha256,"updated record points at retained previous release");
                RetainedSnapshot retained = QolRecovery.InspectRetained(store,Qol.HomesteadId);
                Need(retained != null && retained.Version == "0.4.0" && retained.Directory == Path.Combine(store,"retained",Qol.HomesteadId,"0.4.0")
                    && retained.Record.version == "0.4.0" && Directory.GetDirectories(Path.Combine(store,"retained",Qol.HomesteadId)).Length == 1
                    && retained.Record.files.Count == 4 && File.ReadAllBytes(retained.FileSource(Qol.HomesteadDll)).SequenceEqual(oldDll)
                    && File.ReadAllBytes(retained.FileSource("Homestead/data/a.bin")).SequenceEqual(oldA)
                    && File.ReadAllBytes(retained.FileSource("Homestead/data/b.bin")).SequenceEqual(oldB),
                    "only one verified previous release is retained under retained/<id>/<version>");
                NeedFilesUnchanged(userFiles,"committed update preserves user files");
                Need(File.ReadAllBytes(statePath).SequenceEqual(stateBefore),"committed update leaves state.json untouched");
                string newStateDigest = TargetDigest(fx,store,true);
                string newTargetOnlyDigest = TargetDigest(fx,store,false);
                byte[] newRecordBytes = File.ReadAllBytes(installedPath);

                // Rollback refuses damaged retained snapshots and unmanaged collisions without mutation.
                var rollbackSource = QolRecovery.RollbackSource(store,Qol.HomesteadId);
                string retainedDll = retained.FileSource(Qol.HomesteadDll);
                byte[] tampered = File.ReadAllBytes(retainedDll).Concat(new byte[]{ 0xEE }).ToArray();
                File.WriteAllBytes(retainedDll,tampered);
                bool tamperInspectFailed = false;
                try { rollbackSource.Inspect(null); }
                catch (QolArchiveFailure f) { tamperInspectFailed = true; Need(f.Key == "qolErrorMismatch","damaged retained snapshot reports mismatch"); }
                Need(tamperInspectFailed,"rollback Inspect refuses damaged retained snapshot");
                bool tamperPrepareFailed = false;
                try { rollbackSource.Prepare(null); }
                catch (QolArchiveFailure f) { tamperPrepareFailed = true; Need(f.Key == "qolErrorMismatch","damaged retained snapshot refuses prepare"); }
                Need(tamperPrepareFailed && TargetDigest(fx,store,false) == newTargetOnlyDigest
                    && !File.Exists(QolRecovery.PartialMarker(store,Qol.HomesteadId))
                    && !File.Exists(QolRecovery.JournalPath(store,Qol.HomesteadId)),"damaged snapshot refusal mutates nothing");
                File.WriteAllBytes(retainedDll,oldDll);
                Need(QolRecovery.InspectRetained(store,Qol.HomesteadId) != null && TargetDigest(fx,store,true) == newStateDigest,
                    "restored retained snapshot verifies again");

                string unmanagedB = Path.Combine(native,Qol.HomesteadData,"data","b.bin");
                fx.WriteBytes(unmanagedB,new byte[]{ 0xAA,0xBB });
                bool unmanagedRefused = false;
                try { rollbackSource.Prepare(null); }
                catch (QolArchiveFailure f) {
                    unmanagedRefused = true;
                    Need(f.Key == "qolErrorArchive" && f.Message.Contains("unmanaged"),"rollback refuses unmanaged target collision");
                }
                Need(unmanagedRefused,"rollback refuses to overwrite a new unmanaged file");
                File.Delete(unmanagedB);
                Need(TargetDigest(fx,store,true) == newStateDigest && !File.Exists(QolRecovery.PartialMarker(store,Qol.HomesteadId)),
                    "refused rollback mutates nothing");

                RecoveryManifest rollbackManifest = rollbackSource.Inspect(null);
                Need(ReliabilityContract.ValidManifest(rollbackManifest,out manifestError),"rollback maps to valid recovery manifest: " + manifestError);
                Need(rollbackManifest.Reason == "rollback" && rollbackManifest.Label == "0.4.0" && rollbackManifest.ScopeId == Qol.HomesteadId
                    && rollbackManifest.Entries.Count == 4,"rollback manifest metadata is correct");
                Need(TargetDigest(fx,store,true) == newStateDigest,"rollback Inspect is read-only");
                IRecoveryTransaction rollbackPrep = rollbackSource.Prepare(null);
                Need(!rollbackPrep.Applied && TargetDigest(fx,store,true) == newStateDigest,"rollback Prepare is read-only");

                // Failed rollback apply rolls back to the newer state and keeps the retained snapshot.
                QolRecovery.PublishProbe = delegate(string target,int index) { if (index == 1) throw new IOException("AV lock"); };
                bool rollbackApplyFailed = false;
                try { rollbackPrep.Apply(); }
                catch (QolArchiveFailure f) { rollbackApplyFailed = true; Need(f.Key == "qolErrorWrite","rollback apply failure reports write error"); }
                Need(rollbackApplyFailed && rollbackPrep.Applied,"failed rollback Apply leaves Applied set");
                Need(File.Exists(QolRecovery.PartialMarker(store,Qol.HomesteadId)) && File.Exists(QolRecovery.JournalPath(store,Qol.HomesteadId)),
                    "failed rollback Apply keeps marker and journal");
                NeedFilesUnchanged(userFiles,"failed rollback Apply preserves user files");
                QolRecovery.PublishProbe = null;
                rollbackPrep.Rollback();
                Need(!rollbackPrep.Applied && TargetDigest(fx,store,true) == newStateDigest,
                    "failed rollback Apply rollback restores exact newer state and retained snapshot");
                Need(File.ReadAllBytes(installedPath).SequenceEqual(newRecordBytes),"record remains the newer record after failed rollback Apply undo");
                Need(QolRecovery.InspectRetained(store,Qol.HomesteadId) != null,"retained snapshot remains after failed rollback Apply");

                // Successful rollback restores old managed files/record and consumes the retained snapshot.
                IRecoveryTransaction rollback = rollbackSource.Prepare(null);
                rollback.Apply();
                Need(rollback.Applied,"rollback Apply succeeds");
                Need(File.Exists(QolRecovery.PartialMarker(store,Qol.HomesteadId)) && File.Exists(QolRecovery.JournalPath(store,Qol.HomesteadId)),
                    "rollback marker/journal present until Commit");
                QolUpdateJournal rollbackJournal = Files.Json.Deserialize<QolUpdateJournal>(File.ReadAllText(QolRecovery.JournalPath(store,Qol.HomesteadId)));
                Need(rollbackJournal != null && rollbackJournal.mode == "rollback" && rollbackJournal.fromVersion == "0.4.1"
                    && rollbackJournal.toVersion == "0.4.0","rollback journal records versions");
                Need(File.ReadAllBytes(Path.Combine(native,Qol.HomesteadDll)).SequenceEqual(oldDll)
                    && File.ReadAllBytes(Path.Combine(native,Qol.HomesteadData,"data","a.bin")).SequenceEqual(oldA)
                    && File.ReadAllBytes(Path.Combine(native,Qol.HomesteadData,"data","b.bin")).SequenceEqual(oldB)
                    && File.ReadAllBytes(Path.Combine(native,Qol.HomesteadData,"README.md")).SequenceEqual(oldReadme)
                    && !File.Exists(Path.Combine(native,Qol.HomesteadData,"data","c.bin")),
                    "applied rollback restores old managed files and removes newer-only files");
                Need(File.ReadAllBytes(installedPath).SequenceEqual(oldRecordBytes),"applied rollback restores exact old record bytes");
                NeedFilesUnchanged(userFiles,"applied rollback preserves user files");
                rollback.Commit();
                Need(!rollback.Applied && !File.Exists(QolRecovery.PartialMarker(store,Qol.HomesteadId))
                    && !File.Exists(QolRecovery.JournalPath(store,Qol.HomesteadId)),"rollback Commit clears Applied, marker and journal");
                Need(QolRecovery.InspectRetained(store,Qol.HomesteadId) == null && !Directory.Exists(Path.Combine(store,"retained",Qol.HomesteadId)),
                    "rollback Commit consumes the retained previous release");
                Need(TargetDigest(fx,store,true) == oldStateDigest,"committed rollback returns exactly to pre-update managed state");
                Need(File.ReadAllBytes(statePath).SequenceEqual(stateBefore),"committed rollback leaves state.json untouched");
                NeedFilesUnchanged(userFiles,"committed rollback preserves user files");
                bool noRetainedRefused = false;
                try { rollbackSource.Prepare(null); }
                catch (QolArchiveFailure f) { noRetainedRefused = true; Need(f.Key == "qolErrorArchive","missing retained snapshot is refused"); }
                Need(noRetainedRefused && TargetDigest(fx,store,true) == oldStateDigest,"refused rollback without snapshot mutates nothing");

                // Pending marker or journal blocks a new update transaction.
                File.WriteAllText(QolRecovery.PartialMarker(store,Qol.HomesteadId),"manual partial");
                bool pendingRefused = false;
                try { newSource.Prepare(newZip); }
                catch (QolArchiveFailure f) { pendingRefused = true; Need(f.Key == "qolErrorPartial","partial marker blocks Prepare"); }
                Need(pendingRefused,"pending partial marker blocks update Prepare");
                File.Delete(QolRecovery.PartialMarker(store,Qol.HomesteadId));
                Directory.CreateDirectory(QolRecovery.UpdatesRoot(store));
                File.WriteAllText(QolRecovery.JournalPath(store,Qol.HomesteadId),"{}");
                bool journalRefused = false;
                try { newSource.Prepare(newZip); }
                catch (QolArchiveFailure f) { journalRefused = true; Need(f.Key == "qolErrorPartial","pending journal blocks Prepare"); }
                Need(journalRefused,"pending journal blocks update Prepare");
                File.Delete(QolRecovery.JournalPath(store,Qol.HomesteadId));
                Need(TargetDigest(fx,store,true) == oldStateDigest,"cleared pending marker leaves target state unchanged");

                // Archive guards: unsafe paths, duplicates, symlinks and protected paths.
                string unsafeZip = fx.Resolve("archives/unsafe.zip");
                MakeZip(unsafeZip,new List<KeyValuePair<string,byte[]>> {
                    new KeyValuePair<string,byte[]>("../evil.txt",new byte[]{ 1 })
                });
                bool unsafeRejected = false;
                try { QolArchive.InspectEntries(unsafeZip,oldRelease.CatalogItem(),QolRecovery.MaxExtractFileBytes,QolRecovery.MaxExtractTotalBytes,QolRecovery.MaxExtractFiles,QolRecovery.MaxExtractEntries); }
                catch (QolArchiveFailure f) { unsafeRejected = true; Need(f.Key == "qolErrorArchive" && f.Message.Contains("unsafe archive path"),"unsafe path rejected"); }
                Need(unsafeRejected,"unsafe archive path is rejected");
                string duplicateZip = fx.Resolve("archives/duplicate.zip");
                MakeZip(duplicateZip,new List<KeyValuePair<string,byte[]>> {
                    new KeyValuePair<string,byte[]>("Homestead/data/a.bin",new byte[]{ 1 }),
                    new KeyValuePair<string,byte[]>("homestead/DATA/A.BIN",new byte[]{ 2 })
                });
                bool duplicateRejected = false;
                try { QolArchive.InspectEntries(duplicateZip,oldRelease.CatalogItem(),QolRecovery.MaxExtractFileBytes,QolRecovery.MaxExtractTotalBytes,QolRecovery.MaxExtractFiles,QolRecovery.MaxExtractEntries); }
                catch (QolArchiveFailure f) { duplicateRejected = true; Need(f.Key == "qolErrorArchive" && f.Message.Contains("duplicate"),"duplicate entry rejected"); }
                Need(duplicateRejected,"case-insensitive duplicate archive entry is rejected");
                string symlinkZip = fx.Resolve("archives/symlink.zip");
                MakeSymlinkZip(symlinkZip,"Homestead/link.bin");
                bool symlinkRejected = false;
                try { QolArchive.InspectEntries(symlinkZip,oldRelease.CatalogItem(),QolRecovery.MaxExtractFileBytes,QolRecovery.MaxExtractTotalBytes,QolRecovery.MaxExtractFiles,QolRecovery.MaxExtractEntries); }
                catch (QolArchiveFailure f) { symlinkRejected = true; Need(f.Key == "qolErrorArchive" && f.Message.Contains("symlink"),"symlink entry rejected"); }
                Need(symlinkRejected,"symlink archive entry is rejected");
                Need(!File.Exists(fx.Resolve("archives/evil.txt")) && !File.Exists(Path.Combine(parent,"evil.txt")),"unsafe archive inspection writes nothing");
                bool mismatchRejected = false;
                try { newSource.Inspect(unsafeZip); }
                catch (QolArchiveFailure f) { mismatchRejected = true; Need(f.Key == "qolErrorMismatch","tampered archive size/hash is mismatched"); }
                Need(mismatchRejected,"wrong archive pin is rejected before extraction");

                var protectedData = new List<KeyValuePair<string,byte[]>> {
                    new KeyValuePair<string,byte[]>("Homestead/homestead-settings.tsv",Encoding.UTF8.GetBytes("controller_shortcut\tOff\n"))
                };
                OfficialModRelease protectedRelease = BuildRelease(fx,Qol.HomesteadId,"0.4.2","archives/homestead-protected.zip",newDll,protectedData);
                Activate(protectedRelease);
                string protectedStore = fx.Resolve("protected-store");
                var protectedSource = QolRecovery.UpdateSource(protectedStore,protectedRelease);
                bool protectedInspect = false;
                try { protectedSource.Inspect(fx.Resolve("archives/homestead-protected.zip")); }
                catch (QolArchiveFailure f) { protectedInspect = true; Need(f.Key == "qolErrorArchive" && f.Message.Contains("protected user data"),"protected archive entry rejected"); }
                Need(protectedInspect && !Directory.Exists(protectedStore),"protected release inspect refuses without creating the store");
                bool protectedPrepare = false;
                try { protectedSource.Prepare(fx.Resolve("archives/homestead-protected.zip")); }
                catch (QolArchiveFailure f) { protectedPrepare = true; Need(f.Key == "qolErrorArchive" && f.Message.Contains("protected user data"),"protected archive prepare rejected"); }
                Need(protectedPrepare && !File.Exists(OfficialModUpdates.InstalledPath(protectedStore,Qol.HomesteadId))
                    && !File.Exists(QolRecovery.PartialMarker(protectedStore,Qol.HomesteadId)),
                    "protected release prepare refuses without installing or leaving pending state");

                // Retention budget is bounded for releases and records.
                var hugeRelease = new OfficialModRelease { RuntimeDllSize = QolRecovery.RetentionBudgetBytes + 1, RuntimeDataBytes = 0 };
                Need(!QolRecovery.WithinRetentionBudget(hugeRelease),"release over budget is refused");
                var hugeRecord = new InstalledModRelease { runtimeDllSize = QolRecovery.RetentionBudgetBytes, runtimeDataBytes = 1, files = new List<QolReleaseFile>() };
                Need(!QolRecovery.WithinRetentionBudget(hugeRecord),"record over budget is refused");
                var hugeFileRecord = new InstalledModRelease { runtimeDllSize = 0, runtimeDataBytes = 0,
                    files = new List<QolReleaseFile> { new QolReleaseFile { path = "a", size = QolRecovery.RetentionBudgetBytes + 1, sha256 = new string('a',64) } } };
                Need(!QolRecovery.WithinRetentionBudget(hugeFileRecord),"retained file set over budget is refused");
                Need(QolRecovery.WithinRetentionBudget(oldRecord),"normal retained record is within budget");
                Need(QolRecovery.WithinRetentionBudget(newRelease),"normal release descriptor is within budget");
            }

            // Motels (no runtime data directory) update/rollback keeps Motels.ini untouched.
            using (var mfx = new ReliabilityFixture(parent,"motels")) {
                Qol.ManifestOverride = mfx.Resolve("qol/manifest.json");
                string store = mfx.QolStore;
                string native = Path.Combine(store,"native");
                string ini = Path.Combine(native,"Motels.ini");
                mfx.WriteBytes(ini,Encoding.UTF8.GetBytes("user=settings\n"));
                mfx.WriteText(Path.Combine(store,"state.json"),"{\"schema\":1,\"items\":[{\"id\":\"leonida_motels\",\"enabled\":true}]}\n");
                byte[] stateBefore = File.ReadAllBytes(Path.Combine(store,"state.json"));
                OfficialModRelease oldMotels = BuildRelease(mfx,Qol.MotelsId,"0.8.0","archives/motels-0.8.0.zip",new byte[]{ 0x4D,0x5A,1,2 },null);
                OfficialModRelease newMotels = BuildRelease(mfx,Qol.MotelsId,"0.8.1","archives/motels-0.8.1.zip",new byte[]{ 0x4D,0x5A,3,4,5 },null);
                Activate(oldMotels);
                InstallRelease(store,oldMotels,mfx.Resolve("archives/motels-0.8.0.zip"));
                Need(File.ReadAllBytes(Path.Combine(native,Qol.MotelsDll)).SequenceEqual(new byte[]{ 0x4D,0x5A,1,2 })
                    && File.ReadAllBytes(ini).SequenceEqual(Encoding.UTF8.GetBytes("user=settings\n"))
                    && QolRecovery.InspectRetained(store,Qol.MotelsId) == null,"Motels fresh install keeps Motels.ini and has no runtime data dir");
                Activate(newMotels);
                var motelsSource = QolRecovery.UpdateSource(store,newMotels);
                IRecoveryTransaction motelsUpdate = motelsSource.Prepare(mfx.Resolve("archives/motels-0.8.1.zip"));
                motelsUpdate.Apply();
                motelsUpdate.Commit();
                Need(File.ReadAllBytes(Path.Combine(native,Qol.MotelsDll)).SequenceEqual(new byte[]{ 0x4D,0x5A,3,4,5 })
                    && File.ReadAllBytes(ini).SequenceEqual(Encoding.UTF8.GetBytes("user=settings\n")),"Motels update preserves Motels.ini");
                RetainedSnapshot motelsRetained = QolRecovery.InspectRetained(store,Qol.MotelsId);
                Need(motelsRetained != null && motelsRetained.Version == "0.8.0"
                    && File.ReadAllBytes(motelsRetained.FileSource(Qol.MotelsDll)).SequenceEqual(new byte[]{ 0x4D,0x5A,1,2 }),
                    "Motels retains one previous release without runtime data folder");
                var motelsRollback = QolRecovery.RollbackSource(store,Qol.MotelsId);
                IRecoveryTransaction motelsBack = motelsRollback.Prepare(null);
                motelsBack.Apply();
                motelsBack.Commit();
                Need(File.ReadAllBytes(Path.Combine(native,Qol.MotelsDll)).SequenceEqual(new byte[]{ 0x4D,0x5A,1,2 })
                    && File.ReadAllBytes(ini).SequenceEqual(Encoding.UTF8.GetBytes("user=settings\n"))
                    && QolRecovery.InspectRetained(store,Qol.MotelsId) == null
                    && File.ReadAllBytes(Path.Combine(store,"state.json")).SequenceEqual(stateBefore),
                    "Motels rollback restores old DLL, consumes retained snapshot and preserves user files/state");
            }
        } finally {
            Environment.SetEnvironmentVariable(OfficialModUpdates.FeatureVariable,oldFlag);
            Qol.ManifestOverride = oldManifest;
            QolCatalog.TestPins = oldPins;
            OfficialModUpdates.TestDescriptors = oldDescriptors;
            QolCatalog.ResetCache();
            QolRecovery.PublishProbe = oldPublish;
            QolRecovery.RollbackProbe = oldRollback;
        }
        Console.WriteLine("modUpdates: archive guards, injected official source, gate, preflight, update/rollback, retention and Homestead preservation checked");
    }
}
}
