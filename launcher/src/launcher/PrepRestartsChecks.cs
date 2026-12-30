// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;

namespace Coroq {
internal sealed partial class Shell {
    sealed class StandInPrep {
        const int Fault = unchecked((int)0xC0000005);
        internal readonly HashSet<int> Bad = new HashSet<int>(), Left = new HashSet<int>(), Aside = new HashSet<int>();
        readonly HashSet<int> suspects = new HashSet<int>(), flight = new HashSet<int>();
        readonly int threads;
        internal int Runs, Lost;
        internal StandInPrep(int jobs,int threads,params int[] bad) {
            this.threads = threads;
            for (int i = 0; i < jobs; i++) Left.Add(i);
            foreach (int b in bad) Bad.Add(b);
        }
        internal WarmupProgress Run(IProgress<WarmupProgress> report) {
            Runs++;
            foreach (int i in flight) if (!suspects.Add(i)) { Aside.Add(i); suspects.Remove(i); }
            flight.Clear();
            var order = Left.OrderBy(i => suspects.Contains(i) ? 0 : 1).ThenBy(i => i).ToList();
            int total = order.Count, done = 0;
            Action<int> say = code => {
                var value = new WarmupProgress { Done = done, Total = total };
                if (report != null) report.Report(value.Copy());
                if (code != 0) Precompile.Outcome(code,null,value);
            };
            say(0);
            while (order.Count > 0) {
                var now = suspects.Contains(order[0]) ? order.Take(1).ToList() : order.Take(threads).ToList();
                if (now.Any(i => Bad.Contains(i) && !Aside.Contains(i))) { foreach (int i in now) flight.Add(i); say(Fault); }
                foreach (int i in now) { Left.Remove(i); suspects.Remove(i); done++; }
                order.RemoveRange(0,now.Count);
                say(0);
                if (Lost > 0 && done >= 100) { Lost--; say(1); }
            }
            return Precompile.Outcome(0,null,new WarmupProgress { Done = done, Total = total });
        }
    }
    internal static void PrepRestartsChecks(string root,string home) {
        string previous = Environment.GetEnvironmentVariable(PrepRestarts.Switch);
        UiContext(); Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("prepRestarts: " + what); };
        const int fault = unchecked((int)0xC0000005);
        try {
            Environment.SetEnvironmentVariable(PrepRestarts.Switch,null);
            need(new[]{ fault, unchecked((int)0xC0000409), unchecked((int)0xC0000374), unchecked((int)0xE06D7363) }.All(PrepRestarts.Crash)
                && !new[]{ 0, 1, 2, 4, 101, unchecked((int)0xC000013A), unchecked((int)0xC0000142), unchecked((int)0xC000026B) }.Any(PrepRestarts.Crash),"what counts as a crash");
            Func<bool,StandInPrep,PrepRestarts> play = (complete,engine) => {
                var runs = new PrepRestarts(complete);
                var made = runs.Through(engine.Run,null,() => false,null);
                need(made == null || made.Done == made.Total,"a run that ends, ends whole");
                runs.Last = made == null ? runs.Last ?? new Problem("none") : null;
                return runs;
            };
            foreach (bool complete in new[]{ false, true }) {
                var one = new StandInPrep(400,8,37);
                var rule = play(complete,one);
                need(rule.Last == null && one.Runs == 3 && one.Left.Count == 0 && one.Aside.SetEquals(new[]{37}),"one program the driver dies on: set aside at the second death, the third run goes to the end: " + one.Runs + ", " + one.Left.Count + " left");
                var many = new StandInPrep(400,8,0,1,2,64,200,399);
                rule = play(complete,many);
                need(rule.Last == null && many.Left.Count == 0 && many.Aside.Count == 6,"six of them, three in a row: " + many.Runs + " runs, " + many.Left.Count + " left");
                var lost = new StandInPrep(400,8) { Lost = 3 };
                rule = play(complete,lost);
                need(rule.Last == null && lost.Runs == 4 && lost.Left.Count == 0,"a card lost three times while it goes forward: " + lost.Runs);
                lost = new StandInPrep(4000,8) { Lost = 9 };
                rule = play(complete,lost);
                need(rule.Last != null && lost.Runs == PrepRestarts.MostErrors,"a card lost again and again: " + lost.Runs + " runs at most");
                var swarm = new StandInPrep(4000,1,Enumerable.Range(0,60).Select(i => i * 50 + 49).ToArray());
                rule = play(complete,swarm);
                need(rule.Last != null && swarm.Runs == PrepRestarts.Most,"never without an end: " + swarm.Runs);
            }
            int calls = 0;
            Func<int,int,int,PrepRestarts> stuck = (code,done,total) => {
                calls = 0;
                var runs = new PrepRestarts(false);
                need(runs.Through(report => { calls++; return Precompile.Outcome(code,null,new WarmupProgress { Done = done, Total = total }); },null,() => false,null) == null,"given up");
                return runs;
            };
            stuck(fault,0,900);
            need(calls == PrepRestarts.MostIdle + 1,"a crash that brings nothing: a few runs, then no more: " + calls);
            stuck(fault,500,900);
            need(calls == PrepRestarts.MostIdle + 1,"the same crash at the same place, nothing kept: " + calls);
            stuck(1,812,900);
            need(calls == 2,"an error that comes back and brings nothing: once more, as before: " + calls);
            calls = 0; bool paused = false, thrown = false;
            try { new PrepRestarts(false).Through(report => { calls++; paused = calls == 2; return Precompile.Outcome(fault,null,new WarmupProgress { Done = 10 * calls, Total = 900 }); },null,() => paused,null); }
            catch (Problem) { thrown = true; }
            need(thrown && calls == 2,"paused: not started again");

            var shown = new List<WarmupProgress>();
            var seen = new StandInPrep(400,8,37);
            var last = new PrepRestarts(false).Through(seen.Run,new Told { Say = shown.Add },() => false,null);
            need(shown.All(v => v.Total == 400) && shown.Zip(shown.Skip(1),(a,b) => b.Done >= a.Done).All(ok => ok) && last.Done == 400 && last.Total == 400,
                "what is shown goes on from where it was, and ends with all of them");

            Func<string,string> cause = PrepRestarts.CauseOf;
            need(cause("2026-12-28T18:00:00Z  WARN coroq::precompile: precompile: the host device was removed (HRESULT 0x887a0005 gone): the jobs left") == "stopCardLost"
                && cause("precompile: summary: 9 jobs; host device removed: HRESULT 0x887a0006 hung") == "stopCardHung"
                && cause("precompile: summary: 9 jobs; host device removed: HRESULT 0x887A0007 reset") == "stopCardReset"
                && cause("precompile: summary: 9 jobs; host device removed: HRESULT 0x887a0020 driver") == "stopDriverError","a card lost");
            need(cause("precompile: the host device was removed (worker 2 ended with exit code 0xc0000005): the jobs left") == null
                && cause("precompile: summary: 9 jobs, 9 made, 0 failed (); 1 left") == null && cause("a file is missing (os error 2)") == null && cause("nothing kept (os error 5)") == null,
                "a worker that crashed is no card lost, and only what ended the engine counts");
            need(cause("error[prepare.pipeline-failed]: Precompile deferred: insufficient commit headroom, completed entries retained.") == "prepNoMemory"
                && cause("memory allocation of 1048576 bytes failed") == "prepNoMemory" && cause("error[prepare.pipeline-failed]: No room (os error 1455).") == "prepNoMemory","memory");
            need(cause("error[prepare.pipeline-failed]: Cannot write (os error 112).") == "stopDiskFull" && cause("error[prepare.pipeline-failed]: Cannot write (os error 5).") == "stopRefused"
                && cause("error[prepare.pipeline-failed]: 12 of 900 pipelines could not be cached.") == null,"a drive or a folder");

            Environment.SetEnvironmentVariable(PrepRestarts.Switch,"0");
            var former = new StandInPrep(400,8,37);
            need(new PrepRestarts(false).Through(former.Run,null,() => false,null) == null && former.Runs == 2,"switched off: twice, as before");
            former = new StandInPrep(400,8,37); thrown = false;
            try { new PrepRestarts(true).Through(former.Run,null,() => false,null); } catch (Problem) { thrown = true; }
            need(thrown && former.Runs == 1,"switched off: a complete pass once, as before");
            Environment.SetEnvironmentVariable(PrepRestarts.Switch,null);
            RestartsInWindow(root,home,need);
        } finally { Environment.SetEnvironmentVariable(PrepRestarts.Switch,previous); }
        Console.WriteLine("prepRestarts: a preparation starts again as long as it goes forward, sets aside what the driver dies on, goes to the end, and stops when nothing moves");
    }
    sealed class Told : IProgress<WarmupProgress> {
        internal Action<WarmupProgress> Say;
        public void Report(WarmupProgress value) { Say(value); }
    }
    static void RestartsInWindow(string root,string home,Action<bool,string> need) {
        string title = Directory.CreateDirectory(Path.Combine(root,"fixture")).FullName, path = Path.Combine(title,"title.exe");
        File.WriteAllText(Path.Combine(title,"MicrosoftGame.config"),"<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(path,"stand-in");
        bool quiet = NoWindowsNotice;
        StandInPrep engine = null;
        try {
            NoWindowsNotice = true;
            EngineRunningProbe = () => false; EnginePidsProbe = () => new int[0]; BackgroundProbe = g => {};
            FreeProbe = where => 40L << 30;
            Precompile.ReadProbe = (console,progress) => 0; Precompile.ScopeProbe = console => 400;
            Precompile.CheckProbe = (console,scope) => engine.Left.Count;
            Precompile.RunProbe = (console,total) => engine.Run(null);
            foreach (bool full in new[]{ false, true }) {
                engine = new StandInPrep(400,8,37);
                var p = new Preferences { onboarded = true, language = "en", prepLevel = full ? "complete" : "essential", data = Path.Combine(root,"data"), cache = Path.Combine(root,"cache") };
                var shell = new Shell(home,p,false) { view = new Size(1280,800) };
                var entry = shell.AddGame(path);
                entry.shaders = full ? "ready" : "needed"; entry.fullWanted = full; entry.fullChecked = full; entry.fullLeft = full ? 400 : 0; entry.prepared = 0;
                shell.Go("details",entry); shell.Lay();
                shell.RunWarmup(entry,full);
                Pump(() => shell.warmGame == null,20000); shell.Lay();
                string what = (full ? "Complete" : "Essential") + ": " + engine.Runs + " runs, " + engine.Left.Count + " left, " + entry.prepared + " of " + entry.pipelines + ", " + String.Join(" | ",shell.prepFailures.Values);
                need(shell.warmGame == null && engine.Runs == 3 && engine.Left.Count == 0 && shell.prepFailures.Count == 0,"one bad program, in the window, " + what);
                need(full ? entry.fullLeft == 0 : entry.shaders == "ready" && entry.prepared == 400 && entry.pipelines == 400,"every program counted, " + what);
                need(entry.prepRetries == null || entry.prepRetries.Count == 0,"a preparation that went to its end keeps no trace of its restarts, " + what);
                shell.Close();
            }
        } finally {
            FreeProbe = null; EngineRunningProbe = null; EnginePidsProbe = null; BackgroundProbe = null; NoWindowsNotice = quiet;
            Precompile.ReadProbe = null; Precompile.ScopeProbe = null; Precompile.CheckProbe = null; Precompile.RunProbe = null;
        }
    }
}
}
