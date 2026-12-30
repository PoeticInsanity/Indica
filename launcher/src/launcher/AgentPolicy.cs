// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using System.Runtime.InteropServices;

namespace Coroq {
internal static class AgentPolicy {
    internal const int MostGames = 24, MostMinutes = 90, MostReplays = 2, ConsentSeconds = 120, YieldSeconds = 20;
    internal const double BusyShare = 0.15, DriverBusyCores = 0.5;
    internal const int SecondsPerGame = 240;
    internal const int LeastConsent = 60, MostConsent = 300;
    internal static readonly string[] Families = {"read","settings","prep","bench","game","saves","mods","captures"};

    internal sealed class Settings {
        internal bool Available, Enabled, Shots, AskReads;
        internal int Games = MostGames, Minutes = MostMinutes, Consent = ConsentSeconds;
        internal HashSet<string> Off = new HashSet<string>();
    }
    internal static Func<bool> AvailableProbe;
    internal static bool McpEnabled { get { return Product.Enabled("COROQ_MCP"); } }
    internal const string StaSwitch = "COROQ_AGENT_STA";
    internal static readonly bool ShareEdge = Product.Enabled(StaSwitch);
    internal static string StaSetting { get { return StaSwitch + (ShareEdge ? "=1" : "=0"); } }
    internal static bool Available { get { return McpEnabled && (AvailableProbe == null || AvailableProbe()); } }
    internal const string UnavailableMessage = "AI agents are closed on this PC (COROQ_MCP=0)";
    internal static Settings Of(Preferences p) {
        var s = new Settings { Available = Available };
        if (p == null) return s;
        s.Enabled = s.Available && p.agentOn;
        s.Games = p.agentGames >= 1 && p.agentGames <= MostGames ? p.agentGames : MostGames;
        s.Minutes = p.agentMinutes >= 1 && p.agentMinutes <= MostMinutes ? Math.Max(10,p.agentMinutes) : MostMinutes;
        s.Shots = s.Enabled && p.agentShots;
        s.AskReads = p.agentAskReads;
        s.Consent = p.agentConsent >= LeastConsent && p.agentConsent <= MostConsent ? p.agentConsent : ConsentSeconds;
        s.Off = new HashSet<string>(CleanFamilies(p.agentOff));
        return s;
    }
    internal static bool Allows(Settings s,string family) {
        if (family == null) return true;
        if (family == "captures") return s.Shots;
        return !s.Off.Contains(family);
    }
    internal static List<string> CleanFamilies(List<string> families) {
        return (families ?? new List<string>()).Where(f => f != "captures" && Families.Contains(f)).Distinct().OrderBy(f => Array.IndexOf(Families,f)).ToList();
    }
    internal static void Settle(Preferences p,bool said,string home) {
        if (!said) return;
        bool used = p.agentGames != 0 || p.agentMinutes != 0 || p.agentShots;
        try { used = used || (home != null && (System.IO.File.Exists(System.IO.Path.Combine(home,AgentStore.Folder,AgentStore.AuditFile)) || System.IO.File.Exists(System.IO.Path.Combine(home,AgentStore.Folder,"audit.1.jsonl")))); }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        if (p.agentOn || used) p.agentChosen = true;
        else p.agentOn = true;
    }
    internal static void Choose(Preferences p,bool on) { p.agentOn = on; p.agentChosen = true; }
    internal static string Unanswered(int seconds) { return "the player did not answer within " + seconds + " s: refused"; }
    internal static int Refuse(string answer,int seconds) {
        if (answer == CliConsent.Unseen) return Cli.Fail(Cli.Refused,"session_locked",CliConsent.UnseenMessage);
        return Cli.Fail(Cli.Consent,answer == "timeout" ? "consent_timeout" : "consent_refused",answer == "timeout" ? Unanswered(seconds) : "the player refused");
    }
    internal static int Closed(Preferences p) {
        var s = Of(p);
        if (!s.Available) return Cli.Fail(Cli.Refused,"agent_unavailable",UnavailableMessage);
        if (!s.Enabled) return Cli.Fail(Cli.Refused,"agent_disabled","AI agents are off: the player turns them on in Indica, Settings › AI agents");
        return Cli.Ok;
    }
    internal static Dictionary<string,object> Json(Settings s) {
        var families = new Dictionary<string,object>();
        foreach (string f in Families) families[f] = s.Enabled && Allows(s,f);
        return new Dictionary<string,object> { {"available",s.Available}, {"enabled",s.Enabled}, {"ask_each_job",true}, {"max_games",s.Games}, {"max_minutes",s.Minutes},
            {"see_captures",s.Shots}, {"ask_reads",s.AskReads}, {"consent_seconds",s.Consent}, {"families",families} };
    }

