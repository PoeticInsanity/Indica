// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;

namespace Coroq {
internal sealed class PlayClock {
    internal static readonly TimeSpan Gap = TimeSpan.FromMinutes(2);
    readonly Func<TimeSpan> now;
    TimeSpan last;
    double total;
    long given;

    internal PlayClock() : this(null) {}
    internal PlayClock(Func<TimeSpan> clock) {
        if (clock == null) { var watch = Stopwatch.StartNew(); clock = () => watch.Elapsed; }
        now = clock;
        last = now();
    }
    internal long Take() {
        var at = now();
        var step = at - last;
        last = at;
        if (step < TimeSpan.Zero) step = TimeSpan.Zero;
        if (step > Gap) step = Gap;
        total += step.TotalSeconds;
        long whole = (long)total - given;
        given += whole;
        return whole;
    }
}
}
