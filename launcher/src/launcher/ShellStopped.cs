// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    void BuildStopped(Crash crash) {
        var shade = new Grid { Background = P("Shade") };
        var card = new Grid { Width = 720, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0,24,0,24) };
        var face = DialogFace(card,new Thickness(28,24,28,22));
        var stack = new StackPanel();
        Action close = delegate { overlay.Children.Remove(shade); };
        Action report = delegate { close(); ReportStop(crash); };

        var head = new DockPanel();
        var badge = new Border { CornerRadius = Theme.Round("icon"), Width = 44, Height = 44, Background = P("DangerSoft"), VerticalAlignment = VerticalAlignment.Top,
            Child = Glyph("\uE783",18,P("Danger")), Margin = new Thickness(0,0,16,0) };
        ((TextBlock)badge.Child).HorizontalAlignment = HorizontalAlignment.Center;
        DockPanel.SetDock(badge,Dock.Left); head.Children.Add(badge);
        var titles = new StackPanel();
        titles.Children.Add(Heading(T(crash.Unsupported ? "unsupportedTitle" : "crashTitle"),SectionTitleSize,P("Ink")));
        var subtitle = Text(crash.Unsupported ? T("unsupportedIntro") : T("crashSummary",crash.Game == null ? "" : crash.Game.Title,Duration(crash.Duration.TotalSeconds),crash.Status),14,P("Muted"));
        subtitle.Margin = new Thickness(0,5,0,0); titles.Children.Add(subtitle);
        head.Children.Add(titles);
        stack.Children.Add(head);

        var cause = new Border { CornerRadius = Theme.Round("notice"), Background = P("DangerSoft"), Padding = new Thickness(16,12,16,12), Margin = new Thickness(0,18,0,0) };
        var words = new StackPanel();
        words.Children.Add(Text(Capital(T(crash.ReasonKey,crash.Status)),14.5,P("Ink"),600));
        if (crash.Summary != null && crash.Unsupported) { var sm = Text(crash.Summary,14,P("Ink")); sm.Margin = new Thickness(0,5,0,0); words.Children.Add(sm); }
        else if (crash.Explained != null) { var sm = Text(T("crashReportSummary",crash.Explained),13,P("Muted")); sm.Margin = new Thickness(0,5,0,0); words.Children.Add(sm); }
        if (crash.NoteKey != null) { var nt = Text(T(crash.NoteKey),14,P("Ink")); nt.Margin = new Thickness(0,5,0,0); words.Children.Add(nt); }
        var rp = Text(crash.ReportPath != null ? "" : T("crashNoReport"),12,P("Faint"));
        if (crash.ReportPath != null) {
            string mark = ((char)1).ToString(), line = T("crashReportAt",mark); int at = line.IndexOf(mark,StringComparison.Ordinal);
            rp.Inlines.Add(new System.Windows.Documents.Run(line.Substring(0,at)));
            rp.Inlines.Add(new System.Windows.Documents.Run(Product.Shown(crash.ReportPath)) { FontFamily = Mono });
            rp.Inlines.Add(new System.Windows.Documents.Run(line.Substring(at + 1)));
        }
        rp.Margin = new Thickness(0,6,0,0); words.Children.Add(rp);
        cause.Child = words; stack.Children.Add(cause);
        if (!demo) crash.LookForFault();
        var fault = FaultCard(crash);
        if (fault != null) stack.Children.Add(fault);
        foreach (string said in crash.Hints) {
            if (said == "pagefile" && !CommitAdvice.Warns(CommitRow())) continue;
            stack.Children.Add(HintNote(said));
        }
        if (crash.MfgFallback != null && (demo || crash.Game == null || crash.Game.mfgFallback != null)) stack.Children.Add(MfgFallbackNote(crash));
        if (crash.RouteFallback != null && (demo || crash.Game == null || crash.Game.routeFallback != null)) stack.Children.Add(RouteFallbackNote(crash));

        var quick = new WrapPanel { Margin = new Thickness(0,14,0,0) };
        Button relaunch = null, withoutMods = null;
        if (CrashRules.WithoutModsFirst(crash.ModsLoaded,crash.Unsupported,crash.Game != null))
            withoutMods = Btn(T("relaunchWithoutMods"),delegate { close(); PlayWithoutMods(crash.Game); },"Primary",Icons.Of("puzzle"));
        if (!crash.Unsupported)
            relaunch = Btn(T("relaunch"),delegate { close(); if (crash.Game != null && !demo) Launch(crash.Game); },withoutMods != null ? "Button" : "Primary",GlyphOf(0xE768));
        var open = Btn(T("openReport"),delegate {
            if (demo || crash.ReportPath == null) return;
            Process.Start(new ProcessStartInfo(crash.ReportPath) { UseShellExecute = true });
        },crash.Unsupported ? "Primary" : "Button",GlyphOf(0xE8A5));
        open.IsEnabled = demo || crash.ReportPath != null;
        var copy = Btn(T("copySummary"),delegate { Clipboard.SetText(CrashText(crash)); Toast(T("summaryCopied"),null,"success"); },"Ghost",GlyphOf(0xE8C8));
        var folder = Btn(T("logsFolder"),delegate { Reveal(home); },"Ghost",GlyphOf(0xE838));
        var help = DocsButton("troubleshooting",T("docsTroubleshooting"));
        var diagnosis = new StackPanel();
        reportDiagnose = DiagnoseButton(diagnosis,report);
        foreach (var b in relaunch != null ? new[]{withoutMods,relaunch,reportDiagnose,open,copy,folder,help} : new[]{open,reportDiagnose,copy,folder,help}) {
            if (b == null) continue;
            b.Margin = new Thickness(0,0,10,8); b.MinHeight = 40; quick.Children.Add(b);
        }
        stack.Children.Add(quick);
        stack.Children.Add(diagnosis);
        if (!crash.Unsupported && (demo || (Product.Enabled("COROQ_SAVE_HISTORY") && Product.Enabled("COROQ_SAVE_SNAPSHOTS")))) {
            var saves = Text(T("crashSaves"),13,P("Ink")); saves.Margin = new Thickness(0,6,0,0); saves.Opacity = 0.86; stack.Children.Add(saves);
        }

        var tail = LogTail(crash,8);
        var label = Text(T("crashLog"),13,P("Muted"),600); label.Margin = new Thickness(0,18,0,6); stack.Children.Add(label);
        var box = new Border { CornerRadius = Theme.Round("panel"), Background = P("Field"), BorderBrush = P("Edge"), BorderThickness = new Thickness(1),
            Padding = new Thickness(12,10,12,10) };
        var text = new TextBox { Text = tail.Length == 0 ? T("crashNoLog") : String.Join("\n",tail), IsReadOnly = true, BorderThickness = new Thickness(0),
            Background = Brushes.Transparent, Foreground = P("Ink"), FontFamily = Mono, FontSize = 11.5, TextWrapping = TextWrapping.Wrap,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, VerticalScrollBarVisibility = ScrollBarVisibility.Disabled, MaxHeight = 190 };
        AutomationProperties.SetName(text,T("crashLog"));
        box.Child = text;
        stack.Children.Add(box);

        var buttons = new WrapPanel { Margin = new Thickness(0,16,0,0) };
        var tell = Btn(T("reportIssue"),report,"Button",Icons.Of("flag"));
        var done = Btn(T("close"),close,"Ghost");
        foreach (var b in new[]{tell,done}) { b.Margin = new Thickness(0,0,10,8); b.MinHeight = 40; buttons.Children.Add(b); }

        card.Children.Add(face);
        FitDialog(card,face,stack,buttons);
        shade.Children.Add(card);
        shade.MouseDown += (s,e) => { if (e.OriginalSource == shade) close(); };
        shade.KeyDown += (s,e) => { if (e.Key == System.Windows.Input.Key.Escape) { close(); e.Handled = true; } };
        overlay.Children.Add(shade);
        Motion.Enter(card,14);
        if (!quietJournal || IsActive) (withoutMods ?? relaunch ?? (open.IsEnabled ? open : tell)).Focus();
    }
    FrameworkElement HintNote(string hint) {
        var box = new Border { CornerRadius = Theme.Round("notice"), Background = P("AmberSoft"), Padding = new Thickness(16,12,16,12), Margin = new Thickness(0,10,0,0) };
        box.Child = Text(hint == "pagefile" ? CommitAdvice.Hint(locale) : T("crashHint_" + hint),14,P("Ink"),500);
        return box;
    }
    FrameworkElement RouteFallbackNote(Crash crash) {
        var box = new Border { CornerRadius = Theme.Round("notice"), Background = P("AmberSoft"), Padding = new Thickness(16,12,16,12), Margin = new Thickness(0,10,0,0) };
        var words = new StackPanel();
        words.Children.Add(Text(M(DlssFgRtx2030.MenuKey),14,P("Ink"),600));
        var line = Text(T(RouteFallbackKey(crash.RouteFallback)),14,P("Ink"),500); line.Margin = new Thickness(0,4,0,0); words.Children.Add(line);
        Button again = null;
        again = Btn(T("mfgReactivate"),delegate {
            RouteReactivate(crash.Game);
            crash.RouteFallback = null; line.Text = T("dlssFg2030Reactivated"); again.IsEnabled = false;
        },"Button",GlyphOf(0xE72C));
        again.HorizontalAlignment = HorizontalAlignment.Left; again.Margin = new Thickness(0,10,0,0); again.MinHeight = 34;
        words.Children.Add(again);
        box.Child = words;
        return box;
    }
    FrameworkElement MfgFallbackNote(Crash crash) {
        var box = new Border { CornerRadius = Theme.Round("notice"), Background = P("AmberSoft"), Padding = new Thickness(16,12,16,12), Margin = new Thickness(0,10,0,0) };
        var words = new StackPanel();
        var line = Text(T(MfgFallbackKey(crash.MfgFallback)),14,P("Ink"),500); words.Children.Add(line);
        Button again = null;
        again = Btn(T("mfgReactivate"),delegate {
            MfgReactivate(crash.Game);
            crash.MfgFallback = null; line.Text = T("mfgReactivated"); again.IsEnabled = false;
        },"Button",GlyphOf(0xE72C));
        again.HorizontalAlignment = HorizontalAlignment.Left; again.Margin = new Thickness(0,10,0,0); again.MinHeight = 34;
        words.Children.Add(again);
        box.Child = words;
        return box;
    }
    FrameworkElement FaultCard(Crash crash) {
        var named = crash.Named;
        if (named == null || (named.Module == null && crash.Rule == null)) return null;
        var box = new Border { CornerRadius = Theme.Round("notice"), Background = P("AmberSoft"), Padding = new Thickness(16,12,16,12), Margin = new Thickness(0,10,0,0) };
        var words = new StackPanel();
        if (crash.Rule != null) {
            words.Children.Add(Text(crash.Rule.Subject != null ? T(crash.Rule.Cause,crash.Rule.Subject) : T(crash.Rule.Cause),14,P("Ink"),600));
            foreach (string step in crash.Rule.Steps) {
                var line = Text("\u2022 " + T(step),13,P("Ink")); line.Margin = new Thickness(0,4,0,0); line.Opacity = 0.86; words.Children.Add(line);
            }
        }
        if (named.Module != null) {
            var module = Text(T("crashFaultModule",named.Line),12,P("Muted")); module.FontFamily = Mono;
            module.Margin = new Thickness(0,crash.Rule != null ? 8 : 0,0,0); words.Children.Add(module);
        }
        box.Child = words;
        AutomationProperties.SetName(box,((crash.Rule != null ? T(crash.Rule.Cause,crash.Rule.Subject ?? "") + " " : "")
            + (named.Module != null ? T("crashFaultModule",named.Line) : "")).Trim());
        return box;
    }
}
}
