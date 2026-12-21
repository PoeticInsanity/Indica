// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    Border gameColumnHost;
    Grid gameSplit;
    ScrollViewer gameScroll;
    string GameScrollKey(int category) { return "details|" + (current == null ? "" : TitleKey(current)) + "|settings|" + category.ToString(System.Globalization.CultureInfo.InvariantCulture); }
    FrameworkElement SettingsTab(GameEntry g) {
        section = "game";
        settingsTabs = null; presetsOpen = false; presetsNaming = false; presetsRenaming = false;
        if (!presetsHooked) { presetsHooked = true; PreviewMouseDown += PresetsOutside; }
        var head = new DockPanel { LastChildFill = false, Margin = new Thickness(40,TabTop,40,20) };
        gameHeadHost = new Border { VerticalAlignment = VerticalAlignment.Center };
        DockPanel.SetDock(gameHeadHost,Dock.Right); head.Children.Add(gameHeadHost);
        head.Children.Add(GameSearchField());
        var view = new DockPanel { LastChildFill = true };
        var frame = new Border { Child = head, MaxWidth = ContentMax };
        DockPanel.SetDock(frame,Dock.Top); Panel.SetZIndex(frame,1); view.Children.Add(frame);
        var split = new Grid { Margin = new Thickness(40,0,0,0) };
        split.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(SideWidth) });
        split.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(SideGap) });
        split.ColumnDefinitions.Add(new ColumnDefinition());
        gameColumnHost = new Border { Margin = new Thickness(0,0,SideGap,24) };
        var column = new ScrollViewer { Style = S("PageScroll"), Content = gameColumnHost, VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Focusable = false, PanningMode = PanningMode.VerticalOnly };
        Glide(column);
        Grid.SetColumnSpan(column,2); split.Children.Add(column);
        sectionHost = new Border { Margin = new Thickness(0,0,40,40) };
        var scroll = new ScrollViewer { Style = S("PageScroll"), Content = sectionHost, VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Focusable = false, PanningMode = PanningMode.VerticalOnly };
        Grid.SetColumn(scroll,2); split.Children.Add(scroll);
        gameSplit = split;
        sectionHost.Child = Section();
        PageScroller(scroll);
        gameScroll = scroll;
        double at;
        if (scrollKept.TryGetValue(GameScrollKey(gamePage),out at) && at > 0)
            scroll.Loaded += delegate { Dispatcher.BeginInvoke(new Action(delegate { scroll.ScrollToVerticalOffset(at); }),System.Windows.Threading.DispatcherPriority.Loaded); };
        scroll.ScrollChanged += delegate { if (scroll.IsLoaded && scroll.IsVisible && settingsQuery.Length == 0) scrollKept[GameScrollKey(gamePage)] = scroll.VerticalOffset; };
        view.Children.Add(new Border { Child = split, MaxWidth = ContentMax });
        return view;
    }
    double SideWidth { get { return view.Width < 1200 ? 200 : 236; } }
    double SideGap { get { return view.Width < 1200 ? 24 : 32; } }
    void ShowGameColumn(FrameworkElement column) {
        column.VerticalAlignment = VerticalAlignment.Top;
        if (gameColumnHost != null) gameColumnHost.Child = column;
    }
    bool presetsHooked;
}
}
