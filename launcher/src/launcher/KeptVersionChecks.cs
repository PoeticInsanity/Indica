// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Windows.Controls;

namespace Coroq {
internal static class KeptVersionChecks {
    internal const string Newer = "0.4.0";
    static void Need(string suite,bool ok,string what) { if (!ok) throw new InvalidOperationException(suite + ": " + what); }

    internal sealed class Package {
        internal string Version;
        internal readonly Dictionary<string,string> Files = new Dictionary<string,string>(StringComparer.Ordinal);
        internal string Channel;
    }
    static string Hex(byte[] bytes) { return BitConverter.ToString(bytes).Replace("-","").ToLowerInvariant(); }
    static string Sha(string text) { using (var sha = SHA256.Create()) return Hex(sha.ComputeHash(Encoding.UTF8.GetBytes(text))); }
    internal static string List(Package p) {
        var files = p.Files.Select(pair => new UpdateFile { path = pair.Key, size = Encoding.UTF8.GetByteCount(pair.Value), sha256 = Sha(pair.Value) }).ToList();
        return Coroq.Files.Json.Serialize(new UpdateManifest { format = 1, product = UpdateManifest.Product, channel = ReleaseNumber.Parse(p.Version).Pre == null ? "stable" : "rc",
            version = p.Version, files = files });
    }
    static Package Make(string version,bool newer) {
        var p = new Package { Version = version };
        string side = newer ? "new" : "old";
        p.Files[ProductNames.Launcher] = side + " main " + version;
        p.Files[ProductNames.Desktop] = side + " desktop " + version;
        p.Files["native/coroq-engine.exe"] = side + " engine " + version;
        if (newer) p.Files["native/build.json"] = "{\"cache_digest\":\"key-" + side + "\"}";
        p.Files["shared.dll"] = "the same in both releases";
        p.Files[newer ? "added.txt" : "old.txt"] = newer ? "only in the newer release" : "only in the older release";
        p.Files[UpdateManifest.FileList] = Encoding.UTF8.GetString(UpdateFeedChecks.Listed(Bytes(p),true)[UpdateManifest.FileList]);
        return p;
    }
    static Dictionary<string,byte[]> Bytes(Package p) { return p.Files.ToDictionary(f => f.Key,f => Encoding.UTF8.GetBytes(f.Value),StringComparer.Ordinal); }

    internal sealed class Fixture {
        internal string Root, Install, Updates, Current;
        internal UpdateStore Store;
        internal Package Old, New;
        internal string SavedRoot;
        internal readonly DateTime Made = new DateTime(2001,2,3,4,5,6,DateTimeKind.Utc);
        internal void Restore() {
            Updater.RootForTests = SavedRoot;
        }
        internal bool Holds(Package p) {
            foreach (var pair in p.Files)
                if (!File.Exists(Path.Combine(Install,UpdateManifest.Local(pair.Key))) || File.ReadAllText(Path.Combine(Install,UpdateManifest.Local(pair.Key))) != pair.Value) return false;
            var other = p == Old ? New : Old;
            return other.Files.Keys.Where(k => !p.Files.ContainsKey(k)).All(k => !File.Exists(Path.Combine(Install,UpdateManifest.Local(k))))
                && File.ReadAllText(Path.Combine(Install,"user.toml")) == "mine";
        }
        internal string KeptFolder(string version) { return KeptVersion.FolderOf(Install,version); }
        internal string Copied(string folder,IEnumerable<string> files) {
            string link = Path.Combine(Root,"linked");
            bool links = FileSwap.Link(link,Path.Combine(Install,"user.toml"));
            File.Delete(link);
            return String.Join(", ",files.Where(x => File.GetCreationTimeUtc(Path.Combine(folder,x)) != Made && (links || !ProductNames.IsDesktop(x) && !ProductNames.IsLauncher(x))));
        }
        internal System.Diagnostics.Process Run(string args) {
            return System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(Path.Combine(Environment.SystemDirectory,"cmd.exe"),args) { UseShellExecute = false, CreateNoWindow = true });
        }
    }
    internal static Fixture Prepare(string root,string suite,bool update = true) {
        var f = new Fixture { Root = root, Current = Product.Version };
        f.SavedRoot = Updater.RootForTests;
        f.Updates = Path.Combine(root,"updates");
        f.Install = Directory.CreateDirectory(Path.Combine(root,"install")).FullName;
        Updater.RootForTests = f.Updates;
        f.Store = new UpdateStore(f.Updates,f.Install);
        f.Old = Make(f.Current,false); f.New = Make(Newer,true);
        f.Old.Channel = List(f.Old);
        f.New.Channel = List(f.New);
        foreach (var pair in f.Old.Files) {
            string file = Path.Combine(f.Install,UpdateManifest.Local(pair.Key));
            Directory.CreateDirectory(Path.GetDirectoryName(file));
            File.WriteAllText(file,pair.Value);
            File.SetCreationTimeUtc(file,f.Made);
        }
        File.WriteAllText(Path.Combine(f.Install,"user.toml"),"mine");
        Need(suite,KeptVersion.Remember(f.Store,f.Old.Channel,f.Current) || !KeptVersion.Enabled,"this build's channel file kept");
        if (update) Update(f,suite);
        return f;
    }
    internal static UpdateRecord Stage(Fixture f,string tag) {
        f.Store.Begin(tag);
        string folder = f.Store.Folder(tag), staged = Path.Combine(folder,"staged");
        Directory.CreateDirectory(staged);
        File.WriteAllText(Path.Combine(folder,KeptVersion.StagedName),f.New.Channel);
        foreach (var pair in f.New.Files) {
            string have = Path.Combine(f.Install,UpdateManifest.Local(pair.Key));
            if (File.Exists(have) && File.ReadAllText(have) == pair.Value) continue;
            string file = Path.Combine(staged,UpdateManifest.Local(pair.Key));
            Directory.CreateDirectory(Path.GetDirectoryName(file));
            File.WriteAllText(file,pair.Value);
        }
        var keep = new HashSet<string>(f.New.Files.Keys.Select(k => UpdateManifest.Local(k)),Files.Names);
        var record = new UpdateRecord { tag = tag, from = f.Current, install = f.Store.Install, staged = staged,
            backup = UpdateStore.Backup(f.Store.Install,f.Current), state = "staged",
            removed = Updater.Shipped(f.Store.Install).Where(x => !keep.Contains(x) && File.Exists(Path.Combine(f.Store.Install,x))).ToList() };
        f.Store.Publish(record);
        return record;
    }
    internal static UpdateRecord StageSmall(Fixture f,string suite) {
        // The signed-feed updater uses full signed payloads; represent the old small-archive case with the same full staging.
        var record = Stage(f,"v" + Newer);
        Need(suite,record.state == "staged" && record.from == f.Current,"the full signed payload prepared");
        return record;
    }
    static bool described;
    internal static string Update(Fixture f,string suite,bool small = false) {
        string tag = "v" + Newer;
        var record = small ? StageSmall(f,suite) : Stage(f,tag);
        Need(suite,record.state == "staged" && record.from == f.Current,"the update prepared");
        Need(suite,!KeptVersion.Enabled || KeptVersion.Channel(Path.Combine(f.Store.Folder(tag),KeptVersion.StagedName),Newer) != null,
            "the release's channel file beside its download");
        string outcome = Updater.Run(f.Store,record.tag,0,folder => { described = KeptVersion.Describe(f.Store,Newer); Updater.Confirm(f.Store,Newer); return f.Run("/c ping -n 2 127.0.0.1 >nul"); },TimeSpan.FromSeconds(30));
        Need(suite,outcome == "confirmed","the update confirmed: " + outcome);
        return record.backup;
    }

