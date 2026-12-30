// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
// Read-only inventory of user mods/hooks and official QoL native rows.
// This type never scans or writes preferences/files beyond read-only directory
// and state-file inspection, never toggles anything and never lazily
// initializes null ownMods lists. QoL native rows stay out of the Mods tab.
internal sealed class ModInventoryItem {
    internal string Id, Name, Path, Source, AddonId, Version, OfficialVersion;
    internal bool Enabled, Present, Installed, Healthy, ScriptHook, ProvenanceVerified;
    internal int Order;
    internal DllKind Kind;
    internal RecoveryPin ArchivePin, RuntimePin;
}

internal sealed class ModConflict {
    internal string AddonId, OtherName, OtherSource, Detail;
}

internal sealed class ModInventory {
    internal const string SourceUserMod = "user-mod", SourceUserHook = "user-hook", SourceQolNative = "qol-native";

    internal readonly List<ModInventoryItem> UserMods = new List<ModInventoryItem>();
    internal readonly List<ModInventoryItem> UserHooks = new List<ModInventoryItem>();
    internal readonly List<ModInventoryItem> QolNative = new List<ModInventoryItem>();
    internal readonly string LocalRoot, QolStoreRoot;

    ModInventory(string localRoot,string qolStore) {
        LocalRoot = localRoot; QolStoreRoot = qolStore;
    }

    // Rows the Mods tab may display: discovered user mod DLLs only. QoL native
    // rows are never mixed into this list.
    internal List<ModInventoryItem> ModsTabRows { get { return UserMods; } }

    internal static List<string> EffectiveMods(Preferences prefs,GameEntry game) {
        if (game != null && game.ownMods) return game.mods == null ? new List<string>() : new List<string>(game.mods);
        return prefs == null || prefs.mods == null ? new List<string>() : new List<string>(prefs.mods);
    }
    internal static List<string> EffectiveHooks(Preferences prefs,GameEntry game) {
        if (game != null && game.ownMods) return game.scriptHooks == null ? new List<string>() : new List<string>(game.scriptHooks);
        return prefs == null || prefs.scriptHooks == null ? new List<string>() : new List<string>(prefs.scriptHooks);
    }
    internal static List<string> EffectiveHooksOff(Preferences prefs,GameEntry game) {
        if (game != null && game.ownMods) return game.scriptHooksOff == null ? new List<string>() : new List<string>(game.scriptHooksOff);
        return prefs == null || prefs.scriptHooksOff == null ? new List<string>() : new List<string>(prefs.scriptHooksOff);
    }

    internal static ModInventory Scan(Preferences prefs,GameEntry game) {
        return Scan(prefs,game,Product.Local,Qol.StoreRoot,null);
    }

