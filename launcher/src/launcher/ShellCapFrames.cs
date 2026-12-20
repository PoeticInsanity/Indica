// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Linq;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    FrameworkElement capFramesRow;
    void CapFramesRow(Panel card,GraphicsSettings g,bool edit) {
        capFramesRow = null;
        if (!CapFrames.Offered()) return;
        string variable = Environment.GetEnvironmentVariable(CapFrames.Env);
        string forced = CapFrames.Lock(variable,M("menu.status.forced"));
        string name = M(CapFrames.MenuKey);
        capFramesRow = Opt(card,name,When(CapFrames.Field),M(CapFrames.MenuKey + ".help"),Segmented(name,
            new[]{M(CapFrames.ChoiceKeys[0]),M(CapFrames.ChoiceKeys[1])},CapFrames.Effective(g) ? 0 : 1,i => {
                CapFrames.Set(g,i == 0); SaveGraphics(g);
                if (!demo && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"The frame-rate limit counts the " + GraphicsSettings.CapFramesWords[i] + " frames, chosen by the player");
            },edit && forced == null),LockNote(forced));
    }
    void FrameLimitRows(Panel card,GraphicsSettings g,bool edit) {
        string vrr = M("menu.vrr_cap");
        Opt(card,vrr,When("frame_rate_vrr"),M("menu.vrr_cap.help"),Switch(vrr,g.FrameRateVrr,edit,v => { g.FrameRateVrr = v; SaveGraphics(g); }));
        string background = M("menu.background_cap");
        var caps = GraphicsSettings.BackgroundCaps;
        Opt(card,background,When("background_frame_cap"),M("menu.background_cap.help"),Segmented(background,
            caps.Select(fps => fps == 0 ? M("off") : GameMenu.Format(M("menu.background_cap.fps"),fps.ToString(locale.Culture))).ToArray(),
            Math.Max(0,Array.IndexOf(caps,g.BackgroundCap)),i => { g.BackgroundCap = caps[i]; SaveGraphics(g); },edit));
    }
    TextBlock RateSeriesNote(GraphicsSettings g,bool displayed) {
        string series = CapFrames.Series(locale.Code,M("menu.cap_frames.series"),g.MenuFrameRate,g.FrameGeneration,displayed);
        if (series == null) return null;
        var note = Text(series,13,P("Muted")); note.Margin = new Thickness(0,6,0,0); note.TextWrapping = TextWrapping.Wrap;
        return note;
    }
}
}
