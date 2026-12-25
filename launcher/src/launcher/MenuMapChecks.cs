// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;

namespace Coroq {
internal static class MenuMapChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("menuMap: " + what); }
    static string Said(IEnumerable<string> list) { return String.Join(", ",list); }

    internal static void Run() {
        Need(Said(MenuMap.Pages.Select(p => p.Id)) == "quick, graphics, display, controls, sound, overlay, system","the pages in order (" + Said(MenuMap.Pages.Select(p => p.Id)) + ")");
        Need(MenuMap.Pages.Select(p => p.Label).SequenceEqual(GameMenu.Tabs),"the categories named as in the game");
        var parts = MenuMap.Pages.SelectMany(p => p.Parts).ToList();
        Need(parts.Select(p => p.Id).Distinct().Count() == parts.Count,"each group once");
        foreach (var part in parts) {
            Need(part.Within == null || part.Page.Parts.TakeWhile(p => p != part).Any(p => p.Id == part.Within && p.Fold),part.Id + ": within a fold written before it on its page");
            Need(!part.Fold || part.Label != null,part.Id + ": a fold has a name");
            Need(MenuMap.Path(part).Last() == part && MenuMap.Path(part).All(p => p.Page == part.Page),part.Id + ": its path");
        }

        var written = parts.SelectMany(p => p.Written).ToList();
        var twice = written.GroupBy(r => r).Where(r => r.Count() > 1).Select(r => r.Key).ToList();
        Need(twice.Count == 0,"a row stands in one place (" + Said(twice) + ")");
        var shown = parts.SelectMany(MenuMap.RowsOf).ToList();
        twice = shown.GroupBy(r => r).Where(r => r.Count() > 1).Select(r => r.Key).ToList();
        Need(twice.Count == 0,"nor once the lists of keys, buttons and other settings are written out (" + Said(twice) + ")");
        var place = new HashSet<string>(shown);

        var lost = MenuMap.Keys.Where(k => !place.Contains(MenuMap.RowOf(k)) && k != "title_settings" && k != "display" && k != "audio" && k != "recommended").ToList();
        Need(lost.Count == 0,"every key of the settings file has its row (" + Said(lost) + ")");
        lost = GameMenu.Settings.Select(s => s.Key).Where(k => !place.Contains(k) && !MenuMap.Unread.Contains(k) && !MenuMap.Beside.ContainsKey(k)).ToList();
        Need(lost.Count == 0,"every setting of the game has its row (" + Said(lost) + ")");
        lost = SwitchKeys.All.Select(s => s.Key).Where(k => !place.Contains(MenuMap.RowOf(k))).ToList();
        Need(lost.Count == 0,"every switch has its row (" + Said(lost) + ")");
        lost = MenuMap.Beside.Values.Distinct().Where(r => !place.Contains(r)).ToList();
        Need(lost.Count == 0,"a key goes beside a row that stands (" + Said(lost) + ")");
        lost = GameMenu.Actions.Concat(Shell.FootExtras).Concat(GameMenu.FlightExtras).Select(a => MenuMap.KeyRows + a).Concat(GameMenu.PadButtons.Select(b => MenuMap.PadRows + b)).Where(r => !place.Contains(r)).ToList();
        Need(lost.Count == 0,"every action has its key and every button its row (" + Said(lost) + ")");

        foreach (var part in parts) foreach (string shortcut in part.Shortcuts) Need(place.Contains(shortcut) && MenuMap.HomeOf(shortcut).Page != part.Page,"the shortcut " + shortcut + " has its place on another page");
        foreach (string row in shown) Need(MenuMap.RowsOf(MenuMap.HomeOf(row)).Contains(row),row + " is found where it stands");
        foreach (var row in MenuMap.Together) {
            Need(place.Contains(row.Key),row.Key + " has its row");
            foreach (var level in row.Value) foreach (var member in level.Value) {
                var s = GameMenu.Find(member.Key);
                Need(s != null && s.Choices.Contains(member.Value),row.Key + ", " + level.Key + ": " + member.Key + " = " + member.Value + " is one of its values");
            }
            Need(row.Value.Select(l => Said(l.Value.Keys)).Distinct().Count() == 1,row.Key + ": each level sets the same settings");
        }
        foreach (string code in Locale.Codes) {
            foreach (string key in MenuMap.Pages.Select(p => p.Label).Concat(parts.Where(p => p.Label != null).Select(p => p.Label)).Concat(parts.Where(p => p.Fold).Select(p => p.Label + ".help")).Concat(MenuMap.Names.Values).Concat(MenuMap.Flags.Values.Distinct().Select(f => "menu.flag." + f)))
                Need(!String.IsNullOrWhiteSpace(GameMenu.Text(code,key)),code + ": " + key);
        }
        foreach (string row in MenuMap.Names.Keys.Concat(MenuMap.Flags.Keys)) Need(place.Contains(row),"the name or the flag of " + row + " belongs to a row");
        Console.WriteLine("menuMap: " + MenuMap.Pages.Count + " pages, " + parts.Count + " groups, " + shown.Count + " rows, each in one place; every key of the settings file, every setting of the game, every switch, key and button has its row; shortcuts, levels, names and flags all found");
    }
}

