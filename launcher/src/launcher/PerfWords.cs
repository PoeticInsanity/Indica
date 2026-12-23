// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;

namespace Coroq {
internal sealed class RunStop {
    internal string Title, Saw, What, Code;
    internal bool Soft, Report;
}

internal sealed partial class Shell {
    static readonly string[] SetupVaries = { "console", "resolution", "gpu", "frame_rate_cap", "reflex" };

    string When(DateTime utc) { return locale.RunDate(utc,Now.ToLocalTime()); }
    string Rate(double? fps) { return fps.HasValue ? fps.Value.ToString("0.0",locale.Culture) : ""; }
    string FpsUnit { get { return T("perfFps","").Trim(); } }
    string MsUnit { get { return T("milliseconds","").Trim(); } }
    string Ms(double ms) { return T("milliseconds",ms.ToString(ms >= 100 ? "0" : "0.0",locale.Culture)); }
    string Whole(double n) { return n.ToString("N0",locale.Culture); }
    string Signed(double percent) { return T("percent",percent.ToString("+0.0;-0.0;0.0",locale.Culture)); }
    string Comma { get { return locale.Code == "zh-CN" ? "\uFF0C" : ", "; } }
    string Period { get { return locale.Code == "zh-CN" ? "\u3002" : ". "; } }
    static string Ended(string said) { return said.TrimEnd(' ','\u00A0',',','\uFF0C'); }
    string Uncap(string s) { return s.Length == 0 ? s : Char.ToLower(s[0],locale.Culture) + s.Substring(1); }
    string UncapNoun(string s) { return locale.Code == "de" ? s : Uncap(s); }
    internal string Follow(string said,string next) { return locale.Follow(said,next); }
    string Length(double seconds) {
        int s = (int)Math.Round(seconds);
        return (s / 60).ToString(CultureInfo.InvariantCulture) + ":" + (s % 60).ToString("00",CultureInfo.InvariantCulture);
    }

    internal static string CardName(string gpu) {
        if (gpu == null) return null;
        string name = gpu;
        foreach (string word in new[]{ "NVIDIA ", "GeForce ", "AMD ", "Radeon ", "Intel ", "Intel(R) ", "(TM)", "(R)", " Graphics", " GPU" }) name = name.Replace(word,"");
        name = name.Trim();
        return name.Length > 0 ? name : gpu;
    }
    internal static string BenchFgWords(string fg,string multiplier,string generator) {
        string amount = fg == "dynamic" ? "dyn" : "×" + (multiplier ?? fg.TrimEnd('x'));
        return (generator == "dlss" || generator == "fsr" || generator == "xess" ? GameMenu.Choice(generator,"en") + " " : "") + amount;
    }
    string UpscalerWords(BenchRecord r) {
        string up = r.Setting("upscaler"), mode = r.Setting("upscaler_mode"), scale = r.Setting("render_scale");
        if (up == null) return null;
        if (up == "off") return "TAA";
        string name = GameMenu.Choice(up,locale.Code);
        if (mode == null) return name;
        return name + " " + (mode == "custom" && scale != null ? T("percent",scale) : ModeName(up,mode));
    }
    string GenerationWords(BenchRecord r,bool alone) {
        string fg = r.Setting("frame_generation"), made = r.Setting("frame_generator");
        if (fg == null) return null;
        if (fg == "off") return alone ? T("off") : null;
        return BenchFgWords(fg,r.Setting("frame_multiplier"),alone || made != r.Setting("upscaler") ? made : null);
    }
    BenchRoute RouteFor(BenchRecord r) { return demo ? DemoRoute : r.Route == null ? Benchmark.Builtin : Benchmark.Route(r.Route) ?? Benchmark.RouteOf(r.Folder); }
    string ZonesWords(BenchRecord r) {
        var route = RouteFor(r);
        var asked = r.Asked ?? Enumerable.Range(1,route.Zones.Length).ToArray();
        return asked.Length == 1 ? ZoneName(route,asked[0]) : T("perfZones",asked.Length);
    }
    static string DriverOf(BenchRecord r) {
        string gpu = r.Setting("gpu");
        return Requirements.DriverVersion(new Gpu { driver = r.Setting("gpu_driver"), vendor = gpu != null && gpu.StartsWith("NVIDIA ",StringComparison.Ordinal) ? 0x10de : 0 });
    }
    static string SizeOf(string resolution) { return resolution == null ? null : resolution.Replace("x"," × "); }

