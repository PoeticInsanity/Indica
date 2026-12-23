// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;

namespace Coroq {
internal static class SecondPress {
    const double Reach = 8;
    const int LongestRepeatDelay = 1200;
    internal static readonly int Within = System.Windows.Forms.SystemInformation.DoubleClickTime;
    static bool any;
    static Type kind;
    static string name;
    static int pressed, entered;
    static Point place;

    internal static void Watch(Window window) {
        window.PreviewMouseLeftButtonDown += (s,e) => {
            var list = e.OriginalSource as ComboBox;
            if (list != null && list.IsDropDownOpen) Forget();
            else if (Stray(e.OriginalSource as DependencyObject,e.Timestamp,window.PointToScreen(e.GetPosition(window)))) e.Handled = true;
        };
        window.PreviewKeyDown += (s,e) => { if (e.Key == Key.Enter && Held(e) && !Writes(Keyboard.FocusedElement)) e.Handled = true; };
    }
    internal static void Forget() { any = false; }
    static bool Stray(DependencyObject under,int time,Point at) {
        var taker = TakerOf(under);
        var now = taker == null ? null : taker.GetType();
        string called = taker == null ? "" : AutomationProperties.GetName(taker) ?? "";
        int since = unchecked(time - pressed);
        bool again = any && since >= 0 && since <= Within && Math.Abs(at.X - place.X) <= Reach && Math.Abs(at.Y - place.Y) <= Reach;
        if (again && (now != kind || called != name)) return true;
        any = true; kind = now; name = called; pressed = time; place = at;
        return false;
    }
    static bool Held(KeyEventArgs e) {
        int since = unchecked(e.Timestamp - entered); entered = e.Timestamp;
        return e.IsRepeat && since >= 0 && since <= LongestRepeatDelay;
    }
    static bool Writes(IInputElement focused) { var text = focused as TextBox; return text != null && text.AcceptsReturn; }
    static DependencyObject TakerOf(DependencyObject under) {
        for (var node = under; node != null; node = node is Visual || node is System.Windows.Media.Media3D.Visual3D ? VisualTreeHelper.GetParent(node) : LogicalTreeHelper.GetParent(node)) {
            if (!(node is ButtonBase || node is ListBoxItem || node is ComboBox || node is RangeBase || node is TextBoxBase)) continue;
            var whole = ((FrameworkElement)node).TemplatedParent;
            return whole is ComboBox || whole is RangeBase ? whole : node;
        }
        return null;
    }
}
}
