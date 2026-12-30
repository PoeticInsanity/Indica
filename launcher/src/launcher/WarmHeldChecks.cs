// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Windows;

namespace Coroq {
internal sealed partial class Shell {
    sealed class HeldProgress : IProgress<WarmupProgress> {
        readonly List<WarmupProgress> seen = new List<WarmupProgress>();
        public void Report(WarmupProgress value) { lock (seen) seen.Add(value.Copy()); }
        internal string Said() { lock (seen) return String.Join(" ",seen.Select(v => v.Done + (v.MemoryHeld ? "+" : "-"))); }
    }

    static string HeldRun(string root,string name,string[] lines,int code) {
        string script = Path.Combine(root,name + ".ps1");
        File.WriteAllText(script,String.Join("\r\n",lines.Select(l => "[Console]::WriteLine('" + l + "')")) + "\r\nexit " + code + "\r\n");
        var start = new ProcessStartInfo(Path.Combine(Environment.SystemDirectory,@"WindowsPowerShell\v1.0\powershell.exe"),
            "-NoProfile -NonInteractive -ExecutionPolicy Bypass -File \"" + script + "\"") {
            UseShellExecute = false, CreateNoWindow = true, RedirectStandardInput = true, RedirectStandardOutput = true, RedirectStandardError = true
        };
        var progress = new HeldProgress();
        try { Precompile.RunProcess(start,100,0,false,false,progress,() => false,new Precompile.EngineLog(null,"fixture")); }
        catch (Problem) { if (code == 0) throw; }
        return progress.Said();
    }

    internal static void WarmHeldChecks(string root,string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("warmHeld: " + what); };
        need(Precompile.HeldSaid("precompile-held 1") == true && Precompile.HeldSaid(" precompile-held 0 ") == false,"the two lines of the engine");
        foreach (string other in new[]{ null,"","precompile-held","precompile-held 2","precompile-held 1 1","precompile-quiet 1","precompile 1 10 0","x precompile-held 1" })
            need(!Precompile.HeldSaid(other).HasValue,"another line taken for it: " + other);
        need(Precompile.Parse("precompile-held 1") == null,"the line taken for a count");

        string said = HeldRun(root,"held",new[]{ "precompile-held 1","precompile 10 100 0","precompile-held 1","precompile-held 0","precompile 100 100 0" },0);
        need(said == "0+ 10+ 10- 100-","shown, kept by the counts, then taken away: " + said);
        said = HeldRun(root,"broken",new[]{ "precompile 40 100 0","precompile-held 1" },3);
        need(said == "40- 40+ 40-","still shown once the engine has stopped by itself: " + said);
        said = HeldRun(root,"plain",new[]{ "precompile 40 100 0","precompile 100 100 0" },0);
        need(said == "40- 100-","an engine that says nothing: " + said);

        UiContext();
        Motion.Still = true;
        foreach (string lang in Locale.Codes) {
            var shell = new Shell(home,new Preferences { onboarded = true, language = lang },true) { view = new Size(1280,800) };
            string words = shell.T("warmHeld");
            Func<int> shown = () => { shell.Lay(); return ShownTexts(shell).Count(t => t.Text == words); };
            Action<string,int> state = (shot,times) => { shell.Restate(shot); need(shown() == times,lang + ", " + shot + ": the sentence shown " + shown() + " times"); };
            state("game-preparing-then-play",0); state("library-queue",0); state("library-queue-held",1); state("game-preparing-held",1);
            Action<string,Action,int> then = (what,change,times) => { change(); shell.UpdateWarm(); need(shown() == times,lang + ", " + what + ": the sentence shown " + shown() + " times"); };
            then("the memory is free again",() => shell.warmValue.MemoryHeld = false,0);
            then("the memory is short again",() => shell.warmValue.MemoryHeld = true,1);
            then("a pause is asked",() => shell.warmSkip = true,0);
            then("no pause any more",() => shell.warmSkip = false,1);
            then("the engine saves",() => shell.warmValue.Finishing = true,0);
            then("the next preparation",() => shell.warmValue = new WarmupProgress { Done = 1, Total = 100 },0);
        }
        Console.WriteLine("warmHeld: the sentence follows the engine's two lines, goes when the engine stops, and stands once in the pane and under the queue, in " + Locale.Codes.Length + " languages");
    }
}
}
