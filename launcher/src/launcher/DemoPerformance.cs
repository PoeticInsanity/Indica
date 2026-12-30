// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace Coroq {
internal sealed partial class Shell {
    static BenchRoute demoRoute;
    static partial void RouteForTests(ref BenchRoute route);
    static BenchRoute DemoRoute {
        get {
            if (demoRoute == null) RouteForTests(ref demoRoute);
            return demoRoute ?? (demoRoute = Benchmark.Route(Benchmark.DefaultRoute) ?? Benchmark.Builtin);
        }
    }
    static Benchmark.Result DemoResult(double fps = 59.2,double? displayed = 117.6,bool warm = false,double flow = 0) {
        var route = DemoRoute;
        var r = new Benchmark.Result { Status = "complete", Warm = warm, Measured = route.Zones.Length, Duration = 1261, Anchored = true };
        var random = new Random(7);
        var shape = new[]{ 1.015, 0.976, 1.03, 0.985, 0.983, 1.01 };
        double level = fps / Enumerable.Range(0,route.Zones.Length).Average(i => shape[i % shape.Length]), frames = 0, seconds = 0;
        for (int i = 0; i < route.Zones.Length; i++) {
            double f = Math.Round(level * shape[i % shape.Length],1), ms = 1000 / f;
            bool slow = shape[i % shape.Length] < 0.98;
            var z = new Benchmark.Stats { Samples = (int)Math.Round(f * route.Zones[i].Seconds), Fps = f, P50 = Math.Round(ms,1), P95 = Math.Round(ms * 1.16,1), P99 = Math.Round(ms * 1.38,1),
                Over100 = slow ? 1 : 0, Worst = slow ? 214 : Math.Round(ms * 3.6,1) };
            z.Low1 = DemoLow1(z);
            r.Zones.Add(z);
            frames += z.Samples; seconds += route.Zones[i].Seconds;
            r.Series.Add(Enumerable.Range(0,400).Select(n => ms * (0.95 + random.NextDouble() * 0.15) + (random.Next(70) == 0 ? ms * (0.6 + random.NextDouble() * 0.7) : 0)).ToArray());
        }
        double median = Math.Round(1000 / fps,1);
        var all = new Benchmark.Stats { Samples = (int)frames, Fps = fps, P50 = median, P95 = Math.Round(median * 1.17,1), P99 = Math.Round(median * 1.41,1), Over100 = r.Zones.Sum(z => z.Over100), Worst = r.Zones.Max(z => z.Worst),
            Displayed = flow > 0 ? fps + flow : displayed, Generated = flow > 0 ? 0 : displayed - fps, Extra = flow, DriverCores = 0.1, BackgroundCpu = 2, GpuBusy = new Benchmark.Busy { P50 = Math.Round(median * 0.95,1) }, CpuBusy = new Benchmark.Busy { P50 = 7.3 } };
        all.Low1 = DemoLow1(all); all.Low01 = Math.Round(all.Low1 * 0.72,1);
        r.Overall = all;
        if (flow > 0) {
            double times = 1 + flow / fps;
            foreach (var s in r.Zones.Concat(new[]{ all })) { s.Extra = Math.Round(s.Fps * (times - 1),1); s.Rendered = DemoWithFlow(s,times); }
            for (int i = 0; i < r.Series.Count; i++) r.Series[i] = r.Series[i].Select(ms => ms / times).ToArray();
        }
        r.FpsOfZones = Math.Round(r.Zones.Average(z => z.Fps),1);
        r.Metrics = new RunMetrics();
        foreach (var pair in new Dictionary<string,object> { {"limited_by","gpu"}, {"limiter_source","last_flight"}, {"used_peak_mb",11469}, {"card_total_mb",16384} }) r.Metrics.Values[pair.Key] = pair.Value;
        r.Environment = new BenchEnv { IdleCore = 210, IdleMemory = 405, CoreMin = 2790, CoreMedian = 2842, CoreMax = 2872, MemoryMin = 15001, MemoryMedian = 15001, MemoryMax = 15001,
            Samples = 58, Plan = "high_performance", Processes = 214 };
        return r;
    }
    static Benchmark.Stats DemoWithFlow(Benchmark.Stats s,double times) {
        var r = new Benchmark.Stats { Samples = (int)(s.Samples * times), Fps = Math.Round(s.Fps * times,1), P50 = Math.Round(s.P50 / times,1), P95 = Math.Round(s.P95 / times,1), P99 = Math.Round(s.P99 / times,1), Over100 = s.Over100, Worst = s.Worst };
        r.Low1 = DemoLow1(r); r.Low01 = Math.Round(r.Low1 * 0.72,1);
        return r;
    }
    static double DemoLow1(Benchmark.Stats s) {
        int slowest = Math.Max(1,(int)Math.Ceiling(0.01 * s.Samples)), hitches = Math.Min(s.Over100,slowest);
        return Math.Round(1000.0 * slowest / (hitches * s.Worst + (slowest - hitches) * s.P99 * 1.1),1);
    }
    static Benchmark.Result DemoStop(BenchRecord run) {
        var r = DemoResult();
        r.Status = "failed"; r.Failure = run.Failure; r.FailureCause = run.FailureCause; r.FailureZone = 3; r.FailurePass = 3; r.FailureSeconds = run.Failure == "plugin" ? (double?)41.2 : null;
        r.Measured = 2; r.Duration = run.Duration; r.Overall = null; r.Metrics = null;
        r.Zones.RemoveRange(2,r.Zones.Count - 2); r.Series.RemoveRange(2,r.Series.Count - 2);
        while (r.Zones.Count < DemoRoute.Zones.Length) { r.Zones.Add(null); r.Series.Add(null); }
        return r;
    }

