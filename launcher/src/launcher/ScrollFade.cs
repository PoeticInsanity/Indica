// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Threading;

namespace Coroq {
public static class ScrollFade {
    public static readonly DependencyProperty AutoProperty = DependencyProperty.RegisterAttached("Auto",typeof(bool),typeof(ScrollFade),
        new FrameworkPropertyMetadata(false,Changed));
    public static bool GetAuto(DependencyObject o) { return (bool)o.GetValue(AutoProperty); }
    public static void SetAuto(DependencyObject o,bool v) { o.SetValue(AutoProperty,v); }
    static readonly DependencyProperty FaderProperty = DependencyProperty.RegisterAttached("Fader",typeof(Fader),typeof(ScrollFade),new PropertyMetadata(null));

    static void Changed(DependencyObject d,DependencyPropertyChangedEventArgs e) {
        var view = d as ScrollViewer;
        if (view == null || !(bool)e.NewValue || view.GetValue(FaderProperty) != null) return;
        var fader = new Fader(view);
        view.SetValue(FaderProperty,fader);
    }

    public static readonly DependencyProperty SoftProperty = DependencyProperty.RegisterAttached("Soft",typeof(bool),typeof(ScrollFade),
        new FrameworkPropertyMetadata(false,Softened));
    public static bool GetSoft(DependencyObject o) { return (bool)o.GetValue(SoftProperty); }
    public static void SetSoft(DependencyObject o,bool v) { o.SetValue(SoftProperty,v); }

    static void Softened(DependencyObject d,DependencyPropertyChangedEventArgs e) {
        var view = d as ScrollViewer;
        if (view == null) return;
        view.ScrollChanged -= FadeEnds;
        if ((bool)e.NewValue) view.ScrollChanged += FadeEnds;
    }
    static void FadeEnds(object sender,ScrollChangedEventArgs e) {
        var view = (ScrollViewer)sender;
        if (e.OriginalSource != view || view.Template == null) return;
        var face = view.Template.FindName("PART_ScrollContentPresenter",view) as UIElement;
        if (face == null) return;
        double above = view.VerticalOffset, below = view.ScrollableHeight - view.VerticalOffset;
        var content = view.Content as Panel;
        var drawn = content == null ? new List<FrameworkElement>() : content.Children.OfType<FrameworkElement>().Where(c => c.Visibility == Visibility.Visible && c.ActualHeight > 0).ToList();
        if (drawn.Count > 0) {
            above = -drawn.Min(c => c.TranslatePoint(new Point(),face).Y);
            below = drawn.Max(c => c.TranslatePoint(new Point(0,c.ActualHeight),face).Y) - view.ViewportHeight;
        }
        face.OpacityMask = Ends(view.ViewportHeight,Math.Max(0,above),Math.Max(0,below));
    }
    internal static Brush Ends(double high,double above,double below) {
        double most = Math.Min(Tokens.Number("scroll.soft"),high / 4), top = Math.Min(most,3 * above), foot = Math.Min(most,3 * below);
        if (Materials.Contrast || high <= 0 || top < 0.5 && foot < 0.5) return null;
        var mask = new LinearGradientBrush { MappingMode = BrushMappingMode.Absolute, StartPoint = new Point(0,0), EndPoint = new Point(0,high) };
        mask.GradientStops.Add(new GradientStop(top < 0.5 ? Colors.Black : Colors.Transparent,0));
        mask.GradientStops.Add(new GradientStop(Colors.Black,top / high));
        mask.GradientStops.Add(new GradientStop(Colors.Black,1 - foot / high));
        mask.GradientStops.Add(new GradientStop(foot < 0.5 ? Colors.Black : Colors.Transparent,1));
        mask.Freeze();
        return mask;
    }

    internal static double Shown(ScrollViewer view) {
        var fader = view == null ? null : view.GetValue(FaderProperty) as Fader;
        return fader == null ? 1 : fader.Level;
    }

    sealed class Fader {
        readonly ScrollViewer view;
        readonly List<ScrollBar> bars = new List<ScrollBar>();
        DispatcherTimer idle;
        bool shown;
        internal double Level { get { return bars.Count == 0 ? 1 : bars[0].Opacity; } }

        internal Fader(ScrollViewer view) {
            this.view = view;
            view.Loaded += delegate { Find(); };
            view.Unloaded += delegate { if (idle != null) idle.Stop(); };
            view.ScrollChanged += (s,e) => { if (e.VerticalChange != 0 || e.HorizontalChange != 0 || e.ExtentHeightChange != 0 || e.ViewportHeightChange != 0) Show(); };
            view.MouseMove += delegate { Show(); };
            view.MouseLeave += delegate { Later(); };
            if (view.IsLoaded) Find();
        }

        void Find() {
            if (view.Template == null) return;
            view.ApplyTemplate();
            bars.Clear();
            foreach (string name in new[]{ "PART_VerticalScrollBar","PART_HorizontalScrollBar" }) {
                var bar = view.Template.FindName(name,view) as ScrollBar;
                if (bar == null) continue;
                bars.Add(bar);
                bar.MouseEnter += delegate { Show(); };
                bar.MouseLeave += delegate { Later(); };
            }
            shown = false;
            foreach (var bar in bars) { bar.BeginAnimation(UIElement.OpacityProperty,null); bar.Opacity = Motion.Still ? 1 : 0; }
            if (Motion.Still) shown = true;
        }

        void Fade(double to,double ms) {
            foreach (var bar in bars) {
                if (Motion.Still) { bar.BeginAnimation(UIElement.OpacityProperty,null); bar.Opacity = 1; continue; }
                bar.BeginAnimation(UIElement.OpacityProperty,new DoubleAnimation(to,TimeSpan.FromMilliseconds(ms)) {
                    EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut } });
            }
        }

        void Show() {
            if (bars.Count == 0) Find();
            if (!shown) { shown = true; Fade(1,Tokens.Number("scroll.fadeIn")); }
            Later();
        }

        void Later() {
            if (Motion.Still) return;
            if (idle == null) {
                idle = new DispatcherTimer(DispatcherPriority.Background,view.Dispatcher) { Interval = TimeSpan.FromMilliseconds(Tokens.Number("scroll.idle")) };
                idle.Tick += delegate { Idle(); };
            }
            idle.Stop(); idle.Start();
        }

        void Idle() {
            foreach (var bar in bars) {
                if (bar.IsMouseOver || bar.IsMouseCaptureWithin || Mouse.LeftButton == MouseButtonState.Pressed && bar.IsMouseCaptured) { Later(); return; }
                var track = bar.Track;
                if (track != null && track.Thumb != null && track.Thumb.IsDragging) { Later(); return; }
            }
            idle.Stop();
            if (!shown) return;
            shown = false;
            Fade(0,Tokens.Number("scroll.fadeOut"));
        }
    }
}
}
