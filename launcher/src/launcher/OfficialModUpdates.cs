// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;

namespace Coroq {
// Official release metadata for the two catalogue-managed native QoL add-ons.
// This slice has no network/HTTP/URL fetch path: descriptors come from the
// built-in pins (or an injected test descriptor), and update checks consume an
// explicitly injected IOfficialUpdateSource only.
internal sealed class OfficialModRelease {
    internal string AddonId, RowId, Name, Version, AssetName, AssetUrl, LicenseName;
    internal string RuntimeDll, RuntimeDataDir, AssetSha256, RuntimeDllSha256;
    internal long AssetSize, RuntimeDllSize, RuntimeDataBytes;
    internal int RuntimeDataCount;

    internal RecoveryPin ArchivePin() { return new RecoveryPin { Size = AssetSize, Sha256 = AssetSha256 }; }
    internal RecoveryPin RuntimePin() { return new RecoveryPin { Size = RuntimeDllSize, Sha256 = RuntimeDllSha256 }; }
    internal long ManagedBytes { get { return RuntimeDllSize + RuntimeDataBytes; } }

    internal QolCatalogItem CatalogItem() {
        var item = new QolCatalogItem {
            Id = AddonId, RowId = RowId, Name = Name, Version = Version, DownloadOnly = true, DefaultEnabled = false,
            AssetName = AssetName, AssetUrl = AssetUrl, AssetSize = AssetSize, AssetSha256 = AssetSha256,
            RuntimeDll = RuntimeDll, RuntimeDllSize = RuntimeDllSize, RuntimeDllSha256 = RuntimeDllSha256,
            RuntimeDataDir = RuntimeDataDir, RuntimeDataCount = RuntimeDataCount, RuntimeDataBytes = RuntimeDataBytes,
            RuntimePinValid = true, LicenseName = LicenseName
        };
        item.RuntimeFiles.Add(new QolRuntimeFile { Path = RuntimeDll, Size = RuntimeDllSize, Sha256 = RuntimeDllSha256 });
        if (!String.IsNullOrEmpty(RuntimeDataDir))
            item.RuntimeFiles.Add(new QolRuntimeFile { Path = RuntimeDataDir, IsDir = true, FileCount = RuntimeDataCount, TotalBytes = RuntimeDataBytes });
        return item;
    }
}

internal sealed class QolReleaseFile {
    public string path { get; set; }
    public long size { get; set; }
    public string sha256 { get; set; }
}

// Stored installation record (<qol store>\installed\<addonId>.json), strict
// format "indica-qol-installation" v1. It is launcher-owned metadata and is
// never read from add-on files or used to auto-enable/auto-update anything.
internal sealed class InstalledModRelease {
    internal const string FormatName = "indica-qol-installation";
    internal const int FormatSchema = 1;

    public string format { get; set; }
    public int schema { get; set; }
    public string addonId { get; set; }
    public string version { get; set; }
    public long archiveSize { get; set; }
    public string archiveSha256 { get; set; }
    public string sourceUrl { get; set; }
    public string licenseName { get; set; }
    public string runtimeDll { get; set; }
    public long runtimeDllSize { get; set; }
    public string runtimeDllSha256 { get; set; }
    public string runtimeDataDir { get; set; }
    public int runtimeDataCount { get; set; }
    public long runtimeDataBytes { get; set; }
    public bool provenanceVerified { get; set; }
    public bool licenseVerified { get; set; }
    public string previousVersion { get; set; }
    public long previousArchiveSize { get; set; }
    public string previousArchiveSha256 { get; set; }
    public List<QolReleaseFile> files { get; set; }

    internal RecoveryPin ArchivePin() { return new RecoveryPin { Size = archiveSize, Sha256 = archiveSha256 }; }
    internal RecoveryPin RuntimePin() { return new RecoveryPin { Size = runtimeDllSize, Sha256 = runtimeDllSha256 }; }
}

internal static class OfficialModUpdates {
    internal const string FeatureVariable = "COROQ_MOD_UPDATES";
    internal const string SourceKind = "builtin-pinned-descriptor";
    internal static readonly string[] OfficialAddonIds = { Qol.MotelsId, Qol.HomesteadId };

