// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text;

namespace Coroq {
internal static class SettingsContractChecks {
    static void Need(bool ok,string suite,string what) { if (!ok) throw new InvalidOperationException(suite + ": " + what); }

    static void DisplayedCapChecks(string root) {
        const string suite = "displayedCap", variable = "COROQ_FPS_CAP_DISPLAYED";
        string previous = Environment.GetEnvironmentVariable(variable), choice = Environment.GetEnvironmentVariable(CapFrames.ChoiceEnv);
        string dir = Path.Combine(root,"displayed-cap");
        Directory.CreateDirectory(dir);
        var setting = GameMenu.Find("frame_rate");
        try {
            Environment.SetEnvironmentVariable(variable,null);
            Need(GraphicsSettings.DisplayedCap && GraphicsSettings.Defaults().MenuFrameRate == "0",suite,"unlocked by default");
            foreach (string code in Locale.Codes) {
                var words = GameMenu.Texts(code);
                Need(GameMenu.Label(setting,code,false) == words["panel.title_labels.1"]
                    && words["panel.title_labels.1"] != words["panel.base_rate"]
                    && GameMenu.Label(setting,code,true) == words["panel.help.title.1"],suite,"displayed rate in " + code);
            }
            foreach (string generation in new[]{"off","2x","3x","4x"}) {
                foreach (string rate in new[]{"30","60","75","80","90","120","144","unlocked"}) {
                    var g = GraphicsSettings.Load(dir);
                    g.FrameGeneration = generation;
                    GameMenu.Choose(g,setting,rate);
                    g.Save(dir,"launcher");
                    var saved = GraphicsSettings.Load(dir);
                    bool delegated = rate == "30" || rate == "60";
                    Need(GameMenu.Chosen(saved,setting) == rate && saved.FrameGeneration == generation
                        && saved.Cap == (delegated ? 30 : rate == "unlocked" ? 0 : Int32.Parse(rate,CultureInfo.InvariantCulture))
                        && saved.TitleFrameRate == (delegated ? rate : null),suite,rate + " at " + generation);
                }
            }
            Console.WriteLine("displayedCap: 32 round trips, unlocked default, named after the displayed rate");
            Environment.SetEnvironmentVariable(CapFrames.ChoiceEnv,"0");
            foreach (string mode in new[]{"0","1"}) {
                Environment.SetEnvironmentVariable(variable,mode);
                var mine = GraphicsSettings.Load(dir);
                mine.MenuFrameRate = "30";
                mine.Save(dir,"launcher");
                var overlay = GraphicsSettings.Load(dir);
                overlay.MenuFrameRate = "120";
                overlay.TitleSettings["motion_blur"] = "off";
                overlay.Save(dir,"overlay");
                mine.MenuFrameRate = "60";
                mine.Save(dir,"launcher");
                var saved = GraphicsSettings.Load(dir);
                Need(saved.MenuFrameRate == (mode == "1" ? "60" : "120"),suite,"paired save after F10, mode " + mode);
                Need(saved.TitleSettings.Get("motion_blur") as string == "off",suite,"other F10 choices");
                Need(GameMenu.Label(setting,"en",true) == GameMenu.Text("en",mode == "1" ? "panel.help.title.1" : "panel.help.base_rate"),suite,"label follows switch");
                overlay.MenuFrameRate = "40";
                overlay.Save(dir,"overlay");
                mine.Reflex = "boost";
                mine.Save(dir,"launcher");
                Need(GraphicsSettings.Load(dir).MenuFrameRate == "40",suite,"unrelated save keeps the F10 cap");
            }
            Console.WriteLine("displayedCap: paired save after F10, opt-out and unrelated edits");
        } finally { Environment.SetEnvironmentVariable(variable,previous); Environment.SetEnvironmentVariable(CapFrames.ChoiceEnv,choice); }
    }

