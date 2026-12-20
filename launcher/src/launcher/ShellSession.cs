// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.IO;

namespace Coroq {
internal sealed partial class Shell {
    string sessionFolder;

    internal bool ApplySession(ProcessStartInfo command) {
        sessionFolder = MeasuredSession.NewFolder(home);
        if (CliRun != null && !CliMark(sessionFolder)) { Guard(delegate { if (Directory.Exists(sessionFolder)) Files.RemoveTree(sessionFolder); }); sessionFolder = null; return false; }
        command.EnvironmentVariables["COROQ_SESSION_DIR"] = sessionFolder;
        LiveChannel(command);
        return true;
    }
    internal void LiveChannel(ProcessStartInfo command) {
        if (demo) return;
        string file = CliExtras.LiveFile(home);
        try {
            Directory.CreateDirectory(Path.GetDirectoryName(file));
            if (File.Exists(file)) File.Delete(file);
            command.EnvironmentVariables["COROQ_LIVE_FILE"] = file;
        } catch (IOException) {} catch (UnauthorizedAccessException) {}
    }
    internal string Gb(int mb) { return (mb / 1024.0).ToString("0.0",locale.Culture) + " " + T(RunMetrics.Enabled ? "benchBinaryUnit" : "sessionGb"); }
}
}
