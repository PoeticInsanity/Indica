// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace Coroq {
internal sealed partial class Shell {
    sealed class Drawn {
        readonly byte[] pixels;
        readonly int wide;
        internal readonly int High;
        internal Drawn(Visual what,Size size,double scale) {
            var image = new RenderTargetBitmap((int)Math.Round(size.Width * scale),(int)Math.Round(size.Height * scale),96 * scale,96 * scale,PixelFormats.Pbgra32);
            image.Render(what);
            wide = image.PixelWidth; High = image.PixelHeight; pixels = new byte[4 * wide * High];
            image.CopyPixels(pixels,4 * wide,0);
        }
        internal Color At(int x,int y) { int i = 4 * (y * wide + x); return Color.FromArgb(pixels[i + 3],pixels[i + 2],pixels[i + 1],pixels[i]); }
    }
    static int Apart(Color a,Color b) { return new[]{ a.A - b.A, a.R - b.R, a.G - b.G, a.B - b.B }.Max(n => Math.Abs(n)); }
    static bool Among(Color c,params Color[] ends) {
        Func<Func<Color,byte>,bool> within = part => part(c) >= ends.Min(part) - 2 && part(c) <= ends.Max(part) + 2;
        return within(e => e.A) && within(e => e.R) && within(e => e.G) && within(e => e.B);
    }

    internal static void PageCornerChecks(string home) {
        UiContext();
        Motion.Still = true;
        int seen = 0;
        double round = Tokens.Number("shape.seam.radius");
        var scales = new[]{ 1.0, 1.25, 1.5, 1.75, 2.0 };
        try {
            foreach (string look in new[]{"dark","light"}.Concat(ContrastLooks.Keys)) {
                Color[] scheme;
                Materials.Probe = ContrastLooks.TryGetValue(look,out scheme) ? scheme : null;
                var shell = new Shell(home,new Preferences { onboarded = true, language = "en", theme = look.EndsWith("dark",StringComparison.Ordinal) ? "dark" : "light" },true);
                try {
                    foreach (double scale in scales)
                    foreach (bool maximized in new[]{ false, true })
                    foreach (string page in new[]{"help","details"}) {
                        shell.CornerAt(page,scale,maximized ? Math.Round(8 * scale) / scale : 0,round,page == "help" && scale == (maximized ? 1.5 : 1),look + " " + scale * 100 + "% " + (maximized ? "maximized " : "") + page);
                        seen++;
                    }
                } finally { shell.Close(); }
            }
        } finally { Materials.Probe = null; }
        Console.WriteLine("pageCorner: " + seen + " windows, " + scales.Length + " scales, two themes and " + ContrastLooks.Count + " contrast themes, restored and maximized, a page and a picture:"
            + " the rail and the title band alone outside the curve, the page alone inside it, one line of whole pixels along both edges and around the corner");
    }
    void CornerAt(string name,double scale,double inset,double round,bool full,string where) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("pageCorner: " + where + ": " + what); };
        view = new Size(1280,800); current = prefs.library[0]; page = name; frameInset = new Thickness(inset);
        Draw();
        VisualTreeHelper.SetRootDpi(root,new DpiScale(scale,scale));
        Func<Drawn> draw = delegate {
            for (int pass = 0; pass < 2; pass++) { root.Measure(view); root.Arrange(new Rect(view)); root.UpdateLayout(); }
            return new Drawn(root,full ? view : new Size(inset + RailWidth + round + 12,inset + TopBarHeight + round + 12),scale);
        };
        var surface = (Grid)layout.Children[1];
        var seam = surface.Children.OfType<Seam>().Single();
        var whole = draw();
        seam.Visibility = Visibility.Hidden; surface.Clip = null;
        var plain = draw();
        surface.Visibility = Visibility.Hidden;
        var frame = draw();
        double left = (inset + RailWidth) * scale, top = (inset + TopBarHeight) * scale, reach = round * scale, line = Math.Max(1,Math.Round(scale));
        need(Math.Abs(left - Math.Round(left)) < 0.001 && Math.Abs(top - Math.Round(top)) < 0.001,"the page starts on a whole pixel (" + left + ", " + top + ")");
        var edge = pal["PaneEdge"];
        int right = (int)Math.Round((view.Width - inset) * scale) - 1, foot = (int)Math.Round((view.Height - inset) * scale) - 1;
        bool picture = name == "details" && !Materials.Contrast;
        for (int y = (int)top - 3; y < top + reach + 6; y++) for (int x = (int)left - 3; x < left + reach + 6; x++) {
            double across = left + reach - x - 0.5, down = top + reach - y - 0.5;
            bool bend = across > 0 && down > 0;
            double far = bend ? Math.Sqrt(across * across + down * down) : Math.Max(across,down), soft = bend ? 0.75 : 0.25;
            Color now = whole.At(x,y), inside = plain.At(x,y), outside = frame.At(x,y);
            string at = " at " + (x - left) + ", " + (y - top) + " (" + now + ", the page " + inside + ", the frame " + outside + ")";
            if (far > reach + soft) need(Apart(now,outside) <= 1,"the frame shows outside the curve" + at);
            else if (far < reach - line - soft) need(Apart(now,inside) <= 1,"the page shows inside the curve" + at);
            else need(Among(now,inside,outside,SegmentOver(edge,inside)),"nothing but the page, the frame and the line" + at);
            if (!bend && far < reach && far > reach - line && !picture) need(Apart(now,SegmentOver(edge,inside)) <= 1,"a line of " + line + " whole pixels" + at);
        }
        for (int step = 0; step <= 30 && !picture; step++) {
            double angle = step * Math.PI / 60, away = reach - line / 2;
            int x = (int)Math.Floor(left + reach - away * Math.Cos(angle)), y = (int)Math.Floor(top + reach - away * Math.Sin(angle));
            var near = from i in Enumerable.Range(-1,3) from j in Enumerable.Range(-1,3) select Apart(whole.At(x + i,y + j),plain.At(x + i,y + j));
            need(near.Max() * 2 >= Apart(SegmentOver(edge,plain.At(x,y)),plain.At(x,y)),"the line goes around the corner, at " + step * 3 + " degrees");
        }
        for (int y = (int)Math.Ceiling(inset * scale); y < top; y++)
            need(Apart(frame.At((int)left - 1,y),frame.At((int)left,y)) <= 2,"the rail and the title band one surface, no edge between them (" + frame.At((int)left - 1,y) + ", " + frame.At((int)left,y) + ")");
        if (!full) return;
        foreach (int y in new[]{ (int)top + (int)line, foot })
            need(Apart(whole.At(right,y),plain.At(right,y)) <= 1 && Apart(whole.At((int)(left + reach) + 8,y),plain.At((int)(left + reach) + 8,y)) <= 1,"the page whole up to the window's right edge and foot");
        if (!picture) need(Apart(whole.At((int)left,foot),SegmentOver(edge,plain.At((int)left,foot))) <= 1 && Apart(whole.At(right,(int)top),SegmentOver(edge,plain.At(right,(int)top))) <= 1,"the line up to the window's foot and right edge");
    }
}
}
