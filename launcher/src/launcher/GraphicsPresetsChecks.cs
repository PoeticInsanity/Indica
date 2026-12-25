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
    static readonly string[] Ids = {"console","balanced","quality","performance","fps","ps5pro","5090-dlaa","5090-quality"};
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("graphicsPresets: " + what); }
    internal static Hardware Pc(string name,int vendor,long vram,long ram,int cores = 8) {
        var gpu = new Gpu { name = name, vendor = vendor, vram = vram * G, fl12 = true, uma = false, sm66 = true, mesh = true, bindless = true,
            root11 = true, upload_heap = true, dxr = 11, probed = true, cpu_visible = vram * G };
        return new Hardware { gpus = new[]{ gpu }, physical = cores, logical = cores * 2, ram = ram * G, available_ram = ram * G / 2, Build = "26100" };
    }
    static PresetPc At(Hardware h,int width,int height) {
        var t = Tuning.For(h,true,true);
        if (t != null) t.FitOutput(width,height);
        return new PresetPc { Tuned = t, Hardware = h, Lines = height };
    }
    static GraphicsPreset Of(string id) { return GraphicsPresets.Find(id); }
    static GraphicsSettings With(string id,PresetPc pc) {
        var g = GraphicsSettings.Defaults();
        GraphicsPresets.Write(Of(id),g,pc);
        return g;
    }
    static List<GraphicsPreset> Everything { get { return GraphicsPresets.BuiltIn; } }
    static PresetState State(GraphicsSettings g,PresetPc pc) { return GraphicsPresets.State(g,Everything,pc); }
    static string Rows(PresetState s) { return s.Preset.Id + s.Preset.Name + ": " + String.Join(",",s.Rows); }
    static bool Is(GraphicsSettings g,PresetPc pc,string id) { var s = State(g,pc); return !s.Custom && s.Preset.Id == id; }
    static GraphicsSettings Again(GraphicsSettings g,string dir) {
        File.Delete(GraphicsSettings.PathIn(dir));
        g.Save(dir,"launcher");
        return GraphicsSettings.Load(dir);
    }

    internal static void Run(string root) {
        string dir = Path.Combine(root,"graphics-presets"); Directory.CreateDirectory(dir);
        Table();
        OnEachPc(dir);
        Counted(dir);
        Raised();
        Left();
        Memory(dir);
        Mine(dir);
        DefaultWords(dir);
        TopCard(dir);
        CardMemory();
        Integrated();
        SixGigabytes();
        Before(dir);
        Console.WriteLine("graphicsPresets: the shared table's " + Ids.Length + " presets, every value one the settings take, texts in " + Locale.Codes.Length + " languages, no frame rate but Console's and PS5 Pro's;"
            + " on five PCs each preset in use once picked, saved and read back; Custom counted by row, Revert, what a preset leaves alone; a finer value kept by Quality;"
            + " a preset left takes back what it had set; the memory limit never written; the player's own presets; the two of an RTX 5090; the lines for 8 GB; an integrated chip read as a small card;"
            + " Performance where a game starts on a card of 6 GB, Balanced on the others; the settings a preset takes the place of kept in the list and put back whole");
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
        Need(GraphicsPresets.First.SequenceEqual(Ids.Take(4)),"the four of a first start");
        foreach (var p in Everything) {
            foreach (string code in Locale.Codes) foreach (string key in new[]{p.Label,p.Line,p.Plain,p.Help}.Where(k => k != null))
                Need(!String.IsNullOrWhiteSpace(GameMenu.Text(code,key)),code + ": " + p.Id + ", " + key);
            foreach (var block in new[]{p.Settings}.Concat(p.Cases.Select(c => c.Value))) {
                var plain = block.Where(x => x.Value != null && !Equals(x.Value,GraphicsPresets.Card)).ToDictionary(x => x.Key,x => x.Value);
                foreach (var pair in plain) {
                    string row = MenuMap.RowOf(pair.Key);
                    var s = pair.Key.StartsWith(MenuMap.TitlePrefix,StringComparison.Ordinal) ? GameMenu.Find(row) : null;
                    bool ok = s != null ? s.Choices.Contains(pair.Value as string) : MenuMap.Keys.Contains(pair.Key) && Presets.Refused(Alone(pair.Key,pair.Value)) == null;
                    Need(ok,p.Id + ": " + pair.Key + " = " + Files.Json.Serialize(pair.Value) + " is a value of the settings");
                }
                Need(!block.ContainsKey(Presets.OfThisPc),p.Id + ": no memory limit");
                bool rate = block.ContainsKey("frame_rate_cap") || block.ContainsKey(MenuMap.TitlePrefix + "frame_rate");
                Need(!rate || p.Id == "console" || p.Id == "ps5pro",p.Id + ": no frame rate");
                Need(block.Keys.All(k => (!k.StartsWith("display.",StringComparison.Ordinal) || p.Id.StartsWith("5090-",StringComparison.Ordinal)) && !k.StartsWith("audio.",StringComparison.Ordinal) && k != "language" && k != "console_request"),
                    p.Id + ": neither the screen (but for the ones made for a 4K screen), the sound nor the language");
            }
        }
        Need(Everything.Where(p => p.Console != null).Select(p => p.Id).SequenceEqual(new[]{"ps5pro"}) && Of("ps5pro").Console == "series-x","PS5 Pro alone asks for a console");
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
            var balanced = With("balanced",at);
            var first = GraphicsSettings.Defaults(); first.RecommendPicture(at.Tuned); first.SetRecommended(at.Tuned);
            Need(balanced.Upscaler == at.Tuned.Upscaler && balanced.DlssMode == at.Tuned.DlssMode && balanced.TextureDetail == at.Tuned.TextureDetail && balanced.FrameGeneration == at.Tuned.FrameGeneration,
                name + ": Balanced is what was picked for this PC");
            Need(Is(first,at,"balanced"),name + ": the first start's settings are Balanced (" + Rows(State(first,at)) + ")");

            var performance = With("performance",at);
            Need(performance.Upscaler == pc.Item5 && performance.DlssMode == "performance",name + ": " + pc.Item5 + " in Performance (" + performance.Upscaler + " " + performance.DlssMode + ")");
            if (pc.Item6 != null) Need(performance.FrameGeneration == pc.Item6,name + ": frame generation " + performance.FrameGeneration + ", not " + pc.Item6);
            if (at.CardGiB <= 8) Need(performance.FrameGeneration == "off",name + ": no frame generation on 8 GB");
            Need(performance.DrawDistance == 80 && performance.CrowdDensity == 70 && performance.TrafficDensity == 70,name + ": a lighter world");
            Need(performance.Held("title_settings.directional_shadow_quality") as string == "medium" && performance.Held("title_settings.local_shadow_quality") as string == "low"
                && performance.Held("title_settings.reflection_quality") as string == "low",name + ": lighter shadows and reflections");
            Need(performance.TextureDetail == balanced.TextureDetail,name + ": the textures this card holds");
            Need((performance.Field("recommended") as Dictionary<string,object>).Get("dlss_mode") as string == at.Tuned.DlssMode,name + ": the block of this PC kept beside it");

            var fps = With(GraphicsPresets.Fps,at);
            Need(fps.Upscaler == performance.Upscaler && fps.DlssMode == "performance" && fps.FrameGeneration == "off" && fps.TextureDetail == balanced.TextureDetail,
                name + ": FPS first renders as small as Performance and generates nothing (" + fps.Upscaler + " " + fps.DlssMode + ", " + fps.FrameGeneration + ")");
            Need(fps.DrawDistance < performance.DrawDistance && fps.CrowdDensity < performance.CrowdDensity && fps.TrafficDensity < performance.TrafficDensity,name + ": FPS first, a lighter world than Performance's");
            Need(fps.RayTracingMode == (at.CardGiB < 7 ? balanced.RayTracingMode : "off"),name + ": FPS first, ray tracing " + fps.RayTracingMode);

            var quality = With("quality",at);
            Need(quality.DlssMode == (pc.Item4 <= 1080 ? "dlaa" : "quality") && quality.FrameGeneration == "off" && quality.TextureDetail == (at.CardGiB < 10 ? at.Tuned.TextureDetail : 0),
                name + ": Quality (" + quality.DlssMode + " " + quality.FrameGeneration + " " + quality.TextureDetail + ")");
            var console = With("console",at);
            Need(console.Upscaler == "off" && console.FrameGeneration == "off" && console.MenuFrameRate == null | console.MenuFrameRate == "30" && console.TextureDetail == 0,name + ": the console's picture");
        }
        Need(Of("performance").Settings.Where(x => x.Key.StartsWith(MenuMap.TitlePrefix,StringComparison.Ordinal)).All(x => Equals(Of(GraphicsPresets.Fps).Settings.Get(x.Key),x.Value)),"FPS first: the shadows and reflections of Performance");
        Need(!Of(GraphicsPresets.Fps).Settings.ContainsKey("reflex"),"FPS first leaves the latency setting");
        var none = new PresetPc { Lines = 1080 };
        foreach (string id in GraphicsPresets.First) Need(Is(With(id,none),none,id),"no card known, " + id + ": in use once picked");
    }

    static void Counted(string dir) {
        var pc = At(Pcs[0].Item2,2560,1440);
        var g = With("performance",pc);
        Action<string,int,Action,Action> custom = (what,count,change,back) => {
            change();
            var s = State(g,pc);
            Need(s.Custom == count > 0 && s.Preset.Id == "performance" && s.Rows.Count == count,what + ": " + count + " (" + Rows(s) + ")");
            back();
            Need(Is(g,pc,"performance"),what + " back: Performance (" + Rows(State(g,pc)) + ")");
        };
        custom("the crowd at 100",1,delegate { g.CrowdDensity = 100; },delegate { g.CrowdDensity = 70; });
        custom("the reflections the game's own",1,delegate { g.SetTitleChoice("reflection_quality",null); },delegate { g.SetTitleChoice("reflection_quality","low"); });
        custom("a mode of the player's and its size, a row each",2,delegate { g.DlssMode = "custom"; g.RenderScale = 60; },delegate { g.DlssMode = "performance"; g.RenderScale = null; });
        custom("three rows",3,delegate { g.CrowdDensity = 100; g.TextureDetail = 2; g.SetTitleChoice("directional_shadow_quality","ultra"); },
            delegate { g.CrowdDensity = 70; g.TextureDetail = pc.Tuned.TextureDetail; g.SetTitleChoice("directional_shadow_quality","medium"); });
        custom("what no preset holds: the frame rate, the latency, the brightness, the sound",0,delegate { g.MenuFrameRate = "40"; g.Reflex = "boost"; g.SetTitleChoice("gamma","20"); g.SetAudio("volume",50); },
            delegate { g.MenuFrameRate = null; g.Reflex = "on"; g.SetTitleChoice("gamma",null); g.SetAudio("volume",null); });
        custom("the upscaler left to the card, the same one",0,delegate { g.Upscaler = GraphicsSettings.Auto; },delegate { g.Upscaler = "dlss"; });
        custom("no upscaler, its mode left as it is",1,delegate { g.Upscaler = "off"; },delegate { g.Upscaler = "dlss"; });

        g.CrowdDensity = 100; g.MenuFrameRate = "40"; g.SetTitleChoice("gamma","20");
        g = Again(g,dir);
        Need(State(g,pc).Rows.SequenceEqual(new[]{"crowd_density"}),"saved and read back: still one (" + Rows(State(g,pc)) + ")");
        GraphicsPresets.Revert(g,Everything,pc);
        Need(Is(g,pc,"performance") && g.CrowdDensity == 70 && g.MenuFrameRate == "40" && g.TitleChoice("gamma",new[]{"20"}) == "20","Revert: the preset's rows, the others as the player has them");

        var older = GraphicsSettings.Defaults(); older.RecommendPicture(pc.Tuned);
        Need(older.Field(GraphicsPresets.Record) == null && Is(older,pc,"balanced"),"a file without a record: the preset that would change nothing");
        older.RayTracingMode = "console";
        Need(Is(older,pc,"balanced"),"an older word for ray tracing on: no change (" + Rows(State(older,pc)) + ")");
        older.RayTracingMode = "dxr";
        older.CrowdDensity = 50; older.DrawDistance = 60;
        var counted = State(older,pc);
        Need(counted.Custom && counted.Preset.Id == "balanced" && !counted.Recorded && counted.Rows.Count == 2,"none would: Custom, from Balanced (" + Rows(counted) + ")");
        GraphicsPresets.Revert(older,Everything,pc);
        Need(Is(older,pc,"balanced"),"and back to it");
        older.SetField(GraphicsPresets.Record,new Dictionary<string,object> { {"id","of-a-later-version"}, {"settings",new Dictionary<string,object>()} });
        Need(Is(older,pc,"balanced"),"a record of a preset that is not offered: read as none");
    }

    static void Raised() {
        var pc = At(Pcs[0].Item2,3840,2160);
        var g = GraphicsSettings.Defaults();
        g.Upscaler = "dlss"; g.DlssMode = "dlaa"; g.DrawDistance = 200; g.SetTitleChoice("directional_shadow_quality","ultra"); g.SetTitleChoice("reflection_quality","low"); g.CrowdDensity = 50;
        GraphicsPresets.Write(Of("quality"),g,pc);
        Need(g.DlssMode == "dlaa" && g.DrawDistance == 200 && g.TitleChoice("directional_shadow_quality",new[]{"ultra"}) == "ultra","Quality keeps what is finer already");
        Need(g.CrowdDensity == 100 && g.TitleChoice("reflection_quality",new[]{"high"}) == "high" && Is(g,pc,"quality"),"and raises the rest (" + Rows(State(g,pc)) + ")");
        g.DlssMode = "custom"; g.RenderScale = 80;
        GraphicsPresets.Write(Of("quality"),g,pc);
        Need(g.DlssMode == "custom" && g.RenderScale == 80,"a size of 80 % above Quality's: kept");
        foreach (int share in new[]{50,67}) {
            g.DlssMode = "custom"; g.RenderScale = share;
            GraphicsPresets.Write(Of("quality"),g,pc);
            Need(g.DlssMode == "quality","one of " + share + " %: Quality itself");
        }

        var small = At(Pcs[1].Item2,1920,1080);
        g = GraphicsSettings.Defaults(); g.TextureDetail = 0;
        GraphicsPresets.Write(Of("quality"),g,small);
        Need(small.Tuned.TextureDetail == 1 && g.TextureDetail == 0,"8 GB, full textures the player chose: kept");
        g = GraphicsSettings.Defaults(); g.TextureDetail = 2;
        GraphicsPresets.Write(Of("quality"),g,small);
        Need(g.TextureDetail == 1,"8 GB, the lightest textures: raised to what the card holds (" + g.TextureDetail + ")");
    }

    static void Left() {
        var pc = At(Pcs[0].Item2,2560,1440);
        var g = GraphicsSettings.Defaults(); g.SetTitleChoice("gamma","20");
        GraphicsPresets.Write(Of("ps5pro"),g,pc);
        Need(g.MenuFrameRate == "60" && g.Resolution == "2560x1440" && g.Held("title_settings.motion_blur_scale") as string == "1.5","PS5 Pro set");
        Need(g.DlssMode == "dlaa" && GraphicsPresets.Then(Of("quality"),g,pc).DlssMode == "quality","Quality is told as it would be written, what PS5 Pro had set given back first (" + GraphicsPresets.Then(Of("quality"),g,pc).DlssMode + ")");
        g.SetTitleChoice("texture_streaming_quality","ultra");
        GraphicsPresets.Write(Of("balanced"),g,pc);
        Need(Is(g,pc,"balanced") && g.MenuFrameRate != "60" && g.Held("title_settings.motion_blur_scale") == null && g.Held("title_settings.global_illumination_quality") == null && g.Resolution != "2560x1440",
            "left for Balanced: what PS5 Pro alone had set goes back (" + String.Join(",",g.TitleSettings.Select(x => x.Key + "=" + x.Value)) + ")");
        Need(g.Held("title_settings.texture_streaming_quality") as string == "ultra" && g.TitleChoice("gamma",new[]{"20"}) == "20","what the player had changed stays");
        foreach (string id in new[]{"quality","performance"}) {
            var then = GraphicsSettings.Defaults(); then.Reflex = "off";
            GraphicsPresets.Write(Of("balanced"),then,pc);
            GraphicsPresets.Write(Of(id),then,pc);
            Need(then.Reflex == "on" && Is(then,pc,id),"Balanced left for " + id + ": the latency setting back to its default, on (" + then.Reflex + ")");
            then.Reflex = "boost"; GraphicsPresets.Write(Of("balanced"),then,pc); then.Reflex = "boost"; GraphicsPresets.Write(Of(id),then,pc);
            Need(then.Reflex == "boost",id + ": the latency setting chosen since stays");
        }
        foreach (string id in new[]{"balanced","quality","performance"}) {
            var traced = With(id,pc);
            GraphicsPresets.Pick(Of(GraphicsPresets.Fps),traced,Everything,pc);
            Need(traced.RayTracingMode == "off" && Is(traced,pc,GraphicsPresets.Fps),id + " left for FPS first: ray tracing off (" + traced.RayTracingMode + ")");
            GraphicsPresets.Pick(Of(id),traced,Everything,pc);
            Need(GraphicsSettings.RayTracingInEffect(traced.RayTracingMode) == "dxr" && Is(traced,pc,id),"FPS first left for " + id + ": ray tracing back on (" + traced.RayTracingMode + ")");
        }
        var few = GraphicsPresets.OwnOf(Presets.Import("{\"format\":\"coroq-preset\",\"version\":1,\"name\":\"Few\",\"settings\":{\"dlss_mode\":\"performance\"}}"));
        GraphicsPresets.Write(few,g,pc);
        Need(g.Upscaler == GraphicsSettings.Auto && g.Reflex == "on","a preset that names neither: the upscaler automatic, the latency setting on (" + g.Upscaler + ", " + g.Reflex + ")");
        var noted = With("quality",pc);
        ((Dictionary<string,object>)((Dictionary<string,object>)noted.Field(GraphicsPresets.Record))["settings"])["reflex"] = "on";
        noted.CrowdDensity = 50; noted.Reflex = "boost";
        GraphicsPresets.Revert(noted,Everything,pc);
        Need(noted.CrowdDensity == 100 && noted.Reflex == "boost","Revert leaves a setting the preset does not hold, even one its record names (" + noted.Reflex + ")");
    }

    static void Memory(string dir) {
        var pc = At(Pcs[0].Item2,3840,2160);
        foreach (var p in Everything) {
            var g = GraphicsSettings.Defaults(); g.VramLimit = 12288;
            GraphicsPresets.Write(p,g,pc);
            Need(g.VramLimit == 12288,p.Id + ": the memory limit stays at 12288 (" + g.VramLimit + ")");
            GraphicsPresets.Write(Of("balanced"),g,pc);
            Need(g.VramLimit == 12288,p.Id + ", then Balanced: it stays");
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
        var g = With("quality",pc); g.CrowdDensity = 50; g.Resolution = "2560x1440"; g.MenuFrameRate = "40"; g.SetTitleChoice("gamma","20"); g.SetAudio("volume",50);
        var mine = GraphicsPresets.OwnOf(Presets.Save(home,"Evening",g.Written(),DateTime.UtcNow));
        var list = Everything.Concat(new[]{mine}).ToList();
        GraphicsPresets.Keep(mine,g);
        var state = GraphicsPresets.State(g,list,pc);
        Need(!state.Custom && state.Preset.Name == "Evening" && state.Recorded,"saved: in use (" + Rows(state) + ")");
        var other = With("performance",pc); other.SetTitleChoice("gamma","12"); other.SetTitleChoice("water_quality","low"); other.SetAudio("volume",80); other.VramLimit = 6144;
        GraphicsPresets.Write(mine,other,pc);
        state = GraphicsPresets.State(other,list,pc);
        Need(!state.Custom && state.Preset.Name == "Evening" && other.CrowdDensity == 50 && other.Resolution == "2560x1440" && other.MenuFrameRate == "40","picked elsewhere: its values (" + Rows(state) + ")");
        Need(other.Held("title_settings.water_quality") == null,"a row it does not name goes back to its default");
        Need(other.VramLimit == 6144,"the memory limit stays");
        Need(other.Held("title_settings.gamma") as string == "12","the brightness of this screen stays (" + other.Held("title_settings.gamma") + ")");
        other.SetTitleChoice("gamma","16"); other.SetField("display",new Dictionary<string,object> { {"hdr","on"} });
        Need(GraphicsPresets.State(other,list,pc).Rows.Count == 0,"and is no change of the preset, nor its HDR (" + Rows(GraphicsPresets.State(other,list,pc)) + ")");
        other.MenuFrameRate = "60";
        state = GraphicsPresets.State(other,list,pc);
        Need(state.Custom && state.Rows.SequenceEqual(new[]{"frame_rate"}),"the frame rate is part of a player's preset (" + Rows(state) + ")");
        var gone = GraphicsPresets.State(other,Everything,pc);
        Need(!gone.Recorded && gone.Preset.Id == "balanced","its file gone: counted from Balanced");

        var plain = GraphicsSettings.FromText("{\"format\":\"coroq-graphics\",\"version\":1,\"dlss_mode\":\"balanced\"}");
        var bare = GraphicsPresets.OwnOf(Presets.Save(home,"Bare",GraphicsPresets.Kept(plain),DateTime.UtcNow));
        Need(Equals(bare.Settings.Get("upscaler"),"off") && Equals(bare.Settings.Get("reflex"),"off"),"a file with no upscaler and no latency setting, off for the game: saved as off");
        var upscaled = With("performance",pc);
        GraphicsPresets.Write(bare,upscaled,pc);
        Need(upscaled.Upscaler == "off" && upscaled.Reflex == "off" && !GraphicsPresets.State(upscaled,new List<GraphicsPreset>{bare},pc).Custom,"and off once picked (" + upscaled.Upscaler + ", " + upscaled.Reflex + ")");
        upscaled.Upscaler = "fsr"; GraphicsPresets.Revert(upscaled,new List<GraphicsPreset>{bare},pc);
        Need(upscaled.Upscaler == "off","and after Revert (" + upscaled.Upscaler + ")");
    }

    static void DefaultWords(string dir) {
        var pc = At(Pcs[0].Item2,2560,1440);
        Again(With("performance",pc),dir);
        string file = GraphicsSettings.PathIn(dir), text = File.ReadAllText(file);
        var settings = Files.Json.Deserialize<Dictionary<string,object>>(text);
        var words = (Dictionary<string,object>)settings["title_settings"];
        words["gamma"] = "default"; words["water_quality"] = null; words["texture_streaming_quality"] = " Default ";
        File.WriteAllText(file,Files.Json.Serialize(settings));
        var g = GraphicsSettings.Load(dir);
        Need(!g.TitleSettings.ContainsKey("gamma") && !g.TitleSettings.ContainsKey("water_quality") && !g.TitleSettings.ContainsKey("texture_streaming_quality") && g.Refused.Count == 0,
            "\"default\" or nothing written by the game's menu: the setting is not set (" + String.Join(",",g.TitleSettings.Select(x => x.Key + "=" + x.Value)) + ")");
        Need(Is(g,pc,"performance"),"and it is no change of the preset (" + Rows(State(g,pc)) + ")");
        g.SetTitleChoice("gamma","20"); g.Save(dir,"launcher");
        Need(GraphicsSettings.Load(dir).Held("title_settings.gamma") as string == "20","chosen after that: written");
        g = GraphicsSettings.Load(dir); g.SetTitleChoice("gamma",null); g.Save(dir,"launcher");
        Need(GraphicsSettings.Load(dir).Held("title_settings.gamma") == null,"and put back: gone");
    }

    static void TopCard(string dir) {
        Func<string,long,bool> offered = (name,vram) => new[]{"5090-dlaa","5090-quality"}.All(id => GraphicsPresets.Offered(Of(id),new PresetPc { Hardware = Pc(name,0x10de,vram,64) }));
        Need(offered("NVIDIA GeForce RTX 5090",32),"a desktop RTX 5090 with 32 GB");
        Need(offered("NVIDIA GeForce RTX 5090 D",0),"a 5090 whose memory is not known, by its name");
        Need(!offered("NVIDIA GeForce RTX 5090 D v2",24) && !offered("NVIDIA GeForce RTX 5090 Laptop GPU",24) && !offered("NVIDIA GeForce RTX 5080",16)
            && !GraphicsPresets.Offered(Of("5090-dlaa"),new PresetPc()),"not the 24 GB one, a laptop's, a 5080, nor without a card");
        foreach (string id in new[]{"COROQ_PRESET_5090","COROQ_PRESET_PS5PRO"}) {
            string was = Environment.GetEnvironmentVariable(id);
            try {
                Environment.SetEnvironmentVariable(id,"0");
                var left = GraphicsPresets.List(null,new PresetPc { Hardware = Pc("NVIDIA GeForce RTX 5090",0x10de,32,64) });
                Need(left.All(p => p.Switch != id) && left.Count < Ids.Length,id + "=0: not offered");
            } finally { Environment.SetEnvironmentVariable(id,was); }
        }
        var pc = At(Pc("NVIDIA GeForce RTX 5090",0x10de,32,64),3840,2160);
        var dlaa = GraphicsSettings.Nested(Of("5090-dlaa").Settings); var quality = GraphicsSettings.Nested(Of("5090-quality").Settings);
        Need(((Dictionary<string,object>)dlaa["title_settings"]).Count >= 78,"every setting of the title named (" + ((Dictionary<string,object>)dlaa["title_settings"]).Count + ")");
        Need(Equals(dlaa["dlss_mode"],"dlaa") && Equals(quality["dlss_mode"],"quality") && Equals(dlaa["dlss_rr"],true),"DLAA and Quality, Ray Reconstruction on");
        dlaa.Remove("dlss_mode"); quality.Remove("dlss_mode");
        Need(Files.Json.Serialize(dlaa) == Files.Json.Serialize(quality),"the two differ in the DLSS mode alone");
        var g = GraphicsSettings.Defaults(); g.SetTitleChoice("gamma","20"); g.ConsoleRequest = "series-s";
        GraphicsPresets.Write(Of("5090-dlaa"),g,pc);
        g = Again(g,dir);
        Need(Is(g,pc,"5090-dlaa") && g.ConsoleRequest == "series-s","in use once picked, the console asked kept (" + Rows(State(g,pc)) + ")");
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
                Need(GraphicsPresets.StartsWith(at) == "performance" && Everything.Where(p => GraphicsPresets.NoteOf(p,at) != null).Select(p => p.Id).SequenceEqual(new[]{"performance"}),name + ": starts with Performance, marked as this PC's");
                Need(at.Tuned.SixGb && at.Tuned.DlssMode == "performance" && at.Tuned.TextureDetail == 2 && at.Tuned.Console == "series-s",name + ": Series S, Performance, textures two levels down (" + at.Tuned.DlssMode + ")");
                var plain = With("performance",at); plain.SetField(GraphicsPresets.Record,null); plain.CrowdDensity = 100;
                var counted = State(plain,at);
                Need(counted.Custom && counted.Preset.Id == "performance" && counted.Rows.Count == 1,name + ": Custom counts from Performance (" + Rows(counted) + ")");
                GraphicsPresets.Revert(plain,Everything,at);
                Need(Is(plain,at,"performance"),name + ": and goes back to it");
            }
            foreach (var at in larger)
                Need(GraphicsPresets.StartsWith(at) == "balanced" && (at.Tuned == null || !at.Tuned.SixGb) && Everything.Where(p => GraphicsPresets.NoteOf(p,at) != null).Select(p => p.Id).SequenceEqual(new[]{"balanced"}),
                    (at.Card == null ? "no card known" : at.Card.name) + ": Balanced");
            foreach (string code in Locale.Codes)
                Need(!String.IsNullOrWhiteSpace(GameMenu.Text(code,GraphicsPresets.NoteOf(Of("balanced"),larger[0]))) && new Locale(code,code).T("setupSixGb","6 GB","x").Contains("6 GB"),code + ": the words of it");
            Environment.SetEnvironmentVariable(Tuning.SixGbSwitch,"0");
            foreach (var at in six) {
                var old = pc(at.Card.name,at.Card.vendor,6);
                Need(GraphicsPresets.StartsWith(old) == "balanced" && !old.Tuned.SixGb && old.Tuned.DlssMode == "quality",at.Card.name + ", " + Tuning.SixGbSwitch + "=0: Balanced, in Quality at 1080p");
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
            player.CrowdDensity = 50; player.Resolution = "2560x1440"; player.MenuFrameRate = "40"; player.SetTitleChoice("water_quality","low"); player.SetTitleChoice("gamma","20"); player.VramLimit = 6144;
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
        GraphicsPresets.Pick(Of("performance"),swapped,Everything,at); swapped.DrawDistance = 200;
        var second = GraphicsSettings.Of(swapped.Written());
        Need(Back(swapped,Everything,at) && swapped.CrowdDensity == 50 && State(swapped,at).Preset.Id == "quality","changed again since: the first settings back");
        Need(Back(swapped,Everything,at) && Unlike(second,swapped).Length == 0 && State(swapped,at).Preset.Id == "performance","and the second ones, which had changed places with them (" + Unlike(second,swapped) + ")");
        GraphicsPresets.Revert(swapped,Everything,at);
        Need(Is(swapped,at,"performance") && swapped.CrowdDensity != 50 && Listed(swapped,Everything,at).Any(p => p.Id == GraphicsPresets.Custom),"Revert leaves them in the list");
        var plain = With("quality",at);
        GraphicsPresets.Pick(Of("performance"),plain,Everything,at);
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
            Need(With("quality",at).TextureDetail == 2 && With("balanced",at).TextureDetail == 2,said + ": Quality keeps the textures it holds");
            Need(With("balanced",new PresetPc { Hardware = h, Lines = 1440 }).TextureDetail == 2,said + ": without the recommended block too");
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
            Func<StackPanel> list = () => {
                shell.settingPage = MenuMap.Quick; shell.RenderPage(false);
                click(Logical(shell.pane.Rows[MenuMap.Preset].View.Host).OfType<Button>().First());
                return Logical(shell.TopLayer.Face).OfType<StackPanel>().First(p => System.Windows.Automation.AutomationProperties.GetName(p) == shell.M("preset.name"));
            };
            var names = LogicalTexts(list());
            shell.CloseTop();
            foreach (string id in new[]{"console","balanced","quality","performance","fps","ps5pro"}) need(names.Contains(shell.M(GraphicsPresets.Find(id).Label)),code + ": " + id + " in the list (" + String.Join(" | ",names) + ")");
            need(shell.PresetFiles().All(p => names.Contains(p.Name)) && names.All(n => !n.Contains("{") && !n.StartsWith("preset.",StringComparison.Ordinal)),code + ": the player's own after them, every line whole");
            need(names.Contains(shell.T("presetSaveAs")) && names.Last() == shell.T("presetImport"),code + ": save and import at the foot");
            foreach (string id in GraphicsPresets.First) {
                shell.PickPreset(shell.current,GraphicsPresets.Find(id));
                need(shell.PresetName(shell.current) == shell.M(GraphicsPresets.Find(id).Label) && shell.PresetLine(shell.current).Length > 0 && !shell.PresetLine(shell.current).Contains("{"),
                    code + ": " + id + " in use, with its line (" + shell.PresetName(shell.current) + ", " + shell.PresetLine(shell.current) + ")");
            }
            var first = shell.GraphicsFor(shell.current).Written();
            shell.PickPreset(shell.current,GraphicsPresets.Find(GraphicsPresets.Fps));
            need(shell.PresetName(shell.current) == shell.M("preset.fps") && shell.GraphicsFor(shell.current).RayTracingMode == "off" && shell.PresetUndoOffered(shell.current),
                code + ": FPS first picked, ray tracing off (" + shell.PresetName(shell.current) + ", " + shell.GraphicsFor(shell.current).RayTracingMode + ")");
            shell.UndoPreset(shell.current);
            need(Files.Json.Serialize(shell.GraphicsFor(shell.current).Written()) == Files.Json.Serialize(first),code + ": Undo, every setting as before it, ray tracing too");
            foreach (var card in new[]{Tuple.Create("NVIDIA GeForce RTX 5080",16,true,"preset.fps.line","DLSS"),Tuple.Create("NVIDIA GeForce RTX 2060",6,true,"preset.fps.line.plain","DLSS"),Tuple.Create("NVIDIA GeForce GTX 1080",8,false,"preset.fps.line.plain","FSR")}) {
                var on = new PresetPc { Hardware = GraphicsPresetsChecks.Pc(card.Item1,0x10de,card.Item2,16), Lines = 1080, Dxr = card.Item3 };
                string line = shell.PresetLineOf(GraphicsPresets.Find(GraphicsPresets.Fps),GraphicsSettings.Defaults(),on);
                need(line == GameMenu.Format(shell.M(card.Item4),card.Item5 + " " + shell.M("choice.performance")) && line.StartsWith(card.Item5,StringComparison.Ordinal),
                    code + ", " + card.Item1 + ": the upscaling, then what FPS first takes away (" + line + ")");
            }
            shell.RowPick("crowd_density",shell.RowNow("crowd_density").Labels[0]);
            need(shell.PresetName(shell.current) == shell.M("preset.custom") && shell.PresetLine(shell.current) == GameMenu.Format(shell.M("preset.changed.one"),shell.M("choice.performance")),
                code + ": one change, from Performance (" + shell.PresetLine(shell.current) + ")");
            shell.RowPick("texture_detail",shell.RowNow("texture_detail").Labels[shell.RowNow("texture_detail").At == 0 ? 1 : 0]);
            need(shell.PresetLine(shell.current) == GameMenu.Format(shell.M("preset.changed"),shell.M("choice.performance"),"2"),code + ": two (" + shell.PresetLine(shell.current) + ")");
            string was = shell.PresetLine(shell.current), said = shell.M("preset.custom") + ", " + shell.M("preset.custom.note") + ", ";
            Func<Button> kept = () => Logical(list()).OfType<Button>().FirstOrDefault(b => System.Windows.Automation.AutomationProperties.GetName(b).StartsWith(said,StringComparison.Ordinal));
            need(kept() == null,code + ": nothing kept yet"); shell.CloseTop();
            shell.PickPreset(shell.current,GraphicsPresets.Find("quality"));
            var back = kept();
            need(back != null && !System.Windows.Automation.AutomationProperties.GetName(back).Contains("{"),code + ": the settings from before Quality in the list, with their line");
            click(back);
            need(shell.PresetName(shell.current) == shell.M("preset.custom") && shell.PresetLine(shell.current) == was,code + ": picked, they are back (" + shell.PresetLine(shell.current) + ")");
        }
        var from = new Dictionary<string,object> { {"upscaler","fsr"}, {GraphicsPresets.Record,new Dictionary<string,object> { {"name","Evening"}, {"settings",new Dictionary<string,object>()} }} };
        var renamed = PresetRenamed(from,"evening","Night"); var gone = PresetRenamed(from,"Evening",null);
        need(((Dictionary<string,object>)renamed[GraphicsPresets.Record])["name"] as string == "Night" && renamed["upscaler"] as string == "fsr" && !gone.ContainsKey(GraphicsPresets.Record)
            && ((Dictionary<string,object>)from[GraphicsPresets.Record])["name"] as string == "Evening" && PresetRenamed(from,"Other",null) == null && PresetRenamed(null,"Evening",null) == null,"a preset renamed or deleted: its name follows, also in the settings kept");
        Console.WriteLine("graphicsPresets (window): the list with its lines in " + Locale.Codes.Length + " languages, a pick said on the picker, Custom with its count, and its settings back from the list after a preset");
    }
}
}
