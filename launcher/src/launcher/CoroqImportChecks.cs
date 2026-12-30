// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

namespace Coroq {
// Synthetic tests for the explicit opt-in Coroq save/storage import. Every
// source, profile and store is a disposable ReliabilityFixture; no live
// profile, save, game folder or personal directory is read or written.
internal static class CoroqImportChecks {
    const string TitleId = "4F1A22C0", SourceTitle = "4f1a22c0", Title2 = "22222222";
    const string Config = "00000000-0000-0000-0000-00004f1a22c0";

    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("coroqImport: " + what); }
    static readonly Func<bool> Free = () => false, Held = () => true;
    static byte[] Bytes(string text) { return Encoding.UTF8.GetBytes(text); }

    static Problem Refused(Action action) {
        try { action(); } catch (Problem p) { return p; }
        return null;
    }
    static string RefusedKey(Action action) {
        var p = Refused(action);
        return p == null ? null : p.Message;
    }

    static string Print(string root) {
        if (!Directory.Exists(root)) return "<none>";
        var lines = new List<string>();
        foreach (string folder in Directory.GetDirectories(root,"*",SearchOption.AllDirectories).OrderBy(p => p,StringComparer.OrdinalIgnoreCase))
            lines.Add("D " + folder.Substring(root.Length));
        foreach (string file in Directory.GetFiles(root,"*",SearchOption.AllDirectories).OrderBy(p => p,StringComparer.OrdinalIgnoreCase)) {
            var info = new FileInfo(file);
            lines.Add("F " + file.Substring(root.Length) + "|" + info.Length + "|" + info.LastWriteTimeUtc.Ticks + "|" + FileSha(file));
        }
        return String.Join("\n",lines);
    }
    static string FileSha(string path) {
        using (var sha = SHA256.Create())
        using (var stream = File.OpenRead(path))
            return String.Concat(sha.ComputeHash(stream).Select(b => b.ToString("x2")));
    }
    static string Names(IEnumerable<string> values) { return String.Join(",",values.OrderBy(v => v,StringComparer.OrdinalIgnoreCase).ToArray()); }
    static List<string> DirNames(string folder) {
        if (!Directory.Exists(folder)) return new List<string>();
        return Directory.GetDirectories(folder).Select(Path.GetFileName).ToList();
    }
    static string Provider(string data) { return Path.Combine(data,SourceTitle,"saves",SaveFiles.User,Config); }
    static string TargetProvider(string data) { return Path.Combine(data,TitleId,"saves",SaveFiles.User,Config); }

    static string AddOlder(string provider,string name,string caption) {
        string container = SaveChecks.Save(provider,name,caption,1,1200,7);
        string version = Path.Combine(container,"v1"), older = Path.Combine(provider,SaveFiles.FileName(name));
        Directory.CreateDirectory(older);
        File.Copy(Path.Combine(version,"0"),Path.Combine(older,SaveFiles.FileName(SaveFiles.DataBlob)));
        File.Copy(Path.Combine(version,"1"),Path.Combine(older,SaveFiles.FileName(SaveFiles.HeaderBlob)));
        File.WriteAllText(Path.Combine(older,".display"),name,new UTF8Encoding(false));
        Directory.Delete(container,true);
        return older;
    }

    static string BuildSource(ReliabilityFixture fx) {
        string source = Directory.CreateDirectory(fx.Resolve("Corq/data")).FullName;
        string provider = Provider(source);
        var day = new DateTime(2026,12,21,4,0,0,DateTimeKind.Utc);
        SaveChecks.Story(provider,"SARC0001","Harbor",1,1,day,0.412);
        SaveChecks.Story(provider,"SARC0004","Ferry old",1,2,day.AddDays(-1),0.25);
        SaveChecks.Story(provider,"SARC0004","Ferry new",2,3,day,0.55);
        AddOlder(provider,"SARC0007","Older road");
        string broken = SaveChecks.Save(provider,"SARC0006","Broken",1,512,6);
        File.WriteAllBytes(Path.Combine(broken,"v1","manifest"),new byte[0]);
        fx.WriteText(Path.Combine(source,SourceTitle,"storage","settings","settings.xml"),"<settings>from coroq</settings>\n");
        fx.WriteBytes(Path.Combine(source,SourceTitle,"storage","save-extra","chunk.dat"),new byte[]{ 1,2,3,4,5,6,7 });
        fx.WriteText(Path.Combine(source,Title2,"storage","meta","readme.txt"),"second title storage\n");
        fx.WriteText(Path.Combine(source,"logs","run.log"),"log\n");
        fx.WriteText(Path.Combine(source,"live","state.ini"),"live\n");
        fx.WriteText(Path.Combine(source,"session.lock"),"session\n");
        fx.WriteText(Path.Combine(source,"session-data","state.bin"),"session\n");
        fx.WriteText(Path.Combine(source,"crash-report.dmp"),"crash\n");
        fx.WriteText(Path.Combine(source,"mods","Some.dll"),"mod\n");
        fx.WriteText(Path.Combine(source,"cache","shader.bin"),"cache\n");
        fx.WriteText(Path.Combine(source,"credentials","token.txt"),"token\n");
        fx.WriteText(Path.Combine(source,"downloads","setup.exe"),"download\n");
        fx.WriteText(Path.Combine(source,"qol","state.json"),"{}\n");
        fx.WriteText(Path.Combine(source,"notes.txt"),"unsupported\n");
        fx.WriteText(Path.Combine(source,SourceTitle,"settings.ini"),"unsupported\n");
        string storage = Path.Combine(source,SourceTitle,"storage");
        fx.WriteText(Path.Combine(storage,"logs","x.log"),"log\n");
        fx.WriteText(Path.Combine(storage,"live","state.ini"),"live\n");
        fx.WriteText(Path.Combine(storage,"session-1.dat"),"session\n");
        fx.WriteText(Path.Combine(storage,"mods","x.dll"),"mod\n");
        fx.WriteText(Path.Combine(storage,"cache","x.bin"),"cache\n");
        fx.WriteText(Path.Combine(storage,"credentials","secret.txt"),"secret\n");
        fx.WriteText(Path.Combine(storage,"downloads","a.zip"),"zip\n");
        fx.WriteText(Path.Combine(storage,"binary.exe"),"exe\n");
        fx.WriteText(Path.Combine(storage,"crash.txt"),"crash\n");
        fx.WriteText(Path.Combine(storage,"qol","state.json"),"{}\n");
        fx.WriteText(Path.Combine(storage,"keys","id.key"),"key\n");
        return source;
    }

    static List<string> ExpectedReasons(CoroqImportPlan plan) {
        return plan.Excluded.Select(e => e.Reason).Distinct(StringComparer.Ordinal).OrderBy(r => r,StringComparer.OrdinalIgnoreCase).ToList();
    }
    static string ExcludedReason(CoroqImportPlan plan,string path) {
        var item = plan.Excluded.FirstOrDefault(e => Files.Names.Equals(e.Path,path));
        return item == null ? null : item.Reason;
    }

    static void CheckLocales() {
        string[] keys = {
            "coroqImport","coroqImportAsk","coroqImportBody","coroqImportPick","coroqImportDo",
            "coroqImportPreviewTitle","coroqImportPreviewBody","coroqImportApply","coroqImportDone","coroqImportNothingSkipped",
            "coroqImportUnsafe","coroqImportEmpty","coroqImportTooLarge","coroqImportChanged","backupReason.beforeCoroqImport",
            "coroqSkip.binary","coroqSkip.mod","coroqSkip.qol","coroqSkip.cache","coroqSkip.log","coroqSkip.crash","coroqSkip.live",
            "coroqSkip.session","coroqSkip.credentials","coroqSkip.download","coroqSkip.damaged","coroqSkip.older-version","coroqSkip.unsupported"
        };
        var en = new Locale("en");
        foreach (string key in keys) Need(en.Strings.ContainsKey(key),"English has " + key);
        foreach (string code in Locale.Codes) {
            var locale = new Locale(code);
            foreach (string key in keys) {
                Need(locale.Strings.ContainsKey(key),code + " has " + key);
                string value = locale.T(key,"1","2","3","4","5");
                Need(!String.IsNullOrWhiteSpace(value) && !value.Contains("{0}") && !value.Contains("{1}") && !value.Contains("{2}") && !value.Contains("{3}") && !value.Contains("{4}"),code + " formats " + key);
            }
            Need(locale.T("coroqSkip.binary",3).Contains("3") && locale.T("coroqSkip.older-version",7).Contains("7"),code + " formats skip counts");
            foreach (string error in new[]{ "coroqImportUnsafe","coroqImportEmpty","coroqImportTooLarge","coroqImportChanged" }) {
                string said = locale.Error(new Problem(error));
                Need(!String.IsNullOrWhiteSpace(said) && !said.Contains("{"),code + " localizes " + error);
            }
        }
    }

