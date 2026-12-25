// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class ProductNames {
    internal const string Product = "Indica", Id = "indica", Variables = "COROQ_", State = "coroq-state ";
    internal const string Launcher = "Indica.exe", Desktop = "coroq-desktop.exe", Setup = "IndicaSetup.exe", FileList = "indica-files.json";
    internal const string Marker = ".indica-", Manifest = ".cqm", Seals = "cqseal", Images = "coroq";
    internal const string Repository = "https://github.com/PoeticInsanity/Indica", Latest = Repository + "/releases";
    internal const string Mirror = "";
    internal const string Portable = "Indica-windows-x64.zip";
    internal const string BenchTool = "VIrage", BenchToolPage = "https://github.com/VIrage-bench/VIrage";
    internal const string KeysTool = "TrueKeys", KeysToolPage = "https://github.com/FiveNine/truekeys";
    internal static string LatestShown { get { return Latest.Substring("https://".Length); } }
    internal static readonly string[] Programs = {"Indica.exe","coroq-desktop.exe","coroq-cli.exe","coroq-nvprofile.exe",@"native\coroq-engine.exe",@"native\coroq-engine-znver5.exe",
        @"native\coroq-engine-znver4.exe",@"native\coroq-watch.exe"};
    internal static readonly string[] Required = {Launcher,Desktop,FileList};

    internal static bool IsProduct(object read) { return String.Equals(read as string,Id,StringComparison.Ordinal); }
    internal static string FileListIn(string folder) {
        string path = Path.Combine(folder,FileList);
        return File.Exists(path) ? path : null;
    }
    internal static string LauncherIn(string install) { return Path.Combine(install,Launcher); }
    internal static bool IsLauncher(string name) {
        return StringComparer.OrdinalIgnoreCase.Equals(name,Launcher) || IsDesktop(name);
    }
    internal static bool IsDesktop(string name) { return StringComparer.OrdinalIgnoreCase.Equals(name,Desktop); }
    internal static bool Beside(string path,string program) {
        try {
            return IsLauncher(Path.GetFileName(path)) && StringComparer.OrdinalIgnoreCase.Equals(Path.GetDirectoryName(path),Path.GetDirectoryName(program));
        } catch (ArgumentException) { return false; }
    }
    internal static string Marked(string name,string role) {
        if (name == null || !name.StartsWith(Marker + role,StringComparison.OrdinalIgnoreCase)) return null;
        return name.Substring(Marker.Length + role.Length);
    }
    internal static bool IsMarker(string name) { return Marked(name,"") != null; }
    internal static string MarkerPattern(string role) { return Marker + role + "*"; }
    internal static string ManifestIn(string folder,string stem) {
        string path = Path.Combine(folder,stem + Manifest);
        return File.Exists(path) ? path : null;
    }
    internal static bool IsVariable(string key) { return key != null && key.StartsWith(Variables,StringComparison.OrdinalIgnoreCase); }
    internal static string Variable(string key) { return IsVariable(key) ? Variables + key.Substring(Variables.Length) : key; }
}
}