    internal static void Run(string root,string home,string suite) {
        if (suite == "keptVersion") Keeping(root);
        else if (suite == "versionSwitch") { Switching(root); Again(Path.Combine(root,"again")); }
        else Declining(root,home);
    }

    static void Keeping(string root) {
        const string suite = "keptVersion";
        string saved = Environment.GetEnvironmentVariable(KeptVersion.Switch);
        var f = Prepare(root,suite,false);
        try {
            Environment.SetEnvironmentVariable(KeptVersion.Switch,null);
            Need(suite,KeptVersion.Find(f.Install,f.Current) == null && KeptVersion.Folders(f.Install).Count == 0,"nothing kept before an update");
            string backup = Update(f,suite);
            Need(suite,f.Holds(f.New) && f.Store.Load().state == "done" && !Directory.Exists(backup) && !Directory.Exists(f.Store.Folder("v" + Newer)),
                "the update itself changed");
            string kept = f.KeptFolder(f.Current), files = Path.Combine(kept,KeptVersion.FilesFolder);
            var inside = KeptVersion.Relative(files).OrderBy(x => x,StringComparer.Ordinal).ToList();
            var expected = f.Old.Files.Keys.Where(k => k != "shared.dll").Select(UpdateManifest.Local).OrderBy(x => x,StringComparer.Ordinal).ToList();
            Need(suite,inside.SequenceEqual(expected,StringComparer.OrdinalIgnoreCase),"the files kept: " + String.Join(", ",inside));
            Need(suite,inside.All(x => File.ReadAllText(Path.Combine(files,x)) == f.Old.Files[x.Replace('\\','/')]),"a kept file changed");
            string copied = f.Copied(files,inside);
            Need(suite,copied == "","kept files copied instead of moved: " + copied);
            Need(suite,KeptVersion.Channel(KeptVersion.InstalledPath(f.Store),Newer) != null,"the new version's channel file not the installed one");
            var found = KeptVersion.Find(f.Install,Newer);
            Need(suite,found != null && found.Version == f.Current && KeptVersion.Find(f.Install,f.Current) == null,"the kept version not found, or offered to itself");
            Need(suite,KeptVersion.Verify(found,f.Install,Newer).Version == f.Current,"the kept version's whole check");
            Console.WriteLine("keptVersion: " + f.Current + " kept beside " + Newer + ", " + inside.Count + " files moved, none copied");
            Taken(f,kept,suite);

            string stale = f.KeptFolder("0.0.1"), junk = Path.Combine(f.Install,KeptVersion.Prefix + "x");
            Directory.CreateDirectory(Path.Combine(stale,KeptVersion.FilesFolder)); File.WriteAllText(Path.Combine(stale,KeptVersion.FilesFolder,"a.txt"),"a");
            Directory.CreateDirectory(junk);
            var places = new StoreClean.Places { Install = f.Install, Updates = f.Updates, Version = Newer, Home = Path.Combine(root,"home"), Temp = Path.Combine(root,"temp") };
            var swept = StoreClean.StaleKept(places).Select(Path.GetFileName).OrderBy(x => x,StringComparer.Ordinal).ToList();
            Need(suite,swept.SequenceEqual(new[]{KeptVersion.Prefix + "0.0.1",KeptVersion.Prefix + "x"}),"the clean's kept folders: " + String.Join(", ",swept));
            Need(suite,!StoreClean.StaleBackups(places).Any(),"a kept folder taken for an update's backup");
            File.WriteAllText(Path.Combine(f.Store.Root,VersionSwitch.JournalName),Files.Json.Serialize(new SwitchRecord { format = 1, install = f.Install,
                target = f.Current, from = Newer, state = "switching", incoming = new List<string>(), outgoing = new List<string>() }));
            Need(suite,StoreClean.StaleKept(places).Count == 0 && StoreClean.Updating(f.Updates),"the clean during a switch");
            File.Delete(Path.Combine(f.Store.Root,VersionSwitch.JournalName));
            string listed = Path.Combine(KeptVersion.FolderOf(f.Install,f.Current),KeptVersion.RecordName);
            int tries = Updater.LockedRetries;
            try {
                Updater.LockedRetries = 1;
                using (Hold(listed)) StoreClean.Run(places,() => false,DateTime.UtcNow,null);
            } finally { Updater.LockedRetries = tries; }
            Need(suite,KeptVersion.Find(f.Install,Newer) != null && KeptVersion.Verify(KeptVersion.Find(f.Install,Newer),f.Install,Newer).Version == f.Current,"the clean removed the kept version while another program held its list");
            using (var held = Hold(listed)) {
                var letGo = System.Threading.Tasks.Task.Run(delegate { System.Threading.Thread.Sleep(1600); held.Dispose(); });
                Need(suite,KeptVersion.Find(f.Install,Newer) == null && KeptVersion.Find(f.Install,Newer,true) != null,"a list held for 1.6 s: the kept version not found");
                letGo.Wait();
            }
            Console.WriteLine("keptVersion: a list that another program holds: waited for at the start, and nothing removed by the clean");
            StoreClean.Run(places,() => false,DateTime.UtcNow,null);
            Need(suite,!Directory.Exists(stale) && !Directory.Exists(junk) && KeptVersion.Find(f.Install,Newer) != null,"the clean removed the kept version, or left the others");
            KeptVersion.DropOthers(f.Install,f.Current);
            Need(suite,KeptVersion.Folders(f.Install).Count == 1,"one kept version only");

            Environment.SetEnvironmentVariable(KeptVersion.Switch,"0");
            var off = Prepare(Path.Combine(root,"off"),suite,false);
            string offBackup = Update(off,suite);
            Need(suite,off.Holds(off.New) && !Directory.Exists(offBackup) && KeptVersion.Folders(off.Install).Count == 0 &&
                !File.Exists(KeptVersion.InstalledPath(off.Store)),"the switch off: something kept");
            Need(suite,off.Store.Load().state == "done" && off.Holds(off.New),"the switch off: the update changed");
            Console.WriteLine("keptVersion: one version only, the clean leaves it, COROQ_KEEP_PREVIOUS=0 keeps nothing");
            Environment.SetEnvironmentVariable(KeptVersion.Switch,null);
            First(Path.Combine(root,"first"),suite);
            Small(Path.Combine(root,"small"),suite);
            HeldAside(Path.Combine(root,"read"),suite);
            Waiting(Path.Combine(root,"waiting"),suite);
            Slow(Path.Combine(root,"slow"),suite);
        } finally { Environment.SetEnvironmentVariable(KeptVersion.Switch,saved); f.Restore(); }
    }

