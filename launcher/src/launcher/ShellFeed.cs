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
    internal string Version, Title, Line, Link;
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
    internal const double FeedPace = 2, FeedSpan = 30;
    internal DispatcherTimer feedTimer, feedWait;
    internal DateTime feedLast = DateTime.MinValue, feedNext;
    internal bool feedRunning;
    internal FeedResult feedResult;
    internal string feedReady, feedLogged, feedNotesLogged;
    internal volatile string feedHeld;
    internal Border feedToast;
    internal int feedChecks;
    internal Action feedPaint;
    internal FeedView demoFeed;
    string feedVersion, feedShown, feedPlayed;
    long feedGot, feedSize, feedFrom, feedMid;
    DateTime feedBegan, feedHalf;
    int feedTurn;
    bool feedAgain;
    volatile bool feedClosed, feedStop, feedAsked, feedManual;

    bool FeedOn { get { return UpdateFeed.Enabled && UpdateSource.Current != null; } }
    bool FeedAlone { get { return prefs.updateChecks && prefs.updateDownload; } }
    bool FeedOnPage { get { return page == "news" || (page == "settings" && section == "updates" && settingsQuery.Length == 0); } }
    internal string UpdateWaiting {
        get {
            if (!demo && feedReady != null) return IndicaUpdate.Display(feedReady);
            var now = FeedNow();
            return now.Waits ? IndicaUpdate.Display(now.Version) : null;
        }
    }

    void FeedStart() {
        if (demo || CliRun != null || !FeedOn) return;
        feedTimer = new DispatcherTimer();
        feedTimer.Tick += delegate { Guard(delegate { FeedPlan(); if (prefs.updateChecks || feedAsked) FeedCheck(false); if (!feedRunning) FeedRefresh(); }); };
        FeedPlan();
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
    void FeedPlan(DateTime least = default(DateTime)) {
        var now = DateTime.UtcNow;
        if (least > now && least < feedNext) return;
        feedNext = now + UpdateFeed.Every;
        if (least > feedNext) feedNext = least.AddSeconds(1);
        if (feedTimer == null) return;
        feedTimer.Stop(); feedTimer.Interval = feedNext - now; feedTimer.Start();
    }
    void FeedFocus() {
        bool crowded = feedResult != null && feedResult.Cause == UpdateFeed.Crowded;
        if ((prefs.updateChecks || feedAsked) && DateTime.UtcNow - feedLast >= (crowded ? UpdateFeed.Every : UpdateFeed.Refocus)) FeedCheck(false);
    }
    void FeedCheck(bool manual,bool download = false) {
        if (demo || CliRun != null || !UpdateFeed.Enabled || (!manual && !download && UpdateWork.Busy)) return;
        var source = UpdateSource.Current;
        if (source == null) return;
        UpdateStore store;
        try { store = UpdateStore.Current; } catch (ArgumentException) { return; }
        if (download) { feedHeld = null; feedAsked = true; }
        if (feedRunning) {
            if (manual) { feedManual = true; FeedRefresh(); }
            return;
        }
        int turn = feedTurn, told = 0;
        feedRunning = true; feedStop = false; feedManual = manual; feedAgain = false; feedLast = DateTime.UtcNow; feedChecks++; feedVersion = null;
        var options = new UpdateFeed.Options { Source = source, Store = store, Current = Product.Version, Manual = manual || download, Home = home, Preview = Preview,
            Channel = UpdateFeed.ChannelFor(Product.Version,prefs), Stop = () => feedClosed || feedStop || (!feedManual && !feedAsked && UpdateWork.Busy),
            Fetch = (version,aside) => feedAsked || (FeedAlone && !aside && version != feedHeld),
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
                FeedEnded();
                if (prefs.updateChecks) FeedCheck(false);
                if (!feedRunning) FeedRefresh();
            }); }));
        }) { IsBackground = true, Priority = System.Threading.ThreadPriority.BelowNormal, Name = "update check" };
        worker.Start();
        FeedRefresh();
    }
    internal void FeedProgress(string version,long got,long size,DateTime now) {
        if (!feedRunning || feedStop) return;
        if (feedVersion != version || feedSize != size) { feedVersion = version; feedFrom = feedMid = got; feedBegan = feedHalf = now; }
        if ((now - feedHalf).TotalSeconds >= FeedSpan) { feedFrom = feedMid; feedBegan = feedHalf; feedMid = got; feedHalf = now; }
        feedGot = got; feedSize = size;
        if (!feedAsked && !FeedAlone) FeedHold(); else FeedRefresh();
    }
    internal void FeedHold() {
        if (!feedRunning || feedVersion == null || feedStop) return;
        feedHeld = feedVersion; feedStop = true; feedAgain = false;
        FeedRefresh();
    }
    void FeedEnded() { feedRunning = feedStop = feedAsked = feedManual = feedAgain = false; feedVersion = null; }
    void FeedDone(FeedResult r,bool manual) {
        bool asked = feedAsked && !feedStop, again = feedAgain && FeedAlone && r.Cause == null;
        manual |= feedManual;
        FeedEnded();
        feedAsked = asked && r.Outcome == UpdateFeed.Unreachable;
        if (r.Outcome == UpdateFeed.Busy) { FeedRefresh(); return; }
        feedResult = r;
        if (r.Cause == UpdateFeed.Crowded) FeedPlan(r.Until);
        if (!demo && Diagnostics.Enabled && (manual || r.Outcome + r.Version != feedLogged)) Diagnostics.LauncherLog(home,"Update check: " + r.Line);
        feedLogged = r.Outcome + r.Version;
        if (!demo && Diagnostics.Enabled && r.NotesLine != null && r.NotesLine != feedNotesLogged) Diagnostics.LauncherLog(home,"Update check: " + r.NotesLine);
        if (r.NotesLine != null) feedNotesLogged = r.NotesLine;
        if (r.Notes) changelog = null;
        if (r.Outcome == UpdateFeed.Staged && r.Version != null) {
            bool fresh = feedReady != r.Version;
            feedReady = r.Version;
            if (fresh || (manual && (feedToast == null || feedToast.Parent == null))) FeedPrompt();
        } else if (manual && r.Error != null && !FeedOnPage) {
            bool closed = r.Outcome == UpdateFeed.Unwritable;
            Toast(T(closed || Stuck(r) ? "updateNotInstalledTitle" : "updateRefused"),FeedReason(r),"error",closed ? ReleaseButton() : null,closed);
        }
        if ((r.Outcome == UpdateFeed.Available || r.Outcome == UpdateFeed.Stopped) && (asked || again)) FeedCheck(manual,asked);
        if (!feedRunning) FeedRefresh();
    }
    void FeedRefresh() {
        if (feedPaint != null && (FeedOnPage || (page == "settings" && settingsQuery.Length > 0))) feedPaint();
        string waiting = UpdateWaiting;
        bool said = waiting == feedShown, played = feedReady == feedPlayed;
        feedShown = waiting; feedPlayed = feedReady;
        if (!said && !railSetup) {
            bool held = navigation.ContainsKey("news") && navigation["news"].IsKeyboardFocused;
            KeepFocus(RefreshRail);
            if (held) FocusLater(navigation["news"]);
        }
        if (!said || !played) SayPlay();
    }
    void FeedUnprompt() { if (feedToast != null && feedToast.Parent != null) Dismiss(feedToast); }
    void FeedChannel(string channel) {
        if (channel == UpdateFeed.ChannelFor(Product.Version,prefs)) return;
        prefs.TakeChannel(channel);
        changelog = null; feedResult = null; feedHeld = null; feedVersion = null; feedAsked = false; feedLast = DateTime.MinValue; feedTurn++;
        if (demo) return;
        Persist();
        string ready = FeedStaged();
        if (ready != feedReady) FeedUnprompt();
        feedReady = ready;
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
        if (!feedRunning) { feedAsked = false; if (more) FeedCheck(false); }
        else if (choice == 0) feedAgain = true;
        else if (!feedAsked) FeedHold();
    }
    static bool Stuck(FeedResult r) { return r.Version != null && r.Error is Problem && (r.Error.Message == "updateNoRoom" || r.Error.Message == UpdateFeed.Held); }
    string FeedReason(FeedResult r) {
        if (r == null || r.Error == null) return null;
        if (!(r.Error is Problem)) return Follow(T("updateHelperFailed"),Files.Reason(r.Error));
        if (r.Error.Message == "updateFolderUnwritable") return Follow(T("updateClosed",Unbroken((string)((Problem)r.Error).Args[0])),T(BySetup ? "updateClosedSetup" : "updateClosedMove"));
        return locale.Error(r.Error);
    }

    internal FeedView FeedNow() {
        if (demo) return demoFeed ?? FeedAs(FeedPhase.Current,null,T("updateUpToDate",IndicaUpdate.Display(Product.Version)),T("updateLastCheck",Locale.Clock(Demo.Clock.ToLocalTime())));
        if (feedReady != null) return FeedAs(FeedPhase.Ready,feedReady,T("updateReadyTitle",IndicaUpdate.Display(feedReady)),UpdateReadyText());
        if (!FeedOn) return FeedAs(FeedPhase.Off,null,T("updateOff"),T("updateOffHint"));
        if (feedRunning) {
            if (feedStop && feedHeld != null) {
                var ending = FeedAs(FeedPhase.Available,feedHeld,T("updateAvailable",IndicaUpdate.Display(feedHeld)),FeedHave(feedGot)); ending.Ending = true;
                return ending;
            }
            if (feedVersion != null) {
                if (feedSize > 0 && feedGot >= feedSize) return FeedAs(FeedPhase.Preparing,feedVersion,T("updatePreparing",IndicaUpdate.Display(feedVersion)),null);
                var loading = FeedAs(FeedPhase.Downloading,feedVersion,T("updateDownloading",IndicaUpdate.Display(feedVersion)),FeedAmount(DateTime.UtcNow));
                loading.Fraction = feedSize > 0 ? Math.Min(1,(double)feedGot / feedSize) : 0;
                return loading;
            }
            if (feedManual || feedAsked || feedResult == null) return FeedAs(FeedPhase.Checking,null,T("updateChecking"),null);
        }
        var r = feedResult;
        if (r == null) return FeedAs(FeedPhase.Idle,null,"Indica " + IndicaUpdate.Display(Product.Version),T("updateNotChecked"));
        switch (r.Outcome) {
            case UpdateFeed.Available: case UpdateFeed.Stopped:
                return FeedAs(FeedPhase.Available,r.Version,T("updateAvailable",IndicaUpdate.Display(r.Version)),r.Cause == null ? FeedHave(r.Have) : T(r.Cause == UpdateFeed.Left ? "updateLeft" : "updateUndone"));
            case UpdateFeed.Unwritable:
                return FeedAs(FeedPhase.Unwritable,r.Version,T("updateAvailable",IndicaUpdate.Display(r.Version)),FeedReason(r));
            case UpdateFeed.Absent:
                return FeedAs(FeedPhase.Absent,r.Version,T("updateAnnounced",IndicaUpdate.Display(r.Version)),T("updateAnnouncedHint"));
            case UpdateFeed.Refused:
                return Stuck(r) ? FeedAs(FeedPhase.Available,r.Version,T("updateAvailable",IndicaUpdate.Display(r.Version)),FeedReason(r)) : FeedAs(FeedPhase.Refused,r.Version,T("updateRefused"),FeedReason(r));
            case UpdateFeed.Unreachable:
                string why = T("updateWhy." + (r.Cause ?? UpdateFeed.Offline)), link = FeedLink(r);
                if (link != null) why = Follow(why,FeedDirect());
                if (r.Cause == UpdateFeed.Crowded) why = Follow(why,T(feedAsked || (r.Version == null ? prefs.updateChecks : FeedAlone) ? "updateAgain" : "updateAgainYourself",Locale.Clock(feedNext.AddSeconds(59).ToLocalTime())));
                bool open = r.Cause == UpdateFeed.Login || r.Cause == UpdateFeed.Hidden;
                var none = r.Version != null ? FeedAs(FeedPhase.Available,r.Version,T("updateAvailable",IndicaUpdate.Display(r.Version)),r.Have > 0 ? Follow(why,FeedHave(r.Have)) : why)
                    : FeedAs(FeedPhase.Unreachable,null,T("updateUnreachable"),Follow(why,T("updateKeeps",IndicaUpdate.Display(Product.Version))));
                none.Page = open; none.Link = link;
                return none;
            case UpdateFeed.Off:
                return FeedAs(FeedPhase.Off,null,T("updateOff"),T("updateOffHint"));
            case UpdateFeed.Skipped:
                return FeedAs(FeedPhase.Idle,null,"Indica " + IndicaUpdate.Display(Product.Version),T("updateNotChecked"));
            default:
                return FeedAs(FeedPhase.Current,null,T("updateUpToDate",IndicaUpdate.Display(Product.Version)),FeedWhen());
        }
    }
    static FeedView FeedAs(FeedPhase phase,string version,string title,string line) { return new FeedView { Phase = phase, Version = version, Title = title, Line = line }; }
    string FeedHave(long bytes) { return bytes > 0 ? T("updatePartly",Size(bytes)) : null; }
    static string FeedLink(FeedResult r) { return null; }
    string FeedDirect() { return T(BySetup ? "updateDirectSetup" : "updateDirectPackage"); }
    string FeedWhen() {
        if (feedResult == null || feedResult.When == default(DateTime)) return null;
        var at = feedResult.When.ToLocalTime();
        return T("updateLastCheck",at.Date == DateTime.Now.Date ? Locale.Clock(at) : locale.RunDate(feedResult.When,DateTime.Now));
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
        FeedUnprompt();
        feedToast = Toast(T("updateReadyTitle",IndicaUpdate.Display(feedReady)),UpdateReadyText(),"update",Btn(T("updateRestart"),delegate { FeedRestart(); },"Primary",GlyphOf(0xE72C)),true);
        if (tray != null && !IsVisible) {
            try { tray.ShowBalloonTip(8000,T("updateReadyTitle",IndicaUpdate.Display(feedReady)),UpdateReadyText(),System.Windows.Forms.ToolTipIcon.Info); }
            catch (Exception e) { if (!(e is ArgumentException || e is InvalidOperationException)) throw; }
        }
    }
    internal bool FeedRestart() {
        if (demo || feedReady == null) return false;
        if (UpdateWork.Busy || working) { Toast(T("updateLater"),T("updateBusy"),"info"); FeedPrompt(); return false; }
        var store = UpdateStore.Current;
        string tag = "v" + feedReady;
        if (store.Ready(tag) == null) {
            FeedUnprompt();
            Toast(T("updateLost",IndicaUpdate.Display(feedReady)),null,"info");
            feedReady = null;
            FeedCheck(true,true);
            return false;
        }
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Update: Indica " + IndicaUpdate.Display(feedReady) + " is applied by the helper; the launcher closes and starts again");
        try { UpdateFeed.StartHelper(store,tag); }
        catch (Exception e) {
            if (!(Diagnostics.Unavailable(e) || e is ArgumentException || e is System.ComponentModel.Win32Exception)) throw;
            Toast(T("failedTitle"),T("updateHelperFailed") + "\n" + (e is Problem ? locale.Error(e) : e.Message),"error");
            return false;
        }
        if (UpdateFeed.HelperProbe != null) return true;
        ExitStatus = 0; Close();
        return true;
    }
}
}
