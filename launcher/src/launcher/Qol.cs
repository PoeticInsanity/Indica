// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Collections.Specialized;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed class QolItem {
    internal string Id, Version;
    internal bool Enabled, Installed = true, Healthy = true;
}

internal sealed class QolSelection {
    internal readonly List<string> LivePlugins = new List<string>();
    internal readonly List<string> NativeMods = new List<string>();
    internal string AdapterHook;
    internal readonly List<string> Log = new List<string>();
    internal bool Active { get { return AdapterHook != null || NativeMods.Count > 0; } }
}

// Hidden QoL launch composition and live-store enforcement (A1 core).
//
// Store root: %LOCALAPPDATA%\Indica\qol (Product.Local when isolated by COROQ_PROFILE_DIR):
//   live\       ONLY files of enabled, verified live plugins (FairRaces.asi/.ini, Kerosene.asi + Kerosene\,
//               vi_radio.asi/.toml + their runtime files) plus ViceHook.dll, ViceHookKelvaroq.dll and ViceHook.ini
//               when at least one live plugin is enabled. Disabled, unhealthy, conflicted or partial rows never
//               leave any file here, so ViceHook auto-discovery can only see enabled plugins.
//   parked\     files moved out of live\ while their row is disabled/inactive: parked\<rowId>\..., parked\shared\...,
//               parked\other\... for unknown files. Parked config/data is preserved; parked binaries are re-verified
//               against the pinned manifest size/SHA-256 before ever returning to live\.
//   native\     download-only native mods: Motels.dll (+ Motels.ini sidecar), homestead.dll + Homestead\
//   state.json  activation record, schema 1:
//               {"schema":1,"items":[{"id":"fairraces","enabled":true,"installed":true,"healthy":true,"version":"0.4.1"},
//                ...]}
//               Row ids: fairraces, kerosene, spotify_radio, leonida_motels, homestead (vicehook/vicehook_loader optional).
//               An item absent from state uses the release manifest default for bundled live rows (fairraces ON,
//               kerosene ON, spotify_radio OFF) and stays OFF for download-only native rows. installed/healthy
//               default true when absent; false excludes the row. Files are always re-verified against the pinned
//               manifest size/SHA-256 (and Homestead\ presence), so a stale healthy flag never loads a missing or
//               changed file. A partial-publish marker (.partial-<id>) fails closed for that row even when
//               state.json still says healthy.
//
// Launch composition: live plugins are loaded by the single managed ViceHookKelvaroq.dll adapter (ViceHook.dll is
// never passed as a mod/hook); the adapter path is appended to COROQ_LOAD_DLLS after user script hooks. Native rows
// become COROQ_QOL_MODS basenames resolved by the engine from qol\native. User mods/hooks with a conflicting
// basename or pointing into the QoL store suppress the conflicting row or live layer (logged). prefs.mods/
// prefs.scriptHooks are never touched; the Mods tab, Removed mods and "N mods on" never see QoL files.
internal static class Qol {
    internal const string NativeVariable = "COROQ_QOL_MODS";
    internal const string LiveFolderName = "live", NativeFolderName = "native", StateFileName = "state.json";
    internal const string AdapterFile = "ViceHookKelvaroq.dll", LoaderFile = "ViceHook.dll";
    internal const string FairRacesId = "fairraces", KeroseneId = "kerosene", SpotifyId = "spotify_radio";
    internal const string MotelsId = "leonida_motels", HomesteadId = "homestead";
    internal const string MotelsDll = "Motels.dll", HomesteadDll = "homestead.dll", HomesteadData = "Homestead";
    internal const string FairRacesFile = "FairRaces.asi", KeroseneFile = "Kerosene.asi", KeroseneFolder = "Kerosene", SpotifyFile = "vi_radio.asi";
    internal const string ParkedFolderName = "parked", SharedOwner = "shared", OtherOwner = "other";
    internal static readonly string[] LiveRowIds = { FairRacesId, KeroseneId, SpotifyId };

    // Test seams (null in normal runs).
    internal static string StoreOverride, ManifestOverride, SeedOverride;

