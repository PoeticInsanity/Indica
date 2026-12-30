// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class LaunchDefaults {
    internal static string TitleFolder(string home,GameEntry g) { return Path.Combine(home,"games",Shell.TitleKey(g)); }

    internal static Display GameMonitor(GraphicsSettings g,IList<Display> displays) {
        if (displays == null || displays.Count == 0) return null;
        return Displays.Chosen(displays,g.DisplayValue("monitor") as string,g.DisplayValue("monitor_id") as string) ?? displays.FirstOrDefault();
    }

    internal static FrameGen HeedEngineCard(Hardware hardware,string latestSettingsHome,bool demo) {
        var engine = demo ? null : FrameGen.FromFile(Path.Combine(Path.GetDirectoryName(GraphicsSettings.PathIn(latestSettingsHome)),"capabilities.json"));
        var gpu = hardware == null ? null : hardware.Preferred;
        if (gpu != null) gpu.EngineSeries = Shell.EngineSeriesFor(gpu,engine);
        return engine;
    }

    internal static Tuning Tuned(string home,Preferences prefs,Hardware hardware,IList<Display> displays,bool demo) {
        string latest = home;
        if (!demo) {
            var last = prefs.library.Where(x => x.lastPlayed > 0).OrderByDescending(x => x.lastPlayed).FirstOrDefault();
            if (last != null) latest = TitleFolder(home,last);
        }
        var engine = HeedEngineCard(hardware,latest,demo);
        var t = Tuning.For(hardware,demo || Engine.HasFsr(Engine.Folder),demo || Engine.HasXess(Engine.Folder));
        if (t != null && engine != null && (engine.VideoMemoryGiB == 0 || Math.Abs(engine.VideoMemoryGiB - Hardware.GiB(hardware.Preferred.vram)) <= 1))
            t.AfterGame(engine);
        var screen = t == null || displays == null ? null : displays.FirstOrDefault(m => m.Primary) ?? displays.FirstOrDefault();
        if (screen != null) t.FitOutput(screen.Width,screen.Height);
        return t;
    }

    internal static int[] OutputOf(GraphicsSettings g,Preferences prefs,IList<Display> displays,string gameConsole) {
        var screen = GameMonitor(g,displays);
        string console = Shell.NextConsoleOf(g.ConsoleRequest,gameConsole,prefs.console);
        int width = screen != null ? screen.Width : 0, height = screen != null ? screen.Height : 0;
        if (OutputShapes.ChosenSize) return OutputShapes.Plan(g,console,width,height).Scene;
        return OutputShapes.Parse(g.Resolution) ?? OutputShapes.ScreenFit(console,width,height);
    }

    internal static PresetPc PcFor(GraphicsSettings g,Preferences prefs,Hardware hardware,IList<Display> displays,Tuning tuned,string gameConsole) {
        var output = OutputOf(g,prefs,displays,gameConsole);
        var gpu = hardware == null ? null : hardware.Preferred;
        return new PresetPc { Tuned = tuned, Hardware = hardware, Lines = output == null ? 0 : output[1], Dxr = gpu == null || gpu.Dxr11 };
    }

    internal static string FirstPreset(Preferences prefs,Tuning tuned,Hardware hardware) {
        return GraphicsPresets.First.Contains(prefs.firstPreset) ? prefs.firstPreset : GraphicsPresets.StartsWith(new PresetPc { Tuned = tuned, Hardware = hardware });
    }

    internal static void RecommendFresh(string home,Preferences prefs,Hardware hardware,IList<Display> displays,string dir,Func<GraphicsSettings,PresetPc> pcFor,Action onWrote,bool demo) {
        var tuned = Tuned(home,prefs,hardware,displays,demo);
        if (tuned == null) return;
        var g = GraphicsSettings.Ensure(dir,prefs.language,tuned);
        if (g.ReadOnly) return;
        g.RecommendPicture(tuned);
        string first = FirstPreset(prefs,tuned,hardware);
        GraphicsPresets.Write(GraphicsPresets.Find(first),g,pcFor != null ? pcFor(g) : PcFor(g,prefs,hardware,displays,tuned,null));
        if (g.RayTracingMode == "dxr" && hardware != null && ((hardware.Preferred != null && !hardware.Preferred.Dxr11) || ArcRt.OffByDefault(hardware.Preferred))) g.RayTracingMode = "off";
        try { g.Save(dir,"launcher"); } finally { if (onWrote != null) onWrote(); }
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"New game settings in " + Path.GetFileName(dir) + ": the preset " + first + ", made for this PC");
    }

    internal static string TitleHome(string home,Preferences prefs,Hardware hardware,IList<Display> displays,GameEntry g,Func<GraphicsSettings,PresetPc> pcFor,Action onWrote,bool demo) {
        string dir = TitleFolder(home,g);
        if (demo) return dir;
        bool fresh = false;
        try {
            Directory.CreateDirectory(dir);
            foreach (string name in new[]{ GraphicsSettings.FileName, OverlayKey.FileName }) {
                string own = Path.Combine(dir,name), shared = Path.Combine(home,name);
                if (File.Exists(own)) continue;
                if (name == GraphicsSettings.FileName) fresh = true;
                if (File.Exists(shared)) File.Copy(shared,own);
            }
            if (fresh) RecommendFresh(home,prefs,hardware,displays,dir,pcFor,onWrote,demo);
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        return dir;
    }
}
}
