// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System.Collections.Generic;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    static IEnumerable<T> LogicalAll<T>(object node) where T : class {
        var mine = node as T;
        if (mine != null) yield return mine;
        var d = node as DependencyObject;
        if (d == null) yield break;
        foreach (var child in LogicalTreeHelper.GetChildren(d))
            foreach (var found in LogicalAll<T>(child)) yield return found;
    }
    static IEnumerable<DependencyObject> Logical(DependencyObject node) {
        foreach (object child in LogicalTreeHelper.GetChildren(node)) {
            var d = child as DependencyObject;
            if (d == null) continue;
            yield return d;
            foreach (var deeper in Logical(d)) yield return deeper;
        }
    }
    static IEnumerable<T> Below<T>(DependencyObject node) where T : DependencyObject {
        for (int i = 0; i < VisualTreeHelper.GetChildrenCount(node); i++) {
            var child = VisualTreeHelper.GetChild(node,i);
            var hit = child as T;
            if (hit != null) yield return hit;
            foreach (var deeper in Below<T>(child)) yield return deeper;
        }
    }
    static string NameOf(DependencyObject d) { return AutomationProperties.GetName(d) ?? ""; }
}
}
