// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading;

namespace Coroq {
internal static class LegacyFolders {
    internal const string Marker = ".coroq-moved", Cache = "cache", SessionLock = "session.lock";
    static readonly string[] FormerMarkers = {".coroq-moved"};

    internal static void Move(string roaming,string local) {
        if (!LegacyNames.Renamed) return;
        foreach (var root in new[]{ new KeyValuePair<string,string>(roaming,"%APPDATA%"), new KeyValuePair<string,string>(local,"%LOCALAPPDATA%") }) {
            try { MoveOne(root.Key,root.Value); }
            catch (Exception e) {
                if (!(e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is NotSupportedException || e is System.Security.SecurityException)) throw;
                LegacyNames.Say("data: " + root.Value + "\\" + (Former(root.Key) ?? LegacyNames.OldFolders.First()) + " could not be read (" + e.Message.Trim() + "); the old folder is kept and the copy is tried again at the next start");
            }
        }
    }

    static string Former(string root) {
        return String.IsNullOrEmpty(root) ? null : LegacyNames.OldFolders.FirstOrDefault(folder => Directory.Exists(Path.Combine(root,folder)));
    }

    static void MoveOne(string root,string shown) {
        if (String.IsNullOrEmpty(root) || !Path.IsPathRooted(root)) return;
        string name = Former(root);
        string now = Path.Combine(root,LegacyNames.Product);
        if (name == null || File.Exists(Path.Combine(now,Marker))) return;
        string old = Path.Combine(root,name), from = shown + "\\" + name, to = shown + "\\" + LegacyNames.Product;
        using (var held = Hold(Path.Combine(root,LegacyNames.Product + "-moving.lock"))) {
            if (held == null) { LegacyNames.Say("data: another program is moving " + from + " to " + to + "; the copy is tried again at the next start"); return; }
            if (File.Exists(Path.Combine(now,Marker))) return;
            var failed = new List<string>();
            Copy(old,now,true,failed);
            string cache = MoveCache(Path.Combine(old,Cache),Path.Combine(now,Cache));
            if (cache != null) LegacyNames.Say("data: the cache stays in " + from + "\\" + Cache + " (" + cache + "); it is made again");
            if (failed.Count > 0) {
                LegacyNames.Say("data: " + failed.Count + " files could not be copied from " + from + " to " + to + " (first: " + failed[0] + "); the old folder is kept and the copy is tried again at the next start");
                return;
            }
            File.WriteAllText(Path.Combine(now,Marker),"from " + from + "\n");
            LegacyNames.Say("data: settings moved from " + from + " to " + to + "; the old folder is kept until " + LegacyNames.Until);
        }
    }

    internal static string Repoint(string path,params string[] roots) {
        if (!LegacyNames.Renamed || String.IsNullOrEmpty(path)) return path;
        foreach (string root in roots) {
            if (String.IsNullOrEmpty(root)) continue;
            foreach (string name in LegacyNames.OldFolders) {
                string old = Path.Combine(root,name);
                if (!Files.Names.Equals(path.TrimEnd('\\'),old) && !path.StartsWith(old + "\\",StringComparison.OrdinalIgnoreCase)) continue;
                string now = Path.Combine(root,LegacyNames.Product) + path.TrimEnd('\\').Substring(old.Length);
                return Directory.Exists(now) ? now : path;
            }
        }
        return path;
    }

    static FileStream Hold(string path) {
        var until = DateTime.UtcNow.AddSeconds(30);
        while (true) {
            try { return new FileStream(path,FileMode.OpenOrCreate,FileAccess.ReadWrite,FileShare.None,1,FileOptions.DeleteOnClose); }
            catch (IOException) { if (DateTime.UtcNow > until) return null; Thread.Sleep(250); }
        }
    }

    static bool Linked(FileSystemInfo entry) { return (entry.Attributes & FileAttributes.ReparsePoint) != 0; }

    static void Copy(string from,string to,bool top,List<string> failed) {
        DirectoryInfo source;
        FileSystemInfo[] entries;
        try { source = new DirectoryInfo(from); entries = source.GetFileSystemInfos(); Directory.CreateDirectory(to); }
        catch (Exception e) { if (!Expected(e)) throw; failed.Add(from + ": " + e.Message.Trim()); return; }
        foreach (var entry in entries) {
            string target = Path.Combine(to,entry.Name);
            try {
                if (String.Equals(entry.Name,SessionLock,StringComparison.OrdinalIgnoreCase) || (top && (String.Equals(entry.Name,Cache,StringComparison.OrdinalIgnoreCase)
                    || FormerMarkers.Contains(entry.Name,StringComparer.OrdinalIgnoreCase)))) continue;
                if (Linked(entry)) {
                    if (!File.Exists(target) && !Directory.Exists(target)) {
                        if (entry is DirectoryInfo) Directory.Move(entry.FullName,target); else File.Move(entry.FullName,target);
                    }
                    continue;
                }
                if (entry is DirectoryInfo) { Copy(entry.FullName,target,false,failed); continue; }
                if (File.Exists(target)) continue;
                File.Copy(entry.FullName,target,false);
                File.SetLastWriteTimeUtc(target,entry.LastWriteTimeUtc);
            } catch (Exception e) { if (!Expected(e)) throw; failed.Add(entry.FullName + ": " + e.Message.Trim()); }
        }
    }

    static string MoveCache(string old,string now) {
        try {
            if (!Directory.Exists(old)) return null;
            if (Directory.Exists(now)) {
                if (Directory.GetFileSystemEntries(now).Length > 0) return "a cache is already in the new folder";
                Directory.Delete(now);
            }
            Directory.Move(old,now);
            return null;
        } catch (Exception e) { if (!Expected(e)) throw; return e.Message.Trim(); }
    }

    static bool Expected(Exception e) {
        return e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is NotSupportedException || e is System.Security.SecurityException;
    }
}
}
