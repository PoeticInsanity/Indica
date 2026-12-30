// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;

namespace Coroq {
// Phase 1 smoke suite for the shared reliability contracts and disposable
// fixture. It reuses existing services on the fixture to lock their current
// preservation behaviour; it does not implement Phase 2 UI or feature logic.
internal static class ReliabilityFixtureChecks {
    const string Game1 = "1111111111111111";

    static void Need(bool ok,string what) {
        if (!ok) throw new InvalidOperationException("reliabilityFixture: " + what);
    }

    static string Sha(byte[] data) {
        using (var stream = new MemoryStream(data)) return Files.Hash(stream);
    }

    // Test-only witness of the official-update gate contract. It is not wired
    // into production; it proves the contract can express every refusal the
    // 0.4.0 roadmap requires before any updater code exists.
    sealed class FixtureUpdateGate : IOfficialUpdateGate {
        public bool Allow(OfficialUpdateOffer offer,bool userConfirmed,out string refusal) {
            refusal = null;
            if (offer == null) { refusal = "missing-offer"; return false; }
            if (!offer.Enabled) { refusal = "disabled-mod-preserved"; return false; }
            if (offer.State != UpdateOfferState.Available) { refusal = "no-available-update"; return false; }
            if (!userConfirmed) { refusal = "user-confirmation-required"; return false; }
            if (!offer.ProvenanceVerified) { refusal = "provenance-unverified"; return false; }
            if (!offer.LicenseVerified) { refusal = "license-unverified"; return false; }
            if (!offer.Compatible) { refusal = "compatibility-blocked"; return false; }
            string error;
            if (!ReliabilityContract.ValidPin(offer.Archive,out error)) { refusal = "archive-pin: " + error; return false; }
            if (!ReliabilityContract.ValidPin(offer.Previous,out error)) { refusal = "previous-pin: " + error; return false; }
            return true;
        }
    }

    // Test-only contract witnesses for the remaining interfaces. They operate
    // on fixture-relative paths and in-memory bytes, never on production stores.
    sealed class FixtureRecoverySource : IRecoverySource {
        readonly ReliabilityFixture fx;
        readonly RecoveryManifest manifest;
        readonly Dictionary<string,byte[]> contents;
        readonly int failAt;

        internal FixtureRecoverySource(ReliabilityFixture fixture,RecoveryManifest value,Dictionary<string,byte[]> payloads,int failureIndex) {
            fx = fixture; manifest = value; contents = payloads; failAt = failureIndex;
        }
        public string Name { get { return "fixture-recovery-source"; } }
        public RecoveryScope Scope { get { return manifest.Scope; } }
        public RecoveryManifest Inspect(string artifact) { return manifest; }
        public IRecoveryTransaction Prepare(string artifact) { return new FixtureRecoveryTransaction(fx,manifest,contents,failAt); }
    }

    sealed class FixtureRecoveryTransaction : IRecoveryTransaction {
        readonly ReliabilityFixture fx;
        readonly RecoveryManifest manifest;
        readonly Dictionary<string,byte[]> contents;
        readonly int failAt;
        readonly List<KeyValuePair<string,byte[]>> before = new List<KeyValuePair<string,byte[]>>();
        bool applied;

        internal FixtureRecoveryTransaction(ReliabilityFixture fixture,RecoveryManifest value,Dictionary<string,byte[]> payloads,int failureIndex) {
            fx = fixture; manifest = value; contents = payloads; failAt = failureIndex;
            foreach (var entry in manifest.Entries) {
                string path = fx.Resolve(entry.Path);
                before.Add(new KeyValuePair<string,byte[]>(path,File.Exists(path) ? File.ReadAllBytes(path) : null));
            }
        }
        public bool Applied { get { return applied; } }
        public void Apply() {
            applied = true;
            for (int i = 0; i < manifest.Entries.Count; i++) {
                if (i == failAt) throw new IOException("fixture recovery failure at " + i);
                fx.WriteBytes(fx.Resolve(manifest.Entries[i].Path),contents[manifest.Entries[i].Path]);
            }
        }
        public void Commit() { applied = false; before.Clear(); }
        public void Rollback() {
            for (int i = before.Count - 1; i >= 0; i--) {
                var item = before[i];
                if (item.Value == null) { if (File.Exists(item.Key)) File.Delete(item.Key); }
                else { Directory.CreateDirectory(Path.GetDirectoryName(item.Key)); File.WriteAllBytes(item.Key,item.Value); }
            }
            applied = false;
        }
    }

