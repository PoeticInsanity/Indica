// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    static bool SameFolder(string a,string b) { return String.Equals(a,b,StringComparison.OrdinalIgnoreCase); }
    BenchGroup GroupAt(string folder) {
        if (perfRuns == null || folder == null) return null;
        return BenchGroups.Of(perfRuns).FirstOrDefault(x => x.Kind == BenchGroup.Sort.Same ? x.Runs.Any(r => SameFolder(r.Folder,folder))
            : x.Kind != BenchGroup.Sort.Single && x.Runs.Any(r => SameFolder(r.Folder,folder) || SameFolder(Path.GetDirectoryName(r.Folder),folder)));
    }
    string NoiseWords(double noise) { return T("perfNoise",T("percent",noise.ToString("0",locale.Culture))); }
    TextBlock ChangeCell(double? change,double noise,bool less = false,string said = null) {
        bool within = !change.HasValue || Math.Abs(change.Value) < noise;
        var t = Words(change.HasValue ? said ?? Signed(change.Value) : "",13,18,P(within ? "Muted" : change.Value > 0 != less ? "Teal" : "Danger")); t.FontFamily = Mono;
        if (within && change.HasValue) t.ToolTip = NoiseWords(noise);
        return t;
    }
    static double? FlowOf(BenchGroup group) { return group.Done.Any(r => r.Flow.HasValue) ? group.Mean(r => r.Flow ?? 0) : null; }
    Fact MeanFact(string label,BenchGroup group,Func<BenchRecord,double?> of,bool range,string more = null) {
        double? mean = group.Mean(of), spread = group.Spread(of);
        if (!mean.HasValue) return null;
        var all = group.Done.Select(of).Where(v => v.HasValue).Select(v => v.Value).ToList();
        return new Fact { Label = label, More = more, Parts = new[]{ Rate(mean), (spread.HasValue ? "± " + Rate(spread) + " " : "") + FpsUnit },
            Note = range && all.Count > 1 ? T("perfRange",Rate(all.Min()),Rate(all.Max())) : null };
    }

    void GroupView(StackPanel body,GameEntry g,string folder) {
        var group = GroupAt(folder);
        if (group == null) { body.Children.Add(ViewHead(T(perfRuns == null ? "benchTitle" : "perfRunGone"),PerfBack)); return; }
        var first = group.First; var done = group.Done;
        bool same = group.Kind == BenchGroup.Sort.Same, swept = group.Kind == BenchGroup.Sort.Sweep;
        string place = same ? first.Folder : Path.GetDirectoryName(first.Folder);
        string title = same ? T("perfSameTitle",group.Runs.Count) : !swept ? T("perfSeriesTitle",Math.Max(first.Rounds,group.Runs.Count)) : first.Sweep.Length > 0 ? SweepName(first.Sweep) : T("perfConfigs",group.Runs.Count);
        body.Children.Add(ViewHead(title,PerfBack,MoreMenu(() => new[]{
            new MenuEntry("copy",T("benchCopy"),delegate { CopyGroup(group); }) { Off = done.Count > 0 ? null : T("perfStoppedNoFigures") },
            new MenuEntry("folder-open",T("benchOpenFolder"),delegate { if (!demo) Reveal(place); }) })));
        string setup = SetupWords(first,Varied(perfRuns)), when = Cap(Moment(group.At,true));
        var lead = Words(swept ? when : setup.Length > 0 ? when + Comma + setup : when,14,20,P("Muted")); lead.Margin = new Thickness(0,-8,0,18); body.Children.Add(lead);
        if (Averaged(group) && done.Count > 0) {
            var facts = FactRow(MeanFact(T("perfRendered"),group,r => r.Rendered.Fps,true,FlowWords(FlowOf(group))), MeanFact(T("perfDisplayed"),group,r => r.Generating ? r.Displayed : null,false),
                MeanFact(T("benchLow1"),group,r => r.Rendered.Low1,false), MeanFact(T("perfLow01Name"),group,r => r.Rendered.Low01,false));
            facts.Margin = new Thickness(0,0,0,24); body.Children.Add(facts);
        }
        double noise = NoiseOf(done.Count > 0 ? done.ToArray() : new[]{ first });
        if (Averaged(group) && group.Steady == false) {
            var unsteady = Warning(T("perfUnsteadyLine",T("percent",noise.ToString("0",locale.Culture))),T("perfThreeRuns"),delegate { prefs.benchRuns = 3; prefs.benchWarm = "on"; if (!demo) Persist(); StartBenchmark(g); });
            foreach (var series in LogicalAll<Button>(unsteady)) BenchHeld(series);
            body.Children.Add(unsteady);
        }
        var stopped = group.Runs.LastOrDefault(r => !r.Complete);
        if (stopped != null && !same) {
            string tone; string trouble = Trouble(stopped,out tone);
            body.Children.Add(Warning(T("perfSomeStopped",done.Count,Math.Max(first.Rounds,group.Runs.Count)) + (trouble == null ? "" : Period + trouble),T("perfShowRun"),delegate { PerfGo("run",stopped.Folder); },null,tone));
        }
        if (group.FlowInSome && FlowShown) body.Children.Add(Warning(T("perfFlowSome")));
        bool flows = ShowsFlow(done), made = (perfWide || !flows) && group.Runs.Any(r => r.Complete && r.Generating);
        double? mean = Averaged(group) ? group.Mean(r => r.Rendered.Fps) : done.Count > 0 ? done[0].Rendered.Fps : null;
        var columns = new List<KitColumn> { new KitColumn(swept && first.Sweep.Length > 0 ? T("perfValue") : T("benchRunHead")), FigureColumn(T("perfRendered"),108) };
        if (flows) columns.Add(FigureColumn(FlowHead,96));
        if (made) columns.Add(FigureColumn(T("perfDisplayed"),108));
        columns.Add(FigureColumn(T("benchLow1"),96));
        columns.Add(FigureColumn(T(swept ? "perfAgainstFirst" : "perfAgainstMean"),perfWide ? 148 : 104));
        var table = Table(columns.ToArray()); table.Menus = true;
        foreach (var r in group.Runs) {
            var one = r;
            string name = same ? When(r.At) : swept ? r.Sweep.Length > 0 ? SweptValue(r) : SetupWords(r) : T("benchRunName",r.Round);
            var cells = new List<object> { name, MeasuredCell(r) };
            if (flows) cells.Add(r.Complete ? FlowRate(r.Flow) : "");
            if (made) cells.Add(r.Complete && r.Generating ? Rate(r.Displayed) : "");
            cells.Add(r.Complete ? Rate(r.Rendered.Low1) : "");
            cells.Add(ChangeCell(r.Complete && mean.HasValue && Rate(mean) != Rate(r.Rendered.Fps) ? (double?)BenchHistory.Change(mean.Value,r.Rendered.Fps.Value) : null,noise));
            var row = table.Add(cells.ToArray());
            row.Act = delegate { PerfGo("run",one.Folder); };
            row.Menu = () => new[]{ new MenuEntry("git-compare-arrows",T("perfCompareWith"),delegate { CompareWith(one); }) { Off = one.Complete ? null : T("benchCompareOnlyComplete") },
                new MenuEntry("folder-open",T("benchOpenFolder"),delegate { if (!demo) Reveal(one.Folder); }) };
            AutomationProperties.SetName(row.Host,name + Comma + SaidOf(r));
        }
        body.Children.Add(table.View);
        if (!same) RunNoteBox(body,demo ? null : RunNote.Home(first.Folder),24);
    }
    string GroupCopyText(BenchGroup group) {
        var lines = new List<string> { SummaryHead(group.First) };
        if (Averaged(group)) {
            var average = new List<string> { T("perfRendered") + " " + T("perfFps", MeanText(group,r => r.Rendered.Fps)) + FlowBeside(FlowOf(group)) };
            if (group.Done.Any(r => r.Generating && r.Displayed.HasValue))
                average.Add(T("perfDisplayed") + " " + T("perfFps", MeanText(group,r => r.Generating ? r.Displayed : null)));
            average.Add(T("benchLow1") + " " + T("perfFps", MeanText(group,r => r.Rendered.Low1)));
            average.Add(T("perfOutOf",group.Done.Count,group.Runs.Count));
            lines.Add(String.Join(Comma,average));
        }
        lines.AddRange(group.Runs.Select(r => locale.Named(group.Kind == BenchGroup.Sort.Same ? When(r.At) : group.Kind == BenchGroup.Sort.Series ? T("benchRunName",r.Round) : r.Sweep != null && r.Sweep.Length > 0 ? SweptValue(r) : SetupWords(r),
            r.Complete ? T("perfRendered") + " " + T("perfFps",Rate(r.Rendered.Fps)) + FlowBeside(r.Flow)
                + (r.Generating && r.Displayed.HasValue ? Comma + T("perfDisplayed") + " " + T("perfFps",Rate(r.Displayed)) : "")
                : T("benchOutcome_" + r.Outcome))));
        return String.Join(Environment.NewLine,lines);
    }
    string MeanText(BenchGroup group,Func<BenchRecord,double?> of) {
        double? m = group.Mean(of), s = group.Spread(of);
        return Rate(m) + (s.HasValue ? " \u00B1 " + Rate(s) : "");
    }
    void CopyGroup(BenchGroup group) { CopyText(GroupCopyText(group)); }
    void CopyText(string text) {
        if (!demo) Clipboard.SetText(text);
        Say(T("benchCopied"));
    }
}
}
