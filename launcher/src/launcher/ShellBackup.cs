// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    string backupPicked;
    void AutoBackup(string reason) {
        if (demo) return;
        try { SettingsBackup.Write(home,prefs,reason); }
        catch (Exception e) {
            if (!Diagnostics.Unavailable(e)) throw;
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Settings backup not written: " + e.GetType().Name + ": " + e.Message);
        }
    }
    string BackupLabel(SettingsBackup.Item item) {
        string when = item.Created;
        DateTime parsed;
        if (DateTime.TryParse(item.Created,System.Globalization.CultureInfo.InvariantCulture,System.Globalization.DateTimeStyles.RoundtripKind,out parsed))
            when = parsed.ToLocalTime().ToString("g",locale.Culture);
        string reasonKey = item.Reason == null ? null : "backupReason." + item.Reason;
        string reason = reasonKey != null && locale.Strings.ContainsKey(reasonKey) ? T(reasonKey) : T("backupReason.manual");
        return T("backupLine",when,reason);
    }
    void AskBackupRestore(List<SettingsBackup.Item> items,string file) {
        if (items.Count == 0 || file == null) return;
        string name = Path.GetFileName(file);
        Ask(T("backupRestoreTitle"),T("backupRestoreBody",name),T("backupRestore"),delegate {
            try {
                prefs = SettingsBackup.Restore(home,prefs,file);
                SharedWritten();
                SettingsChangedOutside();
                Toast(T("backupRestored"),name,"success");
            } catch (Exception e) {
                if (!Diagnostics.Unavailable(e)) throw;
                Toast(T("failedTitle"),locale.Error(e),"error");
            }
            RenderPage(false); UpdateStatus();
        });
    }
    void BackupRows(Panel panel) {
        var list = RowGroup(panel,T("settingsBackup"));
        List<SettingsBackup.Item> items;
        try { items = SettingsBackup.List(home).Where(i => i.Valid).ToList(); }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; items = new List<SettingsBackup.Item>(); }
        if (items.Count > 0 && (backupPicked == null || !items.Any(i => i.File == backupPicked))) backupPicked = items[0].File;
        var now = RowButton(T("backupNow"),delegate {
            try {
                string file = SettingsBackup.Write(home,prefs,"manual");
                backupPicked = file;
                Toast(T("backupCreated"),Path.GetFileName(file),"success");
            } catch (Exception e) {
                if (!Diagnostics.Unavailable(e)) throw;
                Toast(T("failedTitle"),locale.Error(e),"error");
            }
            RenderPage(false);
        },"Button");
        SettingLine(list,T("settingsBackup"),now,T("settingsBackupHint"));
        var latest = RowButton(T("backupRestore"),delegate { if (items.Count > 0) AskBackupRestore(items,items[0].File); },"Button");
        latest.IsEnabled = items.Count > 0;
        SettingLine(list,T("backupRestoreTitle"),latest,T("backupRestoreBody",items.Count == 0 ? T("backupNone") : BackupLabel(items[0])));
        var labels = items.Count == 0 ? new[]{ T("backupNone") } : items.Select(BackupLabel).ToArray();
        int selected = items.Count == 0 ? 0 : Math.Max(0,items.FindIndex(i => i.File == backupPicked));
        var choose = Dropdown(T("backupChoose"),labels,selected,delegate(int i) {
            if (i < 0 || i >= items.Count) return;
            backupPicked = items[i].File;
            AskBackupRestore(items,backupPicked);
        });
        choose.IsEnabled = items.Count > 0;
        SettingLine(list,T("backupChoose"),choose,null);
    }
}
}
