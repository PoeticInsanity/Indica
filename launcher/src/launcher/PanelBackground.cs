// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Globalization;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Threading;

namespace Coroq {
internal static class PanelBackground {
    internal static bool Enabled { get { return Environment.GetEnvironmentVariable("COROQ_SIMPLE_BACKGROUND") != "0"; } }
    internal static int Minimum { get { return Enabled ? 0 : 40; } }

    internal static int Opacity(string text) {
        int value;
        if (!Int32.TryParse((text ?? "").TrimEnd('%'),NumberStyles.Integer,CultureInfo.InvariantCulture,out value)) return 88;
        return Math.Max(Minimum,Math.Min(100,value));
    }

    internal static bool Visible(string home) {
        return !Enabled || GameMenu.Truthy(OverlayKey.Field(home,"simple_background"),true);
    }
    internal const int Step = 5;
}
}
