// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    static partial void RouteForTests(ref BenchRoute route) {
        route = Benchmark.ReadTracks(BenchChecks.Fixture(BenchChecks.CameraFixture)).First(x => x.Name == Benchmark.DefaultRoute);
    }
    partial void NoteFaults(string shot,string folder) {
        string asked = Environment.GetEnvironmentVariable("COROQ_CAPTURE_FAULTS");
        if (asked == "2") File.WriteAllLines(Path.Combine(folder,shot + ".words"),PageWords(this));
        else if (asked != "1") return;
        var found = PageFaults(this,shot);
        if (lastPageFailure != null) found.Insert(0,shot + ": " + lastPageFailure);
        lastPageFailure = null;
        if (found.Count > 0) File.WriteAllLines(Path.Combine(folder,shot + ".txt"),found);
    }
}
}