    static void CapFramesChecks(string root) {
        const string suite = "capFrames";
        string shown = Environment.GetEnvironmentVariable(CapFrames.Env), offered = Environment.GetEnvironmentVariable(CapFrames.ChoiceEnv);
        string dir = Path.Combine(root,"cap-frames");
        Directory.CreateDirectory(dir);
        try {
            Environment.SetEnvironmentVariable(CapFrames.Env,null);
            Environment.SetEnvironmentVariable(CapFrames.ChoiceEnv,null);
            Need(CapFrames.Offered() && GraphicsSettings.DisplayedCap,suite,"offered, the displayed frames without a profile");
            var fresh = GraphicsSettings.Defaults();
            Need(fresh.CapFramesCounted == "displayed" && CapFrames.Effective(fresh) && fresh.Refused.Count == 0,suite,"the displayed frames by default");
            Need(GraphicsSettings.Effects[CapFrames.Field] == "live" && Shell.When(CapFrames.Field) == "live",suite,"live");
            var mine = GraphicsSettings.Load(dir);
            CapFrames.Set(mine,false);
            mine.Save(dir,"launcher");
            var disk = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(GraphicsSettings.PathIn(dir)));
            Need(disk.Get(CapFrames.Field) as string == "rendered",suite,"rendered written as its word");
            var back = GraphicsSettings.Load(dir);
            Need(!CapFrames.Displayed(back) && !CapFrames.Effective(back) && back.Refused.Count == 0,suite,"rendered read back");
            foreach (var pair in new Dictionary<string,bool> { {"displayed",true}, {"rendered",false} }) {
                disk[CapFrames.Field] = pair.Key;
                File.WriteAllText(GraphicsSettings.PathIn(dir),Files.Json.Serialize(disk));
                var read = GraphicsSettings.LoadFile(GraphicsSettings.PathIn(dir));
                Need(CapFrames.Displayed(read) == pair.Value && read.Refused.Count == 0,suite,pair.Key + " read");
            }
            foreach (object refused in new object[]{"both","Rendered",true,0}) {
                disk[CapFrames.Field] = refused;
                File.WriteAllText(GraphicsSettings.PathIn(dir),Files.Json.Serialize(disk));
                var read = GraphicsSettings.LoadFile(GraphicsSettings.PathIn(dir));
                Need(CapFrames.Displayed(read) && read.Refused.Contains(CapFrames.Field),suite,Word(refused) + " refused, read as the displayed frames");
            }
            disk[CapFrames.Field] = null;
            File.WriteAllText(GraphicsSettings.PathIn(dir),Files.Json.Serialize(disk));
            Need(CapFrames.Displayed(GraphicsSettings.LoadFile(GraphicsSettings.PathIn(dir))),suite,"null is the displayed frames");
            Need(Presets.Refused(new Dictionary<string,object> { {CapFrames.Field,"rendered"} }) == null
                && Presets.Refused(new Dictionary<string,object> { {CapFrames.Field,"both"} }) != null,suite,"a preset takes the two words alone");
            var rendered = GraphicsSettings.Defaults(); CapFrames.Set(rendered,false);
            var displayed = GraphicsSettings.Defaults();
            Need(CapFrames.Effective(rendered,"1",null) && !CapFrames.Effective(displayed,"0",null) && !CapFrames.Effective(displayed," 0 ",null)
                && !CapFrames.Effective(rendered,null,null) && CapFrames.Effective(rendered,null,"0") && !CapFrames.Effective(rendered,null,"1"),suite,"the variables over the file");
            Need(CapFrames.Lock(null,"{0}") == null && CapFrames.Lock("0","{0}") == CapFrames.Env && !CapFrames.Offered("0") && CapFrames.Offered(" 1 "),suite,"the lock and the choice's switch");
            var setting = GameMenu.Find("frame_rate");
            foreach (string code in Locale.Codes) {
                var words = GameMenu.Texts(code);
                Need(GameMenu.RateLabel(code,false,true) == words["panel.title_labels.1"] && GameMenu.RateLabel(code,true,true) == words["panel.help.title.1"]
                    && GameMenu.RateLabel(code,false,false) == words["panel.base_rate"] && GameMenu.RateLabel(code,true,false) == words["panel.help.base_rate"]
                    && GameMenu.Label(setting,code,false) == words["panel.title_labels.1"],suite,"the limit's label in " + code);
                foreach (string key in new[]{CapFrames.MenuKey,CapFrames.MenuKey + ".help",CapFrames.ChoiceKeys[0],CapFrames.ChoiceKeys[1],"menu.cap_frames.series"})
                    Need(!String.IsNullOrWhiteSpace(GameMenu.Text(code,key)),suite,key + " in " + code);
                Need(words[CapFrames.ChoiceKeys[0]] != words[CapFrames.ChoiceKeys[1]],suite,"two choices in " + code);
            }
            Func<string,string,string,bool,string> note = (code,rate,generation,counted) =>
                CapFrames.Series(code,GameMenu.Tr(code,"menu.cap_frames.series"),rate,generation,counted);
            Need(note("fr","60","2x",true) == "60 FPS affichés = 30 rendus en ×2",suite,"60 shown in 2x: " + note("fr","60","2x",true));
            Need(note("fr","40","3x",true) == "40 FPS affichés = 13,3 rendus en ×3",suite,"40 shown in 3x: " + note("fr","40","3x",true));
            Need(note("fr","30","2x",false) == "60 FPS affichés = 30 rendus en ×2",suite,"30 rendered in 2x: " + note("fr","30","2x",false));
            Need(note("en","120","4x",true) == "120 FPS displayed = 30 rendered at ×4",suite,"120 shown in 4x: " + note("en","120","4x",true));
            foreach (var none in new[]{new[]{"60","off"},new[]{"60","dynamic"},new[]{null,"2x"},new[]{"0","2x"},new[]{"60",null}})
                Need(note("fr",none[0],none[1],true) == null,suite,"no note for " + Word(none[0]) + " at " + Word(none[1]));
            foreach (string code in Locale.Codes) {
                string text = note(code,"60","3x",true);
                Need(text != null && text.Contains("60") && text.Contains("20") && text.Contains("3"),suite,"the note in " + code + ": " + text);
            }
            foreach (string variable in new[]{null,"0","1"}) {
                Environment.SetEnvironmentVariable(CapFrames.Env,variable);
                string folder = Path.Combine(dir,"pair-" + (variable ?? "unset")); Directory.CreateDirectory(folder);
                var launcher = GraphicsSettings.Load(folder);
                launcher.MenuFrameRate = "30";
                launcher.Save(folder,"launcher");
                var overlay = GraphicsSettings.Load(folder);
                overlay.MenuFrameRate = "120";
                overlay.Save(folder,"overlay");
                launcher.MenuFrameRate = "60";
                launcher.Save(folder,"launcher");
                var saved = GraphicsSettings.Load(folder);
                Need(saved.MenuFrameRate == "60" && saved.Cap == 30 && saved.TitleFrameRate == "60",suite,"paired save, choice offered, variable " + Word(variable) + ": " + Word(saved.MenuFrameRate));
            }
            Console.WriteLine("capFrames: words, variables, labels, note and paired save");
        } finally { Environment.SetEnvironmentVariable(CapFrames.Env,shown); Environment.SetEnvironmentVariable(CapFrames.ChoiceEnv,offered); }
    }

