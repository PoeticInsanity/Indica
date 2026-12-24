// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Web.Script.Serialization;

namespace Coroq {
// Isolated, temp-only simulation of Setup's detection, update-in-place, confirmation, backup/rollback
// and updater handoff. COROQ_PROFILE_DIR and COROQ_SETUP_REGISTRY_DIR keep it away from real AppData
// and from the Windows registry. Run with: IndicaSetup.exe --self-test DIR
internal static class SetupSimulation {
    static string logFile;
    static void Say(string line) { File.AppendAllText(logFile,line + Environment.NewLine,new UTF8Encoding(false)); }
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException(what); }
    static void ExpectProblem(Action act,string key,string what) {
        try { act(); }
        catch (SetupProblem p) { if (p.Message == key) return; throw new InvalidOperationException(what + ": got " + p.Message); }
        throw new InvalidOperationException(what + ": no " + key);
    }
    static void Put(string file,string text) {
        Directory.CreateDirectory(Path.GetDirectoryName(file));
        File.WriteAllText(file,text,new UTF8Encoding(false));
    }
    static string Digest(string file) {
        using (var sha = SHA256.Create())
        using (var stream = File.OpenRead(file))
            return BitConverter.ToString(sha.ComputeHash(stream)).Replace("-","").ToLowerInvariant();
    }
    static string Snapshot(string root) {
        var lines = new List<string>();
        if (!Directory.Exists(root)) return "";
        foreach (string folder in Directory.GetDirectories(root,"*",SearchOption.AllDirectories).OrderBy(p => p,StringComparer.OrdinalIgnoreCase))
            lines.Add("D " + folder.Substring(root.Length));
        foreach (string file in Directory.GetFiles(root,"*",SearchOption.AllDirectories).OrderBy(p => p,StringComparer.OrdinalIgnoreCase))
            lines.Add("F " + file.Substring(root.Length) + "|" + new FileInfo(file).Length + "|" + Digest(file));
        return String.Join("\n",lines);
    }
    static Dictionary<string,SetupRegistry.Record> Read(string file) {
        if (!File.Exists(file)) return new Dictionary<string,SetupRegistry.Record>(StringComparer.OrdinalIgnoreCase);
        var read = new JavaScriptSerializer().Deserialize<Dictionary<string,SetupRegistry.Record>>(File.ReadAllText(file,Encoding.UTF8));
        return read == null ? new Dictionary<string,SetupRegistry.Record>(StringComparer.OrdinalIgnoreCase) : new Dictionary<string,SetupRegistry.Record>(read,StringComparer.OrdinalIgnoreCase);
    }
    static void WriteEntry(string file,string key,string shown,string version,string folder,string setup = "IndicaSetup.exe") {
        var entries = Read(file);
        entries[key] = new SetupRegistry.Record {
            DisplayName = shown, DisplayVersion = version, InstallLocation = folder,
            UninstallString = "\"" + Path.Combine(folder,setup) + "\" /uninstall /scope=user /target=\"" + folder + "\""
        };
        Directory.CreateDirectory(Path.GetDirectoryName(file));
        File.WriteAllText(file,new JavaScriptSerializer().Serialize(entries),new UTF8Encoding(false));
    }
    static void Clear(string dir) {
        if (!Directory.Exists(dir)) { Directory.CreateDirectory(dir); return; }
        foreach (string f in Directory.GetFiles(dir,"*",SearchOption.AllDirectories)) { File.SetAttributes(f,FileAttributes.Normal); File.Delete(f); }
        foreach (string d in Directory.GetDirectories(dir,"*",SearchOption.AllDirectories).OrderByDescending(p => p.Length)) Directory.Delete(d,true);
    }
    static void SeedInstall(string folder,string version,bool markers = true) {
        Put(Path.Combine(folder,ProductNames.Launcher),"launcher " + version);
        Put(Path.Combine(folder,"coroq-desktop.exe"),"desktop " + version);
        Put(Path.Combine(folder,"native","coroq-engine.exe"),"engine " + version);
        Put(Path.Combine(folder,"IndicaSetup.exe"),"front-end " + version);
        Put(Path.Combine(folder,"old-only.bin"),"old file");
        Put(Path.Combine(folder,ProductNames.FileList),"{\"format\":1,\"files\":[\"Indica.exe\",\"coroq-desktop.exe\",\"native/coroq-engine.exe\",\"IndicaSetup.exe\",\"old-only.bin\",\"indica-files.json\"]}");
        if (markers) Put(Path.Combine(folder,ProductNames.Marker + "version"),version);
    }
    static string EntryJson(string dir) { return Path.Combine(dir,"user64.json"); }

