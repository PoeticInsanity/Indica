// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text;

namespace Coroq {
internal sealed class AchievementsViewResult {
    internal bool Written { get; set; }
    internal bool Unchanged { get; set; }
    internal bool Removed { get; set; }
    internal bool Skipped { get; set; }
    internal bool Warning { get; set; }
    internal string Path { get; set; }
    internal string Error { get; set; }
}

// Writer for the frozen read-only achievements view (schema v1):
//   <ActiveData>\achievements-bridge\view.json
// The view is a deterministic, atomic, derived cache of the active profile's
// store snapshot plus the verified 54-entry catalog and derived ID 1000
// completion trophy. Its read path never writes the store (no corrupt-copy or
// previous-copy side effects); the launcher store remains the sole writer of
// achievements.json. Repeated exports with identical bytes leave the file
// untouched, and disabling the feature removes only the derived view file.
internal static class AchievementsView {
    internal const int SchemaVersion = 1;
    internal const int MaxBytes = 524288;
    internal const string FileName = "view.json";
    internal const int CatalogTarget = 100;
    internal const int MaxProfileChars = 64;
    internal const int MaxNameChars = 128;
    internal const int MaxDescriptionChars = 256;
    const string StoreFolder = "achievements";
    const string PrimaryName = "achievements.json";
    const string PreviousName = "achievements.previous.json";
    const int MaxStoreBytes = AchievementsModel.MaxFileBytes;

    static readonly object Gate = new object();
    static readonly Dictionary<string, byte[]> LastExported = new Dictionary<string, byte[]>(StringComparer.OrdinalIgnoreCase);

    // Synthetic test seam. Null in production; tests throw at named write steps
    // to check that temp files are cleaned up and the existing view is kept.
    internal static Action<string> Step;

    internal static string PathFor(string home, Preferences prefs) {
        return Path.Combine(AchievementsBridge.DirFor(home, prefs), FileName);
    }

    // Gate-aware trigger used by Install/Sync/ConfigureLaunch/Pump/watcher.
    // Disabled: removes only the derived view file (best effort, exact path).
    // Enabled: deterministically rebuilds and atomically publishes the view.
    // Never throws into play/UI paths (except OutOfMemoryException, matching
    // the surrounding launcher code); errors are logged generically/ignored.
    internal static AchievementsViewResult Update(string home, Preferences prefs) {
        try {
            if (prefs == null) return new AchievementsViewResult { Skipped = true };
            if (!AchievementsUiHost.Enabled(prefs)) return Remove(home, prefs);
            return Export(home, prefs);
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            Log(home, "Achievements view: update failed (" + e.GetType().Name + ")");
            return new AchievementsViewResult { Error = "view update failed" };
        }
    }

    internal static AchievementsViewResult Remove(string home, Preferences prefs) {
        var result = new AchievementsViewResult();
        lock (Gate) {
            try {
                if (prefs == null) { result.Skipped = true; return result; }
                string bridge, viewPath;
                try {
                    bridge = AchievementsBridge.DirFor(home, prefs);
                    viewPath = Path.Combine(bridge, FileName);
                } catch (Exception e) {
                    if (e is OutOfMemoryException) throw;
                    if (!IsPathProblem(e)) throw;
                    result.Error = "the view path is invalid";
                    return result;
                }
                result.Path = viewPath;
                LastExported.Remove(viewPath);
                if (Directory.Exists(viewPath)) { result.Error = "the view path is a directory"; return result; }
                if (!File.Exists(viewPath)) { result.Unchanged = true; return result; }
                if (!PlainFolderIfExists(bridge)) { result.Error = "the view folder is not a plain directory"; return result; }
                if (!AncestorsSafe(bridge)) { result.Error = "the view folder path is unsafe"; return result; }
                FileAttributes attr = File.GetAttributes(viewPath);
                if ((attr & FileAttributes.Directory) != 0) { result.Error = "the view path is a directory"; return result; }
                if ((attr & FileAttributes.ReparsePoint) != 0) { result.Error = "the view path is not a plain file"; return result; }
                File.Delete(viewPath);
                result.Removed = true;
                return result;
            } catch (Exception e) {
                if (e is OutOfMemoryException) throw;
                result.Error = "the view file could not be removed";
                Log(home, "Achievements view: removal failed (" + e.GetType().Name + ")");
                return result;
            }
        }
    }

    // Watcher scope fingerprint: any gate, profile id/name or active data path
    // change triggers a fresh export (or exact removal when disabled).
    internal static string ScopeKey(Preferences prefs) {
        try {
            if (prefs == null) return "null";
            string enabled = AchievementsUiHost.Enabled(prefs) ? "1" : "0";
            PlayerProfile active = PlayerProfiles.InUse(prefs);
            string id = active == null ? AchievementsModel.DefaultProfileId : (active.id ?? String.Empty);
            string name = CleanProfileName(active == null ? null : active.name);
            string data;
            try {
                data = Files.Full(prefs.ActiveData);
            } catch (Exception e) {
                if (e is OutOfMemoryException) throw;
                data = "?";
            }
            return enabled + "|" + id + "|" + name + "|" + data;
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return "error";
        }
    }

