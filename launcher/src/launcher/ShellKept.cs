// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    Kept keptVersion;
    Kept demoKept;

    void LookForKept() {
        if (demo || CliRun != null) return;
        var worker = new System.Threading.Thread(() => {
            Kept found = null;
            string failure = null;
            try {
                var until = DateTime.UtcNow.AddSeconds(60);
                while (KeptVersion.Settling(UpdateStore.Current) && DateTime.UtcNow < until) System.Threading.Thread.Sleep(250);
                WindowsEntry.Follow(Microsoft.Win32.Registry.CurrentUser,Microsoft.Win32.Registry.LocalMachine,Product.Base.TrimEnd('\\'),Product.Version,line => {
                    if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Installed programs of Windows: " + line);
                });
                found = KeptVersion.Find(Product.Base.TrimEnd('\\'),Product.Version,true);
            } catch (Exception e) {
                if (!(Diagnostics.Unavailable(e) || e is ArgumentException)) throw;
                failure = e.GetType().Name + ": " + e.Message;
            }
            Dispatcher.BeginInvoke(new Action(delegate {
                bool changed = (found == null) != (keptVersion == null) || (found != null && found.Version != keptVersion.Version);
                keptVersion = found;
                if (Diagnostics.Enabled && changed)
                    Diagnostics.LauncherLog(home,found != null ? "Kept version: " + found.Version + " beside the installation" : "Kept version: none" + (failure != null ? " (" + failure + ")" : ""));
                if (changed && page == "settings" && section == "updates") Guard(RefreshSection);
            }));
        }) { IsBackground = true, Priority = System.Threading.ThreadPriority.BelowNormal };
        worker.Start();
    }

    void KeptRow(Panel list) {
        var kept = demo ? demoKept : keptVersion;
        if (kept == null) return;
        var number = Release.Number(kept.Tag);
        bool older = number != null && number < ReleaseNumber.Parse(Product.Version);
        SettingLine(list,T(older ? "keptPrevious" : "keptLeft"),RowButton(T("rollbackTo",kept.Version),delegate { AskRollback(kept); }),T("keptHint"));
    }
    void AskRollback(Kept kept) {
        if (kept == null) return;
        Ask(T("rollbackAsk",kept.Version),T("rollbackAskBody"),T("rollbackConfirm"),delegate { SwitchTo(kept); });
    }
    void SwitchTo(Kept kept) {
        if (demo) return;
        if (UpdateWork.Busy || working || EngineRuns()) { Toast(T("rollbackLater"),T("rollbackBusy"),"info"); return; }
        SwitchRecord plan = null;
        bool held = false;
        var store = UpdateStore.Current;
        Work(() => Task.Run(delegate {
                try { plan = VersionSwitch.Plan(store,kept,Product.Version); }
                catch (Problem e) { held = e.Message == KeptVersion.HeldFile; throw; }
            }),
            T("rollbackChecking",kept.Version),null,delegate {
                if (held) return;
                if (plan == null) {
                    keptVersion = null;
                    if (page == "settings" && section == "updates") RefreshSection();
                    return;
                }
                if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Kept version " + plan.target + " checked: " + plan.incoming.Count + " file(s) in, " + plan.outgoing.Count + " out; the launcher closes for the switch");
                try { VersionSwitch.StartHelper(store,plan); }
                catch (Exception e) {
                    if (!(Diagnostics.Unavailable(e) || e is ArgumentException || e is System.ComponentModel.Win32Exception)) throw;
                    VersionSwitch.Drop(store);
                    Toast(T("failedTitle"),T("rollbackHelperFailed") + "\n" + e.Message,"error");
                    return;
                }
                ExitStatus = 0; Close();
            },T("rollbackVerified",kept.Version));
    }
    void SwitchOnStart() {
        if (demo) return;
        SwitchRecord r = null;
        try { r = VersionSwitch.Notice(UpdateStore.Current,Product.Version); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        if (r == null) return;
        if (r.state == "restored") Toast(T("rollbackFailedTitle"),T("rollbackFailed",r.target,UpdateReason(r.reason),r.from),"error",null,true);
        else Toast(T("rollbackDone",r.target),T("rollbackDoneBody",r.from),"info");
    }
}
}
