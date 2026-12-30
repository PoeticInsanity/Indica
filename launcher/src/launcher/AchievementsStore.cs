// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Security.Cryptography;
using System.Text;

namespace Coroq {
internal static class AchievementsStore {
    const string FolderName = "achievements";
    const string PrimaryName = "achievements.json";
    const string PreviousName = "achievements.previous.json";
    const string CorruptStem = "achievements.corrupt-";
    const string CorruptSuffix = ".json";
    // 60-second quiet initial sync follows LMB / larp-more-better v0.8.1 as a
    // behavior reference only; this implementation is original Indica C# code
    // (no LMB code copied or imported).
    static readonly TimeSpan QuietWindow = TimeSpan.FromSeconds(60);

    // Null in production. Synthetic tests set this to inject failures at named
    // boundaries before the immutable primary is replaced.
    internal static Action<string> Step;

    internal static string PathFor(string home, Preferences prefs) {
        string root, profileId, error;
        if (!TryRoot(home, prefs, out root, out profileId, out error)) throw new Problem("unsafePath");
        return Path.Combine(Path.Combine(root, FolderName), PrimaryName);
    }

    internal static AchievementSnapshot Load(string home, Preferences prefs, AchievementCatalog catalog) {
        string root, profileId, rootError;
        if (!TryRoot(home, prefs, out root, out profileId, out rootError))
            return Empty(profileId, AchievementStoreStatus.Refused, "the achievements folder is invalid");
        string catalogError;
        Dictionary<int, AchievementDefinition> known = CatalogIndex(catalog, out catalogError);
        if (known == null) return Empty(profileId, AchievementStoreStatus.Refused, catalogError);
        string folder = Path.Combine(root, FolderName);
        string primary = Path.Combine(folder, PrimaryName);
        string previous = Path.Combine(folder, PreviousName);
        if (Directory.Exists(primary)) return Empty(profileId, AchievementStoreStatus.Corrupt, "the achievements file path is a directory");
        if (File.Exists(folder)) return Empty(profileId, AchievementStoreStatus.Refused, "the achievements folder path is a file");
        if (!File.Exists(primary)) return Empty(profileId, AchievementStoreStatus.Missing, null);
        byte[] bytes;
        string readError;
        if (!TryReadFile(primary, out bytes, out readError)) {
            if (readError == null) return Empty(profileId, AchievementStoreStatus.Missing, null);
            string corruptCopy = PreserveCorrupt(primary);
            return RecoverFromPrevious(previous, known, profileId, readError, corruptCopy);
        }
        bool unsupported;
        string parseError;
        AchievementSnapshot parsed = ParseBytes(bytes, known, profileId, out unsupported, out parseError);
        if (parsed != null) return parsed;
        if (unsupported) return Empty(profileId, AchievementStoreStatus.UnsupportedSchema, parseError);
        string copy = PreserveCorrupt(primary);
        return RecoverFromPrevious(previous, known, profileId, parseError, copy);
    }

    // Startup session seed (Native parity): a genuinely new game (no existing
    // save in this profile) has no old progress to absorb, so skip the 60s quiet
    // catch-up by persisting the seeded state before any live report arrives.
    // Existing/imported saves and unknown save state keep the quiet sync.
    internal static bool BeginSession(string home, Preferences prefs, AchievementCatalog catalog, bool existingSave, DateTime utcNow) {
        if (existingSave) return false;
        AchievementSnapshot loaded = Load(home, prefs, catalog);
        if (loaded.Status != AchievementStoreStatus.Missing && loaded.Status != AchievementStoreStatus.Ok && loaded.Status != AchievementStoreStatus.Recovered) return false;
        if (!loaded.Healthy || loaded.SeededQuietImport) return false;
        string root, profileId, rootError;
        if (!TryRoot(home, prefs, out root, out profileId, out rootError)) return false;
        string catalogError;
        Dictionary<int, AchievementDefinition> known = CatalogIndex(catalog, out catalogError);
        if (known == null) return false;
        AchievementSnapshot working = Clone(loaded);
        working.SeededQuietImport = true;
        working.QuietWindowStartedAtUtc = null;
        working.UpdatedAtUtc = FormatUtc(utcNow);
        working.Status = AchievementStoreStatus.Ok;
        working.Health = AchievementStoreHealth.Healthy;
        working.Note = null;
        byte[] bytes = new UTF8Encoding(false).GetBytes(Serialize(working));
        if (bytes.Length > AchievementsModel.MaxFileBytes) return false;
        string folder = Path.Combine(root, FolderName);
        string primary = Path.Combine(folder, PrimaryName);
        string previous = Path.Combine(folder, PreviousName);
        try {
            Persist(primary, previous, working, known, profileId, bytes);
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return false;
        }
        return true;
    }

