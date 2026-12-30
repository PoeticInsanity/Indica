// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text;
using System.Threading;

namespace Coroq {
internal sealed class AchievementBridgePumpResult {
    public int PendingSeen { get; set; }
    public int Persisted { get; set; }
    public int Ignored { get; set; }
    public int Rejected { get; set; }
    public int AcksWritten { get; set; }
    public bool StoppedForStore { get; set; }
    public bool StoppedForAckFailure { get; set; }
    public string Error { get; set; }
}

// Profile-scoped consumer for the frozen offline achievements bridge:
//   <prefs.ActiveData>\achievements-bridge\pending\<event_id>.json
//   <prefs.ActiveData>\achievements-bridge\acks\acks.json
// The launcher stays the single writer of AchievementsStore; one bounded sweep
// validates up to 64 pending events, persists through AchievementsStore, writes
// the terminal ack atomically, and only then removes the pending file.
internal static class AchievementsBridge {
    internal const int MaxPendingBytes = 8 * 1024;
    internal const int MaxPendingPerSweep = 64;
    internal const int MaxAckEntries = 256;
    internal const int MaxAckLedgerBytes = 256 * 1024;
    internal const int MaxNameChars = 160;
    const string BridgeFolder = "achievements-bridge";
    const string PendingFolder = "pending";
    const string AcksFolder = "acks";
    const string AcksFileName = "acks.json";
    const int SchemaVersion = 1;

    static readonly object PumpGate = new object();
    static readonly string[] PendingFields = {
        "schema", "event_id", "session_id", "title_id", "achievement_id",
        "percent", "observed_at_utc", "sequence", "source"
    };
    static readonly string[] AckFields = {
        "event_id", "session_id", "title_id", "achievement_id", "percent",
        "observed_at_utc", "status", "unlock", "unlocked_at_utc", "name"
    };

    internal static string DirFor(string home, Preferences prefs) {
        if (prefs == null) throw new Problem("unsafePath");
        // The engine's COROQ_DATA_DIR for the active profile is prefs.ActiveData.
        // home is kept for symmetry with AchievementsStore.PathFor.
        string data = prefs.ActiveData;
        string full = Files.Full(data);
        if (String.IsNullOrEmpty(full) || full.Length <= Path.GetPathRoot(full).TrimEnd('\\').Length) throw new Problem("unsafePath");
        return Path.Combine(full, BridgeFolder);
    }

    internal static AchievementBridgePumpResult Pump(string home, Preferences prefs) {
        return Pump(home, prefs, AchievementsCatalogProvider.Create(), DateTime.UtcNow);
    }

