// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;

namespace Coroq {
internal sealed class KeptRecord {
    public int format { get; set; }
    public string version { get; set; }
    public string channel { get; set; }
}

internal sealed class Kept {
    internal string Version, Folder, Channel;
    internal UpdateManifest Manifest;
    internal string Tag { get { return "v" + Version; } }
    internal string Content { get { return Path.Combine(Folder,KeptVersion.FilesFolder); } }
}

internal static class KeptVersion {
    internal const string Switch = "COROQ_KEEP_PREVIOUS";
    internal static bool Enabled { get { return Product.Enabled(Switch); } }
    internal const string Prefix = ".indica-previous-", FilesFolder = "files", RecordName = "kept.json", HeldFile = "repairLocked";
    internal const string InstalledName = "installed-channel.json", StagedName = "channel.json", LeftName = "left-version.txt";

    internal static string FolderOf(string install,string version) { return Path.Combine(install,Prefix + version); }
    internal static string InstalledPath(UpdateStore store) { return Path.Combine(store.Root,InstalledName); }
    static bool Expected(Exception e) { return Diagnostics.Unavailable(e) || e is ArgumentException || e is NotSupportedException; }

    internal static string Channel(string path,string version) {
        try {
            if (!File.Exists(path)) return null;
            Files.NoLinks(path);
            string text = File.ReadAllText(path,Encoding.UTF8);
            UpdateManifest.Open(text,version);
            return text;
        } catch (Exception e) { if (Expected(e) || e is InvalidOperationException) return null; throw; }
    }
    internal static bool Remember(UpdateStore store,string text,string version) {
        if (!Enabled || text == null) return false;
        try {
            string path = InstalledPath(store);
            if (File.Exists(path) && File.ReadAllText(path,Encoding.UTF8) == text) return false;
            UpdateManifest.Open(text,version);
            Files.WriteAtomic(path,text);
            return true;
        } catch (Exception e) { if (Expected(e)) return false; throw; }
    }
    internal static void Promote(UpdateStore store,string tag) {
        if (!Enabled || Release.Number(tag) == null) return;
        string version = tag.Substring(1);
        string text = Channel(Path.Combine(store.Folder(tag),StagedName),version);
        if (text != null) Remember(store,text,version);
    }
    internal static TimeSpan Patience = TimeSpan.FromSeconds(Updater.ConfirmSeconds / 3);
    internal static Func<string,string> Hash = Updater.HashFile;
    internal static bool Describe(UpdateStore store,string version) {
        var until = DateTime.UtcNow + Patience;
        var r = Enabled ? store.Load() : null;
        if (r == null || r.installer != null || r.state != "applied" || r.tag != "v" + version || Channel(InstalledPath(store),r.from) != null) return false;
        string text = Channel(Path.Combine(store.Folder(r.tag),StagedName),version);
        Files.NoLinks(r.backup);
        if (text == null || !r.replaced.Concat(r.removed).All(name => File.Exists(Path.Combine(r.backup,name)))) return false;
        string desktop = Path.Combine(r.backup,ProductNames.Desktop);
        if (!File.Exists(desktop) || FileVersionInfo.GetVersionInfo(desktop).ProductVersion != r.from) return false;
        var files = UpdateManifest.Open(text,version).files.ToDictionary(f => UpdateManifest.Local(f.path),f => f,Files.Names);
        foreach (string name in r.added) files.Remove(name);
        foreach (string name in Relative(r.backup)) {
            string at = Path.Combine(r.backup,name);
            files[name] = new UpdateFile { path = name.Replace('\\','/'), size = new FileInfo(at).Length, sha256 = Hash(at) };
            if (DateTime.UtcNow > until) return false;
        }
        var listed = Updater.Shipped(ProductNames.FileListIn(r.backup) != null ? r.backup : r.install);
        if (listed.Count == 0 || !listed.All(files.ContainsKey)) return false;
        string fromChannel; ReleaseNumber fromNumber;
        if (!IndicaUpdate.ChannelOf(r.from,out fromChannel,out fromNumber)) return false;
        return Remember(store,Files.Json.Serialize(new UpdateManifest { format = 1, product = UpdateManifest.Product, channel = fromChannel,
            version = r.from, files = files.Values.OrderBy(f => f.path,StringComparer.Ordinal).ToList() }),r.from);
    }
    internal static void DescribeOnStart(string home) { Within(home,() => Describe(UpdateStore.Current,Product.Version)); }
    internal static bool Within(string home,Action describe) {
        Action<string> say = line => { if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Kept version: the files set aside " + line); };
        var work = new Thread(() => {
            try { describe(); } catch (Exception e) { say("could not be listed (" + e.GetType().Name + ": " + Files.Reason(e) + ")"); }
        }) { IsBackground = true, Name = "kept version" };
        work.Start();
        if (work.Join(Patience)) return true;
        say("take too long to read; the update goes on without them");
        return false;
    }
    internal static bool Settling(UpdateStore store) {
        var r = store.Load();
        if (r != null && r.state == "confirmed" && Updater.Alive(r.helper)) return true;
        var s = VersionSwitch.Load(store);
        return s != null && s.state == "confirmed" && Updater.Alive(s.helper);
    }

    static void SetAside(string from,string to) {
        try { Updater.Retry(Path.GetFileName(from),() => Directory.Move(from,to),Updater.JournalTries); return; } catch (Updater.LockedFile) {}
        foreach (string name in Relative(from).ToList()) {
            string file = Path.Combine(from,name), aside = Path.Combine(to,name);
            Directory.CreateDirectory(Path.GetDirectoryName(aside));
            try { File.Move(file,aside); } catch (Exception e) {
                if (!(e is IOException || e is UnauthorizedAccessException)) throw;
                File.Copy(file,aside,true);
            }
        }
    }
    internal static bool Keep(UpdateRecord r,UpdateStore store,Action<string> say = null) {
        if (!Enabled || r == null || r.Legacy || r.installer != null || r.backup == null) return false;
        var older = ReleaseNumber.Parse(r.from);
        var newer = Release.Number(r.tag);
        if (older == null || newer == null || !(newer > older) || !Directory.Exists(r.backup)) return false;
        string channel = Channel(InstalledPath(store),r.from);
        if (channel == null) return false;
        string folder = FolderOf(store.Install,r.from);
        Files.NoLinks(r.backup);
        Files.NoLinks(folder);
        try {
            if (Directory.Exists(folder)) Files.RemoveTree(folder);
            Files.WriteAtomic(Path.Combine(folder,RecordName),Files.Json.Serialize(new KeptRecord { format = 1, version = r.from, channel = channel }));
            SetAside(r.backup,Path.Combine(folder,FilesFolder));
        } catch (Exception e) {
            if (!Expected(e)) throw;
            (say ?? Updater.Say)(ProductNames.Product + " " + r.from + " could not be kept beside this version (" + Files.Reason(e) + ")");
            try { Files.RemoveTree(folder); } catch (Exception again) { if (!Expected(again)) throw; }
            return false;
        }
        DropOthers(store.Install,r.from);
        return true;
    }
    internal static void DropOthers(string install,string keep) {
        foreach (string folder in Folders(install)) {
            if (Files.Names.Equals(Path.GetFileName(folder),Prefix + keep)) continue;
            try { Files.RemoveTree(folder); } catch (Exception e) { if (!Expected(e)) throw; }
        }
    }
    internal static List<string> Folders(string install) {
        var found = new List<string>();
        if (String.IsNullOrEmpty(install) || !Directory.Exists(install)) return found;
        foreach (string folder in Directory.EnumerateDirectories(install,ProductNames.MarkerPattern("previous-")))
            if (!FolderPath.Linked(folder,File.GetAttributes(folder))) found.Add(folder);
        return found;
    }

    internal static Kept Open(string folder,bool waits = false) {
        try {
            string version = ProductNames.Marked(Path.GetFileName(folder),"previous-");
            if (version == null) return null;
            var number = ReleaseNumber.Parse(version);
            if (number == null || number.ToString() != version) return null;
            Files.NoLinks(folder);
            string file = Path.Combine(folder,RecordName), text = null;
            if (!File.Exists(file)) return null;
            Updater.Retry(Path.Combine(Path.GetFileName(folder),RecordName),() => text = File.ReadAllText(file,Encoding.UTF8),waits ? Int32.MaxValue : 1);
            var record = Files.Json.Deserialize<KeptRecord>(text);
            if (record == null || record.format != 1 || record.version != version || record.channel == null) return null;
            return new Kept { Version = version, Folder = folder, Channel = record.channel, Manifest = UpdateManifest.Open(record.channel,version) };
        } catch (Exception e) { if (!(waits && e is Updater.LockedFile) && (Expected(e) || e is InvalidOperationException)) return null; throw; }
    }
    internal static Kept Find(string install,string current,bool waits = false) {
        if (!Enabled || ReleaseNumber.Parse(current) == null) return null;
        try {
            Files.NoLinks(install);
            foreach (string folder in Folders(install)) {
                var kept = Open(folder,waits);
                if (kept == null || kept.Version == current || !Present(kept,install)) continue;
                return Updater.Writable(install) ? kept : null;
            }
        } catch (Exception e) { if (waits && e is Updater.LockedFile || !(Expected(e) || e is InvalidOperationException)) throw; }
        return null;
    }
    static bool Present(Kept kept,string install) {
        var names = new HashSet<string>(kept.Manifest.files.Select(f => UpdateManifest.Local(f.path)),Files.Names);
        if (Directory.Exists(kept.Content) && Relative(kept.Content).Any(f => !names.Contains(f))) return false;
        foreach (var f in kept.Manifest.files) {
            string at = Source(kept,install,f);
            if (at == null || new FileInfo(at).Length != f.size) return false;
        }
        return true;
    }
    static string Source(Kept kept,string install,UpdateFile f) {
        string local = UpdateManifest.Local(f.path);
        string own = Path.Combine(kept.Content,local);
        if (File.Exists(own)) return own;
        string shared = Path.Combine(install,local);
        return File.Exists(shared) ? shared : null;
    }
    internal static IEnumerable<string> Relative(string folder) {
        string root = Path.GetFullPath(folder).TrimEnd('\\') + "\\";
        return Files.Tree(folder).Where(File.Exists).Select(f => Path.GetFullPath(f).Substring(root.Length));
    }
    internal static Kept Verify(Kept kept,string install,string current) {
        try {
            var again = kept == null ? null : Open(kept.Folder,true);
            if (again == null) throw new Problem("rollbackUntrusted",kept == null ? "?" : kept.Version);
            if (again.Version == current || !Present(again,install)) throw new Problem("rollbackDamaged",again.Version);
            foreach (var f in again.Manifest.files) {
                bool same = false;
                Updater.Retry(UpdateManifest.Local(f.path),() => same = Matches(Source(again,install,f),f,again.Manifest));
                if (!same) throw new Problem("rollbackDamaged",again.Version);
            }
            return again;
        } catch (Updater.LockedFile e) { throw new Problem(HeldFile,e.File); }
    }
    static bool Matches(string file,UpdateFile f,UpdateManifest m) {
        if (file == null) return false;
        if (Updater.HashFile(file) == f.sha256) return true;
        return false;
    }

    static string LeftPath(UpdateStore store) { return Path.Combine(store.Root,LeftName); }
    internal static void Leave(UpdateStore store,string left,string now) {
        string path = LeftPath(store);
        if (ReleaseNumber.Parse(left) > ReleaseNumber.Parse(now)) Files.WriteAtomic(path,left + "\n");
        else if (File.Exists(path)) File.Delete(path);
    }
    internal static string Left(UpdateStore store,string current) {
        try {
            string path = LeftPath(store);
            if (!File.Exists(path)) return null;
            string left = File.ReadAllText(path,Encoding.UTF8).Trim();
            var number = ReleaseNumber.Parse(left);
            return number != null && number > ReleaseNumber.Parse(current) ? left : null;
        } catch (Exception e) { if (Expected(e)) return null; throw; }
    }
}

internal sealed class SwitchRecord {
    public int format { get; set; }
    public string install { get; set; }
    public string target { get; set; }
    public string from { get; set; }
    public string state { get; set; }
    public string reason { get; set; }
    public int helper { get; set; }
    public bool said { get; set; }
    public List<string> incoming { get; set; }
    public List<string> outgoing { get; set; }
    public string targetChannel { get; set; }
    public string fromChannel { get; set; }
}

internal static class VersionSwitch {
    internal const string JournalName = "switch.json";
    static string Journal(UpdateStore store) { return Path.Combine(store.Root,JournalName); }

