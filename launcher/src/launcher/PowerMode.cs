// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Runtime.InteropServices;
using System.Threading;

namespace Coroq {
internal static class PowerMode {
    internal const int EnergySaver = 0, BestEfficiency = 1, Balanced = 2, HighPerformance = 3, BestPerformance = 4;
    static readonly string[] Words = { "energy_saver", "best_power_efficiency", "balanced", "high_performance", "best_performance" };
    internal static string Word(int? mode) { return mode.HasValue && mode.Value >= 0 && mode.Value < Words.Length ? Words[mode.Value] : null; }
    internal static bool HoldsBack(int? mode) { return mode == EnergySaver || mode == BestEfficiency; }

    const uint Version1 = 1;
    const int FirstWaitMs = 500, Untold = -1;
    [UnmanagedFunctionPointer(CallingConvention.StdCall)] delegate void Changed(int mode,IntPtr context);
    [DllImport("powrprof.dll")] static extern int PowerRegisterForEffectivePowerModeNotifications(uint version,Changed changed,IntPtr context,out IntPtr registration);
    static readonly ManualResetEvent told = new ManualResetEvent(false);
    static readonly Changed changed = Tell;
    static readonly Lazy<bool> registered = new Lazy<bool>(Register);
    static volatile int current = Untold;
    static void Tell(int mode,IntPtr context) { current = mode; told.Set(); }
    static bool Register() {
        try { IntPtr registration; return PowerRegisterForEffectivePowerModeNotifications(Version1,changed,IntPtr.Zero,out registration) == 0; }
        catch (Exception e) { if (e is EntryPointNotFoundException || e is DllNotFoundException) return false; throw; }
    }
    internal static Func<int?> Probe;
    internal static int? Now() {
        if (Probe != null) return Probe();
        if (!registered.Value || !told.WaitOne(FirstWaitMs)) return null;
        return current;
    }
}
}
