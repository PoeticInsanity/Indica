// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;

namespace Coroq {
internal static class LauncherToolsChecks {
    const string TitleId = "7952987A", Config = "00000000-0000-0000-0000-00007952987a";
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("launcherTools: " + what); }
    static string Provider(string data) { return Path.Combine(data,TitleId,"saves","0009000000000001",Config); }

    static void Emulator(string data,int fill) {
        SaveChecks.Save(Provider(data),"SARC0015","Night ferry",1,4096,(byte)fill);
        SaveChecks.Save(Provider(data),"Player","Player",4,512,(byte)(fill + 1));
        Directory.CreateDirectory(Path.Combine(data,TitleId,"storage","settings"));
        File.WriteAllText(Path.Combine(data,TitleId,"storage","settings","settings.xml"),"<settings fill=\"" + fill + "\"/>");
    }

    internal static void Foreign(string root,string home,Preferences p) {
        string history = Path.Combine(home,"snapshots");
        string apps = Path.Combine(root,"Local"), desk = Path.Combine(root,"Desktop");
        string appData = Path.Combine(apps,"other-runner","data");
        string portable = Path.Combine(desk,"portable-0.6.2"), portableData = Path.Combine(portable,"data");
        string pointed = Path.Combine(root,"elsewhere","runner-data");
        Emulator(appData,10); Emulator(portableData,20); Emulator(pointed,30);
        File.WriteAllText(Path.Combine(portable,"BUILD.txt"),"Portable runner v0.6.2 for Windows x64\nversion=v0.6.2\n");
        Directory.CreateDirectory(Path.Combine(apps,"pointer"));
        File.WriteAllText(Path.Combine(apps,"pointer","launcher.ini"),"zoom=1\ndata_dir=" + pointed + "\n");
        Directory.CreateDirectory(Path.Combine(apps,"nothing","data","cache"));
        Directory.CreateDirectory(Path.Combine(desk,"deep","a","b","c","data",TitleId,"saves"));
        string games = Path.Combine(root,"Disk","Games","Runners","runner","data"), named = Path.Combine(root,"Disk","Coroq-data"), profile = Path.Combine(apps,KelvaroqImport.Tool,"profiles","0123456789ab","data"),
            aside = Path.Combine(root,"Other disk","Our saves"), moved = Path.Combine(root,"Other disk","Moved saves"), cut = Path.Combine(root,"Other disk","Saves of cut settings"), json = Path.Combine(root,"Other disk","Named in json");
        foreach (string folder in new[]{ games,named,profile,aside,Path.Combine(moved,"data"),cut,json }) Emulator(folder,50);
        Emulator(p.data,40);
        string roaming = Path.Combine(root,"Roaming");
        Directory.CreateDirectory(Path.Combine(roaming,KelvaroqImport.Tool)); Directory.CreateDirectory(Path.Combine(roaming,ProductNames.Product)); Directory.CreateDirectory(Path.Combine(apps,"json"));
        string legacy = Path.Combine(root,"Other disk","Legacy saves"); Emulator(legacy,50);
        File.WriteAllText(Path.Combine(roaming,KelvaroqImport.Tool,"settings"),new Preferences { data = legacy }.Snapshot());
        File.WriteAllText(Path.Combine(roaming,ProductNames.Product,"settings"),new Preferences { data = aside, profiles = new List<PlayerProfile> { new PlayerProfile { id = "0123456789ab", name = "Two", folder = moved } } }.Snapshot());
        string whole = new Preferences { data = cut }.Snapshot();
        File.WriteAllText(Path.Combine(roaming,ProductNames.Product,"settings.unreadable-20261223-210000"),whole.Substring(0,whole.IndexOf("\"data\"",StringComparison.Ordinal) + 20 + Files.Json.Serialize(cut).Length));
        File.WriteAllText(Path.Combine(apps,"json","launcher-config.json"),"{\"paths\":{\"dataDir\":" + Files.Json.Serialize(json) + ",\"folder\":\"C:\\\\\"}}");

        var namedSettings = ForeignSaves.Named(roaming);
        var found = ForeignSaves.Candidates(new[]{apps},new[]{desk,Path.Combine(root,"Disk")},namedSettings);
        foreach (string folder in new[]{ games,named,aside,Path.Combine(moved,"data"),cut,json }) Need(found.Contains(folder,Files.Names),"not found: " + folder.Substring(root.Length));
        Need(!found.Contains(profile,Files.Names) && !found.Contains(legacy,Files.Names) && !namedSettings.Contains(legacy,Files.Names),"legacy Kelvaroq settings and folders are not read automatically");
        Need(ForeignSaves.Read(named,p.ActiveData).Name == "Coroq-data" && ForeignSaves.Read(profile,p.ActiveData).Name == KelvaroqImport.Tool && ForeignSaves.Read(games,p.ActiveData).Name == "runner","the folder said by a name the player knows");
        Need(found.Any(f => Files.Names.Equals(f,appData)),"an application folder's data folder (" + String.Join(", ",found) + ")");
        Need(found.Any(f => Files.Names.Equals(f,portableData)),"a portable copy's data folder on the desktop");
        Need(found.Any(f => Files.Names.Equals(Files.Full(f),Files.Full(pointed))),"the folder launcher.ini names");
        Need(!found.Any(f => f.IndexOf("nothing",StringComparison.OrdinalIgnoreCase) >= 0),"a data folder without saves");
        Need(!found.Any(f => f.IndexOf("deep",StringComparison.OrdinalIgnoreCase) >= 0),"four levels down is not looked at");
        Need(ForeignSaves.NameOf(portable) == "Portable runner v0.6.2","the name from BUILD.txt (" + ForeignSaves.NameOf(portable) + ")");
        Need(ForeignSaves.NameOf(appData.Substring(0,appData.Length - 5)) == "other-runner","the folder's name without BUILD.txt");

        Action<string,double> age = (folder,days) => { foreach (var file in Directory.GetFiles(folder,"*",SearchOption.AllDirectories)) File.SetLastWriteTimeUtc(file,DateTime.UtcNow.AddDays(days)); };
        age(Provider(p.data),-1);
        var ours = ForeignSaves.Ours(p,home,history);
        Need(ours.Any(o => Files.Names.Equals(o,Files.Full(p.data))),"our own data folder is ours");
        var source = ForeignSaves.Read(portableData,p.ActiveData);
        Need(source != null && source.Slots == 2 && source.Settings && source.Fresh == 2,"what the portable copy would bring (" + (source == null ? "none" : source.Slots + "/" + source.Fresh) + ")");
        Need(source.NewerHere == 0,"nothing newer here: our files are older");

        age(Provider(p.data),1);
        var plan = SaveFiles.Plan(new[]{portableData},true,p.ActiveData);
        try { Need(ForeignSaves.Weigh(plan,p.ActiveData).NewerHere == 2 && !plan.Further,"our two saves are newer than the ones that would replace them"); } finally { plan.Discard(); }
        var older = ForeignSaves.Read(portableData,p.ActiveData);
        Need(older != null && older.Fresh == 0 && older.NewerHere == 2 && !older.Offered,"a folder whose saves are all older offers nothing");
        string mySettings = Path.Combine(p.data,TitleId,"storage","settings","settings.xml");
        File.SetLastWriteTimeUtc(mySettings,DateTime.UtcNow.AddDays(1));
        plan = SaveFiles.Plan(new[]{portableData},true,p.ActiveData);
        try {
            int stays = ForeignSaves.KeepNewer(plan);
            Need(stays == 2 && plan.Slots.Count == 0 && plan.Storage.Count == 0,"the import never replaces a newer save or newer settings here (" + stays + ", " + plan.Count + ")");
        } finally { plan.Discard(); }

        age(Provider(p.data),-1);
        File.SetLastWriteTimeUtc(mySettings,DateTime.UtcNow.AddDays(-1));
        plan = SaveFiles.Plan(new[]{portableData},true,p.ActiveData);
        Need(ForeignSaves.KeepNewer(plan) == 0 && plan.Slots.Count == 2 && plan.Storage.Count == 1,"older saves and settings here are replaced");
        int before = Archives.History(history).Count;
        SaveFiles.Apply(plan,p.ActiveData,history,"test",p,() => false);
        plan.Discard();
        var history2 = Archives.History(history);
        Need(history2.Count == before + 1 && history2[0].Info.reason == "beforeImport","a backup of our saves before the import");
        string settings = Path.Combine(p.data,TitleId,"storage","settings","settings.xml");
        Need(File.ReadAllText(settings).Contains("fill=\"20\""),"the game's settings came with the saves");
        var after = ForeignSaves.Read(portableData,p.ActiveData);
        Need(after != null && after.Fresh == 0,"nothing more to bring once imported");
        Need(SaveFiles.List(p.ActiveData).Count(s => !s.Damaged) == 2,"two saves here after the import");
        Console.WriteLine("launcherTools foreignSaves: application, portable and named folders found, those of a disk and those old settings name too; ours, empty and too deep ones left out; plan, newer-here count, backup first, settings copied, nothing left to bring");
    }

