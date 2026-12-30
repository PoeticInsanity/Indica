// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text.RegularExpressions;

namespace Coroq {
internal sealed class PresetPc {
    internal Tuning Tuned;
    internal Hardware Hardware;
    internal int Lines;
    internal bool Dxr = true;
    internal long CardGiB { get { return Tuned != null ? Tuned.VideoGiB : Card == null ? 0 : Card.VideoGiB; } }
    internal bool Generates { get { return Tuned != null && Tuned.FrameGenerationOffered && Tuned.TwoX; } }
    internal Gpu Card { get { return Hardware == null ? null : Hardware.Preferred; } }
}

internal sealed class GraphicsPreset {
    internal string Id, Label, Line, Plain, Help, Console;
    internal string Switch;
    internal bool Rest;
    internal Presets.Preset File;
    internal string[] Raises = new string[0];
    internal Dictionary<string,object> Needs;
    internal Dictionary<string,object> Settings = new Dictionary<string,object>();
    internal readonly List<KeyValuePair<Dictionary<string,object>,Dictionary<string,object>>> Cases = new List<KeyValuePair<Dictionary<string,object>,Dictionary<string,object>>>();
    internal bool Own { get { return File != null; } }
    internal string Name { get { return File == null ? null : File.Name; } }
    internal bool Is(GraphicsPreset other) { return other != null && (Own ? other.Own && Presets.SameName(Name,other.Name) : !other.Own && Id == other.Id); }
}

internal sealed class PresetState {
    internal GraphicsPreset Preset;
    internal bool Recorded;
    internal List<string> Rows = new List<string>();
    internal bool Custom { get { return Rows.Count > 0; } }
}

internal static class GraphicsPresets {
    internal const string Console = "console", Balanced = "balanced", Ps5ProNative = "ps5pronative", Quality = "quality", Ps5Pro = "ps5pro", UltrawideMax = "ultrawidemax";
    internal static readonly string[] First = {Balanced,Console,Ps5ProNative,Quality,Ps5Pro,UltrawideMax};
    internal const string Card = "card";
    static readonly Dictionary<string,object> said = (Dictionary<string,object>)MenuMap.Contract["presets"];
    internal static readonly string Record = (string)said["record"];
    static readonly Dictionary<string,object> custom = (Dictionary<string,object>)said["custom"];
    internal static readonly string Custom = (string)custom["key"], CustomSwitch = (string)custom["switch"];
    internal static readonly string[] Marks = {Record,Custom};
    static readonly string[] outside = MenuMap.List(said["outside"]), own = MenuMap.List(said["own"]);
    static readonly HashSet<string> rows = new HashSet<string>(MenuMap.List(said["groups"]).SelectMany(g => MenuMap.RowsOf(MenuMap.PartOf(g))).Except(outside));
    internal static readonly List<GraphicsPreset> BuiltIn = Read();

