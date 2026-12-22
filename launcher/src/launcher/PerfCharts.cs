// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;

namespace Coroq {
internal sealed class ChartInks {
    internal Brush Ink, Muted, Faint, Edge, Flame, Page;
    internal CultureInfo Culture;
}

internal abstract class Chart : FrameworkElement {
    protected readonly ChartInks Inks;
    static readonly Typeface Words = new Typeface(Theme.Text,FontStyles.Normal,FontWeights.Normal,FontStretches.Normal);
    static readonly Typeface Figures = new Typeface(Theme.Mono,FontStyles.Normal,FontWeights.Normal,FontStretches.Normal);

    protected Chart(ChartInks inks) { Inks = inks; SnapsToDevicePixels = true; }
    protected FormattedText Say(string s,double size,Brush ink,bool figures = false) {
        return new FormattedText(s,Inks.Culture,FlowDirection.LeftToRight,figures ? Figures : Words,size,ink,VisualTreeHelper.GetDpi(this).PixelsPerDip);
    }
    protected static Pen Stroke(Brush ink,double thick,params double[] dashes) {
        var pen = new Pen(ink,thick) { LineJoin = PenLineJoin.Round, StartLineCap = PenLineCap.Round, EndLineCap = PenLineCap.Round, DashCap = PenLineCap.Flat };
        if (dashes.Length > 0) pen.DashStyle = new DashStyle(dashes,0);
        pen.Freeze();
        return pen;
    }
    protected double Whole(double at) {
        double scale = VisualTreeHelper.GetDpi(this).DpiScaleX;
        return (Math.Floor(at * scale) + 0.5) / scale;
    }
    protected static Geometry Line(IList<Point> points,double? floor) {
        var shape = new StreamGeometry();
        if (points.Count > 1)
            using (var c = shape.Open()) {
                c.BeginFigure(floor.HasValue ? new Point(points[0].X,floor.Value) : points[0],floor.HasValue,floor.HasValue);
                if (floor.HasValue) c.LineTo(points[0],false,false);
                for (int i = 1; i < points.Count; i++) c.LineTo(points[i],!floor.HasValue,true);
                if (floor.HasValue) c.LineTo(new Point(points[points.Count - 1].X,floor.Value),false,false);
            }
        shape.Freeze();
        return shape;
    }
    internal static double[] Guides(double typicalMs) { return typicalMs > 0 && 1000 / typicalMs > 90 ? new[]{ 60.0, 120.0 } : new[]{ 30.0, 60.0 }; }
}

internal sealed class TrendChart : Chart {
    internal sealed class Dot { internal double Rate; internal double? Low; internal bool Joined; internal string Version, Said; internal object Run; }

    const double Left = 34, Top = 24, Bottom = 8;
    readonly List<Dot> dots;
    readonly string rendered, low;
    readonly double[] ticks;
    double right;
    int at = -1;
    internal Action<int,Point> Shown;
    internal Action<int> Chosen;

    internal TrendChart(ChartInks inks,List<Dot> list,string renderedName,string lowName) : base(inks) {
        dots = list; rendered = renderedName; low = lowName;
        var values = dots.SelectMany(d => new[]{ (double?)d.Rate, d.Low }).Where(v => v.HasValue).Select(v => v.Value).ToList();
        ticks = BenchHistory.Ticks(values.Min(),values.Max());
        Height = 196; Focusable = true; FocusVisualStyle = null;
    }
    protected override AutomationPeer OnCreateAutomationPeer() { return new Peer(this); }
    sealed class Peer : FrameworkElementAutomationPeer {
        internal Peer(TrendChart owner) : base(owner) {}
        protected override AutomationControlType GetAutomationControlTypeCore() { return AutomationControlType.Image; }
    }

