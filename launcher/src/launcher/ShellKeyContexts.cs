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
            if (yaw != null && context == GameMenu.Aircraft) demoMouse = GameMenu.WithContextKeys(DemoOverlayBase(),GameMenu.ContextDefaults(context),context,yaw);
            if (demoContextKeys == null) demoContextKeys = new int[GameMenu.Contexts.Length][][];
            demoContextKeys[context] = keys;
            return;
        }
        AutoBackup("keys");
        try { OverlayKey.Change(SettingsHome,before => GameMenu.WithContextKeys(before,keys,context,yaw)); } finally { KeyWritten(); }
    }
    int padContext;
    int[] demoPad;
    int[][] demoContextPads;
    int PadContextNow { get { return GameMenu.PadContextsOn ? padContext : 0; } }
    int[] PadMap(int context) {
        if (demo) return ((context > 0 && demoContextPads != null ? demoContextPads[context] : null) ?? demoPad ?? GameMenu.OwnPad()).ToArray();
        string text = null;
        try { text = File.ReadAllText(OverlayKey.PathIn(SettingsHome)); }
        catch (Exception e) { if (!(e is FileNotFoundException || e is DirectoryNotFoundException || Diagnostics.Unavailable(e))) throw; }
        return GameMenu.ReadPad(text,context);
    }
    int[] FirstPadMap(int context) { return context == 0 ? GameMenu.OwnPad() : PadMap(0); }
    void SavePadMap(int[] map) {
        int context = PadContextNow;
        if (demo) {
            if (context == 0) { demoPad = map; return; }
            if (demoContextPads == null) demoContextPads = new int[GameMenu.PadContexts][];
            demoContextPads[context] = map.SequenceEqual(PadMap(0)) ? null : map;
            return;
        }
        AutoBackup("keys");
        try { OverlayKey.Change(SettingsHome,before => GameMenu.WithPad(before,map,context)); } finally { KeyWritten(); }
    }
    void ResetContextKeys() {
        string section = GameMenu.ContextSection(KeyContextNow) + ".";
        var extras = ExtrasOf(KeyContextNow,GameMenu.ContextsOn).Except(GameMenu.YawExtras).Select(name => section + name.ToLowerInvariant()).ToList();
        Func<string,string> without = before => GameMenu.WithoutFields(before,extras.Contains);
        if (demo) demoMouse = without(DemoOverlayBase());
        else { try { OverlayKey.Change(SettingsHome,without); } finally { KeyWritten(); } }
        SaveContextKeys(KeyBaseNow == KeyBase.Pc ? GameMenu.ContextDefaults(KeyContextNow,KeyBase.Pc) : GameMenu.IndicaContext(KeyContextNow),GameMenu.YawDefaults());
    }
    void PadKeyPressed(int vk) {
        var keys = ContextKeys();
        int context = KeyContextNow, old = keys[bindAction][bindSlot];
        if (ExtrasOf(context,GameMenu.ContextsOn).Any(name => GameMenu.ReadExtraKeys(OverlayText(),context,name).Contains(vk))) {
            if (demo) demoMouse = WithKeySwapped(DemoOverlayBase(),context,null,vk,old);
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