    internal static Dictionary<string,object> Contract() {
        using (var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("graphics-contract.json")) {
            if (stream == null) throw new InvalidOperationException("settingsContract: graphics-contract.json is not embedded");
            using (var reader = new StreamReader(stream,Encoding.UTF8)) return Files.Json.Deserialize<Dictionary<string,object>>(reader.ReadToEnd());
        }
    }
    static List<object> Items(object v) { var list = v as ArrayList; return list == null ? new List<object>() : list.Cast<object>().ToList(); }
    static HashSet<string> Words(object v) { return new HashSet<string>(Items(v).Select(Word)); }
    static string Word(object v) { return v == null ? "null" : v is bool ? ((bool)v ? "true" : "false") : Convert.ToString(v,CultureInfo.InvariantCulture); }
    static HashSet<string> Set<T>(IEnumerable<T> values) { return new HashSet<string>(values.Where(x => x != null).Select(x => Word(x))); }
    static bool Same(object a,object b) {
        if (a == null || b == null) return a == null && b == null;
        if (!(a is bool) && !(b is bool) && !(a is string) && !(b is string)) return Math.Abs(Convert.ToDouble(a,CultureInfo.InvariantCulture) - Convert.ToDouble(b,CultureInfo.InvariantCulture)) < 1e-9;
        return a.Equals(b);
    }
    static bool Alike(object a,object b) {
        Dictionary<string,object> one = a as Dictionary<string,object>, other = b as Dictionary<string,object>;
        if (one != null || other != null) return one != null && other != null && one.Count == other.Count && one.All(p => other.ContainsKey(p.Key) && Alike(p.Value,other[p.Key]));
        ArrayList list = a as ArrayList, row = b as ArrayList;
        if (list != null || row != null) return list != null && row != null && list.Count == row.Count && !list.Cast<object>().Where((v,i) => !Alike(v,row[i])).Any();
        return Same(a,b);
    }

