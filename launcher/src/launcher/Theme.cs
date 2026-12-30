// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Reflection;
using System.Security.Cryptography;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Imaging;
using Path = System.Windows.Shapes.Path;

namespace Coroq {
internal static class FontPlace { internal static bool Temporary; internal static Func<string> Local = null; }

internal static class Theme {
    internal static readonly FontFamily Display, Title, Text, Mono, Pixel;
    internal static readonly FontFamily DisplayPlain, TextPlain, MonoPlain;
    internal static readonly Geometry Leaf, LeafVeins, LeafStem, Symbol;
    static readonly string[] fontFiles = {"ArchivoExpanded-ExtraBold.ttf","ArchivoSemiExpanded-Bold.ttf","IBMPlexSans-Regular.ttf",
        "IBMPlexSans-Medium.ttf","IBMPlexSans-SemiBold.ttf","IBMPlexMono-Regular.ttf","IBMPlexMono-Medium.ttf","IBMPlexMono-SemiBold.ttf"};
    internal const string ChineseFaces = "Microsoft YaHei UI, Microsoft YaHei, DengXian, SimHei, SimSun, Noto Sans CJK SC";
    static Theme() {
        string folder = FontFolder();
        Func<string,string,FontFamily> family = (name,fallback) => folder == null ? new FontFamily(fallback) :
            new FontFamily(new Uri(folder + System.IO.Path.DirectorySeparatorChar),"./#" + name + ", " + fallback);
        Func<string,string> fallbackNames = role => Tokens.Text("font." + role + ".fallback") +
            (InterfaceLanguages.Extended && role != "pixel" ? ", " + ChineseFaces : "");
        Func<string,FontFamily> face = role => family(Tokens.Text("font." + role + ".family"),fallbackNames(role));
        Display = face("display"); Title = face("title"); Text = face("text"); Mono = face("mono"); Pixel = face("pixel");
        Func<string,FontFamily> plain = role => new FontFamily(fallbackNames(role));
        DisplayPlain = plain("display"); TextPlain = plain("text"); MonoPlain = plain("mono");
        Leaf = LeafFan(); LeafVeins = LeafStrokes(false); LeafStem = LeafStrokes(true); Symbol = Leaf;
    }
    static string FontFolder() {
        try {
            var assembly = Assembly.GetExecutingAssembly();
            byte[][] data = new byte[fontFiles.Length][];
            using (var sha = SHA256.Create()) {
                for (int i = 0; i < fontFiles.Length; i++) {
                    using (var stream = assembly.GetManifestResourceStream(fontFiles[i])) {
                        if (stream == null) return null;
                        var copy = new MemoryStream(); stream.CopyTo(copy); data[i] = copy.ToArray();
                    }
                    sha.TransformBlock(data[i],0,data[i].Length,null,0);
                }
                sha.TransformFinalBlock(new byte[0],0,0);
                string id = BitConverter.ToString(sha.Hash,0,6).Replace("-","").ToLowerInvariant();
                foreach (string root in new[]{FontPlace.Temporary ? null : LocalFolder(),System.IO.Path.GetTempPath()}) {
                    if (String.IsNullOrEmpty(root)) continue;
                    try {
                        string dir = System.IO.Path.Combine(root,ProductNames.Product,"fonts",id);
                        Directory.CreateDirectory(dir);
                        for (int i = 0; i < fontFiles.Length; i++) {
                            string file = System.IO.Path.Combine(dir,fontFiles[i]);
                            if (File.Exists(file) && new FileInfo(file).Length == data[i].Length) continue;
                            string part = file + ".part";
                            File.WriteAllBytes(part,data[i]);
                            if (File.Exists(file)) File.Delete(file);
                            File.Move(part,file);
                        }
                        return dir;
                    } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is NotSupportedException)) throw; }
                }
            }
        } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is NotSupportedException || e is ArgumentException)) throw; }
        return null;
    }
    static string LocalFolder() {
        if (FontPlace.Local != null) return FontPlace.Local();
        string profile = Environment.GetEnvironmentVariable("COROQ_PROFILE_DIR");
        if (!String.IsNullOrWhiteSpace(profile) && System.IO.Path.IsPathRooted(profile.Trim())) return System.IO.Path.Combine(profile.Trim(),"Local");
        return Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
    }
    internal static FontWeight WeightOf(string role) { return FontWeight.FromOpenTypeWeight((int)Tokens.Number("font." + role + ".weight")); }
    internal static FontStretch StretchOf(string role) {
        var found = typeof(FontStretches).GetProperty(Tokens.Text("font." + role + ".stretch"),BindingFlags.Public | BindingFlags.Static);
        return found == null ? FontStretches.Normal : (FontStretch)found.GetValue(null,null);
    }
    internal static void Face(TextBlock t,string role,FontFamily family = null) {
        t.FontFamily = family ?? (role == "display" ? Display : Title);
        t.FontWeight = WeightOf(role);
        t.FontStretch = family != null && family != Display && family != Title ? FontStretches.Normal : StretchOf(role);
    }
    internal static bool Short(string title) {
        return !String.IsNullOrEmpty(title) && title.Split(new[]{' ','\u00A0'},StringSplitOptions.RemoveEmptyEntries).Length <= 4;
    }
    internal static FrameworkElement BrandLockup(double width,bool dark) {
        return global::Coroq.BrandLockup.Build(width,dark);
    }
    internal static string Xaml(string text,string assembly) {
        text = text.Replace("@ASSEMBLY@",assembly);
        return System.Text.RegularExpressions.Regex.Replace(text,@"\{\{(ms:|r:)?([A-Za-z0-9.]+)\}\}",m => {
            if (m.Groups[1].Value == "ms:") return TimeSpan.FromMilliseconds(Motion.Calm ? 0 : Tokens.Number(m.Groups[2].Value)).ToString("c",CultureInfo.InvariantCulture);
            if (m.Groups[1].Value == "r:") return Radius(m.Groups[2].Value).ToString(CultureInfo.InvariantCulture);
            object value = Tokens.Get(m.Groups[2].Value);
            var map = value as Dictionary<string,object>;
            if (map != null && map.ContainsKey("value")) value = map["value"];
            return Convert.ToString(value,CultureInfo.InvariantCulture);
        });
    }

    internal static double Radius(string role) {
        if (String.IsNullOrEmpty(role)) return 0;
        return Tokens.Number("shape.scale." + Tokens.Text("shape.role." + role));
    }
    internal static CornerRadius Round(string role) { return new CornerRadius(Radius(role)); }
    internal static CornerRadius Round(string role,double inset) { return new CornerRadius(Math.Max(0,Radius(role) - inset)); }
    internal static CornerRadius RoundFit(string role,double width,double height) { return new CornerRadius(Fit(Radius(role),width,height)); }
    internal static CornerRadius RoundCapsule(double band) { return new CornerRadius(Fit(Radius("segment"),band,band)); }
    internal const double ThinShare = 0.375;
    internal static double Fit(double radius,double width,double height) { return Math.Max(0,Math.Min(radius,Math.Min(width,height) * ThinShare)); }
    internal static void CutRound(RectangleGeometry hole,string role,Size size) { hole.RadiusX = hole.RadiusY = Fit(Radius(role),size.Width,size.Height); }
    internal static T ClipRound<T>(T element,string role) where T : FrameworkElement {
        SizeChangedEventHandler fit = delegate {
            double w = element.ActualWidth, h = element.ActualHeight;
            if (w <= 0 || h <= 0) return;
            double r = Fit(Radius(role),w,h);
            var g = new RectangleGeometry(new Rect(0,0,w,h),r,r); g.Freeze();
            element.Clip = g;
        };
        element.SizeChanged += fit;
        return element;
    }
    internal static double RingRoom { get { return Tokens.Number("shape.focusRing.offset") + Tokens.Number("shape.focusRing.width"); } }
    internal static void RoomForRings(FrameworkElement scroll,FrameworkElement content,double beside = 0) {
        double room = RingRoom, side = room + beside; var outer = scroll.Margin; var inner = content.Margin;
        scroll.Margin = new Thickness(outer.Left - side,outer.Top - room,outer.Right - side,outer.Bottom - room);
        content.Margin = new Thickness(inner.Left + side,inner.Top + room,inner.Right + side,inner.Bottom + room);
    }
    internal static Plate Plate(string role) { return new Plate { Role = role }; }
    internal static FrameworkElement Dot(Brush color,bool large = false) {
        return Dot(color,Tokens.Number(large ? "shape.dot.large" : "shape.dot.size"));
    }
    internal static FrameworkElement Dot(Brush color,double size) {
        return new Border { Width = size, Height = size, Background = color, CornerRadius = RoundFit("dot",size,size), VerticalAlignment = VerticalAlignment.Center, SnapsToDevicePixels = true };
    }

    static readonly Dictionary<string,double> lifts = new Dictionary<string,double>();
    internal static double TextLift(FontFamily family,FontWeight weight,double size) {
        string key = family.Source + "|" + weight + "|" + size.ToString(CultureInfo.InvariantCulture);
        double lift;
        if (lifts.TryGetValue(key,out lift)) return lift;
        var face = new Typeface(family,FontStyles.Normal,weight,FontStretches.Normal);
        Func<string,FormattedText> measure = s => new FormattedText(s,CultureInfo.InvariantCulture,FlowDirection.LeftToRight,face,size,Brushes.Black,1.0);
        var x = measure("x"); var caps = measure("H");
        double xTop = x.BuildGeometry(new Point()).Bounds.Top, capTop = caps.BuildGeometry(new Point()).Bounds.Top;
        double middle = ((xTop + capTop) / 2 + x.Baseline) / 2;
        lift = Math.Max(0,middle - x.Height / 2 + Tokens.Number("font.text.lift") * size);
        if (Double.IsNaN(lift) || Double.IsInfinity(lift)) lift = 0;
        lifts[key] = lift;
        return lift;
    }
    internal static void Lift(FrameworkElement fe) {
        var presenter = fe as ContentPresenter;
        if (presenter != null && !(presenter.Content is string)) { fe.RenderTransform = Transform.Identity; return; }
        double size = TextElement.GetFontSize(fe);
        double lift = TextLift(TextElement.GetFontFamily(fe),TextElement.GetFontWeight(fe),size);
        double scale = VisualTreeHelper.GetDpi(fe).DpiScaleY;
        double device = Math.Round(lift * scale);
        fe.RenderTransform = device <= 0 ? Transform.Identity : new TranslateTransform(0,-device / scale);
    }

    internal const double TwoToneFrom = 48;
    static readonly double[][] Leaflets = { new[]{-64.0,42.0/86.0}, new[]{-43.0,58.0/86.0}, new[]{-22.0,74.0/86.0},
        new[]{0.0,1.0}, new[]{22.0,74.0/86.0}, new[]{43.0,58.0/86.0}, new[]{64.0,42.0/86.0} };
    static readonly double[][] LeafCurves = {
        new[]{-6.45,-6.88,-14.19,-13.76,-13.42,-22.36}, new[]{-24.51,-29.24,-24.51,-34.40,-14.96,-37.84},
        new[]{-26.32,-47.30,-23.74,-53.32,-11.87,-58.48}, new[]{-14.19,-68.80,-5.68,-79.12,0.0,-86.0},
        new[]{5.68,-79.12,14.19,-68.80,11.87,-58.48}, new[]{23.74,-53.32,26.32,-47.30,14.96,-37.84},
        new[]{24.51,-34.40,24.51,-29.24,13.42,-22.36}, new[]{14.19,-13.76,6.45,-6.88,0.0,0.0}};
    static readonly double[][] LeafVeinLines = { new[]{0.0,-0.02,0.0,-75.68}, new[]{0.0,-0.20,-14.19,-39.56}, new[]{0.0,-0.20,14.19,-39.56},
        new[]{0.0,-0.40,-11.87,-56.76}, new[]{0.0,-0.40,11.87,-56.76} };
    static Point LeafPoint(double x,double y,double angle) {
        double a = angle * Math.PI / 180.0, sin = Math.Sin(a), cos = Math.Cos(a), ly = y - 14.0;
        return new Point(64.0 + 0.86 * (x * cos - ly * sin),104.0 + 0.86 * (x * sin + ly * cos));
    }
    static Geometry LeafFan() {
        var group = new GeometryGroup { FillRule = FillRule.Nonzero };
        foreach (var leaflet in Leaflets) {
            double angle = leaflet[0], factor = leaflet[1];
            var figure = new PathFigure { StartPoint = LeafPoint(0,2 * factor,angle), IsClosed = true, IsFilled = true };
            double x = 0, y = 2 * factor;
            foreach (var c in LeafCurves) {
                var end = new Point(c[4] * factor,c[5] * factor);
                figure.Segments.Add(new BezierSegment(LeafPoint(c[0] * factor,c[1] * factor,angle),LeafPoint(c[2] * factor,c[3] * factor,angle),LeafPoint(end.X,end.Y,angle),true));
                x = end.X; y = end.Y;
            }
            var path = new PathGeometry(); path.Figures.Add(figure);
            group.Children.Add(path);
        }
        group.Freeze();
        return group;
    }
    static Geometry LeafStrokes(bool stem) {
        var group = new GeometryGroup { FillRule = FillRule.Nonzero };
        if (stem) {
            var figure = new PathFigure { StartPoint = new Point(64,104), IsClosed = false, IsFilled = false };
            figure.Segments.Add(new BezierSegment(new Point(64 + 0.86 * -2,104 + 0.86 * 10),new Point(64 + 0.86 * 2,104 + 0.86 * 18),new Point(64,104 + 0.86 * 28),true));
            var path = new PathGeometry(); path.Figures.Add(figure);
            group.Children.Add(path);
        } else {
            foreach (var leaflet in Leaflets) {
                double angle = leaflet[0], factor = leaflet[1];
                foreach (var line in LeafVeinLines) {
                    var figure = new PathFigure { StartPoint = LeafPoint(line[0] * factor,line[1] * factor,angle), IsClosed = false, IsFilled = false };
                    figure.Segments.Add(new LineSegment(LeafPoint(line[2] * factor,line[3] * factor,angle),true));
                    var path = new PathGeometry(); path.Figures.Add(figure);
                    group.Children.Add(path);
                }
            }
        }
        group.Freeze();
        return group;
    }
    internal static LinearGradientBrush LeafFill() {
        var brush = new LinearGradientBrush { StartPoint = new Point(0,0), EndPoint = new Point(0.25,1) };
        brush.GradientStops.Add(new GradientStop(Color.FromRgb(0xE2,0xB8,0xFF),0));
        brush.GradientStops.Add(new GradientStop(Color.FromRgb(0xB4,0x5C,0xFF),0.45));
        brush.GradientStops.Add(new GradientStop(Color.FromRgb(0x6D,0x28,0xD9),1));
        brush.Freeze();
        return brush;
    }
    internal static LinearGradientBrush LeafVeinFill() {
        var brush = new LinearGradientBrush { StartPoint = new Point(0,0), EndPoint = new Point(0,1) };
        brush.GradientStops.Add(new GradientStop(Color.FromRgb(0xC6,0xFF,0xB0),0));
        brush.GradientStops.Add(new GradientStop(Color.FromRgb(0x4A,0xDE,0x80),1));
        brush.Freeze();
        return brush;
    }
    static Geometry Frozen(string data) { var g = Geometry.Parse(data); g.Freeze(); return g; }
    internal static FrameworkElement Glyph(double height,Brush fill) {
        return new Path { Data = Symbol, Fill = fill, Height = height, Width = height, Stretch = Stretch.Uniform,
            VerticalAlignment = VerticalAlignment.Center, SnapsToDevicePixels = true };
    }
    internal static bool BrandLeaf(double height,Brush fill) {
        var solid = fill as SolidColorBrush;
        return height >= TwoToneFrom && solid != null && (solid.Color == Tokens.Color(Tokens.Text("color.dark.copper.value")) ||
            solid.Color == Tokens.Color(Tokens.Text("color.light.copper.value")));
    }
    internal static Brush DropFor(double height,Brush fill) {
        return BrandLeaf(height,fill) ? LeafFill() : fill;
    }
    internal static FrameworkElement Logo(double height,Brush fill) {
        bool brand = BrandLeaf(height,fill);
        var leaf = new Path { Data = Leaf, Fill = brand ? LeafFill() : fill, SnapsToDevicePixels = true };
        var veins = new Path { Data = LeafVeins, Stroke = brand ? LeafVeinFill() : fill, StrokeThickness = 1.45, StrokeLineJoin = PenLineJoin.Round,
            StrokeStartLineCap = PenLineCap.Round, StrokeEndLineCap = PenLineCap.Round };
        var stem = new Path { Data = LeafStem, Stroke = brand ? LeafVeinFill() : fill, StrokeThickness = 2.75, StrokeStartLineCap = PenLineCap.Round, StrokeEndLineCap = PenLineCap.Round };
        var art = new Canvas { Width = 128, Height = 128 };
        art.Children.Add(leaf); art.Children.Add(veins); art.Children.Add(stem);
        var mark = new Viewbox { Width = height, Height = height, Stretch = Stretch.Uniform, Child = art, VerticalAlignment = VerticalAlignment.Center,
            SnapsToDevicePixels = true };
        System.Windows.Automation.AutomationProperties.SetName(mark,"Indica");
        return mark;
    }
    internal static FrameworkElement Spinner(double size,Brush fill) { return new LoaderMark(size,fill).View; }
}

