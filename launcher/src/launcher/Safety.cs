// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed class StockBackup {
    internal string SettingsHome, Backup;
}
internal sealed class StockRestoreResult {
    internal string SettingsHome, Backup;
    internal bool Restored;
}

// Safe launch modes (#4): Preferences.safeLaunch persists "play without user mods, script hooks or QoL add-ons"
// for every launch path (Shell.Launch and headless --play share LaunchPrep). The one-shot "Play once without mods"
// keeps working beside it. Stock graphics repair resets a settings home's graphics.json to clean stock defaults
// with a timestamped backup beside the file, restorable with RestoreStockGraphics; the kept graphics.json is the
// stock defaults written by the launcher (language preserved), with no preset record, custom block, title rows,
// display/audio overrides or launcher tuning.
internal static class Safety {
    const string BackupMarker = ".stock-backup-";
    internal const int KeepBackups = 5;

    internal static string BackupPrefix { get { return GraphicsSettings.FileName + BackupMarker; } }

    internal static List<string> StockBackups(string settingsHome) {
        try {
            if (String.IsNullOrEmpty(settingsHome) || !Directory.Exists(settingsHome)) return new List<string>();
            return Directory.GetFiles(settingsHome,BackupPrefix + "*")
                .OrderByDescending(p => Path.GetFileName(p),StringComparer.Ordinal).ToList();
        } catch (Exception e) { if (e is OutOfMemoryException) throw; return new List<string>(); }
    }

    static string Stamp(DateTime utc) { return utc.ToString("yyyyMMdd-HHmmss",CultureInfo.InvariantCulture); }

    internal static List<string> RepairTargets(string home, Preferences prefs, GameEntry game) {
        var homes = new List<string>();
        if (game != null) { homes.Add(LaunchDefaults.TitleFolder(home,game)); return homes; }
        homes.Add(home);
        string games = Path.Combine(home,"games");
        try {
            if (Directory.Exists(games))
                foreach (string dir in Directory.GetDirectories(games).OrderBy(d => d,StringComparer.OrdinalIgnoreCase))
                    if (File.Exists(GraphicsSettings.PathIn(dir)) || File.Exists(Path.Combine(dir,OverlayKey.FileName))) homes.Add(dir);
        } catch (Exception e) { if (e is OutOfMemoryException) throw; }
        return homes.Distinct(StringComparer.OrdinalIgnoreCase).ToList();
    }

    internal static List<StockBackup> RepairStockGraphics(string home, Preferences prefs, GameEntry game = null) {
        var results = new List<StockBackup>();
        foreach (string target in RepairTargets(home,prefs,game)) {
            if (!Directory.Exists(target)) {
                if (!String.Equals(target,home,StringComparison.OrdinalIgnoreCase)) continue;
                Directory.CreateDirectory(target);
            }
            var result = new StockBackup { SettingsHome = target };
            string file = GraphicsSettings.PathIn(target);
            string language = prefs != null ? prefs.language : "en";
            using (SettingsWriteLock.Hold(GraphicsSettings.FileName)) {
                try {
                    if (File.Exists(file)) {
                        var existing = GraphicsSettings.Load(target);
                        if (existing.Exists && existing.HasLanguage) language = existing.Language;
                        string backup = Path.Combine(target,BackupPrefix + Stamp(DateTime.UtcNow));
                        for (int n = 2; File.Exists(backup); n++) backup = Path.Combine(target,BackupPrefix + Stamp(DateTime.UtcNow) + "-" + n.ToString(CultureInfo.InvariantCulture));
                        File.Copy(file,backup,false);
                        result.Backup = backup;
                    }
                } catch (Exception e) {
                    if (e is OutOfMemoryException) throw;
                    if (!(e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException)) throw;
                }
                var stock = GraphicsSettings.Defaults();
                stock.Language = Locale.Clean(language);
                var next = stock.Written();
                next["updated_by"] = "launcher";
                next["updated_at"] = DateTime.UtcNow.ToString("yyyy-MM-dd'T'HH:mm:ss'Z'",CultureInfo.InvariantCulture);
                string error = null;
                try { Files.WriteAtomic(file,Files.Json.Serialize(next)); }
                catch (Exception e) {
                    if (e is OutOfMemoryException) throw;
                    if (!(e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException)) throw;
                    error = Files.Reason(e);
                }
                if (error != null) {
                    if (result.Backup != null) { try { File.Delete(result.Backup); } catch (IOException) {} catch (UnauthorizedAccessException) {} }
                    result.Backup = null;
                    continue;
                }
                Prune(target);
            }
            results.Add(result);
        }
        return results;
    }

    static void Prune(string settingsHome) {
        foreach (string old in StockBackups(settingsHome).Skip(KeepBackups)) {
            try { File.Delete(old); } catch (IOException) {} catch (UnauthorizedAccessException) {}
        }
    }

    /// <summary>Homes with a stock repair backup: the shared home and every
    /// games/&lt;game&gt; home that has a backup, in a stable order.</summary>
    internal static List<string> StockBackupHomes(string home) {
        var homes = new List<string>();
        if (String.IsNullOrEmpty(home)) return homes;
        if (StockBackups(home).Count > 0) homes.Add(home);
        string games = Path.Combine(home,"games");
        try {
            if (Directory.Exists(games))
                foreach (string dir in Directory.GetDirectories(games).OrderBy(d => d,StringComparer.OrdinalIgnoreCase))
                    if (StockBackups(dir).Count > 0) homes.Add(dir);
        } catch (Exception e) { if (e is OutOfMemoryException) throw; }
        return homes;
    }

    /// <summary>Restores each target's newest backup and consumes it; one
    /// target's failure leaves its backup in place and is reported in the
    /// results without stopping the other targets.</summary>
    internal static List<StockRestoreResult> RestoreAllStockGraphics(string home) {
        var results = new List<StockRestoreResult>();
        foreach (string target in StockBackupHomes(home)) {
            var backups = StockBackups(target);
            if (backups.Count == 0) continue;
            string backup = backups[0];
            bool ok = false;
            try { ok = RestoreStockGraphics(target,backup); }
            catch (Exception e) { if (e is OutOfMemoryException) throw; ok = false; }
            results.Add(new StockRestoreResult { SettingsHome = target, Backup = backup, Restored = ok });
        }
        return results;
    }

    internal static bool RestoreStockGraphics(string settingsHome,string backup = null) {
        if (String.IsNullOrEmpty(settingsHome)) return false;
        string from = backup;
        if (String.IsNullOrEmpty(from)) {
            var all = StockBackups(settingsHome);
            if (all.Count == 0) return false;
            from = all[0];
        }
        if (!File.Exists(from)) return false;
        try {
            string file = GraphicsSettings.PathIn(settingsHome);
            using (SettingsWriteLock.Hold(GraphicsSettings.FileName)) {
                string temp = Files.Unique(settingsHome);
                try {
                    File.Copy(from,temp,true);
                    Files.Publish(temp,file);
                } finally { try { if (File.Exists(temp)) File.Delete(temp); } catch (IOException) {} }
            }
            try { File.Delete(from); } catch (IOException) {} catch (UnauthorizedAccessException) {}
            return true;
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            if (e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException) return false;
            throw;
        }
    }
}
}