    [StructLayout(LayoutKind.Sequential)]
    struct PowerStatus { public byte ACLineStatus, BatteryFlag, BatteryLifePercent, SystemStatusFlag; public int BatteryLifeTime, BatteryFullLifeTime; }
    [DllImport("kernel32.dll")] static extern bool GetSystemPowerStatus(out PowerStatus status);
    internal sealed class Power {
        internal bool? Battery, OnBattery;
        internal int? Percent;
    }
    internal static Func<Power> PowerProbe;
    internal static Power PowerNow() {
        if (PowerProbe != null) return PowerProbe();
        var p = new Power();
        try {
            PowerStatus s;
            if (!GetSystemPowerStatus(out s)) return p;
            if (s.BatteryFlag != 255) p.Battery = (s.BatteryFlag & 128) == 0;
            if (s.ACLineStatus != 255) p.OnBattery = s.ACLineStatus == 0;
            if (s.BatteryLifePercent <= 100) p.Percent = s.BatteryLifePercent;
        } catch (Exception e) { if (!(e is EntryPointNotFoundException || e is DllNotFoundException)) throw; }
        return p;
    }
    [DllImport("shell32.dll")] static extern int SHQueryUserNotificationState(out int state);
    internal static Func<int?> NotificationProbe;
    internal static int? NotificationState() {
        if (NotificationProbe != null) return NotificationProbe();
        try { int state; return SHQueryUserNotificationState(out state) == 0 ? (int?)state : null; }
        catch (Exception e) { if (e is EntryPointNotFoundException || e is DllNotFoundException) return null; throw; }
    }
    internal static bool FullScreen(int? state) { return state == 2 || state == 3 || state == 4; }
    [DllImport("user32.dll",SetLastError = true)] static extern IntPtr OpenInputDesktop(uint flags,bool inherit,uint access);
    [DllImport("user32.dll")] static extern bool SwitchDesktop(IntPtr desktop);
    [DllImport("user32.dll")] static extern bool CloseDesktop(IntPtr desktop);
    internal static Func<bool> LockedProbe;
    internal static bool SessionLocked() {
        if (LockedProbe != null) return LockedProbe();
        if (Product.TestHeadless) return false;
        try {
            IntPtr desk = OpenInputDesktop(0,false,0x0100);
            if (desk == IntPtr.Zero) return true;
            try { return !SwitchDesktop(desk); } finally { CloseDesktop(desk); }
        } catch (Exception e) { if (e is EntryPointNotFoundException || e is DllNotFoundException) return false; throw; }
    }
    [DllImport("kernel32.dll")] static extern bool GetSystemTimes(out long idle,out long kernel,out long user);
    internal static Func<double?> BusyProbe;
    internal static double? BusyElsewhere(int milliseconds = 1000) {
        if (BusyProbe != null) return BusyProbe();
        try {
            long i0, k0, u0, i1, k1, u1;
            TimeSpan own0, own1;
            using (var self = Process.GetCurrentProcess()) own0 = self.TotalProcessorTime;
            if (!GetSystemTimes(out i0,out k0,out u0)) return null;
            System.Threading.Thread.Sleep(milliseconds);
            if (!GetSystemTimes(out i1,out k1,out u1)) return null;
            using (var self = Process.GetCurrentProcess()) own1 = self.TotalProcessorTime;
            double total = (k1 - k0) + (u1 - u0), idle = i1 - i0, own = (own1 - own0).Ticks;
            if (total <= 0) return null;
            return Math.Max(0,Math.Min(1,(total - idle - own) / total));
        } catch (Exception e) { if (e is EntryPointNotFoundException || e is DllNotFoundException) return null; throw; }
    }

