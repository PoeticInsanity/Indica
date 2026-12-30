// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;

namespace Coroq {
internal static class BenchProgressChecks {
    const long Hz = 10000000;

    internal static void Run(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("benchProgress: " + what); };
        var route = Benchmark.Builtin;
        int zones = route.Zones.Length;
        var plan = Benchmark.Plan(true,2,route);
        var timing = new Benchmark.Timing();
        const long S = 1000000000L;
        Func<string,string,long,Benchmark.Event> e = (kind,name,at) => new Benchmark.Event { Kind = kind, Name = name, Ns = at * S };
        var events = new List<Benchmark.Event>();
        Func<long,BenchProgress> now = at => BenchProgress.Of(events,plan,route,timing,1 * S,at * S);
        var p = now(5);
        need(p.Now == BenchProgress.Stage.Loading && p.Runs == 2 && p.Run == 1 && p.Lap && p.Zones.Count == zones && p.Step == 0 && p.Fraction == 0 && p.Left > 0,"loading");
        events.Add(e("pass","2",40));
        p = now(45);
        need(p.Now == BenchProgress.Stage.Approach && p.Lap && p.Zone == 2 && p.Step == 1 && p.Seconds == 0,"on its way to a zone, the lap first");
        events.Add(e("wait","camera_align",46));
        need(now(47).Now == BenchProgress.Stage.Waiting && now(47).WaitingFor == "camera_align","waiting for the player");
        events.Clear();
        events.Add(e("pass",(zones + 3).ToString(CultureInfo.InvariantCulture),100)); events.Add(e("phase","flight",120));
        p = now(132);
        need(p.Now == BenchProgress.Stage.Flight && !p.Lap && p.Run == 1 && p.Zone == 3 && p.Step == 2 && p.Seconds == 12 && Math.Abs(p.Fraction - 12.0 / route.Zones[2].Seconds) < 1e-9,"flying");
        events.Add(e("finish","flyover",180));
        need(now(185).Fraction == 1,"flown whole");
        events.Add(e("pass",(zones * 2 + 1).ToString(CultureInfo.InvariantCulture),190));
        p = now(191);
        need(p.Run == 2 && p.Step == 0 && p.Now == BenchProgress.Stage.Approach && p.Seconds == 0,"the second run starts at the first zone");
        events.Add(e("finish","session",400));
        need(now(401).Now == BenchProgress.Stage.Finishing && !now(401).Left.HasValue,"done");
        need(BenchProgress.Of(new List<Benchmark.Event>(),new List<BenchPass> { new BenchPass { Zone = 4, Round = 1 } },route,null,0,S).Zones.SequenceEqual(new[]{ 4 }),"one zone only");

        string folder = Path.Combine(root,"progress"); Directory.CreateDirectory(folder);
        string file = Path.Combine(folder,"presents.csv");
        var small = new List<BenchPass> { new BenchPass { Zone = 1, Warmup = true }, new BenchPass { Zone = 1, Round = 1 } };
        var flights = new List<Benchmark.Event> { e("pass","1",0), e("phase","flight",10), e("finish","flyover",20), e("pass","2",25), e("phase","flight",30) };
        var windows = BenchFrames.Measured(flights,small);
        need(windows.Count == 1 && windows[0].Start == 30 * S && windows[0].End == Int64.MaxValue,"the measured flight only");
        var frames = new BenchFrames(file);
        frames.Follow(windows);
        need(frames.Slow == 0 && !frames.Rate.HasValue,"no file yet");
        Func<double,int,string,string> line = (at,made,chain) => ((long)(at * Hz)).ToString(CultureInfo.InvariantCulture) + "," + Hz + "," + chain + "," + made + ",1.0\n";
        var text = new StringBuilder("qpc_ticks,qpc_hz,swap_chain,generated,gpu_busy_ms\n");
        text.Append(line(12,0,"1")).Append(line(12.5,0,"1")).Append(line(29.7,0,"1"));
        for (int i = 0; i <= 40; i++) text.Append(line(30 + i * 0.025,0,"1")).Append(line(30.006 + i * 0.025,2,"1")).Append(line(30.012 + i * 0.025,1,"1"));
        File.WriteAllText(file,text.ToString());
        frames.Follow(windows);
        need(frames.Slow == 0 && Math.Abs(frames.Rate.Value - 80) < 3 && Math.Abs(frames.Flow.Value - 40) < 2,"80 a second, 40 of them by Indica Flow, generated ones and the way there not counted: " + frames.Rate + ", " + frames.Flow);
        string next = line(31.15,0,"1") + line(31.175,0,"1") + line(31.4,0,"1") + line(31.4,0,"2");
        File.AppendAllText(file,next.Substring(0,next.Length - 60));
        frames.Follow(windows);
        int before = frames.Slow;
        File.AppendAllText(file,next.Substring(next.Length - 60));
        frames.Follow(windows);
        need(before == 1 && frames.Slow == 2,"a line cut in two is read once whole: " + before + ", " + frames.Slow);
        flights.Add(e("finish","flyover",32));
        windows = BenchFrames.Measured(flights,small);
        File.AppendAllText(file,line(32.5,0,"1") + line(33,0,"1"));
        frames.Follow(windows);
        need(windows[0].End == 32 * S && frames.Slow == 2,"after the flight nothing counts");
        Console.WriteLine("benchProgress: stage, run, zone and time of a running benchmark; its pictures followed as they are written");
    }
}
}
