// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text.RegularExpressions;

namespace Coroq {
internal sealed class RowsNow {
    internal GameEntry Game;
    internal GraphicsSettings G;
    internal Dictionary<string,object> Caps;
    internal FrameGen Made;
    internal bool Edit, Nvidia, Dlss, Fsr, Upscaled, DlssPicked, FsrPicked, Generates, Traced;
    internal string Console, Text, Shape, Automatic, Running;
    internal Dictionary<string,string> UpscalerLocks;
    internal Display Screen;
    internal int Width, Height, Context;
    internal OutputShapes.OutputPlan Plan;
    internal VramFit.Result Fit;
    internal TrueKeys TrueKeys;
    internal bool KeysTaken;
    internal bool Hdr { get { return G.DisplayHdr != "off"; } }
    internal RowsNow With(GraphicsSettings g) { var n = (RowsNow)MemberwiseClone(); n.G = g; return n; }
}

internal sealed partial class Shell {
    Dictionary<string,Func<RowsNow,SettingRow>> rowMakers;
    static readonly Regex Aside = new Regex(@"\s*[(（][^()（）]*[)）]\s*$",RegexOptions.Compiled);

    Dictionary<string,Func<RowsNow,SettingRow>> RowMakers() {
        if (rowMakers != null) return rowMakers;
        var all = new Dictionary<string,Func<RowsNow,SettingRow>>();
        PictureRows(all); GenerationRows(all); DetailRows(all); MemoryRows(all); ScreenRows(all);
        KeyRowMakers(all); PadRowMakers(all); PanelRows(all); SystemRows(all); QolRowMakers(all);
        all[MenuMap.Preset] = PresetRow; all[AntiLagRow] = AntiLagLine; all[PictureLook.Row] = LookLine;
        return rowMakers = all;
    }

    RowsNow RowsFor(GameEntry game) {
        qolSnapshot = null;
        var g = CurrentGraphics();
        GameMenu.RightClickFree = (SwitchKeys.Forced(SwitchKeys.Find(GameMenu.RightClickKey)) ?? g.SwitchWord(GameMenu.RightClickKey)) != "off";
        return RowsFor(game,g);
    }
    RowsNow RowsFor(GameEntry game,GraphicsSettings g) {
        string folder = Engine.Folder;
        var n = new RowsNow { Game = game, G = g, Edit = !g.ReadOnly, Caps = EngineCapabilities(), Nvidia = NvidiaCard(), Console = NextConsole(g), Text = OverlayText(),
            Screen = GameMonitor(g), Plan = OutputPlanNow(g), Context = KeyContextNow, Fit = FitOf(g), TrueKeys = TrueKeysOf(game) };
        n.Width = n.Screen == null ? 0 : n.Screen.Width; n.Height = n.Screen == null ? 0 : n.Screen.Height;
        n.Dlss = (AdapterSettings.Enabled ? AdapterSettings.Rtx(SettingsGpu,n.Caps) : n.Nvidia) && (demo || Engine.HasDlss(folder));
        n.Fsr = demo || Engine.HasFsr(folder);
        n.UpscalerLocks = UpscalerLocks(n.Caps);
        n.Automatic = AutoTakes(n.UpscalerLocks);
        n.Made = Offered(n.Fsr,g);
        consoleValues = demo ? DemoConsoleValues() : game != null ? ConsoleValues.Take(TitleHome(game)) : null;
        return Chosen(n);
    }
    RowsNow Chosen(RowsNow n) {
        var g = n.G;
        n.Shape = OutputShapes.ShapeOf(g);
        n.Upscaled = GraphicsSettings.Upscales(g.Upscaler);
        n.Running = g.Upscaler == GraphicsSettings.Auto || g.Upscaler == null ? n.Automatic : g.Upscaler;
        n.DlssPicked = n.Running == "dlss" && (!AdapterSettings.Enabled || n.Dlss && EngineOffer.Upscaler(n.Caps,"dlss").Available != false);
        n.FsrPicked = FsrSelected(g.Upscaler,n.Automatic);
        n.Generates = g.FrameGeneration != "off";
        n.Traced = g.RayTracingMode != "off" && Traces;
        n.KeysTaken = n.TrueKeys != null && (SwitchKeys.Forced(SwitchKeys.Find(TrueKeys.Key)) ?? g.SwitchWord(TrueKeys.Key)) != TrueKeys.Ours;
        return n;
    }
    const string AntiLagRow = "anti_lag";
    bool Traces { get { var gpu = hardware == null ? null : hardware.Preferred; return gpu == null || gpu.Dxr11; } }

