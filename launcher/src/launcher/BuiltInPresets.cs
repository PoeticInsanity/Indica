// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;

namespace Coroq {
internal static class BuiltInPresets {
    internal const string Ps5Pro = "ps5pro", Ps5ProName = "PS5 Pro";
    internal const string Switch = "COROQ_PRESET_PS5PRO";
    internal static bool Offered { get { return Product.Enabled(Switch); } }
    internal const string Ps5ProConsole = "series-x";
    internal static readonly string[] Ps5ProKeeps = Presets.ThisScreen["title_settings"];
    internal const string Ps5ProFile = "{\"format\":\"coroq-preset\",\"version\":1,\"name\":\"PS5 Pro\",\"graphics_version\":1,\"settings\":{"
        + "\"crowd_density\":100,\"dlss_mode\":\"dlaa\",\"dlss_preset\":\"default\",\"draw_distance\":100,"
        + "\"frame_generation\":\"2x\",\"frame_generation_auto\":false,\"frame_generation_multiplier\":2,\"frame_generator\":\"dlss\",\"frame_rate_cap\":30,"
        + "\"ray_tracing_mode\":\"dxr\",\"reflex\":\"on\",\"render_scale\":99,\"sharpen\":0.0,\"sharpen_dlss\":0.0,\"texture_detail\":0,"
        + "\"title_settings\":{\"frame_rate\":\"60\",\"resolution\":\"2560x1440\",\"global_illumination_quality\":\"high\",\"bvh_quality\":\"ultra\","
        + "\"rt_lod_light_shadows\":\"on\",\"rt_dynamic_shadows\":\"on\",\"reflection_quality\":\"high\",\"mirror_quality\":\"high\","
        + "\"shadow_alpha_shadow_quality\":\"high\",\"directional_shadow_quality\":\"high\",\"local_shadow_quality\":\"high\",\"shadow_soft_shadows\":\"high\","
        + "\"directional_screen_space_shadow_quality\":\"2\",\"motion_blur_scale\":\"1.5\"},\"traffic_density\":100,\"upscaler\":\"dlss\"}}";

    internal static Presets.Preset Ps5ProPreset() {
        var p = Presets.Import(Ps5ProFile);
        p.Merge = true;
        return p;
    }
    internal static Dictionary<string,object> Ps5ProFor(Tuning t,GraphicsSettings g) {
        var s = Ps5ProPreset().Settings;
        if (t == null) return s;
        if (t.Upscaler != "dlss") { s["upscaler"] = t.Upscaler; s["frame_generator"] = null; }
        else if (t.FrameGenerator != null) s["frame_generator"] = g != null && DlssFgRtx2030.On(g) ? null : t.FrameGenerator;
        if (t.Reflex == "off") s["reflex"] = "off";
        if (t.ArcRtOff) s["ray_tracing_mode"] = "off";
        return s;
    }
    internal static bool ApplyPs5Pro(GraphicsSettings g,Tuning t,GameEntry game,Preferences p) {
        bool moved = false;
        if (game != null) {
            if (game.console != Ps5ProConsole) { game.shaders = "never"; game.prepared = 0; game.console = Ps5ProConsole; moved = true; }
        } else if (p != null && p.console != Ps5ProConsole) { p.console = Ps5ProConsole; moved = true; }
        if (g.ConsoleRequest != null && g.ConsoleRequest != Ps5ProConsole) g.ConsoleRequest = null;
        var settings = Ps5ProFor(t,g);
        var screen = Ps5ProKeeps.Where(k => g.TitleSettings.ContainsKey(k)).ToDictionary(k => k,k => g.TitleSettings[k]);
        g.TitleSettings.Clear();
        foreach (var pair in screen) g.TitleSettings[pair.Key] = pair.Value;
        Put(g,settings);
        return moved;
    }
    internal static List<string> Ps5ProDiffers(GraphicsSettings g,Tuning t,string next) {
        var settings = Ps5ProFor(t,g);
        var differ = Differences(g,settings);
        var named = settings.Get("title_settings") as Dictionary<string,object> ?? new Dictionary<string,object>();
        foreach (string key in g.TitleSettings.Keys) if (!named.ContainsKey(key) && !Ps5ProKeeps.Contains(key)) differ.Add("title_settings." + key);
        if (next != null && next != Ps5ProConsole) differ.Add("console");
        return differ;
    }
    internal static bool Ps5ProShown(GraphicsSettings g,Tuning t,string next) { return Ps5ProDiffers(g,t,next).Count == 0; }

