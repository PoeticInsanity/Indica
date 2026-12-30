// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.Globalization;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Threading;

namespace Coroq {
internal sealed partial class Shell {
    internal static void QuietGameChecks(string home) {
        UiContext();
        bool still = Motion.Still;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("quietGame: " + what); };
        try {
            need(QuietFor(new Preferences()),"on by default");
            need(QuietFor(Files.Json.Deserialize<Preferences>("{\"schema_version\":2,\"whilePlaying\":\"keep\"}")),"on for a settings file of an earlier version");
            need(!QuietFor(new Preferences { stayOpenWhilePlaying = true }),"off when the player keeps it open");
            string english = new Locale("en").T("minimizeWhilePlaying");
            need(english == "Minimize the launcher during a game","the English label");
            foreach (string code in Locale.Codes) {
                var l = new Locale(code);
                string label = l.T("minimizeWhilePlaying");
                need(label.Length > 0 && label != "minimizeWhilePlaying",code + ": its label");
                need(code == "en" || label != english,code + ": its label translated");
            }
            need(new Locale("fr").T("minimizeWhilePlaying") == "Réduire le lanceur pendant la partie","the French label");

            Motion.Still = true;
            var p = new Preferences { onboarded = true, language = "en" };
            var shell = new Shell(home,p,true);
            shell.page = "settings"; shell.section = "general"; shell.RenderPage(false);
            var switches = Logical(shell.stage).OfType<CheckBox>().Where(c => NameOf(c) == english).ToList();
            need(switches.Count == 1,"one switch on Settings › General (" + switches.Count + ")");
            need(switches[0].IsChecked == true,"the switch on by default");
            Action<bool> turn = on => { switches[0].IsChecked = on; switches[0].RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent)); };
            turn(false);
            need(p.stayOpenWhilePlaying && !QuietFor(p),"turned off: kept open");
            turn(true);
            need(!p.stayOpenWhilePlaying,"turned on again");

            Motion.Still = false;
            var dot = new Border();
            Motion.Pulse(dot);
            var shimmer = Motion.Shimmer(shell.pal);
            var shift = (TranslateTransform)shimmer.RelativeTransform;
            need(dot.HasAnimatedProperties && shift.HasAnimatedProperties,"the pulse and the shimmer run");

            shell.playing = true;
            Func<TimeSpan,DispatcherTimer> timer = every => { var t = new DispatcherTimer { Interval = every }; t.Start(); return t; };
            shell.padTimer = timer(TimeSpan.FromMilliseconds(50));
            shell.journalTimer = timer(JournalEvery);
            shell.holderTimer = timer(TimeSpan.FromSeconds(2));
            var benchWatch = timer(TimeSpan.FromSeconds(1));
            shell.sessionTimer = timer(TimeSpan.FromSeconds(1));
            shell.Hush();
            need(Motion.Held && !dot.HasAnimatedProperties && !shift.HasAnimatedProperties,"at rest: the animations stopped");
            var later = new Border();
            Motion.Pulse(later);
            need(!later.HasAnimatedProperties,"at rest: an animation drawn meanwhile does not start");
            need(!shell.sessionTimer.IsEnabled && !shell.padTimer.IsEnabled,"at rest: the clock and the pad paused");
            need(shell.journalTimer.IsEnabled && shell.journalTimer.Interval == JournalQuiet,"at rest: the journal still read, once a second");
            need(shell.holderTimer.IsEnabled && benchWatch.IsEnabled,"at rest: the agents' state and the benchmark's watch untouched");
            shell.Hush();
            need(Motion.Held,"at rest twice: still at rest");
            need(shell.leaving != null && shell.leaving.IsEnabled && shell.leaving.Interval == LeavesAfter,"at rest: out of the RAM ten seconds later");
            var kept = new byte[96 << 20];
            for (int i = 0; i < kept.Length; i += 4096) kept[i] = (byte)(i >> 12);
            long full = InRam();
            shell.LeaveRam();
            long left = InRam();
            need(full > kept.Length && left < full - kept.Length,"out of the RAM: " + (full >> 20) + " MB before, " + (left >> 20) + " MB after");
            for (int i = 0; i < kept.Length; i += 4096) if (kept[i] != (byte)(i >> 12)) need(false,"out of the RAM: its bytes kept");
            need(InRam() > left + kept.Length / 2,"out of the RAM: back as it is read");

            shell.Wake();
            need(!shell.leaving.IsEnabled,"live: it stays in the RAM");
            need(!Motion.Held && shift.HasAnimatedProperties,"live: the shimmer runs again");
            need(!dot.HasAnimatedProperties,"live: an element in no window stays still");
            need(shell.sessionTimer.IsEnabled && shell.padTimer.IsEnabled,"live: the clock and the pad again");
            need(shell.journalTimer.Interval == JournalEvery && shell.holderTimer.IsEnabled && benchWatch.IsEnabled,"live: the journal at its pace");

