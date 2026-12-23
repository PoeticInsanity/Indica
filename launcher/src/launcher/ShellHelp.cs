// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal const int StopDays = 14, StopsShown = 4;
    const double StopSpread = 3;
    static readonly string[][] HelpGuides = { new[]{ "docsTroubleshooting","troubleshooting" }, new[]{ "guideSettings","settings" }, new[]{ "guideMenu","f10-menu" },
        new[]{ "guideBench","benchmark" }, new[]{ "guideMods","mods" }, new[]{ "guideCli","cli" } };

    internal sealed class PastStop { internal Crash Crash; internal DateTime At; }
    internal List<PastStop> demoStops;

    FrameworkElement HelpPage() {
        var body = new StackPanel();
        var stops = LastStops();
        var first = Panes(body);
        ChecksPane(first);
        if (stops.Count > 0) StopsPane(first,stops); else GuidesPane(first);
        var second = Panes(body);
        if (stops.Count > 0) GuidesPane(second);
        LogsPane(second);
        KeysPane(stops.Count > 0 ? (Panel)body : second,stops.Count > 0);
        return PageView("help",T("navHelp"),body,Btn(T("reportIssue"),delegate { ShowReport(null,true); },"Primary",Icons.Of("flag")));
    }

    void ChecksPane(Panel parent) {
        var g = CheckedGame;
        var body = Pane(parent,g == null ? T("section_pc") : T("helpChecks",g.Title));
        var rows = new StackPanel();
        body.Children.Add(rows);
        Action fill = delegate { ChecksList(rows,g); };
        fill();
        WhileShown(rows,delegate { ChecksChanged += fill; },delegate { ChecksChanged -= fill; });
        var again = RowButton(T("helpCheckAgain"),CheckAgain,"Button","refresh-cw");
        Action<RepairState> busy = s => { again.IsEnabled = !working && !s.Busy; };
        busy(repairs); WhilePlaying(again);
        WhileShown(again,delegate { if (!playing) RepairChanged += busy; },delegate { RepairChanged -= busy; });
        body.Children.Add(new Flow(new UIElement[]{ again, PaneLink(T("helpAllFacts"),delegate { section = "pc"; Go("settings"); }) }) { Margin = new Thickness(0,10,0,0), Gap = 16 });
    }
    void ChecksList(Panel rows,GameEntry g) {
        rows.Children.Clear();
        if (hardware == null) { rows.Children.Add(Detecting()); return; }
        Grid.SetIsSharedSizeScope(rows,true);
        var all = ChecksOf(g);
        var asking = Asking(all);
        foreach (var c in asking) CheckEntry(rows,c,g).Host.Margin = new Thickness(-16,0,-10,6);
        foreach (var c in all.Where(c => c.Group == CheckGroup.Game && !asking.Contains(c))) rows.Children.Add(CheckLine(CheckTone(c.State),c.Label,c.Value));
    }
    void CheckAgain() {
        if (demo) return;
        DetectHardware(true);
        CheckFiles();
    }

    internal static Crash ReadStop(string path) {
        try {
            var crash = new Crash { ReportPath = path, Code = 1 };
            using (var reader = new StreamReader(new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.ReadWrite | FileShare.Delete),Encoding.UTF8)) ReadReport(crash,reader);
            crash.EngineCode = crash.ReportCode;
            crash.FindRule();
            return crash;
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return null; }
    }
    internal List<PastStop> LastStops() {
        if (demo) return demoStops ?? new List<PastStop>();
        var found = new List<PastStop>();
        var since = Now.AddDays(-StopDays);
        try {
            if (Directory.Exists(home))
                foreach (var file in new DirectoryInfo(home).GetFiles("crash-*.txt").Where(f => f.LastWriteTimeUtc >= since).OrderByDescending(f => f.LastWriteTimeUtc).Take(3 * StopsShown)) {
                    var crash = ReadStop(file.FullName);
                    if (crash != null) CrashLog.Complete(crash,prefs.ActiveData);
                    if (crash != null) found.Add(new PastStop { Crash = crash, At = crash.ReportTime ?? file.LastWriteTimeUtc });
                }
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        foreach (var g in prefs.library.GroupBy(TitleFolder,StringComparer.OrdinalIgnoreCase).Select(same => same.First()))
            foreach (var s in SessionHistory.Read(TitleFolder(g))) {
                var at = s.Started.Value.AddSeconds(s.seconds);
                if (!s.Crashed || at < since) continue;
                var stop = found.Where(f => f.Crash.Game == null && Math.Abs((f.At - at).TotalMinutes) < StopSpread).OrderBy(f => Math.Abs((f.At - at).TotalSeconds)).FirstOrDefault();
                if (stop == null) { stop = new PastStop { Crash = new Crash(), At = at }; found.Add(stop); }
                stop.Crash.Game = g; stop.Crash.Started = s.Started.Value; stop.Crash.Duration = TimeSpan.FromSeconds(s.seconds); stop.Crash.EngineCode = s.code;
            }
        var last = found.OrderByDescending(f => f.At).Take(StopsShown).ToList();
        foreach (var stop in last) stop.Crash.Log = LogOf(stop);
        return last;
    }
    string LogOf(PastStop stop) {
        var from = stop.Crash.Started == default(DateTime) ? stop.At.AddMinutes(-StopSpread) : stop.Crash.Started;
        try {
            foreach (string name in new[]{ "session.log","session-previous.log" }) {
                string path = Path.Combine(home,name);
                var at = File.GetLastWriteTimeUtc(path);
                if (at >= from && at <= stop.At.AddMinutes(StopSpread)) return path;
            }
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        return "";
    }
    void StopsPane(Panel parent,List<PastStop> stops) {
        var body = Pane(parent,T("helpStops"));
        bool named = prefs.library.Count > 1;
        foreach (var s in stops) {
            var stop = s;
            string when = locale.RunDate(stop.At,Now.ToLocalTime());
            if (stop.Crash.Duration > TimeSpan.Zero) when = T("helpStopAfter",when,Duration(stop.Crash.Duration.TotalSeconds));
            if (named && stop.Crash.Game != null) when += "\n" + stop.Crash.Game.Title;
            bool whole = stop.Crash.Game != null;
            PressRow(body,StopWords.Of(stop.Crash,null,locale).Title,when,whole || stop.Crash.ReportPath != null ? (Action)delegate { if (whole) ShowReport(stop.Crash); else OpenGuide(stop.Crash.ReportPath); } : null);
        }
    }

    void GuidesPane(Panel parent) {
        var body = Pane(parent,T("helpGuides"));
        foreach (var guide in HelpGuides) {
            string path = guide[1] == "mods" ? (demo ? Path.Combine("docs","mods.md") : Mods.Guide(locale.Code)) : GuidePath(guide[1]);
            if (path == null) continue;
            var row = PressRow(body,T(guide[0]),null,delegate { OpenGuide(path); });
            row.ToolTip = Path.GetFileName(path);
        }
    }
    void LogsPane(Panel parent) {
        var body = Pane(parent,T("helpLogs"));
        Action<string,string,Button> row = (label,note,button) => { Entry(body,label,button,note).Host.Margin = new Thickness(-16,0,-10,0); };
        row(T("helpLogsFolder"),null,RowButton(T("open"),OpenLogs));
        row(T("helpSummary"),T("helpSummaryHint"),RowButton(T("journalCopy"),CopySummary));
        if (Diagnostics.Enabled) row(T("diagnostics"),T("reportNothingSent"),RowButton(T("export"),delegate { ShowReport(null); }));
    }
    void KeysPane(Panel parent,bool wide) {
        var body = Pane(parent,T("helpKeys"),new Flow(new UIElement[]{ PaneLink(T("tourReplay"),delegate { StartTour(0); },null), KeyCap("F1") }) { Middle = true, Gap = 14 });
        var keys = new[]{ new[]{ WithCtrl("K"),T("keySearch") }, new[]{ WithCtrl("F"),T("keySearchSettings") }, new[]{ WithCtrl("O"),T("addGames") }, new[]{ WithCtrl(T("keyEnter")),T("keyPlay") },
            new[]{ WithCtrl("1 2 3 4"),T("keyPages") }, new[]{ WithCtrl("Tab"),T("keySections") }, new[]{ T("keyEscape"),T("keyBack") } };
        var columns = new PaneRow { Gap = 32, Least = 280 };
        body.Children.Add(columns);
        int each = wide ? (keys.Length + 1) / 2 : keys.Length;
        for (int i = 0; i < keys.Length; i++) {
            if (i % each == 0) columns.Children.Add(new StackPanel());
            var row = new DockPanel { MinHeight = 32 };
            var key = KeyCap(keys[i][0]); DockPanel.SetDock(key,Dock.Right); key.Margin = new Thickness(14,0,0,0); row.Children.Add(key);
            var said = Words(keys[i][1],13.5,18,P("Ink"),400,true); said.VerticalAlignment = VerticalAlignment.Center; row.Children.Add(said);
            AutomationProperties.SetName(row,keys[i][1] + ", " + keys[i][0]);
            ((Panel)columns.Children[i / each]).Children.Add(row);
        }
        var pad = Words(T("keyPad"),13,19,P("Muted"),400,true); pad.Margin = new Thickness(0,8,0,0);
        body.Children.Add(pad);
    }

    Button PressRow(Panel list,string label,string note,Action act) {
        var row = new DockPanel { MinHeight = 38, Margin = new Thickness(12,0,8,0) };
        if (act != null) { var arrow = Icons.Draw("chevron-right",16,P("Muted")); arrow.Margin = new Thickness(12,0,0,0); arrow.VerticalAlignment = VerticalAlignment.Center; DockPanel.SetDock(arrow,Dock.Right); row.Children.Add(arrow); }
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0,note == null ? 0 : 6,0,note == null ? 0 : 6) };
        words.Children.Add(Words(label,14,19,P("Ink"),500,true));
        if (note != null) words.Children.Add(Words(note,12.5,17,P("Faint"),400,true));
        row.Children.Add(words);
        var button = new Button { Style = S("TableRow"), Content = row, HorizontalContentAlignment = HorizontalAlignment.Stretch, Margin = new Thickness(-12,0,-12,0), IsHitTestVisible = act != null, Focusable = act != null };
        AutomationProperties.SetName(button,note == null ? label : label + ", " + note);
        if (act != null) button.Click += delegate { Guard(act); };
        list.Children.Add(button);
        return button;
    }
}
}
