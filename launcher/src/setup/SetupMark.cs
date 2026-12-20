// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Shapes;

namespace Coroq {
internal sealed class SetupMark {
    const double Top = 0, Bottom = 1;
    internal readonly Grid View;
    readonly FrameworkElement ghost, body;
    readonly RectangleGeometry level;
    readonly ScaleTransform scale;
    readonly TranslateTransform sweep;
    readonly Rectangle shine;
    readonly double size;

    internal static bool Animated {
        get {
            if (Motion.Still) return false;
            try { return SystemParameters.ClientAreaAnimation; } catch (Exception) { return false; }
        }
    }

    internal SetupMark(double size,bool gauge = false,double ghostOpacity = 0.22,Brush fill = null) {
        if (fill == null) fill = Palette.Solid(Tokens.Color(Tokens.Text("color.dark.copper.value")));
        this.size = size;
        View = new Grid { Width = size, Height = size, IsHitTestVisible = false, RenderTransformOrigin = new Point(0.5,0.5) };
        scale = new ScaleTransform(1,1);
        View.RenderTransform = scale;
        ghost = Theme.Logo(size,fill);
        ghost.Opacity = ghostOpacity;
        ghost.Visibility = gauge ? Visibility.Visible : Visibility.Collapsed;
        View.Children.Add(ghost);
        body = Theme.Logo(size,fill);
        level = new RectangleGeometry(new Rect(0,0,size,size));
        if (gauge) body.Clip = level;
        View.Children.Add(body);
        shine = new Rectangle { Width = size, Height = size, Opacity = 0 };
        var band = new LinearGradientBrush { StartPoint = new Point(0,0), EndPoint = new Point(1,1) };
        band.GradientStops.Add(new GradientStop(Color.FromArgb(0,255,246,235),0.36));
        band.GradientStops.Add(new GradientStop(Color.FromArgb(190,255,246,235),0.5));
        band.GradientStops.Add(new GradientStop(Color.FromArgb(0,255,246,235),0.64));
        sweep = new TranslateTransform(-1,0);
        band.RelativeTransform = sweep;
        shine.Fill = band;
        var outline = new DrawingBrush(new GeometryDrawing(Brushes.Black,null,Theme.Symbol)) { Stretch = Stretch.Uniform };
        outline.Freeze();
        shine.OpacityMask = outline;
        View.Children.Add(shine);
    }
    internal void Fill(double fraction) {
        double f = Math.Max(0,Math.Min(1,fraction));
        double top = size * (Bottom - (Bottom - Top) * f);
        if (f >= 0.999) top = 0;
        level.Rect = new Rect(0,top,size,size - top);
    }
    internal void Pose(double grow,double? glintAt,double opacity = 1) {
        scale.BeginAnimation(ScaleTransform.ScaleXProperty,null); scale.BeginAnimation(ScaleTransform.ScaleYProperty,null);
        View.BeginAnimation(UIElement.OpacityProperty,null);
        scale.ScaleX = scale.ScaleY = grow;
        View.Opacity = opacity;
        sweep.BeginAnimation(TranslateTransform.XProperty,null);
        shine.BeginAnimation(UIElement.OpacityProperty,null);
        shine.Opacity = glintAt.HasValue ? 1 : 0;
        if (glintAt.HasValue) sweep.X = glintAt.Value;
    }
    internal void Reveal() {
        if (!Animated) { Pose(1,null); return; }
        var spring = new BackEase { EasingMode = EasingMode.EaseOut, Amplitude = 0.35 };
        var smooth = new CubicEase { EasingMode = EasingMode.EaseOut };
        View.BeginAnimation(UIElement.OpacityProperty,new DoubleAnimation(0,1,TimeSpan.FromMilliseconds(520)) { EasingFunction = smooth, BeginTime = TimeSpan.FromMilliseconds(120) });
        scale.BeginAnimation(ScaleTransform.ScaleXProperty,new DoubleAnimation(0.72,1,TimeSpan.FromMilliseconds(760)) { EasingFunction = spring, BeginTime = TimeSpan.FromMilliseconds(120) });
        scale.BeginAnimation(ScaleTransform.ScaleYProperty,new DoubleAnimation(0.72,1,TimeSpan.FromMilliseconds(760)) { EasingFunction = spring, BeginTime = TimeSpan.FromMilliseconds(120) });
        Glint(700,820);
    }
    internal void Celebrate() {
        if (!Animated) { Pose(1,null); return; }
        var spring = new BackEase { EasingMode = EasingMode.EaseOut, Amplitude = 0.4 };
        scale.BeginAnimation(ScaleTransform.ScaleXProperty,new DoubleAnimation(0.82,1,TimeSpan.FromMilliseconds(700)) { EasingFunction = spring });
        scale.BeginAnimation(ScaleTransform.ScaleYProperty,new DoubleAnimation(0.82,1,TimeSpan.FromMilliseconds(700)) { EasingFunction = spring });
        Glint(420,800);
    }
    internal void Glint(int delay,int ms) {
        if (!Animated) return;
        var ease = new SineEase { EasingMode = EasingMode.EaseInOut };
        sweep.BeginAnimation(TranslateTransform.XProperty,new DoubleAnimation(-1,1,TimeSpan.FromMilliseconds(ms)) { BeginTime = TimeSpan.FromMilliseconds(delay), EasingFunction = ease });
        shine.BeginAnimation(UIElement.OpacityProperty,new DoubleAnimationUsingKeyFrames {
            BeginTime = TimeSpan.FromMilliseconds(delay),
            KeyFrames = { new LinearDoubleKeyFrame(0,KeyTime.FromTimeSpan(TimeSpan.Zero)), new LinearDoubleKeyFrame(1,KeyTime.FromTimeSpan(TimeSpan.FromMilliseconds(ms * 0.25))),
                          new LinearDoubleKeyFrame(1,KeyTime.FromTimeSpan(TimeSpan.FromMilliseconds(ms * 0.75))), new LinearDoubleKeyFrame(0,KeyTime.FromTimeSpan(TimeSpan.FromMilliseconds(ms))) } });
    }
    internal void Breathe() {
        if (!Animated) return;
        var timer = new System.Windows.Threading.DispatcherTimer { Interval = TimeSpan.FromSeconds(4.2) };
        timer.Tick += delegate { if (PresentationSource.FromVisual(View) == null) { timer.Stop(); return; } Glint(0,1100); };
        timer.Start();
    }
}
}
