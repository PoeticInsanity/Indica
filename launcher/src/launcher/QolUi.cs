// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;

namespace Coroq {
internal sealed partial class Shell {
    QolSnapshot qolSnapshot;

    void QolRowMakers(Dictionary<string,Func<RowsNow,SettingRow>> all) {
        foreach (string rowId in QolRows.All) { string id = rowId; all[id] = n => QolRow(n,id); }
    }

    QolSnapshot QolUiSnapshot() {
        QolSnapshot snapshot;
        if (demo && Qol.StoreOverride == null && Qol.ManifestOverride == null && Qol.SeedOverride == null) snapshot = QolStore.VirtualDefaults();
        else snapshot = QolStore.Refresh(true,home);
        if (snapshot != null) {
            foreach (var status in snapshot.Items) status.Conflict = QolStore.Conflict(status.Item.Id,prefs);
        }
        return snapshot;
    }

    void QolLog(string line) {
        if (home != null && Diagnostics.Enabled) Diagnostics.LauncherLog(home,line);
    }

    string QolLicenseWord(QolCatalogItem item) {
        return T(item.Id == Qol.MotelsId ? "qolLicenseMotels" : "qolLicenseHomestead");
    }
    string QolLicenseDetail(QolCatalogItem item) {
        string word = QolLicenseWord(item);
        return String.IsNullOrEmpty(item.LicenseUrl) ? word : word + " (" + item.LicenseUrl + ")";
    }

    string QolSizeText(long bytes) {
        if (bytes >= 10L * 1024 * 1024) return Math.Round(bytes / (1024.0 * 1024.0)).ToString("0",locale.Culture) + " " + T("mib");
        return Size(bytes);
    }

    string QolErrorText(QolJobView job) {
        if (job == null || String.IsNullOrEmpty(job.ErrorKey)) return null;
        if (job.ErrorKey == "qolErrorConflict") return T(job.ErrorKey,job.ErrorArg ?? "");
        return T(job.ErrorKey);
    }

    SettingRow QolRow(RowsNow n,string rowId) {
        if (rowId == QolRows.Discord) {
            var discord = new SettingRow(rowId,M("menu." + rowId),M("menu." + rowId + ".help"),SettingRow.Next);
            discord.Turn(M("off"),M("on"),prefs.qolDiscordPresence,delegate(bool on) { SetQolDiscordPresence(on); });
            discord.Note(T("discordGameHint"));
            return discord;
        }
        if (qolSnapshot == null) qolSnapshot = QolUiSnapshot();
        QolStatus status = qolSnapshot == null ? null : qolSnapshot.ForRow(rowId);
        if (status == null) return null;
        QolCatalogItem item = status.Item;
        QolJobView job = status.Job;
        bool busy = job != null && job.Busy;
        int percent = busy ? job.Percent : 0;
        string label = M("menu." + rowId);
        if (busy) label = label + " (" + T("qolDownloading",percent) + ")";
        var row = new SettingRow(rowId,label,M("menu." + rowId + ".help"),SettingRow.Next);
        row.Turn(M("off"),M("on"),status.Enabled,delegate(bool on) { QolToggle(rowId,on); });
        if (busy) row.Locked(T("qolDownloading",percent));
        QolUpdateRowInfo update = item.DownloadOnly ? QolUpdateUi.Evaluate(status,prefs,current,Qol.StoreRoot) : null;
        if (item.DownloadOnly) {
            row.Note(T("qolCredit",item.Credit));
            row.Note(T("qolLicenseLine",QolLicenseDetail(item)));
            row.Note(T("qolProjectLink",item.CreditUrl));
            row.Note(T("qolSizeLine",QolSizeText(item.AssetSize),QolSizeText(item.ExtractedBytes)));
        }
        if (update != null) {
            foreach (QolUpdateLine line in update.Notes) row.Note(T(line.Key,line.Args));
        }
        string warning = null;
        string healthKey = status.ErrorKey;
        if (!item.DownloadOnly && (healthKey == "qolStatusMissing" || healthKey == "qolStatusDamaged")) healthKey = "qolStatusLiveUnrepaired";
        if (job != null && !String.IsNullOrEmpty(job.ErrorKey)) warning = QolErrorText(job);
        else if (status.Enabled && !String.IsNullOrEmpty(status.Conflict)) warning = T("qolErrorConflict",status.Conflict);
        else if (!status.Healthy && !String.IsNullOrEmpty(healthKey)) {
            if (!item.DownloadOnly || healthKey != "qolStatusMissing" || status.Enabled) warning = T(healthKey);
        }
        if (!busy && !String.IsNullOrEmpty(warning)) row.Warns(warning);
        if (update != null) {
            foreach (QolUpdateLine line in update.Warnings) row.Warns(T(line.Key,line.Args));
        }
        if (busy) row.Note(T("qolDownloading",percent));
        else if (item.DownloadOnly) {
            if (!status.Installed) row.Note(T("qolStatusMissing"));
            else if (!status.Healthy) row.Note(T(status.ErrorKey ?? "qolStatusDamaged"));
        }
        if (update != null && !busy) {
            string stateId = QolRows.StateId(rowId);
            Action updateAct = null, rollbackAct = null;
            if (update.UpdateAction && update.Target != null) updateAct = delegate { QolAskUpdate(stateId,update); };
            if (update.RollbackAction && update.Retained != null) rollbackAct = delegate { QolAskRollback(stateId,update); };
            if (updateAct != null || rollbackAct != null) {
                if (updateAct != null)
                    row.Fixes(T("qolUpdateAction",update.TargetVersion),updateAct,
                        rollbackAct == null ? null : T("qolRollbackAction",update.RetainedVersion),rollbackAct);
                else
                    row.Fixes(T("qolRollbackAction",update.RetainedVersion),rollbackAct);
            }
        }
        return row;
    }