    // Test-only seam: synthetic descriptors let suites exercise update/rollback
    // without the real large official archives. Null in production.
    internal static Dictionary<string,OfficialModRelease> TestDescriptors;

    // Conservative default: false unless the explicit feature switch is "1".
    internal static bool Enabled { get { return String.Equals(Environment.GetEnvironmentVariable(FeatureVariable),"1",StringComparison.Ordinal); } }

    internal static string OfficialUrl(string addonId) {
        if (String.Equals(addonId,Qol.MotelsId,StringComparison.OrdinalIgnoreCase)) return QolCatalog.MotelsOfficialUrl;
        if (String.Equals(addonId,Qol.HomesteadId,StringComparison.OrdinalIgnoreCase)) return QolCatalog.HomesteadOfficialUrl;
        return null;
    }

    internal static string ExpectedDll(string addonId) {
        if (String.Equals(addonId,Qol.MotelsId,StringComparison.OrdinalIgnoreCase)) return Qol.MotelsDll;
        if (String.Equals(addonId,Qol.HomesteadId,StringComparison.OrdinalIgnoreCase)) return Qol.HomesteadDll;
        return null;
    }

    internal static string ExpectedDataDir(string addonId) {
        if (String.Equals(addonId,Qol.HomesteadId,StringComparison.OrdinalIgnoreCase)) return Qol.HomesteadData;
        return null;
    }

