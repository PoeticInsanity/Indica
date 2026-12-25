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

// A2 QoL store manager: reads and writes the hidden state.json (schema 1) and
// verifies files/sizes/SHA-256 against qol/manifest.json independently of
// Preferences. Disabling a row writes enabled=false; files are never deleted
// or renamed for an off row.
internal static class QolStore {
    static readonly object gate = new object();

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

    static void Health(QolCatalog catalog,QolCatalogItem item,out bool installed,out bool healthy,out string errorKey) {
        installed = false; healthy = false; errorKey = null;
        if (!item.DownloadOnly) {
            string pluginFile = item.Id == Qol.FairRacesId ? Qol.FairRacesFile : item.Id == Qol.KeroseneId ? Qol.KeroseneFile : Qol.SpotifyFile;
            string loader = Path.Combine(Qol.LiveFolder,Qol.LoaderFile), adapter = Path.Combine(Qol.LiveFolder,Qol.AdapterFile), plugin = Path.Combine(Qol.LiveFolder,pluginFile);
            bool folder = item.Id != Qol.KeroseneId || Directory.Exists(Path.Combine(Qol.LiveFolder,Qol.KeroseneFolder));
            installed = File.Exists(loader) && File.Exists(adapter) && File.Exists(plugin) && folder;
            if (!installed) { errorKey = "qolStatusMissing"; return; }
            QolPin pluginPin = PinOf(catalog,"live/" + pluginFile), loaderPin = PinOf(catalog,"live/" + Qol.LoaderFile), adapterPin = PinOf(catalog,"live/" + Qol.AdapterFile);
            if (!catalog.ManifestOk || pluginPin == null || loaderPin == null || adapterPin == null) { errorKey = "qolStatusManifestMissing"; return; }
            if (!FileMatches(plugin,pluginPin.Size,pluginPin.Sha256) || !FileMatches(loader,loaderPin.Size,loaderPin.Sha256) || !FileMatches(adapter,adapterPin.Size,adapterPin.Sha256) || !folder) {
                errorKey = "qolStatusDamaged"; return;
            }
            healthy = true;
            return;
        }
        string dll = ExpectedDll(item), dataDir = ExpectedDataDir(item);
        string dllPath = Path.Combine(Qol.NativeFolder,dll);
        bool dataOk = String.IsNullOrEmpty(dataDir) || Directory.Exists(Path.Combine(Qol.NativeFolder,dataDir));
        installed = File.Exists(dllPath) && dataOk;
        if (!item.RuntimePinValid || String.IsNullOrEmpty(item.RuntimeDllSha256) || item.RuntimeDllSize <= 0) {
            errorKey = "qolStatusManifestMissing"; return;
        }
        if (!installed) { errorKey = "qolStatusMissing"; return; }
        if (!catalog.ManifestOk) { errorKey = "qolStatusManifestMissing"; return; }
        if (!FileMatches(dllPath,item.RuntimeDllSize,item.RuntimeDllSha256) || !dataOk) { errorKey = "qolStatusDamaged"; return; }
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
            if (enabled) Qol.Seed(new QolSelection(),home);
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
        if (seedLive) {
            try { Qol.Seed(new QolSelection(),home); }
            catch (Exception e) { if (e is OutOfMemoryException) throw; }
        }
        var snapshot = new QolSnapshot { Catalog = catalog };
        foreach (var item in catalog.Items) {
            QolItem existing;
            state.TryGetValue(item.Id,out existing);
            bool enabled = existing != null ? existing.Enabled : item.DefaultEnabled;
            bool installed, healthy; string errorKey;
            Health(catalog,item,out installed,out healthy,out errorKey);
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
