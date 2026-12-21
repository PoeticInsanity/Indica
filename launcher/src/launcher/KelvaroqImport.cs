// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;

namespace Coroq {
internal static class KelvaroqImport {
    internal const string Tool = "Kelvaroq", Marker = ".kelvaroq-imported", Title = "Import from Kelvaroq";
    const string SessionLock = "session.lock";
    static readonly string[] LeftFolders = {"cache","updates","outbox"};
    static readonly string[] LeftFiles = {"enroll-code","send-consent.json"};
    static readonly string[] LeftKinds = {".log",".dmp"};
    static readonly string[] LeftHeads = {"crash-","launcher-crash-","exit-origin"};
    internal static readonly List<string> Said = new List<string>();
    internal static bool Imported;

    static void Say(string line) { Said.Add(Title + ": " + line); }

    internal static void Run(string roaming,string local) {
        foreach (var root in new[]{ new KeyValuePair<string,string>(roaming,"%APPDATA%"), new KeyValuePair<string,string>(local,"%LOCALAPPDATA%") }) {
            try { if (One(root.Key,root.Value)) Imported = true; }
            catch (Exception e) {
                if (!Expected(e)) throw;
                Say(root.Value + "\\" + Tool + " could not be read (" + e.Message.Trim() + "); the import is tried again at the next start");
            }
        }
    }

    static bool One(string root,string shown) {
        if (String.IsNullOrEmpty(root) || !Path.IsPathRooted(root)) return false;
        string from = Path.Combine(root,Tool), to = Path.Combine(root,ProductNames.Product);
        if (!Directory.Exists(from) || File.Exists(Path.Combine(to,Marker))) return false;
        string source = shown + "\\" + Tool, target = shown + "\\" + ProductNames.Product;
        if (ProfileFile.Held(from) || ProfileFile.Held(Path.Combine(from,"settings"))) { Say(Tool + " is open; the import is tried again at the next start"); return false; }
        using (var held = Hold(Path.Combine(root,ProductNames.Product + "-import.lock"))) {
            if (held == null) { Say("another program is importing " + source + "; the import is tried again at the next start"); return false; }
            if (File.Exists(Path.Combine(to,Marker))) return false;
            var failed = new List<string>();
            int links = 0;
            Copy(from,to,true,failed,ref links);
            if (failed.Count > 0) {
                Say(failed.Count + " files could not be copied from " + source + " (first: " + failed[0] + "); the import is tried again at the next start");
                return false;
            }
            File.WriteAllText(Path.Combine(to,Marker),"from " + source + "\n");
            Say("settings, library and saves copied from " + source + " to " + target + (links > 0 ? "; links left out: " + links : ""));
            return true;
        }
    }

    internal static string Repoint(string path,params string[] roots) {
        if (String.IsNullOrEmpty(path)) return path;
        string trimmed = path.TrimEnd('\\');
        foreach (string root in roots) {
            if (String.IsNullOrEmpty(root)) continue;
            string from = Path.Combine(root,Tool);
            if (!Files.Names.Equals(trimmed,from) && !trimmed.StartsWith(from + "\\",StringComparison.OrdinalIgnoreCase)) continue;
            return Path.Combine(root,ProductNames.Product) + trimmed.Substring(from.Length);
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

    static bool Left(FileSystemInfo entry,bool top) {
        string name = entry.Name;
        if (String.Equals(name,SessionLock,StringComparison.OrdinalIgnoreCase)) return true;
        if (!top) return false;
        if (entry is DirectoryInfo) return LeftFolders.Contains(name,StringComparer.OrdinalIgnoreCase);
        return LeftFiles.Contains(name,StringComparer.OrdinalIgnoreCase)
            || LeftKinds.Any(kind => name.EndsWith(kind,StringComparison.OrdinalIgnoreCase))
            || LeftHeads.Any(head => name.StartsWith(head,StringComparison.OrdinalIgnoreCase));
    }

    static void Copy(string from,string to,bool top,List<string> failed,ref int links) {
        FileSystemInfo[] entries;
        try { entries = new DirectoryInfo(from).GetFileSystemInfos(); Directory.CreateDirectory(to); }
        catch (Exception e) { if (!Expected(e)) throw; failed.Add(from + ": " + e.Message.Trim()); return; }
        foreach (var entry in entries) {
            string target = Path.Combine(to,entry.Name);
            try {
                if (Left(entry,top)) continue;
                if ((entry.Attributes & FileAttributes.ReparsePoint) != 0) { links++; continue; }
                if (entry is DirectoryInfo) { Copy(entry.FullName,target,false,failed,ref links); continue; }
                if (File.Exists(target)) continue;
                File.Copy(entry.FullName,target,false);
                if (target.EndsWith(".json",StringComparison.OrdinalIgnoreCase)) Ours(target);
                File.SetLastWriteTimeUtc(target,entry.LastWriteTimeUtc);
            } catch (Exception e) { if (!Expected(e)) throw; failed.Add(entry.FullName + ": " + e.Message.Trim()); }
        }
    }

    static readonly Regex TheirFormat = new Regex("(\"format\"\\s*:\\s*\")kelvaroq-",RegexOptions.CultureInvariant);
    static readonly Regex TheirProduct = new Regex("(\"product\"\\s*:\\s*\")kelvaroq(\")",RegexOptions.CultureInvariant);

    internal static bool Ours(string path) {
        var info = new FileInfo(path);
        if (!info.Exists || info.Length > 8 << 20) return false;
        string text = File.ReadAllText(path,Encoding.UTF8);
        string next = TheirProduct.Replace(TheirFormat.Replace(text,"$1coroq-"),"$1coroq$2");
        if (next == text) return false;
        File.WriteAllText(path,next,new UTF8Encoding(false));
        return true;
    }

    static bool Expected(Exception e) {
        return e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is NotSupportedException || e is System.Security.SecurityException;
    }
}
}
