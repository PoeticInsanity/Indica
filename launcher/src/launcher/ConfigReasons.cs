// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text.RegularExpressions;

namespace Coroq {
internal sealed class Said {
    internal readonly string Key;
    internal readonly object[] Args;
    internal Said(string key,params object[] args) { Key = key; Args = args ?? new object[0]; }
    internal string Text(Locale l) { return l.T(Key,Args.Select(a => a is Said ? ((Said)a).Text(l) : a).ToArray()); }
    internal IEnumerable<string> Keys() { return new[]{Key}.Concat(Args.OfType<Said>().SelectMany(a => a.Keys())); }
}

internal sealed class Reason {
    internal readonly List<Said> Parts = new List<Said>();
    internal Reason Add(string key,params object[] args) { Parts.Add(new Said(key,args)); return this; }
    internal Reason Add(Said said) { if (said != null) Parts.Add(said); return this; }
    internal string Text(Locale l) { return l.Sentences(Parts.Select(p => p.Text(l))); }
    internal List<string> Keys { get { return Parts.SelectMany(p => p.Keys()).ToList(); } }
}

internal static class ConfigReasons {
    static readonly Dictionary<string,string> Words = WordTable();
    static Dictionary<string,string> WordTable() {
        var words = new Dictionary<string,string>();
        foreach (string feature in new[]{"dlss_fg","fsr_fg"}) {
            words[feature + ":no_camera_hook"] = "fgWhyNoCameraHook";
            words[feature + ":gave_up_no_fence"] = "fgWhyGaveUpNoFence";
            words[feature + ":gave_up_no_textures"] = "fgWhyGaveUpNoTextures";
            words[feature + ":gave_up_list_not_run"] = "fgWhyGaveUpListNotRun";
            words[feature + ":gave_up_failures"] = "fgWhyGaveUpFailures";
        }
        words["dlss_fg:hags_off"] = "fgNeedsHags";
        words["dlss_fg:ngx_not_ready"] = "fgWhyNgxNotReady";
        words["dlss_fg:ngx_no_capabilities"] = "fgWhyNgxNoCapabilities";
        words["dlss_fg:driver_too_old"] = "fgWhyDriverTooOld";
        words["dlss_fg:ngx_unavailable"] = "fgWhyNgxUnavailable";
        words["dlss_fg:gave_up_ngx_refused"] = "fgWhyGaveUpNgxRefused";
        words["fsr_fg:ffx_missing"] = "fgFsrSoon";
        words["fsr_fg:ffx_no_framegen"] = "fgWhyFfxNoFramegen";
        words["fsr_fg:route_blocks_fsr"] = "fgFsrRoute";
        return words;
    }
    internal static Said Word(string feature,string word) {
        if (word == "not_asked") return new Said("checkedNextGame");
        string key;
        return word != null && Words.TryGetValue(feature + ":" + word,out key) ? new Said(key) : null;
    }
    internal static Said Block(string feature,object block) {
        var d = block as Dictionary<string,object>;
        if (d == null || (d.Get("available") is bool && (bool)d.Get("available"))) return null;
        return Word(feature,d.Get("reason_id") as string);
    }

    internal const string Fsr4LineSwitch = "COROQ_FSR4_LINE";
    internal static bool Fsr4LineOn { get { return Product.Enabled(Fsr4LineSwitch); } }

    internal static Reason Fsr4(Gpu gpu,Dictionary<string,object> caps,string running) {
        if (running != "fsr") return null;
        var block = (caps.Get("upscalers") as Dictionary<string,object>).Get("fsr") as Dictionary<string,object>;
        var offer = EngineOffer.Of(block);
        if (offer.Available != true) return null;
        var four = block.Get("fsr4") as Dictionary<string,object>;
        string word = null, served = null;
        if (four != null) {
            if (four.Get("offered") is bool && (bool)four.Get("offered")) return null;
            word = four.Get("reason_id") as string;
            served = four.Get("served") as string;
            if (word == null) return null;
        }
        string version = (served ?? offer.Version ?? "").Trim();
        if (version.Length == 0) return null;
        bool known = word == "not_offered" || word == "driver" || word == "refused";
        if (!known) {
            var major = Regex.Match(version,@"^(\d{1,3})(\.|$)");
            int at;
            if (!major.Success || !Int32.TryParse(major.Groups[1].Value,NumberStyles.None,CultureInfo.InvariantCulture,out at) || at >= 4) return null;
        }
        if (word == "refused") return new Reason().Add("fsr4Refused",version);
        bool amdCard = gpu != null && gpu.Amd;
        if (!OnRadeon(gpu,caps)) return null;
        int series = amdCard ? gpu.RadeonSeries : 0;
        string driver = amdCard && !String.IsNullOrWhiteSpace(gpu.driver) ? gpu.driver.Trim() : null;
        if (word == "driver" || series == 9000) return driver != null ? new Reason().Add("fsr4Driver",driver,version) : new Reason().Add("fsr4DriverUnread",version);
        if (series == 5000 || (series == 6000 && !Fsr4LineOn)) return new Reason().Add("fsr4Card",version);
        return new Reason().Add("fsr4Here",version);
    }

