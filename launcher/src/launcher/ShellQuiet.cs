// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;

namespace Coroq {
internal sealed partial class Shell {
    const string MinimizeSwitch = "COROQ_LAUNCHER_MINIMIZE", StillSwitch = "COROQ_LAUNCHER_STILL";
    readonly bool minimizeInGame = Environment.GetEnvironmentVariable(MinimizeSwitch) != "0" && !EngineSwitches.OffForLauncher(MinimizeSwitch,Engine.Folder);
    readonly bool stillInGame = Environment.GetEnvironmentVariable(StillSwitch) != "0" && !EngineSwitches.OffForLauncher(StillSwitch,Engine.Folder);
    bool stilled;
    enum GameWindow { Idle, Waiting, Automatic, Manual }
    GameWindow gameWindow;
    bool manualRestart, deferShared, quietJournal;
    bool quiet, quietWatched, minimizedForGame;
    WindowState restoreTo = WindowState.Normal;
    internal static readonly TimeSpan JournalEvery = TimeSpan.FromMilliseconds(200), JournalQuiet = TimeSpan.FromSeconds(1);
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
        stilled = stillInGame && playing && StillFor(journal,bench == null ? 0 : bench.Events,IsActive);
        SettleMotion();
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
        string played = PlayedText, where = played == null ? null : TitleFolder(playGame);
        playing = false; playGame = null; sessionConsole = null; benchSaid = null;
        QuietEnd(again);
        if (where != null && played != playedSeen) Adopted(LanguageAt(where));
    }

    void QuietEnd(bool again) {
        stilled = false;
        SettleMotion();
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
        if (!demo && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Launcher at rest during the game: window minimised, animations and timers held");
    }
    internal void Wake() {
        if (!quiet) return;
        quiet = false;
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
