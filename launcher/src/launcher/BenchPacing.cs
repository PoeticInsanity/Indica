// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed class BenchPacing {
    internal const int LeastPictures = 200, LeastGroups = 100;
    internal const double EvenFrom = 0.75, StuckFrom = 15;
    const double LongestGroupMs = 250, StuckUnder = 0.5, LateOver = 1.75, LeastCallMs = 0.1;

    internal struct Picture {
        internal double Ms;
        internal bool Generated;
        internal int Pass;
    }

    internal int Multiplier, Groups;
    internal double[] Gaps;
    internal double Evenness, Stuck, Late;
    internal bool Even { get { return Evenness >= EvenFrom && Stuck < StuckFrom; } }
    internal int Percent { get { return (int)Math.Round(Evenness * 100); } }

    static double Median(List<double> values) {
        values.Sort();
        int half = values.Count / 2;
        return values.Count % 2 == 1 ? values[half] : (values[half - 1] + values[half]) / 2;
    }

    internal static BenchPacing Measure(IList<Picture> pictures) {
        if (pictures == null) return null;
        int generated = pictures.Count(p => p.Generated);
        if (generated < LeastPictures || pictures.Count - generated < LeastPictures) return null;
        var groups = new List<List<double>>();
        var open = new List<double>();
        for (int i = 1; i < pictures.Count; i++) {
            if (pictures[i].Pass != pictures[i - 1].Pass) { open = new List<double>(); continue; }
            open.Add(pictures[i].Ms - pictures[i - 1].Ms);
            if (pictures[i].Generated) continue;
            groups.Add(open);
            open = new List<double>();
        }
        var sizes = groups.Where(g => g.Count >= 2).GroupBy(g => g.Count).OrderByDescending(g => g.Count()).ThenBy(g => g.Key).FirstOrDefault();
        if (sizes == null) return null;
        int size = sizes.Key;
        var kept = groups.Where(g => g.Count == size && g.Sum() < LongestGroupMs && g.Sum() > 0).ToList();
        if (kept.Count < LeastGroups) return null;
        var gaps = Enumerable.Range(0,size).Select(k => Median(kept.Select(g => g[k]).ToList())).ToArray();
        if (gaps.Min() < LeastCallMs) return null;
        int stuck = 0, late = 0;
        foreach (var g in kept) {
            double step = g.Sum() / size;
            stuck += g.Count(x => x < StuckUnder * step);
            late += g.Count(x => x > LateOver * step);
        }
        double shown = (double)kept.Count * size;
        return new BenchPacing { Multiplier = size, Groups = kept.Count, Gaps = gaps, Evenness = Math.Round(gaps.Min() / gaps.Max(),2),
            Stuck = Math.Round(100 * stuck / shown,1), Late = Math.Round(100 * late / shown,1) };
    }

    internal static List<Picture> Pictures(IEnumerable<string> lines,Func<int,bool> measured) {
        int ticksAt = -1, hzAt = -1, chainAt = -1, passAt = -1, madeAt = -1;
        bool header = true;
        var chains = new Dictionary<string,List<Picture>>(StringComparer.Ordinal);
        foreach (string line in lines) {
            var cells = line.Split(',');
            if (header) {
                header = false;
                ticksAt = Array.IndexOf(cells,"qpc_ticks"); hzAt = Array.IndexOf(cells,"qpc_hz"); chainAt = Array.IndexOf(cells,"swap_chain");
                passAt = Array.IndexOf(cells,"pass"); madeAt = Array.IndexOf(cells,"generated");
                if (ticksAt < 0 || hzAt < 0 || chainAt < 0 || passAt < 0 || madeAt < 0) return null;
                continue;
            }
            long ticks, hz; int pass;
            if (cells.Length <= Math.Max(Math.Max(ticksAt,hzAt),Math.Max(Math.Max(chainAt,passAt),madeAt))) continue;
            if (!Int64.TryParse(cells[ticksAt],NumberStyles.None,CultureInfo.InvariantCulture,out ticks) || !Int64.TryParse(cells[hzAt],NumberStyles.None,CultureInfo.InvariantCulture,out hz)
                || !Int32.TryParse(cells[passAt],NumberStyles.None,CultureInfo.InvariantCulture,out pass) || hz <= 0 || !measured(pass)) continue;
            List<Picture> chain;
            if (!chains.TryGetValue(cells[chainAt],out chain)) chains[cells[chainAt]] = chain = new List<Picture>();
            chain.Add(new Picture { Ms = ticks * 1000.0 / hz, Generated = Benchmark.Inserted(cells[madeAt]), Pass = pass });
        }
        return chains.Values.OrderByDescending(c => c.Count(p => p.Generated)).ThenByDescending(c => c.Count).Select(c => c.OrderBy(p => p.Ms).ToList()).FirstOrDefault();
    }

    static readonly Dictionary<string,KeyValuePair<long,BenchPacing>> Known = new Dictionary<string,KeyValuePair<long,BenchPacing>>(StringComparer.OrdinalIgnoreCase);
    const int MostKnown = 64;

    internal static BenchPacing Of(string folder) {
        if (String.IsNullOrEmpty(folder)) return null;
        string file = Path.Combine(folder,"frames.csv");
        try {
            var info = new FileInfo(file);
            if (!info.Exists) return null;
            long stamp = info.LastWriteTimeUtc.Ticks ^ info.Length;
            KeyValuePair<long,BenchPacing> known;
            lock (Known) if (Known.TryGetValue(file,out known) && known.Key == stamp) return known.Value;
            int round;
            var plan = Benchmark.ReadPlan(Benchmark.SessionOf(folder,out round) ?? folder);
            var pacing = Measure(Pictures(Benchmark.ReadLines(file),pass => { var p = Benchmark.PassOf(plan,pass); return p == null || !p.Warmup; }));
            lock (Known) {
                if (Known.Count >= MostKnown) Known.Clear();
                Known[file] = new KeyValuePair<long,BenchPacing>(stamp,pacing);
            }
            return pacing;
        } catch (Exception e) { if (e is IOException || e is UnauthorizedAccessException) return null; throw; }
    }
}
}
