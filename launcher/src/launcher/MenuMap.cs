// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text;

namespace Coroq {
internal sealed class MenuPart {
    internal string Id, Label, Within;
    internal bool Fold, Support, LauncherOnly;
    internal string[] Rows, Launcher, Shortcuts;
    internal MenuPage Page;
    internal IEnumerable<string> Written { get { return Rows.Concat(Launcher); } }
}

internal sealed class MenuPage {
    internal string Id, Label, Icon;
    internal readonly List<MenuPart> Parts = new List<MenuPart>();
}

internal sealed class MenuApart {
    internal string With, Why, ButWith;
    internal object While;
    internal object[] At;
    internal bool Free(object value) { return At.Any(at => GraphicsSettings.SameValue(value,at)); }
}

internal static class MenuMap {
    internal const string Quick = "quick", Rest = "*", Preset = "preset";
    internal const string TitlePrefix = "title_settings.";
    internal const string KeyRows = "keys.", PadRows = "pad.", Sections = "overlay.sections";

    internal static readonly Dictionary<string,object> Contract = Read();
    static readonly Dictionary<string,object> menu = (Dictionary<string,object>)Contract["menu"];
    internal static readonly List<MenuPage> Pages = ReadPages();
    internal static readonly Dictionary<string,string> Names = Words(menu.Get("names")), Beside = Words(menu.Get("beside")), Flags = Words(menu.Get("flags"));
    internal static readonly string[] Unread = List(menu.Get("unread")), Pauses = List(menu.Get("pause")), Retired = List(Contract.Get("retired"));
    internal static readonly Dictionary<string,object> Moved = (Dictionary<string,object>)Contract["moved"];
    internal static readonly Dictionary<string,List<KeyValuePair<string,Dictionary<string,string>>>> Together = ReadTogether();
    internal static readonly Dictionary<string,Dictionary<string,string>> Held = ((Dictionary<string,object>)menu["held"]).ToDictionary(p => p.Key,p => Words(p.Value));
    internal static readonly Dictionary<string,Dictionary<string,object>> Needs = ((Dictionary<string,object>)menu["needs"]).ToDictionary(p => p.Key,p => (Dictionary<string,object>)p.Value);
    internal static readonly Dictionary<string,List<MenuApart>> Apart = ReadApart();
    internal static readonly Dictionary<string,Dictionary<string,string>> Absent = ((Dictionary<string,object>)menu["absent"]).ToDictionary(p => p.Key,p => Words(p.Value));
    internal static readonly Dictionary<string,string> KeptBack = Words(menu.Get("kept_back"));
    internal static bool KeptBackForTests;
    internal static readonly HashSet<string> Keys = new HashSet<string>(((Dictionary<string,object>)Contract["keys"]).Keys);
    static readonly Dictionary<string,MenuPart> homes = ReadHomes();

