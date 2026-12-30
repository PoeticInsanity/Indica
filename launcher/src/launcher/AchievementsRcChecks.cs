// Copyright (C) 2026 the Coroq contributors and Indica contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;

namespace Coroq {
// Offline RC1 achievement checks: RC default-on + opt-outs, embedded sound
// bytes and test-build silence, existing-save detection (storage/settings/
// unknown fail-safe), fresh-game seed + delayed first 100, imported/existing
// quiet catch-up and restart, duplicates and sound dispatch gating. Synthetic
// disposable temp fixtures only; no game, audio output, UI, network or live data.
internal static class AchievementsRcChecks {
    static int cases;

    static void Need(bool ok,string what) {
        if (!ok) throw new InvalidOperationException("achievementsRc: " + what);
    }

    static ReliabilityFixture Fixture(string parent,string name) {
        return new ReliabilityFixture(parent,name + "-" + (++cases).ToString(CultureInfo.InvariantCulture));
    }

    static string Utc(DateTime value) {
        return value.ToUniversalTime().ToString("yyyy-MM-dd'T'HH:mm:ss'Z'",CultureInfo.InvariantCulture);
    }

    static string Quote(string text) {
        return Files.Json.Serialize(text);
    }

    static string PendingJson(string session,long sequence,int achievement,int percent,string observed) {
        string seq = sequence.ToString(CultureInfo.InvariantCulture);
        return "{\"schema\":1,\"event_id\":" + Quote(session + "-" + seq) + ",\"session_id\":" + Quote(session)
            + ",\"title_id\":" + Quote(AchievementsModel.TitleId) + ",\"achievement_id\":" + achievement.ToString(CultureInfo.InvariantCulture)
            + ",\"percent\":" + percent.ToString(CultureInfo.InvariantCulture)
            + ",\"observed_at_utc\":" + Quote(observed) + ",\"sequence\":" + seq
            + ",\"source\":" + Quote(AchievementsModel.SourceEngineLocal) + "}";
    }

    static string WritePending(string bridge,string session,long sequence,int achievement,int percent,string observed) {
        string pending = Path.Combine(bridge,"pending");
        Directory.CreateDirectory(pending);
        string path = Path.Combine(pending,session + "-" + sequence.ToString(CultureInfo.InvariantCulture) + ".json");
        File.WriteAllText(path,PendingJson(session,sequence,achievement,percent,observed),new UTF8Encoding(false));
        return path;
    }

    static void WritePendingRaw(string bridge,string name,string json) {
        string pending = Path.Combine(bridge,"pending");
        Directory.CreateDirectory(pending);
        File.WriteAllText(Path.Combine(pending,name),json,new UTF8Encoding(false));
    }