    static object Effective(GraphicsSettings g,string key) {
        switch (key) {
            case "language": return g.Language;
            case "upscaler": return g.Upscaler;
            case "dlss_mode": return g.DlssMode;
            case "render_scale": return g.RenderScale ?? GraphicsSettings.RenderScaleDefault;
            case "sharpen": return g.Sharpen;
            case "dlss_sharpener": return g.DlssSharpener;
            case "frame_generation": return g.FrameGeneration;
            case "frame_generator": return g.FrameGenerator ?? GraphicsSettings.Auto;
            case "reflex": return g.Reflex;
            case "display.tearing": return g.TearingAllowed;
            case "display.color_filter": return g.DisplayColorFilter;
            case "display.hdr": return g.DisplayHdr;
            case "display.hdr_look": return g.DisplayHdrLook;
            case "display.hdr_peak": return g.DisplayHdrPeak;
            case "display.hdr_paper_white": return g.DisplayHdrPaperWhite;
            case "display.hdr_black": return g.DisplayHdrBlack;
            case "anti_lag": return g.AntiLag;
            case "vendor_latency": return g.VendorLatency;
            case "frame_rate_cap": return g.Cap;
            case "frame_rate_cap_frames": return g.CapFramesCounted;
            case "frame_rate_vrr": return g.FrameRateVrr;
            case "background_frame_cap": return g.BackgroundCap;
            case "first_person": return g.FirstPerson;
            case "rain_fix": return g.RainFix;
            case "first_person_fov": return g.FirstPersonFov;
            case "fov_on_foot": return g.FovOnFoot;
            case "fov_vehicle": return g.FovVehicle;
            case "texture_detail": return g.TextureDetail;
            case "draw_distance": return g.DrawDistance;
            case "crowd_density": return g.CrowdDensity;
            case "traffic_density": return g.TrafficDensity;
            case "dlss_preset": return g.DlssPreset;
            case "vram_limit_mb": return g.VramLimit;
            case "alias_share": return g.AliasShare;
            case "texture_budget": return g.TextureBudget;
            case "anisotropic_filtering": return g.Anisotropy;
            case "texture_sharpness": return g.TextureSharpness;
            case "console_request": return g.ConsoleRequest;
            case "mfg_unlocker": return MfgUnlocker.On(g);
            case "dlss_fg_rtx2030": return DlssFgRtx2030.On(g);
            case "xefg_mfg": return XefgMfg.On(g);
            case "vignette": case "depth_of_field": case "heat_haze":
            case "dark_edges": case "aim_vignette": case "speed_vignette": case "film_grain": case "lens_flares": return ScreenEffects.Kept(g,key);
            case "frame_generation_auto": return FgAuto.On(g);
            case "fsr_rr": return g.RayRegeneration;
            case "dlss_rr": return g.RayReconstruction;
            case "process_priority": return g.ProcessPriority;
            case "cpu_placement": return g.CpuPlacement;
            case "efficient_cores": return g.EfficientCores;
            case "pipeline_workers": return g.PipelineWorkers;
            case "keep_awake": return g.KeepAwake;
            case "frame_warp": return g.FrameWarp;
            case "frame_warp_reach": return g.FrameWarpReach;
            case "frame_warp_edges": return g.FrameWarpEdges;
            default:
                if (SwitchKeys.Find(key) != null) return g.SwitchWord(key);
                throw new InvalidOperationException("settingsContract: the launcher reads no " + key);
        }
    }
    static HashSet<string> LauncherList(string key) {
        switch (key) {
            case "language": return Set(new[]{"system"}.Concat(InterfaceLanguages.Bundled));
            case "upscaler": return Set(GraphicsSettings.Upscalers);
            case "dlss_mode": return Set(GraphicsSettings.DlssModes);
            case "dlss_sharpener": return Set(GraphicsSettings.DlssSharpeners);
            case "frame_generation": return Set(GraphicsSettings.FrameGenerations);
            case "frame_generation_multiplier": return Set(GraphicsSettings.Multipliers);
            case "frame_generator": return Set(GraphicsSettings.FrameGenerators);
            case "reflex": return Set(GraphicsSettings.Reflexes);
            case "frame_rate_cap": return Set(GraphicsSettings.Caps);
            case "frame_rate_cap_frames": return Set(GraphicsSettings.CapFramesWords);
            case "background_frame_cap": return Set(GraphicsSettings.BackgroundCaps);
            case "first_person_fov": return Set(GraphicsSettings.FirstPersonFovs);
            case "fov_on_foot": case "fov_vehicle": return Set(GraphicsSettings.CameraFovs);
            case "texture_detail": return Set(GraphicsSettings.TextureDetails);
            case "draw_distance": return Set(GraphicsSettings.DrawDistances);
            case "crowd_density": case "traffic_density": return Set(GraphicsSettings.Densities);
            case "dlss_preset": return Set(GameMenu.Presets);
            case "alias_share": return Set(GraphicsSettings.AliasShares);
            case "texture_budget": return Set(GraphicsSettings.TextureBudgets);
            case "anisotropic_filtering": return Set(GraphicsSettings.Anisotropies);
            case "texture_sharpness": return Set(GraphicsSettings.TextureSharpnesses);
            case "rt_off_light": return Set(GraphicsSettings.RtOffLights);
            case "process_priority": return Set(GraphicsSettings.ProcessPriorities);
            case "cpu_placement": return Set(GraphicsSettings.CpuPlacements);
            case "efficient_cores": return Set(GraphicsSettings.EfficientCoreUses);
            case "pipeline_workers": return Set(GraphicsSettings.PipelineWorkerCounts);
            case "frame_warp_reach": return Set(GraphicsSettings.FrameWarpReaches);
            case "frame_warp_edges": return Set(GraphicsSettings.FrameWarpEdgeFills);
            case "console_request": return Set(GameEntry.Consoles);
            case "display.mode": return Set(GraphicsSettings.DisplayModes);
            case "display.aspect": return Set(GraphicsSettings.Aspects);
            case "display.shape": return Set(OutputShapes.Shapes);
            case "display.wide_ui": return Set(OutputShapes.WideUis);
            case "display.color_filter": return Set(GraphicsSettings.ColorFilters);
            case "display.hdr": return Set(GraphicsSettings.HdrModes);
            case "display.hdr_look": return Set(GraphicsSettings.HdrLooks);
            case "display.hdr_peak": return Set(GraphicsSettings.HdrPeaks);
            case "display.hdr_paper_white": return Set(GraphicsSettings.HdrPaperWhites);
            case "display.hdr_black": return Set(GraphicsSettings.HdrBlacks);
            case "audio.channels": return Set(GraphicsSettings.AudioChannels);
            case "audio.latency": return Set(GraphicsSettings.AudioLatencies);
            default: { var sw = SwitchKeys.Find(key); return sw == null ? null : Set(sw.Words); }
        }
    }
    static readonly string[] NotInPresets = {"language","console_request","display.monitor","display.monitor_id","audio.device","audio.device_name"};
    static Dictionary<string,object> PresetWith(string key,object v) {
        int dot = key.IndexOf('.');
        if (dot < 0) return new Dictionary<string,object> { {key,v} };
        string inner = key.Substring(dot + 1);
        var fields = new Dictionary<string,object> { {inner,v} };
        if (inner == "width" || inner == "height") fields[inner == "width" ? "height" : "width"] = v;
        return new Dictionary<string,object> { {key.Substring(0,dot),fields} };
    }

