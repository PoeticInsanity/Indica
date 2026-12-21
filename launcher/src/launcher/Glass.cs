// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using Microsoft.Win32;
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Shapes;

namespace Coroq {
public enum GlassKind { Frosted, Clear, Amber }

internal static class Materials {
    internal static bool Reduced = false;
    internal static bool SystemOpaque {
        get {
            if (Contrast) return true;
            try {
                object value = Registry.GetValue(@"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize","EnableTransparency",1);
                return value is int && (int)value == 0;
            } catch (Exception e) { if (e is System.Security.SecurityException || e is UnauthorizedAccessException || e is System.IO.IOException) return false; throw; }
        }
    }
    internal static bool Opaque { get { return Reduced || SystemOpaque; } }
    internal static Color[] Probe;
    internal static Color[] Scheme {
        get {
            return Probe ?? (SystemParameters.HighContrast ? new[]{ SystemColors.WindowColor, SystemColors.WindowTextColor, SystemColors.HighlightColor, SystemColors.HighlightTextColor,
                SystemColors.HotTrackColor, SystemColors.GrayTextColor } : null);
        }
    }
    internal static bool Contrast { get { return Probe != null || SystemParameters.HighContrast; } }
    internal static bool ContrastDark { get { var c = Scheme[0]; return 0.2126 * c.R + 0.7152 * c.G + 0.0722 * c.B < 128; } }
    internal static string Seen { get { var s = Scheme; return s == null ? "" : String.Join(" ",s); } }
    static string Theme(bool dark) { return "glass." + (dark ? "dark" : "light") + "."; }
    internal static Color C(bool dark,string path) { return Tokens.Color(Tokens.Text(Theme(dark) + path)); }
    internal static double N(bool dark,string path) { return Tokens.Number(Theme(dark) + path); }
    internal static Color[] Rim(bool dark) {
        var list = new List<Color>();
        foreach (object c in (System.Collections.ArrayList)Tokens.Get(Theme(dark) + "rim")) list.Add(Tokens.Color((string)c));
        return list.ToArray();
    }
    internal static Brush Frozen(Brush b) { b.Freeze(); return b; }
    internal static Brush Solid(Color c) { return Frozen(new SolidColorBrush(c)); }
}

public sealed class Glass : Grid {
    public static readonly DependencyProperty BackdropProperty = DependencyProperty.RegisterAttached("Backdrop",typeof(UIElement),typeof(Glass),
        new FrameworkPropertyMetadata(null,FrameworkPropertyMetadataOptions.Inherits,(d,e) => { var g = d as Glass; if (g != null) g.Follow(); }));
    public static UIElement GetBackdrop(DependencyObject o) { return (UIElement)o.GetValue(BackdropProperty); }
    public static void SetBackdrop(DependencyObject o,UIElement v) { o.SetValue(BackdropProperty,v); }
    public static readonly DependencyProperty DarkProperty = DependencyProperty.RegisterAttached("Dark",typeof(bool),typeof(Glass),
        new FrameworkPropertyMetadata(true,FrameworkPropertyMetadataOptions.Inherits,(d,e) => { var g = d as Glass; if (g != null) g.Paint(); }));
    public static bool GetDark(DependencyObject o) { return (bool)o.GetValue(DarkProperty); }
    public static void SetDark(DependencyObject o,bool v) { o.SetValue(DarkProperty,v); }
    public static readonly DependencyProperty KindProperty = DependencyProperty.Register("Kind",typeof(GlassKind),typeof(Glass),
        new FrameworkPropertyMetadata(GlassKind.Frosted,(d,e) => ((Glass)d).Paint()));
    public static readonly DependencyProperty RoleProperty = DependencyProperty.Register("Role",typeof(string),typeof(Glass),
        new FrameworkPropertyMetadata("card",(d,e) => ((Glass)d).Shape()));
    public static readonly DependencyProperty SpreadProperty = DependencyProperty.Register("Spread",typeof(double),typeof(Glass),
        new FrameworkPropertyMetadata(0.0,(d,e) => ((Glass)d).Shape()));
    public static readonly DependencyProperty LitProperty = DependencyProperty.Register("Lit",typeof(bool),typeof(Glass),
        new FrameworkPropertyMetadata(false,(d,e) => ((Glass)d).Light()));
    public static readonly DependencyProperty ShadowProperty = DependencyProperty.Register("Shadow",typeof(bool),typeof(Glass),
        new FrameworkPropertyMetadata(true,(d,e) => ((Glass)d).Paint()));
    public static readonly DependencyProperty VeilProperty = DependencyProperty.Register("Veil",typeof(Brush),typeof(Glass),
        new FrameworkPropertyMetadata(null,(d,e) => ((Glass)d).Paint()));
    public GlassKind Kind { get { return (GlassKind)GetValue(KindProperty); } set { SetValue(KindProperty,value); } }
    public string Role { get { return (string)GetValue(RoleProperty); } set { SetValue(RoleProperty,value); } }
    public double Spread { get { return (double)GetValue(SpreadProperty); } set { SetValue(SpreadProperty,value); } }
    public bool Lit { get { return (bool)GetValue(LitProperty); } set { SetValue(LitProperty,value); } }
    public bool Shadow { get { return (bool)GetValue(ShadowProperty); } set { SetValue(ShadowProperty,value); } }
    public Brush Veil { get { return (Brush)GetValue(VeilProperty); } set { SetValue(VeilProperty,value); } }

