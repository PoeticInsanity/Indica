// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    void ScreenRows(Dictionary<string,Func<RowsNow,SettingRow>> all) {
        all["display.mode"] = n => {
            var g = n.G; int now = Array.IndexOf(GraphicsSettings.DisplayModeChoices,GraphicsSettings.DisplayModeShown(g.DisplayValue("mode") as string));
            var order = new[]{Array.IndexOf(GraphicsSettings.DisplayModeChoices,"windowed"),Array.IndexOf(GraphicsSettings.DisplayModeChoices,"borderless")};
            return Line(n,"display.mode",M("panel.display"),M("panel.help.display"),EffectOf("display.mode"))
                .Segments(new[]{M("panel.windowed"),M("panel.fullscreen")},Array.IndexOf(order,now),i => { g.SetDisplay("mode",GraphicsSettings.DisplayModeChoices[order[i]]); SaveGraphics(g); },1);
        };
        all["resolution"] = ResolutionLine;
        all["display.shape"] = ShapeLine;
        all["display.wide_ui"] = n => {
            if (!OutputShapes.WideUiApplies(n.Shape,n.Width,n.Height)) return null;
            return KeyedLine(n,"display.wide_ui","menu.wide_ui").Segments(OutputShapes.WideUis.Select(x => M("menu.wide_ui." + x)).ToArray(),
                Math.Max(0,Array.IndexOf(OutputShapes.WideUis,OutputShapes.WideUiOf(n.G))),i => { OutputShapes.SetWideUi(n.G,OutputShapes.WideUis[i]); SaveGraphics(n.G); },0);
        };
        all["display.aspect"] = AspectLine;
        all["display.tearing"] = n => {
            if (!GraphicsSettings.TearingOffered) return null;
            string forced = Environment.GetEnvironmentVariable("COROQ_PRESENT_TEARING"); bool held = forced == "0" || forced == "1";
            return Line(n,"display.tearing",T("displayTearing"),T("displayTearingHint"),EffectOf("display.tearing")).Locked(held ? ForcedBy("COROQ_PRESENT_TEARING") : null)
                .Turn(M("off"),M("on"),held ? forced == "1" : n.G.TearingAllowed,on => { n.G.AllowTearing(on); SaveGraphics(n.G); },true);
        };
        all["display.monitor"] = MonitorLine;
        all["display.hdr"] = n => KeyedLine(n,"display.hdr","menu.hdr").Segments(GraphicsSettings.HdrModes.Select(x => M("menu.hdr." + x)).ToArray(),
            Array.IndexOf(GraphicsSettings.HdrModes,n.G.DisplayHdr),i => { n.G.SetHdr(GraphicsSettings.HdrModes[i]); SaveGraphics(n.G); },Array.IndexOf(GraphicsSettings.HdrModes,"off")).First(M("menu.hdr.off"),M("menu.hdr.on"));
        all["display.hdr_peak"] = n => !n.Hdr ? null : KeyedLine(n,"display.hdr_peak","menu.hdr_peak").Turns(GraphicsSettings.HdrPeaks.Select(x => x == 0 ? M("menu.hdr_peak.screen") : Nits(x.ToString(locale.Culture))).ToArray(),
            Array.IndexOf(GraphicsSettings.HdrPeaks,n.G.DisplayHdrPeak),i => { n.G.SetHdrPeak(GraphicsSettings.HdrPeaks[i]); SaveGraphics(n.G); },Array.IndexOf(GraphicsSettings.HdrPeaks,0));
        all["display.hdr_paper_white"] = n => !n.Hdr ? null : KeyedLine(n,"display.hdr_paper_white","menu.hdr_paper_white").Steps(GraphicsSettings.HdrPaperWhites.Select(x => Nits(x.ToString(locale.Culture))).ToArray(),
            Array.IndexOf(GraphicsSettings.HdrPaperWhites,n.G.DisplayHdrPaperWhite),i => { n.G.SetHdrPaperWhite(GraphicsSettings.HdrPaperWhites[i]); SaveGraphics(n.G); },Array.IndexOf(GraphicsSettings.HdrPaperWhites,200));
        all["display.hdr_black"] = n => !n.Hdr ? null : KeyedLine(n,"display.hdr_black","menu.hdr_black").Turns(GraphicsSettings.HdrBlacks.Select(x => x == 0 ? M("menu.hdr_peak.screen") : Nits((x / 10000.0).ToString("0.####",locale.Culture))).ToArray(),
            Array.IndexOf(GraphicsSettings.HdrBlacks,n.G.DisplayHdrBlack),i => { n.G.SetHdrBlack(GraphicsSettings.HdrBlacks[i]); SaveGraphics(n.G); },Array.IndexOf(GraphicsSettings.HdrBlacks,0));
        foreach (string key in HdrTitleKeys) { var s = Setting(key); all[key] = n => n.Hdr ? CatalogueLine(n,s) : null; }
    }
    string Nits(string value) { return GameMenu.Format(M("menu.hdr_peak.nits"),value); }

    SettingRow ResolutionLine(RowsNow n) {
        var g = n.G; var s = Setting("resolution"); string console = n.Console; int mw = n.Width, mh = n.Height;
        var plan = n.Plan; var stage = plan.Stage;
        bool shaped = stage != null, wideLines = shaped && OutputShapes.WideLinesWanted();
        var row = Line(n,"resolution",GameMenu.Label(s,locale.Code,false),CatalogueHelp(s),SettingRow.Next).Locked(MenuLock(s));
        if (shaped && !wideLines) row.Locked(GameMenu.Format(M("resolution.screen"),M("menu.shape." + n.Shape.Replace(":","_"))));
        var own = stage ?? OutputShapes.ScreenFit(console,mw,mh);
        var names = new List<string>(); var picks = new List<Action>(); var sizes = new List<int[]>(); var off = new List<string>();
        Action<int[],string,string,Action> add = (size,name,refused,pick) => { sizes.Add(size); names.Add(name); off.Add(refused); picks.Add(pick); };
        if (wideLines) {
            foreach (int? lines in OutputShapes.LineChoices(mh).Where(l => l.HasValue).Concat(OutputShapes.ChosenSize || OutputShapes.DefaultLinesWanted() ? new int?[]{2160} : new int?[0]).Distinct()) {
                int? chosen = lines; var size = OutputShapes.WideAt(stage,lines.Value);
                add(size,SizeText(size),null,() => OutputShapes.ChooseResolution(g,null,stage,chosen));
            }
        } else foreach (string size in GraphicsSettings.Resolutions.Where(r => r != null)) {
            string chosen = size, untested = OutputShapes.Untested(console,size);
            add(OutputShapes.Parse(size),SizeText(OutputShapes.Parse(size)),untested == null ? null : GameMenu.Format(M("resolution.untested"),ConsoleName(untested)),
                () => OutputShapes.ChooseResolution(g,chosen,stage,null));
        }
        if (OutputShapes.ChosenSize && n.Screen != null)
            foreach (var one in new[]{new[]{mw,mh}}.Concat(n.Screen.Sizes.Select(z => new[]{z.Key,z.Value}))) {
                var size = one; bool native = size[0] == mw && size[1] == mh;
                if (OutputShapes.Supported(size[0],size[1]) && !sizes.Any(z => z.SequenceEqual(size))) add(size,SizeText(size),null,() => OutputShapes.ChooseDisplay(g,size,native));
            }
        int[] now = plan.Selected || shaped && !wideLines ? plan.Size : wideLines ? OutputShapes.WideAt(stage,OutputShapes.LinesOf(g) ?? OutputShapes.UnchosenLines(mh) ?? stage[1]) : OutputShapes.Parse(g.Resolution) ?? own;
        if (!sizes.Any(z => z.SequenceEqual(now))) add(now,SizeText(now),null,null);
        var order = Enumerable.Range(0,sizes.Count).OrderBy(i => (long)sizes[i][0] * sizes[i][1]).ToArray();
        row.Drops(order.Select(i => sizes[i][0] == mw && sizes[i][1] == mh ? T("nativeSize",names[i]) : names[i]).ToArray(),
            Array.FindIndex(order,i => sizes[i].SequenceEqual(now)),i => { var pick = picks[order[i]]; if (pick == null) return; pick(); SaveGraphics(g); }).Without(order.Select(i => off[i]).ToArray());
        row.Set = plan.Selected || g.Resolution != null || wideLines && OutputShapes.LinesOf(g).HasValue;
        row.Clear = delegate { OutputShapes.ChooseResolution(g,null,stage,null); SaveGraphics(g); };
        row.Fact(M("panel.large_figure.rendered"),SizeText(OutputShapes.RenderOf(plan.Scene,g,console)),true).Fact(M("panel.large_figure.displayed"),SizeText(now));
        if (n.Screen != null) row.Note(T("displayDetails",n.Screen.Refresh,n.Screen.Dpi * 100 / 96,n.Screen.Aspect));
        if (OutputShapes.ScreenHelp(console,n.Shape,mw,mh,plan)) row.Note(T("screenShapeHelp",mw + " × " + mh));
        return Costs(n,row,"resolution");
    }
    SettingRow ShapeLine(RowsNow n) {
        var g = n.G; string shape = n.Shape;
        bool screenShaped = OutputShapes.ScreenOutput(n.Width,n.Height) != null || n.Plan.Selected && OutputShapes.ScreenOutput(n.Plan.Size[0],n.Plan.Size[1]) != null;
        var known = OutputShapes.Shapes.Where(x => x == shape || x != "screen" || screenShaped).ToArray();
        var shapes = known.Where(x => x == shape || OutputShapes.Untested(n.Console,x) == null).ToArray();
        if (shapes.Length < 2) return null;
        Func<string,string> name = x => M("menu.shape." + x.Replace(":","_"));
        var row = KeyedLine(n,"display.shape","menu.shape").Segments(shapes.Select(name).ToArray(),Array.IndexOf(shapes,shape),
            i => { OutputShapes.SetShape(g,shapes[i]); SaveGraphics(g); },Array.IndexOf(shapes,"16:9"));
        foreach (string x in known.Except(shapes)) row.Note(T("pair",name(x),GameMenu.Format(M("resolution.untested"),ConsoleName(OutputShapes.Untested(n.Console,x)))));
        return row;
    }
    SettingRow AspectLine(RowsNow n) {
        if (OutputShapes.FillsScreen(n.Shape,n.Width,n.Height)) return null;
        var row = Line(n,"display.aspect",M("panel.aspect"),M("panel.help.aspect"),EffectOf("display.aspect"))
            .Segments(new[]{M("panel.aspects.1"),M("panel.aspects.2")},OutputShapes.Stretched(n.G) ? 1 : 0,i => { OutputShapes.SetFit(n.G,i == 1); SaveGraphics(n.G); },0);
        return n.Shape == "16:9" && n.Screen != null && n.Screen.Wide ? row.Note(T("aspectUseShape",M("menu.shape.screen"),M("menu.shape"))) : row;
    }
    SettingRow MonitorLine(RowsNow n) {
        var g = n.G; var monitors = Monitors();
        if (monitors.Count < 2 || n.Screen == null) return null;
        var row = Line(n,"display.monitor",T("displayMonitor"),null,EffectOf("display.monitor"));
        row.Drops(monitors.Select((m,i) => (i + 1).ToString(locale.Culture) + ". " + m.Name + (m.Primary ? " (" + T("primaryMonitor") + ")" : "")).ToArray(),monitors.IndexOf(n.Screen),i => {
            g.SetDisplay("monitor",monitors[i].Primary ? null : monitors[i].Device);
            g.SetDisplay("width",null); g.SetDisplay("height",null); g.SetDisplay("refresh",null);
            if (monitors[i].Wide && g.DisplayValue("aspect") == null) OutputShapes.SetFit(g,false);
            SaveGraphics(g);
        },monitors.FindIndex(m => m.Primary));
        foreach (var m in monitors) row.Fact(m.Name,m.Width + " × " + m.Height,m == n.Screen);
        return row;
    }
}
}