    internal static string StoreRoot { get { return StoreOverride ?? Path.Combine(Product.Local,"Indica","qol"); } }
    internal static string LiveFolder { get { return Path.Combine(StoreRoot,LiveFolderName); } }
    internal static string NativeFolder { get { return Path.Combine(StoreRoot,NativeFolderName); } }
    internal static string StateFile { get { return Path.Combine(StoreRoot,StateFileName); } }
    internal static string ParkedFolder { get { return Path.Combine(StoreRoot,ParkedFolderName); } }
    internal static string ParkedFor(string owner) { return Path.Combine(ParkedFolder,owner); }
    internal static string ManifestPath { get { return ManifestOverride ?? Path.Combine(Product.Base,"qol","manifest.json"); } }
    internal static string SeedFolder { get { return SeedOverride ?? Path.Combine(Product.Base,"qol","live"); } }

    internal sealed class Pin { internal long Size; internal string Sha256; }
    internal sealed class NativeSpec { internal string Id, Dll, DataDir; internal long Size; internal string Sha256; }
    internal sealed class Manifest {
        internal readonly Dictionary<string,bool> Defaults = new Dictionary<string,bool>(StringComparer.OrdinalIgnoreCase);
        internal readonly Dictionary<string,Pin> Pins = new Dictionary<string,Pin>(StringComparer.OrdinalIgnoreCase);
        internal readonly Dictionary<string,NativeSpec> Native = new Dictionary<string,NativeSpec>(StringComparer.OrdinalIgnoreCase);
    }

    static string Norm(string path) { return (path ?? "").Replace('\\','/').TrimStart('/'); }
    static bool BoolOf(Dictionary<string,object> d,string key,bool fallback) {
        object value;
        if (!d.TryGetValue(key,out value) || value == null) return fallback;
        if (value is bool) return (bool)value;
        bool parsed;
        return value is string && Boolean.TryParse((string)value,out parsed) ? parsed : fallback;
    }
    static bool WithinStore(string path) {
        try {
            if (String.IsNullOrWhiteSpace(path)) return false;
            string full = Path.GetFullPath(path), root = Path.GetFullPath(StoreRoot).TrimEnd('\\','/');
            return full.Equals(root,StringComparison.OrdinalIgnoreCase) || full.StartsWith(root + Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase);
        } catch (Exception e) { if (e is OutOfMemoryException) throw; return false; }
    }
    static string BaseName(string path) {
        try { return Path.GetFileName((path ?? "").Trim().Trim('"')); }
        catch (Exception e) { if (e is OutOfMemoryException) throw; return path ?? ""; }
    }
    static bool SamePath(string a,string b) {
        try { return String.Equals(Path.GetFullPath(a),Path.GetFullPath(b),StringComparison.OrdinalIgnoreCase); }
        catch (Exception e) { if (e is OutOfMemoryException) throw; return false; }
    }
    static List<string> SplitList(string value) {
        return (value ?? "").Split(';').Select(x => x.Trim()).Where(x => x.Length > 0).ToList();
    }
    static void LogLine(QolSelection selection,string home,string text) {
        selection.Log.Add(text);
        if (home != null && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"QoL: " + text);
    }
    static bool BlockedByPartialMarker(QolSelection selection,string home,string id) {
        bool present;
        try { present = File.Exists(QolStore.PartialMarker(id)); }
        catch (Exception e) { if (e is OutOfMemoryException) throw; present = true; }
        if (!present) return false;
        LogLine(selection,home,id + " is not loaded: a partial install marker (.partial-" + id + ") is present");
        return true;
    }

