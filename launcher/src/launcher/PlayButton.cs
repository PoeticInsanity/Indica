// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Effects;

namespace Coroq {
internal enum PlayLook { Flame, Work, Held, Again, Live, Repair, Off }

internal sealed class PlayFace {
    internal string Label, Sub, Status, Why, Icon = "play", Tone = "Ok";
    internal PlayLook Look;
    internal double Fill = -1;
    internal bool Stops;
    internal Action Act;
}

internal sealed class SplitPart : Button {
    internal Action<bool> Pressing;
    protected override void OnIsPressedChanged(DependencyPropertyChangedEventArgs e) {
        base.OnIsPressedChanged(e);
        if (Pressing != null) Pressing(IsPressed);
    }
}

internal sealed class PlaySplit : Grid {
    const double SubInk = 0.82, GaugeEdge = 2, Glow = 0.55, GlowHover = 0.95;
    static readonly Color Pale = Color.FromRgb(255,246,235);
    internal readonly SplitPart Main = new SplitPart(), More = new SplitPart();
    internal PlayFace Face { get; private set; }
    readonly Palette pal;
    readonly string title, more, stop;
    readonly double least;
    readonly Plate halo = new Plate { Role = "play", IsHitTestVisible = false };
    readonly Border ground = new Border(), sheen = new Border(), mainWash = Wash(), side = new Border(), moreWash = Wash(), floor = new Border(), rim = new Border { BorderThickness = new Thickness(1), IsHitTestVisible = false };
    readonly Border seam = new Border { Width = 1, HorizontalAlignment = HorizontalAlignment.Left }, gauge = new Border { HorizontalAlignment = HorizontalAlignment.Left, BorderThickness = new Thickness(0,0,GaugeEdge,0) };
    readonly Grid lead = new Grid { Width = 24, Height = 24, Margin = new Thickness(0,0,14,0), VerticalAlignment = VerticalAlignment.Center }, end = new Grid();
    readonly StackPanel words = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
    readonly TextBlock label, sub;
    readonly TranslateTransform shift = new TranslateTransform();