    static bool OnRadeon(Gpu gpu,Dictionary<string,object> caps) {
        string tier = (caps.Get("card") as Dictionary<string,object>).Get("tier") as string;
        bool engineSays = !String.IsNullOrEmpty(tier) && tier != "unknown" && tier != "not_checked";
        return engineSays ? tier == "amd" : gpu != null && gpu.Amd;
    }
    static Dictionary<string,object> Fsr4Of(Dictionary<string,object> caps) {
        return ((caps.Get("upscalers") as Dictionary<string,object>).Get("fsr") as Dictionary<string,object>).Get("fsr4") as Dictionary<string,object>;
    }
    static bool Fsr4Known(Dictionary<string,object> four) {
        return !String.IsNullOrWhiteSpace(four.Get("served") as string) && four.Get("light") is bool && four.Get("reason_id") as string != "refused";
    }
    internal static bool? Fsr4Runs(Dictionary<string,object> caps,string word) {
        var four = Fsr4Of(caps);
        if (!Fsr4Fallback.Asks(word) || !Fsr4Known(four)) return null;
        return Equals(four.Get(word == Fsr4Fallback.Light ? "light" : "offered"),true);
    }
    internal static string Fsr4Advised(Gpu gpu,Dictionary<string,object> caps) {
        var four = Fsr4Of(caps);
        if (Fsr4Known(four)) return four.Get("advised") as string;
        return gpu != null && gpu.uma != true && (gpu.RadeonSeries == 6000 || gpu.RadeonSeries == 7000) ? Fsr4Fallback.Four : null;
    }
    internal static bool Fsr4Untried(Dictionary<string,object> caps) {
        return Fsr4Runs(caps,Fsr4Fallback.Light) == true && Fsr4Of(caps).Get("advised") == null;
    }
    internal static bool Fsr4LeftToChoose(Gpu gpu,Dictionary<string,object> caps,string running,string asked) {
        if (!Fsr4LineOn || running != "fsr" || Fsr4Fallback.Asks(asked) || asked == "3.1" || !OnRadeon(gpu,caps)) return false;
        var four = Fsr4Of(caps);
        string served = four.Get("served") as string;
        return four.Get("offered") is bool && (bool)four.Get("offered") && !String.IsNullOrWhiteSpace(served) && !ServesFsr4(served);
    }

    internal static bool FsrNoteShown(Gpu gpu) { return gpu != null && gpu.Amd; }
    internal static bool FsrNoteShown(Gpu gpu,string loaded,string asked) {
        if (!FsrNoteShown(gpu)) return false;
        return !Fsr4LineOn || (!ServesFsr4(loaded) && (Fsr4Fallback.Asks(asked) || (asked != "3.1" && gpu.RadeonSeries == 9000)));
    }
    internal static bool ServesFsr4(string version) {
        var major = Regex.Match((version ?? "").Trim(),@"^(\d{1,3})(\.|$)");
        int at;
        return major.Success && Int32.TryParse(major.Groups[1].Value,NumberStyles.None,CultureInfo.InvariantCulture,out at) && at >= 4;
    }