    SettingRow MakeRow(string id,RowsNow n) {
        var row = RowOfId(id,n);
        if (row != null && n.KeysTaken) row.Lock = WithTrueKeys(id) ?? row.Lock;
        var by = row == null || row.Lock != null ? null : HeldApart(id,n);
        if (by != null) { row.Lock = M(by.Why); row.Apart = true; }
        return row == null || Array.IndexOf(row.Labels,M("off")) < 1 ? row : row.First(M("off"),M("on"));
    }
    object InForce(RowsNow n,string key) {
        var s = SwitchKeys.Find(key);
        if (s != null) return SwitchKeys.Forced(s) ?? n.G.SwitchWord(key);
        if (key == MfgUnlocker.Field) return MfgUnlocker.Effective(n.G,Environment.GetEnvironmentVariable(MfgUnlocker.Env));
        if (key == "upscaler") return GraphicsPresets.UpscalerOf(n.G,PcFor(n.G));
        if (key == "dlss_rr") return n.Traced && (ForcedReconstruction(Environment.GetEnvironmentVariable(RrVariable)) ?? n.G.RayReconstruction);
        if (key == "fsr_rr") return n.Traced && (ForcedRegeneration(Environment.GetEnvironmentVariable(RegenerationVariable)) ?? n.G.RayRegeneration);
        if (key == "ray_tracing_mode") return Traces ? GraphicsSettings.RayTracingInEffect(n.G.RayTracingMode) : "off";
        return key == "frame_generation" && !Generators(n) ? "off" : n.G.Held(key);
    }
    MenuApart HeldApart(string id,RowsNow n) {
        List<MenuApart> rules;
        if (!MenuMap.Apart.TryGetValue(id,out rules)) return null;
        if (id == SwitchKeys.MiddleImage) n = AsGenerated(n);
        return rules.FirstOrDefault(r => (r.While == null || GraphicsSettings.SameValue(InForce(n,id),r.While)) && !r.Free(InForce(n,r.With))
            && !GoesWith(r.ButWith,n) && RowOfId(MenuMap.RowOf(r.With),n) != null && HeldApart(MenuMap.RowOf(r.With),n) == null);
    }
    SettingRow RowWith(string id,RowsNow n,IEnumerable<KeyValuePair<string,object>> settings) {
        var g = GraphicsSettings.Of(n.G.Written());
        string text = n.Text;
        foreach (var one in settings) {
            if (!MenuMap.InPanel(one.Key)) { g.Put(one.Key,one.Value); continue; }
            var at = one.Key.Split(new[]{'.'},2);
            text = GameMenu.WithSectionField(text,at[0],at[1],one.Value is bool ? (bool)one.Value ? "true" : "false" : Quoted((string)one.Value));
        }
        var then = n.With(g); then.Text = text;
        return MakeRow(id,Chosen(then));
    }
    SettingRow HiddenRow(string id,RowsNow n) {
        Dictionary<string,object> needs;
        if (!MenuMap.Needs.TryGetValue(id,out needs)) return null;
        var row = RowWith(id,n,needs);
        if (row == null) return null;
        SettingRow first = null;
        foreach (string key in needs.Keys.Where(k => needs.Count == 1 || RowWith(id,n,needs.Where(other => other.Key != k)) == null)) {
            string parent = MenuMap.RowOf(key);
            var by = MakeRow(parent,n);
            if (by == null ? HiddenRow(parent,n) == null : by.Lock != null) return null;
            first = first ?? by;
        }
        if (first == null) return null;
        return new SettingRow(id,row.Label,row.Help,null) { Name = row.Name, Flag = row.Flag, HiddenBy = first.Id }
            .Acts(T("settingsShow"),delegate { ShowSetting(n.Game,first.Id); }).Note(GameMenu.Format(M("menu.hidden"),first.Label,first.Value));
    }
    SettingRow RowOfId(string id,RowsNow n) {
        Func<RowsNow,SettingRow> maker;
        if (!MenuMap.Shown(id)) return null;
        if (RowMakers().TryGetValue(id,out maker)) return maker(n);
        if (SwitchKeys.Find(id) != null) return SwitchLine(n,SwitchKeys.Find(id));
        if (MenuMap.Together.ContainsKey(id)) return TogetherLine(n,id);
        if (ScreenEffects.Fields.Contains(id)) return EffectLine(n,id);
        if (PerformanceKeys.Contains(id)) return PerformanceLine(n,id);
        if (id.StartsWith(MenuMap.KeyRows,StringComparison.Ordinal)) return KeyLine(n,id.Substring(MenuMap.KeyRows.Length));
        if (id.StartsWith(MenuMap.PadRows,StringComparison.Ordinal)) return ButtonLine(n,id.Substring(MenuMap.PadRows.Length));
        var s = GameMenu.Find(id);
        if (s != null) return CatalogueLine(n,s);
        throw new ArgumentException("no row for " + id);
    }

