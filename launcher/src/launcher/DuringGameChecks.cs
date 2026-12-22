// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

namespace Coroq {
internal sealed partial class Shell {
    static List<string> Said(Shell shell) { return LogicalTexts(shell.toastHost).ToList(); }
    static void Press(Shell shell,string name) {
        LogicalAll<Button>(shell.overlay).Single(b => NameOf(b) == name || (b.Content as string) == name).RaiseEvent(new System.Windows.RoutedEventArgs(ButtonBase.ClickEvent));
    }
    internal static void DuringGameChecks(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("duringGame: " + what); };
        UiContext();
        bool still = Motion.Still; Motion.Still = true;
        try {
            foreach (string code in Locale.Codes) {
                string home = Directory.CreateDirectory(Path.Combine(root,code)).FullName, data = Directory.CreateDirectory(Path.Combine(root,"data-" + code)).FullName;
                File.WriteAllText(Path.Combine(data,"slot"),"a save");
                var shell = new Shell(home,new Preferences { onboarded = true, language = code, data = data, cache = Path.Combine(root,"cache-" + code), lastVersion = Product.Version, whatsNewSeen = Product.Version },false);
                var g = new GameEntry { path = @"D:\Games\Stand-in\title.exe", title = "Stand-in" };
                shell.prefs.library = new List<GameEntry> { g }; shell.current = g;
                Func<Snapshot> copy = () => Archives.History(shell.history).Single();
                Archives.Write(data,shell.history,"build","manual",null);
                var profile = PlayerProfiles.Create(shell.prefs,home,"One",PlayerProfiles.Player,null,null,DateTime.UtcNow);

                using (var over = new ManualResetEvent(false)) using (var slow = new ManualResetEvent(false)) {
                    bool ended = false, ran = false;
                    PlayUntil(shell,over,delegate { ended = true; });
                    need(shell.working && shell.playing && !shell.Locked && shell.layout.IsEnabled,code + ": the launcher stays free during a game");

                    shell.CheckCopy(copy());
                    PumpUntil(() => !shell.beside,20000,"a copy checked during the game");
                    need(Said(shell).Contains(shell.T("verified")) && shell.working && shell.layout.IsEnabled,code + ": a copy checked: " + String.Join("|",Said(shell)));
                    shell.NameCopy(copy()); LogicalAll<TextBox>(shell.overlay).Single().Text = "Before the bridge"; Press(shell,shell.T("startSaveDo"));
                    PumpUntil(() => !shell.beside,20000,"a copy named during the game");
                    need(copy().Info.label == "Before the bridge",code + ": the copy's name: " + copy().Info.label);
                    shell.RenameProfile(new ProfileLine { Id = profile.id, Name = "One", Profile = profile }); LogicalAll<TextBox>(shell.overlay).Single().Text = "Two"; Press(shell,shell.T("profileRenameDo"));
                    PumpUntil(() => !shell.beside,20000,"a profile renamed during the game");
                    need(profile.name == "Two" && Said(shell).All(t => t != shell.T("whilePlaying")),code + ": the profile's name: " + profile.name);

                    foreach (Action refused in new Action[] { shell.AddGamesDialog, shell.FindGames, shell.PickGameFolder, delegate { shell.Work(() => { ran = true; return Task.FromResult(0); },null); } }) {
                        shell.toastHost.Children.Clear();
                        refused();
                        need(!ran && shell.overlay.Children.Count == 0 && shell.working && shell.toastHost.Children.Count == 1 && Said(shell).Contains(shell.T("whilePlaying")),code + ": refused without its words: " + String.Join("|",Said(shell)));
                    }
                    Func<string,List<Control>> held = name => LogicalAll<Control>(shell.layout).Where(c => NameOf(c) == name).ToList();
                    shell.page = "details"; shell.detailsTab = "saves"; shell.RenderPage(false); shell.RefreshRail();
                    foreach (string key in new[]{"addGames","snapshot"})
                        need(held(shell.T(key)).Count > 0 && held(shell.T(key)).All(c => !c.IsEnabled && (c.ToolTip as string) == shell.T("whilePlaying")),code + ": " + key + " offered during a game");

                    shell.Work(() => Task.Run(() => slow.WaitOne()),shell.T("busy"),null,null,"Exported",duringGame: true);
                    need(shell.beside && !shell.layout.IsEnabled,code + ": an export holds the page");
                    over.Set(); PumpUntil(() => ended,20000,"the end of the session");
                    need(!shell.playing && !shell.working && shell.beside && shell.Locked && !shell.layout.IsEnabled,code + ": the export goes on after the game");
                    shell.Work(() => { ran = true; return Task.FromResult(0); },null);
                    need(!ran,code + ": another job beside the export");
                    slow.Set(); PumpUntil(() => !shell.beside,20000,"the end of the export");
                    need(!shell.Locked && shell.layout.IsEnabled && Said(shell).Contains("Exported"),code + ": the page after the export");
                    need(held(shell.T("snapshot")).All(c => c.IsEnabled) && held(shell.T("addGames")).All(c => c.IsEnabled),code + ": offered again after the game");
                    shell.Work(() => { ran = true; return Task.FromResult(0); },null); PumpUntil(() => !shell.working,20000,"a job after the game");
                    need(ran,code + ": a job after the game");
                }
            }
            var sample = new Shell(Directory.CreateDirectory(Path.Combine(root,"sample")).FullName,new Preferences { onboarded = true, language = "en" },true);
            sample.PerfSet("perf-same"); sample.GroupAt(sample.perfAt.Folder).First.Fps = 50; sample.Draw();
            Func<Button> series = () => LogicalAll<Button>(sample.perfHost).Single(b => NameOf(b) == sample.T("perfThreeRuns"));
            need(series().IsEnabled,"a series of runs, without a game");
            sample.playing = true; sample.playGame = sample.current; sample.RenderPage(false);
            need(!series().IsEnabled && (series().ToolTip as string) == sample.T("whilePlaying"),"a series of runs offered during a game");
        } finally { Motion.Still = still; }
        Console.WriteLine("duringGame: copies checked and named, profiles renamed beside a game; what waits for its end says so in " + Locale.Codes.Length + " languages; an export outlives the session");
    }
}
}