    internal const string Ultra5090Dlaa = "5090-dlaa", Ultra5090Quality = "5090-quality";
    internal static readonly string[] Ultra5090 = {Ultra5090Dlaa,Ultra5090Quality};
    internal const string Ultra5090Switch = "COROQ_PRESET_5090";
    internal const long Ultra5090Vram = 28L << 30;
    internal static bool IsUltra5090(string goal) { return goal == Ultra5090Dlaa || goal == Ultra5090Quality; }
    internal static string Ultra5090Mode(string goal) { return goal == Ultra5090Dlaa ? "dlaa" : "quality"; }
    internal static bool Ultra5090Card(Hardware h) {
        var gpu = h == null ? null : h.Preferred;
        if (gpu == null || !gpu.Nvidia || gpu.name == null) return false;
        return System.Text.RegularExpressions.Regex.IsMatch(gpu.name,@"\bRTX\s*5090\b",System.Text.RegularExpressions.RegexOptions.IgnoreCase)
            && gpu.name.IndexOf("Laptop",StringComparison.OrdinalIgnoreCase) < 0
            && (gpu.vram <= 0 || gpu.vram >= Ultra5090Vram);
    }
    internal static bool Ultra5090Offered(Hardware h) { return Product.Enabled(Ultra5090Switch) && Ultra5090Card(h); }
    const string Ultra5090Base = "{\"aim_vignette\":false,\"alias_share\":\"off\",\"anisotropic_filtering\":\"16\",\"cpu_placement\":\"free\",\"crowd_density\":100,\"dark_edges\":false,"
        + "\"depth_of_field\":false,\"display\":{\"hdr\":\"on\",\"height\":2160,\"mode\":\"borderless\",\"tearing\":false,\"width\":3840},\"dlss_mode\":\"dlaa\","
        + "\"dlss_nr\":\"on\",\"dlss_nr_detail\":\"75\",\"dlss_nr_faces\":\"50\",\"dlss_nr_tone\":\"75\",\"dlss_preset\":\"l\",\"dlss_rr\":true,\"dolby_vision\":\"auto\","
        + "\"dolby_vision_hold\":\"on\",\"draw_distance\":200,\"efficient_cores\":\"all\",\"frame_generation\":\"2x\",\"frame_generation_auto\":false,"
        + "\"frame_generation_multiplier\":2,\"frame_generator\":\"dlss\",\"frame_rate_cap\":0,\"frame_warp\":true,\"gi_ultra\":\"on\",\"pipeline_workers\":4,"
        + "\"ray_tracing_mode\":\"dxr\",\"reflex\":\"on\",\"render_scale\":99,\"rt_experimental\":\"on\",\"rt_probes\":\"16\",\"rt_tuning\":\"max\",\"sharpen\":0.0,"
        + "\"sharpen_dlss\":0.0,\"speed_vignette\":false,\"texture_detail\":0,\"title_settings\":{\"alpha_transmission\":\"ultra\",\"async_compute_enabled\":\"off\","
        + "\"bvh_quality\":\"ultra\",\"damage_models_enabled\":\"on\",\"decal_quality\":\"ultra\",\"decoration_resolution_shift\":\"0\",\"deepsurface_quality\":\"ultra\","
        + "\"directional_screen_space_shadow_quality\":\"3\",\"directional_shadow_quality\":\"ultra\",\"fur_display_quality\":\"ultra\","
        + "\"global_illumination_quality\":\"ultra\",\"grass_lod\":\"4\",\"hair_gpu_memory_budget\":\"ultra\",\"hair_simulation_quality\":\"ultra\","
        + "\"imposter_quality\":\"ultra\",\"lens_flares_screen_res_div_exponent\":\"0\",\"lighting_quality\":\"ultra\",\"local_shadow_quality\":\"ultra\","
        + "\"lod_scale\":\"4\",\"map_msaa\":\"on\",\"max_tex_upgrades_per_frame\":\"40\",\"mirror_quality\":\"ultra\",\"motion_blur\":\"off\",\"motion_blur_limit\":\"4\","
        + "\"motion_blur_scale\":\"0.25\",\"particle_quality\":\"ultra\",\"ped_max_texture_quality\":\"ultra\",\"ped_prop_max_texture_quality\":\"ultra\","
        + "\"pom_quality\":\"ultra\",\"reflection_quality\":\"ultra\",\"resolution\":\"2560x1440\",\"rt_directional_shadows\":\"ultra\",\"rt_dynamic_shadows\":\"on\","
        + "\"rt_local_shadows\":\"ultra\",\"rt_lod_light_shadows\":\"on\",\"shadow_alpha_shadow_quality\":\"high\",\"shadow_alpha_tinted_shadows\":\"on\","
        + "\"shadow_grass_shadows\":\"ultra\",\"shadow_long_shadows\":\"on\",\"shadow_particle_shadows\":\"on\",\"shadow_soft_shadows\":\"ultra\","
        + "\"small_cull_threshold\":\"4\",\"ssro_sample_count\":\"8\",\"subsurface_scatter_quality\":\"ultra\",\"tessellation\":\"ultra\","
        + "\"tex_lod_scale_buildings\":\"4\",\"tex_lod_scale_global\":\"4\",\"tex_lod_scale_hd\":\"4\",\"tex_lod_scale_lod\":\"8\",\"tex_lod_scale_mat_high\":\"1\","
        + "\"tex_lod_scale_mat_low\":\"4\",\"tex_lod_scale_mat_med\":\"2\",\"tex_lod_scale_objects\":\"4\",\"tex_lod_scale_orphan_hd\":\"4\","
        + "\"tex_lod_scale_slod1\":\"16\",\"tex_lod_scale_slod2\":\"32\",\"tex_lod_scale_slod3\":\"64\",\"tex_lod_scale_slod4\":\"128\","
        + "\"texture_streaming_quality\":\"ultra\",\"timecycle_quality\":\"ultra\",\"tree_quality\":\"ultra\",\"tree_tessellation_enabled\":\"on\","
        + "\"vehicle_hd_count\":\"8\",\"vehicle_max_texture_quality\":\"ultra\",\"volumetrics_lighting_quality\":\"ultra\",\"volumetrics_quality\":\"ultra\","
        + "\"volumetrics_raymarch_resolution_unclamped\":\"on\",\"vrs_enabled\":\"off\",\"water_lighting_quality\":\"ultra\",\"water_quality\":\"ultra\","
        + "\"water_reflection_res_x\":\"2048\",\"water_reflection_res_y\":\"1024\",\"water_reflection_ssr\":\"on\",\"water_simulation_quality\":\"ultra\","
        + "\"water_surface_wave_sim_quality\":\"ultra\",\"water_tessellation_quality\":\"ultra\",\"weapon_max_texture_quality\":\"ultra\","
        + "\"world_height_shadow_quality\":\"3\"},\"traffic_density\":100,\"tree_distance\":\"400%\",\"upscaler\":\"dlss\",\"vignette\":false,\"vram_limit_mb\":0,"
        + "\"xefg_mfg\":false}";
    internal static Dictionary<string,object> Ultra5090Settings(string goal) {
        var s = Files.Json.Deserialize<Dictionary<string,object>>(Ultra5090Base);
        s["dlss_mode"] = Ultra5090Mode(goal);
        return s;
    }
    internal static void ApplyUltra5090(GraphicsSettings g,string goal) {
        if (g.ConsoleRequest != null) g.ConsoleRequest = null;
        g.TitleSettings.Clear();
        Put(g,Ultra5090Settings(goal));
    }
    internal static List<string> Ultra5090Differs(GraphicsSettings g,string goal) {
        var settings = Ultra5090Settings(goal);
        var differ = Differences(g,settings);
        var named = (Dictionary<string,object>)settings["title_settings"];
        foreach (string key in g.TitleSettings.Keys) if (!named.ContainsKey(key)) differ.Add("title_settings." + key);
        if (g.ConsoleRequest != null) differ.Add("console_request");
        return differ;
    }
    internal static string Ultra5090Shown(GraphicsSettings g) { return g == null ? null : Ultra5090.FirstOrDefault(t => Ultra5090Differs(g,t).Count == 0); }

