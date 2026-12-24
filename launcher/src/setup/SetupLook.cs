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
using System.Windows.Media;

namespace Coroq {
internal sealed class Look {
    internal static Look Current;
    internal readonly bool Dark, Opaque, Contrast;
    readonly Dictionary<string,Color> colors = new Dictionary<string,Color>();
    readonly Dictionary<string,SolidColorBrush> brushes = new Dictionary<string,SolidColorBrush>();

    internal Look(bool dark,bool opaque = false,bool contrast = false) {
        Dark = dark; Contrast = contrast; Opaque = opaque || contrast;
        string theme = dark ? "dark" : "light";
        Func<string,Color> c = name => Tokens.Color(Tokens.Text("color." + theme + "." + name + ".value"));
        foreach (var pair in new[]{ "Base:base","Rail:rail","Surface:surface","Raised:raised","Ink:ink","Muted:muted","Faint:faint","Never:never",
            "Copper:copper","Flame:accent","FlameBright:accentHover","AccentText:accentLine","Teal:teal","Brass:brass","Focus:focus",
            "Ok:ok","Amber:amber","Danger:danger","Info:info","Line:edge","LineStrong:edgeStrong","Hollow:hollow","Field:field",
            "DangerSoft:dangerSoft","FlameSoft:accentSoft","InfoSoft:infoSoft","AmberSoft:amberSoft","TealSoft:tealSoft" }) {
            string[] kv = pair.Split(':');
            colors[kv[0]] = c(kv[1]);
        }
        colors["OnAmber"] = Tokens.Color(Tokens.Text("glass." + theme + ".amber.ink"));
    }
    internal static bool TransparencyOff {
        get {
            try {
                using (var key = Microsoft.Win32.Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")) {
                    object value = key == null ? null : key.GetValue("EnableTransparency");
                    return value is int && (int)value == 0;
                }
            } catch (Exception e) {
                if (!(e is System.Security.SecurityException || e is UnauthorizedAccessException || e is IOException)) throw;
                return false;
            }
        }
    }

    internal Color this[string key] { get { return colors[key]; } }
    internal SolidColorBrush Brush(string key) {
        SolidColorBrush brush;
        if (!brushes.TryGetValue(key,out brush)) { brush = new SolidColorBrush(colors[key]); brush.Freeze(); brushes[key] = brush; }
        return brush;
    }
    internal static Color Fade(Color c,double alpha) { return Color.FromArgb((byte)Math.Round(c.A * alpha),c.R,c.G,c.B); }
    internal static SolidColorBrush Solid(Color c,double alpha = 1) { var b = new SolidColorBrush(Fade(c,alpha)); b.Freeze(); return b; }

    internal void Publish(ResourceDictionary target) {
        foreach (var key in colors.Keys) target[key] = Brush(key);
        new Palette(Dark).Publish(target);
        target["DisplayFace"] = SetupType.Display;
        target["TitleFace"] = SetupType.Title;
        target["TextFace"] = SetupType.Text;
        target["MonoFace"] = SetupType.Mono;
    }

    internal IEnumerable<Brush> Glows() {
        Func<object,double> number = o => Convert.ToDouble(o,CultureInfo.InvariantCulture);
        foreach (Dictionary<string,object> glow in (System.Collections.ArrayList)Tokens.Get(Dark ? "gradient.sky.glows" : "gradient.skyLight.glows")) {
            var c = Tokens.Color((string)glow["color"]);
            var center = (System.Collections.ArrayList)glow["center"]; var radius = (System.Collections.ArrayList)glow["radius"];
            var at = new Point(number(center[0]),number(center[1]));
            var brush = new RadialGradientBrush { Center = at, GradientOrigin = at, RadiusX = number(radius[0]), RadiusY = number(radius[1]) };
            brush.GradientStops.Add(new GradientStop(Color.FromArgb((byte)Math.Round(255 * number(glow["alpha"])),c.R,c.G,c.B),0));
            brush.GradientStops.Add(new GradientStop(Color.FromArgb(0,c.R,c.G,c.B),1));
            brush.Freeze();
            yield return brush;
        }
    }
}

internal static class SetupType {
    static readonly string[] Files = {"ArchivoExpanded-ExtraBold.ttf","ArchivoSemiExpanded-Bold.ttf","IBMPlexSans-Regular.ttf",
        "IBMPlexSans-Medium.ttf","IBMPlexSans-SemiBold.ttf","IBMPlexMono-Medium.ttf"};
    const string Cjk = "Microsoft YaHei UI, Microsoft YaHei, DengXian, SimHei";
    internal static readonly FontFamily Display, Title, Text, Mono;