    sealed class FixtureUpdateSource : IOfficialUpdateSource {
        internal OfficialUpdateOffer Offer;
        internal int Calls;
        public OfficialUpdateOffer Check(string addonId,string installedVersion) { Calls++; return Offer; }
    }

    static RecoveryManifest FromSettings(SettingsBackup.Manifest manifest) {
        var result = new RecoveryManifest { Format = manifest.format, Version = manifest.version, Scope = RecoveryScope.Settings,
            ScopeId = "launcher", CreatedUtc = manifest.created_at, Reason = manifest.reason, Label = manifest.label };
        if (manifest.entries != null)
            foreach (var entry in manifest.entries)
                if (entry != null) result.Entries.Add(new RecoveryEntry { Path = entry.path, Size = entry.size, Sha256 = entry.sha256 });
        return result;
    }

    static RecoveryManifest FromSaves(Coroq.Manifest manifest,string id) {
        var result = new RecoveryManifest { Format = "indica-save-archive", Version = manifest.format_version, Scope = RecoveryScope.SaveData,
            ScopeId = id, CreatedUtc = manifest.created_at, Reason = manifest.reason, Label = manifest.label };
        foreach (var file in manifest.files)
            result.Entries.Add(new RecoveryEntry { Path = file.path, Size = file.size, Sha256 = file.sha256 });
        return result;
    }

    internal static void Run(string root) {
        string storage = Environment.GetEnvironmentVariable("COROQ_LAUNCHER_STORAGE");
        try {
            Environment.SetEnvironmentVariable("COROQ_LAUNCHER_STORAGE","1");
            RunChecks(root);
        } finally {
            Environment.SetEnvironmentVariable("COROQ_LAUNCHER_STORAGE",storage);
        }
    }

