// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed class SwitchKey {
    internal string Key, Env, Card, Group;
    internal string[] Words;
    internal int Page;
    internal bool Advanced;
    internal string Label { get { return "menu.sw." + Key; } }
    internal bool Live { get { return Key.StartsWith("dlss_nr",StringComparison.Ordinal) || Key == SwitchKeys.Lighter || Key == SwitchKeys.MiddleImage || Key == SwitchKeys.MiddleSteps || Key == RawRays.Grain; } }
    internal bool Toggle { get { return Words.Length == 2 && Words.Contains("on") && Words.Contains("off"); } }
}

internal static class SwitchKeys {
    internal const string CardAmd = "amd", CardNvidia = "nvidia", CardRtx = "rtx", CardRtx20And30 = "rtx20and30", CardRtx40And50 = "rtx40and50";
    internal const string Upscaling = "upscaling", Generation = "generation", Performance = "performance", Memory = "memory", Troubleshooting = "troubleshooting";
    internal const string Intro = "skip_intro", Lighter = "dlss_int8", MiddleImage = "middle_image", MiddleSteps = "middle_image_steps";
    internal const string Fsr = "fsr", Lighting = "lighting", DualSense = "dualsense";
    internal const string Display = "display", Game = "game", Engine = "engine", World = "world";
    static readonly string[] OffOn = {"off","on"}, OnOff = {"on","off"}, AutoOnOff = {"auto","on","off"}, AutoOff = {"auto","off"};
    static readonly string[] NrStrengths = {"default","0","10","25","50","75","100","150","200"};

