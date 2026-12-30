// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Threading.Tasks;

namespace Coroq {
internal sealed partial class Shell {
    readonly object settingsOrder = new object();
    Task settingsTail = Task.FromResult(0);
    static HashSet<Task> checkWrites;
    internal Action BeforeSettingsWrite;
    internal Task SettingsSaved { get { lock (settingsOrder) return settingsTail; } }

    bool settingsRefused;
    void Persist() {
        if (demo) return;
        try { WriteSettings(prefs).ContinueWith(t => SettingsWritten(t.IsFaulted ? t.Exception.GetBaseException() : null),TaskScheduler.Default); }
        catch (Exception e) { if (e is OutOfMemoryException) throw; SettingsWritten(e); }
    }
    void SettingsWritten(Exception failure) {
        lock (settingsOrder) {
            bool said = settingsRefused;
            settingsRefused = failure != null;
            if (failure == null || said) return;
        }
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Settings not written: " + failure.GetType().Name + ": " + failure.Message);
        Dispatcher.BeginInvoke(new Action(delegate {
            if (toastHost != null) Toast(T("settingsNotSaved"),failure is Problem ? locale.Error(failure) : T("settingsNotSavedBody",Product.Shown(home),Files.Reason(failure)),"error");
        }));
    }
    Task WriteSettings(Preferences selected) {
        string snapshot = selected.Snapshot();
        Action write = delegate {
            if (BeforeSettingsWrite != null) BeforeSettingsWrite();
            Files.Json.Deserialize<Preferences>(snapshot).Write(home);
        };
        lock (settingsOrder) {
            if (!Product.Enabled("COROQ_SETTINGS_ASYNC") && settingsTail.IsCompleted) {
                write();
                return settingsTail = Task.FromResult(0);
            }
            return QueueSettings(write);
        }
    }
    Task QueueSettings(Action work) {
        lock (settingsOrder) {
            settingsTail = settingsTail.ContinueWith(prior => {
                if (prior.IsFaulted) GC.KeepAlive(prior.Exception);
                work();
            },TaskScheduler.Default);
            var tracking = checkWrites;
            if (tracking != null) lock (tracking) tracking.Add(settingsTail);
            return settingsTail;
        }
    }
    internal void FinishSettings() {
        try { SettingsSaved.GetAwaiter().GetResult(); }
        catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Settings not written when the launcher closed: " + e.GetType().Name + ": " + e.Message);
        }
    }
}
}
