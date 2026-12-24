// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;

namespace Coroq {
internal static class CompatLayerChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("compatLayer: " + what); }

    static string Child() {
        var start = new ProcessStartInfo(Path.Combine(Environment.SystemDirectory,"cmd.exe"),"/d /c if defined " + CompatLayer.Name + " (echo %" + CompatLayer.Name + "%) else (echo -)") {
            UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true };
        using (var child = Process.Start(start)) { string said = child.StandardOutput.ReadToEnd().Trim(); child.WaitForExit(); return said; }
    }

    internal static void Run() {
        var layers = new Dictionary<string,string> {
            {"Win8RTM",null}, {"WIN7RTM",null}, {"VistaSP2",null}, {"WINXPSP3",null}, {"~ WIN8RTM",null}, {"~ WIN8RTM RUNASADMIN","~ RUNASADMIN"},
            {"DisableDXMaximizedWindowedMode Win7RTM HighDpiAware","DisableDXMaximizedWindowedMode HighDpiAware"},
            {"HighDpiAware","HighDpiAware"}, {"~ RUNASADMIN","~ RUNASADMIN"}, {"",""}
        };
        foreach (var pair in layers) Need(CompatLayer.Kept(pair.Key) == pair.Value,"'" + pair.Key + "' leaves '" + CompatLayer.Kept(pair.Key) + "'");
        Need(CompatLayer.Kept(null) == null,"nothing set");
        string before = Environment.GetEnvironmentVariable(CompatLayer.Name), off = Environment.GetEnvironmentVariable(CompatLayer.Switch);
        try {
            Environment.SetEnvironmentVariable(CompatLayer.Switch,null);
            Environment.SetEnvironmentVariable(CompatLayer.Name,"HighDpiAware WIN8RTM");
            Need(Child().EndsWith("WIN8RTM",StringComparison.OrdinalIgnoreCase),"a program started from here takes the mode: " + Child());
            Need(CompatLayer.Drop() == "HighDpiAware WIN8RTM" && Child().Equals("HighDpiAware",StringComparison.OrdinalIgnoreCase),"the version is dropped, the rest stays: " + Child());
            Need(CompatLayer.Drop() == null,"dropped once");
            Environment.SetEnvironmentVariable(CompatLayer.Name,"WIN8RTM");
            Need(CompatLayer.Drop() == "WIN8RTM" && Child() == "-","nothing is left: " + Child());
            Environment.SetEnvironmentVariable(CompatLayer.Switch,"0");
            Environment.SetEnvironmentVariable(CompatLayer.Name,"WIN8RTM");
            Need(CompatLayer.Drop() == null && Environment.GetEnvironmentVariable(CompatLayer.Name) == "WIN8RTM","switch off");
        } finally { Environment.SetEnvironmentVariable(CompatLayer.Name,before); Environment.SetEnvironmentVariable(CompatLayer.Switch,off); }
        Console.WriteLine("compatLayer: the older Windows a player chooses for Coroq stays out of the programs it starts, " + layers.Count + " settings; the rest of them is kept");
    }
}
}