    string SetupWords(BenchRecord r,ICollection<string> varied = null) {
        var parts = new List<string>();
        if (r.Asked != null) parts.Add(ZonesWords(r));
        string up = UpscalerWords(r), fg = GenerationWords(r,false);
        if (up != null && fg != null && fg[0] == '×') parts.Add(up + " " + fg);
        else { if (up != null) parts.Add(up); if (fg != null) parts.Add(fg); }
        if (r.Setting("neural_rendering") == "on") parts.Add("DLSS 5");
        if (r.Setting("ray_tracing") == "off") parts.Add(T("summaryRtOff"));
        foreach (string key in SetupVaries) {
            if (varied == null || !varied.Contains(key) || r.Setting(key) == null) continue;
            if (key == "reflex") { if (LatencyName(r) != null) parts.Add(LatencyName(r) + " " + (OursWaited(r) ? SettingWords(r,key) : Uncap(SettingWords(r,key)))); }
            else if (key != "frame_rate_cap") parts.Add(key == "gpu" ? CardName(r.Setting(key)) : SettingWords(r,key));
            else if (r.Setting(key) != "0") parts.Add(T("perfCapped",r.Setting(key)));
        }
        return String.Join(Comma,parts);
    }
    static HashSet<string> Varied(IEnumerable<BenchRecord> runs) {
        var list = runs.ToList();
        Func<BenchRecord,string,string> said = (r,key) => key == "reflex" && r.Setting(key) != null ? r.Setting("latency") + " " + r.Setting(key) : r.Setting(key);
        return new HashSet<string>(SetupVaries.Where(key => list.Select(r => said(r,key)).Where(v => v != null).Distinct(StringComparer.OrdinalIgnoreCase).Count() > 1));
    }

    string SettingName(string key) { return T("benchSet_" + key); }
    string LatencyName(BenchRecord r) {
        string maker = r.Setting("latency"), gpu = r.Setting("gpu");
        return maker != null ? M(LowLatency.NameKey(maker)) : gpu == null || gpu.StartsWith("NVIDIA ",StringComparison.Ordinal) ? SettingName("reflex") : null;
    }
    static bool OursWaited(BenchRecord r) { return r.Setting("latency") == LowLatency.Own && r.Setting("reflex") != "off"; }
    string SettingWords(BenchRecord r,string key) {
        string value = r.Setting(key);
        switch (key) {
            case "upscaler": return UpscalerWords(r);
            case "frame_generation": return GenerationWords(r,true);
            case "neural_rendering": return value == null && r.Settings != null ? T("off") : value == "on" ? T("on") : value;
            case "zones": return ZonesWords(r);
        }
        if (value == null) return key == "resolution" && r.Settings != null ? M("menu.hint.default") : null;
        switch (key) {
            case "console": return ConsoleName(value);
            case "resolution": return SizeOf(value);
            case "ray_tracing": return value == "dxr" ? T("on") : value == "off" ? T("off") : value == "console" ? T("rtConsole") : M("menu.hint.default");
            case "reflex": return LatencyName(r) == null ? null : OursWaited(r) ? LowLatency.OwnName + (value == "on" ? "" : " " + GameMenu.Choice(value,locale.Code))
                : value == "off" || value == "on" ? T(value) : GameMenu.Choice(value,locale.Code);
            case "pure": case "warmup_pass": return T(value == "True" || value == "true" ? "benchYes" : "benchNo");
            case "engine": return value.Length > 8 ? value.Substring(0,8) : value;
            case "gpu_driver": return DriverOf(r);
            case "save_sha256": return value.Length > 12 ? value.Substring(0,12) : value;
            case "save": return T("benchSaveChoice_" + (value == "own" || value == "imported" ? value : "bundled"));
            case "frame_rate_cap": return value == "0" ? T("perfUnlimited") : value == "30" ? T("benchCapTitle") : T("perfFps",value);
            case "route": { var routes = OfferedRoutes(); int at = routes.FindIndex(x => x.Name == value); var route = at >= 0 ? routes[at] : Benchmark.Route(value); return route == null ? value : RouteLabel(route,Math.Max(0,at)); }
            default: return value;
        }
    }
    List<string> DifferingSettings(BenchRecord a,BenchRecord b) {
        var keys = BenchHistory.AllDifferences(a,b);
        if (!keys.Contains("reflex") && OursWaited(a) != OursWaited(b) && LatencyName(a) != null && LatencyName(b) != null) keys.Add("reflex");
        var shown = keys.Select(k => k == "upscaler_mode" || k == "render_scale" ? "upscaler" : k == "frame_multiplier" || k == "frame_generator" ? "frame_generation" : k).Distinct();
        return shown.Where(k => k != "save_sha256" || !keys.Contains("save")).Where(k => SettingWords(a,k) != SettingWords(b,k)).ToList();
    }