    static SwitchKey Make(string key,string env,string[] words,string card,int page,bool advanced,string group) {
        return new SwitchKey { Key = key, Env = env, Words = words, Card = card, Page = page, Advanced = advanced, Group = group };
    }
    internal static readonly SwitchKey[] All = {
        Make("dlss_nr","COROQ_DLSS_NR",new[]{"off","auto","on"},CardRtx40And50,1,false,Upscaling),
        Make(MiddleImage,"COROQ_MIDDLE_IMAGE",AutoOnOff,null,1,false,Generation),
        Make(MiddleSteps,"COROQ_MIDDLE_IMAGE_LEAST_STEPS",new[]{"24","20","30","35","40"},null,1,false,Generation),
        Make("render_grid","COROQ_RENDER_GRID",OnOff,null,1,true,Upscaling),
        Make("menu_fg_pause","COROQ_MENU_FG_PAUSE",OnOff,null,1,false,Generation),
        Make("rt_hold_frames","COROQ_RT_HOLD_FRAMES",AutoOff,null,2,true,null),
        Make("rt_compact_prebuilt","COROQ_RT_COMPACT_PREBUILT",AutoOnOff,null,2,true,null),
        Make("indirect_guard","COROQ_INDIRECT_GUARD",OffOn,null,3,false,Performance),
        Make("amd_glass_prepass","COROQ_AMD_GLASS_PREPASS",AutoOnOff,CardAmd,3,false,Performance),
        Make("amd_wave32","COROQ_AMD_WAVE32",OnOff,CardAmd,3,true,Troubleshooting),
        Make("window_lights_fix","COROQ_WINDOW_EMISSIVE_BARRIER",OnOff,null,3,true,Troubleshooting),
        Make("zlib_decoder","COROQ_INFLATE",new[]{"libdeflate","zlib-rs"},null,3,true,Troubleshooting),
        Make("zlib_cache_mb","COROQ_INFLATE_CACHE_MB",new[]{"auto","off","256","512","1024"},null,0,true,Memory),
        Make("driver_cache_trim","COROQ_DRIVER_CACHE_TRIM",AutoOff,CardNvidia,0,true,Memory),
        Make("shared_pressure","COROQ_SHARED_PRESSURE",OnOff,null,0,true,Memory),
        Make("world_targets_room","COROQ_WORLD_TARGETS_ROOM",OnOff,null,0,true,Memory),
        Make("copy_heap_mib","COROQ_COPY_HEAP_MIB",new[]{"auto","4","8","16"},null,0,true,Memory),
        Make("barrier_merge","COROQ_BARRIER_MERGE",OnOff,null,3,true,Troubleshooting),
        Make("barrier_skip_reads","COROQ_BARRIER_SKIP_READS",OnOff,null,3,true,Troubleshooting),
        Make("transition_runs","COROQ_TRANSITION_RUNS",OnOff,null,3,true,Troubleshooting),
        Make("coalesce_list_barriers","COROQ_COALESCE_LIST_BARRIERS",OnOff,null,3,true,Troubleshooting),
        Make("queue_layer_barriers","COROQ_QUEUE_LAYER_BARRIERS",OnOff,null,3,true,Troubleshooting),
        Make("coalesce_mixed_barriers","COROQ_COALESCE_MIXED_BARRIERS",OnOff,null,3,true,Troubleshooting),
        Make(Intro,"COROQ_SKIP_INTRO",OnOff,null,3,false,Game),
        Make("weather_fix","COROQ_WEATHER_RELEASE",OnOff,null,3,true,Troubleshooting),
        Make("recording_threads","COROQ_SUBRENDER_WORKERS",new[]{"auto","5","6","7","8"},null,3,true,Engine),
        Make("async_compute_queue","COROQ_ASYNC_COMPUTE",OffOn,null,3,true,Engine),
        Make("file_cache","COROQ_FILE_BUFFERED",OnOff,null,3,true,Troubleshooting),
        Make("frame_latency","COROQ_FRAME_LATENCY",new[]{"off","1","2"},null,0,true,Display),
        Make("stream_pool_12g","COROQ_STREAM_POOL_12G",OnOff,null,0,true,Memory),
        Make("hdr_refresh","COROQ_HDR_REFRESH",OnOff,null,0,true,Display),
        Make("dlss_keep_sr","COROQ_DLSS_KEEP_SR",AutoOnOff,CardNvidia,0,true,Memory),
        Make(RawRays.Key,RawRays.Env,new[]{"title","strip","raw",RawRays.Sharp},CardNvidia,1,true,Upscaling),
        Make(RawRays.Grain,RawRays.GrainEnv,OffOn,CardNvidia,1,true,Upscaling),
        Make("rr_model","COROQ_RR_PRESET",new[]{"auto","d","e","f","default"},CardNvidia,1,true,Upscaling),
        Make("sun_shadow_full","COROQ_SUN_SHADOW_FULL",OffOn,null,2,true,null),
        Make(Lighter,"COROQ_DLSS_INT8",new[]{"off","precision","performance"},CardRtx20And30,1,true,Upscaling),
        Make("fg_motion_repair","COROQ_FG_MOTION_REPAIR",OnOff,null,1,true,Upscaling),
        Make(MfgRelease.Field,MfgRelease.Env,new[]{MfgRelease.Auto}.Concat(MfgRelease.Releases).Concat(new[]{MfgRelease.Own}).ToArray(),CardRtx,1,true,Generation),
        Make("rt_tuning","COROQ_RT_ULTRA",new[]{"off","auto","crisp","max","raw"},null,2,true,null),
        Make("gi_ultra","COROQ_RT_GI_ULTRA",OffOn,null,2,true,null),
        Make("gi_hold","COROQ_GI_HOLD",OffOn,null,2,true,null),
        Make("full_reflections","COROQ_RT_SPECULAR_FULL",OffOn,null,2,true,null),
        Make("rt_experimental","COROQ_RT_EXPERIMENTAL",OffOn,null,2,true,null),
        Make("rt_probes","COROQ_RT_Q3_PROBES",new[]{"32","16","8"},null,2,true,null),
        Make("hair_shadows","COROQ_HAIR_TILE_SHADOWS",OnOff,null,2,true,null),
        Make("camera_turn","COROQ_MOUSE_TURN_UNCLAMPED",new[]{"all","mouse","title"},null,5,true,null),
        Make("audio_cores","COROQ_AUDIO_CORES",new[]{"fast","primary","all"},null,7,true,null),
        Make("audio_realtime","COROQ_AUDIO_MMCSS",OffOn,null,7,true,null),
        Make("dlss_nr_strength","COROQ_DLSS_NR_STRENGTH",new[]{"100","80","60","40","20"},CardRtx40And50,1,true,Upscaling),
        Make("dlss_nr_passes","COROQ_DLSS_NR_PASSES",new[]{"1","2","3"},CardRtx40And50,1,true,Upscaling),
        Make("dlss_nr_intensity","COROQ_DLSS_NR_INTENSITY",NrStrengths,CardRtx40And50,1,true,Upscaling),
        Make("dlss_nr_detail","COROQ_DLSS_NR_STRUCTURE",NrStrengths,CardRtx40And50,1,true,Upscaling),
        Make("dlss_nr_tone","COROQ_DLSS_NR_TONE",NrStrengths,CardRtx40And50,1,true,Upscaling),
        Make("dlss_nr_faces","COROQ_DLSS_NR_SKIN",NrStrengths,CardRtx40And50,1,true,Upscaling),
        Make("tree_distance","COROQ_TREE_DISTANCE",new[]{"100%","150%","200%","300%","400%"},null,0,false,World),
        Make("trees_after_world","COROQ_TREES_AFTER_WORLD",OnOff,null,3,true,Troubleshooting),
        Make("dolby_vision","COROQ_DOLBY_VISION",AutoOnOff,null,0,true,Display),
        Make("dolby_vision_hold","COROQ_DOLBY_VISION_HOLD",OffOn,null,0,true,Display),
        Make("resizable_bar","COROQ_REBAR",OnOff,null,0,true,Memory),
        Make("dlss_nr_scale","COROQ_DLSS_NR_SCALE",new[]{"100","75","50","25"},CardRtx40And50,1,true,Upscaling),
        Make("dlss_nr_preset","COROQ_DLSS_NR_PRESET",new[]{"auto","a","b"},CardRtx40And50,1,true,Upscaling),
        Make("dlss_nr_style","COROQ_DLSS_NR_MODEL",new[]{"1","0","2"},CardRtx40And50,1,true,Upscaling),
        Make("dlss_nr_auto_mask","COROQ_DLSS_NR_AUTOMASK",OnOff,CardRtx40And50,1,true,Upscaling),
        Make("fsr_version","COROQ_FSR_VERSION",new[]{"auto",Fsr4Fallback.Four,Fsr4Fallback.Light,"3.1"},CardAmd,1,false,Fsr),
        Make("fsr_sharpener","COROQ_FSR_SHARPENER",new[]{"rcas","nis"},null,1,true,Fsr),
        Make("rr_raw_shadows","COROQ_RAW_SHADOWS",new[]{"off","sun","both"},CardNvidia,1,true,Upscaling),
        Make("xbox_light","COROQ_XBOX_LED",OnOff,null,5,true,Lighting),
        Make("rumble_glow","COROQ_LED_ACCENT",OnOff,null,5,true,Lighting),
        Make("player_light","COROQ_DS_PLAYER_LED",OnOff,null,5,true,Lighting),
        Make("ps5_feel","COROQ_DS_PS5_FEEL",new[]{"off","auto","on"},null,5,true,DualSense),
        Make("ccd_placement","COROQ_CORES_CCD",new[]{"ccd","split","off"},null,3,true,Engine),
        Make("water_order","COROQ_WATER_DISTURBER_ORDER",OnOff,null,3,true,Troubleshooting),
        Make("fg_motion_blur","COROQ_FG_MOTION_BLUR",OnOff,null,3,true,Troubleshooting),
        Make("save_background","COROQ_SAVE_BACKGROUND",OnOff,null,3,true,Troubleshooting),
        Make("xma_lead_wait","COROQ_XMA_LEAD_WAIT",OnOff,null,3,true,Troubleshooting),
        Make(TrueKeys.Key,"COROQ_TRUEKEYS",new[]{TrueKeys.Key,TrueKeys.Ours},null,5,false,null),
        Make("mouse_raw_reclaim","COROQ_MOUSE_RAW_RECLAIM",OnOff,null,3,true,Troubleshooting),
        Make("vehicle_right_click","COROQ_VEHICLE_RIGHT_CLICK_FREE",OnOff,null,3,true,Troubleshooting),
        Make("storm_rain","COROQ_STORM_RAIN",OnOff,null,3,true,Troubleshooting),
        Make("lod_yield","COROQ_LOD_YIELD",OnOff,null,3,true,Troubleshooting),
        Make("pool_loan","COROQ_POOL_LOAN",OnOff,null,3,true,Troubleshooting),
        Make("cutscene_bars","COROQ_CUTSCENE_BARS",OnOff,null,0,true,Display),
    };
    internal static IEnumerable<string> Keys { get { return All.Select(s => s.Key); } }
    internal static string Forced(SwitchKey s) {
        string v = (Environment.GetEnvironmentVariable(s.Env) ?? "").Trim().ToLowerInvariant();
        if (s.Key == TrueKeys.Key) return TrueKeys.Forced(v);
        if (s.Key == RawRays.Key) v = RawRays.Forced(Environment.GetEnvironmentVariable);
        if (s.Key == RawRays.Grain) v = RawRays.GrainWord(v);
        if (s.Key == MfgRelease.Field) v = MfgRelease.Named(Environment.GetEnvironmentVariable(MfgUnlocker.Env)) ?? v;
        if (!s.Words.Contains(v)) v = v == "1" || v == "true" || v == "yes" ? "on" : v == "0" || v == "false" || v == "no" ? "off" : null;
        return s.Words.Contains(v) ? v : null;
    }
    internal static SwitchKey Find(string key) { return All.FirstOrDefault(s => s.Key == key); }
    internal static Dictionary<string,string> WithEffects(Dictionary<string,string> effects) {
        foreach (var s in All) effects[s.Key] = s.Live ? "live" : "next_start";
        return effects;
    }
}

