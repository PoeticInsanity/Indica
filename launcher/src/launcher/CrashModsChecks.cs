// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal static void CrashWithoutModsChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("crashWithoutMods: " + what); };
        need(CrashRules.WithoutModsFirst(true,false,true) && !CrashRules.WithoutModsFirst(false,false,true) && !CrashRules.WithoutModsFirst(true,true,true)
            && !CrashRules.WithoutModsFirst(true,false,false),"offered first only after a crash with mods, of a game, that the PC can run");
        var noted = new Crash();
        noted.NoteMods(true); noted.NoteMods(true);
        need(noted.ModsLoaded && noted.Hints.Count(h => h == CrashRules.ModsHint) == 1,"the hint noted once");
        var plain = new Crash();
        plain.NoteMods(false);
        need(!plain.ModsLoaded && plain.Hints.Count == 0,"no mods: no hint");
        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            need(l.T("playWithoutMods") != l.T("relaunch") && !String.IsNullOrWhiteSpace(l.T("crashHint_mods")),code + ": the button and the hint");
        }
        foreach (string code in new[]{ "en", "fr" }) {
            var p = new Preferences { onboarded = true, language = code };
            var shell = new Shell(home,p,true);
            shell.hardware = Hardware.Sample();
            var game = p.library[0];
            shell.current = game;
            Func<bool,List<Button>> shown = mods => {
                int under = shell.overlay.Children.Count;
                var crash = new Crash { Game = game, Code = 1, EngineCode = 4, Cause = "crash", Summary = "the game crashed", Duration = TimeSpan.FromMinutes(3), Detail = "a line" };
                crash.NoteMods(mods);
                shell.ShowReport(crash);
                need(shell.overlay.Children.Count == under + 1,code + ": the report shown");
                var dialog = shell.overlay.Children[under];
                var buttons = LogicalAll<Button>(dialog).ToList();
                var words = LogicalAll<TextBlock>(dialog).Select(t => t.Text).ToList();
                need(words.Contains(shell.T("crashHint_mods")) == mods,code + ": the hint " + (mods ? "shown" : "absent"));
                shell.overlay.Children.Remove(dialog);
                return buttons;
            };
            var with = shown(true);
            Func<List<Button>,string> main = buttons => String.Join(",",buttons.Where(b => b.Style == shell.S("Primary")).Select(NameOf));
            need(main(with) == shell.T("playWithoutMods") && !with.Any(b => NameOf(b) == shell.T("relaunch")),code + ": with mods, Play once without mods the main action (" + main(with) + ")");
            var without = shown(false);
            need(main(without) == shell.T("relaunch") && !without.Any(b => NameOf(b) == shell.T("playWithoutMods")),code + ": without mods, Play again the main action (" + main(without) + ")");
        }
        Console.WriteLine("crashWithoutMods: after a stop with mods, Play once without mods is the main action, with its hint; without mods, Play again; nine languages");
    }
}
}