    string Trouble(BenchRecord r,out string tone) {
        tone = "Amber";
        if (r.Outcome == "crash") { tone = "Danger"; return T("benchOutcome_crash"); }
        if (r.Outcome != "complete") return T("benchOutcome_interrupted");
        if (r.PrepIncomplete) return T("perfUnready");
        return r.Quiet == false ? T("perfDisturbed") : null;
    }
    string SaidOf(BenchRecord r) {
        string tone, trouble = Trouble(r,out tone);
        var parts = new List<string> { When(r.At), SetupWords(r) };
        if (r.Complete) parts.Add(T("perfFps",Rate(r.Fps)));
        if (trouble != null) parts.Add(trouble);
        return String.Join(Comma,parts.Where(p => !String.IsNullOrEmpty(p)));
    }
    double NoiseOf(params BenchRecord[] runs) { return runs.All(r => r.Warm) ? BenchHistory.WarmNoise : BenchHistory.ColdNoise; }

    static readonly string[] ReportedStops = { "benchWhat_crashed", "benchWhat_frames", "benchWhat_plugin", "benchWhat_setup", "benchWhat_stalled" };
    RunStop StopOf(Benchmark.Result r) {
        var s = new RunStop();
        Action<string> what = key => { s.What = T(key); s.Report = ReportedStops.Contains(key); };
        string where = r == null || r.FailureZone <= 0 ? T("benchWhereStart") : T(r.FailureWarm ? "benchWhereWarm" : "benchWhereZone",r.FailureZone);
        string kind = r != null ? r.Failure : null;
        if (r == null || kind == null && r.Overall == null) s.Title = T("benchNoResults");
        else if (kind == null) { s.Title = T("benchPartial"); s.Soft = true; }
        else if (kind == "plugin") {
            bool inFlight = r.FailureSeconds.HasValue;
            string stop = Benchmark.StopKind(r.FailureCause,inFlight);
            var words = Benchmark.StopText(r.FailureCause,inFlight);
            s.Saw = words[0] != null ? T(words[0]) : null; what(words[1]); s.Code = r.FailureCause;
            if (stop == "flight" && r.FailureCause == "camera_not_on_route") { s.Title = T("benchFail_stream",where); s.Saw = null; }
            else if (stop == "flight" && r.FreezeMs.HasValue && r.FreezeMs.Value >= 400) {
                s.Title = T("benchFail_freeze",where,(r.FreezeMs.Value / 1000).ToString("0.0",locale.Culture),(r.FreezeAt ?? 0).ToString("0",locale.Culture));
                if (words[1] == "benchAdvice_slow") what("benchAdvice_freeze");
            } else s.Title = stop == "setup" ? T("benchFail_setup") : T("benchFail_stop",where);
        }
        else if (kind == "stalled") {
            string detail = new[]{ "pictures", "flight", "transition", "warmup", "world" }.Contains(r.FailureDetail) ? r.FailureDetail : "flight";
            s.Title = T("benchFail_stalled_" + detail,where); what("benchWhat_stalled");
        }
        else if (kind == "cancelled") { s.Title = T("benchFail_cancelled"); what("benchWhat_cancelled"); s.Soft = true; }
        else if (kind == "waiting") { s.Title = T("benchWaited"); s.Saw = T(Benchmark.WaitWords(r.FailureDetail)); what("benchWaitAfter"); s.Soft = true; }
        else if (kind == "frames") { s.Title = T(r.FailureCause == "generated_unknown" ? "benchFail_generated" : "benchFail_frames"); what("benchWhat_frames"); }
        else if (kind == "timing") { s.Title = T("benchFail_timing",where); what("benchWhat_freeze"); }
        else if (kind == "hook") {
            string cause = new[]{ "not_loaded", "unsupported", "refused", "taken", "plugin", "silent" }.Contains(r.FailureCause) ? r.FailureCause : "silent";
            s.Title = T("benchHookFailed"); s.Saw = T("benchHookCause_" + cause); what("benchHookWhat");
        }
        else if (kind == "save" || kind == "exited" || kind == "crashed") { s.Title = T("benchFail_" + kind,where); what("benchWhat_" + kind); }
        else s.Title = T("benchNoResults");
        return s;
    }
}
}
