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
                need(shell.root.RowDefinitions.Count == 2 && shell.root.RowDefinitions[0].Height.Value == TopBarHeight,lang + ": the bar over the rail and the pages");
                need(new[]{shell.minimizeButton,shell.maximizeButton,shell.closeButton}.All(b => b != null && b.ActualWidth > 0 && NameOf(b).Length > 0 && !b.Focusable),lang + ": the window's three buttons");
                need(!Below<Border>(shell.layout.Children[0]).Any(b => b.BorderThickness.Right > 0 && b.BorderThickness.Left == 0 && b.ActualHeight >= shell.view.Height - TopBarHeight - 1),
                    lang + ": no edge line along the rail");
                var surface = (FrameworkElement)VisualTreeHelper.GetParent(shell.stage);
                surface = (FrameworkElement)VisualTreeHelper.GetParent(surface);
                need(surface.Clip is PathGeometry && !surface.Clip.FillContains(new Point(1,1)) && surface.Clip.FillContains(new Point(40,1)),lang + ": the pages' one curved corner");
                foreach (string tab in GameTabs) {
                    shell.current = shell.prefs.library[0]; shell.page = "details"; shell.detailsTab = tab; shell.gamePage = 0; shell.RenderPage(false); lay();
                    var pages = Below<ScrollViewer>(shell.stage).Where(s => s.Style == shell.S("PageScroll")).ToList();
                    need(pages.All(s => depth(s) == 0),lang + " " + tab + ": a page scroll area inside another");
                    need(depth(shell.detailsSwitch) == 0,lang + " " + tab + ": the tabs scroll with the page");
                    var scroll = shell.pageScroll;
                    need(scroll != null && (tab != "settings" || scroll.ScrollableHeight > 0),lang + " " + tab + ": the page's scroll area (" + (scroll == null ? "none" : scroll.ScrollableHeight.ToString()) + ")");
                    var tabsAt = at(shell.detailsSwitch);
                    scroll.ScrollToBottom(); lay();
                    need(at(shell.detailsSwitch) == tabsAt,lang + " " + tab + ": the tabs moved");
                    if (tab != "settings") continue;
                    var column = (FrameworkElement)shell.gameSplit.Children[0];
                    need(depth(column) == 0 && !shell.sectionHost.IsDescendantOf(column) && shell.sectionHost.IsDescendantOf(scroll),lang + ": the categories beside the page's scroll area");
                    var firstAt = at(LogicalOf<RadioButton>(column).First());
                    scroll.ScrollToVerticalOffset(scroll.ScrollableHeight / 2); lay();
                    double kept = scroll.VerticalOffset;
                    need(at(LogicalOf<RadioButton>(column).First()) == firstAt,lang + ": the categories moved with the page");
                    shell.OpenCategory(1); lay();
                    need(scroll.VerticalOffset == 0,lang + ": a category never opened starts at its top");
                    shell.OpenCategory(0); lay();
                    need(Math.Abs(scroll.VerticalOffset - kept) < 1,lang + ": a category comes back where it was (" + scroll.VerticalOffset + " for " + kept + ")");
                }
                shell.page = "settings"; shell.section = "general"; shell.RenderPage(false); lay();
                need(Below<ScrollViewer>(shell.stage).Where(s => s.Style == shell.S("PageScroll")).All(s => depth(s) == 0),lang + ": settings, a page scroll area inside another");
                var list = shell.SaveList("list",SelectionMode.Single);
                var host = new StackPanel(); host.Children.Add(list);
                for (int i = 0; i < ListRows + 4; i++) list.Items.Add(new ListBoxItem { Content = "row " + i });
                var more = host.Children.OfType<Button>().SingleOrDefault();
                need(list.Items.Cast<UIElement>().Count(e => e.Visibility == Visibility.Visible) == ListRows && more != null,lang + ": a long list shows its first rows and Show all");
                need(NameOf(more) == shell.T("listShowAll",shell.Grouped(ListRows + 4)),lang + ": Show all counts the rows (" + NameOf(more) + ")");
                more.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                need(list.Items.Cast<UIElement>().All(e => e.Visibility == Visibility.Visible) && NameOf(more) == shell.T("listShowFewer"),lang + ": Show all shows every row");
                need(list.MaxHeight == Double.PositiveInfinity,lang + ": the list does not scroll inside the page");
            } finally { shell.Close(); }
        }
        Console.WriteLine("pageScroll: one surface for the bar and the rail with the window's buttons, one curved corner; the game page's tabs and categories pinned, one page scroll area each, a category's place kept; long lists with Show all, EN/FR");
    }
    static System.Collections.Generic.IEnumerable<T> LogicalOf<T>(DependencyObject node) where T : DependencyObject { return Logical(node).OfType<T>(); }
}
}
