// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed class ModFile { internal string Name, Path; internal bool Legacy; }
internal sealed class ModRow { internal string Name; internal ModFile File; internal int Order; }
internal enum DllKind { Mod, Hook, Narrow, Wrong }
internal static class Mods {
    internal const string Variable = "COROQ_MODS";
    internal const int HookLimit = 16;
    const string HookEntry = "_on_title_mapped";
    internal static string[] Folders(string local) {
        return new[]{ Path.Combine(local,"Indica","mods") };
    }
    internal static string[] Folders() { return Folders(Product.Local); }
    internal static bool ValidName(string name) {
        return name != null && name.Length > 4 && name == name.Trim() && name.EndsWith(".dll",StringComparison.OrdinalIgnoreCase) &&
            name.IndexOf(';') < 0 && name.IndexOfAny(Path.GetInvalidFileNameChars()) < 0;
    }
    internal static List<string> Clean(IEnumerable<string> names) {
        var seen = new HashSet<string>(Files.Names);
        return (names ?? new string[0]).Where(n => ValidName(n) && seen.Add(n)).ToList();
    }
    internal static List<ModFile> Scan(string[] folders) {
        var found = new List<ModFile>();
        var seen = new HashSet<string>(Files.Names);
        for (int i = 0; i < folders.Length; i++) {
            string[] paths;
            try { paths = Directory.Exists(folders[i]) ? Directory.GetFiles(folders[i],"*.dll") : new string[0]; }
            catch (IOException) { continue; }
            catch (UnauthorizedAccessException) { continue; }
            foreach (var path in paths) {
                string name = System.IO.Path.GetFileName(path);
                if (ValidName(name) && seen.Add(name)) found.Add(new ModFile { Name = name, Path = path, Legacy = i > 0 });
            }
        }
        return found.OrderBy(m => m.Name.ToLowerInvariant(),StringComparer.Ordinal).ThenBy(m => m.Name,StringComparer.Ordinal).ToList();
    }
    internal static List<ModRow> Rows(List<string> enabled,List<ModFile> found) {
        var rows = enabled.Select((name,i) => new ModRow { Name = name, Order = i + 1,
            File = found.FirstOrDefault(f => Files.Names.Equals(f.Name,name)) }).ToList();
        rows.AddRange(found.Where(f => !enabled.Contains(f.Name,Files.Names)).Select(f => new ModRow { Name = f.Name, File = f }));
        return rows;
    }
    internal static void Toggle(List<string> enabled,string name,bool on) {
        if (!on) enabled.RemoveAll(n => Files.Names.Equals(n,name));
        else if (!enabled.Contains(name,Files.Names)) enabled.Add(name);
    }
    internal static void Move(List<string> enabled,string name,int by) {
        int from = enabled.FindIndex(n => Files.Names.Equals(n,name)), to = from + by;
        if (from < 0 || to < 0 || to >= enabled.Count) return;
        var moved = enabled[from]; enabled[from] = enabled[to]; enabled[to] = moved;
    }
    internal static string List(List<string> enabled) {
        return enabled == null || enabled.Count == 0 ? null : String.Join(";",enabled);
    }
    internal static List<string> CleanHooks(IEnumerable<string> paths,IEnumerable<string> except = null) {
        var seen = new HashSet<string>(except ?? new string[0],Files.Names);
        return (paths ?? new string[0]).Where(p => Preferences.HookPath(p) && seen.Add(p)).Take(HookLimit).ToList();
    }
    internal static void ToggleHook(List<string> on,List<string> off,string path,bool want) {
        var into = want ? on : off;
        if (!into.Contains(path,Files.Names)) {
            if (into.Count >= HookLimit) throw new Problem("scriptHooksFull",HookLimit);
            into.Add(path);
        }
        (want ? off : on).RemoveAll(p => Files.Names.Equals(p,path));
    }
    internal static DllKind KindOf(string path) { return KindOf(path,name => name.EndsWith(HookEntry,StringComparison.Ordinal)); }
    internal static DllKind KindOf(string path,Func<string,bool> entry) {
        using (var disk = new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.Read | FileShare.Delete))
        using (var read = new BinaryReader(disk)) {
            try { return KindOf(disk,read,entry); } catch (EndOfStreamException) { return DllKind.Wrong; }
        }
    }
    static DllKind KindOf(Stream disk,BinaryReader read,Func<string,bool> entry) {
        if (read.ReadUInt16() != 0x5A4D) return DllKind.Wrong;
        disk.Position = 0x3C;
        long head = read.ReadUInt32();
        disk.Position = head;
        if (read.ReadUInt32() != 0x4550) return DllKind.Wrong;
        ushort machine = read.ReadUInt16(), count = read.ReadUInt16();
        disk.Position = head + 20;
        ushort optional = read.ReadUInt16(), traits = read.ReadUInt16();
        if ((traits & 0x2000) == 0) return DllKind.Wrong;
        if (machine != 0x8664 || read.ReadUInt16() != 0x20B) return DllKind.Narrow;
        disk.Position = head + 132;
        uint directories = read.ReadUInt32(), exports = read.ReadUInt32();
        if (directories == 0 || exports == 0) return DllKind.Mod;
        var sections = new List<uint[]>();
        disk.Position = head + 24 + optional;
        for (int i = 0; i < count; i++) {
            var row = read.ReadBytes(40);
            if (row.Length < 40) return DllKind.Wrong;
            sections.Add(new[]{8,12,16,20}.Select(at => BitConverter.ToUInt32(row,at)).ToArray());
        }
        Func<uint,long> place = address => {
            foreach (var s in sections) if (address >= s[1] && address - s[1] < Math.Max(s[0],s[2])) return (long)s[3] + address - s[1];
            return -1;
        };
        long table = place(exports);
        if (table < 0) return DllKind.Mod;
        disk.Position = table + 24;
        uint names = read.ReadUInt32();
        disk.Position = table + 32;
        long list = place(read.ReadUInt32());
        if (list < 0 || names > UInt16.MaxValue + 1) return DllKind.Mod;
        disk.Position = list;
        var addresses = read.ReadBytes((int)names * 4);
        for (int i = 0; i + 4 <= addresses.Length; i += 4) {
            long at = place(BitConverter.ToUInt32(addresses,i));
            if (at < 0) continue;
            disk.Position = at;
            if (entry(Name(read))) return DllKind.Hook;
        }
        return DllKind.Mod;
    }
    static string Name(BinaryReader read) {
        var text = new System.Text.StringBuilder();
        for (byte b = read.ReadByte(); b != 0 && text.Length < 512; b = read.ReadByte()) text.Append((char)b);
        return text.ToString();
    }
    internal static bool Scripts(IEnumerable<string> paths) {
        return (paths ?? new string[0]).Any(p => p != null && p.EndsWith(".asi",StringComparison.OrdinalIgnoreCase));
    }
    internal static string Guide(string language) { return Guide(Product.Base,language); }
    internal static string Guide(string folder,string language) { return Guide(folder,language,"mods"); }
    internal static string Guide(string folder,string language,string stem) {
        if (!FullPath(folder)) return null;
        foreach (string name in language == "fr" ? new[]{stem + ".fr.md",stem + ".md"} : new[]{stem + ".md"}) {
            string path = System.IO.Path.Combine(folder,"docs",name);
            if (File.Exists(path)) return path;
        }
        return null;
    }
    internal static bool FullPath(string folder) {
        if (String.IsNullOrEmpty(folder)) return false;
        bool slash0 = folder[0] == '\\' || folder[0] == '/', slash1 = folder.Length > 1 && (folder[1] == '\\' || folder[1] == '/');
        if (slash0 && slash1) return folder.Length > 2;
        return folder.Length >= 3 && Char.IsLetter(folder[0]) && folder[1] == ':' && (folder[2] == '\\' || folder[2] == '/');
    }
}
}
