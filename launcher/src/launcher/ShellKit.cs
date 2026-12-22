// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    Grid FloatingCard(double width,string tone,out StackPanel body) {
        var card = new Grid { Width = width, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
        card.Children.Add(DialogGlass());
        var face = new Plate { Role = "dialog", Padding = new Thickness(28,26,26,22) };
        body = new StackPanel();
        face.Child = body;
        card.Children.Add(face);
        FitDialog(card,face,body);
        return card;
    }
    const double DialogRoom = 2 * TopBarHeight + 8, DialogRoomBeside = 32;
    void FitDialog(Grid card,Decorator face,Panel content,FrameworkElement actions = null) {
        if (face.Child == content) face.Child = null;
        var holder = actions != null ? actions.Parent as Panel : null;
        if (holder != null) holder.Children.Remove(actions);
        var scroll = new ScrollViewer { Style = S("DialogScroll"), VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Content = content, Focusable = false };
        Theme.RoomForRings(scroll,content);
        var dock = new DockPanel();
        if (actions != null) { DockPanel.SetDock(actions,Dock.Bottom); dock.Children.Add(actions); }
        dock.Children.Add(scroll);
        face.Child = dock;
        var host = overlay;
        Action fit = delegate {
            bool drawn = host != null && host.ActualHeight > 0;
            double room = drawn ? host.ActualHeight : view.Height, beside = (drawn ? host.ActualWidth : view.Width) - 6 * CaptionWidth;
            card.MaxHeight = Math.Max(160,room - card.Margin.Top - card.Margin.Bottom - (card.Width <= beside ? DialogRoomBeside : DialogRoom));
        };
        fit();
        if (host != null) {
            SizeChangedEventHandler follow = (s,e) => fit();
            host.SizeChanged += follow;
            card.Unloaded += delegate { host.SizeChanged -= follow; };
        }
    }
    FrameworkElement DialogGlass() { return Floating("dialog",null,60); }
    Plate DialogFace(Grid card,Thickness padding,bool clip = false) {
        card.Children.Add(DialogGlass());
        var face = Theme.Plate("dialog"); face.Padding = padding; face.ClipContent = clip;
        return face;
    }
    Grid CutBox(string kind,UIElement content,Brush fill,System.Windows.Media.Effects.Effect lift,Brush edge,out Plate under,out Plate line,double edgeWidth = 1) {
        var host = new Grid();
        under = Theme.Plate(kind); under.Fill = fill; under.Effect = lift;
        host.Children.Add(under);
        var clip = Theme.Plate(kind); clip.ClipContent = true; clip.Child = content;
        host.Children.Add(clip);
        line = Theme.Plate(kind); line.Stroke = edge; line.StrokeThickness = edgeWidth; line.IsHitTestVisible = false;
        host.Children.Add(line);
        return host;
    }
    internal static FrameworkElement Affiche() {
        Func<string,Color> art = path => Tokens.Color(Tokens.Text(path));
        Func<object,double> number = o => Convert.ToDouble(o,CultureInfo.InvariantCulture);
        var scene = new Grid { ClipToBounds = true, IsHitTestVisible = false, Background = Materials.Solid(art("gradient.affiche.base")) };
        double fade = Tokens.Number("gradient.affiche.fade");
        foreach (Dictionary<string,object> glow in (System.Collections.ArrayList)Tokens.Get("gradient.affiche.glows")) {
            var c = Tokens.Color((string)glow["color"]);
            var center = (System.Collections.ArrayList)glow["center"]; var radius = (System.Collections.ArrayList)glow["radius"];
            var at = new Point(number(center[0]),number(center[1]));
            var brush = new RadialGradientBrush { Center = at, GradientOrigin = at, RadiusX = number(radius[0]), RadiusY = number(radius[1]) };
            brush.GradientStops.Add(new GradientStop(Color.FromArgb((byte)(255 * number(glow["alpha"])),c.R,c.G,c.B),0));
            brush.GradientStops.Add(new GradientStop(Color.FromArgb(0,c.R,c.G,c.B),fade));
            brush.Freeze();
            scene.Children.Add(new Border { Background = brush });
        }
        var mark = Theme.Logo(430,Materials.Solid(art("color.dark.copper.value"))); mark.Opacity = 0.16;
        Canvas.SetLeft(mark,470); Canvas.SetTop(mark,-46);
        var canvas = new Canvas { Width = 800, Height = 360, Children = { mark } };
        scene.Children.Add(new Viewbox { Child = canvas, Stretch = Stretch.UniformToFill, HorizontalAlignment = HorizontalAlignment.Right });
        return scene;
    }
    Border IconTile(string glyph,string tone,double size = 40) {
        Brush ink = P(tone == "Accent" ? "AccentLine" : tone);
        Brush soft = tone == "Accent" ? P("AccentSoft") : tone == "Danger" ? P("DangerSoft") : tone == "Amber" ? P("AmberSoft") : tone == "Teal" ? P("TealSoft") : P("Deep");
        var icon = Glyph(glyph,Math.Round(size * 0.46),ink); icon.HorizontalAlignment = HorizontalAlignment.Center;
        return new Border { Width = size, Height = size, Background = soft, Child = icon, CornerRadius = Theme.Round(size >= 48 ? "panel" : "icon") };
    }
    Border KeyCap(string keys,bool onArt = false) {
        return new Border { Background = onArt ? Palette.Solid(Colors.Black,0.25) : P("Edge"),
            Padding = new Thickness(7,0,7,0), Height = 22, VerticalAlignment = VerticalAlignment.Center, CornerRadius = Theme.Round("key"),
            Child = new TextBlock { Text = keys, FontFamily = Mono, FontWeight = FontWeights.Medium, FontSize = Tokens.Number("type.tag.size"), Foreground = onArt ? P("OnArtMuted") : P("Muted"),
                VerticalAlignment = VerticalAlignment.Center } };
    }
    Button BtnAfter(string caption,Action act,string style,string glyph) {
        var b = Btn(caption,act,style,glyph);
        var row = b.Content as StackPanel;
        if (row != null && row.Children.Count == 2) {
            var icon = (FrameworkElement)row.Children[0]; row.Children.RemoveAt(0); row.Children.Add(icon);
            icon.Margin = new Thickness(9,0,0,0);
        }
        return b;
    }
    void Unavailable(FrameworkElement e,string reason) {
        if (e == null) return;
        e.IsEnabled = false;
        if (!String.IsNullOrEmpty(reason)) { e.ToolTip = reason; ToolTipService.SetShowOnDisabled(e,true); AutomationProperties.SetHelpText(e,reason); }
    }
    void Busy(Button b,string doing) {
        var row = new StackPanel { Orientation = Orientation.Horizontal };
        var ring = Theme.Spinner(15,(Brush)b.Foreground); ring.Margin = new Thickness(0,0,9,0); row.Children.Add(ring);
        row.Children.Add(new TextBlock { Text = doing, VerticalAlignment = VerticalAlignment.Center });
        b.Content = row; b.IsEnabled = false; b.Opacity = 1;
        AutomationProperties.SetName(b,doing);
    }
    FrameworkElement EmptyState(string glyph,string title,string hint,params Button[] actions) {
        var box = new StackPanel { HorizontalAlignment = HorizontalAlignment.Center, Margin = new Thickness(0,40,0,40), MaxWidth = 640 };
        var tile = IconTile(glyph,"Accent",56); tile.HorizontalAlignment = HorizontalAlignment.Center; box.Children.Add(tile);
        var t = Heading(title,20,P("Ink")); t.HorizontalAlignment = HorizontalAlignment.Center; t.TextAlignment = TextAlignment.Center; t.Margin = new Thickness(0,18,0,6); box.Children.Add(t);
        var d = Hints.Mark(Text(hint,14,P("Muted"))); d.HorizontalAlignment = HorizontalAlignment.Center; d.TextAlignment = TextAlignment.Center; box.Children.Add(d);
        if (actions.Length > 0) {
            var row = new WrapPanel { HorizontalAlignment = HorizontalAlignment.Center, Margin = new Thickness(0,20,0,0) };
            foreach (var a in actions) { a.Margin = new Thickness(5,0,5,8); row.Children.Add(a); }
            box.Children.Add(row);
        }
        return box;
    }
}
}
