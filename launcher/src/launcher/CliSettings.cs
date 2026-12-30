// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;

namespace Coroq {
internal sealed class CliSetting {
    internal MenuSetting Menu;
    internal string Key, Type, Label, About, When, Env, Default;
    internal string[] Choices;
    internal double Least, Most;
    internal Dictionary<string,string> Older = new Dictionary<string,string>();
    internal object Automatic;

    internal bool NoReader { get { return Menu != null && Menu.NoReader; } }
    internal string Path { get { return Menu != null && GameMenu.InTitle(Key) ? MenuMap.TitlePrefix + Key : Key; } }
    internal string Scope { get { return Menu != null ? CliMatrix.ScopeOf(Menu) : CliSettings.Scope; } }
    internal List<double> Range { get { return Choices != null ? null : new List<double> { Least,Most }; } }
    internal string Offered { get { return Choices != null ? String.Join(", ",Choices) : CliSettings.Figure(Least) + " to " + CliSettings.Figure(Most); } }
    internal bool Waits { get { return Menu != null ? Shell.WhenOf(Menu) == "next" : When == "start"; } }
    internal string Applies { get { return Waits ? "start" : When; } }
    internal bool AtRest(string word) { return word == CliSettings.Rest && (Default == word || Choices == null || !Choices.Contains(word)); }
    internal string Word(string said) {
        if (said == null) return null;
        string word = said.Trim();
        if (word == CliSettings.Rest) return word;
        if (Choices == null) {
            double n;
            return Double.TryParse(word,NumberStyles.AllowDecimalPoint,CultureInfo.InvariantCulture,out n) && n >= Least && n <= Most && (Type == "number" || n == Math.Floor(n)) ? CliSettings.Figure(n) : null;
        }
        if (Type == "bool") word = word == "true" ? "on" : word == "false" ? "off" : word;
        string older;
        if (Older.TryGetValue(word,out older)) word = older;
        return Choices.FirstOrDefault(c => c == word) ?? Choices.FirstOrDefault(c => c.Replace(' ','_') == word);
    }
    internal object Value(string word) {
        switch (Type) {
            case "bool": return word == "on";
            case "integer": return Int32.Parse(word,NumberStyles.None,CultureInfo.InvariantCulture);
            case "number": return Double.Parse(word,NumberStyles.AllowDecimalPoint,CultureInfo.InvariantCulture);
            default: return word;
        }
    }
    internal string WordOf(object value) {
        if (value == null || Automatic != null && GraphicsSettings.SameValue(value,Automatic)) return null;
        if (value is bool) return (bool)value ? "on" : "off";
        string word = value as string, older;
        if (word == null) return CliSettings.Figure(Convert.ToDouble(value,CultureInfo.InvariantCulture));
        return Older.TryGetValue(word,out older) ? older : word;
    }
}

internal static class CliSettings {
    internal const string Rest = "default", Scope = "engine", Console = "console_request";
    static readonly string[] Catalogued = {"upscaler","dlss_mode","render_scale","sharpen","frame_generation","frame_generation_multiplier","frame_generator","reflex","frame_rate_cap",
        "texture_detail","draw_distance","crowd_density","traffic_density"};
    static readonly string[] InWindow = {"language","display.monitor","display.monitor_id","audio.device","audio.device_name"};
    static readonly Dictionary<string,string> Names = new Dictionary<string,string> { {"display.width","Output width"}, {"display.height","Output height"},
        {"display.refresh","Refresh rate, in Hz"}, {"display.lines","Lines of the picture, for a wide shape"}, {"display.tearing","Allow tearing"},
        {"vendor_latency","AMD Anti-Lag 2 or Intel XeLL, armed at the start"} };
    static readonly Dictionary<string,string> Forcing = new Dictionary<string,string> { {"dlss_preset","COROQ_DLSS_PRESET"}, {"dlss_rr","COROQ_DLSS_RR"}, {"fsr_rr","COROQ_FSR_RR"},
        {"frame_generation_auto",FgAuto.Env}, {"frame_rate_cap_frames",CapFrames.Env}, {"display.tearing","COROQ_PRESENT_TEARING"} };