    internal static bool SafeVersion(string version) {
        if (String.IsNullOrEmpty(version) || version.Length > 64 || version == "." || version == "..") return false;
        foreach (char c in version) {
            if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c == '.' || c == '-' || c == '_')) return false;
        }
        return true;
    }

    internal static OfficialModRelease Descriptor(string addonId) {
        if (String.IsNullOrEmpty(addonId)) return null;
        OfficialModRelease test;
        if (TestDescriptors != null && TestDescriptors.TryGetValue(addonId,out test) && test != null) return test;
        QolBuiltInPin pin = QolCatalog.BuiltInPin(addonId);
        if (pin == null) return null;
        if (String.Equals(addonId,Qol.MotelsId,StringComparison.OrdinalIgnoreCase)) {
            return new OfficialModRelease {
                AddonId = Qol.MotelsId, RowId = "qol.leonida_motels", Name = "Leonida Motels", Version = "0.8.0",
                AssetName = "Leonida-Motels-v0.8.0.zip", AssetUrl = QolCatalog.MotelsOfficialUrl, LicenseName = "All rights reserved",
                AssetSize = pin.AssetSize, AssetSha256 = pin.AssetSha256,
                RuntimeDll = pin.RuntimeDll, RuntimeDllSize = pin.RuntimeDllSize, RuntimeDllSha256 = pin.RuntimeDllSha256,
                RuntimeDataDir = pin.RuntimeDataDir, RuntimeDataCount = pin.RuntimeDataCount, RuntimeDataBytes = pin.RuntimeDataBytes
            };
        }
        if (String.Equals(addonId,Qol.HomesteadId,StringComparison.OrdinalIgnoreCase)) {
            return new OfficialModRelease {
                AddonId = Qol.HomesteadId, RowId = "qol.homestead", Name = "Homestead", Version = "0.4.1",
                AssetName = "Homestead-0.4.1.zip", AssetUrl = QolCatalog.HomesteadOfficialUrl, LicenseName = "Homestead license (personal play and share links only)",
                AssetSize = pin.AssetSize, AssetSha256 = pin.AssetSha256,
                RuntimeDll = pin.RuntimeDll, RuntimeDllSize = pin.RuntimeDllSize, RuntimeDllSha256 = pin.RuntimeDllSha256,
                RuntimeDataDir = pin.RuntimeDataDir, RuntimeDataCount = pin.RuntimeDataCount, RuntimeDataBytes = pin.RuntimeDataBytes
            };
        }
        return null;
    }

    // Read-only deterministic offer built from a pinned descriptor; never
    // downloads, installs, enables or edits preferences/state.
    internal static OfficialUpdateOffer Offer(OfficialModRelease release,string installedVersion,RecoveryPin previous,bool enabled,bool compatible) {
        if (release == null) return BlockedOffer(null,null,"unknown-official-addon",installedVersion,UpdateOfferState.Blocked);
        var offer = new OfficialUpdateOffer {
            AddonId = release.AddonId, Name = release.Name, InstalledVersion = installedVersion ?? "",
            OfficialVersion = release.Version, SourceUrl = release.AssetUrl, LicenseName = release.LicenseName,
            Archive = release.ArchivePin(), Previous = CopyPin(previous),
            ProvenanceVerified = true, LicenseVerified = true, Compatible = compatible, Enabled = enabled,
            State = UpdateOfferState.Blocked
        };
        if (String.IsNullOrEmpty(installedVersion)) {
            offer.State = UpdateOfferState.Unmanaged;
            AddBlocker(offer,"unmanaged-entry");
            return offer;
        }
        if (!enabled) AddBlocker(offer,"disabled-mod-preserved");
        if (!compatible) AddBlocker(offer,"compatibility-blocked");
        ReleaseNumber inst = ReleaseNumber.Parse(installedVersion), official = ReleaseNumber.Parse(release.Version);
        if (inst == null || official == null) AddBlocker(offer,"version-invalid");
        else if (inst.CompareTo(official) > 0) AddBlocker(offer,"installed-newer-than-official");
        if (offer.Blockers.Count > 0) offer.State = UpdateOfferState.Blocked;
        else if (inst.CompareTo(official) == 0) offer.State = UpdateOfferState.UpToDate;
        else offer.State = UpdateOfferState.Available;
        AddWarnings(offer,release.AddonId);
        return offer;
    }

    // Injected official-source check. The source only supplies metadata; every
    // field is validated against the built-in pinned descriptor. This method is
    // read-only and never fetches or mutates anything.
    internal static OfficialUpdateOffer Check(IOfficialUpdateSource source,string addonId,string installedVersion,string qolStore = null) {
        OfficialModRelease release = Descriptor(addonId);
        if (release == null) return BlockedOffer(null,addonId,"unknown-official-addon",installedVersion,UpdateOfferState.Blocked);
        if (!Enabled) return BlockedOffer(release,addonId,"feature-disabled",installedVersion,UpdateOfferState.Blocked);
        if (String.IsNullOrEmpty(installedVersion)) return BlockedOffer(release,addonId,"unmanaged-entry",installedVersion,UpdateOfferState.Unmanaged);
        if (!String.IsNullOrEmpty(qolStore)) {
            string recordPath = InstalledPath(qolStore,release.AddonId);
            if (!File.Exists(recordPath)) return BlockedOffer(release,addonId,"unmanaged-entry",installedVersion,UpdateOfferState.Unmanaged);
            if (QolRecovery.ReadInstalledStrict(qolStore,release.AddonId) == null)
                return BlockedOffer(release,addonId,"installed-record-invalid",installedVersion,UpdateOfferState.Blocked);
        }
        if (source == null) return BlockedOffer(release,addonId,"official-source-missing",installedVersion,UpdateOfferState.Blocked);
        OfficialUpdateOffer raw;
        try { raw = source.Check(addonId,installedVersion); }
        catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return BlockedOffer(release,addonId,"source-error",installedVersion,UpdateOfferState.Blocked);
        }
        if (raw == null) return BlockedOffer(release,addonId,"no-offer",installedVersion,UpdateOfferState.Blocked);
        return ValidateOffer(raw,release,addonId,installedVersion,qolStore);
    }

    static OfficialUpdateOffer ValidateOffer(OfficialUpdateOffer raw,OfficialModRelease release,string addonId,string installedVersion,string qolStore) {
        var offer = new OfficialUpdateOffer {
            AddonId = release.AddonId, Name = release.Name, InstalledVersion = installedVersion ?? "",
            OfficialVersion = raw.OfficialVersion, SourceUrl = raw.SourceUrl, LicenseName = raw.LicenseName,
            Archive = CopyPin(raw.Archive), Previous = CopyPin(raw.Previous),
            ProvenanceVerified = raw.ProvenanceVerified, LicenseVerified = raw.LicenseVerified,
            Compatible = raw.Compatible, Enabled = raw.Enabled, State = UpdateOfferState.Blocked
        };
        if (raw.Blockers != null) foreach (string b in raw.Blockers) if (!String.IsNullOrEmpty(b)) AddBlocker(offer,b);
        AddWarnings(offer,release.AddonId);
        bool match = String.Equals(raw.AddonId,addonId,StringComparison.OrdinalIgnoreCase)
            && String.Equals(raw.OfficialVersion,release.Version,StringComparison.Ordinal)
            && String.Equals(raw.SourceUrl,release.AssetUrl,StringComparison.Ordinal)
            && String.Equals(raw.LicenseName,release.LicenseName,StringComparison.Ordinal)
            && PinsEqual(raw.Archive,release.ArchivePin());
        if (!match) {
            offer.ProvenanceVerified = false;
            offer.LicenseVerified = false;
            AddBlocker(offer,"official-descriptor-mismatch");
        }
        if (raw.State == UpdateOfferState.Blocked) AddBlocker(offer,"source-blocked");
        if (raw.State == UpdateOfferState.Unmanaged) {
            AddBlocker(offer,"unmanaged-entry");
            offer.State = UpdateOfferState.Unmanaged;
            return offer;
        }
        if (!offer.Enabled) AddBlocker(offer,"disabled-mod-preserved");
        if (!offer.ProvenanceVerified) AddBlocker(offer,"provenance-unverified");
        if (!offer.LicenseVerified) AddBlocker(offer,"license-unverified");
        if (!offer.Compatible) AddBlocker(offer,"compatibility-blocked");
        if (!String.IsNullOrEmpty(qolStore)) {
            InstalledModRelease record = QolRecovery.ReadInstalledStrict(qolStore,release.AddonId);
            string recordPath = InstalledPath(qolStore,release.AddonId);
            if (File.Exists(recordPath) && record == null) AddBlocker(offer,"installed-record-invalid");
            else if (record == null) { offer.State = UpdateOfferState.Unmanaged; AddBlocker(offer,"unmanaged-entry"); return offer; }
            else {
                if (!String.Equals(record.version,installedVersion,StringComparison.Ordinal)) AddBlocker(offer,"installed-version-mismatch");
                if (!PinsEqual(offer.Previous,record.ArchivePin())) AddBlocker(offer,"previous-pin-mismatch");
            }
        }
        ReleaseNumber inst = ReleaseNumber.Parse(installedVersion), official = ReleaseNumber.Parse(release.Version);
        if (inst == null || official == null) AddBlocker(offer,"version-invalid");
        else if (inst.CompareTo(official) > 0) AddBlocker(offer,"installed-newer-than-official");
        if (offer.Blockers.Count > 0) offer.State = UpdateOfferState.Blocked;
        else if (inst.CompareTo(official) == 0) offer.State = UpdateOfferState.UpToDate;
        else offer.State = UpdateOfferState.Available;
        return offer;
    }

    internal static OfficialUpdateOffer BlockedOffer(OfficialModRelease release,string addonId,string blocker,string installedVersion = null,UpdateOfferState state = UpdateOfferState.Blocked) {
        var offer = new OfficialUpdateOffer {
            AddonId = release == null ? addonId : release.AddonId,
            Name = release == null ? addonId : release.Name,
            InstalledVersion = installedVersion ?? "",
            OfficialVersion = release == null ? null : release.Version,
            SourceUrl = release == null ? null : release.AssetUrl,
            LicenseName = release == null ? null : release.LicenseName,
            Archive = release == null ? new RecoveryPin() : release.ArchivePin(),
            Previous = null, ProvenanceVerified = false, LicenseVerified = false, Compatible = false, Enabled = false,
            State = state
        };
        if (!String.IsNullOrEmpty(blocker)) AddBlocker(offer,blocker);
        if (release != null) AddWarnings(offer,release.AddonId);
        return offer;
    }

    static void AddBlocker(OfficialUpdateOffer offer,string blocker) {
        if (!String.IsNullOrEmpty(blocker) && !offer.Blockers.Contains(blocker)) offer.Blockers.Add(blocker);
    }
    static void AddWarnings(OfficialUpdateOffer offer,string addonId) {
        foreach (string warning in HomesteadSettingsPolicy.WarningsFor(addonId))
            if (!offer.Warnings.Contains(warning)) offer.Warnings.Add(warning);
    }
    static RecoveryPin CopyPin(RecoveryPin pin) {
        return pin == null ? null : new RecoveryPin { Size = pin.Size, Sha256 = pin.Sha256 };
    }
    static bool PinsEqual(RecoveryPin a,RecoveryPin b) {
        return a != null && b != null && a.Size == b.Size && String.Equals(a.Sha256,b.Sha256,StringComparison.OrdinalIgnoreCase);
    }

    internal static string InstalledPath(string qolStore,string addonId) {
        if (String.IsNullOrEmpty(qolStore) || String.IsNullOrEmpty(addonId) || addonId.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0) throw new ArgumentException("installed record path");
        return Path.Combine(qolStore,"installed",addonId + ".json");
    }

    internal static InstalledModRelease ReadInstalled(string qolStore,string addonId) {
        try {
            string path = InstalledPath(qolStore,addonId);
            if (!File.Exists(path)) return null;
            var record = Files.Json.Deserialize<InstalledModRelease>(File.ReadAllText(path));
            return ValidateInstalled(record,addonId) ? record : null;
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return null;
        }
    }

    internal static bool ValidateInstalled(InstalledModRelease record,string addonId) {
        if (record == null || String.IsNullOrEmpty(addonId) || !String.Equals(record.addonId,addonId,StringComparison.OrdinalIgnoreCase)) return false;
        if (!String.Equals(record.format,InstalledModRelease.FormatName,StringComparison.Ordinal) || record.schema != InstalledModRelease.FormatSchema) return false;
        if (!SafeVersion(record.version) || ReleaseNumber.Parse(record.version) == null) return false;
        if (String.IsNullOrEmpty(record.sourceUrl) || !String.Equals(record.sourceUrl,OfficialUrl(addonId),StringComparison.Ordinal)) return false;
        if (String.IsNullOrEmpty(record.licenseName) || !record.provenanceVerified || !record.licenseVerified) return false;
        string error;
        if (!ReliabilityContract.ValidPin(record.ArchivePin(),out error) || record.archiveSize <= 0) return false;
        if (!ReliabilityContract.ValidPin(record.RuntimePin(),out error) || record.runtimeDllSize <= 0) return false;
        string expectedDll = ExpectedDll(addonId);
        if (String.IsNullOrEmpty(record.runtimeDll) || !String.Equals(record.runtimeDll,expectedDll,StringComparison.OrdinalIgnoreCase)
            || record.runtimeDll.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0) return false;
        string expectedData = ExpectedDataDir(addonId);
        if (!String.Equals(record.runtimeDataDir ?? "",expectedData ?? "",StringComparison.OrdinalIgnoreCase)) return false;
        if (record.runtimeDataCount < 0 || record.runtimeDataBytes < 0) return false;
        if (record.previousVersion != null) {
            if (!SafeVersion(record.previousVersion) || record.previousArchiveSize <= 0 || !ReliabilityContract.IsSha256(record.previousArchiveSha256)) return false;
        }
        if (record.files == null || record.files.Count == 0) return false;
        var seen = new HashSet<string>(Files.Names);
        bool dllFound = false, dataFound = false;
        int dataCount = 0; long dataBytes = 0;
        string dataPrefix = String.IsNullOrEmpty(expectedData) ? null : expectedData.TrimEnd('/') + "/";
        foreach (QolReleaseFile file in record.files) {
            if (file == null || !ReliabilityContract.ValidRelativePath(file.path,out error) || !seen.Add(file.path)) return false;
            if (file.size < 0 || !ReliabilityContract.IsSha256(file.sha256)) return false;
            if (String.Equals(file.path,record.runtimeDll,StringComparison.OrdinalIgnoreCase)) {
                if (file.size != record.runtimeDllSize || !String.Equals(file.sha256,record.runtimeDllSha256,StringComparison.OrdinalIgnoreCase)) return false;
                dllFound = true;
            }
            if (dataPrefix != null && file.path.StartsWith(dataPrefix,StringComparison.OrdinalIgnoreCase)) {
                dataFound = true; dataCount++; dataBytes += file.size;
            }
        }
        if (!dllFound) return false;
        if (expectedData != null) {
            if (!dataFound) return false;
            if (record.runtimeDataCount > 0 && dataCount != record.runtimeDataCount) return false;
            if (record.runtimeDataBytes > 0 && dataBytes != record.runtimeDataBytes) return false;
        }
        return true;
    }

    internal static InstalledModRelease RecordFor(OfficialModRelease release,Dictionary<string,QolArchiveFile> files,InstalledModRelease previous = null) {
        var record = new InstalledModRelease {
            format = InstalledModRelease.FormatName, schema = InstalledModRelease.FormatSchema,
            addonId = release.AddonId, version = release.Version, archiveSize = release.AssetSize, archiveSha256 = release.AssetSha256,
            sourceUrl = release.AssetUrl, licenseName = release.LicenseName, runtimeDll = release.RuntimeDll,
            runtimeDllSize = release.RuntimeDllSize, runtimeDllSha256 = release.RuntimeDllSha256,
            runtimeDataDir = release.RuntimeDataDir, runtimeDataCount = release.RuntimeDataCount, runtimeDataBytes = release.RuntimeDataBytes,
            provenanceVerified = true, licenseVerified = true, files = new List<QolReleaseFile>()
        };
        if (previous != null) {
            record.previousVersion = previous.version;
            record.previousArchiveSize = previous.archiveSize;
            record.previousArchiveSha256 = previous.archiveSha256;
        }
        foreach (QolArchiveFile file in files.Values.OrderBy(f => f.Rel,StringComparer.OrdinalIgnoreCase))
            record.files.Add(new QolReleaseFile { path = file.Rel, size = file.Size, sha256 = file.Sha256.ToLowerInvariant() });
        return record;
    }

    // True only when a valid installation record describes exactly the
    // current built-in/test verified official release descriptor.
    internal static bool MatchesDescriptor(InstalledModRelease record,OfficialModRelease release) {
        if (record == null || release == null) return false;
        if (!ValidateInstalled(record,release.AddonId)) return false;
        if (!String.Equals(record.addonId,release.AddonId,StringComparison.OrdinalIgnoreCase)) return false;
        if (!String.Equals(record.version,release.Version,StringComparison.Ordinal)) return false;
        if (!String.Equals(record.sourceUrl,release.AssetUrl,StringComparison.Ordinal)) return false;
        if (!String.Equals(record.licenseName,release.LicenseName,StringComparison.Ordinal)) return false;
        if (record.archiveSize != release.AssetSize || !String.Equals(record.archiveSha256,release.AssetSha256,StringComparison.OrdinalIgnoreCase)) return false;
        if (!String.Equals(record.runtimeDll,release.RuntimeDll,StringComparison.OrdinalIgnoreCase)) return false;
        if (record.runtimeDllSize != release.RuntimeDllSize || !String.Equals(record.runtimeDllSha256,release.RuntimeDllSha256,StringComparison.OrdinalIgnoreCase)) return false;
        if (!String.Equals(record.runtimeDataDir ?? "",release.RuntimeDataDir ?? "",StringComparison.OrdinalIgnoreCase)) return false;
        if (record.runtimeDataCount != release.RuntimeDataCount || record.runtimeDataBytes != release.RuntimeDataBytes) return false;
        return record.provenanceVerified && record.licenseVerified;
    }

    internal static InstalledModRelease VerifiedInstalledRecord(string qolStore,string addonId) {
        try {
            if (String.IsNullOrEmpty(qolStore) || String.IsNullOrEmpty(addonId)) return null;
            InstalledModRelease record = QolRecovery.ReadInstalledStrict(qolStore,addonId);
            if (record == null) return null;
            OfficialModRelease release = Descriptor(addonId);
            return release != null && MatchesDescriptor(record,release) ? record : null;
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return null;
        }
    }

    // Read-only compatibility of the official target descriptor with the
    // managed installation record; includes the 128 MiB retention budget.
    internal static bool CompatibleTarget(OfficialModRelease release,InstalledModRelease record) {
        if (release == null || record == null) return false;
        if (!SafeVersion(release.Version) || ReleaseNumber.Parse(release.Version) == null) return false;
        if (!SafeVersion(record.version) || ReleaseNumber.Parse(record.version) == null) return false;
        if (!QolRecovery.WithinRetentionBudget(release)) return false;
        if (String.IsNullOrEmpty(release.AssetUrl) || !String.Equals(release.AssetUrl,OfficialUrl(release.AddonId),StringComparison.Ordinal)) return false;
        if (release.AssetSize <= 0 || !ReliabilityContract.IsSha256(release.AssetSha256)) return false;
        if (String.IsNullOrEmpty(release.RuntimeDll) || release.RuntimeDllSize <= 0 || !ReliabilityContract.IsSha256(release.RuntimeDllSha256)) return false;
        if (!String.Equals(release.RuntimeDll,ExpectedDll(release.AddonId),StringComparison.OrdinalIgnoreCase)) return false;
        if (!String.Equals(release.RuntimeDataDir ?? "",ExpectedDataDir(release.AddonId) ?? "",StringComparison.OrdinalIgnoreCase)) return false;
        if (release.RuntimeDataCount < 0 || release.RuntimeDataBytes < 0) return false;
        if (!String.IsNullOrEmpty(release.RuntimeDataDir) && (release.RuntimeDataCount <= 0 || release.RuntimeDataBytes <= 0)) return false;
        return true;
    }
}

