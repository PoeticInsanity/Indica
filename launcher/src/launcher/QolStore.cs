// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;

namespace Coroq {
// Row ids used on the synthetic QoL Improvements fold of F10's System page.
internal static class QolRows {
    internal const string FairRaces = "qol.fair_races", Kerosene = "qol.kerosene", Spotify = "qol.spotify_radio",
        Discord = "qol.discord_presence", Motels = "qol.leonida_motels", Homestead = "qol.homestead";
    internal static readonly string[] All = { FairRaces, Kerosene, Spotify, Discord, Motels, Homestead };
    internal static readonly string[] StoreRows = { FairRaces, Kerosene, Spotify, Motels, Homestead };

    internal static string StateId(string rowId) {
        switch (rowId) {
            case FairRaces: return Qol.FairRacesId;
            case Kerosene: return Qol.KeroseneId;
            case Spotify: return Qol.SpotifyId;
            case Motels: return Qol.MotelsId;
            case Homestead: return Qol.HomesteadId;
            default: return rowId;
        }
    }
    internal static string RowId(string stateId) {
        switch (stateId) {
            case Qol.FairRacesId: return FairRaces;
            case Qol.KeroseneId: return Kerosene;
            case Qol.SpotifyId: return Spotify;
            case Qol.MotelsId: return Motels;
            case Qol.HomesteadId: return Homestead;
            default: return stateId;
        }
    }
    internal static bool IsNative(string stateId) {
        return String.Equals(stateId,Qol.MotelsId,StringComparison.OrdinalIgnoreCase) || String.Equals(stateId,Qol.HomesteadId,StringComparison.OrdinalIgnoreCase);
    }
    internal static bool IsLive(string stateId) {
        return String.Equals(stateId,Qol.FairRacesId,StringComparison.OrdinalIgnoreCase) || String.Equals(stateId,Qol.KeroseneId,StringComparison.OrdinalIgnoreCase)
            || String.Equals(stateId,Qol.SpotifyId,StringComparison.OrdinalIgnoreCase);
    }
}

internal sealed class QolStatus {
    internal QolCatalogItem Item;
    internal bool Enabled, Installed, Healthy;
    internal string ErrorKey, ErrorArg;
    internal QolJobView Job;
    internal string Conflict;
}

internal sealed class QolSnapshot {
    internal QolCatalog Catalog;
    internal readonly List<QolStatus> Items = new List<QolStatus>();
    internal readonly Dictionary<string,QolStatus> ById = new Dictionary<string,QolStatus>(StringComparer.OrdinalIgnoreCase);
    internal readonly Dictionary<string,QolStatus> ByRow = new Dictionary<string,QolStatus>(StringComparer.OrdinalIgnoreCase);
    internal QolStatus Get(string stateId) {
        QolStatus status;
        return stateId != null && ById.TryGetValue(stateId,out status) ? status : null;
    }
    internal QolStatus ForRow(string rowId) {
        QolStatus status;
        return rowId != null && ByRow.TryGetValue(rowId,out status) ? status : null;
    }
}

// QoL store manager: reads and writes the hidden state.json (schema 1) and
// verifies files/sizes/SHA-256 against qol/manifest.json independently of
// Preferences. Disabling a row writes enabled=false and parks its files OUT of
// qol\live (under qol\parked\<row>) so no disabled plugin is exposed to ViceHook
// auto-discovery; enabling restores only verified copies.
internal static class QolStore {
    static readonly object gate = new object();

    internal static string PartialMarker(string stateId) { return Path.Combine(Qol.StoreRoot,".partial-" + stateId); }

    sealed class HashStamp {
        internal long Length, Ticks;
        internal string Sha;
        internal bool Match;
    }
    static readonly object hashGate = new object();
    static readonly Dictionary<string,HashStamp> hashes = new Dictionary<string,HashStamp>(StringComparer.OrdinalIgnoreCase);

    internal static bool FileMatches(string path,long size,string sha256) {
        if (String.IsNullOrEmpty(path) || size <= 0 || String.IsNullOrEmpty(sha256)) return false;
        string sha = sha256.ToLowerInvariant();
        try {
            var info = new FileInfo(path);
            if (!info.Exists || info.Length != size) return false;
            string full = info.FullName;
            long ticks = info.LastWriteTimeUtc.Ticks;
            lock (hashGate) {
                HashStamp stamp;
                if (hashes.TryGetValue(full,out stamp) && stamp.Length == size && stamp.Ticks == ticks && stamp.Sha == sha) return stamp.Match;
            }
            bool match;
            using (var stream = File.OpenRead(full)) match = String.Equals(Files.Hash(stream),sha,StringComparison.OrdinalIgnoreCase);
            lock (hashGate) hashes[full] = new HashStamp { Length = size, Ticks = ticks, Sha = sha, Match = match };
            return match;
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return false;
        }
    }

