// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Windows.Controls;

namespace Coroq {
internal static class PrepOverlay {
    internal const string Field = "prep_overlay";
    internal const string Variable = "COROQ_PREP_OVERLAY";

    internal static int? Forced {
        get {
            switch ((Environment.GetEnvironmentVariable(Variable) ?? "").Trim()) {
                case "badge": return 0;
                case "fullscreen": return 1;
                default: return null;
            }
        }
    }

    internal static int Read(string home) {
        return OverlayKey.Field(home,Field,true) == "\"fullscreen\"" ? 1 : 0;
    }

    internal static string Value(int index) {
        switch (index) {
            case 0: return "\"badge\"";
            case 1: return "\"fullscreen\"";
            default: throw new ArgumentOutOfRangeException("index");
        }
    }
}

internal sealed partial class Shell {
}
}
