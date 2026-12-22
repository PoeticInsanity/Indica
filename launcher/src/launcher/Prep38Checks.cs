// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;
using System.Windows;

namespace Coroq {
internal sealed partial class Shell {
    internal static void Prep38Checks(string root) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("prep38: " + what); };
        string home = Path.Combine(root,"prep38"); Directory.CreateDirectory(home);
        var p = new Preferences { onboarded = true, language = "en" };
        var shell = new Shell(home,p,true);
        Demo.Fill(p);
        shell.current = p.library[1];
        need(shell.ShadersOf(shell.current).Phase == ShaderPhase.ToPrepare && LogicalAll<FrameworkElement>(shell.OverviewTab(shell.current)).Any(e => NameOf(e) == shell.T("warmMode")),"the intensity on the game's shaders");
        shell.page = "settings"; shell.section = "storage"; shell.RenderPage(false);
        var settings = LogicalTexts(shell.stage).ToList();
        int group = settings.IndexOf(shell.T("warmup")), threads = settings.IndexOf(shell.T("warmMode")), caches = settings.IndexOf(shell.T("shadersCache"));
        need(group >= 0 && threads > group && caches > threads,"the group Preparation holds the intensity, above the caches (" + group + "," + threads + "," + caches + ")");
        Console.WriteLine("prep38: the preparation's intensity on the game's shaders and in its own group in Settings, above the caches");
    }
}
}
