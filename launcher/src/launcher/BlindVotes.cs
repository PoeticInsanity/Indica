// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class BlindVotes {
    internal const string FileName = "bench-votes.json", Format = "coroq-bench-votes";
    internal const int Most = 200;
    const string This = "this", Other = "other", None = "none";

    internal sealed class Vote {
        internal string With, Chosen;
        internal int Zone, Point, Hour;
        internal DateTime At;
        internal bool Mine { get { return Chosen == This; } }
        internal bool Theirs { get { return Chosen == Other; } }
    }
    internal sealed class Tally {
        internal int A, B, None;
        internal int All { get { return A + B + None; } }
    }

    internal static string Id(string folder) {
        if (String.IsNullOrEmpty(folder)) return null;
        string whole = folder.TrimEnd('\\','/'), name = Path.GetFileName(whole);
        return AgentStore.IsStep(name) ? Path.GetFileName(Path.GetDirectoryName(whole)) + "/" + name : name;
    }
    static int Whole(object v) { return v is int && (int)v >= 0 ? (int)v : 0; }

    internal static List<Vote> Read(string folder) {
        var votes = new List<Vote>();
        if (String.IsNullOrEmpty(folder)) return votes;
        var doc = Benchmark.ReadJson(Path.Combine(folder,FileName));
        var list = doc == null || !object.Equals(doc.Get("format"),Format) ? null : doc.Get("votes") as ArrayList;
        if (list == null) return votes;
        foreach (var item in list) {
            var d = item as Dictionary<string,object>;
            string with = d.Get("with") as string, chosen = d.Get("chosen") as string;
            if (String.IsNullOrEmpty(with) || (chosen != This && chosen != Other && chosen != None)) continue;
            DateTime at;
            DateTime.TryParse(d.Get("at_utc") as string,CultureInfo.InvariantCulture,DateTimeStyles.AdjustToUniversal | DateTimeStyles.AssumeUniversal,out at);
            votes.Add(new Vote { With = with, Chosen = chosen, Zone = Whole(d.Get("zone")), Point = Whole(d.Get("point")), Hour = Whole(d.Get("hour")), At = at });
        }
        return votes;
    }
    static void Add(string folder,Vote vote) {
        var votes = Read(folder);
        votes.Add(vote);
        Files.WriteAtomic(Path.Combine(folder,FileName),Files.Json.Serialize(new Dictionary<string,object> { {"format",Format}, {"version",1},
            {"votes",votes.Skip(Math.Max(0,votes.Count - Most)).Select(v => (object)new Dictionary<string,object> { {"with",v.With}, {"zone",v.Zone}, {"point",v.Point}, {"hour",v.Hour},
                {"chosen",v.Chosen}, {"at_utc",v.At.ToString("o",CultureInfo.InvariantCulture)} }).ToList()} }));
    }

    internal static void Keep(BlindChoice.Round round,BlindChoice.Vote vote,DateTime now) {
        var chosen = round.Chosen(vote);
        Action<BenchRecord,BenchRecord> keep = (run,other) => Add(run.Folder,new Vote { With = Id(other.Folder), Zone = round.Place.Zone, Point = round.Place.Point,
            Hour = round.Place.A.Hour, At = now.ToUniversalTime(), Chosen = chosen == null ? None : chosen == run ? This : Other });
        keep(round.A,round.B);
        keep(round.B,round.A);
    }
    internal static Tally Between(BenchRecord a,BenchRecord b) {
        var tally = new Tally();
        if (a == null || b == null || a.Folder == null || b.Folder == null) return tally;
        string idA = Id(a.Folder), idB = Id(b.Folder);
        var fromA = Read(a.Folder).Where(v => v.With == idB).ToList();
        var fromB = Read(b.Folder).Where(v => v.With == idA).ToList();
        bool first = fromA.Count >= fromB.Count;
        foreach (var v in first ? fromA : fromB) {
            if (v.Mine == v.Theirs) tally.None++;
            else if (v.Mine == first) tally.A++;
            else tally.B++;
        }
        return tally;
    }
}
}
