// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Threading;

namespace Coroq {
internal sealed class LiveGraph : Chart {
    internal const double Axis = 32, LagMs = 1500;
    const double ColumnWidth = 1.5, AheadMs = 2500, FastFrom = 90, FastUntil = 80, Room = 1.25, SlowRoom = 1.35;
    const int FramesPerSecond = 30;

    readonly ContainerVisual window = new ContainerVisual();
    readonly DrawingVisual moving = new DrawingVisual();
    readonly TranslateTransform shift = new TranslateTransform();
    readonly Brush wash;
    readonly double spanMs;
    double[] values = new double[0];
    double first, step, left, right, top = 1000 / 30.0 * Room, pointer = -1;
    bool fast;
    internal Action<double,double,double> Pointed;

    internal LiveGraph(ChartInks inks,double span) : base(inks) {
        spanMs = span;
        var flame = ((SolidColorBrush)inks.Flame).Color;
        wash = new LinearGradientBrush(Color.FromArgb(56,flame.R,flame.G,flame.B),Color.FromArgb(0,flame.R,flame.G,flame.B),90); wash.Freeze();
        moving.Transform = shift;
        window.Children.Add(moving);
        AddVisualChild(window);
    }
    protected override int VisualChildrenCount { get { return 1; } }
    protected override Visual GetVisualChild(int index) { return window; }

    double Wide { get { return Math.Max(0,ActualWidth - Axis); } }
    double[] Marks { get { return fast ? new[]{ 60.0, 120.0 } : new[]{ 30.0, 60.0 }; } }
    double Y(double ms) { return ActualHeight - 1 - Math.Min(ms,top) / top * (ActualHeight - 2); }

    bool Fit(double typical) {
        double rate = typical > 0 ? 1000 / typical : 0, before = top; bool was = fast;
        fast = rate > (fast ? FastUntil : FastFrom);
        double least = 1000 / Marks[0] * Room, wanted = Math.Max(least,typical * SlowRoom);
        if (was != fast || wanted > top || wanted < top * 0.7) top = wanted > least ? Math.Ceiling(wanted / 10) * 10 : least;
        return was != fast || before != top;
    }
    internal void Show(LiveFeed feed,double rightMs,bool slide) {
        shift.BeginAnimation(TranslateTransform.XProperty,null);
        double wide = Wide;
        if (wide < 40 || ActualHeight < 20 || feed.Frames.Count == 0) { moving.RenderOpen().Close(); values = new double[0]; return; }
        if (Fit(feed.Typical)) InvalidateVisual();
        window.Clip = new RectangleGeometry(new Rect(0,0,wide,ActualHeight));
        int across = (int)(wide / ColumnWidth);
        step = spanMs / across; right = rightMs; left = rightMs - spanMs; first = Math.Floor(left / step) * step;
        int count = (int)Math.Min(across + AheadMs / step + 2,Math.Ceiling((feed.Frames[feed.Frames.Count - 1].End - first) / step));
        values = count < 2 ? new double[0] : feed.Columns(first + count * step,count * step,count,feed.Typical * 2);
        double scale = VisualTreeHelper.GetDpi(this).DpiScaleX * TextSize.Over(this);
        var cached = moving.CacheMode as BitmapCache;
        if (cached == null || cached.RenderAtScale != scale) moving.CacheMode = new BitmapCache(scale);
        using (var dc = moving.RenderOpen()) {
            var points = new List<Point>();
            var line = Stroke(Inks.Flame,1.6);
            for (int c = 0; c <= values.Length; c++) {
                if (c < values.Length && !Double.IsNaN(values[c])) { points.Add(new Point((first + (c + 0.5) * step - left) * wide / spanMs,Y(values[c]))); continue; }
                if (points.Count > 1) { dc.DrawGeometry(wash,null,Line(points,ActualHeight)); dc.DrawGeometry(null,line,Line(points,null)); }
                points.Clear();
            }
        }
        if (slide) {
            var move = new DoubleAnimation(0,-AheadMs * wide / spanMs,TimeSpan.FromMilliseconds(AheadMs));
            Timeline.SetDesiredFrameRate(move,FramesPerSecond);
            shift.BeginAnimation(TranslateTransform.XProperty,move);
        }
        Point();
    }
    internal void Rest() { shift.BeginAnimation(TranslateTransform.XProperty,null); }