    internal static AchievementApplyResult ApplyEvents(string home, Preferences prefs, AchievementCatalog catalog, IEnumerable<AchievementEvent> events, DateTime utcNow) {
        AchievementSnapshot loaded = Load(home, prefs, catalog);
        var result = new AchievementApplyResult { Snapshot = loaded, Note = loaded.Note };
        if (loaded.Status != AchievementStoreStatus.Missing && loaded.Status != AchievementStoreStatus.Ok && loaded.Status != AchievementStoreStatus.Recovered) {
            result.Rejected = CountEvents(events);
            result.Error = loaded.Note ?? "achievements store is not writable";
            return result;
        }
        string root, profileId, rootError;
        if (!TryRoot(home, prefs, out root, out profileId, out rootError)) {
            result.Rejected = CountEvents(events);
            result.Error = rootError ?? "the achievements folder is invalid";
            result.Snapshot = Empty(profileId, AchievementStoreStatus.Refused, "the achievements folder is invalid");
            return result;
        }
        string catalogError;
        Dictionary<int, AchievementDefinition> known = CatalogIndex(catalog, out catalogError);
        if (known == null) {
            result.Rejected = CountEvents(events);
            result.Error = catalogError;
            result.Snapshot = Empty(profileId, AchievementStoreStatus.Refused, catalogError);
            return result;
        }
        AchievementSnapshot working = Clone(loaded);
        int accepted = 0, ignored = 0, rejected = 0;
        bool quiet = false;
        bool windowUnstarted = false;
        if (working.SeededQuietImport) {
            quiet = false;
        } else if (working.QuietWindowStartedAtUtc == null) {
            windowUnstarted = true;
        } else {
            DateTime started;
            if (!TryParseStoredUtc(working.QuietWindowStartedAtUtc, out started)) {
                // A loaded valid store always parses; stay quiet defensively if not.
                quiet = true;
            } else if (ToUtcInstant(utcNow) - started >= QuietWindow) {
                working.SeededQuietImport = true;
                quiet = false;
            } else {
                quiet = true;
            }
        }
        string quietStart = FormatUtc(utcNow);
        var seenSequences = new Dictionary<int, HashSet<long>>();
        if (events != null) {
            foreach (AchievementEvent ev in events) {
                int id, percent;
                string observed;
                if (!ValidateEvent(ev, known, out id, out percent, out observed)) { rejected++; continue; }
                if (ev.Sequence.HasValue) {
                    HashSet<long> seen;
                    if (!seenSequences.TryGetValue(id, out seen)) { seen = new HashSet<long>(); seenSequences[id] = seen; }
                    if (!seen.Add(ev.Sequence.Value)) { ignored++; continue; }
                }
                AchievementEntry existing = null;
                bool hasExisting = working.Entries.TryGetValue(id, out existing);
                if (hasExisting && percent <= existing.Percent) { ignored++; continue; }
                if (!hasExisting && working.Entries.Count >= AchievementsModel.MaxEntries) { rejected++; continue; }
                if (windowUnstarted) {
                    // First accepted update starts the quiet window and is itself quiet.
                    working.QuietWindowStartedAtUtc = quietStart;
                    windowUnstarted = false;
                    quiet = true;
                }
                string unlocked = hasExisting ? existing.UnlockedAtUtc : null;
                // Quiet window suppresses new unlock dates. After the window (or once
                // seeded), fresh first-seen 100 and stored 0..99 -> 100 set the event's
                // observed UTC; stored 100 is equal/lower and ignored, never backfilled.
                if (!quiet && percent == 100 && (!hasExisting || existing.Percent < 100)) unlocked = observed;
                int revision = hasExisting ? (existing.Revision == Int32.MaxValue ? Int32.MaxValue : existing.Revision + 1) : 1;
                working.Entries[id] = new AchievementEntry {
                    Percent = percent,
                    UnlockedAtUtc = unlocked,
                    LastObservedAtUtc = observed,
                    Revision = revision
                };
                accepted++;
            }
        }
        if (accepted == 0) {
            result.Accepted = 0;
            result.Ignored = ignored;
            result.Rejected = rejected;
            result.Persisted = false;
            result.Snapshot = loaded;
            if (rejected > 0) result.Note = rejected.ToString(CultureInfo.InvariantCulture) + " event(s) rejected";
            return result;
        }
        working.UpdatedAtUtc = FormatUtc(utcNow);
        working.Status = AchievementStoreStatus.Ok;
        working.Health = AchievementStoreHealth.Healthy;
        working.Note = rejected > 0 ? rejected.ToString(CultureInfo.InvariantCulture) + " event(s) rejected" : null;
        byte[] bytes = new UTF8Encoding(false).GetBytes(Serialize(working));
        if (bytes.Length > AchievementsModel.MaxFileBytes) {
            return Failed(loaded, ignored, rejected + accepted, "the achievements file would exceed 1 MiB");
        }
        string folder = Path.Combine(root, FolderName);
        string primary = Path.Combine(folder, PrimaryName);
        string previous = Path.Combine(folder, PreviousName);
        try {
            Persist(primary, previous, working, known, profileId, bytes);
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return Failed(loaded, ignored, rejected + accepted, "Achievements could not be saved: " + e.Message);
        }
        result.Snapshot = working;
        result.Accepted = accepted;
        result.Ignored = ignored;
        result.Rejected = rejected;
        result.Persisted = true;
        result.Error = null;
        result.Note = working.Note;
        return result;
    }

