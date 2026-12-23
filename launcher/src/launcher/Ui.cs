// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Effects;
using System.Windows.Threading;

namespace Coroq {
internal sealed class Palette {
    internal readonly bool Dark;
    readonly Dictionary<string,Color> colors = new Dictionary<string,Color>();
    readonly Dictionary<string,SolidColorBrush> brushes = new Dictionary<string,SolidColorBrush>();
    internal Palette(bool dark) {
        Dark = dark;
        foreach (var pair in Tokens.Map("color." + (dark ? "dark" : "light")))
            colors[Char.ToUpperInvariant(pair.Key[0]) + pair.Key.Substring(1)] = Tokens.Color((string)((Dictionary<string,object>)pair.Value)["value"]);
        colors["Panel"] = colors["Raised"]; colors["Track"] = colors["Edge"];
        if (Materials.Contrast) Contrast(Materials.Scheme);
        colors["Shade"] = colors["Veil"];
    }
    static readonly string[] Grounds = {"Base","Rail","Surface","Glass","Raised","Panel","Deep","Field","Window","Page","Sheet","Pane","Work","Hollow","Thumb","Scrim","GlassButton",
        "AccentSoft","TealSoft","AmberSoft","DangerSoft","OkSoft","InfoSoft","Shadow"};
    static readonly string[] Lit = {"Hover","NavOn","RowOn","RowHover","Selection","Track"};
    void Contrast(Color[] scheme) {
        Color ground = scheme[0], ink = scheme[1];
        Func<byte,byte,byte> mix = (a,b) => (byte)(a + (b - a) * 0.2);
        foreach (string key in colors.Keys.ToList()) colors[key] = ink;
        foreach (string key in Grounds) colors[key] = ground;
        foreach (string key in Lit) colors[key] = Color.FromRgb(mix(ground.R,ink.R),mix(ground.G,ink.G),mix(ground.B,ink.B));
        colors["Accent"] = colors["AccentHover"] = colors["Focus"] = colors["CloseHover"] = scheme[2];
        colors["AccentInk"] = scheme[3]; colors["AccentLine"] = scheme[4]; colors["Never"] = scheme[5];
        colors["Veil"] = Color.FromArgb(178,ground.R,ground.G,ground.B);
    }
    internal Color this[string key] { get { return colors[key]; } }
    internal SolidColorBrush Brush(string key) {
        SolidColorBrush b;
        if (!brushes.TryGetValue(key,out b)) { b = new SolidColorBrush(colors[key]); b.Freeze(); brushes[key] = b; }
        return b;
    }
    internal static SolidColorBrush Solid(Color c,double alpha = 1) {
        var b = new SolidColorBrush(Color.FromArgb((byte)Math.Round(c.A * alpha),c.R,c.G,c.B)); b.Freeze(); return b;
    }
    internal Brush AccentFill { get { return Materials.Contrast ? Brush("Accent") : Gradient("accentFill"); } }
    internal Brush Gradient(string name) { return Tokens.Gradient(name,c => colors[Char.ToUpperInvariant(c[0]) + c.Substring(1)]); }
    internal void Publish(ResourceDictionary target) {
        foreach (var key in colors.Keys) target[key] = Brush(key);
        target["AccentFill"] = AccentFill;
        target["AccentGlow"] = colors["Accent"];
        target["GlowOpacity"] = Materials.Contrast ? 0.0 : 0.55;
        target["Shine"] = Gradient("shine");
        target["AccentRing"] = Solid(Glass("amber.edge"));
        target["PillSheen"] = Gradient("shine");
        target["KnobOn"] = Brush(Materials.Contrast ? "AccentInk" : "Knob");
        target["DangerPaint"] = DangerPaint; target["DangerInk"] = DangerInk;
        target["Dim"] = Materials.Contrast ? 0.7 : Dark ? 0.5 : 0.62;
    }
    internal Brush DangerInk { get { return Materials.Contrast ? Brush("Page") : Solid(Dark ? colors["AccentInk"] : Colors.White); } }
    internal Brush DangerPaint {
        get {
            var c = colors["Danger"];
            if (Materials.Contrast) return Brush("Danger");
            Func<byte,byte> lit = v => (byte)(v + (255 - v) * 0.22);
            var b = new LinearGradientBrush(Color.FromRgb(lit(c.R),lit(c.G),lit(c.B)),c,90); b.Freeze();
            return b;
        }
    }
    internal Color Glass(string path) { return Tokens.Color(Tokens.Text("glass." + (Dark ? "dark" : "light") + "." + path)); }
    internal Effect Shadow(double blur,double depth,double opacity) {
        return new DropShadowEffect { Color = colors["Shadow"], BlurRadius = blur, ShadowDepth = depth, Direction = 270,
            Opacity = opacity * Tokens.Number(Dark ? "shadow.darkFactor" : "shadow.lightFactor"), RenderingBias = RenderingBias.Quality };
    }
    internal Effect Glow(double blur,double opacity,string key = "Accent") {
        return new DropShadowEffect { Color = colors[key], BlurRadius = blur, ShadowDepth = 0, Opacity = Dark ? opacity : opacity * 0.8, RenderingBias = RenderingBias.Quality };
    }
}

internal static class Motion {
    internal static bool Still, Asked;
    internal static bool Calm {
        get {
            if (Still || Asked) return true;
            try { return !SystemParameters.ClientAreaAnimation; } catch (Exception) { return false; }
        }
    }
    internal static bool Held { get; private set; }
    sealed class Loop { internal WeakReference Target, Owner; internal DependencyProperty Property; internal AnimationTimeline Timeline; }
    static readonly List<Loop> loops = new List<Loop>();
    internal static void Endless(IAnimatable target,DependencyProperty property,AnimationTimeline timeline,Visual owner = null) {
        if (Calm) return;
        loops.RemoveAll(l => !l.Target.IsAlive);
        loops.Add(new Loop { Target = new WeakReference(target), Owner = owner == null ? null : new WeakReference(owner), Property = property, Timeline = timeline });
        if (!Held) target.BeginAnimation(property,timeline);
    }
    internal static void Hold() {
        if (Held) return;
        Held = true;
        loops.RemoveAll(l => !l.Target.IsAlive);
        foreach (var l in loops) { var t = l.Target.Target as IAnimatable; if (t != null) t.BeginAnimation(l.Property,null); }
    }
    internal static void Release() {
        if (!Held) return;
        Held = false;
        loops.RemoveAll(l => !l.Target.IsAlive);
        foreach (var l in loops.ToArray()) {
            var t = l.Target.Target as IAnimatable;
            if (t == null) continue;
            var shown = (l.Owner != null ? l.Owner.Target : t) as Visual;
            if (shown != null && PresentationSource.FromVisual(shown) == null) { loops.Remove(l); continue; }
            t.BeginAnimation(l.Property,l.Timeline);
        }
    }
    static IEasingFunction Ease { get { return new CubicEase { EasingMode = EasingMode.EaseOut }; } }
    internal static int Ms(string name) { return (int)Tokens.Number("motion." + name); }
    internal static TimeSpan From(double delay = 0) { return TimeSpan.FromMilliseconds(delay - Tokens.Number("motion.ahead")); }
    [ThreadStatic] static List<Action> soon;
    internal static void Soon(Action act) {
        if (soon != null) { soon.Add(act); return; }
        soon = new List<Action>{ act };
        bool ahead = Ms("ahead") > 0;
        Dispatcher.CurrentDispatcher.BeginInvoke(new Action(delegate {
            if (ahead) new UIElement().UpdateLayout();
            var all = soon; soon = null; foreach (var one in all) one();
        }),ahead ? DispatcherPriority.DataBind : DispatcherPriority.Loaded);
    }
    internal static void After(double ms,Action act) {
        var wait = new DispatcherTimer(DispatcherPriority.Normal) { Interval = TimeSpan.FromMilliseconds(ms) };
        wait.Tick += delegate { wait.Stop(); act(); };
        wait.Start();
    }
    internal static void Fade(FrameworkElement e,bool now = false) {
        if (Calm || e == null) return;
        double full = (double)e.GetAnimationBaseValue(UIElement.OpacityProperty);
        e.BeginAnimation(UIElement.OpacityProperty,new DoubleAnimation(0,TimeSpan.Zero));
        double wait = now ? 0 : Tokens.Number("motion.wait");
        var show = new DoubleAnimationUsingKeyFrames { FillBehavior = FillBehavior.Stop, BeginTime = From() };
        show.KeyFrames.Add(new DiscreteDoubleKeyFrame(0,KeyTime.FromTimeSpan(TimeSpan.Zero)));
        show.KeyFrames.Add(new DiscreteDoubleKeyFrame(0,KeyTime.FromTimeSpan(TimeSpan.FromMilliseconds(wait))));
        show.KeyFrames.Add(new EasingDoubleKeyFrame(full,KeyTime.FromTimeSpan(TimeSpan.FromMilliseconds(wait + Tokens.Number("motion.arrive"))),Ease));
        Soon(delegate { e.BeginAnimation(UIElement.OpacityProperty,show); });
    }
    internal static void Arrive(FrameworkElement e,Vector from) {
        if (Calm) return;
        Fade(e);
        Settle(e,from);
    }
    internal static void Settle(FrameworkElement e,Vector from) {
        if (Calm) return;
        var shift = new TranslateTransform(from.X,from.Y);
        e.RenderTransform = shift;
        Soon(delegate { Spring.Move(shift,TranslateTransform.XProperty,from.X,0); Spring.Move(shift,TranslateTransform.YProperty,from.Y,0); });
        After(Spring.Length("soft") + 60,delegate { if (e.RenderTransform == shift) e.ClearValue(UIElement.RenderTransformProperty); });
    }
    internal static double Gone { get { return Tokens.Number("motion.leave") + 30; } }
    internal static void Leave(FrameworkElement e,Vector to) {
        var drift = new TranslateTransform();
        var all = new TransformGroup();
        if (e.RenderTransform != null) all.Children.Add(e.RenderTransform);
        all.Children.Add(drift);
        e.RenderTransform = all;
        Soon(delegate {
            e.BeginAnimation(UIElement.OpacityProperty,new DoubleAnimation(0,TimeSpan.FromMilliseconds(Tokens.Number("motion.leave"))) { BeginTime = From() });
            Spring.Move(drift,TranslateTransform.XProperty,0,to.X); Spring.Move(drift,TranslateTransform.YProperty,0,to.Y);
        });
    }
    internal static void To(IAnimatable target,DependencyProperty property,double to,int ms,int delay = 0) {
        if (Calm) { target.BeginAnimation(property,null); ((DependencyObject)target).SetValue(property,to); return; }
        var a = new DoubleAnimation(to,TimeSpan.FromMilliseconds(ms)) { EasingFunction = Ease, BeginTime = From(delay) };
        target.BeginAnimation(property,a);
    }
    internal static void Come(FrameworkElement e,double from,int ms,double spring = 0,double scale = 1) {
        if (Calm) return;
        var ease = spring > 0 ? new BackEase { EasingMode = EasingMode.EaseOut, Amplitude = spring } : Ease;
        var time = TimeSpan.FromMilliseconds(ms);
        var shift = new TranslateTransform(0,from);
        var all = new TransformGroup();
        if (scale != 1) {
            var grow = new ScaleTransform(scale,scale); all.Children.Add(grow);
            var full = new DoubleAnimation(scale,1,time) { EasingFunction = ease, BeginTime = From() };
            grow.BeginAnimation(ScaleTransform.ScaleXProperty,full); grow.BeginAnimation(ScaleTransform.ScaleYProperty,full);
        }
        all.Children.Add(shift);
        e.RenderTransformOrigin = new Point(0.5,0.5); e.RenderTransform = all; e.Opacity = 0;
        e.BeginAnimation(UIElement.OpacityProperty,new DoubleAnimation(0,1,TimeSpan.FromMilliseconds(Math.Min(ms,260))) { EasingFunction = Ease, BeginTime = From() });
        shift.BeginAnimation(TranslateTransform.YProperty,new DoubleAnimation(from,0,time) { EasingFunction = ease, BeginTime = From() });
    }
    internal static void Enter(FrameworkElement e,double rise,int delay = 0,int ms = 260) {
        if (Calm) return;
        var shift = new TranslateTransform(0,rise);
        e.RenderTransform = shift; e.Opacity = 0;
        var fade = new DoubleAnimation(0,1,TimeSpan.FromMilliseconds(ms)) { EasingFunction = Ease, BeginTime = From(delay) };
        var move = new DoubleAnimation(rise,0,TimeSpan.FromMilliseconds(ms + 60)) { EasingFunction = Ease, BeginTime = From(delay) };
        e.BeginAnimation(UIElement.OpacityProperty,fade);
        shift.BeginAnimation(TranslateTransform.YProperty,move);
    }
    internal static void Slide(FrameworkElement e,double dx) {
        if (Calm) return;
        var shift = new TranslateTransform(dx,0);
        e.RenderTransform = shift; e.Opacity = 0;
        e.BeginAnimation(UIElement.OpacityProperty,new DoubleAnimation(0,1,TimeSpan.FromMilliseconds(220)) { EasingFunction = Ease });
        shift.BeginAnimation(TranslateTransform.XProperty,new DoubleAnimation(dx,0,TimeSpan.FromMilliseconds(320)) { EasingFunction = Ease });
    }
    internal static Brush Shimmer(Palette p) {
        var brush = new LinearGradientBrush { StartPoint = new Point(0,0.5), EndPoint = new Point(1,0.5) };
        brush.GradientStops.Add(new GradientStop(p["Field"],0.2));
        brush.GradientStops.Add(new GradientStop(p["Raised"],0.5));
        brush.GradientStops.Add(new GradientStop(p["Field"],0.8));
        var shift = new TranslateTransform();
        brush.RelativeTransform = shift;
        Endless(shift,TranslateTransform.XProperty,new DoubleAnimation(-1,1,TimeSpan.FromMilliseconds(1500)) { RepeatBehavior = RepeatBehavior.Forever });
        return brush;
    }
    internal static void Pulse(UIElement e) {
        Endless(e,UIElement.OpacityProperty,new DoubleAnimation(1,0.35,TimeSpan.FromMilliseconds(900)) {
            AutoReverse = true, RepeatBehavior = RepeatBehavior.Forever, EasingFunction = new SineEase { EasingMode = EasingMode.EaseInOut } });
    }
    internal static void Lift(FrameworkElement e,double by = -3) {
        var shift = new TranslateTransform(); e.RenderTransform = shift;
        e.MouseEnter += delegate { To(shift,TranslateTransform.YProperty,by,160); };
        e.MouseLeave += delegate { To(shift,TranslateTransform.YProperty,0,220); };
    }
}

internal sealed class Aspect : Decorator {
    internal double Ratio = 9.0 / 16;
    protected override Size MeasureOverride(Size available) {
        double w = Double.IsInfinity(available.Width) ? 320 : available.Width;
        var size = new Size(w,Math.Round(w * Ratio));
        if (Child != null) Child.Measure(size);
        return size;
    }
    protected override Size ArrangeOverride(Size final) {
        var size = new Size(final.Width,Math.Round(final.Width * Ratio));
        if (Child != null) Child.Arrange(new Rect(size));
        return size;
    }
}

internal sealed class TileGrid : Panel {
    internal double MinTile = 220, Gap = 20;
    int columns = 1; double tile, row, spare;
    protected override Size MeasureOverride(Size available) {
        double width = Double.IsInfinity(available.Width) ? 960 : available.Width;
        columns = Math.Max(1,(int)((width + Gap) / (MinTile + Gap)));
        tile = Math.Floor((width - Gap * (columns - 1)) / columns);
        spare = columns == 1 ? 0 : (width - Gap * (columns - 1) - tile * columns) / (columns - 1);
        row = 0;
        foreach (UIElement child in InternalChildren) {
            child.Measure(new Size(tile,Double.PositiveInfinity));
            if (!(child is FrameworkElement && ((FrameworkElement)child).Tag as string == "filler")) row = Math.Max(row,child.DesiredSize.Height);
        }
        int rows = (InternalChildren.Count + columns - 1) / columns;
        return new Size(width,rows == 0 ? 0 : rows * row + (rows - 1) * Gap);
    }
    protected override Size ArrangeOverride(Size final) {
        for (int i = 0; i < InternalChildren.Count; i++) {
            int c = i % columns, r = i / columns;
            InternalChildren[i].Arrange(new Rect(c * (tile + Gap) + Math.Round(c * spare),r * (row + Gap),tile,row));
        }
        return final;
    }
}
}
