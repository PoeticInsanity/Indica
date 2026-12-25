// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;
using Path = System.Windows.Shapes.Path;

namespace Coroq {
internal static class BrandLockup {
    internal const string DarkAssetSha256 = "926f5a1bc048e847468a99c8abec1497da86b2a70942191c18ef4fa85dedca07";
    internal const string LightAssetSha256 = "95ff9348a431d3c7653b47e5877a6110a7200482344319065faaad51cddcd56d";
    internal const double ViewBoxWidth = 640, ViewBoxHeight = 340;
    internal const double LeafScale = 1.16, LeafDrop = -14, WordWidth = 15, VeinOpacity = 0.92, StemWidth = 3.2;
    internal static readonly double[] LeafAngles = { -64, -43, -22, 0, 22, 43, 64 };
    internal static readonly string[] LeafPaths = {
        "M 0 2 C -3.15 -3.36 -6.93 -6.72 -6.55 -10.92 C -11.97 -14.28 -11.97 -16.80 -7.31 -18.48 C -12.85 -23.10 -11.59 -26.04 -5.80 -28.56 C -6.93 -33.60 -2.77 -38.64 0.00 -42.00 C 2.77 -38.64 6.93 -33.60 5.80 -28.56 C 11.59 -26.04 12.85 -23.10 7.31 -18.48 C 11.97 -16.80 11.97 -14.28 6.55 -10.92 C 6.93 -6.72 3.15 -3.36 0.00 -0.00 Z",
        "M 0 2 C -4.35 -4.64 -9.57 -9.28 -9.05 -15.08 C -16.53 -19.72 -16.53 -23.20 -10.09 -25.52 C -17.75 -31.90 -16.01 -35.96 -8.00 -39.44 C -9.57 -46.40 -3.83 -53.36 0.00 -58.00 C 3.83 -53.36 9.57 -46.40 8.00 -39.44 C 16.01 -35.96 17.75 -31.90 10.09 -25.52 C 16.53 -23.20 16.53 -19.72 9.05 -15.08 C 9.57 -9.28 4.35 -4.64 0.00 -0.00 Z",
        "M 0 2 C -5.55 -5.92 -12.21 -11.84 -11.54 -19.24 C -21.09 -25.16 -21.09 -29.60 -12.88 -32.56 C -22.64 -40.70 -20.42 -45.88 -10.21 -50.32 C -12.21 -59.20 -4.88 -68.08 0.00 -74.00 C 4.88 -68.08 12.21 -59.20 10.21 -50.32 C 20.42 -45.88 22.64 -40.70 12.88 -32.56 C 21.09 -29.60 21.09 -25.16 11.54 -19.24 C 12.21 -11.84 5.55 -5.92 0.00 -0.00 Z",
        "M 0 2 C -6.45 -6.88 -14.19 -13.76 -13.42 -22.36 C -24.51 -29.24 -24.51 -34.40 -14.96 -37.84 C -26.32 -47.30 -23.74 -53.32 -11.87 -58.48 C -14.19 -68.80 -5.68 -79.12 0.00 -86.00 C 5.68 -79.12 14.19 -68.80 11.87 -58.48 C 23.74 -53.32 26.32 -47.30 14.96 -37.84 C 24.51 -34.40 24.51 -29.24 13.42 -22.36 C 14.19 -13.76 6.45 -6.88 0.00 -0.00 Z",
        "M 0 2 C -5.55 -5.92 -12.21 -11.84 -11.54 -19.24 C -21.09 -25.16 -21.09 -29.60 -12.88 -32.56 C -22.64 -40.70 -20.42 -45.88 -10.21 -50.32 C -12.21 -59.20 -4.88 -68.08 0.00 -74.00 C 4.88 -68.08 12.21 -59.20 10.21 -50.32 C 20.42 -45.88 22.64 -40.70 12.88 -32.56 C 21.09 -29.60 21.09 -25.16 11.54 -19.24 C 12.21 -11.84 5.55 -5.92 0.00 -0.00 Z",
        "M 0 2 C -4.35 -4.64 -9.57 -9.28 -9.05 -15.08 C -16.53 -19.72 -16.53 -23.20 -10.09 -25.52 C -17.75 -31.90 -16.01 -35.96 -8.00 -39.44 C -9.57 -46.40 -3.83 -53.36 0.00 -58.00 C 3.83 -53.36 9.57 -46.40 8.00 -39.44 C 16.01 -35.96 17.75 -31.90 10.09 -25.52 C 16.53 -23.20 16.53 -19.72 9.05 -15.08 C 9.57 -9.28 4.35 -4.64 0.00 -0.00 Z",
        "M 0 2 C -3.15 -3.36 -6.93 -6.72 -6.55 -10.92 C -11.97 -14.28 -11.97 -16.80 -7.31 -18.48 C -12.85 -23.10 -11.59 -26.04 -5.80 -28.56 C -6.93 -33.60 -2.77 -38.64 0.00 -42.00 C 2.77 -38.64 6.93 -33.60 5.80 -28.56 C 11.59 -26.04 12.85 -23.10 7.31 -18.48 C 11.97 -16.80 11.97 -14.28 6.55 -10.92 C 6.93 -6.72 3.15 -3.36 0.00 -0.00 Z",
    };

