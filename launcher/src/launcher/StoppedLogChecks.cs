// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal static void StoppedLogChecks(string root) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("stoppedLog: " + what); };
        string home = Directory.CreateDirectory(Path.Combine(root,"stopped-log")).FullName, log = Path.Combine(home,"session.log");
        File.WriteAllLines(log,Enumerable.Range(1,300).Select(n => "2026-12-25T09:08:26.293Z  info   line " + n + ": " + new string('x',40 + n % 7 * 60)).ToArray());
        foreach (bool open in new[]{ true,false }) {
            var shell = ShellIn(home,new Preferences { onboarded = true, language = "en", updateChecks = false, expandSections = open });
            shell.hardware = Hardware.Sample();
            shell.BuildStopped(new Crash { Code = 1, EngineCode = unchecked((int)0xC0000409), Cause = "crash", Summary = "the game ended at once", Duration = TimeSpan.FromMinutes(10), Log = log });
            var box = LogicalAll<TextBox>(shell.overlay).Single(b => b.IsReadOnly);
            need(box.Text.Contains("line 300: ") && box.Text.Split('\n').Length == LogLines && !box.Text.Contains("line 260: "),"the last " + LogLines + " lines");
            var view = new Size(1280,900);
            Action lay = delegate { for (int pass = 0; pass < 3; pass++) { shell.overlay.Measure(view); shell.overlay.Arrange(new Rect(view)); shell.overlay.UpdateLayout(); } };
            lay();
            if (!open) {
                need(box.ActualHeight == 0,"the details are open before anyone asks");
                for (DependencyObject at = box; at != null; at = LogicalTreeHelper.GetParent(at)) {
                    var part = at as FrameworkElement;
                    if (part != null && part.Visibility == Visibility.Collapsed) part.Visibility = Visibility.Visible;
                }
                lay();
            }
            need(box.ActualHeight > 100 && box.ActualHeight <= box.MaxHeight,"the height of the log, " + box.ActualHeight);
            need(box.ExtentHeight > box.ViewportHeight && box.VerticalOffset + box.ViewportHeight >= box.ExtentHeight - 1,
                "the end of the log is out of sight: " + box.VerticalOffset + " + " + box.ViewportHeight + " of " + box.ExtentHeight);
        }
        var steam = ShellIn(home,new Preferences { onboarded = true, language = "en", updateChecks = false });
        need(!steam.ClosesAfterPlay(false,false),"a launcher opened by the player stays after a game");
        steam.closeAfterPlay = true;
        need(!steam.ClosesAfterPlay(false,true) && steam.closeAfterPlay,"opened by Steam's shortcut, it waits for the preparation");
        need(steam.ClosesAfterPlay(false,false) && !steam.closeAfterPlay,"then it closes, once");
        steam.closeAfterPlay = true;
        need(!steam.ClosesAfterPlay(true,true) && !steam.closeAfterPlay,"after a stop it stays with its card, also when a preparation ends behind it");
        int again = 0;
        steam.PlayAgain(delegate { again++; });
        need(again == 1 && !steam.ClosesAfterPlay(false,false),"opened by the player, it stays after a game started again from the card");
        steam.fromSteam = true;
        steam.PlayAgain(delegate { again++; });
        need(again == 2 && steam.ClosesAfterPlay(false,false),"opened by Steam's shortcut, it closes after a game started again from the card");
        Console.WriteLine("stoppedLog: the card of a stop shows the end of the session's log, its last " + LogLines + " lines within reach, with the details open or opened later, and stays when Steam's shortcut started the game");
    }
}
}
