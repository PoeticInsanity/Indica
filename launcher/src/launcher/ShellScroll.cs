// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    ScrollViewer pageScroll;
    static readonly DependencyProperty GliderProperty = DependencyProperty.RegisterAttached("Glider",typeof(object),typeof(Shell));

    sealed class Glider {
        internal ScrollViewer View;
        internal double Target, Set = -1;
        internal bool Running;
        internal readonly Stopwatch Clock = new Stopwatch();
        internal EventHandler Step;
    }
    ScrollViewer PageScroller(ScrollViewer scroll) {
        Glide(scroll);
        pageScroll = scroll;
        return scroll;
    }
    void Glide(ScrollViewer scroll) {
        if (scroll.GetValue(GliderProperty) != null) return;
        var glide = new Glider { View = scroll };
        glide.Step = delegate { GlideStep(glide); };
        scroll.SetValue(GliderProperty,glide);
        scroll.PreviewMouseWheel += (s,e) => {
            if (e.Handled || (Keyboard.Modifiers & (ModifierKeys.Control | ModifierKeys.Shift | ModifierKeys.Alt)) != 0) return;
            if (scroll.ScrollableHeight <= 0 || InnerTakes(e.OriginalSource as DependencyObject,scroll,e.Delta > 0)) return;
            e.Handled = true;
            int lines = SystemParameters.WheelScrollLines;
            double step = lines < 0 ? scroll.ViewportHeight * 0.9 : Math.Max(1,lines) * 32;
            GlideTo(glide,(glide.Running ? glide.Target : scroll.VerticalOffset) - e.Delta / 120.0 * step);
        };
        scroll.Unloaded += delegate { StopGlide(glide); };
    }
    void GlideTo(Glider glide,double target) {
        var view = glide.View;
        glide.Target = Math.Max(0,Math.Min(view.ScrollableHeight,target));
        if (Motion.Calm || !view.IsLoaded) { StopGlide(glide); view.ScrollToVerticalOffset(glide.Target); return; }
        if (glide.Running) return;
        glide.Running = true; glide.Set = -1; glide.Clock.Restart();
        CompositionTarget.Rendering += glide.Step;
    }
    void PageTo(FrameworkElement part) {
        var scroll = pageScroll;
        var glide = scroll == null ? null : scroll.GetValue(GliderProperty) as Glider;
        if (glide == null) return;
        scroll.UpdateLayout();
        if (!part.IsDescendantOf(scroll)) return;
        double at = part.TranslatePoint(new Point(),scroll).Y;
        if (at < 0 || at > scroll.ViewportHeight * 0.6) GlideTo(glide,scroll.VerticalOffset + at - 16);
    }
    void ShowInside(FrameworkElement part) {
        ScrollViewer view = null;
        for (var up = Above(part); up != null && view == null; up = Above(up)) view = up as ScrollViewer;
        var glide = view == null ? null : view.GetValue(GliderProperty) as Glider;
        if (glide == null) return;
        view.UpdateLayout();
        double top = part.TranslatePoint(new Point(),view).Y, by = Math.Min(top - 12,top + part.ActualHeight + 12 - view.ViewportHeight);
        if (by > 0) GlideTo(glide,view.VerticalOffset + by);
    }
    static void StopGlide(Glider glide) {
        if (!glide.Running) return;
        glide.Running = false;
        CompositionTarget.Rendering -= glide.Step;
    }
    static void GlideStep(Glider glide) {
        var view = glide.View;
        if (!view.IsLoaded || (glide.Set >= 0 && Math.Abs(view.VerticalOffset - glide.Set) > 2)) { StopGlide(glide); return; }
        double elapsed = Math.Min(50,glide.Clock.Elapsed.TotalMilliseconds);
        glide.Clock.Restart();
        double now = view.VerticalOffset, gap = glide.Target - now;
        double next = Math.Abs(gap) < 0.75 ? glide.Target : now + gap * (1 - Math.Exp(-elapsed / 70.0));
        view.ScrollToVerticalOffset(next);
        glide.Set = Math.Max(0,Math.Min(view.ScrollableHeight,next));
        if (next == glide.Target) StopGlide(glide);
    }
    static bool InnerTakes(DependencyObject from,ScrollViewer outer,bool up) {
        for (var node = from; node != null && node != outer; node = Above(node)) {
            var inner = node as ScrollViewer;
            if (inner != null && inner.ScrollableHeight > 0 && (up ? inner.VerticalOffset > 0 : inner.VerticalOffset < inner.ScrollableHeight - 0.5)) return true;
            var combo = node as ComboBox;
            if (combo != null && combo.IsDropDownOpen) return true;
        }
        return false;
    }
    static DependencyObject Above(DependencyObject node) {
        return node is Visual || node is System.Windows.Media.Media3D.Visual3D ? VisualTreeHelper.GetParent(node) : LogicalTreeHelper.GetParent(node);
    }
    bool PageKeys(KeyEventArgs e) {
        if (e.Key != Key.PageUp && e.Key != Key.PageDown && e.Key != Key.Home && e.Key != Key.End) return false;
        if ((Keyboard.Modifiers & (ModifierKeys.Alt | ModifierKeys.Shift)) != 0) return false;
        var scroll = pageScroll;
        if (scroll == null || !scroll.IsVisible || overlay == null || overlay.Children.Count > 0) return false;
        var focused = Keyboard.FocusedElement as DependencyObject;
        if (TypingIn(focused) || KeysOwned(focused,scroll)) return false;
        var glide = scroll.GetValue(GliderProperty) as Glider;
        if (glide == null) return false;
        double from = glide.Running ? glide.Target : scroll.VerticalOffset, page = Math.Max(48,scroll.ViewportHeight - 48);
        GlideTo(glide,e.Key == Key.Home ? 0 : e.Key == Key.End ? scroll.ScrollableHeight : from + (e.Key == Key.PageDown ? page : -page));
        return true;
    }
    internal const int ListRows = 6;
    void ListMore(ListBox list,int rows = ListRows) {
        bool all = false;
        Button more = null;
        Action shape = null;
        shape = delegate {
            int count = list.Items.Count;
            if (list.SelectedIndex >= rows) all = true;
            for (int i = 0; i < count; i++) {
                var item = list.Items[i] as UIElement;
                if (item != null) item.Visibility = all || i < rows ? Visibility.Visible : Visibility.Collapsed;
            }
            var host = list.Parent as Panel;
            if (more == null && host != null && count > rows) {
                more = new Button { Style = S("LinkStyle"), HorizontalAlignment = HorizontalAlignment.Left, Margin = new Thickness(-8,6,0,-6) };
                more.Click += delegate { all = !all; shape(); };
                host.Children.Insert(host.Children.IndexOf(list) + 1,more);
            }
            if (more == null) return;
            more.Visibility = count > rows && list.Visibility == Visibility.Visible ? Visibility.Visible : Visibility.Collapsed;
            more.Content = all ? T("listShowFewer") : T("listShowAll",Grouped(count));
            AutomationProperties.SetName(more,(string)more.Content);
        };
        ((System.Collections.Specialized.INotifyCollectionChanged)list.Items).CollectionChanged += delegate { shape(); };
        list.Loaded += delegate { shape(); };
        list.IsVisibleChanged += delegate { if (more != null) shape(); };
        list.SelectionChanged += delegate { if (!all && list.SelectedIndex >= rows) shape(); };
    }
    static bool KeysOwned(DependencyObject focused,ScrollViewer page) {
        for (var node = focused; node != null && node != page; node = Above(node)) {
            if (node is ListBox || node is ComboBox || node is Slider || node is StepControl) return true;
            var inner = node as ScrollViewer;
            if (inner != null && inner.ScrollableHeight > 0) return true;
        }
        return false;
    }
}
}
