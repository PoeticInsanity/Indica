// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Security.Cryptography;
using System.Security.Cryptography.X509Certificates;
using System.Text;
using System.Web.Script.Serialization;
using Microsoft.Win32;

namespace Coroq {
internal sealed class Payload {
    public string version { get; set; }
    public string sha256 { get; set; }
    public long size { get; set; }
    public long installed_bytes { get; set; }
    internal string Path;
    const string ExeName = "Indica.Payload.exe", JsonName = "Indica.Payload.json";
    internal const string Unpacked = "Indica-Setup.exe";

    internal static Payload Find(string given) {
        var assembly = Assembly.GetExecutingAssembly();
        using (var stream = assembly.GetManifestResourceStream(JsonName)) {
            if (stream != null) using (var reader = new StreamReader(stream)) return new JavaScriptSerializer().Deserialize<Payload>(reader.ReadToEnd());
        }
        if (String.IsNullOrEmpty(given) || !File.Exists(given)) return null;
        string json = System.IO.Path.ChangeExtension(given,".json");
        var p = File.Exists(json) ? new JavaScriptSerializer().Deserialize<Payload>(File.ReadAllText(json)) : new Payload();
        p.Path = given;
        if (p.size == 0) p.size = new FileInfo(given).Length;
        return p;
    }
    internal bool Embedded { get { return Path == null; } }
    internal string Extract(string folder,Action<int> progress) {
        string target = System.IO.Path.Combine(folder,Unpacked);
        if (Embedded) {
            using (var source = Assembly.GetExecutingAssembly().GetManifestResourceStream(ExeName))
            using (var dest = new FileStream(target,FileMode.CreateNew,FileAccess.Write,FileShare.None)) {
                var buffer = new byte[1 << 20]; long done = 0; int n;
                while ((n = source.Read(buffer,0,buffer.Length)) > 0) {
                    dest.Write(buffer,0,n); done += n;
                    if (size > 0) progress((int)(done * 100 / size));
                }
                dest.Flush(true);
            }
        } else File.Copy(Path,target);
        if (!String.IsNullOrEmpty(sha256) && !String.Equals(Hash(target),sha256,StringComparison.OrdinalIgnoreCase))
            throw new SetupProblem("failPayload",ProductNames.LatestShown);
        string mine = Signer(Assembly.GetExecutingAssembly().Location);
        if (mine != null && Signer(target) != mine) throw new SetupProblem("failPayload",ProductNames.LatestShown);
        return target;
    }
    static string Hash(string file) {
        using (var sha = SHA256.Create()) using (var s = File.OpenRead(file))
            return BitConverter.ToString(sha.ComputeHash(s)).Replace("-","").ToLowerInvariant();
    }
    internal static string Signer(string file) {
        return Authenticode.Signer(file);
    }
}

internal sealed class SetupProblem : Exception {
    internal readonly object[] Args;
    internal SetupProblem(string key,params object[] args) : base(key) { Args = args; }
}

internal sealed class Installed {
    internal string Location, Version, Entry = WindowsEntry.Own;
    internal bool AllUsers, Uncertain, Unknown;
    internal string Uninstaller { get { return WindowsEntry.Uninstaller(Location,Entry); } }
    internal void Forget() {
        if (SetupRegistry.TestMode) { SetupRegistry.RemoveEntries(Location); return; }
        WindowsEntry.Forget(AllUsers ? Registry.LocalMachine : Registry.CurrentUser,AllUsers ? Registry.CurrentUser : Registry.LocalMachine,Location);
    }

