// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Linq;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal static void MicrocodeChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("oldMicrocode: " + what); };
        need(Hardware.Revision(new byte[]{ 0,0,0,0,0x2B,1,0,0 }) == 0x12B && Hardware.Revision(new byte[]{ 0x1D,1,0,0 }) == 0x11D && Hardware.Revision(null) == 0 && Hardware.Revision(new byte[3]) == 0,
            "the number Windows keeps");
        var pc = Hardware.Sample();
        Func<string,long,bool> old = (cpu,microcode) => { pc.Cpu = cpu; pc.Microcode = microcode; return Requirements.OldMicrocode(pc); };
        foreach (string cpu in new[]{ "13th Gen Intel(R) Core(TM) i9-13900K","Intel(R) Core(TM) i9-14900KS","Intel(R) Core(TM) i9-14900","13th Gen Intel(R) Core(TM) i7-13700F","Intel(R) Core(TM) i7-14700KF",
            "Intel(R) Core(TM) i7-14790F","13th Gen Intel(R) Core(TM) i5-13600KF","Intel(R) Core(TM) i5-14600K" })
            need(old(cpu,0x11D) && old(cpu,0x129) && !old(cpu,0x12B) && !old(cpu,0x12F) && !old(cpu,0),cpu);
        foreach (string cpu in new[]{ "13th Gen Intel(R) Core(TM) i9-13980HX","Intel(R) Core(TM) i9-14900HX","13th Gen Intel(R) Core(TM) i7-13700H","13th Gen Intel(R) Core(TM) i7-13700T","13th Gen Intel(R) Core(TM) i5-13600",
            "13th Gen Intel(R) Core(TM) i5-13400F","12th Gen Intel(R) Core(TM) i9-12900K","AMD Ryzen 9 7950X",null })
            need(!old(cpu,0x11D),"told for " + (cpu ?? "no name"));

        foreach (string code in Locale.Codes) {
            var p = new Preferences { onboarded = true, language = code };
            var shell = new Shell(home,p,true) { hardware = pc };
            Func<string> row = () => Requirements.Checks(pc,shell.locale,DateTime.Today,null,"",n => n.ToString(),null).Single(c => c.Key == "cpu").Advice;
            Func<string,bool> stopped = module => {
                var crash = new Crash { Game = p.library[0], Code = 1, EngineCode = 4, Cause = "crash", Summary = "the game crashed", Duration = TimeSpan.FromMinutes(3), Detail = "a line" };
                if (module != null) crash.Rule = CrashRules.Match(new WindowsEvents.Fault { Module = module, Code = CrashRules.Access });
                shell.overlay.Children.Clear();
                shell.BuildStopped(crash);
                string advice = shell.T("adviceMicrocode",Requirements.MicrocodeName(pc));
                return LogicalAll<TextBlock>(shell.overlay).Any(t => t.Text == advice);
            };
            old("Intel(R) Core(TM) i7-14700K",0x11D);
            need(row() == shell.T("adviceMicrocode","0x11D") && row().Contains("0x12B"),code + ": the processor's row");
            need(stopped(null) && stopped("nvgpucomp64.dll"),code + ": not said after a crash without a cause, or in the driver");
            need(!stopped("RTSSHooks64.dll"),code + ": said although an overlay is named");
            pc.Microcode = 0x12F;
            need(row() == null && !stopped(null),code + ": said with a BIOS up to date");
        }
        Console.WriteLine("oldMicrocode: 24 processors of Intel's list, the row and the message after a crash in " + Locale.Codes.Length + " languages; silent with a BIOS up to date, on laptops and on the others");
    }
}
}