// Explicit-confirmation gate over one offer. Disabled rows, unsupported
// versions, unverified provenance/license, missing pins and compatibility
// blockers are always refused; nothing here mutates state.
internal sealed class OfficialModUpdateGate : IOfficialUpdateGate {
    public bool Allow(OfficialUpdateOffer offer,bool userConfirmed,out string refusal) {
        refusal = null;
        if (offer == null) { refusal = "missing-offer"; return false; }
        if (!offer.Enabled) { refusal = "disabled-mod-preserved"; return false; }
        if (offer.State != UpdateOfferState.Available) { refusal = "no-available-update"; return false; }
        if (!userConfirmed) { refusal = "user-confirmation-required"; return false; }
        if (!offer.ProvenanceVerified) { refusal = "provenance-unverified"; return false; }
        if (!offer.LicenseVerified) { refusal = "license-unverified"; return false; }
        if (!offer.Compatible) { refusal = "compatibility-blocked"; return false; }
        string error;
        if (!ReliabilityContract.ValidPin(offer.Archive,out error)) { refusal = "archive-pin: " + error; return false; }
        if (!ReliabilityContract.ValidPin(offer.Previous,out error)) { refusal = "previous-pin: " + error; return false; }
        if (offer.Blockers != null && offer.Blockers.Count > 0) { refusal = "blockers-present"; return false; }
        OfficialModRelease release = OfficialModUpdates.Descriptor(offer.AddonId);
        if (release == null || !String.Equals(offer.SourceUrl,release.AssetUrl,StringComparison.Ordinal)
            || !String.Equals(offer.LicenseName,release.LicenseName,StringComparison.Ordinal)
            || !String.Equals(offer.OfficialVersion,release.Version,StringComparison.Ordinal)
            || offer.Archive == null || offer.Archive.Size != release.AssetSize
            || !String.Equals(offer.Archive.Sha256,release.AssetSha256,StringComparison.OrdinalIgnoreCase)) {
            refusal = "official-descriptor-mismatch"; return false;
        }
        return true;
    }
}

