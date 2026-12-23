// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.Linq;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Threading;

namespace Coroq {
internal sealed class PaceTimes { internal double Built, First, Clear, End, Gap; internal string Read, Rest; }

internal sealed class Pace {
    sealed class Part { internal string Said; internal double Seen; internal Rect Box; }
    sealed class Frame { internal double At = -1; internal readonly Dictionary<FrameworkElement,Part> Parts = new Dictionary<FrameworkElement,Part>(); }
    const double Most = 3000, Hidden = 0.03, Close = 0.5;
    internal static double Least { get { return Spring.Length("soft") + 190; } }
    static readonly string[] Moving = {"Mark","Face","Knob"};

    static bool Painted(FrameworkElement e) {
        var plate = e as Plate;
        if (plate != null) return plate.Fill != null || plate.Stroke != null;
        var border = e as Border;
        var ground = border == null ? null : border.Background as SolidColorBrush;
        return border == null || border.Background != null && (ground == null || ground.Color.A > 0);
    }
    static void Look(DependencyObject node,FrameworkElement root,double seen,Frame frame) {
        var e = node as UIElement;
        if (e != null) {
            if (e.Visibility != Visibility.Visible) return;
            seen *= e.Opacity;
            var f = e as FrameworkElement;
            var text = e as TextBlock;
            string said = text != null ? text.Text : f != null && Array.IndexOf(Moving,f.Name) >= 0 && Painted(f) ? "#" + f.Name : "";
            if (said.Length > 0 && f.ActualWidth > 0 && f.ActualHeight > 0) {
                var box = f.TransformToAncestor(root).TransformBounds(new Rect(f.RenderSize));
                if (box.Right > 0 && box.Bottom > 0 && box.Left < root.ActualWidth && box.Top < root.ActualHeight) frame.Parts[f] = new Part { Said = said, Seen = seen, Box = box };
            }
        }
        for (int i = 0, n = VisualTreeHelper.GetChildrenCount(node); i < n; i++) Look(VisualTreeHelper.GetChild(node,i),root,seen,frame);
    }
    static Frame Look() {
        var frame = new Frame();
        foreach (var source in PresentationSource.CurrentSources.OfType<HwndSource>().ToList()) {
            var root = source.RootVisual as FrameworkElement;
            if (root == null || !root.IsVisible) continue;
            root.UpdateLayout();
            Look(root,root,1,frame);
        }
        return frame;
    }
    static bool Near(Rect a,Rect b,double far) { return Math.Abs(a.X - b.X) <= far && Math.Abs(a.Y - b.Y) <= far && Math.Abs(a.Right - b.Right) <= far && Math.Abs(a.Bottom - b.Bottom) <= far; }
    static bool Alike(Part a,Part b) { return Math.Abs(a.Seen - b.Seen) <= Hidden && Near(a.Box,b.Box,Close); }
    static bool Holds(ILookup<string,Part> all,Part part) { return all[part.Said].Any(p => Alike(p,part)); }
    static bool Same(Frame a,Frame b) {
        Part was;
        return a.Parts.Count == b.Parts.Count && a.Parts.All(p => b.Parts.TryGetValue(p.Key,out was) && Math.Abs(p.Value.Seen - was.Seen) < 0.002 && Near(p.Value.Box,was.Box,0.05));
    }
    static double From(List<Frame> frames,Func<Frame,string> late,out string last) {
        int at = frames.Count;
        last = null;
        while (at > 0 && (last = late(frames[at - 1])) == null) at--;
        return at == frames.Count ? Double.NaN : frames[at].At;
    }
    static string Said(Part part) { return part.Said.Length > 24 ? part.Said.Substring(0,24) + "..." : part.Said; }

