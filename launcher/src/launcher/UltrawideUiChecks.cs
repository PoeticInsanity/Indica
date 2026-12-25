// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Linq;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal static void UltrawideUiChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("ultrawideUi: " + what); };
        Rect screen, safe; Rect[] hud, bars;
        UltrawidePreview.Geometry(600,160,false,"edges",true,out screen,out safe,out hud,out bars);
        need(Math.Abs(screen.Width / screen.Height - 32.0 / 9.0) < 0.005,"preview screen is 32:9 (" + screen.Width + " x " + screen.Height + ")");
        need(Math.Abs(safe.Width / safe.Height - 16.0 / 9.0) < 0.005 && safe.Left >= screen.Left && safe.Right <= screen.Right && Math.Abs(safe.Left - screen.Left - (screen.Right - safe.Right)) < 0.1,
            "16:9 safe area is centered inside the 32:9 frame");
        need(bars.Length == 2 && bars[0].Top == screen.Top && bars[1].Bottom == screen.Bottom,"cutscene bars are drawn top and bottom when on");
        Rect centerScreen, centerSafe; Rect[] centeredHud, offBars;
        UltrawidePreview.Geometry(600,160,false,"centered",false,out centerScreen,out centerSafe,out centeredHud,out offBars);
        need(offBars.Length == 0,"no cutscene bars when off");
        need(hud[0].Left < safe.Left && hud[1].Right > safe.Right,"screen-edge HUD sits outside the 16:9 area");
        need(centeredHud.All(r => r.Left >= centerSafe.Left - 0.1 && r.Right <= centerSafe.Right + 0.1),"centered HUD sits inside the 16:9 area");
        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            foreach (string key in new[]{"ultraQuickTitle","ultraQuickHint","ultraQuickSafe","ultraQuickPreview"})
                need(l.Strings.ContainsKey(key) && !String.IsNullOrWhiteSpace(l.Strings[key]),code + ": " + key);
            string styled = l.T("ultraQuickPreview","32:9","edges","on","90°");
            need(styled.Contains("32:9") && styled.Contains("edges") && styled.Contains("90°"),code + ": preview words");
        }
        var shell = KitWindow(home,"en");
        try {
            shell.current = shell.prefs.library[0];
            shell.detailsTab = "settings"; shell.settingPage = "display"; shell.settingFolds.Clear();
            shell.Go("details",shell.current); Settle();
            var preview = LogicalAll<UltrawidePreview>(shell.stage).FirstOrDefault();
            need(preview != null && preview.Shape == "screen","the Display page carries the launcher-drawn preview (page " + shell.page + ", tab " + shell.detailsTab + ", setting " + shell.settingPage + ", failure " + shell.lastPageFailure + ", wide " + (shell.pane == null || shell.pane.Wide == null ? "none" : shell.pane.Wide.GetType().Name) + ")");
            var texts = LogicalTexts(shell.stage).ToList();
            need(texts.Contains(shell.T("ultraQuickTitle")) && texts.Contains(shell.T("ultraQuickHint")),"quick controls title and hint");
            var wideTexts = LogicalTexts(shell.pane.Wide).ToList();
            need(!wideTexts.Contains(shell.M("menu.shape.21_9")),"no 21:9 option in the quick controls");
            need(LogicalAll<RadioButton>(shell.pane.Wide).Any(r => (r.Content as string) == shell.M("menu.shape.32_9")),"32:9 quick option");
            need(!LogicalAll<RadioButton>(shell.pane.Wide).Any(r => (r.Content as string) == shell.M("menu.shape.21_9")),"no 21:9 radio option in the quick controls");
            shell.UltrawideSetShape(shell.current,"32:9"); Settle();
            var g = shell.GraphicsFor(shell.current);
            need(OutputShapes.ShapeOf(g) == "32:9" && shell.GraphicsFor(shell.current).DisplayValue("shape") as string == "32:9","32:9 writes the existing display.shape key");
            preview = LogicalAll<UltrawidePreview>(shell.stage).FirstOrDefault();
            need(preview != null && preview.Shape == "32:9","preview follows the shape");
            shell.UltrawideSetWideUi(shell.current,"centered"); Settle();
            preview = LogicalAll<UltrawidePreview>(shell.stage).FirstOrDefault();
            need(OutputShapes.WideUiOf(shell.GraphicsFor(shell.current)) == "centered" && preview.WideUi == "centered","HUD placement writes display.wide_ui and updates the preview");
            shell.UltrawideSetStretch(shell.current,true); Settle();
            preview = LogicalAll<UltrawidePreview>(shell.stage).FirstOrDefault();
            need(OutputShapes.Stretched(shell.GraphicsFor(shell.current)) && preview.Stretched,"image fit writes display.aspect and updates the preview");
            shell.UltrawideSetCutsceneBars(shell.current,false); Settle();
            preview = LogicalAll<UltrawidePreview>(shell.stage).FirstOrDefault();
            need(shell.GraphicsFor(shell.current).SwitchWord("cutscene_bars") == "off" && !preview.CutsceneOn,"cutscene switch writes cutscene_bars and updates the preview");
            shell.UltrawideSetFov(shell.current,"on_foot",100); Settle();
            preview = LogicalAll<UltrawidePreview>(shell.stage).FirstOrDefault();
            need(shell.GraphicsFor(shell.current).FovOnFoot == 100 && preview.FovOnFoot == 100,"FOV writes the existing fov_on_foot key");
            need(shell.pane.Wide != null && shell.pane.List.Children[0] == shell.pane.Wide,"quick controls sit at the head of the Display page");
            shell.settingPage = "graphics"; shell.RenderPage(false); Settle();
            need(shell.pane.Wide == null && LogicalAll<UltrawidePreview>(shell.stage).Count() == 0,"quick controls belong to Display only");
            shell.settingPage = "display"; shell.RenderPage(false); Settle();
            var search = shell.SearchFor("ultrawide");
            need(search != null,"search still works on Display");
        } finally { shell.Close(); }
        Console.WriteLine("ultrawideUi: 32:9-only quick controls on Display reuse display.shape/aspect/wide_ui, cutscene_bars and existing FOV keys; launcher-drawn safe-area preview with edge/centered HUD and cutscene bars; 9 languages");
    }
}
}