    readonly Grid shadowHost = new Grid { IsHitTestVisible = false };
    readonly Border nearShadow = new Border(), farShadow = new Border();
    readonly Grid body = new Grid { IsHitTestVisible = false };
    readonly Grid lens = new Grid { ClipToBounds = true };
    readonly Rectangle seen = new Rectangle();
    readonly Border tint = new Border(), sheen = new Border(), deep = new Border(), glow = new Border(), top = new Border(), rim = new Border();
    readonly Border content = new Border();
    readonly BlurEffect blur = new BlurEffect { KernelType = KernelType.Gaussian, RenderingBias = RenderingBias.Performance };
    Refraction bend;
    VisualBrush picture;
    UIElement following;

    public Glass() {
        SnapsToDevicePixels = true;
        shadowHost.Children.Add(farShadow); shadowHost.Children.Add(nearShadow);
        lens.Children.Add(seen);
        body.Children.Add(lens);
        body.Children.Add(tint); body.Children.Add(sheen); body.Children.Add(deep);
        body.Children.Add(glow); body.Children.Add(top); body.Children.Add(rim);
        Children.Add(shadowHost); Children.Add(body); Children.Add(content);
        SizeChanged += (s,e) => { Shape(); if (Math.Abs(e.NewSize.Height - e.PreviousSize.Height) > 0.5) Paint(); else Place(); };
        Loaded += delegate { Follow(); Paint(); };
        Unloaded += delegate { Release(); };
        Paint();
    }
    public UIElement Child { get { return content.Child; } set { content.Child = value; } }
    public Thickness Padding { get { return content.Padding; } set { content.Padding = value; } }

    double R { get { return Theme.Fit(Math.Max(0,Theme.Radius(Role) + Spread),ActualWidth,ActualHeight); } }
    bool Dark { get { return GetDark(this); } }

    void Shape() {
        double w = ActualWidth, h = ActualHeight;
        if (w <= 0 || h <= 0) return;
        double r = R;
        var corner = new CornerRadius(r);
        foreach (var b in new[]{ tint, sheen, deep, top, rim, nearShadow }) b.CornerRadius = corner;
        glow.CornerRadius = corner;
        farShadow.CornerRadius = new CornerRadius(Math.Max(0,r - 12));
        var shape = new RectangleGeometry(new Rect(0,0,w,h),r,r); shape.Freeze();
        body.Clip = shape;
        var outside = new CombinedGeometry(GeometryCombineMode.Exclude,new RectangleGeometry(new Rect(-80,-60,w + 160,h + 140)),shape); outside.Freeze();
        shadowHost.Clip = outside;
        if (bend != null) bend.Fit(w,h,r);
    }

