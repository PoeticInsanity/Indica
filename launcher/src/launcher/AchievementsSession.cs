// Copyright (C) 2026 the Coroq contributors and Indica contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;

namespace Coroq {
internal enum AchievementSavePresence {
    Absent,
    Present,
    Unknown
}

// Startup check for the 60-second quiet achievement catch-up, matching Native:
// a genuine new game (no real save container in the active profile's saves
// tree) skips quiet catch-up; existing/imported saves keep it. In Classic the
// active data root holds one folder per 8-hex title, then saves\<user>\<config>
// and the save containers (<name>~<16 hex>). Storage-only data and settings-only
// containers do not count. Missing saves are Absent; unreadable/unknown state
// fails safe to existing-save quiet sync.
internal static class AchievementsSession {
    internal static Func<string, AchievementSavePresence> Probe;

    internal static bool ExistingSaveForStart(string dataFolder) {
        AchievementSavePresence state;
        Func<string, AchievementSavePresence> probe = Probe;
        try {
            state = probe != null ? probe(dataFolder) : Check(dataFolder);
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            state = AchievementSavePresence.Unknown;
        }
        return state != AchievementSavePresence.Absent;
    }

    internal static AchievementSavePresence Check(string dataFolder) {
        if (String.IsNullOrWhiteSpace(dataFolder)) return AchievementSavePresence.Unknown;
        string root;
        try { root = Files.Full(dataFolder); }
        catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return AchievementSavePresence.Unknown;
        }
        if (String.IsNullOrEmpty(root)) return AchievementSavePresence.Unknown;
        try {
            FileAttributes rootAttr = File.GetAttributes(root);
            if ((rootAttr & FileAttributes.Directory) == 0) return AchievementSavePresence.Unknown;
        } catch (FileNotFoundException) { return AchievementSavePresence.Absent; }
        catch (DirectoryNotFoundException) { return AchievementSavePresence.Absent; }
        catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return AchievementSavePresence.Unknown;
        }
        string[] titles;
        try { titles = Directory.GetDirectories(root); }
        catch (DirectoryNotFoundException) { return AchievementSavePresence.Absent; }
        catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return AchievementSavePresence.Unknown;
        }
        foreach (string title in titles) {
            if (!Hex8(Path.GetFileName(title))) continue;
            if (SaveFiles.Superseded(title)) continue;
            string saves = Path.Combine(title,"saves");
            try {
                FileAttributes attr = File.GetAttributes(saves);
                if ((attr & FileAttributes.Directory) == 0 || (attr & FileAttributes.ReparsePoint) != 0)
                    return AchievementSavePresence.Unknown;
            } catch (FileNotFoundException) { continue; }
            catch (DirectoryNotFoundException) { continue; }
            catch (Exception e) {
                if (e is OutOfMemoryException) throw;
                return AchievementSavePresence.Unknown;
            }
            AchievementSavePresence state = CheckSaves(saves);
            if (state != AchievementSavePresence.Absent) return state;
        }
        return AchievementSavePresence.Absent;
    }

    // Mirrors Native's has_existing_save: saves\<user>\<config>\<container>,
    // only real directories, only container names with "~" + 16 hex digits,
    // skipping SettingsProfileSettings containers. Any read/attribute error is
    // Unknown so the caller keeps the quiet catch-up instead of inventing dates.
    static AchievementSavePresence CheckSaves(string saves) {
        string[] users;
        try { users = Directory.GetDirectories(saves); }
        catch (DirectoryNotFoundException) { return AchievementSavePresence.Absent; }
        catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return AchievementSavePresence.Unknown;
        }
        foreach (string user in users) {
            if (!PlainDirectory(user)) return AchievementSavePresence.Unknown;
            string[] configs;
            try { configs = Directory.GetDirectories(user); }
            catch (DirectoryNotFoundException) { continue; }
            catch (Exception e) {
                if (e is OutOfMemoryException) throw;
                return AchievementSavePresence.Unknown;
            }
            foreach (string config in configs) {
                if (!PlainDirectory(config)) return AchievementSavePresence.Unknown;
                string[] containers;
                try { containers = Directory.GetDirectories(config); }
                catch (DirectoryNotFoundException) { continue; }
                catch (Exception e) {
                    if (e is OutOfMemoryException) throw;
                    return AchievementSavePresence.Unknown;
                }
                foreach (string container in containers) {
                    if (!PlainDirectory(container)) return AchievementSavePresence.Unknown;
                    string name = Path.GetFileName(container);
                    if (IsContainer(name) && !IsSettings(name)) return AchievementSavePresence.Present;
                }
            }
        }
        return AchievementSavePresence.Absent;
    }

    static bool PlainDirectory(string path) {
        try {
            FileAttributes attr = File.GetAttributes(path);
            if ((attr & FileAttributes.Directory) == 0) return false;
            return (attr & FileAttributes.ReparsePoint) == 0;
        } catch (FileNotFoundException) { return false; }
        catch (DirectoryNotFoundException) { return false; }
        catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return false;
        }
    }

    static bool IsContainer(string name) {
        if (String.IsNullOrEmpty(name)) return false;
        int cut = name.IndexOf('~');
        if (cut <= 0 || name.Length - cut - 1 != 16) return false;
        for (int i = cut + 1; i < name.Length; i++) {
            char c = name[i];
            if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F'))) return false;
        }
        return true;
    }

    static bool IsSettings(string name) {
        return name != null && name.StartsWith("SettingsProfileSettings",StringComparison.OrdinalIgnoreCase);
    }

    static bool Hex8(string name) {
        if (String.IsNullOrEmpty(name) || name.Length != 8) return false;
        for (int i = 0; i < name.Length; i++) {
            char c = name[i];
            if (!((c >= '0' && c <= '9') || (c >= 'A' && c <= 'F') || (c >= 'a' && c <= 'f'))) return false;
        }
        return true;
    }
}
}
