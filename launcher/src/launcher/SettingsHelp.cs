// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Documents;

namespace Coroq {
internal sealed partial class Shell {
    static readonly string[] MeasuredRows = {MenuMap.Preset,"console_request","resolution","upscaler","upscaler_mode","frame_generation","ray_tracing_mode","reflex","frame_rate"};
    string helpShown;
    List<BenchRecord> measuredRuns;

    void ShowHelp() {
        ShownRow row = null;
        ShownPart fold = null;
        string id = settingPicked;
        if (id != null && id.StartsWith(FoldPicked,StringComparison.Ordinal)) fold = pane.Parts.FirstOrDefault(p => p.Part.Fold && FoldPicked + p.Part.Id == id && p.Frame.Visibility == Visibility.Visible);
        else if (id != null) pane.Rows.TryGetValue(id,out row);
        if (row == null && fold == null) {
            row = FirstSetting();
            settingPicked = row == null ? null : row.Id;
            if (row != null) row.View.Selected = true;
        }
        var body = new StackPanel { Margin = pane.Narrow ? new Thickness(16,12,24,12) : new Thickness(22,TabTop,18,28) };
        if (row != null) RowHelp(body,row);
        else if (fold != null) FoldHelp(body,fold);
        pane.Beside.Visibility = body.Children.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        pane.Help.Content = body;
        if (helpShown != settingPicked) pane.Help.ScrollToTop();
        helpShown = settingPicked;
    }
    ShownRow FirstSetting() {
        var hosts = settingsQuery.Length > 0 ? FoundHosts() : pane.Parts.Where(p => p.Open).SelectMany(p => p.Rows.Children.OfType<FrameworkElement>());
        var first = hosts.FirstOrDefault();
        return first == null ? null : pane.Rows.Values.FirstOrDefault(r => r.View.Host == first);
    }

