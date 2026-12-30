// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Media;

namespace Coroq {
internal sealed class RunDetail {
    internal Benchmark.Result Result;
    internal BenchPacing Pacing;
    internal BenchRoute Route;
    internal long? Compiled;

    internal static RunDetail Of(string folder) {
        var d = new RunDetail { Route = Benchmark.RouteOf(folder), Pacing = BenchPacing.Of(folder) };
        try { d.Result = Benchmark.Compute(folder); }
        catch (Exception e) { if (!(Diagnostics.Unavailable(e) || e is FormatException || e is OverflowException)) throw; }
        d.Compiled = d.Result != null && d.Result.Metrics != null && d.Result.Metrics.Value("compiled_pipelines").HasValue ? d.Result.Metrics.Value("compiled_pipelines") : BenchPipelines.CompiledDuringRun(folder);
        return d;
    }
}

internal sealed partial class Shell {
    void Behind<T>(Func<T> read,Action<T> then) where T : class {
        if (demo || SynchronizationContext.Current == null) { then(read()); return; }
        var ui = TaskScheduler.FromCurrentSynchronizationContext();
        var host = perfHost; var at = perfAt;
        Task.Run(read).ContinueWith(t => {
            if (perfHost != host || perfAt != at) return;
            if (t.Status == TaskStatus.RanToCompletion) Guard(delegate { then(t.Result); });
        },ui);
    }
    RunDetail DetailOf(string folder) { return demo ? DemoDetail(folder) : RunDetail.Of(folder); }