internal static class RawRays {
    internal const string Key = "rr_reflections", Env = "COROQ_RR_RT_BLEND", Switch = "COROQ_RR_BEER", Sharp = "sharp", Grain = "rr_grain_filter", GrainEnv = "COROQ_RR_BEER_AVERAGE";
    internal static string GrainWord(string said) { return said == "" ? said : said == "1" || said == "on" || said == "true" ? "on" : "off"; }
    static string Said(Func<string,string> variable,string name) { return (variable(name) ?? "").Trim().ToLowerInvariant(); }
    internal static string HeldBy(Func<string,string> variable) {
        string on = Said(variable,Switch), own = Said(variable,Env);
        bool off = on != "1" && on != "on" && on != "true";
        return on != "" && !(off && own != "" && own != Sharp) ? Switch : own != "" ? Env : null;
    }
    internal static string Forced(Func<string,string> variable) {
        string by = HeldBy(variable), on = Said(variable,Switch);
        return by == Switch ? on == "1" || on == "on" || on == "true" ? Sharp : "title" : Said(variable,Env);
    }
}

internal static class Dlss5 {
    internal const string OnRtx40 = "COROQ_DLSS_NR_RTX40";
    internal static bool Offered(Gpu gpu) { return gpu != null && (gpu.RtxSeries == 50 || Unofficial(gpu)); }
    internal static bool Unofficial(Gpu gpu) { return gpu != null && gpu.RtxSeries == 40 && Product.Enabled(OnRtx40); }
    internal static string Folder(string engine,Func<string,string> variable) {
        Func<string,string> given = name => { string v = variable(name); return String.IsNullOrEmpty(v) || v.IndexOfAny(Path.GetInvalidPathChars()) >= 0 ? null : v; };
        string file = NvidiaFiles.NeuralRendering, own = given("COROQ_DLSS_NR_PATH") ?? given("COROQ_DLSS_NR_DIR"), usual = given("COROQ_DLSS_PATH") ?? NvidiaFiles.Folder(engine);
        if (own != null && String.Equals(Path.GetFileName(own),file,StringComparison.OrdinalIgnoreCase)) own = Path.GetDirectoryName(own);
        var folders = new[]{own,Path.Combine(engine,"dlssnr","standard"),Path.Combine(engine,"dlssnr"),usual,Path.Combine(engine,"dlss"),engine};
        return folders.FirstOrDefault(f => !String.IsNullOrEmpty(f) && File.Exists(Path.Combine(f,file))) ?? usual;
    }
    internal static bool Unlocked(Gpu gpu,Dictionary<string,object> caps) {
        var seen = caps.Get("neural_rendering") as Dictionary<string,object>;
        return Unofficial(gpu) && !Equals(seen.Get("unofficial"),false);
    }
}

