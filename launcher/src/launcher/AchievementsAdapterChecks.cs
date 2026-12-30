// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;

namespace Coroq {
internal static class AchievementsAdapterChecks {
    const string Title = AchievementsModel.TitleId;

    static void Need(bool ok,string what) {
        if (!ok) throw new InvalidOperationException("achievementsAdapter: " + what);
    }

    static void Throws(Action action,string what) {
        bool threw = false;
        try { action(); }
        catch (NotSupportedException) { threw = true; }
        Need(threw,what);
    }

    static AchievementDefinition Def(int id,string name,string description,int target = 100,bool hidden = false,string category = "synthetic-category",string sourceRef = "synthetic-ref") {
        return new AchievementDefinition {
            Id = id,
            Name = name,
            Description = description,
            Target = target,
            Hidden = hidden,
            Category = category,
            SourceRef = sourceRef
        };
    }

    static AchievementCatalog Catalog(params AchievementDefinition[] definitions) {
        var catalog = new AchievementCatalog { Schema = 1, TitleId = Title };
        foreach (AchievementDefinition definition in definitions) catalog.Achievements.Add(definition);
        return catalog;
    }

    static AchievementEntry Entry(int percent,string unlocked = null,string last = null,int revision = 1) {
        return new AchievementEntry {
            Percent = percent,
            UnlockedAtUtc = unlocked,
            LastObservedAtUtc = last,
            Revision = revision
        };
    }

    static AchievementSnapshot Snapshot(AchievementStoreStatus status,AchievementStoreHealth health,string note = null) {
        return new AchievementSnapshot {
            TitleId = Title,
            ProfileId = "default",
            Status = status,
            Health = health,
            Note = note
        };
    }

    static DateTime Noon {
        get { return new DateTime(2026,12,26,12,0,0,DateTimeKind.Local); }
    }

    internal static void Run() {
        NullsAndCatalogMapping();
        SnapshotMapping();
        BuildUiModelMapping();
        NullAndEmptyStates();
        StatusAndHealthMapping();
        UnknownAndNullCatalogAndEntryWarnings();
        Console.WriteLine("achievementsAdapter: catalog/snapshot field/order/null/read-only mapping, missing/empty honest states, all status/health warning mappings, unknown/null definitions and entries warned/ignored without fabricated progress or dates: PASS");
    }

    static void NullsAndCatalogMapping() {
        Need(AchievementsAdapter.ToUiCatalog(null) == null,"null catalog maps to null");
        Need(AchievementsAdapter.ToUiSnapshot(null) == null,"null snapshot maps to null");

        var first = Def(900003,"Synthetic First","Synthetic first description",100,true,"synthetic-a","ref-a");
        var second = Def(900001,"Synthetic Second",null,150,false,null,"ref-b");
        var third = Def(900002,"Synthetic Third","Synthetic third description",100,true,"synthetic-c","ref-c");
        var catalog = Catalog(first,null,second,third);
        catalog.Schema = 7;
        catalog.TitleId = "synthetic-title";
        IAchievementsUiCatalog ui = AchievementsAdapter.ToUiCatalog(catalog);
        Need(ui != null && ui.Schema == 7 && ui.TitleId == "synthetic-title","schema and title are preserved without normalization");
        Need(ui.Achievements != null && ui.Achievements.Count == 4,"catalog list count is preserved");
        Need(ui.Achievements[0] != null && ui.Achievements[0].Id == 900003 && ui.Achievements[0].Name == "Synthetic First"
            && ui.Achievements[0].Description == "Synthetic first description" && ui.Achievements[0].Target == 100
            && ui.Achievements[0].Hidden && ui.Achievements[0].Category == "synthetic-a" && ui.Achievements[0].SourceRef == "ref-a","first definition maps every field");
        Need(ui.Achievements[1] == null,"null definition is preserved rather than fabricated");
        Need(ui.Achievements[2] != null && ui.Achievements[2].Id == 900001 && ui.Achievements[2].Name == "Synthetic Second"
            && ui.Achievements[2].Description == null && ui.Achievements[2].Target == 150
            && !ui.Achievements[2].Hidden && ui.Achievements[2].Category == null && ui.Achievements[2].SourceRef == "ref-b","second definition preserves null strings and target");
        Need(ui.Achievements[3] != null && ui.Achievements[3].Id == 900002 && ui.Achievements[3].Name == "Synthetic Third"
            && ui.Achievements[3].Hidden && ui.Achievements[3].Category == "synthetic-c" && ui.Achievements[3].SourceRef == "ref-c","third definition is at the original order");
        Need(ui.Achievements.Select(x => x == null ? (int?)null : x.Id).SequenceEqual(new int?[] { 900003,null,900001,900002 }),"catalog order is preserved exactly");
        Need(ui.Achievements.IsReadOnly,"catalog list wrapper is read-only");
        Throws(delegate { ui.Achievements.Add(null); },"catalog list refuses Add");
        Throws(delegate { ui.Achievements[0] = null; },"catalog list refuses indexer assignment");
        Throws(delegate { ui.Achievements.RemoveAt(0); },"catalog list refuses RemoveAt");
        Need(catalog.Achievements.Count == 4 && catalog.Achievements[0] == first,"wrapper never mutates the source catalog list");

        var nullList = new AchievementCatalog { Achievements = null };
        IAchievementsUiCatalog nullListUi = AchievementsAdapter.ToUiCatalog(nullList);
        Need(nullListUi != null && nullListUi.Achievements == null,"null catalog achievement list is preserved, not replaced with fake definitions");
    }