    internal static PaceTimes Of(Action act) {
        var before = Look();
        var frames = new List<Frame>();
        var clock = new Stopwatch();
        double built = 0;
        EventHandler tick = delegate {
            if (!clock.IsRunning) return;
            if (frames.Count > 0 && frames[frames.Count - 1].At < 0) frames[frames.Count - 1].At = clock.Elapsed.TotalMilliseconds;
            var frame = Look();
            frames.Add(frame);
            Dispatcher.CurrentDispatcher.BeginInvoke(DispatcherPriority.Loaded,new Action(delegate { if (frame.At < 0) frame.At = clock.Elapsed.TotalMilliseconds; }));
        };
        var pump = new DispatcherFrame();
        var stop = new DispatcherTimer(DispatcherPriority.Background) { Interval = TimeSpan.FromMilliseconds(15) };
        stop.Tick += delegate {
            double at = clock.Elapsed.TotalMilliseconds;
            int n = frames.Count;
            if (at < Most && (at < Least || n < 10 || !Enumerable.Range(n - 8,8).All(i => Same(frames[i - 1],frames[i])))) return;
            stop.Stop(); pump.Continue = false;
        };
        CompositionTarget.Rendering += tick;
        try {
            Dispatcher.CurrentDispatcher.BeginInvoke(DispatcherPriority.Input,new Action(delegate { clock.Start(); act(); built = clock.Elapsed.TotalMilliseconds; }));
            stop.Start();
            Dispatcher.PushFrame(pump);
        } finally { CompositionTarget.Rendering -= tick; stop.Stop(); }
        frames.RemoveAll(f => f.At < 0);
        var last = frames[frames.Count - 1];
        var were = before.Parts.Values.Where(p => p.Seen > Hidden).ToLookup(p => p.Said);
        var fresh = last.Parts.Where(p => p.Value.Seen > 0.3 && !p.Value.Said.StartsWith("#",StringComparison.Ordinal) && !Holds(were,p.Value)).ToList();
        Func<Frame,bool> moved = f => {
            var now = f.Parts.Values.Where(p => p.Seen > Hidden).ToLookup(p => p.Said);
            return now.SelectMany(g => g).Any(p => !Holds(were,p)) || were.SelectMany(g => g).Any(p => !Holds(now,p));
        };
        var first = frames.FirstOrDefault(moved);
        Part part;
        Func<Frame,string> unread = f => {
            foreach (var p in fresh) {
                if (!f.Parts.TryGetValue(p.Key,out part)) return Said(p.Value) + " absent";
                if (part.Seen < 0.85 * p.Value.Seen) return Said(p.Value) + " faint";
                if (!Near(part.Box,p.Value.Box,4)) return Said(p.Value) + " moving";
            }
            return null;
        }, moves = f => {
            foreach (var p in last.Parts) if (!f.Parts.TryGetValue(p.Key,out part) || !Alike(part,p.Value)) return Said(p.Value);
            foreach (var p in f.Parts) if (p.Value.Seen > Hidden && !last.Parts.ContainsKey(p.Key)) return Said(p.Value) + " leaving";
            return null;
        };
        var times = new PaceTimes { Built = built, First = first == null ? Double.NaN : first.At, Gap = Enumerable.Range(1,frames.Count - 1).Select(i => frames[i].At - frames[i - 1].At).DefaultIfEmpty(0).Max() };
        times.Clear = From(frames,unread,out times.Read);
        times.End = From(frames,moves,out times.Rest);
        return times;
    }
}

internal sealed class PaceLoad {
    [DllImport("kernel32.dll")] static extern bool GetSystemTimes(out long idle,out long kernel,out long user);
    readonly long idle, whole;
    readonly TimeSpan own = Process.GetCurrentProcess().TotalProcessorTime;
    internal PaceLoad() { long kernel, user; GetSystemTimes(out idle,out kernel,out user); whole = kernel + user; }
    internal double Others {
        get {
            long now, kernel, user;
            GetSystemTimes(out now,out kernel,out user);
            double all = Math.Max(1,kernel + user - whole), mine = (Process.GetCurrentProcess().TotalProcessorTime - own).Ticks;
            return Math.Max(0,Math.Min(1,(all - (now - idle) - mine) / all));
        }
    }
}

internal sealed partial class Shell {
    const double PaceBusy = 0.6, PaceApart = 60, PaceSmall = 140, PaceLong = 200;
    static readonly double[] PaceGoal = {50,120,200,160}, PaceMost = {100,180,250,200};
    static readonly string[] SmallMoves = {"hoverIn","hoverOut","press","release","leave","arrive","shade","menu","list","arrow","knob","toastOut","bar","drop","cover","setup","liftIn","liftOut",
        "playHoverIn","playHoverOut","playRelease","haloIn","bubble"}, LongMoves = {"enter","tour","sheet","fold","toast","zoomIn","zoomOut","haloOut","spring.snap.ms","spring.soft.ms"}, NoWaits = {"wait","bubbleWait","tile","tileStep"};
    static readonly string[] SmallPaces = {"choice","list","menu","question close","toast out"};