internal static class Tokens {
    static Dictionary<string,object> root;
    static Dictionary<string,object> Root {
        get {
            if (root != null) return root;
            using (var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("tokens.json")) {
                if (stream == null) throw new InvalidOperationException("design/tokens.json is not in this program");
                using (var reader = new StreamReader(stream))
                    root = new System.Web.Script.Serialization.JavaScriptSerializer().Deserialize<Dictionary<string,object>>(reader.ReadToEnd());
            }
            if (Environment.GetEnvironmentVariable("COROQ_LAUNCHER_PACE") == "0") Take(Map("motion"),Map("motion.former"));
            return root;
        }
    }
    static void Take(Dictionary<string,object> to,Dictionary<string,object> from) {
        foreach (var pair in from) {
            var inner = pair.Value as Dictionary<string,object>;
            if (inner == null) to[pair.Key] = pair.Value; else Take((Dictionary<string,object>)to[pair.Key],inner);
        }
    }
    internal static object Get(string path) {
        object node = Root;
        foreach (string part in path.Split('.')) {
            var map = node as Dictionary<string,object>;
            if (map == null || !map.TryGetValue(part,out node)) throw new InvalidOperationException("design/tokens.json has no " + path);
        }
        return node;
    }
    internal static double Number(string path) { return Convert.ToDouble(Get(path),CultureInfo.InvariantCulture); }
    internal static string Text(string path) { return Convert.ToString(Get(path),CultureInfo.InvariantCulture); }
    internal static Dictionary<string,object> Map(string path) { return (Dictionary<string,object>)Get(path); }
    internal static Color Color(string hex) { return (Color)ColorConverter.ConvertFromString(hex); }
    internal static LinearGradientBrush Gradient(string name,Func<string,Color> named = null,Color[] colours = null) {
        var g = Map("gradient." + name);
        double angle = Convert.ToDouble(g["angle"],CultureInfo.InvariantCulture) * Math.PI / 180;
        double dx = Math.Sin(angle), dy = -Math.Cos(angle);
        var brush = new LinearGradientBrush { StartPoint = new Point(0.5 - dx / 2,0.5 - dy / 2), EndPoint = new Point(0.5 + dx / 2,0.5 + dy / 2) };
        int i = 0;
        foreach (object stop in (System.Collections.ArrayList)g["stops"]) {
            var pair = (System.Collections.ArrayList)stop;
            string c = (string)pair[0];
            var colour = colours != null && i < colours.Length ? colours[i] : c.StartsWith("#") || named == null ? Color(c) : named(c);
            brush.GradientStops.Add(new GradientStop(colour,Convert.ToDouble(pair[1],CultureInfo.InvariantCulture)));
            i++;
        }
        brush.Freeze();
        return brush;
    }
}

