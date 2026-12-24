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
internal static class FontPlace { internal static bool Temporary; }

internal static class Theme {
    internal static readonly FontFamily Display, Title, Text, Mono, Pixel, Wordmark;
    internal static readonly FontFamily DisplayPlain, TextPlain, MonoPlain;
    internal static readonly Geometry Leaf, LeafVeins, LeafStem, Symbol;
    static readonly string[] fontFiles = {"ArchivoExpanded-ExtraBold.ttf","ArchivoSemiExpanded-Bold.ttf","IndicaWordmark.ttf","IBMPlexSans-Regular.ttf",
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
        Wordmark = folder == null ? new FontFamily("Segoe UI") : new FontFamily(new Uri(folder + System.IO.Path.DirectorySeparatorChar),"./#Overlay ItalicBlack, Segoe UI");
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
                        string dir = System.IO.Path.Combine(root,"Indica","fonts",id);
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
    internal static FrameworkElement Logotype(double size,Brush ink,FontFamily family = null) {
        double height = Math.Round(size * WordmarkCap * 2) / 2;
        var face = new Typeface(Wordmark,FontStyles.Italic,FontWeights.Black,FontStretches.Normal);
        var built = new FormattedText("INDICA",CultureInfo.InvariantCulture,FlowDirection.LeftToRight,face,100,Brushes.Black,1.0).BuildGeometry(new Point());
        Rect caps = built.Bounds;
        double scale = caps.Height > 0 ? height / caps.Height : 1;
        var word = new Path { Data = built, Fill = ink, SnapsToDevicePixels = true,
            RenderTransform = new MatrixTransform(scale,0,0,scale,-caps.X * scale,-caps.Y * scale) };
        var box = new Canvas { Width = caps.Width * scale, Height = height,
            VerticalAlignment = VerticalAlignment.Center, HorizontalAlignment = HorizontalAlignment.Left };
        box.Children.Add(word);
        System.Windows.Automation.AutomationProperties.SetName(box,"Indica");
        return box;
    }
    const double WordmarkCap = 0.72;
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

    const string WordmarkConservative = "F1 M216.75 103.5Q202.3 103.5 192.68 99.45Q183.07 95.4 178.29 87.48Q173.5 79.55 173.5 67.9Q173.5 50.85 184.58 41.6Q195.65 32.35 216.81 32.35Q228.63 32.35 237.61 35.89Q246.6 39.43 251.66 45.88Q256.72 52.32 256.72 61.07H236.87Q236.87 56.83 234.31 53.78Q231.76 50.73 227.18 49.08Q222.6 47.44 216.45 47.44Q209.32 47.44 204.4 49.85Q199.47 52.27 196.95 56.58Q194.43 60.89 194.43 66.6V69.1Q194.43 74.75 196.95 79.11Q199.47 83.47 204.34 85.94Q209.21 88.41 216.23 88.41Q222.84 88.41 227.58 86.84Q232.31 85.27 234.87 82.28Q237.43 79.28 237.43 75.08H256.76Q256.76 83.58 251.89 89.99Q247.02 96.41 238.05 99.96Q229.09 103.5 216.75 103.5ZM314.79 103.5Q300.96 103.5 290.82 99.27Q280.68 95.04 275.19 87.09Q269.7 79.14 269.7 67.95Q269.7 56.66 275.19 48.71Q280.68 40.75 290.82 36.55Q300.96 32.35 314.79 32.35Q328.8 32.35 338.89 36.55Q348.98 40.75 354.47 48.71Q359.95 56.66 359.95 67.95Q359.95 79.14 354.47 87.09Q348.98 95.04 338.89 99.27Q328.8 103.5 314.79 103.5ZM314.83 88.41Q320.21 88.41 324.65 87.09Q329.09 85.77 332.32 83.26Q335.54 80.75 337.28 77.13Q339.03 73.51 339.03 69V66.65Q339.03 62.15 337.28 58.57Q335.54 54.99 332.32 52.51Q329.09 50.03 324.65 48.73Q320.21 47.44 314.83 47.44Q309.44 47.44 305 48.73Q300.57 50.03 297.34 52.51Q294.12 54.99 292.4 58.57Q290.68 62.15 290.68 66.65V69Q290.68 73.51 292.4 77.13Q294.12 80.75 297.34 83.26Q300.57 85.77 305 87.09Q309.44 88.41 314.83 88.41ZM375.95 102.3V33.55H433.18Q440.69 33.55 445.62 36.63Q450.54 39.72 453 44.76Q455.46 49.8 455.46 55.75Q455.46 62.29 452.37 67.64Q449.27 72.99 443.05 76.1L457.11 102.3H434.14L422.73 79.43H396.31V102.3ZM396.31 64.38H426.53Q430.2 64.38 432.39 62.18Q434.59 59.97 434.59 56.32Q434.59 53.86 433.6 52.13Q432.61 50.41 430.82 49.52Q429.02 48.64 426.53 48.64H396.31ZM513.29 103.5Q499.46 103.5 489.32 99.27Q479.18 95.04 473.69 87.09Q468.2 79.14 468.2 67.95Q468.2 56.66 473.69 48.71Q479.18 40.75 489.32 36.55Q499.46 32.35 513.29 32.35Q527.3 32.35 537.39 36.55Q547.48 40.75 552.97 48.71Q558.45 56.66 558.45 67.95Q558.45 79.14 552.97 87.09Q547.48 95.04 537.39 99.27Q527.3 103.5 513.29 103.5ZM513.33 88.41Q518.71 88.41 523.15 87.09Q527.59 85.77 530.82 83.26Q534.04 80.75 535.78 77.13Q537.53 73.51 537.53 69V66.65Q537.53 62.15 535.78 58.57Q534.04 54.99 530.82 52.51Q527.59 50.03 523.15 48.73Q518.71 47.44 513.33 47.44Q507.94 47.44 503.5 48.73Q499.07 50.03 495.84 52.51Q492.62 54.99 490.9 58.57Q489.18 62.15 489.18 66.65V69Q489.18 73.51 490.9 77.13Q492.62 80.75 495.84 83.26Q499.07 85.77 503.5 87.09Q507.94 88.41 513.33 88.41ZM630.34 115.35 617.45 103.4Q616.98 103.4 616.41 103.42Q615.84 103.45 615.16 103.45Q602 103.45 592.19 99.24Q582.37 95.04 576.94 87.09Q571.5 79.14 571.5 67.9Q571.5 56.66 576.99 48.71Q582.48 40.75 592.59 36.55Q602.71 32.35 616.63 32.35Q630.6 32.35 640.69 36.55Q650.78 40.75 656.27 48.71Q661.75 56.66 661.75 67.9Q661.75 79.7 655.7 87.89Q649.65 96.08 638.65 100.05L656.74 115.35ZM616.63 88.41Q622.01 88.41 626.45 87.09Q630.89 85.77 634.12 83.26Q637.34 80.75 639.08 77.14Q640.83 73.53 640.83 69V66.65Q640.83 62.12 639.08 58.55Q637.34 54.99 634.12 52.51Q630.89 50.03 626.45 48.73Q622.01 47.44 616.63 47.44Q611.24 47.44 606.8 48.73Q602.37 50.03 599.14 52.51Q595.92 54.99 594.2 58.55Q592.48 62.12 592.48 66.65V69Q592.48 73.53 594.2 77.14Q595.92 80.75 599.14 83.26Q602.37 85.77 606.8 87.09Q611.24 88.41 616.63 88.41Z";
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