    List<BenchRecord> demoRuns;
    static DateTime DemoAt(int daysAgo,int hour,int minute) { return Demo.Clock.Date.AddDays(-daysAgo).AddHours(hour).AddMinutes(minute); }
    static string DemoFolder(DateTime at) { return @"%APPDATA%\Indica\benchmarks\" + at.ToString("yyyyMMdd-HHmmss",CultureInfo.InvariantCulture); }
    static BenchRecord DemoRun(DateTime at,string version,double fps,double? displayed,string mode = "quality",bool warm = false,string folder = null,double flow = 0) {
        var d = DemoResult(fps,displayed,warm,flow);
        var o = d.Overall; var f = o.Seen;
        return new BenchRecord { Extra = o.Extra, WithFlow = flow > 0 ? new BenchFigures { Fps = f.Fps, Low1 = f.Low1, Low01 = f.Low01, P95 = f.P95, P99 = f.P99, Worst = f.Worst, Over100 = f.Over100, Zones = d.Zones.Select(z => (double?)z.Seen.Fps).ToArray() } : null, Folder = folder ?? DemoFolder(at), Status = "complete", Launcher = version, At = at, Warm = warm, Quiet = true, Duration = d.Duration, Fps = o.Fps, Displayed = o.Displayed, Generated = o.Generated,
            Low1 = o.Low1, Low01 = o.Low01, P95 = o.P95, P99 = o.P99, Over100 = o.Over100, Worst = o.Worst, Driver = 0.1, Background = 2, Route = DemoRoute.Name, Zones = d.Zones.Select(z => (double?)z.Fps).ToArray(),
            Environment = d.Environment, Settings = new Dictionary<string,object> { {"started_utc",at.ToString("o",CultureInfo.InvariantCulture)}, {"launcher",version}, {"engine","4f0c1d7a92be"}, {"console","series-x"},
                {"resolution","2560x1440"}, {"upscaler","dlss"}, {"upscaler_mode",mode}, {"frame_generation",displayed.HasValue ? "2x" : "off"}, {"frame_multiplier",displayed.HasValue ? "2" : null},
                {"frame_generator",displayed.HasValue ? "dlss" : null}, {"ray_tracing","dxr"}, {"reflex","on"}, {"frame_rate_cap","0"}, {"pure",false}, {"warmup_pass",warm}, {"route",DemoRoute.Name},
                {"scaling_mode",null}, {"middle_image","auto"}, {"dlss_rr",false}, {"fsr_rr",false}, {"dlss_preset","default"}, {"texture_budget","game"},
                {"gpu","NVIDIA GeForce RTX 5080"}, {"gpu_driver",at > DemoAt(5,0,0) ? "621.14" : "620.88"} } };
    }
    List<BenchRecord> DemoRuns() {
        if (demoRuns != null) return demoRuns;
        var runs = new List<BenchRecord>();
        runs.Add(DemoRun(DemoAt(0,17,20),"1.3.0",59.6,118.3,"quality",false,DemoShotsRun("20261126-172000",1)));
        foreach (var k in new[]{ new[]{ 16, 52, 72.4 }, new[]{ 16, 28, 73.1 }, new[]{ 16, 4, 72.7 } }) runs.Add(DemoRun(DemoAt(0,(int)k[0],(int)k[1]),"1.3.0",k[2],null,"performance"));
        runs[2].Note = "Undervolt 0.95 V";
        var stopped = DemoRun(DemoAt(1,20,14),"1.3.0",58,116);
        stopped.Status = "failed"; stopped.Failure = "plugin"; stopped.FailureCause = "flight_position_mismatch"; stopped.Fps = stopped.Low1 = stopped.Displayed = null; stopped.Duration = 301;
        runs.Add(stopped);
        var night = DemoAt(2,19,8); string series = DemoFolder(night);
        foreach (int k in new[]{ 1, 2, 3 }) {
            var one = DemoRun(night.AddMinutes(8 * k),"1.3.0",new[]{ 59.4, 58.7, 59.9 }[k - 1],new[]{ 117.9, 116.8, 118.6 }[k - 1],"quality",true,series + @"\run-" + k);
            one.Series = Path.GetFileName(series); one.Round = k; one.Rounds = 3; runs.Add(one);
        }
        var settings = DemoConfigs();
        for (int k = 1; k <= settings.Configs.Count; k++) {
            var d = DemoConfigsResults()[k - 1].Overall;
            var one = DemoRun(settings.Started.AddMinutes(4 * k),"1.2.9",d.Fps,d.Displayed,settings.Configs[k - 1].Mode,false,BenchConfigs.ConfigFolder(settings.Folder,k));
            one.Series = Path.GetFileName(settings.Folder); one.Round = k; one.Rounds = settings.Configs.Count; one.Configs = true; runs.Add(one);
        }
        var crash = DemoRun(DemoAt(7,18,40),"1.2.9",50,null);
        crash.Status = "failed"; crash.Failure = "crashed"; crash.Fps = crash.Low1 = null; crash.Duration = 164;
        runs.Add(crash);
        var rushed = DemoRun(DemoAt(8,21,2),"1.2.9",55.8,110.4); rushed.PrepIncomplete = true; runs.Add(rushed);
        runs.Add(DemoRun(DemoAt(9,17,31),"1.2.8",56.9,112.7,"quality",false,DemoShotsRun("20261117-173100",0)));
        runs.Add(DemoRun(DemoAt(12,20,45),"1.2.8",64.1,null,"balanced"));
        runs.Add(DemoRun(DemoAt(15,18,12),"1.2.7",55.2,109.6));
        runs.Add(DemoRun(DemoAt(19,20,3),"1.2.7",54.1,107.2));
        return demoRuns = runs.OrderByDescending(r => r.At).ToList();
    }
    BenchRecord[] demoFlow;
    BenchRecord[] DemoFlowRuns() {
        BenchRecord without = DemoRun(DemoAt(0,18,10),"1.3.0",43.6,null), with = DemoRun(DemoAt(0,18,32),"1.3.0",41.2,null,"quality",false,null,41.1);
        without.Settings["middle_image"] = "off"; with.Settings["middle_image"] = "on";
        return new[]{ without, with };
    }
    static BenchPacing DemoPacing(BenchRecord r) {
        if (!r.Paced) return null;
        return r.At > DemoAt(5,0,0) ? new BenchPacing { Multiplier = 2, Groups = 21100, Gaps = new[]{ 8.1, 8.7 }, Evenness = 0.93, Stuck = 0.3, Late = 0.6 }
            : new BenchPacing { Multiplier = 2, Groups = 20140, Gaps = new[]{ 5.3, 12.4 }, Evenness = 0.43, Stuck = 13.1, Late = 9.4 };
    }
    RunDetail DemoDetail(string folder) {
        var r = DemoRuns().First(x => SameFolder(x.Folder,folder));
        return new RunDetail { Route = DemoRoute, Pacing = DemoPacing(r), Result = r.Complete ? DemoResult(r.Fps.Value,r.Flow.HasValue ? null : r.Displayed,r.Warm,r.Flow ?? 0) : DemoStop(r), Compiled = 0 };
    }
    void DemoRun(GameEntry g) { ShowRun(g,"run",DemoRuns()[0].Folder); }

    string DemoShotsRun(string name,int look) {
        string run = Path.Combine(home,"demo-shots",name), folder = Path.Combine(run,BenchCaptures.FolderName);
        if (File.Exists(Path.Combine(folder,BenchCaptures.ManifestFile))) return run;
        Directory.CreateDirectory(folder);
        Func<int,string> number = n => n.ToString(CultureInfo.InvariantCulture);
        var entries = new List<string>();
        for (int z = 1; z <= Benchmark.Builtin.Zones.Length; z++)
            foreach (bool night in new[]{ false, true }) {
                string file = "zone" + number(z) + (night ? "-22h-q3.jpg" : "-12h-q1.jpg");
                byte[] bytes = DemoPicture(z,night,look);
                File.WriteAllBytes(Path.Combine(folder,file),bytes);
                entries.Add("{\"file\":\"" + file + "\",\"zone\":" + number(z) + ",\"pass\":" + number(z) + ",\"checkpoint\":\"" + (night ? "three_quarters" : "quarter") + "\",\"hour\":" + (night ? "22" : "12")
                    + ",\"position\":[0,0,0],\"width\":1280,\"height\":720,\"source\":[2560,1440],\"bytes\":" + number(bytes.Length) + ",\"late_ms\":9.8}");
            }
        File.WriteAllText(Path.Combine(folder,BenchCaptures.ManifestFile),"{\"format\":\"" + BenchCaptures.Format + "\",\"version\":1,\"shots\":[" + String.Join(",",entries) + "]}");
        return run;
    }
    static byte[] DemoPicture(int zone,bool night,int look) {
        const int W = 1280, H = 720;
        var random = new Random(zone * 7 + (night ? 1 : 0));
        Func<string,Brush> brush = hex => { var b = new SolidColorBrush((Color)ColorConverter.ConvertFromString(hex)); b.Freeze(); return b; };
        bool water = zone == 1 || zone == 3 || zone == 4, city = zone == 2 || zone == 4, forest = zone == 5;
        string light = look > 0 ? "#FFD98A" : "#E8C070";
        var visual = new DrawingVisual();
        using (var dc = visual.RenderOpen()) {
            var sky = new LinearGradientBrush(night ? Color.FromRgb(8,12,34) : Color.FromRgb(60,128,206),night ? Color.FromRgb(36,52,94) : Color.FromRgb(206,228,244),90);
            dc.DrawRectangle(sky,null,new Rect(0,0,W,H));
            if (night) for (int i = 0; i < 140; i++) { double size = random.NextDouble() < 0.15 ? 3 : 2; dc.DrawRectangle(brush("#DDE6F5"),null,new Rect(random.Next(W),random.Next(H * 55 / 100),size,size)); }
            dc.DrawEllipse(brush(night ? "#E9EEF8" : "#FFE9A6"),null,new Point(260 + zone * 150,night ? 120 : 140),night ? 34 : 52,night ? 34 : 52);
            string[] ground = water ? (night ? new[]{ "#0D1A33", "#0B1428", "#141A22" } : new[]{ "#2F6F9E", "#3F86B5", "#D9C79A" })
                : night ? new[]{ "#121A2E", "#0E1424", "#0A1020" } : new[]{ "#5E7F4F", "#4C6A40", "#3E5634" };
            for (int layer = 0; layer < 3; layer++) {
                var hills = new StreamGeometry();
                double swell = water && layer < 2 ? 6 : 40;
                using (var g = hills.Open()) {
                    double baseY = H * (0.62 + layer * 0.1);
                    g.BeginFigure(new Point(0,H),true,true);
                    for (int x = 0; x <= W; x += 40) g.LineTo(new Point(x,baseY - swell * Math.Sin((x + zone * 97 + layer * 211) / (120.0 + layer * 40)) - 18 * layer),true,true);
                    g.LineTo(new Point(W,H),true,true);
                }
                hills.Freeze();
                dc.DrawGeometry(brush(ground[layer]),null,hills);
            }
            for (int i = 0; i < 26; i++) {
                double x = i * 50 + random.Next(10), w = 34 + random.Next(16), h = zone == 4 ? 50 + random.Next(80) : 80 + random.Next(forest ? 90 : 220);
                if (city) {
                    double foot = zone == 4 ? H * 0.6 : H * 0.7;
                    dc.DrawRectangle(brush(night ? "#161D33" : "#7D8A9C"),null,new Rect(x,foot - h,w,h + (zone == 4 ? 4 : H * 0.3)));
                    if (night)
                        for (double y = foot - h + 10; y < foot - 6; y += 18)
                            for (double wx = x + 5; wx < x + w - 8; wx += 10)
                                if (random.NextDouble() < 0.35 + 0.15 * look) dc.DrawRectangle(brush(light),null,new Rect(wx,y,5,7));
                } else if (forest) {
                    var fir = new StreamGeometry();
                    using (var g = fir.Open()) { g.BeginFigure(new Point(x,H * 0.8),true,true); g.LineTo(new Point(x + w / 2,H * 0.8 - h),true,true); g.LineTo(new Point(x + w,H * 0.8),true,true); }
                    fir.Freeze();
                    dc.DrawGeometry(brush(night ? "#0B1A14" : "#2F5233"),null,fir);
                }
            }
            if (water && !city && night)
                for (int i = 0; i < 18; i++) dc.DrawRectangle(brush(light),null,new Rect(40 + i * 70 + random.Next(16),H * 0.86 + random.Next(20),4,4));
        }
        var bitmap = new RenderTargetBitmap(W,H,96,96,PixelFormats.Pbgra32);
        bitmap.Render(visual);
        var encoder = new JpegBitmapEncoder { QualityLevel = 85 };
        encoder.Frames.Add(BitmapFrame.Create(bitmap));
        using (var s = new MemoryStream()) { encoder.Save(s); return s.ToArray(); }
    }

    List<PastSession> DemoSessions() {
        Func<double,long,bool,string,string,string,PastSession> one = (hours,minutes,crashed,upscaler,mode,fg) => new PastSession {
            started = Demo.Clock.AddHours(-hours).ToString("o",CultureInfo.InvariantCulture), seconds = minutes * 60, end = crashed ? "crashed" : "ended",
            code = crashed ? unchecked((int)0xC0000005) : 0, world = minutes > 3, console = "series-x", upscaler = upscaler, mode = mode, fg = fg, version = Product.Version };
        return new List<PastSession> { one(2,74,false,"dlss","quality","2x"), one(27,12,true,"dlss","quality","2x"), one(28,2,false,"dlss","quality","2x"), one(50,131,false,"dlss","balanced","off"), one(98,45,false,"fsr","quality","off") };
    }

    static readonly Dictionary<string,string[]> LiveWords = new Dictionary<string,string[]> {
        { "en", new[]{ "textures", "ray tracing", "generation", "game render", "upscaling", "output", "screen", "driver {0}", "Video memory is almost full. Lower {0}." } },
        { "fr", new[]{ "textures", "ray tracing", "génération", "rendu du jeu", "mise à l’échelle", "sortie", "écran", "pilote {0}", "La mémoire vidéo est presque pleine. Baissez {0}." } },
        { "de", new[]{ "Texturen", "Raytracing", "Generierung", "Rendering", "Hochskalierung", "Ausgabe", "Bildschirm", "Treiber {0}", "Der Grafikspeicher ist fast voll. {0} senken." } },
        { "ru", new[]{ "текстуры", "трассировка", "генерация", "рендер игры", "масштабирование", "вывод", "экран", "драйвер {0}", "Видеопамять почти заполнена. Понизьте «{0}»." } } };
    LiveFeed DemoLive(bool warns,bool limited,bool flow = false) {
        var feed = new LiveFeed();
        var random = new Random(5);
        string[] said;
        if (!LiveWords.TryGetValue(locale.Code,out said)) said = LiveWords["en"];
        long at = (long)(Demo.Clock.AddMinutes(-10) - new DateTime(1970,1,1,0,0,0,DateTimeKind.Utc)).TotalMilliseconds, count = 0;
        double level = limited ? 16.6 : 23.2;
        for (int second = 0; second < 600; second++) {
            var frames = new List<double>();
            for (double left = 1000; left > 0; left -= frames[frames.Count - 1])
                frames.Add(level * (1 + (limited ? 0.01 : 0.05) * Math.Sin(second / 17.0) + (random.NextDouble() - 0.5) * (limited ? 0.03 : 0.07) + (!limited && random.Next(1100) == 0 ? 1.4 + random.NextDouble() : 0)));
            at += 1000; count += frames.Count;
            var f = new LiveFigures { At = at, Pid = 7, FramesEnd = count, Frames = frames.ToArray(), Holds = limited ? null : "gpu", Rendered = limited ? 60 : 43.1, Displayed = limited ? null : (double?)128.4, FrameMs = level, Latency = limited ? 28 : 58, LatencyEstimated = warns,
                Limit = limited ? (double?)60 : null, Low1 = limited ? 58.8 : 32.3, Low01 = limited ? 57.1 : 23.9, Longest = limited ? 17.4 : 48.3, Hitches = limited ? 0 : 2, TargetMs = limited ? 1000 / 60.0 : 3000 / 144.0, FullMs = limited ? 1000 / 60.0 : 23.2,
                CpuMs = limited ? 7.1 : 6.4, CpuLoad = 38, CpuBusiest = 71, GpuMs = limited ? 11.8 : 21.8, GpuLoad = limited ? 71 : 98, GpuTemp = 64, GpuClock = 2760, GpuPower = limited ? 214 : 288, VramUsed = warns ? 15360 : 11469, VramTotal = 16384,
                VramLevel = warns ? "high" : null, RamUsed = 24678, RamTotal = 32768, RamOwn = 12083 };
            if (warns) { f.Note = String.Format(said[8],M("ui.texture")); f.NoteWarns = true; }
            f.Uses.Add(new LiveFigures.Use { Name = said[0], Mb = 4710 }); f.Uses.Add(new LiveFigures.Use { Name = said[1], Mb = 1843 }); f.Uses.Add(new LiveFigures.Use { Name = said[2], Mb = 921 });
            Action<string,string,string> step = (value,name,cost) => f.Path.Add(new LiveFigures.Step { Value = value, Name = name, Cost = cost });
            step("1280 × 720",said[3],null);
            if (flow) { f.ExtraName = M("menu.sw.middle_image"); step("+21 " + FpsUnit,f.ExtraName,null); }
            step("DLSS Performance",said[4],null);
            step(T("percent",75),"DLSS 5",Tenth(3.4) + " ms"); step("2560 × 1440",said[5],null);
            if (!limited) step("DLSS ×3",said[2],Tenth(2.6) + " ms");
            step("144 Hz HDR10",said[6],null);
            f.Foot = new[]{ ProductNames.Product + " " + Product.Version, "Series X", "Ryzen 7 9800X3D", "GeForce RTX 5080", String.Format(said[7],"621.14"), "Windows 11 26300", "Reflex" };
            feed.Take(f);
        }
        return feed;
    }
    BenchRun DemoRunning(string what) {
        bool flies = what == "running", loads = what == "loading";
        return new BenchRun { Route = DemoRoute, Plan = Benchmark.Plan(false,1,DemoRoute), Rate = loads ? (double?)null : 59.4, Slow = flies ? 2 : 0, Made = flies ? 14 : 0,
            Progress = new BenchProgress { Now = flies ? BenchProgress.Stage.Flight : loads ? BenchProgress.Stage.Loading : BenchProgress.Stage.Waiting, WaitingFor = flies || loads ? null : "character", Pass = flies ? 3 : loads ? 0 : 1, Zone = flies ? 3 : 1, Step = flies ? 2 : 0,
                Zones = Enumerable.Range(1,DemoRoute.Zones.Length).ToList(), Seconds = flies ? 27 : 0, Length = 60, Left = flies ? 271 : loads ? (double?)580 : null } };
    }

    static readonly string[] PerfShotNames = { "perf-live", "perf-live-long", "perf-live-warns", "perf-live-limit", "perf-live-flow", "perf-live-quiet", "perf-live-waits", "perf-live-silent", "perf-runs", "perf-runs-ticked", "perf-runs-end", "perf-empty", "perf-loading", "perf-running", "perf-waiting", "perf-next",
        "perf-runs-flow", "perf-runs-quiet", "perf-run", "perf-run-end", "perf-run-flow", "perf-run-quiet", "perf-stopped", "perf-crashed", "perf-same", "perf-series", "perf-settings", "perf-compare", "perf-compare-end", "perf-compare-flow", "perf-compare-quiet", "perf-blind", "perf-blind-chosen", "perf-shot", "perf-sessions", "perf-start", "perf-ask", "perf-gate" };
    partial void PerfShots(List<string> names) { names.AddRange(PerfShotNames); }
    partial void PerfShot(string shot,bool drawn) {
        if (!drawn) { PerfSet(shot); return; }
        switch (shot) {
            case "perf-start": AskBenchmark(current); break;
            case "perf-ask": configsDraft = null; AskSettings(current); break;
            case "perf-gate": prefs.essentialRate = prefs.prepRate = 30; current.shaders = "needed"; current.pipelines = 41230; current.prepared = 20410; AskPrepared(current,delegate {}); break;
            case "perf-blind-chosen": BlindVote(blindTry,BlindChoice.Vote.Right); break;
            case "perf-shot": LogicalAll<Button>(perfHost).First(b => b.Style == S("Tile")).RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent)); break;
            case "perf-runs-ticked": break;
            case "perf-runs-end": case "perf-run-end": case "perf-compare-end":
                root.Measure(WindowSize); root.Arrange(new Rect(WindowSize)); root.UpdateLayout();
                LogicalAll<ScrollViewer>(perfHost).First().ScrollToEnd(); root.UpdateLayout();
                break;
        }
    }
    void PerfSet(string shot) {
        page = "details"; detailsTab = "performance"; current = prefs.library[0];
        demoLive = null; demoBench = null; nextRun = null; blindTry = null; perfTicked.Clear(); perfAll = perfFailed = perfShotsAll = liveLong = false; runNoteDraft = null;
        perfGame = current; perfTrail.Clear();
        string what = shot.Substring(5);
        bool quiet = what.EndsWith("-quiet",StringComparison.Ordinal);
        if (quiet) what = what.Substring(0,what.Length - 5) + "flow";
        bool none = what == "empty";
        if (none || demoRuns != null && demoRuns.Count == 0) demoRuns = none ? new List<BenchRecord>() : null;
        bool flow = what.EndsWith("-flow",StringComparison.Ordinal);
        if (demoFlow != null && !none) demoRuns = null;
        demoFlow = flow ? DemoFlowRuns() : null;
        demoMouse = flow && !quiet ? "[overlay]\nflow_shown = true\n" : null;
        if (flow) demoRuns = DemoRuns().Concat(demoFlow).OrderByDescending(r => r.At).ToList();
        perfRuns = DemoRuns();
        string newest = none ? null : perfRuns[0].Folder, older = none ? null : perfRuns.First(r => r.Version == "1.2.8").Folder;
        playing = false; playGame = null; bench = null; benchSaid = null; journalSession = null;
        if (what.StartsWith("live",StringComparison.Ordinal)) GameState("game-running",current);
        if (what.StartsWith("live",StringComparison.Ordinal)) {
            demoSilent = what == "live-silent";
            demoLive = demoSilent || what == "live-waits" ? new LiveFeed() : DemoLive(what == "live-warns",what == "live-limit",flow); liveLong = what == "live-long"; perfLive = true;
            perfAt = new PerfPlace("live");
            return;
        }
        perfAt = new PerfPlace(what == "sessions" ? "sessions" : what.StartsWith("compare",StringComparison.Ordinal) ? "compare" : "runs");
        if (what.StartsWith("compare",StringComparison.Ordinal)) perfAt = flow ? new PerfPlace("compare",demoFlow[0].Folder,demoFlow[1].Folder) : new PerfPlace("compare",older,newest);
        if (what == "runs-ticked") { perfTicked.Add(newest); perfTicked.Add(older); }
        if (what == "loading" || what == "running" || what == "waiting") { GameState("game-benchmark",current); demoBench = DemoRunning(what); benchSaid = ProgressWords(demoBench,true); }
        if (what == "next") nextRun = new NextRun { Game = current };
        Action<string,string,string> inside = (view,folder,other) => { perfTrail.Push(perfAt); perfAt = new PerfPlace(view,folder,other); };
        if (what == "run" || what == "run-end" || what == "run-flow" || what == "shot") inside("run",newest,null);
        else if (what == "stopped") inside("run",demoRuns.First(r => r.Outcome == "interrupted").Folder,null);
        else if (what == "crashed") inside("run",demoRuns.First(r => r.Outcome == "crash").Folder,null);
        else if (what == "same") inside("group",demoRuns[2].Folder,null);
        else if (what == "series") inside("group",Path.GetDirectoryName(demoRuns.First(r => r.Rounds == 3 && !r.Configs).Folder),null);
        else if (what == "settings") inside("settings",DemoConfigs().Folder,null);
        else if (what.StartsWith("blind",StringComparison.Ordinal)) inside("blind",older,newest);
    }
}
}
