// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;

namespace Coroq {
internal static class BenchPacingChecks {
    const long Hz = 10000000;

    static List<BenchPacing.Picture> Paced(int groups,int pass,params double[] gaps) {
        var pictures = new List<BenchPacing.Picture> { new BenchPacing.Picture { Ms = pass * 100000, Pass = pass } };
        double at = pass * 100000;
        for (int g = 0; g < groups; g++)
            for (int k = 0; k < gaps.Length; k++) { at += gaps[k]; pictures.Add(new BenchPacing.Picture { Ms = at, Generated = k < gaps.Length - 1, Pass = pass }); }
        return pictures;
    }
    static void WriteFrames(string folder,IEnumerable<BenchPacing.Picture> pictures,string chain = "1",bool marked = true,string made = ",1") {
        var csv = new StringBuilder("elapsed_seconds,qpc_ticks,qpc_hz,swap_chain,frametime_ms,pass,phase" + (marked ? ",generated" : "") + "\n");
        foreach (var p in pictures)
            csv.Append("0.000000,").Append((long)(p.Ms * Hz / 1000)).Append(',').Append(Hz).Append(',').Append(chain).Append(",,").Append(p.Pass).Append(",flight_1")
               .Append(marked ? p.Generated ? made : ",0" : "").Append('\n');
        Directory.CreateDirectory(folder);
        File.WriteAllText(Path.Combine(folder,"frames.csv"),csv.ToString());
    }
    internal static void Run(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("benchPacing: " + what); };
        var even = BenchPacing.Measure(Paced(400,1,10,10,10));
        need(even != null && even.Multiplier == 3 && even.Groups == 400 && even.Even && even.Percent == 100 && even.Stuck == 0 && even.Late == 0,"three alike: even");
        var uneven = BenchPacing.Measure(Paced(400,1,8.0,10.6,4.8));
        need(uneven != null && !uneven.Even && uneven.Percent == 45 && uneven.Gaps.Select(g => Math.Round(g,1)).SequenceEqual(new[]{ 8.0, 10.6, 4.8 }),"one place short: uneven");
        need(BenchPacing.Measure(Paced(400,1,7.5,10)).Even && !BenchPacing.Measure(Paced(400,1,7.4,10)).Even,"the line at 0.75");
        var stuck = new List<BenchPacing.Picture>(); double at = 0;
        stuck.Add(new BenchPacing.Picture { Ms = 0, Pass = 1 });
        for (int g = 0; g < 500; g++) {
            bool held = g % 5 < 2;
            stuck.Add(new BenchPacing.Picture { Ms = at + (held ? 2 : 15), Generated = true, Pass = 1 }); at += 30;
            stuck.Add(new BenchPacing.Picture { Ms = at, Pass = 1 });
        }
        var held2 = BenchPacing.Measure(stuck);
        need(held2.Evenness == 1 && held2.Stuck == 20 && held2.Late == 20 && !held2.Even,"even medians, one picture in five stuck: uneven (" + held2.Stuck + ")");
        need(BenchPacing.Measure(Paced(150,1,10,10)) == null && BenchPacing.Measure(Paced(400,1,10)) == null && BenchPacing.Measure(null) == null && BenchPacing.Measure(new List<BenchPacing.Picture>()) == null,
            "too few pictures, none generated: no figure");
        need(BenchPacing.Measure(Paced(400,1,22,0.004)) == null && BenchPacing.Measure(Paced(400,1,0.004,22)) == null && BenchPacing.Measure(Paced(400,1,0.3,22)).Percent == 1,"written with the time of the rendered picture: no figure");
        var passes = BenchPacing.Measure(Paced(200,1,10,20).Concat(Paced(200,2,10,20)).ToList());
        need(passes.Groups == 400 && passes.Late == 0 && passes.Percent == 50,"the way from one pass to the next is no gap");

        string run = Path.Combine(root,"pacing","20261221-191352");
        Benchmark.SavePlan(Directory.CreateDirectory(run).FullName,new List<BenchPass> { new BenchPass { Zone = 1, Warmup = true }, new BenchPass { Zone = 1, Round = 1 } },0,0,Benchmark.Builtin);
        WriteFrames(run,Paced(900,1,3,17).Concat(Paced(300,2,10,10)));
        var read = BenchPacing.Of(run);
        need(read != null && read.Even && read.Groups == 300,"a lap first is not measured");
        need(ReferenceEquals(read,BenchPacing.Of(run)),"read once");
        WriteFrames(run,Paced(900,1,10,10).Concat(Paced(300,2,3,17)));
        need(!BenchPacing.Of(run).Even,"the file changed: read again");
        File.AppendAllText(Path.Combine(run,"frames.csv"),"cut");
        need(BenchPacing.Of(run) != null,"a cut last line");
        string round = Benchmark.RoundFolder(run,1);
        WriteFrames(round,Paced(300,2,10,10));
        need(BenchPacing.Of(round) != null && BenchPacing.Of(round).Groups == 300,"a run of a series, by its session's plan");
        string plain = Path.Combine(root,"pacing","20261221-201352");
        need(BenchPacing.Of(plain) == null && BenchPacing.Of(null) == null,"no files");
        WriteFrames(plain,Paced(400,1,10,10),marked: false);
        need(BenchPacing.Of(plain) == null,"pictures not told apart");
        WriteFrames(plain,Paced(400,1,30));
        string own = File.ReadAllText(Path.Combine(plain,"frames.csv"));
        WriteFrames(plain,Paced(300,1,10,10),"2");
        File.WriteAllText(Path.Combine(plain,"frames.csv"),own + String.Join("\n",File.ReadAllLines(Path.Combine(plain,"frames.csv")).Skip(1)) + "\n");
        need(BenchPacing.Of(plain) != null && BenchPacing.Of(plain).Groups == 300,"the swap chain with the generated pictures");
        string extra = Path.Combine(root,"pacing","20261226-201352");
        WriteFrames(extra,Paced(400,1,10,10),made: ",2");
        need(BenchPacing.Of(extra) != null && BenchPacing.Of(extra).Multiplier == 2 && BenchPacing.Of(extra).Even,"the extra rendered frames have a pacing too");
        Console.WriteLine("benchPacing: evenness by place, stuck pictures, the line between even and uneven, passes and laps apart, files read once");
    }
}
}
