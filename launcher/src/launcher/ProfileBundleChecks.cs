// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Text;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

namespace Coroq {
// Synthetic tests for the portable player-profile bundle component. All data
// lives in a disposable ReliabilityFixture; no live profile/save/store is used.
internal static class ProfileBundleChecks {
    const string Game1 = "1111111111111111", Game2 = "2222222222222222";
    const string TitleId = "4F1A22C0", Config = "00000000-0000-0000-0000-00004f1a22c0";

    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("profileBundle: " + what); }
    static readonly Func<bool> Free = () => false, Held = () => true;

    static string Sha(byte[] data) { using (var stream = new MemoryStream(data)) return Files.Hash(stream); }
    static string FileSha(string path) { return Sha(File.ReadAllBytes(path)); }
    static byte[] Bytes(string text) { return Encoding.UTF8.GetBytes(text); }

    static string Digest(string folder) {
        if (String.IsNullOrEmpty(folder) || !Directory.Exists(folder)) return "";
        string root = Path.GetFullPath(folder).TrimEnd('\\');
        return String.Join("\n",Files.Tree(folder).Where(File.Exists).OrderBy(f => f,StringComparer.OrdinalIgnoreCase)
            .Select(f => { using (var stream = File.OpenRead(f)) return f.Substring(root.Length + 1).Replace('\\','/') + " " + new FileInfo(f).Length + " " + Files.Hash(stream); }));
    }

    static List<string> DirNames(string folder) {
        if (!Directory.Exists(folder)) return new List<string>();
        return Directory.GetDirectories(folder).Select(Path.GetFileName).OrderBy(n => n,StringComparer.OrdinalIgnoreCase).ToList();
    }

    static string Names(IEnumerable<string> names) { return String.Join(",",names.ToArray()); }

    static Problem Refused(Action action) {
        try { action(); } catch (Problem p) { return p; }
        return null;
    }

    static string Provider(string data) { return Path.Combine(data,TitleId,"saves",SaveFiles.User,Config); }

    static PlayerProfile MakeSource(ReliabilityFixture fx,string name,string saveName,DateTime when) {
        var profile = PlayerProfiles.Create(fx.Prefs,fx.Home,name,PlayerProfiles.Player,null,null,when);
        string provider = Provider(PlayerProfiles.DataIn(profile));
        SaveChecks.Save(provider,saveName,saveName + " Harbor",1,2048,11);
        fx.WriteText(Path.Combine(PlayerProfiles.DataIn(profile),TitleId,"storage","settings","settings.xml"),"<profile>" + name + "</profile>\n");
        foreach (var pair in new[]{ new KeyValuePair<string,string>(Game1,"dlss"), new KeyValuePair<string,string>(Game2,"fsr") }) {
            string game = Path.Combine(fx.Home,"games",pair.Key);
            Directory.CreateDirectory(game);
            var graphics = GraphicsSettings.Defaults();
            graphics.Upscaler = pair.Value;
            graphics.Save(game,"launcher");
        }
        ProfileGraphics.Exchange(fx.Home,profile.id,PlayerProfiles.DefaultId,null,when);
        return profile;
    }

    static string ReadZipEntry(ZipArchive zip,string name) {
        var entry = zip.GetEntry(name);
        if (entry == null) return null;
        using (var reader = new StreamReader(entry.Open(),Encoding.UTF8)) return reader.ReadToEnd();
    }

    static void ReplaceZipEntry(ZipArchive zip,string name,byte[] bytes) {
        var old = zip.GetEntry(name);
        if (old != null) old.Delete();
        var entry = zip.CreateEntry(name,CompressionLevel.Optimal);
        using (var output = entry.Open()) output.Write(bytes,0,bytes.Length);
    }

    static void EditZip(string path,Action<ZipArchive> edit) {
        using (var disk = new FileStream(path,FileMode.Open,FileAccess.ReadWrite,FileShare.None))
        using (var zip = new ZipArchive(disk,ZipArchiveMode.Update)) edit(zip);
    }

    static string CopyBundle(string folder,string source,string name) {
        string path = Path.Combine(folder,name + ".zip");
        File.Copy(source,path,true);
        return path;
    }

