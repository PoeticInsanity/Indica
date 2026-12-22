// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Windows.Controls;
using System.Windows.Threading;

namespace Coroq {
internal sealed class ConfigsRun {
    internal BenchConfigs.Session Session;
    internal int At;
    internal GameEntry Game;
    internal bool Pure;
}

internal sealed partial class Shell {
    ConfigsRun configsRun;
    List<BenchConfig> configsDraft;
    bool configsAllZones;

    sealed class ConfigOption {
        internal string Label, Lock;
        internal Action<BenchConfig> Set;
        internal Func<BenchConfig,bool> Is;
    }

    List<ConfigOption> UpscalerOptions(bool dlss,bool fsr,int[] output) {
        var list = new List<ConfigOption>();
        string dlaaHeld = GraphicsSettings.DlaaOffered(output[0],output[1]) ? null : DlaaHeld(output);
        string[] modes = { "quality", "balanced", "performance", "ultra_performance" };
        foreach (var name in new[]{ "dlss", "fsr" }) {
            string up = name;
            string locked = up == "dlss" ? (dlss ? null : T("upscalerMenuNoDlss")) : (fsr ? null : T("fgFsrSoon"));
            foreach (var m in modes) {
                string mode = m;
                list.Add(new ConfigOption { Label = up.ToUpperInvariant() + " " + DlssName(mode), Lock = locked,
                    Set = c => { c.Upscaler = up; c.Mode = mode; c.Scale = null; }, Is = c => c.Upscaler == up && c.Mode == mode });
            }
            if (up == "dlss")
                list.Add(new ConfigOption { Label = "DLSS DLAA", Lock = locked ?? dlaaHeld,
                    Set = c => { c.Upscaler = "dlss"; c.Mode = "dlaa"; c.Scale = null; }, Is = c => c.Upscaler == "dlss" && c.Mode == "dlaa" });
        }
        list.Add(new ConfigOption { Label = T("benchCfgNoUpscaler"), Set = c => { c.Upscaler = "off"; }, Is = c => c.Upscaler != "dlss" && c.Upscaler != "fsr" });
        return list;
    }
    List<ConfigOption> FgOptions(FrameGen offer) {
        var list = new List<ConfigOption> { new ConfigOption { Label = T("off"), Set = c => { c.FrameGeneration = "off"; c.Generator = null; }, Is = c => c.FrameGeneration == "off" } };
        foreach (var pair in new[]{ new[]{"dlss","2x"}, new[]{"dlss","3x"}, new[]{"dlss","4x"}, new[]{"fsr","2x"} }) {
            string gen = pair[0], choice = pair[1];
            string key = offer != null ? offer.Locked(choice,gen) : null;
            bool experimental = offer != null ? offer.ExperimentalOn(choice,gen) : FrameGen.Experimental(choice);
            list.Add(new ConfigOption { Label = BenchFgWords(choice,null,gen) + (experimental ? " (" + T("fgExperimental") + ")" : ""),
                Lock = key != null ? T(key) : null,
                Set = c => { c.FrameGeneration = choice; c.Generator = gen; }, Is = c => c.FrameGeneration == choice && (c.Generator ?? "dlss") == gen });
        }
        return list;
    }
    List<ConfigOption> RayTracingOptions(BenchConfig reference) {
        var gpu = hardware == null ? null : hardware.Preferred;
        bool dxr = demo || gpu == null || gpu.Dxr11;
        string on = reference.RayTracing != null && reference.RayTracing != "off" ? reference.RayTracing : "dxr";
        return new List<ConfigOption> {
            new ConfigOption { Label = T("on"), Lock = dxr ? null : T("rtNoDxr"), Set = c => { c.RayTracing = on; }, Is = c => c.RayTracing != "off" },
            new ConfigOption { Label = T("off"), Set = c => { c.RayTracing = "off"; }, Is = c => c.RayTracing == "off" } };
    }
    List<ConfigOption> OutputOptions(string screen,string console,int[] unchosen) {
        return BenchConfigs.Sizes(screen).Select(s => { string size = s; return new ConfigOption { Label = SizeWords(size,screen,unchosen),
            Lock = OutputShapes.Untested(console,size) == null ? null : GameMenu.Format(M("resolution.untested"),ConsoleName(OutputShapes.Untested(console,size))),
            Set = c => { c.Resolution = size; }, Is = c => c.Resolution == size }; }).ToList();
    }

