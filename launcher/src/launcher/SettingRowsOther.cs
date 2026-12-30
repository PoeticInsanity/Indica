// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    void PickPanel(string name,string value) { PickOverlay("overlay",name,value); }
    SettingRow PanelRow(RowsNow n,string name,string key = null) { return PanelLine(n,"overlay." + name,M("panel." + (key ?? name)),M("panel.help." + (key ?? name))); }

    void PanelRows(Dictionary<string,Func<RowsNow,SettingRow>> all) {
        all["overlay.shown"] = n => null;
        all["overlay.measure"] = n => null;
        all["overlay.limiter"] = n => null;
        all["overlay.view"] = n => PanelLine(n,"overlay.view",M("panel.adv.view"),M(DirectCycle(n) ? "panel.help.direct_cycle" : "panel.adv.help_view"))
            .Segments(new[]{M("panel.adv.views.0"),M("panel.adv.views.1")},OverlayField(n,"overlay","view") == "advanced" ? 1 : 0,i => PickPanel("view",Quoted(i == 1 ? "advanced" : "simple")),0);
        all["overlay.corner"] = n => PanelLine(n,"overlay.corner",M("panel.position"),M("panel.help.corner")).Named(Enumerable.Range(0,4).Select(i => M("panel.corners." + i)).ToArray(),
            Math.Max(0,Array.IndexOf(GameMenu.Corners,OverlayField(n,"overlay","corner") ?? "top-left")),i => PickPanel("corner",Quoted(GameMenu.Corners[i])),Array.IndexOf(GameMenu.Corners,"top-left"));
        all["overlay.large_figure"] = n => PanelRow(n,"large_figure").Segments(new[]{M("panel.large_figure.displayed"),M("panel.large_figure.rendered")},OverlayField(n,"overlay","large_figure") == "rendered" ? 1 : 0,
            i => PickPanel("large_figure",Quoted(i == 1 ? "rendered" : "displayed")),0);
        all["overlay.flow_shown"] = n => PanelSwitch(PanelRow(n,"flow_shown"),"overlay","flow_shown",OnlyTrue(n,"flow_shown"),false);
        all["overlay.cycle_key"] = n => PanelKey(n,"cycle_key",M(DirectCycle(n) ? "panel.help.direct_cycle" : "panel.help.cycle_key"));
        all["overlay.key"] = n => PanelKey(n,"key",M("panel.help.key"));
        all["overlay.alerts"] = n => PanelRow(n,"alerts").Segments(GameMenu.AlertModes.Select(m => M(m == "off" ? "off" : "panel.alerts." + m)).ToArray(),
            Math.Max(0,Array.IndexOf(GameMenu.AlertModes,GameMenu.AlertMode(OverlayField(n,"overlay","alerts")))),i => PickPanel("alerts",Quoted(GameMenu.AlertModes[i])),Array.IndexOf(GameMenu.AlertModes,GameMenu.AlertMode(null)));
        all["overlay.shader_badge"] = n => {
            string badge = OverlayField(n,"overlay","shader_badge") ?? "true";
            return PanelRow(n,"shader_badge").Turn(M("off"),M("on"),!(badge == "false" || badge == "off" || badge == "0" || badge == "no"),on => PickPanel("shader_badge",on ? "true" : "false"),true);
        };
        all["overlay.opacity"] = n => {
            int now = PanelBackground.Opacity(OverlayField(n,"overlay","opacity")), rest = PanelBackground.Opacity(null);
            var steps = Enumerable.Range(0,(100 - PanelBackground.Minimum) / PanelBackground.Step + 1).Select(i => PanelBackground.Minimum + i * PanelBackground.Step).Union(new[]{now,rest}).OrderBy(v => v).ToList();
            return PanelLine(n,"overlay.opacity",M("panel.opacity"),PanelBackground.Enabled ? M("panel.help.opacity") : null)
                .Slides(steps.Select(v => Percent(v)).ToArray(),steps.IndexOf(now),i => PickPanel("opacity",steps[i].ToString(CultureInfo.InvariantCulture)),steps.IndexOf(rest));
        };
        all["overlay.scale"] = n => PanelRow(n,"scale").Steps(GameMenu.Scales.Select(s => Times(s / 100.0)).ToArray(),Math.Max(0,Array.IndexOf(GameMenu.Scales,GameMenu.ScaleOf(OverlayField(n,"overlay","scale")))),
            i => PickPanel("scale",GameMenu.Scales[i].ToString(CultureInfo.InvariantCulture)),Array.IndexOf(GameMenu.Scales,100));
        all["overlay.simple_background"] = n => !PanelBackground.Enabled ? null : PanelSwitch(n,PanelRow(n,"simple_background"),"overlay","simple_background",true);
        all["overlay.simple_top_center"] = n => !GameMenu.BandEnabled ? null : PanelSwitch(PanelRow(n,"simple_top_center"),"overlay","simple_top_center",OnlyTrue(n,"simple_top_center"),false);
        all["overlay.simple_fps"] = n => PanelSwitch(PanelRow(n,"simple_fps"),"overlay","simple_fps",OnlyTrue(n,"simple_fps"),false);
        all["overlay.simple_close"] = n => !OverlayKey.SimpleCloseEnabled ? null : PanelSwitch(PanelRow(n,"simple_close"),"overlay","simple_close",OnlyTrue(n,"simple_close"),false);
        all["overlay.prep_overlay"] = n => PanelRow(n,"prep_overlay").Locked(PrepOverlay.Forced.HasValue ? ForcedBy(PrepOverlay.Variable) : null)
            .Segments(new[]{M("panel.prep_overlay.badge"),M("panel.prep_overlay.fullscreen")},PrepOverlay.Forced ?? (OverlayField(n,"overlay",PrepOverlay.Field) == "fullscreen" ? 1 : 0),i => PickPanel(PrepOverlay.Field,PrepOverlay.Value(i)),0);
        all["overlay.bench_size"] = n => PanelRow(n,"bench_size").Segments(new[]{M("panel.bench_sizes.0"),M("panel.bench_sizes.1")},OverlayField(n,"overlay","bench_size") == "full" ? 1 : 0,
            i => PickPanel("bench_size",Quoted(GameMenu.BenchSizes[i])),0);
        all["overlay.bench_position"] = n => PanelLine(n,"overlay.bench_position",M("panel.bench_position"),GameMenu.Text(locale.Code,"panel.help.bench_position"))
            .Named(Enumerable.Range(0,4).Select(i => M("panel.corners." + i)).Concat(new[]{M("panel.centers.0"),M("panel.centers.1")}).ToArray(),
                Math.Max(0,Array.IndexOf(GameMenu.BenchPositions,OverlayField(n,"overlay","bench_position") ?? "top-left")),i => PickPanel("bench_position",Quoted(GameMenu.BenchPositions[i])),Array.IndexOf(GameMenu.BenchPositions,"top-left"));
        for (int k = 0; k < GameMenu.Sections.Length; k++) {
            int index = k; string name = GameMenu.Sections[k];
            all[MenuMap.Sections + "." + name] = n => {
                var off = new HashSet<string>((OverlayField(n,"overlay","hidden") ?? "").Split(',').Select(x => x.Trim()).Where(x => x.Length > 0));
                return PanelLine(n,MenuMap.Sections + "." + name,M("panel.sections." + index),M("panel.help.sections")).Turn(M("off"),M("on"),!off.Contains(name),on => {
                    if (on) off.Remove(name); else off.Add(name);
                    PickPanel("hidden",Quoted(String.Join(",",GameMenu.Sections.Where(off.Contains))));
                },true);
            };
        }
    }
    static bool OnlyTrue(RowsNow n,string name) { return GameMenu.SectionField(n.Text,"overlay",name,true) == "true"; }
    bool DirectCycle(RowsNow n) { return OverlayKey.SimpleCloseEnabled && OnlyTrue(n,"simple_close") && OverlayField(n,"overlay","view") != "advanced"; }
    SettingRow PanelKey(RowsNow n,string field,string help) {
        bool cycle = field == "cycle_key";
        int vk = cycle ? CycleKeyNow() : OverlayKeyNow(), own = cycle ? OverlayKey.F9 : OverlayKey.Insert, bind = cycle ? PanelCycleBind : PanelKeyBind;
        var row = PanelLine(n,"overlay." + field,M("panel." + field),help);
        row.Draws(KeySlot(bind,0,vk),() => KeyButton(cycle ? CycleKeyName(vk) : KeyName(vk),row,null,bindAction == bind,delegate { bindAction = bind; bindSlot = 0; bindNote = null; RefreshSection(); }));
        if (bindAction == bind) { if (bindNote != null) row.Warns(bindNote); else row.Note(T("overlayKeyHint")); }
        row.Set = vk != own;
        row.Clear = delegate { bindAction = -1; bindNote = null; SavePanelKey(cycle,own); RefreshSection(); };
        return row;
    }

    void SystemRows(Dictionary<string,Func<RowsNow,SettingRow>> all) {
        all["audio.device"] = DeviceLine;
        all["audio.volume"] = n => SoundLine(n,"audio.volume").Slides(Enumerable.Range(0,21).Select(i => Percent(i * 5)).ToArray(),(int)Math.Round(n.G.AudioVolume / 5.0),i => PickSound(n.G,"volume",i * 5),20);
        all["audio.mute_unfocused"] = n => SoundLine(n,"audio.mute_unfocused").Turn(M("off"),M("on"),n.G.AudioValue("mute_unfocused") is bool && (bool)n.G.AudioValue("mute_unfocused"),on => PickSound(n.G,"mute_unfocused",on),false);
        all["audio.channels"] = n => SoundLine(n,"audio.channels").Segments(new[]{M("audio.channels.auto"),M("audio.channels.stereo"),"5.1","7.1"},
            Math.Max(0,Array.IndexOf(GraphicsSettings.AudioChannels,n.G.AudioValue("channels") as string ?? "auto")),i => PickSound(n.G,"channels",GraphicsSettings.AudioChannels[i]),0);
        all["audio.latency"] = n => KeyedLine(n,"audio.latency","audio.latency").Locked(Environment.GetEnvironmentVariable("COROQ_XMA_V2") == "0" ? GameMenu.Format(M("audio.needs_switch"),"COROQ_XMA_V2=1") : null)
            .Segments(GraphicsSettings.AudioLatencies.Select(l => M("audio.latency." + l)).ToArray(),Math.Max(0,Array.IndexOf(GraphicsSettings.AudioLatencies,n.G.AudioValue("latency") as string ?? "auto")),
                i => PickSound(n.G,"latency",GraphicsSettings.AudioLatencies[i]),0);
        all["language"] = n => {
            var codes = new[]{"system"}.Concat(Locale.Codes).ToArray();
            var row = Line(n,"language",M("menu.page.language"),M("menu.language.help"),SettingRow.Live); row.Held = false;
            return row.Drops(new[]{M("system")}.Concat(Locale.Names).ToArray(),Math.Max(0,Array.IndexOf(codes,prefs.language)),i => SetLanguage(codes[i]),0);
        };
        all["console_request"] = ConsoleLine;
        all["prefs.preload"] = n => {
            var row = Line(n,"prefs.preload",T("preload"),T("preloadHint"),SettingRow.Next); row.Held = false;
            if (n.Game == null) return null;
            return row.Turn(M("off"),M("on"),n.Game.preload && Product.PreloadAllowed,on => { n.Game.preload = on; Persist(); RefreshSection(); },true).Locked(Product.PreloadAllowed ? null : ForcedBy("COROQ_PIPELINE_PRECOMPILE"));
        };
        all["restart"] = n => {
            if (!(playing && playGame == n.Game)) return null;
            return PanelLine(n,"restart",M("menu.restart"),M("menu.restart.help")).Acts(T("updateRestart"),delegate { RestartGame(n.Game); });
        };
        all["dlc.enabled"] = n => AddOns(n,"dlc.enabled",M("menu.dlc.all"),M("menu.dlc.help"),AllAddOns(n),on => PickOverlay("dlc","enabled",on ? "true" : "false"));
        foreach (string addon in DlcAddons) {
            string word = addon;
            all["dlc." + word] = n => {
                var off = DlcDisabled(GameMenu.SectionField(n.Text,"dlc","disabled")); bool every = AllAddOns(n);
                return AddOns(n,"dlc." + word,M("menu.dlc." + word),GameMenu.Text(locale.Code,"menu.dlc." + word + ".help"),every && !off.Contains(word),on => {
                    off.Remove(word); if (!on) off.Add(word);
                    PickOverlay("dlc","disabled",DlcList(off));
                }).Locked(every ? null : M("menu.dlc.all_off"));
            };
        }
        all["about.version"] = n => AboutLine(n,"about.version",Product.Version);
        all["about.authors"] = n => AboutLine(n,"about.authors",M("menu.about.authors.value"));
        all["about.license"] = n => AboutLine(n,"about.license",M("menu.about.license.value"));
        all["about.third_party"] = n => AboutLine(n,"about.third_party",M("menu.about.third_party.value"));
    }
    SettingRow AboutLine(RowsNow n,string id,string value) {
        var row = PanelLine(n,id,M("menu." + id),M("menu." + id + ".help")).Says(value);
        row.When = null;
        return row;
    }
    SettingRow SoundLine(RowsNow n,string id) {
        return KeyedLine(n,id,id).Locked(Environment.GetEnvironmentVariable("COROQ_AUDIO_PROXY") == "0" ? GameMenu.Format(M("audio.needs_switch"),"COROQ_AUDIO_PROXY=1") : null);
    }
    void PickSound(GraphicsSettings g,string name,object value) { g.SetAudio(name,value); SaveAudio(g); RefreshSection(); }
    SettingRow DeviceLine(RowsNow n) {
        var g = n.G; var outputs = Outputs();
        string device = g.AudioValue("device") as string;
        bool own = String.IsNullOrEmpty(device) || device == "default";
        var labels = new List<string> { M("audio.default") };
        labels.AddRange(outputs.Select(o => o.Name));
        int at = own ? 0 : outputs.FindIndex(o => o.Id == device) + 1;
        if (!own && at == 0) { labels.Add(GameMenu.Format(M("audio.unplugged"),g.AudioValue("device_name") as string ?? device)); at = labels.Count - 1; }
        var row = SoundLine(n,"audio.device").Drops(labels.ToArray(),at,i => {
            if (i == 0) { g.SetAudio("device","default"); g.SetAudio("device_name",null); }
            else if (i <= outputs.Count) { g.SetAudio("device",outputs[i - 1].Id); g.SetAudio("device_name",outputs[i - 1].Name); }
            else return;
            SaveAudio(g); RefreshSection();
        },0);
        var windows = outputs.FirstOrDefault(o => o.Default);
        return windows == null ? row : row.Fact(M("audio.default"),windows.Name);
    }
    SettingRow ConsoleLine(RowsNow n) {
        if (n.Game == null) return null;
        string next = n.Console, session = SessionConsoleOf(n.Game);
        Func<string,int> at = console => console == null ? -1 : console == "series-s" ? 1 : 0;
        var row = Line(n,"console_request",M("panel.console"),M("panel.help.console"),SettingRow.Next)
            .Segments(new[]{"Series X","Series S"},Math.Max(0,at(next)),i => { ChooseConsole(n.Game,GameEntry.Consoles[i]); RefreshSection(); },at(session));
        if (ConsolesDiffer(session,next)) row.Note(T("consoleThisSession",ConsoleName(session)));
        if (!SeriesXPast(SettingsGpu)) return Costs(n,row,"console");
        string past = M("panel.help.console_small_card");
        bool small = next == "series-s";
        return Costs(n,small || prefs.seriesXKept ? row.Note(past) : row.Warns(past),"console",!small);
    }
    bool? AddOnsForced {
        get {
            string env = (Environment.GetEnvironmentVariable("COROQ_DLC") ?? "").Trim().ToLowerInvariant();
            return env == "1" || env == "on" ? true : env == "0" || env == "off" ? false : (bool?)null;
        }
    }
    bool AllAddOns(RowsNow n) { return AddOnsForced ?? GameMenu.Truthy(GameMenu.SectionField(n.Text,"dlc","enabled"),true); }
    SettingRow AddOns(RowsNow n,string id,string label,string help,bool on,Action<bool> turn) {
        if (n.Game == null) return null;
        var row = Line(n,id,label,help,SettingRow.Next).Locked(AddOnsForced.HasValue ? ForcedBy("COROQ_DLC") : null); row.Held = false;
        return row.Turn(M("off"),M("on"),on,turn,true);
    }
}
}