    static List<GraphicsPreset> Read() {
        var list = new List<GraphicsPreset>();
        foreach (Dictionary<string,object> d in (ArrayList)said["list"]) {
            var p = new GraphicsPreset { Id = (string)d["preset"], Label = (string)d["label"], Line = (string)d["line"], Plain = d.Get("plain") as string,
                Help = (string)d["help"], Console = d.Get("console") as string, Switch = d.Get("switch") as string, Needs = d.Get("needs") as Dictionary<string,object>,
                Rest = d.Get("rest") as string == "default", Raises = MenuMap.List(d.Get("raises")) };
            string from = d.Get("from") as string;
            if (from != null) p.Settings = new Dictionary<string,object>(list.First(x => x.Id == from).Settings);
            foreach (var pair in GraphicsSettings.Flat((Dictionary<string,object>)d["settings"])) p.Settings[pair.Key] = pair.Value;
            foreach (Dictionary<string,object> c in (d.Get("cases") as ArrayList) ?? new ArrayList())
                p.Cases.Add(new KeyValuePair<Dictionary<string,object>,Dictionary<string,object>>((Dictionary<string,object>)c["when"],GraphicsSettings.Flat((Dictionary<string,object>)c["settings"])));
            list.Add(p);
        }
        return list;
    }
    internal static GraphicsPreset Find(string id) { return BuiltIn.FirstOrDefault(p => p.Id == id); }
    internal static bool WideShape(GraphicsPreset p) {
        object shape;
        return p != null && p.Settings.TryGetValue("display.shape",out shape) && Equals(shape,"32:9");
    }
    static bool OfAnyPc(string key) { return Presets.Portable(key) && !Presets.OfThisScreen(key) && key != SwitchKeys.Intro; }
    internal static GraphicsPreset OwnOf(Presets.Preset file) {
        return new GraphicsPreset { File = file, Rest = true, Settings = GraphicsSettings.Flat(file.Settings).Where(p => OfAnyPc(p.Key)).ToDictionary(p => p.Key,p => p.Value) };
    }
    internal static bool Offered(GraphicsPreset p,PresetPc pc) {
        if (p.Switch != null && !Product.Enabled(p.Switch)) return false;
        if (p.Needs == null) return true;
        var gpu = pc.Card;
        if (gpu == null || gpu.name == null) return false;
        string card = p.Needs.Get("card") as string, not = p.Needs.Get("not") as string;
        long least = Convert.ToInt64(p.Needs.Get("gib_from") ?? 0,CultureInfo.InvariantCulture);
        return Regex.IsMatch(gpu.name,@"\b" + Regex.Escape(card).Replace(@"\ ",@"\s*") + @"\b",RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)
            && (not == null || gpu.name.IndexOf(not,StringComparison.OrdinalIgnoreCase) < 0) && (gpu.vram <= 0 || gpu.vram >= least << 30);
    }
    internal static List<GraphicsPreset> List(IEnumerable<Presets.Preset> files,PresetPc pc) {
        return BuiltIn.Where(p => Offered(p,pc)).Concat((files ?? new Presets.Preset[0]).Select(OwnOf)).ToList();
    }

    static bool Counts(string key) { return !MenuMap.Kept(key) && !MenuMap.Retired.Contains(key) && key != "frame_generation_multiplier"; }
    internal static bool Holds(GraphicsPreset p,string key) {
        if (!Counts(key)) return false;
        string row = MenuMap.RowOf(key);
        return rows.Contains(row) && (MenuMap.Keys.Contains(key) || GameMenu.InTitle(row)) || p != null && (p.Settings.ContainsKey(key) || p.Own && own.Contains(row));
    }
    internal static Dictionary<string,object> Kept(GraphicsSettings g) {
        return GraphicsSettings.Nested(Held(OwnOf(new Presets.Preset { Settings = new Dictionary<string,object>() }),g));
    }
    static readonly string[] offWhenAbsent = {"upscaler","reflex"};
    internal static Dictionary<string,object> Held(GraphicsPreset p,GraphicsSettings g) {
        var held = GraphicsSettings.Flat(g.Written()).Where(x => x.Value != null && Holds(p,x.Key)).ToDictionary(x => x.Key,x => x.Value);
        foreach (string key in offWhenAbsent) if (!held.ContainsKey(key) && Holds(p,key)) held[key] = g.Held(key);
        return held;
    }