    static void CheckPlan(string root) {
        string parent = Path.Combine(root,"plan");
        using (var fx = new ReliabilityFixture(parent,"fx").Seed()) {
            string source = BuildSource(fx);
            string sourceBefore = Print(source);
            var plan = CoroqImport.Plan(source,fx.Prefs,fx.Home);
            Need(Print(source) == sourceBefore,"planning leaves the source byte and timestamp identical");
            Need(plan.Source == Files.Full(source) && plan.SourceStamp != null && plan.SourceStamp.Length == 64 && plan.Hashes.Count > 0,"plan records the canonical source, stamp and hashes");
            Need(plan.Saves.Count == 3 && plan.Storage.Count == 3 && plan.Count == 6,"plan has three saves and three storage files");
            Need(Names(plan.Saves.Select(s => s.Label)) == Names(new[]{ "Harbor","Ferry new","Older road" }),
                "plan validates versioned saves, newest versions and the older layout; got " + Names(plan.Saves.Select(s => s.Label)));
            Need(Names(plan.Saves.Select(s => s.Slot.Name)) == Names(new[]{ "SARC0001","SARC0004","SARC0007" }),"plan keeps the valid save names");
            Need(!plan.Saves.Any(s => s.Slot.Name == "SARC0006"),"a damaged save is not planned");
            string folderPrefix = TitleId + "/saves/" + SaveFiles.User + "/" + Config + "/";
            Need(plan.Saves.All(s => s.Target.StartsWith(folderPrefix,StringComparison.OrdinalIgnoreCase) && s.Target.EndsWith("/" + SaveFiles.Folder(s.Slot.Name),StringComparison.Ordinal)),
                "save targets use the canonical title/user/config/slot layout");
            Need(plan.Storage.Any(s => Files.Names.Equals(s.Target,TitleId + "/storage/settings/settings.xml"))
                && plan.Storage.Any(s => Files.Names.Equals(s.Target,TitleId + "/storage/save-extra/chunk.dat"))
                && plan.Storage.Any(s => Files.Names.Equals(s.Target,Title2 + "/storage/meta/readme.txt")),
                "storage targets include save storage and storage-only title storage");
            Need(plan.Saves.Sum(s => s.Size) + plan.Storage.Sum(s => s.Size) == plan.Bytes,"plan byte total matches planned files");
            var expected = new Dictionary<string,string>(StringComparer.OrdinalIgnoreCase) {
                { "logs/run.log","log" }, { "live/state.ini","live" }, { "session.lock","session" }, { "session-data/state.bin","session" },
                { "crash-report.dmp","crash" }, { "mods/Some.dll","mod" }, { "cache/shader.bin","cache" },
                { "credentials/token.txt","credentials" }, { "downloads/setup.exe","download" }, { "qol/state.json","qol" },
                { "notes.txt","unsupported" }, { SourceTitle + "/settings.ini","unsupported" },
                { SourceTitle + "/storage/logs/x.log","log" }, { SourceTitle + "/storage/live/state.ini","live" },
                { SourceTitle + "/storage/session-1.dat","session" }, { SourceTitle + "/storage/mods/x.dll","mod" },
                { SourceTitle + "/storage/cache/x.bin","cache" }, { SourceTitle + "/storage/credentials/secret.txt","credentials" },
                { SourceTitle + "/storage/downloads/a.zip","download" }, { SourceTitle + "/storage/binary.exe","binary" },
                { SourceTitle + "/storage/crash.txt","crash" }, { SourceTitle + "/storage/qol/state.json","qol" },
                { SourceTitle + "/storage/keys/id.key","credentials" }
            };
            foreach (var pair in expected) Need(String.Equals(ExcludedReason(plan,pair.Key),pair.Value,StringComparison.Ordinal),
                "excluded " + pair.Key + " as " + pair.Value + " (got " + (ExcludedReason(plan,pair.Key) ?? "not listed") + ")");
            Need(plan.Excluded.Any(e => e.Reason == "damaged" && e.Path.IndexOf("SARC0006",StringComparison.OrdinalIgnoreCase) >= 0 && !String.IsNullOrEmpty(e.Detail)),
                "the damaged save is listed separately with its reason");
            Need(plan.Excluded.Any(e => e.Reason == "older-version" && e.Path.IndexOf("/v1/",StringComparison.OrdinalIgnoreCase) >= 0),
                "older save versions are listed as skipped");
            Need(!plan.Excluded.Any(e => e.Path.IndexOf("settings/settings.xml",StringComparison.OrdinalIgnoreCase) >= 0
                || e.Path.IndexOf("chunk.dat",StringComparison.OrdinalIgnoreCase) >= 0 || e.Path.IndexOf("meta/readme.txt",StringComparison.OrdinalIgnoreCase) >= 0),
                "planned storage is not listed as excluded");
        }
    }

    static string ReadZipEntry(ZipArchive zip,string name) {
        var entry = zip.GetEntry(name);
        if (entry == null) return null;
        using (var reader = new StreamReader(entry.Open(),Encoding.UTF8)) return reader.ReadToEnd();
    }