    [System.Runtime.InteropServices.DllImport("kernel32.dll",SetLastError = true)] static extern IntPtr OpenProcess(int access,bool inherit,int id);
    [System.Runtime.InteropServices.DllImport("kernel32.dll",CharSet = System.Runtime.InteropServices.CharSet.Unicode,SetLastError = true)]
    static extern bool QueryFullProcessImageNameW(IntPtr process,int flags,StringBuilder name,ref int size);
    [System.Runtime.InteropServices.DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
    static readonly string[] Programs = ProductNames.Programs.Select(p => Path.GetFileNameWithoutExtension(p)).Distinct(StringComparer.OrdinalIgnoreCase).ToArray();
    internal List<Process> Running() {
        var found = new List<Process>();
        string prefix = Location + "\\";
        foreach (var name in Programs)
            foreach (var p in Process.GetProcessesByName(name)) {
                string path = ImagePath(p.Id);
                if (path != null && path.StartsWith(prefix,StringComparison.OrdinalIgnoreCase)) found.Add(p); else p.Dispose();
            }
        return found;
    }
    internal static Func<bool> Playing = () => {
        bool found = false;
        try {
            foreach (var name in Programs.Where(p => p.StartsWith(ProductNames.Id + "-engine",StringComparison.OrdinalIgnoreCase)))
                foreach (var p in Process.GetProcessesByName(name)) { found = true; p.Dispose(); }
        } catch (Exception e) {
            if (!(e is InvalidOperationException || e is System.ComponentModel.Win32Exception)) throw;
            return true;
        }
        return found;
    };
    static string ImagePath(int id) {
        IntPtr handle = OpenProcess(0x1000,false,id);
        if (handle == IntPtr.Zero) return null;
        try {
            var name = new StringBuilder(1024); int size = name.Capacity;
            return QueryFullProcessImageNameW(handle,0,name,ref size) ? name.ToString(0,size) : null;
        } finally { CloseHandle(handle); }
    }
    delegate bool EachWindow(IntPtr window,IntPtr state);
    [System.Runtime.InteropServices.DllImport("user32.dll")] static extern bool EnumWindows(EachWindow each,IntPtr state);
    [System.Runtime.InteropServices.DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr window,out int process);
    [System.Runtime.InteropServices.DllImport("user32.dll",CharSet = System.Runtime.InteropServices.CharSet.Unicode)] static extern int GetWindowTextW(IntPtr window,StringBuilder text,int size);
    [System.Runtime.InteropServices.DllImport("user32.dll")] static extern bool PostMessageW(IntPtr window,int message,IntPtr w,IntPtr l);
    static void CloseHiddenWindow(Process process) {
        const int Close = 0x0010;
        EnumWindows((window,state) => {
            int owner;
            GetWindowThreadProcessId(window,out owner);
            var title = new StringBuilder(64);
            if (owner == process.Id && GetWindowTextW(window,title,title.Capacity) > 0 && title.ToString() == ProductNames.Product) PostMessageW(window,Close,IntPtr.Zero,IntPtr.Zero);
            return true;
        },IntPtr.Zero);
    }
    static bool IsCommand(Process process) { return String.Equals(process.ProcessName,"coroq-cli",StringComparison.OrdinalIgnoreCase); }
    static bool End(Process process) {
        try { if (!process.HasExited) process.Kill(); }
        catch (InvalidOperationException) {} catch (System.ComponentModel.Win32Exception) {}
        return process.WaitForExit(5000);
    }

    internal static bool Close(List<Process> running) {
        try {
            if (Environment.GetEnvironmentVariable("COROQ_SETUP_GRACEFUL") == "0")
                return running.Count == 0;
            foreach (var p in running)
                if (!p.HasExited && ProductNames.IsDesktop(p.ProcessName + ".exe")) {
                    if (!p.CloseMainWindow()) CloseHiddenWindow(p);
                }
            var until = DateTime.UtcNow.AddSeconds(20);
            foreach (var p in running.Where(p => !IsCommand(p)))
                if (!p.WaitForExit((int)Math.Max(0,(until - DateTime.UtcNow).TotalMilliseconds))) return false;
            return running.Where(IsCommand).ToList().All(End);
        } catch (Exception e) {
            if (!(e is InvalidOperationException || e is System.ComponentModel.Win32Exception)) throw;
            return false;
        } finally { foreach (var p in running) p.Dispose(); }
    }

    internal static void PrepareUpgrade(string folder,Func<List<Process>,bool> close,bool worker = false) {
        var target = new Installed { Location = Path.GetFullPath(folder).TrimEnd('\\') };
        if (!close(target.Running())) throw new SetupProblem("failInUse");
        target.RequireStopped();
        if (!worker && ProfileChecks) RequireIdleProfile();
    }

    internal void RequireStopped() {
        var remaining = Running();
        foreach (var p in remaining) p.Dispose();
        if (remaining.Count != 0) throw new SetupProblem("failInUse");
    }

    internal static bool ProfileChecks { get { return Environment.GetEnvironmentVariable("COROQ_SETUP_LEDGER") != "0"; } }
    internal static string ProfileHome { get { return Path.Combine(SetupPlaces.Roaming,ProductNames.Product); } }

    internal static string[] LockFolders() {
        string temp = SetupPlaces.TestMode ? SetupPlaces.Local : Path.GetTempPath();
        string name = ProductNames.Product;
        return new[]{ Path.Combine(SetupPlaces.Roaming,name),Path.Combine(SetupPlaces.Local,name,"settings"),Path.Combine(temp,name) }
            .Distinct(StringComparer.OrdinalIgnoreCase).ToArray();
    }

    internal static void RequireIdleProfile() {
        if (ProfileChecks && LockFolders().Any(ProfileFile.Held)) throw new SetupProblem("failOtherCopy");
    }

    internal static Installed Resolve(string scope,string target,string origin,Installed user,Installed machine) {
        if (user != null && machine != null && Environment.GetEnvironmentVariable("COROQ_SETUP_SCOPE") == "0")
            throw new SetupProblem("failInUse");
        bool? wantAll = scope == null ? (bool?)null : String.Equals(scope,"machine",StringComparison.OrdinalIgnoreCase) ? true :
            String.Equals(scope,"user",StringComparison.OrdinalIgnoreCase) ? false : (bool?)null;
        if (scope != null && !wantAll.HasValue) throw new SetupProblem("failInUse");
        if ((scope == null) != (target == null) || (origin == null && target == null))
            throw new SetupProblem("failInUse");
        Func<string,string> full = path => Path.GetFullPath(path).TrimEnd('\\');
        var matches = new[]{ user, machine }.Where(item => item != null &&
            (target == null || String.Equals(full(target),full(item.Location),StringComparison.OrdinalIgnoreCase)) &&
            (origin == null || String.Equals(full(origin),full(item.Location),StringComparison.OrdinalIgnoreCase))).ToArray();
        if (matches.Length != 1 || (wantAll.HasValue && matches[0].AllUsers != wantAll.Value))
            throw new SetupProblem("failInUse");
        return matches[0];
    }

    static bool Expected(Exception e) { return e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException; }
    static bool SameFolder(string a,string b) { return String.Equals((a ?? "").TrimEnd('\\'),(b ?? "").TrimEnd('\\'),StringComparison.OrdinalIgnoreCase); }

    internal static string MarkerVersion(string folder) {
        try {
            string path = Path.Combine(folder,ProductNames.Marker + "version");
            if (!File.Exists(path)) return null;
            string text = File.ReadAllText(path,Encoding.UTF8).Trim();
            return text.Length == 0 || text.Length > 64 ? null : text;
        } catch (Exception e) { if (!Expected(e)) throw; return null; }
    }
    internal static bool HasCore(string folder) { return WindowsEntry.HasMarkerFiles(folder); }
    internal static bool HasMarkers(string folder) {
        if (!Directory.Exists(folder)) return false;
        if (HasCore(folder)) return true;
        try {
            if (File.Exists(Path.Combine(folder,ProductNames.FileList))) return true;
            return Directory.EnumerateFiles(folder,ProductNames.Marker + "*").Any();
        } catch (Exception e) { if (!Expected(e)) throw; return false; }
    }
    internal static bool IsEmptyOrMissing(string folder) {
        try { return !Directory.Exists(folder) || !Directory.EnumerateFileSystemEntries(folder).Any(); }
        catch (Exception e) { if (!Expected(e)) throw; return false; }
    }

    static Installed FromEntry(WindowsEntry entry,bool allUsers) {
        bool core = HasCore(entry.Folder);
        bool own = String.Equals(entry.Name,WindowsEntry.Own,StringComparison.OrdinalIgnoreCase);
        string version = String.IsNullOrEmpty(entry.Version) || entry.Version == "?" ? MarkerVersion(entry.Folder) : entry.Version;
        if (String.IsNullOrEmpty(version)) version = "?";
        return new Installed {
            Location = entry.Folder.TrimEnd('\\'), Version = version,
            Entry = own ? WindowsEntry.Own : entry.Name, AllUsers = allUsers,
            Uncertain = !core, Unknown = false
        };
    }

    // A folder with Indica markers but no ARP entry (candidate that needs confirmation) or an unknown foreign folder.
    internal static Installed Probe(string folder,bool allUsers) {
        folder = (folder ?? "").TrimEnd('\\');
        if (folder.Length == 0 || !Directory.Exists(folder) || IsEmptyOrMissing(folder)) return null;
        foreach (var hive in new[]{RegistryHive.CurrentUser,RegistryHive.LocalMachine}) {
            try {
                var own = SetupRegistry.Own(hive);
                if (own != null && SameFolder(own.Folder,folder) && HasCore(folder)) return FromEntry(own,hive == RegistryHive.LocalMachine);
                foreach (var entry in SetupRegistry.Entries(hive)) {
                    if (!SameFolder(entry.Folder,folder) || !HasCore(folder)) continue;
                    return new Installed {
                        Location = folder, Version = String.IsNullOrEmpty(entry.Version) || entry.Version == "?" ? MarkerVersion(folder) ?? "?" : entry.Version,
                        Entry = String.Equals(entry.Name,WindowsEntry.Own,StringComparison.OrdinalIgnoreCase) ? WindowsEntry.Own : entry.Name,
                        AllUsers = hive == RegistryHive.LocalMachine, Uncertain = false, Unknown = false
                    };
                }
            } catch (Exception e) { if (!Expected(e)) throw; }
        }
        string marker = MarkerVersion(folder);
        if (HasMarkers(folder))
            return new Installed { Location = folder, Version = marker ?? "?", Entry = "", AllUsers = allUsers, Uncertain = true, Unknown = false };
        return new Installed { Location = folder, Version = "?", Entry = "", AllUsers = allUsers, Uncertain = true, Unknown = true };
    }

    static int CompareVersions(Installed left,Installed right) {
        int? order = SetupVersion.Order(left.Version,right.Version);
        return order ?? 0;
    }

    // Finds an installation on HKCU/HKLM and both Registry64/Registry32 views. A proper ARP entry with
    // both install markers wins; an Indica-named entry or folder whose markers are missing comes back
    // marked Uncertain so Setup asks before touching it.
    internal static Installed Find(bool? allUsers = null) {
        var confirmed = new List<Installed>();
        var uncertain = new List<Installed>();
        foreach (var hive in new[]{RegistryHive.CurrentUser,RegistryHive.LocalMachine}) {
            if (allUsers.HasValue && allUsers.Value != (hive == RegistryHive.LocalMachine)) continue;
            bool shared = hive == RegistryHive.LocalMachine;
            try {
                var own = SetupRegistry.Own(hive);
                if (own != null) {
                    var item = FromEntry(own,shared);
                    if (!item.Uncertain) confirmed.Add(item); else uncertain.Add(item);
                }
                foreach (var entry in SetupRegistry.Entries(hive)) {
                    if (String.Equals(entry.Name,WindowsEntry.Own,StringComparison.OrdinalIgnoreCase)) continue;
                    var item = FromEntry(entry,shared);
                    if (!item.Uncertain) confirmed.Add(item);
                }
            } catch (Exception e) { if (!Expected(e)) throw; }
        }
        if (confirmed.Count > 0)
            return confirmed.OrderByDescending(i => String.Equals(i.Entry,WindowsEntry.Own,StringComparison.OrdinalIgnoreCase))
                .ThenByDescending(i => i,Comparer<Installed>.Create(CompareVersions)).ThenBy(i => i.Location,StringComparer.OrdinalIgnoreCase).First();
        if (uncertain.Count > 0)
            return uncertain.OrderByDescending(i => String.Equals(i.Entry,WindowsEntry.Own,StringComparison.OrdinalIgnoreCase)).First();
        return null;
    }
}

internal sealed class InstallCancellation {
    internal bool Open, Requested;
    bool undo;

