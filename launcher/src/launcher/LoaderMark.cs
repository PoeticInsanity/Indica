// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Shapes;

namespace Coroq {
internal sealed class LoaderMark {
    internal struct Pose { internal double ScaleX, ScaleY, Top, Neck, Bottom, Bead, Opacity; }
    internal readonly FrameworkElement View;
    readonly ScaleTransform swell;

    internal static bool Moves {
        get { return !Motion.Calm; }
    }

    internal static Pose At(double seconds) {
        double wave = 0.5 - 0.5 * Math.Cos(seconds * Math.PI * 2.0 / 1.6);
        return new Pose { ScaleX = 0.9 + 0.12 * wave, ScaleY = 0.9 + 0.12 * wave, Opacity = 0.72 + 0.28 * wave };
    }

    internal LoaderMark(double size,Brush fill) {
        bool brand = Theme.BrandLeaf(size,fill);
        var leaf = new Path { Data = Theme.Leaf, Fill = brand ? Theme.LeafFill() : fill, SnapsToDevicePixels = true };
        var art = new Canvas { Width = 128, Height = 128 };
        art.Children.Add(leaf);
        if (brand) {
            art.Children.Add(new Path { Data = Theme.LeafVeins, Stroke = Theme.LeafVeinFill(), StrokeThickness = 1.45, StrokeLineJoin = PenLineJoin.Round,
                StrokeStartLineCap = PenLineCap.Round, StrokeEndLineCap = PenLineCap.Round });
            art.Children.Add(new Path { Data = Theme.LeafStem, Stroke = Theme.LeafVeinFill(), StrokeThickness = 2.75, StrokeStartLineCap = PenLineCap.Round, StrokeEndLineCap = PenLineCap.Round });
        }
        var box = new Viewbox { Width = size, Height = size, Stretch = Stretch.Uniform, Child = art, VerticalAlignment = VerticalAlignment.Center,
            SnapsToDevicePixels = true, RenderTransformOrigin = new Point(0.5,0.5) };
        swell = new ScaleTransform(1,1);
        box.RenderTransform = swell;
        System.Windows.Automation.AutomationProperties.SetName(box,"Indica");
        View = box;
        Show(0);
        if (!Moves) return;
        var duration = TimeSpan.FromMilliseconds(Math.Max(300,Motion.Ms("spinner") / 2.0));
        var breathe = new DoubleAnimation(0.86,1.06,duration) { AutoReverse = true, RepeatBehavior = RepeatBehavior.Forever };
        Motion.Endless(swell,ScaleTransform.ScaleXProperty,breathe,box);
        Motion.Endless(swell,ScaleTransform.ScaleYProperty,breathe,box);
        Motion.Endless(box,UIElement.OpacityProperty,new DoubleAnimation(0.7,1.0,duration) { AutoReverse = true, RepeatBehavior = RepeatBehavior.Forever },box);
    }

    internal void Show(double seconds) {
        var pose = At(seconds);
        swell.ScaleX = pose.ScaleX; swell.ScaleY = pose.ScaleY;
        View.Opacity = pose.Opacity;
    }
}
}
