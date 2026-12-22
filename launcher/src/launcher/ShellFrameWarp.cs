// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal static readonly string[] FrameWarpKeys = {"frame_warp","frame_warp_reach","frame_warp_edges"};
    internal static readonly Dictionary<string,string> FrameWarpLabels = new Dictionary<string,string> {
        {"frame_warp","menu.frame_warp"}, {"frame_warp_reach","menu.frame_warp_reach"}, {"frame_warp_edges","menu.frame_warp_edges"} };

    internal string FrameWarpReachText(int tenths) { return (tenths / 10.0).ToString("0.0",locale.Culture) + "\u00B0"; }
    internal string[] FrameWarpEdgeChoices() { return GraphicsSettings.FrameWarpEdgeFills.Select(w => M("menu.frame_warp_edges." + w)).ToArray(); }
    string FrameWarpWhyNot(bool nvidia,Dictionary<string,object> caps) {
        if (!nvidia) return Capital(M("panel.not_nvidia"));
        if (ReflexRefused(caps)) return T("fgNotOffered");
        return AdapterSettings.Enabled && !AdapterSettings.Rtx(SettingsGpu,caps) ? M("panel.rtx_only") : null;
    }
}
}
