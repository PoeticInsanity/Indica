// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;

namespace Coroq {
internal sealed partial class Shell {
    const int PanelKeyBind = 3100, PanelCycleBind = 3101;
    const double KeySlotWidth = 124;

    Button KeyButton(string text,SettingRow row,string slot,bool waiting,Action act) {
        var words = Words(waiting ? T("pressKey") : text,waiting ? 13 : 12,18,P(waiting ? "AccentLine" : text == GameMenu.KeyLabel(locale.Code,0) ? "Faint" : "Ink"),500);
        if (!waiting) words.FontFamily = Mono;
        words.HorizontalAlignment = HorizontalAlignment.Center;
        var button = Small(new Button { Style = S("Button"), Content = words, MinWidth = KeySlotWidth, IsEnabled = row.Free });
        button.Padding = new Thickness(8,0,8,0);
        if (waiting) button.BorderBrush = P("AccentLine");
        AutomationProperties.SetName(button,String.Join(", ",new[]{row.Label,slot,waiting ? T("pressKey") : text}.Where(x => !String.IsNullOrEmpty(x))));
        button.Click += delegate { Guard(act); };
        return button;
    }
    FrameworkElement KeySlots(SettingRow row,int bind,int[] keys,int context) {
        var parts = new List<UIElement>();
        for (int i = 0; i < keys.Length; i++) {
            int slot = i;
            parts.Add(KeyButton(GameMenu.KeyLabel(locale.Code,keys[i]),row,keys.Length < 2 ? null : (i + 1).ToString(locale.Culture),bindAction == bind && bindSlot == i,delegate {
                if (GameMenu.ContextsOn) keyContext = context;
                bindAction = bind; bindSlot = slot; bindNote = null; RefreshSection();
            }));
        }
        return Beside(parts.ToArray());
    }
    bool KeyAwaited { get { return bindAction >= 0 && SettingsShown && !TypingIn(Keyboard.FocusedElement); } }
    void LetKeyGo() { bindAction = -1; bindNote = null; KbCancelCapture(); }
    bool PanelBinding { get { return bindAction == PanelKeyBind || bindAction == PanelCycleBind; } }
    void PanelKeyPressed(Key key) {
        bool cycle = bindAction == PanelCycleBind;
        if (key != Key.Escape) {
            int vk = KeyInterop.VirtualKeyFromKey(key);
            if (!KeyFits(cycle ? "cycle_key" : "key",vk,cycle ? OverlayKeyNow() : CycleKeyNow(),!demo && OverlayKey.Held(SettingsHome,vk))) {
                bindNote = T("overlayKeyRefusedCurrent"); RefreshSection();
                return;
            }
            SavePanelKey(cycle,vk);
        }
        bindAction = -1; bindNote = null;
        RefreshSection();
    }
    void SavePanelKey(bool cycle,int vk) {
        if (demo) { if (cycle) demoCycle = vk; else demoKey = vk; return; }
        try { if (cycle) OverlayKey.SaveCycle(SettingsHome,vk); else OverlayKey.Save(SettingsHome,vk); } finally { KeyWritten(); }
    }

    FrameworkElement ExactMib(string label,int capacity,int value,Action<int> save) {
        string range = T("cardBudgetRange",capacity.ToString(locale.Culture)), mb = T("megabytes","").Trim();
        var column = new StackPanel { Margin = new Thickness(0,14,0,0) };
        var line = new DockPanel();
        var field = new TextBox { Style = S("FieldStyle"), Text = value > 0 ? value.ToString(locale.Culture) : "", MaxLength = 7, MinHeight = 34 };
        AutomationProperties.SetName(field,label + ", " + mb); AutomationProperties.SetHelpText(field,range);
        var note = Words(range,12.5,17,P("Faint"),400,true); note.Margin = new Thickness(0,6,0,0);
        Action take = delegate {
            int mib;
            if (VideoBudget.TryMib(field.Text,capacity,out mib)) { save(mib); return; }
            note.Text = range; note.Foreground = P("Amber");
        };
        var ok = RowButton(T("ok"),take); ok.Margin = new Thickness(8,0,0,0); DockPanel.SetDock(ok,Dock.Right); line.Children.Add(ok);
        var unit = Words(mb,13,18,P("Muted")); unit.Margin = new Thickness(8,0,0,0); unit.VerticalAlignment = VerticalAlignment.Center; DockPanel.SetDock(unit,Dock.Right); line.Children.Add(unit);
        line.Children.Add(field);
        field.PreviewKeyDown += (s,e) => { if (e.Key != Key.Enter || FieldMenu.Holds(e)) return; e.Handled = true; Guard(take); };
        column.Children.Add(line); column.Children.Add(note);
        return column;
    }

    bool restartAsked;
    void RestartGame(GameEntry game) {
        if (demo || !playing || playGame != game || bench != null) return;
        Ask(M("menu.restart.question"),M("menu.restart.help"),M("menu.restart"),delegate {
            if (!playing || playGame != game) return;
            restartAsked = true; stoppedByPlayer = true;
            StopSession();
        });
    }
}
}