    internal static readonly string[] VeinPaths = {
        "M 0 -0.02 L 0 -36.96 M 0 -0.20 L -6.93 -19.32 M 0 -0.20 L 6.93 -19.32 M 0 -0.40 L -5.80 -27.72 M 0 -0.40 L 5.80 -27.72 ",
        "M 0 -0.02 L 0 -51.04 M 0 -0.20 L -9.57 -26.68 M 0 -0.20 L 9.57 -26.68 M 0 -0.40 L -8.00 -38.28 M 0 -0.40 L 8.00 -38.28 ",
        "M 0 -0.02 L 0 -65.12 M 0 -0.20 L -12.21 -34.04 M 0 -0.20 L 12.21 -34.04 M 0 -0.40 L -10.21 -48.84 M 0 -0.40 L 10.21 -48.84 ",
        "M 0 -0.02 L 0 -75.68 M 0 -0.20 L -14.19 -39.56 M 0 -0.20 L 14.19 -39.56 M 0 -0.40 L -11.87 -56.76 M 0 -0.40 L 11.87 -56.76 ",
        "M 0 -0.02 L 0 -65.12 M 0 -0.20 L -12.21 -34.04 M 0 -0.20 L 12.21 -34.04 M 0 -0.40 L -10.21 -48.84 M 0 -0.40 L 10.21 -48.84 ",
        "M 0 -0.02 L 0 -51.04 M 0 -0.20 L -9.57 -26.68 M 0 -0.20 L 9.57 -26.68 M 0 -0.40 L -8.00 -38.28 M 0 -0.40 L 8.00 -38.28 ",
        "M 0 -0.02 L 0 -36.96 M 0 -0.20 L -6.93 -19.32 M 0 -0.20 L 6.93 -19.32 M 0 -0.40 L -5.80 -27.72 M 0 -0.40 L 5.80 -27.72 ",
    };
    internal static readonly double[] VeinWidths = { 1.10, 1.10, 1.33, 1.55, 1.33, 1.10, 1.10 };

    internal const string StemPath = "M 0 0 C -2 10 2 18 0 28";
    internal static readonly string[] WordPaths = {
        "M 80 226 V 302",
        "M 120 302 V 226 L 186 302 V 226",
        "M 230 226 H 258 C 286 226 304 242 304 264 C 304 286 286 302 258 302 H 230 Z",
        "M 352 226 V 302",
        "M 466 242 C 454 230 440 224 424 224 C 398 224 388 240 388 264 C 388 288 398 304 424 304 C 440 304 454 298 466 286",
        "M 494 302 L 532 226 L 570 302 M 505 277 H 559",
    };

    internal static readonly double[] LeafStopsOffsets = { 0.00, 0.45, 1.00 };
    internal static readonly int[] LeafStopsColors = { 0xe2b8ff, 0xb45cff, 0x6d28d9 };

    internal static readonly double[] VeinStopsOffsets = { 0.00, 1.00 };
    internal static readonly int[] VeinStopsColors = { 0xc6ffb0, 0x4ade80 };

    internal static readonly double[] InkDarkStopsOffsets = { 0.00, 0.40, 0.75, 1.00 };
    internal static readonly int[] InkDarkStopsColors = { 0xf5f3ff, 0xddd6fe, 0xc4b5fd, 0xa78bfa };

    internal static readonly double[] InkLightStopsOffsets = { 0.00, 0.45, 0.78, 1.00 };
    internal static readonly int[] InkLightStopsColors = { 0x3b0f7a, 0x5b21b6, 0x7c3aed, 0x9333ea };