    static QolPin PinOf(QolCatalog catalog,string path) {
        QolPin pin;
        return catalog.LivePins.TryGetValue(path,out pin) ? pin : null;
    }
    static string ExpectedDll(QolCatalogItem item) { return item.Id == Qol.MotelsId ? Qol.MotelsDll : Qol.HomesteadDll; }
    static string ExpectedDataDir(QolCatalogItem item) { return item.Id == Qol.HomesteadId ? Qol.HomesteadData : null; }

    static bool FolderComplete(string folder,int expectedFiles,long expectedBytes) {
        try {
            if (!Directory.Exists(folder)) return false;
            int count = 0; long bytes = 0;
            foreach (string file in Directory.EnumerateFiles(folder,"*",SearchOption.AllDirectories)) {
                var info = new FileInfo(file);
                if (!info.Exists) continue;
                count++; bytes += info.Length;
                if (expectedBytes > 0 && bytes > expectedBytes && expectedFiles > 0 && count >= expectedFiles) return true;
            }
            if (expectedFiles > 0 && count < expectedFiles) return false;
            if (expectedBytes > 0 && bytes < expectedBytes) return false;
            return count > 0;
        } catch (Exception e) { if (e is OutOfMemoryException) throw; return false; }
    }

    static bool PinnedAvailable(QolCatalog catalog,string owner,string rel,out bool anyCopy,out bool pinMissing) {
        anyCopy = false; pinMissing = false;
        QolPin pin = PinOf(catalog,"live/" + rel);
        if (pin == null) { pinMissing = true; return false; }
        string live = Path.Combine(Qol.LiveFolder,rel), parked = Path.Combine(Qol.ParkedFor(owner),rel), seed = Path.Combine(Qol.SeedFolder,rel);
        if (File.Exists(live)) anyCopy = true;
        if (File.Exists(parked)) anyCopy = true;
        if (File.Exists(seed)) anyCopy = true;
        return FileMatches(live,pin.Size,pin.Sha256) || FileMatches(parked,pin.Size,pin.Sha256) || FileMatches(seed,pin.Size,pin.Sha256);
    }
    static bool LiveFolderAvailable(QolCatalogItem item,string owner) {
        if (item.Id != Qol.KeroseneId) return true;
        return Directory.Exists(Path.Combine(Qol.LiveFolder,Qol.KeroseneFolder))
            || Directory.Exists(Path.Combine(Qol.ParkedFor(owner),Qol.KeroseneFolder))
            || Directory.Exists(Path.Combine(Qol.SeedFolder,Qol.KeroseneFolder));
    }

    static bool RecordFileMatches(string path,long size,string sha256) {
        if (String.IsNullOrEmpty(path) || size < 0 || !ReliabilityContract.IsSha256(sha256)) return false;
        try {
            var info = new FileInfo(path);
            if (!info.Exists || info.Length != size) return false;
            using (var stream = File.OpenRead(path)) return String.Equals(Files.Hash(stream),sha256,StringComparison.OrdinalIgnoreCase);
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return false;
        }
    }

    static bool RecordFilesMatch(InstalledModRelease record) {
        if (record == null || record.files == null || record.files.Count == 0) return false;
        string root;
        try { root = Path.GetFullPath(Qol.NativeFolder).TrimEnd('\\','/') + Path.DirectorySeparatorChar; }
        catch (Exception e) { if (e is OutOfMemoryException) throw; return false; }
        foreach (QolReleaseFile file in record.files) {
            if (file == null || String.IsNullOrEmpty(file.path)) return false;
            string target;
            try {
                target = Path.GetFullPath(Path.Combine(Qol.NativeFolder,file.path.Replace('/',Path.DirectorySeparatorChar)));
                if (!target.StartsWith(root,StringComparison.OrdinalIgnoreCase)) return false;
                QolArchive.RequireNoReparse(target);
            } catch (Exception e) { if (e is OutOfMemoryException) throw; return false; }
            if (!RecordFileMatches(target,file.size,file.sha256)) return false;
        }
        return true;
    }