    internal static AchievementBridgePumpResult Pump(string home, Preferences prefs, AchievementCatalog catalog, DateTime utcNow) {
        var result = new AchievementBridgePumpResult();
        lock (PumpGate) {
            string bridge, pendingDir, acksDir, acksPath;
            try {
                Paths(home, prefs, out bridge, out pendingDir, out acksDir, out acksPath);
            } catch (Exception e) {
                if (e is OutOfMemoryException) throw;
                if (IsPathProblem(e)) {
                    result.Error = "the bridge path is invalid";
                    return result;
                }
                throw;
            }
            if (!Directory.Exists(bridge) || !Directory.Exists(pendingDir)) return result;
            if (!PlainDirectory(pendingDir)) return result;
            List<string> names = PendingFiles(pendingDir);
            if (names.Count == 0) return result;

            AchievementSnapshot health = AchievementsStore.Load(home, prefs, catalog);
            if (health == null || !health.Healthy) {
                result.StoppedForStore = true;
                result.Error = health == null ? "the achievements store is not healthy" : StoreStopError(health, null);
                ExportViewAfterPump(home, prefs);
                return result;
            }

            BridgeLedger ledger = null;
            int processed = 0;
            foreach (string name in names) {
                if (processed >= MaxPendingPerSweep) break;
                processed++;
                result.PendingSeen++;
                string path = Path.Combine(pendingDir, name);
                string stem = name.Substring(0, name.Length - 5);
                byte[] bytes;
                int read = ReadBounded(path, MaxPendingBytes, out bytes);
                if (read == 2) {
                    result.PendingSeen--;
                    continue;
                }
                if (read == 3) {
                    result.Error = "a pending file could not be read";
                    break;
                }

                PendingEvent ev;
                AckEntry rejected;
                string error = null;
                if (!TryParsePending(bytes, read == 1, stem, utcNow, out ev, out rejected)) {
                    if (ledger == null && !LoadAckLedger(acksDir, acksPath, out ledger, out error)) {
                        result.Error = error;
                        result.StoppedForAckFailure = true;
                        break;
                    }
                    bool changed;
                    if (!AppendAck(ledger, rejected, out changed, out error)) {
                        result.Error = error;
                        result.StoppedForAckFailure = true;
                        break;
                    }
                    result.Rejected++;
                    if (changed) result.AcksWritten++;
                    if (!DeletePending(path, out error)) {
                        result.Error = error;
                        break;
                    }
                    continue;
                }

                AchievementApplyResult applied = AchievementsStore.ApplyEvents(home, prefs, catalog, new[] { ev.ToStoreEvent() }, utcNow);
                AckEntry ack;
                bool unlock = false;
                if (applied.Persisted) {
                    AchievementEntry entry = null;
                    // Quiet addendum: unlock true only when the store actually recorded
                    // an observed date equal to this event's observed timestamp (post-window
                    // first-seen 100 or stored 0..99 -> 100; quiet-window 100s stay null).
                    unlock = ev.Percent == 100 && applied.Accepted == 1 && applied.Snapshot != null
                        && applied.Snapshot.Entries != null
                        && applied.Snapshot.Entries.TryGetValue(ev.AchievementId, out entry)
                        && entry != null && entry.Percent == 100
                        && entry.UnlockedAtUtc != null
                        && String.Equals(entry.UnlockedAtUtc, ev.ObservedAtUtc, StringComparison.Ordinal);
                    ack = AckEntry.Persisted(ev, unlock, unlock ? entry.UnlockedAtUtc : null, CatalogName(catalog, ev.AchievementId));
                    result.Persisted++;
                } else if (applied.Snapshot == null || !applied.Snapshot.Healthy) {
                    result.StoppedForStore = true;
                    result.Error = StoreStopError(applied.Snapshot, applied.Error);
                    break;
                } else if (applied.Rejected > 0) {
                    ack = AckEntry.RejectedFromEvent(ev, CatalogName(catalog, ev.AchievementId));
                    result.Rejected++;
                } else {
                    ack = AckEntry.Ignored(ev, CatalogName(catalog, ev.AchievementId));
                    result.Ignored++;
                }

                if (ledger == null && !LoadAckLedger(acksDir, acksPath, out ledger, out error)) {
                    result.Error = error;
                    result.StoppedForAckFailure = true;
                    break;
                }
                bool written;
                if (!AppendAck(ledger, ack, out written, out error)) {
                    result.Error = error;
                    result.StoppedForAckFailure = true;
                    break;
                }
                if (written) result.AcksWritten++;
                if (!DeletePending(path, out error)) {
                    result.Error = error;
                    break;
                }
                if (unlock && written) {
                    try { AchievementUnlockSound.OnUnlock(prefs, ev.SessionId, ev.EventId); }
                    catch (Exception e) { if (e is OutOfMemoryException) throw; }
                }
            }
        }
        if (result.PendingSeen > 0 || result.Persisted > 0 || result.Ignored > 0 || result.Rejected > 0
            || result.AcksWritten > 0 || result.StoppedForStore) {
            ExportViewAfterPump(home, prefs);
        }
        return result;
    }

    static void ExportViewAfterPump(string home, Preferences prefs) {
        try { AchievementsView.Update(home, prefs); }
        catch (Exception e) { if (e is OutOfMemoryException) throw; }
    }

    internal static IDisposable Watch(string home, Preferences prefs, TimeSpan? every = null) {
        return new BridgeWatcher(home, prefs, every);
    }

