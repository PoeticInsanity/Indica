// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Security.Cryptography.X509Certificates;
using System.Text;
using System.Threading;

namespace Coroq {
internal sealed class UpdateRecord {
    internal bool Legacy;
    internal SharedUpdateFile SharedPlan, SharedNotice;
    public int format { get; set; }
    public string tag { get; set; }
    public string from { get; set; }
    public string install { get; set; }
    public string staged { get; set; }
    public string backup { get; set; }
    public string state { get; set; }
    public string reason { get; set; }
    public int helper { get; set; }
    public List<string> replaced { get; set; }
    public List<string> added { get; set; }
    public List<string> removed { get; set; }
    public string installer { get; set; }
    public UpdateRecord() { format = 1; replaced = new List<string>(); added = new List<string>(); removed = new List<string>(); }
}

internal static class Updater {
    internal const int ConfirmSeconds = 90;
    internal static string RootForTests;
    internal static string Root {
        get {
            if (RootForTests != null) return RootForTests;
            string local = Product.Local;
            if (String.IsNullOrEmpty(local)) local = Path.GetTempPath();
            return Path.Combine(local,"Indica","updates");
        }
    }
    internal static readonly string[] Programs = ProductNames.Programs;

    internal static string HashFile(string path) { using (var s = File.OpenRead(path)) return Files.Hash(s); }