    static void CheckLocales() {
        string[] keys = { "profileExport","profileImport","profileExportAsk","profileExportBody","profileExportDo","profileExported",
            "profileImportAsk","profileImportBody","profileImportDo","profileImported","profileBundleFilter","profileBundleOnlyPlayer",
            "profileBundleBadArchive","profileBundleTooLarge","profileBundleBadManifest","backupReason.beforeProfileImport" };
        var en = new Locale("en");
        foreach (string code in Locale.Codes) {
            var locale = new Locale(code);
            foreach (string key in keys) {
                string text = locale.T(key,"X");
                Need(!String.IsNullOrWhiteSpace(text),"locale " + code + " has " + key);
                if (en.Strings[key].Contains("{0}")) Need(text.Contains("X"),"locale " + code + " keeps placeholder for " + key);
            }
        }
    }

    internal static void Run(string root) {
        string storage = Environment.GetEnvironmentVariable("COROQ_LAUNCHER_STORAGE");
        try {
            Environment.SetEnvironmentVariable("COROQ_LAUNCHER_STORAGE","1");
            CheckLocales();
            RunChecks(root);
        } finally {
            Environment.SetEnvironmentVariable("COROQ_LAUNCHER_STORAGE",storage);
            ProfileBundle.ImportStep = null;
        }
    }

