// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Documents;

namespace Coroq {
internal sealed class ComparedSettings {
    internal BenchConfigs.Session Session;
    internal readonly List<Benchmark.Result> Results = new List<Benchmark.Result>();

    internal static ComparedSettings Of(string folder) {
        var d = new ComparedSettings();
        try {
            d.Session = BenchConfigs.Read(folder);
            for (int k = 1; d.Session != null && k <= d.Session.Configs.Count; k++) {
                var doc = Benchmark.ReadJson(System.IO.Path.Combine(BenchConfigs.ConfigFolder(folder,k),"results.json"));
                d.Results.Add(doc != null && object.Equals(doc.Get("format"),"coroq-virage-results") ? Benchmark.ResultOf(doc,0,0) : null);
            }
        } catch (Exception e) { if (!(Diagnostics.Unavailable(e) || e is FormatException || e is InvalidCastException || e is OverflowException)) throw; }
        return d;
    }
}

internal sealed partial class Shell {
    string UpscalerWords(BenchConfig c) {
        if (!GraphicsSettings.Upscales(c.Upscaler)) return "TAA";
        return GameMenu.Choice(c.Upscaler,locale.Code) + " " + (c.Mode == "custom" && c.Scale.HasValue ? T("percent",c.Scale.Value) : ModeName(c.Upscaler,c.Mode));
    }
    string MadeWords(BenchConfig c) { return c.FrameGeneration == "off" ? T("off") : BenchFgWords(c.FrameGeneration,null,c.Generator ?? "dlss"); }
    string SizeWords(string size,string screen,int[] unchosen = null) {
        if (size == null) return M("menu.hint.default") + (unchosen == null ? "" : " (" + SizeText(unchosen) + ")");
        string said = String.Join(" × ",size.Split('x'));
        return size == screen ? T("benchCfgScreen",said) : said;
    }
    string ConfigWords(BenchConfig c,BenchConfig mine) {
        var parts = new List<string> { UpscalerWords(c) + (c.FrameGeneration == "off" ? "" : " " + BenchFgWords(c.FrameGeneration,null,c.Generator == null || c.Generator == c.Upscaler ? null : c.Generator)) };
        if (mine == null) return parts[0];
        if ((c.RayTracing == "off") != (mine.RayTracing == "off")) parts.Add(c.RayTracing == "off" ? T("summaryRtOff") : UncapNoun(T("benchSet_ray_tracing")));
        if (c.Resolution != mine.Resolution) parts.Add(SizeWords(c.Resolution,null));
        return String.Join(Comma,parts);
    }
    int[] UnchosenSize(GraphicsSettings mine,string console) {
        var monitor = GameMonitor(mine);
        return OutputShapes.ScreenFit(console,monitor != null ? monitor.Width : 0,monitor != null ? monitor.Height : 0);
    }
    void AskSettings(GameEntry g) {
        if (!demo && (working || !Benchmark.Available || !Benchmark.Supports(g))) return;
        var mine = demo ? (demoGraphics ?? GraphicsSettings.Defaults()) : GraphicsSettings.LoadFile(GraphicsSettings.PathIn(TitleHome(g)));
        var why = UpscalerLocks(EngineCapabilities());
        string auto = AutoTakes(why);
        var offer = Offered(demo || Engine.HasFsr(Engine.Folder),mine);
        var reference = BenchConfig.Of(mine,true,auto,choice => offer.Generator(choice,null));
        string screen = BenchConfigs.ScreenSize(demo ? Displays.Sample() : Displays.Read()), console = NextConsoleOf(mine.ConsoleRequest,g.console,prefs.console);
        int[] unchosen = UnchosenSize(mine,console);
        if (configsDraft == null || configsDraft.Count < BenchConfigs.Least || configsDraft[0].Key != reference.Key) {
            var second = reference.Copy();
            if (auto != "off") second.Upscaler = auto;
            second.Mode = reference.Mode == "performance" && reference.Upscaler == second.Upscaler ? "quality" : "performance";
            configsDraft = new List<BenchConfig> { reference, second };
        } else configsDraft[0] = reference;
        RevalidateConfigs(configsDraft,offer);
        string[] names = { T("benchSet_upscaler"), T("benchSet_frame_generation"), T("benchSet_ray_tracing"), T("benchCfgOutput") };
        var lists = new[]{ UpscalerOptions(why,OutputOf(mine)), FgOptions(offer), RayTracingOptions(reference), OutputOptions(screen,console,unchosen) };
        double room = Math.Min(960,(overlay.ActualWidth > 0 ? overlay.ActualWidth : view.Width) - 72) - 56;
        var wide = lists.Select((list,i) => Math.Ceiling(Math.Max(Widest(list.Select(o => o.Label),14) + 52,Widest(new[]{ names[i] },12.5) + 8))).ToArray();
        const double Gap = 10, Cross = 36;
        double called = Math.Max(64,Math.Ceiling(Widest(new[]{ T("benchMode_player") },13.5)) + 14);
        int line = called + wide.Sum() + 4 * Gap + Cross <= room ? 4 : 2;
        if (line == 2) for (int i = 0; i < 2; i++) wide[i] = wide[i + 2] = Math.Max(wide[i],wide[i + 2]);
        double width = Math.Min(room,Math.Max(520,called + wide.Take(line).Sum() + line * Gap + Cross)) + 56;
        var sheet = OpenSheet(T("benchCfgTitle"),T("benchCfgLead"),width);
        var table = new StackPanel { Margin = new Thickness(0,18,0,0) };
        sheet.Body.Children.Add(table);
        var same = (FrameworkElement)Warning(T("benchCfgSame")); same.Margin = new Thickness(0,8,0,0); sheet.Body.Children.Add(same);
        var go = Btn(T("benchCfgStart"),delegate { sheet.Close(); WhenPrepared(g,delegate { StartConfigs(g,configsDraft.ToList(),configsAllZones ? BenchConfigs.AllZones : BenchConfigs.ShortZones); }); },"Primary");
        var length = Words("",14,20,P("Ink"),500);
        var timing = demo ? new Benchmark.Timing() : BenchHistory.Timing(perfRuns ?? BenchHistory.Load(Benchmark.Runs(home)));
        Action check = delegate {
            double seconds = BenchConfigs.Estimate(configsDraft.Count,configsAllZones ? BenchConfigs.AllZones : BenchConfigs.ShortZones,timing);
            length.Text = T("perfAbout",Math.Max(1,(int)Math.Round(seconds / 60)));
            bool twice = configsDraft.Select(c => c.Key).Distinct().Count() < configsDraft.Count;
            same.Visibility = twice ? Visibility.Visible : Visibility.Collapsed;
            go.IsEnabled = !twice;
        };
        Action draw = null;
        draw = delegate {
            table.Children.Clear();
            for (int k = 0; k < configsDraft.Count; k++) {
                int at = k;
                var c = configsDraft[k];
                var row = new Grid { Margin = new Thickness(0,0,0,line == 2 ? 14 : 8) };
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(called) });
                for (int i = 0; i < line; i++) row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(wide[i] + Gap) });
                row.ColumnDefinitions.Add(new ColumnDefinition());
                string which = k == 0 ? T("benchMode_player") : (k + 1).ToString(locale.Culture);
                var name = Words(which,13.5,18,P("Muted"),500); name.VerticalAlignment = VerticalAlignment.Bottom; name.Margin = new Thickness(0,0,0,k == 0 ? 4 : 10); row.Children.Add(name);
                for (int i = 0; i < 4; i++) {
                    int of = i;
                    var cell = new StackPanel { Margin = new Thickness(0,i >= line ? 8 : 0,Gap,0), VerticalAlignment = VerticalAlignment.Bottom };
                    if (k == 0 || line == 2) { var head = Words(names[i],12.5,17,P("Faint")); head.Margin = new Thickness(0,0,0,4); cell.Children.Add(head); }
                    if (k == 0) {
                        string said = i == 0 ? UpscalerWords(c) : i == 1 ? MadeWords(c) : i == 2 ? T(c.RayTracing == "off" ? "off" : "on") : SizeWords(c.Resolution,null,unchosen);
                        var words = Words(said,14,20,P("Ink")); words.Margin = new Thickness(0,2,0,4); Kit.TipWhenCut(words); cell.Children.Add(words);
                    } else {
                        var options = lists[of];
                        var pick = Dropdown(names[of] + Comma + which,options.Select(o => o.Label).ToArray(),options.FindIndex(o => o.Is(c)),n => { options[n].Set(c); check(); },wide[line == 4 ? of : of % 2],true,options.Select(o => o.Lock).ToArray());
                        pick.HorizontalAlignment = HorizontalAlignment.Stretch; cell.Children.Add(pick);
                    }
                    Grid.SetColumn(cell,i % line + 1);
                    if (i == 0) for (int r = 0; r < 4 / line; r++) row.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
                    Grid.SetRow(cell,i / line); row.Children.Add(cell);
                }
                if (k > 0 && configsDraft.Count > BenchConfigs.Least) {
                    var remove = Btn("",delegate { configsDraft.RemoveAt(at); draw(); check(); },"IconStyle",Icons.Of("x"));
                    remove.ToolTip = T("benchCfgRemove"); AutomationProperties.SetName(remove,T("benchCfgRemove") + Comma + which);
                    remove.HorizontalAlignment = HorizontalAlignment.Left; remove.VerticalAlignment = VerticalAlignment.Bottom; Grid.SetColumn(remove,line + 1); row.Children.Add(remove);
                }
                table.Children.Add(row);
            }
            if (configsDraft.Count < BenchConfigs.Most) {
                var add = Btn(T("benchCfgAdd"),delegate { configsDraft.Add(configsDraft[configsDraft.Count - 1].Copy()); draw(); check(); },"LinkStyle",Icons.Of("plus"));
                add.HorizontalAlignment = HorizontalAlignment.Left; add.Margin = new Thickness(called - 8,2,0,0); table.Children.Add(add);
            }
        };
        draw();
        var rows = new StackPanel { Margin = new Thickness(-16,12,-10,0) };
        Entry(rows,T("benchCfgZones"),Segmented(T("benchCfgZones"),new[]{ T("benchCfgZonesShort"), T("benchCfgZonesAll",demo ? DemoRoute.Zones.Length : BenchConfigs.AllZones.Length) },configsAllZones ? 1 : 0,i => { configsAllZones = i == 1; check(); }),T("benchCfgZonesHint"));
        NoteEntry(rows);
        sheet.Body.Children.Add(rows);
        check();
        sheet.Foot(Btn(T("cancel"),delegate { sheet.Close(); },"Ghost"),go);
        FootLength(sheet,length);
    }

    static bool ShowsMore(BenchConfigs.Row r) {
        var o = r.Result.Overall;
        return o.Displayed.HasValue && r.Settings.FrameGeneration != "off";
    }
    void SettingsRunView(StackPanel body,GameEntry g,string folder) {
        body.Children.Add(ViewHead(T("benchCfgResults"),PerfBack,MoreMenu(() => new[]{ new MenuEntry("folder-open",T("benchOpenFolder"),delegate { if (!demo) Reveal(folder); }) })));
        var rest = new StackPanel { MinHeight = 300 };
        body.Children.Add(rest);
        Behind(() => demo ? DemoComparedSettings() : ComparedSettings.Of(folder),d => {
            var s = d.Session;
            if (s == null) { rest.Children.Add(Warning(T("benchNoResults"),null,null,null,"Danger")); return; }
            var rows = BenchConfigs.Table(s,d.Results);
            var lead = Words(Cap(Moment(s.Started,true)) + Comma + T("perfZones",s.Zones.Length),14,20,P("Muted")); lead.Margin = new Thickness(0,-8,0,18); rest.Children.Add(lead);
            if (s.Ended != null) rest.Children.Add(Warning(T("benchCfgEnded_" + s.Ended)));
            var figured = rows.Where(r => r.Complete).Select(r => r.Result.Overall).ToList();
            bool flows = figured.Any(o => o.Extra >= 1) && FlowShown, made = (perfWide || !flows) && rows.Any(r => r.Complete && ShowsMore(r));
            if (flows && figured.Any(o => !(o.Extra >= 1))) rest.Children.Add(Warning(T("perfFlowSome")));
            var columns = new List<KitColumn> { new KitColumn(T("benchHistorySettings")), FigureColumn(T("perfRendered"),perfWide ? 96 : 72) };
            if (flows) columns.Add(FigureColumn(FlowHead,perfWide ? 96 : 72));
            if (made) columns.Add(FigureColumn(T("perfDisplayed"),perfWide ? 96 : 72));
            columns.Add(FigureColumn(T("benchLow1"),perfWide ? 84 : 64));
            columns.Add(FigureColumn(T("perfAgainstYours"),perfWide ? 148 : 96));
            columns.Add(new KitColumn("",Math.Ceiling(Widest(new[]{ T("benchCfgApply") },13.5)) + 24) { Figures = true });
            var table = Table(columns.ToArray());
            foreach (var one in rows) {
                var r = one;
                var o = r.Complete ? r.Result.Overall : null;
                string said = ConfigWords(r.Settings,s.Configs[0]);
                var name = Words("",13.5,18,P("Ink"),r.Config == 1 ? 400 : 500); name.TextTrimming = TextTrimming.CharacterEllipsis; Kit.TipWhenCut(name);
                name.Inlines.Add(new Run(said));
                if (r.Config == 1) name.Inlines.Add(new Run("  " + UncapNoun(T("benchMode_player"))) { Foreground = P("Faint"), FontWeight = FontWeights.Normal });
                string trouble = r.Complete ? null : T(r.Result == null ? "benchRunNotRun" : r.Result.Failure == "crashed" ? "benchOutcome_crash" : "benchOutcome_interrupted");
                var cells = new List<object> { name, o != null ? (object)Rate(o.Seen.Fps) : Words(trouble,13.5,18,P(r.Result == null ? "Faint" : r.Result.Failure == "crashed" ? "Danger" : "Amber")) };
                if (flows) cells.Add(o != null ? FlowRate(o.Extra >= 1 ? o.Extra : null) : "");
                if (made) cells.Add(o != null && ShowsMore(r) ? Rate(o.Displayed) : "");
                cells.Add(o != null && o.Seen.HasLow1 ? Rate(o.Seen.Low1) : "");
                cells.Add(ChangeCell(r.Config == 1 ? null : r.Change,BenchConfigs.Same));
                if (r.Config > 1 && r.Complete) {
                    Button apply = null;
                    apply = TextLink(T("benchCfgApply"),delegate { ApplyConfig(g,r.Settings,apply,said); }); apply.Margin = new Thickness(0,-5,-8,-5);
                    AutomationProperties.SetName(apply,T("benchCfgApply") + Comma + said);
                    cells.Add(new Border { Child = apply });
                }
                var row = table.Add(cells.ToArray());
                string rowName = said + (o != null ? Comma + T("perfRendered") + " " + RenderedWords(o.Seen.Fps,o.Extra) : Comma + trouble)
                    + (o != null && o.Displayed.HasValue && r.Settings.FrameGeneration != "off" ? Comma + T("perfDisplayed") + " " + T("perfFps", Rate(o.Displayed)) : "")
                    + (r.Change.HasValue ? Comma + Signed(r.Change.Value) : "");
                AutomationProperties.SetName(row.Host,rowName);
                if (r.Result != null) row.Act = delegate { PerfGo("run",BenchConfigs.ConfigFolder(folder,r.Config)); };
            }
            rest.Children.Add(table.View);
            if (rows.Any(r => r.Even)) { var foot = Words(NoiseWords(BenchConfigs.Same),13,20,P("Faint"),400,true); foot.Margin = new Thickness(12,10,0,0); rest.Children.Add(foot); }
            RunNoteBox(rest,demo ? null : RunNote.Home(folder),24);
        });
    }
    static ComparedSettings DemoComparedSettings() {
        var d = new ComparedSettings { Session = DemoConfigs() };
        d.Results.AddRange(DemoConfigsResults());
        return d;
    }
}
}