    internal PlaySplit(Palette palette,Style part,string game,string moreWord,string stopWord,bool large) {
        pal = palette; title = game; more = moreWord; stop = stopWord; least = large ? 176 : 150;
        Height = Tokens.Number(large ? "control.split" : "control.splitCompact");
        HorizontalAlignment = HorizontalAlignment.Left; SnapsToDevicePixels = true; RenderTransform = shift;
        halo.Effect = new BlurEffect { Radius = Tokens.Number("motion.haloBlur"), RenderingBias = RenderingBias.Performance };
        halo.Margin = new Thickness(6,10,6,-6); halo.Opacity = Glow;
        label = Line(17,20,FontWeights.SemiBold); sub = Line(12.5,14,FontWeights.Medium); sub.Margin = new Thickness(0,3,0,0);
        words.Children.Add(label); words.Children.Add(sub);
        words.SizeChanged += delegate { if (words.ActualWidth > words.MinWidth) words.MinWidth = Math.Ceiling(words.ActualWidth); };
        var row = new DockPanel(); DockPanel.SetDock(lead,Dock.Left); row.Children.Add(lead); row.Children.Add(words);
        Main.Style = More.Style = part;
        Main.Padding = new Thickness(22,0,30,0); Main.Content = row; More.Content = end; More.HorizontalContentAlignment = HorizontalAlignment.Center;

        var paint = Halves(); paint.IsHitTestVisible = false;
        foreach (var under in new[]{ ground, sheen, gauge, mainWash, side, moreWash, seam, floor }) paint.Children.Add(under);
        foreach (var right in new[]{ side, moreWash, seam }) SetColumn(right,1);
        SetColumnSpan(floor,2);
        var parts = Halves(); parts.Children.Add(Main); parts.Children.Add(More); SetColumn(More,1);
        rim.CornerRadius = Theme.Round("play");
        Children.Add(halo); Children.Add(Theme.ClipRound(paint,"play")); Children.Add(rim); Children.Add(parts);
        Follow(Main,mainWash); Follow(More,moreWash);
        Main.SizeChanged += delegate { Level(false); };
    }
    static Border Wash() { return new Border { Background = Palette.Solid(Colors.White,0.14), Opacity = 0 }; }
    static TextBlock Line(double size,double line,FontWeight weight) {
        return new TextBlock { FontFamily = Theme.Text, FontWeight = weight, FontSize = size, LineHeight = line, LineStackingStrategy = LineStackingStrategy.BlockLineHeight, TextTrimming = TextTrimming.CharacterEllipsis };
    }
    static Grid Halves() {
        var grid = new Grid();
        grid.ColumnDefinitions.Add(new ColumnDefinition()); grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(Tokens.Number("control.splitMore")) });
        return grid;
    }
    void Follow(SplitPart half,Border wash) {
        half.Pressing = down => Motion.To(shift,TranslateTransform.YProperty,down ? 1 : 0,(int)Tokens.Number(down ? "motion.press" : "motion.playRelease"));
        half.MouseEnter += delegate { Motion.To(wash,OpacityProperty,1,120); Motion.To(halo,OpacityProperty,GlowHover,(int)Tokens.Number("motion.hoverOut")); };
        half.MouseLeave += delegate { Motion.To(wash,OpacityProperty,0,(int)Tokens.Number("motion.playHoverOut")); if (!IsMouseOver) Motion.To(halo,OpacityProperty,Glow,(int)Tokens.Number("motion.haloOut")); };
    }

    internal void Show(PlayFace face) {
        var was = Face;
        Face = face;
        bool turned = was == null || was.Look != face.Look;
        if (turned) { words.MinWidth = 0; Paint(); }
        if (turned || was.Icon != face.Icon) { lead.Children.Clear(); lead.Children.Add(Lead(face.Icon)); }
        if (turned || was.Stops != face.Stops) { end.Children.Clear(); end.Children.Add(face.Stops ? Square() : Icons.Draw("chevron-down",18,Ink)); }
        label.Text = face.Label; sub.Text = face.Sub;
        Main.IsEnabled = face.Act != null; mainWash.Visibility = face.Act == null ? Visibility.Collapsed : Visibility.Visible;
        Main.ToolTip = face.Why; More.ToolTip = face.Stops ? stop : more;
        Say(Main,face.Label + " " + title,face.Why == null ? face.Sub : face.Sub + ", " + face.Why);
        Say(More,face.Stops ? stop : more,title);
        Level(was != null && was.Fill >= 0);
    }
    static void Say(DependencyObject part,string name,string help) {
        if (AutomationProperties.GetName(part) != name) AutomationProperties.SetName(part,name);
        if (AutomationProperties.GetHelpText(part) != help) AutomationProperties.SetHelpText(part,help);
    }
    void Level(bool slide) {
        bool on = Face != null && Face.Fill >= 0;
        gauge.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
        if (!on || Main.ActualWidth <= 0) return;
        double to = Math.Max(GaugeEdge,Math.Round(Main.ActualWidth * Math.Min(1,Face.Fill)));
        if (slide && !Double.IsNaN(gauge.Width)) Motion.To(gauge,WidthProperty,to,600);
        else { gauge.BeginAnimation(WidthProperty,null); gauge.Width = to; }
    }

    bool Bright { get { return Face.Look == PlayLook.Flame || Face.Look == PlayLook.Repair; } }
    SolidColorBrush Ink { get { return pal.Brush(Bright ? "AccentInk" : Materials.Contrast ? "Ink" : "OnArt"); } }
    void Paint() {
        var look = Face.Look;
        bool plain = Materials.Contrast, bright = Bright;
        string left = look == PlayLook.Flame ? "split" : look == PlayLook.Repair ? "repair" : look == PlayLook.Live ? "playing" : look == PlayLook.Again ? "splitAgain" : "preparing";
        string right = look == PlayLook.Flame ? "splitMore" : bright || look == PlayLook.Live ? left : "splitQuiet";
        ground.Background = plain ? pal.Brush(bright ? "Accent" : "Window") : pal.Gradient(left);
        side.Background = plain ? ground.Background : pal.Gradient(right);
        sheen.Background = plain || !bright ? null : pal.Gradient("shine");
        floor.Background = plain ? null : pal.Gradient("splitFloor");
        seam.Background = plain ? Ink : bright ? Palette.Solid(Color.FromRgb(120,50,0),0.35) : Palette.Solid(Pale,0.14);
        gauge.Background = plain ? pal.Brush("Hover") : pal.Gradient(look == PlayLook.Held ? "gaugeHeld" : "gauge");
        gauge.BorderBrush = plain ? Ink : Palette.Solid(Color.FromRgb(255,236,210),0.9);
        rim.BorderBrush = plain ? Ink : Rim(look,bright);
        halo.Visibility = plain || look == PlayLook.Off ? Visibility.Collapsed : Visibility.Visible;
        halo.Fill = bright ? pal.Gradient(left) : Palette.Solid(Colors.Black,0.7);
        label.Foreground = Ink; sub.Foreground = plain ? Ink : Palette.Solid(Ink.Color,SubInk);
        words.Opacity = lead.Opacity = look == PlayLook.Off ? 0.72 : 1;
        Main.MinWidth = look == PlayLook.Work ? least + 20 : least;
    }
    static Brush Rim(PlayLook look,bool bright) {
        var light = bright ? Colors.White : Pale;
        var ring = look == PlayLook.Held ? Color.FromArgb(89,242,201,76) : look == PlayLook.Again ? Color.FromArgb(115,255,138,61) : look == PlayLook.Live ? Color.FromArgb(89,111,194,174)
            : Color.FromArgb((byte)(bright ? 0 : 31),light.R,light.G,light.B);
        var brush = new LinearGradientBrush { StartPoint = new Point(0,0), EndPoint = new Point(0,1) };
        brush.GradientStops.Add(new GradientStop(Color.FromArgb((byte)(bright ? 115 : 64),light.R,light.G,light.B),0));
        brush.GradientStops.Add(new GradientStop(ring,0.12)); brush.GradientStops.Add(new GradientStop(ring,1));
        brush.Freeze();
        return brush;
    }
    FrameworkElement Lead(string icon) {
        if (icon != "live") return Icons.Draw(icon,24,Ink,icon == "play" ? Ink : null);
        var teal = Materials.Contrast ? Ink : Palette.Solid(Tokens.Color(Tokens.Text("color.dark.teal.value")));
        var box = new Grid();
        var ring = (FrameworkElement)Theme.Dot(Palette.Solid(teal.Color,0.25),18); ring.HorizontalAlignment = HorizontalAlignment.Center;
        var dot = (FrameworkElement)Theme.Dot(teal,10); dot.HorizontalAlignment = HorizontalAlignment.Center;
        Motion.Pulse(ring);
        box.Children.Add(ring); box.Children.Add(dot);
        return box;
    }
    FrameworkElement Square() { return new Border { Width = 12, Height = 12, CornerRadius = Theme.Round("check"), BorderBrush = Ink, BorderThickness = new Thickness(1.75) }; }
}