    static void SnapshotMapping() {
        var snapshot = new AchievementSnapshot {
            TitleId = Title,
            ProfileId = "profile-synthetic",
            UpdatedAtUtc = "2026-12-26T20:00:00Z",
            Status = AchievementStoreStatus.Recovered,
            Health = AchievementStoreHealth.Recovered,
            Note = "synthetic recovery note"
        };
        snapshot.Entries[900003] = Entry(100,"2026-12-26T20:00:00Z","2026-12-26T20:05:00Z",4);
        snapshot.Entries[900001] = null;
        snapshot.Entries[900002] = Entry(40,null,null,2);
        IAchievementsUiSnapshot ui = AchievementsAdapter.ToUiSnapshot(snapshot);
        Need(ui != null,"snapshot maps to a wrapper");
        Need(ui.TitleId == Title && ui.ProfileId == "profile-synthetic" && ui.Status == "Recovered" && ui.Health == "Recovered" && ui.Note == "synthetic recovery note","snapshot scalar fields, status and health map exactly");
        Need(ui.Entries != null && ui.Entries.Count == 3,"snapshot entries count is preserved");
        Need(ui.Entries.Keys.SequenceEqual(new[] { 900001,900002,900003 }),"snapshot entry keys and order are preserved");
        Need(ui.Entries.ContainsKey(900001) && ui.Entries[900001] == null,"null entry is preserved rather than fabricated");
        IAchievementsUiEntry completed = ui.Entries[900003];
        Need(completed != null && completed.Percent == 100 && completed.UnlockedAtUtc == "2026-12-26T20:00:00Z"
            && completed.LastObservedAtUtc == "2026-12-26T20:05:00Z" && completed.Revision == 4L,"completed entry maps every field");
        IAchievementsUiEntry progress = ui.Entries[900002];
        Need(progress != null && progress.Percent == 40 && progress.UnlockedAtUtc == null
            && progress.LastObservedAtUtc == null && progress.Revision == 2L,"progress entry preserves null dates and revision as long");
        IAchievementsUiEntry found;
        Need(ui.Entries.TryGetValue(900001,out found) && found == null,"TryGetValue preserves a present null entry");
        Need(!ui.Entries.TryGetValue(999999,out found) && found == null,"TryGetValue does not fabricate missing entries");
        Need(ui.Entries.IsReadOnly,"snapshot entries wrapper is read-only");
        Throws(delegate { ui.Entries[900002] = null; },"snapshot entries refuse indexer assignment");
        Throws(delegate { ui.Entries.Add(900010,null); },"snapshot entries refuse Add");
        Throws(delegate { ui.Entries.Remove(900002); },"snapshot entries refuse Remove");
        Need(ui.Entries.Keys.IsReadOnly && ui.Entries.Values.IsReadOnly,"entry keys and values collections are read-only");
        Need(snapshot.Entries.Count == 3 && snapshot.Entries[900002].Percent == 40,"wrapper never mutates the source snapshot entries");

        var nullEntries = new AchievementSnapshot { Status = AchievementStoreStatus.Ok, Health = AchievementStoreHealth.Healthy };
        nullEntries.Entries = null;
        Need(AchievementsAdapter.ToUiSnapshot(nullEntries).Entries == null,"null snapshot entries map to null, not fabricated entries");
        var emptyEntries = new AchievementSnapshot { Status = AchievementStoreStatus.Missing, Health = AchievementStoreHealth.Empty };
        IAchievementsUiSnapshot emptyUi = AchievementsAdapter.ToUiSnapshot(emptyEntries);
        Need(emptyUi.Entries != null && emptyUi.Entries.Count == 0,"empty snapshot entries remain an empty dictionary");
    }