    static void Paths(string home, Preferences prefs, out string bridge, out string pendingDir, out string acksDir, out string acksPath) {
        bridge = DirFor(home, prefs);
        pendingDir = Path.Combine(bridge, PendingFolder);
        acksDir = Path.Combine(bridge, AcksFolder);
        acksPath = Path.Combine(acksDir, AcksFileName);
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

    static List<string> PendingFiles(string pendingDir) {
        var candidates = new List<PendingCandidate>();
        string[] files;
        try {
            files = Directory.GetFiles(pendingDir, "*", SearchOption.TopDirectoryOnly);
        } catch (DirectoryNotFoundException) {
            return new List<string>();
        } catch (IOException) {
            return new List<string>();
        } catch (UnauthorizedAccessException) {
            return new List<string>();
        }
        foreach (string path in files) {
            string name = Path.GetFileName(path);
            if (String.IsNullOrEmpty(name) || !name.EndsWith(".json", StringComparison.Ordinal)) continue;
            string stem = name.Substring(0, name.Length - 5);
            if (!IsEventIdToken(stem)) continue;
            FileAttributes attr;
            try {
                attr = File.GetAttributes(path);
            } catch (FileNotFoundException) {
                continue;
            } catch (DirectoryNotFoundException) {
                continue;
            } catch (IOException) {
                continue;
            } catch (UnauthorizedAccessException) {
                continue;
            }
            if ((attr & FileAttributes.Directory) != 0) continue;
            if ((attr & FileAttributes.ReparsePoint) != 0) continue;
            if ((attr & FileAttributes.Hidden) != 0) continue;
            var candidate = new PendingCandidate { FileName = name };
            string session;
            long sequence;
            if (TryPendingOrder(stem, out session, out sequence)) {
                candidate.Ordered = true;
                candidate.Session = session;
                candidate.Sequence = sequence;
            }
            candidates.Add(candidate);
        }
        // Per-session numeric sequence order, not ordinal filename order:
        // session-9 must precede session-10 and session-99 precede session-100.
        candidates.Sort(ComparePendingFiles);
        var names = new List<string>(candidates.Count);
        foreach (PendingCandidate candidate in candidates) names.Add(candidate.FileName);
        return names;
    }

    static int ComparePendingFiles(PendingCandidate a, PendingCandidate b) {
        if (a.Ordered != b.Ordered) return a.Ordered ? -1 : 1;
        if (a.Ordered) {
            int bySession = StringComparer.Ordinal.Compare(a.Session, b.Session);
            if (bySession != 0) return bySession;
            int bySequence = a.Sequence.CompareTo(b.Sequence);
            if (bySequence != 0) return bySequence;
        }
        // Malformed/unparseable candidates follow all parsed ones, in deterministic
        // ordinal filename order. This keeps the comparison a total order.
        return StringComparer.Ordinal.Compare(a.FileName, b.FileName);
    }

    static bool TryPendingOrder(string stem, out string session, out long sequence) {
        session = null;
        sequence = 0;
        int split = stem.LastIndexOf('-');
        if (split <= 0 || split >= stem.Length - 1) return false;
        string prefix = stem.Substring(0, split);
        if (!IsSessionIdToken(prefix)) return false;
        string suffix = stem.Substring(split + 1);
        if (suffix.Length > 1 && suffix[0] == '0') return false;
        for (int i = 0; i < suffix.Length; i++) {
            if (suffix[i] < '0' || suffix[i] > '9') return false;
        }
        long parsed;
        if (!Int64.TryParse(suffix, NumberStyles.None, CultureInfo.InvariantCulture, out parsed)) return false;
        session = prefix;
        sequence = parsed;
        return true;
    }

    sealed class PendingCandidate {
        internal string FileName;
        internal bool Ordered;
        internal string Session;
        internal long Sequence;
    }

    // 0 = read, 1 = over limit (bytes holds the bounded prefix), 2 = missing,
    // 3 = unreadable/other path failure.
    static int ReadBounded(string path, int limit, out byte[] bytes) {
        bytes = null;
        try {
            using (var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete)) {
                var buffer = new MemoryStream();
                byte[] chunk = new byte[4096];
                int total = 0;
                bool tooLarge = false;
                while (true) {
                    int read = stream.Read(chunk, 0, chunk.Length);
                    if (read <= 0) break;
                    int room = limit - total;
                    if (room > 0) {
                        int take = read < room ? read : room;
                        buffer.Write(chunk, 0, take);
                        total += take;
                    }
                    if (read > room) {
                        tooLarge = true;
                        break;
                    }
                }
                bytes = buffer.ToArray();
                return tooLarge ? 1 : 0;
            }
        } catch (FileNotFoundException) {
            return 2;
        } catch (DirectoryNotFoundException) {
            return 2;
        } catch (IOException) {
            return 3;
        } catch (UnauthorizedAccessException) {
            return 3;
        } catch (ArgumentException) {
            return 3;
        } catch (NotSupportedException) {
            return 3;
        }
    }

