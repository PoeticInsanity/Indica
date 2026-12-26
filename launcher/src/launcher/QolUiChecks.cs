// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Collections.Specialized;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Net;
using System.Text;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

namespace Coroq {
internal sealed partial class Shell {
    sealed class QolTestFixture {
        internal string Root, Store, Seed, Manifest;
        internal byte[] MotelsZip, HomesteadZip, MotelsDll, HomesteadDll;
        internal byte[] HomesteadCredits, HomesteadReadme, HomesteadThirdParty, HomesteadChristmas, HomesteadData;
        internal Dictionary<string,byte[]> Live;
    }

    static void QolNeed(bool ok,string what) {
        if (!ok) throw new InvalidOperationException("qolStore: " + what);
    }
    static string QolSha(byte[] data) {
        using (var stream = new MemoryStream(data)) return Files.Hash(stream).ToLowerInvariant();
    }
    static byte[] QolBytes(string text) { return Encoding.UTF8.GetBytes(text); }
    static Dictionary<string,object> QolPin(string path,byte[] data) {
        return new Dictionary<string,object> { { "path",path }, { "size",(long)data.Length }, { "sha256",QolSha(data) } };
    }
    static byte[] QolZip(Dictionary<string,byte[]> entries,Action<ZipArchive> more = null) {
        using (var stream = new MemoryStream()) {
            using (var zip = new ZipArchive(stream,ZipArchiveMode.Create,true)) {
                foreach (var pair in entries) {
                    var entry = zip.CreateEntry(pair.Key,CompressionLevel.NoCompression);
                    using (var output = entry.Open()) output.Write(pair.Value,0,pair.Value.Length);
                }
                if (more != null) more(zip);
            }
            return stream.ToArray();
        }
    }
    static Dictionary<string,object> QolDownloadEntry(string id,string name,string author,string version,byte[] archive,string officialUrl,List<Dictionary<string,object>> runtime,List<string> notices) {
        var license = new Dictionary<string,object> {
            { "name",id == Qol.MotelsId ? "All rights reserved" : "Homestead license (personal play and share links only)" },
            { "credit",id == Qol.MotelsId ? "Leonida Motels by sjackp" : "Homestead by svnvs" },
            { "credit_url",id == Qol.MotelsId ? QolCatalog.MotelsProjectUrl : QolCatalog.HomesteadProjectUrl },
            { "terms","official release only; never bundled or redistributed" }
        };
        if (id == Qol.HomesteadId) license["license_url"] = "https://git.gtahub.st/seven/homestead/raw/tag/v0.4.1/LICENSE.md";
        var official = new Dictionary<string,object> {
            { "asset_url",officialUrl }, { "asset_name",Path.GetFileName(new Uri(officialUrl).AbsolutePath) },
            { "asset_size",(long)archive.Length }, { "asset_sha256",QolSha(archive) },
            { "project_url",id == Qol.MotelsId ? QolCatalog.MotelsProjectUrl : QolCatalog.HomesteadProjectUrl }
        };
        var download = new Dictionary<string,object> {
            { "filename",Path.GetFileName(new Uri(officialUrl).AbsolutePath) },
            { "expected_size",(long)archive.Length }, { "expected_sha256",QolSha(archive) },
            { "runtime_files",new ArrayList(runtime.Cast<object>().ToArray()) },
            { "notice_files",new ArrayList(notices.Cast<object>().ToArray()) }
        };
        return new Dictionary<string,object> {
            { "id",id }, { "name",name }, { "author",author }, { "version",version }, { "default_enabled",false },
            { "license",license }, { "official",official }, { "download",download }
        };
    }
    static QolTestFixture QolMakeFixture(string root,string store) {
        var fx = new QolTestFixture { Root = root, Store = store, Seed = Path.Combine(root,"qol-ui-seed"), Manifest = Path.Combine(root,"qol-ui-manifest.json") };
        Directory.CreateDirectory(fx.Seed); Directory.CreateDirectory(fx.Store);
        fx.Live = new Dictionary<string,byte[]> {
            { Qol.LoaderFile,QolBytes("ui-loader") }, { Qol.AdapterFile,QolBytes("ui-adapter") },
            { Qol.FairRacesFile,QolBytes("ui-fairraces") }, { "FairRaces.ini",QolBytes("[fair]\n") },
            { Qol.KeroseneFile,QolBytes("ui-kerosene") }, { Qol.KeroseneFolder + "/settings.ini",QolBytes("menu_key=F4\n") },
            { Qol.SpotifyFile,QolBytes("ui-spotify") }, { "vi_radio.toml",QolBytes("auto_update = false\n") }
        };
        foreach (var pair in fx.Live) {
            string file = Path.Combine(fx.Seed,pair.Key.Replace('/',Path.DirectorySeparatorChar));
            Directory.CreateDirectory(Path.GetDirectoryName(file)); File.WriteAllBytes(file,pair.Value);
        }
        fx.MotelsDll = QolBytes("ui-motels-dll");
        var motels = new Dictionary<string,byte[]> {
            { Qol.MotelsDll,fx.MotelsDll }, { "README.md",QolBytes("Motels readme") },
            { "LICENSE",QolBytes("Motels license") }, { "licenses/MinHook-LICENSE.txt",QolBytes("MinHook license") }
        };
        fx.MotelsZip = QolZip(motels);
        fx.HomesteadDll = QolBytes("ui-homestead-dll");
        fx.HomesteadCredits = QolBytes("Homestead credits"); fx.HomesteadReadme = QolBytes("Homestead readme");
        fx.HomesteadThirdParty = QolBytes("Homestead third-party notices"); fx.HomesteadChristmas = QolBytes("Homestead Christmas 1\n");
        fx.HomesteadData = QolBytes("Homestead data bytes");
        var homestead = new Dictionary<string,byte[]> {
            { Qol.HomesteadDll,fx.HomesteadDll }, { "Homestead/CREDITS.md",fx.HomesteadCredits },
            { "Homestead/README.md",fx.HomesteadReadme }, { "Homestead/THIRD-PARTY.txt",fx.HomesteadThirdParty },
            { "Homestead/christmas.txt",fx.HomesteadChristmas }, { "Homestead/data/pack.bin",fx.HomesteadData }
        };
        fx.HomesteadZip = QolZip(homestead);
        long dataBytes = fx.HomesteadCredits.Length + fx.HomesteadReadme.Length + fx.HomesteadThirdParty.Length + fx.HomesteadChristmas.Length + fx.HomesteadData.Length;
        var files = new ArrayList();
        foreach (var pair in fx.Live) files.Add(QolPin("live/" + pair.Key.Replace('\\','/'),pair.Value));
        var components = new ArrayList {
            new Dictionary<string,object> { { "id","vicehook" }, { "default_enabled",true } },
            new Dictionary<string,object> { { "id","vicehook_loader" }, { "default_enabled",true } },
            new Dictionary<string,object> { { "id","fairraces" }, { "default_enabled",true }, { "version","0.4.1" } },
            new Dictionary<string,object> { { "id","kerosene" }, { "default_enabled",true }, { "version","0.14.1-alpha" } },
            new Dictionary<string,object> { { "id","spotify_radio" }, { "default_enabled",false }, { "version","0.3.3" } }
        };
        var motelsRuntime = new List<Dictionary<string,object>> { QolPin(Qol.MotelsDll,fx.MotelsDll) };
        var homesteadRuntime = new List<Dictionary<string,object>> {
            QolPin(Qol.HomesteadDll,fx.HomesteadDll),
            new Dictionary<string,object> { { "path","Homestead/" }, { "file_count",5 }, { "total_bytes",dataBytes } }
        };
        var entries = new ArrayList {
            QolDownloadEntry(Qol.MotelsId,"Leonida Motels","sjackp","0.8.0",fx.MotelsZip,QolCatalog.MotelsOfficialUrl,motelsRuntime,new List<string> { "README.md","LICENSE","licenses/MinHook-LICENSE.txt" }),
            QolDownloadEntry(Qol.HomesteadId,"Homestead","svnvs","0.4.1",fx.HomesteadZip,QolCatalog.HomesteadOfficialUrl,homesteadRuntime,new List<string> { "Homestead/CREDITS.md","Homestead/THIRD-PARTY.txt","Homestead/README.md" })
        };
        var manifest = new Dictionary<string,object> {
            { "schema",1 }, { "components",components }, { "files",files },
            { "download_only",new Dictionary<string,object> { { "entries",entries } } }
        };
        File.WriteAllText(fx.Manifest,Files.Json.Serialize(manifest));
        QolCatalog.ResetCache();
        return fx;
    }

    static Dictionary<string,object> QolStateDoc() {
        return Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(Qol.StateFile));
    }
    static List<Dictionary<string,object>> QolStateItems() {
        var doc = QolStateDoc();
        QolNeed(Convert.ToInt64(doc["schema"]) == 1,"state schema is 1");
        var list = new ArrayList();
        var items = doc["items"] as ArrayList;
        QolNeed(items != null,"state has items");
        var found = new List<Dictionary<string,object>>();
        foreach (Dictionary<string,object> item in items) found.Add(item);
        return found;
    }
    static Dictionary<string,object> QolStateItem(string id) {
        return QolStateItems().FirstOrDefault(i => String.Equals(Convert.ToString(i["id"]),id,StringComparison.OrdinalIgnoreCase));
    }
    static bool QolFlag(Dictionary<string,object> item,string key) {
        object value; return item != null && item.TryGetValue(key,out value) && value is bool && (bool)value;
    }
    static string QolStateString(Dictionary<string,object> item,string key) {
        object value; return item != null && item.TryGetValue(key,out value) && value != null ? Convert.ToString(value,CultureInfo.InvariantCulture) : null;
    }
    static void QolNeedCleanStore(string store) {
        QolNeed(!Directory.Exists(Path.Combine(store,".staging")),"no staging folder is left behind");
        QolNeed(Directory.GetFiles(store,"*.zip",SearchOption.AllDirectories).Length == 0,"no archive is cached or left behind");
        QolNeed(Directory.GetFiles(store,"*.tmp",SearchOption.AllDirectories).Length == 0,"no temporary install files remain");
        QolNeed(Directory.GetFiles(store,".partial-*",SearchOption.AllDirectories).Length == 0,"no partial-install marker remains");
    }
    static List<string> QolFilesUnder(string folder) {
        var found = new List<string>();
        if (!Directory.Exists(folder)) return found;
        string root = Path.GetFullPath(folder).TrimEnd('\\','/');
        foreach (string file in Directory.EnumerateFiles(folder,"*",SearchOption.AllDirectories)) {
            string full = Path.GetFullPath(file);
            if (!full.StartsWith(root + Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase)) continue;
            found.Add(full.Substring(root.Length + 1).Replace('\\','/'));
        }
        found.Sort(StringComparer.OrdinalIgnoreCase);
        return found;
    }
    static List<string> QolLiveFiles(string store) { return QolFilesUnder(Path.Combine(store,"live")); }
    static string QolLiveNames(string store) { return String.Join(",",QolLiveFiles(store).ToArray()); }
    static bool QolLiveHas(string store,string rel) {
        return QolLiveFiles(store).Any(f => String.Equals(f,rel,StringComparison.OrdinalIgnoreCase));
    }
    static void QolLiveNeed(string store,string what,params string[] required) {
        foreach (string rel in required)
            QolNeed(QolLiveHas(store,rel),what + ": qol\\live must contain " + rel + " (has " + QolLiveNames(store) + ")");
    }
    static void QolLiveLacks(string store,string what,params string[] forbidden) {
        foreach (string rel in forbidden)
            QolNeed(!QolLiveHas(store,rel),what + ": qol\\live must NOT contain " + rel + " (has " + QolLiveNames(store) + ")");
    }
    static void QolLiveEmpty(string store,string what) {
        QolNeed(QolLiveFiles(store).Count == 0,what + ": qol\\live must be empty (has " + QolLiveNames(store) + ")");
    }
    static void QolLiveNoBinaries(string store,string what) {
        var binaries = QolLiveFiles(store).Where(f => f.EndsWith(".asi",StringComparison.OrdinalIgnoreCase) || f.EndsWith(".dll",StringComparison.OrdinalIgnoreCase)).ToList();
        QolNeed(binaries.Count == 0,what + ": no .asi/.dll may remain in qol\\live (" + String.Join(",",binaries.ToArray()) + ")");
    }
    static void QolParkedHas(string store,string owner,string rel,string what) {
        string path = Path.Combine(store,"parked",owner,rel.Replace('/',Path.DirectorySeparatorChar));
        QolNeed(File.Exists(path),what + ": parked copy parked\\" + owner + "\\" + rel + " must exist");
    }
    static Dictionary<string,QolBuiltInPin> QolTestPins(QolTestFixture fx) {
        long dataBytes = fx.HomesteadCredits.Length + fx.HomesteadReadme.Length + fx.HomesteadThirdParty.Length + fx.HomesteadChristmas.Length + fx.HomesteadData.Length;
        return new Dictionary<string,QolBuiltInPin> {
            { Qol.MotelsId,new QolBuiltInPin { Id = Qol.MotelsId, AssetSize = fx.MotelsZip.Length, AssetSha256 = QolSha(fx.MotelsZip), RuntimeDll = Qol.MotelsDll,
                RuntimeDllSize = fx.MotelsDll.Length, RuntimeDllSha256 = QolSha(fx.MotelsDll) } },
            { Qol.HomesteadId,new QolBuiltInPin { Id = Qol.HomesteadId, AssetSize = fx.HomesteadZip.Length, AssetSha256 = QolSha(fx.HomesteadZip), RuntimeDll = Qol.HomesteadDll,
                RuntimeDllSize = fx.HomesteadDll.Length, RuntimeDllSha256 = QolSha(fx.HomesteadDll), RuntimeDataDir = Qol.HomesteadData, RuntimeDataCount = 5, RuntimeDataBytes = dataBytes } }
        };
    }

