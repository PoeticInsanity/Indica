// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;

namespace Coroq {
internal sealed class ModFacts {
    internal const int MostNames = 512, MostFiles = 400, MostDepth = 4;
    internal const long MostBytes = 512L << 20, MostSearched = 64L << 20;
    internal const string HookEntry = "_on_title_mapped", OwnEntry = "coroq" + HookEntry;
    static readonly string[] Drawing = {"dxgi.dll","d3d11.dll","d3d12.dll","d3d10.dll","d3d9.dll","opengl32.dll","vulkan-1.dll","dcomp.dll"};
    static readonly string[] Says = {"imgui","IDXGISwapChain","CreateDXGIFactory","D3D12CreateDevice","D3D11CreateDevice"};
    static readonly string[] Programs = {".exe",".com",".scr",".bat",".cmd",".ps1",".vbs",".js",".wsf",".msi",".hta",".reg",".lnk"};
    static readonly Dictionary<string,string> Cores = new Dictionary<string,string>(StringComparer.OrdinalIgnoreCase) { {"ViceHook.dll","ViceHook"}, {"shvi_core.dll","ScriptHook"} };

    internal DllKind Kind;
    internal string Path, Loader, Entry, Version;
    internal long Bytes;
    internal readonly List<string> Imports = new List<string>(), Late = new List<string>(), Draws = new List<string>();
    internal bool Loads { get { return Kind == DllKind.Mod || Kind == DllKind.Hook; } }
    internal string Word {
        get {
            return Kind == DllKind.Hook ? "hook" : Kind == DllKind.Plugin ? "plugin" : Kind == DllKind.Narrow ? "not_64_bit" : Kind == DllKind.Wrong ? "not_a_library" : Mods.Script(Path) ? "script" : "mod";
        }
    }

