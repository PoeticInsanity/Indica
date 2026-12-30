// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows.Threading;

namespace Coroq {
public sealed class UpdatePlay {
    public string path { get; set; }
    public string version { get; set; }
    public long at { get; set; }
}

internal sealed partial class Shell {
    static readonly TimeSpan UpdatePlayFor = TimeSpan.FromMinutes(10), PlaceFresh = TimeSpan.FromSeconds(3), KeptFresh = TimeSpan.FromSeconds(5);
    sealed class GamePlace {
        internal bool There = true, Looking;
        internal DateTime Looked;
    }
    readonly Dictionary<string,GamePlace> places = new Dictionary<string,GamePlace>(Files.Names);
    readonly List<Action> pageSays = new List<Action>(), tileSays = new List<Action>();
    readonly Dictionary<string,object> kept = new Dictionary<string,object>();
    Dictionary<GameEntry,ShaderState> passStates;
    DispatcherTimer placeTimer;
    DateTime engineChecked, keptRead;
    string engineProblem, demoProblem, benchSaid;
    bool demoMissing, demoCopy;

    string EngineProblemNow() {
        if (demo) return demoProblem;
        if (DateTime.UtcNow - engineChecked > TimeSpan.FromSeconds(10)) { engineProblem = EngineProblem(); engineChecked = DateTime.UtcNow; }
        return engineProblem;
    }
    bool GameThere(GameEntry g) {
        if (demo) return !demoMissing;
        GamePlace place;
        if (!places.TryGetValue(g.path,out place)) places[g.path] = place = new GamePlace();
        if (!place.Looking && DateTime.UtcNow - place.Looked > PlaceFresh) LookFor(g.path,place);
        return place.There;
    }
    void LookFor(string path,GamePlace place) {
        place.Looking = true;
        Task.Run(() => File.Exists(path)).ContinueWith(t => Dispatcher.BeginInvoke(new Action(delegate {
            bool changed = place.There != t.Result;
            place.There = t.Result; place.Looking = false; place.Looked = DateTime.UtcNow;
            if (!place.There) LookAgain();
            if (!changed) return;
            if (place.There) { art.Remove(path); copyIssues.Remove(path); }
            if (place.There && !working && stage != null && (page == "library" || page == "details")) RenderPage(false);
            SayPlay();
        })));
    }
    void LookAgain() {
        if (placeTimer == null) {
            placeTimer = new DispatcherTimer { Interval = PlaceFresh + TimeSpan.FromMilliseconds(200) };
            placeTimer.Tick += delegate { placeTimer.Stop(); SayPlay(); };
        }
        placeTimer.Stop(); placeTimer.Start();
    }
    void SayPlay() {
        if (DateTime.UtcNow - keptRead > KeptFresh) { kept.Clear(); keptRead = DateTime.UtcNow; }
        passStates = new Dictionary<GameEntry,ShaderState>();
        try {
            foreach (var say in pageSays.Concat(tileSays).ToArray()) say();
            UpdateStatus();
            if (tray != null) tray.Text = TrayText();
        } finally { passStates = null; }
    }
    T Kept<T>(string name,Func<T> read) {
        if (passStates == null) return read();
        object had;
        if (!kept.TryGetValue(name,out had)) kept[name] = had = read();
        return (T)had;
    }
    void SayBench(string line) {
        benchSaid = line;
        if (!RestingInGame) SayPlay();
    }

