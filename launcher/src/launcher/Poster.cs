// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;

namespace Coroq {
internal sealed class Poster : FrameworkElement {
    internal const double Foot = 20;
    const double Wide = 752, High = 170, Stroke = 0.3, RingEnd = 15.67;
    static readonly Point Rest = new Point(47.4,38.4);
    readonly Brush ground, copper, rule, side, floor;
    readonly Pen flame;
    internal Poster() {
        Func<string,Color> tone = name => Tokens.Color(Tokens.Text("color.dark." + name + ".value"));
        Color dusk = Tokens.Color(Tokens.Text("gradient.affiche.base")), veil = tone("scrim");
        Func<double,Color> at = alpha => Color.FromArgb((byte)Math.Round(255 * alpha),veil.R,veil.G,veil.B);
        ground = Fade(new Point(0,0),new Point(1,1),Mixed(dusk,tone("copper"),0.26),0,dusk,0.5,Mixed(dusk,tone("teal"),0.12),1);
        side = Fade(new Point(0,0.5),new Point(1,0.5),at(0.85),0,at(0.35),0.55,at(0),0.8);
        floor = Fade(new Point(0.5,0),new Point(0.5,1),at(0),0,at(0),0.5,at(0.6),1);
        copper = Faint(tone("copper"),0.45); rule = Faint(tone("brass"),0.5);
        flame = new Pen(Faint(tone("accentHover"),0.8),Stroke); flame.Freeze();
        IsHitTestVisible = false;
    }
    static Brush Fade(Point from,Point to,Color a,double x,Color b,double y,Color c,double z) {
        var brush = new LinearGradientBrush { StartPoint = from, EndPoint = to };
        brush.GradientStops.Add(new GradientStop(a,x)); brush.GradientStops.Add(new GradientStop(b,y)); brush.GradientStops.Add(new GradientStop(c,z));
        brush.Freeze();
        return brush;
    }
    static Brush Faint(Color color,double opacity) { var brush = new SolidColorBrush(color) { Opacity = opacity }; brush.Freeze(); return brush; }
    static Color Mixed(Color a,Color b,double share) {
        return Color.FromRgb((byte)(a.R + (b.R - a.R) * share),(byte)(a.G + (b.G - a.G) * share),(byte)(a.B + (b.B - a.B) * share));
    }
    protected override void OnRender(DrawingContext dc) {
        double w = RenderSize.Width, h = RenderSize.Height, line = Math.Round(h - Foot), size = (line + 1) / (Rest.Y - RingEnd);
        if (line <= 0) return;
        var whole = new Rect(RenderSize);
        dc.DrawRectangle(ground,null,whole);
        dc.PushTransform(new MatrixTransform(size,0,0,size,w - Rest.X * size,line - Rest.Y * size));
        dc.DrawGeometry(copper,null,Theme.Ring);
        dc.DrawGeometry(null,flame,Theme.Drop);
        dc.Pop();
        dc.DrawRectangle(rule,null,new Rect(0,line,w,2));
        dc.DrawRectangle(side,null,new Rect(0,0,Math.Max(w,Wide * h / High),h));
        dc.DrawRectangle(floor,null,whole);
    }
}

internal sealed partial class Shell {
    static bool BannerArt { get { return !Materials.Contrast; } }
    static Brush OnPoster(string tone) { return Materials.Solid(Tokens.Color(Tokens.Text("color.dark." + tone + ".value"))); }
    Grid Banner(double height,FrameworkElement words) {
        var host = new Grid { MinHeight = height };
        host.Children.Add(new Border { CornerRadius = Theme.Round("banner"), Background = P("Surface"), Margin = new Thickness(BannerArt ? 40 : 0,0,BannerArt ? 40 : 0,0), Effect = BannerArt ? pal.Shadow(50,20,0.5) : null, IsHitTestVisible = false });
        if (BannerArt) host.Children.Add(Theme.ClipRound(new Poster(),"banner"));
        host.Children.Add(new Border { CornerRadius = Theme.Round("banner"), BorderBrush = BannerArt ? Palette.Solid(pal["OnArt"],0.08) : P("EdgeStrong"), BorderThickness = new Thickness(1), IsHitTestVisible = false });
        words.VerticalAlignment = VerticalAlignment.Bottom; words.Margin = new Thickness(32,28,32,Poster.Foot + 8);
        host.Children.Add(words);
        return host;
    }
}
}
