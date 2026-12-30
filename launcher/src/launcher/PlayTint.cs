// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace Coroq {
internal sealed class PlayTint {
    internal readonly Color Lit, Fill, Lean;
    internal readonly Color LineOnLight;
    PlayTint(Color lit,Color fill,Color lean,Color lineOnLight) { Lit = lit; Fill = fill; Lean = lean; LineOnLight = lineOnLight; }
    internal Color Line(bool dark) { return dark ? Fill : LineOnLight; }
    internal Color[] Stops { get { return new[]{ Lit, Fill, Lean }; } }
    internal Brush Gradient() { return Tokens.Gradient("accentFill",null,Stops); }

    internal static PlayTint From(BitmapSource cover) {
        var vivid = Dominant(cover);
        return vivid.HasValue ? Fit(vivid.Value) : null;
    }
    internal static PlayTint FromColor(Color c) {
        var vivid = Dominant(new byte[]{ c.B, c.G, c.R, 255 },1);
        return vivid.HasValue ? Fit(vivid.Value) : null;
    }

    internal static Color? Dominant(BitmapSource cover) {
        if (cover == null || cover.PixelWidth < 1 || cover.PixelHeight < 1) return null;
        double scale = Math.Min(1,Tokens.Number("tint.sample") / Math.Max(cover.PixelWidth,cover.PixelHeight));
        BitmapSource small = scale < 1 ? new TransformedBitmap(cover,new ScaleTransform(scale,scale)) : cover;
        var bgra = new FormatConvertedBitmap(small,PixelFormats.Bgra32,null,0);
        int w = bgra.PixelWidth, h = bgra.PixelHeight;
        var pixels = new byte[w * h * 4];
        bgra.CopyPixels(pixels,w * 4,0);
        return Dominant(pixels,w * h);
    }
    internal static Color? Dominant(byte[] bgra,int count) {
        int hues = (int)Tokens.Number("tint.hues");
        double dark = Tokens.Number("tint.ignore.dark"), light = Tokens.Number("tint.ignore.light"),
            grey = Tokens.Number("tint.ignore.grey"), opaque = Tokens.Number("tint.ignore.alpha") * 255;
        var weight = new double[hues]; var r = new double[hues]; var g = new double[hues]; var b = new double[hues]; var votes = new int[hues];
        int seen = 0;
        for (int i = 0; i < count; i++) {
            if (bgra[i * 4 + 3] < opaque) continue;
            seen++;
            double B = bgra[i * 4] / 255.0, G = bgra[i * 4 + 1] / 255.0, R = bgra[i * 4 + 2] / 255.0;
            double max = Math.Max(R,Math.Max(G,B)), min = Math.Min(R,Math.Min(G,B)), chroma = max - min;
            if (max < dark || (max + min) / 2 > light || chroma / max < grey) continue;
            int bin = Math.Min(hues - 1,(int)(Hue(R,G,B,max,chroma) / 360 * hues));
            double vote = chroma;
            weight[bin] += vote; r[bin] += R * vote; g[bin] += G * vote; b[bin] += B * vote; votes[bin]++;
        }
        if (seen == 0) return null;
        int best = -1; double strongest = 0;
        for (int k = 0; k < hues; k++) {
            double around = weight[(k + hues - 1) % hues] + weight[k] + weight[(k + 1) % hues];
            if (around > strongest) { strongest = around; best = k; }
        }
        if (best < 0) return null;
        double wr = 0, wg = 0, wb = 0, ww = 0; int n = 0;
        foreach (int k in new[]{ (best + hues - 1) % hues, best, (best + 1) % hues }) { wr += r[k]; wg += g[k]; wb += b[k]; ww += weight[k]; n += votes[k]; }
        if (ww <= 0 || (double)n / seen < Tokens.Number("tint.minShare")) return null;
        return Color.FromRgb(Channel(wr / ww),Channel(wg / ww),Channel(wb / ww));
    }