    internal static SwitchRecord Load(UpdateStore store) {
        try {
            string path = Journal(store);
            if (!File.Exists(path)) return null;
            Files.NoLinks(path);
            var r = Files.Json.Deserialize<SwitchRecord>(File.ReadAllText(path,Encoding.UTF8));
            return Valid(r,store) ? r : null;
        } catch (Exception e) {
            if (Diagnostics.Unavailable(e) || e is ArgumentException || e is InvalidOperationException || e is NotSupportedException) return null;
            throw;
        }
    }
    static bool Valid(SwitchRecord r,UpdateStore store) {
        return r != null && r.format == 1 && ReleaseNumber.Parse(r.target) != null && ReleaseNumber.Parse(r.from) != null && r.target != r.from &&
            r.install != null && Files.Names.Equals(Files.Full(r.install),store.Install) && r.state != null &&
            r.incoming != null && r.outgoing != null &&
            r.incoming.Concat(r.outgoing).All(n => n != null && UpdateManifest.SafePath(n.Replace('\\','/')));
    }
    static void Save(UpdateStore store,SwitchRecord r) {
        Directory.CreateDirectory(store.Root);
        Updater.Retry(JournalName,() => Files.WriteAtomic(Journal(store),Files.Json.Serialize(r)),Updater.JournalTries);
        Files.Settle(Journal(store));
    }
    internal static bool Underway(UpdateStore store) {
        var r = Load(store);
        return r != null && (r.state == "planned" || r.state == "switching" || r.state == "switched" || r.state == "confirmed");
    }