    internal static readonly CliSetting[] Own = ((Dictionary<string,object>)MenuMap.Contract["keys"]).Where(p => Kept(p.Key,(Dictionary<string,object>)p.Value))
        .Select(p => Of(p.Key,(Dictionary<string,object>)p.Value)).ToArray();
    internal static readonly CliSetting[] All = GameMenu.Settings.Select(Of).Concat(Own).ToArray();

    static bool Kept(string key,Dictionary<string,object> said) {
        return MenuMap.Shown(key) && !Catalogued.Contains(key) && !InWindow.Contains(key) && !said.ContainsKey("companion") && said.Get("effect") as string != "kept" && GameMenu.Find(key) == null;
    }
    static CliSetting Of(MenuSetting s) {
        return new CliSetting { Menu = s, Key = s.Key, Type = "word", Choices = s.Choices, Label = GameMenu.Label(s,"en",false), About = s.About, When = s.When, Env = s.Env,
            Default = CliMatrix.DefaultOf(s) };
    }
    static CliSetting Of(string key,Dictionary<string,object> said) {
        var s = new CliSetting { Key = key, Type = (string)said["type"], When = (string)said["effect"] == "live" ? "now" : "start", Automatic = said.Get("automatic") };
        string label = said.Get("label") as string;
        var pick = SwitchKeys.Find(key);
        string name;
        s.Label = Names.TryGetValue(key,out name) ? name : label == null ? key : GameMenu.Text("en",label) ?? key;
        s.About = label == null ? null : GameMenu.Text("en",label + ".help") ?? (label.StartsWith("panel.",StringComparison.Ordinal) ? GameMenu.Text("en","panel.help." + label.Substring(6)) : null);
        s.Env = pick != null ? pick.Env : Forcing.TryGetValue(key,out name) ? name : null;
        var values = said.Get("values") as ArrayList;
        if (s.Type == "bool") s.Choices = new[]{"off","on"};
        else if (values != null) s.Choices = values.Cast<object>().Select(v => v as string ?? Figure(Convert.ToDouble(v,CultureInfo.InvariantCulture))).ToArray();
        else { s.Least = Number(said["least"]); s.Most = Number(said["most"]); }
        var older = said.Get("older") as Dictionary<string,object>;
        foreach (var p in older ?? new Dictionary<string,object>()) if (p.Value is string) s.Older[p.Key] = (string)p.Value;
        if (key == "display.mode") { s.Older["fullscreen"] = "borderless"; s.Choices = s.Choices.Where(c => c != "fullscreen").ToArray(); }
        s.Default = key == Console ? "series-x" : s.WordOf(said.Get("default"));
        return s;
    }
    static double Number(object v) { return Convert.ToDouble(v,CultureInfo.InvariantCulture); }
    internal static string Figure(double n) { return n.ToString("0.####",CultureInfo.InvariantCulture); }

