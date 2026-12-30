// Copyright (C) 2026 the Coroq contributors and Indica contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;

namespace Coroq {
// Synthetic checks for the audited 54-entry production catalog provider,
// its credits/notices, the separate derived completion record (ID 1000), and
// installation of the catalog/snapshot providers into the dev-gated host.
// All storage operations use a disposable temp folder under the supplied root.
internal static class AchievementsCatalogChecks {
    const string ExpectedDigest = "df7792bdd95c95e4a8fbf8f108253dee632effda1e5418a2daf4c0c5196368b7";

    static void Need(bool ok,string what) {
        if (!ok) throw new InvalidOperationException("achievementsCatalog: " + what);
    }

    static string Hex(byte[] bytes) {
        var text = new StringBuilder(bytes.Length * 2);
        foreach (byte b in bytes) text.Append(b.ToString("x2",CultureInfo.InvariantCulture));
        return text.ToString();
    }

    static string Sha256Utf8(string text) {
        using (var sha = SHA256.Create()) return Hex(sha.ComputeHash(new UTF8Encoding(false,true).GetBytes(text)));
    }

    static int SourceLine(string sourceRef) {
        int at = sourceRef == null ? -1 : sourceRef.IndexOf("#L",StringComparison.Ordinal);
        Need(at >= 0,"every source_ref cites an audited catalog line");
        int end = at + 2;
        while (end < sourceRef.Length && sourceRef[end] >= '0' && sourceRef[end] <= '9') end++;
        int line = 0;
        Need(end > at + 2 && Int32.TryParse(sourceRef.Substring(at + 2,end - (at + 2)),NumberStyles.None,CultureInfo.InvariantCulture,out line),
            "source_ref line number is valid: " + sourceRef);
        return line;
    }

    static string Digest(AchievementCatalog catalog) {
        var rows = new List<string>();
        foreach (AchievementDefinition d in catalog.Achievements) {
            rows.Add(String.Join("\t",new[]{
                d.Id.ToString(CultureInfo.InvariantCulture),d.Name,d.Description,
                d.Target.ToString(CultureInfo.InvariantCulture),d.Hidden ? "1" : "0",
                SourceLine(d.SourceRef).ToString(CultureInfo.InvariantCulture)
            }));
        }
        return Sha256Utf8(String.Join("\n",rows.ToArray()));
    }

    static AchievementSnapshot Snapshot(params AchievementEntry[] unused) {
        return new AchievementSnapshot { TitleId = AchievementsModel.TitleId, ProfileId = "default", Status = AchievementStoreStatus.Ok, Health = AchievementStoreHealth.Healthy };
    }

    static AchievementSnapshot SnapshotAll(int count,int percent,int nullDateId = -1,int invalidDateId = -1,string maxDateId = null) {
        var s = new AchievementSnapshot { TitleId = AchievementsModel.TitleId, ProfileId = "default", Status = AchievementStoreStatus.Ok, Health = AchievementStoreHealth.Healthy };
        for (int id = 1; id <= count; id++) {
            string date = "2026-12-26T08:" + (id % 60).ToString("00",CultureInfo.InvariantCulture) + ":00Z";
            if (id == nullDateId) date = null;
            if (id == invalidDateId) date = "not-a-utc-date";
            if (maxDateId != null && id == count) date = maxDateId;
            s.Entries[id] = new AchievementEntry { Percent = percent, UnlockedAtUtc = percent == 100 ? date : null, LastObservedAtUtc = date, Revision = 1 };
        }
        return s;
    }