    static void QolTestStoreAndUi(string root,string home,QolTestFixture fx) {
        // Store defaults, atomic state, health, seeding and prefs independence.
        var prefs = new Preferences { onboarded = true, language = "en", data = Path.Combine(root,"qol-data"), cache = Path.Combine(root,"qol-cache") };
        prefs.mods.Add("loose.dll"); prefs.scriptHooks.Add(@"C:\Tools\hook\scripthook.dll");
        var snap = QolStore.Refresh(true,home);
        QolNeed(snap.Catalog.ManifestOk,"fixture manifest is read");
        QolNeed(QolStateItems().Count == 5,"state has the five QoL items");
        QolNeed(QolStateItems().Select(i => Convert.ToString(i["id"])).SequenceEqual(new[]{ "fairraces","kerosene","spotify_radio","leonida_motels","homestead" }),"state item ids and order");
        QolNeed(QolFlag(QolStateItem("fairraces"),"enabled") && QolFlag(QolStateItem("kerosene"),"enabled") && !QolFlag(QolStateItem("spotify_radio"),"enabled")
            && !QolFlag(QolStateItem("leonida_motels"),"enabled") && !QolFlag(QolStateItem("homestead"),"enabled"),"defaults: Fair Races ON, Kerosene ON, Spotify OFF, native rows OFF");
        QolNeed(QolFlag(QolStateItem("fairraces"),"healthy") && QolStateString(QolStateItem("fairraces"),"version") == "0.4.1"
            && QolStateString(QolStateItem("kerosene"),"version") == "0.14.1-alpha" && QolStateString(QolStateItem("spotify_radio"),"version") == "0.3.3","live health and versions in state");
        QolNeed(!QolFlag(QolStateItem("leonida_motels"),"installed") && !QolFlag(QolStateItem("homestead"),"healthy"),"native rows start uninstalled and unhealthy");
        QolLiveNeed(fx.Store,"defaults",Qol.LoaderFile,Qol.AdapterFile,Qol.FairRacesFile,"FairRaces.ini",Qol.KeroseneFile,"Kerosene/settings.ini");
        QolLiveLacks(fx.Store,"defaults",Qol.SpotifyFile,"vi_radio.toml");
        QolNeedCleanStore(fx.Store);

        // OFF parks the row's files outside qol\live; ON restores verified binaries and user config.
        string fairIni = Path.Combine(Qol.LiveFolder,"FairRaces.ini");
        File.WriteAllText(fairIni,"my own fairraces ini");
        QolStore.SetEnabled(Qol.FairRacesId,false,home);
        QolNeed(!QolFlag(QolStateItem("fairraces"),"enabled"),"off writes enabled=false");
        QolLiveLacks(fx.Store,"FairRaces off",Qol.FairRacesFile,"FairRaces.ini");
        QolLiveNeed(fx.Store,"FairRaces off keeps other enabled rows",Qol.KeroseneFile,"Kerosene/settings.ini",Qol.LoaderFile,Qol.AdapterFile);
        QolParkedHas(fx.Store,"fairraces",Qol.FairRacesFile,"FairRaces off parks the plugin");
        QolParkedHas(fx.Store,"fairraces","FairRaces.ini","FairRaces off parks user config");
        QolNeed(File.ReadAllText(Path.Combine(fx.Store,"parked","fairraces","FairRaces.ini")) == "my own fairraces ini","FairRaces off parks the latest user config");

        QolStore.SetEnabled(Qol.SpotifyId,true,home);
        QolLiveNeed(fx.Store,"Spotify on",Qol.SpotifyFile,"vi_radio.toml",Qol.LoaderFile,Qol.AdapterFile);
        QolLiveLacks(fx.Store,"Spotify on",Qol.FairRacesFile,"FairRaces.ini");
        var env = new StringDictionary();
        env[Mods.Variable] = "loose.dll"; env["COROQ_LOAD_DLLS"] = @"C:\Tools\hook\scripthook.dll";
        var selected = Qol.Apply(env,prefs,true,home);
        QolNeed(selected.LivePlugins.SequenceEqual(new[]{ "kerosene","spotify_radio" }) && selected.AdapterHook == Path.Combine(Qol.LiveFolder,Qol.AdapterFile)
            && env["COROQ_LOAD_DLLS"] == @"C:\Tools\hook\scripthook.dll;" + selected.AdapterHook,
            "core sees the state toggles (off Fair Races, on Spotify) through the adapter");
        QolLiveLacks(fx.Store,"after core apply with FairRaces off",Qol.FairRacesFile,"FairRaces.ini");

        QolStore.SetEnabled(Qol.SpotifyId,false,home);
        QolLiveNeed(fx.Store,"Spotify off keeps Kerosene",Qol.KeroseneFile,"Kerosene/settings.ini",Qol.LoaderFile,Qol.AdapterFile);
        QolLiveLacks(fx.Store,"Spotify off",Qol.SpotifyFile,"vi_radio.toml",Qol.FairRacesFile,"FairRaces.ini");
        QolParkedHas(fx.Store,"spotify_radio",Qol.SpotifyFile,"Spotify off parks vi_radio.asi");
        QolParkedHas(fx.Store,"spotify_radio","vi_radio.toml","Spotify off parks vi_radio.toml");
        QolStore.SetEnabled(Qol.FairRacesId,true,home);
        QolLiveNeed(fx.Store,"FairRaces on restores",Qol.FairRacesFile,"FairRaces.ini",Qol.KeroseneFile,"Kerosene/settings.ini",Qol.LoaderFile,Qol.AdapterFile);
        QolLiveLacks(fx.Store,"FairRaces on",Qol.SpotifyFile,"vi_radio.toml");
        QolNeed(File.ReadAllText(fairIni) == "my own fairraces ini" && File.ReadAllBytes(Path.Combine(Qol.LiveFolder,Qol.FairRacesFile)).SequenceEqual(fx.Live[Qol.FairRacesFile]),
            "FairRaces on restores the verified binary and parked user config");

        // Pinned live binaries repair from bundled pinned originals; user config files stay.
        fairIni = Path.Combine(Qol.LiveFolder,"FairRaces.ini");
        File.WriteAllText(fairIni,"my own ini");
        string kerUser = Path.Combine(Qol.LiveFolder,Qol.KeroseneFolder,"user.cfg");
        File.WriteAllText(kerUser,"keep user config");
        File.WriteAllBytes(Path.Combine(Qol.LiveFolder,Qol.KeroseneFile),QolBytes("tampered"));
        snap = QolStore.Refresh(true,home);
        QolNeed(snap.Get(Qol.KeroseneId).Healthy && File.ReadAllBytes(Path.Combine(Qol.LiveFolder,Qol.KeroseneFile)).SequenceEqual(fx.Live[Qol.KeroseneFile]),
            "changed pinned live binary restored from the bundled copy");
        QolNeed(File.ReadAllText(fairIni) == "my own ini" && File.ReadAllText(kerUser) == "keep user config","live repair preserves user config files");
        QolLiveLacks(fx.Store,"binary repair",Qol.SpotifyFile,"vi_radio.toml");
        QolParkedHas(fx.Store,"kerosene",Qol.KeroseneFile,"tampered live binary is parked before repair");
        string staledParked = Path.Combine(fx.Store,"parked","kerosene");
        if (Directory.Exists(staledParked)) Directory.Delete(staledParked,true);
        File.Delete(Path.Combine(Qol.LiveFolder,Qol.AdapterFile));
        snap = QolStore.Refresh(true,home);
        QolNeed(File.Exists(Path.Combine(Qol.LiveFolder,Qol.AdapterFile)) && File.ReadAllBytes(Path.Combine(Qol.LiveFolder,Qol.AdapterFile)).SequenceEqual(fx.Live[Qol.AdapterFile])
            && snap.Get(Qol.FairRacesId).Healthy && snap.Get(Qol.SpotifyId).Healthy,
            "missing shared pinned live binary restored for every live row");
        File.WriteAllBytes(Path.Combine(Qol.LiveFolder,Qol.SpotifyFile),QolBytes("tampered spotify"));
        QolStore.SetEnabled(Qol.SpotifyId,true,home);
        QolNeed(File.ReadAllBytes(Path.Combine(Qol.LiveFolder,Qol.SpotifyFile)).SequenceEqual(fx.Live[Qol.SpotifyFile])
            && File.ReadAllText(Path.Combine(Qol.LiveFolder,"vi_radio.toml")) == "auto_update = false\n" && QolFlag(QolStateItem("spotify_radio"),"healthy"),
            "enabling a live row restores its verified pinned binary over stale live bytes");
        QolStore.SetEnabled(Qol.SpotifyId,false,home);
        QolLiveLacks(fx.Store,"Spotify off again",Qol.SpotifyFile,"vi_radio.toml");

        // Bundled copy bad too: repair cannot proceed; the row is parked out of live and gets live-specific wording.
        string seedKerosene = Path.Combine(Qol.SeedFolder,Qol.KeroseneFile);
        byte[] goodSeedKerosene = File.ReadAllBytes(seedKerosene);
        try {
            File.WriteAllBytes(seedKerosene,QolBytes("bad bundled"));
            File.WriteAllBytes(Path.Combine(Qol.LiveFolder,Qol.KeroseneFile),QolBytes("tampered too"));
            snap = QolStore.Refresh(true,home);
            QolNeed(!snap.Get(Qol.KeroseneId).Healthy && snap.Get(Qol.KeroseneId).ErrorKey == "qolStatusDamaged" && !QolFlag(QolStateItem("kerosene"),"healthy"),
                "changed live binary with no valid bundled original stays unhealthy");
            QolLiveLacks(fx.Store,"failed Kerosene repair",Qol.KeroseneFile,"Kerosene/settings.ini");
            QolParkedHas(fx.Store,"kerosene",Qol.KeroseneFile,"failed repair parks the tampered binary");
            QolNeed(File.ReadAllText(Path.Combine(fx.Store,"parked","kerosene",Qol.KeroseneFile)) == "tampered too","failed repair parks the tampered bytes instead of leaving them in live");
            env = new StringDictionary(); env[Mods.Variable] = "loose.dll"; env["COROQ_LOAD_DLLS"] = @"C:\Tools\hook\scripthook.dll";
            selected = Qol.Apply(env,prefs,true,home);
            QolNeed(selected.LivePlugins.SequenceEqual(new[]{ "fairraces" }) && !env["COROQ_LOAD_DLLS"].Contains("kerosene"),"core refuses the unrepaired changed live binary");
            QolLiveLacks(fx.Store,"core apply with bad Kerosene",Qol.KeroseneFile,"Kerosene/settings.ini");
            QolLiveNeed(fx.Store,"core apply with bad Kerosene still loads FairRaces",Qol.FairRacesFile,"FairRaces.ini",Qol.LoaderFile,Qol.AdapterFile);
            var ui = SettingsWindow(home,"en");
            try {
                ui.RowsShown("system");
                var liveRow = ui.RowNow("qol.kerosene");
                QolNeed(liveRow != null && liveRow.Warn == ui.T("qolStatusLiveUnrepaired"),"live row shows live-specific repair failure (" + (liveRow == null ? "none" : liveRow.Warn) + ")");
                QolNeed(liveRow.Warn != ui.T("qolStatusDamaged") && liveRow.Warn != ui.T("qolStatusMissing"),"live wording differs from download-row wording");
                var dlRow = ui.RowNow("qol.leonida_motels");
                QolNeed(dlRow != null && dlRow.Notes.Contains(ui.T("qolStatusMissing")),"download row keeps its download-specific wording");
            } finally { ui.Close(); }
        } finally {
            File.WriteAllBytes(seedKerosene,goodSeedKerosene);
            snap = QolStore.Refresh(true,home);
            QolNeed(snap.Get(Qol.KeroseneId).Healthy && File.ReadAllBytes(Path.Combine(Qol.LiveFolder,Qol.KeroseneFile)).SequenceEqual(goodSeedKerosene)
                && File.ReadAllText(Path.Combine(Qol.LiveFolder,Qol.KeroseneFolder,"user.cfg")) == "keep user config",
                "restoring the bundled original heals the parked row and keeps user config");
            string badParked = Path.Combine(fx.Store,"parked","kerosene");
            if (Directory.Exists(badParked)) Directory.Delete(badParked,true);
        }

        // Optional/extras in state are preserved; corrupt state recovers to a valid schema-1 file.
        var extraState = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(Qol.StateFile));
        ((ArrayList)extraState["items"]).Add(new Dictionary<string,object> { { "id","vicehook" }, { "enabled",true }, { "installed",true }, { "healthy",true }, { "version","0.33.0" } });
        File.WriteAllText(Qol.StateFile,Files.Json.Serialize(extraState));
        snap = QolStore.Refresh(true,home);
        QolNeed(QolStateItem("vicehook") != null && QolFlag(QolStateItem("vicehook"),"enabled"),"optional vicehook state item preserved");
        File.WriteAllText(Qol.StateFile,"{ not json");
        snap = QolStore.Refresh(true,home);
        QolNeed(QolStateItems().Count == 5 && QolFlag(QolStateItem("fairraces"),"enabled"),"corrupt state recovers to valid defaults");
        QolNeed(prefs.mods.SequenceEqual(new[]{ "loose.dll" }) && prefs.scriptHooks.SequenceEqual(new[]{ @"C:\Tools\hook\scripthook.dll" }),"store state/health never touches prefs mod lists");

