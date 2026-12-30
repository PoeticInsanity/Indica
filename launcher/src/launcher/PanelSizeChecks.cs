// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Linq;

namespace Coroq {
internal static partial class GameMenu {
    internal static void PanelSizeChecks() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("panelSize: " + what); };
        need(ScaleOf(null) == 100 && ScaleOf("100") == 100 && ScaleOf("125%") == 125 && ScaleOf("\"150\"") == 150 && ScaleOf("1.5") == 100 && ScaleOf("large") == 100,"the scale's words");
        need(ScaleOf("300") == 200 && ScaleOf("10") == 50 && ScaleOf("88") == 100 && ScaleOf("87") == 75 && ScaleOf("112") == 100 && ScaleOf("113") == 125,"the scale's bounds and steps");
        need(Scales.SequenceEqual(new[]{50,75,100,125,150,175,200}) && BenchSizes.SequenceEqual(new[]{"compact","full"})
            && BenchPositions.SequenceEqual(new[]{"top-left","top-right","bottom-left","bottom-right","top-center","bottom-center"}),"the engine's words");
        foreach (string code in Locale.Codes)
            foreach (string key in new[]{"panel.scale","panel.help.scale","panel.bench_size","panel.bench_sizes.0","panel.bench_sizes.1","panel.help.bench_size",
                                         "panel.bench_position","panel.centers.0","panel.centers.1"})
                need(!String.IsNullOrEmpty(Tr(code,key)) && Tr(code,key) != key,key + " in " + code);
        Console.WriteLine("panelSize: the scale as the engine reads it, the benchmark panel's places and sizes, the rows' words in every language");
    }
}
}