    static AchievementsViewResult Export(string home, Preferences prefs) {
        var result = new AchievementsViewResult();
        lock (Gate) {
            try {
                PlayerProfile active = null;
                try { active = prefs == null ? null : PlayerProfiles.InUse(prefs); }
                catch (Exception e) { if (e is OutOfMemoryException) throw; active = null; }
                if (active == null && String.IsNullOrWhiteSpace(home)) {
                    // The default profile's store lives under the roaming home; without it we
                    // cannot read the same snapshot the launcher UI shows. Leave the view alone.
                    result.Skipped = true;
                    return result;
                }

                string bridge, viewPath;
                try {
                    bridge = AchievementsBridge.DirFor(home, prefs);
                    viewPath = Path.Combine(bridge, FileName);
                } catch (Exception e) {
                    if (e is OutOfMemoryException) throw;
                    if (!IsPathProblem(e)) throw;
                    result.Error = "the view path is invalid";
                    return result;
                }
                result.Path = viewPath;

                // The store and view must resolve to the same profile. If prefs.profile
                // changed between DirFor and the profile resolution above, fail closed and
                // let the next trigger write the new active profile's view.
                if (prefs != null && Product.Enabled("COROQ_LAUNCHER_STORAGE")) {
                    string dataRoot = Path.GetDirectoryName(bridge);
                    string expectedData = active == null ? prefs.data : PlayerProfiles.DataIn(active);
                    string expectedFull = null;
                    try { expectedFull = Files.Full(expectedData); }
                    catch (Exception e) {
                        if (e is OutOfMemoryException) throw;
                        if (!IsPathProblem(e)) throw;
                    }
                    if (String.IsNullOrEmpty(expectedFull) || !Files.Names.Equals(expectedFull,dataRoot)) {
                        result.Error = "the active profile changed during export";
                        return result;
                    }
                }

                AchievementCatalog catalog = AchievementsCatalogProvider.Create();
                string root, profileId, profileName, rootError;
                bool rootOk = TryRoot(home, active, out root, out profileId, out profileName, out rootError);
                AchievementSnapshot snapshot;
                if (!rootOk) {
                    profileId = AchievementsModel.DefaultProfileId;
                    profileName = String.Empty;
                    snapshot = EmptySnapshot(profileId, AchievementStoreStatus.Refused, rootError);
                } else {
                    snapshot = LoadReadOnly(root, profileId, catalog);
                }

                bool warning;
                string buildError;
                byte[] bytes = BuildBytes(snapshot, catalog, profileId, profileName, out warning, out buildError);
                result.Warning = warning;
                if (bytes == null) {
                    result.Error = buildError ?? "the view could not be built";
                    return result;
                }

                byte[] cached;
                if (LastExported.TryGetValue(viewPath, out cached) && BytesEqual(cached, bytes)
                    && File.Exists(viewPath) && !Directory.Exists(viewPath)) {
                    result.Unchanged = true;
                    return result;
                }

                if (Directory.Exists(viewPath)) { result.Error = "the view path is a directory"; return result; }
                if (File.Exists(viewPath)) {
                    FileAttributes attr = File.GetAttributes(viewPath);
                    if ((attr & FileAttributes.Directory) != 0) { result.Error = "the view path is a directory"; return result; }
                    if ((attr & FileAttributes.ReparsePoint) != 0) { result.Error = "the view path is not a plain file"; return result; }
                    byte[] existing;
                    if (TryReadBounded(viewPath, MaxBytes, out existing) && existing != null && BytesEqual(existing, bytes)) {
                        LastExported[viewPath] = bytes;
                        result.Unchanged = true;
                        return result;
                    }
                }
                if (File.Exists(bridge)) { result.Error = "the view folder path is a file"; return result; }
                bool bridgeExisted = Directory.Exists(bridge);
                if (bridgeExisted) {
                    if (!PlainDirectory(bridge)) { result.Error = "the view folder is not a plain directory"; return result; }
                } else if (!AncestorsSafe(bridge)) {
                    result.Error = "the view folder path is unsafe";
                    return result;
                }

                bool createdFolder = false;
                string temp = null;
                try {
                    if (!bridgeExisted) {
                        Directory.CreateDirectory(bridge);
                        createdFolder = true;
                        if (!PlainDirectory(bridge)) { result.Error = "the view folder is not a plain directory"; return result; }
                    }
                    temp = Files.Unique(bridge);
                    Seam("beforeTempWrite");
                    using (var stream = new FileStream(temp, FileMode.CreateNew, FileAccess.Write, FileShare.None)) {
                        stream.Write(bytes, 0, bytes.Length);
                        stream.Flush(true);
                    }
                    Seam("afterTempFlush");
                    byte[] back;
                    if (!TryReadBounded(temp, MaxBytes, out back) || back == null || !BytesEqual(bytes, back)) {
                        result.Error = "the view did not verify after write";
                        return result;
                    }
                    Seam("beforePublish");
                    Files.Publish(temp, viewPath);
                    temp = null;
                    LastExported[viewPath] = bytes;
                    result.Written = true;
                    return result;
                } catch (Exception e) {
                    if (e is OutOfMemoryException) throw;
                    result.Error = "the view could not be written";
                    Log(home, "Achievements view: write failed (" + e.GetType().Name + ")");
                    return result;
                } finally {
                    CleanupTemp(temp);
                    if (createdFolder) CleanupEmptyFolder(bridge);
                }
            } catch (Exception e) {
                if (e is OutOfMemoryException) throw;
                result.Error = "the view update failed";
                Log(home, "Achievements view: update failed (" + e.GetType().Name + ")");
                return result;
            }
        }
    }