    void RunView(StackPanel body,GameEntry g,string folder) {
        var r = RunAt(folder);
        if (r == null) { body.Children.Add(ViewHead(T("perfRunGone"),PerfBack)); return; }
        var all = perfRuns ?? new List<BenchRecord>();
        var around = BenchGroups.Around(all,r);
        FrameworkElement compare = null;
        if (r.Complete) compare = Btn(T("perfCompareWith"),delegate { CompareWith(r); },"Button",Icons.Of("git-compare-arrows"));
        string title = Cap(Moment(r.At,true));
        body.Children.Add(ViewHead(title,PerfBack,Side(compare,MoreMenu(() => new[]{
            new MenuEntry("copy",T("benchCopy"),delegate { CopyRun(r); }) { Off = r.Complete ? null : T("perfStoppedNoFigures") },
            new MenuEntry("folder-open",T("benchOpenFolder"),delegate { if (!demo) Reveal(r.Folder); }) }))));
        var lead = new WrapPanel { Margin = new Thickness(0,-8,0,18) };
        var setup = Words(SetupWords(r,Varied(all.Concat(new[]{ r }))),14,20,P("Muted")); setup.Margin = new Thickness(0,0,20,0); lead.Children.Add(setup);
        if (around != null) {
            var link = TextLink(around.Kind == BenchGroup.Sort.Same ? T("perfOneOf",around.Runs.Count) : T("benchRunOf",r.Round,Math.Max(r.Rounds,around.Runs.Count)),
                delegate { PerfGo(around.Kind == BenchGroup.Sort.Configs ? "settings" : "group",around.Kind == BenchGroup.Sort.Same ? around.First.Folder : System.IO.Path.GetDirectoryName(r.Folder)); });
            lead.Children.Add(link);
        }
        if (setup.Text.Length > 0 || around != null) body.Children.Add(lead);
        var facts = new Border { Margin = new Thickness(0,0,0,24) };
        var rest = new StackPanel();
        body.Children.Add(facts); body.Children.Add(rest);
        if (r.Complete) facts.Child = RunFacts(r,all,null); else facts.Visibility = Visibility.Collapsed;
        if (r.Complete) { var room = new Border { Height = 260 }; rest.Children.Add(room); }
        Behind(() => DetailOf(r.Folder),d => {
            rest.Children.Clear();
            if (r.Complete) facts.Child = RunFacts(r,all,d); else Stopped(rest,r,d);
            foreach (string warning in RunWarnings(r,d)) rest.Children.Add(Warning(warning));
            FrameTimes(rest,r,d);
            RunShots(rest,r,d.Route);
            var panes = Panes(rest);
            RunSettings(panes,r); RunMeasure(panes,r,d);
            RunNoteBox(rest,demo ? null : RunNote.Home(r.Folder));
            var tool = PoweredBy(false); tool.HorizontalAlignment = HorizontalAlignment.Right; tool.Margin = new Thickness(0,16,0,0); rest.Children.Add(tool);
        });
    }
    FrameworkElement RunFacts(BenchRecord r,List<BenchRecord> runs,RunDetail d) {
        var last = BenchHistory.Comparable(runs,r).FirstOrDefault(); var all = r.Rendered;
        var facts = new List<Fact> { new Fact { Label = T("perfRendered"), Parts = new[]{ Rate(r.Rendered.Fps), FpsUnit }, More = FlowWords(r.Flow), Note = SinceLast(r,last), Tip = last == null ? null : SaidOf(last) } };
        if (r.Generating) facts.Add(new Fact { Label = T("perfDisplayed"), Parts = new[]{ Rate(r.Displayed), FpsUnit }, Note = ShownBesideWords(r) });
        if (r.Paced) {
            var pace = d == null ? null : d.Pacing;
            if (pace != null) facts.Add(new Fact { Label = T("perfPacing"), Parts = new[]{ T("percent",pace.Percent) }, Tone = pace.Even ? null : "Amber", Note = PaceGaps(pace), Tip = PaceTip(pace) });
        }
        facts.Add(new Fact { Label = T("benchLow1"), Parts = new[]{ Rate(all.Low1), FpsUnit }, Note = all.Low01.HasValue ? T("perfLow01",Rate(all.Low01)) : null });
        if (all.Over100.HasValue && !r.Generating) facts.Add(new Fact { Label = T("perfSlow"), Parts = new[]{ Whole(all.Over100.Value), "" }, Note = all.Worst.HasValue ? T("perfLongest",Ms(all.Worst.Value)) : null });
        return FactRow(facts.ToArray());
    }
    FrameworkElement FactRow(params Fact[] facts) {
        var row = (PaneRow)Facts(facts);
        if (perfWide) return row;
        TextElement.SetFontFamily(row,Theme.Text);
        double widest = 0;
        foreach (UIElement fact in row.Children) { fact.Measure(new Size(Double.PositiveInfinity,Double.PositiveInfinity)); widest = Math.Max(widest,fact.DesiredSize.Width); }
        row.Gap = 16; row.Least = Math.Min(row.Least,Math.Ceiling(widest));
        return row;
    }
    string PaceGaps(BenchPacing pace) {
        string least = pace.Gaps.Min().ToString("0.0",locale.Culture), most = pace.Gaps.Max().ToString("0.0",locale.Culture);
        return least == most ? null : T("perfGaps",least,most);
    }
    string PaceTip(BenchPacing pace) {
        string said = String.Join(Comma,new[]{ PaceGaps(pace), pace.Stuck >= 1 ? T("perfStuck",T("percent",pace.Stuck.ToString("0",locale.Culture))) : null }.Where(s => s != null));
        return said.Length == 0 ? null : said;
    }
    string SinceLast(BenchRecord r,BenchRecord last) {
        if (last == null) return null;
        double change = BenchHistory.Change(last.Rendered.Fps.Value,r.Rendered.Fps.Value);
        return Math.Abs(change) < NoiseOf(r) ? T("perfSameAs") : T("perfSince",Signed(change));
    }
    IEnumerable<string> RunWarnings(BenchRecord r,RunDetail d) {
        if (r.PrepIncomplete) yield return T("perfUnreadyLine");
        else if (d.Compiled > 0) yield return T("perfMade",Whole(d.Compiled.Value));
        if (!r.Complete) yield break;
        if (r.Setting(BenchState.Diagnostics) == "on") yield return T("perfTraced");
        if (r.Setting(BenchState.OwnShaders) == "off") yield return T("perfOursPaused");
        if (r.Setting("driver_cache") == "emptied") yield return T("perfDriverCache");
        if ((r.Setting("frame_generation") ?? "off") != "off" && r.Generated < 1) yield return T("perfNoneGenerated");
        if (r.Background > Benchmark.BackgroundLimit) yield return T("benchPcBusy",r.Background.Value.ToString("0",locale.Culture));
        else if (r.Driver > Benchmark.DriverWarmCores) yield return T("benchDriverBusy",r.Driver.Value.ToString("0.0",locale.Culture));
    }
    void Stopped(StackPanel body,BenchRecord r,RunDetail d) {
        var words = StopOf(d.Result ?? (r.Failure == null ? null : new Benchmark.Result { Failure = r.Failure, FailureCause = r.FailureCause }));
        body.Children.Add(Warning(words.Title,words.Report ? T("reportIssue") : null,delegate { ShowReport(null,true); },null,words.Soft ? "Amber" : "Danger"));
        var more = new StackPanel { Margin = new Thickness(0,0,0,20) };
        foreach (string line in new[]{ words.Saw, words.What }) if (line != null) { var t = Words(line,14,22,P("Ink"),400,true); t.Margin = new Thickness(0,0,0,4); more.Children.Add(t); }
        var facts = new List<string>();
        if (words.Code != null) facts.Add(T("benchStopCode",words.Code));
        if (r.Duration.HasValue) facts.Add(T("perfAfter",Length(r.Duration.Value)));
        if (facts.Count > 0) more.Children.Add(Words(Cap(String.Join(Comma,facts)),13,20,P("Faint"),400,true));
        if (more.Children.Count > 0) body.Children.Add(more);
    }