    internal static void Run(string root) {
        string parent = Path.Combine(root,"achievements-catalog");
        var previousCatalog = AchievementsUiHost.CatalogProvider;
        var previousSnapshot = AchievementsUiHost.SnapshotProvider;
        string previousGate = Environment.GetEnvironmentVariable(AchievementsUiHost.GateVariable);
        try {
            // 1. Catalog identity/fields/digest against audited source metadata.
            AchievementCatalog catalog = AchievementsCatalogProvider.Create();
            Need(catalog.Schema == AchievementsModel.SchemaVersion && catalog.TitleId == AchievementsModel.TitleId,"catalog schema/title id");
            Need(AchievementsCatalogProvider.BaseCount == 54 && catalog.Achievements.Count == 54,"exactly 54 base achievements");
            Need(catalog.Achievements.Select(a => a.Id).SequenceEqual(Enumerable.Range(1,54)),"base IDs are exactly 1..54 in order");
            Need(catalog.Achievements.All(a => !String.IsNullOrWhiteSpace(a.Name) && !String.IsNullOrWhiteSpace(a.Description) && a.Target > 0 && a.Category == String.Empty
                && a.SourceRef.Contains(AchievementsCatalogProvider.CatalogSha256) && a.SourceRef.StartsWith(AchievementsCatalogProvider.CatalogPath + "#L",StringComparison.Ordinal)),
                "all entries have non-empty audited clean-room text/target and source citation");
            Need(catalog.Achievements.All(a => a.Id != AchievementsCatalogProvider.LocalCompletionId && a.Id != 1000),"completion ID 1000 is not in the base catalog");
            int[] hidden = catalog.Achievements.Where(a => a.Hidden).Select(a => a.Id).ToArray();
            Need(hidden.SequenceEqual(new[]{1,2,3,4,5,6,7,8,9,10,11,12,45,46}),"hidden base IDs match audited evidence");
            Need(catalog.Achievements.Select(a => a.Target).Distinct().Count() == 17 && catalog.Achievements.Count(a => a.Target > 1) == 20
                && catalog.Achievements.Min(a => a.Target) == 1 && catalog.Achievements.Max(a => a.Target) == 250000,"base target/source evidence distribution (17 distinct; 20 > 1)");
            AchievementDefinition first = catalog.Achievements[0], gold = catalog.Achievements[11], last = catalog.Achievements[53];
            Need(first.Name == "Keys Arrival" && first.Description == "Complete the opening story sequence in Leonida." && first.Target == 1 && first.Hidden,"first audited row");
            Need(gold.Name == "Sunset Over Vice" && gold.Description == "Complete the main story finale." && gold.Target == 1 && gold.Hidden,"Gold story-finale row");
            Need(last.Name == "Scooter Duo" && last.Description == "Cruise 10 miles alongside your partner on scooters." && last.Target == 10 && !last.Hidden,"last audited base row");
            Need(Digest(catalog) == ExpectedDigest && Digest(catalog) == AchievementsCatalogProvider.ExpectedContentDigest,"all 54 rows match audited evidence content digest");
            Need(catalog.CreditsSourceRefs.Count >= 4 && catalog.NoticesSourceRefs.Count >= 4,"credits/notices source refs populated");
            string creditText = String.Join("\n",catalog.CreditsSourceRefs.Concat(catalog.NoticesSourceRefs).ToArray());
            Need(creditText.Contains("GPL-3.0-or-later") && creditText.Contains("larp-more-better v0.8.1") && creditText.Contains("larp-frontier")
                && creditText.Contains("clean-room English summaries") && creditText.Contains(AchievementsCatalogProvider.CatalogSha256)
                && creditText.Contains("not the game's own localized achievement text") && creditText.Contains("not live-game verified"),
                "credits/notices retain audited attribution and do not claim original game text/live verification");
            AchievementCatalog second = AchievementsCatalogProvider.Create();
            catalog.Achievements[0].Name = "MUTATED TEST NAME"; catalog.Achievements.Clear(); catalog.CreditsSourceRefs.Clear();
            Need(second.Achievements.Count == 54 && second.Achievements[0].Name == "Keys Arrival" && second.CreditsSourceRefs.Count >= 4,"provider returns fresh instances");

            // 2. Separate synthetic/derived completion record (ID 1000).
            AchievementCompletionRecord def = AchievementsCompletion.Definition();
            Need(def.Id == 1000 && def.Name == "King of Leonida" && def.Description == "Unlock all 54 base achievements." && def.Target == 54
                && !def.Hidden && def.Category == String.Empty && def.Derived && !def.Unlocked && !def.CountedInBase
                && def.TotalBaseCount == 54 && def.CompletedBaseCount == 0 && def.UnlockedAtUtc == null
                && def.SourceRef.Contains("#L123") && def.SourceRef.Contains(AchievementsCatalogProvider.CatalogSha256),"completion definition metadata");
            AchievementCompletionRecord none = AchievementsCompletion.Derive(null);
            Need(!none.Unlocked && none.CompletedBaseCount == 0 && none.UnlockedAtUtc == null,"null snapshot does not unlock completion");
            AchievementSnapshot partial = SnapshotAll(53,100);
            partial.Entries[1000] = new AchievementEntry { Percent = 100, UnlockedAtUtc = "2026-12-26T09:00:00Z", Revision = 1 };
            partial.Entries[999] = new AchievementEntry { Percent = 100, UnlockedAtUtc = "2026-12-26T09:00:00Z", Revision = 1 };
            AchievementCompletionRecord p = AchievementsCompletion.Derive(partial);
            Need(!p.Unlocked && p.CompletedBaseCount == 53 && p.UnlockedAtUtc == null && !p.CountedInBase,"53 base complete + synthetic ID 1000/unknown does not unlock completion");
            AchievementSnapshot all = SnapshotAll(54,100,nullDateId:-1,invalidDateId:-1,maxDateId:"2026-12-26T20:30:00.5Z");
            AchievementCompletionRecord full = AchievementsCompletion.Derive(all);
            Need(full.Unlocked && full.CompletedBaseCount == 54 && full.UnlockedAtUtc == "2026-12-26T20:30:00.5Z" && !full.CountedInBase,"all 54 complete unlocks derived ID 1000 with latest observed date");
            AchievementCompletionRecord noDate = AchievementsCompletion.Derive(SnapshotAll(54,100,nullDateId:17));
            Need(noDate.Unlocked && noDate.UnlockedAtUtc == null,"all complete with one unknown unlock date keeps derived completion date unknown");
            AchievementCompletionRecord badDate = AchievementsCompletion.Derive(SnapshotAll(54,100,invalidDateId:9));
            Need(badDate.Unlocked && badDate.UnlockedAtUtc == null,"all complete with one invalid unlock date keeps derived completion date unknown");
            AchievementCompletionRecord almost = AchievementsCompletion.Derive(SnapshotAll(54,99));
            Need(!almost.Unlocked && almost.CompletedBaseCount == 0 && almost.UnlockedAtUtc == null,"99 percent base entries do not unlock completion");
            var over = SnapshotAll(54,100);
            over.Entries[54].Percent = 150;
            AchievementCompletionRecord overRecord = AchievementsCompletion.Derive(over);
            Need(!overRecord.Unlocked && overRecord.CompletedBaseCount == 53,"percent outside 0..100 never counts as complete");
            var wrongTitle = SnapshotAll(54,100);
            wrongTitle.TitleId = "DEADBEEF";
            Need(!AchievementsCompletion.Derive(wrongTitle).Unlocked,"wrong title never unlocks derived completion");

            // 3. Provider installation + store/UI flow using disposable temp only.
            Directory.CreateDirectory(parent);
            string home = Path.Combine(parent,"integration-home");
            Directory.CreateDirectory(home);
            var prefs = new Preferences { data = Path.Combine(home,"data"), cache = Path.Combine(home,"cache") };
            var english = new Locale("en","en");
            var now = new DateTime(2026,12,26,22,0,0);
            AchievementsIntegration.Install(home,prefs);
            Need(AchievementsUiHost.CatalogProvider != null && AchievementsUiHost.SnapshotProvider != null,"Install populates UI host providers");
            IAchievementsUiCatalog uiCatalog = AchievementsUiHost.ReadCatalog();
            IAchievementsUiSnapshot uiMissing = AchievementsUiHost.ReadSnapshot();
            Need(uiCatalog != null && uiCatalog.Schema == 1 && uiCatalog.TitleId == AchievementsModel.TitleId && uiCatalog.Achievements.Count == 54,"installed UI catalog has 54 entries");
            Need(uiMissing != null && uiMissing.Status == "Missing" && uiMissing.Health == "Empty" && uiMissing.Entries.Count == 0,"missing local store is honest empty snapshot");
            AchievementsUiModel emptyModel = AchievementsUiModel.Build(uiCatalog,uiMissing,english,now);
            Need(!emptyModel.EmptyCatalog && emptyModel.Total == 54 && emptyModel.Completed == 0 && emptyModel.InProgress == 0 && emptyModel.Locked == 54
                && !emptyModel.HasLocalProgress && !emptyModel.DataWarning && emptyModel.Items.All(i => i.Percent == 0 && i.Locked),"missing store shows 54 locked honest empty progress without warning");
            Need(AchievementsIntegration.Completion(home,prefs) is AchievementCompletionRecord && !AchievementsIntegration.Completion(home,prefs).Unlocked,"missing store does not derive completion");

            AchievementCatalog storeCatalog = AchievementsCatalogProvider.Create();
            // 3a. All-54 first batch at 100 (previously earned save load): complete with unknown dates, derived trophy unlocked with unknown date.
            var events = new List<AchievementEvent>();
            for (int id = 1; id <= 54; id++) {
                events.Add(new AchievementEvent {
                    TitleId = AchievementsModel.TitleId,
                    AchievementId = id,
                    Percent = 100,
                    ObservedAtUtc = new DateTime(2026,12,26,10,0,0,DateTimeKind.Utc).AddMinutes(id).ToString("yyyy-MM-dd'T'HH:mm:ss'Z'",CultureInfo.InvariantCulture),
                    Source = AchievementsModel.SourceEngineLocal
                });
            }
            AchievementApplyResult applied = AchievementsStore.ApplyEvents(home,prefs,storeCatalog,events,new DateTime(2026,12,26,22,0,0,DateTimeKind.Utc));
            Need(applied.Persisted && applied.Accepted == 54 && applied.Ignored == 0 && applied.Rejected == 0 && applied.Snapshot.Entries.Count == 54,"synthetic local 54-event first-observation flow persists under temp home");
            Need(applied.Snapshot.SeededQuietImport == false && applied.Snapshot.QuietWindowStartedAtUtc == "2026-12-26T22:00:00Z","all-54 first batch starts the 60s quiet window at the synthetic clock");
            for (int id = 1; id <= 54; id++)
                Need(applied.Snapshot.Entries[id].Percent == 100 && applied.Snapshot.Entries[id].UnlockedAtUtc == null
                    && applied.Snapshot.Entries[id].LastObservedAtUtc != null,"first observed 100 is completion with unknown unlock date and observation time (" + id + ")");
            Need(File.Exists(AchievementsStore.PathFor(home,prefs)),"store file is under the disposable temp home");
            AchievementsIntegration.Install(home,prefs);
            IAchievementsUiSnapshot uiComplete = AchievementsUiHost.ReadSnapshot();
            Need(uiComplete != null && uiComplete.Status == "Ok" && uiComplete.Health == "Healthy" && uiComplete.Entries.Count == 54,"installed snapshot provider reads persisted local store");
            AchievementsUiModel fullModel = AchievementsUiModel.Build(AchievementsUiHost.ReadCatalog(),uiComplete,english,now);
            Need(!fullModel.EmptyCatalog && fullModel.Total == 54 && fullModel.Completed == 54 && fullModel.InProgress == 0 && fullModel.Locked == 0
                && fullModel.HasLocalProgress && !fullModel.DataWarning && fullModel.Items.Count == 54
                && fullModel.Filters.SequenceEqual(new[]{ AchievementsUiFilter.All,AchievementsUiFilter.InProgress,AchievementsUiFilter.Completed }),
                "54-complete store shows 54/54 without adding completion trophy to base count");
            Need(fullModel.Items[0].Hidden && fullModel.Items[0].Completed && fullModel.Items[0].Revealed && fullModel.Items[0].DisplayName == "Keys Arrival","completed hidden base entry reveals audited name");
            foreach (AchievementsUiItem item in fullModel.Items)
                Need(item.Completed && !item.DateKnown && item.UnlockedText == english.T("achDateUnknown"),"first-observation completions show unknown unlock dates, never invented dates");
            AchievementCompletionRecord derived = AchievementsIntegration.Completion(home,prefs);
            Need(derived.Unlocked && derived.CompletedBaseCount == 54 && derived.TotalBaseCount == 54 && !derived.CountedInBase && derived.UnlockedAtUtc == null,
                "all 54 first-observation completed entries derive separate ID 1000 trophy unlocked with unknown date, not counted base");
            Need(AchievementsUiHost.ReadCatalog().Achievements.Count == 54 && AchievementsUiHost.ReadCatalog().Achievements.All(a => a.Id <= 54),"installed catalog remains 54 base entries after completion");

            // 3b. Initial batch with already-complete + partial, replay, later new unlock, later first-seen 100, no backfill.
            string batchHome = Path.Combine(parent,"integration-batch-home");
            var batchPrefs = new Preferences { data = Path.Combine(batchHome,"data"), cache = Path.Combine(batchHome,"cache") };
            Directory.CreateDirectory(batchHome);
            var batchEvents = new List<AchievementEvent> {
                new AchievementEvent { TitleId = AchievementsModel.TitleId, AchievementId = 1, Percent = 100, ObservedAtUtc = "2026-12-27T20:00:00Z", Source = AchievementsModel.SourceEngineLocal, Sequence = 1 },
                new AchievementEvent { TitleId = AchievementsModel.TitleId, AchievementId = 2, Percent = 25, ObservedAtUtc = "2026-12-27T20:00:00Z", Source = AchievementsModel.SourceEngineLocal, Sequence = 2 },
                new AchievementEvent { TitleId = AchievementsModel.TitleId, AchievementId = 3, Percent = 100, ObservedAtUtc = "2026-12-27T20:00:00Z", Source = AchievementsModel.SourceEngineLocal, Sequence = 3 }
            };
            AchievementApplyResult batchFirst = AchievementsStore.ApplyEvents(batchHome,batchPrefs,storeCatalog,batchEvents,new DateTime(2026,12,27,20,0,1,DateTimeKind.Utc));
            Need(batchFirst.Persisted && batchFirst.Accepted == 3 && batchFirst.Rejected == 0 && batchFirst.Ignored == 0,"initial mixed batch accepted");
            Need(batchFirst.Snapshot.SeededQuietImport == false && batchFirst.Snapshot.QuietWindowStartedAtUtc == "2026-12-27T20:00:01Z","initial mixed batch starts the quiet window");
            Need(batchFirst.Snapshot.Entries[1].Percent == 100 && batchFirst.Snapshot.Entries[1].UnlockedAtUtc == null
                && batchFirst.Snapshot.Entries[3].Percent == 100 && batchFirst.Snapshot.Entries[3].UnlockedAtUtc == null,"already-complete initial IDs store 100 with unknown unlock dates");
            Need(batchFirst.Snapshot.Entries[2].Percent == 25 && batchFirst.Snapshot.Entries[2].UnlockedAtUtc == null,"partial initial ID stores progress without unlock date");
            var quietLater = AchievementsStore.ApplyEvents(batchHome,batchPrefs,storeCatalog,new[] {
                new AchievementEvent { TitleId = AchievementsModel.TitleId, AchievementId = 5, Percent = 100, ObservedAtUtc = "2026-12-27T20:00:30Z", Source = AchievementsModel.SourceEngineLocal, Sequence = 4 }
            },new DateTime(2026,12,27,20,0,31,DateTimeKind.Utc));
            Need(quietLater.Persisted && quietLater.Accepted == 1 && quietLater.Snapshot.SeededQuietImport == false
                && quietLater.Snapshot.QuietWindowStartedAtUtc == "2026-12-27T20:00:01Z"
                && quietLater.Snapshot.Entries[5].Percent == 100 && quietLater.Snapshot.Entries[5].UnlockedAtUtc == null
                && quietLater.Snapshot.Entries[5].LastObservedAtUtc == "2026-12-27T20:00:30Z",
                "fresh 100 inside the quiet window stores completion with unknown date and does not seed");
            var batchReplay = AchievementsStore.ApplyEvents(batchHome,batchPrefs,storeCatalog,batchEvents,new DateTime(2026,12,27,20,0,2,DateTimeKind.Utc));
            Need(!batchReplay.Persisted && batchReplay.Ignored == 3 && batchReplay.Snapshot.Entries[1].UnlockedAtUtc == null && batchReplay.Snapshot.Entries[3].UnlockedAtUtc == null,"replay ignores initial batch and never backfills unknown dates");
            var laterUnlock = AchievementsStore.ApplyEvents(batchHome,batchPrefs,storeCatalog,new[] {
                new AchievementEvent { TitleId = AchievementsModel.TitleId, AchievementId = 2, Percent = 100, ObservedAtUtc = "2026-12-27T20:05:00Z", Source = AchievementsModel.SourceEngineLocal, Sequence = 4 }
            },new DateTime(2026,12,27,20,5,1,DateTimeKind.Utc));
            Need(laterUnlock.Persisted && laterUnlock.Accepted == 1 && laterUnlock.Snapshot.SeededQuietImport == true
                && laterUnlock.Snapshot.QuietWindowStartedAtUtc == "2026-12-27T20:00:01Z"
                && laterUnlock.Snapshot.Entries[2].Percent == 100
                && laterUnlock.Snapshot.Entries[2].UnlockedAtUtc == "2026-12-27T20:05:00Z" && laterUnlock.Snapshot.Entries[2].LastObservedAtUtc == "2026-12-27T20:05:00Z",
                "later 100 for previously observed partial after the quiet window stores its observed unlock date and seeds");
            Need(laterUnlock.Snapshot.Entries[1].UnlockedAtUtc == null && laterUnlock.Snapshot.Entries[3].UnlockedAtUtc == null
                && laterUnlock.Snapshot.Entries[5].UnlockedAtUtc == null,"quiet-window completions stay unknown-dated after later unlock");
            var laterFirstSeen = AchievementsStore.ApplyEvents(batchHome,batchPrefs,storeCatalog,new[] {
                new AchievementEvent { TitleId = AchievementsModel.TitleId, AchievementId = 4, Percent = 100, ObservedAtUtc = "2026-12-27T20:06:00Z", Source = AchievementsModel.SourceEngineLocal, Sequence = 5 }
            },new DateTime(2026,12,27,20,6,1,DateTimeKind.Utc));
            Need(laterFirstSeen.Persisted && laterFirstSeen.Accepted == 1 && laterFirstSeen.Snapshot.SeededQuietImport == true
                && laterFirstSeen.Snapshot.Entries[4].Percent == 100
                && laterFirstSeen.Snapshot.Entries[4].UnlockedAtUtc == "2026-12-27T20:06:00Z" && laterFirstSeen.Snapshot.Entries[4].LastObservedAtUtc == "2026-12-27T20:06:00Z",
                "later fresh first-seen 100 after the quiet window stores its observed unlock date");
            var backfill = AchievementsStore.ApplyEvents(batchHome,batchPrefs,storeCatalog,new[] {
                new AchievementEvent { TitleId = AchievementsModel.TitleId, AchievementId = 5, Percent = 100, ObservedAtUtc = "2026-12-27T20:07:00Z", Source = AchievementsModel.SourceEngineLocal, Sequence = 6 }
            },new DateTime(2026,12,27,20,7,1,DateTimeKind.Utc));
            Need(!backfill.Persisted && backfill.Ignored == 1 && backfill.Snapshot.Entries[5].UnlockedAtUtc == null && backfill.Snapshot.Entries[5].LastObservedAtUtc == "2026-12-27T20:00:30Z",
                "later dated 100 never backfills a quiet-window first-seen completion");
            var replayUnlock = AchievementsStore.ApplyEvents(batchHome,batchPrefs,storeCatalog,new[] {
                new AchievementEvent { TitleId = AchievementsModel.TitleId, AchievementId = 2, Percent = 100, ObservedAtUtc = "2026-12-27T20:08:00Z", Source = AchievementsModel.SourceEngineLocal, Sequence = 7 }
            },new DateTime(2026,12,27,20,8,1,DateTimeKind.Utc));
            Need(!replayUnlock.Persisted && replayUnlock.Ignored == 1 && replayUnlock.Snapshot.Entries[2].UnlockedAtUtc == "2026-12-27T20:05:00Z","replayed completion preserves first observed unlock date");

            // 3c. Known-date transition path: partial observation then 100 unlock gives the transition date; derived trophy uses latest known date.
            string datedHome = Path.Combine(parent,"integration-dated-home");
            var datedPrefs = new Preferences { data = Path.Combine(datedHome,"data"), cache = Path.Combine(datedHome,"cache") };
            Directory.CreateDirectory(datedHome);
            var partialEvents = new List<AchievementEvent>();
            var unlockEvents = new List<AchievementEvent>();
            for (int id = 1; id <= 54; id++) {
                partialEvents.Add(new AchievementEvent {
                    TitleId = AchievementsModel.TitleId, AchievementId = id, Percent = 50,
                    ObservedAtUtc = new DateTime(2026,12,26,9,0,0,DateTimeKind.Utc).AddMinutes(id).ToString("yyyy-MM-dd'T'HH:mm:ss'Z'",CultureInfo.InvariantCulture),
                    Source = AchievementsModel.SourceEngineLocal
                });
                unlockEvents.Add(new AchievementEvent {
                    TitleId = AchievementsModel.TitleId, AchievementId = id, Percent = 100,
                    ObservedAtUtc = new DateTime(2026,12,26,10,0,0,DateTimeKind.Utc).AddMinutes(id).ToString("yyyy-MM-dd'T'HH:mm:ss'Z'",CultureInfo.InvariantCulture),
                    Source = AchievementsModel.SourceEngineLocal
                });
            }
            AchievementApplyResult partialApplied = AchievementsStore.ApplyEvents(datedHome,datedPrefs,storeCatalog,partialEvents,new DateTime(2026,12,26,23,0,0,DateTimeKind.Utc));
            Need(partialApplied.Persisted && partialApplied.Accepted == 54 && partialApplied.Snapshot.Entries.Values.All(e => e.UnlockedAtUtc == null),"partial baseline stores no unlock dates");
            AchievementApplyResult unlockApplied = AchievementsStore.ApplyEvents(datedHome,datedPrefs,storeCatalog,unlockEvents,new DateTime(2026,12,26,23,1,0,DateTimeKind.Utc));
            Need(unlockApplied.Persisted && unlockApplied.Accepted == 54 && unlockApplied.Snapshot.SeededQuietImport == true
                && unlockApplied.Snapshot.Entries.Values.All(e => e.Percent == 100 && e.UnlockedAtUtc != null),"post-window below-100-to-100 transitions store observed unlock dates");
            AchievementCompletionRecord datedCompletion = AchievementsCompletion.Derive(AchievementsStore.Load(datedHome,datedPrefs,storeCatalog));
            Need(datedCompletion.Unlocked && datedCompletion.CompletedBaseCount == 54 && !datedCompletion.CountedInBase
                && datedCompletion.UnlockedAtUtc == new DateTime(2026,12,26,10,54,0,DateTimeKind.Utc).ToString("yyyy-MM-dd'T'HH:mm:ss'Z'",CultureInfo.InvariantCulture),
                "all 54 known-dated transitions derive separate ID 1000 trophy with latest observed date, not counted base");

            // 4. Gated reopen mapping: production exact "1" baseline preserved; beta default on with explicit opt-out; others unchanged.
            Need(!AchievementsUiHost.GateFor(false,null,false) && !AchievementsUiHost.GateFor(false,"0",false) && !AchievementsUiHost.GateFor(false,"true",false)
                && AchievementsUiHost.GateFor(false,"1",false),"production gate stays exact \"1\" baseline");
            Need(AchievementsUiHost.GateFor(true,null,false) && !AchievementsUiHost.GateFor(true,null,true) && !AchievementsUiHost.GateFor(true,"0",false)
                && AchievementsUiHost.GateFor(true,"1",true) && !AchievementsUiHost.GateFor(true,"true",false),"beta default-on with explicit env/prefs opt-out");
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"0");
            Need(AchievementsUiHost.GateOn == false && Shell.ReopenTarget("achievements",null) == "library"
                && Shell.ReopenTarget("details",null,"achievements",2,false,true) == "library","gate 0 keeps legacy standalone and details achievements reopen off");
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
            Need(AchievementsUiHost.GateOn && Shell.ReopenTarget("achievements",null) == "library"
                && Shell.ReopenTarget("details",null,"achievements",2,true,true) == "achievements:2","gate 1 emits only the game-details achievements route, never standalone");
            Need(Shell.ReopenTarget("details",null,"achievements",2,true,false) == "library"
                && Shell.ReopenTarget("details",null,"achievements",-1,true,true) == "library"
                && Shell.ReopenTarget("details",null,"achievements",2,false,true) == "library","details achievements reopen requires gate, supported game availability and an index");
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,null);
            Need(AchievementsUiHost.GateOn == AchievementsUiHost.DefaultOn,"env absent matches build default (beta/RC on, production off)");
            Need(Shell.ReopenTarget("details",null,"achievements",2,AchievementsUiHost.GateOn,false) == "library","unsupported game tab never emits achievements route");
            Need(AchievementsUiHost.Enabled(new Preferences { achievementsOff = true }) == false && AchievementsUiHost.Enabled(new Preferences { achievementsOff = false }) == AchievementsUiHost.GateOn,
                "user opt-out disables achievements gate");
            Need(Shell.ReopenTarget("details",null,"mods",2) == "mods:2","existing Mods reopen route unchanged");
            Need(Shell.ReopenTarget("news",null) == "news" && Shell.ReopenTarget("help",null) == "help" && Shell.ReopenTarget("library",null) == "library","existing reopen pages unchanged");

            Console.WriteLine("achievementsCatalog: 54-entry audited clean-room catalog (IDs 1-54, targets/hidden/source digest), credits/notices attribution, separate derived completion ID 1000 (unlocked only when all 54 at 100%, never counted base), provider install + store/UI honest empty, 60s quiet-window unknown-date batches/restart anchor and seeded post-window fresh/partial dated flows, replay/no-backfill, details-only gated reopen mapping, no live data: PASS");
        } finally {
            AchievementsUiHost.CatalogProvider = previousCatalog;
            AchievementsUiHost.SnapshotProvider = previousSnapshot;
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,previousGate);
            try { if (Directory.Exists(parent)) Directory.Delete(parent,true); } catch (Exception) {}
        }
    }
}
}
