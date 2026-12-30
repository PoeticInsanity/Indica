// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Threading;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal event Action<RepairState> RepairChanged;
    internal static string RepairInstallProbe;
    internal static Action<ProcessStartInfo> RestartProbe;
    const int NamesShown = 3;
    static readonly string[] PageHelps = {"repairUnlisted","repairAbsent","repairUnreachable","repairRefused","repairUnwritable","repairFailed"},
        AgainHelps = {"repairUnreachable","repairNoRoom","repairLocked","repairFailed"};
    RepairState repairs = new RepairState();
    volatile bool repairStop;
    bool repairSwaps;
    Border repairToast, repairEnd;
    TextBlock repairLine;

    internal RepairState Repairs { get { return repairs; } }
    static string RepairInstall { get { string at = RepairInstallProbe ?? Product.Base; return at.Length > 3 ? at.TrimEnd('\\') : at; } }

    internal void CheckFiles() { StartRepair(false); }
    internal void RepairFiles() { StartRepair(true); }
    internal void StopRepair() { repairStop = true; }
    void RepairEngine() { RepairFiles(); }

    void StartRepair(bool replace) {
        if (demo || CliRun != null || repairs.Busy) return;
        if (playing || working) { if (replace) Toast(T("repairTitle"),T("repairLater"),"info"); return; }
        if (repairs.Restart && !repairs.Broken) { if (replace) RepairDone(); return; }
        if (replace) EndRepairToast(null);
        repairStop = false;
        var work = new FileRepair { Install = RepairInstall, Version = Product.Version, Channel = UpdateFeed.ChannelFor(Product.Version,prefs), Store = new UpdateStore(Updater.Root,RepairInstall),
            Source = UpdateFeed.Enabled ? UpdateSource.Current : null, Stop = () => repairStop || Dispatcher.HasShutdownStarted,
            Begin = () => (bool)Dispatcher.Invoke(new Func<bool>(RepairMayBegin)),
            Said = s => Dispatcher.BeginInvoke(new Action(delegate { Guard(delegate { RepairSaid(s); }); })),
            Log = line => { if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Repair: " + line); } };
        if (replace) {
            repairLine = Text(T("repairChecking"),13,P("Muted"));
            repairToast = Toast(T("repairTitle"),null,"info",null,true,Btn(T("cancel"),StopRepair),repairLine);
        }
        repairs = new RepairState { Phase = RepairPhase.Checking };
        SayRepair();
        new Thread(() => {
            Exception failure = null;
            try { if (replace) work.Run(); else work.Check(); }
            catch (Exception e) { if (e is OutOfMemoryException) throw; failure = e; }
            Dispatcher.BeginInvoke(new Action(delegate { Guard(delegate { RepairEnded(replace,failure); }); }));
        }) { IsBackground = true, Priority = ThreadPriority.BelowNormal, Name = "repair" }.Start();
    }
    bool RepairHolds { get { return repairSwaps || repairs.Phase == RepairPhase.Waiting; } }
    bool RepairMayBegin() {
        if (warmGame != null && !warmSkip) {
            warmYield = true; warmSkip = true;
            ShadersLog("The preparation of " + warmGame.Title + " gives way to the repair of the files");
            RefreshWarm(); UpdateWarm();
        }
        if (playing || working || warmGame != null || (EnginePidsProbe != null ? EnginePidsProbe() : Product.EnginePids()).Any()) return false;
        repairSwaps = working = true;
        return true;
    }
    void RepairSaid(RepairState s) {
        s.Why = s.Reason == null ? null : RepairWhy(s.Reason);
        bool other = s.Phase != repairs.Phase;
        repairs = s;
        if (repairLine != null) repairLine.Text = RepairWord(s);
        SayRepair();
        if (other) SayChecks();
    }
    void SayRepair() { if (RepairChanged != null) RepairChanged(repairs); }
    void RepairEnded(bool replace,Exception failure) {
        if (repairSwaps) repairSwaps = working = false;
        if (failure != null) {
            LogFiles.LauncherCrash(failure,"repair");
            RepairSaid(new RepairState { Phase = RepairPhase.Failed, Missing = repairs.Missing, Changed = repairs.Changed, Reason = new Problem("repairFailed",Files.Reason(failure)) });
        }
        if (repairToast != null) { Dismiss(repairToast); repairToast = null; repairLine = null; }
        engineChecked = DateTime.MinValue;
        if (replace) {
            if (repairs.Phase == RepairPhase.Done) RepairDone();
            else if (repairs.Phase == RepairPhase.Sound) Toast(T("repairTitle"),T("repairSound"),"success");
            else if (repairs.Phase == RepairPhase.Failed) RepairFailed();
        }
        SayRepair(); SayChecks();
        KeepFocus(delegate { RenderPage(false); }); UpdateStatus();
        GoOnPreparing();
    }
    void EndRepairToast(Border next) {
        if (repairEnd != null) Dismiss(repairEnd);
        repairEnd = next;
    }
    void RepairFailed() {
        var broken = repairs.Missing.Concat(repairs.Changed).ToList();
        string key = repairs.Reason.Message;
        var again = AgainHelps.Contains(key) ? Btn(T("pageRetry"),RepairFiles,"Primary") : null;
        var release = PageHelps.Contains(key) ? ReleaseButton(again == null ? "Primary" : "Button") : null;
        EndRepairToast(Toast(T("repairFailedTitle"),repairs.Broken ? RepairWord(repairs) + "\n" + repairs.Why + "\n" + FileNames(broken) : repairs.Why,"error",again,true,release));
    }
    void RepairDone() {
        EndRepairToast(Toast(T("repairDone",Grouped(repairs.Replaced.Count)),FileNames(repairs.Replaced) + (repairs.Restart ? "\n" + T("repairRestart") : ""),"success",
            repairs.Restart ? Btn(T("updateRestart"),RestartRepaired,"Primary",GlyphOf(0xE72C)) : null,repairs.Restart));
    }
    internal void RestartRepaired() {
        if (demo) return;
        if (UpdateWork.Busy || working) { Toast(T("updateLater"),T("updateBusy"),"info"); return; }
        StartAgain("--after-agent " + ReopenWhere());
    }
    void StartAgain(string arguments) {
        var start = new ProcessStartInfo(Path.Combine(RepairInstall,ProductNames.Desktop),arguments + " " + Process.GetCurrentProcess().Id.ToString(CultureInfo.InvariantCulture)) {
            UseShellExecute = false, WorkingDirectory = RepairInstall };
        if (RestartProbe != null) { RestartProbe(start); return; }
        using (Process.Start(start)) {}
        ExitStatus = 0; Close();
    }

    internal string RepairWord(RepairState s) {
        switch (s.Phase) {
            case RepairPhase.Checking: return T("repairChecking");
            case RepairPhase.Fetching: return T("repairFetching",s.Percent.HasValue ? Percent(s.Percent.Value * 100) : "").Trim();
            case RepairPhase.Waiting: return T("repairWaiting");
            case RepairPhase.Replacing: return T("repairReplacing");
            case RepairPhase.Sound: return T("filesComplete");
            case RepairPhase.Done: return T("repairDone",Grouped(s.Replaced.Count));
            default:
                if (!s.Broken) return s.Phase == RepairPhase.Failed ? T("repairFailedTitle") : "";
                return s.Changed.Count == 0 ? T("repairMissing",Grouped(s.Missing.Count)) : s.Missing.Count == 0 ? T("repairChanged",Grouped(s.Changed.Count))
                    : T("repairBoth",Grouped(s.Missing.Count),Grouped(s.Changed.Count));
        }
    }
    string RepairWhy(Problem reason) {
        string words = locale.Error(reason);
        if (!PageHelps.Contains(reason.Message)) return words;
        if (reason.Message == "repairUnwritable") return Follow(words,ClosedFolderHelp());
        return Follow(words,T(reason.Message == "repairUnreachable" ? BySetup ? "repairInstallerElse" : "repairPackageElse" : BySetup ? "repairInstaller" : "repairPackage"));
    }
    static bool BySetup { get { return WindowsEntry.Installed(RepairInstall); } }
    internal string ClosedFolderHelp() { return T(BySetup ? "repairAllow" : "repairElsewhere"); }
    internal static string FileNames(IList<string> names) {
        return String.Join("\n",names.Take(NamesShown)) + (names.Count > NamesShown ? "\n+ " + (names.Count - NamesShown).ToString(CultureInfo.InvariantCulture) : "");
    }
}
}