    static void BuildUiModelMapping() {
        var locale = new Locale("en");
        var first = Def(900003,"Synthetic Completed","Synthetic completed description",100,false);
        var second = Def(900001,"SECRET LOCKED NAME","SECRET LOCKED DESCRIPTION",100,true);
        var third = Def(900002,"SECRET COMPLETED NAME","SECRET COMPLETED DESCRIPTION",100,true);
        var catalog = Catalog(first,second,third);
        var snapshot = Snapshot(AchievementStoreStatus.Ok,AchievementStoreHealth.Healthy);
        snapshot.Entries[900003] = Entry(100,"2026-12-26T20:00:00Z","2026-12-26T20:05:00Z",3);
        snapshot.Entries[900001] = Entry(0,null,null,1);
        snapshot.Entries[900002] = Entry(100,null,null,1);
        AchievementsUiModel model = AchievementsAdapter.BuildUiModel(catalog,snapshot,locale,Noon);
        Need(model != null && !model.EmptyCatalog && !model.SnapshotMissing && !model.DataWarning,"full model is present, healthy and not empty");
        Need(model.Total == 3 && model.Completed == 2 && model.InProgress == 0 && model.Locked == 1 && model.HasLocalProgress,"full model counts come only from stored progress");
        Need(model.Items.Count == 3 && model.Items.Select(x => x.Id).SequenceEqual(new[] { 900003,900001,900002 }),"UI items follow catalog order");
        AchievementsUiItem completed = model.Items[0];
        Need(completed.Completed && completed.Percent == 100 && completed.PercentValid && completed.DateKnown && !String.IsNullOrEmpty(completed.UnlockedText)
            && completed.UnlockedText != locale.T("achDateUnknown"),"known unlock date is shown for completed progress");
        AchievementsUiItem lockedHidden = model.Items[1];
        Need(lockedHidden.Hidden && lockedHidden.Masked && lockedHidden.Locked && !lockedHidden.Completed && lockedHidden.Percent == 0 && !lockedHidden.DateKnown
            && lockedHidden.DisplayName == locale.T("achHiddenTitle") && lockedHidden.DisplayDescription == locale.T("achHiddenDescription")
            && lockedHidden.DisplayName.IndexOf("SECRET",StringComparison.Ordinal) < 0 && lockedHidden.DisplayDescription.IndexOf("SECRET",StringComparison.Ordinal) < 0
            && lockedHidden.AutomationText.IndexOf("SECRET",StringComparison.Ordinal) < 0,"hidden locked definition is masked without spoiler leakage");
        AchievementsUiItem completedHidden = model.Items[2];
        Need(completedHidden.Hidden && completedHidden.Revealed && !completedHidden.Masked && completedHidden.Completed && completedHidden.Percent == 100
            && completedHidden.DisplayName == "SECRET COMPLETED NAME" && completedHidden.DisplayDescription == "SECRET COMPLETED DESCRIPTION"
            && !completedHidden.DateKnown && completedHidden.UnlockedText == locale.T("achDateUnknown"),"completed hidden definition is revealed with an honest unknown date");
        Need(completedHidden.UnlockedText.IndexOf("2026",StringComparison.Ordinal) < 0,"unknown unlock date is never invented");

        AchievementsUiModel direct = AchievementsUiModel.Build(AchievementsAdapter.ToUiCatalog(catalog),AchievementsAdapter.ToUiSnapshot(snapshot),locale,Noon);
        Need(direct.Total == model.Total && direct.Completed == model.Completed && direct.InProgress == model.InProgress && direct.Locked == model.Locked
            && direct.DataWarning == model.DataWarning && direct.EmptyCatalog == model.EmptyCatalog && direct.SnapshotMissing == model.SnapshotMissing
            && direct.Items.Count == model.Items.Count && direct.SummaryText == model.SummaryText,"BuildUiModel matches UI Build over the wrappers");
    }

