// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

namespace Coroq {
internal static class GraphicsPresetsChecks {
    const long G = 1L << 30;
    static readonly string[] Ids = {"balanced","console","ps5pronative","quality","ps5pro","ultrawidemax"};
    static readonly string[] Gone = {"performance","5090-dlaa","5090-quality"};
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("graphicsPresets: " + what); }
    static Hardware Pc(string name,int vendor,long vram,long ram,int cores = 8) {
        var gpu = new Gpu { name = name, vendor = vendor, vram = vram * G, fl12 = true, uma = false, sm66 = true, mesh = true, bindless = true,
            root11 = true, upload_heap = true, dxr = 11, probed = true, cpu_visible = vram * G };
        return new Hardware { gpus = new[]{ gpu }, physical = cores, logical = cores * 2, ram = ram * G, available_ram = ram * G / 2, Build = "26100" };
    }
    static PresetPc At(Hardware h,int width,int height) {
        var t = Tuning.For(h,true,true);
        if (t != null) t.FitOutput(width,height);
        return new PresetPc { Tuned = t, Hardware = h, Lines = height };
    }
    static GraphicsPreset Of(string id) {
        var p = GraphicsPresets.Find(id);
        Need(p != null,"preset " + id + " exists");
        return p;
    }
    static string LabelWord(string id) { return id == "console" ? "Series X" : id == "balanced" ? "Series S" : id == "ps5pronative" ? "PS5 Pro" : id == "quality" ? "Ultra" : id == "ultrawidemax" ? "Ultrawide Max" : "Ultrawide"; }
    static GraphicsSettings With(string id,PresetPc pc) {
        var g = GraphicsSettings.Defaults();
        GraphicsPresets.Write(Of(id),g,pc);
        return g;
    }
    static List<GraphicsPreset> Everything { get { return GraphicsPresets.BuiltIn; } }
    static PresetState State(GraphicsSettings g,PresetPc pc) { return GraphicsPresets.State(g,Everything,pc); }
    static string Rows(PresetState s) { return (s.Preset.Own ? s.Preset.Name : s.Preset.Id) + ": " + String.Join(",",s.Rows); }
    static bool Is(GraphicsSettings g,PresetPc pc,string id) { var s = State(g,pc); return !s.Custom && !s.Preset.Own && s.Preset.Id == id; }
    static GraphicsSettings Again(GraphicsSettings g,string dir) {
        File.Delete(GraphicsSettings.PathIn(dir));
        g.Save(dir,"launcher");
        return GraphicsSettings.Load(dir);
    }
    static bool Same(object a,object b) { return GraphicsSettings.SameValue(a,b); }

    internal static void Run(string root) {
        string dir = Path.Combine(root,"graphics-presets"); Directory.CreateDirectory(dir);
        Table();
        FinalLineup();
        OnEachPc(dir);
        Counted(dir);
        Exact();
        Left();
        Memory(dir);
        Mine(dir);
        DefaultWords(dir);
        TopCard(dir);
        CardMemory();
        Integrated();
        SixGigabytes();
        Before(dir);
        Console.WriteLine("graphicsPresets: the shared table's " + Ids.Length + " presets (Series S, Series X, PS5 Pro, Ultra, Ultrawide, Ultrawide Max),"
            + " labels in " + Locale.Codes.Length + " languages, Performance and the 5090 presets gone,"
            + " Ultra field-by-field with the approved 1440p profile, Ultrawide locked to 5120x1440 at 32:9,"
            + " Series S series-s and Series X series-x with no Series S title rows;"
            + " on five PCs each preset in use once picked, saved and read back; Custom counted by row, Revert, what a preset leaves alone;"
            + " a preset left takes back what it had set; the memory limit never written; the player's own presets; the lines for 8 GB;"
            + " an integrated chip read as a small card; Ultra where a game starts");
    }

    static Dictionary<string,object> Alone(string key,object value) {
        int dot = key.IndexOf('.');
        if (dot < 0) return new Dictionary<string,object> { {key,value} };
        var part = new Dictionary<string,object> { {key.Substring(dot + 1),value} };
        if (key == "display.width") part["height"] = 2160; else if (key == "display.height") part["width"] = 3840;
        return new Dictionary<string,object> { {key.Substring(0,dot),part} };
    }
    static void Table() {
        Need(Everything.Select(p => p.Id).SequenceEqual(Ids),"the presets in order (" + String.Join(",",Everything.Select(p => p.Id)) + ")");
        Need(GraphicsPresets.First.SequenceEqual(Ids),"the six of the final lineup");
        foreach (string gone in Gone) Need(GraphicsPresets.Find(gone) == null,"removed preset still in the table: " + gone);
        foreach (var p in Everything) {
            foreach (string code in Locale.Codes) {
                foreach (string key in new[]{p.Label,p.Line,p.Plain,p.Help}.Where(k => k != null)) {
                    string text = GameMenu.Text(code,key);
                    Need(!String.IsNullOrWhiteSpace(text),code + ": " + p.Id + ", " + key);
                    Need(!text.ToLowerInvariant().Contains("coroq"),code + ": " + p.Id + ", " + key + " names Coroq");
                }
                Need(GameMenu.Text(code,p.Label) == LabelWord(p.Id),code + ": " + p.Id + " shows " + LabelWord(p.Id) + " (" + GameMenu.Text(code,p.Label) + ")");
            }
            foreach (var block in new[]{p.Settings}.Concat(p.Cases.Select(c => c.Value))) {
                var plain = block.Where(x => x.Value != null && !Equals(x.Value,GraphicsPresets.Card)).ToDictionary(x => x.Key,x => x.Value);
                foreach (var pair in plain) {
                    if (pair.Key == "console_request") {
                        Need((p.Id == "console" && Equals(pair.Value,"series-x")) || (p.Id == "balanced" && Equals(pair.Value,"series-s")),
                            p.Id + ": console_request " + Files.Json.Serialize(pair.Value) + " on the wrong slot");
                        continue;
                    }
                    if (pair.Key.StartsWith("display.",StringComparison.Ordinal)) {
                        Need(p.Id == "quality" || p.Id == "ps5pro" || p.Id == "ultrawidemax",p.Id + ": display values belong to Ultra, Ultrawide and Ultrawide Max only");
                        Need(Presets.Refused(Alone(pair.Key,pair.Value)) == null,p.Id + ": " + pair.Key + " = " + Files.Json.Serialize(pair.Value));
                        continue;
                    }
                    string row = MenuMap.RowOf(pair.Key);
                    var s = pair.Key.StartsWith(MenuMap.TitlePrefix,StringComparison.Ordinal) ? GameMenu.Find(row) : null;
                    bool ok = s != null ? s.Choices.Contains(pair.Value as string) : MenuMap.Keys.Contains(pair.Key) && Presets.Refused(Alone(pair.Key,pair.Value)) == null;
                    Need(ok,p.Id + ": " + pair.Key + " = " + Files.Json.Serialize(pair.Value) + " is a value of the settings");
                }
                Need(!block.ContainsKey(Presets.OfThisPc),p.Id + ": no memory limit");
                Need(block.ContainsKey("frame_rate_cap") && Equals(Convert.ToInt32(block["frame_rate_cap"],CultureInfo.InvariantCulture),30),p.Id + ": the 30 FPS cap");
                Need(!block.Keys.Any(k => k.StartsWith("audio.",StringComparison.Ordinal) || k == "language"),p.Id + ": no sound or language");
            }
        }
        Need(Everything.Where(p => p.Console != null).Select(p => p.Id).SequenceEqual(new[]{"ps5pronative","ps5pro","ultrawidemax"}) && Of("ps5pronative").Console == "series-x" && Of("ps5pro").Console == "series-x" && Of("ultrawidemax").Console == "series-x",
            "PS5 Pro, Ultrawide and Ultrawide Max ask for the Series X console");
    }

    static void Expect(GraphicsPreset p,Dictionary<string,object> expected,string what) {
        var flat = new Dictionary<string,object>(p.Settings);
        Need(flat.Count == expected.Count,p.Id + " " + what + ": " + flat.Count + " fields, expected " + expected.Count);
        foreach (var pair in expected) {
            Need(flat.ContainsKey(pair.Key),p.Id + " " + what + " leaves out " + pair.Key);
            Need(Same(flat[pair.Key],pair.Value),p.Id + " " + what + ": " + pair.Key + " = " + Files.Json.Serialize(flat[pair.Key]) + ", expected " + Files.Json.Serialize(pair.Value));
        }
    }