    internal static SwitchRecord Plan(UpdateStore store,Kept kept,string current) {
        if (!UpdateStore.Enabled || !KeptVersion.Enabled) throw new Problem("updatesUnavailable");
        if (Underway(store)) throw new Problem("updatePackage");
        var k = KeptVersion.Verify(kept,store.Install,current);
        string currentChannel = KeptVersion.Channel(KeptVersion.InstalledPath(store),current);
        if (currentChannel == null) throw new Problem("rollbackNoList",current);
        var mine = UpdateManifest.Open(currentChannel,current);
        var theirs = new HashSet<string>(k.Manifest.files.Select(f => UpdateManifest.Local(f.path)),Files.Names);
        var incoming = Directory.Exists(k.Content) ? KeptVersion.Relative(k.Content).ToList() : new List<string>();
        var outgoing = incoming.Where(f => File.Exists(Path.Combine(store.Install,f)))
            .Concat(mine.files.Select(f => UpdateManifest.Local(f.path)).Where(f => !theirs.Contains(f) && File.Exists(Path.Combine(store.Install,f))))
            .Distinct(Files.Names).ToList();
        var r = new SwitchRecord { format = 1, install = store.Install, target = k.Version, from = current, state = "planned",
            incoming = incoming, outgoing = outgoing, targetChannel = k.Channel, fromChannel = currentChannel };
        Save(store,r);
        return r;
    }
    internal static void Drop(UpdateStore store) {
        var r = Load(store);
        if (r != null && r.state == "planned") File.Delete(Journal(store));
    }
    internal static void StartHelper(UpdateStore store,SwitchRecord r) {
        string helper = Path.Combine(store.Helper,ProductNames.Desktop);
        Files.NoLinks(store.Helper);
        Directory.CreateDirectory(store.Helper);
        File.Copy(Process.GetCurrentProcess().MainModule.FileName,helper,true);
        var start = new ProcessStartInfo(helper,"--switch-version \"" + store.Install + "\" " + Process.GetCurrentProcess().Id.ToString(CultureInfo.InvariantCulture) + " " + r.target) {
            UseShellExecute = false, CreateNoWindow = true, WorkingDirectory = Path.GetDirectoryName(helper) };
        start.EnvironmentVariables.Remove("COROQ_UPDATE_TEST");
        Product.Isolate(start);
        Process.Start(start).Dispose();
    }
    internal static int Helper(string expected,int launcher,string target) {
        var store = new UpdateStore(Updater.Root,expected);
        if (!Files.Names.Equals(store.Helper,Product.Base.TrimEnd('\\'))) return 2;
        FolderPath.Install = store.Install;
        string outcome = Run(store,target,launcher,install => Process.Start(new ProcessStartInfo(ProductNames.LauncherIn(install)) { UseShellExecute = false, WorkingDirectory = install }),
            TimeSpan.FromSeconds(Updater.ConfirmSeconds));
        return outcome == "done" ? 0 : 2;
    }

