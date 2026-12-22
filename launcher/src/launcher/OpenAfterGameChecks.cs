// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Controls;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    static void PlayUntil(Shell shell,ManualResetEvent over,Action ended) {
        shell.playing = true; shell.playGame = shell.current;
        shell.Work(() => Task.Run(() => over.WaitOne()),null,delegate { shell.EndSessionView(false); },ended,null,true);
    }
    static bool InItsLanguage(Shell shell) { return LogicalTexts(shell.layout).Contains(shell.T("railGames")); }
    internal static void OpenAfterGameChecks(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("openAfterGame: " + what); };
        UiContext();
        bool still = Motion.Still; Motion.Still = true;
        try {
            var shell = new Shell(root,new Preferences { onboarded = true, language = "en", lastVersion = Product.Version, whatsNewSeen = Product.Version },false);
            var g = new GameEntry { path = @"D:\Games\Stand-in\title.exe", title = "Stand-in" };
            shell.prefs.library = new List<GameEntry> { g }; shell.current = g; shell.page = "details"; shell.Draw();
            using (var over = new ManualResetEvent(false)) {
                bool ended = false;
                PlayUntil(shell,over,delegate { ended = true; });
                shell.RenderPage(false);
                shell.BuildReport(null,Diagnostics.Parts.Names.ToDictionary(n => n,n => n == "system" ? 1 : 0),true);
                var words = LogicalAll<TextBox>(shell.overlay).First(b => !b.IsReadOnly); words.Text = "The sky turns black after the bridge";
                var warning = shell.Toast(shell.T("checkGpu"),shell.T("gpuFallback"),"error",null,true);
                var sheet = shell.overlay.Children[0]; var page = shell.stage.Children[0]; var rail = shell.layout.Children[0];
                shell.locale = new Locale("de"); shell.DrawSoon();
                need(shell.drawOwed && shell.overlay.Children.Contains(sheet),"a language chosen in the game closes the open report");
                over.Set(); PumpUntil(() => ended,20000,"the end of the session");
                need(shell.overlay.Children.Contains(sheet) && LogicalAll<TextBox>(shell.overlay).Contains(words) && words.Text.Length > 0 && shell.pageHeld == 1,"what the player types in the report goes with the game");
                need(shell.toastHost.Children.Contains(warning),"the warning about the card goes with the game");
                need(shell.stage.Children[0] != page && shell.layout.Children[0] != rail && !shell.playing,"the page and the rail keep the state of the game");
                shell.CloseTop();
                need(shell.pageHeld == 0 && shell.layout.IsHitTestVisible,"the report closed, the page is free");
                PumpUntil(() => !shell.drawOwed,5000,"the window drawn again once the report is closed");
                need(InItsLanguage(shell) && shell.toastHost.Children.Contains(warning),"the window in the language of the game, the warning still there");
            }
            if (shell.minimizeInGame) {
                var before = shell.overlay;
                shell.playing = true; shell.playGame = shell.current; shell.Hush(); shell.locale = new Locale("it"); shell.DrawSoon();
                need(shell.overlay == before && shell.drawOwed,"at rest during a game, nothing is drawn");
                shell.Wake(); shell.playing = false; shell.playGame = null;
                need(shell.overlay != before && !shell.drawOwed && InItsLanguage(shell),"the window that comes back is drawn in the new language");
            }
            if (!Materials.Contrast) {
                shell.toastHost.Children.Clear();
                var notice = shell.Toast("Kept",null,"info",null,true);
                bool night = !shell.dark; shell.prefs.theme = night ? "dark" : "light";
                shell.ThemeChanged(null,null); PumpUntil(() => shell.dark == night,5000,"the window drawn again in the new theme");
                need(shell.toastHost.Children.Contains(notice),"the notice stays when the theme changes");
                var ink = ((SolidColorBrush)LogicalAll<TextBlock>(notice).First(b => b.Text == "Kept").Foreground).Color;
                need(ink == shell.pal["Ink"],"the notice in the colours of the new theme (" + ink + ", not " + shell.pal["Ink"] + ")");
            }
            using (var over = new ManualResetEvent(false)) {
                var overlay = shell.overlay;
                shell.Work(() => Task.Run(() => over.WaitOne()),shell.T("busy"));
                shell.locale = new Locale("fr"); shell.DrawSoon();
                need(shell.overlay == overlay && shell.drawOwed && !shell.layout.IsEnabled,"a job is on: the window waits to be drawn again");
                over.Set(); PumpUntil(() => !shell.working,20000,"the end of the job");
                need(shell.overlay != overlay && !shell.drawOwed && shell.layout.IsEnabled && InItsLanguage(shell),"the window drawn again in the language chosen meanwhile");
                overlay = shell.overlay;
                shell.DrawSoon();
                need(shell.overlay != overlay && !shell.drawOwed,"no job: drawn at once");
                overlay = shell.overlay;
                shell.working = true; shell.SetBusy(true,shell.T("busy")); shell.DrawSoon();
                need(shell.overlay == overlay && shell.drawOwed,"a job that draws nothing at its end: the window waits");
                shell.working = false; shell.SetBusy(false,null);
                PumpUntil(() => !shell.drawOwed,5000,"the window drawn again after a job that draws nothing at its end");
                need(shell.overlay != overlay,"the window drawn again after a job that draws nothing at its end");
            }
        } finally { Motion.Still = still; }
        Console.WriteLine("openAfterGame: an open sheet, what is typed in it and the warnings stay when a game or a job ends; a new language or theme is drawn once the job is over, the sheet closed and the window back, with the notices kept");
    }
}
}