    static bool TryParsePending(byte[] bytes, bool tooLarge, string stem, DateTime utcNow, out PendingEvent ev, out AckEntry rejected) {
        ev = null;
        rejected = null;
        string fallbackEvent = stem;
        string fallbackSession = DeriveSession(stem);
        int fallbackAchievement = 0;
        int fallbackPercent = 0;
        string fallbackObserved = FormatUtc(utcNow);
        if (tooLarge || bytes == null) {
            rejected = AckEntry.RejectedFallback(fallbackEvent, fallbackSession, fallbackAchievement, fallbackPercent, fallbackObserved);
            return false;
        }
        string text;
        try {
            text = new UTF8Encoding(false, true).GetString(bytes);
        } catch (DecoderFallbackException) {
            rejected = AckEntry.RejectedFallback(fallbackEvent, fallbackSession, fallbackAchievement, fallbackPercent, fallbackObserved);
            return false;
        } catch (ArgumentException) {
            rejected = AckEntry.RejectedFallback(fallbackEvent, fallbackSession, fallbackAchievement, fallbackPercent, fallbackObserved);
            return false;
        }
        if (!StrictJson.IsObject(text) || !DepthWithin(text, 8)) {
            rejected = AckEntry.RejectedFallback(fallbackEvent, fallbackSession, fallbackAchievement, fallbackPercent, fallbackObserved);
            return false;
        }
        Dictionary<string, object> doc;
        try {
            doc = Files.Json.Deserialize<Dictionary<string, object>>(text);
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            rejected = AckEntry.RejectedFallback(fallbackEvent, fallbackSession, fallbackAchievement, fallbackPercent, fallbackObserved);
            return false;
        }
        if (doc == null) {
            rejected = AckEntry.RejectedFallback(fallbackEvent, fallbackSession, fallbackAchievement, fallbackPercent, fallbackObserved);
            return false;
        }

        // Keep only bounded, contract-shaped fields for a rejected ack.
        object value;
        if (doc.TryGetValue("event_id", out value)) {
            string s = value as string;
            if (s != null && IsEventIdToken(s)) fallbackEvent = s;
        }
        if (doc.TryGetValue("session_id", out value)) {
            string s = value as string;
            if (s != null && IsSessionIdToken(s)) fallbackSession = s;
        } else {
            fallbackSession = DeriveSession(fallbackEvent);
        }
        if (doc.TryGetValue("achievement_id", out value)) {
            long n;
            if (TryInteger(value, out n) && n >= 1 && n <= Int32.MaxValue) fallbackAchievement = (int)n;
        }
        if (doc.TryGetValue("percent", out value)) {
            long n;
            if (TryInteger(value, out n) && n >= 0 && n <= 100) fallbackPercent = (int)n;
        }
        if (doc.TryGetValue("observed_at_utc", out value)) {
            string s = value as string;
            if (s != null && TryCanonicalUtc(s)) fallbackObserved = s;
        }
        rejected = AckEntry.RejectedFallback(fallbackEvent, fallbackSession, fallbackAchievement, fallbackPercent, fallbackObserved);

        if (doc.Count != PendingFields.Length) return false;
        foreach (string field in PendingFields) if (!doc.ContainsKey(field)) return false;

        long schema;
        if (!doc.TryGetValue("schema", out value) || !TryInteger(value, out schema) || schema != SchemaVersion) return false;
        string eventId, sessionId, titleId, source, observed;
        if (!TryString(doc, "event_id", out eventId) || !IsEventIdToken(eventId)) return false;
        if (!TryString(doc, "session_id", out sessionId) || !IsSessionIdToken(sessionId)) return false;
        if (!TryString(doc, "title_id", out titleId) || !String.Equals(titleId, AchievementsModel.TitleId, StringComparison.Ordinal)) return false;
        if (!TryString(doc, "source", out source) || !String.Equals(source, AchievementsModel.SourceEngineLocal, StringComparison.Ordinal)) return false;
        long sequence;
        if (!doc.TryGetValue("sequence", out value) || !TryInteger(value, out sequence) || sequence < 0) return false;
        long achievementId, percent;
        if (!doc.TryGetValue("achievement_id", out value) || !TryInteger(value, out achievementId) || achievementId < 1 || achievementId > Int32.MaxValue) return false;
        if (!doc.TryGetValue("percent", out value) || !TryInteger(value, out percent) || percent < 0 || percent > 100) return false;
        if (!TryString(doc, "observed_at_utc", out observed) || !TryCanonicalUtc(observed)) return false;
        string expectedEvent = sessionId + "-" + sequence.ToString(CultureInfo.InvariantCulture);
        if (!String.Equals(eventId, expectedEvent, StringComparison.Ordinal)) return false;
        if (!String.Equals(stem, eventId, StringComparison.Ordinal)) return false;

        ev = new PendingEvent {
            EventId = eventId,
            SessionId = sessionId,
            TitleId = titleId,
            AchievementId = (int)achievementId,
            Percent = (int)percent,
            ObservedAtUtc = observed,
            Sequence = sequence,
            Source = source
        };
        rejected = null;
        return true;
    }

    static bool DepthWithin(string text, int maxDepth) {
        int depth = 0;
        bool inString = false;
        bool escape = false;
        for (int i = 0; i < text.Length; i++) {
            char c = text[i];
            if (inString) {
                if (escape) escape = false;
                else if (c == '\\') escape = true;
                else if (c == '"') inString = false;
                continue;
            }
            if (c == '"') {
                inString = true;
            } else if (c == '{' || c == '[') {
                depth++;
                if (depth > maxDepth) return false;
            } else if (c == '}' || c == ']') {
                depth--;
                if (depth < 0) return false;
            }
        }
        return depth == 0 && !inString;
    }

    static bool TryString(Dictionary<string, object> doc, string key, out string text) {
        text = null;
        object value;
        if (!doc.TryGetValue(key, out value)) return false;
        text = value as string;
        return text != null;
    }

    static bool TryInteger(object value, out long number) {
        number = 0;
        if (value is int) {
            number = (int)value;
            return true;
        }
        if (value is long) {
            number = (long)value;
            return true;
        }
        return false;
    }

    static bool IsEventIdToken(string text) {
        return TokenChars(text, 64);
    }

    static bool IsSessionIdToken(string text) {
        return TokenChars(text, 32);
    }

    static bool TokenChars(string text, int max) {
        if (String.IsNullOrEmpty(text) || text.Length > max) return false;
        for (int i = 0; i < text.Length; i++) {
            char c = text[i];
            bool ok = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_' || c == '-';
            if (!ok) return false;
        }
        return true;
    }

    static string DeriveSession(string eventId) {
        if (!String.IsNullOrEmpty(eventId)) {
            int at = eventId.LastIndexOf('-');
            if (at > 0) {
                string prefix = eventId.Substring(0, at);
                if (IsSessionIdToken(prefix)) return prefix;
            }
        }
        return "unknown";
    }

