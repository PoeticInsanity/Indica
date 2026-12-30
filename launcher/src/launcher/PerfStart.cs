// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Threading;

namespace Coroq {
internal sealed partial class Shell {
    const double StartWidth = 600, NextGraceSeconds = 10;
    static readonly string[] BenchModes = { null, "gpu", "cpu" };

    sealed class NextRun { internal GameEntry Game; internal string Console; internal Action Run; internal DateTime? Idle; internal DispatcherTimer Watch; }
    NextRun nextRun;

    void StartBenchmark(GameEntry g) {
        if (!demo && (working || !Benchmark.Available || !Benchmark.Supports(g))) return;
        AskBenchmark(g);
    }
    void AskBenchmark(GameEntry g,int zone = 0) {
        var offered = OfferedRoutes();
        var route = offered[0];
        bool picked = false;
        if (zone > route.Zones.Length) zone = 0;
        var sheet = OpenSheet(T("benchRun"),offered.Count > 1 ? null : BenchBy(route),StartWidth);
        sheet.Body.Children.Add(new SideRow(PoweredBy(true),DocsButton("benchmark")) { Margin = new Thickness(0,-6,-12,0) });
        var rows = new StackPanel { Margin = new Thickness(-16,6,-10,0) };
        sheet.Body.Children.Add(rows);
        TopLayer.First = () => FirstIn(rows,sheet);
        var length = Words("",14,20,P("Ink"),500);
        var timing = demo ? new Benchmark.Timing() : BenchHistory.Timing(perfRuns ?? BenchHistory.Load(Benchmark.Runs(home)));
        Action measure = delegate {
            length.Text = T("perfAbout",Math.Max(1,(int)Math.Round(Benchmark.Estimate(Benchmark.WindowPlan(BenchWarm,BenchRunCount,route,zone),timing,route) / 60)));
        };
        Action<RowView,string> note = (row,words) => { row.Note.Text = words ?? ""; row.Note.Visibility = String.IsNullOrEmpty(words) ? Visibility.Collapsed : Visibility.Visible; };

        var zones = new Decorator();
        Action drawZones = delegate {
            var names = new List<string> { T("benchZoneAll") };
            for (int z = 1; z <= route.Zones.Length; z++) names.Add(z.ToString(CultureInfo.InvariantCulture) + "   " + ZoneName(route,z));
            zones.Child = Dropdown(T("benchCfgZones"),names.ToArray(),zone,i => { zone = i; measure(); });
        };
        if (offered.Count > 1) {
            RowView of = null;
            of = Entry(rows,T("benchRouteChoice"),Dropdown(T("benchRouteChoice"),offered.Select((r,i) => RouteLabel(r,i)).ToArray(),0,i => {
                route = offered[i]; picked = true; zone = 0;
                note(of,BenchBy(route)); drawZones(); measure();
            }),BenchBy(route));
        }
        if (Benchmark.ZonePicker) { drawZones(); Entry(rows,T("benchCfgZones"),zones); }
        int mode = Math.Max(0,Array.IndexOf(BenchModes,BenchStandard.Valid(prefs.benchStandard) ? prefs.benchStandard : null));
        Func<int,string> said = i => i == 0 ? null : T("benchModeHint_" + BenchModes[i]) + (BenchStandard.FromDefaults() ? "\n" + T("benchModeRest") : "");
        RowView settings = null;
        settings = Entry(rows,T("benchModeHead"),Segmented(T("benchModeHead"),BenchModes.Select(m => T("benchMode_" + (m ?? "player"))).ToArray(),mode,i => {
            prefs.benchStandard = BenchModes[i]; if (!demo) Persist();
            note(settings,said(i));
        }),said(mode));
        Entry(rows,T("benchRuns"),Segmented(T("benchRuns"),Benchmark.RunChoices.Select(n => n.ToString(locale.Culture)).ToArray(),Array.IndexOf(Benchmark.RunChoices,BenchRunCount),
            i => { prefs.benchRuns = Benchmark.RunChoices[i]; if (!demo) Persist(); measure(); }));
        Entry(rows,T("benchWarm"),Switch(T("benchWarm"),BenchWarm,true,on => { prefs.benchWarm = on ? "on" : null; if (!demo) Persist(); measure(); }),T("benchWarmHint"));
        Entry(rows,T("benchPure"),Switch(T("benchPure"),prefs.benchPure,true,on => { prefs.benchPure = on; if (!demo) Persist(); }),T("benchPureHint"));
        NoteEntry(rows);
        measure();
        if (demo ? prefs.mods.Count > 0 : prefs.scriptHooks.Count > 0 || prefs.mods.Count > 0) {
            var aside = Words(T("benchHooksAside"),13,19,P("Muted"),400,true); aside.Margin = new Thickness(0,8,0,0); sheet.Body.Children.Add(aside);
        }
        if (!demo) {
            var busy = new StackPanel(); sheet.Body.Children.Add(busy);
            Task.Run(() => BenchProbe.BusyNow(1500)).ContinueWith(t => {
                if (t.Status != TaskStatus.RanToCompletion || !t.Result.HasValue || t.Result.Value <= Benchmark.BackgroundLimit || !sheet.Open) return;
                var line = (FrameworkElement)Warning(T("benchBusy",t.Result.Value.ToString("0",locale.Culture))); line.Margin = new Thickness(0,14,0,0); busy.Children.Add(line);
            },TaskScheduler.FromCurrentSynchronizationContext());
        }
        sheet.Foot(Btn(T("cancel"),delegate { sheet.Close(); },"Ghost"),
            Btn(T("benchStart"),delegate { sheet.Close(); WhenPrepared(g,delegate { RunBenchmark(g,zone,zone > 0 || picked ? route : null); },BenchConsole(g)); },"Primary"));
        FootLength(sheet,length);
    }
    StackPanel PoweredBy(bool linked) {
        var line = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center, Background = Brushes.Transparent, ToolTip = T("benchCredit") };
        var mark = BenchEmblem.Draw(16); mark.Margin = new Thickness(0,0,7,0);
        var said = Words(T("benchPowered") + (linked ? "" : " " + ProductNames.BenchTool),12.5,17,P("Faint")); said.VerticalAlignment = VerticalAlignment.Center;
        line.Children.Add(mark); line.Children.Add(said);
        if (!linked) return line;
        var page = TextLink(ProductNames.BenchTool,delegate { Open(ProductNames.BenchToolPage); });
        page.FontSize = 12.5; page.Padding = new Thickness(4,0,4,0);
        AutomationProperties.SetName(page,T("open") + ", " + ProductNames.BenchTool);
        line.Children.Add(page);
        return line;
    }
    void FootLength(Sheet sheet,TextBlock length) {
        length.VerticalAlignment = VerticalAlignment.Center; length.Margin = new Thickness(0,0,8,0);
        sheet.Actions.Children.Insert(0,length);
    }
    void NoteEntry(Panel rows) {
        var field = NoteField(runNoteDraft); field.MinWidth = 300;
        field.TextChanged += delegate { runNoteDraft = field.Text; };
        Entry(rows,T("benchRunNote"),field);
    }
    TextBox NoteField(string text) {
        var field = new TextBox { Style = S("FieldStyle"), Tag = T("benchRunNoteHint"), Text = text ?? "", MaxLength = RunNote.Most };
        AutomationProperties.SetName(field,T("benchRunNote"));
        return field;
    }
    void RunNoteBox(Panel body,string folder,double top = 0) {
        string kept = folder != null ? RunNote.Read(folder) ?? "" : "";
        var field = NoteField(kept);
        field.AcceptsReturn = true; field.TextWrapping = TextWrapping.Wrap; field.MinHeight = 44; field.MaxHeight = 120;
        field.VerticalContentAlignment = VerticalAlignment.Top; field.VerticalScrollBarVisibility = ScrollBarVisibility.Auto;
        var name = Words(T("benchRunNote"),14.5,20,P("Ink"),500); var said = Words("",13,20,P("Faint")); said.Margin = new Thickness(12,0,0,0);
        var head = new DockPanel { Margin = new Thickness(0,top,0,8), LastChildFill = false }; head.Children.Add(name); head.Children.Add(said);
        body.Children.Add(head); body.Children.Add(field);
        if (folder == null) return;
        var wait = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(700) };
        Action save = delegate {
            wait.Stop();
            string now = RunNote.Bound(field.Text);
            if (now == kept) return;
            try {
                RunNote.Write(folder,now); kept = now; said.Text = T("benchRunNoteSaved"); said.Foreground = P("Faint");
                foreach (var r in (perfRuns ?? new List<BenchRecord>()).Where(r => SameFolder(RunNote.Home(r.Folder),folder))) r.Note = now.Length == 0 ? null : now;
            } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; said.Text = locale.Error(e); said.Foreground = P("Danger"); }
        };
        wait.Tick += delegate { Guard(save); };
        field.TextChanged += delegate { said.Text = ""; wait.Stop(); wait.Start(); };
        field.LostKeyboardFocus += delegate { Guard(save); };
        field.Unloaded += delegate { Guard(save); };
    }
    void KeepRunNote(string folder,string text) {
        try { RunNote.Write(folder,text); }
        catch (Exception e) {
            if (!Diagnostics.Unavailable(e)) throw;
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Benchmark run: its note not kept (" + e.GetType().Name + ")");
        }
    }

    void WhenPrepared(GameEntry g,Action run,string console = null) {
        DropNextRun();
        if (!PrepIncompleteOn(g,console,AllowEssential)) run();
        else if (console == null || console == g.console || !ShaderPrep.PerConsole) AskPrepared(g,run);
        else AskOtherConsole(console,run);
    }
    void AskOtherConsole(string console,Action run) {
        var sheet = OpenSheet(T("benchPrepIncomplete"),Follow(T("benchPrepOther",ConsoleName(console)),T("perfGate")),Math.Max(500,FootWidth(T("cancel"),T("benchPrepAnyway"))));
        sheet.Foot(Btn(T("cancel"),delegate { sheet.Close(); },"Ghost"),Btn(T("benchPrepAnyway"),delegate { sheet.Close(); run(); },"Button"));
    }
    Sheet AskPrepared(GameEntry g,Action run) {
        string time = PrepLeftTime(g);
        var sheet = OpenSheet(T("benchPrepIncomplete"),Follow(time == null ? "" : Cap(T("perfGateTime",time)),T("perfGate")),Math.Max(500,FootWidth(T("cancel"),T("benchPrepAnyway"),T("benchPrepFinish"))));
        sheet.Foot(Btn(T("cancel"),delegate { sheet.Close(); },"Ghost"),Btn(T("benchPrepAnyway"),delegate { sheet.Close(); run(); },"Button"),
            Btn(T("benchPrepFinish"),delegate { sheet.Close(); RunAfterPreparation(g,run); },"Primary"));
        return sheet;
    }
    void RunAfterPreparation(GameEntry g,Action run) {
        nextRun = new NextRun { Game = g, Console = g.console, Run = run, Watch = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) } };
        nextRun.Watch.Tick += delegate { Guard(NextRunTick); };
        if (!demo) nextRun.Watch.Start();
        FinishPrepFirst(g);
    }
    void DropNextRun() {
        if (nextRun == null) return;
        nextRun.Watch.Stop(); nextRun = null;
    }
    void NextRunTick() {
        var next = nextRun;
        if (next == null) return;
        var g = next.Game;
        if (playing || !prefs.library.Contains(g)) { DropNextRun(); PerfDraw(); return; }
        if (warmGame == g || warmQueue.Contains(g) || working) { next.Idle = null; return; }
        if (!PrepIncompleteOn(g,next.Console,AllowEssential)) { DropNextRun(); next.Run(); return; }
        if (!next.Idle.HasValue) next.Idle = DateTime.UtcNow;
        if ((DateTime.UtcNow - next.Idle.Value).TotalSeconds < NextGraceSeconds) return;
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Benchmark: the preparation of " + g.Title + " stopped before its end, the run that waited for it is not started");
        DropNextRun(); PerfDraw();
    }
}
}