    static void CheckImport(string root) {
        string parent = Path.Combine(root,"import");
        using (var fx = new ReliabilityFixture(parent,"ok").Seed()) {
            string source = BuildSource(fx);
            var current = PlayerProfiles.Create(fx.Prefs,fx.Home,"Current",PlayerProfiles.Player,null,null,new DateTime(2026,12,26,10,0,0,DateTimeKind.Utc));
            SaveChecks.Save(TargetProvider(PlayerProfiles.DataIn(current)),"KEEP0001","Keep",1,1024,5);
            fx.Prefs.profile = current.id;
            fx.Prefs.Write(fx.Home);
            string currentBefore = Print(current.folder), sourceBefore = Print(source);
            string settingsBefore = File.ReadAllText(fx.SettingsFile);
            string localBefore = fx.DigestText(fx.Local), presetsBefore = fx.DigestText(fx.PresetsFolder);
            var plan = CoroqImport.Plan(source,fx.Prefs,fx.Home);
            var created = CoroqImport.Import(plan,fx.Prefs,fx.Home,"test-build",Free,fx.Local);
            Need(created != null && created.id != current.id && created.kind == PlayerProfiles.Player && created.name == CoroqImport.DefaultProfileName,
                "import creates a new player profile with the default free name");
            Need(fx.Prefs.profiles.Count == 2 && PlayerProfiles.Find(fx.Prefs,created.id) == created && fx.Prefs.profile == current.id,
                "the new profile is recorded without switching the active profile");
            var loaded = Preferences.Load(fx.Home);
            Need(loaded.profile == current.id && loaded.language == "en" && Files.Names.Equals(loaded.data,fx.Prefs.data) && Files.Names.Equals(loaded.cache,fx.Prefs.cache),
                "persisted settings keep the active profile and paths");
            Need(loaded.profiles.Count == 2 && loaded.profiles.Any(p => p.id == current.id && p.name == "Current") && loaded.profiles.Any(p => p.id == created.id && p.name == created.name),
                "persisted settings preserve the existing profile and add only the new one");
            Need(Print(current.folder) == currentBefore,"existing profile saves and files stay byte-identical");
            Need(Print(source) == sourceBefore,"source files stay byte and timestamp identical after import");
            string dataRoot = PlayerProfiles.DataIn(created);
            var expectedFiles = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (var save in plan.Saves) {
                string target = save.Target.Replace('/',Path.DirectorySeparatorChar);
                expectedFiles.Add((target + "/v1/manifest").Replace('\\','/'));
                for (int b = 0; b < save.Slot.Blobs.Count; b++) {
                    string path = Path.Combine(dataRoot,target,"v1",b.ToString());
                    Need(File.Exists(path),"saved blob is written: " + save.Slot.Name + " #" + b);
                    Need(File.ReadAllBytes(path).SequenceEqual(File.ReadAllBytes(save.Slot.Blobs[b].Value)),"saved blob bytes match source");
                    expectedFiles.Add((target + "/v1/" + b).Replace('\\','/'));
                }
                Need(File.Exists(Path.Combine(dataRoot,target,"v1","manifest")),"save manifest is written");
            }
            foreach (var storage in plan.Storage) {
                string path = Path.Combine(dataRoot,storage.Target.Replace('/',Path.DirectorySeparatorChar));
                Need(File.Exists(path) && File.ReadAllBytes(path).SequenceEqual(File.ReadAllBytes(storage.Source)),"storage file bytes copied: " + storage.Relative);
                expectedFiles.Add(storage.Target);
            }
            var dataDigest = fx.Digest(dataRoot);
            Need(dataDigest.Count == expectedFiles.Count && expectedFiles.All(f => dataDigest.ContainsKey(f)),
                "the new profile holds only planned saves, manifests and storage (got " + Names(dataDigest.Keys) + ")");
            Need(!dataDigest.Keys.Any(k => k.IndexOf(".dll",StringComparison.OrdinalIgnoreCase) >= 0 || k.IndexOf(".exe",StringComparison.OrdinalIgnoreCase) >= 0
                || k.IndexOf(".log",StringComparison.OrdinalIgnoreCase) >= 0 || k.IndexOf("notes",StringComparison.OrdinalIgnoreCase) >= 0
                || k.IndexOf("credentials",StringComparison.OrdinalIgnoreCase) >= 0 || k.IndexOf("downloads",StringComparison.OrdinalIgnoreCase) >= 0
                || k.IndexOf("qol",StringComparison.OrdinalIgnoreCase) >= 0 || k.IndexOf("cache",StringComparison.OrdinalIgnoreCase) >= 0
                || k.IndexOf("live",StringComparison.OrdinalIgnoreCase) >= 0 || k.IndexOf("session",StringComparison.OrdinalIgnoreCase) >= 0
                || k.IndexOf("crash",StringComparison.OrdinalIgnoreCase) >= 0),"no excluded content is copied");
            var listed = SaveFiles.List(dataRoot);
            Need(listed.Count == 3 && listed.Any(s => s.Name == "SARC0001" && s.Caption == "Harbor")
                && listed.Any(s => s.Name == "SARC0004" && s.Caption == "Ferry new") && listed.Any(s => s.Name == "SARC0007" && s.Caption == "Older road"),
                "imported saves read through SaveFiles with their captions");
            Need(fx.DigestText(fx.Local) == localBefore && fx.DigestText(fx.PresetsFolder) == presetsBefore,
                "global QoL/mods/presets remain unchanged");
            var backups = SettingsBackup.List(fx.Home);
            var backup = backups.FirstOrDefault(i => i.Valid && i.Reason == "beforeCoroqImport" && i.Label == Path.GetFileName(plan.Source));
            Need(backup != null && backup.File != null,"a valid pre-import settings backup is kept");
            using (var disk = File.OpenRead(backup.File))
            using (var zip = new ZipArchive(disk,ZipArchiveMode.Read))
                Need(ReadZipEntry(zip,"roaming/settings") == settingsBefore,"the backup holds exact pre-import settings bytes");
            Need(!File.Exists(Path.Combine(fx.Home,CoroqImport.JournalName)),"the rollback journal is removed after success");
            Need(!Directory.GetDirectories(Path.GetDirectoryName(PlayerProfiles.DataIn(current)),"*.import").Any()
                && !Directory.GetDirectories(Path.GetDirectoryName(dataRoot),"*.import").Any(),"no import stage remains");
            Need(Directory.GetFileSystemEntries(created.folder).Select(Path.GetFileName).SequenceEqual(new[]{ "data" }),"only the profile data folder is created");
            Need(!Directory.Exists(ProfileGraphics.Folder(fx.Home,created.id)),"no extra per-profile graphics folder is created");
            Need(File.Exists(Path.Combine(SettingsBackup.Folder(fx.Home),Path.GetFileName(backup.File))) && backup.File.StartsWith(SettingsBackup.Folder(fx.Home) + "\\",StringComparison.OrdinalIgnoreCase),
                "the backup lives in the settings backup folder");

            int profilesBeforeSecond = fx.Prefs.profiles.Count;
            var second = CoroqImport.Import(plan,fx.Prefs,fx.Home,"test-build",Free,fx.Local);
            Need(second.name == CoroqImport.DefaultProfileName + " 2" && second.id != created.id && fx.Prefs.profiles.Count == profilesBeforeSecond + 1 && fx.Prefs.profile == current.id,
                "a second import chooses the next free profile name without replacing or switching profiles");
            Need(Print(source) == sourceBefore && Print(current.folder) == currentBefore,"repeated import leaves source and existing profile untouched");
        }
    }

    static void CheckImportFailures(string root) {
        string parent = Path.Combine(root,"fail");
        using (var fx = new ReliabilityFixture(parent,"fx").Seed()) {
            string source = BuildSource(fx);
            var current = PlayerProfiles.Create(fx.Prefs,fx.Home,CoroqImport.DefaultProfileName,PlayerProfiles.Player,null,null,new DateTime(2026,12,26,10,0,0,DateTimeKind.Utc));
            fx.Prefs.profile = current.id;
            fx.Prefs.Write(fx.Home);
            var plan = CoroqImport.Plan(source,fx.Prefs,fx.Home);
            string sourceBefore = Print(source);
            string settingsBefore = File.ReadAllText(fx.SettingsFile);
            byte[] settingsBytes = File.ReadAllBytes(fx.SettingsFile);
            string idsBefore = Names(fx.Prefs.profiles.Select(p => p.id)), namesBefore = Names(fx.Prefs.profiles.Select(p => p.name));
            string profileFoldersBefore = Names(DirNames(PlayerProfiles.Root(fx.Prefs)));
            string graphicsBefore = Names(DirNames(Path.Combine(fx.Home,"profiles")));
            string currentBefore = Print(current.folder);
            string localBefore = fx.DigestText(fx.Local), presetsBefore = fx.DigestText(fx.PresetsFolder), modsBefore = fx.DigestText(fx.ModsFolder);
            int backupsBeforeHeld = SettingsBackup.List(fx.Home).Count;
            var heldProblem = Refused(() => CoroqImport.Import(plan,fx.Prefs,fx.Home,"test-build",Held,fx.Local));
            Need(heldProblem != null && heldProblem.Message == "savesHeld","held import is refused");
            Need(File.ReadAllBytes(fx.SettingsFile).SequenceEqual(settingsBytes) && fx.Prefs.profiles.Count == 1 && fx.Prefs.profile == current.id
                && SettingsBackup.List(fx.Home).Count == backupsBeforeHeld && !File.Exists(Path.Combine(fx.Home,CoroqImport.JournalName)),
                "held refusal changes nothing");
            try {
                foreach (string step in new[]{ "afterBackup","afterJournal","afterCreate","afterApply" }) {
                    string failAt = step;
                    int backupsBefore = SettingsBackup.List(fx.Home).Count;
                    CoroqImport.ImportStep = delegate(string reached) { if (reached == failAt) throw new IOException("injected coroq import failure at " + reached); };
                    bool failed = false;
                    try { CoroqImport.Import(plan,fx.Prefs,fx.Home,"test-build",Free,fx.Local); }
                    catch (IOException e) {
                        failed = e.Message == "injected coroq import failure at " + failAt;
                        if (!failed) throw new InvalidOperationException("unexpected failure at " + failAt + ": " + e.Message,e);
                    }
                    Need(failed,"injected failure reached " + failAt);
                    Need(fx.Prefs.profiles.Count == 1 && Names(fx.Prefs.profiles.Select(p => p.id)) == idsBefore && Names(fx.Prefs.profiles.Select(p => p.name)) == namesBefore
                        && fx.Prefs.profile == current.id,"failed import restores in-memory profiles and active profile: " + failAt);
                    Need(File.ReadAllBytes(fx.SettingsFile).SequenceEqual(settingsBytes),"failed import restores exact settings bytes: " + failAt);
                    var reloaded = Preferences.Load(fx.Home);
                    Need(reloaded.profile == current.id && Names(reloaded.profiles.Select(p => p.id)) == idsBefore,"persisted settings match pre-import profiles: " + failAt);
                    Need(Names(DirNames(PlayerProfiles.Root(fx.Prefs))) == profileFoldersBefore
                        && Names(DirNames(Path.Combine(fx.Home,"profiles"))) == graphicsBefore
                        && Print(current.folder) == currentBefore,"failed import removes only the new profile and graphics folders: " + failAt);
                    Need(Print(source) == sourceBefore && fx.DigestText(fx.Local) == localBefore && fx.DigestText(fx.PresetsFolder) == presetsBefore
                        && fx.DigestText(fx.ModsFolder) == modsBefore,"failed import leaves source and existing stores untouched: " + failAt);
                    var backups = SettingsBackup.List(fx.Home);
                    Need(backups.Count == backupsBefore + 1 && backups.Any(i => i.Valid && i.Reason == "beforeCoroqImport" && i.Label == Path.GetFileName(plan.Source)),
                        "failed import keeps its pre-import settings backup: " + failAt);
                    Need(!File.Exists(Path.Combine(fx.Home,CoroqImport.JournalName)) && !Directory.GetDirectories(PlayerProfiles.Root(fx.Prefs),"*.import").Any(),
                        "failed import clears the journal and stage: " + failAt);
                }
            } finally { CoroqImport.ImportStep = null; }
            Need(File.ReadAllText(fx.SettingsFile) == settingsBefore,"baseline settings text remains exact after all injected rollbacks");
        }
    }