    internal static void Sessions(string root) {
        string title = Path.Combine(root,"title");
        Need(SessionHistory.Read(title).Count == 0,"no file, no session");
        var start = new DateTime(2026,12,19,20,0,0,DateTimeKind.Utc);
        var g = GraphicsSettings.Defaults(); g.Upscaler = "dlss"; g.DlssMode = "quality"; g.FrameGeneration = "2x";
        for (int i = 0; i < SessionHistory.Kept + 5; i++)
            SessionHistory.Add(title,SessionHistory.Of(start.AddHours(i),TimeSpan.FromMinutes(30 + i),i % 7 == 3,i % 7 == 3 ? unchecked((int)0xC0000005) : 0,true,"series-x",g));
        var list = SessionHistory.Read(title);
        Need(list.Count == SessionHistory.Kept,"the newest " + SessionHistory.Kept + " kept (" + list.Count + ")");
        Need(list[0].Started.Value == start.AddHours(SessionHistory.Kept + 4) && list[0].seconds == (30 + SessionHistory.Kept + 4) * 60,"newest first, its length");
        Need(list.Any(s => s.Crashed && s.code == unchecked((int)0xC0000005)) && list.All(s => s.upscaler == "dlss" && s.mode == "quality" && s.fg == "2x"),"crashes and settings kept");
        File.WriteAllText(Path.Combine(title,SessionHistory.FileName),"[{\"started\":\"nope\",\"seconds\":1,\"end\":\"ended\"},{\"started\":\"2026-12-01T10:00:00Z\",\"seconds\":5,\"end\":\"exploded\"},"
            + "{\"started\":\"2026-12-02T10:00:00Z\",\"seconds\":60,\"end\":\"ended\",\"upscaler\":\"dl ss;x\"}]");
        list = SessionHistory.Read(title);
        Need(list.Count == 1 && list[0].upscaler == null,"unreadable entries dropped, odd values cleared");
        File.WriteAllText(Path.Combine(title,SessionHistory.FileName),"{ not json");
        Need(SessionHistory.Read(title).Count == 0,"a broken file reads as none");
        SessionHistory.Add(title,SessionHistory.Of(start,TimeSpan.FromMinutes(5),false,0,false,"series-s",null));
        Need(SessionHistory.Read(title).Count == 1,"a broken file is replaced by the next session");
        Console.WriteLine("launcherTools sessionHistory: newest first, " + SessionHistory.Kept + " kept, crashes and settings, bad entries and files refused");
    }