    internal static void Run(string root) {
        const string S = "settingsContract";
        DisplayedCapChecks(root);
        CapFramesChecks(root);
        var fresh = GraphicsSettings.Defaults();
        Need(GraphicsSettings.Frame20On("1") && GraphicsSettings.Frame20On(null) && !GraphicsSettings.Frame20On("0"),S,"20 FPS offered unless disabled");
        Need(fresh.MenuFrameRate == "0",S,"new profile is unlocked");
        fresh.MenuFrameRate = "20";
        Need(fresh.MenuFrameRate == (GraphicsSettings.Frame20 ? "20" : "0"),S,"20 follows its switch");
        const string tearingOption = "COROQ_DISPLAY_TEARING";
        string previous = Environment.GetEnvironmentVariable(tearingOption);
        try {
            Environment.SetEnvironmentVariable(tearingOption,null);
            Need(GraphicsSettings.TearingOffered,S,"tearing choice offered");
            Environment.SetEnvironmentVariable(tearingOption,"0");
            Need(!GraphicsSettings.TearingOffered,S,"tearing choice hidden");
        } finally { Environment.SetEnvironmentVariable(tearingOption,previous); }
        Need(fresh.TearingAllowed,S,"tearing allowed by default");
        fresh.AllowTearing(false);
        Need(!fresh.TearingAllowed,S,"tearing disabled");
        fresh.AllowTearing(true);
        Need(fresh.DisplayValue("tearing") == null,S,"default restored");
        var roundTrip = Path.Combine(root,"stability-graphics");
        Directory.CreateDirectory(roundTrip);
        fresh.AllowTearing(false);
        fresh.Save(roundTrip,"launcher");
        var loaded = GraphicsSettings.Load(roundTrip);
        Need(loaded.MenuFrameRate == fresh.MenuFrameRate && !loaded.TearingAllowed,S,"saved presentation choices");
        Need(Shell.KnownHints.Contains("pagefile"),S,"pagefile hint");
        var c = Contract();
        Need(c.Get("format") as string == "coroq-graphics-contract" && Convert.ToInt32(c.Get("version")) == 1,S,"the contract's format");
        var file = c.Get("file") as Dictionary<string,object>;
        Need(file != null && file.Get("format") as string == GraphicsSettings.Format && Convert.ToInt32(file.Get("version")) == GraphicsSettings.Version,S,"the file's format and version");
        var keys = c.Get("keys") as Dictionary<string,object>;
        Need(keys != null && keys.Count > 30,S,"the contract's keys");

        int lists = 0;
        foreach (var pair in keys) {
            var spec = (Dictionary<string,object>)pair.Value;
            if (!spec.ContainsKey("values")) continue;
            var values = Words(spec["values"]);
            if (pair.Key == "frame_rate_cap" && !GraphicsSettings.Frame20) values.Remove("20");
            var mine = LauncherList(pair.Key);
            if (pair.Key == "ray_tracing_mode") {
                var older = spec.Get("older") as Dictionary<string,object>;
                Need(older != null && Set(GraphicsSettings.RayTracingModes).SetEquals(values.Concat(older.Keys)),S,"ray_tracing_mode: the launcher's words");
                lists++;
                continue;
            }
            Need(mine != null,S,pair.Key + ": a list of the contract the launcher has no list of");
            Need(mine.SetEquals(values),S,pair.Key + ": the launcher has " + String.Join(",",mine) + ", the contract " + String.Join(",",values));
            lists++;
        }
        Need(lists >= 18,S,"every list compared (" + lists + ")");
        Need(Set(FrameGen.Choices).SetEquals(Words(((Dictionary<string,object>)keys["frame_generation"])["values"])),S,"frame generation's choices on its row");
        Need(Set(FrameGen.Asked).SetEquals(Words(((Dictionary<string,object>)keys["frame_generator"])["values"])),S,"the generators the player may ask for");
        Need(Set(GameMenu.Consoles).SetEquals(Words(((Dictionary<string,object>)keys["console_request"])["values"])),S,"the console row's choices");
        Need(GraphicsSettings.TextureDetailWords.Select((w,i) => new KeyValuePair<string,object>(w,i))
            .All(p => Same(((Dictionary<string,object>)((Dictionary<string,object>)keys["texture_detail"])["older"]).Get(p.Key),p.Value)),S,"texture detail's older words");
        Func<string,HashSet<string>> catalogue = option => new HashSet<string>(GameMenu.Find(option).Choices);
        Func<string,HashSet<string>> contract = key => Words(((Dictionary<string,object>)keys[key])["values"]);
        foreach (string key in new[]{"upscaler","frame_generation","frame_generator","reflex"})
            Need(catalogue(key).SetEquals(contract(key)),S,"the catalogue's " + key + ": " + String.Join(",",catalogue(key)));
        Need(new HashSet<string>(GameMenu.Find("upscaler_mode").Choices.Select(x => x.Replace(' ','_'))).SetEquals(contract("dlss_mode")),S,"the catalogue's upscaler_mode");
        Need(new HashSet<string>(GameMenu.Find("frame_rate").Choices.Select(x => x == "unlocked" ? "0" : x)).SetEquals(contract("frame_rate_cap").Where(v => v != "20" || GraphicsSettings.Frame20)),S,"the catalogue's frame_rate");
        Need(GameMenu.Find("texture_detail").Choices.SequenceEqual(GraphicsSettings.TextureDetailWords),S,"the catalogue's texture_detail");
        var sharpen = (Dictionary<string,object>)keys["sharpen"];
        double least = Convert.ToDouble(sharpen["least"]), most = Convert.ToDouble(sharpen["most"]), step = Convert.ToDouble(sharpen["step"]);
        Need(GraphicsSettings.Sharpens.Length == (int)Math.Round((most - least) / step) + 1
            && GraphicsSettings.Sharpens.Select((v,i) => Math.Abs(v - (least + i * step)) < 1e-6).All(x => x),S,"sharpen's steps");
        var scale = (Dictionary<string,object>)keys["render_scale"];
        Need(GraphicsSettings.RenderScaleLeast == Convert.ToInt32(scale["least"]) && Convert.ToInt32(scale["most"]) == 100
            && GraphicsSettings.RenderScaleDefault == Convert.ToInt32(scale["default"]),S,"render_scale's bounds and default");
        var vram = (Dictionary<string,object>)keys["vram_limit_mb"];
        Need(Set(GameMenu.Limits).SetEquals(Words(vram["legacy_values"])) && (int)vram["least"] == VideoBudget.Minimum
            && (int)vram["most"] == Int32.MaxValue && (int)vram["automatic"] == 0 && (string)vram["maximum_source"] == "dedicated_mib"
            && (string)vram["wide_switch"] == "COROQ_VRAM_WIDE_LIMITS",
            S,"video memory limits in MiB");
        foreach (var pair in keys) {
            if (NotInPresets.Contains(pair.Key)) continue;
            var spec = (Dictionary<string,object>)pair.Value;
            string type = spec.Get("type") as string;
            var taken = new List<object>(); object refused;
            if (pair.Key == "vram_limit_mb" && !VideoBudget.Wide) { taken.AddRange(Items(spec["legacy_values"])); refused = 20480; }
            else if (spec.ContainsKey("values")) { taken.AddRange(Items(spec["values"]).Where(v => pair.Key != "frame_rate_cap" || Word(v) != "20" || GraphicsSettings.Frame20)); refused = type == "word" ? (object)"not-a-value" : 999999; }
            else if (type == "bool") { taken.Add(true); taken.Add(false); refused = "yes"; }
            else if (spec.ContainsKey("least")) { taken.Add(spec["least"]); taken.Add(spec["most"]); refused = Convert.ToDouble(spec["most"]) + 1; }
            else continue;
            foreach (var v in taken)
                Need(Presets.Refused(PresetWith(pair.Key,v)) == null,S,"a preset refuses " + pair.Key + " = " + Word(v));
            Need(Presets.Refused(PresetWith(pair.Key,refused)) != null,S,"a preset takes " + pair.Key + " = " + Word(refused));
        }

        string dir = Path.Combine(root,"contract-cases"); Directory.CreateDirectory(dir);
        string path = GraphicsSettings.PathIn(dir);
        var cases = Items(c.Get("cases"));
        Need(cases.Count >= 6,S,"the contract's cases");
        foreach (Dictionary<string,object> one in cases) {
            string name = one.Get("name") as string;
            File.WriteAllText(path,Files.Json.Serialize(one["file"]));
            var g = GraphicsSettings.LoadFile(path);
            Need(g.Exists && !g.ReadOnly,S,name + ": read");
            foreach (var want in (Dictionary<string,object>)one["read"]) {
                object had = Effective(g,want.Key);
                Need(Same(had,want.Value),S,name + ": " + want.Key + " reads " + Word(had) + ", the contract says " + Word(want.Value));
            }
            var said = Words(one.Get("refused"));
            Need(new HashSet<string>(g.Refused).SetEquals(said) && g.Refused.Count == said.Count,S,name + ": refused " + String.Join(",",g.Refused) + ", the contract says " + String.Join(",",said));
        }

        var contractKeys = new HashSet<string>(keys.Keys);
        Need(new HashSet<string>(GraphicsSettings.Effects.Keys).SetEquals(contractKeys),S,"the effects' keys are the contract's: "
            + String.Join(",",GraphicsSettings.Effects.Keys.Except(contractKeys).Concat(contractKeys.Except(GraphicsSettings.Effects.Keys))));
        var others = Words(c.Get("meta")).Concat(Words(c.Get("unused"))).Concat(Words(c.Get("retired"))).ToList();
        Need(others.Count >= 10 && !others.Any(contractKeys.Contains),S,"meta, unused and retired keys apart");
        var rest = new Dictionary<string,object> { {"format",GraphicsSettings.Format}, {"version",1} };
        var gone = new Dictionary<string,object>();
        foreach (string key in others) {
            if (key.StartsWith(MenuMap.TitlePrefix,StringComparison.Ordinal)) gone[key.Substring(MenuMap.TitlePrefix.Length)] = "kept";
            else if (!rest.ContainsKey(key)) rest[key] = key == "recommended" ? (object)new Dictionary<string,object>() : "kept";
        }
        rest["title_settings"] = gone;
        File.WriteAllText(path,Files.Json.Serialize(rest));
        var kept = GraphicsSettings.LoadFile(path);
        Need(kept.Exists && kept.Refused.Count == 0,S,"meta, unused and retired keys refused: " + String.Join(",",kept.Refused));
        Need(gone.Count > 0 && !gone.Keys.Any(k => GameMenu.Settings.Any(s => s.Key == k)),S,"a retired setting of the game has no row left");
        Need(Presets.Refused(new Dictionary<string,object> { {"title_settings",new Dictionary<string,object>(gone) { {"taa","1"} }} }) == null,S,"a preset that holds a retired key is taken");

        foreach (var pair in MenuMap.Moved) {
            var rule = (Dictionary<string,object>)pair.Value;
            string to = ((string)rule["to"]).Substring(MenuMap.TitlePrefix.Length);
            var now = GameMenu.Settings.FirstOrDefault(s => s.Key == to);
            Need(now != null && !GameMenu.Settings.Any(s => MenuMap.TitlePrefix + s.Key == pair.Key) && !MenuMap.Retired.Contains(pair.Key),S,pair.Key + " is now " + to);
            foreach (var word in (Dictionary<string,object>)rule["words"]) {
                Need(now.Choices.Contains((string)word.Value),S,pair.Key + " " + word.Key + ": " + word.Value + " is a level of " + to);
                var old = new Dictionary<string,object> { {"title_settings",new Dictionary<string,object> { {pair.Key.Substring(MenuMap.TitlePrefix.Length),word.Key} }} };
                File.WriteAllText(path,Files.Json.Serialize(new Dictionary<string,object>(old) { {"format",GraphicsSettings.Format}, {"version",1} }));
                Need(GraphicsSettings.LoadFile(path).TitleChoice(to,now.Choices) == (string)word.Value,S,"a file with " + pair.Key + " " + word.Key + " is read as " + to + " " + word.Value);
            }
        }
        MovedKeys(S);

        Need(Locale.Codes.Length == Locale.Names.Length,S,"language names");
        int labels = 0;
        foreach (var pair in keys) {
            string label = ((Dictionary<string,object>)pair.Value).Get("label") as string;
            if (label == null) continue;
            labels++;
            foreach (string code in Locale.Codes) {
                string text;
                Need(GameMenu.Texts(code).TryGetValue(label,out text) && !String.IsNullOrWhiteSpace(text),S,pair.Key + ": " + label + " in menu-" + code + ".json");
            }
        }
        Need(labels >= 25,S,"every label checked (" + labels + ")");

        foreach (var pair in keys) {
            var spec = (Dictionary<string,object>)pair.Value;
            string effect = spec.Get("effect") as string;
            Need(GraphicsSettings.Effects[pair.Key] == effect,S,pair.Key + ": " + GraphicsSettings.Effects[pair.Key] + ", the contract says " + effect);
            Need(Shell.When(pair.Key) == (effect == "live" ? "live" : effect == "next_start" ? "next" : null),S,pair.Key + ": its row's clock");
            string[] waits;
            var later = Words(spec.Get("next_start_values"));
            Need(GraphicsSettings.NextStartValues.TryGetValue(pair.Key,out waits) ? new HashSet<string>(waits).SetEquals(later) && later.Count > 0 : later.Count == 0,
                S,pair.Key + ": the values that wait for the next start");
        }
        Func<string,string,Dictionary<string,string>> next = (generator,generation) => {
            var g = GraphicsSettings.Defaults(); g.FrameGenerator = generator; g.FrameGeneration = generation;
            return NextLaunch.Of(g,null);
        };
        foreach (var move in new[]{
            Tuple.Create("xess","off","xess","off",false), Tuple.Create("xess","off","xess","2x",true), Tuple.Create("xess","off","dlss","2x",false),
            Tuple.Create("xess","2x","xess","off",false), Tuple.Create("xess","2x","xess","4x",false), Tuple.Create("xess","2x","dlss","2x",true),
            Tuple.Create("dlss","off","xess","off",true), Tuple.Create("dlss","2x","xess","2x",true), Tuple.Create("dlss","off","fsr","2x",false),
            Tuple.Create((string)null,"off",(string)null,"2x",false), Tuple.Create((string)null,"2x","xess","2x",true) })
            Need(NextLaunch.Changed(next(move.Item1,move.Item2),next(move.Item3,move.Item4)).SequenceEqual(move.Item5 ? new[]{"frame_generator"} : new string[0]),S,
                "started with " + (move.Item1 ?? "auto") + " " + move.Item2 + ", now " + (move.Item3 ?? "auto") + " " + move.Item4 + ": " + (move.Item5 ? "Next launch" : "no mark"));
        Need(GameMenu.Imposed(GameMenu.Find("upscaler"),"xess") == "xess" && GameMenu.Imposed(GameMenu.Find("frame_generator")," XeSS ") == "xess"
            && GameMenu.Imposed(GameMenu.Find("upscaler"),"ultra") == null && GameMenu.Choice("xess","fr") == "XeSS",S,"a variable's XeSS named on the lock");
        File.Delete(path);
        Console.WriteLine("settingsContract: " + lists + " lists as the contract's (the catalogue's and the presets' too), " + cases.Count + " cases read as written with their refusals, "
            + keys.Count + " keys with a reading and an effect, " + labels + " labels in " + Locale.Codes.Length + " languages, the rows' clocks the contract's effects, XeSS frame generation at the next start");
    }

