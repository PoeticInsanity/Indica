// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace Coroq {
internal sealed partial class Shell {
    static RadioButton OptionIn(FrameworkElement strip,int at) { return Options(strip)[at]; }
    static bool Shown(Control item,string part) { return Marks.Part(item,part).Visibility == Visibility.Visible; }
    static bool Near(Rect a,Rect b) { return Math.Abs(a.X - b.X) < 1.5 && Math.Abs(a.Y - b.Y) < 1.5 && Math.Abs(a.Width - b.Width) < 1.5 && Math.Abs(a.Height - b.Height) < 1.5; }
    static bool AtRest(FrameworkElement e) { return e.Opacity == 1 && e.RenderTransform.Value.IsIdentity; }
    List<string> StillMoving() {
        var moving = new List<string>();
        foreach (var place in new[]{ stage, perfHost, sectionHost, pane == null ? null : pane.Turned })
            if (place != null && place.IsVisible && place.Children.Count > 1) moving.Add(place.Children.Count + " pages in one place");
        Action<string,FrameworkElement> look = (name,e) => {
            if (e == null || !e.IsVisible || AtRest(e)) return;
            var at = e.RenderTransform.Value;
            moving.Add(String.Format(CultureInfo.InvariantCulture,"{0}: opacity {1:0.###}, moved by {2:0.##}, {3:0.##}, scale {4:0.###}, {5:0.###}",name,e.Opacity,at.OffsetX,at.OffsetY,at.M11,at.M22));
        };
        look("the page",stage.Child); look("the tab",tabBody); look("the tabs",detailsSwitch);
        if (sectionHost != null) look("the section",sectionHost.Child);
        if (pane != null) look("the settings",pane.List);
        if (perfBody != null && perfBody.IsVisible && perfBody.Children.OfType<FrameworkElement>().Any(e => !e.RenderTransform.Value.IsIdentity)) moving.Add("the view of the performance");
        var top = detailsHead;
        if (top != null && top.Whole.IsVisible) {
            look("the head",top.Whole); look("the cover",top.Cover); look("the title",top.Title); look("Play",top.Play);
            if (top.Picture.ActualHeight != top.Whole.ActualHeight) moving.Add(String.Format(CultureInfo.InvariantCulture,"the picture: {0:0.##} high in {1:0.##}",top.Picture.ActualHeight,top.Whole.ActualHeight));
        }
        int marks = Below<FrameworkElement>(root).Count(Marks.Slides);
        if (marks > 0) moving.Add(marks + " mark(s) on the way");
        return moving;
    }

    const double Slower = 10, RestWithin = 2000;
    static void SlowMotion(double by) {
        var motion = Tokens.Map("motion");
        foreach (string name in new[]{"leave","wait","arrive"}) motion[name] = Tokens.Number("motion." + name) * by;
        foreach (string name in new[]{"snap","soft"}) {
            string at = "motion.spring." + name + ".";
            var spring = Tokens.Map("motion.spring." + name);
            spring["stiffness"] = Tokens.Number(at + "stiffness") / by / by; spring["damping"] = Tokens.Number(at + "damping") / by; spring["ms"] = Tokens.Number(at + "ms") * by;
        }
    }
    void PassingFrames(string folder,string name) {
        Pump(TimeSpan.FromMilliseconds(1));
        var clock = Stopwatch.StartNew();
        double step = Spring.Length("soft") / 20;
        for (int i = 0; i < 20; i++) {
            Pump(TimeSpan.FromMilliseconds(Math.Max(1,i * step - clock.Elapsed.TotalMilliseconds)));
            double at = clock.Elapsed.TotalMilliseconds / Slower;
            var picture = new RenderTargetBitmap((int)root.ActualWidth,(int)root.ActualHeight,96,96,PixelFormats.Pbgra32);
            picture.Render(root);
            var file = new PngBitmapEncoder(); file.Frames.Add(BitmapFrame.Create(picture));
            using (var to = File.Create(Path.Combine(folder,String.Format(CultureInfo.InvariantCulture,"{0}-{1:00}-{2:000}.png",name,i,at)))) file.Save(to);
        }
    }