    static void Taken(Fixture f,string kept,string suite) {
        string aside = Path.Combine(f.Root,"aside");
        Directory.Move(kept,aside);
        try {
            if (!CliPromiseChecks.Junction(kept,aside)) { Console.WriteLine(suite + ": no junction made here (mklink /J): that case not run"); return; }
            FolderPath.CloudProbe = path => false;
            Need(suite,KeptVersion.Folders(f.Install).Count == 0,"a true link taken for a kept version");
            FolderPath.CloudProbe = path => true;
            var found = KeptVersion.Find(f.Install,Newer);
            Need(suite,found != null && found.Version == f.Current,"a kept version whose folder OneDrive took not found");
            Console.WriteLine(suite + ": found in a folder that OneDrive took, never behind a true link");
        } finally {
            FolderPath.CloudProbe = null;
            if (Directory.Exists(kept)) Directory.Delete(kept);
            Directory.Move(aside,kept);
        }
    }

    static void First(string root,string suite) {
        string self = System.Diagnostics.Process.GetCurrentProcess().MainModule.FileName;
        foreach (string at in new[]{"whole","a listed file missing","another version's program","the list missing","nowhere to write"}) {
            var f = Prepare(Path.Combine(root,at.Replace("'","")),suite,false);
            string installed = KeptVersion.InstalledPath(f.Store), desktop = Path.Combine(f.Install,ProductNames.Desktop);
            File.Delete(installed);
            if (at != "another version's program") File.Copy(self,desktop,true);
            if (at == "a listed file missing") File.Delete(Path.Combine(f.Install,"shared.dll"));
            if (at == "the list missing") File.Delete(Path.Combine(f.Install,UpdateManifest.FileList));
            if (at == "nowhere to write") Directory.CreateDirectory(installed);
            var before = KeptVersion.Relative(f.Install).ToDictionary(x => x,x => Updater.HashFile(Path.Combine(f.Install,x)),Files.Names);
            Need(suite,!KeptVersion.Describe(f.Store,Newer) && !File.Exists(installed),at + ": a list written without an update");
            string backup = Update(f,suite);
            bool whole = at == "whole";
            Need(suite,described == whole && (at == "the list missing" || f.Holds(f.New)) && f.Store.Load().state == "done" && !Directory.Exists(backup),at + ": listed " + described + ", the update " + f.Store.Load().state);
            var kept = KeptVersion.Find(f.Install,Newer);
            Need(suite,(kept != null) == whole && KeptVersion.Folders(f.Install).Count == (whole ? 1 : 0),at + ": kept " + (kept == null ? "nothing" : kept.Version));
            if (!whole) continue;
            Need(suite,kept.Version == f.Current && kept.Manifest.files.Count == before.Count - 1 && KeptVersion.Verify(kept,f.Install,Newer) != null,
                at + ": the first version kept: " + kept.Manifest.files.Count + " files of " + before.Count);
            var plan = VersionSwitch.Plan(f.Store,kept,Newer);
            string back = VersionSwitch.Run(f.Store,plan.target,0,folder => { VersionSwitch.Confirm(f.Store,f.Current); return f.Run("/c ping -n 2 127.0.0.1 >nul"); },TimeSpan.FromSeconds(30));
            var after = KeptVersion.Relative(f.Install).Where(x => !ProductNames.IsMarker(x.Split('\\')[0])).ToDictionary(x => x,x => Updater.HashFile(Path.Combine(f.Install,x)),Files.Names);
            Need(suite,back == "done" && after.Count == before.Count && before.All(x => after.ContainsKey(x.Key) && after[x.Key] == x.Value),at + ": back to it: " + back);
        }
        Console.WriteLine(suite + ": a first installation, never updated online, kept too and put back whole; one that is not whole, or not what it says, is not");
    }
    static void Small(string root,string suite) {
        var kept = new List<string>();
        foreach (bool small in new[]{ false,true }) {
            var f = Prepare(Path.Combine(root,small ? "small" : "full"),suite,false);
            string backup = Update(f,suite,small), folder = f.KeptFolder(f.Current);
            Need(suite,f.Holds(f.New) && f.Store.Load().state == "done" && !Directory.Exists(backup) && KeptVersion.Verify(KeptVersion.Find(f.Install,Newer),f.Install,Newer).Version == f.Current,"the version before an update, small archive " + small);
            kept.Add(String.Join("\n",KeptVersion.Relative(folder).OrderBy(x => x,StringComparer.Ordinal).Select(x => x + " " + Updater.HashFile(Path.Combine(folder,x)))));
        }
        Need(suite,kept[0] == kept[1] && kept[0].Contains(UpdateManifest.FileList),"what a small archive keeps of the version before:\n" + kept[1] + "\n\nthe full one:\n" + kept[0]);
        Console.WriteLine(suite + ": the version before kept the same after a small archive as after the full one");
    }
    internal static FileStream Hold(string file,FileShare share = FileShare.None) {
        for (int attempt = 0; ; attempt++) {
            try { return new FileStream(file,FileMode.Open,FileAccess.Read,share); }
            catch (IOException) { if (attempt == 100) throw; Thread.Sleep(50); }
        }
    }
    static void HeldAside(string root,string suite) {
        int tries = Updater.LockedRetries;
        foreach (string how in new[]{ "a moment","all along","all along, never to be moved","all along, for itself" }) {
            bool letGo = how == "a moment", kept = how != "all along, for itself";
            var f = Prepare(Path.Combine(root,how.Replace(",","")),suite,false);
            var r = Stage(f,"v" + Newer);
            string record = Path.Combine(f.KeptFolder(f.Current),KeptVersion.RecordName);
            FileStream read = null;
            try {
                if (!letGo) Updater.LockedRetries = 2;
                string outcome = Updater.Run(f.Store,r.tag,0,folder => {
                    read = Hold(Path.Combine(r.backup,"native","coroq-engine.exe"),
                        !kept ? FileShare.None : how.EndsWith("moved",StringComparison.Ordinal) ? FileShare.Read : FileShare.ReadWrite | FileShare.Delete);
                    if (letGo) System.Threading.Tasks.Task.Run(delegate { for (int i = 0; i < 2400 && !File.Exists(record); i++) Thread.Sleep(25); Thread.Sleep(700); read.Dispose(); });
                    Updater.Confirm(f.Store,Newer);
                    return f.Run("/c ping -n 2 127.0.0.1 >nul");
                },TimeSpan.FromSeconds(30));
                Need(suite,outcome == "confirmed" && f.Holds(f.New) && f.Store.Load().state == "done",how + ": an update whose files set aside another program reads: " + outcome);
                var found = KeptVersion.Find(f.Install,Newer,true);
                Need(suite,kept == (found != null) && KeptVersion.Folders(f.Install).Count == (kept ? 1 : 0),how + ": kept " + (found == null ? "nothing" : found.Version));
                Need(suite,!kept || KeptVersion.Verify(found,f.Install,Newer).Version == f.Current,how + ": what is kept");
            } finally { Updater.LockedRetries = tries; if (read != null) read.Dispose(); }
        }
        var alone = Prepare(Path.Combine(root,"said"),suite,false);
        var staged = Stage(alone,"v" + Newer);
        string mine = Path.Combine(staged.backup,"coroq-desktop.exe"), said = null;
        Directory.CreateDirectory(staged.backup); File.WriteAllText(mine,"mine");
        try {
            Updater.LockedRetries = 1;
            using (Hold(mine))
                Need(suite,!KeptVersion.Keep(staged,alone.Store,line => said = line) && said != null && said.Contains(alone.Current) && KeptVersion.Folders(alone.Install).Count == 0,"a version that cannot be kept: " + (said ?? "nothing said"));
        } finally { Updater.LockedRetries = tries; }
        Console.WriteLine(suite + ": a file of the version before that another program reads is waited for, then moved apart from the others or copied; held for that program alone, the update goes on without that version and the journal says so");
    }
    static void Waiting(string root,string suite) {
        var f = Prepare(root,suite,false);
        var r = Stage(f,"v" + Newer);
        string helper = Path.Combine(f.Store.Helper,ProductNames.Desktop);
        Directory.CreateDirectory(f.Store.Helper);
        File.Copy(Path.Combine(Environment.SystemDirectory,"cmd.exe"),helper,true);
        using (var alive = System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(helper,"/c ping -n 30 127.0.0.1 >nul") { UseShellExecute = false, CreateNoWindow = true })) {
            r.helper = alive.Id;
            foreach (string state in new[]{"applied","confirmed","done"}) {
                r.state = state; f.Store.Save(r);
                Need(suite,KeptVersion.Settling(f.Store) == (state == "confirmed"),"the look for a kept version at " + state);
            }
            r.state = "confirmed"; f.Store.Save(r);
            ProcessTree.Kill(alive,5000);
            Need(suite,!KeptVersion.Settling(f.Store),"the look for a kept version waits for a helper that is gone");
        }
        Console.WriteLine(suite + ": the look for a kept version waits for the helper that sets it aside");
    }

    static void Slow(string root,string suite) {
        var f = Prepare(root,suite,false);
        var hash = KeptVersion.Hash; var patience = KeptVersion.Patience;
        try {
            File.Delete(KeptVersion.InstalledPath(f.Store));
            File.Copy(System.Diagnostics.Process.GetCurrentProcess().MainModule.FileName,Path.Combine(f.Install,ProductNames.Desktop),true);
            KeptVersion.Patience = TimeSpan.FromMilliseconds(300);
            using (var read = new ManualResetEvent(false))
            using (var over = new ManualResetEvent(false)) {
                KeptVersion.Hash = file => { read.WaitOne(20000); return hash(file); };
                bool waited = true;
                var clock = new System.Diagnostics.Stopwatch();
                string outcome = Updater.Run(f.Store,Stage(f,"v" + Newer).tag,0,folder => {
                    clock.Start();
                    waited = KeptVersion.Within(f.Root,() => { try { KeptVersion.Describe(f.Store,Newer); } finally { over.Set(); } });
                    clock.Stop();
                    Updater.Confirm(f.Store,Newer);
                    return f.Run("/c ping -n 2 127.0.0.1 >nul");
                },TimeSpan.FromSeconds(30));
                read.Set();
                Need(suite,!waited && clock.ElapsedMilliseconds < 5000 && outcome == "confirmed" && f.Holds(f.New) && f.Store.Load().state == "done" && KeptVersion.Folders(f.Install).Count == 0,
                    "a file that takes too long to read: " + outcome + " after " + clock.ElapsedMilliseconds + " ms");
                Need(suite,over.WaitOne(20000) && KeptVersion.Channel(KeptVersion.InstalledPath(f.Store),Newer) != null,"a file that takes too long to read: the list written late");
            }
        } finally { KeptVersion.Hash = hash; KeptVersion.Patience = patience; }
        Console.WriteLine(suite + ": a file that takes too long to read keeps nothing and does not hold the update");
    }

    static void Switching(string root) {
        const string suite = "versionSwitch";
        var f = Prepare(root,suite);
        int lockedBefore = Updater.LockedRetries, heldBefore = Updater.HeldSeconds;
        try {
            Updater.HeldSeconds = 1;
            var kept = KeptVersion.Find(f.Install,Newer);
            Need(suite,kept != null && kept.Version == f.Current,"no kept version");
            string record = Path.Combine(kept.Folder,KeptVersion.RecordName), keptText = File.ReadAllText(record);
            Func<bool> untouched = () => f.Holds(f.New) && KeptVersion.Find(f.Install,Newer) != null && VersionSwitch.Load(f.Store) == null;
            Action<string,string> refused = (what,key) => {
                try { VersionSwitch.Plan(f.Store,kept,Newer); Need(suite,false,what + ": accepted"); }
                catch (Problem e) { Need(suite,e.Message == key && e.Args.Length == 1 && (string)e.Args[0] == f.Current,what + ": " + e.Message); }
            };
            var listed = Files.Json.Deserialize<KeptRecord>(keptText);
            File.WriteAllText(record,Files.Json.Serialize(new KeptRecord { format = 1, version = listed.version, channel = listed.channel.Substring(0,listed.channel.Length / 2) }));
            Need(suite,KeptVersion.Find(f.Install,Newer) == null,"a damaged file list offered");
            refused("a damaged file list","rollbackUntrusted");
            File.WriteAllText(record,Files.Json.Serialize(new KeptRecord { format = 1, version = f.Current, channel = List(Make(Newer,false)) }));
            Need(suite,KeptVersion.Find(f.Install,Newer) == null,"another version's file list offered");
            refused("another version's file list","rollbackUntrusted");
            File.WriteAllText(record,keptText);
            Need(suite,untouched(),"the installation changed by a refusal");
            string engine = Path.Combine(kept.Content,"native","coroq-engine.exe"), engineText = File.ReadAllText(engine);
            File.WriteAllText(engine,engineText.Substring(0,engineText.Length - 1) + "X");
            Need(suite,KeptVersion.Find(f.Install,Newer) != null,"sizes alone hide the row");
            refused("an altered kept file","rollbackDamaged");
            File.WriteAllText(engine,engineText);
            string shared = Path.Combine(f.Install,"shared.dll"), sharedText = File.ReadAllText(shared);
            File.WriteAllText(shared,sharedText.Substring(0,sharedText.Length - 1) + "X");
            refused("an altered shared file","rollbackDamaged");
            File.WriteAllText(shared,sharedText);
            File.WriteAllText(Path.Combine(kept.Content,"extra.dll"),"x");
            Need(suite,KeptVersion.Find(f.Install,Newer) == null,"a file outside the list offered");
            File.Delete(Path.Combine(kept.Content,"extra.dll"));
            Need(suite,untouched(),"the installation changed by a refusal");
            Console.WriteLine("versionSwitch: a damaged list, another version's list, an altered file and a file outside the list refused, nothing moved");

            string installed = Path.Combine(f.Install,"native","coroq-engine.exe"), installedText = File.ReadAllText(installed);
            foreach (string failing in new[]{"exited","timeout","locked","playing"}) {
                var plan = VersionSwitch.Plan(f.Store,KeptVersion.Find(f.Install,Newer),Newer);
                int starts = 0;
                string outcome;
                if (failing == "locked") {
                    Updater.LockedRetries = 3;
                    using (Hold(Path.Combine(f.Install,"added.txt")))
                        outcome = VersionSwitch.Run(f.Store,plan.target,0,folder => { starts++; return f.Run("/c exit 0"); },TimeSpan.FromSeconds(3));
                    Updater.LockedRetries = lockedBefore;
                } else if (failing == "playing") {
                    bool same = true, lives;
                    using (var me = System.Diagnostics.Process.GetCurrentProcess()) File.Copy(me.MainModule.FileName,installed,true);
                    long size = new FileInfo(installed).Length;
                    using (var game = System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(installed,"--stand-in-engine quit") { UseShellExecute = false, CreateNoWindow = true }))
                        try {
                            outcome = VersionSwitch.Run(f.Store,plan.target,0,folder => { starts++; same &= new FileInfo(installed).Length == size; return f.Run("/c exit 0"); },TimeSpan.FromSeconds(3));
                            lives = !game.HasExited;
                        } finally { ProcessTree.Kill(game,10000); }
                    Updater.Retry(installed,() => File.WriteAllText(installed,installedText));
                    Need(suite,same && lives,"going back while the engine runs: its files " + (same ? "kept" : "changed under it") + ", the engine " + (lives ? "still there" : "ended") + ", " + outcome);
                } else outcome = VersionSwitch.Run(f.Store,plan.target,0,folder => {
                    starts++;
                    return f.Run(starts == 1 ? (failing == "exited" ? "/c exit 3" : "/c ping -n 30 127.0.0.1 >nul") : "/c exit 0");
                },TimeSpan.FromSeconds(failing == "timeout" ? 3 : 60));
                var after = VersionSwitch.Load(f.Store);
                string reason = failing == "locked" ? "locked:added.txt" : failing == "playing" ? @"locked:native\coroq-engine.exe" : failing;
                Need(suite,outcome == "restored" && after.state == "restored" && after.reason == reason && starts == (failing == "locked" || failing == "playing" ? 1 : 2),
                    failing + ": " + outcome + " " + (after == null ? "?" : after.state + " " + after.reason) + " " + starts);
                Need(suite,f.Holds(f.New) && !Directory.Exists(f.KeptFolder(Newer)),failing + ": the version left not put back whole");
                var still = KeptVersion.Find(f.Install,Newer);
                Need(suite,still != null && still.Version == f.Current && KeptVersion.Verify(still,f.Install,Newer) != null,failing + ": the kept version lost");
                var said = VersionSwitch.Notice(f.Store,Newer);
                Need(suite,said != null && said.state == "restored" && VersionSwitch.Notice(f.Store,Newer) == null,failing + ": not said once");
                Need(suite,KeptVersion.Left(f.Store,f.Current) == null,failing + ": the version left marked");
            }
            Console.WriteLine("versionSwitch: an exit, no window in time and a held file each undone, every file back; an engine still running: refused, nothing moved, the engine left alone");
            Need(suite,Updater.LockedRetries == lockedBefore,"the tries of a held file");
            using (var held = new FileStream(Path.Combine(f.Store.Root,VersionSwitch.JournalName),FileMode.Open,FileAccess.Read,FileShare.ReadWrite)) {
                var letGo = System.Threading.Tasks.Task.Run(delegate { System.Threading.Thread.Sleep(1600); held.Dispose(); });
                VersionSwitch.Plan(f.Store,KeptVersion.Find(f.Install,Newer),Newer);
                letGo.Wait();
            }
            Need(suite,VersionSwitch.Underway(f.Store),"a journal held for 1.6 s: not planned");
            VersionSwitch.Drop(f.Store);
            Console.WriteLine("versionSwitch: the journal held by another program for more than a second: the switch planned all the same");
            foreach (string busy in new[]{ record, engine }) {
                string what = busy == record ? "the kept version's list" : "a kept file";
                using (var held = Hold(busy)) {
                    var letGo = System.Threading.Tasks.Task.Run(delegate { System.Threading.Thread.Sleep(1600); held.Dispose(); });
                    var soon = VersionSwitch.Plan(f.Store,kept,Newer);
                    letGo.Wait();
                    Need(suite,soon.target == f.Current && VersionSwitch.Underway(f.Store),what + " held for 1.6 s: not planned");
                }
                VersionSwitch.Drop(f.Store);
                Updater.LockedRetries = 2;
                using (Hold(busy)) {
                    try { VersionSwitch.Plan(f.Store,kept,Newer); Need(suite,false,what + " held all along: accepted"); }
                    catch (Problem e) { Need(suite,e.Message == KeptVersion.HeldFile && e.Args.Length == 1 && ((string)e.Args[0]).EndsWith(Path.GetFileName(busy),StringComparison.Ordinal),what + " held all along: " + e.Message + " " + String.Join(" ",e.Args)); }
                }
                Updater.LockedRetries = lockedBefore;
                Need(suite,untouched(),what + " held all along: the installation changed");
            }
            Console.WriteLine("versionSwitch: the kept version's list or one of its files held by another program for more than a second: the switch planned all the same; held all along: refused, with the name of the file, nothing moved");

            var cut = VersionSwitch.Plan(f.Store,KeptVersion.Find(f.Install,Newer),Newer);
            string aside = Path.Combine(f.KeptFolder(Newer),KeptVersion.FilesFolder);
            Directory.CreateDirectory(Path.Combine(aside,"native"));
            File.Move(Path.Combine(f.Install,"native","coroq-engine.exe"),Path.Combine(aside,"native","coroq-engine.exe"));
            File.Move(Path.Combine(KeptVersion.FolderOf(f.Install,f.Current),KeptVersion.FilesFolder,"native","coroq-engine.exe"),Path.Combine(f.Install,"native","coroq-engine.exe"));
            File.Move(Path.Combine(f.Install,"added.txt"),Path.Combine(aside,"added.txt"));
            cut.state = "switching"; cut.helper = 0;
            File.WriteAllText(Path.Combine(f.Store.Root,VersionSwitch.JournalName),Files.Json.Serialize(cut));
            Need(suite,VersionSwitch.Recover(f.Store,Newer) && f.Holds(f.New) && VersionSwitch.Load(f.Store).reason == "interrupted" &&
                KeptVersion.Find(f.Install,Newer) != null && !VersionSwitch.Recover(f.Store,Newer),"a switch cut short not undone");
            VersionSwitch.Notice(f.Store,Newer);
            Console.WriteLine("versionSwitch: a switch cut short undone at the next start");

            var go = VersionSwitch.Plan(f.Store,KeptVersion.Find(f.Install,Newer),Newer);
            var inExpected = f.Old.Files.Keys.Where(k => k != "shared.dll").Select(UpdateManifest.Local);
            var outExpected = f.New.Files.Keys.Where(k => k != "shared.dll").Select(UpdateManifest.Local);
            Need(suite,go.incoming.OrderBy(x => x).SequenceEqual(inExpected.OrderBy(x => x)) && go.outgoing.OrderBy(x => x).SequenceEqual(outExpected.OrderBy(x => x)),
                "the plan: in " + String.Join(", ",go.incoming) + "; out " + String.Join(", ",go.outgoing));
            int opened = 0;
            string done = VersionSwitch.Run(f.Store,go.target,0,folder => { opened++; VersionSwitch.Confirm(f.Store,f.Current); return f.Run("/c ping -n 2 127.0.0.1 >nul"); },TimeSpan.FromSeconds(30));
            var journal = VersionSwitch.Load(f.Store);
            Need(suite,done == "done" && opened == 1 && journal.state == "done","the switch: " + done + " " + (journal == null ? "?" : journal.state));
            Need(suite,f.Holds(f.Old),"the kept version not in place");
            string copied = f.Copied(f.Install,f.Old.Files.Keys.Select(UpdateManifest.Local));
            Need(suite,copied == "","files copied instead of moved: " + copied);
            Need(suite,!Directory.Exists(f.KeptFolder(f.Current)),"the kept version's folder left");
            var left = KeptVersion.Find(f.Install,f.Current);
            Need(suite,left != null && left.Version == Newer && KeptVersion.Verify(left,f.Install,f.Current) != null,"the version left not kept in turn");
            Need(suite,KeptVersion.Channel(KeptVersion.InstalledPath(f.Store),f.Current) != null,"the kept version's channel file not the installed one");
            Need(suite,KeptVersion.Left(f.Store,f.Current) == Newer,"the version left not marked");
            var told = VersionSwitch.Notice(f.Store,f.Current);
            Need(suite,told != null && told.target == f.Current && told.from == Newer && VersionSwitch.Notice(f.Store,f.Current) == null,"the switch not said once");
            Console.WriteLine("versionSwitch: back to " + f.Current + ", " + Newer + " kept in turn, nothing copied");

            var back = VersionSwitch.Plan(f.Store,left,f.Current);
            string again = VersionSwitch.Run(f.Store,back.target,0,folder => { VersionSwitch.Confirm(f.Store,Newer); return f.Run("/c ping -n 2 127.0.0.1 >nul"); },TimeSpan.FromSeconds(30));
            Need(suite,again == "done" && f.Holds(f.New) && KeptVersion.Find(f.Install,Newer) != null && KeptVersion.Find(f.Install,Newer).Version == f.Current,"back again: " + again);
            Need(suite,KeptVersion.Left(f.Store,Newer) == null,"a marker left after going forward");

            var late = VersionSwitch.Plan(f.Store,KeptVersion.Find(f.Install,Newer),Newer);
            late.state = "switched"; late.helper = 0;
            File.WriteAllText(Path.Combine(f.Store.Root,VersionSwitch.JournalName),Files.Json.Serialize(late));
            Need(suite,!VersionSwitch.Recover(f.Store,f.Current),"a switch waiting for its window undone by that version");
            Need(suite,VersionSwitch.Recover(f.Store,Newer) && VersionSwitch.Load(f.Store).state == "restored" && f.Holds(f.New),"a switch whose version never opened not undone");
            Console.WriteLine("versionSwitch: back again in one click; a helper gone handled at the next start");
        } finally { Updater.LockedRetries = lockedBefore; Updater.HeldSeconds = heldBefore; f.Restore(); }
    }

    static void Again(string root) {
        const string suite = "versionSwitch";
        var f = Prepare(root,suite,false);
        try {
            Update(f,suite,true);
            for (int turn = 0; turn < 2; turn++) {
                var plan = VersionSwitch.Plan(f.Store,KeptVersion.Find(f.Install,Newer,true),Newer);
                string back = VersionSwitch.Run(f.Store,plan.target,0,folder => { VersionSwitch.Confirm(f.Store,f.Current); return f.Run("/c ping -n 2 127.0.0.1 >nul"); },TimeSpan.FromSeconds(30));
                Need(suite,back == "done" && f.Holds(f.Old) && KeptVersion.Left(f.Store,f.Current) == Newer,"back from a version a small archive brought: " + back);
                Update(f,suite,true);
                Need(suite,f.Holds(f.New) && KeptVersion.Verify(KeptVersion.Find(f.Install,Newer,true),f.Install,Newer).Version == f.Current,"a small archive over the version put back");
            }
            Console.WriteLine("versionSwitch: back from an update a small archive brought, then that update again from the small archive, twice");
        } finally { f.Restore(); }
    }

    static void Declining(string root,string home) {
        const string suite = "versionDeclined";
        string saved = Environment.GetEnvironmentVariable(KeptVersion.Switch);
        var f = Prepare(root,suite,false);
        try {
            Environment.SetEnvironmentVariable(KeptVersion.Switch,null);
            string current = Product.Version, newer = Newer, newest = "0.4.1";
            var store = UpdateStore.Current;
            KeptVersion.Leave(store,newer,current);
            Need(suite,KeptVersion.Left(store,current) == newer,"the version left");
            Need(suite,KeptVersion.Left(store,newer) == null,"the marker once that version is installed again");

            Shell.KeptVersionWindow(home,suite,newer,f.New.Channel,newest);
            KeptVersion.Leave(store,current,newer);
            Need(suite,KeptVersion.Left(store,current) == null,"the marker cleared");
            foreach (string code in Locale.Codes) {
                var words = new Locale(code);
                string to = words.T("rollbackTo","0.3.1-test.42"), body = words.T("rollbackDoneBody","0.3.1-test.43");
                Need(suite,to.Contains("0.3.1-test.42") && body.Contains("0.3.1-test.43") && !String.IsNullOrWhiteSpace(words.T("keptHint")),code + ": the words");
                Need(suite,code == "en" || (to != new Locale("en").T("rollbackTo","0.3.1-test.42") && words.T("keptHint") != new Locale("en").T("keptHint")),code + ": not translated");
                Need(suite,words.T("rollbackAsk","0.3.1-test.42") != to && !words.T("rollbackAskBody").Contains("0.3.1-test.42"),code + ": the question says its title again");
            }
            Console.WriteLine("versionDeclined: the version left marked, the row in " + Locale.Codes.Length + " languages");
        } finally { Environment.SetEnvironmentVariable(KeptVersion.Switch,saved); f.Restore(); }
    }
}

