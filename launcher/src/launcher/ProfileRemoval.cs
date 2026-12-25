// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Web.Script.Serialization;

namespace Coroq {
internal sealed class ProfileRemoval {
    internal enum Why { Chosen, Bin, Use }
    internal sealed class Kept { internal string Path, Said; internal Why Reason; }
    sealed class Root {
        internal string Folder;
        internal bool Whole = true;
        internal readonly List<string> Caches = new List<string>(), Rest = new List<string>();
    }

    const string SettingsName = "settings", ProfilesName = "profiles", SavesName = "saves";
    static readonly string[] CacheNames = {"cache","cache-2"}, DataNames = {"data","data-2"};
    internal static readonly string[] LocalNames = CacheNames.Concat(DataNames).Concat(new[]{"data-save-copies","data-2-save-copies","fonts","mods",ProfilesName,SettingsName,"updates"}).ToArray();
    internal static readonly string[] RoamingNames = {"agent","benchmarks","cli","early","games","gpu-markers","live","mfg-unlocker","prep-state-log","presets",ProfilesName,"sessions","shortcuts","snapshots","start-points"};
    static readonly string[] NameHeads = {ProductNames.Marker,".kelvaroq-import","saves-before-move-"};

    readonly List<Root> roots = new List<Root>();
    readonly List<string> elsewhere = new List<string>(), foreign = new List<string>();
    internal readonly List<Kept> Left = new List<Kept>();
    internal int Saves, Taken;
    internal long Bytes, CacheBytes;
    internal bool Held;
    internal bool Nothing { get { return !Held && Bytes + CacheBytes == 0 && Left.Count == 0; } }
    internal string Outcome { get { return Held ? "removeDataHeld" : Left.Count == 0 ? Taken > 0 ? "uninstalledRemoved" : null : Taken > 0 ? "uninstalledPartly" : "uninstalledLeft"; } }

    static bool Same(string a,string b) { return String.Equals(a,b,StringComparison.OrdinalIgnoreCase); }
    static bool Within(string path,string folder) { return Same(path,folder) || path.StartsWith(folder + "\\",StringComparison.OrdinalIgnoreCase); }
    static bool Usual(string path,string folder,string[] names) { return Same(Path.GetDirectoryName(path),folder) && names.Contains(Path.GetFileName(path),StringComparer.OrdinalIgnoreCase); }
    static bool Link(FileSystemInfo entry) { return (entry.Attributes & FileAttributes.ReparsePoint) != 0; }
    static bool Through(DirectoryInfo folder) {
        for (var at = folder; at != null; at = at.Parent) if (Link(at)) return true;
        return false;
    }
    void Leave(string path,Why reason,string said) { Left.Add(new Kept { Path = path, Reason = reason, Said = said }); }

    internal static ProfileRemoval Look(string roaming,string local,Func<bool> busy) {
        var found = new ProfileRemoval { Held = busy() };
        if (found.Held) return found;
        try {
            if (!Path.IsPathRooted(roaming) || !Path.IsPathRooted(local)) throw new IOException();
            string home = Path.Combine(Path.GetFullPath(roaming),ProductNames.Product), near = Path.Combine(Path.GetFullPath(local),ProductNames.Product);
            foreach (string file in new[]{ Path.Combine(home,SettingsName), Path.Combine(near,SettingsName,SettingsName) }) if (File.Exists(file)) found.Read(file,near);
            found.Look(home,RoamingNames,false);
            found.Look(near,LocalNames,true);
            foreach (string folder in found.elsewhere.Where(Directory.Exists))
                if (!found.Left.Any(kept => Within(folder,kept.Path))) found.Leave(folder,Why.Chosen,"chosen by the player");
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            found.Held = true;
        }
        return found;
    }
    static string Full(object read) {
        string path = read as string;
        try { return String.IsNullOrWhiteSpace(path) || !Path.IsPathRooted(path) ? null : Path.GetFullPath(path).TrimEnd('\\'); }
        catch (Exception e) { if (e is ArgumentException || e is NotSupportedException || e is PathTooLongException) return null; throw; }
    }
    static IEnumerable<string> Paths(Dictionary<string,object> settings,string list,string key) {
        object read;
        if (!settings.TryGetValue(list,out read) || !(read is IEnumerable)) yield break;
        foreach (var one in ((IEnumerable)read).OfType<Dictionary<string,object>>()) {
            object path;
            if (one.TryGetValue(key,out path)) yield return Full(path);
        }
    }
    void Read(string file,string near) {
        var settings = new JavaScriptSerializer { MaxJsonLength = 8 << 20 }.Deserialize<Dictionary<string,object>>(File.ReadAllText(file,Encoding.UTF8));
        if (settings == null) throw new IOException();
        Func<string,string> value = key => { object read; return settings.TryGetValue(key,out read) ? Full(read) : null; };
        string data = value("data"), cache = value("cache"), profiles = Path.Combine(near,ProfilesName);
        if (data != null && !Usual(data,near,DataNames)) elsewhere.Add(data);
        if (cache != null && !Usual(cache,near,CacheNames)) elsewhere.Add(cache);
        elsewhere.AddRange(Paths(settings,"profiles","folder").Where(p => p != null && !Same(Path.GetDirectoryName(p),profiles)));
        foreign.AddRange(elsewhere);
        foreach (string path in new[]{ value("saveCopy"), value("executable") }.Concat(Paths(settings,"library","path")).Where(p => p != null))
            foreign.Add(path.EndsWith(".exe",StringComparison.OrdinalIgnoreCase) ? Path.GetDirectoryName(path) : path);
    }

