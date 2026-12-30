// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class OutputSelectionChecks {
    static void Need(bool condition,string detail) {
        if (!condition) throw new InvalidOperationException("outputShapes: " + detail);
    }

    static void Tall() {
        string was = Environment.GetEnvironmentVariable(OutputShapes.TallVariable);
        try {
            Environment.SetEnvironmentVariable(OutputShapes.TallVariable,"0");
            Need(OutputShapes.ScreenOutput(2560,1600) == null && OutputShapes.ShapeOutput("16:10",2560,1600) == null && !OutputShapes.Offered(2560,1600,null),"16:10 as 16:9 with the switch at 0");
            Environment.SetEnvironmentVariable(OutputShapes.TallVariable,null);
            var stage = OutputShapes.ScreenOutput(2560,1600);
            foreach (string screen in new[]{"1280x800","1680x1050","1920x1200","2880x1800","3840x2400"}) {
                var size = OutputShapes.Parse(screen);
                Need(OutputShapes.ScreenOutput(size[0],size[1]).SequenceEqual(stage),screen + ": the stage of 16:10");
            }
            Need(OutputShapes.Taller(stage) && !OutputShapes.Taller(null) && !OutputShapes.Taller(new[]{5160,2160}) && !OutputShapes.Taller(new[]{2560,1440}),"16:10 taller than 16:9");
            Need(OutputShapes.Offered(2560,1600,stage) && !OutputShapes.Offered(2560,1600,null) && !OutputShapes.Offered(3840,2400,stage),"16:10 sizes up to 2160 lines");
            if (!OutputShapes.WideLinesWanted() || !OutputShapes.DefaultLinesWanted() || !OutputShapes.ChosenSize) return;
            string[] cases = {
                "1280x800 - 1280x800", "1920x1200 - 1920x1200", "2560x1600 - 2560x1600", "2880x1800 - 2560x1600", "3840x2400 - 2560x1600",
                "2560x1600 1280x720 1280x800", "2560x1600 1920x1080 1920x1200", "2560x1600 2560x1440 2560x1600", "3840x2400 3840x2160 3456x2160",
            };
            foreach (string row in cases) {
                var values = row.Split(' ');
                int[] monitor = OutputShapes.Parse(values[0]), expected = OutputShapes.Parse(values[2]);
                foreach (string console in new[]{"series-s","series-x"})
                foreach (string shape in new[]{null,"screen"}) {
                    var g = GraphicsSettings.Defaults();
                    if (values[1] != "-") g.Resolution = values[1];
                    OutputShapes.SetShape(g,shape);
                    var plan = OutputShapes.Plan(g,console,monitor[0],monitor[1],true);
                    Need(plan.Size.SequenceEqual(expected) && plan.Scene.SequenceEqual(expected) && plan.Stage.SequenceEqual(stage),row + " " + console + " " + shape + ": " + plan.Size[0] + "x" + plan.Size[1]);
                    OutputShapes.SetWideUi(g,"centered");
                    Need(plan.InterfaceStage(g).SequenceEqual(stage),row + ": one interface on 16:10");
                }
            }
            TallByHand(stage);
            Need(OutputShapes.UiPoolMiB(new[]{2560,1600},false,true,stage) == 104 && OutputShapes.UiPoolMiB(new[]{1920,1200},true,true,stage) == 90,"the interface's memory");
            Need(String.Join(",",OutputShapes.LineChoices(1800,true)) == ",1800,1600,1200,800","16:10 lines");
        } finally { Environment.SetEnvironmentVariable(OutputShapes.TallVariable,was); }
    }

    static void TallByHand(int[] stage) {
        string[] cases = {
            "2560x1600 - 2560x1600", "1920x1080 - 1728x1080", "2560x1440 - 2304x1440", "3840x2160 - 2560x1600", "3440x1440 - 2304x1440",
            "2560x1600 2560x1440 2560x1600", "2560x1600 1920x1080 1920x1200", "2560x1600 1920x1200 1920x1200", "2560x1600 3440x1440 2304x1440", "2256x1504 1920x1080 1920x1200",
            "2560x1440 2560x1440 2304x1440", "3840x2160 2560x1440 2304x1440", "3440x1440 3440x1440 2304x1440",
        };
        foreach (string row in cases)
        foreach (string console in new[]{"series-s","series-x"}) {
            int[][] values = row.Split(' ').Select(OutputShapes.Parse).ToArray();
            var g = GraphicsSettings.Defaults();
            OutputShapes.SetSize(g,values[1]);
            OutputShapes.SetShape(g,"16:10");
            var plan = OutputShapes.Plan(g,console,values[0][0],values[0][1],true);
            Need(plan.Size.SequenceEqual(values[2]) && plan.Scene.SequenceEqual(values[2]) && plan.Stage.SequenceEqual(stage),"16:10 by hand, " + row + " " + console + ": " + plan.Size[0] + "x" + plan.Size[1]);
        }
        var window = GraphicsSettings.Defaults();
        window.SetDisplay("mode","windowed");
        OutputShapes.SetSize(window,new[]{2560,1440});
        OutputShapes.SetShape(window,"16:10");
        Need(OutputShapes.Plan(window,"series-x",2560,1600,true).Size.SequenceEqual(new[]{2304,1440}),"16:10 by hand inside a 16:9 window");
        foreach (int width in new[]{2560,3440})
            Need(!OutputShapes.Offered(width,1440,stage,"16:10") && OutputShapes.Offered(width,1440,null,"16:10") && OutputShapes.Offered(width,1440,stage,"screen"),"16:10 by hand: its own sizes only");
    }

    internal static void Run() {
        Tall();
        var g = GraphicsSettings.Defaults();
        OutputShapes.SetShape(g,"32:9");
        OutputShapes.SetSize(g,new[]{5120,1440});
        var old = OutputShapes.Plan(g,"series-s",7680,2160,false);
        var fallback = OutputShapes.WideLinesWanted() && OutputShapes.DefaultLinesWanted() ? new[]{5120,1440} : new[]{7680,2160};
        Need(old.Size.SequenceEqual(fallback) && !old.Selected,"monitor fallback, at most 1440 lines unchosen");
        if (!OutputShapes.WideLinesWanted() || !OutputShapes.SnapWanted()) return;
        var small = OutputShapes.Plan(g,"series-s",7680,2160,true);
        Need(small.Size.SequenceEqual(new[]{5120,1440}) && small.Scene.SequenceEqual(small.Size),
            "5120x1440 on 7680x2160");
        Need(small.Stage.SequenceEqual(new[]{7680,2160}) && OutputShapes.UiPoolMiB(small.Scene,true,true,small.InterfaceStage(g)) == 188,
            "32:9 stage and pool");
        OutputShapes.SetWideUi(g,"centered");
        Need(small.InterfaceStage(g).SequenceEqual(new[]{3840,2160}),"centred interface");

        string[] cases = {
            "3440x1440 3440x1440 2560x1440 3440x1440 3440x968",
            "3440x1440 2560x1080 1920x1080 2560x1080 2560x720",
            "3440x1440 2560x1440 2560x1440 2560x1098 2560x720",
            "2560x1080 2560x1080 1920x1080 2560x1080 2560x720",
            "2560x1080 1920x1080 1920x1080 1920x824 2560x720",
            "5120x1440 5120x1440 2560x1440 3360x1440 5120x1440",
            "5120x1440 3840x1080 1920x1080 2520x1080 3840x1080",
            "7680x2160 7680x2160 3840x2160 5040x2160 7680x2160",
            "7680x2160 5120x1440 2560x1440 3360x1440 5120x1440",
            "3840x2160 3840x2160 3840x2160 3840x1646 3840x1080",
            "3840x2160 2560x1440 2560x1440 2560x1098 2560x720",
        };
        foreach (string row in cases) {
            var values = row.Split(' ').Select(OutputShapes.Parse).ToArray();
            var monitor = values[0];
            var size = values[1];
            foreach (string mode in new[]{"windowed","borderless"})
            foreach (string console in new[]{"series-s","series-x"})
            foreach (string shape in OutputShapes.Shapes.Where(x => x != "16:10"))
            foreach (int? lines in new int?[]{null,720,1080,1440,2160}) {
                g = GraphicsSettings.Defaults();
                g.SetDisplay("mode",mode);
                g.SetDisplay("lines",lines);
                OutputShapes.SetSize(g,size);
                OutputShapes.SetShape(g,shape);
                var plan = OutputShapes.Plan(g,console,monitor[0],monitor[1],true);
                int[] scene = values[shape == "screen" ? 1 : shape == "16:9" ? 2 : shape == "21:9" ? 3 : 4];
                Need(plan.Selected && plan.Size.SequenceEqual(size) && plan.Scene.SequenceEqual(scene),
                    row + " " + console + " " + mode + " " + shape + " " + lines);
            }
        }
        if (!OutputShapes.ChosenSize) return;
        g = GraphicsSettings.Defaults();
        OutputShapes.SetShape(g,"21:9");
        g.SetDisplay("lines",1080);
        Need(OutputShapes.OutputOf(g,"series-x",3440,1440).SequenceEqual(new[]{2584,1080}),"saved lines");
        OutputShapes.ChooseDisplay(g,new[]{2560,1080},false);
        var chosen = OutputShapes.Plan(g,"series-x",3440,1440);
        Need(chosen.Stage.SequenceEqual(new[]{5120,2160}) && chosen.Scene.SequenceEqual(new[]{2560,1080}),"snap to selected size");
        OutputShapes.ChooseDisplay(g,new[]{3440,1440},true);
        Need(g.DisplayNumber("width") == 3440 && g.DisplayNumber("height") == 1440 && !OutputShapes.LinesOf(g).HasValue,"native pair");
        OutputShapes.SetShape(g,"32:9");
        Need(OutputShapes.OutputOf(g,"series-x",3440,1440).SequenceEqual(new[]{3440,1440}),"shape preserves size");
        OutputShapes.ChooseResolution(g,null,new[]{7680,2160},1440);
        string home = Files.Unique(Path.GetTempPath());
        Directory.CreateDirectory(home);
        try {
            g.Save(home,"launcher");
            var read = GraphicsSettings.Load(home);
            Need(OutputShapes.OutputOf(read,"series-x",7680,2160).SequenceEqual(new[]{5120,1440})
                && OutputShapes.LinesOf(read) == 1440 && read.DisplayNumber("width") == 5120,"saved wide selection");
        } finally { Files.RemoveTree(home); }
        OutputShapes.ChooseResolution(g,"2560x1440",null,null);
        OutputShapes.SetShape(g,"21:9");
        Need(OutputShapes.OutputOf(g,"series-s",3440,1440).SequenceEqual(new[]{2560,1440}),"listed size survives shape change");
        Console.WriteLine("outputShapes: 880 display selections");
    }
}
}
