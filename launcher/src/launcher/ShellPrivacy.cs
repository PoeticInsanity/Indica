// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    void PrivacySection(Panel panel) {
        var said = Words(T("nothingSent",new Uri(ProductNames.Repository).Host),14,22,P("Muted"),400,true);
        said.Margin = new Thickness(16,4,10,18); said.MaxWidth = 720; said.HorizontalAlignment = HorizontalAlignment.Left;
        panel.Children.Add(said);
        if (PresenceConfig.Configured) PresenceRows(RowGroup(panel));
        if (!Diagnostics.Enabled) return;
        var list = RowGroup(panel);
        bool offered = Product.Enabled("COROQ_LAUNCHER_SESSION_LOG");
        SettingLine(list,T("sessionLog"),Switch(T("sessionLog"),prefs.sessionLog && offered,offered,on => { prefs.sessionLog = on; Persist(); }),T("sessionLogHint"));
        bool forced = Environment.GetEnvironmentVariable("COROQ_SHOW_JOURNAL") == "1";
        SettingLine(list,T("journalWindow"),Beside(RowButton(T("open"),delegate { if (!demo) ShowJournal(true); }),
            Switch(T("journalWindow"),JournalWanted,!forced,on => { prefs.journal = on; Persist(); })),T("journalWindowHint"));
        SettingLine(list,T("cardDiagnostics"),Switch(T("cardDiagnostics"),prefs.cardDiagnostics,true,on => { prefs.cardDiagnostics = on; Persist(); }),T("cardDiagnosticsHint"));
        SettingLine(list,T("mipTiming"),Switch(T("mipTiming"),prefs.mipTiming,true,on => { prefs.mipTiming = on; Persist(); }),T("mipTimingHint"));
    }
}
}