    static void FinalLineup() {
        var pc = At(Pcs[0].Item2,2560,1440);
        var seriesX = Of("console"); var seriesS = Of("balanced"); var ps5proNative = Of("ps5pronative"); var ultra = Of("quality"); var ultrawide = Of("ps5pro"); var ultrawidemax = Of("ultrawidemax");
        Need(seriesX.Label == "preset.seriesx" && seriesX.Line == "preset.seriesx.line" && seriesX.Help == "preset.seriesx.help","Console slot -> Series X");
        Need(seriesS.Label == "preset.seriess" && seriesS.Line == "preset.seriess.line" && seriesS.Help == "preset.seriess.help","Balanced slot -> Series S");
        Need(ps5proNative.Label == "preset.ps5pro" && ps5proNative.Line == "preset.ps5pro.line" && ps5proNative.Help == "preset.ps5pro.help","PS5 Pro slot -> PS5 Pro");
        Need(ultra.Label == "preset.ultra" && ultra.Line == "preset.ultra.line" && ultra.Help == "preset.ultra.help","Quality slot -> Ultra");
        Need(ultrawide.Label == "preset.ultrawide" && ultrawide.Line == "preset.ultrawide.line" && ultrawide.Help == "preset.ultrawide.help","PS5 Pro slot -> Ultrawide");
        Need(ultrawidemax.Label == "preset.ultrawidemax" && ultrawidemax.Line == "preset.ultrawidemax.line" && ultrawidemax.Help == "preset.ultrawidemax.help","Ultrawide Max slot -> Ultrawide Max");
        foreach (var p in new[]{seriesX,seriesS,ps5proNative,ultra,ultrawide,ultrawidemax}) {
            Need(p.Rest && p.Cases.Count == 0 && p.Raises.Length == 0,p.Id + ": rest default with no cases or raises");
            Need(p.Plain == null,p.Id + ": no alternate line text");
        }
        Need(seriesX.Settings.ContainsKey("console_request") && Equals(seriesX.Settings["console_request"],"series-x"),"Console asks for series-x");
        Need(seriesS.Settings.ContainsKey("console_request") && Equals(seriesS.Settings["console_request"],"series-s"),"Balanced asks for series-s");
        Need(!seriesS.Settings.Keys.Any(k => k == "title_settings" || k.StartsWith(MenuMap.TitlePrefix,StringComparison.Ordinal)),"Series S omits title_settings: the engine's own Series S console profile applies");
        Need(seriesX.Settings.ContainsKey("title_settings.frame_rate") && seriesX.Settings["title_settings.frame_rate"] == null,"Series X puts the title frame rate back with the console's own rate");
        var xTitle = seriesX.Settings.Keys.Where(k => k.StartsWith(MenuMap.TitlePrefix,StringComparison.Ordinal)).OrderBy(k => k,StringComparer.Ordinal).ToList();
        Need(xTitle.Count == 1 && xTitle[0] == "title_settings.frame_rate" && seriesX.Settings["title_settings.frame_rate"] == null,
            "Series X: only title_settings.frame_rate null (" + String.Join(", ",xTitle) + ")");
        foreach (var p in new[]{seriesX,seriesS}) {
            foreach (var pair in new Dictionary<string,object> { {"upscaler","off"}, {"dlss_mode","quality"}, {"sharpen",0}, {"frame_generation","off"}, {"frame_rate_cap",30},
                {"ray_tracing_mode","card"}, {"texture_detail",0}, {"draw_distance",100}, {"crowd_density",100}, {"traffic_density",100} }) {
                Need(p.Settings.ContainsKey(pair.Key) && Same(p.Settings[pair.Key],pair.Value),p.Id + ": " + pair.Key + " = " + Files.Json.Serialize(pair.Value));
            }
            foreach (string key in new[]{"dlss_rr","rr_reflections","rt_tuning","rr_raw_shadows","full_reflections","reflex"})
                Need(!p.Settings.ContainsKey(key),p.Id + ": no PC-balanced tuning field " + key);
        }
        var gx = With("console",pc); var gs = With("balanced",pc);
        Need(gx.ConsoleRequest == "series-x" && gs.ConsoleRequest == "series-s" && gx.ConsoleRequest != gs.ConsoleRequest,"the console requests are distinct (" + gx.ConsoleRequest + ", " + gs.ConsoleRequest + ")");
        foreach (var g in new[]{gx,gs}) {
            Need(g.Upscaler == "off" && g.FrameGeneration == "off" && g.TextureDetail == 0 && g.Cap == 30 && g.DrawDistance == 100 && g.CrowdDensity == 100 && g.TrafficDensity == 100,
                "the console picture without PC tuning");
            Need(g.TitleSettings.Count == 0,"no hardcoded title row on the console preset (" + String.Join(",",g.TitleSettings.Select(x => x.Key + "=" + x.Value)) + ")");
        }

        var expectedPs5ProNative = new Dictionary<string,object> {
            {"upscaler","card"}, {"dlss_mode","dlaa"}, {"dlss_preset","default"}, {"render_scale",99}, {"sharpen",0},
            {"frame_generation","2x"}, {"frame_generation_multiplier",2}, {"frame_generation_auto",false},
            {"frame_generator","card"}, {"frame_rate_cap",30}, {"reflex","card"}, {"ray_tracing_mode","card"},
            {"texture_detail",0}, {"draw_distance",100}, {"crowd_density",100}, {"traffic_density",100},
            {"title_settings.frame_rate","60"}, {"title_settings.resolution","2560x1440"}, {"title_settings.global_illumination_quality","high"},
            {"title_settings.bvh_quality","ultra"}, {"title_settings.rt_lod_light_shadows","on"}, {"title_settings.rt_dynamic_shadows","on"},
            {"title_settings.reflection_rays","high"}, {"title_settings.mirror_quality","high"}, {"title_settings.shadow_alpha_shadow_quality","high"},
            {"title_settings.directional_shadow_quality","high"}, {"title_settings.local_shadow_quality","high"}, {"title_settings.shadow_soft_shadows","high"},
            {"title_settings.sun_screen_shadows","high"}, {"title_settings.motion_blur",null}, {"title_settings.motion_blur_limit",null},
            {"title_settings.motion_blur_scale","1.5"}, {"title_settings.texture_streaming_quality","high"}, {"title_settings.people_texture_quality","ultra"},
            {"title_settings.ped_prop_max_texture_quality","ultra"}, {"title_settings.weapon_texture_quality","medium"}, {"title_settings.max_tex_upgrades_per_frame","20"},
        };
        Expect(ps5proNative,expectedPs5ProNative,"upstream PS5 Pro profile at native 1440p with no display override");
        Need(ps5proNative.Switch == "COROQ_PRESET_PS5PRONATIVE" && ps5proNative.Console == "series-x","PS5 Pro console and switch");
        Need(!ps5proNative.Settings.Keys.Any(k => k.StartsWith("display.",StringComparison.Ordinal)),"PS5 Pro has no display override");
        foreach (string key in new[]{"dlss_rr","rr_reflections","rt_tuning","rr_raw_shadows","full_reflections","anisotropic_filtering"})
            Need(!ps5proNative.Settings.ContainsKey(key),"PS5 Pro leaves out " + key);
        var native = With("ps5pronative",pc);
        Need(native.Upscaler == "dlss" && native.DlssMode == "dlaa" && native.RenderScale == 99 && native.FrameGeneration == "2x" && native.Cap == 30
            && native.TextureDetail == 0 && native.DrawDistance == 100 && native.CrowdDensity == 100 && native.TrafficDensity == 100
            && Equals(native.Field("frame_generation_auto"),false) && native.RayTracingMode == "dxr" && native.Resolution == "2560x1440" && native.MenuFrameRate == "60",
            "PS5 Pro resolves its card placeholders and writes the upstream profile (" + native.Upscaler + " " + native.DlssMode + " " + native.FrameGeneration + ")");
        Need(native.TitleSettings["bvh_quality"] as string == "ultra" && native.TitleSettings["reflection_rays"] as string == "high"
            && native.TitleSettings["global_illumination_quality"] as string == "high" && native.TitleSettings["shadow_alpha_shadow_quality"] as string == "high",
            "PS5 Pro title rows");
        Need(native.DisplayNumber("width") == null && native.DisplayNumber("height") == null && native.DisplayValue("shape") == null,"PS5 Pro leaves the display as it is");

        var expectedUltra = new Dictionary<string,object> {
            {"upscaler","dlss"}, {"dlss_mode","quality"}, {"dlss_rr",true}, {"frame_generation","2x"}, {"frame_generation_multiplier",2},
            {"frame_generator",null}, {"frame_rate_cap",30}, {"reflex","boost"}, {"ray_tracing_mode","dxr"},
            {"rr_reflections","raw"}, {"rt_tuning","raw"}, {"rr_raw_shadows","both"}, {"full_reflections","on"},
            {"anisotropic_filtering","16"}, {"texture_detail",0}, {"draw_distance",100}, {"crowd_density",100}, {"traffic_density",100},
            {"display.mode","borderless"}, {"display.width",2560}, {"display.height",1440},
            {"title_settings.async_compute_enabled","on"}, {"title_settings.bvh_quality","high"}, {"title_settings.desired_fps","60"},
            {"title_settings.directional_shadow_quality","ultra"}, {"title_settings.frame_rate","60"}, {"title_settings.global_illumination_quality","ultra"},
            {"title_settings.graphics_quality_preset","3"}, {"title_settings.grass_distance","100%"}, {"title_settings.hair_gpu_memory_budget","ultra"},
            {"title_settings.lighting_quality","medium"}, {"title_settings.local_shadow_quality","ultra"}, {"title_settings.map_msaa","on"},
            {"title_settings.people_texture_quality","ultra"}, {"title_settings.ped_prop_max_texture_quality","ultra"}, {"title_settings.surface_relief","medium"},
            {"title_settings.reflection_rays","medium"}, {"title_settings.resolution","2560x1440"},
            {"title_settings.rt_directional_shadows","medium"}, {"title_settings.rt_dynamic_shadows","on"}, {"title_settings.rt_local_shadows","medium"},
            {"title_settings.rt_lod_light_shadows","on"}, {"title_settings.shadow_alpha_shadow_quality","high"}, {"title_settings.long_shadows","off"},
            {"title_settings.shadow_soft_shadows","medium"}, {"title_settings.sharpen_intensity","2"},
            {"title_settings.skin_scattering","high"}, {"title_settings.texture_quality","ultra"}, {"title_settings.texture_streaming_quality","medium"},
            {"title_settings.timecycle_quality","high"}, {"title_settings.transfer_queues","on"}, {"title_settings.vehicle_texture_quality","ultra"},
            {"title_settings.volumetrics_lighting_quality","ultra"},
            {"title_settings.volumetrics_raymarch_resolution_unclamped","on"}, {"title_settings.water_lighting","medium"},
            {"title_settings.water_screen_reflections","on"},
            {"title_settings.screen_occlusion","high"},
            {"title_settings.volumetrics_raymarch_quality","ultra"},
            {"title_settings.water_simulation_quality","ultra"},
            {"title_settings.water_surface_wave_sim_quality","ultra"},
            {"title_settings.water_tessellation_quality","ultra"},
        };
        Expect(ultra,expectedUltra,"approved corrected 1440p profile");
        var quality = With("quality",pc);
        Need(quality.Upscaler == "dlss" && quality.DlssMode == "quality" && quality.FrameGeneration == "2x" && quality.Reflex == "boost"
            && quality.RayTracingMode == "dxr" && quality.TextureDetail == 0 && quality.DrawDistance == 100 && quality.CrowdDensity == 100 && quality.TrafficDensity == 100,
            "Ultra writes the approved profile");
        Need(Equals(quality.Held("dlss_rr"),true) && quality.Held("rr_reflections") as string == "raw" && quality.Held("rt_tuning") as string == "raw"
            && quality.Held("rr_raw_shadows") as string == "both" && quality.Held("full_reflections") as string == "on"
            && quality.Held("anisotropic_filtering") as string == "16","Ultra raw RR settings and 16x anisotropy");
        Need(quality.TitleSettings["reflection_rays"] as string == "medium" && quality.TitleSettings["bvh_quality"] as string == "high"
            && quality.TitleSettings["directional_shadow_quality"] as string == "ultra" && quality.TitleSettings["local_shadow_quality"] as string == "ultra"
            && quality.TitleSettings["shadow_alpha_shadow_quality"] as string == "high"
            && quality.Resolution == "2560x1440","Ultra corrected title rows");
        Need(quality.DisplayNumber("width") == 2560 && quality.DisplayNumber("height") == 1440 && quality.DisplayValue("mode") as string == "borderless",
            "Ultra 1440p borderless display");

        var expectedWide = new Dictionary<string,object> {
            {"upscaler","dlss"}, {"dlss_mode","quality"}, {"dlss_preset","default"}, {"sharpen",0}, {"frame_generation","2x"}, {"frame_generation_multiplier",2},
            {"frame_generation_auto",false}, {"frame_generator","card"}, {"frame_rate_cap",30}, {"reflex","card"}, {"ray_tracing_mode","card"},
            {"dlss_rr",true}, {"rr_reflections","raw"}, {"rt_tuning","raw"}, {"rr_raw_shadows","both"}, {"full_reflections","on"},
            {"texture_detail",0}, {"draw_distance",100}, {"crowd_density",100}, {"traffic_density",100},
            {"display.mode","borderless"}, {"display.shape","32:9"}, {"display.wide_ui","edges"}, {"display.width",5120}, {"display.height",1440},
            {"title_settings.frame_rate","60"}, {"title_settings.resolution","2560x1440"}, {"title_settings.global_illumination_quality","high"},
            {"title_settings.bvh_quality","ultra"}, {"title_settings.rt_lod_light_shadows","on"}, {"title_settings.rt_dynamic_shadows","on"},
            {"title_settings.reflection_rays","high"}, {"title_settings.mirror_quality","high"}, {"title_settings.shadow_alpha_shadow_quality","high"},
            {"title_settings.directional_shadow_quality","high"}, {"title_settings.local_shadow_quality","high"}, {"title_settings.shadow_soft_shadows","high"},
            {"title_settings.sun_screen_shadows","high"}, {"title_settings.motion_blur",null}, {"title_settings.motion_blur_limit",null},
            {"title_settings.motion_blur_scale","1.5"}, {"title_settings.texture_streaming_quality","high"}, {"title_settings.people_texture_quality","ultra"},
            {"title_settings.ped_prop_max_texture_quality","ultra"}, {"title_settings.weapon_texture_quality","medium"}, {"title_settings.max_tex_upgrades_per_frame","20"},
        };
        Expect(ultrawide,expectedWide,"PS5 Pro base + DLSS Quality + raw rays + 5120x1440 32:9");
        Need(!ultrawide.Settings.ContainsKey("render_scale"),"Ultrawide drops the 99% render scale of the PS5 Pro preset");
        var wide = With("ps5pro",pc);
        Need(wide.Upscaler == "dlss" && wide.DlssMode == "quality" && wide.FrameGeneration == "2x" && wide.Cap == 30 && wide.TextureDetail == 0,"Ultrawide DLSS Quality, fixed 2x and full textures");
        Need(Equals(wide.Held("dlss_rr"),true) && wide.Held("rr_reflections") as string == "raw" && wide.Held("rt_tuning") as string == "raw"
            && wide.Held("rr_raw_shadows") as string == "both" && wide.Held("full_reflections") as string == "on","Ultrawide raw RR settings like Ultra");
        Need(wide.DisplayNumber("width") == 5120 && wide.DisplayNumber("height") == 1440 && OutputShapes.ShapeOf(wide) == "32:9"
            && wide.DisplayValue("wide_ui") as string == "edges" && wide.DisplayValue("mode") as string == "borderless","Ultrawide 32:9 borderless edges");
        Need(wide.TitleSettings["bvh_quality"] as string == "ultra" && wide.TitleSettings["global_illumination_quality"] as string == "high"
            && wide.Resolution == "2560x1440","Ultrawide PS5 Pro base title rows");

        var expectedMax = new Dictionary<string,object>(expectedUltra);
        expectedMax.Remove("display.width"); expectedMax.Remove("display.height");
        expectedMax["display.mode"] = "borderless"; expectedMax["display.shape"] = "32:9"; expectedMax["display.wide_ui"] = "edges";
        expectedMax["display.width"] = 5120; expectedMax["display.height"] = 1440;
        Expect(ultrawidemax,expectedMax,"Ultra settings on 32:9 Ultrawide display");
        Need(!ultrawidemax.Settings.ContainsKey("render_scale"),"Ultrawide Max carries no render scale override");
        Need(ultrawidemax.Console == "series-x" && ultrawidemax.Switch == "COROQ_PRESET_ULTRAWIDEMAX","Ultrawide Max console and switch");
        var top = With("ultrawidemax",pc);
        Need(top.Upscaler == "dlss" && top.DlssMode == "quality" && top.FrameGeneration == "2x" && top.Cap == 30 && top.TextureDetail == 0
            && top.DisplayNumber("width") == 5120 && top.DisplayNumber("height") == 1440 && OutputShapes.ShapeOf(top) == "32:9"
            && top.DisplayValue("wide_ui") as string == "edges" && top.DisplayValue("mode") as string == "borderless",
            "Ultrawide Max DLSS Quality, fixed 2x, full textures, 5120x1440 32:9 borderless edges");
        Need(top.TitleSettings["reflection_rays"] as string == "medium" && top.TitleSettings["lighting_quality"] as string == "medium"
            && top.TitleSettings["shadow_alpha_shadow_quality"] as string == "high" && top.TitleSettings["directional_shadow_quality"] as string == "ultra"
            && top.TitleSettings["local_shadow_quality"] as string == "ultra"
            && top.TitleSettings["water_lighting"] as string == "medium" && top.Resolution == "2560x1440",
            "Ultrawide Max corrected Ultra title rows and 2560x1440 title resolution");
    }