internal sealed partial class Shell {
    internal static void KeptVersionWindow(string home,string suite,string left,string leftChannel,string newest) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException(suite + ": " + what); };
        UiContext();
        var shell = new Shell(home,new Preferences { onboarded = true, language = "en" },false);
        shell.keptVersion = new Kept { Version = left, Folder = "" };
        var page = new StackPanel();
        shell.UpdatesSection(page);
        var texts = LogicalTexts(page).ToList();
        Func<string,bool> offered = version => LogicalAll<Button>(page).Any(b => NameOf(b) == shell.T("rollbackTo",version));
        need(texts.Contains(shell.T("keptLeft")) && texts.Contains(shell.T("keptHint")) && offered(left),"the kept version's row: " + String.Join(" | ",texts));
        shell.keptVersion = null;
        page = new StackPanel();
        shell.UpdatesSection(page);
        need(!offered(left),"a row without its kept files");
        string previous = DemoPrevious(Product.Version);
        shell.keptVersion = new Kept { Version = previous, Folder = "" };
        page = new StackPanel();
        shell.UpdatesSection(page);
        texts = LogicalTexts(page).ToList();
        need(texts.Contains(shell.T("keptPrevious")) && offered(previous),"the previous version's row");
        need(shell.overlay != null,"no overlay for the question");
        shell.AskRollback(shell.keptVersion);
        var asked = LogicalTexts(shell.overlay).ToList();
        need(asked.Contains(shell.T("rollbackAsk",previous)) && asked.Contains(shell.T("rollbackAskBody")) && LogicalAll<Button>(shell.overlay).Any(b => NameOf(b) == shell.T("rollbackConfirm")),"the question: " + String.Join(" | ",asked));
        shell.working = true;
        shell.SwitchTo(shell.keptVersion);
        need(LogicalTexts(shell.toastHost).Contains(shell.T("rollbackBusy")),"going back while a game holds the launcher: nothing says why it waits");
        shell.working = false;
        shell.toastHost.Children.Clear();
        EngineRunningProbe = () => true;
        shell.SwitchTo(shell.keptVersion);
        EngineRunningProbe = () => false;
        need(!shell.working && LogicalTexts(shell.toastHost).Contains(shell.T("rollbackBusy")),"going back while an engine this launcher did not start runs: nothing says why it waits");
        var beside = new Kept { Version = previous, Folder = Directory.CreateDirectory(Path.Combine(home,KeptVersion.Prefix + previous)).FullName };
        string record = Path.Combine(beside.Folder,KeptVersion.RecordName);
        File.WriteAllText(record,"{}");
        int tries = Updater.LockedRetries;
        try {
            Updater.LockedRetries = 1;
            shell.keptVersion = beside;
            using (KeptVersionChecks.Hold(record)) { shell.SwitchTo(beside); Pump(() => !shell.working,20000); }
            need(shell.keptVersion == beside && LogicalTexts(shell.toastHost).Any(t => t.Contains(KeptVersion.RecordName)),"a list that another program holds: " + String.Join(" | ",LogicalTexts(shell.toastHost)));
            shell.SwitchTo(beside); Pump(() => !shell.working,20000);
            need(shell.keptVersion == null && LogicalTexts(shell.toastHost).Contains(shell.T("rollbackUntrusted",previous)),"a list that says nothing: " + String.Join(" | ",LogicalTexts(shell.toastHost)));
        } finally { Updater.LockedRetries = tries; EngineRunningProbe = null; Files.RemoveTree(beside.Folder); }
        shell.prefs.library = new List<GameEntry> { new GameEntry { path = @"C:\none\game.exe", title = "Game" } };
        shell.changelog = new ChangelogFile { releases = new List<ChangelogRelease> { ChangelogNote(Product.Version,"A note") } };
        foreach (string seen in new[]{ previous, Product.Version, left }) {
            shell.overlay.Children.Clear();
            shell.prefs.whatsNewSeen = seen;
            shell.ShowWhatsNew(false);
            need(shell.overlay.Children.Count == (seen == previous ? 1 : 0),"What's new after " + seen + ": " + shell.overlay.Children.Count);
        }
    }
}
}
