// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Threading;

namespace Coroq {
internal sealed partial class Shell {
    const string MinimizeSwitch = "COROQ_LAUNCHER_MINIMIZE", StillSwitch = "COROQ_LAUNCHER_STILL", LeavesRamSwitch = "COROQ_LAUNCHER_LEAVES_RAM";
    readonly bool minimizeInGame = Environment.GetEnvironmentVariable(MinimizeSwitch) != "0" && !EngineSwitches.OffForLauncher(MinimizeSwitch,Engine.Folder);
    readonly bool stillInGame = Environment.GetEnvironmentVariable(StillSwitch) != "0" && !EngineSwitches.OffForLauncher(StillSwitch,Engine.Folder);
    readonly bool leavesRam = Environment.GetEnvironmentVariable(LeavesRamSwitch) != "0" && !EngineSwitches.OffForLauncher(LeavesRamSwitch,Engine.Folder);
    DispatcherTimer leaving;
    bool stilled, eased;
    enum GameWindow { Idle, Waiting, Automatic, Manual }
    GameWindow gameWindow;
    bool manualRestart, deferShared, quietJournal;
    bool quiet, quietWatched, minimizedForGame;
    WindowState restoreTo = WindowState.Normal;
    internal static readonly TimeSpan JournalEvery = TimeSpan.FromMilliseconds(200), JournalQuiet = TimeSpan.FromSeconds(1), LeavesAfter = TimeSpan.FromSeconds(10);
    internal static bool QuietFor(Preferences p) { return p != null && !p.stayOpenWhilePlaying; }
    internal static bool StillFor(JournalSession journal,int benchEvents,bool inUse) {
        return !inUse && !journal.Ended && !journal.EngineCode.HasValue && (journal.Startup == "world" || journal.WorldAt != 0 || benchEvents > 0);
    }

    void QuietStart(bool continuing = false) {
        quietJournal = false;
        if (!QuietFor(prefs)) return;
        if (minimizeInGame) {
            if (bench != null) return;
            if (warmGame != null || CliRun != null || !ShowInTaskbar || !IsVisible) return;
            gameWindow = WindowState == WindowState.Minimized || (continuing && manualRestart)
                ? GameWindow.Manual : GameWindow.Waiting;
        }
        if (!quietWatched) { quietWatched = true; StateChanged += delegate { Guard(QuietStateChanged); }; }
        if (minimizeInGame) return;
        if (ShowInTaskbar && WindowState != WindowState.Minimized) { restoreTo = WindowState; minimizedForGame = true; WindowState = WindowState.Minimized; }
        Hush();
    }
    void QuietTick(JournalSession journal) {
        if (gameWindow == GameWindow.Idle || !playing || quiet || !QuietFor(prefs)) return;
        if (journal.Ended || journal.EngineCode.HasValue || journal.Phase == "preparing" || journal.Startup == "shaders"
            || (journal.Startup != "world" && journal.WorldAt == 0) || warmGame != null || stoppedByPlayer) return;
        if (gameWindow == GameWindow.Waiting) {
            if (!IsVisible || !ShowInTaskbar || sessionChild == null) return;
            try { if (sessionChild.HasExited) return; }
            catch (InvalidOperationException) { return; }
            catch (System.ComponentModel.Win32Exception) { return; }
            restoreTo = WindowState;
            gameWindow = GameWindow.Automatic;
            WindowState = WindowState.Minimized;
        }
        if (WindowState == WindowState.Minimized) { quietJournal = true; Hush(); }
    }
    void StillTick(JournalSession journal) {
        bool drawn = playing && StillFor(journal,bench == null ? 0 : bench.Events,IsActive);
        stilled = stillInGame && drawn;
        SettleMotion();
        Ease(minimizeInGame && drawn && (bench != null || CliRun != null) && QuietFor(prefs));
    }
    void Ease(bool on) {
        if (eased == on) return;
        eased = on;
        if (padTimer != null) { if (on) padTimer.Stop(); else padTimer.Start(); }
        if (journalTimer != null) journalTimer.Interval = on ? JournalQuiet : JournalEvery;
        if (on) LeaveRamSoon(); else if (leaving != null) leaving.Stop();
        if (!demo && Diagnostics.Enabled) Diagnostics.LauncherLog(home,on ? "Launcher at rest during the run: its window stays, its timers are held" : "Launcher live again after the run");
    }
    void SettleMotion() { if (quiet || stilled) Motion.Hold(); else Motion.Release(); }

