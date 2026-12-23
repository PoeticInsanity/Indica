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
        if (LowLatency.Beside(maker)) return LowLatency.ShownBeside(maker,g.Reflex,g.VendorLatency,Environment.GetEnvironmentVariable);
        return LowLatency.Shown(maker,g.Reflex,g.AntiLag,g.VendorLatency || LatencyByXess(maker,g,made),Environment.GetEnvironmentVariable);
    }
    static bool FramesKeepOurs(GraphicsSettings g,FrameGen made) {
        return g.FrameGeneration != "off" && LowLatency.WithGeneratedFrames && !XessGenerates(g,made) && made.Available[made.Generator(g.FrameGeneration,g.FrameGenerator)];
    }
    string LatencyLock(string maker) {
        return LowLatency.Lock(maker,LatencyCapabilities(),AntiLagReporting,Environment.GetEnvironmentVariable,M,k => T(k));
    }
    bool MakersNext(RowsNow n,string maker,int at) {
        bool started = playing && playGame == n.Game && launchedNext != null && NextLaunch.On(launchedNext,"vendor_latency");
        return at != 0 && (at == 2) != started && !LowLatency.Fixed(maker,Environment.GetEnvironmentVariable);
    }
    SettingRow OwnLatencyLine(RowsNow n,string maker) {
        var g = n.G; int at = LatencyAt(maker,g,n.Made);
        string makers = LatencyLock(maker), own = LowLatency.OwnLock(maker,Environment.GetEnvironmentVariable,M);
        var row = Line(n,"reflex",M(LowLatency.NameKey(LowLatency.Own)),M("menu.latency.help"),EffectOf("reflex")).Locked(MenuLock(Setting("reflex")))
            .Named(new[]{M("off"),LowLatency.OwnName,M(LowLatency.NameKey(maker))},at,i => { LowLatency.ChooseBeside(g,maker,i); SaveGraphics(g); },1).Without(new[]{null,own,makers});
        if (MakersNext(n,maker,at)) row.When = SettingRow.Next;
        string sample = LowLatency.Sample(maker,LatencyCapabilities(),AntiLagReporting,M);
        if (sample != null) row.Fact(M("menu.antilag.sample"),sample);
        if (at == 2) row.Note(makers);
        if (at == 0 && FramesKeepOurs(g,n.Made)) row.Note(M("menu.latency.with_fg"));
        if ((maker != LowLatency.Xell || at != 2) && XessGenerates(g,n.Made)) row.Note(M("menu.xell.with_xess"));
        return row;
    }
}
}