    struct Affine {
        internal double A, B, C, D, Tx, Ty;
        internal static Affine Translate(double x, double y) { return new Affine { A = 1, D = 1, Tx = x, Ty = y }; }
        internal static Affine Scale(double f) { return new Affine { A = f, D = f }; }
        internal static Affine Rotate(double degrees) {
            double rad = degrees * Math.PI / 180.0, sin = Math.Sin(rad), cos = Math.Cos(rad);
            return new Affine { A = cos, B = sin, C = -sin, D = cos };
        }
        internal static Affine Mul(Affine outer, Affine inner) {
            return new Affine {
                A = outer.A * inner.A + outer.C * inner.B,
                B = outer.B * inner.A + outer.D * inner.B,
                C = outer.A * inner.C + outer.C * inner.D,
                D = outer.B * inner.C + outer.D * inner.D,
                Tx = outer.A * inner.Tx + outer.C * inner.Ty + outer.Tx,
                Ty = outer.B * inner.Tx + outer.D * inner.Ty + outer.Ty,
            };
        }
        internal MatrixTransform Transform() { return new MatrixTransform(new Matrix(A, B, C, D, Tx, Ty)); }
    }

    static Affine LeafMatrix(int index) {
        return Affine.Mul(
            Affine.Translate(246, 10),
            Affine.Mul(
                Affine.Scale(LeafScale),
                Affine.Mul(
                    Affine.Translate(64, 108),
                    Affine.Mul(Affine.Rotate(LeafAngles[index]), Affine.Translate(0, LeafDrop)))));
    }

    static Affine StemMatrix() { return Affine.Mul(Affine.Translate(246, 10), Affine.Mul(Affine.Scale(LeafScale), Affine.Translate(64, 108))); }
    static Affine WordMatrix() { return Affine.Translate(-5, 0); }

    static LinearGradientBrush Stops(Point start, Point end, double[] offsets, int[] colors) {
        var brush = new LinearGradientBrush { StartPoint = start, EndPoint = end };
        for (int i = 0; i < offsets.Length; i++) {
            int rgb = colors[i];
            brush.GradientStops.Add(new GradientStop(Color.FromRgb((byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb), offsets[i]));
        }
        brush.Freeze();
        return brush;
    }

    static LinearGradientBrush LeafBrush() { return Stops(new Point(0, 0), new Point(0.25, 1), LeafStopsOffsets, LeafStopsColors); }
    static LinearGradientBrush VeinBrush() { return Stops(new Point(0, 0), new Point(0, 1), VeinStopsOffsets, VeinStopsColors); }
    static LinearGradientBrush InkBrush(bool dark) {
        var brush = new LinearGradientBrush { MappingMode = BrushMappingMode.Absolute, StartPoint = new Point(72, 0), EndPoint = new Point(568, 0) };
        double[] offsets = dark ? InkDarkStopsOffsets : InkLightStopsOffsets;
        int[] colors = dark ? InkDarkStopsColors : InkLightStopsColors;
        for (int i = 0; i < offsets.Length; i++) {
            int rgb = colors[i];
            brush.GradientStops.Add(new GradientStop(Color.FromRgb((byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb), offsets[i]));
        }
        brush.Freeze();
        return brush;
    }

    static Path StrokePath(string data, Brush stroke, double width, Transform transform, double opacity) {
        return new Path {
            Data = Geometry.Parse(data), Stroke = stroke, StrokeThickness = width, Fill = null,
            StrokeStartLineCap = PenLineCap.Round, StrokeEndLineCap = PenLineCap.Round, StrokeLineJoin = PenLineJoin.Round,
            Opacity = opacity, RenderTransform = transform, SnapsToDevicePixels = true,
        };
    }

    internal static Canvas Art(bool dark) {
        var canvas = new Canvas { Width = ViewBoxWidth, Height = ViewBoxHeight };
        var leaf = LeafBrush();
        var vein = VeinBrush();
        for (int i = 0; i < LeafPaths.Length; i++) {
            var transform = LeafMatrix(i).Transform();
            canvas.Children.Add(new Path { Data = Geometry.Parse(LeafPaths[i]), Fill = leaf, RenderTransform = transform, SnapsToDevicePixels = true });
            canvas.Children.Add(StrokePath(VeinPaths[i], vein, VeinWidths[i], transform, VeinOpacity));
        }
        canvas.Children.Add(StrokePath(StemPath, vein, StemWidth, StemMatrix().Transform(), 1));
        var ink = InkBrush(dark);
        var word = WordMatrix().Transform();
        foreach (string data in WordPaths) canvas.Children.Add(StrokePath(data, ink, WordWidth, word, 1));
        return canvas;
    }

    internal static double HeightFor(double width) { return width * ViewBoxHeight / ViewBoxWidth; }

    internal static FrameworkElement Build(double width, bool dark) {
        var box = new Viewbox {
            Width = width, Height = HeightFor(width), Stretch = Stretch.Uniform, StretchDirection = StretchDirection.Both,
            Child = Art(dark), VerticalAlignment = VerticalAlignment.Center, HorizontalAlignment = HorizontalAlignment.Left,
            SnapsToDevicePixels = true,
        };
        AutomationProperties.SetName(box, "Indica");
        return box;
    }
}
}