    internal static List<string> Shipped(string install) {
        var list = new List<string>();
        try {
            string path = ProductNames.FileListIn(install);
            if (path == null) return list;
            var data = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path,Encoding.UTF8));
            object files;
            if (data == null || !data.TryGetValue("files",out files) || !(files is System.Collections.ArrayList)) return list;
            foreach (var entry in (System.Collections.ArrayList)files) {
                var name = entry as string;
                if (name != null && name != Path.GetFileName(path) && UpdateManifest.SafePath(name)) list.Add(UpdateManifest.Local(name));
            }
        } catch (Exception e) { if (!(e is ArgumentException || e is InvalidOperationException || Diagnostics.Unavailable(e))) throw; }
        return list;
    }

    internal static int LockedRetries = 20;
    internal const int JournalTries = 8;
    internal sealed class LockedFile : IOException {
        internal readonly string File;
        internal LockedFile(string file,Exception inner) : base(file,inner) { File = file; }
    }
    internal static void Retry(string file,Action action,int most = Int32.MaxValue) {
        for (int attempt = 0; ; attempt++) {
            try { action(); return; }
            catch (Exception e) {
                if (!(e is IOException || e is UnauthorizedAccessException) || e is FileNotFoundException || e is DirectoryNotFoundException || Files.DiskFull(e)) throw;
                if (attempt + 1 >= Math.Min(most,LockedRetries)) throw new LockedFile(file,e);
                Thread.Sleep(500);
            }
        }
    }
    internal static Func<string,long> FreeSpace = FormerFolders.Free;
    internal static Problem NoRoom(string folder,long need) {
        return new Problem("updateNoRoom",FormerFolders.Drive(folder),(need + (1 << 20) - 1) >> 20,Math.Max(0,FreeSpace(folder)) >> 20);
    }
    internal static void Room(string folder,long bytes) {
        long need = bytes + FormerFolders.Margin, have = FreeSpace(folder);
        if (have >= 0 && have < need) throw NoRoom(folder,need);
    }

    internal static bool Writable(string install) {
        try { Files.Probe(install,"updateFolderUnwritable"); return true; } catch (Problem) { return false; }
    }

    internal const string IncomingName = ".indica-incoming";
    internal static string Incoming(string install) { return Path.Combine(install,IncomingName); }
    static string Carry(string from,string to) {
        using (var input = new FileStream(from,FileMode.Open,FileAccess.Read,FileShare.Read))
        using (var output = new FileStream(to,FileMode.Create,FileAccess.Write,FileShare.None)) {
            string sha = Files.Hash(input,output);
            output.Flush(true);
            return sha;
        }
    }
    static List<string> Bring(UpdateRecord r,UpdateStore store,bool resumed) {
        string version = r.tag.Substring(1), text = KeptVersion.Channel(Path.Combine(store.Folder(r.tag),KeptVersion.StagedName),version);
        if (text == null) throw new Problem("updateDamaged");
        var changed = new HashSet<string>(r.replaced.Concat(r.added),Files.Names);
        var fresh = new List<UpdateFile>();
        foreach (var f in UpdateManifest.Open(text,version).files) {
            string name = UpdateManifest.Local(f.path);
            var here = new FileInfo(Path.Combine(r.install,name));
            if (resumed && here.Exists && here.Length == f.size && HashFile(here.FullName) == f.sha256) continue;
            if (File.Exists(Path.Combine(r.staged,name))) { fresh.Add(f); continue; }
            if (resumed || changed.Contains(name) || !here.Exists || here.Length != f.size) throw new Problem("updateDamaged");
        }
        if (resumed && fresh.Count == 0) return new List<string>();
        string incoming = Incoming(r.install);
        Files.NoLinks(incoming);
        Retry(IncomingName,() => Files.RemoveTree(incoming,false));
        long bytes = fresh.Sum(f => f.size);
        Room(r.install,bytes);
        foreach (var f in fresh) {
            string name = UpdateManifest.Local(f.path), to = Path.Combine(incoming,name), sha = null;
            Directory.CreateDirectory(Path.GetDirectoryName(to));
            try { Retry(name,() => sha = Carry(Path.Combine(r.staged,name),to)); }
            catch (IOException e) { if (Files.DiskFull(e)) throw NoRoom(r.install,bytes); throw; }
            if (sha != f.sha256) throw new Problem("updateDamaged");
        }
        return fresh.Select(f => UpdateManifest.Local(f.path)).ToList();
    }
    static void SwapIn(UpdateRecord r,UpdateStore store,List<string> fresh) {
        FileSwap.Forward(r.install,r.backup,Incoming(r.install),r.replaced.Where(f => fresh.Contains(f,Files.Names)).Concat(r.removed).ToList(),fresh);
        r.state = "applied"; store.Save(r);
    }
    internal static void Apply(UpdateRecord r,UpdateStore store) {
        store.Require(r);
        if (r.Legacy || r.installer != null || store.Ready(r.tag) == null) throw new Problem("updatePackage");
        var fresh = Bring(r,store,false);
        r.replaced = fresh.Where(f => File.Exists(Path.Combine(r.install,f))).ToList();
        r.added = fresh.Except(r.replaced).ToList();
        r.removed = r.removed.Where(f => File.Exists(Path.Combine(r.install,f)) && !fresh.Contains(f,Files.Names)).ToList();
        Retry(Path.GetFileName(r.backup),() => Files.RemoveTree(r.backup,false));
        r.state = "applying"; store.Save(r);
        SwapIn(r,store,fresh);
    }
    internal static void Rollback(UpdateRecord r,UpdateStore store,string reason) {
        store.Require(r);
        if (!r.Legacy && r.state != "applying") { r.state = "applying"; store.Save(r); }
        FileSwap.Back(r.install,r.backup,Incoming(r.install),r.replaced.Concat(r.removed).ToList(),r.replaced.Concat(r.added).ToList());
        r.state = "rolledback"; r.reason = reason; store.Save(r);
        Clear(r);
    }
    static void Clear(UpdateRecord r) {
        foreach (string folder in new[]{ r.backup,Incoming(r.install) })
            try { if (folder != null) Files.RemoveTree(folder); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
    }
    static void Commit(UpdateRecord r,UpdateStore store) {
        if (r == null || r.Legacy) throw new Problem("updatePackage");
        store.Require(r);
        try { KeptVersion.Keep(r,store); } catch (Exception e) { if (!(Diagnostics.Unavailable(e) || e is ArgumentException)) throw; }
        Clear(r);
        try { KeptVersion.Promote(store,r.tag); } catch (Exception e) { if (!(Diagnostics.Unavailable(e) || e is ArgumentException)) throw; }
        r.state = "done"; store.Save(r);
        try { string folder = store.Folder(r.tag); if (Directory.Exists(folder)) Directory.Delete(folder,true); } catch (IOException) {} catch (UnauthorizedAccessException) {}
    }
    internal static void Confirm(UpdateStore store,string version) {
        var r = store.Pending();
        if (r == null || r.tag != "v" + version) return;
        if (r.state == "staged" && r.installer != null) { Commit(r,store); return; }
        if (r.state == "applied") { r.state = "confirmed"; store.Save(r); }
        if (r.state == "confirmed" && !r.Legacy && !Alive(r.helper)) Commit(r,store);
    }
    const string Opening = "opening";
    internal static bool RecoverIfInterrupted(UpdateStore store,string opening,bool window = false) {
        var r = store.Pending();
        if (r == null || (r.state != "applying" && r.state != "applied" && r.state != "confirmed") || Alive(r.helper)) return false;
        bool applied = r.tag == "v" + opening;
        if (applied && r.state == "confirmed") return false;
        if (applied && UpdateStore.Resume && r.state == "applied") {
            if (!window || r.Legacy) return false;
            if (r.reason != Opening) { r.reason = Opening; store.Save(r); return false; }
            Say("Indica " + IndicaUpdate.Display(opening) + " closed before its window at its last start; Indica " + IndicaUpdate.Display(r.from) + " is put back");
            Rollback(r,store,"exited");
            return true;
        }
        if (applied && UpdateStore.Resume && !r.Legacy) {
            try {
                SwapIn(r,store,Bring(r,store,true));
                Say("the update to Indica " + IndicaUpdate.Display(opening) + ", cut short, was completed");
                return false;
            } catch (Exception e) {
                if (!Diagnostics.Unavailable(e)) throw;
                Say("the update to Indica " + IndicaUpdate.Display(opening) + ", cut short, could not be completed (" + Files.Reason(e) + "); Indica " + IndicaUpdate.Display(r.from) + " is put back");
            }
        } else if (!applied && r.from != opening) {
            Say("the update to Indica " + IndicaUpdate.Display(r.tag.Substring(1)) + ", cut short, is dropped: Indica " + IndicaUpdate.Display(opening) + " was installed since");
            r.state = "done"; store.Save(r);
            Clear(r);
            return false;
        }
        Rollback(r,store,"interrupted");
        return true;
    }
    internal static bool Alive(int pid) { return ProcessTree.Helper(pid); }
    internal static bool AtWork(UpdateStore store,string opening) {
        var r = store.Pending();
        if (r != null && (r.state == "staged" || r.state == "applying" || (r.state == "applied" && r.tag != "v" + opening)) && Alive(r.helper)) return true;
        return VersionSwitch.AtWork(store,opening);
    }
    internal static bool Awaited(UpdateStore store,string opening) {
        var r = store.Pending();
        return (r != null && r.state == "applied" && r.tag == "v" + opening && Alive(r.helper)) || VersionSwitch.Awaited(store,opening);
    }

    internal static bool PutBack(UpdateStore store,string opening) {
        var r = store.Load();
        var s = VersionSwitch.Load(store);
        return (r != null && r.state == "rolledback" && r.tag == "v" + opening) || (s != null && s.state == "restored" && s.target == opening);
    }

    static string Reason(Exception e) {
        var locked = e as LockedFile;
        if (locked != null) return "locked:" + locked.File;
        var p = e as Problem;
        if (p != null && p.Message == "updateDamaged") return "damaged";
        if (p != null && p.Message == "updateNoRoom") return "room:" + String.Join("|",p.Args.Select(a => Convert.ToString(a,CultureInfo.InvariantCulture)));
        return "apply: " + Files.Reason(e);
    }
    internal static string Held(string install) {
        var programs = new[]{ ProductNames.Launcher,ProductNames.Desktop }.Concat(Product.EngineNames.Select(n => Path.Combine("native",n))).ToList();
        var until = DateTime.UtcNow.AddSeconds(HeldSeconds);
        while (true) {
            string held = programs.FirstOrDefault(f => !Free(Path.Combine(install,f)));
            if (held == null || DateTime.UtcNow > until) return held;
            Thread.Sleep(200);
        }
    }
    internal static int HeldSeconds = 30;
    internal static TimeSpan Settle = TimeSpan.FromSeconds(20);
    static void Undo(UpdateRecord r,UpdateStore store,string reason) {
        try { Rollback(r,store,reason); return; } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        Thread.Sleep(1500);
        try { Rollback(r,store,reason); }
        catch (Exception e) {
            if (!Diagnostics.Unavailable(e)) throw;
            Say("could not be undone here (" + Files.Reason(e) + "); the launcher does it at its next start");
            Leave(r,store);
        }
    }
    static void Leave(UpdateRecord r,UpdateStore store) {
        r.helper = 0;
        try { store.Save(r); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
    }
    internal static string Run(UpdateStore store,string tag,int launcher,Func<string,Process> start,TimeSpan confirm) {
        var r = store.Ready(tag);
        if (r == null || r.installer != null) {
            if (launcher > 0) { WaitExit(launcher,TimeSpan.FromSeconds(60)); Restart(start,store.Install); }
            return "nothing";
        }
        try {
            r.helper = Process.GetCurrentProcess().Id; r.reason = null; store.Save(r);
            WaitExit(launcher,TimeSpan.FromSeconds(60));
            string held = Held(r.install);
            if (held != null) throw new LockedFile(held,null);
            Apply(r,store);
        } catch (Exception e) {
            if (!Diagnostics.Unavailable(e)) throw;
            string reason = Reason(e);
            Say("Indica " + IndicaUpdate.Display(tag.Substring(1)) + " was not installed (" + reason + ")");
            bool untouched = r.state == "staged";
            if (untouched) {
                r.reason = reason;
                if (reason == "damaged") r.state = "rolledback";
                Leave(r,store);
                Clear(r);
            } else Undo(r,store,reason);
            Restart(start,r.install);
            return untouched ? "untouched" : "rolledback";
        }
        Process started = null;
        try { started = start(r.install); } catch (Exception e) { if (!(e is System.ComponentModel.Win32Exception || e is IOException)) throw; }
        string outcome = Watch(started,store,tag,confirm);
        if (outcome == "confirmed") {
            var now = store.Load();
            try { if (now == null || now.state != "done") Commit(r,store); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; Leave(r,store); }
            return outcome;
        }
        Say("Indica " + IndicaUpdate.Display(tag.Substring(1)) + " did not open (" + outcome + "); Indica " + IndicaUpdate.Display(r.from) + " is put back");
        KillTree(started);
        StopFolder(r.install);
        Undo(r,store,outcome);
        Restart(start,r.install);
        return "rolledback";
    }
    static string Watch(Process started,UpdateStore store,string tag,TimeSpan confirm) {
        if (started == null) return "exited";
        var deadline = DateTime.UtcNow + confirm;
        DateTime? opened = null;
        while (true) {
            bool gone = started.HasExited;
            if (Confirmed(store,tag)) {
                if (gone) return started.ExitCode == 0 ? "confirmed" : "exited";
                if (opened == null) opened = DateTime.UtcNow;
                if (DateTime.UtcNow - opened.Value >= Settle) return "confirmed";
            } else if (gone) return "exited";
            else if (DateTime.UtcNow > deadline) return "timeout";
            Thread.Sleep(250);
        }
    }
    static bool Confirmed(UpdateStore store,string tag) { var r = store.Load(); return r != null && r.tag == tag && (r.state == "confirmed" || r.state == "done"); }
    internal static void Restart(Func<string,Process> start,string install) {
        try { var p = start(install); if (p != null) p.Dispose(); } catch (Exception e) { if (!(e is System.ComponentModel.Win32Exception || e is IOException)) throw; }
    }
    internal static void WaitExit(int pid,TimeSpan limit) {
        if (pid <= 0) return;
        try { using (var p = Process.GetProcessById(pid)) p.WaitForExit((int)limit.TotalMilliseconds); } catch (ArgumentException) {} catch (InvalidOperationException) {}
    }
    internal static bool Free(string file) {
        if (!File.Exists(file)) return true;
        try { using (new FileStream(file,FileMode.Open,FileAccess.ReadWrite,FileShare.None)) return true; }
        catch (FileNotFoundException) { return true; }
        catch (IOException) { return false; } catch (UnauthorizedAccessException) { return (File.GetAttributes(file) & FileAttributes.ReadOnly) != 0; }
    }
    internal static void KillTree(Process p) {
        ProcessTree.Quit(p,Product.EngineNames,ProcessTree.QuitWait,Say);
        ProcessTree.Kill(p,10000);
    }
    internal static void Say(string line) { if (Diagnostics.Enabled && !UpdateSource.TestRun) Diagnostics.LauncherLog(LogFiles.Folder,"Update: " + line); }
    internal static void StopFolder(string install) {
        string root = Path.GetFullPath(install).TrimEnd('\\');
        foreach (var engine in Product.EngineNames) ProcessTree.QuitFile(Path.Combine(root,"native",engine),ProcessTree.QuitWait,Say);
        foreach (var file in ProductNames.Programs)
            ProcessTree.StopFile(Path.Combine(root,file),10000);
    }

    internal static int Helper(string expected,int launcher,string tag) {
        var store = new UpdateStore(Root,expected);
        if (!Files.Names.Equals(store.Helper,Product.Base.TrimEnd('\\'))) return 2;
        FolderPath.Install = store.Install;
        string outcome = Run(store,tag,launcher,install => Process.Start(new ProcessStartInfo(ProductNames.LauncherIn(install)) { UseShellExecute = false, WorkingDirectory = install }),
            TimeSpan.FromSeconds(ConfirmSeconds));
        return outcome == "confirmed" ? 0 : 2;
    }

    internal static string Signer(string path) { return Authenticode.Signer(path); }
}

internal static class ProcessTree {
    const int Terminate = 0x0001, QueryLimited = 0x1000, Synchronize = 0x00100000;
    const uint WaitTimeout = 0x102;
    [StructLayout(LayoutKind.Sequential,CharSet = CharSet.Unicode)]
    struct Entry {
        public int size, usage, id; public IntPtr heap; public int module, threads, parent, priority, flags;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst = 260)] public string exe;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct Basic { public IntPtr status, peb, affinity, priority, id, parent; }
    [DllImport("kernel32.dll",SetLastError = true)] static extern IntPtr CreateToolhelp32Snapshot(int flags,int id);
    [DllImport("kernel32.dll",CharSet = CharSet.Unicode)] static extern bool Process32FirstW(IntPtr snapshot,ref Entry entry);
    [DllImport("kernel32.dll",CharSet = CharSet.Unicode)] static extern bool Process32NextW(IntPtr snapshot,ref Entry entry);
    [DllImport("kernel32.dll",SetLastError = true)] static extern IntPtr OpenProcess(int access,bool inherit,int id);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
    [DllImport("kernel32.dll")] static extern bool GetProcessTimes(IntPtr process,out long created,out long exited,out long kernel,out long user);
    [DllImport("kernel32.dll")] static extern bool TerminateProcess(IntPtr process,uint code);
    [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(IntPtr handle,uint milliseconds);
    [DllImport("kernel32.dll",CharSet = CharSet.Unicode)] static extern bool QueryFullProcessImageNameW(IntPtr process,int flags,StringBuilder name,ref int size);
    [DllImport("ntdll.dll")] static extern int NtQueryInformationProcess(IntPtr process,int infoClass,ref Basic info,int size,out int returned);

    sealed class Held { internal int Id; internal IntPtr Handle; internal long Created; }
    static long Created(IntPtr handle) {
        long created, exited, kernel, user;
        return GetProcessTimes(handle,out created,out exited,out kernel,out user) ? created : -1;
    }
    static List<KeyValuePair<int,int>> Snapshot() {
        var all = new List<KeyValuePair<int,int>>();
        IntPtr snapshot = CreateToolhelp32Snapshot(2,0);
        if (snapshot == IntPtr.Zero || snapshot == new IntPtr(-1)) return all;
        try {
            var e = new Entry { size = Marshal.SizeOf(typeof(Entry)) };
            for (bool more = Process32FirstW(snapshot,ref e); more; more = Process32NextW(snapshot,ref e)) all.Add(new KeyValuePair<int,int>(e.id,e.parent));
        } finally { CloseHandle(snapshot); }
        return all;
    }
    static List<Held> Descendants(IntPtr root,int rootId) {
        var found = new List<Held>();
        long rootCreated = Created(root);
        if (rootCreated < 0) return found;
        var all = Snapshot();
        var parents = new Queue<Held>(); parents.Enqueue(new Held { Id = rootId, Handle = root, Created = rootCreated });
        var seen = new HashSet<int> { rootId };
        while (parents.Count > 0) {
            var parent = parents.Dequeue();
            foreach (var pair in all) {
                if (pair.Value != parent.Id || seen.Contains(pair.Key)) continue;
                IntPtr h = OpenProcess(Terminate | QueryLimited | Synchronize,false,pair.Key);
                if (h == IntPtr.Zero) continue;
                var info = new Basic(); int returned;
                long created = Created(h);
                bool child = NtQueryInformationProcess(h,0,ref info,Marshal.SizeOf(typeof(Basic)),out returned) == 0 &&
                    info.parent.ToInt64() == parent.Id && created >= parent.Created && WaitForSingleObject(h,0) == WaitTimeout;
                if (!child) { CloseHandle(h); continue; }
                seen.Add(pair.Key);
                var held = new Held { Id = pair.Key, Handle = h, Created = created };
                found.Add(held); parents.Enqueue(held);
            }
        }
        return found;
    }
    internal static bool Helper(int id) {
        const int gone = 87;
        if (id <= 0) return false;
        IntPtr h = OpenProcess(QueryLimited | Synchronize,false,id);
        if (h == IntPtr.Zero) return Marshal.GetLastWin32Error() != gone;
        try {
            if (WaitForSingleObject(h,0) != WaitTimeout) return false;
            string image = Image(h);
            return image == null || (ProductNames.IsDesktop(Path.GetFileName(image)) && Files.Names.Equals(Path.GetFileName(Path.GetDirectoryName(image)),"helper"));
        } finally { CloseHandle(h); }
    }
    internal static List<int> Of(Process root) {
        var tree = Descendants(root.Handle,root.Id);
        foreach (var p in tree) CloseHandle(p.Handle);
        return tree.Select(p => p.Id).ToList();
    }
    internal static void Kill(Process root,int wait) {
        if (root == null) return;
        List<Held> tree = null;
        try {
            if (root.HasExited) return;
            tree = Descendants(root.Handle,root.Id);
            TerminateProcess(root.Handle,1);
            foreach (var p in tree) TerminateProcess(p.Handle,1);
            var until = DateTime.UtcNow.AddMilliseconds(wait);
            root.WaitForExit(wait);
            foreach (var p in tree) WaitForSingleObject(p.Handle,(uint)Math.Max(0,(until - DateTime.UtcNow).TotalMilliseconds));
        } catch (Exception e) { if (!(e is InvalidOperationException || e is System.ComponentModel.Win32Exception)) throw; }
        finally { if (tree != null) foreach (var p in tree) CloseHandle(p.Handle); }
    }
    internal const int QuitWait = 30000;
    // Internal engine<->updater wire protocol names, intentionally preserved (Option A decision; same class as COROQ_* env vars).
    internal static string QuitEvent(int engine) { return @"Local\Coroq-Quit-" + engine.ToString(CultureInfo.InvariantCulture); }
    internal static string SkipShadersEvent(int engine) { return @"Local\Coroq-SkipShaders-" + engine.ToString(CultureInfo.InvariantCulture); }
    internal static int SkipShaders(Process root,string[] names) {
        if (root == null) return 0;
        List<Held> tree = null;
        int set = 0;
        try {
            if (root.HasExited) return 0;
            tree = Descendants(root.Handle,root.Id);
            foreach (var h in tree) {
                string image = Image(h.Handle);
                if (image == null || !names.Any(n => Files.Names.Equals(Path.GetFileName(image),n))) continue;
                EventWaitHandle skip;
                try {
                    if (EventWaitHandle.TryOpenExisting(SkipShadersEvent(h.Id),System.Security.AccessControl.EventWaitHandleRights.Modify,out skip))
                        using (skip) { skip.Set(); set++; }
                } catch (Exception e) { if (!(e is UnauthorizedAccessException || e is IOException)) throw; }
            }
        } catch (Exception e) {
            if (!(e is InvalidOperationException || e is System.ComponentModel.Win32Exception)) throw;
        } finally { if (tree != null) foreach (var p in tree) CloseHandle(p.Handle); }
        return set;
    }
    static string Image(IntPtr handle) {
        var name = new StringBuilder(1024); int size = name.Capacity;
        return QueryFullProcessImageNameW(handle,0,name,ref size) ? name.ToString(0,size) : null;
    }
    static bool Runs(IntPtr handle,string path) {
        string image = Image(handle);
        if (image == null || Files.Names.Equals(image,path)) return image != null;
        string folder = Confined.FinalFolder(Path.GetDirectoryName(path));
        return folder != null && Files.Names.Equals(image,Path.Combine(folder,Path.GetFileName(path)));
    }
    static string Ask(int id) {
        try {
            System.Threading.EventWaitHandle quit;
            if (System.Threading.EventWaitHandle.TryOpenExisting(QuitEvent(id),System.Security.AccessControl.EventWaitHandleRights.Modify,out quit))
                using (quit) { quit.Set(); return "quit event"; }
        } catch (Exception e) { if (!(e is UnauthorizedAccessException || e is IOException)) throw; }
        try { using (var p = Process.GetProcessById(id)) if (p.CloseMainWindow()) return "window close"; }
        catch (Exception e) { if (!(e is ArgumentException || e is InvalidOperationException || e is System.ComponentModel.Win32Exception)) throw; }
        return null;
    }
    static string Quit(List<Held> engines,int wait,Action<string> say) {
        var asked = new List<Held>();
        foreach (var e in engines) {
            string how = Ask(e.Id);
            if (how == null) continue;
            asked.Add(e);
            say("Asked the engine (process " + e.Id.ToString(CultureInfo.InvariantCulture) + ") to quit: " + how);
        }
        if (asked.Count == 0) return "none";
        var started = DateTime.UtcNow;
        var until = started.AddMilliseconds(wait);
        foreach (var e in asked) WaitForSingleObject(e.Handle,(uint)Math.Max(0,(until - DateTime.UtcNow).TotalMilliseconds));
        var left = asked.Where(e => WaitForSingleObject(e.Handle,0) == WaitTimeout).ToList();
        if (left.Count == 0) {
            say("The engine ended " + (DateTime.UtcNow - started).TotalSeconds.ToString("0.0",CultureInfo.InvariantCulture) + " s after the quit request");
            return "quit";
        }
        say("The engine did not end within " + (wait / 1000).ToString(CultureInfo.InvariantCulture) + " s of the quit request; ended");
        foreach (var e in left) TerminateProcess(e.Handle,1);
        foreach (var e in left) WaitForSingleObject(e.Handle,5000);
        return "killed";
    }
    internal static string Quit(Process root,string[] names,int wait,Action<string> say) {
        if (root == null) return "none";
        List<Held> tree = null;
        try {
            if (root.HasExited) return "none";
            tree = Descendants(root.Handle,root.Id);
            var all = new List<Held> { new Held { Id = root.Id, Handle = root.Handle } };
            all.AddRange(tree);
            var engines = all.Where(h => { string image = Image(h.Handle); return image != null && names.Any(n => Files.Names.Equals(Path.GetFileName(image),n)); }).ToList();
            return Quit(engines,wait,say);
        } catch (Exception e) {
            if (!(e is InvalidOperationException || e is System.ComponentModel.Win32Exception)) throw;
            return "none";
        } finally { if (tree != null) foreach (var p in tree) CloseHandle(p.Handle); }
    }
    internal static string QuitFile(string path,int wait,Action<string> say) {
        var held = new List<Held>();
        try {
            int self;
            using (var me = Process.GetCurrentProcess()) self = me.Id;
            var ids = new List<int>();
            foreach (var p in Process.GetProcessesByName(Path.GetFileNameWithoutExtension(path))) { ids.Add(p.Id); p.Dispose(); }
            foreach (int id in ids) {
                if (id == self) continue;
                IntPtr h = OpenProcess(Terminate | QueryLimited | Synchronize,false,id);
                if (h == IntPtr.Zero) continue;
                if (Runs(h,path) && WaitForSingleObject(h,0) == WaitTimeout) held.Add(new Held { Id = id, Handle = h });
                else CloseHandle(h);
            }
            return Quit(held,wait,say);
        } finally { foreach (var h in held) CloseHandle(h.Handle); }
    }
    internal static void StopFile(string path,int wait) {
        int self;
        using (var me = Process.GetCurrentProcess()) self = me.Id;
        var ids = new List<int>();
        foreach (var p in Process.GetProcessesByName(Path.GetFileNameWithoutExtension(path))) { ids.Add(p.Id); p.Dispose(); }
        foreach (int id in ids) {
            if (id == self) continue;
            IntPtr h = OpenProcess(Terminate | QueryLimited | Synchronize,false,id);
            if (h == IntPtr.Zero) continue;
            try {
                if (Runs(h,path)) {
                    TerminateProcess(h,1);
                    WaitForSingleObject(h,(uint)Math.Max(0,wait));
                }
            } finally { CloseHandle(h); }
        }
    }
}
}