    static bool TryCanonicalUtc(string text) {
        if (String.IsNullOrEmpty(text) || text.Length != 20) return false;
        if (text[4] != '-' || text[7] != '-' || text[10] != 'T' || text[13] != ':' || text[16] != ':' || text[19] != 'Z') return false;
        for (int i = 0; i < text.Length; i++) {
            if (i == 4 || i == 7 || i == 10 || i == 13 || i == 16 || i == 19) continue;
            if (text[i] < '0' || text[i] > '9') return false;
        }
        int year = Int32.Parse(text.Substring(0, 4), CultureInfo.InvariantCulture);
        int month = Int32.Parse(text.Substring(5, 2), CultureInfo.InvariantCulture);
        int day = Int32.Parse(text.Substring(8, 2), CultureInfo.InvariantCulture);
        int hour = Int32.Parse(text.Substring(11, 2), CultureInfo.InvariantCulture);
        int minute = Int32.Parse(text.Substring(14, 2), CultureInfo.InvariantCulture);
        int second = Int32.Parse(text.Substring(17, 2), CultureInfo.InvariantCulture);
        if (year < 1 || year > 9999 || month < 1 || month > 12 || hour > 23 || minute > 59 || second > 59) return false;
        int[] days = { 31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31 };
        int most = days[month - 1];
        if (month == 2 && ((year % 4 == 0 && year % 100 != 0) || year % 400 == 0)) most = 29;
        return day >= 1 && day <= most;
    }

    static string FormatUtc(DateTime when) {
        DateTime utc = when.Kind == DateTimeKind.Local ? when.ToUniversalTime() : when;
        return utc.ToString("yyyy-MM-dd'T'HH:mm:ss'Z'", CultureInfo.InvariantCulture);
    }

    static string CatalogName(AchievementCatalog catalog, int id) {
        if (catalog == null || catalog.Achievements == null) return null;
        foreach (AchievementDefinition def in catalog.Achievements) {
            if (def == null || def.Id != id || def.Name == null) continue;
            string name = def.Name.Trim();
            if (name.Length == 0 || name.Length > MaxNameChars) return null;
            for (int i = 0; i < name.Length; i++) {
                char c = name[i];
                if (c < 0x20 || c == 0x7F) return null;
            }
            return name;
        }
        return null;
    }

    static string StoreStopError(AchievementSnapshot snapshot, string error) {
        if (snapshot != null && snapshot.Status == AchievementStoreStatus.WriteFailed)
            return "the achievements store could not be saved; pending events kept";
        if (snapshot != null && !String.IsNullOrEmpty(snapshot.Note)) return snapshot.Note;
        if (!String.IsNullOrEmpty(error)) return "the achievements store is not healthy";
        return "the achievements store is not healthy";
    }

    static bool DeletePending(string path, out string error) {
        error = null;
        try {
            File.Delete(path);
            return true;
        } catch (FileNotFoundException) {
            return true;
        } catch (DirectoryNotFoundException) {
            return true;
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            if (e is IOException || e is UnauthorizedAccessException || e is Problem) {
                error = "a pending file could not be removed";
                return false;
            }
            throw;
        }
    }

    static bool LoadAckLedger(string acksDir, string acksPath, out BridgeLedger ledger, out string error) {
        ledger = null;
        error = null;
        if (Directory.Exists(acksPath)) {
            error = "the ack ledger path is a directory";
            return false;
        }
        if (!File.Exists(acksPath)) {
            ledger = new BridgeLedger(acksDir, acksPath);
            return true;
        }
        FileAttributes attr;
        try {
            attr = File.GetAttributes(acksPath);
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            if (e is IOException || e is UnauthorizedAccessException) {
                error = "the ack ledger could not be read";
                return false;
            }
            throw;
        }
        if ((attr & FileAttributes.ReparsePoint) != 0 || (attr & FileAttributes.Directory) != 0) {
            error = "the ack ledger path is not a plain file";
            return false;
        }
        byte[] bytes;
        int read = ReadBounded(acksPath, MaxAckLedgerBytes, out bytes);
        if (read == 2) {
            ledger = new BridgeLedger(acksDir, acksPath);
            return true;
        }
        if (read == 3) {
            error = "the ack ledger could not be read";
            return false;
        }
        List<AckEntry> entries;
        if (read == 1 || !TryParseAckLedger(bytes, out entries)) {
            if (!QuarantineAckLedger(acksDir, bytes, out error)) return false;
            ledger = new BridgeLedger(acksDir, acksPath);
            return true;
        }
        ledger = new BridgeLedger(acksDir, acksPath, entries);
        return true;
    }