    static bool AllowUndo { get { return Environment.GetEnvironmentVariable("COROQ_SETUP_UNDO_NEW") == "1"; } }

    internal bool Allowed(BackendRun run,Installed previous) {
        return Environment.GetEnvironmentVariable("COROQ_SETUP_CANCEL") != "0" &&
            run != null && !run.Finished && !Requested &&
            (run.Phase == "prepare" || (run.Phase == "copy" && previous == null && AllowUndo && run.NewDestination));
    }

    internal void Refresh(BackendRun run,Installed previous) {
        if (!Allowed(run,previous)) Open = false;
    }

    internal void Confirm(BackendRun run,Installed previous) {
        if (!Open) return;
        Open = false;
        run.Poll();
        if (!Allowed(run,previous)) return;
        undo = run.Phase == "copy";
        Requested = undo || run.Cancel();
    }

    internal bool CanUndo(BackendRun run,Installed previous) {
        return undo && Requested && previous == null && AllowUndo && run.NewDestination &&
            run.ExitCode == 0 && run.Phase == "done";
    }
}

internal sealed class BackendRun {
    internal readonly string Folder, ProgressFile, LogFile, CancelFile, ResultFile;
    Process process;
    internal string Phase = "prepare";
    internal long Done, Total;
    internal int? ExitCode;
    internal bool Finished { get { return ExitCode.HasValue; } }

