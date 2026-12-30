// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;

namespace Coroq {
// Logical (non-window) checks for the W4 QoL row state/guidance, explicit
// confirmation update action, rollback action gating and localized text. The
// action runner is exercised with the existing QolDownload.Fetcher test seam
// and synthetic archives only; no network or UI window is used.
internal static class QolUpdateUiChecks {
    const string HomesteadLicense = "Homestead license (personal play and share links only)";

    static readonly string[] LocaleKeys = {
        "qolHomesteadNoSeed","qolHomesteadManualGuidance","qolWarningSaveBackup","qolWarningVehicleCollection",
        "qolUpdateManualEnable","qolUpdateAvailable","qolRollbackAvailable","qolUpdateBlockedRecord","qolUpdateBlocked",
        "qolUpdateBlockedIncompatible","qolUpdateBlockedNewer","qolUpdateBlockedDescriptor","qolUpdateBlockedUnhealthy",
        "qolUpdateBlockedPartial","qolUpdateBlockedConflict","qolUpdateAction","qolRollbackAction","qolUpdateConfirmDelta",
        "qolUpdateConfirmSource","qolUpdateConfirmLicense","qolUpdateConfirmSize","qolUpdateConfirmProvenance",
        "qolUpdateProvenanceVerified","qolUpdateConfirmAsk","qolRollbackConfirmBody","qolUpdateDone","qolRollbackDone",
        "qolUpdateFailedTitle","qolRollbackFailedTitle","qolErrorRetentionBudget","qolErrorPartial","qolErrorUpdateFailed",
        "qolErrorRollbackFailed","qolErrorUpdateRefused","qolErrorRollbackRefused","qolErrorNoRetained"
    };