    internal static void KitPassingChecks(string home) {
        UiContext();
        bool still = Motion.Still;
        var byKeys = Kit.ByKeys;
        string frames = Environment.GetEnvironmentVariable("COROQ_PASSING_FRAMES");
        if (frames != null) { Directory.CreateDirectory(frames); SlowMotion(Slower); }
        var since = Stopwatch.StartNew();
        int seen = 0, waited = 0; double longest = 0;
        Action<bool,string> need = (ok,what) => { seen++; if (!ok) throw new InvalidOperationException("kitPassing: " + what); };
        var shell = KitWindow(home,"en");
        Action rest = delegate {
            Pump(TimeSpan.FromMilliseconds(Math.Max(Spring.Length("soft") + 150,Spring.Length("soft") + 330 - since.Elapsed.TotalMilliseconds)));
            var late = Stopwatch.StartNew(); var moving = shell.StillMoving();
            if (moving.Count > 0) waited++;
            while (moving.Count > 0 && late.Elapsed.TotalMilliseconds < RestWithin) { Pump(TimeSpan.FromMilliseconds(15)); moving = shell.StillMoving(); }
            if (moving.Count > 0) throw new InvalidOperationException("kitPassing: not at rest " + Math.Round(since.Elapsed.TotalMilliseconds) + " ms after the click: " + String.Join("; ",moving));
            longest = Math.Max(longest,since.Elapsed.TotalMilliseconds);
        };
        try {
            Motion.Still = true;
            bool keys = false;
            Kit.ByKeys = () => keys;
            var game = shell.prefs.library[0];
            Action<Control,string,string> outline = (item,part,what) => {
                Keyboard.ClearFocus(); keys = false; item.Focus(); Settle();
                need(item.IsKeyboardFocused && !Shown(item,part),what + ": a click draws an outline");
                Keyboard.ClearFocus(); keys = true; item.Focus(); Settle();
                need(item.IsKeyboardFocused && Shown(item,part),what + ": the keyboard draws no outline");
                item.RaiseEvent(new MouseButtonEventArgs(Mouse.PrimaryDevice,Environment.TickCount,MouseButton.Left) { RoutedEvent = Mouse.PreviewMouseDownEvent });
                need(!Shown(item,part),what + ": the outline stays after a click");
                Keyboard.ClearFocus(); keys = false;
            };
            shell.settingPage = MenuMap.Quick; shell.detailsTab = "settings"; shell.Go("details",game); Settle();
            var line = shell.navigation[GameKey(game)];
            outline(line,"Ring","the side bar's game");
            outline(shell.navigation["settings"],"Ring","the side bar's page");
            outline(OptionIn(shell.detailsSwitch,2),"Ring","a tab");
            outline((RadioButton)shell.pane.Pages.Children[1],"Ring","a page of settings");
            outline(Below<SegmentRow>(shell.pane.List).First(r => r.IsVisible).Children.OfType<RadioButton>().First(o => o.IsEnabled),"Ring","a choice of a setting");
            outline(Below<ComboBox>(shell.pane.List).First(c => c.IsVisible && c.IsEnabled),"Focus","a list of choices");
            foreach (var item in new Control[]{ line, (RadioButton)shell.pane.Pages.Children[0] }) {
                var ring = Marks.Part(item,"Ring");
                keys = true; item.Focus(); Settle();
                need(new Rect(-0.01,-0.01,item.ActualWidth + 0.02,item.ActualHeight + 0.02).Contains(ring.TransformToAncestor(item).TransformBounds(new Rect(ring.RenderSize))),"the outline leaves its entry, where the list cuts it");
                Keyboard.ClearFocus(); keys = false;
            }
            need(line.ToolTip == null,"the side bar repeats a name that is whole");
            string title = game.title;
            game.title = "A title far too long to be whole in the side bar of the launcher"; shell.RefreshRail(); Settle();
            need((shell.navigation[GameKey(game)].ToolTip as string) == game.Title,"the side bar cuts a name and does not say it");
            game.title = title; shell.RefreshRail(); Settle();

            shell.OpenTab(game,"saves"); need(shell.stage.Children.Count == 1 && AtRest(shell.tabBody),"a tab moves with the animations off");
            shell.Go("news"); need(shell.stage.Children.Count == 1 && AtRest(shell.stage.Child),"a page moves with the animations off");
            shell.detailsTab = "overview"; shell.Go("details",game); Settle();

            Motion.Still = false;
            if (Motion.Calm) { Console.WriteLine("kitPassing: " + seen + " checks: outlines and names; Windows shows no animations here, the moves are not checked"); return; }
            var spent = new List<string>();
            Action<string,Action> timed = (name,act) => {
                since.Restart();
                act();
                spent.Add(name + " " + Math.Round(since.Elapsed.TotalMilliseconds).ToString(CultureInfo.InvariantCulture));
                if (frames != null) shell.PassingFrames(frames,name);
            };
            string[] way = {"settings","performance","overview","mods","saves","overview"};
            foreach (string tab in way) {
                int from = Array.IndexOf(GameTabs,shell.detailsTab), to = Array.IndexOf(GameTabs,tab);
                var page = shell.stage.Child;
                OptionIn(shell.detailsSwitch,from).Focus();
                var mark = Marks.Place(OptionIn(shell.detailsSwitch,from),"Mark",shell.root);
                var were = shell.detailsHead; double high = were.Whole.ActualHeight;
                Func<FrameworkElement,Rect> placed = e => e.TransformToAncestor(shell.root).TransformBounds(new Rect(e.RenderSize));
                var cover = placed(were.Cover); var play = placed(were.Play);
                timed(shell.detailsTab + "-" + tab,delegate {
                    OptionIn(shell.detailsSwitch,to).IsChecked = true; shell.UpdateLayout();
                    need(shell.detailsTab == tab && shell.stage.Children.Count == 2 && shell.stage.Leaving == page && !page.IsHitTestVisible,tab + ": the tab that leaves is kept while it fades");
                    var start = Marks.Place(OptionIn(shell.detailsSwitch,to),"Mark",shell.root);
                    need(Near(start,mark),tab + ": the line starts from the tab that was open (" + mark + ", " + start + ")");
                    var here = shell.detailsHead;
                    need(here.Picture.ActualHeight == high && Near(placed(here.Cover),cover) && Math.Abs(placed(here.Play).Left - play.Left) < 1.5 && Math.Abs(placed(here.Play).Width - play.Width) < 1.5,
                        tab + ": the picture, the cover and the Play button start where they were (" + high + ", " + cover + ", " + play + "; " + here.Picture.ActualHeight + ", " + placed(here.Cover) + ", " + placed(here.Play) + ")");
                });
                var now = shell.stage.Child;
                rest();
                need(shell.stage.Children.Count == 1,tab + ": the tab that leaves is still there");
                need(shell.stage.Child == now,tab + ": the page was drawn twice");
                var top = shell.detailsHead;
                var option = OptionIn(shell.detailsSwitch,to); var under = Marks.Place(option,"Mark",shell.root); var box = option.TransformToAncestor(shell.root).TransformBounds(new Rect(option.RenderSize));
                need(AtRest(now) && AtRest(shell.tabBody) && AtRest(shell.detailsSwitch) && top.Picture.ActualHeight == top.Whole.ActualHeight && new[]{ top.Whole, top.Cover, top.Title, top.Play }.All(AtRest),tab + ": the tab is not at rest in its place");
                need(Math.Abs(under.Left - box.Left) < 0.5 && Math.Abs(under.Right - box.Right) < 0.5 && Panel.GetZIndex(option) == 0,tab + ": the line did not stop under its tab");
                need(OptionIn(shell.detailsSwitch,to).IsKeyboardFocused,tab + ": the keyboard lost its place");
            }
            Func<double> tabsAt = () => shell.detailsSwitch.TranslatePoint(new Point(),shell.root).Y;
            double stood = 0;
            for (int turn = 0; turn < 8 && stood <= 130; turn++) {
                since.Restart();
                if (shell.detailsTab != "overview") { shell.OpenTab(game,"overview"); rest(); }
                shell.OpenTab(game,"settings"); Pump(TimeSpan.FromMilliseconds(15));
                stood = tabsAt();
            }
            shell.RenderPage(false); shell.UpdateLayout();
            need(shell.stage.Children.Count == 1 && stood > 130 && Math.Abs(tabsAt() - stood) < 2,"a page drawn again goes on from where it was (" + stood + ", " + tabsAt() + ")");
            shell.OpenTab(game,"saves"); shell.UpdateLayout();
            need(Math.Abs(tabsAt() - stood) < 2,"a tab opened during a move goes on from where it was (" + stood + ", " + tabsAt() + ")");
            since.Restart();
            foreach (string tab in GameTabs) shell.OpenTab(game,tab);
            rest();
            need(shell.stage.Children.Count == 1 && shell.detailsTab == "mods" && AtRest(shell.stage.Child) && AtRest(shell.tabBody),"five tabs in a row");

            since.Restart(); shell.OpenTab(game,"performance"); rest();
            foreach (int at in new[]{ 1, 2, 0 }) {
                var pick = shell.perfPick; int from = Options(pick).FindIndex(o => o.IsChecked == true);
                var face = Marks.Place(OptionIn(pick,from),"Face",shell.root);
                timed("perf-" + at,delegate {
                    OptionIn(pick,at).IsChecked = true; shell.UpdateLayout();
                    need(shell.perfHost.Children.Count == 2 && Near(Marks.Place(OptionIn(shell.perfPick,at),"Face",shell.root),face),"performance: the choice starts from the one that was made");
                });
                rest();
                need(shell.perfHost.Children.Count == 1 && shell.perfBody.Children.OfType<FrameworkElement>().All(e => e.RenderTransform.Value.IsIdentity),"performance: a view is not at rest");
            }

            since.Restart(); shell.OpenTab(game,"settings"); rest();
            foreach (int at in new[]{ 2, 5, 0 }) {
                shell.pane.Scroll.ScrollToBottom(); Settle();
                var list = shell.pane.List;
                timed("setting-" + at,delegate {
                    ((RadioButton)shell.pane.Pages.Children[at]).IsChecked = true;
                    need(shell.pane.Turned.Children.Count == 2 && shell.pane.Turned.Leaving == list,"settings: the page that leaves is kept while it fades");
                });
                rest();
                need(shell.pane.Turned.Children.Count == 1 && shell.pane.Turned.Child == shell.pane.List && AtRest(shell.pane.List) && shell.pane.Scroll.VerticalOffset == 0,"settings: a page is not at rest");
            }

            Func<SegmentRow> choices = () => Below<SegmentRow>(shell.pane.List).First(r => r.IsVisible && r.IsHitTestVisible && r.Children.OfType<RadioButton>().Count(o => o.IsEnabled) > 1);
            foreach (bool back in new[]{ false, true }) {
                var row = choices(); var items = row.Children.OfType<RadioButton>().ToList(); string name = NameOf((UIElement)row.Parent);
                int from = items.FindIndex(o => o.IsChecked == true), to = items.FindIndex(o => o.IsEnabled && o.IsChecked != true);
                var face = Marks.Place(items[from],"Face",shell.root);
                timed("choice-" + (back ? 1 : 0),delegate { items[to].IsChecked = true; shell.UpdateLayout(); });
                var now = (RadioButton)Below<SegmentRow>(shell.pane.List).First(r => r.IsVisible && NameOf((UIElement)r.Parent) == name).Children[to];
                need(now.IsChecked == true && (frames != null || Near(Marks.Place(now,"Face",shell.root),face)),"settings: the choice \"" + name + "\" starts from the one that was made");
                rest();
                need(AtRest(Marks.Part(now,"Face")),"settings: a choice is not at rest");
            }

            var entries = new[]{ "settings", "help", "library", "news" };
            foreach (string entry in entries) {
                var page = shell.stage.Child;
                var item = shell.navigation[entry];
                var was = shell.navigation.Values.First(n => n.IsChecked == true);
                var face = Marks.Place(was,"Face",shell.root);
                bool near = VisualTreeHelper.GetParent(was) == VisualTreeHelper.GetParent(item);
                timed("page-" + entry,delegate {
                    item.IsChecked = true; shell.UpdateLayout();
                    need(shell.page == entry && shell.stage.Leaving == page,entry + ": the page that leaves is kept while it fades");
                    need(!near || Near(Marks.Place(item,"Face",shell.root),face),entry + ": the side bar's mark starts from the page that was open");
                });
                rest();
                need(shell.stage.Children.Count == 1 && AtRest(shell.stage.Child) && Near(Marks.Place(item,"Face",shell.root),item.TransformToAncestor(shell.root).TransformBounds(new Rect(item.RenderSize))),entry + ": the page or its mark is not at rest");
            }
            var second = new GameEntry { title = "Another game", path = game.path + ".other" };
            shell.prefs.library.Add(second); shell.RefreshRail(); Settle();
            since.Restart(); shell.Go("details",game); rest();
            foreach (var to in new[]{ second, game }) {
                since.Restart(); shell.Go("details",to);
                double from = shell.stage.Child.RenderTransform.Value.OffsetY;
                need(shell.stage.Children.Count == 2 && Math.Sign(from) == Math.Sign(shell.prefs.library.IndexOf(to) - 0.5),"a game comes from the side it has in the list (" + from + ")");
                rest();
            }
            since.Restart(); shell.OpenTab(game,"saves"); rest();
            Func<Button> opener = () => Below<Button>(shell.stage.Child).First(b => NameOf(b) == shell.T("menuGame"));
            opener().Focus(); var opened = shell.stage.Child;
            var menu = shell.OpenMenu(opener(),true,new MenuEntry("refresh-cw","Again",delegate { shell.OpenTab(game,"overview"); })); Settle();
            since.Restart(); Below<Button>(menu.Box).First().RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent)); rest();
            need(shell.detailsTab == "overview" && shell.stage.Children.Count == 1 && shell.stage.Child != opened && opener().IsKeyboardFocused,"a menu whose choice opens another tab gives the keyboard back to the page that leaves");

            since.Restart(); shell.Go("settings"); rest();
            var tabs = (Panel)shell.settingsTabs;
            foreach (int at in new[]{ 2, 1, tabs.Children.Count - 1, 0 }) {
                timed("section-" + at,delegate {
                    ((RadioButton)tabs.Children[at]).IsChecked = true;
                    need(shell.sectionHost.Children.Count == 2,"a section that leaves is kept while it fades");
                });
                rest();
                need(shell.sectionHost.Children.Count == 1 && AtRest(shell.sectionHost.Child),"a section is not at rest");
            }
            Console.WriteLine("kitPassing: " + seen + " checks: an outline only for the keyboard, inside its entry; names said only when cut; pages, tabs, views and sections pass into one another; seen at rest at most " + Math.Round(longest) + " ms after the click, "
                + waited + " time(s) later than the movement needs; built in ms: " + String.Join(", ",spent));
        } finally { Kit.ByKeys = byKeys; shell.Close(); Motion.Still = still; }
    }
}
}
