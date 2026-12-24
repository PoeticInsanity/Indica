// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Security.Cryptography;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Shapes;
using ShapePath = System.Windows.Shapes.Path;

namespace Coroq {
internal sealed partial class Shell {
    static void BrandLockupCheck(bool ok,string what) {
        if (!ok) throw new InvalidOperationException("brandLockup: " + what);
    }

    static string BrandLockupSha(byte[] data) {
        using (var sha = SHA256.Create()) return BitConverter.ToString(sha.ComputeHash(data)).Replace("-","").ToLowerInvariant();
    }

    static int[] BrandStopColors(LinearGradientBrush brush) {
        return brush.GradientStops.Select(s => (s.Color.R << 16) | (s.Color.G << 8) | s.Color.B).ToArray();
    }

    internal static void BrandLockupChecks() {
        Action<bool,string> need = BrandLockupCheck;
        need(BrandLockup.ViewBoxWidth == 640 && BrandLockup.ViewBoxHeight == 340,"approved 640x340 viewBox");
        need(BrandLockup.LeafPaths.Length == 7 && BrandLockup.VeinPaths.Length == 7 && BrandLockup.WordPaths.Length == 6,"21 path constants (7 leaves, 7 veins, 6 wordmark)");
        need(BrandLockup.LeafAngles.SequenceEqual(new double[]{-64,-43,-22,0,22,43,64}),"leaf rotations");
        need(BrandLockup.VeinWidths.SequenceEqual(new double[]{1.10,1.10,1.33,1.55,1.33,1.10,1.10}),"vein widths");
        need(BrandLockup.VeinOpacity == 0.92 && BrandLockup.StemWidth == 3.2 && BrandLockup.WordWidth == 15,"stroke constants");
        need(BrandLockup.StemPath == "M 0 0 C -2 10 2 18 0 28","stem path");
        need(BrandLockup.LeafStopsOffsets.SequenceEqual(new double[]{0,0.45,1}) && BrandLockup.LeafStopsColors.SequenceEqual(new[]{0xE2B8FF,0xB45CFF,0x6D28D9}),"leaf stops");
        need(BrandLockup.VeinStopsOffsets.SequenceEqual(new double[]{0,1}) && BrandLockup.VeinStopsColors.SequenceEqual(new[]{0xC6FFB0,0x4ADE80}),"vein stops");
        need(BrandLockup.InkDarkStopsOffsets.SequenceEqual(new double[]{0,0.4,0.75,1}) && BrandLockup.InkDarkStopsColors.SequenceEqual(new[]{0xF5F3FF,0xDDD6FE,0xC4B5FD,0xA78BFA}),"dark ink stops");
        need(BrandLockup.InkLightStopsOffsets.SequenceEqual(new double[]{0,0.45,0.78,1}) && BrandLockup.InkLightStopsColors.SequenceEqual(new[]{0x3B0F7A,0x5B21B6,0x7C3AED,0x9333EA}),"light ink stops");
        need(BrandLockup.DarkAssetSha256 == "926f5a1bc048e847468a99c8abec1497da86b2a70942191c18ef4fa85dedca07","dark asset pin");
        need(BrandLockup.LightAssetSha256 == "95ff9348a431d3c7653b47e5877a6110a7200482344319065faaad51cddcd56d","light asset pin");
        var assembly = typeof(Shell).Assembly;
        foreach (var one in new[]{ Tuple.Create("indica-lockup-dark.svg",BrandLockup.DarkAssetSha256,6647), Tuple.Create("indica-lockup-light.svg",BrandLockup.LightAssetSha256,6649) }) {
            using (var stream = assembly.GetManifestResourceStream(one.Item1)) {
                need(stream != null,one.Item1 + " embedded");
                var bytes = new byte[stream.Length];
                stream.Read(bytes,0,bytes.Length);
                need(bytes.Length == one.Item3 && BrandLockupSha(bytes) == one.Item2,one.Item1 + " hash/size");
            }
        }
        var dark = BrandLockup.Art(true);
        var light = BrandLockup.Art(false);
        need(dark.Children.Count == 21 && light.Children.Count == 21,"art paths 21");
        for (int i = 0; i < 7; i++) {
            var leaf = dark.Children[2 * i] as ShapePath;
            var vein = dark.Children[2 * i + 1] as ShapePath;
            need(leaf != null && vein != null,"leaf/vein " + i);
            var fill = leaf.Fill as LinearGradientBrush;
            var veinBrush = vein.Stroke as LinearGradientBrush;
            need(fill != null && fill.StartPoint == new Point(0,0) && fill.EndPoint == new Point(0.25,1) && BrandStopColors(fill).SequenceEqual(new[]{0xE2B8FF,0xB45CFF,0x6D28D9}),"leaf gradient " + i);
            need(veinBrush != null && veinBrush.StartPoint == new Point(0,0) && veinBrush.EndPoint == new Point(0,1) && BrandStopColors(veinBrush).SequenceEqual(new[]{0xC6FFB0,0x4ADE80}),"vein gradient " + i);
            need(Math.Abs(vein.StrokeThickness - BrandLockup.VeinWidths[i]) < 1e-9 && Math.Abs(vein.Opacity - 0.92) < 1e-9 && vein.StrokeStartLineCap == PenLineCap.Round && vein.StrokeEndLineCap == PenLineCap.Round && vein.StrokeLineJoin == PenLineJoin.Round,"vein stroke " + i);
            need(leaf.RenderTransform is MatrixTransform && vein.RenderTransform is MatrixTransform,"leaf transform " + i);
        }
        var stem = dark.Children[14] as ShapePath;
        need(stem != null && Math.Abs(stem.StrokeThickness - 3.2) < 1e-9 && stem.StrokeStartLineCap == PenLineCap.Round,"stem stroke");
        for (int i = 15; i < 21; i++) {
            var word = dark.Children[i] as ShapePath;
            var wordLight = light.Children[i] as ShapePath;
            need(word != null && wordLight != null,"word path " + i);
            need(Math.Abs(word.StrokeThickness - 15) < 1e-9 && word.StrokeStartLineCap == PenLineCap.Round && word.StrokeEndLineCap == PenLineCap.Round && word.StrokeLineJoin == PenLineJoin.Round,"word stroke " + i);
            var darkBrush = word.Stroke as LinearGradientBrush;
            var lightBrush = wordLight.Stroke as LinearGradientBrush;
            need(darkBrush != null && darkBrush.MappingMode == BrushMappingMode.Absolute && darkBrush.StartPoint == new Point(72,0) && darkBrush.EndPoint == new Point(568,0) && BrandStopColors(darkBrush).SequenceEqual(new[]{0xF5F3FF,0xDDD6FE,0xC4B5FD,0xA78BFA}),"dark ink brush " + i);
            need(lightBrush != null && lightBrush.MappingMode == BrushMappingMode.Absolute && BrandStopColors(lightBrush).SequenceEqual(new[]{0x3B0F7A,0x5B21B6,0x7C3AED,0x9333EA}),"light ink brush " + i);
        }
        foreach (bool isDark in new[]{true,false}) {
            foreach (double width in new[]{104.0,112.0}) {
                var box = Theme.BrandLockup(width,isDark) as Viewbox;
                need(box != null && box.Width == width && Math.Abs(box.Height - width * 340 / 640) < 1e-9 && AutomationProperties.GetName(box) == "Indica","BrandLockup viewbox " + width);
                var art = box.Child as Canvas;
                need(art != null && art.Width == 640 && art.Height == 340 && art.Children.Count == 21,"BrandLockup art " + width);
            }
        }
        var frame = new GlassFrame();
        var bar = typeof(GlassFrame).GetField("brand",BindingFlags.Instance | BindingFlags.NonPublic).GetValue(frame) as StackPanel;
        need(bar != null && bar.Children.Count == 2,"titlebar brand children");
        var icon = bar.Children[0] as Viewbox;
        need(icon != null && icon.Width == 18 && icon.Height == 18 && AutomationProperties.GetName(icon) == "Indica","titlebar leaf Logo(18)");
        var title = bar.Children[1] as TextBlock;
        need(title != null && title.Text == "Indica" && title.FontSize == 13 && title.FontFamily == Theme.Title,"titlebar plain 13px Indica caption");
        need(!(bar.Children[1] is Canvas) && !(bar.Children[1] is Viewbox),"titlebar caption is not a lockup/wordmark mark");
        Console.WriteLine("brandLockup: approved 640x340 lockup; embedded SVG hashes/sizes pinned; 7 leaf fills, 7 vein strokes, stem 3.2, 6 wordmark strokes 15; dark/light ink stops; About width 112, rail width 104");
    }

