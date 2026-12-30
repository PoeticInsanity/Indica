// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class ShaderStateChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("shaderState: " + what); }
    static GameEntry Game(string shaders,int prepared) {
        return new GameEntry { title = "Stand-in", shaders = shaders, prepared = prepared, pipelines = 10000, essentialTotal = 10000, manifestTotal = 104400, manifestBuildable = 104000 };
    }
    static ShaderState Of(GameEntry g,Action<ShaderFacts> set = null) {
        var f = new ShaderFacts { Game = g, Available = true, CompleteChosen = true };
        if (set != null) set(f);
        return ShaderState.Of(f);
    }

    internal static void Table() {
        const ShaderAct first = ShaderAct.Play | ShaderAct.PlayNow | ShaderAct.PrepareThenPlay;
        Action<string,ShaderState,ShaderPhase,ShaderAct,ShaderAct,double?> row = (name,s,phase,can,main,percent) => {
            Need(s.Phase == phase,name + ": " + s.Phase);
            Need(s.Can == can,name + ": can " + s.Can);
            Need(s.Main == main,name + ": main " + s.Main);
            Need(percent.HasValue == s.Percent.HasValue && (!percent.HasValue || Math.Abs(percent.Value - s.Percent.Value) < 0.0005),name + ": percent " + s.Percent);
            Need(s.EssentialReady == (s.Game.shaders == "ready"),name + ": Essential");
        };
        Func<double,double> spent = ShaderPace.SpentAt;
        var never = new GameEntry { title = "Stand-in" };
        row("never",Of(never),ShaderPhase.ToPrepare,first | ShaderAct.Prepare,ShaderAct.Play,null);
        row("no engine",Of(never,f => f.Available = false),ShaderPhase.Unavailable,ShaderAct.Play | ShaderAct.PlayNow,ShaderAct.Play,null);
        row("part made",Of(Game("needed",4200)),ShaderPhase.ToPrepare,first | ShaderAct.Prepare,ShaderAct.Play,spent(0.42));
        var stale = Game("needed",0); stale.staleBy = "driver";
        row("a new driver",Of(stale),ShaderPhase.Rebuild,first | ShaderAct.Prepare,ShaderAct.Play,0);
        Need(Of(stale).Cause == "driver" && Of(Game("needed",0)).Cause == null,"the cause of a rebuild");
        var paused = Game("needed",4200); paused.prepPaused = true;
        row("paused",Of(paused),ShaderPhase.Paused,first | ShaderAct.Resume,ShaderAct.Resume,spent(0.42));
        row("the last run failed",Of(Game("needed",5900),f => f.Failure = "stopped"),ShaderPhase.Stopped,first | ShaderAct.Resume,ShaderAct.Resume,spent(0.59));
        row("held after two stops",Of(Game("needed",5900),f => f.Blocked = true),ShaderPhase.Stopped,first | ShaderAct.Resume,ShaderAct.Resume,spent(0.59));
        row("waiting its turn",Of(Game("needed",0),f => f.Queued = true),ShaderPhase.Queued,first | ShaderAct.Cancel,ShaderAct.Play,0);

        Func<GameEntry,Action<ShaderFacts>,ShaderState> run = (g,set) => Of(g,f => { f.Running = true; f.Step = ShaderStep.Compiling; f.Before = 4000; f.Done = 200; f.Total = 6000; if (set != null) set(f); });
        const ShaderAct stop = ShaderAct.Pause | ShaderAct.Cancel;
        row("compiling",run(Game("needed",4000),null),ShaderPhase.Preparing,first | stop,ShaderAct.None,spent(0.42));
        row("compiling, its engine out of reach",run(Game("needed",4000),f => f.Available = false),ShaderPhase.Preparing,first | stop,ShaderAct.None,spent(0.42));
        row("counting",run(Game("needed",4000),f => { f.Step = ShaderStep.Counting; f.Total = 0; }),ShaderPhase.Preparing,first | stop,ShaderAct.None,null);
        row("no change for 90 s",run(Game("needed",4000),f => f.Still = 90),ShaderPhase.Stalled,first | stop | ShaderAct.Retry,ShaderAct.Retry,spent(0.42));
        row("finishing",run(Game("needed",4000),f => { f.Step = ShaderStep.Finishing; f.Done = 6000; f.Still = 200; }),ShaderPhase.Preparing,first | stop,ShaderAct.None,null);
        row("the last one",run(Game("needed",4000),f => f.Done = 5999),ShaderPhase.Preparing,first | stop,ShaderAct.None,0.99);
        row("a stop asked",run(Game("needed",4000),f => f.Stopping = true),ShaderPhase.Preparing,ShaderAct.None,ShaderAct.None,spent(0.42));
        row("then play",run(Game("needed",4000),f => f.ThenPlay = true),ShaderPhase.Preparing,ShaderAct.Play | ShaderAct.PlayNow | stop,ShaderAct.None,spent(0.42));
        row("half of the time",run(Game("needed",0),f => { f.Before = 0; f.Done = 690; f.Total = 10000; }),ShaderPhase.Preparing,first | stop,ShaderAct.None,0.5);
        var read = run(Game("never",0),f => { f.HadRead = true; f.Step = ShaderStep.Reading; f.Total = 0; });
        Need(read.Pass == 1 && read.Passes == 2 && run(Game("never",0),f => f.HadRead = true).Pass == 2 && run(Game("never",0),null).Passes == 0,"the passes");
        Need(run(Game("needed",0),f => f.Still = 14).Still == 0 && run(Game("needed",0),f => f.Still = 15).Still == 15,"a pause under 15 s is said");

        var rest = Game("ready",10000); rest.fullWanted = true; rest.fullChecked = true; rest.fullLeft = 94000;
        const ShaderAct ready = ShaderAct.Play | ShaderAct.PrepareThenPlay;
        row("Essential ready, the rest left",Of(rest),ShaderPhase.Rest,ready | ShaderAct.Prepare | ShaderAct.PrepareRest,ShaderAct.Play,10000 / 104000.0);
        Need(Of(rest).Complete && Of(rest).Done == 10000 && Of(rest).Total == 104000 && Of(rest).Rest == 94000,"Complete counts what Essential made");
        var working = run(rest,f => { f.Full = true; f.Before = 10000; f.Done = 42000; f.Total = 94000; });
        row("Complete at work",working,ShaderPhase.Preparing,ready | stop,ShaderAct.Play,0.5);
        rest.prepPaused = true;
        row("Complete paused",Of(rest),ShaderPhase.Paused,ready | ShaderAct.Resume,ShaderAct.Play,10000 / 104000.0);
        var early = Game("ready",10000); early.fullWanted = true;
        row("Complete stopped before its count",Of(early,f => f.Failure = "stopped"),ShaderPhase.Stopped,ready | ShaderAct.Resume,ShaderAct.Play,null);
        early.prepPaused = true;
        row("Complete paused before its count",Of(early),ShaderPhase.Paused,ready | ShaderAct.Resume,ShaderAct.Play,null);
        rest.prepPaused = false; rest.fullWanted = false;
        row("Essential chosen",Of(rest,f => f.CompleteChosen = false),ShaderPhase.Ready,ShaderAct.Play | ShaderAct.Prepare | ShaderAct.PrepareRest,ShaderAct.Play,1);
        rest.fullWanted = true; rest.fullLeft = 0;
        row("all made",Of(rest),ShaderPhase.Ready,ShaderAct.Play | ShaderAct.Prepare,ShaderAct.Play,1);
        rest.prepMissing = 60; rest.prepared = 9940; rest.prepAt = 10; rest.worldAt = 5;
        Need(Of(rest).Phase == ShaderPhase.Ready && Of(rest).Later == 60 && Of(rest).World == 0,"pipelines that wait for the world");
        rest.worldAt = 20;
        row("the world reached",Of(rest),ShaderPhase.World,ShaderAct.Play | ShaderAct.Prepare,ShaderAct.Play,spent(0.994));
        rest.prepMissing = 0; rest.prepFailed = 60;
        row("some failed",Of(rest),ShaderPhase.Partial,ShaderAct.Play | ShaderAct.Prepare,ShaderAct.Play,spent(0.994));
        Need(Of(rest,f => f.Closed = true).Can == ShaderAct.None,"an action open during a game");

        var both = Game("needed",0);
        var one = run(both,f => { f.ThenPlay = f.WaitsBoth = true; f.Before = 0; f.Done = 9999; f.Total = 10000; });
        both.shaders = "ready"; both.prepared = 10000;
        var two = run(both,f => { f.ThenPlay = f.WaitsBoth = f.Full = true; f.Before = 10000; f.Done = 1; f.Total = 94000; });
        Need(one.Percent < two.Percent && two.Percent - one.Percent < 0.01 && one.Percent > 0.3 && one.Percent < 0.6,"the wait for both levels goes back: " + one.Percent + ", " + two.Percent);

        var old = new GameEntry { shaders = "ready", essentialTotal = 10156, pipelines = 72, prepared = 18 };
        Need(ShaderState.EssentialTotal(old) == 10156 && ShaderState.EssentialDone(old) == 10102,"a count left by the last short run: " + ShaderState.EssentialDone(old));
        var kept = Game("ready",9940); kept.waiting = 60;
        Shell.CountPreload(kept,"ready",new WarmupProgress { Done = 72, Total = 72 });
        Shell.CountPreload(kept,"needed",new WarmupProgress { Done = 72, Total = 72, Failed = 60 });
        Need(kept.shaders == "ready" && kept.pipelines == 10000 && kept.prepared == 9940,"the game's own preload changed the count: " + kept.prepared + " of " + kept.pipelines);
        Shell.CountPreload(kept,"needed",new WarmupProgress { Done = 9000, Total = 10000 });
        Need(kept.shaders == "needed" && kept.pipelines == 10000 && kept.prepared == 9000,"a preload cut short: " + kept.prepared + " of " + kept.pipelines);
        var recorded = Game("needed",4000);
        Precompile.Record(recorded,new WarmupProgress { Done = 6000, Total = 6000 },4000);
        Need(recorded.pipelines == 10000 && recorded.prepared == 10000 && recorded.shaders == "ready","a run after a pause counts itself alone: " + recorded.prepared + " of " + recorded.pipelines);
        Console.WriteLine("shaderState: every phase with its count, its actions and its first action; Essential's bar follows the time, Complete's the count; one bar for a wait of both levels");
    }

    internal static void Pace() {
        Func<double,int> min = s => (int)Math.Round(s / 60);
        foreach (var x in new[]{ Tuple.Create("fast",32,7,10,11,17), Tuple.Create("quiet",24,9,14,15,22), Tuple.Create("gentle",16,14,20,22,34) }) {
            int threads = ShaderPace.Threads(x.Item1,32);
            Need(threads == x.Item2,x.Item1 + ": " + threads + " threads of 32");
            var essential = ShaderPace.Time(11144,false,0,threads,32); var complete = ShaderPace.Time(104329 - 11144,true,0,threads,32);
            var all = essential.Plus(complete);
            Need(!essential.Measured && min(essential.Low) == x.Item3 && min(essential.High) == x.Item4,x.Item1 + ": Essential " + min(essential.Low) + " to " + min(essential.High) + " min");
            Need(min(all.Low) == x.Item5 && min(all.High) == x.Item6,x.Item1 + ": both levels " + min(all.Low) + " to " + min(all.High) + " min");
        }
        foreach (var seen in new[]{ Tuple.Create(9946,378), Tuple.Create(10113,402), Tuple.Create(10174,556), Tuple.Create(11099,414) }) {
            var said = ShaderPace.Time(seen.Item1,false,0,32,32);
            Need(said.Low <= seen.Item2 && seen.Item2 <= said.High,seen.Item1 + " shaders in " + seen.Item2 + " s, the driver's own end included: " + (int)said.Low + " to " + (int)said.High + " s said");
        }
        Need(ShaderPace.Threads("fast",8) == 8 && ShaderPace.Threads("quiet",8) == 6 && ShaderPace.Threads("gentle",8) == 4 && ShaderPace.Threads("fast",0) == 1,"the threads of a small processor");
        foreach (var x in new[]{ Tuple.Create(0x10de,16,16,16), Tuple.Create(0x1002,32,16,16), Tuple.Create(0x1002,64,32,32), Tuple.Create(0x1002,16,32,16), Tuple.Create(0x1002,24,32,24),
            Tuple.Create(0x1002,32,8,8), Tuple.Create(0x8086,16,16,3), Tuple.Create(0x8086,24,16,4), Tuple.Create(0x8086,32,16,6), Tuple.Create(0x8086,0,4,4) }) {
            int threads = ShaderPace.CardThreads(x.Item1,((long)x.Item2 << 30) - (x.Item2 > 0 ? 200L << 20 : 0),x.Item3,x.Item3);
            Need(threads == x.Item4,"0x" + x.Item1.ToString("x") + ", " + x.Item2 + " GB: " + threads + " of " + x.Item3 + " threads");
        }
        Need(ShaderPace.Time(0,false,0,8,8).Known == false && ShaderPace.Time(100,false,Double.PositiveInfinity,8,8).Measured == false,"no work, or a broken rate");
        var measured = ShaderPace.Time(10000,false,40,16,32);
        Need(measured.Measured && measured.Low == measured.High && Math.Abs(measured.Low - 500) < 0.001,"half the threads take twice as long: " + measured.Low);

        double rate = ShaderPace.Learn(0,false,100,100 / 0.7,32), start = ShaderPace.EssentialThread * 32;
        Need(rate < start && rate > start * 0.9,"a short run moves the pace a little: " + rate);
        Need(ShaderPace.Learn(0,false,49,10,32) == 0 && ShaderPace.Learn(12,false,500,0,32) == 12,"too short to count");
        double held = 0;
        for (int i = 0; i < 3; i++) held = ShaderPace.Learn(held,false,10000,10000 / 0.7,32);
        Need(Math.Abs(held - 0.7 * 32) < 0.5,"three whole runs give this PC's pace: " + held);

        var meter = new PaceMeter();
        meter.Add(3,0,24); meter.Add(8,100,24); meter.Add(18,340,24); meter.Add(40,340,24); meter.Add(48,400,12);
        Need(meter.Made == 300 && Math.Abs(meter.ThreadSeconds - (10 * 24 + 30 * 12)) < 0.001,"what a run made, and the thread time it took: " + meter.Made + " in " + meter.ThreadSeconds);
        var before = ShaderTime.Of(200,300,false);
        var early = ShaderPace.Left(before,10,1000,0.05);
        Need(Math.Abs(early.Low - 150) < 0.001 && Math.Abs(early.High - 200) < 0.001 && !early.Measured,"the first tenth leans on the model: " + early.Low + " to " + early.High);
        var late = ShaderPace.Left(before,10,1000,0.2);
        Need(late.Low == 100 && late.High == 100 && late.Measured && !ShaderPace.Left(before,10,0,0.2).Known && ShaderPace.Left(before,null,1000,0.2).High == 300,"then on the run itself");

        double last = 0;
        for (int i = 1; i <= 1000; i++) { double at = ShaderPace.SpentAt(i / 1000.0); Need(at > last && at <= 1,"the time spent at " + i + " of 1000: " + at); last = at; }
        Need(ShaderPace.SpentAt(0) == 0 && ShaderPace.SpentAt(1) == 1 && ShaderPace.SpentAt(-1) == 0 && ShaderPace.SpentAt(2) == 1 && ShaderPace.SpentAt(Double.NaN) == 0,"the ends of the curve");
        var runs = new[]{
            new[]{ 9946, 358, 0, 0, 15, 1, 31, 22, 60, 107, 90, 210, 121, 312, 180, 704, 240, 2011, 300, 7680 },
            new[]{ 10113, 362, 0, 0, 16, 3, 31, 29, 60, 114, 90, 220, 120, 329, 180, 688, 240, 1544, 300, 4561, 330, 6670 } };
        foreach (var run in runs) for (int i = 2; i < run.Length; i += 2) {
            int real = run[1] - run[i];
            var said = ShaderPace.LongestFirst(ShaderPace.Time(run[0],false,0,32,32),run[i],0,(double)run[i + 1] / run[0]);
            Need(said.Low - 40 <= real && real <= said.High + 40,"a first preparation of " + run[0] + ", after " + run[i] + " s: " + (int)said.Low + " to " + (int)said.High + " s said, " + real + " s left");
        }
        var whole = ShaderPace.Time(9946,false,0,32,32);
        var paused = ShaderPace.LongestFirst(whole,0,0.0445,0.0445); var taken = ShaderPace.LongestFirst(whole,60,0.0445,0.1);
        Need(paused.High < whole.High * 0.6 && taken.High < paused.High && !ShaderPace.LongestFirst(default(ShaderTime),10,0,0.5).Known,"taken up after a pause, the longest ones are done: " + (int)paused.Low + " to " + (int)paused.High + " s, then " + (int)taken.High);
        Need(ShaderPace.Follows(whole,900,0,0.0001) && ShaderPace.Follows(whole,60,0.0445,0.1) && ShaderPace.Follows(whole,20,0.925,0.925),"a preparation cut before its end goes on as it began");
        Need(!ShaderPace.Follows(whole,60,0.925,0.935) && !ShaderPace.Follows(whole,120,0.6,0.62),"other shaders than its rest, such as those of a setting turned on: their own pace");
        Need(ShaderPace.LongestFirst(whole,400,0,1).High == 0 && ShaderPace.Worth(9946,0,9946) == 9946 && ShaderPace.Worth(0,0,0) == 0 && ShaderPace.Worth(9946,9946,9946) == 0,"nothing left");
        var cut = new PaceMeter();
        cut.Add(0,0,32); cut.Add(15,1,32); cut.Add(180,704,32);
        double after = ShaderPace.Learn(0,false,cut.Worth(0,9946),cut.ThreadSeconds,32) / 32;
        Need(after > 0.75 && after < 1.25,"half a preparation, its longest shaders alone, gives the pace of a whole one: " + after);
        foreach (double speed in new[]{ 0.5, 1, 1.25 }) FirstOf(speed,12);
        QuickStart(93185,12);
        Need(ShaderPace.RestAfter(0,12) == 0 && ShaderPace.RestAfter(Double.NaN,12) == 0,"no Essential timed: the rest as announced before");
        double most = ShaderPace.CompleteThread * 12;
        Need(ShaderPace.RestAfter(1000,12) <= most * ShaderPace.FastestPart && ShaderPace.RestAfter(0.001,12) >= most * ShaderPace.SlowestPart,"an Essential read back from the driver's own cache, or one that slept, taken for a pace");
        Need(ShaderPace.Time(1000,true,40,12,12,20).Measured && Math.Abs(ShaderPace.Time(1000,true,40,12,12,20).Low - 25) < 0.001,"the rest timed on this PC comes before what Essential says of it");
        Need(ShaderPace.Time(1000,false,0,12,12,20).Low == ShaderPace.Time(1000,false,0,12,12).Low,"Essential takes the rest's pace");
        var trial = ThreadPace.Measure();
        Need(trial.Known && trial.Best <= trial.Whole / 9 && ThreadPace.Began(trial,12).EndsWith(", 12 threads"),"the trial of a thread: " + ThreadPace.Began(trial,12));
        Need(ThreadPace.Ended(false,11099,13215,new ThreadPace.Trial { Best = 22.04, Whole = 250 }) == "Thread pace: Essential, 11099 shaders in 13215 s of threads, 0.840 a second for each thread; trial 22.04 ms"
            && ThreadPace.Ended(true,500,100,default(ThreadPace.Trial)).EndsWith("; trial not made"),"the trial and the pace in one line: " + ThreadPace.Ended(false,11099,13215,trial));
        Console.WriteLine("shaderPace: a range from the threads before any run, corrected by short runs too; the longest shaders come first, and the time left follows that; "
            + "Essential's own pace corrects the rest once, when it ends, on a PC half as fast as announced or a faster one");
    }

    static void QuickStart(int total,int threads) {
        const double known = 0.15, times = 10;
        double rate = ShaderPace.CompleteThread * 0.8 * threads, quick = total * known / (rate * times), all = quick + total * (1 - known) / rate;
        var clock = new WarmClock(); clock.Add(0,0);
        var shown = default(ShaderTime); int looks = 0, wrong = 0, held = 0;
        for (double at = 5; at < all; at += 5) {
            int done = (int)(Math.Min(at,quick) * rate * times + Math.Max(0,at - quick) * rate);
            clock.Add(at,done);
            shown = ShaderPace.Left(ShaderPace.Time(total - done,true,0,threads,threads),clock.Rate,total - done,(double)done / total).Under(shown);
            looks++;
            if (shown.High < (all - at) / 2) { wrong++; held++; } else held = 0;
            Need(held <= 20,"shaders the driver knew made ten times as fast, then the others: " + (int)shown.Low + " to " + (int)shown.High + " s said, " + (int)(all - at) + " s left, for " + held * 5 + " s");
        }
        Need(wrong * 5 < looks,"a quick start leaves less than half of the time said for " + wrong + " looks of " + looks);
    }

    static void FirstOf(double speed,int threads) {
        const int essential = 11144, rest = 104329 - essential;
        double first = essential / (ShaderPace.EssentialMade * speed * threads), then = rest * (1 + ShaderPace.Spread) / (2 * ShaderPace.CompleteThread * speed * threads);
        string pc = "a PC " + speed + " times as fast as announced: ";
        Func<double,double> made = spent => {
            double low = 0, high = 1;
            for (int i = 0; i < 50; i++) { double half = (low + high) / 2; if (ShaderPace.SpentAt(half) < spent) low = half; else high = half; }
            return low;
        };
        var whole = ShaderPace.Time(essential,false,0,threads,threads); var before = ShaderPace.Time(rest,true,0,threads,threads);
        var shown = whole; int rises = 0;
        Action<ShaderTime,double> step = (next,seconds) => {
            next = next.Under(shown);
            if (next.High > shown.High || next.Low > shown.Low) rises++;
            Need(next.Low <= next.High && next.High > 0,pc + "after " + (int)seconds + " s, " + (int)next.Low + " to " + (int)next.High + " s left");
            shown = next;
        };
        var meter = new PaceMeter(); meter.Add(0,1,threads);
        for (double at = 5; at < first; at += 5) {
            int done = (int)(made(at / first) * essential);
            meter.Add(at,done,threads);
            step(ShaderPace.LongestFirst(whole,at,0,(double)done / essential),at);
        }
        Need(rises == 0,pc + "the time left of Essential goes up " + rises + " times on its way");
        meter.Add(first,essential,threads);
        double learned = ShaderPace.Learn(0,false,meter.Worth(0,essential),meter.ThreadSeconds,threads), pace = ShaderPace.RestAfter(learned,threads);
        var after = ShaderPace.Time(rest,true,0,threads,threads,pace);
        Need(!after.Measured && after.Low <= then && then <= after.High,pc + "the rest takes " + (int)then + " s, " + (int)after.Low + " to " + (int)after.High + " said once Essential is made");
        Need(speed < 1 ? after.Low > before.Low * 1.5 : speed > 1 ? after.High < before.High && after.High >= before.High * 0.7 : Math.Abs(after.Low - before.Low) < before.Low * 0.1,
            pc + "the rest said " + (int)before.Low + " to " + (int)before.High + " s before Essential, " + (int)after.Low + " to " + (int)after.High + " after");
        shown = after;
        for (double at = 5; at < then; at += 5) {
            int done = (int)(at / then * rest);
            step(ShaderPace.Left(ShaderPace.Time(rest - done,true,0,threads,threads,pace),done / at,rest - done,(double)done / rest),at);
        }
        Need(rises == 0,pc + "the time left of the rest goes up " + rises + " times on its way");
    }
}