internal sealed class Seam : FrameworkElement {
    readonly Brush line;
    internal Seam(Brush line) { this.line = line; IsHitTestVisible = false; }
    internal static T Cut<T>(T page) where T : FrameworkElement {
        page.SizeChanged += delegate { page.Clip = Shape(page.RenderSize,0); };
        return page;
    }
    static Geometry Shape(Size size,double inset) {
        double round = Math.Min(Tokens.Number("shape.seam.radius"),Math.Min(size.Width,size.Height) / 2);
        var g = new RectangleGeometry(new Rect(inset,inset,size.Width + round,size.Height + round),Math.Max(0,round - inset),Math.Max(0,round - inset));
        g.Freeze();
        return g;
    }
    protected override void OnDpiChanged(DpiScale before,DpiScale now) { base.OnDpiChanged(before,now); InvalidateVisual(); }
    protected override void OnRender(DrawingContext dc) {
        double scale = VisualTreeHelper.GetDpi(this).DpiScaleX, thick = Math.Max(1,Math.Round(scale)) / scale;
        dc.DrawGeometry(null,new Pen(line,thick),Shape(RenderSize,thick / 2));
    }
}

public sealed class Plate : Decorator {
    public static readonly DependencyProperty FillProperty = DependencyProperty.Register("Fill",typeof(Brush),typeof(Plate),
        new FrameworkPropertyMetadata(null,FrameworkPropertyMetadataOptions.AffectsRender));
    public static readonly DependencyProperty StrokeProperty = DependencyProperty.Register("Stroke",typeof(Brush),typeof(Plate),
        new FrameworkPropertyMetadata(null,FrameworkPropertyMetadataOptions.AffectsRender));
    public static readonly DependencyProperty StrokeThicknessProperty = DependencyProperty.Register("StrokeThickness",typeof(double),typeof(Plate),
        new FrameworkPropertyMetadata(1.0,FrameworkPropertyMetadataOptions.AffectsRender));
    public static readonly DependencyProperty RoleProperty = DependencyProperty.Register("Role",typeof(string),typeof(Plate),
        new FrameworkPropertyMetadata("card",FrameworkPropertyMetadataOptions.AffectsRender | FrameworkPropertyMetadataOptions.AffectsArrange));
    public static readonly DependencyProperty SpreadProperty = DependencyProperty.Register("Spread",typeof(double),typeof(Plate),
        new FrameworkPropertyMetadata(0.0,FrameworkPropertyMetadataOptions.AffectsRender | FrameworkPropertyMetadataOptions.AffectsArrange));
    public static readonly DependencyProperty DashesProperty = DependencyProperty.Register("Dashes",typeof(DoubleCollection),typeof(Plate),
        new FrameworkPropertyMetadata(null,FrameworkPropertyMetadataOptions.AffectsRender));
    public static readonly DependencyProperty PaddingProperty = DependencyProperty.Register("Padding",typeof(Thickness),typeof(Plate),
        new FrameworkPropertyMetadata(new Thickness(0),FrameworkPropertyMetadataOptions.AffectsMeasure));
    public static readonly DependencyProperty ClipContentProperty = DependencyProperty.Register("ClipContent",typeof(bool),typeof(Plate),
        new FrameworkPropertyMetadata(false,FrameworkPropertyMetadataOptions.AffectsArrange));
    public Brush Fill { get { return (Brush)GetValue(FillProperty); } set { SetValue(FillProperty,value); } }
    public Brush Stroke { get { return (Brush)GetValue(StrokeProperty); } set { SetValue(StrokeProperty,value); } }
    public double StrokeThickness { get { return (double)GetValue(StrokeThicknessProperty); } set { SetValue(StrokeThicknessProperty,value); } }
    public string Role { get { return (string)GetValue(RoleProperty); } set { SetValue(RoleProperty,value); } }
    public double Spread { get { return (double)GetValue(SpreadProperty); } set { SetValue(SpreadProperty,value); } }
    public Thickness Padding { get { return (Thickness)GetValue(PaddingProperty); } set { SetValue(PaddingProperty,value); } }
    public DoubleCollection Dashes { get { return (DoubleCollection)GetValue(DashesProperty); } set { SetValue(DashesProperty,value); } }
    public bool ClipContent { get { return (bool)GetValue(ClipContentProperty); } set { SetValue(ClipContentProperty,value); } }
    public double Radius { get { return Math.Max(0,Theme.Radius(Role) + Spread); } }

