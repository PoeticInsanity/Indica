// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    int keyContext;
    int[][][] demoContextKeys;
    int KeyContextNow { get { return GameMenu.ContextsOn ? keyContext : 0; } }
    int[][] ContextKeys() { return KeysIn(KeyContextNow); }
    void SaveContextKeys(int[][] keys,int[][] yaw = null) {
        int context = KeyContextNow;
        if (context == 0) { SavePadKeys(keys); return; }
        if (demo) {
            if (yaw != null && context == GameMenu.Aircraft) demoMouse = GameMenu.WithContextKeys(demoMouse,GameMenu.ContextDefaults(context),context,yaw);
            if (demoContextKeys == null) demoContextKeys = new int[GameMenu.Contexts.Length][][];
            demoContextKeys[context] = keys;
            return;
        }
        string path = OverlayKey.PathIn(SettingsHome), before = null;
        try { before = File.ReadAllText(path); }
        catch (Exception e) { if (!(e is FileNotFoundException || e is DirectoryNotFoundException)) throw; }
        try { Files.WriteAtomic(path,GameMenu.WithContextKeys(before,keys,context,yaw)); } finally { KeyWritten(); }
    }
    void ResetContextKeys() { SaveContextKeys(GameMenu.ContextDefaults(KeyContextNow),GameMenu.YawDefaults()); }
    void PadKeyPressed(int vk) {
        var keys = ContextKeys();
        int context = KeyContextNow, old = keys[bindAction][bindSlot];
        if (ExtrasOf(context,GameMenu.ContextsOn).Any(name => GameMenu.ReadExtraKeys(OverlayText(),context,name).Contains(vk))) {
            if (demo) demoMouse = WithKeySwapped(demoMouse,context,null,vk,old);
            else {
                try { OverlayKey.Change(SettingsHome,before => WithKeySwapped(before,context,null,vk,old)); } finally { KeyWritten(); }
            }
        }
        GameMenu.Bind(keys,bindAction,bindSlot,vk);
        SaveContextKeys(keys);
        bindAction = -1; bindNote = null;
        RefreshSection();
    }
}
}
