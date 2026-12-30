// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;

namespace Coroq {
internal sealed partial class Shell {
    List<FrameworkElement> SettingStops() {
        if (settingsQuery.Length > 0) return FoundHosts().ToList();
        var stops = new List<FrameworkElement>();
        foreach (var shown in pane.Parts.Where(p => p.Frame.IsVisible)) {
            if (shown.Head != null) stops.Add(shown.Head);
            stops.AddRange(shown.Rows.Children.OfType<FrameworkElement>().Where(r => r.IsVisible));
        }
        return stops;
    }
    bool KeyboardHere { get { return IsActive && Keyboard.FocusedElement != null && Keyboard.FocusedElement != this; } }
    UIElement PlaceLeft { get { return focusOwed ?? FocusManager.GetFocusedElement(this) as UIElement; } }
    static bool Holds(FrameworkElement stop,UIElement at) { return at != null && (stop == at || stop.IsAncestorOf(at)); }
    List<object> StopsFromHeld() {
        var stops = SettingStops();
        var left = KeyboardHere ? null : PlaceLeft;
        int held = stops.FindIndex(s => KeyboardHere ? s.IsKeyboardFocusWithin : Holds(s,left));
        if (held < 0) return null;
        var rows = pane.Rows.Values.Where(r => r.View != null).ToDictionary(r => (FrameworkElement)r.View.Host,r => r.Id);
        return stops.Skip(held).Concat(stops.Take(held).Reverse()).Select(s => rows.ContainsKey(s) ? (object)rows[s] : s).ToList();
    }
    void KeepPlace(List<object> order) {
        if (order == null) return;
        bool here = KeyboardHere;
        var left = here ? null : PlaceLeft;
        foreach (object stop in order) {
            var id = stop as string;
            ShownRow row = null;
            if (id != null && !pane.Rows.TryGetValue(id,out row)) continue;
            var host = row == null ? (FrameworkElement)stop : row.View.Host;
            if (!host.IsVisible) continue;
            if (here) {
                if (host.IsKeyboardFocusWithin || FocusStop(host)) return;
                continue;
            }
            var field = Holds(host,left) ? left : FieldOf(host) ?? (host.Focusable ? host : null);
            if (field == null) continue;
            focusOwed = field; focusName = NameOf(field);
            SettleFocus();
            return;
        }
    }
    static Control FieldOf(FrameworkElement stop) {
        var one = stop as Control;
        if (one != null) return one;
        var fields = Logical(stop).OfType<Control>().Where(c => c.Focusable && c.IsEnabled && c.IsVisible && !(c is ComboBoxItem)).ToList();
        return fields.OfType<RadioButton>().FirstOrDefault(r => r.IsChecked == true) ?? fields.FirstOrDefault();
    }
    static bool FocusStop(FrameworkElement stop) {
        var field = FieldOf(stop);
        return field != null ? field.Focus() : stop.Focusable && stop.Focus();
    }
    void FocusRow(ShownRow row) {
        if (!FocusStop(row.View.Host)) Dispatcher.BeginInvoke(new Action(delegate { FocusStop(row.View.Host); }),System.Windows.Threading.DispatcherPriority.Input);
    }

    void SettingKeys(object sender,KeyEventArgs e) {
        var focused = Keyboard.FocusedElement as DependencyObject;
        if (e.Handled || Keyboard.Modifiers != ModifierKeys.None || focused == null || focused is TextBoxBase || DropdownOpen(focused)) return;
        Guard(delegate { e.Handled = SettingKey(e.Key,focused); });
    }
    bool SettingKey(Key key,DependencyObject focused) {
        var stops = SettingStops();
        int at = stops.FindIndex(s => s == focused || s.IsAncestorOf(focused));
        if (at < 0) return false;
        var row = pane.Rows.Values.FirstOrDefault(r => r.View.Host == stops[at]);
        switch (key) {
            case Key.Down: case Key.Up:
                int by = key == Key.Down ? 1 : -1;
                for (int to = at + by; to >= 0 && to < stops.Count; to += by) if (FocusStop(stops[to])) { stops[to].BringIntoView(); return true; }
                return key == Key.Down;
            case Key.Left: case Key.Right: return SettingAside(focused,key == Key.Right);
            case Key.Enter: return SettingEnter(focused);
            case Key.Delete:
                if (row == null || !row.Now.Resets) return false;
                row.Now.Reset();
                return true;
            default: return false;
        }
    }
    void PageKeys(object sender,KeyEventArgs e) {
        int at = pane.Pages.Children.IndexOf(e.OriginalSource as UIElement), to = at + (e.Key == Key.Down ? 1 : e.Key == Key.Up ? -1 : 0);
        if (e.Handled || at < 0 || to == at || to < 0 || to >= pane.Pages.Children.Count) return;
        var item = (RadioButton)pane.Pages.Children[to];
        e.Handled = true;
        item.Focus(); item.IsChecked = true;
    }
    void NextSettingPage(int by) {
        var pages = MenuMap.Pages;
        OpenSettingPage(pages[(pages.FindIndex(p => p.Id == settingPage) + by + pages.Count) % pages.Count].Id);
        var first = SettingStops().FirstOrDefault();
        if (first != null) FocusStop(first);
    }
    static void Press(ToggleButton button,bool on) {
        if (button.IsChecked == on) return;
        button.IsChecked = on;
        button.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
    }
    bool SettingAside(DependencyObject focused,bool more) {
        var option = focused as RadioButton;
        if (option != null) {
            var all = ((Panel)option.Parent).Children.OfType<RadioButton>().ToList();
            for (int to = all.IndexOf(option) + (more ? 1 : -1); to >= 0 && to < all.Count; to += more ? 1 : -1) {
                if (!all[to].IsEnabled) continue;
                all[to].Focus(); all[to].IsChecked = true;
                break;
            }
            return true;
        }
        var toggle = focused as ToggleButton;
        if (toggle != null) { Press(toggle,more); return true; }
        var box = focused as ComboBox;
        if (box == null) return false;
        for (int to = box.SelectedIndex + (more ? 1 : -1); to >= 0 && to < box.Items.Count; to += more ? 1 : -1) {
            var item = box.Items[to] as ComboBoxItem;
            if (item != null && !item.IsEnabled) continue;
            box.SelectedIndex = to;
            break;
        }
        return true;
    }
    static bool SettingEnter(DependencyObject focused) {
        var box = focused as ComboBox;
        if (box != null) { box.IsDropDownOpen = true; return true; }
        var check = focused as CheckBox;
        if (check == null) return false;
        Press(check,check.IsChecked != true);
        return true;
    }
    bool SettingByPad(UIElement focused,FocusNavigationDirection direction) {
        if (!SettingsShown || pageHeld != 0 || pane == null || focused == null || !pane.List.IsAncestorOf(focused)) return false;
        var key = direction == FocusNavigationDirection.Up ? Key.Up : direction == FocusNavigationDirection.Down ? Key.Down : direction == FocusNavigationDirection.Left ? Key.Left : Key.Right;
        var source = PresentationSource.FromVisual(focused);
        if (source == null) return false;
        foreach (var route in new[]{Keyboard.PreviewKeyDownEvent,Keyboard.KeyDownEvent}) {
            var e = new KeyEventArgs(Keyboard.PrimaryDevice,source,0,key) { RoutedEvent = route };
            focused.RaiseEvent(e);
            if (e.Handled) return true;
        }
        return false;
    }
}
}
