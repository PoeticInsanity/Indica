// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static readonly string[] FrameWarpKeys = {"frame_warp","frame_warp_reach","frame_warp_edges"};

    internal string FrameWarpReachText(int tenths) { return (tenths / 10.0).ToString("0.#",locale.Culture) + "\u00B0"; }
    internal string[] FrameWarpEdgeChoices() { return GraphicsSettings.FrameWarpEdgeFills.Select(w => M("menu.frame_warp_edges." + w)).ToArray(); }
}
}