    void QolToggle(string rowId,bool on) {
        string stateId = QolRows.StateId(rowId);
        if (!QolRows.IsNative(stateId)) {
            if (on) {
                string clash = QolStore.Conflict(stateId,prefs);
                if (!String.IsNullOrEmpty(clash)) {
                    QolJobs.Fail(stateId,"qolErrorConflict",clash,"user mod or script hook conflicts with " + clash);
                    QolLog("QoL: " + stateId + " not enabled: a user mod or script hook conflicts with " + clash);
                    RefreshSection(); return;
                }
            }
            QolJobs.ClearError(stateId);
            QolStore.SetEnabled(stateId,on,home);
            QolLog("QoL: " + stateId + (on ? " enabled" : " disabled"));
            RefreshSection();
            return;
        }
        if (!on) {
            QolJobs.ClearError(stateId);
            QolStore.SetEnabled(stateId,false,home);
            QolLog("QoL: " + stateId + " disabled; installed files kept");
            RefreshSection();
            return;
        }
        string conflict = QolStore.Conflict(stateId,prefs);
        if (!String.IsNullOrEmpty(conflict)) {
            QolJobs.Fail(stateId,"qolErrorConflict",conflict,"user mod or script hook conflicts with " + conflict);
            QolLog("QoL: " + stateId + " not enabled: a user mod or script hook conflicts with " + conflict);
            RefreshSection(); return;
        }
        if (QolJobs.Busy(stateId)) return;
        if (qolSnapshot == null) qolSnapshot = QolUiSnapshot();
        QolStatus status = qolSnapshot == null ? null : qolSnapshot.Get(stateId);
        if (status == null) { qolSnapshot = QolUiSnapshot(); status = qolSnapshot == null ? null : qolSnapshot.Get(stateId); }
        if (status != null && status.Installed && status.Healthy) {
            QolJobs.ClearError(stateId);
            QolStore.SetEnabled(stateId,true,home);
            QolLog("QoL: " + stateId + " enabled from verified installed files");
            RefreshSection(); return;
        }
        QolCatalogItem item = status == null ? null : status.Item;
        if (item == null) { RefreshSection(); return; }
        if (qolSnapshot == null || qolSnapshot.Catalog == null || !qolSnapshot.Catalog.ManifestOk || !item.RuntimePinValid) {
            QolJobs.Fail(stateId,"qolErrorManifest",null,"QoL manifest is missing or invalid");
            QolLog("QoL: " + stateId + " not downloaded: the QoL manifest is missing or invalid");
            RefreshSection(); return;
        }
        string label = M("menu." + rowId);
        string body = T("qolDownloadConfirm",item.Credit,T("qolSizeLine",QolSizeText(item.AssetSize),QolSizeText(item.ExtractedBytes)),QolLicenseDetail(item),item.AssetUrl);
        Ask(label,body,T("qolDownload"),delegate { StartQolDownload(item); },false,delegate { RefreshSection(); });
    }