    protected override Size MeasureOverride(Size available) {
        var p = Padding;
        double w = p.Left + p.Right, h = p.Top + p.Bottom;
        if (Child == null) return new Size(w,h);
        Child.Measure(new Size(Math.Max(0,available.Width - w),Math.Max(0,available.Height - h)));
        return new Size(Child.DesiredSize.Width + w,Child.DesiredSize.Height + h);
    }
    protected override Size ArrangeOverride(Size final) {
        if (Child == null) return final;
        var p = Padding;
        var inner = new Rect(p.Left,p.Top,Math.Max(0,final.Width - p.Left - p.Right),Math.Max(0,final.Height - p.Top - p.Bottom));
        Child.Arrange(inner);
        if (ClipContent) {
            var g = Outline(final,Radius,0).Clone();
            g.Transform = new TranslateTransform(-inner.X,-inner.Y);
            g.Freeze();
            Child.Clip = g;
        }
        return final;
    }
    protected override void OnRender(DrawingContext dc) {
        var stroke = Stroke; double t = stroke == null ? 0 : StrokeThickness;
        if (Fill == null && t <= 0) return;
        if (Fill != null) dc.DrawGeometry(Fill,null,Outline(RenderSize,Radius,0));
        if (t <= 0) return;
        var pen = new Pen(stroke,t);
        if (Dashes != null) pen.DashStyle = new DashStyle(Dashes,0);
        dc.DrawGeometry(null,pen,Outline(RenderSize,Radius,t / 2));
    }
    internal static Geometry Outline(Size size,double radius,double inset) {
        double w = size.Width - 2 * inset, h = size.Height - 2 * inset;
        if (w <= 0 || h <= 0) return Geometry.Empty;
        double r = Math.Max(0,Theme.Fit(radius,size.Width,size.Height) - inset);
        var g = new RectangleGeometry(new Rect(inset,inset,w,h),r,r);
        g.Freeze();
        return g;
    }
}