    internal static Manifest ReadManifest(string path,QolSelection selection,string home) {
        if (!File.Exists(path)) {
            LogLine(selection,home,"manifest missing at " + Product.Shown(path) + ": the QoL layer is not loaded");
            return null;
        }
        try {
            Dictionary<string,object> root = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
            object value;
            if (root == null || !root.TryGetValue("schema",out value) || Convert.ToInt64(value) != 1) {
                LogLine(selection,home,"manifest has an unknown format: the QoL layer is not loaded");
                return null;
            }
            var m = new Manifest();
            if (root.TryGetValue("components",out value) && value is ArrayList) {
                foreach (Dictionary<string,object> c in (ArrayList)value) {
                    object raw;
                    string id = c.TryGetValue("id",out raw) ? raw as string : null;
                    if (String.IsNullOrWhiteSpace(id)) continue;
                    if (c.TryGetValue("default_enabled",out raw) && raw is bool) m.Defaults[id] = (bool)raw;
                }
            }
            if (root.TryGetValue("download_only",out value) && value is Dictionary<string,object>) {
                Dictionary<string,object> download = (Dictionary<string,object>)value;
                object entriesValue;
                if (download.TryGetValue("entries",out entriesValue) && entriesValue is ArrayList) {
                    foreach (Dictionary<string,object> e in (ArrayList)entriesValue) {
                        object raw;
                        string id = e.TryGetValue("id",out raw) ? raw as string : null;
                        if (String.IsNullOrWhiteSpace(id)) continue;
                        if (e.TryGetValue("default_enabled",out raw) && raw is bool) m.Defaults[id] = (bool)raw;
                        object dlValue, filesValue;
                        if (!e.TryGetValue("download",out dlValue) || !(dlValue is Dictionary<string,object>)) continue;
                        if (!((Dictionary<string,object>)dlValue).TryGetValue("runtime_files",out filesValue) || !(filesValue is ArrayList)) continue;
                        var spec = new NativeSpec { Id = id };
                        foreach (Dictionary<string,object> file in (ArrayList)filesValue) {
                            object relValue;
                            string rel = file.TryGetValue("path",out relValue) ? relValue as string : null;
                            if (String.IsNullOrWhiteSpace(rel)) continue;
                            if (rel.EndsWith("/",StringComparison.Ordinal) || rel.EndsWith("\\",StringComparison.Ordinal)) { spec.DataDir = rel.TrimEnd('/','\\'); continue; }
                            if (!rel.EndsWith(".dll",StringComparison.OrdinalIgnoreCase)) continue;
                            object sizeValue, shaValue;
                            if (file.TryGetValue("size",out sizeValue) && sizeValue != null) spec.Size = Convert.ToInt64(sizeValue);
                            spec.Sha256 = file.TryGetValue("sha256",out shaValue) ? (shaValue as string ?? "").ToLowerInvariant() : null;
                            if (spec.Sha256 != null) spec.Dll = BaseName(rel);
                        }
                        if (spec.Dll != null) m.Native[id] = spec;
                    }
                }
            }
            if (root.TryGetValue("files",out value) && value is ArrayList) {
                foreach (Dictionary<string,object> f in (ArrayList)value) {
                    object raw;
                    string rel = f.TryGetValue("path",out raw) ? raw as string : null;
                    if (String.IsNullOrWhiteSpace(rel)) continue;
                    long size = 0; object sizeValue, shaValue;
                    if (f.TryGetValue("size",out sizeValue) && sizeValue != null) size = Convert.ToInt64(sizeValue);
                    m.Pins[Norm(rel)] = new Pin { Size = size, Sha256 = f.TryGetValue("sha256",out shaValue) ? (shaValue as string ?? "").ToLowerInvariant() : "" };
                }
            }
            return m;
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            LogLine(selection,home,"manifest unreadable: " + e.Message + ": the QoL layer is not loaded");
            return null;
        }
    }

    internal static Dictionary<string,QolItem> ReadState(string path,QolSelection selection = null,string home = null) {
        var items = new Dictionary<string,QolItem>(StringComparer.OrdinalIgnoreCase);
        selection = selection ?? new QolSelection();
        if (!File.Exists(path)) return items;
        try {
            Dictionary<string,object> root = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
            if (root == null) return items;
            object value;
            if (root.TryGetValue("schema",out value) && Convert.ToInt64(value) != 1) {
                LogLine(selection,home,"state.json has an unknown schema: no QoL add-ons loaded");
                return new Dictionary<string,QolItem>(StringComparer.OrdinalIgnoreCase);
            }
            if (!root.TryGetValue("items",out value) || !(value is ArrayList)) return items;
            foreach (Dictionary<string,object> d in (ArrayList)value) {
                object raw;
                string id = d.TryGetValue("id",out raw) ? raw as string : null;
                if (String.IsNullOrWhiteSpace(id)) continue;
                object versionValue;
                items[id] = new QolItem { Id = id, Enabled = BoolOf(d,"enabled",false), Installed = BoolOf(d,"installed",true), Healthy = BoolOf(d,"healthy",true),
                    Version = d.TryGetValue("version",out versionValue) ? versionValue as string : null };
            }
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            LogLine(selection,home,"state.json unreadable: " + e.Message + ": no QoL add-ons loaded");
            items.Clear();
        }
        return items;
    }

