// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;

namespace Coroq {
internal static class AchievementsStoreChecks {
    const string Title = AchievementsModel.TitleId;
    static int cases;

    static void Need(bool ok,string what) {
        if (!ok) throw new InvalidOperationException("achievementsStore: " + what);
    }

    static DateTime At(int second) {
        return new DateTime(2026,12,26,20,0,0,DateTimeKind.Utc).AddSeconds(second);
    }

    static AchievementCatalog Catalog(params int[] ids) {
        var catalog = new AchievementCatalog();
        foreach (int id in ids) catalog.Achievements.Add(new AchievementDefinition {
            Id = id,
            Name = "Synthetic " + id.ToString(CultureInfo.InvariantCulture),
            Description = "Synthetic fixture only",
            Target = 100,
            Hidden = false,
            Category = "test",
            SourceRef = "test"
        });
        return catalog;
    }

    static AchievementEvent Ev(int id,int percent,string observed = null,string title = null,string source = null,long? sequence = null) {
        return new AchievementEvent {
            TitleId = title ?? Title,
            AchievementId = id,
            Percent = percent,
            ObservedAtUtc = observed,
            Sequence = sequence,
            Source = source ?? AchievementsModel.SourceEngineLocal
        };
    }

    static ReliabilityFixture Fixture(string parent,string name) {
        return new ReliabilityFixture(parent,name + "-" + (++cases).ToString(CultureInfo.InvariantCulture));
    }

    static string Raw(string home,Preferences prefs) {
        return AchievementsStore.PathFor(home,prefs);
    }

    static void WriteRaw(string path,string text) {
        Directory.CreateDirectory(Path.GetDirectoryName(path));
        File.WriteAllBytes(path,new UTF8Encoding(false).GetBytes(text));
    }

    static string Text(string path) {
        return File.ReadAllText(path,Encoding.UTF8);
    }

    static string HashFile(string path) {
        using (var stream = File.OpenRead(path)) return Files.Hash(stream);
    }

    static string[] TempLeftovers(ReliabilityFixture fx) {
        string dir = Path.Combine(fx.Home,"achievements");
        if (!Directory.Exists(dir)) return new string[0];
        return Directory.GetFiles(dir,".indica-*").Select(Path.GetFileName).ToArray();
    }

    internal static void Run(string root) {
        string parent = Path.Combine(root,"achievements-store");
        MissingAndReadback(parent);
        MonotonicAndDates(parent);
        QuietWindowSemantics(parent);
        QuietMigrationRecoveryAndProfiles(parent);
        UnknownIdsAndDuplicates(parent);
        AtomicFailures(parent);
        CorruptRecovery(parent);
        NewerSchemaRefusal(parent);
        BoundsAndMalformed(parent);
        OptionalFieldsAndUnknownFields(parent);
        Profiles(parent);
        Console.WriteLine("achievementsStore: missing file stays empty; atomic verified write/readback; monotonic dedupe/revision; 60s quiet initial window via synthetic utcNow with persisted seeded/window fields, boundary +60s, restart/migration/invalid-field recovery, quiet suppression and post-window observed unlock dates; unknown IDs/newer schema/bounds refused; corrupt primary recovers previous and keeps corrupt bytes; per-profile paths isolated: PASS");
        AchievementsAdapterChecks.Run();
    }

