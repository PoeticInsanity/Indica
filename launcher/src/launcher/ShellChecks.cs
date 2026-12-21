// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    string EnginePath { get { return demo ? @"C:\Program Files\Coroq\native\coroq-engine.exe" : Product.EngineIn(Engine.Folder); } }
    string CheckedCache { get { return demo ? @"D:\Coroq\cache" : prefs.ActiveCache; } }
    string CapabilitiesPath { get { return System.IO.Path.Combine(System.IO.Path.GetDirectoryName(GraphicsSettings.PathIn(LatestHome)),"capabilities.json"); } }
    static string SystemDrive { get { return (Environment.GetEnvironmentVariable("SystemDrive") ?? "C:").TrimEnd('\\'); } }
    bool demoAslrOff;
    PcFacts pcFacts;
    Task<PcFacts> pcReading;
    GameEntry CheckedGame { get { return current ?? (prefs.library.Count > 0 ? prefs.library[0] : null); } }
    string CheckedGameFolder {
        get {
            if (demo) return @"D:\XboxGames\Game\Content";
            var g = CheckedGame;
            try { return g == null || String.IsNullOrEmpty(g.path) ? null : System.IO.Path.GetDirectoryName(g.path); }
            catch (ArgumentException) { return null; }
        }
    }
    async void ReadPcFacts(Hardware fresh) {
        if (demo || pcReading != null) return;
        var folders = prefs.library.Where(g => g != null && !String.IsNullOrEmpty(g.path)).Select(g => g.path).ToList();
        folders.Add(prefs.ActiveCache);
        pcReading = Task.Run(() => PcReadiness.Read(fresh,folders));
        try { pcFacts = await pcReading; }
        catch (Exception e) { if (e is OutOfMemoryException) throw; return; }
        finally { pcReading = null; }
        SayChecks();
        if (!Locked && (page == "settings" || page == "setup")) RenderPage(false);
    }
    HardwareCheck CommitRow() {
        if (SessionUsesCommit) return null;
        if (CommitRowProbe != null) return CommitRowProbe();
        return demo ? CommitAdvice.Check(32L << 30,64L << 30,52L << 30,new[]{@"?:\pagefile.sys"},locale) : CommitAdvice.Now(locale);
    }
    bool commitAccepted;
    bool CommitGate(GameEntry g,bool playNow,BenchRun run) {
        if (demo || commitAccepted) return false;
        var row = CommitRow();
        if (!CommitAdvice.Warns(row)) return false;
        AskCommit(row,delegate {
            commitAccepted = true; Launch(g,playNow,run);
        });
        return true;
    }
    void AskCommit(HardwareCheck row,Action proceed) {
        bool large = row.Key == CommitAdvice.LargeFile;
        string message = row.Value + "\n\n" + row.Advice;
        if (!large) message += "\n\n" + T("commitGateBody",CommitAdvice.SessionGiB);
        Ask(T(large ? "checkCommit" : "commitGateTitle"),message,T("commitContinue"),proceed);
    }
    Brush StateBrush(CheckState s) {
        return P(s == CheckState.Ok ? "Ok" : s == CheckState.Warn ? "Amber" : s == CheckState.Fail ? "Danger" : "Never");
    }
    Brush StateSoft(CheckState s) {
        return P(s == CheckState.Ok ? "OkSoft" : s == CheckState.Warn ? "AmberSoft" : s == CheckState.Fail ? "DangerSoft" : "Hollow");
    }
    static string StateGlyph(CheckState s) {
        return s == CheckState.Ok ? "\uE73E" : s == CheckState.Warn ? "\uE7BA" : s == CheckState.Fail ? "\uE711" : "\uE9CE";
    }
    string VerdictText(CheckState s) {
        return T(s == CheckState.Ok ? "verdictReady" : s == CheckState.Warn ? "verdictWarn" : s == CheckState.Fail ? "verdictFail" : "verdictUnknown");
    }
    Border VerdictBadge(CheckState s) {
        return TagPill(VerdictText(s),StateBrush(s));
    }
    string TierText(string tier) { return tier == null ? T("unknown") : T(tier == "high" ? "tierHigh" : tier == "medium" ? "tierMedium" : "tierLow"); }
    void CheckRows(Panel card,IEnumerable<HardwareCheck> checks) {
        foreach (var c in checks) {
            if (card.Children.Count > 0) card.Children.Add(new Border { Height = 1, Background = P("Edge") });
            var dock = new DockPanel { Margin = new Thickness(0,11,0,11) };
            var mark = new Border { Width = 24, Height = 24, Background = StateSoft(c.State), CornerRadius = Theme.Round("icon"),
                VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(0,0,16,0), Child = Glyph(StateGlyph(c.State),12,StateBrush(c.State)) };
            ((TextBlock)mark.Child).HorizontalAlignment = HorizontalAlignment.Center;
            DockPanel.SetDock(mark,Dock.Left); dock.Children.Add(mark);
            var text = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
            var line = new Grid();
            line.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(192) });
            line.ColumnDefinitions.Add(new ColumnDefinition());
            line.Children.Add(Line(c.Label,14,P("Ink"),600));
            var value = Text(c.Brand != null ? c.Shown ?? c.Value : c.Value,13.5,P("Muted"));
            FrameworkElement shown = c.Brand != null ? (FrameworkElement)Branded(value,c.Brand) : value;
            Grid.SetColumn(shown,1); line.Children.Add(shown);
            text.Children.Add(line);
            if (!String.IsNullOrEmpty(c.Advice)) {
                var advice = Text(c.Advice,13,c.State == CheckState.Fail ? P("Danger") : P("Ink"));
                advice.Margin = new Thickness(0,5,0,0); advice.Opacity = c.State == CheckState.Fail ? 1 : 0.86;
                text.Children.Add(advice);
            }
            if (!String.IsNullOrEmpty(c.Copy)) text.Children.Add(CopyLine(c.Copy));
            AutomationProperties.SetName(dock,c.Label + ": " + c.Value + (String.IsNullOrEmpty(c.Advice) ? "" : ". " + c.Advice) + (String.IsNullOrEmpty(c.Copy) ? "" : " " + c.Copy));
            dock.Children.Add(text);
            card.Children.Add(dock);
        }
    }
    FrameworkElement CopyLine(string path) {
        var line = new DockPanel { Margin = new Thickness(0,8,0,0) };
        var copy = Btn(T("copyPath"),delegate {
            try { Clipboard.SetText(path); Toast(T("pathCopied"),null,"success"); }
            catch (System.Runtime.InteropServices.ExternalException) { Toast(T("pathNotCopied"),null,"error"); }
        },"Button",GlyphOf(0xE8C8));
        copy.MinHeight = 32; copy.VerticalAlignment = VerticalAlignment.Center; copy.Margin = new Thickness(12,0,0,0);
        DockPanel.SetDock(copy,Dock.Right); line.Children.Add(copy);
        var shown = Text(path,12.5,P("Ink")); shown.FontFamily = Mono;
        line.Children.Add(new Border { Background = P("Field"), CornerRadius = Theme.Round("field"), Padding = new Thickness(12,8,12,8), VerticalAlignment = VerticalAlignment.Center, Child = shown });
        return line;
    }
    void HardwareSummary(Panel parent,bool compact) {
        var gpu = hardware == null ? null : hardware.Preferred;
        var checks = HardwareChecks();
        var verdict = Requirements.Verdict(checks);
        var badge = VerdictBadge(verdict);
        var card = Card(parent,T("detected"),null,badge);
        var head = new StackPanel { Margin = new Thickness(0,0,0,6) };
        bool named = gpu != null && !String.IsNullOrWhiteSpace(gpu.name);
        string maker = named ? BrandMarks.HardwareBrand(gpu.name,gpu.vendor) : null;
        var name = Heading(named ? BrandMarks.Shown(gpu.name,maker) : T("unknown"),20,P("Ink"));
        head.Children.Add(maker != null ? (UIElement)Branded(name,maker) : name);
        string tier = Requirements.Tier(hardware);
        var sub = Text(T("tierLine",TierText(tier)),13,P("Muted")); sub.Margin = new Thickness(0,4,0,4); head.Children.Add(sub);
        card.Children.Add(head);
        var rows = new StackPanel();
        CheckRows(rows,checks);
        card.Children.Add(rows);
        if (!compact && gpu != null) {
            var caps = Text(T("capabilities",Capability(gpu.barriers),Capability(gpu.upload_heap),
                gpu.wave_min == 0 ? T("unknown") : gpu.wave_min == gpu.wave_max ? gpu.wave_max.ToString() : gpu.wave_min + "–" + gpu.wave_max),12,P("Faint"));
            caps.Margin = new Thickness(40,4,0,4); card.Children.Add(caps);
            var extra = new List<string>();
            if (gpu.budget.HasValue) extra.Add(T("videoBudget",Size(gpu.budget.Value)));
            if (hardware.logical > 0) extra.Add(T("cpuThreads",hardware.physical,hardware.logical));
            if (gpu.probed == false) extra.Add(T("probeListed"));
            if (extra.Count > 0) { var more = Text(String.Join("  ·  ",extra),12,P("Faint")); more.Margin = new Thickness(40,0,0,8); card.Children.Add(more); }
        }
    }
    FrameworkElement Detecting() {
        var wait = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0,6,0,12) };
        var live = Dot(P("AccentLine")); Motion.Pulse(live); wait.Children.Add(live);
        var t = Text(T("detectingHardware"),13.5,P("Muted")); t.Margin = new Thickness(10,0,0,0); wait.Children.Add(t);
        return wait;
    }
}
}
