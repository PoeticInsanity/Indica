// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    FrameworkElement ModsTab(GameEntry g) {
        var body = new StackPanel();
        ModsTab(body,g);
        return TabView(TabKey(g,"mods"),body);
    }
}
}