    PlayFace FaceOf(GameEntry g) {
        if (playing && playGame == g) return bench != null ? BenchFace() : LiveFace(g);
        if (launchAfterWarm == g) return new PlayFace { Look = PlayLook.Live, Icon = "live", Tone = "Teal", Label = T(launchAfterWarmRun != null ? "playBench" : "phaseStarting"), Sub = T("shaderPaneSaving") };
        var s = ShadersOf(g);
        if (s.Running && !s.EssentialReady) return RunFace(g,s);
        string problem = EngineProblemNow();
        if (problem != null) return RepairFace(problem);
        string more, shut = Shut(g,out more);
        if (shut != null) return new PlayFace { Look = PlayLook.Off, Label = T("play"), Sub = shut, Why = shut, Status = more, Tone = "Amber" };
        if (UpdateFirst) return new PlayFace { Icon = "download", Label = T("playUpdate"), Sub = UpdateShaderLine(g) ?? ProductNames.Product + " " + feedReady, Why = ProductNames.Product + " " + feedReady, Act = delegate { UpdateThenPlay(g); } };
        if (CopyIssue(g) != null) return new PlayFace { Look = PlayLook.Repair, Icon = "folder-open", Tone = "Amber", Label = T("playPick"), Sub = T("copyUnrecognized"), Status = T("playPickNote"), Why = locale.Error(CopyIssue(g)), Act = PickGameFolder };
        var face = new PlayFace { Label = T("play"), Sub = ShaderSub(s), Status = PaneShows(s) && !s.CanWait ? null : T("readyToPlay"), Act = delegate { Launch(g); } };
        if (s.Main == ShaderAct.Resume) {
            face.Label = T("resume"); face.Act = delegate { DoShaders(g,ShaderAct.Resume); }; face.Now = PlayNow(g,s);
            face.Look = PlayLook.Held; face.Fill = s.Percent ?? 0;
        }
        if (face.Sub.Length == 0) face.Sub = ConsoleSub(g);
        return face;
    }
    Action PlayNow(GameEntry g,ShaderState s) { return s.Offers(ShaderAct.PlayNow) ? (Action)delegate { DoShaders(g,ShaderAct.PlayNow); } : null; }
    PlayFace RunFace(GameEntry g,ShaderState s) {
        bool still = s.Phase == ShaderPhase.Stalled;
        string sub = ShaderSub(s);
        return new PlayFace { Look = PlayLook.Work, Icon = still ? "refresh-cw" : "zap", Label = still ? T("shadersRetry") : ShaderWord(s), Sub = sub.Length > 0 ? sub : ConsoleSub(g),
            Fill = s.Percent ?? 0, Why = still ? T("playRetryKept") : null, Now = PlayNow(g,s), Act = still ? (Action)delegate { DoShaders(g,ShaderAct.Retry); } : delegate { OpenShaders(g); } };
    }
    PlayFace RepairFace(string problem) {
        bool busy = repairs.Busy;
        return new PlayFace { Look = busy ? PlayLook.Work : PlayLook.Repair, Icon = "wrench", Label = T(busy ? "repairTitle" : "repair"), Sub = busy ? RepairWord(repairs) : T("playRepair"), Fill = busy ? repairs.Percent ?? 0 : -1,
            Status = busy ? null : repairs.Broken ? RepairWord(repairs) : T("playRepairNote"), Tone = "Amber", Why = problem, Act = busy ? (Action)null : RepairFiles };
    }
    PlayFace LiveFace(GameEntry g) {
        var s = journalSession;
        bool starting = s != null && !s.Ended && !s.InGame;
        var span = Now - playStarted;
        string runs = SessionConsoleOf(g), next = Kept("console|" + g.path,() => NextConsoleOf(g));
        return new PlayFace { Look = PlayLook.Live, Icon = "live", Tone = "Teal", Status = runs != null && runs != next ? T("consoleNextLaunch",ConsoleName(next)) : T("playKeys",Kept("panel|" + g.path,() => CycleKeyName(demo ? demoCycle : OverlayKey.LoadCycle(TitleFolder(g))))), Act = delegate { if (!demo) ShowJournal(true); },
            Label = T(!starting ? "playLive" : s.Startup == "loading" ? "phaseLoading" : "phaseStarting"),
            Sub = !starting ? T("playTime",MinutesText(Math.Max(1,(int)span.TotalMinutes)))
                : s.Startup == "shaders" && s.StartTotal > 0 ? T("playStartShaders",Grouped(s.StartDone),Grouped(s.StartTotal)) : ConsoleName(runs ?? next) };
    }
    PlayFace BenchFace() {
        return new PlayFace { Look = PlayLook.Live, Icon = "live", Tone = "Teal", Label = T("playBench"), Sub = benchSaid ?? T("phaseLoading"),
            Status = T("playBenchStatus"), Act = delegate { OpenTab(playGame,"performance"); } };
    }
    string Shut(GameEntry g,out string more) {
        more = null;
        if (playing) { more = T("playOneGame"); return T("playOther",playGame.Title); }
        if (!demo && Kept("windows",() => Requirements.WindowsTooOld(Requirements.WindowsBuildNow()))) { more = T("windowsRequired"); return T("playOldWindows"); }
        if (!GameThere(g)) { more = T("playGameMissing"); return T("playNoFolder"); }
        if (working) { more = T("playSoon"); return T("playBusy"); }
        return null;
    }
    int ActiveMods(GameEntry g) {
        return Kept("mods|" + g.path,() => {
            var mods = g.ownMods ? Mods.Clean(g.mods) : prefs.mods; var hooks = g.ownMods ? Mods.CleanHooks(g.scriptHooks) : prefs.scriptHooks;
            return (mods == null ? 0 : mods.Count) + (hooks == null ? 0 : hooks.Count);
        });
    }
    string ConsoleSub(GameEntry g) {
        string console = ConsoleName(Kept("console|" + g.path,() => NextConsoleOf(g)));
        int mods = ActiveMods(g);
        return mods == 0 ? console : mods == 1 ? T("playModsOne",console) : T("playMods",console,mods);
    }

