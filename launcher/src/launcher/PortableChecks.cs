// Copyright (C) 2026 the Indica contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

namespace Coroq {
internal static class PortableChecks {
    const string Id = "0123456789ab", Settings = @"Roaming\Indica\settings";
    static readonly string[] Passing = {Settings,@"Roaming\Indica\session.lock",@"Roaming\Indica\" + Product.SteamRequest,@"Roaming\Indica\" + EarlyCode.Folder,@"Local\Indica\cache\" + CacheKeeper.OldFolder};
    internal static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("portable: " + what); }
    static bool Same(string a,string b) { return a != null && Files.Names.Equals(a,b); }
    static Exception Thrown(Action act) { try { act(); return null; } catch (Exception e) { return e; } }
    static string Reason(Exception e) { var p = e as Problem; return p == null || p.Folder == null ? null : p.Folder.Reason; }
    static string Put(string file,string text = "x") {
        Directory.CreateDirectory(Path.GetDirectoryName(file));
        File.WriteAllText(file,text);
        return file;
    }
    static Dictionary<string,string> Tree(string folder) {
        return Directory.EnumerateFileSystemEntries(folder,"*",SearchOption.AllDirectories)
            .ToDictionary(path => path.Substring(folder.Length + 1),path => File.Exists(path) ? Updater.HashFile(path) : "folder",Files.Names);
    }
    static string Differences(Dictionary<string,string> a,Dictionary<string,string> b) {
        return String.Join(", ",a.Keys.Union(b.Keys,Files.Names).Where(name => !a.ContainsKey(name) || !b.ContainsKey(name) || a[name] != b[name]));
    }

