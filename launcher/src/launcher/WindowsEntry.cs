// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using Microsoft.Win32;

namespace Coroq {
internal sealed class WindowsEntry {
    // The Indica install identity, shared with the RC1 installer {7E3B2A41-9C5D-4F18-A6E2-3D8B5C1F9A27}.
    internal const string Own = "{7E3B2A41-9C5D-4F18-A6E2-3D8B5C1F9A27}" + Suffix;
    internal const string List = @"Software\Microsoft\Windows\CurrentVersion\Uninstall";
    const string Suffix = "_is1", LogTitle = "Inno Setup Uninstall Log", First = "unins000";
    const int TitleBytes = 64, FieldBytes = 128;
    static readonly string[] Kinds = {".exe",".msg",".dat"};
    internal string Name, Folder, Version, Shown, Command;

    static bool Expected(Exception e) { return e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException; }
    static bool Same(string a,string b) { return String.Equals(a,b,StringComparison.OrdinalIgnoreCase); }

    internal static bool IsProductName(string shown) {
        if (String.IsNullOrEmpty(shown)) return false;
        return Same(shown,ProductNames.Product) || shown.StartsWith(ProductNames.Product + " ",StringComparison.OrdinalIgnoreCase);
    }

    // RC builds share a numeric file version (0.3.0.0), so ARP DisplayVersion and DisplayName carry the
    // display version (0.3.0 RC.2); the updater stores semver (0.3.0-rc.2) internally.
    internal static string ShownVersion(string version) {
        version = (version ?? "").Trim();
        int dash = version.IndexOf('-');
        if (dash > 0 && version.Substring(dash + 1).StartsWith("rc.",StringComparison.OrdinalIgnoreCase))
            return version.Substring(0,dash) + " RC." + version.Substring(dash + 4);
        return version;
    }
    internal static bool SameVersion(string left,string right) {
        string a = ShownVersion(left), b = ShownVersion(right);
        return String.Equals(a,b,StringComparison.OrdinalIgnoreCase);
    }
    internal static string FolderFromCommand(string command) {
        command = (command ?? "").Trim();
        if (command.Length == 0) return "";
        string exe;
        if (command[0] == '"') {
            int end = command.IndexOf('"',1);
            if (end <= 1) return "";
            exe = command.Substring(1,end - 1);
        } else {
            int space = command.IndexOf(' ');
            exe = space < 0 ? command : command.Substring(0,space);
        }
        try {
            string name = Path.GetFileName(exe);
            if (!Same(name,ProductNames.Setup) && !name.StartsWith("unins",StringComparison.OrdinalIgnoreCase)) return "";
            string folder = Path.GetDirectoryName(exe);
            return String.IsNullOrEmpty(folder) ? "" : folder.TrimEnd('\\');
        } catch (Exception e) { if (!(e is ArgumentException || e is IOException || e is NotSupportedException || e is System.Security.SecurityException)) throw; return ""; }
    }

    internal static bool HasMarkerFiles(string folder) {
        try {
            return File.Exists(Path.Combine(folder,ProductNames.Launcher)) && File.Exists(Path.Combine(folder,ProductNames.FileList));
        } catch (Exception e) { if (!(e is ArgumentException || e is IOException || e is NotSupportedException || e is System.Security.SecurityException)) throw; return false; }
    }

    // An ARP entry is ours when it carries the Indica AppId, or the Indica product name with the install
    // markers (Indica.exe and indica-files.json) and a setup/uninstall command in the same folder.
    internal static WindowsEntry FromValues(string name,string shown,string version,string location,string command) {
        if (!IsProductName(shown)) return null;
        command = command ?? "";
        string folder = (location ?? "").TrimEnd('\\');
        if (folder.Length == 0) folder = FolderFromCommand(command);
        if (folder.Length == 0 || !Directory.Exists(folder)) return null;
        bool markers = HasMarkerFiles(folder);
        bool own = Same(name,Own);
        string front = "\"" + folder + "\\" + ProductNames.Setup + "\" /uninstall";
        bool ours = own || markers ||
            Same(folder,FolderFromCommand(command)) || command.StartsWith(front,StringComparison.OrdinalIgnoreCase);
        if (!ours) return null;
        if (!own && !markers) return null;
        return new WindowsEntry { Name = name, Folder = folder, Version = String.IsNullOrEmpty(version) ? "?" : version, Shown = shown, Command = command };
    }