    static void Put(GraphicsSettings g,Dictionary<string,object> settings) {
        foreach (var pair in settings) {
            object v = pair.Value;
            switch (pair.Key) {
                case "frame_rate_cap": g.Cap = Whole(v); break;
                case "upscaler": g.Upscaler = (string)v; break;
                case "dlss_mode": g.DlssMode = (string)v; break;
                case "render_scale": g.RenderScale = v == null ? (int?)null : Whole(v); break;
                case "frame_generation": g.FrameGeneration = (string)v; break;
                case "reflex": g.Reflex = (string)v; break;
                case "ray_tracing_mode": g.RayTracingMode = v as string; break;
                case "frame_generator": g.FrameGenerator = v as string; break;
                case "dlss_preset": g.DlssPreset = (string)v; break;
                case "display": foreach (var field in (Dictionary<string,object>)v) g.SetDisplay(field.Key,field.Value); break;
                case "title_settings": foreach (var pick in (Dictionary<string,object>)v) g.SetTitleChoice(pick.Key,Choice(pick.Value)); break;
                default: g.SetField(pair.Key,v); break;
            }
        }
    }
    static List<string> Differences(GraphicsSettings g,Dictionary<string,object> settings) {
        var differ = new List<string>();
        foreach (var pair in settings) {
            var inner = pair.Value as Dictionary<string,object>;
            if (pair.Key == "title_settings") {
                foreach (var pick in inner) if (!Same(g.TitleSettings.Get(pick.Key),Choice(pick.Value))) differ.Add("title_settings." + pick.Key);
            } else if (pair.Key == "display") {
                foreach (var field in inner) if (!Same(g.InForce("display." + field.Key),field.Value)) differ.Add("display." + field.Key);
            } else if (!Same(Held(g,pair.Key),pair.Value)) differ.Add(pair.Key);
        }
        return differ;
    }
    static object Held(GraphicsSettings g,string key) {
        switch (key) {
            case "frame_rate_cap": return g.Cap;
            case "upscaler": return g.Upscaler;
            case "dlss_mode": return g.DlssMode;
            case "render_scale": return g.RenderScale;
            case "frame_generation": return g.FrameGeneration;
            case "frame_generation_multiplier": return g.FrameMultiplier;
            case "reflex": return g.Reflex;
            case "ray_tracing_mode": return g.RayTracingMode;
            default: return g.InForce(key);
        }
    }
    static bool Same(object a,object b) {
        if (a == null || b == null) return a == null && b == null;
        if (IsNumber(a) && IsNumber(b)) return Math.Abs(Convert.ToDouble(a,CultureInfo.InvariantCulture) - Convert.ToDouble(b,CultureInfo.InvariantCulture)) < 1e-9;
        return a.Equals(b);
    }
    static bool IsNumber(object v) { return v is int || v is long || v is decimal || v is double || v is float; }
    static int Whole(object v) { return Convert.ToInt32(v,CultureInfo.InvariantCulture); }
    static string Choice(object v) { return v as string ?? Convert.ToString(v,CultureInfo.InvariantCulture); }
}
}