// Offline, local-only official metadata source: reads built-in pinned
// descriptors and the local installation record, never the network, and never
// mutates files/preferences/state.
internal sealed class OfflineOfficialSource : IOfficialUpdateSource {
    readonly string store;
    readonly bool enabled, compatible;

    internal OfflineOfficialSource(string qolStore,bool enabled,bool compatible) {
        store = qolStore; this.enabled = enabled; this.compatible = compatible;
    }

    public OfficialUpdateOffer Check(string addonId,string installedVersion) {
        OfficialModRelease release = OfficialModUpdates.Descriptor(addonId);
        if (release == null) return null;
        InstalledModRelease record = null;
        try { if (!String.IsNullOrEmpty(store)) record = QolRecovery.ReadInstalledStrict(store,addonId); }
        catch (Exception e) { if (e is OutOfMemoryException) throw; }
        RecoveryPin previous = record == null ? null : record.ArchivePin();
        return OfficialModUpdates.Offer(release,installedVersion,previous,enabled,compatible);
    }
}

// Pure, read-only preflight combining the offer, read-only inventory/conflict
// map, installed health and partial-marker state. No files or preferences are
// written and no rows are enabled/disabled.
internal sealed class ModUpdatePreflightResult {
    internal bool Ok { get { return Blockers.Count == 0; } }
    internal readonly List<string> Blockers = new List<string>();
    internal readonly List<string> Warnings = new List<string>();
}