    static void Health(QolCatalog catalog,QolCatalogItem item,bool enabled,bool active,out bool installed,out bool healthy,out string errorKey) {
        installed = false; healthy = false; errorKey = null;
        if (!item.DownloadOnly) {
            string pluginFile = item.Id == Qol.FairRacesId ? Qol.FairRacesFile : item.Id == Qol.KeroseneId ? Qol.KeroseneFile : Qol.SpotifyFile;
            if (!catalog.ManifestOk) { errorKey = "qolStatusManifestMissing"; return; }
            if (active) {
                string loader = Path.Combine(Qol.LiveFolder,Qol.LoaderFile), adapter = Path.Combine(Qol.LiveFolder,Qol.AdapterFile), plugin = Path.Combine(Qol.LiveFolder,pluginFile);
                bool folder = item.Id != Qol.KeroseneId || Directory.Exists(Path.Combine(Qol.LiveFolder,Qol.KeroseneFolder));
                installed = File.Exists(loader) && File.Exists(adapter) && File.Exists(plugin) && folder;
                if (!installed) { errorKey = "qolStatusMissing"; return; }
                QolPin pluginPin = PinOf(catalog,"live/" + pluginFile), loaderPin = PinOf(catalog,"live/" + Qol.LoaderFile), adapterPin = PinOf(catalog,"live/" + Qol.AdapterFile);
                if (pluginPin == null || loaderPin == null || adapterPin == null) { errorKey = "qolStatusManifestMissing"; return; }
                if (!FileMatches(plugin,pluginPin.Size,pluginPin.Sha256) || !FileMatches(loader,loaderPin.Size,loaderPin.Sha256) || !FileMatches(adapter,adapterPin.Size,adapterPin.Sha256) || !folder) {
                    errorKey = "qolStatusDamaged"; return;
                }
                healthy = true;
                return;
            }
            // Disabled/inactive row: its files are parked (or still only in the bundled seed). Healthy means
            // a verified copy is available to restore when enabled; damaged copies fail closed as Damaged.
            bool anyPlugin, pluginPinMissing;
            bool pluginOk = PinnedAvailable(catalog,item.Id,pluginFile,out anyPlugin,out pluginPinMissing);
            bool folderOk = LiveFolderAvailable(item,item.Id);
            bool sharedOk = true; bool anyShared = false; bool sharedPinMissing = false;
            if (enabled) {
                bool anyL, anyA, missL, missA;
                bool loaderOk = PinnedAvailable(catalog,Qol.SharedOwner,Qol.LoaderFile,out anyL,out missL);
                bool adapterOk = PinnedAvailable(catalog,Qol.SharedOwner,Qol.AdapterFile,out anyA,out missA);
                sharedOk = loaderOk && adapterOk; anyShared = anyL || anyA; sharedPinMissing = missL || missA;
            }
            if (pluginPinMissing || (enabled && sharedPinMissing)) { errorKey = "qolStatusManifestMissing"; return; }
            if (pluginOk && folderOk && (!enabled || sharedOk)) { installed = true; healthy = true; return; }
            bool damaged = (anyPlugin && !pluginOk) || (enabled && anyShared && !sharedOk) || (pluginOk && !folderOk);
            errorKey = damaged ? "qolStatusDamaged" : "qolStatusMissing";
            return;
        }
        string dll = ExpectedDll(item), dataDir = ExpectedDataDir(item);
        string dllPath = Path.Combine(Qol.NativeFolder,dll);
        int dataCount = item.RuntimeDataCount; long dataBytes = item.RuntimeDataBytes;
        var built = QolCatalog.BuiltInPin(item.Id);
        if (built != null) { if (built.RuntimeDataCount > dataCount) dataCount = built.RuntimeDataCount; if (built.RuntimeDataBytes > dataBytes) dataBytes = built.RuntimeDataBytes; }
        bool dataOk = true, dataComplete = true;
        if (!String.IsNullOrEmpty(dataDir)) {
            string dataPath = Path.Combine(Qol.NativeFolder,dataDir);
            dataOk = Directory.Exists(dataPath);
            dataComplete = dataOk && FolderComplete(dataPath,dataCount,dataBytes);
        }
        bool partial = File.Exists(PartialMarker(item.Id));
        installed = File.Exists(dllPath) && dataOk;
        if (!item.RuntimePinValid || String.IsNullOrEmpty(item.RuntimeDllSha256) || item.RuntimeDllSize <= 0) {
            errorKey = "qolStatusManifestMissing"; return;
        }
        if (partial) { errorKey = "qolStatusDamaged"; return; }
        if (!installed) { errorKey = "qolStatusMissing"; return; }
        if (!catalog.ManifestOk) { errorKey = "qolStatusManifestMissing"; return; }
        // A strict installation record is trusted only when it matches the
        // current verified official descriptor; otherwise built-in catalog pins
        // remain authoritative (legacy stores stay on the existing path).
        InstalledModRelease verified = QolCatalog.VerifiedInstalledRecord(Qol.StoreRoot,item);
        if (verified != null) {
            if (!RecordFilesMatch(verified)) { errorKey = "qolStatusDamaged"; return; }
            healthy = true;
            return;
        }
        if (!FileMatches(dllPath,item.RuntimeDllSize,item.RuntimeDllSha256) || !dataComplete) { errorKey = "qolStatusDamaged"; return; }
        healthy = true;
    }

