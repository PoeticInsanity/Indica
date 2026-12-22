// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Data;
using System.Windows.Input;
using System.Windows.Threading;

namespace Coroq {
internal sealed class SideRows : Decorator {
    internal FrameworkElement Beside;
    double Fit(double width) {
        double most = ContentColumn.Side + ContentColumn.Widest - Beside.DesiredSize.Width;
        return Math.Max(0,Double.IsInfinity(width) ? most : Math.Min(most,width - ContentColumn.Side));
    }
    protected override Size MeasureOverride(Size available) {
        double width = Fit(available.Width), high = 0;
        if (Child != null) { Child.Measure(new Size(width,available.Height)); high = Child.DesiredSize.Height; }
        return new Size(Double.IsInfinity(available.Width) ? width + ContentColumn.Side : available.Width,high);
    }
    protected override Size ArrangeOverride(Size final) {
        if (Child != null) Child.Arrange(new Rect(0,0,Fit(final.Width),final.Height));
        return final;
    }
}

internal sealed partial class Shell {
    const double SideLeast = 172, SideMost = 232;

    FrameworkElement SideList(string name,string[] icons,string[] labels,int selected,Action<int> changed) {
        var list = new StackPanel();
        string group = "side" + Guid.NewGuid().ToString("N");
        for (int i = 0; i < labels.Length; i++) {
            int index = i;
            var item = new RadioButton { Style = S("Nav"), GroupName = group, IsChecked = i == selected, MinHeight = 38 };
            var row = new DockPanel();
            var icon = Glyph(Icons.Of(icons[i]),18,null); icon.Margin = new Thickness(0,0,12,0); icon.VerticalAlignment = VerticalAlignment.Center;
            icon.SetBinding(TextBlock.ForegroundProperty,new Binding { Path = new PropertyPath(Kit.IconBrushProperty), Source = item });
            DockPanel.SetDock(icon,Dock.Left); row.Children.Add(icon);
            var text = new TextBlock { Text = labels[i], VerticalAlignment = VerticalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis };
            Kit.SetCenterText(text,true);
            row.Children.Add(text);
            item.Content = row;
            AutomationProperties.SetName(item,labels[i]);
            item.Checked += delegate { Guard(delegate { changed(index); }); };
            list.Children.Add(item);
        }
        KeyboardNavigation.SetDirectionalNavigation(list,KeyboardNavigationMode.Contained);
        KeyboardNavigation.SetTabNavigation(list,KeyboardNavigationMode.Once);
        AutomationProperties.SetName(list,name);
        return list;
    }

    FrameworkElement SideSearch() {
        var row = new DockPanel { Margin = new Thickness(11,0,4,0) };
        var icon = Glyph(Icons.Of("search"),16,P("Muted")); icon.Margin = new Thickness(0,0,10,0); icon.VerticalAlignment = VerticalAlignment.Center;
        DockPanel.SetDock(icon,Dock.Left); row.Children.Add(icon);
        var clear = Btn("",null,"IconStyle",Icons.Of("x"));
        clear.MinWidth = 28; clear.MinHeight = 28; clear.ToolTip = M("menu.hint.clear"); AutomationProperties.SetName(clear,M("menu.hint.clear"));
        DockPanel.SetDock(clear,Dock.Right); row.Children.Add(clear);
        var box = new TextBox { Style = BareField(), Tag = T("search.title"), Text = settingsQuery, VerticalAlignment = VerticalAlignment.Center };
        AutomationProperties.SetName(box,T("search.title"));
        row.Children.Add(box);
        var frame = new Border { CornerRadius = Theme.Round("field"), MinHeight = 36, Background = P("Field"), BorderThickness = new Thickness(1), Margin = new Thickness(0,0,0,10), Child = row };
        Action look = delegate {
            clear.Visibility = box.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
            frame.BorderBrush = P(box.IsKeyboardFocused ? "Focus" : "Edge");
        };
        clear.Click += delegate { Guard(delegate { box.Text = ""; box.Focus(); }); };
        box.TextChanged += delegate { look(); Guard(delegate { SideAsked(box.Text); }); };
        box.GotKeyboardFocus += delegate { look(); };
        box.LostKeyboardFocus += delegate { look(); };
        settingsSearch = box;
        look();
        return frame;
    }
    void SideAsked(string text) {
        settingsQuery = (text ?? "").Trim();
        if (page == "details" || (settingsQuery.Length > 0 && searchGroups != null)) { ApplySettingsSearch(); return; }
        searchGroups = null;
        if (sectionHost != null) sectionHost.Child = Section();
    }