    protected override void OnRender(DrawingContext dc) {
        dc.DrawRectangle(Brushes.Transparent,null,new Rect(RenderSize));
        var dotted = Stroke(Inks.Faint,1,1,4);
        foreach (double fps in Marks) {
            double y = Whole(Y(1000 / fps));
            var said = Say(fps.ToString("0",Inks.Culture),12,Inks.Faint,true);
            dc.DrawLine(dotted,new Point(0,y),new Point(Wide,y));
            dc.DrawText(said,new Point(ActualWidth - said.Width,y - said.Height / 2));
        }
        if (pointer >= 0) dc.DrawLine(Stroke(Inks.Muted,1),new Point(Whole(pointer),0),new Point(Whole(pointer),ActualHeight));
    }
    void Point() {
        if (Pointed == null) return;
        double at = left + (pointer - shift.X) * spanMs / Math.Max(1,Wide);
        int c = pointer < 0 || step <= 0 ? -1 : (int)Math.Floor((at - first) / step);
        double ms = c >= 0 && c < values.Length ? values[c] : Double.NaN;
        Pointed(ms,Math.Max(0,(right - at - shift.X * spanMs / Math.Max(1,Wide)) / 1000),pointer);
    }
    void Aim(double x) {
        x = x > Wide ? -1 : x;
        if (x == pointer) return;
        pointer = x;
        InvalidateVisual(); Point();
    }
    protected override void OnMouseMove(MouseEventArgs e) { Aim(Math.Max(0,e.GetPosition(this).X)); }
    protected override void OnMouseLeave(MouseEventArgs e) { Aim(-1); }
}

internal sealed class LiveDigits : FrameworkElement {
    readonly Typeface face;
    readonly double size;
    readonly Brush ink;
    readonly CultureInfo culture;
    string said = "";
    double cell, high;

    internal LiveDigits(FontFamily family,double fontSize,Brush color,CultureInfo of) {
        face = new Typeface(family,FontStyles.Normal,FontWeights.Bold,FontStretches.SemiExpanded); size = fontSize; ink = color; culture = of;
    }
    internal void Show(string digits) {
        if (digits == said) return;
        bool wider = digits.Length != said.Length;
        said = digits;
        if (wider) InvalidateMeasure();
        InvalidateVisual();
    }
    FormattedText Glyph(char c) { return new FormattedText(c.ToString(),culture,FlowDirection.LeftToRight,face,size,ink,VisualTreeHelper.GetDpi(this).PixelsPerDip); }
    protected override Size MeasureOverride(Size available) {
        var digits = "0123456789".Select(Glyph).ToList();
        cell = Math.Ceiling(digits.Max(g => g.Width)); high = Math.Ceiling(size * 0.76);
        return new Size(cell * Math.Max(1,said.Length),high);
    }
    protected override void OnRender(DrawingContext dc) {
        double before = 0;
        for (int i = 0; i < said.Length; i++) {
            var glyph = Glyph(said[i]);
            double room = (cell - glyph.Width) / 2;
            if (i == 0) before = room;
            dc.DrawText(glyph,new Point(i * cell + room - before,high - glyph.Baseline));
        }
    }
}

internal sealed partial class Shell {
    const double LiveShort = 60 * 1000, LiveLong = 600 * 1000;
    const int LivePoll = 250, LiveIdle = 1000, LiveWatchSeconds = 2;