    internal static QolSnapshot VirtualDefaults() {
        QolCatalog catalog = QolCatalog.Load();
        var snapshot = new QolSnapshot { Catalog = catalog };
        foreach (var item in catalog.Items) {
            var status = new QolStatus { Item = item, Enabled = item.DefaultEnabled, Installed = true, Healthy = true };
            snapshot.Items.Add(status); snapshot.ById[item.Id] = status; snapshot.ByRow[item.RowId] = status;
        }
        return snapshot;
    }

    internal static QolSnapshot Refresh(bool seedLive,string home = null,bool writeState = true) {
        lock (gate) {
            QolCatalog catalog = QolCatalog.Load();
            return BuildSnapshot(catalog,null,writeState,seedLive,home);
        }
    }

    internal static QolSnapshot SetEnabled(string stateId,bool enabled,string home = null) {
        lock (gate) {
            QolCatalog catalog = QolCatalog.Load();
            var state = Qol.ReadState(Qol.StateFile);
            QolItem item;
            if (!state.TryGetValue(stateId,out item)) { item = new QolItem { Id = stateId }; state[stateId] = item; }
            item.Enabled = enabled;
            return BuildSnapshot(catalog,state,true,false,home);
        }
    }

    internal static QolSnapshot ApplyInstallOutcome(string stateId,bool ok,string home = null) {
        lock (gate) {
            QolCatalog catalog = QolCatalog.Load();
            var state = Qol.ReadState(Qol.StateFile);
            QolItem item;
            if (!state.TryGetValue(stateId,out item)) { item = new QolItem { Id = stateId }; state[stateId] = item; }
            item.Enabled = ok;
            return BuildSnapshot(catalog,state,true,false,home);
        }
    }

    static QolSnapshot BuildSnapshot(QolCatalog catalog,Dictionary<string,QolItem> state,bool writeState,bool seedLive,string home) {
        if (state == null) state = Qol.ReadState(Qol.StateFile);
        var selection = new QolSelection();
        Qol.Manifest manifest = catalog.ManifestOk ? Qol.ReadManifest(Qol.ManifestPath,selection,home) : null;
        var enabledRows = new List<string>();
        foreach (var item in catalog.Items) {
            if (item.DownloadOnly) continue;
            QolItem existing;
            state.TryGetValue(item.Id,out existing);
            bool enabled = existing != null ? existing.Enabled : item.DefaultEnabled;
            if (enabled) enabledRows.Add(item.Id);
        }
        var active = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        if (manifest != null) {
            foreach (string id in enabledRows) {
                if (Qol.ReconcileRowLive(manifest,id,selection,home)) active.Add(id);
                else Qol.ParkLiveOwner(id,selection,home);
            }
            if (active.Count > 0) {
                if (!Qol.EnsureSharedLive(manifest,selection,home)) {
                    foreach (string id in active.ToList()) Qol.ParkLiveOwner(id,selection,home);
                    active.Clear();
                    Qol.ParkLiveOwner(Qol.SharedOwner,selection,home);
                }
            }
            if (!Qol.SyncLive(manifest,active,selection,home)) {
                // Something could not be parked (for example a locked file): fail the live layer closed.
                foreach (string id in active.ToList()) Qol.ParkLiveOwner(id,selection,home);
                active.Clear();
                Qol.ParkLiveOwner(Qol.SharedOwner,selection,home);
            }
        } else {
            // No valid manifest: fail closed and expose nothing in live\.
            Qol.SyncLive(null,new string[0],selection,home);
        }
        var snapshot = new QolSnapshot { Catalog = catalog };
        foreach (var item in catalog.Items) {
            QolItem existing;
            state.TryGetValue(item.Id,out existing);
            bool enabled = existing != null ? existing.Enabled : item.DefaultEnabled;
            bool installed, healthy; string errorKey;
            Health(catalog,item,enabled,active.Contains(item.Id),out installed,out healthy,out errorKey);
            QolItem now = existing ?? new QolItem { Id = item.Id };
            now.Enabled = enabled; now.Installed = installed; now.Healthy = healthy;
            if (!String.IsNullOrEmpty(item.Version)) now.Version = item.Version;
            state[item.Id] = now;
            var status = new QolStatus { Item = item, Enabled = enabled, Installed = installed, Healthy = healthy, ErrorKey = errorKey };
            snapshot.Items.Add(status); snapshot.ById[item.Id] = status; snapshot.ByRow[item.RowId] = status;
        }
        if (writeState) SaveState(catalog,state,home);
        foreach (var status in snapshot.Items) status.Job = QolJobs.Get(status.Item.Id);
        return snapshot;
    }

