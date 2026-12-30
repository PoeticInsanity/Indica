// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Threading;

namespace Coroq {
internal sealed partial class Shell {
    internal static Action<string> FailProbe;
    internal Exception lastPageFailure;

    FrameworkElement PageFailed(string what,Exception ex) {
        string file = FailureWritten(what,ex);
        var body = Page();
        var card = Card(body,T("pageFailed"),null);
        FailureLines(card,ex);
        var actions = Actions(card);
        Add(actions,Btn(T("pageRetry"),delegate { RenderPage(false); },"Primary",GlyphOf(0xE72C)));
        if (page != "library") Add(actions,Btn(T("library"),delegate { Go("library"); },"Button"));
        if (file != null) Add(actions,Btn(T("logsFolder"),delegate { Reveal(Path.GetDirectoryName(file)); },"Button",GlyphOf(0xE838)));
        return Scroll(body);
    }
    void SectionFailed(Panel panel,string which,Exception ex) {
        FailureWritten("settings section " + which,ex);
        FailureLines(Card(panel,T("cardFailed"),null),ex);
    }
    void FailureLines(Panel card,Exception ex) {
        var error = Text(FailureText(ex),13,P("Danger")); error.FontFamily = Mono; error.TextWrapping = TextWrapping.Wrap;
        error.Margin = new Thickness(0,2,0,6); card.Children.Add(error);
        card.Children.Add(Text(T("failedLogged"),13,P("Muted")));
    }
    string FailureText(Exception ex) { return ex is Problem ? locale.Error(ex) : ex.GetType().Name + ": " + ex.Message; }
    string FailureWritten(string what,Exception ex) {
        lastPageFailure = ex;
        if (demo) return null;
        string file = null;
        if (!(ex is Problem)) try { file = LogFiles.LauncherCrash(ex,what); } catch (Exception) {}
        if (Diagnostics.Enabled) try {
            Diagnostics.LauncherLog(home,"Page failed (" + what + "): " + FailureText(ex) + (file != null ? " (" + Path.GetFileName(file) + ")" : ""));
        } catch (Exception) {}
        return file;
    }
    internal bool ShowPageError(Exception ex) {
        if (stage == null || CliRun != null) return false;
        var view = PageFailed("window, page " + page,ex);
        stage.Children.Clear(); stage.Children.Add(view);
        return true;
    }

