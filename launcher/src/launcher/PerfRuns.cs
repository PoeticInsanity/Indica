// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    const int RunsAtFirst = 30, TrendMost = 40;
    static readonly string[] TrendKeys = BenchHistory.Compared.Where(k => k != "engine" && k != "gpu_driver" && k != "save" && k != "save_sha256" && k != "pure").ToArray();
    readonly List<string> perfTicked = new List<string>();
    bool perfAll, perfFailed;

    static string TrendKey(BenchRecord r) { return String.Join("|",TrendKeys.Select(k => r.Setting(k) ?? "").Concat(new[]{ r.Setting("frame_generator") ?? "" })); }

    void RunsView(StackPanel body,GameEntry g) {
        RunningCard(body);
        if (nextRun != null && nextRun.Game == g) body.Children.Add(Warning(T("perfNext"),T("cancel"),delegate { DropNextRun(); PerfDraw(); },null,"Teal"));
        if (perfRuns == null) return;
        if (perfRuns.Count == 0) {
            if (perfCard != null) return;
            body.Children.Add(Nothing(T("perfNoRuns"),T("perfNoRunsLine"),BenchButton(g),DocsButton("benchmark")));
            return;
        }
        Trend(body);
        RunsTable(body,g);
    }
    FrameworkElement RunsMenu() {
        return MoreMenu(() => new[]{
            new MenuEntry("download",T("benchHistoryExport"),ExportRuns) { Off = perfRuns == null || perfRuns.Count == 0 ? T("perfNoRuns") : null },
            new MenuEntry("folder-open",T("perfFolder"),delegate { if (!demo) Reveal(Benchmark.Runs(home)); }) { Off = perfRuns == null || perfRuns.Count == 0 ? T("perfNoRuns") : null },
            new MenuEntry("file-text",T("docsGuide"),delegate { OpenGuide(GuidePath("benchmark")); }) });
    }
    void ExportRuns() {
        if (demo) return;
        try {
            string path = Path.Combine(Benchmark.Runs(home),"history.csv");
            Files.WriteAtomic(path,BenchHistory.Csv(perfRuns));
            Say(T("benchHistoryExported"),"Ok",T("perfShow"),delegate { Reveal(Benchmark.Runs(home)); });
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; Toast(T("benchHistoryExport"),locale.Error(e),"error"); }
    }

    void Trend(StackPanel body) {
        var done = perfRuns.Where(r => r.Complete).OrderBy(r => r.At).ToList();
        done = done.Skip(Math.Max(0,done.Count - TrendMost)).ToList();
        var kinds = done.Select(TrendKey).ToList();
        int newest = kinds.FindLastIndex(k => kinds.Count(x => x == k) > 1);
        if (newest < 0) return;
        string kind = kinds[newest];
        var dots = done.Select((r,i) => new TrendChart.Dot { Rate = r.Rendered.Fps.Value, Low = r.Rendered.Low1, Joined = kinds[i] == kind, Version = r.Version, Said = SaidOf(r), Run = r }).ToList();

        var legend = new StackPanel { Orientation = Orientation.Horizontal };
        var varied = Varied(done);
        legend.Children.Add(new Border { Width = 14, Height = 2, Background = P("AccentLine"), VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0,0,8,0) });
        legend.Children.Add(Words(SetupWords(done[newest],varied),13,20,P("Muted")));
        if (dots.Any(d => !d.Joined)) {
            var dot = Theme.Dot(P("Faint"),5); dot.VerticalAlignment = VerticalAlignment.Center; dot.Margin = new Thickness(18,0,8,0); legend.Children.Add(dot);
            legend.Children.Add(Words(T("perfOtherSettings"),13,20,P("Muted")));
        }
        var pane = Pane(body,T("benchTrend"),legend);
        var chart = new TrendChart(ChartBrushes(),dots,T("perfRendered"),T("benchLow1"));
        AutomationProperties.SetName(chart,T("benchTrend"));
        var layer = new Canvas { IsHitTestVisible = false };
        var bubble = ChartBubble(layer);
        chart.Shown = (i,at) => {
            if (i < 0) { bubble.Visibility = Visibility.Collapsed; return; }
            var r = done[i];
            var lines = new StackPanel();
            lines.Children.Add(Words(When(r.At) + (r.Version == null ? "" : Comma + r.Version),13,18,P("Ink"),600));
            var setup = Words(SetupWords(r,varied),12.5,18,P("Muted")); setup.Margin = new Thickness(0,0,0,4); lines.Children.Add(setup);
            lines.Children.Add(BubbleLine(Rate(r.Rendered.Fps),T("benchRendered"),P(dots[i].Joined ? "AccentLine" : "Faint")));
            if (r.Flow.HasValue && FlowShown) lines.Children.Add(BubbleLine(FlowRate(r.Flow),T("perfFlowHead"),null));
            if (r.Rendered.Low1.HasValue) lines.Children.Add(BubbleLine(Rate(r.Rendered.Low1),T("benchLow1"),P("Muted")));
            if (r.Generating) lines.Children.Add(BubbleLine(Rate(r.Displayed),T("perfDisplayedFps"),null));
            bubble.Child = lines;
            PlaceBubble(bubble,layer.ActualWidth,at.X,Math.Max(0,at.Y - 40));
        };
        chart.Chosen = i => PerfGo("run",done[i].Folder);
        var both = new Grid(); both.Children.Add(chart); both.Children.Add(layer);
        pane.Children.Add(both);
    }

    sealed class RunColumns { internal double Date, Rendered, Low, Displayed, Flow; internal bool Version, Made, Flows; internal HashSet<string> Varied; }
    RunColumns ColumnsFor(IList<BenchRecord> runs) {
        bool flows = ShowsFlow(runs.Where(r => r.Complete));
        return new RunColumns { Flow = FigureWidth(FlowHead,perfWide ? 96 : 72), Flows = flows, Date = DateWidth(runs.Select(r => r.At),perfWide ? 152 : 112), Rendered = FigureWidth(T("perfRendered"),108), Displayed = FigureWidth(T("perfDisplayed"),perfWide ? 96 : 72), Low = FigureWidth(T("benchLow1"),perfWide ? 84 : 64), Version = perfWide, Made = (perfWide || !flows) && runs.Any(r => r.Complete && r.Generating), Varied = Varied(runs) };
    }
    KitTable RunTable(RunColumns c) {
        var columns = new List<KitColumn> { new KitColumn(T("benchHistoryWhen"),c.Date), new KitColumn(T("benchHistorySettings")) };
        if (c.Version) columns.Add(new KitColumn(T("benchVersion"),88));
        columns.Add(new KitColumn(T("perfRendered"),c.Rendered) { Figures = true });
        if (c.Flows) columns.Add(new KitColumn(FlowHead,c.Flow) { Figures = true });
        if (c.Made) columns.Add(new KitColumn(T("perfDisplayed"),c.Displayed) { Figures = true });
        columns.Add(new KitColumn(T("benchLow1"),c.Low) { Figures = true });
        return Table(columns.ToArray());
    }
    FrameworkElement MeasuredCell(BenchRecord r) {
        string tone, trouble = Trouble(r,out tone);
        var figure = Words(r.Complete ? Rate(r.Rendered.Fps) : trouble,r.Complete ? 13 : 13.5,18,P(r.Complete ? "Ink" : tone));
        if (r.Complete) figure.FontFamily = Mono;
        if (!r.Complete || trouble == null) return figure;
        var mark = Icons.Draw("triangle-exclamation-point",14,P(tone)); mark.Margin = new Thickness(0,0,6,0); mark.VerticalAlignment = VerticalAlignment.Center;
        var both = new StackPanel { Orientation = Orientation.Horizontal, Background = Brushes.Transparent, ToolTip = trouble };
        both.Children.Add(mark); both.Children.Add(figure);
        return both;
    }
    object[] RunCells(BenchRecord r,RunColumns c,object when,string setup,bool noted) {
        string note = noted && r.Note != null ? RunNote.OneLine(r.Note) : null;
        var said = new[]{ setup, note }.Where(s => !String.IsNullOrEmpty(s)).ToList();
        var words = Words("",13.5,18,P("Muted")); words.TextTrimming = TextTrimming.CharacterEllipsis;
        foreach (string part in said) words.Inlines.Add(new Run((words.Inlines.Count > 0 ? "   " : "") + part) { Foreground = P(part == note ? "Faint" : "Muted") });
        if (said.Count > 0) words.ToolTip = String.Join(Environment.NewLine,said);
        var cells = new List<object> { when, words };
        if (c.Version) cells.Add(r.Version ?? "");
        cells.Add(MeasuredCell(r));
        if (c.Flows) cells.Add(r.Complete && r.Flow.HasValue ? FlowRate(r.Flow) : "");
        if (c.Made) cells.Add(r.Complete && r.Generating ? Rate(r.Displayed) : "");
        cells.Add(r.Complete ? Rate(r.Rendered.Low1) : "");
        return cells.ToArray();
    }
    FrameworkElement Inner(string words) { return new Border { Padding = new Thickness(16,0,0,0), Child = Words(words,13.5,18,P("Ink")) }; }
    KitRow RunLine(KitTable table,BenchRecord r,RunColumns c,object when,string setup,bool noted) {
        var row = table.Add(RunCells(r,c,when,setup,noted));
        string said = SaidOf(r);
        row.Tag = r;
        row.Act = delegate { PerfGo("run",r.Folder); };
        row.Menu = () => new[]{
            new MenuEntry("git-compare-arrows",T("perfCompareWith"),delegate { CompareWith(r); }) { Off = r.Complete ? null : T("benchCompareOnlyComplete") },
            new MenuEntry("folder-open",T("benchOpenFolder"),delegate { if (!demo) Reveal(r.Folder); }) };
        AutomationProperties.SetName(row.Host,said);
        if (row.Box != null) {
            AutomationProperties.SetName(row.Box,T("benchCompareTick") + Comma + said);
            row.Box.IsEnabled = r.Complete; row.Ticked = perfTicked.Contains(r.Folder);
            row.Box.ToolTip = r.Complete ? null : T("benchCompareOnlyComplete"); ToolTipService.SetShowOnDisabled(row.Box,true);
        }
        return row;
    }
    void CompareWith(BenchRecord r) {
        var before = Before(perfRuns ?? new List<BenchRecord>(),r);
        PerfGo("compare",before == null ? null : before.Folder,r.Folder);
    }

    string GroupWords(BenchGroup group,HashSet<string> varied) {
        string setup = SetupWords(group.First,varied);
        switch (group.Kind) {
            case BenchGroup.Sort.Same: return Ended(T("perfSame",group.Runs.Count,setup));
            case BenchGroup.Sort.Series: return Ended(T("perfSeries",group.Runs.Count,setup));
            case BenchGroup.Sort.Configs: return T("perfConfigs",group.Runs.Count);
            default: return group.First.Sweep.Length > 0 ? T("perfSweep",SweepName(group.First.Sweep),group.Runs.Count) : T("perfConfigs",group.Runs.Count);
        }
    }
    string SweepName(string setting) {
        string known = GameMenu.Text(locale.Code,"title." + setting + ".label") ?? GameMenu.Text(locale.Code,"menu.sw." + setting);
        return known ?? (locale.Strings.ContainsKey("benchSet_" + setting) ? SettingName(setting) : setting);
    }
    static bool Averaged(BenchGroup group) { return group.Kind == BenchGroup.Sort.Same || group.Kind == BenchGroup.Sort.Series; }
    FrameworkElement GroupFigures(BenchGroup group,RunColumns c) {
        var row = new StackPanel { Orientation = Orientation.Horizontal };
        Action<double,string,bool> cells = (width,said,flag) => {
            var cell = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right };
            if (flag) { var mark = Icons.Draw("triangle-exclamation-point",14,P("Amber")); mark.Margin = new Thickness(0,0,6,0); mark.VerticalAlignment = VerticalAlignment.Center; cell.Children.Add(mark); cell.ToolTip = T("perfUnsteady"); }
            var words = Words(said,13,18,P("Ink"),600); words.FontFamily = Mono;
            cell.Children.Add(words);
            row.Children.Add(new Border { MinWidth = width - 12, Margin = new Thickness(12,0,0,0), Child = cell });
        };
        Action<double,double?,double?,bool> figure = (width,mean,spread,flag) => cells(width,mean.HasValue ? Rate(mean) + (spread.HasValue ? " ± " + Rate(spread) : "") : "",flag);
        figure(c.Rendered,group.Mean(r => r.Rendered.Fps),group.Spread(r => r.Rendered.Fps),group.Steady == false);
        if (c.Flows) cells(c.Flow,FlowOf(group) == null ? "" : FlowRate(FlowOf(group)),false);
        if (c.Made) figure(c.Displayed,group.Mean(r => r.Generating ? r.Displayed : null),null,false);
        figure(c.Low,group.Mean(r => r.Rendered.Low1),null,false);
        row.Children.Add(new Border { Width = 38 });
        return row;
    }

    void RunsTable(StackPanel body,GameEntry g) {
        var shown = BenchHistory.Listed(perfRuns,!perfFailed);
        int failed = perfRuns.Count(r => r.Outcome == "interrupted");
        var groups = BenchGroups.Of(shown);
        var c = ColumnsFor(shown);
        var table = RunTable(c); table.Ticks = true; table.Menus = true;
        table.Toggled = row => {
            string folder = ((BenchRecord)row.Tag).Folder;
            perfTicked.Remove(folder);
            if (row.Ticked) perfTicked.Add(folder);
            while (perfTicked.Count > 2) {
                string first = perfTicked[0]; perfTicked.RemoveAt(0);
                foreach (var other in table.Rows.Where(x => ((BenchRecord)x.Tag).Folder == first)) other.Ticked = false;
            }
            TickedBar();
        };
        perfTicked.RemoveAll(folder => !shown.Any(r => r.Folder == folder && r.Complete));
        int drawn = 0; bool more = false;
        foreach (var group in groups) {
            if (!perfAll && drawn >= RunsAtFirst) { more = true; break; }
            drawn += group.Runs.Count;
            var one = group;
            if (group.Kind == BenchGroup.Sort.Single) {
                RunLine(table,group.First,c,When(group.First.At),SetupWords(group.First,c.Varied),true);
                continue;
            }
            var band = table.Group(GroupWords(group,c.Varied),Averaged(group) ? GroupFigures(group,c) : null);
            band.Act = delegate { PerfGo(one.Kind == BenchGroup.Sort.Configs ? "settings" : "group",one.Kind == BenchGroup.Sort.Same ? one.First.Folder : Path.GetDirectoryName(one.First.Folder)); };
            foreach (var r in group.Runs) {
                RunLine(table,r,c,Inner(group.Kind == BenchGroup.Sort.Same ? When(r.At) : T("benchRunName",r.Round)),
                    group.Kind == BenchGroup.Sort.Configs || group.Kind == BenchGroup.Sort.Sweep && r.Sweep.Length == 0 ? SetupWords(r,c.Varied) : group.Kind == BenchGroup.Sort.Sweep ? SweptValue(r) : null,
                    group.Kind == BenchGroup.Sort.Same || r == group.First);
            }
        }
        if (table.Rows.Count > 0) body.Children.Add(table.View);
        var foot = new WrapPanel { Margin = new Thickness(0,10,0,0) };
        if (more) { var older = TextLink(T("perfOlder"),delegate { perfAll = true; PerfDraw(); }); older.Margin = new Thickness(2,0,20,0); foot.Children.Add(older); }
        if (failed > 0) foot.Children.Add(TextLink(T(perfFailed ? "perfHideStopped" : "perfShowStopped",failed),delegate { perfFailed = !perfFailed; PerfDraw(); }));
        if (foot.Children.Count > 0) body.Children.Add(foot);
        TickedBar();
    }
    string SweptValue(BenchRecord r) {
        if (r.Sweep == SwitchKeys.MiddleImage && r.Setting(r.Sweep) != null) return SettingWords(r,r.Sweep);
        string value = r.Setting(r.Sweep) ?? r.Setting(r.Sweep == "dlss_mode" ? "upscaler_mode" : r.Sweep == "dlss_nr" ? "neural_rendering" : r.Sweep);
        return value == null ? SetupWords(r) : value == "on" || value == "off" ? T(value) : GameMenu.Choice(value,locale.Code);
    }

    void TickedBar() {
        if (perfBar == null) return;
        bool ready = perfAt.View == "runs" && perfTicked.Count == 2;
        if (!ready) { perfBar.Children.Clear(); return; }
        if (perfBar.Children.Count > 0) return;
        var go = Small(Btn(T("perfCompareTwo"),delegate {
            var two = perfTicked.Select(RunAt).Where(r => r != null).OrderBy(r => r.At).ToList();
            perfTicked.Clear();
            if (two.Count == 2) PerfGo("compare",two[0].Folder,two[1].Folder);
        },Materials.Contrast ? "Ghost" : "Button",Icons.Of("git-compare-arrows")));
        var bar = Floating("toast",new Border { Padding = new Thickness(7), Child = go },32);
        perfBar.Children.Add(bar);
        Motion.Come(bar,8,Motion.Ms("bar"));
    }
}
}
