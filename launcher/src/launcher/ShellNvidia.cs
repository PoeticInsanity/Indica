// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading.Tasks;
using System.Windows;

namespace Coroq {
internal sealed partial class Shell {
    internal static Func<string,NvRun> NvToolProbe;
    static string NvTool { get { string p = Path.Combine(Product.Base,"coroq-nvprofile.exe"); return NvToolProbe != null || File.Exists(p) ? p : null; } }
    bool NvidiaPc { get { var g = hardware == null ? null : hardware.Preferred; return g != null && g.vendor == 0x10de; } }
    internal sealed class NvRun { internal int Code; internal string Output; }
    internal static string NvFingerprint(IEnumerable<GameEntry> games) {
        var names = games.Select(g => NvProfileTable.AppName(g.path)).Where(n => n != null).Select(n => n.ToLowerInvariant()).Distinct().OrderBy(n => n,StringComparer.Ordinal);
        return String.Join(";",names) + "|" + String.Join(";",NvProfile.Recommended.Select(s => s.Text));
    }
    internal static string NvArguments(string command,IEnumerable<GameEntry> games) { return NvArguments(command,games,false,null); }
    internal static string NvArguments(string command,IEnumerable<GameEntry> games,bool take) { return NvArguments(command,games,take,null); }
    internal static string NvArguments(string command,IEnumerable<GameEntry> games,bool take,string global) {
        var line = new StringBuilder(command);
        if (command == "apply")
            foreach (var name in (games ?? new GameEntry[0]).Select(g => NvProfileTable.AppName(g.path)).Where(n => n != null).Distinct(StringComparer.OrdinalIgnoreCase))
                line.Append(" --exe \"").Append(name).Append('"');
        if (command == "apply" && take) line.Append(" --take");
        if (command == "apply" && NvProfile.Rebar) line.Append(" --with rebar --with rebar-size");
        if (command == "apply" && NvProfile.Heap != NvProfileTable.HeapOne) line.Append(" --heap 0x").Append(NvProfile.Heap.ToString("X8",System.Globalization.CultureInfo.InvariantCulture));
        if (global != null && (command == "apply" || command == "global")) line.Append(' ').Append(NvGlobalCache.Option).Append(' ').Append(global);
        if (command != "show") line.Append(" --elevate");
        return line.ToString();
    }
    string NvGlobalRaise { get { return NvGlobalRaiseFor(prefs.nvGlobalCache,NvidiaPc); } }
    internal static string NvGlobalRaiseFor(bool on,bool nvidia) { return on && nvidia ? NvGlobalCache.RaiseOrder : null; }
    static NvRun RunNvTool(string arguments) {
        if (NvToolProbe != null) return NvToolProbe(arguments);
        if (Product.TestHeadless) return new NvRun { Code = -1, Output = "" };
        var start = new ProcessStartInfo(NvTool,arguments) { UseShellExecute = false, CreateNoWindow = true,
            RedirectStandardOutput = true, RedirectStandardError = true, StandardOutputEncoding = Encoding.UTF8, StandardErrorEncoding = Encoding.UTF8,
            WorkingDirectory = Product.Base };
        Product.Isolate(start);
        Process p;
        try { p = Process.Start(start); }
        catch (System.ComponentModel.Win32Exception e) { throw StartRefusal.Of(NvTool,e,"nvToolFailed"); }
        using (p) {
            var error = p.StandardError.ReadToEndAsync();
            var output = p.StandardOutput.ReadToEndAsync();
            if (!p.WaitForExit(180000)) {
                try { p.Kill(); } catch (InvalidOperationException) {} catch (System.ComponentModel.Win32Exception) {}
                throw new Problem("nvToolTimeout");
            }
            p.WaitForExit();
            return new NvRun { Code = p.ExitCode, Output = (output.Result + error.Result).Trim() };
        }
    }
    bool NvWatch { get { return !demo && prefs.nvProfile && NvidiaPc && NvTool != null && Product.Enabled("COROQ_LAUNCHER_NVPROFILE"); } }
    internal static string NvPlan(string verdict,string applied,string fingerprint,bool take) { return NvPlan(verdict,applied,fingerprint,take,false); }
    internal static string NvPlan(string verdict,string applied,string fingerprint,bool take,bool globalLow) {
        bool declined = applied == "declined:" + fingerprint;
        switch (verdict) {
            case "ok": case "unread": return (applied != fingerprint || globalLow) && !declined ? "apply" : "none";
            case "elsewhere": return take ? "take" : "elsewhere";
            default: return declined ? "warn" : "apply";
        }
    }
    volatile NvRead nvRead;
    volatile string nvAction;
    volatile bool nvTake;
    bool nvTakeAsked, nvWarned, nvPutBack;
    string NvBeforeLaunch() {
        NvRebarSettle();
        string fingerprint = NvFingerprint(prefs.library);
        string failure = null, marks = NvKept.Marks(NvTool);
        NvRun shown = NvKept.Read(home,marks);
        bool kept = shown != null;
        if (!kept) { shown = NvTry("show",out failure); NvKept.Keep(home,marks,NvKept.Marks(NvTool),shown); }
        if (shown != null && shown.Code == 2) { NvLog("NVIDIA profile: no NVIDIA driver answered, nothing checked"); nvAction = "unavailable"; return null; }
        NvRead read = shown != null && shown.Code == 0 ? NvRead.Parse(shown.Output) : null;
        string global = read != null ? NvReport.GlobalOf(shown.Output) : null;
        if (read != null) {
            read.At = DateTime.UtcNow; nvRead = read;
            if (global != null) nvGlobal = global;
        }
        string verdict = read == null ? "unread" : read.Verdict(NvProfile.Recommended);
        string raise = NvGlobalRaise;
        bool globalLow = raise != null && NvGlobalCache.Below(global);
        string plan = NvPlan(verdict,prefs.nvProfileApplied,fingerprint,nvTake,globalLow);
        NvLog("NVIDIA profile checked before the game: " + NvVerdictLine(verdict,read,shown,failure) + (kept ? ", as read before, the driver's profiles have not changed" : "") + (globalLow ? ", the driver's shader cache " + global + " under 10 GB" : "")
            + "; " + (plan == "none" ? "nothing to do"
            : plan == "warn" ? "administrator rights were refused before, not asked again" : plan == "elsewhere" ? "left there, the player did not agree to take it back"
            : plan == "take" ? "applied again, the engine taken back with the player's consent" : "applied again"));
        if (plan == "none") { nvAction = "none"; return null; }
        if (plan == "warn") { nvAction = "declined-before"; NvWarn(T("nvCheckWarn",NvRepairPath)); return null; }
        if (plan == "elsewhere") { nvAction = "left-elsewhere"; if (!nvTakeAsked) NvWarn(T("nvElsewhere",read.Holder)); return null; }
        NvRun run = NvTry(NvArguments("apply",prefs.library,plan == "take",raise),out failure);
        if (run == null) { nvAction = "failed"; NvLog("NVIDIA profile apply not run: " + failure); return null; }
        NvLog("NVIDIA profile apply exit " + run.Code + NvExitWords(run.Code));
        var answered = run;
        Dispatcher.BeginInvoke(new Action(delegate { Guard(delegate { if (NvGlobalNoted(answered)) Persist(); }); }));
        var after = NvRead.Parse(run.Output);
        if (after != null && (run.Code == 0 || run.Code == NvProfile.ElsewhereCode)) { after.At = DateTime.UtcNow; nvRead = after; }
        if (run.Code == 0 && plan == "apply" && NvLost(verdict) && prefs.nvProfileApplied == fingerprint && !nvPutBack) { nvPutBack = true; NvSay(T("repairApplied").TrimEnd('.','\u3002'),T("nvMissing")); }
        if (run.Code == 0) { nvAction = plan == "take" ? "taken" : "applied"; nvTake = false; return fingerprint; }
        if (run.Code == 3) {
            nvAction = "declined";
            if (!(verdict == "ok" && prefs.nvProfileApplied == fingerprint && globalLow)) NvWarn(T("nvCheckWarn",NvRepairPath));
            return "declined:" + fingerprint;
        }
        if (run.Code == NvProfile.ElsewhereCode) {
            nvAction = "elsewhere";
            NvWarn(T("nvElsewhere",after != null && after.Holder != null ? after.Holder : "?"));
            return "";
        }
        nvAction = run.Code == 2 ? "unavailable" : "failed";
        return null;
    }
    string NvRepairPath { get { return T("settings") + " › " + T("section_pc") + " › " + T("nvRepairRow"); } }
    static NvRun NvTry(string arguments,out string failure) {
        Exception trouble;
        var run = NvTry(arguments,out trouble);
        failure = NvTrouble(trouble);
        return run;
    }
    static NvRun NvTry(string arguments,out Exception trouble) {
        trouble = null;
        try { return RunNvTool(arguments); }
        catch (Exception e) {
            if (!(e is Problem || e is IOException || e is InvalidOperationException || e is System.ComponentModel.Win32Exception)) throw;
            trouble = e;
            return null;
        }
    }
    static string NvTrouble(Exception e) { return e == null ? null : e.GetType().Name + ": " + e.Message; }
    void NvLog(string line) { if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,line); }
    static bool NvLost(string verdict) { return verdict == "missing" || verdict == "stale" || verdict == "engine"; }
    void NvWarn(string line) {
        if (nvWarned) return;
        nvWarned = true;
        NvSay(line,null);
    }
    void NvSay(string line,string why) {
        Dispatcher.BeginInvoke(new Action(delegate { Guard(delegate { Toast(line,why,"info"); }); }));
    }
    static string NvExitWords(int code) {
        return code == 0 ? "" : code == 2 ? " (no NVIDIA driver)" : code == 3 ? " (administrator rights refused)"
            : code == NvProfile.ElsewhereCode ? " (the engine stays in another profile)" : " (failed)";
    }
    static string NvVerdictLine(string verdict,NvRead read,NvRun shown,string failure) {
        if (read == null) return "not read (" + (shown != null ? "show exit " + shown.Code : failure ?? "no answer") + ")";
        string words = verdict == "ok" ? "in place" : verdict == "missing" ? "no Indica profile in the driver" : verdict == "engine" ? "the engine is not in the profile"
            : verdict == "elsewhere" ? "the engine is in another profile" : "a recommended setting differs";
        return words + " (" + String.Join(", ",NvProfile.Recommended.Select(s => s.Key + " " + read.Value(s) + (read.Value(s) == NvRead.Hexed(s,s.Value) ? "" : " for " + NvRead.Hexed(s,s.Value)))) + ")";
    }
    bool NvGate(GameEntry g,bool playNow,BenchRun run) {
        var read = nvRead;
        if (demo || nvTakeAsked || CliRun != null || !NvWatch || read == null || read.Verdict(NvProfile.Recommended) != "elsewhere") return false;
        AskTake(g,playNow,run,read.Holder);
        return true;
    }
    void AskTake(GameEntry g,bool playNow,BenchRun run,string holder) {
        nvTakeAsked = true;
        Ask(T("nvTakeTitle"),T("nvTakeBody",holder),T("nvTake"),delegate {
            nvTake = true; NvLog("NVIDIA profile: the player agreed to take the engine back from another profile");
            Launch(g,playNow,run);
        },false,delegate {
            NvLog("NVIDIA profile: the player left the engine in another profile");
            Launch(g,playNow,run);
        },T("nvLeave"));
    }