    internal static Reason RouteRefused(DlssFgRtx2030Report route,Gpu gpu,bool fsr2) {
        if (route == null || route.State != "failed" || (route.ReasonId != "streamline_refused" && route.ReasonId != "streamline_gave_up")) return null;
        int code = route.SlResult ?? 0;
        var r = new Reason();
        if (route.ReasonId == "streamline_gave_up") r.Add("dlssFgStopped");
        else r.Add(code == 2 || code == 6 || code == 7 || code == 31 || code == 32 ? "dlssFgDriverRefused" : "dlssFgRefused");
        r.Add("dlssSrKept");
        var cause = SlCause(route.SlResult,gpu);
        if (cause != null) r.Add("fgCause",cause);
        if (fsr2) r.Add("fgFsr2Available");
        return r;
    }
    static Said SlCause(int? code,Gpu gpu) {
        if (!code.HasValue) return null;
        switch (code.Value) {
            case 2: return gpu != null && !String.IsNullOrWhiteSpace(gpu.driver) ? new Said("slDriverVersion",gpu.driver.Trim()) : new Said("slDriver");
            case 3: return new Said("slWindows");
            case 4: return new Said("slHags");
            case 6: case 7: return new Said("slCard");
            case 8: case 34: case 36: return new Said("slModule");
            case 31: case 32: return new Said("slFeature");
            default: return new Said("slCode",code.Value.ToString(CultureInfo.InvariantCulture));
        }
    }
    internal static bool EngineTakesFsr2(Dictionary<string,object> caps) {
        var fsr = ((caps.Get("frame_generation") as Dictionary<string,object>).Get("generators") as Dictionary<string,object>).Get("fsr") as Dictionary<string,object>;
        var x2 = (fsr.Get("multipliers") as Dictionary<string,object>).Get("2x") as Dictionary<string,object>;
        return fsr.Get("available") is bool && (bool)fsr.Get("available") && x2.Get("accepted") is bool && (bool)x2.Get("accepted");
    }
    internal static Reason Hags(FrameGen f,string chosen,string asked) {
        if (f == null || !f.Dlss || !f.DlssNeedsHags) return null;
        var r = new Reason().Add("fgHagsOff");
        if (chosen != null && chosen != "off") Instead(r,f,chosen,asked,"dlss");
        return r.Add("fgHagsWhere");
    }
    internal static Reason Unchecked(FrameGen f,string chosen,string asked) {
        if (f == null || !f.FromEngine || chosen == null || chosen == "off") return null;
        string runs = FrameGen.Asked.Contains(asked) ? asked : f.Generator(chosen,null), id;
        return runs != null && f.ReasonId.TryGetValue(runs,out id) && id == "not_asked" ? new Reason().Add(Word(runs == "dlss" ? "dlss_fg" : "fsr_fg",id)) : null;
    }
    internal static Reason FsrMissing(FrameGen f,string chosen,string asked,bool fsrPackaged) {
        if (f == null || f.Fsr || chosen == null || chosen == "off") return null;
        string id;
        bool missing = !fsrPackaged || (f.FromEngine && f.ReasonId.TryGetValue("fsr",out id) && id == "ffx_missing");
        bool fsrAsked = asked == "fsr" || (!FrameGen.Asked.Contains(asked) && !f.Dlss);
        if (!missing || !fsrAsked) return null;
        var r = new Reason().Add("componentMissing",Components.Fsr);
        Instead(r,f,chosen,asked,"fsr");
        return r;
    }
    internal static Reason XessNext(string chosen,string asked,Dictionary<string,object> caps) {
        if (asked != "xess" || chosen == null || chosen == "off") return null;
        var running = (caps.Get("frame_generation") as Dictionary<string,object>).Get("running") as Dictionary<string,object>;
        string generator = running.Get("generator") as string, multiplier = running.Get("multiplier") as string;
        if (generator == "xess") return null;
        var r = new Reason().Add("xessCheckedNext");
        if (caps == null) return r;
        bool known = FrameGen.Asked.Contains(generator) && FrameGen.Multiplier(multiplier) >= 2;
        bool dynamic = running.Get("dynamic") is bool && (bool)running.Get("dynamic");
        return r.Add("fgActiveGenerator",known ? Generating(generator,dynamic ? "dynamic" : multiplier) : new Said("fgActiveNone"));
    }
    internal static Reason AutoSuspended(Dictionary<string,object> caps,Gpu gpu) {
        var auto = (caps.Get("frame_generation") as Dictionary<string,object>).Get("auto") as Dictionary<string,object>;
        if (auto == null || auto.Get("state") as string != "suspended") return null;
        bool laptop = gpu != null && Laptop.IsMatch(gpu.name ?? "");
        string id = auto.Get("reason_id") as string;
        var r = new Reason();
        if (id == "low_base") {
            double? measured = Number(auto.Get("base_fps"));
            if (measured.HasValue && measured.Value > 0) r.Add(laptop ? "fgAutoBaseLaptop" : "fgAutoBase",(int)Math.Round(measured.Value));
            else r.Add(laptop ? "fgAutoBaseLowLaptop" : "fgAutoBaseLow");
            return r.Add("fgAutoSuspendedBase");
        }
        if (id == "vram_short") return r.Add(laptop ? "fgAutoVramLaptop" : "fgAutoVram").Add("fgAutoSuspendedVram");
        return r.Add("fgAutoSuspended");
    }
    static readonly Regex Laptop = new Regex(@"\b(Laptop|Mobile|Max-Q)\b",RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
    static void Instead(Reason r,FrameGen f,string chosen,string asked,string missing) {
        string runs = f.Locked(chosen,asked) == null ? f.Generator(chosen,asked) : null;
        if (runs != null && runs != missing) r.Add("fgFallbackActive",Generating(runs,chosen));
        else r.Add("fgWithoutGeneration");
    }
    static object Generating(string generator,string choice) {
        string name = GameMenu.Choice(generator,"en");
        return choice == "dynamic" ? (object)new Said("fgGeneratorDynamic",name) : name + " ×" + FrameGen.Multiplier(choice).ToString(CultureInfo.InvariantCulture);
    }
    static double? Number(object value) {
        if (value == null || value is bool || value is string) return null;
        try { return Convert.ToDouble(value,CultureInfo.InvariantCulture); }
        catch (Exception e) { if (e is FormatException || e is InvalidCastException || e is OverflowException) return null; throw; }
    }

    static readonly Dictionary<string,Said> WarpWords = new Dictionary<string,Said> {
        {"no_ngx",new Said("frameWarpNoDlss")},
        {"no_camera",new Said("fgWhyNoCameraHook")},
        {"no_runtime",new Said(NvidiaFiles.SentenceKey(NvidiaFiles.State.Missing),NvidiaFiles.FrameWarp)},
        {"unsigned",new Said(NvidiaFiles.SentenceKey(NvidiaFiles.State.SignatureInvalid),NvidiaFiles.FrameWarp)},
        {"unknown_build",new Said(NvidiaFiles.SentenceKey(NvidiaFiles.State.Modified),NvidiaFiles.FrameWarp)},
        {"refused",new Said("frameWarpRefused")} };
    internal static readonly string[] WarpRepaired = {"no_runtime","unsigned","unknown_build"};
    internal static readonly string[] WarpWordList = {"no_ngx","no_camera","no_runtime","unsigned","unknown_build","refused"};
    internal static readonly string[] WarpSettings = {"frame_warp","frame_warp_reach","frame_warp_edges"};
    internal static bool WarpAtNextStart(Dictionary<string,object> caps) {
        var block = caps.Get("frame_warp") as Dictionary<string,object>;
        return Equals(block.Get("next_start"),true);
    }
    internal static string ColorFilterHeld(Dictionary<string,object> caps) {
        var block = caps.Get("color_filter") as Dictionary<string,object>;
        string word = block == null ? null : block.Get("held") as string;
        return word == "refused" || word == "interface" ? word : null;
    }
    internal static string FlowHeld(Dictionary<string,object> caps) {
        string word = (caps.Get("middle_image") as Dictionary<string,object>).Get("held") as string;
        return word == "screen" || word == "virtual_screen" ? word : null;
    }
    internal static bool ScreenElsewhere(Dictionary<string,object> caps) { return Equals((caps.Get("card") as Dictionary<string,object>).Get("screen_elsewhere"),true); }
    internal static bool? FlowReady(Dictionary<string,object> caps) { return (caps.Get("middle_image") as Dictionary<string,object>).Get("ready") as bool?; }
    internal static Said FrameWarp(Dictionary<string,object> caps,out bool repair) {
        repair = false;
        var block = caps.Get("frame_warp") as Dictionary<string,object>;
        if (block == null || !(block.Get("available") is bool) || (bool)block.Get("available")) return null;
        string word = block.Get("reason_id") as string;
        Said said;
        if (word == null || !WarpWords.TryGetValue(word,out said)) return null;
        repair = WarpRepaired.Contains(word);
        return said;
    }

    internal static Reason Rebar(Hardware h,string key) { return Tuning.LoweredByRebar(h,key) ? new Reason().Add("rebarLowered") : null; }
    internal static Reason Dxr(Gpu gpu,Dictionary<string,object> caps) {
        object checkedHere = ((caps.Get("os") as Dictionary<string,object>).Get("checks") as Dictionary<string,object>).Get("raytracing_1_1");
        bool probe = gpu == null || gpu.Dxr11;
        return checkedHere is bool && !(bool)checkedHere && probe ? new Reason().Add("rtNeedsDxr11").Add("rtStartsWithout") : null;
    }
}

internal static class Components {
    internal const string Fsr = "AMD FidelityFX";
}
}