    internal BackendRun(string folder) {
        Folder = folder;
        ProgressFile = System.IO.Path.Combine(folder,"progress.txt");
        LogFile = System.IO.Path.Combine(folder,"install.log");
        CancelFile = System.IO.Path.Combine(folder,"cancel");
        ResultFile = System.IO.Path.Combine(folder,"uninstall-result.txt");
    }
    internal List<string> Locked() {
        try {
            if (!File.Exists(ResultFile)) return new List<string>();
            var lines = File.ReadAllLines(ResultFile,Encoding.UTF8).Select(l => l.Trim()).Where(l => l.Length > 0).ToList();
            return lines.Count > 0 && lines[0] == "locked" ? lines.Skip(1).ToList() : new List<string>();
        } catch (Exception e) { if (e is IOException || e is UnauthorizedAccessException) return new List<string>(); throw; }
    }
    internal string UninstallArguments() {
        return "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /PROGRESS=" + Quote(ProgressFile) +
            " /UNINSTALLRESULT=" + Quote(ResultFile) + " /LOG=" + Quote(LogFile);
    }
    internal static string NewFolder() {
        string folder = System.IO.Path.Combine(System.IO.Path.GetTempPath(),ProductNames.Product + "-Setup-" + Guid.NewGuid().ToString("N").Substring(0,10));
        Directory.CreateDirectory(folder);
        return folder;
    }
    internal static string Quote(string s) { return "\"" + s + "\""; }
    internal void DropInstaller() {
        try { File.Delete(System.IO.Path.Combine(Folder,Payload.Unpacked)); Directory.Delete(Folder); }
        catch (IOException) {} catch (UnauthorizedAccessException) {}
    }