    static bool OwnedByPrefix(string rel,string prefix) {
        if (!rel.StartsWith(prefix,StringComparison.OrdinalIgnoreCase)) return false;
        if (rel.Length == prefix.Length) return true;
        char c = rel[prefix.Length];
        return c == '.' || c == '_' || c == '-' || c == '/' || c == ' ';
    }
    internal static string LiveOwner(string relative) {
        string rel = Norm(relative);
        if (rel.Length == 0) return null;
        if (OwnedByPrefix(rel,"FairRaces")) return FairRacesId;
        if (OwnedByPrefix(rel,"Kerosene")) return KeroseneId;
        if (OwnedByPrefix(rel,"vi_radio")) return SpotifyId;
        if (OwnedByPrefix(rel,"ViceHook") || OwnedByPrefix(rel,"ViceHookKelvaroq")) return SharedOwner;
        return null;
    }
    internal static string PluginFileOf(string id) {
        if (String.Equals(id,FairRacesId,StringComparison.OrdinalIgnoreCase)) return FairRacesFile;
        if (String.Equals(id,KeroseneId,StringComparison.OrdinalIgnoreCase)) return KeroseneFile;
        if (String.Equals(id,SpotifyId,StringComparison.OrdinalIgnoreCase)) return SpotifyFile;
        return null;
    }
    internal static bool IsLiveRowId(string id) { return PluginFileOf(id) != null; }
    internal static bool IsBinary(string relative) {
        string rel = Norm(relative);
        return rel.EndsWith(".asi",StringComparison.OrdinalIgnoreCase) || rel.EndsWith(".dll",StringComparison.OrdinalIgnoreCase);
    }
    internal static Pin PinFor(Manifest manifest,string relative) {
        Pin pin;
        return manifest != null && manifest.Pins.TryGetValue(Norm("live/" + Norm(relative)),out pin) ? pin : null;
    }
    internal static bool PinMatches(string path,Pin pin) {
        if (pin == null || String.IsNullOrEmpty(pin.Sha256) || pin.Size <= 0) return false;
        try {
            if (String.IsNullOrEmpty(path) || !File.Exists(path)) return false;
            if (new FileInfo(path).Length != pin.Size) return false;
            using (var stream = File.OpenRead(path)) return String.Equals(Files.Hash(stream),pin.Sha256,StringComparison.OrdinalIgnoreCase);
        } catch (Exception e) { if (e is OutOfMemoryException) throw; return false; }
    }
    static Pin Pinned(Manifest manifest,string liveRelative) { return PinFor(manifest,liveRelative); }
    static bool Matches(string path,Pin pin) { return PinMatches(path,pin); }

