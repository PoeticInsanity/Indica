// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;

namespace Coroq {
// Phase 1 reliability contracts for Indica 0.4.0. These are intentionally
// metadata/interface definitions only: no existing service is rewired and no
// Phase 2 feature behaviour is implemented here. Existing services can adapt
// their verified snapshots and pins to these shapes incrementally:
//   Archives.Manifest      -> RecoveryManifest (SaveData)
//   SettingsBackup.Manifest -> RecoveryManifest (Settings)
//   QolPin / QolBuiltInPin -> RecoveryPin and QolStore entries
//   kept version records   -> RecoveryScope.Application adapters later
internal enum RecoveryScope { SaveData, Settings, PlayerProfile, QolStore, Mods, Application }

// A verified piece of external or archived content (size and SHA-256).
internal sealed class RecoveryPin {
    internal long Size;
    internal string Sha256;
}

// One file inside a recovery set. Path is relative to the set root, uses '/'
// separators and never escapes that root.
internal sealed class RecoveryEntry {
    internal string Path;
    internal long Size;
    internal string Sha256;
}

// Shared read-only description of a snapshot or backup. It deliberately stays
// agnostic of storage format (ZIP, folder, kept version, QoL native store).
internal sealed class RecoveryManifest {
    internal string Format;
    internal int Version;
    internal RecoveryScope Scope;
    internal string ScopeId;
    internal string CreatedUtc;
    internal string Reason;
    internal string Label;
    internal readonly List<RecoveryEntry> Entries = new List<RecoveryEntry>();
}

// Read-only inspection plus preparation of a transactional restore. Inspect
// must validate the artifact and must not mutate target files. Prepare must
// validate the artifact and capture the pre-apply state needed by Rollback
// before any target is changed.
internal interface IRecoverySource {
    string Name { get; }
    RecoveryScope Scope { get; }
    RecoveryManifest Inspect(string artifact);
    IRecoveryTransaction Prepare(string artifact);
}

// All-or-nothing restore boundary. Apply sets Applied before the first
// mutation; a failed Apply leaves Applied true so the caller can Rollback.
// Commit releases the undo record; Rollback restores the pre-apply state.
internal interface IRecoveryTransaction {
    bool Applied { get; }
    void Apply();
    void Commit();
    void Rollback();
}

internal enum UpdateOfferState { Unmanaged, UpToDate, Available, Blocked }

// Read-only official update offer for an Indica-managed add-on. Provenance,
// license, pins, compatibility, prior pin and disabled state are explicit so
// callers never infer them from a mod's own self-update metadata.
internal sealed class OfficialUpdateOffer {
    internal string AddonId;
    internal string Name;
    internal string InstalledVersion;
    internal string OfficialVersion;
    internal string SourceUrl;
    internal string LicenseName;
    internal RecoveryPin Archive = new RecoveryPin();
    internal RecoveryPin Previous;
    internal bool ProvenanceVerified;
    internal bool LicenseVerified;
    internal bool Compatible;
    internal bool Enabled;
    internal UpdateOfferState State;
    internal readonly List<string> Blockers = new List<string>();
    internal readonly List<string> Warnings = new List<string>();
}

// Checking is read-only: it never downloads, enables, activates or installs.
internal interface IOfficialUpdateSource {
    OfficialUpdateOffer Check(string addonId,string installedVersion);
}

// User-confirmed gate over one offer. Implementations must refuse without
// explicit confirmation, verified provenance/license/archive pin, retained
// previous pin and a compatible, enabled row; disabled rows stay untouched.
internal interface IOfficialUpdateGate {
    bool Allow(OfficialUpdateOffer offer,bool userConfirmed,out string refusal);
}

// Pure invariants shared by future adapters and the synthetic fixture tests.
internal static class ReliabilityContract {
    internal static bool IsSha256(string value) {
        if (String.IsNullOrEmpty(value) || value.Length != 64) return false;
        for (int i = 0; i < value.Length; i++) {
            char c = value[i];
            if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F'))) return false;
        }
        return true;
    }

    internal static bool ValidPin(RecoveryPin pin,out string error) {
        error = null;
        if (pin == null) { error = "pin is missing"; return false; }
        if (pin.Size < 0) { error = "pin size is negative"; return false; }
        if (!IsSha256(pin.Sha256)) { error = "pin SHA-256 is not 64 hex characters"; return false; }
        return true;
    }

    internal static bool ValidRelativePath(string path,out string error) {
        error = null;
        if (String.IsNullOrEmpty(path)) { error = "path is empty"; return false; }
        if (path[0] == '/' || path.IndexOf('\\') >= 0 || path.IndexOf(':') >= 0 || path.IndexOf('\0') >= 0) {
            error = "path is not a relative '/' path: " + path;
            return false;
        }
        foreach (string part in path.Split('/')) {
            if (part.Length == 0 || part == "." || part == "..") { error = "path has an empty or dot segment: " + path; return false; }
            try { Files.ValidPart(part); }
            catch (Problem) { error = "path has an invalid segment: " + path; return false; }
        }
        return true;
    }

    internal static bool ValidManifest(RecoveryManifest manifest,out string error) {
        error = null;
        if (manifest == null) { error = "manifest is missing"; return false; }
        if (String.IsNullOrEmpty(manifest.Format)) { error = "manifest format is missing"; return false; }
        if (manifest.Version <= 0) { error = "manifest version must be positive"; return false; }
        if (!Enum.IsDefined(typeof(RecoveryScope),manifest.Scope)) { error = "manifest scope is unknown"; return false; }
        DateTimeOffset created;
        if (String.IsNullOrEmpty(manifest.CreatedUtc) ||
            !DateTimeOffset.TryParse(manifest.CreatedUtc,CultureInfo.InvariantCulture,DateTimeStyles.RoundtripKind,out created)) {
            error = "manifest created time is not round-trip ISO-8601";
            return false;
        }
        if (manifest.Entries == null) { error = "manifest entries are missing"; return false; }
        var seen = new HashSet<string>(Files.Names);
        foreach (var entry in manifest.Entries) {
            if (entry == null) { error = "manifest has a null entry"; return false; }
            if (!ValidRelativePath(entry.Path,out error)) return false;
            if (entry.Size < 0) { error = "entry size is negative: " + entry.Path; return false; }
            if (!IsSha256(entry.Sha256)) { error = "entry SHA-256 is invalid: " + entry.Path; return false; }
            if (!seen.Add(entry.Path)) { error = "entry path repeats: " + entry.Path; return false; }
        }
        foreach (var entry in manifest.Entries) {
            int slash = entry.Path.IndexOf('/');
            while (slash >= 0) {
                if (seen.Contains(entry.Path.Substring(0,slash))) { error = "file and folder share a name: " + entry.Path; return false; }
                slash = entry.Path.IndexOf('/',slash + 1);
            }
        }
        return true;
    }
}
}