    internal static List<WindowsEntry> All(RegistryKey scope) {
        var found = new List<WindowsEntry>();
        using (var list = scope.OpenSubKey(List)) {
            if (list == null) return found;
            foreach (string name in list.GetSubKeyNames())
                try {
                    using (var key = list.OpenSubKey(name)) {
                        if (key == null) continue;
                        var entry = FromValues(name,key.GetValue("DisplayName") as string,key.GetValue("DisplayVersion") as string,
                            key.GetValue("InstallLocation") as string,key.GetValue("UninstallString") as string);
                        if (entry != null) found.Add(entry);
                    }
                } catch (Exception e) { if (!Expected(e)) throw; }
        }
        return found.OrderBy(e => Same(e.Name,Own) ? 0 : 1).ThenBy(e => e.Name,StringComparer.OrdinalIgnoreCase).ToList();
    }
    static List<WindowsEntry> At(RegistryKey scope,string folder) { return All(scope).Where(e => Same(e.Folder,folder)).ToList(); }

    static Dictionary<string,string> Uninstallers(string folder) {
        var found = new Dictionary<string,string>();
        foreach (string log in Directory.GetFiles(folder,"unins???.dat")) {
            var head = new byte[TitleBytes + 2 * FieldBytes];
            using (var file = new FileStream(log,FileMode.Open,FileAccess.Read,FileShare.ReadWrite | FileShare.Delete))
                if (file.Read(head,0,head.Length) != head.Length) continue;
            Func<int,int,string> text = (at,length) => Encoding.ASCII.GetString(head,at,length).Split('\0')[0];
            if (text(0,TitleBytes).StartsWith(LogTitle,StringComparison.Ordinal) && text(TitleBytes + FieldBytes,FieldBytes) == ProductNames.Product)
                found[Path.ChangeExtension(log,null)] = text(TitleBytes,FieldBytes) + Suffix;
        }
        return found;
    }
    internal static bool Installed(string folder) {
        try { return Uninstallers(folder).Count > 0; } catch (Exception e) { if (!Expected(e)) throw; return false; }
    }
    internal static string Uninstaller(string folder,string name) {
        string own = null;
        try { own = Uninstallers(folder).Where(u => Same(u.Value,name)).Select(u => u.Key).FirstOrDefault(); } catch (Exception e) { if (!Expected(e)) throw; }
        return (own ?? Path.Combine(folder,First)) + Kinds[0];
    }
    static void RemoveDead(RegistryKey scope,RegistryKey other,string folder) {
        var listed = At(scope,folder).Concat(At(other,folder)).Select(e => e.Name).ToList();
        foreach (var dead in Uninstallers(folder).Where(u => !Same(u.Value,Own) && !listed.Contains(u.Value,StringComparer.OrdinalIgnoreCase)))
            foreach (string kind in Kinds) File.Delete(dead.Key + kind);
    }
    static void Renumber(string folder) {
        string from = Path.ChangeExtension(Uninstaller(folder,Own),null), to = Path.Combine(folder,First);
        if (Kinds.Any(kind => File.Exists(to + kind)) || !File.Exists(from + Kinds[0])) return;
        var moved = new List<string>();
        try { foreach (string kind in Kinds.Where(k => File.Exists(from + k))) { File.Move(from + kind,to + kind); moved.Add(kind); } }
        catch (Exception) { foreach (string kind in moved) File.Move(to + kind,from + kind); throw; }
    }
    static void Remove(RegistryKey scope,WindowsEntry entry) {
        using (var list = scope.OpenSubKey(List,true)) if (list != null) list.DeleteSubKeyTree(entry.Name,false);
    }

