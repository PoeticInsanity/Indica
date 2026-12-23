// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Runtime;

namespace Coroq {
internal static class EarlyCode {
    internal const string Switch = "COROQ_LAUNCHER_EARLY", Folder = "early";
    internal static readonly string Last = typeof(EarlyCode).Module.ModuleVersionId.ToString("N"), Most = Last + "-most";
    internal static bool Enabled { get { return Product.Enabled(Switch); } }
    internal static bool Start(string home) {
        if (!Enabled) return false;
        try {
            string folder = Path.Combine(home,Folder);
            Directory.CreateDirectory(folder);
            Choose(folder);
            ProfileOptimization.SetProfileRoot(folder);
            ProfileOptimization.StartProfile(Last);
            return true;
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return false; }
    }
    static void Choose(string folder) {
        foreach (string file in Directory.GetFiles(folder)) if (!Path.GetFileName(file).StartsWith(Last,StringComparison.Ordinal)) File.Delete(file);
        var last = new FileInfo(Path.Combine(folder,Last)); var most = new FileInfo(Path.Combine(folder,Most));
        if (last.Exists && (!most.Exists || last.Length >= most.Length)) last.CopyTo(most.FullName,true);
        else if (most.Exists) most.CopyTo(last.FullName,true);
    }
}
}
