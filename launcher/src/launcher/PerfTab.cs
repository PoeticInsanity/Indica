// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    sealed class PerfPlace {
        internal readonly string View, Folder, Other;
        internal PerfPlace(string view,string folder = null,string other = null) { View = view; Folder = folder; Other = other; }
        internal string Key { get { return View + "|" + Folder + "|" + Other; } }
    }

    const double PerfWideFrom = 900;
    readonly Stack<PerfPlace> perfTrail = new Stack<PerfPlace>();
    PerfPlace perfAt;
    GameEntry perfGame;
    Swap perfHost;
    Grid perfBar;
    FrameworkElement perfPick;
    StackPanel perfBody;
    List<BenchRecord> perfRuns;
    bool perfWide, perfLive;

    bool BenchOffered(GameEntry g) { return demo || Benchmark.Supports(g) && Benchmark.Available; }
    bool LiveOffered(GameEntry g) { return demo ? demoLive != null : playing && playGame == g && bench == null; }
    string[] PerfViews(GameEntry g) {
        var views = new List<string>();
        if (LiveOffered(g)) views.Add("live");
        if (BenchOffered(g)) { views.Add("runs"); views.Add("compare"); }
        views.Add("sessions");
        return views.ToArray();
    }

    FrameworkElement PerformanceTab(GameEntry g) {
        var views = PerfViews(g);
        bool live = views[0] == "live", home = perfAt == null || perfGame != g || perfTrail.Count == 0 && (live && !perfLive || Array.IndexOf(views,perfAt.View) < 0);
        perfGame = g; perfLive = live;
        if (home) { perfTrail.Clear(); perfAt = new PerfPlace(views[0]); }
        var host = new Swap();
        perfHost = host;
        perfBar = new Grid { HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Bottom, Margin = new Thickness(0,0,0,20) };
        host.SizeChanged += delegate { if (perfHost == host && (host.ActualWidth >= PerfWideFrom) != perfWide) PerfDraw(); };
        host.Unloaded += delegate { if (perfHost == host) LeaveLive(); };
        perfWide = view.Width - RailWidth >= PerfWideFrom;
        PerfDraw();
        PerfLoad();
        var tab = new Grid { Background = Brushes.Transparent };
        tab.Children.Add(host); tab.Children.Add(perfBar);
        tab.PreviewMouseDown += (s,e) => { if (e.ChangedButton == MouseButton.XButton1 && perfTrail.Count > 0) { e.Handled = true; Guard(PerfBack); } };
        return tab;
    }
    void PerfDraw(int way = 0) {
        var g = perfGame;
        if (perfHost == null || g == null) return;
        if (perfHost.ActualWidth > 0) perfWide = perfHost.ActualWidth >= PerfWideFrom;
        LeaveLive();
        perfCard = null;
        perfBar.Children.Clear();
        var pick = perfPick; var were = perfBody;
        perfPick = null; perfBody = null;
        if (perfAt.View == "blind") { PerfShow(BlindPage(perfAt.Folder,perfAt.Other),way,null,null); return; }
        blindTry = null;
        var body = perfBody = new StackPanel();
        if (perfTrail.Count == 0) body.Children.Add(perfPick = PerfSwitcher(g));
        PerfSummaryPanel(body,g);
        switch (perfAt.View) {
            case "live": LiveView(body); break;
            case "runs": RunsView(body,g); break;
            case "run": RunView(body,g,perfAt.Folder); break;
            case "group": GroupView(body,g,perfAt.Folder); break;
            case "compare": CompareView(body,g,perfAt.Folder,perfAt.Other); break;
            case "settings": SettingsRunView(body,g,perfAt.Folder); break;
            default: SessionsView(body,g); break;
        }
        PerfShow(TabView(TabKey(g,"performance") + "|" + perfAt.Key,body),way,pick,were);
    }
    void PerfShow(FrameworkElement next,int way,FrameworkElement pick,Panel were) {
        bool held = way != 0 && perfHost.IsKeyboardFocusWithin;
        var side = new Vector(way * Tokens.Number("motion.turn"),0);
        if (way == 0 || tour != null) perfHost.Child = next;
        else if (pick == null || perfPick == null) perfHost.Turn(next,side);
        else {
            var old = perfHost.Over(next);
            if (old != null) {
                pick.Opacity = 0;
                foreach (var part in were.Children.OfType<FrameworkElement>().Where(e => e != pick)) Motion.Leave(part,-side / 2);
                foreach (var part in perfBody.Children.OfType<FrameworkElement>().Where(e => e != perfPick)) Motion.Arrive(part,side);
                foreach (var end in ((Panel)perfPick).Children.OfType<FrameworkElement>().Skip(1)) Motion.Fade(end);
                Motion.After(Motion.Gone,delegate { perfHost.Rid(old); });
            }
        }
        if (held && perfPick != null) { var view = perfPick; Motion.Soon(delegate { var option = Below<RadioButton>(view).FirstOrDefault(r => r.IsChecked == true); if (option != null) option.Focus(); }); }
    }
    FrameworkElement PerfSwitcher(GameEntry g) {
        var views = PerfViews(g);
        FrameworkElement end = null;
        bool empty = perfRuns != null && perfRuns.Count == 0;
        if (perfAt.View == "runs" && !empty) end = Side(BenchButton(g),RunsMenu());
        else if (perfAt.View == "compare") end = SettingsButton(g);
        else if (perfAt.View == "live") end = LiveSpan();
        else if (perfAt.View == "sessions") end = LogButton();
        return Views(T("gameTabPerformance"),views.Select(v => T("perfView_" + v)).ToArray(),Array.IndexOf(views,perfAt.View),i => PerfSwitch(views[i]),end);
    }
    Button BenchButton(GameEntry g) {
        var run = Btn(T("benchRun"),delegate { StartBenchmark(g); },"Button",Icons.Of("gauge"));
        BenchHeld(run);
        tourTargets["bench"] = run;
        return run;
    }
    void BenchHeld(Button button) {
        button.IsEnabled = demo || !working && (warmGame == null || warmGame == bgWarm);
        WhilePlaying(button);
    }
    Button SettingsButton(GameEntry g) {
        var ask = Btn(T("perfTrySettings"),delegate { AskSettings(g); },"Button",Icons.Of("sliders-horizontal"));
        BenchHeld(ask);
        return ask;
    }

    void PerfSwitch(string view) {
        var views = PerfViews(perfGame);
        int way = Array.IndexOf(views,view) < Array.IndexOf(views,perfAt.View) ? -1 : 1;
        perfTrail.Clear(); perfAt = new PerfPlace(view);
        PerfDraw(way);
    }
    void PerfGo(string view,string folder = null,string other = null) {
        perfTrail.Push(perfAt); perfAt = new PerfPlace(view,folder,other);
        PerfDraw(1);
    }
    void PerfStay(string folder,string other) { perfAt = new PerfPlace(perfAt.View,folder,other); PerfDraw(); }
    void PerfBack() {
        if (perfTrail.Count == 0) return;
        perfAt = perfTrail.Pop();
        PerfDraw(-1);
    }
    bool PerfEscape() {
        if (page != "details" || detailsTab != "performance" || perfTrail.Count == 0) return false;
        PerfBack();
        return true;
    }

    void ShowRunning(GameEntry g) { perfTrail.Clear(); perfGame = g; perfAt = new PerfPlace("runs"); }
    void ShowRun(GameEntry g,string view,string folder) { perfRuns = null; OpenPerformance(g,view,folder); }
    void OpenPerformance(GameEntry g,string view,string folder = null,string other = null) {
        perfTrail.Clear();
        perfGame = g;
        bool top = Array.IndexOf(PerfViews(g),view) >= 0;
        perfAt = new PerfPlace(top ? view : "runs",top ? folder : null,top ? other : null);
        if (!top) { perfTrail.Push(perfAt); perfAt = new PerfPlace(view,folder,other); }
        OpenTab(g,"performance");
    }

    static string PerfMark(IEnumerable<BenchRecord> runs) {
        return String.Join("\n",runs.Select(r => r.Folder + "|" + r.Status + "|" + r.Fps + "|" + r.Failure + "|" + r.Note + "|" + r.Sweep + "|" + r.Rounds));
    }
    void PerfLoad() {
        if (!BenchOffered(perfGame)) return;
        string runs = Benchmark.Runs(home);
        if (demo) { PerfTake(DemoRuns()); return; }
        if (SynchronizationContext.Current == null) { PerfTake(BenchHistory.Load(runs)); return; }
        var ui = TaskScheduler.FromCurrentSynchronizationContext();
        Task.Run(() => BenchHistory.Load(runs)).ContinueWith(t => {
            if (t.Status == TaskStatus.RanToCompletion) Guard(delegate { PerfTake(t.Result); });
        },ui);
    }
    void PerfTake(List<BenchRecord> runs) {
        bool same = perfRuns != null && PerfMark(perfRuns) == PerfMark(runs);
        if (same) return;
        perfRuns = runs;
        if (perfHost != null && (perfAt.View == "runs" || perfAt.View == "compare" || perfAt.View == "group")) PerfDraw();
    }
    BenchRecord RunAt(string folder) {
        if (folder == null) return null;
        var known = perfRuns == null ? null : perfRuns.FirstOrDefault(r => String.Equals(r.Folder,folder,StringComparison.OrdinalIgnoreCase));
        return known ?? BenchHistory.Read(folder);
    }

    FrameworkElement MoreMenu(Func<MenuEntry[]> entries) {
        var more = MoreButton(36);
        more.Click += delegate { Guard(delegate { OpenMenu(more,true,entries()); }); };
        return more;
    }
    static StackPanel Side(params UIElement[] parts) {
        var row = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        foreach (var part in parts) {
            if (part == null) continue;
            var e = part as FrameworkElement;
            if (e != null && row.Children.Count > 0) e.Margin = new Thickness(e.Margin.Left + 8,e.Margin.Top,e.Margin.Right,e.Margin.Bottom);
            row.Children.Add(part);
        }
        return row;
    }
    Grid Pairs(Panel parent,double label,params string[] pairs) {
        var grid = new Grid();
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(label) });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        for (int i = 0; i + 1 < pairs.Length; i += 2) {
            if (String.IsNullOrEmpty(pairs[i + 1])) continue;
            int row = grid.RowDefinitions.Count;
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            var name = Words(pairs[i],13.5,18,P("Muted"),400,true); name.Margin = new Thickness(0,0,12,8);
            var value = Words(pairs[i + 1],13.5,18,P("Ink"),400,true); value.Margin = new Thickness(0,0,0,8);
            Grid.SetRow(name,row); Grid.SetRow(value,row); Grid.SetColumn(value,1);
            grid.Children.Add(name); grid.Children.Add(value);
        }
        parent.Children.Add(grid);
        return grid;
    }
    double Widest(IEnumerable<string> words,double size,FontFamily family = null) {
        var face = new Typeface(family ?? Theme.Text,FontStyles.Normal,FontWeights.Medium,FontStretches.Normal);
        return words.Select(w => new FormattedText(w ?? "",CultureInfo.InvariantCulture,FlowDirection.LeftToRight,face,size,Brushes.Black,1.0).WidthIncludingTrailingWhitespace).DefaultIfEmpty(0).Max();
    }
    double FigureWidth(string title,double least,IEnumerable<string> figures = null) {
        return Math.Max(least,Math.Ceiling(Math.Max(Widest(new[]{ title },12.5),figures == null ? 0 : Widest(figures,13,Mono))) + 14);
    }
    double DateWidth(IEnumerable<DateTime> dates,double least) { return Math.Max(least,Math.Ceiling(Widest(dates.Select(When).Distinct().OrderByDescending(w => w.Length).Take(6),13.5)) + 20); }
    double FootWidth(params string[] labels) { return labels.Sum(l => Math.Ceiling(Widest(new[]{ l },14)) + 40) + 8 * (labels.Length - 1) + 56; }
    KitColumn FigureColumn(string title,double least,IEnumerable<string> figures = null) { return new KitColumn(title,FigureWidth(title,least,figures)) { Figures = true }; }
    Button TextLink(string label,Action act) {
        var link = Btn(label,act,"LinkStyle");
        link.Foreground = P("AccentLine"); link.HorizontalAlignment = HorizontalAlignment.Left;
        return link;
    }
}
}