    void FrameTimes(StackPanel body,BenchRecord r,RunDetail d) {
        var result = d.Result;
        if (result == null || !result.Zones.Any(z => z != null)) return;
        FrameworkElement end = null;
        var o = result.Overall == null ? null : result.Overall.Seen;
        if (o != null && o.Over100 > 0) end = Words(T("perfSlowLine",Whole(o.Over100),Ms(o.Worst)),13,20,P(o.Worst >= 1000 ? "Amber" : "Muted"));
        var pane = Pane(body,T("benchFrameTimes"),end);
        if (!r.Complete) { var part = Words(T("benchZonesBefore"),13,20,P("Muted"),400,true); part.Margin = new Thickness(0,-4,0,12); pane.Children.Add(part); }
        var zones = FlownOf(r,result);
        var curves = zones.Select(n => n <= result.Series.Count ? result.Series[n - 1] : null).ToList();
        double typical = o != null ? o.P50 : result.Zones.Where(z => z != null).Average(z => z.Seen.P50), slow = o != null ? o.P99 : result.Zones.Where(z => z != null).Max(z => z.Seen.P99);
        var chart = new ZoneChart(ChartBrushes(),curves,typical,slow);
        AutomationProperties.SetName(chart,T("benchFrameTimes"));
        var layer = new Canvas { IsHitTestVisible = false };
        var bubble = ChartBubble(layer);
        chart.Shown = (zone,part,ms,x) => {
            if (zone < 0) { bubble.Visibility = Visibility.Collapsed; return; }
            var lines = new StackPanel();
            lines.Children.Add(Words(Ms(ms),13,18,P("Ink"),600));
            lines.Children.Add(Words(T("perfInto",ZoneName(d.Route,zones[zone]),Length(part * Benchmark.Seconds(d.Route,zones[zone]))),12.5,18,P("Muted")));
            bubble.Child = lines;
            PlaceBubble(bubble,layer.ActualWidth,x,8);
        };
        var both = new Grid(); both.Children.Add(chart); both.Children.Add(layer);
        pane.Children.Add(both);
        var names = new ZoneCells { Rows = 2 }; names.Margin = new Thickness(0,10,0,0);
        foreach (int n in zones) {
            var z = result.Zones[n - 1] == null ? null : result.Zones[n - 1].Seen;
            var cell = new StackPanel();
            var name = Words(ZoneName(d.Route,n),13,17,P("Muted"),400,true); name.VerticalAlignment = VerticalAlignment.Top; names.Children.Add(name);
            var rate = Words(z == null ? T("perfNotMeasured") : Rate(z.Fps),z == null ? 12.5 : 14,20,P(z == null ? "Faint" : "Ink"),400,z == null);
            if (z != null) rate.FontFamily = Mono;
            cell.Children.Add(rate);
            if (z != null && z.HasLow1) cell.Children.Add(Words(T("perfLow1Of",Rate(z.Low1)),12.5,17,P("Faint"),400,true));
            AutomationProperties.SetName(cell,ZoneName(d.Route,n) + Comma + (z == null ? T("perfNotMeasured") : T("perfFps",Rate(z.Fps))));
            names.Children.Add(cell);
        }
        pane.Children.Add(names);
        if (result.FpsOfZones.HasValue && !r.Complete) return;
        if (o == null) return;
        var bound = HeldWords(result);
        if (bound != null) { var line = Words(bound,13,20,P("Muted"),400,true); line.Margin = new Thickness(0,14,0,0); pane.Children.Add(line); }
    }
    static List<int> FlownOf(BenchRecord r,Benchmark.Result result) {
        var asked = r.Asked;
        return Enumerable.Range(1,result.Zones.Count).Where(n => asked == null || asked.Contains(n) || result.Zones[n - 1] != null).ToList();
    }
    string HeldWords(Benchmark.Result result) {
        var o = result.Overall;
        string why = result.Metrics == null ? "unknown" : result.Metrics.Bound, held = null;
        if (why == "gpu" || why == "cpu") held = T("perfHeld",why.ToUpperInvariant());
        else if (why == "vram" || why == "ram") held = T("perfHeldMemory",why.ToUpperInvariant());
        else if (why == "frame_cap") held = T("perfHeldLimit");
        if (o.GpuBusy == null || o.Extra >= 1) return held;
        string card = T("perfTimes","GPU " + Ms(o.GpuBusy.P50));
        return held == null ? card : held + Period + card;
    }

