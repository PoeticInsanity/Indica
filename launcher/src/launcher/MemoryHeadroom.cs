// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;

namespace Coroq {
internal enum Headroom { Fine, Low, Critical }

internal static class MemoryHeadroom {
    internal const string Switch = "COROQ_PREP_MEMORY_NOTICE";
    internal const long CriticalRam = 1L << 30, LowRam = 2560L << 20, CriticalCommit = 2L << 30, LowCommit = 4L << 30;

    internal static Headroom Of(long? freeRam,long? freeCommit) {
        if (freeRam < CriticalRam || freeCommit < CriticalCommit) return Headroom.Critical;
        if (freeRam < LowRam || freeCommit < LowCommit) return Headroom.Low;
        return Headroom.Fine;
    }

    internal static Headroom Now(out long? freeRam,out long? freeCommit) {
        freeRam = null; freeCommit = null;
        long ram, commit;
        if (!HardwareProbe.FreeMemory(out ram,out commit)) return Headroom.Fine;
        if (ram > 0) freeRam = ram;
        if (commit > 0) freeCommit = commit;
        return Of(freeRam,freeCommit);
    }

    internal static bool FixedPageFile(string[] entries) {
        long? bytes = CommitAdvice.FixedBytes(entries);
        return bytes.HasValue && bytes.Value > 0;
    }
}

internal sealed partial class Shell {
    Headroom memorySaid = Headroom.Fine;

    internal string LowMemoryText(Headroom level,long? freeRam,long? freeCommit,bool fixedPageFile) {
        string value = freeRam.HasValue && freeCommit.HasValue ? T("lowMemoryValue",Size(freeRam.Value),Size(freeCommit.Value))
            : freeRam.HasValue ? T("lowMemoryRam",Size(freeRam.Value)) : T("lowMemoryCommit",Size(freeCommit ?? 0));
        string body = value + Period + T(level == Headroom.Critical ? "lowMemoryCritical" : "lowMemoryAdvice");
        return fixedPageFile ? Follow(body,T("commitShortAdvice")) : body;
    }

    void WarnLowMemory() {
        if (demo || !Product.Enabled(MemoryHeadroom.Switch)) return;
        long? freeRam, freeCommit;
        var level = MemoryHeadroom.Now(out freeRam,out freeCommit);
        if (level == Headroom.Fine) { memorySaid = Headroom.Fine; return; }
        if (level <= memorySaid) return;
        memorySaid = level;
        bool fixedPageFile = MemoryHeadroom.FixedPageFile(Requirements.PagingFiles());
        Toast(T("lowMemoryTitle"),LowMemoryText(level,freeRam,freeCommit,fixedPageFile),level == Headroom.Critical ? "error" : "info");
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Low free memory before preparing shaders: " + (freeRam.HasValue ? (freeRam.Value >> 20) + " MB" : "unknown")
            + " of RAM, " + (freeCommit.HasValue ? (freeCommit.Value >> 20) + " MB" : "unknown") + " of commit free (" + (level == Headroom.Critical ? "critical" : "low") + ")");
    }
}
}