    static void Seam(string name) {
        Action<string> action = Step;
        if (action != null) action(name);
    }

    static bool TryRoot(string home, PlayerProfile active, out string root, out string profileId, out string profileName, out string error) {
        root = null;
        profileId = AchievementsModel.DefaultProfileId;
        profileName = String.Empty;
        error = null;
        try {
            if (active != null) {
                if (String.IsNullOrEmpty(active.id) || active.id.Length > MaxProfileChars || HasControl(active.id)) {
                    error = "the active profile id is invalid";
                    return false;
                }
                if (String.IsNullOrEmpty(active.folder)) {
                    error = "the active profile folder is missing";
                    return false;
                }
                root = Files.Full(active.folder);
                profileId = active.id;
                profileName = profileId == AchievementsModel.DefaultProfileId ? String.Empty : CleanProfileName(active.name);
            } else {
                root = Files.Full(home);
                profileId = AchievementsModel.DefaultProfileId;
                profileName = String.Empty;
            }
            if (String.IsNullOrEmpty(root)) {
                error = "the achievements folder is missing";
                return false;
            }
            return true;
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            if (IsPathProblem(e)) {
                error = "the achievements folder is invalid";
                return false;
            }
            throw;
        }
    }

    // Pure builder: returns deterministic UTF-8 (no BOM) schema-v1 view bytes or
    // null when the catalog cannot satisfy the frozen 54-definition contract.
    internal static byte[] BuildBytes(AchievementSnapshot snapshot, AchievementCatalog catalog, string profileId, string profileName, out bool warning, out string error) {
        warning = false;
        error = null;
        List<AchievementDefinition> defs;
        string catalogError;
        if (!CatalogDefinitions(catalog, out defs, out catalogError)) {
            error = catalogError;
            return null;
        }
        if (!SnapshotHealthy(snapshot)) warning = true;
        if (snapshot != null && !String.Equals(snapshot.TitleId, AchievementsModel.TitleId, StringComparison.Ordinal)) warning = true;

        string pid = profileId;
        if (!ValidProfileId(pid)) {
            pid = AchievementsModel.DefaultProfileId;
            warning = true;
        }
        if (snapshot != null && !String.IsNullOrEmpty(snapshot.ProfileId)
            && !String.Equals(snapshot.ProfileId, pid, StringComparison.Ordinal)) warning = true;
        string pname = pid == AchievementsModel.DefaultProfileId ? String.Empty : CleanProfileName(profileName);

        string updated = null;
        if (snapshot != null && snapshot.UpdatedAtUtc != null) {
            if (IsValidUtc(snapshot.UpdatedAtUtc)) updated = snapshot.UpdatedAtUtc;
            else warning = true;
        }

        var catalogList = new List<object>();
        foreach (AchievementDefinition def in defs) {
            catalogList.Add(new Dictionary<string, object> {
                {"id", def.Id},
                {"name", def.Name},
                {"description", def.Description},
                {"target", CatalogTarget},
                {"hidden", def.Hidden}
            });
        }

        var entries = new Dictionary<string, object>();
        int completedBase = 0;
        if (snapshot != null && snapshot.Entries != null) {
            var ordered = new List<KeyValuePair<int, AchievementEntry>>(snapshot.Entries);
            ordered.Sort(delegate(KeyValuePair<int, AchievementEntry> a, KeyValuePair<int, AchievementEntry> b) { return a.Key.CompareTo(b.Key); });
            foreach (KeyValuePair<int, AchievementEntry> pair in ordered) {
                int id = pair.Key;
                AchievementEntry entry = pair.Value;
                // Unknown store ids (including the derived 1000 or out-of-range ids) are
                // never exported; skip them and surface the inconsistency as a warning.
                if (id < 1 || id > AchievementsCatalogProvider.BaseCount) { warning = true; continue; }
                if (entry == null) { warning = true; continue; }
                if (entry.Percent < 0 || entry.Percent > 100) { warning = true; continue; }
                string unlocked = null;
                if (entry.UnlockedAtUtc != null) {
                    if (entry.Percent == 100 && IsValidUtc(entry.UnlockedAtUtc)) unlocked = entry.UnlockedAtUtc;
                    else warning = true;
                }
                entries[id.ToString(CultureInfo.InvariantCulture)] = new Dictionary<string, object> {
                    {"percent", entry.Percent},
                    {"unlocked_at_utc", unlocked}
                };
                if (entry.Percent == 100) completedBase++;
            }
        } else if (snapshot != null) {
            warning = true;
        }

        AchievementCompletionRecord derived = AchievementsCompletion.Derive(snapshot);
        string cname = derived == null ? null : derived.Name;
        if (!ValidText(cname, MaxNameChars)) { cname = AchievementsCompletion.NameText; warning = true; }
        string cdesc = derived == null ? null : derived.Description;
        if (!ValidText(cdesc, MaxDescriptionChars)) { cdesc = AchievementsCompletion.DescriptionText; warning = true; }
        int completed = completedBase;
        bool completionUnlocked = completed == AchievementsCatalogProvider.BaseCount;
        string unlockDate = null;
        if (completionUnlocked && derived != null && derived.Unlocked && derived.UnlockedAtUtc != null) {
            if (IsValidUtc(derived.UnlockedAtUtc)) unlockDate = derived.UnlockedAtUtc;
            else warning = true;
        }
        if (derived == null || derived.Id != AchievementsCompletion.TrophyId || !derived.Derived || derived.CountedInBase
            || derived.Target != AchievementsCompletion.Target || derived.TotalBaseCount != AchievementsCatalogProvider.BaseCount
            || derived.CompletedBaseCount != completed || derived.Unlocked != completionUnlocked) {
            warning = true;
        }
        var completion = new Dictionary<string, object> {
            {"id", AchievementsCompletion.TrophyId},
            {"name", cname},
            {"description", cdesc},
            {"target", AchievementsCompletion.Target},
            {"derived", true},
            {"counted_in_base", false},
            {"unlocked", completionUnlocked},
            {"completed_base_count", completed},
            {"total_base_count", AchievementsCatalogProvider.BaseCount},
            {"unlocked_at_utc", unlockDate}
        };
        var doc = new Dictionary<string, object> {
            {"schema", SchemaVersion},
            {"title_id", AchievementsModel.TitleId},
            {"profile_id", pid},
            {"profile_name", pname},
            {"updated_at_utc", updated},
            {"warning", warning},
            {"catalog", catalogList},
            {"entries", entries},
            {"completion", completion}
        };
        string text;
        try {
            text = Files.Json.Serialize(doc);
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            error = "the view could not be serialized";
            return null;
        }
        byte[] bytes = new UTF8Encoding(false).GetBytes(text);
        if (bytes.Length > MaxBytes) {
            error = "the view exceeds 512 KiB";
            return null;
        }
        return bytes;
    }

