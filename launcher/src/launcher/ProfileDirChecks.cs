// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Text;

namespace Coroq {
internal static class ProfileDirChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("profileDir: " + what); }

    static string Start(string folder,out int code) {
        var start = new ProcessStartInfo(Assembly.GetExecutingAssembly().Location,"--cli no-such-command --json") {
            UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, RedirectStandardError = true,
            StandardOutputEncoding = Encoding.UTF8, StandardErrorEncoding = Encoding.UTF8
        };
        start.EnvironmentVariables[ProfileFolder.Variable] = folder;
        start.EnvironmentVariables["COROQ_TEST_HEADLESS"] = "1";
        using (var child = Process.Start(start)) {
            var output = child.StandardOutput.ReadToEndAsync();
            var error = child.StandardError.ReadToEndAsync();
            if (!child.WaitForExit(30000)) { child.Kill(); throw new TimeoutException("profileDir"); }
            code = child.ExitCode;
            return output.Result + error.Result;
        }
    }

    internal static void Run(string root) {
        string full = Path.Combine(root,"profile");
        foreach (string good in new[]{ full, " " + full + " ", full.Replace('\\','/'), @"\\server\share\coroq" }) Need(!ProfileFolder.Refuses(good),"refused: " + good);
        Need(!ProfileFolder.Refuses(null),"without the variable, the usual profile is refused");
        var bad = new[]{ "", "  ", @"keys\first", "keys/first", ".", @"..\up", @"\first", "/c/first", "C:", "C:first", @"\\", @"C:\a|b", @"%APPDATA%\first" };
        foreach (string one in bad) Need(ProfileFolder.Refuses(one),"taken: \"" + one + "\"");

        int code;
        string said = Start(@"keys\first",out code);
        Need(code == Cli.Usage && said.Contains(Product.ProfileCode) && !said.Contains("usage.unknown-command"),"the command line goes on, code " + code + ": " + said);
        said = Start(full,out code);
        Need(code == Cli.Usage && said.Contains("usage.unknown-command"),"a full path is not taken, code " + code + ": " + said);

        string headless = Environment.GetEnvironmentVariable("COROQ_TEST_HEADLESS");
        var error = Console.Error;
        try {
            Environment.SetEnvironmentVariable("COROQ_TEST_HEADLESS","1");
            using (var written = new StringWriter()) {
                Console.SetError(written);
                Need(App.ProfileNotOpened(new string[0],@"keys\first") == Cli.Usage && written.ToString().Contains(@"keys\first"),"the window: " + written);
            }
        } finally { Console.SetError(error); Environment.SetEnvironmentVariable("COROQ_TEST_HEADLESS",headless); }
        foreach (string language in Locale.Codes) {
            string line = new Locale(language).T("profileDirRefused",@"keys\first");
            Need(line.Contains(ProfileFolder.Variable) && line.Contains(@"keys\first"),"the words in " + language);
        }
        Need(ErrorCodes.Codes.ContainsKey(Product.ProfileCode),"the registry lists " + Product.ProfileCode);
        Console.WriteLine("profileDir: " + bad.Length + " values that name no full folder refused by the command line and the window, code " + Cli.Usage + ", the usual profile not opened; said in " + Locale.Codes.Length + " languages");
    }
}
}