    internal static ModInventory Scan(Preferences prefs,GameEntry game,string localRoot,string qolStore,QolCatalog catalog = null) {
        if (String.IsNullOrEmpty(localRoot) || String.IsNullOrEmpty(qolStore)) throw new ArgumentException("mod inventory roots");
        var result = new ModInventory(localRoot,qolStore);
        string[] folders = Mods.Folders(localRoot);
        List<ModFile> found = Mods.Scan(folders);
        List<string> enabled = EffectiveMods(prefs,game);
        foreach (ModRow row in Mods.Rows(enabled,found)) {
            var item = new ModInventoryItem {
                Id = row.Name, Name = row.Name, Source = SourceUserMod, Enabled = row.Order > 0, Order = row.Order,
                Present = row.File != null, Path = row.File == null ? null : row.File.Path, Kind = DllKind.Mod, ProvenanceVerified = false
            };
            if (row.File != null) {
                try { item.Kind = Mods.KindOf(row.File.Path); }
                catch (Exception e) {
                    if (e is OutOfMemoryException) throw;
                    item.Kind = DllKind.Wrong;
                }
            }
            result.UserMods.Add(item);
        }
        var seenHooks = new HashSet<string>(Files.Names);
        foreach (string path in EffectiveHooks(prefs,game)) {
            if (String.IsNullOrWhiteSpace(path) || !seenHooks.Add(path)) continue;
            result.UserHooks.Add(new ModInventoryItem {
                Id = path, Name = SafeBaseName(path), Path = path, Source = SourceUserHook, Enabled = true,
                Present = IsFile(path), ScriptHook = true, Kind = DllKind.Hook, ProvenanceVerified = false
            });
        }
        foreach (string path in EffectiveHooksOff(prefs,game)) {
            if (String.IsNullOrWhiteSpace(path) || !seenHooks.Add(path)) continue;
            result.UserHooks.Add(new ModInventoryItem {
                Id = path, Name = SafeBaseName(path), Path = path, Source = SourceUserHook, Enabled = false,
                Present = IsFile(path), ScriptHook = true, Kind = DllKind.Hook, ProvenanceVerified = false
            });
        }
        QolCatalog qol = catalog ?? QolCatalog.Load();
        Dictionary<string,QolItem> state = Qol.ReadState(Path.Combine(qolStore,Qol.StateFileName));
        string native = Path.Combine(qolStore,Qol.NativeFolderName);
        foreach (QolCatalogItem qolItem in qol.Items) {
            if (!qolItem.DownloadOnly) continue;
            QolItem stored;
            state.TryGetValue(qolItem.Id,out stored);
            bool enabledRow = stored == null ? qolItem.DefaultEnabled : stored.Enabled;
            string version = stored != null && !String.IsNullOrEmpty(stored.Version) ? stored.Version : qolItem.Version;
            QolBuiltInPin pin = QolCatalog.BuiltInPin(qolItem.Id);
            string dll = pin == null ? null : pin.RuntimeDll;
            string dataDir = pin == null ? null : pin.RuntimeDataDir;
            string dllPath = String.IsNullOrEmpty(dll) ? null : Path.Combine(native,dll);
            bool dllPresent = dllPath != null && File.Exists(dllPath);
            bool dataPresent = String.IsNullOrEmpty(dataDir) || Directory.Exists(Path.Combine(native,dataDir));
            bool partial = File.Exists(Path.Combine(qolStore,".partial-" + qolItem.Id));
            bool healthy = pin != null && !partial && dllPresent && dataPresent
                && QolStore.FileMatches(dllPath,pin.RuntimeDllSize,pin.RuntimeDllSha256)
                && DataDirMatches(Path.Combine(native,dataDir ?? ""),pin);
            result.QolNative.Add(new ModInventoryItem {
                Id = qolItem.Id, AddonId = qolItem.Id, Name = qolItem.Name, Version = version, OfficialVersion = qolItem.Version,
                Source = SourceQolNative, Enabled = enabledRow, Present = dllPresent, Installed = dllPresent && dataPresent,
                Healthy = healthy, Path = dllPath, Kind = DllKind.Mod, ProvenanceVerified = true,
                ArchivePin = new RecoveryPin { Size = qolItem.AssetSize, Sha256 = qolItem.AssetSha256 },
                RuntimePin = new RecoveryPin { Size = qolItem.RuntimeDllSize, Sha256 = qolItem.RuntimeDllSha256 }
            });
        }
        return result;
    }

    static string SafeBaseName(string path) {
        try { return Path.GetFileName((path ?? "").Trim().Trim('"')); }
        catch (Exception e) { if (e is OutOfMemoryException) throw; return path ?? ""; }
    }

    static bool IsFile(string path) {
        try { return !String.IsNullOrWhiteSpace(path) && File.Exists(path.Trim().Trim('"')); }
        catch (Exception e) { if (e is OutOfMemoryException) throw; return false; }
    }

    static bool DataDirMatches(string folder,QolBuiltInPin pin) {
        if (String.IsNullOrEmpty(pin.RuntimeDataDir)) return true;
        if (!Directory.Exists(folder)) return false;
        try {
            int count = 0; long bytes = 0;
            foreach (string file in Directory.EnumerateFiles(folder,"*",SearchOption.AllDirectories)) {
                if ((File.GetAttributes(file) & FileAttributes.ReparsePoint) != 0) return false;
                var info = new FileInfo(file);
                count++; bytes += info.Length;
            }
            if (count == 0) return false;
            if (pin.RuntimeDataCount > 0 && count < pin.RuntimeDataCount) return false;
            if (pin.RuntimeDataBytes > 0 && bytes < pin.RuntimeDataBytes) return false;
            return true;
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return false;
        }
    }