    static bool CatalogDefinitions(AchievementCatalog catalog, out List<AchievementDefinition> defs, out string error) {
        defs = null;
        error = null;
        if (catalog == null) { error = "the achievement catalog is missing"; return false; }
        if (catalog.Schema != AchievementsModel.SchemaVersion) { error = "the achievement catalog schema is not supported"; return false; }
        if (!String.Equals(catalog.TitleId, AchievementsModel.TitleId, StringComparison.Ordinal)) { error = "the achievement catalog title is not supported"; return false; }
        if (catalog.Achievements == null) { error = "the achievement catalog has no list"; return false; }
        if (catalog.Achievements.Count != AchievementsCatalogProvider.BaseCount) {
            error = "the achievement catalog must have exactly 54 definitions";
            return false;
        }
        var sorted = new List<AchievementDefinition>(catalog.Achievements);
        foreach (AchievementDefinition def in sorted) {
            if (def == null) { error = "the achievement catalog has a null definition"; return false; }
        }
        sorted.Sort(delegate(AchievementDefinition a, AchievementDefinition b) { return a.Id.CompareTo(b.Id); });
        for (int i = 0; i < sorted.Count; i++) {
            AchievementDefinition def = sorted[i];
            if (def.Id != i + 1) {
                error = "the achievement catalog ids must be exactly 1..54";
                return false;
            }
            if (!ValidText(def.Name, MaxNameChars)) { error = "the achievement catalog has an invalid name"; return false; }
            if (!ValidText(def.Description, MaxDescriptionChars)) { error = "the achievement catalog has an invalid description"; return false; }
        }
        defs = sorted;
        return true;
    }

    static bool ValidText(string text, int max) {
        if (String.IsNullOrEmpty(text) || text.Length > max) return false;
        if (text.Trim().Length == 0) return false;
        for (int i = 0; i < text.Length; i++) if (HasControl(text[i])) return false;
        return true;
    }

    static bool ValidProfileId(string id) {
        if (String.IsNullOrEmpty(id) || id.Length > MaxProfileChars) return false;
        for (int i = 0; i < id.Length; i++) if (HasControl(id[i])) return false;
        return true;
    }