    static List<string> FilesUnder(string folder) {
        var found = new List<string>();
        if (String.IsNullOrEmpty(folder)) return found;
        try {
            if (!Directory.Exists(folder)) return found;
            string root = Path.GetFullPath(folder).TrimEnd('\\','/');
            foreach (string file in Directory.EnumerateFiles(folder,"*",SearchOption.AllDirectories)) {
                string full = Path.GetFullPath(file);
                if (!full.StartsWith(root + Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase)) continue;
                found.Add(full.Substring(root.Length + 1).Replace('\\','/'));
            }
            found.Sort(StringComparer.OrdinalIgnoreCase);
        } catch (Exception e) { if (e is OutOfMemoryException) throw; }
        return found;
    }
    static string FullIn(string folder,string relative) { return Path.Combine(folder,relative.Replace('/',Path.DirectorySeparatorChar)); }
    static void CleanEmptyFolders(string root) {
        try {
            if (String.IsNullOrEmpty(root) || !Directory.Exists(root)) return;
            foreach (string dir in Directory.GetDirectories(root,"*",SearchOption.AllDirectories).OrderByDescending(d => d.Length)) {
                try { if (Directory.GetFileSystemEntries(dir).Length == 0) Directory.Delete(dir); } catch (Exception e) { if (e is OutOfMemoryException) throw; }
            }
        } catch (Exception e) { if (e is OutOfMemoryException) throw; }
    }
    static bool CopyOver(string source,string destination) {
        try {
            Directory.CreateDirectory(Path.GetDirectoryName(destination));
            File.Copy(source,destination,true);
            return true;
        } catch (Exception e) { if (e is OutOfMemoryException) throw; return false; }
    }
    static bool PublishVerified(string source,Pin pin,string destination) {
        string temp = destination + ".qol-verify-" + Guid.NewGuid().ToString("N") + ".tmp";
        try {
            Directory.CreateDirectory(Path.GetDirectoryName(destination));
            File.Copy(source,temp,false);
            if (!PinMatches(temp,pin)) return false;
            Files.Publish(temp,destination);
            return true;
        } catch (Exception e) { if (e is OutOfMemoryException) throw; return false; }
        finally { try { if (File.Exists(temp)) File.Delete(temp); } catch (Exception) { } }
    }
    static bool ParkFileFromLive(string relative,string owner,QolSelection selection,string home) {
        string src = FullIn(LiveFolder,relative), dest = FullIn(ParkedFor(owner),relative);
        try {
            if (!File.Exists(src)) return true;
            Directory.CreateDirectory(Path.GetDirectoryName(dest));
            File.Copy(src,dest,true);
            File.Delete(src);
            return !File.Exists(src);
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            LogLine(selection,home,"could not park " + relative + " outside the live folder: " + e.Message);
            return false;
        }
    }
    internal static bool ParkLiveOwner(string owner,QolSelection selection,string home) {
        if (String.IsNullOrEmpty(owner) || !Directory.Exists(LiveFolder)) return true;
        bool ok = true;
        foreach (string rel in FilesUnder(LiveFolder)) {
            if (!String.Equals(LiveOwner(rel),owner,StringComparison.OrdinalIgnoreCase)) continue;
            if (!ParkFileFromLive(rel,owner,selection,home)) ok = false;
        }
        CleanEmptyFolders(LiveFolder);
        return ok;
    }
    // Parks every file in live\ that does not belong to an active row (or shared files when at least one
    // row is active). Returns false when something could not be removed; callers must then fail closed.
    internal static bool SyncLive(Manifest manifest,IEnumerable<string> activeRows,QolSelection selection,string home) {
        var keep = new HashSet<string>(activeRows ?? Enumerable.Empty<string>(),StringComparer.OrdinalIgnoreCase);
        bool any = keep.Count > 0;
        if (!Directory.Exists(LiveFolder)) return true;
        bool ok = true;
        foreach (string rel in FilesUnder(LiveFolder)) {
            string owner = LiveOwner(rel);
            if (owner != null && owner != SharedOwner && keep.Contains(owner)) continue;
            if (owner == SharedOwner && any) continue;
            if (!ParkFileFromLive(rel,owner == null ? OtherOwner : owner,selection,home)) ok = false;
        }
        CleanEmptyFolders(LiveFolder);
        return ok;
    }

