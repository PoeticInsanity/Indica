// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;

namespace Coroq {
// Synthetic proof for the 0.4.0 save snapshot/restore component. It reuses
// ReliabilityFixture, existing SaveChecks.save layout, Archives verification
// and injected restore failures; it never reads a live save or profile.
internal static class SaveSnapshotsChecks {
    const string Game1 = "1111111111111111";

    static void Need(bool ok,string what) {
        if (!ok) throw new InvalidOperationException("saveSnapshots: " + what);
    }

    static string Sha(byte[] data) {
        using (var stream = new MemoryStream(data)) return Files.Hash(stream);
    }

    static string FileSha(string path) { return Sha(File.ReadAllBytes(path)); }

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
        string parent = Path.Combine(root,"save-snapshots");
        Directory.CreateDirectory(parent);
        using (var fx = new ReliabilityFixture(parent,"case").Seed()) {
            Need(Files.Names.Equals(Files.Full(fx.Prefs.ActiveData),Files.Full(fx.Data)),"fixture has no active player profile");
            string unrelated = fx.Resolve("Documents/keep.txt");
            fx.WriteText(unrelated,"unrelated user file stays\n");
            string settingsSha = FileSha(fx.SettingsFile), graphicsSha = FileSha(fx.Graphics(Game1)), keybindsSha = FileSha(fx.KeybindsFile);
            string unrelatedSha = FileSha(unrelated), presetsDigest = fx.DigestText(fx.PresetsFolder), localDigest = fx.DigestText(fx.Local);
            Action<string> unchanged = delegate(string when) {
                Need(FileSha(fx.SettingsFile) == settingsSha && FileSha(fx.Graphics(Game1)) == graphicsSha && FileSha(fx.KeybindsFile) == keybindsSha
                    && FileSha(unrelated) == unrelatedSha && fx.DigestText(fx.PresetsFolder) == presetsDigest && fx.DigestText(fx.Local) == localDigest,
                    "unrelated settings/local/QoL/mod/user files unchanged: " + when);
            };

            string firstSave = Path.Combine(fx.SaveProvider,SaveFiles.Folder("SARC0042"));
            string firstBlob = Path.Combine(firstSave,"v1","0");
            byte[] firstOriginal = File.ReadAllBytes(firstBlob);
            string secondSave = SaveChecks.Save(fx.SaveProvider,"SARC0043","Second Harbor",1,1024,17);
            string baselineData = fx.DigestText(fx.Data);
            var component = new SaveSnapshots(fx.Prefs,fx.History,"fixture-build");
            Need(component.Name == "save-snapshots" && component.Scope == RecoveryScope.SaveData,"component identifies the save snapshot source");

            string snapshot = component.Create("manual","fixture snapshot");
            Need(File.Exists(snapshot) && Files.Within(Files.Full(snapshot),Files.Full(fx.History)),"snapshot is written under the fixture history");
            string snapshotSha = FileSha(snapshot);
            RecoveryManifest manifest = component.Inspect(snapshot);
            string error;
            Need(ReliabilityContract.ValidManifest(manifest,out error),"snapshot maps to a valid recovery manifest: " + error);
            Need(manifest.Scope == RecoveryScope.SaveData && manifest.Reason == "manual" && manifest.Label == "fixture snapshot","snapshot manifest metadata is preserved");
            var baseline = fx.Digest(fx.Data);
            Need(manifest.Entries.Count == baseline.Count && manifest.Entries.All(entry => baseline.ContainsKey(entry.Path)
                && String.Equals(baseline[entry.Path],entry.Size.ToString(System.Globalization.CultureInfo.InvariantCulture) + ":" + entry.Sha256.ToLowerInvariant(),StringComparison.Ordinal)),
                "snapshot manifest entries match every synthetic save file exactly");
            Archives.Pin(fx.History,snapshot,true);
            Need(Archives.Pinned(fx.History).Contains(Path.GetFileName(snapshot)),"prior snapshot is pinned");
            unchanged("after snapshot creation");

            byte[] mutated = (byte[])firstOriginal.Clone();
            mutated[mutated.Length - 1] ^= 0xFF;
            fx.WriteBytes(firstBlob,mutated);
            Files.RemoveTree(secondSave);
            string laterSave = SaveChecks.Save(fx.SaveProvider,"SARC0099","Later Harbor",1,1024,23);
            string mutatedData = fx.DigestText(fx.Data);
            Need(mutatedData != baselineData && !File.Exists(Path.Combine(secondSave,"v1","0")) && File.Exists(Path.Combine(laterSave,"v1","0"))
                && !File.ReadAllBytes(firstBlob).SequenceEqual(firstOriginal),"synthetic saves were mutated, deleted and added before restore");
            Need(FileSha(snapshot) == snapshotSha,"snapshot remains intact after live save mutations");
            unchanged("after live save mutations");

            string damaged = fx.Resolve("damaged-snapshot.zip");
            File.WriteAllText(damaged,"not a save snapshot");
            bool refused = false;
            try { component.Prepare(damaged); } catch (InvalidDataException) { refused = true; } catch (Problem) { refused = true; }
            Need(refused && fx.DigestText(fx.Data) == mutatedData && FileSha(snapshot) == snapshotSha,"damaged snapshot is refused before live saves change");
            Need(!File.Exists(Path.Combine(fx.History,Archives.MarkerFile)) && Directory.GetFiles(fx.History,Archives.LeftFiles).Length == 0
                && Directory.GetDirectories(fx.Root,".indica-*").Length == 0,"damaged snapshot leaves no staging or marker");
            unchanged("after damaged snapshot refusal");

            try {
                foreach (string step in new[] { "beforeSnapshot","afterSnapshot","beforeLiveMove","afterLiveAside","afterLiveIn" }) {
                    string failAt = step;
                    Archives.RestoreStep = delegate(string reached) { if (reached == failAt) throw new IOException("injected restore failure at " + reached); };
                    IRecoveryTransaction failed = component.Prepare(snapshot);
                    Need(!failed.Applied && fx.DigestText(fx.Data) == mutatedData,"prepare captures without changing live saves: " + failAt);
                    bool threw = false;
                    try { failed.Apply(); } catch (IOException e) { threw = e.Message == "injected restore failure at " + failAt; }
                    Need(threw && failed.Applied,"injected failure leaves Applied set for rollback: " + failAt);
                    if (failAt == "afterLiveAside") Need(!Directory.Exists(fx.Data),"failure after live-aside leaves the live folder moved aside: " + failAt);
                    if (failAt == "afterLiveIn") Need(fx.DigestText(fx.Data) == baselineData,"failure after live-in leaves restored files exposed before rollback: " + failAt);
                    failed.Rollback();
                    Need(!failed.Applied,"rollback clears Applied: " + failAt);
                    Need(fx.DigestText(fx.Data) == mutatedData,"rollback restores exact pre-restore bytes: " + failAt);
                    Need(FileSha(snapshot) == snapshotSha && Archives.Pinned(fx.History).Contains(Path.GetFileName(snapshot)),"prior snapshot and pin stay intact: " + failAt);
                    Need(!File.Exists(Path.Combine(fx.History,Archives.MarkerFile)) && Directory.GetFiles(fx.History,Archives.LeftFiles).Length == 0
                        && Directory.GetDirectories(fx.Root,".indica-*").Length == 0,"rollback leaves no marker or staging: " + failAt);
                    unchanged("after rollback " + failAt);
                }
            } finally { Archives.RestoreStep = null; }

            IRecoveryTransaction restore = component.Prepare(snapshot);
            Need(!restore.Applied && fx.DigestText(fx.Data) == mutatedData,"successful prepare leaves live saves unchanged");
            unchanged("after successful prepare");
            restore.Apply();
            Need(restore.Applied && fx.DigestText(fx.Data) == baselineData,"successful apply restores the exact snapshot bytes");
            unchanged("after successful apply");
            restore.Commit();
            Need(!restore.Applied && fx.DigestText(fx.Data) == baselineData,"successful commit keeps the exact restored bytes");
            Need(File.ReadAllBytes(firstBlob).SequenceEqual(firstOriginal) && Directory.Exists(secondSave) && !Directory.Exists(laterSave),
                "mutated save is restored, deleted save is back, post-snapshot save is gone");
            Need(FileSha(snapshot) == snapshotSha && Archives.Pinned(fx.History).Contains(Path.GetFileName(snapshot))
                && Archives.Inspect(snapshot,null).files.Count == baseline.Count,"prior snapshot and pin remain intact after successful restore");
            Need(!File.Exists(Path.Combine(fx.History,Archives.MarkerFile)) && Directory.GetFiles(fx.History,Archives.LeftFiles).Length == 0
                && Directory.GetDirectories(fx.Root,".indica-*").Length == 0,"successful restore leaves no marker or staging");
            unchanged("after successful restore");

            var beforeRestore = Archives.History(fx.History).FirstOrDefault(item => !item.Damaged && item.Info != null && item.Info.reason == "beforeRestore");
            Need(beforeRestore != null,"successful restore keeps a beforeRestore snapshot");
            string inspect = fx.Resolve("inspect-before-restore");
            Directory.CreateDirectory(inspect);
            Archives.Inspect(beforeRestore.Path,inspect);
            Need(fx.DigestText(inspect) == mutatedData,"beforeRestore snapshot preserves the exact pre-restore state");
            unchanged("after inspecting beforeRestore snapshot");
        }
        using (var absent = new ReliabilityFixture(parent,"absent").Seed()) {
            string unrelated = absent.Resolve("Documents/absent-keep.txt");
            absent.WriteText(unrelated,"unrelated user file stays while saves are absent\n");
            string settingsSha = FileSha(absent.SettingsFile), graphicsSha = FileSha(absent.Graphics(Game1)), keybindsSha = FileSha(absent.KeybindsFile);
            string unrelatedSha = FileSha(unrelated), presetsDigest = absent.DigestText(absent.PresetsFolder), localDigest = absent.DigestText(absent.Local);
            Action<string> unchanged = delegate(string when) {
                Need(FileSha(absent.SettingsFile) == settingsSha && FileSha(absent.Graphics(Game1)) == graphicsSha && FileSha(absent.KeybindsFile) == keybindsSha
                    && FileSha(unrelated) == unrelatedSha && absent.DigestText(absent.PresetsFolder) == presetsDigest && absent.DigestText(absent.Local) == localDigest,
                    "absent-destination unrelated settings/local/QoL/mod/user files unchanged: " + when);
            };
            string baselineData = absent.DigestText(absent.Data);
            var component = new SaveSnapshots(absent.Prefs,absent.History,"fixture-build-absent");
            string snapshot = component.Create("manual","absent fixture snapshot");
            string snapshotSha = FileSha(snapshot);
            Archives.Pin(absent.History,snapshot,true);
            int snapshotFiles = Archives.Inspect(snapshot,null).files.Count;
            Need(snapshotFiles > 0 && Archives.Pinned(absent.History).Contains(Path.GetFileName(snapshot)),"absent-destination snapshot is created and pinned");
            unchanged("after absent-destination snapshot creation");
            Files.RemoveTree(absent.Data);
            Need(!Directory.Exists(absent.Data),"pre-restore live destination is absent");
            Need(FileSha(snapshot) == snapshotSha,"snapshot remains intact after removing live destination");

            try {
                foreach (string step in new[] { "beforeSnapshot","afterSnapshot","beforeLiveMove","afterLiveAside","afterLiveIn" }) {
                    string failAt = step;
                    Archives.RestoreStep = delegate(string reached) { if (reached == failAt) throw new IOException("injected absent-destination failure at " + reached); };
                    IRecoveryTransaction failed = component.Prepare(snapshot);
                    Need(!failed.Applied && !Directory.Exists(absent.Data),"absent-destination prepare leaves destination absent: " + failAt);
                    bool threw = false;
                    try { failed.Apply(); } catch (IOException e) { threw = e.Message == "injected absent-destination failure at " + failAt; }
                    Need(threw && failed.Applied,"absent-destination injected failure keeps Applied set: " + failAt);
                    if (failAt == "afterLiveIn") Need(Directory.Exists(absent.Data) && absent.DigestText(absent.Data) == baselineData,
                        "absent-destination failure after live-in exposes the new live folder before rollback: " + failAt);
                    else Need(!Directory.Exists(absent.Data),"absent-destination failure before live-in leaves no live folder: " + failAt);
                    failed.Rollback();
                    Need(!failed.Applied && !Directory.Exists(absent.Data),"absent-destination rollback leaves no partial new live folder: " + failAt);
                    Need(FileSha(snapshot) == snapshotSha && Archives.Pinned(absent.History).Contains(Path.GetFileName(snapshot)),
                        "absent-destination rollback keeps prior snapshot and pin intact: " + failAt);
                    Need(!File.Exists(Path.Combine(absent.History,Archives.MarkerFile)) && Directory.GetFiles(absent.History,Archives.LeftFiles).Length == 0
                        && Directory.GetDirectories(absent.Root,".indica-*").Length == 0,"absent-destination rollback cleans markers and staging: " + failAt);
                    unchanged("absent-destination rollback " + failAt);
                }
            } finally { Archives.RestoreStep = null; }

            IRecoveryTransaction restored = component.Prepare(snapshot);
            Need(!restored.Applied && !Directory.Exists(absent.Data),"absent-destination successful prepare leaves destination absent");
            restored.Apply();
            Need(restored.Applied && Directory.Exists(absent.Data) && absent.DigestText(absent.Data) == baselineData,
                "absent-destination successful apply restores the exact snapshot bytes");
            unchanged("absent-destination after successful apply");
            restored.Commit();
            Need(!restored.Applied && absent.DigestText(absent.Data) == baselineData && Archives.Inspect(snapshot,null).files.Count == snapshotFiles
                && FileSha(snapshot) == snapshotSha && Archives.Pinned(absent.History).Contains(Path.GetFileName(snapshot)),
                "absent-destination successful commit keeps restored bytes, snapshot and pin");
            Need(!File.Exists(Path.Combine(absent.History,Archives.MarkerFile)) && Directory.GetFiles(absent.History,Archives.LeftFiles).Length == 0
                && Directory.GetDirectories(absent.Root,".indica-*").Length == 0,"absent-destination successful restore leaves no marker or staging");
            unchanged("absent-destination after successful restore");

            var beforeRestore = Archives.History(absent.History).FirstOrDefault(item => !item.Damaged && item.Info != null && item.Info.reason == "beforeRestore");
            Need(beforeRestore != null && Archives.Inspect(beforeRestore.Path,null).files.Count == 0,
                "absent-destination beforeRestore snapshot records the empty pre-restore state");
        }
        Console.WriteLine("saveSnapshots: synthetic snapshot create/inspect/pin; mutate, delete and add saves; damaged snapshot refused before live mutation; injected failures at beforeSnapshot/afterSnapshot/beforeLiveMove/afterLiveAside/afterLiveIn roll back to exact pre-restore bytes while keeping prior snapshot/pin intact; successful restore exact; beforeRestore snapshot preserved; settings/local/QoL/mod/user files untouched; absent-destination injected failures and successful restore leave no partial new live folder, clean markers/staging and keep snapshot/pin/unrelated files intact with an empty beforeRestore snapshot");
    }
}
}
