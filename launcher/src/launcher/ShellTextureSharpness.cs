// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal const string TextureSharpnessVariable = "COROQ_SECOND_LOD_BIAS";

    internal static string TextureSharpnessForced(string value) {
        if (value == null) return null;
        string word = value.Trim();
        if (word == "0") return "off";
        if (word == "1") return "sharp";
        return GraphicsSettings.TextureSharpnesses.FirstOrDefault(w => w.Equals(word,StringComparison.OrdinalIgnoreCase));
    }
    internal string[] TextureSharpnessChoices() {
        return GraphicsSettings.TextureSharpnesses.Select(w => M(w == "off" ? "off" : "menu.texture_sharpness." + w)).ToArray();
    }
}
}