    // Restores one row's files from parked\ (verified binaries only) and the bundled seed (copy-if-absent;
    // binaries must match the manifest pin) and makes sure the pinned plugin binary is valid in live\.
    internal static bool ReconcileRowLive(Manifest manifest,string id,QolSelection selection,string home) {
        string plugin = PluginFileOf(id);
        if (manifest == null || plugin == null) return false;
        string parked = ParkedFor(id);
        if (Directory.Exists(parked)) {
            foreach (string rel in FilesUnder(parked)) {
                if (!String.Equals(LiveOwner(rel),id,StringComparison.OrdinalIgnoreCase)) continue;
                string src = FullIn(parked,rel), dest = FullIn(LiveFolder,rel);
                if (IsBinary(rel)) {
                    Pin pin = PinFor(manifest,rel);
                    if (!PinMatches(src,pin)) {
                        LogLine(selection,home,id + ": parked " + rel + " is damaged (pinned size/SHA-256 mismatch); not restored");
                        continue;
                    }
                    if (PinMatches(dest,pin)) { try { File.Delete(src); } catch (Exception) { } continue; }
                    if (PublishVerified(src,pin,dest)) { try { File.Delete(src); } catch (Exception) { } }
                    else LogLine(selection,home,id + ": parked " + rel + " could not be restored");
                } else {
                    if (!CopyOver(src,dest)) { LogLine(selection,home,id + ": parked " + rel + " could not be restored"); continue; }
                    try { File.Delete(src); } catch (Exception) { }
                }
            }
            CleanEmptyFolders(parked);
        }
        string livePlugin = FullIn(LiveFolder,plugin);
        Pin pp = PinFor(manifest,plugin);
        if (!PinMatches(livePlugin,pp)) {
            if (File.Exists(livePlugin)) ParkFileFromLive(plugin,id,selection,home);
            string seed = FullIn(SeedFolder,plugin);
            if (!PinMatches(seed,pp)) {
                LogLine(selection,home,id + " is not loaded: " + plugin + " is missing from the live folder and no verified bundled copy is available");
                return false;
            }
            if (!PublishVerified(seed,pp,livePlugin)) {
                LogLine(selection,home,id + " is not loaded: " + plugin + " could not be restored from the verified bundled copy");
                return false;
            }
        }
        int seeded = 0;
        foreach (string rel in FilesUnder(SeedFolder)) {
            if (!String.Equals(LiveOwner(rel),id,StringComparison.OrdinalIgnoreCase)) continue;
            string dest = FullIn(LiveFolder,rel);
            if (File.Exists(dest)) continue;
            string src = FullIn(SeedFolder,rel);
            if (IsBinary(rel) && !PinMatches(src,PinFor(manifest,rel))) continue;
            if (CopyOver(src,dest)) seeded++;
        }
        if (seeded > 0) LogLine(selection,home,"seeded " + seeded + " file(s) into the hidden live folder for " + id);
        if (String.Equals(id,KeroseneId,StringComparison.OrdinalIgnoreCase) && !Directory.Exists(Path.Combine(LiveFolder,KeroseneFolder))) {
            LogLine(selection,home,"kerosene is not loaded: Kerosene\\ is missing from the hidden live folder");
            return false;
        }
        string why;
        if (!CheckLive(manifest,plugin,out why)) { LogLine(selection,home,id + " is not loaded: " + why); return false; }
        return true;
    }

    // Restores only the verified shared loader/adapter and the shared config file when at least one live
    // row is active. Invalid live shared binaries are parked out of live\ before any repair attempt.
    internal static bool EnsureSharedLive(Manifest manifest,QolSelection selection,string home) {
        if (manifest == null) return false;
        string parked = ParkedFor(SharedOwner);
        if (Directory.Exists(parked)) {
            foreach (string rel in FilesUnder(parked)) {
                if (!String.Equals(LiveOwner(rel),SharedOwner,StringComparison.OrdinalIgnoreCase)) continue;
                string src = FullIn(parked,rel), dest = FullIn(LiveFolder,rel);
                if (IsBinary(rel)) {
                    Pin pin = PinFor(manifest,rel);
                    if (!PinMatches(src,pin)) { LogLine(selection,home,"parked " + rel + " is damaged (pinned size/SHA-256 mismatch); not restored"); continue; }
                    if (PinMatches(dest,pin)) { try { File.Delete(src); } catch (Exception) { } continue; }
                    if (PublishVerified(src,pin,dest)) { try { File.Delete(src); } catch (Exception) { } }
                    else LogLine(selection,home,"parked " + rel + " could not be restored");
                } else {
                    if (!CopyOver(src,dest)) { LogLine(selection,home,"parked " + rel + " could not be restored"); continue; }
                    try { File.Delete(src); } catch (Exception) { }
                }
            }
            CleanEmptyFolders(parked);
        }
        foreach (string file in new[]{ LoaderFile, AdapterFile }) {
            string live = FullIn(LiveFolder,file);
            Pin pin = PinFor(manifest,file);
            if (PinMatches(live,pin)) continue;
            if (File.Exists(live)) ParkFileFromLive(file,SharedOwner,selection,home);
            string seed = FullIn(SeedFolder,file);
            if (!PinMatches(seed,pin)) {
                LogLine(selection,home,"the live layer is not loaded: " + file + (pin == null ? " has no pinned size/SHA-256 in the manifest" : " is missing from the live folder and no verified bundled copy is available"));
                return false;
            }
            if (!PublishVerified(seed,pin,live)) {
                LogLine(selection,home,"the live layer is not loaded: " + file + " could not be restored from the verified bundled copy");
                return false;
            }
        }
        string liveIni = FullIn(LiveFolder,"ViceHook.ini"), seedIni = FullIn(SeedFolder,"ViceHook.ini");
        if (!File.Exists(liveIni) && File.Exists(seedIni)) {
            try { Directory.CreateDirectory(LiveFolder); File.Copy(seedIni,liveIni,false); } catch (Exception e) { if (e is OutOfMemoryException) throw; }
        }
        return true;
    }

