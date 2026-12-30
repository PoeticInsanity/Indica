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
        all["display.color_filter"] = ColorFilterLine;
        all["display.hdr"] = n => KeyedLine(n,"display.hdr","menu.hdr").Segments(GraphicsSettings.HdrModes.Select(x => M(x == "auto" ? "menu.hdr.auto" : x)).ToArray(),
            Array.IndexOf(GraphicsSettings.HdrModes,n.G.DisplayHdr),i => { n.G.SetHdr(GraphicsSettings.HdrModes[i]); SaveGraphics(n.G); },Array.IndexOf(GraphicsSettings.HdrModes,"off")).First(M("off"),M("on"));
        all["display.hdr_look"] = n => {
            if (!n.Hdr) return null;
            var words = GraphicsSettings.HdrLooks; string forced = GraphicsSettings.HdrLookOf(Environment.GetEnvironmentVariable(GraphicsSettings.HdrLookVariable));
            return KeyedLine(n,"display.hdr_look","menu.hdr_look").Locked(forced == null ? null : ForcedBy(GraphicsSettings.HdrLookVariable))
                .Named(words.Select(w => M("menu.hdr_look." + w)).ToArray(),Array.IndexOf(words,forced ?? n.G.DisplayHdrLook),i => { n.G.SetHdrLook(words[i]); SaveGraphics(n.G); },0);
        };
        all["display.hdr_peak"] = n => !n.Hdr ? null : KeyedLine(n,"display.hdr_peak","menu.hdr_peak").Turns(GraphicsSettings.HdrPeaks.Select(x => x == 0 ? M("menu.hdr_peak.screen") : Nits(x.ToString(locale.Culture))).ToArray(),
            Array.IndexOf(GraphicsSettings.HdrPeaks,n.G.DisplayHdrPeak),i => { n.G.SetHdrPeak(GraphicsSettings.HdrPeaks[i]); SaveGraphics(n.G); },Array.IndexOf(GraphicsSettings.HdrPeaks,0));
        all["display.hdr_paper_white"] = n => !n.Hdr ? null : KeyedLine(n,"display.hdr_paper_white","menu.hdr_paper_white").Steps(GraphicsSettings.HdrPaperWhites.Select(x => Nits(x.ToString(locale.Culture))).ToArray(),
            Array.IndexOf(GraphicsSettings.HdrPaperWhites,n.G.DisplayHdrPaperWhite),i => { n.G.SetHdrPaperWhite(GraphicsSettings.HdrPaperWhites[i]); SaveGraphics(n.G); },Array.IndexOf(GraphicsSettings.HdrPaperWhites,200));
        all["display.hdr_black"] = n => !n.Hdr ? null : KeyedLine(n,"display.hdr_black","menu.hdr_black").Turns(GraphicsSettings.HdrBlacks.Select(x => x == 0 ? M("menu.hdr_peak.screen") : Nits((x / 10000.0).ToString("0.####",locale.Culture))).ToArray(),
            Array.IndexOf(GraphicsSettings.HdrBlacks,n.G.DisplayHdrBlack),i => { n.G.SetHdrBlack(GraphicsSettings.HdrBlacks[i]); SaveGraphics(n.G); },Array.IndexOf(GraphicsSettings.HdrBlacks,0));
        foreach (string key in HdrTitleKeys) { var s = Setting(key); all[key] = n => n.Hdr ? CatalogueLine(n,s) : null; }
    }
    string filterHeld; bool filterWatched;
    SettingRow ColorFilterLine(RowsNow n) {
        var steps = GraphicsSettings.ColorFilters; int? forced = GraphicsSettings.ColorFilterForced(); int now = forced ?? n.G.DisplayColorFilter;
        bool here = now != 0 && playing && playGame == n.Game;
        filterHeld = here ? ColorFilterWhyNot(n.Caps) : null;
        filterWatched = here;
        return KeyedLine(n,"display.color_filter","menu.color_filter").Locked(forced == null ? null : ForcedBy(GraphicsSettings.ColorFilterVariable))
            .Steps(steps.Select(p => p == 0 ? M("off") : GameMenu.Format(M("panel.percent"),p.ToString(locale.Culture))).ToArray(),
                Array.IndexOf(steps,now),i => { n.G.SetColorFilter(steps[i]); SaveGraphics(n.G); },0).Warns(filterHeld);
    }
    string ColorFilterWhyNot(Dictionary<string,object> caps) {
        string word = caps == null || CapabilitiesStale() ? null : ConfigReasons.ColorFilterHeld(caps);
        return word == null ? null : M("menu.color_filter." + word);
    }
    bool ColorFilterTurned() {
        string why = filterWatched ? ColorFilterWhyNot(EngineCapabilities()) : filterHeld;
        if (why == filterHeld) return false;
        filterHeld = why;
        return true;
    }
    string Nits(string value) { return GameMenu.Format(M("menu.hdr.nits"),value); }

    SettingRow ResolutionLine(RowsNow n) {
        var g = n.G; var s = Setting("resolution"); string console = n.Console; int mw = n.Width, mh = n.Height;
        var plan = n.Plan; var stage = plan.Stage;
        bool shaped = stage != null, wideLines = shaped && OutputShapes.WideLinesWanted();
        var row = Line(n,"resolution",GameMenu.Label(s,locale.Code,false),CatalogueHelp(s),SettingRow.Next).Locked(MenuLock(s));
        if (shaped && !wideLines) row.Locked(GameMenu.Format(M("resolution.screen"),M("menu.shape." + n.Shape.Replace(":","_"))));
        var own = stage ?? OutputShapes.ScreenFit(console,mw,mh); var filled = OutputShapes.ShapeOutput(n.Shape,mw,mh);
        Func<int[],bool> shown = size => OutputShapes.Offered(size[0],size[1],stage,n.Shape) || filled != null && OutputShapes.Offered(size[0],size[1],filled,n.Shape);
        var names = new List<string>(); var picks = new List<Action>(); var sizes = new List<int[]>(); var off = new List<string>();
        Action<int[],string,string,Action> add = (size,name,refused,pick) => { sizes.Add(size); names.Add(name); off.Add(refused); picks.Add(pick); };
        if (wideLines) {
            foreach (int? lines in OutputShapes.LineChoices(mh,OutputShapes.Taller(stage)).Where(l => l.HasValue).Concat(OutputShapes.ChosenSize || OutputShapes.DefaultLinesWanted() ? new int?[]{2160} : new int?[0]).Distinct()) {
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
                if (shown(size) && !sizes.Any(z => z.SequenceEqual(size))) add(size,SizeText(size),null,() => OutputShapes.ChooseDisplay(g,size,native));
            }
        int[] now = plan.Selected || shaped ? plan.Size : OutputShapes.Parse(g.Resolution) ?? own;
        if (!sizes.Any(z => z.SequenceEqual(now))) add(now,SizeText(now),null,null);
        var order = Enumerable.Range(0,sizes.Count).OrderBy(i => (long)sizes[i][0] * sizes[i][1]).ToArray();
        row.Drops(order.Select(i => sizes[i][0] == mw && sizes[i][1] == mh ? GameMenu.Format(M("menu.size.native"),names[i]) : names[i]).ToArray(),
            Array.FindIndex(order,i => sizes[i].SequenceEqual(now)),i => { var pick = picks[order[i]]; if (pick == null) return; pick(); SaveGraphics(g); }).Without(order.Select(i => off[i]).ToArray());
        row.Set = OutputShapes.Chosen(g);
        if (!row.Set && row.Lock == null && mw > 0 && mh > 0) row.Note(T("chosenForPc"));
        row.Clear = delegate { OutputShapes.ChooseNone(g); SaveGraphics(g); };
        row.Fact(M("ui.render_scale"),SizeText(OutputShapes.RenderOf(plan.Scene,g,console)),true).Fact(T("benchCfgOutput"),SizeText(now));
        if (n.Screen != null) row.Note(T("displayDetails",n.Screen.Refresh,n.Screen.Dpi * 100 / 96,n.Screen.Aspect));
        if (OutputShapes.ScreenHelp(console,n.Shape,mw,mh,plan)) row.Note(T("screenShapeHelp",mw + " × " + mh,M("menu.shape.screen"),M("menu.shape")));
        return Costs(n,row,"resolution");
    }
    SettingRow ShapeLine(RowsNow n) {
        var g = n.G; string shape = n.Shape;
        var shapes = OutputShapes.Shapes.Where(x => x == shape || OutputShapes.Untested(n.Console,x) == null).ToArray();
        if (shapes.Length < 2) return null;
        Func<string,string> name = x => M("menu.shape." + x.Replace(":","_"));
        var row = KeyedLine(n,"display.shape","menu.shape").Segments(shapes.Select(name).ToArray(),Array.IndexOf(shapes,shape),
            i => { OutputShapes.SetShape(g,shapes[i]); SaveGraphics(g); },Array.IndexOf(shapes,OutputShapes.ShapeDefault(g)))
            .Locked(n.Console == "series-s" && !Product.Enabled("COROQ_SHAPES_SERIES_S") ? ForcedBy("COROQ_SHAPES_SERIES_S") : null);
        row.Clear = delegate { OutputShapes.ShapeAgain(g); SaveGraphics(g); };
        foreach (var size in ResolutionLine(n).Facts.Take(2)) row.Fact(size[0],size[1],size[2] != null);
        foreach (string x in OutputShapes.Shapes.Except(shapes)) row.Note(T("pair",name(x),GameMenu.Format(M("resolution.untested"),ConsoleName(OutputShapes.Untested(n.Console,x)))));
        return row;
    }
    SettingRow AspectLine(RowsNow n) {
        var row = Line(n,"display.aspect",M("panel.aspect"),M("panel.help.aspect"),EffectOf("display.aspect"))
            .Segments(new[]{M("panel.aspects.1"),M("panel.aspects.2")},OutputShapes.Stretched(n.G) ? 1 : 0,i => { OutputShapes.SetFit(n.G,i == 1); SaveGraphics(n.G); },0);
        return n.Shape == "16:9" && OutputShapes.ScreenOutput(n.Width,n.Height) != null ? row.Note(T("aspectUseShape",M("menu.shape.screen"),M("menu.shape"))) : row;
    }
    SettingRow MonitorLine(RowsNow n) {
        var g = n.G; var monitors = Monitors();
        bool away = Displays.Identity && g.DisplayValue("monitor") is string && ChosenMonitor(g) == null;
        if (monitors.Count < (away ? 1 : 2) || n.Screen == null) return null;
        var row = Line(n,"display.monitor",T("displayMonitor"),null,EffectOf("display.monitor"));
        Func<Display,string> name = m => m.BuiltIn ? T("displayBuiltIn") : m.Name;
        var labels = monitors.Select((m,i) => (i + 1).ToString(locale.Culture) + ". " + name(m) + (m.Primary ? " (" + T("primaryMonitor") + ")" : "")).ToList();
        if (away) { labels.Add(T("displayAway")); row.Warns(T("displayAwayHint")); }
        row.Drops(labels.ToArray(),away ? monitors.Count : monitors.IndexOf(n.Screen),i => {
            if (i == monitors.Count) return;
            ChooseMonitor(g,monitors[i]);
            g.SetDisplay("width",null); g.SetDisplay("height",null); g.SetDisplay("refresh",null);
            SaveGraphics(g);
        },monitors.FindIndex(m => m.Primary));
        foreach (var m in monitors) row.Fact(name(m),m.Width + " × " + m.Height,m == n.Screen);
        return row;
    }
}
}