    static void NullAndEmptyStates() {
        var locale = new Locale("en");
        var catalog = Catalog(Def(900001,"Synthetic One","Synthetic one description"),Def(900002,"Synthetic Two","Synthetic two description",100,true));
        AchievementsUiModel nullSnapshot = AchievementsAdapter.BuildUiModel(catalog,null,locale,Noon);
        Need(nullSnapshot.SnapshotMissing && !nullSnapshot.EmptyCatalog && !nullSnapshot.DataWarning,"missing snapshot is honest and not a data warning");
        Need(nullSnapshot.Total == 2 && nullSnapshot.Completed == 0 && nullSnapshot.InProgress == 0 && nullSnapshot.Locked == 2 && !nullSnapshot.HasLocalProgress,"missing snapshot fabricates no progress or completion");
        Need(nullSnapshot.Items.Count == 2 && nullSnapshot.Items.All(i => !i.Completed && !i.InProgress && i.Locked && i.Percent == 0 && i.PercentValid && !i.HasUnlockedLine && !i.DateKnown && i.UnlockedText == null),"missing snapshot items stay locked at zero with no invented dates");

        var emptySnapshot = Snapshot(AchievementStoreStatus.Missing,AchievementStoreHealth.Empty);
        AchievementsUiModel empty = AchievementsAdapter.BuildUiModel(catalog,emptySnapshot,locale,Noon);
        Need(!empty.SnapshotMissing && !empty.EmptyCatalog && !empty.DataWarning && empty.Total == 2 && empty.Completed == 0 && empty.InProgress == 0 && empty.Locked == 2 && !empty.HasLocalProgress,"empty stored snapshot is honest zero progress without warning");
        Need(empty.Items.Count == 2 && empty.Items.All(i => !i.Completed && !i.InProgress && i.Locked && i.Percent == 0 && !i.DateKnown),"empty snapshot fabricates no progress or dates");

        var nullEntries = Snapshot(AchievementStoreStatus.Missing,AchievementStoreHealth.Empty);
        nullEntries.Entries = null;
        AchievementsUiModel nullEntriesModel = AchievementsAdapter.BuildUiModel(catalog,nullEntries,locale,Noon);
        Need(!nullEntriesModel.SnapshotMissing && !nullEntriesModel.DataWarning && nullEntriesModel.Total == 2 && nullEntriesModel.Completed == 0 && nullEntriesModel.Locked == 2 && !nullEntriesModel.HasLocalProgress,"null entries map honestly to no progress");

        AchievementsUiModel none = AchievementsAdapter.BuildUiModel(null,null,locale,Noon);
        Need(none.EmptyCatalog && none.SnapshotMissing && !none.DataWarning && none.Total == 0 && none.Completed == 0 && none.Items.Count == 0 && none.Filters.Count == 0 && !none.HasLocalProgress,"null catalog and snapshot give honest empty state");
        AchievementsUiModel noCatalog = AchievementsAdapter.BuildUiModel(null,emptySnapshot,locale,Noon);
        Need(noCatalog.EmptyCatalog && !noCatalog.SnapshotMissing && !noCatalog.DataWarning && noCatalog.Total == 0 && noCatalog.Items.Count == 0 && !noCatalog.HasLocalProgress,"null catalog with snapshot stays empty without fabricated items");
    }

