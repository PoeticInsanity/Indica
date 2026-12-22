// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System.Collections.Generic;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal static class ScreenEffects {
    internal static readonly string[] Fields = {
        "vignette","depth_of_field","heat_haze","dark_edges","aim_vignette","speed_vignette","film_grain","lens_flares"
    };
    internal static string MenuKey(string field) { return "menu." + field; }
    internal static bool Kept(GraphicsSettings g,string field) { object v = g.Field(field); return !(v is bool) || (bool)v; }
    internal static void Set(GraphicsSettings g,string field,bool kept) { g.SetField(field,kept ? null : (object)false); }
}

internal sealed partial class Shell {
    const string ScreenEffectsShot = "details-settings-effects";
}
}
