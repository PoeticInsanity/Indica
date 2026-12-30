// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;

namespace Coroq {
internal static class WindowsPowerShell {
    internal const string Options = "-NoProfile -NonInteractive -Command ";
    internal const string Strict = "$ErrorActionPreference = 'Stop'; $env:PSModulePath = $PSHOME + '\\Modules'; ";
    internal static string Arguments(string command) {
        if (command.IndexOfAny(new[]{ '"','\r','\n' }) >= 0 || command.EndsWith("\\",StringComparison.Ordinal)) throw new ArgumentException("a command that does not stay in one piece");
        return Options + "\"" + command + "\"";
    }
    internal static string Executable { get { return Path.Combine(Environment.SystemDirectory,"WindowsPowerShell","v1.0","powershell.exe"); } }

    internal static int Elevated(string program,string arguments) {
        if (Product.TestHeadless) throw new InvalidOperationException("no elevation in the headless tests");
        using (var p = Process.Start(StartInfo(program,arguments))) {
            if (!p.WaitForExit(120000)) {
                try { p.Kill(); } catch (InvalidOperationException) {} catch (Win32Exception) {}
                return -1;
            }
            return p.ExitCode;
        }
    }

    internal static ProcessStartInfo StartInfo(string program,string arguments) {
        return new ProcessStartInfo(program,arguments) { UseShellExecute = true, Verb = "runas", WorkingDirectory = Environment.SystemDirectory };
    }
}
}
