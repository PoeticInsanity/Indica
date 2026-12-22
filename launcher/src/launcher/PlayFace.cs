// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
public sealed class UpdatePlay {
    public string path { get; set; }
    public string version { get; set; }
    public long at { get; set; }
}

internal sealed partial class Shell {
    static readonly TimeSpan UpdatePlayFor = TimeSpan.FromMinutes(10);
    readonly List<Action> pageSays = new List<Action>();
    DateTime engineChecked, folderChecked;
    string engineProblem, demoProblem, benchSaid, folderSeen;
    bool folderThere;

    string EngineProblemNow() {
        if (demo) return demoProblem;
        if (DateTime.UtcNow - engineChecked > TimeSpan.FromSeconds(10)) { engineProblem = EngineProblem(); engineChecked = DateTime.UtcNow; }
        return engineProblem;
    }
    bool GameThere(GameEntry g) {
        if (demo) return true;
        if (folderSeen != g.path || DateTime.UtcNow - folderChecked > TimeSpan.FromSeconds(3)) { folderThere = File.Exists(g.path); folderSeen = g.path; folderChecked = DateTime.UtcNow; }
        return folderThere;
    }
    void SayPlay() {
        foreach (var say in pageSays.ToArray()) say();
        UpdateStatus();
    }
    void SayBench(string line) {
        benchSaid = line;
        if (!RestingInGame) SayPlay();
    }

    PlayFace FaceOf(GameEntry g) {
        if (playing && playGame == g) return bench != null ? BenchFace() : LiveFace(g);
        var s = ShadersOf(g);
        if (s.Running && s.Main != ShaderAct.Play) return RunFace(g,s);
        string problem = EngineProblemNow();
        if (problem != null) return new PlayFace { Look = PlayLook.Repair, Icon = "wrench", Label = T("repair"), Sub = T("playRepair"), Status = FirstLine(problem), Tone = "Amber", Why = problem, Act = RepairEngine };
        string more, shut = Shut(g,out more);
        if (shut != null) return new PlayFace { Look = PlayLook.Off, Label = T("play"), Sub = shut, Status = more, Tone = "Amber" };
        if (UpdateFirst) return new PlayFace { Icon = "download", Label = T("playUpdate"), Sub = T("playUpdateSub",feedReady), Status = T("playUpdateStatus"), Tone = "Accent", Act = delegate { UpdateThenPlay(g); } };
        var face = new PlayFace { Label = T("play"), Sub = ShaderSub(s), Status = T("readyToPlay"), Act = delegate { Launch(g); } };
        if (s.Main == ShaderAct.Resume) {
            face.Label = T("resume"); face.Act = delegate { DoShaders(g,ShaderAct.Resume); };
            bool stopped = s.Phase == ShaderPhase.Stopped;
            face.Look = stopped ? PlayLook.Again : PlayLook.Held; face.Fill = s.Percent ?? 0;
            face.Status = !stopped ? T("playKept") : s.Failure ?? T("playHeld"); face.Tone = stopped ? "Danger" : "Amber";
        } else if (CopyIssue(g) != null) { face.Status = ShaderLabel(g); face.Tone = "Amber"; }
        else if (!s.EssentialReady && s.Phase != ShaderPhase.Unavailable) {
            face.Tone = "Amber";
            face.Status = s.Phase == ShaderPhase.Rebuild ? T(s.Cause == "driver" ? "playNewDriver" : "playNewEngine")
                : s.Phase == ShaderPhase.Queued && warmGame != null ? T("playAfterGame",warmGame.Title) : T("playNotReady");
        } else if (s.Phase == ShaderPhase.Partial) { face.Status = T("playPartly"); face.Tone = "Amber"; }
        if (face.Sub.Length == 0) face.Sub = ConsoleSub(g);
        return face;
    }
    PlayFace RunFace(GameEntry g,ShaderState s) {
        bool still = s.Phase == ShaderPhase.Stalled;
        return new PlayFace { Look = still ? PlayLook.Again : PlayLook.Work, Icon = still ? "refresh-cw" : "zap", Label = still ? T("shadersRetry") : ShaderWord(s), Sub = ShaderSub(s),
            Fill = s.Percent ?? 0, Status = T(still ? "playRetryKept" : "playWhilePreparing"), Tone = still ? "Danger" : "Accent",
            Act = still ? (Action)delegate { DoShaders(g,ShaderAct.Retry); } : delegate { OpenShaders(g); } };
    }
    PlayFace LiveFace(GameEntry g) {
        var s = journalSession;
        bool starting = s != null && !s.Ended && !s.InGame;
        var span = Now - playStarted;
        var face = new PlayFace { Look = PlayLook.Live, Icon = "live", Tone = "Teal", Stops = true, Act = delegate { if (!demo) ShowJournal(true); },
            Label = T("playLive"), Sub = span.TotalMinutes < 1 ? T("journalRunning") : T("playTime",MinutesText((int)span.TotalMinutes)),
            Status = T("playSince",playStarted.ToLocalTime().ToString("t",locale.Culture),TourPanelKey()) };
        if (!starting) return face;
        face.Label = T(s.Startup == "loading" ? "phaseLoading" : "phaseStarting");
        face.Sub = s.Startup == "shaders" && s.StartTotal > 0 ? T("playStartShaders",Grouped(s.StartDone),Grouped(s.StartTotal)) : ConsoleName(SessionConsoleOf(g) ?? NextConsoleOf(g));
        face.Status = T("playStarting",TourPanelKey());
        face.Stops = !SkipOffered(s,startSkipped);
        return face;
    }
    PlayFace BenchFace() {
        return new PlayFace { Look = PlayLook.Live, Icon = "live", Tone = "Teal", Stops = true, Label = T("playBench"), Sub = benchSaid ?? T("phaseLoading"),
            Status = T("playBenchStatus"), Act = delegate { OpenTab(playGame,"performance"); } };
    }
    string Shut(GameEntry g,out string more) {
        more = null;
        if (playing) { more = T("playOneGame"); return T("playOther",playGame.Title); }
        if (!demo && Requirements.WindowsTooOld(Requirements.WindowsBuildNow())) { more = T("windowsRequired"); return T("playOldWindows"); }
        if (!GameThere(g)) { more = T("playGameMissing"); return T("playNoFolder"); }
        if (working) { more = T("playSoon"); return T("playBusy"); }
        return null;
    }
    static string FirstLine(string s) {
        if (String.IsNullOrEmpty(s)) return s;
        int at = s.IndexOfAny(new[]{'\n','\r'});
        return at < 0 ? s : s.Substring(0,at);
    }
    List<string> ActiveMods(GameEntry g) {
        var effective = prefs.For(g);
        return (effective.mods ?? new List<string>()).Concat(effective.scriptHooks ?? new List<string>()).Select(p => Path.GetFileNameWithoutExtension((p ?? "").TrimEnd('\\','/'))).ToList();
    }
    string ConsoleSub(GameEntry g) {
        string console = ConsoleName(NextConsoleOf(g));
        int mods = ActiveMods(g).Count;
        return mods == 0 ? console : mods == 1 ? T("playModsOne",console) : T("playMods",console,mods);
    }

