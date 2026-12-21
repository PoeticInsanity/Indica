// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Windows.Controls;
using System.Windows.Threading;

namespace Coroq {
internal enum FeedPhase { Off, Idle, Checking, Current, Available, Downloading, Preparing, Ready, Unwritable, Absent, Refused, Unreachable }

internal sealed class FeedView {
    internal FeedPhase Phase;
    internal string Version, Title, Line;
    internal double Fraction;
    internal bool Page, Ending;
    internal bool Waits {
        get {
            return Phase == FeedPhase.Available || Phase == FeedPhase.Downloading || Phase == FeedPhase.Preparing || Phase == FeedPhase.Ready ||
                Phase == FeedPhase.Unwritable;
        }
    }
}

internal sealed partial class Shell {
    internal const double FeedPace = 2;
    internal DispatcherTimer feedTimer, feedWait;
    internal DateTime feedLast = DateTime.MinValue;
    internal bool feedRunning;
    internal FeedResult feedResult;
    internal string feedReady, feedLogged, feedNotesLogged, feedHeld;
    internal Border feedToast;
    internal int feedChecks;
    internal Action feedPaint;
    internal FeedView demoFeed;
    string feedVersion, feedShown;
    long feedGot, feedSize, feedFrom;
    DateTime feedBegan;
    int feedTurn;
    volatile bool feedClosed, feedStop;

    bool FeedOn { get { return UpdateFeed.Enabled && UpdateSource.Current != null; } }
    bool FeedOnPage { get { return page == "news" || (page == "settings" && section == "updates"); } }
    internal string UpdateWaiting { get { var now = FeedNow(); return now.Waits ? now.Version : null; } }

