// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Effects;

namespace Coroq {
internal enum PlayLook { Flame, Work, Held, Live, Repair, Off }

internal sealed class PlayFace {
    internal string Label, Sub, Status, Why, Icon = "play", Tone = "Ok";
    internal PlayLook Look;
    internal double Fill = -1;
    internal bool Menu;
    internal Action Act, Now;
}

internal sealed class SplitPart : Button {
    internal Action<bool> Pressing;
    protected override void OnIsPressedChanged(DependencyPropertyChangedEventArgs e) {
        base.OnIsPressedChanged(e);
        if (Pressing != null) Pressing(IsPressed);
    }
}

internal sealed class PlaySplit : Grid {
    const double SubInk = 0.82, Glow = 0.55, GlowHover = 0.95, Dim = 0.55, GaugeHeight = 3, GaugeFrom = 8;
    const double Wide = 230, WideCompact = 194, Before = 19, Mark = 22, Between = 12, After = 14, Tight = 8, LabelSize = 17, SubSize = 12.5;
    static readonly Color Pale = Color.FromRgb(255,246,235);
    static readonly double Half = Tokens.Number("control.splitMore");
    internal readonly SplitPart Main = new SplitPart(), More = new SplitPart();
    internal readonly double Reserve;
    internal bool Beside;
    internal PlayFace Face { get; private set; }
    readonly Palette pal;
    readonly string title, more;
    readonly double least;
    readonly Plate halo = new Plate { Role = "play", IsHitTestVisible = false };
    readonly Border ground = new Border(), sheen = new Border(), mainWash = Wash(), side = new Border(), moreWash = Wash(), floor = new Border(), rim = new Border { BorderThickness = new Thickness(1), IsHitTestVisible = false };
    readonly Border seam = new Border { Width = 1, HorizontalAlignment = HorizontalAlignment.Left }, track = new Border(), made = new Border();
    readonly Grid gauge = new Grid { Height = GaugeHeight, VerticalAlignment = VerticalAlignment.Bottom }, end = new Grid(), paint = Halves(), parts = Halves();
    readonly Grid lead = new Grid { Width = Mark, Height = Mark, Margin = new Thickness(0,0,Between,0), VerticalAlignment = VerticalAlignment.Center };
    readonly TextBlock label, sub;
    readonly TranslateTransform shift = new TranslateTransform();
    readonly ScaleTransform level = new ScaleTransform(0,1);

    internal PlaySplit(Palette palette,Style part,string game,string moreWord,bool large,IEnumerable<string> labels,IEnumerable<string> subs) {
        pal = palette; title = game; more = moreWord; least = large ? Wide : WideCompact;
        Height = Tokens.Number(large ? "control.split" : "control.splitCompact");
        HorizontalAlignment = HorizontalAlignment.Left; SnapsToDevicePixels = true; RenderTransform = shift;
        halo.Effect = new BlurEffect { Radius = Tokens.Number("motion.haloBlur"), RenderingBias = RenderingBias.Performance };
        halo.Margin = new Thickness(6,10,6,-6); halo.Opacity = Glow;
        label = Line(LabelSize,20,FontWeights.SemiBold); sub = Line(SubSize,14,FontWeights.Medium); sub.Margin = new Thickness(0,3,0,0);
        double words = Math.Max(labels.Max(t => Length(label,t)),subs.Max(t => Length(sub,t)));
        Reserve = Math.Max(least,Math.Ceiling(Before + Mark + Between + words + Tight + Half));
        var both = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Children = { label, sub } };
        var row = new DockPanel(); DockPanel.SetDock(lead,Dock.Left); row.Children.Add(lead); row.Children.Add(both);
        Main.Style = More.Style = part;
        Main.Content = row; More.Content = end; More.HorizontalContentAlignment = HorizontalAlignment.Center;

