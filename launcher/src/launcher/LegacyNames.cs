// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class LegacyNames {
    internal const string Product = "Coroq", Variables = "COROQ_", State = "coroq-state ", Until = "1.4";
    static readonly string[] OldProducts = {"Coroq","Kelvaroq"}, OldVariables = {"COROQ_","KELVAROQ_"};
    const string NewVariables = "COROQ_";
    internal static readonly bool Renamed = !OldVariables.Contains(Variables);
    static readonly string[] Families = {"coroq-","coroq-","kelvaroq-"};
    static readonly string[] Products = {"coroq","coroq","kelvaroq"};
    static readonly string[] Launchers = {"Coroq.exe","Coroq.exe","Kelvaroq.exe"};
    static readonly string[] Desktops = {"coroq-desktop.exe","coroq-desktop.exe","kelvaroq-desktop.exe"};
    static readonly string[] Lists = {"coroq-files.json","coroq-files.json","kelvaroq-files.json"};
    static readonly string[] States = {"coroq-state ","coroq-state ","kelvaroq-state "};
    static readonly string[] Markers = {".coroq-",".coroq-",".kelvaroq-"};
    static readonly string[] Manifests = {".cqm",".cvm",".kvm"};
    static readonly string[] Prefixes = new[]{NewVariables}.Concat(OldVariables).ToArray();
    static readonly string[] Crates = {"coroq_","coroq_","kelvaroq_"};
    internal const string Seals = "cqseal|cvseal|kvseal", Images = "coroq|coroq|kelvaroq";
    internal static readonly string[] Programs = {"Coroq.exe","coroq-desktop.exe","coroq-cli.exe","coroq-nvprofile.exe",@"native\coroq-engine.exe",@"native\coroq-engine-znver5.exe",
        @"native\coroq-watch.exe","Coroq.exe","coroq-desktop.exe","coroq.exe","coroq-nvprofile.exe",@"native\coroq-engine.exe",@"native\coroq-engine-znver5.exe",
        @"native\coroq-watch.exe","Kelvaroq.exe","kelvaroq-desktop.exe","kelvaroq-cli.exe","kelvaroq-nvprofile.exe",@"native\kelvaroq-engine.exe",@"native\kelvaroq-engine-znver5.exe",
        @"native\kelvaroq-watch.exe"};
    internal static readonly string[] Folders = {"Coroq","Coroq","Kelvaroq"};
    internal static readonly string[] Shortcuts = {"Coroq.lnk","Coroq.lnk","Kelvaroq.lnk"};

    static string Rest(string text,string[] heads) {
        if (text == null) return null;
        foreach (string head in heads) if (text.StartsWith(head,StringComparison.Ordinal)) return text.Substring(head.Length);
        return null;
    }
    internal static bool Format(object read,string format) {
        var text = read as string;
        if (text == null || format == null) return false;
        if (text == format) return true;
        string mine = Rest(format,Families);
        return mine != null && mine == Rest(text,Families);
    }
    internal static string Current(string text) {
        if (text == null) return null;
        foreach (string family in Families.Skip(1)) text = text.Replace("\"format\":\"" + family,"\"format\":\"" + Families[0]);
        return text;
    }
    internal static bool IsProduct(object read) { return Products.Contains(read as string); }
    internal static string Crate(string target) { return Rest(target,Crates) ?? target; }
    internal static string[] Required(string product) {
        int at = Array.IndexOf(Products,product);
        return at < 0 ? null : new[]{Launchers[at],Desktops[at],Lists[at]};
    }
    internal static string FileList(string folder) {
        foreach (string name in Lists) { string path = Path.Combine(folder,name); if (File.Exists(path)) return path; }
        return null;
    }
    internal static string Launcher(string install) {
        foreach (string name in Launchers) { string path = Path.Combine(install,name); if (File.Exists(path)) return path; }
        return Path.Combine(install,Product + ".exe");
    }
    internal static bool IsLauncher(string path) {
        return Launchers.Concat(Desktops).Any(name => StringComparer.OrdinalIgnoreCase.Equals(path,name));
    }
    internal static bool Beside(string path,string program) {
        try {
            return IsLauncher(Path.GetFileName(path)) && StringComparer.OrdinalIgnoreCase.Equals(Path.GetDirectoryName(path),Path.GetDirectoryName(program));
        } catch (ArgumentException) { return false; }
    }
    internal static bool IsDesktop(string path) {
        return Desktops.Any(name => StringComparer.OrdinalIgnoreCase.Equals(path,name));
    }
    internal static string StateLine(string raw) {
        string rest = Rest(raw,States);
        return rest == null ? raw : State + rest;
    }
    internal static string Marked(string name,string role) {
        if (name == null) return null;
        foreach (string head in Markers)
            if (name.StartsWith(head + role,StringComparison.OrdinalIgnoreCase)) return name.Substring(head.Length + role.Length);
        return null;
    }
    internal static bool IsMarker(string name) { return Marked(name,"") != null; }
    internal static IEnumerable<string> MarkerPatterns(string role) { return Markers.Select(head => head + role + "*"); }
    internal static string Manifest(string folder,string stem) {
        foreach (string type in Manifests) { string path = Path.Combine(folder,stem + type); if (File.Exists(path)) return path; }
        return null;
    }
    internal static IEnumerable<string> ManifestFiles(string folder) {
        return Manifests.SelectMany(type => Directory.GetFiles(folder,"*" + type)).Where(f => Manifests.Contains(Path.GetExtension(f).ToLowerInvariant()));
    }
    internal static bool IsVariable(string key) { return VariableRest(key) != null; }
    static string VariableRest(string key) {
        if (key == null) return null;
        foreach (string head in Prefixes) if (key.StartsWith(head,StringComparison.OrdinalIgnoreCase)) return key.Substring(head.Length);
        return null;
    }
    internal static string Variable(string key) {
        string rest = VariableRest(key);
        return rest == null ? key : Variables + rest;
    }
    internal static IEnumerable<string> VariablePrefixes { get { return Prefixes; } }

    internal static readonly List<string> Said = new List<string>(), Shown = new List<string>();
    internal static void Say(string line) { Said.Add(line); Shown.Add(line); }
    internal static List<string> Environment() {
        var said = Said;
        if (!Renamed) return said;
        var all = System.Environment.GetEnvironmentVariables();
        foreach (string prefix in OldVariables) {
            var old = all.Keys.Cast<object>().Select(k => k as string)
                .Where(k => k != null && k.Length > prefix.Length && k.StartsWith(prefix,StringComparison.OrdinalIgnoreCase))
                .OrderBy(k => k,StringComparer.Ordinal).ToList();
            foreach (string key in old) {
                string name = Variables + key.Substring(prefix.Length), value = all[key] as string, now = System.Environment.GetEnvironmentVariable(name);
                string read = "env: " + key + " is read under its old name; use " + name + ". The old name stops working in " + Until;
                if (now == null) {
                    System.Environment.SetEnvironmentVariable(name,value);
                    Say(read);
                } else if (now == value) said.Add(read);
                else Say("env: " + name + " and " + key + " are both set; " + name + " is used");
                System.Environment.SetEnvironmentVariable(key,null);
            }
        }
        return said;
    }
    internal static IEnumerable<string> OldFolders { get { return OldProducts; } }
}
}
