// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    static bool? KeyboardMouseOverride(string value) {
        switch ((value ?? "").Trim().ToLowerInvariant()) {
            case "1": case "true": case "yes": case "on": return true;
            case "0": case "false": case "no": case "off": return false;
            default: return null;
        }
    }
}
}