    static void CheckChangedSource(string root) {
        string parent = Path.Combine(root,"changed");
        using (var fx = new ReliabilityFixture(parent,"fx").Seed()) {
            string source = BuildSource(fx);
            var plan = CoroqImport.Plan(source,fx.Prefs,fx.Home);
            byte[] settingsBefore = File.ReadAllBytes(fx.SettingsFile);
            int backupsBefore = SettingsBackup.List(fx.Home).Count;
            string file = Path.Combine(source,SourceTitle,"storage","settings","settings.xml");
            DateTime written = File.GetLastWriteTimeUtc(file);
            string original = File.ReadAllText(file);
            string changed = original.Replace("from coroq","from COROQ");
            Need(changed.Length == original.Length,"changed content keeps the same length");
            File.WriteAllText(file,changed,new UTF8Encoding(false));
            File.SetLastWriteTimeUtc(file,written);
            var problem = Refused(() => CoroqImport.Import(plan,fx.Prefs,fx.Home,"test-build",Free,fx.Local));
            Need(problem != null && problem.Message == "coroqImportChanged","changed source content is refused even when size and timestamp match");
            Need(File.ReadAllBytes(fx.SettingsFile).SequenceEqual(settingsBefore) && fx.Prefs.profiles.Count == 0 && SettingsBackup.List(fx.Home).Count == backupsBefore
                && !File.Exists(Path.Combine(fx.Home,CoroqImport.JournalName)) && DirNames(PlayerProfiles.Root(fx.Prefs)).Count == 0,
                "changed-source refusal writes nothing");
        }
    }

    static void CheckRefusals(string root) {
        string parent = Path.Combine(root,"refuse");
        using (var fx = new ReliabilityFixture(parent,"fx").Seed()) {
            string empty = Directory.CreateDirectory(fx.Resolve("empty")).FullName;
            Need(RefusedKey(() => CoroqImport.Plan("",fx.Prefs,fx.Home)) == "coroqImportEmpty","empty source name is refused");
            Need(RefusedKey(() => CoroqImport.Plan(fx.Resolve("missing"),fx.Prefs,fx.Home)) == "coroqImportEmpty","missing source folder is refused");
            Need(RefusedKey(() => CoroqImport.Plan(empty,fx.Prefs,fx.Home)) == "coroqImportEmpty","folder without Coroq saves/storage is refused");
            Need(RefusedKey(() => CoroqImport.Plan(fx.Prefs.data,fx.Prefs,fx.Home)) == "coroqImportUnsafe","active data folder overlap is refused");
            Need(RefusedKey(() => CoroqImport.Plan(fx.Home,fx.Prefs,fx.Home)) == "coroqImportUnsafe","home overlap is refused");
            Need(RefusedKey(() => CoroqImport.Plan(fx.Root,fx.Prefs,fx.Home)) == "coroqImportUnsafe","folder containing Indica roots is refused");
            string onlyExcluded = Directory.CreateDirectory(fx.Resolve("only-excluded")).FullName;
            fx.WriteText(Path.Combine(onlyExcluded,"mods","x.dll"),"mod");
            Need(RefusedKey(() => CoroqImport.Plan(onlyExcluded,fx.Prefs,fx.Home)) == "coroqImportEmpty","folder with only excluded content imports nothing");
            string onlyBroken = Directory.CreateDirectory(fx.Resolve("only-broken")).FullName;
            string broken = SaveChecks.Save(Provider(onlyBroken),"SARC0006","Broken",1,512,6);
            File.WriteAllBytes(Path.Combine(broken,"v1","manifest"),new byte[0]);
            Need(RefusedKey(() => CoroqImport.Plan(onlyBroken,fx.Prefs,fx.Home)) == "saveManifest","folder with only a damaged save reports the save problem");
            string linkedSource = Directory.CreateDirectory(fx.Resolve("linked/data")).FullName;
            string outside = Directory.CreateDirectory(fx.Resolve("outside")).FullName;
            fx.WriteText(Path.Combine(outside,"kept.txt"),"kept\n");
            string outsideBefore = Print(outside);
            string link = Path.Combine(linkedSource,"junction");
            Need(CliPromiseChecks.Junction(link,outside),"a synthetic junction can be created");
            try {
                Need(RefusedKey(() => CoroqImport.Plan(linkedSource,fx.Prefs,fx.Home)) == "coroqImportUnsafe","a reparse-point junction in the source is refused");
                Need(Print(outside) == outsideBefore,"the junction target is not read or modified");
            } finally { if (Directory.Exists(link)) Directory.Delete(link); }
            Console.WriteLine("coroqImport: unsafe, empty, damaged-only and junction sources are refused before writes");
        }
    }

    static SaveImport ApplyPlan(CoroqImportPlan plan,string targetData) {
        var apply = new SaveImport();
        foreach (var save in plan.Saves)
            apply.Slots.Add(new KeyValuePair<SaveSlot,string>(save.Slot,Path.Combine(targetData,save.Target.Replace('/',Path.DirectorySeparatorChar))));
        foreach (var storage in plan.Storage)
            apply.Storage.Add(new KeyValuePair<string,string>(storage.Source,Path.Combine(targetData,storage.Target.Replace('/',Path.DirectorySeparatorChar))));
        return apply;
    }

    static void CheckApplyStorageRollback(string root) {
        string parent = Path.Combine(root,"apply");
        using (var fx = new ReliabilityFixture(parent,"fx").Seed()) {
            string source = BuildSource(fx);
            var plan = CoroqImport.Plan(source,fx.Prefs,fx.Home);
            string targetData = Directory.CreateDirectory(fx.Resolve("target-data")).FullName;
            string targetProvider = TargetProvider(targetData);
            SaveChecks.Story(targetProvider,"SARC0001","Mine",1,9,new DateTime(2026,12,1,1,2,3,DateTimeKind.Utc),0.1);
            fx.WriteText(Path.Combine(targetData,TitleId,"storage","settings","settings.xml"),"<mine/>");
            fx.WriteText(Path.Combine(targetData,TitleId,"storage","keep","keep.dat"),"keep");
            string before = Print(targetData);
            string history = fx.Resolve("apply-history");
            int backupsBefore = Archives.History(history).Count;
            SaveImport first = ApplyPlan(plan,targetData);
            int writes = 0;
            SaveFiles.ApplyStep = delegate(string step) { if (step == "afterStorage" && ++writes == 2) throw new IOException("injected apply storage failure"); };
            bool failed = false;
            try { SaveFiles.Apply(first,targetData,history,"test-build",fx.Prefs,Free); }
            catch (IOException e) { failed = e.Message == "injected apply storage failure"; }
            finally { SaveFiles.ApplyStep = null; }
            Need(failed && writes == 2,"the injected storage failure fires after both slot and storage writes");
            Need(Print(targetData) == before,"storage and slot moves are rolled back together, including new and replaced files");
            Need(!Directory.GetDirectories(Path.GetDirectoryName(targetData),"*.import").Any(),"the failed apply removes its stage");
            Need(!Directory.GetDirectories(Path.GetDirectoryName(targetData),".indica-*").Any(),"no created target folders remain after rollback");
            var historyAfterFailure = Archives.History(history);
            Need(historyAfterFailure.Count == backupsBefore + 1 && historyAfterFailure.Any(s => !s.Damaged && s.Info != null && s.Info.reason == "beforeImport"),
                "the pre-import snapshot is kept on failed apply");

            SaveImport second = ApplyPlan(plan,targetData);
            SaveFiles.Apply(second,targetData,history,"test-build",fx.Prefs,Free);
            var listed = SaveFiles.List(targetData);
            Need(listed.Count == 3 && listed.Any(s => s.Name == "SARC0001" && s.Caption == "Harbor")
                && listed.Any(s => s.Name == "SARC0004" && s.Caption == "Ferry new") && listed.Any(s => s.Name == "SARC0007" && s.Caption == "Older road"),
                "a subsequent apply succeeds and writes the planned saves");
            foreach (var storage in plan.Storage) {
                string target = Path.Combine(targetData,storage.Target.Replace('/',Path.DirectorySeparatorChar));
                Need(File.Exists(target) && File.ReadAllBytes(target).SequenceEqual(File.ReadAllBytes(storage.Source)),"storage applied on success: " + storage.Relative);
            }
            Need(File.ReadAllText(Path.Combine(targetData,TitleId,"storage","keep","keep.dat")) == "keep","unrelated target storage stays untouched");
            Need(Archives.History(history).Count(s => !s.Damaged && s.Info != null && s.Info.reason == "beforeImport") >= 2,"successful apply keeps its pre-import snapshot");
        }
    }

