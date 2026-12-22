// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System.Collections.Generic;
using System.Windows;

namespace Coroq {
internal sealed partial class Shell {
    string PresetName(GameEntry g) {
        var s = GraphicsFor(g); var tuned = Tuned; string goal = GoalOf(g);
        if (tuned == null || !GraphicsGoal.Offered) return GoalName(goal);
        if (BuiltInPresets.Offered && BuiltInPresets.Ps5ProShown(s,tuned,NextConsoleOf(s.ConsoleRequest,g.console,prefs.console))) return BuiltInPresets.Ps5ProName;
        return GraphicsGoal.Shown(tuned,goal,s,g,prefs) == GraphicsGoal.Custom ? T("custom") : GoalName(goal);
    }
    string PresetLine(GameEntry g) {
        var s = GraphicsFor(g);
        var parts = new List<string> { s.Upscaler == "off" ? T("gameDefault") : s.Upscaler.ToUpperInvariant() + " " + ModeName(s.Upscaler,s.DlssMode) };
        if (s.FrameGeneration != null && s.FrameGeneration != "off") parts.Add(M("panel.frame_generation") + " " + (s.FrameGeneration == "dynamic" ? T("fgDynamic") : "×" + FrameGen.Multiplier(s.FrameGeneration)));
        return string.Join(", ",parts);
    }
    void OpenPresets(FrameworkElement anchor,GameEntry g) { OpenTab(g,"settings"); }
}
}