    internal static int ReopenedCount;
    internal static string ReopenPage;
    internal static bool ReopenQuiet;
    bool reopenAsked;
    DispatcherTimer reopenTimer;
    internal void DrawingLost() {
        if (demo || Product.TestHeadless || CliRun != null || reopenAsked) return;
        reopenAsked = true;
        if (ReopenedCount >= 2) { NetLog("Window drawing lost after " + ReopenedCount + " reopenings: no other one, close and open the launcher"); return; }
        if (!UpdateWork.Busy) { Dispatcher.BeginInvoke(DispatcherPriority.Background,new Action(Reopen)); return; }
        var work = UpdateWork;
        NetLog("Window drawing lost during a game, a benchmark, a preparation or other work: the launcher reopens itself when it ends");
        if (!work.Game && !work.Benchmark) Dispatcher.BeginInvoke(DispatcherPriority.Background,new Action(delegate {
            try {
                if (toastHost != null && pal != null) Toast(T("failedTitle"),T("drawingLostBusy"),"error",null,true);
                else GlassDialog.Show(this,dark,GlassDialog.Tone.Warning,GlassDialog.Words.Of(T("drawingLostBusy"),T("ok")));
            } catch (Exception) {}
        }));
        reopenTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(2) };
        reopenTimer.Tick += delegate { if (UpdateWork.Busy) return; reopenTimer.Stop(); Reopen(); };
        reopenTimer.Start();
    }
    void NetLog(string line) { if (!demo && Diagnostics.Enabled) try { Diagnostics.LauncherLog(home,line); } catch (Exception) {} }
    internal static string ReopenTarget(string page,string section,string tab = null,int game = -1,bool? gate = null,bool? gameTab = null) {
        if (page == "settings") return "settings:" + (section ?? "general");
        if (page == "details" && tab == "mods" && game >= 0) return "mods:" + game.ToString(System.Globalization.CultureInfo.InvariantCulture);
        if (page == "details" && tab == "achievements" && game >= 0 && (gate ?? AchievementsUiHost.GateOn) && (gameTab ?? false))
            return "achievements:" + game.ToString(System.Globalization.CultureInfo.InvariantCulture);
        // The standalone achievements page is gone; old routes are resolved to a
        // supported game's details tab (or library) by ReopenOn.
        if (page == "achievements") return "library";
        return page == "news" || page == "help" ? page : "library";
    }
    string ReopenWhere() {
        int game = current == null ? -1 : prefs.library.IndexOf(current);
        return ReopenTarget(page,section,detailsTab,game,AchievementsUiHost.Enabled(prefs),AchievementsUiHost.EnabledForGame(prefs,current));
    }
    GameEntry ModsTarget(string[] parts) {
        int index;
        if (parts.Length > 1 && Int32.TryParse(parts[1],System.Globalization.NumberStyles.None,System.Globalization.CultureInfo.InvariantCulture,out index) && index < prefs.library.Count)
            return prefs.library[index];
        return Library.Recent(prefs.library) ?? prefs.library.FirstOrDefault();
    }
    GameEntry SupportedReopenGame(string[] parts) {
        if (parts.Length > 1) {
            int index;
            if (!Int32.TryParse(parts[1],System.Globalization.NumberStyles.None,System.Globalization.CultureInfo.InvariantCulture,out index) || index < 0 || index >= prefs.library.Count) return null;
            GameEntry indexed = prefs.library[index];
            return AchievementsIntegration.SupportedGame(indexed) ? indexed : null;
        }
        // Legacy "achievements" route (no game): only the selected supported game,
        // never another game's tab; with no selection, the most recent supported one.
        if (current != null) return prefs.library.Contains(current) && AchievementsIntegration.SupportedGame(current) ? current : null;
        return prefs.library.Where(AchievementsIntegration.SupportedGame)
            .OrderByDescending(g => Math.Max(g.lastPlayed,g.added)).FirstOrDefault();
    }
    void Reopen() {
        string exe = null;
        try { exe = Process.GetCurrentProcess().MainModule.FileName; } catch (Exception) {}
        if (exe == null || !File.Exists(exe)) { NetLog("Window drawing lost: the launcher could not find its own program to reopen"); return; }
        string where = ReopenWhere();
        var start = new ProcessStartInfo(exe,"--reopen " + where + " " + Process.GetCurrentProcess().Id + " " + (ReopenedCount + 1)) {
            UseShellExecute = false, WorkingDirectory = Path.GetDirectoryName(exe) };
        try { using (Process.Start(start)) {} }
        catch (Exception e) { NetLog("Window drawing lost: reopening failed (" + e.GetType().Name + ": " + e.Message + ")"); return; }
        NetLog("Window drawing lost: the launcher reopens itself on " + where);
        ExitStatus = 0; Close();
    }
    internal void ReopenOn(string where) {
        if (!ReopenQuiet) NetLog("Reopened after the window's drawing was lost (" + ReopenedCount + (ReopenedCount >= 2 ? ", drawn by the processor" : "") + ")");
        string[] parts = (where ?? "").Split(':');
        var modsOf = parts[0] == "mods" ? ModsTarget(parts) : null;
        if (modsOf != null) { detailsTab = "mods"; Go("details",modsOf); }
        else if (parts[0] == "achievements") {
            GameEntry target = AchievementsUiHost.Enabled(prefs) ? SupportedReopenGame(parts) : null;
            if (target != null && AchievementsUiHost.EnabledForGame(prefs,target)) { detailsTab = AchievementsTabKey; Go("details",target); }
            else Go("library");
        } else {
            string next = parts[0] == "settings" || parts[0] == "news" || parts[0] == "help" ? parts[0] : "library";
            if (next == "settings" && parts.Length > 1 && Sections().Contains(parts[1])) section = parts[1];
            if (next == page) RenderPage(false); else Go(next);
        }
        if (!ReopenQuiet) Toast(T("drawingReopened"),null,"info");
    }
}
}