    static void CheckRecover(string root) {
        string parent = Path.Combine(root,"recover");
        using (var fx = new ReliabilityFixture(parent,"fx").Seed()) {
            string source = BuildSource(fx);
            var current = PlayerProfiles.Create(fx.Prefs,fx.Home,"Current",PlayerProfiles.Player,null,null,new DateTime(2026,12,26,10,0,0,DateTimeKind.Utc));
            fx.Prefs.profile = current.id;
            fx.Prefs.Write(fx.Home);
            var plan = CoroqImport.Plan(source,fx.Prefs,fx.Home);
            string sourceBefore = Print(source), settingsBefore = File.ReadAllText(fx.SettingsFile);
            byte[] settingsBytes = File.ReadAllBytes(fx.SettingsFile);
            var idsBefore = fx.Prefs.profiles.Select(p => p.id).ToList();
            var foldersBefore = DirNames(PlayerProfiles.Root(fx.Prefs));
            string backup = SettingsBackup.Write(fx.Home,fx.Prefs,"beforeCoroqImport",Path.GetFileName(plan.Source),fx.Local);
            string journal = Path.Combine(fx.Home,CoroqImport.JournalName);
            var created = PlayerProfiles.Create(fx.Prefs,fx.Home,"Imported profile",PlayerProfiles.Player,null,null,new DateTime(2026,12,26,10,5,0,DateTimeKind.Utc));
            CoroqImport.WriteJournal(journal,plan.Source,backup,idsBefore,foldersBefore,true,true,current.id,fx.Local,created);
            fx.WriteText(Path.Combine(PlayerProfiles.DataIn(created),"partial.dat"),"partial");
            fx.WriteText(Path.Combine(PlayerProfiles.HistoryIn(created),"partial.zip"),"partial");
            fx.WriteText(Path.Combine(ProfileGraphics.Folder(fx.Home,created.id),"1111111111111111.json"),"{}\n");
            Need(Directory.Exists(created.folder) && File.Exists(journal),"crash state includes the new profile and journal");
            var recovered = CoroqImport.Recover(fx.Prefs,fx.Home);
            Need(recovered != null && recovered.profile == current.id && Names(recovered.profiles.Select(p => p.id)) == Names(idsBefore),
                "recovery restores pre-import in-memory profiles and active profile");
            Need(File.ReadAllBytes(fx.SettingsFile).SequenceEqual(settingsBytes),"recovery restores exact pre-import settings bytes from the backup");
            var reloaded = Preferences.Load(fx.Home);
            Need(reloaded.profile == current.id && Names(reloaded.profiles.Select(p => p.id)) == Names(idsBefore),"persisted profiles are restored");
            Need(!Directory.Exists(created.folder) && !Directory.Exists(ProfileGraphics.Folder(fx.Home,created.id)),"recovery removes only the new profile and graphics folders");
            Need(!File.Exists(journal) && File.Exists(backup),"recovery clears the journal and keeps the pre-import backup");
            Need(Print(source) == sourceBefore && SettingsBackup.List(fx.Home).Any(i => i.Valid && i.Reason == "beforeCoroqImport"),"recovery leaves source untouched and keeps the backup listed");
            Need(File.ReadAllText(fx.SettingsFile) == settingsBefore,"baseline settings text is restored");

            var foldersBeforeSecond = DirNames(PlayerProfiles.Root(fx.Prefs));
            var second = PlayerProfiles.Create(fx.Prefs,fx.Home,"Imported profile 2",PlayerProfiles.Player,null,null,new DateTime(2026,12,26,10,10,0,DateTimeKind.Utc));
            idsBefore = fx.Prefs.profiles.Where(p => p.id != second.id).Select(p => p.id).ToList();
            string missingBackup = Path.Combine(SettingsBackup.Folder(fx.Home),"missing-backup.zip");
            CoroqImport.WriteJournal(journal,plan.Source,missingBackup,idsBefore,foldersBeforeSecond,true,true,current.id,fx.Local,second);
            fx.WriteText(Path.Combine(PlayerProfiles.DataIn(second),"partial.dat"),"partial");
            var fallback = CoroqImport.Recover(fx.Prefs,fx.Home);
            Need(fallback != null && fallback.profile == current.id && Names(fallback.profiles.Select(p => p.id)) == Names(idsBefore) && !Directory.Exists(second.folder) && !File.Exists(journal),
                "recovery without a valid backup removes only the new profile and restores the active profile");
            Need(Preferences.Load(fx.Home).profile == current.id && Names(Preferences.Load(fx.Home).profiles.Select(p => p.id)) == Names(idsBefore),
                "fallback recovery persists the cleaned profile list");

            var foldersBeforeCrash = DirNames(PlayerProfiles.Root(fx.Prefs));
            string crashBackup = SettingsBackup.Write(fx.Home,fx.Prefs,"beforeCoroqImport",Path.GetFileName(plan.Source),fx.Local);
            CoroqImport.WriteJournal(journal,plan.Source,crashBackup,idsBefore,foldersBeforeCrash,true,true,current.id,fx.Local,null);
            var orphan = PlayerProfiles.Create(fx.Prefs,fx.Home,"Imported profile 3",PlayerProfiles.Player,null,null,new DateTime(2026,12,26,10,15,0,DateTimeKind.Utc));
            fx.WriteText(Path.Combine(PlayerProfiles.DataIn(orphan),"partial.dat"),"partial");
            var crashRecovered = CoroqImport.Recover(fx.Prefs,fx.Home);
            Need(crashRecovered != null && crashRecovered.profile == current.id && Names(crashRecovered.profiles.Select(p => p.id)) == Names(idsBefore)
                && !Directory.Exists(orphan.folder) && !File.Exists(journal),
                "recovery also removes a profile folder created after the journal's pre-import folder record");
            var noJournal = CoroqImport.Recover(fx.Prefs,fx.Home);
            Need(ReferenceEquals(noJournal,fx.Prefs),"recovery is inert without a journal");
        }
    }