    internal void Start(string exe,string arguments,bool waitForDone) {
        Start(new ProcessStartInfo(exe,arguments) { UseShellExecute = false, WorkingDirectory = System.IO.Path.GetDirectoryName(exe) },waitForDone);
    }
    internal void Start(ProcessStartInfo start,bool waitForDone) {
        this.waitForDone = waitForDone;
        try {
            process = Process.Start(start);
            if (process == null) throw new SetupProblem("failError",1);
        } catch (System.ComponentModel.Win32Exception e) {
            if (e.NativeErrorCode == 1223 && start.Verb == "runas") { ExitCode = 2; return; }
            throw new SetupProblem("failStart",e.Message);
        }
    }
    bool waitForDone;
    DateTime? exitedAt;
    internal void Poll() {
        try {
            if (File.Exists(ProgressFile)) {
                string line;
                using (var s = new FileStream(ProgressFile,FileMode.Open,FileAccess.Read,FileShare.ReadWrite | FileShare.Delete))
                using (var r = new StreamReader(s)) line = r.ReadLine();
                var words = (line ?? "").Trim().Split(' ');
                long d, t;
                if (words[0].Length > 0) {
                    Phase = words[0];
                    NewDestination = words.Length == 4 && words[3] == "new";
                }
                if (words.Length >= 3 && Int64.TryParse(words[1],out d) && Int64.TryParse(words[2],out t)) { Done = d; Total = t; }
            }
        } catch (IOException) {} catch (UnauthorizedAccessException) {}
        if (process != null && process.HasExited && !exitedAt.HasValue) exitedAt = DateTime.UtcNow;
        if (!exitedAt.HasValue) return;
        int code = process.ExitCode;
        if (waitForDone && code == 0 && Phase != "done" && DateTime.UtcNow - exitedAt.Value < TimeSpan.FromMinutes(15)) return;
        ExitCode = code == 0 && waitForDone && Phase != "done" ? 1 : code;
    }
    internal bool NewDestination { get; private set; }
    internal bool Cancel() {
        try { File.WriteAllText(CancelFile,"cancel"); return true; }
        catch (IOException) { return false; }
        catch (UnauthorizedAccessException) { return false; }
    }
    internal string LockedBy() {
        foreach (var line in LogTail(400)) {
            int at = line.IndexOf("RestartManager found an application using one of our files:",StringComparison.Ordinal);
            if (at >= 0) return line.Substring(at + 60).Trim();
        }
        return null;
    }
    internal IEnumerable<string> LogTail(int lines) {
        try {
            if (!File.Exists(LogFile)) return new string[0];
            using (var s = new FileStream(LogFile,FileMode.Open,FileAccess.Read,FileShare.ReadWrite | FileShare.Delete))
            using (var r = new StreamReader(s,Encoding.Default)) {
                var all = r.ReadToEnd().Replace("\r","").Split('\n').Where(l => l.Trim().Length > 0).ToList();
                return all.Skip(Math.Max(0,all.Count - lines)).ToList();
            }
        } catch (IOException) { return new string[0]; }
    }
}

internal static class DriverCacheGiveBack {
    internal static string SettingsFile { get { return System.IO.Path.Combine(SetupPlaces.Roaming,ProductNames.Product,"settings"); } }
    internal static string Previous(string settingsFile) {
        try {
            if (!File.Exists(settingsFile)) return null;
            var props = new JavaScriptSerializer().Deserialize<Dictionary<string,object>>(File.ReadAllText(settingsFile));
            object value;
            return props != null && props.TryGetValue("nvGlobalCachePrevious",out value) ? Valid(value as string) : null;
        } catch (Exception e) {
            if (e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is InvalidOperationException || e is System.Security.SecurityException) return null;
            throw;
        }
    }
    internal static string Valid(string value) {
        string v = (value ?? "").Trim();
        if (v == "none") return v;
        uint parsed;
        return v.StartsWith("0x",StringComparison.OrdinalIgnoreCase) && v.Length >= 3 && v.Length <= 10
            && UInt32.TryParse(v.Substring(2),NumberStyles.AllowHexSpecifier,CultureInfo.InvariantCulture,out parsed) ? v : null;
    }
    internal static string Arguments(string previous,bool elevate) { return "global --global-cache restore=" + previous + (elevate ? " --elevate" : ""); }
    internal static void Run(Installed installed,bool elevate) {
        if (SetupPlaces.TestMode || installed == null) return;
        string previous = Previous(SettingsFile);
        if (previous == null) return;
        string tool = System.IO.Path.Combine(installed.Location,"coroq-nvprofile.exe");
        if (!File.Exists(tool)) return;
        try {
            using (var p = Process.Start(new ProcessStartInfo(tool,Arguments(previous,elevate)) { UseShellExecute = false, CreateNoWindow = true, WorkingDirectory = installed.Location })) {
                if (p != null && !p.WaitForExit(180000)) { try { p.Kill(); } catch (InvalidOperationException) {} catch (System.ComponentModel.Win32Exception) {} }
            }
        } catch (Exception e) { if (!(e is System.ComponentModel.Win32Exception || e is InvalidOperationException || e is IOException)) throw; }
    }
}

internal static class SetupPlaces {
    static string Profile { get { string d = Environment.GetEnvironmentVariable("COROQ_PROFILE_DIR"); return String.IsNullOrWhiteSpace(d) || !System.IO.Path.IsPathRooted(d) ? null : d.Trim(); } }
    internal static bool TestMode { get { return Profile != null; } }
    internal static bool Diagnostics { get { return Environment.GetEnvironmentVariable("COROQ_SETUP_DIAGNOSTICS") != "0"; } }
    internal static void Refusal(string reason) {
        if (!Diagnostics || String.IsNullOrEmpty(Roaming)) return;
        try {
            var directory = Directory.CreateDirectory(System.IO.Path.Combine(Roaming,ProductNames.Product));
            string file = System.IO.Path.Combine(directory.FullName,"launcher.log");
            if ((directory.Attributes & FileAttributes.ReparsePoint) != 0 ||
                File.Exists(file) && (File.GetAttributes(file) & FileAttributes.ReparsePoint) != 0) return;
            File.AppendAllText(file,DateTime.UtcNow.ToString("yyyy-MM-dd'T'HH:mm:ss.fff'Z'",CultureInfo.InvariantCulture) +
                "  warn   raison exacte - setup: " + reason + "\n");
        } catch (Exception e) {
            if (!(e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException)) throw;
        }
    }