    static Dictionary<string,object> ReadAcks(string bridge) {
        string path = Path.Combine(bridge,"acks","acks.json");
        Need(File.Exists(path),"ack ledger exists");
        Dictionary<string,object> doc = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path,Encoding.UTF8));
        Need(doc != null && doc.ContainsKey("acks"),"ack ledger has acks");
        return doc;
    }

    static bool AckUnlock(string bridge,string eventId) {
        Dictionary<string,object> doc = ReadAcks(bridge);
        IList acks = doc["acks"] as IList;
        Need(acks != null,"ack ledger acks is an array");
        foreach (object raw in acks) {
            Dictionary<string,object> entry = raw as Dictionary<string,object>;
            if (entry == null) continue;
            if (!String.Equals(entry["event_id"] as string,eventId,StringComparison.Ordinal)) continue;
            return entry["unlock"] is bool && (bool)entry["unlock"];
        }
        throw new InvalidOperationException("achievementsRc: ack not found: " + eventId);
    }

    static string Sha256Hex(byte[] bytes) {
        using (SHA256 sha = SHA256.Create()) {
            byte[] hash = sha.ComputeHash(bytes);
            var text = new StringBuilder(hash.Length * 2);
            for (int i = 0; i < hash.Length; i++) text.Append(hash[i].ToString("x2",CultureInfo.InvariantCulture));
            return text.ToString();
        }
    }

    static string NewSession(ReliabilityFixture fx,out ProcessStartInfo start) {
        var command = new ProcessStartInfo("coroq-cli.exe","play") { UseShellExecute = false,CreateNoWindow = true };
        AchievementsIntegration.ConfigureLaunch(command,fx.Prefs,fx.Home);
        start = command;
        string session = command.EnvironmentVariables["COROQ_ACHIEVEMENTS_SESSION"];
        Need(command.EnvironmentVariables["COROQ_ACHIEVEMENTS"] == "1"
            && AchievementsIntegration.IsBridgeSession(session)
            && String.Equals(AchievementsIntegration.ActiveSession,session,StringComparison.Ordinal),
            "launch configures engine gate/session and active sound session");
        return session;
    }

    static void GateAndEmbedded(string parent) {
        string gateVar = AchievementsUiHost.GateVariable;
        string gate = Environment.GetEnvironmentVariable(gateVar);
        using (var fx = Fixture(parent,"rc-gate")) {
            Environment.SetEnvironmentVariable(gateVar,null);
            Need(Product.Version != null && Product.Version.IndexOf("-rc.",StringComparison.OrdinalIgnoreCase) >= 0
                && AchievementsUiHost.RcBuild && AchievementsUiHost.DefaultOn,"RC test build carries a -rc.N version and defaults on (" + Product.Version + ")");
            Need(String.Equals(Product.ForDisplay(Product.Version),"0.4.0 RC.1",StringComparison.Ordinal),
                "RC1 display version is 0.4.0 RC.1 (" + Product.ForDisplay(Product.Version) + ")");
            var prefs = fx.Prefs;
            Need(AchievementsUiHost.GateOn && AchievementsUiHost.Enabled(prefs) && AchievementsUiHost.NoticesEnabled(prefs),
                "RC default-on enables achievements and notices with no environment variable");
            var optedOut = new Preferences { data = fx.Data, cache = fx.Cache, achievementsOff = true };
            var noticesOff = new Preferences { data = fx.Data, cache = fx.Cache, achievementNoticesOff = true };
            Need(!AchievementsUiHost.Enabled(optedOut) && !AchievementsUiHost.NoticesEnabled(optedOut),
                "persisted achievements opt-out is honored by default");
            Need(AchievementsUiHost.Enabled(noticesOff) && !AchievementsUiHost.NoticesEnabled(noticesOff),
                "persisted notices opt-out leaves achievements on and suppresses notices/sound");

            ProcessStartInfo start;
            string session = NewSession(fx,out start);
            Need(!start.EnvironmentVariables.ContainsKey("COROQ_ACHIEVEMENT_NOTICES"),
                "default RC launch leaves engine notices enabled (no opt-out env)");
            Need(AchievementsIntegration.ActiveSession == session,"active session tracks the launch");

            var command = new ProcessStartInfo("coroq-cli.exe","play") { UseShellExecute = false,CreateNoWindow = true };
            AchievementsIntegration.ConfigureLaunch(command,noticesOff,fx.Home);
            Need(command.EnvironmentVariables["COROQ_ACHIEVEMENTS"] == "1"
                && command.EnvironmentVariables["COROQ_ACHIEVEMENT_NOTICES"] == "0",
                "notices opt-out passes COROQ_ACHIEVEMENT_NOTICES=0 while keeping achievements on");
            AchievementsIntegration.ConfigureLaunch(command,optedOut,fx.Home);
            Need(!command.EnvironmentVariables.ContainsKey("COROQ_ACHIEVEMENTS")
                && !command.EnvironmentVariables.ContainsKey("COROQ_ACHIEVEMENTS_SESSION")
                && !command.EnvironmentVariables.ContainsKey("COROQ_ACHIEVEMENT_NOTICES")
                && AchievementsIntegration.ActiveSession == null,
                "achievements opt-out strips engine env and clears active sound session");

            Environment.SetEnvironmentVariable(gateVar,"0");
            Need(!AchievementsUiHost.Enabled(prefs) && !AchievementsUiHost.NoticesEnabled(prefs),
                "env 0 explicitly opts out even on the RC default-on build");
            AchievementsIntegration.ConfigureLaunch(command,prefs,fx.Home);
            Need(!command.EnvironmentVariables.ContainsKey("COROQ_ACHIEVEMENTS") && AchievementsIntegration.ActiveSession == null,
                "env 0 launch carries no achievements env or active sound session");
            Environment.SetEnvironmentVariable(gateVar,"1");
            Need(AchievementsUiHost.Enabled(prefs) && AchievementsUiHost.NoticesEnabled(prefs),
                "env 1 keeps force-enable development/test semantics");
            Environment.SetEnvironmentVariable(gateVar,null);

            AchievementUnlockSound.ResetForTests();
            Need(AchievementUnlockSound.Player == null,"test build never enables real audio output");
            byte[] bytes = AchievementUnlockSound.EmbeddedBytes();
            Need(bytes != null && bytes.Length == AchievementUnlockSound.ExpectedSize
                && bytes.Length == 20826
                && String.Equals(Sha256Hex(bytes),AchievementUnlockSound.ExpectedSha256,StringComparison.Ordinal)
                && String.Equals(AchievementUnlockSound.ExpectedSha256,"fc91ac82495869b191e70a3bf555f7f5b44ef63704da0bae4106414bb1f40bae",StringComparison.Ordinal),
                "launcher resource carries the exact 20,826-byte supplied MP3 (SHA-256 fc91ac82...)");
            Need(String.Equals(AchievementUnlockSound.ResourceName,"indica-achievement-unlock.mp3",StringComparison.Ordinal),
                "embedded resource name is stable");
            AchievementsIntegration.ActiveSession = "rc-resource-session";
            Need(!AchievementUnlockSound.OnUnlock(prefs,"rc-resource-session","rc-resource-event"),
                "test build default player is silent and does not mark the event played");
            var played = new List<byte[]>();
            AchievementUnlockSound.Player = delegate(byte[] data) { played.Add(data); };
            Need(AchievementUnlockSound.OnUnlock(prefs,"rc-resource-session","rc-resource-event") && played.Count == 1
                && ReferenceEquals(played[0],bytes),
                "injected player receives the verified embedded bytes");
            Need(!AchievementUnlockSound.OnUnlock(prefs,"rc-resource-session","rc-resource-event") && played.Count == 1,
                "same event id never dispatches sound twice");
        }
        Environment.SetEnvironmentVariable(gateVar,gate);
        AchievementsIntegration.ActiveSession = null;
        AchievementUnlockSound.ResetForTests();
    }

    static void SavePresenceCases(string parent) {
        using (var fx = Fixture(parent,"save-presence")) {
            Need(AchievementsSession.Check(fx.Data) == AchievementSavePresence.Absent,"empty profile data has no existing save");
            string title = Path.Combine(fx.Data,"4F1A22C0");
            Directory.CreateDirectory(Path.Combine(title,"storage","cache"));
            File.WriteAllText(Path.Combine(title,"storage","cache","item"),"storage");
            Need(AchievementsSession.Check(fx.Data) == AchievementSavePresence.Absent,"storage-only data is not an existing save");
            string config = Path.Combine(title,"saves",SaveFiles.User,"00000000-0000-0000-0000-00004f1a22c0");
            string settings = Path.Combine(config,"SettingsProfileSettings~0123456789abcdef","v1");
            Directory.CreateDirectory(settings);
            File.WriteAllText(Path.Combine(settings,"0"),"settings");
            Need(AchievementsSession.Check(fx.Data) == AchievementSavePresence.Absent,"settings-only container is not an existing save");
            Directory.CreateDirectory(Path.Combine(config,"NotAContainer"));
            Directory.CreateDirectory(Path.Combine(config,"Player~short"));
            Directory.CreateDirectory(Path.Combine(config,"Player~zzzzzzzzzzzzzzzz"));
            File.WriteAllText(Path.Combine(config,"Player~0123456789abcdef"),"not a directory");
            Need(AchievementsSession.Check(fx.Data) == AchievementSavePresence.Absent,"non-container entries and files are ignored");
            string container = SaveChecks.Save(fx.SaveProvider,"SARC0000","Harbor",1,4096,1);
            Need(Directory.Exists(container),"fixture made a real save container");
            Need(AchievementsSession.Check(fx.Data) == AchievementSavePresence.Present
                && AchievementsSession.ExistingSaveForStart(fx.Data),"real save container is detected as an existing save");
        }
        using (var fx = Fixture(parent,"save-presence-arbitrary")) {
            string config = Path.Combine(fx.Data,"7952987A","saves",SaveFiles.User,"00000000-0000-0000-0000-00007952987a");
            Directory.CreateDirectory(Path.Combine(config,"Player~333dc56ddffd8ea0","v1"));
            Need(AchievementsSession.Check(fx.Data) == AchievementSavePresence.Present,"native-style container suffix under another valid title/user/config is detected");
        }
        using (var fx = Fixture(parent,"save-presence-settings-any")) {
            string config = Path.Combine(fx.Data,"4F1A22C0","saves",SaveFiles.User,"00000000-0000-0000-0000-00004f1a22c0");
            Directory.CreateDirectory(Path.Combine(config,"settingsprofilesettings~0123456789abcdef"));
            Need(AchievementsSession.Check(fx.Data) == AchievementSavePresence.Absent,"settings containers are ignored regardless of prefix case");
        }
        using (var fx = Fixture(parent,"save-presence-errors")) {
            string title = Path.Combine(fx.Data,"4F1A22C0");
            Directory.CreateDirectory(title);
            File.WriteAllText(Path.Combine(title,"saves"),"not a directory");
            Need(AchievementsSession.Check(fx.Data) == AchievementSavePresence.Unknown
                && AchievementsSession.ExistingSaveForStart(fx.Data),"saves path that is a file fails safe to existing-save quiet sync");
            string fileData = Path.Combine(fx.Root,"data-file");
            File.WriteAllText(fileData,"file");
            Need(AchievementsSession.Check(fileData) == AchievementSavePresence.Unknown
                && AchievementsSession.ExistingSaveForStart(fileData),"active data path that is a file fails safe to quiet sync");
            Need(AchievementsSession.Check(Path.Combine(fx.Root,"missing-data")) == AchievementSavePresence.Absent,
                "missing active data folder is a genuine new game");
            Need(AchievementsSession.Check(null) == AchievementSavePresence.Unknown
                && AchievementsSession.Check("  ") == AchievementSavePresence.Unknown,
                "missing data path string fails safe to quiet sync");
            AchievementsSession.Probe = delegate(string folder) { return AchievementSavePresence.Unknown; };
            Need(AchievementsSession.ExistingSaveForStart(fx.Data),"unknown save probe keeps quiet sync");
            AchievementsSession.Probe = delegate(string folder) { throw new IOException("injected save probe failure"); };
            Need(AchievementsSession.ExistingSaveForStart(fx.Data),"save probe failure keeps quiet sync");
            AchievementsSession.Probe = null;
        }
    }

    static void FreshGameFlow(string parent) {
        string gateVar = AchievementsUiHost.GateVariable;
        string gate = Environment.GetEnvironmentVariable(gateVar);
        AchievementCatalog catalog = AchievementsCatalogProvider.Create();
        var played = new List<byte[]>();
        try {
            Environment.SetEnvironmentVariable(gateVar,null);
            AchievementsIntegration.ActiveSession = null;
            AchievementUnlockSound.ResetForTests();
            AchievementUnlockSound.Player = delegate(byte[] bytes) { played.Add(bytes); };
            using (var fx = Fixture(parent,"fresh-flow")) {
                string storePath = AchievementsStore.PathFor(fx.Home,fx.Prefs);
                Need(!File.Exists(storePath),"fresh profile begins without an achievements store");
                Need(AchievementsIntegration.BeginSession(fx.Home,fx.Prefs),"fresh game seeds the quiet-catch-up skip");
                AchievementSnapshot snap = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
                Need(snap.Healthy && snap.Status == AchievementStoreStatus.Ok && snap.SeededQuietImport
                    && snap.QuietWindowStartedAtUtc == null && snap.Entries.Count == 0 && snap.UpdatedAtUtc != null,
                    "fresh seed persists seeded=true, clears the quiet window and invents no progress");
                byte[] seededBytes = File.ReadAllBytes(storePath);
                Need(!AchievementsIntegration.BeginSession(fx.Home,fx.Prefs) && File.ReadAllBytes(storePath).SequenceEqual(seededBytes),
                    "fresh seed is idempotent and does not rewrite the store");

                ProcessStartInfo start;
                string session = NewSession(fx,out start);
                string bridge = AchievementsBridge.DirFor(fx.Home,fx.Prefs);
                DateTime t0 = new DateTime(2026,12,30,10,0,0,DateTimeKind.Utc);

                WritePending(bridge,session,1,13,34,Utc(t0.AddSeconds(3180)));
                WritePending(bridge,session,2,34,74,Utc(t0.AddSeconds(3181)));
                WritePending(bridge,session,3,41,7,Utc(t0.AddSeconds(3182)));
                AchievementBridgePumpResult result = AchievementsBridge.Pump(fx.Home,fx.Prefs,catalog,t0.AddSeconds(3183));
                Need(result.PendingSeen == 3 && result.Persisted == 3 && result.AcksWritten == 3 && result.Error == null && played.Count == 0,
                    "delayed partial reports persist without sound or unlocks");
                snap = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
                Need(snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == null
                    && snap.Entries.Values.All(e => e.UnlockedAtUtc == null && e.Percent < 100),
                    "fresh seed stays seeded across delayed partial reports");

                string firstObserved = Utc(t0.AddSeconds(3184));
                string firstPending = WritePending(bridge,session,4,1,100,firstObserved);
                result = AchievementsBridge.Pump(fx.Home,fx.Prefs,catalog,t0.AddSeconds(3185));
                Need(result.Persisted == 1 && result.Ignored == 0 && result.AcksWritten == 1 && result.Error == null,
                    "delayed first report at 100 persists and acks once");
                Need(!File.Exists(firstPending) && AckUnlock(bridge,session + "-4"),
                    "fresh first-100 pending removed after durable unlock ack");
                snap = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
                Need(snap.SeededQuietImport && snap.Entries[1].Percent == 100 && snap.Entries[1].UnlockedAtUtc == firstObserved,
                    "fresh delayed first 100 records its honest observed unlock date");
                Need(played.Count == 1 && played[0].Length == 20826
                    && String.Equals(Sha256Hex(played[0]),AchievementUnlockSound.ExpectedSha256,StringComparison.Ordinal),
                    "first live unlock dispatches the exact embedded sound asynchronously once");
                byte[] unlockedBytes = File.ReadAllBytes(storePath);

                WritePending(bridge,session,4,1,100,firstObserved);
                result = AchievementsBridge.Pump(fx.Home,fx.Prefs,catalog,t0.AddSeconds(3186));
                Need(result.Persisted == 0 && result.Ignored == 1 && result.AcksWritten == 0 && result.Error == null && played.Count == 1,
                    "replayed unlock event is ignored and stays silent");
                Need(File.ReadAllBytes(storePath).SequenceEqual(unlockedBytes),"replayed unlock leaves store byte-identical");

                WritePending(bridge,session,5,1,100,Utc(t0.AddSeconds(3187)));
                result = AchievementsBridge.Pump(fx.Home,fx.Prefs,catalog,t0.AddSeconds(3188));
                Need(result.Persisted == 0 && result.Ignored == 1 && result.AcksWritten == 1 && result.Error == null
                    && played.Count == 1 && !AckUnlock(bridge,session + "-5") && File.Exists(Path.Combine(bridge,"acks","acks.json")),
                    "duplicate 100 with a new event id acks ignored without sound");
                Need(File.ReadAllBytes(storePath).SequenceEqual(unlockedBytes),"duplicate 100 leaves store byte-identical");

                SaveChecks.Save(fx.SaveProvider,"SARC0000","Harbor",1,4096,1);
                byte[] beforeRestart = File.ReadAllBytes(storePath);
                Need(!AchievementsIntegration.BeginSession(fx.Home,fx.Prefs)
                    && File.ReadAllBytes(storePath).SequenceEqual(beforeRestart),
                    "restart with a now-existing save preserves the persisted seed and bytes");
                snap = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
                Need(snap.SeededQuietImport && snap.Entries[1].UnlockedAtUtc == firstObserved,
                    "restart preserves the seeded flag and earlier unlock date");

                ProcessStartInfo start2;
                string session2 = NewSession(fx,out start2);
                Need(session2 != session,"restart launch gets a fresh active sound session");

                WritePending(bridge,session,8,1,100,Utc(t0.AddSeconds(3190)));
                result = AchievementsBridge.Pump(fx.Home,fx.Prefs,catalog,t0.AddSeconds(3191));
                Need(result.Persisted == 0 && result.Ignored == 1 && result.AcksWritten == 1 && played.Count == 1,
                    "stale-session duplicate stays ignored and silent after restart");

                string nextObserved = Utc(t0.AddSeconds(3192));
                WritePending(bridge,session2,9,2,100,nextObserved);
                result = AchievementsBridge.Pump(fx.Home,fx.Prefs,catalog,t0.AddSeconds(3193));
                Need(result.Persisted == 1 && result.AcksWritten == 1 && result.Error == null && AckUnlock(bridge,session2 + "-9"),
                    "restart with a real save still dates and acks a new unlock");
                snap = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
                Need(snap.Entries[2].UnlockedAtUtc == nextObserved && snap.SeededQuietImport,"new unlock after restart keeps honest date and seeded state");
                Need(played.Count == 2,"new unlock after restart dispatches the embedded sound exactly once more");
                Need(!File.ReadAllBytes(storePath).SequenceEqual(beforeRestart),"new unlock changed persisted progress");
            }
        } finally {
            Environment.SetEnvironmentVariable(gateVar,gate);
            AchievementsIntegration.ActiveSession = null;
            AchievementUnlockSound.ResetForTests();
        }
    }

    static void ImportedQuietFlow(string parent) {
        string gateVar = AchievementsUiHost.GateVariable;
        string gate = Environment.GetEnvironmentVariable(gateVar);
        AchievementCatalog catalog = AchievementsCatalogProvider.Create();
        try {
            Environment.SetEnvironmentVariable(gateVar,null);
            using (var fx = Fixture(parent,"imported-quiet")) {
                SaveChecks.Save(fx.SaveProvider,"SARC0000","Harbor",1,4096,1);
                string storePath = AchievementsStore.PathFor(fx.Home,fx.Prefs);
                Need(!File.Exists(storePath),"imported/existing save begins without an achievements store");
                Need(!AchievementsIntegration.BeginSession(fx.Home,fx.Prefs) && !File.Exists(storePath),
                    "existing/imported save does not seed fresh-game catch-up skip");
                AchievementsIntegration.ActiveSession = null;
                AchievementUnlockSound.ResetForTests();
                var played = new List<byte[]>();
                AchievementUnlockSound.Player = delegate(byte[] bytes) { played.Add(bytes); };
                ProcessStartInfo start;
                string session = NewSession(fx,out start);
                string bridge = AchievementsBridge.DirFor(fx.Home,fx.Prefs);
                DateTime t0 = new DateTime(2026,12,30,11,0,0,DateTimeKind.Utc);

                WritePending(bridge,session,1,1,50,Utc(t0));
                AchievementBridgePumpResult result = AchievementsBridge.Pump(fx.Home,fx.Prefs,catalog,t0);
                AchievementSnapshot snap = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
                Need(result.Persisted == 1 && result.Error == null && !snap.SeededQuietImport
                    && snap.QuietWindowStartedAtUtc == Utc(t0) && snap.Entries[1].Percent == 50,
                    "first existing-save report starts the 60s quiet window");
                byte[] quietBytes = File.ReadAllBytes(storePath);

                Need(!AchievementsIntegration.BeginSession(fx.Home,fx.Prefs)
                    && File.ReadAllBytes(storePath).SequenceEqual(quietBytes),
                    "existing-save restart keeps the quiet marker bytes untouched");
                ProcessStartInfo start2;
                string session2 = NewSession(fx,out start2);

                WritePending(bridge,session2,2,1,100,Utc(t0.AddSeconds(10)));
                result = AchievementsBridge.Pump(fx.Home,fx.Prefs,catalog,t0.AddSeconds(10));
                snap = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
                Need(result.Persisted == 1 && result.AcksWritten == 1 && !AckUnlock(bridge,session2 + "-2")
                    && snap.Entries[1].Percent == 100 && snap.Entries[1].UnlockedAtUtc == null && played.Count == 0,
                    "imported-save 100 inside the quiet window stays unknown-dated, ack unlock=false and silent");

                WritePending(bridge,session2,3,2,100,Utc(t0.AddSeconds(20)));
                result = AchievementsBridge.Pump(fx.Home,fx.Prefs,catalog,t0.AddSeconds(20));
                snap = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
                Need(result.Persisted == 1 && !AckUnlock(bridge,session2 + "-3")
                    && snap.Entries[2].UnlockedAtUtc == null && !snap.SeededQuietImport && played.Count == 0,
                    "quiet-window fresh 100 also stays undated and silent");

                string afterObserved = Utc(t0.AddSeconds(60));
                WritePending(bridge,session2,4,3,100,afterObserved);
                result = AchievementsBridge.Pump(fx.Home,fx.Prefs,catalog,t0.AddSeconds(60));
                snap = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
                Need(result.Persisted == 1 && result.AcksWritten == 1 && AckUnlock(bridge,session2 + "-4")
                    && snap.SeededQuietImport && snap.Entries[3].UnlockedAtUtc == afterObserved && played.Count == 1,
                    "after 60s the quiet window ends, unlock is dated, acked and sounds once");
            }
            using (var fx = Fixture(parent,"unknown-save-quiet")) {
                AchievementsSession.Probe = delegate(string folder) { return AchievementSavePresence.Unknown; };
                string storePath = AchievementsStore.PathFor(fx.Home,fx.Prefs);
                Need(!AchievementsIntegration.BeginSession(fx.Home,fx.Prefs) && !File.Exists(storePath),
                    "unknown save state does not seed fresh-game catch-up skip");
                AchievementsIntegration.ActiveSession = null;
                AchievementUnlockSound.ResetForTests();
                var played = new List<byte[]>();
                AchievementUnlockSound.Player = delegate(byte[] bytes) { played.Add(bytes); };
                ProcessStartInfo start;
                string session = NewSession(fx,out start);
                string bridge = AchievementsBridge.DirFor(fx.Home,fx.Prefs);
                DateTime t0 = new DateTime(2026,12,30,12,0,0,DateTimeKind.Utc);
                WritePending(bridge,session,1,1,100,Utc(t0));
                AchievementBridgePumpResult result = AchievementsBridge.Pump(fx.Home,fx.Prefs,catalog,t0);
                AchievementSnapshot snap = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
                Need(result.Persisted == 1 && !AckUnlock(bridge,session + "-1")
                    && snap.Entries[1].Percent == 100 && snap.Entries[1].UnlockedAtUtc == null && played.Count == 0,
                    "unknown save state fails safe to quiet sync with no date or sound");
            }
        } finally {
            AchievementsSession.Probe = null;
            Environment.SetEnvironmentVariable(gateVar,gate);
            AchievementsIntegration.ActiveSession = null;
            AchievementUnlockSound.ResetForTests();
        }
    }

    static void SoundGatingCases(string parent) {
        string gateVar = AchievementsUiHost.GateVariable;
        string gate = Environment.GetEnvironmentVariable(gateVar);
        AchievementCatalog catalog = AchievementsCatalogProvider.Create();
        try {
            Environment.SetEnvironmentVariable(gateVar,null);
            using (var fx = Fixture(parent,"sound-opt-out")) {
                Need(AchievementsIntegration.BeginSession(fx.Home,fx.Prefs),"notices-opt-out fixture seeds on a fresh game");
                var played = new List<byte[]>();
                AchievementUnlockSound.ResetForTests();
                AchievementUnlockSound.Player = delegate(byte[] bytes) { played.Add(bytes); };
                fx.Prefs.achievementNoticesOff = true;
                ProcessStartInfo start;
                string session = NewSession(fx,out start);
                Need(start.EnvironmentVariables["COROQ_ACHIEVEMENT_NOTICES"] == "0","notices opt-out reaches the engine");
                string bridge = AchievementsBridge.DirFor(fx.Home,fx.Prefs);
                DateTime t0 = new DateTime(2026,12,30,13,0,0,DateTimeKind.Utc);
                string observed = Utc(t0);
                WritePending(bridge,session,1,1,100,observed);
                AchievementBridgePumpResult result = AchievementsBridge.Pump(fx.Home,fx.Prefs,catalog,t0);
                AchievementSnapshot snap = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
                Need(result.Persisted == 1 && result.AcksWritten == 1 && AckUnlock(bridge,session + "-1")
                    && snap.Entries[1].UnlockedAtUtc == observed && played.Count == 0,
                    "notices opt-out keeps honest unlock/ack but suppresses sound");

                fx.Prefs.achievementNoticesOff = false;
                fx.Prefs.achievementsOff = true;
                var command = new ProcessStartInfo("coroq-cli.exe","play") { UseShellExecute = false,CreateNoWindow = true };
                AchievementsIntegration.ConfigureLaunch(command,fx.Prefs,fx.Home);
                Need(!command.EnvironmentVariables.ContainsKey("COROQ_ACHIEVEMENTS") && AchievementsIntegration.ActiveSession == null,
                    "achievements opt-out disables launch and active session");
                WritePending(bridge,session,2,2,100,Utc(t0.AddSeconds(1)));
                result = AchievementsBridge.Pump(fx.Home,fx.Prefs,catalog,t0.AddSeconds(2));
                Need(result.Persisted == 1 && played.Count == 0,
                    "achievements opt-out suppresses sound even if a pending unlock is pumped directly");
            }
            using (var fx = Fixture(parent,"sound-session-dedup")) {
                Need(AchievementsIntegration.BeginSession(fx.Home,fx.Prefs),"session/dedup fixture seeds on a fresh game");
                var played = new List<byte[]>();
                AchievementUnlockSound.ResetForTests();
                AchievementUnlockSound.Player = delegate(byte[] bytes) { played.Add(bytes); };
                ProcessStartInfo start;
                string active = NewSession(fx,out start);
                string bridge = AchievementsBridge.DirFor(fx.Home,fx.Prefs);
                DateTime t0 = new DateTime(2026,12,30,14,0,0,DateTimeKind.Utc);
                WritePending(bridge,"other-session",1,1,100,Utc(t0));
                AchievementBridgePumpResult result = AchievementsBridge.Pump(fx.Home,fx.Prefs,catalog,t0);
                AchievementSnapshot snap = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
                Need(result.Persisted == 1 && AckUnlock(bridge,"other-session-1")
                    && snap.Entries[1].UnlockedAtUtc == Utc(t0) && played.Count == 0,
                    "unlock from a different engine session still persists but cannot play sound");
                AchievementsIntegration.ActiveSession = "not-the-active-session";
                WritePending(bridge,active,2,2,100,Utc(t0.AddSeconds(1)));
                result = AchievementsBridge.Pump(fx.Home,fx.Prefs,catalog,t0.AddSeconds(2));
                Need(result.Persisted == 1 && played.Count == 0,
                    "mismatched ActiveSession suppresses sound");
            }
            using (var fx = Fixture(parent,"sound-ack-failure")) {
                Need(AchievementsIntegration.BeginSession(fx.Home,fx.Prefs),"ack-failure fixture seeds on a fresh game");
                var played = new List<byte[]>();
                AchievementUnlockSound.ResetForTests();
                AchievementUnlockSound.Player = delegate(byte[] bytes) { played.Add(bytes); };
                ProcessStartInfo start;
                string session = NewSession(fx,out start);
                string bridge = AchievementsBridge.DirFor(fx.Home,fx.Prefs);
                Directory.CreateDirectory(Path.Combine(bridge,"acks"));
                Directory.CreateDirectory(Path.Combine(bridge,"acks","acks.json"));
                DateTime t0 = new DateTime(2026,12,30,15,0,0,DateTimeKind.Utc);
                string pending = WritePending(bridge,session,1,1,100,Utc(t0));
                AchievementBridgePumpResult result = AchievementsBridge.Pump(fx.Home,fx.Prefs,catalog,t0);
                Need(result.StoppedForAckFailure && result.AcksWritten == 0 && result.Persisted == 1 && played.Count == 0
                    && File.Exists(pending),
                    "durable ack failure leaves pending and never dispatches sound");
            }
            using (var fx = Fixture(parent,"sound-store-failure")) {
                Need(AchievementsIntegration.BeginSession(fx.Home,fx.Prefs),"store-failure fixture seeds on a fresh game");
                var played = new List<byte[]>();
                AchievementUnlockSound.ResetForTests();
                AchievementUnlockSound.Player = delegate(byte[] bytes) { played.Add(bytes); };
                ProcessStartInfo start;
                string session = NewSession(fx,out start);
                string bridge = AchievementsBridge.DirFor(fx.Home,fx.Prefs);
                DateTime t0 = new DateTime(2026,12,30,16,0,0,DateTimeKind.Utc);
                string pending = WritePending(bridge,session,1,1,100,Utc(t0));
                AchievementsStore.Step = delegate(string name) {
                    if (name == "beforePrimaryPublish") throw new IOException("injected achievements store failure");
                };
                AchievementBridgePumpResult result;
                try { result = AchievementsBridge.Pump(fx.Home,fx.Prefs,catalog,t0); }
                finally { AchievementsStore.Step = null; }
                Need(result.StoppedForStore && result.Persisted == 0 && result.AcksWritten == 0 && played.Count == 0
                    && File.Exists(pending),"store failure keeps pending and stays silent");
                result = AchievementsBridge.Pump(fx.Home,fx.Prefs,catalog,t0.AddSeconds(1));
                Need(result.Persisted == 1 && result.AcksWritten == 1 && played.Count == 1 && !File.Exists(pending),
                    "retry after store recovery persists, acks and dispatches sound once");
            }
            using (var fx = Fixture(parent,"sound-direct-gates")) {
                var prefs = fx.Prefs;
                var played = new List<byte[]>();
                AchievementUnlockSound.ResetForTests();
                AchievementUnlockSound.Player = delegate(byte[] bytes) { played.Add(bytes); };
                AchievementsIntegration.ActiveSession = "gate-session";
                Need(AchievementUnlockSound.OnUnlock(prefs,"gate-session","gate-1") && played.Count == 1,
                    "direct gate allows the active session with notices on");
                Need(!AchievementUnlockSound.OnUnlock(prefs,"gate-session","gate-1") && played.Count == 1,
                    "direct gate dedups the same event id");
                Need(!AchievementUnlockSound.OnUnlock(prefs,"other-session","gate-2") && played.Count == 1,
                    "direct gate refuses a different session");
                AchievementsIntegration.ActiveSession = null;
                Need(!AchievementUnlockSound.OnUnlock(prefs,"gate-session","gate-3") && played.Count == 1,
                    "direct gate refuses when no launch session is active");
                AchievementsIntegration.ActiveSession = "gate-session";
                prefs.achievementNoticesOff = true;
                Need(!AchievementUnlockSound.OnUnlock(prefs,"gate-session","gate-4") && played.Count == 1,
                    "direct gate refuses when notices are opted out");
                prefs.achievementNoticesOff = false;
                prefs.achievementsOff = true;
                Need(!AchievementUnlockSound.OnUnlock(prefs,"gate-session","gate-5") && played.Count == 1,
                    "direct gate refuses when achievements are opted out");
                prefs.achievementsOff = false;
                Environment.SetEnvironmentVariable(gateVar,"0");
                Need(!AchievementUnlockSound.OnUnlock(prefs,"gate-session","gate-6") && played.Count == 1,
                    "direct gate refuses with env opt-out 0");
                Environment.SetEnvironmentVariable(gateVar,null);
                AchievementUnlockSound.Player = null;
                Need(!AchievementUnlockSound.OnUnlock(prefs,"gate-session","gate-7") && played.Count == 1,
                    "silent player refuses without consuming the event id");
                AchievementUnlockSound.Player = delegate(byte[] bytes) { played.Add(bytes); };
                Need(AchievementUnlockSound.OnUnlock(prefs,"gate-session","gate-7") && played.Count == 2,
                    "event id remains usable after a silent/unavailable player attempt");
            }
            Console.WriteLine("achievementsRc: RC1 default-on gate with env/prefs opt-outs and force-enable; embedded 20,826-byte MP3 SHA-256 verified and test audio silent; existing-save detection ignores storage/settings and fails safe on unknown/errors; fresh game seeds skip, delayed partials + first-100 dated/acked/sounded once, duplicates/restarts silent; imported/existing 60s quiet window with honest unknown dates and post-window dated unlock; notices/achievements/env/session/ack/store failure suppress sound; disposable temp fixtures only: PASS");
        } finally {
            AchievementsSession.Probe = null;
            AchievementsStore.Step = null;
            Environment.SetEnvironmentVariable(gateVar,gate);
            AchievementsIntegration.ActiveSession = null;
            AchievementUnlockSound.ResetForTests();
        }
    }

    internal static void Run(string root) {
        string parent = Path.Combine(root,"achievements-rc");
        Directory.CreateDirectory(parent);
        string storage = Environment.GetEnvironmentVariable("COROQ_LAUNCHER_STORAGE");
        try {
            Environment.SetEnvironmentVariable("COROQ_LAUNCHER_STORAGE","1");
            GateAndEmbedded(parent);
            SavePresenceCases(parent);
            FreshGameFlow(parent);
            ImportedQuietFlow(parent);
            SoundGatingCases(parent);
        } finally {
            Environment.SetEnvironmentVariable("COROQ_LAUNCHER_STORAGE",storage);
            AchievementsSession.Probe = null;
            AchievementsStore.Step = null;
            AchievementsIntegration.ActiveSession = null;
            AchievementUnlockSound.ResetForTests();
        }
    }
}
}