    void FeedStart() {
        if (demo || CliRun != null || !FeedOn) return;
        feedTimer = new DispatcherTimer { Interval = UpdateFeed.Every };
        feedTimer.Tick += delegate { Guard(delegate { if (prefs.updateChecks) FeedCheck(false); }); };
        feedTimer.Start();
        Activated += delegate { Guard(FeedFocus); };
        Closed += delegate { feedClosed = true; if (feedTimer != null) feedTimer.Stop(); if (feedWait != null) feedWait.Stop(); };
        feedReady = FeedStaged();
        if (feedReady != null) { FeedRefresh(); FeedPrompt(); }
        if (prefs.updateChecks) FeedCheck(false);
    }
    string FeedStaged() {
        try {
            var store = UpdateStore.Current;
            var r = store.Load();
            var number = r == null ? null : Release.Number(r.tag);
            if (number == null || !(number > ReleaseNumber.Parse(Product.Version)) || r.from != Product.Version || store.Ready(r.tag) == null) return null;
            string version = number.ToString(), files = KeptVersion.Channel(Path.Combine(store.Folder(r.tag),KeptVersion.StagedName),version);
            if (files != null && !UpdateFeed.Accepts(UpdateFeed.ChannelFor(Product.Version,prefs),UpdateManifest.Open(files,version).channel)) return null;
            return version;
        } catch (Exception e) { if (!(Diagnostics.Unavailable(e) || e is ArgumentException)) throw; return null; }
    }
    void FeedFocus() {
        if (prefs.updateChecks && DateTime.UtcNow - feedLast >= UpdateFeed.Refocus) FeedCheck(false);
    }
    void FeedCheck(bool manual,bool download = false) {
        if (demo || CliRun != null || feedRunning || !UpdateFeed.Enabled) return;
        var source = UpdateSource.Current;
        if (source == null) return;
        UpdateStore store;
        try { store = UpdateStore.Current; } catch (ArgumentException) { return; }
        if (download) feedHeld = null;
        bool alone = prefs.updateDownload;
        string held = feedHeld;
        int turn = feedTurn, told = 0;
        feedRunning = true; feedStop = false; feedLast = DateTime.UtcNow; feedChecks++; feedVersion = null;
        var options = new UpdateFeed.Options { Source = source, Store = store, Current = Product.Version, Manual = manual || download, Home = home, Preview = Preview,
            Channel = UpdateFeed.ChannelFor(Product.Version,prefs), Stop = () => feedClosed || feedStop,
            Fetch = (version,aside) => download || (alone && !aside && version != held),
            Progress = (version,got,size) => {
                int now = Environment.TickCount;
                if (told != 0 && got < size && unchecked(now - told) < 200) return;
                told = now == 0 ? 1 : now;
                Dispatcher.BeginInvoke(new Action(delegate { FeedProgress(version,got,size,DateTime.UtcNow); }));
            } };
        var worker = new System.Threading.Thread(() => {
            FeedResult r;
            try { r = UpdateFeed.Check(options); }
            catch (Exception e) {
                if (e is OutOfMemoryException) throw;
                r = new FeedResult { Outcome = UpdateFeed.Refused, Line = "failed (" + e.GetType().Name + ": " + Files.Reason(e) + ")", Error = e, When = DateTime.UtcNow };
            }
            Dispatcher.BeginInvoke(new Action(delegate { Guard(delegate {
                if (turn == feedTurn) { FeedDone(r,manual); return; }
                feedRunning = false; feedStop = false; feedVersion = null;
                if (prefs.updateChecks) FeedCheck(false); else FeedRefresh();
            }); }));
        }) { IsBackground = true, Priority = System.Threading.ThreadPriority.BelowNormal, Name = "update check" };
        worker.Start();
        FeedRefresh();
    }
    internal void FeedProgress(string version,long got,long size,DateTime now) {
        if (!feedRunning || feedStop) return;
        if (feedVersion != version) { feedVersion = version; feedFrom = got; feedBegan = now; }
        feedGot = got; feedSize = size;
        FeedRefresh();
    }
    internal void FeedHold() {
        if (!feedRunning || feedVersion == null || feedStop) return;
        feedHeld = feedVersion; feedStop = true;
        FeedRefresh();
    }
    void FeedDone(FeedResult r,bool manual) {
        feedRunning = false; feedStop = false; feedVersion = null;
        if (r.Outcome == UpdateFeed.Busy) { FeedRefresh(); return; }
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
        } else if (manual && r.Error != null && !FeedOnPage) Toast(T(NoRoom(r) ? "updateNotInstalledTitle" : "updateRefused"),FeedReason(r),"error");
        FeedRefresh();
    }
    void FeedRefresh() {
        if (feedPaint != null && FeedOnPage) feedPaint();
        string waiting = UpdateWaiting;
        if (waiting == feedShown) return;
        feedShown = waiting;
        UpdateStatus();
    }
    void FeedChannel(string channel) {
        if (channel == UpdateFeed.ChannelFor(Product.Version,prefs)) return;
        prefs.TakeChannel(channel);
        changelog = null; feedResult = null; feedHeld = null; feedVersion = null; feedLast = DateTime.MinValue; feedTurn++;
        if (demo) return;
        Persist();
        feedReady = FeedStaged();
        if (feedRunning) feedStop = true;
        else if (prefs.updateChecks) FeedCheck(false);
        FeedRefresh();
    }
    static readonly string[] FeedChoices = { "download","tell","none" };
    int FeedChoice { get { return !prefs.updateChecks ? 2 : prefs.updateDownload ? 0 : 1; } }
    void TakeFeedChoice(int choice) {
        bool more = choice < FeedChoice;
        prefs.updateChecks = choice != 2; prefs.updateDownload = choice != 1;
        if (choice == 0) feedHeld = null;
        if (demo) return;
        Persist();
        if (more) FeedCheck(false);
    }
    static bool NoRoom(FeedResult r) { return r.Version != null && r.Error is Problem && r.Error.Message == "updateNoRoom"; }
    string FeedReason(FeedResult r) {
        if (r == null || r.Error == null) return null;
        if (!(r.Error is Problem)) return T("updateHelperFailed") + " " + Files.Reason(r.Error);
        return locale.Error(r.Error) + (r.Error.Message == "updateFolderUnwritable" ? " " + ClosedFolderHelp() : "");
    }