    static void StatusAndHealthMapping() {
        var locale = new Locale("en");
        var catalog = Catalog(Def(900001,"Synthetic Status","Synthetic status description"));
        var statuses = new Dictionary<AchievementStoreStatus,bool> {
            { AchievementStoreStatus.Missing,false },
            { AchievementStoreStatus.Ok,false },
            { AchievementStoreStatus.Recovered,true },
            { AchievementStoreStatus.UnsupportedSchema,true },
            { AchievementStoreStatus.Corrupt,true },
            { AchievementStoreStatus.Refused,true },
            { AchievementStoreStatus.WriteFailed,true }
        };
        foreach (AchievementStoreStatus status in Enum.GetValues(typeof(AchievementStoreStatus))) {
            Need(statuses.ContainsKey(status),"every status enum value is tested: " + status);
            var snapshot = Snapshot(status,AchievementStoreHealth.Healthy);
            IAchievementsUiSnapshot ui = AchievementsAdapter.ToUiSnapshot(snapshot);
            Need(ui.Status == status.ToString(),"status string maps exactly: " + status);
            AchievementsUiModel model = AchievementsAdapter.BuildUiModel(catalog,snapshot,locale,Noon);
            Need(model.DataWarning == statuses[status],"status warning matches UI unhealthy list: " + status + " -> " + model.DataWarning);
        }
        var healths = new Dictionary<AchievementStoreHealth,bool> {
            { AchievementStoreHealth.Empty,false },
            { AchievementStoreHealth.Healthy,false },
            { AchievementStoreHealth.Recovered,true },
            { AchievementStoreHealth.Unsupported,true },
            { AchievementStoreHealth.Corrupt,true },
            { AchievementStoreHealth.Refused,true }
        };
        foreach (AchievementStoreHealth health in Enum.GetValues(typeof(AchievementStoreHealth))) {
            Need(healths.ContainsKey(health),"every health enum value is tested: " + health);
            var snapshot = Snapshot(AchievementStoreStatus.Ok,health);
            IAchievementsUiSnapshot ui = AchievementsAdapter.ToUiSnapshot(snapshot);
            Need(ui.Health == health.ToString(),"health string maps exactly: " + health);
            AchievementsUiModel model = AchievementsAdapter.BuildUiModel(catalog,snapshot,locale,Noon);
            Need(model.DataWarning == healths[health],"health warning matches UI unhealthy list: " + health + " -> " + model.DataWarning);
        }
    }

    static void UnknownAndNullCatalogAndEntryWarnings() {
        var locale = new Locale("en");
        var knownOne = Def(900001,"Synthetic Known One","Synthetic known one description");
        var knownTwo = Def(900002,"Synthetic Known Two","Synthetic known two description");
        var catalog = Catalog(knownOne,null,knownTwo);
        var snapshot = Snapshot(AchievementStoreStatus.Ok,AchievementStoreHealth.Healthy);
        snapshot.Entries[900001] = Entry(40,null,null,2);
        snapshot.Entries[900002] = null;
        snapshot.Entries[999999] = Entry(100,"2026-12-26T20:00:00Z","2026-12-26T20:00:00Z",1);

        IAchievementsUiCatalog uiCatalog = AchievementsAdapter.ToUiCatalog(catalog);
        IAchievementsUiSnapshot uiSnapshot = AchievementsAdapter.ToUiSnapshot(snapshot);
        Need(uiCatalog.Achievements.Count == 3 && uiCatalog.Achievements[1] == null,"null catalog definition is preserved to UI");
        Need(uiSnapshot.Entries.Count == 3 && uiSnapshot.Entries[999999].Percent == 100 && uiSnapshot.Entries[999999].UnlockedAtUtc == "2026-12-26T20:00:00Z"
            && uiSnapshot.Entries[900002] == null,"unknown extra entry and null entry are preserved to UI wrappers");
        AchievementsUiModel model = AchievementsAdapter.BuildUiModel(catalog,snapshot,locale,Noon);
        Need(model.DataWarning,"unknown ID/null definition/null entry produce the UI data warning");
        Need(model.Total == 2 && model.Items.Count == 2 && model.Items.Select(i => i.Id).SequenceEqual(new[] { 900001,900002 }),"unknown IDs are ignored and never fabricated as items");
        Need(model.Completed == 0 && model.InProgress == 1 && model.Locked == 1 && model.HasLocalProgress,"unknown completed ID never contributes to completion count");
        Need(model.Items[0].Id == 900001 && model.Items[0].Percent == 40 && model.Items[0].InProgress && !model.Items[0].Completed,"known progress survives unknown entries");
        Need(model.Items[1].Id == 900002 && model.Items[1].Locked && model.Items[1].Percent == 0 && !model.Items[1].DateKnown && model.Items[1].UnlockedText == null,"null entry stays zero progress with no fabricated date");

        var noListCatalog = new AchievementCatalog { Achievements = null };
        IAchievementsUiCatalog noListUi = AchievementsAdapter.ToUiCatalog(noListCatalog);
        Need(noListUi.Achievements == null,"null catalog list preserved to UI wrapper");
        AchievementsUiModel noListModel = AchievementsAdapter.BuildUiModel(noListCatalog,snapshot,locale,Noon);
        Need(noListModel.EmptyCatalog && noListModel.CatalogInvalid && noListModel.DataWarning && noListModel.Total == 0 && noListModel.Items.Count == 0,"null catalog list warns and shows no fabricated items");
    }
}
}