    static bool HasControl(char c) {
        return Char.IsControl(c);
    }

    static bool HasControl(string text) {
        for (int i = 0; i < text.Length; i++) if (HasControl(text[i])) return true;
        return false;
    }

    static string CleanProfileName(string name) {
        if (String.IsNullOrEmpty(name)) return String.Empty;
        var clean = new StringBuilder(name.Length);
        for (int i = 0; i < name.Length; i++) {
            char c = name[i];
            if (Char.IsHighSurrogate(c)) {
                if (i + 1 < name.Length && Char.IsLowSurrogate(name[i + 1])) {
                    clean.Append(c);
                    clean.Append(name[i + 1]);
                    i++;
                }
                continue;
            }
            if (Char.IsLowSurrogate(c) || HasControl(c)) continue;
            clean.Append(c);
        }
        string text = clean.ToString().Trim();
        if (text.Length <= MaxProfileChars) return text;
        int keep = MaxProfileChars;
        if (keep > 0 && Char.IsHighSurrogate(text[keep - 1])) keep--;
        return text.Substring(0, keep).TrimEnd();
    }

    static bool SnapshotHealthy(AchievementSnapshot snapshot) {
        return snapshot != null
            && (snapshot.Health == AchievementStoreHealth.Empty || snapshot.Health == AchievementStoreHealth.Healthy || snapshot.Health == AchievementStoreHealth.Recovered);
    }

    // UTC timestamp validation (contract): ASCII only, exactly
    // YYYY-MM-DDTHH:MM:SSZ or YYYY-MM-DDTHH:MM:SS.f...Z with 1-7 fractional
    // digits, real calendar date (year >= 1, Gregorian leap rules), hour 00-23,
    // minute/second 00-59.
    internal static bool IsValidUtc(string text) {
        if (text == null || text.Length < 20 || text.Length > 28) return false;
        bool fractional = text.Length > 20;
        if (fractional) {
            int digits = text.Length - 21;
            if (digits < 1 || digits > 7) return false;
            if (text[19] != '.' || text[text.Length - 1] != 'Z') return false;
            for (int i = 20; i < text.Length - 1; i++) {
                if (text[i] < '0' || text[i] > '9') return false;
            }
        } else if (text[19] != 'Z') {
            return false;
        }
        if (text[4] != '-' || text[7] != '-' || text[10] != 'T' || text[13] != ':' || text[16] != ':') return false;
        int[] positions = {0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18};
        for (int i = 0; i < positions.Length; i++) {
            char c = text[positions[i]];
            if (c < '0' || c > '9') return false;
        }
        int year = Digits(text, 0, 4), month = Digits(text, 5, 2), day = Digits(text, 8, 2);
        int hour = Digits(text, 11, 2), minute = Digits(text, 14, 2), second = Digits(text, 17, 2);
        if (year < 1 || year > 9999 || month < 1 || month > 12 || hour > 23 || minute > 59 || second > 59) return false;
        int[] days = {31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31};
        int most = days[month - 1];
        if (month == 2 && ((year % 4 == 0 && year % 100 != 0) || year % 400 == 0)) most = 29;
        return day >= 1 && day <= most;
    }

    static int Digits(string text, int start, int length) {
        int value = 0;
        for (int i = 0; i < length; i++) value = value * 10 + (text[start + i] - '0');
        return value;
    }

    // Read-only mirror of AchievementsStore.Load: same snapshot statuses/health,
    // parsing rules and previous-copy recovery, but never creates corrupt-copy
    // files or mutates any store/previous bytes.
    static AchievementSnapshot LoadReadOnly(string root, string profileId, AchievementCatalog catalog) {
        string catalogError;
        Dictionary<int, AchievementDefinition> known = CatalogIndex(catalog, out catalogError);
        if (known == null) return EmptySnapshot(profileId, AchievementStoreStatus.Refused, catalogError);
        string folder = Path.Combine(root, StoreFolder);
        string primary = Path.Combine(folder, PrimaryName);
        string previous = Path.Combine(folder, PreviousName);
        if (Directory.Exists(primary)) return EmptySnapshot(profileId, AchievementStoreStatus.Corrupt, "the achievements file path is a directory");
        if (File.Exists(folder)) return EmptySnapshot(profileId, AchievementStoreStatus.Refused, "the achievements folder path is a file");
        if (!File.Exists(primary)) return EmptySnapshot(profileId, AchievementStoreStatus.Missing, null);
        byte[] bytes;
        string readError;
        if (!TryReadFile(primary, out bytes, out readError)) {
            if (readError == null) return EmptySnapshot(profileId, AchievementStoreStatus.Missing, null);
            return RecoverFromPreviousReadOnly(previous, known, profileId, readError);
        }
        bool unsupported;
        string parseError;
        AchievementSnapshot parsed = ParseBytes(bytes, known, profileId, out unsupported, out parseError);
        if (parsed != null) return parsed;
        if (unsupported) return EmptySnapshot(profileId, AchievementStoreStatus.UnsupportedSchema, parseError);
        return RecoverFromPreviousReadOnly(previous, known, profileId, parseError);
    }