    internal static PlayTint Fit(Color vivid) {
        double h, s, l; ToHsl(vivid,out h,out s,out l);
        s = Clamp(s,Range("tint.saturation",0),Range("tint.saturation",1));
        l = Clamp(l,Range("tint.lightness",0),Range("tint.lightness",1));
        var fill = Readable(h,s,l);
        var lit = Mix(fill,Colors.White,Tokens.Number("tint.lit"));
        if (!TextReads(lit)) { double lh, ls, ll; ToHsl(lit,out lh,out ls,out ll); lit = Readable(lh,ls,ll); }
        double turned = ((h + Tokens.Number("tint.lean")) % 360 + 360) % 360;
        var lean = Readable(turned,s,l);
        return new PlayTint(lit,fill,lean,OnLight(fill));
    }
    static Color Readable(double h,double s,double l) {
        double step = Tokens.Number("tint.step");
        for (; l < 1; l += step) { var c = FromHsl(h,s,l); if (TextReads(c)) return c; }
        return Colors.White;
    }
    internal static bool TextReads(Color fill) {
        double need = Tokens.Number("tint.textContrast");
        foreach (var ink in Inks()) {
            if (Contrast(ink,fill) < need || Contrast(Over(ink,Tokens.Number("tint.subAlpha"),fill),fill) < need) return false;
        }
        return true;
    }
    internal static IEnumerable<Color> Inks() {
        foreach (string theme in new[]{"dark","light"}) yield return Tokens.Color(Tokens.Text("color." + theme + ".accentInk.value"));
    }
    internal static Color[] LightSurfaces() {
        return new[]{ Tokens.Color(Tokens.Text("color.light.base.value")), Tokens.Color(Tokens.Text("color.light.surface.value")) };
    }
    internal static Color[] DarkSurfaces() {
        return new[]{ Tokens.Color(Tokens.Text("color.dark.base.value")), Tokens.Color(Tokens.Text("color.dark.surface.value")) };
    }
    static Color OnLight(Color fill) {
        double h, s, l; ToHsl(fill,out h,out s,out l);
        double need = Tokens.Number("tint.lineContrast"), step = Tokens.Number("tint.step");
        var under = LightSurfaces();
        for (; l > 0; l -= step) { var c = FromHsl(h,s,l); if (under.All(u => Contrast(c,u) >= need)) return c; }
        return Colors.Black;
    }

    internal static double Luminance(Color c) {
        Func<byte,double> linear = v => { double x = v / 255.0; return x <= 0.04045 ? x / 12.92 : Math.Pow((x + 0.055) / 1.055,2.4); };
        return 0.2126 * linear(c.R) + 0.7152 * linear(c.G) + 0.0722 * linear(c.B);
    }
    internal static double Contrast(Color a,Color b) {
        double x = Luminance(a), y = Luminance(b);
        return (Math.Max(x,y) + 0.05) / (Math.Min(x,y) + 0.05);
    }
    internal static Color Over(Color top,double alpha,Color under) { return Mix(under,top,alpha); }
    internal static Color Mix(Color a,Color b,double t) {
        return Color.FromRgb((byte)Math.Round(a.R + (b.R - a.R) * t),(byte)Math.Round(a.G + (b.G - a.G) * t),(byte)Math.Round(a.B + (b.B - a.B) * t));
    }
    static double Hue(double r,double g,double b,double max,double chroma) {
        double h = max == r ? (g - b) / chroma % 6 : max == g ? (b - r) / chroma + 2 : (r - g) / chroma + 4;
        h *= 60;
        return h < 0 ? h + 360 : h >= 360 ? h - 360 : h;
    }
    internal static void ToHsl(Color c,out double h,out double s,out double l) {
        double r = c.R / 255.0, g = c.G / 255.0, b = c.B / 255.0;
        double max = Math.Max(r,Math.Max(g,b)), min = Math.Min(r,Math.Min(g,b)), d = max - min;
        l = (max + min) / 2;
        s = d == 0 ? 0 : Clamp(d / (1 - Math.Abs(2 * l - 1)),0,1);
        h = d == 0 ? 0 : Hue(r,g,b,max,d);
    }
    internal static Color FromHsl(double h,double s,double l) {
        double c = (1 - Math.Abs(2 * l - 1)) * s, x = c * (1 - Math.Abs(h / 60 % 2 - 1)), m = l - c / 2;
        double r, g, b;
        if (h < 60) { r = c; g = x; b = 0; } else if (h < 120) { r = x; g = c; b = 0; } else if (h < 180) { r = 0; g = c; b = x; }
        else if (h < 240) { r = 0; g = x; b = c; } else if (h < 300) { r = x; g = 0; b = c; } else { r = c; g = 0; b = x; }
        return Color.FromRgb(Channel(r + m),Channel(g + m),Channel(b + m));
    }
    static byte Channel(double v) { return (byte)Math.Round(Clamp(v,0,1) * 255); }
    static double Clamp(double v,double low,double high) { return v < low ? low : v > high ? high : v; }
    static double Range(string path,int i) {
        return Convert.ToDouble(((System.Collections.ArrayList)Tokens.Get(path))[i],System.Globalization.CultureInfo.InvariantCulture);
    }
}
}