    static SetupType() {
        string folder = Folder();
        Func<string,string,FontFamily> face = (own,system) => folder == null ? new FontFamily(system + ", " + Cjk) :
            new FontFamily(new Uri(folder + System.IO.Path.DirectorySeparatorChar),own + ", " + system + ", " + Cjk);
        Display = face("./#Archivo Expanded, ./#IBM Plex Sans","Segoe UI Variable Display, Segoe UI");
        Title = face("./#Archivo SemiExpanded, ./#IBM Plex Sans","Segoe UI Variable Display, Segoe UI");
        Text = face("./#IBM Plex Sans","Segoe UI Variable Text, Segoe UI");
        Mono = face("./#IBM Plex Mono","Cascadia Mono, Consolas");
    }
    static string Folder() {
        try {
            var assembly = Assembly.GetExecutingAssembly();
            var data = new byte[Files.Length][];
            using (var sha = SHA256.Create()) {
                for (int i = 0; i < Files.Length; i++) {
                    using (var stream = assembly.GetManifestResourceStream(Files[i])) {
                        if (stream == null) return null;
                        var copy = new MemoryStream(); stream.CopyTo(copy); data[i] = copy.ToArray();
                    }
                    sha.TransformBlock(data[i],0,data[i].Length,null,0);
                }
                sha.TransformFinalBlock(new byte[0],0,0);
                string id = BitConverter.ToString(sha.Hash,0,6).Replace("-","").ToLowerInvariant();
                string dir = System.IO.Path.Combine(System.IO.Path.GetTempPath(),"Indica-Setup","fonts-" + id);
                Directory.CreateDirectory(dir);
                for (int i = 0; i < Files.Length; i++) {
                    string file = System.IO.Path.Combine(dir,Files[i]);
                    if (File.Exists(file) && new FileInfo(file).Length == data[i].Length) continue;
                    string part = file + "." + Guid.NewGuid().ToString("N").Substring(0,8) + ".part";
                    File.WriteAllBytes(part,data[i]);
                    try { if (File.Exists(file)) File.Delete(file); File.Move(part,file); }
                    catch (IOException) { File.Delete(part); }
                }
                return dir;
            }
        } catch (Exception e) {
            if (!(e is IOException || e is UnauthorizedAccessException || e is NotSupportedException || e is ArgumentException)) throw;
            return null;
        }
    }

    internal static bool Short(string text,CultureInfo culture) {
        if (String.IsNullOrEmpty(text)) return true;
        if (culture.TwoLetterISOLanguageName == "zh") return text.Length <= 12;
        return text.Split(new[]{' ',' '},StringSplitOptions.RemoveEmptyEntries).Length <= 4;
    }
}

public sealed class Gauge : Grid {
    readonly ScaleTransform fill = new ScaleTransform(0,1);
    readonly Border track = new Border(), bar = new Border();
    public Gauge() {
        SnapsToDevicePixels = true;
        bar.RenderTransform = fill; bar.RenderTransformOrigin = new Point(0,0.5);
        Children.Add(track); Children.Add(bar);
        Theme.ClipRound(this,"bar");
    }
    internal void Paint(Look look) {
        track.Background = look.Brush("Line");
        var brush = new LinearGradientBrush { StartPoint = new Point(0,0.5), EndPoint = new Point(1,0.5) };
        brush.GradientStops.Add(new GradientStop(look["Copper"],0));
        brush.GradientStops.Add(new GradientStop(look["AccentText"],1));
        brush.Freeze();
        bar.Background = brush;
    }
    public double Fraction { get { return fill.ScaleX; } set { fill.ScaleX = Math.Max(0,Math.Min(1,value)); } }
}
}