    void HelpText(Panel body,string text,string ink = "Muted",double size = 13.5) {
        foreach (string line in (text ?? "").Split('\n').Select(l => l.Trim()).Where(l => l.Length > 0)) {
            var words = Words(line,size,size > 13 ? 20 : 18,P(ink),400,true);
            words.Margin = new Thickness(0,8,0,0);
            body.Children.Add(words);
        }
    }
    void HelpSign(Panel body,string icon,string tone,string text,string ink) {
        var row = new DockPanel { Margin = new Thickness(0,12,0,0) };
        var mark = Icons.Draw(icon,16,P(tone)); mark.Margin = new Thickness(0,2,9,0); mark.VerticalAlignment = VerticalAlignment.Top;
        DockPanel.SetDock(mark,Dock.Left); row.Children.Add(mark);
        row.Children.Add(Words(text,13.5,20,P(ink),400,true));
        body.Children.Add(row);
    }
    void FoldHelp(Panel body,ShownPart fold) {
        body.Children.Add(Headline(M(fold.Part.Label),15.5,20,P("Ink"),true));
        if (fold.Part.Support) HelpText(body,M("menu.flag.support"),"Faint",12.5);
        HelpText(body,M(fold.Part.Label + ".help"));
    }
    void RowHelp(Panel body,ShownRow row) {
        var now = row.Now;
        body.Children.Add(Headline(now.Label,15.5,20,P("Ink"),true));
        if (now.Flag != null) HelpText(body,now.Flag,"Faint",12.5);
        HelpText(body,now.Help);
        if (now.Facts.Count > 0) {
            if (now.FactsName != null) { var head = Words(now.FactsName,13.5,20,P("Ink"),600,true); head.Margin = new Thickness(0,14,0,-6); body.Children.Add(head); }
            body.Children.Add(HelpFacts(now.Facts));
        }
        foreach (string note in now.Notes) HelpText(body,note);
        if (now.Kind != RowKind.Say && now.Kind != RowKind.Act && now.When != null)
            HelpText(body,M(now.When == SettingRow.Live ? "menu.when.live" : now.When == SettingRow.Pause ? "menu.when.pause" : "menu.when.launch"),"Faint",12.5);
        if (now.Lock != null) HelpSign(body,"lock","Faint",now.Lock,"Ink");
        foreach (string warn in (now.Warn ?? "").Split('\n').Where(w => w.Length > 0)) HelpSign(body,"triangle-exclamation-point","Amber",warn,"Ink");
        if (now.FixLabel != null) {
            var fix = RowButton(now.FixLabel,now.Fix); fix.HorizontalAlignment = HorizontalAlignment.Left; fix.Margin = new Thickness(0,12,8,0);
            var fixes = new WrapPanel(); fixes.Children.Add(fix); body.Children.Add(fixes);
            if (now.OrLabel != null) { var or = RowButton(now.OrLabel,now.Or); or.Margin = new Thickness(0,12,0,0); fixes.Children.Add(or); }
        }
        if (now.Kind != RowKind.Own && now.Own != null) body.Children.Add(now.Own());
        if (MeasuredRows.Contains(row.Id)) HelpRates(body);
        if (now.Resets && row.Id != MenuMap.Preset) body.Children.Add(HelpLink(T("settingsBack"),"rotate-ccw",delegate { FlushSlide(); now.Reset(); }));
        MenuPart home;
        if (pane.Found.TryGetValue(row.Id,out home)) body.Children.Add(HelpLink(PlaceWords(home),"arrow-right",delegate { ShowSetting(pane.Game,row.Id); }));
    }
    Button HelpLink(string label,string icon,Action act) {
        var row = new DockPanel();
        var mark = Icons.Draw(icon,16,P("AccentLine")); mark.Margin = new Thickness(0,1,8,0); mark.VerticalAlignment = VerticalAlignment.Top;
        DockPanel.SetDock(mark,Dock.Left); row.Children.Add(mark);
        row.Children.Add(Words(label,13.5,18,P("AccentLine"),500,true));
        var link = new Button { Style = S("SheetItem"), Content = row, HorizontalAlignment = HorizontalAlignment.Left, HorizontalContentAlignment = HorizontalAlignment.Left,
            MinHeight = 32, Padding = new Thickness(8,6,10,6), Margin = new Thickness(-8,10,0,0) };
        AutomationProperties.SetName(link,label);
        link.Click += delegate { Guard(act); };
        return link;
    }
    FrameworkElement HelpFacts(List<string[]> facts) {
        var table = new Grid { Margin = new Thickness(0,12,0,2) };
        table.ColumnDefinitions.Add(new ColumnDefinition());
        table.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        for (int i = 0; i < facts.Count; i++) {
            bool now = facts[i][2] != null;
            table.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            var name = Words(facts[i][0],13,18,P(now ? "Ink" : "Muted"),now ? 600 : 400,true); name.Margin = new Thickness(0,3,14,3);
            var value = Words(facts[i][1],13,18,P(now ? "Ink" : "Muted"),now ? 600 : 400,true); value.Margin = new Thickness(0,3,0,3); value.TextAlignment = TextAlignment.Right;
            value.MaxWidth = pane.Narrow ? 260 : 150;
            if (facts[i][1].Any(Char.IsDigit)) { value.FontFamily = Mono; value.FontSize = 12.5; }
            Grid.SetRow(name,i); Grid.SetRow(value,i); Grid.SetColumn(value,1);
            table.Children.Add(name); table.Children.Add(value);
        }
        return table;
    }

