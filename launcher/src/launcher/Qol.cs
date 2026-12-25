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

// Hidden QoL launch composition (A1 core). A2 owns downloads, toggles, staging and state.json.
//
// Store root: %LOCALAPPDATA%\Indica\qol (Product.Local when isolated by COROQ_PROFILE_DIR):
//   live\       seeded from {app}\qol\live (copy-if-absent, never overwrite user files): ViceHook.dll,
//               ViceHookKelvaroq.dll, ViceHook.ini, FairRaces.asi/.ini, Kerosene.asi + Kerosene\, vi_radio.asi/.toml
//   native\     download-only native mods: Motels.dll (+ Motels.ini sidecar), homestead.dll + Homestead\
//   state.json  A2-owned activation record, schema 1:
//               {"schema":1,"items":[{"id":"fairraces","enabled":true,"installed":true,"healthy":true,"version":"0.4.1"},
//                ...]}
//               Row ids: fairraces, kerosene, spotify_radio, leonida_motels, homestead (vicehook/vicehook_loader optional).
//               An item absent from state uses the release manifest default for bundled live rows (fairraces ON,
//               kerosene ON, spotify_radio OFF) and stays OFF for download-only native rows. installed/healthy
//               default true when absent; false excludes the row. Files are always re-verified against the pinned
//               manifest size/SHA-256 (and Homestead\ presence), so a stale healthy flag never loads a missing or
//               changed file. A partial-publish marker (.partial-<id>) fails closed for that row even when
//               state.json still says healthy. A2 should write state.json atomically (temp + replace) and keep
//               parked/disabled files out of loading: core only passes the adapter hook and enabled native basenames to the engine.
//
// Launch composition: live plugins are loaded by the single managed ViceHookKelvaroq.dll adapter (ViceHook.dll is
// never passed as a mod/hook); the adapter path is appended to COROQ_LOAD_DLLS after user script hooks. Native rows
// become COROQ_QOL_MODS basenames resolved by the engine from qol\native. User mods/hooks with a conflicting
// basename or pointing into the QoL store suppress the QoL layer (logged). prefs.mods/prefs.scriptHooks are never
// touched; the Mods tab, Removed mods and "N mods on" never see QoL files.
internal static class Qol {
    internal const string NativeVariable = "COROQ_QOL_MODS";
    internal const string LiveFolderName = "live", NativeFolderName = "native", StateFileName = "state.json";
    internal const string AdapterFile = "ViceHookKelvaroq.dll", LoaderFile = "ViceHook.dll";
    internal const string FairRacesId = "fairraces", KeroseneId = "kerosene", SpotifyId = "spotify_radio";
    internal const string MotelsId = "leonida_motels", HomesteadId = "homestead";
    internal const string MotelsDll = "Motels.dll", HomesteadDll = "homestead.dll", HomesteadData = "Homestead";
    internal const string FairRacesFile = "FairRaces.asi", KeroseneFile = "Kerosene.asi", KeroseneFolder = "Kerosene", SpotifyFile = "vi_radio.asi";

    // Test seams (null in normal runs).
    internal static string StoreOverride, ManifestOverride, SeedOverride;

    internal static string StoreRoot { get { return StoreOverride ?? Path.Combine(Product.Local,"Indica","qol"); } }
    internal static string LiveFolder { get { return Path.Combine(StoreRoot,LiveFolderName); } }
    internal static string NativeFolder { get { return Path.Combine(StoreRoot,NativeFolderName); } }
    internal static string StateFile { get { return Path.Combine(StoreRoot,StateFileName); } }
    internal static string ManifestPath { get { return ManifestOverride ?? Path.Combine(Product.Base,"qol","manifest.json"); } }
    internal static string SeedFolder { get { return SeedOverride ?? Path.Combine(Product.Base,"qol","live"); } }

