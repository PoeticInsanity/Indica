// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Windows;
using System.Windows.Controls.Primitives;

namespace Coroq {
internal sealed partial class Shell {
    static void CheckCompleteHandover(Shell shell,GameEntry g,List<GameEntry> starts,Action wait,Action<bool,string> need) {
        string headless = Environment.GetEnvironmentVariable("COROQ_TEST_HEADLESS");
        try {
            Environment.SetEnvironmentVariable("COROQ_TEST_HEADLESS","1");
            need(Product.TestHeadless,"isolated headless profile");
            g.fullLeft = 1;
            need(shell.ResumeBackground(),"background preparation not selected");
            starts.Clear();
            bool queued = false;
            Precompile.RunProbe = (console,total) => {
                shell.Dispatcher.Invoke(new Action(delegate {
                    shell.Launch(g);
                    queued = shell.launchAfterWarm == g && shell.warmSkip;
                }));
                return new WarmupProgress { Done = total, Total = total, Skipped = shell.warmSkip };
            };
            shell.RunWarmup(g,true);
            wait();
            need(queued && shell.launchAfterWarm == null && starts.Count == 0,"Play request not handed back to the launcher");
            need(g.fullLeft == 0 && !g.fullChecked && CompleteDue(g),"Play during saving lost the pending check");
            need(g.prepRetries == null || !g.prepRetries.ContainsKey(Product.Version),"Play consumed an automatic retry");
            need(shell.ResumeBackground() && starts.Count == 1 && shell.warmFull,"background check after Play");
            starts.Clear();
            Precompile.CheckProbe = (console,scope) => 0;
            shell.RunWarmup(g,true);
            wait();
            need(g.fullChecked && !CompleteDue(g) && starts.Count == 0,"final check did not settle Complete");
        } finally { Environment.SetEnvironmentVariable("COROQ_TEST_HEADLESS",headless); }
    }

    sealed class WarmFixtureProgress : IProgress<WarmupProgress> {
        internal string Acknowledged;
        internal bool SawTail, SawSaving, SawSnapshot;
        public void Report(WarmupProgress value) {
            if (value.Done == 104995 && value.Total == 105053) {
                SawSnapshot = true;
                File.WriteAllText(Acknowledged + ".counts","counts");
            }
            if (value.Done == 104996 && value.Total == 105053) SawTail = true;
            if (value.Finishing) {
                SawSaving = true;
                File.WriteAllText(Acknowledged,"saving");
            }
        }
    }