    internal static string SerializeState(QolCatalog catalog,Dictionary<string,QolItem> state) {
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var items = new ArrayList();
        foreach (var item in catalog.Items) {
            QolItem value;
            if (state.TryGetValue(item.Id,out value)) { items.Add(StateItem(value)); seen.Add(item.Id); }
        }
        foreach (var value in state.Values.Where(x => x != null && !String.IsNullOrEmpty(x.Id) && !seen.Contains(x.Id)).OrderBy(x => x.Id,StringComparer.OrdinalIgnoreCase))
            items.Add(StateItem(value));
        return Files.Json.Serialize(new Dictionary<string,object> { { "schema",1 }, { "items",items } });
    }

    static Dictionary<string,object> StateItem(QolItem item) {
        var d = new Dictionary<string,object> {
            { "id",item.Id }, { "enabled",item.Enabled }, { "installed",item.Installed }, { "healthy",item.Healthy }
        };
        if (!String.IsNullOrEmpty(item.Version)) d["version"] = item.Version;
        return d;
    }

    static void SaveState(QolCatalog catalog,Dictionary<string,QolItem> state,string home) {
        try {
            string json = SerializeState(catalog,state), before = null;
            if (File.Exists(Qol.StateFile)) before = File.ReadAllText(Qol.StateFile);
            if (String.Equals(before,json,StringComparison.Ordinal)) return;
            Files.WriteAtomic(Qol.StateFile,json);
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            if (home != null && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"QoL: state.json could not be saved: " + e.Message);
        }
    }

    static bool InStore(string path) {
        try {
            if (String.IsNullOrWhiteSpace(path)) return false;
            string full = Path.GetFullPath(path.Trim().Trim('"')), root = Path.GetFullPath(Qol.StoreRoot).TrimEnd('\\','/');
            return full.Equals(root,StringComparison.OrdinalIgnoreCase) || full.StartsWith(root + Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase);
        } catch (Exception e) { if (e is OutOfMemoryException) throw; return false; }
    }
    static string BaseName(string path) {
        try { return Path.GetFileName((path ?? "").Trim().Trim('"')); }
        catch (Exception e) { if (e is OutOfMemoryException) throw; return path ?? ""; }
    }
    static bool Same(string a,string b) { return String.Equals(a,b,StringComparison.OrdinalIgnoreCase); }

    // Basename conflicts that will make the core skip a QoL row; shown on the
    // row (and logged), never written to Preferences or the Mods tab.
    internal static string Conflict(string stateId,Preferences prefs) {
        if (prefs == null) return null;
        var mods = prefs.mods ?? new List<string>();
        var hooks = prefs.scriptHooks ?? new List<string>();
        if (QolRows.IsLive(stateId)) {
            string pluginFile = stateId == Qol.FairRacesId ? Qol.FairRacesFile : stateId == Qol.KeroseneId ? Qol.KeroseneFile : Qol.SpotifyFile;
            foreach (string hook in hooks) {
                if (InStore(hook)) return BaseName(hook);
                if (Same(BaseName(hook),pluginFile) || Same(BaseName(hook),Qol.LoaderFile) || Same(BaseName(hook),Qol.AdapterFile)) return BaseName(hook);
            }
            foreach (string mod in mods) {
                if (Same(BaseName(mod),Qol.LoaderFile) || Same(BaseName(mod),Qol.AdapterFile)) return BaseName(mod);
            }
            return null;
        }
        if (QolRows.IsNative(stateId)) {
            string dll = stateId == Qol.MotelsId ? Qol.MotelsDll : Qol.HomesteadDll;
            foreach (string mod in mods) if (Same(BaseName(mod),dll)) return dll;
            foreach (string hook in hooks) {
                if (InStore(hook)) return BaseName(hook);
                if (Same(BaseName(hook),dll)) return dll;
            }
        }
        return null;
    }
}
}