    static void RunChecks(string root) {
        Need(!String.IsNullOrEmpty(root) && Path.IsPathRooted(root),"test root is rooted");
        string parent = Path.Combine(root,"profile-bundle");
        Directory.CreateDirectory(parent);
        var now = new DateTime(2026,12,26,15,0,0,DateTimeKind.Utc);

        using (var fx = new ReliabilityFixture(parent,"case").Seed()) {
            var source = MakeSource(fx,"Traveler","SARC0001",now);
            var current = PlayerProfiles.Create(fx.Prefs,fx.Home,"Current",PlayerProfiles.Player,null,null,now.AddMinutes(1));
            SaveChecks.Save(Provider(PlayerProfiles.DataIn(current)),"SARC0005","Current Harbor",1,2048,29);
            fx.Prefs.profile = current.id;
            fx.Prefs.Write(fx.Home);
            string outside = fx.Resolve("Documents/outside-secret.txt");
            fx.WriteText(outside,"outside path is never bundled\n");
            string presetFile = Path.Combine(fx.PresetsFolder,"Fixture.json");
            string keybindFile = fx.KeybindsFile;
            string settingsBeforeExport = FileSha(fx.SettingsFile), outsideBefore = FileSha(outside);
            string presetBefore = fx.DigestText(fx.PresetsFolder), keybindsBefore = fx.DigestText(Path.GetDirectoryName(fx.KeybindsFile));
            string modsBefore = fx.DigestText(fx.ModsFolder), qolBefore = fx.DigestText(fx.QolStore);
            string sourceDataBefore = Digest(PlayerProfiles.DataIn(source));
            string sourceGraphicsBefore = Digest(ProfileGraphics.Folder(fx.Home,source.id));
            string currentDataBefore = Digest(PlayerProfiles.DataIn(current));
            string sourceRootBefore = Digest(source.folder), currentRootBefore = Digest(current.folder);

            string bundle = fx.Resolve("exports/traveler.zip");
            ProfileBundle.Export(fx.Prefs,fx.Home,source.id,bundle,Free);
            Need(File.Exists(bundle),"export writes the bundle");
            var manifest = ProfileBundle.Inspect(bundle);
            Need(manifest != null && manifest.Format == "indica-profile-bundle" && manifest.Version == 1
                && manifest.Profile != null && manifest.Profile.Name == "Traveler" && manifest.Profile.Kind == PlayerProfiles.Player
                && manifest.Profile.Created == source.created,"manifest profile metadata and schema");
            Need(manifest.Files.Count > 0 && manifest.Files.All(f => f.Path.StartsWith("saves/",StringComparison.Ordinal) || f.Path.StartsWith("graphics/",StringComparison.Ordinal)),
                "bundle contains only saves/ and graphics/ entries");
            Need(manifest.Files.Any(f => f.Path.StartsWith("saves/",StringComparison.Ordinal) && f.Path.Contains("SARC0001"))
                && manifest.Files.Any(f => f.Path == "graphics/" + Game1 + ".json") && manifest.Files.Any(f => f.Path == "graphics/" + Game2 + ".json"),
                "bundle carries source saves and both per-profile graphics snippets");
            Need(!manifest.Files.Any(f => f.Path.IndexOf("preset",StringComparison.OrdinalIgnoreCase) >= 0 || f.Path.IndexOf("keybind",StringComparison.OrdinalIgnoreCase) >= 0
                || f.Path.IndexOf("mod",StringComparison.OrdinalIgnoreCase) >= 0 || f.Path.IndexOf("qol",StringComparison.OrdinalIgnoreCase) >= 0
                || f.Path.IndexOf("outside",StringComparison.OrdinalIgnoreCase) >= 0 || f.Path.IndexOf("library",StringComparison.OrdinalIgnoreCase) >= 0),
                "bundle excludes global presets/keybinds/mods/QoL/libraries/outside paths");
            using (var disk = File.OpenRead(bundle))
            using (var zip = new ZipArchive(disk,ZipArchiveMode.Read)) {
                var names = zip.Entries.Select(e => e.FullName).ToList();
                Need(names.Count == manifest.Files.Count + 1 && names.Contains("manifest.json")
                    && manifest.Files.All(f => names.Contains(f.Path)),"archive entries match the manifest exactly");
                Need(zip.GetEntry("manifest.json").Length > 0 && StrictJson.IsObject(ReadZipEntry(zip,"manifest.json")),"manifest.json is strict JSON");
            }
            Need(FileSha(fx.SettingsFile) == settingsBeforeExport && FileSha(outside) == outsideBefore
                && fx.DigestText(fx.PresetsFolder) == presetBefore && fx.DigestText(Path.GetDirectoryName(fx.KeybindsFile)) == keybindsBefore
                && fx.DigestText(fx.ModsFolder) == modsBefore && fx.DigestText(fx.QolStore) == qolBefore
                && Digest(PlayerProfiles.DataIn(source)) == sourceDataBefore && Digest(ProfileGraphics.Folder(fx.Home,source.id)) == sourceGraphicsBefore
                && Digest(PlayerProfiles.DataIn(current)) == currentDataBefore && fx.Prefs.profile == current.id
                && Preferences.Load(fx.Home).profile == current.id,"export leaves active profile, saves, settings and global stores untouched");

            string blocked = fx.Resolve("exports/blocked.zip");
            var heldProblem = Refused(() => ProfileBundle.Export(fx.Prefs,fx.Home,source.id,blocked,Held));
            Need(heldProblem != null && heldProblem.Message == "savesHeld" && !File.Exists(blocked),"export is blocked while playing/held and writes no target");
            var start = PlayerProfiles.Create(fx.Prefs,fx.Home,"Point",PlayerProfiles.Start,"own-0123456789ab",null,now.AddMinutes(2));
            string startTarget = fx.Resolve("exports/start.zip");
            var startProblem = Refused(() => ProfileBundle.Export(fx.Prefs,fx.Home,start.id,startTarget,Free));
            Need(startProblem != null && startProblem.Message == "profileBundleOnlyPlayer" && !File.Exists(startTarget),"start-point profiles are refused for portable player bundles");

            string invalidDir = Path.Combine(fx.Root,"invalid"); Directory.CreateDirectory(invalidDir);
            int profilesBeforeInvalid = fx.Prefs.profiles.Count;
            string idsBeforeInvalid = Names(fx.Prefs.profiles.Select(p => p.id));
            string settingsBeforeInvalid = FileSha(fx.SettingsFile), profileRootsBefore = Names(DirNames(PlayerProfiles.Root(fx.Prefs)));
            string graphicsRootsBefore = Names(DirNames(Path.Combine(fx.Home,"profiles")));
            int backupsBeforeInvalid = SettingsBackup.List(fx.Home).Count;
            Action<string,string> refusedImport = delegate(string archive,string expected) {
                var problem = Refused(() => ProfileBundle.Import(fx.Prefs,fx.Home,archive,Free,fx.Local));
                Need(problem != null && problem.Message == expected,"invalid bundle " + Path.GetFileName(archive) + " refused as " + expected + " (got " + (problem == null ? "success" : problem.Message) + ")");
                Need(fx.Prefs.profiles.Count == profilesBeforeInvalid && Names(fx.Prefs.profiles.Select(p => p.id)) == idsBeforeInvalid
                    && FileSha(fx.SettingsFile) == settingsBeforeInvalid && Names(DirNames(PlayerProfiles.Root(fx.Prefs))) == profileRootsBefore
                    && Names(DirNames(Path.Combine(fx.Home,"profiles"))) == graphicsRootsBefore
                    && SettingsBackup.List(fx.Home).Count == backupsBeforeInvalid,"invalid bundle leaves profiles/settings/files/backups untouched: " + Path.GetFileName(archive));
            };

            string notZip = Path.Combine(invalidDir,"not-zip.zip"); File.WriteAllText(notZip,"not a bundle");
            refusedImport(notZip,"profileBundleBadArchive");
            string extra = CopyBundle(invalidDir,bundle,"extra"); EditZip(extra,delegate(ZipArchive zip) { ReplaceZipEntry(zip,"saves/extra.txt",Bytes("extra")); });
            refusedImport(extra,"profileBundleBadArchive");
            string traversal = CopyBundle(invalidDir,bundle,"traversal"); EditZip(traversal,delegate(ZipArchive zip) { ReplaceZipEntry(zip,"saves/../escape.txt",Bytes("escape")); });
            refusedImport(traversal,"profileBundleBadArchive");
            string backslash = CopyBundle(invalidDir,bundle,"backslash"); EditZip(backslash,delegate(ZipArchive zip) { ReplaceZipEntry(zip,"saves\\evil.txt",Bytes("evil")); });
            refusedImport(backslash,"profileBundleBadArchive");
            string colon = CopyBundle(invalidDir,bundle,"colon"); EditZip(colon,delegate(ZipArchive zip) { ReplaceZipEntry(zip,"saves/C:/evil.txt",Bytes("evil")); });
            refusedImport(colon,"profileBundleBadArchive");
            string absolute = CopyBundle(invalidDir,bundle,"absolute"); EditZip(absolute,delegate(ZipArchive zip) { ReplaceZipEntry(zip,"/saves/abs.txt",Bytes("abs")); });
            refusedImport(absolute,"profileBundleBadArchive");
            string collision = CopyBundle(invalidDir,bundle,"case-collision");
            string collisionName = "saves/" + manifest.Files.First(f => f.Path.StartsWith("saves/",StringComparison.Ordinal)).Path.Substring("saves/".Length).ToLowerInvariant();
            EditZip(collision,delegate(ZipArchive zip) { ReplaceZipEntry(zip,collisionName,Bytes("case")); });
            refusedImport(collision,"profileBundleBadArchive");
            string symlink = CopyBundle(invalidDir,bundle,"symlink");
            EditZip(symlink,delegate(ZipArchive zip) {
                var entry = zip.CreateEntry("saves/link.txt",CompressionLevel.Optimal);
                entry.ExternalAttributes = unchecked((int)(0xA000u << 16));
                using (var output = entry.Open()) { var b = Bytes("link"); output.Write(b,0,b.Length); }
            });
            refusedImport(symlink,"profileBundleBadArchive");
            string checksum = CopyBundle(invalidDir,bundle,"checksum");
            string firstSave = manifest.Files.First(f => f.Path.StartsWith("saves/",StringComparison.Ordinal)).Path;
            EditZip(checksum,delegate(ZipArchive zip) { ReplaceZipEntry(zip,firstSave,Bytes("changed save bytes")); });
            refusedImport(checksum,"profileBundleBadArchive");
            string missing = CopyBundle(invalidDir,bundle,"missing"); EditZip(missing,delegate(ZipArchive zip) { var e = zip.GetEntry(firstSave); if (e != null) e.Delete(); });
            refusedImport(missing,"profileBundleBadArchive");
            string badManifest = CopyBundle(invalidDir,bundle,"bad-manifest"); EditZip(badManifest,delegate(ZipArchive zip) { ReplaceZipEntry(zip,"manifest.json",Bytes("{}")); });
            refusedImport(badManifest,"profileBundleBadManifest");
            string badPath = CopyBundle(invalidDir,bundle,"bad-path");
            EditZip(badPath,delegate(ZipArchive zip) {
                string text = ReadZipEntry(zip,"manifest.json");
                var doc = Files.Json.Deserialize<Dictionary<string,object>>(text);
                var files = (ArrayList)doc["files"];
                ((Dictionary<string,object>)files[0])["path"] = "saves/../escaped";
                ReplaceZipEntry(zip,"manifest.json",Bytes(Files.Json.Serialize(doc)));
            });
            refusedImport(badPath,"profileBundleBadManifest");
            string tooLarge = CopyBundle(invalidDir,bundle,"too-large-manifest");
            EditZip(tooLarge,delegate(ZipArchive zip) { ReplaceZipEntry(zip,"manifest.json",Bytes(new string(' ',(int)ProfileBundle.MostManifest + 1))); });
            refusedImport(tooLarge,"profileBundleTooLarge");

            string settingsBeforeImport = File.ReadAllText(fx.SettingsFile);
            int backupsBeforeImport = SettingsBackup.List(fx.Home).Count;
            int profilesBeforeImport = fx.Prefs.profiles.Count;
            string currentRootBeforeImport = Digest(current.folder), sourceRootBeforeImport = Digest(source.folder);
            string globalSettingsBeforeImport = FileSha(fx.SettingsFile);
            var imported = ProfileBundle.Import(fx.Prefs,fx.Home,bundle,Free,fx.Local);
            Need(imported != null && imported.id != source.id && imported.id != current.id && imported.id != start.id
                && imported.name == "Traveler 2" && imported.kind == PlayerProfiles.Player && imported.created == source.created,
                "import creates a new id and free name with original profile metadata");
            Need(fx.Prefs.profiles.Count == profilesBeforeImport + 1 && PlayerProfiles.Find(fx.Prefs,imported.id) == imported,
                "new profile is recorded once without replacing existing profiles");
            Need(fx.Prefs.profile == current.id && Preferences.Load(fx.Home).profile == current.id
                && Digest(PlayerProfiles.DataIn(current)) == currentDataBefore,"default import leaves the active profile unchanged");
            Need(Digest(PlayerProfiles.DataIn(imported)) == sourceDataBefore,"imported saves match the source saves byte-for-byte");
            Need(Digest(ProfileGraphics.Folder(fx.Home,imported.id)) == sourceGraphicsBefore,"imported graphics snippets match source snippets byte-for-byte");
            Need(Digest(source.folder) == sourceRootBeforeImport && Digest(current.folder) == currentRootBeforeImport
                && Digest(PlayerProfiles.DataIn(start)) == "","existing profiles and their saves are untouched");
            Need(FileSha(outside) == outsideBefore && fx.DigestText(fx.PresetsFolder) == presetBefore
                && fx.DigestText(Path.GetDirectoryName(fx.KeybindsFile)) == keybindsBefore && fx.DigestText(fx.ModsFolder) == modsBefore
                && fx.DigestText(fx.QolStore) == qolBefore,"import preserves global presets/keybinds/mods/QoL and outside files");
            var backups = SettingsBackup.List(fx.Home);
            Need(backups.Count == backupsBeforeImport + 1 && backups.Any(i => i.Valid && i.Reason == "beforeProfileImport" && i.Label == "Traveler"),
                "import writes a valid pre-import settings snapshot");
            var backup = backups.First(i => i.Valid && i.Reason == "beforeProfileImport");
            using (var disk = File.OpenRead(backup.File))
            using (var zip = new ZipArchive(disk,ZipArchiveMode.Read))
                Need(ReadZipEntry(zip,"roaming/settings") == settingsBeforeImport,"pre-import settings snapshot holds the exact previous settings");
            Need(FileSha(fx.SettingsFile) != globalSettingsBeforeImport,"successful import records the new profile in settings");
            Need(PlayerProfiles.Free(fx.Prefs,"Traveler") == "Traveler 3","a second import would choose the next free name");
        }

        using (var fx = new ReliabilityFixture(parent,"failure").Seed()) {
            var source = MakeSource(fx,"Traveler","SARC0001",now.AddHours(1));
            string bundle = fx.Resolve("exports/failure.zip");
            ProfileBundle.Export(fx.Prefs,fx.Home,source.id,bundle,Free);
            int profilesBefore = fx.Prefs.profiles.Count;
            string idsBefore = Names(fx.Prefs.profiles.Select(p => p.id));
            byte[] settingsBefore = File.ReadAllBytes(fx.SettingsFile);
            string settingsPath = fx.SettingsFile;
            string profileRootBefore = Names(DirNames(PlayerProfiles.Root(fx.Prefs)));
            string graphicsRootBefore = Names(DirNames(Path.Combine(fx.Home,"profiles")));
            string sourceRootBefore = Digest(source.folder), sourceGraphicsBefore = Digest(ProfileGraphics.Folder(fx.Home,source.id));
            string globalBefore = fx.DigestText(fx.Local) + "|" + fx.DigestText(fx.PresetsFolder) + "|" + FileSha(fx.SettingsFile);
            try {
                foreach (string step in new[] { "afterBackup","afterCreate","afterSaves","afterGraphics" }) {
                    string failAt = step;
                    int backupsBefore = SettingsBackup.List(fx.Home).Count;
                    ProfileBundle.ImportStep = delegate(string reached) { if (reached == failAt) throw new IOException("injected profile import failure at " + reached); };
                    bool failed = false;
                    try { ProfileBundle.Import(fx.Prefs,fx.Home,bundle,Free,fx.Local); }
                    catch (IOException e) {
                        failed = e.Message == "injected profile import failure at " + failAt;
                        if (!failed) throw new InvalidOperationException("unexpected IOException at " + failAt + ": " + e.Message,e);
                    }
                    Need(failed,"injected failure reached at " + failAt);
                    Need(fx.Prefs.profiles.Count == profilesBefore && Names(fx.Prefs.profiles.Select(p => p.id)) == idsBefore
                        && fx.Prefs.profile == null && Preferences.Load(fx.Home).profile == null,
                        "failed import restores profile list and active profile: " + failAt);
                    Need(File.ReadAllBytes(settingsPath).SequenceEqual(settingsBefore),"failed import restores exact settings bytes: " + failAt);
                    Need(Names(DirNames(PlayerProfiles.Root(fx.Prefs))) == profileRootBefore
                        && Names(DirNames(Path.Combine(fx.Home,"profiles"))) == graphicsRootBefore,
                        "failed import removes only the newly created profile and graphics folders: " + failAt);
                    Need(Digest(source.folder) == sourceRootBefore && Digest(ProfileGraphics.Folder(fx.Home,source.id)) == sourceGraphicsBefore
                        && fx.DigestText(fx.Local) + "|" + fx.DigestText(fx.PresetsFolder) + "|" + FileSha(fx.SettingsFile) == globalBefore,
                        "failed import preserves existing profiles, graphics and global files: " + failAt);
                    var backups = SettingsBackup.List(fx.Home);
                    Need(backups.Count == backupsBefore + 1 && backups.Any(i => i.Valid && i.Reason == "beforeProfileImport" && i.Label == "Traveler"),
                        "failed import keeps the pre-import settings snapshot: " + failAt);
                }
            } finally { ProfileBundle.ImportStep = null; }
        }
        Shell.ProfileBundleSurfaceChecks(Path.Combine(parent,"ui-surfaces"));
        Console.WriteLine("profileBundle: strict indica-profile-bundle v1 save+graphics bundles; export omits globals/outside files and is held-blocked; bad zip/traversal/absolute/backslash/colon/case-collision/symlink/checksum/missing/manifest/large cases refused before mutation; import creates new free-named profile, preserves active/existing profiles and globals, writes beforeProfileImport settings backup; injected afterBackup/afterCreate/afterSaves/afterGraphics failures remove only new profile/graphics and restore exact settings; Profiles pane Coroq entry and menu opt-in export/import confirmation sheets, playing/engine-held/start-profile refusals tested; locales present in all 9 languages");
    }
}

