// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    string EnginePath { get { return demo ? @"C:\Program Files\Coroq\native\coroq-engine.exe" : Product.EngineIn(Engine.Folder); } }
    string CheckedCache { get { return demo ? @"C:\Coroq\cache" : prefs.ActiveCache; } }
    string CapabilitiesPath { get { return System.IO.Path.Combine(System.IO.Path.GetDirectoryName(GraphicsSettings.PathIn(LatestHome)),"capabilities.json"); } }
    static string SystemDrive { get { return (Environment.GetEnvironmentVariable("SystemDrive") ?? "C:").TrimEnd('\\'); } }
    bool demoAslrOff, demoGameModeOff;
    PcFacts pcFacts;
    Task<PcFacts> pcReading;
    GameEntry CheckedGame { get { return current ?? (prefs.library.Count > 0 ? prefs.library[0] : null); } }
    string CheckedGameFolder {
        get {
            if (demo) return @"C:\XboxGames\Game\Content";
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
        if (!Locked && page == "setup") RenderPage(false);
    }
    bool choicesReading;
    async void LookForChoices() {
        if (demo || pcFacts == null || pcReading != null || choicesReading) return;
        choicesReading = true;
        PcFacts now;
        try { now = await Task.Run(() => PcReadiness.Choices()); }
        finally { choicesReading = false; }
        if (pcReading != null || pcFacts.ChosenAs(now)) return;
        pcFacts = pcFacts.Choosing(now);
        SayChecks();
    }
    internal static Func<HardwareCheck> CommitRowProbe;
    HardwareCheck CommitRow(long least = CommitAdvice.ManagedLeast) {
        if (SessionUsesCommit) return null;
        if (CommitRowProbe != null) return CommitRowProbe();
        return demo ? CommitAdvice.Check(32L << 30,64L << 30,52L << 30,new[]{@"?:\pagefile.sys"},locale) : CommitAdvice.Now(locale,least);
    }
    bool commitAccepted;
    string filesAccepted;
    bool FilesGate(GameEntry g,bool playNow,BenchRun run) {
        if (demo || commitAccepted || filesAccepted == g.path || !GameFolder.Enabled) return false;
        var row = GameFolder.Rows(GameFolder.Inspect(GameFolder.RootOf(g.path)),locale).FirstOrDefault(c => c.State == CheckState.Fail);
        if (row == null) return false;
        PlayLog(g,"game files missing, asked before the start");
        AskFiles(row,g,delegate {
            filesAccepted = g.path; PlayLog(g,"game files missing, played anyway"); Launch(g,playNow,run);
        });
        return true;
    }
    bool CommitGate(GameEntry g,bool playNow,BenchRun run) {
        if (demo || commitAccepted) return false;
        var row = CommitRow();
        if (!CommitAdvice.Warns(row)) return false;
        AskCommit(row,delegate {
            commitAccepted = true; Launch(g,playNow,run);
        },delegate {
            if (QuickPlay.IsPending(g)) QuickPlay.ClearPending();
        });
        return true;
    }
    void AskCommit(HardwareCheck row,Action proceed,Action closed = null) {
        if (row.Key == CommitAdvice.LargeFile) Ask(T("checkCommit"),row.Value + "\n\n" + row.Advice,T("commitContinue"),proceed,false,closed);
        else AskMemory(row,proceed,closed);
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
    FrameworkElement Detecting() {
        var wait = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0,6,0,12) };
        var live = Dot(P("AccentLine")); Motion.Pulse(live); wait.Children.Add(live);
        var t = Text(T("detectingHardware"),13.5,P("Muted")); t.Margin = new Thickness(10,0,0,0); wait.Children.Add(t);
        return wait;
    }
}
}