    volatile string nvGlobal;
    bool nvGlobalAsked;
    void NvReadGlobal() {
        if (demo || nvGlobalAsked || !NvidiaPc || NvTool == null || Product.TestHeadless) return;
        nvGlobalAsked = true;
        Task.Run(() => {
            try {
                var run = RunNvTool("show");
                if (run.Code != 0) return;
                nvGlobal = NvReport.GlobalOf(run.Output);
                var read = NvRead.Parse(run.Output);
                if (read != null && nvRead == null) { read.At = DateTime.UtcNow; nvRead = read; }
                Dispatcher.BeginInvoke(new Action(delegate { Guard(delegate { if (!Locked && (page == "settings" || page == "setup")) RenderPage(false); }); }));
            }
            catch (Exception e) { if (!(e is Problem || e is IOException || e is InvalidOperationException || e is System.ComponentModel.Win32Exception)) throw; }
        });
    }
    void NvRecord(NvRun run,string fingerprint) {
        if (run == null) return;
        if (run.Code == 0) prefs.nvProfileApplied = fingerprint;
        else if (run.Code == 3) prefs.nvProfileApplied = "declined:" + fingerprint;
        else if (run.Code == NvProfile.ElsewhereCode) prefs.nvProfileApplied = null;
        var read = NvRead.Parse(run.Output);
        if (read != null && (run.Code == 0 || run.Code == NvProfile.ElsewhereCode)) { read.At = DateTime.UtcNow; nvRead = read; }
        NvGlobalNoted(run);
    }

