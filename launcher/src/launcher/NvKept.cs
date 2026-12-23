// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text;

namespace Coroq {
internal static class NvKept {
    internal const string Switch = "COROQ_LAUNCHER_NVPROFILE_KEPT", FileName = "nvidia-profile-read.txt";
    const string Head = "nvidia-profile 1";
    const int Most = 1024 * 1024;
    internal static Func<string,IEnumerable<string>> FilesProbe;

    static IEnumerable<string> Watched(string tool) {
        if (FilesProbe != null) return FilesProbe(tool);
        string drs = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData),"NVIDIA Corporation","Drs");
        return new[]{ Path.Combine(drs,"nvdrsdb0.bin"),Path.Combine(drs,"nvdrsdb1.bin"),Path.Combine(drs,"nvdrssel.bin"),
            Path.Combine(Environment.SystemDirectory,"nvapi64.dll"),tool };
    }
    internal static string PathIn(string home) { return Path.Combine(home,FileName); }
    static bool Expected(Exception e) {
        return e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is NotSupportedException || e is System.Security.SecurityException;
    }
    internal static string Marks(string tool) {
        if (tool == null || !Product.Enabled(Switch)) return null;
        var marks = new StringBuilder(Head);
        try {
            foreach (string path in Watched(tool)) {
                var file = new FileInfo(path);
                if (!file.Exists) return null;
                marks.Append(' ').Append(file.Length.ToString(CultureInfo.InvariantCulture)).Append('-').Append(file.LastWriteTimeUtc.Ticks.ToString(CultureInfo.InvariantCulture));
            }
        } catch (Exception e) { if (!Expected(e)) throw; return null; }
        return marks.ToString();
    }
    internal static Shell.NvRun Read(string home,string marks) {
        if (marks == null) return null;
        try {
            string text = Files.ReadOptional(PathIn(home),Most);
            return text != null && text.StartsWith(marks + "\n",StringComparison.Ordinal) ? new Shell.NvRun { Code = 0, Output = text.Substring(marks.Length + 1) } : null;
        } catch (Exception e) { if (!Expected(e) && !(e is InvalidDataException)) throw; return null; }
    }
    internal static void Keep(string home,string marks,string after,Shell.NvRun shown) {
        if (marks == null || marks != after || shown == null || shown.Code != 0 || NvRead.Parse(shown.Output) == null) return;
        try { Files.WriteAtomic(PathIn(home),marks + "\n" + shown.Output); }
        catch (Exception e) { if (!Expected(e)) throw; }
    }
}
}
