// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class NextLaunch {
    internal const string Title = "title_settings.", Dlc = "dlc.", Neural = "dlss_nr", Lighter = SwitchKeys.Lighter, Flow = SwitchKeys.MiddleImage;
    static readonly string[] Opened = {Neural,Lighter,Flow};
    const string Generator = "frame_generator", Generates = "frame_generation";

    internal static Dictionary<string,string> Of(GraphicsSettings g,string overlay) {
        var said = new Dictionary<string,string>();
        foreach (var pair in GraphicsSettings.Effects)
            if (pair.Value == "next_start") said[pair.Key] = Word(g.Held(pair.Key));
        foreach (var pair in GraphicsSettings.NextStartValues) {
            string now = Word(g.Held(pair.Key));
            said[pair.Key] = pair.Value.Contains(now) ? now : "";
        }
        said[Generates] = g.FrameGeneration == "off" ? "" : "on";
        foreach (string key in Opened) said[key] = g.SwitchWord(key) == "off" ? "" : key == Flow ? g.SwitchWord(key) : "on";
        foreach (var s in GameMenu.Settings) {
            if (SettingsChanged.EngineKeys.Contains(s.Key) || Shell.WhenOf(s) != "next") continue;
            object v;
            said[Title + s.Key] = g.TitleSettings.TryGetValue(s.Key,out v) ? Word(v) : "";
        }
        said[Dlc + "enabled"] = GameMenu.Truthy(GameMenu.SectionField(overlay,"dlc","enabled"),true) ? "on" : "off";
        var off = Shell.DlcDisabled(GameMenu.SectionField(overlay,"dlc","disabled"));
        foreach (string addon in Shell.DlcAddons) said[Dlc + addon] = off.Contains(addon) ? "off" : "on";
        return said;
    }
    internal static Dictionary<string,string> Read(string settingsHome) {
        string overlay = null;
        try { overlay = File.ReadAllText(OverlayKey.PathIn(settingsHome)); }
        catch (Exception e) { if (!(e is FileNotFoundException || e is DirectoryNotFoundException || Diagnostics.Unavailable(e))) throw; }
        return Of(GraphicsSettings.Load(settingsHome),overlay);
    }
    internal static List<string> Changed(Dictionary<string,string> started,Dictionary<string,string> now,Func<string,bool> waits = null) {
        var changed = new List<string>(); string same;
        if (started == null || now == null) return changed;
        foreach (var pair in started) {
            string was;
            if (pair.Key == Generates || pair.Key == Generator || Opened.Contains(pair.Key)) continue;
            if (!now.TryGetValue(pair.Key,out was) || was != pair.Value) changed.Add(pair.Key);
        }
        if (GeneratorWaits(started,now)) changed.Add(Generator);
        if (waits != null) changed.AddRange(Opened.Where(key => Said(now,key) && (key != Flow || !started.TryGetValue(key,out same) || same != now[key]) && waits(key)));
        return changed;
    }
    static bool GeneratorWaits(Dictionary<string,string> started,Dictionary<string,string> now) {
        bool was = Said(started,Generator), loaded = was && Said(started,Generates);
        return Said(now,Generator) ? !loaded && (!was || Said(now,Generates)) : loaded;
    }
    internal static bool Said(Dictionary<string,string> said,string key) { string v; return said.TryGetValue(key,out v) && v != ""; }
    internal static bool On(Dictionary<string,string> said,string key) { string v; return said.TryGetValue(key,out v) && v == "true"; }
    static string Word(object v) {
        if (v == null) return "";
        if (v is bool) return (bool)v ? "true" : "false";
        return Convert.ToString(v,CultureInfo.InvariantCulture);
    }
}

internal sealed partial class Shell {
    Dictionary<string,string> launchedNext;
    void TakeLaunched(string settingsHome) {
        try { launchedNext = NextLaunch.Read(settingsHome); }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; launchedNext = null; }
    }
}
}