    static Dictionary<int, AchievementDefinition> CatalogIndex(AchievementCatalog catalog, out string error) {
        error = null;
        if (catalog == null) { error = "the achievement catalog is missing"; return null; }
        if (catalog.Schema != AchievementsModel.SchemaVersion) { error = "the achievement catalog schema is not supported"; return null; }
        if (!String.Equals(catalog.TitleId, AchievementsModel.TitleId, StringComparison.Ordinal)) { error = "the achievement catalog title is not supported"; return null; }
        if (catalog.Achievements == null) { error = "the achievement catalog has no list"; return null; }
        var known = new Dictionary<int, AchievementDefinition>();
        foreach (AchievementDefinition def in catalog.Achievements) {
            if (def == null || def.Id <= 0) { error = "the achievement catalog has an invalid id"; return null; }
            if (known.ContainsKey(def.Id)) { error = "the achievement catalog has duplicate ids"; return null; }
            known[def.Id] = def;
        }
        return known;
    }

    static AchievementSnapshot EmptySnapshot(string profileId, AchievementStoreStatus status, string note) {
        return new AchievementSnapshot {
            TitleId = AchievementsModel.TitleId,
            ProfileId = String.IsNullOrEmpty(profileId) ? AchievementsModel.DefaultProfileId : profileId,
            Status = status,
            Health = HealthOf(status),
            Note = note
        };
    }

    static AchievementStoreHealth HealthOf(AchievementStoreStatus status) {
        switch (status) {
            case AchievementStoreStatus.Missing: return AchievementStoreHealth.Empty;
            case AchievementStoreStatus.Ok: return AchievementStoreHealth.Healthy;
            case AchievementStoreStatus.Recovered: return AchievementStoreHealth.Recovered;
            case AchievementStoreStatus.UnsupportedSchema: return AchievementStoreHealth.Unsupported;
            case AchievementStoreStatus.Refused: return AchievementStoreHealth.Refused;
            default: return AchievementStoreHealth.Corrupt;
        }
    }

    static AchievementSnapshot RecoverFromPreviousReadOnly(string previous, Dictionary<int, AchievementDefinition> known, string profileId, string problem) {
        if (File.Exists(previous) && !Directory.Exists(previous)) {
            byte[] bytes;
            string readError;
            if (TryReadFile(previous, out bytes, out readError)) {
                bool unsupported;
                string parseError;
                AchievementSnapshot parsed = ParseBytes(bytes, known, profileId, out unsupported, out parseError);
                if (parsed != null) {
                    parsed.Status = AchievementStoreStatus.Recovered;
                    parsed.Health = AchievementStoreHealth.Recovered;
                    parsed.Note = "primary achievements file was invalid (" + problem + "); recovered previous copy";
                    return parsed;
                }
                problem += unsupported ? "; previous copy uses an unsupported schema" : "; previous copy is invalid";
            } else if (readError == null) problem += "; previous copy is missing";
            else problem += "; previous copy could not be read";
        } else if (Directory.Exists(previous)) {
            problem += "; previous copy path is a directory";
        } else {
            problem += "; no previous copy";
        }
        return EmptySnapshot(profileId, AchievementStoreStatus.Corrupt, "primary achievements file was invalid (" + problem + ")");
    }