    internal static CliSetting Find(string key) {
        if (key == null) return null;
        if (key.StartsWith(MenuMap.TitlePrefix,StringComparison.Ordinal)) key = key.Substring(MenuMap.TitlePrefix.Length);
        var s = CliMatrix.Setting(key);
        return s != null ? All.First(x => x.Menu == s) : Own.FirstOrDefault(x => x.Key == key);
    }
    internal static string Chosen(GraphicsSettings g,CliSetting s) {
        if (s.Menu == null) return s.WordOf(g.Held(s.Key));
        try { return GameMenu.Chosen(g,s.Menu); } catch (Exception e) { if (!(e is ArgumentException || e is InvalidOperationException)) throw; return null; }
    }
    internal static Dictionary<string,string> Values(GraphicsSettings g) { return All.ToDictionary(s => s.Key,s => Chosen(g,s)); }
    internal static void Choose(GraphicsSettings g,CliSetting s,string word) {
        bool rest = s.AtRest(word);
        switch (s.Key) {
            case "upscaler": if (rest) g.Put(s.Key,null); else g.ChooseUpscaler(word); return;
            case "upscaler_mode": UpscalerModes.Choose(g,rest ? null : word.Replace(' ','_')); return;
            case "frame_generation": g.FrameGeneration = rest ? "off" : word; return;
            case "reflex": g.Put(s.Key,rest ? null : word); return;
            case "display.shape": if (rest) OutputShapes.ShapeAgain(g); else OutputShapes.SetShape(g,word); return;
            case "display.aspect":
                if (word == "stretch" || word == "pillarbox") OutputShapes.SetFit(g,word == "stretch"); else g.Put(s.Key,rest ? null : word);
                return;
        }
        if (s.Menu != null) GameMenu.Choose(g,s.Menu,rest ? null : word);
        else g.Put(s.Key,rest ? null : s.Value(word));
    }
    internal static string Imposed(CliSetting s) {
        string env = s.Env == null ? null : Environment.GetEnvironmentVariable(s.Env);
        if (String.IsNullOrEmpty(env)) return null;
        var pick = SwitchKeys.Find(s.Key);
        return s.Menu != null ? GameMenu.Imposed(s.Menu,env) ?? "" : pick != null ? SwitchKeys.Forced(pick) ?? "" : env.Trim();
    }
    internal static string Take(IDictionary<string,string> taken,string key,string value,out string reason) {
        reason = "forbidden_variable";
        if (ProductNames.IsVariable(key) || key.StartsWith("BENCHMARK_",StringComparison.OrdinalIgnoreCase)) return key + " is an engine variable, never a setting";
        reason = null;
        var s = Find(key);
        if (s == null) return key + (InWindow.Contains(key) ? ": chosen in Indica's window" : ": not a setting (see \"coroq-cli settings\")");
        if (taken.ContainsKey(s.Key)) return s.Key + ": given twice";
        string word = s.Word(value);
        if (word == null) { reason = "value_not_offered"; return s.Key + ": " + value + " is not one of its values (" + s.Offered + ")"; }
        taken[s.Key] = word;
        return null;
    }
    internal static Dictionary<string,string> Read(IEnumerable<KeyValuePair<string,string>> sets,string before,out int code) {
        code = Cli.Ok;
        var taken = new Dictionary<string,string>();
        foreach (var pair in sets) {
            string reason, why = Take(taken,pair.Key,pair.Value,out reason);
            if (why == null) continue;
            code = Cli.Fail(reason == null ? Cli.Usage : Cli.Refused,reason,before + why);
            return null;
        }
        return taken;
    }
    internal static string Said(object value) { return value is bool ? (bool)value ? "on" : "off" : Convert.ToString(value,CultureInfo.InvariantCulture); }
    static readonly string[] Ahead = {"upscaler","display.mode","upscaler_mode","display.shape"}, Free = {"frame_generator"};
    internal static void Apply(GraphicsSettings g,IDictionary<string,string> changed) {
        foreach (var p in changed.OrderBy(p => { int at = Array.IndexOf(Ahead,p.Key); return at < 0 ? Ahead.Length : at; })) Choose(g,Find(p.Key),p.Value);
    }
    internal static string Broken(GraphicsSettings g,IDictionary<string,string> changed) {
        var values = CliPlanner.Values(g);
        foreach (var p in changed) if (p.Value != Rest && values.ContainsKey(p.Key)) values[p.Key] = p.Value;
        foreach (var rule in CliMatrix.Rules) {
            string word;
            if (Free.Contains(rule.Key) || !changed.TryGetValue(rule.Key,out word) || word == Rest) continue;
            string why = CliMatrix.Against(rule,values);
            if (why != null) return why;
        }
        bool width = g.DisplayValue("width") != null, height = g.DisplayValue("height") != null;
        return width != height && (changed.ContainsKey("display.width") || changed.ContainsKey("display.height")) ? "display.width and display.height go together" : null;
    }
}
}