    // Seed entry point kept for callers/tests: seeds and verifies only rows currently enabled by state/defaults;
    // disabled plugin files are never copied into live\, and any files already there for inactive rows are parked.
    internal static int Seed(QolSelection selection,string home) {
        Manifest manifest = ReadManifest(ManifestPath,selection,home);
        if (manifest == null) { SyncLive(null,new string[0],selection,home); return 0; }
        Dictionary<string,QolItem> state = ReadState(StateFile,selection,home);
        var active = new List<string>();
        foreach (string id in LiveRowIds) {
            QolItem item; bool enabled;
            if (state.TryGetValue(id,out item)) enabled = item.Enabled;
            else { bool fallback; enabled = manifest.Defaults.TryGetValue(id,out fallback) && fallback; }
            if (!enabled) continue;
            if (ReconcileRowLive(manifest,id,selection,home)) active.Add(id);
            else ParkLiveOwner(id,selection,home);
        }
        if (active.Count > 0) {
            if (!EnsureSharedLive(manifest,selection,home)) {
                foreach (string id in active) ParkLiveOwner(id,selection,home);
                active.Clear();
                ParkLiveOwner(SharedOwner,selection,home);
            }
        }
        if (!SyncLive(manifest,active,selection,home)) {
            foreach (string id in active) ParkLiveOwner(id,selection,home);
            active.Clear();
            ParkLiveOwner(SharedOwner,selection,home);
        }
        return active.Count;
    }
    static bool CheckLive(Manifest manifest,string relative,out string why) {
        Pin pin = Pinned(manifest,relative);
        string path = Path.Combine(LiveFolder,relative);
        if (pin == null) { why = relative + " has no pinned size/hash in the manifest"; return false; }
        if (!File.Exists(path)) { why = relative + " is missing from the hidden live folder"; return false; }
        if (!Matches(path,pin)) { why = relative + " does not match its pinned size/SHA-256"; return false; }
        why = null;
        return true;
    }