    FrameworkElement SideView(Panel side,FrameworkElement rows,out ScrollViewer scroll) {
        pageBleeds = true;
        side.MinWidth = SideLeast; side.MaxWidth = SideMost; side.VerticalAlignment = VerticalAlignment.Top;
        side.Margin = new Thickness(ContentColumn.Side - 12,PageTop,24,0);
        var view = PageScroller(new ScrollViewer { Style = S("PageScroll"), VerticalScrollBarVisibility = ScrollBarVisibility.Auto, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            Focusable = false, PanningMode = PanningMode.VerticalOnly, Content = new SideRows { Beside = side, Child = rows, Margin = new Thickness(0,PageTop - 6,0,40) } });
        side.Background = System.Windows.Media.Brushes.Transparent;
        side.MouseWheel += (s,e) => {
            if (e.Handled) return;
            e.Handled = true;
            view.RaiseEvent(new MouseWheelEventArgs(e.MouseDevice,e.Timestamp,e.Delta) { RoutedEvent = UIElement.PreviewMouseWheelEvent });
        };
        var page = new Grid();
        page.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        page.ColumnDefinitions.Add(new ColumnDefinition());
        page.Children.Add(side);
        var right = UnderCaption(view,0); Grid.SetColumn(right,1); page.Children.Add(right);
        scroll = view;
        return page;
    }

    static readonly Regex ModelNumber = new Regex(@"(?<=\b\p{Lu}[\p{L}\p{Nd}]*) (?=\p{Nd})|(?<=\bSeries) (?=[XS]\b)"),
        NumberUnit = new Regex(@"(?<=\p{Nd}) (?=(?:[KMGT][Bo]|[\u041A\u041C\u0413\u0422]\u0411|Hz|\u0413\u0446|fps|FPS|ips|ms|\u043C\u0441|s|\u0441|min|h|%)(?![\p{L}\p{Nd}]))");
    internal static string Tied(string text) { return String.IsNullOrEmpty(text) ? text : NumberUnit.Replace(ModelNumber.Replace(text,"\u00A0"),"\u00A0"); }
    static readonly Regex Several = new Regex(@"(?<!^\p{Nd}{1,2})[.?!\u2026][\u00BB\u201D"")]?\s+(?!(?:Jan|Feb|M\u00E4rz|Apr|Mai|Jun|Jul|Aug|Sept?|Okt|Nov|Dez)\b|\p{Nd}{4}\b)(?=[\p{Lu}\p{Nd}\u00BF\u00A1\u00AB\u201E\u201C])"
        + @"|[\u3002\uFF1F\uFF01](?=.)|\n",RegexOptions.Multiline);
    internal static string Phrase(string text) { return String.IsNullOrEmpty(text) || Several.IsMatch(text) ? text : text.TrimEnd('.','\u3002'); }
    internal static string Unbroken(string path) { return path.Replace(":\\",":\u2060\\").Replace(' ','\u00A0'); }
    string Listed(IEnumerable<string> parts) { return String.Join(locale.Code == "zh-CN" ? "\u3001" : ", ",parts); }