    internal static void Components(string root) {
        string engine = Path.Combine(root,"engine");
        Directory.CreateDirectory(Path.Combine(engine,"D3D12"));
        Directory.CreateDirectory(Path.Combine(engine,"fsr"));
        string system = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.System),"kernel32.dll");
        File.Copy(system,Path.Combine(engine,"D3D12","D3D12Core.dll"));
        File.Copy(system,Path.Combine(engine,"fsr","amd_fidelityfx_upscaler_dx12.dll"));
        string version = ComponentFiles.VersionOf(Path.Combine(engine,"D3D12","D3D12Core.dll"));
        Need(version != null && version.Split('.').Length >= 3 && version.IndexOf(' ') < 0,"a version from the version resource (" + version + ")");
        Need(ComponentFiles.VersionOf(Path.Combine(engine,"none.dll")) == null,"no file, no version");
        var found = ComponentFiles.Read(engine);
        Need(found.Any(f => f.Label == "DirectX 12 Agility SDK" && f.State == "present" && f.Version == version),"the Agility SDK and its version");
        Need(found.Any(f => f.Label == "FSR" && f.State == "present"),"FSR present");
        Need(found.Any(f => f.Label == "DLSS Super Resolution" && f.State == "missing"),"DLSS missing is said");
        Need(!found.Any(f => f.Label == "XeSS"),"an optional part absent is left out");
        var assembly = System.Reflection.Assembly.GetExecutingAssembly();
        foreach (string code in Locale.Codes) {
            var taken = new HashSet<string>(StringComparer.Ordinal);
            foreach (string family in new[]{"","ux-","agents-"}) {
                var stream = assembly.GetManifestResourceStream(family + code + ".json");
                if (stream == null) continue;
                using (var r = new StreamReader(stream)) foreach (var key in Files.Json.Deserialize<Dictionary<string,string>>(r.ReadToEnd()).Keys) taken.Add(key);
            }
            using (var r = new StreamReader(assembly.GetManifestResourceStream("tools-" + code + ".json")))
                foreach (var key in Files.Json.Deserialize<Dictionary<string,string>>(r.ReadToEnd()).Keys)
                    Need(!taken.Contains(key),code + ": the tools key " + key + " is already an earlier table's (its text would be the other one)");
        }
        Console.WriteLine("launcherTools components: versions from the version resource, present, missing and optional parts; every tools key its own in " + Locale.Codes.Length + " languages");
    }

    internal static void Screenshots(string root) {
        string folder = Path.Combine(root,"shots");
        Directory.CreateDirectory(folder);
        var png = new byte[200]; new byte[]{0x89,0x50,0x4E,0x47}.CopyTo(png,0);
        for (int i = 0; i < 3; i++) {
            string file = Path.Combine(folder,"Coroq 2026-12-1" + i + " 10.00.00.png");
            File.WriteAllBytes(file,png); File.SetLastWriteTimeUtc(file,new DateTime(2026,12,10 + i,10,0,0,DateTimeKind.Utc));
        }
        File.WriteAllBytes(Path.Combine(folder,"tiny.png"),new byte[8]);
        File.WriteAllText(Path.Combine(folder,"notes.txt"),"not a picture");
        var list = Shell.Screenshots(folder);
        Need(list.Count == 3 && list[0].Time > list[1].Time && list[1].Time > list[2].Time,"PNGs only, newest first, empty ones left out");
        const FileAttributes link = FileAttributes.Archive | FileAttributes.ReparsePoint;
        Need(Shell.Pictured(list[0].Path,link,list[0].Size) && !Shell.Pictured(list[0].Path,link,8),"a picture that OneDrive took, which Windows lists as a link");
        FolderPath.CloudProbe = path => false;
        try { Need(!Shell.Pictured(list[0].Path,link,list[0].Size),"a true link stays out"); } finally { FolderPath.CloudProbe = null; }
        Need(Shell.Screenshots(Path.Combine(root,"missing")).Count == 0,"no folder, no screenshot");
        string home = Path.Combine(root,"home"), kept = Directory.CreateDirectory(Shell.KeptScreenshots(home)).FullName, asked = Environment.GetEnvironmentVariable("COROQ_SCREENSHOTS");
        Environment.SetEnvironmentVariable("COROQ_SCREENSHOTS",folder);
        try {
            Need(Shell.Screenshots(folder,kept).Count == 3 && Shell.LastScreenshots(home) == folder,"none kept beside the logs: the pictures folder");
            string late = Path.Combine(kept,"Coroq 2026-12-11 22.00.00.png");
            File.WriteAllBytes(late,png); File.SetLastWriteTimeUtc(late,new DateTime(2026,12,11,22,0,0,DateTimeKind.Utc));
            var both = Shell.Screenshots(folder,kept);
            Need(both.Count == 4 && both[1].Path == late && Shell.LastScreenshots(home) == folder,"the ones kept beside the logs take their place among the others");
            File.SetLastWriteTimeUtc(late,new DateTime(2026,12,13,0,0,0,DateTimeKind.Utc));
            Need(Shell.LastScreenshots(home) == kept && Shell.Screenshots(kept,kept).Count == 1,"the folder opened is the one of the last picture");
        } finally { Environment.SetEnvironmentVariable("COROQ_SCREENSHOTS",asked); }
        Console.WriteLine("launcherTools screenshots: PNGs of the folder, newest first");
    }
}