    static Dictionary<string,object> Read() {
        using (var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("graphics-contract.json"))
        using (var reader = new StreamReader(stream,Encoding.UTF8))
            return Files.Json.Deserialize<Dictionary<string,object>>(reader.ReadToEnd());
    }
    internal static string[] List(object value) {
        var list = value as ArrayList;
        return list == null ? new string[0] : list.Cast<object>().Select(Convert.ToString).ToArray();
    }
    static Dictionary<string,string> Words(object value) {
        var d = value as Dictionary<string,object>;
        return d == null ? new Dictionary<string,string>() : d.ToDictionary(p => p.Key,p => Convert.ToString(p.Value));
    }
    internal static Dictionary<string,object> IntoPlace(Dictionary<string,object> settings) { return GraphicsSettings.BoxLeft(IntoPlace(settings,Moved),true); }
    internal static Dictionary<string,object> PresetIntoPlace(Dictionary<string,object> settings) {
        var placed = IntoPlace(settings,Moved);
        if (placed != null && placed.Get(MfgUnlocker.Field) == null) placed.Remove(MfgUnlocker.Field);
        return placed;
    }
    internal static Dictionary<string,object> IntoPlace(Dictionary<string,object> settings,Dictionary<string,object> moved) {
        if (settings == null) return null;
        foreach (string mark in GraphicsPresets.Marks) {
            var kept = settings.Get(mark) as Dictionary<string,object>;
            if (kept != null) { IntoPlace(kept.Get("settings") as Dictionary<string,object>,moved); IntoPlace(kept,moved); }
        }
        var title = settings.Get(TitlePrefix.TrimEnd('.')) as Dictionary<string,object>;
        if (title == null) return settings;
        foreach (var pair in moved) {
            var rule = (Dictionary<string,object>)pair.Value;
            string from = pair.Key.Substring(TitlePrefix.Length), to = ((string)rule["to"]).Substring(TitlePrefix.Length);
            object was;
            if (!title.TryGetValue(from,out was)) continue;
            title.Remove(from);
            if (title.ContainsKey(to)) continue;
            string level = GraphicsSettings.AtDefault(was) ? null : LevelNow(Words(rule.Get("words")),was);
            if (level != null) title[to] = level;
            else if (GraphicsSettings.AtDefault(was)) title[to] = was;
        }
        return settings;
    }
    static string LevelNow(Dictionary<string,string> words,object was) {
        string said = was is string ? ((string)was).Trim() : was is int || was is long ? Convert.ToString(was,System.Globalization.CultureInfo.InvariantCulture) : null, level;
        if (said == null) return null;
        string known = words.Keys.FirstOrDefault(word => word.Equals(said,StringComparison.OrdinalIgnoreCase));
        return words.TryGetValue(known ?? "*",out level) ? level : null;
    }
    static List<MenuPage> ReadPages() {
        var pages = new List<MenuPage>();
        foreach (Dictionary<string,object> said in (ArrayList)menu["pages"]) {
            var page = new MenuPage { Id = (string)said["page"], Label = (string)said["label"], Icon = (string)said["icon"] };
            foreach (Dictionary<string,object> group in (ArrayList)said["groups"])
                page.Parts.Add(new MenuPart { Id = (string)group["group"], Label = group.Get("label") as string, Within = group.Get("within") as string,
                    Fold = Equals(group.Get("fold"),true), Support = group.Get("tag") as string == "support", Page = page,
                    Rows = List(group.Get("rows")), Launcher = List(group.Get("launcher")), Shortcuts = List(group.Get("shortcuts")) });
            pages.Add(page);
        }
        // Indica QoL Improvements: synthetic launcher-only fold above DLC on F10's System page.
        foreach (var page in pages) {
            if (page.Id != "system") continue;
            int at = page.Parts.FindIndex(p => p.Id == "addons");
            if (at < 0) at = page.Parts.Count;
            page.Parts.Insert(at,new MenuPart {
                Id = "qol", Label = "menu.part.qol", Fold = true, LauncherOnly = true, Page = page,
                Rows = new[]{ QolRows.FairRaces,QolRows.Kerosene,QolRows.Spotify,QolRows.Discord,QolRows.Motels,QolRows.Homestead },
                Launcher = new string[0], Shortcuts = new string[0]
            });
        }
        return pages;
    }
    static Dictionary<string,List<KeyValuePair<string,Dictionary<string,string>>>> ReadTogether() {
        var all = new Dictionary<string,List<KeyValuePair<string,Dictionary<string,string>>>>();
        foreach (var row in (Dictionary<string,object>)menu["together"])
            all[row.Key] = ((Dictionary<string,object>)row.Value).Select(level => new KeyValuePair<string,Dictionary<string,string>>(level.Key,Words(level.Value))).ToList();
        return all;
    }
    static Dictionary<string,List<MenuApart>> ReadApart() {
        var said = menu.Get("apart") as Dictionary<string,object> ?? new Dictionary<string,object>();
        return said.ToDictionary(p => p.Key,p => ((ArrayList)p.Value).Cast<Dictionary<string,object>>()
            .Select(r => new MenuApart { With = (string)r["with"], At = r["at"] is ArrayList ? ((ArrayList)r["at"]).ToArray() : new[]{r["at"]}, While = r.Get("while"), ButWith = r.Get("but_with") as string, Why = (string)r["why"] }).ToList());
    }
    static Dictionary<string,MenuPart> ReadHomes() {
        var found = new Dictionary<string,MenuPart>();
        foreach (var part in Pages.SelectMany(p => p.Parts))
            foreach (string row in part.Written) found[row] = part;
        return found;
    }

