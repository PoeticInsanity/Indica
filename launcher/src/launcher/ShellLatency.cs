// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    string LatencyMaker() {
        return LowLatency.Maker(LowLatency.OneRow,SettingsGpu,LatencyCapabilities());
    }
    Dictionary<string,object> LatencyCapabilities() {
        return CapabilitiesStale() ? null : EngineCapabilities();
    }
    static bool LatencyByXess(string maker,GraphicsSettings g,FrameGen made) {
        return maker == LowLatency.Xell && (ReflexOffer.XessNext(g.FrameGenerator) || XessGenerates(g,made));
    }
    int LatencyAt(string maker,GraphicsSettings g,FrameGen made) {
        return LowLatency.Shown(maker,g.Reflex,g.AntiLag,g.VendorLatency || LatencyByXess(maker,g,made),Environment.GetEnvironmentVariable);
    }
    string LatencyLock(string maker) {
        return LowLatency.Lock(maker,LatencyCapabilities(),AntiLagReporting,Environment.GetEnvironmentVariable,M,k => T(k));
    }
}
}