    double X(int i) { return Left + 12 + (dots.Count == 1 ? 0 : i * Math.Max(0,ActualWidth - Left - 24 - right) / (dots.Count - 1)); }
    double Y(double v) { double lo = ticks[0], hi = ticks[ticks.Length - 1]; return Top + (hi - v) / (hi - lo) * (ActualHeight - Top - Bottom); }
    internal Point PointOf(int i) { return new Point(X(i),Y(dots[i].Rate)); }

    protected override void OnRender(DrawingContext dc) {
        dc.DrawRectangle(Brushes.Transparent,null,new Rect(RenderSize));
        var last = dots.LastOrDefault(d => d.Joined);
        var names = new[]{ Say(rendered,12.5,Inks.Ink), Say(low,12.5,Inks.Muted) };
        right = Math.Ceiling(names.Max(n => n.Width)) + 14;
        var edge = Materials.Contrast ? Stroke(Inks.Edge,1,1,4) : Stroke(Inks.Edge,1);
        foreach (double v in ticks) {
            double y = Whole(Y(v));
            dc.DrawLine(edge,new Point(Left,y),new Point(ActualWidth - right,y));
            var said = Say(v.ToString("0",Inks.Culture),12,Inks.Faint,true);
            dc.DrawText(said,new Point(Left - 10 - said.Width,y - said.Height / 2));
        }
        double free = Double.NegativeInfinity;
        var dashed = Stroke(Inks.Faint,1,3,4);
        for (int i = 0; i < dots.Count; i++) {
            if (dots[i].Version == null || i > 0 && dots[i].Version == dots[i - 1].Version) continue;
            double x = Whole(i == 0 ? X(0) - 12 : (X(i - 1) + X(i)) / 2);
            if (i > 0) dc.DrawLine(dashed,new Point(x,Top - 6),new Point(x,ActualHeight - Bottom));
            var said = Say(dots[i].Version,12,Inks.Faint,true);
            if (x < free || x + said.Width > ActualWidth - right + 8) continue;
            dc.DrawText(said,new Point(x,2));
            free = x + said.Width + 14;
        }
        if (at >= 0) dc.DrawLine(Stroke(Inks.Muted,1),new Point(Whole(X(at)),Top - 6),new Point(Whole(X(at)),ActualHeight - Bottom));
        var ring = Stroke(Inks.Page,2);
        for (int i = 0; i < dots.Count; i++) if (!dots[i].Joined) dc.DrawEllipse(Inks.Faint,null,new Point(X(i),Y(dots[i].Rate)),2.5,2.5);
        for (int line = 1; line >= 0; line--) {
            var ink = line == 0 ? Inks.Flame : Inks.Muted;
            var points = new List<Point>();
            for (int i = 0; i < dots.Count; i++) {
                double? v = line == 0 ? dots[i].Rate : dots[i].Low;
                if (dots[i].Joined && v.HasValue) points.Add(new Point(X(i),Y(v.Value)));
            }
            dc.DrawGeometry(null,Stroke(ink,line == 0 ? 2 : 1.5),Line(points,null));
            foreach (var p in points) dc.DrawEllipse(ink,ring,p,line == 0 ? 5 : 4,line == 0 ? 5 : 4);
        }
        if (at >= 0) dc.DrawEllipse(dots[at].Joined ? Inks.Flame : Inks.Muted,ring,PointOf(at),7,7);
        if (last == null) return;
        double end = ActualWidth - right + 10, first = Y(last.Rate), second = last.Low.HasValue ? Y(last.Low.Value) : Double.NaN, step = names[0].Height;
        if (second - first < step) { double middle = (first + second) / 2; first = middle - step / 2; second = middle + step / 2; }
        dc.DrawText(names[0],new Point(end,first - step / 2));
        if (last.Low.HasValue) dc.DrawText(names[1],new Point(end,second - step / 2));
    }

