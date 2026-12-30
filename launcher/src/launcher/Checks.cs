// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.IO.Compression;
using System.Linq;
using System.Text;

namespace Coroq {
internal static class Checks {
    static void CardDiagnosticsChecks() {
        var prefs = new Preferences();
        var start = new System.Diagnostics.ProcessStartInfo();
        var keys = new[]{"COROQ_D3D12_DRED","COROQ_GPU_MARKERS","COROQ_VARIANT_PROGRAMS"};
        foreach (string key in keys) start.EnvironmentVariables.Remove(key);
        Product.ApplyCardDiagnostics(start,prefs,false);
        Check(!prefs.cardDiagnostics && keys.All(k => !start.EnvironmentVariables.ContainsKey(k)));
        prefs.cardDiagnostics = true;
        Product.ApplyCardDiagnostics(start,prefs,true);
        Check(keys.All(k => !start.EnvironmentVariables.ContainsKey(k)));
        Product.ApplyCardDiagnostics(start,prefs,false);
        Check(keys.All(k => start.EnvironmentVariables[k] == "1"));
        foreach (string key in keys) start.EnvironmentVariables[key] = "0";
        Product.ApplyCardDiagnostics(start,prefs,false);
        Check(keys.All(k => start.EnvironmentVariables[k] == "0"));
    }

    static void FirstBurstChecks() {
        var at = new DateTime(2026,1,1,23,59,59,DateTimeKind.Utc);
        string users = Path.Combine("C:" + Path.DirectorySeparatorChar,"Users");
        var privacy = new DiagnosticPrivacy(Path.Combine(users,"SampleAccount"),"SampleAccount","SAMPLE-PC");
        Func<string,int,int,string,WindowsEvents.Event> ev = (source,id,ms,message) => new WindowsEvents.Event {
            Provider = source, Id = id, Time = at.AddMilliseconds(ms), Level = "error", Text = message };
        var reset = ev("Display",4101,7,"driver recovered");
        var first = ev("amdkmdag",141,53,"TDR " + Path.Combine(users,"OtherAccount","Desktop","probe.dmp") + " on SAMPLE-PC");
        var peer = ev("Microsoft-Windows-DxgKrnl",141,999,"second timeout SampleAccount");
        var wer = new[]{ev("Windows Error Reporting",1001,33,"LiveKernelEvent P1: 117"),
            ev("Windows Error Reporting",1001,1000,"LiveKernelEvent P1: 141 later burst")};
        const string window = "TimeCreated[@SystemTime>='2026-01-01T23:50:00.000Z']";
        Func<string,string,List<WindowsEvents.Event>,int,string> collect = (log,query,rows,limit) => {
            Check(log == "System" && query.Contains(window) && query.Contains("Provider[@Name='amdkmdag']"));
            if (limit == 1) {
                Check(query.Contains("EventID=141") && !query.Contains("4101"));
                rows.Add(first);
            } else {
                Check(query.Contains("EventID=4101") && query.Contains("@SystemTime>='2026-01-01T23:59:59.000Z'")
                    && query.Contains("@SystemTime<'2026-01-02T00:00:00.000Z'") && limit == WindowsEvents.Most + 1);
                rows.AddRange(new[]{peer,first,reset});
            }
            return null;
        };
        string burst = WindowsEvents.FirstBurst(window,wer,privacy,collect);
        Check(burst.Contains("first 141 burst: 2026-01-01T23:59:59Z (System 141)"));
        Check(burst.Contains("23:59:59.053Z  amdkmdag  141") && burst.Contains("TDR [folder]") && burst.Contains("probe.dmp"));
        Check(burst.Contains("driver recovered") && burst.IndexOf("driver recovered",StringComparison.Ordinal) < burst.IndexOf("TDR [folder]",StringComparison.Ordinal)
            && burst.IndexOf("second timeout",StringComparison.Ordinal) > burst.IndexOf("TDR [folder]",StringComparison.Ordinal));
        Check(!new[]{"SampleAccount","OtherAccount","SAMPLE-PC","later burst","P1: 117"}.Any(burst.Contains));
        Func<string,string,List<WindowsEvents.Event>,int,string> empty = (log,query,rows,limit) => null;
        Check(WindowsEvents.FirstBurst(window,wer,privacy,empty).Contains("2026-01-02T00:00:00Z (Application LiveKernelEvent 141)"));
        Check(WindowsEvents.FirstBurst(window,wer.Take(1),privacy,empty).Contains("none in window"));
        Check(WindowsEvents.FirstBurst(window,wer,privacy,(log,query,rows,limit) => "access denied").Contains("System not read (access denied)"));
    }

    static void Check(bool ok,[System.Runtime.CompilerServices.CallerLineNumber] int line = 0) {
        if (!ok) throw new InvalidOperationException("Assertion failed at Checks.cs line " + line);
    }
    static void RenderLost() {
        var lost = new System.Runtime.InteropServices.COMException("UCEERR_RENDERTHREADFAILURE (Exception from HRESULT: 0x88980406)",App.RenderThreadFailure);
        Check(App.RenderLost(lost) && App.RenderLost(new InvalidOperationException("wrapped",lost)) && App.RenderLost(new AggregateException(lost)));
        Check(!App.RenderLost(new InvalidOperationException("other")) && !App.RenderLost(new System.Runtime.InteropServices.COMException("device",unchecked((int)0x887A0005))) && !App.RenderLost(null));
        var before = System.Windows.Media.RenderOptions.ProcessRenderMode;
        try {
            System.Windows.Media.RenderOptions.ProcessRenderMode = System.Windows.Interop.RenderMode.Default;
            var failures = new List<DateTime>(); var losses = new List<DateTime>(); var lines = new List<string>();
            int offered = 0, redrawn = 0;
            var now = new DateTime(2026,12,7,19,0,0,DateTimeKind.Utc);
            Action<Exception> offer = ex => offered++;
            Check(App.WindowFailure(lost,failures,losses,offer,lines.Add,now,delegate { redrawn++; }));
            Check(offered == 0 && redrawn == 1 && System.Windows.Media.RenderOptions.ProcessRenderMode == System.Windows.Interop.RenderMode.SoftwareOnly);
            Check(lines.Count == 1 && lines[0].Contains("0x88980406") && lines[0].Contains("processor"));
            Check(App.WindowFailure(new InvalidOperationException("wrapped",lost),failures,losses,offer,lines.Add,now.AddSeconds(1),null) && offered == 0 && lines[1].Contains("again"));
            Check(App.WindowFailure(new InvalidOperationException("other"),failures,losses,offer,lines.Add,now.AddSeconds(2),null) && offered == 1 && failures.Count == 1);
            for (int i = 0; i < 3; i++) App.WindowFailure(lost,failures,losses,offer,lines.Add,now.AddSeconds(3 + i),null);
            Check(losses.Count == 5 && offered == 2);
            Check(App.WindowFailure(lost,new List<DateTime>(),losses,offer,lines.Add,now.AddSeconds(30),null) && offered == 2);
            var video = new System.Runtime.InteropServices.COMException("out of video memory",App.OutOfVideoMemory);
            Check(App.RenderLost(video) && App.LossCause(video).Contains("0x8876017C") && App.LossCause(lost).Contains("0x88980406"));
            Check(App.PartitionDied("NotifyPartitionIsZombie",null)
                && App.PartitionDied(null,"   at System.Windows.Media.MediaContext.NotifyPartitionIsZombie(Int32 failureCode)" + Environment.NewLine + "   at System.Windows.Media.MediaContext.NotifyChannelMessage()"));
            Check(!App.PartitionDied(null,null) && !App.PartitionDied("MeasureOverride","   at Coroq.Columns.MeasureOverride(Size available)") && !App.RenderLost(new OutOfMemoryException()));
            int told = 0; var shownIn = new List<Exception>(); var fresh = new List<DateTime>();
            Check(App.WindowFailure(video,fresh,new List<DateTime>(),offer,lines.Add,now.AddSeconds(60),null,delegate { told++; },e => { shownIn.Add(e); return true; })
                && told == 1 && offered == 2 && shownIn.Count == 0 && lines.Last().Contains("0x8876017C"));
            var failed = new InvalidOperationException("a page");
            Check(App.WindowFailure(failed,fresh,new List<DateTime>(),offer,lines.Add,now.AddSeconds(61),null,null,e => { shownIn.Add(e); return true; })
                && shownIn.Count == 1 && shownIn[0] == failed && offered == 2);
            Check(App.WindowFailure(failed,fresh,new List<DateTime>(),offer,lines.Add,now.AddSeconds(62),null,null,e => { throw new InvalidOperationException("the view"); })
                && offered == 3 && lines.Last().Contains("could not be shown"));
            Check(!App.WindowFailure(failed,fresh,new List<DateTime>(),offer,lines.Add,now.AddSeconds(63),null,null,e => true) && offered == 4);
            var frame = new System.Runtime.InteropServices.COMException("Desktop composition is disabled",App.CompositionOff);
            int said = lines.Count;
            Check(App.FrameSkipped(frame,lines.Add) && lines.Count == said + 1 && lines.Last().Contains("0x80263001") && !App.RenderLost(frame));
            Check(!App.FrameSkipped(failed,lines.Add) && !App.FrameSkipped(lost,lines.Add) && !App.FrameSkipped(null,lines.Add) && lines.Count == said + 1);
            Check(Shell.ReopenTarget("settings","general") == "settings:general" && Shell.ReopenTarget("settings",null) == "settings:general"
                && Shell.ReopenTarget("warmup",null) == "library" && Shell.ReopenTarget("details","general") == "library" && Shell.ReopenTarget("setup",null) == "library"
                && Shell.ReopenTarget("mods",null) == "library" && Shell.ReopenTarget("details",null,"mods",2) == "mods:2" && Shell.ReopenTarget("details",null,"tools",2) == "library");
        } finally { System.Windows.Media.RenderOptions.ProcessRenderMode = before; }
        Console.WriteLine("renderLost: UCEERR_RENDERTHREADFAILURE and the partition lost to video memory told apart, processor drawing, the window reopened, no crash box, a page's failure in its place, a frame without desktop composition passed over: PASS");
    }
    internal static int StandInEngine(string[] args) {
        string mode = args[1];
        if (mode == "aslr" && Product.TestHeadless) return AslrChecks.Probe(args);
        if (mode == "restart") return Environment.GetEnvironmentVariable(SessionEnd.RelaunchEnv) == "1" ? SessionEnd.RestartCode : 0;
        if (mode == "skip") {
            int me;
            using (var p = System.Diagnostics.Process.GetCurrentProcess()) me = p.Id;
            using (var skip = new System.Threading.EventWaitHandle(false,System.Threading.EventResetMode.ManualReset,ProcessTree.SkipShadersEvent(me)))
                return skip.WaitOne(TimeSpan.FromSeconds(30)) ? 0 : 5;
        }
        if (mode == "play" && args.Length >= 3) {
            string inner = args.Length >= 4 ? args[3] : "quit";
            using (var engine = System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(args[2],"--stand-in-engine " + inner) { UseShellExecute = false, CreateNoWindow = true })) {
                engine.WaitForExit();
                return engine.ExitCode;
            }
        }
        int self;
        using (var me = System.Diagnostics.Process.GetCurrentProcess()) self = me.Id;
        using (var quit = new System.Threading.EventWaitHandle(false,System.Threading.EventResetMode.ManualReset,ProcessTree.QuitEvent(self))) {
            if (!quit.WaitOne(TimeSpan.FromMinutes(3))) return 3;
            if (mode == "stay") { System.Threading.Thread.Sleep(TimeSpan.FromMinutes(3)); return 4; }
            System.Threading.Thread.Sleep(1500);
            return 0;
        }
    }
    static void PrepGuardTree() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("prep guard tree: " + what); };
        string self;
        using (var me = System.Diagnostics.Process.GetCurrentProcess()) self = me.MainModule.FileName;
        string folder = Files.Unique(Path.GetTempPath());
        Directory.CreateDirectory(folder);
        string engine = Path.Combine(folder,Product.EngineNames[0]);
        File.Copy(self,engine);
        try {
            using (var root = System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(self,"--stand-in-engine play \"" + engine + "\"") { UseShellExecute = false, CreateNoWindow = true })) {
                List<int> below = new List<int>();
                for (var until = DateTime.UtcNow.AddSeconds(20); below.Count == 0 && DateTime.UtcNow < until; System.Threading.Thread.Sleep(100)) below = ProcessTree.Of(root);
                need(below.Count == 1,"the stand-in engine under the play command (" + below.Count + ")");
                Func<List<int>> live = () => Product.EnginePids().Where(below.Contains).ToList();
                need(Precompile.ForeignNow(live),"an engine that runs and that the preparation did not start is foreign");
                Precompile.RegisterRoot(root);
                need(!Precompile.Foreign(below) && !Precompile.Foreign(new[]{ root.Id }),"the engine the preparation's engine started is the preparation's");
                need(Precompile.Foreign(new[]{ below[0] + 1000000 }),"another engine is foreign");
                int ended = 0;
                need(!Precompile.ForeignNow(delegate {
                    var asked = live();
                    if (asked.Count == 0) return asked;
                    ended += asked.Count;
                    ProcessTree.Quit(root,Product.EngineNames,ProcessTree.QuitWait,line => {});
                    root.WaitForExit(30000);
                    return asked;
                }) && ended == 1,"an engine of the preparation that ends between the asking and the tree is the preparation's (" + ended + ")");
                Precompile.Forget(root.Id);
            }
        } finally { try { Directory.Delete(folder,true); } catch (IOException) {} catch (UnauthorizedAccessException) {} }
        Console.WriteLine("prepGuardTree: an engine started by the preparation's own is the preparation's; any other is foreign");
    }
    static void RestartGameChecks() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("restartGame: " + what); };
        string self;
        using (var me = System.Diagnostics.Process.GetCurrentProcess()) self = me.MainModule.FileName;
        Func<bool,int> standIn = relaunches => {
            var start = new System.Diagnostics.ProcessStartInfo(self,"--stand-in-engine restart") { UseShellExecute = false, CreateNoWindow = true };
            if (relaunches) start.EnvironmentVariables[SessionEnd.RelaunchEnv] = "1"; else start.EnvironmentVariables.Remove(SessionEnd.RelaunchEnv);
            using (var p = System.Diagnostics.Process.Start(start)) { p.WaitForExit(); return p.ExitCode; }
        };
        int asked = standIn(true), alone = standIn(false);
        need(asked == SessionEnd.RestartCode && alone == 0,"the stand-in's exits: " + asked + " with the launcher's variable, " + alone + " without");
        need(SessionEnd.Of(asked,false,false,1) == SessionEnd.Kind.Restart,"a restart asked in game: the game starts again");
        need(SessionEnd.Of(asked,true,false,1) == SessionEnd.Kind.Ended,"stopped from the launcher meanwhile: ended");
        need(SessionEnd.Of(asked,false,true,1) == SessionEnd.Kind.BenchStopped,"in a benchmark's game: the player's stop, no report");
        need(SessionEnd.Of(asked,false,false,SessionEnd.QuickMost) == SessionEnd.Kind.GaveUp,"restarts that end at once, " + SessionEnd.QuickMost + " in a row: given up");
        need(SessionEnd.Of(alone,false,false,0) == SessionEnd.Kind.Ended && SessionEnd.Of(1,false,false,0) == SessionEnd.Kind.Crashed
            && SessionEnd.Of(1,true,false,0) == SessionEnd.Kind.Ended,"a quit, a crash, the player's stop: as before");
        foreach (string code in Locale.Codes) need(new Locale(code).T("journalEnd_restart").Length > 0,"the journal's words in " + code);
        Console.WriteLine("restartGame: the stand-in ends with " + asked + " under the launcher and " + alone + " alone; restart, stop, benchmark, give-up and crash ends");
    }
    static void SkipStartChecks() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("skipStart: " + what); };
        need(ProcessTree.SkipShadersEvent(4242) == @"Local\Coroq-SkipShaders-4242","the event's name");
        string self;
        using (var me = System.Diagnostics.Process.GetCurrentProcess()) self = me.MainModule.FileName;
        string folder = Files.Unique(Path.GetTempPath());
        Directory.CreateDirectory(folder);
        string engine = Path.Combine(folder,Product.EngineNames[0]);
        File.Copy(self,engine);
        try {
            using (var play = System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(self,"--stand-in-engine play \"" + engine + "\" skip") { UseShellExecute = false, CreateNoWindow = true })) {
                int set = 0;
                for (var until = DateTime.UtcNow.AddSeconds(20); set == 0 && DateTime.UtcNow < until; System.Threading.Thread.Sleep(100)) set = ProcessTree.SkipShaders(play,Product.EngineNames);
                need(set == 1,"the engine's skip event found under the play command and set (" + set + ")");
                need(play.WaitForExit(20000) && play.ExitCode == 0,"the engine went on after Skip (exit " + (play.HasExited ? play.ExitCode.ToString(System.Globalization.CultureInfo.InvariantCulture) : "none") + ")");
            }
        } finally { try { Directory.Delete(folder,true); } catch (IOException) {} catch (UnauthorizedAccessException) {} }
        var s = new JournalSession { Startup = "shaders", StartDone = 414, StartTotal = 2913, Phase = "running" };
        s.Startup = "shaders";
        need(Shell.SkipOffered(s,false) && !Shell.SkipOffered(s,true) && !Shell.SkipOffered(new JournalSession { Startup = "loading" },false),"Skip shown during the start's shaders only, until pressed");
        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            need(l.T("skipStartShadersNone").Length > 0,"the words in " + code);
        }
        Console.WriteLine("skipStart: the engine's skip event set under the play command, the engine going on; Skip during the start's shaders only");
    }
    static void CleanQuit(string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("clean quit: " + what); };
        need(ProcessTree.QuitWait == 30000 && ProcessTree.QuitEvent(4242) == @"Local\Coroq-Quit-4242","the wait and the event's name");
        string self;
        using (var me = System.Diagnostics.Process.GetCurrentProcess()) self = me.MainModule.FileName;
        string folder = Files.Unique(Path.GetTempPath());
        Directory.CreateDirectory(folder);
        string engine = Path.Combine(folder,Product.EngineNames[0]);
        File.Copy(self,engine);
        var started = new List<System.Diagnostics.Process>();
        Func<string,string,System.Diagnostics.Process> start = (file,arguments) => {
            var p = System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(file,arguments) { UseShellExecute = false, CreateNoWindow = true });
            started.Add(p);
            return p;
        };
        Func<System.Diagnostics.Process,bool> listening = root => {
            for (var until = DateTime.UtcNow.AddSeconds(20); DateTime.UtcNow < until; System.Threading.Thread.Sleep(100)) {
                var ids = new List<int> { root.Id }; ids.AddRange(ProcessTree.Of(root));
                foreach (int id in ids) {
                    System.Threading.EventWaitHandle e;
                    if (System.Threading.EventWaitHandle.TryOpenExisting(ProcessTree.QuitEvent(id),System.Security.AccessControl.EventWaitHandleRights.Synchronize,out e)) { e.Dispose(); return true; }
                }
                if (root.HasExited) return false;
            }
            return false;
        };
        try {
            var log = new List<string>();
            var play = start(self,"--stand-in-engine play \"" + engine + "\"");
            need(listening(play),"the engine under its play command listens");
            var clock = System.Diagnostics.Stopwatch.StartNew();
            string how = ProcessTree.Quit(play,Product.EngineNames,ProcessTree.QuitWait,log.Add);
            need(how == "quit" && play.WaitForExit(5000) && play.ExitCode == 0,"asked, ended by itself: " + how + ", exit " + (play.HasExited ? play.ExitCode.ToString() : "none"));
            need(clock.Elapsed.TotalSeconds < 10 && log.Any(l => l.Contains(": quit event")) && log.Any(l => l.StartsWith("The engine ended ")) && !log.Any(l => l.Contains("did not end")),
                "no kill, " + clock.Elapsed.TotalSeconds.ToString("0.0") + " s: " + String.Join(" | ",log));
            log.Clear();
            var hung = start(engine,"--stand-in-engine stay");
            need(listening(hung),"the hung engine listens");
            clock.Restart();
            how = ProcessTree.Quit(hung,Product.EngineNames,3000,log.Add);
            need(how == "killed" && hung.WaitForExit(5000) && hung.ExitCode == 1 && clock.Elapsed.TotalSeconds >= 2.9,"a hung engine is ended after the wait: " + how);
            need(log.Contains("The engine did not end within 3 s of the quit request; ended"),"said in the log: " + String.Join(" | ",log));
            var shell = new List<string>();
            how = ProcessTree.Quit(hung,Product.EngineNames,3000,shell.Add);
            need(how == "none" && shell.Count == 0,"an ended engine is not asked again");
            log.Clear();
            var installed = start(engine,"--stand-in-engine quit");
            need(listening(installed),"the installed engine listens");
            how = ProcessTree.QuitFile(engine,ProcessTree.QuitWait,log.Add);
            need(how == "quit" && installed.WaitForExit(5000) && installed.ExitCode == 0,"the update's stop asks the engine: " + how);
            need(ProcessTree.QuitFile(engine,ProcessTree.QuitWait,log.Add) == "none","none left");
            Console.WriteLine("cleanQuit: pass (" + String.Join(" | ",log) + ")");
        } finally {
            foreach (var p in started) { ProcessTree.Kill(p,5000); p.Dispose(); }
            try { Directory.Delete(folder,true); } catch (IOException) {} catch (UnauthorizedAccessException) {}
        }
    }
    static void FgName() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("fg name: " + what); };
        need(Shell.BenchFgWords("2x","2","fsr") == "FSR ×2","FSR ×2: " + Shell.BenchFgWords("2x","2","fsr"));
        need(Shell.BenchFgWords("2x","2","dlss") == "DLSS ×2","DLSS ×2");
        need(Shell.BenchFgWords("3x",null,"dlss") == "DLSS ×3","DLSS ×3 without a multiplier");
        need(Shell.BenchFgWords("2x","2",null) == "×2" && Shell.BenchFgWords("dynamic","2",null) == "dyn","a run that names no generator");
        Func<string,string,Dictionary<string,object>> caps = (running,choice) => new Dictionary<string,object> { {"format","coroq-capabilities"},
            {"frame_generation",new Dictionary<string,object> { {"engine_choice",choice},
                {"running",running == null ? null : new Dictionary<string,object> { {"generator",running}, {"multiplier","2x"}, {"dynamic",false} }} }} };
        need(Shell.BenchGenerator(caps("fsr","dlss"),"dlss") == "fsr","the engine's running generator wins over the one asked");
        need(Shell.BenchGenerator(caps(null,"fsr"),"dlss") == "dlss","the one asked when nothing ran");
        need(Shell.BenchGenerator(caps(null,"fsr"),null) == "fsr","the engine's automatic pick");
        need(Shell.BenchGenerator(null,null) == null && Shell.BenchGenerator(caps(null,null),"auto") == null,"nothing said");
        need(Shell.BenchFgWords("2x","2","xess") == "XeSS ×2","XeSS ×2: " + Shell.BenchFgWords("2x","2","xess"));
        need(Shell.BenchGenerator(caps("xess","fsr"),null) == "xess" && Shell.BenchGenerator(caps("xess","fsr"),"dlss") == "xess","XeSS running");
        need(Shell.BenchGenerator(caps(null,"fsr"),"xess") == "xess","a test.33 engine (nothing running under XeSS): the one asked");
        need(Shell.BenchGenerator(caps("foo","fsr"),"dlss") == "dlss" && Shell.BenchGenerator(caps("foo","fsr"),null) == "fsr","an unknown word: the one asked, then the engine's pick");
        var t0 = new DateTime(2026,12,7,20,0,0,DateTimeKind.Utc);
        Func<int,string,BenchRecord> run = (minutes,generator) => new BenchRecord { Folder = "f" + minutes, At = t0.AddMinutes(minutes), Status = "complete", Fps = 60, Warm = true,
            Settings = new Dictionary<string,object> { {"console","series-x"}, {"frame_generation","2x"}, {"frame_multiplier",2}, {"frame_generator",generator},
                {"engine","4f0c1d7a92be"}, {"scaling_mode",null}, {"middle_image","auto"}, {"dlss_rr",false}, {"fsr_rr",false}, {"dlss_preset","default"}, {"texture_budget","game"} } };
        BenchRecord dlss = run(0,"dlss"), fsr = run(10,"fsr"), unknown = run(20,null), now = run(30,"fsr");
        need(BenchHistory.Differences(dlss,fsr).SequenceEqual(new[]{"frame_generator"}),"DLSS then FSR: not comparable");
        need(BenchHistory.AllDifferences(dlss,fsr).SequenceEqual(new[]{"frame_generator"}),"the comparison names the generator");
        need(BenchHistory.Differences(unknown,fsr).Count == 0 && BenchHistory.AllDifferences(unknown,dlss).Count == 0,"a run that does not say matches");
        var comparable = BenchHistory.Comparable(new List<BenchRecord> { dlss, fsr, unknown, now },now);
        need(comparable.Contains(fsr) && comparable.Contains(unknown) && !comparable.Contains(dlss),"comparable runs");
        Console.WriteLine("fgName: pass");
    }
    static void DriverCacheChecks(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("driverCache: " + what); };
        need(NvProfileTable.CacheMiB(16L << 30) == 0x1000 && NvProfileTable.CacheMiB(15900L << 20) == 0x1000 && NvProfileTable.CacheMiB(32L << 30) == 0x2800
            && NvProfileTable.CacheMiB(null) == 0x2800 && DriverCache.Cap(16L << 30,false) == 4L << 30 && DriverCache.Cap(64L << 30,false) == 10L << 30,"test.25's cap: 4 GB up to 16 GB of memory, 10 GB above");
        need(DriverCache.Cap(16L << 30,true) == DriverCache.SmallPcGiB << 30 && DriverCache.Cap(15900L << 20,true) == DriverCache.SmallPcGiB << 30 && DriverCache.Cap(null,true) == DriverCache.SmallPcGiB << 30
            && DriverCache.Cap(17L << 30,true) == 16L << 30 && DriverCache.Cap(32L << 30,true) == 16L << 30 && DriverCache.Cap(64L << 30,true) == 32L << 30 && DriverCache.SmallPcGiB == 8,
            "the threshold by tiers: 8, 16, 32 GiB");
        string before = Environment.GetEnvironmentVariable("COROQ_LAUNCHER_DXCAP");
        try {
            Environment.SetEnvironmentVariable("COROQ_LAUNCHER_DXCAP","0");
            need(!DriverCache.Tiered && DriverCache.Cap(16L << 30) == 4L << 30,"COROQ_LAUNCHER_DXCAP=0: test.25's cap");
            Environment.SetEnvironmentVariable("COROQ_LAUNCHER_DXCAP",null);
            need(DriverCache.Tiered && DriverCache.Cap(16L << 30) == 8L << 30,"by default: the tiers");
        } finally { Environment.SetEnvironmentVariable("COROQ_LAUNCHER_DXCAP",before); }
        Func<string,string,long,Dictionary<string,object>> file = (name,kind,bytes) => new Dictionary<string,object> { {"name",name}, {"bytes",bytes}, {"mapped_mb",bytes >> 20}, {"kind",kind} };
        Func<string,Dictionary<string,object>> caps = dir => Files.Json.Deserialize<Dictionary<string,object>>(Files.Json.Serialize(new Dictionary<string,object> {
            {"driver_cache_views",new Dictionary<string,object> { {"dir",dir}, {"at_utc","2026-12-08T10:00:00Z"}, {"files",new object[]{
                file("0002a91c415ef499.nvph","nvph",34359738368L), file("1c68a91c415ef499.nvph","nvph",65536), file("f4eb0000_ven_10de.dxcache-shm","shm",1 << 20),
                file("../0002a91c415ef499.nvph","nvph",1), file("0002A91C415EF499.NVPH","nvph",1), file("0002a91c415ef499.nvph","other",1) }} }} }));
        var listed = DriverCache.Listed(caps(DriverCache.DirWord));
        need(listed.Count == 2 && listed[0].Key == "0002a91c415ef499.nvph" && listed[0].Value == 34359738368L && listed[1].Key == "1c68a91c415ef499.nvph",
            "the engine's .nvph files only: " + String.Join(", ",listed.Select(f => f.Key + " " + f.Value)));
        need(DriverCache.Listed(caps("other")).Count == 0 && DriverCache.Listed(new Dictionary<string,object>()).Count == 0,"another folder or no word: nothing");
        var known = DriverCache.Known(new[]{ "1c68a91c415ef499.nvph", "../x.nvph" },listed.Select(f => f.Key));
        need(known.SequenceEqual(new[]{ "0002a91c415ef499.nvph", "1c68a91c415ef499.nvph" }),"known: " + String.Join(", ",known));
        var sizes = new Dictionary<string,long> { {"0002a91c415ef499.nvph",34359738368L}, {"1c68a91c415ef499.nvph",65536} };
        Func<string,long> size = n => sizes.ContainsKey(n) ? sizes[n] : 0;
        need(DriverCache.Due(known,size,DriverCache.Cap(16L << 30,false),false).SequenceEqual(new[]{ "0002a91c415ef499.nvph" }),"over the cap: the big one only");
        need(DriverCache.Due(known,size,DriverCache.Cap(16L << 30,false),true).Count == 2,"the cap changed: every one known");
        sizes["0002a91c415ef499.nvph"] = 1L << 30;
        need(DriverCache.Due(known,size,DriverCache.Cap(16L << 30,false),false).Count == 0,"under the cap: none");
        foreach (long g in new[]{ 4L, 6L, 8L }) {
            sizes["0002a91c415ef499.nvph"] = g << 30;
            need(DriverCache.Due(known,size,DriverCache.Cap(16L << 30,true),false).Count == 0,"tester's file of " + g + " GiB kept under the 8 GiB threshold");
        }
        sizes["0002a91c415ef499.nvph"] = (8L << 30) + 1;
        need(DriverCache.Due(known,size,DriverCache.Cap(16L << 30,true),false).SequenceEqual(new[]{ "0002a91c415ef499.nvph" }),"past 8 GiB: set aside");
        sizes["0002a91c415ef499.nvph"] = 1L << 30;
        need(DriverCache.Due(known,size,DriverCache.Cap(64L << 30,true),true).Count == 2,"a new engine key: every one known");
        string folder = Path.Combine(root,"dxcache");
        Directory.CreateDirectory(folder);
        foreach (var n in new[]{ "0002a91c415ef499.nvph", "f4eb0000_ven_10de.dxcache-shm", "0002a91caaaaaaaa.nvph" }) File.WriteAllText(Path.Combine(folder,n),"x");
        Func<string,bool> there = n => File.Exists(Path.Combine(folder,n));
        need(DriverCache.SetAside(folder,"0002a91c415ef499.nvph",null) == "0002a91c415ef499.nvph.old" && !there("0002a91c415ef499.nvph") && there("0002a91c415ef499.nvph.old"),"set aside as .old");
        File.WriteAllText(Path.Combine(folder,"0002a91c415ef499.nvph"),"y");
        need(DriverCache.SetAside(folder,"0002a91c415ef499.nvph",null) == "0002a91c415ef499.nvph.old2" && there("0002a91c415ef499.nvph.old") && there("0002a91c415ef499.nvph.old2"),
            "a second time: .old2, the first kept");
        need(DriverCache.SetAside(folder,"f4eb0000_ven_10de.dxcache-shm",null) == null && there("f4eb0000_ven_10de.dxcache-shm"),"never the shared memory");
        need(DriverCache.SetAside(folder,"../0002a91caaaaaaaa.nvph",null) == null && DriverCache.SetAside(folder,"0002a91cffffffff.nvph",null) == null,"no other name, no missing file");
        need(there("0002a91caaaaaaaa.nvph") && Directory.GetFiles(folder).Length == 4,"nothing else touched, nothing deleted");
        string aged = Path.Combine(root,"dxcache-aged"); Directory.CreateDirectory(aged);
        foreach (var n in new[]{ "0002a91c415ef499.nvph.old", "0002a91c415ef499.nvph.old2", "0002a91c415ef499.nvph.old3", "0002a91c415ef499.nvph.old42",
                                 "0002a91c415ef499.nvph", "f4eb0000_ven_10de.dxcache-shm", "other.nvph.old", "0002a91c415ef499.nvph.old1",
                                 "0002a91c415ef499.nvph.old100", "0002a91c415ef499.nvph.old.bak" })
            File.WriteAllText(Path.Combine(aged,n),"12345");
        var asideAt = new Dictionary<string,string> { {"0002a91c415ef499.nvph.old2","2026-12-09T18:00:00Z"}, {"0002a91c415ef499.nvph.old3","2026-12-01T12:00:00Z"} };
        int deleted;
        long freed = DriverCache.Purge(aged,asideAt,null,out deleted);
        Func<string,bool> left = n => File.Exists(Path.Combine(aged,n));
        need(deleted == 4 && freed == 20 && new[]{ "0002a91c415ef499.nvph.old", "0002a91c415ef499.nvph.old2", "0002a91c415ef499.nvph.old3", "0002a91c415ef499.nvph.old42" }.All(n => !left(n)),
            "every file set aside deleted, set aside a minute or a week ago (" + deleted + ", " + freed + " bytes)");
        need(new[]{ "0002a91c415ef499.nvph", "f4eb0000_ven_10de.dxcache-shm", "other.nvph.old", "0002a91c415ef499.nvph.old1", "0002a91c415ef499.nvph.old100",
                    "0002a91c415ef499.nvph.old.bak" }.All(left),"nothing else of the folder");
        need(asideAt.Count == 0,"the notes of the deleted files removed");
        need(DriverCache.Purge(Path.Combine(root,"no-such"),null,null,out deleted) == 0 && deleted == 0,"no folder: nothing");
        foreach (string code in Locale.Codes) need(new Locale(code).T("lowDiskDriverOld","8 GiB").Contains("8 GiB"),"the free space notice's line in " + code);
        File.WriteAllText(Path.Combine(folder,"0002a91c415ef499.nvph"),"zz");
        var census = DriverCache.Census(folder);
        need(census.Files == 2 && census.Bytes == 3 && census.Largest == 2 && census.Old == 2 && census.OldBytes == 2,
            "the census: " + census.Files + " in use, " + census.Bytes + " bytes, " + census.Old + " set aside");
        need(DriverCache.Census(Path.Combine(root,"no-such")).Files == 0,"no folder: zeros");
        var drs = new FakeDrs();
        var shown = NvProfile.Show(drs,null);
        need(shown.GlobalRead && !shown.Global.HasValue && NvReport.GlobalOf(shown.Text()) == "none","no global value: none");
        drs.Global[0x00AC8497] = 0x2800;
        shown = NvProfile.Show(drs,null);
        need(NvReport.GlobalOf(shown.Text()) == "0x00002800" && drs.Saves == 0 && NvReport.GlobalOf("driver: x\nprofile: none\n") == null,"the global value read, nothing saved");
        string engineText;
        using (var r = new StreamReader(System.Reflection.Assembly.GetExecutingAssembly().GetManifestResourceStream("case-1208-driver-cache-views.json"))) engineText = r.ReadToEnd();
        var engineCaps = new Dictionary<string,object> { {"driver_cache_views",Files.Json.Deserialize<Dictionary<string,object>>(engineText)} };
        var fromEngine = DriverCache.Listed(engineCaps);
        need(fromEngine.Count == 1 && fromEngine[0].Key == "0002a91c415ef499.nvph" && fromEngine[0].Value == 34359738368L,
            "the engine's text: " + String.Join(", ",fromEngine.Select(f => f.Key + " " + f.Value)));
        string real = Path.Combine(root,"kvdxcheck24","capabilities.json"); Directory.CreateDirectory(Path.GetDirectoryName(real));
        using (var r = new StreamReader(System.Reflection.Assembly.GetExecutingAssembly().GetManifestResourceStream("case-1208-kvdxcheck24-capabilities.json")))
            File.WriteAllText(real,r.ReadToEnd());
        var realCaps = FrameGen.Read(real);
        need(realCaps != null,"the bench's file read as a capabilities file");
        var benchListed = DriverCache.Listed(realCaps);
        need(benchListed.Count == 2 && benchListed.Any(f => f.Key == "0002a91c415ef499.nvph" && f.Value == 17179869184L)
            && benchListed.Any(f => f.Key == "1c68a91c415ef499.nvph" && f.Value == 65536L),
            "the bench's file: " + String.Join(", ",benchListed.Select(f => f.Key + " " + f.Value)));
        var benchNames = DriverCache.Known(null,benchListed.Select(f => f.Key));
        Func<string,long> benchSize = n => benchListed.First(f => f.Key == n).Value;
        foreach (long ram in new[]{16L << 30}) {
            var due = DriverCache.Due(benchNames,benchSize,DriverCache.Cap(ram),false);
            need(due.Count == 1 && due[0] == "0002a91c415ef499.nvph","the bench's file over the cap with " + (ram >> 30) + " GB: " + String.Join(", ",due));
        }
        need(DriverCache.Due(benchNames,benchSize,DriverCache.Cap(32L << 30),false).Count == 0 && DriverCache.Due(benchNames,benchSize,DriverCache.Cap(64L << 30),false).Count == 0,
            "the bench's 16 GiB file kept at the 16 and 32 GiB thresholds");
        Console.WriteLine("driverCache: thresholds 8, 16, 32 GiB by memory (test.25's 4 and 10 GB with COROQ_LAUNCHER_DXCAP=0); the engine's .nvph files only; over the threshold or a new engine key set aside as .old, .old2, never deleted; the census and the driver's global cap for the reports; the bench's capabilities.json (kvdxcheck24b): 0002a91c415ef499.nvph");
    }
    static void DriverCacheLateChecks(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("driverCacheLate: " + what); };
        const string big = "0002a91c415ef499.nvph", small = "1c68a91c415ef499.nvph", shm = "f4eb0000_ven_10de.dxcache-shm";
        long small16 = DriverCache.Cap(16L << 30,true), large32 = DriverCache.Cap(32L << 30,true);
        need(small16 == DriverCache.SmallPcGiB << 30 && DriverCache.SmallPcGiB == 8 && DriverCache.Cap(null,true) == small16,"the threshold of a PC of 16 GB or less: 8 GiB");
        Func<string,long,string,object> file = (name,bytes,kind) => new Dictionary<string,object> { {"name",name}, {"bytes",bytes}, {"mapped_mb",bytes >> 20}, {"kind",kind} };
        Func<object[],object[],string> engine = (views,files) => Files.Json.Serialize(new Dictionary<string,object> {
            {"driver_cache_views",new Dictionary<string,object> { {"dir",DriverCache.DirWord}, {"at_utc","2026-12-09T17:01:15Z"}, {"checked",views}, {"files",files} }},
            {"updated_at","2026-12-09T17:01:15Z"} });
        Func<string,double,object[],object> view = (word,at,list) => new Dictionary<string,object> { {"when",word}, {"at_s",at}, {"at_utc","2026-12-09T17:00:00Z"}, {"files",list} };
        var start = new object[]{ file(small,65536,"nvph"), file(shm,1 << 20,"shm") };
        var sizes = new Dictionary<string,long> { {big,16L << 30}, {small,65536} };
        Func<string,long> size = x => sizes.ContainsKey(x) ? sizes[x] : 0;
        foreach (string pass in new[]{ "recheck", "gap" }) {
            string folder = Path.Combine(root,"dxcache-" + pass), game = Path.Combine(root,"late-" + pass,"game"), launcher = Path.Combine(root,"late-" + pass,"launcher");
            foreach (var d in new[]{ folder, game, launcher }) Directory.CreateDirectory(d);
            var words = new[]{ Path.Combine(game,"capabilities.json"), Path.Combine(launcher,"capabilities.json") };
            File.WriteAllText(words[1],"{ not json");
            File.WriteAllText(words[0],engine(new[]{ view("start",0.4,start), view("later",60.2,start) },start));
            var known = DriverCache.Learn(null,words,size,small16);
            need(known.SequenceEqual(new[]{ small }) && DriverCache.Due(known,size,small16,false).Count == 0,pass + ": the first word, nothing due (" + String.Join(", ",known) + ")");
            var late = new object[]{ file(big,0,"nvph"), file(small,65536,"nvph"), file(shm,1 << 20,"shm"), file("../" + big,1,"nvph"), file(big,1,"other") };
            File.WriteAllText(words[0],engine(new[]{ view("start",0.4,start), view("later",60.2,start), view(pass,75.3,late) },late));
            known = DriverCache.Learn(known,words,size,small16);
            need(known.SequenceEqual(new[]{ big, small }),pass + ": the file rewritten during the session read at the end (" + String.Join(", ",known) + ")");
            need(DriverCache.Due(known,size,small16,false).SequenceEqual(new[]{ big }),pass + ": due on a PC of 16 GB or less");
            need(DriverCache.Due(known,size,large32,false).Count == 0,pass + ": its 16 GiB kept on 32 GB");
            foreach (var put in new[]{ big, small, shm, "other.nvph" }) File.WriteAllText(Path.Combine(folder,put),"x");
            foreach (var due in DriverCache.Due(known,size,small16,false)) {
                long bytes; string aside;
                need(DriverCache.Free(folder,due,null,out bytes,out aside) == DriverCache.Freeing.Deleted && due == big && bytes == 1 && aside == null,pass + ": deleted");
            }
            Func<string,bool> there = y => File.Exists(Path.Combine(folder,y));
            need(!there(big) && !there(big + ".old") && there(small) && there(shm) && there("other.nvph") && Directory.GetFiles(folder).Length == 3,
                pass + ": deleted, nothing else touched");
        }
        var before = new List<string>{ big, small };
        var fresh = Enumerable.Range(0,20).Select(i => (0x100000000000L + i).ToString("x16") + ".nvph").ToList();
        need(!DriverCache.Known(before,fresh).Contains(big),"without its size, 16 newer names drop it (the case held now)");
        var held = DriverCache.Known(before,fresh,size,small16);
        need(held.Count == DriverCache.KnownMost && held.Contains(big) && held.Take(15).SequenceEqual(fresh.Take(15)) && !held.Contains(small),
            "over the threshold: kept with the 15 newest (" + held.Count + ")");
        var at32 = DriverCache.Known(before,fresh,size,large32);
        need(at32.Count == DriverCache.KnownMost && !at32.Contains(big),"under 32 GB's threshold: the newest 16 only");
        sizes[big] = 0;
        need(!DriverCache.Known(before,fresh,size,small16).Contains(big),"set aside: no longer held");
        Console.WriteLine("driverCacheLate: a .nvph seen only in a recheck or gap view read at the game's end, set aside as .old at 8 GiB on 16 GB, kept on 32 GB, held among the 16 names while over the threshold, nothing deleted");
    }
    static void JournalHeadChecks() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("journalHead: " + what); };
        var s = new JournalSession();
        int total = JournalSession.Limit + 7000;
        for (int i = 0; i < total; i++) {
            s.Push("2026-12-08T07:00:00.000Z  INFO coroq::test: line " + i);
            if (i % 1000 == 999) s.Take();
        }
        s.Take();
        need(s.Lines.Count == JournalSession.Limit && s.LeftOut == 7000,"kept " + s.Lines.Count + ", left out " + s.LeftOut);
        need(s.Lines[0].Text.EndsWith("line 0") && s.Lines[JournalSession.Head - 1].Text.EndsWith("line " + (JournalSession.Head - 1)),"the start kept");
        need(s.Lines[JournalSession.Head].Text.EndsWith("line " + (JournalSession.Head + 7000)) && s.Lines[s.Lines.Count - 1].Text.EndsWith("line " + (total - 1)),
            "the last ones kept: " + s.Lines[JournalSession.Head].Text);
        var saved = s.Saved();
        need(saved.Count == JournalSession.Limit + 1 && saved[JournalSession.Head].Contains("7,000 lines left out here"),"the saved journal says where and how many: " + saved[JournalSession.Head]);
        var brief = new JournalSession();
        brief.Push("2026-12-08T07:00:00.000Z  INFO coroq::test: one line"); brief.Take();
        need(brief.LeftOut == 0 && brief.Saved().Count == 1 && !brief.Saved()[0].Contains("left out"),"a short session: nothing said");
        Console.WriteLine("journalHead: the start kept, the lines past the limit left out after it and counted, said in the saved journal");
    }
    static void PrepFewFailed(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("prepFewFailed: " + what); };
        Func<Func<WarmupProgress>,string> problem = run => { try { run(); return null; } catch (Problem e) { return e.Message; } };
        var seen = Precompile.Parse("precompile 89441 89441 463");
        need(seen != null && seen.Done == 89441 && seen.Total == 89441 && seen.Failed == 463 && Precompile.WaitingOnly(
            "precompile: summary: 89441 jobs, 88978 made, 463 failed (no receipt, blob not written or not stored: 463)") == null,"the engine's lines");
        WarmupProgress done = null;
        need(problem(() => done = Precompile.Outcome(1,null,seen)) == null && done != null,"exit code 1, 463 of 89441: no failure");
        var g = new GameEntry { shaders = "needed", prepared = 42870 };
        need(Precompile.Whole(done),"463 of 89441: whole");
        Precompile.Record(g,done);
        need(g.shaders == "ready" && g.prepared == 88978 && g.prepFailed == 463 && g.PartlyPrepared && g.pipelines == 89441 && g.waiting == 463,
            "ready: " + g.shaders + ", " + g.prepared + ", failed " + g.prepFailed + ", waiting " + g.waiting);
        need(!Shell.PrepHoldsBench(g),"the benchmark goes");
        need(Precompile.AlreadyPrepared(g,463) && !Precompile.AlreadyPrepared(g,464),"the next check finding only those 463: prepared");
        need(problem(() => Precompile.Outcome(1,null,new WarmupProgress { Done = 89441, Total = 89441, Failed = 900 })) == "warmupFailed","900 of 89441 (over 1 %): failed");
        need(problem(() => Precompile.Outcome(1,null,new WarmupProgress { Done = 300, Total = 89441, Failed = 4, Skipped = true })) == null,"paused, then stopped: a pause, not a failure (8549814)");
        need(problem(() => Precompile.Outcome(3,null,new WarmupProgress { Done = 89441, Total = 89441, Failed = 463 })) == "warmupFailed","another exit code: failed");
        need(problem(() => Precompile.Outcome(2,"no D3D12",new WarmupProgress())) == "warmupUnsupported","refused before starting");
        var waiting = Precompile.Outcome(1,null,new WarmupProgress { Done = 5000, Total = 5000, Failed = 12, Waiting = 12 });
        need(waiting.Failed == 12 && Precompile.Whole(waiting),"the waiting ones: whole, as before");
        var clean = Precompile.Outcome(0,null,new WarmupProgress { Done = 5000, Total = 5000 });
        need(Precompile.Whole(clean) && !Precompile.FewFailed(clean),"exit 0: whole");
        var stopped = new GameEntry { shaders = "needed" };
        Precompile.Record(stopped,new WarmupProgress { Done = 1000, Total = 89441, Skipped = true });
        need(stopped.shaders == "needed" && Shell.PrepHoldsBench(stopped),"paused: still to prepare, the benchmark waits");
        string cache = Path.Combine(root,"cache-clear");
        Action<string> file = rel => { string f = Path.Combine(cache,rel); Directory.CreateDirectory(Path.GetDirectoryName(f)); File.WriteAllText(f,"x"); };
        Action fill = () => { foreach (var rel in new[]{ @"shared\shaders\t.bin", @"shared\blobs\b.bin", @"shared\created-shaders.bin", @"series-x\pipelines\series-x\warm-keys.txt",
            @"series-x\pipelines\series-x\precompile-complete.txt", @"series-s\pipelines\series-s\warm-keys.txt", @"shaders\old.bin", "other.txt" }) file(rel); };
        Func<string,bool> there = rel => Directory.Exists(Path.Combine(cache,rel)) || File.Exists(Path.Combine(cache,rel));
        fill();
        Files.ClearCache(cache);
        need(!there("shared") && !there("series-x") && !there("series-s") && !there("shaders") && there("other.txt"),"clear: everything the engine keeps, the shared store too");
        fill();
        Files.ClearConsoleCache(cache,"series-x");
        need(!there("series-x") && there("series-s") && there(@"shared\created-shaders.bin"),"Series X cleared: Series S keeps the shared store");
        Files.ClearConsoleCache(cache,"series-s");
        need(!there("series-s") && !there("shared") && !there("shaders") && there("other.txt"),"Series S cleared too: the shared store goes");
        Func<string,string> resource = name => {
            using (var r = new StreamReader(System.Reflection.Assembly.GetExecutingAssembly().GetManifestResourceStream(name))) return r.ReadToEnd();
        };
        var progress = Files.Json.Deserialize<Dictionary<string,object>>(resource("case-1208-precompile-progress.json"));
        string caseLog = resource("case-1208-engine-precompile.txt");
        var report = new PrecompileReport();
        foreach (var line in caseLog.Split('\n')) report.Add(line.TrimEnd('\r'));
        var enzo = Precompile.Parse("precompile " + progress["done"] + " " + progress["total"] + " " + progress["failed"]);
        report.Into(enzo);
        need(enzo != null && enzo.Total == 941 && enzo.Failed == 926 && enzo.Listed == 88856 && enzo.SummaryFailed == 941 && enzo.Counted == 0,
            "the case's numbers: " + (enzo == null ? "none" : enzo.Total + ", " + enzo.Failed + ", listed " + enzo.Listed + ", summary " + enzo.SummaryFailed + ", counted " + enzo.Counted));
        WarmupProgress enzoDone = null;
        need(problem(() => enzoDone = Precompile.Outcome(1,null,enzo)) == null && Precompile.Whole(enzoDone),"926 made with no blob, 15 waiting: not a failure");
        var eg = new GameEntry { shaders = "needed" };
        Precompile.Record(eg,enzoDone);
        need(eg.shaders == "ready" && !Shell.PrepHoldsBench(eg),"enzo_frnt's case: ready, the benchmark goes");
        need(eg.waiting == 941 && Precompile.AlreadyPrepared(eg,926) && !Precompile.AlreadyPrepared(eg,927),"the next check of the same 926 asks nothing: it leaves out the 15 that wait");
        var mixedReport = new PrecompileReport();
        foreach (var line in caseLog.Split('\n')) mixedReport.Add(line.TrimEnd('\r'));
        mixedReport.Add("2026-12-08T07:45:03.600000Z  WARN coroq::precompile: precompile: not made (second try): no receipt, blob not written or not stored: the disk is full key=00000000000000000000000000000000 quad=false");
        var mixed = Precompile.Parse("precompile 941 941 926");
        mixedReport.Into(mixed);
        need(mixed.Counted == 926 && problem(() => Precompile.Outcome(1,null,mixed)) == "warmupFailed","another cause among them: 926 of 88,856 count, a failure");
        var fewOfList = Precompile.Parse("precompile 941 941 20");
        fewOfList.Listed = 88856; fewOfList.SummaryFailed = 20; fewOfList.Counted = 20;
        need(problem(() => Precompile.Outcome(1,null,fewOfList)) == null,"20 real failures of a list of 88,856 (a pass of 941): prepared");
        Console.WriteLine("prepFewFailed: exit code 1 with 463 of 89441 not cached, and enzo_frnt's 926 made with no blob of a pass of 941 (list 88,856), are prepared and the benchmark goes; other failures over 1 % of the list or a paused run stay failures; clearing removes the shared store");
    }
    static void RtxSeries() {
        GpuFamilyChecks.Run();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("rtx series: " + what); };
        const long G = 1L << 30;
        Func<string,int?,long,Gpu> card = (name,device,vram) => new Gpu { name = name, vendor = 0x10de, device = device, vram = vram * G, fl12 = true,
            uma = false, sm66 = true, mesh = true, bindless = true, root11 = true, upload_heap = true, dxr = 11, probed = true };
        Func<Gpu,Hardware> pc = g => new Hardware { gpus = new[]{ g }, physical = 8, logical = 16, ram = 32 * G, available_ram = 24 * G };
        Func<Tuning,string> said = t => t == null ? "none" : String.Join("|",new object[]{ t.Tier, t.Console, t.StreamBudget, t.CardBudget, t.Upscaler, t.DlssMode,
            t.FrameGenerationOffered, t.FrameGeneration, t.TextureDetail, t.RayTracing, t.Reflex, t.FrameRate, t.NoRebar });
        Func<FrameGen,string> offers = f => String.Join("|",FrameGen.Generators.Select(n => n + ":" + f.Available[n] + ":" + String.Join(",",f.Accepts[n].OrderBy(c => c).ToArray()))
            + "|" + String.Join(",",f.AfterGame.OrderBy(c => c).ToArray()));
        var quadro = card("Quadro RTX 4000",null,8); var quadroId = card("Quadro RTX 4000",0x1EB1,8); var rtx2070 = card("NVIDIA GeForce RTX 2070",null,8);
        need(quadro.RtxSeries == 20 && quadroId.RtxSeries == 20 && rtx2070.RtxSeries == 20,"a Quadro RTX 4000 is an RTX 20: " + quadro.RtxSeries);
        foreach (bool fsr in new[]{ true, false }) {
            foreach (var q in new[]{ quadro, quadroId }) {
                need(said(Tuning.For(pc(q),fsr)) == said(Tuning.For(pc(rtx2070),fsr)),"Quadro RTX 4000 tuned as an RTX 2070 (fsr " + fsr + "): "
                    + said(Tuning.For(pc(q),fsr)) + " / " + said(Tuning.For(pc(rtx2070),fsr)));
                need(offers(FrameGen.For(q,fsr,"low")) == offers(FrameGen.For(rtx2070,fsr,"low")),"Quadro RTX 4000 offered what an RTX 2070 is");
            }
            var f = FrameGen.For(quadro,fsr,"low");
            need(!f.Available["dlss"] && f.Accepts["dlss"].Count == 0 && f.AfterGame.Count == 0,"no DLSS frame generation before Ada");
            need(f.Available["fsr"] == fsr && f.Accepts["fsr"].Contains("2x") == fsr && Tuning.For(pc(quadro),fsr).FrameGenerationOffered == fsr,"FSR frame generation offered with the package's FSR");
        }
        var ada = card("NVIDIA RTX 2000 Ada Generation",null,16);
        need(ada.RtxSeries == 40 && FrameGen.For(ada,true,"low").Accepts["dlss"].SetEquals(new[]{ "2x" }),"RTX 2000 Ada: DLSS 2x as an RTX 40");
        need(card("NVIDIA RTX 4000 Ada Generation",null,20).RtxSeries == 40 && card("NVIDIA RTX 5000 Ada Generation",null,32).RtxSeries == 40,"RTX 4000/5000 Ada: RTX 40");
        var blackwell = card("NVIDIA RTX PRO 6000 Blackwell",null,96);
        need(blackwell.RtxSeries == 50 && FrameGen.For(blackwell,true,"high").Accepts["dlss"].SetEquals(new[]{ "2x","3x","4x" }),"RTX PRO 6000 Blackwell: an RTX 50");
        var ampere = card("NVIDIA RTX A4000",null,16);
        need(ampere.RtxSeries == 30 && !FrameGen.For(ampere,true,"medium").Available["dlss"],"RTX A4000: an RTX 30, FSR only before a game");
        need(card("NVIDIA GeForce RTX 4070",null,12).RtxSeries == 40 && card("NVIDIA GeForce RTX 2060",null,6).RtxSeries == 20,"GeForce names unchanged");
        var unknown = card("NVIDIA RTX PRO 4000",null,8);
        need(unknown.RtxSeries == 20 && said(Tuning.For(pc(unknown),true)) == said(Tuning.For(pc(rtx2070),true)) && Tuning.For(pc(unknown),true).FrameGenerationOffered,
            "an unknown RTX card as an RTX 20");
        var engine = new FrameGen { RtxSeries = 50, VideoMemoryGiB = 8 };
        unknown.EngineSeries = Shell.EngineSeriesFor(unknown,engine);
        need(unknown.RtxSeries == 50,"the engine's rtx50 for an RTX PRO that names no generation");
        need(Shell.EngineSeriesFor(card("NVIDIA RTX PRO 4000",null,24),engine) == 0,"another card's tier (24 GB, the engine's 8) ignored");
        need(Shell.EngineSeriesFor(new Gpu { name = "AMD Radeon RX 7800 XT", vendor = 0x1002, vram = 16 * G },new FrameGen { RtxSeries = 40, VideoMemoryGiB = 16 }) == 0,"not on an AMD card");
        need(Shell.EngineSeriesFor(quadro,null) == 0 && Shell.EngineSeriesFor(quadro,new FrameGen { RtxSeries = 0, VideoMemoryGiB = 8 }) == 0,"no tier, no word");
        need(new Gpu { name = "AMD Radeon RX 7800 XT", vendor = 0x1002 }.RtxSeries == 0 && new Gpu { name = "NVIDIA GeForce GTX 1660", vendor = 0x10de, device = 0x2184 }.RtxSeries == 0,
            "no series without RTX");
        var gtxDxr = card("NVIDIA GeForce GTX 1660 Ti",null,6);
        need(gtxDxr.DxrEmulated && gtxDxr.Dxr11 && !Tuning.For(pc(gtxDxr),true).RayTracing,"a GTX whose driver runs DXR: ray tracing off");
        need(!card("NVIDIA GeForce RTX 3060",null,12).DxrEmulated && Tuning.For(pc(card("NVIDIA GeForce RTX 3060",null,12)),true).RayTracing
            && !card("Quadro RTX 4000",null,8).DxrEmulated && !new Gpu { name = "AMD Radeon RX 6800", vendor = 0x1002, dxr = 11 }.DxrEmulated
            && !new Gpu { name = "NVIDIA GeForce GTX 1080 Ti", vendor = 0x10de, dxr = 0 }.DxrEmulated,
            "ray-tracing units on an RTX, a Quadro RTX and a Radeon; no DXR on a GTX is no emulated DXR");
        need(HardwareProbe.PciDevice(@"PCI\VEN_10DE&DEV_1EB1&SUBSYS_12A010DE&REV_A1\4&1234") == 0x1EB1 && HardwareProbe.PciDevice("") == null && HardwareProbe.PciDevice(null) == null,
            "PNPDeviceID's DEV_");
        foreach (long v in new long[]{ 4, 6, 8, 10, 12, 16, 24 })
            foreach (long r in new long[]{ 8, 12, 16, 32, 64 }) {
                var tuned = Tuning.For(new Hardware { gpus = new[]{ card("NVIDIA GeForce RTX 3060",null,v) }, physical = 6, logical = 12, ram = r * G, available_ram = r * G / 2 },false);
                var own = OutputShapes.ConsoleOutput(tuned == null ? null : tuned.Console);
                need(tuned != null && ScalingAdvice.Order.Contains(tuned.DlssMode)
                    && GraphicsSettings.RenderSizeAt(own[0],own[1],OutputShapes.ModePart(tuned.DlssMode,null))[1]
                        >= (v < 7 ? ScalingAdvice.LeastLinesSixGb : ScalingAdvice.LeastLines),
                    "DLSS Performance at most and 720 lines at least (540 under 7 GB), " + v + " GB of video memory and " + r + " GB: " + said(tuned));
            }
        foreach (var blind in new[]{ new Hardware(), new Hardware { gpus = new[]{ card("NVIDIA GeForce RTX 5060",null,0) }, physical = 6, logical = 12, ram = 16 * G },
                new Hardware { gpus = new[]{ card("NVIDIA GeForce RTX 5060",null,8) }, physical = 6, logical = 12 } })
            need(Tuning.For(blind,false) == null,"an unknown card or memory has no table");
        var unknownCard = GraphicsSettings.Defaults(); unknownCard.DlssMode = "quality"; unknownCard.Recommend(null);
        var unknownCardSlow = GraphicsSettings.Defaults(); unknownCardSlow.DlssMode = "performance"; unknownCardSlow.Recommend(null);
        need(GraphicsSettings.Defaults().DlssMode == "quality" && unknownCardSlow.DlssMode == "quality" && unknownCard.Recommended(),
            "DLSS Quality for an unknown card: " + GraphicsSettings.Defaults().DlssMode + ", " + unknownCardSlow.DlssMode);
    }
    static void HardwareProfiles(string home,Preferences prefs) {
        var locale = new Locale("en");
        var machine = Hardware.Sample();
        var gpu = machine.Preferred;
        var today = new DateTime(2026,11,28);
        long? free = 200L << 30;
        const string enginePath = @"C:\Program Files\Coroq\native\coroq-engine.exe";
        Func<List<HardwareCheck>> checks = () => Requirements.Checks(machine,locale,today,free,@"C:\cache",n => n.ToString(),enginePath);
        Func<string,CheckState> state = key => checks().Single(c => c.Key == key).State;
        Func<string,string> advice = key => checks().Single(c => c.Key == key).Advice;
        Check(gpu.VendorName == "NVIDIA" && Requirements.Verdict(checks()) == CheckState.Ok);
        Check(checks().Select(c => c.Key).SequenceEqual(new[]{"gpu","driver","vram","rebar","dxr","windows","ram","cpu","disk"}));
        Check(Requirements.DriverVersion(gpu) == "621.14" && checks().Single(c => c.Key == "driver").Value.StartsWith("621.14"));
        Check(Requirements.Tier(machine) == "high");

        gpu.name = "GeForce RTX 3060"; gpu.vram = 12L << 30;
        machine.physical = 8; machine.logical = 16; machine.ram = (16L << 30) - (128L << 20);
        Check(Requirements.Verdict(checks()) == CheckState.Ok && Requirements.Tier(machine) == "medium");
        gpu.vram = 0; Check(Requirements.Tier(machine) == null); gpu.vram = 12L << 30;
        machine.ram = (16L << 30) - (2355L << 20);
        Check(state("ram") == CheckState.Warn && advice("ram") == locale.T("lowRam") && Requirements.Tier(machine) == "low");
        machine.installed_ram = 16L << 30;
        Check(state("ram") == CheckState.Ok && advice("ram") == null && Requirements.Tier(machine) == "medium"
            && checks().Single(c => c.Key == "ram").Value == (16L << 30).ToString());
        machine.installed_ram = null; machine.ram = (16L << 30) - (128L << 20);
        var probed = new Hardware { physical = 1, logical = 1 }; HardwareProbe.Fill(probed);
        Check(probed.ram > 0 && (!probed.installed_ram.HasValue || probed.installed_ram >= probed.ram) && probed.Memory >= probed.ram);

        gpu.driver_date = "2025-12-01"; Check(state("driver") == CheckState.Ok);
        gpu.driver_date = "2025-10-01"; Check(state("driver") == CheckState.Warn && advice("driver").Contains("2025"));
        gpu.driver_date = null; Check(state("driver") == CheckState.Ok && checks().Single(c => c.Key == "driver").Value == "621.14");
        gpu.cpu_visible = 256L << 20; Check(state("rebar") == CheckState.Warn && advice("rebar") == locale.T("adviceRebar") && Tuning.For(machine,true).NoRebar);
        gpu.cpu_visible = 16L << 30; gpu.upload_heap = false; Check(state("rebar") == CheckState.Ok && !Tuning.For(machine,true).NoRebar);
        gpu.cpu_visible = null; Check(state("rebar") == CheckState.Unknown && advice("rebar") == locale.T("adviceRebarUnknown") && !Tuning.For(machine,true).NoRebar);
        machine.Build = "22631"; Check(advice("rebar") == locale.T("adviceRebarWindows") && state("rebar") == CheckState.Unknown && state("windows") == CheckState.Ok);
        foreach (string build in new[]{"19044","19045","22000","22620"}) { machine.Build = build; Check(state("windows") == CheckState.Ok && advice("windows") == null); }
        machine.Build = "18363"; Check(state("windows") == CheckState.Fail && Requirements.Verdict(checks()) == CheckState.Fail);
        machine.Build = "26100"; gpu.upload_heap = null; Check(state("rebar") == CheckState.Unknown);
        gpu.upload_heap = true; gpu.vram = 6L << 30; Check(state("vram") == CheckState.Warn && Requirements.Tier(machine) == "low");
        gpu.vram = 12L << 30; machine.physical = 4; Check(state("cpu") == CheckState.Warn);
        machine.physical = 8; free = 5L << 30; Check(state("disk") == CheckState.Warn);
        free = 1L << 30; Check(state("disk") == CheckState.Fail); free = null; Check(state("disk") == CheckState.Unknown);
        free = 200L << 30; Check(Requirements.Verdict(checks()) == CheckState.Ok);
        gpu.driver = "31.0.101.5590"; gpu.vendor = 0x8086; Check(Requirements.DriverVersion(gpu) == "31.0.101.5590");
        gpu.vendor = 0x10de; gpu.driver = "32.0.16.2114";

        gpu.name = "Radeon RX 7900 XTX"; gpu.vendor = 0x1002; gpu.vram = 24L << 30;
        gpu.wave_min = 32; gpu.wave_max = 64; machine.ram = 32L << 30;
        Check(gpu.VendorName == "AMD");

        gpu.name = "Arc A770"; gpu.vendor = 0x8086; gpu.vram = 16L << 30;
        gpu.wave_min = 8; gpu.wave_max = 32;
        Check(gpu.VendorName == "Intel");
        var child = new System.Diagnostics.ProcessStartInfo();
        child.EnvironmentVariables.Clear();
        child.EnvironmentVariables["COROQ_CARD_BUFFERS_MB"] = "700";
        Product.Configure(child,new Installation { Root = home },prefs,locale,false,machine);
        Check(child.EnvironmentVariables["COROQ_CARD_BUFFERS_MB"] == "700");
        Check(!child.EnvironmentVariables.ContainsKey("COROQ_WIDE_THREADS") && !child.EnvironmentVariables.ContainsKey("COROQ_WAVE64_PAIRED"));
        machine.Cpu = "Sample CPU"; machine.Build = "26100"; machine.Save(home);
        var cached = Hardware.Cached(home);
        Check(cached.Cpu == "Sample CPU" && cached.Build == "26100" && cached.Preferred.name == gpu.name && cached.gpus.Length == machine.gpus.Length);
        File.WriteAllText(Path.Combine(home,"hardware.json"),"{ damaged"); Check(Hardware.Cached(home) == null);
        var integrated = new Gpu { name = "Integrated GPU", fl12 = true, uma = true,
            sm66 = true, mesh = true, bindless = true, root11 = false };
        machine.gpus = new[]{integrated}; machine.ram = 8L << 30;
        Check(state("gpu") == CheckState.Fail && advice("gpu").StartsWith(locale.T("missingHardware","Root Signature 1.1")));
        Check(advice("ram") == locale.T("lowRam") && state("vram") == CheckState.Warn && !checks().Any(c => c.Key == "rebar"));
        Check(Requirements.Tier(machine) == null);
        machine.gpus = new[]{integrated,gpu};
        Check(state("gpu") == CheckState.Warn && advice("gpu") == locale.T("gpuFallback"));
        var laptop = Hardware.Sample();
        laptop.gpus[0].device = 0x2420;
        laptop.gpus = new[]{integrated,laptop.gpus[0]};
        Check(GpuPreference.Dedicated(laptop) == "10de:2420");
        integrated.root11 = true;
        laptop.gpus[1].bindless = false;
        Check(laptop.Preferred == integrated && GpuPreference.Dedicated(laptop) == null);
        laptop.gpus[1].bindless = true;
        integrated.root11 = false;
        laptop.gpus[1].fl12 = false;
        Check(GpuPreference.Dedicated(laptop) == null && laptop.Preferred == integrated);
        gpu.device = 0x1234;
        Product.Configure(child,new Installation { Root = home },prefs,locale,false,machine);
        Check(child.EnvironmentVariables[GpuPreference.PreferredPci] == "8086:1234");
        child.EnvironmentVariables["COROQ_ADAPTER"] = "default";
        GpuPreference.Configure(child,machine);
        Check(!child.EnvironmentVariables.ContainsKey(GpuPreference.PreferredPci));
        child.EnvironmentVariables.Remove("COROQ_ADAPTER");
        child.EnvironmentVariables["COROQ_DEDICATED_GPU"] = "0";
        GpuPreference.Configure(child,machine);
        Check(!child.EnvironmentVariables.ContainsKey(GpuPreference.PreferredPci));
        child.EnvironmentVariables.Remove("COROQ_DEDICATED_GPU");
        Check(GpuPreference.Fallback("coroq-state adapter fallback") && !GpuPreference.Fallback("adapter fallback"));
        Check(machine.Preferred == gpu && machine.OneDiscrete && advice("gpu") == locale.T("gpuEngineUses",gpu.name) && state("gpu") == CheckState.Ok);
        Check(checks().Single(c => c.Key == "gpu").Copy == null && checks().Count(c => c.Copy != null) == 0);
        var second = new Gpu { name = "Second GPU", fl12 = true, uma = false, sm66 = true, mesh = true, bindless = true, root11 = true, vendor = gpu.vendor, vram = gpu.vram };
        machine.gpus = new[]{gpu,second};
        Check(GpuPreference.Dedicated(machine) == null);
        Check(!machine.OneDiscrete && advice("gpu") == locale.T("gpuEnginePicks",gpu.name) && state("gpu") == CheckState.Ok);
        Check(checks().Single(c => c.Key == "gpu").Copy == enginePath && checks().Count(c => c.Copy != null) == 1);
        machine.gpus = new[]{integrated,gpu};
        var held = new Func<string,string,List<HardwareCheck>>((name,data) => Requirements.Checks(machine,locale,today,free,@"C:\cache",n => n.ToString(),enginePath,null,
            GpuPreference.Find(new[]{ new KeyValuePair<string,string>(name,data) },enginePath)));
        foreach (var data in new[]{ "GpuPreference=2;", "gpupreference=2;", "SpecificAdapter=4318.8467.0.0.0.0;", "GpuPreference=1;SpecificAdapter=1002.4098;" }) {
            var row = held(enginePath.ToUpperInvariant(),data).Single(c => c.Key == "gpu");
            Check(row.State == CheckState.Ok && row.Advice == null && row.Copy == null && row.Value == locale.T("gpuFeatures"));
        }
        foreach (var data in new[]{ "GpuPreference=0;", "GpuPreference=1;", "GpuPreference=n;", "AutoHDREnable=2097;" }) {
            var row = held(enginePath,data).Single(c => c.Key == "gpu");
            Check(row.State == CheckState.Ok && row.Advice == locale.T("gpuEngineUses",gpu.name) && row.Copy == null);
        }
        Check(held(@"C:\Other\game.exe","GpuPreference=2;").Single(c => c.Key == "gpu").Advice == locale.T("gpuEngineUses",gpu.name));
        Check(GpuPreference.Parse("GpuPreference=2;").Chosen && GpuPreference.Parse("GpuPreference=2").Level == 2 && GpuPreference.Parse("GpuPreference=n;") == null);
        Check(GpuPreference.Parse("SpecificAdapter=;") == null && GpuPreference.Parse("") == null && GpuPreference.Parse(null) == null);
        Check(GpuPreference.Parse(" gpupreference = 1 ; SPECIFICADAPTER = abc ;").Adapter == "abc" && !GpuPreference.Parse("GpuPreference=1;").Chosen);
        Check(GpuPreference.Normal("\"C:/Program Files/Coroq/native/Coroq-Engine.exe\" ") == enginePath.ToLowerInvariant());
        machine.gpus = new[]{gpu}; gpu.vram = 6L << 30;
        Check(checks().All(c => c.Copy == null));
        gpu.sm66 = null;
        Check(state("gpu") == CheckState.Unknown && advice("gpu") == locale.T("unverifiedHardware","Shader Model 6.6"));
        machine.gpus = new Gpu[0]; Check(state("gpu") == CheckState.Fail && checks().Count == 5);
        Check(Requirements.Checks(null,locale,today,free,"",n => "",null).Count == 0);
        machine.gpus = new[]{gpu};
    }
    static void Png(string path,int size) {
        var pixels = new byte[size * size * 4];
        for (int i = 0; i < pixels.Length; i++) pixels[i] = (byte)(i * 7);
        var image = System.Windows.Media.Imaging.BitmapSource.Create(size,size,96,96,System.Windows.Media.PixelFormats.Bgra32,null,pixels,size * 4);
        var png = new System.Windows.Media.Imaging.PngBitmapEncoder();
        png.Frames.Add(System.Windows.Media.Imaging.BitmapFrame.Create(image));
        using (var stream = File.Create(path)) png.Save(stream);
    }
    static void Library(string root,string home,Preferences p) {
        string install = Path.Combine(root,"Games","Sample Title","Content"), assets = Path.Combine(install,"Assets");
        Directory.CreateDirectory(Path.Combine(install,"bin")); Directory.CreateDirectory(assets);
        string exe = Path.Combine(install,"bin","sample.exe"); File.WriteAllBytes(exe,new byte[0]);
        string config = Path.Combine(install,"MicrosoftGame.Config");
        Func<string,string> manifest = name => "<Game><Identity Name='Studio.SampleTitle'/><ExecutableList><Executable Name='bin\\sample.exe'/></ExecutableList>" +
            "<ShellVisuals DefaultDisplayName='" + name + "' SplashScreenImage='Assets\\Splash.png' Square150x150Logo='..\\outside.png' StoreLogo='Assets/Store.png' BackgroundColor='#123456'/></Game>";
        File.WriteAllText(config,manifest("ms-resource:Title"));
        Png(Path.Combine(assets,"Splash.scale-100.png"),16); Png(Path.Combine(assets,"Splash.scale-200.png"),32);
        File.WriteAllText(Path.Combine(root,"Games","Sample Title","outside.png"),"");
        var package = GamePackage.Read(install);
        Check(package.Title == "Sample Title" && package.Splash == Path.Combine(assets,"Splash.scale-200.png"));
        Check(package.Square == null && package.Store == null && package.Backdrop == System.Windows.Media.Color.FromRgb(0x12,0x34,0x56));
        var art = Covers.For(package);
        Check(art.Wide != null && ((System.Windows.Media.Imaging.BitmapSource)art.Wide).PixelWidth == 32 && art.Logo == null);
        foreach (string unsafeName in new[]{"..\\x.png","C:\\x.png","\\\\host\\x.png","Assets\\CON.png","Assets\\Splash.exe",""})
            Check(GamePackage.Asset(install,unsafeName) == null);
        File.WriteAllText(Path.Combine(assets,"Broken.png"),"not an image");
        Check(Covers.Load(Path.Combine(assets,"Broken.png"),64) == null);
        File.WriteAllText(config,manifest("Readable  Name"));
        Check(GamePackage.Read(install).Title == "Readable Name");

        Coroq.Library.Adopt(p,exe); Coroq.Library.Adopt(p,exe);
        Check(p.library.Count == 1 && !Coroq.Library.Migrate(p) && Coroq.Library.LastFolder(p.library) == Path.GetDirectoryName(exe));
        var first = p.library[0];
        first.title = "Élan Vital"; first.lastPlayed = new DateTime(2026,11,1,0,0,0,DateTimeKind.Utc).Ticks; first.playSeconds = 60;
        var second = new GameEntry { path = Path.Combine(root,"other.exe"), title = "alpha", added = 5, playSeconds = 7200 };
        p.library.Add(second);
        var culture = System.Globalization.CultureInfo.GetCultureInfo("fr-FR");
        Check(Coroq.Library.View(p.library,"title","",culture)[0] == second && Coroq.Library.View(p.library,"recent","",culture)[0] == first);
        Check(Coroq.Library.View(p.library,"time","",culture)[0] == second);
        Check(Coroq.Library.View(p.library,"recent","elan",culture).Single() == first && Coroq.Library.View(p.library,"recent","vital ÉL",culture).Count == 1);
        Check(Coroq.Library.View(p.library,"recent","zzz",culture).Count == 0 && Coroq.Library.Recent(p.library) == first);

        first.console = "series-s"; first.preload = false;
        var effective = p.For(first);
        Check(!effective.preload && p.preload && effective.library.Count == 0 && p.library.Count == 2);
        var install2 = new Installation { Image = exe, Root = install };
        Check(Product.Arguments(install2,"series-s") == "play --console series-s -- \"" + exe + "\"");
        Check(Product.Arguments(install2,null) == "play --console series-x -- \"" + exe + "\"");
        p.sessionLog = false;
        var child = new System.Diagnostics.ProcessStartInfo { UseShellExecute = false };
        Product.Configure(child,install2,p,new Locale("en"),true);
        Check(child.EnvironmentVariables["COROQ_LAUNCHER_SESSION_LOG"] == "0");

        p.theme = "light"; p.Write(home);
        var loaded = Preferences.Load(home);
        Check(loaded.library.Count == 2 && loaded.library[0].console == "series-s" && loaded.library[0].title == "Élan Vital" && loaded.theme == "light" && !loaded.sessionLog);
        string file = Path.Combine(home,"settings");
        string saved = File.ReadAllText(file);
        loaded.library[0].prepared = 120; loaded.library[0].shaderBuild = "abc"; loaded.prepRate = 3.5; loaded.Write(home);
        Check(Preferences.Load(home).library[0].prepared == 120 && Preferences.Load(home).library[0].shaderBuild == "abc" && Preferences.Load(home).prepRate == 3.5);
        File.WriteAllText(file,saved.Replace("\"series-s\"","\"other\"")); Reject(() => Preferences.Load(home));
        File.WriteAllText(file,saved.Replace("\"light\"","\"neon\"")); Reject(() => Preferences.Load(home));
        File.WriteAllText(file,saved);
        Check(!Files.Json.Deserialize<Dictionary<string,object>>(new DiagnosticPrivacy(null,"user","host").Settings(loaded)).ContainsKey("library"));

        var tick = Precompile.Parse("precompile 3 10 1");
        Check(tick.Done == 3 && tick.Total == 10 && tick.Failed == 1 && Precompile.Parse("precompile 11 10 0") == null && Precompile.Parse("precompile 1 2") == null);
        const string summary = "precompile: summary: 96870 jobs, 96865 made, 5 failed (shader container missing from created-shaders.bin: 5; translation failed: 0; not made by the engine: 0; host refused the pipeline: 0; no receipt, blob not written or not stored: 0; not tried after the host device's removal: 0); 5 retried on one thread, 0 recovered; 24 threads, 411.8 s; failed";
        Check(Precompile.WaitingOnly(summary) == 5 && Precompile.WaitingOnly(summary.Replace("translation failed: 0","translation failed: 1")) == null
            && Precompile.WaitingOnly(summary.Replace("5 failed (shader container missing from created-shaders.bin: 5","6 failed (shader container missing from created-shaders.bin: 5")) == null);
        Check(Precompile.ParseCheck("precompile-check 17\r\n") == 17 && Precompile.ParseCheck("other") == null);
        string two = "precompile-check 5\r\nprecompile-manifest 250000 96870 1200\r\n";
        var mc = Precompile.ParseManifest(two);
        Check(Precompile.ParseCheck(two) == 5 && mc != null && mc.Total == 250000 && mc.Buildable == 96870 && mc.Waiting == 1200 && Precompile.ParseManifest("precompile-check 5") == null);
        Check(Precompile.Arguments("precompile --check","series-x","M.cqm") == "precompile --check --console series-x --manifest \"M.cqm\"");
        Check(Precompile.State(Precompile.ParseLog("precompile done=10 total=10 failed=0")) == "ready");
        Check(Precompile.State(new WarmupProgress { Done = 5, Total = 10 }) == "needed" && Precompile.State(new WarmupProgress { Done = 10, Total = 10, Skipped = true }) == "needed");
        var crash = new Shell.Crash { Code = 1, Detail = "The native engine stopped (exit code: 0xc0000005)." };
        Check(crash.Status == "0xC0000005" && new Shell.Crash { Code = 3, Detail = "boom" }.Status == "3");
        var clock = new WarmClock();
        Check(clock.Remaining(0,1000,0) == null && clock.Remaining(0,1000,5) == 200);
        clock.Add(0,0); clock.Add(5,100); Check(clock.Rate == null);
        clock.Add(20,200); Check(Math.Abs(clock.Rate.Value - 10) < 1e-9 && Math.Abs(clock.Remaining(200,1000,99).Value - 80) < 1e-9);
        clock.Add(120,1200); clock.Add(140,1240);
        Check(Math.Abs(clock.Rate.Value - 2) < 1e-9);
        string cacheDir = Path.Combine(root,"cache-recipes");
        Check(!Precompile.HasRecipes(cacheDir));
        Directory.CreateDirectory(Path.Combine(cacheDir,"pipelines","warm-v1")); File.WriteAllText(Path.Combine(cacheDir,"pipelines","warm-v1","order.txt"),"");
        Check(!Precompile.HasRecipes(cacheDir));
        string recipes = Path.Combine(cacheDir,"series-s","pipelines","warm-v1");
        Directory.CreateDirectory(recipes); File.WriteAllText(Path.Combine(recipes,"order.txt"),"");
        Check(!Precompile.HasRecipes(cacheDir) && !Precompile.HasRecipes(cacheDir,"series-s"));
        File.WriteAllBytes(Path.Combine(recipes,Engine.PipelinesFile),System.Text.Encoding.ASCII.GetBytes("VICPSOS1"));
        Check(!Precompile.HasRecipes(cacheDir) && !Precompile.HasRecipes(cacheDir,"series-s"));
        File.WriteAllBytes(Path.Combine(recipes,Engine.PipelinesFile),System.Text.Encoding.ASCII.GetBytes("VICPSOS1").Concat(new byte[]{4,0,0,0,1,2,3,4}).ToArray());
        Check(Precompile.HasRecipes(cacheDir) && Precompile.HasRecipes(cacheDir,"series-s") && !Precompile.HasRecipes(cacheDir,"series-x"));
        var log = new Precompile.EngineLog(Path.Combine(root,"engine.log"),"precompile");
        for (int n = 0; n < 500; n++) log.Add("line " + n);
        log.Save("exit code 3");
        var logLines = File.ReadAllLines(Path.Combine(root,"engine.log"));
        Check(logLines.Length == 402 && logLines[1] == "line 100" && logLines[401] == "exit code 3");
    }
    static void ModsFolder(string root,string home,Preferences p) {
        var local = Path.Combine(root,"local");
        Check(Mods.Folders(local).SequenceEqual(new[]{Path.Combine(local,"Indica","mods")}));
        var folders = new[]{Mods.Folders(local)[0],Path.Combine(local,"second","mods")};
        Check(Mods.Scan(folders).Count == 0);
        foreach (var name in new[]{"b.dll","A.DLL","notes.txt","c.dllx","semi;colon.dll"}) {
            Directory.CreateDirectory(folders[0]); File.WriteAllBytes(Path.Combine(folders[0],name),new byte[0]);
        }
        Directory.CreateDirectory(Path.Combine(folders[0],"folder.dll"));
        foreach (var name in new[]{"a.dll","C.dll"}) {
            Directory.CreateDirectory(folders[1]); File.WriteAllBytes(Path.Combine(folders[1],name),new byte[0]);
        }
        var found = Mods.Scan(folders);
        Check(found.Select(m => m.Name).SequenceEqual(new[]{"A.DLL","b.dll","C.dll"}));
        Check(found[0].Path == Path.Combine(folders[0],"A.DLL") && !found[0].Legacy && found[2].Legacy);
        foreach (var good in new[]{"a.dll","Loose Files.DLL","modé.dll"}) Check(Mods.ValidName(good));
        foreach (var bad in new[]{null,"",".dll","a.dl","a.exe"," a.dll","a.dll ","a;b.dll",@"..\a.dll","sub/a.dll","C:a.dll"}) Check(!Mods.ValidName(bad));
        Check(p.mods.Count == 0 && Mods.List(p.mods) == null);
        p.Write(home); var file = Path.Combine(home,"settings");
        var json = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(file));
        Check(json.ContainsKey("mods"));
        json.Remove("mods"); File.WriteAllText(file,Files.Json.Serialize(json)); Check(Preferences.Load(home).mods.Count == 0);
        json["mods"] = null; File.WriteAllText(file,Files.Json.Serialize(json)); Check(Preferences.Load(home).mods.Count == 0);
        json["mods"] = new object[]{"b.dll",@"..\evil.dll","B.DLL",null,"gone.dll","notes.txt","x;y.dll"};
        File.WriteAllText(file,Files.Json.Serialize(json));
        var loaded = Preferences.Load(home);
        Check(loaded.mods.SequenceEqual(new[]{"b.dll","gone.dll"}));
        var on = loaded.mods;
        Mods.Toggle(on,"A.DLL",true); Mods.Toggle(on,"a.dll",true); Check(on.SequenceEqual(new[]{"b.dll","gone.dll","A.DLL"}));
        Check(Mods.Move(on,n => true,"a.dll",1) && on.SequenceEqual(new[]{"b.dll","A.DLL","gone.dll"}));
        Check(!Mods.Move(on,n => true,"b.dll",-1) && !Mods.Move(on,n => true,"gone.dll",3) && !Mods.Move(on,n => true,"absent.dll",1) && on.SequenceEqual(new[]{"b.dll","A.DLL","gone.dll"}));
        var rows = Mods.Rows(on,found);
        Check(rows.Select(r => r.Name).SequenceEqual(new[]{"b.dll","A.DLL","gone.dll","C.dll"}));
        Check(rows[0].Order == 1 && rows[1].File == found[0] && rows[2].Order == 3 && rows[2].File == null && rows[3].Order == 0 && rows[3].File.Legacy);
        Mods.Toggle(on,"GONE.dll",false); Check(on.SequenceEqual(new[]{"b.dll","A.DLL"}));
        loaded.Write(home); Check(Preferences.Load(home).mods.SequenceEqual(new[]{"b.dll","A.DLL"}));
        Check(loaded.For(new GameEntry()).mods.SequenceEqual(new[]{"b.dll","A.DLL"}));
        var start = new System.Diagnostics.ProcessStartInfo { UseShellExecute = false };
        start.EnvironmentVariables[Mods.Variable] = "all";
        var game = new Installation { Image = Path.Combine(root,"bin","sample.exe"), Root = root };
        Product.Configure(start,game,loaded,new Locale("en"),true);
        Check(start.EnvironmentVariables[Mods.Variable] == "b.dll;A.DLL");
        loaded.mods.Clear(); Product.Configure(start,game,loaded,new Locale("en"),true);
        Check(!start.EnvironmentVariables.ContainsKey(Mods.Variable));
        string package = Path.Combine(root,"package"), docs = Path.Combine(package,"docs");
        Directory.CreateDirectory(docs);
        Check(Mods.Guide(package,"en") == null && Mods.Guide(package,"fr") == null && Mods.Guide(null,"en") == null);
        File.WriteAllText(Path.Combine(docs,"mods.md"),"# Coroq mods guide\n");
        Check(Mods.Guide(package,"en") == Path.Combine(docs,"mods.md") && Mods.Guide(package,"fr") == Path.Combine(docs,"mods.md")
            && Mods.Guide(package,"de") == Path.Combine(docs,"mods.md"));
        File.WriteAllText(Path.Combine(docs,"mods.fr.md"),"# Guide des mods de Coroq\n");
        Check(Mods.Guide(package,"fr") == Path.Combine(docs,"mods.fr.md") && Mods.Guide(package,"en") == Path.Combine(docs,"mods.md"));
        string before = Environment.CurrentDirectory;
        try {
            Environment.CurrentDirectory = package;
            Check(File.Exists(Path.Combine("docs","mods.md")) && File.Exists(Path.Combine("docs","mods.fr.md")));
            foreach (string lang in new[]{"en","fr"})
                Check(Mods.Guide(null,lang) == null && Mods.Guide("",lang) == null && Mods.Guide(".",lang) == null && Mods.Guide(@"\",lang) == null
                    && Mods.Guide(package.Substring(2),lang) == null);
            string own = Mods.Guide("en");
            Check(own == null || own.StartsWith(Product.Base,StringComparison.OrdinalIgnoreCase));
        } finally { Environment.CurrentDirectory = before; }
    }
    static void EngineHeap(string root,Preferences p) {
        var game = new Installation { Image = Path.Combine(root,"bin","sample.exe"), Root = root };
        Func<string,string> launched = inherited => {
            var start = new System.Diagnostics.ProcessStartInfo { UseShellExecute = false };
            if (inherited == null) start.EnvironmentVariables.Remove("COROQ_ALLOCATOR"); else start.EnvironmentVariables["COROQ_ALLOCATOR"] = inherited;
            Product.Configure(start,game,p,new Locale("en"),true);
            return start.EnvironmentVariables["COROQ_ALLOCATOR"];
        };
        Check(launched(null) == "auto");
        Check(launched("") == "auto");
        Check(launched("mimalloc") == "mimalloc" && launched("auto") == "auto" && launched("system") == "system");
        Console.WriteLine("engineHeap: the engine picks its own heap by default (mimalloc above 24 GiB of memory), a value set before the launcher kept");
    }
    static void BenchHook(string root,string home,Preferences p) {
        p.scriptHooks.Add(@"C:\Tools\other\scripthook.dll"); p.scriptHooks.Add(@"C:\Tools\trainer\trainer.dll"); p.mods.Add("loose.dll");
        var start = new System.Diagnostics.ProcessStartInfo { UseShellExecute = false };
        var game = new Installation { Image = Path.Combine(root,"bin","sample.exe"), Root = root };
        Product.Configure(start,game,p,new Locale("en"),true);
        var env = start.EnvironmentVariables;
        Check(env["COROQ_LOAD_DLLS"] == @"C:\Tools\other\scripthook.dll;C:\Tools\trainer\trainer.dll" && env[Mods.Variable] == "loose.dll");
        string hook = Path.Combine(root,"run","virage.dll");
        var aside = Benchmark.HookOnly(env,hook);
        Check(aside[0] == 2 && aside[1] == 1 && env["COROQ_LOAD_DLLS"] == hook && !env.ContainsKey(Mods.Variable));
        Check(p.scriptHooks.Count == 2 && p.mods.SequenceEqual(new[]{"loose.dll"}));
        var next = new System.Diagnostics.ProcessStartInfo { UseShellExecute = false };
        Product.Configure(next,game,p,new Locale("en"),true);
        Check(next.EnvironmentVariables["COROQ_LOAD_DLLS"] == @"C:\Tools\other\scripthook.dll;C:\Tools\trainer\trainer.dll" && next.EnvironmentVariables[Mods.Variable] == "loose.dll");
        var none = new System.Diagnostics.ProcessStartInfo { UseShellExecute = false };
        Check(Benchmark.HookOnly(none.EnvironmentVariables,hook).SequenceEqual(new[]{0,0}) && none.EnvironmentVariables["COROQ_LOAD_DLLS"] == hook);

        string run = Path.Combine(root,"run"), log = Benchmark.HookLog(run);
        Directory.CreateDirectory(run);
        Check(log == Path.Combine(run,"virage-loaded.txt") && !Benchmark.Hook(run).Failed && !Benchmark.Hook(run).Loaded);
        File.WriteAllText(log,"load-time thread\nmapped-title call\n");
        var h = Benchmark.Hook(run);
        Check(h.Loaded && h.Mapped && !h.Failed);
        h = Benchmark.Hook(run,"host dll       \"" + hook + "\" refused: mapped-title callback returned 2");
        Check(h.Failed && h.Cause == "unsupported" && h.Line.EndsWith("returned 2"));
        var r = Benchmark.Compute(run,"unsupported",h.Line);
        Check(r.Status == "failed" && r.Failure == "hook" && r.FailureCause == "unsupported" && r.Overall == null);
        Benchmark.Save(run,r);
        var saved = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(Path.Combine(run,"results.json")));
        var failure = saved["failure"] as Dictionary<string,object>;
        Check((string)saved["status"] == "failed" && failure != null && (string)failure["kind"] == "hook" && (string)failure["cause"] == "unsupported" && (string)failure["code"] == "startup_timeout");
        r = Benchmark.Compute(run,"not_loaded","no virage-loaded.txt in the run folder 90 s after the start");
        Check(r.Status == "failed" && r.FailureCause == "not_loaded" && r.FailureDetail.StartsWith("no virage-loaded.txt") && Benchmark.VirageCode(r) == "hook_not_loaded");
        Check(Benchmark.Compute(run).Status == "incomplete" && Benchmark.Compute(run).Failure == null);
        File.WriteAllText(Path.Combine(run,"scenario.jsonl"),"{\"event\":\"anchor\",\"name\":\"player\",\"qpc_ticks\":10,\"qpc_hz\":10000000}\n");
        r = Benchmark.Compute(run,"not_loaded","x");
        Check(r.Status == "incomplete" && r.Failure == null && r.Anchored);
        foreach (var code in Locale.Codes) {
            var l = new Locale(code);
            foreach (var key in new[]{"benchHooksAside","benchHookFailed","benchHookCause_not_loaded","benchHookCause_refused","benchHookCause_unsupported","benchHookCause_silent","benchHookWhat","benchHookStopping"})
                Check(l.Strings.ContainsKey(key) && l.Strings[key].Length > 0);
        }
    }
    static void CacheKeyTable(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("cacheKey: " + what); };
        need(!Shell.EngineOutdated("k1","build-a","k1","build-b"),"the same key: another build changes nothing");
        need(Shell.EngineOutdated("k1","build-a","k2","build-a") && Shell.EngineOutdated("k1","build-a","k2","build-b"),"another key");
        need(Shell.EngineOutdated(null,"build-a","k2","build-b"),"from a version without a key");
        need(!Shell.EngineOutdated(null,"build-b","k2","build-b") && !Shell.EngineOutdated(null,null,"k2","build-b"),"without a key, by this very build or by one not recorded");
        need(Shell.EngineOutdated("k1","build-a",null,"build-b") && !Shell.EngineOutdated("k1","build-a",null,"build-a"),"back to a version without a key");
        need(Shell.EngineOutdated(null,"build-a",null,"build-b") && !Shell.EngineOutdated(null,"build-a",null,"build-a")
            && !Shell.EngineOutdated(null,"build-a",null,"unknown") && !Shell.EngineOutdated(null,null,null,"build-b"),"no key on either side");
        string native = Directory.CreateDirectory(Path.Combine(root,"native")).FullName, engine = Path.Combine(native,"coroq-engine.exe"), file = Path.Combine(native,"build.json");
        need(Product.Build(root).patched_tree == null && Product.CacheKeyIn(root) == null,"an empty package");
        File.WriteAllText(engine,"engine");
        string tree = Updater.HashFile(engine);
        need(Product.Build(root).patched_tree == tree && Product.Build(root).cache_digest == null,"without a receipt, the engine alone");
        Action<string,string> receipt = (of,key) => File.WriteAllText(file,"{\"patched_tree\":\"" + of + "\",\"cache_digest\":\"" + key + "\"}");
        receipt(tree,"k1");
        need(Product.Build(root).cache_digest == "k1" && Product.Build(root).patched_tree == tree && Product.CacheKeyIn(root) == "k1","the engine's own receipt");
        File.WriteAllText(file,"{\"patched_tree\":\"" + tree + "\",\"cache_digest\":\"every\",\"cache_digests\":{\"nvidia\":\"n1\",\"amd\":\"a1\",\"intel\":\"i1\"}}");
        var own = Product.Build(root);
        Func<int,string> on = vendor => ShaderKeys.Of(own,ShaderKeys.Maker(new Gpu { vendor = vendor }));
        need(on(0x10DE) == "n1" && on(0x1002) == "a1" && on(0x8086) == "i1" && Product.CacheKeyIn(root,ShaderKeys.Amd) == "a1","the key of the card's maker");
        need(on(0x1414) == "every" && ShaderKeys.Of(own,null) == "every" && Product.CacheKeyIn(root) == "every" && ShaderKeys.Maker((Hardware)null) == null,"another card, or none known yet");
        need(new[]{"every","n1","a1","i1"}.All(key => ShaderKeys.In(own,key)) && !ShaderKeys.In(own,"k1") && !ShaderKeys.In(own,null) && !ShaderKeys.In(null,"n1"),"the keys of this package");
        receipt(new string('0',64),"k1");
        need(Product.Build(root).cache_digest == null && Product.Build(root).patched_tree == tree,"the receipt of another engine");
        File.WriteAllText(file,"{");
        need(Product.Build(root).patched_tree == tree && Product.CacheKeyIn(root) == null,"an unreadable receipt");
        Console.WriteLine("cacheKey: from a version without a key, the same key, another key, back to a version without a key; the key of the card's maker; a receipt counts for its own engine only");
    }
    static void PrepPartialChecks() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("partial preparation: " + what); };
        var whole = new WarmupProgress { Done = 900, Total = 900 };
        int calls = 0;
        var runs = new PrepRestarts(false);
        var r = runs.Through(report => { if (++calls == 1) throw new Problem("warmupFailed"); return whole; },null,() => false,null);
        need(r == whole && calls == 2 && runs.Ended == 1,"started again once");
        calls = 0; runs = new PrepRestarts(false);
        r = runs.Through(report => { calls++; throw new Problem("warmupFailed"); },null,() => false,null);
        need(r == null && calls == 2 && runs.Ended == 2,"not a third time");
        var crashed = Precompile.Crashed(new WarmupProgress { Done = 812, Total = 900 },900);
        need(Precompile.Ended(crashed) && Precompile.Partial(crashed) && crashed.Done == 812 && crashed.Total == 900,"two errors: partial");
        need(Precompile.Partial(Precompile.Crashed(null,900)),"two errors before any progress: partial");
        calls = 0; bool thrown = false;
        try { new PrepRestarts(false).Through(report => { calls++; throw new Problem("warmupFailed"); },null,() => true,null); } catch (Problem) { thrown = true; }
        need(thrown && calls == 1,"paused: not started again");
        calls = 0; thrown = false;
        try { new PrepRestarts(false).Through(report => { calls++; throw new Problem("warmupUnsupported","x"); },null,() => false,null); } catch (Problem e) { thrown = e.Message == "warmupUnsupported"; }
        need(thrown && calls == 1,"another failure: not started again");
        need(Precompile.Partial(new WarmupProgress { Done = 880, Total = 900, Failed = 20 }),"failed pipelines: partial");
        need(!Precompile.Partial(new WarmupProgress { Done = 900, Total = 900, Failed = 12, Waiting = 12 }) && !Precompile.Partial(whole),"whole: not partial");
        need(!Precompile.Partial(new WarmupProgress { Done = 300, Total = 900, Failed = 4, Skipped = true }),"paused: not partial");
        var game = new GameEntry { shaders = "ready", prepPartial = true };
        need(game.PartlyPrepared && !Shell.PrepHoldsBench(game) && !Shell.PrepHoldsBench(new GameEntry { shaders = "ready" })
            && Shell.PrepHoldsBench(new GameEntry { shaders = "needed" }) && Shell.PrepHoldsBench(new GameEntry()),"the benchmark goes when partial");
        game.shaders = "needed"; need(!game.PartlyPrepared,"partial only once ready");
        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            need(l.Strings.ContainsKey("warmupPartial") && l.T("warmupPartial").Length > 0 && l.T("warmupPartial").Length <= 80,"the warning, " + code);
        }
    }
    static void FirstPrepChecks() {
        Func<double,int> min = s => (int)Math.Round(s / 60);
        var six = FirstPrep.Seconds(88654,0,6);
        Console.WriteLine("firstPrep: 6 cores, 88 654 pipelines: " + min(six[0]) + " to " + min(six[1]) + " min");
        Check(min(six[0]) == 45 && min(six[1]) == 80);
        var sixteen = FirstPrep.Seconds(88654,0,16);
        Console.WriteLine("firstPrep: 16 cores: " + min(sixteen[0]) + " to " + min(sixteen[1]) + " min");
        Check(min(sixteen[0]) == 15 && min(sixteen[1]) == 30);
        var measured = FirstPrep.Seconds(88654,90,16);
        Check(measured[0] == measured[1] && min(measured[0]) == 16);
        var typical = FirstPrep.Seconds(0,0,6);
        Check(typical[0] == FirstPrep.Seconds(FirstPrep.TypicalPipelines,0,6)[0] && typical[1] > typical[0]);
        Check(FirstPrep.Seconds(1000,0,0)[0] == 180 && FirstPrep.Seconds(1000,0,64)[1] == 60 && FirstPrep.Seconds(10,1000,8)[0] == 60);
        foreach (string code in Locale.Codes) {
            var table = new Locale(code).Strings;
            Check(table.ContainsKey("timeRange") && !table["timeRange"].Contains("15") && !table["timeRange"].Contains("25") && table["timeRange"].Contains("{1}"));
        }
        Console.WriteLine("firstPrep: by physical cores, measured pace, typical game; texts in " + Locale.Codes.Length + " languages");
    }
    static void PrepIntensityChecks() {
        Check(Precompile.Workers("gentle",12) == 6 && Precompile.Workers("quiet",12) == 10 && Precompile.Workers("fast",12) == 0);
        Check(Precompile.Workers("gentle",4) == 2 && Precompile.Workers("quiet",4) == 2 && Precompile.Workers("gentle",2) == 1 && Precompile.Workers("gentle",64) == 24);
        Check(Precompile.Workers(null,12) == 10);
        const string cores = "COROQ_PREP_COMPLETE_CORES";
        string before = Environment.GetEnvironmentVariable(cores);
        try {
            Environment.SetEnvironmentVariable(cores,null);
            Check(Shell.RunWorkers("quiet",true,false,12) == 10 && Shell.RunWorkers(null,true,false,12) == 10 && Shell.RunWorkers("gentle",true,false,12) == 6
                && Shell.RunWorkers("fast",true,false,12) == 0 && Shell.RunWorkers("fast",true,true,12) == 0);
            Check(Shell.RunWorkers("quiet",true,true,12) == 0 && Shell.RunWorkers("gentle",true,true,12) == 6
                && Shell.RunWorkers("quiet",true,true,12) == Shell.RunWorkers("quiet",false,true,12));
            Check(Shell.LiveWorkers("fast",true,false,24).SequenceEqual(new[]{0,0}) && Shell.LiveWorkers("gentle",true,false,24).SequenceEqual(new[]{12,12})
                && Shell.LiveWorkers("quiet",true,false,24).SequenceEqual(new[]{22,22})
                && Shell.LiveWorkers("quiet",false,true,24).SequenceEqual(new[]{22,0}) && Shell.LiveWorkers("quiet",true,true,24).SequenceEqual(new[]{22,0}));
            Check(Shell.RunWorkers("quiet",false,false,12) == 10 && Shell.RunWorkers("gentle",false,false,12) == 6 && Shell.RunWorkers("fast",false,false,12) == 0);
            Check(Shell.RunWorkers("quiet",false,true,12) == 0 && Shell.RunWorkers("gentle",false,true,12) == 6);
            Environment.SetEnvironmentVariable(cores,"0");
            Check(Shell.RunWorkers("quiet",true,false,12) == 6 && Shell.RunWorkers("gentle",true,false,12) == 6 && Shell.RunWorkers("fast",true,false,12) == 0
                && Shell.LiveWorkers("quiet",true,true,24).SequenceEqual(new[]{12,0}) && Shell.RunWorkers("quiet",false,false,12) == 10
                && Shell.RunWorkers("quiet",true,true,12) == 0);
        } finally { Environment.SetEnvironmentVariable(cores,before); }
        Check(Precompile.Intensities.SequenceEqual(new[]{"gentle","quiet","fast"}));
        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            Check(l.T("paceSome",6,12).Contains("6") && l.T("paceSome",6,12).Contains("12") && l.T("paceAll",12).Contains("12") && l.Strings["warmModeGentle"].Length > 0);
            Check(l.T("warmupReadStopped","3").Contains("3") && !l.T("warmupReadStopped","3").Contains("coroq-engine.exe") && l.T("warmupReadStopped","3") != l.T("warmupReadFailed","3"));
        }
        Console.WriteLine("prepIntensity: Discreet 6, Normal 10, Maximum all on 12 threads; Complete in the background as Essential (COROQ_PREP_COMPLETE_CORES=0: discreet unless Maximum), a change under way reaches a Complete too; waiting takes all unless Discreet, for Complete too");
    }
    static void RtNextLaunchChecks() {
        var held = GameMenu.Settings.Where(s => GameMenu.RtHeld(s.Key)).Select(s => s.Key).OrderBy(k => k,StringComparer.Ordinal).ToArray();
        Check(held.SequenceEqual(new[]{"bvh_quality","rt_directional_shadows","rt_dynamic_shadows","rt_local_shadows","rt_lod_light_shadows"}));
        Check(GameMenu.Settings.Where(s => GameMenu.RtHeld(s.Key)).All(s => s.When == "start"));
        var others = GameMenu.Settings.Where(s => !GameMenu.RtHeld(s.Key)).ToDictionary(s => s.Key,s => s.When);
        Check(others["directional_shadow_quality"] == "reset" && others["frame_rate"] == "now" && others["reflection_rays"] == "now" && others["distant_sun_shadows"] == "now" && others["screen_occlusion"] == "now" && others["water_lighting"] == "reset" && others["full_water_reflections"] == "start" && others["resolution"] == "start" && others["upscaler"] == "reset");
        foreach (string key in new[]{"ambient_lighting_quality","global_illumination_quality","lighting_quality","mirror_quality","particle_lighting_quality","particle_quality","tessellation","water_simulation_quality","volumetrics_lighting_quality","volumetrics_raymarch_quality"})
            Check(Shell.WhenOf(GameMenu.Settings.Single(s => s.Key == key)) == "next");
        foreach (string key in new[]{"async_compute_enabled","hair_gpu_memory_budget","lens_flares_screen_res_div_exponent","ped_prop_max_texture_quality","shadow_alpha_shadow_quality","vehicle_hd_count","vrs_enabled"})
            Check(Shell.WhenOf(GameMenu.Settings.Single(s => s.Key == key)) == "next");
        Check(Shell.WhenOf(GameMenu.Settings.Single(s => s.Key == "frame_rate")) == "live");
        foreach (string code in Locale.Codes) Check(new Locale(code).Strings["rtHeldNote"].Length > 0);
        Console.WriteLine("rtNextLaunch: " + held.Length + " ray-tracing settings at the next launch, the others unchanged");
    }
    static void SessionPhaseChecks() {
        var en = new Locale("en","en");
        var s = new JournalSession { Title = "Stand-in" };
        s.Push("coroq-state starting");
        var added = s.Take();
        Check(added.Count == 0 && s.Startup == null && !s.InGame);
        s.Push("coroq-state engine 1284");
        Check(s.EnginePid == 1284 && s.Take().Count == 0 && s.Phase == "starting");
        foreach (string unread in new[]{"coroq-state engine","coroq-state engine -1","coroq-state engine x"}) s.Push(unread);
        Check(s.EnginePid == 1284 && s.Take().Count == 0);
        s.Push("coroq-state startup shaders 414 2913");
        added = s.Take();
        Check(s.Startup == "shaders" && s.StartDone == 414 && s.StartTotal == 2913 && !s.InGame);
        Check(added.Count == 1 && added[0].Shown && added[0].Level == "info" && added[0].Text.Contains("414"));
        s.Push("coroq-state startup shaders 500 2913");
        Check(s.Take().Count == 0);
        s.Push("coroq-state startup shaders 800 2913");
        Check(s.Take().Count == 1);
        s.Push("coroq-state startup loading");
        added = s.Take();
        Check(s.Startup == "loading" && added.Count == 1);
        s.Push("coroq-state startup shaders 2913 2913");
        Check(s.Take().Count == 0 && s.Startup == "loading");
        s.Push("2026-12-07T21:00:00.000Z  INFO coroq_gpu::presentation::curtain: world curtain: down");
        added = s.Take();
        Check(s.InGame && added.Count == 2 && added[1].Text == "In game");
        var old = new JournalSession();
        old.Push("coroq-state starting");
        old.Push("2026-12-07T21:00:00.000Z  INFO coroq_gpu::present: 60.0 fps, 16.6 ms");
        old.Take();
        Check(old.Phase == "running" && old.InGame && old.Startup == null);
        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            Check(l.T("phaseLoading").Length > 0 && l.T("startupShadersCount","1","2").Contains("2"));
        }
        Console.WriteLine("sessionPhase: starting, startup shaders, loading the world, in game; journal steps at Info");
    }
    static void BenchWaitChecks(string root) {
        Func<string,string,Benchmark.Event> ev = (k,n) => new Benchmark.Event { Kind = k, Name = n, Ns = 1 };
        var events = new List<Benchmark.Event> { ev("anchor","player"), ev("wait","first_screens") };
        Check(Benchmark.Waiting(events) == "first_screens" && Benchmark.WaitWords("first_screens") == "benchWait_first_screens");
        events.Add(ev("pass","1"));
        Check(Benchmark.Waiting(events) == null);
        Check(Benchmark.Waiting(new List<Benchmark.Event> { ev("wait","press_x") }) == "press_x" && Benchmark.WaitWords("press_x") == "benchWait_other");
        events = new List<Benchmark.Event> { ev("pass","2"), ev("wait","camera_align") };
        Check(Benchmark.Waiting(events) == "camera_align" && Benchmark.WaitWords("camera_align") == "benchWait_camera_align");
        events.Add(ev("phase","flight"));
        Check(Benchmark.Waiting(events) == null);
        string run = Path.Combine(root,"run"); Directory.CreateDirectory(run);
        var r = Benchmark.Compute(run,new Benchmark.Ending { Kind = "waiting", Detail = "first_screens" });
        Check(r.Status != "failed" && r.Failure == "waiting" && r.FailureDetail == "first_screens" && Benchmark.VirageCode(r) == "waiting_for_player");
        string data = Path.Combine(root,"data"); Directory.CreateDirectory(Path.Combine(data,"4F1A22C0","saves","SARC-1"));
        Check(Benchmark.HasGameSave(data) && Benchmark.TitleIn(data) == "4F1A22C0" && !Benchmark.HasGameSave(Path.Combine(root,"none")));
        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            foreach (var key in new[]{"benchWaitTitle","benchWaitBar","benchWait_first_screens","benchWait_dialog","benchWait_camera_align","benchWait_other","benchWaitWhat","benchWaited","benchWaitAfter"})
                Check(l.Strings.ContainsKey(key) && l.Strings[key].Length > 0);
        }
        Console.WriteLine("benchWait: no welcome-screen gate (every run starts a new game); a scenario's wait holds the run, paused not failed");
    }
    static void Windows10Checks() {
        var locale = new Locale("en");
        var machine = Hardware.Sample();
        var gpu = machine.Preferred;
        var today = new DateTime(2026,12,8);
        machine.Build = "19045"; machine.Release = "22H2";
        Check(Requirements.Checks(machine,locale,today,200L << 30,@"C:\cache",n => n.ToString(),"coroq-engine.exe",null).Single(c => c.Key == "rebar").State == CheckState.Ok);
        gpu.cpu_visible = null; gpu.upload_heap = null; gpu.sm66 = null; gpu.barriers = null; gpu.driver_date = "2026-03-01";
        Func<IDictionary<string,bool>,List<HardwareCheck>> checks = answers => Requirements.Checks(machine,locale,today,200L << 30,@"C:\cache",n => n.ToString(),"coroq-engine.exe",answers);
        Func<List<HardwareCheck>,string,HardwareCheck> row = (list,key) => list.Single(c => c.Key == key);
        var before = checks(null);
        Check(row(before,"rebar").State == CheckState.Unknown && row(before,"rebar").Value == locale.T("notVerifiable") && row(before,"rebar").Advice == locale.T("adviceRebarWindows"));
        Check(row(before,"gpu").State == CheckState.Unknown && row(before,"gpu").Advice == locale.T("unverifiedEngine","Shader Model 6.6"));
        Check(row(before,"driver").State == CheckState.Ok);
        Check(before.All(c => c.State != CheckState.Fail) && !before.Any(c => c.Value == locale.T("rebarOff")));
        gpu.upload_heap = false;
        Check(row(checks(null),"rebar").State == CheckState.Unknown);
        var engine = new Dictionary<string,bool> { {"shader_model_6_6",true}, {"mesh_shaders",true}, {"resource_binding_tier_3",true}, {"gpu_upload_heap",false} };
        var after = checks(engine);
        Check(row(after,"gpu").State == CheckState.Ok && row(after,"rebar").State == CheckState.Unknown);
        engine["shader_model_6_6"] = false;
        Check(row(checks(engine),"gpu").State == CheckState.Fail);
        machine.Build = "26100"; gpu.upload_heap = false;
        Check(row(checks(null),"rebar").State == CheckState.Unknown && row(checks(null),"rebar").Value == locale.T("notVerifiable"));
        gpu.cpu_visible = 256L << 20;
        Check(row(checks(null),"rebar").State == CheckState.Warn && row(checks(null),"rebar").Value == locale.T("rebarOff"));
        gpu.cpu_visible = null;
        gpu.upload_heap = true;
        Check(row(checks(null),"rebar").State == CheckState.Ok);
        gpu.driver_date = "2025-11-01";
        Check(row(checks(null),"driver").State == CheckState.Warn);
        gpu.driver_date = "2026-01-15";
        Check(row(checks(null),"driver").State == CheckState.Ok);
        PcGameChecks.Windows10();
        Console.WriteLine("windows10Checks: Resizable BAR and Shader Model 6.6 not verifiable on Windows 10, the engine's answers win, driver past a year");
    }
    static void PrepEtaChecks() {
        bool capped;
        var model = FirstPrep.Seconds(102607 - 20,0,6);
        double seen = 118 * 3600 + 36 * 60;
        Check(FirstPrep.LeftToShow(20,102607,120,seen,model,out capped) == null);
        var at3 = FirstPrep.LeftToShow(30,102607,180,seen,model,out capped);
        Check(at3.HasValue && at3.Value < 100 * 3600 && at3.Value <= model[1] * 2);
        var far = FirstPrep.LeftToShow(20000,102607,3600,500 * 3600,FirstPrep.Seconds(82607,0,6),out capped);
        Check(capped && far.Value <= Math.Max(600,FirstPrep.Seconds(82607,0,6)[1] * 2) && far.Value < 100 * 3600);
        var sound = FirstPrep.LeftToShow(20000,102607,3600,4000,FirstPrep.Seconds(82607,0,6),out capped);
        Check(!capped && Math.Abs(sound.Value - 4000) < 1);
        Check(FirstPrep.LeftToShow(2100,102607,150,6000,model,out capped).HasValue);
        Check(FirstPrep.LeftToShow(10,10,600,null,model,out capped) == null && FirstPrep.LeftToShow(0,0,600,null,model,out capped) == null);
        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            Check(l.Strings["estimating"].Length > 0);
        }
        Console.WriteLine("prepEta: estimating before 2 % or 3 min, the PC's estimate blended with the pace seen, bounded and said");
    }
    static void KeyDefaultsChecks() {
        var d = GameMenu.DefaultKeys();
        Func<string,int> at = a => Array.IndexOf(GameMenu.Actions,a);
        Check(d[at("A")][0] == 0x0D && d[at("A")][1] == 0x20 && d[at("B")][1] == 0xA2 && d[at("LS")][0] == 0xA0 && d[at("LB")][0] == 0x09);
        Check(d[at("LT")][0] == 0x02 && d[at("RT")][0] == 0x01 && d[at("RS")][1] == 0x04 && d[at("Menu")][0] == 0x1B);
        Check(d[at("LB")][1] == 0x05 && d[at("RB")][1] == 0x06 && d[at("DpadLeft")][1] == 0x0E && d[at("DpadRight")][1] == 0x0F);
        Check(d[at("X")][0] == 'R' && d[at("Menu")][1] == 'P' && d[at("RS")][0] == 'C' && d[at("View")][0] == 'V' && d[at("Y")][0] == 'F');
        Check(GameMenu.Truthy(GameMenu.SectionField("[mouse]\nwheel_invert = true\n","mouse","wheel_invert"),false));
        Check(d[at("RB")][0] != 0 && d[at("MoveUp")][0] != 0 && d[at("LookRight")][0] != 0);
        var all = d.SelectMany(p => p).Where(k => k != 0).ToList();
        Check(all.Count == all.Distinct().Count());
        string text = GameMenu.KeysText(d);
        Check(!text.Split((char)10).Any(l => GameMenu.Actions.Any(a => l.StartsWith(a + " = "))));
        var ind = GameMenu.IndicaKeys();
        var back = GameMenu.ReadKeys(GameMenu.WithKeys("",ind));
        Check(Enumerable.Range(0,ind.Length).All(i => back[i][0] == ind[i][0] && back[i][1] == ind[i][1]));
        var mine = GameMenu.DefaultKeys(); mine[at("A")] = new[]{0x0D,0};
        Check(GameMenu.KeysText(mine).Contains("A = \"Enter, \""));
        Check(GameMenu.Truthy(GameMenu.SectionField("[mouse]\nsensitivity = 1\n","mouse","enabled"),true) && !GameMenu.Truthy("false",true));
        Check(ind[at("DpadDown")][0] == 0x28 && ind[at("DpadDown")][1] == 'Z' && ind[at("LS")][0] == 0xA0 && ind[at("LS")][1] == 0x14
            && ind[at("RS")][0] == d[at("RS")][0] && ind[at("RS")][1] == 0x14);
        Check(Enumerable.Range(0,ind.Length).Where(i => i != at("DpadDown") && i != at("LS") && i != at("RS")).All(i => ind[i][0] == d[i][0] && ind[i][1] == d[i][1]));
        var chord = ind.SelectMany(p => p).Where(k => k != 0).ToList();
        Check(chord.Count == chord.Distinct().Count() + 1 && chord.Count(k => k == 0x14) == 2);
        string indText = GameMenu.KeysText(ind);
        Check(indText.Contains("DpadDown = \"Down, Z\"") && indText.Contains("LS = \"LShift, CapsLock\"") && indText.Contains("RS = \"C, CapsLock\""));
        Check(GameMenu.SameKeys(GameMenu.ReadKeys(GameMenu.WithKeys("",ind)),ind));
        Check(GameMenu.IndicaBaseline(null) && GameMenu.IndicaBaseline("") && !GameMenu.IndicaBaseline("[keys]\nA = \"F\"\n"));
        Console.WriteLine("keyDefaults: stock Action defaults, Indica default keys (DpadDown Down/Z, LS LShift/CapsLock, RS C/CapsLock), explicit Indica writes, legacy stock baseline, the mouse on");
    }
    static void OutputShapesChecks() {
        OutputSelectionChecks.Run();
        Func<int[],int,int,bool> eq = (a,w,h) => a != null && a[0] == w && a[1] == h;
        Check(eq(OutputShapes.ScreenOutput(3440,1440),5160,2160) && eq(OutputShapes.ScreenOutput(2560,1080),5120,2160) && eq(OutputShapes.ScreenOutput(5120,1440),7680,2160));
        Check(OutputShapes.ScreenOutput(1920,1080) == null && OutputShapes.ScreenOutput(2256,1504) == null && OutputShapes.ScreenOutput(1366,768) == null && OutputShapes.ScreenOutput(0,0) == null);
        Check(eq(OutputShapes.ShapeOutput("21:9",1920,1080),5040,2160) && eq(OutputShapes.ShapeOutput("32:9",1920,1080),7680,2160) && OutputShapes.ShapeOutput("16:9",3440,1440) == null);
        Check(eq(OutputShapes.ImposedOutput(21,9,3440,1440,true),5160,2160) && eq(OutputShapes.ImposedOutput(21,9,2560,1080,true),5120,2160)
            && eq(OutputShapes.ImposedOutput(21,9,3840,1600,true),5184,2160) && eq(OutputShapes.ImposedOutput(21,9,2560,1440,true),5040,2160)
            && eq(OutputShapes.ImposedOutput(21,9,5120,1440,true),5040,2160) && eq(OutputShapes.ImposedOutput(21,9,0,0,true),5040,2160));
        Check(eq(OutputShapes.ImposedOutput(32,9,5120,1440,true),7680,2160) && eq(OutputShapes.ImposedOutput(32,9,3440,1440,true),7680,2160)
            && eq(OutputShapes.ImposedOutput(21,9,3440,1440,false),5040,2160));
        if (OutputShapes.SnapWanted()) Check(eq(OutputShapes.ShapeOutput("21:9",3440,1440),5160,2160) && eq(OutputShapes.ShapeOutput("32:9",5120,1440),7680,2160));
        Check(eq(OutputShapes.WideAt(new[]{7680,2160},1440),5120,1440) && eq(OutputShapes.WideAt(new[]{7680,2160},1080),3840,1080)
            && eq(OutputShapes.WideAt(new[]{5160,2160},1440),3440,1440) && eq(OutputShapes.WideAt(new[]{5160,2160},1080),2584,1080)
            && eq(OutputShapes.WideAt(new[]{5040,2160},1440),3360,1440) && eq(OutputShapes.WideAt(new[]{7680,2160},2160),7680,2160)
            && eq(OutputShapes.WideAt(new[]{7680,2160},0),7680,2160));
        Check(OutputShapes.UiPoolMiB(new[]{5120,1440},false,true,new[]{7680,2160}) == 188 && OutputShapes.UiPoolMiB(new[]{3440,1440},false,true,new[]{5160,2160}) == 128
            && OutputShapes.UiPoolMiB(new[]{7680,2160},false,true) == 128);
        Check(String.Join(",",OutputShapes.LineChoices(1440).Select(n => n.HasValue ? n.Value.ToString(CultureInfo.InvariantCulture) : "-")) == "-,1440,1080,720"
            && String.Join(",",OutputShapes.LineChoices(1600).Select(n => n.HasValue ? n.Value.ToString(CultureInfo.InvariantCulture) : "-")) == "-,1600,1440,1080,720"
            && OutputShapes.LineChoices(2160).Length == 4);
        var wide = GraphicsSettings.Defaults(); OutputShapes.SetShape(wide,"32:9");
        bool unchosenLines = OutputShapes.WideLinesWanted() && OutputShapes.DefaultLinesWanted();
        bool nativeWide = OutputShapes.WideLinesWanted() && (OutputShapes.ChosenSize || OutputShapes.DefaultLinesWanted());
        Check(eq(OutputShapes.OutputOf(wide,"series-x",5120,1440),nativeWide ? 5120 : 7680,nativeWide ? 1440 : 2160) && OutputShapes.LinesOf(wide) == null);
        wide.Resolution = "1280x720";
        Check(eq(OutputShapes.OutputOf(wide,"series-x",5120,1440),nativeWide ? 5120 : 7680,nativeWide ? 1440 : 2160));
        Check(eq(OutputShapes.OutputOf(wide,"series-x",7680,2160),unchosenLines ? 5120 : 7680,unchosenLines ? 1440 : 2160)
            && eq(OutputShapes.OutputOf(wide,"series-x",3840,1080),nativeWide ? 3840 : 7680,nativeWide ? 1080 : 2160));
        Check(OutputShapes.UnchosenLines(2160) == (OutputShapes.DefaultLinesWanted() ? (int?)1440 : null)
            && (!OutputShapes.DefaultLinesWanted() || (OutputShapes.UnchosenLines(1080) == 1080 && OutputShapes.UnchosenLines(1440) == 1440
            && OutputShapes.UnchosenLines(1200) == 1200 && OutputShapes.UnchosenLines(600) == 720 && OutputShapes.UnchosenLines(0) == 1440)));
        wide.SetDisplay("lines",1440);
        Check(OutputShapes.LinesOf(wide) == 1440 && (!OutputShapes.WideLinesWanted() || eq(OutputShapes.OutputOf(wide,"series-x",5120,1440),5120,1440)));
        wide.SetDisplay("lines",700);
        Check(OutputShapes.LinesOf(wide) == null);
        OutputShapes.SetShape(wide,"16:9"); wide.SetDisplay("lines",1440);
        Check(eq(OutputShapes.OutputOf(wide,"series-x",5120,1440),1280,720));
        var ui = GraphicsSettings.Defaults();
        Check(OutputShapes.WideUiOf(ui) == "edges" && ui.DisplayValue("wide_ui") == null && SettingsChanged.ValueOf(ui,"display.wide_ui") as string == "edges");
        OutputShapes.SetWideUi(ui,"centered");
        Check(OutputShapes.WideUiOf(ui) == "centered" && (string)ui.DisplayValue("wide_ui") == "centered");
        OutputShapes.SetWideUi(ui,"edges");
        Check(OutputShapes.WideUiOf(ui) == "edges" && (string)ui.DisplayValue("wide_ui") == "edges" && SettingsChanged.ValueOf(ui,"display.wide_ui") as string == "edges");
        ui.SetDisplay("wide_ui","sideways");
        Check(OutputShapes.WideUiOf(ui) == "edges");
        OutputShapes.SetWideUi(ui,"centered"); ui.DisplayDefaults(true);
        Check(ui.DisplayValue("wide_ui") == null && OutputShapes.WideUiOf(ui) == "edges");
        Check(OutputShapes.WideUiApplies("21:9",3440,1440) && OutputShapes.WideUiApplies("32:9",1920,1080) && OutputShapes.WideUiApplies("screen",3440,1440)
            && !OutputShapes.WideUiApplies("16:9",3440,1440) && !OutputShapes.WideUiApplies("screen",1920,1080) && !OutputShapes.WideUiApplies("screen",2560,1600));
        Check(OutputShapes.WideUis.SequenceEqual(new[]{"edges","centered"}));
        Check(Presets.Refused(new Dictionary<string,object> { {"display",new Dictionary<string,object> { {"wide_ui","centered"} }} }) == null
            && Presets.Refused(new Dictionary<string,object> { {"display",new Dictionary<string,object> { {"wide_ui","center"} }} }) != null);
        var uiHome = Path.Combine(Path.GetTempPath(),"coroq-wideui-" + Guid.NewGuid().ToString("N").Substring(0,8));
        Directory.CreateDirectory(uiHome);
        try {
            var saved = GraphicsSettings.Defaults();
            saved.Save(uiHome,"check");
            var plain = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(GraphicsSettings.PathIn(uiHome)));
            Check(!((plain.Get("display") as Dictionary<string,object>) ?? new Dictionary<string,object>()).ContainsKey("wide_ui"));
            var picked = GraphicsSettings.Load(uiHome);
            OutputShapes.SetWideUi(picked,"centered"); picked.Save(uiHome,"check");
            var said = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(GraphicsSettings.PathIn(uiHome)));
            Check((string)((Dictionary<string,object>)said["display"])["wide_ui"] == "centered" && OutputShapes.WideUiOf(GraphicsSettings.Load(uiHome)) == "centered");
        } finally { try { Directory.Delete(uiHome,true); } catch (IOException) { } }
        Check(OutputShapes.UiPoolMiB(new[]{3840,2160},false) == 64 && OutputShapes.UiPoolMiB(new[]{2560,1440},false) == 94 && OutputShapes.UiPoolMiB(new[]{1920,1080},false) == 82
            && OutputShapes.UiPoolMiB(new[]{1664,936},false) == 78 && OutputShapes.UiPoolMiB(new[]{1280,720},false) == 72);
        Check(OutputShapes.UiPoolMiB(new[]{5040,2160},true,true) == 86 && OutputShapes.UiPoolMiB(new[]{7680,2160},true,true) == 128);
        Check(OutputShapes.UiPoolMiB(new[]{3840,2160},true) == 128 && OutputShapes.UiPoolMiB(new[]{1920,1080},true) == 82
            && OutputShapes.UiPoolMiB(new[]{5040,2160},false) == 86 && OutputShapes.UiPoolMiB(new[]{7680,2160},false) == 128 && OutputShapes.UiPoolMiB(new[]{5160,2160},false) == 88);
        var r = GraphicsSettings.Defaults(); r.Upscaler = "off";
        Check(eq(OutputShapes.RenderOf(new[]{5040,2160},r),3360,1440) && eq(OutputShapes.RenderOf(new[]{5160,2160},r),3440,1440) && eq(OutputShapes.RenderOf(new[]{3840,2160},r),2560,1440));
        Check(eq(OutputShapes.RenderOf(OutputShapes.ImposedOutput(21,9,3440,1440,true),r),3440,1440));
        r.SetTitleChoice("scaling_mode","1/1");
        Check(eq(OutputShapes.RenderOf(new[]{2560,1440},r),2560,1440));
        r.SetTitleChoice("scaling_mode","5/6");
        Check(eq(OutputShapes.RenderOf(new[]{2560,1440},r),OutputShapes.Precedence() ? 2144 : 2133,1200));
        r.SetTitleChoice("scaling_mode",null);
        Check(eq(OutputShapes.Scaled(new[]{2560,1440},"5/6"),2133,1200) && eq(OutputShapes.Scaled(new[]{3840,2160},null),2560,1440)
            && OutputShapes.Percent(new[]{2133,1200},new[]{2560,1440}) == 83 && OutputShapes.ModePart("dlaa",null) == 1f && OutputShapes.ModePart("custom",83) == 0.83f);
        r.Upscaler = "dlss"; r.DlssMode = "performance";
        bool precedenceOn = OutputShapes.Precedence();
        Check(eq(OutputShapes.RenderOf(new[]{3840,2160},r),1920,precedenceOn ? 1088 : 1080) && eq(OutputShapes.RenderOf(new[]{2560,1440},r),1280,720));
        if (precedenceOn) {
            r.DlssMode = "quality";
            Check(eq(OutputShapes.RenderOf(new[]{2560,1440},r),1712,960) && eq(OutputShapes.RenderOf(new[]{3440,1440},r),2288,960));
            r.DlssMode = "dlaa";
            Check(eq(OutputShapes.RenderOf(new[]{3440,1440},r),3440,1440));
            r.DlssMode = "custom"; r.RenderScale = 75;
            Check(eq(OutputShapes.RenderOf(new[]{3440,1440},r),2576,1088) && eq(OutputShapes.PercentRender(new[]{3440,1440},r,75),2576,1088));
            Check(eq(OutputShapes.ModeRender(new[]{2560,1440},r,"ultra_performance"),848,480));
            r.RenderScale = null;
            r.Upscaler = "off"; r.DlssMode = "quality"; r.FrameGeneration = "2x";
            Check(eq(OutputShapes.RenderOf(new[]{3440,1440},r,"series-x"),2288,960));
            r.FrameGeneration = "off";
            Check(eq(OutputShapes.RenderOf(new[]{3440,1440},r,"series-x"),2304,960) && eq(OutputShapes.RenderOf(new[]{3440,1440},r,"series-s"),2288,960));
            Check(eq(OutputShapes.RenderOf(new[]{2560,1440},r,"series-x"),1712,960) && eq(OutputShapes.RenderOf(new[]{2560,1440},r,"series-s"),1712,960));
            Check(eq(OutputShapes.RenderOf(new[]{3840,2160},r,"series-x"),2560,1440) && eq(OutputShapes.RenderOf(new[]{1920,1080},r,"series-s"),1280,720));
            string fallback = Environment.GetEnvironmentVariable(OutputShapes.SeriesSFallbackVariable), ownGrid = Environment.GetEnvironmentVariable(OutputShapes.OwnGridVariable);
            try {
                Environment.SetEnvironmentVariable(OutputShapes.SeriesSFallbackVariable,"nis");
                Check(!OutputShapes.StandsIn("series-s") && eq(OutputShapes.RenderOf(new[]{3440,1440},r,"series-s"),2293,960));
                Environment.SetEnvironmentVariable(OutputShapes.SeriesSFallbackVariable,"FSR");
                Check(OutputShapes.StandsIn("series-s") && !OutputShapes.StandsIn("series-x") && !OutputShapes.StandsIn(null));
                Environment.SetEnvironmentVariable(OutputShapes.OwnGridVariable,"0");
                Check(eq(OutputShapes.RenderOf(new[]{3440,1440},r,"series-x"),2293,960) && eq(OutputShapes.RenderOf(new[]{3440,1440},r,"series-s"),2288,960));
            } finally { Environment.SetEnvironmentVariable(OutputShapes.SeriesSFallbackVariable,fallback); Environment.SetEnvironmentVariable(OutputShapes.OwnGridVariable,ownGrid); }
            string precedence = Environment.GetEnvironmentVariable(OutputShapes.PrecedenceVariable);
            try {
                Environment.SetEnvironmentVariable(OutputShapes.PrecedenceVariable,"0");
                r.Upscaler = "dlss"; r.DlssMode = "performance";
                Check(eq(OutputShapes.RenderOf(new[]{3840,2160},r),1920,1080));
                r.DlssMode = "quality";
                Check(eq(OutputShapes.RenderOf(new[]{2560,1440},r),1706,960));
            } finally { Environment.SetEnvironmentVariable(OutputShapes.PrecedenceVariable,precedence); }
        }
        r.Upscaler = "dlss"; r.DlssMode = "performance";
        Check(GraphicsSettings.Resolutions.Where(x => x != null).All(x => OutputShapes.IsVerified("series-x",x) && OutputShapes.IsVerified("series-s",x) && OutputShapes.IsVerified(null,x))
            && OutputShapes.IsVerified("series-x","screen") && OutputShapes.IsVerified("series-x","21:9") && OutputShapes.IsVerified("series-x","32:9")
            && OutputShapes.IsVerified("series-s","21:9") && OutputShapes.IsVerified("series-s","32:9") && OutputShapes.IsVerified("series-s","screen") && OutputShapes.IsVerified(null,"21:9")
            && OutputShapes.IsVerified("series-x","16:9") && OutputShapes.IsVerified("series-x",null));
        bool hadX = OutputShapes.Verified.Contains("series-x 2560x1440"), hadS = OutputShapes.Verified.Contains("series-s 2560x1440");
        OutputShapes.Verified.Remove("series-x 2560x1440"); OutputShapes.Verified.Remove("series-s 2560x1440");
        try {
            Check(OutputShapes.Untested("series-x","2560x1440") == "series-x" && OutputShapes.Untested(null,"2560x1440") == "series-x"
                && OutputShapes.Untested("series-x","3840x2160") == null && OutputShapes.Untested("series-s","21:9") == null && OutputShapes.Untested("series-x",null) == null);
            OutputShapes.Verified.Add("series-x 2560x1440");
            Check(OutputShapes.Untested("series-x","2560x1440") == null && OutputShapes.Untested(null,"2560x1440") == "series-s" && OutputShapes.Untested("series-s","2560x1440") == "series-s");
            OutputShapes.Verified.Add("series-s 2560x1440");
            Check(OutputShapes.Untested(null,"2560x1440") == null);
        } finally {
            if (!hadX) OutputShapes.Verified.Remove("series-x 2560x1440");
            if (!hadS) OutputShapes.Verified.Remove("series-s 2560x1440");
        }
        Check(OutputShapes.Parse("3840x2160")[1] == 2160 && OutputShapes.Parse("x") == null);
        var f = GraphicsSettings.Defaults();
        Check(OutputShapes.ShapeOf(f) == "screen");
        f.SetDisplay("mode","windowed");
        Check(OutputShapes.ShapeOf(f) == "16:9");
        foreach (string mode in new[]{null,"borderless","fullscreen","a newer mode"}) {
            f.SetDisplay("mode",mode);
            Check(OutputShapes.ShapeOf(f) == "screen");
        }
        f.SetDisplay("shape"," 21:9 "); f.SetDisplay("aspect","wide");
        Check(OutputShapes.ShapeOf(f) == "21:9");
        f.SetDisplay("shape","7:3");
        Check(OutputShapes.ShapeOf(f) == "16:9");
        f.SetDisplay("aspect","round");
        Check(OutputShapes.ShapeOf(f) == "screen");
        f.SetDisplay("shape","21:9"); f.SetDisplay("aspect","pillarbox");
        OutputShapes.ShapeAgain(f);
        Check(OutputShapes.ShapeOf(f) == "screen" && f.DisplayValue("shape") == null && f.DisplayValue("aspect") == null);
        f.SetDisplay("shape","21:9"); f.SetDisplay("aspect","stretch");
        OutputShapes.ShapeAgain(f);
        Check(OutputShapes.ShapeOf(f) == "screen" && OutputShapes.Stretched(f));
        f.SetDisplay("mode","windowed"); f.SetDisplay("shape","21:9");
        OutputShapes.ShapeAgain(f);
        Check(OutputShapes.ShapeOf(f) == "16:9" && f.DisplayValue("shape") == null && OutputShapes.Stretched(f));
        f = GraphicsSettings.Defaults();
        f.SetDisplay("aspect","screen");
        Check(OutputShapes.ShapeOf(f) == "screen");
        OutputShapes.SetShape(f,"16:9");
        Check(OutputShapes.ShapeOf(f) == "16:9" && (string)f.DisplayValue("aspect") == "screen" && !OutputShapes.Stretched(f));
        OutputShapes.SetShape(f,"screen");
        Check((string)f.DisplayValue("shape") == "screen" && OutputShapes.ShapeOf(f) == "screen"
            && eq(OutputShapes.OutputOf(f,"series-x",3440,1440),nativeWide ? 3440 : 5160,nativeWide ? 1440 : 2160));
        OutputShapes.SetShape(f,"21:9");
        Check(OutputShapes.ShapeOf(f) == "21:9"
            && eq(OutputShapes.OutputOf(f,"series-x",1920,1080),unchosenLines ? 2520 : 5040,unchosenLines ? 1080 : 2160));
        Check(eq(OutputShapes.OutputOf(f,"series-s",3440,1440),OutputShapes.SnapWanted() ? (nativeWide ? 3440 : 5160) : unchosenLines ? 3360 : 5040,
            OutputShapes.SnapWanted() ? (nativeWide ? 1440 : 2160) : unchosenLines ? 1440 : 2160));
        f.Resolution = "2560x1440"; OutputShapes.SetShape(f,"16:9");
        Check(eq(OutputShapes.OutputOf(f,"series-x",3440,1440),2560,1440) && eq(OutputShapes.OutputOf(f,"series-s",3440,1440),2560,1440));
        f.Resolution = null;
        Check(eq(OutputShapes.OutputOf(f,"series-x",3440,1440),2560,1440) && eq(OutputShapes.OutputOf(f,"series-s",3440,1440),1920,1080));
        foreach (string code in Locale.Codes) {
            foreach (string key in new[]{"menu.shape","menu.shape.16_9","menu.shape.screen","menu.shape.16_10","menu.shape.21_9","menu.shape.32_9","menu.shape.help"})
                Check(!String.IsNullOrEmpty(GameMenu.Text(code,key)));
            foreach (string key in new[]{"menu.wide_ui","menu.wide_ui.edges","menu.wide_ui.centered","menu.wide_ui.help"})
                Check(!String.IsNullOrEmpty(GameMenu.Text(code,key)));
            Check(GameMenu.Format(GameMenu.Text(code,"menu.shape.status"),"3360 × 1440","86").Contains("3360 × 1440") && GameMenu.Text(code,"menu.shape.status").Contains("{1}"));
            Check(GameMenu.Format(GameMenu.Text(code,"resolution.untested"),"Series X").Contains("Series X"));
        }
        Console.WriteLine("outputShapes: the engine's outputs and pools, only the sizes a game proved, shapes from before, texts");
    }
    static void DualSenseChecks() {
        Check(Shell.TriggerStep(null) == 100 && Shell.TriggerStep("junk") == 100 && Shell.TriggerStep("") == 100);
        Check(Shell.TriggerStep("50") == 50 && Shell.TriggerStep(" 75 % ") == 75 && Shell.TriggerStep("62.5") == 75 && Shell.TriggerStep("62") == 50);
        Check(Shell.TriggerStep("37.5") == 50 && Shell.TriggerStep("37") == 25 && Shell.TriggerStep("-20") == 25 && Shell.TriggerStep("400") == 100 && Shell.TriggerStep("0") == 25);
        string before = "[mouse]" + (char)10 + "enabled = true" + (char)10;
        string text = GameMenu.WithSectionField(before,"dualsense","adaptive_triggers","false");
        text = GameMenu.WithSectionField(text,"dualsense","trigger_intensity","50");
        text = GameMenu.WithSectionField(text,"dualsense","light_bar","false");
        Check(GameMenu.SectionField(text,"mouse","enabled") == "true" && !GameMenu.Truthy(GameMenu.SectionField(text,"dualsense","adaptive_triggers"),true));
        Check(Shell.TriggerStep(GameMenu.SectionField(text,"dualsense","trigger_intensity")) == 50 && !GameMenu.Truthy(GameMenu.SectionField(text,"dualsense","light_bar"),true));
        Check(text.Split((char)10).Count(l => l.Trim() == "[dualsense]") == 1);
        foreach (string code in Locale.Codes)
            foreach (string key in new[]{"menu.dualsense","menu.dualsense.triggers","menu.dualsense.help",
                    "menu.dualsense.intensity","menu.dualsense.intensity.help","menu.dualsense.trigger_vibration","menu.dualsense.trigger_vibration.help","menu.dualsense.speed_limiter","menu.dualsense.speed_limiter.help","menu.dualsense.light","menu.dualsense.light.help","menu.dualsense.stars","menu.dualsense.stars.help","menu.dualsense.touch_map","menu.dualsense.touch_map.help",
                    "menu.dualsense.light.rest","menu.dualsense.light.rest.help","menu.dualsense.light.rest.off","menu.dualsense.light.brightness","menu.dualsense.light.brightness.help",
                    "menu.dualsense.speaker","menu.dualsense.speaker.help","menu.dualsense.speaker.both","menu.dualsense.speaker.controller","menu.dualsense.speaker.volume","menu.dualsense.speaker.volume.help",
                    "menu.dualsense.speaker.phone","menu.dualsense.speaker.phone.help","menu.dualsense.speaker.radio","menu.dualsense.speaker.radio.help"}) {
                string said = GameMenu.Text(code,key);
                Check(!String.IsNullOrEmpty(said) && (code == "en" || key == "menu.dualsense" || said != GameMenu.Text("en",key)));
            }
        Console.WriteLine("dualSense: the trigger strength as the engine reads it, [dualsense] written as it writes it, the texts in every language");
    }
    static void VibrationOf(string overlay,out bool on,out int percent) {
        on = GameMenu.Truthy(GameMenu.SectionField(overlay,"dualsense",Shell.HapticsField),true);
        percent = Shell.TriggerStep(GameMenu.SectionField(overlay,"dualsense",Shell.VibrationField));
    }
    static void DualSenseHapticsChecks() {
        bool on;
        int percent;
        VibrationOf("[mouse]" + (char)10 + "enabled = true" + (char)10,out on,out percent);
        Check(on && percent == 100);
        string text = "[dualsense]" + (char)10 + "adaptive_triggers = false" + (char)10 + "haptics = off" + (char)10
            + "vibration_intensity = 30%" + (char)10;
        VibrationOf(text,out on,out percent);
        Check(!on && percent == 25);
        text = GameMenu.WithSectionField(text,"dualsense",Shell.HapticsField,"true");
        text = GameMenu.WithSectionField(text,"dualsense",Shell.VibrationField,"75");
        VibrationOf(text,out on,out percent);
        Check(on && percent == 75);
        Check(Shell.HapticsField == "haptics" && Shell.VibrationField == "vibration_intensity");
        Check(GameMenu.SectionField(text,"dualsense","adaptive_triggers") == "false");
        Check(text.Split((char)10).Count(l => l.Trim().StartsWith("vibration_intensity")) == 1);
        foreach (string code in Locale.Codes)
            foreach (string key in new[]{"menu.dualsense.haptics","menu.dualsense.haptics.help","menu.dualsense.vibration",
                    "menu.dualsense.vibration.help"}) {
                string said = GameMenu.Text(code,key);
                Check(!String.IsNullOrEmpty(said) && (code == "en" || said != GameMenu.Text("en",key)));
            }
        Console.WriteLine("dualSenseHaptics: the native vibration and its strength read and written as the engine does, the texts in every language");
    }
    static void DlcChecks() {
        Check(Shell.DlcAddons.Length == 2 && Shell.DlcAddons[0] == "specialedition" && Shell.DlcAddons[1] == "preorderpack");
        Check(Shell.DlcDisabled(null).Count == 0 && Shell.DlcDisabled("[]").Count == 0 && Shell.DlcDisabled("").Count == 0);
        Check(Shell.DlcDisabled("[\"preorderpack\"]").SequenceEqual(new[]{"preorderpack"}));
        Check(Shell.DlcDisabled("PreOrderPack, 'specialedition', elsewhere").SequenceEqual(new[]{"preorderpack","specialedition"}));
        Check(Shell.DlcList(new[]{"preorderpack","specialedition"}) == "[\"specialedition\", \"preorderpack\"]" && Shell.DlcList(new string[0]) == "[]");
        string before = "[mouse]" + (char)10 + "enabled = true" + (char)10;
        Check(GameMenu.Truthy(GameMenu.SectionField(before,"dlc","enabled"),true) && Shell.DlcDisabled(GameMenu.SectionField(before,"dlc","disabled")).Count == 0);
        string text = GameMenu.WithSectionField(before,"dlc","enabled","false");
        text = GameMenu.WithSectionField(text,"dlc","disabled",Shell.DlcList(new[]{"preorderpack"}));
        Check(GameMenu.SectionField(text,"mouse","enabled") == "true" && !GameMenu.Truthy(GameMenu.SectionField(text,"dlc","enabled"),true));
        Check(Shell.DlcDisabled(GameMenu.SectionField(text,"dlc","disabled")).SequenceEqual(new[]{"preorderpack"}));
        Check(text.Split((char)10).Count(l => l.Trim() == "[dlc]") == 1);
        foreach (string code in Locale.Codes)
            foreach (string key in new[]{"menu.dlc","menu.dlc.all","menu.dlc.help","menu.dlc.all_off","menu.dlc.specialedition","menu.dlc.preorderpack"}) {
                string said = GameMenu.Text(code,key);
                Check(!String.IsNullOrEmpty(said) && (code == "en" || key == "menu.dlc" || key == "menu.dlc.specialedition" && code == "de" || said != GameMenu.Text("en",key)));
            }
        Console.WriteLine("dlc: [dlc] read and written as the engine does, every add-on on without it, the texts in every language");
    }
    static void PadMenuOpenChecks() {
        string nl = ((char)10).ToString();
        Check(GameMenu.MenuOpenWays.SequenceEqual(new[]{"auto","guide","view_menu","off"}));
        Check(GameMenu.ReadPadMenuOpen(null) == 0 && GameMenu.ReadPadMenuOpen("") == 0 && GameMenu.ReadPadMenuOpen("[pad]" + nl + "A = \"B\"" + nl) == 0);
        Check(GameMenu.ReadPadMenuOpen("[pad]" + nl + "menu_open = \"start\"" + nl) == 0 && GameMenu.ReadPadMenuOpen("[pad]" + nl + "menu_open = " + nl) == 0);
        Check(GameMenu.ReadPadMenuOpen("[mouse]" + nl + "menu_open = \"off\"" + nl) == 0);
        Check(GameMenu.ReadPadMenuOpen("[pad]" + nl + "menu_open = View_Menu" + nl + "A = \"B\"" + nl) == 2);
        Check(GameMenu.ReadPadMenuOpen("[pad]\r\nmenu_open = \"OFF\" # off\r\n") == 3);
        Check(GameMenu.ReadPadMenuOpen("[pad]" + nl + "menu_open = \"guide\"" + nl + "menu_open = \"start\"" + nl) == 1);
        string[] engineHead = {
            "# The controller's buttons: physical button = \"console button it plays\". A swap is two lines (A = \"B\", B = \"A\").",
            "# Names: A B X Y LB RB LT RT LS RS View Menu DPadUp DPadDown DPadLeft DPadRight (or Cross Circle Square Triangle",
            "# L1 R1 L2 R2 L3 R3 Create Options). A button not listed plays its own; no line at all: the defaults." };
        string menuComment = String.Join(nl,GameMenu.MenuOpenComment) + nl;
        Check(GameMenu.MenuOpenComment.Length == 2 && GameMenu.MenuOpenComment.All(l => l.StartsWith("# ",StringComparison.Ordinal)));
        string engine = "[overlay]" + nl + "key = \"Insert\"" + nl + nl + "[pad]" + nl + String.Join(nl,engineHead) + nl +
            "A = \"B\"" + nl + "B = \"A\"" + nl + menuComment + "menu_open = \"view_menu\"" + nl + nl + "[mouse]" + nl + "enabled = true" + nl;
        var swapped = GameMenu.ReadPad(engine);
        Check(swapped[0] == 1 && swapped[1] == 0 && swapped[2] == 2 && GameMenu.ReadPadMenuOpen(engine) == 2);
        for (int w = 0; w < GameMenu.MenuOpenWays.Length; w++) {
            string text = GameMenu.WithPadMenuOpen(engine,w);
            Check(GameMenu.ReadPadMenuOpen(text) == w && text.Contains(nl + "menu_open = \"" + GameMenu.MenuOpenWays[w] + "\"" + nl));
            Check(text.Contains(nl + "A = \"B\"" + nl + "B = \"A\"" + nl + menuComment + "menu_open = ") && GameMenu.ReadPad(text).SequenceEqual(swapped));
            Check(text.Split((char)10).Count(l => l.Trim().StartsWith("menu_open",StringComparison.Ordinal)) == 1 && !text.Contains(menuComment + menuComment));
            Check(GameMenu.SectionField(text,"mouse","enabled") == "true" && GameMenu.SectionField(text,"overlay","key") == "Insert");
            string fresh = GameMenu.WithPadMenuOpen("[pad]" + nl + "X = \"Y\"" + nl + "Y = \"X\"" + nl + nl + "[mouse]" + nl + "enabled = true" + nl,w);
            Check(GameMenu.ReadPadMenuOpen(fresh) == w && fresh.Contains("Y = \"X\"" + nl + menuComment + "menu_open = \"" + GameMenu.MenuOpenWays[w] + "\"" + nl));
            Check(GameMenu.ReadPad(fresh)[2] == 3 && GameMenu.SectionField(fresh,"mouse","enabled") == "true");
            string none = GameMenu.WithPadMenuOpen("[mouse]" + nl + "enabled = true" + nl,w);
            Check(GameMenu.ReadPadMenuOpen(none) == w && none.Split((char)10).Count(l => l.Trim() == "[pad]") == 1 && none.Contains(menuComment));
        }
        string later = engine.Replace("menu_open = \"view_menu\"" + nl,"menu_open = \"view_menu\"" + nl + "# A later key." + nl + "menu_hold = 2" + nl);
        var m = GameMenu.ReadPad(later);
        m[2] = 3; m[3] = 2;
        string remapped = GameMenu.WithPad(later,m);
        Check(GameMenu.ReadPadMenuOpen(remapped) == 2 && GameMenu.ReadPad(remapped).SequenceEqual(m));
        Check(GameMenu.SectionField(remapped,"pad","menu_hold") == "2" && GameMenu.SectionField(remapped,"mouse","enabled") == "true" && GameMenu.SectionField(remapped,"overlay","key") == "Insert");
        Check(remapped.Contains("[pad]" + nl + "# The real pad's buttons: ") && engineHead.All(l => !remapped.Contains(l)));
        Check(remapped.Split((char)10).Count(l => l.StartsWith("# The real pad's buttons: ",StringComparison.Ordinal)) == 1);
        Check(remapped.Contains(nl + "A = \"B\"" + nl + "B = \"A\"" + nl + "X = \"Y\"" + nl + "Y = \"X\"" + nl + menuComment +
            "menu_open = \"view_menu\"" + nl + "# A later key." + nl + "menu_hold = 2" + nl));
        Check(remapped.Split((char)10).Count(l => l.Trim() == "[pad]") == 1 && !remapped.Contains(menuComment + menuComment));
        Check(GameMenu.WithPad(remapped,m) == remapped);
        string reset = GameMenu.WithPad(remapped,Enumerable.Range(0,GameMenu.PadButtons.Length).ToArray());
        Check(GameMenu.ReadPadMenuOpen(reset) == 2 && GameMenu.ReadPad(reset).SequenceEqual(Enumerable.Range(0,GameMenu.PadButtons.Length)));
        Check(reset.Contains("[pad]" + nl + "# The real pad's buttons: <button pressed> = \"<console button the game gets>\"; absent: its own." + nl + menuComment + "menu_open = \"view_menu\""));
        string plain = "[pad]" + nl + String.Join(nl,engineHead) + nl + menuComment + "menu_open = \"guide\"" + nl;
        string moved = GameMenu.WithPad(plain,swapped);
        Check(GameMenu.ReadPadMenuOpen(moved) == 1 && engineHead.All(l => !moved.Contains(l)) && moved.Contains("B = \"A\"" + nl + menuComment + "menu_open = \"guide\"" + nl));
        string commented = GameMenu.WithPad("[pad]" + nl + "# swap A and B" + nl + "A = \"B\"" + nl + "B = \"A\"" + nl,swapped);
        Check(!commented.Contains("# swap A and B") && GameMenu.ReadPad(commented).SequenceEqual(swapped));
        string chosen = GameMenu.WithPad(GameMenu.WithPadMenuOpen(commented,3),m);
        Check(GameMenu.ReadPadMenuOpen(chosen) == 3 && GameMenu.ReadPad(chosen).SequenceEqual(m) && chosen.Contains(menuComment + "menu_open = \"off\""));
        var keys = new[]{"menu.pad.open","menu.pad.open.auto","menu.pad.open.guide","menu.pad.open.view_menu","menu.pad.open.help","search.menu.pad.open"};
        foreach (string code in Locale.Codes) {
            foreach (string key in keys.Concat(new[]{"off"})) Check(!String.IsNullOrEmpty(GameMenu.Text(code,key)));
            Check(keys.All(k => GameMenu.Texts(code).ContainsKey(k) && GameMenu.Texts(code)[k].Length > 0));
            Check(GameMenu.Text(code,"menu.pad.open.help").Contains(GameMenu.Text(code,"menu.pad.open.view_menu")));
        }
        Check(GameMenu.Text("fr","menu.pad.open") == "Ouvrir F10 à la manette" && GameMenu.Text("en","menu.pad.open.view_menu") == "View + Menu");
        Check(GameMenu.Text("en","menu.pad.open.help").Contains("0.5\u00A0s") && GameMenu.Text("de","menu.pad.open.help").Contains("0,5\u00A0s"));
        Func<string,bool> cyrillic = s => s.Any(ch => ch >= '\u0400' && ch <= '\u04FF');
        foreach (string key in keys) {
            string ru = GameMenu.Texts("ru")[key];
            Check(ru != GameMenu.Text("en",key) && cyrillic(ru));
        }
        Check(GameMenu.Text("ru","menu.pad.open.guide").Contains("PS / Home") && GameMenu.Text("ru","menu.pad.open.help").Contains("0,5"));
        Console.WriteLine("padMenuOpen: [pad] menu_open read and written as the engine does (4 ways, auto for a word it does not know), kept by WithPad with its comment and a key it does not know, the head once, the texts");
    }
    static void PrepStateChecks() {
        Check(Precompile.NothingRead(89089,0,false) && !Precompile.NothingRead(88931,64091,false) && !Precompile.NothingRead(0,0,true) && !Precompile.NothingRead(0,0,false));
        var g = new GameEntry { manifestTotal = 89089, manifestBuildable = 0, manifestWaiting = 89089 };
        Check(Precompile.NothingRead(g));
        g.manifestBuildable = 64120; Check(!Precompile.NothingRead(g));
        Check(!Precompile.PreloadReady("ready","never",true) && !Precompile.PreloadReady("ready","needed",true) && Precompile.PreloadReady("ready","ready",true));
        Check(Precompile.PreloadReady("ready","never",false) && !Precompile.PreloadReady("needed","ready",true));
        var crashed = Precompile.Crashed(new WarmupProgress { Done = 40, Total = 6977 },6977);
        Check(crashed.Done == 40 && !crashed.Skipped && crashed.Failed > crashed.Waiting);
        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            Check(l.T("warmupReadFailed","-1").Contains("-1") && l.T("warmupReadFailed","-1").Contains("coroq-engine.exe"));
            Check(l.T("warmupGaveUp","40","6,977").Contains("40") && l.T("warmupGaveUp","40","6,977").Contains("6,977") && !l.T("warmupGaveUp","40","6,977").Contains("coroq-engine.exe"));
            Check(l.T("warmupBlocked").Contains("coroq-engine.exe") && l.T("prepNoMemory").Length > 0);
            Check(l.T("warmupNotRead").Length > 0);
        }
        Console.WriteLine("prepState: never ready before Essential (nothing read, stopped twice, the play's preload), the failures' words in every language");
    }
    static void PresetsChecks(string home) {
        string folder = Path.Combine(home,"presets-check"); Directory.CreateDirectory(folder);
        string game = Path.Combine(folder,"game"); Directory.CreateDirectory(game);
        var now = new DateTime(2026,12,8,18,0,0,DateTimeKind.Utc);
        Check(Presets.Clean("  4K RT\t ") == "4K RT" && Presets.Clean(" \n ") == null && Presets.Clean(new string('x',90)).Length == Presets.MostName);
        var mine = new Dictionary<string,object> { {"format",GraphicsSettings.Format}, {"version",1}, {"language","fr"}, {"console_request","series-s"},
            {"updated_by","engine"}, {"upscaler","dlss"}, {"dlss_mode","quality"}, {"render_scale",77}, {"title_settings",new Dictionary<string,object> { {"resolution","2560x1440"} }} };
        var saved = Presets.Save(folder,"4K RT",mine,now);
        Check(saved.Settings.ContainsKey("upscaler") && saved.Settings.ContainsKey("title_settings") && !saved.Settings.Keys.Any(k => Presets.Left.Contains(k)));
        var other = new Dictionary<string,object>(mine); other["dlss_mode"] = "performance"; other.Remove("render_scale");
        Presets.Save(folder,"1440p FG",other,now);
        Presets.Save(folder,"4k rt",other,now.AddMinutes(1));
        var list = Presets.List(folder);
        Check(list.Count == 2 && list[0].Name == "1440p FG" && Presets.Find(list,"4K RT") != null && (string)Presets.Find(list,"4K RT").Settings["dlss_mode"] == "performance");
        var current = new Dictionary<string,object>(mine); current["language"] = "de";
        var applied = Presets.Applied(current,Presets.Find(list,"1440p FG"),now);
        Check((string)applied["dlss_mode"] == "performance" && applied.Get("render_scale") == null && (string)applied["language"] == "de"
            && (string)applied["console_request"] == "series-s" && (string)applied["updated_by"] == "launcher" && (string)applied["format"] == GraphicsSettings.Format);
        Presets.Load(game,Presets.Find(list,"1440p FG"),now);
        var back = GraphicsSettings.Load(game);
        Check(back.Exists && back.Upscaler == "dlss" && back.DlssMode == "performance" && back.Resolution == "2560x1440");
        var newer = Presets.Find(list,"1440p FG"); newer.Of = GraphicsSettings.Version + 1;
        bool refused = false;
        try { Presets.Load(game,newer,now); } catch (Problem p) { refused = p.Message == "presetNewer"; }
        Check(refused);
        var rich = new Dictionary<string,object> { {"upscaler","dlss"}, {"dlss_mode","performance"}, {"frame_generation","2x"}, {"sharpen",0.4}, {"quality","balanced"},
            {"display",new Dictionary<string,object> { {"mode","borderless"}, {"monitor",@"\\.\DISPLAY1"}, {"shape","21:9"} }},
            {"audio",new Dictionary<string,object> { {"device","{0.0.0.00000000}.{abc}"}, {"volume",80} }},
            {"title_settings",new Dictionary<string,object> { {"resolution","2560x1440"}, {"frame_rate","60"} }} };
        var shared = Presets.Import(Presets.Export(new Presets.Preset { Name = "Share", Settings = rich }));
        var shownDisplay = (Dictionary<string,object>)shared.Settings["display"];
        var heard = (Dictionary<string,object>)shared.Settings["audio"];
        Check(shared.Name == "Share" && !shared.Settings.ContainsKey("quality") && !shownDisplay.ContainsKey("monitor") && (string)shownDisplay["shape"] == "21:9"
            && !heard.ContainsKey("device") && Convert.ToInt32(heard["volume"]) == 80 && (string)((Dictionary<string,object>)shared.Settings["title_settings"])["resolution"] == "2560x1440");
        var here = new Dictionary<string,object> { {"format",GraphicsSettings.Format}, {"display",new Dictionary<string,object> { {"monitor","MINE"}, {"mode","windowed"} }},
            {"audio",new Dictionary<string,object> { {"device","DEV"} }} };
        var put = Presets.Applied(here,shared,now);
        Check((string)((Dictionary<string,object>)put["display"])["monitor"] == "MINE" && (string)((Dictionary<string,object>)put["display"])["mode"] == "borderless"
            && (string)((Dictionary<string,object>)put["audio"])["device"] == "DEV");
        Func<string,string> refusedWhy = json => { try { Presets.Import(json); return null; } catch (Problem p) { return p.Message + " " + String.Join(",",p.Args.Select(a => Convert.ToString(a))); } };
        string head = "{\"format\":\"coroq-preset\",\"version\":1,\"name\":\"X\",\"settings\":";
        Check(refusedWhy(head + "{\"evil\":1}}") == "presetBadKey evil" && refusedWhy(head + "{\"render_scale\":20}}") == "presetBadValue render_scale");
        Check(refusedWhy(head + "{\"title_settings\":{\"resolution\":\"9999x9999\"}}}") == "presetBadValue title_settings.resolution");
        Check(refusedWhy(head + "{\"display\":{\"monitor\":\"X\"}}}") == "presetBadKey display.monitor");
        Check(refusedWhy(head + "{\"upscaler\":\"dlss\"},\"script\":1}") == "presetBadFormat " && refusedWhy("{}") == "presetBadFormat ");
        Check(refusedWhy(head.Replace("\"version\":1","\"version\":1,\"graphics_version\":9") + "{\"upscaler\":\"dlss\"}}") == "presetNewer ");
        Check(refusedWhy(head + "{\"sharpen\":\"" + new string('x',70000) + "\"}}").StartsWith("presetBad"));
        Check(refusedWhy(head + "{\"upscaler\":\"fsr\",\"vram_limit_mb\":8192,\"mfg_unlocker\":null}}") == null);
        Presets.Delete(Presets.Find(list,"4K RT"));
        Check(Presets.List(folder).Count == 1);
        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            foreach (var key in new[]{"presetSave","presetDelete","presetName","presetSaved","presetReplaceYes","presetNewer",
                    "presetExport","presetImport","presetExported","presetImported","presetImportRefused","presetFilter","presetBadFormat","presetBadName","presetBadEmpty"})
                Check(l.T(key).Length > 0);
            Check(l.T("presetReplace","4K RT").Contains("4K RT") && l.T("presetDeleteAsk","4K RT").Contains("4K RT") && l.T("presetsFull","50").Contains("50"));
            Check(l.T("presetBadKey","evil").Contains("evil") && l.T("presetBadValue","render_scale").Contains("render_scale"));
        }
        Console.WriteLine("presets: names, save without the file's own fields, list, save over, load exactly, newer refused, delete, words");
    }
    static void ReportFilesChecks(string home) {
        var lines = new StringBuilder();
        for (int i = 0; lines.Length < Diagnostics.StartMost + Diagnostics.TailMost + 200000; i++)
            lines.Append("line ").Append(i.ToString(System.Globalization.CultureInfo.InvariantCulture)).Append(" of the log\n");
        byte[] all = Encoding.UTF8.GetBytes(lines.ToString());
        byte[] first = Diagnostics.Start(new MemoryStream(all)), end = Diagnostics.Tail(new MemoryStream(all),all.Length);
        string start = Encoding.UTF8.GetString(first), tail = Encoding.UTF8.GetString(end);
        Check(first.Length <= Diagnostics.StartMost && first.Length > Diagnostics.StartMost - 100 && start.StartsWith("line 0 of the log\n") && start.EndsWith(" of the log\n"));
        Check(end.Length <= Diagnostics.TailMost && end.Length > Diagnostics.TailMost - 100 && tail.StartsWith("line ") && tail.EndsWith(" of the log\n"));
        Check(Diagnostics.Start(new MemoryStream(Encoding.UTF8.GetBytes(new string('a',Diagnostics.StartMost + 1) + "\nb\n"))).Length == 0);
        string user = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        var privacy = new DiagnosticPrivacy(user,Environment.UserName,Environment.MachineName);
        Func<string,string> keep = log => {
            byte[] bytes = Encoding.UTF8.GetBytes(log);
            return Encoding.UTF8.GetString(Diagnostics.Kept(new MemoryStream(bytes),bytes.Length,privacy,48 * 1024 * 1024,false));
        };
        Check(keep("one\ntwo\n") == "one\ntwo\n");
        string gap = Diagnostics.Missing(all.Length - first.Length - end.Length);
        Check(gap.StartsWith("[" + (all.Length - first.Length - end.Length) + " bytes of this log are left out here") && keep(lines.ToString()) == start + gap + tail);
        string whole = lines.ToString(0,Diagnostics.StartMost + Diagnostics.TailMost - 1) + "\n";
        Check(keep(whole) == whole && Diagnostics.Kept(new MemoryStream(all),all.Length,privacy,Diagnostics.TailMost,false) == null);
        string secrets = "folder " + user + "\\Saved Games of " + Environment.UserName + " on " + Environment.MachineName + ", mail sample.person@example.org, from 192.0.2.17 and 2001:db8::17, "
            + "id 0a1b2c3d-1111-2222-3333-444455556666, token: sample-secret-word, C:\\Private Shelf\\Title\\save.dat\n";
        var hidden = new[]{ user,"sample.person","192.0.2.17","2001:db8","0a1b2c3d","sample-secret-word","Private Shelf" }
            .Concat(new[]{ Environment.UserName,Environment.MachineName }.Where(DiagnosticPrivacy.IsName)).ToList();
        Check(hidden.All(secrets.Contains));
        string beforeTheCut = secrets + lines.ToString(0,Diagnostics.StartMost - 2 * secrets.Length);
        string masked = keep(beforeTheCut.Substring(0,beforeTheCut.LastIndexOf('\n') + 1) + secrets + secrets + secrets + lines + secrets);
        Check(!hidden.Any(s => masked.IndexOf(s,StringComparison.OrdinalIgnoreCase) >= 0));
        Check(masked.Split('\n').Count(l => l.StartsWith("folder ") && l.EndsWith("save.dat")) == 3 && masked.Contains(" bytes of this log are left out here"));
        string where = Path.Combine(home,"report-files"); Directory.CreateDirectory(where);
        string logs = Path.Combine(where,"home"); Directory.CreateDirectory(logs);
        File.WriteAllBytes(Path.Combine(logs,"launcher.log"),all);
        File.WriteAllText(Path.Combine(logs,"precompile-engine.log"),"precompile done=10 total=10 failed=0\n");
        string game = Path.Combine(logs,"games","abc"); Directory.CreateDirectory(game);
        File.WriteAllText(Path.Combine(game,"graphics.json"),"{\"format\":\"coroq-graphics\"}");
        File.WriteAllText(Path.Combine(game,OverlayKey.FileName),"[mouse]\nenabled = true\n");
        string zip = Diagnostics.Write(logs,new Preferences(),Path.Combine(where,"out"),"system",privacy,48 * 1024 * 1024,null,
            "Warn  Virtual memory: Up to 24 GiB  · page file in " + user + "\n");
        using (var archive = new System.IO.Compression.ZipArchive(File.OpenRead(zip),System.IO.Compression.ZipArchiveMode.Read)) {
            var names = archive.Entries.Select(e => e.FullName).ToList();
            Check(names.Contains("config/pc-check.txt") && names.Contains("config/games/abc/" + OverlayKey.FileName) && names.Contains("logs/launcher.log") && names.Contains("logs/precompile-engine.log"));
            string checks; using (var r = new StreamReader(archive.GetEntry("config/pc-check.txt").Open())) checks = r.ReadToEnd();
            Check(!String.IsNullOrEmpty(user) && checks.IndexOf(user,StringComparison.OrdinalIgnoreCase) < 0 && checks.Contains("Virtual memory"));
            string log; using (var r = new StreamReader(archive.GetEntry("logs/launcher.log").Open())) log = r.ReadToEnd();
            Check(log == start + gap + tail);
            string readme; using (var r = new StreamReader(archive.GetEntry("README.txt").Open())) readme = r.ReadToEnd();
            Check(readme.Contains("the start and the end of " + all.Length.ToString(System.Globalization.CultureInfo.InvariantCulture)));
        }
        Console.WriteLine("reportFiles: a long log's start and end with what is missing between them, the PC check and the game's overlay.toml in the report, names masked");
    }
    static void ScreenOfferChecks() {
        var g = GraphicsSettings.Defaults(); g.Resolution = null; OutputShapes.SetShape(g,"16:9");
        Check(Shell.FitOffer(g,"series-x",2560,1440) == null && Shell.FitOffer(g,"series-x",3840,2160) == null && Shell.FitOffer(g,"series-x",1920,1080) == null);
        Check(Shell.FitOffer(g,"series-s",1920,1080) == null && Shell.FitOffer(g,"series-s",1600,900) == null);
        OutputShapes.SetShape(g,"21:9"); Check(Shell.FitOffer(g,"series-x",2560,1080) == null);
        Console.WriteLine("screenOffer: nothing offered for an output left unchosen (the engine fits it to the screen), a shape chosen included");
    }
    static void ScreenFitChecks() {
        Func<int[],int,int,bool> eq = (s,w,h) => s != null && s[0] == w && s[1] == h;
        Check(eq(OutputShapes.ScreenFit("series-x",2560,1440),2560,1440) && eq(OutputShapes.ScreenFit("series-x",3440,1440),2560,1440)
            && eq(OutputShapes.ScreenFit("series-x",1920,1080),1920,1080) && eq(OutputShapes.ScreenFit("series-x",1366,768),1280,720));
        bool most1440 = OutputShapes.DefaultLinesWanted();
        Check(eq(OutputShapes.ScreenFit("series-x",3840,2160),most1440 ? 2560 : 3840,most1440 ? 1440 : 2160)
            && eq(OutputShapes.ScreenFit("series-x",5120,2880),most1440 ? 2560 : 3840,most1440 ? 1440 : 2160));
        WithFeatureOff(OutputShapes.DefaultLinesVariable,() => Check(eq(OutputShapes.ScreenFit("series-x",3840,2160),3840,2160)
            && eq(OutputShapes.ScreenFit("series-x",2560,1440),2560,1440) && eq(OutputShapes.ScreenFit("series-s",3840,2160),1920,1080)));
        Check(eq(OutputShapes.ScreenFit("series-s",2560,1440),1920,1080) && eq(OutputShapes.ScreenFit("series-s",1920,1080),1920,1080)
            && eq(OutputShapes.ScreenFit("series-s",1280,720),1280,720));
        Check(eq(OutputShapes.ScreenFit("series-x",0,0),3840,2160) && eq(OutputShapes.ScreenFit("series-s",0,1080),1920,1080));
        bool had = OutputShapes.Verified.Remove("series-x 2560x1440");
        try { Check(eq(OutputShapes.ScreenFit("series-x",2560,1440),1920,1080)); }
        finally { if (had) OutputShapes.Verified.Add("series-x 2560x1440"); }
        var g = GraphicsSettings.Defaults(); OutputShapes.SetShape(g,"16:9");
        Check(g.Resolution == null && eq(OutputShapes.OutputOf(g,"series-x",2560,1440),2560,1440) && eq(OutputShapes.OutputOf(g,"series-s",2560,1440),1920,1080)
            && eq(OutputShapes.OutputOf(g,"series-x",3840,2160),most1440 ? 2560 : 3840,most1440 ? 1440 : 2160) && eq(OutputShapes.OutputOf(g,"series-x",0,0),3840,2160));
        Check(Shell.FitOffer(g,"series-x",2560,1440) == null);
        g.Resolution = "3840x2160"; Check(eq(OutputShapes.OutputOf(g,"series-x",2560,1440),3840,2160));
        var recommended = new Tuning { Console = "series-s" }; recommended.FitOutput(2560,1440);
        Check(recommended.Resolution == "2560x1440");
        Console.WriteLine("screenFit: none chosen, the largest proven size within the screen and 1440 lines, never over the console's own, as the engine; nothing offered at Play");
    }
    static void RebarProbeChecks() {
        Func<long,long,byte[]> memory = (local,visible) => {
            var m = new byte[520];
            Action<int,uint> u32 = (at,v) => BitConverter.GetBytes(v).CopyTo(m,at);
            Action<int,long> u64 = (at,v) => BitConverter.GetBytes(v).CopyTo(m,at);
            u32(0,3);
            u32(4,1); u32(8,0);
            u32(12,6); u32(16,1);
            u32(20,7); u32(24,visible == local ? 0u : 2u);
            u32(260,3);
            u64(264,local); u64(280,32L << 30); u64(296,visible);
            return m;
        };
        Check(RebarProbe.Visible(memory(16L << 30,256L << 20)) == 256L << 20 && RebarProbe.On(256L << 20) == false);
        Check(RebarProbe.Visible(memory(16L << 30,16L << 30)) == 16L << 30 && RebarProbe.On(16L << 30) == true && RebarProbe.On(null) == null);
        var found = RebarProbe.Parse("4318 9988 17163091968\r\n4098 29695 268435456\nnot a line\n");
        Check(found.Count == 2 && found[(4318L << 32) | 9988] == 17163091968L && found[(4098L << 32) | 29695] == 268435456L);
        foreach (string code in Locale.Codes) Check(new Locale(code).T("adviceRebarUnknown").Length > 0);
        Console.WriteLine("rebarProbe: Resizable BAR from the card's CPU-visible memory, the probe's lines read");
    }
    static void CacheOldChecks() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("cache old: " + what); };
        string root = Files.Unique(Path.GetTempPath()), cache = Path.Combine(root,"cache");
        Action<string[],string> put = (parts,text) => {
            string file = Path.Combine(new[]{ cache }.Concat(parts).ToArray());
            Directory.CreateDirectory(Path.GetDirectoryName(file)); File.WriteAllText(file,text);
        };
        Func<string[],bool> has = parts => File.Exists(Path.Combine(new[]{ cache }.Concat(parts).ToArray()));
        Directory.CreateDirectory(root);
        try {
            need(!CacheKeeper.Note(cache,null) && !CacheKeeper.Note(null,"k1") && !Directory.Exists(cache),"no key, nothing written");
            put(new[]{"shared","shaders","ab","t1"},"translation");
            put(new[]{"shared","blobs","cd","b1"},"blob");
            put(new[]{"series-x","pipelines","series-x","created-pipelines.bin"},"records");
            Func<bool> whole = () => has(new[]{"shared","shaders","ab","t1"}) && has(new[]{"shared","blobs","cd","b1"}) && has(new[]{"series-x","pipelines","series-x","created-pipelines.bin"});
            need(CacheKeeper.Recorded(cache) == null && CacheKeeper.Note(cache,"k1") && CacheKeeper.Recorded(cache) == "k1" && !CacheKeeper.Note(cache,"k1"),"the key recorded once");
            need(CacheKeeper.Note(cache,"k2") && CacheKeeper.Recorded(cache) == "k2" && whole() && !Directory.Exists(Path.Combine(cache,CacheKeeper.OldFolder)),"another key: the cache stays in place");
            need(!CacheKeeper.Note(cache,null) && CacheKeeper.Recorded(cache) == "k2","a version without a key leaves the record");
            need(CacheKeeper.Old(cache).Count == 0 && CacheKeeper.OldSize(cache) == 0,"nothing set aside");
            put(new[]{"old","20261208-200000","shared-shaders","ab","t0"},"translation");
            put(new[]{"old","20261208-200000",CacheKeeper.KeyFile},"k0\n");
            put(new[]{"old","20261207-200000","shaders","earlier-layout"},"earlier");
            put(new[]{"old","mine","notes"},"the player's");
            put(new[]{"old","20261209-200000","notes"},"the player's");
            need(CacheKeeper.Old(cache).Count == 2 && CacheKeeper.OldSize(cache) == "translation".Length + "k0\n".Length + "earlier".Length,"what an earlier version set aside");
            CacheKeeper.DeleteOld(cache);
            need(CacheKeeper.Old(cache).Count == 0 && CacheKeeper.OldSize(cache) == 0 && has(new[]{"old","mine","notes"}) && has(new[]{"old","20261209-200000","notes"}) && whole(),
                "only what was set aside deleted");
            Directory.Delete(Path.Combine(cache,"old","mine"),true); Directory.Delete(Path.Combine(cache,"old","20261209-200000"),true);
            put(new[]{"old","20261208-200000","shared-blobs","cd","b0"},"blob");
            CacheKeeper.DeleteOld(cache);
            need(!Directory.Exists(Path.Combine(cache,CacheKeeper.OldFolder)) && whole(),"the empty folder goes too");
        } finally { try { Directory.Delete(root,true); } catch (IOException) {} catch (UnauthorizedAccessException) {} }
        Console.WriteLine("cacheOld: the shaders stay in place under a new key, its name recorded; what an earlier version set aside deleted, nothing else");
    }
    static void BudgetSteps() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("budget steps: " + what); };
        var stream = Preferences.StreamBudgets; var card = Preferences.CardBudgets;
        need(stream[0] == 0 && stream.Skip(1).SequenceEqual(Enumerable.Range(0,9).Select(i => 6000 - 500 * i)),"streamed data: 6000 to 2000 by 500");
        need(card[0] == 0 && card.Skip(1).SequenceEqual(Enumerable.Range(0,13).Select(i => 16384 - 1024 * i)),"card: 16 GB to 4 GB by 1 GB");
        need(new[]{6000,5000,4000,3000,2000}.All(stream.Contains) && new[]{12288,10240,8192,6144,4096}.All(card.Contains),"earlier steps kept");
        foreach (var t in new[]{ new Hardware { gpus = new[]{ new Gpu { name = "NVIDIA GeForce RTX 3060", vendor = 0x10de, vram = 6L << 30, upload_heap = true } }, physical = 6, logical = 12, ram = 16L << 30 },
                                 new Hardware { gpus = new[]{ new Gpu { name = "NVIDIA GeForce RTX 4070", vendor = 0x10de, vram = 12L << 30, upload_heap = true } }, physical = 8, logical = 16, ram = 32L << 30 } }
                     .Select(h => Tuning.For(h,true)))
            need(t != null && stream.Contains(t.StreamBudget) && card.Contains(t.CardBudget),"a tier's budgets offered");
        Console.WriteLine("budgetSteps: streamed data 6000 to 2000 MB by 500, card 16 to 4 GB by 1 GB, earlier steps kept");
    }
    static void CrashHintChecks() {
        var journal = new JournalSession();
        journal.Push("Anti-Lag 2: the driver offers it");
        var lost = new Shell.Crash { Cause = "device-removed" };
        lost.NoteAntiLag(journal);
        Check(lost.Hints.Count == 0);
        journal.Push("coroq-state anti-lag on");
        lost.NoteAntiLag(journal);
        Check(lost.Hints.SequenceEqual(new[]{"anti-lag"}));
        var other = new Shell.Crash { Cause = "crash" };
        other.NoteAntiLag(journal);
        Check(other.Hints.Count == 0);
        journal.Push("coroq-state anti-lag off");
        lost.Hints.Clear();
        lost.NoteAntiLag(journal);
        Check(lost.Hints.Count == 0);
        var crash = new Shell.Crash();
        Shell.ReadHead(crash,new StringReader("cause: device-removed\nsummary: device removed\nhint: nvidia-capture\nhint: NVIDIA-Capture\nhint: something-else\n\nhint: after\n"));
        Check(crash.Cause == "device-removed" && crash.Summary == "device removed" && crash.Hints.Count == 1 && crash.Hints[0] == "nvidia-capture");
        var memory = new Shell.Crash();
        Shell.ReadHead(memory,new StringReader("cause: out-of-memory\nsummary: memory\nhint: pagefile\nhint: pagefile\n"));
        Check(memory.Cause == "out-of-memory" && memory.Hints.SequenceEqual(new[]{"pagefile"}));
        var damaged = new Shell.Crash();
        Shell.ReadHead(damaged,new StringReader("cause: crash\ncode: 0xC0000374\nsummary: The game crashed: a heap corruption found in the engine.\nhint: heap-guard\n\nthread: 1\n"));
        Check(damaged.Hints.SequenceEqual(new[]{"heap-guard"}));
        var none = new Shell.Crash();
        Shell.ReadHead(none,new StringReader("cause: crash\nsummary: x\n"));
        Check(none.Hints.Count == 0);
        foreach (string code in Locale.Codes) {
            var locale = new Locale(code);
            foreach (string key in new[]{"crashHint_pagefile","crashHint_heap-guard","crashHint_anti-lag","antiLagAdvice","displayTearing","displayTearingHint"})
                Check(!String.IsNullOrWhiteSpace(locale.T(key)) && locale.T(key) != key);
            string words = locale.T("crashHint_nvidia-capture");
            Check(words.Contains("NVIDIA") && !words.Contains("Alt+Z") && !words.Contains("Instant Replay"));
        }
        Console.WriteLine("crashHint: nvidia-capture read from the report's head, unknown ones left, the neutral words in every language");
    }
    static void CrashFreezeChecks() {
        const string head = "cause: crash\ncode: 0xC0000005\nengine: coroq 0.3.1 e4925a6288be\nconsole: series-x\ntime: 2026-12-09T08:57:01Z\n"
            + "summary: The game crashed: an access violation in the game's code. Third-party modules in the game: shvi_core.dll, benchmark_flyover.asi and nvspcap64.dll.\n\n";
        const string body = "graphics card: NVIDIA GeForce RTX 4090, driver 617.14 (32.0.16.1714)\nthread: 42800 \"\"\n"
            + "third-party modules (3, a fault may be theirs): shvi_core.dll, benchmark_flyover.asi, nvspcap64.dll (overlay)\n"
            + "exception: 0xC0000005 (an access violation) at coroq-image-b99f876b74d4a77f.dll+0x2215c35\n  write at 0x0: nothing mapped there\n  parameters: 0x1 0x0\n"
            + "registers:\n  rip 0x7ffd1e355c35 rsp 0xabe914f810 rbp 0x0 rax 0x0 rbx 0x0\n"
            + "backtrace:\n  #0  coroq-image-b99f876b74d4a77f.dll+0x2215c35\n  #1  coroq-image-b99f876b74d4a77f.dll+0x2215eca\n  #2  KERNEL32.DLL+0x2dda7\n  #3  ntdll.dll+0xc9c6c\n\n";
        const string stall = "stall watch: stall: no frame begun for 20 s (frame 33593); the submitting thread is between submissions\n\n"
            + "last log lines (at most 200, oldest first):\n  2026-12-09T08:56:10.898501Z  INFO coroq_gpu::host: 36.7 fps\n";
        Func<string,Shell.Crash> read = text => { var c = new Shell.Crash(); Shell.ReadReport(c,new StringReader(text)); return c; };
        var frozen = read(head + body + stall);
        Check(frozen.Frozen && frozen.Cause == "crash" && frozen.Summary != null && frozen.ReasonKey == "reasonFrozen" && frozen.Explained == null && !frozen.Unsupported);
        Check(read(head + body.Replace("b99f876b74d4a77f","0A1B2C3D4E5F6789")).Frozen);
        Check(read(head + body.Replace("at coroq-image-b99f876b74d4a77f.dll+0x2215c35","at ntdll.dll+0x1234") + stall).Frozen);
        Check(!read(head + body.Replace("+0x2215c35","+0x4bb21e9") + stall).Frozen);
        Check(!read(head + body.Replace("+0x2215c35","+0x2215c351") + stall).Frozen);
        Check(!read(head + body.Replace("write at 0x0","read at 0x0") + stall).Frozen);
        Check(!read(head + body.Replace("write at 0x0:","write at 0x156:") + stall).Frozen);
        Check(!read(head + body.Replace("exception: 0xC0000005 (an access violation)","exception: 0xC000001D (an illegal instruction)") + stall).Frozen);
        Check(!read(head + body.Replace("coroq-image-b99f876b74d4a77f.dll","coroq-engine.exe") + stall).Frozen);
        var bare = read(head);
        Check(!bare.Frozen && bare.ReasonKey == "reasonCrash" && bare.Explained == bare.Summary && bare.Summary != null && bare.NoteKey == null);
        Check(!read(head + "\n" + stall).Frozen && !Shell.Crash.TitleWatchdog(new StringReader("")));
        Func<string[],List<Benchmark.Event>> events = said => said.Select(s => new Benchmark.Event { Kind = s.Split(' ')[0], Name = s.Split(' ')[1] }).ToList();
        Check(Shell.Crash.AtTeleport(events(new[]{ "pass 11", "finish flyover", "pass 12", "setup teleport" })));
        Check(!Shell.Crash.AtTeleport(events(new[]{ "pass 12", "setup teleport", "phase warmup" })) && !Shell.Crash.AtTeleport(events(new string[0])) && !Shell.Crash.AtTeleport(null));
        Check(frozen.NoteKey == null);
        frozen.BenchTeleport = true; Check(frozen.NoteKey == "crashBenchTeleport");
        bare.BenchTeleport = true; Check(bare.NoteKey == null);
        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            string why = l.T("reasonFrozen"), where = l.T("crashBenchTeleport");
            if (code == "zh-CN")
                Check(!why.Contains("30") && why.EndsWith("。") && where.Contains("基准测试") && where.EndsWith("。"));
            else Check(why.Length > 0 && Char.IsLower(why[0]) && why.EndsWith(".") && !why.Contains("30") && where.Length > 0 && Char.IsUpper(where[0]) && where.EndsWith("."));
        }
        Console.WriteLine("crashFreeze: the title's watchdog after a freeze read from the report's body (any image hash, no stall line needed), other faults left; its cause, the benchmark's teleport sentence");
    }
    static void DeviceRemovedChecks() {
        const string key = "reasonDeviceRemoved", alone = "reasonDeviceRemovedCode", words = "the graphics card crashed or its driver was reset";
        Func<string,int> fours = s => s.Split('4').Length - 1;
        Check(Journal.Reason(4) == key && Journal.ReasonFor(4,1) == key && Journal.ReasonOf("device-removed") == key);
        var code = new Shell.Crash { Code = 1, EngineCode = 4 };
        Check(code.ReasonKey == key && code.AloneKey == alone && code.Status == "4" && code.LineWords == words);
        var cause = new Shell.Crash { Code = 1 };
        Shell.ReadReport(cause,new StringReader("cause: device-removed\nsummary: device removed: the graphics card stopped answering (DXGI_ERROR_DEVICE_HUNG)\n\n"));
        Check(cause.Cause == "device-removed" && !cause.Frozen && cause.ReasonKey == key && cause.AloneKey == alone && cause.Explained == cause.Summary
            && cause.LineWords == words);
        var frozen = new Shell.Crash { Code = 1, EngineCode = 4 };
        Shell.ReadReport(frozen,new StringReader("cause: device-removed\nsummary: device removed\n\n"
            + "exception: 0xC0000005 (an access violation) at coroq-image-b99f876b74d4a77f.dll+0x2215c35\n  write at 0x0: nothing mapped there\n"));
        Check(frozen.Frozen && frozen.ReasonKey == "reasonFrozen" && frozen.AloneKey == "reasonFrozen" && frozen.LineWords == new Locale("en").T("reasonFrozen").TrimEnd('.'));
        foreach (uint dxgi in new uint[]{ 0x887A0005, 0x887A0006, 0x887A0007, 0x887A0020 }) {
            Check(Journal.Reason(unchecked((int)dxgi)) == "reasonGpu");
            var raw = new Shell.Crash { Code = 1, EngineCode = unchecked((int)dxgi) };
            Check(raw.ReasonKey == "reasonGpu" && raw.AloneKey == "reasonGpu" && raw.Status == "0x" + dxgi.ToString("X8",System.Globalization.CultureInfo.InvariantCulture)
                && raw.LineWords != null);
        }
        var other = new Shell.Crash { Code = 1, EngineCode = 3, Cause = "crash", Summary = "an access violation in the game's code" };
        Check(other.ReasonKey == "reasonCrash" && other.AloneKey == "reasonCrash" && other.LineWords == other.Summary);
        Check(new Shell.Crash { Code = 1, EngineCode = 77 }.LineWords == null && new Shell.Crash { Code = 1 }.LineWords == null);
        Check(fours("Crashed (" + code.Status + ": " + code.LineWords + ")") == 1);
        foreach (string lang in Locale.Codes) {
            var l = new Locale(lang);
            string plain = l.T(key), coded = l.T(alone), said = l.T(code.ReasonKey,code.Status).TrimEnd('.');
            bool chinese = lang == "zh-CN";
            string stop = chinese ? "。" : ".", open = chinese ? "（" : " (";
            Check(plain.Length > 0 && (chinese ? Char.IsLetter(plain[0]) : Char.IsLower(plain[0])) && plain.EndsWith(stop)
                && fours(plain) == 0 && !plain.Contains(chinese ? "（" : "(") && plain != l.T("reasonGpu"));
            Check(coded.EndsWith(stop) && fours(coded) == 1 && coded.StartsWith(plain.TrimEnd('.','。') + open,StringComparison.Ordinal));
            Check(fours(said) == 0);
            Check(fours(l.T("crashCopyLine","12 min",said)) == 0 && fours(l.T("crashCopyCode",code.Status)) == 1);
            Check(fours(l.T("journalStopped",code.Status) + "  ·  " + l.T(Journal.ReasonFor(code.EngineCode,code.Code),code.Status)) == 1);
            Check(fours(l.T("lastCrashStrip",l.T(code.AloneKey,code.Status).TrimEnd('.'))) == 1);
        }
        Console.WriteLine("deviceRemoved: the engine's code 4 and the report's cause device-removed said as a crash of the card or a reset of its driver, its code once in every line shown (with the sentence in the game's strip only), a freeze kept, DXGI's own codes as before, every language");
    }
    static void BenchStandardChecks() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("benchStandard: " + what); };
        var rtx = new Gpu { name = "NVIDIA GeForce RTX 4070", vendor = 0x10de, dxr = 11 };
        var gtx = new Gpu { name = "NVIDIA GeForce GTX 1660", vendor = 0x10de, dxr = 0 };
        var amd = new Gpu { name = "AMD Radeon RX 7800 XT", vendor = 0x1002, dxr = 11 };
        var g = GraphicsSettings.Defaults(); g.Reflex = "on"; g.FrameGeneration = "2x"; g.Resolution = "1920x1080"; g.MenuFrameRate = "60";
        BenchStandard.ApplyTo(g,"gpu",rtx,true);
        need(g.Resolution == "3840x2160" && g.Upscaler == "off" && g.RayTracingMode == "dxr" && g.FrameGeneration == "off" && g.Cap == 0 && g.TitleFrameRate == null
            && g.Reflex == "off" && g.ConsoleRequest == null && g.TextureDetail == 0,"the card's: native 4K, ray tracing, no generation, no cap");
        g = GraphicsSettings.Defaults(); BenchStandard.ApplyTo(g,"gpu",gtx,true);
        need(g.RayTracingMode == "off","a card without DXR: ray tracing off");
        g = GraphicsSettings.Defaults(); BenchStandard.ApplyTo(g,"gpu",new Gpu { name = "NVIDIA GeForce GTX 1660 Ti", vendor = 0x10de, dxr = 11 },true);
        need(g.RayTracingMode == "off","a GTX whose driver runs DXR: ray tracing off");
        g = GraphicsSettings.Defaults(); BenchStandard.ApplyTo(g,"cpu",rtx,true);
        need(g.Resolution == "1280x720" && g.Upscaler == "dlss" && g.DlssMode == "performance" && g.RayTracingMode == "off" && g.Cap == 0 && g.FrameGeneration == "off",
            "the processor's: 720p, DLSS Performance, no ray tracing, no cap");
        g = GraphicsSettings.Defaults(); BenchStandard.ApplyTo(g,"cpu",amd,true);
        need(g.Upscaler == "fsr","the processor's on AMD: FSR");
        if (BenchStandard.Shape169()) {
            foreach (string shape in new[]{"screen","16:10","21:9","32:9"}) {
                g = GraphicsSettings.Defaults(); OutputShapes.SetShape(g,shape); OutputShapes.SetSize(g,new[]{3440,1440});
                BenchStandard.ApplyTo(g,"cpu",rtx,true);
                need(OutputShapes.ShapeOf(g) == "16:9","the processor's: the 16:9 shape over " + shape);
                var output = OutputShapes.OutputOf(g,"series-x",3440,1440);
                need(output[0] == 1280 && output[1] == 720,"the processor's: 1280x720 on a 3440x1440 monitor with " + shape);
                g = GraphicsSettings.Defaults(); OutputShapes.SetShape(g,shape); OutputShapes.SetSize(g,new[]{5120,1440});
                BenchStandard.ApplyTo(g,"gpu",rtx,true);
                output = OutputShapes.OutputOf(g,"series-x",5120,1440);
                need(output[0] == 3840 && output[1] == 2160,"the card's: 3840x2160 on a 5120x1440 monitor with " + shape);
            }
        }
        foreach (string mode in BenchStandard.Modes) {
            g = GraphicsSettings.Defaults(); g.SetSwitch(SwitchKeys.MiddleImage,"on"); g.RayReconstruction = true; g.RayRegeneration = true;
            BenchStandard.ApplyTo(g,mode,rtx,true);
            need(g.SwitchWord(SwitchKeys.MiddleImage) == "off" && !g.RayReconstruction && !g.RayRegeneration,mode + ": the extra rendered frames and the ray denoisers off");
        }
        g = GraphicsSettings.Defaults(); BenchStandard.ApplyTo(g,"cpu",amd,false);
        need(g.Upscaler == "off","without FSR in the package: no upscaler");
        need(BenchStandard.Valid("gpu") && BenchStandard.Valid("cpu") && !BenchStandard.Valid(null) && !BenchStandard.Valid("player") && BenchStandard.Console == "series-x","the modes");
        string root = Files.Unique(Path.GetTempPath()), home = Path.Combine(root,"home"), run = Path.Combine(root,"run");
        Directory.CreateDirectory(home);
        try {
            var mine = GraphicsSettings.Defaults(); mine.Resolution = "2560x1440"; mine.Upscaler = "dlss"; mine.SetSwitch(SwitchKeys.MiddleImage,"on"); mine.RayReconstruction = true;
            mine.TextureBudget = GraphicsSettings.TextureBudgets[1]; mine.CpuPlacement = GraphicsSettings.CpuPlacements[1]; mine.PipelineWorkers = 2; mine.AliasShare = "off"; mine.Anisotropy = GraphicsSettings.Anisotropies[1];
            mine.SetHdr("on"); mine.AllowTearing(false); mine.SetDisplay("mode","windowed"); mine.SetDisplay("monitor",2); mine.SetAudio("volume",20); mine.Language = "fr";
            mine.Save(home,"launcher");
            string before = File.ReadAllText(GraphicsSettings.PathIn(home));
            string copy = BenchStandard.WriteGraphics(GraphicsSettings.PathIn(home),run,"gpu",rtx,true);
            var read = GraphicsSettings.LoadFile(copy);
            need(File.ReadAllText(GraphicsSettings.PathIn(home)) == before && read.Resolution == "3840x2160" && read.Upscaler == "off" && read.Cap == 0 && read.SwitchWord(SwitchKeys.MiddleImage) == "off" && !read.RayReconstruction,"a copy, the player's file untouched");
            var rest = GraphicsSettings.Defaults();
            need(read.TextureBudget == rest.TextureBudget && read.CpuPlacement == rest.CpuPlacement && read.PipelineWorkers == rest.PipelineWorkers && read.AliasShare == rest.AliasShare && read.Anisotropy == rest.Anisotropy
                && read.DisplayHdr == "off" && read.TearingAllowed && GraphicsSettings.DisplayModeShown(read.DisplayValue("mode") as string) == "borderless","what the test does not name: the defaults, not the player's");
            need(read.Language == "fr" && read.AudioVolume == 20 && read.DisplayNumber("monitor") == 2,"the language, the sound and the screen of this PC: kept");
            string bare = BenchStandard.WriteGraphics(GraphicsSettings.PathIn(Path.Combine(root,"nowhere")),Path.Combine(root,"bare"),"gpu",rtx,true);
            var first = GraphicsSettings.LoadFile(bare); first.Language = "fr"; first.SetAudio("volume",20); first.SetDisplay("monitor",2);
            Func<object,string> flat = null;
            flat = v => { var d = v as Dictionary<string,object>; return d == null ? Files.Json.Serialize(v) : "{" + String.Join(",",d.OrderBy(k => k.Key,StringComparer.Ordinal).Select(k => k.Key + "=" + flat(k.Value))) + "}"; };
            Func<GraphicsSettings,string[]> all = x => { var w = x.Written(); w.Remove("updated_at"); return w.Select(k => k.Key + "=" + flat(k.Value)).ToArray(); };
            string apart = String.Join(" ; ",all(first).Except(all(read)).Concat(all(read).Except(all(first)).Select(k => "or " + k)));
            need(apart.Length == 0,"two players, one test: " + apart);
            string saved = Environment.GetEnvironmentVariable(BenchStandard.DefaultsVariable);
            Environment.SetEnvironmentVariable(BenchStandard.DefaultsVariable,"0");
            try {
                var old = GraphicsSettings.LoadFile(BenchStandard.WriteGraphics(GraphicsSettings.PathIn(home),Path.Combine(root,"old"),"gpu",rtx,true));
                need(old.TextureBudget == mine.TextureBudget && old.PipelineWorkers == 2 && old.DisplayHdr == "on" && old.Resolution == "3840x2160" && old.Upscaler == "off","the switch: the player's file for the rest, as before");
            } finally { Environment.SetEnvironmentVariable(BenchStandard.DefaultsVariable,saved); }
            var lent = new Preferences { onboarded = true, console = "series-s", cardBudget = 4096 }; lent.PickStream(2000);
            var pc = new Hardware { gpus = new[]{ new Gpu { name = "NVIDIA GeForce RTX 4070", vendor = 0x10de, vram = 12L << 30, fl12 = true, sm66 = true, mesh = true, bindless = true, root11 = true, upload_heap = true, dxr = 11, probed = true, cpu_visible = 12L << 30 } },
                physical = 8, logical = 16, ram = 32L << 30, Build = "26100" };
            BenchStandard.ApplyTo(lent,pc);
            need(lent.streamBudget == Tuning.StreamFor(pc,"series-x") && lent.streamBudget == 5000 && lent.cardBudget == 0,"the memory given: the card's own, not the player's: " + lent.streamBudget);
            File.WriteAllText(Path.Combine(run,Benchmark.SettingsFile),"{\"standard\":\"gpu\",\"console\":\"series-x\"}");
            need(Benchmark.RecordedStandard(run) == "gpu" && Benchmark.RecordedConsole(run) == "series-x","recorded in the run's settings");
            File.WriteAllText(Path.Combine(run,Benchmark.SettingsFile),"{\"standard\":\"other\"}");
            need(Benchmark.RecordedStandard(run) == null && Benchmark.RecordedStandard(Path.Combine(root,"none")) == null,"another word or no file: none");
            string log = Path.Combine(root,"session.log");
            File.WriteAllText(log,"x\n2026-12-08T20:00:00Z INFO coroq: applied: output=3840x2160 render=3840x2160 upscaler=off mode=- rt=dxr frame_cap=unlocked fg=off console=series-x\n");
            var facts = SessionFacts.Read(log);
            need(facts.Applied != null && facts.Applied["frame_cap"] == "unlocked" && facts.Applied["output"] == "3840x2160" && facts.Applied["mode"] == "-" && facts.Applied.Count == 8,
                "the engine's applied line");
            var known = SessionFacts.AppliedOf("output=1280x720 hack=1 rt=off");
            need(known != null && known.Count == 2 && !known.ContainsKey("hack"),"only the known keys");
            var second = SessionFacts.AppliedOf("output=1280x720 render=640x368 upscaler=dlss mode=performance rt=off frame_cap=60 fg=3x console=series-s");
            need(second.Count == 8 && second["render"] == "640x368" && second["fg"] == "3x","the engine's second example");
            var odd = SessionFacts.AppliedOf("output=- upscaler=nis mode=ultra_performance rt=maybe frame_cap=fast console=xbox");
            need(odd.Count == 3 && odd["output"] == "-" && odd["upscaler"] == "nis" && !odd.ContainsKey("rt") && !odd.ContainsKey("frame_cap") && !odd.ContainsKey("console"),
                "values of another form left out");
        } finally { try { Directory.Delete(root,true); } catch (IOException) {} catch (UnauthorizedAccessException) {} }
        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            need(new[]{"benchModeHead","benchMode_player","benchMode_gpu","benchMode_cpu","benchModeHint_gpu","benchModeHint_cpu","benchModeRest"}.All(k => l.T(k).Length > 0),"the words in " + code);
        }
        Console.WriteLine("benchStandard: the card's and the processor's fixed settings, in a copy, recorded, the engine's applied line read");
    }
    static void PrepPartialState() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("prepPartialState: " + what); };
        string summary = "2026-12-08T20:58:59.661348Z  INFO coroq::precompile: precompile: summary: 6978 jobs, 3734 made, 3244 failed (shader container missing from created-shaders.bin: 3244; translation failed: 0; not made by the engine: 0; host refused the pipeline: 0; no receipt, blob not written or not stored: 0; not tried after the host device's removal: 0); made with no blob: 0 (a static sampler outside the table); 3244 retried on 4 threads, 0 recovered; 8 threads, 1010.9 s; done; warning lines: 1 logged, 0 past the first 2000 not logged";
        string second = "2026-12-08T20:58:59.659685Z  INFO coroq::precompile: precompile: second try on 4 threads: 3244 tried, 0 recovered, 3244 failed again, 0 not tried";
        var report = new PrecompileReport();
        report.Add(second); report.Add(summary);
        var last = new WarmupProgress { Done = 6978, Total = 6978, Failed = 0, Waiting = Precompile.WaitingOnly(summary) ?? 0 };
        report.Into(last);
        var result = Precompile.Outcome(0,null,last);
        var g = new GameEntry { path = @"C:\Games\title.exe", shaders = "needed" };
        Precompile.Record(g,result);
        need(g.shaders == "ready" && g.prepMissing == 3244 && g.prepFailed == 0 && g.prepared == 3734 && g.pipelines == 6978 && g.PartlyPrepared == !WarmRetry.Enabled,
            "deferred shaders: 3244 waiting, 3734 made (" + g.prepMissing + ", " + g.prepFailed + ", " + g.prepared + ")");
        need(!g.WorldSincePrep,"no world since: nothing offered");
        g.worldAt = g.prepAt + 60;
        need(g.WorldSincePrep,"a game reached the world since: the preparation offered again");
        var mixed = new PrecompileReport();
        mixed.Add("precompile: summary: 1000 jobs, 850 made, 150 failed (shader container missing from created-shaders.bin: 100; translation failed: 0; not made by the engine: 0; host refused the pipeline: 50; no receipt, blob not written or not stored: 0)");
        var mixedLast = new WarmupProgress { Done = 1000, Total = 1000, Failed = 50 };
        mixed.Into(mixedLast);
        var h = new GameEntry { path = @"C:\Games\other.exe", shaders = "needed" };
        try { Precompile.Record(h,Precompile.Outcome(0,null,mixedLast)); } catch (Problem) { need(false,"a clean exit with failures is no failure of the run"); }
        need(h.prepMissing == 100 && h.prepFailed == 50 && h.prepared == 850 && h.PartlyPrepared,"mixed: " + h.prepMissing + " waiting, " + h.prepFailed + " failed, " + h.prepared + " made");
        var clean = new WarmupProgress { Done = 5792, Total = 5792, Failed = 0 };
        var c = new GameEntry { path = @"C:\Games\clean.exe", shaders = "needed" };
        Precompile.Record(c,Precompile.Outcome(0,null,clean));
        need(c.shaders == "ready" && !c.PartlyPrepared && c.prepMissing == 0 && c.prepFailed == 0 && c.prepared == 5792,"a clean run: ready");
        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            need(l.T("shadersPartial").Length > 0 && l.T("prepWaitingWorld","3 244").Contains("3 244") && l.T("prepFailedLine","50").Contains("50"),"the words in " + code);
        }
        Console.WriteLine("prepPartialState: deferred shaders, other failures and preparation after world entry");
    }
    static void WindowsEventsChecks(string root) {
        var at = new DateTime(2026,12,8,19,48,35,DateTimeKind.Utc);
        string users = "C:" + Path.DirectorySeparatorChar + "Users" + Path.DirectorySeparatorChar;
        var privacy = new DiagnosticPrivacy(users + "SampleAccount","SampleAccount","SAMPLE-PC");
        Func<string,int,int,string,string,WindowsEvents.Event> ev = (provider,id,seconds,level,text) => new WindowsEvents.Event {
            Provider = provider, Id = id, Time = at.AddSeconds(seconds), Level = level, Text = text };
        Func<WindowsEvents.Event,string> header = e => WindowsEvents.Describe(new[]{ e },at,"test",privacy).Header;
        Func<string,bool> valid = t => System.Text.RegularExpressions.Regex.IsMatch(t,@"^[a-z][a-z0-9-]{0,31}\z");
        string xid13 = "\\Device\\Video3\r\nNVRM: Xid (PCI:0000:01:00): 13, pid=4242, name=coroq-cli.exe, Graphics SM Warp Exception on (GPC 1, TPC 0, SM 0): Out Of Range Address";
        Check(header(ev("nvlddmkm",13,-1,"error",xid13)) == "nvidia-xid-13");
        Check(header(ev("nvlddmkm",13,0,"error","\\Device\\Video3; NVRM: Xid (PCI:0000:2d:00): 31, pid=4242, name=coroq-cli.exe, Ch 0000003c, intr 10000000. "
            + "MMU Fault: ENGINE GRAPHICS GPCCLIENT_T1_0 faulted @ 0x7f_d1a20000. Fault is of type FAULT_PDE ACCESS_TYPE_READ")) == "nvidia-xid-31");
        Check(header(ev("nvlddmkm",79,0,"error","NVRM: Xid (0000:01:00): 79, pid='<unknown>', name=<unknown>, GPU has fallen off the bus.")) == "nvidia-xid-79");
        Check(header(ev("nvlddmkm",153,0,"error","\\Device\\Video3\nRestarting TDR occurred on GPUID:100")) == "nvidia-153");
        string lke141 = "Fault bucket LKD_0x141_Tdr:6_IMAGE_nvlddmkm.sys_3D, type 0\r\nEvent Name: LiveKernelEvent\r\nResponse: Not available\r\nCab Id: 0\r\n\r\n"
            + "Problem signature:\r\nP1: 141\r\nP2: ffffb20f5a6c3010\r\nP3: fffff80612a1e1c8\r\nP4: 0\r\nP5: 3f74\r\nP6: 10_0_26100\r\nP7: 0_0\r\nP8: 768_1\r\nP9: \r\nP10: \r\n\r\n"
            + "Attached files:\r\n" + users + "SampleAccount\\AppData\\Local\\CrashDumps\\probe.dmp\r\n" + users + "OtherAccount\\Documents\\notes.txt\r\non SAMPLE-PC\r\n";
        Check(WindowsEvents.KernelCode(lke141) == "141");
        Check(WindowsEvents.KernelCode("Récipient d’erreurs LKD_0x117_Tdr:6_IMAGE_amdkmdag.sys, type 0\r\nNom d’événement : LiveKernelEvent\r\nRéponse : Non disponible\r\n"
            + "ID de CAB : 0\r\n\r\nSignature du problème :\r\nP1 : 117\r\nP2 : ffffd60c1a2b3010\r\n") == "117");
        Check(WindowsEvents.KernelCode("0; 4294967295; LiveKernelEvent; Not available; 0; 117; ffffd60c1a2b3010; fffff8061a2b4c20; 0; 2ac0; 10_0_26100; 0_0; 768_1; ; ") == "117");
        Check(WindowsEvents.KernelCode("Event Name: LiveKernelEvent\nP1: 00000141") == "141" && WindowsEvents.KernelCode("bucket LKD_0x1A8_Tdr, LiveKernelEvent") == "1a8");
        Check(WindowsEvents.KernelCode("Event Name: APPCRASH") == null && header(ev("Windows Error Reporting",1001,0,"information","LiveKernelEvent")) == "lke");
        var sample = new List<WindowsEvents.Event> {
            ev("Windows Error Reporting",1001,5,"information",lke141),
            ev("Display",4101,2,"warning","Display driver nvlddmkm stopped responding and has successfully recovered."),
            ev("nvlddmkm",13,-1,"error",xid13),
            ev("Windows Error Reporting",1001,6,"information","Fault bucket , type 0\r\nEvent Name: APPCRASH\r\nP1: probe.exe") };
        var found = WindowsEvents.Describe(sample,at,"the newest crash report's time",privacy);
        Check(found.Text.StartsWith("summary: nvidia xid 13 at 19:48:34Z; display 4101 at 19:48:37Z; lke 141 at 19:48:40Z\n",StringComparison.Ordinal));
        Check(found.Header == "nvidia-xid-13,display-4101,lke-141" && found.Count == 3 && !found.Text.Contains("APPCRASH"));
        Check(found.Text.IndexOf("2026-12-08T19:48:34.000Z  nvlddmkm  13  error",StringComparison.Ordinal) < found.Text.IndexOf("2026-12-08T19:48:40.000Z  Windows Error Reporting  1001",StringComparison.Ordinal));
        Check(found.Text.Contains("window: 2026-12-08T19:38:35.000Z to 2026-12-08T19:50:35.000Z, around 2026-12-08T19:48:35.000Z"));
        Check(found.Text.Contains("%USERPROFILE%\\AppData\\Local\\CrashDumps\\probe.dmp") && found.Text.Contains("[folder]\\notes.txt") && found.Text.Contains("on [private]"));
        foreach (string secret in new[]{ "SampleAccount", "OtherAccount", "SAMPLE-PC" }) Check(found.Text.IndexOf(secret,StringComparison.OrdinalIgnoreCase) < 0);
        Func<string,string,string,string,string,object[]> logged = (name,app,seventh,eighth,ninth) => new object[]{ "1234567890", 5, name, "Not available", "0",
            app, "1.6.0.0", "6b2edca9", "nvwgf2umx.dll", "32.0.16.2147", "6a0c1d2e", seventh, eighth, ninth, "",
            "\n" + users + "SampleAccount\\AppData\\Local\\CrashDumps\\engine.dmp", users + "OtherAccount\\WER\\SAMPLE-PC", "", "0",
            "0f4c1b7e-5a7d-4f0e-9a52-2f6f1c7f3a10", "268435456", "d41d8cd98f00b204e9800998ecf8427e", "0" };
        string aborted = WindowsEvents.StopText(logged("BEX64",users + "SampleAccount\\coroq-engine.exe","0000000000fd8ab9","c0000409","0000000000000007"));
        Check(aborted == "event: BEX64\napp: coroq-engine.exe\nmodule: nvwgf2umx.dll 32.0.16.2147\noffset: 0xfd8ab9\nexception: 0xc0000409\nreason: 7 (the program ended itself)");
        string broke = WindowsEvents.StopText(logged("APPCRASH","coroq-engine-znver5.exe","c0000005","00000000000c56ca",""));
        Check(broke == "event: APPCRASH\napp: coroq-engine-znver5.exe\nmodule: nvwgf2umx.dll 32.0.16.2147\noffset: 0xc56ca\nexception: 0xc0000005");
        Check(WindowsEvents.StopText(logged("BEX64","coroq-engine.exe","1000","c0000005","0000000000000008")).EndsWith("\nexception: 0xc0000005\ndata: 0x8",StringComparison.Ordinal));
        Check(WindowsEvents.StopText(logged("BEX64","coroq-engine.exe","1000","c0000409","0000000000000063")).EndsWith("\nreason: 99",StringComparison.Ordinal));
        foreach (string other in new[]{ "LiveKernelEvent", "CLR20r3", "AppHangB1", "" }) Check(WindowsEvents.StopText(logged(other,"coroq-engine.exe","1000","c0000409","7")) == null);
        Check(WindowsEvents.StopText(logged("BEX64","coroq-engine.exe","1000","not a code","7")) == null && WindowsEvents.StopText(new object[]{ "0", 5, "BEX64" }) == null
            && WindowsEvents.StopText((IEnumerable<object>)null) == null);
        var stops = WindowsEvents.Describe(new[]{ ev("Windows Error Reporting",1001,2,"information",aborted), ev("Windows Error Reporting",1001,9,"information",aborted),
            ev("Windows Error Reporting",1001,3,"information",broke), ev("Windows Error Reporting",1001,5,"information",lke141),
            ev("Windows Error Reporting",1001,4,"information",WindowsEvents.StopText(logged("BEX64","probe.exe","1000","c0000409","7"))) },at,"test",privacy);
        Check(stops.Text.StartsWith("summary: stop 0xc0000409 reason 7 nvwgf2umx.dll at 19:48:37Z (x2); stop 0xc0000005 nvwgf2umx.dll at 19:48:38Z; lke 141 at 19:48:40Z\n",StringComparison.Ordinal));
        Check(stops.Count == 4 && stops.Header == "lke-141" && !stops.Text.Contains("probe.exe") && stops.Text.Contains("    reason: 7 (the program ended itself)\n"));
        foreach (string secret in new[]{ "SampleAccount", "OtherAccount", "SAMPLE-PC", "0f4c1b7e", "d41d8cd9", "engine.dmp" }) Check(stops.Text.IndexOf(secret,StringComparison.OrdinalIgnoreCase) < 0);
        var many = new List<WindowsEvents.Event>();
        for (int i = 1; i <= 12; i++) { many.Add(ev("amdkmdag",i,i,"error","amd " + i)); many.Add(ev("amdkmdag",i,i + 20,"error","again")); }
        many.Add(ev("Display",4101,1,"warning","reset")); many.Add(ev("Display",4101,3,"warning","reset"));
        var capped = WindowsEvents.Describe(many,at,"test",privacy);
        Check(capped.Tokens.Count == 8 && capped.Tokens.Distinct().Count() == 8 && capped.Tokens.All(valid) && capped.Tokens[0] == "amd-1" && capped.Tokens.Contains("display-4101"));
        Check(capped.Header.Split(',').Length == 8 && capped.Text.Contains("display 4101 at 19:48:36Z (x2)") && capped.Text.Contains("and 1 more"));
        Check(WindowsEvents.Header("nvidia-xid-13,Bad Token,display-4101,nvidia-xid-13,x\r\ny,9z,whea") == "nvidia-xid-13,display-4101,whea" && WindowsEvents.Header(",") == null);
        var flood = new List<WindowsEvents.Event>();
        for (int i = 0; i < 73; i++) flood.Add(ev("Microsoft-Windows-WHEA-Logger",17,-600 + i * 10,"warning","A corrected hardware error has occurred."));
        var fifty = WindowsEvents.Describe(flood,at,"test",privacy);
        int blocks = fifty.Text.Split('\n').Count(l => l.StartsWith("2026-12-08T",StringComparison.Ordinal));
        Check(fifty.Count == 50 && blocks == 50 && fifty.Text.Contains("events: 50 of 73, the nearest the moment") && fifty.Header == "whea"
            && fifty.Text.Contains("2026-12-08T19:48:35.000Z") && !fifty.Text.Contains("2026-12-08T19:38:35.000Z  Microsoft"));
        string stopped = WindowsEvents.PowerText("<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><EventData><Data Name='BugcheckCode'>278</Data>"
            + "<Data Name='BugcheckParameter1'>0xffffb20f5a6c3010</Data><Data Name='SleepInProgress'>0</Data><Data Name=\"PowerButtonTimestamp\">0</Data></EventData></Event>");
        Check(stopped == "the PC started again without a clean shutdown: BugcheckCode 278 (0x116), SleepInProgress 0, PowerButtonTimestamp 0");
        Check(WindowsEvents.PowerText("<Data Name='BugcheckCode'>0</Data>") == "the PC started again without a clean shutdown: BugcheckCode 0");
        Check(WindowsEvents.PowerText("<Event><EventData><Data Name='Other'>1</Data></EventData></Event>") == null && WindowsEvents.PowerText(null) == null);
        flood.Add(ev("Microsoft-Windows-Kernel-Power",41,280,"critical",stopped));
        flood.Add(ev("EventLog",6008,281,"error","The previous system shutdown at 19:48:36 was unexpected."));
        flood.Add(ev("Microsoft-Windows-WER-SystemErrorReporting",1001,20000,"error","The computer has rebooted from a bugcheck. The bugcheck was: 0x00000116."));
        var again = WindowsEvents.Describe(flood,at,"test",privacy);
        Check(again.Count == 50 && again.Text.Contains("events: 50 of 76, the nearest the moment") && again.Header == "whea");
        foreach (string kept in new[]{ "2026-12-08T19:53:15.000Z  Microsoft-Windows-Kernel-Power  41  critical\n    " + stopped, "2026-12-08T19:53:16.000Z  EventLog  6008  error", "0x00000116",
                "; microsoft-windows-kernel-power 41 at 19:53:15Z; eventlog 6008 at 19:53:16Z; microsoft-windows-wer-systemerrorreporting 1001 at 2026-12-09 01:21:55Z" })
            Check(again.Text.Contains(kept));
        string restarts = WindowsEvents.RestartsQuery(at);
        Check(restarts.Contains("EventID=41") && restarts.Contains("EventID=6008") && restarts.Contains("'2026-12-08T19:38:35.000Z'") && restarts.Contains("'2026-12-09T19:48:35.000Z'"));
        string longText = String.Join(" ",Enumerable.Repeat("élément",600));
        string cut = WindowsEvents.Text(longText,privacy);
        Check(Encoding.UTF8.GetByteCount(cut) <= WindowsEvents.TextMost && Encoding.UTF8.GetByteCount(cut) > WindowsEvents.TextMost - 40 && cut.EndsWith("élément [cut]",StringComparison.Ordinal));
        Check(WindowsEvents.Text("short\r\n\r\n  line two\u0007",privacy) == "short\n  line two" && WindowsEvents.Text("",privacy) == "(no text)");
        Check(WindowsEvents.Describe(new[]{ ev("nvlddmkm",13,0,"error",longText) },at,"test",privacy).Text.Contains("élément [cut]\n"));
        var unread = WindowsEvents.NotRead("access denied",at,"test");
        Check(unread.Text.StartsWith("windows events: not read (access denied)\n",StringComparison.Ordinal) && unread.Header == null);
        Check(WindowsEvents.Describe(new WindowsEvents.Event[0],at,"test",privacy).Text.StartsWith("summary: none\n",StringComparison.Ordinal));
        Check(WindowsEvents.CrashTime(new StringReader("cause: device lost\nsummary: x\ntime: 2026-12-08T19:48:35Z\n")) == at);
        Check(WindowsEvents.SessionEnd(new StringReader("2026-12-08T19:40:00Z Session started | profile=Automatic\n2026-12-08T19:48:36Z Session exit code -1073741819\n"))
            == at.AddSeconds(1));
        string home = Path.Combine(root,"winevents","home"), dest = Path.Combine(root,"winevents","out");
        Directory.CreateDirectory(home);
        File.WriteAllText(Path.Combine(home,"crash-20261207-100000.txt"),"cause: device lost\ntime: 2026-12-07T10:00:00Z\n\ndetail\n");
        File.WriteAllText(Path.Combine(home,"crash-20261208-194835.txt"),"cause: device lost\ntime: 2026-12-08T19:48:35Z\n\ndetail\n");
        File.WriteAllText(Path.Combine(home,"launcher.log"),"2026-12-08T20:05:00Z Session exit code 0\n");
        DateTime seen = DateTime.MinValue;
        Func<DateTime,string,DiagnosticPrivacy,WindowsEvents.Found> fake = (t,why,masks) => { seen = t; return WindowsEvents.Describe(sample,t,why,masks); };
        Func<string,Dictionary<string,string>> entries = path => {
            using (var archive = new ZipArchive(File.OpenRead(path),ZipArchiveMode.Read))
                return archive.Entries.ToDictionary(e => e.FullName,e => { using (var r = new StreamReader(e.Open())) return r.ReadToEnd(); });
        };
        var prefs = new Preferences { data = Path.Combine(root,"winevents","data"), cache = Path.Combine(root,"winevents","cache") };
        string gpu;
        var report = entries(Diagnostics.Write(home,prefs,dest,"system",privacy,4 << 20,null,null,fake,out gpu));
        Check(seen == at && gpu == "nvidia-xid-13,display-4101,lke-141" && report.ContainsKey(WindowsEvents.Entry)
            && report[WindowsEvents.Entry].StartsWith("summary: nvidia xid 13 at 19:48:34Z;",StringComparison.Ordinal) && report["README.txt"].Contains(WindowsEvents.Entry));
        var noCrash = new Diagnostics.Parts(); noCrash.Included.Remove("crash");
        Diagnostics.Write(home,prefs,dest,"system",privacy,4 << 20,noCrash,null,fake,out gpu);
        Check(seen == new DateTime(2026,12,8,20,5,0,DateTimeKind.Utc) && gpu != null);
        var noSystem = new Diagnostics.Parts(); noSystem.Included.Remove("system");
        seen = DateTime.MinValue;
        var left = entries(Diagnostics.Write(home,prefs,dest,"system",privacy,4 << 20,noSystem,null,fake,out gpu));
        Check(gpu == null && seen == DateTime.MinValue && !left.ContainsKey(WindowsEvents.Entry) && left["README.txt"].Contains(WindowsEvents.Entry));
        string mark = Path.Combine(home,Shell.RunningMark), engineLog = Path.Combine(home,"engine.log"), own = Path.Combine(home,"crash-20261208-210030.txt");
        DateTime began = new DateTime(2026,12,8,20,59,0,DateTimeKind.Utc), froze = began.AddSeconds(95);
        Func<string> around = () => {
            string why;
            DateTime t = WindowsEvents.Moment(home,Directory.GetFiles(home,"crash-*.txt"),out why);
            return WindowsEvents.Iso(t) + " " + why;
        };
        bool runs = false;
        GpuMarkers.EngineProbe = () => runs;
        try {
            File.WriteAllText(engineLog,"the last line before the PC froze\n"); File.SetLastWriteTimeUtc(engineLog,froze);
            Check(around() == "2026-12-08T19:48:35.000Z the newest crash report's time");
            File.WriteAllText(mark,"unix time " + ((long)(began - new DateTime(1970,1,1,0,0,0,DateTimeKind.Utc)).TotalSeconds).ToString(CultureInfo.InvariantCulture) + ", process 12345, coroq 1.5.2\n");
            Check(WindowsEvents.Began(Shell.UnfinishedSession(home)) == began && WindowsEvents.Began("(empty)") == null && WindowsEvents.Began(null) == null);
            Check(around() == "2026-12-08T21:00:35.000Z engine.log's last write, in a session that did not end");
            runs = true;
            Check(around() == "2026-12-08T19:48:35.000Z the newest crash report's time");
            runs = false;
            string marked = File.ReadAllText(mark);
            File.WriteAllText(mark,"unix time " + ((long)(DateTime.UtcNow.AddHours(2) - new DateTime(1970,1,1,0,0,0,DateTimeKind.Utc)).TotalSeconds).ToString(CultureInfo.InvariantCulture) + ", process 12345, coroq 1.5.2\n");
            Check(around() == "2026-12-08T19:48:35.000Z the newest crash report's time");
            File.WriteAllText(mark,marked);
            File.AppendAllText(Path.Combine(home,"launcher.log"),"2026-12-08T21:00:33Z Session exit code 3\n");
            Check(around() == "2026-12-08T21:00:33.000Z the end of the last session in launcher.log");
            File.WriteAllText(own,"cause: device lost\ntime: 2026-12-08T21:00:30Z\n\ndetail\n");
            Check(around() == "2026-12-08T21:00:30.000Z the newest crash report's time");
            File.Delete(own); File.WriteAllText(Path.Combine(home,"launcher.log"),"2026-12-08T20:05:00Z Session exit code 0\n"); File.Delete(engineLog);
            Check(around() == "2026-12-08T20:59:00.000Z the start of a session that did not end");
        } finally { GpuMarkers.EngineProbe = null; }
        File.Delete(mark);
        const string burstSwitch = "COROQ_WINDOWS_141_BURST";
        string saved = Environment.GetEnvironmentVariable(burstSwitch);
        WindowsEvents.Found real;
        try {
            Environment.SetEnvironmentVariable(burstSwitch,"0");
            Check(!WindowsEvents.Read(DateTime.UtcNow,"now",privacy).Text.Contains("first 141 burst:"));
            Environment.SetEnvironmentVariable(burstSwitch,"1");
            real = WindowsEvents.Read(DateTime.UtcNow,"now",privacy);
            if (real.Text.StartsWith("summary: ",StringComparison.Ordinal) && !real.Text.Contains("system log: not read"))
                Check(real.Text.Contains("first 141 burst:") && !real.Text.Contains("System not read ("));
        } finally { Environment.SetEnvironmentVariable(burstSwitch,saved); }
        bool notRead = real.Text.StartsWith("windows events: not read (",StringComparison.Ordinal);
        Check(notRead ? real.Header == null && real.Tokens.Count == 0 : real.Text.StartsWith("summary: ",StringComparison.Ordinal));
        Check(real.Tokens.Count <= WindowsEvents.TokensMost && real.Tokens.All(valid) && real.Tokens.Distinct().Count() == real.Tokens.Count && real.Count <= WindowsEvents.Most);
        Console.WriteLine("windowsEvents: Xid, Display 4101 and LiveKernelEvent summed up and as 8 tokens at most, 50 events, 2 KB each, masked, "
            + "the restarts of the PC among them; around a session that did not end; this PC: "
            + real.Text.Split('\n')[0]);
    }
    static void StreamFloorChecks(string root,string home,Preferences p) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("stream floor: " + what); };
        const long M = 1L << 20, G = 1L << 30;
        Func<long,long,bool?,bool?,string,Hardware> pc = (cardBytes,ramBytes,bar,uploadHeaps,windows) => new Hardware {
            gpus = new[]{ new Gpu { name = "NVIDIA GeForce RTX 3070", vendor = 0x10de, vram = cardBytes, fl12 = true, uma = false, sm66 = true, mesh = true,
                bindless = true, root11 = true, upload_heap = uploadHeaps, dxr = 11, probed = true,
                cpu_visible = bar.HasValue ? (bar.Value ? cardBytes : 256 * M) : (long?)null } },
            physical = 8, logical = 16, ram = ramBytes, Build = windows };
        Func<Preferences> earlier = () => new Preferences { onboarded = true, console = "series-s", streamBudget = 2000 };

        var tester = pc(8017 * M,65345 * M,true,false,"26100");
        var t = Tuning.For(tester,false);
        need(t != null && t.Console == "series-s" && t.StreamBudget == 0 && !t.NoRebar,"the tester's PC: Series S, the game's own budget");
        need(Tuning.EarlierStream(tester).OrderBy(x => x).SequenceEqual(new[]{0,2000}),"the tester's PC: 2000 by the upload heaps, the game's own by the card");
        var stale = earlier();
        var said = Tuning.Settle(stale,tester);
        need(stale.streamBudget == 0 && stale.streamTuned == 0 && !stale.streamPicked && said.Count == 2,"the stale 2000 becomes the game's own: " + String.Join(" / ",said));
        need(Tuning.Settle(stale,tester).Count == 0 && stale.streamBudget == 0,"settled once");
        var heapsPc = pc(8017 * M,65345 * M,true,true,"26100");
        need(Tuning.EarlierStream(heapsPc).SequenceEqual(new[]{0}),"with the upload heaps: the game's own only");
        var own = earlier(); said = Tuning.Settle(own,heapsPc);
        need(own.streamPicked && !own.streamTuned.HasValue && own.streamBudget == 2000 && said.Count == 1,"a 2000 no table gave: the player's, kept for Series X");
        var blind = earlier();
        need(Tuning.Settle(blind,null).Count == 0 && blind.streamBudget == 2000 && !blind.streamTuned.HasValue && !blind.streamPicked,"hardware unknown: kept for later");
        var first = earlier(); first.onboarded = false;
        need(Tuning.Settle(first,tester).Count == 0 && first.streamBudget == 2000 && !first.streamTuned.HasValue && !first.streamPicked,"before the first start's settings: nothing");

        var six = Tuning.For(pc(6 * G,32 * G,true,true,"26100"),false);
        need(six.Console == "series-s" && six.StreamBudget == 3500,"a 6 GB card: 3500");
        var noBarPc = pc(8 * G,32 * G,false,false,"26100");
        var noBar = Tuning.For(noBarPc,false);
        need(noBar.NoRebar && noBar.Console == "series-s" && noBar.StreamBudget == 3500,"an 8 GB card without Resizable BAR: 3500, not 2000");
        var lowered = earlier(); Tuning.Settle(lowered,noBarPc);
        need(lowered.streamBudget == 3500 && lowered.streamTuned == 3500 && !lowered.streamPicked,"its earlier table's 2000: today's 3500, still the table's");
        foreach (var little in new[]{ pc(8 * G,12 * G,true,true,"26100"), pc(16 * G,8 * G,true,true,"26100") }) {
            var tuned = Tuning.For(little,false);
            need(tuned.Console == "series-s" && tuned.StreamBudget == 3500,"under 16 GB of memory: 3500, a " + Hardware.GiB(little.Preferred.vram) + " GB card");
        }
        foreach (long card in new long[]{ 4, 6, 8, 10, 12, 16, 24 })
            foreach (long memory in new long[]{ 8, 12, 16, 32, 64 })
                foreach (bool withBar in new[]{ true, false }) {
                    var tuned = Tuning.For(pc(card * G,memory * G,withBar,withBar,"26100"),false);
                    need(tuned.Console == "series-s" ? tuned.StreamBudget == 0 || tuned.StreamBudget >= 3500 : new[]{0,4000,5000}.Contains(tuned.StreamBudget),
                        "never under the floor: " + card + " GB card, " + memory + " GB, Resizable BAR " + withBar + ": " + tuned.Console + " " + tuned.StreamBudget);
                }
        var x16 = Tuning.For(pc(16 * G,32 * G,true,true,"26100"),false);
        var x12 = Tuning.For(pc(12 * G,32 * G,true,true,"26100"),false);
        var x12NoBar = Tuning.For(pc(12 * G,32 * G,false,false,"26100"),false);
        var s12 = Tuning.For(pc(12 * G,16 * G,true,true,"26100"),false);
        need(x16.Console == "series-x" && x16.StreamBudget == 0 && x12.Console == "series-x" && x12.StreamBudget == 5000 && x12NoBar.StreamBudget == 4000
            && s12.Console == "series-s" && s12.StreamBudget == 0,"Series X: the game's own, 5000, 4000 without Resizable BAR; Series S on 16 GB of memory");
        var keptX = new Preferences { onboarded = true, console = "series-x" }; keptX.TakeStream(5000);
        need(Tuning.Settle(keptX,pc(12 * G,16 * G,true,true,"26100")).Count == 0 && keptX.streamBudget == 5000 && Tuning.StreamFor(pc(12 * G,16 * G,true,true,"26100"),"series-s") == 0,
            "a stored Series X keeps its console's budget");
        need(Tuning.Floored(2500,"series-x") == 2500 && Tuning.Floored(2500,null) == 2500 && Tuning.Floored(0,"series-s") == 0
            && Tuning.Floored(2000,"series-s") == 3500 && Tuning.Floored(3500,"series-s") == 3500 && Tuning.Floored(4000,"series-s") == 4000,"a run's budget");
        var seriesX = new Preferences { onboarded = true, console = "series-x" }; seriesX.PickStream(2500);
        need(Tuning.Settle(seriesX,tester).Count == 0 && seriesX.streamBudget == 2500,"a Series X 2500 of the player's kept");

        foreach (int chosen in new[]{ 4000, 3500 }) {
            var picked = new Preferences { onboarded = true, console = "series-s" }; picked.PickStream(chosen);
            need(Tuning.Settle(picked,tester).Count == 0 && Tuning.Settle(picked,noBarPc).Count == 0 && picked.streamBudget == chosen && picked.streamPicked,
                "the player's " + chosen + " kept");
        }
        var gameOwn = new Preferences { onboarded = true, console = "series-s" }; gameOwn.PickStream(0);
        need(Tuning.Settle(gameOwn,pc(6 * G,32 * G,true,true,"26100")).Count == 0 && gameOwn.streamBudget == 0,"the player's game's own kept where the table says 3500");
        var low = new Preferences { onboarded = true, console = "series-s" }; low.PickStream(2500);
        said = Tuning.Settle(low,tester);
        need(low.streamBudget == 2500 && low.streamPicked && said.Count == 0 && Tuning.Floored(low.streamBudget,"series-s") == 3500,"the player's 2500 kept, 3500 in a Series S run");
        foreach (string console in new[]{"series-s","series-x"}) {
            var offered = Optimizer.Change("streamBudget",new Tuning { Console = console, StreamBudget = 3500 },GraphicsSettings.Defaults(),null,low,false);
            need(Equals(offered.Now,offered.Picked) == (console == "series-s"),"what Series S already gives is not proposed again: " + console + " " + offered.Now + ", " + offered.Picked);
        }
        var lowBlind = new Preferences { onboarded = true, console = "series-s" }; lowBlind.PickStream(2500);
        need(Tuning.Settle(lowBlind,null).Count == 0 && lowBlind.streamBudget == 2500,"kept with the hardware unknown");
        var lowTable = new Preferences { onboarded = true, console = "series-s" }; lowTable.TakeStream(2500);
        said = Tuning.Settle(lowTable,null);
        need(lowTable.streamBudget == 3500 && lowTable.streamTuned == 3500 && said.Count == 1 && said[0].Contains("2500 MB raised to 3500 MB"),"the table's 2500 raised to 3500");
        var listS = Tuning.StreamBudgetsFor("series-s");
        need(listS.Contains(0) && listS.Contains(3500) && !listS.Any(x => x > 0 && x < 3500)
            && listS.SequenceEqual(Preferences.StreamBudgets.Where(x => x == 0 || x >= 3500)),"the Series S list: the game's own, then 6000 to 3500");
        need(Tuning.StreamBudgetsFor("series-x").SequenceEqual(Preferences.StreamBudgets),"the Series X list: all of it");
        var switched = new Preferences { onboarded = true, console = "series-x" }; switched.PickStream(2000);
        need(Tuning.RaiseToFloor(switched) == null && switched.streamBudget == 2000,"Series X: nothing raised");
        switched.console = "series-s";
        need(Tuning.RaiseToFloor(switched) == null && switched.streamBudget == 2000 && switched.streamPicked,"Series S picked for new games: the player's value kept for Series X");

        var tableOwn = new Preferences { onboarded = true, console = "series-s" }; tableOwn.TakeStream(3500);
        var sixPc = pc(6 * G,32 * G,true,true,"26100");
        need(Tuning.Settle(tableOwn,sixPc).Count == 0 && tableOwn.streamBudget == 3500,"the table's 3500 on its card");
        said = Tuning.Settle(tableOwn,tester);
        need(tableOwn.streamBudget == 0 && tableOwn.streamTuned == 0 && !tableOwn.streamPicked && said.Count == 1,"a new card: today's table");
        tableOwn.streamBudget = 4500;
        need(Tuning.Settle(tableOwn,sixPc).Count == 1 && tableOwn.streamPicked && tableOwn.streamBudget == 4500,"changed outside the table: the player's");

        var optimized = new Preferences { onboarded = true, console = "series-s" }; optimized.PickStream(4000);
        var optGraphics = GraphicsSettings.Defaults(); var optGame = new GameEntry { console = "series-s" };
        var before = Optimizer.Remember(optGraphics,optGame,optimized);
        Optimizer.Apply(Optimizer.Diff(t,optGraphics,optGame,optimized,false).Where(c => c.Key == "streamBudget"),t,optGraphics,optGame,optimized,false);
        need(optimized.streamBudget == 0 && optimized.streamTuned == 0 && !optimized.streamPicked,"Optimize: the table's");
        Optimizer.Undo(before,optGraphics,optGame,optimized);
        need(optimized.streamBudget == 4000 && !optimized.streamTuned.HasValue && optimized.streamPicked,"Optimize undone: the player's again");

        var game = new Installation { Image = Path.Combine(root,"bin","sample.exe"), Root = root };
        p.console = "series-x"; p.PickStream(2500);
        var run = new System.Diagnostics.ProcessStartInfo { UseShellExecute = false };
        Product.Configure(run,game,p,new Locale("en"),true,null,"series-s");
        need(run.EnvironmentVariables["COROQ_STREAM_BUDGET_MB"] == "3500","a Series S game's run: 3500");
        Product.Configure(run,game,p,new Locale("en"),true,null,"series-x");
        need(run.EnvironmentVariables["COROQ_STREAM_BUDGET_MB"] == "2500","a Series X game's run: 2500");
        var typed = new Dictionary<string,string> { {"COROQ_STREAM_BUDGET_MB","3000"}, {"COROQ_CARD_BUDGET_MB","6000"}, {Mods.Variable,@"C:\my mods"}, {"COROQ_PIPELINE_SHARE","0"}, {"COROQ_CACHE_DIR",@"C:\my cache"} };
        string replaced = Product.Replaced(run,name => { string v; return typed.TryGetValue(name,out v) ? v : null; });
        need(replaced != null && replaced.Contains("COROQ_STREAM_BUDGET_MB now 2500") && replaced.Contains("COROQ_CARD_BUDGET_MB left out") && replaced.Contains(Mods.Variable + " left out")
            && replaced.Contains("COROQ_CACHE_DIR replaced") && !replaced.Contains("my mods") && !replaced.Contains("my cache") && !replaced.Contains("COROQ_PIPELINE_SHARE"),"the variables of this PC that the launcher replaces: " + replaced);
        need(Product.Replaced(run,name => null) == null,"none typed: nothing said");
        string followed = Path.GetDirectoryName(run.EnvironmentVariables["COROQ_CACHE_DIR"]);
        need(Product.Replaced(run,name => name == "COROQ_CACHE_DIR" ? followed : null) == null,"a shader folder of this PC the launcher follows: nothing said");
        p.PickStream(0); Product.Configure(run,game,p,new Locale("en"),true,null,"series-s");
        need(!run.EnvironmentVariables.ContainsKey("COROQ_STREAM_BUDGET_MB"),"the game's own: no budget given");

        p.TakeStream(3500); p.Write(home);
        var read = Preferences.Load(home);
        need(read.streamBudget == 3500 && read.streamTuned == 3500 && !read.streamPicked,"the table's, read again");
        read.PickStream(4000); read.Write(home); read = Preferences.Load(home);
        need(read.streamBudget == 4000 && read.streamPicked,"the player's, read again");
        string file = Path.Combine(home,"settings");
        var json = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(file));
        json.Remove("streamTuned"); json.Remove("streamPicked"); File.WriteAllText(file,Files.Json.Serialize(json));
        read = Preferences.Load(home);
        need(read.streamBudget == 4000 && !read.streamTuned.HasValue && !read.streamPicked,"settings from before test.30: no origin");
        Console.WriteLine("streamFloor: Series S never under 3500 MB (table, Options, run), the tester's stale 2000 the game's own again, the player's choice kept, Series X unchanged");
    }
    static void BrandMarksChecks() {
        Func<string,object,string> hardware = (name,vendor) => BrandMarks.HardwareBrand(name,vendor);
        Func<string,string> system = name => BrandMarks.OsBrand(name,false);
        Check(hardware("Some card",0x10de) == "nvidia" && hardware(null,"1002") == "amd" && hardware(null,"0x8086") == "intel");
        Check(hardware(null,"PCI\\VEN_10DE&DEV_2684") == "nvidia" && hardware(null,"0x10DE") == "nvidia" && hardware(null,0x1022) == "amd");
        Check(hardware("AMD Radeon RX 7800 XT",0x10de) == "nvidia");
        Check(hardware(null,"1234") == null);
        Check(hardware(null,"nvidia") == "nvidia" && hardware(null,"Advanced Micro Devices, Inc.") == "amd");
        Check(hardware("NVIDIA GeForce RTX 4090",null) == "nvidia" && hardware("GeForce RTX 3060",null) == "nvidia" && hardware("NVIDIA Quadro RTX 4000",null) == "nvidia");
        Check(hardware("AMD Radeon RX 6700 XT",null) == "amd" && hardware("Radeon RX 7800 XT",null) == "amd");
        Check(hardware("Intel(R) Arc(TM) B580 Graphics",null) == "intel" && hardware("Arc B580 Graphics",null) == "intel" && hardware("Intel(R) UHD Graphics 770",null) == "intel");
        Check(hardware("AMD Ryzen 9 7950X 16-Core Processor",null) == "amd" && hardware("Ryzen 7 9800X3D 8-Core Processor",null) == "amd");
        Check(hardware("Intel(R) Core(TM) i5-13600K",null) == "intel" && hardware("Core i7-12700K",null) == "intel" && hardware("Core Ultra 9 285K",null) == "intel");
        Check(hardware("16-Core Processor",null) == null && hardware("Microsoft Basic Render Driver",null) == null && hardware("",null) == null);
        Check(system("Windows 11 Pro") == "windows" && system("Microsoft Windows 10 Home") == "windows" && BrandMarks.OsBrand("Windows 10",true) == "linux");
        Check(system("SteamOS 3.6") == "linux" && system("Ubuntu 24.04") == "linux" && system("Linux 6.11") == "linux");
        Check(system("macOS 15") == null && system(null) == null && BrandMarks.OsBrand(null,true) == "linux");

        string json = BrandMarks.Resource();
        Check(json != null);
        var marks = BrandMarks.Read(json);
        Check(marks.Count == 5 && new[]{"windows","nvidia","amd","intel","linux"}.All(marks.ContainsKey));
        var black = System.Windows.Media.Brushes.Black; var grey = System.Windows.Media.Brushes.Gray;
        var mono = new System.Windows.Media.FontFamily("Consolas");
        foreach (var m in marks.Values) {
            Check(m.Box.Length == 4 && m.Height > 0 && m.Height <= 16);
            Check(!System.Text.RegularExpressions.Regex.IsMatch(m.Path,"fill=|#[0-9a-f]{3,6}",System.Text.RegularExpressions.RegexOptions.IgnoreCase));
            var bounds = m.Geometry.Bounds;
            Check(!bounds.IsEmpty && bounds.Left > -0.05 && bounds.Top > -0.05 && bounds.Right < m.Box[2] + 0.05 && bounds.Bottom < m.Box[3] + 0.05);
            Check(Math.Abs(m.HeightAt(BrandMarks.IconSize) - m.Height * 15 / 16) < 1e-9 && Math.Abs(m.WidthAt(15) / m.HeightAt(15) - m.Box[2] / m.Box[3]) < 1e-9);
            foreach (bool logo in new[]{ true, false }) {
                m.Logo = logo;
                var drawn = BrandMarks.Draw(m,black,grey,mono);
                if (logo) {
                    var box = drawn as BrandMarks.Logo;
                    Check(box != null && Math.Abs(box.Height - m.HeightAt(15)) < 1e-9 && Math.Abs(box.Width - m.WidthAt(15)) < 1e-9
                        && ((System.Windows.Shapes.Path)box.Child).Fill == black);
                } else {
                    var caps = drawn as BrandMarks.Caps;
                    Check(caps != null && caps.Text == m.Name.ToUpperInvariant() && caps.Em == 10 && caps.Ink == grey && caps.Face.Weight == System.Windows.FontWeight.FromOpenTypeWeight(600));
                    caps.Measure(new System.Windows.Size(Double.PositiveInfinity,Double.PositiveInfinity));
                    Check(caps.DesiredSize.Width > caps.Text.Length * 0.6 && caps.DesiredSize.Height > 0);
                }
                Check(System.Windows.Automation.AutomationProperties.GetName(drawn) == m.Name);
            }
        }
        Check(BrandMarks.Marks.Count == 5 && BrandMarks.Marks.Values.All(x => x.Logo));
        foreach (var pair in BrandMarks.Marks) Check(BrandMarks.Draw(pair.Key,black,grey,mono) is BrandMarks.Logo);
        Check(BrandMarks.Draw((string)null,black,grey,mono) == null && BrandMarks.Draw("other",black,grey,mono) == null);
        Func<string,string,bool,string> turn = (text,key,to) => System.Text.RegularExpressions.Regex.Replace(text,
            "(\"" + key + "\"\\s*:\\s*\\{[^{}]*?\"logo\"\\s*:\\s*)" + (to ? "false" : "true"),"${1}" + (to ? "true" : "false"));
        foreach (string brand in marks.Keys) {
            var turned = BrandMarks.Read(turn(json,brand,false));
            Check(turned.Count == 5 && !turned[brand].Logo && BrandMarks.Draw(turned[brand],black,grey,mono) is BrandMarks.Caps
                && turned.Where(p => p.Key != brand).All(p => p.Value.Logo && BrandMarks.Draw(p.Value,black,grey,mono) is BrandMarks.Logo));
            Check(BrandMarks.Read(turn(turn(json,brand,false),brand,true))[brand].Logo);
        }
        Check(BrandMarks.Read(null).Count == 0 && BrandMarks.Read("not json").Count == 0 && BrandMarks.Read("{\"marks\":{\"amd\":{\"name\":\"AMD\"}}}").Count == 0);

        Check(BrandMarks.Shown("AMD Ryzen 5 5600X","amd") == "Ryzen 5 5600X" && BrandMarks.Shown("NVIDIA GeForce RTX 5080","nvidia") == "GeForce RTX 5080");
        Check(BrandMarks.Shown("intel Core i5-12400F","intel") == "Core i5-12400F" && BrandMarks.Shown("Intel(R) Core(TM) i5-13600K","intel") == "Intel(R) Core(TM) i5-13600K");
        Check(BrandMarks.Shown("Windows 11 Pro","windows") == "Windows 11 Pro" && BrandMarks.Shown("AMD Ryzen 5","nvidia") == "AMD Ryzen 5"
            && BrandMarks.Shown("AMDX 1","amd") == "AMDX 1" && BrandMarks.Shown("Radeon RX 7800 XT",null) == "Radeon RX 7800 XT" && BrandMarks.Shown(null,"amd") == null);

        bool before = BrandMarks.OnLinux;
        try {
            var locale = new Locale("en");
            var machine = Hardware.Sample();
            machine.gpus[0].root11 = false;
            List<HardwareCheck> rows = null;
            Func<string,HardwareCheck> row = key => rows.Single(c => c.Key == key);
            Action read = delegate { rows = Requirements.Checks(machine,locale,new DateTime(2026,12,9),200L << 30,@"C:\cache",n => n.ToString(),@"C:\Program Files\Coroq\native\coroq-engine.exe"); };
            BrandMarks.OnLinux = false; read();
            Check(row("gpu").Brand == "nvidia" && row("gpu").Shown == "GeForce RTX 5080" && row("gpu").Value == "NVIDIA GeForce RTX 5080");
            Check(row("cpu").Brand == "amd" && row("cpu").Shown.StartsWith("Ryzen 9 7950X, ") && row("cpu").Value.StartsWith("AMD Ryzen 9 7950X, "));
            Check(row("windows").Brand == "windows" && row("windows").Shown == row("windows").Value && row("windows").Value.StartsWith("Windows 11 24H2"));
            Check(row("ram").Brand == null && row("disk").Brand == null && row("driver").Brand == null);
            BrandMarks.OnLinux = true; read();
            Check(row("windows").Brand == "linux" && row("windows").Value.StartsWith("Windows 11 24H2") && row("cpu").Brand == "amd");
            machine.gpus[0].root11 = true; read();
            Check(row("gpu").Brand == null);
        } finally { BrandMarks.OnLinux = before; }
        Console.WriteLine("brandMarks: the admin's rule case for case, " + String.Join(", ",BrandMarks.Marks.OrderBy(p => p.Key).Select(p => p.Key + " " + (p.Value.Logo ? "logo" : "text")))
            + ", this PC on Linux underneath: " + (before ? "yes" : "no"));
    }
    static void TaaRequiredChecks() {
        var g = GraphicsSettings.Defaults();
        var taa = GraphicsSettings.TitlePicture.First(t => t.Key == "taa").Value;
        Check(g.Upscaler == "dlss" && g.TaaHeld && g.TitleChoice("taa",taa) == null);
        g.SetTitleChoice("taa","0");
        Check(GraphicsSettings.TaaGiven(g.TitleChoice("taa",taa),g.TaaHeld) == "1" && g.TitleChoice("taa",taa) == "0");
        Check(GraphicsSettings.TaaGiven(null,true) == null && GraphicsSettings.TaaGiven("2",true) == "2" && GraphicsSettings.TaaGiven("1",true) == "1");
        foreach (string up in new[]{"fsr","xess"}) { g.Upscaler = up; Check(g.TaaHeld); }
        g.Upscaler = "off"; Check(!g.TaaHeld && GraphicsSettings.TaaGiven(g.TitleChoice("taa",taa),g.TaaHeld) == "0");
        foreach (string code in Locale.Codes) {
            string said = GameMenu.Text(code,"menu.taa.required");
            Check(!String.IsNullOrEmpty(said) && new[]{"DLSS","FSR","XeSS"}.All(said.Contains) && (code == "en" || said != GameMenu.Text("en","menu.taa.required")));
        }
        Console.WriteLine("taaRequired: the title's TAA held with DLSS, FSR or XeSS, free without, the reason in every language");
    }
    static void PrivacyWordsChecks() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("privacyAbout: " + what); };
        string e = ProblemNotes.EmailMask, l = ProblemNotes.LinkMask;
        need(e == "[e-mail]" && l == "[link]","the masks");
        var cases = new[]{
            new[]{ "write to sample.player+kv@example.com please", "write to " + e + " please" },
            new[]{ "mailto:Sample.Player@Example.org", e },
            new[]{ "a@b.co,c@d.io", e + "," + e },
            new[]{ "see http://example.com/a?b=1", "see " + l },
            new[]{ "see https://sub.example.net/path/page.html#top.", "see " + l + "." },
            new[]{ "www.example.com/clip, then it froze", l + ", then it froze" },
            new[]{ "the clip (https://example.com/watch?v=abc) froze", "the clip (" + l + ") froze" },
            new[]{ "« https://example.com/x »", "« " + l + " »" },
            new[]{ "HTTPS://EXAMPLE.COM/A and WWW.EXAMPLE.ORG", l + " and " + l },
            new[]{ "https://sample@example.com/x", l },
            new[]{ "Black zones at night, see https://example.com/v and write sample@example.com", "Black zones at night, see " + l + " and write " + e },
            new[]{ "FPS drops at 4K: 1% low 38 in 0.3.1-test.30, @handle, file x.dll", "FPS drops at 4K: 1% low 38 in 0.3.1-test.30, @handle, file x.dll" },
            new[]{ "", "" } };
        foreach (var c in cases) need(ProblemNotes.Mask(c[0]) == c[1],"masked: " + c[0] + " -> " + ProblemNotes.Mask(c[0]));
        need(ProblemNotes.Mask(null) == null,"no words");
        foreach (string code in Locale.Codes) {
            var t = new Locale(code,code);
            var anonymous = t.Strings.Where(s => new[]{ "anonym", "anonim", "an\u00F3nim", "an\u00F4nim", "\u0430\u043D\u043E\u043D\u0438\u043C" }
                .Any(w => s.Value.ToLowerInvariant().Contains(w))).Select(s => s.Key).ToList();
            need(anonymous.Count == 0,code + ": said anonymous (" + String.Join(", ",anonymous) + ")");
            var nothing = t.Strings.Where(s => new[]{ "nothing personal", "rien de personnel", "nada personal", "nichts persönlich", "niente di personale",
                "nulla di personale", "nada pessoal", "ничего личного",
                "личные данные не" }.Any(w => s.Value.ToLowerInvariant().Contains(w))).Select(s => s.Key).ToList();
            need(nothing.Count == 0,code + ": said nothing personal (" + String.Join(", ",nothing) + ")");
        }
        Console.WriteLine("privacyAbout: e-mails and links masked in the words (plain, mailto:, http, https, www., inside a sentence, none); the texts in 9 languages, never \"anonymous\" nor \"nothing personal\"");
    }
    static void PrivacyReportsChecks(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("privacyReports: " + what); };
        string profile = String.Join(Path.DirectorySeparatorChar.ToString(),"C:","Users","SampleAccount");
        string run = Path.Combine(root,"privacy-run"); Directory.CreateDirectory(run);
        BenchEnvironment.Save(run,0,0,new Guid("0f6c2a1e-3b4d-4e5f-8a9b-1c2d3e4f5a6b"),"other",120);
        string kept = File.ReadAllText(Path.Combine(run,BenchEnvironment.FileName));
        need(kept.Contains("\"other\"") && !kept.Contains("power_plan_name") && !kept.Contains("power_plan_guid"),"a plan of one's own by its kind only");
        BenchEnvironment.Save(run,0,0,BenchEnvironment.Plans[0].Value,BenchEnvironment.Plans[0].Key,120);
        need(File.ReadAllText(Path.Combine(run,BenchEnvironment.FileName)).Contains(BenchEnvironment.Plans[0].Value.ToString("D")),"Windows' own plan with its GUID");
        File.WriteAllText(Path.Combine(run,BenchEnvironment.FileName),"{\"format\":\"" + BenchEnvironment.Format + "\",\"version\":1,\"power_plan\":\"other\",\"power_plan_name\":\"SampleAccount's plan\",\"processes\":120}");
        var env30 = BenchEnvironment.Of(run,null);
        need(env30 != null && env30.Plan == "other" && !Files.Json.Serialize(env30.ToJson()).Contains("SampleAccount"),"an older run's plan name dropped");
        var old = BenchEnv.FromJson(new Dictionary<string,object> { {"power_plan","other"}, {"power_plan_name","SampleAccount's plan"} });
        need(old != null && old.Plan == "other" && !old.ToJson().ContainsKey("power_plan_name"),"an older results.json's plan name dropped");

        var words = new DiagnosticPrivacy(profile,"Pat","SAMPLE-PC");
        string line = words.Line("Engine patched tree, Pat's PC, Pat_2, PAT, Patrick, on SAMPLE-PC. SAMPLE-PCX");
        need(line == "Engine patched tree, %USERPROFILE%'s PC, %USERPROFILE%_2, %USERPROFILE%, Patrick, on [private]. SAMPLE-PCX","whole words: " + line);
        need(new DiagnosticPrivacy(null,"Zo\u00e9","host").Line("\u00e9 Zo\u00e9 \u00e9, Zo\u00e9a") == "\u00e9 %USERPROFILE% \u00e9, Zo\u00e9a","a name that is not ASCII");
        need(new DiagnosticPrivacy(null,"user","PC").Line("user settings for the PC user") == "user settings for the PC user","an everyday or short name stays");
        need(DiagnosticPrivacy.IsName("SampleAccount") && !DiagnosticPrivacy.IsName("Al") && !DiagnosticPrivacy.IsName("Admin") && !DiagnosticPrivacy.IsName(null),"what is a name");
        Console.WriteLine("privacyReports: the power plan by its kind; the names as whole words");
    }
    sealed class FakeClocks : GpuClocks {
        readonly Queue<int[]> values;
        internal int Closed;
        internal FakeClocks(params int[][] read) { values = new Queue<int[]>(read); }
        internal override bool Read(out int core,out int memory) {
            core = memory = 0;
            if (values.Count == 0) return false;
            var v = values.Dequeue(); core = v[0]; memory = v[1];
            return core > 0 || memory > 0;
        }
        public override void Dispose() { Closed++; }
    }
    static void BenchNoteChecks(string root,string home) {
        string runs = Path.Combine(root,"bench-note"); Directory.CreateDirectory(runs);
        Func<double,Benchmark.Stats> stats = fps => new Benchmark.Stats { Samples = 600, Fps = fps, P50 = 1000 / fps, P95 = 1100 / fps, P99 = 1250 / fps, Worst = 40, Low1 = fps * 0.8 };
        Func<double,Benchmark.Result> result = fps => { var r = new Benchmark.Result { Status = "complete", Overall = stats(fps), Measured = 1 }; r.Zones.Add(stats(fps)); r.Series.Add(null); return r; };
        string one = Path.Combine(runs,"20261209-200000"); Directory.CreateDirectory(one);
        Check(RunNote.Read(one) == null && RunNote.Home(one) == one);
        RunNote.Write(one,"  Core +150 MHz\r\nUndervolt 0.95 V \r\n\r\n");
        Check(RunNote.Read(one) == "Core +150 MHz\nUndervolt 0.95 V" && File.Exists(Path.Combine(one,RunNote.FileName)));
        RunNote.Write(one,"Core +150 MHz, memory +1000");
        Check(RunNote.Read(one) == "Core +150 MHz, memory +1000");
        Check(RunNote.Bound(new string('x',3000)).Length == RunNote.Most && RunNote.Bound("a\nb\n\nc\nd\ne\nf").Split('\n').Length == RunNote.Lines);
        string cut = RunNote.Bound(new string('x',RunNote.Most - 1) + "\uD83D\uDE00");
        Check(cut.Length == RunNote.Most - 1 && !Char.IsSurrogate(cut[cut.Length - 1]));
        Check(RunNote.Bound("a\u0007b\u202Ec") == "a b c" && RunNote.Bound(null) == "" && RunNote.OneLine("a\nb") == "a b");
        RunNote.Write(one,"  \n ");
        Check(RunNote.Read(one) == null && !File.Exists(Path.Combine(one,RunNote.FileName)));
        File.WriteAllText(Path.Combine(one,RunNote.FileName),"{\"format\":\"other\",\"text\":\"x\"}");
        Check(RunNote.Read(one) == null);
        RunNote.Write(one,"Core +150 MHz, memory +1000");
        Benchmark.Save(one,result(60));
        string series = Path.Combine(runs,"20261209-210000");
        Benchmark.SavePlan(series,Benchmark.Plan(false,3,Benchmark.Builtin),0,0,Benchmark.Builtin);
        string second = Benchmark.RoundFolder(series,2); Directory.CreateDirectory(second);
        RunNote.Write(series,"Process Lasso: the game on CPU Sets 0-7");
        var round = result(58); round.Round = 2; round.Rounds = 3;
        Benchmark.Save(second,round,null,series);
        string compare = Path.Combine(runs,"20261209-220000");
        var session = new BenchConfigs.Session { Folder = compare, Started = new DateTime(2026,12,9,22,0,0,DateTimeKind.Utc) };
        session.Configs.Add(new BenchConfig { Current = true }); session.Configs.Add(new BenchConfig { Mode = "performance" });
        BenchConfigs.Save(session);
        string first = BenchConfigs.ConfigFolder(compare,1); Directory.CreateDirectory(first);
        Benchmark.Save(first,result(55),null,null,BenchConfigs.Block(session,1));
        RunNote.Write(RunNote.Home(first),"Undervolt 0.95 V at 2700 MHz");
        Check(RunNote.Home(second) == series && RunNote.Home(series) == series && RunNote.Home(first) == compare && File.Exists(Path.Combine(compare,RunNote.FileName)));
        var oneRead = BenchHistory.Read(one); var secondRead = BenchHistory.Read(second); var firstRead = BenchHistory.Read(first);
        Check(oneRead.Note == "Core +150 MHz, memory +1000" && secondRead.Note == "Process Lasso: the game on CPU Sets 0-7" && secondRead.Series == "20261209-210000"
            && firstRead.Note == "Undervolt 0.95 V at 2700 MHz" && firstRead.Configs);
        RunNote.Write(RunNote.Home(second),"Process Lasso off");
        Check(BenchHistory.Read(Benchmark.RoundFolder(series,2)).Note == "Process Lasso off");
        Benchmark.Save(one,result(61));
        Check(BenchHistory.Read(one).Note == "Core +150 MHz, memory +1000" && !File.ReadAllText(Path.Combine(one,"results.json")).Contains("memory +1000"));

        string flown = Path.Combine(runs,"20261209-230000"); Directory.CreateDirectory(flown);
        Benchmark.SavePlan(flown,new List<BenchPass> { new BenchPass { Zone = 1, Warmup = true }, new BenchPass { Zone = 1, Round = 1 } },0,0,Benchmark.Builtin);
        var events = new StringBuilder();
        Action<string,string,long> ev = (kind,name,ns) => events.Append("{\"event\":\"" + kind + "\",\"name\":\"" + name + "\",\"qpc_ticks\":" + ns + ",\"qpc_hz\":1000000000}\n");
        ev("anchor","player",900); ev("pass","1",1000); ev("phase","flight",1500); ev("finish","flyover",2500);
        ev("pass","2",2600); ev("phase","flight",3000); ev("finish","flyover",5000); ev("finish","session",5100);
        File.WriteAllText(Path.Combine(flown,"scenario.jsonl"),events.ToString());
        var clocks = new FakeClocks(new[]{210,405}, new[]{1905,15001}, new[]{2700,15001}, new[]{2850,15001}, new[]{2790,14001}, new[]{1200,405});
        var gpu = new Gpu { name = "NVIDIA GeForce RTX 5080", vendor = 0x10DE, device = 0x2C02 };
        Gpu asked = null;
        BenchEnvironment.ClocksForTests = g => { asked = g; return clocks; };
        try {
            var opened = BenchEnvironment.Snapshot(flown,gpu);
            Check(opened == clocks && asked == gpu && File.Exists(Path.Combine(flown,BenchEnvironment.FileName)));
            string file = Path.Combine(flown,BenchEnvironment.ClocksFile);
            foreach (long at in new long[]{ 2000, 3500, 4000, 4500, 6000 }) Check(BenchEnvironment.Sample(file,clocks,at));
            Check(!BenchEnvironment.Sample(file,clocks,7000) && !BenchEnvironment.Sample(file,null,7000));
        } finally { BenchEnvironment.ClocksForTests = null; }
        var computed = Benchmark.Compute(flown);
        var e = computed.Environment;
        Check(e != null && e.IdleCore == 210 && e.IdleMemory == 405 && e.CoreMin == 2700 && e.CoreMedian == 2790 && e.CoreMax == 2850
            && e.MemoryMin == 14001 && e.MemoryMedian == 15001 && e.MemoryMax == 15001 && e.Samples == 3);
        Check(e.Plan == null || BenchEnvironment.Kind(e.Plan) == e.Plan);
        Check(e.Processes == null || e.Processes.Value > 0);
        Benchmark.Save(flown,computed);
        var saved = BenchHistory.Read(flown).Environment;
        var again = Benchmark.ResultOf(Benchmark.ReadJson(Path.Combine(flown,"results.json")),0,0).Environment;
        Check(saved != null && again != null && saved.CoreMedian == 2790 && saved.MemoryMin == 14001 && saved.IdleCore == 210 && saved.Samples == 3 && again.CoreMax == 2850);
        Check(BenchEnv.FromJson(new Dictionary<string,object> { {"gpu_idle_core_mhz",-5}, {"power_plan","turbo"}, {"processes","many"}, {"gpu_load_core_mhz",new Dictionary<string,object> { {"median",0} }} }) == null);
        var ultimate = new Guid("e9a42b02-d5df-448d-aa00-03f14749eb61");
        Func<Guid,string> windowsNames = g => g == ultimate ? "Performances optimales" : null;
        Check(BenchEnvironment.PlanOf(null,"x",windowsNames) == null && BenchEnvironment.PlanOf(new Guid("381b4222-f694-41f0-9685-ff5bb260df2e"),"Mine",windowsNames) == "balanced");
        Check(BenchEnvironment.PlanOf(Guid.NewGuid(),"Performances optimales",windowsNames) == "ultimate" && BenchEnvironment.PlanOf(Guid.NewGuid(),"Mon mode",windowsNames) == "other");

        Check(NvmlClocks.Open(new[]{ Path.Combine(root,"no-driver","nvml.dll"), "nvml.dll", null },0x2C02,"NVIDIA GeForce RTX 5080") == null);
        Check(BenchEnvironment.OpenClocks(new Gpu { name = "AMD Radeon RX 9070 XT", vendor = 0x1002 }) == null && BenchEnvironment.OpenClocks(null) == null);
        var driver = new Dictionary<int,ulong> { {WindowsClocks.EngineState,2409600000}, {WindowsClocks.CardState,2518000000} };
        int coreMhz, memoryMhz, closed = 0;
        var windows = new WindowsClocks(7,(adapter,kind,state) => {
            ulong hz;
            if (adapter != 7 || !driver.TryGetValue(kind,out hz)) return false;
            BitConverter.GetBytes(hz).CopyTo(state,8);
            return true;
        },adapter => closed++);
        Check(windows.Read(out coreMhz,out memoryMhz) && coreMhz == 2410 && memoryMhz == 2518);
        driver.Remove(WindowsClocks.EngineState);
        Check(windows.Read(out coreMhz,out memoryMhz) && coreMhz == 0 && memoryMhz == 2518);
        driver[WindowsClocks.CardState] = 0;
        Check(!windows.Read(out coreMhz,out memoryMhz));
        driver[WindowsClocks.CardState] = 2518000000; windows.Dispose(); windows.Dispose();
        Check(closed == 1 && !windows.Read(out coreMhz,out memoryMhz) && WindowsClocks.Open(new Gpu { name = "None", vendor = 0x1002, device = 0xFFFF }) == null);
        Check(NvmlClocks.SameName("NVIDIA  GeForce RTX 5080 ","nvidia geforce rtx 5080") && !NvmlClocks.SameName("","") && !NvmlClocks.SameName("RTX 5080","RTX 5070"));
        string bare = Path.Combine(runs,"20261209-233000"); Directory.CreateDirectory(bare);
        BenchEnvironment.ClocksForTests = g => null;
        try { Check(BenchEnvironment.Snapshot(bare,gpu) == null); } finally { BenchEnvironment.ClocksForTests = null; }
        var bareEnv = BenchEnvironment.Of(bare,new[]{ new KeyValuePair<long,long>(0,Int64.MaxValue) });
        Check(bareEnv == null || (!bareEnv.IdleCore.HasValue && !bareEnv.CoreMedian.HasValue && !bareEnv.ToJson().ContainsKey("gpu_idle_core_mhz")));
        string nothing = Path.Combine(runs,"20261209-234000"); Directory.CreateDirectory(nothing);
        Check(BenchEnvironment.Of(nothing,new[]{ new KeyValuePair<long,long>(0,Int64.MaxValue) }) == null);
        Benchmark.Save(nothing,result(50));
        Check(BenchHistory.Read(nothing).Environment == null && BenchHistory.Read(nothing).Complete && !File.ReadAllText(Path.Combine(nothing,"results.json")).Contains("\"environment\""));

        var shownRuns = new List<BenchRecord> { BenchHistory.Read(one), BenchHistory.Read(second), BenchHistory.Read(first) };
        var texts = Shell.BenchNoteTexts(home,shownRuns,BenchHistory.Read(nothing),BenchHistory.Read(one),saved,one);
        foreach (string kept in new[]{ "Core +150 MHz, memory +1000", "Process Lasso off", "Undervolt 0.95 V at 2700 MHz" }) Check(texts.Any(t => t.EndsWith(kept,StringComparison.Ordinal)));
        var en = new Locale("en","en");
        Check(texts.Contains(en.T("perfClock")) && texts.Contains("2.79 GHz"));
        Check(texts.Count(t => t.EndsWith("Core +150 MHz, memory +1000",StringComparison.Ordinal)) >= 3);
        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            foreach (string key in new[]{ "benchRunNote", "benchRunNoteHint", "benchRunNoteSaved", "perfClock", "benchEnvPlan", "benchEnvPlan_other" }.Concat(BenchEnvironment.Plans.Select(x => "benchEnvPlan_" + x.Key)))
                Check(l.T(key).Length > 0 && (code == "en" || key == "benchRunNote" || l.T(key) != en.T(key)));
        }
        Console.WriteLine("benchNote: the note kept, edited, bounded, one a session; the environment from its samples (a stand-in reader), none without NVML; "
            + "shown in the runs, the comparison, the run, the field; the words");
    }
    static void PrepBeforeGameChecks() {
        Check(Precompile.FirstState(true,false,false) == "recorded" && Precompile.FirstState(true,true,true) == "recorded");
        Check(Precompile.FirstState(false,true,false) == "beforeGame");
        Check(Precompile.FirstState(false,false,false) == "launchOnce" && Precompile.FirstState(false,true,true) == "launchOnce");
        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            Check(l.T("prepLaunchOnce").Length > 0 && !System.Text.RegularExpressions.Regex.IsMatch(l.T("prepLaunchOnce"),"[0-9]"));
        }
        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            Check(l.T("completeQueuedPlain","1,234").Contains("1,234") && l.T("completeLeftPlain","1,234").Contains("1,234"));
        }
        Console.WriteLine("prepBeforeGame: recorded, before a first game with the manifest, launch once without it or refused, texts, no duration unmeasured");
    }
    static void PrepLastChecks() {
        var tally = new PrecompileReport();
        string esc = ((char)27).ToString();
        tally.Add("2026-12-08T07:44:46.103498Z  INFO coroq::precompile: precompile: at most 8 threads make pipelines threads=8");
        tally.Add("2026-12-08T07:45:16.000000Z  INFO coroq_gpu::pipeline::offline: precompile: threads at work: 5 busy, 6 allowed (memory 6, launcher cap none, started 8), free memory 9123 MB");
        tally.Add(esc + "[2m2026-12-08T07:45:46.000000Z" + esc + "[0m  INFO coroq_gpu::pipeline::offline: precompile: threads at work: 3 busy, 4 allowed (memory 4, launcher cap 6, started 8), free memory 3100 MB");
        var run = new WarmupProgress { Done = 1200, Total = 1300, Listed = 5000 };
        tally.Into(run);
        Check(run.ThreadsBusyMost == 5 && run.ThreadsAllowed == 4 && run.ThreadsMemory == 4 && run.ThreadsCap == 6 && run.ThreadsStarted == 8 && run.FreeMbLeast == 3100L);
        var floored = new PrecompileReport();
        floored.Add("2026-12-08T18:15:00.000000Z  INFO coroq_gpu::pipeline::offline: precompile: threads at work: 1 busy, 4 allowed (memory 2, floor 4, launcher cap 8, started 31), free memory 4440 MB");
        var now25 = new WarmupProgress { Done = 177, Total = 6977 }; floored.Threads(now25);
        Check(now25.ThreadsAllowed == 4 && now25.ThreadsStarted == 31 && now25.ThreadsFloor == 4 && now25.ThreadsCap == 8 && !now25.MemoryBound);
        var ran25 = new WarmupProgress(); floored.Into(ran25);
        Check(ran25.ThreadsBusyMost == 1 && ran25.ThreadsMemory == 2 && ran25.FreeMbLeast == 4440L);
        var held = new PrecompileReport();
        held.Add("precompile: threads at work: 2 busy, 2 allowed (memory 2, floor none, launcher cap 8, started 16), free memory 1900 MB");
        var heldNow = new WarmupProgress(); held.Threads(heldNow);
        Check(heldNow.MemoryBound && heldNow.ThreadsFloor == null);
        var test24 = new WarmupProgress(); tally.Threads(test24);
        Check(test24.ThreadsAllowed == 4 && test24.ThreadsMemory == 4 && test24.ThreadsCap == 6 && test24.MemoryBound);
        var quiet = new WarmupProgress(); new PrecompileReport().Into(quiet);
        Check(quiet.ThreadsBusyMost == null && quiet.ThreadsAllowed == null && quiet.FreeMbLeast == null);
        var now = new DateTime(2026,12,10,9,0,0,DateTimeKind.Utc);
        var p = PrepLast.Of("essential","done",1300,run,0,241.96,null,now.AddDays(-2));
        Check(p.made == 1200 && p.asked == 1300 && p.before == 0 && p.seconds == 242.0 && p.console == "series-x" && p.day == "2026-12-08");
        var g = new GameEntry { path = "x", prepLast = p };
        var back = Files.Json.Deserialize<GameEntry>(Files.Json.Serialize(g));
        Check(back.prepLast != null && back.prepLast.made == 1200 && back.prepLast.threadsStarted == 8 && back.prepLast.freeMbLeast == 3100L && back.prepLast.day == "2026-12-08");
        Console.WriteLine("prepLast: the engine's threads from its lines, the run's record, kept with the game");
    }
    static void RecommendedOutputChecks() {
        Func<string,string,int,int,Tuning> fit = (console,up,w,h) => { var made = new Tuning { Console = console, Upscaler = up, DlssMode = "performance", FrameRate = "60", Reflex = "on" }; made.FitOutput(w,h); return made; };
        var x = fit("series-x","dlss",3440,1440);
        Check(x.Resolution == "2560x1440" && x.DlssMode == "quality");
        x = fit("series-x","dlss",3840,2160);
        Check(OutputShapes.DefaultLinesWanted() ? x.Resolution == "2560x1440" && x.DlssMode == "quality" : x.Resolution == "3840x2160" && x.DlssMode == "performance");
        WithFeatureOff(OutputShapes.DefaultLinesVariable,() => {
            var four = fit("series-x","dlss",3840,2160);
            Check(four.Resolution == "3840x2160" && four.DlssMode == "performance" && fit("series-x","dlss",3440,1440).Resolution == "2560x1440");
        });
        x = fit("series-x","fsr",1920,1080);
        Check(x.Resolution == "1920x1080" && x.DlssMode == "quality");
        Check(fit("series-x","dlss",1366,768).Resolution == "1280x720" && fit("series-x","dlss",1024,600).Resolution == "1280x720");
        var s = fit("series-s","dlss",3840,2160);
        Check(s.Resolution == "2560x1440" && s.DlssMode == "quality");
        var unknown = fit("series-x","dlss",0,0);
        Check(unknown.Resolution == null && unknown.DlssMode == "performance");
        Check(fit("series-x","off",2560,1440).DlssMode == "performance");
        bool had = OutputShapes.Verified.Remove("series-x 2560x1440");
        try { Check(fit("series-x","dlss",3440,1440).Resolution == "1920x1080"); }
        finally { if (had) OutputShapes.Verified.Add("series-x 2560x1440"); }
        var t = fit("series-x","dlss",2560,1440);
        var g = GraphicsSettings.Defaults();
        g.Recommend(t);
        Check(g.Resolution == "2560x1440" && g.DlssMode == "quality" && g.Recommended(t));
        var block = GraphicsSettings.RecommendedBlock(t);
        Check((string)((Dictionary<string,object>)block["title_settings"])["resolution"] == "2560x1440" && (string)block["dlss_mode"] == "quality");
        g.Resolution = "3840x2160";
        Check(!g.Recommended(t) && !((Dictionary<string,object>)GraphicsSettings.RecommendedBlock(unknown)["title_settings"]).ContainsKey("resolution"));
        Console.WriteLine("recommendedOutput: the proven size that fits the monitor and 1440 lines, Quality up to 1440p, Performance at 4K when asked, the file and F10's block");
    }
    static void RecordedChecks(string root) {
        string cache = Path.Combine(root,"recorded-cache"), dir = Path.Combine(Engine.CacheFor(cache,"series-x"),"pipelines","series-x");
        Directory.CreateDirectory(dir);
        Check(!Engine.Recorded(cache,"series-x") && !Engine.CacheUsed(cache,"series-x"));
        File.WriteAllText(Path.Combine(dir,"quad-pipelines.txt"),"x");
        Check(!Engine.Recorded(cache,"series-x") && Engine.CacheUsed(cache,"series-x") && !Precompile.HasRecipes(cache,"series-x"));
        string file = Path.Combine(dir,Engine.PipelinesFile);
        var tag = System.Text.Encoding.ASCII.GetBytes("VICPSOS1");
        File.WriteAllBytes(file,tag);
        Check(!Engine.HasRecords(file) && !Engine.Recorded(cache,"series-x"));
        File.WriteAllBytes(file,tag.Concat(new byte[]{4,0,0,0,1,2,3,4}).ToArray());
        Check(Engine.HasRecords(file) && Engine.Recorded(cache,"series-x") && Precompile.HasRecipes(cache,"series-x") && !Engine.Recorded(cache,"series-s"));
        File.WriteAllBytes(file,System.Text.Encoding.ASCII.GetBytes("OTHERTAG12345678"));
        Check(!Engine.HasRecords(file) && !Engine.HasRecords(Path.Combine(dir,"missing.bin")));
        Check(Shell.LowDisk(9L << 30) && !Shell.LowDisk(10L << 30) && Requirements.FreeWarnGiB == 10);
        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            Check(l.T("lowDiskTitle").Length > 0 && l.T("lowDiskDriver",10).Contains("10") && l.T("diskValue","3 GiB","C:").Contains("C:"));
        }
        Console.WriteLine("recorded: a created-pipelines.bin with records only; any file keeps the shared store; low disk under 10 GiB, texts");
    }
    [System.Runtime.InteropServices.DllImport("kernel32.dll",CharSet = System.Runtime.InteropServices.CharSet.Unicode)] static extern int SetThreadDescription(IntPtr thread,string text);
    [System.Runtime.InteropServices.DllImport("kernel32.dll")] static extern IntPtr GetCurrentThread();
    static void DriverThreadChecks() {
        using (var go = new System.Threading.AutoResetEvent(false)) using (var done = new System.Threading.AutoResetEvent(false)) {
            var last = new Dictionary<int,long>();
            Func<long> look = () => { using (var me = System.Diagnostics.Process.GetCurrentProcess()) return BenchProbe.DriverTicks(new[]{ me },last); };
            var thread = new System.Threading.Thread(() => {
                SetThreadDescription(GetCurrentThread(),"another thread"); done.Set(); go.WaitOne();
                SetThreadDescription(GetCurrentThread(),BenchProbe.DriverThreads + " 0"); done.Set(); go.WaitOne();
                var busy = System.Diagnostics.Stopwatch.StartNew(); while (busy.ElapsedMilliseconds < 300) { }
                done.Set(); go.WaitOne();
            }) { IsBackground = true };
            thread.Start(); done.WaitOne();
            Check(look() == 0 && last.Count == 0);
            go.Set(); done.WaitOne();
            Check(look() == 0 && last.Count == 1);
            go.Set(); done.WaitOne();
            Check(look() > 0);
            go.Set(); thread.Join();
            Check(look() == 0 && last.Count == 0);
        }
    }
    static void BenchVersionChecks(string root) {
        string sessionLog = Path.Combine(root,"virage-session.log");
        File.WriteAllText(sessionLog,"2026-12-08T21:00:00Z  INFO coroq: applied: output=3840x2160 render=1920x1080\n" +
            "2026-12-20T21:00:00Z  INFO coroq: bench: plugin=virage dll=virage.dll sha256=d056ef20bbcfb06b\n");
        var seen = SessionFacts.Read(sessionLog);
        Check(seen.BenchScenario == "virage.dll" && seen.BenchSha256 == "d056ef20bbcfb06b" && seen.BenchShvi == null);
        File.WriteAllText(sessionLog,"bench: plugin=virage scenario=benchmark_flyover.asi sha256=ba7816bf8f01cfea shvi=bfb9a3e\n");
        seen = SessionFacts.Read(sessionLog);
        Check(seen.BenchScenario == "benchmark_flyover.asi" && seen.BenchSha256 == "ba7816bf8f01cfea" && seen.BenchShvi == "bfb9a3e");
        File.WriteAllText(sessionLog,"bench: plugin=virage dll=virage.dll sha256=D056EF20BBCFB06B\n");
        Check(SessionFacts.Read(sessionLog).BenchSha256 == null);
        Console.WriteLine("benchVersion: the engine's bench line read (virage.dll and its SHA-256, an older scenario line too), a malformed hash left out");
    }
    static void KeyLayoutChecks() {
        Check(Shell.EnginePrompts && Shell.PromptStyles.Take(3).SequenceEqual(new[]{"auto","xbox","playstation"}));
        foreach (string code in Locale.Codes)
            foreach (string key in new[]{"menu.prompts","menu.prompts.help","menu.prompts.auto","menu.prompts.xbox","menu.prompts.playstation"})
                Check(!String.IsNullOrEmpty(GameMenu.Text(code,key)));
        string promptsFile = GameMenu.WithSectionField("[mouse]\nenabled = true\n","prompts","style","\"playstation\"");
        Check(GameMenu.SectionField(promptsFile,"prompts","style") == "playstation" && GameMenu.SectionField(promptsFile,"mouse","enabled") == "true");
        Func<string,int> at = a => Array.IndexOf(GameMenu.Actions,a);
        var c = GameMenu.ClassicKeys();
        Check(c.All(p => p[1] == 0) && c[at("A")][0] == 0x0D && c[at("B")][0] == 0x08 && c[at("View")][0] == 0x09 && c[at("Menu")][0] == 0x1B);
        Check(c[at("X")][0] == 'X' && c[at("Y")][0] == 'Y' && c[at("RB")][0] == 'E' && c[at("RT")][0] == 'C' && c[at("LS")][0] == 'F' && c[at("RS")][0] == 'H');
        Check(c[at("DpadUp")][0] == 0x26 && c[at("LookLeft")][0] == 'J' && c[at("LB")][0] != 0 && c[at("LT")][0] != 0 && c[at("MoveUp")][0] != 0);
        var all = c.Select(p => p[0]).Where(k => k != 0).ToList();
        Check(all.Count == GameMenu.Actions.Length && all.Distinct().Count() == all.Count);
        Check(GameMenu.LayoutOf(GameMenu.DefaultKeys()) == 1 && GameMenu.LayoutOf(c) == 0);
        var mine = GameMenu.ClassicKeys(); mine[at("X")] = new[]{0x47,0};
        var other = GameMenu.StockKeys(); other[at("A")] = new[]{0x0D,0};
        Check(GameMenu.LayoutOf(mine) == -1 && GameMenu.LayoutOf(other) == -1);
        string before = "[mouse]\nenabled = false\nsensitivity = 1.5\n";
        string classic = GameMenu.WithLayout(before,0), action = GameMenu.WithLayout(before,1);
        Check(GameMenu.LayoutOf(GameMenu.ReadKeys(classic)) == 0 && !GameMenu.Truthy(GameMenu.SectionField(classic,"mouse","enabled"),true));
        Check(GameMenu.LayoutOf(GameMenu.ReadKeys(action)) == 1 && GameMenu.Truthy(GameMenu.SectionField(action,"mouse","enabled"),false));
        Check(GameMenu.SectionField(action,"mouse","sensitivity") == "1.5" && GameMenu.LayoutOf(GameMenu.ReadKeys(GameMenu.WithLayout(null,0))) == 0);
        Check(GameMenu.LayoutOf(GameMenu.ReadKeys(GameMenu.WithLayout(classic,1))) == 1);
        Check(action.Split((char)10).Last(l => l.Trim().StartsWith("[")).Trim() == "[keys]");
        foreach (string code in Locale.Codes) {
            Check(GameMenu.Text(code,"menu.keys.layout.classic") == "Indica");
            Check(!String.IsNullOrEmpty(GameMenu.Text(code,"menu.keys.layout.action")) && !GameMenu.Text(code,"menu.keys.layout.action").Contains("Coroq"));
            foreach (string key in new[]{"menu.keys.layout","menu.keys.layout.custom","menu.keys.layout.help"})
                Check(!String.IsNullOrEmpty(GameMenu.Text(code,key)) && (code == "en" || GameMenu.Text(code,key) != GameMenu.Text("en",key)) && !GameMenu.Text(code,key).Contains("Coroq"));
        }
        Check(GameMenu.Text("en","menu.keys.layout.action") == "Modern");
        Console.WriteLine("keyLayout: stock Classic/Action helpers for the stored tables, Indica/Modern preset labels in " + Locale.Codes.Length + " languages");
    }
    static void OutdatedNotice(string root,string inside = "outdatedNoticeInside",params string[] beside) {
        string package = Path.Combine(root,"package"), profile = Path.Combine(root,"profile");
        Directory.CreateDirectory(Path.Combine(package,"native"));
        string exe = Path.Combine(package,"coroq-desktop.exe");
        File.Copy(System.Reflection.Assembly.GetExecutingAssembly().Location,exe,true);
        foreach (string name in beside) {
            string from = Path.Combine(Path.GetDirectoryName(System.Reflection.Assembly.GetExecutingAssembly().Location),name);
            if (File.Exists(from)) File.Copy(from,Path.Combine(package,name),true);
        }
        File.WriteAllText(Path.Combine(package,"native","build.json"),"{\"revision\":null,\"patched_tree\":\"engine-b\",\"cache_digest\":\"cache-key-2\",\"patches\":[]}");
        var start = new System.Diagnostics.ProcessStartInfo(exe,"--self-test " + inside) { UseShellExecute = false, CreateNoWindow = true,
            RedirectStandardOutput = true, RedirectStandardError = true, WorkingDirectory = package };
        start.EnvironmentVariables["COROQ_PROFILE_DIR"] = profile;
        start.EnvironmentVariables["COROQ_LAUNCHER_UPDATES"] = "0";
        start.EnvironmentVariables["COROQ_LAUNCHER_HARDWARE"] = "0";
        using (var child = System.Diagnostics.Process.Start(start)) {
            var output = child.StandardOutput.ReadToEndAsync(); string error = child.StandardError.ReadToEnd();
            if (!child.WaitForExit(60000)) { try { child.Kill(); } catch (InvalidOperationException) {} throw new TimeoutException(inside); }
            Console.WriteLine(output.Result.Trim());
            if (error.Trim().Length > 0) Console.Error.WriteLine(error.Trim());
            Check(child.ExitCode == 0);
        }
    }
    internal static void PlayPackage(string root,string inside,string program = null) {
        string package = Path.Combine(root,"package"), profile = Path.Combine(root,"profile");
        Directory.CreateDirectory(package);
        string exe = Path.Combine(package,"coroq-desktop.exe");
        File.Copy(program ?? System.Reflection.Assembly.GetExecutingAssembly().Location,exe,true);
        foreach (var name in new[]{"coroq-cli.exe",@"native\coroq-engine.exe",@"native\shader-replace\stand-in.dxil",@"native\D3D12\D3D12Core.dll",
            @"native\benchmark\virage\virage.dll",@"native\benchmark\virage\revision.json"}) {
            string path = Path.Combine(package,name);
            Directory.CreateDirectory(Path.GetDirectoryName(path));
            File.WriteAllText(path,"a stand-in, never started");
        }
        if (inside == "playPreloadInside" || inside == "completeWaitInside" || inside == "prepareWaitInside" || inside == "shaderActsInside" || inside == "playUpdateInside" || inside == "consolePrepInside" || inside == "emptiedCacheInside" || inside == "renewedShadersInside" || inside == "seriesXStripInside") {
            Directory.CreateDirectory(Path.Combine(package,"native","manifest"));
            File.WriteAllText(Path.Combine(package,"native","manifest","pipelines-series-s.cqm"),"stand-in");
            File.WriteAllText(Path.Combine(package,"native","build.json"),"{\"patched_tree\":\"" + Updater.HashFile(Path.Combine(package,"native","coroq-engine.exe")) + "\",\"cache_digest\":\"cache-b\"}");
        }
        var start = new System.Diagnostics.ProcessStartInfo(exe,"--self-test " + inside) { UseShellExecute = false, CreateNoWindow = true,
            RedirectStandardOutput = true, RedirectStandardError = true, WorkingDirectory = package };
        start.EnvironmentVariables["COROQ_PROFILE_DIR"] = profile;
        start.EnvironmentVariables["COROQ_LAUNCHER_UPDATES"] = "0";
        start.EnvironmentVariables["COROQ_LAUNCHER_HARDWARE"] = "0";
        foreach (var name in new[]{"COROQ_TEST_HEADLESS","COROQ_LAUNCHER_DIAGNOSTICS","COROQ_LAUNCHER_STORAGE","COROQ_LOAD_DLLS","COROQ_MODS","COROQ_DATA_DIR","COROQ_CACHE_DIR"})
            start.EnvironmentVariables.Remove(name);
        using (var child = System.Diagnostics.Process.Start(start)) {
            var output = child.StandardOutput.ReadToEndAsync(); string error = child.StandardError.ReadToEnd();
            if (!child.WaitForExit(120000)) { try { child.Kill(); } catch (InvalidOperationException) {} throw new TimeoutException(inside); }
            Console.WriteLine(output.Result.Trim());
            if (error.Trim().Length > 0) Console.Error.WriteLine(error.Trim());
            Check(child.ExitCode == 0);
        }
    }
    static void UpdaterChecks(string root) {
        Check(UpdateManifest.SafePath("native/streamline/sl.common.dll") && UpdateManifest.SafePath(ProductNames.Launcher));
        foreach (var bad in new[]{"","../x","a/../b","C:/x","/x","a\\b","a//b",ProductNames.Marker + "backup-1/x","CON/x","native/nul.txt","a/./b"})
            Check(!UpdateManifest.SafePath(bad));
        Check(IndicaUpdate.FeedUrl("rc") == "https://raw.githubusercontent.com/PoeticInsanity/Indica/indica-update-rc/latest.json" &&
            IndicaUpdate.PayloadUrl("0.3.0-rc.2") == "https://github.com/PoeticInsanity/Indica/releases/download/v0.3.0-rc.2/indica-payload.zip" &&
            UpdateSource.Parse(IndicaUpdate.FeedUrl("rc"),false) != null && UpdateSource.Parse("https://git.gtahub.st/InternalEXE/coroq",false) == null);
        Func<string,string,string> list = (sums,names) => "{\"format\":1,\"sha256\":{" + sums + "},\"files\":[" + names + "]}";
        string sum = "\"a.dll\":\"" + new string('a',64) + "\"", named = "\"a.dll\",\"" + UpdateManifest.FileList + "\"";
        Check(PackageList.Parse(list(sum,named)).Complete);
        foreach (var odd in new[]{list("",named),list(sum,"\"a.dll\""),list(sum,"\"b.dll\"," + named),list(sum.ToUpperInvariant(),named)})
            Check(!PackageList.Parse(odd).Complete);
        Check(PackageList.Parse(new byte[]{0xFF,0xFE,0x00}) == null && PackageList.Parse(Encoding.UTF8.GetPreamble().Concat(Encoding.UTF8.GetBytes(list(sum,named))).ToArray()).Complete);
        Check(Updater.Signer(System.Reflection.Assembly.GetExecutingAssembly().Location) == null);
        string git = @"C:\Program Files\Git\cmd\git.exe";
        if (File.Exists(git)) Check(!String.IsNullOrEmpty(Updater.Signer(git)));
    }
    static void NvProfileChecks() {
        var table = NvProfileTable.Settings;
        Check(table.Select(s => s.Id).Distinct().Count() == table.Length && table.Select(s => s.Key).Distinct().Count() == table.Length);
        Check(table.All(s => s.Why.Length > 0 && s.Name.Length > 0 && (s.Qword || s.Value <= UInt32.MaxValue)));
        var heap = NvProfileTable.Find("shader-heap");
        Check(heap.Id == 0x001ABC0F && heap.Value == 0x40000000 && !heap.Qword && heap.Value % 65536 == 0 && heap.Default);
        Check(NvProfile.Recommended.Select(s => s.Key).SequenceEqual(new[]{"shader-heap","shader-cache"}));
        var cache = NvProfileTable.Find("shader-cache");
        Check(cache.Id == 0x00AC8497 && cache.Value == 0x2800 && !cache.Qword && cache.Default);
        Check(NvProfileTable.Find("rebar-size").Qword && NvProfileTable.FindId(0x000F00BB) == null);
        var parsed = NvProfileTable.Parse("0x001abc0f=0x40000000");
        Check(parsed.Id == 0x001ABC0F && parsed.Value == 0x40000000 && !parsed.Qword);
        Check(NvProfileTable.Parse("0x000F00FF=0x40000000").Qword && NvProfileTable.Parse("00112233=0x100000000").Qword);
        foreach (var bad in new[]{"","xyz","0x1=","=0x1","0x100000000=1","0x1=0x2=0x3"})
            Check(Throws<FormatException>(() => NvProfileTable.Parse(bad)));
        Check(NvProfileTable.AppName(@"C:\Games\Sample\bin\Sample.exe") == "Sample.exe" && NvProfileTable.AppName("readme.txt") == null && NvProfileTable.AppName(" ") == null);

        var drs = new FakeDrs();
        var nvidia = new FakeDrs.Profile { Name = "NVIDIA title", Predefined = true }; nvidia.Apps.Add("sample.exe");
        var community = new FakeDrs.Profile { Name = "Community" }; community.Apps.Add("coroq-engine.exe");
        drs.Profiles.Add(nvidia); drs.Profiles.Add(community);
        var shown = NvProfile.Show(drs,new[]{"sample.exe"});
        Check(!shown.Exists && shown.Elsewhere.Count == 2 && shown.Text().Contains("profile: none"));
        var applied = NvProfile.Apply(drs,new[]{@"C:\Games\Sample\sample.exe","extra.exe"},NvProfile.Recommended,false);
        Check(applied.Changed && drs.Saves == 1 && applied.Apps.SequenceEqual(new[]{"coroq-engine-znver5.exe","coroq-engine-znver4.exe","extra.exe"}) && applied.Elsewhere.Count == 2);
        Check(applied.Settings.Count == 2 && applied.Settings[0x001ABC0F] == 0x40000000 && applied.Settings[0x00AC8497] == 0x2800);
        Check(applied.Text().Contains("setting: 0x001ABC0F = 0x40000000 (shader-heap)") && applied.Text().Contains("setting: 0x00AC8497 = 0x00002800 (shader-cache)"));
        Check(!NvProfile.Apply(drs,new[]{"sample.exe","extra.exe"},NvProfile.Recommended,false).Changed && drs.Saves == 1);
        var taken = NvProfile.Apply(drs,new[]{"sample.exe"},NvProfile.Recommended,true);
        Check(taken.Apps.Contains("coroq-engine.exe") && !community.Apps.Any() && nvidia.Apps.SequenceEqual(new[]{"sample.exe"}) && taken.Elsewhere.Count == 1);
        var wide = NvProfile.Apply(drs,null,new[]{NvProfileTable.Find("rebar-size")},false);
        Check(wide.Settings.Count == 1 && wide.Settings[0x000F00FF] == 0x40000000);
        Check(NvProfile.Apply(drs,null,new NvSetting[0],false).Settings.Count == 0);
        const uint players = 0x10F9DC81;
        drs.Set(drs.FindProfile(NvProfileTable.ProfileName),players,2,false);
        var both = NvProfile.Apply(drs,null,NvProfile.Recommended,false);
        Check(both.Settings.Count == 3 && both.Settings[players] == 2 && both.Settings[0x00AC8497] == 0x2800 && !NvProfile.Apply(drs,null,NvProfile.Recommended,false).Changed);
        both = NvProfile.Apply(drs,null,new NvSetting[0],false);
        Check(both.Settings.Count == 1 && both.Settings[players] == 2);
        var removed = NvProfile.Remove(drs);
        Check(removed.Changed && drs.FindProfile(NvProfileTable.ProfileName) == IntPtr.Zero && drs.FindProfile("NVIDIA title") != IntPtr.Zero);
        Check(!NvProfile.Remove(drs).Changed);
        var other = new FakeDrs.Profile { Name = "Other tool" }; other.Apps.Add("other-engine.exe"); drs.Profiles.Add(other);
        var beside = NvProfile.Apply(drs,null,NvProfile.Recommended,false);
        Check(beside.Changed && drs.FindProfile("Other tool") != IntPtr.Zero && other.Apps.Contains("other-engine.exe") && drs.FindProfile(NvProfileTable.ProfileName) != IntPtr.Zero && beside.Apps.Contains("coroq-engine.exe"));
        Check(NvProfile.Remove(drs).Changed && drs.FindProfile("Other tool") != IntPtr.Zero && drs.FindProfile(NvProfileTable.ProfileName) == IntPtr.Zero);
        drs.Admin = false;
        try { NvProfile.Apply(drs,null,NvProfile.Recommended,false); Check(false); } catch (NvException e) { Check(e.NeedsAdmin && !e.Unavailable); }
        var games = new List<GameEntry> { new GameEntry { path = @"C:\A\Game.exe" }, new GameEntry { path = @"E:\B\game.EXE" }, new GameEntry { path = @"F:\C\Other.exe" } };
        Check(Shell.NvArguments("apply",games) == "apply --exe \"Game.exe\" --exe \"Other.exe\" --elevate");
        Check(Shell.NvArguments("show",games) == "show" && Shell.NvArguments("remove",games) == "remove --elevate");
        const string recommended = "0x001ABC0F = 0x40000000;0x00AC8497 = 0x00002800";
        Check(Shell.NvFingerprint(games) == "game.exe;other.exe|" + recommended && Shell.NvFingerprint(new GameEntry[0]) == "|" + recommended);
        try { using (var real = new NvApi()) Check(real.Driver == null || real.Driver.Length > 0); }
        catch (NvException e) { Check(e.Unavailable || e.Status < 0); }
    }
    static void NvCacheChecks() {
        var cache = NvProfileTable.Find("shader-cache");
        var memory = NvProfile.RamBytes;
        NvProfile.RamBytes = 32L << 30;
        Check(cache.Id == 0x00AC8497 && cache.Value == 0x2800 && cache.Value == 10UL * 1024 && cache.Default && NvProfile.Recommended.Any(s => s.Key == "shader-cache" && s.Value == 0x2800));
        var drs = new FakeDrs();
        var before = NvProfile.Apply(drs,new[]{"game.exe"},new[]{ NvProfileTable.Find("shader-heap"),
            new NvSetting("shader-cache",0x00AC8497,0xFFFFFFFF,false,true,"Driver shader cache without a size limit","test.18") },false);
        Check(before.Settings[0x00AC8497] == 0xFFFFFFFF && drs.Saves == 1);
        var games = new List<GameEntry> { new GameEntry { path = @"C:\A\Game.exe" } };
        string old = "game.exe|0x001ABC0F = 0x40000000;0x00AC8497 = 0xFFFFFFFF";
        Check(Shell.NvFingerprint(games) != old && Shell.NvFingerprint(games).EndsWith("0x00AC8497 = 0x00002800"));
        var after = NvProfile.Apply(drs,new[]{"game.exe"},NvProfile.Recommended,false);
        Check(after.Changed && drs.Saves == 2 && after.Settings[0x00AC8497] == 0x2800 && after.Settings.Count == 2);
        Check(after.Text().Contains("setting: 0x00AC8497 = 0x00002800 (shader-cache)"));
        Check(!NvProfile.Apply(drs,new[]{"game.exe"},NvProfile.Recommended,false).Changed && drs.Saves == 2);
        NvProfile.RamBytes = 16L << 30;
        Check(NvProfile.Recommended.Any(s => s.Key == "shader-cache" && s.Value == 0x2800) && Shell.NvFingerprint(games).EndsWith("0x00AC8497 = 0x00002800"));
        NvProfile.RamBytes = memory;
        Console.WriteLine("nvCache: the driver's shader cache at 10 GB (0x2800 MiB) in the profile, whatever the memory; a profile from before brought to it");
    }
    static void NvCheckChecks() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("nvCheck: " + what); };
        var games = new List<GameEntry> { new GameEntry { path = @"C:\A\Game.exe" } };
        string fp = Shell.NvFingerprint(games);
        var exes = new[]{"Game.exe"};
        var heap = NvProfileTable.Find("shader-heap"); var cache = NvProfileTable.Find("shader-cache");
        var drs = new FakeDrs();
        var first = NvProfile.Apply(drs,exes,NvProfile.Recommended,false);
        need(first.Code == 0 && !first.EngineElsewhere,"a first application (" + first.Code + ")");
        var read = NvRead.Parse(NvProfile.Show(drs,exes).Text());
        need(read != null && read.Present && read.Engine == "in" && read.Verdict(NvProfile.Recommended) == "ok" && read.Value(heap) == "0x40000000" && Shell.NvPlan("ok",fp,fp,false) == "none",
            "in place: nothing to do");
        need(NvRead.Parse("error: NVAPI status -3") == null && NvRead.Parse("") == null && Shell.NvPlan("unread",fp,fp,false) == "none" && Shell.NvPlan("unread",null,fp,false) == "apply"
            && Shell.NvPlan("ok","old|fingerprint",fp,false) == "apply","not read: the fingerprint decides");

        drs.Profiles.Clear();
        read = NvRead.Parse(NvProfile.Show(drs,exes).Text());
        need(read != null && !read.Present && read.Engine == "missing" && read.Verdict(NvProfile.Recommended) == "missing" && read.Value(heap) == "unset","a lost profile read as missing");
        need(Shell.NvPlan("missing",fp,fp,false) == "apply","a lost profile applied again although the settings say applied");
        int saves = drs.Saves;
        var again = NvProfile.Apply(drs,exes,NvProfile.Recommended,false);
        need(again.Code == 0 && drs.Saves == saves + 1 && NvRead.Parse(again.Text()).Verdict(NvProfile.Recommended) == "ok","applied again, in place after");
        var lost = read;

        var mine = drs.Profiles.First(p => p != null && p.Name == NvProfileTable.ProfileName);
        mine.Settings[heap.Id] = 0x20000000; mine.Settings.Remove(cache.Id);
        read = NvRead.Parse(NvProfile.Show(drs,exes).Text());
        need(read.Verdict(NvProfile.Recommended) == "stale" && read.Value(heap) == "0x20000000" && read.Value(cache) == "unset" && Shell.NvPlan("stale",fp,fp,false) == "apply",
            "a changed setting read as stale, applied again");
        again = NvProfile.Apply(drs,exes,NvProfile.Recommended,false);
        need(again.Code == 0 && again.Changed && mine.Settings[heap.Id] == 0x40000000 && mine.Settings[cache.Id] == 0x2800 && NvRead.Parse(again.Text()).Changed,"the settings back to their values");
        mine.Apps.RemoveAll(a => a == "coroq-engine.exe");
        read = NvRead.Parse(NvProfile.Show(drs,exes).Text());
        need(read.Engine == "missing" && read.Verdict(NvProfile.Recommended) == "engine" && Shell.NvPlan("engine",fp,fp,false) == "apply","the engine out of the profile: applied again");
        need(NvProfile.Apply(drs,exes,NvProfile.Recommended,false).Code == 0 && mine.Apps.Contains("coroq-engine.exe"),"the engine back in");
        need(Shell.NvPlan("missing","declined:" + fp,fp,false) == "warn" && Shell.NvPlan("stale","declined:other",fp,false) == "apply" && Shell.NvPlan("ok","declined:" + fp,fp,false) == "none",
            "rights refused before: said, not asked again");
        mine.Apps.RemoveAll(a => a != "coroq-engine.exe");
        var another = new FakeDrs.Profile { Name = "Another" }; another.Apps.Add("coroq-engine-znver4.exe"); drs.Profiles.Add(another);
        read = NvRead.Parse(NvProfile.Show(drs,exes).Text());
        need(read.Engine == "in" && read.Holder == null && read.Verdict(NvProfile.Recommended) == "ok" && !NvProfile.Show(drs,exes).EngineElsewhere,
            "the names of earlier engines, out of the profile or in another one: nothing to do");
        drs.Profiles.Remove(another);
        need(NvProfile.Apply(drs,exes,NvProfile.Recommended,false).Code == 0,"the profile whole again");

        mine.Apps.RemoveAll(a => a == "coroq-engine.exe");
        var someone = new FakeDrs.Profile { Name = "Someone's games" }; someone.Apps.Add("coroq-engine.exe"); drs.Profiles.Add(someone);
        var left = NvProfile.Apply(drs,exes,NvProfile.Recommended,false);
        need(left.EngineElsewhere && left.Code == NvProfile.ElsewhereCode && new[]{0,1,2,3,64}.All(c => c != NvProfile.ElsewhereCode),"the engine elsewhere: a code of its own (" + left.Code + ")");
        need(someone.Apps.Contains("coroq-engine.exe") && !mine.Apps.Contains("coroq-engine.exe"),"nothing moved without the player's yes");
        need(NvProfile.Show(drs,exes).Code == NvProfile.ElsewhereCode && NvProfile.Show(drs,exes).Text().Contains("app-elsewhere: coroq-engine.exe in \"Someone's games\""),"show says it too");
        var elsewhere = NvRead.Parse(left.Text());
        need(elsewhere.Engine == "elsewhere" && elsewhere.Holder == "Someone's games" && elsewhere.Verdict(NvProfile.Recommended) == "elsewhere","read as elsewhere, its holder kept for the question");
        need(Shell.NvPlan("elsewhere",fp,fp,false) == "elsewhere" && Shell.NvPlan("elsewhere",fp,fp,true) == "take","applied only after the yes");
        need(Shell.NvArguments("apply",games,true) == "apply --exe \"Game.exe\" --take --elevate" && !Shell.NvArguments("apply",games).Contains("--take")
            && !Shell.NvArguments("show",games,true).Contains("--take"),"--take only with the yes, never on show");
        var taken = NvProfile.Apply(drs,exes,NvProfile.Recommended,true);
        need(taken.Code == 0 && mine.Apps.Contains("coroq-engine.exe") && !someone.Apps.Any(),"taken back after the yes");
        mine.Apps.RemoveAll(a => a == "coroq-engine.exe");
        var nvidia = new FakeDrs.Profile { Name = "NVIDIA title", Predefined = true }; nvidia.Apps.Add("coroq-engine.exe"); drs.Profiles.Add(nvidia);
        need(NvProfile.Apply(drs,exes,NvProfile.Recommended,true).Code == NvProfile.ElsewhereCode && nvidia.Apps.Contains("coroq-engine.exe"),"NVIDIA's profile never taken from");

        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            foreach (var key in new[]{"nvRepair","nvRepairHint","nvCheckWarn","nvElsewhere","nvMissing","nvTakeTitle","nvTakeBody","nvTake","nvLeave","leftoversTitle","leftoversBody",
                    "leftoversRemove","leftoversKeep","repairApplied","repairInPlace","repairCaches","repairBusy","repairRemoved","repairPartly","repairSavesKept","repairNothing"})
                need(l.Strings.ContainsKey(key) && l.T(key,"x","y").Trim().Length > 0,key + " in " + code);
            need(l.T("nvTakeBody","Someone's games").Contains("Someone's games") && l.T("nvElsewhere","P1").Contains("P1") && l.T("leftoversBody",2,"3 GiB").Contains("3 GiB")
                && l.T("repairRemoved",2,"3 GiB").Contains("3 GiB") && l.T("nvCheckWarn","A > B").Contains("A > B"),"the values in the words in " + code);
            need(l.T("nvRepair").Length <= 16 && l.T("nvTake").Length <= 16 && l.T("nvLeave").Length <= 16,"short buttons in " + code);
        }
        Console.WriteLine("nvCheck: the driver read before every game, a lost or changed profile applied again, the engine elsewhere a code of its own taken back only after a yes, the report as read, every language");
    }
    static void NvGlobalCacheChecks(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("nvGlobalCache: " + what); };
        uint id = NvGlobalCache.Id;
        need(id == NvProfileTable.Find("shader-cache").Id && NvGlobalCache.Wanted == 10UL * 1024 && NvGlobalCache.RaiseOrder == "10240","the setting and its 10 GB");
        var raise = NvGlobalOrder.Parse(NvGlobalCache.RaiseOrder);
        Func<string,NvGlobalOrder> restore = value => NvGlobalOrder.Parse(NvGlobalCache.RestoreOrder(value));

        var drs = new FakeDrs();
        var r = NvProfile.Global(drs,raise);
        string text = r.Text();
        need(drs.Global[id] == 0x2800 && drs.Saves == 1 && r.GlobalAction == "raised" && NvReport.GlobalOf(text) == "0x00002800"
            && NvReport.LineOf(text,NvReport.GlobalPreviousWord) == "none" && Shell.NvGlobalKept(null,0,text) == "none","unset: raised, \"none\" kept");
        var predefined = new FakeDrs(); predefined.GlobalDefault[id] = 0x1000;
        r = NvProfile.Global(predefined,raise);
        need(r.GlobalAction == "raised" && predefined.Global[id] == 0x2800 && Shell.NvGlobalKept(null,0,r.Text()) == "none","the driver's own 4 GB: raised, \"none\" kept (unsetting gives it back)");
        drs = new FakeDrs(); drs.Global[id] = 0x1000;
        string kept = Shell.NvGlobalKept(null,0,NvProfile.Global(drs,raise).Text());
        need(drs.Global[id] == 0x2800 && kept == "0x00001000","4 GB: raised, 4 GB kept");
        int saves = drs.Saves;
        r = NvProfile.Global(drs,raise);
        need(r.GlobalAction == "enough" && drs.Saves == saves && Shell.NvGlobalKept(kept,0,r.Text()) == kept,"at 10 GB: nothing written, the value kept stays");
        drs.Global[id] = 0x1400;
        need(Shell.NvGlobalKept(kept,0,NvProfile.Global(drs,raise).Text()) == "0x00001400","a newer raise: the player's newer value kept");

        foreach (ulong big in new ulong[]{0x4000,0x19000,NvGlobalCache.Unlimited}) {
            var theirs = new FakeDrs { Admin = false }; theirs.Global[id] = big;
            var left = NvProfile.Global(theirs,raise);
            need(left.GlobalAction == "enough" && theirs.Global[id] == big && theirs.Saves == 0 && left.GlobalPrevious == null && Shell.NvGlobalKept(null,0,left.Text()) == null,
                "0x" + big.ToString("X") + " never lowered, nothing kept");
        }
        try { NvProfile.Global(new FakeDrs { Admin = false },raise); need(false,"a write without rights"); } catch (NvException e) { need(e.NeedsAdmin,"rights needed to raise"); }

        drs = new FakeDrs(); drs.Global[id] = 0x1000;
        kept = Shell.NvGlobalKept(null,0,NvProfile.Global(drs,raise).Text());
        r = NvProfile.Global(drs,restore(kept));
        need(r.GlobalAction == "restored" && drs.Global[id] == 0x1000 && NvReport.GlobalOf(r.Text()) == "0x00001000" && Shell.NvGlobalKept(kept,0,r.Text()) == null,"off: 4 GB given back, nothing left to give");
        drs = new FakeDrs();
        kept = Shell.NvGlobalKept(null,0,NvProfile.Global(drs,raise).Text());
        r = NvProfile.Global(drs,restore(kept));
        need(kept == "none" && r.GlobalAction == "restored" && !drs.Global.ContainsKey(id) && NvReport.GlobalOf(r.Text()) == "none","off: unset again");
        predefined = new FakeDrs(); predefined.GlobalDefault[id] = 0x1000;
        NvProfile.Global(predefined,raise);
        NvProfile.Global(predefined,restore("none"));
        need(!predefined.Global.ContainsKey(id) && predefined.GlobalSetting(id) == 0x1000,"off: the driver's own value back");
        drs = new FakeDrs(); NvProfile.Global(drs,raise); drs.Global[id] = 0x19000; saves = drs.Saves;
        r = NvProfile.Global(drs,restore("none"));
        need(r.GlobalAction == "kept" && drs.Global[id] == 0x19000 && drs.Saves == saves && Shell.NvGlobalKept("none",0,r.Text()) == null,"a value set since is the player's: left");
        drs = new FakeDrs(); drs.Global[id] = 0x1000;
        kept = Shell.NvGlobalKept(null,0,NvProfile.Global(drs,raise).Text());
        NvProfile.Global(drs,restore(kept));
        need(Shell.NvGlobalKept(null,0,NvProfile.Global(drs,raise).Text()) == "0x00001000" && drs.Global[id] == 0x2800,"on again: raised again, 4 GB kept again");
        need(Shell.NvGlobalKept("0x00001000",3,"error: administrator rights are needed") == "0x00001000" && Shell.NvGlobalKept("0x00001000",1,"") == "0x00001000"
            && Shell.NvGlobalKept("0x00001000",0,"profile: none\nglobal-shader-cache-action: failed\n") == "0x00001000","refused or failed: the value kept");

        drs = new FakeDrs(); drs.Global[id] = 0x1000;
        var applied = NvProfile.Apply(drs,new[]{"Game.exe"},NvProfile.Recommended,false,raise);
        need(applied.Code == 0 && drs.Saves == 1 && drs.Global[id] == 0x2800 && Shell.NvGlobalKept(null,applied.Code,applied.Text()) == "0x00001000"
            && NvRead.Parse(applied.Text()).Verdict(NvProfile.Recommended) == "ok","apply: the profile and the cache, saved once");
        var alone = new FakeDrs(); alone.Global[id] = 0x1000;
        NvProfile.Apply(alone,null,NvProfile.Recommended,false);
        NvProfile.Show(alone,null);
        need(alone.Global[id] == 0x1000 && NvReport.LineOf(NvProfile.Show(alone,null).Text(),NvReport.GlobalActionWord) == null,"without the order, and by show, the global untouched");
        var games = new List<GameEntry> { new GameEntry { path = @"C:\A\Game.exe" } };
        need(Shell.NvArguments("apply",games,false,"10240") == "apply --exe \"Game.exe\" --global-cache 10240 --elevate"
            && Shell.NvArguments("apply",games,true,"10240") == "apply --exe \"Game.exe\" --take --global-cache 10240 --elevate"
            && Shell.NvArguments("global",null,false,"restore=none") == "global --global-cache restore=none --elevate"
            && Shell.NvArguments("show",games,false,"10240") == "show" && Shell.NvArguments("remove",games,false,"10240") == "remove --elevate"
            && Shell.NvArguments("apply",games) == "apply --exe \"Game.exe\" --elevate","the order on apply's and global's lines only");
        foreach (var bad in new[]{null,"","0","-1","abc","4294967295","10 GB","restore=","restore=4GB","restore=0x123456789","restore=0x"})
            need(Throws<FormatException>(() => NvGlobalOrder.Parse(bad)),"order refused: " + (bad ?? "null"));
        need(NvGlobalOrder.Parse("restore=0x00001000").Previous == 0x1000 && !NvGlobalOrder.Parse("restore=none").Previous.HasValue && NvGlobalOrder.Parse("10240").AtLeast == 0x2800,"orders read");
        string fp = Shell.NvFingerprint(games);
        need(Shell.NvPlan("ok",fp,fp,false,true) == "apply" && Shell.NvPlan("ok",fp,fp,false,false) == "none" && Shell.NvPlan("ok","declined:" + fp,fp,false,true) == "none"
            && Shell.NvPlan("unread",fp,fp,false,false) == "none" && Shell.NvPlan("missing",fp,fp,false,true) == "apply","under 10 GB before a game: applied again, never after a refusal");
        need(NvGlobalCache.Below("none") && NvGlobalCache.Below("0x00001000") && !NvGlobalCache.Below("0x00002800") && !NvGlobalCache.Below("0x00004000")
            && !NvGlobalCache.Below("0xFFFFFFFF") && !NvGlobalCache.Below(null) && !NvGlobalCache.Below("garbage"),"under 10 GB, as read");

        need(Shell.NvGlobalRaiseFor(true,false) == null && Shell.NvGlobalRaiseFor(false,true) == null && Shell.NvGlobalRaiseFor(true,true) == "10240","no NVIDIA, or the switch off: nothing asked");
        var en = new Locale("en");
        Func<long,string> size = b => (b >> 30) + " GiB";
        need(Requirements.DriverShaderCacheCheck(false,"none",true,en,size,"S","R") == null && Requirements.DriverShaderCacheCheck(false,"0x00002800",false,en,size,"S","R") == null,
            "no NVIDIA: no line");

        var mine = new Preferences { data = Path.Combine(root,"data"), cache = Path.Combine(root,"cache") };
        need(mine.nvGlobalCache && mine.nvGlobalCachePrevious == null,"on by default, nothing to give back");
        string folder = Path.Combine(root,"nvglobal"); Directory.CreateDirectory(folder);
        mine.nvGlobalCachePrevious = "0x00001000"; mine.Write(folder);
        string file = Path.Combine(folder,"settings");
        var json = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(file));
        need(json["nvGlobalCachePrevious"] as string == "0x00001000" && Preferences.Load(folder).nvGlobalCachePrevious == "0x00001000","the value kept under the uninstall's name");
        json.Remove("nvGlobalCache"); json["nvGlobalCachePrevious"] = "4 GB";
        File.WriteAllText(file,Files.Json.Serialize(json));
        var older = Preferences.Load(folder);
        need(older.nvGlobalCache && older.nvGlobalCachePrevious == null,"settings from before: on; a value the driver cannot take dropped");
        json["nvGlobalCachePrevious"] = "none"; File.WriteAllText(file,Files.Json.Serialize(json));
        drs = new FakeDrs(); NvProfile.Global(drs,raise);
        string atUninstall = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(file))["nvGlobalCachePrevious"] as string;
        r = NvProfile.Global(drs,restore(atUninstall));
        need(r.GlobalAction == "restored" && !drs.Global.ContainsKey(id) && drs.FindProfile(NvProfileTable.ProfileName) == IntPtr.Zero,"the uninstall: unset again, nothing else written");
        drs = new FakeDrs(); drs.Global[id] = 0x1000;
        kept = Shell.NvGlobalKept(null,0,NvProfile.Apply(drs,null,NvProfile.Recommended,false,raise).Text());
        r = NvProfile.Global(drs,restore(kept));
        need(r.GlobalAction == "restored" && drs.Global[id] == 0x1000 && drs.FindProfile(NvProfileTable.ProfileName) != IntPtr.Zero,"the uninstall: 4 GB given back, the profile left to its own removal");

        var full = Requirements.DriverShaderCacheCheck(true,"0x00002800",true,en,size,"S","R");
        need(full != null && full.Key == "driverShaderCache" && full.State == CheckState.Ok && full.Value == "10 GiB" && String.IsNullOrEmpty(full.Advice) && full.Label == en.T("checkNvGlobalCache"),"10 GB: OK");
        var unlimited = Requirements.DriverShaderCacheCheck(true,"0xFFFFFFFF",false,en,size,"S","R");
        need(unlimited.State == CheckState.Ok && unlimited.Value == en.T("nvGlobalUnlimited") && Requirements.DriverShaderCacheCheck(true,"0x00004000",false,en,size,"S","R").State == CheckState.Ok,
            "unlimited or 16 GB: OK, the switch off or not");
        string switchPath = "Settings › This PC › " + en.T("nvGlobalCache"), repairPath = "Settings › This PC › " + en.T("nvRepairRow");
        var off = Requirements.DriverShaderCacheCheck(true,"none",false,en,size,switchPath,repairPath);
        need(off.State == CheckState.Warn && off.Value == en.T("nvGlobalDefault") && off.Advice == en.T("adviceNvGlobalOff",switchPath) && off.Advice.Contains(switchPath),
            "the switch off, under 10 GB: a soft warning to the switch");
        var low = Requirements.DriverShaderCacheCheck(true,"0x00001000",true,en,size,switchPath,repairPath);
        need(low.State == CheckState.Warn && low.Value == "4 GiB" && low.Advice == en.T("adviceNvGlobalOn",repairPath),"the switch on, under 10 GB: a soft warning to Repair");
        need(Requirements.Verdict(new[]{full,off,low}) == CheckState.Warn && Requirements.DriverShaderCacheCheck(true,null,true,en,size,"S","R") == null
            && Requirements.DriverShaderCacheCheck(true,"garbage",true,en,size,"S","R") == null,"never more than a soft warning; no line before a reading");

        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            foreach (var key in new[]{"nvGlobalCache","checkNvGlobalCache","nvGlobalDefault","nvGlobalUnlimited","nvGlobalNow","adviceNvGlobalOff","adviceNvGlobalOn","nvGlobalDeclined","nvGlobalFailed"})
                need(l.Strings.ContainsKey(key) && l.T(key,"x").Trim().Length > 0,key + " in " + code);
            need(l.T("nvGlobalNow","7 GiB").Contains("7 GiB") && l.T("adviceNvGlobalOff","A › B").Contains("A › B") && l.T("adviceNvGlobalOn","A › B").Contains("A › B")
                && l.T("nvGlobalFailed","E1").Contains("E1"),"the values in the words in " + code);
            string label = l.T("checkNvGlobalCache");
            need(l.T("nvGlobalCache").StartsWith(label,StringComparison.Ordinal) && l.T("nvGlobalCache").Contains("10") && !l.T("nvGlobalNow","x").Contains(label)
                && !l.T("nvGlobalDeclined").Contains(label) && !l.T("nvGlobalFailed","x").Contains(label),"sober words in " + code);
        }
        Console.WriteLine("nvGlobalCache: the driver's global shader cache raised to 10 GB when smaller, never lowered, its value before kept and given back (switch off, uninstall), one request with apply, nothing without NVIDIA, the PC check's line, every language");
    }
    static void NvRepairChecks(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("nvRepair: " + what); };
        string profile = Path.Combine(root,"repair");
        string local = Path.Combine(profile,"Local"), roaming = Path.Combine(profile,"Roaming"), programs = Path.Combine(local,"Programs");
        Directory.CreateDirectory(roaming);
        string oldCache = Path.Combine(local,"Before","cache"), oldData = Path.Combine(local,"Before","data");
        FormerSignCache(oldCache); FormerPut(Path.Combine(oldCache,"shared","blobs","b1"),"blob");
        FormerSignData(oldData);
        string save = Path.Combine(oldData,"7952987A","saves","SARC0000~0","v1","slot"), storage = Path.Combine(oldData,"7952987A","storage","settings","s");
        string oldLog = Path.Combine(oldData,"7952987A","logs","old.log");
        FormerPut(oldLog,"log");
        string build = Path.Combine(programs,"Older-Build");
        FormerPut(Path.Combine(build,"native","shader-replace","a.dxil"),"dxil"); FormerPut(Path.Combine(build,"native","D3D12","D3D12Core.dll"),"dll");
        FormerPut(Path.Combine(build,"readme.txt"),"old");
        string other = Path.Combine(local,"Other");
        FormerPut(Path.Combine(other,"cache","series-x","pipelines","created-pipelines.bin"),"not ours");
        FormerPut(Path.Combine(other,"data","12345678","saves","x"),"theirs");
        FormerPut(Path.Combine(other,"shader-replace","b.dxil"),"theirs");
        string today = Path.Combine(local,"Coroq","cache"); FormerSignCache(today);
        string current = Path.Combine(programs,"Current");
        FormerPut(Path.Combine(current,"native","shader-replace","a.dxil"),"dxil"); FormerPut(Path.Combine(current,"native","D3D12","D3D12Core.dll"),"dll");
        string chosen = Path.Combine(local,"Chosen","cache"); FormerSignCache(chosen);
        var protect = new[]{ current, Path.Combine(roaming,"Coroq"), chosen, null, "" };
        Func<string> snapshot = () => String.Join("\n",Directory.GetFileSystemEntries(profile,"*",SearchOption.AllDirectories).OrderBy(e => e,StringComparer.Ordinal)
            .Select(e => e + (File.Exists(e) ? "=" + File.ReadAllText(e) : "")));
        var logged = new List<string>();
        string before = snapshot();
        var found = Leftovers.Find(new[]{local,roaming,programs},protect,logged.Add);
        need(found.Count == 3 && found.Any(f => f.Kind == "cache" && Files.Names.Equals(f.Path,oldCache) && !f.Saves && f.Bytes > 0)
            && found.Any(f => f.Kind == "data" && Files.Names.Equals(f.Path,oldData) && f.Saves) && found.Any(f => f.Kind == "build" && Files.Names.Equals(f.Path,build)),
            "found by what they hold: " + String.Join(", ",found.Select(f => f.Kind + " " + f.Path)));
        need(snapshot() == before,"finding reads only");
        string both = Path.Combine(programs,"Both");
        FormerPut(Path.Combine(both,"native","shader-replace","a.dxil"),"dxil"); FormerPut(Path.Combine(both,"native","D3D12","D3D12Core.dll"),"dll"); FormerSignCache(Path.Combine(both,"cache"));
        var twice = Leftovers.Find(new[]{programs},protect,null);
        need(twice.Count(f => Files.Within(f.Path,both)) == 1 && twice.Any(f => f.Kind == "build" && Files.Names.Equals(f.Path,both)),"a build with its cache found once");
        Files.RemoveTree(both);
        var no = Leftovers.Remove(found,false,() => false,logged.Add);
        need(no.Refused && no.Folders == 0 && no.Kept == 0 && snapshot() == before,"the player's no respected");
        var busy = Leftovers.Remove(found,true,() => true,logged.Add);
        need(busy.Busy && busy.Folders == 0 && snapshot() == before,"nothing removed while an engine runs");
        string saved = File.ReadAllText(save), stored = File.ReadAllText(storage);
        var yes = Leftovers.Remove(found,true,() => false,logged.Add);
        need(yes.Folders == 3 && yes.Kept == 0 && yes.Saves && yes.Bytes > 0,"removed: " + yes.Folders + " folders, " + yes.Kept + " kept");
        need(!Directory.Exists(oldCache) && !Directory.Exists(build) && !File.Exists(oldLog),"the leftovers gone");
        need(File.ReadAllText(save) == saved && File.ReadAllText(storage) == stored,"the saves and the title's storage never touched");
        need(File.Exists(Path.Combine(other,"cache","series-x","pipelines","created-pipelines.bin")) && File.Exists(Path.Combine(other,"data","12345678","saves","x"))
            && File.Exists(Path.Combine(other,"shader-replace","b.dxil")) && Directory.Exists(today) && File.Exists(Path.Combine(current,"native","D3D12","D3D12Core.dll")) && Directory.Exists(chosen),
            "another program's, Coroq's own, the launcher's and the settings' folders untouched");
        need(!Leftovers.Find(new[]{local,roaming,programs},protect,null).Any(),"a folder with only saves left not offered again");
        FormerSignCache(oldCache);
        var again = Leftovers.Find(new[]{local},protect,null);
        need(again.Count == 1,"found again");
        File.Delete(Path.Combine(oldCache,"series-x","pipelines","created-pipelines.bin"));
        FormerPut(Path.Combine(oldCache,"series-x","pipelines","created-pipelines.bin"),"changed");
        var changed = Leftovers.Remove(again,true,() => false,null);
        need(changed.Folders == 0 && changed.Kept == 1 && File.Exists(Path.Combine(oldCache,"series-x","pipelines","created-pipelines.bin")),"a folder no longer ours left in place");
        need(logged.Count >= 3 && logged.All(l => l.IndexOf("Before",StringComparison.OrdinalIgnoreCase) < 0 && l.IndexOf("Older-Build",StringComparison.OrdinalIgnoreCase) < 0),"the folders never named in the log");
        Console.WriteLine("nvRepair: old installations found by their content, read only; a no and a running engine respected; on a yes all but the saves removed, another program's and Coroq's own untouched");
    }
    static bool Throws<T>(Action act) where T : Exception {
        try { act(); } catch (T) { return true; }
        return false;
    }
    static readonly System.Text.RegularExpressions.Regex LooseMark = new System.Text.RegularExpressions.Regex(@" [:;?!\u00BB%]|(?<![\s?!.\u2026])[:;?!\u00BB%](?=\s|$)|\u00AB(?![\u00A0\u202F])");
    static IEnumerable<string> ArgumentsIn(string text) {
        return System.Text.RegularExpressions.Regex.Matches(text,@"\{[0-9]+[^}]*\}")
            .Cast<System.Text.RegularExpressions.Match>().Select(m => m.Value).Distinct().OrderBy(v => v);
    }

    static void SharedLanguage(string home) {
        Check(Locale.Resolve("system","pl-PL") == (InterfaceLanguages.Extended ? "pl" : "en"));
        foreach (string tag in new[]{ "zh", "zh-CN", "ZH_Hans_CN", "zh-SG" })
            Check(Locale.Resolve("system",tag) == (InterfaceLanguages.Extended ? "zh-CN" : "en"));
        foreach (string tag in new[]{ "zh-TW", "zh-HK", "zh-MO", "zh-Hant" }) Check(Locale.Resolve("system",tag) == "en");
        Check(Locale.Clean("zh-cn") == (InterfaceLanguages.Extended ? "zh-CN" : "system"));
        Check(Locale.Clean("PL") == (InterfaceLanguages.Extended ? "pl" : "system"));
        Check(Locale.Resolve("system","fr-CA") == "fr" && Locale.Resolve("system","pt-PT") == "pt-BR" && Locale.Resolve("system","ja-JP") == "en");
        Check(Locale.Resolve("de","fr-FR") == "de" && Locale.Resolve("unknown","es-MX") == "es" && Locale.Resolve(null,"it") == "it");
        Check(Locale.Resolve("system","frr-DE") == "en" && Locale.Resolve("pt-br","en-US") == "pt-BR");
        Check(Locale.Clean("FR") == "fr" && Locale.Clean("klingon") == "system" && Locale.Clean(null) == "system");
        Check(new Locale("system","de-AT").Code == "de" && new Locale("es","fr-FR").Code == "es");
        string path = GraphicsSettings.PathIn(home);
        if (File.Exists(path)) File.Delete(path);
        Check(GraphicsSettings.LanguageIn(home) == null);
        var g = GraphicsSettings.Ensure(home,"it");
        Check(g.Language == "it" && GraphicsSettings.LanguageIn(home) == "it");
        var json = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
        Check((string)json["language"] == "it");
        foreach (string tag in Locale.Codes) {
            GraphicsSettings.SaveLanguage(home,tag);
            Check(GraphicsSettings.LanguageIn(home) == tag);
        }
        json["language"] = "pt-BR"; json["panel_only"] = "kept";
        File.WriteAllText(path,Files.Json.Serialize(json));
        Check(GraphicsSettings.LanguageIn(home) == "pt-BR");
        GraphicsSettings.SaveLanguage(home,"de");
        json = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
        Check((string)json["language"] == "de" && (string)json["panel_only"] == "kept" && (string)json["upscaler"] == "dlss");
        json["language"] = "tlh"; File.WriteAllText(path,Files.Json.Serialize(json));
        Check(GraphicsSettings.LanguageIn(home) == "system");
        json.Remove("language"); File.WriteAllText(path,Files.Json.Serialize(json));
        Check(GraphicsSettings.LanguageIn(home) == null && GraphicsSettings.Ensure(home,"fr").Language == "fr");
        Check(GraphicsSettings.Load(home).Upscaler == "dlss" && (string)Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path))["panel_only"] == "kept");
        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            foreach (var key in new[]{"updatesUnavailable","reportNothingSent","updatePackage","updateHeld","updateFolderUnwritable","updateRolledBack","system","languageHint","homeUnwritable","homeFallback","cacheUnwritable","dataUnwritable","graphicsUnwritable","rayTracing"})
                Check(l.Strings.ContainsKey(key) && l.T(key,"a","b","c").Length > 0);
        }
        var en = new Locale("en");
        Check(en.Error(new Problem("cacheUnwritable",@"C:\cache","Access is denied.")).Contains(@"C:\cache") && en.Error(new IOException("raw")).Contains("raw"));
    }
    static void LaunchCommand(string root,string home,Preferences p) {
        var game = new Installation { Image = Path.Combine(root,"bin","sample.exe"), Root = root };
        Check(Product.Arguments(game,"series-x").Contains("--console series-x --"));
        Check(Product.Arguments(game,"series-s").Contains("--console series-s --"));
        Check(Product.Arguments(game,null).StartsWith("play --console series-x -- \""));
        var g = GraphicsSettings.Defaults();
        var start = new System.Diagnostics.ProcessStartInfo();
        Check(!new Preferences().mipTiming);
        Product.SetMipTiming(start,false);
        Check(!start.EnvironmentVariables.ContainsKey(Product.MipTimingVariable));
        Product.SetMipTiming(start,true);
        Check(start.EnvironmentVariables[Product.MipTimingVariable] == "1");
        start.EnvironmentVariables[Product.MipTimingVariable] = "0";
        Product.SetMipTiming(start,true);
        Check(start.EnvironmentVariables[Product.MipTimingVariable] == "0");
        start.EnvironmentVariables.Remove(Product.MipTimingVariable);
        string before = Environment.GetEnvironmentVariable("COROQ_FRAME_INTERVAL_MS");
        try {
            Environment.SetEnvironmentVariable("COROQ_FRAME_INTERVAL_MS",null);
            start.EnvironmentVariables.Remove("COROQ_FRAME_INTERVAL_MS");
            g.Cap = 60; g.Apply(start,GraphicsSettings.PathIn(home));
            Check(start.EnvironmentVariables["COROQ_GRAPHICS_FILE"] == GraphicsSettings.PathIn(home) && !start.EnvironmentVariables.ContainsKey("COROQ_FRAME_INTERVAL_MS"));
        } finally { Environment.SetEnvironmentVariable("COROQ_FRAME_INTERVAL_MS",before); }
        var card = new System.Diagnostics.ProcessStartInfo();
        foreach (string name in Product.CardDiagnosticVariables) card.EnvironmentVariables.Remove(name);
        Product.ApplyCardDiagnostics(card,false);
        Check(Product.CardDiagnosticVariables.All(name => !card.EnvironmentVariables.ContainsKey(name)));
        Product.ApplyCardDiagnostics(card,true);
        Check(Product.CardDiagnosticVariables.All(name => card.EnvironmentVariables[name] == "1" && AgentPolicy.IsHeavy(name)));
        card.EnvironmentVariables[Product.GpuMarkersVariable] = "0";
        Product.ApplyCardDiagnostics(card,true);
        Check(card.EnvironmentVariables[Product.GpuMarkersVariable] == "0" && card.EnvironmentVariables[Product.GpuMarkersFlushVariable] == "1");
        AgentPolicy.CleanStart(card);
        Check(Product.CardDiagnosticVariables.All(name => !card.EnvironmentVariables.ContainsKey(name)));
        string file = Path.Combine(root,"not-a-folder"); File.WriteAllText(file,"x");
        try { Files.Probe(file,"cacheUnwritable"); Check(false); }
        catch (Problem e) { Check(e.Message == "cacheUnwritable" && (string)e.Args[0] == file && ((string)e.Args[1]).Length > 0); }
        Files.Probe(Path.Combine(root,"fresh","cache"),"cacheUnwritable");
        Check(Directory.Exists(Path.Combine(root,"fresh","cache")) && Directory.GetFiles(Path.Combine(root,"fresh","cache")).Length == 0);
        string refused;
        Check(App.Home(Path.Combine(root,"home-ok"),out refused) == Path.Combine(root,"home-ok") && refused == null);
        string fallback = App.Home(Path.Combine(file,"Coroq"),out refused);
        Check(refused != null && fallback != Path.Combine(file,"Coroq") && Directory.Exists(fallback));
        Check(App.LockHome(new[]{ Path.Combine(file,"Coroq"), Path.Combine(root,"lock-next") }) == Path.Combine(root,"lock-next"));
    }
    static void CurrentEngine(string root,string home,Preferences p) {
        string native = Path.Combine(root,"native-menu"); Directory.CreateDirectory(native);
        Directory.CreateDirectory(Path.Combine(native,"D3D12"));
        try { Engine.Check(native); Check(false); }
        catch (Problem e) { Check(e.Message == "engineShadersMissing" && (string)e.Args[0] == Path.Combine(native,"shader-replace")); }
        Directory.CreateDirectory(Path.Combine(native,"shader-replace")); File.WriteAllText(Path.Combine(native,"shader-replace","a.dxil"),"");
        try { Engine.Check(native); Check(false); }
        catch (Problem e) { Check(e.Message == "engineAgilityMissing" && (string)e.Args[0] == Path.Combine(native,"D3D12")); }
        File.WriteAllText(Path.Combine(native,"D3D12","D3D12Core.dll"),"");
        string bare = Directory.CreateDirectory(Path.Combine(root,"system-bare")).FullName;
        try { Engine.Check(native,bare); Check(false); }
        catch (Problem e) { Check(e.Message == "engineRuntimeMissing" && (string)e.Args[0] == "msvcp140.dll, vcruntime140.dll, vcruntime140_1.dll"); }
        foreach (var name in Engine.Runtime) File.WriteAllText(Path.Combine(name == "msvcp140.dll" ? bare : native,name),"");
        Engine.Check(native,bare);
        File.Delete(Path.Combine(bare,"msvcp140.dll"));
        try { Engine.Check(native,bare); Check(false); }
        catch (Problem e) { Check(e.Message == "engineRuntimeMissing" && (string)e.Args[0] == "msvcp140.dll"); }
        File.WriteAllText(Path.Combine(native,"msvcp140.dll"),""); Engine.Check(native,bare);
        Check(!Engine.HasDlss(native) && !Engine.HasFsr(native));
        Directory.CreateDirectory(Path.Combine(native,"streamline")); File.WriteAllText(Path.Combine(native,"streamline","nvngx_dlss.dll"),"");
        Directory.CreateDirectory(Path.Combine(native,"fsr")); Check(Engine.HasDlss(native) && Engine.HasFsr(native));
        Check(Engine.CacheFor(p.cache,"series-s") == Path.Combine(p.cache,"series-s") && Engine.CacheFor(p.cache,null) == Path.Combine(p.cache,"series-x"));
        Check(!Engine.Recorded(p.cache,"series-x"));
        string blobs = Path.Combine(p.cache,"series-x","pipelines","series-x");
        Directory.CreateDirectory(blobs); Check(!Engine.Recorded(p.cache,"series-x"));
        File.WriteAllText(Path.Combine(blobs,"warm-keys.txt"),"k");
        Check(!Engine.Recorded(p.cache,"series-x") && Engine.CacheUsed(p.cache,"series-x"));
        File.WriteAllBytes(Path.Combine(blobs,Engine.PipelinesFile),System.Text.Encoding.ASCII.GetBytes("VICPSOS1").Concat(new byte[]{4,0,0,0,1,2,3,4}).ToArray());
        Check(Engine.Recorded(p.cache,"series-x") && !Engine.Recorded(p.cache,"series-s"));
        var game = new Installation { Image = Path.Combine(root,"bin","sample.exe"), Root = root };
        var start = new System.Diagnostics.ProcessStartInfo();
        Product.Configure(start,game,p,new Locale("en"),true,null,"series-s");
        Check(start.EnvironmentVariables["COROQ_NOTICE_FILE"] == UpdateStore.Current.NoticePath);
        Check(start.EnvironmentVariables["COROQ_GAME_DIR"] == root && start.EnvironmentVariables["COROQ_CACHE_DIR"] == Path.Combine(p.ActiveCache,"series-s") &&
              start.EnvironmentVariables["COROQ_DATA_DIR"] == p.ActiveData && start.EnvironmentVariables["COROQ_PIPELINE_PRECOMPILE"] == "1" &&
              start.EnvironmentVariables["COROQ_LANGUAGE"] == "en" && start.EnvironmentVariables["COROQ_RELEASE"] == Product.Version);
        Check(Precompile.Arguments("precompile --check","series-s") == "precompile --check --console series-s" && Precompile.Arguments("precompile",null) == "precompile --console series-x");
        Check(Precompile.HasRecipes(p.cache) && Precompile.HasRecipes(p.cache,"series-x") && !Precompile.HasRecipes(p.cache,"series-s"));
        var g = GraphicsSettings.Defaults();
        Check(g.MenuFrameRate == "0" && g.Cap == 0);
        foreach (string ours in new[]{"75","80","90","120","144"}) { g.MenuFrameRate = ours; Check(g.Cap.ToString() == ours && g.TitleFrameRate == null && g.MenuFrameRate == ours); }
        g.MenuFrameRate = "0"; Check(g.Cap == 0 && g.MenuFrameRate == "0");
        g.MenuFrameRate = "40"; Check(g.Cap == 30 && g.TitleFrameRate == "40" && g.MenuFrameRate == "40");
        g.MenuFrameRate = null; Check(g.Cap == 30 && g.TitleFrameRate == null && g.MenuFrameRate == null);
        g.Cap = 60; Check(g.MenuFrameRate == "60");
        g.MenuFrameRate = "60";
        g.Resolution = "1920x1080"; g.Sharpen = 0.4; g.FrameGeneration = "3x"; g.FrameMultiplier = 3; g.FrameGenerator = "dlss"; g.TextureDetail = 1;
        g.SetTitleChoice("gamma","20"); g.SetTitleChoice("motion_blur","off");
        string engineHome = Path.Combine(root,"engine-home"), file = GraphicsSettings.PathIn(engineHome);
        g.Save(engineHome,"launcher");
        var json = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(file));
        var title = (Dictionary<string,object>)json["title_settings"];
        Check((int)json["frame_rate_cap"] == 30 && (string)title["frame_rate"] == "60" && (string)title["resolution"] == "1920x1080");
        Check((string)title["gamma"] == "20" && (string)title["motion_blur"] == "off");
        Check(Convert.ToDouble(json["sharpen"]) == 0.4 && (string)json["frame_generation"] == "3x" && (int)json["frame_generation_multiplier"] == 3);
        Check((string)json["frame_generator"] == "dlss" && (int)json["texture_detail"] == 1);
        var back = GraphicsSettings.Load(engineHome);
        Check(back.Resolution == "1920x1080" && Math.Abs(back.Sharpen - 0.4) < 1e-9 && back.FrameMultiplier == 3 && back.FrameGenerator == "dlss");
        Check(back.TextureDetail == 1);
        Check(back.TitleChoice("gamma",GraphicsSettings.TitlePicture.First(t => t.Key == "gamma").Value) == "20" && back.TitleChoice("taa",new[]{"0","1","2"}) == null);
        Check(GraphicsSettings.TitlePicture.All(t => t.Value.Length > 0) && GraphicsSettings.Resolutions[0] == null && GraphicsSettings.MenuFrameRates[0] == null);
        back.FrameGenerator = null; back.ConsoleImage(); back.Save(engineHome,"launcher");
        json = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(file));
        Check((GraphicsSettings.Migrates ? json.ContainsKey("frame_generator") && json["frame_generator"] == null : !json.ContainsKey("frame_generator"))
            && (int)json["texture_detail"] == 0 && ((Dictionary<string,object>)json["title_settings"]).Count == 0);
        var reread = GraphicsSettings.Load(engineHome);
        Check(reread.TextureDetail == 0 && reread.FrameGenerator == null);
        json["texture_detail"] = 7; json["frame_generation_multiplier"] = 2.5; json["frame_generator"] = "other"; json["sharpen"] = "x";
        File.WriteAllText(file,Files.Json.Serialize(json));
        reread = GraphicsSettings.Load(engineHome);
        Check(reread.TextureDetail == 0 && reread.FrameMultiplier == 2 && reread.FrameGenerator == null && reread.Sharpen == 0);
    }
    static byte[] StandInExe() {
        var pe = new byte[0x400];
        pe[0] = (byte)'M'; pe[1] = (byte)'Z';
        BitConverter.GetBytes((uint)0x80).CopyTo(pe,0x3C);
        pe[0x80] = (byte)'P'; pe[0x81] = (byte)'E'; pe[0x82] = 0; pe[0x83] = 0;
        BitConverter.GetBytes((ushort)0x8664).CopyTo(pe,0x84);
        BitConverter.GetBytes((ushort)1).CopyTo(pe,0x86);
        BitConverter.GetBytes((ushort)0xF0).CopyTo(pe,0x94);
        BitConverter.GetBytes((ushort)0x0022).CopyTo(pe,0x96);
        int o = 0x98;
        BitConverter.GetBytes((ushort)0x20B).CopyTo(pe,o);
        pe[o + 2] = 1;
        BitConverter.GetBytes((uint)0x200).CopyTo(pe,o + 4);
        BitConverter.GetBytes((uint)0x1000).CopyTo(pe,o + 0x10);
        BitConverter.GetBytes((uint)0x1000).CopyTo(pe,o + 0x14);
        BitConverter.GetBytes((ulong)0x140000000).CopyTo(pe,o + 0x18);
        BitConverter.GetBytes((uint)0x1000).CopyTo(pe,o + 0x20);
        BitConverter.GetBytes((uint)0x200).CopyTo(pe,o + 0x24);
        BitConverter.GetBytes((ushort)6).CopyTo(pe,o + 0x28);
        BitConverter.GetBytes((ushort)6).CopyTo(pe,o + 0x30);
        BitConverter.GetBytes((uint)0x2000).CopyTo(pe,o + 0x38);
        BitConverter.GetBytes((uint)0x200).CopyTo(pe,o + 0x3C);
        BitConverter.GetBytes((ushort)2).CopyTo(pe,o + 0x44);
        BitConverter.GetBytes((ulong)0x100000).CopyTo(pe,o + 0x48);
        BitConverter.GetBytes((ulong)0x1000).CopyTo(pe,o + 0x50);
        BitConverter.GetBytes((ulong)0x100000).CopyTo(pe,o + 0x58);
        BitConverter.GetBytes((ulong)0x1000).CopyTo(pe,o + 0x60);
        BitConverter.GetBytes((uint)16).CopyTo(pe,o + 0x6C);
        int s = 0x188;
        Encoding.ASCII.GetBytes(".text").CopyTo(pe,s);
        BitConverter.GetBytes((uint)0x10).CopyTo(pe,s + 8);
        BitConverter.GetBytes((uint)0x1000).CopyTo(pe,s + 12);
        BitConverter.GetBytes((uint)0x200).CopyTo(pe,s + 16);
        BitConverter.GetBytes((uint)0x200).CopyTo(pe,s + 20);
        BitConverter.GetBytes((uint)0x60000020).CopyTo(pe,s + 36);
        pe[0x200] = 0xC3;
        return pe;
    }
    static void LaunchEngine(string root,string home) {
        string folder = Path.Combine(root,"title"); Directory.CreateDirectory(folder);
        File.WriteAllText(Path.Combine(folder,"MicrosoftGame.config"),
            "<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllBytes(Path.Combine(folder,"title.exe"),StandInExe());
        var game = Installation.Select(folder);
        var p = new Preferences { cache = Path.Combine(root,"cache"), data = Path.Combine(root,"data") };
        var locale = new Locale("en");
        var graphics = GraphicsSettings.Ensure(home,"en");
        var start = Product.Command(game,p,locale,true,null,"series-s");
        graphics.Apply(start,GraphicsSettings.PathIn(home));
        string appdata = Path.Combine(root,"appdata"); Directory.CreateDirectory(Path.Combine(appdata,"Indica"));
        start.EnvironmentVariables["APPDATA"] = appdata;
        Console.WriteLine("engine folder: " + Engine.Folder);
        Console.WriteLine("play command: " + start.FileName + " " + start.Arguments);
        foreach (string key in new[]{"COROQ_GAME_DIR","COROQ_CACHE_DIR","COROQ_DATA_DIR","COROQ_GRAPHICS_FILE","COROQ_PIPELINE_PRECOMPILE"})
            Console.WriteLine("  " + key + "=" + start.EnvironmentVariables[key]);
        var config = new System.Diagnostics.ProcessStartInfo(Product.EngineIn(Engine.Folder),"config") { UseShellExecute = false, CreateNoWindow = true,
            RedirectStandardOutput = true, RedirectStandardError = true, WorkingDirectory = Engine.Folder };
        foreach (System.Collections.DictionaryEntry e in start.EnvironmentVariables) config.EnvironmentVariables[(string)e.Key] = (string)e.Value;
        using (var child = System.Diagnostics.Process.Start(config)) {
            var output = child.StandardOutput.ReadToEndAsync(); string error = child.StandardError.ReadToEnd();
            if (!child.WaitForExit(60000)) { try { child.Kill(); } catch (InvalidOperationException) {} throw new TimeoutException("engine config"); }
            Console.WriteLine("engine config (exit " + child.ExitCode + "):"); Console.WriteLine(output.Result.Trim()); if (error.Trim().Length > 0) Console.WriteLine(error.Trim());
        }
        using (var child = System.Diagnostics.Process.Start(start)) {
            var journal = child.StandardOutput.ReadToEndAsync();
            string error = child.StandardError.ReadToEnd();
            if (!child.WaitForExit(120000)) { try { child.Kill(); } catch (InvalidOperationException) {} throw new TimeoutException("play"); }
            Console.WriteLine("play command exit " + child.ExitCode + ": " + error.Trim());
            Console.WriteLine("journal window lines: " + journal.Result.Split('\n').Length);
        }
        string log = Path.Combine(appdata,"Indica","session.log");
        Console.WriteLine("engine output (session.log):");
        Console.WriteLine(File.Exists(log) ? File.ReadAllText(log).Trim() : "(none)");
        Check(File.Exists(log) && File.ReadAllText(log).Trim().Length > 0);
    }
    static void OverlayKeyFile(string home) {
        foreach (var k in OverlayKey.Named)
            Check(OverlayKey.Parse(k.Key) == k.Value && OverlayKey.Parse(k.Key.ToLowerInvariant()) == k.Value && OverlayKey.Allowed(k.Value) && OverlayKey.Offered(k.Value) && OverlayKey.Name(k.Value) == k.Key);
        foreach (int vk in new[]{0x7A,0x78,0x79,0x76,0x77,0x24,0x0D,0x1B,0x09,0x08,0x20,0x25,0x26,0x27,0x28,0x10,0x11,0x12,0xA0,0xA5,0x5B,0x01,0xFF,'W','A','S','D','Z','X','H','M'})
            Check(!OverlayKey.Allowed(vk) && OverlayKey.Parse("0x" + vk.ToString("X2")) == null);
        Check(OverlayKey.Parse("F11") == null && OverlayKey.Parse("Home") == null && OverlayKey.Parse("0xBF") == 0xBF && OverlayKey.Parse("slash") == 0xBF && OverlayKey.Parse("nope") == null);
        Check(OverlayKey.Load(home) == OverlayKey.Insert);
        string path = OverlayKey.PathIn(home);
        OverlayKey.Save(home,0x7B);
        string fresh = File.ReadAllText(path);
        Check(fresh.Contains("[overlay]\nkey = \"F12\"\n") && OverlayKey.Load(home) == 0x7B && fresh.Contains("DpadDown = \"Down, Z\"")
            && fresh.Contains("LS = \"LShift, CapsLock\"") && fresh.Contains("RS = \"C, CapsLock\"") && fresh.Contains("Walk = \"LAlt\"")
            && fresh.Contains("RB = \"Mouse1, Q\"") && fresh.Contains("walk_scale = 0.4") && fresh.Contains("enabled = true"));
        string engine = "# Indica: the in-game panel's and the window's settings, written by the panel.\n# The graphics settings are in graphics.json, shared with the launcher.\n\n" +
            "[overlay]\nkey = \"Insert\"\ncorner = \"top-right\"\nopacity = 70\n\n[window]\nmode = \"fullscreen\"\nmaximized = false\n";
        File.WriteAllText(path,engine);
        OverlayKey.Save(home,0xBF);
        Check(File.ReadAllText(path) == engine.Replace("key = \"Insert\"","key = \"Slash\"") && OverlayKey.Load(home) == 0xBF);
        File.WriteAllText(path,"[keys]\nmenu = \"F2\"\n");
        Check(OverlayKey.Held(home,0x71) && !OverlayKey.Held(home,0x72));
        File.WriteAllText(path,"[window]\nmode = \"windowed\"\n[overlay]\ncorner = \"bottom-left\"\n");
        OverlayKey.Save(home,0x70);
        Check(File.ReadAllText(path) == "[window]\nmode = \"windowed\"\n[overlay]\nkey = \"F1\"\ncorner = \"bottom-left\"\n");
        Check(OverlayKey.Read("[overlay]\nkey = \"F11\"\n") == OverlayKey.Insert && OverlayKey.Read("[window]\nkey = \"F12\"\n") == OverlayKey.Insert);
        Check(OverlayKey.Read("[Overlay]\r\nKEY = 'x' \r\nkey = \"f13\" # chosen\r\n") == 0x7C);
        Reject(() => OverlayKey.Save(home,0x1B));
        Check(Directory.GetFiles(home,".indica-*").Length == 0);
        GraphicsSettings.Ensure(home,"en");
        string file = GraphicsSettings.PathIn(home);
        var raw = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(file));
        raw["console_request"] = "series-s"; raw["shadows"] = "reduced"; raw["ray_tracing"] = "off"; raw["volumetrics"] = "bogus"; raw["reflections"] = "reduced";
        File.WriteAllText(file,Files.Json.Serialize(raw));
        var g = GraphicsSettings.Load(home);
        Check(g.ConsoleRequest == "series-s" && g.Passes["shadows"] == "reduced" && g.Passes["ray_tracing"] == "off" && g.Passes["volumetrics"] == "console" && g.Passes["reflections"] == "console");
        var game = new GameEntry();
        Check(game.console == "series-x" && g.TakeConsoleRequest(game,home) && game.console == "series-s");
        var after = GraphicsSettings.Load(home);
        raw = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(file));
        Check(after.ConsoleRequest == null && raw.ContainsKey("console_request") && raw["console_request"] == null && (string)raw["shadows"] == "reduced" && (string)raw["volumetrics"] == "bogus");
        Check(!after.TakeConsoleRequest(game,home) && game.console == "series-s");
    }
    static void FrameGenChoices(string root) {
        var f = new FrameGen { RtxSeries = 50 };
        f.Available["dlss"] = true; foreach (var c in new[]{"2x","3x","4x"}) f.Accepts["dlss"].Add(c);
        foreach (var c in new[]{"off","2x","3x","4x"}) Check(f.Locked(c,null) == null && f.Locked(c,"dlss") == null);
        Check(f.Locked("8x",null) != null && f.Locked("2x","fsr") == "fgFsrSoon");
        foreach (var up in new[]{"dlss","fsr","xess"}) Check(FrameGen.NativeUpscaler("2x","off",up) == up && FrameGen.NativeUpscaler("dynamic","off",up) == up);
        foreach (var up in new[]{"dlss","fsr","xess","auto"}) Check(FrameGen.NativeUpscaler("4x",up,"dlss") == null);
        Check(FrameGen.NativeUpscaler("off","off","dlss") == null && FrameGen.NativeUpscaler(null,"off","dlss") == null && FrameGen.NativeUpscaler("2x","off","off") == null);
        string file = Path.Combine(root,"capabilities.json");
        Func<string,string,string> entry = (reason,id) => "{\"available\":false,\"reason\":" + (reason == null ? "null" : "\"" + reason + "\"") +
            ",\"reason_id\":" + (id == null ? "null" : "\"" + id + "\"") + ",\"multipliers\":{}}";
        Func<string,string,FrameGen> read = (dlss,fsr) => {
            File.WriteAllText(file,"{\"format\":\"coroq-capabilities\",\"version\":1,\"card\":{\"tier\":\"rtx40\",\"video_memory_mb\":24564}," +
                "\"frame_generation\":{\"generators\":{\"dlss\":" + dlss + ",\"fsr\":" + fsr + "}}}");
            return FrameGen.FromFile(file);
        };
        var notAsked = read(entry(null,"not_asked"),entry(null,"not_asked"));
        Check(!notAsked.Dlss && !notAsked.Fsr && notAsked.EngineReason.Count == 0 && !notAsked.HagsReason.HasValue && notAsked.RtxSeries == 40);
        var older = read(entry("the layer does not answer the title's upscaler, and the frame's depth and motion vectors come from its dispatch",null),entry("x",null));
        Check(older.EngineReason.Count == 1 && older.EngineReason["fsr"] == "x" && !older.HagsReason.HasValue);
        var refused = read(entry("frame generation needs a newer driver",null),entry(null,null));
        Check(refused.EngineReason["dlss"] == "frame generation needs a newer driver" && refused.HagsReason == false);
        var asked = read("{\"available\":true,\"reason\":null,\"reason_id\":null,\"multipliers\":{\"2x\":{\"accepted\":true,\"warnings\":[]},\"3x\":{\"accepted\":false}}}",entry(null,null));
        Check(asked.Dlss && asked.Accepts["dlss"].Contains("2x") && !asked.Accepts["dlss"].Contains("3x") && asked.EngineReason.Count == 0);
        File.Delete(file);
    }
    static void EngineGuard() {
        Check(Product.Classify(false,false) == EngineState.Live && Product.Classify(false,true) == EngineState.Ending);
        Check(Product.Classify(true,false) == EngineState.None && Product.Classify(true,true) == EngineState.None);
        Check(Product.StateOf(System.Diagnostics.Process.GetCurrentProcess().Id) == EngineState.Live);
        string system = Environment.GetFolderPath(Environment.SpecialFolder.System);
        Func<string,string,System.Diagnostics.Process> start = (exe,args) => System.Diagnostics.Process.Start(
            new System.Diagnostics.ProcessStartInfo(Path.Combine(system,exe),args) { UseShellExecute = false, CreateNoWindow = true });
        using (var ended = start("cmd.exe","/c exit 0")) {
            ended.WaitForExit();
            Check(Product.StateOf(ended.Id) == EngineState.None);
        }
        int ending = 0;
        for (int round = 0; round < 20; round++) {
            using (var stopped = start("PING.EXE","-n 30 127.0.0.1")) {
                Check(Product.StateOf(stopped.Id) == EngineState.Live);
                stopped.Kill();
                var state = Product.StateOf(stopped.Id);
                Check(state != EngineState.Live);
                if (state == EngineState.Ending) ending++;
                stopped.WaitForExit();
                Check(Product.StateOf(stopped.Id) == EngineState.None);
            }
        }
        Check(ending > 0);
    }
    static void GraphicsFile(string home) {
        var d = GraphicsSettings.Defaults();
        Check(d.Cap == 0 && d.Upscaler == "dlss" && d.DlssMode == "quality" && d.FrameGeneration == "off" && d.Reflex == "on" && d.RayTracingMode == null);
        Check(d.TitleFrameRate == null && d.Passes.Values.All(v => v == "console") && d.Language == "en" && d.ConsoleRequest == null && d.Recommended());
        var g = GraphicsSettings.Load(home); Check(!g.Exists && g.Upscaler == "dlss" && g.Recommended());
        g = GraphicsSettings.Ensure(home,"fr");
        string path = GraphicsSettings.PathIn(home);
        var json = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
        Check((string)json["format"] == "coroq-graphics" && (int)json["version"] == 1 && (int)json["frame_rate_cap"] == 0 && (string)json["upscaler"] == "dlss");
        Check((string)json["dlss_mode"] == "quality" && (string)json["reflex"] == "on" && json.ContainsKey("ray_tracing_mode") && json["ray_tracing_mode"] == null);
        Check(((json.Get("title_settings") as Dictionary<string,object>).Get("frame_rate") == null) && (string)json["shadows"] == "console" && (string)json["language"] == "fr");
        File.WriteAllText(path,"{\"format\":\"coroq-graphics\",\"version\":1}");
        g = GraphicsSettings.Load(home);
        Check(g.Exists && g.Upscaler == "off" && g.Reflex == "off" && g.DlssMode == "quality" && g.TitleFrameRate == null && g.Cap == 0 && !g.HasLanguage);
        json["overlay_corner"] = "top-left"; json["frame_rate_cap"] = 45; json["quality"] = "ultra"; json["upscaler"] = "dlss"; json["ray_tracing_mode"] = "EXACT";
        ((Dictionary<string,object>)json["title_settings"])["motion_blur"] = "off";
        File.WriteAllText(path,Files.Json.Serialize(json));
        g = GraphicsSettings.Load(home);
        Check(g.Cap == 0 && g.Quality == "balanced" && g.Upscaler == "dlss" && g.RayTracingMode == "console" && g.Refused.SequenceEqual(new[]{"frame_rate_cap"}));
        g.Cap = 60; g.TitleFrameRate = "40"; g.Save(home,"launcher");
        json = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
        var title = (Dictionary<string,object>)json["title_settings"];
        Check((string)json["overlay_corner"] == "top-left" && (int)json["frame_rate_cap"] == 60 && (string)json["updated_by"] == "launcher");
        Check((string)title["frame_rate"] == "40" && (string)title["motion_blur"] == "off" && (string)json["ray_tracing_mode"] == "EXACT" && (string)json["quality"] == "ultra");
        json = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
        json["dlss_mode"] = "ultra_performance"; json["skip_intro"] = "later-value"; File.WriteAllText(path,Files.Json.Serialize(json));
        g = GraphicsSettings.Load(home); Check(g.DlssMode == "ultra_performance" && (string)g.Field("skip_intro") == "later-value");
        g.Save(home,"launcher"); json = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
        Check((string)json["skip_intro"] == "later-value" && (string)json["dlss_mode"] == "ultra_performance");
        Check(!GraphicsSettings.Defaults().Written().ContainsKey("skip_intro") && GraphicsSettings.Defaults().TitleSettings.Keys.All(k => k == "frame_rate"));
        json = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
        json["dlss_mode"] = "custom"; json["render_scale"] = 60; File.WriteAllText(path,Files.Json.Serialize(json));
        g = GraphicsSettings.Load(home); Check(g.DlssMode == "custom" && g.RenderScale == 60);
        g.RenderScale = 55; g.Save(home,"launcher"); json = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
        Check((string)json["dlss_mode"] == "custom" && (int)json["render_scale"] == 55);
        foreach (int taken in new[]{ 33, 40, 49 }) {
            json["render_scale"] = taken; File.WriteAllText(path,Files.Json.Serialize(json));
            Check(GraphicsSettings.Load(home).RenderScale == taken);
        }
        json["render_scale"] = 32; File.WriteAllText(path,Files.Json.Serialize(json));
        Check(GraphicsSettings.Load(home).RenderScale == null);
        var half = GraphicsSettings.RenderSize(3840,2160,50); var two = GraphicsSettings.RenderSize(2560,1440,66);
        Check(half[0] == 1920 && half[1] == 1080 && two[0] == 1689 && two[1] == 950);
        var four = GraphicsSettings.RenderSize(3840,2160,100); var three = GraphicsSettings.RenderSize(3840,2160,75);
        Check(four[0] == 3840 && four[1] == 2160 && three[0] == 2880 && three[1] == 1620 && GraphicsSettings.Tiles(3840,2160) == 32400);
        Check(GraphicsSettings.MostTiles == 65535 && GraphicsSettings.RenderScaleMost(3840,2160) == 100 && GraphicsSettings.RenderScaleMost(3440,1440) == 100
            && GraphicsSettings.RenderScaleMost(5120,2160) == 100 && GraphicsSettings.RenderScaleMost(5120,2880) == 100);
        Check(GraphicsSettings.DlaaOffered(3840,2160) && GraphicsSettings.DlaaOffered(2560,1440) && GraphicsSettings.DlaaOffered(1920,1080)
            && GraphicsSettings.DlaaOffered(5120,2160) && GraphicsSettings.DlaaOffered(5120,2880));
        var big = GraphicsSettings.RenderSize(7680,4320,100);
        Check(!GraphicsSettings.DlaaOffered(7680,4320) && GraphicsSettings.RenderScaleMost(7680,4320) < 100
            && GraphicsSettings.Tiles(big[0],big[1]) <= GraphicsSettings.MostTiles && GraphicsSettings.Tiles(big[0],big[1]) > GraphicsSettings.MostTiles - 400);
        json["dlss_mode"] = "ultra_performance"; json.Remove("render_scale"); File.WriteAllText(path,Files.Json.Serialize(json));
        json = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
        json["frame_rate_cap"] = 120; json["dlss_preset"] = "k"; json["frame_generation_multiplier"] = 3; json["sharpen"] = 0.3;
        json["lod_bias"] = "auto"; json["adapter"] = "Card A"; json["vram_limit_mb"] = 8192;
        File.WriteAllText(path,Files.Json.Serialize(json));
        var lot3 = GraphicsSettings.Load(home);
        Check(lot3.Cap == 120 && Math.Abs(lot3.Sharpen - 0.3) < 1e-9 && lot3.Field("lod_bias") as string == "auto");
        lot3.Reflex = "on"; lot3.Save(home,"launcher");
        json = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
        Check((int)json["frame_rate_cap"] == 120 && (string)json["dlss_preset"] == "k" && (int)json["frame_generation_multiplier"] == 3 && (string)json["lod_bias"] == "auto");
        Check((string)json["adapter"] == "Card A" && (int)json["vram_limit_mb"] == 8192 && Convert.ToDouble(json["sharpen"]) == 0.3);
        lot3.ConsoleImage(); Check(lot3.Sharpen == 0 && lot3.Field("lod_bias") as string == "off");
        lot3.Save(home,"launcher");
        json = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
        Check(Convert.ToDouble(json["sharpen"]) == 0 && (string)json["lod_bias"] == "off" && (int)json["frame_rate_cap"] == 30 && (string)json["dlss_preset"] == "k");
        var panel = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
        panel["added_later"] = 7; File.WriteAllText(path,Files.Json.Serialize(panel));
        g.Reflex = "boost"; g.Save(home,"launcher");
        json = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
        Check((int)json["added_later"] == 7 && (string)json["reflex"] == "boost");
        g.ConsoleImage(); Check(g.Cap == 30 && g.FrameGeneration == "off" && g.TextureDetail == 0 && g.Passes.Values.All(v => v == "console") && g.TitleFrameRate == null && g.Upscaler == "off" && g.Reflex == "boost");
        Check(g.TitleSettings.Count == 0 && g.DlssMode == "quality" && g.ConsoleRequest == "series-x" && g.RayTracingMode == "console");
        g.Passes["shadows"] = "off"; g.DlssMode = "quality"; Check(!g.Recommended());
        g.Recommend(); Check(g.Recommended() && g.DlssMode == "quality" && g.Passes["shadows"] == "off" && g.Upscaler == "dlss" && g.TitleFrameRate == null && g.Cap == 0);
        var start = new System.Diagnostics.ProcessStartInfo();
        g.Apply(start,path); Check(start.EnvironmentVariables["COROQ_GRAPHICS_FILE"] == path);
        json["version"] = 2; File.WriteAllText(path,Files.Json.Serialize(json));
        g = GraphicsSettings.Load(home); Check(g.ReadOnly && g.Cap == 30);
        Reject(() => g.Save(home,"launcher"));
        Check(GraphicsSettings.Ensure(home,"de").ReadOnly && (int)Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path))["version"] == 2);
        File.WriteAllText(path,"{ broken"); Check(!GraphicsSettings.Load(home).Exists);
        File.WriteAllText(path,"{\"format\":\"other\"}"); Check(!GraphicsSettings.Load(home).Exists);
        AudioKeptAgainstF10(home);
    }
    static void AudioKeptAgainstF10(string home) {
        string at = Path.Combine(home,"audiodev36"); Directory.CreateDirectory(at);
        GraphicsSettings.Ensure(at,"en");
        var page = GraphicsSettings.Load(at);
        page.SetAudio("device","old"); page.SetAudio("device_name","Old speakers"); page.SetDisplay("mode","borderless"); page.SetDisplay("monitor","DISPLAY1");
        page.Save(at,"launcher");
        page = GraphicsSettings.Load(at);
        var f10 = GraphicsSettings.Load(at);
        f10.SetAudio("device","new"); f10.SetAudio("device_name","New headset"); f10.SetAudio("channels","stereo");
        f10.SetDisplay("mode","windowed");
        f10.Save(at,"f10");
        page.SetAudio("volume",35); page.SetDisplay("monitor",null);
        page.Save(at,"launcher");
        var back = GraphicsSettings.Load(at);
        Check((string)back.AudioValue("device") == "new" && (string)back.AudioValue("device_name") == "New headset" && (string)back.AudioValue("channels") == "stereo");
        Check(back.AudioVolume == 35 && (string)back.DisplayValue("mode") == "windowed" && back.DisplayValue("monitor") == null);
    }
    static void RecoRuleChecks() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("recoRule: " + what); };
        var inv = System.Globalization.CultureInfo.InvariantCulture;
        const long G = 1L << 30;
        Func<string,ushort,long,Hardware> pc = (name,vendor,vram) => new Hardware { gpus = new[]{ new Gpu { name = name, vendor = vendor, vram = vram * G, dxr = 11 } },
            physical = 8, logical = 16, ram = 32 * G, available_ram = 24 * G };
        Func<Tuning,string> said = t => t.Console + " " + t.Resolution + ": " + t.DlssMode + (t.FrameGeneration == "off" ? "" : " + " + t.FrameGeneration)
            + " (" + t.AdvisedBase.ToString("0.0",inv) + ")";
        Func<string,FrameGen> engine = block => FrameGen.From(Files.Json.Deserialize<Dictionary<string,object>>(
            "{\"format\":\"coroq-capabilities\",\"base_fps\":{\"stable_minute\":60}" + (block == "" ? "" : ",\"measured_with\":" + (block ?? "null")) + "}"));
        Func<int,double,string,string,int,int,int,int,string,string> measure = (seconds,median,console,mode,rw,rh,ow,oh,titleRate) => String.Format(inv,
            "{{\"segment_since_s\":{0},\"seconds\":{0},\"base_fps\":{{\"median\":{1},\"low_1pct\":20.5,\"run_average\":{1}}},\"fg_paused_share\":0.0,\"console\":\"{2}\"," +
            "\"upscaler\":{{\"running\":\"dlss\",\"mode\":\"{3}\",\"custom_percent\":null,\"scale\":0.5}},\"render\":{{\"width\":{4},\"height\":{5},\"from\":\"dlss_feature\"}}," +
            "\"output\":{{\"width\":{6},\"height\":{7}}},\"frame_generation\":null,\"ray_tracing\":\"dxr\",\"title_rate\":{8},\"frame_rate_cap\":null}}",
            seconds,median,console,mode,rw,rh,ow,oh,titleRate);
        Func<Hardware,int,int,FrameGen,Tuning> at = (h,w,ht,e) => { var made = Tuning.For(h,true); if (e != null) made.AfterGame(e); made.FitOutput(w,ht); return made; };

        need(ScalingAdvice.ModesAt(1920,1080).SequenceEqual(new[]{"dlaa","quality"}) && ScalingAdvice.ModesAt(2560,1440).SequenceEqual(ScalingAdvice.Order)
            && ScalingAdvice.ModesAt(3840,2160).SequenceEqual(ScalingAdvice.Order) && ScalingAdvice.ModesAt(1280,720).SequenceEqual(new[]{"dlaa"}),"720 lines at least");
        need(ScalingAdvice.ModesAt(1920,1080,ScalingAdvice.LeastLinesSixGb).SequenceEqual(ScalingAdvice.Order),"540 lines at least on a card of 6 GB");
        Func<string,string> family = name => ScalingAdvice.FamilyOf(new Gpu { name = name },"high").Name;
        need(family("NVIDIA GeForce RTX 4060 Ti") == "RTX 4060 Ti" && family("NVIDIA GeForce RTX 4060") == "RTX 4060" && family("NVIDIA GeForce RTX 5070 Ti") == "RTX 5070 Ti"
            && family("AMD Radeon RX 7800 XT") == "RX 7800" && family("Intel(R) Arc(TM) A770 Graphics") == "Arc A770" && family("NVIDIA RTX PRO 6000 Blackwell") == "unknown","families by name");
        need(family("NVIDIA GeForce GTX 1660 SUPER") == "GTX 1660" && family("NVIDIA GeForce GTX 1060 6GB") == "GTX 1060" && family("AMD Radeon RX 5600 XT") == "RX 5600"
            && family("Intel(R) Arc(TM) A380 Graphics") == "Arc A380" && family("AMD Radeon RX 560 Series") == "unknown","the families of the 6 GB cards");
        need(family("AMD Radeon RX 9060 XT") == "RX 9060" && family("AMD Radeon RX 9070 GRE") == "RX 9070" && family("Intel(R) Arc(TM) A580 Graphics") == "Arc A580","the smaller RX 9000 and Arc A cards");
        need(ScalingAdvice.FamilyOf(new Gpu { name = "NVIDIA GeForce RTX 4070 Laptop GPU" },"medium").Base < ScalingAdvice.FamilyOf(new Gpu { name = "NVIDIA GeForce RTX 4070" },"medium").Base,
            "a laptop's card under its desktop family");

        var rtx5090 = pc("NVIDIA GeForce RTX 5090",0x10de,32);
        var t5090 = at(rtx5090,3840,2160,engine(measure(600,60,"series-x","performance",1920,1080,3840,2160,"60")));
        need(t5090.Measured != null && t5090.Console == "series-x" && t5090.Resolution == "3840x2160" && t5090.DlssMode == "dlaa" && t5090.FrameGeneration == "off"
            && t5090.AdvisedBase >= 45 && t5090.AdvisedBase < 60,"RTX 5090 measured at 60: " + said(t5090));
        var before5090 = at(rtx5090,3840,2160,null);
        need(before5090.DlssMode == "quality" && before5090.FrameGeneration == "off" && !before5090.BaseMeasured,"RTX 5090 before any game: " + said(before5090));
        var rtx5080 = pc("NVIDIA GeForce RTX 5080",0x10de,16);
        var t5080 = at(rtx5080,3840,2160,null);
        need(t5080.DlssMode == "quality" && t5080.FrameGeneration == "off" && t5080.AdvisedBase >= 40,"RTX 5080 in 4K: " + said(t5080));
        var q5080 = at(rtx5080,2560,1440,null);
        need(q5080.DlssMode == "quality" && q5080.FrameGeneration == "off" && q5080.AdvisedBase >= 45,"RTX 5080 in 1440p: " + said(q5080));
        var m5080 = at(rtx5080,3840,2160,engine(measure(600,42,"series-x","dlaa",3840,2160,3840,2160,"60")));
        need(m5080.BaseMeasured && m5080.DlssMode == "dlaa" && m5080.FrameGeneration == "2x" && m5080.AdvisedBase >= 40 && m5080.AdvisedBase < 45,"RTX 5080 measured in 4K: " + said(m5080));
        var rtx4060ti = pc("NVIDIA GeForce RTX 4060 Ti",0x10de,16);
        var t4060ti = at(rtx4060ti,2560,1440,null);
        need(t4060ti.Console == "series-x" && t4060ti.TwoX && t4060ti.DlssMode == "performance" && t4060ti.FrameGeneration == "off" && t4060ti.AdvisedBase < 30,
            "RTX 4060 Ti 16 GB in 1440p: " + said(t4060ti));
        Func<string,ushort,string> first = (name,vendor) => at(pc(name,vendor,16),2560,1440,null).DlssMode;
        need(first("AMD Radeon RX 9060 XT",0x1002) == "balanced" && first("AMD Radeon RX 9070",0x1002) == "quality","the RX 9060 XT 16 GB is not asked for more than the RX 9070: "
            + first("AMD Radeon RX 9060 XT",0x1002) + ", " + first("AMD Radeon RX 9070",0x1002));
        need(first("AMD Radeon RX 7800 XT",0x1002) == "quality" && first("NVIDIA GeForce RTX 5070",0x10de) == "quality","players' results in 1440p, no faster in Performance than in Quality: "
            + first("AMD Radeon RX 7800 XT",0x1002) + ", " + first("NVIDIA GeForce RTX 5070",0x10de));
        var hd4060ti = at(rtx4060ti,1920,1080,null);
        need(hd4060ti.DlssMode == "quality" && hd4060ti.FrameGeneration == "off","RTX 4060 Ti 16 GB in 1080p: " + said(hd4060ti));
        var s4060 = at(pc("NVIDIA GeForce RTX 4060",0x10de,8),2560,1440,null);
        bool byCard = !OutputShapes.Precedence();
        need(s4060.Console == "series-s" && s4060.Target == 30 && s4060.FrameGeneration == "off"
            && (byCard ? s4060.Resolution == "1920x1080" && s4060.ResolutionBy == "vram" && s4060.DlssMode == "quality"
                : s4060.Resolution == "2560x1440" && s4060.ResolutionBy == null),"RTX 4060 8 GB (video memory lowers textures, not the output): " + said(s4060));

        var a = ScalingAdvice.Choose(new ScalingAdvice.Family("test",37,ScalingAdvice.Middle),null,2560,1440,45,60,true);
        need(a.Bases.Values.All(b => b < 45) && a.Mode == "quality" && a.Bases["performance"] > a.Bases["quality"] && a.Bases["performance"] < 1.10 * a.Bases["quality"]
            && a.Bases["performance"] >= 1.10 * a.Bases["dlaa"] && a.FrameGeneration == "off","Quality kept for Performance's 9 % (DLAA left for its 23 %)");
        a = ScalingAdvice.Choose(new ScalingAdvice.Family("test",35,ScalingAdvice.Other),null,2560,1440,45,60,true);
        need(a.Mode == "balanced" && a.Bases["performance"] >= 1.10 * a.Bases["quality"] && a.Bases["performance"] < 1.10 * a.Bases["balanced"],"Balanced: Quality left for 19 %, kept for 9 %");
        a = ScalingAdvice.Choose(new ScalingAdvice.Family("test",27,ScalingAdvice.Middle),null,2560,1440,45,60,true);
        need(a.Mode == "performance" && a.Bases["balanced"] < 30 && a.Bases["performance"] < 1.10 * a.Bases["balanced"],"under 30 the step keeps nothing: Performance");
        a = ScalingAdvice.Choose(new ScalingAdvice.Family("test",48,ScalingAdvice.Middle),null,2560,1440,45,60,true);
        need(a.Mode == "quality" && a.Base >= 45 && a.FrameGeneration == "off","the target reached: the finest mode that holds it, no x2");

        need(at(rtx5080,3840,2160,engine(measure(600,60,"series-x","performance",1920,1080,3840,2160,"60"))).FrameGeneration == "off","RTX 5080 measured at 60: no x2");
        var m4060 = at(pc("NVIDIA GeForce RTX 4060",0x10de,8),1920,1080,engine(measure(600,60,"series-s","dlaa",1920,1080,1920,1080,"60")));
        need(m4060.BaseMeasured && m4060.DlssMode == "quality","RTX 4060 8 GB measured at 60 in DLAA: " + said(m4060));
        var estimates = new[]{ engine(""), engine(null), engine(measure(119,60,"series-x","performance",1920,1080,3840,2160,"60")),
            engine(measure(600,60,"series-s","performance",1920,1080,3840,2160,"60")) };
        foreach (var e in estimates) {
            var est = at(rtx5080,3840,2160,e);
            need(est.Measured == null && est.DlssMode == t5080.DlssMode && est.FrameGeneration == t5080.FrameGeneration && est.AdvisedBase == t5080.AdvisedBase,"no measure that counts: " + said(est));
        }
        Func<string,MeasuredBase> part = running => new MeasuredBase { Seconds = 600, Median = 50, Running = running, Mode = "performance", OutputWidth = 2560, OutputHeight = 1440 };
        double half = OutputShapes.ModePart("performance",null), perf = 2560 * half * 1440 * half, own = 2560 * (2.0 / 3) * 1440 * (2.0 / 3);
        need(half < 2.0 / 3 && new[]{ "dlss", "fsr", "xess" }.All(u => Math.Abs(part(u).RenderPixels - perf) < 1)
            && new[]{ "foo", "nis", null }.All(u => Math.Abs(part(u).RenderPixels - own) < 1),"the running upscaler's part: XeSS as DLSS and FSR, another word as none");
        var middle = new ScalingAdvice.Family("test",37,ScalingAdvice.Middle);
        var byXess = ScalingAdvice.Choose(middle,part("xess"),2560,1440,45,60,true);
        var byDlss = ScalingAdvice.Choose(middle,part("dlss"),2560,1440,45,60,true);
        var byFoo = ScalingAdvice.Choose(middle,part("foo"),2560,1440,45,60,true);
        need(byXess.Measured && byXess.Bases.Keys.All(m => byXess.Bases[m] == byDlss.Bases[m] && byXess.Bases[m] <= byFoo.Bases[m])
            && byXess.Bases["dlaa"] < byFoo.Bases["dlaa"],
            "the advice from a XeSS measure: as from DLSS's, its render smaller than the title's own");
        need(engine("").Measured == null && engine(null).Measured == null && engine("[]").Measured == null && engine(measure(119,60,"series-x","dlaa",1,1,1,1,"null")).Measured == null
            && engine(measure(120,60,"series-x","dlaa",2560,1440,2560,1440,"null")).Measured != null,"measured_with read: 120 s at least");

        var rtx4070 = pc("NVIDIA GeForce RTX 4070",0x10de,12);
        var capped = at(rtx4070,2560,1440,engine(measure(600,40,"series-x","dlaa",2560,1440,2560,1440,"40")));
        need(capped.Measured != null && capped.DlssMode == "dlaa" && capped.FrameGeneration == "2x" && capped.AdvisedBase == 40,"title at 40: " + said(capped));
        foreach (string rate in new[]{ "60", "null" }) {
            var open = at(rtx4070,2560,1440,engine(measure(600,40,"series-x","dlaa",2560,1440,2560,1440,rate)));
            need(open.DlssMode == "quality" && open.FrameGeneration == "off" && open.AdvisedBase >= 45 && open.AdvisedBase <= 60,"title at " + rate + ": " + said(open));
        }
        Console.WriteLine("recoRule: the finest mode whose base reaches 45 (30 on a Series S), 720 lines at least, the 10 % step, x2 for a base of 40 to 45 only; before any game Quality"
            + " at most and no x2; RTX 5090 at 60: DLAA alone, RTX 5080 measured at 42 in 4K: DLAA + x2, RTX 4060 Ti 16 GB: Performance, 8 GB: Quality even measured; measured_with"
            + " over the family when it counts (absent, null, short, another console: the estimate), held at the title's rate");
    }
    static void FgLowBaseChecks() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("fgLowBase: " + what); };
        var inv = System.Globalization.CultureInfo.InvariantCulture;
        Func<long,string,FrameGen> engine = (mb,block) => FrameGen.From(Files.Json.Deserialize<Dictionary<string,object>>("{\"format\":\"coroq-capabilities\",\"card\":{\"tier\":\"rtx40\","
            + "\"video_memory_mb\":" + mb + "}" + (block == null ? "" : ",\"measured_with\":" + block) + "}"));
        Func<int,double,double,string> measure = (seconds,median,paused) => String.Format(inv,"{{\"segment_since_s\":{0},\"seconds\":{0},\"base_fps\":{{\"median\":{1},\"low_1pct\":null,"
            + "\"run_average\":{1}}},\"fg_paused_share\":{2},\"console\":\"series-x\",\"upscaler\":{{\"running\":\"dlss\",\"mode\":\"quality\",\"custom_percent\":null,\"scale\":0.667}},"
            + "\"render\":{{\"width\":1706,\"height\":960,\"from\":\"dlss_feature\"}},\"output\":{{\"width\":2560,\"height\":1440}},"
            + "\"frame_generation\":{{\"generator\":\"dlss\",\"multiplier\":\"2x\",\"dynamic\":false}},\"ray_tracing\":\"dxr\",\"title_rate\":60,\"frame_rate_cap\":null}}",seconds,median,paused);
        Func<FrameGen,bool> low = f => f.Warnings("2x",null).Any(w => w[0] == "fgLowBase" || w[0] == "fgLowBaseVram");
        Func<long,FrameGen> family = gib => FrameGen.For(new Gpu { name = "NVIDIA GeForce RTX 4060", vendor = 0x10de, vram = gib << 30 },true,gib <= 8 ? "low" : "high");
        var under30 = engine(16384,measure(600,26.4,0));
        var said = under30.Warnings("2x",null);
        need(low(under30) && said[0][0] == "fgLowBase" && !said.Any(w => w[0] == "fgWarnBase30" || w[0] == "fgWarnBase40"),"a base of 26 measured");
        need(!low(engine(16384,measure(600,48,0.12))),"a paused share at a base of 48 still said");
        need(low(engine(8192,null)) && low(engine(8192,"null")) && low(engine(8192,measure(90,48,0))) && low(family(8)),"8 GB without a measure");
        need(engine(8192,null).Warnings("2x",null)[0][0] == "fgLowBaseVram" && family(8).Warnings("2x",null)[0][0] == "fgLowBaseVram","8 GB without a measure: the card's line");
        need(!low(engine(8192,measure(600,48,0))) && !low(engine(16384,null)) && !low(family(16)) && !low(engine(16384,measure(600,30,0))),"a base that holds, or 16 GB unmeasured");
        foreach (var shown in new[]{ under30, engine(8192,null), family(8) })
            need(shown.Warnings("off",null).Count == 0,"frame generation off: no line");
        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            string measured = l.T("fgLowBase"), card = l.T("fgLowBaseVram");
            need(measured.Length > 0 && measured.Contains("30") && !measured.Contains("24"),"fgLowBase in " + code + ": " + measured);
            need(card.Contains("8") && !card.Contains("24") && card.Contains(GameMenu.Choice("performance",code)),"fgLowBaseVram in " + code + ": " + card);
        }
        Console.WriteLine("fgLowBase: with frame generation on, one line when the last measure's base is under 30 or it paused, or without a measure on a card of 8 GB or less;"
            + " none with it off; the words in 7 languages");
    }
    static void MfgBoxChecks(string home) {
        string file = GraphicsSettings.PathIn(home); Directory.CreateDirectory(home);
        Func<object> box = () => { object v; return Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(file)).TryGetValue(MfgUnlocker.Field,out v) ? v : "no key"; };
        Func<string,object,GraphicsSettings> given = (generation,ticked) => {
            var fields = new Dictionary<string,object> { {"format",GraphicsSettings.Format}, {"version",1}, {"upscaler","dlss"} };
            if (generation != null) fields["frame_generation"] = generation;
            if (ticked != null) fields[MfgUnlocker.Field] = ticked;
            File.WriteAllText(file,Files.Json.Serialize(fields));
            return GraphicsSettings.Load(home);
        };
        foreach (string generation in new[]{null,"off","2x","8x","dynamic"}) {
            var g = given(generation,null);
            Check(!MfgUnlocker.On(g)); g.Save(home,"launcher"); Check(Equals(box(),"no key"));
        }
        foreach (string generation in new[]{"3x","4x","5x","6x"}) {
            var g = given(generation,null);
            Check(MfgUnlocker.On(g) && Equals(box(),"no key")); g.Save(home,"launcher"); Check(Equals(box(),true));
            g = GraphicsSettings.Load(home); g.FrameGeneration = "2x"; g.Save(home,"launcher");
            Check(Equals(box(),true) && MfgUnlocker.On(GraphicsSettings.Load(home)));
            Check(!MfgUnlocker.On(given(generation,false)) && MfgUnlocker.On(given(generation,true)));
        }
        foreach (string generation in new[]{null,"off","2x"}) Check(MfgUnlocker.On(given(generation,true)) && !MfgUnlocker.On(given(generation,false)));
        var up = given("2x",null); up.FrameGeneration = "4x"; up.Save(home,"launcher");
        Check(Equals(box(),false) && !MfgUnlocker.On(GraphicsSettings.Load(home)));
        var block = new Dictionary<string,object> { {"frame_generation","4x"} };
        Check(!MfgUnlocker.On(GraphicsSettings.Of(block)) && !block.ContainsKey(MfgUnlocker.Field));
        var at = new DateTime(2026,12,28,20,0,0,DateTimeKind.Utc); string presets = Presets.Folder(home); Directory.CreateDirectory(presets);
        foreach (var one in new[]{new[]{"Silent","4x",""},new[]{"Null","4x",",\"mfg_unlocker\":null"},new[]{"Ticked","2x",",\"mfg_unlocker\":true"},new[]{"Unticked","4x",",\"mfg_unlocker\":false"}})
            File.WriteAllText(Path.Combine(presets,one[0] + ".json"),"{\"format\":\"" + Presets.Format + "\",\"version\":1,\"name\":\"" + one[0] + "\",\"settings\":{\"upscaler\":\"dlss\",\"frame_generation\":\"" + one[1] + "\"" + one[2] + "}}");
        foreach (bool shared in new[]{false,true}) foreach (bool merge in new[]{false,true}) {
            Func<string,string,object,bool> after = (name,generation,ticked) => {
                var p = shared ? Presets.Import(File.ReadAllText(Path.Combine(presets,name + ".json"))) : Presets.Find(Presets.List(home),name);
                p.Merge = merge; given(generation,ticked); Presets.Load(home,p,at);
                return MfgUnlocker.On(GraphicsSettings.Load(home));
            };
            foreach (string name in new[]{"Silent","Null"}) {
                foreach (string generation in new[]{null,"off","2x"})
                    Check(!after(name,generation,null) && !after(name,generation,false) && after(name,generation,true) && GraphicsSettings.Load(home).FrameGeneration == "4x");
                Check(after(name,"4x",null) && !after(name,"4x",false));
            }
            foreach (object ticked in new object[]{null,false,true}) Check(after("Ticked","2x",ticked) && !after("Unticked","2x",ticked));
        }
        var says = Presets.Find(Presets.List(home),"Ticked"); given("off",null); Presets.Load(home,says,at);
        var now = GraphicsSettings.Load(home); var listed = new List<GraphicsPreset>{GraphicsPresets.OwnOf(says)};
        Check(GraphicsPresets.State(now,listed,new PresetPc()).Rows.Count == 0); MfgUnlocker.Set(now,false);
        Check(GraphicsPresets.State(now,listed,new PresetPc()).Rows.SequenceEqual(new[]{MfgUnlocker.Field}));
    }
    static void MfgUnlockerChecks(string root) {
        string game = Path.Combine(root,"mfg-game"), file = GraphicsSettings.PathIn(game);
        Func<Dictionary<string,object>> json = () => Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(file));
        var g = GraphicsSettings.Ensure(game,"en");
        Check(!MfgUnlocker.On(g) && !json().ContainsKey("mfg_unlocker"));
        MfgUnlocker.Set(g,false); g.Save(game,"launcher");
        Check(json()["mfg_unlocker"] is bool && !(bool)json()["mfg_unlocker"] && !MfgUnlocker.On(GraphicsSettings.Load(game)));
        g = GraphicsSettings.Load(game); MfgUnlocker.Set(g,true); g.Save(game,"launcher");
        Check(Equals(json()["mfg_unlocker"],true) && MfgUnlocker.On(GraphicsSettings.Load(game)));
        var raw = json(); raw["mfg_unlocker"] = null; File.WriteAllText(file,Files.Json.Serialize(raw));
        Check(!MfgUnlocker.On(GraphicsSettings.Load(game)));
        MfgBoxChecks(Path.Combine(root,"mfg-box"));
        g = GraphicsSettings.Load(game); MfgUnlocker.Set(g,true); g.Save(game,"launcher");
        var off = GraphicsSettings.Defaults(); MfgUnlocker.Set(off,false);
        var on = GraphicsSettings.Defaults(); MfgUnlocker.Set(on,true);
        Check(!MfgUnlocker.Effective(GraphicsSettings.Defaults(),null));
        string forced = GameMenu.Tr("fr","menu.status.forced");
        Check(MfgUnlocker.Lock(null,forced) == null && MfgUnlocker.Lock(" ",forced) == null && MfgUnlocker.Lock("0",forced).Contains("COROQ_MFG_UNLOCKER"));
        Check(MfgUnlocker.ForcedOn("0") == false && MfgUnlocker.ForcedOn("OFF") == false && MfgUnlocker.ForcedOn("1") == true && MfgUnlocker.ForcedOn("force") == true && MfgUnlocker.ForcedOn(null) == null);
        Check(MfgUnlocker.Effective(on,null) && !MfgUnlocker.Effective(off,null) && MfgUnlocker.Effective(off,"force") && !MfgUnlocker.Effective(on,"0"));

        Func<string,ushort,long,Gpu> card = (name,vendor,gib) => new Gpu { name = name, vendor = vendor, vram = gib << 30 };
        Gpu rtx40 = card("NVIDIA GeForce RTX 4070",0x10de,12), rtx40small = card("NVIDIA GeForce RTX 4060",0x10de,8), rtx30 = card("NVIDIA GeForce RTX 3080",0x10de,10),
            rtx20 = card("NVIDIA GeForce RTX 2070",0x10de,8), rtx50 = card("NVIDIA GeForce RTX 5080",0x10de,16), amd = card("AMD Radeon RX 7900 XTX",0x1002,24),
            intel = card("Intel Arc A770",0x8086,16), gtx = card("NVIDIA GeForce GTX 1660",0x10de,6);
        Func<Gpu,bool,bool,FrameGen> before = (gpu,option,packaged) => { var x = FrameGen.For(gpu,true,null); x.MfgNext(option,packaged); return x; };
        var f = before(rtx40,true,true);
        Check(f.Mfg == "on" && new[]{"2x","3x","4x","5x","6x"}.All(c => f.Accepts["dlss"].Contains(c)) && !f.Accepts["dlss"].Contains("8x") && !f.Accepts["dlss"].Contains("dynamic"));
        Check(f.Locked("3x",null) == null && f.Locked("6x","dlss") == null && f.Generator("4x",null) == "dlss");
        Check(f.Locked("8x","dlss") == "fgBeyondMfg" && f.Locked("dynamic","dlss") == "fgBeyondMfg" && f.Locked("8x",null) == "fgBeyondMfg");
        Check(f.Warnings("6x",null).Any(w => w[0] == "fgWarnCard" && w[2] == "40") && !f.Warnings("6x",null).Any(w => w[0] == "fgWarnMemory"));
        Check(before(rtx40small,true,true).Warnings("6x",null).Any(w => w[0] == "fgWarnMemory") && !f.BaseFps.HasValue);
        f = before(rtx40,false,true);
        Check(f.Mfg == "off" && f.Accepts["dlss"].SetEquals(new[]{"2x"}) && f.Locked("2x","dlss") == null);
        Check(f.Locked("3x","dlss") == "fgMfgOff" && f.Locked("6x",null) == "fgMfgOff" && f.Locked("8x","dlss") == "fgNeedsRtx50");
        f = before(rtx40,true,false);
        Check(f.Mfg == "not_loaded" && f.Accepts["dlss"].SetEquals(new[]{"2x"}) && f.Locked("4x","dlss") == "fgMfgNotLoaded");
        foreach (var other in new[]{rtx30,rtx20,amd,intel,gtx}) {
            f = before(other,true,true);
            bool streamline = other == rtx30 || other == rtx20;
            Check(f.Mfg == null && !f.Dlss && f.Accepts["dlss"].Count == 0 && f.Locked("2x",null) == null && f.Locked("3x",null) == "fgFsrOne");
            Check(f.Locked("2x","dlss") == (streamline ? "fgNoDlssStreamline" : "fgNoDlss") && f.NoDlssKey == f.Locked("4x","dlss") && f.NoDlssOnRtx == streamline);
            Check(f.RunsFsr2("2x",null) && f.RunsFsr2("2x","fsr") && !f.RunsFsr2("2x","dlss") && !f.RunsFsr2("6x",null) && !f.RunsFsr2("off",null));
        }
        f = FrameGen.For(rtx30,false,null); f.MfgNext(true,true);
        Check(f.NoDlssOnRtx && !f.Fsr && !f.RunsFsr2("2x",null) && f.Locked("2x","dlss") == "fgNoDlssStreamline" && f.Locked("2x",null) == "fgFsrSoon");
        Check(!before(rtx40,true,true).NoDlssOnRtx && !before(rtx50,true,true).NoDlssOnRtx && before(rtx40,true,true).NoDlssKey == "fgNoDlss");
        f = before(rtx50,true,true);
        Check(f.Mfg == null && f.Accepts["dlss"].SetEquals(new[]{"2x","3x","4x"}) && f.Locked("6x","dlss") == "fgAfterGame");

        string caps = Path.Combine(root,"mfg-caps","capabilities.json"); Directory.CreateDirectory(Path.GetDirectoryName(caps));
        Action<string,string,string[]> write = (tier,block,accepted) => File.WriteAllText(caps,"{\"format\":\"coroq-capabilities\",\"card\":{\"tier\":\"" + tier + "\",\"video_memory_mb\":12288}," +
            "\"frame_generation\":{\"generators\":{\"dlss\":{\"available\":true,\"reason_id\":null,\"multipliers\":{" +
            String.Join(",",FrameGen.Choices.Where(c => c != "off").Select(c => "\"" + c + "\":{\"accepted\":" + (accepted.Contains(c) ? "true" : "false") +
                (c == "dynamic" && tier == "rtx40" ? ",\"reason\":\"dynamic is not offered through MFG Unlocker\"" : "") + "}")) + "}}," +
            "\"fsr\":{\"available\":true,\"multipliers\":{\"2x\":{\"accepted\":true}}}}}" + (block == null ? "" : ",\"mfg_unlocker\":" + block) + "}");
        Func<string,string,string,string> mfgBlock = (id,loaded,most) => "{\"setting\":" + (id == "off_by_player" ? "false" : "true") + ",\"loaded\":" + loaded + ",\"version\":" + (loaded == "true" ? "\"1.7.3\"" : "null") +
            ",\"reason_id\":\"" + id + "\",\"reason\":\"the engine's words for " + id + ".\",\"most\":" + (most == null ? "null" : "\"" + most + "\"") + "}";
        var six = new[]{"2x","3x","4x","5x","6x"};
        write("rtx40",mfgBlock("loaded","true","6x"),six);
        f = FrameGen.FromFile(caps); f.MfgNext(true,true);
        Check(f.MfgReport.Loaded && f.MfgReport.Version == "1.7.3" && f.MfgReport.ReasonId == "loaded" && f.MfgReport.Setting == true && f.MfgReport.Most == "6x");
        Check(f.Mfg == "on" && f.Accepts["dlss"].SetEquals(six) && f.Locked("8x","dlss") == "fgBeyondMfg" && f.Locked("dynamic","dlss") == "fgBeyondMfg");
        Check(MfgUnlocker.Status(f.MfgReport,rtx40,true,true).SequenceEqual(new[]{"mfgLoaded",null,"6x"}));
        f = FrameGen.FromFile(caps); f.MfgNext(false,true);
        Check(f.Mfg == "off" && f.Accepts["dlss"].SetEquals(new[]{"2x"}) && f.Locked("4x","dlss") == "fgMfgOff" && MfgUnlocker.Status(f.MfgReport,rtx40,false,true)[0] == "mfgOffNext");
        write("rtx40",mfgBlock("off_by_player","false",null),new[]{"2x"});
        f = FrameGen.FromFile(caps); f.MfgNext(true,true);
        Check(f.Mfg == "on" && f.Accepts["dlss"].SetEquals(six) && MfgUnlocker.Status(f.MfgReport,rtx40,true,true)[0] == "mfgNext");
        foreach (var why in new[]{new[]{"files_missing","mfgWhyFilesMissing"},new[]{"files_changed","mfgWhyFilesChanged"},new[]{"settings_changed","mfgWhySettingsChanged"},new[]{"load_failed","mfgWhyLoadFailed"}}) {
            write("rtx40",mfgBlock(why[0],"false",null),new[]{"2x"});
            f = FrameGen.FromFile(caps); f.MfgNext(true,true);
            Check(f.Mfg == "not_loaded" && f.Accepts["dlss"].SetEquals(new[]{"2x"}) && f.Locked("3x","dlss") == "fgMfgNotLoaded");
            Check(MfgUnlocker.Status(f.MfgReport,rtx40,true,true).SequenceEqual(new[]{"mfgNotLoaded",why[1],"the engine's words for " + why[0]}));
        }
        write("rtx40",mfgBlock("later_reason","false",null),new[]{"2x"});
        Check(MfgUnlocker.Status(MfgReport.Read(caps),rtx40,true,true).SequenceEqual(new[]{"mfgNotLoaded",null,"the engine's words for later_reason"}));
        write("rtx40",mfgBlock("not_asked","false",null),new[]{"2x"});
        f = FrameGen.FromFile(caps); f.MfgNext(true,true);
        Check(f.Mfg == "on" && f.Accepts["dlss"].Contains("6x") && MfgUnlocker.Status(f.MfgReport,rtx40,true,true)[0] == "mfgNext");
        write("rtx40",null,new[]{"2x"});
        f = FrameGen.FromFile(caps); f.MfgNext(true,true);
        Check(f.MfgReport == null && f.Mfg == "on" && f.Accepts["dlss"].SetEquals(six));
        write("rtx30",mfgBlock("rtx30_no_streamline","false",null),new string[0]);
        f = FrameGen.FromFile(caps); f.MfgNext(true,true);
        Check(f.Mfg == null && MfgUnlocker.Status(f.MfgReport,rtx30,true,true)[0] == "mfgRtx2030Route");
        write("rtx50",mfgBlock("rtx50_native","false",null),new[]{"2x","3x","4x","6x","8x","dynamic"});
        Check(MfgUnlocker.Status(MfgReport.Read(caps),rtx50,true,true)[0] == "mfgRtx50");
        Check(MfgUnlocker.Status(null,rtx50,true,true)[0] == "mfgRtx50" && MfgUnlocker.Status(null,rtx30,true,true)[0] == "mfgRtx2030Route" && MfgUnlocker.Status(null,rtx20,true,true)[0] == "mfgRtx2030Route");
        Check(MfgUnlocker.Status(null,amd,true,true)[0] == "mfgNoTarget" && MfgUnlocker.Status(null,intel,true,true)[0] == "mfgNoTarget" && MfgUnlocker.Status(null,gtx,true,true)[0] == "mfgNoTarget");
        Check(MfgUnlocker.Status(null,rtx40,true,true)[0] == "mfgNext" && MfgUnlocker.Status(null,rtx40,false,true)[0] == "mfgOffNext" && MfgUnlocker.Status(null,rtx40,true,false)[0] == "mfgNotPackaged");
        Check(MfgUnlocker.Status(null,card("NVIDIA RTX 4000 Ada Generation",0x10de,20),true,true)[0] == "mfgNext" && MfgUnlocker.Status(null,card("Quadro RTX 4000",0x10de,8),true,true)[0] == "mfgRtx2030Route");
        Check(MfgUnlocker.Status(null,card("NVIDIA RTX A4000",0x10de,16),true,true)[0] == "mfgRtx2030Route" && MfgUnlocker.Status(null,card("NVIDIA RTX PRO 4000",0x10de,8),true,true)[0] == "mfgRtx2030Route");
        Check(MfgUnlocker.Status(new MfgReport { ReasonId = "unknown_card" },rtx40,true,true)[0] == "mfgUnknownCard" && MfgUnlocker.Status(null,null,true,true) == null);
        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            foreach (var key in new[]{"mfgHint","mfgLoaded","mfgLoadedForced","mfgNext","mfgOffNext","mfgNotPackaged","mfgNotLoaded","mfgWhyFilesMissing","mfgWhyFilesChanged",
                "mfgWhySettingsChanged","mfgWhyLoadFailed","mfgRtx50","mfgRtx2030Route","mfgNoTarget","mfgUnknownCard","mfgFallbackBefore","mfgFallbackEntering","mfgReactivate","mfgReactivated",
                "fgBeyondMfg","fgMfgOff","fgMfgNotLoaded"}) {
                Check(l.Strings.ContainsKey(key) && l.T(key,"×6").Length > 0);
                string words = l.T(key,"×6").Replace("COROQ_MFG_UNLOCKER","").ToLowerInvariant();
                Check(words.IndexOf("unlocker") < 0 && words.IndexOf("github") < 0 && words.IndexOf("http") < 0 && words.IndexOf("www.") < 0
                    && words.IndexOf("://") < 0 && !System.Text.RegularExpressions.Regex.IsMatch(words,@"\b[a-z0-9-]+\.(com|net|org|io|gg|dev|app|me)\b"));
                Check(words.Contains("dashdogy") == (key == "mfgHint"));
            }
            Check(l.T("mfgHint").Contains(code == "zh-CN" ? " dashdogy\u3002" : " dashdogy. "));
            Check(!l.Strings.ContainsKey("mfgCredit"));
            Check(!l.Strings.Keys.Any(k => k.StartsWith("fgUnlock")) && !l.Strings.ContainsKey("fgNeedsUnlock"));
            Check(!l.Strings.Values.Any(v => v.Contains("Coroq for now") || v.Contains("Coroq pour l’instant")));
            string streamline = l.T("fgNoDlssStreamline"), useFsr = l.T("fgUseFsr");
            Check(streamline.Contains("DLSS") && streamline.Contains("RTX 20") && streamline.Contains("30") && streamline.Contains("FSR") && !streamline.Contains("Streamline") && streamline.Length <= 160);
            Check(useFsr.Contains("FSR ×2") && useFsr.Length <= 20 && !useFsr.EndsWith("."));
            foreach (string words in new[]{streamline,useFsr})
                Check(words.ToLowerInvariant().IndexOf("unlock") < 0 && words.IndexOf("dashdogy") < 0 && words.IndexOf("http") < 0);
        }

        var start = new System.Diagnostics.ProcessStartInfo();
        start.EnvironmentVariables.Remove(MfgUnlocker.Env);
        g = GraphicsSettings.Load(game);
        string config = Path.Combine(game,"mfg-unlocker","RTXMFG-Universal.json");
        foreach (var pair in new[]{new[]{"2x","2"},new[]{"4x","4"},new[]{"8x","6"},new[]{"off","2"},new[]{"dynamic","2"},new[]{"3x","3"},new[]{"6x","6"}}) {
            g.FrameGeneration = pair[0];
            MfgUnlocker.Prepare(start,game,g);
            Check(start.EnvironmentVariables["RTX_MFG_CONFIG_PATH"] == config && start.EnvironmentVariables["RTX_MFG_STATUS_PATH"] == Path.Combine(game,"mfg-unlocker","RTXMFG-Universal.status.json"));
            var bytes = File.ReadAllBytes(config);
            Check(bytes.Length > 0 && bytes.Length < 4096 && bytes[0] == (byte)'{');
            var settings = Files.Json.Deserialize<Dictionary<string,object>>(Encoding.UTF8.GetString(bytes));
            Check(settings.Count == 13 && (bool)settings["followGame"] && (string)settings["mode"] == "follow" && Convert.ToString(settings["multiplier"]) == pair[1]);
            Check((int)settings["dynamicTargetFrameRate"] == 0 && (int)settings["dlssgPreset"] == 0 && (int)settings["dlssgDefaults"] == 1 && (int)settings["dlssSrPreset"] == 0 && (int)settings["dlssRrPreset"] == 0);
            Check((int)settings["vsyncMode"] == 0 && (int)settings["reflexFrameLimitFps"] == 0 && (int)settings["xemfgStandalone"] == 0 && !(bool)settings["xessVulkan"] && (string)settings["updatedBy"] == "coroq-launcher");
        }
        Check(MfgUnlocker.Config("4x") == "{\"followGame\": true, \"mode\": \"follow\", \"multiplier\": 4, \"dynamicTargetFrameRate\": 0, \"dlssgPreset\": 0, \"dlssgDefaults\": 1, \"dlssSrPreset\": 0, " +
            "\"dlssRrPreset\": 0, \"vsyncMode\": 0, \"reflexFrameLimitFps\": 0, \"xemfgStandalone\": 0, \"xessVulkan\": false, \"updatedBy\": \"coroq-launcher\"}");
        File.WriteAllText(config,"kept");
        MfgUnlocker.Set(g,false); g.FrameGeneration = "4x";
        MfgUnlocker.Prepare(start,game,g);
        Check(File.ReadAllText(config) == "kept" && start.EnvironmentVariables["RTX_MFG_CONFIG_PATH"] == config && !MfgUnlocker.WriteConfig(game,g,null));
        Check(MfgUnlocker.WriteConfig(game,g,"force") && File.ReadAllText(config).Contains("\"multiplier\": 4"));

        var rich = new Hardware { gpus = new[]{card("NVIDIA GeForce RTX 4080",0x10de,16)}, physical = 8, logical = 16, ram = 32L << 30, available_ram = 24L << 30 };
        var tuned = Tuning.For(rich,true);
        tuned.AfterGame(FrameGen.From(Files.Json.Deserialize<Dictionary<string,object>>("{\"format\":\"coroq-capabilities\",\"measured_with\":{\"seconds\":600,"
            + "\"base_fps\":{\"median\":42},\"console\":\"series-x\",\"upscaler\":{\"running\":\"dlss\",\"mode\":\"dlaa\"},\"render\":{\"width\":3840,\"height\":2160},"
            + "\"output\":{\"width\":3840,\"height\":2160},\"frame_generation\":null,\"ray_tracing\":\"dxr\",\"title_rate\":60}}")));
        var unlocked = FrameGen.For(rich.Preferred,true,tuned.Tier); unlocked.MfgNext(true,true);
        Check(tuned.Tier == "high" && tuned.DlssMode == "dlaa" && tuned.FrameGeneration == "2x" && tuned.AdvisedBase >= 40 && tuned.AdvisedBase < 45
            && unlocked.Mfg == "on" && unlocked.Accepts["dlss"].Contains("6x") && unlocked.Takes2x && tuned.TwoX);
        Check(new[]{ 40.0, 44.9 }.All(b => ScalingAdvice.FrameGenerationFor(b,45,unlocked.Takes2x) == "2x")
            && new[]{ 30.0, 39.9, 45.0, 144.0 }.All(b => ScalingAdvice.FrameGenerationFor(b,45,unlocked.Takes2x) == "off"));
        var fresh = GraphicsSettings.Ensure(Path.Combine(root,"mfg-fresh"),"en");
        Check(fresh.FrameGeneration == "off" && !MfgUnlocker.On(fresh) && MfgUnlocker.Config(fresh.FrameGeneration).Contains("\"multiplier\": 2,"));
        var freshTuned = GraphicsSettings.Ensure(Path.Combine(root,"mfg-fresh-tuned"),"en",tuned);
        Check(freshTuned.FrameGeneration == "2x" && !MfgUnlocker.On(freshTuned) && MfgUnlocker.ConfigMultiplier(freshTuned.FrameGeneration) == 2);
        var picked = GraphicsSettings.Defaults(); picked.Recommend(tuned); Check(picked.FrameGeneration == "2x");
        picked.FrameGeneration = "4x"; picked.Recommend(); Check(picked.FrameGeneration == "off");
        var optimized = GraphicsSettings.Defaults(); var optGame = new GameEntry(); var optPrefs = new Preferences();
        Optimizer.Apply(Optimizer.Diff(tuned,optimized,optGame,optPrefs,false),tuned,optimized,optGame,optPrefs,false);
        Check(optimized.FrameGeneration == "2x");
        optimized.ConsoleImage(); Check(optimized.FrameGeneration == "off");
        foreach (var chosen in new[]{"off","2x","4x"}) {
            var kept = GraphicsSettings.Defaults(); kept.FrameGeneration = chosen;
            MfgUnlocker.Set(kept,false); MfgUnlocker.Set(kept,true);
            Check(kept.FrameGeneration == chosen && MfgUnlocker.On(kept) && Equals(kept.Field(MfgUnlocker.Field),true));
        }

        string e = ((char)27).ToString();
        Check(MfgUnlocker.Said("mfg unlocker   loading MFG Unlocker 1.7.3 (unofficial) on this rtx40: the provider's count check") == "loading");
        Check(MfgUnlocker.Said(e + "[32mmfg unlocker" + e + "[0m   loaded: MFG Unlocker 1.7.3 (unofficial) on this rtx40; DLSS frame generation offered up to 6x") == "loaded");
        Check(MfgUnlocker.Said("mfg unlocker   not loaded (rtx30_no_streamline): no Streamline") == "not loaded" && MfgUnlocker.Said("  scene          shown: the title's first frame of 500 draws or more") == "scene");
        Check(MfgUnlocker.Said("2026-12-07T10:00:00Z  INFO coroq_engine::ngx: mfg unlocker   loaded: MFG Unlocker 1.7.3") == "loaded");
        Check(MfgUnlocker.Said("settings       mfg unlocker loading") == null && MfgUnlocker.Said("the scene shown: no") == null && MfgUnlocker.Said("") == null);
        Check(MfgUnlocker.Said("scene          shown: the title's first frame of 500 draws or more (frame 412)") == "scene");
        var session = new JournalSession();
        session.Push("dlss           available"); Check(!session.MfgAsked && session.SceneAt == null);
        session.Push("mfg unlocker   not loaded (off_by_player): turned off in the settings"); Check(!session.MfgAsked);
        session.Push("mfg unlocker   loading MFG Unlocker 1.7.3 (unofficial) on this rtx40: ...");
        DateTime pushed = DateTime.UtcNow;
        session.Push("scene          shown: the title's first frame of 500 draws or more");
        Check(session.MfgAsked && session.SceneAt.HasValue && Math.Abs((session.SceneAt.Value - pushed).TotalSeconds) < 5);
        DateTime first = session.SceneAt.Value; session.Push("scene          shown: again"); Check(session.SceneAt.Value == first);
        session.Take(); Check(session.Lines.Count == 5);

        var at = new DateTime(2026,12,7,10,0,0,DateTimeKind.Utc);
        Check(MfgUnlocker.FallbackCause(true,true,false,true,null,at) == "before_world");
        Check(MfgUnlocker.FallbackCause(true,true,false,true,at,at.AddSeconds(30)) == "entering_world");
        Check(MfgUnlocker.FallbackCause(true,true,false,true,at,at.AddSeconds(59)) == "entering_world" && MfgUnlocker.FallbackCause(true,true,false,true,at,at.AddSeconds(60)) == null);
        Check(MfgUnlocker.FallbackCause(true,true,false,true,at,at.AddMinutes(10)) == null);
        Check(MfgUnlocker.FallbackCause(true,true,false,false,null,at) == null);
        Check(MfgUnlocker.FallbackCause(false,true,false,true,null,at) == null);
        Check(MfgUnlocker.FallbackCause(true,false,false,true,null,at) == null && MfgUnlocker.FallbackCause(true,true,true,true,null,at) == null);
        g = GraphicsSettings.Load(game); MfgUnlocker.Set(g,true); g.Save(game,"launcher");
        string report = Path.Combine(root,"crash-20261207-100030.txt");
        File.WriteAllText(report,"cause: crash\nsummary: access violation\n\nstack");
        var entry = new GameEntry { path = Path.Combine(root,"bin","sample.exe") };
        Check(MfgUnlocker.TurnOff(game,entry,-1073741819,"0xC0000005","before_world",report,root,at));
        Check(json()["mfg_unlocker"] is bool && !(bool)json()["mfg_unlocker"] && !MfgUnlocker.On(GraphicsSettings.Load(game)));
        Check(entry.mfgFallback != null && entry.mfgFallback.cause == "before_world" && entry.mfgFallback.code == -1073741819 && entry.mfgFallback.at == "2026-12-07T10:00:00Z");
        Check(File.ReadAllText(report) == "cause: crash\nsummary: access violation\n\nstack\nmfg unlocker fallback: turned off for the next session by the launcher (exit 0xC0000005, before the world)\n");
        Check(MfgUnlocker.Shown(entry,GraphicsSettings.Load(game)) == entry.mfgFallback);
        var p = new Preferences { data = Path.Combine(root,"mfg-data"), cache = Path.Combine(root,"mfg-cache") };
        string prefsHome = Path.Combine(root,"mfg-prefs"); p.library.Add(entry); p.Write(prefsHome);
        var back = Preferences.Load(prefsHome).library.Single();
        Check(back.mfgFallback != null && back.mfgFallback.cause == "before_world" && back.mfgFallback.code == -1073741819);
        entry.mfgFallback.cause = "other"; p.Write(prefsHome); Check(Preferences.Load(prefsHome).library.Single().mfgFallback == null);
        entry.mfgFallback = new MfgFallback { at = "2026-12-07T10:00:30Z", code = 3, cause = "entering_world" };
        Check(MfgUnlocker.ReportLine("3","entering_world") == "mfg unlocker fallback: turned off for the next session by the launcher (exit 3, entering the world)");
        File.Delete(config);
        MfgUnlocker.Reactivate(game,entry,null);
        Check(Equals(json()["mfg_unlocker"],true) && entry.mfgFallback == null && File.Exists(config) && MfgUnlocker.Shown(entry,GraphicsSettings.Load(game)) == null);
        Check(GraphicsSettings.Load(game).FrameGeneration == "off" && File.ReadAllText(config).Contains("\"multiplier\": 2,"));
        Check(MfgUnlocker.TurnOff(game,entry,3,"3","entering_world",Path.Combine(root,"no-report.txt"),root,at) && !File.Exists(Path.Combine(root,"no-report.txt")));
        raw = json(); raw["version"] = 99; File.WriteAllText(file,Files.Json.Serialize(raw));
        entry.mfgFallback = null;
        Check(!MfgUnlocker.TurnOff(game,entry,3,"3","before_world",null,root,at) && entry.mfgFallback == null);
    }
    static void DlssFgRtx2030Checks(string root) {
        foreach (var tier in new[]{"rtx20","rtx30"}) Check(DlssFgRtx2030.Card(tier,0) && DlssFgRtx2030.Card(tier,40) && DlssFgRtx2030.Card(tier,50));
        foreach (var tier in new[]{"rtx40","rtx50","amd","intel","nvidia"}) Check(!DlssFgRtx2030.Card(tier,20) && !DlssFgRtx2030.Card(tier,30) && !DlssFgRtx2030.Card(tier,0));
        foreach (var tier in new[]{null,"","unknown","not_checked"})
            Check(DlssFgRtx2030.Card(tier,20) && DlssFgRtx2030.Card(tier,30) && !DlssFgRtx2030.Card(tier,40) && !DlssFgRtx2030.Card(tier,50) && !DlssFgRtx2030.Card(tier,0));
        Func<string,int,Gpu> card = (name,vendor) => new Gpu { name = name, vendor = vendor, vram = 8L << 30 };
        Gpu rtx30 = card("NVIDIA GeForce RTX 3070",0x10de), rtx20 = card("NVIDIA GeForce RTX 2070 SUPER",0x10de);
        foreach (var yes in new[]{rtx30,rtx20,card("NVIDIA GeForce RTX 3060 Laptop GPU",0x10de),card("NVIDIA RTX A4000",0x10de),card("Quadro RTX 4000",0x10de)})
            Check(DlssFgRtx2030.Card(null,yes.RtxSeries));
        foreach (var no in new[]{card("NVIDIA GeForce RTX 4070",0x10de),card("NVIDIA GeForce RTX 5080",0x10de),card("NVIDIA RTX 4000 Ada Generation",0x10de),
                card("AMD Radeon RX 7900 XTX",0x1002),card("Intel Arc A770",0x8086),card("NVIDIA GeForce GTX 1660",0x10de)})
            Check(!DlssFgRtx2030.Card(null,no.RtxSeries));

        string game = Path.Combine(root,"fg2030-game"), file = GraphicsSettings.PathIn(game);
        Func<Dictionary<string,object>> json = () => Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(file));
        var g = GraphicsSettings.Ensure(game,"en");
        Check(DlssFgRtx2030.On(g) && !json().ContainsKey(DlssFgRtx2030.Field) && DlssFgRtx2030.Field == "dlss_fg_rtx2030");
        var raw = json(); raw["a_later_key"] = new Dictionary<string,object> { {"kept",7} }; raw["mfg_unlocker"] = false; File.WriteAllText(file,Files.Json.Serialize(raw));
        g = GraphicsSettings.Load(game); g.FrameGeneration = "2x"; DlssFgRtx2030.Set(g,true); g.Save(game,"launcher");
        raw = json();
        Check(!raw.ContainsKey("dlss_fg_rtx2030") && DlssFgRtx2030.On(GraphicsSettings.Load(game)));
        Check(raw["a_later_key"] is Dictionary<string,object> && Convert.ToInt32(((Dictionary<string,object>)raw["a_later_key"])["kept"]) == 7
            && raw["mfg_unlocker"] is bool && !(bool)raw["mfg_unlocker"] && (string)raw["frame_generation"] == "2x");
        g = GraphicsSettings.Load(game); DlssFgRtx2030.Set(g,false); g.Save(game,"launcher");
        raw = json();
        Check(raw["dlss_fg_rtx2030"] is bool && !(bool)raw["dlss_fg_rtx2030"] && !DlssFgRtx2030.On(GraphicsSettings.Load(game)) && raw.ContainsKey("a_later_key"));
        g = GraphicsSettings.Load(game); DlssFgRtx2030.Set(g,true); g.Save(game,"launcher");
        g = GraphicsSettings.Load(game); g.Upscaler = "dlss"; g.FrameGeneration = "4x"; g.Save(game,"launcher");
        Check(DlssFgRtx2030.On(GraphicsSettings.Load(game)) && json().ContainsKey("a_later_key"));
        raw = json(); raw["dlss_fg_rtx2030"] = null; File.WriteAllText(file,Files.Json.Serialize(raw)); Check(DlssFgRtx2030.On(GraphicsSettings.Load(game)));
        raw["dlss_fg_rtx2030"] = "false"; File.WriteAllText(file,Files.Json.Serialize(raw)); Check(DlssFgRtx2030.On(GraphicsSettings.Load(game)));
        raw["dlss_fg_rtx2030"] = true; File.WriteAllText(file,Files.Json.Serialize(raw)); Check(DlssFgRtx2030.On(GraphicsSettings.Load(game)));
        raw["dlss_fg_rtx2030"] = false; File.WriteAllText(file,Files.Json.Serialize(raw)); Check(!DlssFgRtx2030.On(GraphicsSettings.Load(game)));
        raw["dlss_fg_rtx2030"] = true; File.WriteAllText(file,Files.Json.Serialize(raw));
        Check(Presets.Refused(new Dictionary<string,object> { {"dlss_fg_rtx2030",true} }) == null && Presets.Refused(new Dictionary<string,object> { {"dlss_fg_rtx2030",null} }) == null
            && Presets.Refused(new Dictionary<string,object> { {"dlss_fg_rtx2030","yes"} }).HasValue);
        var start = new System.Diagnostics.ProcessStartInfo();
        start.EnvironmentVariables.Remove(DlssFgRtx2030.Env);
        g = GraphicsSettings.Load(game); g.Apply(start,file); MfgUnlocker.Prepare(start,game,g);
        Check(!start.EnvironmentVariables.ContainsKey(DlssFgRtx2030.Env) && DlssFgRtx2030.Env == "COROQ_DLSS_FG_RTX2030");
        string forced = GameMenu.Tr("fr","menu.status.forced");
        Check(DlssFgRtx2030.Lock(null,forced) == null && DlssFgRtx2030.Lock(" ",forced) == null && DlssFgRtx2030.Lock("1",forced).Contains(DlssFgRtx2030.Env));

        FrameGen f;
        foreach (var gpu in new[]{rtx30,rtx20})
            foreach (bool on in new[]{true,false}) {
                f = FrameGen.For(gpu,true,null); f.MfgNext(true,true); f.RouteNext(on,true);
                Check(!f.RouteOn && f.Route == null && !f.Dlss && f.NoDlssOnRtx && f.Locked("2x","dlss") == "fgNoDlssStreamline" && f.Fsr && f.Generator("2x",null) == "fsr");
                Check(f.Locked("2x",null) == null && f.RunsFsr2("2x",null) && !f.ExperimentalOn("2x",null) && f.NoFsrKey == "fgFsrSoon");
            }
        string caps = Path.Combine(root,"fg2030-caps","capabilities.json"); Directory.CreateDirectory(Path.GetDirectoryName(caps));
        Check(FrameGen.FromFile(caps) == null && DlssFgRtx2030Report.Read(caps) == null);

        File.WriteAllText(caps,Demo.RouteCapabilities("rtx30","on",null));
        f = FrameGen.FromFile(caps); f.MfgNext(true,true); f.RouteNext(true,true);
        Check(f.Tier == "rtx30" && f.RtxSeries == 30 && f.Route.State == "on" && f.Route.ReasonId == "on" && f.Route.Most == "4x" && f.Route.Experimental && f.Route.Setting == true
            && f.Route.Tier == "rtx30" && DlssFgRtx2030.FailedWhy(f.Route) == null);
        Check(f.RouteOn && f.Dlss && f.Accepts["dlss"].SetEquals(new[]{"2x","3x","4x"}) && !f.NoDlssOnRtx && f.Generator("2x",null) == "dlss" && f.Locked("2x",null) == null && f.Locked("2x","dlss") == null);
        Check(f.ExperimentalOn("2x",null) && f.ExperimentalOn("2x","dlss") && !f.ExperimentalOn("off",null) && f.ExperimentalOn("4x",null) && !f.ExperimentalOn("2x","fsr"));
        foreach (var c in new[]{"3x","4x"}) Check(f.Locked(c,"dlss") == null && f.Locked(c,null) == null && f.Generator(c,null) == "dlss");
        foreach (var c in new[]{"5x","6x","8x","dynamic"}) Check(f.Locked(c,"dlss") == "fgNotOffered" && f.Locked(c,null) != null);
        Check(!f.Fsr && f.Accepts["fsr"].Count == 0 && f.EngineReason["fsr"].Contains("Streamline") && f.Locked("2x","fsr") == "fgFsrRoute" && f.NoFsrKey == "fgFsrRoute");
        Check(f.Mfg == null && MfgUnlocker.Status(f.MfgReport,rtx30,true,true)[0] == "mfgRtx2030Route" && f.MfgReport.ReasonId == "rtx2030_route");
        f = FrameGen.FromFile(caps); f.MfgNext(true,true); f.RouteNext(false,true);
        Check(!f.RouteOn && !f.Dlss && f.Accepts["dlss"].Count == 0 && f.NoDlssOnRtx && f.Locked("2x","dlss") == "fgNoDlssStreamline" && f.Fsr && f.Accepts["fsr"].SetEquals(new[]{"2x"}));
        Check(f.Generator("2x",null) == "fsr" && f.Locked("2x",null) == null && !f.ExperimentalOn("2x",null) && f.RunsFsr2("2x",null) && f.NoFsrKey == "fgFsrSoon");
        f = FrameGen.FromFile(caps); f.RouteNext(false,false);
        Check(!f.Dlss && !f.Fsr && f.Locked("2x",null) == "fgFsrSoon");
        var notAsked = Files.Json.Deserialize<Dictionary<string,object>>(Demo.RouteCapabilities("rtx30","on",null));
        var generators = (Dictionary<string,object>)((Dictionary<string,object>)notAsked["frame_generation"])["generators"];
        foreach (var name in FrameGen.Generators)
            generators[name] = new Dictionary<string,object> { {"available",false}, {"reason",null}, {"reason_id","not_asked"}, {"multipliers",new Dictionary<string,object>()} };
        f = FrameGen.From(notAsked); f.Available["fsr"] = true; f.Accepts["fsr"].Add("2x"); f.RouteNext(true,true);
        Check(f.RouteOn && f.Dlss && f.Accepts["dlss"].SetEquals(new[]{"2x","3x","4x"}) && !f.Fsr && f.Locked("2x",null) == null && f.Generator("2x",null) == "dlss" && f.Locked("2x","fsr") == "fgFsrRoute");
        f = FrameGen.FromFile(caps); f.DlssNeedsHags = true; f.Accepts["dlss"].Clear(); f.RouteNext(true,true);
        Check(f.RouteOn && f.Accepts["dlss"].SetEquals(new[]{"2x","3x","4x"}) && f.Locked("2x","dlss") == "fgNeedsHags");
        File.WriteAllText(caps,Demo.RouteCapabilities("rtx40","on",null));
        f = FrameGen.FromFile(caps); f.MfgNext(true,true); f.RouteNext(true,true);
        Check(!f.RouteOn && f.RtxSeries == 40 && !f.ExperimentalOn("2x",null));

        foreach (var why in new[]{new[]{"sr_failed","dlssFg2030WhySr"},new[]{"streamline_refused","dlssFg2030WhyStreamline"},new[]{"unlocker_files_missing","mfgWhyFilesMissing"},
                new[]{"unlocker_files_changed","mfgWhyFilesChanged"},new[]{"unlocker_settings_changed","mfgWhySettingsChanged"},new[]{"unlocker_load_failed","mfgWhyLoadFailed"},
                new[]{"unlocker_not_loaded","mfgWhyLoadFailed"},new[]{"a_later_reason","dlssFg2030WhyOther"}}) {
            File.WriteAllText(caps,Demo.RouteCapabilities("rtx30","failed",why[0]));
            bool optionOn = DlssFgRtx2030.On(GraphicsSettings.Load(game));
            f = FrameGen.FromFile(caps); f.MfgNext(true,true); f.RouteNext(optionOn,true);
            Check(optionOn && f.Route.State == "failed" && f.Route.ReasonId == why[0] && DlssFgRtx2030.FailedWhy(f.Route) == why[1] && f.Route.Most == null);
            Check(DlssFgRtx2030.On(GraphicsSettings.Load(game)) && json()["dlss_fg_rtx2030"] is bool && (bool)json()["dlss_fg_rtx2030"]);
            Check(!f.RouteOn && !f.Dlss && f.NoDlssOnRtx && f.EngineReason["dlss"].StartsWith("DLSS frame generation on an RTX 20 or 30 was let go",StringComparison.Ordinal)
                && f.Locked("2x","dlss") == "fgNoDlssStreamline");
            Check(f.Fsr && f.Accepts["fsr"].SetEquals(new[]{"2x"}) && f.Generator("2x",null) == "fsr" && f.Locked("2x",null) == null && f.Locked("2x","fsr") == null && !f.ExperimentalOn("2x",null));
            Check(MfgUnlocker.Status(f.MfgReport,rtx30,true,true)[0] == "mfgRtx2030Route");
        }
        File.WriteAllText(caps,Demo.RouteCapabilities("rtx30","off",null));
        f = FrameGen.FromFile(caps); f.RouteNext(true,true);
        Check(f.Route.State == "off" && f.Route.ReasonId == "off_by_player" && DlssFgRtx2030.FailedWhy(f.Route) == null && !f.RouteOn && !f.Dlss && f.NoDlssOnRtx && f.Fsr);
        var older = Files.Json.Deserialize<Dictionary<string,object>>(Demo.RouteCapabilities("rtx30","off",null)); older.Remove(DlssFgRtx2030.Field);
        f = FrameGen.From(older); f.RouteNext(true,true);
        Check(f.Route == null && !f.RouteOn && f.NoDlssOnRtx && DlssFgRtx2030.FailedWhy(null) == null);

        foreach (string code in Locale.Codes) {
            var menu = GameMenu.Texts(code);
            foreach (var key in new[]{DlssFgRtx2030.MenuKey,DlssFgRtx2030.MenuKey + ".help","search." + DlssFgRtx2030.MenuKey})
                Check(menu.ContainsKey(key) && menu[key].Length > 0 && menu[key].IndexOf("http") < 0 && menu[key].IndexOf("://") < 0);
            string label = menu[DlssFgRtx2030.MenuKey], hint = menu[DlssFgRtx2030.MenuKey + ".help"], keywords = menu["search." + DlssFgRtx2030.MenuKey];
            Check(label.Contains("DLSS") && (label.EndsWith(")") || label.EndsWith("）")) && label.Length <= 50 && label.IndexOf("dashdogy") < 0);
            Check(hint.Contains("×4") && hint.Contains("Streamline") && hint.IndexOf(label,StringComparison.OrdinalIgnoreCase) < 0);
            Check(keywords.Contains("rtx 20") && keywords.Contains("rtx 30") && keywords.Contains("dlss"));
            var l = new Locale(code);
            foreach (var key in new[]{"dlssFg2030Failed","dlssFg2030WhySr","dlssFg2030WhyStreamline","dlssFg2030WhyOther","fgFsrRoute"}) {
                Check(l.Strings.ContainsKey(key) && l.T(key,"x").Length > 0);
                string words = l.T(key,"x").ToLowerInvariant();
                Check(words.IndexOf("unlocker") < 0 && words.IndexOf("mfg") < 0 && words.IndexOf("http") < 0 && words.IndexOf("github") < 0 && words.IndexOf("://") < 0
                    && words.IndexOf("www.") < 0 && words.IndexOf("dashdogy") < 0);
            }
            Check(!l.Strings.ContainsKey("dlssFg2030Option") && !l.Strings.ContainsKey("dlssFg2030Hint") && !l.Strings.ContainsKey("search.dlssFg2030Option"));
            foreach (var why in new[]{"dlssFg2030WhySr","dlssFg2030WhyStreamline","dlssFg2030WhyOther","mfgWhyFilesMissing","mfgWhyFilesChanged","mfgWhySettingsChanged","mfgWhyLoadFailed"}) {
                string line = l.T("dlssFg2030Failed",l.T(why));
                Check(line.Contains(l.T(why)) && line.IndexOf('\n') < 0 && line.Length <= 140);
            }
            Check(l.T("fgFsrRoute").Contains("Streamline") && l.T("fgFsrRoute").Contains("DLSS") && l.T("fgExperimental").Length > 0);
        }
    }
    sealed class FormerCase { internal string Local, Home, Cache, Data; internal Preferences Prefs; }
    const string FormerName = "Earlier";
    static FormerCase FormerProfile(string root,string name) {
        var c = new FormerCase { Local = Path.Combine(root,name,"Local"), Home = Path.Combine(root,name,"Roaming","Coroq") };
        c.Cache = Path.Combine(c.Local,FormerName,"cache"); c.Data = Path.Combine(c.Local,FormerName,"data");
        Directory.CreateDirectory(c.Local); Directory.CreateDirectory(c.Home);
        c.Prefs = new Preferences { cache = c.Cache, data = c.Data };
        c.Prefs.Write(c.Home);
        return c;
    }
    static void MovedWhileRead(string source,string dest) {
        string one = Path.Combine(source,"one"), beside = Path.GetDirectoryName(source), said = null;
        Func<string[]> parked = () => Directory.GetDirectories(beside,".indica-*");
        int tries = Updater.LockedRetries;
        Exception refused = null;
        var chosen = new List<bool>();
        try {
            var read = KeptVersionChecks.Hold(one,FileShare.Read);
            Relocation.Move(source,dest,n => {},useNew => { chosen.Add(useNew); new System.Threading.Thread(() => { System.Threading.Thread.Sleep(700); read.Dispose(); }).Start(); },line => said = line);
            Check(chosen.SequenceEqual(new[]{ true }) && !Directory.Exists(source) && File.ReadAllText(Path.Combine(dest,"one")) == "original" && parked().Length == 0 && said == null);
            Directory.Move(dest,source);

            Updater.LockedRetries = 6;
            chosen.Clear();
            using (KeptVersionChecks.Hold(one,FileShare.Read)) try { Relocation.Move(source,dest,n => {},chosen.Add,line => said = line); } catch (IOException e) { refused = e; }
            Check(refused != null && Files.Busy(refused) && refused.Message.Contains(one) && chosen.SequenceEqual(new[]{ true, false }) && File.ReadAllText(one) == "original" && !Directory.Exists(dest) && parked().Length == 0 && said == null);

            Updater.LockedRetries = 2;
            File.WriteAllBytes(Path.Combine(source,"large"),new byte[1 << 25]);
            for (int attempt = 0; said == null; attempt++) {
                Check(attempt < 10);
                FileStream held = null;
                bool over = false;
                var watch = new System.Threading.Thread(() => {
                    while (!System.Threading.Volatile.Read(ref over) && held == null) {
                        string at = parked().FirstOrDefault();
                        if (at != null) try { held = new FileStream(Path.Combine(at,"one"),FileMode.Open,FileAccess.Read,FileShare.Read); } catch (IOException) {}
                    }
                });
                chosen.Clear(); refused = null;
                try { Relocation.Move(source,dest,n => {},useNew => { chosen.Add(useNew); if (useNew) { File.WriteAllText(Path.Combine(source,"later"),"new"); watch.Start(); } },line => said = line); }
                catch (Exception e) { refused = e; }
                System.Threading.Volatile.Write(ref over,true); watch.Join();
                if (held != null) held.Dispose();
                Check(refused != null);
                if (said == null) { Check(File.Exists(one) && !Directory.Exists(dest)); File.Delete(Path.Combine(source,"later")); }
            }
            string kept = parked().Single();
            Check(said.Contains(kept) && chosen.SequenceEqual(new[]{ true }) && File.ReadAllText(Path.Combine(kept,"later")) == "new" && File.ReadAllText(Path.Combine(dest,"one")) == "original" && !Directory.Exists(source));
            Directory.Move(kept,source); Files.RemoveTree(dest);
        } finally { Updater.LockedRetries = tries; }
        File.Delete(Path.Combine(source,"large")); File.Delete(Path.Combine(source,"later"));
    }
    static List<FormerFolders.Outcome> FormerRun(FormerCase c,bool busy,bool sameDisk,long free) {
        return FormerFolders.Run(c.Prefs,c.Home,c.Local,() => busy,(a,b) => sameDisk,p => free,new DateTime(2026,12,9,18,30,0));
    }
    static void ProfileLock(string root) {
        bool held;
        string real = Path.Combine(root,"lock-real"), moved = Path.Combine(root,"lock-moved"), file = Path.Combine(root,"lock-file");
        Directory.CreateDirectory(real);
        Check(CliPromiseChecks.Junction(moved,real));
        using (var taken = ProfileFile.Reserve(moved,out held)) {
            Check(taken != null && !held && ProfileFile.Held(real) && ProfileFile.Held(moved));
            Check(ProfileFile.Reserve(real,out held) == null && held);
        }
        Check(!ProfileFile.Held(real));
        File.WriteAllText(file,"");
        Check(ProfileFile.Reserve(file,out held) == null && !held);
        var kept = new FileInfo(Path.Combine(real,"session.lock")) { IsReadOnly = true };
        Check(ProfileFile.Reserve(real,out held) == null && !held);
        kept.IsReadOnly = false;
        Directory.Delete(moved);
    }
    static void FormerPut(string path,string text) { Directory.CreateDirectory(Path.GetDirectoryName(path)); File.WriteAllText(path,text); }
    static void FormerSignCache(string cache) { FormerPut(Path.Combine(cache,"series-x","pipelines","created-pipelines.bin"),"VICPSOS1rec"); }
    static void FormerSignData(string data) {
        FormerPut(Path.Combine(data,"7952987A","saves","SARC0000~0","v1","slot"),"save-1");
        FormerPut(Path.Combine(data,"7952987A","storage","settings","s"),"settings");
    }
    static string FormerLog(FormerCase c) { string file = Path.Combine(c.Home,"launcher.log"); return File.Exists(file) ? File.ReadAllText(file) : ""; }
    static string FormerSettings(FormerCase c) { return File.ReadAllText(Path.Combine(c.Home,"settings")); }
    static bool FormerBackups(FormerCase c) {
        string parent = Path.Combine(c.Local,"Coroq");
        return Directory.Exists(parent) && Directory.EnumerateDirectories(parent,FormerFolders.BackupPrefix + "*").Any();
    }
    static void FormerFoldersChecks(string root) {
        const long Plenty = 1L << 40;
        foreach (string code in Locale.Codes) {
            var words = new Locale(code);
            Check(words.T("formerMoved","X:").Contains("X:") && words.T("formerSaves","Y:").Contains("Y:") && words.T("formerTaken","W:").Contains("W:")
                && words.T("formerNoRoom","C:","2 GiB").Contains("C:") && words.T("formerNoRoom","C:","2 GiB").Contains("2 GiB")
                && words.T("formerFailed","V:").Contains("V:") && words.T("formerMovedTitle").Length > 0);
        }
        string names = Path.Combine(root,"names","Local");
        Check(FormerFolders.Candidate(Path.Combine(names,FormerName,"cache").ToUpperInvariant() + "\\",names,"cache")
            && FormerFolders.Candidate(Path.Combine(names,"Other","data"),names,"data"));
        Check(!FormerFolders.Candidate(Path.Combine(names,FormerName,"data"),names,"cache") && !FormerFolders.Candidate(Path.Combine(names,"coroq","cache"),names,"cache")
            && !FormerFolders.Candidate(Path.Combine(names,"kelvaroq","cache"),names,"cache") && !FormerFolders.Candidate(Path.Combine(names,"vodka","cache"),names,"cache")
            && !FormerFolders.Candidate(Path.Combine(names,"Indica","cache"),names,"cache")
            && !FormerFolders.Candidate(Path.Combine(names,FormerName,"Coroq-cache"),names,"cache") && !FormerFolders.Candidate(Path.Combine(names,"a","b","cache"),names,"cache")
            && !FormerFolders.Candidate(Path.Combine(root,"elsewhere",FormerName,"cache"),names,"cache") && !FormerFolders.Candidate(Path.Combine(names,"cache"),names,"cache")
            && !FormerFolders.Candidate(null,names,"cache") && !FormerFolders.Candidate("cache",names,"cache"));
        string signs = Path.Combine(root,"signs");
        FormerSignCache(Path.Combine(signs,"a"));
        FormerPut(Path.Combine(signs,"b","cache-key.txt"),new string('0',63) + "f\n");
        FormerSignData(Path.Combine(signs,"d"));
        FormerPut(Path.Combine(signs,"g","4F1A22C0","saves","SettingsProfileSettings~1","v1","s"),"x");
        Check(FormerFolders.Signed(Path.Combine(signs,"a"),"cache") && FormerFolders.Signed(Path.Combine(signs,"b"),"cache")
            && FormerFolders.Signed(Path.Combine(signs,"d"),"data") && FormerFolders.Signed(Path.Combine(signs,"g"),"data"));
        FormerPut(Path.Combine(signs,"c","series-s","pipelines","created-pipelines.bin"),"OTHERTAG");
        FormerPut(Path.Combine(signs,"c","created-pipelines.bin"),"VICPSOS1");
        FormerPut(Path.Combine(signs,"c","cache-key.txt"),"not a key");
        FormerPut(Path.Combine(signs,"c","index.db"),"x");
        FormerPut(Path.Combine(signs,"e","7952987A","saves","slot"),"save");
        FormerPut(Path.Combine(signs,"e","NOTATITLE","storage","settings","s"),"x");
        Directory.CreateDirectory(Path.Combine(signs,"f"));
        Check(!FormerFolders.Signed(Path.Combine(signs,"c"),"cache") && !FormerFolders.Signed(Path.Combine(signs,"d"),"cache") && !FormerFolders.Signed(Path.Combine(signs,"e"),"data")
            && !FormerFolders.Signed(Path.Combine(signs,"f"),"cache") && !FormerFolders.Signed(Path.Combine(signs,"f"),"data") && !FormerFolders.Signed(Path.Combine(signs,"none"),"cache"));
        Check(Leftovers.Spared("Coroq") && Leftovers.Spared("Kelvaroq") && Leftovers.Spared("VODKA") && Leftovers.Spared("Indica") && !Leftovers.Spared(FormerName));

        var c = FormerProfile(root,"inert");
        FormerSignCache(c.Cache); FormerSignData(c.Data);
        FormerSignCache(Path.Combine(c.Local,"Coroq","cache")); FormerSignData(Path.Combine(c.Local,"Coroq","data"));
        FormerSignCache(Path.Combine(c.Local,"Kelvaroq","cache")); FormerSignData(Path.Combine(c.Local,"VODKA","data"));
        c.Prefs.cache = Path.Combine(c.Local,FormerName,"cache"); c.Prefs.data = Path.Combine(c.Local,FormerName,"data"); c.Prefs.Write(c.Home);
        string settings = FormerSettings(c), snap = OptionAChecks.Print(c.Local) + "\n" + OptionAChecks.Print(c.Home);
        var r = FormerRun(c,false,true,Plenty);
        Check(r.Count == 0 && FormerSettings(c) == settings && OptionAChecks.Print(c.Local) + "\n" + OptionAChecks.Print(c.Home) == snap
            && !Directory.Exists(Path.Combine(c.Local,"Indica")) && !Directory.EnumerateFileSystemEntries(c.Local,"saves-before-move-*",SearchOption.TopDirectoryOnly).Any());
        var loaded = Preferences.Load(c.Home);
        Check(Files.Names.Equals(loaded.cache,c.Prefs.cache) && Files.Names.Equals(loaded.data,c.Prefs.data) && OptionAChecks.Print(c.Local) + "\n" + OptionAChecks.Print(c.Home) == snap);
        Console.WriteLine("formerMove: Option A: FormerFolders.Run is inert; cache/data candidates and signatures kept, Coroq, Kelvaroq, VODKA and Indica spared, legacy paths never repointed");
    }
    static void KelvaroqImportChecks(string root) {
        Coroq.KelvaroqImportChecks.Run(Path.Combine(root,"kelvaroqImport"));
    }
    static void Reject(Action action) {
        try { action(); } catch (Exception ex) {
            if (ex is Problem || ex is InvalidDataException || ex is IOException || ex is ArgumentException) return;
            throw;
        }
        throw new InvalidOperationException("Unexpected success");
    }
    internal static bool ReadWhileHeld(string file,Func<bool> read) {
        for (int trial = 1; ; trial++) {
            var clock = System.Diagnostics.Stopwatch.StartNew();
            var held = new FileStream(file,FileMode.Open,FileAccess.Read,FileShare.None);
            long lasted = 0;
            var brief = new System.Threading.Thread(() => { System.Threading.Thread.Sleep(45); held.Dispose(); lasted = clock.ElapsedMilliseconds; });
            brief.Start();
            bool seen = false;
            try { seen = read(); } finally { brief.Join(); }
            if (seen || lasted < 75 || trial == 20) return seen;
        }
    }
    static void WithDefaultFeature(string key,Action test) {
        string previous = Environment.GetEnvironmentVariable(key);
        try { Environment.SetEnvironmentVariable(key,null); test(); }
        finally { Environment.SetEnvironmentVariable(key,previous); }
    }
    static void WithFeatureOff(string key,Action test) {
        string previous = Environment.GetEnvironmentVariable(key);
        try { Environment.SetEnvironmentVariable(key,"0"); test(); }
        finally { Environment.SetEnvironmentVariable(key,previous); }
    }
    internal static void Run(string suite,string root) {
        if (Files.Names.Equals(App.RoamingHome,App.ConsentHome)) throw new InvalidOperationException("self-test: a profile of its own is needed, never the player's");
        using (var own = System.Diagnostics.Process.GetCurrentProcess()) SettingsWriteLock.Taken = SettingsWriteLock.Name + "-" + own.Id;
        if (suite.StartsWith("cli",StringComparison.Ordinal)) {
            Environment.SetEnvironmentVariable("COROQ_CLI_CREATE_DIRS",null);
            Environment.SetEnvironmentVariable("COROQ_CLI_PROFILE_CHANGES",null);
            Environment.SetEnvironmentVariable("COROQ_CLI_BENCH_OUTPUT",null);
            Environment.SetEnvironmentVariable(CliChangelog.Variable,null);
            Environment.SetEnvironmentVariable("COROQ_MCP",null);
        }
        string home = Path.Combine(root,"preferences"), history = Path.Combine(home,"snapshots");
        var p = new Preferences { data = Path.Combine(root,"data"), cache = Path.Combine(root,"cache") };
        Directory.CreateDirectory(home);
        ReadyChecks.EngineProbe = () => null;
        switch (suite) {
            case "diagnostics":
                DiagnosticChecks.Run(root,home,p);
                Shell.DriverWorkChecks(root);
                break;
            case "hardware":
                HardwareProfiles(home,p);
                break;
            case "releases":
                foreach (string tag in new[]{"0.3.0","v0.3","v0.03.0","v0.3.0-beta","v1.2.3.4","v1.2.3\n","v0.2.0/other",
                                             "v0.3.1-test","v0.3.1-test.01","v0.3.1-Test.1","v0.3.1-test.1.2","v0.3.1+test.1"})
                    Check(Release.Number(tag) == null);
                Check(Release.Number("v0.3.1-test.1") > Release.Number("v0.3.0") && Release.Number("v0.3.1-test.1") < Release.Number("v0.3.1"));
                Check(Release.Number("v0.3.1-test.2") > Release.Number("v0.3.1-test.1") && Release.Number("v0.3.1-test.10") > Release.Number("v0.3.1-test.9"));
                Check(Release.Number("v0.3.1-test.3").ToString() == "0.3.1-test.3");
                break;
            case "updatePolicy":
                p.lastVersion = "0.2.0"; p.Write(home); Check(Preferences.Load(home).lastVersion == "0.2.0");
                p.lastVersion = "../../x"; p.Write(home); Check(Preferences.Load(home).lastVersion == null);
                break;
            case "startupRepair":
                WithDefaultFeature(StartupRepair.Switch,() => StartupRepairChecks.Run(root));
                break;
            case "nvidiaFiles":
                WithDefaultFeature(NvidiaFiles.Switch,() => { NvidiaFilesChecks.Run(root); Shell.NvidiaFilesWindowChecks(root,home); });
                break;
            case "dlss5File":
                WithDefaultFeature(NvidiaFiles.Switch,() => { Dlss5FileChecks.Run(root); Shell.Dlss5FileWindowChecks(root,home); });
                break;
            case "engine":
                var launcherName = Path.Combine(root,"coroq-cli.exe");
                var branded = Path.Combine(root,"coroq-engine.exe");
                Check(Product.EngineIn(root) == branded && !File.Exists(Product.EngineIn(root)));
                File.WriteAllText(launcherName,"launcher"); Check(Product.EngineIn(root) == branded && !File.Exists(Product.EngineIn(root)));
                File.WriteAllText(branded,"engine"); Check(Product.EngineIn(root) == branded);
                Check(Product.EngineNames.SequenceEqual(new[]{"coroq-engine.exe","coroq-engine-znver5.exe","coroq-engine-znver4.exe"})
                    && NvProfileTable.EngineExes.SequenceEqual(Product.EngineNames));
                foreach (string name in Product.EngineNames.Skip(1)) File.WriteAllText(Path.Combine(root,name),"engine of an earlier version");
                Check(Product.EngineIn(root) == branded);
                break;
            case "language":
                Check(Locale.Codes.Length == (InterfaceLanguages.Extended ? 9 : 7));
                Check(Locale.Names.Length == Locale.Codes.Length && Locale.Codes.Distinct().Count() == Locale.Codes.Length);
                if (InterfaceLanguages.Extended) {
                    Check(new Locale("system","PL_pl").T("settings") == "Ustawienia");
                    Check(new Locale("system","zh-Hans").T("settings") == "设置");
                    string generationZh;
                    if (!new Locale("zh-CN").Strings.TryGetValue("frameGen",out generationZh) || generationZh != "帧生成")
                        throw new InvalidOperationException("language: zh-CN/frameGen");
                    Check(GameMenu.Texts("zh-CN")["panel.frame_generation"] == "帧生成");
                    string generationPl;
                    if (!new Locale("pl").Strings.TryGetValue("frameGen",out generationPl) || generationPl != "Generowanie klatek")
                        throw new InvalidOperationException("language: pl/frameGen");
                    Check(GameMenu.Texts("pl")["panel.frame_generation"] == "Generowanie klatek");
                }
                var english = new Locale("en").Strings;
                Check(new[]{"FPS : 60","FPS: 60","50 %","Prêt ?","\u00AB jeu\u00A0\u00BB","\u00ABjeu\u00A0\u00BB","\u00AB\u00A0jeu \u00BB"}.All(t => LooseMark.IsMatch(t))
                    && !LooseMark.IsMatch("\u00AB\u00A0FPS\u00A0\u00BB\u00A0: 60, 50\u00A0%\u00A0; prêt\u00A0?! 21:30, 16:9, https://coroq.app, C:\\Jeux"));
                foreach (string code in Locale.Codes) {
                    var spoken = new Locale(code); var table = spoken.Strings; bool chinese = code == "zh-CN";
                    Check(spoken.Sentences(new string[0]) == "" && spoken.Sentences(new[]{ "1.","2." }) == (chinese ? "1.2." : "1. 2.") && spoken.Series(new[]{ "1","2" }) == (chinese ? "1\u30012" : "1, 2"));
                    Check(spoken.Named("1","2") == (chinese ? "1\uFF1A2" : code == "fr" ? "1\u00A0: 2" : "1: 2"));
                    Check(table.Count == english.Count && english.Keys.All(k => table.ContainsKey(k) && !String.IsNullOrWhiteSpace(table[k])));
                    foreach (var key in english.Keys)
                        Check(ArgumentsIn(english[key]).SequenceEqual(ArgumentsIn(table[key])));
                    if (code == "fr") foreach (var text in table.Concat(GameMenu.Texts(code)))
                        if (LooseMark.IsMatch(text.Value)) throw new InvalidOperationException("language: fr/" + text.Key + " needs a no-break space beside its mark: " + text.Value);
                    if (code == "pl" || code == "zh-CN") {
                        var menu = GameMenu.Texts(code);
                        var reference = GameMenu.Texts("en");
                        Check(menu.Count == reference.Count && reference.All(pair => menu.ContainsKey(pair.Key)
                            && String.IsNullOrWhiteSpace(menu[pair.Key]) == String.IsNullOrWhiteSpace(pair.Value)
                            && ArgumentsIn(pair.Value).SequenceEqual(ArgumentsIn(menu[pair.Key]))));
                    }
                }
                Check(new Locale("fr-CA").Code == "fr"); Check(new Locale("pt-PT").Code == "pt-BR");
                Shell.SizeChecks(root); break;
            case "settings":
                p.Write(home); var file = Path.Combine(home,"settings");
                var json = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(file));
                json["schema_version"] = 1; json.Remove("days"); json.Remove("recent"); json.Remove("updates");
                File.WriteAllText(file,Files.Json.Serialize(json));
                var migrated = Preferences.Load(home);
                Check(migrated.schema_version == 2 && migrated.days == 14 && migrated.recent == 8 && migrated.data == p.data);
                Check(Preferences.Load(home).schema_version == 2);
                json["schema_version"] = 17; File.WriteAllText(file,Files.Json.Serialize(json)); Reject(() => Preferences.Load(home));
                string setAside, unreadable = File.ReadAllText(file);
                var recovered = Preferences.LoadOrRecover(home,out setAside);
                Check(setAside != null && File.ReadAllText(setAside) == unreadable && recovered.library.Count == 0);
                File.WriteAllText(file,"{ not json"); Check(Preferences.LoadForReport(home).schema_version == 2 && File.Exists(file));
                Preferences.LoadOrRecover(home,out setAside);
                Check(setAside != null && File.ReadAllText(setAside) == "{ not json" && Directory.GetFiles(home,"settings.unreadable-*").Length == 2);
                Check(Preferences.LoadOrRecover(home,out setAside) != null && setAside == null);
                Check(ReadWhileHeld(file,() => { try { return Preferences.LoadOrRecover(home,out setAside) != null && setAside == null; } catch (IOException) { return false; } }));
                File.WriteAllText(file,""); Preferences.LoadOrRecover(home,out setAside); Check(setAside != null && File.ReadAllText(setAside) == "");
                File.WriteAllText(file,"null"); Preferences.LoadOrRecover(home,out setAside); Check(setAside != null);
                p.Write(home); var overlap = File.ReadAllText(file).Replace(Files.Json.Serialize(p.cache),Files.Json.Serialize(p.data));
                File.WriteAllText(file,overlap); Reject(() => Preferences.LoadOrRecover(home,out setAside)); Check(File.ReadAllText(file) == overlap);
                p.cache = p.data; Reject(() => p.Write(home)); break;
            case "folderConflictShowsNestedCache":
            case "folderConflict":
                FolderConflictChecks.Run(suite,root,home,p);
                break;
            case "paths":
                string config = Path.Combine(root,"MicrosoftGame.Config"), exe = Path.Combine(root,"bin","sample.exe");
                Directory.CreateDirectory(Path.GetDirectoryName(exe)); File.WriteAllBytes(exe,new byte[0]);
                Reject(() => Installation.Select(exe)); Reject(() => Installation.Select(root));
                File.WriteAllText(config,"<Game><ExecutableList><!-- <Executable Name='ignored.exe'/> --><Executable Name='bin/sample.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>",Encoding.Unicode);
                Check(Installation.Select(root).Image == exe); Check(Installation.Select(exe).Root == root);
                var other = Path.Combine(root,"other.exe"); File.WriteAllText(other,""); Reject(() => Installation.Select(other));
                Directory.CreateDirectory(Path.Combine(root,"bin","data","deep","four"));
                Check(Installation.Select(Path.Combine(root,"bin","data","deep")).Root == root);
                Reject(() => Installation.Select(Path.Combine(root,"bin","data","deep","four")));
                string title = Path.Combine(root,"Store Title"), content = Path.Combine(title,"Content");
                Directory.CreateDirectory(content); File.WriteAllBytes(Path.Combine(content,"game.exe"),new byte[0]);
                File.WriteAllText(Path.Combine(content,"MicrosoftGame.Config"),"<Game><ExecutableList><Executable Name='game.exe' TargetDeviceFamily='Scarlett'/><Executable Name='pc.exe' TargetDeviceFamily='PC'/></ExecutableList></Game>");
                Check(Installation.Select(title).Root == content && Installation.Select(title).Image == Path.Combine(content,"game.exe"));
                Func<Action,string> reason = act => { try { act(); } catch (Problem ex) { return ex.Message; } return null; };
                File.WriteAllText(config,"<Game><ExecutableList><Executable Name='game.exe' TargetDeviceFamily='PC'/></ExecutableList></Game>");
                Check(reason(() => Installation.Select(root)) == "pcVersion");
                File.WriteAllText(config,"<Game><ExecutableList><Executable Name='game.exe' TargetDeviceFamily='XboxOne'/></ExecutableList></Game>");
                Check(reason(() => Installation.Select(root)) == "notSeries");
                File.WriteAllText(config,"<Game><ExecutableList><Executable Name='missing.exe'/></ExecutableList></Game>");
                Check(reason(() => Installation.Select(root)) == (GameFolder.Enabled ? "exeMissingNamed" : "exeMissing") && reason(() => Installation.Select(exe)) == "wrongExe");
                File.WriteAllText(config,"<Game><ExecutableList><Executable Name='bin/sample.exe'/><Executable Name='other.exe'/></ExecutableList></Game>");
                Check(reason(() => Installation.Select(root)) == "ambiguous" && Installation.Select(exe).Image == exe);
                Check(reason(() => Installation.Select(@"C:\Program Files\WindowsApps\Studio.Game_1.0_x64__abc")) == "protectedFolder");
                File.WriteAllText(config,"<Game><ExecutableList><Executable Name='../outside.exe'/></ExecutableList></Game>"); Check(reason(() => Installation.Select(root)) == "badManifest");
                File.WriteAllText(config,"<"); Check(reason(() => Installation.Select(root)) == "badManifest");
                Check(reason(() => GameFolder.Apart(Path.Combine(root,"apart"),p)) == null && reason(() => GameFolder.Apart(root,p)) == "gameHoldsCoroq" && reason(() => GameFolder.Apart(Path.Combine(p.cache,"game"),p)) == "gameHoldsCoroq");
                break;
            case "retention":
                DateTime now = new DateTime(2026,11,10,16,0,0,DateTimeKind.Utc);
                var samples = new[]{0,1,2,24,25,48,72}.Select(h => new Snapshot { Info = new Manifest { created_at = now.AddHours(-h).ToString("o") } }).ToList();
                Check(Archives.Expired(samples,now,2,3).SequenceEqual(new[]{samples[2],samples[4],samples[6]}));
                Check(Archives.Expired(samples,now,1,0).Count() == 6); break;
            case "move":
                Directory.CreateDirectory(p.cache); File.WriteAllText(Path.Combine(p.cache,"one"),"original");
                var dest = Path.Combine(root,"target");
                Reject(() => Relocation.Move(p.cache,dest,n => {},delegate { throw new IOException(); }));
                Check(!Directory.Exists(dest) && Files.Size(p.cache) == 8);
                Reject(() => Relocation.Move(p.cache,dest,n => {},useNew => {
                    if (useNew) File.WriteAllText(Path.Combine(p.cache,"changed"),"new");
                }));
                Check(!Directory.Exists(dest) && File.Exists(Path.Combine(p.cache,"changed")));
                MovedWhileRead(p.cache,dest);
                int last = 0; Relocation.Move(p.cache,dest,n => last = n,delegate {});
                Check(last == 100 && !Directory.Exists(p.cache) && File.ReadAllText(Path.Combine(dest,"one")) == "original"); break;
            case "clear":
                foreach (var name in new[]{"shaders","pipelines"}) {
                    var dir = Path.Combine(p.cache,name); Directory.CreateDirectory(dir); File.WriteAllText(Path.Combine(dir,"entry"),"cache");
                }
                Files.ClearShaders(p.cache); Check(!Directory.Exists(Path.Combine(p.cache,"shaders")) && Files.Size(p.cache) == 5);
                Directory.CreateDirectory(p.data); File.WriteAllText(Path.Combine(p.data,"slot"),"saved");
                Archives.ClearData(p,history,"def"); Check(Files.Size(p.data) == 0);
                Archives.Restore(Archives.History(history).Single().Path,p,history,"def");
                Check(File.ReadAllText(Path.Combine(p.data,"slot")) == "saved");
                break;
            case "options":
                var info = new System.Diagnostics.ProcessStartInfo { UseShellExecute = false };
                foreach (var gone in new[]{"COROQ_LAUNCHER_MONITOR","COROQ_STATS_SHM","COROQ_F10_EXPAND"}) info.EnvironmentVariables.Remove(gone);
                var game = new Installation { Image = Path.Combine(root,"bin","sample.exe"), Root = root };
                p.preload = false;
                Product.Configure(info,game,p,new Locale("en"),true);
                Check(info.EnvironmentVariables["COROQ_GAME_DIR"] == root && info.EnvironmentVariables["COROQ_CACHE_DIR"] == Path.Combine(p.cache,"series-x") &&
                    info.EnvironmentVariables["COROQ_DATA_DIR"] == p.data && info.EnvironmentVariables["COROQ_PIPELINE_PRECOMPILE"] == "0");
                Check(!info.EnvironmentVariables.ContainsKey("COROQ_LAUNCHER_MONITOR") && !info.EnvironmentVariables.ContainsKey("COROQ_STATS_SHM"));
                Check(info.EnvironmentVariables["COROQ_LAUNCHER"] == "1" && info.EnvironmentVariables["COROQ_LANGUAGE"] == "en" &&
                    info.EnvironmentVariables["COROQ_LAUNCHER_DARK"] == "1" && !info.EnvironmentVariables.ContainsKey("COROQ_LAUNCHER_ZOOM"));
                Check(info.EnvironmentVariables["COROQ_REDUCE_TRANSPARENCY"] == (p.solidPanels || Materials.SystemOpaque ? "1" : "0"));
                Check(!info.EnvironmentVariables.ContainsKey("COROQ_F10_EXPAND"));
                info.EnvironmentVariables["COROQ_F10_EXPAND"] = "0";
                p.solidPanels = true; p.textSize = "large"; p.expandSections = true;
                Product.Configure(info,game,p,new Locale("en"),false,null,"series-s");
                Check(info.EnvironmentVariables["COROQ_F10_EXPAND"] == "0");
                info.EnvironmentVariables.Remove("COROQ_F10_EXPAND");
                Product.Configure(info,game,p,new Locale("en"),false,null,"series-s");
                Check(info.EnvironmentVariables["COROQ_F10_EXPAND"] == "1");
                Check(info.EnvironmentVariables["COROQ_CACHE_DIR"] == Path.Combine(p.cache,"series-s") && info.EnvironmentVariables["COROQ_LAUNCHER_DARK"] == "0");
                Check(info.EnvironmentVariables["COROQ_LAUNCHER_ZOOM"] == "1.3");
                Check(info.EnvironmentVariables["COROQ_REDUCE_TRANSPARENCY"] == "1");
                break;
            case "session":
                Directory.CreateDirectory(p.data);
                string state = Path.Combine(p.data,"slot");
                File.WriteAllText(state,"before");
                Check(Session.Run(p,history,"abc",true,delegate {
                    Check(Archives.History(history).Single().Info.reason == "beforeLaunch");
                    File.WriteAllText(state,"after"); return 0;
                }) == 0);
                Check(Archives.History(history).Count == 2 && Archives.History(history)[0].Info.reason == "afterExit");
                Check(Session.Run(p,history,"abc",true,delegate { return 2; }) == 2);
                Check(Archives.History(history).Count == 2);
                File.WriteAllText(state,"third");
                Check(Session.Run(p,history,"abc",true,delegate { return 2; }) == 2);
                Check(Archives.History(history).Count == 3);
                Session.Run(p,history,"abc",false,delegate { return 0; });
                Check(Archives.History(history).Count == 3);
                ProfileLock(root);
                break;
            case "recovery":
                Directory.CreateDirectory(history);
                var token = Guid.NewGuid().ToString("N");
                var prefix = Path.Combine(root,".indica-" + token);
                var pending = new Archives.Replacement { token = token, destination = p.data };
                Check(pending.Previous == prefix + ".previous" && pending.Incoming == prefix + ".incoming");
                Directory.CreateDirectory(prefix + ".previous");
                File.WriteAllText(Path.Combine(prefix + ".previous","save"),"last good");
                Directory.CreateDirectory(prefix + ".incoming");
                File.WriteAllText(Path.Combine(history,"replacement.json"),Files.Json.Serialize(pending));
                Archives.Recover(p.data,history); Archives.Recover(p.data,history);
                Check(File.ReadAllText(Path.Combine(p.data,"save")) == "last good");
                Check(!Directory.Exists(prefix + ".incoming") && !Directory.Exists(prefix + ".previous"));
                Check(!File.Exists(Path.Combine(history,"replacement.json")) && Directory.GetFiles(history,"replacement-*.json").Length == 0);
                break;
            case "archive":
                Directory.CreateDirectory(Path.Combine(p.data,"empty")); string save = Path.Combine(p.data,"save");
                File.WriteAllText(save,"first");
                string snapshot = Archives.Write(p.data,history,"abc","manual","sample");
                string export = Path.Combine(root,"export.zip"); Archives.Export(snapshot,export);
                File.WriteAllText(save,"second"); Archives.Restore(export,p,history,"def");
                Check(File.ReadAllText(save) == "first" && Directory.Exists(Path.Combine(p.data,"empty")));
                var backup = Archives.History(history).Single(s => s.Info.reason == "beforeRestore");
                Archives.Restore(backup.Path,p,history,"def"); Check(File.ReadAllText(save) == "second");
                foreach (string fault in new[]{"version","checksum","traversal","missing","corrupt"}) {
                    var damaged = Path.Combine(root,fault + ".zip"); File.Copy(export,damaged);
                    if (fault == "corrupt") File.WriteAllText(damaged,"invalid");
                    else using (var stream = File.Open(damaged,FileMode.Open)) using (var zip = new ZipArchive(stream,ZipArchiveMode.Update)) {
                        var e = zip.GetEntry("manifest.json"); Manifest m;
                        using (var r = new StreamReader(e.Open())) m = Files.Json.Deserialize<Manifest>(r.ReadToEnd());
                        e.Delete();
                        if (fault == "version") m.format_version = 0;
                        if (fault == "checksum") m.files[0].sha256 = new string('0',64);
                        if (fault == "traversal") m.files[0].path = "../escape";
                        if (fault != "missing") using (var w = new StreamWriter(zip.CreateEntry("manifest.json").Open())) w.Write(Files.Json.Serialize(m));
                    }
                    Reject(() => Archives.Restore(damaged,p,history,"def"));
                    Check(File.ReadAllText(save) == "second" && !File.Exists(Path.Combine(root,"escape")));
                }
                break;
            case "discordGame":
                Shell.DiscordGameChecks(root,home);
                break;
            case "discordApp":
                Shell.DiscordAppChecks(root,home);
                break;
            case "library":
                Library(root,home,p);
                break;
            case "graphics":
                GraphicsFile(home);
                Shell.IntroOnceChecks(root);
                break;
            case "frameGen":
                FrameGenChoices(root);
                break;
            case "optimize":
                OptimizeChecks.Run(home);
                break;
            case "amdReflex":
                AmdReflexChecks.Run();
                break;
            case "lowLatency44":
                LowLatency44Checks.Run(root);
                Shell.LowLatency44WindowChecks(home);
                break;
            case "wheelZoom":
                WheelZoomChecks.Run();
                break;
            case "suggest38":
                Shell.Suggest38Checks(root);
                break;
            case "memory38":
                WithDefaultFeature(CommitAdvice.Switch,Memory38Checks.Run);
                break;
            case "small38":
                Shell.Small38Checks(root);
                break;
            case "skippedStart":
                WithDefaultFeature(Shell.SkippedAdvice,() => Shell.SkippedStartChecks(root));
                break;
            case "mfgDriver":
                WithDefaultFeature(Requirements.MfgDriverSwitch,() => Shell.MfgDriverChecks(home));
                break;
            case "commitAdvice":
                WithDefaultFeature(CommitAdvice.Switch,() => WithDefaultFeature(CommitAdvice.HeadroomSwitch,CommitAdviceChecks.Run));
                break;
            case "pageFileRestore":
                WithDefaultFeature(CommitAdvice.Switch,() => WithDefaultFeature(PageFileRestore.Switch,
                    () => WithDefaultFeature(CommitAdvice.HeadroomSwitch,() => PageFileRestoreChecks.Run(home))));
                break;
            case "folderRefusal":
            case "folderSecondary":
                Shell.FolderRefusalChecks(suite,root,home,p);
                break;
            case "wineFolder46":
                Shell.WineFolder46Checks(root);
                break;
            case "setupStorage":
                Shell.SetupStorageChecks(root,home,p);
                break;
            case "cache38":
                Shell.Cache38Checks(root);
                break;
            case "prep38":
                Shell.Prep38Checks(root);
                break;
            case "tray38":
                Shell.Tray38Checks(root);
                break;
            case "intensity38":
                Shell.Intensity38Checks(root);
                break;
            case "prepClock43":
                PrepClock43Checks.Run(root);
                break;
            case "settingsMig43":
                SettingsMig43Checks.Run(root);
                break;
            case "cardMemory38":
                CardMemory38Checks.Run(root);
                break;
            case "gi38":
                Shell.Gi38Checks(root);
                break;
            case "gameFolder43":
                Shell.GameFolder43Checks(root);
                break;
            case "fg38":
                Fg38Checks.Run();
                break;
            case "tearing":
                Shell.TearingChecks(root);
                break;
            case "hdr38":
                Shell.Hdr38Checks(root);
                break;
            case "hdrTone39":
                Shell.HdrTone39Checks(root);
                break;
            case "flowScreen":
                Shell.FlowScreenChecks(root);
                break;
            case "colorFilter":
                Shell.ColorFilterChecks(root);
                break;
            case "hdrLook":
                Shell.HdrLookChecks(root);
                break;
            case "toolName38":
                Shell.ToolName38Checks(root);
                break;
            case "launch38":
                Shell.Launch38Checks(root);
                break;
            case "screenEffects39":
                Shell.ScreenEffects39Checks(root);
                break;
            case "quietGame":
                Shell.QuietGameChecks(home);
                break;
            case "minimizeGame":
            case "minimizeBench":
                Shell.MinimizeChecks(home,suite == "minimizeBench");
                break;
            case "quietCpu":
                Shell.QuietCpu(home);
                break;
            case "thenPlay":
                ThenPlayChecks.Run();
                break;
            case "afterSession":
                AfterSessionChecks.Run();
                break;
            case "textFit":
                TextChecks.Run();
                break;
            case "cacheKey":
                CacheKeyTable(root);
                break;
            case "outdatedNotice":
                OutdatedNotice(root);
                break;
            case "outdatedNoticeInside":
                Shell.OutdatedChecks(root,home);
                break;
            case "autoPrepare":
                OutdatedNotice(root,"autoPrepareInside");
                break;
            case "autoPrepareInside":
                Shell.AutoPrepareChecks(root,home);
                break;
            case "driverNotice":
                OutdatedNotice(root,"driverNoticeInside");
                break;
            case "driverNoticeInside":
                Shell.DriverNoticeChecks(root,home);
                break;
            case "prepQuiet":
                OutdatedNotice(root,"prepQuietInside");
                break;
            case "prepQuietInside":
                Shell.PrepQuietChecks(root,home);
                break;
            case "prepNotice":
                OutdatedNotice(root,"prepNoticeInside");
                break;
            case "shaderKeys":
                OutdatedNotice(root,"shaderKeysInside");
                break;
            case "shaderKeysInside":
                Shell.ShaderKeysChecks(root,home);
                break;
            case "prepNoticeInside":
                Shell.PrepNoticeChecks(root,home);
                break;
            case "atomicWrite":
                AtomicWriteChecks.Run(root);
                break;
            case "vehicleCameraRows":
                VehicleCameraRowsChecks.Run();
                break;
            case "playerSwitches":
                Shell.PlayerSwitchesChecks(root,home);
                break;
            case "startOptions":
                StartOptionsChecks.Run(root);
                break;
            case "prepMemory":
                OutdatedNotice(root,"prepMemoryInside");
                break;
            case "prepMemoryInside":
                Shell.PrepMemoryChecks(root,home);
                break;
            case "shaderHeap":
                OutdatedNotice(root,"shaderHeapInside");
                break;
            case "shaderHeapInside":
                Shell.ShaderHeapChecks(root,home);
                break;
            case "readyOnce":
                PlayPackage(root,"readyOnceInside");
                break;
            case "readyOnceInside":
                Shell.ReadyOnceChecks(root,home);
                break;
            case "nvCache":
                NvCacheChecks();
                break;
            case "prepLevels":
                OutdatedNotice(root,"prepLevelsInside");
                break;
            case "benchOthers": {
                var ours = new HashSet<int> { 1234, 5678 };
                bool ok = !BenchProbe.CountsAsOther("coroq-engine",99,ours) && !BenchProbe.CountsAsOther("Coroq",98,ours) && !BenchProbe.CountsAsOther("coroq-watch",97,ours)
                    && !BenchProbe.CountsAsOther("anything",1234,ours) && !BenchProbe.CountsAsOther("dwm",96,ours) && !BenchProbe.CountsAsOther("audiodg",95,ours)
                    && !BenchProbe.CountsAsOther("System",4,ours) && !BenchProbe.CountsAsOther("Idle",0,ours) && !BenchProbe.CountsAsOther("NVDisplay.Container",94,ours)
                    && !BenchProbe.CountsAsOther("csrss",93,ours) && BenchProbe.CountsAsOther("MsMpEng",92,ours) && BenchProbe.CountsAsOther("chrome",91,ours)
                    && BenchProbe.CountsAsOther("NVIDIA Overlay",90,ours);
                if (!ok) throw new InvalidOperationException("benchOthers: ours, the system's and the driver's never counted; another program counted");
                var primed = new Dictionary<int,long>();
                BenchProbe.OthersTicks(primed,new HashSet<int>());
                long second = BenchProbe.OthersTicks(primed,new HashSet<int>());
                if (second < 0 || primed.Count == 0) throw new InvalidOperationException("benchOthers: the sum over this PC's processes");
                double? busy = BenchProbe.BusyNow(300);
                if (busy.HasValue && (busy.Value < 0 || busy.Value > 100)) throw new InvalidOperationException("benchOthers: a share in 0 to 100");
                DriverThreadChecks();
                Console.WriteLine("benchOthers: Coroq's processes, Windows' own and the graphics drivers' never counted as other programs; the driver's threads counted whatever their number was called before");
                break;
            }
            case "completeRuns":
                OutdatedNotice(root,"completeRunsInside");
                break;
            case "completeRunsInside":
                Shell.CompleteRunsChecks(root,home);
                break;
            case "prepLevelsInside":
                Shell.PrepLevelsChecks(root,home);
                break;
            case "prepIntensity":
                PrepIntensityChecks();
                break;
            case "rtNextLaunch":
                RtNextLaunchChecks();
                break;
            case "rtChoice":
                Shell.RtChoiceChecks(root);
                break;
            case "sessionPhase":
                SessionPhaseChecks();
                break;
            case "benchWait":
                BenchWaitChecks(root);
                break;
            case "aslrPolicy":
                AslrChecks.Policy();
                break;
            case "aslr":
                AslrChecks.Run(root);
                break;
            case "engineSwitches":
                EngineSwitchesChecks.Run(root);
                break;
            case "windows10Checks":
                Windows10Checks();
                break;
            case "prepGuardTree":
                PrepGuardTree();
                break;
            case "prepEngineGuard":
                OutdatedNotice(root,"prepEngineGuardInside");
                break;
            case "prepEngineGuardInside":
                Shell.PrepEngineGuardChecks(root,home);
                break;
            case "nextBadge":
                OutdatedNotice(root,"nextBadgeInside");
                break;
            case "nextBadgeInside":
                Shell.NextBadgeChecks(root,home);
                break;
            case "prepEta":
                PrepEtaChecks();
                break;
            case "settingsSearch":
                OutdatedNotice(root,"settingsSearchInside");
                break;
            case "settingsSearchInside":
                Shell.SettingsSearchChecks(root,home);
                break;
            case "keyDefaults":
                KeyDefaultsChecks();
                break;
            case "keyLayout":
                KeyLayoutChecks();
                break;
            case "keyContexts": KeyContextChecks.Run(home); break;
            case "pcKeys": PcKeysChecks.Run(root,home,p); break;
            case "nativeKeys": NativeKeyChecks.Run(home); break;
            case "nativeOptIn": NativeOptInChecks.Run(home); break;
            case "flightKeys": FlightKeyChecks.Run(home); break;
            case "benchVersion":
                BenchVersionChecks(root);
                break;
            case "overlayMetrics":
                OverlayMetricsChecks.Run(root);
                break;
            case "recorded":
                RecordedChecks(root);
                break;
            case "prepLast":
                PrepLastChecks();
                break;
            case "recommendedOutput":
                RecommendedOutputChecks();
                break;
            case "outputShapes":
                OutputShapesChecks();
                break;
            case "shapeRow":
                Shell.ShapeRowChecks(home);
                Shell.ScreenChoiceChecks(root,home);
                break;
            case "cacheOld":
                CacheOldChecks();
                break;
            case "budgetSteps":
                BudgetSteps();
                break;
            case "vramWide":
                Shell.VideoBudgetChecks(root,home,p);
                break;
            case "vramLimits":
                if (!(GameMenu.Limits[0] == 0 && GameMenu.Limits.Skip(1).SequenceEqual(Enumerable.Range(0,13).Select(i => 4096 + 1024 * i))
                    && new[]{4096,6144,8192,10240,12288}.All(GameMenu.Limits.Contains)))
                    throw new InvalidOperationException("vramLimits: 0, then 4096 to 16384 by 1024, the engine's list, earlier steps kept");
                Console.WriteLine("vramLimits: 0, then 4 to 16 GB by 1 GB, as the engine and F10");
                break;
            case "benchStandard":
                BenchStandardChecks();
                break;
            case "benchOutput":
                BenchOutputChecks.Run(home);
                break;
            case "outputStrip":
                Shell.OutputStripChecks();
                break;
            case "cliCommands":
                OutdatedNotice(root,"cliCommandsInside");
                break;
            case "cliCommandsInside":
                Shell.CliChecks(root,home);
                break;
            case "cliSweep":
                CliBenchChecks.Run();
                break;
            case "cliFromHelp46":
                CliFromHelp46Checks.Run();
                break;
            case "cliInfo":
                CliInfoChecks.Run(root,home);
                break;
            case "cliChangelog":
                CliChangelogChecks.Run(home);
                break;
            case "cliPaths":
                CliPathsChecks.Run(root,home);
                break;
            case "cliSessionsLimit46":
                CliSessionsLimit46Checks.Run(home);
                break;
            case "cliSendRemoved":
                CliSendRemovedChecks.Run(home);
                break;
            case "cliConsent": case "cliConfine":
                CliPromiseChecks.Run(suite,root,home);
                break;
            case "cliAgentsLocal46":
                AgentsLocal46Checks.Run();
                break;
            case "agentsOnByDefault": case "cliFamilies": case "cliMoreReads": case "cliMoreChanges": case "cliSettings": case "cliFormat":
                AgentsMcpChecks.Run(suite,root,home);
                break;
            case "agentSta": case "agentStaDialog": case "agentStaBanner": case "agentStaLegacy":
            case "cliAgentPolicy": case "cliMatrix": case "cliStop": case "cliYield": case "cliSteamYield": case "cliApply":
                Shell.AgentChecks(suite,root,home);
                break;
            case "altGrKeys": {
                var altGr = System.Windows.Input.ModifierKeys.Control | System.Windows.Input.ModifierKeys.Alt;
                var typed = new[]{
                    System.Windows.Input.Key.D3, System.Windows.Input.Key.D0, System.Windows.Input.Key.E,
                    System.Windows.Input.Key.Q, System.Windows.Input.Key.D7, System.Windows.Input.Key.D8, System.Windows.Input.Key.OemOpenBrackets,
                    System.Windows.Input.Key.D2, System.Windows.Input.Key.Oem1, System.Windows.Input.Key.OemQuotes,
                    System.Windows.Input.Key.A, System.Windows.Input.Key.O, System.Windows.Input.Key.L, System.Windows.Input.Key.S,
                    System.Windows.Input.Key.D1, System.Windows.Input.Key.D2, System.Windows.Input.Key.D4, System.Windows.Input.Key.K,
                    System.Windows.Input.Key.F, System.Windows.Input.Key.Enter, System.Windows.Input.Key.Tab };
                bool ok = typed.All(k => Shell.ShortcutOf(k,altGr,false) == null)
                    && typed.All(k => Shell.ShortcutOf(k,altGr | System.Windows.Input.ModifierKeys.Shift,false) == null)
                    && Shell.ShortcutOf(System.Windows.Input.Key.D3,System.Windows.Input.ModifierKeys.Control,true) == null
                    && Shell.ShortcutOf(System.Windows.Input.Key.K,System.Windows.Input.ModifierKeys.Control,true) == null
                    && Shell.ShortcutOf(System.Windows.Input.Key.D3,System.Windows.Input.ModifierKeys.Control,false) == "page:help"
                    && Shell.ShortcutOf(System.Windows.Input.Key.K,System.Windows.Input.ModifierKeys.Control,false) == "search"
                    && Shell.ShortcutOf(System.Windows.Input.Key.O,System.Windows.Input.ModifierKeys.Control,false) == "add"
                    && Shell.ShortcutOf(System.Windows.Input.Key.Tab,System.Windows.Input.ModifierKeys.Control | System.Windows.Input.ModifierKeys.Shift,false) == "section"
                    && Shell.ShortcutOf(System.Windows.Input.Key.D3,System.Windows.Input.ModifierKeys.None,false) == null
                    && Shell.TypingIn(new System.Windows.Controls.TextBox()) && Shell.TypingIn(new System.Windows.Controls.PasswordBox())
                    && !Shell.TypingIn(new System.Windows.Controls.Button()) && !Shell.TypingIn(null);
                if (!ok) throw new InvalidOperationException("altGrKeys: AltGr or a field never a shortcut, Ctrl alone one");
                Console.WriteLine("altGrKeys: AltGr (Ctrl+Alt) and typing in a field never trigger a shortcut; Ctrl alone does");
                break;
            }
            case "prepThreadsWhy": {
                var amd = new WarmupProgress { ThreadsAllowed = 8, ThreadsStarted = 8, ThreadsMemory = 8, ThreadsCap = 0 };
                var held = new WarmupProgress { ThreadsAllowed = 6, ThreadsStarted = 12, ThreadsMemory = 6, ThreadsCap = 12 };
                bool ok = amd.MemoryBound && held.MemoryBound && !new WarmupProgress { ThreadsAllowed = 12, ThreadsStarted = 12 }.MemoryBound;
                var report = new PrecompileReport();
                report.Add("precompile: threads at work: 8 busy, 8 allowed (memory 31, floor 4, launcher cap none, started 8), free memory 20480 MB, card cap 8 (amd rdna4: driver stability), bound card_cap");
                var said = new WarmupProgress(); report.Threads(said);
                ok &= said.ThreadsBound == "card_cap" && said.ThreadsCardCap == 8 && said.CardCapReason == "driver stability";
                var trial = new PrecompileReport();
                trial.Add("precompile: threads at work: 4 busy, 6 allowed (memory 31, floor 4, launcher cap none, started 6), free memory 20480 MB, card cap 6 (amd rdna3: COROQ_COMPILER_WORKERS_AMD), bound card_cap");
                var trialSaid = new WarmupProgress(); trial.Threads(trialSaid);
                ok &= trialSaid.CardCapReason == "COROQ_COMPILER_WORKERS_AMD" && trialSaid.ThreadsCardCap == 6;
                var mem = new PrecompileReport();
                mem.Add("precompile: threads at work: 6 busy, 6 allowed (memory 6, floor 4, launcher cap none, started 12), free memory 3000 MB, bound memory");
                var memSaid = new WarmupProgress(); mem.Threads(memSaid);
                ok &= memSaid.ThreadsBound == "memory" && memSaid.ThreadsCardCap == 0 && memSaid.CardCapReason == null;
                ok &= WarmSnapshot.Parse("{\"schema\":1,\"phase\":\"building\",\"eta_ms\":765000}").EtaMs == 765000 && WarmSnapshot.Parse("{\"phase\":\"building\",\"eta_ms\":null}").EtaMs == null
                    && WarmSnapshot.Parse("{\"phase\":\"done\",\"eta_ms\":0}").EtaMs == null && WarmSnapshot.Parse("not json").EtaMs == null;
                if (!ok) throw new InvalidOperationException("prepThreadsWhy: the AMD cap said as such, the free memory only when it holds");
                Console.WriteLine("prepThreadsWhy: 8 threads on an AMD card said as the driver's cap, never as free memory");
                break;
            }
            case "stability":
                StabilityChecks.Run(home);
                break;
            case "warmProgress":
                WithDefaultFeature("COROQ_WARMUP_PROGRESS",() => Shell.WarmProgressChecks(home));
                break;
            case "warmHeld":
                Shell.WarmHeldChecks(root,home);
                break;
            case "prepFinish":
                OutdatedNotice(root,"prepFinishInside");
                break;
            case "prepFinishInside":
                Shell.PrepFinishChecks(root,home);
                break;
            case "warmTail":
                OutdatedNotice(root,"warmTailInside");
                break;
            case "warmTailInside":
                Shell.WarmTailChecks(root,home);
                break;
            case "warmLoop":
                OutdatedNotice(root,"warmLoopInside");
                break;
            case "warmLoopInside":
                Shell.WarmLoopChecks(root,home);
                break;
            case "prepCount":
                OutdatedNotice(root,"prepCountInside");
                break;
            case "prepCountInside":
                Shell.PrepCountChecks(root,home);
                break;
            case "prepPartialState":
                PrepPartialState();
                break;
            case "fgBaseAdvice": {
                bool ok = Shell.FgBaseLow(true,21.5,"2x") && !Shell.FgBaseLow(true,31,"2x") && !Shell.FgBaseLow(false,21.5,"2x") && !Shell.FgBaseLow(true,21.5,"off")
                    && !Shell.FgBaseLow(true,0,"2x") && Shell.NotchLower("quality") == "balanced" && Shell.NotchLower("balanced") == "performance"
                    && Shell.NotchLower("dlaa") == "quality" && Shell.NotchLower("performance") == null && Shell.NotchLower("ultra_performance") == null && Shell.NotchLower("custom") == null;
                foreach (string code in Locale.Codes) ok &= new Locale(code).T("fgBaseLow").Contains("30") && new Locale(code).T("fgBaseLower").Length > 0;
                if (!ok) throw new InvalidOperationException("fgBaseAdvice: under 30 with frame generation still on, one notch lower");
                Console.WriteLine("fgBaseAdvice: a base under 30 with frame generation advised, the upscaler one notch lower on a click");
                break;
            }
            case "cycleKeyKept": {
                string toml = "[overlay]\nkey = \"Insert\"\ncycle_key = \"F7\"\ncorner = \"top-left\"\n\n[mouse]\nenabled = false\n";
                string kept = "cycle_key = \"F7\"";
                bool ok = OverlayKey.MergeField(toml,"key","\"F12\"").Contains(kept) && OverlayKey.MergeField(toml,"key","\"F12\"").Contains("key = \"F12\"")
                    && GameMenu.WithSectionField(toml,"overlay","corner","\"top-right\"").Contains(kept)
                    && GameMenu.WithSectionField(toml,"mouse","enabled","true").Contains(kept)
                    && GameMenu.WithKeys(toml,GameMenu.DefaultKeys()).Contains(kept)
                    && GameMenu.WithLayout(toml,1).Contains(kept);
                ok &= Shell.KeyFits("cycle_key",OverlayKey.F9,OverlayKey.Insert,false) && !Shell.KeyFits("key",OverlayKey.F9,OverlayKey.F9,false)
                    && !Shell.KeyFits("cycle_key",OverlayKey.Insert,OverlayKey.Insert,false) && !Shell.KeyFits("key",0x7B,0x7B,false)
                    && Shell.KeyFits("key",0x7B,OverlayKey.F9,false) && !Shell.KeyFits("cycle_key",0x7B,OverlayKey.Insert,true)
                    && !Shell.KeyFits("cycle_key",0x79,OverlayKey.Insert,false) && OverlayKey.CycleName(OverlayKey.F9) == "F9";
                foreach (string code in Locale.Codes) ok &= GameMenu.Tr(code,"panel.cycle_key").Length > 0 && GameMenu.Tr(code,"panel.help.cycle_key").Length > 0;
                if (!ok) throw new InvalidOperationException("cycleKeyKept: the panel's cycle key kept by every write of overlay.toml");
                Console.WriteLine("cycleKeyKept: [overlay] cycle_key kept by the panel key's, a field's, the keys' and the layout's writes");
                break;
            }
            case "cardDiagnostics":
                CardDiagnosticsChecks();
                break;
            case "windowsEvents":
                FirstBurstChecks();
                WindowsEventsChecks(root);
                break;
            case "pageNet":
                OutdatedNotice(root,"pageNetInside");
                break;
            case "pageNetInside":
                Shell.PageNetChecks(root,home);
                break;
            case "formerMove":
                FormerFoldersChecks(root);
                KelvaroqImportChecks(root);
                break;
            case "kelvaroqImport":
                Coroq.KelvaroqImportChecks.Run(root);
                break;
            case "optionA":
                OptionAChecks.Run(root);
                break;
            case "optionACliChild":
                OptionAChecks.CliChild();
                break;
            case "streamFloor":
                StreamFloorChecks(root,home,p);
                break;
            case "brandMarks":
                BrandMarksChecks();
                break;
            case "brandLockup": Shell.BrandLockupChecks(); break;
            case "brandLockupProof": Shell.BrandLockupProofChecks(home); break;
            case "benchNote":
                BenchNoteChecks(root,home);
                break;
            case "benchShots":
                BenchCapturesChecks.Run(root,home);
                break;
            case "segmentEdge":
                Shell.SegmentEdgeChecks(home);
                break;
            case "settingsLayout":
                Shell.SettingsLayoutChecks(home);
                break;
            case "settingsUx":
                Shell.SettingsUxChecks(home);
                break;
            case "helpPage":
                Shell.HelpPageChecks(root);
                break;
            case "scaleUltra":
                Shell.UltraQualityChecks(root,home);
                break;
            case "upscalerPage":
                Shell.UpscalerPageChecks(root,home);
                break;
            case "textureBudget":
                Shell.TextureBudgetChecks(home);
                break;
            case "textureBudgetLabel46":
                Shell.TextureBudgetLabelChecks(home);
                break;
            case "aniso":
                Shell.AnisotropyChecks(root,home);
                break;
            case "textureSharpness":
                Shell.TextureSharpnessChecks(root,home);
                break;
            case "dlssSharpener":
                Shell.DlssSharpenerChecks(root,home);
                break;
            case "aliasShareWarn":
                Shell.AliasShareWarnChecks(home);
                break;
            case "fgExperimental": {
                bool ok = !FrameGen.Experimental("off") && !FrameGen.Experimental("2x") && FrameGen.Experimental("3x") && FrameGen.Experimental("4x")
                    && FrameGen.Experimental("6x") && FrameGen.Experimental("dynamic") && !FrameGen.Experimental(null);
                foreach (string code in Locale.Codes) { var l = new Locale(code,code); ok &= l.Strings.ContainsKey("fgExperimental") && l.Strings["fgExperimental"].Length > 0; }
                if (!ok) throw new InvalidOperationException("fgExperimental: x3 and more said experimental, x2 never, the word in every language");
                Console.WriteLine("fgExperimental: x3, x4, x6 and dynamic said experimental, x2 and off never; the word in every language");
                break;
            }
            case "privacyAbout":
                PrivacyWordsChecks();
                break;
            case "privacyReports":
                PrivacyReportsChecks(root);
                break;
            case "longLine":
                LongLineChecks.Run();
                break;
            case "benchGpuBusy":
                BenchChecks.GpuBusy(Path.Combine(root,"bench-gpu-busy"));
                break;
            case "engineHeap":
                EngineHeap(root,p);
                break;
            case "modsFirstGuide": Shell.ModsGuideChecks(home); break;
            case "benchRoutes":
                WithDefaultFeature("COROQ_BENCH_ROUTES",() => Shell.BenchRoutesChecks(home));
                PlayPackage(root,"benchRouteAskedInside");
                break;
            case "benchRouteAskedInside":
                WithDefaultFeature("COROQ_BENCH_ROUTES",() => Shell.BenchRouteAskedChecks(home));
                break;
            case "benchWindowZone": WithDefaultFeature("COROQ_BENCH_ZONE_PICKER",() => Shell.BenchWindowZoneChecks(home)); break;
            case "guides":
                GuidesChecks.Run(home);
                break;
            case "guidesLocal46":
                GuidesLocal46Checks.Run();
                break;
            case "rayRegeneration":
                Shell.RayRegenerationChecks(root,home);
                break;
            case "rayReconstruction":
                Shell.RayReconstructionChecks(root,home);
                break;
            case "dlssFgRtx2030":
                WithFeatureOff(DlssFgRtx2030.OfferEarlySwitch,() => { DlssFgRtx2030Checks(root); Shell.DlssFgRtx2030RowChecks(root,home); });
                Console.WriteLine("dlssFgRtx2030: F10's row (name, line, keywords) on an RTX 20 or 30 only (the engine's card, else the family), under the generator in Upscaling's frame generation, found by the search;"
                    + " the switch in graphics.json, other keys kept; after a game that took it DLSS ×2 alone, experimental, FSR refused; after one that let it go its line, the switch on,"
                    + " FSR ×2; before any game not offered; the RTX 40's fallback never on these cards; the words in 7 languages");
                break;
            case "taaRequired":
                TaaRequiredChecks();
                break;
            case "presets":
                PresetsChecks(home);
                break;
            case "graphicsPresets":
                GraphicsPresetsChecks.Run(root);
                Shell.GraphicsPresetsWindowChecks(home);
                break;
            case "menuMap":
                MenuMapChecks.Run();
                Shell.MenuMapWindowChecks(home);
                break;
            case "menuApart":
                Shell.MenuApartChecks(home);
                break;
            case "menuFlow":
                Shell.MenuFlowChecks(home);
                break;
            case "settingsPage":
                Shell.SettingsHelpChecks(home);
                Shell.SettingsFindChecks(home);
                break;
            case "settingsRows":
                Shell.SettingsBarChecks(root,home);
                Shell.SettingsHeldChecks(root);
                Shell.SettingsDevicesChecks(root);
                Shell.SettingsLimitChecks(home);
                Shell.SettingsGenerationChecks(home);
                break;
            case "settingsStill":
                Shell.SettingsStillChecks(home);
                Shell.SettingsKeyChecks(home);
                break;
            case "settingsKeys":
                Shell.SettingsKeyChecks(home);
                Shell.SettingsPlaceKeptChecks(home);
                break;
            case "presetProfiles":
                PresetProfilesChecks.Run(root);
                Shell.PresetProfilesWindowChecks(root,home);
                break;
            case "controlPresets":
                ControlPresetsChecks.Run(root);
                break;
            case "settingsContract":
                SettingsContractChecks.Run(root);
                break;
            case "settingsDoc":
                Shell.SettingsDocChecks(home);
                break;
            case "set42Keys":
                Set42Checks.Keys(root);
                break;
            case "set42Lock":
                Set42Checks.Lock(root);
                break;
            case "settingsSync":
                Shell.SettingsSyncChecks(root);
                break;
            case "set42Window":
                Shell.Set42WindowChecks(home);
                break;
            case "set42Sync":
                OutdatedNotice(root,"set42SyncInside");
                break;
            case "set42SyncInside":
                Shell.Set42SyncChecks(root,home);
                break;
            case "warp42Keys":
                Shell.Warp42KeysChecks(root,home);
                break;
            case "worldDensity":
                WorldDensityChecks.Run(root);
                break;
            case "fgRuntime":
                FrameGenRuntimeChecks.Run();
                break;
            case "sharedSync":
                SettingsContractChecks.SharedSync(root);
                goto case "sharedSyncInside";
            case "sharedSyncInside":
                Shell.SharedSyncPackage(Path.Combine(root,"package","native"));
                OutdatedNotice(root,"sharedSyncWindow");
                break;
            case "sharedSyncWindow":
                Shell.SharedSyncWindowChecks(root,home);
                break;
            case "simpleClose":
                Shell.SimpleCloseChecks(home);
                break;
            case "snapLayouts":
                Shell.SnapLayoutsChecks(home);
                break;
            case "roundedOnly":
                Shell.RoundedOnlyChecks(root,home);
                break;
            case "simpleBackground":
                PanelBackgroundChecks.Run(home);
                break;
            case "simpleBand":
                Shell.SimpleBandChecks(home);
                break;
            case "prepOverlay":
                Shell.PrepOverlayChecks(home);
                break;
            case "panelSize":
                GameMenu.PanelSizeChecks();
                break;
            case "p0Reports":
                P0ReportChecks.Run(root);
                break;
            case "gpuMarkers":
                GpuMarkersChecks.Run(root);
                break;
            case "reportFiles":
                ReportFilesChecks(home);
                break;
            case "screenOffer":
                ScreenOfferChecks();
                break;
            case "screenFit":
                ScreenFitChecks();
                break;
            case "windowFit": WindowFitChecks.Run(); break;
            case "textSize": Shell.TextSizeChecks(home); break;
            case "primaryLauncher":
                Shell.PrimaryLauncherChecks(home);
                break;
            case "rebarProbe":
                RebarProbeChecks();
                break;
            case "crashHint":
                CrashHintChecks();
                break;
            case "crashFreeze":
                CrashFreezeChecks();
                break;
            case "deviceRemoved":
                DeviceRemovedChecks();
                break;
            case "prepState":
                PrepStateChecks();
                break;
            case "dualSense":
                DualSenseChecks();
                break;
            case "dualSenseHaptics":
                DualSenseHapticsChecks();
                break;
            case "dlc":
                DlcChecks();
                break;
            case "kbm":
            case "kbmIgnore":
                Shell.KeyboardMouseChecks(home);
                break;
            case "padMenuOpen":
                PadMenuOpenChecks();
                Shell.PadMenuOpenWindowChecks(home);
                break;
            case "prepBeforeGame":
                PrepBeforeGameChecks();
                break;
            case "firstPrep":
                FirstPrepChecks();
                break;
            case "prepPartial":
                PrepPartialChecks();
                break;
            case "prepStateLog":
                Shell.PrepStateLogChecks(home);
                break;
            case "newsChannel":
                OutdatedNotice(root,"newsChannelInside");
                break;
            case "newsChannelInside":
                Shell.NewsChannelChecks(home);
                break;
            case "changelogTolerant":
                ChangelogChecks.Run();
                break;
            case "newsPage":
                Shell.NewsPageChecks(root);
                break;
            case "whatsNewPackaged":
                Shell.WhatsNewPackagedChecks(root);
                break;
            case "changelogOnline":
                ChangelogOnlineChecks.Run(root);
                break;
            case "playTint":
                PlayTintChecks.Run();
                break;
            case "renderLost":
                RenderLost();
                break;
            case "engineGuard":
                EngineGuard();
                break;
            case "overlayKey":
                OverlayKeyFile(home);
                break;
            case "mods":
                ModsFolder(root,home,p);
                ModFilesChecks.Run(root);
                Console.WriteLine("mods: scan, order, preferences, guide, kinds of DLL and script hooks on or off checked");
                break;
            case "ModsEmptyRefreshDiscoversFirstFile":
                Shell.ModsWatchChecks(root);
                break;
            case "modsTab":
                Shell.ModsTabChecks(home);
                break;
            case "trueKeys":
                TrueKeysChecks.Run(root);
                Shell.TrueKeysChecks(home);
                break;
            case "benchHook":
                BenchHook(root,home,p);
                break;
            case "playPreload":
            case "staleBench":
                PlayPackage(root,suite + "Inside");
                break;
            case "playPreloadInside":
                Shell.PlayPreloadChecks(root,home);
                break;
            case "headlessPlay":
                PlayPackage(root,suite + "Inside");
                break;
            case "headlessPlayInside":
                HeadlessPlayChecks.Run(root,home);
                break;
            case "qolCompose":
                QolChecks.Run(root,home);
                break;
            case "qolStore":
                Shell.QolUiChecks(root,home);
                break;
            case "safeModes":
                SafetyChecks.Run(root);
                break;
            case "safetyUi":
                Shell.SafetyUiChecks(root,home);
                break;
            case "keybindEditor":
                KeybindEditorChecks.Run(root);
                Shell.KeybindEditorWindowChecks(home);
                ShaderLeafChecks.Run(root);
                break;
            case "readyChecks":
                PcGameChecks.Table();
                break;
            case "readySource":
                Shell.OneSourceChecks(root,home);
                break;
            case "oldSettings":
                OldSettingsChecks.Run(root);
                break;
            case "firstLanguage":
                Shell.FirstLanguageChecks(root);
                break;
            case "supportSummary":
                Shell.SummaryChecks(root);
                break;
            case "repairFiles":
                FileRepairChecks.Run(root);
                break;
            case "repairShell":
                Shell.RepairShellChecks(root);
                break;
            case "shaderState":
                ShaderStateChecks.Table();
                break;
            case "shaderPace":
                ShaderStateChecks.Pace();
                break;
            case "shaderWords":
                Shell.ShaderWordsChecks(home);
                break;
            case "updateShaders":
                Shell.UpdateShadersChecks(root,home);
                break;
            case "shaderActs":
                PlayPackage(root,suite + "Inside");
                break;
            case "shaderActsInside":
                Shell.ShaderActsChecks(root,home);
                break;
            case "completeWait":
                PlayPackage(root,suite + "Inside");
                break;
            case "completeWaitInside":
                Shell.CompleteWaitChecks(root,home);
                break;
            case "prepareWait":
                PlayPackage(root,suite + "Inside");
                break;
            case "prepareWaitInside":
                Shell.PrepareWaitChecks(root,home);
                break;
            case "staleBenchInside":
                Shell.StaleBenchChecks(root,home);
                break;
            case "dialogFit":
                Shell.DialogFitChecks(home);
                break;
            case "dialogScroll":
                Shell.DialogScrollChecks(home);
                break;
            case "narrowRows":
                Shell.NarrowRowsChecks(home);
                break;
            case "settingsTabs":
                Shell.SettingsTabsChecks(home);
                break;
            case "pageScroll":
                Shell.PageScrollChecks(home);
                break;
            case "pageCorner":
                Shell.PageCornerChecks(home);
                break;
            case "tour":
                Shell.TourChecks(root,home);
                break;
            case "prepLevel":
                Shell.PrepLevelChecks(home);
                break;
            case "benchPrepGate":
                Shell.BenchPrepGateChecks(root,home);
                break;
            case "warmPause":
                PlayPackage(root,"warmPauseInside");
                break;
            case "playRead":
                PlayPackage(root,"playReadInside");
                break;
            case "playReadInside":
                Shell.PlayReadChecks(root,home);
                break;
            case "warmPauseInside":
                Shell.WarmPauseChecks(root,home);
                break;
            case "benchConfigs":
                Shell.BenchConfigsChecks(home);
                break;
            case "updater":
                UpdaterChecks(root);
                break;
            case "nvprofile":
                NvProfileChecks();
                break;
            case "nvCheck":
                NvCheckChecks();
                Shell.NvSwitchChecks(home);
                Shell.NvKeptChecks(root);
                break;
            case "nvRepair":
                NvRepairChecks(root);
                Shell.NvRepairWordsChecks(home);
                break;
            case "nvGlobalCache":
                NvGlobalCacheChecks(root);
                break;
            case "sharedLanguage":
                SharedLanguage(home);
                break;
            case "launchCommand":
                LaunchCommand(root,home,p);
                break;
            case "currentEngine":
                CurrentEngine(root,home,p);
                break;
            case "cliPrepareReads":
                OutdatedNotice(root,"cliPrepareReadsInside");
                break;
            case "cliPrepareReadsInside":
                Shell.CliPrepareReadsChecks(root,home);
                break;
            case "defenderExcl":
                DefenderChecks.Run(root);
                OutdatedNotice(root,"defenderExclInside");
                break;
            case "defenderExclInside":
                Shell.DefenderWindowChecks(root,home);
                break;
            case "mfgUnlocker":
                MfgUnlockerChecks(root);
                MfgReleaseChecks.Run(root);
                Shell.MfgReleaseWindowChecks(root,home);
                break;
            case "xefgMfg":
                XefgMfgChecks.Run(root);
                Shell.XefgMfgRowChecks(root,home);
                break;
            case "routeMost42":
                WithFeatureOff(DlssFgRtx2030.OfferEarlySwitch,() => { Fg42Checks.RouteMost(); Shell.RouteMost42WindowChecks(home); });
                break;
            case "routeOffer43":
                WithDefaultFeature(DlssFgRtx2030.OfferEarlySwitch,() => { Route43Checks.Run(); Shell.RouteOffer43WindowChecks(home); });
                break;
            case "mfgRoute42":
                Fg42Checks.MfgRoute();
                Shell.MfgRoute42WindowChecks(home);
                break;
            case "xessNoMfg42":
                Fg42Checks.XessNoMfg();
                break;
            case "routeGuard42":
                Fg42Checks.RouteGuard(root);
                Shell.RouteGuard42WindowChecks(root,home);
                break;
            case "reflexOffer43":
                ReflexOffer43Checks.Run();
                Shell.ReflexOffer43WindowChecks(home);
                break;
            case "configReasons":
                ConfigReasonsChecks.Run(home);
                break;
            case "fsr4Line43":
                Fsr4Line43Checks.Run();
                Shell.Fsr4Line43WindowChecks(home);
                Fsr4FallbackChecks.Run(root);
                Shell.Fsr4FallbackWindowChecks(root,home);
                break;
            case "recoRule":
                WithFeatureOff(OutputShapes.DefaultLinesVariable,RecoRuleChecks);
                break;
            case "fgAuto":
                FgAutoChecks.Run();
                Shell.FgAutoRowChecks(home);
                break;
            case "fgAuto46":
                Shell.FgAuto46Checks(root);
                break;
            case "cardDiag46":
                Shell.CardDiag46Checks(home);
                break;
            case "markersLoss46":
                Shell.MarkersLoss46Checks(root,home);
                break;
            case "agentSwitches46":
                AgentSwitches46Checks.Run(root);
                break;
            case "diagDred46":
                DiagDred46Checks.Run(root);
                break;
            case "arcRt46":
                Shell.ArcRt46Checks(root);
                break;
            case "noLicensePlay46":
                PlayPackage(root,"noLicensePlay46Inside");
                break;
            case "cliChangelogCli":
                CliChangelogChecks.Child();
                break;
            case "cliConsole":
                CliConsoleChecks.Run(root);
                break;
            case "noLicensePlay46Inside":
                Shell.NoLicensePlay46Checks(root,home);
                break;
            case "noNetwork46":
                Shell.NoNetwork46Checks(root);
                break;
            case "noNetworkIL46":
                NoNetworkIL46Checks.Run();
                break;
            case "updateFeed":
                UpdateFeedChecks.Run(root);
                break;
            case "updateFeedShell":
                Shell.UpdateFeedShellChecks(root);
                break;
            case "updateFeedTool":
                UpdateFeedChecks.Tool(root);
                break;
            case "localOnly46":
                Shell.LocalOnly46Checks(root);
                break;
            case "aboutClean46":
                Shell.AboutClean46Checks();
                OutdatedNotice(root,"aboutClean46Inside");
                break;
            case "brandGuard":
                BrandingGuardChecks.Run();
                break;
            case "aboutClean46Inside":
                Shell.AboutClean46WindowChecks(home);
                break;
            case "dlss86":
                Dlss86Checks.Run();
                break;
            case "pcDefaults":
                PcDefaultsChecks.Run();
                break;
            case "fgLowBase":
                FgLowBaseChecks();
                break;
            case "detect":
                Console.WriteLine(Files.Json.Serialize(Hardware.Detect()));
                break;
            case "benchmark":
                BenchChecks.Run(root);
                break;
            case "benchCamera":
                BenchChecks.Camera(root);
                break;
            case "benchCameraDump":
                BenchChecks.CameraDump(root);
                break;
            case "journalHead":
                JournalHeadChecks();
                break;
            case "updateSignals":
                UpdateStoreChecks.Notices(root);
                break;
            case "legacyNotice":
                UpdateStoreChecks.LegacyNotice(root);
                break;
            case "updateMinimized":
                UpdateStoreChecks.Minimized(root);
                break;
            case "updateResume":
                UpdateResumeChecks.Run(root);
                break;
            case "keptVersion":
            case "versionSwitch":
            case "versionDeclined":
                KeptVersionChecks.Run(root,home,suite);
                break;
            case "updateCopies":
                UpdateStoreChecks.Run(root);
                break;
            case "windowsEntry":
                WindowsEntryChecks.Run(root);
                SetupCopyChecks.Run(Path.Combine(root,"setup-copies"));
                break;
            case "profileRemoval":
                ProfileRemovalChecks.Run(Path.Combine(root,"profile-removal"));
                break;
            case "heldFolder":
                HeldFolderChecks.Run(root);
                break;
            case "heldFolderBrief":
            case "heldFolderThrown":
            case "heldFolderLeft":
                HeldFolderChecks.Inside(suite,root);
                break;
            case "driverCache":
                DriverCacheChecks(root);
                break;
            case "driverCacheLate":
                DriverCacheLateChecks(root);
                break;
            case "commitNow":
                WithDefaultFeature(CommitAdvice.Switch,CommitNowChecks.Run);
                break;
            case "settingsChanged":
                SettingsChangedChecks.Run(Path.Combine(root,"settings-changed"));
                Shell.SettingsChangedWindowChecks(home);
                break;
            case "driverCacheFree":
                OutdatedNotice(root,"driverCacheFreeInside");
                break;
            case "driverCacheFreeInside":
                Shell.DriverCacheFreeChecks(root,home);
                break;
            case "prepFewFailed":
                PrepFewFailed(root);
                break;
            case "cardMatrix":
                CardMatrixChecks.Run();
                break;
            case "rtxSeries":
                RtxSeries();
                break;
            case "cleanQuit":
                CleanQuit(home);
                break;
            case "consoleMarks":
                ConsoleValuesChecks.Run(root);
                break;
            case "fgName":
                FgName();
                break;
            case "pastRuns":
                BenchChecks.PastRuns();
                break;
            case "launchEngine":
                LaunchEngine(root,home);
                break;
            case "restartGame":
                RestartGameChecks();
                break;
            case "skipStart":
                SkipStartChecks();
                break;
            case "saveListTheme":
                Shell.SaveListThemeChecks(home);
                break;
            case "playFaces":
                Shell.PlayFaceChecks(home);
                break;
            case "gameFacts":
                Shell.GameFactChecks(root,home);
                break;
            case "gamePage":
                Shell.GamePageChecks(home);
                break;
            case "libraryPage":
                Shell.LibraryPageChecks(home);
                break;
            case "startPages":
                Shell.StartPagesChecks(home);
                break;
            case "playUpdate":
                PlayPackage(root,"playUpdateInside");
                break;
            case "playUpdateInside":
                Shell.PlayUpdateChecks(root,home);
                Shell.PlayQuestionChecks(root,home);
                break;
            case "playFolder":
                Shell.PlayFolderChecks(root,home);
                break;
            case "playGate":
                Shell.PlayGateChecks(home);
                break;
            case "kitPassing":
                Shell.KitPassingChecks(home);
                break;
            case "kitPace":
                Shell.KitPaceChecks(home);
                break;
            case "earlyCode":
                Shell.EarlyCodeChecks(home);
                break;
            case "settingLists":
                Shell.SettingListChecks(home);
                break;
            case "kitLayers":
                Shell.KitLayerChecks(home);
                break;
            case "kitParts":
                Shell.KitPartChecks(home);
                break;
            case "saveImportFiles": case "saveImportFolder": case "saveDelete": case "saveRefuse": case "saveZeroId": case "saveDates":
                SaveChecks.Run(suite,root,home,p);
                break;
            case "consoleMoments":
                OutdatedNotice(root,"consoleMomentsInside");
                PlayPackage(Path.Combine(root,"prep"),"consolePrepInside");
                break;
            case "consolePrepInside":
                Shell.ConsolePrepChecks(root,home);
                break;
            case "emptiedCache":
                PlayPackage(Path.Combine(root,"prep"),"emptiedCacheInside");
                break;
            case "emptiedCacheInside":
                Shell.EmptiedCacheChecks(root,home);
                break;
            case "renewedShaders":
                PlayPackage(Path.Combine(root,"prep"),"renewedShadersInside");
                break;
            case "renewedShadersInside":
                Shell.RenewedShadersChecks(root,home);
                break;
            case "consoleMomentsInside":
                Shell.ConsoleMomentsChecks(root,home);
                break;
            case "seriesXStrip":
                PlayPackage(root,"seriesXStripInside");
                break;
            case "seriesXStripInside":
                Shell.SeriesXStripChecks(root,home);
                break;
            case "privacyMore":
                LauncherBatchChecks.Privacy();
                break;
            case "crashRules":
                LauncherBatchChecks.Faults();
                CrashLogChecks.All(root);
                break;
            case "crashWithoutMods":
                Shell.CrashWithoutModsChecks(home);
                break;
            case "shortcuts":
                LauncherBatchChecks.Shortcuts(root);
                break;
            case "photos":
                LauncherBatchChecks.Photos(root);
                break;
            case "saveDetails":
                LauncherBatchChecks.Saves(root);
                Shell.CopyDeleteChecks(root,home);
                break;
            case "vramFit":
                LauncherBatchChecks.Vram();
                break;
            case "vramFitUi":
                Shell.VramFitUiChecks(home);
                break;
            case "playClock":
                LauncherBatchChecks.Clock();
                break;
            case "gameSearch":
                LauncherBatchChecks.Search(root);
                break;
            case "foreignSaves":
                LauncherToolsChecks.Foreign(root,home,p);
                break;
            case "portable":
                PortableChecks.Run(root);
                break;
            case "sessionHistory":
                LauncherToolsChecks.Sessions(root);
                break;
            case "components":
                LauncherToolsChecks.Components(root);
                break;
            case "screenshots":
                LauncherToolsChecks.Screenshots(root);
                break;
            case "launcherToolsUi":
                Shell.LauncherToolsWindowChecks(home);
                break;
            case "pcReadiness":
                PcReadinessChecks.Run();
                break;
            case "gameFiles":
                GameFilesChecks.Run(root);
                break;
            case "updateNotice":
                Shell.UpdateNoticeChecks(root);
                break;
            case "programIcons":
                ProgramIconsChecks.Run(root);
                break;
            case "launcherIdentity":
                Shell.LauncherIdentityChecks(root,home);
                break;
            case "duringGame":
                Shell.DuringGameChecks(root);
                break;
            case "openAfterGame":
                Shell.OpenAfterGameChecks(root);
                break;
            case "menuChoiceKept":
                Shell.MenuChoiceKeptChecks(root);
                break;
            case "secondPress":
                Shell.SecondPressChecks(root);
                break;
            case "savesMissed":
                Shell.SavesMissedChecks(root);
                break;
            case "foreignImport":
                Shell.ForeignImportChecks(root);
                break;
            case "settingsRefused":
                Shell.SettingsRefusedChecks(root);
                Shell.ChangedOnceChecks(root);
                break;
            case "languageGames":
                Shell.LanguageGamesChecks(root);
                break;
            case "escapeBack":
                Shell.EscapeBackChecks(home);
                break;
            case "storeClean":
                StoreCleanChecks.Run(root);
                break;
            case "storeScreen":
                OutdatedNotice(root,"storeScreenInside");
                break;
            case "storeScreenInside":
                Shell.StoreScreenChecks(home);
                break;
            case "playerProfiles": case "startPoints":
                ProfileChecks.Run(suite,root,home,p);
                break;
            case "stopWords":
                Shell.StopWordsChecks();
                break;
            case "startObstacle":
                Shell.StartObstacleChecks();
                OutdatedNotice(root,"startObstacleInside");
                break;
            case "startObstacleInside":
                Shell.StartObstacleWindowChecks(home);
                break;
            case "blindWide":
                Shell.BlindWideChecks(home);
                break;
            case "blindChoice":
                Shell.BlindChoiceChecks(root);
                OutdatedNotice(root,"blindChoiceInside");
                break;
            case "blindChoiceInside":
                Shell.BlindChoiceWindowChecks(root,home);
                break;
            case "blindVotes": BenchGroupsChecks.Votes(root); break;
            case "benchPacing": BenchPacingChecks.Run(root); break;
            case "benchState": Shell.BenchStateChecks(root,Path.Combine(root,"home")); break;
            case "benchGroups": BenchGroupsChecks.Groups(root); break;
            case "benchProgress": BenchProgressChecks.Run(root); break;
            case "liveFeed": LiveFeedChecks.Run(root); break;
            case "runDates": RunDateChecks.Run(); break;
            case "regionalFormats": RegionalFormatChecks.Run(root); break;
            case "refusedFolder": Shell.RefusedFolderChecks(root,home); break;
            case "prepRoom": Shell.PrepRoomChecks(root,home); break;
            case "prepFolder": Shell.PrepFolderChecks(root,home); break;
            case "prepRestarts": Shell.PrepRestartsChecks(root,home); break;
            case "startRefused": StartRefusalChecks.Run(root); break;
            case "linkedProfile": LinkedProfileChecks.Run(root); break;
            case "profileDir": ProfileDirChecks.Run(root); break;
            case "oldMicrocode": Shell.MicrocodeChecks(home); break;
            case "stoppedLog": Shell.StoppedLogChecks(root); break;
            case "pageFileDisk": Shell.PageFileDiskChecks(home); break;
            case "compatLayer": CompatLayerChecks.Run(); break;
            case "tempFolder": TempFolderChecks.Run(home); break;
            case "perfViews": Shell.PerfViewChecks(Path.Combine(root,"perfviews")); break;
            case "presetLibrary":
                PresetLibraryChecks.Run(root);
                Shell.PresetLibraryWindowChecks(home);
                break;
            case "settingsBackup": SettingsBackupChecks.Run(root); break;
            case "reliabilityFixture": ReliabilityFixtureChecks.Run(root); break;
            case "saveSnapshots": SaveSnapshotsChecks.Run(root); break;
            case "modInventory": ModInventoryChecks.Run(root); break;
            case "modUpdates": ModUpdateChecks.Run(root); break;
            case "homesteadPolicy": HomesteadPolicyChecks.Run(root); break;
            case "qolThemeSeed": QolThemeSeedChecks.Run(root); break;
            case "profileBundle": ProfileBundleChecks.Run(root); break;
            case "coroqImport": CoroqImportChecks.Run(root); break;
            case "autoSaveBackup": AutoSaveBackupChecks.Run(root); break;
            case "achievementsStore": AchievementsStoreChecks.Run(root); break;
            case "achievementsUi": Shell.AchievementsUiChecks(home); break;
            case "achievementsCatalog": AchievementsCatalogChecks.Run(root); break;
            case "achievementsBridge": AchievementsBridgeChecks.Run(root); break;
            case "achievementsRc": AchievementsRcChecks.Run(root); break;
            case "achievementsView": AchievementsViewChecks.Run(root); break;
            case "qolHealth": QolHealthChecks.Run(root); break;
            case "qolUpdateUi": QolUpdateUiChecks.Run(root); break;
            case "shaderPrepScreen": Shell.ShaderPrepScreenChecks(home); break;
            case "shaderLeaf": ShaderLeafChecks.Run(root); break;
            case "ultrawideUi": Shell.UltrawideUiChecks(home); break;
            case "perfSummary": Shell.PerfSummaryChecks(home); break;
            case "quickPlay":
                QuickPlayChecks.Run(root);
                Shell.QuickPlayWindowChecks(home);
                break;
            case "headlessPresence": Shell.HeadlessPresenceChecks(home); break;
            case "achievementsBeta": AchievementsBetaChecks.Run(root,home); break;
            case "achievementsBetaE2E": AchievementsBetaE2EChecks.Run(root,home); break;
            case "achievementsDetails": Shell.AchievementsDetailsChecks(root,home); break;
            default: throw new ArgumentException(suite);
        }
    }
}
internal sealed partial class Shell {
    static void VerifySuggestion(bool ok,string message) {
        if (!ok) throw new InvalidOperationException(message);
    }
    internal static void ModsGuideChecks(string home) {
        UiContext();
        var shell = new Shell(home,new Preferences { language = "fr" },true);
        var probe = OpenProbe;
        try {
            foreach (string shot in new[]{"mods","mods-empty"}) {
                Demo.Fill(shell.prefs);
                shell.ModShot(shot,false);
                var guides = LogicalAll<Button>(shell.ModsTab(shell.current)).Where(b => NameOf(b) == shell.T("modsGuide")).ToList();
                VerifySuggestion(guides.Count == 1 && guides[0].ToolTip as string == "mods.md",shot + ": one guide link, the package's file");
                string opened = null;
                OpenProbe = target => {
                    if (target.StartsWith("https://",StringComparison.Ordinal)) throw new System.ComponentModel.Win32Exception(1155);
                    opened = target;
                };
                guides[0].RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                VerifySuggestion(opened == @"docs\mods.md",shot + ": the guide opens from the package");
            }
        } finally { shell.Close(); OpenProbe = probe; }
    }

    internal static void BenchWindowZoneChecks(string home) {
        UiContext();
        var shell = new Shell(home,new Preferences { language = "en" },true);
        shell.hardware = Hardware.Sample();
        var route = DemoRoute;
        var game = shell.prefs.library[0];
        shell.Draw(); shell.AskBenchmark(game,6);
        var picker = LogicalAll<ComboBox>(shell.overlay).Single(c => NameOf(c) == shell.T("benchCfgZones"));
        VerifySuggestion(picker.SelectedIndex == 6 && picker.Items.Count == route.Zones.Length + 1,"zone selector");
        picker.SelectedIndex = 0;
        var full = Benchmark.WindowPlan(true,2,route,0);
        picker.SelectedIndex = 6;
        var single = Benchmark.WindowPlan(true,2,route,6);
        VerifySuggestion(single.Select(p => p.Round).SequenceEqual(new[] { 0,1,2 }) && single.All(p => p.Zone == 6) && single[0].Warmup,"Z6 warm-up and rounds");
        VerifySuggestion(Benchmark.Estimate(single,new Benchmark.Timing(),route) < Benchmark.Estimate(full,new Benchmark.Timing(),route),"target duration");
        var records = new List<BenchRecord>();
        foreach (int zone in new[] { 6,0 }) {
            string folder = Directory.CreateDirectory(Path.Combine(home,zone == 0 ? "full" : "single")).FullName;
            var plan = Benchmark.WindowPlan(false,1,route,zone);
            Benchmark.SavePlan(folder,plan,0,0,route);
            shell.WriteBenchSettings(game,folder,false,false,null,plan,null,route,zone);
            var reread = Benchmark.ReadPlan(folder);
            VerifySuggestion(reread.Select(p => p.Zone).SequenceEqual(plan.Select(p => p.Zone)),"saved passes");
            var result = BenchChecks.MeasurePlan(folder,plan,route);
            VerifySuggestion(result.Status == "complete" && result.Zones[5] != null && result.Zones.Count(z => z != null) == (zone == 0 ? 6 : 1),"measured zones");
            Benchmark.Save(folder,result);
            var record = BenchHistory.Read(folder);
            VerifySuggestion(record != null && Benchmark.SelectedZone(record.Settings) == zone,"result zone");
            VerifySuggestion(zone == 0 ? record.Setting("zones") == null : record.Setting("zones") == "6","comparison zones");
            records.Add(record);
        }
        VerifySuggestion(records[0].Fingerprint != records[1].Fingerprint,"full and targeted results compare separately");
        var csv = BenchHistory.Csv(records).Split('\n');
        VerifySuggestion(csv[0].EndsWith(",selected_zone") && csv[1].EndsWith(",6") && csv[2].EndsWith(","),"CSV zone identity");
        Environment.SetEnvironmentVariable("COROQ_BENCH_ZONE_PICKER","0");
        VerifySuggestion(Benchmark.WindowPlan(true,2,route,6).Select(p => p.Zone).SequenceEqual(full.Select(p => p.Zone)),"disabled selector uses full route");
    }
}
}
