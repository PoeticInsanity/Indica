// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Globalization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Shapes;

namespace Coroq {
internal sealed class LoaderMark {
    internal struct Pose { internal double ScaleX, ScaleY, Top, Neck, Bottom, Bead, Opacity; }
    const double TipX = 39.93, TipY = 12.53, Rate = 60;
    static double[][] tables;
    static double fps, period;
    static AnimationTimeline[] timelines;

    internal readonly FrameworkElement View;
    readonly ScaleTransform swell;
    readonly PathFigure outline;
    readonly LineSegment side, back;
    readonly ArcSegment foot, head;
    readonly Path bead;

    internal static bool Moves {
        get {
            if (Motion.Still) return false;
            try { return SystemParameters.ClientAreaAnimation; } catch (Exception) { return false; }
        }
    }

    static void Load() {
        if (tables != null) return;
        var drip = Tokens.Map("motion.drip");
        fps = Convert.ToDouble(drip["fps"],CultureInfo.InvariantCulture);
        period = Convert.ToDouble(drip["loop"],CultureInfo.InvariantCulture) / 1000;
        var keys = new[]{"scaleX","scaleY","top","neck","bottom","bead","opacity"};
        var read = new double[keys.Length][];
        for (int k = 0; k < keys.Length; k++) {
            var list = (ArrayList)drip[keys[k]];
            read[k] = new double[list.Count];
            for (int i = 0; i < list.Count; i++) read[k][i] = Convert.ToDouble(list[i],CultureInfo.InvariantCulture);
        }
        tables = read;
    }

    static double Sample(double[] table,double at) {
        int last = table.Length - 1;
        double i = Math.Floor(at), f = at - i;
        Func<double,double> get = k => table[(int)Math.Min(last,Math.Max(0,k))];
        double p0 = get(i - 1), p1 = get(i), p2 = get(i + 1), p3 = get(i + 2);
        return 0.5 * (2 * p1 + (p2 - p0) * f + (2 * p0 - 5 * p1 + 4 * p2 - p3) * f * f + (3 * p1 - p0 - 3 * p2 + p3) * f * f * f);
    }

    internal static Pose At(double seconds) {
        Load();
        double at = (seconds % period + period) % period * fps;
        return new Pose {
            ScaleX = Sample(tables[0],at), ScaleY = Sample(tables[1],at), Top = Sample(tables[2],at), Neck = Sample(tables[3],at),
            Bottom = Sample(tables[4],at), Bead = Sample(tables[5],at), Opacity = Math.Max(0,Math.Min(1,Sample(tables[6],at)))
        };
    }

    struct Shape { internal Point Start, Side, Foot, Back; internal Size Bead, Neck; }

    static Shape Outline(Pose p) {
        double bead = Math.Max(p.Bead,0.05), neck = Math.Max(0,Math.Min(p.Neck,bead));
        double length = Math.Max(p.Bottom - p.Top,bead - neck + 0.001), top = p.Bottom - length;
        double s = (bead - neck) / length, c = Math.Sqrt(Math.Max(0,1 - s * s));
        return new Shape {
            Start = new Point(TipX + neck * c,top - neck * s), Side = new Point(TipX + bead * c,p.Bottom - bead * s),
            Foot = new Point(TipX - bead * c,p.Bottom - bead * s), Back = new Point(TipX - neck * c,top - neck * s),
            Bead = new Size(bead,bead), Neck = new Size(neck,neck)
        };
    }

