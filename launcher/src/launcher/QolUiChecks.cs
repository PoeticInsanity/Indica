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
        internal byte[] HomesteadCredits, HomesteadReadme, HomesteadData;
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
        fx.HomesteadCredits = QolBytes("Homestead credits"); fx.HomesteadReadme = QolBytes("Homestead readme"); fx.HomesteadData = QolBytes("Homestead data bytes");
        var homestead = new Dictionary<string,byte[]> {
            { Qol.HomesteadDll,fx.HomesteadDll }, { "Homestead/CREDITS.md",fx.HomesteadCredits },
            { "Homestead/README.md",fx.HomesteadReadme }, { "Homestead/data/pack.bin",fx.HomesteadData }
        };
        fx.HomesteadZip = QolZip(homestead);
        long dataBytes = fx.HomesteadCredits.Length + fx.HomesteadReadme.Length + fx.HomesteadData.Length;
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
            new Dictionary<string,object> { { "path","Homestead/" }, { "file_count",3 }, { "total_bytes",dataBytes } }
        };
        var entries = new ArrayList {
            QolDownloadEntry(Qol.MotelsId,"Leonida Motels","sjackp","0.8.0",fx.MotelsZip,QolCatalog.MotelsOfficialUrl,motelsRuntime,new List<string> { "README.md","LICENSE","licenses/MinHook-LICENSE.txt" }),
            QolDownloadEntry(Qol.HomesteadId,"Homestead","svnvs","0.4.0",fx.HomesteadZip,QolCatalog.HomesteadOfficialUrl,homesteadRuntime,new List<string> { "Homestead/CREDITS.md","Homestead/README.md" })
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
    static Dictionary<string,QolBuiltInPin> QolTestPins(QolTestFixture fx) {
        long dataBytes = fx.HomesteadCredits.Length + fx.HomesteadReadme.Length + fx.HomesteadData.Length;
        return new Dictionary<string,QolBuiltInPin> {
            { Qol.MotelsId,new QolBuiltInPin { Id = Qol.MotelsId, AssetSize = fx.MotelsZip.Length, AssetSha256 = QolSha(fx.MotelsZip), RuntimeDll = Qol.MotelsDll,
                RuntimeDllSize = fx.MotelsDll.Length, RuntimeDllSha256 = QolSha(fx.MotelsDll) } },
            { Qol.HomesteadId,new QolBuiltInPin { Id = Qol.HomesteadId, AssetSize = fx.HomesteadZip.Length, AssetSha256 = QolSha(fx.HomesteadZip), RuntimeDll = Qol.HomesteadDll,
                RuntimeDllSize = fx.HomesteadDll.Length, RuntimeDllSha256 = QolSha(fx.HomesteadDll), RuntimeDataDir = Qol.HomesteadData, RuntimeDataCount = 3, RuntimeDataBytes = dataBytes } }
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
        QolNeed(File.Exists(Path.Combine(Qol.LiveFolder,Qol.FairRacesFile)) && File.Exists(Path.Combine(Qol.LiveFolder,Qol.AdapterFile)),"live seed copied into the hidden store");
        QolNeed(QolStateItems().All(i => QolFlag(i,"healthy") || QolStateString(i,"id") != "fairraces"),"state written atomically with health");
        QolNeedCleanStore(fx.Store);

        // Toggling off writes enabled=false without deleting files.
        QolStore.SetEnabled(Qol.FairRacesId,false,home);
        QolNeed(!QolFlag(QolStateItem("fairraces"),"enabled") && File.Exists(Path.Combine(Qol.LiveFolder,Qol.FairRacesFile)),"off is state enabled=false and the file stays");
        QolStore.SetEnabled(Qol.SpotifyId,true,home);
        var env = new StringDictionary();
        env[Mods.Variable] = "loose.dll"; env["COROQ_LOAD_DLLS"] = @"C:\Tools\hook\scripthook.dll";
        var selected = Qol.Apply(env,prefs,true,home);
        QolNeed(selected.LivePlugins.SequenceEqual(new[]{ "kerosene","spotify_radio" }),"core sees the state toggles (off Fair Races, on Spotify)");
        QolStore.SetEnabled(Qol.SpotifyId,false,home);
        QolStore.SetEnabled(Qol.FairRacesId,true,home);

        // Pinned live binaries repair from bundled pinned originals; user config files stay.
        string fairIni = Path.Combine(Qol.LiveFolder,"FairRaces.ini");
        File.WriteAllText(fairIni,"my own ini");
        string kerUser = Path.Combine(Qol.LiveFolder,Qol.KeroseneFolder,"user.cfg");
        File.WriteAllText(kerUser,"keep user config");
        File.WriteAllBytes(Path.Combine(Qol.LiveFolder,Qol.KeroseneFile),QolBytes("tampered"));
        snap = QolStore.Refresh(true,home);
        QolNeed(snap.Get(Qol.KeroseneId).Healthy && File.ReadAllBytes(Path.Combine(Qol.LiveFolder,Qol.KeroseneFile)).SequenceEqual(fx.Live[Qol.KeroseneFile]),
            "changed pinned live binary restored from the bundled copy");
        QolNeed(File.ReadAllText(fairIni) == "my own ini" && File.ReadAllText(kerUser) == "keep user config","live repair preserves user config files");
        File.Delete(Path.Combine(Qol.LiveFolder,Qol.AdapterFile));
        snap = QolStore.Refresh(true,home);
        QolNeed(File.Exists(Path.Combine(Qol.LiveFolder,Qol.AdapterFile)) && snap.Get(Qol.FairRacesId).Healthy && snap.Get(Qol.SpotifyId).Healthy,
            "missing shared pinned live binary restored for every live row");
        File.WriteAllBytes(Path.Combine(Qol.LiveFolder,Qol.SpotifyFile),QolBytes("tampered spotify"));
        QolStore.SetEnabled(Qol.SpotifyId,true,home);
        QolNeed(File.ReadAllBytes(Path.Combine(Qol.LiveFolder,Qol.SpotifyFile)).SequenceEqual(fx.Live[Qol.SpotifyFile]) && QolFlag(QolStateItem("spotify_radio"),"healthy"),
            "enabling a live row also repairs its pinned binary");
        QolStore.SetEnabled(Qol.SpotifyId,false,home);

        // Bundled copy bad too: repair cannot proceed; live row gets live-specific wording.
        string seedKerosene = Path.Combine(Qol.SeedFolder,Qol.KeroseneFile);
        byte[] goodSeedKerosene = File.ReadAllBytes(seedKerosene);
        try {
            File.WriteAllBytes(seedKerosene,QolBytes("bad bundled"));
            File.WriteAllBytes(Path.Combine(Qol.LiveFolder,Qol.KeroseneFile),QolBytes("tampered too"));
            snap = QolStore.Refresh(true,home);
            QolNeed(!snap.Get(Qol.KeroseneId).Healthy && snap.Get(Qol.KeroseneId).ErrorKey == "qolStatusDamaged" && !QolFlag(QolStateItem("kerosene"),"healthy"),
                "changed live binary with no valid bundled original stays unhealthy");
            QolNeed(File.ReadAllText(Path.Combine(Qol.LiveFolder,Qol.KeroseneFile)) == "tampered too","failed repair leaves the file untouched");
            env = new StringDictionary(); env[Mods.Variable] = "loose.dll"; env["COROQ_LOAD_DLLS"] = @"C:\Tools\hook\scripthook.dll";
            selected = Qol.Apply(env,prefs,true,home);
            QolNeed(!selected.LivePlugins.Contains("kerosene"),"core refuses the unrepaired changed live binary");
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
            File.WriteAllBytes(Path.Combine(Qol.LiveFolder,Qol.KeroseneFile),goodSeedKerosene);
            snap = QolStore.Refresh(true,home);
            QolNeed(snap.Get(Qol.KeroseneId).Healthy,"restoring the bundled original heals the live row");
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
                    && homeNotes.Contains(loc.T("qolLicenseLine",loc.T("qolLicenseHomestead"))),code + ": Homestead row shows credit, link and license");
                QolNeed(motelsNotes.Contains(shell.Size(184562)) || motelsNotes.Contains(shell.Size(fx.MotelsZip.Length)),code + ": Motels row shows download size");
            } finally { shell.Close(); }
        }
        var open = SettingsWindow(home,"en");
        try {
            QolNeed(open.QolSizeText(184562) == open.Size(184562) && open.QolSizeText(369664) == open.Size(369664)
                && open.QolSizeText(92889524).Contains("89") && open.QolSizeText(92358448).Contains("88"),
                "download sizes show ~0.2/0.4 MB for Motels and ~89 MB for Homestead (" + open.QolSizeText(184562) + ", " + open.QolSizeText(369664) + ", " + open.QolSizeText(92889524) + ", " + open.QolSizeText(92358448) + ")");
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
            QolNeed(QolFlag(hs,"enabled") && QolFlag(hs,"installed") && QolFlag(hs,"healthy"),"Homestead state enabled+installed+healthy after UI download");
            QolNeed(File.Exists(Path.Combine(Qol.NativeFolder,Qol.HomesteadDll)) && File.Exists(Path.Combine(Qol.NativeFolder,"Homestead","CREDITS.md")),"Homestead files installed by UI download");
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
                && File.Exists(Path.Combine(Qol.NativeFolder,"Homestead","CREDITS.md")) && File.Exists(Path.Combine(Qol.NativeFolder,"Homestead","data","pack.bin")),
                "homestead.dll and the Homestead folder extracted beside it");
            QolNeedCleanStore(store);
            string userFile = Path.Combine(Qol.NativeFolder,"Homestead","user-save.dat");
            File.WriteAllText(userFile,"keep my saves");
            result = QolDownload.Install(homestead,null);
            QolNeed(result.Ok && File.ReadAllText(userFile) == "keep my saves","reinstall/update preserves user files inside Homestead");
            QolStore.ApplyInstallOutcome(Qol.HomesteadId,true,home);
            var hState = QolStateItem(Qol.HomesteadId);
            QolNeed(QolFlag(hState,"enabled") && QolFlag(hState,"installed") && QolFlag(hState,"healthy"),"Homestead state enabled+installed+healthy after outcome");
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
            var wrongHost = QolTestItem(Qol.HomesteadId,"https://example.com/seven/homestead/releases/download/v0.4.0/Homestead-0.4.0.zip",fx.HomesteadZip,
                QolRuntimeFilePin(Qol.HomesteadDll,fx.HomesteadDll),QolRuntimeDirPin(Qol.HomesteadData,2,fx.HomesteadCredits.Length + fx.HomesteadReadme.Length));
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
                QolNeed(rh.AssetUrl == QolCatalog.HomesteadOfficialUrl && rh.AssetSize == 92889524 && rh.AssetSha256 == "0e594e0d3994f602b3f96b449f3374a27eb8366aa0c17a531710585a7f5b9f3a"
                    && rh.RuntimeDll == Qol.HomesteadDll && rh.RuntimeDllSize == 36557824 && rh.RuntimeDllSha256 == "95d7ec3026a0ed2f8269cd111a2d1e612c7ec4a96bc8966e47a333ed2ff1da0b"
                    && rh.RuntimeDataDir == Qol.HomesteadData && rh.RuntimeDataCount == 3428 && rh.RuntimeDataBytes == 55800624 && rh.RuntimePinValid,
                    "real manifest Homestead pins");
                QolNeed(QolCatalog.PinMismatch(rm) == null && QolCatalog.PinMismatch(rh) == null,"real manifest pins match QolCatalog built-in constants");
                long assetSize = rm.AssetSize, dllSize = rm.RuntimeDllSize; string assetSha = rm.AssetSha256, dllSha = rm.RuntimeDllSha256;
                rm.AssetSize = assetSize + 1; QolNeed(QolCatalog.PinMismatch(rm) != null,"built-in check rejects tampered AssetSize"); rm.AssetSize = assetSize;
                rm.AssetSha256 = new string('0',64); QolNeed(QolCatalog.PinMismatch(rm) != null,"built-in check rejects tampered AssetSha256"); rm.AssetSha256 = assetSha;
                rm.RuntimeDllSize = dllSize + 1; QolNeed(QolCatalog.PinMismatch(rm) != null,"built-in check rejects tampered runtime DLL size"); rm.RuntimeDllSize = dllSize;
                rm.RuntimeDllSha256 = new string('0',64); QolNeed(QolCatalog.PinMismatch(rm) != null,"built-in check rejects tampered runtime DLL SHA-256"); rm.RuntimeDllSha256 = dllSha;
                QolNeed(QolCatalog.PinMismatch(rm) == null,"restored real pins match again");
                int dataCount = rh.RuntimeDataCount; rh.RuntimeDataCount = dataCount - 1;
                QolNeed(QolCatalog.PinMismatch(rh) != null,"built-in check rejects tampered data file count"); rh.RuntimeDataCount = dataCount;
                QolNeed(real.ById[Qol.FairRacesId].DefaultEnabled && real.ById[Qol.KeroseneId].DefaultEnabled && !real.ById[Qol.SpotifyId].DefaultEnabled && !rm.DefaultEnabled && !rh.DefaultEnabled,
                    "real manifest defaults");
                QolNeed(real.LivePins.ContainsKey("live/" + Qol.LoaderFile) && real.LivePins.ContainsKey("live/" + Qol.AdapterFile) && real.LivePins.ContainsKey("live/" + Qol.KeroseneFile),
                    "real manifest live pins are read");
                QolCatalog.TestPins = fixturePins;
                Qol.ManifestOverride = fx.Manifest; QolCatalog.ResetCache();
            }
            QolTestStoreAndUi(root,testHome,fx);
            QolTestKeroseneSeed(root,testHome,fx);
            QolTestUiDefaults(root,testHome,fx);
            QolTestUiFlow(root,testHome,fx);
            QolTestDownloads(root,testHome,fx);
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
        Console.WriteLine("qolStore: hidden qol store state schema 1 (fairraces, kerosene, spotify_radio, leonida_motels, homestead), atomic health writes, copy-if-absent seed and bundled live-binary repair; F10 System qol fold above DLC with six rows in 9 languages; Discord single switch; download-on-toggle official releases only with pinned size/SHA-256, trusted built-in manifest pin equality, progress, offline/error, zip-slip/reparse/caps/staging cleanup, publish rollback/partial marker/health completeness; prefs and Mods tab untouched");
    }
}
}