    internal static string Local { get { return Profile != null ? System.IO.Path.Combine(Profile,"Local") : Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData); } }
    internal static string Roaming { get { return Profile != null ? System.IO.Path.Combine(Profile,"Roaming") : Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData); } }
    internal static int HandoffStatus(bool silent) {
        const int Pending = 997;
        return silent && Environment.GetEnvironmentVariable("COROQ_SETUP_QUIET_STATUS") != "0" ? Pending : 0;
    }

    internal static string RemovalRefused { get { return Elevated ? "removeDataAdmin" : Installed.Playing() ? "removeDataPlaying" : null; } }
    static bool ProfileInUse() { return RemovalRefused != null || Installed.LockFolders().Any(ProfileFile.Held); }
    internal static ProfileRemoval LookAtProfile(bool toClose) { return ProfileRemoval.Look(Roaming,Local,() => toClose ? RemovalRefused != null : ProfileInUse()); }
    internal static ProfileRemoval RemoveProfile() {
        var found = LookAtProfile(false);
        found.Run(ProfileInUse,RecycleBin.Put);
        if ((found.Held || found.Left.Count > 0) && Directory.Exists(Installed.ProfileHome))
            Refusal(found.Held ? "the player's folders stay: in use, or not readable" : "stays: " + String.Join("; ",found.Left.Select(k => Shown(k.Path) + " (" + k.Said + ")")));
        return found;
    }

