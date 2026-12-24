// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Web.Script.Serialization;
using Microsoft.Win32;

namespace Coroq {
// Reads the Windows uninstall keys on HKCU/HKLM and both Registry64/Registry32 views.
// In simulation tests COROQ_SETUP_REGISTRY_DIR points to four JSON files (user64.json, user32.json,
// machine64.json, machine32.json) used instead of the real registry, so no test ever touches it.
internal static class SetupRegistry {
    internal sealed class Record {
        public string DisplayName { get; set; }
        public string DisplayVersion { get; set; }
        public string InstallLocation { get; set; }
        public string UninstallString { get; set; }
    }

    internal static string TestDir {
        get {
            string dir = Environment.GetEnvironmentVariable("COROQ_SETUP_REGISTRY_DIR");
            if (String.IsNullOrWhiteSpace(dir)) return null;
            try { return Path.IsPathRooted(dir) ? Path.GetFullPath(dir).TrimEnd('\\') : null; }
            catch (Exception e) { if (e is ArgumentException || e is NotSupportedException || e is System.Security.SecurityException) return null; throw; }
        }
    }
    internal static bool TestMode { get { return TestDir != null; } }

    static string FileFor(string dir,RegistryHive hive,RegistryView view) {
        return Path.Combine(dir,(hive == RegistryHive.CurrentUser ? "user" : "machine") + (view == RegistryView.Registry32 ? "32" : "64") + ".json");
    }

    static Dictionary<string,Record> Load(string file) {
        if (!File.Exists(file)) return new Dictionary<string,Record>(StringComparer.OrdinalIgnoreCase);
        try {
            var read = new JavaScriptSerializer().Deserialize<Dictionary<string,Record>>(File.ReadAllText(file,Encoding.UTF8));
            return read == null ? new Dictionary<string,Record>(StringComparer.OrdinalIgnoreCase) : new Dictionary<string,Record>(read,StringComparer.OrdinalIgnoreCase);
        } catch (Exception e) {
            if (!(e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is InvalidOperationException || e is FormatException || e is OverflowException)) throw;
            throw new SetupProblem("failInUse");
        }
    }

    static IEnumerable<RegistryKey> Roots(RegistryHive hive) {
        foreach (var view in new[]{ RegistryView.Registry64,RegistryView.Registry32 }) {
            RegistryKey root = null;
            try { root = RegistryKey.OpenBaseKey(hive,view); }
            catch (Exception e) {
                if (!(e is System.Security.SecurityException || e is UnauthorizedAccessException || e is IOException || e is PlatformNotSupportedException)) throw;
            }
            if (root != null) yield return root;
        }
    }

    static WindowsEntry Raw(RegistryKey root,string name) {
        using (var key = root.OpenSubKey(WindowsEntry.List + "\\" + name)) {
            if (key == null) return null;
            string location = (key.GetValue("InstallLocation") as string ?? "").TrimEnd('\\');
            string command = key.GetValue("UninstallString") as string ?? "";
            if (location.Length == 0) location = WindowsEntry.FolderFromCommand(command);
            if (location.Length == 0 || !Directory.Exists(location)) return null;
            return new WindowsEntry {
                Name = name, Folder = location, Command = command,
                Version = key.GetValue("DisplayVersion") as string ?? "?",
                Shown = key.GetValue("DisplayName") as string ?? ""
            };
        }
    }

    // Confirmed or candidate ARP entries matching Indica on every view of one hive.
    internal static List<WindowsEntry> Entries(RegistryHive hive) {
        var found = new List<WindowsEntry>();
        string dir = TestDir;
        if (dir != null) {
            foreach (var view in new[]{ RegistryView.Registry64,RegistryView.Registry32 }) {
                foreach (var pair in Load(FileFor(dir,hive,view))) {
                    var record = pair.Value;
                    if (record == null) continue;
                    var entry = WindowsEntry.FromValues(pair.Key,record.DisplayName,record.DisplayVersion,record.InstallLocation,record.UninstallString);
                    if (entry != null && !found.Any(e => Same(e.Name,entry.Name) && Same(e.Folder,entry.Folder))) found.Add(entry);
                }
            }
            return found;
        }
        foreach (var root in Roots(hive)) using (root) {
            try {
                foreach (var entry in WindowsEntry.All(root))
                    if (!found.Any(e => Same(e.Name,entry.Name) && Same(e.Folder,entry.Folder))) found.Add(entry);
            } catch (Exception e) { if (!(e is System.Security.SecurityException || e is UnauthorizedAccessException || e is IOException)) throw; }
        }
        return found;
    }

    // The Indica AppId entry even when the folder no longer carries the install markers.
    internal static WindowsEntry Own(RegistryHive hive) {
        string dir = TestDir;
        if (dir != null) {
            foreach (var view in new[]{ RegistryView.Registry64,RegistryView.Registry32 }) {
                Dictionary<string,Record> records = Load(FileFor(dir,hive,view));
                Record record;
                if (!records.TryGetValue(WindowsEntry.Own,out record) || record == null) continue;
                string folder = (record.InstallLocation ?? "").TrimEnd('\\');
                string command = record.UninstallString ?? "";
                if (folder.Length == 0) folder = WindowsEntry.FolderFromCommand(command);
                if (folder.Length == 0 || !Directory.Exists(folder)) continue;
                return new WindowsEntry { Name = WindowsEntry.Own, Folder = folder, Command = command,
                    Version = String.IsNullOrEmpty(record.DisplayVersion) ? "?" : record.DisplayVersion, Shown = record.DisplayName ?? "" };
            }
            return null;
        }
        foreach (var root in Roots(hive)) using (root) {
            try {
                var entry = Raw(root,WindowsEntry.Own);
                if (entry != null) return entry;
            } catch (Exception e) { if (!(e is System.Security.SecurityException || e is UnauthorizedAccessException || e is IOException)) throw; }
        }
        return null;
    }

    // Simulation only: drops ARP entries of a folder from the JSON registry. Real uninstall uses WindowsEntry.Forget.
    internal static void RemoveEntries(string folder) {
        string dir = TestDir;
        if (dir == null) return;
        folder = (folder ?? "").TrimEnd('\\');
        foreach (var hive in new[]{ "user","machine" })
            foreach (var bits in new[]{ "64","32" }) {
                string file = Path.Combine(dir,hive + bits + ".json");
                if (!File.Exists(file)) continue;
                var records = Load(file);
                var dead = records.Where(pair => {
                    var r = pair.Value;
                    if (r == null) return false;
                    if (WindowsEntry.FromValues(pair.Key,r.DisplayName,r.DisplayVersion,r.InstallLocation,r.UninstallString) != null) return true;
                    if (!String.Equals(pair.Key,WindowsEntry.Own,StringComparison.OrdinalIgnoreCase) || !WindowsEntry.IsProductName(r.DisplayName)) return false;
                    string where = (r.InstallLocation ?? "").TrimEnd('\\');
                    if (where.Length == 0) where = WindowsEntry.FolderFromCommand(r.UninstallString);
                    return Same(where,folder);
                }).Select(pair => pair.Key).ToList();
                if (dead.Count == 0) continue;
                foreach (string name in dead) records.Remove(name);
                File.WriteAllText(file,new JavaScriptSerializer().Serialize(records),new UTF8Encoding(false));
            }
    }

    static bool Same(string left,string right) { return String.Equals(left ?? "",right ?? "",StringComparison.OrdinalIgnoreCase); }
}
}
