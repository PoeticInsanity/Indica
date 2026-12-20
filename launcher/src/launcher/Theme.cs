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
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Imaging;
using Path = System.Windows.Shapes.Path;

namespace Coroq {
internal static class Theme {
    internal static readonly FontFamily Display, Title, Text, Mono, Pixel;
    internal static readonly FontFamily DisplayPlain, TextPlain, MonoPlain;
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
                foreach (string root in new[]{LocalFolder(),System.IO.Path.GetTempPath()}) {
                    if (String.IsNullOrEmpty(root)) continue;
                    try {
                        string dir = System.IO.Path.Combine(root,"Coroq","fonts",id);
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
    internal static FrameworkElement Logotype(double size,Brush ink,FontFamily family = null) {
        double height = Math.Round(size * WordmarkCap * 2) / 2, scale = height / WordmarkCaps.Height;
        var word = new Path { Data = Wordmark, Fill = ink, SnapsToDevicePixels = true,
            RenderTransform = new MatrixTransform(scale,0,0,scale,-WordmarkCaps.X * scale,-WordmarkCaps.Y * scale) };
        var box = new Canvas { Width = WordmarkCaps.Width * scale, Height = height,
            VerticalAlignment = VerticalAlignment.Center, HorizontalAlignment = HorizontalAlignment.Left };
        box.Children.Add(word);
        System.Windows.Automation.AutomationProperties.SetName(box,"Coroq");
        return box;
    }
    const double WordmarkCap = 0.72;
    static readonly Rect WordmarkCaps = new Rect(173.5,32.35,488.25,71.15);
    internal static string Xaml(string text,string assembly) {
        text = text.Replace("@ASSEMBLY@",assembly);
        return System.Text.RegularExpressions.Regex.Replace(text,@"\{\{(ms:|r:)?([A-Za-z0-9.]+)\}\}",m => {
            if (m.Groups[1].Value == "ms:") return TimeSpan.FromMilliseconds(Tokens.Number(m.Groups[2].Value)).ToString("c",CultureInfo.InvariantCulture);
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
    internal static CornerRadius RoundBottom(string role) { double r = Radius(role); return new CornerRadius(0,0,r,r); }
    internal static CornerRadius RoundFit(string role,double width,double height) { return new CornerRadius(Fit(Radius(role),width,height)); }
    internal static CornerRadius RoundCapsule(double band) { return new CornerRadius(Fit(Radius("segment"),band,band)); }
    internal const double ThinShare = 0.375;
    internal static double Fit(double radius,double width,double height) { return Math.Max(0,Math.Min(radius,Math.Min(width,height) * ThinShare)); }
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
    internal static void RoomForRings(FrameworkElement scroll,FrameworkElement content) {
        double room = RingRoom; var outer = scroll.Margin; var inner = content.Margin;
        scroll.Margin = new Thickness(outer.Left - room,outer.Top - room,outer.Right - room,outer.Bottom - room);
        content.Margin = new Thickness(inner.Left + room,inner.Top + room,inner.Right + room,inner.Bottom + room);
    }
    internal static Plate Plate(string role) { return new Plate { Role = role }; }
    internal static FrameworkElement Dot(Brush color,bool large = false) {
        return Dot(color,Tokens.Number(large ? "shape.dot.large" : "shape.dot.size"));
    }
    internal static FrameworkElement Dot(Brush color,double size) {
        return new Border { Width = size, Height = size, Background = color, CornerRadius = RoundFit("dot",size,size), VerticalAlignment = VerticalAlignment.Center, SnapsToDevicePixels = true };
    }
    const int CornerPreference = 33, RoundCorners = 2;
    [System.Runtime.InteropServices.DllImport("dwmapi.dll")] static extern int DwmSetWindowAttribute(IntPtr hwnd,int attr,ref int value,int size);
    internal static void RoundWindow(IntPtr hwnd) {
        if (hwnd == IntPtr.Zero) return;
        int value = RoundCorners;
        DwmSetWindowAttribute(hwnd,CornerPreference,ref value,4);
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

    internal static readonly Geometry Symbol = Frozen("F1 M36.5,3.51 A24,24 0 1 0 22.4,47.95 L26.26,35.78 A12,12 0 1 1 32.64,15.67 Z M39.93,12.53 L45.65,30.56 A6,6 0 1 1 34.21,30.56 Z");
    internal static readonly Geometry Ring = Frozen("F1 M36.5,3.51 A24,24 0 1 0 22.4,47.95 L26.26,35.78 A12,12 0 1 1 32.64,15.67 Z");
    internal static readonly Geometry Drop = Frozen("F1 M39.93,12.53 L45.65,30.56 A6,6 0 1 1 34.21,30.56 Z");
    internal static readonly Geometry Wordmark = Frozen(WordmarkConservative);
    const string WordmarkConservative = "F1 M216.75 103.5Q202.3 103.5 192.68 99.45Q183.07 95.4 178.29 87.48Q173.5 79.55 173.5 67.9Q173.5 50.85 184.58 41.6Q195.65 32.35 216.81 32.35Q228.63 32.35 237.61 35.89Q246.6 39.43 251.66 45.88Q256.72 52.32 256.72 61.07H236.87Q236.87 56.83 234.31 53.78Q231.76 50.73 227.18 49.08Q222.6 47.44 216.45 47.44Q209.32 47.44 204.4 49.85Q199.47 52.27 196.95 56.58Q194.43 60.89 194.43 66.6V69.1Q194.43 74.75 196.95 79.11Q199.47 83.47 204.34 85.94Q209.21 88.41 216.23 88.41Q222.84 88.41 227.58 86.84Q232.31 85.27 234.87 82.28Q237.43 79.28 237.43 75.08H256.76Q256.76 83.58 251.89 89.99Q247.02 96.41 238.05 99.96Q229.09 103.5 216.75 103.5ZM314.79 103.5Q300.96 103.5 290.82 99.27Q280.68 95.04 275.19 87.09Q269.7 79.14 269.7 67.95Q269.7 56.66 275.19 48.71Q280.68 40.75 290.82 36.55Q300.96 32.35 314.79 32.35Q328.8 32.35 338.89 36.55Q348.98 40.75 354.47 48.71Q359.95 56.66 359.95 67.95Q359.95 79.14 354.47 87.09Q348.98 95.04 338.89 99.27Q328.8 103.5 314.79 103.5ZM314.83 88.41Q320.21 88.41 324.65 87.09Q329.09 85.77 332.32 83.26Q335.54 80.75 337.28 77.13Q339.03 73.51 339.03 69V66.65Q339.03 62.15 337.28 58.57Q335.54 54.99 332.32 52.51Q329.09 50.03 324.65 48.73Q320.21 47.44 314.83 47.44Q309.44 47.44 305 48.73Q300.57 50.03 297.34 52.51Q294.12 54.99 292.4 58.57Q290.68 62.15 290.68 66.65V69Q290.68 73.51 292.4 77.13Q294.12 80.75 297.34 83.26Q300.57 85.77 305 87.09Q309.44 88.41 314.83 88.41ZM375.95 102.3V33.55H433.18Q440.69 33.55 445.62 36.63Q450.54 39.72 453 44.76Q455.46 49.8 455.46 55.75Q455.46 62.29 452.37 67.64Q449.27 72.99 443.05 76.1L457.11 102.3H434.14L422.73 79.43H396.31V102.3ZM396.31 64.38H426.53Q430.2 64.38 432.39 62.18Q434.59 59.97 434.59 56.32Q434.59 53.86 433.6 52.13Q432.61 50.41 430.82 49.52Q429.02 48.64 426.53 48.64H396.31ZM513.29 103.5Q499.46 103.5 489.32 99.27Q479.18 95.04 473.69 87.09Q468.2 79.14 468.2 67.95Q468.2 56.66 473.69 48.71Q479.18 40.75 489.32 36.55Q499.46 32.35 513.29 32.35Q527.3 32.35 537.39 36.55Q547.48 40.75 552.97 48.71Q558.45 56.66 558.45 67.95Q558.45 79.14 552.97 87.09Q547.48 95.04 537.39 99.27Q527.3 103.5 513.29 103.5ZM513.33 88.41Q518.71 88.41 523.15 87.09Q527.59 85.77 530.82 83.26Q534.04 80.75 535.78 77.13Q537.53 73.51 537.53 69V66.65Q537.53 62.15 535.78 58.57Q534.04 54.99 530.82 52.51Q527.59 50.03 523.15 48.73Q518.71 47.44 513.33 47.44Q507.94 47.44 503.5 48.73Q499.07 50.03 495.84 52.51Q492.62 54.99 490.9 58.57Q489.18 62.15 489.18 66.65V69Q489.18 73.51 490.9 77.13Q492.62 80.75 495.84 83.26Q499.07 85.77 503.5 87.09Q507.94 88.41 513.33 88.41ZM630.34 115.35 617.45 103.4Q616.98 103.4 616.41 103.42Q615.84 103.45 615.16 103.45Q602 103.45 592.19 99.24Q582.37 95.04 576.94 87.09Q571.5 79.14 571.5 67.9Q571.5 56.66 576.99 48.71Q582.48 40.75 592.59 36.55Q602.71 32.35 616.63 32.35Q630.6 32.35 640.69 36.55Q650.78 40.75 656.27 48.71Q661.75 56.66 661.75 67.9Q661.75 79.7 655.7 87.89Q649.65 96.08 638.65 100.05L656.74 115.35ZM616.63 88.41Q622.01 88.41 626.45 87.09Q630.89 85.77 634.12 83.26Q637.34 80.75 639.08 77.14Q640.83 73.53 640.83 69V66.65Q640.83 62.12 639.08 58.55Q637.34 54.99 634.12 52.51Q630.89 50.03 626.45 48.73Q622.01 47.44 616.63 47.44Q611.24 47.44 606.8 48.73Q602.37 50.03 599.14 52.51Q595.92 54.99 594.2 58.55Q592.48 62.12 592.48 66.65V69Q592.48 73.53 594.2 77.14Q595.92 80.75 599.14 83.26Q602.37 85.77 606.8 87.09Q611.24 88.41 616.63 88.41Z";
    const string WordmarkDrop = "F1 M216.75 103.5Q202.3 103.5 192.68 99.45Q183.07 95.4 178.29 87.48Q173.5 79.55 173.5 67.9Q173.5 50.85 184.58 41.6Q195.65 32.35 216.81 32.35Q228.63 32.35 237.61 35.89Q246.6 39.43 251.66 45.88Q256.72 52.32 256.72 61.07H236.87Q236.87 56.83 234.31 53.78Q231.76 50.73 227.18 49.08Q222.6 47.44 216.45 47.44Q209.32 47.44 204.4 49.85Q199.47 52.27 196.95 56.58Q194.43 60.89 194.43 66.6V69.1Q194.43 74.75 196.95 79.11Q199.47 83.47 204.34 85.94Q209.21 88.41 216.23 88.41Q222.84 88.41 227.58 86.84Q232.31 85.27 234.87 82.28Q237.43 79.28 237.43 75.08H256.76Q256.76 83.58 251.89 89.99Q247.02 96.41 238.05 99.96Q229.09 103.5 216.75 103.5ZM314.79 103.5Q300.96 103.5 290.82 99.27Q280.68 95.04 275.19 87.09Q269.7 79.14 269.7 67.95Q269.7 56.66 275.19 48.71Q280.68 40.75 290.82 36.55Q300.96 32.35 314.79 32.35Q328.8 32.35 338.89 36.55Q348.98 40.75 354.47 48.71Q359.95 56.66 359.95 67.95Q359.95 79.14 354.47 87.09Q348.98 95.04 338.89 99.27Q328.8 103.5 314.79 103.5ZM314.83 88.41Q320.21 88.41 324.65 87.09Q329.09 85.77 332.32 83.26Q335.54 80.75 337.28 77.13Q339.03 73.51 339.03 69V66.65Q339.03 62.15 337.28 58.57Q335.54 54.99 332.32 52.51Q329.09 50.03 324.65 48.73Q320.21 47.44 314.83 47.44Q309.44 47.44 305 48.73Q300.57 50.03 297.34 52.51Q294.12 54.99 292.4 58.57Q290.68 62.15 290.68 66.65V69Q290.68 73.51 292.4 77.13Q294.12 80.75 297.34 83.26Q300.57 85.77 305 87.09Q309.44 88.41 314.83 88.41ZM375.95 102.3V33.55H433.18Q440.69 33.55 445.62 36.63Q450.54 39.72 453 44.76Q455.46 49.8 455.46 55.75Q455.46 62.29 452.37 67.64Q449.27 72.99 443.05 76.1L457.11 102.3H434.14L422.73 79.43H396.31V102.3ZM396.31 64.38H426.53Q430.2 64.38 432.39 62.18Q434.59 59.97 434.59 56.32Q434.59 53.86 433.6 52.13Q432.61 50.41 430.82 49.52Q429.02 48.64 426.53 48.64H396.31ZM513.29 103.5Q499.46 103.5 489.32 99.27Q479.18 95.04 473.69 87.09Q468.2 79.14 468.2 67.95Q468.2 56.66 473.69 48.71Q479.18 40.75 489.32 36.55Q499.46 32.35 513.29 32.35Q527.3 32.35 537.39 36.55Q547.48 40.75 552.97 48.71Q558.45 56.66 558.45 67.95Q558.45 79.14 552.97 87.09Q547.48 95.04 537.39 99.27Q527.3 103.5 513.29 103.5ZM513.33 88.41Q518.71 88.41 523.15 87.09Q527.59 85.77 530.82 83.26Q534.04 80.75 535.78 77.13Q537.53 73.51 537.53 69V66.65Q537.53 62.15 535.78 58.57Q534.04 54.99 530.82 52.51Q527.59 50.03 523.15 48.73Q518.71 47.44 513.33 47.44Q507.94 47.44 503.5 48.73Q499.07 50.03 495.84 52.51Q492.62 54.99 490.9 58.57Q489.18 62.15 489.18 66.65V69Q489.18 73.51 490.9 77.13Q492.62 80.75 495.84 83.26Q499.07 85.77 503.5 87.09Q507.94 88.41 513.33 88.41ZM616.59 103.5Q621.1 103.5 625.2 103.06V111.9C625.2 114.26 626.33 116.48 628.23 117.87C630.13 119.27 632.59 119.67 634.84 118.95C637.09 118.24 638.86 116.5 639.61 114.26C640.37 112.02 640.01 109.56 638.65 107.63L634.27 101.43Q637.66 100.54 640.69 99.27Q650.78 95.04 656.27 87.09Q661.75 79.14 661.75 67.95Q661.75 56.66 656.27 48.71Q650.78 40.75 640.69 36.55Q630.6 32.35 616.59 32.35Q602.76 32.35 592.62 36.55Q582.48 40.75 576.99 48.71Q571.5 56.66 571.5 67.95Q571.5 79.14 576.99 87.09Q582.48 95.04 592.62 99.27Q602.76 103.5 616.59 103.5ZM616.63 88.41Q611.24 88.41 606.8 87.09Q602.37 85.77 599.14 83.26Q595.92 80.75 594.2 77.13Q592.48 73.51 592.48 69V66.65Q592.48 62.15 594.2 58.57Q595.92 54.99 599.14 52.51Q602.37 50.03 606.8 48.73Q611.24 47.44 616.63 47.44Q622.01 47.44 626.45 48.73Q630.89 50.03 634.12 52.51Q637.34 54.99 639.08 58.57Q640.83 62.15 640.83 66.65V69Q640.83 73.51 639.08 77.13Q637.34 80.75 634.12 83.26Q630.89 85.77 626.45 87.09Q622.01 88.41 616.63 88.41Z";
    internal const double TwoToneFrom = 48;
    static Geometry Frozen(string data) { var g = Geometry.Parse(data); g.Freeze(); return g; }
    internal static FrameworkElement Glyph(double height,Brush fill) {
        return new Path { Data = Symbol, Fill = fill, Height = height, Width = height, Stretch = Stretch.Uniform,
            VerticalAlignment = VerticalAlignment.Center, SnapsToDevicePixels = true };
    }
    internal static Brush DropFor(double height,Brush fill) {
        var solid = fill as SolidColorBrush;
        if (height < TwoToneFrom || solid == null || solid.Color != Tokens.Color(Tokens.Text("color.dark.copper.value"))) return fill;
        var flame = new SolidColorBrush(Tokens.Color(Tokens.Text("color.dark.accent.value"))); flame.Freeze();
        return flame;
    }
    internal static FrameworkElement Logo(double height,Brush fill) {
        var art = new Canvas { Width = 48, Height = 48 };
        art.Children.Add(new Path { Data = Ring, Fill = fill });
        art.Children.Add(new Path { Data = Drop, Fill = DropFor(height,fill) });
        var mark = new Viewbox { Width = height, Height = height, Stretch = Stretch.Uniform, Child = art, VerticalAlignment = VerticalAlignment.Center,
            SnapsToDevicePixels = true };
        System.Windows.Automation.AutomationProperties.SetName(mark,"Coroq");
        return mark;
    }
    internal static FrameworkElement Kicker(string text,Brush bar,Brush ink,System.Globalization.CultureInfo culture) {
        return Eyebrow(text,bar,culture);
    }
    internal static TextBlock Eyebrow(string text,Brush ink,CultureInfo culture) {
        var words = new TextBlock { Text = (text ?? "").ToUpper(culture), FontFamily = Mono, FontWeight = FontWeights.Medium, FontSize = Tokens.Number("type.eyebrow.size"),
            Foreground = ink, VerticalAlignment = VerticalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis };
        System.Windows.Automation.AutomationProperties.SetName(words,text ?? "");
        return words;
    }
    internal static Grid ActionContent(FrameworkElement lead,string label,string sub,Brush ink,Brush subInk,bool large,bool wide,CultureInfo culture) {
        var row = new Grid { Margin = new Thickness(large ? 18 : 14,0,large ? 26 : 22,0), VerticalAlignment = VerticalAlignment.Center };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        lead.VerticalAlignment = VerticalAlignment.Center; lead.Margin = new Thickness(0,0,12,0);
        row.Children.Add(lead);
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center }; Grid.SetColumn(words,1);
        var head = new TextBlock { Text = label, FontFamily = Text, FontWeight = FontWeights.SemiBold,
            FontSize = Tokens.Number(large ? (wide ? "size.playLabelWide" : "size.playLabel") : "size.playLabel") - (large ? 0 : 1.5),
            Foreground = ink, TextTrimming = TextTrimming.CharacterEllipsis };
        words.Children.Add(head);
        if (!String.IsNullOrEmpty(sub))
            words.Children.Add(new TextBlock { Text = sub, FontFamily = Text, FontWeight = FontWeights.Medium, FontSize = Tokens.Number("size.playSub") - (large ? 0 : 0.5), Foreground = subInk,
                Margin = new Thickness(0,3,0,0), TextTrimming = TextTrimming.CharacterEllipsis, MaxWidth = large ? 300 : 260 });
        row.Children.Add(words);
        var content = new Grid();
        content.Children.Add(row);
        return content;
    }
    internal static FrameworkElement ActionIcon(string icon,Brush ink,bool filled,bool large) {
        double mark = large ? 32 : 28;
        return new Border { Width = mark, Height = mark, CornerRadius = Round("icon"), Background = Palette.Solid(Colors.White,filled ? 0.24 : 0.16),
            Child = Icons.Draw(icon,large ? 20 : 16,ink,filled ? ink : null) };
    }
    internal static FrameworkElement Spinner(double size,Brush stroke) { return DropMark(size,stroke); }
    static readonly Geometry DropShape = Frozen("F1 M5.72,0 L11.44,18.03 A6,6 0 1 1 0,18.03 Z");
    internal static FrameworkElement DropMark(double size,Brush fill) {
        var box = new Canvas { Width = 12, Height = 29 };
        var drop = new Path { Data = DropShape, Fill = fill };
        var swell = new ScaleTransform(1,1,5.72,0); drop.RenderTransform = swell;
        box.Children.Add(drop);
        var drip = new System.Windows.Shapes.Ellipse { Width = 3.2, Height = 3.2, Fill = fill, Opacity = 0 };
        Canvas.SetLeft(drip,4.12); Canvas.SetTop(drip,25.47);
        var fall = new TranslateTransform(); var shrink = new ScaleTransform(0.6,0.6,1.6,1.6);
        var both = new TransformGroup(); both.Children.Add(shrink); both.Children.Add(fall); drip.RenderTransform = both;
        box.Children.Add(drip);
        var fit = new Viewbox { Width = size, Height = size, Stretch = Stretch.Uniform, Child = box, VerticalAlignment = VerticalAlignment.Center };
        var cycle = TimeSpan.FromMilliseconds(2800);
        Func<double[],double[],DoubleAnimationUsingKeyFrames> keys = (at,v) => {
            var a = new DoubleAnimationUsingKeyFrames { Duration = cycle, RepeatBehavior = RepeatBehavior.Forever };
            for (int i = 0; i < at.Length; i++) a.KeyFrames.Add(new EasingDoubleKeyFrame(v[i],KeyTime.FromPercent(at[i]),new SineEase { EasingMode = EasingMode.EaseInOut }));
            return a;
        };
        Motion.Endless(swell,ScaleTransform.ScaleYProperty,keys(new[]{0,0.45,0.6,1.0},new[]{1,1.07,1,1}),fit);
        Motion.Endless(drip,UIElement.OpacityProperty,keys(new[]{0,0.45,0.5,0.85,1.0},new[]{0,0,1,0.9,0}),fit);
        Motion.Endless(fall,TranslateTransform.YProperty,keys(new[]{0,0.5,0.85,1.0},new[]{0.0,0,7,9}),fit);
        Motion.Endless(shrink,ScaleTransform.ScaleXProperty,keys(new[]{0,0.45,0.5,0.85,1.0},new[]{0.6,0.6,1,0.9,0.5}),fit);
        Motion.Endless(shrink,ScaleTransform.ScaleYProperty,keys(new[]{0,0.45,0.5,0.85,1.0},new[]{0.6,0.6,1,0.9,0.5}),fit);
        return fit;
    }
    internal static FrameworkElement Dots(Brush fill,double size) {
        var row = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Bottom };
        for (int i = 0; i < 3; i++) {
            var dot = new TextBlock { Text = ".", Foreground = fill, FontSize = size, FontWeight = FontWeights.SemiBold, Opacity = Motion.Still ? 1 : 0.15 };
            var blink = new DoubleAnimationUsingKeyFrames { Duration = TimeSpan.FromMilliseconds(Tokens.Number("motion.still.dots")), RepeatBehavior = RepeatBehavior.Forever,
                BeginTime = TimeSpan.FromMilliseconds(200 * i) };
            blink.KeyFrames.Add(new LinearDoubleKeyFrame(0.15,KeyTime.FromPercent(0)));
            blink.KeyFrames.Add(new LinearDoubleKeyFrame(1,KeyTime.FromPercent(0.4)));
            blink.KeyFrames.Add(new LinearDoubleKeyFrame(0.15,KeyTime.FromPercent(0.8)));
            blink.KeyFrames.Add(new LinearDoubleKeyFrame(0.15,KeyTime.FromPercent(1)));
            Motion.Endless(dot,UIElement.OpacityProperty,blink,row);
            row.Children.Add(dot);
        }
        return row;
    }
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
            return root;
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
    public static readonly DependencyProperty KeysProperty = DependencyProperty.RegisterAttached("Keys",typeof(string),typeof(Kit),new FrameworkPropertyMetadata("Ctrl K"));
    public static string GetKeys(DependencyObject o) { return (string)o.GetValue(KeysProperty); }
    public static void SetKeys(DependencyObject o,string v) { o.SetValue(KeysProperty,v); }
    public static readonly DependencyProperty CenterTextProperty = DependencyProperty.RegisterAttached("CenterText",typeof(bool),typeof(Kit),
        new FrameworkPropertyMetadata(false,(d,e) => {
            var fe = d as FrameworkElement;
            if (fe == null || !(bool)e.NewValue) return;
            fe.Loaded += delegate { Theme.Lift(fe); };
            if (fe.IsLoaded) Theme.Lift(fe);
        }));
    public static bool GetCenterText(DependencyObject o) { return (bool)o.GetValue(CenterTextProperty); }
    public static void SetCenterText(DependencyObject o,bool v) { o.SetValue(CenterTextProperty,v); }
}
}