    sealed class LiveWord {
        internal readonly TextBlock Host;
        readonly Run figure;
        internal LiveWord(TextBlock host,Run value) { Host = host; figure = value; Host.Visibility = Visibility.Collapsed; }
        internal void Show(string value,Brush ink = null) {
            if ((value ?? "") != figure.Text) { figure.Text = value ?? ""; Host.Visibility = value == null ? Visibility.Collapsed : Visibility.Visible; }
            if (ink != null && figure.Foreground != ink) figure.Foreground = ink;
        }
    }
    sealed class LiveRow {
        internal FrameworkElement[] Cells;
        internal ScaleTransform Fill;
        internal BarFill Bar;
        internal Grid Marked;
        internal TextBlock Figure, Unit;
        internal List<LiveWord> Details = new List<LiveWord>();
    }
    sealed class LivePage {
        internal FrameworkElement Figures;
        internal LiveGraph Graph;
        internal LiveDigits Hero;
        internal TextBlock HeroWord, Beside, BesideWord;
        internal FrameworkElement BesideBox;
        internal LiveWord Limit, Frame, Latency, LatencyEstimated, Low1, Low01, Longest, Hitches;
        internal Decorator Note, Path, Waits;
        internal TextBlock Extra;
        internal WrapPanel Foot;
        internal string Noted, Walked, Footed;
        internal LiveRow Cpu, Gpu, Vram, Ram;
        internal bool Idle, Silent;
    }
    LivePage livePage;
    LiveFeed liveFeed, demoLive;
    LiveReader liveReader;
    DispatcherTimer liveTimer;
    DateTime liveWatched, liveOf;
    bool liveReading, liveLong, demoSilent;

    void LiveView(StackPanel body) {
        if (!demo && (liveFeed == null || liveOf != playStarted)) { liveFeed = new LiveFeed(); liveReader = new LiveReader(home); liveOf = playStarted; }
        var page = new LivePage();
        livePage = page;
        body.Children.Add(LiveTop(page));
        page.Note = new Decorator(); body.Children.Add(page.Note);
        body.Children.Add(LiveParts(page));
        page.Path = new Decorator { Margin = new Thickness(0,20,0,0) }; body.Children.Add(page.Path);
        page.Extra = Words("",13.5,20,P("Muted"),400,true); page.Extra.Margin = new Thickness(0,8,0,0); body.Children.Add(page.Extra);
        page.Foot = new WrapPanel { Margin = new Thickness(0,20,0,0) }; body.Children.Add(page.Foot);
        page.Figures = body;
        page.Waits = new Decorator(); body.Children.Add(page.Waits);
        LiveWaits(demo ? demoSilent : liveReader.Silent);
        LiveShow();
        if (demo) return;
        liveWatched = DateTime.MinValue;
        liveTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(LivePoll) };
        liveTimer.Tick += delegate { Guard(LiveTick); };
        liveTimer.Start();
        LiveTick();
    }
    void LeaveLive() {
        if (liveTimer != null) { liveTimer.Stop(); liveTimer = null; }
        if (livePage == null) return;
        livePage.Graph.Rest(); livePage = null;
        if (liveReader != null) { var reader = liveReader; Task.Run(() => { if (livePage == null) reader.Leave(); }); }
    }
    void LiveTick() {
        var page = livePage;
        if (page == null) return;
        bool seen = IsVisible && WindowState != WindowState.Minimized && !EngineWindow.Hides(new WindowInteropHelper(this).Handle);
        if (seen == page.Idle) {
            page.Idle = !seen;
            liveTimer.Interval = TimeSpan.FromMilliseconds(seen ? LivePoll : LiveIdle);
            liveWatched = DateTime.MinValue;
            if (!seen) { page.Graph.Rest(); var reader = liveReader; Task.Run(() => reader.Leave()); }
        }
        if (!seen || liveReading || SynchronizationContext.Current == null) return;
        bool tell = (DateTime.UtcNow - liveWatched).TotalSeconds >= LiveWatchSeconds;
        if (tell) liveWatched = DateTime.UtcNow;
        liveReading = true;
        var from = liveReader; var feed = liveFeed;
        Task.Run(() => { if (tell) from.Watch(); return from.Read(); }).ContinueWith(t => {
            liveReading = false;
            if (livePage != page || page.Idle || t.Status != TaskStatus.RanToCompletion) return;
            if (feed.Take(t.Result)) Guard(LiveShow); else if (feed.Now == null) LiveWaits(from.Silent); else LiveAge();
        },TaskScheduler.FromCurrentSynchronizationContext());
    }
    void LiveWaits(bool silent) {
        var page = livePage;
        if (page.Waits.Child != null && page.Silent == silent) return;
        page.Silent = silent;
        page.Waits.Child = silent ? Nothing(T("perfLiveSilent"),T("perfLiveInGame",CycleKeyName(demo ? OverlayKey.F9 : OverlayKey.LoadCycle(home)))) : Nothing(T("perfLiveWaits"));
    }
    static double LiveNow { get { return (CliExtras.Clock() - new DateTime(1970,1,1,0,0,0,DateTimeKind.Utc)).TotalMilliseconds; } }
    void LiveAge() {
        var f = liveFeed.Now;
        double wanted = f != null && LiveNow - f.At > LiveFeed.StaleMs ? 0.45 : 1;
        if (livePage.Path.Opacity == wanted) return;
        foreach (var part in ((Panel)livePage.Figures).Children.OfType<FrameworkElement>().Skip(1)) part.Opacity = wanted;
    }

