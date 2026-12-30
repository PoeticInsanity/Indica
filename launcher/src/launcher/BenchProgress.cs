// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;

namespace Coroq {
internal sealed class BenchProgress {
    internal enum Stage { Loading, Approach, Flight, Waiting, Finishing }

    internal Stage Now;
    internal string WaitingFor;
    internal int Pass, Zone, Run = 1, Runs = 1;
    internal bool Lap;
    internal double Seconds, Length;
    internal double? Left;
    internal List<int> Zones = new List<int>();
    internal int Step;
    internal double Fraction { get { return Now == Stage.Finishing ? 1 : Length > 0 ? Math.Max(0,Math.Min(1,Seconds / Length)) : 0; } }

    internal static BenchProgress Of(List<Benchmark.Event> events,List<BenchPass> plan,BenchRoute route,Benchmark.Timing timing,long startNs,long nowNs) {
        var p = new BenchProgress { Runs = Benchmark.Rounds(plan) };
        long flight = -1; bool flown = false, ended = false;
        foreach (var e in events) {
            if (e.Kind == "pass") { int n; if (Int32.TryParse(e.Name,NumberStyles.None,CultureInfo.InvariantCulture,out n)) { p.Pass = n; flight = -1; flown = false; } }
            else if (e.Kind == "phase" && e.Name == "flight") flight = e.Ns;
            else if (e.Kind == "finish" && e.Name == "flyover") flown = true;
            else if (e.Kind == "finish" && e.Name == "session") ended = true;
        }
        var at = Benchmark.PassOf(plan,p.Pass) ?? plan.FirstOrDefault();
        p.Zone = at == null ? 0 : at.Zone;
        p.Lap = at != null && at.Warmup;
        p.Run = at == null || at.Warmup ? 1 : Math.Max(1,at.Round);
        var lap = plan.Select((x,i) => new KeyValuePair<int,BenchPass>(i + 1,x)).Where(x => at != null && x.Value.Warmup == at.Warmup && x.Value.Round == at.Round).ToList();
        p.Zones = lap.Select(x => x.Value.Zone).ToList();
        p.Step = Math.Max(0,lap.FindIndex(x => x.Key == Math.Max(1,p.Pass)));
        p.WaitingFor = Benchmark.Waiting(events);
        p.Length = Benchmark.Seconds(route,Math.Max(1,p.Zone));
        if (flight >= 0) p.Seconds = flown ? p.Length : Math.Max(0,Math.Min(p.Length,(nowNs - flight) / 1e9));
        p.Now = ended ? Stage.Finishing : p.WaitingFor != null ? Stage.Waiting : p.Pass == 0 ? Stage.Loading : flight >= 0 ? Stage.Flight : Stage.Approach;
        p.Left = ended ? null : Benchmark.SecondsLeft(events,nowNs,plan,timing ?? new Benchmark.Timing(),startNs,route);
        return p;
    }
}

internal sealed class BenchFrames {
    const double SlowMs = 100, RateOverMs = 2000;
    const int MostAtOnce = 4 * 1024 * 1024;

    readonly string file;
    readonly Dictionary<string,Chain> chains = new Dictionary<string,Chain>(StringComparer.Ordinal);
    long read;
    string rest = "";

    sealed class Chain {
        internal long LastNs = -1;
        internal int LastWindow = -1, Slow;
        internal readonly Queue<KeyValuePair<long,bool>> Recent = new Queue<KeyValuePair<long,bool>>();
        internal long Pictures;
    }
    internal struct Window { internal long Start, End; }

    internal BenchFrames(string file) { this.file = file; }

    internal static List<Window> Measured(List<Benchmark.Event> events,List<BenchPass> plan) {
        var windows = new List<Window>();
        int pass = 0; long start = -1;
        foreach (var e in events) {
            if (e.Kind == "pass") { int n; pass = Int32.TryParse(e.Name,NumberStyles.None,CultureInfo.InvariantCulture,out n) ? n : 0; start = -1; continue; }
            var p = Benchmark.PassOf(plan,pass);
            if (p == null || p.Warmup) continue;
            if (e.Kind == "phase" && e.Name == "flight") start = e.Ns;
            else if (e.Kind == "finish" && e.Name == "flyover" && start >= 0) { windows.Add(new Window { Start = start, End = e.Ns }); start = -1; }
        }
        if (start >= 0) windows.Add(new Window { Start = start, End = Int64.MaxValue });
        return windows;
    }

    internal void Follow(List<Window> windows) {
        try {
            using (var s = new FileStream(file,FileMode.Open,FileAccess.Read,FileShare.ReadWrite | FileShare.Delete)) {
                if (s.Length < read) { read = 0; rest = ""; chains.Clear(); }
                s.Seek(read,SeekOrigin.Begin);
                var bytes = new byte[Math.Min(MostAtOnce,s.Length - read)];
                int got = 0, n;
                while (got < bytes.Length && (n = s.Read(bytes,got,bytes.Length - got)) > 0) got += n;
                read += got;
                rest += Encoding.ASCII.GetString(bytes,0,got);
            }
        } catch (IOException) { return; } catch (UnauthorizedAccessException) { return; }
        int end = rest.LastIndexOf('\n');
        if (end < 0) return;
        foreach (string line in rest.Substring(0,end).Split('\n')) Take(line,windows);
        rest = rest.Substring(end + 1);
    }
    void Take(string line,List<Window> windows) {
        var cells = line.Split(',');
        long ticks, hz;
        string mark = cells.Length < 4 ? Benchmark.GeneratedMark : cells[3].Trim();
        if (mark == Benchmark.GeneratedMark || !Int64.TryParse(cells[0],NumberStyles.None,CultureInfo.InvariantCulture,out ticks)
            || !Int64.TryParse(cells[1],NumberStyles.None,CultureInfo.InvariantCulture,out hz) || hz <= 0) return;
        long ns = (long)((decimal)ticks * 1000000000m / hz);
        Chain chain;
        if (!chains.TryGetValue(cells[2],out chain)) chains[cells[2]] = chain = new Chain();
        int window = windows.FindIndex(w => ns >= w.Start && ns < w.End);
        if (window >= 0) {
            if (window == chain.LastWindow && (ns - chain.LastNs) / 1e6 > SlowMs) chain.Slow++;
            chain.Pictures++;
        }
        if (window != chain.LastWindow) chain.Recent.Clear();
        chain.LastWindow = window; chain.LastNs = Math.Max(ns,chain.Recent.Count > 0 ? chain.LastNs : ns);
        chain.Recent.Enqueue(new KeyValuePair<long,bool>(ns,mark == Benchmark.ExtraMark));
        while (chain.Recent.Count > 0 && (chain.LastNs - chain.Recent.Peek().Key) / 1e6 > RateOverMs) chain.Recent.Dequeue();
    }

    Chain Main { get { return chains.Values.OrderByDescending(c => c.Pictures).ThenByDescending(c => c.LastNs).FirstOrDefault(); } }
    internal int Slow { get { var c = Main; return c == null ? 0 : c.Slow; } }
    internal double? Rate { get { return Over(c => c.Recent.Count - 1); } }
    internal double? Flow { get { return Over(c => c.Recent.Count(p => p.Value)); } }
    double? Over(Func<Chain,int> pictures) {
        var c = Main;
        if (c == null || c.Recent.Count < 2) return null;
        double span = (c.LastNs - c.Recent.Peek().Key) / 1e9;
        return span > 0 ? (double?)(pictures(c) / span) : null;
    }
}
}
