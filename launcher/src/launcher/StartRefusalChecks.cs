// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Security.AccessControl;
using System.Security.Principal;

namespace Coroq {
internal static class StartRefusalChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("startRefused: " + what); }

    internal static void Run(string root) {
        const string layer = "__COMPAT_LAYER", engine = @"C:\Coroq\native\coroq-engine.exe";
        var keys = new Dictionary<int,string> { {4551,"startUnsigned"}, {4556,"startUnsigned"}, {4557,"startUnsigned"}, {4559,"startUnsigned"}, {225,"startThreat"},
            {226,"startThreat"}, {740,"startElevated"}, {5,"engineStartFailed"}, {193,"engineStartFailed"}, {1455,"engineStartFailed"} };
        foreach (var pair in keys) {
            var problem = StartRefusal.Of(engine,new Win32Exception(pair.Key));
            Need(problem.Message == pair.Value,"error " + pair.Key + ": " + problem.Message);
            foreach (string code in Locale.Codes) {
                string said = new Locale(code,code).Error(problem);
                Need(said.Contains(engine) && said.IndexOf('{') < 0 && (pair.Value != "engineStartFailed" || said.Contains(new Win32Exception(pair.Key).Message)),"error " + pair.Key + " in " + code + ": " + said);
            }
        }
        Need(StartRefusal.Of("tool.exe",new Win32Exception(5),"nvToolFailed").Message == "nvToolFailed"
            && StartRefusal.Of("tool.exe",new Win32Exception(4551),"nvToolFailed").Message == "startUnsigned","the tool of the NVIDIA profile keeps its own words for the rest");

        string program = Path.Combine(root,"stand-in.exe"), before = Environment.GetEnvironmentVariable(layer);
        File.Copy(Path.Combine(Environment.SystemDirectory,"whoami.exe"),program);
        Func<string> refused = delegate {
            try {
                using (var child = Process.Start(new ProcessStartInfo(program) { UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true })) { child.StandardOutput.ReadToEnd(); child.WaitForExit(); }
                return null;
            } catch (Win32Exception e) { return StartRefusal.Of(program,e).Message; }
        };
        Need(refused() == null,"the stand-in starts");
        bool elevated = new WindowsPrincipal(WindowsIdentity.GetCurrent()).IsInRole(WindowsBuiltInRole.Administrator);
        try {
            Environment.SetEnvironmentVariable(layer,"RunAsAdmin");
            string said = refused();
            Need(elevated || said == "startElevated","a program set to run as administrator: " + said);
        } finally { Environment.SetEnvironmentVariable(layer,before); }
        var security = File.GetAccessControl(program);
        security.AddAccessRule(new FileSystemAccessRule(WindowsIdentity.GetCurrent().User,FileSystemRights.ExecuteFile,AccessControlType.Deny));
        File.SetAccessControl(program,security);
        string closed = refused();
        Need(closed == "engineStartFailed","a program Windows may not run: " + closed);

        var journal = new JournalSession();
        journal.Push("coroq-state starting"); StartRefusal.Of(journal,engine);
        journal.Push("coroq-state refused 4551");
        Problem told = null;
        try { StartRefusal.Of(journal,engine); } catch (Problem e) { told = e; }
        Need(told != null && told.Message == "startUnsigned","an engine refused under coroq-cli: " + (told == null ? "taken for a crash of the game" : told.Message));
        Console.WriteLine("startRefused: Smart App Control, an antivirus, a file set to run as administrator and the rest, in " + Locale.Codes.Length + " languages; two real refusals of Windows; an engine refused under coroq-cli is no crash");
    }
}
}