internal sealed partial class Shell {
    PlaySplit PlayButton(GameEntry g,bool large) {
        var split = new PlaySplit(pal,S("SplitStyle"),g.Title,T("playMore"),T("stopGame"),large);
        split.Show(FaceOf(g));
        split.Main.Click += delegate { var act = split.Face.Act; if (act != null) Guard(act); };
        split.More.Click += delegate { Guard(delegate { if (split.Face.Stops) AskStop(g,bench); else OpenMenu(split,true,PlayMenu(g)); }); };
        split.MouseRightButtonUp += (s,e) => { e.Handled = true; Guard(delegate { OpenMenu(split,true,PlayMenu(g)); }); };
        pageSays.Add(delegate { split.Show(FaceOf(g)); });
        tourTargets["play"] = split;
        return split;
    }
    FrameworkElement GameStatus(GameEntry g) {
        var row = new DockPanel { HorizontalAlignment = HorizontalAlignment.Left };
        var dot = (Border)Dot(P("Ok")); dot.Margin = new Thickness(0,6,10,0); dot.VerticalAlignment = VerticalAlignment.Top; DockPanel.SetDock(dot,Dock.Left); row.Children.Add(dot);
        var said = Words("",14,20,P(dark && !Materials.Contrast ? "OnArtSoft" : "Ink"),400,true); said.MaxHeight = 40; said.TextTrimming = TextTrimming.WordEllipsis;
        AutomationProperties.SetLiveSetting(said,AutomationLiveSetting.Polite);
        row.Children.Add(said);
        Action say = delegate {
            var face = FaceOf(g);
            dot.Background = P(face.Tone);
            if (said.Text == face.Status) return;
            said.Text = face.Status; said.ToolTip = face.Why ?? face.Status; AutomationProperties.SetName(row,face.Status);
        };
        say(); pageSays.Add(say);
        return row;
    }
}
}