    static void CheckWarmProcess(string root) {
        string script = Path.Combine(root,"progress.ps1");
        File.WriteAllText(script,@"$ErrorActionPreference = 'Stop'
if ($env:WARM_FIXTURE_LIVE -eq '1') {
    [Console]::WriteLine('precompile 1 105053 0')
    $json = '{""schema"":1,""pid"":' + $PID + ',""phase"":""building"",""done"":104995,""total"":105053,""failed"":0}'
    [IO.File]::WriteAllText($env:COROQ_PRECOMPILE_PROGRESS,$json)
    $limit = [DateTime]::UtcNow.AddSeconds(12)
    while (-not [IO.File]::Exists($env:WARM_FIXTURE_ACK + '.counts')) {
        if ([DateTime]::UtcNow -gt $limit) { exit 3 }
        Start-Sleep -Milliseconds 50
    }
}
[Console]::WriteLine('precompile 104996 105053 0')
[IO.File]::WriteAllText($env:COROQ_PRECOMPILE_PROGRESS,'{""schema"":1,""phase"":""saving"",""eta_ms"":0}')
$limit = [DateTime]::UtcNow.AddSeconds(12)
while (-not [IO.File]::Exists($env:WARM_FIXTURE_ACK)) {
    if ([DateTime]::UtcNow -gt $limit) { exit 3 }
    Start-Sleep -Milliseconds 50
}
[Console]::Error.WriteLine('precompile: summary: 105053 jobs, 104996 made, 57 failed (shader container missing from created-shaders.bin: 57; translation failed: 0)')
[Console]::WriteLine('precompile 105053 105053 0')
");
        var progress = new WarmFixtureProgress { Acknowledged = Path.Combine(root,"observed") };
        var start = new ProcessStartInfo(Path.Combine(Environment.SystemDirectory,@"WindowsPowerShell\v1.0\powershell.exe"),
            "-NoProfile -NonInteractive -ExecutionPolicy Bypass -File \"" + script + "\"") {
            UseShellExecute = false, CreateNoWindow = true, RedirectStandardInput = true, RedirectStandardOutput = true, RedirectStandardError = true
        };
        start.EnvironmentVariables["WARM_FIXTURE_ACK"] = progress.Acknowledged;
        start.EnvironmentVariables["WARM_FIXTURE_LIVE"] = WarmSnapshot.Live ? "1" : "0";
        var result = Precompile.RunProcess(start,105053,0,false,false,progress,() => false,new Precompile.EngineLog(null,"fixture"));
        if (WarmSnapshot.Live && !progress.SawSnapshot) throw new InvalidOperationException("warmTail: snapshot not displayed");
        if (!progress.SawTail || !progress.SawSaving || !Precompile.Whole(result) || result.Done != result.Total
            || result.Missing != 57 || result.Counted != 0 || result.Total - result.Missing != 104996)
            throw new InvalidOperationException("warmTail: deferred work or saving signal lost");
    }

    internal static void WarmTailChecks(string root,string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("warmTail: " + what); };
        string previous = Environment.GetEnvironmentVariable(WarmSnapshot.Switch);
        UiContext();
        try {
            Environment.SetEnvironmentVariable(WarmSnapshot.Switch,null);
            need(WarmSnapshot.Enabled,"default");
            var p = new Preferences { onboarded = true, language = "en", prepLevel = "essential", data = Path.Combine(root,"data"), cache = Path.Combine(root,"cache") };
            var shell = new Shell(home,p,false);
            var g = new GameEntry { path = Path.Combine(root,"fixture.exe"), shaders = "ready", prepPartial = true, fullWanted = true };
            p.library.Add(g);
            shell.art[g.path] = Art.None;
            shell.warmGame = shell.bgWarm = g;
            shell.warmFull = true;
            shell.warmStart = shell.Now.AddMinutes(-7);
            shell.warmValue = Precompile.Parse("precompile 104996 105053 0");
            shell.warmClock.Add(420,104996);
            shell.Go("details",g);
            var tail = shell.ShadersOf(g);
            need(tail.Complete && tail.Percent == ShaderState.MostWhileRunning && tail.Total - tail.Done == 57,"active tail reached 100%");
            shell.warmValue.Done = 105052;
            shell.UpdateWarm();
            need(shell.ShadersOf(g).Total - shell.ShadersOf(g).Done == 1,"last pipeline");
            shell.warmHadRead = true; shell.warmBefore = 20000;
            tail = shell.ShadersOf(g);
            need(tail.Percent == ShaderState.MostWhileRunning && tail.Done == 125052 && tail.Total == 125053,"resumed run with reading");
            shell.warmHadRead = false; shell.warmBefore = 0;
            shell.warmValue.Done = 60000;
            shell.warmStart = shell.warmStart.AddMinutes(-3);
            shell.warmClock.Add(600,60000);
            shell.warmStart = shell.warmStart.AddMinutes(-1);
            shell.warmClock.Add(660,60000);
            EnginePidsProbe = () => new int[0];
            shell.PrepGuardTick();
            var still = shell.ShadersOf(g);
            need(still.Still >= ShaderState.StillAfter && !still.Left.Known,"repeated counters kept a stale estimate");
            shell.warmValue.Done = shell.warmValue.Total;
            shell.warmClock.Add((shell.Now - shell.warmStart).TotalSeconds,shell.warmValue.Done);
            shell.UpdateWarm();
            var last = shell.ShadersOf(g);
            need(last.Step == ShaderStep.Finishing && !last.Percent.HasValue && shell.PaneMade(last) == shell.T("shaderPaneSaving"),"waiting for process exit");
            need(last.Offers(ShaderAct.Play),"Play unavailable during finalization");
            need(shell.CliStage() == "complete","the command line names the driver at once: " + shell.CliStage());
            shell.warmStart = shell.warmStart.AddSeconds(-20);
            shell.PrepGuardTick();
            var driver = shell.ShadersOf(g);
            need(driver.Phase == ShaderPhase.Preparing && driver.Still >= ShaderState.StillAfter
                && shell.PaneMade(driver) == shell.T("shaderPaneDriverPlay"),"the wait for the driver is not said: " + shell.PaneMade(driver));
            need(shell.CliStage() == "driver","the command line does not name the driver: " + shell.CliStage());
            shell.warmThenPlay = g;
            need(shell.PaneMade(shell.ShadersOf(g)) == shell.T("shaderPaneDriver"),"Play offered while the game waits for the end");
            shell.warmThenPlay = null;
            shell.warmSkip = true;
            need(shell.CliStage() == "complete" && shell.PaneMade(shell.ShadersOf(g)) == shell.T("shaderPaneSaving"),"the driver named once a stop is asked");
            shell.warmSkip = false;
            shell.warmValue.Finishing = true;
            need(shell.CliStage() == "complete" && shell.PaneMade(shell.ShadersOf(g)) == shell.T("shaderPaneSaving"),"the wait for the driver said once the engine saves");
            shell.warmValue.Finishing = false;
            shell.DoShaders(g,ShaderAct.Play);
            need(shell.launchAfterWarm == g && shell.warmSkip && shell.warmThenPlay == null && shell.ShadersOf(g).Can == ShaderAct.None,"Play failed to request a handover");
            need(shell.PaneMade(shell.ShadersOf(g)) != shell.PaneMade(driver),"the wait for the driver said once Play has ended it");
            var shortRun = Precompile.Parse("precompile 104996 105053 0");
            bool rejected = false;
            try { Precompile.Outcome(0,null,shortRun); } catch (Problem e) { rejected = e.Message == "warmupFailed"; }
            need(rejected,"clean exit with unaccounted work accepted");
            shortRun.Skipped = true;
            need(!Precompile.Whole(Precompile.Outcome(0,null,shortRun)),"pause marked complete");
            CheckWarmProcess(root);
            Console.WriteLine("warmTail: tail, stale ETA, saving, Play, deferred work and premature exit");
        } finally { EnginePidsProbe = null; Environment.SetEnvironmentVariable(WarmSnapshot.Switch,previous); }
    }
}
}
