// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace Coroq {
internal sealed class Tiles : Panel {
    internal double Gap = 12, Least = 180;
    int Count(double width) { return Double.IsInfinity(width) ? Math.Max(1,InternalChildren.Count) : Math.Max(1,(int)Math.Floor((width + Gap) / (Least + Gap))); }
    protected override Size MeasureOverride(Size available) {
        int n = Count(available.Width);
        double width = Double.IsInfinity(available.Width) ? Least : Math.Max(0,(available.Width - Gap * (n - 1)) / n), high = 0, line = 0;
        for (int i = 0; i < InternalChildren.Count; i++) {
            InternalChildren[i].Measure(new Size(width,Double.PositiveInfinity));
            line = Math.Max(line,InternalChildren[i].DesiredSize.Height);
            if (i % n == n - 1 || i == InternalChildren.Count - 1) { high += (high > 0 ? Gap : 0) + line; line = 0; }
        }
        return new Size(Double.IsInfinity(available.Width) ? n * width + Gap * (n - 1) : available.Width,high);
    }
    protected override Size ArrangeOverride(Size final) {
        int n = Count(final.Width);
        double width = Math.Max(0,(final.Width - Gap * (n - 1)) / n), top = 0;
        for (int first = 0; first < InternalChildren.Count; first += n) {
            int last = Math.Min(first + n,InternalChildren.Count);
            double line = 0;
            for (int i = first; i < last; i++) line = Math.Max(line,InternalChildren[i].DesiredSize.Height);
            for (int i = first; i < last; i++) InternalChildren[i].Arrange(new Rect((i - first) * (width + Gap),top,width,line));
            top += line + Gap;
        }
        return final;
    }
}

internal sealed class Screen16 : Decorator {
    protected override Size MeasureOverride(Size available) {
        double width = Double.IsInfinity(available.Width) ? 320 : available.Width;
        if (!Double.IsInfinity(available.Height)) width = Math.Min(width,available.Height * 16 / 9);
        var size = new Size(width,width * 9 / 16);
        if (Child != null) Child.Measure(size);
        return size;
    }
    protected override Size ArrangeOverride(Size final) {
        double width = Math.Min(final.Width,final.Height * 16 / 9), high = width * 9 / 16;
        if (Child != null) Child.Arrange(new Rect((final.Width - width) / 2,(final.Height - high) / 2,width,high));
        return final;
    }
}

internal sealed partial class Shell {
    const int ShotsAtFirst = 4;
    bool perfShotsAll;

    string ShotHour(int hour) { return Locale.Clock(new DateTime(2000,1,1,hour,0,0)); }
    string ShotPlace(BenchRoute route,int zone,int point) { return ZoneName(route,zone) + Comma + Uncap(T("benchShotAt_" + point.ToString(CultureInfo.InvariantCulture))); }

    void ShowPicture(Image image,Func<BitmapSource> decode) {
        if (demo) { image.Source = decode(); return; }
        if (SynchronizationContext.Current == null) return;
        var ui = TaskScheduler.FromCurrentSynchronizationContext();
        Task.Run(decode).ContinueWith(t => { if (t.Status == TaskStatus.RanToCompletion && t.Result != null) image.Source = t.Result; },ui);
    }
    FrameworkElement ShotFrame(BenchCaptures.Shot shot,string name,string letter,int pixels) {
        var scene = new Grid();
        if (shot == null) {
            var none = Words(T("benchShotNone"),13,18,P("Faint"),400,true); none.TextAlignment = TextAlignment.Center;
            none.HorizontalAlignment = HorizontalAlignment.Center; none.VerticalAlignment = VerticalAlignment.Center; none.Margin = new Thickness(12);
            scene.Children.Add(none);
        } else {
            var image = new Image { Stretch = Stretch.Uniform };
            AutomationProperties.SetName(image,name);
            RenderOptions.SetBitmapScalingMode(image,BitmapScalingMode.HighQuality);
            string path = shot.FilePath;
            ShowPicture(image,() => BenchCaptures.Picture(path,pixels));
            scene.Children.Add(image);
        }
        if (letter != null) scene.Children.Add(LetterTag(letter));
        return new Screen16 { Child = new Plate { Role = "shot", Fill = P("Field"), ClipContent = true, Child = scene } };
    }
    FrameworkElement LetterTag(string letter) {
        var words = Words(letter,12.5,16,P("OnArt"),600); words.HorizontalAlignment = HorizontalAlignment.Center; words.VerticalAlignment = VerticalAlignment.Center;
        var c = pal["Scrim"];
        return new Border { CornerRadius = Theme.Round("tag"), Background = Palette.Solid(Color.FromArgb(180,c.R,c.G,c.B)), Padding = new Thickness(8,3,8,3), Margin = new Thickness(8), MinWidth = 24,
            HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Top, Child = words, IsHitTestVisible = false };
    }
    Button ShotTile(BenchCaptures.Shot shot,string name,string letter,string caption,Action open) {
        var stack = new StackPanel();
        stack.Children.Add(ShotFrame(shot,name,letter,shot == null ? 0 : 640));
        if (caption != null) { var under = Words(caption,13,18,P("Muted")); under.Margin = new Thickness(2,6,0,0); under.ToolTip = caption; stack.Children.Add(under); }
        var tile = new Button { Style = S("Tile"), Content = stack, IsEnabled = shot != null };
        AutomationProperties.SetName(tile,name);
        tile.Click += delegate { Guard(open); };
        return tile;
    }