    static void MissingAndReadback(string parent) {
        using (var fx = Fixture(parent,"missing")) {
            var catalog = Catalog(1,2);
            string path = Raw(fx.Home,fx.Prefs);
            Need(path == Path.Combine(fx.Home,"achievements","achievements.json"),"default profile path is home/achievements/achievements.json");
            var missing = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
            Need(missing.Status == AchievementStoreStatus.Missing && missing.Health == AchievementStoreHealth.Empty && missing.Healthy,"missing file is a valid empty snapshot");
            Need(missing.TitleId == Title && missing.ProfileId == "default" && missing.Entries.Count == 0,"missing snapshot carries title/profile and no entries");
            Need(!File.Exists(path) && !Directory.Exists(Path.GetDirectoryName(path)),"missing load creates no folder or file");
            var none = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new AchievementEvent[0],At(1));
            Need(!none.Persisted && none.Accepted == 0 && none.Ignored == 0 && none.Rejected == 0 && !File.Exists(path),"empty event batch does not create a file");
            var events = new[] { Ev(1,25) };
            var written = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,events,At(1));
            Need(written.Persisted && written.Accepted == 1 && written.Ignored == 0 && written.Rejected == 0 && written.Error == null,"first valid event persists");
            Need(written.Snapshot.Status == AchievementStoreStatus.Ok && written.Snapshot.Health == AchievementStoreHealth.Healthy && written.Snapshot.UpdatedAtUtc == "2026-12-26T20:00:01Z","written snapshot is healthy with the caller's UTC time");
            Need(!written.Snapshot.SeededQuietImport && written.Snapshot.QuietWindowStartedAtUtc == "2026-12-26T20:00:01Z","first accepted event starts the 60s quiet window at utcNow");
            var entry = written.Snapshot.Entries[1];
            Need(entry.Percent == 25 && entry.UnlockedAtUtc == null && entry.LastObservedAtUtc == null && entry.Revision == 1,"first entry is 25 percent, no invented dates, revision 1");
            Need(File.Exists(path) && TempLeftovers(fx).Length == 0,"primary exists and no temp files remain");
            string raw = Text(path);
            Need(raw.Length > 0 && raw[0] == '{',"file is plain JSON");
            byte[] bytes = File.ReadAllBytes(path);
            Need(bytes.Length < AchievementsModel.MaxFileBytes && !(bytes.Length >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF),"file fits the bound and has no BOM");
            var doc = Files.Json.Deserialize<Dictionary<string,object>>(raw);
            Need((int)doc["schema"] == 1 && (string)doc["title_id"] == Title && (string)doc["profile_id"] == "default" && (string)doc["updated_at_utc"] == "2026-12-26T20:00:01Z","file carries schema/title/profile/updated_at");
            Need(doc.ContainsKey("seeded_quiet_import") && (bool)doc["seeded_quiet_import"] == false
                && doc.ContainsKey("quiet_window_started_at_utc") && (string)doc["quiet_window_started_at_utc"] == "2026-12-26T20:00:01Z",
                "file always writes seeded_quiet_import and quiet_window_started_at_utc");
            var entries = (Dictionary<string,object>)doc["entries"];
            var one = (Dictionary<string,object>)entries["1"];
            Need(entries.Count == 1 && (int)one["percent"] == 25 && one["unlocked_at_utc"] == null && one["last_observed_at_utc"] == null && (int)one["revision"] == 1,"file entry has the documented v1 fields");
            var loaded = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
            Need(loaded.Status == AchievementStoreStatus.Ok && loaded.Healthy && loaded.Entries.Count == 1 && loaded.Entries[1].Percent == 25 && loaded.Entries[1].Revision == 1,"load reads back the written snapshot");
            Need(!loaded.SeededQuietImport && loaded.QuietWindowStartedAtUtc == "2026-12-26T20:00:01Z","load reads back persisted quiet state");
            Need(!File.Exists(Path.Combine(Path.GetDirectoryName(path),"achievements.previous.json")),"first write has no previous copy");
        }
    }

    static void MonotonicAndDates(string parent) {
        using (var fx = Fixture(parent,"monotonic")) {
            var catalog = Catalog(1,2,3,4);
            string path = Raw(fx.Home,fx.Prefs);
            var first = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,25,null,null,null,1) },At(1));
            Need(first.Persisted && first.Accepted == 1 && first.Snapshot.Entries[1].Revision == 1,"25 starts revision 1");
            Need(!first.Snapshot.SeededQuietImport && first.Snapshot.QuietWindowStartedAtUtc == "2026-12-26T20:00:01Z","25 starts the quiet window at At(1)");
            string firstHash = HashFile(path);
            var lower = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,10,null,null,null,2) },At(2));
            Need(!lower.Persisted && lower.Ignored == 1 && lower.Accepted == 0 && lower.Snapshot.Entries[1].Percent == 25 && lower.Snapshot.Entries[1].Revision == 1,"lower percent is ignored");
            var equal = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,25,null,null,null,3) },At(3));
            Need(!equal.Persisted && equal.Ignored == 1 && equal.Snapshot.Entries[1].Revision == 1,"equal percent is ignored");
            Need(HashFile(path) == firstHash,"ignored events do not rewrite the file");
            var higher = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,50,"2026-12-26T20:01:00Z",null,null,4) },At(4));
            Need(higher.Persisted && higher.Accepted == 1 && higher.Snapshot.Entries[1].Percent == 50 && higher.Snapshot.Entries[1].Revision == 2,"higher percent advances revision");
            Need(higher.Snapshot.Entries[1].UnlockedAtUtc == null && higher.Snapshot.Entries[1].LastObservedAtUtc == "2026-12-26T20:01:00Z" && higher.Snapshot.UpdatedAtUtc == "2026-12-26T20:00:04Z","progress below 100 records observation but no unlock date");
            var duplicate = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,50,"2026-12-26T20:01:00Z"), Ev(1,20) },At(5));
            Need(!duplicate.Persisted && duplicate.Ignored == 2 && duplicate.Snapshot.Entries[1].Revision == 2,"duplicate batch is idempotent");

            var unlock = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,100,"2026-12-26T20:02:00Z") },At(6));
            Need(unlock.Persisted && unlock.Accepted == 1 && unlock.Snapshot.Entries[1].UnlockedAtUtc == null
                && unlock.Snapshot.Entries[1].LastObservedAtUtc == "2026-12-26T20:02:00Z" && unlock.Snapshot.Entries[1].Revision == 3,
                "stored partial raised to 100 during the quiet window stores 100 with null date and observed time");
            var later = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,100,"2026-12-26T20:03:00Z"), Ev(1,75,"2026-12-26T20:04:00Z") },At(7));
            Need(!later.Persisted && later.Ignored == 2 && later.Snapshot.Entries[1].Percent == 100 && later.Snapshot.Entries[1].UnlockedAtUtc == null && later.Snapshot.Entries[1].Revision == 3,"later equal/lower events preserve quiet null date and revision");
            string previousPath = Path.Combine(Path.GetDirectoryName(path),"achievements.previous.json");
            Need(File.Exists(previousPath),"a second write keeps the previous valid copy");
            var previous = Files.Json.Deserialize<Dictionary<string,object>>(Text(previousPath));
            var prevEntries = (Dictionary<string,object>)previous["entries"];
            Need((int)previous["schema"] == 1 && (int)((Dictionary<string,object>)prevEntries["1"])["revision"] == 2,"previous copy is the prior verified revision");

            // Unknown date/completion during quiet stays null and is never backfilled.
            var nullUnlock = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(2,100,null) },At(8));
            Need(nullUnlock.Persisted && nullUnlock.Snapshot.Entries[2].Percent == 100 && nullUnlock.Snapshot.Entries[2].UnlockedAtUtc == null && nullUnlock.Snapshot.Entries[2].LastObservedAtUtc == null,"quiet completion with unknown observation leaves unlock date null");
            var backfill = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(2,100,"2026-12-26T20:05:00Z") },At(9));
            Need(!backfill.Persisted && backfill.Ignored == 1 && backfill.Snapshot.Entries[2].UnlockedAtUtc == null && backfill.Snapshot.Entries[2].Revision == 1,"a later dated equal event never backfills a quiet first-seen 100");
            var loadedNull = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
            Need(loadedNull.Entries[2].Percent == 100 && loadedNull.Entries[2].UnlockedAtUtc == null,"persisted quiet completed entry with unknown date stays unknown");

            var dated = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(3,100,"2026-12-26T20:06:00Z") },At(10));
            Need(dated.Persisted && dated.Accepted == 1 && dated.Snapshot.Entries[3].Percent == 100
                && dated.Snapshot.Entries[3].UnlockedAtUtc == null
                && dated.Snapshot.Entries[3].LastObservedAtUtc == "2026-12-26T20:06:00Z"
                && dated.Snapshot.Entries[3].Revision == 1,
                "quiet first-seen 100 on a new entry stores completion with null unlock date and observed time");
            var keep = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(3,100,"2026-12-26T20:07:00Z") },At(11));
            Need(!keep.Persisted && keep.Ignored == 1 && keep.Snapshot.Entries[3].UnlockedAtUtc == null
                && keep.Snapshot.Entries[3].LastObservedAtUtc == "2026-12-26T20:06:00Z" && keep.Snapshot.Entries[3].Revision == 1,
                "a later dated 100 never backfills a quiet first-seen 100");
            var down = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(3,0) },At(12));
            Need(!down.Persisted && down.Snapshot.Entries[3].Percent == 100 && down.Snapshot.Entries[3].UnlockedAtUtc == null,
                "zero after quiet completion never lowers percent or invents a date");
        }
    }

    static void QuietWindowSemantics(string parent) {
        using (var fx = Fixture(parent,"quiet-basic")) {
            var catalog = Catalog(1,2,3,4,5,6,7,8,9,10);
            string path = Raw(fx.Home,fx.Prefs);
            DateTime t0 = At(0);
            string start = "2026-12-26T20:00:00Z";
            var rejected = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(99,50) },t0);
            Need(!rejected.Persisted && rejected.Accepted == 0 && rejected.Rejected == 1 && !File.Exists(path),"rejected event before any accepted event writes nothing");
            var empty = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new AchievementEvent[0],t0);
            Need(!empty.Persisted && !File.Exists(path),"empty batch before any accepted event writes nothing");
            var missing = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
            Need(missing.Status == AchievementStoreStatus.Missing && !missing.SeededQuietImport && missing.QuietWindowStartedAtUtc == null,"missing store has default quiet state");

            var first = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,100,"2026-12-26T19:59:00Z") },t0);
            Need(first.Persisted && first.Accepted == 1 && !first.Snapshot.SeededQuietImport && first.Snapshot.QuietWindowStartedAtUtc == start,"direct first-seen 100 starts quiet window at T0");
            Need(first.Snapshot.Entries[1].Percent == 100 && first.Snapshot.Entries[1].UnlockedAtUtc == null
                && first.Snapshot.Entries[1].LastObservedAtUtc == "2026-12-26T19:59:00Z" && first.Snapshot.Entries[1].Revision == 1,
                "quiet direct first-seen 100 stores percent 100, null date, observed time, revision 1");

            var mixed = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] {
                Ev(2,100,"2026-12-26T20:00:10Z"),
                Ev(3,25,"2026-12-26T20:00:20Z"),
                Ev(4,50,"2026-12-26T20:00:21Z")
            },At(30));
            Need(mixed.Persisted && mixed.Accepted == 3 && !mixed.Snapshot.SeededQuietImport && mixed.Snapshot.QuietWindowStartedAtUtc == start,"mixed batch at T0+30 is inside quiet window");
            Need(mixed.Snapshot.Entries[2].Percent == 100 && mixed.Snapshot.Entries[2].UnlockedAtUtc == null && mixed.Snapshot.Entries[2].Revision == 1
                && mixed.Snapshot.Entries[3].Percent == 25 && mixed.Snapshot.Entries[3].UnlockedAtUtc == null && mixed.Snapshot.Entries[3].Revision == 1
                && mixed.Snapshot.Entries[4].Percent == 50 && mixed.Snapshot.Entries[4].UnlockedAtUtc == null && mixed.Snapshot.Entries[4].Revision == 1,
                "mixed quiet batch stores 100s/partials with null dates");

            var quietUnlock = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(3,100,"2026-12-26T20:00:39Z") },At(40));
            Need(quietUnlock.Persisted && quietUnlock.Snapshot.Entries[3].Percent == 100 && quietUnlock.Snapshot.Entries[3].UnlockedAtUtc == null
                && quietUnlock.Snapshot.Entries[3].LastObservedAtUtc == "2026-12-26T20:00:39Z" && quietUnlock.Snapshot.Entries[3].Revision == 2,
                "stored 25 raised to 100 inside quiet window keeps null unlock date");
            Need(!quietUnlock.Snapshot.SeededQuietImport && quietUnlock.Snapshot.QuietWindowStartedAtUtc == start,"quiet partial->100 does not move/seed window");

            var quietZero = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(8,0,"2026-12-26T20:00:44Z") },At(45));
            Need(quietZero.Persisted && quietZero.Snapshot.Entries[8].Percent == 0 && quietZero.Snapshot.Entries[8].UnlockedAtUtc == null,"quiet stored 0 entry has null date");

            DateTime before = t0.AddSeconds(59.999);
            var beforeBoundary = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(5,100,"2026-12-26T20:00:59Z") },before);
            Need(beforeBoundary.Persisted && !beforeBoundary.Snapshot.SeededQuietImport && beforeBoundary.Snapshot.QuietWindowStartedAtUtc == start
                && beforeBoundary.Snapshot.Entries[5].Percent == 100 && beforeBoundary.Snapshot.Entries[5].UnlockedAtUtc == null
                && beforeBoundary.Snapshot.Entries[5].Revision == 1,
                "T0+59.999s is still inside quiet window (fresh first-seen 100 stays null)");

            var atBoundary = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(6,100,"2026-12-26T20:00:45Z") },t0.AddSeconds(60));
            Need(atBoundary.Persisted && atBoundary.Snapshot.SeededQuietImport && atBoundary.Snapshot.QuietWindowStartedAtUtc == start,
                "exactly T0+60s seeds quiet import and keeps the original start anchor");
            Need(atBoundary.Snapshot.Entries[6].Percent == 100 && atBoundary.Snapshot.Entries[6].UnlockedAtUtc == "2026-12-26T20:00:45Z"
                && atBoundary.Snapshot.Entries[6].LastObservedAtUtc == "2026-12-26T20:00:45Z" && atBoundary.Snapshot.Entries[6].Revision == 1,
                "T0+60s fresh first-seen 100 stores event observed_at_utc (not utcNow) as unlock date");
            Need(atBoundary.Snapshot.Entries[1].UnlockedAtUtc == null && atBoundary.Snapshot.Entries[2].UnlockedAtUtc == null
                && atBoundary.Snapshot.Entries[3].UnlockedAtUtc == null && atBoundary.Snapshot.Entries[5].UnlockedAtUtc == null,
                "seeding at T0+60s preserves quiet null dates");

            var after = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] {
                Ev(7,100,"2026-12-26T20:01:01Z"),
                Ev(8,100,"2026-12-26T20:01:02Z"),
                Ev(9,50,"2026-12-26T20:01:02Z")
            },t0.AddSeconds(62));
            Need(after.Persisted && after.Accepted == 3 && after.Snapshot.SeededQuietImport && after.Snapshot.QuietWindowStartedAtUtc == start,
                "post-window batch keeps seeded=true and original start");
            Need(after.Snapshot.Entries[7].Percent == 100 && after.Snapshot.Entries[7].UnlockedAtUtc == "2026-12-26T20:01:01Z" && after.Snapshot.Entries[7].Revision == 1,
                "post-window fresh first-seen 100 stores observed unlock date");
            Need(after.Snapshot.Entries[8].Percent == 100 && after.Snapshot.Entries[8].UnlockedAtUtc == "2026-12-26T20:01:02Z" && after.Snapshot.Entries[8].Revision == 2,
                "post-window stored 0 -> 100 stores observed unlock date");
            Need(after.Snapshot.Entries[9].Percent == 50 && after.Snapshot.Entries[9].UnlockedAtUtc == null && after.Snapshot.Entries[9].Revision == 1,
                "post-window partial below 100 stores null date normally");
            Need(after.Snapshot.Entries[6].UnlockedAtUtc == "2026-12-26T20:00:45Z","existing post-window unlock date preserved");

            var backwardsSeeded = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(10,100,"2026-12-26T19:00:00Z") },At(30));
            Need(backwardsSeeded.Persisted && backwardsSeeded.Snapshot.SeededQuietImport && backwardsSeeded.Snapshot.QuietWindowStartedAtUtc == start
                && backwardsSeeded.Snapshot.Entries[10].UnlockedAtUtc == "2026-12-26T19:00:00Z",
                "once seeded true, a fresh 100 still unlocks from its observed time even with clock before start");

            byte[] storeBefore = File.ReadAllBytes(path);
            var replay = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] {
                Ev(1,100,"2026-12-26T20:10:00Z"),
                Ev(2,100,"2026-12-26T20:10:01Z"),
                Ev(3,100,"2026-12-26T20:10:02Z"),
                Ev(5,100,"2026-12-26T20:10:03Z"),
                Ev(6,100,"2026-12-26T20:10:04Z")
            },t0.AddSeconds(120));
            Need(!replay.Persisted && replay.Accepted == 0 && replay.Ignored == 5,"replay of quiet and post-window 100s is ignored");
            Need(File.ReadAllBytes(path).SequenceEqual(storeBefore),"replay leaves store byte-identical");
            Need(replay.Snapshot.Entries[1].UnlockedAtUtc == null && replay.Snapshot.Entries[2].UnlockedAtUtc == null
                && replay.Snapshot.Entries[3].UnlockedAtUtc == null && replay.Snapshot.Entries[4].UnlockedAtUtc == null
                && replay.Snapshot.Entries[5].UnlockedAtUtc == null && replay.Snapshot.Entries[6].UnlockedAtUtc == "2026-12-26T20:00:45Z",
                "replay never backfills quiet null dates or re-dates existing unlock");
            var loaded = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
            Need(loaded.SeededQuietImport && loaded.QuietWindowStartedAtUtc == start,"load persists seeded flag and start anchor");
            var doc = Files.Json.Deserialize<Dictionary<string,object>>(Text(path));
            Need((bool)doc["seeded_quiet_import"] && (string)doc["quiet_window_started_at_utc"] == start,"store JSON always writes seeded true and start anchor");
        }

        using (var fx = Fixture(parent,"quiet-restart")) {
            var catalog = Catalog(1,2,3,4,5);
            string start = "2026-12-26T20:00:00Z";
            var first = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,25,"2026-12-26T19:59:00Z") },At(0));
            Need(first.Persisted && !first.Snapshot.SeededQuietImport && first.Snapshot.QuietWindowStartedAtUtc == start,"restart fixture window starts at T0");
            var loaded = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
            Need(!loaded.SeededQuietImport && loaded.QuietWindowStartedAtUtc == start,"restart load preserves started anchor");
            var backwards = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(2,25,"2026-12-26T19:58:00Z") },At(0).AddSeconds(-5));
            Need(backwards.Persisted && !backwards.Snapshot.SeededQuietImport && backwards.Snapshot.QuietWindowStartedAtUtc == start && backwards.Snapshot.Entries[2].UnlockedAtUtc == null,
                "clock moving backwards stays quiet and never moves the start anchor");
            var before = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(3,100,"2026-12-26T20:00:30Z") },At(30));
            Need(before.Persisted && !before.Snapshot.SeededQuietImport && before.Snapshot.QuietWindowStartedAtUtc == start && before.Snapshot.Entries[3].UnlockedAtUtc == null,
                "restart before boundary continues remaining quiet window");
            loaded = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
            Need(!loaded.SeededQuietImport && loaded.QuietWindowStartedAtUtc == start,"load mid-window keeps quiet state");
            var atBoundary = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(4,100,"2026-12-26T20:01:00Z") },At(60));
            Need(atBoundary.Persisted && atBoundary.Snapshot.SeededQuietImport && atBoundary.Snapshot.QuietWindowStartedAtUtc == start
                && atBoundary.Snapshot.Entries[4].UnlockedAtUtc == "2026-12-26T20:01:00Z" && atBoundary.Snapshot.Entries[4].Revision == 1,
                "restart at T0+60 fresh 100 unlocks with observed date and persisted seeded=true");
            loaded = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
            Need(loaded.SeededQuietImport && loaded.QuietWindowStartedAtUtc == start && loaded.Entries[4].UnlockedAtUtc == "2026-12-26T20:01:00Z","seeded flag survives load/restart");
            var afterSeed = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(5,100,"2026-12-26T20:02:00Z") },At(120));
            Need(afterSeed.Persisted && afterSeed.Snapshot.SeededQuietImport && afterSeed.Snapshot.QuietWindowStartedAtUtc == start
                && afterSeed.Snapshot.Entries[5].UnlockedAtUtc == "2026-12-26T20:02:00Z",
                "once seeded true, restart never opens a new quiet window");
        }

        using (var fx = Fixture(parent,"quiet-boundary-noevent")) {
            var catalog = Catalog(1,2);
            string path = Raw(fx.Home,fx.Prefs);
            string start = "2026-12-26T20:00:00Z";
            Need(AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,25) },At(0)).Persisted,"noevent fixture starts window");
            byte[] before = File.ReadAllBytes(path);
            var rejected = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(99,50) },At(70));
            Need(!rejected.Persisted && rejected.Accepted == 0 && rejected.Rejected == 1,"rejected event at T0+70 does not write");
            Need(File.ReadAllBytes(path).SequenceEqual(before),"Accepted==0 leaves store byte-identical");
            var loaded = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
            Need(!loaded.SeededQuietImport && loaded.QuietWindowStartedAtUtc == start,"Accepted==0 at T0+70 keeps seeded=false persisted start");
            var accepted = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(2,100,"2026-12-26T20:05:00Z") },At(70));
            Need(accepted.Persisted && accepted.Accepted == 1 && accepted.Snapshot.SeededQuietImport && accepted.Snapshot.QuietWindowStartedAtUtc == start
                && accepted.Snapshot.Entries[2].UnlockedAtUtc == "2026-12-26T20:05:00Z",
                "later accepted event at T0+70 computes elapsed from persisted start and seeds with itself");
        }

        using (var fx = Fixture(parent,"quiet-all54")) {
            var ids = new int[54];
            for (int i = 0; i < ids.Length; i++) ids[i] = i + 1;
            var catalog = Catalog(ids);
            var events = new List<AchievementEvent>();
            foreach (int id in ids) events.Add(Ev(id,100,"2026-12-26T19:59:00Z"));
            var applied = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,events,At(0));
            Need(applied.Persisted && applied.Accepted == 54 && !applied.Snapshot.SeededQuietImport && applied.Snapshot.QuietWindowStartedAtUtc == "2026-12-26T20:00:00Z","all-54 quiet first batch starts window and persists");
            Need(applied.Snapshot.Entries.Count == 54,"all-54 quiet store has 54 base entries");
            for (int id = 1; id <= 54; id++) {
                AchievementEntry e = applied.Snapshot.Entries[id];
                Need(e.Percent == 100 && e.UnlockedAtUtc == null && e.LastObservedAtUtc == "2026-12-26T19:59:00Z" && e.Revision == 1,
                    "all-54 quiet entry " + id + " stores 100/null date/revision 1");
            }
            AchievementCompletionRecord trophy = AchievementsCompletion.Derive(applied.Snapshot);
            Need(trophy.Unlocked && trophy.UnlockedAtUtc == null && trophy.CompletedBaseCount == 54 && trophy.TotalBaseCount == 54 && !trophy.CountedInBase,
                "all-54 quiet first batch derives trophy 1000 with null date outside base");
        }
    }

    static void QuietMigrationRecoveryAndProfiles(string parent) {
        using (var fx = Fixture(parent,"quiet-migration")) {
            var catalog = Catalog(1,2,3);
            string path = Raw(fx.Home,fx.Prefs);
            string oldEmpty = "{\"schema\":1,\"title_id\":\"7952987A\",\"profile_id\":\"default\",\"updated_at_utc\":\"2026-12-26T20:00:00Z\",\"entries\":{}}";
            WriteRaw(path,oldEmpty);
            byte[] before = File.ReadAllBytes(path);
            var loaded = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
            Need(loaded.Status == AchievementStoreStatus.Ok && !loaded.SeededQuietImport && loaded.QuietWindowStartedAtUtc == null,"quiet-less schema-1 store defaults seeded=false/start=null");
            Need(File.ReadAllBytes(path).SequenceEqual(before),"load does not rewrite a quiet-less store");
            var first = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,25,"2026-12-26T19:59:00Z") },At(0));
            Need(first.Persisted && !first.Snapshot.SeededQuietImport && first.Snapshot.QuietWindowStartedAtUtc == "2026-12-26T20:00:00Z","first accepted event on quiet-less store starts window and serializes fields");
            var doc = Files.Json.Deserialize<Dictionary<string,object>>(Text(path));
            Need(doc.ContainsKey("seeded_quiet_import") && !(bool)doc["seeded_quiet_import"]
                && doc.ContainsKey("quiet_window_started_at_utc") && (string)doc["quiet_window_started_at_utc"] == "2026-12-26T20:00:00Z",
                "migrated store writes both quiet fields");

            string old100 = "{\"schema\":1,\"title_id\":\"7952987A\",\"profile_id\":\"default\",\"updated_at_utc\":\"2026-12-26T20:00:00Z\",\"entries\":{\"1\":{\"percent\":100,\"unlocked_at_utc\":null,\"last_observed_at_utc\":\"2026-12-26T19:00:00Z\",\"revision\":1}}}";
            WriteRaw(path,old100);
            byte[] oldBytes = File.ReadAllBytes(path);
            var oldLoad = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
            Need(oldLoad.Status == AchievementStoreStatus.Ok && !oldLoad.SeededQuietImport && oldLoad.QuietWindowStartedAtUtc == null
                && oldLoad.Entries[1].Percent == 100 && oldLoad.Entries[1].UnlockedAtUtc == null,
                "old quiet-less stored 100/null loads honestly with default quiet state");
            var ignored = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,100,"2026-12-26T20:10:00Z") },At(0));
            Need(!ignored.Persisted && ignored.Accepted == 0 && ignored.Ignored == 1 && File.ReadAllBytes(path).SequenceEqual(oldBytes),
                "equal stored 100 with null date never backfills or starts quiet window");
            var started = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(2,50,"2026-12-26T20:00:00Z") },At(0));
            Need(started.Persisted && !started.Snapshot.SeededQuietImport && started.Snapshot.QuietWindowStartedAtUtc == "2026-12-26T20:00:00Z"
                && started.Snapshot.Entries[1].UnlockedAtUtc == null && started.Snapshot.Entries[2].Percent == 50,
                "first accepted event starts window without backfilling old stored 100");
            var seed = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(3,100,"2026-12-26T20:05:00Z") },At(60));
            Need(seed.Persisted && seed.Snapshot.SeededQuietImport && seed.Snapshot.Entries[3].UnlockedAtUtc == "2026-12-26T20:05:00Z","post-window accepted event seeds store");
            var oldAgain = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,100,"2026-12-26T20:20:00Z") },At(70));
            Need(!oldAgain.Persisted && oldAgain.Ignored == 1 && oldAgain.Snapshot.Entries[1].UnlockedAtUtc == null,"old stored 100/null remains un-backfilled even after seeded=true");
        }

        using (var fx = Fixture(parent,"quiet-recovery")) {
            var catalog = Catalog(1,2,3);
            string path = Raw(fx.Home,fx.Prefs);
            string start = "2026-12-26T20:00:00Z";
            Need(AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,25) },At(0)).Persisted,"recovery write 1");
            Need(AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(2,25) },At(60)).Persisted,"recovery write 2 seeds");
            Need(AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(3,25) },At(70)).Persisted,"recovery write 3 keeps seeded");
            var current = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
            Need(current.SeededQuietImport && current.QuietWindowStartedAtUtc == start && current.Entries.Count == 3,"recovery fixture has seeded true and three entries");
            string bad = "{\"schema\":1,\"title_id\":\"7952987A\",\"profile_id\":\"default\",\"updated_at_utc\":\"2026-12-26T20:01:10Z\",\"seeded_quiet_import\":\"bad\",\"quiet_window_started_at_utc\":\"2026-12-26T20:00:00Z\",\"entries\":{}}";
            WriteRaw(path,bad);
            byte[] badBytes = File.ReadAllBytes(path);
            var recovered = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
            Need(recovered.Status == AchievementStoreStatus.Recovered && recovered.Healthy,"invalid quiet field primary recovers previous");
            Need(recovered.SeededQuietImport && recovered.QuietWindowStartedAtUtc == start && recovered.Entries.Count == 2
                && recovered.Entries.ContainsKey(1) && recovered.Entries.ContainsKey(2) && !recovered.Entries.ContainsKey(3),
                "previous recovery restores prior entries and quiet fields");
            Need(recovered.CorruptCopyPath != null && File.Exists(recovered.CorruptCopyPath) && File.ReadAllBytes(recovered.CorruptCopyPath).SequenceEqual(badBytes),
                "invalid quiet field primary bytes preserved as corrupt copy");
            Need(File.ReadAllBytes(path).SequenceEqual(badBytes),"recovery load leaves corrupt primary unchanged");
        }

        using (var fx = Fixture(parent,"quiet-invalid-fields")) {
            var catalog = Catalog(1);
            string path = Raw(fx.Home,fx.Prefs);
            string[] badFields = {
                "\"seeded_quiet_import\":\"false\"",
                "\"seeded_quiet_import\":null",
                "\"seeded_quiet_import\":1",
                "\"quiet_window_started_at_utc\":\"not-a-date\"",
                "\"quiet_window_started_at_utc\":5",
                "\"quiet_window_started_at_utc\":true",
                "\"quiet_window_started_at_utc\":\"2026-12-26T20:00:00+00:00\"",
                "\"quiet_window_started_at_utc\":\"2026-12-26T20:00:00\""
            };
            int index = 0;
            foreach (string field in badFields) {
                string raw = "{\"schema\":1,\"title_id\":\"7952987A\",\"profile_id\":\"default\",\"updated_at_utc\":\"2026-12-26T20:00:00Z\",\"entries\":{}," + field + "}";
                WriteRaw(path,raw);
                byte[] bytes = File.ReadAllBytes(path);
                var badLoad = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
                Need(badLoad.Status == AchievementStoreStatus.Corrupt && !badLoad.Healthy,"invalid quiet field case " + index + " is corrupt");
                Need(badLoad.CorruptCopyPath != null && File.Exists(badLoad.CorruptCopyPath) && File.ReadAllBytes(badLoad.CorruptCopyPath).SequenceEqual(bytes),
                    "invalid quiet field case " + index + " preserves corrupt bytes");
                var refused = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,50) },At(0));
                Need(!refused.Persisted && refused.Rejected == 1 && File.ReadAllBytes(path).SequenceEqual(bytes),"invalid quiet field case " + index + " refuses overwrite");
                index++;
            }
        }

        string storage = Environment.GetEnvironmentVariable("COROQ_LAUNCHER_STORAGE");
        try {
            Environment.SetEnvironmentVariable("COROQ_LAUNCHER_STORAGE","1");
            using (var fx = Fixture(parent,"quiet-profiles")) {
                var catalog = Catalog(1,2);
                var one = PlayerProfiles.Create(fx.Prefs,fx.Home,"Synthetic Quiet One",PlayerProfiles.Player,null,null,At(0));
                var two = PlayerProfiles.Create(fx.Prefs,fx.Home,"Synthetic Quiet Two",PlayerProfiles.Player,null,null,At(0));
                Need(one != null && two != null && one.id != two.id,"quiet profile fixtures exist");
                fx.Prefs.profile = one.id;
                var oneStart = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,25) },At(0));
                Need(oneStart.Persisted && !oneStart.Snapshot.SeededQuietImport && oneStart.Snapshot.QuietWindowStartedAtUtc == "2026-12-26T20:00:00Z","profile one window starts at T0");
                fx.Prefs.profile = two.id;
                var twoStart = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,25) },At(100));
                Need(twoStart.Persisted && !twoStart.Snapshot.SeededQuietImport && twoStart.Snapshot.QuietWindowStartedAtUtc == "2026-12-26T20:01:40Z","profile two starts its own window at T0+100s");
                fx.Prefs.profile = one.id;
                var oneUnlock = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(2,100,"2026-12-26T20:03:00Z") },At(100));
                Need(oneUnlock.Persisted && oneUnlock.Snapshot.SeededQuietImport && oneUnlock.Snapshot.QuietWindowStartedAtUtc == "2026-12-26T20:00:00Z"
                    && oneUnlock.Snapshot.Entries[2].UnlockedAtUtc == "2026-12-26T20:03:00Z","profile one is post-window while profile two is quiet");
                fx.Prefs.profile = two.id;
                var twoQuiet = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(2,100,"2026-12-26T20:03:00Z") },At(100));
                Need(twoQuiet.Persisted && !twoQuiet.Snapshot.SeededQuietImport && twoQuiet.Snapshot.QuietWindowStartedAtUtc == "2026-12-26T20:01:40Z"
                    && twoQuiet.Snapshot.Entries[2].UnlockedAtUtc == null,"profile two stays quiet with independent anchor");
                fx.Prefs.profile = null;
                var fallback = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,100,"2026-12-26T20:05:00Z") },At(200));
                Need(fallback.Persisted && !fallback.Snapshot.SeededQuietImport && fallback.Snapshot.QuietWindowStartedAtUtc == "2026-12-26T20:03:20Z"
                    && fallback.Snapshot.Entries[1].UnlockedAtUtc == null,"default profile starts its own quiet window");
                Need(LoadFor(fx,one,catalog).SeededQuietImport && LoadFor(fx,one,catalog).Entries[2].UnlockedAtUtc == "2026-12-26T20:03:00Z",
                    "profile one quiet/seed state unaffected by default");
                Need(!LoadFor(fx,two,catalog).SeededQuietImport && LoadFor(fx,two,catalog).Entries[2].UnlockedAtUtc == null,
                    "profile two quiet/seed state unaffected by default");
            }
        } finally {
            Environment.SetEnvironmentVariable("COROQ_LAUNCHER_STORAGE",storage);
        }
    }

    static void UnknownIdsAndDuplicates(string parent) {
        using (var fx = Fixture(parent,"unknown")) {
            var catalog = Catalog(1,2);
            string path = Raw(fx.Home,fx.Prefs);
            var onlyUnknown = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(99,50) },At(1));
            Need(!onlyUnknown.Persisted && onlyUnknown.Rejected == 1 && onlyUnknown.Accepted == 0 && !File.Exists(path) && onlyUnknown.Snapshot.Status == AchievementStoreStatus.Missing,"unknown achievement id alone creates no file");
            var mixed = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] {
                Ev(1,10),
                Ev(99,50),
                Ev(2,10,title:"0000000000000000"),
                Ev(2,10,source:"imported"),
                Ev(2,101),
                Ev(2,-1),
                Ev(2,10,"not-a-date"),
                Ev(2,10,null,null,null,-1)
            },At(2));
            Need(mixed.Persisted && mixed.Accepted == 1 && mixed.Rejected == 7 && mixed.Ignored == 0,"unknown ID, bad title/source/percent/date/sequence are rejected; valid event persists");
            Need(mixed.Snapshot.Entries.Count == 1 && mixed.Snapshot.Entries.ContainsKey(1) && !mixed.Snapshot.Entries.ContainsKey(99) && !mixed.Snapshot.Entries.ContainsKey(2),"rejected events are not stored");
            var loaded = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
            Need(loaded.Status == AchievementStoreStatus.Ok && loaded.Entries.Count == 1 && loaded.Entries[1].Percent == 10,"stored file contains only the accepted known ID");

            // Sequence duplicate within one batch is ignored; a later valid increase applies.
            using (var seqFx = Fixture(parent,"sequence")) {
                var seqCat = Catalog(1,2);
                var batch = AchievementsStore.ApplyEvents(seqFx.Home,seqFx.Prefs,seqCat,new[] { Ev(1,40,null,null,null,7), Ev(1,80,null,null,null,7), Ev(2,40,null,null,null,7) },At(1));
                Need(batch.Persisted && batch.Accepted == 2 && batch.Ignored == 1 && batch.Snapshot.Entries[1].Percent == 40 && batch.Snapshot.Entries[2].Percent == 40,"duplicate sequence for the same achievement is ignored; other achievement unaffected");
                var next = AchievementsStore.ApplyEvents(seqFx.Home,seqFx.Prefs,seqCat,new[] { Ev(1,60,null,null,null,8) },At(2));
                Need(next.Persisted && next.Accepted == 1 && next.Snapshot.Entries[1].Percent == 60 && next.Snapshot.Entries[1].Revision == 2,"next sequence advances monotonic progress");
            }
        }
    }

    static void AtomicFailures(string parent) {
        string[] boundaries = { "beforeTempWrite","afterTempFlush","afterTempVerified","beforePreviousWrite","afterPreviousFlush","beforePreviousPublish","beforePrimaryPublish" };
        foreach (string boundary in boundaries) {
            using (var fx = Fixture(parent,"atomic-" + boundary)) {
                var catalog = Catalog(1);
                string path = Raw(fx.Home,fx.Prefs);
                var first = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,25) },At(1));
                Need(first.Persisted,"atomic fixture initial write");
                byte[] before = File.ReadAllBytes(path);
                string previousPath = Path.Combine(Path.GetDirectoryName(path),"achievements.previous.json");
                byte[] previousBefore = File.Exists(previousPath) ? File.ReadAllBytes(previousPath) : null;
                AchievementsStore.Step = delegate(string name) {
                    if (name == boundary) throw new IOException("injected " + boundary);
                };
                AchievementApplyResult failed;
                try {
                    failed = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,50) },At(2));
                } finally {
                    AchievementsStore.Step = null;
                }
                Need(!failed.Persisted && failed.Accepted == 0 && failed.Rejected == 1 && failed.Error != null && failed.Error.Contains("injected " + boundary),"failure at " + boundary + " is reported and refused");
                Need(failed.Snapshot.Status == AchievementStoreStatus.WriteFailed && !failed.Snapshot.Healthy && failed.Snapshot.Entries[1].Percent == 25,"failure at " + boundary + " returns the prior persisted snapshot");
                Need(File.ReadAllBytes(path).SequenceEqual(before),"failure at " + boundary + " leaves the primary byte-identical");
                if (previousBefore == null) {
                    if (File.Exists(previousPath)) Need(boundary == "beforePrimaryPublish" && File.ReadAllBytes(previousPath).SequenceEqual(before),"failure at " + boundary + " creates no partial previous copy");
                } else {
                    Need(File.ReadAllBytes(previousPath).SequenceEqual(previousBefore),"failure at " + boundary + " leaves the prior previous byte-identical");
                }
                Need(TempLeftovers(fx).Length == 0,"failure at " + boundary + " leaves no temp file");
            }
        }
        using (var fx = Fixture(parent,"atomic-first")) {
            var catalog = Catalog(1);
            string path = Raw(fx.Home,fx.Prefs);
            AchievementsStore.Step = delegate(string name) { if (name == "beforeTempWrite") throw new IOException("injected first"); };
            AchievementApplyResult failed;
            try { failed = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,25) },At(1)); }
            finally { AchievementsStore.Step = null; }
            Need(!failed.Persisted && failed.Error != null && !File.Exists(path) && !Directory.Exists(Path.GetDirectoryName(path)) && TempLeftovers(fx).Length == 0,"failed first write creates no primary or empty folder");
        }
    }

    static void CorruptRecovery(string parent) {
        using (var fx = Fixture(parent,"recover")) {
            var catalog = Catalog(1,2);
            string path = Raw(fx.Home,fx.Prefs);
            string folder = Path.GetDirectoryName(path);
            string previousPath = Path.Combine(folder,"achievements.previous.json");
            Need(AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,25) },At(1)).Persisted,"recovery fixture write 1");
            Need(AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,50) },At(2)).Persisted,"recovery fixture write 2");
            Need(File.Exists(previousPath) && LoadFirst(fx,catalog) == 50,"two writes leave primary at 50 and previous at 25");
            byte[] corrupt = new UTF8Encoding(false).GetBytes("{\"schema\":1,\"title_id\":\"7952987A\",\"profile_id\":\"default\",\"entries\":{ BROKEN");
            File.WriteAllBytes(path,corrupt);
            var recovered = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
            Need(recovered.Status == AchievementStoreStatus.Recovered && recovered.Health == AchievementStoreHealth.Recovered && recovered.Healthy,"corrupt primary falls back to previous with Recovered health");
            Need(recovered.Entries.Count == 1 && recovered.Entries[1].Percent == 25 && recovered.Entries[1].Revision == 1,"recovered snapshot carries previous verified data");
            Need(!recovered.SeededQuietImport && recovered.QuietWindowStartedAtUtc == "2026-12-26T20:00:01Z","recovered snapshot restores previous quiet fields");
            Need(recovered.Note != null && recovered.Note.Contains("recovered previous copy"),"recovery note explains the fallback");
            Need(recovered.CorruptCopyPath != null && File.Exists(recovered.CorruptCopyPath) && File.ReadAllBytes(recovered.CorruptCopyPath).SequenceEqual(corrupt),"corrupt primary bytes are kept in a corrupt-copy sibling");
            Need(File.ReadAllBytes(path).SequenceEqual(corrupt),"load leaves the corrupt primary unchanged for diagnosis");
            var extended = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,75,"2026-12-26T20:05:00Z") },At(3));
            Need(extended.Persisted && extended.Accepted == 1 && extended.Snapshot.Status == AchievementStoreStatus.Ok && extended.Snapshot.Health == AchievementStoreHealth.Healthy,"apply from recovered snapshot extends previous progress");
            Need(extended.Snapshot.Entries[1].Percent == 75 && extended.Snapshot.Entries[1].Revision == 2 && extended.Snapshot.Entries[1].UnlockedAtUtc == null,"recovered progress is monotonic and revision continues from previous");
            Need(LoadFirst(fx,catalog) == 75,"new primary holds extended progress");
            Need(File.Exists(recovered.CorruptCopyPath) && File.ReadAllBytes(recovered.CorruptCopyPath).SequenceEqual(corrupt),"corrupt bytes remain preserved after recovery write");
            Need(File.Exists(previousPath) && Text(previousPath).Contains("\"percent\":25"),"recovery write did not replace the valid previous copy with corrupt bytes");
        }
        using (var fx = Fixture(parent,"unrecoverable")) {
            var catalog = Catalog(1);
            string path = Raw(fx.Home,fx.Prefs);
            byte[] corrupt = new UTF8Encoding(false).GetBytes("not json at all");
            WriteRaw(path,"not json at all");
            var bad = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
            Need(bad.Status == AchievementStoreStatus.Corrupt && bad.Health == AchievementStoreHealth.Corrupt && !bad.Healthy && bad.Entries.Count == 0,"corrupt primary without previous is an explicit Corrupt snapshot");
            Need(bad.CorruptCopyPath != null && File.ReadAllBytes(bad.CorruptCopyPath).SequenceEqual(corrupt),"unrecoverable corrupt bytes are preserved");
            var refused = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,50) },At(1));
            Need(!refused.Persisted && refused.Accepted == 0 && refused.Rejected == 1 && refused.Error != null,"apply refuses to clobber an unrecoverable corrupt file");
            Need(File.ReadAllBytes(path).SequenceEqual(corrupt),"unrecoverable primary is byte-identical after refusal");
            Need(TempLeftovers(fx).Length == 0,"unrecoverable refusal leaves no temp file");
        }
    }

    static int LoadFirst(ReliabilityFixture fx,AchievementCatalog catalog) {
        var loaded = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
        AchievementEntry entry;
        return loaded.Entries.TryGetValue(1,out entry) ? entry.Percent : -1;
    }

    static void NewerSchemaRefusal(string parent) {
        using (var fx = Fixture(parent,"newer")) {
            var catalog = Catalog(1);
            string path = Raw(fx.Home,fx.Prefs);
            string folder = Path.GetDirectoryName(path);
            Need(AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,25) },At(1)).Persisted,"newer fixture write 1");
            Need(AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,50) },At(2)).Persisted,"newer fixture write 2");
            byte[] future = new UTF8Encoding(false).GetBytes("{\"schema\":2,\"title_id\":\"7952987A\",\"profile_id\":\"default\",\"updated_at_utc\":\"2026-12-26T20:10:00Z\",\"entries\":{\"1\":{\"percent\":100,\"unlocked_at_utc\":\"2026-12-26T20:10:00Z\",\"last_observed_at_utc\":\"2026-12-26T20:10:00Z\",\"revision\":9}}}");
            File.WriteAllBytes(path,future);
            var loaded = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
            Need(loaded.Status == AchievementStoreStatus.UnsupportedSchema && loaded.Health == AchievementStoreHealth.Unsupported && !loaded.Healthy && loaded.Entries.Count == 0,"newer schema is refused with explicit status and no entries exposed");
            Need(loaded.Note != null && loaded.Note.Contains("schema 2"),"newer schema note names the refused version");
            Need(File.ReadAllBytes(path).SequenceEqual(future) && File.Exists(Path.Combine(folder,"achievements.previous.json")),"newer schema primary is left untouched even with a valid previous copy");
            var refused = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,75) },At(3));
            Need(!refused.Persisted && refused.Accepted == 0 && refused.Rejected == 1 && refused.Error != null && refused.Snapshot.Status == AchievementStoreStatus.UnsupportedSchema,"apply refuses to overwrite newer schema");
            Need(File.ReadAllBytes(path).SequenceEqual(future),"newer schema primary is byte-identical after apply refusal");
            Need(TempLeftovers(fx).Length == 0,"newer schema refusal leaves no temp file");
        }
    }

    static void BoundsAndMalformed(string parent) {
        using (var fx = Fixture(parent,"bounds")) {
            var ids = new int[257];
            for (int i = 0; i < ids.Length; i++) ids[i] = i + 1;
            var catalog = Catalog(ids);
            var events = new List<AchievementEvent>();
            foreach (int id in ids) events.Add(Ev(id,10));
            var applied = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,events,At(1));
            Need(applied.Persisted && applied.Accepted == 256 && applied.Rejected == 1 && applied.Snapshot.Entries.Count == 256,"the 257th entry is rejected at the 256-entry cap");
            Need(!applied.Snapshot.Entries.ContainsKey(257) && applied.Snapshot.Entries.ContainsKey(256),"entry cap keeps the first 256 known entries only");
            var loaded = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
            Need(loaded.Status == AchievementStoreStatus.Ok && loaded.Entries.Count == 256,"256-entry file loads valid");
        }
        using (var fx = Fixture(parent,"oversize")) {
            var catalog = Catalog(1);
            string path = Raw(fx.Home,fx.Prefs);
            string payload = "{\"schema\":1,\"title_id\":\"7952987A\",\"profile_id\":\"default\",\"entries\":{}}" + new string(' ',AchievementsModel.MaxFileBytes + 1);
            WriteRaw(path,payload);
            byte[] before = File.ReadAllBytes(path);
            var loaded = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
            Need(loaded.Status == AchievementStoreStatus.Corrupt && loaded.Entries.Count == 0,"an oversized file is refused, not truncated or parsed");
            Need(File.ReadAllBytes(path).SequenceEqual(before),"oversized primary bytes stay in place");
            var refused = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,50) },At(1));
            Need(!refused.Persisted && refused.Rejected == 1 && File.ReadAllBytes(path).SequenceEqual(before),"oversized file is never overwritten");
        }
        using (var fx = Fixture(parent,"malformed")) {
            var catalog = Catalog(1);
            string path = Raw(fx.Home,fx.Prefs);
            string[] badFiles = {
                "{not json",
                "[]",
                "{\"schema\":1,\"schema\":1,\"title_id\":\"7952987A\",\"profile_id\":\"default\",\"entries\":{}}",
                "{\"schema\":1,\"title_id\":\"0000000000000000\",\"profile_id\":\"default\",\"entries\":{}}",
                "{\"schema\":1,\"title_id\":\"7952987A\",\"profile_id\":\"other\",\"entries\":{}}",
                "{\"schema\":1,\"title_id\":\"7952987A\",\"profile_id\":\"default\",\"entries\":{\"99\":{\"percent\":50,\"revision\":1}}}",
                "{\"schema\":1,\"title_id\":\"7952987A\",\"profile_id\":\"default\",\"entries\":{\"1\":{\"percent\":101,\"revision\":1}}}",
                "{\"schema\":1,\"title_id\":\"7952987A\",\"profile_id\":\"default\",\"entries\":{\"1\":{\"percent\":50,\"revision\":-1}}}",
                "{\"schema\":1,\"title_id\":\"7952987A\",\"profile_id\":\"default\",\"entries\":{\"1\":{\"percent\":50,\"revision\":1,\"unlocked_at_utc\":\"2026-12-26T20:00:00Z\"}}}",
                "{\"schema\":1,\"title_id\":\"7952987A\",\"profile_id\":\"default\",\"entries\":{\"1\":{\"percent\":\"50\",\"revision\":1}}}"
            };
            int index = 0;
            foreach (string bad in badFiles) {
                WriteRaw(path,bad);
                var loaded = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
                Need(loaded.Status == AchievementStoreStatus.Corrupt && loaded.Entries.Count == 0 && !loaded.Healthy,"malformed case " + index + " is refused");
                Need(File.Exists(loaded.CorruptCopyPath),"malformed case " + index + " preserves corrupt bytes");
                index++;
            }
        }
        using (var fx = Fixture(parent,"too-many")) {
            var catalog = Catalog(1,2);
            string path = Raw(fx.Home,fx.Prefs);
            var entries = new Dictionary<string,object>();
            for (int i = 1; i <= 257; i++) entries[i.ToString(CultureInfo.InvariantCulture)] = new Dictionary<string,object> { {"percent",1}, {"unlocked_at_utc",null}, {"last_observed_at_utc",null}, {"revision",1} };
            var doc = new Dictionary<string,object> { {"schema",1}, {"title_id",Title}, {"profile_id","default"}, {"updated_at_utc",null}, {"entries",entries} };
            WriteRaw(path,Files.Json.Serialize(doc));
            var loaded = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
            Need(loaded.Status == AchievementStoreStatus.Corrupt && loaded.Entries.Count == 0,"a file with 257 entries is refused");
        }
    }

    static void OptionalFieldsAndUnknownFields(string parent) {
        using (var fx = Fixture(parent,"optional")) {
            var catalog = Catalog(1);
            string path = Raw(fx.Home,fx.Prefs);
            string raw = "{\"schema\":1,\"title_id\":\"7952987A\",\"profile_id\":\"default\",\"unknown_top\":{\"x\":1},\"entries\":{\"1\":{\"percent\":40,\"revision\":2,\"unknown_entry\":\"ignored\"}}}";
            WriteRaw(path,raw);
            var loaded = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
            Need(loaded.Status == AchievementStoreStatus.Ok && loaded.Entries[1].Percent == 40 && loaded.Entries[1].Revision == 2,"known fields load; unknown fields are ignored");
            Need(loaded.Entries[1].UnlockedAtUtc == null && loaded.Entries[1].LastObservedAtUtc == null && loaded.UpdatedAtUtc == null,"missing optional dates are null");
            Need(!loaded.SeededQuietImport && loaded.QuietWindowStartedAtUtc == null,"quiet fields absent default to false/null");
            var next = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,60,"2026-12-26T20:00:00Z") },At(5));
            Need(next.Persisted && next.Accepted == 1 && next.Snapshot.Entries[1].Revision == 3 && next.Snapshot.UpdatedAtUtc == "2026-12-26T20:00:05Z","write after optional-field load sets the updated time and keeps revision monotonic");
            Need(!next.Snapshot.SeededQuietImport && next.Snapshot.QuietWindowStartedAtUtc == "2026-12-26T20:00:05Z","first accepted event on a quiet-less store starts the quiet window");
        }
    }

    static void Profiles(string parent) {
        string storage = Environment.GetEnvironmentVariable("COROQ_LAUNCHER_STORAGE");
        try {
            Environment.SetEnvironmentVariable("COROQ_LAUNCHER_STORAGE","1");
            using (var fx = Fixture(parent,"profiles")) {
                var catalog = Catalog(1);
                string defaultPath = Raw(fx.Home,fx.Prefs);
                Need(defaultPath == Path.Combine(fx.Home,"achievements","achievements.json") && AchievementsStore.Load(fx.Home,fx.Prefs,catalog).ProfileId == "default","no active profile uses home and default profile id");
                var one = PlayerProfiles.Create(fx.Prefs,fx.Home,"Synthetic One",PlayerProfiles.Player,null,null,At(0));
                var two = PlayerProfiles.Create(fx.Prefs,fx.Home,"Synthetic Two",PlayerProfiles.Player,null,null,At(0));
                Need(one != null && two != null && one.id != two.id,"two synthetic profiles exist");
                fx.Prefs.profile = one.id;
                string pathOne = Raw(fx.Home,fx.Prefs);
                Need(pathOne == Path.Combine(one.folder,"achievements","achievements.json"),"active profile path is profile.folder/achievements/achievements.json");
                var first = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,25) },At(1));
                Need(first.Persisted && first.Snapshot.ProfileId == one.id,"profile one write carries profile id");
                fx.Prefs.profile = two.id;
                string pathTwo = Raw(fx.Home,fx.Prefs);
                Need(pathTwo == Path.Combine(two.folder,"achievements","achievements.json"),"profile two has its own achievements path");
                Need(!File.Exists(pathTwo) && !File.Exists(defaultPath),"profile one write does not create profile two or default files");
                var second = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,60) },At(2));
                Need(second.Persisted && second.Snapshot.ProfileId == two.id && second.Snapshot.Entries[1].Percent == 60,"profile two starts independently");
                var loadOne = LoadFor(fx,one,catalog);
                var loadTwo = LoadFor(fx,two,catalog);
                Need(loadOne.Entries[1].Percent == 25 && loadTwo.Entries[1].Percent == 60,"profile files remain isolated");
                fx.Prefs.profile = null;
                var fallback = AchievementsStore.ApplyEvents(fx.Home,fx.Prefs,catalog,new[] { Ev(1,10) },At(3));
                Need(fallback.Persisted && fallback.Snapshot.ProfileId == "default" && LoadFirst(fx,catalog) == 10,"default profile writes home/achievements separately");
                Need(LoadFor(fx,one,catalog).Entries[1].Percent == 25 && LoadFor(fx,two,catalog).Entries[1].Percent == 60,"writing default leaves profile files untouched");
                string oneText = Text(pathOne);
                Need(oneText.Contains("\"profile_id\":\"" + one.id + "\""),"profile file stores the active profile id");
                // A copied profile file must not load as another profile.
                string pathTwoCopy = Path.Combine(Path.GetDirectoryName(pathTwo),"achievements.json");
                Directory.CreateDirectory(Path.GetDirectoryName(pathTwoCopy));
                File.Copy(pathOne,pathTwoCopy,true);
                fx.Prefs.profile = two.id;
                var mismatch = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
                Need(mismatch.Status == AchievementStoreStatus.Corrupt || mismatch.Status == AchievementStoreStatus.Recovered,"a profile-id mismatch is never accepted as profile two");
                if (mismatch.Status == AchievementStoreStatus.Recovered) Need(mismatch.Entries.Count == 0 || mismatch.Entries[1].Percent == 60,"mismatched primary is not used directly");
                Need(File.Exists(mismatch.CorruptCopyPath) && File.ReadAllBytes(mismatch.CorruptCopyPath).SequenceEqual(File.ReadAllBytes(pathOne)),"mismatched profile file bytes are preserved");
            }
        } finally {
            Environment.SetEnvironmentVariable("COROQ_LAUNCHER_STORAGE",storage);
        }
    }

    static AchievementSnapshot LoadFor(ReliabilityFixture fx,PlayerProfile profile,AchievementCatalog catalog) {
        fx.Prefs.profile = profile.id;
        return AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
    }
}
}