    static void Need(bool ok,string what) {
        if (!ok) throw new InvalidOperationException("qolUpdateUi: " + what);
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

    static OfficialModRelease BuildHomestead(ReliabilityFixture fx,string version,string zipRel,byte[] dll,
        List<KeyValuePair<string,byte[]>> dataFiles) {
        var entries = new List<KeyValuePair<string,byte[]>>();
        entries.Add(new KeyValuePair<string,byte[]>(Qol.HomesteadDll,dll));
        int dataCount = 0; long dataBytes = 0;
        foreach (var pair in dataFiles) {
            entries.Add(pair); dataCount++; dataBytes += pair.Value.Length;
        }
        string zip = fx.Resolve(zipRel);
        MakeZip(zip,entries);
        byte[] archive = File.ReadAllBytes(zip);
        return new OfficialModRelease {
            AddonId = Qol.HomesteadId, RowId = "qol.homestead", Name = "Homestead", Version = version,
            AssetName = "test-homestead-" + version + ".zip", AssetUrl = QolCatalog.HomesteadOfficialUrl, LicenseName = HomesteadLicense,
            AssetSize = archive.Length, AssetSha256 = Sha(archive),
            RuntimeDll = Qol.HomesteadDll, RuntimeDllSize = dll.Length, RuntimeDllSha256 = Sha(dll),
            RuntimeDataDir = Qol.HomesteadData, RuntimeDataCount = dataCount, RuntimeDataBytes = dataBytes
        };
    }

    static OfficialModRelease OverBudget(OfficialModRelease source) {
        return new OfficialModRelease {
            AddonId = source.AddonId, RowId = source.RowId, Name = source.Name, Version = source.Version,
            AssetName = source.AssetName, AssetUrl = source.AssetUrl, LicenseName = source.LicenseName,
            AssetSize = source.AssetSize, AssetSha256 = source.AssetSha256,
            RuntimeDll = source.RuntimeDll, RuntimeDllSize = source.RuntimeDllSize, RuntimeDllSha256 = source.RuntimeDllSha256,
            RuntimeDataDir = source.RuntimeDataDir, RuntimeDataCount = source.RuntimeDataCount,
            RuntimeDataBytes = QolRecovery.RetentionBudgetBytes
        };
    }

    static QolBuiltInPin PinOf(OfficialModRelease r) {
        return new QolBuiltInPin {
            Id = r.AddonId, AssetSize = r.AssetSize, AssetSha256 = r.AssetSha256,
            RuntimeDll = r.RuntimeDll, RuntimeDllSize = r.RuntimeDllSize, RuntimeDllSha256 = r.RuntimeDllSha256,
            RuntimeDataDir = r.RuntimeDataDir, RuntimeDataCount = r.RuntimeDataCount, RuntimeDataBytes = r.RuntimeDataBytes
        };
    }

    static void Activate(OfficialModRelease release) {
        QolCatalog.TestPins = new Dictionary<string,QolBuiltInPin>(Files.Names) { { release.AddonId, PinOf(release) } };
        OfficialModUpdates.TestDescriptors = new Dictionary<string,OfficialModRelease>(Files.Names) { { release.AddonId, release } };
        QolCatalog.ResetCache();
    }

    static void WriteManifest(string path,OfficialModRelease release) {
        var runtime = new ArrayList();
        runtime.Add(new Dictionary<string,object> { { "path",release.RuntimeDll }, { "size",release.RuntimeDllSize }, { "sha256",release.RuntimeDllSha256 } });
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

    static void WriteState(string store,bool enabled) {
        Directory.CreateDirectory(store);
        string items = "{\"id\":\"fairraces\",\"enabled\":false},{\"id\":\"kerosene\",\"enabled\":false},{\"id\":\"spotify_radio\",\"enabled\":false},"
            + "{\"id\":\"leonida_motels\",\"enabled\":false},{\"id\":\"homestead\",\"enabled\":" + (enabled ? "true" : "false") + "}";
        File.WriteAllText(Path.Combine(store,"state.json"),"{\"schema\":1,\"items\":[" + items + "]}",new UTF8Encoding(false));
    }

    static void Install(string store,OfficialModRelease release,string zip) {
        IRecoveryTransaction txn = QolRecovery.UpdateSource(store,release).Prepare(zip);
        txn.Apply();
        txn.Commit();
    }

    static QolSnapshot Refresh(string store,string home) {
        Qol.StoreOverride = store;
        QolCatalog.ResetCache();
        QolJobs.Reset();
        return QolStore.Refresh(false,home,false);
    }

    static bool HasKey(List<QolUpdateLine> lines,string key) {
        return lines.Any(l => l != null && l.Key == key);
    }

    static bool HasKeyArg(List<QolUpdateLine> lines,string key,string arg) {
        return lines.Any(l => l != null && l.Key == key && l.Args != null && l.Args.Length > 0
            && String.Equals(Convert.ToString(l.Args[0]),arg,StringComparison.Ordinal));
    }

    internal static void TestStateAndGuidance(string parent) {
        using (var fx = new ReliabilityFixture(parent,"state")) {
            string store = fx.QolStore, manifest = fx.Resolve("manifest.json");
            Qol.ManifestOverride = manifest; Qol.SeedOverride = fx.Resolve("seed");
            byte[] oldDll = Bytes("homestead 0.4.0 dll");
            var oldData = new List<KeyValuePair<string,byte[]>> {
                new KeyValuePair<string,byte[]>("Homestead/data/a.bin",Bytes("old-a")),
                new KeyValuePair<string,byte[]>("Homestead/data/b.bin",Bytes("old-b")),
                new KeyValuePair<string,byte[]>("Homestead/README.md",Bytes("old-readme"))
            };
            OfficialModRelease oldRelease = BuildHomestead(fx,"0.4.0","archives/homestead-040.zip",oldDll,oldData);
            Activate(oldRelease);
            WriteState(store,true);
            Install(store,oldRelease,fx.Resolve("archives/homestead-040.zip"));
            byte[] oldRecordBytes = File.ReadAllBytes(OfficialModUpdates.InstalledPath(store,Qol.HomesteadId));
            byte[] newDll = Bytes("homestead 0.4.1 dll");
            var newData = new List<KeyValuePair<string,byte[]>> {
                new KeyValuePair<string,byte[]>("Homestead/data/a.bin",Bytes("new-a")),
                new KeyValuePair<string,byte[]>("Homestead/data/b.bin",Bytes("new-b")),
                new KeyValuePair<string,byte[]>("Homestead/README.md",Bytes("new-readme"))
            };
            OfficialModRelease newRelease = BuildHomestead(fx,"0.4.1","archives/homestead-041.zip",newDll,newData);
            Activate(newRelease);
            WriteManifest(manifest,newRelease);
            QolSnapshot snap = Refresh(store,fx.Home);
            QolStatus status = snap.Get(Qol.HomesteadId);
            Need(status != null && status.Enabled && status.Installed && !status.Healthy && status.ErrorKey == "qolStatusDamaged",
                "old 0.4.0 files under current 0.4.1 catalog pins remain Damaged");
            var prefs = new Preferences { mods = new List<string>(), scriptHooks = new List<string>(), scriptHooksOff = new List<string>() };
            var game = new GameEntry { ownMods = false };
            string prefBefore = Files.Json.Serialize(prefs);
            string digest = fx.DigestText(store);

            string oldFlag = Environment.GetEnvironmentVariable(OfficialModUpdates.FeatureVariable);
            try {
                Environment.SetEnvironmentVariable(OfficialModUpdates.FeatureVariable,null);
                QolUpdateRowInfo off = QolUpdateUi.Evaluate(status,prefs,game,store);
                Need(!off.UpdateAction && !off.RollbackAction && off.State == QolUpdateUiState.None,
                    "default-false update flag keeps update/rollback actions hidden");
                Need(HasKey(off.Notes,"qolHomesteadNoSeed") && HasKey(off.Notes,"qolHomesteadManualGuidance")
                    && HasKey(off.Warnings,"qolWarningSaveBackup") && HasKey(off.Warnings,"qolWarningVehicleCollection"),
                    "Homestead no-seed/manual guidance and backup/vehicle warnings are always exposed");
                Need(fx.DigestText(store) == digest && Files.Json.Serialize(prefs) == prefBefore,"flag-off evaluation is read-only");

                Environment.SetEnvironmentVariable(OfficialModUpdates.FeatureVariable,"1");
                QolUpdateRowInfo available = QolUpdateUi.Evaluate(status,prefs,game,store);
                Need(available.State == QolUpdateUiState.Available && available.UpdateAction && !available.RollbackAction
                    && available.InstalledVersion == "0.4.0" && available.TargetVersion == "0.4.1"
                    && available.Offer != null && available.Offer.State == UpdateOfferState.Available,
                    "intact old-record install offers the official update even when catalog pins mark old files Damaged");
                Need(HasKey(available.Notes,"qolUpdateAvailable") && HasKey(available.Notes,"qolHomesteadManualGuidance")
                    && HasKey(available.Warnings,"qolWarningSaveBackup") && HasKey(available.Warnings,"qolWarningVehicleCollection")
                    && !HasKey(available.Notes,"qolRollbackAvailable"),
                    "update-available note and Homestead guidance/warnings shown; no rollback action without retained set");
                Need(fx.DigestText(store) == digest && Files.Json.Serialize(prefs) == prefBefore,"available evaluation is read-only");

                Locale en = new Locale("en");
                string body = QolUpdateUi.UpdateConfirmBody(en,available,"Homestead license test","12 KB");
                Need(body.Contains("0.4.0") && body.Contains("0.4.1") && body.Contains(QolCatalog.HomesteadOfficialUrl)
                    && body.Contains("Homestead license test") && body.Contains("12 KB")
                    && body.Contains(en.T("qolUpdateProvenanceVerified"))
                    && body.Contains("Settings > General > Controller shortcut > Off")
                    && body.Contains(en.T("qolWarningSaveBackup")) && body.Contains(en.T("qolWarningVehicleCollection")),
                    "confirmation body shows version delta, official URL, license, size, provenance and Homestead warnings");

                var disabledStatus = new QolStatus { Item = status.Item, Enabled = false, Installed = status.Installed, Healthy = status.Healthy, ErrorKey = status.ErrorKey };
                QolUpdateRowInfo disabled = QolUpdateUi.Evaluate(disabledStatus,prefs,game,store);
                Need(disabled.State == QolUpdateUiState.Disabled && !disabled.UpdateAction && !disabled.RollbackAction
                    && HasKey(disabled.Notes,"qolUpdateManualEnable") && !HasKey(disabled.Notes,"qolUpdateAvailable")
                    && HasKey(disabled.Notes,"qolHomesteadManualGuidance"),
                    "disabled row exposes only manual-enable guidance (plus Homestead policy guidance) and no update/rollback action");

                string recordPath = OfficialModUpdates.InstalledPath(store,Qol.HomesteadId);
                File.WriteAllText(recordPath,"{ invalid record");
                QolUpdateRowInfo invalid = QolUpdateUi.Evaluate(status,prefs,game,store);
                Need(invalid.State == QolUpdateUiState.Blocked && !invalid.UpdateAction && HasKey(invalid.Warnings,"qolUpdateBlockedRecord"),
                    "invalid installation record shows blocked update note and no action");
                File.WriteAllBytes(recordPath,oldRecordBytes);

                prefs.mods.Add("homestead.dll");
                QolUpdateRowInfo conflict = QolUpdateUi.Evaluate(status,prefs,game,store);
                Need(conflict.State == QolUpdateUiState.Blocked && !conflict.UpdateAction
                    && HasKeyArg(conflict.Warnings,"qolUpdateBlockedConflict","homestead.dll"),
                    "global mod conflict blocks update and is shown as a warning");
                prefs.mods.Clear();
                var ownGame = new GameEntry { ownMods = true, mods = new List<string> { "homestead.dll" } };
                QolUpdateRowInfo ownConflict = QolUpdateUi.Evaluate(status,prefs,ownGame,store);
                Need(ownConflict.State == QolUpdateUiState.Blocked && !ownConflict.UpdateAction
                    && HasKeyArg(ownConflict.Warnings,"qolUpdateBlockedConflict","homestead.dll"),
                    "per-game ownMods conflict blocks update through effective inventory");
                Need(ownGame.mods.SequenceEqual(new[]{ "homestead.dll" }),"conflict evaluation does not mutate ownMods lists");

                File.WriteAllText(Path.Combine(store,".partial-homestead"),"partial");
                QolUpdateRowInfo partial = QolUpdateUi.Evaluate(status,prefs,game,store);
                Need(partial.State == QolUpdateUiState.Blocked && !partial.UpdateAction && HasKey(partial.Warnings,"qolUpdateBlockedPartial"),
                    "partial marker blocks update with a blocked note");
                File.Delete(Path.Combine(store,".partial-homestead"));

                string managedA = Path.Combine(store,"native",Qol.HomesteadData,"data","a.bin");
                byte[] goodA = File.ReadAllBytes(managedA);
                File.WriteAllBytes(managedA,Bytes("tampered"));
                QolUpdateRowInfo unhealthy = QolUpdateUi.Evaluate(status,prefs,game,store);
                Need(unhealthy.State == QolUpdateUiState.Blocked && !unhealthy.UpdateAction
                    && HasKey(unhealthy.Warnings,"qolUpdateBlockedUnhealthy"),
                    "tampered managed release blocks update with an unhealthy note");
                File.WriteAllBytes(managedA,goodA);

                OfficialModUpdates.TestDescriptors = new Dictionary<string,OfficialModRelease>(Files.Names) { { Qol.HomesteadId, OverBudget(newRelease) } };
                QolUpdateRowInfo incompatible = QolUpdateUi.Evaluate(status,prefs,game,store);
                Need(incompatible.State == QolUpdateUiState.Incompatible && !incompatible.UpdateAction
                    && HasKeyArg(incompatible.Warnings,"qolUpdateBlockedIncompatible","0.4.1")
                    && QolRecovery.RetentionBudgetBytes == 128L * 1024 * 1024,
                    "over-budget target shows incompatible note and keeps the 128 MiB retention budget");
                Activate(newRelease);
                QolUpdateRowInfo restored = QolUpdateUi.Evaluate(status,prefs,game,store);
                Need(restored.State == QolUpdateUiState.Available && restored.UpdateAction,"restored target is available again");
                Need(File.ReadAllBytes(recordPath).SequenceEqual(oldRecordBytes),"UI evaluation does not rewrite the installed record");
            } finally {
                Environment.SetEnvironmentVariable(OfficialModUpdates.FeatureVariable,oldFlag);
            }
        }
    }

    internal static void TestUpdateRollbackFlow(string parent) {
        using (var fx = new ReliabilityFixture(parent,"flow")) {
            string store = fx.QolStore, manifest = fx.Resolve("manifest.json");
            Qol.ManifestOverride = manifest; Qol.SeedOverride = fx.Resolve("seed");
            byte[] oldDll = Bytes("flow 0.4.0 dll");
            byte[] oldA = Bytes("flow-old-a"), oldB = Bytes("flow-old-b"), oldReadme = Bytes("flow-old-readme");
            var oldData = new List<KeyValuePair<string,byte[]>> {
                new KeyValuePair<string,byte[]>("Homestead/data/a.bin",oldA),
                new KeyValuePair<string,byte[]>("Homestead/data/b.bin",oldB),
                new KeyValuePair<string,byte[]>("Homestead/README.md",oldReadme)
            };
            OfficialModRelease oldRelease = BuildHomestead(fx,"0.4.0","archives/homestead-040.zip",oldDll,oldData);
            Activate(oldRelease);
            WriteState(store,true);
            Install(store,oldRelease,fx.Resolve("archives/homestead-040.zip"));
            string recordPath = OfficialModUpdates.InstalledPath(store,Qol.HomesteadId);
            byte[] oldRecordBytes = File.ReadAllBytes(recordPath);
            string statePath = Path.Combine(store,"state.json");
            byte[] stateBefore = File.ReadAllBytes(statePath);

            var userPaths = new List<string> {
                Path.Combine(store,"native",Qol.HomesteadData,"homestead-settings.tsv"),
                Path.Combine(store,"native",Qol.HomesteadData,"Christmas-1.hsp"),
                Path.Combine(store,"native",Qol.HomesteadData,"logs","main.log"),
                Path.Combine(store,"native",Qol.HomesteadData,"layouts","player.dat"),
                Path.Combine(store,"native",Qol.HomesteadData,"owned","owned.json"),
                Path.Combine(store,"native",Qol.HomesteadData,"saves","slot1.sav"),
                Path.Combine(store,"native",Qol.HomesteadData,"extra-pack","user.pak")
            };
            byte[][] userBytes = {
                Bytes("controller_shortcut=Off\n"),new byte[]{ 0x43,0x48,0x52,0x49,0x53,0x54,0x4D,0x41,0x53,0x00,0xFF },
                Bytes("log line\n"),new byte[]{ 1,2,3 },Bytes("{\"owned\":true}\n"),new byte[]{ 8,8,8,8 },new byte[]{ 7,7,6,6 }
            };
            for (int i = 0; i < userPaths.Count; i++) {
                Directory.CreateDirectory(Path.GetDirectoryName(userPaths[i]));
                File.WriteAllBytes(userPaths[i],userBytes[i]);
            }
            Action<string> userFilesIntact = delegate(string what) {
                for (int i = 0; i < userPaths.Count; i++) {
                    Need(File.Exists(userPaths[i]) && File.ReadAllBytes(userPaths[i]).SequenceEqual(userBytes[i]),
                        what + ": user file preserved " + Path.GetFileName(userPaths[i]));
                }
            };

            byte[] newDll = Bytes("flow 0.4.1 dll");
            byte[] newA = Bytes("flow-new-a"), newC = Bytes("flow-new-c"), newReadme = Bytes("flow-new-readme");
            var newData = new List<KeyValuePair<string,byte[]>> {
                new KeyValuePair<string,byte[]>("Homestead/data/a.bin",newA),
                new KeyValuePair<string,byte[]>("Homestead/data/c.bin",newC),
                new KeyValuePair<string,byte[]>("Homestead/README.md",newReadme)
            };
            OfficialModRelease newRelease = BuildHomestead(fx,"0.4.1","archives/homestead-041.zip",newDll,newData);
            string newZip = fx.Resolve("archives/homestead-041.zip");
            Activate(newRelease);
            WriteManifest(manifest,newRelease);

            string oldFlag = Environment.GetEnvironmentVariable(OfficialModUpdates.FeatureVariable);
            int fetches = 0; string fetchedUrl = null; long fetchedSize = -1; string fetchedSha = null;
            try {
                Environment.SetEnvironmentVariable(OfficialModUpdates.FeatureVariable,"1");
                QolSnapshot snap = Refresh(store,fx.Home);
                var prefs = new Preferences { mods = new List<string>(), scriptHooks = new List<string>(), scriptHooksOff = new List<string>() };
                var game = new GameEntry { ownMods = false };
                QolUpdateRowInfo info = QolUpdateUi.Evaluate(snap.Get(Qol.HomesteadId),prefs,game,store);
                Need(info.State == QolUpdateUiState.Available && info.UpdateAction && info.Offer != null,"flow starts with available update");

                QolDownload.Fetcher = delegate(string url,string dest,long expectedSize,string expectedSha,Action<long> progress) {
                    fetches++; fetchedUrl = url; fetchedSize = expectedSize; fetchedSha = expectedSha;
                    byte[] bytes = File.ReadAllBytes(newZip);
                    File.WriteAllBytes(dest,bytes);
                    if (progress != null) progress(bytes.Length);
                };
                string digestBefore = fx.DigestText(store);
                var progressSteps = new List<int>();
                QolInstallOutcome refused = QolUpdateUi.ExecuteUpdate(store,info.Offer,info.Target,false,null,delegate(int p) { progressSteps.Add(p); });
                Need(!refused.Ok && refused.ErrorKey == "qolErrorUpdateRefused" && fetches == 0
                    && fx.DigestText(store) == digestBefore,"update refuses without explicit confirmation and downloads nothing");
                var conflictList = new List<ModConflict> { new ModConflict { OtherName = "homestead.dll", OtherSource = ModInventory.SourceUserMod } };
                QolInstallOutcome conflictRefused = QolUpdateUi.ExecuteUpdate(store,info.Offer,info.Target,true,conflictList,null);
                Need(!conflictRefused.Ok && conflictRefused.ErrorKey == "qolErrorConflict" && conflictRefused.ErrorArg == "homestead.dll" && fetches == 0,
                    "update action refuses a mod conflict before downloading");

                QolRecovery.PublishProbe = delegate(string target,int index) { if (index == 1) throw new IOException("AV lock"); };
                QolInstallOutcome failed = QolUpdateUi.ExecuteUpdate(store,info.Offer,info.Target,true,null,null);
                QolRecovery.PublishProbe = null;
                Need(!failed.Ok && failed.ErrorKey == "qolErrorWrite" && fetches == 1 && fetchedUrl == QolCatalog.HomesteadOfficialUrl
                    && fetchedSize == newRelease.AssetSize && fetchedSha == newRelease.AssetSha256,
                    "explicit update downloads once from the pinned official URL/size/SHA and reports publish failure");
                Need(fx.DigestText(store) == digestBefore && File.ReadAllBytes(recordPath).SequenceEqual(oldRecordBytes)
                    && QolRecovery.InspectRetained(store,Qol.HomesteadId) == null
                    && !File.Exists(QolRecovery.PartialMarker(store,Qol.HomesteadId))
                    && !File.Exists(QolRecovery.JournalPath(store,Qol.HomesteadId)),
                    "failed update action rolls back to exact old state with no retained set or marker");
                userFilesIntact("failed update action");

                progressSteps.Clear();
                QolInstallOutcome updated = QolUpdateUi.ExecuteUpdate(store,info.Offer,info.Target,true,null,delegate(int p) { progressSteps.Add(p); });
                Need(updated.Ok && fetches == 2,"explicit confirmed update succeeds after one official download");
                Need(progressSteps.Count > 0 && progressSteps[progressSteps.Count - 1] == 100 && progressSteps.All(p => p >= 0 && p <= 100),"update progress reaches 100");
                Need(File.ReadAllBytes(Path.Combine(store,"native",Qol.HomesteadDll)).SequenceEqual(newDll)
                    && File.ReadAllBytes(Path.Combine(store,"native",Qol.HomesteadData,"data","a.bin")).SequenceEqual(newA)
                    && File.ReadAllBytes(Path.Combine(store,"native",Qol.HomesteadData,"data","c.bin")).SequenceEqual(newC)
                    && !File.Exists(Path.Combine(store,"native",Qol.HomesteadData,"data","b.bin")),
                    "update installs new release files and removes retired managed file");
                InstalledModRelease updatedRecord = QolRecovery.ReadInstalledStrict(store,Qol.HomesteadId);
                Need(updatedRecord != null && updatedRecord.version == "0.4.1",
                    "installed record advances to the new official version");
                RetainedSnapshot retained = QolRecovery.InspectRetained(store,Qol.HomesteadId);
                Need(retained != null && retained.Version == "0.4.0"
                    && File.ReadAllBytes(retained.FileSource(Qol.HomesteadDll)).SequenceEqual(oldDll)
                    && File.ReadAllBytes(retained.FileSource("Homestead/data/b.bin")).SequenceEqual(oldB),
                    "one verified previous release is retained for rollback");
                Need(!Directory.Exists(Path.Combine(store,".staging")) && !File.Exists(QolRecovery.PartialMarker(store,Qol.HomesteadId))
                    && !File.Exists(QolRecovery.JournalPath(store,Qol.HomesteadId)),"successful update action cleans staging and markers");
                Need(File.ReadAllBytes(statePath).SequenceEqual(stateBefore),"update action leaves state.json enabled/files untouched");
                userFilesIntact("successful update");

                QolStatus statusAfter = Refresh(store,fx.Home).Get(Qol.HomesteadId);
                string digestAfterUpdate = fx.DigestText(store);
                QolUpdateRowInfo after = QolUpdateUi.Evaluate(statusAfter,prefs,game,store);
                Need(after.State == QolUpdateUiState.UpToDate && !after.UpdateAction && after.RollbackAction
                    && after.RetainedVersion == "0.4.0" && HasKey(after.Notes,"qolRollbackAvailable")
                    && HasKey(after.Notes,"qolHomesteadNoSeed") && HasKey(after.Warnings,"qolWarningVehicleCollection"),
                    "after update the row is up to date and exposes the retained rollback action plus Homestead guidance");
                Need(fx.DigestText(store) == digestAfterUpdate,"post-update row evaluation is read-only");
                Locale en = new Locale("en");
                string rollbackBody = QolUpdateUi.RollbackConfirmBody(en,after);
                Need(rollbackBody.Contains("0.4.0") && rollbackBody.Contains("0.4.1") && rollbackBody.Contains("no network"),
                    "rollback confirmation states versions and no network use");

                var disabledStatus = new QolStatus { Item = snap.Get(Qol.HomesteadId).Item, Enabled = false, Installed = true, Healthy = true };
                QolUpdateRowInfo disabled = QolUpdateUi.Evaluate(disabledStatus,prefs,game,store);
                Need(disabled.State == QolUpdateUiState.Disabled && !disabled.UpdateAction && !disabled.RollbackAction
                    && HasKey(disabled.Notes,"qolUpdateManualEnable") && !HasKey(disabled.Notes,"qolRollbackAvailable"),
                    "disabled row hides both update and rollback actions and shows manual-enable guidance");

                QolInstallOutcome rbRefused = QolUpdateUi.ExecuteRollback(store,Qol.HomesteadId,false,null);
                Need(!rbRefused.Ok && rbRefused.ErrorKey == "qolErrorRollbackRefused" && fetches == 2
                    && QolRecovery.InspectRetained(store,Qol.HomesteadId) != null,
                    "rollback refuses without explicit confirmation, uses no network and keeps retained snapshot");

                QolRecovery.PublishProbe = delegate(string target,int index) { if (index == 1) throw new IOException("AV lock"); };
                QolInstallOutcome rbFailed = QolUpdateUi.ExecuteRollback(store,Qol.HomesteadId,true,null);
                QolRecovery.PublishProbe = null;
                Need(!rbFailed.Ok && rbFailed.ErrorKey == "qolErrorWrite" && fetches == 2,
                    "rollback publish failure is rolled back without network");
                Need(QolRecovery.ReadInstalledStrict(store,Qol.HomesteadId).version == "0.4.1"
                    && QolRecovery.InspectRetained(store,Qol.HomesteadId) != null
                    && !File.Exists(QolRecovery.PartialMarker(store,Qol.HomesteadId)),
                    "failed rollback leaves the newer release and retained snapshot intact");

                progressSteps.Clear();
                QolInstallOutcome rolledBack = QolUpdateUi.ExecuteRollback(store,Qol.HomesteadId,true,delegate(int p) { progressSteps.Add(p); });
                Need(rolledBack.Ok && fetches == 2,"explicit rollback succeeds without any network use");
                Need(progressSteps.Count > 0 && progressSteps[progressSteps.Count - 1] == 100,"rollback progress reaches 100");
                Need(File.ReadAllBytes(Path.Combine(store,"native",Qol.HomesteadDll)).SequenceEqual(oldDll)
                    && File.ReadAllBytes(Path.Combine(store,"native",Qol.HomesteadData,"data","a.bin")).SequenceEqual(oldA)
                    && File.ReadAllBytes(Path.Combine(store,"native",Qol.HomesteadData,"data","b.bin")).SequenceEqual(oldB)
                    && !File.Exists(Path.Combine(store,"native",Qol.HomesteadData,"data","c.bin")),
                    "rollback restores exact previous managed files and removes newer-only file");
                Need(File.ReadAllBytes(recordPath).SequenceEqual(oldRecordBytes) && QolRecovery.InspectRetained(store,Qol.HomesteadId) == null,
                    "rollback restores exact old record and consumes retained snapshot");
                Need(File.ReadAllBytes(statePath).SequenceEqual(stateBefore) && fx.DigestText(store) == digestBefore,
                    "rollback preserves state.json and returns store to pre-update bytes");
                userFilesIntact("successful rollback");

                QolUpdateRowInfo again = QolUpdateUi.Evaluate(Refresh(store,fx.Home).Get(Qol.HomesteadId),prefs,game,store);
                Need(again.State == QolUpdateUiState.Available && again.UpdateAction && !again.RollbackAction,
                    "after rollback the official update is offered again and no rollback action remains");

                // Rollback core preserves disabled state (disabled stays disabled; never auto-enables).
                QolInstallOutcome updatedAgain = QolUpdateUi.ExecuteUpdate(store,again.Offer,again.Target,true,null,null);
                Need(updatedAgain.Ok && QolRecovery.InspectRetained(store,Qol.HomesteadId) != null,"second update recreates retained snapshot");
                QolStore.SetEnabled(Qol.HomesteadId,false,fx.Home);
                QolSnapshot disabledSnap = Refresh(store,fx.Home);
                Need(!disabledSnap.Get(Qol.HomesteadId).Enabled,"Homestead is disabled before rollback");
                QolUpdateRowInfo disabledWithRetained = QolUpdateUi.Evaluate(disabledSnap.Get(Qol.HomesteadId),prefs,game,store);
                Need(disabledWithRetained.State == QolUpdateUiState.Disabled && !disabledWithRetained.RollbackAction,
                    "disabled row does not offer rollback even with a retained snapshot");
                QolInstallOutcome rollbackWhileOff = QolUpdateUi.ExecuteRollback(store,Qol.HomesteadId,true,null);
                Need(rollbackWhileOff.Ok,"rollback core runs while disabled");
                var afterState = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(statePath));
                bool homesteadEnabled = true;
                foreach (Dictionary<string,object> item in (ArrayList)afterState["items"])
                    if (Convert.ToString(item["id"]) == Qol.HomesteadId) homesteadEnabled = (bool)item["enabled"];
                Need(!homesteadEnabled,"rollback never auto-enables a disabled add-on");
                userFilesIntact("disabled rollback");
            } finally {
                QolDownload.Fetcher = null;
                QolRecovery.PublishProbe = null;
                QolRecovery.RollbackProbe = null;
                Environment.SetEnvironmentVariable(OfficialModUpdates.FeatureVariable,oldFlag);
                QolJobs.Reset();
            }
        }
    }

    internal static void TestLocales() {
        Locale en = new Locale("en");
        Need(en.T("qolHomesteadManualGuidance").Contains("Settings > General > Controller shortcut > Off"),
            "English manual guidance names Settings > General > Controller shortcut > Off");
        foreach (string code in Locale.Codes) {
            Locale loc = new Locale(code);
            foreach (string key in LocaleKeys) {
                Need(loc.Strings.ContainsKey(key) && !String.IsNullOrWhiteSpace(loc.Strings[key]),code + ": key " + key);
                string expected = en.Strings[key], actual = loc.Strings[key];
                string[] slots = { "{0}","{1}" };
                foreach (string slot in slots) {
                    int want = Regex.Matches(expected,Regex.Escape(slot)).Count;
                    int got = Regex.Matches(actual,Regex.Escape(slot)).Count;
                    Need(want == got,code + ": placeholder parity " + key + " " + slot + " (" + want + "/" + got + ")");
                }
            }
        }
        string[] a2Keys = { "profileExport","profileImport","profileExportAsk","profileExportBody","profileExportDo","profileExported",
            "profileImportAsk","profileImportBody","profileImportDo","profileImported","profileBundleFilter","profileBundleOnlyPlayer",
            "profileBundleBadArchive","profileBundleTooLarge","profileBundleBadManifest","backupReason.beforeProfileImport" };
        foreach (string key in a2Keys) Need(en.Strings.ContainsKey(key),"profile bundle key preserved: " + key);
        Need(en.Strings.ContainsKey("qolCredit") && en.Strings.ContainsKey("qolDownloadConfirm") && en.Strings.ContainsKey("discordPresence"),
            "baseline locale keys preserved");
    }

    internal static void TestJobWrapper() {
        QolJobs.Reset();
        var gate = new ManualResetEvent(false);
        int changes = 0; bool done = false; QolInstallOutcome outcome = null;
        bool started = QolJobs.StartUpdate("job-test",
            delegate(Action<int> report) {
                report(15);
                gate.WaitOne(5000);
                report(100);
                return QolInstallOutcome.Success();
            },
            delegate(int percent) { Interlocked.Increment(ref changes); },
            delegate(QolInstallOutcome result) { outcome = result; done = true; });
        Need(started && QolJobs.Busy("job-test"),"StartUpdate marks the job busy");
        bool duplicate = QolJobs.StartUpdate("job-test",delegate(Action<int> report) { return QolInstallOutcome.Success(); },null,null);
        Need(!duplicate,"StartUpdate refuses a second job in the busy slot");
        gate.Set();
        DateTime deadline = DateTime.UtcNow.AddSeconds(5);
        while (!done && DateTime.UtcNow < deadline) Thread.Sleep(10);
        gate.Close();
        Need(done && outcome != null && outcome.Ok && changes > 0 && !QolJobs.Busy("job-test"),"StartUpdate completes with progress and success outcome");
        bool errorDone = false; QolInstallOutcome errorOutcome = null;
        bool startedError = QolJobs.StartUpdate("job-error",delegate(Action<int> report) {
            report(10);
            return QolInstallOutcome.Error("qolErrorUpdateFailed","fixture failure");
        },null,delegate(QolInstallOutcome result) { errorOutcome = result; errorDone = true; });
        deadline = DateTime.UtcNow.AddSeconds(5);
        while (!errorDone && DateTime.UtcNow < deadline) Thread.Sleep(10);
        Need(startedError && errorDone && errorOutcome != null && !errorOutcome.Ok && errorOutcome.ErrorKey == "qolErrorUpdateFailed",
            "StartUpdate returns the work error outcome");
        QolJobView view = QolJobs.Get("job-error");
        Need(view != null && !view.Busy && view.ErrorKey == "qolErrorUpdateFailed","StartUpdate records the job error for the row warning");
        QolJobs.Reset();
    }

    internal static void Run(string root) {
        Need(!String.IsNullOrEmpty(root) && Path.IsPathRooted(root),"test root is rooted");
        string parent = Path.Combine(root,"qol-update-ui");
        Directory.CreateDirectory(parent);
        string oldStore = Qol.StoreOverride, oldSeed = Qol.SeedOverride, oldManifest = Qol.ManifestOverride;
        Dictionary<string,QolBuiltInPin> oldPins = QolCatalog.TestPins;
        Dictionary<string,OfficialModRelease> oldDescriptors = OfficialModUpdates.TestDescriptors;
        var oldFetcher = QolDownload.Fetcher;
        Action<string,int> oldPublish = QolRecovery.PublishProbe;
        Action oldRollback = QolRecovery.RollbackProbe;
        string oldFlag = Environment.GetEnvironmentVariable(OfficialModUpdates.FeatureVariable);
        try {
            TestLocales();
            TestStateAndGuidance(parent);
            TestUpdateRollbackFlow(parent);
            TestJobWrapper();
        } finally {
            Qol.StoreOverride = oldStore; Qol.SeedOverride = oldSeed; Qol.ManifestOverride = oldManifest;
            QolCatalog.TestPins = oldPins;
            OfficialModUpdates.TestDescriptors = oldDescriptors;
            QolDownload.Fetcher = oldFetcher;
            QolRecovery.PublishProbe = oldPublish;
            QolRecovery.RollbackProbe = oldRollback;
            Environment.SetEnvironmentVariable(OfficialModUpdates.FeatureVariable,oldFlag);
            QolCatalog.ResetCache();
            QolJobs.Reset();
        }
        Console.WriteLine("qolUpdateUi: localized update/rollback/guidance keys in 9 locales; default-false flag, available/blocked/incompatible/disabled row states, Homestead no-seed/manual guidance + warnings, per-game conflict preflight, explicit confirmation, pinned official fetch, update failure rollback, retained-only rollback action, rollback failure/success, disabled-state preservation and QolJobs update wrapper checked");
    }
}
}
