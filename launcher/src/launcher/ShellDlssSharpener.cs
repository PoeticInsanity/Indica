// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Linq;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal const string SharpenModeVariable = "COROQ_SHARPEN_MODE";

    internal static string DlssSharpenerForced(string value) {
        if (value == null) return null;
        string word = value.Trim();
        if (word == "0") return GraphicsSettings.DlssSharpeners[0];
        return GraphicsSettings.DlssSharpeners.FirstOrDefault(w => w.Equals(word,StringComparison.OrdinalIgnoreCase));
    }
}
}
