// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    static readonly string[] ModeOrder = {"ultra_performance","performance","balanced","quality",UpscalerModes.Ultra,"dlaa","custom"};

    void PictureRows(Dictionary<string,Func<RowsNow,SettingRow>> all) {
        all["upscaler"] = UpscalerLine;
        all["upscaler_mode"] = ModeLine;
        all["render_scale"] = ScaleLine;
        all["upscaler_sharpening"] = SharpeningLine;
        all["scaling_mode"] = TitleScaleLine;
        all["dlss_preset"] = DlssPresetLine;
        all["dlss_rr"] = ReconstructionLine;
        all["fsr_rr"] = RegenerationLine;
        all["ray_tracing_mode"] = RayTracingLine;
        all["rt_off_light"] = OffLightLine;
        all["dlss_nr"] = NeuralLine;
        all["middle_image"] = FlowLine;
    }

    internal const long RaysAndMiddleFromMb = 12288, MiddleFromMb = 8192;
    RowsNow AsGenerated(RowsNow n) {
        if (!GenerationPaused(home,AdapterSettings.Enabled ? SettingsGpu : null,n.G)) return n;
        var g = GraphicsSettings.Of(n.G.Written());
        g.FrameGeneration = "off";
        return n.With(g);
    }
    SettingRow MiddleLine(RowsNow n) {
        var row = SwitchLine(n,SwitchKeys.Find("middle_image"));
        var gpu = AdapterSettings.Enabled ? SettingsGpu : null;
        if (row == null || gpu == null) return row;
        n = AsGenerated(n);
        bool auto = row.At == row.Rest, free = row.Lock == null && HeldApart("middle_image",n) == null, byRoom = FlowByRoom(gpu,n);
        if (free && byRoom && !RoomForFlow(n) && n.G.SwitchWord(SwitchKeys.MiddleImage) != "off") return row.Note(M(auto ? "menu.sw.middle_image.state.settings" : "menu.sw.middle_image.why.over"));
        if (free && !byRoom && n.Traced && FullWithRays(gpu,n.G,auto)) return row.Note(M("menu.sw.middle_image.state." + (gpu.vendor == 0x8086 ? "rays_memory" : "rays")));
        if (free && auto && !byRoom && gpu.vram > 0 && MemoryLeft(gpu,n.G) < MiddleFromMb) return row.Note(M("menu.sw.middle_image.state.memory"));
        if (free && auto && XessGenerates(n.G,n.Made) && !MeansOn(AutoBesideXess)) return row.Note(M("menu.sw.middle_image.state.later"));
        if (free && n.G.SwitchWord(SwitchKeys.MiddleImage) == "on" && LimitTooLowForFlow(n.G)) return row.Note(M("menu.sw.middle_image.state.limit_low_alone"));
        return free && n.G.SwitchWord(SwitchKeys.MiddleImage) != "off" && ExtraFramesLostTwice(home,gpu.driver) ? row.Note(M("menu.sw.middle_image.why.lost")) : row;
    }
    internal const string FlowMindsALimit = "COROQ_MIDDLE_IMAGE_LIMIT_ALONE";
    static bool LimitTooLowForFlow(GraphicsSettings g) {
        return g.Cap > 0 && g.Cap < 57 && g.FrameGeneration == "off" && CapFrames.Effective(g) && (Environment.GetEnvironmentVariable(FlowMindsALimit) ?? "").Trim() != "0";
    }
    long MemoryLeft(Gpu gpu,GraphicsSettings g) {
        long limit = prefs.cardBudget > 0 ? prefs.cardBudget : g.VramLimit;
        long left = gpu.budget.HasValue && gpu.budget.Value > 0 ? gpu.budget.Value >> 20 : (gpu.vram >> 20) * 15 / 16;
        return limit > 0 ? Math.Min(left,limit) : left;
    }
    bool FlowByRoom(Gpu gpu,RowsNow n) {
        long own = gpu.vram >> 20, left = MemoryLeft(gpu,n.G);
        bool eight = left >= 6656 && left < 8192, ten = own <= 10240 && left >= 8192 && left < 10240, twelve = left >= 10752 && left < 12288;
        return own > 0 && gpu.uma != true && left <= own && (eight || ten || twelve) && n.G.AliasShare != "on" && Product.Enabled("COROQ_MIDDLE_IMAGE_BY_ROOM");
    }
    bool RoomForFlow(RowsNow n) {
        var card = n.Fit == null ? null : FitCard(n.G);
        return card == null || FlowRoom.Enough(card,VramFit.Choice.Of(n.G,SettingsGpu),SettingsGpu.budget ?? 0);
    }
    bool FullWithRays(Gpu gpu,GraphicsSettings g,bool auto) {
        bool full = gpu.vendor == 0x8086 ? auto && g.AliasShare != "on" : g.AliasShare == "auto";
        return full && gpu.vram > 0 && MemoryLeft(gpu,g) < RaysAndMiddleFromMb;
    }
    SettingRow NeuralLine(RowsNow n) {
        neuralHeld = null;
        var row = SwitchLine(n,SwitchKeys.Find("dlss_nr"));
        if (row == null) return null;
        if (Dlss5.Unlocked(SettingsGpu,n.Caps)) row.Note(M("menu.sw.dlss_nr.rtx40"));
        if (row.Lock == null) neuralHeld = NeuralWhyNot(n.Caps);
        if (neuralHeld != null) return row.Without(row.Labels.Select((l,i) => i == row.Rest ? null : neuralHeld).ToArray(),true).Warns(neuralHeld).Fixes(T("repair"),RepairEngine,T("chooseFile"),ChooseNeuralFile);
        if (row.Lock == null && NvidiaState(NvidiaFiles.NeuralRendering) == NvidiaFiles.State.OtherVersion) row.Note(T("dlss5OtherVersion",NvidiaFiles.NeuralRendering));
        return Costs(n,row,"neural_rendering");
    }
    string flowHeld; bool flowWatched, flowOnPrimary = true;
    SettingRow FlowLine(RowsNow n) {
        var row = MiddleLine(n);
        flowWatched = row != null && row.Lock == null && HeldApart("middle_image",n) == null && n.G.SwitchWord(SwitchKeys.MiddleImage) != "off";
        flowOnPrimary = n.Screen == null || n.Screen.Primary;
        flowHeld = flowWatched ? FlowWhyNot(n.Caps) : null;
        return flowHeld == null ? row : row.Note(M("menu.sw.middle_image.state." + flowHeld));
    }
    internal const string FlowOnAnyScreen = "COROQ_PRESENT_QUEUE_ELSEWHERE";
    string FlowWhyNot(Dictionary<string,object> caps) {
        bool movedBack = !playing && flowOnPrimary && pcFacts != null && pcFacts.ScreenCard != null && !pcFacts.ScreenApart, told = !CapabilitiesStale();
        if (movedBack) return null;
        if (!playing && ScreenOnAnotherCard() && (!told || ConfigReasons.FlowReady(caps) == null)) return "screen";
        return told ? ConfigReasons.FlowHeld(caps) : null;
    }
    bool ScreenOnAnotherCard() {
        var gpu = SettingsGpu;
        return flowOnPrimary && pcFacts != null && pcFacts.ScreenApart && gpu != null && gpu.name == pcFacts.GameCard && !MeansOn(FlowOnAnyScreen);
    }
    bool FlowTurned() {
        string why = flowWatched ? FlowWhyNot(EngineCapabilities()) : flowHeld;
        if (why == flowHeld) return false;
        flowHeld = why;
        return true;
    }
    bool OpenedAtStart(RowsNow n,string key) {
        if (key == NextLaunch.Flow) {
            if (!playing || playGame != n.Game) return false;
            bool? ready = CapabilitiesStale() ? null : ConfigReasons.FlowReady(n.Caps);
            return !(ready ?? launchedNext == null || NextLaunch.Said(launchedNext,key));
        }
        if (playing && playGame == n.Game && launchedNext != null && NextLaunch.Said(launchedNext,key)) return false;
        return key == NextLaunch.Neural ? Dlss5.Unlocked(SettingsGpu,n.Caps) : SwitchShown(SwitchKeys.Find(key));
    }
    static bool NothingToLighten(GraphicsSettings g,bool traced) {
        string model = g.SwitchWord("rr_model"), preset = g.DlssPreset;
        bool rays = g.RayReconstruction && traced && (model == "auto" || model == "f");
        bool light = preset == "l" || preset == "m" || preset == "recommended" && (g.DlssMode == "performance" || g.DlssMode == "ultra_performance");
        return !rays && !light;
    }

    SettingRow Costs(RowsNow n,SettingRow row,string part,bool said = false) {
        if (row == null || n.Fit == null) return row;
        int at = Array.IndexOf(n.Fit.Parts.ToArray(),part);
        if (at >= 0 && n.Fit.Costs[at] > 0) row.Fact(M("menu.part.memory"),T("gigabytes",FitGb(n.Fit.Costs[at] / 1024.0)));
        if (!said && n.Fit.Flagged.Contains(part)) row.Warns(locale.Sentences(FitWords(n.Fit)));
        return row;
    }

    bool NotRtx(Dictionary<string,object> caps) { return AdapterSettings.Enabled && !AdapterSettings.Rtx(SettingsGpu,caps); }
    Dictionary<string,string> UpscalerLocks(Dictionary<string,object> caps) {
        bool nvidia = NvidiaCard();
        return new Dictionary<string,string> { {"off",null},
            {"dlss",NotRtx(caps) ? M(nvidia ? "panel.rtx_only" : "panel.nvidia_only")
                : UpscalerLock(caps,"dlss",(AdapterSettings.Enabled || nvidia) && (demo || Engine.HasDlss(Engine.Folder)),T("upscalerMenuNoDlss"))},
            {"fsr",UpscalerLock(caps,"fsr",demo || Engine.HasFsr(Engine.Folder),T("fgNoFsr"))},
            {"xess",UpscalerLock(caps,"xess",demo || Engine.HasXess(Engine.Folder),T("xessNotPackaged"))} };
    }
    string AutoTakes(Dictionary<string,string> why) { return AutoUpscaler(SettingsGpu,why["dlss"] == null,why["fsr"] == null,why["xess"] == null); }
    SettingRow UpscalerLine(RowsNow n) {
        var g = n.G; var caps = n.Caps;
        var s = Setting("upscaler");
        bool plain = NotRtx(caps);
        var why = n.UpscalerLocks;
        string engine = n.Automatic, running = n.Running;
        var words = GraphicsSettings.Upscalers.Where(u => why[u] == null || u == running).ToArray();
        var row = Line(n,"upscaler",GameMenu.Label(s,locale.Code,false),CatalogueHelp(s),EffectOf("upscaler")).Locked(MenuLock(s))
            .Segments(words.Select(u => GameMenu.Choice(u,locale.Code)).ToArray(),Array.IndexOf(words,running),i => { g.ChooseUpscaler(words[i]); SaveGraphics(g); });
        row.Set = g.Upscaler != GraphicsSettings.Auto && g.Upscaler != null;
        row.Clear = delegate { g.Put("upscaler",null); SaveGraphics(g); };
        if (running != engine || row.Set) row.Warns(why[running]);
        string version = running == "off" ? null : EngineOffer.Upscaler(caps,running).Version;
        var noFsr4 = ConfigReasons.Fsr4(SettingsGpu,caps,running);
        if (noFsr4 != null) row.Note(noFsr4.Text(locale));
        else {
            if (!String.IsNullOrWhiteSpace(version)) row.Fact(T("loadedLastSession"),GameMenu.Choice(running,locale.Code) + " " + version.Trim());
            string asked = SwitchKeys.Forced(SwitchKeys.Find("fsr_version")) ?? g.SwitchWord("fsr_version");
            if (running == "fsr" && ConfigReasons.FsrNoteShown(SettingsGpu,version,asked)) row.Note(T("fsr4Rule"));
            if (ConfigReasons.Fsr4LeftToChoose(SettingsGpu,caps,running,asked) && Fsr4Fallback.Shown(current,g) == null) Fsr4ToChoose(n,row);
        }
        string standIn = running == "off" && !n.Generates && OutputShapes.StandsIn(n.Console) ? OutputShapes.StandIns.FirstOrDefault(u => why[u] == null) : null;
        if (standIn != null) row.Note(GameMenu.Format(M("upscaler.status.for_console"),GameMenu.Choice(standIn,locale.Code)));
        foreach (string u in why.Keys.Where(u => u != running && (u != "dlss" || !plain))) row.Note(why[u]);
        return row;
    }
    string UpscalerModeName(RowsNow n,string mode) {
        return mode == "dlaa" ? M(AdapterSettings.Enabled && !n.DlssPicked ? "choice.native_aa" : GraphicsSettings.FullSizeKey(n.G.Upscaler))
            : M("choice." + mode);
    }
    SettingRow ModeLine(RowsNow n) {
        if (!n.Upscaled) return null;
        var g = n.G; var s = Setting("upscaler_mode");
        int[] output = n.Plan.Scene;
        var offered = UpscalerModes.Choices(g);
        var words = ModeOrder.Where(offered.Contains).ToArray();
        string now = UpscalerModes.Selected(g);
        string dlaa = GraphicsSettings.DlaaOffered(output[0],output[1]) ? null : DlaaHeld(output);
        string ultra = UpscalerModes.Fits(output) ? null : GameMenu.Format(M("upscaler.scale_held"),Percent(GraphicsSettings.RenderScaleMost(output[0],output[1])));
        var off = words.Select(m => m == "dlaa" ? dlaa : m == UpscalerModes.Ultra ? ultra : null).ToArray();
        var names = words.Select(m => UpscalerModeName(n,m)).ToArray();
        var sizes = words.Select((m,i) => m == "custom" || off[i] != null ? null : SizeText(OutputShapes.ModeRender(output,g,m))).ToArray();
        var row = Line(n,"upscaler_mode",GameMenu.Label(s,locale.Code,false),CatalogueHelp(s),EffectOf("upscaler_mode")).Locked(MenuLock(s))
            .Named(names,Array.IndexOf(words,now),i => { UpscalerModes.Choose(g,words[i]); SaveGraphics(g); },Array.IndexOf(words,g.ModeAtRest())).Without(off).Sized(sizes);
        row.Levels = row.Kind == RowKind.Step;
        row.Clear = delegate { UpscalerModes.Choose(g,null); SaveGraphics(g); };
        for (int i = 0; i < words.Length; i++) if (sizes[i] != null) row.Fact(names[i],sizes[i],words[i] == now);
        var named = words.Where(m => m != "custom").ToArray();
        row.Lit = words.Select(m => m != "custom" ? Array.IndexOf(named,m) + 1 : named.Count(w => ModeShare(w) <= OutputShapes.ModePart(m,g.RenderScale) + 0.001f)).ToArray();
        string advised = MenuLock(s) == null ? g.ModeAdvised() : null;
        if (advised != null) row.Note(GameMenu.Format(M("menu.mode.advised"),UpscalerModeName(n,advised)));
        row.Note(dlaa).Note(TitleAaWords(g));
        return Costs(n,row,"upscaler_mode");
    }
    static float ModeShare(string mode) { return mode == UpscalerModes.Ultra ? UpscalerModes.Percent / 100f : OutputShapes.ModePart(mode,null); }
    SettingRow ScaleLine(RowsNow n) {
        var g = n.G;
        if (!n.Upscaled || g.DlssMode != "custom") return null;
        var s = Setting("render_scale");
        int[] output = OutputOf(g);
        int least = GraphicsSettings.RenderScaleLeast, top = Math.Max(least,GraphicsSettings.RenderScaleMost(output[0],output[1]));
        int percent = Math.Max(least,Math.Min(top,g.RenderScale ?? GraphicsSettings.RenderScaleDefault));
        var row = Line(n,"render_scale",GameMenu.Label(s,locale.Code,false),CatalogueHelp(s),EffectOf("render_scale")).Locked(MenuLock(s))
            .Slides(Enumerable.Range(least,top - least + 1).Select(p => Percent(p)).ToArray(),percent - least,i => { g.RenderScale = least + i; SaveGraphics(g); },
                Math.Min(top,GraphicsSettings.RenderScaleDefault) - least)
            .Fact(Percent(percent),SizeText(OutputShapes.PercentRender(output,g,percent)),true);
        if (top < 100) row.Note(GameMenu.Format(M("upscaler.scale_held"),Percent(top)));
        return row;
    }
    SettingRow SharpeningLine(RowsNow n) {
        var g = n.G;
        if (!GraphicsSettings.SharpenShown(g.Upscaler)) return null;
        var s = Setting("upscaler_sharpening");
        string forced = n.DlssPicked ? DlssSharpenerForced(Environment.GetEnvironmentVariable(SharpenModeVariable)) : null;
        string key = n.DlssPicked ? "menu.dlss_sharpener." : "menu.sw.fsr_sharpener.";
        string[] filters = n.DlssPicked ? (forced != null ? new[]{forced} : GraphicsSettings.DlssSharpeners) : n.FsrPicked ? SwitchKeys.Find("fsr_sharpener").Words : new string[]{null};
        string filter = n.DlssPicked ? forced ?? g.DlssSharpener : n.FsrPicked ? g.SwitchWord("fsr_sharpener") : null;
        int most = GraphicsSettings.Sharpens.Length - 1;
        double strength = Math.Max(0,Math.Min(1,g.Sharpen));
        int step = Enumerable.Range(0,most + 1).OrderBy(i => Math.Abs(GraphicsSettings.Sharpens[i] - strength)).First();
        var labels = new List<string> { M("off") };
        foreach (string word in filters)
            for (int i = 1; i <= most; i++) labels.Add((word == null ? "" : SharpenerName(key,word) + " ") + i.ToString(locale.Culture));
        int at = step == 0 ? 0 : Math.Max(0,Array.IndexOf(filters,filter)) * most + step;
        string help = M("menu.row.sharpening." + (n.DlssPicked ? "dlss" : n.FsrPicked ? "fsr" : "help"));
        var row = Line(n,"upscaler_sharpening",GameMenu.Label(s,locale.Code,false),help,SettingRow.Live).Locked(MenuLock(s))
            .Turns(labels.ToArray(),at,i => {
                g.Sharpen = GraphicsSettings.Sharpens[i == 0 ? 0 : (i - 1) % most + 1];
                if (i > 0 && filters.Length > 1) {
                    string word = filters[(i - 1) / most];
                    if (n.DlssPicked) g.DlssSharpener = word; else g.SetSwitch("fsr_sharpener",word);
                }
                SaveGraphics(g);
            },0);
        row.Clear = delegate {
            g.Sharpen = 0;
            if (n.DlssPicked) g.SetField("dlss_sharpener",null); else if (n.FsrPicked) g.SetSwitch("fsr_sharpener",null);
            SaveGraphics(g);
        };
        if (forced != null) row.Note(ForcedBy(SharpenModeVariable));
        return row;
    }
    string SharpenerName(string key,string word) { return word == "cas" || word == "rcas" ? word.ToUpperInvariant() : M(key + word); }
    SettingRow TitleScaleLine(RowsNow n) {
        if (n.Upscaled) return null;
        var g = n.G; var s = Setting("scaling_mode");
        int[] output = n.Plan.Scene;
        string own = OutputShapes.TitleScaleFor(n.Console), now = g.TitleChoice(s.Key,s.Choices) ?? own;
        var scales = s.Choices.OrderBy(OutputShapes.Part).ToArray();
        var row = Line(n,s.Key,GameMenu.Label(s,locale.Code,false),CatalogueHelp(s),CatalogueWhen(s)).Locked(MenuLock(s))
            .Steps(scales.Select(ChoiceWords).ToArray(),Array.IndexOf(scales,now),i => { g.SetTitleChoice(s.Key,scales[i]); SaveGraphics(g); });
        row.Set = g.TitleSettings.ContainsKey(s.Key);
        row.Clear = delegate { g.SetTitleChoice(s.Key,null); SaveGraphics(g); };
        foreach (string c in scales) row.Fact(ChoiceWords(c),SizeText(OutputShapes.TitleRender(output,g,n.Console,c)),c == now);
        return row;
    }
    SettingRow DlssPresetLine(RowsNow n) {
        if (!n.DlssPicked) return null;
        var g = n.G; var words = GameMenu.Presets;
        var row = Line(n,"dlss_preset",M("panel.dlss_preset"),M("panel.help.dlss_preset"),EffectOf("dlss_preset"))
            .Locked(LockOf("COROQ_DLSS_PRESET")).Locked(n.Dlss ? null : T("upscalerMenuNoDlss"))
            .Named(words.Select(p => p == "default" ? M("menu.hint.default") : p == "recommended" ? M("menu.dlss_preset.recommended") : p.ToUpperInvariant()).ToArray(),
                Math.Max(0,Array.IndexOf(words,g.DlssPreset)),i => { g.DlssPreset = words[i]; SaveGraphics(g); },0);
        if (n.Fit != null && n.Fit.HeavyPreset) row.Warns(T("vramFitPreset",n.Fit.Preset));
        return row;
    }
    SettingRow ReconstructionLine(RowsNow n) {
        if (!n.DlssPicked || Environment.GetEnvironmentVariable("COROQ_DLSS_RR_UI") == "0") return null;
        var g = n.G;
        bool model = NvidiaFiles.Enabled ? NvidiaState(NvidiaFiles.RayReconstruction) != NvidiaFiles.State.Missing
            : demo || File.Exists(Path.Combine(Engine.Folder,"streamline","nvngx_dlssd.dll"));
        string reason = ReconstructionBlock(model,TitleAaWords(g) != null,n.Traced ? g.RayTracingMode : "off",CapabilitiesStale() ? null : ReconstructionSaid(n.Caps));
        string unverified = reason == null ? NvidiaFileWhyNot(NvidiaFiles.RayReconstruction) : null, note = reason == null ? unverified : M("menu.dlss_rr.why." + reason);
        bool? forced = ForcedReconstruction(Environment.GetEnvironmentVariable(RrVariable));
        var row = KeyedLine(n,"dlss_rr","menu.dlss_rr").Locked(forced.HasValue ? ForcedBy(RrVariable) : null);
        if (forced == null) { if (g.RayReconstruction) row.Warns(note); else row.Locked(note); }
        if (forced == null && NvidiaFiles.Enabled && (reason == "model_missing" || unverified != null)) row.Fixes(T("repair"),RepairEngine);
        row.Turn(M("off"),M("on"),forced ?? g.RayReconstruction,on => { g.RayReconstruction = on; SaveGraphics(g); },false);
        return Costs(n,row,"ray_reconstruction");
    }
    SettingRow RegenerationLine(RowsNow n) {
        var g = n.G; var gpu = SettingsGpu;
        if (g.Upscaler != "fsr" && g.Upscaler != GraphicsSettings.Auto || gpu == null || !gpu.Amd) return null;
        if (!RegenerationOffered(gpu,n.Caps,CapabilitiesStale(),demo || File.Exists(Path.Combine(Engine.Folder,"fsr",DenoiserFile)))) return null;
        bool? forced = ForcedRegeneration(Environment.GetEnvironmentVariable(RegenerationVariable));
        string note = n.Traced ? TitleAaWords(g) : M("menu.dlss_rr.why.rt_off");
        var row = KeyedLine(n,"fsr_rr","menu.fsr_rr").Locked(forced.HasValue ? ForcedBy(RegenerationVariable) : null);
        if (forced == null) { if (g.RayRegeneration) row.Warns(note); else row.Locked(note); }
        return row.Turn(M("off"),M("on"),forced ?? g.RayRegeneration,on => { g.RayRegeneration = on; SaveGraphics(g); },false);
    }
    SettingRow RayTracingLine(RowsNow n) {
        var g = n.G; var gpu = hardware == null ? null : hardware.Preferred;
        var row = Line(n,"ray_tracing_mode",M("menu.rt"),M("menu.rt.help"),EffectOf("ray_tracing_mode")).Locked(Traces ? null : M("menu.rt.no_dxr"))
            .Turn(M("off"),M("on"),n.Traced,on => { g.RayTracingMode = on ? "dxr" : "off"; SaveGraphics(g); },Traces && !ArcRt.OffByDefault(gpu));
        var noDxr = ConfigReasons.Dxr(gpu,n.Caps);
        if (noDxr != null) row.Warns(noDxr.Text(locale));
        if (!Traces) row.Note(T("rtNoDxrWarning"));
        else if (ArcRt.OffByDefault(gpu)) row.Note(T("arcRtOff"));
        int at = n.Fit == null ? -1 : n.Fit.Parts.IndexOf(VramFit.Rays);
        if (at >= 0 && gpu != null && gpu.VideoGiB <= Tuning.SmallCard) row.Note(T("rtSmallCard",FitGb(n.Fit.Costs[at] / 1024.0)));
        return Costs(n,row,VramFit.Rays);
    }
    SettingRow OffLightLine(RowsNow n) {
        if (n.Traced) return null;
        var g = n.G; var words = GraphicsSettings.RtOffLights;
        int uniform = Array.IndexOf(words,"uniform");
        return KeyedLine(n,"rt_off_light","menu.rt_off_light").Turn(M("off"),M("on"),g.RtOffLight == "uniform",on => { g.RtOffLight = words[on ? uniform : 1 - uniform]; SaveGraphics(g); },true);
    }

    void GenerationRows(Dictionary<string,Func<RowsNow,SettingRow>> all) {
        all["frame_rate"] = RateLine;
        all["frame_rate_cap_frames"] = CapFramesLine;
        all["frame_rate_vrr"] = n => KeyedLine(n,"frame_rate_vrr","menu.vrr_cap").Turn(M("off"),M("on"),n.G.FrameRateVrr,on => { n.G.FrameRateVrr = on; SaveGraphics(n.G); },false);
        all["background_frame_cap"] = BackgroundLine;
        all["frame_generation"] = GenerationLine;
        all["frame_generator"] = GeneratorLine;
        all["frame_generation_auto"] = AutoLine;
        all["reflex"] = ReflexLine;
        all["frame_warp"] = WarpLine;
        all["frame_warp_reach"] = n => !WarpOn(n) ? null : WarpRow(n,"frame_warp_reach").Steps(GraphicsSettings.FrameWarpReaches.Select(FrameWarpReachText).ToArray(),
            Math.Max(0,Array.IndexOf(GraphicsSettings.FrameWarpReaches,n.G.FrameWarpReach)),i => { n.G.FrameWarpReach = GraphicsSettings.FrameWarpReaches[i]; SaveGraphics(n.G); },
            Array.IndexOf(GraphicsSettings.FrameWarpReaches,GraphicsSettings.FrameWarpReachDefault));
        all["frame_warp_edges"] = n => !WarpOn(n) ? null : WarpRow(n,"frame_warp_edges").Segments(FrameWarpEdgeChoices(),
            Math.Max(0,Array.IndexOf(GraphicsSettings.FrameWarpEdgeFills,n.G.FrameWarpEdges)),i => { n.G.FrameWarpEdges = GraphicsSettings.FrameWarpEdgeFills[i]; SaveGraphics(n.G); },
            Array.IndexOf(GraphicsSettings.FrameWarpEdgeFills,"mirror"));
        all["mfg_unlocker"] = UnlockerLine;
        all["dlss_fg_rtx2030"] = RouteLine;
        all["xefg_mfg"] = XefgLine;
    }
    SettingRow RateLine(RowsNow n) {
        var g = n.G; var s = Setting("frame_rate");
        bool displayed = CapFrames.Effective(g);
        var rates = GraphicsSettings.MenuFrameRates;
        var row = Line(n,"frame_rate",GameMenu.RateLabel(locale.Code,false,displayed),GameMenu.RateLabel(locale.Code,true,displayed),EffectOf("frame_rate_cap")).Locked(MenuLock(s))
            .Steps(rates.Select(r => r == null ? M("menu.rate.own") : r == "0" ? GameMenu.Choice("unlocked",locale.Code) : RateText(r)).ToArray(),Array.IndexOf(rates,g.MenuFrameRate),
                i => { g.MenuFrameRate = rates[i]; SaveGraphics(g); },rates.Length - 1);
        row.Lit = Enumerable.Range(0,rates.Length).ToArray();
        return row.Note(CapFrames.Series(locale.Code,M("menu.cap_frames.series"),g.MenuFrameRate,g.FrameGeneration,displayed));
    }
    string RateText(string rate) { return GameMenu.Format(M("menu.background_cap.fps"),rate); }
    SettingRow CapFramesLine(RowsNow n) {
        var g = n.G;
        if (!CapFrames.Offered() || !(Generators(n) || CapFrames.Limited(g.MenuFrameRate))) return null;
        return Line(n,"frame_rate_cap_frames",M(CapFrames.MenuKey),M(CapFrames.MenuKey + ".help"),EffectOf(CapFrames.Field))
            .Locked(CapFrames.Lock(Environment.GetEnvironmentVariable(CapFrames.Env),M("menu.status.forced")))
            .Segments(new[]{M(CapFrames.ChoiceKeys[0]),M(CapFrames.ChoiceKeys[1])},CapFrames.Effective(g) ? 0 : 1,i => {
                CapFrames.Set(g,i == 0); SaveGraphics(g);
                if (!demo && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"The frame-rate limit counts the " + GraphicsSettings.CapFramesWords[i] + " frames, chosen by the player");
            },0);
    }
    SettingRow BackgroundLine(RowsNow n) {
        var g = n.G; var caps = GraphicsSettings.BackgroundCaps;
        var labels = caps.Select(fps => fps == 0 ? M("off") : RateText(fps.ToString(locale.Culture))).ToArray();
        return KeyedLine(n,"background_frame_cap","menu.background_cap").Segments(labels,Math.Max(0,Array.IndexOf(caps,g.BackgroundCap)),i => { g.BackgroundCap = caps[i]; SaveGraphics(g); },0);
    }

    bool Generators(RowsNow n) { return n.Made.Dlss || n.Made.Fsr || n.Made.Available["xess"]; }
    internal const string GeneratedWithFlowVariable = "COROQ_MIDDLE_IMAGE_GENERATED", GeneratedWithFlowUnlessSaid = "every", XessWithFlow = "COROQ_XEFG_MIDDLE", StreamlineWithFlow = "COROQ_SL_MIDDLE", AmdWithFlow = "COROQ_FSR_MIDDLE", AutoBesideXess = "COROQ_MIDDLE_IMAGE_BESIDE_XESS";
    static string GeneratedWithFlow() {
        string said = (Environment.GetEnvironmentVariable(GeneratedWithFlowVariable) ?? "").Trim().ToLowerInvariant();
        if (said == "" || said == "auto") return GeneratedWithFlowUnlessSaid;
        return said == "on" || said == "true" ? "1" : said == "dlss" || said == "dlss-2x" || said == "1" ? said : "0";
    }
    static bool MeansOn(string variable) {
        return new[]{"1","on","true"}.Contains((Environment.GetEnvironmentVariable(variable) ?? "").Trim().ToLowerInvariant());
    }
    static bool Unsaid(string variable) { return string.IsNullOrWhiteSpace(Environment.GetEnvironmentVariable(variable)); }
    bool GoesWith(string what,RowsNow n) {
        if (what == "generated") return GeneratedWithFlow() != "0";
        if (what == "neural") return (Unsaid("COROQ_MIDDLE_IMAGE_NEURAL") || MeansOn("COROQ_MIDDLE_IMAGE_NEURAL")) && !MeansOn("COROQ_NR_ASYNC");
        if (what == "regeneration") return MeansOn(RegenerationWithFlowVariable);
        return what == "generator" ? GeneratorGoes(n) : what == "room" && RoomForBoth(n);
    }
    internal const string RegenerationWithFlowVariable = "COROQ_MIDDLE_IMAGE_FSR_RR";
    bool GeneratorGoes(RowsNow n) {
        string with = GeneratedWithFlow(), asked = n.G.FrameGenerator;
        if (with == "0" || with == "1") return with == "1";
        string by = n.Made.Generator(n.G.FrameGeneration,asked == "dlss" && !n.Made.Dlss ? null : asked);
        if (by == "dlss") return (n.Made.RouteOn ? MeansOn(StreamlineWithFlow) : n.Made.RtxSeries >= 40) && (with != "dlss-2x" || n.G.FrameGeneration == "2x");
        if (with != GeneratedWithFlowUnlessSaid) return false;
        return by == "xess" ? Product.Enabled(XessWithFlow) : !FrameGen.AmdAsked || MeansOn(AmdWithFlow);
    }
    internal static bool RoomForTests;
    bool RoomForBoth(RowsNow n) {
        var gpu = AdapterSettings.Enabled && !RoomForTests ? SettingsGpu : null;
        if (gpu == null || gpu.vram <= 0) return true;
        return FlowByRoom(gpu,n) ? RoomForFlow(n) : MemoryLeft(gpu,n.G) >= MiddleFromMb;
    }
    SettingRow GenerationLine(RowsNow n) {
        var g = n.G; var f = n.Made; var s = Setting("frame_generation");
        string generator = g.FrameGenerator, chosen = g.FrameGeneration;
        string engineSays; f.EngineReason.TryGetValue("dlss",out engineSays);
        var words = FrameGen.Choices;
        var keys = words.Select(c => f.Locked(c,generator)).ToArray();
        var reasons = keys.Select(key => key == null ? null : key == "fgMfgOff" ? T(key,M("menu.mfg_unlocker"))
            : (key == "fgNoDlss" || key == "fgNotOffered" && !f.Dlss && generator == "dlss") && engineSays != null ? T(key) + " (" + engineSays + ")" : T(key)).ToArray();
        var labels = words.Select(c => c == "off" ? M("off") : c == "dynamic" ? M("fg.dynamic") : "\u00D7" + FrameGen.Multiplier(c)).ToArray();
        var kept = Enumerable.Range(0,words.Length).Where(i => reasons[i] == null || words[i] == chosen).ToArray();
        string help = LatencyMaker() == null ? CatalogueHelp(s) : M("ui.help.fg_other");
        var row = Line(n,"frame_generation",GameMenu.Label(s,locale.Code,false),help,EffectOf("frame_generation")).Locked(MenuLock(s))
            .Steps(kept.Select(i => labels[i]).ToArray(),Array.FindIndex(kept,i => words[i] == chosen),i => {
                g.FrameGeneration = words[kept[i]]; SaveGraphics(g); MfgConfigWritten(g);
            },0);
        if (kept.Length < 2) row.Locked(reasons.FirstOrDefault(r => r != null));
        var suspended = ConfigReasons.AutoSuspended(n.Caps,SettingsGpu);
        foreach (var w in f.Warnings(chosen,generator).Where(w => suspended == null || !BaseWarnings.Contains(w[0])))
            row.Warns(w[0] == "fgWarnCard" ? T("fgWarnCard",w[1] == "dyn" ? M("fg.dynamic") : w[1],w[2]) : T(w[0]));
        if (suspended != null) row.Note(suspended.Text(locale));
        if (GenerationPaused(home,AdapterSettings.Enabled ? SettingsGpu : null,g)) row.Note(M("menu.fg_lost"));
        string native = FrameGen.NativeUpscaler(chosen,g.Upscaler,n.Automatic);
        if (native != null) row.Note(T("fgNative",GameMenu.Choice(native,locale.Code)));
        if (f.AmdDriverCanPace(SettingsGpu,g)) row.Note(GameMenu.Format(M("fg.amd_driver_paces"),T("displayTearing")));
        if (f.RouteOn && f.RouteBound != null && FrameGen.Multiplier(chosen) >= 3 && f.Generator(chosen,generator) == "dlss" && f.Locked(chosen,generator) == null) row.Note(T("fgRouteStepDown"));
        var hags = ConfigReasons.Hags(f,chosen,generator);
        if (hags != null) row.Warns(hags.Text(locale));
        foreach (var refused in Enumerable.Range(0,words.Length).Where(i => reasons[i] != null && !(f.NoDlssOnRtx && keys[i] == f.NoDlssKey) && !(hags != null && keys[i] == "fgNeedsHags")).GroupBy(i => reasons[i]))
            row.Note(T("pair",Listed(refused.Select(i => labels[i])),refused.Key));
        if (f.NoDlssOnRtx) {
            row.Note(f.RouteWarped ? T("pair","DLSS",T(f.NoDlssKey)) : T(f.NoDlssKey));
            if (f.Fsr && !f.RunsFsr2(chosen,generator)) row.Fixes(T("fgUseFsr"),delegate {
                g.FrameGeneration = "2x";
                if (g.FrameGenerator == "dlss") g.FrameGenerator = null;
                SaveGraphics(g); MfgConfigWritten(g);
            });
        }
        if (f.ExperimentalOn(chosen,generator)) row.Flag = T("fgExperimental");
        return Costs(n,row,"frame_generation");
    }
    SettingRow GeneratorLine(RowsNow n) {
        if (!Generators(n)) return null;
        var g = n.G; var f = n.Made; var s = Setting("frame_generator");
        string asked = g.FrameGenerator, chosen = g.FrameGeneration;
        string dlssWhy = !f.Dlss ? T(f.MissingKey("dlss")) : f.DlssNeedsHags ? T("fgNeedsHags") : null;
        if (AdapterSettings.Enabled && !n.Nvidia) dlssWhy = M("panel.nvidia_only");
        else if (AdapterSettings.Enabled && (f.RouteOff || f.RouteWarped)) dlssWhy = T(f.NoDlssKey);
        else if (AdapterSettings.Enabled && f.RtxSeries < 40 && !f.RouteOn && !f.Dlss) dlssWhy = M("panel.fg_native");
        var why = new Dictionary<string,string> { {"dlss",dlssWhy}, {"fsr",f.Fsr ? null : T(f.MissingKey("fsr"))},
            {"xess",f.Available["xess"] ? null : f.EngineReason.ContainsKey("xess") ? EngineOffer.Why(f.XessOffer.ReasonId,f.EngineReason["xess"],k => T(k)) : T(f.NoXessKey)} };
        string running = asked ?? f.Generator(n.Generates ? chosen : "2x",null);
        var words = FrameGen.Asked.Where(w => why[w] == null || w == running).ToArray();
        if (words.Length < 2 && asked == null && !f.XessWarped) return null;
        var row = Line(n,"frame_generator",GameMenu.Label(s,locale.Code,false),CatalogueHelp(s),EffectOf("frame_generator")).Locked(MenuLock(s))
            .Segments(words.Select(w => GameMenu.Choice(w,locale.Code)).ToArray(),Array.IndexOf(words,running),i => { g.FrameGenerator = words[i]; SaveGraphics(g); }).Without(words.Select(w => why[w]).ToArray());
        string[] waits;
        if (GraphicsSettings.NextStartValues.TryGetValue("frame_generator",out waits) && waits.Contains(running)) row.When = SettingRow.Next;
        row.Set = asked != null;
        row.Clear = delegate { g.FrameGenerator = null; SaveGraphics(g); };
        var missing = ConfigReasons.FsrMissing(f,chosen,asked,demo || Engine.HasFsr(Engine.Folder));
        if (asked != null) row.Warns(missing == null ? why[asked] : missing.Text(locale));
        else if (missing != null) row.Note(missing.Text(locale));
        foreach (var said in new[]{ConfigReasons.Unchecked(f,chosen,asked),ConfigReasons.XessNext(chosen,f.Generator(chosen,asked),n.Caps)}) if (said != null) row.Note(said.Text(locale));
        foreach (string w in FrameGen.Asked.Where(w => !words.Contains(w) && (w == "dlss" ? f.RtxSeries > 0 : w != "fsr" || missing == null))) row.Note(T("pair",GameMenu.Choice(w,locale.Code),why[w]));
        return row;
    }
    SettingRow AutoLine(RowsNow n) {
        if (!Generators(n)) return null;
        var g = n.G; string variable = Environment.GetEnvironmentVariable(FgAuto.Env);
        return Line(n,"frame_generation_auto",M(FgAuto.MenuKey),M(FgAuto.MenuKey + ".help"),EffectOf(FgAuto.Field)).Locked(FgAuto.Lock(variable,M("menu.status.forced")))
            .Turn(M("off"),M("on"),FgAuto.Effective(g,variable),on => {
                FgAuto.Set(g,on); SaveGraphics(g);
                if (!demo && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Frame generation's automatic mode turned " + (on ? "on" : "off") + " by the player");
            },false);
    }
    SettingRow ReflexLine(RowsNow n) {
        if (AdapterSettings.Enabled && SettingsGpu == null) return null;
        var g = n.G; var s = Setting("reflex");
        string maker = LatencyMaker();
        if (LowLatency.Beside(maker)) return OwnLatencyLine(n,maker);
        var levels = new[]{M("off"),M("on"),GameMenu.Choice("boost",locale.Code)};
        if (maker != null) {
            var caps = LatencyCapabilities();
            bool boost = LowLatency.HasBoost(maker);
            var said = Line(n,"reflex",M(LowLatency.NameKey(maker)),M(LowLatency.HelpKey(maker)),EffectOf("reflex")).Locked(LatencyLock(maker)).Locked(MenuLock(s));
            int at = LatencyAt(maker,g,n.Made);
            if (boost) said.Segments(levels,at,i => { LowLatency.Choose(g,maker,i); SaveGraphics(g); },1);
            else said.Turn(levels[0],levels[1],at > 0,on => { LowLatency.Choose(g,maker,on ? 1 : 0); SaveGraphics(g); },true);
            string waits = LowLatency.WaitNote(maker,caps,at > 0,M);
            if (LowLatency.Waits(maker,caps,LatencyByXess(maker,g,n.Made),Environment.GetEnvironmentVariable)) said.When = SettingRow.Next;
            string sample = LowLatency.Sample(maker,caps,AntiLagReporting,M);
            if (sample != null) said.Fact(M("menu.antilag.sample"),sample);
            if ((at == 0 || said.Lock != null) && FramesKeepOurs(g,n.Made)) said.Note(M("menu.latency.with_fg"));
            if (said.Lock != null) return said;
            if (!boost) said.Note(M("menu.latency.no_boost"));
            if ((maker != LowLatency.Xell || at == 0) && XessGenerates(g,n.Made)) said.Note(M("menu.xell.with_xess"));
            return said.Note(playing ? waits : null);
        }
        string whyNot = ReflexWhyNot(n.Nvidia,n.Caps);
        if (!n.Nvidia) return null;
        bool shown = whyNot == null;
        bool xess = XessGenerates(g,n.Made);
        string held = shown && n.Generates && !xess ? M("menu.reflex.with_fg") : null;
        int shownAt = ReflexShown(g.Reflex,shown), from = held != null && shownAt > 0 ? 1 : 0;
        return Line(n,"reflex",GameMenu.Label(s,locale.Code,false),CatalogueHelp(s),EffectOf("reflex")).Locked(MenuLock(s)).Locked(whyNot)
            .Segments(levels.Skip(from).ToArray(),shownAt - from,i => { g.Reflex = GraphicsSettings.Reflexes[i + from]; SaveGraphics(g); },1 - from)
            .Without(from > 0 ? null : new[]{held,null,null}).Note(held)
            .Note(shown && xess ? M("menu.xell.with_xess") : null);
    }
    SettingRow AntiLagLine(RowsNow n) {
        antiLagSeen = AntiLagSample(n.Caps);
        if (LowLatency.OneRow || !AntiLagShown(n.Caps)) return null;
        var g = n.G; string state = antiLagSeen;
        bool locked = state == "bypassed" || state == "unavailable" || state == "failed";
        var row = KeyedLine(n,AntiLagRow,"menu.antilag");
        if (state != null) {
            string word = M(state == "on" || state == "off" ? state : state == "unavailable" ? "unknown" : "menu.antilag." + state) + (state == "bypassed" ? " (COROQ_ANTILAG2=0)" : "");
            row.Fact(M("menu.antilag.sample"),word);
            if (locked) row.Locked(word);
        }
        if (Product.Enabled("COROQ_ANTILAG_WARNING") && !locked && g.AntiLag) row.Warns(T("antiLagAdvice"));
        return row.Turn(M("off"),M("on"),g.AntiLag && !locked,on => { g.AntiLag = on; SaveGraphics(g); },true);
    }
    static bool WarpOn(RowsNow n) { return n.G.FrameWarp && n.Upscaled; }
    SettingRow WarpRow(RowsNow n,string id) {
        var row = KeyedLine(n,id,"menu." + id);
        if (ConfigReasons.WarpAtNextStart(n.Caps)) row.When = SettingRow.Next;
        return row;
    }
    SettingRow WarpLine(RowsNow n) {
        if (!n.Upscaled) return null;
        var g = n.G;
        var row = WarpRow(n,"frame_warp").Turn(M("off"),M("on"),g.FrameWarp,on => { g.FrameWarp = on; SaveGraphics(g); },false);
        if (NvidiaFiles.Enabled && g.FrameWarp && n.Caps != null && !CapabilitiesStale()) {
            bool repair; var said = ConfigReasons.FrameWarp(n.Caps,out repair);
            if (said != null && !(repair && NvidiaState(NvidiaFiles.FrameWarp) == NvidiaFiles.State.Verified)) { row.Warns(said.Text(locale)); if (repair) row.Fixes(T("repair"),RepairEngine); }
        }
        return Costs(n,row,"frame_warp");
    }
    SettingRow UnlockerLine(RowsNow n) {
        var g = n.G; var f = n.Made; bool packaged = demo || MfgUnlocker.Packaged(Engine.Folder);
        if (AdapterSettings.Enabled && (!n.Nvidia || f.RtxSeries != 40 || !f.Dlss || !packaged)) return null;
        string variable = Environment.GetEnvironmentVariable(MfgUnlocker.Env), forced = MfgUnlocker.Lock(variable,M("menu.status.forced"));
        bool on = MfgUnlocker.Effective(g,variable);
        var said = MfgUnlocker.Status(f.MfgReport,SettingsGpu,on,packaged);
        if (forced == null && (said != null && said[0] == "mfgRtx2030Route" || DlssFgRtx2030.Card(f.Tier,f.RtxSeries))) return null;
        var row = KeyedLine(n,"mfg_unlocker","menu.mfg_unlocker").Locked(forced).Note(T("mfgHint")).Note(MfgStatusText(said));
        var mark = MfgUnlocker.Shown(current,g);
        if (mark != null) { row.Warns(T(MfgFallbackKey(mark.cause))); if (forced == null) row.Fixes(T("mfgReactivate"),delegate { MfgReactivate(current); RefreshSection(); }); }
        return row.Turn(M("off"),M("on"),on,v => {
            if (v) { MfgReactivate(current); RefreshSection(); return; }
            MfgUnlocker.Set(g,false); SaveGraphics(g);
            if (!demo && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"MFG Unlocker turned off by the player for the next session");
        },false);
    }
    SettingRow RouteLine(RowsNow n) {
        var g = n.G; var f = n.Made;
        if (!RouteOffered(f)) return null;
        string forced = DlssFgRtx2030.Lock(Environment.GetEnvironmentVariable(DlssFgRtx2030.Env),M("menu.status.forced")), why = DlssFgRtx2030.FailedWhy(f.Route);
        Action<bool> turn = v => {
            DlssFgRtx2030.Set(g,v);
            if (v && current != null && current.routeFallback != null) { current.routeFallback = null; Persist(); }
            SaveGraphics(g);
            if (!demo && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"DLSS frame generation on an RTX 20 or 30 (unofficial) turned " + (v ? "on" : "off") + " by the player for the next session");
        };
        var row = Line(n,"dlss_fg_rtx2030",M(DlssFgRtx2030.MenuKey),M(DlssFgRtx2030.MenuKey + ".help"),EffectOf("dlss_fg_rtx2030")).Locked(forced).Turn(M("off"),M("on"),DlssFgRtx2030.On(g),turn,true);
        var refused = ConfigReasons.RouteRefused(f.Route,SettingsGpu,ConfigReasons.EngineTakesFsr2(n.Caps));
        if (refused != null) row.Note(refused.Text(locale)); else if (why != null) row.Note(T("dlssFg2030Failed",T(why)));
        if (f.RouteWarped) row.Note(T(FrameGen.WarpKey));
        if (DlssFgRtx2030.ThirdParty(f.Route,demo ? null : Engine.Folder)) row.Warns(T("dlssFg2030ThirdParty"));
        var mark = DlssFgRtx2030.Shown(current,g);
        if (mark != null) { row.Warns(T(RouteFallbackKey(mark.cause))); if (forced == null) row.Fixes(T("mfgReactivate"),delegate { turn(true); }); }
        return row;
    }
    SettingRow XefgLine(RowsNow n) {
        var g = n.G; var f = n.Made; string variable = Environment.GetEnvironmentVariable(XefgMfg.Env);
        if (g.FrameGenerator != "xess" || f.Intel == true || !f.Available["xess"]) return null;
        var row = Line(n,"xefg_mfg",M(XefgMfg.MenuKey),M(XefgMfg.MenuKey + ".help"),EffectOf(XefgMfg.Field)).Locked(XefgMfg.Lock(variable,M("menu.status.forced")))
            .Turn(M("off"),M("on"),XefgMfg.Effective(g,variable),on => {
                XefgMfg.Set(g,on); SaveGraphics(g);
                if (!demo && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"XeSS frame generation at x3 and x4 (unofficial) turned " + (on ? "on" : "off") + " by the player for the next session");
            },false);
        var said = XefgMfg.Status(f.XefgReport);
        return said == null ? row : row.Note(T(said[0],said[1] != null ? T(said[1]) : said[2] ?? ""));
    }

    void DetailRows(Dictionary<string,Func<RowsNow,SettingRow>> all) {
        all["texture_detail"] = n => {
            var g = n.G; var s = Setting("texture_detail");
            var order = Enumerable.Range(0,GraphicsSettings.TextureDetails.Length).Reverse().ToArray();
            var row = Line(n,s.Key,GameMenu.Label(s,locale.Code,false),CatalogueHelp(s),EffectOf("texture_detail")).Locked(MenuLock(s))
                .Steps(order.Select(i => GameMenu.Choice(s.Choices[i],locale.Code)).ToArray(),Array.FindIndex(order,i => GraphicsSettings.TextureDetails[i] == g.TextureDetail),
                    i => { g.TextureDetail = GraphicsSettings.TextureDetails[order[i]]; SaveGraphics(g); },order.Length - 1);
            var rebar = ConfigReasons.Rebar(hardware,"textureDetail");
            return rebar == null ? row : row.Note(rebar.Text(locale));
        };
        all["anisotropic_filtering"] = n => {
            var g = n.G; string forced = AnisotropyForced(Environment.GetEnvironmentVariable(AnisotropyVariable));
            return KeyedLine(n,"anisotropic_filtering","menu.anisotropy").Locked(forced == null ? null : ForcedBy(AnisotropyVariable))
                .Segments(AnisotropyChoices(),Math.Max(0,Array.IndexOf(GraphicsSettings.Anisotropies,forced ?? g.Anisotropy)),i => { g.Anisotropy = GraphicsSettings.Anisotropies[i]; SaveGraphics(g); },0);
        };
        all["texture_sharpness"] = n => {
            var g = n.G; var words = GraphicsSettings.TextureSharpnesses; string forced = TextureSharpnessForced(Environment.GetEnvironmentVariable(TextureSharpnessVariable));
            return KeyedLine(n,"texture_sharpness","menu.texture_sharpness").Locked(forced == null ? null : ForcedBy(TextureSharpnessVariable))
                .Segments(TextureSharpnessChoices(),Array.IndexOf(words,forced ?? g.TextureSharpness),i => { g.TextureSharpness = words[i]; SaveGraphics(g); },
                    Array.IndexOf(words,GraphicsSettings.TextureSharpnessDefault));
        };
        all["rain_fix"] = n => KeyedLine(n,"rain_fix","menu.rain_fix").Turn(M("off"),M("on"),n.G.RainFix,on => { n.G.RainFix = on; SaveGraphics(n.G); },GraphicsSettings.Defaults().RainFix);
        all["first_person"] = n => KeyedLine(n,"first_person","menu.first_person").Turn(M("off"),M("on"),n.G.FirstPerson,on => { n.G.FirstPerson = on; SaveGraphics(n.G); },false);
        all["first_person_fov"] = n => !n.G.FirstPerson ? null : FieldLine(n,"first_person_fov","menu.first_person_fov",GraphicsSettings.FirstPersonFovs,n.G.FirstPersonFov,d => n.G.FirstPersonFov = d);
        all["fov_on_foot"] = n => FieldLine(n,"fov_on_foot","menu.fov_on_foot",GraphicsSettings.CameraFovs,n.G.FovOnFoot,d => n.G.FovOnFoot = d);
        all["fov_vehicle"] = n => FieldLine(n,"fov_vehicle","menu.fov_vehicle",GraphicsSettings.CameraFovs,n.G.FovVehicle,d => n.G.FovVehicle = d);
        foreach (string key in new[]{"motion_blur_limit","motion_blur_scale"}) {
            var s = Setting(key);
            all[key] = n => n.G.TitleChoice("motion_blur",Setting("motion_blur").Choices) == "off" ? null : CatalogueLine(n,s);
        }
    }
    SettingRow FieldLine(RowsNow n,string id,string key,int[] fields,int now,Action<int> put) {
        return KeyedLine(n,id,key).Steps(fields.Select(Degrees).ToArray(),Math.Max(0,Array.IndexOf(fields,now)),i => { put(fields[i]); SaveGraphics(n.G); },0);
    }

    const string TextureBudgetVariable = "COROQ_TEXTURE_BUDGET";
    void MemoryRows(Dictionary<string,Func<RowsNow,SettingRow>> all) {
        all["texture_budget"] = n => {
            var g = n.G; var words = GraphicsSettings.TextureBudgets; string forced = Environment.GetEnvironmentVariable(TextureBudgetVariable);
            return Line(n,"texture_budget",M("panel.texture_budget"),M("panel.help.texture_budget"),EffectOf("texture_budget")).Locked(LockOf(TextureBudgetVariable))
                .Segments(words.Select(w => M("texture_budget." + w)).ToArray(),Math.Max(0,Array.IndexOf(words,Given(TextureBudgetVariable) ? forced.Trim().ToLowerInvariant() : g.TextureBudget)),
                    i => { g.TextureBudget = words[i]; SaveGraphics(g); },0);
        };
        all["alias_share"] = n => {
            var g = n.G; var words = GraphicsSettings.AliasShares; int at = Math.Max(0,Array.IndexOf(words,g.AliasShare));
            var row = Line(n,"alias_share",M("panel.alias_share"),M("panel.help.alias_share"),EffectOf("alias_share")).Locked(LockOf("COROQ_ALIAS_SHARE"))
                .Segments(new[]{M("menu.sw.auto"),M("on"),M("off")},at,i => { g.AliasShare = words[i]; SaveGraphics(g); },0);
            return AliasShareWarned(hardware == null ? null : hardware.Preferred,words[at]) ? row.Warns(T("aliasShareWarn",M("on"),M("menu.sw.auto"))) : row;
        };
        all["vram_limit_mb"] = LimitLine;
        all["prefs.streamBudget"] = n => {
            int[] steps = Tuning.StreamBudgetsFor(n.Console).OrderBy(v => v).ToArray();
            var row = Line(n,"prefs.streamBudget",T("streamBudget"),T("streamBudgetHint"),SettingRow.Next);
            row.Held = false;
            row.Turns(steps.Select(v => v == 0 ? T("budgetGame") : BudgetText(v)).ToArray(),Array.IndexOf(steps,Tuning.Floored(prefs.streamBudget,n.Console)),i => { prefs.PickStream(steps[i]); Persist(); RefreshSection(); },Array.IndexOf(steps,0));
            if (Tuning.Floored(prefs.streamBudget,n.Console) != prefs.streamBudget) row.Note(StreamRaised(prefs.streamBudget));
            else if (!prefs.streamPicked && prefs.streamTuned.HasValue) row.Note(T("chosenForPc"));
            var rebar = ConfigReasons.Rebar(hardware,"streamBudget");
            return rebar == null ? row : row.Note(rebar.Text(locale));
        };
        all["prefs.cardBudget"] = n => {
            var row = Line(n,"prefs.cardBudget",T("cardBudget"),T("cardBudgetHint"),SettingRow.Next); row.Held = false;
            return BudgetSteps(row,T("budgetSystem"),prefs.cardBudget,mib => { prefs.cardBudget = mib; Persist(); RefreshSection(); });
        };
    }
    SettingRow BudgetSteps(SettingRow row,string auto,int value,Action<int> save) {
        int capacity = VideoBudget.Capacity(SettingsGpu);
        var steps = (VideoBudget.Wide ? VideoBudget.Steps(capacity) : Preferences.CardBudgets).Union(value > 0 ? new[]{value} : new int[0]).OrderBy(v => v).ToArray();
        row.Turns(steps.Select(v => v == 0 ? auto : BudgetText(v)).ToArray(),Array.IndexOf(steps,value),i => save(steps[i]),Array.IndexOf(steps,0));
        if (VideoBudget.Wide && capacity >= VideoBudget.Minimum && row.Free) row.Own = () => ExactMib(row.Label,capacity,value,save);
        return row;
    }
    SettingRow LimitLine(RowsNow n) {
        var g = n.G; bool global = prefs.cardBudget > 0;
        var row = Line(n,"vram_limit_mb",M("panel.limit"),M("panel.limit_help"),EffectOf("vram_limit_mb")).Locked(global ? M("panel.global_budget") : null);
        BudgetSteps(row,M("menu.prompts.auto"),AdapterSettings.Limit(global ? prefs.cardBudget : 0,g.VramLimit),mib => { g.VramLimit = mib; SaveGraphics(g); });
        var fit = n.Fit; var card = fit == null ? null : FitCard(g);
        if (card == null) return row;
        row.Fact(T("vramFit"),T("vramFitValue",FitRange(fit),FitGb(fit.Budget / 1024.0)),true);
        for (int i = 0; i < fit.Parts.Count; i++) row.Fact(FitPart(fit.Parts[i],card),T("gigabytes",FitGb(fit.Costs[i] / 1024.0)));
        foreach (string said in FitWords(fit)) if (fit.Verdict == "over" || fit.Tight || fit.HeavyPreset) row.Warns(said); else row.Note(said);
        row.Note(LastRunWords(fit));
        var least = VramFit.Choice.Of(g,SettingsGpu);
        var trims = fit.Verdict == "over" && n.Edit ? VramFit.Reduce(card,least) : new List<string>();
        row.Note(ReduceTells(trims,least));
        return trims.Count == 0 ? row : row.Fixes(T("vramFitReduce"),delegate { ReduceToFit(g,trims,least); });
    }
}
}