    static AchievementSnapshot ParseBytes(byte[] bytes, Dictionary<int, AchievementDefinition> known, string expectedProfileId, out bool unsupported, out string error) {
        unsupported = false;
        error = null;
        if (bytes == null) { error = "file is missing"; return null; }
        if (bytes.Length > MaxStoreBytes) { error = "file is over 1 MiB"; return null; }
        string text;
        try { text = new UTF8Encoding(false, true).GetString(bytes); }
        catch (DecoderFallbackException) { error = "file is not UTF-8"; return null; }
        catch (ArgumentException) { error = "file is not UTF-8"; return null; }
        if (!StrictJson.IsObject(text)) { error = "file is not strict JSON"; return null; }
        Dictionary<string, object> doc;
        try { doc = Files.Json.Deserialize<Dictionary<string, object>>(text); }
        catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            error = "file is not strict JSON";
            return null;
        }
        if (doc == null) { error = "file is not a JSON object"; return null; }
        object schemaValue;
        if (!doc.TryGetValue("schema", out schemaValue)) { error = "schema is missing"; return null; }
        long schema;
        if (!TryInteger(schemaValue, out schema)) { error = "schema is not an integer"; return null; }
        if (schema > AchievementsModel.SchemaVersion) {
            unsupported = true;
            error = "unsupported achievements schema " + schema.ToString(CultureInfo.InvariantCulture) + "; file left unchanged";
            return null;
        }
        if (schema != AchievementsModel.SchemaVersion) { error = "schema is not supported"; return null; }
        object titleValue;
        if (!doc.TryGetValue("title_id", out titleValue) || !String.Equals(titleValue as string, AchievementsModel.TitleId, StringComparison.Ordinal)) {
            error = "title id is not supported";
            return null;
        }
        object profileValue;
        if (!doc.TryGetValue("profile_id", out profileValue) || !String.Equals(profileValue as string, expectedProfileId, StringComparison.Ordinal)) {
            error = "profile id does not match";
            return null;
        }
        string updated = null;
        object updatedValue;
        if (doc.TryGetValue("updated_at_utc", out updatedValue) && updatedValue != null) {
            if (!TryReadUtc(updatedValue, out updated)) { error = "updated_at_utc is not UTC"; return null; }
        }
        bool seededQuiet = false;
        object seededValue;
        if (doc.TryGetValue("seeded_quiet_import", out seededValue)) {
            if (!(seededValue is bool)) { error = "seeded_quiet_import is not a boolean"; return null; }
            seededQuiet = (bool)seededValue;
        }
        string quietStarted = null;
        object quietValue;
        if (doc.TryGetValue("quiet_window_started_at_utc", out quietValue) && quietValue != null) {
            if (!TryReadUtc(quietValue, out quietStarted)) { error = "quiet_window_started_at_utc is not UTC"; return null; }
        }
        object entriesValue;
        if (!doc.TryGetValue("entries", out entriesValue)) { error = "entries is missing"; return null; }
        Dictionary<string, object> entries = entriesValue as Dictionary<string, object>;
        if (entries == null) { error = "entries is not an object"; return null; }
        if (entries.Count > AchievementsModel.MaxEntries) { error = "entries is over 256"; return null; }
        var snapshot = new AchievementSnapshot {
            TitleId = AchievementsModel.TitleId,
            ProfileId = expectedProfileId,
            UpdatedAtUtc = updated,
            Status = AchievementStoreStatus.Ok,
            Health = AchievementStoreHealth.Healthy,
            SeededQuietImport = seededQuiet,
            QuietWindowStartedAtUtc = quietStarted
        };
        foreach (KeyValuePair<string, object> pair in entries) {
            int id;
            if (!TryId(pair.Key, out id)) { error = "an entry id is invalid"; return null; }
            if (!known.ContainsKey(id)) { error = "an entry id is unknown"; return null; }
            Dictionary<string, object> item = pair.Value as Dictionary<string, object>;
            if (item == null) { error = "an entry is not an object"; return null; }
            object percentValue;
            if (!item.TryGetValue("percent", out percentValue)) { error = "an entry percent is missing"; return null; }
            long percent;
            if (!TryInteger(percentValue, out percent) || percent < 0 || percent > 100) { error = "an entry percent is invalid"; return null; }
            object revisionValue;
            if (!item.TryGetValue("revision", out revisionValue)) { error = "an entry revision is missing"; return null; }
            long revision;
            if (!TryInteger(revisionValue, out revision) || revision < 0 || revision > Int32.MaxValue) { error = "an entry revision is invalid"; return null; }
            string unlocked = null, last = null;
            object unlockedValue, lastValue;
            if (item.TryGetValue("unlocked_at_utc", out unlockedValue) && unlockedValue != null && !TryReadUtc(unlockedValue, out unlocked)) {
                error = "an entry unlock date is not UTC";
                return null;
            }
            if (item.TryGetValue("last_observed_at_utc", out lastValue) && lastValue != null && !TryReadUtc(lastValue, out last)) {
                error = "an entry observation date is not UTC";
                return null;
            }
            if (percent < 100 && unlocked != null) { error = "an entry has an unlock date before completion"; return null; }
            snapshot.Entries[id] = new AchievementEntry {
                Percent = (int)percent,
                UnlockedAtUtc = unlocked,
                LastObservedAtUtc = last,
                Revision = (int)revision
            };
        }
        return snapshot;
    }

