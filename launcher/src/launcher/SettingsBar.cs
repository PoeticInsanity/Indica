// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Documents;

namespace Coroq {
internal sealed partial class Shell {
    GameEntry barGame;
    Dictionary<string,object> barBefore, barSeen;
    HashSet<string> waitingRows = new HashSet<string>();

    static Dictionary<string,object> LeavesOf(GraphicsSettings g) { return GraphicsSettings.Flat(g.Written()); }
    void StartBar(GameEntry game) {
        if (barGame == game && barBefore != null) return;
        barGame = game;
        barBefore = barSeen = LeavesOf(CurrentGraphics());
        if (!demo) { displays = null; audioOutputs = null; }
    }
    void LeaveSettings() {
        if (SettingsShown) return;
        barGame = null; barBefore = barSeen = null; pane = null; settingPicked = null; LetKeyGo();
    }
    void SettingsChangedOutside() {
        if (barBefore == null || barGame != current) return;
        var now = LeavesOf(CurrentGraphics());
        barBefore = new Dictionary<string,object>(barBefore);
        foreach (string leaf in barSeen.Keys.Union(now.Keys).ToList())
            if (!GraphicsSettings.SameValue(barSeen.Get(leaf),now.Get(leaf))) barBefore[leaf] = now.Get(leaf);
        barSeen = now;
    }

    void ShowBar() {
        var game = pane.Game;
        var g = pane.Now.G;
        barSeen = LeavesOf(g);
        var state = g.ReadOnly ? null : PresetStateOf(g);
        if (state != null && !state.Custom) barBefore = barSeen;
        bool changed = state != null && state.Custom && !pane.Rows.ContainsKey(MenuMap.Preset) && GraphicsPresets.Differing(state.Preset,barBefore,g,PcFor(g)).Count > 0;
        string waits = Listed(waitingRows.Select(ModelOfRow).Where(r => r != null).Select(r => r.Label).Distinct());
        pane.Bar.Child = null;
        pane.Bar.Visibility = changed || waits.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        if (pane.Bar.Visibility != Visibility.Visible) return;
        string launch = M("menu.when.launch"), says = changed ? ChangedWords(state) : launch, line = waits.Length == 0 ? null : changed ? T("pair",launch,waits) : waits;
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        var first = Words(says,14,19,P("Ink"),600);
        words.Children.Add(first);
        if (line != null) words.Children.Add(Words(line,12.5,17,P("Muted")));
        var acts = Beside(changed ? RowButton(M("preset.revert"),delegate { RevertPreset(game); },"Ghost","undo-2") : null,
            waits.Length > 0 ? RowButton(M("menu.restart"),delegate { RestartGame(game); },"Button","refresh-cw") : null);
        var whole = new Size(Double.PositiveInfinity,Double.PositiveInfinity);
        TextElement.SetFontFamily(first,FontFamily); TextElement.SetFontFamily(acts,FontFamily);
        first.Measure(whole); acts.Measure(whole);
        double room = Math.Min(view.Width - RailWidth,SettingsWidest) - SettingsSide() - (pane.Narrow ? 0 : SettingsHelpWidth) - 63;
        bool under = first.DesiredSize.Width + 16 + acts.DesiredSize.Width > room;
        acts.Margin = under ? new Thickness(0,9,0,0) : new Thickness(16,0,0,0);
        var row = new DockPanel();
        DockPanel.SetDock(acts,under ? Dock.Bottom : Dock.Right); row.Children.Add(acts); row.Children.Add(words);
        pane.Bar.Child = new Border { Background = P("Pane"), BorderBrush = P("PaneEdge"), BorderThickness = new Thickness(1), CornerRadius = Theme.Round("pane"), Padding = new Thickness(16,9,9,9),
            Margin = new Thickness(18,6,18,14), Child = row };
        AutomationProperties.SetName(pane.Bar,line == null ? says : says + ", " + line);
        AutomationProperties.SetLiveSetting(pane.Bar,AutomationLiveSetting.Polite);
    }
    SettingRow ModelOfRow(string id) {
        ShownRow shown;
        if (pane.Rows.TryGetValue(id,out shown)) return shown.Now;
        return MenuMap.Placed(id) || GameMenu.Find(id) != null ? MakeRow(id,pane.Now) : null;
    }

    HashSet<string> WaitingRows(RowsNow n) {
        var rows = new HashSet<string>();
        if (!playing || playGame != n.Game || launchedNext == null) return rows;
        bool offAtOnce = n.G.Reflex == "off" && LowLatency.Beside(LatencyMaker());
        foreach (string key in NextLaunch.Changed(launchedNext,NextLaunch.Of(n.G,n.Text),key => OpenedAtStart(n,key))) {
            if (key == "vendor_latency" && offAtOnce) continue;
            rows.Add(MenuMap.RowOf(key));
            if (key == "vendor_latency") rows.Add(AntiLagRow);
        }
        return rows;
    }
}
}