    static readonly Tuple<string,Hardware,int,int,string,string>[] Pcs = {
        Tuple.Create("RTX 5080 16 GB, 4K",Pc("NVIDIA GeForce RTX 5080",0x10de,16,32),3840,2160,"dlss","2x"),
        Tuple.Create("RTX 4060 8 GB, 1080p",Pc("NVIDIA GeForce RTX 4060",0x10de,8,16,6),1920,1080,"dlss","off"),
        Tuple.Create("RX 6600 8 GB, 1440p",Pc("AMD Radeon RX 6600",0x1002,8,16),2560,1440,"fsr","off"),
        Tuple.Create("RTX 2060 6 GB, 1080p",Pc("NVIDIA GeForce RTX 2060",0x10de,6,16,6),1920,1080,"dlss","off"),
        Tuple.Create("Arc A770 16 GB, 1440p",Pc("Intel Arc A770",0x8086,16,32),2560,1440,"xess",(string)null) };

    static void OnEachPc(string dir) {
        foreach (var pc in Pcs) {
            string name = pc.Item1;
            var at = At(pc.Item2,pc.Item3,pc.Item4);
            Need(at.Tuned != null,name + ": settings are picked for it");
            foreach (var p in Everything) {
                var g = Again(With(p.Id,at),dir);
                Need(g.Refused.Count == 0,name + ", " + p.Id + ": read back whole (" + String.Join(",",g.Refused) + ")");
                Need(Is(g,at,p.Id),name + ", " + p.Id + ": in use once picked (" + Rows(State(g,at)) + ")");
                Need((g.Field(GraphicsPresets.Record) as Dictionary<string,object>).Get("id") as string == p.Id,name + ", " + p.Id + ": recorded");
            }
            Need(GraphicsPresets.StartsWith(at) == "quality" && Everything.Where(p => GraphicsPresets.NoteOf(p,at) != null).Select(p => p.Id).SequenceEqual(new[]{"quality"}),
                name + ": starts with Ultra, marked as this PC's");
            var first = GraphicsSettings.Defaults(); first.RecommendPicture(at.Tuned); first.SetRecommended(at.Tuned);
            Need(State(first,at).Preset.Id == "quality" && !State(first,at).Recorded,name + ": the first start counts from Ultra (" + Rows(State(first,at)) + ")");

            var console = With("console",at);
            Need(console.Upscaler == "off" && console.FrameGeneration == "off" && console.TextureDetail == 0 && console.Cap == 30 && console.MenuFrameRate == null
                && console.ConsoleRequest == "series-x" && console.TitleSettings.Count == 0 && console.DrawDistance == 100 && console.CrowdDensity == 100,
                name + ": Series X console picture");
            var seriesS = With("balanced",at);
            Need(seriesS.Upscaler == "off" && seriesS.FrameGeneration == "off" && seriesS.TextureDetail == 0 && seriesS.Cap == 30 && seriesS.MenuFrameRate == null
                && seriesS.ConsoleRequest == "series-s" && seriesS.TitleSettings.Count == 0 && seriesS.DrawDistance == 100 && seriesS.CrowdDensity == 100,
                name + ": Series S console picture");
            Need(seriesS.ConsoleRequest != console.ConsoleRequest,name + ": Series X and Series S ask for distinct console profiles");

            var ultra = With("quality",at);
            Need(ultra.Upscaler == "dlss" && ultra.DlssMode == "quality" && ultra.FrameGeneration == "2x" && ultra.Reflex == "boost" && ultra.RayTracingMode == "dxr"
                && ultra.TextureDetail == 0 && ultra.DrawDistance == 100 && ultra.CrowdDensity == 100 && ultra.TrafficDensity == 100,
                name + ": Ultra exact profile (" + ultra.Upscaler + " " + ultra.DlssMode + " " + ultra.FrameGeneration + " " + ultra.Reflex + ")");
            Need(Equals(ultra.Held("dlss_rr"),true) && ultra.Held("rr_reflections") as string == "raw" && ultra.Held("rt_tuning") as string == "raw"
                && ultra.Held("rr_raw_shadows") as string == "both" && ultra.Held("full_reflections") as string == "on",
                name + ": Ultra raw RR/reflections/shadows");
            var wide = With("ps5pro",at);
            Need(wide.Upscaler == "dlss" && wide.DlssMode == "quality" && wide.FrameGeneration == "2x" && wide.Cap == 30 && wide.TextureDetail == 0,
                name + ": Ultrawide DLSS Quality and fixed 2x");
            Need(Equals(wide.Held("dlss_rr"),true) && wide.Held("rr_reflections") as string == "raw" && wide.Held("rt_tuning") as string == "raw"
                && wide.Held("rr_raw_shadows") as string == "both" && wide.Held("full_reflections") as string == "on",
                name + ": Ultrawide raw RR/reflections/shadows");
            Need(wide.DisplayNumber("width") == 5120 && wide.DisplayNumber("height") == 1440 && OutputShapes.ShapeOf(wide) == "32:9"
                && wide.DisplayValue("wide_ui") as string == "edges" && wide.DisplayValue("mode") as string == "borderless",
                name + ": Ultrawide 32:9 borderless edges");
        }
        var none = new PresetPc { Lines = 1080 };
        foreach (string id in GraphicsPresets.First) Need(Is(With(id,none),none,id),"no card known, " + id + ": in use once picked (" + Rows(State(With(id,none),none)) + ")");
    }

