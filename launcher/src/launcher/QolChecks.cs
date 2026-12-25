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

            // 1. first launch: seed copy-if-absent, defaults fairraces + kerosene ON, spotify OFF, adapter appended after user hook
            string fairIni = Path.Combine(store,"live","FairRaces.ini"); Directory.CreateDirectory(Path.GetDirectoryName(fairIni)); File.WriteAllText(fairIni,"my own ini");
            var env = Env("loose.dll",@"C:\Tools\hook\scripthook.dll","stale.dll");
            var sel = Qol.Apply(env,prefs,true,home);
            string adapter = Path.Combine(store,"live","ViceHookKelvaroq.dll");
            Need(File.Exists(Path.Combine(store,"live","Kerosene","settings.ini")) && File.Exists(adapter) && File.Exists(Path.Combine(store,"live","vi_radio.toml")),"seed copies the release live layer into the hidden store");
            Need(File.ReadAllText(fairIni) == "my own ini","seeding never overwrites a user file");
            Need(sel.LivePlugins.SequenceEqual(new[]{"fairraces","kerosene"}) && sel.AdapterHook == adapter,"fresh defaults load FairRaces + Kerosene through the adapter");
            Need(env["COROQ_LOAD_DLLS"] == @"C:\Tools\hook\scripthook.dll;" + adapter && env[Mods.Variable] == "loose.dll" && !env.ContainsKey(Qol.NativeVariable),"adapter appended after user hooks, user mods untouched, no native mod by default");
            Need(prefs.mods.SequenceEqual(new[]{"loose.dll"}) && prefs.scriptHooks.SequenceEqual(new[]{@"C:\Tools\hook\scripthook.dll"}),"prefs lists never receive QoL entries");

            // 2. state toggles: Spotify on, FairRaces off, Kerosene off -> only Spotify through the adapter
            State(store,Item("fairraces",false),Item("kerosene",false),Item("spotify_radio",true));
            env = Env("loose.dll",@"C:\Tools\hook\scripthook.dll");
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.SequenceEqual(new[]{"spotify_radio"}) && sel.AdapterHook == adapter && env["COROQ_LOAD_DLLS"].EndsWith(";" + adapter),"state toggles choose which plugin is active");
            State(store,Item("fairraces",false),Item("kerosene",false),Item("spotify_radio",false));
            env = Env("loose.dll",@"C:\Tools\hook\scripthook.dll");
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.Count == 0 && sel.AdapterHook == null && env["COROQ_LOAD_DLLS"] == @"C:\Tools\hook\scripthook.dll","all live rows off: no adapter hook is added");

            // 3. unhealthy flag and stale healthy (changed/missing file) exclude the row
            State(store,Item("fairraces",true,true,false),Item("kerosene",true,true,false));
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.Count == 0 && sel.AdapterHook == null && !env.ContainsKey("COROQ_LOAD_DLLS"),"an unhealthy row is not loaded");
            File.WriteAllBytes(Path.Combine(store,"live","Kerosene.asi"),Bytes("tampered-kerosene"));
            State(store,Item("fairraces",true),Item("kerosene",true));
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.SequenceEqual(new[]{"fairraces"}) && sel.Log.Any(l => l.Contains("kerosene") && l.Contains("pinned")),"a changed plugin file is refused despite a healthy flag");
            File.WriteAllBytes(Path.Combine(store,"live","Kerosene.asi"),live["Kerosene.asi"]);
            File.Delete(Path.Combine(store,"live","FairRaces.asi"));
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.SequenceEqual(new[]{"fairraces","kerosene"}) && sel.Log.Any(l => l.Contains("seeded 1 file")),"a missing bundled file is restored from the release seed on the next launch");
            File.Delete(Path.Combine(store,"live","FairRaces.asi")); File.Delete(Path.Combine(seed,"FairRaces.asi"));
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.SequenceEqual(new[]{"kerosene"}) && sel.Log.Any(l => l.Contains("fairraces") && l.Contains("missing")),
                "a missing plugin file is refused despite a healthy flag (" + String.Join(",",sel.LivePlugins) + " | " + String.Join(" / ",sel.Log) + ")");
            File.WriteAllBytes(Path.Combine(seed,"FairRaces.asi"),live["FairRaces.asi"]); File.WriteAllBytes(Path.Combine(store,"live","FairRaces.asi"),live["FairRaces.asi"]);

            // 4. user mod/hook conflicts suppress the QoL layer without touching user files or prefs
            env = Env("ViceHook.dll");
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.AdapterHook == null && sel.LivePlugins.SequenceEqual(new[]{"fairraces","kerosene"}) && sel.Log.Any(l => l.Contains("conflicts")),"a user mod named ViceHook.dll suppresses the live adapter");
            env = Env(null,@"C:\Other\ViceHookKelvaroq.dll");
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.AdapterHook == null && env["COROQ_LOAD_DLLS"] == @"C:\Other\ViceHookKelvaroq.dll","a user hook with the adapter's name is kept alone");
            env = Env(null,adapter);
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.AdapterHook == null && env["COROQ_LOAD_DLLS"] == adapter,"the adapter is never added twice");

            // 4b. live-plugin basename conflicts and malformed hook paths
            foreach (var row in new[]{ new KeyValuePair<string,string>(Qol.FairRacesId,Qol.FairRacesFile), new KeyValuePair<string,string>(Qol.KeroseneId,Qol.KeroseneFile), new KeyValuePair<string,string>(Qol.SpotifyId,Qol.SpotifyFile) }) {
                string id = row.Key, file = row.Value;
                State(store,Item(Qol.FairRacesId,true),Item(Qol.KeroseneId,true),Item(Qol.SpotifyId,true));
                env = Env(null,@"C:\Other\" + file);
                sel = Qol.Apply(env,prefs,true,home);
                Need(!sel.LivePlugins.Contains(id) && sel.LivePlugins.Count == 2 && sel.AdapterHook == adapter && env["COROQ_LOAD_DLLS"] == @"C:\Other\" + file + ";" + adapter
                    && sel.Log.Any(l => l.Contains(id) && l.Contains("conflicts with " + file)),id + ": an outside-store hook named " + file + " suppresses only its row");
                env = Env(null,Path.Combine(store,"live",file));
                sel = Qol.Apply(env,prefs,true,home);
                Need(!sel.LivePlugins.Contains(id) && sel.LivePlugins.Count == 0 && sel.AdapterHook == null && env["COROQ_LOAD_DLLS"] == Path.Combine(store,"live",file)
                    && sel.Log.Any(l => l.Contains(id) && l.Contains("conflicts with " + file)),
                    id + ": an inside-store hook suppresses its row and the live adapter (plugins=" + String.Join(",",sel.LivePlugins) + " adapter=" + sel.AdapterHook + " env=" + env["COROQ_LOAD_DLLS"] + " logs=" + String.Join(" / ",sel.Log) + ")");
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
            File.WriteAllText(QolStore.PartialMarker(Qol.FairRacesId),"partial");
            File.WriteAllText(QolStore.PartialMarker(Qol.SpotifyId),"partial");
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.LivePlugins.Count == 0 && sel.AdapterHook == null && !env.ContainsKey("COROQ_LOAD_DLLS"),"partial markers on every live row suppress the live adapter");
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

            // 7. missing manifest fails closed; Benchmark.HookOnly strips QoL too
            File.Delete(manifestFile);
            env = Env("loose.dll",@"C:\Tools\hook\scripthook.dll","Motels.dll");
            sel = Qol.Apply(env,prefs,true,home);
            Need(!sel.Active && !env.ContainsKey(Qol.NativeVariable) && env["COROQ_LOAD_DLLS"] == @"C:\Tools\hook\scripthook.dll" && sel.Log.Any(l => l.Contains("manifest missing")),"without the pinned manifest nothing from the QoL store is loaded");
            writeManifest();
            for (int i = 0; i < files.Count; i++) if (((Dictionary<string,object>)files[i])["path"] as string == "live/ViceHook.dll") { files.RemoveAt(i); break; }
            writeManifest();
            State(store,Item("fairraces",true),Item("kerosene",false),Item("spotify_radio",false));
            env = Env();
            sel = Qol.Apply(env,prefs,true,home);
            Need(sel.AdapterHook == null && sel.Log.Any(l => l.Contains("ViceHook.dll") && l.Contains("pinned")),"an unpinned adapter prerequisite is refused");
            var bench = Env("loose.dll",@"C:\Tools\hook\scripthook.dll","Motels.dll");
            Benchmark.HookOnly(bench,"C:\\bench\\hook.dll");
            Need(bench["COROQ_LOAD_DLLS"] == "C:\\bench\\hook.dll" && !bench.ContainsKey(Mods.Variable) && !bench.ContainsKey(Qol.NativeVariable),"benchmark strips user mods and QoL native basenames");
        } finally {
            Qol.StoreOverride = oldStore; Qol.SeedOverride = oldSeed; Qol.ManifestOverride = oldManifest;
        }
        Console.WriteLine("qol: seed copy-if-absent; live defaults and state toggles route only through the adapter after user hooks; unhealthy/changed/missing files and basename conflicts suppress rows; native rows require enabled+healthy+pinned SHA/size+data and pass basenames only; disabled/benchmark strips QoL variables and never touches prefs lists");
    }
}
}