    internal static int Run(string root,string language) {
        logFile = Path.Combine(root,"setup-simulation.log");
        Directory.CreateDirectory(root);
        File.WriteAllText(logFile,"",new UTF8Encoding(false));
        string previousProfile = Environment.GetEnvironmentVariable("COROQ_PROFILE_DIR");
        string previousRegistry = Environment.GetEnvironmentVariable("COROQ_SETUP_REGISTRY_DIR");
        string config = Path.Combine(root,"config");
        string profile = Path.Combine(config,"profile"), registry = Path.Combine(config,"registry");
        try {
            Clear(config);
            Directory.CreateDirectory(profile); Directory.CreateDirectory(registry);
            Environment.SetEnvironmentVariable("COROQ_PROFILE_DIR",profile);
            Environment.SetEnvironmentVariable("COROQ_SETUP_REGISTRY_DIR",registry);
            string localPrograms = Path.Combine(profile,"Local","Programs"), defaultFolder = Path.Combine(localPrograms,ProductNames.Product);
            string roaming = Path.Combine(profile,"Roaming"), local = Path.Combine(profile,"Local");

            // Decoy data: Coroq, Kelvaroq and VODKA folders and Indica's own data must never be touched by detection,
            // backup, rollback or ARP cleanup.
            foreach (string place in new[]{ roaming,local }) {
                foreach (string name in new[]{ "Coroq","Kelvaroq","VODKA" }) {
                    Put(Path.Combine(place,name,"settings"),"{\"schema_version\":2,\"product\":\"" + name + "\"}");
                    Put(Path.Combine(place,name,"data","7952987A","saves","slot"),"save-" + name);
                    Put(Path.Combine(place,name,"cache","pipelines.bin"),"cache-" + name);
                }
            }
            Put(Path.Combine(roaming,"Indica","settings"),"{\"schema_version\":2,\"language\":\"en\"}");
            Put(Path.Combine(roaming,"Indica","saves-backup","keep"),"keep");
            Put(Path.Combine(local,"Indica","data","7952987A","saves","slot"),"save-indica");
            Put(Path.Combine(local,"Indica","cache","cache-key.txt"),"cache");
            string decoys = String.Join("\n",from place in new[]{ roaming,local } from name in new[]{ "Coroq","Kelvaroq","VODKA" } select Snapshot(Path.Combine(place,name)));
            string roamingIndica = Snapshot(Path.Combine(roaming,"Indica"));
            string localIndicaData = Snapshot(Path.Combine(local,"Indica","data"));

            // 1. Version ordering: display/semantic versions, never equal numeric FileVersion.
            Say("version: display/semantic order and numeric equality guard");
            Need(SetupVersion.Same("0.3.0 RC.2","0.3.0-rc.2"),"0.3.0 RC.2 and 0.3.0-rc.2 are the same version");
            Need(!SetupVersion.Same("0.3.0 RC.1","0.3.0 RC.2"),"RC.1 and RC.2 differ");
            Need(SetupVersion.IsOlder("0.3.0 RC.1","0.3.0 RC.2") && !SetupVersion.IsOlder("0.3.0 RC.2","0.3.0 RC.1"),"RC.1 is older than RC.2");
            Need(!SetupVersion.Same("0.3.0.0","0.3.0.0") && !SetupVersion.Same("0.3.0.0","0.3.0 RC.2"),"equal numeric file versions are never the same version");
            Need(SetupVersion.SameExisting("0.3.0.0","0.3.0.0") && !SetupVersion.SameExisting("0.3.0.1","0.3.0.0"),"numeric version identity only for selection recheck");
            Need(!SetupVersion.IsOlder("0.3.0.0","0.3.0 RC.2") && !SetupVersion.IsOlder("0.3.0 RC.2","0.3.0.0"),"numeric file versions do not order releases");
            Need(!SetupVersion.Same("0.3.0","0.3.0 RC.2") && SetupVersion.IsOlder("0.3.0 RC.2","0.3.0"),"release is newer than its RC");
            Need(SetupVersion.Shown("0.3.0-rc.2") == "0.3.0 RC.2" && SetupVersion.Shown("0.3.0 RC.1") == "0.3.0 RC.1","display form");
            Need(WindowsEntry.ShownVersion("0.3.0-rc.2") == "0.3.0 RC.2" && WindowsEntry.SameVersion("0.3.0-rc.2","0.3.0 RC.2"),"ARP display form");
            Need(WindowsEntry.IsProductName("Indica") && WindowsEntry.IsProductName("Indica 0.3.0 RC.2") && !WindowsEntry.IsProductName("IndicaTool"),"Indica ARP name");
            Need(WindowsEntry.Own == "{7E3B2A41-9C5D-4F18-A6E2-3D8B5C1F9A27}_is1","RC1-compatible AppId");
            Need(SetupTarget.Action(null,"0.3.0 RC.2") == "install","fresh action");
            Need(SetupTarget.Action(new Installed { Version = "0.3.0 RC.1" },"0.3.0 RC.2") == "update","older action");
            Need(SetupTarget.Action(new Installed { Version = "0.3.0 RC.2" },"0.3.0-rc.2") == "reinstall","same display version action");
            Need(SetupTarget.Action(new Installed { Version = "0.3.0.0" },"0.3.0 RC.2") == "update","numeric ARP version is not treated as current");

            // 2. Fresh install: per-user default folder, nothing existing, nothing created by resolving.
            Say("fresh: default folder and no existing installation");
            Need(Installed.Find(false) == null && Installed.Find(true) == null,"empty registry");
            var fresh = SetupTarget.Resolve(new List<string>(),null,null,null);
            Need(fresh != null && fresh.Existing == null && !fresh.AllUsers && SetupTarget.Same(fresh.Folder,defaultFolder),"per-user default folder");
            Need(!Directory.Exists(defaultFolder),"resolving a fresh install creates nothing");

            // 3. RC1 -> RC2 in place (HKCU Registry64 fixture), custom folder, no second copy.
            Say("update: RC1 -> RC2 in place");
            string rc1 = Path.Combine(profile,"Games","Indica");
            SeedInstall(rc1,"0.3.0 RC.1");
            WriteEntry(EntryJson(registry),WindowsEntry.Own,"Indica","0.3.0 RC.1",rc1);
            var user = Installed.Find(false);
            Need(user != null && !user.Uncertain && user.Version == "0.3.0 RC.1" && SetupTarget.Same(user.Location,rc1) && !user.AllUsers,"RC1 found from ARP");
            Need(Installed.Find(true) == null,"no machine installation");
            var update = SetupTarget.Resolve(new List<string>(),user,null,null);
            Need(update.Existing != null && SetupTarget.Same(update.Folder,rc1) && !update.AllUsers,"update stays in the original folder");
            Need(SetupTarget.Action(update.Existing,"0.3.0 RC.2") == "update","RC1 is an update");
            string other = Path.Combine(profile,"Games","IndicaSecond");
            ExpectProblem(() => SetupTarget.Resolve(new List<string>{"/CURRENTUSER","/DIR=" + other},user,null,null),"failTarget","a second copy is refused");
            ExpectProblem(() => SetupTarget.Select(true,null,user,null),"failTarget","all-users second copy is refused");
            ExpectProblem(() => SetupTarget.Resolve(new List<string>{"/ALLUSERS","/DIR=" + Path.Combine(profile,"All","Indica")},user,null,null),"failTarget","other-scope second copy is refused");

            // 4. Registry views and hives: HKCU 32-bit view, HKLM 64-bit view, foreign entry ignored.
            Say("registry: HKCU/HKLM and Registry64/Registry32 views");
            Clear(registry);
            string viewFolder = Path.Combine(profile,"Views","Indica");
            SeedInstall(viewFolder,"0.3.0 RC.1");
            var user32 = Path.Combine(registry,"user32.json");
            WriteEntry(user32,WindowsEntry.Own,"Indica","0.3.0 RC.1",viewFolder);
            var from32 = Installed.Find(false);
            Need(from32 != null && from32.Version == "0.3.0 RC.1" && SetupTarget.Same(from32.Location,viewFolder),"HKCU Registry32 view is read");
            Clear(registry);
            string machineFolder = Path.Combine(profile,"Views","All","Indica");
            SeedInstall(machineFolder,"0.3.0 RC.2");
            WriteEntry(Path.Combine(registry,"machine64.json"),"{11111111-2222-3333-4444-555555555555}_is1","Indica 0.3.0 RC.2","0.3.0 RC.2",machineFolder);
            WriteEntry(Path.Combine(registry,"machine64.json"),"{99999999-2222-3333-4444-555555555555}_is1","Other App","1.0.0",machineFolder);
            var fromMachine = Installed.Find(true);
            Need(fromMachine != null && fromMachine.AllUsers && fromMachine.Version == "0.3.0 RC.2" && SetupTarget.Same(fromMachine.Location,machineFolder),"HKLM Registry64 view, Indica-name entry with markers");
            Need(Installed.Find(false) == null,"no HKCU entry");
            var machineTarget = SetupTarget.Resolve(new List<string>{"/ALLUSERS"},null,fromMachine,null);
            Need(machineTarget.AllUsers && SetupTarget.Same(machineTarget.Folder,machineFolder) && machineTarget.Existing != null,"all-users update in place");
            Clear(registry);
            string user64Folder = Path.Combine(profile,"Views","User64","Indica");
            SeedInstall(user64Folder,"0.3.0 RC.1");
            WriteEntry(Path.Combine(registry,"user64.json"),WindowsEntry.Own,"Indica","0.3.0 RC.1",user64Folder);
            var fromUser64 = Installed.Find(false);
            Need(fromUser64 != null && !fromUser64.AllUsers && fromUser64.Version == "0.3.0 RC.1" && SetupTarget.Same(fromUser64.Location,user64Folder),"HKCU Registry64 view is read");
            Clear(registry);
            string machine32Folder = Path.Combine(profile,"Views","All32","Indica");
            SeedInstall(machine32Folder,"0.3.0 RC.1");
            WriteEntry(Path.Combine(registry,"machine32.json"),WindowsEntry.Own,"Indica","0.3.0 RC.1",machine32Folder);
            var fromMachine32 = Installed.Find(true);
            Need(fromMachine32 != null && fromMachine32.AllUsers && fromMachine32.Version == "0.3.0 RC.1" && SetupTarget.Same(fromMachine32.Location,machine32Folder),"HKLM Registry32 view is read");
            Need(Installed.Find(false) == null,"machine32 entry is not a user installation");

            // Duplicate ARP entries for one folder in all four hives/views: one target, one cleanup.
            Clear(registry);
            string dupFolder = Path.Combine(profile,"Views","Duplicate","Indica");
            SeedInstall(dupFolder,"0.3.0 RC.1");
            string otherInstall = Path.Combine(profile,"Views","Other","Indica");
            SeedInstall(otherInstall,"0.3.0 RC.2");
            foreach (string file in new[]{"user32.json","user64.json","machine32.json","machine64.json"}) {
                WriteEntry(Path.Combine(registry,file),WindowsEntry.Own,"Indica","0.3.0 RC.1",dupFolder);
                WriteEntry(Path.Combine(registry,file),"{33333333-4444-5555-6666-777777777777}_is1","Indica","0.3.0 RC.1",dupFolder);
                WriteEntry(Path.Combine(registry,file),"{99999999-2222-3333-4444-555555555555}_is1","Other App","1.0.0",dupFolder);
            }
            WriteEntry(Path.Combine(registry,"user64.json"),"{44444444-5555-6666-7777-888888888888}_is1","Indica 0.3.0 RC.2","0.3.0 RC.2",otherInstall);
            var dupUser = Installed.Find(false);
            var dupMachine = Installed.Find(true);
            Need(dupUser != null && !dupUser.AllUsers && dupUser.Version == "0.3.0 RC.1" && SetupTarget.Same(dupUser.Location,dupFolder),"duplicate multi-view entries resolve to one user target");
            Need(dupMachine != null && dupMachine.AllUsers && dupMachine.Version == "0.3.0 RC.1" && SetupTarget.Same(dupMachine.Location,dupFolder),"duplicate multi-view entries resolve to one machine target");
            var forgetDup = new Installed { Location = dupFolder, Version = "0.3.0 RC.1" };
            forgetDup.Forget();
            foreach (string file in new[]{"user32.json","user64.json","machine32.json","machine64.json"}) {
                var left = Read(Path.Combine(registry,file));
                Need(!left.Values.Any(v => v != null && WindowsEntry.IsProductName(v.DisplayName) && SetupTarget.Same((v.InstallLocation ?? "").TrimEnd('\\'),dupFolder)),
                    "all duplicate Indica entries removed from " + file);
                Need(left.Values.Any(v => v != null && v.DisplayName == "Other App" && SetupTarget.Same(v.InstallLocation,dupFolder)), "foreign entry kept in " + file);
            }
            Need(Read(Path.Combine(registry,"user64.json")).Values.Any(v => v != null && SetupTarget.Same(v.InstallLocation,otherInstall) && v.DisplayName == "Indica 0.3.0 RC.2"),"other Indica folder entry kept by Forget");

            // 5. Same-version repair and semver/display equivalence.
            Say("reinstall: same version repair keeps the folder");
            Clear(registry);
            Put(Path.Combine(defaultFolder,"seed"),"old");
            SeedInstall(defaultFolder,"0.3.0 RC.2");
            WriteEntry(EntryJson(registry),WindowsEntry.Own,"Indica 0.3.0 RC.2","0.3.0 RC.2",defaultFolder);
            var rc2 = Installed.Find(false);
            Need(rc2 != null && rc2.Version == "0.3.0 RC.2" && SetupTarget.Action(rc2,"0.3.0-rc.2") == "reinstall","same-version repair detected");
            var repair1 = SetupTarget.Resolve(new List<string>{"/CURRENTUSER"},rc2,null,null);
            var repair2 = SetupTarget.Resolve(new List<string>{"/CURRENTUSER","/DIR=" + defaultFolder},rc2,null,null);
            Need(repair1.SameOperation(repair2) && SetupTarget.Same(repair1.Folder,defaultFolder),"same repair selection");
            Clear(registry);
            WriteEntry(EntryJson(registry),WindowsEntry.Own,"Indica 0.3.0 RC.1","0.3.0-rc.1",defaultFolder);
            var oldSemver = Installed.Find(false);
            Need(oldSemver != null && SetupTarget.Action(oldSemver,"0.3.0 RC.2") == "update","semver RC.1 is still an update");
            Clear(registry);
            WriteEntry(EntryJson(registry),WindowsEntry.Own,"Indica","0.3.0.0",defaultFolder);
            var numeric = Installed.Find(false);
            Need(numeric != null && SetupTarget.Action(numeric,"0.3.0 RC.2") == "update","numeric 0.3.0.0 is never treated as up to date");

            // 6. Marker fallback / uncertain candidate: no ARP entry, markers only.
            Say("uncertain: folder markers without ARP entry need confirmation");
            Clear(registry);
            Clear(defaultFolder);
            SeedInstall(defaultFolder,"0.3.0 RC.1");
            Need(Installed.Find(false) == null,"no ARP entry means Find returns no confirmed installation");
            var probe = Installed.Probe(defaultFolder,false);
            Need(probe != null && probe.Uncertain && !probe.Unknown && probe.Version == "0.3.0 RC.1","marker-only folder is an uncertain candidate");
            var uncertainTarget = SetupTarget.Resolve(new List<string>(),null,null,null);
            Need(uncertainTarget.Existing != null && uncertainTarget.Existing.Uncertain && uncertainTarget.Existing.Version == "0.3.0 RC.1" &&
                SetupTarget.Same(uncertainTarget.Folder,defaultFolder),"default folder with markers becomes uncertain existing");
            var uncertainExplicit = SetupTarget.Resolve(new List<string>{"/DIR=" + Path.Combine(profile,"Other","Indica")},null,null,null);
            Need(uncertainExplicit.Existing == null && !uncertainExplicit.AllUsers,"custom folder without markers stays fresh");
            Put(Path.Combine(profile,"Games2","Indica","indica-files.json"),"{\"files\":[]}");
            var markerOnly = SetupTarget.Resolve(new List<string>{"/DIR=" + Path.Combine(profile,"Games2","Indica")},null,null,null);
            Need(markerOnly.Existing != null && markerOnly.Existing.Uncertain && !markerOnly.Existing.Unknown,"a lone Indica marker is an uncertain candidate");
            // ARP own entry whose folder lost the install markers is also uncertain, not unknown.
            Clear(registry); Clear(defaultFolder); Put(Path.Combine(defaultFolder,"foreign.txt"),"keep");
            WriteEntry(EntryJson(registry),WindowsEntry.Own,"Indica","0.3.0 RC.1",defaultFolder);
            var stale = Installed.Find(false);
            Need(stale != null && stale.Uncertain,"own ARP entry without markers is uncertain");

            // 7. Unknown non-empty folder is refused, never silently overwritten.
            Say("unknown folder: refused");
            Clear(registry); Clear(defaultFolder);
            Put(Path.Combine(defaultFolder,"foreign.txt"),"keep");
            string unknownPrint = Snapshot(defaultFolder);
            ExpectProblem(() => SetupTarget.Resolve(new List<string>(),null,null,null),"failUnknownFolder","unknown default folder refused");
            ExpectProblem(() => SetupTarget.Resolve(new List<string>{"/DIR=" + defaultFolder},null,null,null),"failUnknownFolder","unknown chosen folder refused");
            Need(Snapshot(defaultFolder) == unknownPrint,"unknown folder untouched");
            Clear(registry); Clear(defaultFolder);

            // 8. Backup and rollback of a failed update restores the previous install byte for byte.
            Say("backup: failed update rolls back");
            SeedInstall(rc1,"0.3.0 RC.1");
            WriteEntry(EntryJson(registry),WindowsEntry.Own,"Indica","0.3.0 RC.1",rc1);
            string before = Snapshot(rc1);
            var backup = InstallBackup.Capture(rc1,"0.3.0 RC.2");
            Need(backup != null && backup.Active && backup.Bytes > 0,"backup captured");
            Put(Path.Combine(rc1,"Indica.exe"),"broken rc2 launcher");
            Put(Path.Combine(rc1,"partial-new.dll"),"new");
            File.Delete(Path.Combine(rc1,ProductNames.FileList));
            Put(Path.Combine(rc1,ProductNames.Marker + "version"),"0.3.0 RC.2");
            Put(Path.Combine(rc1,"native","coroq-engine.exe"),"partial engine");
            Need(Snapshot(rc1) != before,"failed update changed the folder");
            Need(backup.Rollback(),"rollback succeeds");
            Need(Snapshot(rc1) == before,"folder restored byte for byte");
            Need(!Directory.Exists(backup.Source),"backup folder removed after rollback");
            var afterRollback = Installed.Find(false);
            Need(afterRollback != null && afterRollback.Version == "0.3.0 RC.1" && SetupTarget.Same(afterRollback.Location,rc1),"ARP still names RC1");
            Need(!backup.Rollback(),"rollback of an inactive backup is refused");

            // 9. Staged updater handoff: Inspect sees update.json, Retire deletes it only after the version matches.
            Say("updater handoff: staged update notice retired after update");
            string updates = Path.Combine(local,"Indica","updates");
            Put(Path.Combine(updates,"update.json"),new JavaScriptSerializer().Serialize(new Dictionary<string,object> {
                {"format",1},{"tag","v0.3.0-test.40"},{"state","staged"},{"install",rc1},{"helper",0}
            }));
            var target = new SetupTarget { AllUsers = false, Folder = rc1, Existing = afterRollback };
            var staged = StagedUpdate.Inspect(target);
            Need(staged != null,"staged update is detected");
            WriteEntry(EntryJson(registry),WindowsEntry.Own,"Indica 0.3.0 RC.2","0.3.0 RC.2",rc1);
            Put(Path.Combine(rc1,ProductNames.Marker + "version"),"0.3.0 RC.2");
            var updated = Installed.Find(false);
            Need(updated != null && updated.Version == "0.3.0 RC.2","updated ARP version");
            ExpectProblem(() => staged.Retire(updated,"0.3.0 RC.1"),"failTarget","wrong version does not retire the update");
            Need(File.Exists(Path.Combine(updates,"update.json")),"update.json kept on version mismatch");
            staged.Retire(updated,"0.3.0-rc.2");
            Need(!File.Exists(Path.Combine(updates,"update.json")),"update.json retired after matching version");

            // 10. Uninstall ARP cleanup leaves program folder and Indica data; decoys stay untouched.
            Say("cleanup: Forget removes only this folder's ARP entries");
            string forgetFolder = Path.Combine(profile,"Forget","Indica");
            SeedInstall(forgetFolder,"0.3.0 RC.2");
            WriteEntry(EntryJson(registry),WindowsEntry.Own,"Indica 0.3.0 RC.2","0.3.0 RC.2",forgetFolder);
            WriteEntry(Path.Combine(registry,"machine64.json"),"{22222222-3333-4444-5555-666666666666}_is1","Other App","1.0.0",forgetFolder);
            var forget = Installed.Find(false);
            Need(forget != null,"install before Forget");
            forget.Forget();
            Need(Installed.Find(false) == null,"ARP entry removed");
            Need(Read(Path.Combine(registry,"machine64.json")).Count == 1,"foreign ARP entry kept");
            Need(File.Exists(Path.Combine(forgetFolder,ProductNames.Launcher)),"program folder not removed by Forget");

            // 11. Lock folders and profile home are Indica-only.
            Say("isolation: Indica-only folders");
            string home = Installed.ProfileHome;
            Need(SetupTarget.Same(home,Path.Combine(roaming,ProductNames.Product)),"ProfileHome is %APPDATA%\\Indica");
            var locks = Installed.LockFolders();
            Need(locks.Length == 3 && locks.All(p => SetupTarget.Same(p,Path.Combine(roaming,"Indica")) || SetupTarget.Same(p,Path.Combine(local,"Indica")) ||
                p.StartsWith(Path.Combine(local,"Indica") + "\\",StringComparison.OrdinalIgnoreCase)),"lock folders are Indica-only");
            Need(SetupTarget.Same(SetupPlaces.DefaultFolder(false),Path.Combine(local,"Programs","Indica")),"default folder is %LOCALAPPDATA%\\Programs\\Indica");

            // Verify decoys and Indica's own data folders were never touched (updates/update.json changed only).
            string decoysAfter = String.Join("\n",from place in new[]{ roaming,local } from name in new[]{ "Coroq","Kelvaroq","VODKA" } select Snapshot(Path.Combine(place,name)));
            Need(decoysAfter == decoys,"Coroq, Kelvaroq and VODKA folders are byte for byte unchanged");
            Need(Snapshot(Path.Combine(roaming,"Indica")) == roamingIndica,"Indica roaming data unchanged");
            Need(Snapshot(Path.Combine(local,"Indica","data")) == localIndicaData,"Indica local saves unchanged");
            Need(File.Exists(Path.Combine(roaming,"Indica","settings")) && File.Exists(Path.Combine(local,"Indica","data","7952987A","saves","slot")),"Indica settings and saves stay in place");
            Say("setup simulation: OK");
            return 0;
        } catch (Exception ex) {
            Say("setup simulation: FAIL " + ex.GetType().Name + ": " + ex.Message);
            if (!(ex is InvalidOperationException || ex is SetupProblem)) Say(ex.ToString());
            return 1;
        } finally {
            Environment.SetEnvironmentVariable("COROQ_PROFILE_DIR",previousProfile);
            Environment.SetEnvironmentVariable("COROQ_SETUP_REGISTRY_DIR",previousRegistry);
        }
    }
}
}
