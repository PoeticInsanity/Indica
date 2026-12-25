// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    GameEntry warmGame, warmThenPlay;
    WarmupProgress warmValue = new WarmupProgress();
    WarmClock warmClock = new WarmClock();
    DateTime warmStart;
    bool warmHadRead;
    int warmBefore;
    bool warmSkip, warmChecking, closeAfterWarmup;
    bool warmReading;
    int warmRead;
    readonly List<GameEntry> warmQueue = new List<GameEntry>();
    string WarmLog { get { return demo ? null : Path.Combine(home,"precompile-engine.log"); } }

    string Duration(double seconds) {
        if (seconds < 60) return T("etaSeconds",(int)Math.Max(1,Math.Ceiling(seconds)));
        return Played((long)Math.Ceiling(seconds / 60) * 60);
    }
    string FirstPrepTime() {
        if (!PaceMeasured(false)) return null;
        int count = prefs.library.Select(g => g.fullLeft > 0 ? g.fullLeft : g.manifestTotal).DefaultIfEmpty(0).Max();
        return PrepTime(count > 0 ? count : FirstPrep.TypicalPipelines,false);
    }
    bool PaceMeasured(bool essential) {
        return (warmGame == null || !WarmSnapshot.Live) && (essential ? prefs.essentialRate : prefs.prepRate) > 0;
    }
    string EssentialTime() {
        if (!PaceMeasured(true)) return null;
        int count = prefs.library.Select(g => g.essentialTotal).DefaultIfEmpty(0).Max();
        return PrepTime(count > 0 ? count : FirstPrep.TypicalEssential,true);
    }
    bool warmScoped;
    string Outstanding(GameEntry g) {
        int left = Math.Max(0,g.pipelines - g.prepared);
        if (g.shaders != "needed" || g.pipelines <= 0) return null;
        string text = g.prepared > 0 ? T("preparedOf",Grouped(g.prepared),Grouped(g.pipelines)) : T("pipelineCount",Grouped(g.pipelines));
        return left > 0 && PaceMeasured(g.essentialTotal > 0) ? locale.Listed(text,PrepTime(left,g.essentialTotal > 0)) : text;
    }
    string CompleteLine(GameEntry g) {
        if (g.shaders != "ready" || g.fullLeft <= 0) return null;
        bool queued = g.fullWanted && !WarmRetry.Blocked(g,true,Product.Version);
        if (!PaceMeasured(false)) return T(queued ? "completeQueuedPlain" : "completeLeftPlain",Grouped(g.fullLeft));
        return T(queued ? "completeQueued" : "completeLeft",Grouped(g.fullLeft),PrepTime(g.fullLeft,false));
    }
    GameEntry autoWarm, launchAfterWarm;
    BenchRun launchAfterWarmRun;
    int autoMade;
    void StartAutoWarm(GameEntry g) {
        if (demo || g == null || g.prepPaused || (WarmRetry.Blocked(g,false,Product.Version) && !g.WorldSincePrep) || !g.preload || !prefs.preload || !Product.PreloadAllowed || !Precompile.Available) return;
        if (working || RepairHolds || warmGame != null || warmQueue.Contains(g) || WindowsRefused(false) || EngineBusy(() => StartAutoWarm(g),true)) return;
        autoWarm = g;
        RunWarmup(g);
    }
    GameEntry bgWarm;
    readonly HashSet<GameEntry> bgHeld = new HashSet<GameEntry>();
    bool AutoPrepareAllowed { get { return !demo && CliRun == null && prefs.preload && (BackgroundProbe != null || (Product.PreloadAllowed && Precompile.Available)); } }
    bool CompleteAllowed { get { return !demo && CliRun == null && prefs.library.Any(x => x.fullWanted) && (BackgroundProbe != null || (Product.PreloadAllowed && Precompile.Available)); } }
    internal static Action<GameEntry> BackgroundProbe;
    internal static GameEntry NextBackground(IEnumerable<GameEntry> library,ICollection<GameEntry> held,Func<string,bool> exists) {
        bool full;
        return NextBackground(library,held,exists,out full);
    }
    internal static GameEntry NextBackground(IEnumerable<GameEntry> library,ICollection<GameEntry> held,Func<string,bool> exists,out bool full,bool essentials = true) {
        string release = Product.Version;
        var list = library.ToList();
        var g = essentials ? list.FirstOrDefault(x => x.autoPrepare && x.shaders != "ready" && x.preload && !x.prepPaused && !held.Contains(x) && !WarmRetry.Blocked(x,false,release) && exists(x.path)) : null;
        full = g == null;
        if (g == null) g = list.FirstOrDefault(x => CompleteDue(x) && !x.prepPaused && !held.Contains(x) && !WarmRetry.Blocked(x,true,release) && exists(x.path));
        return g;
    }
    internal static bool CompleteDue(GameEntry x) { return x.fullWanted && x.shaders == "ready" && (x.fullLeft > 0 || !x.fullChecked); }
    static bool LevelReady(GameEntry g,bool full) {
        return full ? g.fullChecked && g.fullLeft == 0 : g.shaders == "ready";
    }
    bool warmFull;
    System.Windows.Threading.DispatcherTimer prepGuard;
    bool warmEngine;
    DateTime? warmEngineAt;
    const int EngineGuardSeconds = 10;
    internal const int AmdThreadCap = 8;
    internal static Func<IEnumerable<int>> EnginePidsProbe;
    void StartPrepGuard() {
        warmEngine = false; warmEngineAt = null;
        if (demo) return;
        if (prepGuard == null) {
            prepGuard = new System.Windows.Threading.DispatcherTimer { Interval = TimeSpan.FromSeconds(2) };
            prepGuard.Tick += delegate { Guard(PrepGuardTick); };
        }
        prepGuard.Start();
    }
    internal void PrepGuardTick() {
        if (warmGame == null) { if (prepGuard != null) prepGuard.Stop(); return; }
        SayShaders(warmGame);
        EndStuck();
        HoldForRoom();
        if (!Precompile.ForeignNow(EnginePidsProbe ?? Product.EnginePids)) return;
        if (!warmEngine) {
            warmEngine = true; warmEngineAt = DateTime.UtcNow; warmSkip = true;
            Diagnostics.LauncherLog(home,"Preparation paused: another engine started" + Product.LiveEngines() + "; it goes on once no engine runs");
            UpdateWarm();
        } else if (warmEngineAt.HasValue && (DateTime.UtcNow - warmEngineAt.Value).TotalSeconds >= EngineGuardSeconds) {
            warmEngineAt = null; warmAborted = true;
            Precompile.Abort();
            Diagnostics.LauncherLog(home,"Preparation: its engine ended " + EngineGuardSeconds + " s after another engine started");
        }
    }
    internal static bool HoldAfter(bool failed,bool skipped,bool forPlay,bool forEngine,bool ready) {
        return failed || (skipped && !forPlay && !forEngine && !ready);
    }
    internal static int RunWorkers(string mode,bool full,bool waited,int processors) {
        if (waited) return mode == "gentle" ? Precompile.Workers("gentle",processors) : 0;
        if (full && !Precompile.CompleteCores) return mode == "fast" ? 0 : Precompile.Workers("gentle",processors);
        return Precompile.Workers(mode ?? "quiet",processors);
    }
    internal static int[] LiveWorkers(string mode,bool full,bool waited,int processors) {
        return new[]{ RunWorkers(mode,full,false,processors), RunWorkers(mode,full,waited,processors) };
    }
    int WorkersFor(bool full,bool waited) { return RunWorkers(Precompile.Intensity(prefs.warmMode),full,waited,Environment.ProcessorCount); }
    UIElement WarmModeChoice() {
        return Segmented(T("warmMode"),new[]{T("warmModeGentle"),T("warmModeQuiet"),T("warmModeFast")},
            Math.Max(0,Array.IndexOf(Precompile.Intensities,Precompile.Intensity(prefs.warmMode))),
            i => { prefs.warmMode = Precompile.Intensities[i]; Persist(); Guard(IntensityChanged); },Precompile.QuietForced != "1");
    }
    void IntensityChanged() {
        if (warmGame == null) return;
        string mode = Precompile.Intensity(prefs.warmMode);
        var live = LiveWorkers(mode,warmFull,warmThenPlay == warmGame,Environment.ProcessorCount);
        Precompile.SetWorkers(live[0],live[1]);
        Precompile.SetQuiet(Precompile.Discreet(mode));
        Precompile.SetClock(Precompile.FullClock(mode));
    }
    internal bool CompleteChosen { get { return prefs.prepLevel != "essential"; } }
    internal bool CompleteWaited(GameEntry g) {
        return g != null && CompleteChosen && g.preload && g.shaders == "ready" && !LevelReady(g,true);
    }
    void WaitComplete(GameEntry g) {
        if (!demo && (WindowsRefused(false) || EngineBusy(() => WaitComplete(g)))) { if (warmThenPlay == g && warmGame == null) warmThenPlay = null; return; }
        readThenPlay = false; warmThenPlay = g;
        RequestComplete(g);
        Guard(Persist);
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Play waits for the complete preparation of " + g.Title + " ("
            + (g.fullChecked ? g.fullLeft + " pipelines left" : "its rest to count first") + ")");
        RunWarmup(g,true);
    }
    internal string[] LevelNotes() {
        string essential = EssentialTime(), rest = FirstPrepTime();
        return new[]{essential,rest == null ? null : "+ " + rest};
    }
    internal void SetPrepLevel(bool complete) {
        if (CompleteChosen == complete) { if (complete) WarmAll(true); return; }
        prefs.prepLevel = complete ? "complete" : "essential";
        foreach (var g in prefs.library) { if (complete) RequestComplete(g); else g.fullWanted = false; }
        if (!complete && warmGame != null && warmFull && !warmSkip) {
            if (warmThenPlay == warmGame) GiveWay(warmGame,false,null);
            else { warmSkip = true; UpdateWarm(); }
        }
        Guard(Persist);
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Preparation level: " + (complete ? "Complete, every game's rest asked" : "Essential, no game's rest asked"));
        if (!complete || !ResumeBackground()) RefreshWarm();
    }
    void CompleteByDefault() {
        if (!CompleteChosen) return;
        int asked = 0;
        foreach (var g in prefs.library.Where(x => !x.fullWanted)) { g.fullWanted = true; asked++; }
        if (asked == 0) return;
        Persist();
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Preparation level: Complete, the rest of " + asked + " game(s) asked");
    }
    internal static void PrepLevelChecks(string home) {
        UiContext();
        var p = new Preferences { onboarded = true, language = "en" };
        var shell = new Shell(home,p,true);
        Demo.Fill(p);
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("prepLevel: " + what); };
        need(p.prepLevel == null && shell.CompleteChosen && p.library.Count > 1,"Complete by default");
        shell.SetPrepLevel(false);
        need(p.prepLevel == "essential" && !shell.CompleteChosen && p.library.All(g => !g.fullWanted),"Essential asks none");
        shell.SetPrepLevel(true);
        need(p.prepLevel == "complete" && shell.CompleteChosen && p.library.All(g => g.fullWanted),"Complete asks every game's rest");
        foreach (string level in new[]{ null, "essential" }) {
            string folder = Path.Combine(home,"level-" + (level ?? "default")); Directory.CreateDirectory(folder);
            var q = new Preferences { onboarded = true, language = "en", prepLevel = level };
            q.library.Add(new GameEntry { path = Path.Combine(folder,"before.exe"), shaders = "ready", essentialTotal = 5792, fullLeft = 96602, fullChecked = true });
            var start = new Shell(folder,q,false);
            bool asked = q.library.All(g => g.fullWanted);
            need(q.prepLevel == level && start.CompleteChosen == (level == null) && asked == (level == null),"a library from before, " + (level ?? "no level chosen") + ": rest asked " + asked);
        }
        p.essentialRate = 0; p.prepRate = 0;
        need(shell.LevelNotes().All(n => n == null),"no length before this PC measured its pace");
        p.essentialRate = 4.6; p.prepRate = 30;
        var notes = shell.LevelNotes();
        need(notes[0] != null && notes[1] != null && notes[1].StartsWith("+ "),"both lengths once measured, Complete's after Essential's");
        foreach (string code in Locale.Codes) {
            var words = new Locale(code);
            need(words.T("prepLevel").Length > 0 && (code == "en" || words.T("prepLevel") != new Locale("en").T("prepLevel")),"the words in " + code);
        }
        Console.WriteLine("prepLevel: Complete by default, a library from before asks every game's rest, Essential kept when chosen, lengths from this PC's pace only, the words in every language");
    }
    internal void WarmAll(bool onlyComplete) {
        if (!onlyComplete) foreach (var g in prefs.library.Where(x => x.shaders != "ready" && x != warmGame).ToList()) StartWarmup(g);
        if (!CompleteChosen) return;
        foreach (var g in prefs.library) { g.prepPaused = false; RequestComplete(g); }
        Guard(Persist);
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Complete asked for every game (" + prefs.library.Count(CompleteDue) + " with a rest to make or to count)");
        if (!ResumeBackground()) RefreshWarm();
    }
    void RequestComplete(GameEntry g) {
        g.fullWanted = true;
        bgHeld.Remove(g);
        if (warmGame != g && WarmRetry.Blocked(g,true,Product.Version)) WarmRetry.Finish(g,true);
    }

    void StartComplete(GameEntry g) {
        if (g == null) return;
        Unhold(g);
        RequestComplete(g);
        Guard(Persist);
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Complete preparation asked for " + g.Title + " (" + g.fullLeft + " pipelines left)");
        if (!GoOnPreparing()) RefreshWarm();
    }
    int PhysicalCores() {
        var hw = demo ? hardware : CurrentHardware();
        return hw != null && hw.physical > 0 ? hw.physical : Math.Max(1,Environment.ProcessorCount / 2);
    }
    double[] PrepSeconds(int count,bool essential) {
        return essential ? FirstPrep.EssentialSeconds(count,prefs.essentialRate,PhysicalCores(),WorkersFor(false,false)) : FirstPrep.Seconds(count,prefs.prepRate,PhysicalCores());
    }
    string PrepTime(int count,bool essential) {
        var s = PrepSeconds(count,essential);
        return s[0] == s[1] ? T("aboutTime",Duration(s[0])) : T("timeRange",Duration(s[0]),Duration(s[1]));
    }
    void PrepareOutdated(List<GameEntry> games,bool driver) {
        if (games.Count == 0) return;
        var mine = AutoPrepareAllowed ? games.Where(g => g.preload).ToList() : new List<GameEntry>();
        foreach (var g in mine) g.autoPrepare = true;
        if (mine.Count > 0) {
            Guard(Persist);
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,(AllBy(mine,"folder") ? "The engine runs from another folder" : driver ? "New graphics driver" : "New engine (shader cache key " + (CacheKey ?? "none") + ")")
                + ": the shaders of " + mine.Count + " game(s) prepared again in the background");
        }
        var left = games.Where(g => !mine.Contains(g)).ToList();
        var next = UpdatePlayed();
        left.Remove(next); mine.Remove(next);
        ReportOutdated(left,driver,mine);
        ResumeBackground();
    }
    bool ResumeBackground() {
        bool essentials = AutoPrepareAllowed;
        var look = NextEmptied();
        if (!(essentials || CompleteAllowed || look != null) || working || playing || RepairHolds || closeAfterPlay || warmGame != null || warmQueue.Count > 0 || launchAfterWarm != null) return false;
        if (BackgroundProbe == null && Hardware.Enabled && (detecting == null || !detecting.IsCompleted)) return false;
        if (afterEngines != null || afterEnding != null) return false;
        bool full = false;
        var g = look ?? NextBackground(prefs.library,bgHeld,File.Exists,out full,essentials);
        if (g == null) return false;
        if (BackgroundProbe != null) {
            if (EngineRunningProbe != null && EngineRunningProbe()) return false;
            TakeEmptied(look);
            bgWarm = g; warmGame = g; warmFull = full; BackgroundProbe(g); return true;
        }
        if (WindowsRefused(false) || EngineBusy(() => ResumeBackground(),true)) return false;
        TakeEmptied(look);
        bgWarm = g;
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Preparation in the background: " + g.Title + (full ? ", Complete (" + g.fullLeft + " left)" : g.prepared > 0 ? ", " + g.prepared + " of " + g.pipelines + " made before" : ""));
        RunWarmup(g,full);
        return true;
    }
    bool WarmFinishing {
        get { return !warmChecking && !warmReading && (warmValue.Finishing || (warmValue.Total > 0 && warmValue.Done == warmValue.Total)); }
    }
    internal static Action<GameEntry> WarmProbe;
    internal static bool NoWindowsNotice;
    void StartWarmup(GameEntry g) {
        if (WarmProbe != null) { WarmProbe(g); return; }
        if (CopyRefused(g)) return;
        if (working || (g == warmGame && !warmSkip) || warmQueue.Contains(g)) return;
        if (!demo && (WindowsRefused(false) || EngineBusy(() => StartWarmup(g)))) return;
        Unhold(g);
        if (warmGame != null && !demo && (warmGame == bgWarm || warmGame == autoWarm)) { Ahead(g); return; }
        if (warmGame != null || demo || RepairHolds) { warmQueue.Add(g); RefreshWarm(); return; }
        RunWarmup(g);
    }
    void WarnLow() { Guard(WarnLowDisk); Guard(WarnLowMemory); }
    readonly HashSet<string> lowDiskSaid = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
    void WarnLowDisk() {
        if (demo) return;
        string cacheRoot = null, driverRoot = FormerFolders.Drive(DriverCache.Folder);
        foreach (var where in new[]{prefs.ActiveCache,Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData)}) {
            string root = FormerFolders.Drive(where);
            if (root.Length == 0) continue;
            bool cache = cacheRoot == null;
            if (cache) cacheRoot = root;
            else if (String.Equals(root,cacheRoot,StringComparison.OrdinalIgnoreCase)) continue;
            long? free = Requirements.FreeBytes(where);
            if (!free.HasValue || !LowDisk(free.Value) || !lowDiskSaid.Add(root)) continue;
            string body = T("diskValue",Size(free.Value),root) + Period + (cache ? T("adviceDisk",Requirements.FreeWarnGiB) : T("lowDiskDriver",Requirements.FreeWarnGiB));
            if (String.Equals(root,driverRoot,StringComparison.OrdinalIgnoreCase)) {
                long old = DriverCache.Census(DriverCache.Folder).OldBytes;
                if (old > 0) body = Follow(body,T("lowDiskDriverOld",Size(old)));
            }
            Toast(T("lowDiskTitle"),body,Hardware.GiB(free.Value) < Requirements.FreeFailGiB ? "error" : "info");
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Low disk space on " + root + ": " + free.Value / (1L << 20) + " MB free (" + (cache ? "the cache" : "the graphics driver's cache") + ")");
        }
    }
    internal const long PrepRoom = 1L << 30;
    internal static Func<string,long?> FreeProbe;
    Problem warmShort;
    Problem PrepShort() {
        if (demo || !Product.Enabled("COROQ_PREP_ROOM")) return null;
        foreach (string where in new[]{prefs.ActiveCache,DriverCache.Folder}) {
            long? free = (FreeProbe ?? Requirements.FreeBytes)(where);
            if (free.HasValue && free.Value < PrepRoom)
                return new Problem("prepNoRoom",FormerFolders.Drive(where),Size(free.Value));
        }
        return null;
    }
    void HoldForRoom() {
        if (warmSkip || (warmShort = PrepShort()) == null) return;
        warmSkip = true;
        Diagnostics.LauncherLog(home,"Preparation stopped: " + warmShort.Args[1] + " left on " + warmShort.Args[0] + "; what is made is kept (COROQ_PREP_ROOM=0: it goes on)");
        UpdateWarm();
    }
    internal static bool LowDisk(long freeBytes) { return Hardware.GiB(freeBytes) < Requirements.FreeWarnGiB; }
    async void RunWarmup(GameEntry g,bool full = false) {
        string console = warmOn = PrepConsole(g);
        warmGame = g; warmFull = full; warmScoped = false; warmValue = new WarmupProgress(); warmClock = new WarmClock(); warmStart = Now; warmSkip = false; warmChecking = true;
        warmHadRead = false; warmBefore = 0; warmYield = false; warmAborted = false; warmStopAt = null; warmPace = new PaceMeter(); warmShort = null;
        prepFailures.Remove(g);
        bool look = emptiedLook == g; emptiedLook = null; emptied.Remove(g);
        bool resumed = warmResumed == g;
        if (resumed) warmResumed = null;
        string failure = null, notice = null, kind = "success";
        int deferred = 0;
        var finish = full && bgWarm == g && CliRun == null && !demo ? PrepFinishState.Begin(home,g) : null;
        try {
            StartPrepGuard();
            if (WarmSnapshot.Live) Guard(RefreshWarm); else RefreshWarm();
            warmShort = PrepShort();
            if (warmShort != null) throw warmShort;
            if (!look) WarnLow();
            WarmRetry attempt = null;
            if (WarmRetry.Enabled && !look) {
                if (autoWarm == g && g.WorldSincePrep) WarmRetry.Finish(g,false);
                attempt = WarmRetry.Begin(g,full,bgWarm == g || autoWarm == g || resumed,Product.Version);
                Persist();
            }
            var game = Installation.Select(g.path); GameFolder.Apart(game.Root,prefs);
            var effective = prefs.For(g);
            bool night = dark; var hw = CurrentHardware(); var loc = locale; string log = WarmLog, cache = prefs.ActiveCache;
            string titleHome = TitleHome(g);
            try { GraphicsSettings.Ensure(titleHome,prefs.language); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
            string graphicsFile = demo ? null : GraphicsSettings.PathIn(titleHome);
            if (ReadsFirst(g,full)) {
                warmReading = true; warmHadRead = true; warmRead = 0; warmChecking = false; warmStart = Now; RefreshWarm();
                int code;
                try {
                    code = await ObserveWarm<int,int>(n => { warmRead = n; UpdateWarm(); },
                        read => Precompile.ReadShaders(game,effective,loc,night,hw,console,read,() => warmSkip,log,graphicsFile,home));
                } finally { warmReading = false; }
                Diagnostics.LauncherLog(home,"First launch: the game's shaders read (" + warmRead + " pipelines), engine exit code " + code + (warmSkip ? ", skipped" : ""));
                if (CliReadEnded != null) CliReadEnded(code,warmRead,warmSkip,(Now - warmStart).TotalSeconds);
                if (warmSkip) { Persist(); goto Done; }
                if (code == 3) throw new Problem("warmupReadStopped",code.ToString(System.Globalization.CultureInfo.InvariantCulture));
                if (code != 0) throw new Problem("warmupReadFailed",code.ToString(System.Globalization.CultureInfo.InvariantCulture));
                readForPlay.Add(ReadKey(g));
                if (ReadsForPlay(g)) goto Done;
                warmChecking = true; RefreshWarm();
            }
            ManifestCount found = null; ScopeCount scoped = null;
            string scope = full ? null : Precompile.Essential;
            long checkedWorld = g.worldAt;
            int? total = await Task.Run(() => Precompile.Check(game,effective,loc,night,hw,console,log,graphicsFile,m => found = m,scope,s => scoped = s));
            if (finish != null) finish.Checked(total);
            if (total.HasValue && Diagnostics.Enabled) Diagnostics.LauncherLog(home,PrepStateLog.Counted(g.Title,full,total.Value,scoped));
            warmChecking = false;
            if (found != null) g.On(console,delegate { g.manifestTotal = found.Total; g.manifestBuildable = found.Buildable; g.manifestWaiting = found.Waiting; g.manifestRefused = found.Total == 0; });
            if (warmSkip) { Persist(); goto Done; }
            if (found != null && Precompile.NothingRead(found.Total,found.Buildable,found.Total == 0)) {
                if (!full) { g.shaders = "never"; g.prepared = 0; g.waiting = 0; g.prepPartial = false; }
                Persist();
                throw new Problem("warmupNotRead");
            }
            if (!total.HasValue) throw new Problem("warmupFailed");
            warmScoped = scoped != null;
            if (scoped != null) g.essentialTotal = scoped.Total;
            if (full) {
                if (total.Value == 0) {
                    g.fullLeft = 0; g.fullChecked = true; notice = "completeDone";
                    if (found != null) deferred = found.Waiting;
                    Persist(); goto Done;
                }
                warmBefore = found != null ? Math.Max(0,found.Buildable - total.Value) : 0;
                warmValue = new WarmupProgress { Total = total.Value }; warmStart = Now; warmClock = new WarmClock(); warmClock.Add(0,0); RefreshWarm();
                bool waited = warmThenPlay == g;
                int workers = WorkersFor(true,waited);
                var made = await ObserveWarm<WarmupProgress,WarmupProgress>(ShowWarmProgress,
                    report => Precompile.Run(game,effective,loc,night,hw,console,total.Value,report,() => warmSkip,log,graphicsFile,!waited,null,workers,finish));
                double spent = (Now - warmStart).TotalSeconds;
                LearnPace(true);
                bool ended = Precompile.Whole(made);
                g.On(console,delegate {
                    g.prepLast = PrepLast.Of("complete",ended ? "done" : made.Skipped ? "paused" : "partial",total.Value,made,
                        made.Listed > 0 ? made.Listed - total.Value : g.essentialTotal,spent,console ?? prefs.console,DateTime.UtcNow);
                    g.fullLeft = ended ? 0 : Math.Max(0,made.Total - made.Done);
                    g.fullChecked = !WarmSnapshot.Enabled || !made.Skipped;
                });
                notice = ended ? "completeDone" : null;
                if (ended) deferred = made.Missing ?? made.Waiting;
                Persist();
                goto Done;
            }
            Stamp(g,hw);
            if (look && !Precompile.AlreadyPrepared(g,total.Value)) {
                if (!TellEmptied(g,total.Value)) goto Done;
                WarnLow();
                attempt = WarmRetry.Begin(g,false,true,Product.Version);
                Persist();
            }
            if (Precompile.AlreadyPrepared(g,total.Value)) {
                bool recorded = Precompile.HasRecipes(cache,console);
                if (Precompile.HasPreparedSet(recorded,found,scoped,total.Value)) {
                    Precompile.RecordAlreadyPrepared(g,scoped,total.Value);
                    if (WarmRetry.Enabled && total.Value == 0) g.prepCheckedWorldAt = Math.Max(g.prepCheckedWorldAt,checkedWorld);
                    notice = g.PartlyPrepared ? "warmupPartial" : "warmupDone";
                }
                else {
                    g.shaders = "never"; g.prepared = 0; notice = "warmupNothingYet"; kind = "info";
                    if (WarmRetry.Enabled) g.autoPrepare = false;
                }
                if (look) notice = null;
            } else {
                int preparedBefore = g.prepared;
                warmBefore = scoped != null ? Math.Max(0,scoped.Total - total.Value) : 0;
                warmValue = new WarmupProgress { Total = total.Value }; warmStart = Now; warmClock = new WarmClock(); warmClock.Add(0,0); RefreshWarm();
                bool quiet = (Precompile.Intensity(prefs.warmMode) != "fast" || autoWarm == g || bgWarm == g) && warmThenPlay != g;
                int workers = WorkersFor(false,warmThenPlay == g);
                int crashes = 0;
                var result = await ObserveWarm<WarmupProgress,WarmupProgress>(ShowWarmProgress,
                    report => Precompile.Twice(() => Precompile.Run(game,effective,loc,night,hw,console,total.Value,report,() => warmSkip,log,graphicsFile,quiet,scoped != null ? scope : null,workers),
                    () => warmSkip,n => crashes = n,delegate {
                        if (attempt != null) Dispatcher.Invoke(new Action(delegate { attempt.UseRetry(); Persist(); }));
                    }));
                if (crashes > 0) Diagnostics.LauncherLog(home,"Preparation of " + g.Title + ": the engine ended with an error " + (crashes == 1 ? "once, started again" : "twice, left partial")
                    + " (" + warmValue.Done + " of " + warmValue.Total + ")");
                bool crashedTwice = result == null;
                if (result == null) result = Precompile.Crashed(warmValue,total.Value);
                double seconds = (Now - warmStart).TotalSeconds;
                LearnPace(scoped == null);
                bool whole = !crashedTwice && Precompile.Whole(result);
                bool partly = !crashedTwice && !whole && Precompile.Partial(result);
                int levelTotal = scoped != null ? scoped.Total : result.Listed;
                g.prepLast = PrepLast.Of(scoped != null ? "essential" : "all",whole ? "done" : partly ? "partial" : result.Skipped ? "paused" : "stopped",
                    total.Value,result,levelTotal > 0 ? levelTotal - total.Value : preparedBefore,seconds,console ?? prefs.console,DateTime.UtcNow);
                autoMade = result.Done;
                if (crashedTwice) {
                    if (autoWarm != g) g.On(console,delegate { g.shaders = "needed"; g.prepPartial = false; g.waiting = 0; g.pipelines = warmBefore + total.Value; g.prepared = warmBefore + Math.Min(result.Done,total.Value); });
                    Persist();
                    throw new Problem("warmupCrashedTwice",Grouped(Math.Min(result.Done,total.Value)),Grouped(total.Value));
                }
                if (autoWarm == g && !whole && !partly) { Persist(); goto Done; }
                g.On(console,delegate {
                    Precompile.Record(g,result,warmBefore);
                    if (result.Done > 0) g.gamesSincePrep = 0;
                });
                if (whole && scoped != null) {
                    if (WarmSnapshot.Enabled) { warmValue = result.Copy(); warmValue.Finishing = true; UpdateWarm(); }
                    int? rest = await Task.Run(() => Precompile.Check(game,effective,loc,night,hw,console,log,graphicsFile));
                    if (rest.HasValue) g.On(console,delegate { g.fullLeft = rest.Value; g.fullChecked = true; });
                }
                g.On(console,delegate {
                    notice = partly || g.PartlyPrepared ? "warmupPartial" : g.shaders == "ready" ? "warmupDone" : "warmupStopped";
                    kind = g.shaders == "ready" && !partly ? "success" : "info";
                });
            }
            Persist();
            Done:
            bool finished = false;
            g.On(console,delegate {
                if (notice == "warmupDone") deferred = g.prepMissing;
                finished = WarmRetry.Enabled && ((warmSkip && !WarmBarren) || ReadsForPlay(g) || LevelReady(g,full));
                if (finished) WarmRetry.Finish(g,full);
            });
            if (WarmSnapshot.Enabled && deferred > 0 && (notice == "completeDone" || notice == "warmupDone")) notice = "warmDeferredDone";
            if (finished) Persist();
        } catch (Exception ex) { failure = RunFailure(ex); }
        bool again = warmAgain == g;
        if (failure != null && (again || warmAborted)) {
            failure = null;
            g.On(console,delegate {
                KeepRun(g,full);
                if (!WarmBarren) WarmRetry.Finish(g,full);
            });
            Guard(Persist);
        }
        if (failure != null && warmShort == null) warmShort = PrepShort();
        if (warmShort != null && !again) failure = locale.Error(warmShort);
        bool plays = !again && ReadsForPlay(g);
        if (plays && failure != null) { ShadersLog("Play now: the game's shaders were not read, it starts without them: " + failure); failure = null; }
        if (look && failure != null && g.ReadyOn(console)) { ShadersLog("What is left to prepare is not counted: " + failure); failure = null; }
        warmGame = null; warmChecking = false; warmFull = false;
        if (WarmSnapshot.Live && prepGuard != null) prepGuard.Stop();
        if (CliWarmEnded != null) { var ended = CliWarmEnded; CliWarmEnded = null; ended(g,failure); }
        Guard(delegate { DriverCacheAfterRun(g); });
        bool moved = ShaderPrep.PerConsole && g.console != console, reached = false, done = false, settled = false;
        string count = null;
        g.On(console,delegate {
            settled = g.shaders == "ready" && (g.autoPrepare || g.staleBy != null);
            if (settled) { g.autoPrepare = false; g.staleBy = null; }
            reached = LevelReady(g,WarmRetry.Enabled && full); done = LevelReady(g,full);
            count = g.prepared + " of " + g.pipelines;
        });
        if (settled) Guard(Persist);
        bool background = bgWarm == g;
        bool forPlay = launchAfterWarm != null || closeAfterWarmup || warmYield;
        if (look && warmSkip && (forPlay || warmEngine)) emptiedSeen.Remove(console);
        warmAgain = null;
        bool held = !again && !moved && !plays && HoldAfter(failure != null,warmSkip,forPlay,warmEngine,reached);
        if (held) bgHeld.Add(g);
        if (failure != null && !moved) prepFailures[g] = failure;
        bool goesOn = moved && failure == null && warmThenPlay == g;
        bool own = !background && !full && failure == null && !LevelReady(g,false) && !g.prepPaused && !warmQueue.Contains(g) && !goesOn;
        if (own && closeAfterWarmup) { g.autoPrepare = true; Guard(Persist); }
        else if (own && (launchAfterWarm != null || warmYield || warmEngine)) {
            if (launchAfterWarm == null && !warmYield) warmResumed = g;
            warmQueue.Insert(warmYield && launchAfterWarm == null ? Math.Min(1,warmQueue.Count) : 0,g);
        }
        if (!background && held && Diagnostics.Enabled)
            Diagnostics.LauncherLog(home,"Preparation of " + g.Title + ": " + (failure != null ? "failed" : "paused by the player") + ", not taken up in the background until the next start"
                + " (" + count + ")");
        if (!background && !plays && Diagnostics.Enabled)
            Diagnostics.LauncherLog(home,PrepStateLog.RunEnd(autoWarm == g ? "after the session" : "in the foreground",g.Title,full,
                failure != null ? "failed" : warmSkip ? "paused" : "ended",warmValue,PrepStateLog.Level(prefs),g));
        if (background) {
            bgWarm = null;
            if (finish != null) finish.Released(g,failure != null,warmSkip,held);
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Preparation in the background of " + g.Title + ": " + (failure != null ? "failed, " + failure
                : again ? "started again by the player" : done ? "done" : moved ? "stopped, the game is on the other console now" : forPlay ? "paused for a game or the launcher's close, taken up again after it"
                : warmEngine ? "paused for another engine, taken up again once none runs" : "paused by the player until the next start")
                + " (" + count + ")");
        }
        if (again) {
            if (background) bgWarm = g;
            RunWarmup(g,full);
            return;
        }
        if (autoWarm == g) {
            autoWarm = null;
            if (failure != null && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Preparation after the session failed: " + failure);
            if (failure == null && autoMade > 0) Toast(T("warmAfterPlay",Grouped(autoMade)),g.Title,"success");
            autoMade = 0;
            if (launchAfterWarm != null) {
                var next = launchAfterWarm; var nextRun = launchAfterWarmRun; launchAfterWarm = null; launchAfterWarmRun = null;
                RefreshWarm(); LaunchAfterWarm(next,launchAfterWarmNow,nextRun); return;
            }
            if (closeAfterPlay || closeAfterWarmup) { closeAfterPlay = closeAfterWarmup = false; Close(); return; }
            if (!GoOnPreparing()) RefreshWarm();
            return;
        }
        if (launchAfterWarm != null) {
            var other = launchAfterWarm; var otherRun = launchAfterWarmRun; launchAfterWarm = null; launchAfterWarmRun = null;
            RefreshWarm(); LaunchAfterWarm(other,launchAfterWarmNow,otherRun); return;
        }
        if (plays && PlayRead(g)) return;
        if (goesOn && !closeAfterWarmup) {
            bool made = g.shaders == "ready";
            if (made && (warmSoon || !CompleteWaited(g))) { warmThenPlay = null; RefreshWarm(); LaunchAfterWarm(g,true,null); }
            else { warmBoth = CompleteChosen && !warmSoon && !made; RunWarmup(g,made); }
            return;
        }
        bool yielded = warmYield && warmSkip;
        bool fallback = full && failure != null && warmThenPlay == g && g.shaders == "ready";
        bool follows = !full && failure == null && !warmSkip && !warmSoon && warmThenPlay == g && CompleteWaited(g);
        if (failure != null) {
            if (!fallback) warmThenPlay = null;
            Toast(T("warmupFailedTitle"),g.Title + "\n" + failure,"error",Btn(T("logsFolder"),delegate { Reveal(home); },"Button","\uE838"));
        } else if (yielded) { }
        else if (follows) { }
        else if (background && notice == "warmupStopped") { }
        else if (notice == null) { }
        else if (notice == "warmDeferredDone") Toast(T(notice),g.Title + "\n" + T("prepWaitingWorld",Grouped(deferred)),"success");
        else if (notice == "completeDone") Toast(T("completeDone"),g.Title,"success");
        else if (notice == "warmupStopped") Toast(T("warmupStopped"),T("warmupPausedBody",g.Title,Grouped(Math.Max(0,g.pipelines - g.prepared))),"info");
        else if (notice == "warmupNothingYet") Toast(T("warmupNothingYetTitle"),T("prepLaunchOnce"),"info");
        else if (notice == "warmupPartial") Toast(T("warmupPartial"),g.Title + (LeftByPrep(g) != null ? "\n" + LeftByPrep(g) : ""),"info");
        else Toast(T(notice),g.Title,kind);
        if (!demo && !NoWindowsNotice && (!IsVisible || !IsActive || WindowState == WindowState.Minimized) && notice != null && !follows && !yielded) {
            Action notify = delegate {
                TrayStart();
                if (tray != null && notice == "warmDeferredDone")
                    tray.ShowBalloonTip(8000,T(notice),g.Title + "\n" + T("prepWaitingWorld",Grouped(deferred)),System.Windows.Forms.ToolTipIcon.Info);
                else if (tray != null) tray.ShowBalloonTip(8000,T(notice == "warmupDone" ? "warmupDone" : notice == "completeDone" ? "completeDone" : notice == "warmupStopped" ? "warmupStopped" : notice == "warmupPartial" ? "warmupPartial" : "warmupNothingYetTitle"),g.Title,System.Windows.Forms.ToolTipIcon.Info);
            };
            if (WarmSnapshot.Live) Guard(notify); else notify();
        }
        if (closeAfterWarmup) { closeAfterWarmup = false; Close(); return; }
        bool ready = full ? !warmSkip : g.shaders == "ready";
        if (warmThenPlay == g && !warmQueue.Contains(g) && !PlayAfterWarm(true,ready,failure != null && !fallback)) warmThenPlay = null;
        if (follows) { RefreshWarm(); Guard(delegate { WaitComplete(g); }); return; }
        if (warmThenPlay == g && !warmQueue.Contains(g)) {
            warmThenPlay = null;
            RefreshWarm(); LaunchAfterWarm(g,true,null);
            return;
        }
        if (!GoOnPreparing()) RefreshWarm();
    }
    internal static bool PlayAfterWarm(bool asked,bool ready,bool failed) { return asked && !failed && ready; }
    void NextWarm() {
        if (working || RepairHolds || warmGame != null || warmQueue.Count == 0 || EngineBusy(NextWarm,true)) { RefreshWarm(); return; }
        var next = warmQueue[0]; warmQueue.RemoveAt(0); RunWarmup(next);
    }
    void Stamp(GameEntry g,Hardware hw) {
        g.shaderBuild = BuildId == "unknown" ? null : BuildId;
        g.shaderCache = CacheKey;
        var gpu = hw == null ? null : hw.Preferred;
        g.shaderDriver = gpu == null ? null : gpu.driver;
        g.shaderPlace = EnginePlace;
        Guard(delegate { CacheKeeper.Note(prefs.ActiveCache,CacheKey); });
    }
    internal static string EngineFolderProbe;
    static string EnginePlace { get { return Product.Enabled("COROQ_PREP_PER_FOLDER") ? GameShortcut.Key(EngineFolderProbe ?? Engine.Folder) : null; } }
    string CacheKey { get { return build == null || String.IsNullOrEmpty(build.cache_digest) ? null : build.cache_digest; } }
    void CacheTidy() {
        if (demo) return;
        string cache = prefs.ActiveCache;
        try {
            string before = CacheKeeper.Recorded(cache);
            if (Directory.Exists(cache) && CacheKeeper.Note(cache,CacheKey) && Diagnostics.Enabled)
                Diagnostics.LauncherLog(home,"Shader cache: made with the key " + (before ?? "of no record") + ", the engine's is " + CacheKey + "; the cache stays, the engine makes again in it what changed");
        } catch (Exception e) {
            if (!(e is IOException || e is UnauthorizedAccessException || e is Problem)) throw;
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Shader cache: its key not recorded: " + e.Message);
        }
        if (!(EnginePidsProbe != null ? EnginePidsProbe() : Product.EnginePids()).Any()) DeleteOldCache(null);
    }
    void StoreTidy() {
        if (demo || CliRun != null || !StoreClean.Enabled || !StoreClean.Automatic) return;
        var places = StoreClean.Places.Of(prefs,home);
        Func<bool> busy = () => (EnginePidsProbe != null ? EnginePidsProbe() : Product.EnginePids()).Any();
        var worker = new System.Threading.Thread(() => {
            try { StoreClean.Run(places,busy,DateTime.UtcNow,line => { if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,line); }); }
            catch (Exception e) { if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Storage: not cleaned (" + e.GetType().Name + "): " + e.Message); }
        }) { IsBackground = true, Priority = System.Threading.ThreadPriority.Lowest };
        worker.Start();
    }
    bool oldCacheDeleting;
    void DeleteOldCache(Action done) {
        string cache = prefs.ActiveCache;
        if (oldCacheDeleting || CacheKeeper.Old(cache).Count == 0) { if (done != null) done(); return; }
        oldCacheDeleting = true;
        var worker = new System.Threading.Thread(() => {
            string said;
            try {
                long bytes = CacheKeeper.OldSize(cache);
                CacheKeeper.DeleteOld(cache);
                said = "Shader cache: old shaders deleted (" + (bytes >> 20) + " MB)";
            } catch (Exception e) { said = "Shader cache: old shaders not deleted yet (" + e.GetType().Name + "): " + e.Message; }
            Dispatcher.BeginInvoke(new Action(() => {
                oldCacheDeleting = false;
                if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,said);
                if (done != null) Guard(done);
            }));
        }) { IsBackground = true, Priority = System.Threading.ThreadPriority.BelowNormal };
        worker.Start();
    }
    internal static bool EngineOutdated(string preparedCache,string preparedBuild,string cacheNow,string buildNow) {
        if (cacheNow != null && preparedCache != null) return preparedCache != cacheNow;
        return preparedBuild != null && buildNow != "unknown" && preparedBuild != buildNow;
    }
    static void Outdate(GameEntry g,string by) { g.shaders = "needed"; g.prepared = 0; g.fullChecked = false; g.prepPaused = false; g.staleBy = by; }
    bool OutdatedNow(GameEntry g,Gpu gpu,ref bool adopted) {
        if (g.shaders != "ready") return false;
        bool engine = EngineOutdated(g.shaderCache,g.shaderBuild,CacheKey,BuildId);
        if (!engine && g.shaderCache == null && CacheKey != null) { g.shaderCache = CacheKey; adopted = true; }
        bool driver = g.shaderDriver != null && gpu != null && gpu.driver != null && g.shaderDriver != gpu.driver;
        string place = gpu != null && gpu.vendor == 0x10DE ? EnginePlace : null;
        if (!engine && !driver && place != null && g.shaderPlace == null) { g.shaderPlace = place; adopted = true; }
        bool moved = place != null && g.shaderPlace != null && g.shaderPlace != place;
        if (!engine && !driver && !moved) return false;
        Outdate(g,engine ? "engine" : driver ? "driver" : "folder");
        return true;
    }
    List<GameEntry> Outdated(Hardware hw) {
        var gpu = hw == null ? null : hw.Preferred;
        var found = new List<GameEntry>();
        bool changed = false;
        foreach (var g in prefs.library) {
            if (OutdatedNow(g,gpu,ref changed)) found.Add(g);
            if (g.preps != null && ShaderPrep.PerConsole) foreach (string other in g.preps.Keys.ToList())
                g.On(other,delegate { if (OutdatedNow(g,gpu,ref changed)) { g.autoPrepare = AutoPrepareAllowed && g.preload; changed = true; } });
        }
        if (changed && found.Count == 0 && !demo) Guard(Persist);
        return found;
    }
    static bool AllBy(IEnumerable<GameEntry> games,string cause) { return games.All(g => g.staleBy == cause); }
    string ShadersAgain(List<GameEntry> auto) {
        int threads = ShaderThreads(WorkersFor(false,false));
        return locale.Listed(T("shadersAgainAuto"),ShaderTimeText(auto.Select(g => ShaderTimeFor(g,false,threads)).Aggregate((a,b) => a.Plus(b))));
    }
    void ReportOutdated(List<GameEntry> games,bool driver,List<GameEntry> auto = null) {
        var lines = new List<string>();
        if (auto != null && auto.Count > 0) lines.Add(ShadersAgain(auto));
        if (games.Count > 0) lines.Add(T("shadersAgainYou",games.Count));
        if (lines.Count == 0) return;
        var all = games.Concat(auto ?? new List<GameEntry>()).ToList();
        outdatedTitle = T(AllBy(all,WindowsCache.Cause) ? "cacheEmptiedTitle" : AllBy(all,"folder") ? "folderChangedTitle" : driver ? "driverUpdatedTitle" : "engineUpdatedTitle"); outdatedLine = String.Join("\n",lines);
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,outdatedTitle + ": " + String.Join(", ",lines));
        if (updated && !driver) { updatedShaders = lines[0]; return; }
        Border notice = null;
        outdatedPrepare = games.Count == 0 ? null : Btn(T("warmUp"),delegate { PrepareAgain(games); if (notice != null) Dismiss(notice); },"Primary","\uE945");
        outdatedFollow = auto == null || auto.Count == 0 ? null : Btn(T("prepFollow"),delegate { OpenShaders(auto[0]); if (notice != null) Dismiss(notice); },"Button");
        notice = Toast(outdatedTitle,outdatedLine,"update",outdatedPrepare ?? outdatedFollow,true,outdatedPrepare != null ? outdatedFollow : null);
    }
    internal Button outdatedPrepare, outdatedFollow;
    internal string outdatedTitle, outdatedLine;
    void PrepareAgain(List<GameEntry> games) {
        foreach (var g in games.Where(x => prefs.library.Contains(x) && x.shaders != "ready")) StartWarmup(g);
        OpenShaders(games[0]);
    }
    void RefreshWarm() {
        kept.Clear();
        bool said = SayShaders();
        if (working || stage == null) return;
        if (SetupShowsShaders) RenderPage(false); else if (!said) SayPlay();
        RefreshRail();
    }
    void UpdateWarm() { SayShaders(warmGame); }

    string FirstStateOf(GameEntry g) {
        if (demo) return g.shaders == "never" ? "beforeGame" : "recorded";
        return Kept("first|" + g.console + "|" + g.path,() => Precompile.FirstState(Precompile.HasRecipes(prefs.ActiveCache,g.console),Precompile.ManifestIn(Engine.Folder,g.console) != null,g.manifestRefused));
    }
}