        made.RenderTransform = level;
        gauge.Children.Add(track); gauge.Children.Add(made);
        paint.IsHitTestVisible = false;
        foreach (var under in new FrameworkElement[]{ ground, sheen, mainWash, side, moreWash, seam, floor, gauge }) paint.Children.Add(under);
        foreach (var whole in new FrameworkElement[]{ ground, sheen, floor, gauge }) SetColumnSpan(whole,2);
        foreach (var right in new[]{ side, moreWash, seam }) SetColumn(right,1);
        parts.Children.Add(Main); parts.Children.Add(More); SetColumn(More,1);
        rim.CornerRadius = Theme.Round("play");
        Children.Add(halo); Children.Add(Theme.ClipRound(paint,"play")); Children.Add(rim); Children.Add(parts);
        Follow(Main,mainWash); Follow(More,moreWash);
        SizeChanged += delegate { Level(false); };
    }
    static Border Wash() { return new Border { Background = Palette.Solid(Colors.White,0.14), Opacity = 0 }; }
    static TextBlock Line(double size,double line,FontWeight weight) {
        return new TextBlock { FontFamily = Theme.Text, FontWeight = weight, FontSize = size, LineHeight = line, LineStackingStrategy = LineStackingStrategy.BlockLineHeight, TextTrimming = TextTrimming.CharacterEllipsis };
    }
    static readonly Dictionary<string,double> lengths = new Dictionary<string,double>();
    static double Length(TextBlock like,string text) {
        string key = like.FontSize.ToString(CultureInfo.InvariantCulture) + "|" + like.FontWeight + "|" + text;
        double length;
        lock (lengths) if (!lengths.TryGetValue(key,out length)) lengths[key] = length = Measured(like,text);
        return length;
    }
    static double Measured(TextBlock like,string text) {
        return new FormattedText(text,CultureInfo.InvariantCulture,FlowDirection.LeftToRight,new Typeface(like.FontFamily,like.FontStyle,like.FontWeight,like.FontStretch),like.FontSize,Brushes.Black,1.0).WidthIncludingTrailingWhitespace;
    }
    static Grid Halves() {
        var grid = new Grid();
        grid.ColumnDefinitions.Add(new ColumnDefinition()); grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(Half) });
        return grid;
    }
    void Follow(SplitPart half,Border wash) {
        half.Pressing = down => Motion.To(shift,TranslateTransform.YProperty,down ? 1 : 0,(int)Tokens.Number(down ? "motion.press" : "motion.playRelease"));
        half.MouseEnter += delegate { Motion.To(wash,OpacityProperty,1,Motion.Ms("playHoverIn")); Motion.To(halo,OpacityProperty,GlowHover,Motion.Ms("haloIn")); };
        half.MouseLeave += delegate { Motion.To(wash,OpacityProperty,0,(int)Tokens.Number("motion.playHoverOut")); if (!IsMouseOver) Motion.To(halo,OpacityProperty,Glow,(int)Tokens.Number("motion.haloOut")); };
    }

    internal void Show(PlayFace face) {
        var was = Face;
        Face = face;
        bool turned = was == null || was.Look != face.Look;
        if (turned) Paint();
        if (turned || was.Icon != face.Icon) { lead.Children.Clear(); lead.Children.Add(Lead(face.Icon)); }
        if (turned) { end.Children.Clear(); end.Children.Add(Icons.Draw("chevron-down",18,Ink)); }
        if (was == null || was.Menu != face.Menu) {
            foreach (var right in new UIElement[]{ side, moreWash, seam, More }) right.Visibility = face.Menu ? Visibility.Visible : Visibility.Collapsed;
            foreach (var grid in new[]{ paint, parts }) grid.ColumnDefinitions[1].Width = new GridLength(face.Menu ? Half : 0);
            Main.MinWidth = least - (face.Menu ? Half : 0);
        }
        Main.Padding = new Thickness(Before,0,!face.Menu ? Before : face.Now != null ? Tight : After,0);
        label.Text = face.Label; sub.Text = face.Sub;
        Main.IsEnabled = face.Act != null; mainWash.Visibility = face.Act == null ? Visibility.Collapsed : Visibility.Visible;
        Main.ToolTip = face.Why; More.ToolTip = more;
        Say(Main,face.Label + " " + title,face.Why == null || face.Why == face.Sub ? face.Sub : face.Sub + ", " + face.Why);
        Say(More,more,title);
        Level(was != null && was.Fill >= 0);
    }
    static void Say(DependencyObject part,string name,string help) {
        if (AutomationProperties.GetName(part) != name) AutomationProperties.SetName(part,name);
        if (AutomationProperties.GetHelpText(part) != help) AutomationProperties.SetHelpText(part,help);
    }
    void Level(bool slide) {
        bool on = Face != null && Face.Fill >= 0;
        gauge.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
        if (!on || ActualWidth <= 0) return;
        double to = Face.Fill <= 0 ? 0 : Math.Min(1,(GaugeFrom + (ActualWidth - GaugeFrom) * Face.Fill) / ActualWidth);
        Motion.To(level,ScaleTransform.ScaleXProperty,to,slide ? 600 : 0);
    }

    bool Bright { get { return Face.Look == PlayLook.Flame || Face.Look == PlayLook.Repair; } }
    SolidColorBrush Ink { get { return pal.Brush(Bright ? "AccentInk" : Materials.Contrast ? "Ink" : "OnArt"); } }
    void Paint() {
        var look = Face.Look;
        bool plain = Materials.Contrast, bright = Bright, flame = look == PlayLook.Flame, live = look == PlayLook.Live;
        ground.Background = plain ? pal.Brush(bright ? "Accent" : "Window") : pal.Gradient(flame ? "split" : look == PlayLook.Repair ? "repair" : live ? "playing" : "preparing");
        side.Background = plain || live || look == PlayLook.Repair ? null : pal.Gradient(flame ? "splitMore" : "splitQuiet");
        sheen.Background = plain || !bright ? null : pal.Gradient("shine");
        floor.Background = plain ? null : pal.Gradient("splitFloor");
        seam.Background = plain ? Ink : bright ? Palette.Solid(Color.FromRgb(120,50,0),0.35) : Palette.Solid(Pale,0.14);
        track.Background = plain ? pal.Brush("Track") : Palette.Solid(Pale,0.16);
        made.Background = plain ? pal.Brush("Accent") : Filled();
        gauge.Opacity = look == PlayLook.Held ? Dim : 1;
        rim.BorderBrush = plain ? Ink : Rim(live,bright);
        halo.Visibility = plain || look == PlayLook.Off ? Visibility.Collapsed : Visibility.Visible;
        halo.Fill = bright ? pal.Gradient(flame ? "split" : "repair") : Palette.Solid(Colors.Black,0.7);
        label.Foreground = Ink; sub.Foreground = plain ? Ink : Palette.Solid(Ink.Color,SubInk);
        ((UIElement)label.Parent).Opacity = lead.Opacity = look == PlayLook.Off ? 0.72 : 1;
    }
    static Color Night(string name) { return Tokens.Color(Tokens.Text("color.dark." + name + ".value")); }
    static Brush Filled() {
        var bar = new LinearGradientBrush(Night("copper"),Night("accentLine"),new Point(0,0),new Point(1,0));
        bar.Freeze();
        return bar;
    }
    static Brush Rim(bool live,bool bright) {
        var light = bright ? Colors.White : Pale;
        var ring = live ? Color.FromArgb(89,111,194,174) : Color.FromArgb((byte)(bright ? 0 : 31),light.R,light.G,light.B);
        var brush = new LinearGradientBrush { StartPoint = new Point(0,0), EndPoint = new Point(0,1) };
        brush.GradientStops.Add(new GradientStop(Color.FromArgb((byte)(bright ? 115 : 64),light.R,light.G,light.B),0));
        brush.GradientStops.Add(new GradientStop(ring,0.12)); brush.GradientStops.Add(new GradientStop(ring,1));
        brush.Freeze();
        return brush;
    }
    FrameworkElement Lead(string icon) {
        if (icon != "live") return Icons.Draw(icon,Mark,Ink,icon == "play" ? Ink : null);
        var teal = Materials.Contrast ? Ink : Palette.Solid(Night("teal"));
        var box = new Grid();
        var ring = (FrameworkElement)Theme.Dot(Palette.Solid(teal.Color,0.25),18); ring.HorizontalAlignment = HorizontalAlignment.Center;
        var dot = (FrameworkElement)Theme.Dot(teal,10); dot.HorizontalAlignment = HorizontalAlignment.Center;
        Motion.Pulse(ring);
        box.Children.Add(ring); box.Children.Add(dot);
        return box;
    }
}