    static void Counted(string dir) {
        var pc = At(Pcs[0].Item2,2560,1440);
        var g = With("ps5pro",pc);
        Action<string,int,Action,Action> custom = (what,count,change,back) => {
            change();
            var s = State(g,pc);
            Need(s.Custom == count > 0 && s.Preset.Id == "ps5pro" && s.Rows.Count == count,what + ": " + count + " (" + Rows(s) + ")");
            back();
            Need(Is(g,pc,"ps5pro"),what + " back: Ultrawide (" + Rows(State(g,pc)) + ")");
        };
        custom("the crowd at 50",1,delegate { g.CrowdDensity = 50; },delegate { g.CrowdDensity = 100; });
        custom("the reflections the game's own",1,delegate { g.SetTitleChoice("reflection_rays",null); },delegate { g.SetTitleChoice("reflection_rays","high"); });
        custom("a mode of the player's and its size, a row each",2,delegate { g.DlssMode = "custom"; g.RenderScale = 60; },delegate { g.DlssMode = "quality"; g.RenderScale = null; });
        custom("three rows",3,delegate { g.CrowdDensity = 50; g.TextureDetail = 2; g.SetTitleChoice("directional_shadow_quality","ultra"); },
            delegate { g.CrowdDensity = 100; g.TextureDetail = 0; g.SetTitleChoice("directional_shadow_quality","high"); });

        var free = With("balanced",pc);
        free.MenuFrameRate = "40"; free.Reflex = "boost"; free.SetTitleChoice("gamma","20"); free.SetAudio("volume",50);
        var fs = State(free,pc);
        Need(!fs.Custom && fs.Preset.Id == "balanced" && fs.Rows.Count == 0,
            "what no preset holds: the frame rate, the latency, the gamma, the sound (" + Rows(fs) + ")");

        g.CrowdDensity = 50; g.SetTitleChoice("gamma","20");
        g = Again(g,dir);
        Need(State(g,pc).Rows.SequenceEqual(new[]{"crowd_density"}),"saved and read back: still one (" + Rows(State(g,pc)) + ")");
        GraphicsPresets.Revert(g,Everything,pc);
        Need(Is(g,pc,"ps5pro") && g.CrowdDensity == 100 && g.TitleChoice("gamma",new[]{"20"}) == "20","Revert: the preset's rows, the others as the player has them");

        var older = GraphicsSettings.Defaults(); older.RecommendPicture(pc.Tuned);
        Need(older.Field(GraphicsPresets.Record) == null && State(older,pc).Preset.Id == "quality" && !State(older,pc).Recorded,
            "a file without a record: counted from Ultra (" + Rows(State(older,pc)) + ")");
        older.RayTracingMode = "console";
        Need(State(older,pc).Preset.Id == "quality","an older word for ray tracing on: still Ultra");
        older.SetField(GraphicsPresets.Record,new Dictionary<string,object> { {"id","performance"}, {"settings",new Dictionary<string,object>()} });
        Need(State(older,pc).Preset.Id == "quality","a record naming the removed Performance preset falls back to Ultra (" + Rows(State(older,pc)) + ")");
        GraphicsPresets.Revert(older,Everything,pc);
        Need(Is(older,pc,"quality"),"and Revert lands on Ultra (" + Rows(State(older,pc)) + ")");
    }

    static void Exact() {
        var pc = At(Pcs[0].Item2,3840,2160);
        var g = GraphicsSettings.Defaults();
        g.Upscaler = "fsr"; g.DlssMode = "dlaa"; g.DrawDistance = 200; g.CrowdDensity = 50; g.TextureDetail = 2; g.Reflex = "off";
        g.SetTitleChoice("directional_shadow_quality","ultra"); g.SetTitleChoice("reflection_rays","low");
        GraphicsPresets.Write(Of("quality"),g,pc);
        Need(g.Upscaler == "dlss" && g.DlssMode == "quality" && g.FrameGeneration == "2x" && g.Reflex == "boost" && g.TextureDetail == 0
            && g.DrawDistance == 100 && g.CrowdDensity == 100 && g.TrafficDensity == 100,"Ultra sets its exact approved values instead of keeping higher ones");
        Need(g.TitleChoice("directional_shadow_quality",new[]{"low","medium","high","ultra"}) == "ultra"
            && g.TitleChoice("local_shadow_quality",new[]{"low","medium","high","ultra"}) == "ultra"
            && g.TitleChoice("reflection_rays",new[]{"low","medium","high","ultra"}) == "medium"
            && g.TitleChoice("shadow_alpha_shadow_quality",new[]{"low","medium","high","ultra"}) == "high"
            && g.TitleChoice("water_lighting",new[]{"low","medium","high","ultra"}) == "medium","Ultra title rows are exact");
        Need(Is(g,pc,"quality"),"Ultra in use (" + Rows(State(g,pc)) + ")");

        var small = At(Pcs[1].Item2,1920,1080);
        g = GraphicsSettings.Defaults(); g.TextureDetail = 2; g.DlssMode = "dlaa";
        GraphicsPresets.Write(Of("quality"),g,small);
        Need(g.DlssMode == "quality" && g.TextureDetail == 0,"Ultra at 1080p on 8 GB: DLSS Quality and full textures, no automatic cut ("
            + g.DlssMode + " " + g.TextureDetail + ")");
        Need(g.DisplayNumber("width") == 2560 && g.DisplayNumber("height") == 1440,"Ultra keeps the approved 1440p display");
    }

    static void Left() {
        var pc = At(Pcs[0].Item2,2560,1440);
        var g = GraphicsSettings.Defaults(); g.SetTitleChoice("gamma","20");
        GraphicsPresets.Write(Of("ps5pro"),g,pc);
        Need(g.MenuFrameRate == "60" && g.Resolution == "2560x1440" && g.Held("title_settings.motion_blur_scale") as string == "1.5"
            && g.DisplayNumber("width") == 5120 && g.DisplayNumber("height") == 1440 && OutputShapes.ShapeOf(g) == "32:9","Ultrawide set");
        Need(g.DlssMode == "quality" && GraphicsPresets.Then(Of("quality"),g,pc).DlssMode == "quality","Ultra is told as it would be written, what Ultrawide had set given back first");
        var then = GraphicsPresets.Then(Of("quality"),g,pc);
        Need(then.TitleChoice("reflection_rays",new[]{"low","medium","high","ultra"}) == "medium" && then.DisplayNumber("width") == 2560
            && then.DisplayNumber("height") == 1440,"Ultra's own rows are told after Ultrawide's");
        g.DlssMode = "dlaa";
        GraphicsPresets.Write(Of("balanced"),g,pc);
        Need(Is(g,pc,"balanced") && g.ConsoleRequest == "series-s" && g.MenuFrameRate == null && g.Held("title_settings.motion_blur_scale") == null
            && g.Held("title_settings.global_illumination_quality") == null && g.Resolution == null && g.DisplayNumber("width") == null
            && g.DisplayNumber("height") == null,"left for Series S: what Ultrawide alone had set goes back (" + String.Join(",",g.TitleSettings.Select(x => x.Key + "=" + x.Value)) + ")");
        Need(g.TitleChoice("gamma",new[]{"20"}) == "20","what is no preset row stays (" + g.TitleChoice("gamma",new[]{"20"}) + ")");
        foreach (string id in new[]{"ps5pronative","quality","ps5pro","ultrawidemax"}) {
            var thenG = GraphicsSettings.Defaults(); thenG.ConsoleRequest = "series-s";
            GraphicsPresets.Write(Of("balanced"),thenG,pc);
            GraphicsPresets.Write(Of(id),thenG,pc);
            Need(thenG.ConsoleRequest == null && Is(thenG,pc,id),"Series S left for " + id + ": its console request goes back (" + thenG.ConsoleRequest + ")");
            thenG.Reflex = "boost"; GraphicsPresets.Write(Of("balanced"),thenG,pc);
            thenG.Reflex = "off"; GraphicsPresets.Write(Of("balanced"),thenG,pc);
            Need(thenG.Reflex == "off","Series S leaves the player's latency setting alone");
        }
        var few = GraphicsPresets.OwnOf(Presets.Import("{\"format\":\"coroq-preset\",\"version\":1,\"name\":\"Few\",\"settings\":{\"dlss_mode\":\"performance\"}}"));
        GraphicsPresets.Write(few,g,pc);
        Need(g.Upscaler == GraphicsSettings.Auto && g.Reflex == "on","a preset that names neither: the upscaler automatic, the latency setting on (" + g.Upscaler + ", " + g.Reflex + ")");
        var noted = With("quality",pc);
        noted.CrowdDensity = 50; noted.MenuFrameRate = "40"; noted.SetTitleChoice("gamma","20");
        GraphicsPresets.Revert(noted,Everything,pc);
        Need(noted.CrowdDensity == 100 && noted.MenuFrameRate == "60" && noted.TitleChoice("gamma",new[]{"20"}) == "20",
            "Revert puts back Ultra's rows and leaves what no preset holds (" + noted.MenuFrameRate + ")");
    }

