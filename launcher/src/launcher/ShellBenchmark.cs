// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Threading;

namespace Coroq {
internal sealed partial class Shell {
    sealed class BenchRun {
        internal string Folder, Game;
        internal bool Stopped, Pure, Warm;
        internal DateTime Started, EventAt, FramesAt;
        internal DispatcherTimer Watch;
        internal int Zone, Pass, Events = -1;
        internal string Phase;
        internal List<BenchPass> Plan;
        internal BenchRoute Route = Benchmark.Builtin;
        internal int Rounds = 1;
        internal BenchProbe Probe;
        internal long FramesBytes = -1;
        internal DateTime? FinishedAt;
        internal Benchmark.Ending Ending;
        internal Benchmark.Timing Timing;
        internal long StartNs;
        internal string WaitingFor;
        internal DateTime? TitleAt;
        internal JournalSession Journal;
        internal bool HookSeen;
        internal string HookFailure, HookDetail;
        internal ConfigsRun Configs;
        internal int Config;
        internal string Graphics, Overlay;
        internal string Standard, Console;
        internal GpuClocks Clocks;
        internal BenchProgress Progress;
        internal BenchFrames Frames;
        internal double? Flow;
        internal bool Reading;
        internal double? Rate;
        internal int Slow;
        internal long Made;
    }
    BenchRun bench;
    Process sessionChild;
    Process quitAsked;
    string runNoteDraft;
    bool BenchWarm { get { return prefs.benchWarm == "on"; } }
    int BenchRunCount { get { return Benchmark.RunChoices.Where(n => n <= Math.Max(1,prefs.benchRuns)).Max(); } }

