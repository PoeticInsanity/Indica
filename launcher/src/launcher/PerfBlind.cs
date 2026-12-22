// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace Coroq {
internal sealed class BlindTry {
    internal BenchRecord A, B;
    internal BenchRoute Route;
    internal List<BenchCaptures.Pair> Places;
    internal Random Random;
    internal int At;
    internal BlindChoice.Round Round;
    internal BlindChoice.Vote? Vote;
    internal readonly Image[] Pictures = new Image[2];
    internal readonly Plate[] Frames = new Plate[2];
    internal Button Left, None, Right, Another;
    internal TextBlock Title;
    internal bool Last { get { return At >= Places.Count - 1; } }
    internal void Next(int at) { At = at; Vote = null; Round = BlindChoice.Draw(A,B,Places[at],Random); }
}

internal sealed partial class Shell {
    static readonly Random BlindDraws = new Random();
    BlindTry blindTry;

    internal static BlindChoice.Vote? BlindKey(Key key,ModifierKeys modifiers) {
        if (modifiers != ModifierKeys.None) return null;
        switch (key) {
            case Key.Left: return BlindChoice.Vote.Left;
            case Key.Right: return BlindChoice.Vote.Right;
            case Key.Down: return BlindChoice.Vote.None;
            default: return null;
        }
    }
    BlindTry BlindOf(string left,string right) {
        if (blindTry != null && SameFolder(blindTry.A.Folder,left) && SameFolder(blindTry.B.Folder,right)) return blindTry;
        BenchRecord a = RunAt(left), b = RunAt(right);
        if (a == null || b == null) return null;
        var t = new BlindTry { A = a, B = b, Random = demo ? new Random(11) : BlindDraws, Route = demo ? DemoRoute : Benchmark.Route(b.Route) ?? Benchmark.RouteOf(b.Folder),
            Places = BlindChoice.Places(a,BenchCaptures.Read(a.Folder),b,BenchCaptures.Read(b.Folder)) };
        if (t.Places.Count == 0) return null;
        if (!demo) t.Places = t.Places.OrderBy(p => t.Random.Next()).ToList();
        t.Next(0);
        return blindTry = t;
    }