internal static class ThenPlayChecks {
    internal static void Run() {
        var table = new[]{
            Tuple.Create(true,true,false,true),
            Tuple.Create(true,false,false,false),
            Tuple.Create(true,true,true,false),
            Tuple.Create(true,false,true,false),
            Tuple.Create(false,true,false,false) };
        foreach (var row in table)
            if (Shell.PlayAfterWarm(row.Item1,row.Item2,row.Item3) != row.Item4)
                throw new InvalidOperationException("thenPlay: asked " + row.Item1 + ", ready " + row.Item2 + ", failed " + row.Item3);
        Console.WriteLine("thenPlay: " + table.Length + " cases");
    }
}

internal static class AfterSession {
    internal enum Step { Wait, Run, Played, GiveUp }
    internal static readonly TimeSpan Every = TimeSpan.FromSeconds(10);
    internal static readonly TimeSpan Longest = TimeSpan.FromHours(12);
    internal static Step Next(EngineState engines,bool playing,TimeSpan waited) {
        if (playing) return Step.Played;
        if (engines != EngineState.Live) return Step.Run;
        return waited >= Longest ? Step.GiveUp : Step.Wait;
    }
}

internal static class AfterSessionChecks {
    internal static void Run() {
        var cases = new[]{
            Tuple.Create(EngineState.Live,false,TimeSpan.FromSeconds(10),AfterSession.Step.Wait,"a live engine: wait"),
            Tuple.Create(EngineState.None,false,TimeSpan.FromMinutes(3),AfterSession.Step.Run,"no engine any more: run"),
            Tuple.Create(EngineState.Ending,false,TimeSpan.FromMinutes(3),AfterSession.Step.Run,"an ending engine: run (the preparation waits for it)"),
            Tuple.Create(EngineState.Live,true,TimeSpan.FromMinutes(3),AfterSession.Step.Played,"a game started meanwhile"),
            Tuple.Create(EngineState.None,true,TimeSpan.FromMinutes(3),AfterSession.Step.Played,"a game started, its engine gone"),
            Tuple.Create(EngineState.Live,false,TimeSpan.FromHours(12),AfterSession.Step.GiveUp,"12 h of a live engine: given up") };
        foreach (var c in cases)
            if (AfterSession.Next(c.Item1,c.Item2,c.Item3) != c.Item4)
                throw new InvalidOperationException("afterSession: " + c.Item5 + ": " + AfterSession.Next(c.Item1,c.Item2,c.Item3));
        Console.WriteLine("afterSession: " + cases.Length + " cases");
    }
}
}