    internal FeedView FeedNow() {
        if (demo) return demoFeed ?? FeedAs(FeedPhase.Current,null,T("updateUpToDate",Product.Version),T("updateLastCheck",Demo.Clock.ToLocalTime().ToString("t",locale.Culture)));
        if (feedReady != null) return FeedAs(FeedPhase.Ready,feedReady,T("updateReadyTitle",feedReady),T("updateReadyBody"));
        if (!FeedOn) return FeedAs(FeedPhase.Off,null,T("updateOff"),T("updateOffHint"));
        if (feedRunning) {
            if (feedStop && feedHeld != null) {
                var ending = FeedAs(FeedPhase.Available,feedHeld,T("updateAvailable",feedHeld),FeedHave(feedGot)); ending.Ending = true;
                return ending;
            }
            if (feedVersion == null) return FeedAs(FeedPhase.Checking,null,T("updateChecking"),null);
            if (feedSize > 0 && feedGot >= feedSize) return FeedAs(FeedPhase.Preparing,feedVersion,T("updatePreparing",feedVersion),null);
            var loading = FeedAs(FeedPhase.Downloading,feedVersion,T("updateDownloading",feedVersion),FeedAmount(DateTime.UtcNow));
            loading.Fraction = feedSize > 0 ? Math.Min(1,(double)feedGot / feedSize) : 0;
            return loading;
        }
        var r = feedResult;
        if (r == null) return FeedAs(FeedPhase.Idle,null,"Coroq " + Product.Version,T("updateNotChecked"));
        switch (r.Outcome) {
            case UpdateFeed.Available: case UpdateFeed.Stopped:
                return FeedAs(FeedPhase.Available,r.Version,T("updateAvailable",r.Version),r.Cause == null ? FeedHave(r.Have) : T(r.Cause == UpdateFeed.Left ? "updateLeft" : "updateUndone"));
            case UpdateFeed.Unwritable:
                return FeedAs(FeedPhase.Unwritable,r.Version,T("updateAvailable",r.Version),FeedReason(r));
            case UpdateFeed.Absent:
                return FeedAs(FeedPhase.Absent,r.Version,T("updateAnnounced",r.Version),T("updateAnnouncedHint"));
            case UpdateFeed.Refused:
                return NoRoom(r) ? FeedAs(FeedPhase.Available,r.Version,T("updateAvailable",r.Version),FeedReason(r)) : FeedAs(FeedPhase.Refused,r.Version,T("updateRefused"),FeedReason(r));
            case UpdateFeed.Unreachable:
                string why = T("updateWhy." + (r.Cause ?? UpdateFeed.Offline));
                bool open = r.Cause == UpdateFeed.Login || r.Cause == UpdateFeed.Hidden;
                var none = r.Version != null ? FeedAs(FeedPhase.Available,r.Version,T("updateAvailable",r.Version),r.Have > 0 ? why + " " + FeedHave(r.Have) : why)
                    : FeedAs(FeedPhase.Unreachable,null,T("updateUnreachable"),why + " " + T("updateKeeps",Product.Version));
                none.Page = open;
                return none;
            case UpdateFeed.Off:
                return FeedAs(FeedPhase.Off,null,T("updateOff"),T("updateOffHint"));
            case UpdateFeed.Skipped:
                return FeedAs(FeedPhase.Idle,null,"Coroq " + Product.Version,T("updateNotChecked"));
            default:
                return FeedAs(FeedPhase.Current,null,T("updateUpToDate",Product.Version),FeedWhen());
        }
    }
    static FeedView FeedAs(FeedPhase phase,string version,string title,string line) { return new FeedView { Phase = phase, Version = version, Title = title, Line = line }; }
    string FeedHave(long bytes) { return bytes > 0 ? T("updatePartly",Size(bytes)) : null; }
    string FeedWhen() {
        if (feedLast == DateTime.MinValue) return null;
        var at = feedLast.ToLocalTime();
        return T("updateLastCheck",at.ToString(at.Date == DateTime.Now.Date ? "t" : "g",locale.Culture));
    }
    internal string FeedAmount(DateTime now) {
        if (feedSize <= 0) return Size(feedGot);
        double spent = (now - feedBegan).TotalSeconds;
        if (spent < FeedPace || feedGot <= feedFrom) return T("updateAmount",Size(feedGot),Size(feedSize));
        return T("updateAmountLeft",Size(feedGot),Size(feedSize),Duration((feedSize - feedGot) * spent / (feedGot - feedFrom)));
    }

    void FeedPrompt() {
        if (feedReady == null || toastHost == null || FeedOnPage) return;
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
}
}