    internal static ModFacts Read(string path) {
        var facts = new ModFacts { Path = path, Bytes = new FileInfo(path).Length };
        facts.Kind = Mods.KindOf(path,out facts.Loader);
        if (!facts.Loads && facts.Kind != DllKind.Plugin) return facts;
        if (facts.Kind == DllKind.Hook) Mods.KindOf(path,name => { if (name.EndsWith(HookEntry,StringComparison.Ordinal) && facts.Entry != OwnEntry) facts.Entry = name; return false; });
        using (var disk = new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.Read | FileShare.Delete))
        using (var read = new BinaryReader(disk)) {
            var tables = new Tables(disk,read);
            facts.Imports.AddRange(tables.Libraries(1,20,12));
            facts.Late.AddRange(tables.Libraries(13,32,4));
        }
        string core = facts.Kind == DllKind.Mod ? facts.Imports.FirstOrDefault(name => Cores.ContainsKey(name)) : null;
        if (core != null) facts.Loader = Cores[core];
        foreach (string name in Drawing.Where(d => facts.Imports.Concat(facts.Late).Contains(d,Files.Names))) facts.Draws.Add("imports " + name);
        foreach (string said in Find(path)) facts.Draws.Add("holds the text " + said);
        facts.Version = VersionOf(path);
        return facts;
    }
    internal List<string> Missing(IEnumerable<string> folders,string at = null) {
        var places = new[]{ at ?? System.IO.Path.GetDirectoryName(Path) }.Concat(folders ?? new string[0]).Concat(new[]{ Environment.SystemDirectory,Environment.GetFolderPath(Environment.SpecialFolder.Windows) })
            .Where(f => !String.IsNullOrEmpty(f)).ToList();
        return Imports.Where(n => !Windows(n) && Named(n)).Distinct(Files.Names).Where(n => !places.Any(f => File.Exists(System.IO.Path.Combine(f,n)))).ToList();
    }
    static bool Windows(string name) { return name.StartsWith("api-ms-",StringComparison.OrdinalIgnoreCase) || name.StartsWith("ext-ms-",StringComparison.OrdinalIgnoreCase); }
    static bool Named(string name) { return name.Length <= 128 && name.All(c => c >= ' ' && c < 127) && name.IndexOfAny(new[]{'/','\\',':',';',',','"','*','?','<','>','|'}) < 0; }
    static string VersionOf(string path) {
        try {
            string said = FileVersionInfo.GetVersionInfo(path).FileVersion;
            return String.IsNullOrWhiteSpace(said) ? null : said.Trim();
        } catch (Exception e) { if (e is IOException || e is UnauthorizedAccessException || e is ArgumentException) return null; throw; }
    }
    static List<string> Find(string path) {
        var words = Says.Select(w => Encoding.ASCII.GetBytes(w.ToLowerInvariant())).ToArray();
        var seen = new bool[words.Length];
        int most = words.Max(w => w.Length) - 1;
        using (var disk = new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.Read | FileShare.Delete,1 << 16)) {
            var block = new byte[(1 << 16) + most];
            int kept = 0, got;
            long done = 0;
            while (done < MostSearched && seen.Contains(false) && (got = disk.Read(block,kept,block.Length - kept)) > 0) {
                int size = kept + got;
                for (int i = 0; i < size; i++) if (block[i] >= (byte)'A' && block[i] <= (byte)'Z') block[i] += 32;
                for (int w = 0; w < words.Length; w++) if (!seen[w]) seen[w] = Holds(block,size,words[w]);
                kept = Math.Min(most,size);
                Buffer.BlockCopy(block,size - kept,block,0,kept);
                done += got;
            }
        }
        return Says.Where((w,i) => seen[i]).ToList();
    }
    static bool Holds(byte[] block,int size,byte[] word) {
        for (int at = Array.IndexOf(block,word[0],0,size); at >= 0 && at + word.Length <= size; at = Array.IndexOf(block,word[0],at + 1,size - at - 1)) {
            int n = 1;
            while (n < word.Length && block[at + n] == word[n]) n++;
            if (n == word.Length) return true;
        }
        return false;
    }

    sealed class Tables {
        readonly Stream disk;
        readonly BinaryReader read;
        readonly uint[] places = new uint[16];
        readonly List<uint[]> sections = new List<uint[]>();
        internal Tables(Stream disk,BinaryReader read) {
            this.disk = disk; this.read = read;
            try {
                disk.Position = 0x3C;
                long head = read.ReadUInt32();
                disk.Position = head + 6; int count = read.ReadUInt16();
                disk.Position = head + 20; int optional = read.ReadUInt16();
                disk.Position = head + 132;
                uint held = Math.Min(16,read.ReadUInt32());
                for (int i = 0; i < held; i++) { places[i] = read.ReadUInt32(); read.ReadUInt32(); }
                disk.Position = head + 24 + optional;
                for (int i = 0; i < count; i++) {
                    var row = read.ReadBytes(40);
                    if (row.Length < 40) break;
                    sections.Add(new[]{8,12,16,20}.Select(at => BitConverter.ToUInt32(row,at)).ToArray());
                }
            } catch (EndOfStreamException) { sections.Clear(); }
        }
        long Place(uint address) {
            foreach (var s in sections) if (address >= s[1] && address - s[1] < Math.Max(s[0],s[2])) return (long)s[3] + address - s[1];
            return -1;
        }
        internal List<string> Libraries(int table,int step,int name) {
            var found = new List<string>();
            long list = places[table] == 0 ? -1 : Place(places[table]);
            if (list < 0) return found;
            try {
                for (int i = 0; i < MostNames; i++) {
                    disk.Position = list + (long)i * step + name;
                    uint address = read.ReadUInt32();
                    if (address == 0) break;
                    long at = Place(address);
                    if (at < 0) continue;
                    disk.Position = at;
                    var text = new StringBuilder();
                    for (byte b = read.ReadByte(); b != 0 && text.Length < 260; b = read.ReadByte()) text.Append((char)b);
                    if (text.Length > 0) found.Add(text.ToString());
                }
            } catch (EndOfStreamException) {}
            return found;
        }
    }

    internal sealed class Folder {
        internal readonly List<string> Files = new List<string>(), Libraries = new List<string>(), Programs = new List<string>(), Folders = new List<string>();
        internal long Bytes;
        internal bool Cut;
    }
    internal static Folder Under(string root) {
        var found = new Folder();
        var next = new Queue<KeyValuePair<string,int>>();
        next.Enqueue(new KeyValuePair<string,int>(root,0));
        while (next.Count > 0) {
            var at = next.Dequeue();
            foreach (var file in new DirectoryInfo(at.Key).GetFiles().OrderBy(f => f.Name,StringComparer.OrdinalIgnoreCase)) {
                if (FolderPath.Linked(file.FullName,file.Attributes)) { found.Cut = true; continue; }
                if (found.Files.Count >= MostFiles || found.Bytes + file.Length > MostBytes) { found.Cut = true; return found; }
                found.Files.Add(file.FullName);
                found.Bytes += file.Length;
                if (Mods.Library(file.Name) || Mods.Script(file.Name)) found.Libraries.Add(file.FullName);
                else if (Programs.Contains(file.Extension,Coroq.Files.Names)) found.Programs.Add(file.Name);
            }
            foreach (var inner in new DirectoryInfo(at.Key).GetDirectories().OrderBy(d => d.Name,StringComparer.OrdinalIgnoreCase)) {
                if (FolderPath.Linked(inner.FullName,inner.Attributes) || at.Value >= MostDepth) { found.Cut = true; continue; }
                if (found.Folders.Count >= MostFiles) { found.Cut = true; return found; }
                found.Folders.Add(inner.FullName);
                next.Enqueue(new KeyValuePair<string,int>(inner.FullName,at.Value + 1));
            }
        }
        return found;
    }

    internal static string Named(string said,out bool plain) {
        string text = (said ?? "").Trim().Trim('"');
        foreach (var root in new[]{ new KeyValuePair<string,string>("%LOCALAPPDATA%",Product.PcLocal), new KeyValuePair<string,string>("%APPDATA%",Product.PcRoaming),
                                    new KeyValuePair<string,string>("%USERPROFILE%",Environment.GetFolderPath(Environment.SpecialFolder.UserProfile)) })
            if (text.StartsWith(root.Key,StringComparison.OrdinalIgnoreCase) && !String.IsNullOrEmpty(root.Value)) { text = root.Value.TrimEnd('\\') + text.Substring(root.Key.Length); break; }
        plain = false;
        if (!Confined.Plain(text)) return null;
        string whole;
        try { whole = System.IO.Path.GetFullPath(Confined.Whole(text)); }
        catch (Exception e) { if (e is ArgumentException || e is NotSupportedException || e is PathTooLongException) return null; throw; }
        plain = Confined.Plain(whole) && !Hidden(whole);
        return plain ? whole : null;
    }
    internal static bool Hidden(string name) {
        return name.Select(Char.GetUnicodeCategory).Any(c => c == UnicodeCategory.Format || c == UnicodeCategory.Control || c == UnicodeCategory.LineSeparator || c == UnicodeCategory.ParagraphSeparator);
    }
}
}
