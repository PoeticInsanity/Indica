// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;

namespace Coroq {
internal sealed partial class Shell {
    internal static void WarmProgressChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,reason) => {
            if (!ok) throw new InvalidOperationException("warmProgress: " + reason);
        };
        var p = new Preferences { onboarded = true, language = "en" };
        var shell = new Shell(home,p,true);
        Demo.Fill(p);
        var g = p.library[0];
        g.shaders = "needed"; g.pipelines = 10000; g.prepared = 0;
        shell.warmGame = g;
        shell.warmStart = Demo.Clock.AddMinutes(-7);
        shell.warmValue = new WarmupProgress { Done = 1, Total = 10000 };
        shell.warmClock.Add(120,1);
        var silent = shell.ShadersOf(g);
        need(silent.Phase == ShaderPhase.Stalled && silent.Still == 300 && silent.Main == ShaderAct.Retry,"silent interval: " + silent.Phase + ", " + silent.Still);
        need(shell.PaneMade(silent) == shell.T("shaderPaneStill") && shell.PaneTime(silent).Length == 0,"no time left while nothing moves");
        shell.warmHadRead = true;
        shell.ShowWarmProgress(new WarmupProgress { Done = 5000, Total = 10000 });
        var moves = shell.ShadersOf(g);
        need(moves.Phase == ShaderPhase.Preparing && moves.Percent == ShaderPace.SpentAt(0.5) && moves.Pass == 2 && moves.Passes == 2
            && shell.PaneMade(moves) == shell.T("shaderPanePart",shell.Grouped(5000),shell.Grouped(10000)),"counter did not resume");

        int calls = 0, latest = 0;
        var feed = new WarmFeed<int>(n => { calls++; latest = n; });
        using (feed) {
            Task.Run(delegate { for (int i = 1; i <= 100000; i++) feed.Report(i); }).Wait();
            need(calls == 0,"worker touched the UI");
            Pump(() => calls > 0,3000);
            need(calls == 1 && latest == 100000,"burst not coalesced");
            feed.Report(100001);
        }
        feed.Report(100002);
        feed.Dispose();
        need(calls == 2 && latest == 100001,"late update escaped its phase");
        bool drew = false;
        var interrupted = shell.ObserveWarm<int,int>(n => {
            drew = true;
            throw new InvalidOperationException("closed view");
        },report => { report.Report(1); return 17; });
        Pump(() => interrupted.IsCompleted,3000);
        need(drew && interrupted.Status == TaskStatus.RanToCompletion && interrupted.Result == 17,"draw failure stopped the worker");

        const string prefix = @"{""schema"":1,""pid"":11,""phase"":""building"",""total"":100,""failed"":0,""done"":";
        var snapshot = WarmSnapshot.Parse(prefix + "32}");
        need(snapshot.Advance(11,10,100) == 32 && snapshot.Advance(11,40,100) == 40,"stale snapshot");
        need(snapshot.Advance(12,10,100) == 10 && snapshot.Advance(11,10,101) == 10,"foreign snapshot");
        foreach (var tail in new[]{"","-1}","100}","101}","99999999999999999}","null}"})
            need(WarmSnapshot.Parse(prefix + tail).Advance(11,10,100) == 10,"invalid count");
        string file = Path.Combine(home,"progress.json");
        File.WriteAllText(file,prefix + "33}" + new string(' ',20000));
        need(WarmSnapshot.Read(file).Advance(11,10,100) == 10,"oversized snapshot");
        Console.WriteLine("warmProgress: elapsed time, stalled counter, resume, burst and invalid snapshots");
    }
}
}