    internal static QolSelection Apply(StringDictionary env,Preferences prefs,bool allowed,string home = null) {
        var selection = new QolSelection();
        env.Remove(NativeVariable);
        if (!allowed) return selection;
        Manifest manifest = ReadManifest(ManifestPath,selection,home);
        if (manifest == null) { SyncLive(null,new string[0],selection,home); return selection; }
        Dictionary<string,QolItem> state = ReadState(StateFile,selection,home);
        List<string> userMods = SplitList(env[Mods.Variable]);
        List<string> userHooks = SplitList(env["COROQ_LOAD_DLLS"]);
        var livePlugins = new List<string>();

        foreach (var row in new[]{ new KeyValuePair<string,string>(FairRacesId,FairRacesFile), new KeyValuePair<string,string>(KeroseneId,KeroseneFile), new KeyValuePair<string,string>(SpotifyId,SpotifyFile) }) {
            string id = row.Key, file = row.Value;
            QolItem item;
            bool enabled;
            if (state.TryGetValue(id,out item)) {
                if (!item.Enabled) continue;
                enabled = true;
            } else {
                bool fallback;
                enabled = manifest.Defaults.TryGetValue(id,out fallback) && fallback;
            }
            if (!enabled) continue;
            if (BlockedByPartialMarker(selection,home,id)) continue;
            if (item != null && (!item.Installed || !item.Healthy)) { LogLine(selection,home,id + " is not loaded: not installed or reported unhealthy"); continue; }
            if (userHooks.Any(h => WithinStore(h) || Files.Names.Equals(BaseName(h),file))) { LogLine(selection,home,id + " is not loaded: a user script hook conflicts with " + file); continue; }
            if (!ReconcileRowLive(manifest,id,selection,home)) continue;
            string why;
            if (!CheckLive(manifest,file,out why)) { LogLine(selection,home,id + " is not loaded: " + why); continue; }
            if (id == KeroseneId && !Directory.Exists(Path.Combine(LiveFolder,KeroseneFolder))) { LogLine(selection,home,"kerosene is not loaded: Kerosene\\ is missing from the hidden live folder"); continue; }
            livePlugins.Add(id);
        }
        bool liveConflict = userMods.Any(n => Files.Names.Equals(n,LoaderFile) || Files.Names.Equals(n,AdapterFile))
            || userHooks.Any(h => WithinStore(h) || Files.Names.Equals(BaseName(h),LoaderFile) || Files.Names.Equals(BaseName(h),AdapterFile));
        string adapterPath = Path.Combine(LiveFolder,AdapterFile);
        bool sharedOk = false;
        if (livePlugins.Count > 0) {
            if (liveConflict) LogLine(selection,home,"the live layer is not loaded: a user mod or script hook conflicts with the QoL ViceHook files");
            else sharedOk = EnsureSharedLive(manifest,selection,home);
        }
        // A suppressed shared layer means no live plugin can load: park the rows too instead of leaving
        // plugin files exposed in live\. Then enforce the actual load surface: only eligible enabled rows
        // stay in live\; disabled, unhealthy, conflicted or partial rows and unknown files are parked.
        if (livePlugins.Count > 0 && !sharedOk) {
            foreach (string id in livePlugins) ParkLiveOwner(id,selection,home);
            livePlugins.Clear();
            ParkLiveOwner(SharedOwner,selection,home);
        }
        if (!SyncLive(manifest,livePlugins,selection,home)) {
            LogLine(selection,home,"the live layer is not loaded: a file that must be parked remained in the hidden live folder");
            foreach (string id in livePlugins) ParkLiveOwner(id,selection,home);
            livePlugins.Clear();
            sharedOk = false;
            ParkLiveOwner(SharedOwner,selection,home);
        }
        selection.LivePlugins.AddRange(livePlugins);
        if (livePlugins.Count > 0 && sharedOk && !liveConflict) {
            if (userHooks.Any(h => SamePath(h,adapterPath))) LogLine(selection,home,"the adapter is already listed as a user script hook: not added twice");
            else {
                string existing = env["COROQ_LOAD_DLLS"];
                env["COROQ_LOAD_DLLS"] = String.IsNullOrEmpty(existing) ? adapterPath : existing + ";" + adapterPath;
                selection.AdapterHook = adapterPath;
            }
        }

        foreach (var row in new[]{ new KeyValuePair<string,string>(MotelsId,MotelsDll), new KeyValuePair<string,string>(HomesteadId,HomesteadDll) }) {
            string id = row.Key, expected = row.Value;
            QolItem item;
            if (!state.TryGetValue(id,out item) || !item.Enabled) continue;
            if (BlockedByPartialMarker(selection,home,id)) continue;
            if (!item.Installed || !item.Healthy) { LogLine(selection,home,id + " is not loaded: not installed or reported unhealthy"); continue; }
            NativeSpec spec;
            if (!manifest.Native.TryGetValue(id,out spec) || !String.Equals(spec.Dll,expected,StringComparison.OrdinalIgnoreCase) || String.IsNullOrEmpty(spec.Sha256)) {
                LogLine(selection,home,id + " is not loaded: the manifest has no pinned native file for it");
                continue;
            }
            string path = Path.Combine(NativeFolder,spec.Dll);
            if (!Matches(path,new Pin { Size = spec.Size, Sha256 = spec.Sha256 })) { LogLine(selection,home,id + " is not loaded: " + spec.Dll + " is missing or does not match its pinned size/SHA-256"); continue; }
            if (id == HomesteadId && (!String.Equals(spec.DataDir,HomesteadData,StringComparison.OrdinalIgnoreCase) || !Directory.Exists(Path.Combine(NativeFolder,HomesteadData)))) {
                LogLine(selection,home,"homestead is not loaded: the Homestead data folder is missing beside homestead.dll");
                continue;
            }
            if (userMods.Any(n => Files.Names.Equals(n,spec.Dll))) { LogLine(selection,home,id + " is not loaded: a user mod with the same name (" + spec.Dll + ") is enabled"); continue; }
            if (userHooks.Any(h => WithinStore(h) || Files.Names.Equals(BaseName(h),spec.Dll))) { LogLine(selection,home,id + " is not loaded: a user script hook conflicts with " + spec.Dll); continue; }
            selection.NativeMods.Add(spec.Dll);
        }
        if (selection.NativeMods.Count > 0) env[NativeVariable] = String.Join(";",selection.NativeMods);
        return selection;
    }
}
}
