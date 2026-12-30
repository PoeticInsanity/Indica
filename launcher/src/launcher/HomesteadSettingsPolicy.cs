// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;

namespace Coroq {
// Homestead 0.4.1 settings policy for 0.4.0. Indica never seeds or edits
// Homestead preferences: the exact supported config token/format is unverified.
// Existing settings, logs, layouts, owned records, saves and the optional
// Christmas pack are protected user data and must remain byte-identical.
// Only manual guidance and non-mutating update warnings are exposed. The
// future seed feature flag defaults to false and this slice has no write path.
internal static class HomesteadSettingsPolicy {
    internal const string FeatureVariable = "COROQ_HOMESTEAD_SETTINGS_SEED";
    internal const bool SeedingEnabled = false;
    internal const string SeedRefusal = "homestead-seeding-disabled";
    internal const string ControllerShortcutWarning = "homestead-controller-shortcut-manual-off";
    internal const string SaveBackupWarning = "homestead-backup-saves-before-update";
    internal const string VehicleCollectionWarning = "homestead-vehicle-collection-risk";
    internal const string ManualControllerGuidance = "Settings > General > Controller shortcut > Off";
    internal static readonly string[] UpdateWarnings = { ControllerShortcutWarning, SaveBackupWarning, VehicleCollectionWarning };

    internal static string[] WarningsFor(string addonId) {
        if (!String.Equals(addonId,Qol.HomesteadId,StringComparison.OrdinalIgnoreCase)) return new string[0];
        return new string[] { ControllerShortcutWarning, SaveBackupWarning, VehicleCollectionWarning };
    }

    internal static string GuidanceText(string warning) {
        if (warning == ControllerShortcutWarning) return "Manual guidance: " + ManualControllerGuidance + " to avoid an L3+R3 (LS+RS) conflict with Indica CapsLock LS+RS.";
        if (warning == SaveBackupWarning) return "Back up Homestead saves before updating; Indica never edits or deletes them.";
        if (warning == VehicleCollectionWarning) return "Large Homestead vehicle collections or selling down are user-data risks; Indica does not alter them.";
        return null;
    }

    // Fail closed: no filesystem access and no write path exists while the
    // official config contract is unverified. Kept as an explicit seam so
    // callers/tests can prove a seed attempt refuses without touching files.
    internal static bool TrySeedIfAbsent(string nativeFolder,string settingsText,out string refusal) {
        refusal = SeedRefusal;
        return false;
    }

    internal static bool IsProtectedUserFile(string relative) {
        if (String.IsNullOrWhiteSpace(relative)) return true;
        string norm = relative.Replace('\\','/').Trim();
        if (norm.StartsWith("/",StringComparison.Ordinal)) norm = norm.TrimStart('/');
        if (norm.Length == 0) return true;
        string[] parts = norm.Split('/');
        foreach (string part in parts) {
            if (part.Length == 0 || part == "." || part == ".." || part != part.Trim()) return true;
        }
        string baseName = parts[parts.Length - 1].ToLowerInvariant();
        if (baseName.StartsWith("homestead-settings",StringComparison.Ordinal)) return true;
        if (baseName.EndsWith(".hsp",StringComparison.Ordinal) || baseName.StartsWith("christmas",StringComparison.Ordinal)) return true;
        if (baseName.EndsWith(".log",StringComparison.Ordinal)) return true;
        if (baseName.Contains("owned") || baseName.Contains("pets")) return true;
        for (int i = 0; i < parts.Length - 1; i++) {
            string dir = parts[i].ToLowerInvariant();
            if (dir == "logs" || dir == "log" || dir == "layouts" || dir == "owned" || dir == "pets" || dir == "saves" || dir == "save") return true;
        }
        return false;
    }
}
}
