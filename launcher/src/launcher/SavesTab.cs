// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    FrameworkElement SavesTab(GameEntry g) {
        var body = new Columns { MinColumn = 440 };
        ForeignCard(body);
        ForeignStale();
        bool history = Product.Enabled("COROQ_SAVE_HISTORY");
        if (demo || history) { SaveFilesCard(body); Saves(body); }
        if (demo || (history && Product.Enabled("COROQ_LAUNCHER_STORAGE"))) { StartPointsCard(body); ProfilesCard(body); }
        PhotosCard(body);
        ScreenshotsCard(body);
        return TabView(TabKey(g,"saves"),body);
    }
    FrameworkElement ModsTab(GameEntry g) {
        var body = new StackPanel();
        ModsTab(body,g);
        return TabView(TabKey(g,"mods"),body);
    }
}
}
