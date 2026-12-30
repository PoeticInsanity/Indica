// Copyright (C) 2026 the Coroq contributors and Indica contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Text.RegularExpressions;

namespace Coroq {
// UI boundary for the offline achievements page. The storage layer owns AchievementSnapshot and the
// catalog provider supplies definitions; these minimal interfaces are implemented by test adapters in
// synthetic checks and can be satisfied by thin adapters at integration without the UI touching
// storage or production catalog data.
internal interface IAchievementsUiDefinition {
    int Id { get; }
    string Name { get; }
    string Description { get; }
    int Target { get; }
    bool Hidden { get; }
    string Category { get; }
    string SourceRef { get; }
}
internal interface IAchievementsUiCatalog {
    int Schema { get; }
    string TitleId { get; }
    IList<IAchievementsUiDefinition> Achievements { get; }
}
internal interface IAchievementsUiEntry {
    int Percent { get; }
    string UnlockedAtUtc { get; }
    string LastObservedAtUtc { get; }
    long Revision { get; }
}
internal interface IAchievementsUiSnapshot {
    string TitleId { get; }
    string ProfileId { get; }
    string Status { get; }
    string Health { get; }
    string Note { get; }
    IDictionary<int, IAchievementsUiEntry> Entries { get; }
}

internal enum AchievementsUiFilter { All = 0, InProgress = 1, Completed = 2, Locked = 3 }

internal sealed class AchievementsUiItem {
    internal int Id;
    internal string DisplayName;
    internal string DisplayDescription;
    internal bool Masked;
    internal bool Hidden;
    internal bool Revealed;
    internal bool Completed;
    internal bool InProgress;
    internal bool Locked;
    internal bool PercentValid;
    internal int Percent;
    internal string PercentText;
    internal string StatusText;
    internal string AutomationText;
    internal string ProgressAutomationText;
    internal bool HasUnlockedLine;
    internal bool DateKnown;
    internal string UnlockedText;
}

internal sealed class AchievementsUiModel {
    // All new keys added by the Achievements page, across every Locale.Codes locale.
    internal static readonly string[] Keys = {
        "achTitle", "achLocalNote", "achSummary", "achEmptyTitle", "achEmptyBody", "achNoProgressNote",
        "achFilterAll", "achFilterInProgress", "achFilterCompleted", "achFilterLocked", "achFilterCount", "achFilterEmpty", "achFilterName",
        "achStatusInProgress", "achStatusCompleted", "achStatusLocked", "achPercent", "achUnlockedOn", "achDateUnknown",
        "achHiddenTitle", "achHiddenDescription", "achDataWarning", "achItemAutomation", "achProgressName"
    };

    internal bool EmptyCatalog;
    internal bool CatalogInvalid;
    internal bool SnapshotMissing;
    internal bool HasLocalProgress;
    internal bool DataWarning;
    internal int Total;
    internal int Completed;
    internal int InProgress;
    internal int Locked;
    internal List<AchievementsUiItem> Items = new List<AchievementsUiItem>();
    internal List<AchievementsUiFilter> Filters = new List<AchievementsUiFilter>();
    internal string SummaryText;
    internal string NoProgressNote;
    internal string EmptyTitle;
    internal string EmptyBody;
    internal string DataWarningText;
    internal string Title;
    internal string LocalNote;

    internal double CompletionFraction { get { return Total <= 0 ? 0.0 : (double)Completed / Total; } }

    internal List<AchievementsUiItem> Filtered(AchievementsUiFilter filter) {
        var found = new List<AchievementsUiItem>();
        foreach (var item in Items) {
            if (filter == AchievementsUiFilter.All
                || filter == AchievementsUiFilter.InProgress && item.InProgress
                || filter == AchievementsUiFilter.Completed && item.Completed
                || filter == AchievementsUiFilter.Locked && item.Locked) found.Add(item);
        }
        return found;
    }

    internal int FilterCount(AchievementsUiFilter filter) {
        if (filter == AchievementsUiFilter.All) return Total;
        if (filter == AchievementsUiFilter.InProgress) return InProgress;
        if (filter == AchievementsUiFilter.Completed) return Completed;
        if (filter == AchievementsUiFilter.Locked) return Locked;
        return 0;
    }