            if (shell.minimizeInGame) shell.gameWindow = GameWindow.Manual;
            shell.WindowState = WindowState.Minimized; shell.QuietStateChanged();
            shell.QuietTick(new JournalSession { Startup = "world" });
            need(shell.quiet,"minimised during the game: at rest");
            shell.WindowState = WindowState.Normal; shell.QuietStateChanged();
            need(!shell.quiet,"brought back during the game: live");
            shell.Hush(); shell.playing = false; shell.sessionTimer.Stop();
            shell.QuietEnd(false);
            need(!shell.quiet && !Motion.Held && !shell.sessionTimer.IsEnabled && shell.padTimer.IsEnabled,"the game over: live, no clock");
            p.stayOpenWhilePlaying = true; shell.playing = true;
            shell.WindowState = WindowState.Minimized; shell.QuietStateChanged();
            need(!shell.quiet,"kept open: never at rest");
            StillChecks(home,shell,need);
            foreach (var t in new[]{ shell.padTimer, shell.journalTimer, shell.holderTimer, benchWatch, shell.sessionTimer }) t.Stop();
        } finally {
            if (Motion.Held) Motion.Release();
            Motion.Still = still;
        }
        Console.WriteLine("quietGame: on by default, its switch in every language; at rest the animations, the clock and the pad stop, the journal slows, the game's watch goes on; live again as before; no endless animation while a game draws behind an open launcher, nor in a benchmark");
    }

    static void StillChecks(string home,Shell shell,Action<bool,string> need) {
        Func<string,JournalSession> at = startup => new JournalSession { Startup = startup };
        need(StillFor(at("world"),0,false) && StillFor(at("shaders"),1,false),"the world drawn, or a benchmark under way: no endless animation");
        need(!StillFor(at("shaders"),0,false) && !StillFor(at("loading"),-1,false) && !StillFor(at(null),0,false),"still loading: the animations run");
        need(!StillFor(at("world"),1,true),"the launcher in use: the animations run");
        need(!StillFor(new JournalSession { Startup = "world", EngineCode = 0 },1,false) && !StillFor(new JournalSession { Startup = "world", Phase = "stopped" },1,false),
            "the game over: the animations run");
        var shift = (TranslateTransform)Motion.Shimmer(shell.pal).RelativeTransform;
        shell.sessionTimer.Start();
        shell.StillTick(at("shaders"));
        need(!Motion.Held && shift.HasAnimatedProperties,"kept open, the game loading: the shimmer runs");
        shell.StillTick(at("world"));
        need(Motion.Held && !shift.HasAnimatedProperties && !shell.quiet && shell.sessionTimer.IsEnabled,"kept open, the game drawing: the shimmer stands, the clock goes on");
        shell.Hush(); shell.Wake();
        need(Motion.Held,"the window brought back while the game draws: the shimmer stands");
        shell.playing = false; shell.QuietEnd(false);
        need(!Motion.Held && shift.HasAnimatedProperties,"kept open, the game over: the shimmer runs again");
        shell.playing = true; shell.bench = new BenchRun();
        shell.StillTick(at("shaders"));
        need(!Motion.Held,"a benchmark loading: the shimmer runs");
        shell.bench.Events = 1;
        shell.StillTick(at("shaders"));
        need(Motion.Held && !shell.quiet,"a benchmark under way: the shimmer stands");
        shell.playing = false; shell.QuietEnd(false); shell.bench = null;
        need(!Motion.Held,"the benchmark over: the shimmer runs again");
        bool keptOpen = shell.prefs.stayOpenWhilePlaying; string bad;
        try {
            shell.playing = true; shell.prefs.stayOpenWhilePlaying = false;
            shell.StillTick(at("world"));
            need(!shell.eased,"a game from the window: it is the window put away that rests");
            CliRun = Cli.Parse(new[]{ "launch","1" },out bad);
            shell.StillTick(at("shaders"));
            need(!shell.eased && shell.padTimer.IsEnabled,"started by a command, the game loading: as it was");
            shell.StillTick(at("world"));
            need(shell.eased && !shell.padTimer.IsEnabled && shell.journalTimer.Interval == JournalQuiet && shell.leaving.IsEnabled,"started by a command, the game drawing: at rest");
            shell.prefs.stayOpenWhilePlaying = true; shell.StillTick(at("world"));
            need(!shell.eased && shell.padTimer.IsEnabled && shell.journalTimer.Interval == JournalEvery && !shell.leaving.IsEnabled,"kept open by the player: live");
        } finally { CliRun = null; shell.prefs.stayOpenWhilePlaying = keptOpen; shell.playing = false; shell.QuietEnd(false); }
        string saved = Environment.GetEnvironmentVariable(StillSwitch);
        Shell before;
        Environment.SetEnvironmentVariable(StillSwitch,"0");
        try { before = new Shell(home,new Preferences { onboarded = true, language = "en" },true); } finally { Environment.SetEnvironmentVariable(StillSwitch,saved); }
        before.playing = true;
        before.StillTick(at("world"));
        need(!Motion.Held,"switched off: the animations run as before");
        before.playing = false;
    }

    internal static void QuietCpu(string home) {
        UiContext();
        int seconds;
        if (!Int32.TryParse(Environment.GetEnvironmentVariable("COROQ_QUIET_SECONDS"),NumberStyles.None,CultureInfo.InvariantCulture,out seconds) || seconds < 5 || seconds > 600) seconds = 60;
        bool still = Motion.Still;
        Motion.Still = false;
        string minimize = Environment.GetEnvironmentVariable(MinimizeSwitch);
        Environment.SetEnvironmentVariable(MinimizeSwitch,"0");
        var p = new Preferences { onboarded = true, language = "en" };
        Shell shell;
        try { shell = new Shell(home,p,true); } finally { Environment.SetEnvironmentVariable(MinimizeSwitch,minimize); }
        try {
            shell.WindowStartupLocation = WindowStartupLocation.Manual; shell.Left = 0; shell.Top = 0; shell.Width = 1280; shell.Height = 800;
            shell.ShowInTaskbar = true; shell.ShowActivated = false;
            shell.Show();
            var g = p.library.Count > 0 ? p.library[0] : new GameEntry { path = @"C:\Games\Example\game.exe" };
            shell.current = g; shell.page = "details";
            shell.ShowSession(g,DateTime.UtcNow);
            shell.StartJournal(g).Push("coroq-state startup world");
            shell.padTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(50) };
            shell.padTimer.Tick += delegate { try { shell.PollPad(); } catch (DllNotFoundException) {} catch (EntryPointNotFoundException) {} };
            shell.padTimer.Start();
            Pump(TimeSpan.FromSeconds(2));
            if (!shell.WindowSeen || shell.quiet) throw new InvalidOperationException("quietCpu: expected open window");
            var clock = Stopwatch.StartNew();
            double open = CpuOver(seconds,"open");
            double openWall = clock.Elapsed.TotalSeconds;
            using (var alive = Process.GetCurrentProcess()) {
                shell.sessionChild = alive;
                shell.QuietStart();
                Pump(TimeSpan.FromSeconds(2));
                shell.sessionChild = null;
            }
            if (shell.WindowSeen || !shell.quiet) throw new InvalidOperationException("quietCpu: expected minimized window");
            clock.Restart();
            double rest = CpuOver(seconds,"rest");
            double restWall = clock.Elapsed.TotalSeconds;
            Console.WriteLine(String.Format(CultureInfo.InvariantCulture,
                "quietCpu: {0} s each ({7:0.0} s and {8:0.0} s measured), {1} cores, render tier {9}, interactive {10}, session {11}; " +
                "open {2:0} ms of CPU ({3:0.00} % of one core), at rest {4:0} ms ({5:0.00} %), {6:0.0} % less",
                seconds,Environment.ProcessorCount,open,open / (seconds * 10.0),rest,rest / (seconds * 10.0),open > 0 ? 100 * (open - rest) / open : 0,
                openWall,restWall,System.Windows.Media.RenderCapability.Tier >> 16,Environment.UserInteractive,Process.GetCurrentProcess().SessionId));
            shell.EndSessionView(false);
        } finally {
            shell.playing = false;
            foreach (var t in new[]{shell.journalTimer,shell.sessionTimer,shell.padTimer})
                if (t != null) t.Stop();
            try { shell.Close(); } catch (InvalidOperationException) {}
            if (Motion.Held) Motion.Release();
            Motion.Still = still;
        }
    }
    static double CpuOver(int seconds,string arm) {
        using (var me = Process.GetCurrentProcess()) {
            var before = me.TotalProcessorTime;
            var clock = Stopwatch.StartNew();
            Pump(TimeSpan.FromSeconds(seconds));
            me.Refresh();
            var cpu = (me.TotalProcessorTime - before).TotalMilliseconds;
            Console.WriteLine(String.Format(CultureInfo.InvariantCulture,
                "quietLoad {0} wall_ms={1} cpu_ms={2:0.000} working_set={3} private={4}",
                arm,clock.ElapsedMilliseconds,cpu,me.WorkingSet64,me.PrivateMemorySize64));
            return cpu;
        }
    }
    static void Pump(TimeSpan span) {
        var frame = new DispatcherFrame();
        var t = new DispatcherTimer { Interval = span };
        t.Tick += delegate { t.Stop(); frame.Continue = false; };
        t.Start();
        Dispatcher.PushFrame(frame);
    }
}
}