    static bool When(Dictionary<string,object> when,PresetPc pc) {
        foreach (var c in when) {
            long n = c.Value is bool ? 0 : Convert.ToInt64(c.Value,CultureInfo.InvariantCulture);
            switch (c.Key) {
                case "output_lines_up_to": if (pc.Lines <= 0 || pc.Lines > n) return false; break;
                case "card_gib_under": if (pc.CardGiB <= 0 || pc.CardGiB >= n) return false; break;
                case "card_gib_over": if (pc.CardGiB <= n) return false; break;
                case "generates": if (pc.Generates != (bool)c.Value) return false; break;
                default: throw new InvalidOperationException("preset case: " + c.Key);
            }
        }
        return true;
    }
    static readonly Dictionary<string,object> start = (Dictionary<string,object>)said["first"];
    internal static string StartsWith(PresetPc pc) {
        if (Product.Enabled((string)start["switch"]))
            foreach (Dictionary<string,object> c in (ArrayList)start["cases"]) if (When((Dictionary<string,object>)c["when"],pc)) return (string)c["preset"];
        return (string)start["preset"];
    }
    internal static string NoteOf(GraphicsPreset p,PresetPc pc) { return p.Own ? null : p.Id == Custom ? (string)custom["note"] : p.Id == StartsWith(pc) ? (string)start["note"] : null; }
    static object Recommended(GraphicsSettings g,PresetPc pc,string key) {
        if (pc.Tuned != null) return GraphicsSettings.RecommendedBlock(pc.Tuned).Get(key);
        return (g.Field("recommended") as Dictionary<string,object>).Get(key);
    }
    static bool OnThisPc(GraphicsSettings g,PresetPc pc,string key,out object value) {
        value = Recommended(g,pc,key);
        var gpu = pc.Card;
        switch (key) {
            case "upscaler":
                if (value == null) value = Shell.AutoUpscaler(gpu,gpu != null && gpu.Rtx,true,true);
                return true;
            case "dlss_mode":
                if (value == null) value = pc.Lines > 1440 ? "performance" : "quality";
                return true;
            case "frame_generation":
                if (value == null) value = "off";
                return true;
            case "frame_generator":
                value = pc.Tuned == null || DlssFgRtx2030.On(g) ? null : pc.Tuned.FrameGenerator;
                return true;
            case "reflex":
                if (value == null) value = "on";
                return true;
            case "ray_tracing_mode":
                if (value == null) value = "dxr";
                return pc.Dxr;
            case "texture_detail":
                if (value == null) value = pc.CardGiB <= 0 || pc.CardGiB >= 12 ? 0 : pc.CardGiB >= 8 ? 1 : 2;
                return true;
            default: throw new InvalidOperationException("preset value of this PC: " + key);
        }
    }
    static readonly string[] modes = {"ultra_performance","performance","balanced","quality","dlaa"};
    static readonly double[] parts = {0.33,0.5,0.58,0.67,1};
    static double Rank(string key,object value,GraphicsSettings g) {
        if (key == "dlss_mode") {
            if (Equals(value,"custom")) return (g.RenderScale ?? GraphicsSettings.RenderScaleDefault) / 100.0;
            int mode = Array.IndexOf(modes,value as string);
            return mode < 0 ? -1 : parts[mode];
        }
        if (key == "texture_detail") return -Convert.ToDouble(value ?? 0,CultureInfo.InvariantCulture);
        if (!key.StartsWith(MenuMap.TitlePrefix,StringComparison.Ordinal)) return Convert.ToDouble(value ?? 100,CultureInfo.InvariantCulture);
        var s = GameMenu.Find(MenuMap.RowOf(key));
        return s == null ? -1 : Array.IndexOf(s.Choices,value as string);
    }
    static bool Upscaling(GraphicsSettings g) { return GraphicsSettings.Upscales(g.Upscaler); }
    static object InForce(string key,GraphicsSettings g,PresetPc pc) {
        object value = g.Held(key), card;
        if (key == "render_scale") return value ?? GraphicsSettings.RenderScaleDefault;
        if (key == "ray_tracing_mode") return GraphicsSettings.RayTracingInEffect((string)value);
        return key == "upscaler" && Equals(value,GraphicsSettings.Auto) && OnThisPc(g,pc,key,out card) ? card : value;
    }
    internal static string UpscalerOf(GraphicsSettings g,PresetPc pc) { return InForce("upscaler",g,pc) as string; }
    static bool Differs(string key,GraphicsSettings was,GraphicsSettings now,PresetPc pc) {
        if (!Counts(key) || key == "render_scale" && (now.DlssMode != "custom" || !Upscaling(now))) return false;
        return !GraphicsSettings.SameValue(InForce(key,was,pc),InForce(key,now,pc));
    }
    internal static Dictionary<string,object> Block(GraphicsPreset p,GraphicsSettings g,PresetPc pc) {
        var block = new Dictionary<string,object>(p.Settings);
        foreach (var c in p.Cases) if (When(c.Key,pc)) foreach (var pair in c.Value) block[pair.Key] = pair.Value;
        foreach (string key in block.Keys.ToList()) {
            if (p.Own || !Equals(block[key],Card)) continue;
            object value;
            if (OnThisPc(g,pc,key,out value)) block[key] = value; else block.Remove(key);
        }
        var now = p.Raises.Length == 0 ? null : GraphicsSettings.Flat(g.Written());
        foreach (string raised in p.Raises) {
            string key = block.ContainsKey(raised) ? raised : MenuMap.TitlePrefix + raised;
            if (!block.ContainsKey(key) || !now.ContainsKey(key) || key == "dlss_mode" && !Upscaling(g)) continue;
            if (Rank(key,g.Held(key),g) > Rank(key,block[key],g)) block.Remove(key);
        }
        if (p.Rest) foreach (string key in Held(p,g).Keys) if (!block.ContainsKey(key)) block[key] = null;
        return block;
    }