internal static class ModUpdatePreflight {
    internal static ModUpdatePreflightResult Evaluate(OfficialUpdateOffer offer,ModInventory inventory,Preferences prefs,GameEntry game,
        bool installedHealthy = true,bool partialMarker = false) {
        IEnumerable<ModConflict> conflicts = null;
        if (inventory != null && offer != null && !String.IsNullOrEmpty(offer.AddonId))
            conflicts = inventory.ConflictsFor(offer.AddonId,prefs,game);
        return Evaluate(offer,conflicts,installedHealthy,partialMarker);
    }

    internal static ModUpdatePreflightResult Evaluate(OfficialUpdateOffer offer,IEnumerable<ModConflict> conflicts,
        bool installedHealthy = true,bool partialMarker = false) {
        var result = new ModUpdatePreflightResult();
        if (offer == null) { result.Blockers.Add("missing-offer"); return result; }
        if (offer.State != UpdateOfferState.Available) Add(result.Blockers,"no-available-update");
        if (!offer.Enabled) Add(result.Blockers,"disabled-mod-preserved");
        if (!offer.ProvenanceVerified) Add(result.Blockers,"provenance-unverified");
        if (!offer.LicenseVerified) Add(result.Blockers,"license-unverified");
        if (!offer.Compatible) Add(result.Blockers,"compatibility-blocked");
        if (partialMarker) Add(result.Blockers,"partial-marker-present");
        if (!installedHealthy) Add(result.Blockers,"installed-release-unhealthy");
        if (conflicts != null) {
            foreach (ModConflict conflict in conflicts)
                if (conflict != null) Add(result.Blockers,"conflict:" + conflict.OtherSource + ":" + (conflict.OtherName ?? ""));
        }
        foreach (string warning in offer.Warnings ?? new List<string>()) Add(result.Warnings,warning);
        foreach (string warning in HomesteadSettingsPolicy.WarningsFor(offer.AddonId)) Add(result.Warnings,warning);
        return result;
    }

    static void Add(List<string> list,string value) {
        if (!String.IsNullOrEmpty(value) && !list.Contains(value)) list.Add(value);
    }
}
}
