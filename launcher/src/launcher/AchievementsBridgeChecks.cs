// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;

namespace Coroq {
internal static class AchievementsBridgeChecks {
    const string Title = AchievementsModel.TitleId;

    static void Need(bool ok, string what) {
        if (!ok) throw new InvalidOperationException("achievementsBridge: " + what);
    }

    static void Throws(Action action, string what) {
        bool threw = false;
        try { action(); }
        catch (Problem) { threw = true; }
        catch (ArgumentException) { threw = true; }
        catch (NotSupportedException) { threw = true; }
        Need(threw, what);
    }

    static DateTime At(int second) {
        return new DateTime(2026, 12, 27, 20, 0, 0, DateTimeKind.Utc).AddSeconds(second);
    }

    static string UtcAt(int second) {
        return new DateTime(2026, 12, 28, 0, 0, 0, DateTimeKind.Utc).AddSeconds(second).ToString("yyyy-MM-dd'T'HH:mm:ss'Z'", CultureInfo.InvariantCulture);
    }

    static string Quote(string text) {
        return Files.Json.Serialize(text);
    }

    static AchievementDefinition Def(int id, string name) {
        return new AchievementDefinition { Id = id, Name = name, Description = "Synthetic fixture only", Target = 100, Hidden = false, Category = "test", SourceRef = "test" };
    }

    static AchievementCatalog Catalog(params AchievementDefinition[] defs) {
        var catalog = new AchievementCatalog { Schema = 1, TitleId = Title };
        foreach (AchievementDefinition def in defs) catalog.Achievements.Add(def);
        return catalog;
    }

    static AchievementCatalog CatalogNames(params string[] names) {
        var defs = new List<AchievementDefinition>();
        for (int i = 0; i < names.Length; i++) defs.Add(Def(i + 1, names[i]));
        return Catalog(defs.ToArray());
    }

    static string RawEvent(string schema, string eventId, string session, string title, string achievement, string percent, string observed, string sequence, string source, string extra) {
        return "{\"schema\":" + schema + ",\"event_id\":" + eventId + ",\"session_id\":" + session
            + ",\"title_id\":" + title + ",\"achievement_id\":" + achievement + ",\"percent\":" + percent
            + ",\"observed_at_utc\":" + observed + ",\"sequence\":" + sequence + ",\"source\":" + source + extra + "}";
    }

    static string EventJson(string session, long sequence, int achievement, int percent, string observed) {
        string seq = sequence.ToString(CultureInfo.InvariantCulture);
        return RawEvent("1", Quote(session + "-" + seq), Quote(session), Quote(Title),
            achievement.ToString(CultureInfo.InvariantCulture), percent.ToString(CultureInfo.InvariantCulture), Quote(observed), seq,
            Quote(AchievementsModel.SourceEngineLocal), "");
    }

    static string BridgeOf(ReliabilityFixture fx) {
        return AchievementsBridge.DirFor(fx.Home, fx.Prefs);
    }

    static string StorePathOf(ReliabilityFixture fx) {
        return AchievementsStore.PathFor(fx.Home, fx.Prefs);
    }

    static string WritePending(string bridge, string name, string json) {
        return WritePendingBytes(bridge, name, new UTF8Encoding(false).GetBytes(json));
    }

    static string WritePendingBytes(string bridge, string name, byte[] bytes) {
        string pending = Path.Combine(bridge, "pending");
        Directory.CreateDirectory(pending);
        string target = Path.Combine(pending, name);
        if (File.Exists(target) || Directory.Exists(target)) throw new InvalidOperationException("achievementsBridge: pending already exists: " + name);
        string temp = Files.Unique(pending);
        try {
            using (var stream = new FileStream(temp, FileMode.CreateNew, FileAccess.Write, FileShare.None)) {
                stream.Write(bytes, 0, bytes.Length);
                stream.Flush(true);
            }
            File.Move(temp, target);
            temp = null;
            return target;
        } finally {
            if (temp != null && File.Exists(temp)) File.Delete(temp);
        }
    }

    static void WriteText(string path, string text) {
        WriteBytes(path, new UTF8Encoding(false).GetBytes(text));
    }

    static void WriteBytes(string path, byte[] bytes) {
        Directory.CreateDirectory(Path.GetDirectoryName(path));
        File.WriteAllBytes(path, bytes);
    }

    static string Text(string path) {
        return new UTF8Encoding(false, true).GetString(File.ReadAllBytes(path));
    }

    static int IntOf(object value) {
        return Convert.ToInt32(value, CultureInfo.InvariantCulture);
    }

    static List<Dictionary<string, object>> ReadAcks(string bridge) {
        string path = Path.Combine(bridge, "acks", "acks.json");
        Need(File.Exists(path), "ack ledger exists");
        Dictionary<string, object> doc = Files.Json.Deserialize<Dictionary<string, object>>(Text(path));
        Need(doc != null && IntOf(doc["schema"]) == 1 && doc.ContainsKey("acks"), "ack ledger carries schema 1 and acks");
        System.Collections.IList array = doc["acks"] as System.Collections.IList;
        Need(array != null, "ack ledger acks is an array");
        var entries = new List<Dictionary<string, object>>();
        foreach (object item in array) {
            Dictionary<string, object> entry = item as Dictionary<string, object>;
            Need(entry != null, "ack ledger entry is an object");
            entries.Add(entry);
        }
        return entries;
    }

    static Dictionary<string, object> AckFor(List<Dictionary<string, object>> entries, string eventId) {
        foreach (Dictionary<string, object> entry in entries) {
            if (String.Equals(entry["event_id"] as string, eventId, StringComparison.Ordinal)) return entry;
        }
        return null;
    }

    static void NeedNoTemp(string folder, string what) {
        if (!Directory.Exists(folder)) return;
        string[] left = Directory.GetFiles(folder, ".indica-*");
        Need(left.Length == 0, what + ": no temp files remain (" + left.Length + ")");
    }

    static void NeedZero(AchievementBridgePumpResult r, string what) {
        Need(r.PendingSeen == 0 && r.Persisted == 0 && r.Ignored == 0 && r.Rejected == 0 && r.AcksWritten == 0
            && !r.StoppedForStore && !r.StoppedForAckFailure && r.Error == null, what + ": zero result with no error or stop");
    }

    static string ExistingLedgerJson(int count) {
        var acks = new List<object>();
        for (int i = 1; i <= count; i++) {
            var entry = new Dictionary<string, object>();
            entry["event_id"] = "old-" + i.ToString(CultureInfo.InvariantCulture);
            entry["session_id"] = "old";
            entry["title_id"] = Title;
            entry["achievement_id"] = 1;
            entry["percent"] = 25;
            entry["observed_at_utc"] = "2026-12-26T20:00:00Z";
            entry["status"] = "ignored";
            entry["unlock"] = false;
            entry["unlocked_at_utc"] = null;
            entry["name"] = null;
            acks.Add(entry);
        }
        var doc = new Dictionary<string, object>();
        doc["schema"] = 1;
        doc["acks"] = acks;
        return Files.Json.Serialize(doc);
    }

    internal static void Run(string root) {
        string parent = Path.Combine(root, "achievements-bridge");
        string storage = Environment.GetEnvironmentVariable("COROQ_LAUNCHER_STORAGE");
        Action<string> step = AchievementsStore.Step;
        AchievementsStore.Step = null;
        try {
            Environment.SetEnvironmentVariable("COROQ_LAUNCHER_STORAGE", "1");
            MissingAndPath(parent);
            ProgressAndUnlock(parent);
            FirstSeen100(parent);
            QuietBridgeWindow(parent);
            QuietBridgeRestartAndDelayed(parent);
            QuietBridgeProfiles(parent);
            QuietBridgeStepFailures(parent);
            NumericSequenceOrder(parent);
            BacklogNumericOrder(parent);
            HyphenSessionOrder(parent);
            IgnoredAndReplay(parent);
            InvalidPending(parent);
            StoreFailures(parent);
            AckLedgerCases(parent);
            SweepCap(parent);
            CatalogNameBounds(parent);
            Profiles(parent);
            WatcherCases(parent);
            Console.WriteLine("achievementsBridge: missing bridge no-op; 60s quiet initial window via synthetic utcNow (direct/quiet first-seen 100 and partial null dates, boundary +59.999s/+60s/+61s, seeded flag/anchor persistence, restart/backward clock, delayed delivery observed-vs-pump clock, tricky batch/replay/backfill, all-54 quiet batch zero unlock acks/null dates); profile isolation/quiet windows; Step failures during quiet init/seed transition; per-session numeric sequence order (9/10, 99/100) quiet+seeded, 100-file backlog across 64-cap sweeps quiet+seeded, hyphenated session ids; ignored/replay preserves store/first ack; invalid pending rejected/acked/deleted with ignored names untouched; unhealthy/write-failure store stops; corrupt/oversized ack ledger quarantined bounded/256 trim; 64-file cap; watcher lifecycle/profile switching/serialized pumps/concurrent Load snapshots; synthetic temp fixtures only: PASS");
        } finally {
            AchievementsStore.Step = step;
            Environment.SetEnvironmentVariable("COROQ_LAUNCHER_STORAGE", storage);
        }
    }

    static void MissingAndPath(string parent) {
        using (var fx = new ReliabilityFixture(parent, "missing")) {
            var catalog = Catalog(Def(1, "Synthetic One"));
            string bridge = BridgeOf(fx);
            string expected = Path.GetFullPath(Path.Combine(fx.Data, "achievements-bridge"));
            Need(String.Equals(bridge, expected, StringComparison.OrdinalIgnoreCase), "bridge path is <ActiveData>\\achievements-bridge");
            Need(String.Equals(AchievementsBridge.DirFor(@"C:\synthetic-other-home", fx.Prefs), expected, StringComparison.OrdinalIgnoreCase), "home does not change the bridge path");
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(5));
            NeedZero(r, "missing bridge");
            Need(!Directory.Exists(bridge), "missing bridge directory is not created");
            Need(!Directory.Exists(Path.Combine(bridge, "pending")) && !Directory.Exists(Path.Combine(bridge, "acks")), "missing pending/acks are not created");
            Need(!File.Exists(StorePathOf(fx)) && !Directory.Exists(Path.GetDirectoryName(StorePathOf(fx))), "missing store is not created");

            Directory.CreateDirectory(bridge);
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(5));
            NeedZero(r, "empty bridge");
            Need(!Directory.Exists(Path.Combine(bridge, "acks")), "empty bridge writes no acks dir");

            Directory.CreateDirectory(Path.Combine(bridge, "pending"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(5));
            NeedZero(r, "empty pending");
            Need(!Directory.Exists(Path.Combine(bridge, "acks")) && !File.Exists(StorePathOf(fx)), "empty pending has no side effects");

            var relative = new Preferences { data = "relative\\data", cache = fx.Cache, language = "en" };
            Throws(delegate { AchievementsBridge.DirFor(fx.Home, relative); }, "relative active data path is rejected");
            var empty = new Preferences { data = "", cache = fx.Cache, language = "en" };
            Throws(delegate { AchievementsBridge.DirFor(fx.Home, empty); }, "empty active data path is rejected");
        }
    }

    static void ProgressAndUnlock(string parent) {
        using (var fx = new ReliabilityFixture(parent, "progress")) {
            var catalog = CatalogNames("Synthetic First");
            string bridge = BridgeOf(fx);
            string storePath = StorePathOf(fx);
            Need(String.Equals(storePath, Path.Combine(fx.Home, "achievements", "achievements.json"), StringComparison.OrdinalIgnoreCase), "default store is home\\achievements\\achievements.json");
            string firstJson = EventJson("sessA", 1, 1, 25, "2026-12-27T20:00:00Z");
            string firstPath = WritePending(bridge, "sessA-1.json", firstJson);
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(5));
            Need(r.PendingSeen == 1 && r.Persisted == 1 && r.Ignored == 0 && r.Rejected == 0 && r.AcksWritten == 1
                && !r.StoppedForStore && !r.StoppedForAckFailure && r.Error == null, "25 percent persists in one pump");
            Need(!File.Exists(firstPath), "acknowledged 25 percent pending file is deleted");
            Need(File.Exists(storePath), "store file exists after persistence");
            Dictionary<string, object> storeDoc = Files.Json.Deserialize<Dictionary<string, object>>(Text(storePath));
            Need(IntOf(storeDoc["schema"]) == 1 && (string)storeDoc["title_id"] == Title && (string)storeDoc["profile_id"] == "default"
                && (string)storeDoc["updated_at_utc"] == "2026-12-27T20:00:05Z", "store carries schema/title/profile and pump write time");
            Dictionary<string, object> entries = storeDoc["entries"] as Dictionary<string, object>;
            Need(entries != null && entries.Count == 1, "store contains exactly the one synthetic entry");
            Dictionary<string, object> one = entries["1"] as Dictionary<string, object>;
            Need(IntOf(one["percent"]) == 25 && one["unlocked_at_utc"] == null && (string)one["last_observed_at_utc"] == "2026-12-27T20:00:00Z" && IntOf(one["revision"]) == 1,
                "25 percent entry has honest null unlock date, observed time and revision 1");
            AchievementSnapshot snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.Healthy && snap.Status == AchievementStoreStatus.Ok && snap.ProfileId == "default" && snap.Entries.Count == 1
                && snap.Entries[1].Percent == 25 && snap.Entries[1].UnlockedAtUtc == null, "store snapshot matches the persisted progress");
            Need(!snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == "2026-12-27T20:00:05Z", "first accepted progress starts the quiet window at pump utcNow");

            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            Need(acks.Count == 1, "one ack written");
            Dictionary<string, object> ack = acks[0];
            Need((string)ack["event_id"] == "sessA-1" && (string)ack["session_id"] == "sessA" && (string)ack["title_id"] == Title
                && IntOf(ack["achievement_id"]) == 1 && IntOf(ack["percent"]) == 25 && (string)ack["observed_at_utc"] == "2026-12-27T20:00:00Z"
                && (string)ack["status"] == "persisted" && !(bool)ack["unlock"] && ack["unlocked_at_utc"] == null && (string)ack["name"] == "Synthetic First",
                "first ack is persisted progress with unlock false and catalog name");
            NeedNoTemp(Path.Combine(bridge, "pending"), "progress pending");
            NeedNoTemp(Path.Combine(bridge, "acks"), "progress acks");