    static Dictionary<string,object> Left(GraphicsPreset next,GraphicsSettings g,PresetPc pc) {
        string id = (g.Field(Record) as Dictionary<string,object>).Get("id") as string;
        var left = id == null || next.Own || next.Id == Custom || id == next.Id ? null : Find(id);
        if (left == null) return new Dictionary<string,object>();
        return Block(left,g,pc).Where(x => x.Value != null && GraphicsSettings.SameValue(g.Held(x.Key),x.Value)).ToDictionary(x => x.Key,x => (object)null);
    }
    static GraphicsSettings With(GraphicsSettings g,Dictionary<string,object> written) {
        var then = GraphicsSettings.Of(g.Written());
        foreach (var pair in written) then.Put(pair.Key,pair.Value);
        return GraphicsSettings.Of(then.Written());
    }
    static Dictionary<string,object> Taken(GraphicsPreset p,GraphicsSettings g,PresetPc pc) {
        var taken = Left(p,g,pc);
        foreach (var pair in Block(p,taken.Count == 0 ? g : With(g,taken),pc)) taken[pair.Key] = pair.Value;
        return taken;
    }
    internal static GraphicsSettings Then(GraphicsPreset p,GraphicsSettings g,PresetPc pc) { return With(g,Taken(p,g,pc)); }
    internal static void Write(GraphicsPreset p,GraphicsSettings g,PresetPc pc) {
        foreach (var pair in Taken(p,g,pc)) g.Put(pair.Key,pair.Value);
        if (p.Console != null && g.ConsoleRequest != null && g.ConsoleRequest != p.Console) g.ConsoleRequest = null;
        if (pc.Tuned != null) g.SetRecommended(pc.Tuned);
        Keep(p,g);
    }
    internal static void Keep(GraphicsPreset p,GraphicsSettings g) {
        g.SetField(Record,new Dictionary<string,object> { {p.Own ? "name" : "id",p.Own ? p.Name : p.Id}, {"settings",GraphicsSettings.Nested(Held(p,g))} });
    }

    static readonly string[] changed = rows.Concat(BuiltIn.SelectMany(p => p.Settings.Keys.Concat(p.Cases.SelectMany(c => c.Value.Keys))).Select(MenuMap.RowOf)).Distinct().SelectMany(MenuMap.KeysOf).ToArray();
    static Dictionary<string,object> CustomNow(GraphicsSettings g,IEnumerable<GraphicsPreset> list) {
        var theirs = rows.Concat(own).Concat(list.Where(p => p.Own).SelectMany(p => p.Settings.Keys).Select(MenuMap.RowOf)).Distinct().SelectMany(MenuMap.KeysOf).Where(OfAnyPc);
        var file = GraphicsSettings.Flat(g.Written());
        var settings = changed.Union(theirs).ToDictionary(key => key,key => file.Get(key) == null && !offWhenAbsent.Contains(key) ? null : g.Held(key));
        if (g.Cap != 0) settings["frame_rate_cap"] = g.Cap;
        var kept = new Dictionary<string,object> { {"settings",GraphicsSettings.Nested(settings)} };
        if (g.Field(Record) is Dictionary<string,object>) kept[Record] = g.Field(Record);
        return kept;
    }
    static Dictionary<string,object> CustomLeft(GraphicsSettings g,List<GraphicsPreset> list,PresetPc pc) {
        return Product.Enabled(CustomSwitch) && State(g,list,pc).Custom ? CustomNow(g,list) : null;
    }
    static GraphicsPreset CustomKept(GraphicsSettings g,PresetPc pc) {
        var settings = !Product.Enabled(CustomSwitch) ? null : (g.Field(Custom) as Dictionary<string,object>).Get("settings") as Dictionary<string,object>;
        if (settings == null) return null;
        var was = GraphicsSettings.Of(settings);
        var written = GraphicsSettings.Flat(settings).Where(x => !Presets.Left.Contains(x.Key) || x.Key == "console_request").ToDictionary(x => x.Key,x => x.Value == null ? null : was.Held(x.Key));
        return Differing(written,g,pc).Count == 0 ? null : new GraphicsPreset { Id = Custom, Label = (string)custom["label"], Help = (string)custom["help"], Settings = written };
    }
    internal static List<GraphicsPreset> WithCustom(GraphicsSettings g,List<GraphicsPreset> list,PresetPc pc) {
        var kept = CustomKept(g,pc);
        return kept == null ? list : list.Where(p => !p.Own).Concat(new[]{kept}).Concat(list.Where(p => p.Own)).ToList();
    }
    internal static void Pick(GraphicsPreset p,GraphicsSettings g,List<GraphicsPreset> list,PresetPc pc) {
        var kept = g.Field(Custom) as Dictionary<string,object>; var left = CustomLeft(g,list,pc);
        Write(p,g,pc);
        if (p.Id == Custom) g.SetField(Record,kept.Get(Record) as Dictionary<string,object>);
        if (p.Id == Custom || left != null) g.SetField(Custom,left);
    }

