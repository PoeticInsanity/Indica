// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal static class QuickPlayChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("quickPlay: " + what); }
    internal static void Run(string root) {
        string dir = Path.Combine(root,"quickplay");
        if (Directory.Exists(dir)) Directory.Delete(dir,true);
        Directory.CreateDirectory(dir);
        string local = Path.Combine(dir,"Local");
        string saves = Path.Combine(dir,"saves"); Directory.CreateDirectory(saves);
        File.WriteAllText(Path.Combine(saves,"slot1.sav"),"existing save");
        var now = new DateTime(2026,12,25,5,0,0,DateTimeKind.Utc);
        string one = QuickPlay.CreateNewGame("abc123",now,local);
        string two = QuickPlay.CreateNewGame("abc123",now.AddSeconds(1),local);
        Need(one != two && Directory.Exists(one) && Directory.Exists(two),"each new game gets a fresh isolated data folder");
        Need(one.StartsWith(Path.Combine(local,"Indica","quickplay","abc123") + Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase),
            "fresh profile stays under the quickplay store: " + one);
        Need(!one.StartsWith(saves,StringComparison.OrdinalIgnoreCase) && File.ReadAllText(Path.Combine(saves,"slot1.sav")) == "existing save","saves are never touched");
        for (int n = 0; n < QuickPlay.Keep + 3; n++) QuickPlay.CreateNewGame("abc123",now.AddSeconds(2 + n),local);
        int kept = Directory.GetDirectories(Path.Combine(local,"Indica","quickplay","abc123")).Length;
        Need(kept == QuickPlay.Keep,"quick new-game profiles are pruned to the newest " + QuickPlay.Keep + " (was " + kept + ")");
        string other = QuickPlay.CreateNewGame("other",now,local);
        Need(other.StartsWith(Path.Combine(local,"Indica","quickplay","other") + Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase),"another game has its own store");
        bool refused = false;
        try { QuickPlay.CreateNewGame("..\\escape",now,local); } catch (ArgumentException) { refused = true; }
        Need(refused && QuickPlay.CreateNewGame("game_key-1",now,local).Length > 0,"unsafe game keys are refused");

        var game = new GameEntry { path = Path.Combine(dir,"Game","game.exe"), title = "Test Game" };
        var otherGame = new GameEntry { path = Path.Combine(dir,"Game","other.exe"), title = "Other Game" };
        string profileRoot = Path.Combine(dir,"profiles","p1"); Directory.CreateDirectory(Path.Combine(profileRoot,"data"));
        var p = new Preferences { data = Path.Combine(dir,"normal-data"), profile = "p1", profiles = new List<PlayerProfile> {
            new PlayerProfile { id = "p1", name = "Player", kind = "save", folder = profileRoot, created = 1 } } };
        var before = p.ActiveData;
        string fresh = QuickPlay.CreateNewGame("abc123",now,local);
        QuickPlay.BeginNewGame(game,fresh);
        var effective = p.For(game);
        Need(QuickPlay.IsPending(game) && !QuickPlay.IsPending(otherGame),"pending belongs only to the chosen game");
        var otherEffective = p.For(otherGame);
        Need(!QuickPlay.ApplyPending(otherGame,otherEffective) && otherEffective.ActiveData == p.ActiveData,"another game's launch keeps the player's profile");
        Need(QuickPlay.ApplyPending(game,effective),"the next launch of that game takes the fresh profile");
        Need(effective.ActiveData == fresh && effective.profile == null,"effective launch preferences point at the fresh folder: " + effective.ActiveData);
        Need(p.ActiveData == before && p.profile == "p1" && p.data == Path.Combine(dir,"normal-data"),"the player's real preferences, profile and saves are unchanged");
        Need(!QuickPlay.IsPending(game) && !QuickPlay.ApplyPending(game,p.For(game)),"the fresh profile is used once only");
        QuickPlay.ClearPending();
        Need(QuickPlay.Pending == null,"pending can be cleared");
        var en = new Locale("en");
        foreach (string key in new[]{"quickPlayTitle","quickContinue","quickContinueMenu","quickContinueNote","quickNewGame","quickNewGameNote","quickNewGameNotReady"})
            foreach (string code in Locale.Codes)
                Need(!String.IsNullOrWhiteSpace(new Locale(code).Strings[key] ?? ""),key + " " + code);
        Console.WriteLine("quickPlay: fresh isolated profiles under quickplay, saves untouched, newest " + QuickPlay.Keep + " kept, per-game store, unsafe keys refused; one-launch effective preference override leaves real profile and saves unchanged; 9 locales");
    }
}
}

