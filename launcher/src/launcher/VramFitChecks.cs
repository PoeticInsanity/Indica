// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Media;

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
                var prefs = new Preferences { onboarded = true, language = code };
                var shell = new Shell(home,prefs,true);
                shell.hardware = Hardware.Sample();
                shell.hardware.gpus[0].name = "NVIDIA GeForce RTX 3070"; shell.hardware.gpus[0].vram = 8L << 30;
                var g = GraphicsSettings.Defaults();
                g.Upscaler = "dlss"; g.DlssMode = "quality"; g.FrameGeneration = "4x"; g.FrameWarp = true; g.Resolution = "3840x2160"; g.ConsoleRequest = "series-x";
                g.DlssPreset = "m"; g.RayReconstruction = true;
                shell.demoGraphics = g;
                shell.current = prefs.library[0];
                string heavy = shell.T("vramHeavy"), experimental = shell.T("fgExperimental");
                Func<TextBlock,Brush,bool> dotted = (t,tone) => {
                    var line = t.Parent as StackPanel;
                    var dot = line == null ? null : line.Children.OfType<Border>().FirstOrDefault();
                    return tone == null ? dot == null : dot != null && dot.Background == tone;
                };
                Func<string,OptRow> row = name => Logical(shell.stage).OfType<OptRow>().FirstOrDefault(r => NameOf(r) == name);
                Func<OptRow,string,TextBlock> badge = (r,text) => r == null ? null : Logical(r.Head).OfType<TextBlock>().FirstOrDefault(t => t.Text == text);
                shell.page = "details"; shell.detailsTab = "settings"; shell.gamePage = 1;
                shell.RenderPage(false);
                var rr = row(shell.M("menu.dlss_rr"));
                need(rr != null,code + ": the ray reconstruction row");
                var rrBadge = badge(rr,heavy);
                need(rrBadge != null && dotted(rrBadge,shell.P("Amber")),code + ": ray reconstruction heavy, amber while over");
                need(badge(rr,experimental) == null,code + ": ray reconstruction (turned on) not said experimental");
                var preset = row(shell.M("panel.dlss_preset"));
                var presetBadge = badge(preset,experimental);
                need(presetBadge != null && dotted(presetBadge,null),code + ": model M experimental, muted (not adding to the memory)");
                var fg = row(GameMenu.Label(Setting("frame_generation"),code,false));
                need(badge(fg,heavy) != null,code + ": frame generation heavy");
                shell.gamePage = 0;
                shell.RenderPage(false);
                need(badge(row(shell.M("panel.console")),heavy) != null,code + ": Series X heavy");
                need(Logical(shell.stage).OfType<OptRow>().Count(r => badge(r,heavy) != null) >= 2,code + ": the 4K output heavy too");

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
        Console.WriteLine("vramFitUi: badges on the rows (amber when they add to an estimate over the card), the game page's strip, Reduce to fit and an exact Undo");
    }
}
}