        // Conflicts are detected per basename / store path.
        var conflictPrefs = new Preferences { mods = new List<string> { "Motels.dll" }, scriptHooks = new List<string> { @"C:\Hooks\FairRaces.asi" } };
        QolNeed(QolStore.Conflict(Qol.MotelsId,conflictPrefs) == "Motels.dll" && QolStore.Conflict(Qol.FairRacesId,conflictPrefs) == "FairRaces.asi"
            && QolStore.Conflict(Qol.HomesteadId,conflictPrefs) == null,"script-hook and mod basename conflicts detected per row");
        var vicePrefs = new Preferences { mods = new List<string> { "ViceHook.dll" } };
        QolNeed(QolStore.Conflict(Qol.SpotifyId,vicePrefs) == "ViceHook.dll","a ViceHook.dll user mod conflicts with the live layer");
        var inStorePrefs = new Preferences { scriptHooks = new List<string> { Path.Combine(Qol.NativeFolder,Qol.HomesteadDll) } };
        QolNeed(QolStore.Conflict(Qol.HomesteadId,inStorePrefs) != null,"a user hook pointing into the QoL store conflicts");
    }

    static void QolTestLiveUiToggles(string root,string home,QolTestFixture fx) {
        string store = Path.Combine(root,"qol-live-ui-store");
        if (Directory.Exists(store)) Directory.Delete(store,true);
        string oldStore = Qol.StoreOverride;
        Qol.StoreOverride = store; QolCatalog.ResetCache(); QolJobs.Reset(); QolDownload.Fetcher = null;
        var shell = SettingsWindow(home,"en");
        try {
            shell.RowsShown("system");
            QolNeed(shell.RowNow("qol.fair_races").At == 1 && shell.RowNow("qol.kerosene").At == 1 && shell.RowNow("qol.spotify_radio").At == 0,
                "live rows start from defaults (Fair Races/Kerosene ON, Spotify OFF)");
            QolLiveNeed(store,"ui defaults",Qol.LoaderFile,Qol.AdapterFile,Qol.FairRacesFile,"FairRaces.ini",Qol.KeroseneFile,"Kerosene/settings.ini");
            QolLiveLacks(store,"ui defaults",Qol.SpotifyFile,"vi_radio.toml");

            shell.ChooseDrawn(shell.pane.Rows["qol.spotify_radio"],1);
            Settle();
            QolNeed(shell.TopLayer == null && QolFlag(QolStateItem("spotify_radio"),"enabled") && shell.RowNow("qol.spotify_radio").At == 1,
                "UI Spotify switch turns on without a dialog or download");
            QolLiveNeed(store,"ui Spotify on",Qol.SpotifyFile,"vi_radio.toml",Qol.LoaderFile,Qol.AdapterFile,Qol.FairRacesFile,Qol.KeroseneFile);
            File.WriteAllText(Path.Combine(Qol.LiveFolder,"vi_radio.toml"),"auto_update = true\n");
            File.WriteAllText(Path.Combine(Qol.LiveFolder,"vi_radio_state.json"),"{\"user\":1}");
            shell.RowsShown("system");
            shell.ChooseDrawn(shell.pane.Rows["qol.spotify_radio"],0);
            Settle();
            QolNeed(!QolFlag(QolStateItem("spotify_radio"),"enabled") && shell.RowNow("qol.spotify_radio").At == 0,"UI Spotify switch turns off");
            QolLiveLacks(store,"ui Spotify off",Qol.SpotifyFile,"vi_radio.toml","vi_radio_state.json");
            QolLiveNeed(store,"ui Spotify off keeps other enabled rows",Qol.FairRacesFile,"FairRaces.ini",Qol.KeroseneFile,"Kerosene/settings.ini",Qol.LoaderFile,Qol.AdapterFile);
            QolParkedHas(store,"spotify_radio",Qol.SpotifyFile,"ui Spotify off");
            QolParkedHas(store,"spotify_radio","vi_radio.toml","ui Spotify off");
            QolParkedHas(store,"spotify_radio","vi_radio_state.json","ui Spotify off");
            QolNeed(File.ReadAllText(Path.Combine(store,"parked","spotify_radio","vi_radio.toml")) == "auto_update = true\n"
                && File.ReadAllText(Path.Combine(store,"parked","spotify_radio","vi_radio_state.json")) == "{\"user\":1}",
                "UI Spotify off parks the latest config and runtime state");

            shell.RowsShown("system");
            shell.ChooseDrawn(shell.pane.Rows["qol.fair_races"],0);
            Settle();
            QolNeed(!QolFlag(QolStateItem("fairraces"),"enabled") && shell.RowNow("qol.fair_races").At == 0,"UI Fair Races switch turns off");
            QolLiveLacks(store,"ui FairRaces off",Qol.FairRacesFile,"FairRaces.ini");
            QolLiveNeed(store,"ui FairRaces off keeps Kerosene + shared",Qol.KeroseneFile,"Kerosene/settings.ini",Qol.LoaderFile,Qol.AdapterFile);
            QolParkedHas(store,"fairraces",Qol.FairRacesFile,"ui FairRaces off");
            QolParkedHas(store,"fairraces","FairRaces.ini","ui FairRaces off");

            shell.RowsShown("system");
            shell.ChooseDrawn(shell.pane.Rows["qol.kerosene"],0);
            Settle();
            QolNeed(!QolFlag(QolStateItem("kerosene"),"enabled") && shell.RowNow("qol.kerosene").At == 0,"UI Kerosene switch turns off");
            QolLiveEmpty(store,"ui all live rows off");
            QolLiveNoBinaries(store,"ui all live rows off");
            QolParkedHas(store,"shared",Qol.LoaderFile,"ui all live rows off");
            QolParkedHas(store,"shared",Qol.AdapterFile,"ui all live rows off");
            QolParkedHas(store,"kerosene",Qol.KeroseneFile,"ui all live rows off");
            QolParkedHas(store,"kerosene","Kerosene/settings.ini","ui all live rows off");
            var prefs = new Preferences { onboarded = true, language = "en" };
            var env = new StringDictionary(); env["COROQ_LOAD_DLLS"] = @"C:\Tools\hook\scripthook.dll";
            var sel = Qol.Apply(env,prefs,true,home);
            QolNeed(sel.LivePlugins.Count == 0 && sel.AdapterHook == null && env["COROQ_LOAD_DLLS"] == @"C:\Tools\hook\scripthook.dll" && QolLiveFiles(store).Count == 0,
                "all live rows OFF through the UI: no adapter hook is added and qol\\live stays empty");

            shell.RowsShown("system");
            shell.ChooseDrawn(shell.pane.Rows["qol.spotify_radio"],1);
            Settle();
            QolNeed(QolFlag(QolStateItem("spotify_radio"),"enabled") && shell.RowNow("qol.spotify_radio").At == 1,"UI Spotify row turns on again");
            QolLiveNeed(store,"ui Spotify only",Qol.SpotifyFile,"vi_radio.toml","vi_radio_state.json",Qol.LoaderFile,Qol.AdapterFile);
            QolLiveLacks(store,"ui Spotify only",Qol.FairRacesFile,"FairRaces.ini",Qol.KeroseneFile,"Kerosene/settings.ini");
            QolNeed(QolLiveFiles(store).All(f => f.StartsWith("vi_radio",StringComparison.OrdinalIgnoreCase) || f.StartsWith("ViceHook",StringComparison.OrdinalIgnoreCase)),
                "ui Spotify only: qol\\live has only Spotify and shared files (" + QolLiveNames(store) + ")");
            QolNeed(File.ReadAllText(Path.Combine(Qol.LiveFolder,"vi_radio.toml")) == "auto_update = true\n"
                && File.ReadAllText(Path.Combine(Qol.LiveFolder,"vi_radio_state.json")) == "{\"user\":1}"
                && File.ReadAllBytes(Path.Combine(Qol.LiveFolder,Qol.SpotifyFile)).SequenceEqual(fx.Live[Qol.SpotifyFile]),
                "ui Spotify on restores the verified binary with parked user config/state");
            env = new StringDictionary(); env["COROQ_LOAD_DLLS"] = @"C:\Tools\hook\scripthook.dll";
            sel = Qol.Apply(env,prefs,true,home);
            QolNeed(sel.LivePlugins.SequenceEqual(new[]{ "spotify_radio" }) && sel.AdapterHook == Path.Combine(Qol.LiveFolder,Qol.AdapterFile)
                && env["COROQ_LOAD_DLLS"] == @"C:\Tools\hook\scripthook.dll;" + sel.AdapterHook,
                "ui Spotify only: core loads just Spotify through the adapter");

            shell.RowsShown("system");
            shell.ChooseDrawn(shell.pane.Rows["qol.spotify_radio"],0);
            Settle();
            QolLiveEmpty(store,"ui Spotify off after only-on");
            env = new StringDictionary(); env["COROQ_LOAD_DLLS"] = @"C:\Tools\hook\scripthook.dll";
            sel = Qol.Apply(env,prefs,true,home);
            QolNeed(sel.LivePlugins.Count == 0 && sel.AdapterHook == null && env["COROQ_LOAD_DLLS"] == @"C:\Tools\hook\scripthook.dll" && QolLiveFiles(store).Count == 0,
                "toggled OFF through the UI: next launch parks everything and exposes no adapter");
            QolNeedCleanStore(store);
        } finally {
            shell.Close(); QolJobs.Reset(); QolDownload.Fetcher = null;
            Qol.StoreOverride = oldStore; QolCatalog.ResetCache();
        }
    }

    static void QolTestStoreMigration(string root,string home,QolTestFixture fx) {
        string store = Path.Combine(root,"qol-migration-store");
        if (Directory.Exists(store)) Directory.Delete(store,true);
        string oldStore = Qol.StoreOverride;
        Qol.StoreOverride = store; QolCatalog.ResetCache(); QolJobs.Reset();
        try {
            // Legacy 0.3.2 store: every live file already seeded in live\, including disabled Spotify and
            // its runtime files, plus stray material and a schema-1 state record.
            foreach (var pair in fx.Live) {
                string file = Path.Combine(Qol.LiveFolder,pair.Key.Replace('/',Path.DirectorySeparatorChar));
                Directory.CreateDirectory(Path.GetDirectoryName(file)); File.WriteAllBytes(file,pair.Value);
            }
            File.WriteAllText(Path.Combine(Qol.LiveFolder,"FairRaces.ini"),"user fairraces ini");
            File.WriteAllText(Path.Combine(Qol.LiveFolder,Qol.KeroseneFolder,"settings.ini"),"menu_key=F5\n");
            File.WriteAllText(Path.Combine(Qol.LiveFolder,"FairRaces.log"),"fair log");
            File.WriteAllText(Path.Combine(Qol.LiveFolder,"vi_radio.toml"),"auto_update = true\n");
            File.WriteAllText(Path.Combine(Qol.LiveFolder,"vi_radio_state.json"),"{\"user\":1}");
            File.WriteAllText(Path.Combine(Qol.LiveFolder,"vi_radio.log"),"spotify log");
            File.WriteAllText(Path.Combine(Qol.LiveFolder,"unknown.asi"),"stray");
            Directory.CreateDirectory(store);
            File.WriteAllText(Qol.StateFile,Files.Json.Serialize(new Dictionary<string,object> { { "schema",1 }, { "items",new ArrayList {
                new Dictionary<string,object> { { "id","fairraces" }, { "enabled",true }, { "installed",true }, { "healthy",true } },
                new Dictionary<string,object> { { "id","kerosene" }, { "enabled",true }, { "installed",true }, { "healthy",true } },
                new Dictionary<string,object> { { "id","spotify_radio" }, { "enabled",false }, { "installed",true }, { "healthy",true } },
                new Dictionary<string,object> { { "id","leonida_motels" }, { "enabled",false }, { "installed",false }, { "healthy",false } },
                new Dictionary<string,object> { { "id","homestead" }, { "enabled",false }, { "installed",false }, { "healthy",false } }
            } } }));

            var snap = QolStore.Refresh(true,home);
            QolNeed(snap.Get(Qol.FairRacesId).Enabled && snap.Get(Qol.FairRacesId).Healthy && snap.Get(Qol.KeroseneId).Healthy
                && !snap.Get(Qol.SpotifyId).Enabled && snap.Get(Qol.SpotifyId).Healthy,
                "migration: enabled rows stay healthy and disabled Spotify is restorable/healthy");
            QolLiveNeed(store,"migration refresh",Qol.FairRacesFile,"FairRaces.ini","FairRaces.log",Qol.KeroseneFile,"Kerosene/settings.ini",Qol.LoaderFile,Qol.AdapterFile);
            QolLiveLacks(store,"migration refresh",Qol.SpotifyFile,"vi_radio.toml","vi_radio_state.json","vi_radio.log","unknown.asi");
            QolNeed(File.ReadAllText(Path.Combine(Qol.LiveFolder,"FairRaces.ini")) == "user fairraces ini"
                && File.ReadAllText(Path.Combine(Qol.LiveFolder,"FairRaces.log")) == "fair log"
                && File.ReadAllText(Path.Combine(Qol.LiveFolder,Qol.KeroseneFolder,"settings.ini")) == "menu_key=F5\n",
                "migration: enabled rows and their user data stay in live");
            QolParkedHas(store,"spotify_radio",Qol.SpotifyFile,"migration refresh");
            QolParkedHas(store,"spotify_radio","vi_radio.toml","migration refresh");
            QolParkedHas(store,"spotify_radio","vi_radio_state.json","migration refresh");
            QolParkedHas(store,"spotify_radio","vi_radio.log","migration refresh");
            QolParkedHas(store,"other","unknown.asi","migration refresh");
            QolNeed(File.ReadAllText(Path.Combine(store,"parked","spotify_radio","vi_radio.toml")) == "auto_update = true\n"
                && File.ReadAllText(Path.Combine(store,"parked","spotify_radio","vi_radio_state.json")) == "{\"user\":1}",
                "migration: disabled Spotify config/state parked intact");
            QolNeed(!QolFlag(QolStateItem("spotify_radio"),"enabled") && QolFlag(QolStateItem("spotify_radio"),"healthy"),
                "migration: state keeps disabled Spotify OFF with verified parked/seed availability");

            snap = QolStore.SetEnabled(Qol.SpotifyId,true,home);
            QolNeed(snap.Get(Qol.SpotifyId).Enabled && snap.Get(Qol.SpotifyId).Healthy,"migration: enabling Spotify reports healthy");
            QolLiveNeed(store,"migration Spotify on",Qol.SpotifyFile,"vi_radio.toml","vi_radio_state.json","vi_radio.log",Qol.LoaderFile,Qol.AdapterFile);
            QolNeed(File.ReadAllBytes(Path.Combine(Qol.LiveFolder,Qol.SpotifyFile)).SequenceEqual(fx.Live[Qol.SpotifyFile])
                && File.ReadAllText(Path.Combine(Qol.LiveFolder,"vi_radio.toml")) == "auto_update = true\n"
                && File.ReadAllText(Path.Combine(Qol.LiveFolder,"vi_radio_state.json")) == "{\"user\":1}",
                "migration: Spotify ON restores the verified binary and parked user config/state");

            QolStore.SetEnabled(Qol.SpotifyId,false,home);
            QolStore.SetEnabled(Qol.FairRacesId,false,home);
            QolStore.SetEnabled(Qol.KeroseneId,false,home);
            QolLiveEmpty(store,"migration all live rows off");
            QolLiveNoBinaries(store,"migration all live rows off");
            QolParkedHas(store,"shared",Qol.AdapterFile,"migration all live rows off");

            // Damaged parked copy for a disabled row fails closed in store health and enable, then heals from seed.
            string seedSpotify = Path.Combine(fx.Seed,Qol.SpotifyFile);
            byte[] goodSeedSpotify = File.ReadAllBytes(seedSpotify);
            string parkedSpotify = Path.Combine(store,"parked","spotify_radio",Qol.SpotifyFile);
            try {
                File.WriteAllBytes(parkedSpotify,QolBytes("damaged parked"));
                File.WriteAllBytes(seedSpotify,QolBytes("damaged seed"));
                snap = QolStore.Refresh(true,home);
                QolNeed(!snap.Get(Qol.SpotifyId).Healthy && snap.Get(Qol.SpotifyId).ErrorKey == "qolStatusDamaged" && !QolFlag(QolStateItem("spotify_radio"),"healthy"),
                    "migration: damaged parked disabled row is unhealthy/damaged");
                QolLiveEmpty(store,"migration damaged parked disabled row");
                snap = QolStore.SetEnabled(Qol.SpotifyId,true,home);
                QolNeed(!snap.Get(Qol.SpotifyId).Healthy && !QolFlag(QolStateItem("spotify_radio"),"healthy") && QolLiveFiles(store).Count == 0,
                    "migration: enabling with damaged parked/seed copies fails closed and exposes nothing in live");
            } finally {
                File.WriteAllBytes(seedSpotify,goodSeedSpotify);
            }
            snap = QolStore.Refresh(true,home);
            QolNeed(snap.Get(Qol.SpotifyId).Healthy && snap.Get(Qol.SpotifyId).Enabled,"migration: restored seed heals the damaged parked row");
            QolLiveNeed(store,"migration healed Spotify",Qol.SpotifyFile,Qol.LoaderFile,Qol.AdapterFile);
            QolNeed(QolLiveFiles(store).All(f => f.StartsWith("vi_radio",StringComparison.OrdinalIgnoreCase) || f.StartsWith("ViceHook",StringComparison.OrdinalIgnoreCase)),
                "migration: healed Spotify live contains only Spotify + shared files (" + QolLiveNames(store) + ")");
            QolStore.SetEnabled(Qol.SpotifyId,false,home);
            QolLiveEmpty(store,"migration final off");
            QolNeedCleanStore(store);
        } finally {
            Qol.StoreOverride = oldStore; QolCatalog.ResetCache(); QolJobs.Reset();
        }
    }

    static void QolTestKeroseneSeed(string root,string home,QolTestFixture fx) {
        string reg = Path.Combine(root,"qol-seed-regression");
        if (Directory.Exists(reg)) Directory.Delete(reg,true);
        string seed = Path.Combine(reg,"seed"), store = Path.Combine(reg,"store"), manifestFile = Path.Combine(reg,"manifest.json");
        Directory.CreateDirectory(seed); Directory.CreateDirectory(store);
        string rel = Qol.KeroseneFolder + "/settings.ini";
        byte[] newSeed = QolBytes("# Indica QoL defaults for Kerosene 0.14.1-alpha\nmenu_key=F4\nupdate_check=0\nworkshop_consent=0\nworkshop_enabled=0\ncheck_start=0\nauto_themes=0\n");
        foreach (var pair in fx.Live) {
            string file = Path.Combine(seed,pair.Key.Replace('/',Path.DirectorySeparatorChar));
            Directory.CreateDirectory(Path.GetDirectoryName(file));
            File.WriteAllBytes(file,pair.Key == rel ? newSeed : pair.Value);
        }
        Action<byte[]> writePin = delegate(byte[] bytes) {
            var doc = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(fx.Manifest));
            foreach (Dictionary<string,object> f in (ArrayList)doc["files"]) {
                if (Convert.ToString(f["path"]) == "live/Kerosene/settings.ini") { f["size"] = (long)bytes.Length; f["sha256"] = QolSha(bytes); }
            }
            File.WriteAllText(manifestFile,Files.Json.Serialize(doc));
            QolCatalog.ResetCache();
        };
        writePin(newSeed);
        string oldStore = Qol.StoreOverride, oldSeed = Qol.SeedOverride, oldManifest = Qol.ManifestOverride;
        Qol.StoreOverride = store; Qol.SeedOverride = seed; Qol.ManifestOverride = manifestFile; QolCatalog.ResetCache(); QolJobs.Reset();
        try {
            var prefs = new Preferences { onboarded = true, language = "en" };
            var snap = QolStore.Refresh(true,home);
            string settings = Path.Combine(Qol.LiveFolder,Qol.KeroseneFolder,"settings.ini");
            QolNeed(File.Exists(settings) && File.ReadAllBytes(settings).SequenceEqual(newSeed),"fresh store seed copies Kerosene/settings.ini byte-for-byte");
            QolNeed(snap.Get(Qol.KeroseneId).Healthy && QolFlag(QolStateItem("kerosene"),"healthy"),"health valid with the changed seed bytes");
            var env = new StringDictionary();
            var selected = Qol.Apply(env,prefs,true,home);
            QolNeed(selected.LivePlugins.Contains("kerosene") && selected.AdapterHook != null,"core loads Kerosene after seeding the changed settings.ini");
            QolNeedCleanStore(store);

            byte[] userEdit = QolBytes("# my own Kerosene hotkeys\nmenu_key=F4\n");
            File.WriteAllBytes(settings,userEdit);
            snap = QolStore.Refresh(true,home);
            QolNeed(File.ReadAllBytes(settings).SequenceEqual(userEdit) && snap.Get(Qol.KeroseneId).Healthy,"copy-if-absent never overwrites an existing Kerosene/settings.ini and health stays valid");
            byte[] nextSeed = QolBytes("# updated seed bytes\nmenu_key=F4\nupdate_check=0\n");
            File.WriteAllBytes(Path.Combine(seed,Qol.KeroseneFolder,"settings.ini"),nextSeed);
            writePin(nextSeed);
            snap = QolStore.Refresh(true,home);
            QolNeed(File.ReadAllBytes(settings).SequenceEqual(userEdit) && snap.Get(Qol.KeroseneId).Healthy,"a later seed change still leaves the existing user settings.ini untouched and healthy");
            File.Delete(settings);
            snap = QolStore.Refresh(true,home);
            QolNeed(File.ReadAllBytes(settings).SequenceEqual(nextSeed) && snap.Get(Qol.KeroseneId).Healthy,"a missing settings.ini is next seeded byte-for-byte from the updated seed and stays healthy");
            QolNeedCleanStore(store);
        } finally {
            Qol.StoreOverride = oldStore; Qol.SeedOverride = oldSeed; Qol.ManifestOverride = oldManifest; QolCatalog.ResetCache();
        }
    }

    static readonly string[] QolMenuKeys = { "menu.part.qol","menu.part.qol.help",
        "menu.qol.fair_races","menu.qol.fair_races.help","menu.qol.kerosene","menu.qol.kerosene.help",
        "menu.qol.spotify_radio","menu.qol.spotify_radio.help","menu.qol.discord_presence","menu.qol.discord_presence.help",
        "menu.qol.leonida_motels","menu.qol.leonida_motels.help","menu.qol.homestead","menu.qol.homestead.help" };
    static readonly string[] QolLocaleKeys = { "qolCredit","qolProjectLink","qolLicenseLine","qolLicenseMotels","qolLicenseHomestead","qolSizeLine",
        "qolDownloading","qolDownload","qolDownloadConfirm","qolStatusMissing","qolStatusDamaged","qolStatusManifestMissing","qolStatusLiveUnrepaired",
        "qolErrorOffline","qolErrorDownload","qolErrorMismatch","qolErrorArchive","qolErrorWrite","qolErrorConflict","qolErrorManifest" };

    static void QolTestUiDefaults(string root,string home,QolTestFixture fx) {
        var system = MenuMap.PageOf("system");
        var ids = system.Parts.Select(p => p.Id).ToList();
        QolNeed(ids.IndexOf("qol") >= 0 && ids.IndexOf("addons") > ids.IndexOf("qol"),"System page QoL fold sits above DLC/addons (" + String.Join(",",ids) + ")");
        var part = MenuMap.PartOf("qol");
        QolNeed(part.Fold && part.LauncherOnly && part.Label == "menu.part.qol" && part.Rows.SequenceEqual(QolRows.All),"qol fold is synthetic launcher-only, foldable and carries the six rows");
        foreach (string code in Locale.Codes) {
            var loc = new Locale(code);
            foreach (string key in QolMenuKeys) QolNeed(!String.IsNullOrWhiteSpace(GameMenu.Text(code,key)),code + ": menu key " + key);
            foreach (string key in QolLocaleKeys) QolNeed(loc.Strings.ContainsKey(key) && !String.IsNullOrWhiteSpace(loc.Strings[key]),code + ": launcher key " + key);
            var shell = SettingsWindow(home,code);
            try {
                var shownIds = shell.RowsShown("system");
                QolNeed(shell.lastPageFailure == null,code + ": system page builds");
                foreach (string rowId in QolRows.All) QolNeed(shownIds.Contains(rowId) && shell.pane.Rows.ContainsKey(rowId),code + ": row drawn " + rowId);
                var fair = shell.RowNow("qol.fair_races"); var ker = shell.RowNow("qol.kerosene"); var spot = shell.RowNow("qol.spotify_radio");
                var discord = shell.RowNow("qol.discord_presence"); var motels = shell.RowNow("qol.leonida_motels"); var homestead = shell.RowNow("qol.homestead");
                QolNeed(fair.At == 1 && ker.At == 1 && spot.At == 0 && discord.At == 1 && motels.At == 0 && homestead.At == 0,code + ": default switch states");
                foreach (var row in new[]{ fair,ker,spot,discord,motels,homestead }) {
                    QolNeed(row != null && row.Kind == RowKind.Switch && !row.Label.StartsWith("menu.",StringComparison.Ordinal) && !row.Label.StartsWith("qol.",StringComparison.Ordinal),
                        code + ": row label resolved: " + (row == null ? "none" : row.Label));
                    QolNeed(row.Help != null && !row.Help.StartsWith("menu.",StringComparison.Ordinal),code + ": help resolved: " + row.Id);
                }
                string motelsNotes = String.Join("\n",motels.Notes), homeNotes = String.Join("\n",homestead.Notes);
                QolNeed(motelsNotes.Contains("Leonida Motels by sjackp") && motelsNotes.Contains("github.com/sjackp/leonida-motels")
                    && motelsNotes.Contains(loc.T("qolLicenseLine",loc.T("qolLicenseMotels"))),code + ": Motels row shows credit, link and license");
                QolNeed(homeNotes.Contains("Homestead by svnvs") && homeNotes.Contains("git.gtahub.st/seven/homestead")
                    && homeNotes.Contains("raw/tag/v0.4.1/LICENSE.md")
                    && homeNotes.Contains(loc.T("qolLicenseLine",loc.T("qolLicenseHomestead"))),code + ": Homestead row shows credit, 0.4.1 license link and license");
                QolNeed(motelsNotes.Contains(shell.Size(184562)) || motelsNotes.Contains(shell.Size(fx.MotelsZip.Length)),code + ": Motels row shows download size");
                QolNeed(homeNotes.Contains(shell.Size(fx.HomesteadZip.Length)),code + ": Homestead row shows download size");
            } finally { shell.Close(); }
        }
        var open = SettingsWindow(home,"en");
        try {
            QolNeed(open.QolSizeText(184562) == open.Size(184562) && open.QolSizeText(369664) == open.Size(369664)
                && open.QolSizeText(95700570).Contains("91") && open.QolSizeText(95169372).Contains("91")
                && open.QolSizeText(95700570) == open.QolSizeText(95169372),
                "download sizes show ~0.2/0.4 MB for Motels and ~91 MB (90.8 MiB) for Homestead (" + open.QolSizeText(184562) + ", " + open.QolSizeText(369664) + ", " + open.QolSizeText(95700570) + ", " + open.QolSizeText(95169372) + ")");
            open.RowsShown("system");
            var privacy = new StackPanel(); open.BuildSection("privacy",privacy);
            QolNeed(!LogicalAll<CheckBox>(privacy).Any(c => NameOf(c) == open.T("discordPresence")),"Privacy page carries no duplicate Discord switch");
            var row = open.RowNow("qol.discord_presence");
            QolNeed(row != null && row.At == 1,"QoL Discord switch default on");
            row.Pick(0);
            QolNeed(!open.prefs.qolDiscordPresence && open.prefs.discordHidden,"QoL Discord switch off writes prefs");
            row = open.RowNow("qol.discord_presence");
            QolNeed(row.At == 0,"QoL Discord switch follows off");
            row.Pick(1);
            QolNeed(open.prefs.qolDiscordPresence && !open.prefs.discordHidden,"QoL Discord switch on writes prefs");
        } finally { open.Close(); }
    }

    static void QolTestUiFlow(string root,string home,QolTestFixture fx) {
        string store = Path.Combine(root,"qol-ui-flow-store");
        if (Directory.Exists(store)) Directory.Delete(store,true);
        Qol.StoreOverride = store; QolCatalog.ResetCache(); QolJobs.Reset(); QolDownload.Fetcher = null;
        var shell = SettingsWindow(home,"en");
        int fetches = 0; string fetchedUrl = null; bool offline = false;
        ManualResetEvent gate = null;
        byte[] motelsBytes = fx.MotelsZip, homesteadBytes = fx.HomesteadZip;
        try {
            shell.RowsShown("system");
            var beforeMods = shell.prefs.mods.ToList(); var beforeHooks = shell.prefs.scriptHooks.ToList();
            var shown = shell.pane.Rows["qol.leonida_motels"];
            QolNeed(shown.Now.At == 0 && shown.Now.Notes.Any(n => n != null && n.Contains("Leonida Motels by sjackp")),"Motels row starts off with credit");
            QolDownload.Fetcher = delegate(string url,string dest,long expectedSize,string expectedSha,Action<long> progress) {
                fetches++; fetchedUrl = url;
                if (offline && url == QolCatalog.HomesteadOfficialUrl) throw new WebException("offline fixture",WebExceptionStatus.ConnectFailure);
                byte[] bytes = url == QolCatalog.MotelsOfficialUrl ? motelsBytes : homesteadBytes;
                if (gate != null && url == QolCatalog.HomesteadOfficialUrl) {
                    if (progress != null) progress(bytes.Length / 2);
                    gate.WaitOne(60000);
                }
                File.WriteAllBytes(dest,bytes);
                if (progress != null) progress(bytes.Length);
            };
            var item = QolCatalog.Load().ById[Qol.MotelsId];
            shell.ChooseDrawn(shown,1);
            Settle();
            QolNeed(shell.TopLayer != null,"turning Motels on asks for confirmation before downloading");
            string dialogText = String.Join("\n",LogicalTexts(shell.TopLayer.Face).Where(t => t != null).ToArray());
            QolNeed(dialogText.Contains(item.Credit) && dialogText.Contains(item.AssetUrl) && dialogText.Contains(shell.T("qolLicenseMotels")) && dialogText.Contains(shell.Size(item.AssetSize)),
                "Motels confirmation shows credit, official URL, license and size: " + dialogText);
            QolNeed(fetches == 0 && !QolFlag(QolStateItem(Qol.MotelsId),"enabled"),"confirmation does not download or enable yet");
            var cancel = LogicalAll<Button>(shell.TopLayer.Face).FirstOrDefault(b => NameOf(b) == shell.T("cancel"));
            QolNeed(cancel != null,"Motels confirmation has Cancel");
            cancel.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
            Settle();
            QolNeed(shell.TopLayer == null && fetches == 0 && !QolFlag(QolStateItem(Qol.MotelsId),"enabled"),"cancelling Motels confirmation leaves state off and downloads nothing");

            shell.ChooseDrawn(shell.pane.Rows["qol.leonida_motels"],1);
            Settle();
            var download = LogicalAll<Button>(shell.TopLayer.Face).FirstOrDefault(b => NameOf(b) == shell.T("qolDownload"));
            QolNeed(download != null,"Motels confirmation offers Download");
            download.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
            Pump(delegate { return !QolJobs.Busy(Qol.MotelsId) && QolFlag(QolStateItem(Qol.MotelsId),"enabled"); },8000);
            Settle();
            QolNeed(fetches == 1 && fetchedUrl == QolCatalog.MotelsOfficialUrl,"Motels fetch used the exact official URL once (" + fetches + ", " + fetchedUrl + ")");
            var state = QolStateItem(Qol.MotelsId);
            QolNeed(QolFlag(state,"enabled") && QolFlag(state,"installed") && QolFlag(state,"healthy"),"Motels state enabled+installed+healthy after install");
            QolNeed(File.Exists(Path.Combine(Qol.NativeFolder,Qol.MotelsDll)) && File.ReadAllBytes(Path.Combine(Qol.NativeFolder,Qol.MotelsDll)).SequenceEqual(fx.MotelsDll),"Motels.dll installed in qol\\native");
            QolNeedCleanStore(store);
            QolNeed(shell.prefs.mods.SequenceEqual(beforeMods) && shell.prefs.scriptHooks.SequenceEqual(beforeHooks),"QoL install leaves prefs mods/hooks untouched");
            QolNeed(shell.ModFiles().All(m => !String.Equals(m.Name,"Motels.dll",StringComparison.OrdinalIgnoreCase)),"Motels.dll is not in the Mods tab list");
            shell.RowsShown("system");
            QolNeed(shell.pane.Rows["qol.leonida_motels"].Now.At == 1,"Motels row shows on after install");

            shell.ChooseDrawn(shell.pane.Rows["qol.leonida_motels"],0);
            Settle();
            QolNeed(!QolFlag(QolStateItem(Qol.MotelsId),"enabled") && File.Exists(Path.Combine(Qol.NativeFolder,Qol.MotelsDll)),"turning Motels off keeps installed files");
            shell.RowsShown("system");
            QolNeed(shell.pane.Rows["qol.leonida_motels"].Now.At == 0,"Motels row shows off");
            shell.ChooseDrawn(shell.pane.Rows["qol.leonida_motels"],1);
            Settle();
            QolNeed(shell.TopLayer == null && fetches == 1 && QolFlag(QolStateItem(Qol.MotelsId),"enabled"),"turning installed healthy Motels on needs no download or dialog");

            offline = true;
            shell.RowsShown("system");
            shell.ChooseDrawn(shell.pane.Rows["qol.homestead"],1);
            Settle();
            QolNeed(shell.TopLayer != null,"Homestead first enable asks confirmation");
            var homDownload = LogicalAll<Button>(shell.TopLayer.Face).FirstOrDefault(b => NameOf(b) == shell.T("qolDownload"));
            QolNeed(homDownload != null,"Homestead confirmation offers Download");
            homDownload.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
            Pump(delegate { return !QolJobs.Busy(Qol.HomesteadId); },8000);
            Settle();
            var failed = QolJobs.Get(Qol.HomesteadId);
            QolNeed(failed != null && !failed.Busy && failed.ErrorKey == "qolErrorOffline","Homestead offline failure recorded in the job");
            QolNeed(!QolFlag(QolStateItem(Qol.HomesteadId),"enabled") && !QolFlag(QolStateItem(Qol.HomesteadId),"installed"),"Homestead offline failure leaves state off/uninstalled");
            QolNeed(!File.Exists(Path.Combine(Qol.NativeFolder,Qol.HomesteadDll)),"Homestead offline failure installs no DLL");
            QolNeedCleanStore(store);
            shell.RowsShown("system");
            var homRow = shell.RowNow("qol.homestead");
            QolNeed(homRow != null && homRow.Warn != null && homRow.Warn.Contains(shell.T("qolErrorOffline")),"Homestead row shows the offline error: " + (homRow == null ? "none" : homRow.Warn));
            offline = false;

            int fetchesBefore = fetches;
            shell.prefs.mods.Add(Qol.HomesteadDll);
            shell.RowsShown("system");
            shell.ChooseDrawn(shell.pane.Rows["qol.homestead"],1);
            Settle();
            QolNeed(shell.TopLayer == null && fetches == fetchesBefore && QolJobs.Get(Qol.HomesteadId).ErrorKey == "qolErrorConflict","Homestead conflict refuses download and shows conflict");
            var conflictRow = shell.RowNow("qol.homestead");
            QolNeed(conflictRow != null && conflictRow.Warn != null && conflictRow.Warn.Contains(shell.T("qolErrorConflict",Qol.HomesteadDll)),"Homestead row shows basename conflict");
            QolNeed(!QolFlag(QolStateItem(Qol.HomesteadId),"enabled"),"conflicting Homestead stays off");
            shell.prefs.mods.Remove(Qol.HomesteadDll);

            shell.prefs.mods.Add(Qol.MotelsDll);
            shell.RowsShown("system");
            var motelsConflict = shell.RowNow("qol.leonida_motels");
            QolNeed(motelsConflict != null && motelsConflict.Warn != null && motelsConflict.Warn.Contains(shell.T("qolErrorConflict",Qol.MotelsDll)),"enabled Motels shows user mod conflict warning");
            shell.ChooseDrawn(shell.pane.Rows["qol.leonida_motels"],0);
            Settle();
            QolNeed(!QolFlag(QolStateItem(Qol.MotelsId),"enabled") && File.Exists(Path.Combine(Qol.NativeFolder,Qol.MotelsDll)),"turning conflicted Motels off succeeds and keeps file");
            shell.RowsShown("system");
            shell.ChooseDrawn(shell.pane.Rows["qol.leonida_motels"],1);
            Settle();
            QolNeed(QolJobs.Get(Qol.MotelsId) != null && QolJobs.Get(Qol.MotelsId).ErrorKey == "qolErrorConflict" && !QolFlag(QolStateItem(Qol.MotelsId),"enabled"),"Motels re-enable refused while basename conflict exists");
            shell.prefs.mods.Remove(Qol.MotelsDll);

            gate = new ManualResetEvent(false);
            int homBefore = fetches;
            shell.RowsShown("system");
            shell.ChooseDrawn(shell.pane.Rows["qol.homestead"],1);
            Settle();
            QolNeed(shell.TopLayer != null,"Homestead retry asks confirmation");
            var homRetry = LogicalAll<Button>(shell.TopLayer.Face).FirstOrDefault(b => NameOf(b) == shell.T("qolDownload"));
            QolNeed(homRetry != null,"Homestead retry offers Download");
            homRetry.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
            try {
                Pump(delegate {
                    var probe = QolJobs.Get(Qol.HomesteadId);
                    return probe != null && probe.Busy && probe.Percent >= 35;
                },15000);
                Settle();
                QolNeed(QolJobs.Get(Qol.HomesteadId) != null && QolJobs.Busy(Qol.HomesteadId),"Homestead download job is running while waiting on the fixture gate");
                int mid = QolJobs.Get(Qol.HomesteadId).Percent;
                var busyRow = shell.pane.Rows["qol.homestead"].Now;
                QolNeed(busyRow != null && busyRow.Lock != null && busyRow.Label.Contains(shell.T("qolDownloading",mid)),
                    "row shows progress while downloading (" + mid + ": " + (busyRow == null ? "none" : busyRow.Label + " | " + busyRow.Lock) + ")");
            } finally { gate.Set(); }
            Pump(delegate { return !QolJobs.Busy(Qol.HomesteadId) && QolFlag(QolStateItem(Qol.HomesteadId),"enabled"); },10000);
            Settle();
            gate = null;
            QolNeed(fetches == homBefore + 1,"Homestead downloaded once after conflict cleared");
            var hs = QolStateItem(Qol.HomesteadId);
            QolNeed(QolFlag(hs,"enabled") && QolFlag(hs,"installed") && QolFlag(hs,"healthy") && QolStateString(hs,"version") == "0.4.1","Homestead state enabled+installed+healthy+0.4.1 after UI download");
            QolNeed(File.Exists(Path.Combine(Qol.NativeFolder,Qol.HomesteadDll)) && File.Exists(Path.Combine(Qol.NativeFolder,"Homestead","CREDITS.md"))
                && File.Exists(Path.Combine(Qol.NativeFolder,"Homestead","THIRD-PARTY.txt")) && File.Exists(Path.Combine(Qol.NativeFolder,"Homestead","README.md"))
                && File.Exists(Path.Combine(Qol.NativeFolder,"Homestead","christmas.txt")),"Homestead 0.4.1 files installed by UI download");
            QolNeedCleanStore(store);
            shell.RowsShown("system");
            QolNeed(shell.pane.Rows["qol.homestead"].Now.At == 1,"Homestead row shows on after UI install");
        } finally {
            if (gate != null) gate.Set();
            shell.Close();
            QolDownload.Fetcher = null;
            QolJobs.Reset();
        }
    }

    static QolRuntimeFile QolRuntimeFilePin(string name,byte[] bytes) {
        return new QolRuntimeFile { Path = name, Size = bytes.Length, Sha256 = QolSha(bytes) };
    }
    static QolRuntimeFile QolRuntimeDirPin(string name,int files,long bytes) {
        return new QolRuntimeFile { Path = name, IsDir = true, FileCount = files, TotalBytes = bytes };
    }
    static QolCatalogItem QolTestItem(string id,string url,byte[] archive,params QolRuntimeFile[] runtime) {
        var item = new QolCatalogItem { Id = id, RowId = QolRows.RowId(id), DownloadOnly = true, AssetUrl = url, AssetSize = archive.Length, AssetSha256 = QolSha(archive),
            RuntimePinValid = true, RuntimeDll = id == Qol.MotelsId ? Qol.MotelsDll : Qol.HomesteadDll, RuntimeDataDir = id == Qol.HomesteadId ? Qol.HomesteadData : null };
        item.RuntimeFiles.AddRange(runtime);
        foreach (var file in runtime) {
            if (file.IsDir) { item.RuntimeDataDir = file.Path; item.RuntimeDataCount = file.FileCount; item.RuntimeDataBytes = file.TotalBytes; }
            else { item.RuntimeDll = file.Path; item.RuntimeDllSize = file.Size; item.RuntimeDllSha256 = file.Sha256; }
        }
        return item;
    }
    static QolInstallOutcome QolInstallWithPins(QolCatalogItem item,Action<int> progress) {
        var previous = QolCatalog.TestPins;
        var copy = previous == null ? new Dictionary<string,QolBuiltInPin>() : new Dictionary<string,QolBuiltInPin>(previous);
        copy[item.Id] = new QolBuiltInPin { Id = item.Id, AssetSize = item.AssetSize, AssetSha256 = item.AssetSha256, RuntimeDll = item.RuntimeDll,
            RuntimeDllSize = item.RuntimeDllSize, RuntimeDllSha256 = item.RuntimeDllSha256, RuntimeDataDir = item.RuntimeDataDir,
            RuntimeDataCount = item.RuntimeDataCount, RuntimeDataBytes = item.RuntimeDataBytes };
        QolCatalog.TestPins = copy;
        try { return QolDownload.Install(item,progress); }
        finally { QolCatalog.TestPins = previous; }
    }
    static Dictionary<string,object> QolDownloadDict(Dictionary<string,object> entry) { return (Dictionary<string,object>)entry["download"]; }
    static Dictionary<string,object> QolRuntimeDict(Dictionary<string,object> entry,int at) { return (Dictionary<string,object>)((ArrayList)QolDownloadDict(entry)["runtime_files"])[at]; }
    static void QolTamperManifest(string fixture,string target,string id,Action<Dictionary<string,object>> mutate) {
        var doc = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(fixture));
        var entries = (ArrayList)((Dictionary<string,object>)doc["download_only"])["entries"];
        Dictionary<string,object> entry = null;
        foreach (Dictionary<string,object> e in entries) if (Convert.ToString(e["id"]) == id) entry = e;
        if (entry == null) throw new InvalidOperationException("qolStore: fixture manifest entry missing: " + id);
        mutate(entry);
        File.WriteAllText(target,Files.Json.Serialize(doc));
    }

    static void QolTestDownloads(string root,string home,QolTestFixture fx) {
        string store = Path.Combine(root,"qol-downloads-store");
        if (Directory.Exists(store)) Directory.Delete(store,true);
        Qol.StoreOverride = store; QolCatalog.ResetCache(); QolJobs.Reset(); QolDownload.Fetcher = null;
        string downloaded = null;
        QolDownload.Fetcher = delegate(string url,string dest,long expectedSize,string expectedSha,Action<long> progress) {
            downloaded = url;
            byte[] bytes = url == QolCatalog.MotelsOfficialUrl ? fx.MotelsZip : fx.HomesteadZip;
            File.WriteAllBytes(dest,bytes);
            if (progress != null) progress(bytes.Length);
        };
        try {
            QolStore.Refresh(true,home);
            var catalog = QolCatalog.Load();
            var motels = catalog.ById[Qol.MotelsId]; var homestead = catalog.ById[Qol.HomesteadId];
            var progress = new List<int>();
            var result = QolDownload.Install(motels,delegate(int p) { progress.Add(p); });
            QolNeed(result.Ok,"Motels fixture install succeeds: " + result.Detail);
            QolNeed(downloaded == QolCatalog.MotelsOfficialUrl,"Motels downloaded from its official release URL");
            QolNeed(progress.Count > 0 && progress[progress.Count - 1] == 100 && progress.All(p => p >= 0 && p <= 100),"Motels progress reported up to 100");
            QolNeed(File.ReadAllBytes(Path.Combine(Qol.NativeFolder,Qol.MotelsDll)).SequenceEqual(fx.MotelsDll),"Motels.dll extracted to the native store");
            QolNeed(File.ReadAllBytes(Path.Combine(Qol.NativeFolder,"LICENSE")).SequenceEqual(QolBytes("Motels license")),"Motels LICENSE preserved locally");
            QolNeed(!Directory.Exists(Path.Combine(Qol.LiveFolder,"Motels.dll")) && !File.Exists(Path.Combine(Qol.LiveFolder,Qol.MotelsDll)),"Motels.dll never lands in qol\\live");
            QolNeedCleanStore(store);
            string motelsIni = Path.Combine(Qol.NativeFolder,"Motels.ini");
            File.WriteAllText(motelsIni,"user settings");
            result = QolDownload.Install(motels,null);
            QolNeed(result.Ok && File.ReadAllText(motelsIni) == "user settings","reinstall/update preserves Motels.ini");
            QolStore.ApplyInstallOutcome(Qol.MotelsId,true,home);
            var mState = QolStateItem(Qol.MotelsId);
            QolNeed(QolFlag(mState,"enabled") && QolFlag(mState,"installed") && QolFlag(mState,"healthy"),"Motels state enabled+installed+healthy after outcome");
            var prefs = new Preferences { onboarded = true, language = "en" };
            prefs.mods.Add("loose.dll"); prefs.scriptHooks.Add(@"C:\Tools\hook\scripthook.dll");
            var env = new StringDictionary();
            env[Mods.Variable] = "loose.dll"; env["COROQ_LOAD_DLLS"] = @"C:\Tools\hook\scripthook.dll";
            var selected = Qol.Apply(env,prefs,true,home);
            QolNeed(selected.NativeMods.SequenceEqual(new[]{ Qol.MotelsDll }) && env[Qol.NativeVariable] == Qol.MotelsDll,"core emits COROQ_QOL_MODS for enabled healthy Motels");
            QolNeed(prefs.mods.SequenceEqual(new[]{ "loose.dll" }) && prefs.scriptHooks.SequenceEqual(new[]{ @"C:\Tools\hook\scripthook.dll" }),"QoL native load never touches prefs lists");

            progress.Clear();
            result = QolDownload.Install(homestead,delegate(int p) { progress.Add(p); });
            QolNeed(result.Ok,"Homestead fixture install succeeds: " + result.Detail);
            QolNeed(downloaded == QolCatalog.HomesteadOfficialUrl,"Homestead downloaded from its official release URL");
            QolNeed(File.ReadAllBytes(Path.Combine(Qol.NativeFolder,Qol.HomesteadDll)).SequenceEqual(fx.HomesteadDll)
                && File.Exists(Path.Combine(Qol.NativeFolder,"Homestead","CREDITS.md")) && File.Exists(Path.Combine(Qol.NativeFolder,"Homestead","README.md"))
                && File.Exists(Path.Combine(Qol.NativeFolder,"Homestead","THIRD-PARTY.txt")) && File.Exists(Path.Combine(Qol.NativeFolder,"Homestead","christmas.txt"))
                && File.Exists(Path.Combine(Qol.NativeFolder,"Homestead","data","pack.bin")),
                "homestead.dll and the 0.4.1 Homestead folder (notices + christmas.txt + data) extracted beside it");
            QolNeedCleanStore(store);
            string userFile = Path.Combine(Qol.NativeFolder,"Homestead","user-save.dat");
            File.WriteAllText(userFile,"keep my saves");
            result = QolDownload.Install(homestead,null);
            QolNeed(result.Ok && File.ReadAllText(userFile) == "keep my saves","reinstall/update preserves user files inside Homestead");
            QolStore.ApplyInstallOutcome(Qol.HomesteadId,true,home);
            var hState = QolStateItem(Qol.HomesteadId);
            QolNeed(QolFlag(hState,"enabled") && QolFlag(hState,"installed") && QolFlag(hState,"healthy") && QolStateString(hState,"version") == "0.4.1","Homestead 0.4.1 state enabled+installed+healthy after outcome");
            env = new StringDictionary(); env[Mods.Variable] = "loose.dll"; env["COROQ_LOAD_DLLS"] = @"C:\Tools\hook\scripthook.dll";
            selected = Qol.Apply(env,prefs,true,home);
            QolNeed(selected.NativeMods.SequenceEqual(new[]{ Qol.MotelsDll,Qol.HomesteadDll }) && env[Qol.NativeVariable] == Qol.MotelsDll + ";" + Qol.HomesteadDll,
                "core emits both enabled native basenames");
            QolStore.SetEnabled(Qol.MotelsId,false,home);
            env = new StringDictionary(); env[Mods.Variable] = "loose.dll"; env["COROQ_LOAD_DLLS"] = @"C:\Tools\hook\scripthook.dll";
            selected = Qol.Apply(env,prefs,true,home);
            QolNeed(selected.NativeMods.SequenceEqual(new[]{ Qol.HomesteadDll }) && File.Exists(Path.Combine(Qol.NativeFolder,Qol.MotelsDll)),"turning Motels off stops loading while keeping its files");
            QolStore.SetEnabled(Qol.HomesteadId,false,home);
            env = new StringDictionary(); env[Mods.Variable] = "loose.dll"; env["COROQ_LOAD_DLLS"] = @"C:\Tools\hook\scripthook.dll";
            selected = Qol.Apply(env,prefs,true,home);
            QolNeed(selected.NativeMods.Count == 0 && !env.ContainsKey(Qol.NativeVariable),"turning both native rows off emits no COROQ_QOL_MODS");
            QolStore.SetEnabled(Qol.HomesteadId,true,home);
            File.WriteAllBytes(Path.Combine(Qol.NativeFolder,Qol.HomesteadDll),QolBytes("changed"));
            var snap = QolStore.Refresh(true,home);
            QolNeed(!snap.Get(Qol.HomesteadId).Healthy && !QolFlag(QolStateItem(Qol.HomesteadId),"healthy"),"changed homestead.dll marked unhealthy in state");
            env = new StringDictionary(); env[Mods.Variable] = "loose.dll"; env["COROQ_LOAD_DLLS"] = @"C:\Tools\hook\scripthook.dll";
            selected = Qol.Apply(env,prefs,true,home);
            QolNeed(selected.NativeMods.Count == 0,"changed homestead.dll is not loaded by core");
            result = QolDownload.Install(homestead,null);
            QolNeed(result.Ok && QolStore.Refresh(true,home).Get(Qol.HomesteadId).Healthy,"reinstall repairs changed homestead.dll");
        } finally {
            QolDownload.Fetcher = null; QolJobs.Reset();
            QolDownload.MaxExtractFiles = 20000; QolDownload.MaxExtractEntries = 40000;
            QolDownload.MaxExtractFileBytes = 128L * 1024 * 1024; QolDownload.MaxExtractTotalBytes = 256L * 1024 * 1024;
        }
    }

    static void QolTestDownloadSafety(string root,string home,QolTestFixture fx) {
        string store = Path.Combine(root,"qol-safety-store");
        if (Directory.Exists(store)) Directory.Delete(store,true);
        Qol.StoreOverride = store; QolCatalog.ResetCache(); QolJobs.Reset();
        byte[] deliver = fx.MotelsZip; bool offline = false; int calls = 0; string lastUrl = null;
        QolDownload.Fetcher = delegate(string url,string dest,long expectedSize,string expectedSha,Action<long> progress) {
            calls++; lastUrl = url;
            if (offline) throw new WebException("offline fixture",WebExceptionStatus.ConnectFailure);
            File.WriteAllBytes(dest,deliver ?? new byte[0]);
            if (progress != null) progress((deliver ?? new byte[0]).Length);
        };
        try {
            var goodRuntime = new List<QolRuntimeFile> { QolRuntimeFilePin(Qol.MotelsDll,fx.MotelsDll) };
            var good = QolTestItem(Qol.MotelsId,QolCatalog.MotelsOfficialUrl,fx.MotelsZip,goodRuntime.ToArray());

            offline = true;
            var outcome = QolDownload.Install(good,null);
            QolNeed(!outcome.Ok && outcome.ErrorKey == "qolErrorOffline","offline download fails closed");
            QolNeed(!Directory.Exists(Qol.NativeFolder) && QolCleanStore(store),"offline leaves native untouched and cleans staging");
            offline = false;

            deliver = fx.MotelsZip.Take(fx.MotelsZip.Length - 1).ToArray();
            outcome = QolDownload.Install(good,null);
            QolNeed(!outcome.Ok && outcome.ErrorKey == "qolErrorMismatch" && !Directory.Exists(Qol.NativeFolder) && QolCleanStore(store),"wrong archive size rejected and cleaned");
            deliver = fx.MotelsZip;

            deliver = fx.MotelsZip.ToArray();
            deliver[deliver.Length / 2] ^= 0xFF;
            outcome = QolDownload.Install(good,null);
            QolNeed(!outcome.Ok && outcome.ErrorKey == "qolErrorMismatch" && !Directory.Exists(Qol.NativeFolder) && QolCleanStore(store),"wrong archive SHA-256 rejected after fetch and cleaned");
            deliver = fx.MotelsZip;

            int beforeCalls = calls;
            var wrongUrl = QolTestItem(Qol.MotelsId,"https://github.com/sjackp/leonida-motels/releases/latest/download/Leonida-Motels-v0.8.0.zip",fx.MotelsZip,goodRuntime.ToArray());
            outcome = QolDownload.Install(wrongUrl,null);
            QolNeed(!outcome.Ok && outcome.ErrorKey == "qolErrorManifest" && calls == beforeCalls,"'latest' / non-pinned URL refused before any network access");
            var dataBytes = fx.HomesteadCredits.Length + fx.HomesteadReadme.Length + fx.HomesteadThirdParty.Length + fx.HomesteadChristmas.Length + fx.HomesteadData.Length;
            var staleOfficial = QolTestItem(Qol.HomesteadId,"https://git.gtahub.st/seven/homestead/releases/download/v0.4.0/Homestead-0.4.0.zip",fx.HomesteadZip,
                QolRuntimeFilePin(Qol.HomesteadDll,fx.HomesteadDll),QolRuntimeDirPin(Qol.HomesteadData,5,dataBytes));
            outcome = QolDownload.Install(staleOfficial,null);
            QolNeed(!outcome.Ok && outcome.ErrorKey == "qolErrorManifest" && calls == beforeCalls,"old 0.4.0 official asset URL refused before any network access");
            var wrongHost = QolTestItem(Qol.HomesteadId,"https://example.com/seven/homestead/releases/download/v0.4.1/Homestead-0.4.1.zip",fx.HomesteadZip,
                QolRuntimeFilePin(Qol.HomesteadDll,fx.HomesteadDll),QolRuntimeDirPin(Qol.HomesteadData,5,dataBytes));
            outcome = QolDownload.Install(wrongHost,null);
            QolNeed(!outcome.Ok && outcome.ErrorKey == "qolErrorManifest" && calls == beforeCalls,"non-official host refused before any network access");

            var slip = new Dictionary<string,byte[]> { { Qol.MotelsDll,fx.MotelsDll }, { "../evil.txt",QolBytes("evil") } };
            byte[] slipZip = QolZip(slip);
            var slipItem = QolTestItem(Qol.MotelsId,QolCatalog.MotelsOfficialUrl,slipZip,goodRuntime.ToArray());
            deliver = slipZip;
            outcome = QolInstallWithPins(slipItem,null);
            QolNeed(!outcome.Ok && outcome.ErrorKey == "qolErrorArchive" && !File.Exists(Path.Combine(store,"evil.txt")) && !File.Exists(Path.Combine(Qol.NativeFolder,Qol.MotelsDll)) && QolCleanStore(store),"zip-slip entry rejected, nothing installed or cleaned");
            var absolute = new Dictionary<string,byte[]> { { Qol.MotelsDll,fx.MotelsDll }, { "/evil.txt",QolBytes("evil") } };
            byte[] absoluteZip = QolZip(absolute);
            var absItem = QolTestItem(Qol.MotelsId,QolCatalog.MotelsOfficialUrl,absoluteZip,goodRuntime.ToArray());
            deliver = absoluteZip;
            outcome = QolInstallWithPins(absItem,null);
            QolNeed(!outcome.Ok && outcome.ErrorKey == "qolErrorArchive" && !Directory.Exists(Qol.NativeFolder) && QolCleanStore(store),"absolute archive path rejected");
            var symlinkZip = QolZip(new Dictionary<string,byte[]> { { Qol.MotelsDll,fx.MotelsDll } },delegate(ZipArchive zip) {
                var entry = zip.CreateEntry("link/evil"); entry.ExternalAttributes = unchecked((int)(0xA1FF << 16));
                using (var output = entry.Open()) output.Write(new byte[1],0,1);
            });
            var symItem = QolTestItem(Qol.MotelsId,QolCatalog.MotelsOfficialUrl,symlinkZip,goodRuntime.ToArray());
            deliver = symlinkZip;
            outcome = QolInstallWithPins(symItem,null);
            QolNeed(!outcome.Ok && outcome.ErrorKey == "qolErrorArchive" && !Directory.Exists(Qol.NativeFolder) && QolCleanStore(store),"symlink entry rejected");
            deliver = fx.MotelsZip;

            var badRuntimeZip = QolZip(new Dictionary<string,byte[]> { { Qol.MotelsDll,QolBytes("wrong dll bytes") } });
            var badRuntime = QolTestItem(Qol.MotelsId,QolCatalog.MotelsOfficialUrl,badRuntimeZip,goodRuntime.ToArray());
            deliver = badRuntimeZip;
            outcome = QolInstallWithPins(badRuntime,null);
            QolNeed(!outcome.Ok && outcome.ErrorKey == "qolErrorMismatch" && !Directory.Exists(Qol.NativeFolder) && QolCleanStore(store),"runtime DLL hash mismatch rejected before install");

            var missingFolderZip = QolZip(new Dictionary<string,byte[]> { { Qol.HomesteadDll,fx.HomesteadDll } });
            var missingFolder = QolTestItem(Qol.HomesteadId,QolCatalog.HomesteadOfficialUrl,missingFolderZip,
                QolRuntimeFilePin(Qol.HomesteadDll,fx.HomesteadDll),QolRuntimeDirPin(Qol.HomesteadData,1,1));
            deliver = missingFolderZip;
            outcome = QolInstallWithPins(missingFolder,null);
            QolNeed(!outcome.Ok && outcome.ErrorKey == "qolErrorMismatch" && !Directory.Exists(Qol.NativeFolder) && QolCleanStore(store),"missing Homestead data folder rejected");

            var folderZip = QolZip(new Dictionary<string,byte[]> { { Qol.HomesteadDll,fx.HomesteadDll }, { "Homestead/only.txt",QolBytes("one") } });
            var folderPin = QolTestItem(Qol.HomesteadId,QolCatalog.HomesteadOfficialUrl,folderZip,
                QolRuntimeFilePin(Qol.HomesteadDll,fx.HomesteadDll),QolRuntimeDirPin(Qol.HomesteadData,2,3));
            deliver = folderZip;
            outcome = QolInstallWithPins(folderPin,null);
            QolNeed(!outcome.Ok && outcome.ErrorKey == "qolErrorMismatch" && QolCleanStore(store),"Homestead folder file count mismatch rejected");
            deliver = fx.MotelsZip;

            // Caps: file count, single-file size and total size.
            var twoFiles = QolZip(new Dictionary<string,byte[]> { { Qol.MotelsDll,fx.MotelsDll }, { "README.md",QolBytes("readme") } });
            var twoItem = QolTestItem(Qol.MotelsId,QolCatalog.MotelsOfficialUrl,twoFiles,goodRuntime.ToArray());
            deliver = twoFiles;
            QolDownload.MaxExtractFiles = 1;
            outcome = QolInstallWithPins(twoItem,null);
            QolNeed(!outcome.Ok && outcome.ErrorKey == "qolErrorArchive" && QolCleanStore(store),"file count cap rejects archive");
            QolDownload.MaxExtractFiles = 20000;
            deliver = fx.MotelsZip;
            QolDownload.MaxExtractFileBytes = 2;
            outcome = QolDownload.Install(good,null);
            QolNeed(!outcome.Ok && outcome.ErrorKey == "qolErrorArchive" && QolCleanStore(store),"single entry size cap rejects archive");
            QolDownload.MaxExtractFileBytes = 128L * 1024 * 1024;
            QolDownload.MaxExtractTotalBytes = 2;
            outcome = QolDownload.Install(good,null);
            QolNeed(!outcome.Ok && outcome.ErrorKey == "qolErrorArchive" && QolCleanStore(store),"total extracted size cap rejects archive");
            QolDownload.MaxExtractTotalBytes = 256L * 1024 * 1024;

            // A failed update leaves a valid existing install untouched.
            deliver = fx.MotelsZip;
            outcome = QolDownload.Install(good,null);
            QolNeed(outcome.Ok,"baseline Motels install before failed update");
            byte[] original = File.ReadAllBytes(Path.Combine(Qol.NativeFolder,Qol.MotelsDll));
            offline = true;
            outcome = QolDownload.Install(good,null);
            QolNeed(!outcome.Ok && File.ReadAllBytes(Path.Combine(Qol.NativeFolder,Qol.MotelsDll)).SequenceEqual(original),"offline update leaves previous install intact");
            offline = false;

            // Reparse-point protection: a directory junction in native cannot redirect the install.
            string outside = Path.Combine(root,"qol-safety-outside");
            if (Directory.Exists(outside)) Directory.Delete(outside,true);
            Directory.CreateDirectory(outside);
            string link = Path.Combine(Qol.NativeFolder,"Homestead");
            bool junction = false;
            try {
                try {
                    var info = new System.Diagnostics.ProcessStartInfo("cmd.exe","/c mklink /J \"" + link + "\" \"" + outside + "\"") { CreateNoWindow = true, UseShellExecute = false, RedirectStandardOutput = true, RedirectStandardError = true };
                    using (var process = System.Diagnostics.Process.Start(info)) { process.WaitForExit(5000); junction = process.ExitCode == 0 && Directory.Exists(link) && (File.GetAttributes(link) & FileAttributes.ReparsePoint) != 0; }
                } catch (Exception) { junction = false; }
                if (junction) {
                    var reparseZip = QolZip(new Dictionary<string,byte[]> { { Qol.HomesteadDll,fx.HomesteadDll }, { "Homestead/redirect.txt",QolBytes("no") } });
                    var reparse = QolTestItem(Qol.HomesteadId,QolCatalog.HomesteadOfficialUrl,reparseZip,
                        QolRuntimeFilePin(Qol.HomesteadDll,fx.HomesteadDll),QolRuntimeDirPin(Qol.HomesteadData,1,2));
                    deliver = reparseZip;
                    outcome = QolInstallWithPins(reparse,null);
                    QolNeed(!outcome.Ok && outcome.ErrorKey == "qolErrorArchive" && !File.Exists(Path.Combine(outside,"redirect.txt")),"reparse point in native store refused");
                    deliver = fx.MotelsZip;
                }
            } finally {
                if (junction && Directory.Exists(link)) { try { Directory.Delete(link,false); } catch (Exception) { } }
            }

            // Trust boundary: manifest pins must equal the built-in constants before any fetch.
            string tamperedPath = Path.Combine(root,"qol-tampered-manifest.json");
            var tamperCases = new List<Tuple<string,string,Action<Dictionary<string,object>>>> {
                Tuple.Create(Qol.MotelsId,"Motels archive size",(Action<Dictionary<string,object>>)delegate(Dictionary<string,object> e) {
                    var d = QolDownloadDict(e); d["expected_size"] = Convert.ToInt64(d["expected_size"]) + 1;
                }),
                Tuple.Create(Qol.MotelsId,"Motels archive SHA-256",(Action<Dictionary<string,object>>)delegate(Dictionary<string,object> e) {
                    QolDownloadDict(e)["expected_sha256"] = new string('0',64);
                }),
                Tuple.Create(Qol.MotelsId,"Motels runtime DLL size",(Action<Dictionary<string,object>>)delegate(Dictionary<string,object> e) {
                    var rf = QolRuntimeDict(e,0); rf["size"] = Convert.ToInt64(rf["size"]) + 1;
                }),
                Tuple.Create(Qol.MotelsId,"Motels runtime DLL SHA-256",(Action<Dictionary<string,object>>)delegate(Dictionary<string,object> e) {
                    QolRuntimeDict(e,0)["sha256"] = new string('0',64);
                }),
                Tuple.Create(Qol.HomesteadId,"Homestead archive size",(Action<Dictionary<string,object>>)delegate(Dictionary<string,object> e) {
                    var d = QolDownloadDict(e); d["expected_size"] = Convert.ToInt64(d["expected_size"]) + 1;
                }),
                Tuple.Create(Qol.HomesteadId,"Homestead archive SHA-256",(Action<Dictionary<string,object>>)delegate(Dictionary<string,object> e) {
                    QolDownloadDict(e)["expected_sha256"] = new string('0',64);
                }),
                Tuple.Create(Qol.HomesteadId,"Homestead runtime DLL size",(Action<Dictionary<string,object>>)delegate(Dictionary<string,object> e) {
                    var rf = QolRuntimeDict(e,0); rf["size"] = Convert.ToInt64(rf["size"]) + 1;
                }),
                Tuple.Create(Qol.HomesteadId,"Homestead runtime DLL SHA-256",(Action<Dictionary<string,object>>)delegate(Dictionary<string,object> e) {
                    QolRuntimeDict(e,0)["sha256"] = new string('0',64);
                }),
                Tuple.Create(Qol.HomesteadId,"Homestead data file count",(Action<Dictionary<string,object>>)delegate(Dictionary<string,object> e) {
                    QolRuntimeDict(e,1)["file_count"] = 2;
                })
            };
            foreach (var tc in tamperCases) {
                QolTamperManifest(fx.Manifest,tamperedPath,tc.Item1,tc.Item3);
                Qol.ManifestOverride = tamperedPath; QolCatalog.ResetCache();
                var bad = QolCatalog.Load();
                QolNeed(bad.ManifestOk && bad.ById.ContainsKey(tc.Item1),"tampered manifest parses: " + tc.Item2);
                int callsBeforeTamper = calls;
                outcome = QolDownload.Install(bad.ById[tc.Item1],null);
                QolNeed(!outcome.Ok && outcome.ErrorKey == "qolErrorManifest" && calls == callsBeforeTamper,
                    "tampered manifest (" + tc.Item2 + ") rejected before fetch (" + outcome.ErrorKey + ", calls " + calls + " vs " + callsBeforeTamper + ")");
                QolNeed(QolCleanStore(store),"tampered manifest (" + tc.Item2 + ") left no staging or marker");
            }
            Qol.ManifestOverride = fx.Manifest; QolCatalog.ResetCache();

            // Mid-publish lock failure: overwritten files roll back and the marker clears.
            deliver = fx.MotelsZip;
            string oldLicense = "old license before update";
            File.WriteAllText(Path.Combine(Qol.NativeFolder,"LICENSE"),oldLicense);
            QolDownload.PublishProbe = delegate(string target,int index) { if (index == 3) throw new IOException("AV lock fixture"); };
            var motelsReal = QolCatalog.Load().ById[Qol.MotelsId];
            outcome = QolDownload.Install(motelsReal,null);
            QolDownload.PublishProbe = null;
            QolNeed(!outcome.Ok && outcome.ErrorKey == "qolErrorWrite" && outcome.Detail != null && outcome.Detail.Contains("rolled back"),
                "mid-publish failure reports rolled back (" + outcome.ErrorKey + ", " + (outcome.Detail ?? "") + ")");
            QolNeed(File.ReadAllText(Path.Combine(Qol.NativeFolder,"LICENSE")) == oldLicense && File.ReadAllBytes(Path.Combine(Qol.NativeFolder,Qol.MotelsDll)).SequenceEqual(fx.MotelsDll),
                "publish rollback restored overwritten files");
            QolNeed(!File.Exists(QolStore.PartialMarker(Qol.MotelsId)) && QolCleanStore(store),"successful rollback clears marker and staging");
            QolNeed(QolStore.Refresh(true,home).Get(Qol.MotelsId).Healthy,"Motels healthy again after rolled-back update");

            // Failed rollback leaves the partial-install marker; health refuses the mixed install until reinstall.
            string markerHom = QolStore.PartialMarker(Qol.HomesteadId);
            string homDir = Path.Combine(Qol.NativeFolder,Qol.HomesteadData);
            if (Directory.Exists(homDir)) Directory.Delete(homDir,true);
            QolStore.SetEnabled(Qol.HomesteadId,true,home);
            deliver = fx.HomesteadZip;
            QolDownload.PublishProbe = delegate(string target,int index) { if (index == 2) throw new IOException("AV lock fixture"); };
            QolDownload.RollbackProbe = delegate { throw new IOException("rollback locked"); };
            var homesteadReal = QolCatalog.Load().ById[Qol.HomesteadId];
            outcome = QolDownload.Install(homesteadReal,null);
            QolDownload.PublishProbe = null; QolDownload.RollbackProbe = null;
            QolNeed(!outcome.Ok && outcome.ErrorKey == "qolErrorWrite" && outcome.Detail != null && outcome.Detail.Contains("partial install marker retained"),
                "failed rollback keeps the partial marker (" + outcome.ErrorKey + ", " + (outcome.Detail ?? "") + ")");
            QolNeed(File.Exists(markerHom),"partial install marker exists after rollback failure");
            // Hard-death model: the marker exists while state.json still says healthy; a launch without a QolStore refresh must fail closed.
            var staleDoc = QolStateDoc();
            foreach (Dictionary<string,object> staleItem in (ArrayList)staleDoc["items"])
                if (String.Equals(Convert.ToString(staleItem["id"]),Qol.HomesteadId,StringComparison.OrdinalIgnoreCase)) {
                    staleItem["enabled"] = true; staleItem["installed"] = true; staleItem["healthy"] = true;
                }
            File.WriteAllText(Qol.StateFile,Files.Json.Serialize(staleDoc));
            var partialPrefs = new Preferences { onboarded = true, language = "en", mods = new List<string> { "loose.dll" }, scriptHooks = new List<string> { @"C:\Tools\hook\scripthook.dll" } };
            var staleEnv = new StringDictionary(); staleEnv[Mods.Variable] = "loose.dll"; staleEnv["COROQ_LOAD_DLLS"] = @"C:\Tools\hook\scripthook.dll";
            var staleSel = Qol.Apply(staleEnv,partialPrefs,true,home);
            QolNeed(!staleSel.NativeMods.Contains(Qol.HomesteadDll) && (!staleEnv.ContainsKey(Qol.NativeVariable) || !staleEnv[Qol.NativeVariable].Contains(Qol.HomesteadDll))
                && staleSel.Log.Any(l => l.Contains("homestead") && l.Contains("partial")),"core refuses a partial Homestead with stale healthy state and no QolStore refresh");
            var partialSnap = QolStore.Refresh(true,home);
            QolNeed(!partialSnap.Get(Qol.HomesteadId).Healthy && partialSnap.Get(Qol.HomesteadId).ErrorKey == "qolStatusDamaged" && !QolFlag(QolStateItem(Qol.HomesteadId),"healthy"),
                "health refuses a partial install while marker exists");
            var partialEnv = new StringDictionary(); partialEnv[Mods.Variable] = "loose.dll"; partialEnv["COROQ_LOAD_DLLS"] = @"C:\Tools\hook\scripthook.dll";
            Qol.Apply(partialEnv,partialPrefs,true,home);
            QolNeed(!partialEnv.ContainsKey(Qol.NativeVariable) || !partialEnv[Qol.NativeVariable].Contains(Qol.HomesteadDll),"core refuses partial Homestead");
            outcome = QolDownload.Install(homesteadReal,null);
            QolNeed(outcome.Ok && !File.Exists(markerHom) && QolCleanStore(store),"reinstall clears partial marker and staging: " + (outcome.Detail ?? ""));
            QolNeed(QolStore.Refresh(true,home).Get(Qol.HomesteadId).Healthy,"Homestead healthy after reinstall clears marker");
            var clearedEnv = new StringDictionary(); clearedEnv[Mods.Variable] = "loose.dll"; clearedEnv["COROQ_LOAD_DLLS"] = @"C:\Tools\hook\scripthook.dll";
            var clearedSel = Qol.Apply(clearedEnv,partialPrefs,true,home);
            QolNeed(clearedSel.NativeMods.Contains(Qol.HomesteadDll) && clearedEnv[Qol.NativeVariable] != null && clearedEnv[Qol.NativeVariable].Contains(Qol.HomesteadDll),
                "core loads Homestead again once the reinstall clears the partial marker");

            // Folder completeness check catches a missing Homestead file even without a marker.
            File.Delete(Path.Combine(homDir,"README.md"));
            var incompleteSnap = QolStore.Refresh(true,home);
            QolNeed(!incompleteSnap.Get(Qol.HomesteadId).Healthy && incompleteSnap.Get(Qol.HomesteadId).ErrorKey == "qolStatusDamaged",
                "health catches an incomplete Homestead folder without a marker");
            QolNeed(QolFlag(QolStateItem(Qol.HomesteadId),"enabled") && !QolFlag(QolStateItem(Qol.HomesteadId),"healthy"),"incomplete Homestead is unhealthy in state");
            outcome = QolDownload.Install(homesteadReal,null);
            QolNeed(outcome.Ok && QolStore.Refresh(true,home).Get(Qol.HomesteadId).Healthy,"reinstall repairs the incomplete Homestead folder");

            // Missing/invalid manifest: rows report manifestMissing and refuse native downloads.
            Qol.ManifestOverride = Path.Combine(root,"qol-no-such-manifest.json"); QolCatalog.ResetCache();
            var snap = QolStore.Refresh(true,home);
            QolNeed(!snap.Catalog.ManifestOk,"missing manifest is reported");
            QolNeed(!snap.Get(Qol.FairRacesId).Healthy && snap.Get(Qol.FairRacesId).ErrorKey == "qolStatusManifestMissing","live rows unverified without manifest");
            Qol.ManifestOverride = fx.Manifest; QolCatalog.ResetCache();
            var okSnap = QolStore.Refresh(true,home);
            QolNeed(okSnap.Catalog.ManifestOk && okSnap.Get(Qol.FairRacesId).Healthy,"manifest restored for following checks");
        } finally {
            QolDownload.Fetcher = null; QolJobs.Reset();
            QolDownload.MaxExtractFiles = 20000; QolDownload.MaxExtractEntries = 40000;
            QolDownload.MaxExtractFileBytes = 128L * 1024 * 1024; QolDownload.MaxExtractTotalBytes = 256L * 1024 * 1024;
        }
    }
    static void QolTestHomestead041Upgrade(string root,string home,QolTestFixture fx) {
        string store = Path.Combine(root,"qol-homestead-041-upgrade-store");
        if (Directory.Exists(store)) Directory.Delete(store,true);
        string oldStore = Qol.StoreOverride, oldSeed = Qol.SeedOverride, oldManifest = Qol.ManifestOverride;
        var oldFetcher = QolDownload.Fetcher;
        var oldPins = QolCatalog.TestPins;
        var oldPublish = QolDownload.PublishProbe; var oldRollback = QolDownload.RollbackProbe;
        string oldManifestPath = Path.Combine(root,"qol-homestead-040-manifest.json");
        try {
            byte[] oldDll = QolBytes("homestead-0.4.0-dll");
            byte[] oldCredits = QolBytes("Homestead 0.4.0 credits");
            byte[] oldReadme = QolBytes("Homestead 0.4.0 readme");
            byte[] oldData = QolBytes("Homestead 0.4.0 data");
            byte[] oldZip = QolZip(new Dictionary<string,byte[]> {
                { Qol.HomesteadDll,oldDll }, { "Homestead/CREDITS.md",oldCredits },
                { "Homestead/README.md",oldReadme }, { "Homestead/data/base.bin",oldData }
            });
            long oldDataBytes = oldCredits.Length + oldReadme.Length + oldData.Length;
            string oldUrl = "https://git.gtahub.st/seven/homestead/releases/download/v0.4.0/Homestead-0.4.0.zip";
            var oldDoc = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(fx.Manifest));
            var oldEntries = (ArrayList)((Dictionary<string,object>)oldDoc["download_only"])["entries"];
            Dictionary<string,object> oldEntry = null;
            foreach (Dictionary<string,object> e in oldEntries) if (Convert.ToString(e["id"]) == Qol.HomesteadId) oldEntry = e;
            QolNeed(oldEntry != null,"fixture Homestead entry exists");
            oldEntry["version"] = "0.4.0";
            var oldOfficial = (Dictionary<string,object>)oldEntry["official"];
            oldOfficial["asset_url"] = oldUrl; oldOfficial["asset_name"] = "Homestead-0.4.0.zip";
            oldOfficial["asset_size"] = (long)oldZip.Length; oldOfficial["asset_sha256"] = QolSha(oldZip);
            var oldDownload = (Dictionary<string,object>)oldEntry["download"];
            oldDownload["filename"] = "Homestead-0.4.0.zip";
            oldDownload["expected_size"] = (long)oldZip.Length; oldDownload["expected_sha256"] = QolSha(oldZip);
            var oldRuntime = (ArrayList)oldDownload["runtime_files"];
            var oldDllPin = (Dictionary<string,object>)oldRuntime[0]; oldDllPin["size"] = (long)oldDll.Length; oldDllPin["sha256"] = QolSha(oldDll);
            var oldDirPin = (Dictionary<string,object>)oldRuntime[1]; oldDirPin["file_count"] = 3; oldDirPin["total_bytes"] = oldDataBytes;
            oldDownload["notice_files"] = new ArrayList { "Homestead/CREDITS.md","Homestead/README.md" };
            var oldLicense = (Dictionary<string,object>)oldEntry["license"];
            oldLicense["license_url"] = "https://git.gtahub.st/seven/homestead/raw/tag/v0.4.0/LICENSE.md";
            File.WriteAllText(oldManifestPath,Files.Json.Serialize(oldDoc));

            var newPins = QolTestPins(fx);
            var oldPin = new QolBuiltInPin { Id = Qol.HomesteadId, AssetSize = oldZip.Length, AssetSha256 = QolSha(oldZip), RuntimeDll = Qol.HomesteadDll,
                RuntimeDllSize = oldDll.Length, RuntimeDllSha256 = QolSha(oldDll), RuntimeDataDir = Qol.HomesteadData, RuntimeDataCount = 3, RuntimeDataBytes = oldDataBytes };
            var hybridOldPins = new Dictionary<string,QolBuiltInPin>(newPins); hybridOldPins[Qol.HomesteadId] = oldPin;
            byte[] deliver = oldZip; int fetches = 0; string lastUrl = null;
            QolDownload.Fetcher = delegate(string url,string dest,long expectedSize,string expectedSha,Action<long> progress) {
                fetches++; lastUrl = url;
                File.WriteAllBytes(dest,deliver);
                if (progress != null) progress(deliver.Length);
            };
            var prefs = new Preferences { onboarded = true, language = "en", data = Path.Combine(root,"qol-h40-data"), cache = Path.Combine(root,"qol-h40-cache") };
            prefs.mods.Add("loose.dll"); prefs.scriptHooks.Add(@"C:\Tools\hook\scripthook.dll");
            string[] prefsMods = prefs.mods.ToArray(), prefsHooks = prefs.scriptHooks.ToArray();
            Qol.StoreOverride = store; Qol.SeedOverride = fx.Seed; Qol.ManifestOverride = oldManifestPath;
            QolCatalog.TestPins = hybridOldPins; QolCatalog.ResetCache(); QolJobs.Reset();

            QolInstallOutcome outcome = null;
            deliver = oldZip;
            var oldItem = QolCatalog.Load().ById[Qol.HomesteadId];
            QolNeed(oldItem != null && oldItem.Version == "0.4.0","old fixture manifest is Homestead 0.4.0");
            Directory.CreateDirectory(Qol.NativeFolder);
            File.WriteAllBytes(Path.Combine(Qol.NativeFolder,Qol.HomesteadDll),oldDll);
            string oldHomDir = Path.Combine(Qol.NativeFolder,Qol.HomesteadData);
            Directory.CreateDirectory(Path.Combine(oldHomDir,"data"));
            File.WriteAllBytes(Path.Combine(oldHomDir,"CREDITS.md"),oldCredits);
            File.WriteAllBytes(Path.Combine(oldHomDir,"README.md"),oldReadme);
            File.WriteAllBytes(Path.Combine(oldHomDir,"data","base.bin"),oldData);
            QolStore.ApplyInstallOutcome(Qol.HomesteadId,true,home);
            var oldSnap = QolStore.Refresh(true,home);
            QolNeed(oldSnap.Get(Qol.HomesteadId).Enabled && oldSnap.Get(Qol.HomesteadId).Installed && oldSnap.Get(Qol.HomesteadId).Healthy
                && QolStateString(QolStateItem(Qol.HomesteadId),"version") == "0.4.0","0.4.0 baseline fixture is healthy under 0.4.0 pins");
            var env = new StringDictionary(); env[Mods.Variable] = "loose.dll"; env["COROQ_LOAD_DLLS"] = @"C:\Tools\hook\scripthook.dll";
            var oldSel = Qol.Apply(env,prefs,true,home);
            QolNeed(oldSel.NativeMods.SequenceEqual(new[]{ Qol.HomesteadDll }) && env[Qol.NativeVariable] == Qol.HomesteadDll,"0.4.0 baseline loads through COROQ_QOL_MODS");

            // Existing user files, records, optional pack and preferences must survive upgrade/disable/rollback.
            string homDir = Path.Combine(Qol.NativeFolder,Qol.HomesteadData);
            var extraFiles = new Dictionary<string,byte[]> {
                { "homestead-settings.tsv",QolBytes("# homestead settings 2\ncontroller_shortcut=Custom\nhomestead_key=H\n") },
                { "homestead-owned.bak",QolBytes("owned records") },
                { "layouts/home-1.tsv",QolBytes("layout") },
                { "logs/homestead.log",QolBytes("log") },
                { "Christmas-1.hsp",QolBytes("optional Christmas pack fixture - never bundled, downloaded or required") }
            };
            foreach (var pair in extraFiles) {
                string file = Path.Combine(homDir,pair.Key.Replace('/',Path.DirectorySeparatorChar));
                Directory.CreateDirectory(Path.GetDirectoryName(file)); File.WriteAllBytes(file,pair.Value);
            }
            string saveDir = Path.Combine(root,"qol-homestead-save-records"); Directory.CreateDirectory(saveDir);
            var saveRecords = new Dictionary<string,byte[]> {
                { "homestead-settings.tsv",QolBytes("# homestead settings 2\ncontroller_shortcut=Off\n") },
                { "homestead-owned.tsv",QolBytes("owned 0.4.0 records") },
                { "homestead-layout-1.tsv",QolBytes("layouts 0.4.0") },
                { "homestead-pets.tsv",QolBytes("pets 0.4.0") }
            };
            foreach (var pair in saveRecords) File.WriteAllBytes(Path.Combine(saveDir,pair.Key),pair.Value);
            Action<string> recordsIntact = delegate(string what) {
                foreach (var pair in extraFiles) {
                    string file = Path.Combine(homDir,pair.Key.Replace('/',Path.DirectorySeparatorChar));
                    QolNeed(File.Exists(file) && File.ReadAllBytes(file).SequenceEqual(pair.Value),what + ": user file preserved " + pair.Key);
                }
                foreach (var pair in saveRecords)
                    QolNeed(File.Exists(Path.Combine(saveDir,pair.Key)) && File.ReadAllBytes(Path.Combine(saveDir,pair.Key)).SequenceEqual(pair.Value),what + ": save record preserved " + pair.Key);
                QolNeed(prefs.mods.SequenceEqual(prefsMods) && prefs.scriptHooks.SequenceEqual(prefsHooks),what + ": launcher prefs mods/hooks untouched");
            };
            var extraState = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(Qol.StateFile));
            ((ArrayList)extraState["items"]).Add(new Dictionary<string,object> { { "id","vicehook" }, { "enabled",true }, { "installed",true }, { "healthy",true }, { "version","0.33.0" } });
            File.WriteAllText(Qol.StateFile,Files.Json.Serialize(extraState));
            QolStore.Refresh(true,home);
            recordsIntact("after adding user files and records");

            // Pin bump: old 0.4.0 files become Damaged under 0.4.1 pins and are refused, with no silent download.
            QolCatalog.TestPins = newPins; Qol.ManifestOverride = fx.Manifest; QolCatalog.ResetCache();
            int fetchesBefore = fetches;
            var newSnap = QolStore.Refresh(true,home);
            var hs = newSnap.Get(Qol.HomesteadId);
            QolNeed(hs.Enabled && hs.Installed && !hs.Healthy && hs.ErrorKey == "qolStatusDamaged","0.4.0 files under 0.4.1 pins are Damaged");
            QolNeed(QolFlag(QolStateItem(Qol.HomesteadId),"enabled") && QolFlag(QolStateItem(Qol.HomesteadId),"installed") && !QolFlag(QolStateItem(Qol.HomesteadId),"healthy")
                && QolStateString(QolStateItem(Qol.HomesteadId),"version") == "0.4.1","old files remain installed but unhealthy against the 0.4.1 catalog");
            QolNeed(fetches == fetchesBefore,"pin bump never downloads silently");
            QolNeed(File.ReadAllBytes(Path.Combine(Qol.NativeFolder,Qol.HomesteadDll)).SequenceEqual(oldDll),"old 0.4.0 DLL stays on disk until explicit re-download");
            recordsIntact("after 0.4.1 pin bump");
            QolNeed(QolStateItem("vicehook") != null && QolFlag(QolStateItem("vicehook"),"enabled"),"existing extra state record preserved across pin bump");
            env = new StringDictionary(); env[Mods.Variable] = "loose.dll"; env["COROQ_LOAD_DLLS"] = @"C:\Tools\hook\scripthook.dll";
            var refusedSel = Qol.Apply(env,prefs,true,home);
            QolNeed(refusedSel.NativeMods.Count == 0 && (!env.ContainsKey(Qol.NativeVariable) || !env[Qol.NativeVariable].Contains(Qol.HomesteadDll))
                && refusedSel.Log.Any(l => l.Contains("homestead") && (l.Contains("not installed or reported unhealthy") || l.Contains("does not match"))),
                "0.4.0 files under 0.4.1 pins are refused at launch");
            var staleDoc = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(Qol.StateFile));
            foreach (Dictionary<string,object> staleItem in (ArrayList)staleDoc["items"])
                if (Convert.ToString(staleItem["id"]) == Qol.HomesteadId) { staleItem["enabled"] = true; staleItem["installed"] = true; staleItem["healthy"] = true; }
            File.WriteAllText(Qol.StateFile,Files.Json.Serialize(staleDoc));
            env = new StringDictionary(); env[Mods.Variable] = "loose.dll"; env["COROQ_LOAD_DLLS"] = @"C:\Tools\hook\scripthook.dll";
            var staleSel = Qol.Apply(env,prefs,true,home);
            QolNeed(staleSel.NativeMods.Count == 0 && staleSel.Log.Any(l => l.Contains("homestead") && l.Contains("does not match")),
                "stale healthy state still refuses the 0.4.0 DLL against the 0.4.1 manifest pin");
            QolStore.Refresh(true,home);

            string lastProbe = null;
            var ui = SettingsWindow(home,"en");
            try {
                ui.RowsShown("system");
                var row = ui.RowNow("qol.homestead");
                QolNeed(row != null && row.At == 1 && row.Warn != null && row.Warn.Contains(ui.T("qolStatusDamaged")),"UI shows ON + Damaged for 0.4.0 files under 0.4.1 pins");
                string notes = String.Join("\n",row.Notes);
                QolNeed(notes.Contains("raw/tag/v0.4.1/LICENSE.md") && notes.Contains(ui.T("qolStatusDamaged")) && notes.Contains(ui.Size(fx.HomesteadZip.Length)),
                    "Homestead row shows 0.4.1 license link, size and damaged note");
                QolNeed(fetches == fetchesBefore,"UI refresh with old files downloads nothing");
                ui.ChooseDrawn(ui.pane.Rows["qol.homestead"],0);
                Settle();
                QolNeed(!QolFlag(QolStateItem(Qol.HomesteadId),"enabled") && File.ReadAllBytes(Path.Combine(Qol.NativeFolder,Qol.HomesteadDll)).SequenceEqual(oldDll),
                    "turning old damaged Homestead off keeps its files and downloads nothing");
                recordsIntact("after disabling old damaged Homestead");
                ui.RowsShown("system");
                var offRow = ui.RowNow("qol.homestead");
                QolNeed(offRow != null && offRow.At == 0 && offRow.Warn != null && offRow.Warn.Contains(ui.T("qolStatusDamaged")),"disabled damaged row remains warned; no download while OFF");
                QolNeed(fetches == fetchesBefore,"disabled damaged row downloads nothing");
                ui.prefs.mods.Add(Qol.HomesteadDll);
                ui.ChooseDrawn(ui.pane.Rows["qol.homestead"],1);
                Settle();
                QolNeed(ui.TopLayer == null && fetches == fetchesBefore && QolJobs.Get(Qol.HomesteadId) != null && QolJobs.Get(Qol.HomesteadId).ErrorKey == "qolErrorConflict",
                    "conflicting user homestead.dll refuses enabling without fetch");
                ui.prefs.mods.Remove(Qol.HomesteadDll);
                ui.RowsShown("system");
                ui.ChooseDrawn(ui.pane.Rows["qol.homestead"],1);
                Settle();
                QolNeed(ui.TopLayer != null && fetches == fetchesBefore,"enabling after conflict asks confirmation and still does not download yet");
                string dialog = String.Join("\n",LogicalTexts(ui.TopLayer.Face).Where(t => t != null).ToArray());
                var newItem = QolCatalog.Load().ById[Qol.HomesteadId];
                QolNeed(dialog.Contains(newItem.Credit) && dialog.Contains(QolCatalog.HomesteadOfficialUrl) && dialog.Contains(newItem.LicenseUrl)
                    && dialog.Contains(ui.T("qolLicenseHomestead")) && dialog.Contains(ui.QolSizeText(newItem.AssetSize)),
                    "confirmation shows credit, 0.4.1 official URL, 0.4.1 license link and size: " + dialog);
                var download = LogicalAll<Button>(ui.TopLayer.Face).FirstOrDefault(b => NameOf(b) == ui.T("qolDownload"));
                QolNeed(download != null,"Homestead upgrade confirmation offers Download");
                deliver = fx.HomesteadZip;
                int beforeDownload = fetches;
                string probeTarget = null; int probeIndex = -1;
                QolDownload.PublishProbe = delegate(string target,int index) { probeTarget = target; probeIndex = index; };
                download.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                Pump(delegate { return !QolJobs.Busy(Qol.HomesteadId) && QolFlag(QolStateItem(Qol.HomesteadId),"enabled"); },10000);
                Settle();
                QolDownload.PublishProbe = null;
                QolNeed(fetches == beforeDownload + 1 && lastUrl == QolCatalog.HomesteadOfficialUrl,"explicit Download fetched the pinned 0.4.1 URL once (" + lastUrl + ")");
                lastProbe = probeTarget + "#" + probeIndex;
            } finally { ui.Close(); }

            var jobFinal = QolJobs.Get(Qol.HomesteadId);
            QolNeed(fetches >= 1 && lastUrl == QolCatalog.HomesteadOfficialUrl,"0.4.1 upgrade fetched the pinned URL (fetches " + fetches + ", " + (lastUrl ?? "none") + ")");
            QolNeed(jobFinal == null || jobFinal.ErrorKey == null,"0.4.1 upgrade job ended cleanly (" + (jobFinal == null ? "no job record" : jobFinal.ErrorKey + ": " + jobFinal.Detail) + ", state enabled " + QolFlag(QolStateItem(Qol.HomesteadId),"enabled") + ", last probe " + (lastProbe ?? "none") + ")");
            QolNeed(File.ReadAllBytes(Path.Combine(Qol.NativeFolder,Qol.HomesteadDll)).SequenceEqual(fx.HomesteadDll),"0.4.1 DLL installed after confirmed download");
            QolNeed(File.ReadAllBytes(Path.Combine(homDir,"CREDITS.md")).SequenceEqual(fx.HomesteadCredits)
                && File.ReadAllBytes(Path.Combine(homDir,"README.md")).SequenceEqual(fx.HomesteadReadme)
                && File.ReadAllBytes(Path.Combine(homDir,"THIRD-PARTY.txt")).SequenceEqual(fx.HomesteadThirdParty)
                && File.ReadAllBytes(Path.Combine(homDir,"christmas.txt")).SequenceEqual(fx.HomesteadChristmas)
                && File.Exists(Path.Combine(homDir,"data","pack.bin")),"0.4.1 archive files (DLL, notices, christmas.txt, data) installed over 0.4.0");
            recordsIntact("after 0.4.1 upgrade");
            var up = QolStore.Refresh(true,home).Get(Qol.HomesteadId);
            QolNeed(up.Enabled && up.Installed && up.Healthy && QolStateString(QolStateItem(Qol.HomesteadId),"version") == "0.4.1","0.4.1 is healthy after explicit upgrade");
            QolNeedCleanStore(store);
            env = new StringDictionary(); env[Mods.Variable] = "loose.dll"; env["COROQ_LOAD_DLLS"] = @"C:\Tools\hook\scripthook.dll";
            var upSel = Qol.Apply(env,prefs,true,home);
            QolNeed(upSel.NativeMods.SequenceEqual(new[]{ Qol.HomesteadDll }) && env[Qol.NativeVariable] == Qol.HomesteadDll,"0.4.1 loads through COROQ_QOL_MODS after upgrade");
            string optionalPack = Path.Combine(homDir,"Christmas-1.hsp");
            File.Delete(optionalPack);
            QolNeed(QolStore.Refresh(true,home).Get(Qol.HomesteadId).Healthy,"optional Christmas pack is not required for 0.4.1 health");
            File.WriteAllBytes(optionalPack,extraFiles["Christmas-1.hsp"]);
            QolNeed(QolStore.Refresh(true,home).Get(Qol.HomesteadId).Healthy,"pre-existing optional pack is tolerated as an extra file");

            // Manual rollback: old 0.4.0 files with leftover 0.4.1 files under 0.4.0 pins stay healthy; 0.4.1 pins refuse them again.
            File.WriteAllBytes(Path.Combine(Qol.NativeFolder,Qol.HomesteadDll),oldDll);
            File.WriteAllBytes(Path.Combine(homDir,"CREDITS.md"),oldCredits);
            File.WriteAllBytes(Path.Combine(homDir,"README.md"),oldReadme);
            File.WriteAllBytes(Path.Combine(homDir,"data","base.bin"),oldData);
            QolCatalog.TestPins = hybridOldPins; Qol.ManifestOverride = oldManifestPath; QolCatalog.ResetCache();
            var rollSnap = QolStore.Refresh(true,home);
            QolNeed(rollSnap.Get(Qol.HomesteadId).Healthy && QolStateString(QolStateItem(Qol.HomesteadId),"version") == "0.4.0",
                "rollback to 0.4.0 files under 0.4.0 pins is healthy with leftover 0.4.1 files tolerated");
            QolNeed(File.Exists(Path.Combine(homDir,"THIRD-PARTY.txt")) && File.Exists(Path.Combine(homDir,"christmas.txt")),"rollback leaves residual 0.4.1 files rather than deleting user data");
            recordsIntact("after rollback with leftover files");
            env = new StringDictionary(); env[Mods.Variable] = "loose.dll"; env["COROQ_LOAD_DLLS"] = @"C:\Tools\hook\scripthook.dll";
            var rollSel = Qol.Apply(env,prefs,true,home);
            QolNeed(rollSel.NativeMods.SequenceEqual(new[]{ Qol.HomesteadDll }) && File.ReadAllBytes(Path.Combine(Qol.NativeFolder,Qol.HomesteadDll)).SequenceEqual(oldDll),
                "0.4.0 rollback loads the old DLL while preserving extras");
            QolCatalog.TestPins = newPins; Qol.ManifestOverride = fx.Manifest; QolCatalog.ResetCache();
            var back = QolStore.Refresh(true,home).Get(Qol.HomesteadId);
            QolNeed(!back.Healthy && back.ErrorKey == "qolStatusDamaged" && !QolFlag(QolStateItem(Qol.HomesteadId),"healthy"),"rolled-back 0.4.0 files are Damaged again under 0.4.1 pins");
            recordsIntact("after returning to 0.4.1 pins");

            // Failed publish during the 0.4.1 upgrade rolls back old files and clears the marker; extras stay.
            deliver = fx.HomesteadZip;
            QolDownload.PublishProbe = delegate(string target,int index) { if (index == 1) throw new IOException("AV lock fixture"); };
            outcome = QolDownload.Install(QolCatalog.Load().ById[Qol.HomesteadId],null);
            QolDownload.PublishProbe = null;
            QolNeed(!outcome.Ok && outcome.ErrorKey == "qolErrorWrite" && outcome.Detail != null && outcome.Detail.Contains("rolled back"),
                "failed 0.4.1 publish rolls back and clears the marker (" + outcome.ErrorKey + ", " + (outcome.Detail ?? "") + ")");
            QolNeed(File.ReadAllBytes(Path.Combine(Qol.NativeFolder,Qol.HomesteadDll)).SequenceEqual(oldDll) && !File.Exists(QolStore.PartialMarker(Qol.HomesteadId)) && QolCleanStore(store),
                "failed 0.4.1 upgrade restores old DLL and cleans staging/marker");
            recordsIntact("after failed 0.4.1 publish");
            outcome = QolDownload.Install(QolCatalog.Load().ById[Qol.HomesteadId],null);
            QolNeed(outcome.Ok && QolStore.Refresh(true,home).Get(Qol.HomesteadId).Healthy && QolStateString(QolStateItem(Qol.HomesteadId),"version") == "0.4.1",
                "0.4.1 upgrade succeeds after a failed attempt: " + (outcome.Detail ?? ""));
            recordsIntact("after retried 0.4.1 upgrade");

            // Partial marker on 0.4.1 files: Damaged and refused even with healthy files, retry clears and heals.
            File.WriteAllText(QolStore.PartialMarker(Qol.HomesteadId),"homestead 0.4.1 partial");
            var part = QolStore.Refresh(true,home).Get(Qol.HomesteadId);
            QolNeed(!part.Healthy && part.ErrorKey == "qolStatusDamaged","partial marker makes 0.4.1 files Damaged");
            env = new StringDictionary(); env[Mods.Variable] = "loose.dll"; env["COROQ_LOAD_DLLS"] = @"C:\Tools\hook\scripthook.dll";
            var partSel = Qol.Apply(env,prefs,true,home);
            QolNeed(partSel.NativeMods.Count == 0 && partSel.Log.Any(l => l.Contains("homestead") && l.Contains("partial")),"core refuses 0.4.1 Homestead while partial marker exists");
            outcome = QolDownload.Install(QolCatalog.Load().ById[Qol.HomesteadId],null);
            QolNeed(outcome.Ok && !File.Exists(QolStore.PartialMarker(Qol.HomesteadId)) && QolStore.Refresh(true,home).Get(Qol.HomesteadId).Healthy,
                "0.4.1 reinstall clears the partial marker and heals");
            recordsIntact("after partial marker reinstall");
            QolNeedCleanStore(store);
        } finally {
            QolDownload.PublishProbe = oldPublish; QolDownload.RollbackProbe = oldRollback; QolDownload.Fetcher = oldFetcher;
            QolCatalog.TestPins = oldPins;
            Qol.StoreOverride = oldStore; Qol.SeedOverride = oldSeed; Qol.ManifestOverride = oldManifest;
            QolCatalog.ResetCache(); QolJobs.Reset();
        }
    }

    static bool QolCleanStore(string store) {
        return !Directory.Exists(Path.Combine(store,".staging")) && Directory.GetFiles(store,"*.zip",SearchOption.AllDirectories).Length == 0
            && Directory.GetFiles(store,"*.tmp",SearchOption.AllDirectories).Length == 0
            && Directory.GetFiles(store,".partial-*",SearchOption.AllDirectories).Length == 0;
    }

    internal static void QolUiChecks(string root,string home) {
        UiContext(); Motion.Still = true;
        string oldStore = Qol.StoreOverride, oldSeed = Qol.SeedOverride, oldManifest = Qol.ManifestOverride;
        var oldFetcher = QolDownload.Fetcher;
        var oldPublishProbe = QolDownload.PublishProbe; var oldRollbackProbe = QolDownload.RollbackProbe;
        var oldPins = QolCatalog.TestPins;
        long oldFile = QolDownload.MaxExtractFileBytes, oldTotal = QolDownload.MaxExtractTotalBytes;
        int oldFiles = QolDownload.MaxExtractFiles, oldEntries = QolDownload.MaxExtractEntries;
        string testHome = Path.Combine(root,"qol-ui-home"); Directory.CreateDirectory(testHome);
        string store = Path.Combine(root,"qol-ui-store");
        if (Directory.Exists(store)) Directory.Delete(store,true);
        var fx = QolMakeFixture(root,store);
        QolCatalog.TestPins = QolTestPins(fx);
        Qol.StoreOverride = store; Qol.SeedOverride = fx.Seed; Qol.ManifestOverride = fx.Manifest; QolCatalog.ResetCache(); QolJobs.Reset(); QolDownload.Fetcher = null;
        try {
            string realManifest = Path.GetFullPath(Path.Combine(Environment.CurrentDirectory,"..","tools","indica-qol","qol-manifest.json"));
            if (File.Exists(realManifest)) {
                var fixturePins = QolCatalog.TestPins; QolCatalog.TestPins = null;
                Qol.ManifestOverride = realManifest; QolCatalog.ResetCache();
                var real = QolCatalog.Load();
                QolNeed(real.ManifestOk,"A3 qol-manifest.json parses");
                var rm = real.ById[Qol.MotelsId]; var rh = real.ById[Qol.HomesteadId];
                QolNeed(rm.AssetUrl == QolCatalog.MotelsOfficialUrl && rm.AssetSize == 184562 && rm.AssetSha256 == "981a59f82daa270d7e3c24122f5b961b7ec1e59f2d59ddb1c07078afe57a8990"
                    && rm.RuntimeDll == Qol.MotelsDll && rm.RuntimeDllSize == 369664 && rm.RuntimeDllSha256 == "44c54683eeb0594d08f971ec6a44d2458cb07ef1e2aa6badd1f46171e75e66a0" && rm.RuntimePinValid,
                    "real manifest Motels pins");
                QolNeed(QolCatalog.HomesteadOfficialUrl == "https://git.gtahub.st/seven/homestead/releases/download/v0.4.1/Homestead-0.4.1.zip","built-in official URL pins Homestead 0.4.1");
                var hp = QolCatalog.BuiltInPin(Qol.HomesteadId);
                QolNeed(hp != null && hp.AssetSize == 95700570 && hp.AssetSha256 == "42a37d1b0aec6cae58681b01769cc501409c94f744cea33852c53e9142cac23d"
                    && hp.RuntimeDll == Qol.HomesteadDll && hp.RuntimeDllSize == 39335424 && hp.RuntimeDllSha256 == "b5181b7a6acae0cbd8afed1ababd906c3ca4740442bf0e24900da1f988a0d1be"
                    && hp.RuntimeDataDir == Qol.HomesteadData && hp.RuntimeDataCount == 3429 && hp.RuntimeDataBytes == 55833948,
                    "built-in Homestead 0.4.1 pins (archive 95,700,570 B, DLL 39,335,424 B, Homestead/ 3,429 files/55,833,948 B)");
                QolNeed(rh.Version == "0.4.1" && rh.AssetName == "Homestead-0.4.1.zip"
                    && rh.ReleaseUrl == "https://git.gtahub.st/seven/homestead/releases/tag/v0.4.1"
                    && rh.LicenseUrl == "https://git.gtahub.st/seven/homestead/raw/tag/v0.4.1/LICENSE.md"
                    && rh.AssetUrl == QolCatalog.HomesteadOfficialUrl && rh.AssetSize == 95700570 && rh.AssetSha256 == "42a37d1b0aec6cae58681b01769cc501409c94f744cea33852c53e9142cac23d"
                    && rh.RuntimeDll == Qol.HomesteadDll && rh.RuntimeDllSize == 39335424 && rh.RuntimeDllSha256 == "b5181b7a6acae0cbd8afed1ababd906c3ca4740442bf0e24900da1f988a0d1be"
                    && rh.RuntimeDataDir == Qol.HomesteadData && rh.RuntimeDataCount == 3429 && rh.RuntimeDataBytes == 55833948 && rh.RuntimePinValid,
                    "real manifest Homestead 0.4.1 pins");
                QolNeed(rh.RuntimeFiles.Count == 2 && rh.ExtractedBytes == 95169372
                    && rh.RuntimeFiles.Any(f => !f.IsDir && f.Path == Qol.HomesteadDll && f.Size == 39335424)
                    && rh.RuntimeFiles.Any(f => f.IsDir && f.Path == "Homestead" && f.FileCount == 3429 && f.TotalBytes == 55833948)
                    && !rh.RuntimeFiles.Any(f => f.Path.IndexOf("Christmas",StringComparison.OrdinalIgnoreCase) >= 0 || f.Path.EndsWith(".hsp",StringComparison.OrdinalIgnoreCase)),
                    "Homestead 0.4.1 pins cover the core DLL + Homestead/ folder only and exclude the optional Christmas pack");
                QolNeed(rh.NoticeFiles.Count == 3 && rh.NoticeFiles.Contains("Homestead/CREDITS.md") && rh.NoticeFiles.Contains("Homestead/THIRD-PARTY.txt") && rh.NoticeFiles.Contains("Homestead/README.md"),
                    "Homestead notices keep CREDITS, THIRD-PARTY and README (" + String.Join(",",rh.NoticeFiles.ToArray()) + ")");
                QolNeed(QolCatalog.PinMismatch(rm) == null && QolCatalog.PinMismatch(rh) == null,"real manifest pins match QolCatalog built-in constants");
                long assetSize = rm.AssetSize, dllSize = rm.RuntimeDllSize; string assetSha = rm.AssetSha256, dllSha = rm.RuntimeDllSha256;
                rm.AssetSize = assetSize + 1; QolNeed(QolCatalog.PinMismatch(rm) != null,"built-in check rejects tampered AssetSize"); rm.AssetSize = assetSize;
                rm.AssetSha256 = new string('0',64); QolNeed(QolCatalog.PinMismatch(rm) != null,"built-in check rejects tampered AssetSha256"); rm.AssetSha256 = assetSha;
                rm.RuntimeDllSize = dllSize + 1; QolNeed(QolCatalog.PinMismatch(rm) != null,"built-in check rejects tampered runtime DLL size"); rm.RuntimeDllSize = dllSize;
                rm.RuntimeDllSha256 = new string('0',64); QolNeed(QolCatalog.PinMismatch(rm) != null,"built-in check rejects tampered runtime DLL SHA-256"); rm.RuntimeDllSha256 = dllSha;
                QolNeed(QolCatalog.PinMismatch(rm) == null,"restored real pins match again");
                int dataCount = rh.RuntimeDataCount; rh.RuntimeDataCount = dataCount - 1;
                QolNeed(QolCatalog.PinMismatch(rh) != null,"built-in check rejects tampered data file count"); rh.RuntimeDataCount = dataCount;
                long dataBytes = rh.RuntimeDataBytes; rh.RuntimeDataBytes = dataBytes - 1;
                QolNeed(QolCatalog.PinMismatch(rh) != null,"built-in check rejects tampered data size"); rh.RuntimeDataBytes = dataBytes;
                string dataDir = rh.RuntimeDataDir; rh.RuntimeDataDir = "OtherData";
                QolNeed(QolCatalog.PinMismatch(rh) != null,"built-in check rejects tampered data folder"); rh.RuntimeDataDir = dataDir;
                QolNeed(QolCatalog.PinMismatch(rh) == null,"restored Homestead data pins match again");
                QolNeed(real.ById[Qol.FairRacesId].DefaultEnabled && real.ById[Qol.KeroseneId].DefaultEnabled && !real.ById[Qol.SpotifyId].DefaultEnabled && !rm.DefaultEnabled && !rh.DefaultEnabled,
                    "real manifest defaults");
                QolNeed(real.LivePins.ContainsKey("live/" + Qol.LoaderFile) && real.LivePins.ContainsKey("live/" + Qol.AdapterFile) && real.LivePins.ContainsKey("live/" + Qol.KeroseneFile),
                    "real manifest live pins are read");
                QolCatalog.TestPins = fixturePins;
                Qol.ManifestOverride = fx.Manifest; QolCatalog.ResetCache();
            }
            QolTestStoreAndUi(root,testHome,fx);
            QolTestLiveUiToggles(root,testHome,fx);
            QolTestStoreMigration(root,testHome,fx);
            QolTestKeroseneSeed(root,testHome,fx);
            QolTestUiDefaults(root,testHome,fx);
            QolTestUiFlow(root,testHome,fx);
            QolTestDownloads(root,testHome,fx);
            QolTestHomestead041Upgrade(root,testHome,fx);
            QolTestDownloadSafety(root,testHome,fx);
        } finally {
            QolCatalog.TestPins = oldPins;
            QolDownload.PublishProbe = oldPublishProbe; QolDownload.RollbackProbe = oldRollbackProbe;
            Qol.StoreOverride = oldStore; Qol.SeedOverride = oldSeed; Qol.ManifestOverride = oldManifest; QolCatalog.ResetCache();
            QolDownload.Fetcher = oldFetcher;
            QolDownload.MaxExtractFiles = oldFiles; QolDownload.MaxExtractEntries = oldEntries;
            QolDownload.MaxExtractFileBytes = oldFile; QolDownload.MaxExtractTotalBytes = oldTotal;
            QolJobs.Reset();
        }
        Console.WriteLine("qolStore: hidden qol store state schema 1 (fairraces, kerosene, spotify_radio, leonida_motels, homestead), atomic health writes, OFF parks plugin/config/runtime files and ON restores verified copies, UI live toggles clear/repopulate qol\\live, 0.3.2 migration, damaged parked copies fail closed, copy-if-absent Kerosene seed; F10 System qol fold above DLC with six rows in 9 languages; Discord single switch; download-on-toggle official releases only with pinned size/SHA-256, trusted built-in manifest pin equality (Homestead 0.4.1: 95,700,570 B archive / 39,335,424 B DLL / 3,429-file Homestead folder; optional Christmas pack excluded), Homestead 0.4.0->0.4.1 Damaged/refused, explicit re-download, extra files/records/optional pack preserved, manual rollback with residual files, failed-publish rollback, partial-marker fail-closed/heal, progress, offline/error, zip-slip/reparse/caps/staging cleanup, publish rollback/partial marker/health completeness; prefs and Mods tab untouched");
    }
}
}