    void RunSettings(Panel panes,BenchRecord r) {
        if (r.Settings == null) return;
        var pane = Pane(panes,T("benchHistorySettings"));
        var pairs = new List<string>();
        foreach (string key in new[]{ "upscaler", "dlss_preset", "frame_generation", "middle_image", "neural_rendering", "ray_tracing", "dlss_rr", "fsr_rr", "texture_budget", "stream_budget", "card_budget", "pipeline_workers", "resolution", "reflex", "frame_rate_cap", "console" }) {
            if (key == "neural_rendering" && r.Setting(key) != "on" || key == "frame_rate_cap" && (r.Setting(key) ?? "0") == "0") continue;
            string value = r.Setting(key);
            if (BenchHistory.WhenSaid.Contains(key) && (value ?? "0") == "0") continue;
            if (BenchHistory.Late.Contains(key) && (value == null || value == "default" || value == "game" || value == "False" || value == "false")) continue;
            pairs.Add(key == "reflex" ? LatencyName(r) : SettingName(key)); pairs.Add(SettingWords(r,key));
        }
        Pairs(pane,PairWidth,pairs.ToArray());
    }
    double PairWidth { get { return locale.Code == "de" || locale.Code == "ru" || locale.Code == "pl" ? 190 : 160; } }
    void RunMeasure(Panel panes,BenchRecord r,RunDetail d) {
        var pane = Pane(panes,T("perfMeasure"));
        var result = d.Result;
        var pairs = new List<string>();
        Action<string,string> pair = (name,value) => { if (!String.IsNullOrEmpty(value)) { pairs.Add(name); pairs.Add(value); } };
        pair(T("benchSet_route"),RouteWords(r,d.Route));
        string standard = demo ? null : Benchmark.RecordedStandard(SessionFolder(r.Folder));
        if (standard != null) pair(T("benchModeHead"),T("benchMode_" + standard));
        if (r.Warm) pair(T("benchWarm"),T("benchYes"));
        if (r.Setting("pure") == "True" || r.Setting("pure") == "true") pair(T("benchPure"),T("benchYes"));
        if (r.Setting("save") != null && r.Setting("save") != "bundled") pair(T("benchSet_save"),SettingWords(r,"save"));
        pair(SettingName(BenchState.ByHand),r.Setting(BenchState.ByHand));
        if (r.Duration.HasValue && r.Complete) pair(T("benchDurationHead"),Length(r.Duration.Value));
        pair(T("benchVersion"),r.Version == null ? null : r.Version + (r.Setting("engine") == null ? "" : Comma + SettingWords(r,"engine")));
        pair(T("benchSet_gpu"),r.Setting("gpu") == null ? null : CardName(r.Setting("gpu")) + (DriverOf(r) == null ? "" : Comma + DriverOf(r)));
        var e = result != null && result.Environment != null ? result.Environment : r.Environment;
        if (e != null && e.CoreMedian.HasValue) pair(T("perfClock"),T("gigahertz",(e.CoreMedian.Value / 1000.0).ToString("0.00",locale.Culture)));
        var m = result == null ? null : result.Metrics;
        if (m != null && m.Value("used_peak_mb").HasValue) pair(T("perfPeak"),m.Value("card_total_mb") > 0 ? T("perfOf",Gb(m.Value("used_peak_mb").Value),Gb(m.Value("card_total_mb").Value)) : Gb(m.Value("used_peak_mb").Value));
        if (m != null && m.Value("paced_share").HasValue) pair(T("perfPaced"),T("perfPacedValue",T("percent",m.Value("paced_share").Value.ToString(locale.Culture))));
        if (r.Background.HasValue) pair(T("perfOthers"),T("perfOthersValue",T("percent",r.Background.Value.ToString("0",locale.Culture))));
        if (e != null && e.Plan != null) pair(T("benchEnvPlan"),T("benchEnvPlan_" + e.Plan));
        Pairs(pane,PairWidth,pairs.ToArray());
    }
    static string SessionFolder(string folder) { int round; return Benchmark.SessionOf(folder,out round) ?? folder; }
    string RouteWords(BenchRecord r,BenchRoute route) {
        route = route ?? Benchmark.Builtin;
        var offered = OfferedRoutes();
        int at = offered.FindIndex(x => x.Name == route.Name);
        return RouteLabel(route,Math.Max(0,at)) + (route.Builtin && r.Asked == null ? "" : Comma + ZonesWords(r));
    }
    string SummaryHead(BenchRecord r) {
        string setup = SetupWords(r,SetupVaries), engine = r.Setting("engine"), driver = DriverOf(r);
        return ProductNames.Product + (r.Version == null ? "" : " " + r.Version) + (engine == null || engine == r.Version ? "" : " (" + SettingWords(r,"engine") + ")") + (setup.Length > 0 ? Comma + setup : "")
            + (driver == null ? "" : Comma + T("benchSet_gpu_driver") + " " + driver) + (r.Warm ? Comma + T("benchWarm") : "");
    }
    string BenchSummary(RunDetail d,BenchRecord r) {
        var o = d.Result.Overall.Seen;
        var figures = new List<string> { T("perfRendered") + " " + RenderedWords(o.Fps,d.Result.Overall.Extra) };
        if (r.Generating) figures.Add(T("perfDisplayed") + " " + T("perfFps",Rate(r.Displayed)));
        if (o.HasLow1) figures.Add(T("benchLow1") + " " + T("perfFps",Rate(o.Low1)));
        if (o.Low01.HasValue) figures.Add(T("perfLow01Name") + " " + T("perfFps",Rate(o.Low01)));
        figures.Add("p95 " + Ms(o.P95)); figures.Add("p99 " + Ms(o.P99)); figures.Add(T("perfSlow") + " " + Whole(o.Over100)); figures.Add(T("perfLongestName") + " " + Ms(o.Worst));
        var zones = FlownOf(r,d.Result).Select(n => ZoneName(d.Route,n) + " " + (d.Result.Zones[n - 1] == null ? T("perfNotMeasured") : Rate(d.Result.Zones[n - 1].Seen.Fps)));
        var lines = new[]{ SummaryHead(r), String.Join(Comma,figures), String.Join(Comma,zones), HeldWords(d.Result), d.Pacing == null ? null : T("perfPacing") + " " + T("percent",d.Pacing.Percent) };
        return String.Join(Environment.NewLine,lines.Where(l => l != null));
    }
    void CopyRun(BenchRecord r) {
        Behind(() => DetailOf(r.Folder),d => {
            if (d.Result == null || d.Result.Overall == null) return;
            CopyText(BenchSummary(d,r));
        });
    }
}

internal sealed class ZoneCells : Panel {
    internal double Axis = ZoneChart.Axis;
    internal int Rows = 1;
    double[] heights;
    int Zones { get { return Math.Max(1,InternalChildren.Count / Rows); } }
    protected override Size MeasureOverride(Size available) {
        double width = Double.IsInfinity(available.Width) ? 120 : ZoneChart.Slice(available.Width,Zones,Axis);
        heights = new double[Rows];
        for (int i = 0; i < InternalChildren.Count; i++) {
            InternalChildren[i].Measure(new Size(width,Double.PositiveInfinity));
            heights[i % Rows] = Math.Max(heights[i % Rows],InternalChildren[i].DesiredSize.Height);
        }
        return new Size(Double.IsInfinity(available.Width) ? width * Zones : available.Width,heights.Sum());
    }
    protected override Size ArrangeOverride(Size final) {
        double width = ZoneChart.Slice(final.Width,Zones,Axis);
        for (int i = 0; i < InternalChildren.Count; i++)
            InternalChildren[i].Arrange(new Rect(i / Rows * (width + ZoneChart.Between),heights.Take(i % Rows).Sum(),width,heights[i % Rows]));
        return final;
    }
}
}