    static bool TryReadFile(string path, out byte[] bytes, out string error) {
        bytes = null;
        error = null;
        try {
            using (var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete)) {
                var buffer = new MemoryStream();
                byte[] chunk = new byte[16384];
                int read;
                while ((read = stream.Read(chunk, 0, chunk.Length)) > 0) {
                    if (buffer.Length + read > MaxStoreBytes) {
                        error = "file is over 1 MiB";
                        return false;
                    }
                    buffer.Write(chunk, 0, read);
                }
                bytes = buffer.ToArray();
                return true;
            }
        } catch (FileNotFoundException) {
            error = null;
            return false;
        } catch (DirectoryNotFoundException) {
            error = null;
            return false;
        } catch (IOException) {
            error = "file could not be read";
            return false;
        } catch (UnauthorizedAccessException) {
            error = "file could not be read";
            return false;
        } catch (ArgumentException) {
            error = "file path is invalid";
            return false;
        } catch (NotSupportedException) {
            error = "file path is invalid";
            return false;
        }
    }

    static bool TryReadBounded(string path, int limit, out byte[] bytes) {
        bytes = null;
        try {
            using (var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete)) {
                var buffer = new MemoryStream();
                byte[] chunk = new byte[8192];
                int read;
                while ((read = stream.Read(chunk, 0, chunk.Length)) > 0) {
                    if (buffer.Length + read > limit) return false;
                    buffer.Write(chunk, 0, read);
                }
                bytes = buffer.ToArray();
                return true;
            }
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            if (e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is NotSupportedException || e is System.Security.SecurityException) return false;
            throw;
        }
    }

    static bool TryId(string key, out int id) {
        id = 0;
        if (String.IsNullOrEmpty(key)) return false;
        if (!Int32.TryParse(key, NumberStyles.None, CultureInfo.InvariantCulture, out id)) return false;
        if (id <= 0) return false;
        return String.Equals(key, id.ToString(CultureInfo.InvariantCulture), StringComparison.Ordinal);
    }

    static bool TryInteger(object value, out long number) {
        number = 0;
        if (value is int) { number = (int)value; return true; }
        if (value is long) { number = (long)value; return true; }
        return false;
    }

    static bool TryReadUtc(object value, out string normalized) {
        normalized = null;
        string text = value as string;
        return text != null && TryUtc(text, out normalized);
    }

    static bool TryUtc(string text, out string normalized) {
        normalized = null;
        if (String.IsNullOrEmpty(text) || text.Length > 40 || text != text.Trim()) return false;
        if (text[text.Length - 1] != 'Z') return false;
        DateTimeOffset when;
        if (!DateTimeOffset.TryParse(text, CultureInfo.InvariantCulture, DateTimeStyles.AssumeUniversal | DateTimeStyles.AdjustToUniversal, out when)) return false;
        if (when.Offset != TimeSpan.Zero) return false;
        normalized = FormatUtc(when.UtcDateTime);
        return true;
    }

    static string FormatUtc(DateTime when) {
        DateTime utc = when.Kind == DateTimeKind.Local ? when.ToUniversalTime() : DateTime.SpecifyKind(when, DateTimeKind.Utc);
        string head = utc.ToString("yyyy-MM-dd'T'HH:mm:ss", CultureInfo.InvariantCulture);
        long fraction = utc.Ticks % TimeSpan.TicksPerSecond;
        if (fraction == 0) return head + "Z";
        return head + "." + fraction.ToString("0000000", CultureInfo.InvariantCulture).TrimEnd('0') + "Z";
    }

    static bool PlainDirectory(string path) {
        try {
            FileAttributes attr = File.GetAttributes(path);
            if ((attr & FileAttributes.Directory) == 0) return false;
            if ((attr & FileAttributes.ReparsePoint) != 0) return false;
            return true;
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            if (e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is NotSupportedException || e is System.Security.SecurityException) return false;
            throw;
        }
    }

    static bool PlainFolderIfExists(string path) {
        try {
            if (File.Exists(path)) return false;
            if (!Directory.Exists(path)) return true;
            return PlainDirectory(path);
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return false;
        }
    }

    static bool AncestorsSafe(string folder) {
        try {
            string current = Path.GetDirectoryName(folder);
            while (!String.IsNullOrEmpty(current)) {
                if (Directory.Exists(current)) {
                    if (!PlainDirectory(current)) return false;
                } else if (File.Exists(current)) {
                    return false;
                }
                string parent = Path.GetDirectoryName(current);
                if (String.Equals(parent, current, StringComparison.OrdinalIgnoreCase)) break;
                current = parent;
            }
            return true;
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return false;
        }
    }

    static bool BytesEqual(byte[] a, byte[] b) {
        if (a == null || b == null || a.Length != b.Length) return false;
        for (int i = 0; i < a.Length; i++) if (a[i] != b[i]) return false;
        return true;
    }

    static void CleanupTemp(string path) {
        if (path == null) return;
        try { if (File.Exists(path)) File.Delete(path); }
        catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            if (!(e is IOException || e is UnauthorizedAccessException || e is Problem || e is ArgumentException || e is NotSupportedException)) throw;
        }
    }

    static void CleanupEmptyFolder(string folder) {
        try {
            if (Directory.Exists(folder) && Directory.GetFileSystemEntries(folder).Length == 0) Directory.Delete(folder);
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            if (!(e is IOException || e is UnauthorizedAccessException || e is Problem || e is ArgumentException || e is NotSupportedException)) throw;
        }
    }

    static bool IsPathProblem(Exception e) {
        return e is Problem || e is ArgumentException || e is NotSupportedException || e is PathTooLongException || e is System.Security.SecurityException;
    }

    static void Log(string home, string line) {
        try {
            if (!String.IsNullOrEmpty(home) && Diagnostics.Enabled) Diagnostics.LauncherLog(home, line);
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
        }
    }
}
}
