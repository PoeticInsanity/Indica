// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    void BenchPrepDetailChecks(string root,GameEntry g,Action<bool,string> need) {
        string feature = Environment.GetEnvironmentVariable(BenchPrepDetail.Variable);
        string recovery = Environment.GetEnvironmentVariable(WarmRetry.Switch);
        try {
            Environment.SetEnvironmentVariable(BenchPrepDetail.Variable,null);
            need(BenchPrepDetail.Enabled,"preparation detail by default");
            Environment.SetEnvironmentVariable(BenchPrepDetail.Variable,"1");
            Environment.SetEnvironmentVariable(WarmRetry.Switch,"1");
            g.worldAt = 0;
            var small = PrepReceipt(63,7,56,0);
            Precompile.Record(g,small);
            need(g.shaders == "ready" && g.pipelines == 63 && g.prepared == 7 && g.waiting == 56
                && g.prepMissing == 56 && g.prepFailed == 0 && !g.PartlyPrepared && !PrepIncomplete(g),"deferred Essential");
            need(Precompile.AlreadyPrepared(g,0) && !Precompile.AlreadyPrepared(g,1),"no retry for the 56 that wait");
            Precompile.RecordAlreadyPrepared(g,new ScopeCount { Total = 63 },0);
            need(g.prepared == 7 && g.prepMissing == 56 && g.waiting == 56,"unchanged Essential receipt");
            int started = 0;
            WhenPrepared(g,delegate { started++; });
            need(started == 1 && TopLayer == null,"what waits for the world holds no run");
            g.worldAt = g.prepAt + 1;
            need(g.WorldSincePrep && Precompile.AlreadyPrepared(g,0) && !Precompile.AlreadyPrepared(g,1),"world reached");
            g.worldAt = 0;
            Environment.SetEnvironmentVariable(WarmRetry.Switch,"0");
            need(g.PartlyPrepared && PrepIncomplete(g) && !PrepHoldsBench(g),"legacy recovery");
            Environment.SetEnvironmentVariable(WarmRetry.Switch,"1");

            var large = PrepReceipt(95621,62302,33319,0);
            var entry = new GameEntry();
            Precompile.Record(entry,large);
            need(Precompile.Whole(large) && large.Done == 95621 && large.SummaryFailed == 33319 && large.Failed == 0
                && entry.prepared == 62302 && entry.waiting == 33319 && entry.prepFailed == 0 && !PrepIncomplete(entry),"processed and made");
            need(Precompile.ProgressFooter(0,large) == "exit code 0, processed 95621 of 95621, failed 0","progress footer");
            Precompile.Record(entry,PrepReceipt(1000,850,100,50));
            need(entry.waiting == 0 && entry.prepared == 850 && entry.PartlyPrepared && PrepIncomplete(entry),"partial with mixed causes");
            Precompile.Record(entry,PrepReceipt(63,7,55,1));
            need(entry.waiting == 56 && entry.prepared == 7 && entry.PartlyPrepared,"retry count includes a failure");

            g.fullWanted = true; g.fullLeft = 1000; g.fullChecked = true;
            warmGame = g; warmFull = true;
            need(PrepIncomplete(g,warmGame) && CompleteDue(g),"Complete running");
            WhenPrepared(g,delegate { started++; });
            need(started == 1 && TopLayer != null,"Complete asks before a run");
            CloseTop();
            CheckPrepSeries(Path.Combine(root,"bench-prep-detail"),g,need);
            Environment.SetEnvironmentVariable(BenchPrepDetail.Variable,"0");
            need(Precompile.ProgressFooter(0,large) == "exit code 0, prepared 95621 of 95621, failed 0","original footer");
        } finally {
            Environment.SetEnvironmentVariable(BenchPrepDetail.Variable,feature);
            Environment.SetEnvironmentVariable(WarmRetry.Switch,recovery);
            warmGame = null; warmFull = false; overlay.Children.Clear();
        }
    }

    static WarmupProgress PrepReceipt(int total,int made,int missing,int failed) {
        string summary = "precompile: summary: " + total + " jobs, " + made + " made, " + (missing + failed)
            + " failed (shader container missing from created-shaders.bin: " + missing + "; host refused the pipeline: " + failed + ")";
        var report = new PrecompileReport();
        report.Add(summary);
        var last = Precompile.Parse("precompile " + total + " " + total + " " + failed);
        last.Waiting = Precompile.WaitingOnly(summary) ?? 0;
        report.Into(last);
        return Precompile.Outcome(0,null,last);
    }

    void CheckPrepSeries(string folder,GameEntry g,Action<bool,string> need) {
        Directory.CreateDirectory(folder);
        var route = Benchmark.Builtin;
        var plan = Benchmark.WindowPlan(false,3,route,1);
        Benchmark.SavePlan(folder,plan,route:route);
        KeepPrepMark(g,folder);
        WriteBenchSettings(g,folder,false,false,plan:plan,route:route,selectedZone:1);
        var settings = Benchmark.ReadJson(Path.Combine(folder,Benchmark.SettingsFile));
        need((string)settings["shaders"] == "ready" && (int)settings["pipelines_total"] == 63
            && (int)settings["pipelines_prepared"] == 7 && (int)settings["pipelines_waiting"] == 56,"raw settings");

        BenchChecks.MeasurePlan(folder,plan,route);
        var series = Benchmark.SaveSeries(folder);
        var record = BenchHistory.Read(Benchmark.RoundFolder(folder,2));
        need(series != null && series.Done.Count == 3 && record != null && record.PrepIncomplete,"series uses its session receipt");
        var inputs = new[]{ Benchmark.SettingsFile, Benchmark.PlanFile, BenchPrepMark.FileName, "scenario.jsonl", "presents.csv", "results.json" }
            .Select(name => Path.Combine(folder,name)).Concat(series.Runs.Select(r => Path.Combine(Benchmark.RoundFolder(folder,r.Round),"results.json")))
            .ToDictionary(path => path,path => File.ReadAllText(path));
        warmGame = null; warmFull = false; g.fullLeft = 0;
        Precompile.Record(g,PrepReceipt(63,63,0,0));
        need(!PrepIncomplete(g) && g.waiting == 0 && BenchHistory.Read(Benchmark.RoundFolder(folder,2)).PrepIncomplete,"later preparation leaves the run unchanged");
        var again = Benchmark.SaveSeries(folder);
        need(again != null && inputs.All(pair => File.ReadAllText(pair.Key) == pair.Value),"stable inputs");
        Console.WriteLine("benchPrepDetail: mixed causes, Complete, series and rollback OK");
    }
}
}