    internal static string Run(UpdateStore store,string target,int launcher,Func<string,Process> start,TimeSpan confirm) {
        var r = Load(store);
        if (r == null || r.state != "planned" || r.target != target) return "nothing";
        Updater.WaitExit(launcher,TimeSpan.FromSeconds(60));
        r = Load(store);
        if (r == null || r.state != "planned" || r.target != target) return "nothing";
        try {
            string into = KeptVersion.FolderOf(store.Install,r.from);
            Files.NoLinks(into);
            if (Directory.Exists(into)) Updater.Retry(Path.GetFileName(into),() => Files.RemoveTree(into,false));
            r.helper = Process.GetCurrentProcess().Id; r.state = "switching"; Save(store,r);
            string main = ProductNames.LauncherIn(store.Install);
            var until = DateTime.UtcNow.AddSeconds(30);
            while (!Updater.Free(main) && DateTime.UtcNow < until) Thread.Sleep(200);
            Move(r,store);
        } catch (Exception e) {
            if (!Diagnostics.Unavailable(e)) throw;
            var locked = e as Updater.LockedFile;
            string reason = locked != null ? "locked:" + locked.File : "switch: " + Files.Reason(e);
            Return(r,store,reason);
            Updater.Restart(start,store.Install);
            return "restored";
        }
        Process started = null;
        try { started = start(store.Install); } catch (Exception e) { if (!(e is System.ComponentModel.Win32Exception || e is IOException)) throw; }
        var deadline = DateTime.UtcNow + confirm;
        string outcome = null;
        while (outcome == null) {
            var now = Load(store);
            if (now != null && now.target == target && (now.state == "confirmed" || now.state == "done")) outcome = "confirmed";
            else if (started == null || started.HasExited && !Confirmed(store,target)) outcome = "exited";
            else if (DateTime.UtcNow > deadline) outcome = "timeout";
            else Thread.Sleep(250);
        }
        if (outcome == "confirmed") { Finish(store,Load(store)); return "done"; }
        Updater.KillTree(started);
        Updater.StopFolder(store.Install);
        Return(r,store,outcome);
        Updater.Restart(start,store.Install);
        return "restored";
    }
    static void Return(SwitchRecord r,UpdateStore store,string reason) {
        try { Undo(r,store,reason); return; } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        Thread.Sleep(1500);
        try { Undo(r,store,reason); }
        catch (Exception e) {
            if (!Diagnostics.Unavailable(e)) throw;
            r.helper = 0;
            try { Save(store,r); } catch (Exception again) { if (!Diagnostics.Unavailable(again)) throw; }
        }
    }
    static bool Confirmed(UpdateStore store,string target) {
        var r = Load(store);
        return r != null && r.target == target && (r.state == "confirmed" || r.state == "done");
    }
    static string Aside(SwitchRecord r,UpdateStore store) { return Path.Combine(KeptVersion.FolderOf(store.Install,r.from),KeptVersion.FilesFolder); }
    static string Source(SwitchRecord r,UpdateStore store) { return Path.Combine(KeptVersion.FolderOf(store.Install,r.target),KeptVersion.FilesFolder); }
    static void Move(SwitchRecord r,UpdateStore store) {
        FileSwap.Forward(store.Install,Aside(r,store),Source(r,store),r.outgoing,r.incoming);
        r.state = "switched"; Save(store,r);
    }
    internal static void Undo(SwitchRecord r,UpdateStore store,string reason) {
        FileSwap.Back(store.Install,Aside(r,store),Source(r,store),r.outgoing,r.incoming);
        string aside = KeptVersion.FolderOf(store.Install,r.from);
        try { if (Directory.Exists(aside) && !Files.Tree(aside).Any(File.Exists)) Files.RemoveTree(aside); }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        r.state = "restored"; r.reason = reason; Save(store,r);
    }
    internal static void Finish(UpdateStore store,SwitchRecord r) {
        if (r == null || (r.state != "confirmed" && r.state != "switched")) return;
        string install = store.Install;
        string left = KeptVersion.FolderOf(install,r.from);
        Files.WriteAtomic(Path.Combine(left,KeptVersion.RecordName),
            Files.Json.Serialize(new KeptRecord { format = 1, version = r.from, channel = r.fromChannel }));
        Files.WriteAtomic(KeptVersion.InstalledPath(store),r.targetChannel);
        try { Files.RemoveTree(KeptVersion.FolderOf(install,r.target)); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        KeptVersion.Leave(store,r.from,r.target);
        r.state = "done"; Save(store,r);
    }
    internal static void Confirm(UpdateStore store,string version) {
        var r = Load(store);
        if (r == null || r.target != version || r.state != "switched") return;
        r.state = "confirmed"; Save(store,r);
        if (!Updater.Alive(r.helper)) Finish(store,r);
    }
    internal static bool Recover(UpdateStore store,string opening) {
        var r = Load(store);
        if (r == null || Updater.Alive(r.helper)) return false;
        if (r.state == "confirmed") { Finish(store,r); return true; }
        if (r.target == opening) {
            if (r.state == "switched") return false;
            if (r.state == "switching") try { Move(r,store); return false; } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        }
        if (r.state == "planned" || r.state == "switching" || r.state == "switched") { Undo(r,store,"interrupted"); return true; }
        return false;
    }
    internal static bool AtWork(UpdateStore store,string opening) {
        var r = Load(store);
        return r != null && (r.state == "switching" || (r.state == "switched" && r.target != opening)) && Updater.Alive(r.helper);
    }
    internal static bool Awaited(UpdateStore store,string opening) {
        var r = Load(store);
        return r != null && r.state == "switched" && r.target == opening && Updater.Alive(r.helper);
    }
    internal static SwitchRecord Notice(UpdateStore store,string current) {
        var r = Load(store);
        if (r == null || r.said) return null;
        bool done = (r.state == "confirmed" || r.state == "done") && r.target == current, restored = r.state == "restored" && r.from == current;
        if (!done && !restored) return null;
        r.said = true;
        Save(store,r);
        return r;
    }
}
}
