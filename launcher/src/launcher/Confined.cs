// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;

namespace Coroq {
internal static class Confined {
    internal static readonly string[] Permitted = {"benchmarks","sessions","games","presets","agent","cli","live"};
    internal const string Work = "cli\\work";

    [DllImport("kernel32.dll",CharSet = CharSet.Unicode,SetLastError = true)]
    static extern uint GetFinalPathNameByHandleW(SafeFileHandle handle,StringBuilder path,uint size,uint flags);
    [DllImport("kernel32.dll",CharSet = CharSet.Unicode,SetLastError = true)]
    static extern SafeFileHandle CreateFileW(string name,uint access,uint share,IntPtr security,uint disposition,uint flags,IntPtr template);
    [DllImport("kernel32.dll",CharSet = CharSet.Unicode,SetLastError = true)]
    static extern bool CreateDirectoryW(string name,IntPtr security);
    [DllImport("kernel32.dll",CharSet = CharSet.Unicode,SetLastError = true)]
    static extern bool MoveFileExW(string from,string to,uint flags);
    [StructLayout(LayoutKind.Sequential)]
    struct FileInformation {
        public uint Attributes, CreatedLow, CreatedHigh, AccessedLow, AccessedHigh, WrittenLow, WrittenHigh, Volume, SizeHigh, SizeLow, Links, IndexHigh, IndexLow;
    }
    [DllImport("kernel32.dll",SetLastError = true)]
    static extern bool GetFileInformationByHandle(SafeFileHandle handle,out FileInformation info);
    const uint ReadAttributes = 0x80, ListFolder = 0x1, ShareRead = 0x1, ShareWrite = 0x2, ShareDelete = 0x4, OpenExisting = 3, BackupSemantics = 0x02000000;
    const uint ReplaceExisting = 0x1, WriteThrough = 0x8;
    const uint GenericRead = 0x80000000, GenericWrite = 0x40000000, OpenAlways = 4, OpenReparsePoint = 0x00200000, NormalFile = 0x80;
    const int AlreadyExists = 183;

    internal static bool Plain(string path) {
        if (String.IsNullOrEmpty(path) || path.Length > 1024) return false;
        if (path.Length < 3 || !Char.IsLetter(path[0]) || path[1] != ':' || (path[2] != '\\' && path[2] != '/')) return false;
        for (int i = 0; i < path.Length; i++) {
            char c = path[i];
            if (c < ' ' || c == '*' || c == '?' || c == '"' || c == '<' || c == '>' || c == '|' || (c == ':' && i != 1)) return false;
        }
        foreach (var part in path.Substring(3).Split('\\','/')) {
            if (part.Length == 0) continue;
            if (part == "." || part == ".." || part.EndsWith(".",StringComparison.Ordinal) || part.EndsWith(" ",StringComparison.Ordinal)) return false;
        }
        return true;
    }
    internal static string Whole(string path) {
        var parts = path.Substring(3).Split(new[]{'\\','/'},StringSplitOptions.RemoveEmptyEntries);
        return Char.ToUpperInvariant(path[0]) + ":\\" + String.Join("\\",parts);
    }
    internal static bool Name(string name) {
        return !String.IsNullOrEmpty(name) && name.Length <= 255 && name.IndexOfAny(new[]{'\\','/',':'}) < 0 && Plain("C:\\" + name);
    }