    static bool Known(string name,string[] names) { return names.Contains(name,StringComparer.OrdinalIgnoreCase) || NameHeads.Any(h => name.StartsWith(h,StringComparison.OrdinalIgnoreCase)); }
    static bool Weigh(DirectoryInfo folder,ref long bytes) {
        foreach (var entry in folder.EnumerateFileSystemInfos()) {
            if (Link(entry)) return false;
            var inner = entry as DirectoryInfo;
            if (inner == null) bytes += ((FileInfo)entry).Length;
            else if (!Weigh(inner,ref bytes)) return false;
        }
        return true;
    }
    static int Count(DirectoryInfo data) {
        if (!data.Exists) return 0;
        return data.GetDirectories().Where(title => title.Name.Length == 8 && title.Name.All(Uri.IsHexDigit)).Select(title => new DirectoryInfo(Path.Combine(title.FullName,SavesName)))
            .Where(saves => saves.Exists).SelectMany(saves => saves.GetDirectories()).SelectMany(user => user.GetDirectories()).SelectMany(config => config.GetDirectories()).Count(IsSave);
    }
    static bool IsSave(DirectoryInfo folder) {
        int cut = folder.Name.LastIndexOf('~');
        return cut < 0 ? File.Exists(Path.Combine(folder.FullName,".display")) : folder.Name.Length == cut + 17 && folder.Name.Skip(cut + 1).All(Uri.IsHexDigit);
    }
    void Look(string folder,string[] names,bool near) {
        var here = new DirectoryInfo(folder);
        if (!here.Exists) return;
        if (Through(here)) { Leave(folder,Why.Chosen,"behind a link"); return; }
        var root = new Root { Folder = here.FullName };
        foreach (var entry in here.GetFileSystemInfos()) {
            var inner = entry as DirectoryInfo;
            long bytes = 0;
            string other = Link(entry) ? "a link" : inner != null && !Known(entry.Name,names) ? "not a folder of Indica" : foreign.Any(path => Within(path,entry.FullName) || Within(entry.FullName,path)) ? "chosen by the player" :
                inner != null && !Weigh(inner,ref bytes) ? "holds a link" : null;
            if (other != null) { Leave(entry.FullName,Why.Chosen,other); root.Whole = false; continue; }
            if (inner == null) bytes = ((FileInfo)entry).Length;
            int saves = inner == null || !near ? 0 : !Same(entry.Name,ProfilesName) ? Count(inner) : inner.GetDirectories().Sum(profile => Count(new DirectoryInfo(Path.Combine(profile.FullName,DataNames[0]))));
            if (inner != null && near && saves == 0 && CacheNames.Contains(entry.Name,StringComparer.OrdinalIgnoreCase)) { root.Caches.Add(entry.FullName); CacheBytes += bytes; continue; }
            root.Rest.Add(entry.FullName);
            Bytes += bytes; Saves += saves;
        }
        roots.Add(root);
    }

    static void Erase(DirectoryInfo folder) {
        foreach (var entry in folder.GetFileSystemInfos()) {
            if (Link(entry)) throw new IOException();
            var inner = entry as DirectoryInfo;
            if (inner != null) { Erase(inner); continue; }
            if ((entry.Attributes & FileAttributes.ReadOnly) != 0) entry.Attributes = FileAttributes.Normal;
            entry.Delete();
        }
        folder.Delete();
    }
    internal void Run(Func<bool> busy,Func<string,string> recycle) {
        if (!Held) Held = busy();
        if (Held) return;
        foreach (var root in roots) {
            foreach (string cache in root.Caches) {
                string at = cache, aside = Path.Combine(root.Folder,ProductNames.Marker + Guid.NewGuid().ToString("N"));
                try { Directory.Move(cache,aside); at = aside; Erase(new DirectoryInfo(aside)); }
                catch (Exception e) {
                    if (e is OutOfMemoryException) throw;
                    Leave(at,Why.Use,e.GetType().Name + " 0x" + e.HResult.ToString("X8"));
                    root.Whole = false;
                }
            }
            if (root.Whole && root.Rest.Count > 0) { Send(root.Folder,recycle); continue; }
            foreach (string item in root.Rest) Send(item,recycle);
            if (!root.Whole) continue;
            try { Directory.Delete(root.Folder); }
            catch (Exception e) { if (e is OutOfMemoryException) throw; Leave(root.Folder,Why.Use,e.GetType().Name); }
        }
    }
    void Send(string item,Func<string,string> recycle) {
        string refused = recycle(item);
        if (refused == null) Taken++; else Leave(item,refused == RecycleBin.NoBin ? Why.Bin : Why.Use,refused);
    }
}
}