    static void MovedKeys(string S) {
        Func<string,Dictionary<string,object>> read = text => Files.Json.Deserialize<Dictionary<string,object>>(text);
        var table = read("{\"title_settings.fog\":{\"to\":\"title_settings.mist\",\"words\":{\"low\":\"medium\",\"*\":\"high\"}},\"title_settings.sea\":{\"to\":\"title_settings.water\",\"words\":{\"on\":\"on\"}}}");
        foreach (var one in new[]{
            Tuple.Create("{\"title_settings\":{\"fog\":\"low\",\"taa\":\"1\"}}","{\"title_settings\":{\"mist\":\"medium\",\"taa\":\"1\"}}"),
            Tuple.Create("{\"title_settings\":{\"fog\":\" LOW \"}}","{\"title_settings\":{\"mist\":\"medium\"}}"),
            Tuple.Create("{\"title_settings\":{\"fog\":3}}","{\"title_settings\":{\"mist\":\"high\"}}"),
            Tuple.Create("{\"title_settings\":{\"fog\":\"default\"}}","{\"title_settings\":{\"mist\":\"default\"}}"),
            Tuple.Create("{\"title_settings\":{\"sea\":\"off\",\"fog\":{}}}","{\"title_settings\":{}}"),
            Tuple.Create("{\"title_settings\":{\"fog\":\"low\",\"mist\":\"ultra\"}}","{\"title_settings\":{\"mist\":\"ultra\"}}"),
            Tuple.Create("{\"custom\":{\"settings\":{\"title_settings\":{\"fog\":\"low\"}}}}","{\"custom\":{\"settings\":{\"title_settings\":{\"mist\":\"medium\"}}}}"),
            Tuple.Create("{\"preset\":{\"id\":\"console\",\"settings\":{\"title_settings\":{\"sea\":\"on\"}}},\"custom\":{\"preset\":{\"name\":\"Mine\",\"settings\":{\"title_settings\":{\"fog\":\"low\"}}}}}",
                "{\"preset\":{\"id\":\"console\",\"settings\":{\"title_settings\":{\"water\":\"on\"}}},\"custom\":{\"preset\":{\"name\":\"Mine\",\"settings\":{\"title_settings\":{\"mist\":\"medium\"}}}}}"),
            Tuple.Create("{\"title_settings\":\"none\",\"custom\":4,\"preset\":[]}","{\"title_settings\":\"none\",\"custom\":4,\"preset\":[]}") }) {
            var placed = MenuMap.IntoPlace(read(one.Item1),table);
            Need(Alike(placed,read(one.Item2)) && Alike(MenuMap.IntoPlace(placed,table),read(one.Item2)),S,one.Item1 + " is read as " + one.Item2);
        }
        Need(MenuMap.IntoPlace(null,table) == null,S,"no settings, nothing to read");
    }