    static void CheckAbsentSettings(string root) {
        string parent = Path.Combine(root,"absent");
        using (var fx = new ReliabilityFixture(parent,"fail")) {
            File.Delete(fx.SettingsFile);
            Need(!File.Exists(fx.SettingsFile) && fx.Prefs.profiles != null && fx.Prefs.profiles.Count == 0 && fx.Prefs.profile == null,
                "the absent-settings fixture starts without a settings file or profiles");
            string source = BuildSource(fx);
            var plan = CoroqImport.Plan(source,fx.Prefs,fx.Home);
            string sourceBefore = Print(source);
            string journal = Path.Combine(fx.Home,CoroqImport.JournalName);
            int backupsBeforeHeld = SettingsBackup.List(fx.Home).Count;
            var heldProblem = Refused(() => CoroqImport.Import(plan,fx.Prefs,fx.Home,"test-build",Held,fx.Local));
            Need(heldProblem != null && heldProblem.Message == "savesHeld" && !File.Exists(fx.SettingsFile)
                && SettingsBackup.List(fx.Home).Count == backupsBeforeHeld && !File.Exists(journal),
                "held refusal keeps the absent-settings state unchanged");
            try {
                foreach (string step in new[]{ "afterBackup","afterJournal","afterCreate","afterApply" }) {
                    string failAt = step;
                    int backupsBefore = SettingsBackup.List(fx.Home).Count;
                    bool sawAbsentFlag = false;
                    CoroqImport.ImportStep = delegate(string reached) {
                        if ((reached == "afterJournal" || reached == "afterCreate") && File.Exists(journal))
                            sawAbsentFlag = File.ReadAllText(journal,Encoding.UTF8).IndexOf("\"hadSettings\":false",StringComparison.Ordinal) >= 0;
                        if (reached == failAt) throw new IOException("injected absent-settings failure at " + reached);
                    };
                    bool failed = false;
                    try { CoroqImport.Import(plan,fx.Prefs,fx.Home,"test-build",Free,fx.Local); }
                    catch (IOException e) {
                        failed = e.Message == "injected absent-settings failure at " + failAt;
                        if (!failed) throw new InvalidOperationException("unexpected absent-settings failure at " + failAt + ": " + e.Message,e);
                    }
                    Need(failed,"injected absent-settings failure reached " + failAt);
                    if (failAt == "afterJournal" || failAt == "afterCreate") Need(sawAbsentFlag,"the import journal records the absent-settings pre-state: " + failAt);
                    Need(!File.Exists(fx.SettingsFile),"a failed import keeps the settings file absent: " + failAt);
                    Need(fx.Prefs.profiles != null && fx.Prefs.profiles.Count == 0 && fx.Prefs.profile == null,
                        "a failed import restores empty profiles and no active profile: " + failAt);
                    Need(DirNames(PlayerProfiles.Root(fx.Prefs)).Count == 0 && DirNames(Path.Combine(fx.Home,"profiles")).Count == 0,
                        "a failed import removes the new profile and graphics folders: " + failAt);
                    Need(Print(source) == sourceBefore && !File.Exists(journal)
                        && (!Directory.Exists(PlayerProfiles.Root(fx.Prefs)) || !Directory.GetDirectories(PlayerProfiles.Root(fx.Prefs),"*.import").Any()),
                        "a failed import leaves source, journal and stage clean: " + failAt);
                    var backups = SettingsBackup.List(fx.Home);
                    Need(backups.Count == backupsBefore + 1 && backups.Any(i => i.Valid && i.Reason == "beforeCoroqImport" && i.Label == Path.GetFileName(plan.Source)),
                        "a failed absent-settings import keeps its pre-import backup: " + failAt);
                }
            } finally { CoroqImport.ImportStep = null; }
            Need(!File.Exists(fx.SettingsFile) && SettingsBackup.List(fx.Home).Count == 4,"settings stays absent after every failed import");
        }
        using (var fx = new ReliabilityFixture(parent,"recover")) {
            File.Delete(fx.SettingsFile);
            bool hadProfilesBefore = fx.Prefs.profiles != null;
            var idsBefore = (fx.Prefs.profiles ?? new List<PlayerProfile>()).Where(p => p != null && p.id != null).Select(p => p.id).ToList();
            var foldersBefore = DirNames(PlayerProfiles.Root(fx.Prefs));
            string source = BuildSource(fx);
            var plan = CoroqImport.Plan(source,fx.Prefs,fx.Home);
            string sourceBefore = Print(source);
            string backup = SettingsBackup.Write(fx.Home,fx.Prefs,"beforeCoroqImport",Path.GetFileName(plan.Source),fx.Local);
            SettingsBackup.Manifest manifest;
            Need(SettingsBackup.Inspect(backup,out manifest) && manifest != null && manifest.entries.Count == 0,
                "the absent-settings first-run pre-import backup is valid and empty");
            string journal = Path.Combine(fx.Home,CoroqImport.JournalName);
            CoroqImport.WriteJournal(journal,plan.Source,backup,idsBefore,foldersBefore,hadProfilesBefore,false,null,fx.Local,null);
            var created = PlayerProfiles.Create(fx.Prefs,fx.Home,"Imported profile",PlayerProfiles.Player,null,null,new DateTime(2026,12,26,10,20,0,DateTimeKind.Utc));
            CoroqImport.WriteJournal(journal,plan.Source,backup,idsBefore,foldersBefore,hadProfilesBefore,false,null,fx.Local,created);
            fx.WriteText(Path.Combine(PlayerProfiles.DataIn(created),"partial.dat"),"partial");
            fx.WriteText(Path.Combine(PlayerProfiles.HistoryIn(created),"partial.zip"),"partial");
            fx.WriteText(Path.Combine(ProfileGraphics.Folder(fx.Home,created.id),"1111111111111111.json"),"{}\n");
            Need(File.Exists(fx.SettingsFile) && Directory.Exists(created.folder),"the simulated crash created a settings file and profile");
            var recovered = CoroqImport.Recover(fx.Prefs,fx.Home);
            Need(recovered != null && recovered.profile == null && (recovered.profiles == null || recovered.profiles.Count == 0),
                "startup recovery restores the absent-settings in-memory profile state");
            Need(!File.Exists(fx.SettingsFile),"startup recovery keeps the settings file absent when the pre-import home had none");
            Need(!Directory.Exists(created.folder) && !Directory.Exists(ProfileGraphics.Folder(fx.Home,created.id)) && !File.Exists(journal),
                "startup recovery removes the new profile, graphics and journal in the absent-settings case");
            Need(File.Exists(backup) && Print(source) == sourceBefore && SettingsBackup.List(fx.Home).Any(i => i.Valid && i.Reason == "beforeCoroqImport"),
                "startup recovery keeps the backup and leaves source untouched with absent settings");

            var orphan = PlayerProfiles.Create(recovered,fx.Home,"Imported profile 2",PlayerProfiles.Player,null,null,new DateTime(2026,12,26,10,25,0,DateTimeKind.Utc));
            Need(File.Exists(fx.SettingsFile),"creating the fallback crash profile writes temporary settings");
            string missingBackup = Path.Combine(SettingsBackup.Folder(fx.Home),"missing-backup.zip");
            CoroqImport.WriteJournal(journal,plan.Source,missingBackup,idsBefore,foldersBefore,hadProfilesBefore,false,null,fx.Local,orphan);
            fx.WriteText(Path.Combine(PlayerProfiles.DataIn(orphan),"partial.dat"),"partial");
            var fallback = CoroqImport.Recover(recovered,fx.Home);
            Need(fallback != null && fallback.profile == null && (fallback.profiles == null || fallback.profiles.Count == 0)
                && !File.Exists(fx.SettingsFile) && !Directory.Exists(orphan.folder) && !File.Exists(journal),
                "fallback recovery with absent settings also deletes the crash-created settings file and new profile");
            Need(Print(source) == sourceBefore,"fallback absent-settings recovery leaves source untouched");
            var noJournal = CoroqImport.Recover(recovered,fx.Home);
            Need(ReferenceEquals(noJournal,recovered) && !File.Exists(fx.SettingsFile),"absent-settings recovery is inert without a journal");
        }
        Console.WriteLine("coroqImport: absent-settings first-run import failures keep the settings file absent; startup recovery keeps it absent with or without a valid backup");
    }

    static void CheckIsolation(string root) {
        foreach (string name in new[]{ "Coroq","Kelvaroq","VODKA" }) {
            string decoys = Directory.CreateDirectory(Path.Combine(root,"isolation","Local",name,"data",TitleId,"saves",SaveFiles.User,Config,SaveFiles.Folder("SARC0001"),"v1")).FullName;
            File.WriteAllText(Path.Combine(decoys,"0"),"decoy-" + name);
            File.WriteAllText(Path.Combine(decoys,"manifest"),"decoy-" + name);
        }
        string decoyRoot = Path.Combine(root,"isolation");
        string decoyBefore = Print(decoyRoot);
        var found = ForeignSaves.Candidates(new[]{ Path.Combine(decoyRoot,"Local") },new string[0]);
        Need(found.Count == 0,"the automatic foreign scanner still skips Coroq, Kelvaroq and VODKA");
        Need(Print(decoyRoot) == decoyBefore,"the automatic scan leaves legacy decoys unchanged");
        using (var fx = new ReliabilityFixture(Path.Combine(root,"isolation-fx"),"fx").Seed()) {
            string source = BuildSource(fx);
            var plan = CoroqImport.Plan(source,fx.Prefs,fx.Home);
            string sourceBefore = Print(source);
            Need(sourceBefore.Length > 0 && plan.Count > 0,"explicit manual Plan reads only the chosen source");
            Need(Print(decoyRoot) == decoyBefore,"explicit manual Plan leaves legacy decoy folders untouched");
            CoroqImport.Import(plan,fx.Prefs,fx.Home,"test-build",Free,fx.Local);
            Need(Print(decoyRoot) == decoyBefore && Print(source) == sourceBefore,"explicit manual Import leaves legacy decoys and source untouched");
        }
    }

    internal static void Run(string root) {
        if (!Directory.Exists(root)) Directory.CreateDirectory(root);
        CheckLocales();
        CheckPlan(root);
        CheckImport(root);
        CheckImportFailures(root);
        CheckChangedSource(root);
        CheckRefusals(root);
        CheckApplyStorageRollback(root);
        CheckRecover(root);
        CheckAbsentSettings(root);
        CheckIsolation(root);
        Shell.CoroqImportSurfaceChecks(Path.Combine(root,"ui-surfaces"));
        Console.WriteLine("coroqImport: explicit opt-in Coroq saves/storage only; read-only whole-plan validation lists damaged/older/excluded items and refuses unsafe/empty/junction sources; import creates a new profile without switching, preserves existing profiles/source/globals, keeps a beforeCoroqImport settings backup and clears its journal; source changes are refused; injected failures and recovery roll back settings/profile/folders including absent-settings first-run pre-state; SaveFiles.Apply rolls back slots, new and replaced storage together; ForeignSaves still skips legacy decoys; setup/Profiles opt-in entry, preview/confirm, held/changed/overlap refusals and no-auto-scan decoys tested; 9 locales");
    }
}

