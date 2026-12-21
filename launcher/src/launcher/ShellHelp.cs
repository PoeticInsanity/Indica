// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    FrameworkElement HelpPage() {
        var body = new StackPanel();
        var list = Pane(body);
        string guide = GuidePath("troubleshooting");
        if (guide != null) Entry(list,T("docsTroubleshooting"),Btn(T("open"),delegate { OpenGuide(guide); }));
        Entry(list,T("reportIssue"),Btn(T("open"),delegate { ShowReport(null,true); }));
        if (Diagnostics.Enabled) Entry(list,T("exportDiagnostics"),Btn(T("open"),delegate { ShowReport(null); }));
        return PageView("help",T("navHelp"),body);
    }
}
}
