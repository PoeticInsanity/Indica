// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;

namespace Coroq {
internal static class Spring {
    internal static double Length(string name) { return Tokens.Number("motion.spring." + name + ".ms"); }
    internal static Func<double,double> Of(string name) {
        double pull = Math.Sqrt(Tokens.Number("motion.spring." + name + ".stiffness")), end = Length(name);
        double rub = Math.Min(0.999,Tokens.Number("motion.spring." + name + ".damping") / (2 * pull)), turn = pull * Math.Sqrt(1 - rub * rub);
        double slope = (rub - Tokens.Number("motion.spring." + name + ".start")) * pull / turn;
        Func<double,double> at = ms => 1 - Math.Exp(-rub * pull * ms / 1000) * (Math.Cos(turn * ms / 1000) + slope * Math.Sin(turn * ms / 1000));
        double whole = at(end);
        return ms => ms <= 0 ? 0 : ms >= end ? 1 : at(ms) / whole;
    }
    internal static DoubleAnimationUsingKeyFrames Along(double length,Func<double,double> value) {
        var a = new DoubleAnimationUsingKeyFrames { Duration = TimeSpan.FromMilliseconds(length), BeginTime = Motion.From() };
        int frames = Math.Max(1,(int)Math.Ceiling(length * 0.06));
        for (int i = 0; i <= frames; i++) {
            double ms = length * i / frames;
            a.KeyFrames.Add(new LinearDoubleKeyFrame(value(ms),KeyTime.FromTimeSpan(TimeSpan.FromMilliseconds(ms))));
        }
        a.Freeze();
        return a;
    }
    internal static void Move(IAnimatable target,DependencyProperty property,double from,double to) {
        if (from == to) return;
        var soft = Of("soft");
        target.BeginAnimation(property,Along(Length("soft"),ms => from + (to - from) * soft(ms)));
    }
    internal static void Reach(FrameworkElement e,double below) {
        var rest = e.Margin; var soft = Of("soft");
        double length = Length("soft");
        var a = new ThicknessAnimationUsingKeyFrames { Duration = TimeSpan.FromMilliseconds(length), FillBehavior = FillBehavior.Stop, BeginTime = Motion.From() };
        for (double ms = 0; ms < length + 16; ms += 16)
            a.KeyFrames.Add(new LinearThicknessKeyFrame(new Thickness(rest.Left,rest.Top,rest.Right,rest.Bottom - Math.Ceiling(below * (1 - soft(ms)))),KeyTime.FromTimeSpan(TimeSpan.FromMilliseconds(Math.Min(ms,length)))));
        e.BeginAnimation(FrameworkElement.MarginProperty,a);
    }
}

internal static class Marks {
    const double Most = 1.7;
    internal static void Follow(UIElement list,params string[] parts) {
        RadioButton left = null;
        list.AddHandler(ToggleButton.UncheckedEvent,new RoutedEventHandler((s,e) => { left = e.OriginalSource as RadioButton; }));
        list.AddHandler(ToggleButton.CheckedEvent,new RoutedEventHandler((s,e) => {
            var from = left; left = null;
            var to = e.OriginalSource as RadioButton;
            if (from == null || to == null || !to.IsHitTestVisible) return;
            if (VisualTreeHelper.GetParent(from) == VisualTreeHelper.GetParent(to)) { Carry(from,to,parts); return; }
            if (!Motion.Calm && Drawn(to)) foreach (string name in parts) Motion.Fade(Part(to,name),true);
        }));
    }
    static bool Drawn(Control item) { return item != null && item.Template != null && item.ActualWidth > 0 && PresentationSource.FromVisual(item) != null; }
    internal static FrameworkElement Part(Control item,string name) { return item.Template == null ? null : item.Template.FindName(name,item) as FrameworkElement; }
    internal static Rect Place(Control item,string name,FrameworkElement within) {
        var part = Part(item,name);
        return part == null || within == null || part.ActualWidth <= 0 || !part.IsDescendantOf(within) ? Rect.Empty : part.TransformToAncestor(within).TransformBounds(new Rect(part.RenderSize));
    }
    internal static bool Hand(FrameworkElement from,FrameworkElement to,bool whole = true) {
        if (from == null || to == null || from.ActualWidth <= 0 || from.ActualHeight <= 0 || to.ActualWidth <= 0) return false;
        Slide(to,e => from.TransformToVisual(e).TransformBounds(new Rect(from.RenderSize)),whole);
        return true;
    }
    internal static void Carry(Control from,Control to,params string[] parts) {
        if (Motion.Calm || from == to || !Drawn(from) || !Drawn(to)) return;
        foreach (string name in parts) Hand(Part(from,name),Part(to,name),false);
        Panel.SetZIndex(to,-1);
        Motion.After(Spring.Length("soft"),delegate { to.ClearValue(Panel.ZIndexProperty); });
    }
    static readonly DependencyProperty OwnProperty = DependencyProperty.RegisterAttached("Own",typeof(Transform),typeof(Marks));
    internal static bool Slides(FrameworkElement part) { return part.GetValue(OwnProperty) != null; }
    internal static void Slide(FrameworkElement part,Func<FrameworkElement,Rect> place,bool whole = false) {
        if (part == null || part.ActualWidth <= 0 || part.ActualHeight <= 0) return;
        var own = (Transform)part.GetValue(OwnProperty) ?? part.RenderTransform;
        if (part.RenderTransform != own) { part.RenderTransform = own; part.UpdateLayout(); }
        double w = part.ActualWidth, h = part.ActualHeight;
        var from = place(part);
        if (whole) { double high = from.Width * h / w; from = new Rect(from.X,from.Y + (from.Height - high) / 2,from.Width,high); }
        var grow = new ScaleTransform(from.Width / w,from.Height / h);
        var move = new TranslateTransform(from.X,from.Y);
        var all = new TransformGroup(); all.Children.Add(grow); all.Children.Add(move); all.Children.Add(own);
        part.SetValue(OwnProperty,own); part.RenderTransform = all;
        Motion.Soon(delegate {
            if (whole) {
                Spring.Move(grow,ScaleTransform.ScaleXProperty,from.Width / w,1); Spring.Move(grow,ScaleTransform.ScaleYProperty,from.Height / h,1);
                Spring.Move(move,TranslateTransform.XProperty,from.X,0); Spring.Move(move,TranslateTransform.YProperty,from.Y,0);
                return;
            }
            Pull(grow,ScaleTransform.ScaleXProperty,move,TranslateTransform.XProperty,from.Left,from.Right,w);
            Pull(grow,ScaleTransform.ScaleYProperty,move,TranslateTransform.YProperty,from.Top,from.Bottom,h);
        });
        Motion.After(Spring.Length("soft") + 60,delegate { if (part.RenderTransform == all) { part.RenderTransform = own; part.ClearValue(OwnProperty); } });
    }
    static void Pull(ScaleTransform grow,DependencyProperty scale,TranslateTransform move,DependencyProperty at,double near,double far,double size) {
        var snap = Spring.Of("snap"); var soft = Spring.Of("soft");
        double length = Spring.Length("soft"), most = Math.Max(size,far - near) * Most;
        bool ahead = near + far < size;
        Func<double,double> first = ms => near * (1 - (ahead ? soft : snap)(ms)), last = ms => size + (far - size) * (1 - (ahead ? snap : soft)(ms));
        Func<double,double> begin = ms => ahead ? Math.Max(first(ms),last(ms) - most) : first(ms), end = ms => ahead ? last(ms) : Math.Min(last(ms),first(ms) + most);
        move.BeginAnimation(at,Spring.Along(length,begin));
        grow.BeginAnimation(scale,Spring.Along(length,ms => Math.Max(0,end(ms) - begin(ms)) / size));
    }
}

internal sealed class Loose : Decorator {
    protected override Size MeasureOverride(Size available) {
        if (Child != null) Child.Measure(new Size(available.Width,Double.PositiveInfinity));
        return new Size();
    }
    protected override Size ArrangeOverride(Size final) {
        if (Child != null) Child.Arrange(new Rect(0,0,final.Width,Child.DesiredSize.Height));
        return final;
    }
}

internal sealed class Swap : Panel {
    bool free;
    internal FrameworkElement Child {
        get { return Children.Count == 0 ? null : (FrameworkElement)Children[Children.Count - 1]; }
        set { Children.Clear(); if (value != null) Children.Add(value); }
    }
    internal FrameworkElement Leaving { get { return Children.Count > 1 ? (FrameworkElement)Children[0] : null; } }
    protected override Size MeasureOverride(Size available) {
        free = Double.IsInfinity(available.Height);
        foreach (UIElement e in InternalChildren) e.Measure(available);
        return Child == null ? new Size() : Child.DesiredSize;
    }
    protected override Size ArrangeOverride(Size final) {
        var child = Child;
        foreach (UIElement e in InternalChildren) e.Arrange(new Rect(0,0,final.Width,free && e != child ? e.DesiredSize.Height : final.Height));
        return final;
    }
    protected override void OnPreviewKeyDown(KeyEventArgs e) {
        if (Leaving != null && Leaving.IsKeyboardFocusWithin) e.Handled = true;
        base.OnPreviewKeyDown(e);
    }
    internal FrameworkElement Over(FrameworkElement next) {
        var old = Child;
        if (old == null || next == null || old == next || Motion.Calm || !IsLoaded || !IsVisible || ActualWidth <= 0) { Child = next; return null; }
        while (Children.Count > 1) Children.RemoveAt(0);
        old.IsHitTestVisible = false;
        Children.Add(next);
        return old;
    }
    internal void Rid(FrameworkElement old) { if (Leaving != null && Leaving == old) Children.RemoveAt(0); }
    internal void Turn(FrameworkElement next,Vector from,ScrollViewer view = null) {
        double at = view == null ? 0 : view.VerticalOffset;
        var old = Over(next);
        if (old == null) return;
        ScrollChangedEventHandler follow = null;
        if (view != null) {
            var hold = new TranslateTransform();
            old.RenderTransform = hold;
            follow = delegate { hold.Y = view.VerticalOffset - at; };
            view.ScrollChanged += follow;
        }
        Motion.Leave(old,-from / 2);
        Motion.After(Motion.Gone,delegate { if (follow != null) view.ScrollChanged -= follow; Rid(old); });
        Motion.Arrive(next,from);
    }
}
}
