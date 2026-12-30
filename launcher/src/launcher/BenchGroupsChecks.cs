// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class BenchGroupsChecks {
    static BenchRecord One(string folder,DateTime at,double? fps,Action<BenchRecord> change = null) {
        var r = new BenchRecord { Folder = folder, At = at, Status = fps.HasValue ? "complete" : "failed", Fps = fps, Low1 = fps * 0.7, Launcher = "1.3.0",
            Settings = new Dictionary<string,object> { {"launcher","1.3.0"}, {"console","series-x"}, {"upscaler","dlss"}, {"upscaler_mode","quality"}, {"frame_generation","off"}, {"route","virage-reference"},
                {"engine","4f0c1d7a92be"}, {"scaling_mode",null}, {"middle_image","auto"}, {"dlss_rr",false}, {"fsr_rr",false}, {"dlss_preset","default"}, {"texture_budget","game"} } };
        if (change != null) change(r);
        return r;
    }
    internal static void Groups(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("benchGroups: " + what); };
        var noon = new DateTime(2026,12,21,12,0,0,DateTimeKind.Local).ToUniversalTime();
        var runs = new List<BenchRecord> {
            One("a",noon,50.6), One("b",noon.AddMinutes(4),39.9), One("c",noon.AddMinutes(8),52.9),
            One("failed",noon.AddMinutes(5),null), One("other",noon.AddMinutes(6),61,r => r.Settings["upscaler_mode"] = "performance"),
            One("before",noon.AddDays(-1),51), One("version",noon.AddMinutes(9),51,r => r.Settings["launcher"] = "1.2.9"),
            One("lap",noon.AddMinutes(10),51,r => r.Warm = true), One("scale",noon.AddMinutes(11),51,r => r.Settings["render_scale"] = "0.6"),
            One("neural",noon.AddMinutes(12),51,r => r.Settings["neural_rendering"] = "on") };
        for (int k = 1; k <= 3; k++) { int n = k; runs.Add(One("series" + k,noon.AddMinutes(20 + k),60 + k * 0.1,r => { r.Series = "s"; r.Round = n; r.Rounds = 3; })); }
        for (int k = 1; k <= 2; k++) { int n = k; runs.Add(One("config" + k,noon.AddMinutes(30 + k),40 + k * 10,r => { r.Series = "c"; r.Configs = true; r.Round = n; r.Rounds = 2; })); }
        var groups = BenchGroups.Of(runs);
        need(groups[0].Kind == BenchGroup.Sort.Configs && groups[1].Kind == BenchGroup.Sort.Series && groups[0].Runs.Select(r => r.Round).SequenceEqual(new[]{ 1, 2 })
            && groups[1].Runs.Select(r => r.Round).SequenceEqual(new[]{ 1, 2, 3 }),"a series and compared settings keep their own rows, in order");
        var same = groups.Where(g => g.Kind == BenchGroup.Sort.Same).ToList();
        need(same.Count == 1 && same[0].Runs.Select(r => r.Folder).SequenceEqual(new[]{ "c", "b", "a" }),"same settings, same day, same version: one group, newest first");
        need(Math.Round(same[0].Mean(r => r.Fps).Value,1) == 47.8 && Math.Round(same[0].Spread(r => r.Fps).Value,1) == 6.9 && same[0].Steady == false,"47.8 ± 6.9, not steady");
        need(groups[1].Steady == true && groups.Count(g => g.Kind == BenchGroup.Sort.Single) == 7,"0.1 of spread is steady; the others stay alone");
        need(groups.SelectMany(g => g.Runs).Count() == runs.Count && groups.Where(g => g.Kind != BenchGroup.Sort.Single).All(g => g.Runs.Count > 1),"every run once");
        need(BenchGroups.Around(runs,runs[1]) != null && BenchGroups.Around(runs,runs[1]).Runs.Count == 3 && BenchGroups.Around(runs,runs[5]) == null,"the group of a run");
        Action<BenchRecord> full = r => { r.Settings["render_size"] = "1707x960"; r.Settings["stream_budget"] = 4000; r.Settings["card_budget"] = 0; r.Settings["pipeline_workers"] = 0; };
        var known = One("m1",noon,50,full); var unknown = One("m2",noon.AddMinutes(4),50); var larger = One("m3",noon.AddMinutes(8),50,r => { full(r); r.Settings["stream_budget"] = 6000; });
        need(BenchGroups.Of(new[]{ known, unknown }).Count == 1 && BenchHistory.Differences(unknown,known).Count == 0,"memory an older run does not tell: still the same settings");
        need(BenchGroups.Of(new[]{ known, larger }).Count == 2 && BenchHistory.Differences(known,larger).SequenceEqual(new[]{ "stream_budget" }),"another streaming memory: named");
        foreach (string key in new[]{ "engine", "scaling_mode", "middle_image", "dlss_rr", "fsr_rr", "dlss_preset", "texture_budget", "render_size", "stream_budget", "card_budget", "pipeline_workers" }) {
            BenchRecord first = One("n1",noon,50,full), other = One("n2",noon.AddMinutes(9),50,r => { full(r); r.Settings[key] = key.EndsWith("_rr",StringComparison.Ordinal) ? (object)true : "other"; });
            need(BenchGroups.Of(new[]{ first, other }).Count == 2 && BenchHistory.Comparable(new List<BenchRecord> { first },other).Count == 0 && BenchHistory.AllDifferences(first,other).SequenceEqual(new[]{ key }),
                "another " + key + ": not the same settings: " + String.Join(" ",BenchHistory.AllDifferences(first,other)));
        }
        foreach (string key in new[]{ "scaling_mode", "middle_image", "dlss_rr", "fsr_rr", "dlss_preset", "texture_budget" }) {
            BenchRecord old = One("o1",noon,50,r => r.Settings.Remove(key)), older = One("o2",noon.AddMinutes(-9),50,r => r.Settings.Remove(key)), now = One("o3",noon.AddMinutes(9),50);
            need(old.Fingerprint == null && BenchGroups.Of(new[]{ now, old, older }).Count == 3 && BenchHistory.Comparable(new List<BenchRecord> { older, old },now).Count == 0,"runs that do not tell " + key + ": never the same");
            need(!BenchHistory.Told(old,now) && !BenchHistory.Told(old,older) && BenchHistory.Told(now) && BenchHistory.AllDifferences(old,now).Count == 0,"unknown, not different: " + key);
        }
        need(BenchHistory.Comparable(new List<BenchRecord> { One("s1",noon,50) },One("s2",noon.AddMinutes(9),50,r => r.Settings["render_size"] = "1707x960")).Count == 1,"a size one of them does not tell");
        Action<BenchRecord> sized = r => r.Settings["render_size"] = "1707x960", smaller = r => r.Settings["render_size"] = "1280x720";
        var half = BenchGroups.Of(new[]{ One("h1",noon,50,sized), One("h2",noon.AddMinutes(4),50), One("h3",noon.AddMinutes(8),50,sized) });
        need(half.Count == 1 && half[0].Runs.Count == 3,"a run that does not tell its size stays with the others: " + half.Count);
        half = BenchGroups.Of(new[]{ One("h1",noon,50,sized), One("h2",noon.AddMinutes(4),50), One("h3",noon.AddMinutes(8),50,sized), One("h4",noon.AddMinutes(12),50,smaller) });
        need(half.Count == 3 && half.Count(g => g.Runs.Count == 2) == 1,"two sizes told: the one without stays alone: " + half.Count);
        var laps = BenchGroups.Of(new[]{ One("l1",noon,50,r => r.Warm = true), One("l2",noon.AddMinutes(9),51.2,r => r.Warm = true) });
        need(laps.Count == 1 && laps[0].Steady == false,"with a lap first, 1.7 % is too much");
        need(BenchGroups.Of(new BenchRecord[0]).Count == 0 && new BenchGroup { Runs = { One("x",noon,50) } }.Steady == null,"one run: no spread");

        string home = Path.Combine(root,"groups"), sweep = Path.Combine(home,"20261221-140000-sweep"), matrix = Path.Combine(home,"20261221-150000-sweep");
        Func<double,string> result = fps => "{\"format\":\"coroq-virage-results\",\"version\":2,\"status\":\"complete\",\"started_utc\":\"2026-12-21T14:00:0" + ((int)fps % 10) + "Z\",\"summary\":{\"fps_mean\":"
            + fps.ToString(CultureInfo.InvariantCulture) + ",\"samples\":900,\"low_1pct_fps\":30},\"settings\":{\"launcher\":\"1.3.0\",\"reflex\":\"on\",\"scaling_mode\":null,\"middle_image\":\"off\",\"dlss_rr\":false,\"fsr_rr\":false,\"dlss_preset\":\"default\",\"texture_budget\":\"game\"}}";
        foreach (int k in new[]{ 1, 2, 10, 12 }) { string step = Directory.CreateDirectory(Path.Combine(sweep,"step-" + k)).FullName; File.WriteAllText(Path.Combine(step,"results.json"),result(40 + k % 9)); }
        Directory.CreateDirectory(Path.Combine(sweep,"step-x"));
        File.WriteAllText(Path.Combine(sweep,CliBench.SweepFile),"{\"format\":\"" + CliBench.SweepFormat + "\",\"version\":1,\"setting\":\"reflex\",\"result\":{\"status\":\"done\"}}");
        File.WriteAllText(Path.Combine(Directory.CreateDirectory(Path.Combine(matrix,"step-1")).FullName,"results.json"),result(50));
        File.WriteAllText(Path.Combine(matrix,CliResults.MatrixFile),"{\"format\":\"coroq-cli-matrix\",\"version\":1}");
        var tried = BenchGroups.Of(BenchHistory.Load(home));
        var swept = tried.Single(g => g.First.Sweep == "reflex");
        need(tried.Count == 2 && tried.All(g => g.Kind == BenchGroup.Sort.Sweep) && swept.Runs.Select(r => r.Round).SequenceEqual(new[]{ 1, 2, 10, 12 }) && swept.Runs.All(r => r.Rounds == 4),
            "the command line's sweep and matrix: their runs listed, in order");
        string factors = Path.Combine(root,"factors");
        foreach (int k in new[]{ 2, 3 }) File.WriteAllText(Path.Combine(Directory.CreateDirectory(Path.Combine(factors,"20261221-14000" + k)).FullName,"results.json"),
            result(50 + k).Replace("\"reflex\":\"on\"","\"frame_generation\":\"3x\",\"frame_multiplier\":" + k));
        var made = BenchGroups.Of(BenchHistory.Load(factors));
        need(made.Count == 1 && made[0].Kind == BenchGroup.Sort.Same && made[0].Runs.All(r => r.Setting("frame_multiplier") == "3"),"×3 is ×3, whatever the panel's own multiplier says");
        need(tried.Single(g => g.First.Sweep == "").Runs.Count == 1 && BlindVotes.Id(swept.First.Folder) == "20261221-140000-sweep/step-1","a matrix names no setting; a step has a name of its own");
        Console.WriteLine("benchGroups: identical settings of one day and version together, mean and spread, steady or not; series, compared settings and sweeps apart");
    }

    internal static void Votes(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("blindVotes: " + what); };
        string runs = Path.Combine(root,"votes");
        var at = new DateTime(2026,12,21,19,0,0,DateTimeKind.Utc);
        BenchRecord a = One(Path.Combine(runs,"20261221-180000"),at,40), b = One(Path.Combine(runs,"20261221-190000","run-2"),at,50), c = One(Path.Combine(runs,"20261221-200000"),at,60);
        foreach (var r in new[]{ a, b, c }) Directory.CreateDirectory(r.Folder);
        need(BlindVotes.Id(a.Folder) == "20261221-180000" && BlindVotes.Id(b.Folder) == "20261221-190000/run-2" && BlindVotes.Id(null) == null,"a run's name: " + BlindVotes.Id(b.Folder));
        var place = new BenchCaptures.Pair { Zone = 2, Point = 3, A = new BenchCaptures.Shot { Zone = 2, Point = 3, Hour = 22 }, B = new BenchCaptures.Shot { Zone = 2, Point = 3, Hour = 22 } };
        Func<BenchRecord,BenchRecord,bool,BlindChoice.Round> round = (x,y,left) => new BlindChoice.Round { Place = place, A = x, B = y, AOnLeft = left };
        BlindVotes.Keep(round(a,b,true),BlindChoice.Vote.Left,at);
        BlindVotes.Keep(round(a,b,false),BlindChoice.Vote.Left,at);
        BlindVotes.Keep(round(b,a,false),BlindChoice.Vote.Left,at);
        BlindVotes.Keep(round(a,b,true),BlindChoice.Vote.None,at);
        BlindVotes.Keep(round(a,c,true),BlindChoice.Vote.Right,at);
        var ab = BlindVotes.Between(a,b); var ba = BlindVotes.Between(b,a); var ac = BlindVotes.Between(a,c);
        need(ab.A == 2 && ab.B == 1 && ab.None == 1 && ab.All == 4,"kept with the first run: " + ab.A + " " + ab.B + " " + ab.None);
        need(ba.A == 1 && ba.B == 2 && ba.None == 1,"the same from the other side");
        need(ac.A == 0 && ac.B == 1 && BlindVotes.Between(b,c).All == 0,"each pair its own");
        File.Delete(Path.Combine(a.Folder,BlindVotes.FileName));
        ab = BlindVotes.Between(a,b);
        need(ab.A == 2 && ab.B == 1 && ab.None == 1,"one of the two files is enough");
        var first = BlindVotes.Read(b.Folder)[0];
        need(first.Zone == 2 && first.Point == 3 && first.Hour == 22 && first.At == at && first.With == "20261221-180000" && first.Theirs,"where and when");
        File.WriteAllText(Path.Combine(c.Folder,BlindVotes.FileName),"{ broken");
        need(BlindVotes.Read(c.Folder).Count == 0 && BlindVotes.Read(Path.Combine(runs,"none")).Count == 0,"a damaged file, no file");
        File.WriteAllText(Path.Combine(c.Folder,BlindVotes.FileName),"{\"format\":\"" + BlindVotes.Format + "\",\"votes\":[3,{\"with\":\"x\",\"chosen\":\"maybe\"},{\"chosen\":\"this\"},{\"with\":\"x\",\"chosen\":\"none\",\"zone\":\"y\"}]}");
        need(BlindVotes.Read(c.Folder).Count == 1 && BlindVotes.Read(c.Folder)[0].Zone == 0,"only what reads as a vote");
        for (int i = 0; i < BlindVotes.Most + 5; i++) BlindVotes.Keep(round(a,c,true),BlindChoice.Vote.Left,at.AddMinutes(i));
        var many = BlindVotes.Read(a.Folder);
        need(many.Count == BlindVotes.Most && many[many.Count - 1].At == at.AddMinutes(BlindVotes.Most + 4),"the last " + BlindVotes.Most + " kept");
        Console.WriteLine("blindVotes: kept with both runs, read from either side, damaged files ignored, the last " + BlindVotes.Most);
    }
}
}