internal sealed class HeadRow : Panel {
    const double Gap = 24, Near = 10, Between = 10, Above = 7, OneLine = 0.8, Smallest = 28;
    readonly TextBlock name;
    readonly FrameworkElement line, now;
    readonly PlaySplit main;
    readonly FormattedText shape;
    readonly double wide, longest, tall;
    double scale = 1;
    int rows = 1;
    bool offered, beside = true;
    internal HeadRow(TextBlock title,FrameworkElement status,FrameworkElement playNow,PlaySplit play) {
        name = title; line = status; now = playNow; main = play;
        name.TextWrapping = TextWrapping.Wrap; name.TextTrimming = TextTrimming.WordEllipsis; name.VerticalAlignment = VerticalAlignment.Top;
        shape = new FormattedText(name.Text,CultureInfo.InvariantCulture,FlowDirection.LeftToRight,new Typeface(name.FontFamily,name.FontStyle,name.FontWeight,name.FontStretch),name.FontSize,Brushes.Black,1.0);
        wide = Math.Ceiling(shape.WidthIncludingTrailingWhitespace) + 1; longest = Math.Ceiling(shape.MinWidth) + 1; tall = shape.Height;
        foreach (var part in new[]{ name, line, now, main }) if (part != null) Children.Add(part);
    }
    internal void Offer(bool on) { offered = on; Show(); InvalidateMeasure(); }
    void Show() {
        main.Beside = offered && beside;
        now.Visibility = main.Beside ? Visibility.Visible : Visibility.Hidden;
    }
    bool Fit(double room) {
        rows = 1; scale = 1;
        if (wide <= room) return true;
        scale = room / wide;
        if (scale >= OneLine) return true;
        if (line == null) { scale = OneLine; return false; }
        rows = 2;
        for (double size = name.FontSize; size >= Smallest; size--) {
            scale = size / name.FontSize;
            shape.MaxTextWidth = Math.Max(1,room / scale - 1);
            if (longest * scale <= room && Math.Round(shape.Height / tall) <= rows) return true;
        }
        return false;
    }
    protected override Size MeasureOverride(Size available) {
        now.Measure(new Size(Double.PositiveInfinity,Double.PositiveInfinity));
        double other = now.DesiredSize.Width + Between, width = Double.IsInfinity(available.Width) ? wide + Gap + other + main.Reserve : available.Width, room = Math.Max(1,width - Gap - main.Reserve);
        beside = room > other && Fit(room - other);
        if (beside) room -= other; else Fit(room);
        Show();
        name.Measure(new Size(room / scale,rows * name.LineHeight));
        double acts = main.Beside ? other : 0;
        main.Measure(new Size(Math.Max(main.Reserve,width - name.DesiredSize.Width * scale - Near - acts),Double.PositiveInfinity));
        acts += main.DesiredSize.Width;
        double high = name.DesiredSize.Height * scale;
        if (line != null) { line.Measure(new Size(Math.Max(0,width - Gap - acts),Double.PositiveInfinity)); high += Above + line.DesiredSize.Height; }
        return new Size(width,Math.Max(high,main.DesiredSize.Height));
    }
    protected override Size ArrangeOverride(Size final) {
        double head = name.DesiredSize.Height * scale, foot = line == null ? 0 : line.DesiredSize.Height;
        var play = main.DesiredSize; var other = now.DesiredSize;
        double top = line == null ? (final.Height - play.Height) / 2 : final.Height - play.Height, left = final.Width - play.Width;
        name.RenderTransform = scale == 1 ? Transform.Identity : new ScaleTransform(scale,scale);
        name.Arrange(new Rect(0,line == null ? (final.Height - head) / 2 : final.Height - foot - Above - head,name.DesiredSize.Width,name.DesiredSize.Height));
        main.Arrange(new Rect(left,top,play.Width,play.Height));
        now.Arrange(new Rect(Math.Max(0,left - Between - other.Width),top,other.Width,play.Height));
        if (line != null) line.Arrange(new Rect(0,final.Height - foot,line.DesiredSize.Width,foot));
        return final;
    }
}

