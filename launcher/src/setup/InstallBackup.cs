// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Web.Script.Serialization;

namespace Coroq {
// Copies the program folder of an existing installation before Setup replaces it. When the backend
// fails or the result cannot be verified, Rollback restores the exact previous files and removes
// anything the failed attempt added inside the folder.
internal sealed class InstallBackup : IDisposable {
    sealed class Manifest {
        public string version { get; set; }
        public List<string> files { get; set; }
    }

    readonly string source, folder, version;
    readonly List<string> files = new List<string>();
    internal bool Active { get; private set; }
    internal long Bytes { get; private set; }
    internal string Source { get { return source; } }

    InstallBackup(string source,string folder,string version) {
        this.source = source; this.folder = folder; this.version = version ?? "";
    }

    static bool Expected(Exception e) {
        return e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException || e is ArgumentException || e is NotSupportedException;
    }

    internal static InstallBackup Capture(string folder,string version) {
        if (String.IsNullOrEmpty(folder) || !Directory.Exists(folder)) return null;
        folder = Path.GetFullPath(folder).TrimEnd('\\');
        string source = Path.Combine(Path.GetTempPath(),ProductNames.Product + "-Setup-backup-" + Guid.NewGuid().ToString("N").Substring(0,10));
        var backup = new InstallBackup(source,folder,version);
        try {
            Directory.CreateDirectory(Path.Combine(source,"data"));
            backup.Walk(folder,"");
            var manifest = new Manifest { version = backup.version, files = new List<string>(backup.files) };
            File.WriteAllText(Path.Combine(source,"backup.json"),new JavaScriptSerializer().Serialize(manifest),System.Text.Encoding.UTF8);
            backup.Active = true;
            return backup;
        } catch (Exception e) {
            if (!Expected(e)) throw;
            backup.Discard();
            throw new SetupProblem("failBackup");
        }
    }

    void Walk(string directory,string relative) {
        foreach (string file in Directory.GetFiles(directory)) {
            var info = new FileInfo(file);
            if ((info.Attributes & FileAttributes.ReparsePoint) != 0) continue;
            string rel = relative.Length == 0 ? info.Name : Path.Combine(relative,info.Name);
            string target = Path.Combine(Path.Combine(source,"data"),rel);
            Directory.CreateDirectory(Path.GetDirectoryName(target));
            File.Copy(file,target,true);
            files.Add(rel);
            Bytes += info.Length;
        }
        foreach (string child in Directory.GetDirectories(directory)) {
            var info = new DirectoryInfo(child);
            if ((info.Attributes & FileAttributes.ReparsePoint) != 0) continue;
            string rel = relative.Length == 0 ? info.Name : Path.Combine(relative,info.Name);
            Walk(child,rel);
        }
    }

    static IEnumerable<string> CurrentFiles(string root,string relative,string skip) {
        foreach (string file in Directory.GetFiles(root)) {
            var info = new FileInfo(file);
            if ((info.Attributes & FileAttributes.ReparsePoint) != 0) continue;
            yield return relative.Length == 0 ? info.Name : Path.Combine(relative,info.Name);
        }
        foreach (string child in Directory.GetDirectories(root)) {
            if (String.Equals(Path.GetFullPath(child).TrimEnd('\\'),skip,StringComparison.OrdinalIgnoreCase)) continue;
            var info = new DirectoryInfo(child);
            if ((info.Attributes & FileAttributes.ReparsePoint) != 0) continue;
            string rel = relative.Length == 0 ? info.Name : Path.Combine(relative,info.Name);
            foreach (string file in CurrentFiles(child,rel,skip)) yield return file;
        }
    }

    internal bool Rollback() {
        if (!Active) return false;
        try {
            string manifestFile = Path.Combine(source,"backup.json");
            if (!File.Exists(manifestFile)) return false;
            var manifest = new JavaScriptSerializer().Deserialize<Manifest>(File.ReadAllText(manifestFile,System.Text.Encoding.UTF8));
            if (manifest == null || manifest.files == null) return false;
            var originals = new HashSet<string>(manifest.files,StringComparer.OrdinalIgnoreCase);
            Directory.CreateDirectory(folder);
            foreach (string rel in manifest.files) {
                string saved = Path.Combine(Path.Combine(source,"data"),rel);
                if (!File.Exists(saved)) return false;
                string target = Path.Combine(folder,rel);
                Directory.CreateDirectory(Path.GetDirectoryName(target));
                if (File.Exists(target)) File.SetAttributes(target,FileAttributes.Normal);
                File.Copy(saved,target,true);
            }
            foreach (string rel in CurrentFiles(folder,"",source).ToList()) {
                if (originals.Contains(rel)) continue;
                string target = Path.Combine(folder,rel);
                if (File.Exists(target)) { File.SetAttributes(target,FileAttributes.Normal); File.Delete(target); }
            }
            foreach (string rel in manifest.files)
                if (!File.Exists(Path.Combine(folder,rel))) return false;
            Active = false;
            Discard();
            return true;
        } catch (Exception e) { if (!Expected(e)) throw; return false; }
    }

    internal void Discard() {
        Active = false;
        try { if (Directory.Exists(source)) Directory.Delete(source,true); }
        catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException)) throw; }
    }

    public void Dispose() { Discard(); }
}
}