    StackPanel RowGroup(Panel panel,string title = null) {
        var list = new StackPanel { Margin = new Thickness(0,panel.Children.Count == 0 ? 0 : 28,0,0) };
        if (title != null) GroupTitle(list,title).Margin = new Thickness(16,0,10,6);
        panel.Children.Add(list);
        return list;
    }
    RowView SettingLine(Panel list,string label,UIElement control = null,string note = null,UIElement mark = null) {
        var row = Entry(list,label,control,Tied(note),mark);
        RegisterSearchRow(list,row.Host,label,note,row.Label);
        return row;
    }
    Button RowButton(string caption,Action act,string style = "Button",string icon = null) {
        return Small(Btn(caption,act,style,icon == null ? null : Icons.Of(icon)));
    }
    Grid Beside(params UIElement[] parts) {
        var row = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right };
        foreach (var part in parts) {
            var one = part as FrameworkElement;
            if (one == null) continue;
            one.Margin = new Thickness(row.Children.Count == 0 ? 0 : 10,0,0,0); one.VerticalAlignment = VerticalAlignment.Center;
            row.Children.Add(one);
        }
        var host = new Grid(); host.Children.Add(row);
        return host;
    }
    Grid InColumns(string group,params UIElement[] parts) {
        var row = new Grid();
        row.ColumnDefinitions.Add(new ColumnDefinition());
        for (int i = 0; i < parts.Length; i++) {
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto, SharedSizeGroup = group + i });
            var part = parts[i] as FrameworkElement;
            if (part == null) continue;
            part.Margin = new Thickness(i == 0 ? 0 : 6,0,0,0); part.VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(part,i + 1); row.Children.Add(part);
        }
        return row;
    }
    FrameworkElement FactLine(Panel list,string label,string value,string brand = null,UIElement end = null,string note = null) {
        Grid.SetIsSharedSizeScope(list,true);
        var row = new Grid { Margin = new Thickness(16,0,10,0), MinHeight = 34 };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto, SharedSizeGroup = "factName" });
        row.ColumnDefinitions.Add(new ColumnDefinition());
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var name = Words(label,14,20,P("Muted"),400,true); name.MaxWidth = 210; name.MinWidth = 120; name.Margin = new Thickness(0,7,24,7); name.VerticalAlignment = VerticalAlignment.Top;
        row.Children.Add(name);
        var said = Words(String.IsNullOrEmpty(value) ? "\u2014" : Tied(value),14,20,P("Ink"),400,true);
        var shown = brand != null ? (FrameworkElement)Branded(said,brand) : said;
        if (note != null) {
            var both = new StackPanel(); both.Children.Add(shown);
            var more = Words(Tied(note),13,18,P("Muted"),400,true); more.Margin = new Thickness(0,2,0,0); both.Children.Add(more);
            shown = both; value += ", " + note;
        }
        shown.Margin = new Thickness(0,7,0,7); shown.VerticalAlignment = VerticalAlignment.Top;
        Grid.SetColumn(shown,1); row.Children.Add(shown);
        var last = end as FrameworkElement;
        if (last != null) { last.Margin = new Thickness(14,0,0,0); last.VerticalAlignment = VerticalAlignment.Center; Grid.SetColumn(last,2); row.Children.Add(last); }
        AutomationProperties.SetName(row,label + ", " + value);
        list.Children.Add(row);
        RegisterSearchRow(list,row,label,value,name);
        return row;
    }
    void PlainLine(Panel list,string text) {
        var line = Words(Tied(text),13.5,20,P("Muted"),400,true);
        line.Margin = new Thickness(16,3,10,5); line.MaxWidth = 720; line.HorizontalAlignment = HorizontalAlignment.Left;
        list.Children.Add(line);
    }
    void KeepFocus(Action rebuild) {
        var held = (Keyboard.FocusedElement ?? FocusManager.GetFocusedElement(this)) as Control;
        if (held == null || held == this || !IsDescendant(held)) { rebuild(); return; }
        Func<List<Control>> alike = () => Below<Control>(layout).Where(c => c.GetType() == held.GetType() && c.IsVisible && c.IsEnabled && c.Focusable).ToList();
        string name = NameOf(held);
        int at = held is ComboBox ? alike().IndexOf(held) : -1;
        rebuild();
        Dispatcher.BeginInvoke(DispatcherPriority.Input,new Action(delegate {
            var now = Keyboard.FocusedElement as DependencyObject;
            if (layout == null || pageHeld > 0 || (now != null && now != this && IsDescendant(now))) return;
            var all = alike();
            var same = all.FirstOrDefault(c => name.Length > 0 && NameOf(c) == name) ?? (at >= 0 && at < all.Count ? all[at] : null);
            if (same != null) same.Focus();
        }));
    }
    static void WhileShown(FrameworkElement view,Action listen,Action leave) {
        view.Loaded += delegate { leave(); listen(); };
        view.Unloaded += delegate { leave(); };
    }
}
}
