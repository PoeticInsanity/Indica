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
    Display GameMonitor(GraphicsSettings g) {
        return ChosenMonitor(g) ?? Monitors().FirstOrDefault();
    }
    Display ChosenMonitor(GraphicsSettings g) {
        return Displays.Chosen(Monitors(),g.DisplayValue("monitor") as string,g.DisplayValue("monitor_id") as string);
    }
    static void ChooseMonitor(GraphicsSettings g,Display chosen) {
        g.SetDisplay("monitor",chosen.Primary ? null : chosen.Device);
        g.SetDisplay("monitor_id",chosen.Primary || Displays.Model(chosen.Id) == null ? null : chosen.Id);
    }
    internal static bool KnowMonitor(GraphicsSettings g,Func<IList<Display>> read) {
        string number = g.DisplayValue("monitor") as string;
        if (number == null || g.DisplayValue("monitor_id") != null || g.ReadOnly || !Displays.Identity) return false;
        var chosen = Displays.Chosen(read(),number,null);
        if (chosen == null || Displays.Model(chosen.Id) == null) return false;
        g.SetDisplay("monitor_id",chosen.Id);
        return true;
    }
}
}