    static bool TryParseAckLedger(byte[] bytes, out List<AckEntry> entries) {
        entries = null;
        if (bytes == null || bytes.Length > MaxAckLedgerBytes) return false;
        string text;
        try {
            text = new UTF8Encoding(false, true).GetString(bytes);
        } catch (DecoderFallbackException) {
            return false;
        } catch (ArgumentException) {
            return false;
        }
        if (!StrictJson.IsObject(text)) return false;
        Dictionary<string, object> doc;
        try {
            doc = Files.Json.Deserialize<Dictionary<string, object>>(text);
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return false;
        }
        if (doc == null || doc.Count != 2 || !doc.ContainsKey("schema") || !doc.ContainsKey("acks")) return false;
        long schema;
        object value;
        if (!doc.TryGetValue("schema", out value) || !TryInteger(value, out schema) || schema != SchemaVersion) return false;
        System.Collections.IList array = doc["acks"] as System.Collections.IList;
        if (array == null || array.Count > MaxAckEntries) return false;
        var list = new List<AckEntry>();
        var seen = new HashSet<string>(StringComparer.Ordinal);
        foreach (object item in array) {
            Dictionary<string, object> d = item as Dictionary<string, object>;
            if (d == null) return false;
            foreach (string key in d.Keys) {
                bool known = false;
                for (int i = 0; i < AckFields.Length; i++) if (AckFields[i] == key) { known = true; break; }
                if (!known) return false;
            }
            for (int i = 0; i < 8; i++) if (!d.ContainsKey(AckFields[i])) return false;
            string eventId, sessionId, titleId, observed, status;
            if (!TryString(d, "event_id", out eventId) || !IsEventIdToken(eventId)) return false;
            if (!TryString(d, "session_id", out sessionId) || !IsSessionIdToken(sessionId)) return false;
            if (!TryString(d, "title_id", out titleId) || !String.Equals(titleId, AchievementsModel.TitleId, StringComparison.Ordinal)) return false;
            if (!TryString(d, "observed_at_utc", out observed) || !TryCanonicalUtc(observed)) return false;
            if (!TryString(d, "status", out status) || (status != "persisted" && status != "ignored" && status != "rejected")) return false;
            long achievementId, percent;
            if (!d.TryGetValue("achievement_id", out value) || !TryInteger(value, out achievementId) || achievementId < 0 || achievementId > Int32.MaxValue) return false;
            if (!d.TryGetValue("percent", out value) || !TryInteger(value, out percent) || percent < 0 || percent > 100) return false;
            if (!d.TryGetValue("unlock", out value) || !(value is bool)) return false;
            bool unlock = (bool)value;
            string unlockedAt = null;
            if (d.TryGetValue("unlocked_at_utc", out value) && value != null) {
                unlockedAt = value as string;
                if (unlockedAt == null || !TryCanonicalUtc(unlockedAt)) return false;
            }
            string name = null;
            if (d.TryGetValue("name", out value) && value != null) {
                name = value as string;
                if (name == null || !ValidStoredName(name)) return false;
            }
            if (unlock) {
                if (status != "persisted" || percent != 100 || achievementId <= 0) return false;
                if (unlockedAt == null || !String.Equals(unlockedAt, observed, StringComparison.Ordinal)) return false;
            }
            if (!seen.Add(eventId)) return false;
            list.Add(new AckEntry {
                EventId = eventId,
                SessionId = sessionId,
                TitleId = titleId,
                AchievementId = (int)achievementId,
                Percent = (int)percent,
                ObservedAtUtc = observed,
                Status = status,
                Unlock = unlock,
                UnlockedAtUtc = unlockedAt,
                Name = name
            });
        }
        entries = list;
        return true;
    }

    static bool ValidStoredName(string name) {
        if (String.IsNullOrEmpty(name) || name.Length > MaxNameChars) return false;
        if (!String.Equals(name, name.Trim(), StringComparison.Ordinal)) return false;
        for (int i = 0; i < name.Length; i++) {
            char c = name[i];
            if (c < 0x20 || c == 0x7F) return false;
        }
        return true;
    }

    static bool QuarantineAckLedger(string acksDir, byte[] bounded, out string error) {
        error = null;
        string temp = null;
        try {
            Directory.CreateDirectory(acksDir);
            byte[] copy = bounded ?? new byte[0];
            if (copy.Length > MaxAckLedgerBytes) {
                byte[] trimmed = new byte[MaxAckLedgerBytes];
                Buffer.BlockCopy(copy, 0, trimmed, 0, MaxAckLedgerBytes);
                copy = trimmed;
            }
            string hash;
            using (var stream = new MemoryStream(copy)) hash = Files.Hash(stream);
            string stem = "acks.corrupt-" + hash.Substring(0, Math.Min(16, hash.Length));
            string target = null;
            for (int attempt = 0; attempt < 16; attempt++) {
                string suffix = attempt == 0 ? "" : "-" + (attempt + 1).ToString(CultureInfo.InvariantCulture);
                string candidate = Path.Combine(acksDir, stem + suffix + ".json");
                if (!File.Exists(candidate) && !Directory.Exists(candidate)) {
                    target = candidate;
                    break;
                }
            }
            if (target == null) {
                error = "the corrupt ack ledger could not be preserved";
                return false;
            }
            temp = Files.Unique(acksDir);
            using (var stream = new FileStream(temp, FileMode.CreateNew, FileAccess.Write, FileShare.None)) {
                stream.Write(copy, 0, copy.Length);
                stream.Flush(true);
            }
            Files.Publish(temp, target);
            temp = null;
            return true;
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            if (e is IOException || e is UnauthorizedAccessException || e is Problem || e is ArgumentException || e is NotSupportedException) {
                error = "the corrupt ack ledger could not be preserved";
                return false;
            }
            throw;
        } finally {
            CleanupTemp(temp);
        }
    }