    static GraphicsPreset Recorded(GraphicsSettings g,IEnumerable<GraphicsPreset> list,out Dictionary<string,object> settings) {
        var record = g.Field(Record) as Dictionary<string,object>;
        settings = record.Get("settings") as Dictionary<string,object>;
        string id = record.Get("id") as string, name = record.Get("name") as string;
        if (settings == null) return null;
        return id != null ? list.FirstOrDefault(p => !p.Own && p.Id == id) : name != null ? list.FirstOrDefault(p => p.Own && Presets.SameName(p.Name,name)) : null;
    }
    internal static List<string> Differing(GraphicsPreset p,Dictionary<string,object> then,GraphicsSettings g,PresetPc pc) {
        var settings = GraphicsSettings.Nested(then);
        settings["recommended"] = g.Field("recommended");
        var was = GraphicsSettings.Of(settings);
        var now = GraphicsSettings.Of(g.Written());
        return then.Keys.Union(Held(p,g).Keys).Where(k => Holds(p,k) && Differs(k,was,now,pc)).Select(MenuMap.RowOf).Distinct().ToList();
    }
    static List<string> Differing(Dictionary<string,object> block,GraphicsSettings g,PresetPc pc) {
        GraphicsSettings then = With(g,block), now = GraphicsSettings.Of(g.Written());
        return block.Keys.Where(k => Differs(k,then,now,pc)).Select(MenuMap.RowOf).Distinct().ToList();
    }
    internal static PresetState State(GraphicsSettings g,List<GraphicsPreset> list,PresetPc pc) {
        Dictionary<string,object> settings;
        var recorded = Recorded(g,list,out settings);
        if (recorded != null) return new PresetState { Preset = recorded, Recorded = true, Rows = Differing(recorded,GraphicsSettings.Flat(settings),g,pc) };
        foreach (var p in list) if (Differing(Taken(p,g,pc),g,pc).Count == 0) return new PresetState { Preset = p };
        var first = Find(StartsWith(pc));
        return new PresetState { Preset = first, Rows = Differing(Taken(first,g,pc),g,pc) };
    }
    internal static void Revert(GraphicsSettings g,List<GraphicsPreset> list,PresetPc pc) {
        Dictionary<string,object> settings;
        var recorded = Recorded(g,list,out settings);
        if (recorded == null) { Pick(Find(StartsWith(pc)),g,list,pc); return; }
        var then = GraphicsSettings.Flat(settings);
        foreach (string key in Held(recorded,g).Keys) if (!then.ContainsKey(key)) g.Put(key,offWhenAbsent.Contains(key) ? "off" : null);
        foreach (var pair in then.Where(x => Holds(recorded,x.Key) || !Counts(x.Key))) g.Put(pair.Key,pair.Value);
    }
}
}
