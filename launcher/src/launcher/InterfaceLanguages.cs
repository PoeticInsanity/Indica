// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class InterfaceLanguages {
    internal static readonly bool Extended = Environment.GetEnvironmentVariable("COROQ_LANGS_39") != "0";
    internal static readonly string[] Bundled = {"en","fr","es","de","it","pt-BR","ru","pl","zh-CN"};
    static readonly string[] Native = {"English","Français","Español","Deutsch","Italiano","Português (Brasil)","Русский","Polski","简体中文"};
    internal static readonly string[] Codes = Extended ? Bundled : Bundled.Take(7).ToArray();
    internal static readonly string[] Names = Native.Take(Codes.Length).ToArray();

    internal static string Match(string tag) {
        if (String.IsNullOrWhiteSpace(tag)) return null;
        string[] parts = tag.Trim().ToLowerInvariant().Split('-','_');
        string primary = parts[0];
        if (primary == "zh" && parts.Length > 1 && parts[1] != "cn" && parts[1] != "sg" && parts[1] != "hans")
            return null;
        return Codes.FirstOrDefault(c => String.Equals(c.Split('-')[0],primary,StringComparison.OrdinalIgnoreCase));
    }

    internal const string PickedFile = "setup-language";

    internal static string Picked(string profile) {
        try {
            string file = Path.Combine(profile,PickedFile), code = File.Exists(file) ? File.ReadAllText(file) : null;
            return Codes.FirstOrDefault(c => c == code);
        } catch (Exception e) { if (!Unavailable(e)) throw; return null; }
    }
    internal static void KeepPicked(string profile,string code,string system) {
        try {
            var folder = new DirectoryInfo(profile);
            if (!folder.Exists || (folder.Attributes & FileAttributes.ReparsePoint) != 0) return;
            string file = Path.Combine(profile,PickedFile);
            File.Delete(file);
            if (code == system) return;
            using (var stream = new FileStream(file,FileMode.CreateNew,FileAccess.Write,FileShare.None))
            using (var writer = new StreamWriter(stream)) writer.Write(code);
        } catch (Exception e) { if (!Unavailable(e)) throw; }
    }
    static bool Unavailable(Exception e) { return e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException; }
}
}