    static bool AppendAck(BridgeLedger ledger, AckEntry ack, out bool changed, out string error) {
        changed = false;
        error = null;
        foreach (AckEntry existing in ledger.Entries) {
            if (String.Equals(existing.EventId, ack.EventId, StringComparison.Ordinal)) return true;
        }
        ledger.Entries.Add(ack);
        while (ledger.Entries.Count > MaxAckEntries) ledger.Entries.RemoveAt(0);
        while (ledger.Entries.Count > 1) {
            byte[] encoded = new UTF8Encoding(false).GetBytes(SerializeLedger(ledger.Entries));
            if (encoded.Length <= MaxAckLedgerBytes) break;
            ledger.Entries.RemoveAt(0);
        }
        if (!WriteAckLedger(ledger, out error)) {
            ledger.Entries.RemoveAt(ledger.Entries.Count - 1);
            return false;
        }
        changed = true;
        return true;
    }

    static string SerializeLedger(List<AckEntry> entries) {
        var acks = new List<object>();
        foreach (AckEntry entry in entries) {
            var item = new Dictionary<string, object>();
            item["event_id"] = entry.EventId;
            item["session_id"] = entry.SessionId;
            item["title_id"] = entry.TitleId;
            item["achievement_id"] = entry.AchievementId;
            item["percent"] = entry.Percent;
            item["observed_at_utc"] = entry.ObservedAtUtc;
            item["status"] = entry.Status;
            item["unlock"] = entry.Unlock;
            item["unlocked_at_utc"] = entry.UnlockedAtUtc;
            item["name"] = entry.Name;
            acks.Add(item);
        }
        var doc = new Dictionary<string, object>();
        doc["schema"] = SchemaVersion;
        doc["acks"] = acks;
        return Files.Json.Serialize(doc);
    }

    static bool WriteAckLedger(BridgeLedger ledger, out string error) {
        error = null;
        string temp = null;
        try {
            byte[] bytes = new UTF8Encoding(false).GetBytes(SerializeLedger(ledger.Entries));
            if (bytes.Length > MaxAckLedgerBytes) {
                error = "the ack ledger would exceed 256 KiB";
                return false;
            }
            Directory.CreateDirectory(ledger.Dir);
            if (Directory.Exists(ledger.Path)) {
                error = "the ack ledger path is a directory";
                return false;
            }
            temp = Files.Unique(ledger.Dir);
            using (var stream = new FileStream(temp, FileMode.CreateNew, FileAccess.Write, FileShare.None)) {
                stream.Write(bytes, 0, bytes.Length);
                stream.Flush(true);
            }
            byte[] back;
            using (var stream = new FileStream(temp, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete)) {
                var buffer = new MemoryStream();
                byte[] chunk = new byte[4096];
                int read;
                while ((read = stream.Read(chunk, 0, chunk.Length)) > 0) {
                    if (buffer.Length + read > MaxAckLedgerBytes) {
                        error = "the ack ledger would exceed 256 KiB";
                        return false;
                    }
                    buffer.Write(chunk, 0, read);
                }
                back = buffer.ToArray();
            }
            if (back.Length != bytes.Length) {
                error = "the ack ledger did not verify after write";
                return false;
            }
            for (int i = 0; i < bytes.Length; i++) {
                if (back[i] != bytes[i]) {
                    error = "the ack ledger did not verify after write";
                    return false;
                }
            }
            Files.Publish(temp, ledger.Path);
            temp = null;
            return true;
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            if (e is IOException || e is UnauthorizedAccessException || e is Problem || e is ArgumentException || e is NotSupportedException || e is System.Security.SecurityException) {
                error = "the ack ledger could not be saved";
                return false;
            }
            throw;
        } finally {
            CleanupTemp(temp);
        }
    }

    static void CleanupTemp(string path) {
        if (path == null) return;
        try { if (File.Exists(path)) File.Delete(path); }
        catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            if (!(e is IOException || e is UnauthorizedAccessException || e is Problem || e is ArgumentException || e is NotSupportedException)) throw;
        }
    }

    static bool IsPathProblem(Exception e) {
        return e is Problem || e is ArgumentException || e is NotSupportedException || e is PathTooLongException || e is System.Security.SecurityException || e is IOException || e is UnauthorizedAccessException;
    }