    bool UpdateFirst { get { return feedReady != null && warmGame == null && !playing; } }
    void UpdateThenPlay(GameEntry g) {
        if (demo || feedReady == null) return;
        prefs.updatePlay = new UpdatePlay { path = g.path, version = feedReady, at = DateTime.UtcNow.Ticks };
        Persist();
        FeedRestart();
    }
    void PlayAfterUpdate() {
        var asked = prefs.updatePlay;
        if (asked == null) return;
        prefs.updatePlay = null; Persist();
        var g = prefs.library.FirstOrDefault(x => Files.Names.Equals(x.path,asked.path));
        long passed = DateTime.UtcNow.Ticks - asked.at;
        if (g == null || asked.version != Product.Version || passed < 0 || passed > UpdatePlayFor.Ticks) return;
        Go("details",g);
        Launch(g);
    }

    void PlayPressed(GameEntry g) {
        var act = FaceOf(g).Act;
        if (act != null) act();
    }
    MenuEntry[] PlayMenu(GameEntry g) {
        var list = new List<MenuEntry>();
        if (playing && playGame == g) {
            if (SkipOffered(journalSession,startSkipped)) list.Add(new MenuEntry("zap",T("playSkip"),SkipStartShaders) { Line = T("skipStartShadersHint") });
            list.Add(new MenuEntry("scroll-text",T("playJournal"),delegate { if (!demo) ShowJournal(true); }) { Line = T("playJournalNote") });
            list.Add(new MenuEntry("circle-stop",T("playStop"),delegate { AskStop(g,bench); }) { Line = T("playStopNote"), Danger = true });
            return list.ToArray();
        }
        var s = ShadersOf(g);
        if (UpdateFirst) list.Add(new MenuEntry("play",T("playOld"),delegate { Launch(g); }) { Line = T("playOldNote") });
        foreach (var act in new[]{ ShaderAct.PrepareThenPlay, ShaderAct.PlayNow, ShaderAct.PrepareRest, ShaderAct.Pause })
            if (act != s.Main && s.Offers(act)) list.Add(ActEntry(g,act));
        if (s.Running && s.Offers(ShaderAct.Cancel)) list.Add(new MenuEntry("shrink",T("warmToTray"),ToTray) { Line = T("playTrayNote") });
        if (s.Offers(ShaderAct.Cancel)) list.Add(ActEntry(g,ShaderAct.Cancel));
        if (list.Count > 0) list.Add(MenuEntry.Rule);
        string unused, shut = EngineProblemNow() != null ? T("playRepair") : Shut(g,out unused);
        var mods = ActiveMods(g);
        list.Add(new MenuEntry("puzzle",T("playWithoutMods"),delegate { PlayWithoutMods(g); }) {
            Line = T("playModsOff",String.Join(", ",mods.Take(3)) + (mods.Count > 3 ? " +" + (mods.Count - 3) : "")), Off = mods.Count == 0 ? T("playNoMods") : shut });
        if (Benchmark.Available && Benchmark.Supports(g)) list.Add(new MenuEntry("gauge",T("playBenchAsk"),delegate { StartBenchmark(g); }) { Line = T("playBenchNote"), Off = shut });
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
    MenuEntry ActEntry(GameEntry g,ShaderAct act) { return new MenuEntry(ActIcon(act),ShaderActWord(act),delegate { DoShaders(g,act); }) { Line = ShaderActNote(act) }; }
    void ToTray() { if (demo) return; TrayStart(); Hide(); }
    void AskStop(GameEntry g,BenchRun run) {
        if (g == null) return;
        Ask(T(run == null ? "stopTitle" : "stopBenchTitle"),T(run == null ? "stopBody" : run.Configs != null ? "benchCfgStop" : run.Rounds > 1 ? "benchStopSeries" : "stopBenchBody"),
            T(run == null ? "stopGame" : "stopBench"),delegate { if (demo) return; stoppedByPlayer = true; StopSession(); },true,null,T(run == null ? "stopKeep" : "stopBenchKeep"));
    }
}
}
