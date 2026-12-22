// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal static void UpdateNoticeChecks(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("updateNotice: " + what); };
        UiContext();
        bool still = Motion.Still; Motion.Still = true;
        int n = 0;
        try {
            Func<bool,GameEntry> game = ahead => new GameEntry { path = @"D:\Games\Stand-in " + ahead + @"\title.exe", title = "Stand-in", preload = ahead, shaders = "needed", staleBy = "engine", essentialTotal = 6000, pipelines = 6000 };
            Func<string,string,Shell> start = (code,before) => {
                string home = Directory.CreateDirectory(Path.Combine(root,"start-" + ++n)).FullName;
                var shell = new Shell(home,new Preferences { onboarded = true, language = code, lastVersion = before, whatsNewSeen = "1.0.0" },false);
                shell.prefs.library = new List<GameEntry> { game(true) };
                shell.changelog = new ChangelogFile { releases = new List<ChangelogRelease> { ChangelogNote(Product.Version,"A note") } };
                return shell;
            };
            Func<Shell,string> card = s => s.overlay.Children.Count == 0 ? null : String.Join("|",LogicalTexts(s.overlay));
            Func<Shell,string> toast = s => s.toastHost.Children.Count == 0 ? null : String.Join("|",LogicalTexts(s.toastHost));
            foreach (string code in Locale.Codes) {
                var shell = start(code,"1.0.0");
                var g = game(true); var h = game(false);
                need(shell.updated && toast(shell) == null && card(shell) == null,code + ": something is said before the window is ready");
                shell.ReportOutdated(new List<GameEntry>{ h },false,new List<GameEntry>{ g });
                string line = shell.updatedShaders, time = shell.ShaderTimeText(shell.ShaderTimeFor(g,false,shell.ShaderThreads(shell.WorkersFor(false,false))));
                need(toast(shell) == null && time.Length > 0 && line == shell.locale.Listed(shell.T("shadersAgainAuto"),time) && line.EndsWith(time) && !line.Contains("{"),code + ": " + line);
                shell.ShowWhatsNew(false);
                need(card(shell) != null && card(shell).Contains(line) && toast(shell) == null && shell.prefs.whatsNewSeen == Product.Version,code + ": the card with the line, and nothing else: " + card(shell) + " / " + toast(shell));

                shell = start(code,"1.0.0");
                shell.prefs.whatsNewOff = true;
                shell.ReportOutdated(new List<GameEntry>(),false,new List<GameEntry>{ g });
                shell.ShowWhatsNew(false);
                need(card(shell) == null && toast(shell).Contains(shell.T("updatedTitle",Product.Version)) && toast(shell).Contains(line) && !toast(shell).Contains(shell.T("updatedBody")),code + ": What's new turned off, one toast: " + toast(shell));
                need(shell.toastHost.Children.Count == 1,code + ": " + shell.toastHost.Children.Count + " toasts");
                Push(Logical(shell.toastHost).OfType<Button>().Single(b => NameOf(b) == shell.T("news")));
                need(shell.page == "news",code + ": the toast's button opens " + shell.page);
            }

            var plain = start("en","1.0.0");
            plain.prefs.whatsNewOff = true; plain.ShowWhatsNew(false);
            need(toast(plain).Contains(plain.T("updatedBody")),"no shaders to prepare again: " + toast(plain));
            plain = start("en",Product.Version);
            need(!plain.updated,"the same version");
            plain.prefs.whatsNewSeen = Product.Version; plain.ShowWhatsNew(false);
            need(card(plain) == null && toast(plain) == null,"nothing new, something said");

            var busy = new Dictionary<string,Action<Shell>> {
                {"a game that waits for the shaders to give way",s => s.launchAfterWarm = s.prefs.library[0]}, {"a game that waits for another engine to end",s => s.afterEnding = delegate { }}, {"a game at play",s => s.playing = true}, {"work under way",s => s.working = true},
                {"a question",s => s.Ask("Question","Text","Yes",delegate { })} };
            foreach (var pair in busy) {
                var shell = start("en","1.0.0");
                pair.Value(shell);
                int open = shell.overlay.Children.Count;
                shell.ShowWhatsNew(false);
                need(shell.overlay.Children.Count == open && shell.prefs.whatsNewSeen == "1.0.0" && toast(shell) != null,pair.Key + ": What's new does not wait");
                shell.playing = shell.working = false;
                shell = start("en",Product.Version);
                shell.ShowWhatsNew(false);
                need(card(shell) != null && toast(shell) == null && shell.prefs.whatsNewSeen == Product.Version,pair.Key + ": What's new does not come at the next start");
            }

            var driver = start("en","1.0.0");
            driver.ReportOutdated(new List<GameEntry>{ game(false) },true,new List<GameEntry>{ game(true) });
            need(driver.updatedShaders == null && toast(driver).Contains(driver.T("driverUpdatedTitle")) && driver.outdatedLine == driver.ShadersAgain(new List<GameEntry>{ game(true) }) + "\n" + driver.T("shadersAgainYou",1)
                && driver.outdatedPrepare != null && driver.outdatedFollow != null,"a new driver keeps its own notice: " + toast(driver));
            need(StartObstacle.Volume(@"D:\Coroq\cache") == "D:" && StartObstacle.Volume(null) == null && StartObstacle.Volume("") == null && StartObstacle.Volume("a|b") == null,"the volume of a folder");
        } finally { Motion.Still = still; }
        Console.WriteLine("updateNotice: after an update one notice, What's new or a toast, with the shaders' line and their time in " + Locale.Codes.Length + " languages; What's new waits for a quiet start");
    }
}
}