    internal void Paint() {
        bool dark = Dark, opaque = Materials.Opaque, contrast = Materials.Contrast;
        var kind = Kind;
        string m = kind == GlassKind.Amber ? "amber." : kind == GlassKind.Clear ? "clear." : "frosted.";
        if (kind == GlassKind.Amber) {
            var fill = new LinearGradientBrush { StartPoint = new Point(0,0.4), EndPoint = new Point(1,0.6) };
            fill.GradientStops.Add(new GradientStop(contrast ? Materials.Scheme[2] : opaque ? Tokens.Color("#FFA667") : Materials.C(dark,"amber.from"),0));
            fill.GradientStops.Add(new GradientStop(contrast ? Materials.Scheme[2] : opaque ? Tokens.Color("#FF8A3D") : Materials.C(dark,"amber.to"),1));
            tint.Background = Veil ?? Materials.Frozen(fill);
            sheen.Background = Fade(Materials.C(dark,"amber.sheen"),0.5);
            deep.Background = Rise(Materials.C(dark,"amber.dense"),14);
            glow.BorderBrush = Materials.Solid(Materials.C(dark,"amber.glow"));
            top.BorderBrush = Materials.Solid(Materials.C(dark,"amber.top"));
            rim.BorderBrush = Materials.Solid(Materials.C(dark,"amber.edge"));
            rim.Opacity = 1;
        } else {
            tint.Background = Veil ?? Materials.Solid(contrast ? Materials.Scheme[0] : opaque ? Tokens.Color(Tokens.Text("glass." + (dark ? "dark" : "light") + ".opaque")) : Materials.C(dark,m + "tint"));
            sheen.Background = Fade(Materials.C(dark,"sheen"),0.48);
            deep.Background = Rise(Soft(Materials.C(dark,"dense"),0.5),18);
            glow.BorderBrush = Materials.Solid(Materials.C(dark,"glow"));
            top.BorderBrush = Materials.Solid(Materials.C(dark,"top"));
            var colours = Materials.Rim(dark);
            var edge = new LinearGradientBrush { StartPoint = new Point(0,0), EndPoint = new Point(1,1) };
            double[] at = {0,0.24,0.5,0.8,1};
            for (int i = 0; i < colours.Length && i < at.Length; i++) edge.GradientStops.Add(new GradientStop(colours[i],at[i]));
            rim.BorderBrush = Materials.Frozen(edge);
            rim.Opacity = following == null ? 0.55 : 0.85;
        }
        top.BorderThickness = new Thickness(0,1,0,0);
        rim.BorderThickness = new Thickness(1);
        glow.BorderThickness = new Thickness(1);
        glow.Margin = new Thickness(0);
        blur.Radius = Math.Max(0,Materials.N(dark,m + "blur") * 3);
        bool shadows = Shadow && !contrast;
        shadowHost.Visibility = shadows ? Visibility.Visible : Visibility.Collapsed;
        if (shadows) {
            var near = new DropShadowEffect { Color = Opaque(Materials.C(dark,"shadow.near.color")), Opacity = Materials.C(dark,"shadow.near.color").A / 255.0,
                BlurRadius = Materials.N(dark,"shadow.near.blur") * 2, ShadowDepth = Materials.N(dark,"shadow.near.y"), Direction = 270, RenderingBias = RenderingBias.Performance };
            var far = new DropShadowEffect { Color = Opaque(Materials.C(dark,"shadow.far.color")), Opacity = Materials.C(dark,"shadow.far.color").A / 255.0 * (dark ? 1 : 0.6),
                BlurRadius = Materials.N(dark,"shadow.far.blur"), ShadowDepth = Materials.N(dark,"shadow.far.y"), Direction = 270, RenderingBias = RenderingBias.Performance };
            nearShadow.Background = Materials.Solid(Colors.Black); nearShadow.Effect = near;
            double spread = -Materials.N(dark,"shadow.far.spread");
            farShadow.Background = Materials.Solid(Colors.Black); farShadow.Effect = far; farShadow.Margin = new Thickness(spread,spread,spread,spread);
            if (kind == GlassKind.Amber) {
                var halo = Materials.C(dark,"amber.halo");
                farShadow.Effect = new DropShadowEffect { Color = Opaque(halo), Opacity = halo.A / 255.0, BlurRadius = 30, ShadowDepth = 10, Direction = 270, RenderingBias = RenderingBias.Performance };
            }
        }
        if (contrast) {
            rim.BorderBrush = Materials.Solid(Materials.Scheme[1]); rim.BorderThickness = new Thickness(1.5); rim.Opacity = 1;
            sheen.Visibility = deep.Visibility = glow.Visibility = top.Visibility = Visibility.Collapsed;
        } else {
            sheen.Visibility = deep.Visibility = glow.Visibility = top.Visibility = Visibility.Visible;
            if (opaque) { sheen.Visibility = Visibility.Collapsed; glow.Visibility = Visibility.Collapsed; }
        }
        Light();
        Place();
    }
    static Color Opaque(Color c) { return Color.FromRgb(c.R,c.G,c.B); }
    static Color Soft(Color c,double share) { return Color.FromArgb((byte)Math.Round(c.A * share),c.R,c.G,c.B); }
    Brush Fade(Color c,double until) {
        double h = Math.Max(1,ActualHeight);
        until = Math.Min(until,SheenDepth / h);
        var b = new LinearGradientBrush { StartPoint = new Point(0.5,0), EndPoint = new Point(0.5,1) };
        b.GradientStops.Add(new GradientStop(c,0)); b.GradientStops.Add(new GradientStop(Color.FromArgb(0,c.R,c.G,c.B),until));
        return Materials.Frozen(b);
    }
    const double SheenDepth = 44, DenseDepth = 12;
    Brush Rise(Color c,double depth) {
        double h = Math.Max(1,ActualHeight);
        var b = new LinearGradientBrush { StartPoint = new Point(0.5,0), EndPoint = new Point(0.5,1) };
        b.GradientStops.Add(new GradientStop(Color.FromArgb(0,c.R,c.G,c.B),Math.Max(0,1 - Math.Min(depth,DenseDepth) / h)));
        b.GradientStops.Add(new GradientStop(c,1));
        return Materials.Frozen(b);
    }
    void Light() {
        if (Kind == GlassKind.Amber || Materials.Contrast) return;
        rim.Opacity = Lit ? 1 : following == null ? 0.55 : 0.85;
        top.Opacity = Lit ? 1 : 0.9;
    }