    void StartQolDownload(QolCatalogItem item) {
        if (item == null || QolJobs.Busy(item.Id)) return;
        QolLog("QoL: downloading " + item.Id + " " + item.Version + " from " + item.AssetUrl);
        bool started = QolJobs.Start(item.Id,item,delegate(int percent) {
            if (Dispatcher != null) Dispatcher.BeginInvoke(new Action(delegate { if (SettingsShown && settingPage == "system") Guard(RefreshSection); }));
        },delegate(QolInstallOutcome outcome) {
            if (outcome.Ok) QolLog("QoL: installed " + item.Id + " " + item.Version + " from the official release");
            else QolLog("QoL: " + item.Id + " download failed: " + outcome.ErrorKey + (String.IsNullOrEmpty(outcome.Detail) ? "" : " (" + outcome.Detail + ")"));
            if (Dispatcher != null) Dispatcher.BeginInvoke(new Action(delegate { if (SettingsShown && settingPage == "system") Guard(RefreshSection); }));
        });
        if (started) RefreshSection();
    }

    QolUpdateRowInfo QolFreshUpdate(string stateId) {
        if (qolSnapshot == null) qolSnapshot = QolUiSnapshot();
        QolStatus status = qolSnapshot == null ? null : qolSnapshot.Get(stateId);
        return QolUpdateUi.Evaluate(status,prefs,current,Qol.StoreRoot);
    }

    void QolAskUpdate(string stateId,QolUpdateRowInfo info) {
        if (QolJobs.Busy(stateId) || info == null || !info.UpdateAction || info.Target == null) return;
        QolUpdateRowInfo fresh = QolFreshUpdate(stateId);
        if (!fresh.UpdateAction || fresh.Target == null || fresh.Offer == null) { RefreshSection(); return; }
        OfficialModRelease release = fresh.Target;
        string license = release.LicenseName ?? "";
        if (qolSnapshot != null && qolSnapshot.Catalog != null) {
            QolCatalogItem currentItem;
            if (qolSnapshot.Catalog.ById.TryGetValue(stateId,out currentItem) && !String.IsNullOrEmpty(currentItem.LicenseUrl))
                license = (license.Length == 0 ? "" : license + " ") + "(" + currentItem.LicenseUrl + ")";
        }
        string body = QolUpdateUi.UpdateConfirmBody(locale,fresh,license,QolSizeText(release.AssetSize));
        Ask(M("menu." + QolRows.RowId(stateId)),body,T("qolUpdateAction",release.Version),
            delegate { StartQolUpdateJob(stateId,fresh); },false,delegate { RefreshSection(); });
    }