    static bool Given(string variable) { return !String.IsNullOrWhiteSpace(Environment.GetEnvironmentVariable(variable)); }
    string ForcedBy(string variable) { return GameMenu.Format(M("menu.status.forced"),variable); }
    string LockOf(string variable) { return Given(variable) ? ForcedBy(variable) : null; }
    internal static string WithoutAside(string label) { return Aside.Replace(label,""); }

    static string EffectOf(string key) { return MenuMap.Pauses.Contains(key) ? SettingRow.Pause : When(key) == "next" ? SettingRow.Next : SettingRow.Live; }
    SettingRow Line(RowsNow n,string id,string label,string help,string when) {
        string flag, named;
        if (MenuMap.Names.TryGetValue(id,out named)) label = M(named);
        string name = label;
        if (MenuMap.Flags.TryGetValue(id,out flag)) label = WithoutAside(label);
        return new SettingRow(id,label,help,when) { Name = name, Flag = flag == null ? null : M("menu.flag." + flag), Held = !n.Edit };
    }
    SettingRow KeyedLine(RowsNow n,string id,string key) { return Line(n,id,M(key),M(key + ".help"),EffectOf(id)); }

    static string CatalogueWhen(MenuSetting s) {
        return WhenOf(s) == "next" ? SettingRow.Next : s.When == "reset" ? SettingRow.Pause : SettingRow.Live;
    }
    string CatalogueHelp(MenuSetting s) {
        return GameMenu.Label(s,locale.Code,true);
    }
    string OwnValue(RowsNow n,string key) {
        Dictionary<string,string> run; string known;
        return consoleValues != null && consoleValues.TryGetValue(n.Console,out run) && run.TryGetValue(key,out known) ? known : null;
    }
    static double? Figure(string word) {
        double v;
        return word != null && Double.TryParse(word.TrimEnd('%'),NumberStyles.Float,CultureInfo.InvariantCulture,out v) ? v : (double?)null;
    }
    static int Closest(string[] choices,string word) {
        int at = Array.IndexOf(choices,word);
        double? target = Figure(word);
        if (at >= 0 || target == null) return at;
        for (int i = 0; i < choices.Length; i++) {
            double? v = Figure(choices[i]);
            if (v != null && (at < 0 || Math.Abs(v.Value - target.Value) < Math.Abs(Figure(choices[at]).Value - target.Value))) at = i;
        }
        return at;
    }
    static readonly string[] SegmentKeys = {"taa","decoration_resolution_shift","sync_interval"};
    static readonly string[] SlideKeys = {"gamma","hdr_peak_brightness","hdr_black_level","hdr_brightness"};
    internal string ChoiceWords(string choice) {
        if (choice != null && choice.EndsWith("%",StringComparison.Ordinal) && Figure(choice) != null) return Percent(Figure(choice).Value);
        string said = GameMenu.Choice(choice,locale.Code);
        return Figure(said) != null && said.IndexOf('.') > 0 ? said.Replace(".",locale.Culture.NumberFormat.NumberDecimalSeparator) : said;
    }
    internal const string AsyncCompute = "async_compute_enabled";
    static bool AsyncHeldOff(Dictionary<string,object> caps) {
        var async = caps.Get("async_compute") as Dictionary<string,object>;
        return Object.Equals(async.Get("held_off"),true);
    }
    string HeldWords(RowsNow n,MenuSetting s,string chosen,string own) {
        Dictionary<string,string> held;
        if (s.Key == AsyncCompute && AsyncHeldOff(n.Caps) && (chosen ?? own) != null && (chosen ?? own) != "off") return GameMenu.Format(M("menu.held_at"),ChoiceWords("off"));
        if (!MenuMap.Held.TryGetValue(s.Key,out held) || (Environment.GetEnvironmentVariable(held["unless"]) ?? "").Trim() == "1") return null;
        string most = held["at"] == "own" ? own : held["at"];
        int at = Closest(s.Choices,most);
        return at >= 0 && Closest(s.Choices,chosen ?? own) > at ? GameMenu.Format(M("menu.held_at"),ChoiceWords(s.Choices[at])) : null;
    }
    string AbsentWhy(RowsNow n,string key) {
        Dictionary<string,string> row; string feature;
        if (!MenuMap.Absent.TryGetValue(key,out row)) return null;
        return !row.TryGetValue("card",out feature) || AdapterSettings.Lacks(SettingsGpu,n.Caps,feature) ? M(row["why"]) : null;
    }
    SettingRow CatalogueLine(RowsNow n,MenuSetting s) {
        if (s.NoReader) return null;
        var g = n.G;
        string chosen = GameMenu.InTitle(s.Key) ? g.TitleChoice(s.Key,s.Choices) : GameMenu.Chosen(g,s), held = null;
        if (s.Key == "taa") {
            if (n.Upscaled) return null;
            if (g.TaaHeld) { held = TaaReason(g); chosen = GraphicsSettings.TaaGiven(chosen,true); }
        }
        string own = SliderDefault(s.Key) ?? OwnValue(n,s.Key), word = chosen ?? own;
        var choices = s.Choices;
        var row = Line(n,s.Key,GameMenu.Label(s,locale.Code,false),CatalogueHelp(s),CatalogueWhen(s)).Note(GameMenu.RtHeld(s.Key) ? T("rtHeldNote") : null)
            .Note(HeldWords(n,s,chosen,own)).Locked(AbsentWhy(n,s.Key)).Locked(MenuLock(s)).Locked(held);
        Action<int> pick = i => { GameMenu.Choose(g,s,choices[i]); SaveGraphics(g); };
        int rest = SliderDefault(s.Key) == null ? -1 : Array.IndexOf(choices,SliderDefault(s.Key));
        if (choices.Length == 2 && choices.Contains("on") && choices.Contains("off")) {
            row.Turn(M("off"),M("on"),word == "on" ? true : word == "off" ? false : (bool?)null,on => { GameMenu.Choose(g,s,on ? "on" : "off"); SaveGraphics(g); });
        } else {
            var labels = choices.Select(c => s.Key == "hdr_peak_brightness" ? Nits(c) : ChoiceWords(c)).ToArray();
            int at = word == null ? -1 : Closest(choices,word);
            if (SlideKeys.Contains(s.Key)) row.Slides(labels,at,pick,rest);
            else if (SegmentKeys.Contains(s.Key) && choices.Length <= 4) row.Segments(labels,at,pick,rest);
            else row.Steps(labels,at,pick,rest);
        }
        if (row.At < 0) row.Else(M("menu.hint.default"));
        if (rest < 0) {
            row.Set = GameMenu.InTitle(s.Key) ? g.TitleSettings.ContainsKey(s.Key) : chosen != null;
            row.Clear = delegate { GameMenu.Choose(g,s,null); SaveGraphics(g); };
        }
        return row;
    }

