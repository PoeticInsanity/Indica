// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Shapes;

namespace Coroq {
internal sealed partial class Shell {
    internal static void VramFitUiChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,why) => { if (!ok) throw new InvalidOperationException("vramFitUi: " + why); };
        string savedRr = Environment.GetEnvironmentVariable("COROQ_DLSS_RR_UI");
        try {
            Environment.SetEnvironmentVariable("COROQ_DLSS_RR_UI",null);
            foreach (string code in new[]{"en","fr"}) {
                var shell = SettingsWindow(home,code);
                shell.hardware.gpus[0].name = "NVIDIA GeForce RTX 3080"; shell.hardware.gpus[0].vram = 10L << 30;
                var g = GraphicsSettings.Defaults();
                g.Upscaler = "dlss"; g.DlssMode = "quality"; g.FrameGeneration = "4x"; g.FrameWarp = true; g.Resolution = "3840x2160"; g.ConsoleRequest = "series-x";
                g.DlssPreset = "m"; g.RayReconstruction = true;
                OutputShapes.SetShape(g,"16:9");
                shell.demoGraphics = g;
                var fit = shell.FitOf(g);
                string over = shell.T("vramFit_over"), memory = shell.M("menu.part.memory");
                Func<string,string,bool> heavy = (id,part) => {
                    var said = shell.RowSaid(id);
                    int at = said.IndexOf(memory), cost = fit.Parts.IndexOf(part);
                    return at >= 0 && cost >= 0 && said[at + 1] == shell.T("gigabytes",shell.FitGb(fit.Costs[cost] / 1024.0)) && said.Contains(over)
                        && LogicalAll<Path>(shell.pane.Rows[id].View.Host).Any(mark => mark.Stroke == shell.P("Amber"));
                };
                need(shell.RowNow("dlss_rr") != null,code + ": the ray reconstruction row");
                need(heavy("dlss_rr","ray_reconstruction"),code + ": ray reconstruction, its cost, amber while over");
                need(shell.RowNow("dlss_rr").Flag == null && !shell.RowSaid("dlss_rr").Contains(shell.T("fgExperimental")),code + ": ray reconstruction (turned on) not said experimental");
                need(shell.RowNow("dlss_preset").Value == "M" && !shell.RowNow("dlss_preset").Asks,code + ": model M, not blamed (not adding to the memory)");
                need(heavy("frame_generation","frame_generation"),code + ": frame generation, its cost");
                need(heavy("console_request","console"),code + ": Series X, its cost");
                need(heavy("resolution","resolution"),code + ": the 4K output, its cost");

                bool rrBefore = g.RayReconstruction;
                object rrField = g.Field("dlss_rr"), warpField = g.Field("frame_warp"), presetField = g.Field("dlss_preset");
                shell.detailsTab = "overview";
                shell.RenderPage(false);
                Func<string,Border> strip = start => Logical(shell.stage).OfType<Border>().FirstOrDefault(b => NameOf(b).StartsWith(start,StringComparison.Ordinal));
                string overStart = shell.T("vramFitOver","§","§").Split('§')[0];
                var shown = strip(overStart);
                need(shown != null,code + ": the strip over the budget");
                var reduce = Logical(shown).OfType<Button>().FirstOrDefault(b => NameOf(b) == shell.T("vramFitReduce"));
                need(reduce != null,code + ": Reduce to fit offered");
                reduce.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                g = shell.demoGraphics;
                need(!g.RayReconstruction && !g.FrameWarp && g.FrameGeneration == "off" && g.DlssPreset == "default",code + ": trimmed (rr " + g.RayReconstruction + ", warp "
                    + g.FrameWarp + ", fg " + g.FrameGeneration + ", model " + g.DlssPreset + ")");
                var undone = strip(shell.T("vramFitReduced"));
                need(undone != null && strip(overStart) == null,code + ": the strip says it was reduced");
                var undo = Logical(undone).OfType<Button>().FirstOrDefault(b => NameOf(b) == shell.T("vramFitUndo"));
                need(undo != null,code + ": Undo offered");
                undo.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                g = shell.demoGraphics;
                need(g.RayReconstruction == rrBefore && Equals(g.Field("dlss_rr"),rrField) && Equals(g.Field("frame_warp"),warpField) && Equals(g.Field("dlss_preset"),presetField)
                    && g.FrameGeneration == "4x",code + ": undone exactly");
                need(strip(shell.T("vramFitReduced")) == null && strip(overStart) != null,code + ": over again, the strip back to its offer");
                var close = Logical(strip(overStart)).OfType<Button>().FirstOrDefault(b => NameOf(b) == shell.T("close"));
                close.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                need(strip(overStart) == null,code + ": closed until something changes");
                shell.hardware.gpus[0].vram = 16L << 30;
                shell.RenderPage(false);
                need(strip(overStart) == null && strip(shell.T("vramFitReduced")) == null,code + ": nothing on 16 GB");
            }
        } finally { Environment.SetEnvironmentVariable("COROQ_DLSS_RR_UI",savedRr); }
        Console.WriteLine("vramFitUi: the cost in the help of the rows (amber when they add to an estimate over the card), the game page's strip, Reduce to fit and an exact Undo");
    }
}
}