    void Show(int i) {
        if (i == at) return;
        at = i;
        InvalidateVisual();
        AutomationProperties.SetItemStatus(this,i < 0 ? "" : dots[i].Said);
        if (Shown != null) Shown(i,i < 0 ? new Point() : PointOf(i));
    }
    protected override void OnMouseMove(MouseEventArgs e) {
        double x = e.GetPosition(this).X;
        int best = 0;
        for (int i = 1; i < dots.Count; i++) if (Math.Abs(X(i) - x) < Math.Abs(X(best) - x)) best = i;
        Show(best);
        Cursor = Cursors.Hand;
    }
    protected override void OnMouseLeave(MouseEventArgs e) { if (!IsKeyboardFocused) Show(-1); }
    protected override void OnMouseLeftButtonUp(MouseButtonEventArgs e) { if (at >= 0 && Chosen != null) { e.Handled = true; Chosen(at); } }
    protected override void OnGotKeyboardFocus(KeyboardFocusChangedEventArgs e) { if (at < 0) Show(dots.Count - 1); }
    protected override void OnLostKeyboardFocus(KeyboardFocusChangedEventArgs e) { if (!IsMouseOver) Show(-1); }
    protected override void OnKeyDown(KeyEventArgs e) {
        if (at < 0) return;
        int to = e.Key == Key.Left ? at - 1 : e.Key == Key.Right ? at + 1 : e.Key == Key.Home ? 0 : e.Key == Key.End ? dots.Count - 1 : -1;
        if (e.Key == Key.Enter || e.Key == Key.Space) { e.Handled = true; if (Chosen != null) Chosen(at); return; }
        if (e.Key != Key.Left && e.Key != Key.Right && e.Key != Key.Home && e.Key != Key.End) return;
        e.Handled = true;
        Show(Math.Max(0,Math.Min(dots.Count - 1,to)));
    }
}

internal sealed class ZoneChart : Chart {
    internal const double Axis = 34, Between = 12;
    const double Head = 10;
    readonly List<double[]> curves;
    readonly double[] guides;
    readonly double top;
    int zone = -1, point;
    internal Action<int,double,double,double> Shown;

    internal ZoneChart(ChartInks inks,List<double[]> list,double typicalMs,double p99) : base(inks) {
        curves = list; guides = Guides(typicalMs);
        double worst = list.Where(c => c != null && c.Length > 0).Select(c => c.Max()).DefaultIfEmpty(0).Max();
        top = Math.Max(1000 / guides[0] * 1.2,Math.Min(worst * 1.05,p99 * 2));
        Height = 132;
    }
    internal static double Slice(double width,int count,double axis = Axis) { return Math.Max(1,(width - axis - Between * (count - 1)) / count); }
    double Y(double ms) { return ActualHeight - 1 - Math.Min(ms,top) / top * (ActualHeight - 1 - Head); }