    static void BrandShot(Shell shell,string file,Size size) {
        for (int pass = 0; pass < 3; pass++) {
            shell.root.Measure(size); shell.root.Arrange(new Rect(size)); shell.root.UpdateLayout();
        }
        var bmp = new RenderTargetBitmap((int)size.Width,(int)size.Height,96,96,PixelFormats.Pbgra32);
        bmp.Render(shell.root);
        var png = new PngBitmapEncoder(); png.Frames.Add(BitmapFrame.Create(bmp));
        using (var stream = File.Create(file)) png.Save(stream);
    }

    internal static void BrandLockupProofChecks(string home) {
        string outDir = Environment.GetEnvironmentVariable("COROQ_BRAND_PROOF_DIR");
        if (String.IsNullOrWhiteSpace(outDir) || !System.IO.Path.IsPathRooted(outDir)) throw new InvalidOperationException("brandLockupProof: COROQ_BRAND_PROOF_DIR must be an absolute folder");
        Directory.CreateDirectory(outDir);
        RenderOptions.ProcessRenderMode = System.Windows.Interop.RenderMode.SoftwareOnly;
        UiContext();
        Motion.Still = true;
        foreach (bool isDark in new[]{true,false}) {
            string theme = isDark ? "dark" : "light";
            var prefs = new Preferences { theme = theme, language = "en", onboarded = true };
            var shell = new Shell(home,prefs,true);
            try {
                shell.page = "library"; shell.RenderPage(false);
                BrandShot(shell,System.IO.Path.Combine(outDir,"library-rail-" + theme + ".png"),new Size(1280,800));
                shell.page = "settings"; shell.section = "about"; shell.RenderPage(false);
                BrandShot(shell,System.IO.Path.Combine(outDir,"about-" + theme + ".png"),new Size(1280,800));
            } finally { shell.Close(); }
        }
        Console.WriteLine("brandLockupProof: library-rail and about offscreen screenshots in dark and light saved to " + outDir);
    }
}
}