    static double Middle(IEnumerable<double> all) { var sorted = all.OrderBy(v => v).ToList(); return sorted[sorted.Count / 2]; }
    static string PaceLine(string what,double built,double first,double clear,double end) {
        return String.Format(CultureInfo.InvariantCulture,"{0} built {1,4:0} first {2,4:0} clear {3,4:0} end {4,4:0}",what,built,first,clear,end);
    }
    static string PaceOver(string name,List<PaceTimes> all,double[] limits) {
        var over = new List<string>();
        Action<string,Func<PaceTimes,double>,double,Func<PaceTimes,string>> hold = (what,of,most,why) => {
            var best = all.Where(t => !Double.IsNaN(of(t))).OrderBy(of).FirstOrDefault();
            if (best != null && of(best) > most) over.Add(String.Format(CultureInfo.InvariantCulture,"{0} {1:0} ms, more than {2:0}{3}",what,of(best),most,why(best) == null ? "" : " (" + why(best) + ")"));
        };
        hold("the first image",t => t.First,limits[0],t => String.Format(CultureInfo.InvariantCulture,"built in {0:0}",t.Built));
        hold("readable",t => t.Clear,limits[1],t => t.Read);
        hold("at rest",t => t.End,limits[SmallPaces.Any(p => name.StartsWith(p,StringComparison.Ordinal)) ? 3 : 2],t => t.Rest);
        return over.Count == 0 ? null : name + ": " + String.Join(", ",over);
    }
    internal static void KitPaceChecks(string home) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("kitPace: " + what); };
        bool former = Environment.GetEnvironmentVariable("COROQ_LAUNCHER_PACE") == "0";
        if (!former) {
            foreach (string name in SmallMoves) need(Motion.Ms(name) <= PaceSmall,"motion." + name + " takes " + Motion.Ms(name) + " ms, more than " + PaceSmall);
            foreach (string name in LongMoves) need(Motion.Ms(name) <= PaceLong,"motion." + name + " takes " + Motion.Ms(name) + " ms, more than " + PaceLong);
            foreach (string name in NoWaits) need(Motion.Ms(name) == 0,"motion." + name + ": a movement waits " + Motion.Ms(name) + " ms for another");
        }
        var self = Process.GetCurrentProcess(); var rank = self.PriorityClass;
        self.PriorityClass = ProcessPriorityClass.AboveNormal;
        bool still = Motion.Still;
        Motion.Still = false;
        int tries;
        if (!Int32.TryParse(Environment.GetEnvironmentVariable("COROQ_PACE_TRIES"),out tries)) tries = 2;
        var names = new List<string>();
        var cold = new Dictionary<string,PaceTimes>();
        var warm = new Dictionary<string,List<PaceTimes>>();
        Action<string,Action> go = (name,act) => {
            var times = Pace.Of(act);
            if (!cold.ContainsKey(name)) { names.Add(name); cold[name] = times; warm[name] = new List<PaceTimes>(); }
            else warm[name].Add(times);
        };
        Action rest = delegate { Pump(TimeSpan.FromMilliseconds(Pace.Least)); };
        Func<double[],List<string>> over = limits => names.Select(n => PaceOver(n,warm[n].Count == 0 ? new List<PaceTimes>{ cold[n] } : warm[n],limits)).Where(o => o != null).ToList();
        var late = new List<string>(); var idle = new List<double>();
        var plain = new Border { Width = 8, Height = 8, Background = Brushes.Gray, IsHitTestVisible = false, HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Top };
        var load = new PaceLoad();
        var shell = KitWindow(home,"en");
        try {
            if (Motion.Calm) { Console.WriteLine("kitPace: Windows shows no animations here, only the durations are checked"); return; }
            var game = shell.prefs.library[0];
            for (int i = 0; i < 7; i++) shell.prefs.library.Add(new GameEntry { title = "Another game " + (i + 1), path = game.path + "." + i });
            shell.RefreshRail(); Settle(); rest();
            for (int turn = 0; turn <= tries || late.Count > 0 && turn <= tries + 3; turn++) {
                foreach (string entry in new[]{ "settings","help","news","library" }) go("page " + entry,() => { shell.navigation[entry].IsChecked = true; });
                shell.detailsTab = "overview"; shell.settingPage = MenuMap.Quick;
                go("page game",() => { shell.navigation[GameKey(game)].IsChecked = true; });
                foreach (string tab in new[]{ "settings","performance","saves","mods","overview" }) go("tab " + tab,() => { OptionIn(shell.detailsSwitch,Array.IndexOf(GameTabs,tab)).IsChecked = true; });
                shell.OpenTab(game,"performance"); rest();
                foreach (int at in new[]{ 1, 2, 0 }) go("view " + at,() => { OptionIn(shell.perfPick,at).IsChecked = true; });
                shell.OpenTab(game,"settings"); rest();
                foreach (int at in new[]{ 1, 2, 5, 0 }) go("group " + at,() => { ((RadioButton)shell.pane.Pages.Children[at]).IsChecked = true; });

                var fold = shell.pane.Parts.FirstOrDefault(p => p.Head != null && p.Frame.IsVisible);
                for (int at = 1; fold == null && at < shell.pane.Pages.Children.Count; at++) {
                    ((RadioButton)shell.pane.Pages.Children[at]).IsChecked = true; rest();
                    fold = shell.pane.Parts.FirstOrDefault(p => p.Head != null && p.Frame.IsVisible);
                }
                if (fold != null) {
                    fold.Head.BringIntoView(new Rect(0,-80,1,420)); Settle();
                    foreach (bool open in new[]{ true, false }) go(open ? "fold open" : "fold close",() => { fold.Head.IsChecked = open; fold.Head.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent)); });
                }
                ((RadioButton)shell.pane.Pages.Children[0]).IsChecked = true; rest();
                foreach (var kind in new[]{ RowKind.Switch, RowKind.Segment, RowKind.Step }) {
                    var row = shell.pane.Rows.Values.FirstOrDefault(r => r.Now.Kind == kind && r.Now.Free && r.Now.At >= 0 && r.Now.Labels.Length > 1 && r.View.Host.IsVisible);
                    if (row == null) continue;
                    int was = row.Now.At, to = Enumerable.Range(0,row.Now.Labels.Length).First(i => i != was && WhyNot(row.Now.Off,i) == null);
                    go("choice " + kind,() => { shell.ChooseDrawn(row,to); });
                    shell.ChooseDrawn(shell.pane.Rows[row.Id],was); rest();
                }
                var list = Below<ComboBox>(shell.stage).First(c => c.IsVisible && c.IsEnabled);
                go("list open",() => { list.IsDropDownOpen = true; });
                go("list close",() => { list.IsDropDownOpen = false; });