internal sealed partial class Shell {
    static string A2S3CoroqSource(ReliabilityFixture fx,string relative) {
        string source = Directory.CreateDirectory(fx.Resolve(relative)).FullName;
        string provider = Path.Combine(source,"4f1a22c0","saves",SaveFiles.User,"00000000-0000-0000-0000-00004f1a22c0");
        SaveChecks.Story(provider,"SARC0001","Harbor",1,1,new DateTime(2026,12,26,15,0,0,DateTimeKind.Utc),0.412);
        fx.WriteText(Path.Combine(source,"4f1a22c0","storage","settings","settings.xml"),"<settings>from coroq</settings>\n");
        fx.WriteText(Path.Combine(source,"logs","run.log"),"log\n");
        return source;
    }
    static int A2S3ProfileFolders(Preferences prefs) {
        string root = PlayerProfiles.Root(prefs);
        return Directory.Exists(root) ? Directory.GetDirectories(root).Length : 0;
    }
    // Work catches a faulted settings write and shows its refusal toast. The
    // self-test runner also awaits every tracked write, so after asserting the
    // handled failure remove only that already-observed task from the runner's
    // tracking set, avoiding a duplicate harness failure.
    static void A2S3HandledSettingsFailure(Shell shell) {
        var pending = shell.SettingsSaved;
        if (!pending.IsFaulted) throw new InvalidOperationException("a2s3ui: expected a faulted settings write after changed-source refusal");
        Exception cause = pending.Exception.GetBaseException();
        if (!(cause is Problem) || ((Problem)cause).Message != "coroqImportChanged")
            throw new InvalidOperationException("a2s3ui: settings write failed with " + cause.GetType().Name + ": " + cause.Message);
        if (checkWrites != null) lock (checkWrites) checkWrites.Remove(pending);
    }
    internal static void CoroqImportSurfaceChecks(string root) {
        Directory.CreateDirectory(root);
        UiContext();
        bool still = Motion.Still; Motion.Still = true;
        var probe = EngineRunningProbe; EngineRunningProbe = () => false;
        string storage = Environment.GetEnvironmentVariable("COROQ_LAUNCHER_STORAGE");
        Environment.SetEnvironmentVariable("COROQ_LAUNCHER_STORAGE","1");
        try {
            using (var fx = new ReliabilityFixture(root,"setup")) {
                string decoy = A2S3CoroqSource(fx,"Local/Coroq/data");
                string decoyBefore = A2S3Digest(decoy);
                var shell = new Shell(fx.Home,fx.Prefs,false);
                try {
                    shell.OpenSetup();
                    var links = LogicalAll<Button>(shell.stage).Where(b => NameOf(b) == shell.T("coroqImport")).ToList();
                    A2S3Need(links.Count == 1,"the first-run setup welcome exposes one optional Coroq import entry");
                    A2S3Need(fx.Prefs.profiles.Count == 0 && A2S3ProfileFolders(fx.Prefs) == 0,
                        "constructing first-run setup does not scan or import a Coroq-shaped local folder");
                    string settingsBefore = A2S3FileSha(fx.SettingsFile);
                    A2S3Click(links[0]);
                    A2S3Need(shell.overlay.Children.Count == 1,"the setup Coroq entry opens the opt-in confirmation sheet");
                    var texts = A2S3Texts(shell);
                    A2S3Need(texts.Contains(shell.T("coroqImportAsk")) && texts.Contains(shell.T("coroqImportBody"))
                        && A2S3Button(shell,shell.T("coroqImportDo")) != null && A2S3Button(shell,shell.T("cancel")) != null,
                        "the setup opt-in sheet explains manual source choice, exclusions and confirmation");
                    A2S3Need(A2S3Digest(decoy) == decoyBefore && fx.Prefs.profiles.Count == 0
                        && A2S3ProfileFolders(fx.Prefs) == 0 && A2S3FileSha(fx.SettingsFile) == settingsBefore,
                        "opening the setup opt-in sheet does not auto-scan or import a known-root-shaped Coroq folder");
                    A2S3Click(A2S3Button(shell,shell.T("cancel")));
                    A2S3Need(shell.overlay.Children.Count == 0 && A2S3Digest(decoy) == decoyBefore
                        && fx.Prefs.profiles.Count == 0 && A2S3ProfileFolders(fx.Prefs) == 0
                        && A2S3FileSha(fx.SettingsFile) == settingsBefore,"cancelling setup opt-in leaves profiles, settings and decoy unchanged");

                    shell.playing = true;
                    shell.toastHost.Children.Clear();
                    A2S3Click(links[0]);
                    A2S3Need(shell.overlay.Children.Count == 0 && LogicalTexts(shell.toastHost).Contains(shell.T("failedTitle"))
                        && LogicalTexts(shell.toastHost).Contains(shell.T("savesHeld")) && fx.Prefs.profiles.Count == 0
                        && A2S3Digest(decoy) == decoyBefore,
                        "playing/held setup entry refusal reports savesHeld through the toast without a sheet or import");
                    var heldAtSetup = A2S3Problem(() => shell.AskCoroqImport());
                    A2S3Need(heldAtSetup != null && heldAtSetup.Message == "savesHeld","held AskCoroqImport refuses with savesHeld");
                    shell.playing = false;
                } finally { shell.Close(); }
            }

            using (var fx = new ReliabilityFixture(root,"profiles").Seed()) {
                var now = new DateTime(2026,12,26,15,0,0,DateTimeKind.Utc);
                var current = PlayerProfiles.Create(fx.Prefs,fx.Home,"Current",PlayerProfiles.Player,null,null,now);
                fx.WriteText(Path.Combine(PlayerProfiles.DataIn(current),"slot.bin"),"current save\n");
                fx.Prefs.onboarded = true; fx.Prefs.profile = current.id; fx.Prefs.Write(fx.Home);
                string source = A2S3CoroqSource(fx,"manual/Coroq/data");
                string decoy = A2S3CoroqSource(fx,"Local/Coroq/data");
                string sourceBefore = A2S3Digest(source), decoyBefore = A2S3Digest(decoy), currentBefore = A2S3Digest(current.folder);
                var shell = new Shell(fx.Home,fx.Prefs,false);
                try {
                    string settingsBefore = A2S3FileSha(fx.SettingsFile);
                    int backupsBefore = SettingsBackup.List(fx.Home).Count;
                    var pane = new StackPanel();
                    shell.ProfilesPane(pane);
                    var links = LogicalAll<Button>(pane).Where(b => NameOf(b) == shell.T("coroqImport")).ToList();
                    A2S3Need(links.Count == 1,"the Profiles pane exposes one optional Coroq import entry");
                    shell.playing = true;
                    var heldPane = new StackPanel();
                    shell.ProfilesPane(heldPane);
                    var heldLink = LogicalAll<Button>(heldPane).Single(b => NameOf(b) == shell.T("coroqImport"));
                    A2S3Need(!heldLink.IsEnabled && (heldLink.ToolTip as string) == shell.T("whilePlaying"),
                        "playing guard disables the Profiles Coroq entry with the whilePlaying reason");
                    shell.playing = false;
                    A2S3Click(links[0]);
                    A2S3Need(shell.overlay.Children.Count == 1,"the Profiles Coroq entry opens the opt-in confirmation sheet");
                    var texts = A2S3Texts(shell);
                    A2S3Need(texts.Contains(shell.T("coroqImportAsk")) && texts.Contains(shell.T("coroqImportBody"))
                        && A2S3Button(shell,shell.T("coroqImportDo")) != null && A2S3Button(shell,shell.T("cancel")) != null,
                        "Profiles opt-in sheet shows its confirmation text and buttons");
                    A2S3Need(A2S3Digest(source) == sourceBefore && A2S3Digest(decoy) == decoyBefore
                        && A2S3Digest(current.folder) == currentBefore && fx.Prefs.profiles.Count == 1 && fx.Prefs.profile == current.id
                        && A2S3FileSha(fx.SettingsFile) == settingsBefore && SettingsBackup.List(fx.Home).Count == backupsBefore,
                        "opening the Profiles opt-in sheet does not scan, import, switch profile or write settings/backups");
                    A2S3Click(A2S3Button(shell,shell.T("cancel")));
                    A2S3Need(shell.overlay.Children.Count == 0 && A2S3Digest(source) == sourceBefore && A2S3Digest(decoy) == decoyBefore
                        && fx.Prefs.profiles.Count == 1 && fx.Prefs.profile == current.id && A2S3FileSha(fx.SettingsFile) == settingsBefore,
                        "cancelling the Profiles opt-in sheet leaves source, decoy, profiles and active profile unchanged");

                    var plan = CoroqImport.Plan(source,fx.Prefs,fx.Home);
                    A2S3Need(plan.Saves.Count == 1 && plan.Storage.Count == 1 && plan.Excluded.Any(e => e.Reason == "log"),
                        "manual plan finds one save and one storage file and lists the log as excluded");
                    A2S3Need(A2S3Digest(source) == sourceBefore && A2S3Digest(decoy) == decoyBefore,
                        "manual plan reads only the chosen source and leaves source and known-root decoy untouched");
                    string skipped = plan.Excluded.Count == 0 ? shell.T("coroqImportNothingSkipped") : String.Join(shell.T("listComma"),
                        plan.Excluded.GroupBy(e => e.Reason).OrderByDescending(g => g.Count()).ThenBy(g => g.Key,StringComparer.Ordinal)
                        .Select(g => shell.T("coroqSkip." + g.Key,g.Count())).ToArray());
                    string previewBody = shell.T("coroqImportPreviewBody",plan.Saves.Count,plan.Storage.Count,shell.Size(plan.Bytes),plan.Excluded.Count,skipped);
                    shell.ShowCoroqPlan(plan);
                    A2S3Need(shell.overlay.Children.Count == 1 && A2S3Texts(shell).Contains(previewBody)
                        && A2S3Texts(shell).Contains(shell.T("coroqImportPreviewTitle"))
                        && A2S3Button(shell,shell.T("coroqImportApply")) != null && A2S3Button(shell,shell.T("cancel")) != null,
                        "preview sheet shows planned saves/storage/skips and an explicit apply confirmation");
                    A2S3Need(A2S3Digest(source) == sourceBefore && A2S3Digest(decoy) == decoyBefore
                        && A2S3Digest(current.folder) == currentBefore && fx.Prefs.profiles.Count == 1 && fx.Prefs.profile == current.id
                        && A2S3FileSha(fx.SettingsFile) == settingsBefore && SettingsBackup.List(fx.Home).Count == backupsBefore,
                        "opening the Coroq preview writes nothing and leaves source, decoy, profiles, active profile, settings and backups unchanged");
                    A2S3Click(A2S3Button(shell,shell.T("cancel")));
                    A2S3Need(shell.overlay.Children.Count == 0 && fx.Prefs.profiles.Count == 1 && fx.Prefs.profile == current.id
                        && A2S3Digest(source) == sourceBefore,"cancelling Coroq preview imports nothing and keeps the active profile");

                    shell.playing = true;
                    shell.toastHost.Children.Clear();
                    shell.ShowCoroqPlan(plan);
                    A2S3Need(shell.overlay.Children.Count == 0 && LogicalTexts(shell.toastHost).Contains(shell.T("savesHeld"))
                        && fx.Prefs.profiles.Count == 1 && fx.Prefs.profile == current.id && A2S3Digest(source) == sourceBefore
                        && SettingsBackup.List(fx.Home).Count == backupsBefore,"playing/held preview refuses with a savesHeld notice and imports nothing");
                    shell.playing = false;
                    EngineRunningProbe = () => true;
                    var heldAsk = A2S3Problem(() => shell.AskCoroqImport());
                    A2S3Need(heldAsk != null && heldAsk.Message == "savesHeld","engine-held AskCoroqImport refuses with savesHeld");
                    EngineRunningProbe = () => false;

                    shell.toastHost.Children.Clear();
                    bool thenCalled = false;
                    shell.SavesStep(() => CoroqImport.Plan(fx.Prefs.data,fx.Prefs,fx.Home),delegate(object result) { thenCalled = true; });
                    PumpUntil(() => !shell.working && shell.toastHost.Children.Count > 0,20000,"Coroq overlap refusal toast");
                    A2S3Need(!thenCalled && LogicalTexts(shell.toastHost).Contains(shell.T("saveRefused"))
                        && LogicalTexts(shell.toastHost).Contains(shell.T("coroqImportUnsafe")) && shell.overlay.Children.Count == 0
                        && fx.Prefs.profiles.Count == 1 && fx.Prefs.profile == current.id && A2S3Digest(source) == sourceBefore
                        && A2S3Digest(decoy) == decoyBefore,"overlap/unsafe folder is refused through the folder-plan path without preview or change");

                    shell.toastHost.Children.Clear();
                    shell.ShowCoroqPlan(plan);
                    A2S3Need(shell.overlay.Children.Count == 1 && A2S3Button(shell,shell.T("coroqImportApply")) != null,"preview sheet reappears for confirmed apply");
                    A2S3Click(A2S3Button(shell,shell.T("coroqImportApply")));
                    PumpUntil(() => !shell.working && shell.toastHost.Children.Count > 0,20000,"Coroq confirmed UI import");
                    A2S3Need(fx.Prefs.profiles.Count == 2 && fx.Prefs.profile == current.id,"confirming preview creates one new profile without switching the active profile");
                    var created = fx.Prefs.profiles.Single(p => p.id != current.id);
                    string createdBefore = A2S3Digest(created.folder);
                    A2S3Need(created.name == CoroqImport.DefaultProfileName && created.kind == PlayerProfiles.Player,"new Coroq profile uses the default name and player kind");
                    A2S3Need(Preferences.Load(fx.Home).profile == current.id,"persisted active profile stays current");
                    A2S3Need(A2S3Digest(source) == sourceBefore && A2S3Digest(decoy) == decoyBefore
                        && A2S3Digest(current.folder) == currentBefore,"confirmed import leaves manual source, known-root decoy and existing active profile byte-identical");
                    A2S3Need(Directory.Exists(PlayerProfiles.DataIn(created)) && A2S3Digest(PlayerProfiles.DataIn(created)).Length > 0,
                        "confirmed import writes the new profile data");
                    A2S3Need(!File.Exists(Path.Combine(fx.Home,CoroqImport.JournalName))
                        && SettingsBackup.List(fx.Home).Any(i => i.Valid && i.Reason == "beforeCoroqImport")
                        && LogicalTexts(shell.toastHost).Contains(shell.T("coroqImportDone",created.name)),
                        "confirmed import keeps its pre-import backup, clears the journal and reports the new profile");

                    string settingsAfterImport = A2S3FileSha(fx.SettingsFile);
                    int backupsAfterImport = SettingsBackup.List(fx.Home).Count;
                    var stalePlan = CoroqImport.Plan(source,fx.Prefs,fx.Home);
                    File.WriteAllText(Path.Combine(source,"4f1a22c0","storage","settings","settings.xml"),"<settings>changed after preview</settings>\n");
                    string sourceChanged = A2S3Digest(source);
                    shell.toastHost.Children.Clear();
                    shell.ShowCoroqPlan(stalePlan);
                    A2S3Click(A2S3Button(shell,shell.T("coroqImportApply")));
                    PumpUntil(() => !shell.working && shell.toastHost.Children.Count > 0,20000,"Coroq changed-source refusal");
                    A2S3HandledSettingsFailure(shell);
                    var changedTexts = LogicalTexts(shell.toastHost).ToList();
                    A2S3Need(changedTexts.Contains(shell.T("failedTitle")) && changedTexts.Contains(shell.T("coroqImportChanged"))
                        && fx.Prefs.profiles.Count == 2 && fx.Prefs.profile == current.id && Preferences.Load(fx.Home).profile == current.id
                        && fx.Prefs.profiles.Count(p => p.id != current.id) == 1 && A2S3Digest(created.folder) == createdBefore
                        && A2S3FileSha(fx.SettingsFile) == settingsAfterImport
                        && SettingsBackup.List(fx.Home).Count == backupsAfterImport
                        && !File.Exists(Path.Combine(fx.Home,CoroqImport.JournalName))
                        && A2S3Digest(decoy) == decoyBefore && A2S3Digest(current.folder) == currentBefore,
                        "changed source refusal reports failure, creates no profile, writes no backup or journal and leaves active/current/new/decoy untouched");
                    A2S3Need(A2S3Digest(source) == sourceChanged,"changed source is left as the test changed it (never rewritten by import)");
                } finally { shell.Close(); }
            }
        } finally {
            Environment.SetEnvironmentVariable("COROQ_LAUNCHER_STORAGE",storage);
            EngineRunningProbe = probe; Motion.Still = still;
        }
        Console.WriteLine("coroqImport surfaces: setup welcome and Profiles pane expose one opt-in entry; opt-in sheet, preview counts/exclusions, cancel, playing/engine-held, overlap SavesStep refusal and changed-source refusal are synthetic-tested; manual source is read-only, a known-root-shaped decoy is never auto-scanned, confirming creates a new profile while current active profile, source and decoy stay byte-identical");
    }
}
}
