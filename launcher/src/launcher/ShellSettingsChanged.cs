// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    GraphicsSettings ChangesOf(GameEntry g) {
        var s = GraphicsFor(g);
        var t = Tuned;
        if (!demo && t != null && !s.ReadOnly && !s.HasRecommended(t)) s.SetRecommended(t);
        return s;
    }
    bool DefaultsOffered(GameEntry g,GraphicsSettings s,int n) { return n > 0 && !s.ReadOnly && !working && !(playing && playGame == g); }
    static readonly string[] BackSections = {"mouse","steering","sticks","dualsense","prompts","on_foot","overlay","dlc"};
    static readonly string[] BackFields = {"pad.ignore_kbm","pad.bumper_yaw",GameMenu.NativeSection + ".enabled"}, PanelKeys = {"overlay.key","overlay.cycle_key"};
    static bool GoesBack(string field) { return BackFields.Contains(field) || BackSections.Contains(field.Split('.')[0]) && !PanelKeys.Contains(field); }
    int StreamRest { get { var t = Tuned; return t == null ? 0 : t.StreamBudget; } }
    List<string> ChangedIn(GameEntry g,GraphicsSettings s) {
        var names = SettingsChanged.Every(s,SettingsChanged.HeldFor(g,s));
        var n = new RowsNow { Game = g, G = s, Edit = true, Text = OverlayText() };
        names.AddRange(MenuMap.Pages.SelectMany(p => p.Parts).SelectMany(MenuMap.RowsOf).Where(GoesBack).Select(id => MakeRow(id,n)).Where(r => r != null && r.Resets).Select(r => r.Id));
        if (prefs.streamPicked && prefs.streamBudget != StreamRest) names.Add("prefs.streamBudget");
        if (prefs.cardBudget > 0) names.Add("prefs.cardBudget");
        if (!g.preload) names.Add("prefs.preload");
        return names;
    }
    readonly HashSet<string> warningsClosed = new HashSet<string>();
    FrameworkElement SettingsWarningStrip(GameEntry g) {
        var s = ChangesOf(g);
        var warnings = SettingsWarnings(s);
        if (warnings.Count == 0) return null;
        string key = TitleKey(g) + "|" + String.Join("|",warnings);
        if (warningsClosed.Contains(key)) return null;
        int n = ChangedIn(g,s).Count;
        return Warning(locale.Sentences(warnings),DefaultsOffered(g,s,n) ? T("settingsDefaults") : null,delegate { AskDefaults(g); },delegate { warningsClosed.Add(key); RenderPage(false); });
    }
    List<string> SettingsWarnings(GraphicsSettings s) {
        var list = new List<string>();
        long over = AdapterSettings.Enabled && prefs.cardBudget > 0 ? 0 : SettingsChanged.VramLimitOver(s,SettingsGpu);
        if (over > 0) list.Add(T("vramLimitOver",Size(over << 20),M("menu.prompts.auto")));
        if (SettingsChanged.AliasOffWarned(s,hardware == null ? null : hardware.ram)) list.Add(T("aliasOffWarn",M("menu.sw.auto"),Requirements.CommitNowRamGiB));
        return list;
    }
    void AskDefaults(GameEntry g) {
        Ask(T("settingsDefaults"),T("settingsDefaultsBody"),T("settingsDefaultsYes"),delegate { ResetDefaults(g); });
    }
    void ResetDefaults(GameEntry g) {
        var s = ChangesOf(g);
        if (s.ReadOnly) return;
        var names = ChangedIn(g,s);
        try {
            SettingsChanged.Reset(s,SettingsChanged.HeldFor(g,s));
            SaveFor(g,s);
            if (names.Any(GoesBack)) ResetOverlay();
            prefs.TakeStream(StreamRest); prefs.cardBudget = 0; g.preload = true;
            if (!demo) Persist();
        } finally { RefreshSection(); }
        if (!demo && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Game settings: back to the defaults, " + names.Count + " setting(s): " + String.Join(", ",names));
    }
    void ResetOverlay() {
        if (demo) { demoMouse = GameMenu.WithoutFields(DemoOverlayBase(),GoesBack); demoNativeEnabled = GameMenu.NativeKbmDefault; return; }
        try { OverlayKey.Change(SettingsHome,before => GameMenu.WithoutFields(before,GoesBack)); } finally { KeyWritten(); }
    }
}
}