                Func<Button> opener = () => Below<Button>(shell.stage.Child).First(b => NameOf(b) == shell.T("menuGame"));
                Popover menu = null;
                go("menu open",() => { menu = shell.OpenMenu(opener(),true,new MenuEntry("folder-open","First",null),new MenuEntry("save","Second",null),new MenuEntry("hard-drive","Third",null)); });
                go("menu close",() => { menu.Close(); });
                go("question open",() => { shell.Ask("Title","Body","Go",delegate {}); });
                go("question close",() => { shell.CloseTop(); });
                Border toast = null;
                go("toast in",() => { toast = shell.Toast("Title","Body","info"); });
                go("toast out",() => { shell.Dismiss(toast); });

                shell.Go("settings"); rest();
                var tabs = (Panel)shell.settingsTabs;
                foreach (int at in new[]{ 1, 2, tabs.Children.Count - 1, 0 }) go("section " + at,() => { ((RadioButton)tabs.Children[at]).IsChecked = true; });

                shell.navigation["news"].IsChecked = true; Pump(TimeSpan.FromMilliseconds(40));
                go("page again",() => {
                    shell.UpdateLayout();
                    var on = Marks.Place(shell.navigation["news"],"Face",shell.root);
                    shell.navigation["help"].IsChecked = true; shell.UpdateLayout();
                    var now = Marks.Place(shell.navigation["help"],"Face",shell.root);
                    need(Near(now,on),"a second click during a move goes on from the place in progress (" + on + ", " + now + ")");
                });
                shell.Go("library"); rest();
                shell.root.Children.Add(plain);
                for (int i = 0; i < 3; i++) idle.Add(Pace.Of(delegate { plain.BeginAnimation(OpacityProperty,new DoubleAnimation(1,0.2,TimeSpan.FromMilliseconds(PaceSmall))); }).Gap);
                shell.root.Children.Remove(plain);
                if (turn >= tries && !former) late = over(PaceMost);
            }
            foreach (string name in names) {
                var first = cold[name]; var all = warm[name];
                Console.WriteLine(String.Format(CultureInfo.InvariantCulture,"pace {0,-16}",name) + PaceLine("cold",first.Built,first.First,first.Clear,first.End)
                    + (all.Count == 0 ? "" : " | " + PaceLine("warm",Middle(all.Select(t => t.Built)),Middle(all.Select(t => t.First)),Middle(all.Select(t => t.Clear)),Middle(all.Select(t => t.End)))
                    + " | " + PaceLine("best",all.Min(t => t.Built),all.Min(t => t.First),all.Min(t => t.Clear),all.Min(t => t.End)) + String.Format(CultureInfo.InvariantCulture," gap {0:0}",Middle(all.Select(t => t.Gap)))));
            }
            double others = load.Others, apart = Middle(idle);
            string beside = String.Format(CultureInfo.InvariantCulture,", other programs taking {0:0} % of the processor, two images up to {1:0} ms apart in a plain fade",100 * others,apart);
            if (former) { Console.WriteLine("kitPace: " + names.Count + " movements at the former pace, measured only" + beside); return; }
            var above = over(PaceGoal);
            if (above.Count > 0) Console.WriteLine("above the goal" + beside + ":\n" + String.Join("\n",above));
            if (late.Count > 0 && (others > PaceBusy || apart > PaceApart)) { Console.WriteLine("kitPace: the durations hold, " + late.Count + " time(s) not judged" + beside); return; }
            need(late.Count == 0,late.Count + " movement(s) too slow" + beside + ":\n" + String.Join("\n",late));
            Console.WriteLine("kitPace: " + names.Count + " movements, no wait and no duration above " + PaceSmall + " ms for a part and " + PaceLong + " for a page; from the click, the first image within " + PaceMost[0]
                + " ms, readable within " + PaceMost[1] + ", at rest within " + PaceMost[2] + "; " + (names.Count - above.Count) + " reach " + PaceGoal[0] + ", " + PaceGoal[1] + " and " + PaceGoal[2]
                + "; a second click goes on from the place in progress");
        } finally { shell.Close(); Motion.Still = still; self.PriorityClass = rank; }
    }
}
}