    // `catalog` and `snapshot` are read-only inputs supplied by the launcher integration. The UI
    // never reads files, profiles, network or production catalog data on its own.
    internal static AchievementsUiModel Build(IAchievementsUiCatalog catalog,IAchievementsUiSnapshot snapshot,Locale locale,DateTime nowLocal) {
        var model = new AchievementsUiModel();
        model.Title = locale.T("achTitle");
        model.LocalNote = locale.T("achLocalNote");
        model.EmptyTitle = locale.T("achEmptyTitle");
        model.EmptyBody = locale.T("achEmptyBody");
        model.NoProgressNote = locale.T("achNoProgressNote");
        model.DataWarningText = locale.T("achDataWarning");
        model.SnapshotMissing = snapshot == null;
        string catalogTitle = catalog == null ? null : (catalog.TitleId ?? "").Trim();
        if (catalog == null || catalog.Schema != 1 || catalog.Achievements == null || catalog.Achievements.Count == 0) {
            model.EmptyCatalog = true;
            model.CatalogInvalid = catalog != null && (catalog.Schema != 1 || catalog.Achievements == null);
            if (model.CatalogInvalid) model.DataWarning = true;
            model.SummaryText = locale.T("achSummary",0,0);
            model.FinishFilters();
            return model;
        }
        if (catalogTitle.Length == 0) model.DataWarning = true;
        string snapshotTitle = snapshot == null ? null : (snapshot.TitleId ?? "").Trim();
        bool snapshotEmpty = snapshot == null || snapshot.Entries == null || snapshot.Entries.Count == 0;
        // A valid missing/empty snapshot may omit its title; anything with entries must match
        // the catalog's verified title id or its progress is ignored and warned about.
        bool titleMismatch = snapshot != null && !String.Equals(catalogTitle,snapshotTitle,StringComparison.OrdinalIgnoreCase)
            && !(snapshotTitle.Length == 0 && snapshotEmpty);
        if (titleMismatch) model.DataWarning = true;
        if (snapshot != null && (LooksUnhealthy(snapshot.Status) || LooksUnhealthy(snapshot.Health))) model.DataWarning = true;
        IDictionary<int, IAchievementsUiEntry> entries = snapshot == null || titleMismatch ? null : snapshot.Entries;
        var known = new HashSet<int>();
        foreach (var definition in catalog.Achievements) {
            if (definition == null || definition.Id <= 0 || !known.Add(definition.Id)) {
                model.DataWarning = true;
                continue;
            }
            IAchievementsUiEntry entry = null;
            if (entries != null && entries.TryGetValue(definition.Id,out entry) && entry == null) model.DataWarning = true;
            var item = Item(definition,entry,locale,nowLocal,ref model.DataWarning);
            model.Items.Add(item);
            model.Total++;
            if (item.Completed) model.Completed++;
            else if (item.InProgress) model.InProgress++;
            else model.Locked++;
        }
        if (entries != null) {
            foreach (int id in entries.Keys) {
                // Unknown IDs are never shown and never become fake achievements.
                if (!known.Contains(id)) model.DataWarning = true;
            }
        }
        model.EmptyCatalog = model.Total == 0;
        model.HasLocalProgress = model.Completed > 0 || model.InProgress > 0;
        model.SummaryText = locale.T("achSummary",model.Completed,model.Total);
        model.FinishFilters();
        return model;
    }

    void FinishFilters() {
        Filters = new List<AchievementsUiFilter>();
        if (Total == 0) return;
        Filters.Add(AchievementsUiFilter.All);
        Filters.Add(AchievementsUiFilter.InProgress);
        Filters.Add(AchievementsUiFilter.Completed);
        if (Locked > 0) Filters.Add(AchievementsUiFilter.Locked);
    }