internal sealed partial class Shell {
    static void A2S3Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("a2s3ui: " + what); }
    static Problem A2S3Problem(Action action) { try { action(); } catch (Problem p) { return p; } return null; }
    static string A2S3FileSha(string path) {
        using (var stream = File.OpenRead(path)) return Files.Hash(stream);
    }
    static string A2S3Digest(string folder) {
        if (String.IsNullOrEmpty(folder) || !Directory.Exists(folder)) return "";
        string root = Path.GetFullPath(folder).TrimEnd('\\');
        return String.Join("\n",Files.Tree(folder).Where(File.Exists).OrderBy(f => f,StringComparer.OrdinalIgnoreCase)
            .Select(f => { using (var stream = File.OpenRead(f)) return f.Substring(root.Length + 1).Replace('\\','/') + " " + new FileInfo(f).Length + " " + Files.Hash(stream); }));
    }
    static List<string> A2S3Texts(Shell shell) { return LogicalTexts(shell.overlay).ToList(); }
    static Button A2S3Button(Shell shell,string label) {
        return LogicalAll<Button>(shell.overlay).FirstOrDefault(b => NameOf(b) == label || (b.Content as string) == label);
    }
    static void A2S3Click(Button button) {
        if (button == null) throw new InvalidOperationException("a2s3ui: missing button");
        button.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
    }

    internal static void ProfileBundleSurfaceChecks(string root) {
        Directory.CreateDirectory(root);
        UiContext();
        bool still = Motion.Still; Motion.Still = true;
        var probe = EngineRunningProbe; EngineRunningProbe = () => false;
        try {
            using (var fx = new ReliabilityFixture(root,"profile-menu").Seed()) {
                var now = new DateTime(2026,12,26,15,0,0,DateTimeKind.Utc);
                var current = PlayerProfiles.Create(fx.Prefs,fx.Home,"Current",PlayerProfiles.Player,null,null,now);
                var player = PlayerProfiles.Create(fx.Prefs,fx.Home,"Traveler",PlayerProfiles.Player,null,null,now.AddMinutes(1));
                var start = PlayerProfiles.Create(fx.Prefs,fx.Home,"Point",PlayerProfiles.Start,"own-0123456789ab",null,now.AddMinutes(2));
                fx.WriteText(Path.Combine(PlayerProfiles.DataIn(player),"slot.bin"),"player save\n");
                fx.WriteText(Path.Combine(PlayerProfiles.DataIn(current),"slot.bin"),"current save\n");
                fx.Prefs.profile = current.id;
                fx.Prefs.Write(fx.Home);
                var shell = new Shell(fx.Home,fx.Prefs,false);
                try {
                    string playerBefore = A2S3Digest(player.folder), currentBefore = A2S3Digest(current.folder), startBefore = A2S3Digest(start.folder);
                    string settingsBefore = A2S3FileSha(fx.SettingsFile);
                    var pane = new StackPanel();
                    shell.ProfilesPane(pane);
                    A2S3Need(LogicalAll<Button>(pane).Count(b => NameOf(b) == shell.T("coroqImport")) == 1,"the Profiles pane has one Bring Coroq data over entry");
                    var playerLine = new ProfileLine { Id = player.id, Name = player.name, Profile = player };
                    var startLine = new ProfileLine { Id = start.id, Name = start.name, Profile = start };
                    var menu = shell.ProfileMenu(playerLine).Where(e => e != null).ToList();
                    var export = menu.Single(e => e.Label == shell.T("profileExport"));
                    var import = menu.Single(e => e.Label == shell.T("profileImport"));
                    A2S3Need(export.Off == null && import.Off == null,"idle player-profile export/import menu entries are enabled");
                    var startMenu = shell.ProfileMenu(startLine).Where(e => e != null).ToList();
                    A2S3Need(startMenu.Single(e => e.Label == shell.T("profileExport")).Off == shell.T("profileBundleOnlyPlayer"),
                        "start-point export menu entry is blocked as player-only");
                    A2S3Need(startMenu.Single(e => e.Label == shell.T("profileImport")).Off == null,"start-point row still offers profile import");

                    shell.playing = true;
                    var playing = shell.ProfileMenu(playerLine).Where(e => e != null).ToList();
                    A2S3Need(playing.Single(e => e.Label == shell.T("profileExport")).Off == shell.T("savesHeld")
                        && playing.Single(e => e.Label == shell.T("profileImport")).Off == shell.T("savesHeld"),
                        "playing guard blocks profile export/import menu entries with savesHeld");
                    var exportHeld = A2S3Problem(() => shell.ExportProfile(playerLine));
                    var importHeld = A2S3Problem(() => shell.ImportProfile());
                    A2S3Need(exportHeld != null && exportHeld.Message == "savesHeld" && importHeld != null && importHeld.Message == "savesHeld"
                        && shell.overlay.Children.Count == 0,"playing guard refuses export/import before a sheet or dialog");
                    shell.playing = false;

                    EngineRunningProbe = () => true;
                    var engineMenu = shell.ProfileMenu(playerLine).Where(e => e != null).ToList();
                    A2S3Need(engineMenu.Single(e => e.Label == shell.T("profileExport")).Off == shell.T("savesHeld")
                        && engineMenu.Single(e => e.Label == shell.T("profileImport")).Off == shell.T("savesHeld"),
                        "engine-running/held guard blocks profile export/import menu entries");
                    var engineExport = A2S3Problem(() => shell.ExportProfile(playerLine));
                    var engineRefused = A2S3Problem(() => shell.ImportProfile());
                    A2S3Need(engineExport != null && engineExport.Message == "savesHeld"
                        && engineRefused != null && engineRefused.Message == "savesHeld" && shell.overlay.Children.Count == 0,
                        "engine-running guard refuses export/import before a sheet or dialog");
                    EngineRunningProbe = () => false;
                    var startRefused = A2S3Problem(() => shell.ExportProfile(startLine));
                    A2S3Need(startRefused != null && startRefused.Message == "profileBundleOnlyPlayer" && shell.overlay.Children.Count == 0,
                        "start-point export handler refuses before a sheet or dialog");

                    export.Act();
                    A2S3Need(shell.overlay.Children.Count == 1,"the export menu entry opens its opt-in confirmation sheet");
                    var exportTexts = A2S3Texts(shell);
                    A2S3Need(exportTexts.Contains(shell.T("profileExportAsk",player.name)) && exportTexts.Contains(shell.T("profileExportBody"))
                        && A2S3Button(shell,shell.T("profileExportDo")) != null && A2S3Button(shell,shell.T("cancel")) != null,
                        "export confirmation names the profile and explains the bundle contents");
                    A2S3Need(A2S3Digest(player.folder) == playerBefore && A2S3Digest(current.folder) == currentBefore
                        && A2S3Digest(start.folder) == startBefore && A2S3FileSha(fx.SettingsFile) == settingsBefore
                        && fx.Prefs.profile == current.id && fx.Prefs.profiles.Count == 3,
                        "opening export confirmation changes no profile, save, setting or active profile");
                    A2S3Click(A2S3Button(shell,shell.T("cancel")));
                    A2S3Need(shell.overlay.Children.Count == 0 && fx.Prefs.profiles.Count == 3 && fx.Prefs.profile == current.id
                        && Preferences.Load(fx.Home).profile == current.id && A2S3Digest(player.folder) == playerBefore
                        && A2S3Digest(current.folder) == currentBefore && A2S3FileSha(fx.SettingsFile) == settingsBefore,
                        "cancelling export confirmation closes the sheet and leaves profiles/saves/settings/active profile unchanged");

                    var importMenu = shell.ProfileMenu(playerLine).Where(e => e != null).Single(e => e.Label == shell.T("profileImport"));
                    importMenu.Act();
                    A2S3Need(shell.overlay.Children.Count == 1,"the import menu entry opens its opt-in confirmation sheet");
                    var importTexts = A2S3Texts(shell);
                    A2S3Need(importTexts.Contains(shell.T("profileImportAsk")) && importTexts.Contains(shell.T("profileImportBody"))
                        && A2S3Button(shell,shell.T("profileImportDo")) != null && A2S3Button(shell,shell.T("cancel")) != null,
                        "import confirmation explains new-profile behavior and keeping the current profile");
                    A2S3Need(A2S3Digest(player.folder) == playerBefore && A2S3FileSha(fx.SettingsFile) == settingsBefore
                        && fx.Prefs.profiles.Count == 3 && fx.Prefs.profile == current.id,"opening import confirmation changes no state");
                    A2S3Click(A2S3Button(shell,shell.T("cancel")));
                    A2S3Need(shell.overlay.Children.Count == 0 && fx.Prefs.profiles.Count == 3 && fx.Prefs.profile == current.id
                        && Preferences.Load(fx.Home).profile == current.id && A2S3Digest(player.folder) == playerBefore
                        && A2S3Digest(current.folder) == currentBefore && A2S3Digest(start.folder) == startBefore
                        && A2S3FileSha(fx.SettingsFile) == settingsBefore,
                        "cancelling import confirmation closes the sheet and leaves profiles/saves/settings/active profile unchanged");
                } finally { shell.Close(); }
            }
        } finally { EngineRunningProbe = probe; Motion.Still = still; }
        Console.WriteLine("profileBundle surfaces: profile-pane Coroq entry; export/import menu entries refuse while playing or engine-held and refuse start-point export; opt-in confirmation sheets show bundle/import explanations; cancel/refusal leaves profiles, saves, settings and active profile unchanged");
    }
}
}
