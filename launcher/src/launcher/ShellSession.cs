// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.IO;

namespace Coroq {
internal sealed partial class Shell {
    string sessionFolder;

    internal bool ApplySession(ProcessStartInfo command) {
        sessionFolder = LaunchPrep.StartSession(home,command,CliRun != null ? (Func<string,bool>)CliMark : null);
        return sessionFolder != null;
    }
    internal string Gb(int mb) { return (mb / 1024.0).ToString("0.0",locale.Culture) + " " + T(RunMetrics.Enabled ? "benchBinaryUnit" : "sessionGb"); }
}
}
