// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;

namespace Coroq {
internal static class AchievementsModel {
    internal const string TitleId = "7952987A";
    internal const string DefaultProfileId = "default";
    internal const string SourceEngineLocal = "engine_local";
    internal const int SchemaVersion = 1;
    internal const int MaxEntries = 256;
    internal const int MaxFileBytes = 1024 * 1024;
}

internal sealed class AchievementDefinition {
    public int Id { get; set; }
    public string Name { get; set; }
    public string Description { get; set; }
    public int Target { get; set; }
    public bool Hidden { get; set; }
    public string Category { get; set; }
    public string SourceRef { get; set; }
}

internal sealed class AchievementCatalog {
    public int Schema { get; set; }
    public string TitleId { get; set; }
    public List<AchievementDefinition> Achievements { get; set; }
    public List<string> CreditsSourceRefs { get; set; }
    public List<string> NoticesSourceRefs { get; set; }

    public AchievementCatalog() {
        Schema = AchievementsModel.SchemaVersion;
        TitleId = AchievementsModel.TitleId;
        Achievements = new List<AchievementDefinition>();
        CreditsSourceRefs = new List<string>();
        NoticesSourceRefs = new List<string>();
    }
}

internal sealed class AchievementEvent {
    public string TitleId { get; set; }
    public int AchievementId { get; set; }
    public int Percent { get; set; }
    public string ObservedAtUtc { get; set; }
    public long? Sequence { get; set; }
    public string Source { get; set; }
}

internal sealed class AchievementEntry {
    public int Percent { get; set; }
    public string UnlockedAtUtc { get; set; }
    public string LastObservedAtUtc { get; set; }
    public int Revision { get; set; }
}

internal enum AchievementStoreStatus {
    Missing,
    Ok,
    Recovered,
    UnsupportedSchema,
    Corrupt,
    Refused,
    WriteFailed
}

internal enum AchievementStoreHealth {
    Empty,
    Healthy,
    Recovered,
    Unsupported,
    Corrupt,
    Refused
}

internal sealed class AchievementSnapshot {
    public string TitleId { get; set; }
    public string ProfileId { get; set; }
    public string UpdatedAtUtc { get; set; }
    public SortedDictionary<int, AchievementEntry> Entries { get; set; }
    public AchievementStoreStatus Status { get; set; }
    public AchievementStoreHealth Health { get; set; }
    public string Note { get; set; }
    public string CorruptCopyPath { get; set; }
    public bool SeededQuietImport { get; set; }
    public string QuietWindowStartedAtUtc { get; set; }

    public bool Healthy {
        get {
            return Health == AchievementStoreHealth.Empty || Health == AchievementStoreHealth.Healthy || Health == AchievementStoreHealth.Recovered;
        }
    }

    public AchievementSnapshot() {
        TitleId = AchievementsModel.TitleId;
        ProfileId = AchievementsModel.DefaultProfileId;
        Entries = new SortedDictionary<int, AchievementEntry>();
    }
}

internal sealed class AchievementApplyResult {
    public AchievementSnapshot Snapshot { get; set; }
    public int Accepted { get; set; }
    public int Ignored { get; set; }
    public int Rejected { get; set; }
    public bool Persisted { get; set; }
    public string Error { get; set; }
    public string Note { get; set; }
}
}