    string AutoHere(RowsNow n,SwitchKey s,string chosen) {
        var told = chosen == "auto" ? n.Caps.Get("auto_in_use") as Dictionary<string,object> : null;
        string word = told.Get(s.Key) as string;
        return String.IsNullOrEmpty(word) || word == "auto" ? null : T("autoHere",SwitchChoice(s,word));
    }
    SettingRow SwitchLine(RowsNow n,SwitchKey s) {
        if (!SwitchShown(s) && !Fsr4Elsewhere(n,s.Key) || !SwitchFits(n,s.Key)) return null;
        var g = n.G;
        bool version = s.Key == Fsr4Fallback.Field, release = s.Key == MfgRelease.Field;
        var row = (release ? MfgReleaseLine(n,s) : KeyedLine(n,s.Key,s.Label)).Locked(SwitchLock(s,M));
        if (s.Live && s.Key != SwitchKeys.MiddleSteps && s.Key != RawRays.Grain && OpenedAtStart(n,s.Key == SwitchKeys.Lighter || s.Key == SwitchKeys.MiddleImage ? s.Key : NextLaunch.Neural)) row.When = SettingRow.Next;
        int at = Math.Max(0,Array.IndexOf(s.Words,SwitchKeys.Forced(s) ?? g.SwitchWord(s.Key)));
        if (s.Key == SwitchKeys.Lighter && at > 0 && NothingToLighten(g,n.Traced)) row.Note(M("menu.sw.dlss_int8.unused"));
        row.Note(AutoHere(n,s,s.Words[at]));
        if (s.Toggle) return row.Turn(M("off"),M("on"),s.Words[at] == "on",on => { g.SetSwitch(s.Key,on ? "on" : "off"); SaveGraphics(g); },s.Words[0] == "on");
        var order = release ? MfgReleaseWords(n,Rising(s)) : Rising(s);
        var labels = order.Select(w => SwitchChoice(s,w)).ToArray();
        if (version) { Fsr4Kept(row,g); Fsr4Models(n,row,s,order); }
        string gone = release ? MfgRelease.GivenUp(current,g) : null;
        if (gone != null) row.Warns(MfgGivenUpText(gone));
        if (release) MfgOwnSaid(n,row);
        Action<int> pick = i => { g.SetSwitch(s.Key,order[i]); if (version) Fsr4Chosen(); if (release) MfgReleaseChosen(); SaveGraphics(g); };
        int now = Array.IndexOf(order,s.Words[at]), rest = Array.IndexOf(order,s.Words[0]);
        if (release && now < 0) now = rest;
        if (s.Key == "tree_distance") return row.Steps(labels,now,pick,rest);
        if (s.Key == TrueKeys.Key || s.Key == SwitchKeys.MiddleSteps || release) return row.Named(labels,now,pick,rest);
        return labels.Length <= 3 ? row.Segments(labels,now,pick,rest) : version || order.All(w => Figure(w) == null) ? row.Named(labels,now,pick,rest) : row.Turns(labels,now,pick,rest);
    }
    static string[] Rising(SwitchKey s) {
        if (s.Words.All(w => Figure(w) != null && String.IsNullOrEmpty(GameMenu.Text("en",s.Label + "." + w)))) return s.Words.OrderBy(w => Figure(w).Value).ToArray();
        if (s.Words[0] == "off") return s.Words;
        bool plain = s.Words.Length == 3 && new[]{"off","on","auto"}.All(s.Words.Contains);
        return s.Words.OrderBy(w => w == "off" ? 0 : plain && w == "auto" ? 2 : 1).ToArray();
    }
    bool SwitchFits(RowsNow n,string key) {
        var g = n.G;
        if (key.StartsWith("dlss_nr_",StringComparison.Ordinal)) return g.SwitchWord("dlss_nr") != "off";
        switch (key) {
            case TrueKeys.Key: return n.TrueKeys != null;
            case "fsr_version": return n.FsrPicked;
            case SwitchKeys.Lighter: return n.DlssPicked;
            case SwitchKeys.MiddleSteps: return (string)InForce(n,SwitchKeys.MiddleImage) == "auto";
            case RawRays.Grain: return n.DlssPicked && (bool)InForce(n,"dlss_rr") && (string)InForce(n,RawRays.Key) == RawRays.Sharp;
            case MfgRelease.Field: return MfgReleaseFits(n);
            case "rr_raw_shadows": case "rr_model": return n.DlssPicked && n.Traced;
            case "dolby_vision": case "dolby_vision_hold": case "hdr_refresh": return n.Hdr;
            case "rt_hold_frames": case "rt_tuning": case "gi_ultra": case "gi_hold": case "rt_compact_prebuilt": case "rt_experimental": case "rt_probes": case "hair_shadows": case "full_reflections": return n.Traced;
            case "fg_motion_repair": return n.Made.RouteOn;
            case "menu_fg_pause": return n.Made.Dlss || n.Made.Fsr || n.Made.Available["xess"];
            default: return true;
        }
    }

