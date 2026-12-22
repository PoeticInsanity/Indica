// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    static void PlayUntil(Shell shell,ManualResetEvent over,Action ended) {
        shell.playing = true; shell.playGame = shell.current;
        shell.Work(() => Task.Run(() => over.WaitOne()),null,delegate { shell.EndSessionView(false); },ended,null,true);
    }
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
                over.Set(); PumpUntil(() => ended,20000,"the end of the session");
                need(shell.overlay.Children.Contains(sheet) && LogicalAll<TextBox>(shell.overlay).Contains(words) && words.Text.Length > 0 && shell.pageHeld == 1,"what the player types in the report goes with the game");
                need(shell.toastHost.Children.Contains(warning),"the warning about the card goes with the game");
                need(shell.stage.Children[0] != page && shell.layout.Children[0] != rail && !shell.playing,"the page and the rail keep the state of the game");
                shell.CloseTop();
                need(shell.pageHeld == 0 && shell.layout.IsHitTestVisible,"the report closed, the page is free");
            }
            using (var over = new ManualResetEvent(false)) {
                var overlay = shell.overlay;
                shell.Work(() => Task.Run(() => over.WaitOne()),shell.T("busy"));
                shell.locale = new Locale("fr"); shell.DrawSoon();
                need(shell.overlay == overlay && shell.drawOwed && !shell.layout.IsEnabled,"a job is on: the window waits to be drawn again");
                over.Set(); PumpUntil(() => !shell.working,20000,"the end of the job");
                need(shell.overlay != overlay && !shell.drawOwed && shell.layout.IsEnabled && LogicalTexts(shell.layout).Contains(shell.T("railGames")),"the window drawn again in the language chosen meanwhile");
                overlay = shell.overlay;
                shell.DrawSoon();
                need(shell.overlay != overlay && !shell.drawOwed,"no job: drawn at once");
            }
        } finally { Motion.Still = still; }
        Console.WriteLine("openAfterGame: an open sheet, what is typed in it and the warnings stay when a game or a job ends; a new language or theme is drawn at the end of the job");
    }
}
}