internal sealed class BarFill : FrameworkElement {
    readonly ScaleTransform level;
    Brush paint;
    internal BarFill(ScaleTransform level,Brush paint = null) {
        this.level = level; this.paint = paint; IsHitTestVisible = false;
        level.Changed += delegate { InvalidateVisual(); };
    }
    internal Brush Paint { get { return paint; } set { if (paint != value) { paint = value; InvalidateVisual(); } } }
    internal Rect Filled { get { return new Rect(0,0,ActualWidth * Math.Max(0,Math.Min(1,level.ScaleX)),ActualHeight); } }
    protected override void OnRender(DrawingContext dc) {
        if (paint != null) dc.DrawGeometry(paint,null,Plate.Outline(Filled.Size,Theme.Radius("bar"),0));
    }
}

internal static class FieldMenu {
    static Func<string,string> word, withCtrl;
    static FieldMenu() {
        EventManager.RegisterClassHandler(typeof(TextBox),FrameworkElement.ContextMenuOpeningEvent,new ContextMenuEventHandler((s,e) => { var box = (TextBox)s; box.ContextMenu = For(box); }));
    }
    internal static void Speak(Func<string,string> words,Func<string,string> keys) { word = words; withCtrl = keys; }
    internal static bool Holds(KeyEventArgs e) {
        var box = e.OriginalSource as TextBox;
        if (box == null || box.ContextMenu == null || !box.ContextMenu.IsOpen) return e.OriginalSource is MenuItem || e.OriginalSource is ContextMenu;
        if (e.Key == Key.Escape) { box.ContextMenu.IsOpen = false; e.Handled = true; }
        return true;
    }
    internal static ContextMenu For(TextBox box) {
        var menu = new ContextMenu { HorizontalOffset = -12, VerticalOffset = -8 };
        Action<string,string,ICommand> add = (name,key,command) => {
            var item = new MenuItem { Header = word(name), CommandTarget = box, Command = command };
            if (withCtrl != null) item.InputGestureText = withCtrl(key);
            menu.Items.Add(item);
        };
        if (!box.IsReadOnly) add("cut","X",ApplicationCommands.Cut);
        add("copy","C",ApplicationCommands.Copy);
        if (!box.IsReadOnly) add("paste","V",ApplicationCommands.Paste);
        add("selectAll","A",ApplicationCommands.SelectAll);
        return menu;
    }
}

