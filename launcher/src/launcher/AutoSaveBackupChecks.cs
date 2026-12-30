// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

namespace Coroq {
// Synthetic tests for bounded automatic save backups at session boundaries.
// Every fixture lives under the caller's disposable test root; no live save,
// profile, launcher or game folder is read or written.
internal static class AutoSaveBackupChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("autoSaveBackup: " + what); }
    static void Touch(ReliabilityFixture fx,string value) { fx.WriteText(Path.Combine(fx.Data,"auto-probe.txt"),value); }

    static Dictionary<string,string> Copies(string history) {
        var result = new Dictionary<string,string>(StringComparer.OrdinalIgnoreCase);
        if (!Directory.Exists(history)) return result;
        foreach (string file in Directory.GetFiles(history,"*.zip")) {
            using (var stream = File.OpenRead(file)) result[Path.GetFileName(file)] = Files.Hash(stream);
        }
        return result;
    }
    static bool SameCopies(Dictionary<string,string> a,Dictionary<string,string> b) {
        return a.Count == b.Count && a.All(pair => { string hash; return b.TryGetValue(pair.Key,out hash) && hash == pair.Value; });
    }
    static int Stages(string history) {
        if (!Directory.Exists(history)) return 0;
        int count = 0;
        foreach (string dir in Directory.GetDirectories(history,".auto-*")) if (AutoSaveBackup.StageName(Path.GetFileName(dir))) count++;
        return count;
    }
    static List<Snapshot> UnpinnedAutomatic(string history) {
        var pins = Archives.Pinned(history);
        return Archives.History(history).Where(s => !s.Damaged && s.Info != null && AutoSaveBackup.Automatic(s.Info.reason)
            && String.IsNullOrEmpty(s.Info.label) && !pins.Contains(Path.GetFileName(s.Path))).ToList();
    }
    static string NewStage(string history) { return Path.Combine(history,".auto-" + Guid.NewGuid().ToString("N")); }
    static void NeedRetained(string history,string manual,string pinned,byte[] manualBytes,string manualHash,byte[] pinnedBytes,string pinnedHash,string what) {
        Need(File.Exists(manual) && File.ReadAllBytes(manual).SequenceEqual(manualBytes)
            && File.Exists(pinned) && File.ReadAllBytes(pinned).SequenceEqual(pinnedBytes),
            "retained manual and pinned snapshots stay byte-identical: " + what);
        var copies = Copies(history);
        string mh, ph;
        Need(copies.TryGetValue(Path.GetFileName(manual),out mh) && mh == manualHash
            && copies.TryGetValue(Path.GetFileName(pinned),out ph) && ph == pinnedHash,
            "retained manual and pinned snapshot SHA-256 hashes are unchanged: " + what);
        Need(Archives.Pinned(history).Contains(Path.GetFileName(pinned)) && SaveSnapshotsContractWith(history,manual)
            && SaveSnapshotsContractWith(history,pinned),"retained manual/pinned snapshots stay pinned and verify: " + what);
    }
    static bool SaveSnapshotsContractWith(string history,string snapshot) {
        var source = new SaveSnapshots(new Preferences(),history,"test-build");
        var manifest = source.Inspect(snapshot);
        string error;
        return manifest != null && manifest.Scope == RecoveryScope.SaveData && ReliabilityContract.ValidManifest(manifest,out error);
    }

    static void CheckGuardAndBoundaries(string root) {
        using (var fx = new ReliabilityFixture(Path.Combine(root,"guard"),"fx").Seed()) {
            string history = fx.History;
            Touch(fx,"seed");
            string first = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","beforeLaunch",null);
            Need(first != null && File.Exists(first) && Archives.History(history).Count == 1,"a safe-boundary backup writes a valid snapshot");
            Need(SaveSnapshotsContract(first,fx),"the automatic snapshot verifies through SaveSnapshots");
            Need(AutoSaveBackup.Backup(fx.Prefs,history,"test-build","beforeLaunch",null) == null,"unchanged saves are not snapshotted again");
            Need(Stages(history) == 0,"no staging folder remains after a normal backup");

            string dataBefore = fx.DigestText(fx.Data);
            var copiesBefore = Copies(history);
            Touch(fx,"held-change");
            Need(AutoSaveBackup.Backup(fx.Prefs,history,"test-build","afterExit",() => true) == null,"a held/playing guard blocks an automatic backup");
            Need(SameCopies(copiesBefore,Copies(history)) && Stages(history) == 0,"a blocked backup touches no snapshot and leaves no stage");
            Need(File.ReadAllText(Path.Combine(fx.Data,"auto-probe.txt")) == "held-change","a blocked backup never changes save data");
            Need(fx.DigestText(fx.Data) != dataBefore,"the test changed the saves before the blocked attempt");

            Touch(fx,"session-start");
            int beforeSession = Archives.History(history).Count;
            bool played = false;
            int duringPlay = 0;
            string duringBackup = null;
            var missed = new Dictionary<string,Exception>();
            int status = Session.Run(fx.Prefs,history,"test-build",true,delegate {
                played = true;
                duringPlay = Archives.History(history).Count;
                duringBackup = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","afterExit",() => true);
                Thread.Sleep(20);
                Touch(fx,"session-end");
                return 0;
            },missed.Add);
            Need(played && status == 0 && missed.Count == 0,"the session played normally with no backup errors");
            Need(duringPlay == beforeSession + 1,"the beforeLaunch backup is written before gameplay starts");
            Need(duringBackup == null && duringPlay == beforeSession + 1,"no backup is written or accepted inside the gameplay callback");
            var historyAfter = Archives.History(history);
            Need(historyAfter.Count == beforeSession + 2 && historyAfter[0].Info.reason == "afterExit" && historyAfter[1].Info.reason == "beforeLaunch",
                "the afterExit backup is written only after gameplay returns");
            Need(historyAfter.All(s => !s.Damaged),"all automatic session snapshots verify");
            Need(Stages(history) == 0,"session backups leave no staging folders");

            Touch(fx,"held-session");
            int heldBefore = Archives.History(history).Count;
            var heldMissed = new Dictionary<string,Exception>();
            int heldStatus = Session.Run(fx.Prefs,history,"test-build",true,delegate { Touch(fx,"held-play"); return 0; },heldMissed.Add,() => true);
            Need(heldStatus == 0 && heldMissed.Count == 0 && Archives.History(history).Count == heldBefore,"Session.Run blocks both automatic boundaries while held without reporting an error");
            Need(Stages(history) == 0,"a blocked session leaves no staging folder");
        }
    }

    static bool SaveSnapshotsContract(string snapshot,ReliabilityFixture fx) {
        var source = new SaveSnapshots(fx.Prefs,fx.History,"test-build");
        var manifest = source.Inspect(snapshot);
        string error;
        return manifest != null && manifest.Scope == RecoveryScope.SaveData && ReliabilityContract.ValidManifest(manifest,out error);
    }

    static void CheckRetention(string root) {
        using (var fx = new ReliabilityFixture(Path.Combine(root,"retention"),"fx").Seed()) {
            string history = fx.History;
            fx.Prefs.recent = 100; fx.Prefs.days = 365;
            string manual = Archives.Write(fx.Data,history,"test-build","manual","Keep manual");
            Touch(fx,"ret-0");
            string pinned = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","beforeLaunch",null);
            Need(pinned != null && File.Exists(pinned),"first automatic backup for retention");
            Archives.Pin(history,pinned,true);
            byte[] manualBytes = File.ReadAllBytes(manual), pinnedBytes = File.ReadAllBytes(pinned);
            var retainedBefore = Copies(history);
            string manualHash = retainedBefore[Path.GetFileName(manual)], pinnedHash = retainedBefore[Path.GetFileName(pinned)];
            string last = null;
            int total = AutoSaveBackup.Keep + 4;
            for (int i = 1; i <= total; i++) {
                Touch(fx,"ret-" + i);
                Thread.Sleep(20);
                last = AutoSaveBackup.Backup(fx.Prefs,history,"test-build",i % 2 == 0 ? "beforeLaunch" : "afterExit",null);
                Need(last != null && File.Exists(last),"automatic backup " + i + " written");
                Need(Stages(history) == 0,"no staging folder remains after backup " + i);
            }
            var historyList = Archives.History(history);
            Need(historyList.All(s => !s.Damaged),"history has no damaged snapshot");
            Need(File.Exists(manual) && File.Exists(pinned),"manual snapshots and pinned automatic copies are never pruned");
            var autos = UnpinnedAutomatic(history);
            Need(autos.Count == AutoSaveBackup.Keep,"unpinned automatic copies are capped at " + AutoSaveBackup.Keep + " (got " + autos.Count + ")");
            Need(historyList.Count == AutoSaveBackup.Keep + 2,"history holds the cap plus the manual and pinned copies");
            Need(autos.Any(s => Files.Names.Equals(s.Path,last)),"the newest known-good automatic backup is retained");
            Need(manual != null && File.Exists(manual) && Archives.History(history).Any(s => Files.Names.Equals(s.Path,manual)),"the manual snapshot remains valid");
            Need(File.ReadAllBytes(manual).SequenceEqual(manualBytes) && File.ReadAllBytes(pinned).SequenceEqual(pinnedBytes),
                "retained manual and pinned snapshots remain byte-identical across automatic backup and prune");
            var retainedAfter = Copies(history);
            string manualNow, pinnedNow;
            Need(retainedAfter.TryGetValue(Path.GetFileName(manual),out manualNow) && manualNow == manualHash
                && retainedAfter.TryGetValue(Path.GetFileName(pinned),out pinnedNow) && pinnedNow == pinnedHash,
                "retained manual and pinned snapshot SHA-256 hashes are unchanged");
            Need(Archives.Pinned(history).Contains(Path.GetFileName(pinned)) && SaveSnapshotsContract(manual,fx) && SaveSnapshotsContract(pinned,fx),
                "pinned snapshot stays pinned and retained manual/pinned snapshots still verify");
        }
    }

    static void CheckGuardFlips(string root) {
        using (var fx = new ReliabilityFixture(Path.Combine(root,"guard-flip"),"fx").Seed()) {
            string history = fx.History;
            fx.Prefs.recent = 100; fx.Prefs.days = 365;
            Touch(fx,"flip-base");
            string first = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","beforeLaunch",null);
            Need(first != null && File.Exists(first),"guard flip baseline exists");
            var beforePublish = Copies(history);
            Touch(fx,"flip-publish-change");
            int publishCalls = 0;
            string blocked = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","afterExit",delegate {
                publishCalls++;
                return publishCalls >= 2;
            });
            Need(blocked == null && publishCalls == 2,"guard flipping true after staging aborts before publish");
            Need(SameCopies(beforePublish,Copies(history)) && Stages(history) == 0 && Archives.History(history).All(s => !s.Damaged),
                "guard before publish preserves existing known-good copies, keeps no partial snapshot and removes the stage");

            for (int i = 0; i < AutoSaveBackup.Keep - 1; i++) {
                Touch(fx,"flip-cap-" + i);
                Thread.Sleep(20);
                string made = AutoSaveBackup.Backup(fx.Prefs,history,"test-build",i % 2 == 0 ? "beforeLaunch" : "afterExit",null);
                Need(made != null && File.Exists(made),"guard flip cap baseline " + i);
            }
            Need(UnpinnedAutomatic(history).Count == AutoSaveBackup.Keep,"guard flip baseline reaches the automatic cap");
            var beforePrune = Copies(history);
            Touch(fx,"flip-prune-change");
            Thread.Sleep(20);
            int pruneCalls = 0;
            string kept = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","afterExit",delegate {
                pruneCalls++;
                return pruneCalls >= 3;
            });
            Need(kept != null && File.Exists(kept) && pruneCalls == 3,"guard flipping true after publish returns the verified snapshot without pruning");
            var afterPrune = Copies(history);
            Need(afterPrune.Count == beforePrune.Count + 1,"the verified snapshot is published before the guard blocks pruning");
            Need(beforePrune.All(pair => { string hash; return afterPrune.TryGetValue(pair.Key,out hash) && hash == pair.Value; }),
                "guard before prune preserves every prior known-good copy byte-identically");
            Need(UnpinnedAutomatic(history).Count == AutoSaveBackup.Keep + 1 && Stages(history) == 0 && Archives.History(history).All(s => !s.Damaged),
                "guard before prune leaves a valid over-cap snapshot and no staging or damaged snapshot");
            Need(SaveSnapshotsContract(kept,fx),"the guard-before-prune snapshot verifies through SaveSnapshots");

            Touch(fx,"flip-next");
            Thread.Sleep(20);
            string next = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","afterExit",null);
            Need(next != null && UnpinnedAutomatic(history).Count == AutoSaveBackup.Keep,"the next normal backup prunes the guard-blocked overflow");
        }
    }

    static void CheckFinalVerifyFailure(string root) {
        using (var fx = new ReliabilityFixture(Path.Combine(root,"final-verify"),"fx").Seed()) {
            string history = fx.History;
            fx.Prefs.recent = 100; fx.Prefs.days = 365;
            Touch(fx,"final-base-0");
            string one = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","beforeLaunch",null);
            Touch(fx,"final-base-1");
            string two = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","afterExit",null);
            Need(one != null && two != null && File.Exists(one) && File.Exists(two),"final-verify baseline copies exist");
            var before = Copies(history);

            Touch(fx,"final-corrupt-change");
            bool corrupted = false;
            AutoSaveBackup.Step = name => {
                if (name != "rename") return;
                string stageDir = Directory.GetDirectories(history,".auto-*").Single();
                string staged = Directory.GetFiles(stageDir,"*.zip").Single();
                File.WriteAllText(staged,"corrupted after staged verification\n");
                corrupted = true;
            };
            Exception caught = null;
            try { AutoSaveBackup.Backup(fx.Prefs,history,"test-build","afterExit",null); }
            catch (Exception e) { caught = e; }
            finally { AutoSaveBackup.Step = null; }
            Need(corrupted && caught != null && (caught is InvalidDataException || caught is Problem),"post-rename final verification failure is reported");
            Need(SameCopies(before,Copies(history)) && Stages(history) == 0 && Archives.History(history).All(s => !s.Damaged),
                "post-rename verification failure removes the corrupt final snapshot and preserves existing copies");
            Need(!Directory.GetFiles(history,"*.zip").Any(f => !before.ContainsKey(Path.GetFileName(f))),"no partial/corrupt snapshot remains in history");

            Touch(fx,"final-session-change");
            var missed = new Dictionary<string,Exception>();
            bool played = false;
            AutoSaveBackup.Step = name => {
                if (name != "rename") return;
                string stageDir = Directory.GetDirectories(history,".auto-*").Single();
                string staged = Directory.GetFiles(stageDir,"*.zip").Single();
                File.WriteAllText(staged,"corrupted final verification in session\n");
            };
            try {
                int status = Session.Run(fx.Prefs,history,"test-build",true,delegate {
                    played = true;
                    Touch(fx,"final-session-play");
                    return 0;
                },missed.Add);
                Need(played && status == 0,"final verification failure never stops gameplay");
                Need(missed.ContainsKey("beforeLaunch") && missed.ContainsKey("afterExit")
                    && (missed["beforeLaunch"] is InvalidDataException || missed["beforeLaunch"] is Problem)
                    && (missed["afterExit"] is InvalidDataException || missed["afterExit"] is Problem),
                    "Session.Run reports final verification failures for both boundaries");
            } finally { AutoSaveBackup.Step = null; }
            Need(SameCopies(before,Copies(history)) && Stages(history) == 0 && Archives.History(history).All(s => !s.Damaged),
                "failed final verification during a session keeps known-good copies and leaves no stage");
        }
    }

    static void CheckPinsFailClosed(string root) {
        using (var fx = new ReliabilityFixture(Path.Combine(root,"pins"),"fx").Seed()) {
            string history = fx.History;
            fx.Prefs.recent = 100; fx.Prefs.days = 365;
            Touch(fx,"pins-base-0");
            string one = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","beforeLaunch",null);
            Touch(fx,"pins-base-1");
            string two = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","afterExit",null);
            Need(one != null && two != null && File.Exists(one) && File.Exists(two),"pins baseline copies exist");
            string pinsFile = Path.Combine(history,Archives.PinsFile);

            File.WriteAllText(pinsFile,"{not a pin list");
            var corruptBefore = Copies(history);
            Touch(fx,"pins-corrupt-change");
            Problem corruptProblem = null;
            try { AutoSaveBackup.Backup(fx.Prefs,history,"test-build","afterExit",null); }
            catch (Problem e) { corruptProblem = e; }
            Need(corruptProblem != null && corruptProblem.Message == "pinsUnreadable","corrupt pinned.json fails closed as pinsUnreadable");
            var corruptAfter = Copies(history);
            Need(corruptAfter.Count == corruptBefore.Count + 1
                && corruptBefore.All(pair => { string hash; return corruptAfter.TryGetValue(pair.Key,out hash) && hash == pair.Value; }),
                "corrupt pinned.json preserves every prior known-good copy and keeps only the new verified snapshot");
            Need(Archives.History(history).All(s => !s.Damaged) && Stages(history) == 0,"corrupt pinned.json leaves valid snapshots and no stage");

            File.WriteAllText(pinsFile,"[]");
            Touch(fx,"pins-locked-change");
            var lockedBefore = Copies(history);
            using (var hold = new FileStream(pinsFile,FileMode.Open,FileAccess.ReadWrite,FileShare.None)) {
                Problem lockedProblem = null;
                try { AutoSaveBackup.Backup(fx.Prefs,history,"test-build","afterExit",null); }
                catch (Problem e) { lockedProblem = e; }
                Need(lockedProblem != null && lockedProblem.Message == "pinsUnreadable","unreadable pinned.json fails closed as pinsUnreadable");
            }
            var lockedAfter = Copies(history);
            Need(lockedAfter.Count == lockedBefore.Count + 1
                && lockedBefore.All(pair => { string hash; return lockedAfter.TryGetValue(pair.Key,out hash) && hash == pair.Value; }),
                "unreadable pinned.json preserves every prior known-good copy and keeps only the new verified snapshot");
            Need(Archives.History(history).All(s => !s.Damaged) && Stages(history) == 0,"unreadable pinned.json leaves valid snapshots and no stage");

            File.WriteAllText(pinsFile,"{broken pins for session");
            var sessionBefore = Copies(history);
            Touch(fx,"pins-session-change");
            var missed = new Dictionary<string,Exception>();
            bool played = false;
            int status = Session.Run(fx.Prefs,history,"test-build",true,delegate {
                played = true;
                Touch(fx,"pins-session-play");
                return 0;
            },missed.Add);
            Need(played && status == 0,"pins fail-closed never stops gameplay");
            Need(missed.ContainsKey("beforeLaunch") && missed.ContainsKey("afterExit")
                && missed["beforeLaunch"] is Problem && ((Problem)missed["beforeLaunch"]).Message == "pinsUnreadable"
                && missed["afterExit"] is Problem && ((Problem)missed["afterExit"]).Message == "pinsUnreadable",
                "Session.Run reports pins fail-closed for both automatic boundaries");
            var sessionAfter = Copies(history);
            Need(sessionAfter.Count == sessionBefore.Count + 2
                && sessionBefore.All(pair => { string hash; return sessionAfter.TryGetValue(pair.Key,out hash) && hash == pair.Value; }),
                "pins fail-closed during a session preserves every prior known-good copy and keeps only verified new snapshots");
            Need(Archives.History(history).All(s => !s.Damaged) && Stages(history) == 0,"pins fail-closed during a session leaves valid snapshots and no stage");
        }
    }

    static void CheckCleanupFailure(string root) {
        using (var fx = new ReliabilityFixture(Path.Combine(root,"cleanup-fail"),"fx").Seed()) {
            string history = fx.History;
            fx.Prefs.recent = 100; fx.Prefs.days = 365;
            Touch(fx,"cleanup-base");
            string known = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","beforeLaunch",null);
            Need(known != null && File.Exists(known),"cleanup baseline copy exists");
            var before = Copies(history);
            Touch(fx,"cleanup-write-change");
            FileStream hold = null;
            string stageDir = null;
            AutoSaveBackup.Step = name => {
                if (name != "write") return;
                stageDir = Directory.GetDirectories(history,".auto-*").Single();
                string locked = Path.Combine(stageDir,"locked.part");
                hold = new FileStream(locked,FileMode.CreateNew,FileAccess.ReadWrite,FileShare.None);
                hold.WriteByte(1); hold.Flush();
                throw new IOException("injected cleanup failure");
            };
            Exception caught = null;
            try { AutoSaveBackup.Backup(fx.Prefs,history,"test-build","afterExit",null); }
            catch (Exception e) { caught = e; }
            finally { AutoSaveBackup.Step = null; }
            Need(caught is IOException && caught.Message == "injected cleanup failure","write failure with a locked stage is reported");
            Need(stageDir != null && Directory.Exists(stageDir) && Stages(history) == 1,"cleanup failure leaves the hidden staging folder");
            Need(File.Exists(Path.Combine(stageDir,AutoSaveBackup.ActiveFile)),"partial cleanup failure restores the .active stage marker when possible");
            Need(SameCopies(before,Copies(history)) && Archives.History(history).All(s => !s.Damaged)
                && !Directory.GetFiles(history,"*.zip").Any(f => !before.ContainsKey(Path.GetFileName(f))),
                "cleanup failure leaves no partial snapshot in history and preserves known-good copies");
            hold.Dispose();
            Files.RemoveTree(stageDir);
            Need(Stages(history) == 0,"the test removes the locked stage after releasing it");
        }
        using (var fx = new ReliabilityFixture(Path.Combine(root,"cleanup-success"),"fx").Seed()) {
            string history = fx.History;
            fx.Prefs.recent = 100; fx.Prefs.days = 365;
            Touch(fx,"cleanup-ok-base");
            string known = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","beforeLaunch",null);
            Need(known != null && File.Exists(known),"cleanup-success baseline copy exists");
            var before = Copies(history);
            Touch(fx,"cleanup-ok-change");
            FileStream hold = null;
            string stageDir = null;
            AutoSaveBackup.Step = name => {
                if (name != "prune") return;
                stageDir = Directory.GetDirectories(history,".auto-*").Single();
                string locked = Path.Combine(stageDir,"locked.part");
                hold = new FileStream(locked,FileMode.CreateNew,FileAccess.ReadWrite,FileShare.None);
                hold.WriteByte(1); hold.Flush();
            };
            string made = null;
            Exception failure = null;
            try { made = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","afterExit",null); }
            catch (Exception e) { failure = e; }
            finally { AutoSaveBackup.Step = null; }
            Need(failure == null && made != null && File.Exists(made),"successful publish succeeds even when staging cleanup fails");
            Need(stageDir != null && Directory.Exists(stageDir) && Stages(history) == 1,"cleanup failure after publish leaves only the hidden staging folder");
            Need(File.Exists(Path.Combine(stageDir,AutoSaveBackup.ActiveFile)),"cleanup failure after publish restores the .active stage marker when possible");
            var after = Copies(history);
            Need(after.Count == before.Count + 1
                && before.All(pair => { string hash; return after.TryGetValue(pair.Key,out hash) && hash == pair.Value; })
                && Archives.History(history).All(s => !s.Damaged),"published snapshot and existing known-good copies remain valid despite cleanup failure");
            hold.Dispose();
            Files.RemoveTree(stageDir);
            Need(Stages(history) == 0,"the test removes the successful-publish locked stage after releasing it");
        }
    }

    static void CheckFailureSafety(string root) {
        using (var fx = new ReliabilityFixture(Path.Combine(root,"fail"),"fx").Seed()) {
            string history = fx.History;
            fx.Prefs.recent = 100; fx.Prefs.days = 365;
            Touch(fx,"v0");
            string first = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","beforeLaunch",null);
            Touch(fx,"v1");
            string second = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","afterExit",null);
            Need(first != null && second != null && File.Exists(first) && File.Exists(second),"known-good automatic copies exist before failures");
            var known = Copies(history);

            foreach (string seam in new[]{ "write","verify","rename" }) {
                Touch(fx,"fail-" + seam);
                var before = Copies(history);
                AutoSaveBackup.Step = name => { if (name == seam) throw new IOException("injected auto backup failure at " + name); };
                Exception caught = null;
                try { AutoSaveBackup.Backup(fx.Prefs,history,"test-build","beforeLaunch",null); }
                catch (Exception e) { caught = e; }
                finally { AutoSaveBackup.Step = null; }
                Need(caught is IOException && caught.Message == "injected auto backup failure at " + seam,seam + " failure is reported");
                Need(SameCopies(before,Copies(history)),seam + " failure preserves every existing known-good copy byte-identically");
                Need(Stages(history) == 0,seam + " failure removes staged partial work");
                Need(Archives.History(history).All(s => !s.Damaged),seam + " failure leaves no damaged snapshot in history");
                Need(!Directory.GetFiles(history,"*.tmp").Any() && !Directory.GetFiles(history,".indica-*").Any(),seam + " failure leaves no temp snapshot");
            }
            Need(SameCopies(known,Copies(history)),"all injected failures leave the original history unchanged");

            Touch(fx,"session-fail");
            var missed = new Dictionary<string,Exception>();
            AutoSaveBackup.Step = name => { if (name == "verify") throw new IOException("injected auto verify"); };
            try {
                int status = Session.Run(fx.Prefs,history,"test-build",true,delegate { Touch(fx,"session-after-fail"); return 0; },missed.Add);
                Need(status == 0,"a backup failure never stops gameplay");
                Need(missed.ContainsKey("beforeLaunch") && missed.ContainsKey("afterExit") && missed["beforeLaunch"] is IOException && missed["afterExit"] is IOException,
                    "Session.Run reports both failed automatic backups through missed");
            } finally { AutoSaveBackup.Step = null; }
            Need(SameCopies(known,Copies(history)),"reported backup failures keep the original known-good copies");
            Need(Stages(history) == 0,"reported backup failures leave no staging folders");
        }

        using (var fx = new ReliabilityFixture(Path.Combine(root,"prune"),"fx").Seed()) {
            string history = fx.History;
            fx.Prefs.recent = 100; fx.Prefs.days = 365;
            string last = null;
            for (int i = 0; i < AutoSaveBackup.Keep; i++) {
                Touch(fx,"cap-" + i);
                Thread.Sleep(20);
                last = AutoSaveBackup.Backup(fx.Prefs,history,"test-build",i % 2 == 0 ? "beforeLaunch" : "afterExit",null);
                Need(last != null,"cap baseline backup " + i);
            }
            Need(UnpinnedAutomatic(history).Count == AutoSaveBackup.Keep,"baseline reaches the automatic cap");
            Touch(fx,"prune-new");
            Thread.Sleep(20);
            var beforePrune = Copies(history);
            AutoSaveBackup.Step = name => { if (name == "prune") throw new IOException("injected auto prune failure"); };
            Exception pruneCaught = null;
            try { AutoSaveBackup.Backup(fx.Prefs,history,"test-build","afterExit",null); }
            catch (Exception e) { pruneCaught = e; }
            finally { AutoSaveBackup.Step = null; }
            Need(pruneCaught is IOException && pruneCaught.Message == "injected auto prune failure","prune failure is reported");
            var afterPrune = Copies(history);
            Need(afterPrune.Count == beforePrune.Count + 1,"the new known-good snapshot stays published when prune fails");
            Need(beforePrune.All(pair => { string hash; return afterPrune.TryGetValue(pair.Key,out hash) && hash == pair.Value; }),"prune failure preserves every prior known-good copy");
            Need(Archives.History(history).All(s => !s.Damaged) && Stages(history) == 0,"prune failure leaves only valid snapshots and no stage");
            Need(UnpinnedAutomatic(history).Count == AutoSaveBackup.Keep + 1,"prune failure leaves temporary cap overflow for the next prune");

            Touch(fx,"prune-next");
            Thread.Sleep(20);
            string next = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","afterExit",null);
            Need(next != null && File.Exists(next),"the next backup succeeds after a prune failure");
            Need(UnpinnedAutomatic(history).Count == AutoSaveBackup.Keep,"the next successful prune restores the automatic cap");
            Need(Archives.History(history).Any(s => Files.Names.Equals(s.Path,next)),"last-good snapshot is kept after pruning");
        }
    }

    static void CheckStaleStages(string root) {
        using (var fx = new ReliabilityFixture(Path.Combine(root,"stale"),"fx").Seed()) {
            string history = fx.History;
            fx.Prefs.recent = 100; fx.Prefs.days = 365;
            Touch(fx,"stale-base-0");
            string auto1 = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","beforeLaunch",null);
            Touch(fx,"stale-base-1");
            string auto2 = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","afterExit",null);
            string manual = Archives.Write(fx.Data,history,"test-build","manual","Stale manual");
            Touch(fx,"stale-base-pin");
            string pinned = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","beforeLaunch",null);
            Need(auto1 != null && auto2 != null && manual != null && pinned != null,"stale baseline snapshots exist");
            Archives.Pin(history,pinned,true);
            byte[] manualBytes = File.ReadAllBytes(manual), pinnedBytes = File.ReadAllBytes(pinned);
            var initial = Copies(history);
            string manualHash = initial[Path.GetFileName(manual)], pinnedHash = initial[Path.GetFileName(pinned)];

            string stale = NewStage(history);
            Directory.CreateDirectory(stale);
            File.WriteAllText(Path.Combine(stale,AutoSaveBackup.ActiveFile),"1");
            File.WriteAllText(Path.Combine(stale,"leftover.zip"),"partial");
            var beforeStale = Copies(history);
            Touch(fx,"stale-clean-change");
            string made = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","afterExit",null);
            Need(made != null && File.Exists(made) && !Directory.Exists(stale),"a stale unlocked .auto stage is removed before a new automatic backup");
            var afterStale = Copies(history);
            Need(afterStale.Count == beforeStale.Count + 1
                && beforeStale.All(pair => { string hash; return afterStale.TryGetValue(pair.Key,out hash) && hash == pair.Value; }),
                "stale stage cleanup preserves every existing snapshot and adds one verified snapshot");
            Need(Stages(history) == 0 && SaveSnapshotsContract(made,fx),"stale cleanup leaves no stage and the new snapshot verifies");
            NeedRetained(history,manual,pinned,manualBytes,manualHash,pinnedBytes,pinnedHash,"stale stage cleanup");

            string young = NewStage(history);
            Directory.CreateDirectory(young);
            File.WriteAllText(Path.Combine(young,"unknown.part"),"young");
            Touch(fx,"stale-young-change");
            string madeYoung = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","beforeLaunch",null);
            Need(madeYoung != null && Directory.Exists(young),"a recent markerless hidden stage is preserved fail-closed");
            Directory.SetLastWriteTimeUtc(young,DateTime.UtcNow.AddDays(-3));
            Touch(fx,"stale-old-change");
            string madeOld = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","afterExit",null);
            Need(madeOld != null && !Directory.Exists(young) && Stages(history) == 0,"an old markerless hidden stage is removed before a new backup");

            string activeStage = NewStage(history);
            Directory.CreateDirectory(activeStage);
            using (var lease = new FileStream(Path.Combine(activeStage,AutoSaveBackup.ActiveFile),FileMode.CreateNew,FileAccess.ReadWrite,FileShare.None)) {
                lease.WriteByte(1); lease.Flush();
                Touch(fx,"stale-active-change");
                string madeActive = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","beforeLaunch",null);
                Need(madeActive != null && Directory.Exists(activeStage) && Stages(history) == 1,"a leased active stage is preserved while another backup runs");
            }
            Touch(fx,"stale-active-next");
            string madeAfterLease = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","afterExit",null);
            Need(madeAfterLease != null && !Directory.Exists(activeStage) && Stages(history) == 0,"a released lease becomes a removable stale stage on the next backup");

            string outside = Directory.CreateDirectory(fx.Resolve("stale-outside")).FullName;
            fx.WriteText(Path.Combine(outside,"sentinel.txt"),"untouched");
            string outsideBefore = fx.DigestText(outside);
            string linked = NewStage(history);
            Need(CliPromiseChecks.Junction(linked,outside),"a hidden stage junction can be created");
            string foreign = Path.Combine(history,".auto-not-ours");
            Directory.CreateDirectory(foreign);
            File.WriteAllText(Path.Combine(foreign,"keep.txt"),"keep");
            string regularFile = NewStage(history);
            File.WriteAllText(regularFile,"not a directory");
            string other = Path.Combine(history,".other-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(other);
            File.WriteAllText(Path.Combine(other,"keep.txt"),"keep");
            Touch(fx,"stale-foreign-change");
            string madeForeign = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","beforeLaunch",null);
            Need(madeForeign != null,"backup succeeds while unsafe and foreign history entries exist");
            Need(Directory.Exists(linked) && fx.DigestText(outside) == outsideBefore,"a reparse/link stage is preserved and its target is untouched");
            Need(Directory.Exists(foreign) && File.Exists(Path.Combine(foreign,"keep.txt")) && File.Exists(regularFile) && Directory.Exists(other),
                "non-stage hidden entries and files are preserved");
            Directory.Delete(linked);
            Files.RemoveTree(foreign); Files.RemoveTree(other); File.Delete(regularFile);

            string crowded = NewStage(history);
            Directory.CreateDirectory(crowded);
            File.WriteAllText(Path.Combine(crowded,AutoSaveBackup.ActiveFile),"1");
            for (int i = 0; i <= AutoSaveBackup.StaleStageEntries; i++) File.WriteAllText(Path.Combine(crowded,"part-" + i),"x");
            Touch(fx,"stale-crowded-change");
            string madeCrowded = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","afterExit",null);
            Need(madeCrowded != null && Directory.Exists(crowded),"a stale stage over the bounded entry cap is preserved");
            Files.RemoveTree(crowded);

            var stages = new List<string>();
            for (int i = 0; i < AutoSaveBackup.StaleStageLimit + 2; i++) {
                string dir = NewStage(history);
                Directory.CreateDirectory(dir);
                File.WriteAllText(Path.Combine(dir,AutoSaveBackup.ActiveFile),"1");
                stages.Add(dir);
            }
            Touch(fx,"stale-bounded-change");
            string madeBounded = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","beforeLaunch",null);
            int left = stages.Count(d => Directory.Exists(d));
            Need(madeBounded != null && left == stages.Count - AutoSaveBackup.StaleStageLimit,
                "a bounded sweep removes at most the stage limit per backup (left " + left + ")");
            Touch(fx,"stale-bounded-next");
            string madeBounded2 = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","afterExit",null);
            Need(madeBounded2 != null && stages.All(d => !Directory.Exists(d)) && Stages(history) == 0,"a later backup removes the remaining stale stages");
            Need(Archives.History(history).All(s => !s.Damaged),"all snapshots remain valid after stale-stage sweeps");
            NeedRetained(history,manual,pinned,manualBytes,manualHash,pinnedBytes,pinnedHash,"all stale stage sweeps");
        }

        using (var fx = new ReliabilityFixture(Path.Combine(root,"stale-locked"),"fx").Seed()) {
            string history = fx.History;
            fx.Prefs.recent = 100; fx.Prefs.days = 365;
            Touch(fx,"locked-base");
            string manual = Archives.Write(fx.Data,history,"test-build","manual","Locked manual");
            byte[] manualBytes = File.ReadAllBytes(manual);
            for (int i = 0; i < AutoSaveBackup.Keep; i++) {
                Touch(fx,"locked-cap-" + i);
                Thread.Sleep(20);
                Need(AutoSaveBackup.Backup(fx.Prefs,history,"test-build",i % 2 == 0 ? "beforeLaunch" : "afterExit",null) != null,"locked cleanup cap baseline " + i);
            }
            Need(UnpinnedAutomatic(history).Count == AutoSaveBackup.Keep,"locked cleanup baseline reaches the automatic cap");
            string stale = NewStage(history);
            Directory.CreateDirectory(stale);
            File.WriteAllText(Path.Combine(stale,AutoSaveBackup.ActiveFile),"1");
            string lockedFile = Path.Combine(stale,"locked.part");
            using (var hold = new FileStream(lockedFile,FileMode.CreateNew,FileAccess.ReadWrite,FileShare.None)) {
                hold.WriteByte(1); hold.Flush();
                Touch(fx,"locked-session-change");
                var missed = new Dictionary<string,Exception>();
                bool played = false;
                int status = Session.Run(fx.Prefs,history,"test-build",true,delegate {
                    played = true;
                    Thread.Sleep(20);
                    Touch(fx,"locked-session-play");
                    return 0;
                },missed.Add);
                Need(played && status == 0 && missed.Count == 0,"a locked stale stage does not break gameplay, backups or Session.Run reporting");
                Need(Directory.Exists(stale) && File.Exists(lockedFile),"the locked stale stage is preserved");
                Need(File.Exists(Path.Combine(stale,AutoSaveBackup.ActiveFile)),"a partially failed stale-stage cleanup restores the .active marker");
                Need(UnpinnedAutomatic(history).Count == AutoSaveBackup.Keep,"pruning still enforces the automatic cap while stale cleanup fails");
                Need(File.Exists(manual) && File.ReadAllBytes(manual).SequenceEqual(manualBytes),"the manual snapshot stays byte-identical while stale cleanup fails");
                Need(Archives.History(history).All(s => !s.Damaged),"all snapshots remain valid while stale cleanup fails");
            }
            Touch(fx,"locked-next");
            string next = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","afterExit",null);
            string state = "exists=" + Directory.Exists(stale) + " stages=" + Stages(history)
                + (Directory.Exists(stale) ? " files=" + String.Join(",",Directory.GetFileSystemEntries(stale).Select(Path.GetFileName).ToArray()) : "");
            Need(next != null && !Directory.Exists(stale) && Stages(history) == 0,"the locked stale stage is removed once its lock is released (" + state + ")");
        }
    }

    static void NeedForeign(List<string> foreign,string what) {
        for (int i = 0; i < foreign.Count; i++) {
            string dir = foreign[i];
            Need(Directory.Exists(dir) && File.Exists(Path.Combine(dir,"keep.txt")) && File.ReadAllText(Path.Combine(dir,"keep.txt")) == "foreign-" + i,
                "foreign .auto-* directory remains untouched: " + what + " #" + i);
        }
    }

    static void CheckStaleBudget(string root) {
        using (var fx = new ReliabilityFixture(Path.Combine(root,"stale-budget"),"fx").Seed()) {
            string history = fx.History;
            fx.Prefs.recent = 100; fx.Prefs.days = 365;
            Touch(fx,"budget-base");
            string manual = Archives.Write(fx.Data,history,"test-build","manual","Budget manual");
            Touch(fx,"budget-pin");
            string pinned = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","beforeLaunch",null);
            Need(manual != null && pinned != null && File.Exists(manual) && File.Exists(pinned),"budget baseline snapshots exist");
            Archives.Pin(history,pinned,true);
            byte[] manualBytes = File.ReadAllBytes(manual), pinnedBytes = File.ReadAllBytes(pinned);
            var initial = Copies(history);
            string manualHash = initial[Path.GetFileName(manual)], pinnedHash = initial[Path.GetFileName(pinned)];

            var foreign = new List<string>();
            for (int i = 0; i < AutoSaveBackup.StaleStageLimit + 2; i++) {
                string dir = Path.Combine(history,".auto--foreign-" + i);
                Directory.CreateDirectory(dir);
                File.WriteAllText(Path.Combine(dir,"keep.txt"),"foreign-" + i);
                foreign.Add(dir);
            }
            var valid = new List<string>();
            for (int i = 0; i < AutoSaveBackup.StaleStageLimit + 2; i++) {
                string dir = Path.Combine(history,".auto-" + i.ToString("x2") + new string('f',30));
                Need(AutoSaveBackup.StageName(Path.GetFileName(dir)),"budget fixture has an exact stage directory name");
                Directory.CreateDirectory(dir);
                File.WriteAllText(Path.Combine(dir,AutoSaveBackup.ActiveFile),"1");
                valid.Add(dir);
            }
            Touch(fx,"budget-sweep-0");
            string made = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","afterExit",null);
            int left = valid.Count(d => Directory.Exists(d));
            Need(made != null && File.Exists(made) && left == valid.Count - AutoSaveBackup.StaleStageLimit,
                "persistent foreign .auto-* names do not consume the stale-stage cleanup budget (left " + left + ")");
            NeedForeign(foreign,"first budget backup");
            NeedRetained(history,manual,pinned,manualBytes,manualHash,pinnedBytes,pinnedHash,"budget sweep with foreign .auto-* names");
            Need(Archives.History(history).All(s => !s.Damaged),"all snapshots remain valid after the budget sweep");

            Touch(fx,"budget-sweep-1");
            string made2 = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","beforeLaunch",null);
            Need(made2 != null && valid.All(d => !Directory.Exists(d)) && Stages(history) == 0,
                "a later backup removes the remaining valid stale stages while foreign .auto-* names stay");
            NeedForeign(foreign,"second budget backup");
            NeedRetained(history,manual,pinned,manualBytes,manualHash,pinnedBytes,pinnedHash,"second budget sweep with foreign .auto-* names");
            Need(Archives.History(history).All(s => !s.Damaged),"all snapshots remain valid after second budget sweep");
            foreach (string dir in foreign) Files.RemoveTree(dir);
            Need(Stages(history) == 0 && foreign.All(d => !Directory.Exists(d)),"foreign test entries are cleaned after the assertions");
        }
    }

    static void CheckRecovery(string root) {
        using (var fx = new ReliabilityFixture(Path.Combine(root,"recovery"),"fx").Seed()) {
            string history = fx.History;
            Touch(fx,"v1");
            string snap1 = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","beforeLaunch",null);
            Touch(fx,"v2");
            string snap2 = AutoSaveBackup.Backup(fx.Prefs,history,"test-build","afterExit",null);
            Need(snap1 != null && snap2 != null && SaveSnapshotsContract(snap1,fx),"automatic snapshots map to the recovery contract");
            var source = new SaveSnapshots(fx.Prefs,history,"test-build");
            string beforeRestore = fx.DigestText(fx.Data);
            var tx = source.Prepare(snap1);
            Archives.RestoreStep = name => { if (name == "afterLiveIn") throw new IOException("injected restore failure"); };
            try {
                tx.Apply();
                tx.Commit();
                Need(false,"the injected restore failure should throw");
            } catch (IOException e) {
                Need(e.Message == "injected restore failure","the restore failure is the injected one");
                if (tx.Applied) tx.Rollback();
            } finally { Archives.RestoreStep = null; }
            Need(fx.DigestText(fx.Data) == beforeRestore,"a failed restore of an automatic snapshot rolls back to the pre-restore saves");
            var restored = source.Prepare(snap1);
            restored.Apply();
            restored.Commit();
            Need(fx.ReadText(Path.Combine(fx.Data,"auto-probe.txt")) == "v1","the automatic snapshot restores the saved contents");
            Need(File.Exists(snap1) && File.Exists(snap2) && Archives.History(history).All(s => !s.Damaged),"existing automatic snapshots remain valid after recovery");
        }
    }

    internal static void Run(string root) {
        if (!Directory.Exists(root)) Directory.CreateDirectory(root);
        AutoSaveBackup.Step = null;
        try {
            CheckGuardAndBoundaries(root);
            CheckGuardFlips(root);
            CheckRetention(root);
            CheckFailureSafety(root);
            CheckFinalVerifyFailure(root);
            CheckPinsFailClosed(root);
            CheckCleanupFailure(root);
            CheckStaleStages(root);
            CheckStaleBudget(root);
            CheckRecovery(root);
            Shell.AutoSaveRecoveryUiChecks(Path.Combine(root,"ui-recovery"));
        } finally { AutoSaveBackup.Step = null; }
        Console.WriteLine("autoSaveBackup: automatic snapshots only at beforeLaunch/afterExit boundaries outside gameplay and blocked by held/playing guard, including guard flips before publish/prune; SaveSnapshots contract verified; automatic retention capped with byte/hash-identical manual/pinned copies exempt; injected write/verify/rename/final-verify/prune failures, corrupt/unreadable pins and cleanup failure preserve every known-good copy, clean stages when possible, restore stage markers, and report through Session.Run without stopping gameplay; bounded fail-closed stale hidden stage sweeps remove only safe unlocked .auto stages, count only exact .auto-<32hex> candidates so foreign .auto-* names never consume budget, preserve active/leased/recent/reparse/foreign/oversized entries and never break backups/pruning/session; automatic snapshots restore and roll back with archival recovery; Saves tab Copies list discovers automatic beforeLaunch/afterExit rows and restores/rolls back through confirmation sheet with playing/held guards");
    }
}

internal sealed partial class Shell {
    static void A2BNeed(bool ok,string what) { if (!ok) throw new InvalidOperationException("autoSaveBackup ui: " + what); }
    static void A2BTouch(ReliabilityFixture fx,string value) { fx.WriteText(Path.Combine(fx.Data,"auto-probe.txt"),value); }
    static Problem A2BProblem(Action act) { try { act(); } catch (Problem p) { return p; } return null; }
    static string A2BSha(string path) { using (var stream = File.OpenRead(path)) return Files.Hash(stream); }
    static List<string> A2BTexts(object node) { return LogicalTexts(node).ToList(); }
    static Button A2BButton(object node,string label) {
        return LogicalAll<Button>(node).FirstOrDefault(b => NameOf(b) == label || (b.Content as string) == label);
    }
    static void A2BClick(Button button) {
        if (button == null) throw new InvalidOperationException("autoSaveBackup ui: missing button");
        button.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
    }
    static ActItem A2BRow(Shell shell,string snapshot) {
        return shell.historyList.Items.Cast<ActItem>().Single(i => i.Tag is Snapshot && Files.Names.Equals(((Snapshot)i.Tag).Path,snapshot));
    }
    static Button A2BRestoreButton(ListBoxItem row,string restoreLabel) {
        var button = LogicalAll<Button>(row).FirstOrDefault(b => NameOf(b).StartsWith(restoreLabel + ", ",StringComparison.Ordinal));
        if (button == null) throw new InvalidOperationException("autoSaveBackup ui: snapshot row has no Restore action");
        return button;
    }

    // Synthetic Shell verification of the existing details > Saves > Copies
    // recovery path: automatic beforeLaunch/afterExit snapshots are discoverable
    // beside manual copies, row Restore uses the confirmation sheet with
    // playing/held guards, and confirmed or failed restores preserve source
    // snapshots/unrelated files and roll back exact live save bytes.
    internal static void AutoSaveRecoveryUiChecks(string root) {
        Directory.CreateDirectory(root);
        UiContext();
        bool still = Motion.Still; Motion.Still = true;
        var probe = EngineRunningProbe; EngineRunningProbe = () => false;
        string historySetting = Environment.GetEnvironmentVariable("COROQ_SAVE_HISTORY");
        string shotsSetting = Environment.GetEnvironmentVariable("COROQ_SCREENSHOTS");
        Environment.SetEnvironmentVariable("COROQ_SAVE_HISTORY","1");
        try {
            using (var fx = new ReliabilityFixture(root,"history-ui").Seed()) {
                string exe = fx.Resolve("Games/Runner/title.exe");
                fx.WriteText(exe,"synthetic stand-in");
                string shots = Directory.CreateDirectory(fx.Resolve("Screenshots")).FullName;
                Environment.SetEnvironmentVariable("COROQ_SCREENSHOTS",shots);
                fx.Prefs.library.Add(new GameEntry { path = exe, title = "Runner", console = "series-x", shaders = "never" });
                fx.Prefs.onboarded = true; fx.Prefs.language = "en"; fx.Prefs.prepLevel = "essential";
                fx.Prefs.lastVersion = Product.Version; fx.Prefs.whatsNewSeen = Product.Version;
                fx.Prefs.recent = 100; fx.Prefs.days = 365;
                fx.Prefs.Write(fx.Home);
                var game = fx.Prefs.library.Single(g => g.path == exe);
                string unrelated = fx.Resolve("Documents/keep.txt");
                fx.WriteText(unrelated,"unrelated user file stays while a save copy is restored\n");
                A2BTouch(fx,"auto-v1");
                string v1Digest = fx.DigestText(fx.Data);
                string auto1 = AutoSaveBackup.Backup(fx.Prefs,fx.History,"test-build","beforeLaunch",null);
                A2BNeed(auto1 != null && File.Exists(auto1),"automatic beforeLaunch snapshot exists for UI recovery");
                A2BTouch(fx,"auto-v2");
                string v2Digest = fx.DigestText(fx.Data);
                string auto2 = AutoSaveBackup.Backup(fx.Prefs,fx.History,"test-build","afterExit",null);
                A2BNeed(auto2 != null && File.Exists(auto2),"automatic afterExit snapshot exists for UI recovery");
                string manual = Archives.Write(fx.Data,fx.History,"test-build","manual","Manual keep");
                A2BNeed(manual != null && File.Exists(manual),"manual snapshot coexists for UI recovery");
                A2BTouch(fx,"live-v3");
                string liveDigest = fx.DigestText(fx.Data);
                A2BNeed(v1Digest != v2Digest && liveDigest != v2Digest,"synthetic save state changed between automatic backups and live mutation");
                string auto1Sha = A2BSha(auto1), auto2Sha = A2BSha(auto2), manualSha = A2BSha(manual);
                var shell = new Shell(fx.Home,fx.Prefs,false) { view = new Size(1280,800) };
                try {
                    shell.current = game; shell.page = "details"; shell.detailsTab = "saves"; shell.Draw();
                    string settingsSha = A2BSha(fx.SettingsFile), graphicsSha = A2BSha(fx.Graphics("1111111111111111")), keybindsSha = A2BSha(fx.KeybindsFile), unrelatedSha = A2BSha(unrelated);
                    string localDigest = fx.DigestText(fx.Local), presetsDigest = fx.DigestText(fx.PresetsFolder);
                    Action<string> unchanged = delegate(string when) {
                        A2BNeed(A2BSha(fx.SettingsFile) == settingsSha && A2BSha(fx.Graphics("1111111111111111")) == graphicsSha && A2BSha(fx.KeybindsFile) == keybindsSha
                            && A2BSha(unrelated) == unrelatedSha && fx.DigestText(fx.Local) == localDigest && fx.DigestText(fx.PresetsFolder) == presetsDigest,
                            "unrelated settings/graphics/keybinds/local/presets/user files unchanged: " + when);
                    };
                    A2BNeed(shell.page == "details" && shell.detailsTab == "saves" && shell.historyList != null && shell.historyList.Visibility == Visibility.Visible
                        && shell.historyList.Items.Count == 3,"details Saves tab Copies list shows both automatic snapshots and the manual copy");
                    var row1 = A2BRow(shell,auto1); var row2 = A2BRow(shell,auto2); var rowManual = A2BRow(shell,manual);
                    A2BNeed(A2BTexts(row1).Any(t => t != null && t.Contains(shell.T("beforeLaunch"))),"automatic beforeLaunch row shows its reason in Copies");
                    A2BNeed(A2BTexts(row2).Any(t => t != null && t.Contains(shell.T("afterExit"))),"automatic afterExit row shows its reason in Copies");
                    A2BNeed(A2BTexts(rowManual).Any(t => t != null && t.Contains("Manual keep")),"manual row stays in Copies");
                    string restoreLabel = shell.T("restore").TrimEnd('\u2026');
                    var restore1 = A2BRestoreButton(row1,restoreLabel);
                    A2BNeed(A2BRestoreButton(row2,restoreLabel) != null && A2BRestoreButton(rowManual,restoreLabel) != null,"every valid copy row has a Restore action");
                    row1.IsSelected = true;
                    A2BNeed(restore1.Visibility == Visibility.Visible,"selecting an automatic row reveals its Restore action");
                    var menuRestore = shell.CopyMenu((Snapshot)row1.Tag).Single(e => e != null && e.Label == shell.T("restore"));
                    A2BNeed(menuRestore.Off == null,"row menu Restore is offered for an automatic copy while idle");
                    unchanged("after opening Saves tab");

                    EngineRunningProbe = () => true;
                    shell.toastHost.Children.Clear();
                    var heldMenu = A2BProblem(() => shell.RestoreCopy((Snapshot)row1.Tag));
                    A2BNeed(heldMenu != null && heldMenu.Message == "savesHeld" && shell.overlay.Children.Count == 0,
                        "engine-held restore handler refuses savesHeld before a confirmation sheet");
                    A2BClick(restore1);
                    A2BNeed(shell.overlay.Children.Count == 0 && A2BTexts(shell.toastHost).Contains(shell.T("failedTitle")) && A2BTexts(shell.toastHost).Contains(shell.T("savesHeld")),
                        "engine-held Restore click reports failedTitle/savesHeld without opening a sheet");
                    A2BNeed(fx.DigestText(fx.Data) == liveDigest && A2BSha(auto1) == auto1Sha && A2BSha(auto2) == auto2Sha && A2BSha(manual) == manualSha
                        && Archives.History(fx.History).All(s => s.Info == null || s.Info.reason != "beforeRestore"),"engine-held restore refusal changes no save or snapshot");
                    EngineRunningProbe = () => false;
                    shell.warmGame = game;
                    var warm = A2BProblem(() => shell.RestoreCopy((Snapshot)row1.Tag));
                    A2BNeed(warm != null && warm.Message == "savesHeld" && shell.overlay.Children.Count == 0,"warm/held preparation refuses restore before a sheet");
                    shell.warmGame = null;

                    shell.playing = true; shell.playGame = game; shell.playStarted = DateTime.UtcNow; shell.sessionConsole = "series-x";
                    shell.RenderPage(false);
                    A2BNeed(shell.lastPageFailure == null,"Saves tab renders without page failure while playing: " + (shell.lastPageFailure == null ? "" : shell.lastPageFailure.GetType().Name + ": " + shell.lastPageFailure.Message));
                    A2BNeed(shell.historyList != null && shell.historyList.Items.Count == 3,"Copies list stays rebuilt while playing");
                    var playRow1 = A2BRow(shell,auto1);
                    var playRestore = A2BRestoreButton(playRow1,restoreLabel);
                    A2BNeed(!playRestore.IsEnabled && (playRestore.ToolTip as string) == shell.T("whilePlaying"),
                        "playing disables automatic copy Restore and shows whilePlaying");
                    var playMenu = shell.CopyMenu((Snapshot)playRow1.Tag).Single(e => e != null && e.Label == shell.T("restore"));
                    A2BNeed(playMenu.Off == shell.T("whilePlaying"),"playing marks row-menu Restore whilePlaying");
                    var playRefused = A2BProblem(() => shell.RestoreCopy((Snapshot)playRow1.Tag));
                    A2BNeed(playRefused != null && playRefused.Message == "savesHeld" && shell.overlay.Children.Count == 0,"playing restore handler refuses savesHeld before a sheet");
                    A2BNeed(fx.DigestText(fx.Data) == liveDigest && A2BSha(auto1) == auto1Sha && A2BSha(auto2) == auto2Sha && A2BSha(manual) == manualSha,
                        "playing restore refusal changes no save or snapshot");
                    shell.playing = false; shell.playGame = null; shell.playStarted = default(DateTime); shell.sessionConsole = null;
                    shell.RenderPage(false);
                    A2BNeed(shell.lastPageFailure == null,"Saves tab renders without page failure after playing");

                    shell.toastHost.Children.Clear();
                    var idleRow1 = A2BRow(shell,auto1);
                    var idleRestore = A2BRestoreButton(idleRow1,restoreLabel);
                    idleRow1.IsSelected = true;
                    A2BClick(idleRestore);
                    A2BNeed(shell.overlay.Children.Count == 1,"row Restore opens the confirmation sheet");
                    string when1 = shell.Dated(((Snapshot)idleRow1.Tag).Time);
                    var sheetTexts = A2BTexts(shell.overlay);
                    A2BNeed(sheetTexts.Contains(shell.T("restoreAsk"))
                        && sheetTexts.Any(t => t != null && t.Contains(shell.T("saveReplaceBody")))
                        && sheetTexts.Any(t => t != null && t.Contains(when1))
                        && A2BButton(shell.overlay,restoreLabel) != null && A2BButton(shell.overlay,shell.T("cancel")) != null,
                        "restore confirmation names the automatic copy date and shows body/confirm/cancel");
                    unchanged("with restore confirmation open");
                    A2BNeed(fx.DigestText(fx.Data) == liveDigest && A2BSha(auto1) == auto1Sha
                        && Archives.History(fx.History).All(s => s.Info == null || s.Info.reason != "beforeRestore"),"opening restore confirmation changes no live save or snapshot");
                    A2BClick(A2BButton(shell.overlay,shell.T("cancel")));
                    A2BNeed(shell.overlay.Children.Count == 0 && fx.DigestText(fx.Data) == liveDigest && A2BSha(auto1) == auto1Sha
                        && Archives.History(fx.History).All(s => s.Info == null || s.Info.reason != "beforeRestore"),"cancelling restore confirmation leaves live saves and automatic snapshot untouched");

                    A2BClick(idleRestore);
                    A2BNeed(shell.overlay.Children.Count == 1,"restore confirmation reopens for guard-flip check");
                    EngineRunningProbe = () => true;
                    shell.toastHost.Children.Clear();
                    A2BClick(A2BButton(shell.overlay,restoreLabel));
                    A2BNeed(shell.overlay.Children.Count == 0 && !shell.working
                        && A2BTexts(shell.toastHost).Contains(shell.T("failedTitle")) && A2BTexts(shell.toastHost).Contains(shell.T("savesHeld"))
                        && fx.DigestText(fx.Data) == liveDigest && A2BSha(auto1) == auto1Sha
                        && Archives.History(fx.History).All(s => s.Info == null || s.Info.reason != "beforeRestore"),
                        "held flip before confirm refuses savesHeld and closes without restoring");
                    EngineRunningProbe = () => false;

                    shell.toastHost.Children.Clear();
                    shell.RenderPage(false);
                    var restoreRow = A2BRow(shell,auto1);
                    var restoreButton = A2BRestoreButton(restoreRow,restoreLabel);
                    restoreRow.IsSelected = true;
                    A2BClick(restoreButton);
                    A2BNeed(shell.overlay.Children.Count == 1,"restore confirmation opens before confirmed UI restore");
                    A2BClick(A2BButton(shell.overlay,restoreLabel));
                    A2BNeed(shell.working,"confirmed UI restore starts a background action");
                    PumpUntil(() => !shell.working,20000,"UI restore of automatic snapshot");
                    A2BNeed(fx.DigestText(fx.Data) == v1Digest,"UI restore replaces live saves with automatic beforeLaunch snapshot bytes");
                    A2BNeed(A2BSha(auto1) == auto1Sha && A2BSha(auto2) == auto2Sha && A2BSha(manual) == manualSha,
                        "UI restore leaves automatic/manual source snapshots byte-identical");
                    var afterRestore = Archives.History(fx.History);
                    A2BNeed(afterRestore.All(s => !s.Damaged) && afterRestore.Count == 4
                        && afterRestore.Count(s => s.Info != null && s.Info.reason == "beforeRestore") == 1,
                        "UI restore keeps a beforeRestore snapshot and all prior copies valid");
                    string beforeRestore = afterRestore.Single(s => s.Info != null && s.Info.reason == "beforeRestore").Path;
                    string inspect = Directory.CreateDirectory(fx.Resolve("inspect-before-restore")).FullName;
                    Archives.Inspect(beforeRestore,inspect);
                    A2BNeed(fx.DigestText(inspect) == liveDigest,"beforeRestore snapshot preserves exact pre-restore live save contents");
                    A2BNeed(shell.historyList != null && shell.historyList.Items.Count == 4,"Saves tab Copies list refreshes with beforeRestore after UI restore");
                    var beforeRow = A2BRow(shell,beforeRestore);
                    A2BNeed(A2BTexts(beforeRow).Any(t => t != null && t.Contains(shell.T("beforeRestore"))),"refreshed Copies row shows the beforeRestore reason");
                    A2BRestoreButton(beforeRow,restoreLabel);
                    unchanged("after confirmed UI restore");

                    string beforeRestoreSha = A2BSha(beforeRestore);
                    var failRow2 = A2BRow(shell,auto2);
                    var failRestore2 = A2BRestoreButton(failRow2,restoreLabel);
                    failRow2.IsSelected = true;
                    shell.toastHost.Children.Clear();
                    Archives.RestoreStep = delegate(string step) { if (step == "afterLiveIn") throw new IOException("injected UI restore failure"); };
                    try {
                        A2BClick(failRestore2);
                        A2BNeed(shell.overlay.Children.Count == 1,"restore confirmation opens for injected UI failure");
                        A2BClick(A2BButton(shell.overlay,restoreLabel));
                        A2BNeed(shell.working,"injected UI restore starts a background action");
                        PumpUntil(() => !shell.working && A2BTexts(shell.toastHost).Any(t => t != null && t.Contains("injected UI restore failure")),20000,"UI restore failure toast and rollback");
                    } finally { Archives.RestoreStep = null; }
                    A2BNeed(fx.DigestText(fx.Data) == v1Digest,"failed UI restore rolls back live saves to exact pre-restore bytes");
                    A2BNeed(A2BSha(auto1) == auto1Sha && A2BSha(auto2) == auto2Sha && A2BSha(manual) == manualSha && A2BSha(beforeRestore) == beforeRestoreSha,
                        "failed UI restore preserves source/prior known-good snapshots byte-identical");
                    var afterFailure = Archives.History(fx.History);
                    A2BNeed(afterFailure.All(s => !s.Damaged) && afterFailure.Count == 5
                        && afterFailure.Count(s => s.Info != null && s.Info.reason == "beforeRestore") == 2,
                        "failed UI restore keeps a fresh beforeRestore copy and leaves history valid");
                    A2BNeed(!File.Exists(Path.Combine(fx.History,Archives.MarkerFile)) && Directory.GetFiles(fx.History,Archives.LeftFiles).Length == 0
                        && Directory.GetDirectories(fx.Root,".indica-*").Length == 0,"failed UI restore cleans markers and staging folders");
                    A2BNeed(shell.historyList != null && shell.historyList.Items.Count == 5 && A2BTexts(shell.toastHost).Contains(shell.T("failedTitle")),
                        "failed UI restore refreshes Copies and reports failure");
                    var failureBeforeRow = afterFailure.First(s => s.Info != null && s.Info.reason == "beforeRestore" && s.Path != beforeRestore);
                    A2BNeed(A2BTexts(A2BRow(shell,failureBeforeRow.Path)).Any(t => t != null && t.Contains(shell.T("beforeRestore"))),
                        "failed attempt's beforeRestore row is discoverable in Copies");
                    unchanged("after failed UI restore");
                } finally { shell.Close(); }
            }
        } finally {
            Environment.SetEnvironmentVariable("COROQ_SAVE_HISTORY",historySetting);
            Environment.SetEnvironmentVariable("COROQ_SCREENSHOTS",shotsSetting);
            EngineRunningProbe = probe; Motion.Still = still;
        }
        Console.WriteLine("autoSaveBackup surfaces: Saves > Copies lists automatic beforeLaunch/afterExit snapshots with manual copies and restore actions; confirmation sheet cancel, engine-held/warm/playing handler and disabled-row guards, held flip before confirm, confirmed UI restore with beforeRestore preservation/source untouched, and injected UI restore failure rollback are synthetic-tested");
    }
}

}
