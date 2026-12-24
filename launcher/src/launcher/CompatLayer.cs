// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Linq;

namespace Coroq {
internal static class CompatLayer {
    internal const string Name = "__COMPAT_LAYER", Switch = "COROQ_COMPAT_LAYER";
    static readonly char[] Marks = { '~', '!', '#', '$' };
    static readonly string[] Versions = { "WIN", "VISTA", "NT4" };

    internal static string Kept(string layers) {
        if (layers == null) return null;
        var said = layers.Split(new[]{ ' ' },StringSplitOptions.RemoveEmptyEntries);
        var kept = said.Where(l => !Versions.Any(v => l.TrimStart(Marks).StartsWith(v,StringComparison.OrdinalIgnoreCase))).ToArray();
        return kept.Length == said.Length ? layers : kept.Any(l => l.Trim(Marks).Length > 0) ? String.Join(" ",kept) : null;
    }

    internal static string Drop() {
        string layers = Environment.GetEnvironmentVariable(Name), kept = Kept(layers);
        if (kept == layers || !Product.Enabled(Switch)) return null;
        Environment.SetEnvironmentVariable(Name,kept);
        return layers;
    }
}
}
