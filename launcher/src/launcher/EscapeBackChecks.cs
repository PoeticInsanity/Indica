// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Windows.Input;

namespace Coroq {
internal sealed partial class Shell {
    internal static void EscapeBackChecks(string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("escapeBack: " + what); };
        UiContext();
        bool still = Motion.Still; Motion.Still = true;
        var shell = KitWindow(home,"en");
        try {
            foreach (string page in new[]{"details","settings","news","help","setup"}) {
                shell.Go(page,page == "details" ? shell.prefs.library[0] : null); Settle();
                need(shell.page == page,page + ": not opened");
                shell.Ask("Title","Body","Go",delegate {}); Settle();
                PressKey(shell,Key.Escape);
                need(shell.page == page && shell.pageHeld == 0,page + ": Escape closes the question first");
                PressKey(shell,Key.Escape);
                need(shell.page == "library",page + ": Escape stays on " + shell.page);
            }
            PressKey(shell,Key.Escape);
            need(shell.page == "library","the library stays");
            shell.playing = shell.working = true;
            foreach (var pair in new[]{ Tuple.Create(Key.D2,"news"), Tuple.Create(Key.D3,"help"), Tuple.Create(Key.D4,"settings"), Tuple.Create(Key.D1,"library") })
                need(ShortcutOf(pair.Item1,ModifierKeys.Control,false) == "page:" + pair.Item2 && !shell.Locked,"Ctrl and a number during a game: " + pair.Item2);
            shell.playing = shell.working = false;
        } finally { shell.playing = shell.working = false; shell.Close(); Motion.Still = still; }
        Console.WriteLine("escapeBack: Escape closes what is open, then goes back to the library from every page, as the controller does");
    }
}
}