    internal static void Follow(RegistryKey scope,RegistryKey other,string folder,string version,Action<string> say) {
        try {
            var here = At(scope,folder);
            if (here.Count == 0) return;
            string display = ShownVersion(version);
            string shown = ProductNames.Product + " " + display;
            if (!SameVersion(here[0].Version,display) || !Same(here[0].Shown,shown)) {
                using (var key = scope.OpenSubKey(List + "\\" + here[0].Name,true)) if (key != null) {
                    key.SetValue("DisplayVersion",display);
                    string title = key.GetValue("DisplayName") as string;
                    if (IsProductName(title)) key.SetValue("DisplayName",shown);
                }
                say(ProductNames.Product + " " + (here[0].Version ?? "?") + " is now " + display);
            }
            if (!Same(here[0].Name,Own)) return;
            foreach (var second in here.Skip(1)) { Remove(scope,second); say("the second entry of this folder, " + ProductNames.Product + " " + second.Version + ", is removed"); }
            RemoveDead(scope,other,folder);
            Renumber(folder);
        } catch (Exception e) { if (!Expected(e)) throw; say("not up to date (" + e.GetType().Name + ": " + e.Message + ")"); }
    }
    static List<WindowsEntry> RawAt(RegistryKey scope,string folder) {
        var found = new List<WindowsEntry>();
        using (var list = scope.OpenSubKey(List)) {
            if (list == null) return found;
            foreach (string name in list.GetSubKeyNames())
                try {
                    using (var key = list.OpenSubKey(name)) {
                        if (key == null) continue;
                        string shown = key.GetValue("DisplayName") as string;
                        if (!IsProductName(shown) && !Same(name,Own)) continue;
                        string command = key.GetValue("UninstallString") as string ?? "";
                        string where = (key.GetValue("InstallLocation") as string ?? "").TrimEnd('\\');
                        if (where.Length == 0) where = FolderFromCommand(command);
                        if (where.Length == 0 || !Same(where,folder)) continue;
                        found.Add(new WindowsEntry { Name = name, Folder = where, Command = command,
                            Version = key.GetValue("DisplayVersion") as string ?? "?", Shown = shown ?? "" });
                    }
                } catch (Exception e) { if (!Expected(e)) throw; }
        }
        return found;
    }
    internal static void Forget(RegistryKey scope,RegistryKey other,string folder) {
        try {
            foreach (var entry in RawAt(scope,folder)) Remove(scope,entry);
            if (!Directory.Exists(folder)) return;
            RemoveDead(scope,other,folder);
            if (!Directory.EnumerateFileSystemEntries(folder).Any()) Directory.Delete(folder);
        } catch (Exception e) { if (!Expected(e)) throw; }
    }
    // Uninstall cleanup across HKCU/HKLM and both Registry64/Registry32 views. HKLM is read-only without
    // elevation, so a refusal there is logged by the caller and leaves other programs untouched.
    internal static void ForgetAll(string folder) {
        folder = (folder ?? "").TrimEnd('\\');
        if (folder.Length == 0) return;
        var roots = new List<RegistryKey>();
        try {
            foreach (var hive in new[]{RegistryHive.CurrentUser,RegistryHive.LocalMachine})
                foreach (var view in new[]{RegistryView.Registry64,RegistryView.Registry32}) {
                    try { roots.Add(RegistryKey.OpenBaseKey(hive,view)); }
                    catch (Exception e) { if (!Expected(e)) throw; }
                }
            foreach (var scope in roots) {
                try { foreach (var entry in RawAt(scope,folder)) Remove(scope,entry); }
                catch (Exception e) { if (!Expected(e)) throw; }
            }
            if (!Directory.Exists(folder)) return;
            var listed = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (var scope in roots) {
                try { foreach (var entry in RawAt(scope,folder)) listed.Add(entry.Name); }
                catch (Exception e) { if (!Expected(e)) throw; }
            }
            foreach (var dead in Uninstallers(folder).Where(u => !Same(u.Value,Own) && !listed.Contains(u.Value))) {
                foreach (string kind in Kinds) {
                    string file = dead.Key + kind;
                    try { if (File.Exists(file)) File.Delete(file); }
                    catch (Exception e) { if (!Expected(e)) throw; }
                }
            }
            if (!Directory.EnumerateFileSystemEntries(folder).Any()) Directory.Delete(folder);
        } catch (Exception e) { if (!Expected(e)) throw; }
        finally { foreach (var scope in roots) scope.Dispose(); }
    }
}
}