    internal static string DefaultFolder(bool allUsers) {
        return allUsers ? System.IO.Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),ProductNames.Product)
                        : System.IO.Path.Combine(Local,"Programs",ProductNames.Product);
    }
    internal static string Shown(string path) {
        foreach (var pair in new[]{ new KeyValuePair<string,string>(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"%LOCALAPPDATA%"),
                                    new KeyValuePair<string,string>(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),"%APPDATA%"),
                                    new KeyValuePair<string,string>(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile),"%USERPROFILE%") }) {
            if (String.IsNullOrEmpty(pair.Key) || String.IsNullOrEmpty(path)) continue;
            if (path.StartsWith(pair.Key + "\\",StringComparison.OrdinalIgnoreCase) || String.Equals(path,pair.Key,StringComparison.OrdinalIgnoreCase))
                return pair.Value + path.Substring(pair.Key.Length);
        }
        return path;
    }
    [System.Runtime.InteropServices.DllImport("kernel32.dll",CharSet = System.Runtime.InteropServices.CharSet.Unicode,SetLastError = true)]
    static extern bool GetDiskFreeSpaceExW(string folder,out long available,out long total,out long free);
    internal static long Free(string folder) {
        try {
            string at = System.IO.Path.GetFullPath(folder);
            while (at != null && !Directory.Exists(at)) at = System.IO.Path.GetDirectoryName(at);
            long available, total, free;
            return at != null && GetDiskFreeSpaceExW(at,out available,out total,out free) ? available : -1;
        } catch (Exception e) { if (e is ArgumentException || e is IOException || e is NotSupportedException) return -1; throw; }
    }
    internal static bool SameDrive(string a,string b) {
        try { return String.Equals(System.IO.Path.GetPathRoot(System.IO.Path.GetFullPath(a)),System.IO.Path.GetPathRoot(System.IO.Path.GetFullPath(b)),StringComparison.OrdinalIgnoreCase); }
        catch (Exception e) { if (e is ArgumentException || e is IOException || e is NotSupportedException) return false; throw; }
    }
    internal static string Shortcut(bool desktop,bool allUsers) {
        var folder = desktop ? (allUsers ? Environment.SpecialFolder.CommonDesktopDirectory : Environment.SpecialFolder.DesktopDirectory)
                             : (allUsers ? Environment.SpecialFolder.CommonPrograms : Environment.SpecialFolder.Programs);
        return System.IO.Path.Combine(Environment.GetFolderPath(folder,Environment.SpecialFolderOption.DoNotVerify),ProductNames.Product + ".lnk");
    }
    internal static void RemoveShortcuts(bool desktop,bool startMenu,bool allUsers) {
        foreach (var pair in new[]{ new KeyValuePair<bool,bool>(true,desktop), new KeyValuePair<bool,bool>(false,startMenu) }) {
            if (!pair.Value) continue;
            string path = Shortcut(pair.Key,allUsers);
            if (File.Exists(path)) File.Delete(path);
        }
    }
    internal static int WindowsBuild {
        get {
            try {
                using (var key = Registry.LocalMachine.OpenSubKey(@"SOFTWARE\Microsoft\Windows NT\CurrentVersion")) {
                    int build; return key != null && Int32.TryParse(key.GetValue("CurrentBuildNumber") as string,out build) ? build : 0;
                }
            } catch (Exception e) { if (e is System.Security.SecurityException || e is UnauthorizedAccessException || e is IOException) return 0; throw; }
        }
    }
    internal const int MinimumBuild = 19044;
    internal static bool Elevated {
        get { using (var id = System.Security.Principal.WindowsIdentity.GetCurrent()) return new System.Security.Principal.WindowsPrincipal(id).IsInRole(System.Security.Principal.WindowsBuiltInRole.Administrator); }
    }
    internal static string Size(long bytes,CultureInfo culture) {
        string language = culture.TwoLetterISOLanguageName;
        string[] units = (language == "fr" ? "o,Ko,Mo,Go,To" : language == "ru" ? "Б,КБ,МБ,ГБ,ТБ" : "B,KB,MB,GB,TB").Split(',');
        double v = bytes; int u = 0;
        while (v >= 1024 && u < units.Length - 1) { v /= 1024; u++; }
        return v.ToString(u >= 2 ? "0.#" : "0",culture) + " " + units[u];
    }
}
}
