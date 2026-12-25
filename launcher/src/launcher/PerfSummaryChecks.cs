// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    static Dictionary<string,object> PerfCaps(string json) { return Files.Json.Deserialize<Dictionary<string,object>>(json); }
    static FrameGen PerfRoute(string json) { return FrameGen.From(PerfCaps(json)); }

    internal static void PerfSummaryChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("perfSummary: " + what); };
        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            foreach (string key in new[]{"perfPanelTitle","perfPanelFg","perfPanelFgOn","perfPanelRoute","perfPanelRouteOff","perfPanelRouteNgx","perfPanelRouteNgxLegacy",
                "perfPanelRouteMfg","perfPanelRouteRtx2030","perfPanelRouteFsr","perfPanelRouteXess","perfPanelVram","perfPanelVramLine","perfPanelObserved",
                "perfPanelNoVram","perfPanelNoObserved","perfPanelHint"})
                need(l.Strings.ContainsKey(key) && !String.IsNullOrWhiteSpace(l.Strings[key]) && l.Strings[key].IndexOf('!') < 0,code + ": " + key);
            need(l.T("perfPanelFgOn","×2","DLSS").Contains("×2") && l.T("perfPanelFgOn","×2","DLSS").Contains("DLSS"),code + ": FG words");
            need(l.T("perfPanelVramLine","6.0","8.0","5.5").Contains("6.0") && l.T("perfPanelVramLine","6.0","8.0","5.5").Contains("8.0") && l.T("perfPanelVramLine","6.0","8.0","5.5").Contains("5.5"),code + ": VRAM words");
        }
        var shell = new Shell(home,new Preferences { onboarded = true, language = "en" },true);
        try {
            var on = GraphicsSettings.Defaults(); on.FrameGeneration = "2x"; on.FrameGenerator = "dlss";
            var saw = PerfRoute("{\"format\":\"coroq-capabilities\",\"card\":{\"tier\":\"rtx40\",\"video_memory_mb\":16384},\"frame_generation\":{\"generators\":{\"dlss\":{\"available\":true,\"multipliers\":{\"2x\":{\"accepted\":true}}}}}}");
            saw.MfgNext(false,false); shell.RouteNextOf(saw,false,false);
            need(shell.PerfFgText(saw,on).Contains("×2") && shell.PerfFgText(saw,on).Contains("DLSS"),"FG on names multiplier and generator: " + shell.PerfFgText(saw,on));
            need(shell.PerfRouteText(saw,on) == shell.T("perfPanelRouteNgx"),"DLSS on RTX 40 names direct NGX: " + shell.PerfRouteText(saw,on));
            saw.MfgNext(true,true); shell.RouteNextOf(saw,false,false);
            var mad = GraphicsSettings.Defaults(); mad.FrameGeneration = "4x"; mad.FrameGenerator = "dlss";
            need(shell.PerfRouteText(saw,mad) == shell.T("perfPanelRouteMfg"),"loaded MFG Unlocker named for a multi-frame choice: " + shell.PerfRouteText(saw,mad));
            need(shell.PerfRouteText(saw,on) == shell.T("perfPanelRouteNgx"),"x2 stays on the direct NGX route: " + shell.PerfRouteText(saw,on));
            var rtx30 = PerfRoute("{\"format\":\"coroq-capabilities\",\"card\":{\"tier\":\"rtx30\",\"video_memory_mb\":8192},\"frame_generation\":{\"generators\":{\"dlss\":{\"available\":false},\"fsr\":{\"available\":true,\"multipliers\":{\"2x\":{\"accepted\":true}}}}}}");
            shell.RouteNextOf(rtx30,true,true);
            need(rtx30.RouteOn && shell.PerfRouteText(rtx30,on) == shell.T("perfPanelRouteRtx2030"),"unofficial RTX 20/30 DLSS route named: " + shell.PerfRouteText(rtx30,on));
            var fsr = PerfRoute("{\"format\":\"coroq-capabilities\",\"frame_generation\":{\"generators\":{\"fsr\":{\"available\":true,\"multipliers\":{\"2x\":{\"accepted\":true}}}}}}");
            var fsrPick = GraphicsSettings.Defaults(); fsrPick.FrameGeneration = "2x"; fsrPick.FrameGenerator = null;
            need(shell.PerfFgText(fsr,fsrPick).Contains("FSR") && shell.PerfRouteText(fsr,fsrPick) == shell.T("perfPanelRouteFsr"),"FSR route named: " + shell.PerfRouteText(fsr,fsrPick));
            var xess = PerfRoute("{\"format\":\"coroq-capabilities\",\"card\":{\"tier\":\"rtx50\",\"video_memory_mb\":16384},\"frame_generation\":{\"generators\":{\"dlss\":{\"available\":true,\"multipliers\":{\"2x\":{\"accepted\":true}}},\"xess\":{\"available\":true,\"multipliers\":{\"2x\":{\"accepted\":true}}}}}}");
            var pick = GraphicsSettings.Defaults(); pick.FrameGeneration = "2x"; pick.FrameGenerator = "xess";
            need(shell.PerfRouteText(xess,pick) == shell.T("perfPanelRouteXess"),"XeSS route named: " + shell.PerfRouteText(xess,pick));
            var off = GraphicsSettings.Defaults(); off.FrameGeneration = "off";
            need(shell.PerfFgText(xess,off) == shell.T("off") && shell.PerfRouteText(xess,off) == shell.T("perfPanelRouteOff"),"off says off");
            string was = Environment.GetEnvironmentVariable("COROQ_FG_MVEC_NORMALIZE");
            try {
                Environment.SetEnvironmentVariable("COROQ_FG_MVEC_NORMALIZE","1");
                need(shell.PerfRouteText(saw,on) == shell.T("perfPanelRouteNgxLegacy"),"legacy override named: " + shell.PerfRouteText(saw,on));
            } finally { Environment.SetEnvironmentVariable("COROQ_FG_MVEC_NORMALIZE",was); }
            var fit = new VramFit.Result { Budget = 8L * 1024, Total = 16L * 1024, Estimate = 5L * 1024 };
            need(shell.PerfVramLine(fit).Contains("8.0") && shell.PerfVramLine(fit).Contains("5.0") && shell.PerfObservedText(fit) == shell.T("perfPanelNoObserved"),"VRAM budget line and no-observation line: " + shell.PerfVramLine(fit));
            fit.Last = new VramFit.Seen { PeakUsedMb = 5000, MedianBudgetMb = 8192, MaxPressureLevel = 0, OverTargetSamples = 0, TotalSamples = 10, Windows = 2 };
            need(shell.PerfObservedText(fit).Contains("4.9") && shell.PerfObservedText(fit).Contains("8.0"),"observed peak compared with budget: " + shell.PerfObservedText(fit));
            need(shell.PerfVramLine(null) == shell.T("perfPanelNoVram") && shell.PerfObservedText(null) == null,"unavailable card words");
        } finally { shell.Close(); }
        var win = KitWindow(home,"en");
        try {
            var g = win.prefs.library[0];
            win.demoGraphics.FrameGeneration = "off";
            win.OpenTab(g,"performance"); Settle();
            var texts = LogicalTexts(win.stage).ToList();
            need(texts.Contains(win.T("perfPanelTitle")) && texts.Contains(win.T("perfPanelFg")) && texts.Contains(win.T("perfPanelRoute")) && texts.Contains(win.T("perfPanelVram")) && texts.Contains(win.T("perfPanelHint")),
                "Performance tab shows the at-a-glance panel");
            need(texts.Contains(win.T("perfPanelRouteOff")),"FG off named clearly");
            var gs = win.GraphicsFor(g);
            var before = win.PerfSummaryText(win.stage);
            win.demoGraphics.FrameGeneration = "2x"; win.demoGraphics.FrameGenerator = "fsr";
            win.OpenTab(g,"performance"); Settle();
            var after = win.PerfSummaryText(win.stage);
            need(after.Contains(win.T("perfPanelFgOn","×2","FSR")) && !after.Contains(win.T("perfPanelRouteOff")),"panel follows FG on and FSR route: " + after.Replace("\n"," | "));
            foreach (string view in win.PerfViews(g)) {
                win.perfAt = new PerfPlace(view); win.PerfDraw(); Settle();
                string said = win.PerfSummaryText(win.stage);
                need(said.Contains(win.T("perfPanelTitle")),"summary stays on the " + view + " view");
            }
        } finally { win.Close(); }
        Console.WriteLine("perfSummary: at-a-glance panel on every Performance view showing FG on/off with multiplier and generator, active route (direct NGX pixel-scale, legacy override, MFG Unlocker, RTX 20/30 unofficial, FSR, XeSS, or off) and VRAM budget versus observed peak; 9 languages");
    }

    string PerfSummaryText(DependencyObject root) {
        return String.Join("\n",LogicalAll<TextBlock>(root).Select(t => t.Text ?? ""));
    }
}
}