    static Dictionary<string,object> MeasuredWith(GraphicsSettings g,string console) {
        bool generating = g.FrameGeneration != "off";
        return new Dictionary<string,object> { {"console",console}, {"resolution",g.Resolution}, {"upscaler",g.Upscaler}, {"upscaler_mode",g.Upscaler == "off" ? null : g.DlssMode},
            {"frame_generation",g.FrameGeneration}, {"frame_multiplier",generating ? (object)g.FrameMultiplier : null}, {"ray_tracing",g.RayTracingMode ?? "default"},
            {"reflex",g.Reflex}, {"frame_rate_cap",g.Cap} };
    }
    internal static BenchRecord LastWith(IEnumerable<BenchRecord> runs,GraphicsSettings g,string console) {
        var asked = MeasuredWith(g,console).ToDictionary(p => p.Key,p => p.Value == null ? null : Convert.ToString(p.Value,CultureInfo.InvariantCulture));
        return runs.Where(r => r.Complete && asked.All(p => r.Setting(p.Key) == p.Value)).OrderByDescending(r => r.At).FirstOrDefault();
    }
    async void TakeMeasuredRuns() {
        if (demo || current == null) return;
        string runs = Benchmark.Runs(home);
        var mine = pane;
        var found = await Task.Run(() => BenchHistory.Load(runs,60));
        if (pane != mine || !SettingsShown) return;
        measuredRuns = found;
        if (settingPicked != null && MeasuredRows.Contains(settingPicked)) ShowHelp();
    }
    static double? DisplayedOf(BenchRecord run) {
        var all = Benchmark.ReadJson(Path.Combine(run.Folder,"results.json")).Get("summary") as Dictionary<string,object>;
        object rate = all == null ? null : all.Get("displayed_fps");
        return rate == null ? (double?)null : Convert.ToDouble(rate,CultureInfo.InvariantCulture);
    }
    void HelpRates(Panel body) {
        double? rendered = null, displayed = null; string flow = null;
        if (demo) { rendered = 59.6; displayed = pane.Now.Generates ? 118.3 : (double?)null; }
        else {
            var run = measuredRuns == null ? null : LastWith(measuredRuns,pane.Now.G,pane.Now.Console);
            if (run == null) return;
            rendered = run.Rendered.Fps; flow = FlowWords(run.Flow); displayed = pane.Now.Generates ? DisplayedOf(run) : null;
        }
        if (!rendered.HasValue) return;
        string renderedLine = T("settingsMeasuredRendered",T("perfFps",RateWords(rendered.Value)));
        string displayedLine = displayed.HasValue ? T("settingsMeasuredDisplayed",T("perfFps",RateWords(displayed.Value))) : null;
        if (pane.Narrow) {
            var title = Words(T("settingsMeasured"),12.5,18,P("Faint"),400,true); title.Margin = new Thickness(0,8,0,0);
            body.Children.Add(title);
            var one = Words(renderedLine + (flow != null ? Comma + flow : ""),13,20,P("Ink"),400,true); one.Margin = new Thickness(0,2,0,0);
            body.Children.Add(one);
            if (displayedLine != null) { var two = Words(displayedLine,12.5,18,P("Muted"),400,true); two.Margin = new Thickness(0,2,0,0); body.Children.Add(two); }
            return;
        }
        var heading = Words(T("settingsMeasured"),12.5,16,P("Faint"),400,true); heading.Margin = new Thickness(0,20,0,2); body.Children.Add(heading);
        string pattern = T("settingsMeasuredRendered",T("perfFps","\u0001"));
        int at = pattern.IndexOf('\u0001');
        string before = at < 0 ? pattern : pattern.Substring(0,at), after = at < 0 ? "" : pattern.Substring(at + 1);
        var line = Words(before,13,28,P("Muted"),400,true);
        line.Inlines.Add(new Run(RateWords(rendered.Value)) { FontSize = 22, Foreground = P("Ink"), FontFamily = Cyrillic ? Theme.DisplayPlain : Theme.Title,
            FontWeight = Theme.WeightOf("title"), FontStretch = Cyrillic ? FontStretches.Normal : Theme.StretchOf("title") });
        line.Inlines.Add(new Run(after));
        body.Children.Add(line);
        string below = displayedLine;
        if (below != null || flow != null) body.Children.Add(Words(below == null ? flow : flow == null ? below : below + Comma + flow,13,18,P("Muted"),400,true));
    }
    string RateWords(double rate) { return rate.ToString(rate < 100 ? "0.0" : "0",locale.Culture); }
}
}