    static void Memory(string dir) {
        var pc = At(Pcs[0].Item2,3840,2160);
        foreach (var p in Everything) {
            var g = GraphicsSettings.Defaults(); g.VramLimit = 12288;
            GraphicsPresets.Write(p,g,pc);
            Need(g.VramLimit == 12288,p.Id + ": the memory limit stays at 12288 (" + g.VramLimit + ")");
            GraphicsPresets.Write(Of("balanced"),g,pc);
            Need(g.VramLimit == 12288,p.Id + ", then Series S: it stays");
        }
        string home = Path.Combine(dir,"memory");
        var mine = GraphicsSettings.Defaults(); mine.VramLimit = 8192; mine.DlssMode = "balanced";
        var saved = Presets.Save(home,"Mine",mine.Written(),DateTime.UtcNow);
        Need(!saved.Settings.ContainsKey(Presets.OfThisPc) && !File.ReadAllText(saved.File).Contains(Presets.OfThisPc),"a saved preset does not carry it");
        Need(!Presets.Export(new Presets.Preset { Name = "Mine", Settings = mine.Written() }).Contains(Presets.OfThisPc),"a shared one neither");
        var theirs = Presets.Import("{\"format\":\"coroq-preset\",\"version\":1,\"name\":\"Theirs\",\"settings\":{\"vram_limit_mb\":6144,\"dlss_mode\":\"performance\"}}");
        var here = GraphicsSettings.Defaults(); here.VramLimit = 12288;
        GraphicsPresets.Write(GraphicsPresets.OwnOf(theirs),here,pc);
        Need(here.VramLimit == 12288 && here.DlssMode == "performance","an imported file with another limit: its mode taken, this PC's limit kept");
        Need(Convert.ToInt32(Presets.Applied(here.Written(),theirs,DateTime.UtcNow).Get(Presets.OfThisPc),CultureInfo.InvariantCulture) == 12288,"the same from the command line");
    }

    static void Mine(string dir) {
        var pc = At(Pcs[1].Item2,1920,1080);
        string home = Path.Combine(dir,"own");
        var g = With("quality",pc); g.CrowdDensity = 50; g.Resolution = "1280x720"; g.MenuFrameRate = "40"; g.SetTitleChoice("gamma","20"); g.SetAudio("volume",50);
        var mine = GraphicsPresets.OwnOf(Presets.Save(home,"Evening",g.Written(),DateTime.UtcNow));
        var list = Everything.Concat(new[]{mine}).ToList();
        GraphicsPresets.Keep(mine,g);
        var state = GraphicsPresets.State(g,list,pc);
        Need(!state.Custom && state.Preset.Name == "Evening" && state.Recorded,"saved: in use (" + Rows(state) + ")");
        var other = With("ps5pro",pc); other.SetTitleChoice("gamma","12"); other.SetTitleChoice("mirror_quality","low"); other.SetAudio("volume",80); other.VramLimit = 6144;
        GraphicsPresets.Write(mine,other,pc);
        state = GraphicsPresets.State(other,list,pc);
        Need(!state.Custom && state.Preset.Name == "Evening" && other.CrowdDensity == 50 && other.Resolution == "1280x720" && other.MenuFrameRate == "40","picked elsewhere: its values (" + Rows(state) + ")");
        Need(other.Held("title_settings.mirror_quality") == null,"a row it does not name goes back to its default");
        Need(other.VramLimit == 6144,"the memory limit stays");
        Need(other.Held("title_settings.gamma") as string == "12","the brightness of this screen stays (" + other.Held("title_settings.gamma") + ")");
        other.SetTitleChoice("gamma","16"); other.SetField("display",new Dictionary<string,object> { {"hdr","on"} });
        Need(GraphicsPresets.State(other,list,pc).Rows.Count == 0,"and is no change of the preset, nor its HDR (" + Rows(GraphicsPresets.State(other,list,pc)) + ")");
        other.MenuFrameRate = "60";
        state = GraphicsPresets.State(other,list,pc);
        Need(state.Custom && state.Rows.SequenceEqual(new[]{"frame_rate"}),"the frame rate is part of a player's preset (" + Rows(state) + ")");
        var gone = GraphicsPresets.State(other,Everything,pc);
        Need(!gone.Recorded && gone.Preset.Id == "quality","its file gone: counted from Ultra (" + Rows(gone) + ")");

        var plain = GraphicsSettings.FromText("{\"format\":\"coroq-graphics\",\"version\":1,\"dlss_mode\":\"balanced\"}");
        var bare = GraphicsPresets.OwnOf(Presets.Save(home,"Bare",GraphicsPresets.Kept(plain),DateTime.UtcNow));
        Need(Equals(bare.Settings.Get("upscaler"),"off") && Equals(bare.Settings.Get("reflex"),"off"),"a file with no upscaler and no latency setting, off for the game: saved as off");
        var upscaled = With("ps5pro",pc);
        GraphicsPresets.Write(bare,upscaled,pc);
        Need(upscaled.Upscaler == "off" && upscaled.Reflex == "off" && !GraphicsPresets.State(upscaled,new List<GraphicsPreset>{bare},pc).Custom,"and off once picked (" + upscaled.Upscaler + ", " + upscaled.Reflex + ")");
        upscaled.Upscaler = "fsr"; GraphicsPresets.Revert(upscaled,new List<GraphicsPreset>{bare},pc);
        Need(upscaled.Upscaler == "off","and after Revert (" + upscaled.Upscaler + ")");
    }

    static void DefaultWords(string dir) {
        var pc = At(Pcs[0].Item2,2560,1440);
        Again(With("quality",pc),dir);
        string file = GraphicsSettings.PathIn(dir), text = File.ReadAllText(file);
        var settings = Files.Json.Deserialize<Dictionary<string,object>>(text);
        var words = (Dictionary<string,object>)settings["title_settings"];
        words["gamma"] = "default"; words["mirror_quality"] = null; words["motion_blur"] = " Default ";
        File.WriteAllText(file,Files.Json.Serialize(settings));
        var g = GraphicsSettings.Load(dir);
        Need(!g.TitleSettings.ContainsKey("gamma") && !g.TitleSettings.ContainsKey("mirror_quality") && !g.TitleSettings.ContainsKey("motion_blur") && g.Refused.Count == 0,
            "\"default\" or nothing written by the game's menu: the setting is not set (" + String.Join(",",g.TitleSettings.Select(x => x.Key + "=" + x.Value)) + ")");
        Need(Is(g,pc,"quality"),"and it is no change of the preset (" + Rows(State(g,pc)) + ")");
        g.SetTitleChoice("gamma","20"); g.Save(dir,"launcher");
        Need(GraphicsSettings.Load(dir).Held("title_settings.gamma") as string == "20","chosen after that: written");
        g = GraphicsSettings.Load(dir); g.SetTitleChoice("gamma",null); g.Save(dir,"launcher");
        Need(GraphicsSettings.Load(dir).Held("title_settings.gamma") == null,"and put back: gone");
    }

    static void TopCard(string dir) {
        var pc = At(Pc("NVIDIA GeForce RTX 5090",0x10de,32,64),3840,2160);
        Need(GraphicsPresets.List(null,pc).Select(p => p.Id).SequenceEqual(Ids),"only the six presets on an RTX 5090 too (" + String.Join(",",GraphicsPresets.List(null,pc).Select(p => p.Id)) + ")");
        foreach (string gone in Gone) Need(GraphicsPresets.Find(gone) == null,gone + " is no longer offered, even on an RTX 5090");
        foreach (string id in new[]{"COROQ_PRESET_5090","COROQ_PRESET_PS5PRO","COROQ_PRESET_PS5PRONATIVE","COROQ_PRESET_ULTRAWIDEMAX"}) {
            string was = Environment.GetEnvironmentVariable(id);
            try {
                Environment.SetEnvironmentVariable(id,"0");
                var left = GraphicsPresets.List(null,pc);
                if (id == "COROQ_PRESET_PS5PRO")
                    Need(left.Count == Ids.Length - 1 && left.All(p => p.Switch != id) && left.All(p => p.Id != "ps5pro") && left.Any(p => p.Id == "ps5pronative") && left.Any(p => p.Id == "ultrawidemax"),id + "=0: Ultrawide alone not offered");
                else if (id == "COROQ_PRESET_PS5PRONATIVE")
                    Need(left.Count == Ids.Length - 1 && left.All(p => p.Switch != id) && left.All(p => p.Id != "ps5pronative") && left.Any(p => p.Id == "ps5pro"),id + "=0: PS5 Pro alone not offered");
                else if (id == "COROQ_PRESET_ULTRAWIDEMAX")
                    Need(left.Count == Ids.Length - 1 && left.All(p => p.Switch != id) && left.All(p => p.Id != "ultrawidemax") && left.Any(p => p.Id == "ps5pro"),id + "=0: Ultrawide Max alone not offered");
                else
                    Need(left.Count == Ids.Length && left.Select(p => p.Id).SequenceEqual(Ids),id + "=0: no 5090 preset to hide");
            } finally { Environment.SetEnvironmentVariable(id,was); }
        }
        var rtx = Pc("NVIDIA GeForce RTX 5080",0x10de,16,64).Preferred;
        Need(Shell.NvRebarFor(rtx,null,null) && Shell.NvRebarFor(rtx,"on",null),"the driver profile's Resizable BAR on by default with Resizable BAR");
        Need(!Shell.NvRebarFor(rtx,"off",null) && !Shell.NvRebarFor(rtx,null,"0") && Shell.NvRebarFor(rtx,"off","1"),"the switch and its variable turn it off or on");
        rtx.cpu_visible = 256L << 20;
        Need(!Shell.NvRebarFor(rtx,null,null),"not where the card's window is small");
        Need(!Shell.NvRebarFor(Pc("AMD Radeon RX 9070 XT",0x1002,16,64).Preferred,null,null) && !Shell.NvRebarFor(null,null,null),"NVIDIA only");
    }