    internal static void SharedSync(string root) {
        const string S = "sharedSync";
        string dir = Path.Combine(root,"shared-sync"); Directory.CreateDirectory(dir);
        string path = GraphicsSettings.PathIn(dir);
        Func<Dictionary<string,object>> disk = () => Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
        Action<Dictionary<string,object>> f10 = fields => { fields["updated_by"] = "overlay"; Files.WriteAtomic(path,Files.Json.Serialize(fields)); };

        GraphicsSettings.Defaults().Save(dir,"launcher");
        var mine = GraphicsSettings.Load(dir);
        Need(mine.Cap == 0 && mine.Upscaler == "dlss" && mine.Reflex == "on",S,"the launcher's file");
        var panel = disk();
        panel["frame_rate_cap"] = 40; panel["upscaler"] = "xess"; ((Dictionary<string,object>)panel["title_settings"])["motion_blur"] = "off";
        panel["fsr_rr"] = true; panel["dlss_rr"] = false;
        f10(panel);
        mine.Reflex = "boost"; mine.TitleFrameRate = "40";
        mine.Save(dir,"launcher");
        var after = disk();
        var title = (Dictionary<string,object>)after["title_settings"];
        Need(Convert.ToInt32(after["frame_rate_cap"]) == 40 && after["upscaler"] as string == "xess",S,"F10's cap and upscaler kept (" + Word(after["frame_rate_cap"]) + ", " + Word(after["upscaler"]) + ")");
        Need(after.Get("reflex") as string == "boost" && title.Get("frame_rate") as string == "40",S,"the launcher's Reflex and title frame rate");
        Need(title.Get("motion_blur") as string == "off" && mine.TitleSettings.Get("motion_blur") as string == "off",
            S,"F10's motion blur preserved on disk and in memory");
        Need(mine.Cap == 40 && mine.Upscaler == "xess" && mine.Reflex == "boost" && after["updated_by"] as string == "launcher",S,"the copy reads as the file");
        Need(Object.Equals(after.Get("fsr_rr"),true) && mine.RayRegeneration && !mine.RayReconstruction,S,"an unrelated save keeps F10's Ray Regeneration");
        var again = GraphicsSettings.Load(dir);
        panel = disk(); panel["reflex"] = "off"; f10(panel);
        again.Reflex = "on"; again.Save(dir,"launcher");
        Need(disk()["reflex"] as string == "on" && Convert.ToInt32(disk()["frame_rate_cap"]) == 40,S,"a key both changed: the later write's");

        panel = disk(); panel["frame_rate_cap"] = 45; panel["display"] = new Dictionary<string,object> { {"mode","full"} }; f10(panel);
        var lines = new List<string>();
        var first = GraphicsSettings.LoadFile(path);
        Need(first.Cap == 0 && new HashSet<string>(first.Refused).SetEquals(new[]{"frame_rate_cap","display.mode"}),S,"refused: " + String.Join(",",first.Refused));
        GraphicsRefusals.Say(path,first,lines.Add);
        GraphicsRefusals.Say(path,GraphicsSettings.LoadFile(path),lines.Add);
        GraphicsRefusals.Say(path,GraphicsSettings.LoadFile(path),lines.Add);
        Need(lines.Count == 1 && lines[0].Contains("frame_rate_cap") && lines[0].Contains("display.mode") && !lines[0].Contains("45") && !lines[0].Contains("full"),
            S,"one line for the text, keys only (" + lines.Count + ": " + String.Join(" | ",lines) + ")");
        panel = disk(); panel["frame_rate_cap"] = 50; f10(panel);
        GraphicsRefusals.Say(path,GraphicsSettings.LoadFile(path),lines.Add);
        GraphicsRefusals.Say(path,GraphicsSettings.LoadFile(path),lines.Add);
        Need(lines.Count == 2,S,"another text: one more line (" + lines.Count + ")");
        panel = disk(); panel["frame_rate_cap"] = 30; panel.Remove("display"); f10(panel);
        Need(!GraphicsRefusals.Say(path,GraphicsSettings.LoadFile(path),lines.Add) && lines.Count == 2,S,"nothing refused: no line");
        Console.WriteLine("sharedSync: the launcher's save keeps what F10 wrote since its read (cap, upscaler, a title setting) beside its own change, a key both changed the later's;"
            + " a refused value read at its default, its key said once for each text of the file");
    }
}
}
