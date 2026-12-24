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
    internal const string Own = "{46E91594-F967-4EF9-9C10-9259BCC3294F}" + Suffix;
    internal const string List = @"Software\Microsoft\Windows\CurrentVersion\Uninstall";
    const string Suffix = "_is1", LogTitle = "Inno Setup Uninstall Log", First = "unins000";
    const int TitleBytes = 64, FieldBytes = 128;
    static readonly string[] Kinds = {".exe",".msg",".dat"};
    internal string Name, Folder, Version;

    static bool Expected(Exception e) { return e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException; }
    static bool Same(string a,string b) { return String.Equals(a,b,StringComparison.OrdinalIgnoreCase); }

    internal static List<WindowsEntry> All(RegistryKey scope) {
        var found = new List<WindowsEntry>();
        using (var list = scope.OpenSubKey(List)) {
            if (list == null) return found;
            foreach (string name in list.GetSubKeyNames())
                try {
                    using (var key = list.OpenSubKey(name)) {
                        if (key == null || key.GetValue("DisplayName") as string != ProductNames.Product) continue;
                        string folder = (key.GetValue("InstallLocation") as string ?? "").TrimEnd('\\'), command = key.GetValue("UninstallString") as string ?? "";
                        if (folder.Length > 0 && command.StartsWith("\"" + folder + "\\" + ProductNames.Setup + "\" /uninstall",StringComparison.OrdinalIgnoreCase))
                            found.Add(new WindowsEntry { Name = name, Folder = folder, Version = key.GetValue("DisplayVersion") as string ?? "?" });
                    }
                } catch (Exception e) { if (!Expected(e)) throw; }
        }
        return found.OrderBy(e => Same(e.Name,Own) ? 0 : 1).ToList();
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
        using (var list = scope.OpenSubKey(List,true)) list.DeleteSubKeyTree(entry.Name,false);
    }

    internal static void Follow(RegistryKey scope,RegistryKey other,string folder,string version,Action<string> say) {
        try {
            var here = At(scope,folder);
            if (here.Count == 0) return;
            if (here[0].Version != version) {
                using (var key = scope.OpenSubKey(List + "\\" + here[0].Name,true)) key.SetValue("DisplayVersion",version);
                say("Indica " + here[0].Version + " is now " + version);
            }
            if (!Same(here[0].Name,Own)) return;
            foreach (var second in here.Skip(1)) { Remove(scope,second); say("the second entry of this folder, Indica " + second.Version + ", is removed"); }
            RemoveDead(scope,other,folder);
            Renumber(folder);
        } catch (Exception e) { if (!Expected(e)) throw; say("not up to date (" + e.GetType().Name + ": " + e.Message + ")"); }
    }
    internal static void Forget(RegistryKey scope,RegistryKey other,string folder) {
        try {
            foreach (var entry in At(scope,folder)) Remove(scope,entry);
            if (!Directory.Exists(folder)) return;
            RemoveDead(scope,other,folder);
            if (!Directory.EnumerateFileSystemEntries(folder).Any()) Directory.Delete(folder);
        } catch (Exception e) { if (!Expected(e)) throw; }
    }
}
}