    TextBlock LiveText(double size,double line) { var t = Words("",size,line,P("Muted")); t.Margin = new Thickness(0,0,20,0); return t; }
    LiveWord LiveSaid(Panel parent,string before,string after,double size = 13.5,double line = 22) {
        var host = LiveText(size,line);
        var figure = new Run("") { FontFamily = Mono, FontWeight = FontWeights.SemiBold, Foreground = P("Ink") };
        if (before != null) host.Inlines.Add(new Run(before + " "));
        host.Inlines.Add(figure);
        if (after != null) host.Inlines.Add(new Run(" " + after));
        parent.Children.Add(host);
        return new LiveWord(host,figure);
    }
    FrameworkElement LiveTop(LivePage page) {
        var top = new Grid();
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto, MinWidth = perfWide ? 250 : 200 });
        top.ColumnDefinitions.Add(new ColumnDefinition());
        var hero = new StackPanel { Margin = new Thickness(0,0,28,0) };
        page.Hero = new LiveDigits(Display,perfWide ? 96 : 76,P("Ink"),locale.Culture);
        var unit = Words(FpsUnit,13,18,P("Muted")); unit.VerticalAlignment = VerticalAlignment.Bottom; unit.Margin = new Thickness(8,0,0,-3);
        page.HeroWord = Words("",13,18,P("Muted")); page.HeroWord.VerticalAlignment = VerticalAlignment.Bottom; page.HeroWord.Margin = new Thickness(6,0,0,-3);
        page.HeroWord.Visibility = Visibility.Collapsed;
        var figure = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0,2,0,14) };
        figure.Children.Add(page.Hero); figure.Children.Add(unit); figure.Children.Add(page.HeroWord); hero.Children.Add(figure);
        page.Beside = Headline("",28,32,P("Ink")); page.BesideWord = Words("",14,20,P("Muted")); page.BesideWord.VerticalAlignment = VerticalAlignment.Bottom; page.BesideWord.Margin = new Thickness(8,0,0,3);
        var beside = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0,0,0,6) };
        beside.Children.Add(page.Beside); beside.Children.Add(page.BesideWord); hero.Children.Add(beside);
        page.BesideBox = beside;
        var more = new StackPanel(); hero.Children.Add(more);
        page.Limit = LiveSaid(more,M("panel.capped"),null); page.Frame = LiveSaid(more,M("panel.frame"),MsUnit);
        page.Latency = LiveSaid(more,M("panel.latency"),MsUnit); page.LatencyEstimated = LiveSaid(more,M("panel.latency_estimated"),MsUnit);
        top.Children.Add(hero);

        var right = new StackPanel();
        page.Graph = new LiveGraph(ChartBrushes(),liveLong ? LiveLong : LiveShort) { Height = Math.Max(150,Math.Min(380,view.Height - 560)) };
        AutomationProperties.SetName(page.Graph,T("benchFrameTimes"));
        page.Graph.SizeChanged += delegate { if (livePage == page) LiveDraw(false); };
        var layer = new Canvas { IsHitTestVisible = false };
        var bubble = ChartBubble(layer);
        var ms = Words("",13,18,P("Ink"),600); var ago = Words("",12.5,18,P("Muted"));
        var said = new StackPanel(); said.Children.Add(ms); said.Children.Add(ago); bubble.Child = said;
        page.Graph.Pointed = (value,seconds,x) => {
            if (x < 0 || Double.IsNaN(value)) { bubble.Visibility = Visibility.Collapsed; return; }
            ms.Text = Ms(value); ago.Text = T("perfAgo",Length(seconds));
            PlaceBubble(bubble,layer.ActualWidth,x,8);
        };
        var plot = new Grid(); plot.Children.Add(page.Graph); plot.Children.Add(layer); right.Children.Add(plot);
        var pace = new WrapPanel { Margin = new Thickness(0,10,0,0) };
        page.Low1 = LiveSaid(pace,M("panel.adv.pacing.1"),null); page.Low01 = LiveSaid(pace,M("panel.adv.pacing.2"),null);
        page.Longest = LiveSaid(pace,M("panel.longest"),MsUnit); page.Hitches = LiveSaid(pace,M("panel.hitches"),null);
        right.Children.Add(pace);
        Grid.SetColumn(right,1); top.Children.Add(right);
        return top;
    }
    FrameworkElement LiveParts(LivePage page) {
        var grid = new Grid { Margin = new Thickness(0,20,0,0) };
        foreach (var width in new[]{ GridLength.Auto, new GridLength(perfWide ? 320 : 150), GridLength.Auto, GridLength.Auto, new GridLength(1,GridUnitType.Star) }) grid.ColumnDefinitions.Add(new ColumnDefinition { Width = width });
        grid.ColumnDefinitions[0].MinWidth = 56; grid.ColumnDefinitions[2].MinWidth = 64;
        page.Cpu = LivePart(grid,"CPU",page); page.Gpu = LivePart(grid,"GPU",page); page.Vram = LivePart(grid,M("panel.row.vram"),page); page.Ram = LivePart(grid,M("panel.row.ram"),page);
        return grid;
    }
    LiveRow LivePart(Grid grid,string name,LivePage page) {
        int at = grid.RowDefinitions.Count;
        grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        var row = new LiveRow { Fill = new ScaleTransform(0,1) };
        var title = Words(name,14,20,P("Ink"),500);
        row.Bar = new BarFill(row.Fill,P("Copper"));
        var track = Theme.ClipRound(new Grid { Height = 6, VerticalAlignment = VerticalAlignment.Center },"bar");
        track.Children.Add(new Border { Background = P("Track") }); track.Children.Add(row.Bar);
        row.Marked = new Grid { Height = 14, Visibility = Visibility.Collapsed, IsHitTestVisible = false };
        foreach (int c in new[]{ 0, 1 }) row.Marked.ColumnDefinitions.Add(new ColumnDefinition());
        row.Marked.Children.Add(new Border { Width = 1.5, Background = P("Muted"), HorizontalAlignment = HorizontalAlignment.Right, SnapsToDevicePixels = true });
        var bar = new Grid { Height = 14, VerticalAlignment = VerticalAlignment.Center }; bar.Children.Add(track); bar.Children.Add(row.Marked);
        row.Figure = Words("",15,20,P("Ink"),600); row.Figure.FontFamily = Mono; row.Figure.HorizontalAlignment = HorizontalAlignment.Right; row.Figure.Margin = new Thickness(12,0,0,0);
        row.Unit = Words("",13.5,20,P("Muted")); row.Unit.Margin = new Thickness(6,0,perfWide ? 36 : 20,0);
        var details = new WrapPanel { VerticalAlignment = VerticalAlignment.Center };
        for (int i = 0; i < 4; i++) row.Details.Add(null);
        row.Cells = new FrameworkElement[]{ title, bar, row.Figure, row.Unit, details };
        for (int c = 0; c < row.Cells.Length; c++) {
            var cell = row.Cells[c];
            cell.Margin = new Thickness(cell.Margin.Left,6,cell.Margin.Right,6); if (c != 4) cell.VerticalAlignment = VerticalAlignment.Center;
            cell.Visibility = Visibility.Collapsed;
            Grid.SetRow(cell,at); Grid.SetColumn(cell,c); grid.Children.Add(cell);
        }
        return row;
    }

    string Round(double? v) { return v.HasValue ? Math.Round(v.Value).ToString("0",locale.Culture) : null; }
    string Tenth(double? v) { return v.HasValue ? v.Value.ToString("0.0",locale.Culture) : null; }
    static string Percent(double? v) { return v.HasValue ? Math.Round(v.Value).ToString("0",CultureInfo.InvariantCulture) : null; }
    void LivePartShow(LiveRow row,double? value,double? full,string figure,string unit,Brush ink,Brush bar,double? mark,params string[] details) {
        bool known = value.HasValue;
        foreach (var cell in row.Cells) cell.Visibility = known ? Visibility.Visible : Visibility.Collapsed;
        if (!known) return;
        if (row.Figure.Text != figure) row.Figure.Text = figure;
        if (row.Unit.Text != unit) row.Unit.Text = unit;
        if (row.Figure.Foreground != ink) row.Figure.Foreground = ink;
        row.Bar.Paint = bar;
        double part = full > 0 ? Math.Max(0,Math.Min(1,value.Value / full.Value)) : 0;
        if (Math.Abs(row.Fill.ScaleX - part) > 0.002) Motion.To(row.Fill,ScaleTransform.ScaleXProperty,part,260);
        bool marked = mark > 0 && full > 0 && mark <= full;
        row.Marked.Visibility = marked ? Visibility.Visible : Visibility.Collapsed;
        if (marked) {
            double share = Math.Round(mark.Value / full.Value,3);
            if (row.Marked.ColumnDefinitions[0].Width.Value != share || !row.Marked.ColumnDefinitions[0].Width.IsStar) {
                row.Marked.ColumnDefinitions[0].Width = new GridLength(share,GridUnitType.Star); row.Marked.ColumnDefinitions[1].Width = new GridLength(1 - share,GridUnitType.Star);
            }
        }
        var panel = (Panel)row.Cells[4];
        for (int i = 0; i < row.Details.Count; i++) {
            string name = i * 2 < details.Length ? details[i * 2] : null, said = i * 2 + 1 < details.Length ? details[i * 2 + 1] : null;
            if (row.Details[i] == null || (string)row.Details[i].Host.Tag != name) {
                if (row.Details[i] != null) panel.Children.Remove(row.Details[i].Host);
                row.Details[i] = null;
                if (said == null) continue;
                var word = LiveSaid(panel,name,null,13.5,20); word.Host.Tag = name; row.Details[i] = word;
                panel.Children.Remove(word.Host); panel.Children.Insert(Math.Min(i,panel.Children.Count),word.Host);
            }
            row.Details[i].Show(said);
        }
    }
    void LiveShow() {
        var page = livePage; var feed = demo ? demoLive : liveFeed;
        var f = feed == null ? null : feed.Now;
        bool known = f != null && f.Hero.HasValue;
        foreach (var part in ((Panel)page.Figures).Children.OfType<FrameworkElement>().Skip(1)) { part.Visibility = known == (part != page.Waits) ? Visibility.Visible : Visibility.Collapsed; part.Opacity = 1; }
        if (!known) return;
        page.Hero.Show(Round(f.Hero));
        bool both = f.Generating;
        page.BesideBox.Visibility = both ? Visibility.Visible : Visibility.Collapsed;
        page.HeroWord.Visibility = both ? Visibility.Visible : Visibility.Collapsed;
        if (both) {
            string hero = M(f.LargeRendered ? "panel.rendered" : "panel.displayed");
            page.HeroWord.Text = hero;
            page.Beside.Text = Round(f.LargeRendered ? f.Displayed : f.Rendered);
            page.BesideWord.Text = M(f.LargeRendered ? "panel.displayed" : "panel.rendered");
            AutomationProperties.SetName(page.Hero,T("perfFps",Round(f.Hero)) + " " + hero);
        } else AutomationProperties.SetName(page.Hero,T("perfFps",Round(f.Hero)));
        page.Limit.Show(Round(f.Limit)); page.Frame.Show(Tenth(f.FrameMs));
        string latency = Round(f.Latency); page.Latency.Show(f.LatencyEstimated ? null : latency); page.LatencyEstimated.Show(f.LatencyEstimated ? latency : null);
        page.Low1.Show(Round(f.Low(f.Low1))); page.Low01.Show(Round(f.Low(f.Low01))); page.Longest.Show(Tenth(f.Longest));
        page.Hitches.Show(f.Hitches.HasValue ? Whole(f.Hitches.Value) : null,P(f.Hitches > 0 ? "Amber" : "Ink"));
        LiveNote(page,f);
        Brush ink = P("Ink"), flame = P("AccentLine"), copper = P("Copper"); string load = M("panel.load"), gb = M("panel.memory_unit");
        Func<double?,string> share = v => v.HasValue ? T("percent",Percent(v)) : null;
        Func<double?,double> size = mb => mb.Value / 1024;
        Func<double?,string> total = mb => mb.HasValue ? "/ " + (size(mb) >= 32 || Math.Abs(size(mb) - Math.Round(size(mb))) <= 0.15 ? Round(size(mb)) : Tenth(size(mb))) + " " + gb : gb;
        LivePartShow(page.Cpu,f.CpuMs,f.FullMs,Tenth(f.CpuMs),MsUnit,f.Holds == "cpu" ? flame : ink,f.Holds == "cpu" ? flame : copper,f.TargetMs,load,share(f.CpuLoad),M("panel.busiest"),share(f.CpuBusiest));
        LivePartShow(page.Gpu,f.GpuMs,f.FullMs,Tenth(f.GpuMs),MsUnit,f.Holds == "gpu" ? flame : ink,f.Holds == "gpu" ? flame : copper,f.TargetMs,load,share(f.GpuLoad),
            null,f.GpuTemp.HasValue ? Round(f.GpuTemp) + " °C" : null,null,f.GpuClock.HasValue ? T("gigahertz",(f.GpuClock.Value / 1000).ToString("0.00",locale.Culture)) : null,null,f.GpuPower.HasValue ? T("watts",Round(f.GpuPower)) : null);
        var warm = f.VramLevel == "full" ? P("Danger") : f.VramLevel == "high" ? P("Amber") : null;
        LivePartShow(page.Vram,f.VramUsed,f.VramTotal,f.VramUsed.HasValue ? Tenth(size(f.VramUsed)) : null,total(f.VramTotal),warm ?? ink,warm ?? copper,null,
            f.Uses.SelectMany(u => new[]{ u.Name, Tenth(size(u.Mb)) }).ToArray());
        LivePartShow(page.Ram,f.RamUsed,f.RamTotal,f.RamUsed.HasValue ? Tenth(size(f.RamUsed)) : null,total(f.RamTotal),ink,copper,null,
            ProductNames.Product,f.RamOwn.HasValue ? Tenth(size(f.RamOwn)) + " " + gb : null);
        LivePath(page,f);
        LiveExtra(page,f);
        string foot = String.Join("\n",f.Foot);
        if (foot != page.Footed) {
            page.Footed = foot; page.Foot.Children.Clear();
            foreach (string word in f.Foot) { var t = Words(word,12.5,18,P("Faint")); t.Margin = new Thickness(0,0,18,2); page.Foot.Children.Add(t); }
        }
        LiveDraw(true);
    }
    void LiveDraw(bool slide) {
        var feed = demo ? demoLive : liveFeed;
        if (livePage == null || feed == null || feed.Now == null) return;
        livePage.Graph.Show(feed,demo ? feed.Now.At : LiveNow - LiveGraph.LagMs,slide && !demo && !Motion.Calm);
    }
    void LiveNote(LivePage page,LiveFigures f) {
        string note = f.Note != null && f.ExtraName != null && f.Note.Contains(f.ExtraName) && !FlowShown ? null : f.Note, key = note == null ? null : f.NoteWarns + note;
        if (key == page.Noted) return;
        page.Noted = key;
        if (note == null) { page.Note.Child = null; return; }
        var dot = Theme.Dot(P(f.NoteWarns ? "Amber" : "Copper"),8); dot.Margin = new Thickness(0,6,10,0); dot.VerticalAlignment = VerticalAlignment.Top;
        var row = new DockPanel { Margin = new Thickness(0,18,0,0) }; row.Children.Add(dot); row.Children.Add(Words(note,14,20,P("Ink"),500,true));
        AutomationProperties.SetLiveSetting(row,AutomationLiveSetting.Polite);
        page.Note.Child = row;
    }
    string InUnits(string said) { return said.Replace(" ms"," " + MsUnit).Replace(" Hz"," " + T("displayHz","").Trim()); }
    void LivePath(LivePage page,LiveFigures f) {
        var steps = f.ExtraName == null || FlowShown ? f.Path : f.Path.Where(s => s.Name != f.ExtraName).ToList();
        string key = String.Join("\n",steps.Select(s => s.Value + "\t" + s.Name + "\t" + s.Cost + "\t" + s.Paused));
        if (key == page.Walked) return;
        page.Walked = key;
        var path = new WrapPanel();
        for (int i = 0; i < steps.Count; i++) {
            var name = Words(steps[i].Name,12.5,17,P("Faint"));
            if (steps[i].Cost != null) name.Inlines.Add(new Run("  " + InUnits(steps[i].Cost)) { Foreground = P("Muted") });
            var step = new StackPanel(); step.Children.Add(Words(InUnits(steps[i].Value),14,20,P(steps[i].Paused ? "Faint" : "Ink"),500)); step.Children.Add(name);
            var part = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0,0,14,6) }; part.Children.Add(step);
            if (i + 1 < steps.Count) { var arrow = Icons.Draw("arrow-right",16,P("Faint")); arrow.Margin = new Thickness(14,2,0,0); arrow.VerticalAlignment = VerticalAlignment.Top; part.Children.Add(arrow); }
            path.Children.Add(part);
        }
        page.Path.Child = path;
    }
    void LiveExtra(LivePage page,LiveFigures f) {
        bool on = f.ExtraName != null && FlowShown;
        page.Extra.Visibility = !on ? Visibility.Collapsed : f.ExtraSaid == null ? Visibility.Hidden : Visibility.Visible;
        if (!on || page.Extra.Tag as string == f.ExtraName + "\t" + f.ExtraSaid) return;
        page.Extra.Tag = f.ExtraName + "\t" + f.ExtraSaid;
        page.Extra.Inlines.Clear();
        page.Extra.Inlines.Add(new Run(f.ExtraName + "  ")); page.Extra.Inlines.Add(new Run(f.ExtraSaid ?? "") { Foreground = P("Ink") });
    }
    FrameworkElement LiveSpan() {
        var pick = (FrameworkElement)Segmented(T("perfSpan"),new[]{ T("perfMinutes",1), T("perfMinutes",10) },liveLong ? 1 : 0,i => { liveLong = i == 1; PerfDraw(); });
        pick.VerticalAlignment = VerticalAlignment.Center;
        return pick;
    }
}
}