    static void SixGigabytes() {
        Func<string,int,long,PresetPc> pc = (name,vendor,gib) => At(Pc(name,vendor,gib,16),1920,1080);
        var six = new[]{ pc("NVIDIA GeForce RTX 2060",0x10de,6), pc("NVIDIA GeForce GTX 1660",0x10de,6), pc("AMD Radeon RX 5600 XT",0x1002,6), pc("Intel(R) Arc(TM) A380 Graphics",0x8086,6) };
        var larger = new[]{ pc("NVIDIA GeForce RTX 3050",0x10de,8), pc("AMD Radeon RX 6600",0x1002,8), pc("NVIDIA GeForce RTX 3060",0x10de,12), new PresetPc { Lines = 1080 } };
        string was = Environment.GetEnvironmentVariable(Tuning.SixGbSwitch);
        try {
            Environment.SetEnvironmentVariable(Tuning.SixGbSwitch,null);
            foreach (var at in six) {
                string name = at.Card.name;
                Need(GraphicsPresets.StartsWith(at) == "quality" && Everything.Where(p => GraphicsPresets.NoteOf(p,at) != null).Select(p => p.Id).SequenceEqual(new[]{"quality"}),
                    name + ": starts with Ultra, marked as this PC's");
                Need(at.Tuned.SixGb && at.Tuned.DlssMode == "performance" && at.Tuned.TextureDetail == 2 && at.Tuned.Console == "series-s",
                    name + ": the recommended block still suits a 6 GB card (" + at.Tuned.DlssMode + ")");
                var ultra = With("quality",at);
                Need(ultra.Upscaler == "dlss" && ultra.DlssMode == "quality" && ultra.FrameGeneration == "2x" && ultra.TextureDetail == 0,
                    name + ": Ultra keeps the approved profile and full textures, with no automatic cut");
                var small = With("balanced",at);
                Need(small.ConsoleRequest == "series-s" && small.Upscaler == "off" && small.TextureDetail == 0 && small.TitleSettings.Count == 0,
                    name + ": Series S asks for its console profile with no title rows");
            }
            foreach (var at in larger)
                Need(GraphicsPresets.StartsWith(at) == "quality" && Everything.Where(p => GraphicsPresets.NoteOf(p,at) != null).Select(p => p.Id).SequenceEqual(new[]{"quality"}),
                    (at.Card == null ? "no card known" : at.Card.name) + ": Ultra");
            foreach (string code in Locale.Codes) {
                string words = new Locale(code,code).T("setupSixGb","6 GB",GameMenu.Tr(code,GraphicsPresets.Find(GraphicsPresets.StartsWith(larger[0])).Label));
                Need(!String.IsNullOrWhiteSpace(GameMenu.Text(code,GraphicsPresets.NoteOf(Of("quality"),larger[0]))) && words.Contains("6 GB")
                    && words.Contains(GameMenu.Tr(code,"preset.ultra")) && !words.Contains(GameMenu.Choice("performance",code)),code + ": the 6 GB words name Ultra, not Performance (" + words + ")");
            }
            Environment.SetEnvironmentVariable(Tuning.SixGbSwitch,"0");
            foreach (var at in six) {
                var old = pc(at.Card.name,at.Card.vendor,6);
                Need(GraphicsPresets.StartsWith(old) == "quality" && !old.Tuned.SixGb,at.Card.name + ", " + Tuning.SixGbSwitch + "=0: still Ultra");
            }
        } finally { Environment.SetEnvironmentVariable(Tuning.SixGbSwitch,was); }
    }

    static List<GraphicsPreset> Listed(GraphicsSettings g,List<GraphicsPreset> list,PresetPc pc) { return GraphicsPresets.WithCustom(g,list,pc); }
    static bool Back(GraphicsSettings g,List<GraphicsPreset> list,PresetPc pc) {
        var kept = Listed(g,list,pc).FirstOrDefault(p => p.Id == GraphicsPresets.Custom);
        if (kept != null) GraphicsPresets.Pick(kept,g,list,pc);
        return kept != null;
    }
    static string Unlike(GraphicsSettings a,GraphicsSettings b) {
        var keys = MenuMap.Keys.Concat(GameMenu.Settings.Where(s => GameMenu.InTitle(s.Key)).Select(s => MenuMap.TitlePrefix + s.Key));
        return String.Join(", ",keys.Where(k => !GraphicsSettings.SameValue(a.Held(k),b.Held(k))).Select(k => k + " " + a.Held(k) + "/" + b.Held(k)));
    }
    static void Before(string dir) {
        foreach (string code in Locale.Codes) foreach (string key in new[]{"label","note","help"})
            Need(!String.IsNullOrWhiteSpace(GameMenu.Text(code,(string)((Dictionary<string,object>)((Dictionary<string,object>)MenuMap.Contract["presets"])["custom"])[key])),code + ": the words of the settings kept, " + key);
        foreach (var on in Pcs) {
            string name = on.Item1;
            var pc = At(on.Item2,on.Item3,on.Item4);
            var list = GraphicsPresets.List(new[]{ new Presets.Preset { Name = "Eyes", Settings = new Dictionary<string,object> { {"first_person",true}, {"audio",new Dictionary<string,object> { {"volume",40}, {"device","another"} }} } } },pc);
            var player = With("quality",pc);
            player.CrowdDensity = 50; player.Resolution = "2560x1440"; player.MenuFrameRate = "40"; player.SetTitleChoice("water_simulation_quality","low"); player.SetTitleChoice("gamma","20"); player.VramLimit = 6144;
            var counted = GraphicsPresets.State(player,list,pc);
            Need(counted.Custom && !Listed(player,list,pc).Any(p => p.Id == GraphicsPresets.Custom),name + ": Custom, nothing kept before a pick");
            foreach (var one in list) foreach (var other in list) {
                string where = name + ", " + one.Id + one.Name + " then " + other.Id + other.Name;
                var g = GraphicsSettings.Of(player.Written());
                GraphicsPresets.Pick(one,g,list,pc);
                g = Again(g,dir);
                GraphicsPresets.Pick(other,g,list,pc);
                var there = Listed(g,list,pc);
                Need(there.FindIndex(p => p.Id == GraphicsPresets.Custom) == list.Count(p => !p.Own) && there.Count == list.Count + 1,where + ": offered between the built-in ones and the player's own");
                Need(Back(g,list,pc),where + ": put back");
                g = Again(g,dir);
                var state = GraphicsPresets.State(g,list,pc);
                Need(Unlike(player,g).Length == 0,where + ": every setting as before (" + Unlike(player,g) + ")");
                Need(state.Preset.Id == "quality" && state.Rows.OrderBy(r => r).SequenceEqual(counted.Rows.OrderBy(r => r)) && g.Field(GraphicsPresets.Custom) == null,where + ": Custom again, from the same preset (" + Rows(state) + ")");
            }
        }
        var at = At(Pcs[0].Item2,3840,2160);
        var swapped = With("quality",at); swapped.CrowdDensity = 50;
        GraphicsPresets.Pick(Of("console"),swapped,Everything,at); swapped.DrawDistance = 200;
        var second = GraphicsSettings.Of(swapped.Written());
        Need(Back(swapped,Everything,at) && swapped.CrowdDensity == 50 && State(swapped,at).Preset.Id == "quality","changed again since: the first settings back");
        Need(Back(swapped,Everything,at) && Unlike(second,swapped).Length == 0 && State(swapped,at).Preset.Id == "console","and the second ones, which had changed places with them (" + Unlike(second,swapped) + ")");
        GraphicsPresets.Revert(swapped,Everything,at);
        Need(Is(swapped,at,"console") && swapped.CrowdDensity != 50 && Listed(swapped,Everything,at).Any(p => p.Id == GraphicsPresets.Custom),"Revert leaves them in the list");
        var plain = With("quality",at);
        GraphicsPresets.Pick(Of("console"),plain,Everything,at);
        Need(plain.Field(GraphicsPresets.Custom) == null,"a preset left as it was picked: nothing to keep");
        string was = Environment.GetEnvironmentVariable(GraphicsPresets.CustomSwitch);
        try {
            Environment.SetEnvironmentVariable(GraphicsPresets.CustomSwitch,"0");
            Need(!Listed(swapped,Everything,at).Any(p => p.Id == GraphicsPresets.Custom),GraphicsPresets.CustomSwitch + "=0: not offered");
            plain.CrowdDensity = 50; GraphicsPresets.Pick(Of("quality"),plain,Everything,at);
            Need(plain.Field(GraphicsPresets.Custom) == null,"nor kept");
        } finally { Environment.SetEnvironmentVariable(GraphicsPresets.CustomSwitch,was); }
        foreach (object damaged in new object[]{"quality",new Dictionary<string,object>(),new Dictionary<string,object> { {"settings",new ArrayList()} },new Dictionary<string,object> { {"settings",new Dictionary<string,object> { {"language","fr"} }} }}) {
            plain.SetField(GraphicsPresets.Custom,damaged);
            Need(!Listed(plain,Everything,at).Any(p => p.Id == GraphicsPresets.Custom),"a damaged block offers nothing: " + Files.Json.Serialize(damaged));
        }
    }

    static void Integrated() {
        foreach (var chip in new[]{Tuple.Create("AMD Radeon 780M Graphics",0x1002,421L),Tuple.Create("Intel(R) Arc(TM) 140V GPU (16GB)",0x8086,128L)}) {
            var h = Pc(chip.Item1,chip.Item2,0,32);
            h.Preferred.vram = chip.Item3 << 20; h.Preferred.cpu_visible = h.Preferred.vram; h.Preferred.uma = true;
            var at = At(h,2560,1440);
            string said = chip.Item1 + ": " + at.CardGiB + " GB, " + at.Tuned.Tier + ", textures " + at.Tuned.TextureDetail;
            Need(at.CardGiB == 1 && at.Tuned.Tier == "below" && at.Tuned.Console == "series-s" && at.Tuned.TextureDetail == 2,said);
            Need(With("quality",at).TextureDetail == 0 && With("balanced",at).TextureDetail == 0,said + ": Ultra and Series S keep full textures");
            Need(With("balanced",new PresetPc { Hardware = h, Lines = 1440 }).TextureDetail == 0,said + ": without the recommended block too");
            Need(FrameGen.For(h.Preferred,true,"below").Warnings("2x",null).Any(w => w[0] == "fgWarnVram8"),said + ": frame generation takes memory");
        }
        var caps = FrameGen.From(Files.Json.Deserialize<Dictionary<string,object>>("{\"format\":\"coroq-capabilities\",\"card\":{\"tier\":\"amd\",\"video_memory_mb\":421}}"));
        Need(caps.VideoMemoryGiB == 1 && FrameGen.From(Files.Json.Deserialize<Dictionary<string,object>>("{\"card\":{\"video_memory_mb\":15977}}")).VideoMemoryGiB == 16,
            "a chip's 421 MB, as the engine gives them: " + caps.VideoMemoryGiB + " GB");
    }

    static void CardMemory() {
        Func<long,FrameGen> card = gib => FrameGen.For(new Gpu { name = "NVIDIA GeForce RTX 4060", vendor = 0x10de, vram = gib << 30 },true,gib <= 8 ? "low" : "high");
        Func<List<string[]>,string,int> count = (list,key) => list.Count(w => w[0] == key);
        Need(count(card(8).Warnings("2x",null),"fgWarnVram8") == 1 && card(8).Warnings("2x",null)[0][0] == "fgLowBaseVram","8 GB, x2: the card's memory, after the base's line");
        Need(count(card(6).Warnings("3x","fsr"),"fgWarnVram8") == 1,"6 GB, x3: the card's memory");
        Need(count(card(12).Warnings("2x",null),"fgWarnVram8") == 0 && card(8).Warnings("off",null).Count == 0,"12 GB, or off: no line");
        var six = card(8).Warnings("6x",null);
        Need(count(six,"fgWarnMemory") + count(six,"fgWarnVram8") == 1,"8 GB, x6: the memory said once");
        var fromEngine = FrameGen.From(Files.Json.Deserialize<Dictionary<string,object>>("{\"format\":\"coroq-capabilities\",\"card\":{\"tier\":\"rtx40\",\"video_memory_mb\":8192}}"));
        Need(count(fromEngine.Warnings("2x",null),"fgWarnVram8") == 1,"after a game on 8 GB: the card's memory");
    }
}