    void QuietStateChanged() {
        if (minimizeInGame) {
            if (gameWindow == GameWindow.Idle) return;
            if (gameWindow != GameWindow.Automatic || WindowState != WindowState.Minimized)
                gameWindow = GameWindow.Manual;
            if (WindowState != WindowState.Minimized) Wake();
            return;
        }
        if (!playing) { Wake(); return; }
        if (!QuietFor(prefs)) return;
        if (WindowState == WindowState.Minimized) Hush(); else Wake();
    }
    void EndSessionView(bool again) {
        sessionTimer.Stop();
        string where = demo || !playing || playGame == null ? null : TitleFolder(playGame);
        playing = false; playGame = null; sessionConsole = null; benchSaid = null;
        QuietEnd(again);
        if (where != null && LanguagePicked(where)) { SettingsChangedOutside(); Adopted(LanguageAt(where)); }
    }

    void QuietEnd(bool again) {
        stilled = false;
        SettleMotion();
        Ease(false);
        if (minimizeInGame) {
            bool restore = gameWindow == GameWindow.Automatic;
            manualRestart = again && gameWindow == GameWindow.Manual;
            gameWindow = GameWindow.Idle;
            Wake();
            if (restore && WindowState == WindowState.Minimized && IsVisible) RestoreGameWindow();
            return;
        }
        Wake();
        if (again || !minimizedForGame) return;
        minimizedForGame = false;
        if (WindowState == WindowState.Minimized) WindowState = restoreTo;
    }
    [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr window,int command);
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr window);
    void RestoreGameWindow() {
        const int SW_SHOWNOACTIVATE = 4;
        var handle = new WindowInteropHelper(this).Handle;
        if (handle == IntPtr.Zero) return;
        ShowWindow(handle,SW_SHOWNOACTIVATE);
        if (WindowState == WindowState.Minimized && !IsIconic(handle)) WindowState = WindowState.Normal;
        Activated -= MaximizeOnReturn;
        if (restoreTo == WindowState.Maximized && WindowState == WindowState.Normal)
            Activated += MaximizeOnReturn;
    }
    void MaximizeOnReturn(object sender,EventArgs e) {
        Activated -= MaximizeOnReturn;
        if (WindowState == WindowState.Normal) WindowState = WindowState.Maximized;
    }
    bool RestingInGame { get { return minimizeInGame && quiet; } }

    [DllImport("kernel32.dll")] static extern IntPtr GetCurrentProcess();
    [DllImport("kernel32.dll",EntryPoint = "K32EmptyWorkingSet")] static extern bool EmptyWorkingSet(IntPtr process);
    static long InRam() { using (var me = System.Diagnostics.Process.GetCurrentProcess()) return me.WorkingSet64; }
    void LeaveRamSoon() {
        if (!leavesRam || !playing) return;
        if (leaving == null) {
            leaving = new DispatcherTimer(DispatcherPriority.Background) { Interval = LeavesAfter };
            leaving.Tick += delegate { leaving.Stop(); if ((quiet || eased) && playing) LeaveRam(); };
        }
        leaving.Stop(); leaving.Start();
    }
    void LeaveRam() {
        long before = InRam();
        GC.Collect();
        bool left = EmptyWorkingSet(GetCurrentProcess());
        if (!demo && Diagnostics.Enabled)
            Diagnostics.LauncherLog(home,"Launcher " + (left ? "out of the RAM during the game: " : "still in the RAM: ") + (before >> 20) + " MB before, " + (InRam() >> 20) + " MB now");
    }

    internal void Hush() {
        if (quiet) return;
        quiet = true;
        SettleMotion();
        sessionTimer.Stop();
        if (padTimer != null) padTimer.Stop();
        if (minimizeInGame) {
            if (savesCalm != null) savesCalm.Stop();
            if (sharedTimer != null && sharedTimer.IsEnabled) { sharedTimer.Stop(); deferShared = true; }
        }
        if (journalTimer != null) journalTimer.Interval = JournalQuiet;
        LeaveRamSoon();
        if (!demo && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Launcher at rest during the game: window minimised, animations and timers held");
    }
    internal void Wake() {
        if (!quiet) return;
        quiet = false;
        if (leaving != null) leaving.Stop();
        SettleMotion();
        if (padTimer != null) padTimer.Start();
        if (minimizeInGame) {
            if (savesCalm != null && (savesDirty || historyDirty || shotsDirty)) savesCalm.Start();
            if (deferShared) { deferShared = false; sharedTimer.Start(); }
        }
        if (journalTimer != null) journalTimer.Interval = JournalEvery;
        if (playing) {
            SayPlay();
            if (!Motion.Still) sessionTimer.Start();
        }
        DrawOwed();
        if (!demo && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Launcher live again" + (playing ? " during the game" : " after the game"));
    }
}
}