    internal static readonly string[] CleanedPrefixes = {ProductNames.Variables,"BENCHMARK_","COR_","CORECLR_","DOTNET_"};
    internal static readonly string[] CleanedNames = {"__COMPAT_LAYER"};
    internal static bool Cleaned(string name) {
        return name != null && (CleanedPrefixes.Any(p => name.StartsWith(p,StringComparison.OrdinalIgnoreCase)) || CleanedNames.Any(n => String.Equals(n,name,StringComparison.OrdinalIgnoreCase)));
    }
    internal static readonly string[] Heavy = {"COROQ_MEMORY_CENSUS","COROQ_CAPTURE","COROQ_DUMP_","COROQ_GPU_PROFILE","COROQ_TRACY",
        "COROQ_D3D12_DEBUG","COROQ_D3D12_GBV","COROQ_D3D12_DRED","COROQ_GPU_MARKERS","COROQ_AFTERMATH","COROQ_RT_COUNTS","COROQ_PIX","COROQ_SHADER_DUMP","COROQ_VARIANT_PROGRAMS"};
    internal static bool IsHeavy(string name) { return name != null && Heavy.Any(h => name.StartsWith(h,StringComparison.OrdinalIgnoreCase)); }
    internal static string HeavyInherited(IDictionary env) {
        foreach (DictionaryEntry e in env) {
            string name = e.Key as string, value = e.Value as string;
            if (IsHeavy(name) && !String.IsNullOrEmpty(value) && value != "0") return name;
        }
        return null;
    }
    internal static readonly string[] Kept = {"COROQ_PROFILE_DIR","COROQ_TEST_HEADLESS","COROQ_CACHE_DIR","COROQ_DATA_DIR"};
    internal static void CleanStart(System.Diagnostics.ProcessStartInfo start) {
        foreach (string name in start.EnvironmentVariables.Keys.Cast<string>().ToList())
            if (Cleaned(name) && !Kept.Any(k => String.Equals(k,name,StringComparison.OrdinalIgnoreCase))) start.EnvironmentVariables.Remove(name);
    }

    internal static Tuple<int,string,string> Refusal(Settings s,IDictionary env) {
        if (!s.Available) return Tuple.Create(Cli.Refused,"agent_unavailable",UnavailableMessage);
        if (!s.Enabled) return Tuple.Create(Cli.Refused,"agent_disabled","AI agents are off: the player turns them on in Indica, Settings › AI agents");
        string heavy = HeavyInherited(env);
        if (heavy != null) return Tuple.Create(Cli.Refused,"heavy_instrumentation",heavy + " is set: a measure with it measures itself; unset it first");
        var power = PowerNow();
        if (power.OnBattery == true) return Tuple.Create(Cli.Refused,"on_battery","this PC runs on its battery: plug it in first");
        int? state = NotificationState();
        if (LocalBenchmark.Active ? LocalBenchmark.Blocked(state,LocalBenchmark.ClearDesktop) : FullScreen(state))
            return Tuple.Create(Cli.Busy,"player_busy_fullscreen",LocalBenchmark.Active ? "the display is busy or could not be verified" : "a program is in full screen: the player is busy");
        if (SessionLocked()) return Tuple.Create(Cli.Refused,"session_locked","the Windows session is locked: no one can answer");
        var busy = BusyElsewhere();
        if (busy.HasValue && busy.Value > BusyShare)
            return Tuple.Create(Cli.Busy,"pc_busy","the processor is " + Math.Round(busy.Value * 100) + " % busy elsewhere (more than " + (int)(BusyShare * 100) + " %): the figures would be the other work's");
        return null;
    }

    internal sealed class Ask {
        internal string Kind = "bench", Game, Summary, Profile, DetailKey;
        internal object[] DetailArgs = new object[0];
        internal int Seconds = ConsentSeconds;
        internal List<string> Changes = new List<string>(), Notes = new List<string>(), Needs = new List<string>();
        internal int Games, Minutes;
        internal int Allowed;
        internal bool WindowCloses;
        internal string Language = "en";
    }
    internal static Func<Ask,string> ConsentProbe;
    internal static string Consent(Ask ask) {
        if (ConsentProbe != null) return ConsentProbe(ask);
        int seconds = ask.Seconds >= LeastConsent && ask.Seconds <= MostConsent ? ask.Seconds : ConsentSeconds;
        return ask.Kind.EndsWith("-cli",StringComparison.Ordinal) ? CliConsent.Ask(ask,seconds) : AgentBanner.AskConsent(ask,seconds);
    }
    internal static int AllowedGames(int cap,int planned) { return Math.Min(cap,planned + Math.Max(0,Math.Min(MostReplays,cap - planned))); }
    internal static string OverBounds(Settings s,int games,int seconds) {
        if (games > s.Games) return games + " games: more than the " + s.Games + " the player allows";
        if (seconds > s.Minutes * 60) return "about " + (seconds + 59) / 60 + " min: more than the " + s.Minutes + " min the player allows";
        return null;
    }
}
}
