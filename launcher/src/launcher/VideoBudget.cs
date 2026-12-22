// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Globalization;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;

namespace Coroq {
internal static class VideoBudget {
    internal static bool Wide { get { return Environment.GetEnvironmentVariable("COROQ_VRAM_WIDE_LIMITS") != "0"; } }
    internal const int Minimum = 2048;

    internal static bool Accepts(long mib) {
        return Wide ? mib == 0 || (mib >= Minimum && mib <= Int32.MaxValue)
            : GameMenu.Limits.Any(n => n == mib);
    }

    internal static int Capacity(Gpu gpu) {
        return gpu == null ? 0 : (int)Math.Min(Int32.MaxValue,Math.Max(0,gpu.vram >> 20));
    }

    internal static int[] Steps(int capacity) {
        int gib = capacity / 1024;
        var list = GameMenu.Limits.Where(n => n <= capacity).ToList();
        for (int n = 18; n <= gib; n += 2) list.Add(n * 1024);
        return list.ToArray();
    }

    internal static bool TryMib(string text,int capacity,out int mib) {
        string digits = (text ?? "").Trim();
        return Int32.TryParse(digits,NumberStyles.None,CultureInfo.InvariantCulture,out mib)
            && mib >= Minimum && mib <= capacity && digits.All(c => c >= '0' && c <= '9');
    }
}

internal sealed partial class Shell {
}
}
