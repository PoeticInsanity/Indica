// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Collections.Specialized;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class QolChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("qol: " + what); }
    static string Sha(byte[] data) { using (var s = new MemoryStream(data)) return Files.Hash(s); }
    static byte[] Bytes(string text) { return System.Text.Encoding.UTF8.GetBytes(text); }
    static Dictionary<string,object> Pin(string path,byte[] data) {
        return new Dictionary<string,object> { {"path",path}, {"size",(long)data.Length}, {"sha256",Sha(data)} };
    }
    static Dictionary<string,object> Item(string id,bool enabled,bool installed = true,bool healthy = true) {
        return new Dictionary<string,object> { {"id",id}, {"enabled",enabled}, {"installed",installed}, {"healthy",healthy} };
    }
    static void State(string store,params Dictionary<string,object>[] items) {
        Directory.CreateDirectory(store);
        File.WriteAllText(Path.Combine(store,"state.json"),Files.Json.Serialize(new Dictionary<string,object> { {"schema",1}, {"items",new ArrayList(items)} }));
    }
    static StringDictionary Env(string mods = null,string hooks = null,string qol = null) {
        var env = new StringDictionary();
        if (mods != null) env[Mods.Variable] = mods;
        if (hooks != null) env["COROQ_LOAD_DLLS"] = hooks;
        if (qol != null) env["COROQ_QOL_MODS"] = qol;
        return env;
    }
    static List<string> LiveFiles(string store) {
        string live = Path.Combine(store,"live");
        if (!Directory.Exists(live)) return new List<string>();
        string root = Path.GetFullPath(live).TrimEnd('\\','/');
        return Directory.GetFiles(live,"*",SearchOption.AllDirectories).Select(f => Path.GetFullPath(f).Substring(root.Length + 1).Replace('\\','/'))
            .OrderBy(f => f,StringComparer.OrdinalIgnoreCase).ToList();
    }
    static bool LiveHas(string store,string anyOf) { return LiveFiles(store).Any(f => f.IndexOf(anyOf,StringComparison.OrdinalIgnoreCase) >= 0); }
    static void LiveExactly(string store,string what,params string[] required) {
        var files = LiveFiles(store);
        foreach (string must in required) Need(files.Any(f => String.Equals(f,must,StringComparison.OrdinalIgnoreCase)),what + ": live must contain " + must + " (has " + String.Join(",",files) + ")");
    }
    static void LiveLacksAll(string store,string what,params string[] forbidden) {
        var files = LiveFiles(store);
        foreach (string bad in forbidden) Need(!files.Any(f => String.Equals(f,bad,StringComparison.OrdinalIgnoreCase)),what + ": live must NOT contain " + bad + " (has " + String.Join(",",files) + ")");
    }
    static void ParkedHas(string store,string owner,string rel,string what) {
        string path = Path.Combine(store,"parked",owner,rel.Replace('/',Path.DirectorySeparatorChar));
        Need(File.Exists(path),what + ": parked copy " + owner + "/" + rel + " must exist");
    }
    static void NoLiveAsiOrDll(string store,string what) {
        var bad = LiveFiles(store).Where(f => f.EndsWith(".asi",StringComparison.OrdinalIgnoreCase) || f.EndsWith(".dll",StringComparison.OrdinalIgnoreCase)).ToList();
        Need(bad.Count == 0,what + ": no .asi/.dll may stay in qol\\live (" + String.Join(",",bad) + ")");
    }

    internal static void Run(string root,string home) {
        string store = Path.Combine(root,"qol-store"), seed = Path.Combine(root,"qol-seed"), manifestFile = Path.Combine(root,"qol-manifest.json");
        string oldStore = Qol.StoreOverride, oldSeed = Qol.SeedOverride, oldManifest = Qol.ManifestOverride;
        Qol.StoreOverride = store; Qol.SeedOverride = seed; Qol.ManifestOverride = manifestFile;
        try {
            var live = new Dictionary<string,byte[]> {
                {"ViceHook.dll",Bytes("loader-bytes")}, {"ViceHookKelvaroq.dll",Bytes("adapter-bytes")}, {"ViceHook.ini",Bytes("[keys]\nconsole_key=none\n")},
                {"FairRaces.asi",Bytes("fairraces-asi")}, {"FairRaces.ini",Bytes("fairraces-ini")},
                {"Kerosene.asi",Bytes("kerosene-asi")}, {"Kerosene/settings.ini",Bytes("menu_key=F4\n")},
                {"vi_radio.asi",Bytes("spotify-asi")}, {"vi_radio.toml",Bytes("auto_update = false\n")},
            };
            var motels = Bytes("motels-dll-bytes"); var homestead = Bytes("homestead-dll-bytes");
            Directory.CreateDirectory(seed);
            foreach (var pair in live) {
                string file = Path.Combine(seed,pair.Key); Directory.CreateDirectory(Path.GetDirectoryName(file)); File.WriteAllBytes(file,pair.Value);
            }
            var files = new ArrayList();
            foreach (var pair in live) files.Add(Pin("live/" + pair.Key.Replace('\\','/'),pair.Value));
            var components = new ArrayList {
                new Dictionary<string,object> { {"id","vicehook"}, {"default_enabled",true} },
                new Dictionary<string,object> { {"id","vicehook_loader"}, {"default_enabled",true} },
                new Dictionary<string,object> { {"id","fairraces"}, {"default_enabled",true} },
                new Dictionary<string,object> { {"id","kerosene"}, {"default_enabled",true} },
                new Dictionary<string,object> { {"id","spotify_radio"}, {"default_enabled",false} },
            };
            var entries = new ArrayList {
                new Dictionary<string,object> { {"id","leonida_motels"}, {"default_enabled",false}, {"download",new Dictionary<string,object> { {"runtime_files",new ArrayList { new Dictionary<string,object> { {"path","Motels.dll"}, {"size",(long)motels.Length}, {"sha256",Sha(motels)} } }} }} },
                new Dictionary<string,object> { {"id","homestead"}, {"default_enabled",false}, {"download",new Dictionary<string,object> { {"runtime_files",new ArrayList { new Dictionary<string,object> { {"path","homestead.dll"}, {"size",(long)homestead.Length}, {"sha256",Sha(homestead)} }, new Dictionary<string,object> { {"path","Homestead/"} } }} }} },
            };
            Action writeManifest = delegate {
                File.WriteAllText(manifestFile,Files.Json.Serialize(new Dictionary<string,object> { {"schema",1}, {"components",components}, {"download_only",new Dictionary<string,object> { {"entries",entries} }}, {"files",files} }));
            };
            writeManifest();

            var prefs = new Preferences { onboarded = true, language = "en", data = Path.Combine(root,"qol-data"), cache = Path.Combine(root,"qol-cache") };
            prefs.mods.Add("loose.dll"); prefs.scriptHooks.Add(@"C:\Tools\hook\scripthook.dll");

            // 1. first launch: only enabled rows + shared loader are seeded into live\; disabled Spotify stays out of live\.
            string fairIni = Path.Combine(store,"live","FairRaces.ini"); Directory.CreateDirectory(Path.GetDirectoryName(fairIni)); File.WriteAllText(fairIni,"my own ini");
            var env = Env("loose.dll",@"C:\Tools\hook\scripthook.dll","stale.dll");
            var sel = Qol.Apply(env,prefs,true,home);
            string adapter = Path.Combine(store,"live","ViceHookKelvaroq.dll");
            Need(File.Exists(Path.Combine(store,"live","Kerosene","settings.ini")) && File.Exists(adapter) && File.Exists(Path.Combine(store,"live",Qol.LoaderFile)) && File.Exists(Path.Combine(store,"live","ViceHook.ini")),"seed copies enabled rows and shared loader into the hidden store");
            Need(!File.Exists(Path.Combine(store,"live",Qol.SpotifyFile)) && !File.Exists(Path.Combine(store,"live","vi_radio.toml")),"disabled Spotify files are NOT seeded into qol\\live");
            LiveLacksAll(store,"fresh defaults",Qol.SpotifyFile,"vi_radio.toml");
            Need(File.ReadAllText(fairIni) == "my own ini","seeding never overwrites a user file");
            Need(sel.LivePlugins.SequenceEqual(new[]{"fairraces","kerosene"}) && sel.AdapterHook == adapter,"fresh defaults load FairRaces + Kerosene through the adapter");
            Need(env["COROQ_LOAD_DLLS"] == @"C:\Tools\hook\scripthook.dll;" + adapter && env[Mods.Variable] == "loose.dll" && !env.ContainsKey(Qol.NativeVariable),"adapter appended after user hooks, user mods untouched, no native mod by default");
            Need(prefs.mods.SequenceEqual(new[]{"loose.dll"}) && prefs.scriptHooks.SequenceEqual(new[]{@"C:\Tools\hook\scripthook.dll"}),"prefs lists never receive QoL entries");

            // 2. state toggles: Spotify on, FairRaces/Kerosene off -> only Spotify files + shared are in live\.
            State(store,Item("fairraces",false),Item("kerosene",false),Item("spotify_radio",true));
            env = Env("loose.dll",@"C:\Tools\hook\scripthook.dll");
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.SequenceEqual(new[]{"spotify_radio"}) && sel.AdapterHook == adapter && env["COROQ_LOAD_DLLS"].EndsWith(";" + adapter),"state toggles choose which plugin is active");
            LiveExactly(store,"spotify only",Qol.SpotifyFile,"vi_radio.toml",Qol.LoaderFile,Qol.AdapterFile,"ViceHook.ini");
            LiveLacksAll(store,"spotify only",Qol.FairRacesFile,"FairRaces.ini",Qol.KeroseneFile,"Kerosene/settings.ini");
            ParkedHas(store,"fairraces",Qol.FairRacesFile,"spotify only");
            ParkedHas(store,"kerosene",Qol.KeroseneFile,"spotify only");

            // Runtime files created by Spotify while enabled are parked with its row when disabled.
            File.WriteAllText(Path.Combine(store,"live","vi_radio_state.json"),"{\"state\":1}");
            File.WriteAllText(Path.Combine(store,"live","vi_radio.log"),"spotify runtime log");
            State(store,Item("fairraces",false),Item("kerosene",false),Item("spotify_radio",false));
            env = Env("loose.dll",@"C:\Tools\hook\scripthook.dll");
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.Count == 0 && sel.AdapterHook == null && env["COROQ_LOAD_DLLS"] == @"C:\Tools\hook\scripthook.dll","all live rows off: no adapter hook is added");
            Need(LiveFiles(store).Count == 0,"all live rows off: qol\\live has no files at all (" + String.Join(",",LiveFiles(store)) + ")");
            NoLiveAsiOrDll(store,"all live rows off");
            ParkedHas(store,"spotify_radio","vi_radio_state.json","all live rows off");
            ParkedHas(store,"spotify_radio","vi_radio.log","all live rows off");
            ParkedHas(store,"shared",Qol.LoaderFile,"all live rows off");
            ParkedHas(store,"shared",Qol.AdapterFile,"all live rows off");

            // Mixed ON/OFF: FairRaces ON with Kerosene and Spotify OFF exposes only FairRaces + shared.
            State(store,Item("fairraces",true),Item("kerosene",false),Item("spotify_radio",false));
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.SequenceEqual(new[]{"fairraces"}) && sel.AdapterHook == adapter && env["COROQ_LOAD_DLLS"] == adapter,
                "mixed ON/OFF: only FairRaces is loaded through the adapter");
            LiveExactly(store,"mixed FairRaces only",Qol.FairRacesFile,"FairRaces.ini",Qol.LoaderFile,Qol.AdapterFile,"ViceHook.ini");
            LiveLacksAll(store,"mixed FairRaces only",Qol.KeroseneFile,"Kerosene/settings.ini",Qol.SpotifyFile,"vi_radio.toml","vi_radio_state.json","vi_radio.log");
            ParkedHas(store,"kerosene",Qol.KeroseneFile,"mixed FairRaces only");
            ParkedHas(store,"spotify_radio",Qol.SpotifyFile,"mixed FairRaces only");

            // 3. unhealthy flags, tampered/missing files, and verification on restore.
            State(store,Item("fairraces",true,true,false),Item("kerosene",true,true,false));
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.Count == 0 && sel.AdapterHook == null && !env.ContainsKey("COROQ_LOAD_DLLS"),"an unhealthy row is not loaded");
            Need(LiveFiles(store).Count == 0,"unhealthy enabled rows are parked out of live");
            State(store,Item("fairraces",true),Item("kerosene",true));
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.SequenceEqual(new[]{"fairraces","kerosene"}),"verified parked copies are restored when rows are enabled");
            LiveExactly(store,"restored defaults",Qol.FairRacesFile,"FairRaces.ini",Qol.KeroseneFile,"Kerosene/settings.ini",Qol.LoaderFile,Qol.AdapterFile,"ViceHook.ini");
            File.WriteAllBytes(Path.Combine(store,"live",Qol.KeroseneFile),Bytes("tampered-kerosene"));
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.SequenceEqual(new[]{"fairraces","kerosene"}) && File.ReadAllBytes(Path.Combine(store,"live",Qol.KeroseneFile)).SequenceEqual(live[Qol.KeroseneFile]),
                "a changed live plugin binary is repaired from the verified copy before loading");
            // No verified copy anywhere (live tampered, seed bad): fail closed; tampered file must not remain exposed in live\.
            string seedKerosene = Path.Combine(seed,Qol.KeroseneFile); byte[] goodSeedKerosene = File.ReadAllBytes(seedKerosene);
            try {
                File.WriteAllBytes(seedKerosene,Bytes("bad seed kerosene"));
                File.WriteAllBytes(Path.Combine(store,"live",Qol.KeroseneFile),Bytes("tampered-kerosene"));
                env = Env();
                sel = Qol.Apply(env,prefs,true,home);
                Need(sel.LivePlugins.SequenceEqual(new[]{"fairraces"}) && !LiveHas(store,Qol.KeroseneFile) && sel.Log.Any(l => l.Contains("kerosene") && l.Contains("missing")),
                    "a changed plugin with no verified copy is refused and parked out of live (" + String.Join(",",export(sel)) + ")");
                Need(File.Exists(Path.Combine(store,"parked","kerosene",Qol.KeroseneFile)),"the tampered live binary is parked, never exposed in live");
            } finally { File.WriteAllBytes(seedKerosene,goodSeedKerosene); }
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.SequenceEqual(new[]{"fairraces","kerosene"}),"restoring the verified seed heals the row on the next launch");
            File.Delete(Path.Combine(store,"live",Qol.FairRacesFile));
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.SequenceEqual(new[]{"fairraces","kerosene"}) && File.ReadAllBytes(Path.Combine(store,"live",Qol.FairRacesFile)).SequenceEqual(live[Qol.FairRacesFile]),"a missing bundled plugin file is restored from the verified seed on the next launch");
            string seedFair = Path.Combine(seed,Qol.FairRacesFile); byte[] goodSeedFair = File.ReadAllBytes(seedFair);
            try {
                File.Delete(Path.Combine(store,"live",Qol.FairRacesFile)); File.Delete(seedFair);
                env = Env();
                sel = Qol.Apply(env,prefs,true,home);
                Need(sel.LivePlugins.SequenceEqual(new[]{"kerosene"}) && sel.Log.Any(l => l.Contains("fairraces") && l.Contains("missing")) && !LiveHas(store,Qol.FairRacesFile),
                    "a missing plugin with no verified copy anywhere is refused despite a healthy state flag (" + String.Join(",",export(sel)) + ")");
            } finally { File.WriteAllBytes(seedFair,goodSeedFair); File.WriteAllBytes(Path.Combine(store,"live",Qol.FairRacesFile),live[Qol.FairRacesFile]); }
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.SequenceEqual(new[]{"fairraces","kerosene"}),"restored files load again");

            // 4. user mod/hook conflicts suppress the live layer and park every live file out of live\.
            env = Env("ViceHook.dll");
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.AdapterHook == null && sel.LivePlugins.Count == 0 && sel.Log.Any(l => l.Contains("conflicts")),"a user mod named ViceHook.dll suppresses the live adapter and the live layer");
            Need(LiveFiles(store).Count == 0,"a shared ViceHook conflict parks loader/adapter and live plugin files out of live (" + String.Join(",",LiveFiles(store)) + ")");
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.AdapterHook == adapter && sel.LivePlugins.SequenceEqual(new[]{"fairraces","kerosene"}) && File.Exists(adapter),"the live layer is restored from verified parked copies once the conflict is gone");
            env = Env(null,@"C:\Other\ViceHookKelvaroq.dll");
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.AdapterHook == null && sel.LivePlugins.Count == 0 && env["COROQ_LOAD_DLLS"] == @"C:\Other\ViceHookKelvaroq.dll" && LiveFiles(store).Count == 0,
                "a user hook with the adapter's name is kept alone and parks the QoL live layer");
            env = Env(null,adapter);
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.AdapterHook == null && env["COROQ_LOAD_DLLS"] == adapter && sel.LivePlugins.Count == 0 && LiveFiles(store).Count == 0,
                "a user hook pointing at the live adapter path suppresses the layer and the adapter is never added twice");

            // 4b. live-plugin basename conflicts and malformed hook paths
            foreach (var row in new[]{ new KeyValuePair<string,string>(Qol.FairRacesId,Qol.FairRacesFile), new KeyValuePair<string,string>(Qol.KeroseneId,Qol.KeroseneFile), new KeyValuePair<string,string>(Qol.SpotifyId,Qol.SpotifyFile) }) {
                string id = row.Key, file = row.Value;
                State(store,Item(Qol.FairRacesId,true),Item(Qol.KeroseneId,true),Item(Qol.SpotifyId,true));
                env = Env(null,@"C:\Other\" + file);
                sel = Qol.Apply(env,prefs,true,home);
                Need(!sel.LivePlugins.Contains(id) && sel.LivePlugins.Count == 2 && sel.AdapterHook == adapter && env["COROQ_LOAD_DLLS"] == @"C:\Other\" + file + ";" + adapter
                    && sel.Log.Any(l => l.Contains(id) && l.Contains("conflicts with " + file)),id + ": an outside-store hook named " + file + " suppresses only its row");
                Need(!LiveHas(store,file),id + ": a conflicted row's plugin is parked out of live (" + String.Join(",",LiveFiles(store)) + ")");
                env = Env(null,Path.Combine(store,"live",file));
                sel = Qol.Apply(env,prefs,true,home);
                Need(!sel.LivePlugins.Contains(id) && sel.LivePlugins.Count == 0 && sel.AdapterHook == null && env["COROQ_LOAD_DLLS"] == Path.Combine(store,"live",file)
                    && sel.Log.Any(l => l.Contains(id) && l.Contains("conflicts with " + file)),
                    id + ": an inside-store hook suppresses its row and the live adapter (plugins=" + String.Join(",",sel.LivePlugins) + " adapter=" + sel.AdapterHook + " env=" + env["COROQ_LOAD_DLLS"] + " logs=" + String.Join(" / ",sel.Log) + ")");
                Need(LiveFiles(store).Count == 0,id + ": inside-store hook suppress parks all live files (" + String.Join(",",LiveFiles(store)) + ")");
            }
            State(store,Item("fairraces",true),Item("kerosene",true));
            env = Env(null,"bad\0hook.dll");
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.AdapterHook == adapter && env["COROQ_LOAD_DLLS"] == "bad\0hook.dll;" + adapter,"a malformed user hook path does not break the adapter duplicate guard");

            // 5. native rows: default OFF; enabled healthy verified files become COROQ_QOL_MODS basenames
            Directory.CreateDirectory(Path.Combine(store,"native","Homestead"));
            File.WriteAllBytes(Path.Combine(store,"native","Motels.dll"),motels);
            File.WriteAllBytes(Path.Combine(store,"native","homestead.dll"),homestead);
            File.WriteAllText(Path.Combine(store,"native","Homestead","data.txt"),"data");
            State(store,Item("fairraces",false),Item("kerosene",false),Item("spotify_radio",false),Item("leonida_motels",true),Item("homestead",true));
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.NativeMods.SequenceEqual(new[]{"Motels.dll","homestead.dll"}) && env[Qol.NativeVariable] == "Motels.dll;homestead.dll","two verified native rows load by basename only");
            Need(!env["COROQ_QOL_MODS"].Contains("\\") && !env["COROQ_QOL_MODS"].Contains("/") && !env["COROQ_QOL_MODS"].Contains(":"),"native environment carries basenames only");
            Need(sel.Active && sel.AdapterHook == null,"native rows alone activate the selection without the live adapter");
            Need(LiveFiles(store).Count == 0,"native-only selection leaves qol\\live empty");
            File.WriteAllBytes(Path.Combine(store,"native","homestead.dll"),Bytes("changed-homestead"));
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.NativeMods.SequenceEqual(new[]{"Motels.dll"}) && env[Qol.NativeVariable] == "Motels.dll" && sel.Log.Any(l => l.Contains("homestead") && l.Contains("pinned")),"a changed native DLL is refused despite healthy state");
            File.WriteAllBytes(Path.Combine(store,"native","homestead.dll"),homestead);
            Directory.Delete(Path.Combine(store,"native","Homestead"),true);
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.NativeMods.SequenceEqual(new[]{"Motels.dll"}) && sel.Log.Any(l => l.Contains("Homestead data folder")),"homestead needs its data folder beside the DLL");
            Directory.CreateDirectory(Path.Combine(store,"native","Homestead")); File.WriteAllText(Path.Combine(store,"native","Homestead","data.txt"),"data");
            env = Env("Motels.dll");
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.NativeMods.SequenceEqual(new[]{"homestead.dll"}) && env[Qol.NativeVariable] == "homestead.dll" && sel.Log.Any(l => l.Contains("same name")),"a user mod with the same basename suppresses that native row");
            env = Env(null,Path.Combine(store,"native","Motels.dll"));
            sel = Qol.Apply(env,prefs,true,home);
            Need(!sel.NativeMods.Contains("Motels.dll") && sel.Log.Any(l => l.Contains("conflicts")),"a user hook pointing into the store suppresses the matching native row");
            State(store,Item("leonida_motels",true,true,false),Item("homestead",true));
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.NativeMods.SequenceEqual(new[]{"homestead.dll"}) && sel.Log.Any(l => l.Contains("leonida_motels") && l.Contains("unhealthy")),"an unhealthy native row is not loaded");
            State(store,Item("leonida_motels",true,false,true),Item("homestead",true));
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.NativeMods.SequenceEqual(new[]{"homestead.dll"}) && sel.Log.Any(l => l.Contains("leonida_motels") && l.Contains("unhealthy")),"a not-installed native row is not loaded");
            State(store,Item("fairraces",false),Item("kerosene",false),Item("spotify_radio",false));
            env = Env(qol: "Motels.dll");
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.NativeMods.Count == 0 && !env.ContainsKey(Qol.NativeVariable) && sel.AdapterHook == null,"native default OFF and stale COROQ_QOL_MODS removed");

            // 5b. partial-publish markers fail closed for that row with stale healthy state, without a QolStore refresh
            State(store,Item("fairraces",true),Item("kerosene",true),Item("spotify_radio",true),
                Item("leonida_motels",true,true,true),Item("homestead",true,true,true));
            string motelsMarker = QolStore.PartialMarker(Qol.MotelsId), homesteadMarker = QolStore.PartialMarker(Qol.HomesteadId);
            File.WriteAllText(motelsMarker,"partial");
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.NativeMods.SequenceEqual(new[]{"homestead.dll"}) && env[Qol.NativeVariable] == "homestead.dll"
                && sel.Log.Any(l => l.Contains("leonida_motels") && l.Contains("partial")),"a partial marker omits its native row despite stale healthy state");
            File.WriteAllText(homesteadMarker,"partial");
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.NativeMods.Count == 0 && !env.ContainsKey(Qol.NativeVariable) && sel.Log.Any(l => l.Contains("homestead") && l.Contains("partial")),
                "partial markers on both native rows emit no COROQ_QOL_MODS despite stale healthy state");
            File.Delete(motelsMarker); File.Delete(homesteadMarker);
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.NativeMods.SequenceEqual(new[]{"Motels.dll","homestead.dll"}) && env[Qol.NativeVariable] == "Motels.dll;homestead.dll","removing the partial markers restores native loading");
            string keroseneMarker = QolStore.PartialMarker(Qol.KeroseneId);
            File.WriteAllText(keroseneMarker,"partial");
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.SequenceEqual(new[]{"fairraces","spotify_radio"}) && sel.AdapterHook == adapter
                && sel.Log.Any(l => l.Contains("kerosene") && l.Contains("partial")),"a partial marker omits its live plugin row despite stale healthy state");
            LiveLacksAll(store,"partial kerosene",Qol.KeroseneFile);
            File.WriteAllText(QolStore.PartialMarker(Qol.FairRacesId),"partial");
            File.WriteAllText(QolStore.PartialMarker(Qol.SpotifyId),"partial");
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.Count == 0 && sel.AdapterHook == null && !env.ContainsKey("COROQ_LOAD_DLLS"),"partial markers on every live row suppress the live adapter");
            Need(LiveFiles(store).Count == 0,"partial markers on every live row park all live files");
            File.Delete(keroseneMarker); File.Delete(QolStore.PartialMarker(Qol.FairRacesId)); File.Delete(QolStore.PartialMarker(Qol.SpotifyId));
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.SequenceEqual(new[]{"fairraces","kerosene","spotify_radio"}) && sel.AdapterHook == adapter,"removing the partial markers restores live loading");

            // 6. disabled composition (no-mods / benchmark): strips QoL variables, leaves user values, does not seed
            string freshStore = Path.Combine(root,"qol-store-off");
            Qol.StoreOverride = freshStore;
            env = Env("loose.dll",@"C:\Tools\hook\scripthook.dll","Motels.dll");
            sel = Qol.Apply(env,prefs,false,home);
            Need(!env.ContainsKey(Qol.NativeVariable) && env[Mods.Variable] == "loose.dll" && env["COROQ_LOAD_DLLS"] == @"C:\Tools\hook\scripthook.dll" && !Directory.Exists(freshStore),"disabled QoL strips COROQ_QOL_MODS, keeps user values and does not seed");
            Qol.StoreOverride = store;

            // 7. missing manifest fails closed and empties the live surface; Benchmark.HookOnly strips QoL too
            File.Delete(manifestFile);
            env = Env("loose.dll",@"C:\Tools\hook\scripthook.dll","Motels.dll");
            sel = Qol.Apply(env,prefs,true,home);
            Need(!sel.Active && !env.ContainsKey(Qol.NativeVariable) && env["COROQ_LOAD_DLLS"] == @"C:\Tools\hook\scripthook.dll" && sel.Log.Any(l => l.Contains("manifest missing")),"without the pinned manifest nothing from the QoL store is loaded");
            Need(LiveFiles(store).Count == 0,"without the manifest qol\\live is emptied (fail closed)");
            writeManifest();
            Dictionary<string,object> loaderPin = null;
            for (int i = 0; i < files.Count; i++) if (((Dictionary<string,object>)files[i])["path"] as string == "live/ViceHook.dll") { loaderPin = (Dictionary<string,object>)files[i]; files.RemoveAt(i); break; }
            writeManifest();
            State(store,Item("fairraces",true),Item("kerosene",false),Item("spotify_radio",false));
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.AdapterHook == null && sel.Log.Any(l => l.Contains("ViceHook.dll") && l.Contains("pinned")),"an unpinned adapter prerequisite is refused");
            Need(!File.Exists(Path.Combine(store,"live",Qol.LoaderFile)) && !File.Exists(Path.Combine(store,"live",Qol.AdapterFile)),"unpinned shared loader/adapter are not left exposed in live");
            if (loaderPin != null) files.Add(loaderPin);
            writeManifest();
            var bench = Env("loose.dll",@"C:\Tools\hook\scripthook.dll","Motels.dll");
            Benchmark.HookOnly(bench,"C:\\bench\\hook.dll");
            Need(bench["COROQ_LOAD_DLLS"] == "C:\\bench\\hook.dll" && !bench.ContainsKey(Mods.Variable) && !bench.ContainsKey(Qol.NativeVariable),"benchmark strips user mods and QoL native basenames");

            // 8. Migration of an existing 0.3.2 store (all files already seeded in live\, including disabled Spotify
            //    and its runtime state/log): disabled rows are parked out of live on the next launch/refresh,
            //    enabled files and user edits are preserved; toggle off/on across restarts; damaged/missing parked copies.
            QolMigrationEnforcementChecks(root,home,live,prefs);

            // 9. Release update: new pinned binaries replace changed live/parked binaries from the verified seed,
            //    preserve user config, and never resurrect a row that is OFF.
            string upStore = Path.Combine(root,"qol-update-store");
            if (Directory.Exists(upStore)) Directory.Delete(upStore,true);
            Qol.StoreOverride = upStore;
            State(upStore,Item(Qol.FairRacesId,true),Item(Qol.KeroseneId,false),Item(Qol.SpotifyId,false),Item(Qol.MotelsId,false,false,false),Item(Qol.HomesteadId,false,false,false));
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.SequenceEqual(new[]{ Qol.FairRacesId }),"update baseline: FairRaces loads");
            File.WriteAllText(Path.Combine(upStore,"live","FairRaces.ini"),"user fairraces config");
            State(upStore,Item(Qol.FairRacesId,true),Item(Qol.KeroseneId,false),Item(Qol.SpotifyId,true),Item(Qol.MotelsId,false,false,false),Item(Qol.HomesteadId,false,false,false));
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.SequenceEqual(new[]{ Qol.FairRacesId,Qol.SpotifyId }),"update baseline: Spotify loads before the update");
            File.WriteAllText(Path.Combine(upStore,"live","vi_radio.toml"),"auto_update = true\n");
            State(upStore,Item(Qol.FairRacesId,true),Item(Qol.KeroseneId,false),Item(Qol.SpotifyId,false),Item(Qol.MotelsId,false,false,false),Item(Qol.HomesteadId,false,false,false));
            env = Env();
            Qol.Apply(env,prefs,true,home);
            ParkedHas(upStore,"spotify_radio",Qol.SpotifyFile,"update baseline parks old Spotify");
            Need(!LiveHas(upStore,"vi_radio"),"update baseline leaves Spotify parked while OFF");
            string seedFairPath = Path.Combine(seed,Qol.FairRacesFile), seedIniPath = Path.Combine(seed,"FairRaces.ini"), seedSpotPath = Path.Combine(seed,Qol.SpotifyFile);
            byte[] oldSeedFair = File.ReadAllBytes(seedFairPath), oldSeedIni = File.ReadAllBytes(seedIniPath), oldSeedSpot = File.ReadAllBytes(seedSpotPath);
            byte[] newFair = Bytes("fairraces-updated-asi"), newIni = Bytes("[fair]\nupdated=true\n"), newSpot = Bytes("spotify-updated-asi");
            Action<string,byte[]> setPin = delegate(string liveRel,byte[] bytes) {
                foreach (Dictionary<string,object> pin in files) {
                    if (!String.Equals(Convert.ToString(pin["path"]),"live/" + liveRel,StringComparison.OrdinalIgnoreCase)) continue;
                    pin["size"] = (long)bytes.Length; pin["sha256"] = Sha(bytes); return;
                }
                throw new InvalidOperationException("qol: fixture pin missing for live/" + liveRel);
            };
            try {
                File.WriteAllBytes(seedFairPath,newFair); File.WriteAllBytes(seedIniPath,newIni); File.WriteAllBytes(seedSpotPath,newSpot);
                setPin(Qol.FairRacesFile,newFair); setPin("FairRaces.ini",newIni); setPin(Qol.SpotifyFile,newSpot);
                writeManifest();
                State(upStore,Item(Qol.FairRacesId,true),Item(Qol.KeroseneId,false),Item(Qol.SpotifyId,false),Item(Qol.MotelsId,false,false,false),Item(Qol.HomesteadId,false,false,false));
                env = Env();
                sel = Qol.Apply(env,prefs,true,home);
                Need(sel.LivePlugins.SequenceEqual(new[]{ Qol.FairRacesId }),"update: FairRaces stays enabled and loads");
                Need(File.ReadAllBytes(Path.Combine(upStore,"live",Qol.FairRacesFile)).SequenceEqual(newFair)
                    && File.ReadAllText(Path.Combine(upStore,"live","FairRaces.ini")) == "user fairraces config" && !LiveHas(upStore,"vi_radio"),
                    "update: changed live FairRaces binary is replaced by the new pinned seed while user config and OFF Spotify stay untouched");
                Need(File.ReadAllBytes(Path.Combine(upStore,"parked","fairraces",Qol.FairRacesFile)).SequenceEqual(live[Qol.FairRacesFile]),
                    "update: superseded live binary is parked, not executed");
                State(upStore,Item(Qol.FairRacesId,false),Item(Qol.KeroseneId,false),Item(Qol.SpotifyId,true),Item(Qol.MotelsId,false,false,false),Item(Qol.HomesteadId,false,false,false));
                env = Env();
                sel = Qol.Apply(env,prefs,true,home);
                Need(sel.LivePlugins.SequenceEqual(new[]{ Qol.SpotifyId }) && sel.AdapterHook != null,"update: Spotify enabled after the update loads through the adapter");
                Need(File.ReadAllBytes(Path.Combine(upStore,"live",Qol.SpotifyFile)).SequenceEqual(newSpot)
                    && File.ReadAllText(Path.Combine(upStore,"live","vi_radio.toml")) == "auto_update = true\n" && !LiveHas(upStore,Qol.FairRacesFile),
                    "update: stale parked Spotify binary is replaced by the new pinned seed and parked user toml is kept");
                LiveExactly(upStore,"update Spotify only",Qol.SpotifyFile,"vi_radio.toml",Qol.LoaderFile,Qol.AdapterFile,"ViceHook.ini");
            } finally {
                File.WriteAllBytes(seedFairPath,oldSeedFair); File.WriteAllBytes(seedIniPath,oldSeedIni); File.WriteAllBytes(seedSpotPath,oldSeedSpot);
                setPin(Qol.FairRacesFile,oldSeedFair); setPin("FairRaces.ini",oldSeedIni); setPin(Qol.SpotifyFile,oldSeedSpot);
                writeManifest(); Qol.StoreOverride = store;
            }
        } finally {
            Qol.StoreOverride = oldStore; Qol.SeedOverride = oldSeed; Qol.ManifestOverride = oldManifest;
        }
        Console.WriteLine("qol: live enforcement — qol\\live holds only enabled verified plugin files plus verified shared loader/adapter; disabled/unhealthy/conflicted/partial rows are parked; migration from 0.3.2, toggle restore/park, damaged/missing copies fail closed; native rows require enabled+healthy+installed+pinned and pass basenames only; disabled/benchmark strips QoL variables and never touches prefs lists");
    }
    static string[] export(QolSelection sel) { return sel.Log.ToArray(); }

    static void QolMigrationEnforcementChecks(string root,string home,Dictionary<string,byte[]> live,Preferences prefs) {
        string mstore = Path.Combine(root,"qol-migrate-store");
        if (Directory.Exists(mstore)) Directory.Delete(mstore,true);
        string oldStore = Qol.StoreOverride;
        Qol.StoreOverride = mstore;
        try {
            // Existing 0.3.2 store: everything seeded in live\, Spotify OFF but its files (plus runtime files) present.
            foreach (var pair in live) {
                string file = Path.Combine(mstore,"live",pair.Key.Replace('/',Path.DirectorySeparatorChar));
                Directory.CreateDirectory(Path.GetDirectoryName(file)); File.WriteAllBytes(file,pair.Value);
            }
            File.WriteAllText(Path.Combine(mstore,"live","FairRaces.ini"),"user fairraces ini");
            File.WriteAllText(Path.Combine(mstore,"live","Kerosene","settings.ini"),"menu_key=F5\n");
            File.WriteAllText(Path.Combine(mstore,"live","vi_radio.toml"),"auto_update = true\n");
            File.WriteAllText(Path.Combine(mstore,"live","vi_radio_state.json"),"{\"user\":1}");
            File.WriteAllText(Path.Combine(mstore,"live","vi_radio.log"),"spotify log");
            File.WriteAllText(Path.Combine(mstore,"live","FairRaces.log"),"fair log");
            File.WriteAllText(Path.Combine(mstore,"live","unknown.asi"),"stray asi");
            State(mstore,Item("fairraces",true),Item("kerosene",true),Item("spotify_radio",false,true,true),Item("leonida_motels",false,false,false),Item("homestead",false,false,false));
            var env = Env();
            var sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.SequenceEqual(new[]{"fairraces","kerosene"}) && sel.AdapterHook != null,"migration: enabled rows still load through the adapter");
            Need(LiveFiles(mstore).Contains("FairRaces.asi") && LiveFiles(mstore).Contains("FairRaces.ini") && LiveFiles(mstore).Contains("FairRaces.log") && LiveFiles(mstore).Contains("Kerosene.asi") && LiveFiles(mstore).Contains("Kerosene/settings.ini"),
                "migration: enabled FairRaces/Kerosene files preserved in live");
            Need(!LiveHas(mstore,"vi_radio") && !LiveHas(mstore,"unknown.asi"),"migration: disabled Spotify files and stray unknown.asi are removed from live (" + String.Join(",",LiveFiles(mstore)) + ")");
            ParkedHas(mstore,"spotify_radio",Qol.SpotifyFile,"migration");
            ParkedHas(mstore,"spotify_radio","vi_radio.toml","migration");
            ParkedHas(mstore,"spotify_radio","vi_radio_state.json","migration");
            ParkedHas(mstore,"spotify_radio","vi_radio.log","migration");
            ParkedHas(mstore,"other","unknown.asi","migration");
            Need(File.ReadAllText(Path.Combine(mstore,"live","FairRaces.ini")) == "user fairraces ini" && File.ReadAllText(Path.Combine(mstore,"live","Kerosene","settings.ini")) == "menu_key=F5\n","migration: user edits in enabled rows are preserved");
            Need(File.ReadAllText(Path.Combine(mstore,"parked","spotify_radio","vi_radio.toml")) == "auto_update = true\n" && File.ReadAllText(Path.Combine(mstore,"parked","spotify_radio","vi_radio_state.json")) == "{\"user\":1}","migration: disabled user config/state parked intact");

            // Toggle across restarts: FairRaces + Spotify ON, Kerosene OFF -> Kerosene parked, Spotify restored verified with user data.
            State(mstore,Item("fairraces",true),Item("kerosene",false),Item("spotify_radio",true),Item("leonida_motels",false,false,false),Item("homestead",false,false,false));
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.SequenceEqual(new[]{"fairraces","spotify_radio"}) && sel.AdapterHook != null,"toggle across restarts: FairRaces + Spotify load, Kerosene off");
            LiveExactly(mstore,"toggle FairRaces+Spotify",Qol.FairRacesFile,"FairRaces.ini",Qol.FairRacesFile.Replace(".asi",".log"),Qol.SpotifyFile,"vi_radio.toml","vi_radio_state.json","vi_radio.log",Qol.LoaderFile,Qol.AdapterFile,"ViceHook.ini");
            LiveLacksAll(mstore,"toggle FairRaces+Spotify",Qol.KeroseneFile,"Kerosene/settings.ini");
            ParkedHas(mstore,"kerosene",Qol.KeroseneFile,"toggle off parks Kerosene");
            ParkedHas(mstore,"kerosene","Kerosene/settings.ini","toggle off parks Kerosene user settings");
            Need(File.ReadAllText(Path.Combine(mstore,"live","vi_radio.toml")) == "auto_update = true\n" && File.ReadAllText(Path.Combine(mstore,"live","vi_radio_state.json")) == "{\"user\":1}","toggle ON restores parked Spotify config/user state intact");
            Need(File.ReadAllBytes(Path.Combine(mstore,"live",Qol.SpotifyFile)).SequenceEqual(live[Qol.SpotifyFile]),"toggle ON restores the verified Spotify binary");

            // All off: live completely empty (loader/adapter/ViceHook never exposed when nothing is enabled).
            State(mstore,Item("fairraces",false),Item("kerosene",false),Item("spotify_radio",false),Item("leonida_motels",false,false,false),Item("homestead",false,false,false));
            env = Env("loose.dll",@"C:\Tools\hook\scripthook.dll");
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.Count == 0 && sel.AdapterHook == null && env["COROQ_LOAD_DLLS"] == @"C:\Tools\hook\scripthook.dll","all rows off: no adapter hook added");
            Need(LiveFiles(mstore).Count == 0,"all rows off: qol\\live has no exposed files (" + String.Join(",",LiveFiles(mstore)) + ")");
            NoLiveAsiOrDll(mstore,"all rows off");
            ParkedHas(mstore,"shared",Qol.LoaderFile,"all rows off parks loader");
            ParkedHas(mstore,"shared",Qol.AdapterFile,"all rows off parks adapter");

            // QolStore toggle path (UI SetEnabled): ON restores verified files + shared, OFF parks them again.
            var snap = QolStore.SetEnabled(Qol.FairRacesId,true,home);
            Need(snap.Get(Qol.FairRacesId).Enabled && snap.Get(Qol.FairRacesId).Healthy && LiveFiles(mstore).Contains(Qol.FairRacesFile) && LiveFiles(mstore).Contains(Qol.LoaderFile) && LiveFiles(mstore).Contains(Qol.AdapterFile),
                "QolStore SetEnabled(true) restores verified row files and shared loader/adapter into live (" + String.Join(",",LiveFiles(mstore)) + ")");
            Need(!LiveHas(mstore,"vi_radio") && !LiveHas(mstore,Qol.KeroseneFile),"QolStore enabling one row leaves disabled rows parked");
            snap = QolStore.SetEnabled(Qol.FairRacesId,false,home);
            Need(!snap.Get(Qol.FairRacesId).Enabled && !LiveHas(mstore,Qol.FairRacesFile) && LiveFiles(mstore).Count == 0,"QolStore SetEnabled(false) parks the row and empties live when no row is left");
            ParkedHas(mstore,"fairraces",Qol.FairRacesFile,"SetEnabled(false)");

            // Damaged/missing parked copies: tampered parked Spotify binary + bad seed -> fail closed, never exposed.
            string seed = Qol.SeedFolder;
            byte[] goodSeedSpotify = File.ReadAllBytes(Path.Combine(seed,Qol.SpotifyFile));
            try {
                File.WriteAllBytes(Path.Combine(mstore,"parked","spotify_radio",Qol.SpotifyFile),Bytes("damaged parked"));
                File.WriteAllBytes(Path.Combine(seed,Qol.SpotifyFile),Bytes("damaged seed"));
                State(mstore,Item("fairraces",false),Item("kerosene",false),Item("spotify_radio",true),Item("leonida_motels",false,false,false),Item("homestead",false,false,false));
                env = Env();
                sel = Qol.Apply(env,prefs,true,home);
                Need(sel.LivePlugins.Count == 0 && sel.AdapterHook == null && env["COROQ_LOAD_DLLS"] == null,"damaged parked copy and bad seed: Spotify refuses to load");
                Need(!LiveHas(mstore,Qol.SpotifyFile) && LiveFiles(mstore).Count == 0,"damaged parked copy is never restored into live");
                var badSnap = QolStore.Refresh(true,home);
                Need(!badSnap.Get(Qol.SpotifyId).Healthy && badSnap.Get(Qol.SpotifyId).ErrorKey == "qolStatusDamaged","damaged parked copy marks Spotify unhealthy/damaged in the store");
                var storeSnap = QolStore.SetEnabled(Qol.SpotifyId,true,home);
                Need(!storeSnap.Get(Qol.SpotifyId).Healthy && !LiveHas(mstore,Qol.SpotifyFile),"enabling with damaged parked/seed fails closed without exposing a file");
            } finally { File.WriteAllBytes(Path.Combine(seed,Qol.SpotifyFile),goodSeedSpotify); }
            var healed = QolStore.Refresh(true,home);
            Need(healed.Get(Qol.SpotifyId).Healthy && LiveHas(mstore,Qol.SpotifyFile) && File.ReadAllBytes(Path.Combine(mstore,"live",Qol.SpotifyFile)).SequenceEqual(live[Qol.SpotifyFile]),
                "restoring the verified seed heals the parked row on the next refresh");
            // Missing parked copy but valid seed: restore from seed verified.
            State(mstore,Item("fairraces",false),Item("kerosene",false),Item("spotify_radio",false),Item("leonida_motels",false,false,false),Item("homestead",false,false,false));
            var offSnap = QolStore.Refresh(true,home);
            string parkedSpot = Path.Combine(mstore,"parked","spotify_radio");
            if (Directory.Exists(parkedSpot)) Directory.Delete(parkedSpot,true);
            State(mstore,Item("fairraces",false),Item("kerosene",false),Item("spotify_radio",true),Item("leonida_motels",false,false,false),Item("homestead",false,false,false));
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.SequenceEqual(new[]{"spotify_radio"}) && File.ReadAllBytes(Path.Combine(mstore,"live",Qol.SpotifyFile)).SequenceEqual(live[Qol.SpotifyFile]),
                "missing parked copy is restored from the verified bundled seed when enabled");
            // Parked valid copy with missing/bad seed: restore from verified parked copy.
            State(mstore,Item("fairraces",false),Item("kerosene",false),Item("spotify_radio",false),Item("leonida_motels",false,false,false),Item("homestead",false,false,false));
            QolStore.Refresh(true,home);
            byte[] goodSeedSpotify2 = File.ReadAllBytes(Path.Combine(seed,Qol.SpotifyFile));
            try {
                File.Delete(Path.Combine(seed,Qol.SpotifyFile));
                State(mstore,Item("fairraces",false),Item("kerosene",false),Item("spotify_radio",true),Item("leonida_motels",false,false,false),Item("homestead",false,false,false));
                env = Env();
                sel = Qol.Apply(env,prefs,true,home);
                Need(sel.LivePlugins.SequenceEqual(new[]{"spotify_radio"}) && File.ReadAllBytes(Path.Combine(mstore,"live",Qol.SpotifyFile)).SequenceEqual(live[Qol.SpotifyFile]),
                    "verified parked copy is restored even when the bundled seed is missing");
            } finally { File.WriteAllBytes(Path.Combine(seed,Qol.SpotifyFile),goodSeedSpotify2); }
            // Shared loader/adapter missing with bad seed: fail closed (no stale shared files left in live, no adapter hook).
            State(mstore,Item("fairraces",true),Item("kerosene",false),Item("spotify_radio",false),Item("leonida_motels",false,false,false),Item("homestead",false,false,false));
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.AdapterHook != null,"baseline FairRaces adapter present before shared repair test");
            byte[] goodSeedAdapter = File.ReadAllBytes(Path.Combine(seed,Qol.AdapterFile));
            try {
                File.Delete(Path.Combine(mstore,"live",Qol.AdapterFile));
                File.Delete(Path.Combine(mstore,"parked","shared",Qol.AdapterFile));
                File.WriteAllBytes(Path.Combine(seed,Qol.AdapterFile),Bytes("bad adapter seed"));
                env = Env();
                sel = Qol.Apply(env,prefs,true,home);
                Need(sel.AdapterHook == null && !LiveHas(mstore,Qol.AdapterFile) && !LiveHas(mstore,Qol.LoaderFile) && sel.Log.Any(l => l.Contains(Qol.AdapterFile)),
                    "missing/damaged shared adapter with bad seed: no adapter hook and loader/adapter parked out of live");
            } finally { File.WriteAllBytes(Path.Combine(seed,Qol.AdapterFile),goodSeedAdapter); }
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.SequenceEqual(new[]{"fairraces"}) && sel.AdapterHook != null && LiveFiles(mstore).Contains(Qol.AdapterFile) && LiveFiles(mstore).Contains(Qol.LoaderFile),
                "restored verified seed adapter re-enables the live layer");
        } finally { Qol.StoreOverride = oldStore; }
    }
}
}