    SettingRow TogetherLine(RowsNow n,string id) {
        if (id == "ray_tracing_quality" && !n.Traced) return null;
        var g = n.G;
        var levels = MenuMap.Together[id];
        var members = levels.SelectMany(l => l.Value.Keys).Distinct().Select(GameMenu.Find).Where(s => s != null && !s.NoReader).ToList();
        Func<MenuSetting,string> now = s => g.TitleChoice(s.Key,s.Choices) ?? OwnValue(n,s.Key);
        int at = levels.FindIndex(l => members.All(s => !l.Value.ContainsKey(s.Key) || now(s) == l.Value[s.Key]));
        bool known = members.All(s => now(s) != null), set = members.Any(s => g.TitleSettings.ContainsKey(s.Key));
        string when = members.Any(s => CatalogueWhen(s) == SettingRow.Next) ? SettingRow.Next : members.Any(s => CatalogueWhen(s) == SettingRow.Pause) ? SettingRow.Pause : SettingRow.Live;
        var row = Line(n,id,M("menu.row." + id),GameMenu.Text(locale.Code,"menu.row." + id + ".help"),when);
        row.Steps(levels.Select(l => GameMenu.Choice(l.Key,locale.Code)).ToArray(),at,i => {
            foreach (var pair in levels[i].Value) g.SetTitleChoice(pair.Key,pair.Value);
            SaveGraphics(g);
        }).Else(M(known || set ? "menu.mixed" : "menu.hint.default"));
        if (at < 0) {
            Func<MenuSetting,int> held = s => Array.IndexOf(s.Choices,now(s));
            Func<KeyValuePair<string,Dictionary<string,string>>,MenuSetting,int> given = (l,s) => l.Value.ContainsKey(s.Key) ? Array.IndexOf(s.Choices,l.Value[s.Key]) : held(s);
            int above = levels.FindIndex(l => members.All(s => held(s) <= given(l,s)));
            row.Above = above < 0 ? levels.Count : above;
            row.Below = members.All(s => held(s) >= 0) ? 1 + levels.FindLastIndex(l => members.All(s => held(s) >= given(l,s))) : 0;
        }
        row.Set = set;
        row.Clear = delegate { foreach (var s in members) g.SetTitleChoice(s.Key,null); SaveGraphics(g); };
        foreach (var s in members) {
            row.Locked(MenuLock(s));
            string value = now(s);
            row.Fact(GameMenu.Label(s,locale.Code,false),s.Choices.Contains(value) ? ChoiceWords(value) : M("menu.hint.default"));
        }
        return row;
    }

