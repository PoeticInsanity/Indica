// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Web.Script.Serialization;
using System.Xml;
using System.Xml.Linq;
using Microsoft.Win32.SafeHandles;

namespace Coroq {
internal sealed class Problem : Exception {
    internal readonly object[] Args;
    internal FolderIssue Folder;
    internal string FolderReason;
    internal WarmupProgress Seen;
    internal int Code;
    internal string Cause;
    internal Problem(string key,params object[] args) : base(key) { Args = args ?? new object[0]; }
}
internal static class Files {
    internal static string Reason(Exception e) { return (e.Message ?? "").Trim().TrimEnd('.').Trim(); }
    internal static void Probe(string folder,string key) {
        try {
            Directory.CreateDirectory(folder);
            string probe = Unique(folder);
            try {
                using (var stream = new FileStream(probe,FileMode.CreateNew,FileAccess.Write,FileShare.None,4096,FileOptions.DeleteOnClose)) {
                    stream.WriteByte(1); stream.Flush(true);
                }
            } finally { if (File.Exists(probe)) File.Delete(probe); }
        } catch (Exception e) {
            if (e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException || e is NotSupportedException || e is ArgumentException)
                throw new Problem(key,folder,Refusal(e,folder));
            throw;
        }
    }
    internal static string Refusal(Exception e,string folder) {
        bool hidden = (e is FileNotFoundException || e is DirectoryNotFoundException) && Directory.Exists(folder);
        return hidden || e is UnauthorizedAccessException ? new System.ComponentModel.Win32Exception(5).Message.Trim().TrimEnd('.') : Reason(e);
    }
    internal static readonly StringComparer Names = StringComparer.OrdinalIgnoreCase;
    internal static JavaScriptSerializer Json { get { return new JavaScriptSerializer { MaxJsonLength = 8 * 1024 * 1024 }; } }
    internal static string Unique(string parent) { return Path.Combine(parent, ".indica-" + Guid.NewGuid().ToString("N")); }
    static readonly int[] PublishWaits = {25,50,100,200,400};
    internal static Action<string,string> ReplaceStep = Swap;
    internal static int Fallbacks;
    [DllImport("kernel32.dll",EntryPoint = "MoveFileExW",CharSet = CharSet.Unicode,SetLastError = true)]
    static extern bool MoveFileEx(string from,string to,int flags);
    [DllImport("kernel32.dll",EntryPoint = "CreateFileW",CharSet = CharSet.Unicode,SetLastError = true)]
    static extern SafeFileHandle OpenFile(string file,int access,FileShare share,IntPtr security,FileMode mode,int flags,IntPtr template);
    [DllImport("kernel32.dll",SetLastError = true)]
    static extern bool SetFileInformationByHandle(SafeFileHandle file,int kind,byte[] value,int size);
    internal static bool Over(string from,string to) { return MoveFileEx(from,to,0x1 | 0x8); }
    static readonly int[] NoSwap = {1,50,87,120,124};
    internal static int Swapped(string from,string to) {
        const int renameOrSynchronize = 0x110000, renameInfo = 22, name = 20;
        byte[] value = new byte[name + Encoding.Unicode.GetByteCount(to) + 2];
        value[0] = 0x1 | 0x2;
        BitConverter.GetBytes(value.Length - name - 2).CopyTo(value,16);
        Encoding.Unicode.GetBytes(to,0,to.Length,value,name);
        using (var file = OpenFile(from,renameOrSynchronize,FileShare.ReadWrite | FileShare.Delete,IntPtr.Zero,FileMode.Open,0,IntPtr.Zero))
            return !file.IsInvalid && SetFileInformationByHandle(file,renameInfo,value,value.Length) ? 0 : Marshal.GetLastWin32Error();
    }
    static void Swap(string temp,string path) {
        if (Environment.GetEnvironmentVariable("COROQ_FILE_SWAP") == "0") { File.Replace(temp,path,null,true); return; }
        int error = Swapped(temp,path);
        if (error == 0) return;
        if (NoSwap.Contains(error)) { if (Over(temp,path)) return; error = Marshal.GetLastWin32Error(); }
        throw new IOException(new System.ComponentModel.Win32Exception(error).Message,unchecked((int)0x80070000) | error);
    }
    internal static void Publish(string temp, string path) {
        for (int attempt = 0; ; attempt++) {
            try {
                if (File.Exists(path)) ReplaceStep(temp, path);
                else File.Move(temp, path);
                return;
            } catch (Exception e) {
                if (!(e is IOException || e is UnauthorizedAccessException)) throw;
                if (attempt < PublishWaits.Length) { System.Threading.Thread.Sleep(PublishWaits[attempt]); continue; }
                if (!File.Exists(temp) || !Over(temp,path)) throw;
                System.Threading.Interlocked.Increment(ref Fallbacks);
                return;
            }
        }
    }
    internal static void Into(string folder,Action write) {
        try { write(); }
        catch (Exception e) {
            if (e is Problem || Busy(e) || DiskFull(e) || !(e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException || e is System.Runtime.InteropServices.COMException)) throw;
            try { Probe(folder,"folderRefused"); }
            catch (Problem refused) { throw new Problem(refused.Message,Product.Shown(folder),refused.Args[1]); }
            throw;
        }
    }
    internal static void Patiently(string from,Action move,int most = Int32.MaxValue) {
        try { Updater.Retry(from,move,most); }
        catch (Updater.LockedFile e) {
            var since = System.Diagnostics.Stopwatch.StartNew();
            if (Directory.Exists(from)) foreach (string file in Directory.EnumerateFiles(from,"*",SearchOption.AllDirectories).TakeWhile(f => since.ElapsedMilliseconds < 2000))
                using (new FileStream(file,FileMode.Open,FileAccess.Read,FileShare.None)) {}
            System.Runtime.ExceptionServices.ExceptionDispatchInfo.Capture(e.InnerException).Throw();
        }
    }
    internal static void MoveFolder(string from,string to,int most = Int32.MaxValue) { Patiently(from,() => Directory.Move(from,to),most); }
    internal static bool Busy(Exception e) { int code = e.HResult & 0xFFFF; return e is IOException && (code == 0x20 || code == 0x21); }
    internal static bool DiskFull(Exception e) { int code = e.HResult & 0xFFFF; return e is IOException && (code == 0x70 || code == 0x27); }
    internal static void Settle(string path) {
        try { using (var stream = new FileStream(path,FileMode.Open,FileAccess.ReadWrite,FileShare.ReadWrite | FileShare.Delete)) stream.Flush(true); }
        catch (IOException) {} catch (UnauthorizedAccessException) {}
    }
    internal static string ReadOptional(string file,int limit) {
        try {
            using (var stream = File.OpenRead(file)) {
                if (!ProfileFile.SingleFile(stream.SafeFileHandle,file) || stream.Length > limit) throw new InvalidDataException();
                using (var reader = new StreamReader(stream)) return reader.ReadToEnd();
            }
        } catch (FileNotFoundException) { return null; }
        catch (DirectoryNotFoundException) { return null; }
    }
    internal static void WriteAtomic(string path, string text, string expected = null) {
        string folder = Path.GetDirectoryName(path);
        if (expected == null) Directory.CreateDirectory(folder);
        string temp = Unique(folder);
        try {
            using (var stream = new FileStream(temp,FileMode.CreateNew,FileAccess.Write,FileShare.None)) {
                byte[] bytes = new UTF8Encoding(false).GetBytes(text);
                stream.Write(bytes,0,bytes.Length); stream.Flush(true);
            }
            if (expected == null) Publish(temp,path);
            else {
                if (ReadOptional(path,Files.Json.MaxJsonLength) != expected) throw new IOException();
                Publish(temp,path);
            }
        } finally { if (File.Exists(temp)) File.Delete(temp); }
    }
    internal static string SetAside(string path) {
        string stamp = path + ".unreadable-" + DateTime.Now.ToString("yyyyMMdd-HHmmss",System.Globalization.CultureInfo.InvariantCulture), aside = stamp;
        for (int n = 2; File.Exists(aside); n++) aside = stamp + "-" + n;
        File.Move(path,aside);
        return aside;
    }
    internal static string Full(string path) {
        if (String.IsNullOrWhiteSpace(path) || !Path.IsPathRooted(path) || path.StartsWith(@"\\?\") || path.StartsWith(@"\\.\")) throw new Problem("unsafePath");
        return Path.GetFullPath(path).TrimEnd('\\');
    }
    internal static bool Within(string path, string root) {
        return Names.Equals(path,root) || path.StartsWith(root + "\\",StringComparison.OrdinalIgnoreCase);
    }
    internal static bool Overlap(string a,string b) {
        a = Full(a); b = Full(b);
        return Within(a,b) || Within(b,a);
    }
    internal static void Separate(string a, string b) {
        if (Overlap(a,b)) throw new Problem("overlap");
    }
    internal static void NoLinks(string path) {
        for (var p = new DirectoryInfo(path); p != null; p = p.Parent) {
            FileAttributes flags;
            try { flags = File.GetAttributes(p.FullName); }
            catch (FileNotFoundException) { continue; }
            catch (DirectoryNotFoundException) { continue; }
            if (FolderPath.Linked(p.FullName,flags)) throw new Problem("unsafePath");
        }
    }
    internal static void Date(string file,DateTime when) {
        try { File.SetLastWriteTimeUtc(file,when); }
        catch (Exception e) {
            if (!(e is IOException || e is UnauthorizedAccessException)) throw;
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(LogFiles.Folder,"Storage: " + Path.GetFileName(file) + " could not keep its date: " + Reason(e));
        }
    }
    internal static void CopyNoLinks(string path) {
        if (BrandMarks.OnLinux && FolderPath.Enabled) FolderPath.WineLinks(path,File.GetAttributes,FolderPath.WineMount);
        else NoLinks(path);
    }
    internal static void SafeRoot(string path) {
        if (FolderPath.Enabled) {
            if (!Names.Equals(FolderPath.Root(path),path.TrimEnd('\\')))
                throw new Problem("unsafePath") { FolderReason = "folderLink" };
            return;
        }
        var p = Full(path);
        if (!Names.Equals(p, path.TrimEnd('\\')) || p.Length <= Path.GetPathRoot(path).TrimEnd('\\').Length) throw new Problem("unsafePath");
        NoLinks(p);
        foreach (var folder in new[]{Environment.SpecialFolder.Windows, Environment.SpecialFolder.ProgramFiles, Environment.SpecialFolder.ProgramFilesX86}) {
            var reserved = Environment.GetFolderPath(folder);
            if (reserved.Length > 0 && Within(p,reserved)) throw new Problem("unsafePath");
        }
        foreach (var folder in new[]{Environment.SpecialFolder.UserProfile, Environment.SpecialFolder.ApplicationData, Environment.SpecialFolder.LocalApplicationData, Environment.SpecialFolder.DesktopDirectory, Environment.SpecialFolder.MyDocuments}) {
            var reserved = Environment.GetFolderPath(folder);
            if (reserved.Length > 0 && Within(reserved,p)) throw new Problem("unsafePath");
        }
    }
    internal static IEnumerable<string> Tree(string root) {
        NoLinks(root);
        FileAttributes rootFlags;
        try { rootFlags = File.GetAttributes(root); }
        catch (FileNotFoundException) { yield break; }
        catch (DirectoryNotFoundException) { yield break; }
        if ((rootFlags & FileAttributes.Directory) == 0) throw new Problem("unsafePath");
        var pending = new Stack<string>(); pending.Push(root);
        while (pending.Count > 0) {
            foreach (string path in Directory.EnumerateFileSystemEntries(pending.Pop())) {
                var flags = File.GetAttributes(path);
                if (FolderPath.Linked(path,flags)) throw new Problem("unsafePath");
                if ((flags & FileAttributes.Directory) != 0) pending.Push(path);
                yield return path;
            }
        }
    }
    internal static void ClearCache(string cache) {
        SafeRoot(cache);
        foreach (string part in new[]{"shaders","shared",Path.GetFileName(Engine.CacheFor(cache,"series-x")),Path.GetFileName(Engine.CacheFor(cache,"series-s"))})
            RemoveTree(Path.Combine(cache,part));
    }
    internal static void ClearConsoleCache(string cache,string console) {
        SafeRoot(cache);
        RemoveTree(Engine.CacheFor(cache,console));
        if (GameEntry.Consoles.Any(c => c != console && Engine.CacheUsed(cache,c))) return;
        RemoveTree(Path.Combine(cache,"shared"));
        RemoveTree(Path.Combine(cache,"shaders"));
    }
    internal static void ClearShaders(string cache) {
        SafeRoot(cache);
        RemoveTree(Path.Combine(cache,"shaders"));
    }
    internal static long Size(string path) { return Tree(path).Where(File.Exists).Sum(p => new FileInfo(p).Length); }
    internal static string Hash(Stream input) {
        using (var sha = SHA256.Create()) return BitConverter.ToString(sha.ComputeHash(input)).Replace("-", "").ToLowerInvariant();
    }
    internal static string Hash(Stream input,Stream output) {
        using (var sha = SHA256.Create()) {
            var buffer = new byte[131072];
            for (int n; (n = input.Read(buffer,0,buffer.Length)) > 0; ) { sha.TransformBlock(buffer,0,n,null,0); output.Write(buffer,0,n); }
            sha.TransformFinalBlock(buffer,0,0);
            return BitConverter.ToString(sha.Hash).Replace("-","").ToLowerInvariant();
        }
    }
    internal static Action<string> RemoveWhole = path => Directory.Delete(path,true);
    static bool NotEmpty(Exception e) { return e is IOException && (e.HResult & 0xFFFF) == 0x91; }
    internal static void RemoveTree(string path,bool patient = true) {
        for (int attempt = 0; ; attempt++) {
            try { RemoveAll(path); return; }
            catch (Exception e) {
                bool going = attempt > 0 && (e is UnauthorizedAccessException || e is FileNotFoundException || e is DirectoryNotFoundException);
                if (!patient || attempt == PublishWaits.Length || !(Busy(e) || NotEmpty(e) || going)) throw;
            }
            System.Threading.Thread.Sleep(PublishWaits[attempt]);
        }
    }
    static void RemoveAll(string path) {
        if (!Directory.Exists(path)) return;
        foreach (string unused in Tree(path)) {}
        try { RemoveWhole(path); }
        catch (Exception e) {
            if (!(e is IOException || e is UnauthorizedAccessException)) throw;
            bool changed = Unprotected(path), each = NotEmpty(e) || new[]{path}.Concat(Tree(path)).Any(p => (File.GetAttributes(p) & FileAttributes.ReparsePoint) != 0);
            if (each) RemoveEach(path); else if (changed) Directory.Delete(path,true); else throw;
        }
    }
    static void RemoveEach(string path) {
        foreach (string entry in Tree(path).OrderByDescending(p => p.Length).ToList()) if (Directory.Exists(entry)) Directory.Delete(entry); else File.Delete(entry);
        Directory.Delete(path);
    }
    static bool Unprotected(string path) {
        bool changed = false;
        foreach (string entry in new[]{path}.Concat(Tree(path))) {
            var flags = File.GetAttributes(entry);
            if ((flags & FileAttributes.ReadOnly) == 0) continue;
            File.SetAttributes(entry,flags & ~FileAttributes.ReadOnly);
            changed = true;
        }
        return changed;
    }
    internal static void ValidPart(string part) {
        string stem = part.Split('.')[0].TrimEnd(' ').ToUpperInvariant();
        if (part.Length == 0 || part.EndsWith(".") || part.EndsWith(" ") || part.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0 ||
            new[]{"CON","PRN","AUX","NUL","CONIN$","CONOUT$"}.Contains(stem) ||
            System.Text.RegularExpressions.Regex.IsMatch(stem, @"^(COM|LPT)[0-9¹²³]$")) throw new Problem("unsafePath");
    }
}

internal sealed class Installation {
    internal string Root, Image, DisplayName;
    internal static bool Protected(string path) {
        return path.IndexOf(@"\WindowsApps\",StringComparison.OrdinalIgnoreCase) >= 0 || path.EndsWith(@"\WindowsApps",StringComparison.OrdinalIgnoreCase);
    }
    internal static Installation Select(string selection) {
        if (!GameFolder.Enabled) return Pick(selection,false);
        try { return Pick(selection,true); }
        catch (Problem p) {
            if (p.Message != "noManifest") throw;
            string path = Files.Full(selection);
            if (!Directory.Exists(path)) throw;
            var found = GameFolder.Below(path);
            if (found.Count == 0) throw;
            if (found.Count > 1) throw new Problem("severalGames");
            return Pick(found[0],true);
        }
    }
    static Installation Pick(string selection,bool check) {
        string path = Files.Full(selection);
        if (Protected(path)) throw new Problem("protectedFolder");
        bool folder = Directory.Exists(path);
        bool exeName = Files.Names.Equals(Path.GetExtension(path),".exe");
        if (check && !folder && exeName && !File.Exists(path)) throw new Problem("copyMoved");
        if (!folder && (!File.Exists(path) || !exeName)) throw new Problem("selectExe");
        var parent = new DirectoryInfo(folder ? path : Path.GetDirectoryName(path));
        if (folder && GameFolder.ManifestIn(parent.FullName) == null && GameFolder.ManifestIn(Path.Combine(parent.FullName,"Content")) != null)
            parent = new DirectoryInfo(Path.Combine(parent.FullName,"Content"));
        for (int level = 0; parent != null && (!folder || level <= 3); level++, parent = parent.Parent) {
            string config = GameFolder.ManifestIn(parent.FullName);
            if (config == null) continue;
            var options = new XmlReaderSettings { DtdProcessing = DtdProcessing.Prohibit, XmlResolver = null, MaxCharactersInDocument = 4 * 1024 * 1024 };
            XDocument doc;
            try { using (var r = XmlReader.Create(config,options)) doc = XDocument.Load(r); }
            catch (XmlException) { throw new Problem("badManifest"); }
            var names = new HashSet<string>(Files.Names);
            var others = new HashSet<string>(Files.Names);
            var declared = new Dictionary<string,string>(Files.Names);
            foreach (var list in doc.Root.Elements().Where(e => e.Name.LocalName == "ExecutableList")) {
                foreach (var entry in list.Elements().Where(e => e.Name.LocalName == "Executable")) {
                    var family = (string)entry.Attribute("TargetDeviceFamily");
                    if (family != null && !Files.Names.Equals(family,"Scarlett")) { others.Add(family); continue; }
                    var name = (string)entry.Attribute("Name");
                    if (String.IsNullOrEmpty(name) || !Files.Names.Equals(Path.GetExtension(name),".exe")) throw new Problem("badManifest");
                    try { foreach (var part in name.Replace('/','\\').Split('\\')) if (part != ".") Files.ValidPart(part); }
                    catch (Problem) { throw new Problem("badManifest"); }
                    string full = Path.GetFullPath(Path.Combine(parent.FullName,name));
                    names.Add(full);
                    declared[full] = name;
                }
            }
            if (names.Count == 0) throw new Problem(others.Any(f => !Files.Names.Equals(f,"XboxOne")) ? "pcVersion" : others.Count > 0 ? "notSeries" : "badManifest");
            if (folder && names.Count > 1) throw check ? new Problem("ambiguous",parent.FullName) : new Problem("ambiguous");
            string exe = folder ? names.First() : path;
            if (!names.Contains(exe)) throw new Problem("wrongExe");
            if (!File.Exists(exe)) throw check ? new Problem("exeMissingNamed",declared[exe]) : new Problem("exeMissing");
            try { Files.CopyNoLinks(exe); }
            catch (Problem) { throw new Problem("gameLinked"); }
            return new Installation { Root = parent.FullName, Image = exe, DisplayName = GamePackage.DisplayName(doc) };
        }
        throw new Problem(check && !folder ? "exeAlone" : "noManifest");
    }
}

internal sealed class Preferences {
    public int schema_version { get; set; }
    public string language { get; set; }
    public string cache { get; set; }
    public string data { get; set; }
    public bool preload { get; set; }
    public int recent { get; set; }
    public int days { get; set; }
    public string theme { get; set; }
    public string textSize { get; set; }
    public bool expandSections { get; set; }
    public string startPage { get; set; }
    public bool stayOpenWhilePlaying { get; set; }
    public bool achievementsOff { get; set; }
    public bool achievementNoticesOff { get; set; }
    public bool solidPanels { get; set; }
    public bool reduceMotion { get; set; }
    public string console { get; set; }
    public string goal { get; set; }
    public string firstPreset { get; set; }
    public string firstLook { get; set; }
    public string channel { get; set; }
    public string updateChannel { get; set; }
    public bool updateChecks { get; set; }
    public bool updateDownload { get; set; }
    public string sort { get; set; }
    public bool sessionLog { get; set; }
    public bool safeLaunch { get; set; }
    public bool journal { get; set; }
    public bool benchPure { get; set; }
    public string benchStandard { get; set; }
    public string benchWarm { get; set; }
    public int benchRuns { get; set; }
    public string warmMode { get; set; }
    public string prepLevel { get; set; }
    public bool fgAutoReset { get; set; }
    public List<string> fgAutoPending { get; set; }
    public bool arcRtReset { get; set; }
    public List<string> changedOnce { get; set; }
    public bool introReset { get; set; }
    public List<string> introPending { get; set; }
    public string whatsNewSeen { get; set; }
    public bool whatsNewOff { get; set; }
    public List<string> foreignClosed { get; set; }
    public List<string> foreignFolders { get; set; }
    public bool seriesXKept { get; set; }
    public string dataBefore { get; set; }
    public bool discordHidden { get; set; }
    public bool discordGameTitle { get; set; }
    public string discordAppId { get; set; }
    public bool qolDiscordPresence { get; set; }
    public bool cardDiagnostics { get; set; }
    public bool mipTiming { get; set; }
    public bool agentOn { get; set; }
    public int agentGames { get; set; }
    public int agentMinutes { get; set; }
    public bool agentShots { get; set; }
    public bool agentChosen { get; set; }
    public bool agentAskReads { get; set; }
    public int agentConsent { get; set; }
    public List<string> agentOff { get; set; }
    public bool onboarded { get; set; }
    public bool adviceOwed { get; set; }
    public int tour { get; set; }
    public int tourGame { get; set; }
    public double prepRate { get; set; }
    public double essentialRate { get; set; }
    public double restRate { get; set; }
    public string lastVersion { get; set; }
    public List<GameEntry> library { get; set; }
    public List<string> mods { get; set; }
    public List<PlayerProfile> profiles { get; set; }
    public string profile { get; set; }
    public bool nvProfile { get; set; }
    public string nvProfileApplied { get; set; }
    public bool nvGlobalCache { get; set; }
    public string nvHeap { get; set; }
    public string nvGlobalCachePrevious { get; set; }
    public List<string> driverCacheFiles { get; set; }
    public long driverCacheCap { get; set; }
    public string driverCacheKey { get; set; }
    public bool driverCacheEmptied { get; set; }
    public string defenderRoot { get; set; }
    public List<string> defenderFolders { get; set; }
    public Dictionary<string,string> driverCacheAside { get; set; }
    public int streamBudget { get; set; }
    public int cardBudget { get; set; }
    public int? streamTuned { get; set; }
    public bool streamPicked { get; set; }
    public UpdatePlay updatePlay { get; set; }
    internal void TakeStream(int budget) { streamBudget = budget; streamTuned = budget; streamPicked = false; }
    internal void PickStream(int budget) { streamBudget = budget; streamPicked = true; }
    public List<string> scriptHooks { get; set; }
    public List<string> scriptHooksOff { get; set; }
    public string saveCopy { get; set; }
    internal static readonly int[] StreamBudgets = {0,6000,5500,5000,4500,4000,3500,3000,2500,2000};
    internal static readonly int[] CardBudgets = {0,16384,15360,14336,13312,12288,11264,10240,9216,8192,7168,6144,5120,4096};
    internal static bool HookPath(string path) {
        if (String.IsNullOrWhiteSpace(path) || path.IndexOf(';') >= 0 || path.StartsWith(@"\\",StringComparison.Ordinal) ||
            !Mods.Library(path) && !Mods.Script(path)) return false;
        try { return Path.IsPathRooted(path) && Path.GetFullPath(path) == path; } catch (Exception e) { if (e is ArgumentException || e is NotSupportedException || e is PathTooLongException) return false; throw; }
    }
    internal static readonly string[] Themes = {"system","dark","light"}, StartPages = {"library","recent"}, Channels = {"stable","preview"}, UpdateChannels = {"stable","rc"};
    internal static bool PreviewChannel(string channel) { return channel == "preview"; }
    internal void TakeChannel(string name) { updateChannel = name; channel = name == "stable" ? "stable" : "preview"; }
    public Preferences() {
        schema_version = 2; language = "en"; recent = 8; days = 14; preload = true;
        theme = "system"; textSize = "small"; startPage = "library"; console = "series-x"; channel = "stable"; updateChecks = true; updateDownload = true; sort = "recent";
        sessionLog = true; qolDiscordPresence = true; discordHidden = false; discordAppId = null; agentOn = true; library = new List<GameEntry>(); mods = new List<string>(); nvProfile = true; nvGlobalCache = true; nvHeap = "auto"; scriptHooks = new List<string>(); scriptHooksOff = new List<string>();
        profiles = new List<PlayerProfile>();
        var root = Path.Combine(Product.Local,"Indica");
        cache = Environment.GetEnvironmentVariable("COROQ_CACHE_DIR") ?? Path.Combine(root,"cache");
        data = Environment.GetEnvironmentVariable("COROQ_DATA_DIR") ?? Path.Combine(root,"data");
    }
    internal FolderIssue ProfileIssue;
    internal readonly List<PlayerProfile> DeferredProfiles = new List<PlayerProfile>();
    internal string Snapshot() {
        if (DeferredProfiles.Count == 0) return Files.Json.Serialize(this);
        var copy = (Preferences)MemberwiseClone();
        copy.profiles = profiles.Concat(DeferredProfiles.Where(x => !profiles.Any(k => k.id == x.id))).ToList();
        return Files.Json.Serialize(copy);
    }
    static string DefaultStorage(bool isCache) {
        var defaults = new Preferences();
        string path = isCache ? defaults.cache : defaults.data;
        if (!FolderPath.Enabled) return path;
        try { return FolderPath.Root(path); }
        catch (Exception e) {
            if (!FolderPath.Expected(e)) throw;
            throw FolderIssue.Describe(e,isCache ? "cache" : "data",path);
        }
    }
    internal string ActiveData { get { return Product.Enabled("COROQ_LAUNCHER_STORAGE") ? PlayerProfiles.DataOf(this) : DefaultStorage(false); } }
    internal string ActiveCache { get { return Product.Enabled("COROQ_LAUNCHER_STORAGE") ? cache : DefaultStorage(true); } }
    internal void Validate(string home) {
        if (schema_version != 2 || recent < 1 || recent > 100 || days < 0 || days > 365 ||
            (language != "system" && !Locale.Codes.Contains(language))) throw new Problem("badSettings");
        if (theme == null) theme = "system";
        if (!PresenceConfig.ValidId(discordAppId)) discordAppId = null;
        discordHidden = !qolDiscordPresence;
        textSize = TextSize.Clean(textSize);
        if (startPage == null) startPage = "library";
        if (console == null) console = "series-x";
        channel = channel == "preview" || channel == "beta" ? "preview" : "stable";
        if (!UpdateChannels.Contains(updateChannel)) updateChannel = null;
        if (sort == null) sort = "recent";
        if (library == null) library = new List<GameEntry>();
        mods = Mods.Clean(mods);
        if (!StreamBudgets.Contains(streamBudget)) streamBudget = 0;
        if (streamTuned.HasValue && !StreamBudgets.Contains(streamTuned.Value)) streamTuned = null;
        if (!VideoBudget.Accepts(cardBudget)) cardBudget = 0;
        scriptHooks = Mods.CleanHooks(scriptHooks);
        scriptHooksOff = Mods.CleanHooks(scriptHooksOff,scriptHooks);
        if (agentGames < 0 || agentGames > AgentPolicy.MostGames) agentGames = 0;
        if (agentMinutes < 0 || agentMinutes > AgentPolicy.MostMinutes) agentMinutes = 0;
        if (agentConsent != 0 && (agentConsent < AgentPolicy.LeastConsent || agentConsent > AgentPolicy.MostConsent)) agentConsent = 0;
        agentOff = AgentPolicy.CleanFamilies(agentOff);
        if (String.IsNullOrWhiteSpace(dataBefore) || dataBefore.Length > 1024) dataBefore = null;
        if (foreignClosed != null) foreignClosed = ForeignSaves.Kept(foreignClosed);
        if (foreignFolders != null) foreignFolders = ForeignSaves.Kept(foreignFolders);
        if (Double.IsNaN(prepRate) || Double.IsInfinity(prepRate) || prepRate < 0 || prepRate > 1e6) prepRate = 0;
        if (Double.IsNaN(essentialRate) || Double.IsInfinity(essentialRate) || essentialRate < 0 || essentialRate > 1e6) essentialRate = 0;
        if (Double.IsNaN(restRate) || Double.IsInfinity(restRate) || restRate < 0 || restRate > 1e6) restRate = 0;
        if (lastVersion != null && (lastVersion.Length > 32 || Release.Number("v" + lastVersion) == null)) lastVersion = null;
        if (nvProfileApplied != null && nvProfileApplied.Length > 4096) nvProfileApplied = null;
        nvHeap = NvHeap.Valid(nvHeap);
        if (nvGlobalCachePrevious != null && !NvGlobalCache.Valid(nvGlobalCachePrevious)) nvGlobalCachePrevious = null;
        defenderFolders = DefenderExclusion.Recorded(defenderRoot,defenderFolders);
        if (defenderFolders == null) defenderRoot = null;
        if (!Themes.Contains(theme) || !StartPages.Contains(startPage) || !GameEntry.Consoles.Contains(console) || !Channels.Contains(channel) || !Library.Sorts.Contains(sort) ||
            library.Count > Library.Limit || library.Any(g => g == null)) throw new Problem("badSettings");
        foreach (var game in library) game.Validate();
        if (FolderPath.Enabled) {
            cache = FolderIssue.Storage(this,home,"cache",cache);
            data = FolderIssue.Storage(this,home,"data",data);
        } else {
            Files.SafeRoot(cache); Files.SafeRoot(data); Files.Separate(cache,data);
            foreach (var p in new[]{data,cache}) { Files.Separate(p,home); if (PortableMode.Overlaps(p)) throw new Problem("overlap"); }
        }
        PlayerProfiles.Clean(this,home);
    }
    internal Preferences For(GameEntry game) {
        var effective = Files.Json.Deserialize<Preferences>(Files.Json.Serialize(this));
        effective.library = new List<GameEntry>();
        effective.preload = game.preload;
        if (game.ownMods) {
            effective.mods = Mods.Clean(game.mods);
            effective.scriptHooks = Mods.CleanHooks(game.scriptHooks);
        }
        return effective;
    }
    static Preferences First(string home) { return new Preferences { language = InterfaceLanguages.Picked(home) ?? "system" }; }
    internal static Preferences Load(string home) {
        string file = Path.Combine(home,"settings");
        if (!File.Exists(file)) { var fresh = First(home); fresh.Validate(home); return fresh; }
        var raw = ReadHeld(file);
        var props = Files.Json.Deserialize<Dictionary<string,object>>(raw);
        if (props == null || !props.ContainsKey("schema_version")) throw new Problem("badSettings");
        var prefs = Files.Json.Deserialize<Preferences>(raw);
        PortableMode.Follow(prefs);
        object single;
        if (props.TryGetValue("executable",out single)) Library.Adopt(prefs,single as string);
        if (!props.ContainsKey("sessionLog")) prefs.sessionLog = true;
        if (!props.ContainsKey("qolDiscordPresence")) prefs.qolDiscordPresence = true;
        prefs.discordHidden = !prefs.qolDiscordPresence;
        if (!props.ContainsKey("nvProfile")) prefs.nvProfile = true;
        if (!props.ContainsKey("nvGlobalCache")) prefs.nvGlobalCache = true;
        if (!props.ContainsKey("agentChosen")) AgentPolicy.Settle(prefs,props.ContainsKey("agentOn"),home);
        if (prefs.schema_version == 1) { prefs.recent = 8; prefs.days = 14; prefs.schema_version = 2; prefs.Write(home); }
        prefs.Validate(home);
        return prefs;
    }
    static string ReadHeld(string file) {
        for (int tries = 1; ; tries++) {
            try { return File.ReadAllText(file); }
            catch (IOException e) { if (tries == 20 || e is FileNotFoundException || e is DirectoryNotFoundException) throw; }
            System.Threading.Thread.Sleep(100);
        }
    }
    static bool Unreadable(Exception ex) {
        if (ex is Problem) return ex.Message == "badSettings";
        return ex is ArgumentException || ex is InvalidOperationException || ex is FormatException || ex is OverflowException;
    }
    internal static Preferences LoadOrRecover(string home,out string setAside) {
        setAside = null;
        try { return Load(home); }
        catch (Exception ex) {
            if (!Unreadable(ex)) throw;
            string file = Path.Combine(home,"settings");
            var fresh = First(home);
            try { fresh.Validate(home); } catch (Problem) { throw ex; }
            if (!File.Exists(file)) throw;
            string stamp = Path.Combine(home,"settings.unreadable-" + DateTime.Now.ToString("yyyyMMdd-HHmmss",System.Globalization.CultureInfo.InvariantCulture));
            setAside = stamp;
            for (int n = 2; File.Exists(setAside); n++) setAside = stamp + "-" + n;
            File.Copy(file,setAside);
            fresh.Write(home);
            return fresh;
        }
    }
    internal static Preferences LoadForReport(string home) {
        try { return Load(home); }
        catch (Exception ex) { if (!Unreadable(ex)) throw; return First(home); }
    }
    internal void Write(string home) {
        Validate(home); Directory.CreateDirectory(home);
        string file = Path.Combine(home,"settings"), temp = Files.Unique(home);
        try {
            using (var stream = new FileStream(temp,FileMode.CreateNew,FileAccess.Write,FileShare.None)) {
                byte[] bytes = Encoding.UTF8.GetBytes(Snapshot());
                stream.Write(bytes,0,bytes.Length); stream.Flush(true);
            }
            Files.Publish(temp,file);
        } finally { File.Delete(temp); }
    }
}

internal static class CacheKeeper {
    internal const string KeyFile = "cache-key.txt", OldFolder = "old";
    internal static string Recorded(string cache) {
        try {
            string file = Path.Combine(cache,KeyFile);
            if (!File.Exists(file)) return null;
            string key = File.ReadAllText(file).Trim();
            return key.Length == 0 ? null : key;
        } catch (Exception e) { if (e is IOException || e is UnauthorizedAccessException) return null; throw; }
    }
    internal static bool Note(string cache,string key) {
        if (String.IsNullOrEmpty(key) || String.IsNullOrEmpty(cache) || Recorded(cache) == key) return false;
        Directory.CreateDirectory(cache);
        Files.WriteAtomic(Path.Combine(cache,KeyFile),key + "\n");
        return true;
    }
    static readonly string[] SetAside = {"shared-shaders","shared-blobs","shaders","series-x-shaders","series-s-shaders",
        "series-x-pipelines-series-x-blobs","series-s-pipelines-series-s-blobs",KeyFile};
    internal static List<string> Old(string cache) {
        string old = Path.Combine(cache,OldFolder);
        if (!Directory.Exists(old)) return new List<string>();
        DateTime at;
        return Directory.GetDirectories(old).Where(f => (File.GetAttributes(f) & FileAttributes.ReparsePoint) == 0
            && DateTime.TryParseExact(Path.GetFileName(f),"yyyyMMdd-HHmmss",System.Globalization.CultureInfo.InvariantCulture,System.Globalization.DateTimeStyles.None,out at)
            && Directory.EnumerateFileSystemEntries(f).All(e => SetAside.Contains(Path.GetFileName(e),Files.Names))).ToList();
    }
    internal static long OldSize(string cache) { return Old(cache).Sum(f => Files.Size(f)); }
    internal static void DeleteOld(string cache) {
        foreach (string folder in Old(cache)) Files.RemoveTree(folder);
        string old = Path.Combine(cache,OldFolder);
        if (Directory.Exists(old) && !Directory.EnumerateFileSystemEntries(old).Any()) Directory.Delete(old);
    }
}

internal static class Relocation {
    internal static Func<string,long> Largest = folder => {
        try { return new DriveInfo(Path.GetPathRoot(Path.GetFullPath(folder))).DriveFormat.StartsWith("FAT",StringComparison.OrdinalIgnoreCase) ? UInt32.MaxValue : Int64.MaxValue; }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return Int64.MaxValue; }
    };
    internal static void Sizes(IEnumerable<long> files,string dest) {
        long largest = Largest(dest);
        if (files.Any(bytes => bytes > largest)) throw new Problem("driveFat32");
    }
    internal static void Room(string source,string dest,Func<string,long> free) {
        var sizes = Directory.Exists(source) ? Files.Tree(source).Where(File.Exists).Select(p => new FileInfo(p).Length).ToList() : new List<long>();
        long need = sizes.Sum() + FormerFolders.Margin;
        string parent = Path.GetDirectoryName(Files.Full(dest));
        Sizes(sizes,parent);
        long have = free(parent);
        if (have >= 0 && have < need) throw new Problem("moveNoRoom",Path.GetPathRoot(parent).TrimEnd('\\'),(need + (1 << 20) - 1) >> 20,have >> 20);
    }
    internal const int CopyBuffer = 131072;
    internal static void CopyChecked(string source,string target,byte[] buffer,Action<int> read) {
        using (var input = File.OpenRead(source))
        using (var output = new FileStream(target,FileMode.CreateNew)) {
            for (int n; (n = input.Read(buffer,0,buffer.Length)) != 0; ) { output.Write(buffer,0,n); read(n); }
            output.Flush(true); input.Position = output.Position = 0;
            if (Files.Hash(input) != Files.Hash(output)) throw new Problem("checksum");
        }
        Files.Date(target,File.GetLastWriteTimeUtc(source));
    }
    internal static void Move(string source, string dest, Action<int> progress, Action<bool> selectDestination, Action<string> say = null) {
        Files.SafeRoot(source); Files.SafeRoot(dest); Files.Separate(source,dest);
        if (File.Exists(dest) || Directory.Exists(dest)) throw new Problem("destinationExists");
        string stage = Files.Unique(Path.GetDirectoryName(dest));
        string parked = Files.Unique(Path.GetDirectoryName(source));
        Directory.CreateDirectory(stage);
        try {
            var paths = Files.Tree(source).ToList();
            long total = paths.Where(File.Exists).Sum(p => new FileInfo(p).Length), copied = 0;
            int reported = -1;
            var buffer = new byte[CopyBuffer];
            foreach (string path in paths) {
                var target = Path.Combine(stage,path.Substring(source.TrimEnd('\\').Length + 1));
                if (Directory.Exists(path)) { Directory.CreateDirectory(target); continue; }
                CopyChecked(path,target,buffer,n => {
                    copied += n;
                    int percent = (int)(copied * 100 / Math.Max(total,1));
                    if (reported != percent) { progress(percent); reported = percent; }
                });
            }
            Files.MoveFolder(stage,dest,Updater.JournalTries);
            try { selectDestination(true); } catch { Files.MoveFolder(dest,stage); throw; }
            try {
                if (Directory.Exists(source)) {
                    Files.MoveFolder(source,parked,Updater.JournalTries);
                    var copiedNames = new HashSet<string>(Files.Tree(dest).Select(p => p.Substring(dest.Length)),Files.Names);
                    foreach (var original in Files.Tree(parked)) {
                        string suffix = original.Substring(parked.Length);
                        if (!copiedNames.Remove(suffix)) throw new Problem("sourceChanged");
                        string target = dest + suffix;
                        if (Directory.Exists(original) != Directory.Exists(target)) throw new Problem("sourceChanged");
                        if (File.Exists(original)) using (var a = File.OpenRead(original)) using (var b = File.OpenRead(target))
                            if (Files.Hash(a) != Files.Hash(b)) throw new Problem("sourceChanged");
                    }
                    if (copiedNames.Count != 0) throw new Problem("sourceChanged");
                }
            } catch {
                if (Directory.Exists(parked)) try { Files.MoveFolder(parked,source); } catch {
                    (say ?? SaveFiles.Say)("Storage: putting " + source + " back failed; what it held is kept in " + parked + ", and Indica uses the copy in " + dest);
                    throw;
                }
                selectDestination(false);
                Files.MoveFolder(dest,stage); throw;
            }
        } finally { Files.RemoveTree(stage); }
        try { Files.RemoveTree(parked); }
        catch (IOException) { throw new Problem("sourceCleanup"); }
        catch (UnauthorizedAccessException) { throw new Problem("sourceCleanup"); }
        progress(100);
    }
}

internal static class FormerFolders {
    internal static readonly string[] Kinds = {"data","cache"};
    internal const string BackupPrefix = "saves-before-move-";
    internal const long Margin = 512L * 1024 * 1024;
    internal static string Today(string local,string kind) { return Path.Combine(local,"Indica",kind); }
    internal sealed class Outcome {
        internal string Kind, From, To;
        internal string Result;
        internal Exception Error;
        internal string Backup, Leftover;
        internal long Free, Need;
        internal int Count;
        internal long Bytes;
        internal bool Copied;
    }
    static string Get(Preferences p,string kind) { return kind == "cache" ? p.cache : p.data; }
    static void Set(Preferences p,string kind,string path) { if (kind == "cache") p.cache = path; else p.data = path; }
    static bool Expected(Exception e) {
        return e is IOException || e is UnauthorizedAccessException || e is Problem || e is ArgumentException || e is NotSupportedException || e is System.Security.SecurityException;
    }
    internal static bool Candidate(string saved,string local,string kind) {
        try {
            string full = Files.Full(saved), parent = Path.GetDirectoryName(full);
            if (parent == null || !Files.Names.Equals(Path.GetFileName(full),kind)) return false;
            string name = Path.GetFileName(parent), grand = Path.GetDirectoryName(parent);
            return grand != null && name.Length > 0 && !Leftovers.Spared(name) && Files.Names.Equals(grand.TrimEnd('\\'),Files.Full(local));
        } catch (Exception e) { if (Expected(e)) return false; throw; }
    }
    internal static bool Signed(string folder,string kind) {
        try {
            if (!Directory.Exists(folder)) return false;
            if (kind == "data")
                return Directory.EnumerateDirectories(folder).Any(t => Title(Path.GetFileName(t)) && Directory.Exists(Path.Combine(t,"saves")) && Benchmark.Settled(t));
            string keyFile = Path.Combine(folder,CacheKeeper.KeyFile);
            if (File.Exists(keyFile) && new FileInfo(keyFile).Length <= 256) {
                string key = File.ReadAllText(keyFile).Trim();
                if (key.Length == 64 && key.All(c => (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f'))) return true;
            }
            foreach (string console in GameEntry.Consoles) {
                string pipelines = Path.Combine(Engine.CacheFor(folder,console),"pipelines");
                if (Directory.Exists(pipelines) && Directory.EnumerateFiles(pipelines,Engine.PipelinesFile,SearchOption.AllDirectories).Any(f => Engine.Tagged(f,false))) return true;
            }
            return false;
        } catch (Exception e) { if (Expected(e)) return false; throw; }
    }
    static bool Title(string name) { return name != null && name.Length == 8 && name.All(Uri.IsHexDigit); }
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern bool GetDiskFreeSpaceExW(string folder,out long free,IntPtr total,IntPtr whole);
    static string Nearest(string path) {
        string at = Files.Full(path);
        while (at != null && !Directory.Exists(at)) at = Path.GetDirectoryName(at);
        return at;
    }
    internal static string Drive(string path) {
        try {
            string at = Nearest(path), final = at == null ? null : Confined.FinalFolder(at);
            return Path.GetPathRoot(Confined.Plain(final) ? final : Files.Full(path)).TrimEnd('\\');
        } catch (Exception e) { if (FolderPath.Expected(e)) return ""; throw; }
    }
    internal static bool SameDisk(string a,string b) { return Files.Names.Equals(Drive(a),Drive(b)); }
    internal static long Free(string path) {
        try {
            long free;
            foreach (string at in new[]{ Nearest(path),Path.GetPathRoot(Files.Full(path)) })
                if (at != null && GetDiskFreeSpaceExW(at,out free,IntPtr.Zero,IntPtr.Zero)) return free;
            return -1;
        }
        catch (Exception e) { if (e is ArgumentException || e is IOException || e is UnauthorizedAccessException || e is Problem) return -1; throw; }
    }
    internal static List<Outcome> Run(Preferences prefs,string home,string local,Func<bool> busy,Func<string,string,bool> sameDisk,Func<string,long> free,DateTime now) {
        // Option A: Indica never moves, merges or backs up another product's cache or data folder automatically.
        return new List<Outcome>();
    }
    static void Log(string home,string line) { if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,line); }
    internal static string Line(Outcome o) {
        string from = Product.Shown(o.From), to = Product.Shown(o.To), saves = o.Backup != null ? "saves copied first to " + Product.Shown(o.Backup) : null;
        if (o.Result == "moved" || o.Result == "merged")
            return "Storage: the " + o.Kind + " folder moved from " + from + " to " + to + " (" + (o.Result == "merged" ? "into the folder already there, " : "")
                + (o.Copied ? "copied to the other disk and checked" : "renamed on its disk") + (o.Copied || o.Result == "merged" ? ": " + o.Count + " files, " + (o.Bytes >> 20) + " MB" : "")
                + (saves != null ? "; " + saves : "") + (o.Leftover != null ? "; " + o.Leftover : "") + "), the settings name it";
        return "Storage: the " + o.Kind + " folder stays in " + from + ", not moved to " + to + ": " + Reason(o) + (saves != null ? " (" + saves + ")" : "");
    }
    static string Reason(Outcome o) {
        var p = o.Error as Problem;
        if (p != null && p.Message == "formerTaken") return "that folder already holds files of the same names";
        if (p != null && p.Message == "formerNoRoom") return (o.Free >> 20) + " MB free on its disk, " + (o.Need >> 20) + " MB needed";
        if (p != null) return p.Message + (p.Args.Length > 0 ? " (" + String.Join(", ",p.Args) + ")" : "");
        return o.Error == null ? "unknown" : o.Error.GetType().Name + ": " + o.Error.Message;
    }
    static Outcome MoveOne(Preferences prefs,string home,string local,string kind,Func<string,string,bool> sameDisk,Func<string,long> free,DateTime now) {
        string saved = Get(prefs,kind);
        var o = new Outcome { Kind = kind, From = saved, To = Today(local,kind) };
        try {
            string from = o.From = Files.Full(saved), to = o.To = Files.Full(o.To);
            Set(prefs,kind,to);
            try { prefs.Validate(home); } finally { Set(prefs,kind,saved); }
            foreach (var game in prefs.library) {
                string root;
                try { root = Installation.Select(game.path).Root; }
                catch (Exception e) { if (Expected(e)) continue; throw; }
                Files.Separate(to,root);
            }
            Action<bool> select = useNew => {
                Set(prefs,kind,useNew ? to : saved);
                try { prefs.Write(home); } catch { Set(prefs,kind,saved); throw; }
            };
            if (File.Exists(to)) throw new Problem("formerTaken",to);
            Files.SafeRoot(from); Files.SafeRoot(to); Files.Separate(from,to);
            bool rename = sameDisk(from,to), merge = Directory.Exists(to);
            o.Copied = !rename;
            int count = 0, already = 0; long bytes = 0, there = 0;
            if (merge || !rename) bytes = Measure(from,out count);
            o.Count = count; o.Bytes = bytes;
            if (merge) {
                if (Collides(from,to)) throw new Problem("formerTaken",to);
                there = Measure(to,out already);
            }
            var titles = kind == "data" ? Directory.GetDirectories(from).Where(t => Directory.Exists(Path.Combine(t,"saves"))).ToList() : new List<string>();
            long saves = 0;
            foreach (string title in titles) { int files; saves += Measure(Path.Combine(title,"saves"),out files); }
            long need = saves + (rename ? 0 : bytes + Margin), have = need > 0 ? free(to) : -1;
            if (have >= 0 && have < need) { o.Free = have; o.Need = need; throw new Problem("formerNoRoom",have,need); }
            if (titles.Count > 0) o.Backup = Backup(local,titles,now);
            if (merge) {
                o.Leftover = Merge(from,to,rename,count,bytes,already,there,select);
                o.Result = "merged";
            } else if (rename) {
                Directory.CreateDirectory(Path.GetDirectoryName(to));
                Files.MoveFolder(from,to,Updater.JournalTries);
                try { select(true); } catch { Files.MoveFolder(to,from); throw; }
                o.Result = "moved";
            } else {
                try {
                    Relocation.Move(from,to,n => {},useNew => {
                        int c = 0; long b = useNew ? Measure(to,out c) : 0;
                        if (useNew && (c != count || b != bytes)) throw new Problem("sourceChanged");
                        select(useNew);
                    });
                } catch (Problem p) {
                    if (p.Message != "sourceCleanup") throw;
                    o.Leftover = "Windows did not delete all of the former copy";
                }
                o.Result = "moved";
            }
            return o;
        } catch (Exception e) {
            if (!Expected(e)) throw;
            Set(prefs,kind,saved);
            o.Result = "kept"; o.Error = e;
            return o;
        }
    }
    static long Measure(string root,out int count) {
        count = 0; long bytes = 0;
        if (!Directory.Exists(root)) return 0;
        foreach (string path in Files.Tree(root)) {
            var info = new FileInfo(path);
            if (!info.Exists) continue;
            count++; bytes += info.Length;
        }
        return bytes;
    }
    static bool Collides(string from,string to) {
        foreach (string entry in Files.Tree(from)) {
            string target = to + entry.Substring(from.Length);
            if (File.Exists(target) || (Directory.Exists(target) && !Directory.Exists(entry))) return true;
        }
        return false;
    }
    static void CopyChecked(string source,string target,List<string> made) {
        using (var output = new FileStream(target,FileMode.CreateNew)) {
            made.Add(target);
            using (var input = File.OpenRead(source)) {
                input.CopyTo(output,131072); output.Flush(true);
                input.Position = output.Position = 0;
                if (Files.Hash(input) != Files.Hash(output)) throw new Problem("checksum");
            }
        }
        Files.Date(target,File.GetLastWriteTimeUtc(source));
    }
    static string Backup(string local,List<string> titles,DateTime now) {
        string stamp = Path.Combine(local,"Indica",BackupPrefix + now.ToString("yyyyMMdd-HHmmss",System.Globalization.CultureInfo.InvariantCulture)), folder = stamp;
        for (int n = 2; Directory.Exists(folder) || File.Exists(folder); n++) folder = stamp + "-" + n;
        try {
            var made = new List<string>();
            foreach (string title in titles) {
                string saves = Path.Combine(title,"saves"), copy = Path.Combine(folder,Path.GetFileName(title),"saves");
                Directory.CreateDirectory(copy);
                foreach (string entry in Files.Tree(saves).ToList()) {
                    string target = copy + entry.Substring(saves.Length);
                    if (Directory.Exists(entry)) Directory.CreateDirectory(target); else CopyChecked(entry,target,made);
                }
                int a, b;
                if (Measure(saves,out a) != Measure(copy,out b) || a != b) throw new Problem("checksum");
            }
            return folder;
        } catch {
            try { Files.RemoveTree(folder); } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is Problem)) throw; }
            throw;
        }
    }
    static string Merge(string from,string to,bool rename,int count,long bytes,int already,long there,Action<bool> select) {
        var renamed = new List<KeyValuePair<string,string>>();
        var made = new List<string>();
        try {
            if (rename) Rename(from,to,renamed);
            else foreach (string entry in Files.Tree(from).ToList()) {
                string target = to + entry.Substring(from.Length);
                if (!Directory.Exists(entry)) CopyChecked(entry,target,made);
                else if (!Directory.Exists(target)) { Directory.CreateDirectory(target); made.Add(target); }
            }
            int after, left;
            long size = Measure(to,out after);
            Measure(from,out left);
            if (after != already + count || size != there + bytes || (rename && left != 0)) throw new Problem("sourceChanged");
            select(true);
        } catch (Exception failure) {
            int lost = 0;
            for (int i = renamed.Count - 1; i >= 0; i--) {
                try {
                    Shift(renamed[i].Value,renamed[i].Key);
                } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException)) throw; lost++; }
            }
            for (int i = made.Count - 1; i >= 0; i--) {
                try {
                    if (File.Exists(made[i])) File.Delete(made[i]);
                    else if (Directory.Exists(made[i]) && !Directory.EnumerateFileSystemEntries(made[i]).Any()) Directory.Delete(made[i]);
                } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException)) throw; }
            }
            if (lost > 0) throw new IOException(failure.Message + " (" + lost + " entries not put back in the former folder)",failure);
            throw;
        }
        try {
            if (rename && Files.Tree(from).Any(File.Exists)) return "files left in the former folder";
            Files.RemoveTree(from);
            return null;
        } catch (Exception e) {
            if (!(e is IOException || e is UnauthorizedAccessException || e is Problem)) throw;
            return "Windows did not delete all of the former folder (" + e.Message + ")";
        }
    }
    static void Shift(string from,string to) {
        if (Directory.Exists(from)) Files.MoveFolder(from,to,Updater.JournalTries); else Files.Patiently(from,() => File.Move(from,to),Updater.JournalTries);
    }
    static void Rename(string from,string to,List<KeyValuePair<string,string>> renamed) {
        foreach (string entry in Directory.GetFileSystemEntries(from)) {
            string target = Path.Combine(to,Path.GetFileName(entry));
            bool folder = Directory.Exists(entry);
            if (folder && Directory.Exists(target)) { Rename(entry,target,renamed); continue; }
            Shift(entry,target);
            renamed.Add(new KeyValuePair<string,string>(entry,target));
        }
    }
}
}
