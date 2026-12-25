// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    int safetyTarget;
    string safetyResult;

    bool SafetyTarget(out GameEntry game,out string targetHome,out string label) {
        var library = prefs.library ?? new List<GameEntry>();
        if (safetyTarget > 0 && safetyTarget - 1 < library.Count) {
            game = library[safetyTarget - 1];
            targetHome = LaunchDefaults.TitleFolder(home,game);
            label = String.IsNullOrEmpty(game.Title) ? T("stockTargetAll") : game.Title;
            return true;
        }
        safetyTarget = 0;
        game = null;
        targetHome = home;
        label = T("stockTargetAll");
        return false;
    }
    string SafetySummary(List<StockBackup> results) {
        if (results.Count == 0) return T("stockNothingToRepair");
        int backups = results.Count(r => r.Backup != null);
        return T("stockRepairCount",results.Count.ToString(locale.Culture)) + " · " + (backups > 0 ? T("stockBackupsKept",backups.ToString(locale.Culture)) : T("stockBackupsNone"));
    }
    void SafetyRepairAction() {
        GameEntry game; string targetHome, label;
        SafetyTarget(out game,out targetHome,out label);
        Ask(T("stockRepairAskTitle"),T("stockRepairAskBody",label),T("stockRepairDo"),delegate {
            List<StockBackup> results;
            try { results = Safety.RepairStockGraphics(home,prefs,game); }
            catch (Exception e) {
                if (!Diagnostics.Unavailable(e)) throw;
                Toast(T("failedTitle"),locale.Error(e),"error");
                safetyResult = T("stockRepairFailed");
                RefreshSection();
                return;
            }
            safetyResult = SafetySummary(results);
            Toast(T(results.Count > 0 ? "stockRepairDone" : "stockRepairNothingTitle"),results.Count > 0 ? safetyResult : T("stockNothingToRepair"),results.Count > 0 ? "success" : "info");
            RefreshSection();
        });
    }
    void SafetyRestoreAction() {
        GameEntry game; string targetHome, label;
        bool all = !SafetyTarget(out game,out targetHome,out label);
        int pending = all ? Safety.StockBackupHomes(home).Count : Safety.StockBackups(targetHome).Count;
        if (pending == 0) {
            safetyResult = T("stockRestoreNone");
            Toast(T("stockRestoreNone"),null,"info");
            RefreshSection();
            return;
        }
        Ask(T("stockRestoreAskTitle"),T("stockRestoreAskBody",label),T("stockRestoreDo"),delegate {
            List<StockRestoreResult> results;
            if (all) results = Safety.RestoreAllStockGraphics(home);
            else {
                results = new List<StockRestoreResult>();
                var backups = Safety.StockBackups(targetHome);
                if (backups.Count > 0) {
                    bool single = false;
                    try { single = Safety.RestoreStockGraphics(targetHome,backups[0]); }
                    catch (Exception e) { if (e is OutOfMemoryException) throw; single = false; }
                    results.Add(new StockRestoreResult { SettingsHome = targetHome, Backup = backups[0], Restored = single });
                }
            }
            int restored = results.Count(r => r.Restored), failed = results.Count(r => !r.Restored);
            if (restored == 0 && failed == 0) { safetyResult = T("stockRestoreNone"); Toast(T("stockRestoreNone"),null,"info"); }
            else if (failed > 0) {
                string partial = T("stockRestorePartial",restored.ToString(locale.Culture),failed.ToString(locale.Culture));
                safetyResult = partial;
                Toast(partial,null,"error");
            } else {
                string count = T("stockRestoreCount",restored.ToString(locale.Culture));
                safetyResult = count;
                Toast(T("stockRestored"),count,"success");
            }
            RefreshSection();
        });
    }
    void SafetySection(Panel panel) {
        var safe = RowGroup(panel);
        var toggle = Switch(T("safeLaunch"),prefs.safeLaunch,true,on => {
            prefs.safeLaunch = on;
            if (!demo) Persist();
            RefreshSection();
        });
        SettingLine(safe,T("safeLaunch"),toggle,T("safeLaunchHint"));

        var repair = RowGroup(panel,T("stockRepairGroup"));
        PlainLine(repair,T("stockRepairScope"));
        var library = prefs.library ?? new List<GameEntry>();
        if (safetyTarget < 0 || safetyTarget > library.Count) safetyTarget = 0;
        string[] targets = new[]{ T("stockTargetAll") }.Concat(library.Select(g => String.IsNullOrEmpty(g.Title) ? Path.GetFileNameWithoutExtension(g.path ?? "") : g.Title)).ToArray();
        var choose = Dropdown(T("stockTarget"),targets,safetyTarget,i => { safetyTarget = i; RefreshSection(); },200);
        SettingLine(repair,T("stockTarget"),choose,null);
        PlainLine(repair,T("stockTargetHint"));
        var repairButton = RowButton(T("stockRepairDo"),delegate { SafetyRepairAction(); });
        SettingLine(repair,T("stockRepair"),repairButton,T("stockRepairHint"));
        GameEntry targetGame; string targetHome, targetLabel;
        SafetyTarget(out targetGame,out targetHome,out targetLabel);
        var restoreButton = RowButton(T("stockRestoreDo"),delegate { SafetyRestoreAction(); });
        SettingLine(repair,T("stockRestore"),restoreButton,T("stockRestoreHint"));
        string backupNote;
        if (targetGame == null) {
            int homes = Safety.StockBackupHomes(home).Count;
            backupNote = homes > 0 ? T("stockBackupReady",homes.ToString(locale.Culture)) : T("stockBackupNone");
        } else {
            var backups = Safety.StockBackups(targetHome);
            backupNote = backups.Count > 0 ? backups[0] : T("stockBackupNone");
        }
        SettingLine(repair,T("stockBackupStatus"),null,backupNote);
        SettingLine(repair,T("stockStatus"),null,safetyResult ?? T("stockStatusReady"));
    }
}
}
