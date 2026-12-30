// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class GpuMarkers {
    internal static readonly string[] Names = {"gpu-markers.txt","gpu-markers-previous.txt"};
    internal const string ArchiveFolder = "gpu-markers";
    internal static Func<bool> EngineProbe;
    internal static bool EngineRuns() { return EngineProbe != null ? EngineProbe() : Product.EnginePids().Any(); }

    internal static int Archive(string home,DateTime nowUtc) {
        if (String.IsNullOrEmpty(home) || EngineRuns()) return 0;
        int moved = 0;
        string folder = Path.Combine(home,ArchiveFolder);
        string stamp = nowUtc.ToString("yyyyMMdd-HHmmss",CultureInfo.InvariantCulture);
        foreach (string name in Names) {
            string from = Path.Combine(home,name);
            try {
                if (!File.Exists(from)) continue;
                Files.NoLinks(from);
                Directory.CreateDirectory(folder);
                string kind = name == Names[0] ? "last" : "previous";
                string to = Path.Combine(folder,stamp + "-" + kind + ".txt");
                for (int n = 2; File.Exists(to) && n < 100; n++) to = Path.Combine(folder,stamp + "-" + kind + "-" + n.ToString(CultureInfo.InvariantCulture) + ".txt");
                File.Move(from,to);
                moved++;
            } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        }
        Prune(folder);
        return moved;
    }
    static void Prune(string folder) {
        try {
            if (!Directory.Exists(folder)) return;
            foreach (var old in new DirectoryInfo(folder).GetFiles("*.txt").OrderByDescending(f => f.Name,StringComparer.Ordinal).Skip(LogFiles.CrashesKept)) {
                try { old.Delete(); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
            }
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
    }
}
}
