// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;

namespace Coroq {
internal static class PrepClock43Checks {
    [DllImport("kernel32.dll",SetLastError = true)]
    static extern bool GetProcessInformation(IntPtr process,int infoClass,ref Precompile.PowerThrottling info,int size);
    [DllImport("kernel32.dll",SetLastError = true)]
    static extern bool GetProcessInformation(IntPtr process,int infoClass,ref int info,int size);
    [DllImport("ntdll.dll")]
    static extern int NtQueryInformationProcess(IntPtr process,int infoClass,ref int info,int size,IntPtr got);

    internal static void Run(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("prepClock43: " + what); };
        const string cores = "COROQ_PREP_COMPLETE_CORES", clock = "COROQ_PREP_FULL_CLOCK", behind = "COROQ_PREP_BEHIND";
        string coresBefore = Environment.GetEnvironmentVariable(cores), clockBefore = Environment.GetEnvironmentVariable(clock),
            behindBefore = Environment.GetEnvironmentVariable(behind);
        Process child = null;
        try {
            Environment.SetEnvironmentVariable(cores,null); Environment.SetEnvironmentVariable(clock,null); Environment.SetEnvironmentVariable(behind,null);
            need(!Precompile.FullClock("gentle") && Precompile.FullClock("quiet") && Precompile.FullClock("fast") && Precompile.FullClock(null),
                "the clock by intensity");
            need(Shell.RunWorkers("gentle",true,false,12) == 6 && Shell.RunWorkers("quiet",true,false,12) == 10 && Shell.RunWorkers("fast",true,false,12) == 0
                && Shell.RunWorkers("gentle",true,false,24) == 12 && Shell.RunWorkers("quiet",true,false,24) == 22 && Shell.RunWorkers(null,true,false,24) == 22
                && Shell.RunWorkers("fast",true,false,24) == 0,"a Complete's workers");
            need(Shell.RunWorkers("quiet",true,true,24) == 0 && Shell.RunWorkers("gentle",true,true,24) == 12,"a Complete waited for");
            foreach (string code in Locale.Codes) {
                var l = new Locale(code);
                string said = l.T("paceSome",22,24);
                need(said.Contains("22") && said.Contains("24") && l.T("paceAll",24).Contains("24"),"the hint in " + code);
            }
            child = Process.Start(new ProcessStartInfo("ping.exe","-n 30 127.0.0.1") { UseShellExecute = false, CreateNoWindow = true });
            uint control, state;
            Precompile.Priority(child,true,true);
            Throttling(child,out control,out state);
            need((control & 1) != 0 && (state & 1) == 0,"a Normal preparation in the background: power throttling control " + control + " state " + state
                + ", its speed's policy not explicitly off");
            need(Class(child) == ProcessPriorityClass.BelowNormal && Memory(child) == 2 && Disk(child) == 1,
                "a Normal preparation in the background: below normal, memory and disk priorities low");
            Precompile.Priority(child,true,false);
            Throttling(child,out control,out state);
            need(control == 0 && Class(child) == ProcessPriorityClass.BelowNormal && Memory(child) == 2,"Discreet: control " + control + ", memory priority low");
            Precompile.Priority(child,false,true);
            Throttling(child,out control,out state);
            need((control & 1) != 0 && (state & 1) == 0 && Class(child) == ProcessPriorityClass.BelowNormal && Memory(child) == 2 && Disk(child) == 1,
                "a player waiting: behind the PC's other programs too");
            Environment.SetEnvironmentVariable(behind,"0");
            Precompile.Priority(child,false,true);
            need(Class(child) == ProcessPriorityClass.Normal && Memory(child) == 5 && Disk(child) == 2,"COROQ_PREP_BEHIND=0: a player waiting at the normal priorities");
            Precompile.Priority(child,true,true);
            need(Class(child) == ProcessPriorityClass.BelowNormal && Memory(child) == 5 && Disk(child) == 2,"COROQ_PREP_BEHIND=0: a Normal preparation in the background");
            Environment.SetEnvironmentVariable(behind,null);
            Environment.SetEnvironmentVariable(clock,"0");
            need(!Precompile.FullClock("quiet") && !Precompile.FullClock("fast") && !Precompile.FullClock(null),"COROQ_PREP_FULL_CLOCK=0: the clock");
            Precompile.Priority(child,true,false);
            Throttling(child,out control,out state);
            need((control & 1) != 0 && Class(child) == ProcessPriorityClass.BelowNormal && Memory(child) == 2,
                "COROQ_PREP_FULL_CLOCK=0: the quiet profile, the throttling left as it was");
            Environment.SetEnvironmentVariable(cores,"0");
            need(Shell.RunWorkers("quiet",true,false,24) == 12 && Shell.RunWorkers("gentle",true,false,24) == 12 && Shell.RunWorkers("fast",true,false,24) == 0
                && Shell.RunWorkers("quiet",false,false,24) == 22,"COROQ_PREP_COMPLETE_CORES=0: a Complete's workers");
        } finally {
            Environment.SetEnvironmentVariable(cores,coresBefore); Environment.SetEnvironmentVariable(clock,clockBefore); Environment.SetEnvironmentVariable(behind,behindBefore);
            if (child != null) {
                try { if (!child.HasExited) child.Kill(); } catch (InvalidOperationException) {} catch (System.ComponentModel.Win32Exception) {}
                child.Dispose();
            }
        }
        Console.WriteLine("prepClock43: Complete at Normal 22 of 24 threads, Maximum all; Normal and Maximum without power throttling, Discreet as before; "
            + "every one behind the PC's other programs (COROQ_PREP_BEHIND=0: not a waited one); COROQ_PREP_COMPLETE_CORES=0 and COROQ_PREP_FULL_CLOCK=0 give the 42's; " + Locale.Codes.Length + " languages");
    }
    static void Throttling(Process child,out uint control,out uint state) {
        var t = new Precompile.PowerThrottling { Version = 1 };
        if (!GetProcessInformation(child.Handle,4,ref t,12))
            throw new InvalidOperationException("prepClock43: no power throttling state (error " + Marshal.GetLastWin32Error() + ")");
        control = t.ControlMask; state = t.StateMask;
    }
    static int Memory(Process child) {
        int priority = 0;
        if (!GetProcessInformation(child.Handle,0,ref priority,4))
            throw new InvalidOperationException("prepClock43: no memory priority (error " + Marshal.GetLastWin32Error() + ")");
        return priority;
    }
    static int Disk(Process child) {
        int priority = -1;
        int status = NtQueryInformationProcess(child.Handle,33,ref priority,4,IntPtr.Zero);
        if (status < 0) throw new InvalidOperationException("prepClock43: no disk priority (status " + status.ToString("x8") + ")");
        return priority;
    }
    static ProcessPriorityClass Class(Process child) { child.Refresh(); return child.PriorityClass; }
}
}