    sealed class PendingEvent {
        internal string EventId;
        internal string SessionId;
        internal string TitleId;
        internal int AchievementId;
        internal int Percent;
        internal string ObservedAtUtc;
        internal long Sequence;
        internal string Source;

        internal AchievementEvent ToStoreEvent() {
            return new AchievementEvent {
                TitleId = TitleId,
                AchievementId = AchievementId,
                Percent = Percent,
                ObservedAtUtc = ObservedAtUtc,
                Sequence = Sequence,
                Source = Source
            };
        }
    }

    sealed class AckEntry {
        internal string EventId;
        internal string SessionId;
        internal string TitleId;
        internal int AchievementId;
        internal int Percent;
        internal string ObservedAtUtc;
        internal string Status;
        internal bool Unlock;
        internal string UnlockedAtUtc;
        internal string Name;

        internal static AckEntry Persisted(PendingEvent ev, bool unlock, string unlockedAt, string name) {
            return new AckEntry {
                EventId = ev.EventId,
                SessionId = ev.SessionId,
                TitleId = ev.TitleId,
                AchievementId = ev.AchievementId,
                Percent = ev.Percent,
                ObservedAtUtc = ev.ObservedAtUtc,
                Status = "persisted",
                Unlock = unlock,
                UnlockedAtUtc = unlock ? unlockedAt : null,
                Name = name
            };
        }

        internal static AckEntry Ignored(PendingEvent ev, string name) {
            return new AckEntry {
                EventId = ev.EventId,
                SessionId = ev.SessionId,
                TitleId = ev.TitleId,
                AchievementId = ev.AchievementId,
                Percent = ev.Percent,
                ObservedAtUtc = ev.ObservedAtUtc,
                Status = "ignored",
                Unlock = false,
                UnlockedAtUtc = null,
                Name = name
            };
        }

        internal static AckEntry RejectedFromEvent(PendingEvent ev, string name) {
            return new AckEntry {
                EventId = ev.EventId,
                SessionId = ev.SessionId,
                TitleId = ev.TitleId,
                AchievementId = ev.AchievementId,
                Percent = ev.Percent,
                ObservedAtUtc = ev.ObservedAtUtc,
                Status = "rejected",
                Unlock = false,
                UnlockedAtUtc = null,
                Name = name
            };
        }

        internal static AckEntry RejectedFallback(string eventId, string sessionId, int achievementId, int percent, string observed) {
            return new AckEntry {
                EventId = eventId,
                SessionId = sessionId,
                TitleId = AchievementsModel.TitleId,
                AchievementId = achievementId,
                Percent = percent,
                ObservedAtUtc = observed,
                Status = "rejected",
                Unlock = false,
                UnlockedAtUtc = null,
                Name = null
            };
        }
    }

    sealed class BridgeLedger {
        internal readonly string Dir;
        internal readonly string Path;
        internal readonly List<AckEntry> Entries;

        internal BridgeLedger(string dir, string path) : this(dir, path, new List<AckEntry>()) {
        }

        internal BridgeLedger(string dir, string path, List<AckEntry> entries) {
            Dir = dir;
            Path = path;
            Entries = entries;
        }
    }

    sealed class BridgeWatcher : IDisposable {
        readonly string home;
        readonly Preferences prefs;
        readonly TimeSpan interval;
        readonly ManualResetEventSlim stop = new ManualResetEventSlim(false);
        readonly Thread thread;
        int disposed;

        internal BridgeWatcher(string home, Preferences prefs, TimeSpan? every) {
            this.home = home;
            this.prefs = prefs;
            TimeSpan wait = every.HasValue ? every.Value : TimeSpan.FromMilliseconds(500);
            if (wait < TimeSpan.FromMilliseconds(1)) wait = TimeSpan.FromMilliseconds(500);
            interval = wait;
            thread = new Thread(Loop);
            thread.IsBackground = true;
            thread.Name = "Indica achievements bridge";
            thread.Start();
        }

        void Loop() {
            string lastScope = null;
            while (!stop.IsSet) {
                try {
                    string scope = AchievementsView.ScopeKey(prefs);
                    if (!String.Equals(scope, lastScope, StringComparison.Ordinal)) {
                        lastScope = scope;
                        AchievementsView.Update(home, prefs);
                    }
                    AchievementCatalog catalog = AchievementsCatalogProvider.Create();
                    Pump(home, prefs, catalog, DateTime.UtcNow);
                } catch (Exception) {
                    // Watchers never surface unhandled exceptions; the next sweep retries.
                }
                if (stop.IsSet) break;
                try {
                    stop.Wait(interval);
                } catch (ObjectDisposedException) {
                    break;
                }
            }
        }

        public void Dispose() {
            if (Interlocked.Exchange(ref disposed, 1) != 0) return;
            try { stop.Set(); } catch (ObjectDisposedException) { }
            try {
                if (thread != null && thread.IsAlive && Thread.CurrentThread != thread) thread.Join(5000);
            } catch (Exception) {
            }
        }
    }
}
}