    internal static MenuPage PageOf(string id) { return Pages.First(p => p.Id == id); }
    internal static MenuPart PartOf(string id) { return Pages.SelectMany(p => p.Parts).First(p => p.Id == id); }
    internal static bool Placed(string row) { return homes.ContainsKey(row); }
    internal static MenuPart HomeOf(string row) {
        MenuPart part;
        if (homes.TryGetValue(row,out part)) return part;
        foreach (string prefix in new[]{KeyRows,PadRows})
            if (row.StartsWith(prefix,StringComparison.Ordinal) && homes.TryGetValue(prefix + "*",out part)) return part;
        if (row.StartsWith(Sections + ".",StringComparison.Ordinal)) return homes[Sections];
        return homes[Rest];
    }
    internal static List<MenuPart> Path(MenuPart part) {
        var path = new List<MenuPart>();
        for (var at = part; at != null; at = at.Within == null ? null : PartOf(at.Within)) path.Insert(0,at);
        return path;
    }
    internal static IEnumerable<string> RowsOf(MenuPart part) {
        foreach (string row in part.Written) {
            if (row == KeyRows + "*") foreach (string action in KeyBinds) yield return KeyRows + action;
            else if (row == PadRows + "*") foreach (string button in GameMenu.PadButtons) yield return PadRows + button;
            else if (row == Sections) foreach (string name in GameMenu.Sections) yield return Sections + "." + name;
            else if (row == Rest) foreach (var s in GameMenu.Settings.Where(s => !Placed(s.Key) && !Unread.Contains(s.Key))) yield return s.Key;
            else yield return row;
        }
    }
    static IEnumerable<string> KeyBinds {
        get { return GameMenu.Actions.Concat(Shell.FootExtras).Concat(GameMenu.FlightExtras).Where(name => !Placed(KeyRows + name)); }
    }

    internal static bool InPanel(string key) { return key.IndexOf('.') > 0 && !Keys.Contains(key) && !key.StartsWith(TitlePrefix,StringComparison.Ordinal); }
    internal static string RowOf(string key) {
        if (key.StartsWith(TitlePrefix,StringComparison.Ordinal)) return key.Substring(TitlePrefix.Length);
        string row;
        return Beside.TryGetValue(key,out row) ? row : key;
    }
    internal static List<string> KeysOf(string row) {
        var keys = new List<string>();
        if (Keys.Contains(row)) keys.Add(row);
        else if (GameMenu.InTitle(row)) keys.Add(TitlePrefix + row);
        keys.AddRange(Beside.Where(p => p.Value == row).Select(p => p.Key));
        return keys;
    }
    internal static bool Shown(string row) {
        string variable;
        return KeptBackForTests || !KeptBack.TryGetValue(row,out variable) || (Environment.GetEnvironmentVariable(variable) ?? "").Trim() == "1";
    }
    internal static bool Kept(string key) {
        string effect;
        return GraphicsSettings.Effects.TryGetValue(key,out effect) && effect == "kept";
    }
}

internal static partial class GameMenu {
    static readonly string[] OwnKeys = {"upscaler","upscaler_mode","render_scale","upscaler_sharpening","frame_generation","frame_generator","reflex","texture_detail",
        "draw_distance","crowd_density","traffic_density"};
    internal static bool InTitle(string key) { return !OwnKeys.Contains(key) && Find(key) != null; }
}
}