internal sealed partial class Shell {
    HeadRow PlayHead(GameEntry g,TextBlock title,FrameworkElement line,bool large) {
        var split = PlayButton(g,large);
        bool paper = !pal.Dark && title.Foreground == P("Ink");
        var words = new StackPanel();
        words.Children.Add(Words(T("playNow"),15,20,P(paper ? "Ink" : "OnArt"),600));
        var note = Words(NowNote,12.5,14,P(paper ? "Muted" : "OnArtSoft"),500); note.Margin = new Thickness(0,3,0,0); words.Children.Add(note);
        var now = new Button { Style = S(paper ? "GlassPaper" : "GlassStyle"), Content = words, MinHeight = split.Height, Padding = new Thickness(18,0,18,0) };
        AutomationProperties.SetName(now,T("playNow") + " " + g.Title); AutomationProperties.SetHelpText(now,NowNote);
        now.Click += delegate { var act = split.Face.Now; if (act != null) Guard(act); };
        var row = new HeadRow(title,line,now,split);
        bool? offered = null;
        Action say = delegate { bool on = split.Face.Now != null; if (offered == on) return; offered = on; row.Offer(on); };
        say(); pageSays.Add(say);
        return row;
    }
    PlaySplit PlayButton(GameEntry g,bool large) {
        string most = Percent(99), time = T("aboutTime",T("shaderMinute",59)), soon = T("shaderUnderMinute");
        var split = new PlaySplit(pal,S("SplitStyle"),g.Title,T("playMore"),large,new[]{ T("playPreparing",most), T("resume"), T("shadersRetry") },
            new[]{ T("playStartsReady"), T("playStartsIn",time), T("playStartsIn",soon), Cap(T("shadersLeft",time)), Cap(T("shadersLeft",soon)), T("warmIdle",T("shaderMinute",59)), T("shadersPausedAt",most), T("shadersStoppedAt",most) });
        Action say = delegate { var face = FaceOf(g); face.Menu = PlayMenu(g,face.Now != null).Any(m => m != MenuEntry.Rule && m.Off == null); split.Show(face); };
        say(); pageSays.Add(say);
        split.Main.Click += delegate { var act = split.Face.Act; if (act != null) Guard(act); };
        Action open = delegate { if (split.Face.Menu) OpenMenu(split,true,PlayMenu(g,split.Beside)); };
        split.More.Click += delegate { Guard(open); };
        split.MouseRightButtonUp += (s,e) => { e.Handled = true; Guard(open); };
        tourTargets["play"] = split;
        return split;
    }
    FrameworkElement GameStatus(GameEntry g) {
        var row = new DockPanel { HorizontalAlignment = HorizontalAlignment.Left, MinHeight = 20 };
        var dot = (Border)Dot(P("Ok")); dot.VerticalAlignment = VerticalAlignment.Top; dot.Margin = new Thickness(0,(21 - dot.Height) / 2,10,0); DockPanel.SetDock(dot,Dock.Left); row.Children.Add(dot);
        var said = Words("",14,20,P(dark && !Materials.Contrast ? "OnArtSoft" : "Ink"),400,true); said.TextTrimming = TextTrimming.CharacterEllipsis; said.MaxHeight = 40;
        AutomationProperties.SetLiveSetting(said,AutomationLiveSetting.Polite);
        row.Children.Add(said);
        string why = null;
        Action tip = delegate { said.ToolTip = why ?? (Kit.Cut(said) ? said.Text : null); };
        said.SizeChanged += delegate { tip(); };
        Action say = delegate {
            var face = FaceOf(g);
            row.Visibility = face.Status == null ? Visibility.Hidden : Visibility.Visible;
            dot.Background = P(face.Tone);
            if (said.Text == (face.Status ?? "")) return;
            said.Text = face.Status ?? ""; why = face.Why == face.Sub ? null : face.Why; tip(); AutomationProperties.SetName(row,said.Text);
        };
        say(); pageSays.Add(say);
        return row;
    }
}
}
