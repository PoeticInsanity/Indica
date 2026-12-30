// Copyright (C) 2026 the Coroq contributors and Indica contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Globalization;

namespace Coroq {
// Separate synthetic/derived local-completion record for ID 1000.
// It is never included in the 54-entry AchievementCatalog and never counts in
// base 54 progress or base gamerscore. Unlocked only when all 54 base entries
// are present in the local snapshot at exactly 100%. The unlock date is derived
// only when every base entry has a valid observed unlock date (latest one);
// otherwise it stays null (unknown), never invented. No LMB or unverified import.
internal sealed class AchievementCompletionRecord {
    internal int Id { get; set; }
    internal string Name { get; set; }
    internal string Description { get; set; }
    internal int Target { get; set; }
    internal bool Hidden { get; set; }
    internal string Category { get; set; }
    internal string SourceRef { get; set; }
    internal bool Derived { get; set; }
    internal bool Unlocked { get; set; }
    internal int CompletedBaseCount { get; set; }
    internal int TotalBaseCount { get; set; }
    internal string UnlockedAtUtc { get; set; }
    internal bool CountedInBase { get; set; }
}

internal static class AchievementsCompletion {
    internal const int TrophyId = AchievementsCatalogProvider.LocalCompletionId;
    internal const int Target = AchievementsCatalogProvider.LocalCompletionTarget;
    internal const string NameText = "King of Leonida";
    internal const string DescriptionText = "Unlock all 54 base achievements.";
    internal const string CatalogLine = "Suspect-2.0.0/engine/crates/suspect-hle/src/achievements/catalog.rs#L123 (sha256 b50c70e51ab3c7ea3fee2627194fa7ba096234820f2f2d22481ae711975ade26)";

    internal static AchievementCompletionRecord Definition() {
        return new AchievementCompletionRecord {
            Id = TrophyId,
            Name = NameText,
            Description = DescriptionText,
            Target = Target,
            Hidden = false,
            Category = String.Empty,
            SourceRef = CatalogLine,
            Derived = true,
            Unlocked = false,
            CompletedBaseCount = 0,
            TotalBaseCount = AchievementsCatalogProvider.BaseCount,
            UnlockedAtUtc = null,
            CountedInBase = false
        };
    }

    internal static AchievementCompletionRecord Derive(AchievementSnapshot snapshot) {
        AchievementCompletionRecord record = Definition();
        if (snapshot == null || snapshot.Entries == null
            || !String.Equals(snapshot.TitleId,AchievementsModel.TitleId,StringComparison.Ordinal)) return record;
        int completed = 0;
        bool allDatesKnown = true;
        DateTime latest = default(DateTime);
        string latestText = null;
        for (int id = 1; id <= AchievementsCatalogProvider.BaseCount; id++) {
            AchievementEntry entry;
            if (!snapshot.Entries.TryGetValue(id,out entry) || entry == null) {
                allDatesKnown = false;
                continue;
            }
            if (entry.Percent != 100) {
                allDatesKnown = false;
                continue;
            }
            completed++;
            DateTime when;
            if (!TryParseUtc(entry.UnlockedAtUtc,out when)) {
                allDatesKnown = false;
                continue;
            }
            if (latestText == null || when > latest) {
                latest = when;
                latestText = entry.UnlockedAtUtc;
            }
        }
        record.CompletedBaseCount = completed;
        record.Unlocked = completed == AchievementsCatalogProvider.BaseCount;
        record.UnlockedAtUtc = record.Unlocked && allDatesKnown && latestText != null ? latestText : null;
        return record;
    }

    static bool TryParseUtc(string text,out DateTime when) {
        when = default(DateTime);
        if (String.IsNullOrEmpty(text) || text.Length > 40 || text != text.Trim()) return false;
        if (DateTime.TryParseExact(text,"yyyy-MM-dd'T'HH:mm:ss'Z'",CultureInfo.InvariantCulture,
            DateTimeStyles.AssumeUniversal | DateTimeStyles.AdjustToUniversal,out when)) {
            when = DateTime.SpecifyKind(when,DateTimeKind.Utc);
            return true;
        }
        if (DateTime.TryParseExact(text,"yyyy-MM-dd'T'HH:mm:ss.FFFFFFF'Z'",CultureInfo.InvariantCulture,
            DateTimeStyles.AssumeUniversal | DateTimeStyles.AdjustToUniversal,out when)) {
            when = DateTime.SpecifyKind(when,DateTimeKind.Utc);
            return true;
        }
        return false;
    }
}
}