internal sealed partial class GraphicsSettings {
    internal string SwitchWord(string key) { return (string)Setting(key); }
    internal void SetSwitch(string key,string word) {
        var s = SwitchKeys.Find(key);
        if (s == null) throw new ArgumentException(key);
        SetField(key,word == null || word == s.Words[0] ? null : word);
    }
}

internal sealed partial class Shell {
    bool cardOnly;
    bool SwitchShown(SwitchKey s) { return (s.Key != SwitchKeys.Lighter || LighterDlssThere) && (demo && !cardOnly || CardHas(s)); }
    bool LighterDlssThere { get { return demo && EngineFolderProbe == null || Engine.HasLighterDlss(EngineFolderProbe ?? Engine.Folder); } }
    bool CardHas(SwitchKey s) {
        var gpu = hardware == null ? null : hardware.Preferred;
        switch (s.Card) {
            case SwitchKeys.CardAmd: return AmdCard();
            case SwitchKeys.CardNvidia: return NvidiaCard();
            case SwitchKeys.CardRtx: return NvidiaCard() && gpu != null && gpu.RtxSeries >= 20;
            case SwitchKeys.CardRtx20And30: return NvidiaCard() && gpu != null && DlssFgRtx2030.Card(null,gpu.RtxSeries);
            case SwitchKeys.CardRtx40And50: return NvidiaCard() && Dlss5.Offered(gpu);
            default: return true;
        }
    }
    string SwitchChoice(SwitchKey s,string word) {
        int n;
        string own = GameMenu.Text(locale.Code,s.Label + "." + word);
        if (!String.IsNullOrEmpty(own)) return own;
        string count = GameMenu.Text(locale.Code,s.Label + ".count");
        if (!String.IsNullOrEmpty(count) && Int32.TryParse(word,out n)) return GameMenu.Format(count,word);
        if (word == "on" || word == "off") return M(word);
        if (word == "auto") return M("menu.sw.auto");
        if (word == "default") return M("menu.hint.default");
        if (Int32.TryParse(word,out n)) return GameMenu.Format(M("menu.sw.mb"),word);
        return word;
    }
    internal static string SwitchLock(SwitchKey s,Func<string,string> m) {
        string by = s.Key == MfgRelease.Field ? MfgRelease.HeldBy(Environment.GetEnvironmentVariable) : s.Key == RawRays.Key ? RawRays.HeldBy(Environment.GetEnvironmentVariable) : String.IsNullOrWhiteSpace(Environment.GetEnvironmentVariable(s.Env)) ? null : s.Env;
        return by == null ? null : GameMenu.Format(m("menu.status.forced"),by);
    }
}
}