    static void RunChecks(string root) {
        Need(!String.IsNullOrEmpty(root) && Path.IsPathRooted(root),"test root is rooted");
        string parent = Path.Combine(root,"reliability");
        Directory.CreateDirectory(parent);
        string sentinel = Path.Combine(parent,"sentinel.txt");
        File.WriteAllText(sentinel,"keep");
        string fixtureRoot;
        using (var fx = new ReliabilityFixture(parent,"case").Seed()) {
            fixtureRoot = fx.Root;
            Need(Files.Within(Files.Full(fx.Root),Files.Full(root)),"fixture root stays under the test root");
            Need(Files.Within(Files.Full(fx.Home),Files.Full(fx.Root)) && Files.Within(Files.Full(fx.Data),Files.Full(fx.Root))
                && Files.Within(Files.Full(fx.QolStore),Files.Full(fx.Local)),"fixture components stay under the fixture root");
            Need(Files.Names.Equals(Files.Full(fx.Prefs.ActiveData),Files.Full(fx.Data)),"fixture has no active player profile for save operations");

            bool escaped = false;
            try { fx.Resolve("../escape.txt"); } catch (ArgumentException) { escaped = true; }
            Need(escaped,"relative path outside the fixture is refused");
            bool outside = false;
            try { fx.Confine(sentinel); } catch (ArgumentException) { outside = true; }
            Need(outside,"absolute path outside the fixture is refused");

            string graphicsBefore = fx.ReadText(fx.Graphics(Game1));
            var baseline = fx.Digest(fx.Root);
            string baselineText = ReliabilityFixture.Text(baseline);
            fx.WriteText(fx.Graphics(Game1),graphicsBefore + "\n");
            var changed = fx.Digest(fx.Root);
            Need(ReliabilityFixture.Differences(baseline,changed).Contains("Roaming/Indica/games/" + Game1 + "/graphics.json",StringComparer.OrdinalIgnoreCase),
                "tree digest names a changed synthetic file");
            fx.WriteText(fx.Graphics(Game1),graphicsBefore);
            Need(String.Equals(fx.DigestText(fx.Root),baselineText,StringComparison.Ordinal),"tree digest returns after restoring bytes");

            var now = new DateTime(2026,12,26,12,0,0,DateTimeKind.Utc);
            var profile = PlayerProfiles.Create(fx.Prefs,fx.Home,"Fixture Player",PlayerProfiles.Player,null,null,now);
            fx.WriteText(Path.Combine(PlayerProfiles.DataIn(profile),"slot.bin"),"profile bytes\n");
            Need(Files.Within(Files.Full(profile.folder),Files.Full(fx.Root)),"player profile stays in the fixture root");
            string profileDigest = fx.DigestText(PlayerProfiles.Root(fx.Prefs));

            string settingsSnapshot = SettingsBackup.Write(fx.Home,fx.Prefs,"manual","fixture",fx.Local);
            SettingsBackup.Manifest stored;
            Need(SettingsBackup.Inspect(settingsSnapshot,out stored) && stored != null,"settings snapshot verifies");
            var settingsManifest = FromSettings(stored);
            string error;
            Need(ReliabilityContract.ValidManifest(settingsManifest,out error),"settings manifest maps to the shared contract: " + error);
            var paths = settingsManifest.Entries.Select(entry => entry.Path).ToList();
            Need(paths.Contains("roaming/settings") && paths.Contains("roaming/games/" + Game1 + "/graphics.json")
                && paths.Contains("roaming/games/" + Game1 + "/overlay.toml") && paths.Contains("roaming/presets/Fixture.json")
                && paths.Contains("roaming/keybinds/" + KeybindProfiles.FileName) && paths.Contains("local/qol/state.json")
                && paths.Contains("local/qol/live/Synthetic.ini") && paths.Contains("local/qol/parked/fairraces/FairRaces.ini")
                && paths.Contains("local/qol/native/Homestead/user-data.txt") && paths.Contains("local/mods/notes.txt"),
                "settings manifest covers synthetic settings, presets, keybinds, QoL config and mod notes");
            Need(!paths.Any(path => path.EndsWith(".dll",StringComparison.OrdinalIgnoreCase)),"settings manifest excludes payload binaries");
            Need(!paths.Any(path => path.IndexOf("/saves/",StringComparison.OrdinalIgnoreCase) >= 0 || path.EndsWith("/slot.bin",StringComparison.OrdinalIgnoreCase)),
                "settings manifest excludes saves and player profile data");
            var settingsEntry = settingsManifest.Entries.First(entry => entry.Path == "roaming/settings");
            Need(settingsEntry.Size == new FileInfo(fx.SettingsFile).Length
                && String.Equals(settingsEntry.Sha256,Sha(File.ReadAllBytes(fx.SettingsFile)),StringComparison.OrdinalIgnoreCase),
                "mapped settings entry matches live bytes");
            var homesteadPin = QolCatalog.BuiltInPin(Qol.HomesteadId);
            var archivePin = new RecoveryPin { Size = homesteadPin.AssetSize, Sha256 = homesteadPin.AssetSha256 };
            var runtimePin = new RecoveryPin { Size = homesteadPin.RuntimeDllSize, Sha256 = homesteadPin.RuntimeDllSha256 };
            Need(ReliabilityContract.ValidPin(archivePin,out error) && ReliabilityContract.ValidPin(runtimePin,out error),
                "built-in Homestead archive/runtime pins map to the shared pin contract");

            string settingsBefore = fx.ReadText(fx.SettingsFile);
            byte[] nativeBefore = File.ReadAllBytes(Path.Combine(fx.QolStore,"native","homestead.dll"));
            fx.Prefs.language = "fr";
            fx.Prefs.Write(fx.Home);
            fx.WriteText(fx.Graphics(Game1),"{\"upscaler\":\"fsr\",\"version\":1}\n");
            fx.WriteText(Path.Combine(fx.QolStore,"live","Synthetic.ini"),"enabled=0\n");
            fx.WriteText(Path.Combine(fx.QolStore,"parked","fairraces","FairRaces.ini"),"user=changed\n");
            fx.WriteText(Path.Combine(fx.ModsFolder,"notes.txt"),"mods=0\n");
            fx.WriteText(Path.Combine(fx.PresetsFolder,"Added.json"),"{\"added\":true}\n");
            fx.WriteText(Path.Combine(fx.ModsFolder,"added.txt"),"added\n");
            var restored = SettingsBackup.Restore(fx.Home,fx.Prefs,settingsSnapshot,fx.Local);
            Need(restored != null && restored.language == "en","settings restore reloads the baseline preferences");
            Need(fx.ReadText(fx.SettingsFile) == settingsBefore,"settings bytes match the snapshot again");
            Need(fx.ReadText(fx.Graphics(Game1)) == graphicsBefore,"game graphics bytes match the snapshot again");
            Need(fx.ReadText(Path.Combine(fx.QolStore,"live","Synthetic.ini")) == "enabled=1\n"
                && fx.ReadText(Path.Combine(fx.QolStore,"parked","fairraces","FairRaces.ini")) == "user=kept\n",
                "QoL live and parked configuration restored");
            Need(fx.ReadText(Path.Combine(fx.ModsFolder,"notes.txt")) == "mods=1\n","mods note restored");
            Need(File.ReadAllBytes(Path.Combine(fx.QolStore,"native","homestead.dll")).SequenceEqual(nativeBefore),"payload binary untouched by settings restore");
            Need(fx.DigestText(PlayerProfiles.Root(fx.Prefs)) == profileDigest,"player profile data untouched by settings restore");
            Need(restored.profiles != null && restored.profiles.Any(p => p.id == profile.id && p.name == "Fixture Player"),"profile record restored");
            Need(SettingsBackup.List(fx.Home).Any(item => item.Valid && item.Reason == "beforeRestore"),"beforeRestore snapshot kept");
            Need(File.Exists(Path.Combine(fx.PresetsFolder,"Added.json")) && File.Exists(Path.Combine(fx.ModsFolder,"added.txt")),
                "post-snapshot additions remain (restore is additive, no implicit purge)");

            var bad = FromSettings(stored);
            bad.Entries[0].Path = "../escape";
            Need(!ReliabilityContract.ValidManifest(bad,out error),"contract refuses an escaping manifest path");
            bad = FromSettings(stored);
            bad.Entries[0].Path = bad.Entries[0].Path.Replace('/','\\');
            Need(!ReliabilityContract.ValidManifest(bad,out error),"contract refuses a backslash manifest path");
            bad = FromSettings(stored);
            bad.Entries.Add(new RecoveryEntry { Path = bad.Entries[0].Path.ToUpperInvariant(), Size = bad.Entries[0].Size, Sha256 = bad.Entries[0].Sha256 });
            Need(!ReliabilityContract.ValidManifest(bad,out error),"contract refuses duplicate paths differing only by case");
            bad = FromSettings(stored);
            bad.Entries[0].Sha256 = new string('g',64);
            Need(!ReliabilityContract.ValidManifest(bad,out error),"contract refuses an invalid SHA-256");
            bad = FromSettings(stored);
            bad.Scope = (RecoveryScope)999;
            Need(!ReliabilityContract.ValidManifest(bad,out error),"contract refuses an unknown scope");
            bad = FromSettings(stored);
            bad.Entries.Add(new RecoveryEntry { Path = "roaming/settings/child", Size = 1, Sha256 = new string('a',64) });
            Need(!ReliabilityContract.ValidManifest(bad,out error),"contract refuses a file and folder sharing a name");
            var badPin = new RecoveryPin { Size = -1, Sha256 = new string('a',64) };
            Need(!ReliabilityContract.ValidPin(badPin,out error),"contract refuses a negative pin size");
            badPin.Size = 1; badPin.Sha256 = "abc";
            Need(!ReliabilityContract.ValidPin(badPin,out error),"contract refuses a short pin SHA-256");

            string saveBaseline = fx.DigestText(fx.Data);
            string saveSnapshot = Archives.Write(fx.Data,fx.History,"fixture-build","manual","fixture");
            Need(fx.DigestText(fx.Data) == saveBaseline,"Archives.Write leaves live synthetic saves untouched");
            Coroq.Manifest savedInfo = Archives.Inspect(saveSnapshot,null);
            var saveManifest = FromSaves(savedInfo,"fixture");
            Need(ReliabilityContract.ValidManifest(saveManifest,out error),"save archive maps to the shared contract: " + error);
            Need(saveManifest.Scope == RecoveryScope.SaveData && saveManifest.Entries.Count > 0
                && saveManifest.Entries.Any(entry => entry.Path.IndexOf("/saves/",StringComparison.OrdinalIgnoreCase) >= 0),
                "save manifest entries describe the synthetic save tree");
            Archives.Pin(fx.History,saveSnapshot,true);
            Need(Archives.Pinned(fx.History).Contains(Path.GetFileName(saveSnapshot)),"save snapshot pin is recorded");
            fx.WriteText(Path.Combine(fx.Data,"added.txt"),"later");
            SaveChecks.Save(fx.SaveProvider,"SARC0099","Later Harbor",1,1024,3);
            Need(fx.DigestText(fx.Data) != saveBaseline,"live synthetic save tree changed after mutation");
            Archives.Restore(saveSnapshot,fx.Prefs,fx.History,"fixture-build");
            Need(fx.DigestText(fx.Data) == saveBaseline,"Archives.Restore puts the exact synthetic save tree back");
            var saveHistory = Archives.History(fx.History);
            Need(saveHistory.Any(item => !item.Damaged && item.Info != null && item.Info.reason == "beforeRestore"),"save beforeRestore snapshot is kept");
            Need(saveHistory.Any(item => !item.Damaged && Files.Names.Equals(Files.Full(item.Path),Files.Full(saveSnapshot))),"restore keeps the source snapshot");
            string exported = Path.Combine(fx.Root,"exported-save.zip");
            Archives.Export(saveSnapshot,exported);
            Coroq.Manifest exportedInfo = Archives.Inspect(exported,null);
            Need(exportedInfo.files.Count == savedInfo.files.Count && exportedInfo.files.All(file =>
                savedInfo.files.Any(was => was.path == file.path && was.sha256 == file.sha256)),"save export keeps verified files");

            string config = Path.Combine(fx.Root,"config");
            fx.WriteText(Path.Combine(config,"a.txt"),"old-a\n");
            fx.WriteText(Path.Combine(config,"b.txt"),"old-b\n");
            string configBefore = fx.DigestText(config);
            byte[] newA = Encoding.UTF8.GetBytes("new-a\n"), newB = Encoding.UTF8.GetBytes("new-b\n");
            var recoveryManifest = new RecoveryManifest { Format = "fixture-recovery", Version = 1, Scope = RecoveryScope.Settings,
                ScopeId = "config", CreatedUtc = DateTime.UtcNow.ToString("o"), Reason = "fixture", Label = "fixture" };
            recoveryManifest.Entries.Add(new RecoveryEntry { Path = "config/a.txt", Size = newA.Length, Sha256 = Sha(newA) });
            recoveryManifest.Entries.Add(new RecoveryEntry { Path = "config/b.txt", Size = newB.Length, Sha256 = Sha(newB) });
            Need(ReliabilityContract.ValidManifest(recoveryManifest,out error),"fixture recovery manifest is valid: " + error);
            var payloads = new Dictionary<string,byte[]>(StringComparer.OrdinalIgnoreCase) { { "config/a.txt",newA }, { "config/b.txt",newB } };
            var recoverySource = new FixtureRecoverySource(fx,recoveryManifest,payloads,1);
            Need(recoverySource.Name == "fixture-recovery-source" && recoverySource.Scope == RecoveryScope.Settings
                && recoverySource.Inspect("fixture") == recoveryManifest,"recovery source inspects read-only metadata");
            var failedApply = recoverySource.Prepare("fixture");
            Need(!failedApply.Applied && fx.DigestText(config) == configBefore,"prepare captures state without mutating files");
            bool applyFailed = false;
            try { failedApply.Apply(); } catch (IOException) { applyFailed = true; }
            Need(applyFailed && failedApply.Applied && fx.DigestText(config) != configBefore,"fixture apply fails after its first partial write");
            failedApply.Rollback();
            Need(!failedApply.Applied && fx.DigestText(config) == configBefore,"recovery transaction rollback restores pre-apply bytes");
            var okApply = new FixtureRecoverySource(fx,recoveryManifest,payloads,-1).Prepare("fixture");
            okApply.Apply();
            okApply.Commit();
            Need(!okApply.Applied && fx.ReadText(Path.Combine(config,"a.txt")) == "new-a\n"
                && fx.ReadText(Path.Combine(config,"b.txt")) == "new-b\n","recovery transaction commit keeps applied bytes");

            byte[] payload = Encoding.UTF8.GetBytes("synthetic official release archive");
            byte[] previous = Encoding.UTF8.GetBytes("synthetic installed release archive");
            var offer = new OfficialUpdateOffer {
                AddonId = "synthetic.homestead", Name = "Synthetic Mod", InstalledVersion = "0.4.0", OfficialVersion = "0.4.1",
                SourceUrl = "https://example.invalid/official", LicenseName = "Synthetic license",
                Archive = new RecoveryPin { Size = payload.Length, Sha256 = Sha(payload) },
                Previous = new RecoveryPin { Size = previous.Length, Sha256 = Sha(previous) },
                ProvenanceVerified = true, LicenseVerified = true, Compatible = true, Enabled = true, State = UpdateOfferState.Available
            };
            string beforeOfferCheck = fx.DigestText(fx.Root);
            var updateSource = new FixtureUpdateSource { Offer = offer };
            Need(updateSource.Calls == 0 && updateSource.Check("synthetic.homestead","0.4.0") == offer
                && updateSource.Calls == 1 && fx.DigestText(fx.Root) == beforeOfferCheck,"official update source check returns read-only metadata");
            var gate = new FixtureUpdateGate();
            string refusal;
            Need(gate.Allow(offer,true,out refusal),"verified, confirmed offer passes the gate: " + refusal);
            Need(!gate.Allow(offer,false,out refusal) && refusal == "user-confirmation-required","update requires explicit confirmation");
            offer.Enabled = false;
            Need(!gate.Allow(offer,true,out refusal) && refusal == "disabled-mod-preserved","disabled add-on is never updated");
            offer.Enabled = true; offer.State = UpdateOfferState.Blocked;
            Need(!gate.Allow(offer,true,out refusal) && refusal == "no-available-update","blocked offer is refused");
            offer.State = UpdateOfferState.Available; offer.Compatible = false;
            Need(!gate.Allow(offer,true,out refusal) && refusal == "compatibility-blocked","incompatible offer is refused");
            offer.Compatible = true; offer.ProvenanceVerified = false;
            Need(!gate.Allow(offer,true,out refusal) && refusal == "provenance-unverified","unverified provenance is refused");
            offer.ProvenanceVerified = true; offer.LicenseVerified = false;
            Need(!gate.Allow(offer,true,out refusal) && refusal == "license-unverified","unverified license is refused");
            offer.LicenseVerified = true; string archiveSha = offer.Archive.Sha256; long archiveSize = offer.Archive.Size;
            offer.Archive.Sha256 = "bad";
            Need(!gate.Allow(offer,true,out refusal) && refusal.StartsWith("archive-pin:",StringComparison.Ordinal),"invalid archive pin is refused");
            offer.Archive.Sha256 = archiveSha; offer.Archive.Size = archiveSize; offer.Previous = null;
            Need(!gate.Allow(offer,true,out refusal) && refusal.StartsWith("previous-pin:",StringComparison.Ordinal),"missing retained previous pin is refused");

            var conflictPrefs = new Preferences();
            conflictPrefs.mods.Add("homestead.dll");
            Need(QolStore.Conflict(Qol.HomesteadId,conflictPrefs) == "homestead.dll","existing QoL gate detects a native basename conflict");
            Need(QolStore.Conflict(Qol.HomesteadId,new Preferences()) == null,"existing QoL gate accepts a clean preference list");
        }
        Need(!Directory.Exists(fixtureRoot),"fixture root is removed by Dispose");
        Need(File.Exists(sentinel) && File.ReadAllText(sentinel) == "keep","fixture cleanup leaves its parent intact");
        Console.WriteLine("reliabilityFixture: isolated synthetic fixture and SHA-256 digest; settings manifest contract (profile/QoL/presets/keybinds/mods, binaries and saves excluded) with restore + beforeRestore + additive additions; save archive contract, restore, beforeRestore, pin and export; recovery source/transaction prepare/apply/rollback/commit witness incl. partial-write rollback; Homestead pins; read-only official-update source and gate (confirmation, enabled, provenance, license, compatibility, archive/previous pins); existing QoL basename conflict checked");
    }
}
}