public static class Kit {
    public static readonly DependencyProperty RoleProperty = DependencyProperty.RegisterAttached("Role",typeof(string),typeof(Kit),new FrameworkPropertyMetadata("button"));
    public static string GetRole(DependencyObject o) { return (string)o.GetValue(RoleProperty); }
    public static void SetRole(DependencyObject o,string v) { o.SetValue(RoleProperty,v); }
    public static readonly DependencyProperty IconBrushProperty = DependencyProperty.RegisterAttached("IconBrush",typeof(Brush),typeof(Kit),new FrameworkPropertyMetadata(null));
    public static Brush GetIconBrush(DependencyObject o) { return (Brush)o.GetValue(IconBrushProperty); }
    public static void SetIconBrush(DependencyObject o,Brush v) { o.SetValue(IconBrushProperty,v); }
    public static readonly DependencyProperty SheenProperty = DependencyProperty.RegisterAttached("Sheen",typeof(Brush),typeof(Kit),new FrameworkPropertyMetadata(null));
    public static Brush GetSheen(DependencyObject o) { return (Brush)o.GetValue(SheenProperty); }
    public static void SetSheen(DependencyObject o,Brush v) { o.SetValue(SheenProperty,v); }
    public static readonly DependencyProperty WashProperty = DependencyProperty.RegisterAttached("Wash",typeof(Brush),typeof(Kit),new FrameworkPropertyMetadata(null));
    public static Brush GetWash(DependencyObject o) { return (Brush)o.GetValue(WashProperty); }
    public static void SetWash(DependencyObject o,Brush v) { o.SetValue(WashProperty,v); }
    public static readonly DependencyProperty KeysProperty = DependencyProperty.RegisterAttached("Keys",typeof(string),typeof(Kit),new FrameworkPropertyMetadata(""));
    public static string GetKeys(DependencyObject o) { return (string)o.GetValue(KeysProperty); }
    public static void SetKeys(DependencyObject o,string v) { o.SetValue(KeysProperty,v); }
    public static readonly DependencyProperty BesideProperty = DependencyProperty.RegisterAttached("Beside",typeof(string),typeof(Kit),new FrameworkPropertyMetadata(""));
    public static string GetBeside(DependencyObject o) { return (string)o.GetValue(BesideProperty); }
    public static void SetBeside(DependencyObject o,string v) { o.SetValue(BesideProperty,v); }
    public static readonly DependencyProperty ReasonProperty = DependencyProperty.RegisterAttached("Reason",typeof(string),typeof(Kit),new FrameworkPropertyMetadata(""));
    public static string GetReason(DependencyObject o) { return (string)o.GetValue(ReasonProperty); }
    public static void SetReason(DependencyObject o,string v) { o.SetValue(ReasonProperty,v); }
    public static readonly DependencyProperty KeyedProperty = DependencyProperty.RegisterAttached("Keyed",typeof(bool),typeof(Kit),new FrameworkPropertyMetadata(false));
    public static bool GetKeyed(DependencyObject o) { return (bool)o.GetValue(KeyedProperty); }
    public static void SetKeyed(DependencyObject o,bool v) { o.SetValue(KeyedProperty,v); }
    internal static Func<bool> ByKeys = () => InputManager.Current.MostRecentInputDevice is KeyboardDevice;
    static Kit() {
        Action<DependencyObject,bool> say = (o,on) => { if (GetKeyed(o) != on) SetKeyed(o,on); };
        EventManager.RegisterClassHandler(typeof(Control),Keyboard.GotKeyboardFocusEvent,new KeyboardFocusChangedEventHandler((s,e) => say((DependencyObject)s,ByKeys())),true);
        EventManager.RegisterClassHandler(typeof(Control),Keyboard.LostKeyboardFocusEvent,new KeyboardFocusChangedEventHandler((s,e) => { if (!((UIElement)s).IsKeyboardFocusWithin) say((DependencyObject)s,false); }),true);
        EventManager.RegisterClassHandler(typeof(Control),Mouse.PreviewMouseDownEvent,new MouseButtonEventHandler((s,e) => say((DependencyObject)s,false)),true);
    }
    internal static void PadAsKeys() {
        var recent = typeof(InputManager).GetProperty("MostRecentInputDevice");
        var set = recent == null ? null : recent.GetSetMethod(true);
        if (set != null) set.Invoke(InputManager.Current,new object[]{ Keyboard.PrimaryDevice });
    }
    public static readonly DependencyProperty CenterTextProperty = DependencyProperty.RegisterAttached("CenterText",typeof(bool),typeof(Kit),
        new FrameworkPropertyMetadata(false,(d,e) => {
            var fe = d as FrameworkElement;
            if (fe == null || !(bool)e.NewValue) return;
            fe.Loaded += delegate { Theme.Lift(fe); };
            if (fe.IsLoaded) Theme.Lift(fe);
        }));
    public static bool GetCenterText(DependencyObject o) { return (bool)o.GetValue(CenterTextProperty); }
    public static void SetCenterText(DependencyObject o,bool v) { o.SetValue(CenterTextProperty,v); }
    internal static bool Cut(TextBlock text) {
        if (text.TextTrimming == TextTrimming.None || text.ActualWidth <= 0 || String.IsNullOrEmpty(text.Text)) return false;
        var shape = new FormattedText(text.Text,CultureInfo.InvariantCulture,FlowDirection.LeftToRight,new Typeface(text.FontFamily,text.FontStyle,text.FontWeight,text.FontStretch),text.FontSize,Brushes.Black,1.0);
        if (text.TextWrapping == TextWrapping.NoWrap) return shape.WidthIncludingTrailingWhitespace > text.ActualWidth + 0.5;
        double line = shape.Height;
        shape.MaxTextWidth = text.ActualWidth;
        return Math.Round(shape.Height / line) * text.LineHeight > text.ActualHeight + 0.5;
    }
    internal static void TipWhenCut(TextBlock text,FrameworkElement over = null) {
        text.SizeChanged += delegate { (over ?? text).ToolTip = Cut(text) ? text.Text : null; };
    }
}
}