internal sealed partial class Shell {
    static readonly KeyValuePair<string,Hardware>[] MappedCards = {
        new KeyValuePair<string,Hardware>("RTX 4070",CardOf("NVIDIA GeForce RTX 4070",0x10de,12)), new KeyValuePair<string,Hardware>("RTX 5080",CardOf("NVIDIA GeForce RTX 5080",0x10de,16)),
        new KeyValuePair<string,Hardware>("RTX 3070",CardOf("NVIDIA GeForce RTX 3070",0x10de,8)), new KeyValuePair<string,Hardware>("RX 9070 XT",RegenerationHardware()),
        new KeyValuePair<string,Hardware>("RX 5700 XT",CardOf("AMD Radeon RX 5700 XT",0x1002,8,0)), new KeyValuePair<string,Hardware>("Arc B580",CardOf("Intel Arc B580",0x8086,12)),
        new KeyValuePair<string,Hardware>("no card",null) };
    static Hardware CardOf(string name,int vendor,long gib,int dxr = 11) {
        var gpu = new Gpu { name = name, vendor = vendor, vram = gib << 30, fl12 = true, sm66 = true, mesh = true, bindless = true, root11 = true, upload_heap = true, dxr = dxr, probed = true, cpu_visible = gib << 30 };
        return new Hardware { gpus = new[]{ gpu }, physical = 8, logical = 16, ram = 32L << 30, available_ram = 16L << 30, Build = "26100" };
    }
    static readonly Dictionary<string,string> HiddenRows = new Dictionary<string,string> { {"overlay.shown","the game alone shows and hides its panel"}, {"overlay.measure","the running game measures"}, {"overlay.limiter","the running game says what limits it"}, {"restart","the button of the changes' bar"}, {"xefg_mfg","said only when its variable is set"} };

    internal static void MenuMapWindowChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("menuMap (window): " + what); };
        var everywhere = MenuMap.Pages.SelectMany(p => p.Parts).SelectMany(MenuMap.RowsOf).ToList();
        var seen = new HashSet<string>();
        var reasons = new List<string>();
        int drawn = 0;
        foreach (var card in MappedCards) {
            var shell = SettingsWindow(home,"en");
            shell.hardware = card.Value; shell.demoNativeEnabled = true;
            if (card.Key == "RX 9070 XT") shell.demoCapabilities = RegenerationCapabilities();
            TrueKeys.ForTests = card.Key == "Arc B580" ? new TrueKeys() : null;
            foreach (string upscaler in new[]{"dlss","fsr","xess","off"}) foreach (string generation in new[]{"off","2x"}) {
                var g = GraphicsSettings.Defaults();
                g.Upscaler = upscaler; g.FrameGeneration = generation; g.DlssMode = "custom"; g.RenderScale = 70;
                if (generation == "off" && upscaler == "off") g.RayTracingMode = "off";
                if (generation != "off") { g.SetDisplay("hdr","on"); g.FrameWarp = true; g.SetSwitch("dlss_nr",SwitchKeys.Find("dlss_nr").Words.First(w => w != "off")); g.SetDisplay("shape","21:9"); g.FirstPerson = true; }
                shell.demoGraphics = g; shell.keyContext = (shell.keyContext + 1) % GameMenu.Contexts.Length; shell.padContext = shell.keyContext % GameMenu.PadContexts;
                string where = card.Key + ", " + upscaler + ", " + generation + ", " + GameMenu.Contexts[shell.keyContext];
                var n = shell.RowsFor(shell.current);
                foreach (string id in everywhere) {
                    SettingRow row;
                    try { row = shell.MakeRow(id,n); }
                    catch (Exception e) { throw new InvalidOperationException("menuMap (window): " + where + ": " + id + ": " + e.GetType().Name + ": " + e.Message); }
                    if (row == null) continue;
                    seen.Add(id);
                    need(!String.IsNullOrWhiteSpace(row.Label) && row.Label != id && !row.Label.StartsWith("menu.",StringComparison.Ordinal),where + ": the name of " + id + " (" + row.Label + ")");
                    need(row.At < row.Labels.Length && (row.At >= 0 || row.Kind == RowKind.Own || row.Kind == RowKind.Say || row.Kind == RowKind.Act || !String.IsNullOrEmpty(row.Other)),
                        where + ": " + id + " says its value (" + row.At + " of " + row.Labels.Length + ", " + row.Other + ")");
                    if (!row.Free && String.IsNullOrEmpty(row.Lock)) reasons.Add(where + ": " + id);
                    if (id == "dlss_nr") need(row.Notes.Contains(shell.M("menu.sw.dlss_nr.rtx40")) == (card.Key == "RTX 4070"),where + ": DLSS 5 is said unofficial on an RTX 40 alone");
                }
            }
            foreach (var page in MenuMap.Pages) { shell.RowsShown(page.Id); drawn += shell.pane.Rows.Count; }
        }
        TrueKeys.ForTests = null;
        need(reasons.Count == 0,"a row that cannot be changed says why (" + String.Join(" | ",reasons.Take(8)) + ")");
        var dead = everywhere.Where(id => !seen.Contains(id) && !HiddenRows.ContainsKey(id)).ToList();
        need(dead.Count == 0,"every row shows with one card or another (" + String.Join(", ",dead) + ")");
        Console.WriteLine("menuMap (window): " + seen.Count + " of " + everywhere.Count + " rows made on " + MappedCards.Length + " cards with each upscaler, with and without frame generation; each named, with its value or its reason; " + drawn + " drawn");
    }
}
}