    FrameworkElement BlindPage(string left,string right) {
        var t = BlindOf(left,right);
        if (t == null) { var none = new StackPanel(); none.Children.Add(ViewHead(T("blindTitle"),PerfBack)); none.Children.Add(Nothing(T("benchShotNone"))); return TabView(null,none); }
        var page = new Grid { Margin = new Thickness(ContentColumn.Side,TabTop,ContentColumn.Side,20), Focusable = true, FocusVisualStyle = null };
        foreach (var height in new[]{ GridLength.Auto, new GridLength(1,GridUnitType.Star), GridLength.Auto }) page.RowDefinitions.Add(new RowDefinition { Height = height });
        var chosen = t.Vote.HasValue ? t.Round.Chosen(t.Vote.Value) : null;
        string title = !t.Vote.HasValue ? T("blindAsk") : chosen == null ? T("blindNone") : T("blindChose",chosen == t.A ? "A" : "B");
        var count = Words(T("perfPlace",t.At + 1,t.Places.Count),13.5,20,P("Muted")); count.VerticalAlignment = VerticalAlignment.Center; count.Margin = new Thickness(16,0,0,0);
        var head = (DockPanel)ViewHead(title,PerfBack,count); head.Margin = new Thickness(0,0,0,14);
        t.Title = head.Children.OfType<TextBlock>().Last();
        page.Children.Add(head);

        var pair = new Grid { MinHeight = 120 };
        for (int i = 0; i < 2; i++) {
            pair.ColumnDefinitions.Add(new ColumnDefinition());
            var run = i == 0 ? t.Round.LeftRun : t.Round.RightRun;
            var picture = t.Pictures[i] = new Image { Stretch = Stretch.Uniform };
            RenderOptions.SetBitmapScalingMode(picture,BitmapScalingMode.HighQuality);
            string side = T(i == 0 ? "blindLeftPicture" : "blindRightPicture");
            AutomationProperties.SetName(picture,t.Vote.HasValue ? T("blindPictureSaid",side,BlindName(t,run),BlindFigures(run)) : side);
            t.Frames[i] = new Plate { Role = "shot", Fill = P("Field"), ClipContent = true, Child = picture };
            var ring = new Plate { Role = "shot", Stroke = run == chosen ? P("Teal") : Brushes.Transparent, StrokeThickness = 2, IsHitTestVisible = false };
            var both = new Grid(); both.Children.Add(t.Frames[i]); both.Children.Add(ring);
            var place = new Screen16 { Child = both, Margin = new Thickness(i * 8,0,8 - i * 8,0), Cursor = Cursors.Cross, VerticalAlignment = VerticalAlignment.Center };
            BlindLens(t,place);
            Grid.SetColumn(place,i); pair.Children.Add(place);
        }
        Grid.SetRow(pair,1); page.Children.Add(pair);
        string one = t.Round.LeftShot.FilePath, two = t.Round.RightShot.FilePath;
        ShowPair(t.Pictures[0],one,t.Pictures[1],two);

        var foot = new Grid { MinHeight = 112, Margin = new Thickness(0,12,0,0) };
        foot.Children.Add(t.Vote.HasValue ? BlindReveal(t,chosen) : BlindVotesRow(t));
        Grid.SetRow(foot,2); page.Children.Add(foot);
        page.PreviewKeyDown += (s,e) => {
            var vote = BlindKey(e.Key,Keyboard.Modifiers);
            if (!vote.HasValue || t.Vote.HasValue) return;
            e.Handled = true;
            Guard(delegate { BlindVote(t,vote.Value); });
        };
        FocusLater(t.Vote.HasValue && t.Another != null ? (UIElement)t.Another : page);
        return page;
    }
    FrameworkElement BlindVotesRow(BlindTry t) {
        var stack = new StackPanel { VerticalAlignment = VerticalAlignment.Top };
        t.Another = null;
        t.Left = VoteButton(T("blindLeft"),"←",delegate { BlindVote(t,BlindChoice.Vote.Left); });
        t.None = VoteButton(T("blindNone"),"↓",delegate { BlindVote(t,BlindChoice.Vote.None); });
        t.Right = VoteButton(T("blindRight"),"→",delegate { BlindVote(t,BlindChoice.Vote.Right); });
        stack.Children.Add(new Flow(new[]{ t.Left, t.None, t.Right }) { Middle = true });
        var hint = Words(T("perfLens"),13,20,P("Faint"),400,true); hint.TextAlignment = TextAlignment.Center; hint.Margin = new Thickness(0,12,0,0); stack.Children.Add(hint);
        return stack;
    }
    Button VoteButton(string caption,string key,Action act) {
        var button = Btn(caption,act,"Button");
        var row = new StackPanel { Orientation = Orientation.Horizontal };
        var words = new TextBlock { Text = caption, VerticalAlignment = VerticalAlignment.Center }; Kit.SetCenterText(words,true);
        var cap = KeyCap(key); cap.Margin = new Thickness(10,0,0,0);
        row.Children.Add(words); row.Children.Add(cap);
        button.Content = row;
        return button;
    }
    FrameworkElement BlindReveal(BlindTry t,BenchRecord chosen) {
        var stack = new StackPanel();
        var names = new Grid();
        for (int i = 0; i < 2; i++) {
            names.ColumnDefinitions.Add(new ColumnDefinition());
            var run = i == 0 ? t.Round.LeftRun : t.Round.RightRun;
            var side = new StackPanel { Margin = new Thickness(i * 8 + 2,0,8 - i * 8,0) };
            var line = new DockPanel();
            if (run == chosen) {
                var mine = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(12,0,0,0) };
                var mark = Icons.Draw("check",14,P("Teal")); mark.Margin = new Thickness(0,0,6,0); mark.VerticalAlignment = VerticalAlignment.Center;
                mine.Children.Add(mark); mine.Children.Add(Words(T("blindChosen"),13,20,P("Teal"),500));
                DockPanel.SetDock(mine,Dock.Right); line.Children.Add(mine);
            }
            var name = Words((run == t.A ? "A   " : "B   ") + BlindName(t,run),14,20,P("Ink"),600); name.ToolTip = BlindName(t,run); line.Children.Add(name);
            side.Children.Add(line);
            side.Children.Add(Words(BlindFigures(run),13,20,P("Muted")));
            Grid.SetColumn(side,i); names.Children.Add(side);
        }
        stack.Children.Add(names);
        t.Another = t.Last ? null : Btn(T("blindAnother"),delegate { t.Next(t.At + 1); PerfDraw(); },"Button",Icons.Of("arrow-right"));
        var tally = Words(TallyWords(t.A,t.B) ?? "",13.5,20,P("Muted"),400,true); tally.VerticalAlignment = VerticalAlignment.Center;
        var still = Words(T("blindStill"),13,20,P("Faint"),400,true);
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        if (tally.Text.Length > 0) words.Children.Add(tally);
        words.Children.Add(still);
        stack.Children.Add(new SideRow(words,t.Another) { Margin = new Thickness(2,14,0,0) });
        AutomationProperties.SetName(t.Title,String.Join(Period,new[]{ t.Title.Text, AutomationProperties.GetName(t.Pictures[0]), AutomationProperties.GetName(t.Pictures[1]), still.Text }));
        AutomationProperties.SetLiveSetting(t.Title,AutomationLiveSetting.Assertive);
        return stack;
    }
    void BlindVote(BlindTry t,BlindChoice.Vote vote) {
        if (t.Vote.HasValue) return;
        t.Vote = vote;
        if (!demo) try { BlindVotes.Keep(t.Round,vote,DateTime.UtcNow); }
            catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; Toast(T("perfVoteNotKept"),locale.Error(e),"error"); }
        PerfDraw();
    }
    string BlindName(BlindTry t,BenchRecord run) {
        string words = SetupWords(run,Varied(new[]{ t.A, t.B }));
        if (words == SetupWords(run == t.A ? t.B : t.A,Varied(new[]{ t.A, t.B }))) words += (words.Length > 0 ? Comma : "") + (t.A.Version != t.B.Version ? run.Version : When(run.At));
        return words;
    }
    string BlindFigures(BenchRecord run) { return T("blindFigures",Rate(run.Fps),Rate(run.Low1)); }

    void ShowPair(Image left,string leftPath,Image right,string rightPath) {
        Func<BitmapSource[]> decode = () => new[]{ BenchCaptures.Picture(leftPath,BenchCaptures.MostWidth), BenchCaptures.Picture(rightPath,BenchCaptures.MostWidth) };
        Action<BitmapSource[]> show = both => { left.Source = both[0]; right.Source = both[1]; };
        if (demo) { show(decode()); return; }
        if (System.Threading.SynchronizationContext.Current == null) return;
        var ui = System.Threading.Tasks.TaskScheduler.FromCurrentSynchronizationContext();
        System.Threading.Tasks.Task.Run(decode).ContinueWith(d => { if (d.Status == System.Threading.Tasks.TaskStatus.RanToCompletion) show(d.Result); },ui);
    }
    void BlindLens(BlindTry t,FrameworkElement place) {
        Action<MouseEventArgs> look = e => {
            var at = e.GetPosition(place);
            foreach (var picture in t.Pictures) {
                var source = picture.Source as BitmapSource;
                if (source == null || picture.ActualWidth <= 0) continue;
                double k = Math.Max(2,source.PixelWidth / (picture.ActualWidth * VisualTreeHelper.GetDpi(picture).DpiScaleX));
                picture.RenderTransformOrigin = new Point(Math.Max(0,Math.Min(1,at.X / place.ActualWidth)),Math.Max(0,Math.Min(1,at.Y / place.ActualHeight)));
                picture.RenderTransform = new ScaleTransform(k,k);
            }
        };
        Action rest = delegate { foreach (var picture in t.Pictures) picture.RenderTransform = Transform.Identity; };
        place.MouseLeftButtonDown += (s,e) => { if (place.CaptureMouse()) look(e); };
        place.MouseMove += (s,e) => { if (place.IsMouseCaptured) look(e); };
        place.MouseLeftButtonUp += delegate { place.ReleaseMouseCapture(); };
        place.LostMouseCapture += delegate { rest(); };
    }
}
}