    internal static bool PrepHoldsBench(GameEntry g) { return g.shaders == "needed" || g.shaders == "never"; }
    void RunBenchmark(GameEntry g,int zone = 0,BenchRoute selectedRoute = null) {
        if (demo) { DemoRun(g); return; }
        string standard = BenchStandard.Valid(prefs.benchStandard) ? prefs.benchStandard : null;
        string folder = null, graphics = null;
        if (standard != null) {
            folder = Path.Combine(Benchmark.Runs(home),MeasuredSession.FolderName());
            var hw = CurrentHardware() ?? Hardware.Cached(home);
            try { graphics = BenchStandard.WriteGraphics(GraphicsSettings.PathIn(TitleHome(g)),folder,standard,hw != null ? hw.Preferred : null,Engine.HasFsr(Engine.Folder)); }
            catch (Exception e) {
                if (!(e is Problem || Diagnostics.Unavailable(e))) throw;
                Toast(T("benchFailedTitle"),locale.Error(e),"error");
                return;
            }
        }
        var run = PrepareBench(g,prefs.benchPure,BenchWarm,BenchRunCount,folder,null,graphics,0,0,standard,zone,selectedRoute);
        if (run == null) return;
        KeepRunNote(run.Folder,runNoteDraft);
        if (standard != null) {
            run.Standard = standard; run.Console = BenchStandard.Console;
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Benchmark: standard " + standard + ", its own settings for this run and the defaults for the rest, the player's untouched");
        }
        ShowRunning(g);
        Launch(g,true,run);
    }
    List<BenchRoute> OfferedRoutes() {
        if (!demo) return Benchmark.Offered();
        return Benchmark.RoutePicker ? new List<BenchRoute> { DemoRoute,Benchmark.Builtin,Benchmark.Weather } : new List<BenchRoute> { DemoRoute };
    }
    string RouteLabel(BenchRoute route,int index) {
        string key = RouteKey(route);
        if (key != null && locale.Strings.ContainsKey(key)) return T(key);
        return route.Variant ? T("benchRouteWeather") : route.Camera ? T("benchRouteCamera") : T("benchRouteNumbered",index + 1);
    }
    internal static string RouteKey(BenchRoute route) {
        if (route == null || route.Variant) return null;
        return route.Builtin ? "benchRouteBuiltin" : route.Name == Benchmark.DefaultRoute ? "benchRouteReference" : "benchRoute_" + route.Name.Replace('-','_');
    }
    BenchRun PrepareBench(GameEntry g,bool pure,bool warm,int runs = 1,string folder = null,List<BenchPass> passes = null,string graphics = null,int config = 0,int configs = 0,
            string standard = null,int zone = 0,BenchRoute selectedRoute = null) {
        try {
            string run = folder ?? Path.Combine(Benchmark.Runs(home),MeasuredSession.FolderName());
            Directory.CreateDirectory(run);
            string on = standard != null ? BenchStandard.Console : cliConsole;
            g.On(on,delegate { KeepPrepMark(g,run); });
            PrepareHook(run);
            var route = selectedRoute ?? Benchmark.Current;
            var plan = passes ?? Benchmark.WindowPlan(warm,runs,route,zone);
            Benchmark.SavePlan(run,plan,config,configs,route,z => ZoneName(route,z));
            int paths = Benchmark.WritePaths(run,plan,route);
            string unknown = Benchmark.UnknownRoute();
            if (unknown != null && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Benchmark: " + unknown + "; the route " + route.Name + " is flown");
            if (Diagnostics.Enabled)
                Diagnostics.LauncherLog(home,"Benchmark run: route " + route.Name + " (" + route.Zones.Length + " zones" + (route.Camera ? ", flown by the camera" : "") +
                    (route.Commit != null ? ", bench " + route.Commit.Substring(0,7) : "") + ", " + paths + " camera path(s))");
            g.On(on,delegate { WriteBenchSettings(g,run,pure,plan.Any(p => p.Warmup),graphics,plan,standard,route,zone); });
            return new BenchRun { Folder = run, Game = g.path, Pure = pure, Warm = plan.Any(p => p.Warmup), Plan = plan, Route = route, Rounds = Benchmark.Rounds(plan), Graphics = graphics,
                Overlay = graphics != null ? Path.Combine(TitleHome(g),OverlayKey.FileName) : null };
        } catch (Exception e) {
            if (!Diagnostics.Unavailable(e)) throw;
            Toast(T("benchFailedTitle"),locale.Error(e),"error");
            return null;
        }
    }
    internal static void PrepareHook(string run) {
        Directory.CreateDirectory(Path.Combine(run,"metrics"));
        Directory.CreateDirectory(Path.Combine(run,"data"));
        File.Copy(Path.Combine(Benchmark.Folder,Benchmark.HookFile),Path.Combine(run,Benchmark.HookFile),true);
        File.WriteAllText(Path.Combine(run,"flight-input.txt"),"");
    }
    void WriteBenchSettings(GameEntry g,string run,bool pure,bool warm,string graphics = null,List<BenchPass> plan = null,string standard = null,BenchRoute route = null,int selectedZone = 0) {
        route = route ?? Benchmark.Builtin;
        var gs = GraphicsSettings.LoadFile(graphics ?? GraphicsSettings.PathIn(TitleHome(g)));
        var zones = plan == null ? new List<int>() : plan.Where(p => !p.Warmup).Select(p => p.Zone).Distinct().OrderBy(z => z).ToList();
        var h = CurrentHardware() ?? Hardware.Cached(home);
        var gpu = h != null ? h.Preferred : null;
        bool generating = gs.FrameGeneration != "off";
        string latency, paced;
        LatencyAtWork(gs,Offered(demo || Engine.HasFsr(Engine.Folder),gs),out latency,out paced);
        var doc = new Dictionary<string,object> {
            {"started_utc",DateTime.UtcNow.ToString("o",CultureInfo.InvariantCulture)}, {"launcher",Product.Version}, {"engine",BenchCommit()},
            {"console",standard != null ? BenchStandard.Console : g.console ?? prefs.console ?? "series-x"}, {"resolution",gs.Resolution}, {"upscaler",gs.Upscaler},
            {"upscaler_mode",gs.Upscaler == "off" ? null : gs.DlssMode}, {"frame_generation",gs.FrameGeneration},
            {"frame_multiplier",generating ? (object)gs.FrameMultiplier : null}, {"ray_tracing",gs.RayTracingMode ?? "default"}, {"reflex",paced},
            {"frame_rate_cap",gs.Cap}, {"pure",pure}, {"warmup_pass",warm}, {"gpu",gpu != null ? BenchFacts.Name(gpu.name) : null}, {"gpu_driver",gpu != null ? gpu.driver : null},
            {"scaling_mode",gs.Upscaler == "off" ? gs.TitleChoice("scaling_mode",OutputShapes.TitleScales) ?? OutputShapes.TitleScaleFor(standard != null ? BenchStandard.Console : g.console ?? prefs.console ?? "series-x") : null},
            {"middle_image",gs.SwitchWord(SwitchKeys.MiddleImage)}, {"dlss_rr",gs.RayReconstruction}, {"fsr_rr",gs.RayRegeneration}, {"dlss_preset",gs.DlssPreset}, {"texture_budget",gs.TextureBudget},
            {"shaders",g.shaders}, {"pipelines_total",g.pipelines}, {"pipelines_prepared",g.prepared}, {"pipelines_waiting",g.waiting} };
        if (zones.Count > 0 && zones.Count < route.Zones.Length) doc["zones"] = String.Join(",",zones.Select(z => z.ToString(CultureInfo.InvariantCulture)));
        if (selectedZone > 0 && zones.Count == 1 && zones[0] == selectedZone) doc["selected_zone"] = selectedZone;
        if (!route.Builtin) doc["route"] = route.Name;
        if (gs.Field("render_scale") != null && gs.DlssMode == "custom") doc["render_scale"] = gs.Field("render_scale");
        if (gs.SwitchWord("dlss_nr") == "on" && Dlss5.Offered(gpu)) doc["neural_rendering"] = "on";
        if (latency != null) doc["latency"] = latency;
        if (prefs.driverCacheEmptied) doc["driver_cache"] = "emptied";
        var memory = prefs.For(g);
        if (standard != null) BenchStandard.ApplyTo(memory,h);
        doc["stream_budget"] = Tuning.Floored(memory.streamBudget,(string)doc["console"]); doc["card_budget"] = memory.cardBudget; doc["pipeline_workers"] = gs.PipelineWorkers;
        if (standard != null) doc["standard"] = standard;
        if (standard != null && BenchStandard.FromDefaults()) doc["standard_rest"] = "defaults";
        Files.WriteAtomic(Path.Combine(run,Benchmark.SettingsFile),Files.Json.Serialize(doc));
    }
    void KeepBenchGenerator(GameEntry g,string run,DateTime since) {
        string file = Path.Combine(run,Benchmark.SettingsFile);
        try {
            if (!File.Exists(file)) return;
            var doc = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(file));
            if (doc == null || doc.Get("frame_generation") as string == null || doc.Get("frame_generation") as string == "off") return;
            string caps = Path.Combine(TitleHome(g),"capabilities.json");
            var root = File.Exists(caps) && File.GetLastWriteTimeUtc(caps) >= since ? FrameGen.Read(caps) : null;
            string generator = BenchGenerator(root,GraphicsSettings.Load(TitleHome(g)).FrameGenerator);
            if (generator == null || doc.Get("frame_generator") as string == generator) return;
            doc["frame_generator"] = generator;
            Files.WriteAtomic(file,Files.Json.Serialize(doc));
        } catch (Exception e) { if (!(Diagnostics.Unavailable(e) || e is ArgumentException || e is InvalidOperationException)) throw; }
    }
    void KeepBenchState(GameEntry g,string run,DateTime since) {
        try {
            string caps = Path.Combine(TitleHome(g),"capabilities.json");
            if (!File.Exists(caps) || File.GetLastWriteTimeUtc(caps) < since) return;
            var root = FrameGen.Read(caps);
            BenchState.Keep(run,doc => BenchState.After(doc,root));
        } catch (Exception e) { if (!(Diagnostics.Unavailable(e) || e is ArgumentException || e is InvalidOperationException)) throw; }
    }
    internal static bool BenchGenerated(string folder) {
        var fg = Benchmark.ReadJson(Path.Combine(folder,Benchmark.SettingsFile)).Get("frame_generation") as string;
        return fg != null && fg != "off";
    }
    internal static string BenchGenerator(Dictionary<string,object> capabilities,string asked) {
        var fg = capabilities.Get("frame_generation") as Dictionary<string,object>;
        string running = (fg.Get("running") as Dictionary<string,object>).Get("generator") as string;
        foreach (string g in new[]{ running, asked, fg.Get("engine_choice") as string })
            if (g == "dlss" || g == "fsr" || g == "xess") return g;
        return null;
    }
    void ApplyBench(ProcessStartInfo command) {
        if (bench == null) return;
        bench.Started = DateTime.UtcNow;
        var env = command.EnvironmentVariables;
        foreach (var key in env.Keys.Cast<string>().Where(k => k.StartsWith("BENCHMARK_",StringComparison.OrdinalIgnoreCase) || k.StartsWith("VIRAGE_",StringComparison.OrdinalIgnoreCase)).ToList())
            env.Remove(key);
        env.Remove("COROQ_KEYS_FILE");
        LostCard.LeaveForLater(command);
        var variables = BenchVariables(bench.Folder,bench.Plan,bench.Route,bench.Pure,bench.Graphics,bench.Game);
        foreach (var pair in variables) if (pair.Key != "COROQ_LOAD_DLLS") env[pair.Key] = pair.Value;
        if (bench.Graphics != null && String.IsNullOrEmpty(env["COROQ_SETTINGS"]) && bench.Overlay != null) env["COROQ_SETTINGS"] = bench.Overlay;
        var aside = Benchmark.HookOnly(env,variables["COROQ_LOAD_DLLS"]);
        if (Diagnostics.Enabled && (aside[0] > 0 || aside[1] > 0))
            Diagnostics.LauncherLog(home,"Benchmark run: " + aside[0] + " script hook(s) and " + aside[1] + " mod(s) set aside for this run (the settings are kept)");
        try { BenchState.Keep(bench.Folder,doc => BenchState.Before(doc,Environment.GetEnvironmentVariables(),env)); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        bench.Timing = BenchHistory.Timing(BenchHistory.Load(Benchmark.Runs(home)));
        bench.StartNs = Benchmark.NowNs();
        try { Benchmark.SaveTime(bench.Folder,bench.StartNs,bench.Timing); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Benchmark run: " + Product.Shown(bench.Folder) + ", " + bench.Plan.Count + " passes" + (bench.Warm ? " (the warm-up pass first)" : "") + (bench.Rounds > 1 ? ", a series of " + bench.Rounds + " runs" : ""));
    }
    internal static Dictionary<string,string> BenchVariables(string folder,List<BenchPass> plan,BenchRoute route,bool pure,string graphics,string game) {
        var env = Benchmark.PassEnvironment(plan,route,folder);
        env["BENCHMARK_RUN_DIR"] = folder;
        env["BENCHMARK_METRICS_DIR"] = Path.Combine(folder,"metrics");
        if (!String.IsNullOrEmpty(game)) env["BENCHMARK_GAME_EXE"] = game;
        env["BENCHMARK_CAMERA_ONLY"] = "1";
        env["VIRAGE_FLIGHT"] = "1";
        env["BENCHMARK_BOOT_FALLBACK"] = "1";
        if (graphics != null) env["COROQ_GRAPHICS_FILE"] = graphics;
        env["COROQ_FRAME_FILE"] = Path.Combine(folder,"presents.csv");
        if (pure) env["BENCHMARK_FRAME_FILE"] = Path.Combine(folder,"presents-hook.csv");
        env["COROQ_LOAD_DLLS"] = Path.Combine(folder,Benchmark.HookFile);
        env["COROQ_DATA_DIR"] = Path.Combine(folder,"data");
        env["COROQ_KEYS"] = "";
        env["COROQ_PERF_OVERLAY"] = pure ? "0" : "1";
        return env;
    }
    void WatchBench() {
        if (bench == null) return;
        var run = bench;
        if (run.Started == default(DateTime)) run.Started = DateTime.UtcNow;
        run.EventAt = run.FramesAt = DateTime.UtcNow;
        try {
            run.Probe = new BenchProbe(Path.GetFileNameWithoutExtension(Product.EngineIn(Engine.Folder)),Path.Combine(run.Folder,Benchmark.ProbeFile),Path.Combine(home,"session.log"),
                run.Clocks,Path.Combine(run.Folder,BenchEnvironment.ClocksFile));
            run.Probe.Start();
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; run.Probe = null; }
        run.Watch = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
        run.Watch.Tick += delegate {
            var now = DateTime.UtcNow;
            var events = Benchmark.Events(run.Folder);
            long flight = -1, flown = -1;
            foreach (var e in events) {
                if (e.Kind == "pass") {
                    int n; if (Int32.TryParse(e.Name,out n)) { run.Pass = n; var p = Benchmark.PassOf(run.Plan,n); run.Zone = p != null ? p.Zone : n; run.Phase = null; }
                } else if (e.Kind == "phase" || e.Kind == "checkpoint") run.Phase = e.Name;
                if (e.Kind == "phase" && e.Name == "flight") flight = e.Ns;
                else if (e.Kind == "finish") { flight = -1; if (e.Name == "flyover") flown = e.Ns; }
            }
            if (events.Count != run.Events) { run.Events = events.Count; run.EventAt = now; }
            run.TitleAt = TitleSince(run.Journal,run.TitleAt,now);
            string waiting = Benchmark.Waiting(events);
            if (waiting != run.WaitingFor) {
                if (waiting != null) BenchWaits(run,waiting);
                else {
                    run.EventAt = run.FramesAt = now;
                    try { File.Delete(Path.Combine(run.Folder,Benchmark.NoticeFile)); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
                    if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Benchmark run: the scenario goes on after waiting for " + run.WaitingFor);
                }
                run.WaitingFor = waiting;
            }
            if (!run.HookSeen && CheckHook(run,events.Count)) return;
            if (events.Any(e => e.Kind == "error")) {
                run.Watch.Stop(); run.Stopped = true;
                StopSession();
                return;
            }
            if (events.Any(e => e.Kind == "finish" && e.Name == "session")) {
                if (run.FinishedAt == null) { run.FinishedAt = now; ShowProgress(run,events); }
                else if ((now - run.FinishedAt.Value).TotalSeconds >= Benchmark.ExitGraceSeconds) { run.Watch.Stop(); run.Stopped = true; StopSession(); }
                return;
            }
            ShowProgress(run,events);
            if (run.WaitingFor != null) return;
            string save = run.Probe != null ? run.Probe.SaveFailed : null;
            if (save != null) { EndBench(run,new Benchmark.Ending { Kind = "save", Detail = save }); return; }
            string stall = BenchStall(run,events,now,flight,flown);
            if (stall != null) EndBench(run,new Benchmark.Ending { Kind = "stalled", Detail = stall });
        };
        run.Watch.Start();
    }
    bool CheckHook(BenchRun run,int events) {
        if (events > 0) { run.HookSeen = true; return false; }
        var journal = run.Journal;
        var hook = Benchmark.Hook(run.Folder,journal == null ? null : journal.RefusedHost);
        string cause = hook.Cause, detail = hook.Line;
        if (cause == null && !hook.Loaded && HookLate(run.TitleAt,DateTime.UtcNow))
            { cause = "not_loaded"; detail = "no " + Benchmark.LoadedFile + " in the run folder " + Benchmark.HookLoadSeconds + " s after the start"; }
        if (cause == null) return false;
        run.HookFailure = cause; run.HookDetail = detail;
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Benchmark run stopped: the benchmark's hook could not start (" + cause + "): " + detail);
        SayStopping(T("benchHookStopping"));
        run.Watch.Stop(); run.Stopped = true;
        StopSession();
        return true;
    }
    internal static DateTime? TitleSince(JournalSession journal,DateTime? since,DateTime now) {
        if (journal != null && (journal.Phase == "preparing" || journal.Startup == "shaders")) return null;
        return since ?? now;
    }
    internal static bool HookLate(DateTime? since,DateTime now) { return since.HasValue && (now - since.Value).TotalSeconds >= Benchmark.HookLoadSeconds; }
    internal const double PicturesStallSeconds = Benchmark.StallSeconds;
    internal static bool PicturesStalled(DateTime framesAt,DateTime now) { return (now - framesAt).TotalSeconds >= PicturesStallSeconds; }
    static string BenchStall(BenchRun run,List<Benchmark.Event> events,DateTime now,long flight,long flown) {
        if (flight >= 0) {
            long bytes = -1;
            try { var f = new FileInfo(Path.Combine(run.Folder,"presents.csv")); if (f.Exists) bytes = f.Length; } catch (IOException) {} catch (UnauthorizedAccessException) {}
            if (bytes != run.FramesBytes) { run.FramesBytes = bytes; run.FramesAt = now; }
            else if (bytes >= 0 && PicturesStalled(run.FramesAt,now)) return "pictures";
            return (Benchmark.NowNs() - flight) / 1e9 >= FlightLimit(run.Route,run.Zone) ? "flight" : null;
        }
        run.FramesBytes = -1; run.FramesAt = now;
        return StallOf(flown,Benchmark.NowNs(),run.TitleAt,now);
    }
    internal static string StallOf(long flown,long nowNs,DateTime? since,DateTime now) {
        if (flown >= 0) return (nowNs - flown) / 1e9 >= Benchmark.TransitionSeconds ? "transition" : null;
        return since.HasValue && (now - since.Value).TotalSeconds >= Benchmark.StartupSeconds ? "world" : null;
    }
    internal static double FlightLimit(BenchRoute route,int zone) { return Benchmark.Seconds(route,zone) + 12; }
    string BenchBy(BenchRoute route) {
        route = route ?? Benchmark.Builtin;
        string own = route.Builtin || route.Variant ? null : "benchBy_" + route.Name.Replace('-','_');
        if (own != null && locale.Strings.ContainsKey(own)) return T(own);
        return route.Builtin ? T("benchByBuiltin") : T(route.Variant ? "benchByVaried" : route.Camera ? "benchByCamera" : "benchByRoute",route.Zones.Length);
    }
    string ZoneName(BenchRoute route,int zone) {
        var zones = (route ?? Benchmark.Builtin).Zones;
        string part = zone >= 1 && zone <= zones.Length ? zones[zone - 1].Part : null;
        string key = part == null ? null : PlaceKey(part);
        return key != null && locale.Strings.ContainsKey(key) ? T(key) : T("benchZoneName",zone);
    }
    internal static string PlaceKey(string part) { return "benchPlace_" + part.Replace('-','_'); }
    void BenchWaits(BenchRun run,string waiting) {
        string body = Follow(T(Benchmark.WaitWords(waiting)),T("benchWaitWhat"));
        try { Benchmark.SaveNotice(run.Folder,"wait_" + waiting); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Benchmark run: the scenario waits for " + waiting + "; the run is held and the player told");
        if (perfCard == null) Toast(T("benchWaitTitle"),body,"info",Btn(T("perfToGame"),ToGame,"Button"),true);
        if (!demo && (!IsVisible || !IsActive || WindowState == WindowState.Minimized)) {
            TrayStart();
            if (tray != null) tray.ShowBalloonTip(10000,T("benchWaitTitle"),body,System.Windows.Forms.ToolTipIcon.Info);
        }
    }
    void EndBench(BenchRun run,Benchmark.Ending ending) {
        run.Ending = ending;
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Benchmark run stopped by its watch (" + ending.Kind + "): " + ending.Detail + ", pass " + run.Pass + ", zone " + run.Zone + ", " + (run.Phase ?? "no phase"));
        SayStopping(T("benchStopping"));
        run.Watch.Stop(); run.Stopped = true;
        StopSession();
    }
    void StopSession() {
        var child = sessionChild;
        if (child == null || quitAsked == child) return;
        quitAsked = child;
        Task.Run(delegate { EndSession(child,ProcessTree.QuitWait); });
    }
    void EndSession(Process child,int wait) {
        try {
            string how = ProcessTree.Quit(child,Product.EngineNames,wait,line => { if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Session: " + line); });
            if (how != "none" && child.WaitForExit(5000)) return;
            if (how != "none" && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Session: the play command did not end 5 s after its engine; ended");
            ProcessTree.Kill(child,0);
        } catch (Exception e) { if (!(e is InvalidOperationException || e is System.ComponentModel.Win32Exception)) throw; }
    }
    string SessionEndedBy() {
        if (bench != null && bench.Stopped)
            return Benchmark.Events(bench.Folder).Any(e => e.Kind == "finish" && e.Name == "session") ? "journalEnd_benchDone" : "journalEnd_benchStopped";
        return stoppedByPlayer ? "journalEnd_player" : null;
    }
    bool FinishBench(GameEntry g) {
        var run = bench; bench = null; benchSaid = null;
        if (run == null) return false;
        if (run.Watch != null) run.Watch.Stop();
        if (run.Probe != null) { run.Probe.Dispose(); run.Probe = null; }
        if (run.Clocks != null) { run.Clocks.Dispose(); run.Clocks = null; }
        Benchmark.Result result = null; Benchmark.Series series = null;
        try {
            var events = Benchmark.Events(run.Folder);
            bool ended = events.Any(e => (e.Kind == "finish" && e.Name == "session") || e.Kind == "error");
            var ending = run.Ending;
            if (!ended && ending == null && run.HookFailure != null) ending = new Benchmark.Ending { Kind = "hook", Cause = run.HookFailure, Detail = run.HookDetail };
            if (!ended && ending == null && run.WaitingFor != null) ending = new Benchmark.Ending { Kind = "waiting", Detail = run.WaitingFor };
            if (!ended && ending == null)
                ending = stoppedByPlayer ? new Benchmark.Ending { Kind = "cancelled" } :
                    ExitStatus != 0 ? new Benchmark.Ending { Kind = "crashed", Detail = "exit code " + ExitStatus.ToString(CultureInfo.InvariantCulture) } :
                    new Benchmark.Ending { Kind = "exited" };
            if (!ended && ending != null) Benchmark.SaveEnding(run.Folder,ending);
            KeepBenchGenerator(g,run.Folder,run.Started);
            KeepBenchState(g,run.Folder,run.Started);
            if (run.StartNs > 0) Benchmark.SaveTime(run.Folder,run.StartNs,run.Timing ?? new Benchmark.Timing(),Benchmark.NowNs());
            if (run.Rounds > 1) series = Benchmark.SaveSeries(run.Folder,ending);
            BenchMemory.LogPath = Path.Combine(home,"session.log");
            if (series == null) {
                result = Benchmark.Compute(run.Folder);
                Benchmark.Save(run.Folder,result,null,null,run.Configs != null ? BenchConfigs.Block(run.Configs.Session,run.Config) : null);
            }
        }
        catch (Exception e) { if (!(Diagnostics.Unavailable(e) || e is FormatException || e is OverflowException)) throw; }
        if (CliBenchEnded != null) { CliBenchDone(g,run,result); var said = CliBenchEnded; CliBenchEnded = null; said(run,result); return run.Stopped; }
        if (run.Configs != null) { ConfigDone(g,run,result); return run.Stopped; }
        if (run.Standard != null) BenchConfigs.KeepEngineFiles(run.Folder,TitleHome(g));
        if (series != null) {
            var mean = series.Mean(x => x.Fps);
            if (mean.HasValue && run.Standard == null) { g.benchFps = mean.Value; g.benchAt = DateTimeOffset.UtcNow.ToUnixTimeSeconds(); g.benchPartial = false; g.benchFg = BenchGenerated(run.Folder); Persist(); }
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Benchmark series: " + series.Done.Count + " of " + series.Rounds + " runs complete, " +
                String.Join(", ",series.Runs.Select(r => r.Status + (r.Failure != null ? " (" + r.Failure + (r.FailureCause != null ? ": " + r.FailureCause : "") + ")" : ""))));
            ShowRun(g,"group",run.Folder);
            return run.Stopped;
        }
        if (result != null && result.Status == "complete" && result.Overall != null && run.Standard == null) {
            g.benchFps = result.Overall.Fps; g.benchAt = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
            g.benchPartial = false; g.benchFg = BenchGenerated(run.Folder); Persist();
        }
        if (Diagnostics.Enabled && result != null) Diagnostics.LauncherLog(home,"Benchmark run: " + result.Status + (result.Failure != null ? " (" + result.Failure + (result.FailureCause != null ? ": " + result.FailureCause : "") + ")" : ""));
        ShowRun(g,"run",run.Folder);
        return run.Stopped;
    }

    internal static DateTime RunStart(string folder) {
        try { return Directory.GetCreationTimeUtc(folder).AddSeconds(-5); }
        catch (Exception e) { if (e is IOException || e is UnauthorizedAccessException || e is ArgumentException) return DateTime.UtcNow.AddHours(-2); throw; }
    }
    string BenchCommit() {
        try {
            string note = Path.Combine(Engine.Folder,"COMMIT.txt");
            if (File.Exists(note)) {
                var words = File.ReadAllText(note).Split(new[]{' ','\t','\r','\n'},StringSplitOptions.RemoveEmptyEntries);
                if (words.Length > 0 && System.Text.RegularExpressions.Regex.IsMatch(words[0],"^[0-9a-f]{7,40}$")) return words[0].Substring(0,Math.Min(12,words[0].Length));
            }
        } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException)) throw; }
        string revision = build.revision ?? "";
        return System.Text.RegularExpressions.Regex.IsMatch(revision,"^[0-9a-f]{7,40}$") ? revision.Substring(0,Math.Min(12,revision.Length)) : null;
    }

    GpuClocks BenchEnvironmentNow(string folder) {
        var h = CurrentHardware() ?? Hardware.Cached(home);
        var gpu = h != null ? h.Preferred : null;
        var read = Task.Run(() => BenchEnvironment.Snapshot(folder,gpu));
        try {
            if (read.Wait(BenchEnvironment.SnapshotMs)) {
                if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Benchmark run: environment read before the game" +
                    (read.Result != null ? ", the card's clocks sampled in flight" : ", no clock reader for this card"));
                return read.Result;
            }
        } catch (AggregateException e) {
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Benchmark run: environment not read (" + e.GetBaseException().GetType().Name + ")");
            return null;
        }
        read.ContinueWith(t => { if (t.Status == TaskStatus.RanToCompletion && t.Result != null) t.Result.Dispose(); });
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Benchmark run: environment not read within " + BenchEnvironment.SnapshotMs + " ms");
        return null;
    }
}
}
