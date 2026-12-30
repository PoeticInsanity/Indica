// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class HeadlessPlay {
    // Loose hooks for Discord presence: a headless --play launch has no Shell window.
    // Seeded directly to the shared no-window presence module; tests/integrators may replace them.
    internal static Action<string,GraphicsSettings,DateTime> PresenceStarted = PresenceHeadless.Started;
    internal static Action PresenceEnded = PresenceHeadless.Ended;
    // Tests: stand in for starting the engine; returns its exit code.
    internal static Func<ProcessStartInfo,int> EngineProbe;
    internal static Action<JournalSession> JournalProbe;

    sealed class EngineRun {
        internal int Pid;
        internal string Error = "";
        internal JournalSession Journal;
    }

    static void Log(string home,string line) { if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,line); }

    static void Save(string home,Preferences prefs,Locale locale) {
        try { prefs.Write(home); }
        catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            Log(home,"Headless play: settings not written: " + (e is Problem ? locale.Error(e) : e.GetType().Name + ": " + e.Message));
        }
    }

    internal static int Run(string home,Preferences prefs,string path) {
        // A headless --play launch never carries a windowed Quick Play pending profile.
        QuickPlay.ClearPending();
        var previousPreferences = PresenceHeadless.ActivePreferences;
        PresenceHeadless.ActivePreferences = prefs;
        if (prefs != null) {
            AchievementsIntegration.BeginSession(home,prefs);
            AchievementsIntegration.Sync(home,prefs);
        }
        try { return Play(home,prefs,path); }
        catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            var locale = new Locale(prefs != null ? prefs.language : "en");
            try { Log(home,"Headless play: " + (e is Problem ? locale.Error(e) : e.GetType().Name + ": " + e.Message)); } catch (Exception) {}
            return 1;
        } finally {
            AchievementsIntegration.StopWatch();
            PresenceHeadless.ActivePreferences = previousPreferences;
        }
    }

    static int Play(string home,Preferences prefs,string path) {
        var locale = new Locale(prefs.language);
        bool dark = Materials.Contrast ? Materials.ContrastDark : prefs.theme == "dark" || (prefs.theme == "system" && Shell.SystemDark());
        Hardware hardware = null;
        if (Hardware.Enabled) {
            hardware = Hardware.Cached(home);
            if (hardware == null) {
                try { hardware = Hardware.Detect(); try { hardware.Save(home); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; } }
                catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; Log(home,"Headless play: hardware not read: " + e.Message); hardware = null; }
            }
        }
        NvProfile.RamBytes = hardware != null ? hardware.ram : (long?)null;
        List<Display> displays = null;
        Func<IList<Display>> monitors = delegate {
            if (displays == null) {
                try { displays = Displays.Read(); }
                catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; displays = new List<Display>(); }
            }
            return displays;
        };
        var installation = Installation.Select(path);
        GameFolder.Apart(installation.Root,prefs);
        var g = Library.Find(prefs,installation.Image);
        bool added = false;
        if (g == null && GameFolder.Enabled) {
            var stale = GameFolder.Stale(prefs,installation.Image,null);
            if (stale.Count == 1) {
                g = stale[0]; g.path = installation.Image;
                try { g.title = GamePackage.Read(installation.Root).Title; } catch (Problem) {}
                added = true;
            }
        }
        if (g == null) {
            if (prefs.library.Count >= Library.Limit) throw new Problem("libraryFull");
            g = new GameEntry { path = installation.Image, added = DateTime.UtcNow.Ticks, preload = prefs.preload, console = prefs.console, fullWanted = prefs.prepLevel != "essential" };
            try { g.title = GamePackage.Read(installation.Root).Title; } catch (Problem) {}
            prefs.library.Add(g);
            added = true;
        }
        if (added) { Save(home,prefs,locale); Log(home,"Game added to the library by --play: " + g.Title); }

        int quickRestarts = 0;
        while (true) {
            LaunchPrepared plan;
            try {
                plan = LaunchPrep.Prepare(home,prefs,locale,dark,hardware,monitors,g,null,null,null,prefs.safeLaunch,prefs.safeLaunch,false,false,null,prefs.preload && Product.PreloadAllowed && Precompile.Available,false);
            } catch (Exception e) {
                if (e is OutOfMemoryException) throw;
                Log(home,"Headless play: the launch preparation stopped: " + (e is Problem ? locale.Error(e) : e.GetType().Name + ": " + e.Message));
                return 1;
            }
            if (plan.ConsoleMoved) Log(home,"Headless play: console request from the game's settings taken: " + g.console);
            if (plan.AutoPrepare) g.autoPrepare = true;
            var command = plan.Command;
            command.EnvironmentVariables[SessionEnd.RelaunchEnv] = "1";
            LaunchPrep.StartSession(home,command);
            if (Diagnostics.Enabled) Diagnostics.RecordLaunch(home,command);
            if (plan.SpentCardDiagnostics) Log(home,"Detailed card diagnostics given to this game; back to off for the next one");
            DateTime started = DateTime.UtcNow;
            g.lastPlayed = started.Ticks;
            Save(home,prefs,locale);
            if (plan.GraphicsProblem != null) Log(home,"Headless play: the game's graphics settings were not saved: " + plan.GraphicsProblem);
            string sessionConsole = plan.LaunchConsole == "series-s" ? "series-s" : "series-x";
            var engineRun = new EngineRun { Journal = new JournalSession { Title = g.Title, Say = (key,args) => locale.T(key,args), Culture = locale.Culture } };
            int exit = 1;
            try {
                if (PresenceStarted != null) {
                    try { PresenceStarted(sessionConsole,plan.Graphics,started); }
                    catch (Exception e) { Log(home,"Headless play: presence start hook failed: " + e.Message); }
                }
                bool snapshots = Product.Enabled("COROQ_SAVE_HISTORY") && Product.Enabled("COROQ_SAVE_SNAPSHOTS");
                string history = PlayerProfiles.HistoryOf(prefs,home), buildId = Product.Build().patched_tree ?? "unknown";
                exit = Session.Run(prefs,history,buildId,snapshots,delegate { Product.HandForeground(); return StartEngine(home,command,engineRun); },(copy,e) => {
                    Log(home,"Saves: the copy " + copy + " was not made: " + e.GetType().Name + ": " + e.Message);
                },() => Product.Engines() != EngineState.None);
            } catch (Exception e) {
                if (e is OutOfMemoryException) throw;
                Log(home,"Headless play: the session stopped: " + (e is Problem ? locale.Error(e) : e.GetType().Name + ": " + e.Message));
                exit = 1;
            } finally {
                if (PresenceEnded != null) {
                    try { PresenceEnded(); }
                    catch (Exception e) { Log(home,"Headless play: presence end hook failed: " + e.Message); }
                }
                try {
                    var apart = SettingsApart.TakeBack(home,prefs.ActiveData);
                    if (apart != null && apart.Count > 0) Log(home,"Headless play: " + apart.Count + " settings file(s) kept apart taken back after the session");
                } catch (Exception e) {
                    if (e is OutOfMemoryException) throw;
                    Log(home,"Headless play: settings kept apart were not taken back: " + e.Message);
                }
            }
            var journal = engineRun.Journal;
            journal.ExitCode = exit; journal.Phase = "stopped";
            try { journal.Take(); }
            catch (Exception e) { if (e is OutOfMemoryException) throw; Log(home,"Headless play: the session journal could not be read: " + e.Message); }
            Log(home,"Session exit code " + exit);
            var lasted = DateTime.UtcNow - started;
            g.playSeconds += (long)Math.Max(0,lasted.TotalSeconds);
            quickRestarts = exit == SessionEnd.RestartCode && lasted < SessionEnd.Quick ? quickRestarts + 1 : 0;
            var end = SessionEnd.Of(exit,false,false,quickRestarts);
            if (end == SessionEnd.Kind.Restart) {
                Log(home,"Session: restart asked in game (exit " + SessionEnd.RestartCode + "), " + g.Title + " starts again");
                Save(home,prefs,locale);
                continue;
            }
            if (end == SessionEnd.Kind.GaveUp)
                Log(home,"Session: restart asked in game " + SessionEnd.QuickMost + " times within " + (int)SessionEnd.Quick.TotalSeconds + " s each: not started again");
            bool crashed = end == SessionEnd.Kind.Crashed;
            if (crashed) {
                try {
                    var crash = new Shell.Crash { Game = g, Code = exit, Detail = (engineRun.Error ?? "").Trim(), Duration = lasted, Pid = engineRun.Pid, Started = started };
                    crash.NoteMods(plan.ModsLoaded);
                    crash.LookForFault();
                    crash.EngineCode = journal.EngineCode;
                    SessionFollowUp.FindCrashReport(crash,home,started,journal);
                    CrashLog.Complete(crash,command.EnvironmentVariables["COROQ_DATA_DIR"] ?? prefs.ActiveData);
                    crash.NoteAntiLag(journal);
                    bool mfg = SessionFollowUp.MfgFallBack(crash,plan.TitleHome,plan.MfgOn,plan.MfgForced,journal,started,home,hardware,null);
                    bool route = SessionFollowUp.RouteFallBack(crash,plan.TitleHome,plan.RouteOn,plan.RouteForced,journal,started,home,null);
                    bool fsr4 = SessionFollowUp.Fsr4FallBack(crash,plan.TitleHome,plan.Fsr4On,journal,started,home,null);
                    Log(home,"Headless play: crash " + crash.Status + (String.IsNullOrEmpty(crash.LineWords) ? "" : " " + crash.LineWords)
                        + (mfg ? " [MFG fallback: " + crash.MfgFallback + "]" : "") + (route ? " [DLSS route fallback: " + crash.RouteFallback + "]" : "") + (fsr4 ? " [FSR4 fallback: " + crash.Fsr4Fallback + "]" : ""));
                } catch (Exception e) {
                    if (e is OutOfMemoryException) throw;
                    Log(home,"Headless play: crash follow-up failed: " + (e is Problem ? locale.Error(e) : e.GetType().Name + ": " + e.Message));
                }
            }
            try { SessionFollowUp.RecordSession(home,g,started,crashed,exit,journal.WorldAt > 0,sessionConsole,plan.Graphics); }
            catch (Exception e) { if (e is OutOfMemoryException) throw; Log(home,"Headless play: the session history was not written: " + e.Message); }
            try {
                string key = SessionFollowUp.GamesKey(prefs,hardware,SessionFollowUp.EngineVersion(Product.Build(),false,locale.T("unknown")));
                SessionFollowUp.CountGame(g,plan.LaunchConsole,key);
            } catch (Exception e) { if (e is OutOfMemoryException) throw; Log(home,"Headless play: the preparation count was not updated: " + e.Message); }
            Log(home,"Headless play ended: " + g.Title + ", exit " + exit + ", " + (int)lasted.TotalSeconds + " s");
            Save(home,prefs,locale);
            return exit;
        }
    }

    static int StartEngine(string home,ProcessStartInfo command,EngineRun run) {
        if (EngineProbe != null) {
            int probed = EngineProbe(command);
            if (JournalProbe != null) JournalProbe(run.Journal);
            return probed;
        }
        Process child;
        try { child = Process.Start(command); }
        catch (Win32Exception e) { throw StartRefusal.Of(command.FileName,e); }
        if (child == null) throw new Problem("engineStartFailed",Product.Shown(command.FileName),"");
        using (child) {
            try { run.Pid = child.Id; } catch (InvalidOperationException) {}
            child.OutputDataReceived += delegate(object s,DataReceivedEventArgs e) { if (e.Data != null) run.Journal.Push(e.Data); };
            child.BeginOutputReadLine();
            string error = child.StandardError.ReadToEnd();
            child.WaitForExit();
            run.Error = error ?? "";
            new EngineErrors().Flush(home,error);
            return child.ExitCode;
        }
    }
}
}