    static AchievementsUiItem Item(IAchievementsUiDefinition definition,IAchievementsUiEntry entry,Locale locale,DateTime nowLocal,ref bool warning) {
        int raw = entry == null ? 0 : entry.Percent;
        bool valid = raw >= 0 && raw <= 100;
        if (!valid) warning = true;
        int percent = valid ? raw : 0;
        bool completed = valid && percent == 100;
        bool inProgress = valid && percent > 0 && percent < 100;
        bool locked = !completed && !inProgress;
        bool masked = definition.Hidden && !completed;
        var item = new AchievementsUiItem();
        item.Id = definition.Id;
        item.Hidden = definition.Hidden;
        item.Revealed = definition.Hidden && completed;
        item.Masked = masked;
        item.Completed = completed;
        item.InProgress = inProgress;
        item.Locked = locked;
        item.PercentValid = valid;
        item.Percent = percent;
        // Masked items keep only the generic localized copy; the original spoiler text is not
        // stored on the view item, so it cannot leak through any visual or automation property.
        item.DisplayName = masked ? locale.T("achHiddenTitle") : (definition.Name ?? "");
        item.DisplayDescription = masked ? locale.T("achHiddenDescription") : (definition.Description ?? "");
        item.PercentText = locale.T("achPercent",percent);
        item.StatusText = locale.T(completed ? "achStatusCompleted" : inProgress ? "achStatusInProgress" : "achStatusLocked");
        item.AutomationText = locale.T("achItemAutomation",item.DisplayName,item.PercentText,item.StatusText);
        item.ProgressAutomationText = locale.T("achProgressName",item.DisplayName,percent);
        item.HasUnlockedLine = completed;
        if (completed) {
            string unlocked = entry == null ? null : entry.UnlockedAtUtc;
            DateTime utc;
            if (String.IsNullOrWhiteSpace(unlocked)) {
                item.DateKnown = false;
                item.UnlockedText = locale.T("achDateUnknown");
            } else if (TryUnlockedUtc(unlocked,out utc)) {
                item.DateKnown = true;
                item.UnlockedText = locale.T("achUnlockedOn",locale.Day(utc.ToLocalTime(),nowLocal));
            } else {
                // A non-null but non-ISO/corrupt date is never guessed at or partially parsed.
                warning = true;
                item.DateKnown = false;
                item.UnlockedText = locale.T("achDateUnknown");
            }
        }
        return item;
    }

    static readonly Regex IsoUtc = new Regex(@"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{1,7})?(?:Z|[+-]\d{2}:\d{2})$",RegexOptions.CultureInvariant);

    static bool TryUnlockedUtc(string value,out DateTime utc) {
        utc = default(DateTime);
        if (String.IsNullOrWhiteSpace(value)) return false;
        string text = value.Trim();
        if (!IsoUtc.IsMatch(text)) return false;
        DateTime parsed;
        if (!DateTime.TryParse(text,CultureInfo.InvariantCulture,DateTimeStyles.AssumeUniversal | DateTimeStyles.AdjustToUniversal,out parsed)) return false;
        utc = DateTime.SpecifyKind(parsed,DateTimeKind.Utc);
        return true;
    }

    static bool LooksUnhealthy(string value) {
        if (String.IsNullOrWhiteSpace(value)) return false;
        string said = value.ToLowerInvariant();
        return said.IndexOf("error",StringComparison.Ordinal) >= 0 || said.IndexOf("corrupt",StringComparison.Ordinal) >= 0
            || said.IndexOf("unreadable",StringComparison.Ordinal) >= 0 || said.IndexOf("damaged",StringComparison.Ordinal) >= 0
            || said.IndexOf("failed",StringComparison.Ordinal) >= 0 || said.IndexOf("invalid",StringComparison.Ordinal) >= 0
            || said.IndexOf("refus",StringComparison.Ordinal) >= 0 || said.IndexOf("unrecover",StringComparison.Ordinal) >= 0
            || said.IndexOf("unsupported",StringComparison.Ordinal) >= 0 || said.IndexOf("newer",StringComparison.Ordinal) >= 0
            || said.IndexOf("schema",StringComparison.Ordinal) >= 0 || said.IndexOf("partial",StringComparison.Ordinal) >= 0
            || said.IndexOf("stale",StringComparison.Ordinal) >= 0 || said.IndexOf("truncated",StringComparison.Ordinal) >= 0
            || said.IndexOf("mismatch",StringComparison.Ordinal) >= 0 || said.IndexOf("denied",StringComparison.Ordinal) >= 0
            || said.IndexOf("recover",StringComparison.Ordinal) >= 0 || said.IndexOf("backup",StringComparison.Ordinal) >= 0
            || said.IndexOf("unknown",StringComparison.Ordinal) >= 0;
    }
}
}