    void StartQolUpdateJob(string stateId,QolUpdateRowInfo fresh) {
        if (fresh == null || fresh.Offer == null || fresh.Target == null || !fresh.UpdateAction || QolJobs.Busy(stateId)) return;
        string storeRoot = Qol.StoreRoot;
        OfficialModRelease release = fresh.Target;
        OfficialUpdateOffer offer = fresh.Offer;
        List<ModConflict> conflicts = ModInventory.ConflictsFor(storeRoot,release.AddonId,prefs,current);
        if (QolJobs.Busy(stateId)) return;
        QolLog("QoL: updating " + stateId + " to " + release.Version + " from " + release.AssetUrl);
        bool started = QolJobs.StartUpdate(stateId,
            delegate(Action<int> report) { return QolUpdateUi.ExecuteUpdate(storeRoot,offer,release,true,conflicts,report); },
            delegate(int percent) {
                if (Dispatcher != null) Dispatcher.BeginInvoke(new Action(delegate { if (SettingsShown && settingPage == "system") Guard(RefreshSection); }));
            },
            delegate(QolInstallOutcome outcome) {
                if (outcome != null && outcome.Ok) QolLog("QoL: updated " + stateId + " to " + release.Version + " from the official release");
                else QolLog("QoL: " + stateId + " update failed: " + (outcome == null ? "none" : outcome.ErrorKey + (String.IsNullOrEmpty(outcome.Detail) ? "" : " (" + outcome.Detail + ")")));
                if (Dispatcher != null) Dispatcher.BeginInvoke(new Action(delegate {
                    if (outcome != null && outcome.Ok) Toast(T("qolUpdateDone",release.Version),null,"success");
                    else Toast(T("qolUpdateFailedTitle"),QolErrorText(QolJobs.Get(stateId)) ?? T("qolErrorUpdateFailed"),"error");
                    if (SettingsShown && settingPage == "system") Guard(RefreshSection);
                }));
            });
        if (started) RefreshSection();
    }

    void QolAskRollback(string stateId,QolUpdateRowInfo info) {
        if (QolJobs.Busy(stateId) || info == null || !info.RollbackAction || info.Retained == null) return;
        QolUpdateRowInfo fresh = QolFreshUpdate(stateId);
        if (!fresh.RollbackAction || fresh.Retained == null) { RefreshSection(); return; }
        Ask(M("menu." + QolRows.RowId(stateId)),QolUpdateUi.RollbackConfirmBody(locale,fresh),
            T("qolRollbackAction",fresh.RetainedVersion),delegate { StartQolRollbackJob(stateId,fresh); },false,delegate { RefreshSection(); });
    }

    void StartQolRollbackJob(string stateId,QolUpdateRowInfo fresh) {
        if (fresh == null || !fresh.RollbackAction || QolJobs.Busy(stateId)) return;
        string storeRoot = Qol.StoreRoot;
        string retainedVersion = fresh.RetainedVersion;
        QolLog("QoL: rolling back " + stateId + " to retained " + retainedVersion);
        bool started = QolJobs.StartUpdate(stateId,
            delegate(Action<int> report) { return QolUpdateUi.ExecuteRollback(storeRoot,stateId,true,report); },
            delegate(int percent) {
                if (Dispatcher != null) Dispatcher.BeginInvoke(new Action(delegate { if (SettingsShown && settingPage == "system") Guard(RefreshSection); }));
            },
            delegate(QolInstallOutcome outcome) {
                if (outcome != null && outcome.Ok) QolLog("QoL: rolled back " + stateId + " to " + retainedVersion);
                else QolLog("QoL: " + stateId + " rollback failed: " + (outcome == null ? "none" : outcome.ErrorKey + (String.IsNullOrEmpty(outcome.Detail) ? "" : " (" + outcome.Detail + ")")));
                if (Dispatcher != null) Dispatcher.BeginInvoke(new Action(delegate {
                    if (outcome != null && outcome.Ok) Toast(T("qolRollbackDone",retainedVersion),null,"success");
                    else Toast(T("qolRollbackFailedTitle"),QolErrorText(QolJobs.Get(stateId)) ?? T("qolErrorRollbackFailed"),"error");
                    if (SettingsShown && settingPage == "system") Guard(RefreshSection);
                }));
            });
        if (started) RefreshSection();
    }
}
}
