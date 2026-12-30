// Copyright (C) 2026 the Coroq contributors and Indica contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.IO;

namespace Coroq {
// Integration point: installs the verified 54-entry catalog and the
// per-profile snapshot (wrapped by AchievementsAdapter) into the
// AchievementsUiHost provider hooks, owns the bridge watcher lifecycle, and
// wires the engine env for normal play launches. Stable builds keep the exact
// COROQ_LAUNCHER_ACHIEVEMENTS=1 gate; RC builds default on with explicit
// opt-out.
internal static class AchievementsIntegration {
    internal const string EngineGateVariable = "COROQ_ACHIEVEMENTS";
    internal const string EngineSessionVariable = "COROQ_ACHIEVEMENTS_SESSION";
    internal const string EngineNoticesVariable = "COROQ_ACHIEVEMENT_NOTICES";
    static IDisposable watch;
    internal static string ActiveSession { get; set; }

    // Seed the quiet-sync state for the current profile before events arrive.
    // Existing/imported saves and unknown save state keep the 60-second quiet
    // catch-up; a genuinely new game skips it and dates its first live unlock.
    internal static bool BeginSession(string home, Preferences prefs) {
        if (prefs == null) return false;
        try {
            if (!AchievementsUiHost.Enabled(prefs)) return false;
            bool existingSave;
            try {
                existingSave = AchievementsSession.ExistingSaveForStart(prefs.ActiveData);
            } catch (Exception e) {
                if (e is OutOfMemoryException) throw;
                existingSave = true;
            }
            return AchievementsStore.BeginSession(home, prefs, AchievementsCatalogProvider.Create(), existingSave, DateTime.UtcNow);
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return false;
        }
    }

    internal static AchievementCatalog Catalog() {
        return AchievementsCatalogProvider.Create();
    }

    // Achievements are scoped to the supported title identity (currently GTA VI,
    // title id 7952987A). Accept either the existing audited executable identity
    // used by the launcher's GTA VI features or the package manifest TitleId.
    // Unsupported/missing/unreadable identities fail closed without touching play.
    internal static bool SupportedGame(GameEntry game) {
        if (game == null || String.IsNullOrWhiteSpace(game.path)) return false;
        if (Benchmark.Supports(game)) return true;
        string root = GameFolder.RootOf(game.path);
        if (String.IsNullOrEmpty(root)) return false;
        try {
            GamePackage package = GamePackage.Read(root);
            if (package == null || String.IsNullOrWhiteSpace(package.Id)) return false;
            return String.Equals(package.Id.Trim(),AchievementsModel.TitleId,StringComparison.OrdinalIgnoreCase);
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            if (e is Problem || e is IOException || e is UnauthorizedAccessException || e is System.Xml.XmlException
                || e is ArgumentException || e is NotSupportedException || e is System.Security.SecurityException) return false;
            throw;
        }
    }

    internal static void Install(string home,Preferences prefs) {
        AchievementCatalog catalog = AchievementsCatalogProvider.Create();
        AchievementsUiHost.CatalogProvider = delegate { return AchievementsAdapter.ToUiCatalog(catalog); };
        AchievementsUiHost.SnapshotProvider = delegate {
            PumpIfEnabled(home,prefs,catalog);
            return AchievementsAdapter.ToUiSnapshot(AchievementsStore.Load(home,prefs,catalog));
        };
        Sync(home,prefs);
    }

    static void PumpIfEnabled(string home,Preferences prefs,AchievementCatalog catalog) {
        if (!AchievementsUiHost.Enabled(prefs)) return;
        try { AchievementsBridge.Pump(home,prefs,catalog,DateTime.UtcNow); }
        catch (Exception e) { if (e is OutOfMemoryException) throw; }
    }

    // Start or stop the background bridge watcher for the current gate/prefs.
    // Safe to call from settings toggles and profile switches; the prefs object
    // is shared so each sweep resolves the currently active profile. Also
    // exports or removes the derived read-only view for the active profile.
    internal static void Sync(string home,Preferences prefs) {
        if (!AchievementsUiHost.Enabled(prefs) || Product.TestHeadless) {
            StopWatch();
            AchievementsView.Update(home,prefs);
            return;
        }
        AchievementsView.Update(home,prefs);
        if (watch != null) return;
        try { watch = AchievementsBridge.Watch(home,prefs); }
        catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            watch = null;
        }
    }

    internal static void StopWatch() {
        IDisposable current = watch;
        watch = null;
        if (current != null) {
            try { current.Dispose(); }
            catch (Exception e) { if (e is OutOfMemoryException) throw; }
        }
    }

    // Called by the normal-play launch path (not bench/warm-up/prepare).
    // The two-arg overload keeps existing callers/tests working; the three-arg
    // overload passes the roaming home so the default profile's store snapshot
    // can be exported before the engine starts.
    internal static void ConfigureLaunch(ProcessStartInfo start,Preferences prefs) {
        ConfigureLaunch(start,prefs,null);
    }

    internal static void ConfigureLaunch(ProcessStartInfo start,Preferences prefs,string home) {
        if (start == null) return;
        if (!AchievementsUiHost.Enabled(prefs)) {
            ActiveSession = null;
            start.EnvironmentVariables.Remove(EngineGateVariable);
            start.EnvironmentVariables.Remove(EngineSessionVariable);
            start.EnvironmentVariables.Remove(EngineNoticesVariable);
            AchievementsView.Update(home,prefs);
            return;
        }
        start.EnvironmentVariables[EngineGateVariable] = "1";
        string session = Guid.NewGuid().ToString("N");
        ActiveSession = session;
        start.EnvironmentVariables[EngineSessionVariable] = session;
        if (prefs != null && prefs.achievementNoticesOff) start.EnvironmentVariables[EngineNoticesVariable] = "0";
        else start.EnvironmentVariables.Remove(EngineNoticesVariable);
        AchievementsView.Update(home,prefs);
    }

    internal static bool IsBridgeSession(string session) {
        if (String.IsNullOrEmpty(session) || session.Length > 32) return false;
        for (int i = 0; i < session.Length; i++) {
            char c = session[i];
            bool ok = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_' || c == '-';
            if (!ok) return false;
        }
        return true;
    }

    internal static AchievementCompletionRecord Completion(string home,Preferences prefs) {
        AchievementCatalog catalog = AchievementsCatalogProvider.Create();
        PumpIfEnabled(home,prefs,catalog);
        return AchievementsCompletion.Derive(AchievementsStore.Load(home,prefs,catalog));
    }
}
}
