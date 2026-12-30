// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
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
        foreach (var row in MenuMap.Apart) foreach (var rule in row.Value) {
            string by = MenuMap.RowOf(rule.With), what = row.Key + " apart from " + rule.With;
            Need(place.Contains(row.Key) && MenuMap.Keys.Contains(rule.With) && place.Contains(by) && by != row.Key,what + ": two settings, each with its row");
            foreach (object at in rule.At) {
                var g = GraphicsSettings.Of(GraphicsSettings.Nested(new Dictionary<string,object> { {rule.With,at} }));
                Need(g.Refused.Count == 0 && GraphicsSettings.SameValue(g.Held(rule.With),at),what + ": " + at + " is one of its values");
            }
            List<MenuApart> back;
            Need(!MenuMap.Apart.TryGetValue(by,out back) || back.Where(o => MenuMap.RowOf(o.With) == row.Key).All(o => o.While != null && rule.Free(o.While) || rule.While != null && o.Free(rule.While)),what + ": one of the two stays free when both are on");
        }
        foreach (var row in MenuMap.Absent) Need(place.Contains(row.Key) && GameMenu.InTitle(row.Key) && row.Value.Keys.All(k => k == "why" || k == "card"),row.Key + ", greyed for good or by the card, has its place");
        foreach (var row in MenuMap.KeptBack) Need(place.Contains(row.Key) && row.Value.StartsWith("COROQ_",StringComparison.Ordinal),row.Key + ", not shown yet, has its place and the variable that shows it");
        foreach (string code in Locale.Codes) {
            foreach (string key in MenuMap.Pages.Select(p => p.Label).Concat(parts.Where(p => p.Label != null).Select(p => p.Label)).Concat(parts.Where(p => p.Fold).Select(p => p.Label + ".help")).Concat(MenuMap.Names.Values).Concat(MenuMap.Apart.Values.SelectMany(l => l).Select(r => r.Why)).Concat(MenuMap.Absent.Values.Select(r => r["why"])).Concat(MenuMap.Flags.Values.Distinct().Select(f => "menu.flag." + f)))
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
    static readonly Dictionary<string,string> HiddenRows = new Dictionary<string,string> { {"overlay.shown","the game alone shows and hides its panel"}, {"overlay.measure","the running game measures"}, {"overlay.limiter","the running game says what limits it"}, {"restart","the button of the changes' bar"} };

    internal static void MenuMapWindowChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("menuMap (window): " + what); };
        var everywhere = MenuMap.Pages.SelectMany(p => p.Parts).SelectMany(MenuMap.RowsOf).ToList();
        var seen = new HashSet<string>();
        var reasons = new List<string>();
        int drawn = 0;
        MenuMap.KeptBackForTests = true;
        foreach (var card in MappedCards) {
            var shell = SettingsWindow(home,"en");
            shell.hardware = card.Value; shell.demoNativeEnabled = true;
            if (card.Key == "RX 9070 XT") shell.demoCapabilities = RegenerationCapabilities();
            TrueKeys.ForTests = card.Key == "Arc B580" ? new TrueKeys() : null;
            foreach (string upscaler in new[]{"dlss","fsr","xess","off"}) foreach (string generation in new[]{"off","2x"}) {
                var g = GraphicsSettings.Defaults();
                g.Upscaler = upscaler; g.FrameGeneration = generation; g.DlssMode = "custom"; g.RenderScale = 70;
                if (upscaler == "xess") g.FrameGenerator = "xess";
                if (generation == "off" && upscaler == "off") g.RayTracingMode = "off";
                if (generation != "off") { g.SetDisplay("hdr","on"); g.FrameWarp = true; g.SetSwitch("dlss_nr",SwitchKeys.Find("dlss_nr").Words.First(w => w != "off")); g.SetDisplay("shape","21:9"); g.FirstPerson = true; g.RayReconstruction = true; g.SetSwitch(RawRays.Key,RawRays.Sharp); }
                shell.demoGraphics = g; shell.keyContext = (shell.keyContext + 1) % GameMenu.Contexts.Length; shell.padContext = shell.keyContext % GameMenu.PadContexts;
                string where = card.Key + ", " + upscaler + ", " + generation + ", " + GameMenu.Contexts[shell.keyContext];
                var n = shell.RowsFor(shell.current);
                if (generation != "off") n.Text = GameMenu.WithSectionField(n.Text,"dualsense","speaker",Quoted("both"));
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
        TrueKeys.ForTests = null; MenuMap.KeptBackForTests = false;
        need(reasons.Count == 0,"a row that cannot be changed says why (" + String.Join(" | ",reasons.Take(8)) + ")");
        var dead = everywhere.Where(id => !seen.Contains(id) && !HiddenRows.ContainsKey(id)).ToList();
        need(dead.Count == 0,"every row shows with one card or another (" + String.Join(", ",dead) + ")");
        Console.WriteLine("menuMap (window): " + seen.Count + " of " + everywhere.Count + " rows made on " + MappedCards.Length + " cards with each upscaler, with and without frame generation; each named, with its value or its reason; " + drawn + " drawn");
    }
    internal static void MenuApartChecks(string home) {
        UiContext();
        Motion.Still = true;
        int before = rowsRead;
        ApartChecks(home); AbsentChecks(home); KeptBackChecks(home);
        Console.WriteLine("menuApart: " + (rowsRead - before) + " rows read: each one that another setting or the card holds says why, and is free otherwise");
    }
    internal static void MenuFlowChecks(string home) {
        UiContext();
        Motion.Still = true;
        int before = rowsRead;
        MiddleImagePlaceChecks(); MiddleStepsChecks(home); MiddleImageByHandChecks(home); MiddleImageMemoryChecks(home); MiddleImageRoomChecks(home); MiddleImageOneTableChecks(home); MiddleImageUnderALimitChecks(home); MiddleImageBesideXessChecks(home); MiddleImageLostChecks(home); GenerationLostChecks(home); FlowWhileGenerationIsPausedChecks(home);
        Console.WriteLine("menuFlow: " + (rowsRead - before) + " rows of Indica Flow read: its place, its steps, the variable, the memory of the card, XeSS and the lost cards");
    }

    static object Another(string key,params object[] than) {
        var values = ((Dictionary<string,object>)((Dictionary<string,object>)MenuMap.Contract["keys"])[key]).Get("values") as ArrayList;
        return than[0] is bool ? !(bool)than[0] : values.Cast<object>().First(v => !than.Any(t => GraphicsSettings.SameValue(v,t)));
    }
    static void KeptBackChecks(string home) {
        bool none = MenuMap.KeptBack.Count == 0;
        if (none) MenuMap.KeptBack[SwitchKeys.MiddleImage] = "COROQ_TEST_ROW";
        try { KeptBackRowsChecks(home); } finally { if (none) MenuMap.KeptBack.Clear(); }
    }
    static void KeptBackRowsChecks(string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("menuMap (kept back): " + what); };
        var shell = SettingsWindow(home,"en");
        var n = shell.RowsFor(shell.current);
        foreach (string id in MenuMap.KeptBack.Keys) {
            need(shell.MakeRow(id,n) == null && shell.HiddenRow(id,n) == null,id + " has no row");
            need(!shell.FoundSettings(id,n).Any(f => f.Key.Id == id),id + " is not found");
            need(CliSettings.Find(id) == null,id + " is no setting of coroq-cli");
            foreach (var row in MenuMap.Apart.Where(p => p.Value.Any(r => r.With == id))) {
                shell.demoGraphics = GraphicsSettings.Defaults(); shell.demoGraphics.Put(id,Another(id,row.Value.First(r => r.With == id).At));
                need(shell.MakeRow(row.Key,shell.RowsFor(shell.current)).Free,row.Key + " does not wait for " + id);
            }
            var settings = new Dictionary<string,object> { {"upscaler","dlss"}, {id,Another(id,GraphicsSettings.Defaults().Held(id))} };
            string code = Files.Json.Serialize(new Dictionary<string,object> { {"format",Presets.Format}, {"version",Presets.Version}, {"name","Shared"}, {"settings",settings} });
            Func<Dictionary<string,object>,string> left = held => String.Join(",",held.Keys.OrderBy(k => k,StringComparer.Ordinal));
            need(left(Presets.Shared(settings)) == "upscaler",id + " stays out of a shared preset");
            need(left(Presets.Import(code).Settings) == "upscaler",id + " is not taken from a preset received");
            MenuMap.KeptBackForTests = true;
            try { need(Presets.Shared(settings).ContainsKey(id) && Presets.Import(code).Settings.ContainsKey(id),id + " goes with a preset once it is shown"); } finally { MenuMap.KeptBackForTests = false; }
        }
    }
    static void MiddleImageByHandChecks(string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("menuMap (by hand): " + what); };
        var s = SwitchKeys.Find(SwitchKeys.MiddleImage); string before = Environment.GetEnvironmentVariable(s.Env);
        MenuMap.KeptBackForTests = true;
        try {
            foreach (var said in new Dictionary<string,string> { {"auto","auto"}, {" Auto ","auto"}, {"1","on"}, {"on","on"}, {"0","off"}, {"off","off"}, {"2",null} }) {
                Environment.SetEnvironmentVariable(s.Env,said.Key);
                need(SwitchKeys.Forced(s) == said.Value,s.Env + "=" + said.Key + ": " + (SwitchKeys.Forced(s) ?? "nothing"));
                var shell = RowsWindow(home,"en"); shell.demoGraphics = GraphicsSettings.Defaults();
                var row = shell.RowNow(s.Key);
                need(row.Value == shell.M(said.Value == "on" || said.Value == "off" ? said.Value : "menu.sw.auto") && !row.Free,s.Env + "=" + said.Key + " shown as " + row.Value);
            }
            Environment.SetEnvironmentVariable("COROQ_RENDER_GRID","auto");
            need(SwitchKeys.Forced(SwitchKeys.Find("render_grid")) == null,"auto means nothing to a switch that has no such word");
        } finally { Environment.SetEnvironmentVariable(s.Env,before); Environment.SetEnvironmentVariable("COROQ_RENDER_GRID",null); MenuMap.KeptBackForTests = false; }
    }
    static void AbsentChecks(string home) {
        foreach (string card in new[]{"RX 5700 XT","RTX 5080"}) foreach (object rates in new object[]{false,true,null}) {
            var shell = RowsWindow(home,"en");
            shell.hardware = MappedCards.First(c => c.Key == card).Value; shell.demoGraphics = GraphicsSettings.Defaults();
            shell.demoCapabilities = Demo.GameCaps("amd",8192,"3.1.6");
            ((Dictionary<string,object>)shell.demoCapabilities["card"])["shading_rates"] = rates;
            foreach (var row in MenuMap.Absent) {
                bool held = !row.Value.ContainsKey("card") || card == "RX 5700 XT" && Equals(rates,false);
                var now = shell.RowNow(row.Key);
                string what = "menuMap (absent): " + row.Key + ", " + card + ", rates " + (rates ?? "unknown") + ": ";
                if (now.Lock != (held ? shell.M(row.Value["why"]) : null) || now.Free == held) throw new InvalidOperationException(what + (now.Lock ?? "free"));
            }
        }
    }
    static void ApartChecks(string home) {
        MenuMap.KeptBackForTests = true;
        try { ApartRowsChecks(home); ApartRaysChecks(home); ApartWaterChecks(home); ApartRawRaysChecks(home); GrainFilterChecks(home); ApartListChecks(home); ApartReconstructionChecks(home); ApartGenerationChecks(home); } finally { MenuMap.KeptBackForTests = false; }
    }
    static void ApartListChecks(string home) {
        var rules = MenuMap.Apart["middle_image"]; var written = rules.ToArray();
        var rule = new MenuApart { With = "upscaler", At = new object[]{"off","dlss"}, Why = "menu.sw.middle_image.why.generation" };
        try {
            rules.RemoveAll(r => r.With == rule.With); rules.Add(rule);
            foreach (string card in new[]{"RTX 5080","RX 5700 XT"}) foreach (string upscaler in new[]{"off","dlss","fsr",GraphicsSettings.Auto}) {
                var shell = RowsWindow(home,"en");
                shell.hardware = MappedCards.First(c => c.Key == card).Value; shell.cardOnly = true;
                var g = shell.demoGraphics = GraphicsSettings.Defaults(); g.Upscaler = upscaler;
                foreach (var r in rules) if (r != rule) g.Put(r.With,r.At[0]);
                bool free = upscaler == "off" || upscaler == "dlss" || upscaler == GraphicsSettings.Auto && card == "RTX 5080";
                string why = shell.RowNow("middle_image").Lock;
                if (why != (free ? null : shell.M(rule.Why))) throw new InvalidOperationException("menuMap (apart): off or DLSS lets the row go, " + card + ", " + upscaler + ": " + (why ?? "free"));
            }
        } finally { rules.Clear(); rules.AddRange(written); }
    }
    static void MiddleImagePlaceChecks() {
        var part = MenuMap.Pages.SelectMany(p => p.Parts).Single(p => MenuMap.RowsOf(p).Contains(SwitchKeys.MiddleImage));
        var rows = MenuMap.RowsOf(part).ToList();
        if (part.Fold || rows.IndexOf(SwitchKeys.MiddleSteps) != rows.IndexOf(SwitchKeys.MiddleImage) + 1 || rows.IndexOf(SwitchKeys.MiddleSteps) != rows.IndexOf("frame_generation") - 1)
            throw new InvalidOperationException("menuMap: Indica Flow and the game's own frames it leaves come right above Frame generation, in sight: " + String.Join(", ",rows));
    }
    static void MiddleStepsChecks(string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("menuMap (the game's own frames): " + what); };
        var s = SwitchKeys.Find(SwitchKeys.MiddleSteps); string before = Environment.GetEnvironmentVariable(s.Env);
        try {
            foreach (string code in new[]{"en","fr"}) {
                var shell = RowsWindow(home,code); shell.demoGraphics = GraphicsSettings.Defaults();
                foreach (var word in new Dictionary<string,bool> { {"auto",true}, {"on",false}, {"off",false} }) {
                    shell.demoGraphics.SetSwitch(SwitchKeys.MiddleImage,word.Key);
                    need((shell.RowNow(s.Key) != null) == word.Value,code + ", Indica Flow " + word.Key);
                }
                shell.demoGraphics.SetSwitch(SwitchKeys.MiddleImage,"auto");
                var row = shell.RowNow(s.Key);
                need(row.Kind == RowKind.Drop && row.Labels.SequenceEqual(new[]{"20","24","30","35","40"}.Select(n => GameMenu.Format(shell.M(s.Label + ".count"),n))),code + ": " + String.Join(" | ",row.Labels));
                need(row.At == 1 && row.Rest == 1 && row.When != SettingRow.Next,code + ": 24 by itself, at once");
            }
            Environment.SetEnvironmentVariable(s.Env,"30");
            var held = RowsWindow(home,"en"); held.demoGraphics = GraphicsSettings.Defaults();
            need(held.RowNow(s.Key).At == 2 && !held.RowNow(s.Key).Free,"30 by the variable");
            Environment.SetEnvironmentVariable(s.Env,"strict");
            need(held.RowNow(s.Key).At == 1 && !held.RowNow(s.Key).Free,"a word of the variable alone");
        } finally { Environment.SetEnvironmentVariable(s.Env,before); }
    }
    static void MiddleImageMemoryChecks(string home) {
        var held12 = new[]{"RTX 2060"};
        foreach (var card in MappedCards.Where(c => c.Value != null).Concat(new[]{ new KeyValuePair<string,Hardware>("RTX 2060",CardOf("NVIDIA GeForce RTX 2060",0x10de,6)), new KeyValuePair<string,Hardware>("RTX 3080",CardOf("NVIDIA GeForce RTX 3080",0x10de,10)), new KeyValuePair<string,Hardware>("Arc B570",CardOf("Intel Arc B570",0x8086,10)) }))
            foreach (string rays in new[]{"dxr",null,"off"}) foreach (string share in new[]{"auto","on","off"}) foreach (string upscaler in new[]{"off","fsr","xess"}) foreach (string word in new[]{"auto","on"}) {
                var shell = RowsWindow(home,"en");
                shell.hardware = card.Value; shell.cardOnly = true;
                var g = shell.demoGraphics = GraphicsSettings.Defaults();
                foreach (var r in MenuMap.Apart["middle_image"]) g.Put(r.With,r.At[0]);
                g.Upscaler = upscaler; g.RayTracingMode = rays; g.AliasShare = share; g.SetSwitch("middle_image",word);
                var row = shell.RowNow("middle_image");
                bool held = MenuMap.Apart["middle_image"].Any(r => r.With == "upscaler" && !r.Free(upscaler));
                bool wanted = held12.Contains(card.Key) && share == "auto" && rays != "off" && !held;
                bool small = (card.Value.gpus[0].VideoGiB < 8 || card.Value.gpus[0].VideoGiB == 8 && share == "on") && word == "auto" && !held && !wanted;
                if (row.Notes.Contains(shell.M("menu.sw.middle_image.state.memory")) != small) throw new InvalidOperationException("menuMap (window): Auto keeps Indica Flow off under 8 GB, " + card.Key + ", " + (rays ?? "left alone") + ", " + share + ", " + upscaler + ", " + word);
                bool intel = card.Value.gpus[0].vendor == 0x8086;
                if ((row.Lock == null) == held || row.Notes.Contains(shell.M("menu.sw.middle_image.state.rays")) != (wanted && !intel) || row.Notes.Contains(shell.M("menu.sw.middle_image.state.rays_memory")) != (wanted && intel))
                    throw new InvalidOperationException("menuMap (window): the extra frames and the card's memory, " + card.Key + ", ray tracing " + (rays ?? "left alone") + ", shared surfaces " + share + ", upscaler " + upscaler + ", Indica Flow " + word + ": " + (row.Lock ?? "free") + ", " + String.Join(" ",row.Notes));
            }
    }
    static void MiddleImageBesideXessChecks(string home) {
        string before = Environment.GetEnvironmentVariable(AutoBesideXess);
        try {
            foreach (string told in new[]{null,"0","1"}) {
                Environment.SetEnvironmentVariable(AutoBesideXess,told);
                foreach (string card in new[]{"RTX 5080","RX 9070 XT","Arc B580"}) foreach (string word in new[]{"auto","on","off"}) foreach (string generator in new[]{"xess","fsr"}) foreach (string many in new[]{"2x","off"}) {
                    var shell = RowsWindow(home,"en");
                    shell.hardware = CardOf(card,card == "RTX 5080" ? 0x10de : card == "Arc B580" ? 0x8086 : 0x1002,16); shell.cardOnly = true;
                    var g = shell.demoGraphics = GraphicsSettings.Defaults();
                    foreach (var r in MenuMap.Apart["middle_image"]) g.Put(r.With,r.At[0]);
                    g.RayTracingMode = "off"; g.FrameGenerator = generator; g.FrameGeneration = many; g.SetSwitch("middle_image",word);
                    var row = shell.RowNow("middle_image");
                    bool wanted = told != "1" && word == "auto" && generator == "xess" && many == "2x";
                    if (row.Lock != null || row.Notes.Contains(shell.M("menu.sw.middle_image.state.later")) != wanted)
                        throw new InvalidOperationException("menuMap (window): Auto and the extra frames beside XeSS, " + (told ?? "nothing said") + ", " + card + ", " + word + ", " + generator + " " + many + ": " + (row.Lock ?? (wanted ? "not said" : "said")));
                }
            }
        } finally { Environment.SetEnvironmentVariable(AutoBesideXess,before); }
    }
    static void MiddleImageUnderALimitChecks(string home) {
        var variables = new[]{ FlowMindsALimit, CapFrames.Env, CapFrames.ChoiceEnv };
        var before = variables.Select(Environment.GetEnvironmentVariable).ToArray();
        try {
            foreach (string variable in variables) Environment.SetEnvironmentVariable(variable,null);
            foreach (string code in Locale.Codes) {
                var shell = RowsWindow(home,code);
                shell.hardware = CardOf("RTX 5080",0x10de,16); shell.cardOnly = true;
                string words = shell.M("menu.sw.middle_image.state.limit_low_alone");
                if (!words.Contains("60")) throw new InvalidOperationException("menuMap (window): the least limit Indica Flow goes with, " + code + ": " + words);
                foreach (string told in new[]{null,"1","0"}) foreach (string word in new[]{"auto","on","off"}) foreach (int cap in new[]{0,30,40,60,120}) foreach (string many in new[]{"off","2x"}) foreach (bool displayed in new[]{true,false}) {
                    Environment.SetEnvironmentVariable(FlowMindsALimit,told);
                    var g = shell.demoGraphics = GraphicsSettings.Defaults();
                    foreach (var r in MenuMap.Apart["middle_image"]) g.Put(r.With,r.At[0]);
                    g.RayTracingMode = "off"; g.FrameGeneration = many; g.Cap = cap; CapFrames.Set(g,displayed); g.SetSwitch("middle_image",word);
                    var row = shell.RowNow("middle_image");
                    bool wanted = told != "0" && word == "on" && many == "off" && displayed && (cap == 30 || cap == 40);
                    if (row.Notes.Contains(words) != wanted)
                        throw new InvalidOperationException("menuMap (window): Indica Flow " + word + " under a limit of " + cap + ", " + code + ", " + (told ?? "nothing said") + ", generation " + many + (displayed ? ", displayed" : ", rendered") + ": " + (wanted ? "not said" : "said"));
                }
            }
        } finally { for (int i = 0; i < variables.Length; i++) Environment.SetEnvironmentVariable(variables[i],before[i]); }
    }
    static void MiddleImageRoomChecks(string home) {
        var held = new Dictionary<string,long[]> { {"NVIDIA GeForce RTX 4070",new[]{12029L,11261L}}, {"AMD Radeon RX 7700 XT",new[]{12242L,11474L}}, {"Intel Arc B580",new[]{12118L,11349L}},
            {"NVIDIA GeForce RTX 3080",new[]{10053L,9283L}}, {"NVIDIA GeForce RTX 2080 Ti",new[]{11107L,10338L}}, {"NVIDIA GeForce RTX 5080",new[]{15977L,15209L}}, {"NVIDIA GeForce RTX 4060",new[]{7957L,7189L}}, {"AMD Radeon RX 7600",new[]{8133L,7365L}}, {"Intel Arc A750",new[]{8128L,7360L}} };
        int limit = 0;
        Func<string,string,string,int,string,string,string,string,string> said = (name,console,output,detail,mode,rays,word,share) => {
            var shell = RowsWindow(home,"en");
            shell.hardware = CardOf(name,name.StartsWith("NVIDIA",StringComparison.Ordinal) ? 0x10de : name.StartsWith("AMD",StringComparison.Ordinal) ? 0x1002 : 0x8086,8); shell.cardOnly = true;
            shell.hardware.gpus[0].vram = held[name][0] << 20; shell.hardware.gpus[0].budget = held[name][1] << 20;
            var g = shell.demoGraphics = GraphicsSettings.Defaults();
            foreach (var r in MenuMap.Apart["middle_image"]) g.Put(r.With,r.At[0]);
            g.ConsoleRequest = console; g.Upscaler = "dlss"; g.DlssMode = mode; g.Resolution = output; g.SetDisplay("shape","16:9"); g.RayTracingMode = rays; g.AliasShare = share; g.TextureDetail = detail; g.VramLimit = limit; g.SetSwitch("middle_image",word);
            var row = shell.RowNow("middle_image");
            return String.Join("; ",new[]{"state.settings","why.over","state.rays","state.rays_memory","state.memory"}.Where(key => row.Notes.Contains(shell.M("menu.sw.middle_image." + key))));
        };
        foreach (string card in new[]{"NVIDIA GeForce RTX 4070","AMD Radeon RX 7700 XT","Intel Arc B580"})
            foreach (var row in new[]{
                new[]{"2560x1440","quality","dxr","auto","auto",""}, new[]{"2560x1440","quality","off","auto","auto",""}, new[]{"3840x2160","quality","dxr","auto","auto","state.settings"},
                new[]{"3840x2160","quality","dxr","on","auto","why.over"}, new[]{"3840x2160","quality","dxr","off","auto",""}, new[]{"3840x2160","quality","dxr","auto","on",""} }) {
                string now = said(card,"series-x",row[0],0,row[1],row[2],row[3],row[4]);
                if (now != row[5]) throw new InvalidOperationException("menuMap (room for Indica Flow): " + card + ", " + String.Join(", ",row.Take(5)) + ": \"" + now + "\"");
            }
        foreach (var row in new[]{
            new[]{"3080","2560x1440","quality","dxr","auto","auto",""}, new[]{"3080","2560x1440","performance","dxr","auto","auto",""}, new[]{"3080","2560x1440","dlaa","dxr","auto","auto","state.settings"},
            new[]{"3080","2560x1440","dlaa","dxr","on","auto","why.over"}, new[]{"3080","3840x2160","quality","dxr","auto","auto","state.settings"}, new[]{"3080","2560x1440","quality","off","auto","auto",""},
            new[]{"2080 Ti","2560x1440","quality","dxr","auto","auto","state.rays"}, new[]{"2080 Ti","2560x1440","quality","off","auto","auto",""} }) {
            string now = said("NVIDIA GeForce RTX " + row[0],"series-x",row[1],0,row[2],row[3],row[4],row[5]);
            if (now != row[6]) throw new InvalidOperationException("menuMap (room for Indica Flow, 10 and 11 GB): " + String.Join(", ",row.Take(6)) + ": \"" + now + "\"");
        }
        foreach (string card in new[]{"NVIDIA GeForce RTX 4060","AMD Radeon RX 7600","Intel Arc A750"}) {
            foreach (var row in new[]{
                new[]{"series-s","1920x1080","1","quality","dxr","auto","auto",""}, new[]{"series-s","1920x1080","0","quality","dxr","auto","auto",""},
                new[]{"series-s","1920x1080","1","quality","dxr","auto","on","state.memory"}, new[]{"series-s","1920x1080","1","quality","dxr","auto","off",""},
                new[]{"series-s","1920x1080","1","performance","off","auto","auto",""}, new[]{"series-s","1920x1080","1","quality","off","auto","auto",""},
                new[]{"series-x","2560x1440","1","quality","dxr","auto","auto","state.settings"}, new[]{"series-x","2560x1440","1","quality","dxr","on","auto","why.over"},
                new[]{"series-x","2560x1440","1","quality","dxr","off","auto",""} }) {
                string now = said(card,row[0],row[1],Int32.Parse(row[2]),row[3],row[4],row[5],row[6]);
                if (now != row[7]) throw new InvalidOperationException("menuMap (room for Indica Flow, 8 GB): " + card + ", " + String.Join(", ",row.Take(7)) + ": \"" + now + "\"");
            }
        }
        foreach (var row in new[]{ new[]{"4070","9216","dxr","state.rays"}, new[]{"4070","9216","off",""}, new[]{"4070","7168","dxr",""}, new[]{"4070","11264","dxr",""},
            new[]{"5080","9216","dxr","state.rays"}, new[]{"5080","6144","off","state.memory"}, new[]{"5080","14336","dxr",""} }) {
            limit = Int32.Parse(row[1]);
            string now = said("NVIDIA GeForce RTX " + row[0],"series-s","1920x1080",1,"quality",row[2],"auto","auto");
            if (now != row[3]) throw new InvalidOperationException("menuMap (room for Indica Flow): RTX " + row[0] + " held to " + row[1] + " MB by the player, ray tracing " + row[2] + ": \"" + now + "\"");
        }
        var played = new VramFit.Card { Vram = 7957L << 20, Rtx = true, Vendor = 0x10de, Arch = "ada", Console = "series-s", Width = 1920, Height = 1080, RenderWidth = 1280, RenderHeight = 720, StreamMib = 3594,
            ObservedBudget = 6529 };
        var chosen = new VramFit.Choice { Upscaler = "dlss", DlssMode = "quality", DlssPreset = "k", FrameGeneration = "off", TextureDetail = 1 };
        if (!FlowRoom.Enough(played,chosen,7189L << 20) || FlowRoom.Enough(played,chosen,6529L << 20))
            throw new InvalidOperationException("menuMap (room for Indica Flow): it goes by what the card leaves at the start, as the engine does, not by what the last run saw");
    }
    const string FlowRoomTable = "case-flow-room.txt";
    static void MiddleImageOneTableChecks(string home) {
        string text; int read = 0; var apart = new List<string>();
        using (var r = new StreamReader(System.Reflection.Assembly.GetExecutingAssembly().GetManifestResourceStream(FlowRoomTable))) text = r.ReadToEnd();
        var shell = RowsWindow(home,"en"); shell.cardOnly = true;
        foreach (string line in text.Split(new[]{'\r','\n'},StringSplitOptions.RemoveEmptyEntries)) {
            var w = line.Split(' ');
            if (w[0] == "card") {
                shell.hardware = CardOf(String.Join(" ",w.Skip(3)),w[3] == "NVIDIA" ? 0x10de : w[3] == "AMD" ? 0x1002 : 0x8086,8);
                shell.hardware.gpus[0].vram = Int64.Parse(w[1]) << 20; shell.hardware.gpus[0].budget = Int64.Parse(w[2]) << 20;
                continue;
            }
            var g = shell.demoGraphics = GraphicsSettings.Defaults();
            g.ConsoleRequest = w[0]; g.Resolution = w[1]; g.SetDisplay("shape","16:9"); g.DlssMode = w[2]; g.RayTracingMode = w[4] == "rays" ? "dxr" : "off"; g.Upscaler = w[5];
            g.RayReconstruction = false; g.TextureDetail = 0; g.VramLimit = 0;
            if (w[5] == "off") { g.DlssMode = "quality"; g.TitleSettings["scaling_mode"] = w[2]; }
            foreach (var one in w[6].Split(',').Select(p => p.Split('=')).Where(p => p.Length == 2)) {
                if (one[0] == "frame_generation") g.FrameGeneration = one[1];
                else if (one[0] == "frame_generator") g.FrameGenerator = one[1];
                else if (one[0] == "frame_warp") g.FrameWarp = one[1] == "on";
                else if (one[0] == "dlss_rr") g.RayReconstruction = one[1] == "on";
                else if (one[0] == "texture_detail") g.TextureDetail = Int32.Parse(one[1]);
                else if (one[0] == "vram_limit") g.VramLimit = Int32.Parse(one[1]);
                else if (one[0] == "detail") { g.TitleSettings["bvh_quality"] = one[1]; g.TitleSettings["vehicle_texture_quality"] = one[1]; }
                else throw new InvalidOperationException("menuMap (one table with the engine): " + line);
            }
            var gpu = shell.SettingsGpu; var card = shell.FitCard(g);
            var count = FlowRoom.Of(card,VramFit.Choice.Of(g,gpu),gpu.budget.Value);
            long stream = card.StreamMib > 0 ? card.StreamMib : VramFit.Calibrated.StreamS;
            string now = String.Join(" ",new[]{ card.RenderWidth + "x" + card.RenderHeight, stream.ToString(), count.Starts.ToString(), count.With.ToString(), count.Room.ToString(), count.Enough ? "enough" : "short" });
            string told = String.Join(" ",new[]{ w[3], w[7], w[8], w[9], w[10], w[11] });
            if (now != told) apart.Add(gpu.name + ", " + line + ": the launcher has " + now);
            read++;
        }
        if (apart.Count > 0) throw new InvalidOperationException("menuMap (one table with the engine): " + apart.Count + " lines apart: " + String.Join(" | ",apart));
        if (read != 149) throw new InvalidOperationException("menuMap (one table with the engine): " + read + " lines");
        Console.WriteLine("menuFlow: " + read + " answers on the room for Indica Flow are the engine's");
    }
    static void MiddleImageLostChecks(string home) {
        const string Driver = "32.0.16.2114";
        string mark = Path.Combine(home,ExtraFramesMark), here = "coroq " + Product.Version + ", driver " + Driver + ", lost ";
        var said = new[]{ here + "2\n", here + "3", null, here + "1\n", here + "many", "coroq 0.9.0, driver " + Driver + ", lost 2\n", "coroq " + Product.Version + ", driver 32.0.16.211, lost 2\n", "" };
        try {
            for (int k = 0; k < said.Length; k++) foreach (string card in new[]{"RTX 5080","RX 9070 XT"}) foreach (string word in new[]{"auto","on","off"}) foreach (string upscaler in new[]{"off","fsr",GraphicsSettings.Auto}) {
                if (said[k] == null) File.Delete(mark); else File.WriteAllText(mark,said[k]);
                var shell = RowsWindow(home,"en");
                shell.hardware = card == "RTX 5080" ? CardOf("NVIDIA GeForce RTX 5080",0x10de,16) : CardOf("AMD Radeon RX 9070 XT",0x1002,16); shell.cardOnly = true;
                shell.hardware.gpus[0].driver = Driver;
                var g = shell.demoGraphics = GraphicsSettings.Defaults();
                foreach (var r in MenuMap.Apart["middle_image"]) g.Put(r.With,r.At[0]);
                g.Upscaler = upscaler; g.SetSwitch("middle_image",word);
                string taken = upscaler != GraphicsSettings.Auto ? upscaler : card == "RTX 5080" ? "dlss" : "fsr";
                bool wanted = k < 2 && word != "off" && !MenuMap.Apart["middle_image"].Any(r => r.With == "upscaler" && !r.Free(taken));
                if (shell.RowNow("middle_image").Notes.Contains(shell.M("menu.sw.middle_image.why.lost")) != wanted)
                    throw new InvalidOperationException("menuMap (window): the extra frames after two lost cards, " + card + ", " + (said[k] ?? "no mark") + ", " + word + ", upscaler " + upscaler + ": " + (wanted ? "not said" : "said"));
            }
        } finally { File.Delete(mark); }
    }
    static void GenerationLostChecks(string home) {
        const string Driver = "32.0.16.2114";
        string mark = Path.Combine(home,GenerationMark), here = "coroq " + Product.Version + ", driver " + Driver + ", lost ", before = Environment.GetEnvironmentVariable("COROQ_FG_LOSSES");
        var said = new[]{ here + "2, by dlss, with auto\n", here + "3, by fsr, with fsr", here + "2, by dlss, with dlss", null, here + "1, by dlss, with auto", here + "2", here + "many, by dlss, with auto",
            here + ", by dlss, with auto","coroq 0.9.0, driver " + Driver + ", lost 2, by dlss, with auto","coroq " + Product.Version + ", driver 32.0.16.211, lost 2, by dlss, with auto","" };
        var with = new[]{ "auto","fsr","dlss" };
        foreach (string code in Locale.Codes) if (GameMenu.Tr(code,"menu.fg_lost") == "menu.fg_lost" || !GameMenu.Tr(code,"menu.fg_lost").Contains("F10"))
            throw new InvalidOperationException("menuMap: menu.fg_lost has no words in " + code);
        try {
            for (int k = 0; k < said.Length; k++) foreach (string generation in new[]{"off","2x"}) foreach (string generator in with) foreach (string after in new[]{null,"0","4"}) {
                if (said[k] == null) File.Delete(mark); else File.WriteAllText(mark,said[k]);
                Environment.SetEnvironmentVariable("COROQ_FG_LOSSES",after);
                var shell = RowsWindow(home,"en");
                shell.hardware = CardOf("NVIDIA GeForce RTX 5080",0x10de,16); shell.cardOnly = true; shell.hardware.gpus[0].driver = Driver;
                var g = shell.demoGraphics = GraphicsSettings.Defaults();
                g.FrameGeneration = generation; g.FrameGenerator = generator == "auto" ? null : generator;
                bool wanted = after == null && generation != "off" && k < with.Length && with[k] == generator;
                if (shell.RowNow("frame_generation").Notes.Contains(shell.M("menu.fg_lost")) != wanted)
                    throw new InvalidOperationException("menuMap (window): frame generation after two lost cards, " + (said[k] ?? "no mark") + ", " + generation + ", " + generator + ", COROQ_FG_LOSSES=" + (after ?? "") + ": " + (wanted ? "not said" : "said"));
                if (g.FrameGeneration != generation || (g.FrameGenerator ?? "auto") != generator) throw new InvalidOperationException("menuMap (window): the chosen generation was changed");
            }
        } finally { File.Delete(mark); Environment.SetEnvironmentVariable("COROQ_FG_LOSSES",before); }
    }
    static void FlowWhileGenerationIsPausedChecks(string home) {
        const string Driver = "32.0.16.2114";
        string mark = Path.Combine(home,GenerationMark);
        var variables = new[]{ "COROQ_FG_LOSSES", GeneratedWithFlowVariable, AutoBesideXess };
        var before = variables.Select(Environment.GetEnvironmentVariable).ToArray();
        int heldApart = 0, noted = 0;
        try {
            foreach (string variable in variables) Environment.SetEnvironmentVariable(variable,null);
            foreach (string told in new[]{null,"0"}) foreach (var card in new[]{ new object[]{"NVIDIA GeForce RTX 5080",0x10de,15977L}, new object[]{"NVIDIA GeForce RTX 3080",0x10de,10053L}, new object[]{"NVIDIA GeForce RTX 4060",0x10de,7957L},
                new object[]{"AMD Radeon RX 9070 XT",0x1002,16304L}, new object[]{"Intel Arc B580",0x8086,12118L} })
            foreach (string generator in new[]{"auto","dlss","fsr","xess"}) foreach (string many in new[]{"2x","4x"}) foreach (string word in new[]{"auto","on","off"}) foreach (int cap in new[]{0,40}) {
                Environment.SetEnvironmentVariable(GeneratedWithFlowVariable,told);
                Func<string,bool,SettingRow> read = (generation,paused) => {
                    if (paused) File.WriteAllText(mark,"coroq " + Product.Version + ", driver " + Driver + ", lost 2, by fsr, with " + generator + "\n"); else File.Delete(mark);
                    var shell = RowsWindow(home,"en");
                    shell.hardware = CardOf((string)card[0],(int)card[1],8); shell.cardOnly = true;
                    shell.hardware.gpus[0].vram = (long)card[2] << 20; shell.hardware.gpus[0].budget = ((long)card[2] - 768) << 20; shell.hardware.gpus[0].driver = Driver;
                    var g = shell.demoGraphics = GraphicsSettings.Defaults();
                    foreach (var r in MenuMap.Apart["middle_image"]) g.Put(r.With,r.At[0]);
                    g.FrameGeneration = generation; g.FrameGenerator = generator == "auto" ? null : generator; g.Cap = cap; g.SetSwitch("middle_image",word);
                    var row = shell.RowNow("middle_image");
                    if (g.FrameGeneration != generation || (g.FrameGenerator ?? "auto") != generator || g.SwitchWord("middle_image") != word) throw new InvalidOperationException("menuMap (window): the chosen settings were changed");
                    return row;
                };
                Func<SettingRow,string> says = row => (row.Lock ?? "free") + ", " + row.Value + ", " + String.Join("; ",row.Notes);
                string off = says(read("off",false)), waits = says(read(many,true)), runs = says(read(many,false));
                if (waits != off) throw new InvalidOperationException("menuMap (window): Indica Flow while the generation is paused, " + card[0] + ", " + generator + " " + many + ", " + word + ", limit " + cap + ", " + (told ?? "nothing said") + ": " + waits + ", with it off: " + off);
                if (runs != off) { if (read(many,false).Lock != null) heldApart++; else noted++; }
            }
            if (heldApart == 0 || noted == 0) throw new InvalidOperationException("menuMap (window): beside a generation that runs, Indica Flow never says another thing: " + heldApart + ", " + noted);
        } finally { File.Delete(mark); for (int i = 0; i < variables.Length; i++) Environment.SetEnvironmentVariable(variables[i],before[i]); }
    }
    static void ApartReconstructionChecks(string home) {
        string before = Environment.GetEnvironmentVariable(RegenerationWithFlowVariable);
        try {
            foreach (string told in new[]{null,"0"," 1 ","On"}) {
                Environment.SetEnvironmentVariable(RegenerationWithFlowVariable,told);
                ApartReconstructionChecks(home,told != null && told != "0");
            }
        } finally { Environment.SetEnvironmentVariable(RegenerationWithFlowVariable,before); }
    }
    static void ApartReconstructionChecks(string home,bool together) {
        foreach (string card in new[]{"RTX 5080","RX 9070 XT"}) for (int k = 0; k < 8; k++) {
            bool nvidia = card == "RTX 5080", rebuilt = (k & 1) == 1, rays = (k & 2) == 2;
            string upscaler = (k & 4) == 4 ? GraphicsSettings.Auto : nvidia ? "dlss" : "fsr";
            var shell = RowsWindow(home,"en");
            shell.hardware = MappedCards.First(c => c.Key == card).Value; shell.cardOnly = true; shell.demoCapabilities = nvidia ? null : RegenerationCapabilities();
            var g = shell.demoGraphics = GraphicsSettings.Defaults();
            foreach (var r in MenuMap.Apart["middle_image"]) g.Put(r.With,r.At[0]);
            g.Upscaler = upscaler; g.RayTracingMode = rays ? "dxr" : "off";
            if (nvidia) g.RayReconstruction = rebuilt; else g.RayRegeneration = rebuilt;
            string why = shell.RowNow("middle_image").Lock, said = (nvidia ? "Ray Reconstruction " : "Ray Regeneration ") + (rebuilt ? "on" : "off") + (rays ? "" : ", no ray tracing");
            if (why != (!nvidia && rebuilt && rays && !together ? shell.M("menu.sw.middle_image.why.fsr_rr") : null)) throw new InvalidOperationException("menuMap (apart): " + upscaler + ", " + said + ": " + (why ?? "free"));
        }
    }
    static void ApartGenerationChecks(string home) {
        string before = Environment.GetEnvironmentVariable(GeneratedWithFlowVariable);
        try {
            foreach (string told in new[]{null,"dlss-2x","dlss","1","0"}) {
                Environment.SetEnvironmentVariable(GeneratedWithFlowVariable,told);
                ApartGenerationChecks(home,told);
            }
        } finally { Environment.SetEnvironmentVariable(GeneratedWithFlowVariable,before); }
        string chain = Environment.GetEnvironmentVariable(FrameGen.AmdSwapChain);
        try {
            Environment.SetEnvironmentVariable(FrameGen.AmdSwapChain,"1");
            foreach (string generator in new[]{null,"dlss","fsr","xess"})
                ApartGenerationCheck(home,"RX 9070 XT",MappedCards.First(c => c.Key == "RX 9070 XT").Value,"off",generator,"2x",null,generator == "xess" ? null : "generator","3840x2160");
        } finally { Environment.SetEnvironmentVariable(FrameGen.AmdSwapChain,chain); }
    }
    static void ApartGenerationChecks(string home,string told) {
        var cards = MappedCards.Where(c => c.Value != null).Concat(new[]{ new KeyValuePair<string,Hardware>("RTX 4060",CardOf("NVIDIA GeForce RTX 4060",0x10de,8)) }).ToDictionary(c => c.Key,c => c.Value);
        foreach (string card in cards.Keys) foreach (string generator in new[]{null,"dlss","fsr","xess"}) foreach (string many in new[]{"off","2x","6x","dynamic"}) {
            string held = many == "off" ? null : HeldBeside(card,generator,many,told);
            if (held == null && many != "off" && cards[card].gpus[0].vram <= 8L << 30) held = "generation_memory";
            ApartGenerationCheck(home,card,cards[card],"off",generator,many,told,held,cards[card].gpus[0].VideoGiB == 12 ? "1920x1080" : "3840x2160");
        }
        if (told == null) foreach (string card in new[]{"RTX 4070","Arc B580"})
            ApartGenerationCheck(home,card,cards[card],"xess","xess","2x",told,"generation_memory","3840x2160");
        if (told == null) foreach (string upscaler in new[]{"dlss","rebuilt","fsr","xess",GraphicsSettings.Auto}) foreach (string generator in new[]{"dlss","fsr","xess"})
            ApartGenerationCheck(home,"RTX 5080",cards["RTX 5080"],upscaler,generator,"2x",told,null,"3840x2160");
    }
    static string HeldBeside(string card,string generator,string many,string told) {
        if (told == "0" || told == "1") return told == "0" ? "generation" : null;
        bool named = generator == "fsr" || generator == "xess", forty = card == "RTX 5080" || card == "RTX 4070" || card == "RTX 4060";
        if (!named && forty) return told == "dlss-2x" && many != "2x" ? "generator" : null;
        return told != null || !named && card == "RTX 3070" ? "generator" : null;
    }
    static void ApartGenerationCheck(string home,string card,Hardware hardware,string upscaler,string generator,string many,string told,string held,string output) {
        var shell = RowsWindow(home,"en");
        shell.hardware = hardware; shell.cardOnly = true;
        var g = shell.demoGraphics = GraphicsSettings.Defaults();
        foreach (var r in MenuMap.Apart["middle_image"]) g.Put(r.With,r.At[0]);
        g.RayReconstruction = upscaler == "rebuilt"; g.RayTracingMode = "dxr";
        g.Upscaler = g.RayReconstruction ? "dlss" : upscaler; g.FrameGeneration = many; g.FrameGenerator = generator; g.ConsoleRequest = "series-x"; g.Resolution = output; g.SetDisplay("shape","16:9");
        if (upscaler != "off") g.DlssMode = "quality";
        string why = shell.RowNow(SwitchKeys.MiddleImage).Lock;
        if (why != (held == null ? null : shell.M("menu.sw.middle_image.why." + held))) throw new InvalidOperationException("menuMap (apart): the extra frames, " + (told ?? "nothing said") + ", beside " + (generator ?? "auto") + " " + many + " over " + upscaler + ", " + card + ", " + output + ": " + (why ?? "free"));
    }
    static void ApartRaysChecks(string home) {
        foreach (string choice in new[]{"water_screen_reflections:off","reflection_rays:low","distant_sun_shadows:off","full_water_reflections:on"})
        foreach (string card in new[]{"RTX 5080","RX 5700 XT"}) foreach (string rays in new[]{"dxr","console",null,"off"}) {
            string key = choice.Split(':')[0];
            var shell = SettingsWindow(home,"en");
            shell.hardware = MappedCards.First(c => c.Key == card).Value; shell.cardOnly = true;
            var g = shell.demoGraphics = GraphicsSettings.Defaults(); g.RayTracingMode = rays; g.SetTitleChoice(key,choice.Split(':')[1]);
            bool held = rays == "off" || card != "RTX 5080"; string what = "menuMap (apart): " + key + ", " + card + ", ray tracing " + (rays ?? "left alone") + ": ";
            var row = shell.RowNow(key);
            if (row.Lock != (held ? shell.M("menu.dlss_rr.why.rt_off") : null) || !row.Resets) throw new InvalidOperationException(what + (row.Lock ?? "free"));
            row.Reset();
            if (shell.RowNow(key).Resets) throw new InvalidOperationException(what + "is not at its default");
        }
    }
    static void ApartWaterChecks(string home) {
        foreach (string every in new[]{"off","on"}) foreach (string rays in new[]{"dxr","off"}) {
            var shell = RowsWindow(home,"en");
            shell.hardware = MappedCards.First(c => c.Key == "RTX 5080").Value; shell.cardOnly = true;
            var g = shell.demoGraphics = GraphicsSettings.Defaults(); g.RayTracingMode = rays; g.Put("full_reflections",every);
            string why = shell.RowNow("full_water_reflections").Lock, said = "menuMap (apart): the water, every reflection " + every + ", ray tracing " + rays + ": ";
            if (why != (rays == "off" ? shell.M("menu.dlss_rr.why.rt_off") : every == "on" ? shell.M("title.full_water_reflections.why") : null)) throw new InvalidOperationException(said + (why ?? "free"));
        }
    }
    const int MostAway = 3;
    static void ApartRawRaysChecks(string home) {
        var rays = new[]{"dxr","off"}; var words = new[]{"title","strip","raw",RawRays.Sharp};
        foreach (string upscaler in new[]{"dlss","fsr"}) foreach (string traced in rays) foreach (bool rebuilt in new[]{true,false}) foreach (string word in words) {
            var shell = RowsWindow(home,"en");
            shell.hardware = MappedCards.First(card => card.Key == "RTX 5080").Value; shell.cardOnly = true;
            var g = shell.demoGraphics = GraphicsSettings.Defaults(); g.Upscaler = upscaler; g.RayTracingMode = traced; g.RayReconstruction = rebuilt; g.SetSwitch(RawRays.Key,word);
            string said = "menuMap (apart): the reflections for Ray Reconstruction, " + String.Join(", ",upscaler,traced,rebuilt,word) + ": ";
            string why = traced == "off" ? "menu.dlss_rr.why.rt_off" : upscaler != "dlss" ? "menu.dlss_rr.why.upscaler_not_dlss" : rebuilt ? null : "menu.sw.rr_reflections.why";
            Func<string,string> named = key => key == null ? null : shell.M(key);
            var row = shell.RowNow(RawRays.Key);
            if (row == null || row.Lock != named(why)) throw new InvalidOperationException(said + (row == null ? "no row" : row.Lock ?? "free"));
            bool holds = why == null && word == RawRays.Sharp;
            if ((shell.RowNow(RawRays.Grain) != null) != holds) throw new InvalidOperationException(said + "the grain filter is " + (holds ? "out of" : "in") + " sight");
            string quality = shell.RowNow("reflection_rays").Lock, water = shell.RowNow("full_water_reflections").Lock, off = traced == "off" ? "menu.dlss_rr.why.rt_off" : null;
            if (quality != named(off ?? (holds ? "title.reflection_rays.why" : null))) throw new InvalidOperationException(said + "the quality, " + (quality ?? "free"));
            if (water != named(off ?? (holds ? "menu.sw.full_reflections.why" : null))) throw new InvalidOperationException(said + "the water, " + (water ?? "free"));
            if (off == null && shell.RowNow("full_reflections").Lock != named(holds ? "menu.sw.full_reflections.why" : null)) throw new InvalidOperationException(said + "the full resolution, " + (shell.RowNow("full_reflections").Lock ?? "free"));
        }
        foreach (var one in new[]{ new[]{"","","",null}, new[]{"1","","sharp",RawRays.Switch}, new[]{"1","strip","sharp",RawRays.Switch}, new[]{"0","","title",RawRays.Switch}, new[]{"0","sharp","title",RawRays.Switch}, new[]{"0","strip","strip",RawRays.Env}, new[]{""," Sharp ","sharp",RawRays.Env} }) {
            Func<string,string> variable = name => name == RawRays.Switch ? one[0] : name == RawRays.Env ? one[1] : null;
            if (RawRays.Forced(variable) != one[2] || RawRays.HeldBy(variable) != one[3]) throw new InvalidOperationException("menuMap: " + RawRays.Switch + "=" + one[0] + ", " + RawRays.Env + "=" + one[1] + ": " + RawRays.Forced(variable) + " by " + RawRays.HeldBy(variable));
        }
    }
    static void GrainFilterChecks(string home) {
        string before = Environment.GetEnvironmentVariable(RawRays.GrainEnv);
        try {
            foreach (var one in new[]{ new[]{"","off"}, new[]{"1","on"}, new[]{" On ","on"}, new[]{"true","on"}, new[]{"0","off"}, new[]{"yes","off"}, new[]{"not a word it knows","off"} }) {
                Environment.SetEnvironmentVariable(RawRays.GrainEnv,one[0]);
                var shell = RowsWindow(home,"en"); shell.hardware = MappedCards.First(card => card.Key == "RTX 5080").Value; shell.cardOnly = true;
                var g = shell.demoGraphics = GraphicsSettings.Defaults(); g.Upscaler = "dlss"; g.RayTracingMode = "dxr"; g.RayReconstruction = true; g.SetSwitch(RawRays.Key,RawRays.Sharp);
                var row = shell.RowNow(RawRays.Grain);
                if (row == null || (row.At == 1) != (one[1] == "on") || row.Free != (one[0] == "") || row.When == SettingRow.Next) throw new InvalidOperationException("menuMap: " + RawRays.GrainEnv + "=" + one[0] + ": " + (row == null ? "no row" : row.At + ", " + row.When + ", " + (row.Lock ?? "free")));
            }
        } finally { Environment.SetEnvironmentVariable(RawRays.GrainEnv,before); }
    }
    static void ApartRowsChecks(string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("menuMap (apart): " + what); };
        var apart = MenuMap.Apart.Where(p => !GameMenu.InTitle(p.Key)).ToDictionary(p => p.Key,p => p.Value);
        var withs = apart.Values.SelectMany(l => l).GroupBy(r => r.With).Select(r => r.First()).ToList();
        var free = new HashSet<string>(); var judged = new HashSet<string>();
        foreach (string card in new[]{"RTX 5080","RX 5700 XT","RTX 4070","RTX 3070"}) {
            bool both = card == "RTX 5080" || card == "RX 5700 XT";
            var shell = SettingsWindow(home,"en");
            shell.hardware = MappedCards.First(c => c.Key == card).Value; shell.cardOnly = true;
            Func<int,RowsNow> put = away => {
                var g = GraphicsSettings.Defaults();
                for (int i = 0; i < withs.Count; i++) g.Put(withs[i].With,(away >> i & 1) == 1 ? Another(withs[i].With,withs[i].At) : withs[i].At[0]);
                shell.demoGraphics = g;
                return shell.RowsFor(shell.current);
            };
            var plain = put(0);
            Func<List<MenuApart>,bool> canWait = rules => rules.Any(r => r.While != null || shell.RowOfId(MenuMap.RowOf(r.With),plain) != null);
            var here = apart.Where(p => { var row = both || !free.Contains(p.Key) ? shell.RowOfId(p.Key,plain) : null; return row != null && row.Lock == null && canWait(p.Value); }).ToDictionary(p => p.Key,p => p.Value);
            if (both) free.UnionWith(here.Keys);
            judged.UnionWith(here.Keys);
            var asked = withs.Select(w => here.Values.Any(l => l.Any(r => r.With == w.With))).ToList();
            for (int away = 0; away < 1 << withs.Count; away++) {
                if (withs.Where((w,i) => (away >> i & 1) == 1).Count() > MostAway) continue;
                if (asked.Where((a,i) => !a && (away >> i & 1) == 1).Any()) continue;
                var n = put(away);
                string where = card + ", " + String.Join(", ",withs.Where((r,i) => (away >> i & 1) == 1).Select(r => r.With)) + ": ";
                foreach (var row in here) {
                    var made = shell.MakeRow(row.Key,n); rowsRead++;
                    need(made != null || row.Key == "full_reflections" && !n.Traced,where + row.Key + " is out of sight");
                    string why = made == null ? null : made.Lock;
                    if (why == null) continue;
                    var by = row.Value.FirstOrDefault(r => shell.M(r.Why) == why && (away >> withs.FindIndex(w => w.With == r.With) & 1) == 1);
                    need(by != null,where + row.Key + " is held by a setting that is on (" + why + ")");
                    var other = shell.MakeRow(MenuMap.RowOf(by.With),n);
                    need(other != null && other.Free,where + row.Key + " waits for " + by.With + ", which can be changed");
                }
                foreach (var row in here) foreach (var rules in row.Value.GroupBy(r => r.With)) {
                    if (away != 1 << withs.FindIndex(w => w.With == rules.Key)) continue;
                    var other = shell.RowOfId(MenuMap.RowOf(rules.Key),n);
                    var held = other == null || other.Lock != null ? null : rules.FirstOrDefault(r => !shell.GoesWith(r.ButWith,n) && (r.While == null || GraphicsSettings.SameValue(shell.InForce(n,row.Key),r.While)));
                    need(shell.MakeRow(row.Key,n).Lock == (held != null ? shell.M(held.Why) : null),where + row.Key + (held != null ? " says why" : " is free"));
                }
            }
            foreach (var row in here.Where(p => p.Value[0].While == null)) {
                var n = put(0); var g = n.G; object rest = GraphicsSettings.Defaults().Held(row.Key);
                var by = row.Value.First(r => { var other = shell.RowOfId(MenuMap.RowOf(r.With),n); return other != null && other.Lock == null && r.ButWith == null; });
                g.Put(row.Key,Another(row.Key,rest)); g.Put(by.With,Another(by.With,by.At));
                var held = shell.RowNow(row.Key);
                need(!held.Free && held.Resets,card + ": " + row.Key + " waits, and goes back to its default all the same");
                held.Reset();
                need(GraphicsSettings.SameValue(shell.demoGraphics.Held(row.Key),rest) && !shell.RowNow(row.Key).Resets,card + ": " + row.Key + " is at its default");
            }
        }
        need(judged.SetEquals(apart.Keys),"judged on no card: " + String.Join(", ",apart.Keys.Except(judged)));
    }
}
}