internal sealed partial class Shell {
    internal static void ShaderWordsChecks(string home) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("shaderWords: " + what); };
        var p = new Preferences { onboarded = true, language = "en" };
        var shell = new Shell(home,p,true);
        Func<double,double,bool,string> time = (low,high,measured) => shell.ShaderTimeText(ShaderTime.Of(low,high,measured));
        need(time(0,0,true) == "" && time(20,50,true) == "less than a minute" && time(240,240,true) == "about 4\u00A0min","times: " + time(20,50,true) + ", " + time(240,240,true));
        need(time(240,360,false) == "4 to 6\u00A0min" && time(235,245,false) == "about 4\u00A0min","a range: " + time(240,360,false));
        need(time(3600,5400,false) == shell.T("timeRange",shell.Played(3600),shell.Played(5400)),"a range past an hour: " + time(3600,5400,false));
        var g = new GameEntry { title = "Stand-in", shaders = "needed", prepared = 4200, pipelines = 10000 };
        Func<ShaderPhase,Action<ShaderState>,ShaderState> state = (phase,set) => {
            var s = new ShaderState { Game = g, Phase = phase, Percent = 0.4299 };
            if (set != null) set(s);
            return s;
        };
        Action<string,string,string> said = (what,got,wanted) => need(got == wanted,what + ": " + got);
        said("preparing",shell.ShaderWord(state(ShaderPhase.Preparing,null)),"Preparing 42%");
        said("nothing counted",shell.ShaderWord(state(ShaderPhase.Preparing,s => s.Percent = null)),"Preparing");
        said("paused",shell.ShaderWord(state(ShaderPhase.Paused,null)),"Paused at 42%");
        said("stopped",shell.ShaderWord(state(ShaderPhase.Stopped,s => s.Percent = 0.59)),"Stopped at 59%");
        said("stalled",shell.ShaderWord(state(ShaderPhase.Stalled,s => s.Still = 90)),"No change for 1\u00A0min 30 s");
        said("finishing",shell.ShaderWord(state(ShaderPhase.Preparing,s => { s.Percent = null; s.Step = ShaderStep.Finishing; })),"Finishing");
        said("never 100% before the end",shell.ShaderPercent(state(ShaderPhase.Paused,s => s.Percent = 0.9999)),"99%");
        said("to prepare",shell.ShaderSub(state(ShaderPhase.ToPrepare,s => s.UntilPlay = ShaderTime.Of(240,360,false))),"Shaders first, 4 to 6\u00A0min");
        said("two passes",shell.ShaderSub(state(ShaderPhase.Preparing,s => { s.Step = ShaderStep.Compiling; s.Pass = s.Passes = 2; s.Left = ShaderTime.Of(120,120,true); })),"About 2\u00A0min left");
        said("reading",shell.ShaderSub(state(ShaderPhase.Preparing,s => { s.Step = ShaderStep.Reading; s.Pass = 1; s.Passes = 2; })),"Reading");
        said("then play",shell.ShaderSub(state(ShaderPhase.Preparing,s => { s.Step = ShaderStep.Compiling; s.ThenPlay = true; s.UntilPlay = ShaderTime.Of(240,240,true); })),"Starts in about 4\u00A0min");
        said("Complete at work",shell.ShaderSub(state(ShaderPhase.Preparing,s => { s.Step = ShaderStep.Compiling; s.EssentialReady = true; s.Left = ShaderTime.Of(360,360,true); })),"");
        foreach (string code in Locale.Codes) {
            var other = new Shell(home,new Preferences { onboarded = true, language = code },true);
            foreach (ShaderPhase phase in Enum.GetValues(typeof(ShaderPhase)))
            foreach (bool ready in new[]{false,true})
            foreach (bool then in new[]{false,true})
            foreach (ShaderStep step in Enum.GetValues(typeof(ShaderStep))) {
                var s = state(phase,x => { x.Step = step; x.EssentialReady = ready; x.ThenPlay = then; x.Still = 130; x.World = 69; x.UntilPlay = x.Left = ShaderTime.Of(240,360,false); });
                string word = other.ShaderWord(s), sub = other.ShaderSub(s);
                need(word.Length > 0 && !(word + sub).Contains("{") && !(word + sub).Contains("!") && (!sub.EndsWith(".") || sub.EndsWith(other.ShaderTimeText(s.Left))),code + " " + phase + ": " + word + " / " + sub);
            }
            Func<bool,bool,string> waits = (ready,then) => other.PaneMade(state(ShaderPhase.Preparing,x => { x.Percent = null; x.Step = ShaderStep.Finishing; x.Still = 130; x.Can = ShaderAct.Play | ShaderAct.PlayNow; x.EssentialReady = ready; x.ThenPlay = then; }));
            need(waits(true,false) == other.T("shaderPaneDriverPlay") && waits(false,false) == other.T("shaderPaneDriver") && waits(true,true) == waits(false,false) && waits(false,true) == waits(false,false)
                && waits(true,false).StartsWith(waits(false,false),StringComparison.Ordinal) && waits(true,false).Length > waits(false,false).Length && (code == "en" || waits(false,false) != shell.T("shaderPaneDriver")),code + ": the wait for the driver: " + waits(true,false));
            foreach (ShaderAct act in Enum.GetValues(typeof(ShaderAct))) need(act == ShaderAct.None || (other.ShaderActWord(act).Length > 0 && !other.ShaderActNote(act,g).Contains("{")),code + ": the words of " + act);
        }
        var old = new[]{"the Warm-up","Warm-up page","Shader Preparation","la Préparation","La Préparation","Chauffe"};
        Action<string,string> current = (what,text) => {
            foreach (string name in old) need(text.IndexOf(name,StringComparison.Ordinal) < 0,what + " says " + name);
        };
        current("the help in English",Cli.Help("en")); current("the help in French",Cli.Help("fr")); current("the error codes",ErrorCodes.Resource());
        var guides = Directory.GetFiles(GuideFolder(),"*.md");
        foreach (string guide in guides) current(Path.GetFileName(guide),File.ReadAllText(guide));
        Console.WriteLine("shaderWords: every phase and action in " + Locale.Codes.Length + " languages, times as a range before a measure, one name in the command line and " + guides.Length + " guides");
    }

    internal static void UpdateShadersChecks(string root,string home) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("updateShaders: " + what); };
        string newer = UpdateFeedChecks.Newer(Product.Version), tag = "v" + newer;
        using (new UpdateFeedChecks.Saved()) {
            Environment.SetEnvironmentVariable("COROQ_UPDATE_ISOLATION",null);
            Updater.RootForTests = Path.Combine(root,"updates");
            var store = UpdateStore.Current;
            Func<string,bool> rebuilds = now => UpdateShaders.Rebuild(newer,new Product.Receipt { cache_digest = now },null);
            need(!rebuilds("now"),"nothing downloaded");
            store.Begin(tag);
            string staged = Directory.CreateDirectory(Path.Combine(store.Folder(tag),"staged")).FullName, receipt = Path.Combine(staged,"native","build.json");
            store.Publish(new UpdateRecord { tag = tag, from = Product.Version, install = store.Install, staged = staged, backup = UpdateStore.Backup(store.Install,Product.Version), state = "staged" });
            need(store.Ready(tag) != null && !rebuilds("now"),"an update that leaves the engine alone");
            Directory.CreateDirectory(Path.GetDirectoryName(receipt));
            File.WriteAllText(receipt,"{\"cache_digest\":\"now\"}"); need(!rebuilds("now"),"the same key");
            File.WriteAllText(receipt,"{\"cache_digest\":\"next\"}"); need(rebuilds("now"),"another key");
            need(!rebuilds(null),"no key to compare with");
            File.WriteAllText(receipt,"{\"cache_digest\":\"next\",\"cache_digests\":{\"nvidia\":\"n1\",\"amd\":\"a2\",\"intel\":\"i1\"}}");
            var makers = new[]{ ShaderKeys.Nvidia, ShaderKeys.Amd, ShaderKeys.Intel };
            Func<Dictionary<string,string>,string> again = own => String.Join(" ",makers.Where(maker => UpdateShaders.Rebuild(newer,new Product.Receipt { cache_digest = "now", cache_digests = own },maker)));
            need(again(ByMaker("n1","a1","i1")) == ShaderKeys.Amd,"a fix for the cards of one maker: " + again(ByMaker("n1","a1","i1")));
            need(again(null) == String.Join(" ",makers),"from a version with one key for every card: " + again(null));
            File.WriteAllText(receipt,"{"); need(!rebuilds("now"),"an unreadable receipt");
        }
        Func<GameEntry> game = () => new GameEntry { title = "Stand-in", path = @"C:\Games\Stand-in\title.exe", preload = true, shaders = "ready", prepared = 6000, pipelines = 6000, essentialTotal = 6000 };
        foreach (string code in Locale.Codes) {
            var shell = new Shell(home,new Preferences { onboarded = true, language = code },true);
            var g = game();
            need(shell.UpdateShaderLine(g) == null,code + ": no update waits");
            shell.feedReady = newer; need(shell.UpdateShaderLine(g) == null,code + ": the shaders stay");
            shell.updateRebuilds = true;
            string line = shell.UpdateShaderLine(g);
            var after = game(); Outdate(after,"engine");
            string time = shell.ShaderTimeBare(shell.ShadersOf(after).UntilPlay);
            need(time.Length > 0 && line != null && line.EndsWith(time) && !line.Contains("{") && !line.Contains("!"),code + ": " + line);
            need(shell.ShaderSub(shell.ShadersOf(after)).EndsWith(time),code + ": Play gives another time once it is updated: " + shell.ShaderSub(shell.ShadersOf(after)));
            need(code != "en" || line == "Then shaders, " + time,line);
            shell.prefs.library = new List<GameEntry>();
            need(shell.UpdateReadyText() == shell.T("updateReadyBody"),code + ": the update's line without a game to prepare");
            shell.prefs.library = new List<GameEntry> { g };
            need(shell.UpdateReadyText() == shell.Follow(shell.T("updateReadyBody"),shell.T("updateReadyShaders",shell.ShaderTimeText(shell.ShadersOf(after).UntilPlay))) && !shell.UpdateReadyText().Contains("\u3002 "),code + ": the update's line: " + shell.UpdateReadyText());
            shell.demoFeed = FeedAs(FeedPhase.Ready,newer,shell.T("updateReadyTitle",newer),shell.UpdateReadyText());
            var news = LogicalTexts(shell.NewsPage()).ToList();
            need(news.Contains(ProductNames.Product + " " + newer) && news.Contains(shell.T("updateLabel.ready")) && news.Contains(shell.UpdateReadyText()),code + ": What's new names the update that is ready, and says what follows");
            need(g.shaders == "ready" && g.prepared == 6000 && g.staleBy == null,"the game itself is changed");
            g.preload = false; need(shell.UpdateShaderLine(g) == null && shell.UpdateReadyText() == shell.T("updateReadyBody"),code + ": a game whose shaders are not prepared ahead");
        }
        Console.WriteLine("updateShaders: an update that changes the shaders' key says so before it is installed, with the time Play gives after it, in " + Locale.Codes.Length + " languages");
    }

    internal static void ShaderActsChecks(string root,string home) {
        System.Windows.Media.RenderOptions.ProcessRenderMode = System.Windows.Interop.RenderMode.SoftwareOnly;
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("shaderActs: " + what); };
        const int essential = 6000, rest = 30000;
        Func<string,string> title = name => {
            string folder = Directory.CreateDirectory(Path.Combine(root,name)).FullName;
            File.WriteAllText(Path.Combine(folder,"MicrosoftGame.config"),"<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
            File.WriteAllText(Path.Combine(folder,"title.exe"),"stand-in");
            return Path.Combine(folder,"title.exe");
        };
        bool quiet = NoWindowsNotice;
        ProcessStartInfo play = null;
        LaunchProbe = start => play = start;
        EngineRunningProbe = () => false;
        EnginePidsProbe = () => new int[0];
        var made = new Dictionary<string,int>();
        Shell shell = null;
        Func<string> at = () => (string)shell.Dispatcher.Invoke(new Func<string>(() => shell.warmGame.path));
        Func<int> done = () => { string key = at(); int n; return made.TryGetValue(key,out n) ? n : 0; };
        Action<GameEntry> during = null;
        var runs = new List<string>();
        bool stuck = false, mute = false;
        string refusal = null;
        var ended = new System.Threading.ManualResetEvent(false);
        Precompile.AbortProbe = () => ended.Set();
        Precompile.ReadProbe = (console,progress) => 0;
        Precompile.ScopeProbe = console => essential;
        Precompile.CheckProbe = (console,level) => mute ? (int?)null : level == "essential" ? Math.Max(0,essential - done()) : Math.Max(0,essential + rest - done());
        Precompile.RunProbe = (console,total) => {
            string key = at(); bool stopped = false;
            shell.Dispatcher.Invoke(new Action(delegate {
                runs.Add(Path.GetFileName(Path.GetDirectoryName(key)) + (shell.warmFull ? " complete" : " essential"));
                shell.ShowWarmProgress(new WarmupProgress { Done = 1, Total = total });
                shell.warmStart = shell.warmStart.AddSeconds(-10);
                shell.ShowWarmProgress(new WarmupProgress { Done = total / 4, Total = total });
                if (during != null) { var act = during; during = null; act(shell.warmGame); }
                stopped = shell.warmSkip;
            }));
            if (refusal != null) throw new Problem("warmupUnsupported",refusal);
            if (stuck) {
                stuck = false;
                bool killed = ended.WaitOne(20000); ended.Reset();
                throw new Problem(killed ? "warmupFailed" : "warmupUnsupported","1");
            }
            int n = stopped ? total / 4 : total, had;
            made[key] = (made.TryGetValue(key,out had) ? had : 0) + n;
            return new WarmupProgress { Done = n, Total = total, Skipped = stopped };
        };
        try {
            NoWindowsNotice = true;
            var p = new Preferences { onboarded = true, console = "series-s", language = "en", prepLevel = "essential", data = Path.Combine(root,"data"), cache = Path.Combine(root,"cache") };
            shell = new Shell(home,p,false) { commitAccepted = true };
            shell.Go("library");
            var a = shell.AddGame(title("a")); var b = shell.AddGame(title("b")); var c = shell.AddGame(title("c"));
            Action<string> settle = what => {
                var until = DateTime.UtcNow.AddSeconds(30);
                Pump(() => shell.warmGame == null && shell.warmQueue.Count == 0,30000);
                need(shell.warmGame == null && DateTime.UtcNow < until,what + ": never settled");
            };
            var told = new List<ShaderState>();
            double quarter = ShaderPace.SpentAt(0.25);
            shell.ShadersChanged += s => told.Add(s);

            need(shell.ShadersOf(a).Phase == ShaderPhase.ToPrepare && shell.ShadersOf(a).UntilPlay.Known && !shell.ShadersOf(a).UntilPlay.Measured,"a new game: a range before any measure");
            during = g => {
                var s = shell.ShadersOf(g);
                need(s.Phase == ShaderPhase.Preparing && s.Step == ShaderStep.Compiling && s.Percent == quarter && s.Total == essential && s.Offers(ShaderAct.Pause) && s.Left.Known,"at work: " + s.Phase + " " + s.Percent);
                shell.warmStart = shell.warmStart.AddSeconds(-8);
                var later = shell.ShadersOf(g);
                need(later.Left.Known && later.Left.Low <= s.Left.Low && later.Left.High <= s.Left.High,"at work: the time left goes up, " + (int)s.Left.High + " to " + (int)later.Left.High + " s");
                shell.DoShaders(g,ShaderAct.Pause);
                need(shell.ShadersOf(g).Stopping && shell.ShadersOf(g).Can == ShaderAct.None,"Pause: the stop is said, no action meanwhile");
            };
            shell.DoShaders(a,ShaderAct.Prepare);
            settle("Pause");
            need(p.restRate == 0,"Pause: the time of the rest changed before the end of Essential");
            var held = shell.ShadersOf(a);
            need(held.Phase == ShaderPhase.Paused && held.Percent == quarter && held.Main == ShaderAct.Resume && a.prepPaused,"Pause: " + held.Phase + " at " + held.Percent);
            need(told.Any(s => s.Phase == ShaderPhase.Preparing && s.Percent == quarter) && told.Last(s => s.Game == a).Phase == ShaderPhase.Paused,"the changes said: " + String.Join(", ",told.Select(s => s.Phase)));
            int count = told.Count; shell.RefreshWarm(); need(told.Count == count,"nothing changed, yet something is said");
            a.autoPrepare = true;
            need(!shell.ResumeBackground() && shell.warmGame == null,"Pause: taken up by the background");
            shell.Persist(); shell.SettingsSaved.GetAwaiter().GetResult();
            var again = Preferences.Load(home).library.Single(g => g.path == a.path);
            need(again.prepPaused && NextBackground(new[]{again},new List<GameEntry>(),x => true) == null,"Pause: forgotten by the next start");
            shell.DoShaders(a,ShaderAct.Resume);
            settle("Resume");
            need(!a.prepPaused && a.shaders == "ready" && made[a.path] == essential && a.prepared == essential && a.pipelines == essential,"Resume: " + made[a.path] + " made, " + a.prepared + " of " + a.pipelines + " counted");

            during = g => {
                shell.Launch(g);
                need(shell.overlay.Children.Count == 1 && !shell.warmSkip && shell.warmThenPlay == null,"Play during Essential: no question, or the run stopped before the answer");
                shell.overlay.Children.Clear();
                shell.DoShaders(g,ShaderAct.PrepareThenPlay);
                need(shell.warmThenPlay == g && !shell.warmSkip && shell.ShadersOf(g).ThenPlay && shell.ShadersOf(g).UntilPlay.Known,"Prepare, then play during Essential: joins the run");
                shell.Launch(g);
                need(shell.overlay.Children.Count == 0 && !shell.warmSkip,"Play again while it waits: asked twice");
                shell.DoShaders(g,ShaderAct.Cancel);
                need(shell.warmThenPlay == null && shell.warmSkip,"Cancel: the game would still start");
            };
            play = null;
            shell.DoShaders(b,ShaderAct.Prepare);
            settle("Cancel");
            need(play == null && !b.prepPaused && shell.ShadersOf(b).Phase == ShaderPhase.ToPrepare && shell.ShadersOf(b).Percent == quarter,"Cancel: " + shell.ShadersOf(b).Phase + " at " + shell.ShadersOf(b).Percent);
            b.autoPrepare = true; need(!shell.ResumeBackground(),"Cancel: taken up again in the same start"); b.autoPrepare = false;

            runs.Clear();
            during = g => { shell.DoShaders(g,ShaderAct.PlayNow); need(shell.launchAfterWarm == g && shell.warmSkip,"Play now: the run does not give way"); };
            play = null;
            shell.DoShaders(b,ShaderAct.Prepare);
            Pump(() => play != null,30000);
            need(play != null && (Precompile.NeededFirst ? play.EnvironmentVariables["COROQ_PRECOMPILE_SCOPE"] == "needed" : play.EnvironmentVariables["COROQ_SKIP_PRELOAD"] == "1"),"Play now: the game's own shader step prepares more than it says");
            need(shell.warmQueue.Contains(b) && shell.ShadersOf(b).Phase == ShaderPhase.Queued,"Play now: its preparation is lost");
            need(shell.GoOnPreparing(),"after the game: nothing goes on"); settle("after the game");
            need(b.shaders == "ready" && runs.SequenceEqual(new[]{"b essential","b essential"}),"after the game: " + String.Join(", ",runs));

            runs.Clear(); play = null;
            during = g => { shell.Launch(a); need(shell.launchAfterWarm == a && !shell.launchAfterWarmNow,"Play on a ready game: the run at work holds it"); };
            shell.DoShaders(c,ShaderAct.Prepare);
            Pump(() => play != null,30000);
            need(play != null && play.EnvironmentVariables["COROQ_SKIP_PRELOAD"] == null && shell.warmQueue.Contains(c),"Play on a ready game: its own check skipped, or the other's preparation lost");
            shell.warmQueue.Clear();

            foreach (var g in new[]{a,b,c}) { g.shaders = "needed"; g.prepared = 0; made[g.path] = 0; }
            runs.Clear();
            during = g => {
                need(shell.ShaderQueue().Select(s => s.Game).SequenceEqual(new[]{a,b,c}) && shell.ShadersOf(c).Phase == ShaderPhase.Queued,"the queue: " + String.Join(", ",shell.ShaderQueue().Select(s => s.Game.path)));
                shell.DoShaders(c,ShaderAct.PrepareThenPlay);
            };
            play = null;
            shell.PrepareAllShaders();
            Pump(() => play != null,30000);
            need(play != null && c.shaders == "ready" && runs.SequenceEqual(new[]{"a essential","c essential"}),"Prepare, then play goes first: " + String.Join(", ",runs));
            need(shell.warmQueue.SequenceEqual(new[]{a,b}),"the others wait behind it: " + String.Join(", ",shell.warmQueue.Select(g => g.path)));
            during = g => shell.PauseAllShaders();
            shell.GoOnPreparing(); settle("Pause all");
            need(a.prepPaused && b.prepPaused && a.shaders != "ready" && b.shaders != "ready" && shell.ShaderQueue().Count == 0,"Pause all: something goes on");

            runs.Clear();
            during = g => {
                shell.warmStart = shell.warmStart.AddSeconds(-100);
                need(shell.ShadersOf(g).Phase == ShaderPhase.Stalled && shell.ShadersOf(g).Main == ShaderAct.Retry && !shell.ShadersOf(g).Left.Known,"no change for 100 s: " + shell.ShadersOf(g).Phase);
                shell.DoShaders(g,ShaderAct.Retry);
            };
            shell.DoShaders(a,ShaderAct.Resume);
            settle("Try again");
            need(a.shaders == "ready" && runs.SequenceEqual(new[]{"a essential","a essential"}),"Try again: " + String.Join(", ",runs));

            Action<GameEntry,ShaderAct> silent = (g,act) => {
                stuck = true;
                shell.warmStart = shell.warmStart.AddSeconds(-100);
                shell.DoShaders(g,act);
                shell.PrepGuardTick();
                need(!shell.warmAborted,act + ": the engine ended before its ten seconds");
                shell.warmStopAt = DateTime.UtcNow.AddSeconds(-11);
                shell.PrepGuardTick();
                need(shell.warmAborted,act + ": an engine that does not answer is left running");
            };
            foreach (var g in new[]{a,b}) { g.shaders = "needed"; g.prepared = 0; g.prepPaused = false; made[g.path] = 0; }
            runs.Clear();
            during = g => silent(g,ShaderAct.Retry);
            shell.DoShaders(a,ShaderAct.Prepare);
            settle("Try again, no answer");
            need(a.shaders == "ready" && runs.SequenceEqual(new[]{"a essential","a essential"}) && shell.ShadersOf(a).Failure == null,"Try again, no answer: " + String.Join(", ",runs));
            during = g => silent(g,ShaderAct.Pause);
            shell.DoShaders(b,ShaderAct.Prepare);
            settle("Pause, no answer");
            held = shell.ShadersOf(b);
            need(held.Phase == ShaderPhase.Paused && held.Percent == quarter && held.Failure == null && !WarmRetry.Blocked(b,false,Product.Version),"Pause, no answer: " + held.Phase + " at " + held.Percent + ", " + held.Failure);

            p.prepLevel = "complete"; a.fullWanted = true; a.fullChecked = true; a.fullLeft = rest; a.manifestTotal = a.manifestBuildable = essential + rest;
            runs.Clear(); play = null;
            during = g => {
                var s = shell.ShadersOf(g);
                need(s.EssentialReady && s.Main == ShaderAct.Play && s.Phase == ShaderPhase.Preparing && s.Complete,"Complete at work: Play is not open");
                shell.DoShaders(g,ShaderAct.Play);
            };
            need(shell.ResumeBackground(),"Complete does not start in the background");
            Pump(() => play != null,30000);
            need(play != null && play.EnvironmentVariables["COROQ_SKIP_PRELOAD"] == null && CompleteDue(a) && !shell.bgHeld.Contains(a),"Play during Complete: held, or the rest lost");
            need(shell.GoOnPreparing(),"the rest does not go on after the game"); settle("the rest");
            need(a.fullChecked && a.fullLeft == 0 && shell.ShadersOf(a).Phase == ShaderPhase.Ready && shell.ShadersOf(a).Percent == 1,"the rest: " + a.fullLeft + " left");

            p.prepLevel = "essential"; mute = true;
            shell.DoShaders(b,ShaderAct.Resume);
            settle("an engine that gives no count");
            held = shell.ShadersOf(b);
            need(held.Phase == ShaderPhase.Stopped && held.Failure == shell.T("warmupFailed") && held.Main == ShaderAct.Resume,"an engine that gives no count: " + held.Phase + ", " + held.Failure);
            mute = false;
            ThreadPace.Probe = () => new ThreadPace.Trial { Best = 22.04, Whole = 250 };
            shell.DoShaders(b,ShaderAct.Resume);
            settle("after it");
            ThreadPace.Probe = null;
            string log = File.ReadAllText(Path.Combine(home,"launcher.log"));
            need(log.Contains("Thread pace: trial 22.04 ms (") && log.Contains(" a second for each thread; trial 22.04 ms"),"the trial of a thread, or the pace of the preparation after it, is not in the log");
            need(b.shaders == "ready" && shell.ShadersOf(b).Failure == null,"after an engine that gave no count: " + b.shaders);
            foreach (string reason in new[]{ EngineStops[0][1],"another reason" }) {
                b.shaders = "needed"; b.prepared = 0; made[b.path] = 0; refusal = reason;
                shell.DoShaders(b,shell.ShadersOf(b).Offers(ShaderAct.Prepare) ? ShaderAct.Prepare : ShaderAct.Resume);
                settle("an engine that refuses this PC");
                need(shell.ShadersOf(b).Failure == (StopWords.Why(shell.locale,reason) ?? shell.T("warmupUnsupported",reason)),"an engine that refuses this PC: " + shell.ShadersOf(b).Failure);
            }
            refusal = null;

            File.WriteAllText(Path.Combine(home,"precompile.log"),"precompile done=72 total=72 failed=0");
            shell.Preloaded(a,DateTime.UtcNow.AddMinutes(-1));
            need(a.pipelines == essential && a.prepared == essential,"a session changed the count: " + a.prepared + " of " + a.pipelines);
            need(p.essentialRate > 0 && p.prepRate > 0 && p.restRate > 0,"no pace learned from short runs");
        } finally {
            LaunchProbe = null; EngineRunningProbe = null; EnginePidsProbe = null; ThreadPace.Probe = null;
            Precompile.ReadProbe = null; Precompile.ScopeProbe = null; Precompile.CheckProbe = null; Precompile.RunProbe = null; Precompile.AbortProbe = null;
            NoWindowsNotice = quiet;
        }
        Console.WriteLine("shaderActs: Pause kept over a restart, Cancel, Resume and Try again, Play now and Play while another run gives way, the queue, Prepare, then play first, the rest in the background");
    }
}
}