internal sealed partial class Shell {
    internal static void LauncherToolsWindowChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("launcherToolsUi: " + what); };
        var shell = new Shell(home,new Preferences { onboarded = true, language = "en" },true);
        try {
            shell.view = new Size(1280,800);
            shell.demoForeign = true;
            shell.current = shell.prefs.library[0]; shell.page = "details"; shell.detailsTab = "saves"; shell.Draw();
            shell.root.Measure(shell.view); shell.root.Arrange(new Rect(shell.view)); shell.root.UpdateLayout();
            var texts = Below<TextBlock>(shell.stage).Select(t => t.Text).ToList();
            Func<List<string>,bool> offered = said => said.Any(t => t != null && t.StartsWith(Tied(shell.T("foreignFound","Portable 0.6.2","")),StringComparison.Ordinal));
            need(offered(texts) && texts.Contains(shell.T("screenshots")),"the Saves tab offers the import and holds the screenshots");
            shell.OpenPerformance(shell.current,"sessions"); shell.root.Measure(shell.view); shell.root.Arrange(new Rect(shell.view)); shell.root.UpdateLayout();
            texts = Below<TextBlock>(shell.stage).Select(t => t.Text).ToList();
            need(texts.Contains(shell.T("perfStarted")) && texts.Any(t => t != null && t.StartsWith(shell.T("pastStopped","0xC0000005"),StringComparison.Ordinal)),"the Performance tab's sessions");
            shell.detailsTab = "overview"; shell.RenderPage(false); shell.root.UpdateLayout();
            texts = Below<TextBlock>(shell.stage).Select(t => t.Text).ToList();
            need(offered(texts),"the Overview offers the import while no save is here");
            Below<Button>(shell.stage).First(b => NameOf(b) == shell.T("close")).RaiseEvent(new RoutedEventArgs(Button.ClickEvent)); shell.root.UpdateLayout();
            need(shell.ForeignStrip() == null && Files.Json.Deserialize<Preferences>(shell.prefs.Snapshot()).foreignClosed.Count == 1,"closed, the offer stays away, at the next start too");
            shell.prefs.foreignClosed = null;
            need(shell.Within("Nov 23, 19:00") == "Nov 23, 19:00" && shell.Within(shell.T("dateToday","19:00")) == "today,\u00A019:00","inside a sentence, a month keeps its capital");
            shell.demoForeign = false; shell.RenderPage(false); shell.root.UpdateLayout();
            texts = Below<TextBlock>(shell.stage).Select(t => t.Text).ToList();
            need(!offered(texts) && shell.ForeignStrip() == null,"nothing to offer: no notice");
            shell.page = "settings"; shell.section = "about"; shell.Draw(); shell.root.Measure(shell.view); shell.root.Arrange(new Rect(shell.view)); shell.root.UpdateLayout();
            texts = Below<TextBlock>(shell.stage).Select(t => t.Text).ToList();
            need(texts.Contains(shell.T("components")) && texts.Contains("DLSS Super Resolution"),"Settings > About's components");
        } finally { shell.Close(); }
        Console.WriteLine("launcherToolsUi: Saves tab (other programs, screenshots), Performance tab (sessions), Overview import notice, About's components");
    }
}
}
