// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;

namespace Coroq {
internal sealed class BenchGroup {
    internal enum Sort { Single, Same, Series, Configs, Sweep }

    internal Sort Kind;
    internal readonly List<BenchRecord> Runs = new List<BenchRecord>();

    internal BenchRecord First { get { return Runs[0]; } }
    internal DateTime At { get { return Runs.Max(r => r.At); } }
    internal List<BenchRecord> Done { get { return Runs.Where(r => r.Complete).ToList(); } }

    List<double> Values(Func<BenchRecord,double?> of) { return Done.Select(of).Where(v => v.HasValue).Select(v => v.Value).ToList(); }
    internal double? Mean(Func<BenchRecord,double?> of) { return Benchmark.MeanOf(Values(of)); }
    internal double? Spread(Func<BenchRecord,double?> of) { return Benchmark.SpreadOf(Values(of)); }
    internal bool FlowInSome { get { return Done.Any(r => r.Flow.HasValue) && Done.Any(r => !r.Flow.HasValue); } }
    internal bool? Steady {
        get {
            double? mean = Mean(r => r.Rendered.Fps), spread = Spread(r => r.Rendered.Fps);
            if (!mean.HasValue || !spread.HasValue || mean.Value <= 0) return null;
            return spread.Value / mean.Value * 100 <= (Done[0].Warm ? BenchHistory.WarmNoise : BenchHistory.ColdNoise);
        }
    }
}

internal static class BenchGroups {
    internal const int Least = 2;

    static string Same(BenchRecord r) {
        if (!r.Complete || r.Series != null || r.Fingerprint == null) return null;
        return String.Join("|",new[]{ r.At.ToLocalTime().ToString("yyyyMMdd",CultureInfo.InvariantCulture), r.Version ?? "", r.Setting("engine") ?? "", r.Setting("frame_generator") ?? "", r.Fingerprint });
    }

    internal static List<BenchGroup> Of(IEnumerable<BenchRecord> runs) {
        var ordered = runs.OrderByDescending(r => r.At).ToList();
        var groups = new List<BenchGroup>();
        var told = ordered.Where(r => Same(r) != null).GroupBy(Same).ToDictionary(g => g.Key,
            g => BenchHistory.WhenSaid.Where(k => g.Select(r => r.Setting(k)).Where(v => v != null).Distinct().Count() > 1).ToArray());
        Func<BenchRecord,string> key = r => {
            string same = Same(r);
            return same == null ? null : String.Concat(new[]{ same }.Concat(told[same].Select(k => "|" + r.Setting(k))));
        };
        var alike = new HashSet<string>(ordered.Select(key).Where(k => k != null).GroupBy(k => k).Where(k => k.Count() >= Least).Select(k => k.Key));
        var open = new Dictionary<string,BenchGroup>(StringComparer.Ordinal);
        foreach (var r in ordered) {
            string same = r.Series != null ? "series|" + r.Series : key(r);
            if (r.Series == null && (same == null || !alike.Contains(same))) {
                var alone = new BenchGroup(); alone.Runs.Add(r); groups.Add(alone);
                continue;
            }
            BenchGroup group;
            if (!open.TryGetValue(same,out group)) {
                open[same] = group = new BenchGroup { Kind = r.Series == null ? BenchGroup.Sort.Same : r.Sweep != null ? BenchGroup.Sort.Sweep : r.Configs ? BenchGroup.Sort.Configs : BenchGroup.Sort.Series };
                groups.Add(group);
            }
            group.Runs.Add(r);
        }
        foreach (var g in groups.Where(g => g.Kind != BenchGroup.Sort.Same)) g.Runs.Sort((a,b) => a.Round.CompareTo(b.Round));
        return groups;
    }
    internal static BenchGroup Around(IEnumerable<BenchRecord> runs,BenchRecord run) {
        return Of(runs).FirstOrDefault(g => g.Kind != BenchGroup.Sort.Single && g.Runs.Any(r => String.Equals(r.Folder,run.Folder,StringComparison.OrdinalIgnoreCase)));
    }
}
}