namespace Coroq {
internal sealed partial class Shell {
    internal static void QuickPlayWindowChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("quickPlay (window): " + what); };
        var shell = KitWindow(home,"en");
        try {
            var g = shell.prefs.library[0];
            shell.Go("details",g); Settle();
            var texts = LogicalTexts(shell.stage).ToList();
            need(texts.Contains(shell.T("quickPlayTitle")),"Overview shows the Quick Play panel");
            need(texts.Contains(shell.T("quickContinueNote")) && texts.Contains(shell.T("quickNewGameNote")),"Continue and New game explain both choices");
            var buttons = LogicalAll<Button>(shell.stage).Where(b => NameOf(b).StartsWith(shell.T("quickContinue") + ", ",StringComparison.Ordinal) || NameOf(b).StartsWith(shell.T("quickNewGame") + ", ",StringComparison.Ordinal)).ToList();
            need(buttons.Count == 2,"two Quick Play buttons with accessible names");
            var menu = shell.PlayMenu(g,false);
            need(menu.Any(m => m.Label == shell.T("quickContinueMenu")) && menu.Any(m => m.Label == shell.T("quickNewGame")),"Play menu offers Continue last save and New game");
            need(menu.First(m => m.Label == shell.T("quickNewGame")).Line == shell.T("quickNewGameNote"),"the New game menu line says it is isolated");
            string before = shell.prefs.ActiveData, profile = shell.prefs.profile;
            var dur = shell.prefs.data;
            // In preview mode the buttons are inert; preferences stay as they are.
            need(shell.prefs.ActiveData == before && shell.prefs.profile == profile && shell.prefs.data == dur,"showing Quick Play changes no preference");
        } finally { shell.Close(); }
        // Deferred launch: a New game that parks in a wait/gate must keep its
        // pending fresh profile until the deferred Launch consumes it.
        string dir = Path.Combine(home,"quickplay-deferred");
        if (Directory.Exists(dir)) Directory.Delete(dir,true);
        Directory.CreateDirectory(dir);
        string gamePath = Path.Combine(dir,"game","title.exe");
        Directory.CreateDirectory(Path.GetDirectoryName(gamePath));
        File.WriteAllText(gamePath,"stand-in");
        string shellHome = Path.Combine(dir,"Roaming");
        Directory.CreateDirectory(shellHome);
        var prefs = new Preferences { onboarded = true, language = "en", data = Path.Combine(dir,"Local","data"), cache = Path.Combine(dir,"Local","cache"),
            preload = false, lastVersion = Product.Version, whatsNewSeen = Product.Version };
        var game = new GameEntry { path = gamePath, title = "Title", console = "series-x", shaders = "needed", preload = false, added = DateTime.UtcNow.Ticks };
        prefs.library.Add(game);
        var oldRunning = EngineRunningProbe;
        Shell probe = null;
        try {
            EngineRunningProbe = () => false;
            probe = new Shell(shellHome,prefs,false);
            probe.commitAccepted = true; probe.nvTakeAsked = true;
            var tcs = new TaskCompletionSource<Hardware>();
            probe.detecting = tcs.Task; probe.hardwareWaited = false;
            string before = probe.prefs.ActiveData, profileBefore = probe.prefs.profile;
            probe.StartNewGame(game);
            need(QuickPlay.IsPending(game),"hardware-wait deferral keeps the pending fresh profile");
            string fresh = QuickPlay.Pending == null ? null : QuickPlay.Pending.DataDir;
            need(fresh != null && Directory.Exists(fresh),"the fresh profile folder was created");
            need(probe.prefs.ActiveData == before && probe.prefs.profile == profileBefore && probe.prefs.data == prefs.data,"deferred launch did not mutate the real profile");
            if (probe.prefs.library.Contains(game)) { /* retained */ }
            probe.working = true;
            tcs.SetResult(Hardware.Sample());
            QuickPlay.ClearPending();
            need(!QuickPlay.IsPending(game),"pending can be cleared after a deferred launch is abandoned");
        } finally {
            QuickPlay.ClearPending();
            EngineRunningProbe = oldRunning;
            if (probe != null) { probe.working = true; probe.Close(); }
        }
        // CommitGate cancel/close: dismissing the commit warning leaves no fresh profile pending.
        string gateDir = Path.Combine(home,"quickplay-gate");
        if (Directory.Exists(gateDir)) Directory.Delete(gateDir,true);
        Directory.CreateDirectory(gateDir);
        string gatePath = Path.Combine(gateDir,"game","title.exe");
        Directory.CreateDirectory(Path.GetDirectoryName(gatePath));
        File.WriteAllText(gatePath,"stand-in");
        string gateHome = Path.Combine(gateDir,"Roaming");
        Directory.CreateDirectory(gateHome);
        var gatePrefs = new Preferences { onboarded = true, language = "en", data = Path.Combine(gateDir,"Local","data"), cache = Path.Combine(gateDir,"Local","cache"),
            preload = false, lastVersion = Product.Version, whatsNewSeen = Product.Version };
        var gateGame = new GameEntry { path = gatePath, title = "Title", console = "series-x", shaders = "needed", preload = false, added = DateTime.UtcNow.Ticks };
        gatePrefs.library.Add(gateGame);
        Shell gate = null;
        var oldCommit = CommitRowProbe;
        try {
            EngineRunningProbe = () => false;
            gate = new Shell(gateHome,gatePrefs,false);
            gate.nvTakeAsked = true;
            CommitRowProbe = () => new HardwareCheck { Key = "commit", State = CheckState.Warn, Value = "Windows can commit 12 GB", Advice = "Let Windows manage the paging file." };
            string gateFresh = QuickPlay.CreateNewGame(Shell.TitleKey(gateGame),DateTime.UtcNow);
            QuickPlay.BeginNewGame(gateGame,gateFresh);
            need(gate.CommitGate(gateGame,false,null),"CommitGate shows the commit warning instead of launching");
            need(QuickPlay.IsPending(gateGame),"the pending fresh profile is kept while the commit warning is open");
            var cancel = LogicalAll<Button>(gate.TopLayer.Face).FirstOrDefault(b => NameOf(b) == gate.T("cancel"));
            need(cancel != null,"the commit warning offers Cancel");
            cancel.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
            Settle();
            need(gate.TopLayer == null,"Cancel closes the commit warning");
            need(!QuickPlay.IsPending(gateGame),"CommitGate cancel clears the pending fresh profile");
            need(!gate.commitAccepted,"cancelling the commit warning leaves the gate unaccepted");
            CommitRowProbe = () => new HardwareCheck { Key = CommitAdvice.LargeFile, State = CheckState.Warn, Value = "The large file is low", Advice = "Let Windows manage the paging file." };
            QuickPlay.BeginNewGame(gateGame,QuickPlay.CreateNewGame(Shell.TitleKey(gateGame),DateTime.UtcNow));
            need(gate.CommitGate(gateGame,false,null),"large-file CommitGate shows its warning");
            var cancelLarge = LogicalAll<Button>(gate.TopLayer.Face).FirstOrDefault(b => NameOf(b) == gate.T("cancel"));
            need(cancelLarge != null,"the large-file warning offers Cancel");
            cancelLarge.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
            Settle();
            need(!QuickPlay.IsPending(gateGame),"large-file CommitGate cancel clears the pending fresh profile");
        } finally {
            CommitRowProbe = oldCommit;
            QuickPlay.ClearPending();
            EngineRunningProbe = oldRunning;
            if (gate != null) { gate.working = true; gate.Close(); }
        }
        Console.WriteLine("quickPlay (window): Overview Quick Play panel and Play menu offer Continue and New game, with notes; deferred launch keeps the pending fresh profile and CommitGate cancel clears it");
    }
}
}
