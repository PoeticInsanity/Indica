// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal string PerfFgText(FrameGen offered,GraphicsSettings g) {
        if (g.FrameGeneration == "off") return T("off");
        string gen = offered == null ? g.FrameGenerator ?? "dlss" : offered.Generator(g.FrameGeneration,g.FrameGenerator);
        string name = gen == "dlss" ? "DLSS" : gen == "fsr" ? "FSR" : gen == "xess" ? "XeSS" : gen;
        string mult = g.FrameGeneration == "dynamic" ? M("fg.dynamic") : "×" + FrameGen.Multiplier(g.FrameGeneration).ToString(System.Globalization.CultureInfo.InvariantCulture);
        return T("perfPanelFgOn",mult,name);
    }

    internal string PerfRouteText(FrameGen offered,GraphicsSettings g) {
        if (g.FrameGeneration == "off") return T("perfPanelRouteOff");
        string gen = offered == null ? g.FrameGenerator ?? "dlss" : offered.Generator(g.FrameGeneration,g.FrameGenerator);
        if (gen == "fsr") return T("perfPanelRouteFsr");
        if (gen == "xess") return T("perfPanelRouteXess");
        if (offered != null && offered.RouteOn) return T("perfPanelRouteRtx2030");
        bool multi = g.FrameGeneration == "dynamic" || FrameGen.Multiplier(g.FrameGeneration) > 2;
        if (offered != null && multi && (offered.Mfg == "on" || offered.Mfg == "not_loaded" && offered.MfgReport != null && offered.MfgReport.Loaded))
            return T("perfPanelRouteMfg");
        if (offered != null && multi && offered.MfgReport != null && offered.MfgReport.Loaded && offered.Mfg != "off") return T("perfPanelRouteMfg");
        if (Environment.GetEnvironmentVariable("COROQ_FG_MVEC_NORMALIZE") == "1") return T("perfPanelRouteNgxLegacy");
        return T("perfPanelRouteNgx");
    }

    internal string PerfVramLine(VramFit.Result fit) {
        if (fit == null || fit.Budget <= 0) return T("perfPanelNoVram");
        return T("perfPanelVramLine",FitGb(fit.Budget / 1024.0),FitGb(fit.Total / 1024.0),FitGb(fit.Estimate / 1024.0));
    }

    internal string PerfObservedText(VramFit.Result fit) {
        if (fit == null || fit.Budget <= 0) return null;
        if (fit.Last == null) return T("perfPanelNoObserved");
        return T(fit.Last.Calm ? "vramFitLast_calm" : "vramFitLast_pressure",FitGb(fit.Last.PeakUsedMb / 1024.0),FitGb(fit.Budget / 1024.0));
    }

    void PerfSummaryPanel(Panel parent,GameEntry game) {
        try {
            var g = GraphicsFor(game);
            FrameGen offered = null;
            try { offered = Offered(Engine.HasFsr(Engine.Folder),g); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
            var card = FitCard(g,game);
            VramFit.Result fit = null;
            if (card != null) {
                var choice = VramFit.Choice.Of(g,SettingsGpu);
                fit = VramFit.Measure(card,choice);
            }
            var panel = Pane(parent,T("perfPanelTitle"));
            panel.Margin = new Thickness(0,0,0,20);
            string observed = PerfObservedText(fit);
            Pairs(panel,190,T("perfPanelFg"),PerfFgText(offered,g),T("perfPanelRoute"),PerfRouteText(offered,g),
                T("perfPanelVram"),PerfVramLine(fit),T("perfPanelObserved"),observed);
            var hint = Words(T("perfPanelHint"),12.5,17,P("Faint"),400,true);
            hint.Margin = new Thickness(0,2,0,0);
            panel.Children.Add(hint);
            System.Windows.Automation.AutomationProperties.SetName(panel,T("perfPanelTitle"));
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
    }
}
}