internal sealed partial class Shell {
    internal static void GraphicsPresetsWindowChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("graphicsPresets (window): " + what); };
        Action<Button> click = b => b.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
        foreach (string code in Locale.Codes) {
            var shell = SettingsWindow(home,code);
            shell.displays = new List<Display> { new Display { Device = "display", Name = "16:9", Width = 1920, Height = 1080, NativeWidth = 1920, NativeHeight = 1080, Primary = true } };
            need(shell.PresetDisplayWarning(GraphicsPresets.Find("ultrawidemax"),GraphicsSettings.Defaults()) == shell.M("preset.wideWarning"),code + ": Ultrawide Max warns on a non-32:9 display");
            need(shell.PresetDisplayWarning(GraphicsPresets.Find("ps5pro"),GraphicsSettings.Defaults()) == null,code + ": existing Ultrawide has no new display warning");
            need(shell.PresetDisplayWarning(GraphicsPresets.Find("ps5pronative"),GraphicsSettings.Defaults()) == null,code + ": PS5 Pro has no display warning");
            need(shell.PresetDisplayWarning(GraphicsPresets.Find("quality"),GraphicsSettings.Defaults()) == null,code + ": Ultra has no display warning");
            shell.displays = new List<Display> { new Display { Device = "display", Name = "32:9", Width = 5120, Height = 1440, NativeWidth = 5120, NativeHeight = 1440, Primary = true } };
            need(shell.PresetDisplayWarning(GraphicsPresets.Find("ultrawidemax"),GraphicsSettings.Defaults()) == null,code + ": no warning on a 32:9 display");
            shell.displays = new List<Display> { new Display { Device = "display", Name = "16:9", Width = 1920, Height = 1080, NativeWidth = 1920, NativeHeight = 1080, Primary = true } };
            Func<StackPanel> list = () => {
                shell.settingPage = MenuMap.Quick; shell.RenderPage(false);
                click(Logical(shell.pane.Rows[MenuMap.Preset].View.Host).OfType<Button>().First());
                return Logical(shell.TopLayer.Face).OfType<StackPanel>().First(p => System.Windows.Automation.AutomationProperties.GetName(p) == shell.M("preset.name"));
            };
            var names = LogicalTexts(list());
            shell.CloseTop();
            need(names.Contains(shell.M("preset.wideWarning")),code + ": the picker warns of a non-32:9 display for the 32:9 presets");
            foreach (string id in new[]{"balanced","console","ps5pronative","quality","ps5pro","ultrawidemax"}) need(names.Contains(shell.M(GraphicsPresets.Find(id).Label)),code + ": " + id + " in the list (" + String.Join(" | ",names) + ")");
            need(!names.Contains(shell.M("choice.performance")) && !names.Any(n => n.Contains("5090")) && names.Contains(shell.M("preset.ps5pro")),code + ": Performance and 5090 are gone, PS5 Pro is in (" + String.Join(" | ",names) + ")");
            need(shell.PresetFiles().All(p => names.Contains(p.Name)) && names.All(n => !n.Contains("{") && !n.StartsWith("preset.",StringComparison.Ordinal)),code + ": the player's own after them, every line whole");
            need(names.Contains(shell.T("presetSaveAs")) && names.Last() == shell.T("presetImport"),code + ": save and import at the foot");
            foreach (string id in GraphicsPresets.First) {
                shell.PickPreset(shell.current,GraphicsPresets.Find(id));
                need(shell.PresetName(shell.current) == shell.M(GraphicsPresets.Find(id).Label) && shell.PresetLine(shell.current).Length > 0 && !shell.PresetLine(shell.current).Contains("{"),
                    code + ": " + id + " in use, with its line (" + shell.PresetName(shell.current) + ", " + shell.PresetLine(shell.current) + ")");
            }
            shell.RowPick("crowd_density",shell.RowNow("crowd_density").Labels[0]);
            need(shell.PresetName(shell.current) == shell.M("preset.custom") && shell.PresetLine(shell.current) == GameMenu.Format(shell.M("preset.changed.one"),shell.M("preset.ultrawidemax")),
                code + ": one change, from Ultrawide Max (" + shell.PresetLine(shell.current) + ")");
            shell.RowPick("texture_detail",shell.RowNow("texture_detail").Labels[shell.RowNow("texture_detail").At == 0 ? 1 : 0]);
            need(shell.PresetLine(shell.current) == GameMenu.Format(shell.M("preset.changed"),shell.M("preset.ultrawidemax"),"2"),code + ": two (" + shell.PresetLine(shell.current) + ")");
            string was = shell.PresetLine(shell.current), said = shell.M("preset.custom") + ", " + shell.M("preset.custom.note") + ", ";
            Func<Button> kept = () => Logical(list()).OfType<Button>().FirstOrDefault(b => System.Windows.Automation.AutomationProperties.GetName(b).StartsWith(said,StringComparison.Ordinal));
            shell.PickPreset(shell.current,GraphicsPresets.Find("quality"));
            var back = kept();
            need(back != null && !System.Windows.Automation.AutomationProperties.GetName(back).Contains("{"),code + ": the settings from before Quality in the list, with their line");
            click(back);
            need(shell.PresetName(shell.current) == shell.M("preset.custom") && shell.PresetLine(shell.current) == was,code + ": picked, they are back (" + shell.PresetLine(shell.current) + ")");

            string setupHome = Path.Combine(home,"setup-warn-" + code);
            Directory.CreateDirectory(setupHome);
            var setupShell = new Shell(setupHome,new Preferences { language = code },false);
            try {
                setupShell.hardware = Hardware.Sample();
                setupShell.Draw();
                setupShell.OpenSetup();
                string warning = setupShell.M("preset.wideWarning");
                foreach (bool wide in new[]{ false, true }) {
                    setupShell.displays = new List<Display> { wide
                        ? new Display { Device = "display", Name = "32:9", Width = 5120, Height = 1440, NativeWidth = 5120, NativeHeight = 1440, Primary = true }
                        : new Display { Device = "display", Name = "16:9", Width = 1920, Height = 1080, NativeWidth = 1920, NativeHeight = 1080, Primary = true } };
                    setupShell.Step(SetupIndex("look"));
                    var choices = LogicalAll<RadioButton>(setupShell.stage).Where(r => !(r.Content is string && ((string)r.Content == setupShell.T("pictureLookConsole") || (string)r.Content == setupShell.T("pictureLookPc")))).ToList();
                    need(choices.Count == 6,code + (wide ? " 32:9" : " 16:9") + ": six setup look choices (" + choices.Count + ")");
                    var seen = new List<string>();
                    foreach (var radio in choices) {
                        var texts = LogicalTexts(radio).ToList();
                        string label = texts.Count > 0 ? texts[0] : "";
                        string whole = System.Windows.Automation.AutomationProperties.GetName(radio);
                        bool warned = texts.Contains(warning) || whole.Contains(warning);
                        seen.Add(label);
                        if (wide) need(!warned,code + " 32:9: no setup look warning (" + String.Join(" | ",texts) + ")");
                        else if (label == setupShell.M("preset.ultrawidemax"))
                            need(warned && texts.Contains(warning) && whole.Contains(warning),code + ": Ultrawide Max warns in setup look (" + String.Join(" | ",texts) + ")");
                        else need(!warned,code + ": only Ultrawide Max warns in setup look (" + String.Join(" | ",texts) + ")");
                    }
                    need(seen.SequenceEqual(GraphicsPresets.First.Select(id => setupShell.PresetTitle(GraphicsPresets.Find(id)))),
                        code + ": six curated presets in setup look in the curated order (" + String.Join(" | ",seen) + ")");
                    var on = choices.Where(r => r.IsChecked == true).ToList();
                    need(on.Count == 1 && LogicalTexts(on[0]).FirstOrDefault() == setupShell.PresetTitle(GraphicsPresets.Find(setupShell.FirstPreset)),
                        code + ": the recommended preset for this PC is the default choice in setup look");
                    string lookNote = GraphicsPresets.NoteOf(GraphicsPresets.Find(setupShell.FirstPreset),setupShell.PcFor(GraphicsSettings.Load(setupShell.home)));
                    need(lookNote != null && System.Windows.Automation.AutomationProperties.GetName(on[0]).Contains(setupShell.M(lookNote)),code + ": the default setup look choice carries its recommendation note");
                    string lookText = setupShell.T("setupLookText");
                    need(GraphicsPresets.First.All(id => lookText.Contains(setupShell.PresetTitle(GraphicsPresets.Find(id))))
                        && !lookText.Contains("Performance") && !lookText.Contains("{") && !setupShell.T("setupLookTitle").Contains("{") && !setupShell.T("setupLookPlayed").Contains("{"),
                        code + ": setup look names all six curated presets and keeps placeholders clean (" + lookText + ")");
                }
            } finally { setupShell.Close(); }
        }
        foreach (string code in Locale.Codes) {
            string onboardedHome = Directory.CreateDirectory(Path.Combine(home,"onboarded-look-" + code)).FullName;
            var onboardedPrefs = new Preferences { onboarded = true, language = code, data = Path.Combine(home,"onboarded-data-" + code), cache = Path.Combine(home,"onboarded-cache-" + code) };
            var onboardedShell = new Shell(onboardedHome,onboardedPrefs,false) { hardware = Hardware.Sample() };
            try {
                onboardedShell.Draw();
                var keptGame = new GameEntry { path = Path.Combine(onboardedHome,"kept.exe"), console = "series-x" };
                onboardedShell.prefs.library.Add(keptGame);
                string keptDir = onboardedShell.TitleHome(keptGame);
                var sharedG = GraphicsSettings.Load(onboardedHome); sharedG.DrawDistance = 66; sharedG.Save(onboardedHome,"player");
                var keptG = GraphicsSettings.Load(keptDir); keptG.DrawDistance = 77; keptG.Save(keptDir,"player");
                var keptPreset = Presets.Save(onboardedHome,"Onboarded Keep",GraphicsPresets.Kept(keptG),DateTime.UtcNow);
                onboardedShell.Persist(); onboardedShell.SettingsSaved.GetAwaiter().GetResult();
                string sharedBefore = File.ReadAllText(GraphicsSettings.PathIn(onboardedHome));
                string keptBefore = File.ReadAllText(GraphicsSettings.PathIn(keptDir));
                string presetBefore = File.ReadAllText(keptPreset.File);
                var prefsBefore = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(Path.Combine(onboardedHome,"settings")));
                onboardedShell.OpenSetup();
                onboardedShell.Step(SetupIndex("look"));
                var onboardedTexts = LogicalTexts(onboardedShell.stage).ToList();
                string onboardedText = onboardedShell.T("setupLookOnboarded");
                need(onboardedTexts.Contains(onboardedText) && !onboardedTexts.Contains(onboardedShell.T("setupLookText")) && !onboardedTexts.Contains(onboardedShell.T("setupLookPlayed")),
                    code + ": an onboarded profile's setup look explains that only new games get the choice (" + String.Join(" | ",onboardedTexts.Where(t => t.Length > 40)) + ")");
                need(onboardedText.Length > 0 && !onboardedText.Contains("{") && onboardedText != onboardedShell.T("setupLookText") && onboardedText != onboardedShell.T("setupLookPlayed"),
                    code + ": the onboarded setup look copy differs from first-run copy and keeps placeholders clean (" + onboardedText + ")");
                need(LogicalAll<RadioButton>(onboardedShell.stage).Count(r => !(r.Content is string && ((string)r.Content == onboardedShell.T("pictureLookConsole") || (string)r.Content == onboardedShell.T("pictureLookPc")))) == GraphicsPresets.First.Length,code + ": an onboarded profile sees the same six setup look choices");
                onboardedShell.ChooseFirstPreset(GraphicsPresets.Ps5ProNative);
                onboardedShell.SettingsSaved.GetAwaiter().GetResult();
                need(onboardedShell.prefs.firstPreset == GraphicsPresets.Ps5ProNative && Preferences.Load(onboardedHome).firstPreset == GraphicsPresets.Ps5ProNative,
                    code + ": an onboarded profile's pick is kept for new games");
                need(File.ReadAllText(GraphicsSettings.PathIn(onboardedHome)) == sharedBefore,code + ": an onboarded profile's shared settings stay untouched by setup look");
                need(File.ReadAllText(GraphicsSettings.PathIn(keptDir)) == keptBefore,code + ": an onboarded profile's existing game settings stay untouched by setup look");
                need(File.ReadAllText(keptPreset.File) == presetBefore,code + ": an onboarded profile's saved preset stays untouched by setup look");
                var prefsAfter = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(Path.Combine(onboardedHome,"settings")));
                need(prefsAfter.ContainsKey("firstPreset") && (string)prefsAfter["firstPreset"] == GraphicsPresets.Ps5ProNative,code + ": the onboarded profile's settings store the picked preset");
                prefsBefore.Remove("firstPreset"); prefsAfter.Remove("firstPreset");
                need(Files.Json.Serialize(prefsBefore) == Files.Json.Serialize(prefsAfter),code + ": an onboarded setup look choice changes only the first preset in the preferences");
            } finally { onboardedShell.Close(); }
        }
        string pickParent = Path.Combine(home,"first-run-picker"); Directory.CreateDirectory(pickParent);
        string pickerHome = Directory.CreateDirectory(Path.Combine(pickParent,"fresh")).FullName;
        var pickPrefs = new Preferences { language = "en", data = Path.Combine(pickParent,"data"), cache = Path.Combine(pickParent,"cache") };
        var picker = new Shell(pickerHome,pickPrefs,false) { hardware = Hardware.Sample() };
        try {
            picker.Draw();
            var freshGame = new GameEntry { path = Path.Combine(pickParent,"fresh.exe"), console = "series-x" };
            string freshDir = picker.TitleHome(freshGame);
            picker.prefs.library.Add(freshGame);
            var played = new GameEntry { path = Path.Combine(pickParent,"played.exe"), console = "series-x", lastPlayed = DateTime.UtcNow.Ticks };
            picker.prefs.library.Add(played);
            string playedDir = picker.TitleHome(played);
            var playedG = GraphicsSettings.Load(playedDir); playedG.DrawDistance = 60; playedG.Save(playedDir,"launcher");
            string playedBefore = File.ReadAllText(GraphicsSettings.PathIn(playedDir));
            var custom = new GameEntry { path = Path.Combine(pickParent,"custom.exe"), console = "series-x" };
            picker.prefs.library.Add(custom);
            string customDir = picker.TitleHome(custom);
            var customG = GraphicsSettings.Load(customDir); customG.DrawDistance = 70; customG.Save(customDir,"launcher");
            string customBefore = File.ReadAllText(GraphicsSettings.PathIn(customDir));
            var minePreset = Presets.Save(pickerHome,"My Evenings",GraphicsPresets.Kept(GraphicsSettings.Load(customDir)),DateTime.UtcNow);
            picker.Persist();
            need(!picker.prefs.onboarded && picker.prefs.firstPreset == null,"a fresh first-run profile starts not onboarded with no first preset chosen");
            picker.ChooseFirstPreset(GraphicsPresets.Ps5ProNative);
            picker.SettingsSaved.GetAwaiter().GetResult();
            need(picker.prefs.firstPreset == GraphicsPresets.Ps5ProNative && Preferences.Load(pickerHome).firstPreset == GraphicsPresets.Ps5ProNative,
                "choosing a curated preset stores it for new games");
            foreach (string where in new[]{ pickerHome, freshDir }) {
                var g = GraphicsSettings.Load(where);
                var state = GraphicsPresets.State(g,GraphicsPresets.BuiltIn,picker.PcFor(g));
                need(File.Exists(GraphicsSettings.PathIn(where)) && !state.Custom && !state.Preset.Own && state.Preset.Id == GraphicsPresets.Ps5ProNative,
                    "fresh first-run home gets the chosen curated preset " + where + " (" + state.Preset.Id + " " + String.Join(",",state.Rows) + ")");
            }
            need(File.ReadAllText(GraphicsSettings.PathIn(playedDir)) == playedBefore,"a played game home is not rewritten by the first-run preset picker");
            need(File.ReadAllText(GraphicsSettings.PathIn(customDir)) == customBefore,"an unplayed game with custom settings is not rewritten by the first-run preset picker");
            need(Presets.List(pickerHome).Any(p => p.Name == minePreset.Name),"a user preset file is kept by the first-run preset picker");
        } finally { picker.Close(); }
        string oldHome = Directory.CreateDirectory(Path.Combine(pickParent,"existing")).FullName;
        var oldPrefs = new Preferences { onboarded = true, language = "en", data = Path.Combine(pickParent,"old-data"), cache = Path.Combine(pickParent,"old-cache") };
        var existingShell = new Shell(oldHome,oldPrefs,false) { hardware = Hardware.Sample() };
        try {
            existingShell.Draw();
            var oldGame = new GameEntry { path = Path.Combine(pickParent,"existing.exe"), console = "series-x" };
            existingShell.prefs.library.Add(oldGame); existingShell.Persist();
            string oldGameDir = existingShell.TitleHome(oldGame);
            var oldG = GraphicsSettings.Load(oldGameDir); oldG.DrawDistance = 80; oldG.Save(oldGameDir,"launcher");
            var userPreset = Presets.Save(oldHome,"Existing Evening",GraphicsPresets.Kept(oldG),DateTime.UtcNow);
            string oldGameBefore = File.ReadAllText(GraphicsSettings.PathIn(oldGameDir));
            string oldSharedBefore = File.Exists(GraphicsSettings.PathIn(oldHome)) ? File.ReadAllText(GraphicsSettings.PathIn(oldHome)) : null;
            existingShell.ChooseFirstPreset(GraphicsPresets.Balanced);
            existingShell.SettingsSaved.GetAwaiter().GetResult();
            need(existingShell.prefs.firstPreset == GraphicsPresets.Balanced && Preferences.Load(oldHome).firstPreset == GraphicsPresets.Balanced,
                "an existing user's pick is kept for new games");
            need(File.ReadAllText(GraphicsSettings.PathIn(oldGameDir)) == oldGameBefore,"an existing user's game settings are untouched by choosing a first preset");
            string oldSharedAfter = File.Exists(GraphicsSettings.PathIn(oldHome)) ? File.ReadAllText(GraphicsSettings.PathIn(oldHome)) : null;
            need(oldSharedAfter == oldSharedBefore,"an existing user's shared settings are untouched by choosing a first preset");
            need(Presets.List(oldHome).Any(p => p.Name == userPreset.Name),"an existing user's saved presets are kept");
            string damagedHome = Directory.CreateDirectory(Path.Combine(pickParent,"damaged-record")).FullName;
            var damagedG = GraphicsSettings.Defaults(); damagedG.SetField(GraphicsPresets.Record,new Dictionary<string,object>()); damagedG.Save(damagedHome,"player");
            need(!existingShell.SafeFirstPresetHome(damagedHome),"a damaged graphics record without an id falls through safely instead of being rewritten");
        } finally { existingShell.Close(); }
        var from = new Dictionary<string,object> { {"upscaler","fsr"}, {GraphicsPresets.Record,new Dictionary<string,object> { {"name","Evening"}, {"settings",new Dictionary<string,object>()} }} };
        var renamed = PresetRenamed(from,"evening","Night"); var gone = PresetRenamed(from,"Evening",null);
        need(((Dictionary<string,object>)renamed[GraphicsPresets.Record])["name"] as string == "Night" && renamed["upscaler"] as string == "fsr" && !gone.ContainsKey(GraphicsPresets.Record)
            && ((Dictionary<string,object>)from[GraphicsPresets.Record])["name"] as string == "Evening" && PresetRenamed(from,"Other",null) == null && PresetRenamed(null,"Evening",null) == null,"a preset renamed or deleted: its name follows, also in the settings kept");
        Console.WriteLine("graphicsPresets (window): the list with its lines in " + Locale.Codes.Length + " languages, a pick said on the picker, Custom with its count, and its settings back from the list after a preset; first-run setup look offers the six curated presets in order, recommends and defaults the one for this PC, writes the chosen preset only to fresh/unplayed untouched homes and keeps played/custom/user-preset and existing onboarded profiles untouched; onboarded setup look uses the new-games-only guidance in " + Locale.Codes.Length + " languages and changes only the first preset, and a damaged record without an id falls through safely");
    }
}
}
