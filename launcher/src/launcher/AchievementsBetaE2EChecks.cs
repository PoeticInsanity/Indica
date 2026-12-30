// Copyright (C) 2026 the Coroq contributors and Indica contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;

namespace Coroq {
// Synthetic E2E harness (called by the E2E orchestrator with
// disposable temp directories only). Runs the real bridge Pump + verified
// store load + derived completion and prints a stable summary for the
// orchestrator. It never starts a game, UI, network or touches live data.
internal static class AchievementsBetaE2EChecks {
    static void Need(bool ok, string what) {
        if (!ok) throw new InvalidOperationException("achievementsBetaE2E: " + what);
    }

    internal static void Run(string unusedRoot, string unusedHome) {
        string dir = Environment.GetEnvironmentVariable("INDICA_BETA_E2E_DIR");
        Need(!String.IsNullOrEmpty(dir) && Path.IsPathRooted(dir),"INDICA_BETA_E2E_DIR must be an absolute disposable temp directory");
        dir = Path.GetFullPath(dir);
        string home = Path.Combine(dir,"home");
        string data = Path.Combine(dir,"data");
        string activeFolder = Environment.GetEnvironmentVariable("INDICA_BETA_E2E_PROFILE_FOLDER");
        Directory.CreateDirectory(home);
        Directory.CreateDirectory(data);
        var prefs = new Preferences { onboarded = true, language = "en", data = data, cache = Path.Combine(dir,"cache") };
        if (!String.IsNullOrEmpty(activeFolder)) {
            string folder = Path.GetFullPath(activeFolder);
            Directory.CreateDirectory(folder);
            string profileId = Environment.GetEnvironmentVariable("INDICA_BETA_E2E_PROFILE_ID");
            if (String.IsNullOrEmpty(profileId)) profileId = "aaaaaaaaaaaa";
            var profile = new PlayerProfile {
                id = profileId, name = "Synthetic E2E", kind = PlayerProfiles.Player,
                folder = folder, created = 0
            };
            prefs.profiles = new List<PlayerProfile> { profile };
            prefs.profile = profile.id;
            prefs.data = Path.Combine(folder,"data");
        }
        AchievementCatalog catalog = AchievementsCatalogProvider.Create();
        DateTime now = DateTime.UtcNow;
        string nowText = Environment.GetEnvironmentVariable("INDICA_BETA_E2E_NOW");
        if (!String.IsNullOrEmpty(nowText)) {
            DateTime parsed;
            Need(DateTime.TryParse(nowText,CultureInfo.InvariantCulture,DateTimeStyles.AssumeUniversal | DateTimeStyles.AdjustToUniversal,out parsed),
                "invalid INDICA_BETA_E2E_NOW");
            now = DateTime.SpecifyKind(parsed,DateTimeKind.Utc);
        }
        string bridge = AchievementsBridge.DirFor(home,prefs);
        string storePath = AchievementsStore.PathFor(home,prefs);
        AchievementBridgePumpResult result = AchievementsBridge.Pump(home,prefs,catalog,now);
        AchievementSnapshot snapshot = AchievementsStore.Load(home,prefs,catalog);
        AchievementCompletionRecord completion = AchievementsCompletion.Derive(snapshot);
        int entries = snapshot.Entries == null ? 0 : snapshot.Entries.Count;
        Console.WriteLine("BETA_E2E_RESULT dir=" + dir);
        Console.WriteLine("BETA_E2E_BRIDGE " + bridge);
        Console.WriteLine("BETA_E2E_STORE " + storePath);
        Console.WriteLine("BETA_E2E_PUMP seen=" + result.PendingSeen.ToString(CultureInfo.InvariantCulture)
            + " persisted=" + result.Persisted.ToString(CultureInfo.InvariantCulture)
            + " ignored=" + result.Ignored.ToString(CultureInfo.InvariantCulture)
            + " rejected=" + result.Rejected.ToString(CultureInfo.InvariantCulture)
            + " acks=" + result.AcksWritten.ToString(CultureInfo.InvariantCulture)
            + " stopped_store=" + (result.StoppedForStore ? "1" : "0")
            + " stopped_ack=" + (result.StoppedForAckFailure ? "1" : "0"));
        Console.WriteLine("BETA_E2E_SNAPSHOT status=" + snapshot.Status + " health=" + snapshot.Health
            + " profile=" + snapshot.ProfileId + " entries=" + entries.ToString(CultureInfo.InvariantCulture));
        foreach (KeyValuePair<int, AchievementEntry> pair in snapshot.Entries) {
            Console.WriteLine("BETA_E2E_ENTRY id=" + pair.Key.ToString(CultureInfo.InvariantCulture)
                + " percent=" + pair.Value.Percent.ToString(CultureInfo.InvariantCulture)
                + " unlocked=" + (String.IsNullOrEmpty(pair.Value.UnlockedAtUtc) ? "-" : pair.Value.UnlockedAtUtc)
                + " last=" + (String.IsNullOrEmpty(pair.Value.LastObservedAtUtc) ? "-" : pair.Value.LastObservedAtUtc));
        }
        Console.WriteLine("BETA_E2E_COMPLETION unlocked=" + (completion.Unlocked ? "1" : "0")
            + " base=" + completion.CompletedBaseCount.ToString(CultureInfo.InvariantCulture)
            + " total=" + completion.TotalBaseCount.ToString(CultureInfo.InvariantCulture)
            + " trophy=" + completion.Id.ToString(CultureInfo.InvariantCulture)
            + " counted_base=" + (completion.CountedInBase ? "1" : "0")
            + " at=" + (String.IsNullOrEmpty(completion.UnlockedAtUtc) ? "-" : completion.UnlockedAtUtc));
        Console.WriteLine("achievementsBetaE2E: synthetic E2E pump/snapshot/completion harness completed");
    }
}
}
