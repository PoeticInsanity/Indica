// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    internal static void PageScrollChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("pageScroll: " + what); };
        foreach (string lang in new[]{"en","fr"}) {
            var shell = new Shell(home,new Preferences { onboarded = true, language = lang },true);
            try {
                Action lay = delegate { for (int pass = 0; pass < 2; pass++) { shell.root.Measure(shell.view); shell.root.Arrange(new Rect(shell.view)); shell.root.UpdateLayout(); } };
                Func<FrameworkElement,Rect> at = e => e.TransformToAncestor(shell.root).TransformBounds(new Rect(e.RenderSize));
                Func<DependencyObject,int> depth = node => {
                    int n = 0;
                    for (var up = VisualTreeHelper.GetParent(node); up != null; up = VisualTreeHelper.GetParent(up)) if (up is ScrollViewer && ((ScrollViewer)up).Style == shell.S("PageScroll")) n++;
                    return n;
                };
                shell.page = "library"; shell.Draw(); lay();
                var caption = new[]{shell.minimizeButton,shell.maximizeButton,shell.closeButton};
                need(caption.All(b => b != null && b.ActualWidth > 0 && NameOf(b).Length > 0 && !b.Focusable && System.Windows.Shell.WindowChrome.GetIsHitTestVisibleInChrome(b)),lang + ": the window's three buttons");
                need(at(shell.closeButton).Right == shell.view.Width && caption.All(b => at(b).Top == 0),lang + ": the buttons float at the window's corner");
                var surface = (FrameworkElement)shell.layout.Children[1];
                need(at(surface).Top == 0 && at(surface).Left == RailWidth && at(surface).Bottom == shell.view.Height,lang + ": the page reaches the top of the window");
                foreach (string tab in GameTabs) {
                    shell.current = shell.prefs.library[0]; shell.page = "details"; shell.detailsTab = tab; shell.settingPage = "graphics"; shell.RenderPage(false); lay();
                    var pages = Below<ScrollViewer>(shell.stage).Where(s => s.Style == shell.S("PageScroll")).ToList();
                    need(pages.All(s => depth(s) == 0),lang + " " + tab + ": a page scroll area inside another");
                    need(depth(shell.detailsSwitch) == 0,lang + " " + tab + ": the tabs scroll with the page");
                    var scroll = shell.pageScroll;
                    need(at(shell.stage).Top == 0 && at(shell.detailsSwitch).Top > TopBarHeight,lang + " " + tab + ": the picture under the caption buttons, the tabs below it");
                    need(scroll != null && (tab != "settings" || scroll.ScrollableHeight > 0),lang + " " + tab + ": the page's scroll area (" + (scroll == null ? "none" : scroll.ScrollableHeight.ToString()) + ")");
                    var tabsAt = at(shell.detailsSwitch);
                    scroll.ScrollToBottom(); lay();
                    need(at(shell.detailsSwitch) == tabsAt,lang + " " + tab + ": the tabs moved");
                    if (tab != "settings") continue;
                    var pane = shell.pane;
                    need(pane.List.IsDescendantOf(scroll) && !pane.Pages.IsDescendantOf(scroll) && !pane.Help.IsDescendantOf(scroll),lang + ": the pages and the help beside the page's scroll area");
                    var first = LogicalAll<RadioButton>(pane.Pages).First();
                    var firstAt = at(first);
                    scroll.ScrollToVerticalOffset(scroll.ScrollableHeight / 2); lay();
                    need(scroll.VerticalOffset > 0 && at(first) == firstAt,lang + ": the pages moved with the settings");
                }
                shell.page = "settings"; shell.section = "general"; shell.RenderPage(false); lay();
                need(Below<ScrollViewer>(shell.stage).Where(s => s.Style == shell.S("PageScroll")).All(s => depth(s) == 0),lang + ": settings, a page scroll area inside another");
                var list = shell.SaveList("list",SelectionMode.Single);
                var host = new StackPanel(); host.Children.Add(list);
                for (int i = 0; i < ListRows + 4; i++) list.Items.Add(new ListBoxItem { Content = "row " + i });
                var more = host.Children.OfType<Button>().SingleOrDefault();
                need(list.Items.Cast<UIElement>().Count(e => e.Visibility == Visibility.Visible) == ListRows && more != null && more.Visibility == Visibility.Visible,lang + ": a long list shows its first rows and Show all");
                need(NameOf(more) == shell.T("listShowAll",shell.Grouped(ListRows + 4)),lang + ": Show all counts the rows (" + NameOf(more) + ")");
                more.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                need(list.Items.Cast<UIElement>().All(e => e.Visibility == Visibility.Visible) && NameOf(more) == shell.T("listShowFewer"),lang + ": Show all shows every row");
                need(list.MaxHeight == Double.PositiveInfinity,lang + ": the list does not scroll inside the page");
                Func<double,double,UIElement> ends = (row,margin) => {
                    var rows = new StackPanel { Margin = new Thickness(0,0,0,margin) };
                    for (int i = 0; i < 3; i++) rows.Children.Add(new Border { Height = row });
                    var view = new ScrollViewer { Style = shell.S("PageScroll"), Content = rows, VerticalScrollBarVisibility = ScrollBarVisibility.Auto };
                    ScrollFade.SetSoft(view,true);
                    view.Measure(new Size(200,120)); view.Arrange(new Rect(0,0,200,120)); view.UpdateLayout();
                    return (UIElement)view.Template.FindName("PART_ScrollContentPresenter",view);
                };
                need(ends(40,30).OpacityMask == null && ends(60,0).OpacityMask == null == Materials.Contrast,lang + ": an end fades over a row it cuts, not over a margin");
            } finally { shell.Close(); }
            PagePlaceChecks(home,lang,need);
        }
        Console.WriteLine("pageScroll: the page up to the top of the window under its floating buttons; the game page's tabs and pages of settings pinned, no page scroll area inside another, a page's place kept; its ends fade over what they cut; long lists with Show all, EN/FR");
    }
    static void PagePlaceChecks(string home,string lang,Action<bool,string> need) {
        var shell = SettingsWindow(home,lang);
        shell.settingFolds.Add("keys"); shell.RowsShown("graphics");
        shell.ShowActivated = false; shell.ShowInTaskbar = false; shell.WindowStartupLocation = WindowStartupLocation.Manual;
        shell.Left = 40; shell.Top = 40; shell.Width = 1280; shell.Height = 800;
        shell.Show();
        try {
            Func<ScrollViewer> scroll = () => shell.pane.Scroll;
            PumpUntil(() => scroll().IsLoaded && scroll().IsVisible && scroll().ScrollableHeight > 0,10000,"pageScroll: " + lang + ": the game settings on the screen");
            scroll().ScrollToVerticalOffset(scroll().ScrollableHeight / 2); Settle();
            double kept = scroll().VerticalOffset;
            need(kept > 0,lang + ": the settings scroll");
            shell.OpenSettingPage("controls"); Settle();
            need(scroll().ScrollableHeight > 0 && scroll().VerticalOffset == 0,lang + ": a page never opened starts at its top (" + scroll().VerticalOffset + " of " + scroll().ScrollableHeight + ")");
            shell.OpenSettingPage("graphics"); Settle();
            need(Math.Abs(scroll().VerticalOffset - kept) < 1,lang + ": a page comes back where it was (" + scroll().VerticalOffset + " for " + kept + ")");
        } finally { shell.Close(); }
    }
}
}