    sealed class Pin { internal long Size; internal string Sha256; }
    sealed class NativeSpec { internal string Id, Dll, DataDir; internal long Size; internal string Sha256; }
    sealed class Manifest {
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

    static Manifest ReadManifest(string path,QolSelection selection,string home) {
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

    internal static int Seed(QolSelection selection,string home) {
        string source = SeedFolder, target = LiveFolder;
        if (!Directory.Exists(source)) return 0;
        int copied = 0;
        try {
            string root = Path.GetFullPath(source).TrimEnd('\\','/');
            foreach (string file in Directory.EnumerateFiles(source,"*",SearchOption.AllDirectories)) {
                try {
                    string full = Path.GetFullPath(file);
                    if (!full.StartsWith(root + Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase)) continue;
                    string dest = Path.Combine(target,full.Substring(root.Length + 1));
                    if (File.Exists(dest)) continue;
                    Directory.CreateDirectory(Path.GetDirectoryName(dest));
                    File.Copy(full,dest,false);
                    copied++;
                } catch (Exception e) { if (e is OutOfMemoryException) throw; LogLine(selection,home,"seed skipped a file: " + e.Message); }
            }
        } catch (Exception e) { if (e is OutOfMemoryException) throw; LogLine(selection,home,"seed stopped: " + e.Message); }
        if (copied > 0) LogLine(selection,home,"seeded " + copied + " file(s) into the hidden live folder");
        return copied;
    }

    static Pin Pinned(Manifest manifest,string liveRelative) {
        Pin pin;
        return manifest.Pins.TryGetValue(Norm("live/" + liveRelative),out pin) ? pin : null;
    }
    static bool Matches(string path,Pin pin) {
        if (pin == null || String.IsNullOrEmpty(pin.Sha256) || pin.Size <= 0) return false;
        try {
            if (!File.Exists(path)) return false;
            if (new FileInfo(path).Length != pin.Size) return false;
            using (var stream = File.OpenRead(path)) return String.Equals(Files.Hash(stream),pin.Sha256,StringComparison.OrdinalIgnoreCase);
        } catch (Exception e) { if (e is OutOfMemoryException) throw; return false; }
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
        Seed(selection,home);
        Manifest manifest = ReadManifest(ManifestPath,selection,home);
        if (manifest == null) return selection;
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
            string why;
            if (!CheckLive(manifest,file,out why)) { LogLine(selection,home,id + " is not loaded: " + why); continue; }
            if (id == KeroseneId && !Directory.Exists(Path.Combine(LiveFolder,KeroseneFolder))) { LogLine(selection,home,"kerosene is not loaded: Kerosene\\ is missing from the hidden live folder"); continue; }
            livePlugins.Add(id);
        }
        selection.LivePlugins.AddRange(livePlugins);
        if (livePlugins.Count > 0) {
            bool liveConflict = userMods.Any(n => Files.Names.Equals(n,LoaderFile) || Files.Names.Equals(n,AdapterFile))
                || userHooks.Any(h => WithinStore(h) || Files.Names.Equals(BaseName(h),LoaderFile) || Files.Names.Equals(BaseName(h),AdapterFile));
            string adapterPath = Path.Combine(LiveFolder,AdapterFile);
            if (liveConflict) LogLine(selection,home,"the live layer is not loaded: a user mod or script hook conflicts with the QoL ViceHook files");
            else {
                string why;
                if (!CheckLive(manifest,LoaderFile,out why) || !CheckLive(manifest,AdapterFile,out why)) LogLine(selection,home,"the live layer is not loaded: " + why);
                else if (userHooks.Any(h => SamePath(h,adapterPath))) LogLine(selection,home,"the adapter is already listed as a user script hook: not added twice");
                else {
                    string existing = env["COROQ_LOAD_DLLS"];
                    env["COROQ_LOAD_DLLS"] = String.IsNullOrEmpty(existing) ? adapterPath : existing + ";" + adapterPath;
                    selection.AdapterHook = adapterPath;
                }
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
