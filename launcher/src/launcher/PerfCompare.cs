// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    const double PaceNoise = 3;

    const int RunsToPick = 60;

    static bool SameZones(BenchRecord a,BenchRecord b) { return (a.Route ?? Benchmark.BuiltinRoute) == (b.Route ?? Benchmark.BuiltinRoute) && a.Setting("zones") == b.Setting("zones"); }
    static BenchRecord Before(List<BenchRecord> all,BenchRecord run) {
        return run == null ? null : BenchHistory.Comparable(all,run).FirstOrDefault() ?? BenchHistory.LastComplete(all.Where(r => SameZones(r,run)).ToList(),run) ?? BenchHistory.LastComplete(all,run)
            ?? all.FirstOrDefault(r => r.Complete && !SameFolder(r.Folder,run.Folder));
    }
    Button RunPicker(string letter,BenchRecord r,BenchRecord other,List<BenchRecord> done,HashSet<string> varied,Action<BenchRecord> chosen) {
        Button pick = null;
        pick = Picker(letter + "   " + When(r.At),SetupWords(r,varied),delegate {
            OpenMenu(pick,false,done.Take(RunsToPick).Select(one => new MenuEntry(null,When(one.At),delegate { chosen(one); }) { Line = SetupWords(one,varied), Keys = Rate(one.Rendered.Fps),
                On = SameFolder(one.Folder,r.Folder), Off = SameFolder(one.Folder,other.Folder) ? T("perfOtherSide") : null }).ToArray());
        });
        return pick;
    }

    void CompareView(StackPanel body,GameEntry g,string left,string right) {
        if (perfTrail.Count > 0) body.Children.Add(ViewHead(T("perfView_compare"),PerfBack));
        if (perfRuns == null) return;
        var done = perfRuns.Where(r => r.Complete).OrderByDescending(r => r.At).ToList();
        var b = RunAt(right) ?? done.FirstOrDefault(r => !SameFolder(r.Folder,left));
        var a = RunAt(left) ?? Before(perfRuns,b);
        if (a == null || b == null) { body.Children.Add(Nothing(T("perfTwoRuns"),null,BenchButton(g))); return; }
        var varied = Varied(done);
        var pickers = new PaneRow { Least = 260, Margin = new Thickness(0,0,0,20) };
        pickers.Children.Add(RunPicker("A",a,b,done,varied,r => PerfStay(r.Folder,b.Folder)));
        pickers.Children.Add(RunPicker("B",b,a,done,varied,r => PerfStay(a.Folder,r.Folder)));
        body.Children.Add(pickers);
        var rest = new StackPanel { MinHeight = 420 };
        body.Children.Add(rest);
        Behind(() => new[]{ PacingOf(a), PacingOf(b) },pace => {
            rest.Children.Add(ComparedTable(a,b,pace));
            ComparedShots(rest,a,b,RouteFor(b));
        });
    }
    BenchPacing PacingOf(BenchRecord r) { return !r.Paced ? null : demo ? DemoPacing(r) : BenchPacing.Of(r.Folder); }

    FrameworkElement ComparedTable(BenchRecord a,BenchRecord b,BenchPacing[] pace) {
        double side = perfWide ? 190 : 150, noise = NoiseOf(a,b);
        var table = Table(new KitColumn(""),new KitColumn("A",side) { Figures = true },new KitColumn("B",side) { Figures = true },FigureColumn(T("benchChangeHead"),104));
        bool near = false, level = SameZones(a,b);
        Func<string,TextBlock> named = name => Words(name,13.5,18,P("Ink"),400,true);
        Action<object[],string> still = (cells,said) => {
            var row = table.Add(cells);
            row.Host.Style = S("Plain"); row.Host.IsTabStop = false;
            AutomationProperties.SetName(row.Host,said);
        };
        Action<string,double?,double?,Func<double,string>,bool> figure = (name,x,y,words,less) => {
            if (!x.HasValue && !y.HasValue) return;
            string one = x.HasValue ? words(x.Value) : "", two = y.HasValue ? words(y.Value) : "";
            double? change = level && x > 0 && y.HasValue && one != two ? (double?)BenchHistory.Change(x.Value,y.Value) : null;
            if (change.HasValue && Math.Abs(change.Value) < noise) near = true;
            still(new object[]{ named(name), one, two, ChangeCell(change,noise,less) },String.Join(Comma,new[]{ name, "A " + one, "B " + two, change.HasValue ? Signed(change.Value) : "" }.Where(s => s.Length > 2)));
        };
        Func<double,string> rate = v => Rate(v);
        BenchFigures left = a.Rendered, right = b.Rendered;
        figure(T("perfRendered"),left.Fps,right.Fps,rate,false);
        if (ShowsFlow(new[]{ a, b })) still(new object[]{ named(T("perfFlowHead")), FlowRate(a.Flow), FlowRate(b.Flow) },T("perfFlowHead") + ", A " + FlowRate(a.Flow) + ", B " + FlowRate(b.Flow));
        if (a.Generating || b.Generating) figure(T("perfDisplayed"),a.Generating ? a.Displayed : left.Fps,b.Generating ? b.Displayed : right.Fps,rate,false);
        if (pace[0] != null || pace[1] != null) {
            Func<BenchPacing,TextBlock> cell = p => { var t = Words(p == null ? "" : T("percent",p.Percent),13,18,P(p == null || p.Even ? "Ink" : "Amber")); t.FontFamily = Mono; if (p != null) t.ToolTip = PaceTip(p); return t; };
            double? points = !level || pace.Any(p => p == null) || pace[0].Percent == pace[1].Percent ? null : (double?)(pace[1].Percent - pace[0].Percent);
            string by = points.HasValue ? T("perfPoints",points.Value.ToString("+0;-0",locale.Culture)) : null;
            still(new object[]{ named(T("perfPacing")), cell(pace[0]), cell(pace[1]), ChangeCell(points,PaceNoise,false,by) },
                String.Join(Comma,new[]{ T("perfPacing") }.Concat(pace.Select((p,i) => p == null ? null : (i == 0 ? "A " : "B ") + T("percent",p.Percent))).Concat(new[]{ by }).Where(s => s != null)));
        }
        figure(T("benchLow1"),left.Low1,right.Low1,rate,false);
        figure(T("perfLow01Name"),left.Low01,right.Low01,rate,false);
        if (left.Over100.HasValue && right.Over100.HasValue && left.Over100.Value + right.Over100.Value > 0) still(new object[]{ named(T("perfSlow")), Whole(left.Over100.Value), Whole(right.Over100.Value) },T("perfSlow") + ", A " + left.Over100 + ", B " + right.Over100);
        figure(T("perfLongestName"),left.Worst,right.Worst,Ms,true);

        var apart = DifferingSettings(a,b);
        bool noted = (a.Note ?? "") != (b.Note ?? "");
        if (apart.Count > 0 || noted) {
            table.Group(T("perfDiffering"));
            Action<string,string,string> differs = (name,one,two) => {
                Func<string,TextBlock> cell = value => { var t = Words(value ?? "",13.5,18,P("Ink"),400,true); t.TextAlignment = TextAlignment.Right; return t; };
                still(new object[]{ named(name), cell(one), cell(two) },name + ", A " + one + ", B " + two);
            };
            string latency = OursWaited(a) ? LatencyName(b) ?? LatencyName(a) : LatencyName(a) ?? LatencyName(b);
            foreach (string key in apart) differs(key == "reflex" ? latency : SettingName(key),SettingWords(a,key),SettingWords(b,key));
            if (noted) differs(T("benchRunNote"),a.Note,b.Note);
        }
        var shared = (a.Route ?? Benchmark.BuiltinRoute) != (b.Route ?? Benchmark.BuiltinRoute) ? new List<int>()
            : Enumerable.Range(0,Math.Min(left.Zones.Length,right.Zones.Length)).Where(i => left.Zones[i].HasValue && right.Zones[i].HasValue).ToList();
        if (shared.Count > (level ? 1 : 0)) {
            level = true;
            table.Group(T("perfByZone"));
            var route = RouteFor(b);
            foreach (int i in shared) figure(ZoneName(route,i + 1),left.Zones[i],right.Zones[i],rate,false);
        }
        var stack = new StackPanel();
        if (a.Flow.HasValue != b.Flow.HasValue && FlowShown) stack.Children.Add(Warning(T("perfFlowOne",a.Flow.HasValue ? "A" : "B")));
        stack.Children.Add(table.View);
        string settings = !BenchHistory.Told(a,b) ? T("perfSettingsUnknown") : apart.Count == 0 ? T("perfNothingDiffers") : null;
        if (near || settings != null) {
            var foot = Words((settings ?? "") + (settings != null && near ? Period : "") + (near ? NoiseWords(noise) : ""),13,20,P("Faint"),400,true); foot.Margin = new Thickness(12,10,0,0);
            stack.Children.Add(foot);
        }
        return stack;
    }
    string TallyWords(BenchRecord a,BenchRecord b) {
        var tally = BlindVotes.Between(a,b);
        return tally.All == 0 ? null : T("perfTally",tally.A,tally.B,tally.None);
    }
}
}