    protected override void OnRender(DrawingContext dc) {
        dc.DrawRectangle(Brushes.Transparent,null,new Rect(RenderSize));
        double slice = Slice(ActualWidth,curves.Count);
        var dotted = Stroke(Inks.Faint,1,1,4);
        foreach (double fps in guides) {
            double y = Whole(Y(1000 / fps));
            var said = Say(fps.ToString("0",Inks.Culture),12,Inks.Faint,true);
            dc.DrawText(said,new Point(ActualWidth - said.Width,y - said.Height / 2));
            for (int i = 0; i < curves.Count; i++) dc.DrawLine(dotted,new Point(i * (slice + Between),y),new Point(i * (slice + Between) + slice,y));
        }
        var floor = Stroke(Inks.Edge,1); var line = Stroke(Inks.Flame,1.3);
        var wash = Inks.Flame.Clone(); wash.Opacity = 0.14; wash.Freeze();
        for (int i = 0; i < curves.Count; i++) {
            double left = i * (slice + Between);
            dc.DrawLine(floor,new Point(left,Whole(ActualHeight - 1)),new Point(left + slice,Whole(ActualHeight - 1)));
            var c = curves[i];
            if (c == null || c.Length < 2) continue;
            var points = c.Select((ms,n) => new Point(left + n * slice / (c.Length - 1),Y(ms))).ToList();
            dc.DrawGeometry(wash,null,Line(points,ActualHeight - 1));
            dc.DrawGeometry(null,line,Line(points,null));
            for (int n = 0; n < c.Length; n++) if (c[n] > top) dc.DrawEllipse(Inks.Flame,null,new Point(points[n].X,Head - 4),2.5,2.5);
        }
        if (zone < 0) return;
        var at = curves[zone];
        double x = zone * (slice + Between) + point * slice / (at.Length - 1);
        dc.DrawLine(Stroke(Inks.Muted,1),new Point(Whole(x),0),new Point(Whole(x),ActualHeight));
        dc.DrawEllipse(Inks.Flame,Stroke(Inks.Page,2),new Point(x,Y(at[point])),5,5);
    }
    void Show(int i,int n) {
        if (i == zone && n == point) return;
        zone = i; point = n;
        InvalidateVisual();
        if (Shown == null) return;
        if (i < 0) { Shown(-1,0,0,0); return; }
        double slice = Slice(ActualWidth,curves.Count);
        Shown(i,(double)n / (curves[i].Length - 1),curves[i][n],i * (slice + Between) + n * slice / (curves[i].Length - 1));
    }
    protected override void OnMouseMove(MouseEventArgs e) {
        double x = e.GetPosition(this).X, slice = Slice(ActualWidth,curves.Count);
        int i = Math.Max(0,Math.Min(curves.Count - 1,(int)((x + Between / 2) / (slice + Between))));
        if (curves[i] == null || curves[i].Length < 2 || x > ActualWidth - Axis + Between) { Show(-1,0); return; }
        double part = Math.Max(0,Math.Min(1,(x - i * (slice + Between)) / slice));
        Show(i,(int)Math.Round(part * (curves[i].Length - 1)));
    }
    protected override void OnMouseLeave(MouseEventArgs e) { Show(-1,0); }
}

internal sealed partial class Shell {
    ChartInks ChartBrushes() {
        return new ChartInks { Ink = P("Ink"), Muted = P("Muted"), Faint = P("Faint"), Edge = P("Edge"), Flame = P("AccentLine"), Page = P("Page"), Culture = locale.Culture };
    }
    Border ChartBubble(Canvas layer) {
        var c = pal["Sheet"];
        var bubble = new Border { CornerRadius = Theme.Round("tooltip"), Background = Palette.Solid(Color.FromRgb(c.R,c.G,c.B)), BorderBrush = P("PickEdge"), BorderThickness = new Thickness(1),
            Padding = new Thickness(12,8,12,9), Visibility = Visibility.Collapsed, IsHitTestVisible = false };
        layer.Children.Add(bubble);
        return bubble;
    }
    static void PlaceBubble(Border bubble,double width,double x,double top) {
        bubble.Visibility = Visibility.Visible;
        bubble.Measure(new Size(Double.PositiveInfinity,Double.PositiveInfinity));
        double wide = bubble.DesiredSize.Width;
        Canvas.SetLeft(bubble,x + 14 + wide <= width ? x + 14 : Math.Max(0,x - 14 - wide));
        Canvas.SetTop(bubble,top);
    }
    FrameworkElement BubbleLine(string figure,string name,Brush key) {
        var row = new DockPanel { Margin = new Thickness(0,2,0,0) };
        if (key != null) {
            var mark = new Border { Width = 12, Height = 2, Background = key, Margin = new Thickness(0,0,8,0), VerticalAlignment = VerticalAlignment.Center };
            row.Children.Add(mark);
        }
        var value = Words(figure,13,18,P("Ink"),600); value.FontFamily = Mono; value.Margin = new Thickness(0,0,8,0);
        row.Children.Add(value);
        row.Children.Add(Words(name,13,18,P("Muted")));
        return row;
    }
}
}
