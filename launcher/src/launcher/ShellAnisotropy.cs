// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Linq;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal const string AnisotropyVariable = "COROQ_ANISOTROPY";

    internal static string AnisotropyForced(string value) {
        if (value == null) return null;
        string word = value.Trim();
        if (word == "0") return GraphicsSettings.Anisotropies[0];
        return GraphicsSettings.Anisotropies.FirstOrDefault(w => w.Equals(word,StringComparison.OrdinalIgnoreCase));
    }
    internal string[] AnisotropyChoices() {
        return GraphicsSettings.Anisotropies.Select((w,i) => i == 0 ? M("menu.anisotropy.auto") : w + "\u00D7").ToArray();
    }
}
}