            string secondPath = WritePending(bridge, "sessA-2.json", EventJson("sessA", 2, 1, 100, "2026-12-27T20:01:00Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(65));
            Need(r.PendingSeen == 1 && r.Persisted == 1 && r.Ignored == 0 && r.Rejected == 0 && r.AcksWritten == 1 && r.Error == null, "100 percent at T0+60s persists and unlocks");
            Need(!File.Exists(secondPath), "acknowledged 100 percent pending file is deleted");
            snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.Healthy && snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == "2026-12-27T20:00:05Z"
                && snap.Entries[1].Percent == 100 && snap.Entries[1].UnlockedAtUtc == "2026-12-27T20:01:00Z"
                && snap.Entries[1].LastObservedAtUtc == "2026-12-27T20:01:00Z" && snap.Entries[1].Revision == 2, "post-window stored 25->100 seeds and records observed unlock timestamp");
            acks = ReadAcks(bridge);
            Need(acks.Count == 2 && (string)acks[0]["event_id"] == "sessA-1" && (string)acks[1]["event_id"] == "sessA-2", "acks are ordered oldest to newest");
            ack = acks[1];
            Need((string)ack["status"] == "persisted" && (bool)ack["unlock"] && (string)ack["unlocked_at_utc"] == "2026-12-27T20:01:00Z"
                && (string)ack["unlocked_at_utc"] == (string)ack["observed_at_utc"] && (string)ack["name"] == "Synthetic First",
                "unlock ack carries unlock true, observed timestamp and catalog name");
            Need((string)ack["observed_at_utc"] != "2026-12-27T20:01:05Z", "unlock time is the event observation, not the pump clock");
            NeedNoTemp(Path.Combine(bridge, "acks"), "progress final acks");
        }
    }

    static void FirstSeen100(string parent) {
        using (var fx = new ReliabilityFixture(parent, "first-seen")) {
            var catalog = CatalogNames("Synthetic Direct");
            string bridge = BridgeOf(fx);
            string store = StorePathOf(fx);
            WritePending(bridge, "direct-1.json", EventJson("direct", 1, 1, 100, "2026-12-27T21:00:00Z"));
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(0));
            Need(r.PendingSeen == 1 && r.Persisted == 1 && r.Ignored == 0 && r.Rejected == 0 && r.AcksWritten == 1 && r.Error == null, "first-seen 100 from empty persists");
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            Need(acks.Count == 1 && !(bool)acks[0]["unlock"] && acks[0]["unlocked_at_utc"] == null
                && (string)acks[0]["observed_at_utc"] == "2026-12-27T21:00:00Z" && (string)acks[0]["status"] == "persisted"
                && (string)acks[0]["name"] == "Synthetic Direct", "first-seen 100 ack is persisted with unlock false and null unlock date");
            AchievementSnapshot snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.Entries.Count == 1 && snap.Entries[1].Percent == 100 && snap.Entries[1].UnlockedAtUtc == null
                && snap.Entries[1].LastObservedAtUtc == "2026-12-27T21:00:00Z" && snap.Entries[1].Revision == 1,
                "first-seen 100 during quiet stores percent 100, null date, observed time and revision 1");
            Need(!snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == "2026-12-27T20:00:00Z", "first-seen 100 starts quiet window at pump clock");
            Dictionary<string, object> storeDoc = Files.Json.Deserialize<Dictionary<string, object>>(Text(store));
            Dictionary<string, object> entries = storeDoc["entries"] as Dictionary<string, object>;
            Dictionary<string, object> one = entries["1"] as Dictionary<string, object>;
            Need(one["unlocked_at_utc"] == null && (string)one["last_observed_at_utc"] == "2026-12-27T21:00:00Z" && IntOf(one["revision"]) == 1,
                "store JSON keeps schema v1 with null unlocked_at_utc for first-seen 100");
        }
    }

    static void QuietBridgeWindow(string parent) {
        using (var fx = new ReliabilityFixture(parent, "quiet-preaccept")) {
            var catalog = CatalogNames("Synthetic Pre");
            string bridge = BridgeOf(fx);
            WritePending(bridge, "bad-1.json", "{not json");
            WritePending(bridge, "unknown-1.json", EventJson("unknown", 1, 99, 25, "2026-12-27T19:00:00Z"));
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(0));
            Need(r.PendingSeen == 2 && r.Persisted == 0 && r.Ignored == 0 && r.Rejected == 2 && r.AcksWritten == 2 && r.Error == null,
                "malformed and store-rejected pending before any accepted event are rejected without starting quiet window");
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            Need(acks.Count == 2 && !(bool)acks[0]["unlock"] && !(bool)acks[1]["unlock"], "pre-accept rejected acks are unlock false");
            Need(!File.Exists(StorePathOf(fx)) && !Directory.Exists(Path.GetDirectoryName(StorePathOf(fx))), "rejected events before any accepted event write no store");
            AchievementSnapshot missingSnap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(missingSnap.Status == AchievementStoreStatus.Missing && !missingSnap.SeededQuietImport && missingSnap.QuietWindowStartedAtUtc == null,
                "no accepted event means quiet window never starts");

            WritePending(bridge, "pre-1.json", EventJson("pre", 1, 1, 100, "2026-12-27T09:00:00Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(0));
            Need(r.PendingSeen == 1 && r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "direct first-seen 100 after rejected files persists");
            AchievementSnapshot snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(!snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == "2026-12-27T20:00:00Z"
                && snap.Entries[1].Percent == 100 && snap.Entries[1].UnlockedAtUtc == null
                && snap.Entries[1].LastObservedAtUtc == "2026-12-27T09:00:00Z" && snap.Entries[1].Revision == 1,
                "direct first-seen 100 starts window at T0 and is itself quiet");
            acks = ReadAcks(bridge);
            Dictionary<string, object> preAck = AckFor(acks, "pre-1");
            Need(preAck != null && (string)preAck["status"] == "persisted" && !(bool)preAck["unlock"]
                && preAck["unlocked_at_utc"] == null && (string)preAck["observed_at_utc"] == "2026-12-27T09:00:00Z"
                && CountUnlockAcks(acks) == 0, "quiet direct first-seen 100 ack is persisted/unlock false/null with no unlock ack");
        }

        using (var fx = new ReliabilityFixture(parent, "quiet-boundary")) {
            var catalog = CatalogNames("Synthetic Quiet One", "Synthetic Quiet Two", "Synthetic Quiet Three", "Synthetic Quiet Four",
                "Synthetic Quiet Five", "Synthetic Quiet Six", "Synthetic Quiet Seven", "Synthetic Quiet Eight", "Synthetic Quiet Nine");
            string bridge = BridgeOf(fx);
            string store = StorePathOf(fx);
            DateTime t0 = At(0);
            string start = "2026-12-27T20:00:00Z";
            WritePending(bridge, "q-1.json", EventJson("q", 1, 1, 25, "2026-12-27T19:59:00Z"));
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, t0);
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "quiet boundary fixture starts window at T0");
            AchievementSnapshot snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(!snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == start && snap.Entries[1].UnlockedAtUtc == null, "T0 progress starts quiet window");

            WritePending(bridge, "q-2.json", EventJson("q", 2, 2, 100, "2026-12-27T20:00:10Z"));
            WritePending(bridge, "q-3.json", EventJson("q", 3, 3, 25, "2026-12-27T20:00:20Z"));
            WritePending(bridge, "q-4.json", EventJson("q", 4, 4, 50, "2026-12-27T20:00:21Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(30));
            Need(r.PendingSeen == 3 && r.Persisted == 3 && r.AcksWritten == 3 && r.Error == null, "mixed batch at T0+30s persists inside quiet window");
            snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(!snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == start
                && snap.Entries[2].Percent == 100 && snap.Entries[2].UnlockedAtUtc == null
                && snap.Entries[3].Percent == 25 && snap.Entries[3].UnlockedAtUtc == null
                && snap.Entries[4].Percent == 50 && snap.Entries[4].UnlockedAtUtc == null,
                "mixed quiet batch stores 100s null and partials null");
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            foreach (string id in new[] { "q-2", "q-3", "q-4" }) {
                Dictionary<string, object> a = AckFor(acks, id);
                Need(a != null && (string)a["status"] == "persisted" && !(bool)a["unlock"] && a["unlocked_at_utc"] == null,
                    id + " quiet ack is persisted unlock false null date");
            }

            WritePending(bridge, "q-5.json", EventJson("q", 5, 3, 100, "2026-12-27T20:00:39Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(40));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "quiet partial->100 at T0+40s persists");
            snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(!snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == start
                && snap.Entries[3].Percent == 100 && snap.Entries[3].UnlockedAtUtc == null
                && snap.Entries[3].LastObservedAtUtc == "2026-12-27T20:00:39Z" && snap.Entries[3].Revision == 2,
                "quiet partial->100 stores 100/null date");
            acks = ReadAcks(bridge);
            Need((string)AckFor(acks, "q-5")["status"] == "persisted" && !(bool)AckFor(acks, "q-5")["unlock"]
                && AckFor(acks, "q-5")["unlocked_at_utc"] == null, "quiet partial->100 ack is unlock false");

            WritePending(bridge, "q-6.json", EventJson("q", 6, 8, 0, "2026-12-27T20:00:44Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(45));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "quiet stored zero entry persists");

            WritePending(bridge, "q-7.json", EventJson("q", 7, 5, 100, "2026-12-27T20:00:59Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, t0.AddSeconds(59.999));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "T0+59.999s fresh first-seen 100 persists");
            snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(!snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == start
                && snap.Entries[5].Percent == 100 && snap.Entries[5].UnlockedAtUtc == null && snap.Entries[5].Revision == 1,
                "T0+59.999s remains inside quiet window (null date)");
            acks = ReadAcks(bridge);
            Need((string)AckFor(acks, "q-7")["status"] == "persisted" && !(bool)AckFor(acks, "q-7")["unlock"]
                && AckFor(acks, "q-7")["unlocked_at_utc"] == null && CountUnlockAcks(acks) == 0, "T0+59.999s quiet 100 ack unlock false; zero unlock acks so far");

            WritePending(bridge, "q-8.json", EventJson("q", 8, 6, 100, "2026-12-27T20:00:45Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, t0.AddSeconds(60));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "exactly T0+60s fresh first-seen 100 persists");
            snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == start
                && snap.Entries[6].Percent == 100 && snap.Entries[6].UnlockedAtUtc == "2026-12-27T20:00:45Z"
                && snap.Entries[6].LastObservedAtUtc == "2026-12-27T20:00:45Z" && snap.Entries[6].Revision == 1,
                "T0+60s fresh first-seen 100 seeds and stores event observed unlock date");
            Need(snap.Entries[1].UnlockedAtUtc == null && snap.Entries[2].UnlockedAtUtc == null
                && snap.Entries[3].UnlockedAtUtc == null && snap.Entries[5].UnlockedAtUtc == null,
                "quiet-seeded 100/partial entries keep null dates after seeding");
            acks = ReadAcks(bridge);
            Dictionary<string, object> aa = AckFor(acks, "q-8");
            Need(aa != null && (string)aa["status"] == "persisted" && (bool)aa["unlock"]
                && (string)aa["unlocked_at_utc"] == "2026-12-27T20:00:45Z"
                && (string)aa["unlocked_at_utc"] == (string)aa["observed_at_utc"]
                && (string)aa["name"] == "Synthetic Quiet Six" && CountUnlockAcks(acks) == 1,
                "T0+60s unlock ack is persisted/unlock true with observed date and catalog name; exactly one unlock ack");

            WritePending(bridge, "q-9.json", EventJson("q", 9, 7, 100, "2026-12-27T20:01:01Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, t0.AddSeconds(61));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "T0+61s fresh first-seen 100 persists");
            snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == start
                && snap.Entries[7].UnlockedAtUtc == "2026-12-27T20:01:01Z" && snap.Entries[6].UnlockedAtUtc == "2026-12-27T20:00:45Z",
                "T0+61s fresh 100 unlocks with observed date and existing date preserved");
            acks = ReadAcks(bridge);
            Need((bool)AckFor(acks, "q-9")["unlock"] && (string)AckFor(acks, "q-9")["unlocked_at_utc"] == "2026-12-27T20:01:01Z"
                && CountUnlockAcks(acks) == 2, "T0+61s ack unlock true and count two");

            WritePending(bridge, "q-10.json", EventJson("q", 10, 8, 100, "2026-12-27T20:01:02Z"));
            WritePending(bridge, "q-11.json", EventJson("q", 11, 9, 50, "2026-12-27T20:01:02Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, t0.AddSeconds(62));
            Need(r.Persisted == 2 && r.AcksWritten == 2 && r.Error == null, "post-window stored 0->100 and partial<100 persist");
            snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.Entries[8].Percent == 100 && snap.Entries[8].UnlockedAtUtc == "2026-12-27T20:01:02Z" && snap.Entries[8].Revision == 2
                && snap.Entries[9].Percent == 50 && snap.Entries[9].UnlockedAtUtc == null && snap.Entries[9].Revision == 1,
                "post-window stored 0->100 unlocks observed date while partial below 100 stays null");
            acks = ReadAcks(bridge);
            Need((bool)AckFor(acks, "q-10")["unlock"] && (string)AckFor(acks, "q-10")["unlocked_at_utc"] == "2026-12-27T20:01:02Z"
                && !(bool)AckFor(acks, "q-11")["unlock"] && AckFor(acks, "q-11")["unlocked_at_utc"] == null
                && CountUnlockAcks(acks) == 3, "post-window unlock ack true once and partial ack false");

            byte[] storeBefore = File.ReadAllBytes(store);
            WritePending(bridge, "q-12.json", EventJson("q", 12, 2, 100, "2026-12-27T20:10:00Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, t0.AddSeconds(63));
            Need(r.PendingSeen == 1 && r.Persisted == 0 && r.Ignored == 1 && r.AcksWritten == 1 && r.Error == null,
                "later dated 100 for quiet-seeded 100 is ignored with ignored ack");
            Need(File.ReadAllBytes(store).SequenceEqual(storeBefore), "later dated 100 never backfills quiet-seeded 100 or rewrites store");
            acks = ReadAcks(bridge);
            Dictionary<string, object> ignoredBackfill = AckFor(acks, "q-12");
            Need(ignoredBackfill != null && (string)ignoredBackfill["status"] == "ignored" && !(bool)ignoredBackfill["unlock"]
                && ignoredBackfill["unlocked_at_utc"] == null && CountUnlockAcks(acks) == 3, "backfill attempt ignored ack and no new unlock ack");
            snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.Entries[2].Percent == 100 && snap.Entries[2].UnlockedAtUtc == null
                && snap.Entries[2].LastObservedAtUtc == "2026-12-27T20:00:10Z" && snap.Entries[2].Revision == 1,
                "quiet-seeded 100 keeps null date and original observation/revision");

            byte[] ledgerBeforeReplay = File.ReadAllBytes(Path.Combine(bridge, "acks", "acks.json"));
            storeBefore = File.ReadAllBytes(store);
            WritePending(bridge, "q-8.json", EventJson("q", 8, 6, 100, "2026-12-27T20:00:45Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, t0.AddSeconds(64));
            Need(r.Persisted == 0 && r.Ignored == 1 && r.AcksWritten == 0 && r.Error == null, "replay of unlock event is ignored and preserves ack");
            Need(File.ReadAllBytes(store).SequenceEqual(storeBefore), "unlock replay leaves store byte-identical");
            Need(File.ReadAllBytes(Path.Combine(bridge, "acks", "acks.json")).SequenceEqual(ledgerBeforeReplay), "unlock replay leaves ack ledger byte-identical");
            Need(CountUnlockAcks(ReadAcks(bridge)) == 3, "replay creates no duplicate unlock ack");
            NeedNoTemp(Path.Combine(bridge, "pending"), "quiet boundary pending");
            NeedNoTemp(Path.Combine(bridge, "acks"), "quiet boundary acks");
        }

        using (var fx = new ReliabilityFixture(parent, "all-54-complete")) {
            var defs = new List<AchievementDefinition>();
            for (int i = 1; i <= 54; i++) defs.Add(Def(i, "Synthetic All " + i.ToString(CultureInfo.InvariantCulture)));
            var catalog = Catalog(defs.ToArray());
            string bridge = BridgeOf(fx);
            string pending = Path.Combine(bridge, "pending");
            for (int i = 1; i <= 54; i++) {
                WritePending(bridge, "all-" + i.ToString(CultureInfo.InvariantCulture) + ".json",
                    EventJson("all", i, i, 100, UtcAt(i - 1)));
            }
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(5));
            Need(r.PendingSeen == 54 && r.Persisted == 54 && r.Ignored == 0 && r.Rejected == 0 && r.AcksWritten == 54 && r.Error == null,
                "all-54 quiet first batch persists within one capped sweep");
            AchievementSnapshot snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.Healthy && !snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == "2026-12-27T20:00:05Z"
                && snap.Entries.Count == 54, "all-54 quiet store has 54 base entries, seeded false and start anchor");
            for (int i = 1; i <= 54; i++) {
                AchievementEntry entry = snap.Entries[i];
                Need(entry.Percent == 100 && entry.UnlockedAtUtc == null && entry.LastObservedAtUtc == UtcAt(i - 1) && entry.Revision == 1,
                    "all-54 quiet entry " + i + " stores 100 with null date and observed time");
            }
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            Need(acks.Count == 54 && CountUnlockAcks(acks) == 0, "all-54 quiet first batch writes zero unlock acks");
            foreach (Dictionary<string, object> ack in acks) {
                Need((string)ack["status"] == "persisted" && !(bool)ack["unlock"] && ack["unlocked_at_utc"] == null,
                    "all-54 quiet ack is persisted unlock false with null date");
            }
            AchievementCompletionRecord trophy = AchievementsCompletion.Derive(snap);
            Need(trophy.Unlocked && trophy.UnlockedAtUtc == null && trophy.CompletedBaseCount == 54 && trophy.TotalBaseCount == 54
                && !trophy.CountedInBase && snap.Entries.Count == 54,
                "all-54 quiet first batch derives trophy 1000 with null date outside the 54 base entries");
            Need(Directory.GetFiles(pending, "*.json").Length == 0, "all-54 quiet pending files are removed");
            Need(new FileInfo(Path.Combine(bridge, "acks", "acks.json")).Length <= AchievementsBridge.MaxAckLedgerBytes, "all-54 quiet ack ledger is bounded");
            NeedNoTemp(Path.Combine(bridge, "acks"), "all-54 quiet acks");
        }
    }

    static void QuietBridgeRestartAndDelayed(string parent) {
        using (var fx = new ReliabilityFixture(parent, "quiet-restart")) {
            var catalog = CatalogNames("Synthetic Restart One", "Synthetic Restart Two", "Synthetic Restart Three",
                "Synthetic Restart Four", "Synthetic Restart Five");
            string bridge = BridgeOf(fx);
            string store = StorePathOf(fx);
            DateTime t0 = At(0);
            string start = "2026-12-27T20:00:00Z";
            WritePending(bridge, "r-1.json", EventJson("r", 1, 1, 25, "2026-12-27T19:59:00Z"));
            Need(AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, t0).Persisted == 1, "restart fixture starts window at T0");
            WritePending(bridge, "r-2.json", EventJson("r", 2, 2, 100, "2026-12-27T20:00:30Z"));
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(30));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "restart fixture T0+30s persists");
            AchievementSnapshot snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(!snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == start && snap.Entries[2].Percent == 100 && snap.Entries[2].UnlockedAtUtc == null,
                "restart-before-boundary T0+30s event stays quiet with persisted start");
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            Need(!(bool)AckFor(acks, "r-2")["unlock"] && AckFor(acks, "r-2")["unlocked_at_utc"] == null, "restart T0+30s ack remains quiet unlock false");

            // Fresh Load/restart at T0+60s unlocks with observed date and persists seeded=true.
            snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(!snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == start, "load before boundary preserves window state");
            WritePending(bridge, "r-3.json", EventJson("r", 3, 3, 100, "2026-12-27T20:01:00Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(60));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "restart at boundary fresh 100 persists");
            snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == start
                && snap.Entries[3].Percent == 100 && snap.Entries[3].UnlockedAtUtc == "2026-12-27T20:01:00Z",
                "restart at T0+60s fresh 100 unlocks with observed date and persisted seeded=true");
            acks = ReadAcks(bridge);
            Need((bool)AckFor(acks, "r-3")["unlock"] && (string)AckFor(acks, "r-3")["unlocked_at_utc"] == "2026-12-27T20:01:00Z"
                && CountUnlockAcks(acks) == 1, "restart boundary unlock ack true with observed date");

            WritePending(bridge, "r-4.json", EventJson("r", 4, 4, 100, "2026-12-27T20:02:00Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(120));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "restart after seeded fresh 100 persists");
            snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == start && snap.Entries[4].UnlockedAtUtc == "2026-12-27T20:02:00Z",
                "once seeded true restart never opens a new quiet window");
            acks = ReadAcks(bridge);
            Need((bool)AckFor(acks, "r-4")["unlock"] && CountUnlockAcks(acks) == 2, "seeded restart fresh 100 ack unlocks");

            WritePending(bridge, "r-5.json", EventJson("r", 5, 5, 100, "2026-12-27T19:00:00Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, t0.AddSeconds(-5));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "seeded profile with clock before start persists fresh 100");
            snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == start && snap.Entries[5].UnlockedAtUtc == "2026-12-27T19:00:00Z",
                "once seeded true, backward clock still unlocks from observed time and keeps start anchor");
            acks = ReadAcks(bridge);
            Need((bool)AckFor(acks, "r-5")["unlock"] && CountUnlockAcks(acks) == 3, "seeded backward-clock fresh 100 ack unlocks");
        }

        using (var fx = new ReliabilityFixture(parent, "quiet-restart-noevent")) {
            var catalog = CatalogNames("Synthetic NoEvent One", "Synthetic NoEvent Two");
            string bridge = BridgeOf(fx);
            string store = StorePathOf(fx);
            DateTime t0 = At(0);
            string start = "2026-12-27T20:00:00Z";
            WritePending(bridge, "n-1.json", EventJson("n", 1, 1, 25, "2026-12-27T19:59:00Z"));
            Need(AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, t0).Persisted == 1, "noevent fixture starts window");
            byte[] before = File.ReadAllBytes(store);
            WritePending(bridge, "n-2.json", EventJson("n", 2, 99, 50, "2026-12-27T20:05:00Z"));
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(70));
            Need(r.PendingSeen == 1 && r.Persisted == 0 && r.Ignored == 0 && r.Rejected == 1 && r.AcksWritten == 1 && r.Error == null,
                "restart after boundary with store-rejected event writes no store");
            Need(File.ReadAllBytes(store).SequenceEqual(before), "Accepted==0 at T0+70 leaves store byte-identical");
            AchievementSnapshot snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(!snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == start, "no accepted event at T0+70 keeps seeded=false persisted start");
            WritePending(bridge, "n-3.json", EventJson("n", 3, 2, 100, "2026-12-27T20:05:00Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(70));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "first post-boundary accepted event persists");
            snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == start && snap.Entries[2].UnlockedAtUtc == "2026-12-27T20:05:00Z",
                "first accepted event after persisted boundary computes elapsed and seeds with observed unlock");
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            Need((bool)AckFor(acks, "n-3")["unlock"] && (string)AckFor(acks, "n-3")["unlocked_at_utc"] == "2026-12-27T20:05:00Z"
                && CountUnlockAcks(acks) == 1, "post-boundary accepted event writes unlock true ack");
        }

        using (var fx = new ReliabilityFixture(parent, "quiet-delayed-in")) {
            var catalog = CatalogNames("Synthetic Delayed One", "Synthetic Delayed Two");
            string bridge = BridgeOf(fx);
            DateTime t0 = At(0);
            WritePending(bridge, "del-1.json", EventJson("del", 1, 1, 100, "2026-12-27T09:00:00Z"));
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, t0);
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "delayed event delivered at T_pump starts quiet window");
            AchievementSnapshot snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(!snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == "2026-12-27T20:00:00Z"
                && snap.Entries[1].Percent == 100 && snap.Entries[1].UnlockedAtUtc == null
                && snap.Entries[1].LastObservedAtUtc == "2026-12-27T09:00:00Z",
                "delayed first-seen 100 inside quiet stores observed capture time but null unlock date");
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            Need(!(bool)AckFor(acks, "del-1")["unlock"] && AckFor(acks, "del-1")["unlocked_at_utc"] == null
                && (string)AckFor(acks, "del-1")["observed_at_utc"] == "2026-12-27T09:00:00Z",
                "delayed first-seen 100 quiet ack unlock false with observed capture time");
            WritePending(bridge, "del-2.json", EventJson("del", 2, 2, 100, "2026-12-27T09:05:00Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(30));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "delayed event inside window persists");
            snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(!snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == "2026-12-27T20:00:00Z"
                && snap.Entries[2].Percent == 100 && snap.Entries[2].UnlockedAtUtc == null, "delayed event inside window remains quiet null date");
            acks = ReadAcks(bridge);
            Need(!(bool)AckFor(acks, "del-2")["unlock"] && CountUnlockAcks(acks) == 0, "delayed event inside window ack unlock false");
        }

        using (var fx = new ReliabilityFixture(parent, "quiet-delayed-after")) {
            var catalog = CatalogNames("Synthetic After One", "Synthetic After Two", "Synthetic After Three");
            string bridge = BridgeOf(fx);
            DateTime t0 = At(0);
            WritePending(bridge, "seed-1.json", EventJson("seed", 1, 1, 25, "2026-12-27T19:59:00Z"));
            Need(AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, t0).Persisted == 1, "delayed after fixture seeds window at T0");
            WritePending(bridge, "del-1.json", EventJson("del", 1, 2, 100, "2026-12-27T09:10:00Z"));
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(60));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "delayed first-seen 100 at T_pump=T0+60 persists");
            AchievementSnapshot snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == "2026-12-27T20:00:00Z"
                && snap.Entries[2].Percent == 100 && snap.Entries[2].UnlockedAtUtc == "2026-12-27T09:10:00Z"
                && snap.Entries[2].LastObservedAtUtc == "2026-12-27T09:10:00Z",
                "post-window delayed fresh 100 uses observed_at_utc, not later pump clock");
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            Need((bool)AckFor(acks, "del-1")["unlock"] && (string)AckFor(acks, "del-1")["unlocked_at_utc"] == "2026-12-27T09:10:00Z"
                && (string)AckFor(acks, "del-1")["unlocked_at_utc"] == (string)AckFor(acks, "del-1")["observed_at_utc"]
                && CountUnlockAcks(acks) == 1, "post-window delayed ack uses event observed timestamp");
            WritePending(bridge, "del-2.json", EventJson("del", 2, 3, 100, "2026-12-27T08:00:00Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(3600));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "already-seeded delayed pending persists at later pump clock");
            snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == "2026-12-27T20:00:00Z"
                && snap.Entries[3].UnlockedAtUtc == "2026-12-27T08:00:00Z" && snap.Entries[2].UnlockedAtUtc == "2026-12-27T09:10:00Z",
                "seeded delayed pending 100 uses its observed capture timestamp, not pump clock");
            acks = ReadAcks(bridge);
            Need((bool)AckFor(acks, "del-2")["unlock"] && (string)AckFor(acks, "del-2")["unlocked_at_utc"] == "2026-12-27T08:00:00Z"
                && CountUnlockAcks(acks) == 2, "seeded delayed pending ack unlock true with observed date");
        }
    }

    static void QuietBridgeProfiles(string parent) {
        using (var fx = new ReliabilityFixture(parent, "quiet-profiles")) {
            var catalog = CatalogNames("Synthetic Quiet Profile One", "Synthetic Quiet Profile Two", "Synthetic Quiet Profile Three");
            var one = PlayerProfiles.Create(fx.Prefs, fx.Home, "Synthetic Quiet One", PlayerProfiles.Player, null, null, At(0));
            var two = PlayerProfiles.Create(fx.Prefs, fx.Home, "Synthetic Quiet Two", PlayerProfiles.Player, null, null, At(0));
            Need(one != null && two != null && one.id != two.id, "quiet profile fixtures exist");
            fx.Prefs.profile = one.id;
            string bridgeOne = BridgeOf(fx);
            fx.Prefs.profile = two.id;
            string bridgeTwo = BridgeOf(fx);

            fx.Prefs.profile = one.id;
            WritePending(bridgeOne, "p1-1.json", EventJson("p1", 1, 1, 25, "2026-12-27T19:59:00Z"));
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(0));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "profile one starts its quiet window at T0");
            fx.Prefs.profile = two.id;
            WritePending(bridgeTwo, "p2-1.json", EventJson("p2", 1, 1, 25, "2026-12-27T20:01:30Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(100));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "profile two starts its own quiet window at T0+100s");

            fx.Prefs.profile = one.id;
            WritePending(bridgeOne, "p1-2.json", EventJson("p1", 2, 2, 100, "2026-12-27T20:03:00Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(100));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "profile one post-window fresh 100 persists");
            AchievementSnapshot snapOne = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snapOne.ProfileId == one.id && snapOne.SeededQuietImport && snapOne.QuietWindowStartedAtUtc == "2026-12-27T20:00:00Z"
                && snapOne.Entries[2].UnlockedAtUtc == "2026-12-27T20:03:00Z",
                "profile one seeds and unlocks independently at its own boundary");
            List<Dictionary<string, object>> acksOne = ReadAcks(bridgeOne);
            Need(acksOne.Count == 2 && (bool)AckFor(acksOne, "p1-2")["unlock"] && CountUnlockAcks(acksOne) == 1,
                "profile one ack ledger has one unlock true");

            fx.Prefs.profile = two.id;
            WritePending(bridgeTwo, "p2-2.json", EventJson("p2", 2, 2, 100, "2026-12-27T20:03:00Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(100));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "profile two fresh 100 at T0+100s remains quiet");
            AchievementSnapshot snapTwo = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snapTwo.ProfileId == two.id && !snapTwo.SeededQuietImport && snapTwo.QuietWindowStartedAtUtc == "2026-12-27T20:01:40Z"
                && snapTwo.Entries[2].Percent == 100 && snapTwo.Entries[2].UnlockedAtUtc == null,
                "profile two stays quiet with independent anchor while profile one is seeded");
            List<Dictionary<string, object>> acksTwo = ReadAcks(bridgeTwo);
            Need(acksTwo.Count == 2 && !(bool)AckFor(acksTwo, "p2-2")["unlock"] && CountUnlockAcks(acksTwo) == 0,
                "profile two quiet 100 ack unlock false and isolated");

            WritePending(bridgeTwo, "p2-3.json", EventJson("p2", 3, 3, 100, "2026-12-27T20:05:30Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(160));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "profile two unlocks at its own T0+60 boundary");
            snapTwo = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snapTwo.SeededQuietImport && snapTwo.QuietWindowStartedAtUtc == "2026-12-27T20:01:40Z"
                && snapTwo.Entries[3].UnlockedAtUtc == "2026-12-27T20:05:30Z" && snapTwo.Entries[2].UnlockedAtUtc == null,
                "profile two seeds at its own boundary without backfilling its quiet-seeded 100");
            acksTwo = ReadAcks(bridgeTwo);
            Need(acksTwo.Count == 3 && (bool)AckFor(acksTwo, "p2-3")["unlock"] && CountUnlockAcks(acksTwo) == 1,
                "profile two ack ledger has its own single unlock true");

            fx.Prefs.profile = null;
            string bridgeDefault = BridgeOf(fx);
            WritePending(bridgeDefault, "d-1.json", EventJson("d", 1, 1, 100, "2026-12-27T20:05:00Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(200));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "default profile starts its own quiet window");
            AchievementSnapshot snapDefault = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snapDefault.ProfileId == "default" && !snapDefault.SeededQuietImport && snapDefault.QuietWindowStartedAtUtc == "2026-12-27T20:03:20Z"
                && snapDefault.Entries[1].Percent == 100 && snapDefault.Entries[1].UnlockedAtUtc == null,
                "default profile quiet window independent and starts at T0+200s");
            List<Dictionary<string, object>> acksDefault = ReadAcks(bridgeDefault);
            Need(acksDefault.Count == 1 && !(bool)AckFor(acksDefault, "d-1")["unlock"] && CountUnlockAcks(acksDefault) == 0,
                "default profile quiet 100 ack unlock false");

            fx.Prefs.profile = one.id;
            AchievementSnapshot finalOne = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(finalOne.ProfileId == one.id && finalOne.SeededQuietImport && finalOne.Entries[2].UnlockedAtUtc == "2026-12-27T20:03:00Z",
                "profile one store remains isolated and seeded");
            fx.Prefs.profile = two.id;
            AchievementSnapshot finalTwo = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(finalTwo.ProfileId == two.id && finalTwo.SeededQuietImport && finalTwo.Entries[2].UnlockedAtUtc == null
                && finalTwo.Entries[3].UnlockedAtUtc == "2026-12-27T20:05:30Z",
                "profile two store remains isolated from profile one and default");
            Need(ReadAcks(bridgeOne).Count == 2 && ReadAcks(bridgeTwo).Count == 3 && ReadAcks(bridgeDefault).Count == 1,
                "profile/default ack ledgers remain isolated");
        }
    }

    static void QuietBridgeStepFailures(string parent) {
        using (var fx = new ReliabilityFixture(parent, "quiet-init-step")) {
            var catalog = CatalogNames("Synthetic Quiet Init Retry");
            string bridge = BridgeOf(fx);
            string store = StorePathOf(fx);
            string target = WritePending(bridge, "qi-1.json", EventJson("qi", 1, 1, 100, "2026-12-27T20:00:00Z"));
            byte[] pendingBefore = File.ReadAllBytes(target);
            AchievementsStore.Step = delegate(string name) {
                if (name == "beforeTempWrite") throw new IOException("injected quiet init failure");
            };
            AchievementBridgePumpResult r;
            try {
                r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(0));
            } finally {
                AchievementsStore.Step = null;
            }
            Need(r.StoppedForStore && r.Error != null && r.Persisted == 0 && r.AcksWritten == 0, "Step failure during quiet init stops without ack");
            Need(File.Exists(target) && File.ReadAllBytes(target).SequenceEqual(pendingBefore), "quiet init failure retains pending");
            Need(!File.Exists(store) && !Directory.Exists(Path.GetDirectoryName(store)) && !Directory.Exists(Path.Combine(bridge, "acks")),
                "quiet init failure writes no store or ack");
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(5));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null && !File.Exists(target), "quiet init retry succeeds once");
            AchievementSnapshot snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(!snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == "2026-12-27T20:00:05Z"
                && snap.Entries[1].Percent == 100 && snap.Entries[1].UnlockedAtUtc == null,
                "quiet window starts at successful retry clock, not failed attempt");
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            Need(acks.Count == 1 && !(bool)acks[0]["unlock"] && acks[0]["unlocked_at_utc"] == null && CountUnlockAcks(acks) == 0,
                "quiet init retry writes persisted unlock false ack");
        }

        using (var fx = new ReliabilityFixture(parent, "quiet-seed-step")) {
            var catalog = CatalogNames("Synthetic Quiet Seed One", "Synthetic Quiet Seed Two");
            string bridge = BridgeOf(fx);
            string store = StorePathOf(fx);
            WritePending(bridge, "qs-1.json", EventJson("qs", 1, 1, 25, "2026-12-27T19:59:00Z"));
            Need(AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(0)).Persisted == 1, "seed-step fixture starts quiet window");
            byte[] storeBefore = File.ReadAllBytes(store);
            byte[] ledgerBefore = File.ReadAllBytes(Path.Combine(bridge, "acks", "acks.json"));
            string target = WritePending(bridge, "qs-2.json", EventJson("qs", 2, 2, 100, "2026-12-27T20:01:00Z"));
            byte[] pendingBefore = File.ReadAllBytes(target);
            AchievementsStore.Step = delegate(string name) {
                if (name == "beforePrimaryPublish") throw new IOException("injected quiet seed failure");
            };
            AchievementBridgePumpResult r;
            try {
                r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(60));
            } finally {
                AchievementsStore.Step = null;
            }
            Need(r.StoppedForStore && r.Error != null && r.Persisted == 0 && r.AcksWritten == 0, "Step failure during seed transition stops without ack");
            Need(File.Exists(target) && File.ReadAllBytes(target).SequenceEqual(pendingBefore), "seed transition failure retains pending");
            Need(File.ReadAllBytes(store).SequenceEqual(storeBefore), "seed transition failure leaves store byte-identical (seeded false, no unlock entry)");
            Need(File.ReadAllBytes(Path.Combine(bridge, "acks", "acks.json")).SequenceEqual(ledgerBefore), "seed transition failure leaves ack ledger unchanged");
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(61));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null && !File.Exists(target), "seed transition retry succeeds once");
            AchievementSnapshot snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == "2026-12-27T20:00:00Z"
                && snap.Entries[2].Percent == 100 && snap.Entries[2].UnlockedAtUtc == "2026-12-27T20:01:00Z",
                "seed transition retry persists seeded=true and observed unlock date");
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            Dictionary<string, object> ack = AckFor(acks, "qs-2");
            Need(ack != null && (string)ack["status"] == "persisted" && (bool)ack["unlock"]
                && (string)ack["unlocked_at_utc"] == "2026-12-27T20:01:00Z" && CountUnlockAcks(acks) == 1,
                "seed transition retry writes exactly one unlock true ack with observed date");
        }
    }

    static int CountUnlockAcks(List<Dictionary<string, object>> acks) {
        int unlocks = 0;
        foreach (Dictionary<string, object> ack in acks) if ((bool)ack["unlock"]) unlocks++;
        return unlocks;
    }

    static void OrderingCase(string parent, string fixtureName, string session, int partialSeq, int unlockSeq, string partialObserved, string unlockObserved) {
        string partialId = session + "-" + partialSeq.ToString(CultureInfo.InvariantCulture);
        string unlockId = session + "-" + unlockSeq.ToString(CultureInfo.InvariantCulture);
        using (var fx = new ReliabilityFixture(parent, fixtureName + "-quiet")) {
            var catalog = CatalogNames("Synthetic Order");
            string bridge = BridgeOf(fx);
            string store = StorePathOf(fx);
            WritePending(bridge, unlockId + ".json", EventJson(session, unlockSeq, 1, 100, unlockObserved));
            WritePending(bridge, partialId + ".json", EventJson(session, partialSeq, 1, 50, partialObserved));
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(0));
            Need(r.PendingSeen == 2 && r.Persisted == 2 && r.Ignored == 0 && r.Rejected == 0 && r.AcksWritten == 2 && r.Error == null,
                partialSeq + "/" + unlockSeq + ": numeric sequence order persists partial then unlock in quiet sweep");
            AchievementSnapshot snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.Healthy && !snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == "2026-12-27T20:00:00Z"
                && snap.Entries.Count == 1 && snap.Entries[1].Percent == 100 && snap.Entries[1].UnlockedAtUtc == null
                && snap.Entries[1].LastObservedAtUtc == unlockObserved && snap.Entries[1].Revision == 2,
                partialSeq + "/" + unlockSeq + ": quiet sweep stores partial 50 then 100 with null date and revision 2");
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            Need(acks.Count == 2 && (string)acks[0]["event_id"] == partialId && (string)acks[1]["event_id"] == unlockId,
                partialSeq + "/" + unlockSeq + ": quiet ack order numeric partial then unlock");
            Need((string)acks[0]["status"] == "persisted" && !(bool)acks[0]["unlock"] && acks[0]["unlocked_at_utc"] == null
                && (string)acks[1]["status"] == "persisted" && !(bool)acks[1]["unlock"] && acks[1]["unlocked_at_utc"] == null
                && CountUnlockAcks(acks) == 0,
                partialSeq + "/" + unlockSeq + ": quiet sweep acks both persisted unlock false and zero unlock acks");
            byte[] storeBefore = File.ReadAllBytes(store);
            byte[] ledgerBefore = File.ReadAllBytes(Path.Combine(bridge, "acks", "acks.json"));
            WritePending(bridge, unlockId + ".json", EventJson(session, unlockSeq, 1, 100, unlockObserved));
            WritePending(bridge, partialId + ".json", EventJson(session, partialSeq, 1, 50, partialObserved));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(1));
            Need(r.Persisted == 0 && r.Ignored == 2 && r.AcksWritten == 0 && r.Error == null, partialSeq + "/" + unlockSeq + ": quiet replay ignored");
            Need(File.ReadAllBytes(store).SequenceEqual(storeBefore) && File.ReadAllBytes(Path.Combine(bridge, "acks", "acks.json")).SequenceEqual(ledgerBefore),
                partialSeq + "/" + unlockSeq + ": quiet replay byte-identical");
            NeedNoTemp(Path.Combine(bridge, "pending"), fixtureName + " quiet pending");
        }
        using (var fx = new ReliabilityFixture(parent, fixtureName + "-seeded")) {
            var catalog = Catalog(Def(1, "Synthetic Order"), Def(2, "Synthetic Seed"));
            string bridge = BridgeOf(fx);
            string store = StorePathOf(fx);
            AchievementApplyResult seeded = AchievementsStore.ApplyEvents(fx.Home, fx.Prefs, catalog, new[] {
                new AchievementEvent { TitleId = AchievementsModel.TitleId, AchievementId = 2, Percent = 25, ObservedAtUtc = partialObserved, Source = AchievementsModel.SourceEngineLocal }
            }, At(0));
            Need(seeded.Persisted && !seeded.Snapshot.SeededQuietImport && seeded.Snapshot.QuietWindowStartedAtUtc == "2026-12-27T20:00:00Z",
                partialSeq + "/" + unlockSeq + ": seeded ordering fixture starts window at T0");
            WritePending(bridge, unlockId + ".json", EventJson(session, unlockSeq, 1, 100, unlockObserved));
            WritePending(bridge, partialId + ".json", EventJson(session, partialSeq, 1, 50, partialObserved));
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(60));
            Need(r.PendingSeen == 2 && r.Persisted == 2 && r.Ignored == 0 && r.Rejected == 0 && r.AcksWritten == 2 && r.Error == null,
                partialSeq + "/" + unlockSeq + ": seeded profile at T0+60 processes partial then unlock");
            AchievementSnapshot snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.Healthy && snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == "2026-12-27T20:00:00Z"
                && snap.Entries.Count == 2 && snap.Entries[1].Percent == 100 && snap.Entries[1].UnlockedAtUtc == unlockObserved
                && snap.Entries[1].LastObservedAtUtc == unlockObserved && snap.Entries[1].Revision == 2 && snap.Entries[2].Percent == 25,
                partialSeq + "/" + unlockSeq + ": seeded post-window ordering records known unlock observed date");
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            Need(acks.Count == 2 && (string)acks[0]["event_id"] == partialId && (string)acks[1]["event_id"] == unlockId,
                partialSeq + "/" + unlockSeq + ": seeded ack order numeric partial then unlock");
            Need((string)acks[0]["status"] == "persisted" && !(bool)acks[0]["unlock"] && acks[0]["unlocked_at_utc"] == null
                && (string)acks[1]["status"] == "persisted" && (bool)acks[1]["unlock"]
                && (string)acks[1]["unlocked_at_utc"] == unlockObserved && (string)acks[1]["unlocked_at_utc"] == (string)acks[1]["observed_at_utc"]
                && CountUnlockAcks(acks) == 1,
                partialSeq + "/" + unlockSeq + ": seeded post-window unlock ack true with observed date; one unlock ack");
            byte[] storeBefore = File.ReadAllBytes(store);
            byte[] ledgerBefore = File.ReadAllBytes(Path.Combine(bridge, "acks", "acks.json"));
            WritePending(bridge, unlockId + ".json", EventJson(session, unlockSeq, 1, 100, unlockObserved));
            WritePending(bridge, partialId + ".json", EventJson(session, partialSeq, 1, 50, partialObserved));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(61));
            Need(r.Persisted == 0 && r.Ignored == 2 && r.AcksWritten == 0 && r.Error == null, partialSeq + "/" + unlockSeq + ": seeded replay ignored");
            Need(File.ReadAllBytes(store).SequenceEqual(storeBefore) && File.ReadAllBytes(Path.Combine(bridge, "acks", "acks.json")).SequenceEqual(ledgerBefore),
                partialSeq + "/" + unlockSeq + ": seeded replay byte-identical");
            Need(CountUnlockAcks(ReadAcks(bridge)) == 1, partialSeq + "/" + unlockSeq + ": seeded replay creates no duplicate unlock ack");
            NeedNoTemp(Path.Combine(bridge, "acks"), fixtureName + " seeded acks");
        }
    }

    static void NumericSequenceOrder(string parent) {
        OrderingCase(parent, "order-small", "ord", 9, 10, "2026-12-27T23:00:00Z", "2026-12-27T23:00:01Z");
        OrderingCase(parent, "order-large", "ord99", 99, 100, "2026-12-27T23:05:00Z", "2026-12-27T23:05:01Z");
    }

    static void WriteBacklogFiles(string bridge, int maxId) {
        for (int seq = 100; seq >= 1; seq--) {
            int achievement = (seq == 99 || seq == 100) ? 1 : seq + 1;
            int percent = seq == 99 ? 50 : (seq == 100 ? 100 : 25);
            WritePending(bridge, "backlog-" + seq.ToString(CultureInfo.InvariantCulture) + ".json",
                EventJson("backlog", seq, achievement, percent, UtcAt(seq - 1)));
        }
    }

    static void BacklogNumericOrder(string parent) {
        using (var fx = new ReliabilityFixture(parent, "backlog-order-quiet")) {
            var defs = new List<AchievementDefinition>();
            defs.Add(Def(1, "Synthetic Backlog Critical"));
            for (int id = 2; id <= 99; id++) defs.Add(Def(id, "Synthetic Backlog " + id.ToString(CultureInfo.InvariantCulture)));
            var catalog = Catalog(defs.ToArray());
            string bridge = BridgeOf(fx);
            string pendingDir = Path.Combine(bridge, "pending");
            WriteBacklogFiles(bridge, 100);
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(0));
            Need(r.PendingSeen == 64 && r.Persisted == 64 && r.Ignored == 0 && r.Rejected == 0 && r.AcksWritten == 64 && r.Error == null,
                "quiet backlog sweep 1 processes the first 64 numeric sequences");
            Need(Directory.GetFiles(pendingDir, "*.json").Length == 36, "quiet backlog leaves 36 latest sequences pending");
            AchievementSnapshot firstSnap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(firstSnap.Healthy && !firstSnap.SeededQuietImport && firstSnap.QuietWindowStartedAtUtc == "2026-12-27T20:00:00Z"
                && firstSnap.Entries.Count == 64 && !firstSnap.Entries.ContainsKey(1),
                "quiet backlog sweep 1 started window and has not seen achievement 1");
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(1));
            Need(r.PendingSeen == 36 && r.Persisted == 36 && r.Ignored == 0 && r.Rejected == 0 && r.AcksWritten == 36 && r.Error == null,
                "quiet backlog sweep 2 processes remaining numeric sequences");
            AchievementSnapshot snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.Healthy && !snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == "2026-12-27T20:00:00Z"
                && snap.Entries.Count == 99 && snap.Entries[1].Percent == 100 && snap.Entries[1].UnlockedAtUtc == null
                && snap.Entries[1].LastObservedAtUtc == UtcAt(99) && snap.Entries[1].Revision == 2,
                "quiet backlog keeps seq99 partial before seq100 100 and stores null date");
            for (int id = 2; id <= 99; id++) {
                AchievementEntry entry = snap.Entries[id];
                Need(entry.Percent == 25 && entry.UnlockedAtUtc == null && entry.Revision == 1, "quiet backlog achievement " + id + " stores partial null date");
            }
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            Need(acks.Count == 100 && CountUnlockAcks(acks) == 0, "quiet backlog writes 100 non-unlock acks");
            for (int i = 0; i < 100; i++) {
                Need((string)acks[i]["event_id"] == "backlog-" + (i + 1).ToString(CultureInfo.InvariantCulture),
                    "quiet backlog ack order numeric ascending at index " + i);
            }
            Dictionary<string, object> partialAck = AckFor(acks, "backlog-99");
            Dictionary<string, object> unlockAck = AckFor(acks, "backlog-100");
            Need(partialAck != null && (string)partialAck["status"] == "persisted" && !(bool)partialAck["unlock"] && partialAck["unlocked_at_utc"] == null
                && unlockAck != null && (string)unlockAck["status"] == "persisted" && !(bool)unlockAck["unlock"] && unlockAck["unlocked_at_utc"] == null,
                "quiet backlog seq99/seq100 acks are persisted unlock false with null dates");
            Need(Directory.GetFiles(pendingDir, "*.json").Length == 0, "quiet backlog pending fully consumed");
            Need(new FileInfo(Path.Combine(bridge, "acks", "acks.json")).Length <= AchievementsBridge.MaxAckLedgerBytes, "quiet backlog ack ledger bounded");
            NeedNoTemp(pendingDir, "quiet backlog pending");
            NeedNoTemp(Path.Combine(bridge, "acks"), "quiet backlog acks");
        }

        using (var fx = new ReliabilityFixture(parent, "backlog-order-seeded")) {
            var defs = new List<AchievementDefinition>();
            for (int id = 1; id <= 100; id++) defs.Add(Def(id, "Synthetic Backlog " + id.ToString(CultureInfo.InvariantCulture)));
            var catalog = Catalog(defs.ToArray());
            string bridge = BridgeOf(fx);
            string pendingDir = Path.Combine(bridge, "pending");
            AchievementApplyResult seed = AchievementsStore.ApplyEvents(fx.Home, fx.Prefs, catalog, new[] {
                new AchievementEvent { TitleId = AchievementsModel.TitleId, AchievementId = 100, Percent = 25, ObservedAtUtc = UtcAt(0), Source = AchievementsModel.SourceEngineLocal }
            }, At(0));
            Need(seed.Persisted && !seed.Snapshot.SeededQuietImport && seed.Snapshot.QuietWindowStartedAtUtc == "2026-12-27T20:00:00Z",
                "seeded backlog fixture starts window at T0");
            WriteBacklogFiles(bridge, 100);
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(60));
            Need(r.PendingSeen == 64 && r.Persisted == 64 && r.Ignored == 0 && r.Rejected == 0 && r.AcksWritten == 64 && r.Error == null,
                "seeded backlog sweep 1 at T0+60 processes first 64 numeric sequences");
            Need(Directory.GetFiles(pendingDir, "*.json").Length == 36, "seeded backlog leaves 36 latest sequences pending");
            AchievementSnapshot firstSnap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(firstSnap.Healthy && firstSnap.SeededQuietImport && firstSnap.QuietWindowStartedAtUtc == "2026-12-27T20:00:00Z"
                && firstSnap.Entries.Count == 65 && !firstSnap.Entries.ContainsKey(1),
                "seeded backlog sweep 1 seeded store and has not seen achievement 1");
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(61));
            Need(r.PendingSeen == 36 && r.Persisted == 36 && r.Ignored == 0 && r.Rejected == 0 && r.AcksWritten == 36 && r.Error == null,
                "seeded backlog sweep 2 processes remaining numeric sequences");
            AchievementSnapshot snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.Healthy && snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == "2026-12-27T20:00:00Z"
                && snap.Entries.Count == 100 && snap.Entries[1].Percent == 100 && snap.Entries[1].UnlockedAtUtc == UtcAt(99)
                && snap.Entries[1].LastObservedAtUtc == UtcAt(99) && snap.Entries[1].Revision == 2,
                "seeded backlog preserves seq99 partial before seq100 unlock with observed date across cap");
            for (int id = 2; id <= 99; id++) {
                AchievementEntry entry = snap.Entries[id];
                Need(entry.Percent == 25 && entry.UnlockedAtUtc == null && entry.Revision == 1, "seeded backlog achievement " + id + " stores partial null date");
            }
            Need(snap.Entries[100].Percent == 25 && snap.Entries[100].UnlockedAtUtc == null && snap.Entries[100].Revision == 1,
                "seeded backlog seed achievement untouched");
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            Need(acks.Count == 100 && CountUnlockAcks(acks) == 1, "seeded backlog writes exactly one unlock ack");
            for (int i = 0; i < 100; i++) {
                Need((string)acks[i]["event_id"] == "backlog-" + (i + 1).ToString(CultureInfo.InvariantCulture),
                    "seeded backlog ack order numeric ascending at index " + i);
            }
            Dictionary<string, object> partialAck = AckFor(acks, "backlog-99");
            Dictionary<string, object> unlockAck = AckFor(acks, "backlog-100");
            Need(partialAck != null && (string)partialAck["status"] == "persisted" && !(bool)partialAck["unlock"] && partialAck["unlocked_at_utc"] == null
                && unlockAck != null && (string)unlockAck["status"] == "persisted" && (bool)unlockAck["unlock"]
                && (string)unlockAck["unlocked_at_utc"] == UtcAt(99) && (string)unlockAck["unlocked_at_utc"] == (string)unlockAck["observed_at_utc"],
                "seeded backlog seq100 ack unlock true with observed date; seq99 ack unlock false");
            Need(Directory.GetFiles(pendingDir, "*.json").Length == 0, "seeded backlog pending fully consumed");
            Need(new FileInfo(Path.Combine(bridge, "acks", "acks.json")).Length <= AchievementsBridge.MaxAckLedgerBytes, "seeded backlog ack ledger bounded");
            NeedNoTemp(pendingDir, "seeded backlog pending");
            NeedNoTemp(Path.Combine(bridge, "acks"), "seeded backlog acks");
        }
    }

    static void HyphenSessionOrder(string parent) {
        using (var fx = new ReliabilityFixture(parent, "hyphen-session-order-quiet")) {
            var catalog = Catalog(Def(1, "Synthetic Hyphen One"), Def(2, "Synthetic Hyphen Two"));
            string bridge = BridgeOf(fx);
            string pending = Path.Combine(bridge, "pending");
            Directory.CreateDirectory(pending);
            string ignoredTemp = Path.Combine(pending, "ignored.tmp-1.json");
            WriteText(ignoredTemp, "{not a pending event");
            string ignoredDot = Path.Combine(pending, ".hidden.json");
            WriteText(ignoredDot, "{not a pending event");
            string ignoredSpace = Path.Combine(pending, "bad name.json");
            WriteText(ignoredSpace, "{not a pending event");
            string ignoredText = Path.Combine(pending, "notes.txt");
            WriteText(ignoredText, "not an event");
            string ignoredHidden = Path.Combine(pending, "HiddenAttr-2.json");
            WriteText(ignoredHidden, "{not a pending event");
            File.SetAttributes(ignoredHidden, FileAttributes.Hidden);
            WritePending(bridge, "session-02-10.json", EventJson("session-02", 10, 2, 100, "2026-12-27T23:10:30Z"));
            WritePending(bridge, "session-01-10.json", EventJson("session-01", 10, 1, 100, "2026-12-27T23:10:10Z"));
            WritePending(bridge, "session-02-9.json", EventJson("session-02", 9, 2, 50, "2026-12-27T23:10:20Z"));
            WritePending(bridge, "session-01-9.json", EventJson("session-01", 9, 1, 50, "2026-12-27T23:10:00Z"));
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(0));
            Need(r.PendingSeen == 4 && r.Persisted == 4 && r.Ignored == 0 && r.Rejected == 0 && r.AcksWritten == 4 && r.Error == null,
                "hyphenated session ids persist in per-session numeric order in quiet sweep");
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            string[] order = new string[acks.Count];
            for (int i = 0; i < acks.Count; i++) order[i] = (string)acks[i]["event_id"];
            Need(order.SequenceEqual(new[] { "session-01-9", "session-01-10", "session-02-9", "session-02-10" }),
                "hyphenated quiet sessions sort by session prefix ordinal then trailing numeric sequence");
            foreach (Dictionary<string, object> ack in acks) {
                Need((string)ack["status"] == "persisted" && !(bool)ack["unlock"] && ack["unlocked_at_utc"] == null,
                    "hyphenated quiet sweep acks all persisted unlock false null: " + (string)ack["event_id"]);
            }
            AchievementSnapshot snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.Healthy && !snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == "2026-12-27T20:00:00Z"
                && snap.Entries.Count == 2 && snap.Entries[1].Percent == 100 && snap.Entries[1].UnlockedAtUtc == null && snap.Entries[1].Revision == 2
                && snap.Entries[2].Percent == 100 && snap.Entries[2].UnlockedAtUtc == null && snap.Entries[2].Revision == 2,
                "hyphenated quiet sessions store partial->100 null dates");
            Need(CountUnlockAcks(acks) == 0, "hyphenated quiet sessions write zero unlock acks");
            Need(File.Exists(ignoredTemp) && File.Exists(ignoredDot) && File.Exists(ignoredSpace) && File.Exists(ignoredText) && File.Exists(ignoredHidden),
                "ignored temp/dot/space/non-json/hidden names remain untouched by numeric ordering");
            File.SetAttributes(ignoredHidden, FileAttributes.Normal);
        }

        using (var fx = new ReliabilityFixture(parent, "hyphen-session-order-seeded")) {
            var catalog = Catalog(Def(1, "Synthetic Hyphen One"), Def(2, "Synthetic Hyphen Two"), Def(3, "Synthetic Hyphen Seed"));
            string bridge = BridgeOf(fx);
            string pending = Path.Combine(bridge, "pending");
            Directory.CreateDirectory(pending);
            AchievementApplyResult seed = AchievementsStore.ApplyEvents(fx.Home, fx.Prefs, catalog, new[] {
                new AchievementEvent { TitleId = AchievementsModel.TitleId, AchievementId = 3, Percent = 25, ObservedAtUtc = "2026-12-27T19:59:00Z", Source = AchievementsModel.SourceEngineLocal }
            }, At(0));
            Need(seed.Persisted && !seed.Snapshot.SeededQuietImport && seed.Snapshot.QuietWindowStartedAtUtc == "2026-12-27T20:00:00Z",
                "hyphen seeded fixture starts window at T0");
            string ignoredTemp = Path.Combine(pending, "ignored.tmp-1.json");
            WriteText(ignoredTemp, "{not a pending event");
            string ignoredHidden = Path.Combine(pending, "HiddenAttr-2.json");
            WriteText(ignoredHidden, "{not a pending event");
            File.SetAttributes(ignoredHidden, FileAttributes.Hidden);
            WritePending(bridge, "session-02-10.json", EventJson("session-02", 10, 2, 100, "2026-12-27T23:10:30Z"));
            WritePending(bridge, "session-01-10.json", EventJson("session-01", 10, 1, 100, "2026-12-27T23:10:10Z"));
            WritePending(bridge, "session-02-9.json", EventJson("session-02", 9, 2, 50, "2026-12-27T23:10:20Z"));
            WritePending(bridge, "session-01-9.json", EventJson("session-01", 9, 1, 50, "2026-12-27T23:10:00Z"));
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(60));
            Need(r.PendingSeen == 4 && r.Persisted == 4 && r.Ignored == 0 && r.Rejected == 0 && r.AcksWritten == 4 && r.Error == null,
                "hyphenated seeded sessions persist at T0+60");
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            string[] order = new string[acks.Count];
            for (int i = 0; i < acks.Count; i++) order[i] = (string)acks[i]["event_id"];
            Need(order.SequenceEqual(new[] { "session-01-9", "session-01-10", "session-02-9", "session-02-10" }),
                "hyphenated seeded sessions sort by session prefix then numeric sequence");
            Need((string)AckFor(acks, "session-01-9")["status"] == "persisted" && !(bool)AckFor(acks, "session-01-9")["unlock"]
                && AckFor(acks, "session-01-9")["unlocked_at_utc"] == null
                && (string)AckFor(acks, "session-01-10")["status"] == "persisted" && (bool)AckFor(acks, "session-01-10")["unlock"]
                && (string)AckFor(acks, "session-01-10")["unlocked_at_utc"] == "2026-12-27T23:10:10Z",
                "seeded session-01 numeric order records known unlock at seq 10");
            Need((string)AckFor(acks, "session-02-9")["status"] == "persisted" && !(bool)AckFor(acks, "session-02-9")["unlock"]
                && AckFor(acks, "session-02-9")["unlocked_at_utc"] == null
                && (string)AckFor(acks, "session-02-10")["status"] == "persisted" && (bool)AckFor(acks, "session-02-10")["unlock"]
                && (string)AckFor(acks, "session-02-10")["unlocked_at_utc"] == "2026-12-27T23:10:30Z",
                "seeded session-02 numeric order records known unlock at seq 10");
            AchievementSnapshot snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.Healthy && snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == "2026-12-27T20:00:00Z"
                && snap.Entries.Count == 3
                && snap.Entries[1].Percent == 100 && snap.Entries[1].UnlockedAtUtc == "2026-12-27T23:10:10Z" && snap.Entries[1].Revision == 2
                && snap.Entries[2].Percent == 100 && snap.Entries[2].UnlockedAtUtc == "2026-12-27T23:10:30Z" && snap.Entries[2].Revision == 2
                && snap.Entries[3].Percent == 25 && snap.Entries[3].UnlockedAtUtc == null,
                "seeded hyphenated sessions keep separate observed unlock dates");
            Need(CountUnlockAcks(acks) == 2, "seeded hyphenated sessions produce exactly one unlock ack each");
            Need(File.Exists(ignoredTemp) && File.Exists(ignoredHidden), "seeded hyphenated ignored names remain untouched");
            File.SetAttributes(ignoredHidden, FileAttributes.Normal);
        }
    }

    static void IgnoredAndReplay(string parent) {
        using (var fx = new ReliabilityFixture(parent, "ignored")) {
            var catalog = CatalogNames("Synthetic One");
            string bridge = BridgeOf(fx);
            string storePath = StorePathOf(fx);
            WritePending(bridge, "sess-1.json", EventJson("sess", 1, 1, 25, "2026-12-27T20:00:00Z"));
            Need(AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(1)).Persisted == 1, "fixture 25 persists");
            byte[] storeBefore = File.ReadAllBytes(storePath);

            WritePending(bridge, "sess-2.json", EventJson("sess", 2, 1, 25, "2026-12-27T20:00:02Z"));
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(3));
            Need(r.PendingSeen == 1 && r.Persisted == 0 && r.Ignored == 1 && r.Rejected == 0 && r.AcksWritten == 1 && r.Error == null, "equal progress is ignored");
            Need(File.ReadAllBytes(storePath).SequenceEqual(storeBefore), "equal progress leaves store file byte-identical");
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            Dictionary<string, object> ack = AckFor(acks, "sess-2");
            Need(ack != null && (string)ack["status"] == "ignored" && !(bool)ack["unlock"] && ack["unlocked_at_utc"] == null && (string)ack["name"] == "Synthetic One",
                "equal progress ack is ignored unlock false");

            WritePending(bridge, "sess-3.json", EventJson("sess", 3, 1, 10, "2026-12-27T20:00:03Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(4));
            Need(r.Persisted == 0 && r.Ignored == 1 && r.AcksWritten == 1 && r.Error == null, "lower progress is ignored");
            Need(File.ReadAllBytes(storePath).SequenceEqual(storeBefore), "lower progress leaves store file byte-identical");

            WritePending(bridge, "sess-4.json", EventJson("sess", 4, 1, 100, "2026-12-27T20:01:00Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(61));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "100 unlocks at T0+60s");
            acks = ReadAcks(bridge);
            ack = AckFor(acks, "sess-4");
            Need(ack != null && (bool)ack["unlock"] && (string)ack["unlocked_at_utc"] == "2026-12-27T20:01:00Z", "first 100 ack unlocks");
            byte[] storeComplete = File.ReadAllBytes(storePath);
            NeedNoTemp(Path.Combine(bridge, "acks"), "ignored acks");

            WritePending(bridge, "sess-5.json", EventJson("sess", 5, 1, 100, "2026-12-27T20:02:00Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(62));
            Need(r.Persisted == 0 && r.Ignored == 1 && r.AcksWritten == 1 && r.Error == null, "second 100 event is ignored");
            Need(File.ReadAllBytes(storePath).SequenceEqual(storeComplete), "second 100 does not rewrite store");
            acks = ReadAcks(bridge);
            ack = AckFor(acks, "sess-5");
            Need(ack != null && !(bool)ack["unlock"] && (string)ack["status"] == "ignored", "second 100 ack has unlock false");
            int unlocks = 0;
            foreach (Dictionary<string, object> item in acks) if ((bool)item["unlock"]) unlocks++;
            Need(unlocks == 1, "exactly one unlock ack exists");

            // Replay the already acknowledged event_id: the first terminal ack wins.
            byte[] ledgerBefore = File.ReadAllBytes(Path.Combine(bridge, "acks", "acks.json"));
            WritePending(bridge, "sess-4.json", EventJson("sess", 4, 1, 100, "2026-12-27T20:01:00Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(63));
            Need(r.PendingSeen == 1 && r.Persisted == 0 && r.Ignored == 1 && r.AcksWritten == 0 && r.Error == null,
                "replay is ignored and preserves first ack without rewriting");
            Need(File.ReadAllBytes(storePath).SequenceEqual(storeComplete), "replay leaves store byte-identical");
            Need(File.ReadAllBytes(Path.Combine(bridge, "acks", "acks.json")).SequenceEqual(ledgerBefore), "replay leaves ack ledger byte-identical");
            acks = ReadAcks(bridge);
            Need(acks.Count == 5 && AckFor(acks, "sess-4") != null && (bool)AckFor(acks, "sess-4")["unlock"],
                "replay preserves the original unlock ack and adds no duplicate");
            int seenFour = 0;
            foreach (Dictionary<string, object> item in acks) if ((string)item["event_id"] == "sess-4") seenFour++;
            Need(seenFour == 1, "replay does not duplicate the event_id ack");
        }
    }

    static void InvalidPending(string parent) {
        using (var fx = new ReliabilityFixture(parent, "invalid")) {
            var catalog = Catalog(Def(1, "Synthetic One"), Def(2, "Synthetic Two"));
            string bridge = BridgeOf(fx);
            string pending = Path.Combine(bridge, "pending");
            string storePath = StorePathOf(fx);
            Directory.CreateDirectory(pending);

            // Files that are not pending events stay untouched and are never acknowledged.
            string ignoredTemp = Path.Combine(pending, "ignored.tmp-1.json");
            WriteText(ignoredTemp, EventJson("ignored", 1, 1, 25, "2026-12-27T20:00:00Z"));
            string ignoredDot = Path.Combine(pending, ".hidden.json");
            WriteText(ignoredDot, EventJson("hidden", 1, 1, 25, "2026-12-27T20:00:00Z"));
            string ignoredText = Path.Combine(pending, "notes.txt");
            WriteText(ignoredText, "not a pending event");
            string ignoredSpace = Path.Combine(pending, "bad name.json");
            WriteText(ignoredSpace, EventJson("space", 1, 1, 25, "2026-12-27T20:00:00Z"));
            string ignoredLong = Path.Combine(pending, new string('a', 65) + ".json");
            WriteText(ignoredLong, EventJson("long", 1, 1, 25, "2026-12-27T20:00:00Z"));
            string ignoredDir = Path.Combine(pending, "Dir-1.json");
            Directory.CreateDirectory(ignoredDir);
            string nested = Path.Combine(pending, "sub", "Nested-1.json");
            WriteText(nested, EventJson("Nested", 1, 1, 25, "2026-12-27T20:00:00Z"));
            string ignoredHidden = Path.Combine(pending, "HiddenAttr-1.json");
            WriteText(ignoredHidden, EventJson("HiddenAttr", 1, 1, 25, "2026-12-27T20:00:00Z"));
            File.SetAttributes(ignoredHidden, FileAttributes.Hidden);

            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(5));
            NeedZero(r, "ignored names and attributes only");
            Need(File.Exists(ignoredTemp) && File.Exists(ignoredDot) && File.Exists(ignoredText) && File.Exists(ignoredSpace)
                && File.Exists(ignoredLong) && Directory.Exists(ignoredDir) && File.Exists(nested) && File.Exists(ignoredHidden),
                "non-json, temp, dot, invalid-name and hidden files/directories are ignored and untouched");
            Need(!Directory.Exists(Path.Combine(bridge, "acks")) && !File.Exists(storePath), "ignored names cause no ack or store side effects");

            var bad = new List<string>();
            WritePending(bridge, "Malformed-1.json", "{not json");
            bad.Add("Malformed-1");
            string validRaw = RawEvent("1", Quote("Dup-1"), Quote("Dup"), Quote(Title), "1", "25", Quote("2026-12-27T20:00:00Z"), "1", Quote("engine_local"), "");
            WritePending(bridge, "Dup-1.json", "{\"schema\":1,\"schema\":1" + validRaw.Substring(validRaw.IndexOf(',')));
            bad.Add("Dup-1");
            WritePending(bridge, "Missing-1.json", "{\"schema\":1,\"event_id\":\"Missing-1\",\"session_id\":\"Missing\",\"title_id\":\"7952987A\",\"achievement_id\":1,\"percent\":25,\"observed_at_utc\":\"2026-12-27T20:00:00Z\",\"sequence\":1}");
            bad.Add("Missing-1");
            WritePending(bridge, "Extra-1.json", RawEvent("1", Quote("Extra-1"), Quote("Extra"), Quote(Title), "1", "25", Quote("2026-12-27T20:00:00Z"), "1", Quote("engine_local"), ",\"extra\":1"));
            bad.Add("Extra-1");
            string big = EventJson("Big", 1, 1, 25, "2026-12-27T20:00:00Z") + new string(' ', 9000);
            WritePending(bridge, "Big-1.json", big);
            bad.Add("Big-1");
            WritePending(bridge, "Mismatch-2.json", EventJson("Mismatch", 1, 1, 25, "2026-12-27T20:00:00Z"));
            bad.Add("Mismatch-2");
            WritePending(bridge, "Unknown-1.json", EventJson("Unknown", 1, 99, 25, "2026-12-27T20:00:00Z"));
            bad.Add("Unknown-1");
            WritePending(bridge, "WrongTitle-1.json", RawEvent("1", Quote("WrongTitle-1"), Quote("WrongTitle"), Quote("0000000000000000"), "1", "25", Quote("2026-12-27T20:00:00Z"), "1", Quote("engine_local"), ""));
            bad.Add("WrongTitle-1");
            WritePending(bridge, "WrongSource-1.json", RawEvent("1", Quote("WrongSource-1"), Quote("WrongSource"), Quote(Title), "1", "25", Quote("2026-12-27T20:00:00Z"), "1", Quote("imported"), ""));
            bad.Add("WrongSource-1");
            WritePending(bridge, "PercentA-1.json", RawEvent("1", Quote("PercentA-1"), Quote("PercentA"), Quote(Title), "1", "101", Quote("2026-12-27T20:00:00Z"), "1", Quote("engine_local"), ""));
            bad.Add("PercentA-1");
            WritePending(bridge, "PercentB-1.json", RawEvent("1", Quote("PercentB-1"), Quote("PercentB"), Quote(Title), "1", "-1", Quote("2026-12-27T20:00:00Z"), "1", Quote("engine_local"), ""));
            bad.Add("PercentB-1");
            WritePending(bridge, "PercentC-1.json", RawEvent("1", Quote("PercentC-1"), Quote("PercentC"), Quote(Title), "1", "\"25\"", Quote("2026-12-27T20:00:00Z"), "1", Quote("engine_local"), ""));
            bad.Add("PercentC-1");
            WritePending(bridge, "PercentD-1.json", RawEvent("1", Quote("PercentD-1"), Quote("PercentD"), Quote(Title), "1", "25.0", Quote("2026-12-27T20:00:00Z"), "1", Quote("engine_local"), ""));
            bad.Add("PercentD-1");
            WritePending(bridge, "PercentE-1.json", RawEvent("1", Quote("PercentE-1"), Quote("PercentE"), Quote(Title), "1", "true", Quote("2026-12-27T20:00:00Z"), "1", Quote("engine_local"), ""));
            bad.Add("PercentE-1");
            WritePending(bridge, "AchA-1.json", RawEvent("1", Quote("AchA-1"), Quote("AchA"), Quote(Title), "0", "25", Quote("2026-12-27T20:00:00Z"), "1", Quote("engine_local"), ""));
            bad.Add("AchA-1");
            WritePending(bridge, "AchB-1.json", RawEvent("1", Quote("AchB-1"), Quote("AchB"), Quote(Title), "2147483648", "25", Quote("2026-12-27T20:00:00Z"), "1", Quote("engine_local"), ""));
            bad.Add("AchB-1");
            WritePending(bridge, "AchC-1.json", RawEvent("1", Quote("AchC-1"), Quote("AchC"), Quote(Title), "\"1\"", "25", Quote("2026-12-27T20:00:00Z"), "1", Quote("engine_local"), ""));
            bad.Add("AchC-1");
            WritePending(bridge, "SeqNeg-1.json", RawEvent("1", Quote("SeqNeg-1"), Quote("SeqNeg"), Quote(Title), "1", "25", Quote("2026-12-27T20:00:00Z"), "-1", Quote("engine_local"), ""));
            bad.Add("SeqNeg-1");
            WritePending(bridge, "SeqFloat-1.json", RawEvent("1", Quote("SeqFloat-1"), Quote("SeqFloat"), Quote(Title), "1", "25", Quote("2026-12-27T20:00:00Z"), "1.0", Quote("engine_local"), ""));
            bad.Add("SeqFloat-1");
            WritePending(bridge, "ZeroPad-01.json", RawEvent("1", Quote("ZeroPad-01"), Quote("ZeroPad"), Quote(Title), "1", "25", Quote("2026-12-27T20:00:00Z"), "1", Quote("engine_local"), ""));
            bad.Add("ZeroPad-01");
            WritePending(bridge, "BadSession-1.json", RawEvent("1", Quote("BadSession-1"), Quote("bad session"), Quote(Title), "1", "25", Quote("2026-12-27T20:00:00Z"), "1", Quote("engine_local"), ""));
            bad.Add("BadSession-1");
            WritePending(bridge, "TimeA-1.json", RawEvent("1", Quote("TimeA-1"), Quote("TimeA"), Quote(Title), "1", "25", Quote("2026-02-30T20:00:00Z"), "1", Quote("engine_local"), ""));
            bad.Add("TimeA-1");
            WritePending(bridge, "TimeB-1.json", RawEvent("1", Quote("TimeB-1"), Quote("TimeB"), Quote(Title), "1", "25", Quote("2026-12-27T20:00:00+00:00"), "1", Quote("engine_local"), ""));
            bad.Add("TimeB-1");
            WritePending(bridge, "TimeC-1.json", RawEvent("1", Quote("TimeC-1"), Quote("TimeC"), Quote(Title), "1", "25", Quote("2026-12-27T20:00:00.000Z"), "1", Quote("engine_local"), ""));
            bad.Add("TimeC-1");
            WritePending(bridge, "TimeD-1.json", RawEvent("1", Quote("TimeD-1"), Quote("TimeD"), Quote(Title), "1", "25", Quote("2025-02-29T20:00:00Z"), "1", Quote("engine_local"), ""));
            bad.Add("TimeD-1");
            WritePending(bridge, "SchemaStr-1.json", RawEvent("\"1\"", Quote("SchemaStr-1"), Quote("SchemaStr"), Quote(Title), "1", "25", Quote("2026-12-27T20:00:00Z"), "1", Quote("engine_local"), ""));
            bad.Add("SchemaStr-1");

            byte[] badUtf8 = new byte[] { (byte)'{', 0xFF, (byte)'}' };
            WritePendingBytes(bridge, "Utf8-1.json", badUtf8);
            bad.Add("Utf8-1");
            WritePendingBytes(bridge, "Array-1.json", new UTF8Encoding(false).GetBytes("[]"));
            bad.Add("Array-1");

            int rejectedCount = bad.Count;
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(5));
            Need(r.PendingSeen == rejectedCount && r.Persisted == 0 && r.Ignored == 0 && r.Rejected == rejectedCount
                && r.AcksWritten == rejectedCount && !r.StoppedForStore && !r.StoppedForAckFailure && r.Error == null,
                "all invalid pending files are rejected and acknowledged");
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            Need(acks.Count == rejectedCount, "one rejected ack per invalid pending file");
            var ackIds = new HashSet<string>(StringComparer.Ordinal);
            foreach (Dictionary<string, object> ack in acks) {
                string eventId = ack["event_id"] as string;
                Need(eventId != null && eventId.Length > 0 && eventId.Length <= 64, "rejected ack event_id is bounded");
                Need(ackIds.Add(eventId), "rejected ack event_id is unique: " + eventId);
                Need((string)ack["status"] == "rejected" && !(bool)ack["unlock"] && ack["unlocked_at_utc"] == null,
                    "rejected ack has rejected status, unlock false and no unlock date: " + eventId);
                Need((string)ack["title_id"] == Title, "rejected ack carries the title id");
            }
            Need(AckFor(acks, "Malformed-1") != null && AckFor(acks, "Mismatch-1") != null && AckFor(acks, "Unknown-1") != null
                && AckFor(acks, "ZeroPad-01") != null, "rejected acks retain safe parsed or stem event ids");
            Need(AckFor(acks, "Unknown-1") != null && IntOf(AckFor(acks, "Unknown-1")["achievement_id"]) == 99
                && (string)AckFor(acks, "Unknown-1")["observed_at_utc"] == "2026-12-27T20:00:00Z",
                "store-refused event keeps its normalized fields in the rejected ack");
            Need(!File.Exists(storePath) && !Directory.Exists(Path.GetDirectoryName(storePath)), "invalid pending files never create or mutate the store");
            Need(File.Exists(ignoredTemp) && File.Exists(ignoredDot) && File.Exists(ignoredText) && File.Exists(ignoredSpace)
                && File.Exists(ignoredLong) && Directory.Exists(ignoredDir) && File.Exists(nested),
                "ignored non-pending files remain untouched after processing invalid candidates");
            foreach (string id in bad) {
                string path = Path.Combine(pending, id + ".json");
                Need(!File.Exists(path), "rejected pending file is deleted: " + id);
            }
            NeedNoTemp(pending, "invalid pending");
            NeedNoTemp(Path.Combine(bridge, "acks"), "invalid acks");

            // Replaying a rejected event preserves its first ack and does not rewrite the ledger.
            byte[] ledgerBefore = File.ReadAllBytes(Path.Combine(bridge, "acks", "acks.json"));
            WritePending(bridge, "Malformed-1.json", "{still not json");
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(6));
            Need(r.Rejected == 1 && r.AcksWritten == 0 && r.Error == null, "rejected replay preserves existing ack");
            Need(File.ReadAllBytes(Path.Combine(bridge, "acks", "acks.json")).SequenceEqual(ledgerBefore), "rejected replay leaves ledger byte-identical");
            File.SetAttributes(ignoredHidden, FileAttributes.Normal);
        }
    }

    static void StoreFailures(string parent) {
        // Newer schema: stop before acking/deleting.
        using (var fx = new ReliabilityFixture(parent, "unhealthy-newer")) {
            var catalog = CatalogNames("Synthetic One");
            string bridge = BridgeOf(fx);
            string pending = Path.Combine(bridge, "pending");
            string target = WritePending(bridge, "Unhealthy-1.json", EventJson("Unhealthy", 1, 1, 25, "2026-12-27T20:00:00Z"));
            byte[] pendingBefore = File.ReadAllBytes(target);
            string store = StorePathOf(fx);
            byte[] future = new UTF8Encoding(false).GetBytes("{\"schema\":2,\"title_id\":\"7952987A\",\"profile_id\":\"default\",\"entries\":{}}");
            WriteBytes(store, future);
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(5));
            Need(r.StoppedForStore && !r.StoppedForAckFailure && r.Persisted == 0 && r.Rejected == 0 && r.AcksWritten == 0 && r.Error != null,
                "newer store schema stops the sweep");
            Need(File.Exists(target) && File.ReadAllBytes(target).SequenceEqual(pendingBefore), "unhealthy store leaves pending untouched");
            Need(!Directory.Exists(Path.Combine(bridge, "acks")), "unhealthy store writes no ack");
            Need(File.ReadAllBytes(store).SequenceEqual(future), "newer store primary is untouched");
        }
        // Corrupt primary without previous: stop, leave pending and corrupt bytes.
        using (var fx = new ReliabilityFixture(parent, "unhealthy-corrupt")) {
            var catalog = CatalogNames("Synthetic One");
            string bridge = BridgeOf(fx);
            string target = WritePending(bridge, "CorruptStore-1.json", EventJson("CorruptStore", 1, 1, 25, "2026-12-27T20:00:00Z"));
            byte[] pendingBefore = File.ReadAllBytes(target);
            string store = StorePathOf(fx);
            byte[] corrupt = new UTF8Encoding(false).GetBytes("not json at all");
            WriteBytes(store, corrupt);
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(5));
            Need(r.StoppedForStore && !r.StoppedForAckFailure && r.Persisted == 0 && r.Rejected == 0 && r.AcksWritten == 0 && r.Error != null,
                "unrecoverable corrupt store stops the sweep");
            Need(File.Exists(target) && File.ReadAllBytes(target).SequenceEqual(pendingBefore), "corrupt store leaves pending untouched");
            Need(!Directory.Exists(Path.Combine(bridge, "acks")), "corrupt store writes no ack");
            Need(File.ReadAllBytes(store).SequenceEqual(corrupt), "corrupt store primary is untouched");
        }
        // Refused store (invalid catalog): stop, leave pending.
        using (var fx = new ReliabilityFixture(parent, "unhealthy-refused")) {
            string bridge = BridgeOf(fx);
            string target = WritePending(bridge, "Refused-1.json", EventJson("Refused", 1, 1, 25, "2026-12-27T20:00:00Z"));
            byte[] pendingBefore = File.ReadAllBytes(target);
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, null, At(5));
            Need(r.StoppedForStore && !r.StoppedForAckFailure && r.Persisted == 0 && r.Rejected == 0 && r.AcksWritten == 0 && r.Error != null,
                "refused store stops the sweep");
            Need(File.Exists(target) && File.ReadAllBytes(target).SequenceEqual(pendingBefore), "refused store leaves pending untouched");
            Need(!Directory.Exists(Path.Combine(bridge, "acks")) && !File.Exists(StorePathOf(fx)), "refused store writes no ack or store file");
        }
        // Transient write failure via AchievementsStore.Step, then retry succeeds once.
        using (var fx = new ReliabilityFixture(parent, "transient")) {
            var catalog = CatalogNames("Synthetic Retry");
            string bridge = BridgeOf(fx);
            string store = StorePathOf(fx);
            string storeFolder = Path.GetDirectoryName(store);
            WritePending(bridge, "Retry-1.json", EventJson("Retry", 1, 1, 25, "2026-12-27T20:00:00Z"));
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(1));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "retry fixture initial write");
            byte[] primaryBefore = File.ReadAllBytes(store);
            byte[] ledgerBefore = File.ReadAllBytes(Path.Combine(bridge, "acks", "acks.json"));
            string target = WritePending(bridge, "Retry-2.json", EventJson("Retry", 2, 1, 50, "2026-12-27T20:01:00Z"));
            byte[] pendingBefore = File.ReadAllBytes(target);
            AchievementsStore.Step = delegate(string name) {
                if (name == "beforePrimaryPublish") throw new IOException("injected bridge write failure");
            };
            try {
                r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(2));
            } finally {
                AchievementsStore.Step = null;
            }
            Need(r.StoppedForStore && !r.StoppedForAckFailure && r.Persisted == 0 && r.Ignored == 0 && r.Rejected == 0 && r.AcksWritten == 0 && r.Error != null,
                "transient store write failure stops without acking");
            Need(File.Exists(target) && File.ReadAllBytes(target).SequenceEqual(pendingBefore), "write failure leaves pending untouched");
            Need(File.ReadAllBytes(store).SequenceEqual(primaryBefore), "write failure leaves store primary byte-identical");
            Need(File.ReadAllBytes(Path.Combine(bridge, "acks", "acks.json")).SequenceEqual(ledgerBefore), "write failure leaves ack ledger byte-identical");
            NeedNoTemp(storeFolder, "write failure store");
            NeedNoTemp(Path.Combine(bridge, "acks"), "write failure acks");
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(3));
            Need(r.PendingSeen == 1 && r.Persisted == 1 && r.AcksWritten == 1 && !r.StoppedForStore && r.Error == null, "retry after write failure succeeds once");
            Need(!File.Exists(target), "retry removes pending after persistence");
            AchievementSnapshot snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.Healthy && snap.Entries[1].Percent == 50 && snap.Entries[1].Revision == 2, "retry persists the next monotonic progress");
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            Need(acks.Count == 2 && AckFor(acks, "Retry-2") != null && (string)AckFor(acks, "Retry-2")["status"] == "persisted"
                && !(bool)AckFor(acks, "Retry-2")["unlock"], "retry writes one ack for the retried event");
            NeedNoTemp(storeFolder, "retry store");
        }
        // Failure on the first write creates no store; retry succeeds once.
        using (var fx = new ReliabilityFixture(parent, "transient-first")) {
            var catalog = CatalogNames("Synthetic First Retry");
            string bridge = BridgeOf(fx);
            string store = StorePathOf(fx);
            string target = WritePending(bridge, "First-1.json", EventJson("First", 1, 1, 100, "2026-12-27T20:00:00Z"));
            byte[] pendingBefore = File.ReadAllBytes(target);
            AchievementsStore.Step = delegate(string name) {
                if (name == "beforeTempWrite") throw new IOException("injected first bridge write failure");
            };
            AchievementBridgePumpResult r;
            try {
                r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(1));
            } finally {
                AchievementsStore.Step = null;
            }
            Need(r.StoppedForStore && r.Error != null && r.Persisted == 0 && r.AcksWritten == 0, "first write failure stops without acking");
            Need(File.Exists(target) && File.ReadAllBytes(target).SequenceEqual(pendingBefore), "first write failure keeps pending");
            Need(!File.Exists(store) && !Directory.Exists(Path.GetDirectoryName(store)), "first write failure creates no store or folder");
            Need(!Directory.Exists(Path.Combine(bridge, "acks")), "first write failure writes no ack");
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(2));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null && !File.Exists(target), "first write retry succeeds once");
            List<Dictionary<string, object>> firstAcks = ReadAcks(bridge);
            Need(firstAcks.Count == 1 && (string)firstAcks[0]["status"] == "persisted" && !(bool)firstAcks[0]["unlock"]
                && firstAcks[0]["unlocked_at_utc"] == null && (string)firstAcks[0]["observed_at_utc"] == "2026-12-27T20:00:00Z",
                "first write retry records first-seen 100 as persisted with unlock false and null date");
            AchievementSnapshot firstSnap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(firstSnap.Entries[1].Percent == 100 && firstSnap.Entries[1].UnlockedAtUtc == null
                && firstSnap.Entries[1].LastObservedAtUtc == "2026-12-27T20:00:00Z" && firstSnap.Entries[1].Revision == 1,
                "first write retry stores first-seen 100 with unknown unlock date");
        }
        // Ack write failure leaves pending; retry yields ignored ack and preserves store.
        using (var fx = new ReliabilityFixture(parent, "ack-failure")) {
            var catalog = CatalogNames("Synthetic Ack");
            string bridge = BridgeOf(fx);
            Directory.CreateDirectory(bridge);
            string blocker = Path.Combine(bridge, "acks");
            File.WriteAllText(blocker, "not a directory");
            string target = WritePending(bridge, "AckFail-1.json", EventJson("AckFail", 1, 1, 25, "2026-12-27T20:00:00Z"));
            byte[] pendingBefore = File.ReadAllBytes(target);
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(1));
            Need(r.StoppedForAckFailure && !r.StoppedForStore && r.Persisted == 1 && r.AcksWritten == 0 && r.Error != null, "ack write failure stops after store persistence");
            Need(File.Exists(target) && File.ReadAllBytes(target).SequenceEqual(pendingBefore), "ack write failure leaves pending untouched");
            AchievementSnapshot snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.Healthy && snap.Entries[1].Percent == 25 && snap.Entries[1].Revision == 1, "ack write failure keeps the persisted store");
            File.Delete(blocker);
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(2));
            Need(!r.StoppedForAckFailure && r.Ignored == 1 && r.Persisted == 0 && r.AcksWritten == 1 && r.Error == null && !File.Exists(target), "retry after ack failure deletes pending and writes ignored ack");
            snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.Entries[1].Percent == 25 && snap.Entries[1].Revision == 1, "ack failure retry leaves store monotonic");
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            Need(acks.Count == 1 && (string)acks[0]["status"] == "ignored" && !(bool)acks[0]["unlock"], "ack failure retry writes ignored ack");
        }
    }

    static void AckLedgerCases(string parent) {
        // Corrupt small ledger is quarantined and replaced fresh; oversized corrupt ledger is bounded.
        using (var fx = new ReliabilityFixture(parent, "ack-corrupt")) {
            var catalog = CatalogNames("Synthetic Ledger");
            string bridge = BridgeOf(fx);
            string acksDir = Path.Combine(bridge, "acks");
            string acksPath = Path.Combine(acksDir, "acks.json");
            byte[] corrupt = new UTF8Encoding(false).GetBytes("{not json ledger");
            WriteBytes(acksPath, corrupt);
            WritePending(bridge, "Corrupt-1.json", EventJson("Corrupt", 1, 1, 25, "2026-12-27T20:00:00Z"));
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(1));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && !r.StoppedForAckFailure && r.Error == null, "corrupt ledger recovers and writes fresh ack");
            string[] quarantined = Directory.GetFiles(acksDir, "acks.corrupt-*.json");
            Need(quarantined.Length == 1 && File.ReadAllBytes(quarantined[0]).SequenceEqual(corrupt), "corrupt small ledger is preserved in a quarantine copy");
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            Need(acks.Count == 1 && (string)acks[0]["event_id"] == "Corrupt-1" && (string)acks[0]["status"] == "persisted", "fresh ledger trusts only the newly written ack");
            NeedNoTemp(acksDir, "corrupt acks");

            byte[] big = new byte[AchievementsBridge.MaxAckLedgerBytes + 4096];
            for (int i = 0; i < big.Length; i++) big[i] = (byte)'{';
            File.WriteAllBytes(acksPath, big);
            WritePending(bridge, "Corrupt-2.json", EventJson("Corrupt", 2, 1, 50, "2026-12-27T20:01:00Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(2));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && !r.StoppedForAckFailure && r.Error == null, "oversized corrupt ledger recovers");
            quarantined = Directory.GetFiles(acksDir, "acks.corrupt-*.json");
            Need(quarantined.Length == 2, "oversized corrupt ledger leaves a second quarantine copy");
            bool boundedSeen = false;
            foreach (string q in quarantined) {
                byte[] bytes = File.ReadAllBytes(q);
                Need(bytes.Length <= AchievementsBridge.MaxAckLedgerBytes, "quarantine copy is bounded to 256 KiB");
                if (bytes.Length == AchievementsBridge.MaxAckLedgerBytes) {
                    boundedSeen = true;
                    for (int i = 0; i < bytes.Length; i++) Need(bytes[i] == big[i], "bounded quarantine copy is a prefix of the corrupt ledger");
                }
            }
            Need(boundedSeen, "oversized quarantine copy is trimmed to 256 KiB");
            acks = ReadAcks(bridge);
            Need(acks.Count == 1 && (string)acks[0]["event_id"] == "Corrupt-2", "fresh oversized-recovery ledger holds only the new ack");
            Need(File.ReadAllBytes(acksPath).Length <= AchievementsBridge.MaxAckLedgerBytes, "fresh ack ledger is bounded");
            NeedNoTemp(acksDir, "oversized acks");
        }
        // 256-entry ledger trims oldest when appending; first ack per event_id never duplicates.
        using (var fx = new ReliabilityFixture(parent, "ack-trim")) {
            var catalog = CatalogNames("Synthetic Trim");
            string bridge = BridgeOf(fx);
            string acksPath = Path.Combine(bridge, "acks", "acks.json");
            WriteText(acksPath, ExistingLedgerJson(256));
            WritePending(bridge, "new-1.json", EventJson("new", 1, 1, 25, "2026-12-27T20:00:00Z"));
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(1));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && !r.StoppedForAckFailure && r.Error == null, "new ack appends to a full ledger");
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            Need(acks.Count == 256, "ack ledger trims to 256 entries");
            Need((string)acks[0]["event_id"] == "old-2" && (string)acks[255]["event_id"] == "new-1", "oldest ack is dropped and newest is appended");
            Need(AckFor(acks, "old-1") == null && AckFor(acks, "old-256") != null && AckFor(acks, "new-1") != null, "trim keeps the newest 255 old entries plus the new ack");
            var ids = new HashSet<string>(StringComparer.Ordinal);
            foreach (Dictionary<string, object> entry in acks) {
                string id = entry["event_id"] as string;
                Need(id != null && ids.Add(id), "trimmed ledger keeps unique event ids");
            }
            Need(new FileInfo(acksPath).Length <= AchievementsBridge.MaxAckLedgerBytes, "trimmed ledger stays within 256 KiB");
            NeedNoTemp(Path.Combine(bridge, "acks"), "trim acks");
        }
        // A 257-entry ledger on disk is corrupt; quarantine it and start fresh bounded.
        using (var fx = new ReliabilityFixture(parent, "ack-257")) {
            var catalog = CatalogNames("Synthetic Over");
            string bridge = BridgeOf(fx);
            string acksDir = Path.Combine(bridge, "acks");
            string acksPath = Path.Combine(acksDir, "acks.json");
            byte[] over = new UTF8Encoding(false).GetBytes(ExistingLedgerJson(257));
            WriteBytes(acksPath, over);
            WritePending(bridge, "over-1.json", EventJson("over", 1, 1, 25, "2026-12-27T20:00:00Z"));
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(1));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && !r.StoppedForAckFailure && r.Error == null, "257-entry ledger is treated as corrupt");
            string[] quarantined = Directory.GetFiles(acksDir, "acks.corrupt-*.json");
            Need(quarantined.Length == 1 && File.ReadAllBytes(quarantined[0]).SequenceEqual(over), "257-entry ledger is quarantined");
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            Need(acks.Count == 1 && (string)acks[0]["event_id"] == "over-1", "257-entry ledger is replaced fresh");
        }
    }

    static void SweepCap(string parent) {
        using (var fx = new ReliabilityFixture(parent, "sweep-cap")) {
            var catalog = CatalogNames("Synthetic Sweep");
            string bridge = BridgeOf(fx);
            for (int i = 1; i <= 70; i++) {
                WritePending(bridge, "sweep-" + i.ToString(CultureInfo.InvariantCulture) + ".json",
                    EventJson("sweep", i, 1, 25, "2026-12-27T20:00:00Z"));
            }
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(1));
            Need(r.PendingSeen == 64 && r.Persisted + r.Ignored + r.Rejected == 64 && r.Persisted == 1 && r.Ignored == 63 && r.Rejected == 0
                && r.AcksWritten == 64 && !r.StoppedForStore && !r.StoppedForAckFailure && r.Error == null, "one sweep processes at most 64 pending files");
            string pendingDir = Path.Combine(bridge, "pending");
            Need(Directory.GetFiles(pendingDir, "*.json").Length == 6, "six pending files remain after capped sweep");
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            Need(acks.Count == 64, "64 acks written by capped sweep");
            byte[] storeAfterFirst = File.ReadAllBytes(StorePathOf(fx));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(2));
            Need(r.PendingSeen == 6 && r.Persisted == 0 && r.Ignored == 6 && r.Rejected == 0 && r.AcksWritten == 6 && r.Error == null,
                "second sweep processes remaining six pending files");
            Need(Directory.GetFiles(pendingDir, "*.json").Length == 0, "all pending files consumed after second sweep");
            acks = ReadAcks(bridge);
            Need(acks.Count == 70, "all 70 events have exactly one ack");
            var ids = new HashSet<string>(StringComparer.Ordinal);
            foreach (Dictionary<string, object> ack in acks) {
                string id = ack["event_id"] as string;
                Need(id != null && ids.Add(id) && !(bool)ack["unlock"], "sweep acks are unique and non-unlocking");
            }
            AchievementSnapshot snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.Healthy && snap.Entries.Count == 1 && snap.Entries[1].Percent == 25 && snap.Entries[1].Revision == 1, "sweep store is monotonic with one entry");
            Need(File.ReadAllBytes(StorePathOf(fx)).SequenceEqual(storeAfterFirst), "second sweep ignored events do not rewrite store");
            Need(new FileInfo(Path.Combine(bridge, "acks", "acks.json")).Length <= AchievementsBridge.MaxAckLedgerBytes, "sweep ack ledger is bounded");
            NeedNoTemp(pendingDir, "sweep pending");
            NeedNoTemp(Path.Combine(bridge, "acks"), "sweep acks");
        }
    }

    static void CatalogNameBounds(string parent) {
        using (var fx = new ReliabilityFixture(parent, "names")) {
            string longName = new string('B', AchievementsBridge.MaxNameChars + 1);
            string exact = new string('C', AchievementsBridge.MaxNameChars);
            var catalog = Catalog(Def(1, "  Synthetic Trimmed  "), Def(2, longName), Def(3, "Bad\tName"), Def(4, "   "), Def(5, exact));
            string bridge = BridgeOf(fx);
            for (int i = 1; i <= 5; i++) {
                string observed = i == 1 ? "2024-02-29T20:00:00Z" : "2026-12-27T20:00:00Z";
                WritePending(bridge, "names-" + i.ToString(CultureInfo.InvariantCulture) + ".json",
                    EventJson("names", i, i, 25, observed));
            }
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(5));
            Need(r.PendingSeen == 5 && r.Persisted == 5 && r.AcksWritten == 5 && r.Error == null, "name bounds fixture persists");
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            Need(acks.Count == 5, "name bounds fixture has five acks");
            Need((string)AckFor(acks, "names-1")["name"] == "Synthetic Trimmed", "catalog name is trimmed");
            Need(AckFor(acks, "names-2")["name"] == null, "catalog name over 160 chars is null");
            Need(AckFor(acks, "names-3")["name"] == null, "catalog name with control char is null");
            Need(AckFor(acks, "names-4")["name"] == null, "blank catalog name is null");
            Need((string)AckFor(acks, "names-5")["name"] == exact, "catalog name at 160 chars is kept");
            Need((string)AckFor(acks, "names-1")["observed_at_utc"] == "2024-02-29T20:00:00Z", "valid leap-day canonical UTC is accepted");
            AchievementSnapshot snap = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(snap.Healthy && snap.Entries.Count == 5, "name bounds store has only the five synthetic entries");
        }
    }

    static void Profiles(string parent) {
        using (var fx = new ReliabilityFixture(parent, "profiles")) {
            var catalog = CatalogNames("Synthetic Profile");
            var one = PlayerProfiles.Create(fx.Prefs, fx.Home, "Synthetic One", PlayerProfiles.Player, null, null, At(0));
            var two = PlayerProfiles.Create(fx.Prefs, fx.Home, "Synthetic Two", PlayerProfiles.Player, null, null, At(0));
            Need(one != null && two != null && one.id != two.id && !String.Equals(one.folder, two.folder, StringComparison.OrdinalIgnoreCase), "two synthetic profiles exist");

            fx.Prefs.profile = one.id;
            string bridgeOne = BridgeOf(fx);
            string storeOne = StorePathOf(fx);
            Need(String.Equals(bridgeOne, Path.GetFullPath(Path.Combine(PlayerProfiles.DataIn(one), "achievements-bridge")), StringComparison.OrdinalIgnoreCase), "profile one bridge is under profile one data");
            Need(String.Equals(storeOne, Path.Combine(one.folder, "achievements", "achievements.json"), StringComparison.OrdinalIgnoreCase), "profile one store is in profile one folder");
            WritePending(bridgeOne, "one-1.json", EventJson("one", 1, 1, 25, "2026-12-27T20:00:00Z"));
            AchievementBridgePumpResult r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(1));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "profile one event persists");
            Need(AchievementsStore.Load(fx.Home, fx.Prefs, catalog).ProfileId == one.id && AchievementsStore.Load(fx.Home, fx.Prefs, catalog).Entries[1].Percent == 25, "profile one store records profile id and progress");

            // Pending in the inactive profile stays untouched when the active profile changes.
            string oneExtra = WritePending(bridgeOne, "one-2.json", EventJson("one", 2, 1, 30, "2026-12-27T20:02:00Z"));
            fx.Prefs.profile = two.id;
            string bridgeTwo = BridgeOf(fx);
            string storeTwo = StorePathOf(fx);
            Need(String.Equals(bridgeTwo, Path.GetFullPath(Path.Combine(PlayerProfiles.DataIn(two), "achievements-bridge")), StringComparison.OrdinalIgnoreCase), "profile two has its own bridge");
            Need(String.Equals(storeTwo, Path.Combine(two.folder, "achievements", "achievements.json"), StringComparison.OrdinalIgnoreCase), "profile two has its own store");
            Need(!Directory.Exists(bridgeTwo) && !File.Exists(storeTwo) && !File.Exists(Path.Combine(fx.Home, "achievements", "achievements.json")), "profile one writes do not create profile two or default files");
            WritePending(bridgeTwo, "two-1.json", EventJson("two", 1, 1, 50, "2026-12-27T20:03:00Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(4));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "profile two event persists");
            Need(File.Exists(oneExtra), "inactive profile pending is untouched");
            Need(AchievementsStore.Load(fx.Home, fx.Prefs, catalog).ProfileId == two.id && AchievementsStore.Load(fx.Home, fx.Prefs, catalog).Entries[1].Percent == 50, "profile two store is independent");
            fx.Prefs.profile = one.id;
            AchievementSnapshot loadOne = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(loadOne.ProfileId == one.id && loadOne.Entries[1].Percent == 25, "profile one store remains at 25");
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(5));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null && !File.Exists(oneExtra), "switching back to profile one processes its pending");
            Need(AchievementsStore.Load(fx.Home, fx.Prefs, catalog).Entries[1].Percent == 30, "profile one advances after switching back");
            fx.Prefs.profile = two.id;
            Need(AchievementsStore.Load(fx.Home, fx.Prefs, catalog).Entries[1].Percent == 50, "profile two store is unchanged by profile one");
            Need(ReadAcks(bridgeOne).Count == 2 && ReadAcks(bridgeTwo).Count == 1, "per-profile ack ledgers are isolated");

            // Default profile bridge follows prefs.ActiveData (data), store follows home.
            fx.Prefs.profile = null;
            string bridgeDefault = BridgeOf(fx);
            string storeDefault = StorePathOf(fx);
            Need(String.Equals(bridgeDefault, Path.GetFullPath(Path.Combine(fx.Data, "achievements-bridge")), StringComparison.OrdinalIgnoreCase), "default bridge is under ActiveData");
            Need(String.Equals(storeDefault, Path.Combine(fx.Home, "achievements", "achievements.json"), StringComparison.OrdinalIgnoreCase), "default store is home\\achievements\\achievements.json");
            WritePending(bridgeDefault, "default-1.json", EventJson("default", 1, 1, 10, "2026-12-27T20:00:00Z"));
            r = AchievementsBridge.Pump(fx.Home, fx.Prefs, catalog, At(1));
            Need(r.Persisted == 1 && r.AcksWritten == 1 && r.Error == null, "default profile event persists");
            AchievementSnapshot loadDefault = AchievementsStore.Load(fx.Home, fx.Prefs, catalog);
            Need(loadDefault.ProfileId == "default" && loadDefault.Entries[1].Percent == 10, "default profile store uses home path and default profile id");
            Need(ReadAcks(bridgeDefault).Count == 1 && ReadAcks(bridgeOne).Count == 2 && ReadAcks(bridgeTwo).Count == 1, "default, profile one and profile two ack ledgers are isolated");
            fx.Prefs.profile = one.id;
            Need(AchievementsStore.Load(fx.Home, fx.Prefs, catalog).Entries[1].Percent == 30, "profile one store is unchanged by default write");
            fx.Prefs.profile = two.id;
            Need(AchievementsStore.Load(fx.Home, fx.Prefs, catalog).Entries[1].Percent == 50, "profile two store is unchanged by default write");
            fx.Prefs.profile = null;
            Need(AchievementsStore.Load(fx.Home, fx.Prefs, catalog).Entries[1].Percent == 10, "default store remains separate");
        }
    }

    static void WaitFor(Func<bool> until, int milliseconds, string what) {
        var clock = System.Diagnostics.Stopwatch.StartNew();
        while (true) {
            if (until()) return;
            if (clock.ElapsedMilliseconds >= milliseconds) throw new InvalidOperationException("achievementsBridge: timed out waiting for " + what);
            Thread.Sleep(10);
        }
    }

    static void WatcherCases(string parent) {
        var real = AchievementsCatalogProvider.Create();
        string nameOne = null;
        foreach (AchievementDefinition def in real.Achievements) if (def != null && def.Id == 1) nameOne = def.Name;
        Need(!String.IsNullOrEmpty(nameOne), "verified catalog carries achievement 1");

        // Watcher rejects corrupt input without dying, then processes valid work; Dispose stops promptly.
        using (var fx = new ReliabilityFixture(parent, "watch")) {
            string bridge = BridgeOf(fx);
            string badPath = WritePending(bridge, "watchbad-1.json", "{malformed");
            var clock = System.Diagnostics.Stopwatch.StartNew();
            IDisposable watcher = AchievementsBridge.Watch(fx.Home, fx.Prefs, TimeSpan.FromMilliseconds(25));
            long startMs = clock.ElapsedMilliseconds;
            Need(startMs < 2000, "Watch returns without blocking the caller");
            try {
                WaitFor(delegate { return !File.Exists(badPath); }, 5000, "watcher reject malformed pending");
                List<Dictionary<string, object>> acks = ReadAcks(bridge);
                Need(acks.Count == 1 && (string)acks[0]["event_id"] == "watchbad-1" && (string)acks[0]["status"] == "rejected" && !(bool)acks[0]["unlock"], "watcher acknowledged malformed input as rejected");
                Need(!File.Exists(StorePathOf(fx)), "malformed input does not create the store");
                string goodPath = WritePending(bridge, "watch-1.json", EventJson("watch", 1, 1, 25, "2026-12-27T20:00:00Z"));
                WaitFor(delegate {
                    AchievementSnapshot snap = AchievementsStore.Load(fx.Home, fx.Prefs, real);
                    return snap.Healthy && snap.Entries.ContainsKey(1) && snap.Entries[1].Percent == 25 && !File.Exists(goodPath);
                }, 5000, "watcher persists valid pending");
                acks = ReadAcks(bridge);
                Dictionary<string, object> ack = AckFor(acks, "watch-1");
                Need(ack != null && (string)ack["status"] == "persisted" && !(bool)ack["unlock"] && (string)ack["name"] == nameOne, "watcher ack uses the verified catalog name");
            } finally {
                clock = System.Diagnostics.Stopwatch.StartNew();
                watcher.Dispose();
                long stopMs = clock.ElapsedMilliseconds;
                Need(stopMs < 2000, "watcher stops promptly on Dispose (" + stopMs + " ms)");
                watcher.Dispose();
            }
            string afterPath = WritePending(bridge, "watch-2.json", EventJson("watch", 2, 1, 50, "2026-12-27T20:01:00Z"));
            Thread.Sleep(250);
            Need(File.Exists(afterPath), "disposed watcher does not process new pending files");
            AchievementSnapshot finalSnap = AchievementsStore.Load(fx.Home, fx.Prefs, real);
            Need(finalSnap.Entries[1].Percent == 25, "disposed watcher leaves store unchanged");
        }

        // Long interval: Dispose wakes the wait and returns promptly.
        using (var fx = new ReliabilityFixture(parent, "watch-stop")) {
            IDisposable watcher = AchievementsBridge.Watch(fx.Home, fx.Prefs, TimeSpan.FromSeconds(10));
            Thread.Sleep(50);
            var clock = System.Diagnostics.Stopwatch.StartNew();
            watcher.Dispose();
            long stopMs = clock.ElapsedMilliseconds;
            Need(stopMs < 1500, "long-interval watcher stops promptly on Dispose (" + stopMs + " ms)");
        }

        // Watcher resolves the active profile dynamically each sweep.
        using (var fx = new ReliabilityFixture(parent, "watch-profiles")) {
            var one = PlayerProfiles.Create(fx.Prefs, fx.Home, "Synthetic Watch One", PlayerProfiles.Player, null, null, At(0));
            var two = PlayerProfiles.Create(fx.Prefs, fx.Home, "Synthetic Watch Two", PlayerProfiles.Player, null, null, At(0));
            Need(one != null && two != null && one.id != two.id, "watcher profile fixture profiles exist");
            fx.Prefs.profile = one.id;
            string bridgeOne = BridgeOf(fx);
            string bridgeTwo = Path.GetFullPath(Path.Combine(PlayerProfiles.DataIn(two), "achievements-bridge"));
            IDisposable watcher = AchievementsBridge.Watch(fx.Home, fx.Prefs, TimeSpan.FromMilliseconds(20));
            try {
                WritePending(bridgeOne, "wp-1.json", EventJson("wp", 1, 1, 25, "2026-12-27T20:00:00Z"));
                WaitFor(delegate { return ReadAcksSafe(bridgeOne) == 1; }, 5000, "watcher profile one");
                Need(AchievementsStore.Load(fx.Home, fx.Prefs, real).ProfileId == one.id && AchievementsStore.Load(fx.Home, fx.Prefs, real).Entries[1].Percent == 25, "watcher persists profile one");
                fx.Prefs.profile = two.id;
                WritePending(bridgeTwo, "wp-2.json", EventJson("wp", 2, 1, 50, "2026-12-27T20:01:00Z"));
                WaitFor(delegate { return ReadAcksSafe(bridgeTwo) == 1; }, 5000, "watcher profile two");
                AchievementSnapshot snapTwo = AchievementsStore.Load(fx.Home, fx.Prefs, real);
                Need(snapTwo.ProfileId == two.id && snapTwo.Entries[1].Percent == 50, "watcher switched to profile two");
                fx.Prefs.profile = one.id;
                AchievementSnapshot snapOne = AchievementsStore.Load(fx.Home, fx.Prefs, real);
                Need(snapOne.ProfileId == one.id && snapOne.Entries[1].Percent == 25, "watcher profile one isolated from profile two");
            } finally {
                watcher.Dispose();
            }
        }

        // Watcher + concurrent manual pumps + concurrent Load snapshots stay serialized and valid.
        using (var fx = new ReliabilityFixture(parent, "concurrent")) {
            string bridge = BridgeOf(fx);
            for (int i = 1; i <= 60; i++) {
                WritePending(bridge, "conc-" + i.ToString(CultureInfo.InvariantCulture) + ".json",
                    EventJson("conc", i, 1, i, UtcAt(i - 1)));
            }
            IDisposable watcher = AchievementsBridge.Watch(fx.Home, fx.Prefs, TimeSpan.FromMilliseconds(10));
            Exception workerError = null;
            Exception readerError = null;
            int snapshots = 0;
            int badSnapshots = 0;
            int done = 0;
            var workers = new List<Thread>();
            for (int w = 0; w < 2; w++) {
                var worker = new Thread(delegate() {
                    try {
                        for (int n = 0; n < 20; n++) AchievementsBridge.Pump(fx.Home, fx.Prefs, real, At(5));
                    } catch (Exception e) {
                        workerError = e;
                    } finally {
                        Interlocked.Increment(ref done);
                    }
                });
                worker.IsBackground = true;
                worker.Start();
                workers.Add(worker);
            }
            var reader = new Thread(delegate() {
                try {
                    while (Volatile.Read(ref done) < 2 || Directory.Exists(Path.Combine(bridge, "pending")) && Directory.GetFiles(Path.Combine(bridge, "pending"), "*.json").Length > 0) {
                        AchievementSnapshot snap = AchievementsStore.Load(fx.Home, fx.Prefs, real);
                        snapshots++;
                        if (snap == null || !snap.Healthy || snap.TitleId != Title || snap.ProfileId != "default"
                            || (snap.Status != AchievementStoreStatus.Missing && snap.Status != AchievementStoreStatus.Ok && snap.Status != AchievementStoreStatus.Recovered)
                            || snap.Entries.Count > 1) badSnapshots++;
                        AchievementEntry entry;
                        if (snap != null && snap.Entries.TryGetValue(1, out entry)) {
                            if (entry.Percent < 0 || entry.Percent > 60 || entry.UnlockedAtUtc != null) badSnapshots++;
                        }
                        Thread.Sleep(1);
                    }
                } catch (Exception e) {
                    readerError = e;
                }
            });
            reader.IsBackground = true;
            reader.Start();
            foreach (Thread worker in workers) worker.Join(15000);
            WaitFor(delegate { return Directory.GetFiles(Path.Combine(bridge, "pending"), "*.json").Length == 0; }, 5000, "concurrent pending drained");
            reader.Join(5000);
            watcher.Dispose();
            Need(workerError == null, "concurrent pumps raise no exception: " + (workerError == null ? "" : workerError.Message));
            Need(readerError == null, "concurrent Load raises no exception: " + (readerError == null ? "" : readerError.Message));
            Need(badSnapshots == 0, "concurrent Load snapshots stay valid and healthy (" + badSnapshots + " bad of " + snapshots + ")");
            Need(snapshots > 0, "concurrent reader observed snapshots");
            AchievementSnapshot final = AchievementsStore.Load(fx.Home, fx.Prefs, real);
            Need(final.Healthy && final.Entries.Count == 1 && final.Entries[1].Percent == 60 && final.Entries[1].UnlockedAtUtc == null, "concurrent fixture ends at monotonic 60 percent");
            List<Dictionary<string, object>> acks = ReadAcks(bridge);
            Need(acks.Count == 60, "concurrent fixture has one ack per event");
            var ids = new HashSet<string>(StringComparer.Ordinal);
            foreach (Dictionary<string, object> ack in acks) {
                string id = ack["event_id"] as string;
                Need(id != null && ids.Add(id) && !(bool)ack["unlock"], "concurrent ack ledger has unique non-unlocking acks");
            }
            NeedNoTemp(Path.Combine(bridge, "pending"), "concurrent pending");
            NeedNoTemp(Path.Combine(bridge, "acks"), "concurrent acks");
            NeedNoTemp(Path.GetDirectoryName(StorePathOf(fx)), "concurrent store");
        }
    }

    static int ReadAcksSafe(string bridge) {
        try {
            if (!File.Exists(Path.Combine(bridge, "acks", "acks.json"))) return 0;
            return ReadAcks(bridge).Count;
        } catch (Exception) {
            return 0;
        }
    }
}
}