    bool UpdateFirst { get { return feedReady != null && warmGame == null && !playing; } }
    void UpdateThenPlay(GameEntry g) {
        if (demo || feedReady == null) return;
        prefs.updatePlay = new UpdatePlay { path = g.path, version = feedReady, at = DateTime.UtcNow.Ticks };
        Persist();
        if (FeedRestart()) return;
        prefs.updatePlay = null; Persist();
    }
    bool startsGame;
    GameEntry UpdatePlayed() {
        var asked = prefs.updatePlay;
        long passed = asked == null ? -1 : DateTime.UtcNow.Ticks - asked.at;
        return passed < 0 || passed > UpdatePlayFor.Ticks || asked.version != Product.Version ? null : prefs.library.FirstOrDefault(x => Files.Names.Equals(x.path,asked.path));
    }
    void PlayAfterUpdate() {
        if (prefs.updatePlay == null) return;
        var g = UpdatePlayed();
        prefs.updatePlay = null; Persist();
        if (g == null) return;
        startsGame = true;
        Go("details",g);
        var s = ShadersOf(g);
        if (s.EssentialReady || !s.Offers(ShaderAct.PrepareThenPlay)) Launch(g); else if (Precompile.NeededFirst) Launch(g,true); else PrepareThenPlay(g,true);
    }

    void PlayPressed(GameEntry g) {
        var act = FaceOf(g).Act;
        if (act != null) act();
    }
    MenuEntry[] PlayMenu(GameEntry g,bool beside) {
        var list = new List<MenuEntry>();
        if (playing && playGame == g) {
            if (SkipOffered(journalSession,startSkipped)) list.Add(new MenuEntry("zap",T("playSkip"),SkipStartShaders) { Line = T("playNowSub") });
            list.Add(new MenuEntry("scroll-text",T("playJournal"),delegate { if (!demo) ShowJournal(true); }) { Line = T("playJournalNote") });
            list.Add(new MenuEntry("circle-stop",T(bench == null ? "stopGame" : "stopBench") + "…",delegate { AskStop(g,bench); }) { Line = bench == null ? T("playStopNote") : null, Danger = true });
            return list.ToArray();
        }
        if (launchAfterWarm == g) return list.ToArray();
        var s = ShadersOf(g);
        string unused, shut = EngineProblemNow() != null ? T("playRepair") : Shut(g,out unused) ?? (CopyIssue(g) != null ? T("copyUnrecognized") : null);
        list.Add(new MenuEntry("play",T("quickContinueMenu"),delegate { ContinueGame(g); }) { Line = T("quickContinueNote"), Off = shut });
        list.Add(new MenuEntry("plus",T("quickNewGame"),delegate { StartNewGame(g); }) { Line = T("quickNewGameNote"), Off = shut });
        list.Add(MenuEntry.Rule);
        if (UpdateFirst) list.Add(new MenuEntry("play",T("playOld"),delegate { Launch(g); }) { Line = T("playOldNote"), Off = shut });
        foreach (var act in new[]{ ShaderAct.PrepareThenPlay, ShaderAct.PlayNow, ShaderAct.PrepareRest, ShaderAct.Pause })
            if (act != s.Main && s.Offers(act) && !(beside && act == ShaderAct.PlayNow)) list.Add(ActEntry(g,act,act == ShaderAct.Pause ? null : shut));
        if (s.Running && s.Offers(ShaderAct.Cancel)) list.Add(new MenuEntry("shrink",T("warmToTray"),ToTray) { Line = T("playTrayNote") });
        int mods = ActiveMods(g), before = list.Count;
        if (mods > 0) list.Add(new MenuEntry("puzzle",T("playWithoutMods"),delegate { PlayWithoutMods(g); }) { Line = mods == 1 ? T("playModOff") : T("playModsOff",mods), Off = shut });
        if (Benchmark.Available && Benchmark.Supports(g)) list.Add(new MenuEntry("gauge",T("playBenchAsk"),delegate { StartBenchmark(g); }) { Line = T("playBenchNote"), Off = shut });
        if (before > 0 && list.Count > before) list.Insert(before,MenuEntry.Rule);
        return list.ToArray();
    }
    static string ActIcon(ShaderAct act) {
        switch (act) {
            case ShaderAct.PlayNow: case ShaderAct.Play: case ShaderAct.Resume: return "play";
            case ShaderAct.Pause: return "pause";
            case ShaderAct.Cancel: return "x";
            case ShaderAct.Retry: return "refresh-cw";
            default: return "zap";
        }
    }
    MenuEntry ActEntry(GameEntry g,ShaderAct act,string off) { return new MenuEntry(ActIcon(act),ShaderActWord(act),delegate { DoShaders(g,act); }) { Line = ShaderActNote(act,g), Off = off }; }
    void ToTray() { if (demo) return; TrayStart(); Hide(); }
    void AskStop(GameEntry g,BenchRun run) {
        if (g == null) return;
        Ask(T(run == null ? "stopTitle" : "stopBenchTitle"),T(run == null ? "stopBody" : run.Configs != null ? "benchCfgStop" : run.Rounds > 1 ? "benchStopSeries" : "stopBenchBody"),
            T(run == null ? "stopGame" : "stopBench"),delegate { if (demo) return; stoppedByPlayer = true; StopSession(); },true,null,T(run == null ? "stopKeep" : "stopBenchKeep"));
    }
}
}
