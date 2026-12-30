// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

namespace Coroq {
internal static class SettingsBackupChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("settingsBackup: " + what); }
    static string Read(string path) { return File.ReadAllText(path); }
    static void Write(string path,string text) {
        Directory.CreateDirectory(Path.GetDirectoryName(path));
        File.WriteAllText(path,text);
    }
    internal static void Run(string root) {
        string dir = Path.Combine(root,"settings-backup");
        if (Directory.Exists(dir)) Directory.Delete(dir,true);
        string home = Path.Combine(dir,"Roaming","Indica"), local = Path.Combine(dir,"Local");
        var prefs = new Preferences { data = Path.Combine(dir,"data"), cache = Path.Combine(dir,"cache"), language = "en" };
        prefs.Write(home);
        string game = Path.Combine(home,"games","abc123");
        Write(Path.Combine(game,"graphics.json"),"{\"upscaler\":\"dlss\",\"version\":1}\n");
        Write(Path.Combine(game,"overlay.toml"),"[overlay]\nkey = \"Insert\"\n");
        Write(Path.Combine(home,"presets","Mine.json"),"{\"format\":\"coroq-preset\",\"name\":\"Mine\"}\n");
        string profilesText = "{\"schema\":1,\"profiles\":[{\"id\":\"p1\",\"name\":\"Mine\",\"device\":\"keyboard\"}],\"my\":null}\n";
        Write(Path.Combine(home,"keybinds",KeybindProfiles.FileName),profilesText);
        string qol = Path.Combine(local,"Indica","qol");
        Write(Path.Combine(qol,"state.json"),"{\"schema\":1}\n");
        Write(Path.Combine(qol,"live","FairRaces.ini"),"enabled=1\n");
        Write(Path.Combine(qol,"live","Kerosene","settings.ini"),"menu_key=F4\n");
        Write(Path.Combine(qol,"parked","spotify_radio","vi_radio.toml"),"auto_update = true\n");
        Write(Path.Combine(local,"Indica","mods","notes.ini"),"mods=1\n");
        File.WriteAllBytes(Path.Combine(local,"Indica","mods","big.dll"),new byte[]{ 1,2,3 });
        File.WriteAllBytes(Path.Combine(qol,"live","ViceHook.dll"),new byte[]{ 4,5,6 });

        string first = SettingsBackup.Write(home,prefs,"manual",null,local);
        Need(File.Exists(first) && SettingsBackup.List(home).Any(i => i.Valid && i.File == first),"a manual snapshot is listed");
        using (var disk = File.OpenRead(first))
        using (var zip = new ZipArchive(disk,ZipArchiveMode.Read)) {
            var names = zip.Entries.Select(e => e.FullName).ToList();
            Need(names.Contains("backup.json") && names.Contains("roaming/settings") && names.Contains("roaming/games/abc123/graphics.json")
                && names.Contains("roaming/games/abc123/overlay.toml") && names.Contains("roaming/presets/Mine.json") && names.Contains("local/qol/state.json")
                && names.Contains("local/qol/live/FairRaces.ini") && names.Contains("local/qol/live/Kerosene/settings.ini")
                && names.Contains("local/qol/parked/spotify_radio/vi_radio.toml") && names.Contains("local/mods/notes.ini")
                && names.Contains("roaming/keybinds/" + KeybindProfiles.FileName),
                "expected files are in the snapshot: " + String.Join(", ",names));
            Need(!names.Any(n => n.EndsWith(".dll",StringComparison.OrdinalIgnoreCase)),"payload binaries are never copied");
        }

        Write(Path.Combine(game,"graphics.json"),"{\"upscaler\":\"fsr\",\"version\":1}\n");
        Write(Path.Combine(qol,"state.json"),"{\"schema\":1,\"changed\":true}\n");
        Write(Path.Combine(qol,"parked","spotify_radio","vi_radio.toml"),"auto_update = false\n");
        Write(Path.Combine(home,"keybinds",KeybindProfiles.FileName),"{\"schema\":1,\"profiles\":[],\"my\":null}\n");
        prefs = SettingsBackup.Restore(home,prefs,first,local);
        Need(Read(Path.Combine(game,"graphics.json")).Contains("\"dlss\"") && Read(Path.Combine(qol,"state.json")) == "{\"schema\":1}\n"
            && Read(Path.Combine(qol,"parked","spotify_radio","vi_radio.toml")) == "auto_update = true\n"
            && Read(Path.Combine(home,"keybinds",KeybindProfiles.FileName)) == profilesText,
            "restore puts settings, live + parked QoL config and keybind profiles back: graphics=" + Read(Path.Combine(game,"graphics.json")) + " state=" + Read(Path.Combine(qol,"state.json")));
        Need(prefs != null && prefs.language == "en","restore returns the loaded preferences");
        var listed = SettingsBackup.List(home);
        Need(listed.Count(i => i.Valid) == 2 && listed.Any(i => i.Reason == "beforeRestore"),"restore keeps a before-restore snapshot");

        string damaged = Path.Combine(dir,"damaged.zip"); File.Copy(first,damaged);
        using (var disk = File.Open(damaged,FileMode.Open))
        using (var zip = new ZipArchive(disk,ZipArchiveMode.Update)) {
            var entry = zip.GetEntry("roaming/settings");
            string text; using (var reader = new StreamReader(entry.Open())) text = reader.ReadToEnd();
            entry.Delete();
            using (var writer = new StreamWriter(zip.CreateEntry("roaming/settings").Open())) writer.Write(text + "changed");
        }
        SettingsBackup.Manifest manifest;
        Need(!SettingsBackup.Inspect(damaged,out manifest),"a modified backup is refused");
        bool refused = false;
        try { SettingsBackup.Restore(home,prefs,damaged,local); } catch (InvalidDataException) { refused = true; }
        Need(refused,"restore refuses a damaged backup");

        string extra = Path.Combine(dir,"extra.zip"); File.Copy(first,extra);
        using (var disk = File.Open(extra,FileMode.Open))
        using (var zip = new ZipArchive(disk,ZipArchiveMode.Update))
        using (var writer = new StreamWriter(zip.CreateEntry("roaming/../../escape").Open())) writer.Write("x");
        SettingsBackup.Manifest extraManifest;
        Need(!SettingsBackup.Inspect(extra,out extraManifest),"an extra path is refused");

        for (int n = 0; n < SettingsBackup.Keep + 2; n++) SettingsBackup.Write(home,prefs,"manual",null,local);
        var kept = SettingsBackup.List(home);
        Need(kept.Count(i => i.Valid) == SettingsBackup.Keep,"older snapshots are pruned to " + SettingsBackup.Keep);

        // Whole-set rollback: a failure after some entries were written restores
        // every already-written target to its pre-restore bytes (or removes it if
        // it was absent before), keeps post-snapshot additions and the
        // beforeRestore snapshot, and leaves untouched entries as they were.
        string rb = Path.Combine(dir,"restore-rollback"), rbHome = Path.Combine(rb,"Roaming","Indica"), rbLocal = Path.Combine(rb,"Local");
        var rbPrefs = new Preferences { data = Path.Combine(rb,"data"), cache = Path.Combine(rb,"cache"), language = "en" };
        rbPrefs.Write(rbHome);
        string rbQol = Path.Combine(rbLocal,"Indica","qol"), rbMods = Path.Combine(rbLocal,"Indica","mods");
        Write(Path.Combine(rbQol,"live","a.ini"),"qol-before\n");
        Write(Path.Combine(rbMods,"notes.txt"),"mods-before\n");
        string rbSnapshot = SettingsBackup.Write(rbHome,rbPrefs,"manual",null,rbLocal);
        Write(Path.Combine(rbHome,"settings"),"{\"schema_version\":2,\"language\":\"fr\"}\n");
        File.Delete(Path.Combine(rbQol,"live","a.ini"));
        Write(Path.Combine(rbMods,"notes.txt"),"mods-changed\n");
        Write(Path.Combine(rbMods,"added.txt"),"added-after-snapshot\n");
        string rbSettingsBefore = Read(Path.Combine(rbHome,"settings")), rbNotesBefore = Read(Path.Combine(rbMods,"notes.txt"));
        int rbBackupsBefore = SettingsBackup.List(rbHome).Count;
        bool rbFailed = false;
        SettingsBackup.RestoreStep = delegate(int index,string target) {
            if (index == 2) throw new IOException("injected settings restore failure");
        };
        try { SettingsBackup.Restore(rbHome,rbPrefs,rbSnapshot,rbLocal); }
        catch (IOException e) { rbFailed = e.Message == "injected settings restore failure"; }
        finally { SettingsBackup.RestoreStep = null; }
        Need(rbFailed,"an injected restore failure after two writes is reported");
        Need(Read(Path.Combine(rbHome,"settings")) == rbSettingsBefore && !File.Exists(Path.Combine(rbQol,"live","a.ini"))
            && Read(Path.Combine(rbMods,"notes.txt")) == rbNotesBefore,"a partial settings restore rolls back written targets and removes targets that were absent");
        Need(File.Exists(Path.Combine(rbMods,"added.txt")) && SettingsBackup.List(rbHome).Count == rbBackupsBefore + 1
            && SettingsBackup.List(rbHome).Any(i => i.Valid && i.Reason == "beforeRestore"),"a failed restore keeps post-snapshot additions and its beforeRestore snapshot");
        rbPrefs = SettingsBackup.Restore(rbHome,rbPrefs,rbSnapshot,rbLocal);
        Need(Read(Path.Combine(rbQol,"live","a.ini")) == "qol-before\n" && Read(Path.Combine(rbMods,"notes.txt")) == "mods-before\n"
            && Read(Path.Combine(rbHome,"settings")).Contains("\"en\"") && File.Exists(Path.Combine(rbMods,"added.txt")),
            "a later successful settings restore restores the full set and still keeps post-snapshot additions");

        var en = new Locale("en");
        foreach (string key in new[]{"settingsBackup","settingsBackupHint","backupChoose","backupNone","backupReason.manual","backupReason.beforeRestore","backupRestore","backupRestoreTitle","backupRestored","backupNow","backupCreated"})
            foreach (string code in Locale.Codes)
                Need(!String.IsNullOrWhiteSpace(new Locale(code).T(key)),key + " " + code);
        foreach (string code in Locale.Codes) {
            Need(!String.IsNullOrWhiteSpace(new Locale(code).T("backupLine","a","b")),"backupLine " + code);
            Need(!String.IsNullOrWhiteSpace(new Locale(code).T("backupRestoreBody","x")),"backupRestoreBody " + code);
        }
        Console.WriteLine("settingsBackup: settings/graphics/overlay/presets/QoL config snapshotted without binaries, prune " + SettingsBackup.Keep + ", rollback + beforeRestore, partial-restore whole-set rollback keeps additions, damaged/extra refused, 9 locales");
    }
}
}
