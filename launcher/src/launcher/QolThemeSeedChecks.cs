// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;

namespace Coroq {
// Synthetic launcher-side check for the updated Indica Purple Haze entries in
// the source qol-manifest.json. It builds an isolated seed/store from the real
// manifest theme metadata and source theme files and exercises the existing
// Qol.Seed/QolStore copy-if-absent path without touching the stable payload cache.
internal static class QolThemeSeedChecks {
    static void Need(bool ok,string what) {
        if (!ok) throw new InvalidOperationException("qolThemeSeed: " + what);
    }

    static string Sha(byte[] data) {
        using (var stream = new MemoryStream(data)) return Files.Hash(stream);
    }

    static byte[] Bytes(string text) { return Encoding.UTF8.GetBytes(text); }

    static string FindRepoFile(string relative) {
        string named = Environment.GetEnvironmentVariable("COROQ_QOL_MANIFEST");
        if (!String.IsNullOrEmpty(named) && File.Exists(named)) return named;
        foreach (string start in new[]{ Environment.CurrentDirectory,AppDomain.CurrentDomain.BaseDirectory }) {
            if (String.IsNullOrEmpty(start)) continue;
            try {
                var dir = new DirectoryInfo(start);
                for (int depth = 0; dir != null && depth < 8; depth++, dir = dir.Parent) {
                    string candidate = Path.Combine(dir.FullName,relative);
                    if (File.Exists(candidate)) return candidate;
                }
            } catch (ArgumentException) { }
        }
        return null;
    }

    static string Text(Dictionary<string,object> doc,string key) {
        object value;
        return doc != null && doc.TryGetValue(key,out value) ? value as string : null;
    }

    static bool Flag(Dictionary<string,object> doc,string key) {
        object value;
        return doc != null && doc.TryGetValue(key,out value) && value is bool && (bool)value;
    }

    static Dictionary<string,object> Pin(Dictionary<string,object> doc,string path) {
        var files = doc != null && doc.ContainsKey("files") ? doc["files"] as ArrayList : null;
        if (files == null) return null;
        foreach (Dictionary<string,object> entry in files)
            if (entry != null && String.Equals(Text(entry,"path"),path,StringComparison.Ordinal)) return entry;
        return null;
    }

    static void SetPin(Dictionary<string,object> doc,string path,byte[] bytes) {
        var entry = Pin(doc,path);
        if (entry == null) {
            var files = doc["files"] as ArrayList;
            if (files == null) throw new InvalidOperationException("qolThemeSeed: manifest files list missing");
            entry = new Dictionary<string,object> { { "path",path } };
            files.Add(entry);
        }
        entry["size"] = (long)bytes.Length;
        entry["sha256"] = Sha(bytes);
    }

