// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace Coroq {
internal static class PlayTintChecks {
    static void Check(bool ok,string what) { if (!ok) throw new InvalidOperationException("playTint: " + what); }
    static byte[] Pixels(params Tuple<Color,int>[] parts) {
        var list = new List<byte>();
        foreach (var p in parts) for (int i = 0; i < p.Item2; i++) list.AddRange(new[]{ p.Item1.B, p.Item1.G, p.Item1.R, p.Item1.A });
        return list.ToArray();
    }
    static Tuple<Color,int> Part(string hex,int n) { return Tuple.Create(Tokens.Color(hex),n); }
    static double HueOf(Color c) { double h, s, l; PlayTint.ToHsl(c,out h,out s,out l); return h; }
    static double Apart(double a,double b) { double d = Math.Abs(a - b) % 360; return d > 180 ? 360 - d : d; }
    internal static void Run() {
        double text = Tokens.Number("tint.textContrast"), line = Tokens.Number("tint.lineContrast"), sub = Tokens.Number("tint.subAlpha");
        Check(Tokens.Number("tint.subInk") >= sub && Tokens.Number("tint.subInk") <= 1,"tint.subInk between tint.subAlpha and 1");
        double worstText = 99, worstLine = 99; int made = 0;
        for (int h = 0; h < 360; h += 5)
            foreach (double s in new[]{ 0.3, 0.45, 0.7, 1.0 })
                foreach (double l in new[]{ 0.18, 0.3, 0.45, 0.6, 0.75, 0.88 }) {
                    var source = PlayTint.FromHsl(h,s,l);
                    var vivid = PlayTint.Dominant(Pixels(Tuple.Create(source,16)),16);
                    if (!vivid.HasValue) continue;
                    var t = PlayTint.Fit(vivid.Value); made++;
                    foreach (var stop in t.Stops)
                        foreach (var ink in PlayTint.Inks()) {
                            worstText = Math.Min(worstText,Math.Min(PlayTint.Contrast(ink,stop),PlayTint.Contrast(PlayTint.Over(ink,sub,stop),stop)));
                        }
                    foreach (var u in PlayTint.LightSurfaces()) worstLine = Math.Min(worstLine,PlayTint.Contrast(t.Line(false),u));
                    foreach (var u in PlayTint.DarkSurfaces()) worstLine = Math.Min(worstLine,PlayTint.Contrast(t.Line(true),u));
                    if (s >= 0.45 && l >= 0.3 && l <= 0.75) Check(Apart(HueOf(t.Fill),h) <= 360.0 / Tokens.Number("tint.hues") + 2,"hue kept at " + h + "/" + s + "/" + l);
                }
        Check(made > 1200,"too few colours made: " + made);
        Check(worstText >= text,"text contrast " + worstText.ToString("0.00"));
        Check(worstLine >= line,"line contrast " + worstLine.ToString("0.00"));
        foreach (string hex in new[]{ "#000000", "#FFFFFF", "#808080", "#7A8088", "#060B17", "#F4F2EE", "#3A3D42" })
            Check(!PlayTint.Dominant(Pixels(Part(hex,64)),64).HasValue,"dull " + hex + " should keep the brand");
        Check(PlayTint.FromColor(Tokens.Color("#24456B")) == null || PlayTint.FromColor(Tokens.Color("#24456B")).Fill.A == 255,"backdrop colour");
        Check(!PlayTint.Dominant(Pixels(Part("#808080",97),Part("#D02030",3)),100).HasValue,"3 % of red in grey");
        var some = PlayTint.Dominant(Pixels(Part("#808080",70),Part("#D02030",30)),100);
        Check(some.HasValue && Apart(HueOf(some.Value),HueOf(Tokens.Color("#D02030"))) < 10,"30 % of red in grey");
        var won = PlayTint.Dominant(Pixels(Part("#1E46D2",40),Part("#D02030",25),Part("#000000",25),Part("#FFFFFF",10)),100);
        Check(won.HasValue && Apart(HueOf(won.Value),HueOf(Tokens.Color("#1E46D2"))) < 10,"blue over red");
        var red = PlayTint.Dominant(Pixels(Part("#E0102A",50),Part("#E0301A",50)),100);
        Check(red.HasValue && (HueOf(red.Value) < 15 || HueOf(red.Value) > 345),"reds across 0 degrees");
        Check(!PlayTint.Dominant(Pixels(Tuple.Create(Color.FromArgb(0,255,0,0),90),Part("#808080",10)),100).HasValue,"transparent pixels");
        int w = 640, hgt = 360; var big = new byte[w * hgt * 4];
        for (int i = 0; i < w * hgt; i++) { bool left = i % w < w * 0.6; big[i * 4] = (byte)(left ? 40 : 20); big[i * 4 + 1] = (byte)(left ? 180 : 20); big[i * 4 + 2] = (byte)(left ? 235 : 22); big[i * 4 + 3] = 255; }
        var bitmap = BitmapSource.Create(w,hgt,96,96,PixelFormats.Bgra32,null,big,w * 4); bitmap.Freeze();
        var gold = PlayTint.From(bitmap);
        Check(gold != null && Apart(HueOf(gold.Fill),HueOf(Color.FromRgb(235,180,40))) < 12,"bitmap: gold");
        Console.WriteLine("playTint: " + made + " colours, text contrast >= " + worstText.ToString("0.00") + " (need " + text + "), line >= " + worstLine.ToString("0.00") + " (need " + line + ")");
    }
}
}