    void Follow() {
        var next = Materials.Opaque ? null : GetBackdrop(this);
        if (next == following && picture != null) { Place(); return; }
        Release();
        following = next;
        if (following == null || IsAncestorOf(following) || following.IsAncestorOf(this)) { following = null; lens.Visibility = Visibility.Collapsed; return; }
        picture = new VisualBrush(following) { ViewboxUnits = BrushMappingMode.Absolute, ViewportUnits = BrushMappingMode.RelativeToBoundingBox, Stretch = Stretch.Fill,
            AlignmentX = AlignmentX.Left, AlignmentY = AlignmentY.Top };
        RenderOptions.SetCachingHint(picture,CachingHint.Cache);
        seen.Fill = picture;
        seen.Effect = blur;
        lens.Visibility = Visibility.Visible;
        if (Refraction.Available && Role != "tag") {
            if (bend == null) bend = new Refraction();
            bend.Strength = Kind == GlassKind.Amber ? Materials.N(Dark,"amber.refraction") : Materials.N(Dark,"refraction");
            bend.Bevel = Kind == GlassKind.Amber ? Materials.N(Dark,"amber.bevel") : Materials.N(Dark,"bevel");
            bend.Saturation = Materials.N(Dark,"saturate");
            lens.Effect = bend;
            bend.Fit(ActualWidth,ActualHeight,R);
        } else lens.Effect = null;
        var fe = following as FrameworkElement;
        if (fe != null) fe.SizeChanged += BackdropMoved;
        LayoutUpdated += Moved;
        Light();
        Place();
    }
    void Release() {
        var fe = following as FrameworkElement;
        if (fe != null) fe.SizeChanged -= BackdropMoved;
        LayoutUpdated -= Moved;
        following = null;
        if (picture != null) { seen.Fill = null; seen.Effect = null; picture = null; }
    }
    void BackdropMoved(object sender,SizeChangedEventArgs e) { Place(); }
    Rect placed;
    void Moved(object sender,EventArgs e) { Place(); }
    void Place() {
        if (picture == null || following == null || ActualWidth <= 0 || ActualHeight <= 0) return;
        Rect at;
        try { at = TransformToVisual(following).TransformBounds(new Rect(0,0,ActualWidth,ActualHeight)); }
        catch (InvalidOperationException) { return; }
        if (at.Width <= 0 || at.Height <= 0) return;
        double m = Math.Ceiling(blur.Radius);
        var view = new Rect(at.X - m,at.Y - m,at.Width + 2 * m,at.Height + 2 * m);
        if (view == placed) return;
        placed = view;
        picture.Viewbox = view;
        double sx = m * ActualWidth / at.Width, sy = m * ActualHeight / at.Height;
        seen.Margin = new Thickness(-sx,-sy,-sx,-sy);
    }
}

public sealed class Refraction : ShaderEffect {
    static readonly PixelShader shader = Load();
    static PixelShader Load() {
        try {
            using (var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("glass.ps")) {
                if (stream == null) return null;
                var ps = new PixelShader();
                ps.SetStreamSource(stream);
                ps.Freeze();
                return ps;
            }
        } catch (Exception e) { if (e is System.IO.IOException || e is InvalidOperationException || e is ArgumentException) return null; throw; }
    }
    internal static bool Available { get { return shader != null && RenderCapability.IsPixelShaderVersionSupported(2,0); } }
    public static readonly DependencyProperty InputProperty = RegisterPixelShaderSamplerProperty("Input",typeof(Refraction),0);
    public static readonly DependencyProperty SizeProperty = DependencyProperty.Register("Size",typeof(Point),typeof(Refraction),
        new UIPropertyMetadata(new Point(1,1),PixelShaderConstantCallback(0)));
    public static readonly DependencyProperty ShapeProperty = DependencyProperty.Register("Shape",typeof(Point),typeof(Refraction),
        new UIPropertyMetadata(new Point(0,1),PixelShaderConstantCallback(1)));
    public static readonly DependencyProperty BendProperty = DependencyProperty.Register("Bend",typeof(Point),typeof(Refraction),
        new UIPropertyMetadata(new Point(0,1),PixelShaderConstantCallback(2)));
    public Brush Input { get { return (Brush)GetValue(InputProperty); } set { SetValue(InputProperty,value); } }
    public Point Size { get { return (Point)GetValue(SizeProperty); } set { SetValue(SizeProperty,value); } }
    public Point Shape { get { return (Point)GetValue(ShapeProperty); } set { SetValue(ShapeProperty,value); } }
    public Point Bend { get { return (Point)GetValue(BendProperty); } set { SetValue(BendProperty,value); } }
    internal double Strength = 22, Bevel = 26, Saturation = 1.6;
    double radius;
    public Refraction() {
        PixelShader = shader;
        UpdateShaderValue(InputProperty); UpdateShaderValue(SizeProperty); UpdateShaderValue(ShapeProperty); UpdateShaderValue(BendProperty);
    }
    internal void Fit(double w,double h,double r) {
        if (w <= 0 || h <= 0) return;
        radius = r;
        Size = new Point(w,h);
        Shape = new Point(r,Math.Max(1,Math.Min(Bevel,Math.Min(w,h) / 2)));
        Bend = new Point(Strength,Saturation);
    }
}
}