    static AchievementApplyResult Failed(AchievementSnapshot loaded, int ignored, int rejected, string error) {
        AchievementSnapshot failed = Clone(loaded);
        failed.Status = AchievementStoreStatus.WriteFailed;
        failed.Health = AchievementStoreHealth.Corrupt;
        failed.Note = "achievements could not be saved; existing files kept";
        return new AchievementApplyResult {
            Snapshot = failed,
            Accepted = 0,
            Ignored = ignored,
            Rejected = rejected,
            Persisted = false,
            Error = error,
            Note = failed.Note
        };
    }

    static int CountEvents(IEnumerable<AchievementEvent> events) {
        int count = 0;
        if (events != null) foreach (AchievementEvent ignored in events) count++;
        return count;
    }

    static bool TryRoot(string home, Preferences prefs, out string root, out string profileId, out string error) {
        root = null;
        profileId = AchievementsModel.DefaultProfileId;
        error = null;
        try {
            PlayerProfile active = prefs == null ? null : PlayerProfiles.InUse(prefs);
            if (active != null) {
                if (String.IsNullOrEmpty(active.id) || active.id.Length > 64 || HasControl(active.id)) {
                    error = "the active profile id is invalid";
                    return false;
                }
                if (String.IsNullOrEmpty(active.folder)) {
                    error = "the active profile folder is missing";
                    return false;
                }
                root = Files.Full(active.folder);
                profileId = active.id;
            } else {
                root = Files.Full(home);
                profileId = AchievementsModel.DefaultProfileId;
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

    static bool HasControl(string text) {
        for (int i = 0; i < text.Length; i++) {
            char c = text[i];
            if (c < 0x20 || c == 0x7F) return true;
        }
        return false;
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

    static AchievementSnapshot Empty(string profileId, AchievementStoreStatus status, string note) {
        return new AchievementSnapshot {
            TitleId = AchievementsModel.TitleId,
            ProfileId = profileId ?? AchievementsModel.DefaultProfileId,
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

    static AchievementSnapshot RecoverFromPrevious(string previous, Dictionary<int, AchievementDefinition> known, string profileId, string problem, string corruptCopy) {
        string kept = corruptCopy == null ? "" : "; corrupt bytes kept as " + Path.GetFileName(corruptCopy);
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
                    parsed.CorruptCopyPath = corruptCopy;
                    parsed.Note = "primary achievements file was invalid (" + problem + "); recovered previous copy" + kept;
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
        AchievementSnapshot bad = Empty(profileId, AchievementStoreStatus.Corrupt, "primary achievements file was invalid (" + problem + ")" + kept);
        bad.CorruptCopyPath = corruptCopy;
        return bad;
    }

    static AchievementSnapshot ParseBytes(byte[] bytes, Dictionary<int, AchievementDefinition> known, string expectedProfileId, out bool unsupported, out string error) {
        unsupported = false;
        error = null;
        if (bytes == null) { error = "file is missing"; return null; }
        if (bytes.Length > AchievementsModel.MaxFileBytes) { error = "file is over 1 MiB"; return null; }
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

    static bool ValidateEvent(AchievementEvent ev, Dictionary<int, AchievementDefinition> known, out int id, out int percent, out string observed) {
        id = 0;
        percent = 0;
        observed = null;
        if (ev == null) return false;
        if (!String.Equals(ev.TitleId, AchievementsModel.TitleId, StringComparison.Ordinal)) return false;
        if (!String.Equals(ev.Source, AchievementsModel.SourceEngineLocal, StringComparison.Ordinal)) return false;
        if (ev.AchievementId <= 0 || !known.ContainsKey(ev.AchievementId)) return false;
        if (ev.Percent < 0 || ev.Percent > 100) return false;
        if (ev.Sequence.HasValue && ev.Sequence.Value < 0) return false;
        if (ev.ObservedAtUtc != null && !TryReadUtc(ev.ObservedAtUtc, out observed)) return false;
        id = ev.AchievementId;
        percent = ev.Percent;
        return true;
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
        DateTime utc = ToUtcInstant(when);
        string head = utc.ToString("yyyy-MM-dd'T'HH:mm:ss", CultureInfo.InvariantCulture);
        long fraction = utc.Ticks % TimeSpan.TicksPerSecond;
        if (fraction == 0) return head + "Z";
        return head + "." + fraction.ToString("0000000", CultureInfo.InvariantCulture).TrimEnd('0') + "Z";
    }

    static DateTime ToUtcInstant(DateTime when) {
        return when.Kind == DateTimeKind.Local ? when.ToUniversalTime() : DateTime.SpecifyKind(when, DateTimeKind.Utc);
    }

    static bool TryParseStoredUtc(string text, out DateTime utc) {
        utc = default(DateTime);
        if (String.IsNullOrEmpty(text) || text.Length > 40 || text != text.Trim()) return false;
        DateTimeOffset when;
        if (!DateTimeOffset.TryParse(text, CultureInfo.InvariantCulture, DateTimeStyles.AssumeUniversal | DateTimeStyles.AdjustToUniversal, out when)) return false;
        if (when.Offset != TimeSpan.Zero) return false;
        utc = when.UtcDateTime;
        return true;
    }

    static string Serialize(AchievementSnapshot snapshot) {
        var entries = new Dictionary<string, object>();
        foreach (KeyValuePair<int, AchievementEntry> pair in snapshot.Entries) {
            AchievementEntry entry = pair.Value;
            entries[pair.Key.ToString(CultureInfo.InvariantCulture)] = new Dictionary<string, object> {
                {"percent", entry.Percent},
                {"unlocked_at_utc", entry.UnlockedAtUtc},
                {"last_observed_at_utc", entry.LastObservedAtUtc},
                {"revision", entry.Revision}
            };
        }
        var doc = new Dictionary<string, object> {
            {"schema", AchievementsModel.SchemaVersion},
            {"title_id", snapshot.TitleId},
            {"profile_id", snapshot.ProfileId},
            {"updated_at_utc", snapshot.UpdatedAtUtc},
            {"seeded_quiet_import", snapshot.SeededQuietImport},
            {"quiet_window_started_at_utc", snapshot.QuietWindowStartedAtUtc},
            {"entries", entries}
        };
        return Files.Json.Serialize(doc);
    }

    static AchievementSnapshot Clone(AchievementSnapshot source) {
        var copy = new AchievementSnapshot {
            TitleId = source.TitleId,
            ProfileId = source.ProfileId,
            UpdatedAtUtc = source.UpdatedAtUtc,
            Status = source.Status,
            Health = source.Health,
            Note = source.Note,
            CorruptCopyPath = source.CorruptCopyPath,
            SeededQuietImport = source.SeededQuietImport,
            QuietWindowStartedAtUtc = source.QuietWindowStartedAtUtc
        };
        foreach (KeyValuePair<int, AchievementEntry> pair in source.Entries) {
            AchievementEntry entry = pair.Value;
            copy.Entries[pair.Key] = new AchievementEntry {
                Percent = entry.Percent,
                UnlockedAtUtc = entry.UnlockedAtUtc,
                LastObservedAtUtc = entry.LastObservedAtUtc,
                Revision = entry.Revision
            };
        }
        return copy;
    }

    static bool SameContent(AchievementSnapshot a, AchievementSnapshot b) {
        if (!String.Equals(a.TitleId, b.TitleId, StringComparison.Ordinal)) return false;
        if (!String.Equals(a.ProfileId, b.ProfileId, StringComparison.Ordinal)) return false;
        if (!String.Equals(a.UpdatedAtUtc, b.UpdatedAtUtc, StringComparison.Ordinal)) return false;
        if (a.SeededQuietImport != b.SeededQuietImport) return false;
        if (!String.Equals(a.QuietWindowStartedAtUtc, b.QuietWindowStartedAtUtc, StringComparison.Ordinal)) return false;
        if (a.Entries.Count != b.Entries.Count) return false;
        foreach (KeyValuePair<int, AchievementEntry> pair in a.Entries) {
            AchievementEntry other;
            if (!b.Entries.TryGetValue(pair.Key, out other)) return false;
            AchievementEntry entry = pair.Value;
            if (entry.Percent != other.Percent || entry.Revision != other.Revision) return false;
            if (!String.Equals(entry.UnlockedAtUtc, other.UnlockedAtUtc, StringComparison.Ordinal)) return false;
            if (!String.Equals(entry.LastObservedAtUtc, other.LastObservedAtUtc, StringComparison.Ordinal)) return false;
        }
        return true;
    }

    static void Persist(string primary, string previous, AchievementSnapshot candidate, Dictionary<int, AchievementDefinition> known, string profileId, byte[] bytes) {
        string folder = Path.GetDirectoryName(primary);
        bool folderExisted = Directory.Exists(folder);
        Directory.CreateDirectory(folder);
        string temp = Files.Unique(folder);
        string previousTemp = null;
        try {
            Seam("beforeTempWrite");
            using (var stream = new FileStream(temp, FileMode.CreateNew, FileAccess.Write, FileShare.None)) {
                stream.Write(bytes, 0, bytes.Length);
                stream.Flush(true);
            }
            Seam("afterTempFlush");
            byte[] back;
            string readError;
            if (!TryReadFile(temp, out back, out readError)) throw new IOException("temporary achievements file could not be read back");
            if (!BytesEqual(bytes, back)) throw new IOException("temporary achievements file did not match after read back");
            string expectedHash = HashBytes(bytes), actualHash = HashBytes(back);
            if (!String.Equals(expectedHash, actualHash, StringComparison.Ordinal)) throw new IOException("temporary achievements file hash mismatch");
            bool unsupported;
            string parseError;
            AchievementSnapshot parsed = ParseBytes(back, known, profileId, out unsupported, out parseError);
            if (parsed == null || unsupported) throw new IOException("temporary achievements file did not parse after read back");
            if (!SameContent(parsed, candidate)) throw new IOException("temporary achievements file content mismatch after read back");
            Seam("afterTempVerified");
            if (Directory.Exists(primary)) throw new IOException("achievements file path is a directory");
            if (File.Exists(primary)) {
                byte[] oldBytes;
                string oldError;
                if (!TryReadFile(primary, out oldBytes, out oldError)) throw new IOException("existing achievements file could not be read before replacement");
                bool oldUnsupported;
                string oldNote;
                AchievementSnapshot oldParsed = ParseBytes(oldBytes, known, profileId, out oldUnsupported, out oldNote);
                if (oldParsed == null && oldUnsupported) throw new IOException("a newer achievements schema appeared; refusing to overwrite");
                if (oldParsed != null) {
                    previousTemp = Files.Unique(folder);
                    Seam("beforePreviousWrite");
                    using (var stream = new FileStream(previousTemp, FileMode.CreateNew, FileAccess.Write, FileShare.None)) {
                        stream.Write(oldBytes, 0, oldBytes.Length);
                        stream.Flush(true);
                    }
                    Seam("afterPreviousFlush");
                    byte[] previousBack;
                    string previousReadError;
                    if (!TryReadFile(previousTemp, out previousBack, out previousReadError) || !BytesEqual(oldBytes, previousBack))
                        throw new IOException("previous achievements copy did not verify after read back");
                    if (!String.Equals(HashBytes(oldBytes), HashBytes(previousBack), StringComparison.Ordinal))
                        throw new IOException("previous achievements copy hash mismatch");
                    bool previousUnsupported;
                    string previousParseError;
                    AchievementSnapshot previousParsed = ParseBytes(previousBack, known, profileId, out previousUnsupported, out previousParseError);
                    if (previousParsed == null || previousUnsupported) throw new IOException("previous achievements copy did not parse after read back");
                    Seam("beforePreviousPublish");
                    Files.Publish(previousTemp, previous);
                    previousTemp = null;
                    Seam("afterPreviousPublish");
                } else {
                    string preserved = PreserveCorrupt(primary);
                    if (preserved == null) throw new IOException("existing corrupt achievements file could not be preserved");
                }
            }
            Seam("beforePrimaryPublish");
            Files.Publish(temp, primary);
            temp = null;
        } finally {
            CleanupTemp(temp);
            CleanupTemp(previousTemp);
            if (!folderExisted) CleanupEmptyFolder(folder);
        }
    }

    static void Seam(string name) {
        Action<string> action = Step;
        if (action != null) action(name);
    }

    static string PreserveCorrupt(string primary) {
        try {
            string folder = Path.GetDirectoryName(primary);
            if (String.IsNullOrEmpty(folder) || !Directory.Exists(folder) || !File.Exists(primary)) return null;
            string hash;
            using (var stream = new FileStream(primary, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete)) hash = Files.Hash(stream);
            for (int attempt = 0; attempt < 16; attempt++) {
                string suffix = attempt == 0 ? "" : "-" + (attempt + 1).ToString(CultureInfo.InvariantCulture);
                string target = Path.Combine(folder, CorruptStem + hash.Substring(0, 16) + suffix + CorruptSuffix);
                if (File.Exists(target)) {
                    string existingHash = null;
                    try {
                        using (var stream = new FileStream(target, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete)) existingHash = Files.Hash(stream);
                    } catch (Exception e) {
                        if (e is OutOfMemoryException) throw;
                        existingHash = null;
                    }
                    if (String.Equals(existingHash, hash, StringComparison.OrdinalIgnoreCase)) return target;
                    continue;
                }
                string temp = Files.Unique(folder);
                try {
                    using (var input = new FileStream(primary, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                    using (var output = new FileStream(temp, FileMode.CreateNew, FileAccess.Write, FileShare.None)) {
                        byte[] buffer = new byte[65536];
                        int read;
                        while ((read = input.Read(buffer, 0, buffer.Length)) > 0) output.Write(buffer, 0, read);
                        output.Flush(true);
                    }
                    string copyHash;
                    using (var stream = File.OpenRead(temp)) copyHash = Files.Hash(stream);
                    if (!String.Equals(copyHash, hash, StringComparison.OrdinalIgnoreCase)) return null;
                    Files.Publish(temp, target);
                    temp = null;
                    return target;
                } finally {
                    CleanupTemp(temp);
                }
            }
            return null;
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            if (IsPathProblem(e) || e is IOException || e is UnauthorizedAccessException || e is Problem) return null;
            throw;
        }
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
                    if (buffer.Length + read > AchievementsModel.MaxFileBytes) {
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

    static bool BytesEqual(byte[] a, byte[] b) {
        if (a == null || b == null || a.Length != b.Length) return false;
        for (int i = 0; i < a.Length; i++) if (a[i] != b[i]) return false;
        return true;
    }

    static string HashBytes(byte[] bytes) {
        using (var sha = SHA256.Create()) return Hex(sha.ComputeHash(bytes));
    }

    static string Hex(byte[] bytes) {
        return BitConverter.ToString(bytes).Replace("-", "").ToLowerInvariant();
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
}
}
