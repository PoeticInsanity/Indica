// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    List<Display> displays;
    List<Display> Monitors() { return displays ?? (displays = demo ? Displays.Sample() : Displays.Read()); }
    bool WideDisplay { get { var primary = Monitors().FirstOrDefault(m => m.Primary); return primary != null && primary.Wide; } }
    Display GameMonitor(GraphicsSettings g) {
        var monitors = Monitors(); string device = g.DisplayValue("monitor") as string;
        return monitors.FirstOrDefault(m => m.Device == device) ?? monitors.FirstOrDefault();
    }

    static bool ShapeOnMain(Display screen,string shape) {
        return Product.Enabled("COROQ_SHAPE_ROW_MAIN") && ((screen != null && screen.Wide) || shape != "16:9");
    }
}
}