    internal Dictionary<string,List<ModConflict>> ConflictMap(Preferences prefs,GameEntry game,QolCatalog catalog = null) {
        QolCatalog qol = catalog ?? QolCatalog.Load();
        var map = new Dictionary<string,List<ModConflict>>(StringComparer.OrdinalIgnoreCase);
        foreach (QolCatalogItem item in qol.Items) {
            List<ModConflict> conflicts = ConflictsFor(item.Id,prefs,game);
            if (conflicts.Count > 0) map[item.Id] = conflicts;
        }
        return map;
    }

    internal List<ModConflict> ConflictsFor(string stateId,Preferences prefs,GameEntry game) {
        var result = new List<ModConflict>();
        string id = QolRows.StateId(stateId);
        if (QolRows.IsNative(id)) {
            string dll = String.Equals(id,Qol.MotelsId,StringComparison.OrdinalIgnoreCase) ? Qol.MotelsDll : Qol.HomesteadDll;
            foreach (string mod in EffectiveMods(prefs,game)) {
                if (String.Equals(SafeBaseName(mod),dll,StringComparison.OrdinalIgnoreCase))
                    result.Add(new ModConflict { AddonId = id, OtherName = mod, OtherSource = SourceUserMod, Detail = "mod basename conflicts with " + dll });
            }
            foreach (string hook in EffectiveHooks(prefs,game)) {
                string baseName = SafeBaseName(hook);
                if (InStore(hook) || String.Equals(baseName,dll,StringComparison.OrdinalIgnoreCase))
                    result.Add(new ModConflict { AddonId = id, OtherName = hook, OtherSource = SourceUserHook,
                        Detail = InStore(hook) ? "script hook is inside the QoL store" : "script hook basename conflicts with " + dll });
            }
        } else if (QolRows.IsLive(id)) {
            string plugin = id == Qol.FairRacesId ? Qol.FairRacesFile : id == Qol.KeroseneId ? Qol.KeroseneFile : id == Qol.SpotifyId ? Qol.SpotifyFile : null;
            if (plugin == null) return result;
            foreach (string hook in EffectiveHooks(prefs,game)) {
                string baseName = SafeBaseName(hook);
                if (InStore(hook) || String.Equals(baseName,plugin,StringComparison.OrdinalIgnoreCase)
                    || String.Equals(baseName,Qol.LoaderFile,StringComparison.OrdinalIgnoreCase)
                    || String.Equals(baseName,Qol.AdapterFile,StringComparison.OrdinalIgnoreCase))
                    result.Add(new ModConflict { AddonId = id, OtherName = hook, OtherSource = SourceUserHook,
                        Detail = InStore(hook) ? "script hook is inside the QoL store" : "script hook basename conflicts with the QoL live layer" });
            }
            foreach (string mod in EffectiveMods(prefs,game)) {
                string baseName = SafeBaseName(mod);
                if (String.Equals(baseName,Qol.LoaderFile,StringComparison.OrdinalIgnoreCase)
                    || String.Equals(baseName,Qol.AdapterFile,StringComparison.OrdinalIgnoreCase))
                    result.Add(new ModConflict { AddonId = id, OtherName = mod, OtherSource = SourceUserMod, Detail = "mod basename conflicts with the QoL live layer" });
            }
        }
        return result.SortedConflicts();
    }

    internal static List<ModConflict> ConflictsFor(string qolStore,string stateId,Preferences prefs,GameEntry game) {
        if (String.IsNullOrEmpty(qolStore)) return new List<ModConflict>();
        return new ModInventory(Product.Local,qolStore).ConflictsFor(stateId,prefs,game);
    }

    bool InStore(string path) {
        try {
            if (String.IsNullOrWhiteSpace(path)) return false;
            string full = Path.GetFullPath(path.Trim().Trim('"')), root = Path.GetFullPath(QolStoreRoot).TrimEnd('\\','/');
            return full.Equals(root,StringComparison.OrdinalIgnoreCase) || full.StartsWith(root + Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase);
        } catch (Exception e) { if (e is OutOfMemoryException) throw; return false; }
    }
}

internal static class ModConflictExtensions {
    internal static List<ModConflict> SortedConflicts(this List<ModConflict> found) {
        return found.OrderBy(c => c.OtherSource,StringComparer.OrdinalIgnoreCase).ThenBy(c => c.OtherName ?? "",StringComparer.OrdinalIgnoreCase)
            .ThenBy(c => c.Detail ?? "",StringComparer.OrdinalIgnoreCase).ToList();
    }
}
}