    internal static string NvGlobalKept(string kept,int code,string output) {
        if (code != 0 && code != NvProfile.ElsewhereCode) return kept;
        string action = NvReport.LineOf(output,NvReport.GlobalActionWord), previous = NvReport.LineOf(output,NvReport.GlobalPreviousWord);
        if (action == "raised" && NvGlobalCache.Valid(previous)) return previous;
        if (action == "restored" || action == "kept") return null;
        return kept;
    }
    bool NvGlobalNoted(NvRun run) {
        if (run == null || (run.Code != 0 && run.Code != NvProfile.ElsewhereCode)) return false;
        string after = NvReport.GlobalOf(run.Output), action = NvReport.LineOf(run.Output,NvReport.GlobalActionWord);
        if (after != null) nvGlobal = after;
        if (action != null) NvLog("Driver shader cache for every program: " + action + (after != null ? ", now " + after : "")
            + (action == "raised" ? ", before " + NvReport.LineOf(run.Output,NvReport.GlobalPreviousWord) : ""));
        string kept = NvGlobalKept(prefs.nvGlobalCachePrevious,run.Code,run.Output);
        if (kept == prefs.nvGlobalCachePrevious) return false;
        prefs.nvGlobalCachePrevious = kept;
        return true;
    }
    string NvGlobalShown(string text) {
        ulong? value;
        if (!NvGlobalCache.TryValue(text,out value)) return T("unknown");
        return !value.HasValue ? T("nvGlobalDefault") : value.Value == NvGlobalCache.Unlimited ? T("nvGlobalUnlimited") : Size((long)value.Value << 20);
    }
    string NvGlobalSwitchPath { get { return T("settings") + " › " + T("section_pc") + " › " + T("nvGlobalCache"); } }
    string nvGlobalStatus;
    void NvGlobalSwitch(bool on) {
        prefs.nvGlobalCache = on; Persist();
        if (demo || NvTool == null) return;
        string previous = prefs.nvGlobalCachePrevious;
        if (!on && previous == null) { NvLog("Driver shader cache switch off: nothing raised by Indica, nothing given back"); return; }
        string order = on ? NvGlobalCache.RaiseOrder : NvGlobalCache.RestoreOrder(previous);
        NvRun run = null;
        bool done = false;
        Work(() => Task.Run(delegate { run = RunNvTool(NvArguments("global",null,false,order)); }),null,delegate {
            done = run != null && run.Code == 0 && NvReport.LineOf(run.Output,NvReport.GlobalActionWord) != "failed";
            if (!done) { prefs.nvGlobalCache = !on; Persist(); }
            if (run == null) return;
            NvLog("Driver shader cache switch " + (on ? "on" : "off") + ": global exit " + run.Code + NvExitWords(run.Code));
            NvGlobalNoted(run);
            Persist();
            nvGlobalStatus = done ? T("nvGlobalNow",NvGlobalShown(nvGlobal)) : run.Code == 3 ? Phrase(T("nvGlobalDeclined")) : run.Code == 2 ? T("nvUnavailable")
                : T("nvGlobalFailed",run.Output);
        },delegate {
            if (run != null) Toast(T("nvGlobalCache"),nvGlobalStatus,done ? "success" : "error");
        });
    }