    void StartConfigs(GameEntry g,List<BenchConfig> configs,int[] zones) {
        if (demo) { OpenPerformance(g,"settings",DemoConfigs().Folder); return; }
        if (working || configs.Count < BenchConfigs.Least) return;
        try {
            string folder = Path.Combine(Benchmark.Runs(home),DateTime.UtcNow.ToString("yyyyMMdd-HHmmss",CultureInfo.InvariantCulture));
            Directory.CreateDirectory(folder);
            RevalidateConfigs(configs,ConfigsOffer(g));
            var s = new BenchConfigs.Session { Folder = folder, Zones = zones, Started = DateTime.UtcNow };
            for (int i = 0; i < configs.Count && i < BenchConfigs.Most; i++) s.Configs.Add(configs[i].Copy(i == 0));
            BenchConfigs.Save(s);
            KeepRunNote(folder,runNoteDraft);
            configsRun = new ConfigsRun { Session = s, Game = g, Pure = prefs.benchPure };
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Benchmark comparison of settings: " + Product.Shown(folder) + ", " + s.Configs.Count + " configurations, zones "
                + String.Join(",",zones.Select(z => z.ToString(CultureInfo.InvariantCulture))) + ": " + String.Join(" | ",s.Configs.Select(c => c.Key)));
        } catch (Exception e) {
            if (!Diagnostics.Unavailable(e)) throw;
            Toast(T("benchFailedTitle"),locale.Error(e),"error");
            configsRun = null;
            return;
        }
        ShowRunning(g);
        NextConfig();
    }
    FrameGen ConfigsOffer(GameEntry g) {
        var mine = demo ? (demoGraphics ?? GraphicsSettings.Defaults()) : GraphicsSettings.LoadFile(GraphicsSettings.PathIn(TitleHome(g)));
        return Offered(demo || Engine.HasFsr(Engine.Folder),mine);
    }
    void RevalidateConfigs(List<BenchConfig> configs,FrameGen offer) {
        if (offer == null) return;
        var changed = BenchConfigs.Revalidate(configs,(choice,generator) => offer.Locked(choice,generator));
        if (changed.Count == 0) return;
        var words = changed.Select(c => T("benchCfgFgLoweredOne",c.Key + 1,MadeWords(c.Value),MadeWords(configs[c.Key]))).ToList();
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Benchmark comparison: frame generation lowered, " + String.Join(" | ",words));
        Toast(T("benchCfgFgLowered"),String.Join("\n",words),"info");
    }
    void NextConfig() {
        var run = configsRun;
        if (run == null) return;
        var s = run.Session;
        if (run.At >= s.Configs.Count) { EndConfigs(null); return; }
        int k = run.At + 1;
        string folder = BenchConfigs.ConfigFolder(s.Folder,k), graphics;
        try { graphics = BenchConfigs.WriteGraphics(GraphicsSettings.PathIn(TitleHome(run.Game)),folder,s.Configs[k - 1]); }
        catch (Exception e) {
            if (!(e is Problem || Diagnostics.Unavailable(e))) throw;
            Toast(T("benchFailedTitle"),locale.Error(e),"error");
            EndConfigs("stopped");
            return;
        }
        var bench = PrepareBench(run.Game,run.Pure,false,1,folder,BenchConfigs.Plan(s.Zones),graphics,k,s.Configs.Count);
        if (bench == null) { EndConfigs("stopped"); return; }
        bench.Configs = run; bench.Config = k;
        run.At = k; s.Begun = k;
        try { BenchConfigs.Save(s); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Benchmark comparison: configuration " + k + "/" + s.Configs.Count + " (" + s.Configs[k - 1].Key + ") in a game of its own");
        Launch(run.Game,true,bench);
    }
    void ConfigDone(GameEntry g,BenchRun bench,Benchmark.Result result) {
        var run = bench.Configs;
        BenchConfigs.KeepEngineFiles(bench.Folder,TitleHome(g));
        try { string log = Path.Combine(home,"session.log"); if (File.Exists(log)) File.Copy(log,Path.Combine(bench.Folder,"session.log"),true); }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        if (run != configsRun) return;
        bool crashed = !bench.Stopped && ExitStatus != 0 && !stoppedByPlayer;
        bool measured = result != null && result.Overall != null && (result.Status == "complete" || !crashed);
        string why = stoppedByPlayer ? "cancelled" : measured ? null : crashed ? "crashed" : "stopped";
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Benchmark comparison: configuration " + bench.Config + " " + (result != null ? result.Status : "without results") + (why != null ? ", comparison ended (" + why + ")" : ""));
        if (why != null || run.At >= run.Session.Configs.Count) { EndConfigs(why); return; }
        var timer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(3) };
        timer.Tick += delegate {
            if (configsRun != run) { timer.Stop(); return; }
            if (working || playing) return;
            timer.Stop();
            Guard(NextConfig);
        };
        timer.Start();
    }
    void EndConfigs(string why,bool show = true) {
        var run = configsRun; configsRun = null;
        if (run == null) return;
        run.Session.Ended = why;
        try { BenchConfigs.Save(run.Session); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        if (show) ShowRun(run.Game,"settings",run.Session.Folder);
    }
    void LeaveConfigs(BenchRun next) {
        if (configsRun == null || next != null && next.Configs == configsRun) return;
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Benchmark comparison: ended after configuration " + configsRun.At + ", another game starts");
        EndConfigs("cancelled",false);
    }

    void ApplyConfig(GameEntry g,BenchConfig c,Button button,string label) {
        if (demo) return;
        try {
            string where = TitleHome(g);
            var mine = GraphicsSettings.Ensure(where,prefs.language);
            c.Copy().ApplyTo(mine);
            try { mine.Save(where,"launcher"); } finally { SharedWritten(); }
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Benchmark comparison: configuration applied to the player's settings (" + c.Key + ")");
            button.IsEnabled = false;
            Say(T("benchCfgApplied") + ": " + label);
        } catch (Exception e) {
            if (!(e is Problem || Diagnostics.Unavailable(e))) throw;
            Toast(T("graphicsNotSaved"),locale.Error(e),"error");
        }
    }

    static BenchConfigs.Session DemoConfigs() {
        var s = new BenchConfigs.Session { Folder = DemoFolder(DemoAt(4,20,30)), Started = DemoAt(4,20,30), Begun = 3 };
        s.Configs.Add(new BenchConfig { Current = true, Upscaler = "dlss", Mode = "quality", RayTracing = "dxr" });
        s.Configs.Add(new BenchConfig { Upscaler = "dlss", Mode = "performance", RayTracing = "dxr" });
        s.Configs.Add(new BenchConfig { Upscaler = "dlss", Mode = "quality", FrameGeneration = "2x", Generator = "dlss", RayTracing = "dxr" });
        return s;
    }
    static List<Benchmark.Result> DemoConfigsResults() {
        return new List<Benchmark.Result> { DemoResult(62.4,null), DemoResult(70.8,null), DemoResult(59.1,116.9) };
    }
}
}