    SettingRow EffectLine(RowsNow n,string field) {
        var g = n.G;
        return KeyedLine(n,field,ScreenEffects.MenuKey(field)).Turn(M("off"),M("on"),ScreenEffects.Kept(g,field),on => { ScreenEffects.Set(g,field,on); SaveGraphics(g); },true);
    }
    SettingRow PerformanceLine(RowsNow n,string key) {
        var g = n.G;
        var row = KeyedLine(n,key,PerformanceLabels[key]).Locked(PerformanceLock(key));
        int at = PerformanceIndex(g,key), rest = PerformanceIndex(GraphicsSettings.Defaults(),key);
        if (key == "keep_awake") return row.Turn(M("off"),M("on"),at == 1,on => { SetPerformance(g,key,on ? 1 : 0); SaveGraphics(g); },rest == 1);
        var labels = PerformanceChoices(key);
        Action<int> pick = i => { SetPerformance(g,key,i); SaveGraphics(g); };
        if (key == "cpu_placement" || key == "efficient_cores") return row.Named(labels,at,pick,rest);
        return key == "process_priority" || key == "pipeline_workers" && labels.Length <= 4 ? row.Segments(labels,at,pick,rest) : row.Turns(labels,at,pick,rest);
    }

    string OverlayField(RowsNow n,string section,string name) {
        string said = GameMenu.SectionField(n.Text,section,name);
        return said == null ? null : said.Trim().Trim('"').ToLowerInvariant();
    }
    SettingRow PanelLine(RowsNow n,string id,string label,string help) {
        var row = Line(n,id,label,help,SettingRow.Live); row.Held = false;
        return row;
    }
    SettingRow PanelKeyed(RowsNow n,string id,string key) { return PanelLine(n,id,M(key),M(key + ".help")); }
    SettingRow PanelSwitch(RowsNow n,SettingRow row,string section,string name,bool rest) {
        return PanelSwitch(row,section,name,GameMenu.Truthy(GameMenu.SectionField(n.Text,section,name),rest),rest);
    }
    SettingRow PanelSwitch(SettingRow row,string section,string name,bool now,bool rest) {
        return row.Turn(M("off"),M("on"),now,on => PickOverlay(section,name,on ? "true" : "false"),rest);
    }
    void PickOverlay(string section,string name,string value) { SetOverlayField(section,name,value); RefreshSection(); }
    void DropOverlay(string section,string name) { DropOverlayField(section,name); RefreshSection(); }
    static string Quoted(string word) { return "\"" + word + "\""; }
    static string Plain(double v) { return v.ToString("0.##",CultureInfo.InvariantCulture); }
    string Times(double v) { return v.ToString("0.##",locale.Culture) + "\u00D7"; }
    string Degrees(int d) { return d == 0 ? M("menu.hint.default") : d.ToString(locale.Culture) + "\u00B0"; }
}
}
