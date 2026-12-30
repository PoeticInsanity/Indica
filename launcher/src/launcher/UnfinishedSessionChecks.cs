// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;

namespace Coroq {
internal static class P0ReportChecks {
    internal static void Run(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("p0Reports: " + what); };
        string home = Path.Combine(root,"p0-home"), data = Path.Combine(root,"p0-data");
        Directory.CreateDirectory(home); Directory.CreateDirectory(data);
        var p = new Preferences { language = "en", data = data, cache = Path.Combine(root,"p0-cache") };
        GpuMarkers.EngineProbe = () => false;
        try {
            need(Diagnostics.Parts.Of("logs/stalls.log") == "engine" && Diagnostics.Parts.Of("logs/benchmark/stalls.log") == "benchmark"
                && Diagnostics.Parts.Of("logs/" + Shell.RunningMark) == "engine","the parts of stalls.log and the session's mark");
            int engine = Diagnostics.Available(home,p)["engine"];
            File.WriteAllText(Path.Combine(data,"stalls.log"),"stall: frame 14183 not begun for 10027 ms; every thread's stack follows\n");
            need(Diagnostics.Available(home,p)["engine"] == engine + 1,"the game's stalls.log not joined");
            string run = Path.Combine(Benchmark.Runs(home),"20261210-020000");
            Directory.CreateDirectory(Path.Combine(run,"data"));
            int bench = Diagnostics.Available(home,p)["benchmark"];
            File.WriteAllText(Path.Combine(run,"data","stalls.log"),"stall: frame 900 not begun for 5015 ms\n");
            need(Diagnostics.Available(home,p)["benchmark"] == bench + 1,"the benchmark's stalls.log not joined");
            need(Shell.UnfinishedSession(home) == null,"a mark read where there is none");
            string mark = Path.Combine(home,Shell.RunningMark);
            File.WriteAllText(mark,"unix time 1796851200, process 12345, coroq 0.3.1\n");
            need(Shell.UnfinishedSession(home) == "unix time 1796851200, process 12345, coroq 0.3.1","the mark's line");
            need(Diagnostics.Available(home,p)["engine"] == engine + 2,"the mark not joined");
            GpuMarkers.EngineProbe = () => true;
            need(Shell.UnfinishedSession(home) == null,"an engine runs: the mark is its own session's");
            need(File.Exists(mark),"the mark touched");
            var t0 = new DateTime(2026,12,10,2,0,0,DateTimeKind.Utc);
            need(!Shell.PicturesStalled(t0,t0.AddSeconds(Shell.PicturesStallSeconds - 0.1)) && Shell.PicturesStalled(t0,t0.AddSeconds(Shell.PicturesStallSeconds)),"the pictures' watch");
            foreach (string code in Locale.Codes) {
                var l = new Locale(code);
                need(l.T("lastSessionUnfinished").Length > 0,"the notice in " + code);
                need(Shell.TimeoutAdvice(new PcFacts { TdrLevel = 0 },l) == l.T("adviceTdrOff") && Shell.TimeoutAdvice(new PcFacts { TdrDelay = 1 },l) == l.T("adviceTdrShort"),
                    "what the notice adds where Windows never restarts the card, or too soon, in " + code);
                need(Shell.TimeoutAdvice(new PcFacts(),l) == null && Shell.TimeoutAdvice(new PcFacts { TdrLevel = 3, TdrDelay = 10 },l) == null,"the notice of a PC left as Windows sets it, in " + code);
            }
        } finally { GpuMarkers.EngineProbe = null; }
        Console.WriteLine("p0Reports: stalls.log joined (game and benchmark), the unfinished session's mark read and joined, never touched; the pictures' watch at " + Shell.PicturesStallSeconds + " s");
    }
}
}
