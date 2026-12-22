// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    static void CheckTabs(bool ok,string what) {
        if (!ok) throw new InvalidOperationException("settingsTabs: " + what);
    }

    internal static void SettingsTabsChecks(string home) {
        UiContext();
        Motion.Still = true;
        foreach (string lang in new[]{"fr","en"}) {
            foreach (double scale in new[]{1.0,1.25,1.5}) {
                var shell = new Shell(home,new Preferences { onboarded = true, language = lang },true);
                try {
                    shell.view = scale == 1 ? new Size(960,620) : new Size(Math.Floor(1280 / scale),Math.Floor(800 / scale));
                    shell.page = "settings"; shell.section = "storage"; shell.Draw();
                    VisualTreeHelper.SetRootDpi(shell.root,new DpiScale(scale,scale));
                    shell.root.Measure(shell.view); shell.root.Arrange(new Rect(shell.view)); shell.root.UpdateLayout();
                    string where = lang + " " + scale.ToString("P0") + ": ";
                    var scroll = Below<ScrollViewer>(shell.stage).Single(s => shell.sectionHost.IsDescendantOf(s));
                    Func<FrameworkElement,Rect> bounds = e => e.TransformToAncestor(shell.root).TransformBounds(new Rect(e.RenderSize));
                    var tabsAtTop = bounds(shell.settingsTabs);
                    var contentAtTop = bounds(shell.sectionHost);
                    scroll.ScrollToBottom(); shell.root.UpdateLayout();
                    CheckTabs(scroll.VerticalOffset > 0 && Math.Abs(scroll.VerticalOffset - scroll.ScrollableHeight) < 1
                        && bounds(shell.sectionHost).Top < contentAtTop.Top,where + "the section did not reach the bottom");
                    CheckTabs(bounds(shell.settingsTabs) == tabsAtTop,where + "the side list moved with the section");
                    var tabs = Below<RadioButton>(shell.settingsTabs).ToList();
                    CheckTabs(tabs.Count == shell.Sections().Count && tabs.All(t => t.Focusable && t.IsTabStop && VisibleInLayout(t)
                        && bounds(t).Height > 0 && new Rect(shell.view).Contains(bounds(t)) && bounds(t).Right <= bounds(scroll).Left),
                        where + "a section is outside the visible side list");
                    CheckTabs(NameOf(tabs.Single(t => t.IsChecked == true)) == shell.T("section_storage"),where + "selected tab");
                    tabs[0].IsChecked = true; shell.root.UpdateLayout();
                    CheckTabs(shell.section == "general" && scroll.VerticalOffset == 0,where + "switching from the bottom");
                } finally { shell.Close(); }
            }
        }
        SettingsTabsInputChecks(home);
        Console.WriteLine("settingsTabs: FR/EN at 100%, 125%, 150%; a stationary side list, selection, one Tab stop, arrows and shoulder navigation");
    }

    static void SettingsTabsInputChecks(string home) {
        var shell = new Shell(home,new Preferences { onboarded = true, language = "en" },true);
        try {
            shell.page = "settings"; shell.section = "general"; shell.Draw();
            shell.Show(); shell.UpdateLayout();
            var tabs = Below<RadioButton>(shell.settingsTabs).ToList();
            shell.settingsSearch.Focus();
            shell.settingsSearch.MoveFocus(new TraversalRequest(FocusNavigationDirection.Next));
            CheckTabs(tabs.Any(t => t.IsKeyboardFocused),"Tab from the search field to the side list");
            tabs[2].Focus();
            tabs[2].MoveFocus(new TraversalRequest(FocusNavigationDirection.Next));
            CheckTabs(shell.sectionHost.IsKeyboardFocusWithin,"Tab from the side list to the page");
            tabs[2].Focus();
            tabs[2].MoveFocus(new TraversalRequest(FocusNavigationDirection.Previous));
            CheckTabs(shell.settingsSearch.IsKeyboardFocused,"Shift and Tab from the side list to the search field");
            tabs[0].Focus();
            shell.Move(tabs[0],FocusNavigationDirection.Down);
            CheckTabs(tabs[1].IsKeyboardFocused,"down arrow to the next section");
            shell.Press(tabs[1]);
            CheckTabs(tabs[1].IsChecked == true && shell.section == shell.Sections()[1],"activate the focused tab");
            shell.NextSection(-1); shell.UpdateLayout();
            CheckTabs(shell.section == "general" && Below<RadioButton>(shell.settingsTabs).First().IsChecked == true,"left shoulder");
            shell.NextSection(1); shell.UpdateLayout();
            CheckTabs(shell.section == shell.Sections()[1] && Below<RadioButton>(shell.settingsTabs).Skip(1).First().IsChecked == true,"right shoulder");
            var scroll = Below<ScrollViewer>(shell.stage).Single(s => shell.sectionHost.IsDescendantOf(s));
            scroll.ScrollToBottom(); shell.UpdateLayout();
            shell.OpenSettingsSearch(false); shell.UpdateLayout();
            CheckTabs(shell.settingsSearch.IsKeyboardFocused,"focus the search from the bottom");
            var field = shell.settingsSearch.TransformToAncestor(shell.stage).TransformBounds(new Rect(shell.settingsSearch.RenderSize));
            CheckTabs(new Rect(shell.stage.RenderSize).Contains(field),"search field outside the settings page");
        } finally { shell.Close(); }
    }
}
}
