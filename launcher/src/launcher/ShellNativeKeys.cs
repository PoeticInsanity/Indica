// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    static int PressureBind { get { return GameMenu.Actions.Length; } }
    int demoPressure = GameMenu.PressureDefault;
    bool demoNativeEnabled = GameMenu.NativeKbmDefault;

    int PressureNow() { return demo ? demoPressure : GameMenu.ReadPressure(OverlayText()); }
    bool NativeEnabledNow() { return demo ? demoNativeEnabled : GameMenu.ReadNativeEnabled(OverlayText()); }
    int[][] KeysIn(int context) {
        if (context == 0) return PadKeys();
        if (demo) {
            var kept = demoContextKeys == null ? null : demoContextKeys[context];
            return (kept ?? GameMenu.ReadContextKeys(OverlayText(),context)).Select(pair => pair.ToArray()).ToArray();
        }
        return GameMenu.ReadContextKeys(OverlayText(),context);
    }
    void SavePressure(int vk) {
        if (demo) { demoPressure = vk; return; }
        try { OverlayKey.Change(SettingsHome,before => GameMenu.WithNativeKeys(before,vk)); } finally { KeyWritten(); }
    }
    void SaveNativeEnabled(bool on) {
        if (demo) { demoNativeEnabled = on; return; }
        try { OverlayKey.Change(SettingsHome,before => GameMenu.WithNativeEnabled(before,on)); } finally { KeyWritten(); }
    }
    string PressureRefusal(int vk) {
        string why = GameMenu.Reserved(vk,OverlayKeyNow());
        if (why == null && vk == CycleKeyNow()) why = "panel";
        if (why != null) return T("bindRefused_" + why);
        var contexts = Enumerable.Range(0,GameMenu.ContextsOn ? GameMenu.Contexts.Length : 1).Select(c => KeysIn(c)).ToList();
        var holder = GameMenu.KeyHolder(contexts,vk);
        if (holder != null) return T("nativeKeyHeld",M("bind." + GameMenu.Actions[holder[1]]),M("menu.keys.context." + GameMenu.Contexts[holder[0]]));
        foreach (int context in new[]{0,GameMenu.Aircraft}.Where(c => c < contexts.Count)) {
            string extra = (context == 0 ? FootExtras : GameMenu.YawExtras).FirstOrDefault(name => GameMenu.ReadExtraKeys(OverlayText(),context,name).Contains(vk));
            if (extra != null) return T("nativeKeyHeld",M("bind." + extra),M("menu.keys.context." + GameMenu.Contexts[context]));
        }
        return null;
    }
    internal void PressurePressed(int vk) {
        string why = PressureRefusal(vk);
        if (why != null) { bindNote = why; RefreshSection(); return; }
        SavePressure(vk);
        bindAction = -1; bindNote = null;
        RefreshSection();
    }
    void PressureKey(Key key) {
        if (key == Key.Escape) { bindAction = -1; bindNote = null; RefreshSection(); return; }
        if (key == Key.Delete) { SavePressure(0); bindAction = -1; bindNote = null; RefreshSection(); return; }
        PressurePressed(KeyInterop.VirtualKeyFromKey(key));
    }
}
}
