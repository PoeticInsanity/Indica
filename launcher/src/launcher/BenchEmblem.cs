// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Shapes;

namespace Coroq {
internal static class BenchEmblem {
    static readonly Brush Tile = Ink(0x10,0x10,0x18), Edge = Ink(0x3D,0x3E,0x56), Lime = Ink(0xE0,0xF0,0x50);

    internal static FrameworkElement Draw(double size) {
        var tile = new Canvas { Width = 32, Height = 32 };
        tile.Children.Add(new Path { Data = Geometry.Parse("M7.5,0.5 H24.5 A7,7 0 0 1 31.5,7.5 V24.5 A7,7 0 0 1 24.5,31.5 H7.5 A7,7 0 0 1 0.5,24.5 V7.5 A7,7 0 0 1 7.5,0.5 Z"), Fill = Tile, Stroke = Edge, StrokeThickness = 1 });
        tile.Children.Add(new Path { Data = Geometry.Parse("M4.5,11.2 H9.5 L15,21.5 L20,11.2"), Stroke = Lime, StrokeThickness = 3.2,
            StrokeStartLineCap = PenLineCap.Square, StrokeEndLineCap = PenLineCap.Square, StrokeLineJoin = PenLineJoin.Miter });
        tile.Children.Add(new Path { Data = Geometry.Parse("M23.2,9.8 H26.7 V22 H23.2 Z"), Fill = Lime });
        return new Viewbox { Width = size, Height = size, Child = tile, VerticalAlignment = VerticalAlignment.Center };
    }
    static Brush Ink(byte red,byte green,byte blue) { var ink = new SolidColorBrush(Color.FromRgb(red,green,blue)); ink.Freeze(); return ink; }
}
}