    static AnimationTimeline[] Timelines() {
        if (timelines != null) return timelines;
        Load();
        var cycle = TimeSpan.FromSeconds(period);
        var doubles = new DoubleAnimationUsingKeyFrames[3];
        var points = new PointAnimationUsingKeyFrames[5];
        var sizes = new SizeAnimationUsingKeyFrames[2];
        for (int i = 0; i < doubles.Length; i++) doubles[i] = new DoubleAnimationUsingKeyFrames { Duration = cycle, RepeatBehavior = RepeatBehavior.Forever };
        for (int i = 0; i < points.Length; i++) points[i] = new PointAnimationUsingKeyFrames { Duration = cycle, RepeatBehavior = RepeatBehavior.Forever };
        for (int i = 0; i < sizes.Length; i++) sizes[i] = new SizeAnimationUsingKeyFrames { Duration = cycle, RepeatBehavior = RepeatBehavior.Forever };
        double end = (tables[0].Length - 1) / fps;
        int steps = (int)Math.Ceiling(end * Rate);
        for (int k = 0; k <= steps + 1; k++) {
            double seconds = k <= steps ? Math.Min(end,k / Rate) : period;
            var pose = At(k <= steps ? seconds : 0);
            var shape = Outline(pose);
            var time = KeyTime.FromTimeSpan(TimeSpan.FromSeconds(seconds));
            doubles[0].KeyFrames.Add(new LinearDoubleKeyFrame(pose.ScaleX,time));
            doubles[1].KeyFrames.Add(new LinearDoubleKeyFrame(pose.ScaleY,time));
            doubles[2].KeyFrames.Add(new LinearDoubleKeyFrame(k <= steps ? pose.Opacity : 0,time));
            points[0].KeyFrames.Add(new LinearPointKeyFrame(shape.Start,time));
            points[1].KeyFrames.Add(new LinearPointKeyFrame(shape.Side,time));
            points[2].KeyFrames.Add(new LinearPointKeyFrame(shape.Foot,time));
            points[3].KeyFrames.Add(new LinearPointKeyFrame(shape.Back,time));
            points[4].KeyFrames.Add(new LinearPointKeyFrame(shape.Start,time));
            sizes[0].KeyFrames.Add(new LinearSizeKeyFrame(shape.Bead,time));
            sizes[1].KeyFrames.Add(new LinearSizeKeyFrame(shape.Neck,time));
        }
        var all = new AnimationTimeline[]{doubles[0],doubles[1],points[0],points[1],points[2],sizes[0],points[3],points[4],sizes[1],doubles[2]};
        foreach (var timeline in all) timeline.Freeze();
        timelines = all;
        return all;
    }

    internal LoaderMark(double size,Brush fill) {
        var flame = Theme.DropFor(size,fill);
        var art = new Canvas { Width = 48, Height = 48 };
        art.Children.Add(new Path { Data = Theme.Ring, Fill = fill });
        side = new LineSegment(); foot = new ArcSegment { IsLargeArc = true, SweepDirection = SweepDirection.Clockwise };
        back = new LineSegment(); head = new ArcSegment { IsLargeArc = false, SweepDirection = SweepDirection.Clockwise };
        outline = new PathFigure { IsClosed = true, IsFilled = true };
        outline.Segments.Add(side); outline.Segments.Add(foot); outline.Segments.Add(back); outline.Segments.Add(head);
        var figures = new PathGeometry { FillRule = FillRule.Nonzero };
        figures.Figures.Add(outline);
        bead = new Path { Data = figures, Fill = flame };
        art.Children.Add(bead);
        swell = new ScaleTransform(1,1,TipX,TipY);
        art.Children.Add(new Path { Data = Theme.Drop, Fill = flame, RenderTransform = swell });
        var box = new Viewbox { Width = size, Height = size, Stretch = Stretch.Uniform, Child = art, VerticalAlignment = VerticalAlignment.Center,
            SnapsToDevicePixels = true };
        System.Windows.Automation.AutomationProperties.SetName(box,"Coroq");
        View = box;
        Show(0);
        if (!Moves) return;
        var run = Timelines();
        var targets = new IAnimatable[]{swell,swell,outline,side,foot,foot,back,head,head,bead};
        var properties = new[]{ScaleTransform.ScaleXProperty,ScaleTransform.ScaleYProperty,PathFigure.StartPointProperty,LineSegment.PointProperty,
            ArcSegment.PointProperty,ArcSegment.SizeProperty,LineSegment.PointProperty,ArcSegment.PointProperty,ArcSegment.SizeProperty,UIElement.OpacityProperty};
        for (int i = 0; i < targets.Length; i++) Motion.Endless(targets[i],properties[i],run[i],box);
    }

    internal void Show(double seconds) {
        var pose = At(seconds);
        var shape = Outline(pose);
        swell.ScaleX = pose.ScaleX; swell.ScaleY = pose.ScaleY;
        outline.StartPoint = shape.Start; side.Point = shape.Side; foot.Point = shape.Foot; foot.Size = shape.Bead;
        back.Point = shape.Back; head.Point = shape.Start; head.Size = shape.Neck;
        bead.Opacity = pose.Opacity;
    }
}
}
