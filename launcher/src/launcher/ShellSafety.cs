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
                safetyResult = T("stockRestoreFailed");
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
        SafetyTarget(out game,out targetHome,out label);
        var backups = Safety.StockBackups(targetHome);
        if (backups.Count == 0) {
            safetyResult = T("stockRestoreNone");
            Toast(T("stockRestoreNone"),null,"info");
            RefreshSection();
            return;
        }
        string latest = backups[0];
        Ask(T("stockRestoreAskTitle"),T("stockRestoreAskBody",label),T("stockRestoreDo"),delegate {
            bool ok = Safety.RestoreStockGraphics(targetHome,latest);
            safetyResult = ok ? T("stockRestored") : T("stockRestoreFailed");
            Toast(ok ? T("stockRestored") : T("stockRestoreFailed"),Path.GetFileName(latest),ok ? "success" : "error");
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
        var backups = Safety.StockBackups(targetHome);
        var restoreButton = RowButton(T("stockRestoreDo"),delegate { SafetyRestoreAction(); });
        SettingLine(repair,T("stockRestore"),restoreButton,T("stockRestoreHint"));
        SettingLine(repair,T("stockBackupStatus"),null,backups.Count > 0 ? backups[0] : T("stockBackupNone"));
        SettingLine(repair,T("stockStatus"),null,safetyResult ?? T("stockStatusReady"));
    }
}
}
