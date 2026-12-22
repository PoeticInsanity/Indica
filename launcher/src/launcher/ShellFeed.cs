// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Globalization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Threading;

namespace Coroq {
internal sealed partial class Shell {
    internal DispatcherTimer feedTimer, feedWait;
    internal DateTime feedLast = DateTime.MinValue;
    internal bool feedRunning;
    internal FeedResult feedResult;
    internal string feedReady, feedLogged, feedNotesLogged;
    string feedProgress;
    internal Border feedToast;
    internal int feedChecks;
    volatile bool feedClosed;

    void FeedStart() {
        if (demo || CliRun != null || !UpdateFeed.Enabled || UpdateSource.Current == null) return;
        feedTimer = new DispatcherTimer { Interval = UpdateFeed.Every };
        feedTimer.Tick += delegate { Guard(delegate { if (prefs.updateChecks) FeedCheck(false); }); };
        feedTimer.Start();
        Activated += delegate { Guard(FeedFocus); };
        Closed += delegate { feedClosed = true; if (feedTimer != null) feedTimer.Stop(); if (feedWait != null) feedWait.Stop(); };
        var ready = FeedStaged();
        if (ready != null) { feedReady = ready; FeedPrompt(); }
        if (prefs.updateChecks) FeedCheck(false);
    }
    string FeedStaged() {
        try {
            var r = UpdateStore.Current.Load();
            var number = r == null ? null : Release.Number(r.tag);
            if (number == null || !(number > ReleaseNumber.Parse(Product.Version)) || r.from != Product.Version || UpdateStore.Current.Ready(r.tag) == null) return null;
            return number.ToString();
        } catch (Exception e) { if (!(Diagnostics.Unavailable(e) || e is ArgumentException)) throw; return null; }
    }
    void FeedFocus() {
        if (prefs.updateChecks && DateTime.UtcNow - feedLast >= UpdateFeed.Refocus) FeedCheck(false);
    }
    void FeedCheck(bool manual) {
        if (demo || CliRun != null || feedRunning || !UpdateFeed.Enabled) return;
        var source = UpdateSource.Current;
        if (source == null) return;
        UpdateStore store;
        try { store = UpdateStore.Current; } catch (ArgumentException) { return; }
        feedRunning = true; feedLast = DateTime.UtcNow; feedChecks++; feedProgress = null;
        var options = new UpdateFeed.Options { Source = source, Store = store, Current = Product.Version, Manual = manual, Home = home, Preview = Preview,
            Channel = UpdateFeed.ChannelFor(Product.Version,Preferences.PreviewChannel(prefs.channel)), Stop = () => feedClosed,
            Progress = (version,got,size) => Dispatcher.BeginInvoke(new Action(delegate { FeedProgress(version,got,size); })) };
        var worker = new System.Threading.Thread(() => {
            FeedResult r;
            try { r = UpdateFeed.Check(options); }
            catch (Exception e) {
                if (e is OutOfMemoryException) throw;
                r = new FeedResult { Outcome = UpdateFeed.Refused, Line = "failed (" + e.GetType().Name + ": " + Files.Reason(e) + ")", Error = e, When = DateTime.UtcNow };
            }
            Dispatcher.BeginInvoke(new Action(delegate { Guard(delegate { FeedDone(r,manual); }); }));
        }) { IsBackground = true, Priority = System.Threading.ThreadPriority.BelowNormal, Name = "update check" };
        worker.Start();
        if (manual) FeedRefresh();
    }
    void FeedProgress(string version,long got,long size) {
        string next = T("updateDownloading",version,size > 0 ? (got * 100 / size).ToString(CultureInfo.InvariantCulture) : "0");
        if (next == feedProgress) return;
        feedProgress = next;
        FeedRefresh();
    }
    void FeedDone(FeedResult r,bool manual) {
        feedRunning = false; feedProgress = null;
        if (r.Outcome == UpdateFeed.Busy) return;
        feedResult = r;
        if (!demo && Diagnostics.Enabled && (manual || r.Outcome + r.Version != feedLogged)) Diagnostics.LauncherLog(home,"Update check: " + r.Line);
        feedLogged = r.Outcome + r.Version;
        if (!demo && Diagnostics.Enabled && r.NotesLine != null && r.NotesLine != feedNotesLogged) Diagnostics.LauncherLog(home,"Update check: " + r.NotesLine);
        if (r.NotesLine != null) feedNotesLogged = r.NotesLine;
        if (r.Notes) changelog = null;
        if (r.Outcome == UpdateFeed.Staged && r.Version != null) {
            bool fresh = feedReady != r.Version;
            feedReady = r.Version;
            if (fresh || (manual && (feedToast == null || feedToast.Parent == null))) FeedPrompt();
        } else if (manual && r.Error != null) Toast(FeedTitle(r),FeedReason(r),"error");
        FeedRefresh();
    }
    void FeedRefresh() { if (page == "settings" && section == "updates" && sectionHost != null) RefreshSection(); }
    string FeedTitle(FeedResult r) { return T(r.Error.Message == "updateNoRoom" ? "updateNotInstalledTitle" : "updateRefused"); }
    string FeedReason(FeedResult r) {
        if (r == null || r.Error == null) return null;
        if (!(r.Error is Problem)) return T("updateHelperFailed") + " " + Files.Reason(r.Error);
        return locale.Error(r.Error) + (r.Error.Message == "updateFolderUnwritable" ? " " + ClosedFolderHelp() : "");
    }
    void FeedPrompt() {
        if (feedReady == null || toastHost == null) return;
        if (UpdateWork.Busy) {
            if (feedWait == null) {
                feedWait = new DispatcherTimer { Interval = TimeSpan.FromSeconds(5) };
                feedWait.Tick += delegate { Guard(delegate { if (!UpdateWork.Busy) { feedWait.Stop(); FeedPrompt(); } }); };
            }
            if (!feedWait.IsEnabled) feedWait.Start();
            return;
        }
        if (feedToast != null && feedToast.Parent != null) Dismiss(feedToast);
        feedToast = Toast(T("updateReadyTitle",feedReady),T("updateReadyBody"),"update",Btn(T("updateRestart"),FeedRestart,"Primary",GlyphOf(0xE72C)),true);
        if (tray != null && !IsVisible) {
            try { tray.ShowBalloonTip(8000,T("updateReadyTitle",feedReady),T("updateReadyBody"),System.Windows.Forms.ToolTipIcon.Info); }
            catch (Exception e) { if (!(e is ArgumentException || e is InvalidOperationException)) throw; }
        }
    }
    internal void FeedRestart() {
        if (demo || feedReady == null) return;
        if (UpdateWork.Busy || working) { Toast(T("updateLater"),T("updateBusy"),"info"); FeedPrompt(); return; }
        var store = UpdateStore.Current;
        string tag = "v" + feedReady;
        if (store.Ready(tag) == null) { feedReady = null; FeedRefresh(); return; }
        if (!demo && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Update: Coroq " + feedReady + " is applied by the helper; the launcher closes and starts again");
        try { UpdateFeed.StartHelper(store,tag); }
        catch (Exception e) {
            if (!(Diagnostics.Unavailable(e) || e is ArgumentException || e is System.ComponentModel.Win32Exception)) throw;
            Toast(T("failedTitle"),T("updateHelperFailed") + "\n" + (e is Problem ? locale.Error(e) : e.Message),"error");
            return;
        }
        if (UpdateFeed.HelperProbe != null) return;
        ExitStatus = 0; Close();
    }

    void FeedRows(Panel card) {
        if (!UpdateFeed.Enabled) return;
        Row(card,T("updateAuto"),T("updateAutoHint"),Switch(T("updateAuto"),prefs.updateChecks,true,on => {
            prefs.updateChecks = on;
            if (!demo) Persist();
            if (on) FeedCheck(false);
        }));
        if (feedReady != null) {
            Row(card,T("updateReadyTitle",feedReady),T("updateReadyBody"),Btn(T("updateRestart"),FeedRestart,"Primary",GlyphOf(0xE72C)));
            return;
        }
        string status, detail = feedLast == DateTime.MinValue ? null : T("updateLastCheck",feedLast.ToLocalTime().ToString("t",locale.Culture));
        if (feedRunning) status = feedProgress ?? T("updateChecking");
        else if (feedResult == null) status = T("updateNotChecked");
        else if (feedResult.Outcome == UpdateFeed.Unreachable) status = T("updateUnreachable");
        else if (feedResult.Error != null) { status = FeedTitle(feedResult); detail = FeedReason(feedResult); }
        else status = T("updateUpToDate");
        var check = Btn(T("updateCheckNow"),delegate { FeedCheck(true); },"Button",GlyphOf(0xE72C));
        check.IsEnabled = !feedRunning && !demo && UpdateSource.Current != null;
        Row(card,status,detail,check);
    }
}
}
