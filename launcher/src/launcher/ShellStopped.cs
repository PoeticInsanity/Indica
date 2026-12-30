// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    static readonly TimeSpan EarlyStop = TimeSpan.FromMinutes(2);
    const int LogLines = 40;
    void BuildStopped(Crash crash) {
        if (!demo) crash.LookForFault();
        bool fallback = crash.MfgFallback != null || crash.RouteFallback != null || crash.Fsr4Fallback != null || crash.MfgGivenUp != null;
        bool open = crash.Rule == null || (crash.Engine == null && crash.Rule.Steps.Contains("crashStepDriver"));
        var found = crash.Duration < EarlyStop && !fallback && open ?
            StartObstacle.Behind(StopWords.Cause(crash.Summary),crash.Unsupported,StartChecks(),CheckedCache,SystemDrive,EngineCheckedAt()) : null;
        var said = StopWords.Of(crash,found,locale);
        Sheet sheet = null;
        Action report = delegate { sheet.Close(); ReportStop(crash); };
        var fix = found == null || found.Action == StartObstacle.Act.Report ? null : DiagnosisAction(found,StartObstacle.Words(found,locale,at => "").Action,report);
        bool never = crash.Unsupported && fix == null;
        sheet = OpenSheet(T(never ? "unsupportedTitle" : "crashTitle"),
            never || crash.Game == null ? null : T("crashSummary",crash.Game.Title,Duration(crash.Duration.TotalSeconds)),560);

        var lead = Words(said.Title,15.5,22,P("Ink"),600,true); lead.Margin = new Thickness(0,20,0,0); sheet.Body.Children.Add(lead);
        StopLine(sheet.Body,said.Why,"Muted",4);
        if (crash.NoteKey != null) StopLine(sheet.Body,T(crash.NoteKey),"Muted",4);
        if (crash.Rule != null) {
            StopLine(sheet.Body,T(crash.Rule.Cause,crash.Rule.Subject ?? ""),"Muted",4);
            foreach (string step in crash.Rule.Steps) StopLine(sheet.Body,T(step),"Ink",8);
        }
        foreach (string hint in crash.Hints) {
            var memory = hint == "pagefile" ? CommitRow(CommitAdvice.SessionBytes) : null;
            if (hint != "pagefile" || CommitAdvice.Warns(memory))
                StopLine(sheet.Body,memory == null ? T("crashHint_" + hint) : memory.ByWindows ? memory.Advice : CommitAdvice.Hint(locale),"Ink",12);
        }
        if (!never && Requirements.OldMicrocode(hardware) && (crash.Rule == null || crash.Rule.Steps.Contains("crashStepDriver") || crash.Rule.Steps.Contains("crashStepHardware")))
            StopLine(sheet.Body,T("adviceMicrocode",Requirements.MicrocodeName(hardware)),"Ink",12);
        if (crash.MfgFallback != null && (demo || crash.Game == null || crash.Game.mfgFallback != null))
            sheet.Body.Children.Add(MfgFallbackNote(crash));
        if (crash.RouteFallback != null && (demo || crash.Game == null || crash.Game.routeFallback != null))
            sheet.Body.Children.Add(RouteFallbackNote(crash));
        if (crash.Fsr4Fallback != null && (demo || crash.Game == null || crash.Game.fsr4Fallback != null))
            sheet.Body.Children.Add(Fsr4FallbackNote(crash));
        if (crash.MfgGivenUp != null) sheet.Body.Children.Add(MfgGivenUpNote(crash));
        if (!crash.Unsupported && (demo || (Product.Enabled("COROQ_SAVE_HISTORY") && Product.Enabled("COROQ_SAVE_SNAPSHOTS")))) StopLine(sheet.Body,T("crashSaves"),"Muted",12);

        Button play = null;
        if (CrashRules.WithoutModsFirst(crash.ModsLoaded,crash.Unsupported,crash.Game != null)) play = Btn(T("playWithoutMods"),delegate { sheet.Close(); PlayAgain(delegate { PlayWithoutMods(crash.Game); }); },"Primary");
        else if (!crash.Unsupported && crash.Game != null) play = Btn(T("relaunch"),delegate { sheet.Close(); if (!demo) PlayAgain(delegate { Launch(crash.Game); }); },"Primary");
        if (fix != null) { fix.Style = S("Primary"); if (play != null) play.Style = S("Button"); }
        var tell = Btn(T("reportIssue"),report,fix == null && play == null ? "Primary" : "Button");
        bool full = fix != null && play != null;
        StopDetails(sheet.Body,crash,report,full ? tell : null);
        sheet.Foot(Btn(T("close"),sheet.Close,"Ghost"),full ? play : tell,fix ?? play);
        TopLayer.First = () => sheet.Enter;
    }
    void StopLine(Panel body,string text,string ink,double above) {
        if (String.IsNullOrEmpty(text)) return;
        var line = Words(text,14,21,P(ink),400,true); line.Margin = new Thickness(0,above,0,0); body.Children.Add(line);
    }
    FrameworkElement MfgFallbackNote(Crash crash) {
        return FallbackNote(null,T(MfgFallbackKey(crash.MfgFallback)),"mfgReactivated",delegate { MfgReactivate(crash.Game); crash.MfgFallback = null; });
    }
    FrameworkElement RouteFallbackNote(Crash crash) {
        return FallbackNote(M(DlssFgRtx2030.MenuKey),T(RouteFallbackKey(crash.RouteFallback)),"dlssFg2030Reactivated",delegate { RouteReactivate(crash.Game); crash.RouteFallback = null; });
    }
    FrameworkElement FallbackNote(string name,string text,string done,Action back) {
        var note = new StackPanel { Margin = new Thickness(0,12,0,0) };
        if (name != null) note.Children.Add(Words(name,14,21,P("Ink"),600,true));
        var line = Words(text,14,21,P("Ink"),400,true); note.Children.Add(line);
        if (back == null) return note;
        Button again = null;
        again = Small(Btn(T("mfgReactivate"),delegate { back(); line.Text = T(done); again.IsEnabled = false; },"Button"));
        again.HorizontalAlignment = HorizontalAlignment.Left; again.Margin = new Thickness(0,10,0,0); note.Children.Add(again);
        return note;
    }
    void StopDetails(Panel body,Crash crash,Action report,Button tell) {
        var fold = Fold(body,T("details"),prefs.expandSections,null);
        ((FrameworkElement)body.Children[body.Children.Count - 1]).Margin = new Thickness(-RowReach,16,-RowReach,0);
        var facts = new StackPanel { Margin = new Thickness(0,0,0,10) }; fold.Children.Add(facts);
        Action<string> fact = text => facts.Children.Add(Words(text,13,19,P("Muted"),400,true));
        fact(T("crashCopyCode",crash.Status));
        if (crash.Named != null && crash.Named.Module != null) fact(T(crash.Named.Code == CrashRules.Heap ? "crashDamageModule" : "crashFaultModule",crash.Named.Line));
        if (crash.Explained != null) fact(T("crashReportSummary",crash.Explained));
        fact(crash.ReportPath == null ? T("crashNoReport") : T("crashReportAt",Product.Shown(crash.ReportPath)));
        var tail = LogTail(crash,LogLines);
        var log = new TextBox { Text = tail.Length == 0 ? T("crashNoLog") : String.Join("\n",tail), IsReadOnly = true, BorderThickness = new Thickness(0), Background = Brushes.Transparent, Foreground = P("Ink"),
            FontFamily = Mono, FontSize = 11.5, TextWrapping = TextWrapping.Wrap, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, VerticalScrollBarVisibility = ScrollBarVisibility.Auto, MaxHeight = 190 };
        log.SizeChanged += delegate { log.ScrollToEnd(); };
        AutomationProperties.SetName(log,T("crashLog"));
        fold.Children.Add(new Border { CornerRadius = Theme.Round("field"), Background = P("Field"), Padding = new Thickness(12,10,12,10), Child = log });
        var checks = new StackPanel();
        reportDiagnose = DiagnoseButton(checks,report);
        var open = Btn(T("openReport"),delegate {
            if (demo || crash.ReportPath == null) return;
            using (Process.Start(new ProcessStartInfo(crash.ReportPath) { UseShellExecute = true })) {}
        },"Button");
        open.IsEnabled = demo || crash.ReportPath != null;
        var copy = Btn(T("copySummary"),delegate { Clipboard.SetText(CrashText(crash)); Say(T("summaryCopied")); },"Button");
        var folder = Btn(T("logsFolder"),delegate { Reveal(home); },"Button");
        var acts = new Flow { Margin = new Thickness(0,12,0,4) };
        foreach (var act in new[]{ tell, open, copy, folder, reportDiagnose, DocsButton("troubleshooting",T("docsTroubleshooting"),"Button") }) if (act != null) acts.Children.Add(Small(act));
        fold.Children.Add(acts);
        fold.Children.Add(checks);
    }
}
}
