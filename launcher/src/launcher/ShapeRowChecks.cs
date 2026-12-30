// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

namespace Coroq {
internal sealed partial class Shell {
    internal static void ShapeRowChecks(string home) {
        UiContext();
        Motion.Still = true;
        const string untested = "series-s 32:9", lines = "COROQ_WIDE_LINES", stored = "1280x720";
        string savedLines = Environment.GetEnvironmentVariable(lines);
        var problems = new List<string>();
        Action<bool,string> need = (ok,why) => { if (!ok) problems.Add(why); };
        var shell = SettingsWindow(home,"en");
        bool verified = OutputShapes.Verified.Remove(untested);
        try {
            Environment.SetEnvironmentVariable(lines,"0");
            var g = GraphicsSettings.Defaults();
            g.ConsoleRequest = "series-s";
            g.Resolution = stored;
            shell.demoGraphics = g;

            Func<string,string> shape = key => shell.M("menu.shape." + key);
            Func<int,int,string> text = (w,h) => SizeText(new[]{w,h});
            Func<SettingRow> size = () => shell.RowNow("resolution");
            Action<string> layout = where => {
                var ids = shell.RowsShown("display");
                int at = ids.IndexOf("display.shape"), fill = ids.IndexOf("display.aspect");
                need(at >= 0 && at == ids.IndexOf("resolution") + 1,where + ": the aspect ratio after the resolution (" + String.Join(" | ",ids) + ")");
                need(fill == at + 1,where + ": the picture's fit right under it (" + String.Join(" | ",ids) + ")");
                var choices = shell.RowNow("display.shape").Labels;
                need(choices.Contains(shape("21_9")) && !choices.Contains(shape("32_9")),where + ": 21:9 available, untested 32:9 left out (" + String.Join(" | ",choices) + ")");
                var said = shell.RowNow("display.shape").Facts;
                need(said.Count == 2 && size().Value.Contains(said[1][1]) && said[0].SequenceEqual(size().Facts[0]) && said.All(f => shell.RowSaid("display.shape").Contains(f[1])),
                    where + ": the sizes this shape gives, as Resolution has them (" + String.Join(" | ",said.Select(f => f[0] + " " + f[1])) + ", " + size().Value + ")");
            };

            need(shell.GameMonitor(g).Width == 3440 && shell.GameMonitor(g).Height == 1440,"wide sample monitor");
            Action<string,bool> rests = (at,back) => { var row = shell.RowNow("display.shape"); need(row.Value == shape(at) && row.Resets == back,"the shape is " + at + (back ? ", with a way back" : ", the default") + " (" + row.Value + ", " + row.Resets + ")"); };
            rests("screen",false);
            shell.RowPick("display.shape",shape("16_9"));
            layout("3440x1440");
            rests("16_9",true);
            shell.RowNow("display.shape").Clear();
            layout("screen");
            rests("screen",false);
            g.SetDisplay("mode","windowed");
            rests("16_9",false);
            g.SetDisplay("mode",null);
            shell.RowPick("display.shape",shape("screen"));
            need(!size().Free && size().Value == text(5160,2160),"screen output (" + size().Value + ")");
            shell.RowPick("display.shape",shape("21_9"));
            shell.RowChoose("display.monitor",1);
            need(shell.GameMonitor(g).Aspect == "16:9" && OutputShapes.ShapeOf(g) == "21:9","21:9 retained on the second monitor");
            layout("16:9 with 21:9");
            need(!size().Free && size().Value == text(5040,2160) && g.Resolution == stored,"21:9 output preserves the stored resolution (" + size().Value + ", " + g.Resolution + ")");
            Environment.SetEnvironmentVariable(lines,"1");
            layout("21:9 with line choices");
            need(size().Free && size().Labels.Length > 1,"wide output offers line choices");
            shell.RowPick("resolution",text(5040,2160));
            need(OutputShapes.LinesOf(g).HasValue && g.Resolution == stored,"line choice keeps the 16:9 resolution");
            need(shell.RowNow("display.wide_ui") != null && shell.RowNow("display.hdr") != null,"wide interface and HDR rows");
            shell.RowPick("display.shape",shape("16_9"));
            layout("16:9 restored");
            if (OutputShapes.ChosenSize) {
                need(g.DisplayNumber("width") == 5040 && g.DisplayNumber("height") == 2160 && size().Value == text(5040,2160),"selected output retained (" + size().Value + ")");
                shell.RowSaid("resolution");
                var back = LogicalAll<Button>(shell.pane.Help).FirstOrDefault(b => NameOf(b) == shell.T("settingsBack"));
                need(back != null,"output size reset available");
                if (back != null) back.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                need(g.DisplayValue("width") == null && g.DisplayValue("height") == null && !OutputShapes.LinesOf(g).HasValue && g.Resolution == null
                    && !size().Resets && size().Value == text(1920,1080),"the reset clears the selected output (" + size().Value + ")");
                g.Resolution = stored;
            }
            need(g.Resolution == stored && size().Value == text(1280,720),"stored 16:9 resolution shown again (" + size().Value + ")");
            g.SetDisplay("shape",null);
            layout("16:9 without a shape");
            shell.RowPick("display.shape",shape("21_9"));
            layout("21:9 again");
            shell.RowChoose("display.monitor",0);
            shell.RowPick("display.shape",shape("16_9"));
            layout("back on the wide monitor");
            shell.RowPick("display.shape",shape("16_10"));
            layout("16:10 on the wide monitor");
            need(size().Value == text(1280,800) && size().Labels.Contains(text(2304,1440)) && !size().Labels.Contains(text(2560,1440)),"16:10 sizes only (" + String.Join(" | ",size().Labels) + ", " + size().Value + ")");
            need(g.Resolution == stored && shell.RowNow("display.wide_ui") == null,"16:10 keeps the stored resolution, without the wide interface's row");
            shell.RowPick("display.shape",shape("16_9"));
            layout("16:9 after 16:10");
            string why = GameMenu.Format(shell.M("resolution.untested"),shell.ConsoleName("series-s"));
            need(shell.RowSaid("display.shape").Any(t => t.Contains(why)),"untested 32:9 names the console in the shape's help (" + String.Join(" | ",shell.RowSaid("display.shape")) + ")");
            g.SetDisplay("shape",null); g.SetDisplay("aspect",null);
            shell.RowChoose("display.monitor",1);
            shell.RowChoose("display.monitor",0);
            need(shell.GameMonitor(g).Wide && g.DisplayValue("shape") == null,"another monitor chosen: no shape written");
            rests("screen",false);
        } finally {
            if (verified) OutputShapes.Verified.Add(untested);
            Environment.SetEnvironmentVariable(lines,savedLines);
            shell.Close();
        }
        if (problems.Count > 0) throw new InvalidOperationException("shapeRow: " + problems.Count + " problem(s): " + String.Join(" | ",problems));
        Console.WriteLine("shapeRow: monitor and shape changes, fill, output size and its reset, untested choice");
    }
}
}