    internal static void Run(string root) {
        string manifestPath = FindRepoFile(Path.Combine("tools","indica-qol","qol-manifest.json"));
        Need(manifestPath != null,"source qol-manifest.json found from the repository test directory");
        string themeDir = Path.Combine(Path.GetDirectoryName(manifestPath),"indica-purple-haze");
        string realText = File.ReadAllText(manifestPath,Encoding.UTF8);
        var real = Files.Json.Deserialize<Dictionary<string,object>>(realText);
        var theme = real != null && real.ContainsKey("indica_theme") ? real["indica_theme"] as Dictionary<string,object> : null;
        Need(theme != null && Text(theme,"id") == "indica-purple-haze" && Text(theme,"seed_policy") == "copy_if_absent"
            && !Flag(theme,"auto_selected") && !Flag(theme,"overwrites_user_files"),
            "real manifest declares Indica Purple Haze copy-if-absent metadata");
        var themeFiles = theme["files"] as ArrayList;
        Need(themeFiles != null && themeFiles.Count == 4,"real manifest lists the four theme/license files");
        string[] expectedFiles = {
            "live/Kerosene/themes/indica-purple-haze.ini","live/Kerosene/themes/indica-logo.png",
            "live/Kerosene/themes/indica-purple-haze-credits.txt","licenses/Indica-Purple-Haze/CREDITS.txt"
        };
        foreach (string path in expectedFiles)
            Need(themeFiles.Cast<object>().Any(item => String.Equals(Convert.ToString(item),path,StringComparison.Ordinal)),
                "real manifest theme file list contains " + path);

        var themeLive = new Dictionary<string,byte[]>(StringComparer.OrdinalIgnoreCase) {
            { "live/Kerosene/themes/indica-purple-haze.ini",File.ReadAllBytes(Path.Combine(themeDir,"indica-purple-haze.ini")) },
            { "live/Kerosene/themes/indica-logo.png",File.ReadAllBytes(Path.Combine(themeDir,"indica-logo.png")) },
            { "live/Kerosene/themes/indica-purple-haze-credits.txt",File.ReadAllBytes(Path.Combine(themeDir,"indica-purple-haze-credits.txt")) }
        };
        foreach (var pair in themeLive) {
            var pin = Pin(real,pair.Key);
            Need(pin != null && Convert.ToInt64(pin["size"]) == pair.Value.Length
                && String.Equals(Text(pin,"sha256"),Sha(pair.Value),StringComparison.OrdinalIgnoreCase),
                "real manifest theme pin matches source bytes: " + pair.Key);
        }
        byte[] credits = themeLive["live/Kerosene/themes/indica-purple-haze-credits.txt"];
        var licensePin = Pin(real,"licenses/Indica-Purple-Haze/CREDITS.txt");
        Need(licensePin != null && Convert.ToInt64(licensePin["size"]) == credits.Length
            && String.Equals(Text(licensePin,"sha256"),Sha(credits),StringComparison.OrdinalIgnoreCase),
            "real manifest license credit pin matches source credits");

        string parent = Path.Combine(root,"qol-theme-seed");
        using (var fx = new ReliabilityFixture(parent,"case").Seed()) {
            string seed = Path.Combine(fx.Root,"seed"), store = Path.Combine(fx.Root,"store"), manifest = Path.Combine(fx.Root,"manifest.json");
            string unrelated = fx.Resolve("Documents/theme-seed-keep.txt");
            fx.WriteText(unrelated,"unrelated user file stays\n");
            string unrelatedSha = Sha(File.ReadAllBytes(unrelated)), settingsSha = Sha(File.ReadAllBytes(fx.SettingsFile));
            string presetsDigest = fx.DigestText(fx.PresetsFolder), localDigest = fx.DigestText(fx.Local);

            byte[] seedSettings = Bytes("menu_key=F4\n");
            var baseline = new Dictionary<string,byte[]>(StringComparer.OrdinalIgnoreCase) {
                { "ViceHook.dll",Bytes("synthetic shared loader") },
                { "ViceHookKelvaroq.dll",Bytes("synthetic shared adapter") },
                { "ViceHook.ini",Bytes("[keys]\nconsole_key=none\n") },
                { "FairRaces.asi",Bytes("synthetic fairraces binary") },
                { "FairRaces.ini",Bytes("[fairraces]\n") },
                { "Kerosene.asi",Bytes("synthetic kerosene binary") },
                { "Kerosene/settings.ini",seedSettings }
            };
            foreach (var pair in baseline) {
                string file = Path.Combine(seed,pair.Key.Replace('/',Path.DirectorySeparatorChar));
                Directory.CreateDirectory(Path.GetDirectoryName(file)); File.WriteAllBytes(file,pair.Value);
            }
            foreach (var pair in themeLive) {
                string file = Path.Combine(seed,pair.Key.Substring("live/".Length).Replace('/',Path.DirectorySeparatorChar));
                Directory.CreateDirectory(Path.GetDirectoryName(file)); File.WriteAllBytes(file,pair.Value);
            }
            var synthetic = Files.Json.Deserialize<Dictionary<string,object>>(realText);
            foreach (var pair in baseline) SetPin(synthetic,"live/" + pair.Key,pair.Value);
            fx.WriteText(manifest,Files.Json.Serialize(synthetic));

            string oldStore = Qol.StoreOverride, oldSeed = Qol.SeedOverride, oldManifest = Qol.ManifestOverride;
            var oldPins = QolCatalog.TestPins;
            try {
                Qol.StoreOverride = store; Qol.SeedOverride = seed; Qol.ManifestOverride = manifest;
                QolCatalog.TestPins = null; QolCatalog.ResetCache(); QolJobs.Reset();
                Qol.Manifest parsed = Qol.ReadManifest(manifest,new QolSelection(),fx.Home);
                Need(parsed != null && themeLive.All(pair => {
                    Qol.Pin pin;
                    return parsed.Pins.TryGetValue(pair.Key,out pin) && pin.Size == pair.Value.Length
                        && String.Equals(pin.Sha256,Sha(pair.Value),StringComparison.OrdinalIgnoreCase);
                }),"copied manifest keeps the real theme pins through Qol.ReadManifest");

                int active = Qol.Seed(new QolSelection(),fx.Home);
                Need(active >= 2,"existing QoL seed logic seeds the enabled live rows");
                foreach (var pair in themeLive) {
                    string live = Path.Combine(store,"live",pair.Key.Substring("live/".Length).Replace('/',Path.DirectorySeparatorChar));
                    Need(File.Exists(live) && File.ReadAllBytes(live).SequenceEqual(pair.Value),
                        "fresh seed copies actual manifest theme file byte-for-byte: " + pair.Key);
                }
                var fresh = QolStore.Refresh(true,fx.Home);
                Need(fresh.Get(Qol.KeroseneId).Healthy && fresh.Get(Qol.FairRacesId).Healthy,"Kerosene and FairRaces are healthy after theme seeding");

                string iniLive = Path.Combine(store,"live","Kerosene","themes","indica-purple-haze.ini");
                string logoLive = Path.Combine(store,"live","Kerosene","themes","indica-logo.png");
                string creditsLive = Path.Combine(store,"live","Kerosene","themes","indica-purple-haze-credits.txt");
                string settingsLive = Path.Combine(store,"live","Kerosene","settings.ini");
                string customLive = Path.Combine(store,"live","Kerosene","themes","my-own-theme.ini");
                string notesLive = Path.Combine(store,"live","Kerosene","my-notes.txt");
                byte[] userIni = Bytes("# my purple haze edits\naccent=#112233\n"), userLogo = Bytes("my own logo bytes");
                byte[] userSettings = Bytes("# my Kerosene settings\nmenu_key=F7\n"), userTheme = Bytes("# my own theme\n"), userNotes = Bytes("keep my notes\n");
                File.WriteAllBytes(iniLive,userIni); File.WriteAllBytes(logoLive,userLogo); File.WriteAllBytes(settingsLive,userSettings);
                File.WriteAllBytes(customLive,userTheme); File.WriteAllBytes(notesLive,userNotes);
                Qol.Seed(new QolSelection(),fx.Home);
                QolStore.Refresh(true,fx.Home);
                Need(File.ReadAllBytes(iniLive).SequenceEqual(userIni) && File.ReadAllBytes(logoLive).SequenceEqual(userLogo)
                    && File.ReadAllBytes(settingsLive).SequenceEqual(userSettings) && File.ReadAllBytes(customLive).SequenceEqual(userTheme)
                    && File.ReadAllBytes(notesLive).SequenceEqual(userNotes),"existing user themes, edited theme files, settings and notes are never overwritten");

                File.Delete(creditsLive); File.Delete(settingsLive);
                Qol.Seed(new QolSelection(),fx.Home);
                Need(File.ReadAllBytes(creditsLive).SequenceEqual(themeLive["live/Kerosene/themes/indica-purple-haze-credits.txt"])
                    && File.ReadAllBytes(settingsLive).SequenceEqual(seedSettings),"missing theme credit/settings files are copy-if-absent seeded again");
                Need(File.ReadAllBytes(iniLive).SequenceEqual(userIni) && File.ReadAllBytes(logoLive).SequenceEqual(userLogo)
                    && File.ReadAllBytes(customLive).SequenceEqual(userTheme) && File.ReadAllBytes(notesLive).SequenceEqual(userNotes),
                    "re-seeding a missing file still leaves existing user files untouched");
                var after = QolStore.Refresh(true,fx.Home);
                Need(after.Get(Qol.KeroseneId).Healthy && after.Get(Qol.FairRacesId).Healthy,"QoL store stays healthy after preserving user files and reseeding missing ones");
                Need(!File.Exists(Path.Combine(store,"live","licenses","Indica-Purple-Haze","CREDITS.txt")),"license credit stays in the package license root, not qol\\live");
                Need(Sha(File.ReadAllBytes(fx.SettingsFile)) == settingsSha && Sha(File.ReadAllBytes(unrelated)) == unrelatedSha
                    && fx.DigestText(fx.PresetsFolder) == presetsDigest && fx.DigestText(fx.Local) == localDigest,
                    "launcher settings, presets, local data and unrelated user files are untouched");
            } finally {
                QolCatalog.TestPins = oldPins;
                Qol.StoreOverride = oldStore; Qol.SeedOverride = oldSeed; Qol.ManifestOverride = oldManifest;
                QolCatalog.ResetCache(); QolJobs.Reset();
            }
        }
        Console.WriteLine("qolThemeSeed: real qol-manifest.json Indica Purple Haze theme pins match source ini/logo/credits + license pin; isolated seed/store through Qol.Seed/QolStore.Refresh copies the three live theme files copy-if-absent; existing user theme/settings/logo/custom files kept; deleted theme/settings files reseeded; launcher settings/presets/local/unrelated files untouched");
    }
}
}
