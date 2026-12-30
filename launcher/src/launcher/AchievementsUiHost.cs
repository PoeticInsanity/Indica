// Copyright (C) 2026 the Coroq contributors and Indica contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Windows;

namespace Coroq {
// Development gate and provider seam for the offline Achievements page.
// Production/non-beta builds keep the original exact "1" gate. The isolated
// 0.4.0 experimental beta build (version tag containing "-beta.") enables the
// feature by default, with an explicit environment opt-out ("0") or the
// launcher's persisted opt-out. "1" still force-enables for development/tests.
internal static class AchievementsUiHost {
    internal const string GateVariable = "COROQ_LAUNCHER_ACHIEVEMENTS";

    internal static bool BetaBuild {
        get {
            string version = Product.Version;
            return !String.IsNullOrEmpty(version) && version.IndexOf("-beta.",StringComparison.OrdinalIgnoreCase) >= 0;
        }
    }

    internal static bool RcBuild {
        get {
            string version = Product.Version;
            return !String.IsNullOrEmpty(version) && version.IndexOf("-rc.",StringComparison.OrdinalIgnoreCase) >= 0;
        }
    }

    // Private beta and RC previews enable achievements/F10 by default; explicit
    // environment or persisted opt-outs still turn them off. Stable/alpha builds
    // keep the original exact "1" gate unless set for development/tests.
    internal static bool DefaultOn {
        get { return BetaBuild || RcBuild; }
    }

    internal static bool GateFor(bool defaultOn, string gate, bool optedOut) {
        if (String.Equals(gate,"0",StringComparison.Ordinal)) return false;
        if (String.Equals(gate,"1",StringComparison.Ordinal)) return true;
        if (!defaultOn || optedOut) return false;
        return gate == null;
    }

    // Build+environment gate without user preference (used where no Preferences is available).
    internal static bool GateOn {
        get { return GateFor(DefaultOn,Environment.GetEnvironmentVariable(GateVariable),false); }
    }

    internal static bool Enabled(Preferences prefs) {
        return GateFor(DefaultOn,Environment.GetEnvironmentVariable(GateVariable),prefs != null && prefs.achievementsOff);
    }

    internal static bool NoticesEnabled(Preferences prefs) {
        return Enabled(prefs) && (prefs == null || !prefs.achievementNoticesOff);
    }

    // Supported game identity + beta gate/opt-out: the Achievements tab exists
    // only inside a supported game's details and obeys the same gate.
    internal static bool EnabledForGame(Preferences prefs, GameEntry game) {
        return Enabled(prefs) && AchievementsIntegration.SupportedGame(game);
    }

    internal static string ProfileScope(Preferences prefs) {
        if (prefs == null) return AchievementsModel.DefaultProfileId;
        PlayerProfile active = PlayerProfiles.InUse(prefs);
        return active == null || String.IsNullOrEmpty(active.id) ? AchievementsModel.DefaultProfileId : active.id;
    }

    internal static Func<IAchievementsUiCatalog> CatalogProvider;
    internal static Func<IAchievementsUiSnapshot> SnapshotProvider;

    internal static IAchievementsUiCatalog ReadCatalog() {
        Func<IAchievementsUiCatalog> provider = CatalogProvider;
        return provider == null ? null : provider();
    }
    internal static IAchievementsUiSnapshot ReadSnapshot() {
        Func<IAchievementsUiSnapshot> provider = SnapshotProvider;
        return provider == null ? null : provider();
    }
    internal static AchievementsUiModel BuildModel(Shell shell) {
        return shell.AchievementsModelFor(ReadCatalog(),ReadSnapshot());
    }
    internal static FrameworkElement BuildPage(Shell shell,string scrollKey = null) {
        return shell.AchievementsPageFor(ReadCatalog(),ReadSnapshot(),scrollKey);
    }
    internal static void ClearProviders() {
        CatalogProvider = null;
        SnapshotProvider = null;
    }
}
}