    internal sealed class Apart : IDisposable {
        static readonly string[] Names = {"COROQ_PROFILE_DIR",PortableMode.Switch,"COROQ_SCREENSHOTS","COROQ_CACHE_DIR","COROQ_DATA_DIR","COROQ_MODS_DIR","TMP","TEMP"};
        readonly string[] before = Names.Select(name => Environment.GetEnvironmentVariable(name)).ToArray();
        internal Apart(string temporary) {
            foreach (string name in Names) Environment.SetEnvironmentVariable(name,name == "TMP" || name == "TEMP" ? Directory.CreateDirectory(temporary).FullName : null);
        }
        public void Dispose() {
            for (int i = 0; i < Names.Length; i++) Environment.SetEnvironmentVariable(Names[i],before[i]);
            PortableMode.Look(Product.Base);
        }
    }
    internal sealed class Scene {
        internal readonly string Pc, Install, Elsewhere, Home, Local, Game;
        internal readonly Preferences Prefs;
        internal Scene(string root) {
            Pc = Path.Combine(root,"pc");
            Install = Directory.CreateDirectory(Path.Combine(root,"install")).FullName;
            Elsewhere = Directory.CreateDirectory(Path.Combine(root,"elsewhere")).FullName;
            Home = Path.Combine(Pc,"Roaming","Indica"); Local = Path.Combine(Pc,"Local","Indica");
            Game = Put(Path.Combine(Elsewhere,"game","title.exe"),"a stand-in, not a title");
            Environment.SetEnvironmentVariable("COROQ_PROFILE_DIR",Pc);
            PortableMode.Look(Install);
            Put(Path.Combine(Home,"graphics.json"),"{}");
            foreach (string name in new[]{ "launcher.log","session.lock",Product.SteamRequest,EarlyCode.Folder + @"\notes.txt",@"benchmarks\20260101-000000\presents.csv",@"snapshots\one.zip" }) Put(Path.Combine(Home,name));
            foreach (string name in new[]{ @"cache\cache-key.txt",@"cache\series-x\pipelines\a.bin",@"cache\" + CacheKeeper.OldFolder + @"\20260101-000000\x.bin",@"mods\mine.asi",@"mods\pack\readme.txt",
                @"profiles\" + Id + @"\data\7952987A\saves\slot",@"profiles\removed\two.zip" }) Put(Path.Combine(Local,name),name);
            LauncherToolsChecks.Emulator(Path.Combine(Local,"data"),10);
            Directory.CreateDirectory(Path.Combine(Local,"data","empty"));
            Prefs = new Preferences { onboarded = true, language = "fr", saveCopy = Path.Combine(Elsewhere,"copies"), dataBefore = Path.Combine(Elsewhere,"before"), profile = Id,
                scriptHooks = new List<string>{ Path.Combine(Local,"mods","mine.asi"),Path.Combine(Elsewhere,"other.dll") } };
            Prefs.profiles.Add(new PlayerProfile { id = Id, name = "Second", kind = PlayerProfiles.Player, folder = Path.Combine(Local,"profiles",Id) });
            Prefs.library.Add(new GameEntry { path = Game, title = "Stand-in", scriptHooks = new List<string>{ Path.Combine(Local,"mods","mine.asi") } });
            Prefs.Write(Home);
        }
        internal string In(string name) { return Path.Combine(Install,PortableMode.FolderName,name); }
        internal string Part { get { return Path.Combine(Install,PortableMode.PartName); } }
        internal void Enter(Func<string,long> free = null,Action<int> progress = null) {
            using (new FileStream(Path.Combine(Home,"session.lock"),FileMode.Open,FileAccess.ReadWrite,FileShare.None)) {
                var parts = PortableMode.Copy(Prefs,Home,free ?? (folder => -1),progress ?? (percent => {}));
                Need(!Directory.Exists(PortableMode.Folder) && Directory.Exists(Part),"the folder there before it is whole");
                PortableMode.Finish(parts,Prefs.Snapshot());
            }
            PortableMode.Look(Install);
            Need(PortableMode.On && Same(PortableMode.Root,Path.Combine(Install,PortableMode.FolderName)) && !Directory.Exists(Part),"not on once the files are copied");
        }
    }

    internal static void Run(string root) {
        using (new Apart(Path.Combine(root,"temp"))) {
            var wrong = new List<string>();
            foreach (Action<string> part in new Action<string>[]{ Switched,Meanwhile,Refused,Rules,Locks,Started,Shell.PortableRowChecks }) {
                try { part(Path.Combine(root,part.Method.Name)); }
                catch (InvalidOperationException e) { wrong.Add(e.Message); }
            }
            if (wrong.Count > 0) throw new InvalidOperationException(String.Join("; ",wrong));
        }
        Console.WriteLine("portable: off, nothing changes; on, every file copied beside the program, the PC's own untouched, the paths of the settings followed, even once the folder is moved; "
            + "files that change meanwhile, no room, a held save, a protected folder; the game's folders, one launcher at a time, the way back, its saves offered, the row and its questions in nine languages");
    }

    static Preferences Loaded(Scene s,string install,string when) {
        string local = Path.Combine(install,PortableMode.FolderName,"Local","Indica"), hook = Path.Combine(local,"mods","mine.asi");
        var p = Preferences.Load(App.RoamingHome);
        Need(Same(p.cache,Path.Combine(local,"cache")) && Same(p.data,Path.Combine(local,"data")) && p.ProfileIssue == null && p.DeferredProfiles.Count == 0 && p.profile == Id && p.profiles.Count == 1
            && Same(p.profiles[0].folder,Path.Combine(local,"profiles",Id)) && File.Exists(Path.Combine(p.ActiveData,"7952987A","saves","slot")) && p.scriptHooks.SequenceEqual(new[]{ hook,s.Prefs.scriptHooks[1] },Files.Names)
            && p.library.Count == 1 && p.library[0].path == s.Game && Same(p.library[0].scriptHooks.Single(),hook) && Same(p.saveCopy,s.Prefs.saveCopy) && p.dataBefore == null && p.language == "fr" && p.onboarded,
            when + ": the settings: " + p.Snapshot());
        return p;
    }
    static ProcessStartInfo Command(Scene s,Preferences p) {
        var start = new ProcessStartInfo();
        Product.Configure(start,new Installation { Image = s.Game, Root = Path.GetDirectoryName(s.Game) },p,new Locale("en"),true);
        return start;
    }
    static void Switched(string root) {
        var s = new Scene(root);
        Need(!PortableMode.On && PortableMode.Root == null && Same(App.RoamingHome,s.Home) && Same(Product.Local,Path.Combine(s.Pc,"Local")) && !Files.Within(Shell.ScreenshotsFolder(),s.Install)
            && !App.LockFolders.Contains(s.Home,Files.Names) && PortableMode.Saves().Count == 0 && PortableMode.Knows("1.0.0"),"without the folder, not the folders of the PC");
        var plain = Command(s,s.Prefs).EnvironmentVariables;
        Need(!plain.ContainsKey("COROQ_MODS_DIR") && !plain.ContainsKey("COROQ_SCREENSHOTS") && Same(plain["COROQ_LOG_DIR"],s.Home),"without the folder, the game told of other folders");
        Put(Path.Combine(s.Part,"left.bin"));
        PortableMode.Sweep();
        Need(!Directory.Exists(s.Part),"a copy cut short still there at the next start");

        var before = Tree(s.Pc);
        var said = new List<int>();
        s.Enter(null,said.Add);
        Need(Differences(before,Tree(s.Pc)) == "","the PC's own files changed: " + Differences(before,Tree(s.Pc)));
        Need(said.Count > 1 && said.Last() == 100 && said.SequenceEqual(said.Distinct().OrderBy(n => n)),"the progress: " + String.Join(" ",said));
        var expected = before.Where(pair => !Passing.Any(name => Files.Within(pair.Key,name))).ToDictionary(pair => pair.Key,pair => pair.Value,Files.Names);
        var got = Tree(PortableMode.Root);
        Need(got.Remove(Settings) && Differences(expected,got) == "","the files beside the program: " + Differences(expected,got));
        Need(Same(App.RoamingHome,s.In(@"Roaming\Indica")) && Same(LogFiles.Folder,App.RoamingHome) && Same(App.LockFolders[0],App.RoamingHome) && Same(Mods.Folders()[0],s.In(@"Local\Indica\mods"))
            && Same(Shell.ScreenshotsFolder(),s.In("Screenshots")),"the folders once it is on");
        var p = Loaded(s,s.Install,"once it is on");
        var start = Command(s,p).EnvironmentVariables;
        foreach (var pair in new Dictionary<string,string> { {"COROQ_LOG_DIR",App.RoamingHome}, {"COROQ_CACHE_DIR",s.In(@"Local\Indica\cache\series-x")}, {"COROQ_DATA_DIR",p.ActiveData}, {"COROQ_MODS_DIR",Mods.Folders()[0]},
            {"COROQ_SCREENSHOTS",s.In("Screenshots")}, {"APPDATA",Product.PcRoaming}, {"LOCALAPPDATA",Product.PcLocal} }) Need(Same(start[pair.Key],pair.Value),"the game's " + pair.Key + ": " + start[pair.Key]);

        Environment.SetEnvironmentVariable(PortableMode.Switch,"0"); PortableMode.Look(s.Install);
        Need(!PortableMode.On && Same(App.RoamingHome,s.Home) && PortableMode.Saves().SequenceEqual(new[]{ s.In(@"Local\Indica\data") },Files.Names),PortableMode.Switch + "=0: " + App.RoamingHome);
        Environment.SetEnvironmentVariable(PortableMode.Switch,null);

        string moved = Path.Combine(root,"moved");
        Directory.Move(s.Install,moved); PortableMode.Look(moved);
        Loaded(s,moved,"the folder moved").Write(App.RoamingHome);
        Need(!File.ReadAllText(Path.Combine(App.RoamingHome,"settings")).Contains(@"\\install\\"),"the folder moved: its old place still in the settings");
        Directory.Move(moved,s.Install); PortableMode.Look(s.Install);
        Loaded(s,s.Install,"the folder moved back");

        using (new FileStream(s.In(@"Local\Indica\mods\mine.asi"),FileMode.Open,FileAccess.Read,FileShare.ReadWrite)) {
            var why = PortableMode.Leave();
            Need(why != null && PortableMode.On && Directory.Exists(PortableMode.Root) && Same(Path.GetFileName(PortableMode.Aside()),PortableMode.OffName),"left while another program reads a file: " + why);
        }
        foreach (string name in new[]{ PortableMode.OffName,PortableMode.OffName + "-2" }) {
            Need(PortableMode.On && Same(Path.GetFileName(PortableMode.Aside()),name) && PortableMode.Leave() == null && !PortableMode.On && Same(App.RoamingHome,s.Home) && !Directory.Exists(PortableMode.Folder)
                && Directory.Exists(Path.Combine(s.Install,name,@"Local\Indica\data")) && PortableMode.Leave() == null,"left: " + name);
            s.Enter();
        }
        PortableMode.Leave();
        Need(Differences(before,Tree(s.Pc)) == "","the PC's own files changed on the way back: " + Differences(before,Tree(s.Pc)));
        var kept = PortableMode.Saves();
        Need(kept.Count == 3 && kept.All(ForeignSaves.Looks),"the saves of the folders set aside: " + String.Join(", ",kept));
        var here = Preferences.Load(App.RoamingHome); here.profile = null;
        Func<List<ForeignSource>> offered = () => ForeignSaves.Again(ForeignSaves.Ours(here,s.Home,Path.Combine(s.Home,"snapshots")),here.ActiveData,kept).Where(source => source.Offered).ToList();
        Need(offered().Count == 0,"the same saves offered");
        LauncherToolsChecks.Emulator(kept[1],90);
        foreach (string file in Directory.GetFiles(kept[1],"*",SearchOption.AllDirectories)) File.SetLastWriteTimeUtc(file,DateTime.UtcNow.AddDays(1));
        Need(offered().Count == 1 && Same(offered()[0].Data,kept[1]) && offered()[0].Fresh == 2,"newer saves of a folder set aside not offered");
    }

    static void Meanwhile(string root) {
        var s = new Scene(root);
        string late = Path.Combine(s.Local,"data","late"), first = Put(Path.Combine(s.Local,"mods","first.txt")), last = Put(Path.Combine(s.Local,"mods","last.txt")), log = Path.Combine(s.Home,"launcher.log");
        s.Enter(folder => { Put(late,"late"); File.Delete(first); File.AppendAllText(log," and more"); return Int64.MaxValue; },percent => { if (percent == 100) File.Delete(last); });
        Need(File.ReadAllText(s.In(@"Local\Indica\data\late")) == "late" && File.ReadAllText(s.In(@"Roaming\Indica\launcher.log")) == "x and more" && !File.Exists(s.In(@"Local\Indica\mods\first.txt"))
            && !File.Exists(s.In(@"Local\Indica\mods\last.txt")),"files that changed during the copy");
        PortableMode.Leave();
        Exception never = null;
        for (int i = 0; i < 20 && never == null; i++) never = Changing(late,() => Thrown(() => PortableMode.Copy(s.Prefs,s.Home,folder => -1,percent => {})));
        Need(never is Problem && never.Message == "sourceChanged" && !Directory.Exists(s.Part) && !Directory.Exists(PortableMode.Folder),"a file that never stops changing: " + never);
    }
    static Exception Changing(string file,Func<Exception> during) {
        bool over = false;
        var changes = new Thread(() => {
            for (int n = 0; !Volatile.Read(ref over); n++) {
                try { File.SetLastWriteTimeUtc(file,new DateTime(2026,1,1,0,0,0,DateTimeKind.Utc).AddSeconds(n)); } catch (IOException) {} catch (UnauthorizedAccessException) {}
                Thread.SpinWait(5000);
            }
        });
        changes.Start();
        try { return during(); } finally { Volatile.Write(ref over,true); changes.Join(); }
    }

    static void Refused(string root) {
        var s = new Scene(root);
        var before = Tree(s.Pc);
        string save = Directory.EnumerateFiles(Path.Combine(s.Local,"data"),"*",SearchOption.AllDirectories).First();
        Action<string> nothing = when => Need(!Directory.Exists(PortableMode.Folder) && !Directory.Exists(s.Part) && Differences(before,Tree(s.Pc)) == "",when + ": something left, or the PC's files changed");
        Action copy = () => PortableMode.Copy(s.Prefs,s.Home,folder => -1,percent => {});
        var refusals = new List<Exception>();
        var full = Thrown(() => PortableMode.Copy(s.Prefs,s.Home,folder => 1000,percent => {})) as Problem;
        Need(full != null && full.Message == "moveNoRoom" && full.Args.Length == 3,"no room: " + full); nothing("no room"); refusals.Add(full);
        var largest = Relocation.Largest;
        Relocation.Largest = folder => Same(folder,s.Install) ? 100 : 0;
        Action room = () => Relocation.Room(Path.Combine(s.Local,"data"),Path.Combine(s.Install,"saves"),folder => -1);
        Exception heavy, moved;
        try { heavy = Thrown(copy); moved = Thrown(room); } finally { Relocation.Largest = largest; }
        Need(new[]{ heavy,moved }.All(e => e is Problem && e.Message == "driveFat32") && Thrown(room) == null,"a file too large for the drive: " + heavy + ", " + moved);
        nothing("a file too large for the drive"); refusals.Add(heavy);
        Exception held;
        using (new FileStream(save,FileMode.Open,FileAccess.Read,FileShare.None)) held = Thrown(copy);
        Need(held != null && Files.Busy(held),"a save another program holds: " + held); nothing("a save another program holds"); refusals.Add(held);
        Put(PortableMode.Folder);
        var taken = Thrown(PortableMode.Check);
        Need(Reason(taken) == "folderFile" && Reason(Thrown(copy)) == "folderFile" && !PortableMode.On,"a file in the way: " + Reason(taken)); refusals.Add(taken);
        File.Delete(PortableMode.Folder); nothing("a file in the way");
        string deep = Path.Combine(s.Local,"data"), name = Path.Combine(deep,new string('n',240 - deep.Length - 1));
        Put(name);
        var far = Thrown(copy);
        Need(Reason(far) == "folderLength","a name too long once beside the program: " + far); refusals.Add(far);
        File.Delete(name); nothing("a name too long");
        string data = s.Prefs.data;
        s.Prefs.data = "QRSTUVWXYZ".First(letter => !Directory.Exists(letter + @":\")) + @":\Saves";
        var unplugged = Thrown(copy);
        s.Prefs.data = data;
        Need(Reason(unplugged) == FolderPath.Away,"saves on a drive that is not there: " + unplugged); nothing("saves on a drive that is not there"); refusals.Add(unplugged);
        PortableMode.Look(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),"Indica"));
        var kept = Thrown(PortableMode.Check);
        Need(PortableMode.Reserved && !PortableMode.On && Reason(kept) == "storageProgram","in Program Files: " + kept); refusals.Add(kept);
        PortableMode.Look(s.Install);
        Need(!PortableMode.Reserved && Thrown(PortableMode.Check) == null,"a folder of the player refused");
        foreach (string code in Locale.Codes) {
            var words = new Locale(code);
            foreach (var e in refusals) {
                string text = words.Error(e), role = Reason(e) == null ? null : ((Problem)e).Folder.Role;
                Need(text.Length > 20 && (role == null || text.Contains(words.T(role)) && role == (e == unplugged ? "data" : "portable")),code + ": the words of a refusal: " + text);
            }
        }
    }

    static void Rules(string root) {
        var s = new Scene(root);
        string cache = s.In(@"Local\Indica\cache"), native = Path.Combine(s.Install,"native");
        Need(!PortableMode.Holds(cache) && PortableMode.Overlaps(cache) && PortableMode.Overlaps(native) && Thrown(() => PortableMode.Separate(cache)) != null,"off, a folder inside Indica's accepted");
        Put(Path.Combine(PortableMode.Folder,"Indica.exe")); PortableMode.Look(s.Install);
        Need(!PortableMode.On && Reason(Thrown(PortableMode.Check)) == "destinationExists","a folder of the same name with something else in it, taken for the player's files");
        Directory.Delete(PortableMode.Folder,true);
        Directory.CreateDirectory(PortableMode.Folder); PortableMode.Look(s.Install);
        Need(PortableMode.On && PortableMode.Holds(cache) && PortableMode.Holds(cache.ToUpperInvariant()) && !PortableMode.Overlaps(cache) && Thrown(() => PortableMode.Separate(cache)) == null,"on, its own folders refused");
        foreach (string path in new[]{ PortableMode.Root,s.Install,native,PortableMode.Root + @"-off\Local\Indica\cache" }) Need(!PortableMode.Holds(path) && PortableMode.Overlaps(path) && Thrown(() => PortableMode.Separate(path)) != null,"on, accepted: " + path);
        foreach (var pair in new Dictionary<string,bool> { {"0.3.1-test.40",false}, {"0.4.0-alpha.0",false}, {PortableMode.Since,true}, {"0.4.0-rc.1",true}, {"0.4.0",true}, {"2.0.0",true}, {"unknown",false} })
            Need(PortableMode.Knows(pair.Key) == pair.Value,"a kept version: " + pair.Key);

        var fresh = Preferences.Load(App.RoamingHome);
        Need(!fresh.onboarded && Same(fresh.cache,cache) && Same(fresh.data,s.In(@"Local\Indica\data")) && fresh.library.Count == 0,"an empty folder: not a first start: " + fresh.Snapshot());
        fresh.Write(App.RoamingHome);
        fresh.cache = native;
        Need(Thrown(() => fresh.Validate(App.RoamingHome)) is Problem,"the shaders among the program's files");

        string now = PortableMode.Root, mine = Directory.CreateDirectory(Path.Combine(s.Elsewhere,"AppData","Local","Indica","data")).FullName;
        char away = "QRSTUVWXYZ".First(letter => !Directory.Exists(letter + @":\"));
        string far = away + @":\Carried\Indica", other = away + @":\Users\Player\AppData";
        var paths = new Dictionary<string,string> { {far + @"\portable\Local\Indica\cache",cache}, {far + @"\PORTABLE\Roaming\Indica\snapshots",s.In(@"Roaming\Indica\snapshots")}, {other + @"\Local\Indica\data",s.In(@"Local\Indica\data")},
            {other + @"\Local\Indica\profiles\" + Id,s.In(@"Local\Indica\profiles\" + Id)}, {other + @"\Roaming\Indica",s.In(@"Roaming\Indica")} };
        foreach (string same in new[]{ cache,mine,far + @"\cache",far + @"\portable\Local\Indicas\cache",other + @"\Local\Indica\updates",other + @"\Local\Indica-saves\data",other + @"\Local\Indica\cached" }) paths.Add(same,same);
        foreach (var pair in paths) Need(Same(PortableMode.Followed(pair.Key,now),pair.Value),pair.Key + " followed to " + PortableMode.Followed(pair.Key,now));
        Need(PortableMode.Followed(null,now) == null && PortableMode.Followed("",now) == "","no path followed");

        string gone = away + @":\Games\gone.exe";
        var carried = new Preferences { cache = far + @"\portable\Local\Indica\cache" };
        carried.library.Add(new GameEntry { path = away + s.Game.Substring(1) }); carried.library.Add(new GameEntry { path = gone });
        PortableMode.Follow(carried);
        Need(Same(carried.cache,cache) && Same(carried.library[0].path,s.Game) && carried.library[1].path == gone,"another drive letter: " + carried.library[0].path + ", " + carried.library[1].path);
        carried = new Preferences { cache = cache, data = mine };
        carried.library.Add(new GameEntry { path = away + s.Game.Substring(1) });
        PortableMode.Follow(carried);
        Need(Same(carried.data,mine) && !Same(carried.library[0].path,s.Game),"a folder the player chose, or a game on a drive that is away, changed: " + carried.data + ", " + carried.library[0].path);
    }

    static void Locks(string root) {
        var s = new Scene(root);
        s.Enter();
        string seen = Path.Combine(Path.GetTempPath(),"Indica");
        Need(Files.Within(seen,Environment.GetEnvironmentVariable("TMP")),"the temporary folder is not the test's: " + seen);
        var folders = new[]{ App.RoamingHome,seen };
        using (var session = App.Lock(folders[0],folders)) {
            Need(session != null && folders.All(ProfileFile.Held),"a portable launcher that other copies cannot see");
            Need(App.Lock(folders[0],folders) == null,"two portable launchers of the same folder");
        }
        Need(!folders.Any(ProfileFile.Held),"still held once closed");
        using (new FileStream(Path.Combine(seen,"session.lock"),FileMode.Open,FileAccess.ReadWrite,FileShare.None))
            Need(App.Lock(folders[0],folders) == null && !ProfileFile.Held(folders[0]),"started beside another copy of Indica");
        using (var again = App.Lock(folders[0],folders)) Need(again != null,"refused once the other copy is closed");
        PortableMode.Leave();
        using (var plain = App.Lock(s.Home,new[]{ s.Home,seen })) Need(plain != null && ProfileFile.Held(s.Home) && !ProfileFile.Held(seen),"without the folder, another lock than before");
    }

    static void Started(string root) {
        var s = new Scene(root);
        s.Enter();
        var p = Preferences.Load(App.RoamingHome); p.library[0].title = "Carried"; p.Write(App.RoamingHome);
        string program = Path.Combine(s.Install,"Indica.exe");
        using (var me = Process.GetCurrentProcess()) File.Copy(me.MainModule.FileName,program);
        Func<string,string> games = asked => {
            var start = new ProcessStartInfo(program,"--cli list --json") { UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, WorkingDirectory = s.Elsewhere };
            start.EnvironmentVariables["COROQ_PROFILE_DIR"] = s.Pc; start.EnvironmentVariables["COROQ_TEST_HEADLESS"] = "1"; start.EnvironmentVariables["COROQ_FOREIGN_SAVES"] = "0";
            if (asked != null) start.EnvironmentVariables[PortableMode.Switch] = asked;
            using (var run = Process.Start(start)) {
                string said = run.StandardOutput.ReadToEnd();
                Need(run.WaitForExit(60000) && run.ExitCode == 0,"the command line: exit " + (run.HasExited ? run.ExitCode.ToString(CultureInfo.InvariantCulture) : "none") + "\n" + said);
                return said;
            }
        };
        string on = games(null), off = games("0");
        Need(on.Contains("Carried") && !on.Contains("Stand-in"),"the program beside the folder reads other settings: " + on);
        Need(off.Contains("Stand-in") && !off.Contains("Carried"),PortableMode.Switch + "=0: the program reads other settings: " + off);
    }
}

internal sealed partial class Shell {
    internal static void PortableRowChecks(string root) {
        Action<bool,string> need = PortableChecks.Need;
        UiContext();
        bool still = Motion.Still, running = false;
        var starts = new List<ProcessStartInfo>();
        var s = new PortableChecks.Scene(root);
        string id = Process.GetCurrentProcess().Id.ToString(CultureInfo.InvariantCulture);
        Func<string,Shell> open = code => {
            var p = Preferences.Load(App.RoamingHome); p.language = code;
            var shell = new Shell(App.RoamingHome,p,false) { page = "settings", section = "storage" };
            shell.RenderPage(false);
            need(shell.lastPageFailure == null,code + ": the page: " + shell.lastPageFailure);
            return shell;
        };
        Func<Shell,string,Button> button = (shell,key) => LogicalAll<Button>(shell.stage).SingleOrDefault(b => LogicalTexts(b).Contains(shell.T(key)) || (b.Content as string) == shell.T(key));
        Action<Shell,string> press = (shell,key) => button(shell,key).RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
        Action<string,string,object> row = (key,note,place) => {
            foreach (string code in Locale.Codes) {
                var shell = open(code);
                var texts = LogicalTexts(shell.stage).ToList();
                need(texts.Contains(shell.T("portable")) && texts.Contains(Tied(place == null ? shell.T(note) : shell.T(note,place))),code + ": the row: " + String.Join(" | ",texts));
                need(new[]{ "portableOn","portableOff" }.All(other => (button(shell,other) != null) == (other == key)),code + ": the row's button is not " + (key ?? "absent"));
            }
        };
        try {
            Motion.Still = true;
            EngineRunningProbe = () => running; EnginePidsProbe = () => running ? new[]{ 4242 } : new int[0]; RestartProbe = starts.Add;
            row("portableOn","portableHint",null);
            var here = open("en");
            press(here,"portableOn");
            need(LogicalTexts(here.overlay).Contains(here.T("portableAsk",Product.Shown(PortableMode.Folder))) && !Directory.Exists(PortableMode.Folder),"nothing asked first: " + String.Join(" | ",LogicalTexts(here.overlay)));
            running = true; Press(here,here.T("portableCopy"));
            need(!here.working && starts.Count == 0 && !Directory.Exists(PortableMode.Folder) && Said(here).Contains(here.T("storageBusy")),"copied while a game runs: " + String.Join(" | ",Said(here)));
            running = false; press(here,"portableOn"); Press(here,here.T("portableCopy"));
            PumpUntil(() => !here.working,60000,"the copy");
            need(starts.Count == 1 && starts[0].Arguments == "--after-agent settings:storage " + id && Path.GetFileName(starts[0].FileName) == ProductNames.Desktop && Directory.Exists(PortableMode.Folder) && !Directory.Exists(s.Part),
                "the copy, then the new start: " + String.Join(" | ",starts.Select(x => x.FileName + " " + x.Arguments).Concat(Said(here))));

            PortableMode.Look(s.Install);
            row("portableOff","portableHere",Product.Shown(PortableMode.Root));
            var beside = open("en");
            press(beside,"portableOff");
            need(LogicalTexts(beside.overlay).Contains(beside.T("portableOffAsk",PortableMode.OffName,beside.T("gameTabSaves"))) && starts.Count == 1,"nothing asked before leaving: " + String.Join(" | ",LogicalTexts(beside.overlay)));
            running = true; Press(beside,beside.T("portableOff").TrimEnd('\u2026'));
            need(starts.Count == 1 && Said(beside).Contains(beside.T("storageBusy")),"left while a game runs");
            running = false; press(beside,"portableOff"); Press(beside,beside.T("portableOff").TrimEnd('\u2026'));
            need(starts.Count == 2 && starts[1].Arguments == PortableMode.LeaveArgument + " " + id && PortableMode.On,"the new start without it: " + String.Join(" | ",starts.Select(x => x.Arguments)));
            var why = new IOException("a file in use");
            beside.StillPortable(why);
            need(Said(beside).Any(text => text.Contains("a file in use")),"the reason it stays on: " + String.Join(" | ",Said(beside)));

            Environment.SetEnvironmentVariable(PortableMode.Switch,"0"); PortableMode.Look(s.Install);
            need(!LogicalTexts(open("en").stage).Contains(new Locale("en").T("portable")),PortableMode.Switch + "=0: the row is still there");
            Environment.SetEnvironmentVariable(PortableMode.Switch,null);
            PortableMode.Look(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),"Indica"));
            row(null,"portableNotHere",null);
            PortableMode.Look(s.Install);
        } finally { Motion.Still = still; EngineRunningProbe = null; EnginePidsProbe = null; RestartProbe = null; }
    }
}
}