    [ThreadStatic] static string rootAsked, rootWhole, rootFinal;
    internal static string Root(string home) {
        if (home == null) return null;
        if (rootAsked == home && rootWhole != null) return rootWhole;
        if (!Plain(home)) return null;
        string whole = Whole(home);
        try {
            if (!Directory.Exists(whole) || (File.GetAttributes(whole) & FileAttributes.ReparsePoint) != 0) return null;
        } catch (Exception e) { if (Diagnostics.Unavailable(e)) return null; throw; }
        string final = FinalFolder(whole);
        if (final == null || final.StartsWith(@"\\",StringComparison.Ordinal)) return null;
        rootAsked = home; rootWhole = whole; rootFinal = final.TrimEnd('\\');
        return whole;
    }
    internal static string RootIdentity(string home) { return Root(home) == null ? null : rootFinal; }
    internal static string Final(SafeFileHandle handle) {
        var b = new StringBuilder(1024);
        uint n = GetFinalPathNameByHandleW(handle,b,(uint)b.Capacity,0);
        if (n >= b.Capacity) { b = new StringBuilder((int)n + 1); n = GetFinalPathNameByHandleW(handle,b,(uint)b.Capacity,0); }
        if (n == 0 || n >= b.Capacity) return null;
        return Unprefixed(b.ToString());
    }
    internal static string Unprefixed(string p) {
        if (p.StartsWith(@"\\?\UNC\",StringComparison.Ordinal)) return @"\\" + p.Substring(8);
        return p.StartsWith(@"\\?\",StringComparison.Ordinal) ? p.Substring(4) : p;
    }
    internal static string FinalFolder(string folder) {
        using (var h = CreateFileW(folder,ReadAttributes,ShareRead | ShareWrite | ShareDelete,IntPtr.Zero,OpenExisting,BackupSemantics,IntPtr.Zero))
            return h.IsInvalid ? null : Final(h);
    }

    internal static string Check(string home,string path,out string reason) {
        reason = "outside_root";
        string root = Root(home);
        if (root == null || !Plain(path)) return null;
        string whole = Whole(path);
        if (!whole.StartsWith(root + "\\",StringComparison.OrdinalIgnoreCase)) return null;
        var rel = whole.Substring(root.Length + 1).Split('\\');
        if (!Permitted.Contains(rel[0],StringComparer.OrdinalIgnoreCase)) return null;
        string at = root;
        foreach (string part in rel) {
            at += "\\" + part;
            try {
                if ((File.Exists(at) || Directory.Exists(at)) && (File.GetAttributes(at) & FileAttributes.ReparsePoint) != 0) return null;
            } catch (Exception e) { if (Diagnostics.Unavailable(e)) return null; throw; }
        }
        reason = null;
        return whole;
    }
    static bool Same(string whole,string final) {
        if (final == null || rootFinal == null || !whole.StartsWith(rootWhole + "\\",StringComparison.OrdinalIgnoreCase)) return false;
        return String.Equals(final.TrimEnd('\\'),rootFinal + whole.Substring(rootWhole.Length),StringComparison.OrdinalIgnoreCase);
    }
    internal static bool FileExists(string home,string path) { string reason, whole = Check(home,path,out reason); return whole != null && File.Exists(whole); }
    internal static bool FolderExists(string home,string path) { string reason, whole = Check(home,path,out reason); return whole != null && Directory.Exists(whole); }

    internal static FileStream OpenRead(string home,string path,out string reason,Action beforeOpen = null) {
        string whole = Check(home,path,out reason);
        if (whole == null) return null;
        if (!File.Exists(whole)) { reason = "not_found"; return null; }
        if (beforeOpen != null) beforeOpen();
        return OpenPlain(whole,out reason);
    }
    internal const string InUse = "in_use";
    const int SharingViolation = 32;
    static FileStream OpenPlain(string whole,out string reason) {
        SafeFileHandle handle;
        for (int attempt = 1; ; attempt++) {
            handle = CreateFileW(whole,GenericRead,ShareRead | ShareWrite,IntPtr.Zero,OpenExisting,OpenReparsePoint,IntPtr.Zero);
            if (!handle.IsInvalid) break;
            bool held = Marshal.GetLastWin32Error() == SharingViolation;
            handle.Dispose();
            reason = held ? InUse : "not_found";
            if (!held || attempt == 5) return null;
            System.Threading.Thread.Sleep(25);
        }
        if (!PlainFile(handle) || !Same(whole,Final(handle))) { handle.Dispose(); reason = "outside_root"; return null; }
        reason = null;
        return new FileStream(handle,FileAccess.Read);
    }
    static bool PlainFile(SafeFileHandle handle) {
        FileInformation info;
        return GetFileInformationByHandle(handle,out info) && ((FileAttributes)info.Attributes & (FileAttributes.Directory | FileAttributes.ReparsePoint)) == 0 && info.Links <= 1;
    }
    internal static bool SameFile(string one,string other) {
        FileInformation a, b;
        using (var first = new FileStream(one,FileMode.Open,FileAccess.Read,FileShare.ReadWrite | FileShare.Delete))
        using (var second = new FileStream(other,FileMode.Open,FileAccess.Read,FileShare.ReadWrite | FileShare.Delete))
            return GetFileInformationByHandle(first.SafeFileHandle,out a) && GetFileInformationByHandle(second.SafeFileHandle,out b)
                && a.Links > 1 && a.Volume == b.Volume && a.IndexHigh == b.IndexHigh && a.IndexLow == b.IndexLow;
    }
    internal static string ReadText(string home,string path,long most) { string reason; return ReadText(home,path,most,out reason); }
    internal static string ReadText(string home,string path,long most,out string reason) {
        using (var stream = OpenRead(home,path,out reason)) {
            if (stream == null) return null;
            return Text(stream,most,Path.GetFileName(path));
        }
    }
    static string Text(Stream stream,long most,string name) {
        var bytes = new MemoryStream();
        var buffer = new byte[65536];
        int n;
        while ((n = stream.Read(buffer,0,buffer.Length)) > 0) {
            if (bytes.Length + n > most) throw new InvalidDataException(name + " is larger than " + most + " bytes");
            bytes.Write(buffer,0,n);
        }
        return new UTF8Encoding(false).GetString(bytes.ToArray()).TrimStart('\uFEFF');
    }
    internal static Dictionary<string,object> ReadJson(string home,string path,long most) {
        string text;
        try { text = ReadText(home,path,most); } catch (Exception e) { if (e is InvalidDataException || Diagnostics.Unavailable(e)) return null; throw; }
        if (text == null) return null;
        try { return Files.Json.Deserialize<Dictionary<string,object>>(text); }
        catch (Exception e) { if (e is ArgumentException || e is InvalidOperationException) return null; throw; }
    }
    internal static IEnumerable<string> ReadLines(string home,string path,int line = 65536,long total = 512L << 20) {
        string reason;
        var stream = OpenRead(home,path,out reason);
        if (stream == null) yield break;
        using (var reader = new StreamReader(stream,Encoding.UTF8)) {
            var b = new StringBuilder();
            long read = 0;
            int c;
            while ((c = reader.Read()) >= 0) {
                if (++read > total) yield break;
                if (c == '\n') { yield return b.ToString().TrimEnd('\r'); b.Clear(); continue; }
                if (b.Length < line) b.Append((char)c);
            }
            if (b.Length > 0) yield return b.ToString().TrimEnd('\r');
        }
    }
    internal static Func<Stream> InputProbe;
    internal static string ReadInput(long most) {
        using (var input = InputProbe != null ? InputProbe() : Console.OpenStandardInput()) return Text(input,most,"the input");
    }
    internal static string Folder(string home,string folder,out string reason) {
        string whole = Check(home,folder,out reason);
        if (whole == null) return null;
        if (!Directory.Exists(whole)) { reason = "not_found"; return null; }
        reason = "outside_root";
        if (!Same(whole,FinalFolder(whole))) return null;
        try { if (new DirectoryInfo(whole).EnumerateFileSystemInfos().Any(i => (i.Attributes & FileAttributes.ReparsePoint) != 0)) return null; }
        catch (Exception e) { if (Diagnostics.Unavailable(e)) return null; throw; }
        reason = null;
        return whole;
    }
    internal static List<string> Entries(string home,string folder,string pattern,bool folders,bool strict = false) {
        string reason, whole = Folder(home,folder,out reason);
        if (whole == null) {
            if (strict) throw new IOException(reason ?? "outside_root");
            return new List<string>();
        }
        try {
            var info = new DirectoryInfo(whole);
            IEnumerable<FileSystemInfo> all = folders ? (IEnumerable<FileSystemInfo>)info.EnumerateDirectories(pattern) : info.EnumerateFiles(pattern);
            return all.Where(i => (i.Attributes & FileAttributes.ReparsePoint) == 0).Select(i => whole + "\\" + i.Name).ToList();
        } catch (Exception e) { if (!strict && Diagnostics.Unavailable(e)) return new List<string>(); throw; }
    }
    internal static Tuple<long,DateTime> Stat(string home,string path) {
        string reason;
        using (var s = OpenRead(home,path,out reason)) {
            if (s == null) return null;
            return Tuple.Create(s.Length,File.GetLastWriteTimeUtc(Check(home,path,out reason)));
        }
    }

    internal sealed class Held : IDisposable {
        internal string Path { get; private set; }
        readonly List<SafeFileHandle> handles = new List<SafeFileHandle>();

        internal void Enter(string path,string expected) {
            var handle = CreateFileW(path,ListFolder | ReadAttributes,ShareRead | ShareWrite,IntPtr.Zero,OpenExisting,
                BackupSemantics | OpenReparsePoint,IntPtr.Zero);
            try {
                FileInformation info;
                if (handle.IsInvalid || !GetFileInformationByHandle(handle,out info)
                    || ((FileAttributes)info.Attributes & (FileAttributes.Directory | FileAttributes.ReparsePoint)) != FileAttributes.Directory
                    || !String.Equals(Final(handle),expected,StringComparison.OrdinalIgnoreCase))
                    throw new IOException("outside_root: " + System.IO.Path.GetFileName(path));
                handles.Add(handle);
                Path = path;
            } catch { handle.Dispose(); throw; }
        }
        public void Dispose() {
            for (int i = handles.Count - 1; i >= 0; i--) handles[i].Dispose();
            handles.Clear();
        }
    }
    static Held HoldPath(string home,string folder,bool create) {
        string reason, whole = Check(home,folder,out reason);
        if (whole == null) throw new IOException("outside_root: " + System.IO.Path.GetFileName(folder));
        var held = new Held();
        try {
            string at = rootWhole, expected = rootFinal;
            held.Enter(at,expected);
            foreach (string part in whole.Substring(at.Length + 1).Split('\\')) {
                at += "\\" + part;
                expected += "\\" + part;
                if (create && !Directory.Exists(at) && !CreateDirectoryW(at,IntPtr.Zero) && Marshal.GetLastWin32Error() != AlreadyExists)
                    throw new IOException("cannot make " + part);
                held.Enter(at,expected);
            }
            return held;
        } catch { held.Dispose(); throw; }
    }
    internal static bool CanCreate { get { return Product.Enabled("COROQ_CLI_CREATE_DIRS"); } }
    internal static Held Make(string home,string folder) {
        return HoldPath(home,folder,CanCreate);
    }
    internal static Held Open(string home,string folder) {
        var held = HoldPath(home,folder,false);
        try {
            string reason;
            if (Folder(home,held.Path,out reason) == null) throw new IOException("outside_root: " + System.IO.Path.GetFileName(folder));
            return held;
        } catch { held.Dispose(); throw; }
    }
    internal static Held Reserve(string home,string parent,string stem,bool exact = false) {
        if (!Name(stem)) throw new IOException("not a folder's name: " + stem);
        if (!CanCreate) throw new IOException("directory creation disabled");
        var held = Make(home,parent);
        try {
            for (int n = 1; n < 100; n++) {
                string at = held.Path + "\\" + (n == 1 ? stem : stem + "-" + n);
                if (CreateDirectoryW(at,IntPtr.Zero)) {
                    held.Enter(at,rootFinal + at.Substring(rootWhole.Length));
                    return held;
                }
                if (Marshal.GetLastWin32Error() != AlreadyExists || exact) throw new IOException("cannot reserve " + System.IO.Path.GetFileName(at));
            }
            throw new IOException("no new folder for " + stem);
        } catch { held.Dispose(); throw; }
    }
    internal sealed class Scratch : IDisposable {
        readonly string home;
        readonly Held held;
        internal string Path { get { return held.Path; } }
        internal Scratch(string home) { this.home = home; held = Reserve(home,System.IO.Path.Combine(home,Work),Guid.NewGuid().ToString("N").Substring(0,16)); }
        public void Dispose() { string p = held.Path; held.Dispose(); try { DeleteTree(home,p); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; } }
    }

    internal static void WriteBytes(string home,string path,byte[] bytes,bool replace = true) {
        string reason, whole = Check(home,path,out reason);
        if (whole == null) throw new IOException("outside_root: " + Path.GetFileName(path));
        using (Make(home,Path.GetDirectoryName(whole))) {
            if (File.Exists(whole) && (File.GetAttributes(whole) & FileAttributes.ReparsePoint) != 0) throw new IOException("outside_root: " + Path.GetFileName(whole) + " is a link");
            string temp = Path.Combine(Path.GetDirectoryName(whole),"." + Guid.NewGuid().ToString("N") + ".part");
            try {
                using (var s = new FileStream(temp,FileMode.CreateNew,FileAccess.Write,FileShare.None)) {
                    if (!Same(temp,Final(s.SafeFileHandle))) throw new IOException("outside_root: " + Path.GetFileName(whole));
                    s.Write(bytes,0,bytes.Length);
                    s.Flush(true);
                }
                if (!MoveFileExW(temp,whole,(replace ? ReplaceExisting : 0u) | WriteThrough)) throw new IOException("cannot write " + Path.GetFileName(whole) + " (" + Marshal.GetLastWin32Error() + ")");
            } finally { if (File.Exists(temp)) File.Delete(temp); }
        }
    }
    internal static void WriteText(string home,string path,string text,bool replace = true) { WriteBytes(home,path,new UTF8Encoding(false).GetBytes(text),replace); }
    internal static void AppendLine(string home,string path,string line) {
        string reason, whole = Check(home,path,out reason);
        if (whole == null) throw new IOException("outside_root: " + Path.GetFileName(path));
        using (Make(home,Path.GetDirectoryName(whole))) {
            var handle = CreateFileW(whole,GenericWrite | ReadAttributes,ShareRead,IntPtr.Zero,OpenAlways,NormalFile | OpenReparsePoint,IntPtr.Zero);
            if (handle.IsInvalid) { int error = Marshal.GetLastWin32Error(); handle.Dispose(); throw new IOException("cannot open " + Path.GetFileName(whole) + " (" + error + ")"); }
            using (var s = new FileStream(handle,FileAccess.Write)) {
                if (!PlainFile(handle)) throw new IOException("outside_root: " + Path.GetFileName(whole) + " is a link or has another name");
                if (!Same(whole,Final(handle))) throw new IOException("outside_root: " + Path.GetFileName(whole));
                s.Seek(0,SeekOrigin.End);
                var bytes = new UTF8Encoding(false).GetBytes(line + "\n");
                s.Write(bytes,0,bytes.Length);
            }
        }
    }
    internal static void Delete(string home,string path) {
        string reason, whole = Check(home,path,out reason);
        if (whole == null) throw new IOException("outside_root: " + Path.GetFileName(path));
        if (!File.Exists(whole)) return;
        using (Make(home,Path.GetDirectoryName(whole))) File.Delete(whole);
    }
    internal static void Rename(string home,string from,string to) {
        string reason, a = Check(home,from,out reason), b = Check(home,to,out reason);
        if (a == null || b == null || !String.Equals(Path.GetDirectoryName(a),Path.GetDirectoryName(b),StringComparison.OrdinalIgnoreCase)) throw new IOException("outside_root");
        using (Make(home,Path.GetDirectoryName(a)))
            if (File.Exists(a) && !MoveFileExW(a,b,ReplaceExisting)) throw new IOException("cannot rename " + Path.GetFileName(a) + " (" + Marshal.GetLastWin32Error() + ")");
    }
    internal static void DeleteTree(string home,string folder) {
        string reason, whole = Check(home,folder,out reason);
        if (whole == null) throw new IOException("outside_root: " + Path.GetFileName(folder));
        if (!Directory.Exists(whole)) return;
        var info = new DirectoryInfo(whole);
        if (info.EnumerateFileSystemInfos("*",SearchOption.AllDirectories).Any(i => (i.Attributes & FileAttributes.ReparsePoint) != 0))
            throw new IOException("outside_root: a link inside " + Path.GetFileName(whole));
        Directory.Delete(whole,true);
    }
    internal static void CopyLauncherLog(string home,string name,string folder) {
        var bytes = RootBytes(home,name,8L << 20);
        if (bytes != null) WriteBytes(home,Path.Combine(folder,name),bytes);
    }
    static readonly string[] RootFiles = {"session.log","graphics.json","launcher.log","engine.log","overlay.toml"};
    static readonly System.Text.RegularExpressions.Regex RootReports = new System.Text.RegularExpressions.Regex(@"^crash-[A-Za-z0-9][A-Za-z0-9_.-]{0,79}\.txt$",
        System.Text.RegularExpressions.RegexOptions.IgnoreCase | System.Text.RegularExpressions.RegexOptions.CultureInvariant);
    internal static bool RootFile(string name) { return name != null && (RootFiles.Contains(name,StringComparer.OrdinalIgnoreCase) || (RootReports.IsMatch(name) && !name.Contains(".."))); }
    internal static List<string> RootEntries(string home,string pattern) {
        var found = new List<string>();
        if (Root(home) == null) return found;
        try {
            foreach (var f in new DirectoryInfo(rootWhole).EnumerateFiles(pattern))
                if ((f.Attributes & FileAttributes.ReparsePoint) == 0 && RootFile(f.Name)) found.Add(rootWhole + "\\" + f.Name);
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        return found;
    }
    static byte[] RootBytes(string home,string name,long most) {
        if (!RootFile(name) || Root(home) == null) throw new IOException("not one of the launcher's files: " + name);
        string whole = rootWhole + "\\" + name;
        if (!File.Exists(whole) || (File.GetAttributes(whole) & FileAttributes.ReparsePoint) != 0) return null;
        using (var s = new FileStream(whole,FileMode.Open,FileAccess.Read,FileShare.ReadWrite | FileShare.Delete)) {
            if (!PlainFile(s.SafeFileHandle) || !String.Equals(Final(s.SafeFileHandle),rootFinal + "\\" + name,StringComparison.OrdinalIgnoreCase) || s.Length > most) return null;
            var m = new MemoryStream(); s.CopyTo(m); return m.ToArray();
        }
    }
    internal static byte[] ReadBytes(string home,string path,long most) {
        string reason;
        using (var stream = OpenRead(home,path,out reason)) {
            if (stream == null || stream.Length > most) return null;
            var m = new MemoryStream(); stream.CopyTo(m); return m.ToArray();
        }
    }
    internal const string Capabilities = "capabilities.json", LowBase = "low_base_fps";
    internal static readonly string[] EngineFiles = {Capabilities,"notices-shown.json"}, CardStandIns = {"COROQ_CARD_AS","COROQ_CARD_EMULATE_MB"};
    internal static bool CardStandsIn() { return CardStandIns.Any(n => !String.IsNullOrWhiteSpace(Environment.GetEnvironmentVariable(n))); }
    static Dictionary<string,object> Fields(byte[] json) {
        if (json == null) return null;
        try { return Files.Json.Deserialize<Dictionary<string,object>>(new UTF8Encoding(false).GetString(json).TrimStart('\uFEFF')); }
        catch (Exception e) { if (e is ArgumentException || e is InvalidOperationException) return null; throw; }
    }
    static byte[] WithPlayersMeasure(byte[] ran,byte[] own) {
        var next = Fields(ran);
        if (next == null || !next.ContainsKey("measured_with") && !next.ContainsKey("base_fps")) return ran;
        var player = Fields(own);
        var kept = player.Get("measured_with") as Dictionary<string,object>;
        var measure = kept != null ? new Dictionary<string,object>(kept) : new Dictionary<string,object>();
        object regeneration = (next.Get("measured_with") as Dictionary<string,object>).Get("ray_regeneration");
        if (regeneration != null) measure["ray_regeneration"] = regeneration;
        next["measured_with"] = measure.Count > 0 ? measure : null;
        next["base_fps"] = player.Get("base_fps");
        var before = FrameGen.From(player);
        bool low = before != null && before.BaseFps.HasValue && before.BaseFps.Value < 40;
        var generators = (next.Get("frame_generation") as Dictionary<string,object>).Get("generators") as Dictionary<string,object> ?? new Dictionary<string,object>();
        foreach (var one in generators.Values.OfType<Dictionary<string,object>>().Select(g => g.Get("multipliers")).OfType<Dictionary<string,object>>()
            .SelectMany(m => m.Values).OfType<Dictionary<string,object>>()) {
            var warnings = one.Get("warnings") as System.Collections.ArrayList;
            if (warnings == null) continue;
            warnings.Remove(LowBase);
            if (low) warnings.Add(LowBase);
            one["warning"] = warnings.Count > 0;
        }
        return new UTF8Encoding(false).GetBytes(Files.Json.Serialize(next));
    }
    internal static void KeepEngineFiles(string home,string folder,string titleFolder) {
        foreach (string name in EngineFiles) {
            if (name == Capabilities && CardStandsIn()) continue;
            var from = Stat(home,Path.Combine(folder,name));
            if (from == null) continue;
            var to = Stat(home,Path.Combine(titleFolder,name));
            if (to != null && from.Item2 <= to.Item2) continue;
            var bytes = ReadBytes(home,Path.Combine(folder,name),MostSettings);
            if (bytes != null && name == Capabilities) bytes = WithPlayersMeasure(bytes,to == null ? null : ReadBytes(home,Path.Combine(titleFolder,name),MostSettings));
            if (bytes != null) WriteBytes(home,Path.Combine(titleFolder,name),bytes);
        }
    }
    internal static string ReadRootFile(string home,string name,long most) {
        var bytes = RootBytes(home,name,most);
        return bytes == null ? null : new UTF8Encoding(false).GetString(bytes).TrimStart('\uFEFF');
    }
    internal static string ReadChangelog(string home,out string reason) {
        string root = Root(home);
        if (root == null) { reason = "outside_root"; return null; }
        using (var stream = OpenPlain(Path.Combine(root,Changelog.CacheName),out reason)) {
            if (stream == null) return null;
            try { return Text(stream,Changelog.MaxBytes,Changelog.CacheName); }
            catch (InvalidDataException) { reason = "too_large"; return null; }
        }
    }
    internal const long MostSettings = 1L << 20;
    internal static string Snapshot(string home,string gameFile,string folder) {
        string text;
        try { text = ReadText(home,gameFile,MostSettings); }
        catch (InvalidDataException) { throw new IOException("too_large: " + Path.GetFileName(gameFile)); }
        string reason;
        if (text == null) {
            if (Check(home,gameFile,out reason) == null) throw new IOException("outside_root: " + Path.GetFileName(gameFile));
            return null;
        }
        string copy = Path.Combine(folder,Path.GetFileName(gameFile));
        WriteText(home,copy,text);
        string shown = null;
        try { shown = ReadText(home,Path.Combine(Path.GetDirectoryName(gameFile),"notices-shown.json"),64 * 1024); } catch (InvalidDataException) { }
        if (shown != null) WriteText(home,Path.Combine(folder,"notices-shown.json"),shown);
        return copy;
    }
}
}