    void RunShots(StackPanel body,BenchRecord r,BenchRoute route) {
        var shots = BenchCaptures.Read(r.Folder);
        if (shots.Count == 0) return;
        GroupTitle(body,T("benchShots"));
        var tiles = new Tiles { Margin = new Thickness(0,4,0,24) };
        foreach (var shot in shots) {
            var one = shot;
            string name = ShotPlace(route,shot.Zone,shot.Point) + Comma + ShotHour(shot.Hour);
            tiles.Children.Add(ShotTile(shot,name,null,ZoneName(route,shot.Zone) + Comma + ShotHour(shot.Hour),delegate { OpenShots(name,new[]{ one },null); }));
        }
        body.Children.Add(tiles);
    }
    void OpenShots(string title,BenchCaptures.Shot[] sides,string[] names) {
        double wide = overlay.ActualWidth > 0 ? overlay.ActualWidth : view.Width, tall = overlay.ActualHeight > 0 ? overlay.ActualHeight : view.Height;
        double most = (tall - DialogRoom - (names == null ? 172 : 210)) * 16 / 9;
        double one = Math.Max(240,Math.Min((Math.Min(1840,wide - 72) - 56 - (sides.Length - 1) * 16) / sides.Length,most));
        var sheet = OpenSheet(title,null,Math.Floor(one) * sides.Length + (sides.Length - 1) * 16 + 56);
        var row = new PaneRow { Margin = new Thickness(0,16,0,0), Least = 200 };
        for (int i = 0; i < sides.Length; i++) {
            var shot = sides[i];
            var stack = new StackPanel();
            stack.Children.Add(ShotFrame(shot,names == null ? title : names[i],names == null ? null : i == 0 ? "A" : "B",BenchCaptures.MostWidth));
            if (names != null) {
                var foot = new DockPanel { Margin = new Thickness(0,8,0,0), MinHeight = 28 };
                if (shot != null) {
                    string path = shot.FilePath;
                    var open = TextLink(T("benchShotOpen"),delegate { Open(path); }); open.VerticalAlignment = VerticalAlignment.Center; open.Margin = new Thickness(12,0,-8,0);
                    AutomationProperties.SetName(open,T("benchShotOpen") + Comma + names[i]);
                    DockPanel.SetDock(open,Dock.Right); foot.Children.Add(open);
                }
                var said = Words(names[i],13.5,18,P("Muted")); said.TextTrimming = TextTrimming.CharacterEllipsis; said.ToolTip = names[i]; said.VerticalAlignment = VerticalAlignment.Center; foot.Children.Add(said);
                stack.Children.Add(foot);
            }
            row.Children.Add(stack);
        }
        sheet.Body.Children.Add(row);
        string only = names == null ? sides[0].FilePath : null;
        sheet.Foot(only == null ? null : Btn(T("benchShotOpen"),delegate { Open(only); },"Ghost"),Btn(T("close"),delegate { sheet.Close(); },"Button"));
    }

    void ComparedShots(StackPanel body,BenchRecord a,BenchRecord b,BenchRoute route) {
        List<BenchCaptures.Shot> ofA = BenchCaptures.Read(a.Folder), ofB = BenchCaptures.Read(b.Folder);
        var pairs = BenchCaptures.Pairs(ofA,ofB);
        if (pairs.Count == 0) return;
        if (pairs.Any(p => p.A != null && p.B != null)) pairs = pairs.Where(p => p.A != null && p.B != null).ToList();
        GroupTitle(body,T("benchShots"));
        if (BlindChoice.Places(a,ofA,b,ofB).Count > 0) {
            var ask = Small(Btn(T("blindOpen"),delegate { PerfGo("blind",a.Folder,b.Folder); },"Button",Icons.Of("image")));
            var said = Words(TallyWords(a,b) ?? T("perfBlindWhat"),13.5,20,P("Muted"),400,true); said.VerticalAlignment = VerticalAlignment.Center;
            body.Children.Add(new SideRow(said,ask) { Margin = new Thickness(0,0,0,14) });
        }
        string[] names = { "A" + Comma + When(a.At) + Comma + SetupWords(a), "B" + Comma + When(b.At) + Comma + SetupWords(b) };
        var tiles = new Tiles { Least = 460, Gap = 20 };
        foreach (var pair in perfShotsAll ? pairs : pairs.Take(ShotsAtFirst)) {
            var p = pair;
            string place = ShotPlace(route,p.Zone,p.Point);
            var block = new StackPanel();
            var two = new PaneRow { Gap = 8, Least = 100 };
            foreach (var side in new[]{ new { Shot = p.A, Letter = "A" }, new { Shot = p.B, Letter = "B" } })
                two.Children.Add(ShotTile(side.Shot,side.Letter + Comma + place,side.Letter,null,delegate { OpenShots(place,new[]{ p.A, p.B },names); }));
            block.Children.Add(two);
            int hour = (p.A ?? p.B).Hour;
            var under = Words(place + Comma + ShotHour(hour),13,18,P("Muted")); under.Margin = new Thickness(2,6,0,0); block.Children.Add(under);
            tiles.Children.Add(block);
        }
        body.Children.Add(tiles);
        if (!perfShotsAll && pairs.Count > ShotsAtFirst) {
            var all = TextLink(T("perfAllShots",pairs.Count),delegate { perfShotsAll = true; PerfDraw(); }); all.Margin = new Thickness(-10,12,0,0);
            body.Children.Add(all);
        }
    }
}
}