    string nvStatus;
    void NvHeapSettle() {
        var gpu = hardware == null ? null : hardware.Preferred;
        NvProfile.Heap = NvHeap.Value(prefs.nvHeap,gpu != null && gpu.vendor == 0x10de && gpu.vram > 0 ? gpu.vram : (long?)null);
        NvRebarSettle();
    }
    internal const string RebarSwitch = "COROQ_REBAR";
    internal static bool NvRebarFor(Gpu gpu,string word,string variable) {
        if (gpu == null || gpu.vendor != 0x10de || gpu.upload_heap == false || gpu.Rebar == false) return false;
        if (!String.IsNullOrWhiteSpace(variable)) return !new[]{"0","off","false","no"}.Contains(variable.Trim().ToLowerInvariant());
        return word != "off";
    }
    void NvRebarSettle() {
        if (demo) { NvProfile.Rebar = false; return; }
        string word = null;
        try { if (File.Exists(GraphicsSettings.PathIn(SettingsHome))) word = GraphicsSettings.Load(SettingsHome).SwitchWord("resizable_bar"); }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        NvProfile.Rebar = NvRebarFor(hardware == null ? null : hardware.Preferred,word,Environment.GetEnvironmentVariable(RebarSwitch));
    }
    FrameworkElement nvRepairButton;
    void NvKeep(bool on) {
        prefs.nvProfile = on; Persist();
        NvChange(on ? "apply" : "remove",delegate { prefs.nvProfile = !on; });
    }
    void NvChange(string command,Action undo = null) {
        if (demo || NvTool == null) return;
        NvRebarSettle();
        string fingerprint = NvFingerprint(prefs.library);
        NvRun run = null;
        string said = null, arguments = NvArguments(command,prefs.library,false,command == "apply" ? NvGlobalRaise : null);
        Work(() => Task.Run(delegate { run = RunNvTool(arguments); }),null,delegate {
            bool undone = undo != null && (run == null || (run.Code != 0 && run.Code != NvProfile.ElsewhereCode));
            if (undone) { undo(); Persist(); }
            if (run == null) return;
            if (command == "apply") NvRecord(run,fingerprint);
            else if (run.Code == 0) { prefs.nvProfileApplied = null; nvRead = null; }
            Persist();
            var read = NvRead.Parse(run.Output);
            said = run.Code == 0 ? T(command == "apply" ? "nvApplied" : "nvRemoved") : run.Code == 3 ? T(command == "apply" ? "nvDeclined" : "nvKept") : run.Code == 2 ? T("nvUnavailable")
                : run.Code == NvProfile.ElsewhereCode && command == "apply" ? T("nvElsewhere",read != null && read.Holder != null ? read.Holder : "?") : T("nvFailed",run.Output);
            nvStatus = run.Code == 0 || undone ? null : said;
        },delegate {
            if (run != null) Toast(T(run.Code == 0 ? "done" : "nvGroup"),said,run.Code == 0 ? "success" : "error");
        });
    }
}
}
