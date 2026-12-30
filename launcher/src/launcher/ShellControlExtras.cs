// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Globalization;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal static readonly string[] FootExtras = {GameMenu.FocusExtra,"Sprint","Walk","SteadyAim","SensitivityDown","SensitivityUp","FreeCursor","FirstPerson",Dlss5Key};
    internal const string Dlss5Key = "Dlss5";
    string Dlss5Held { get { var s = SwitchKeys.Find("dlss_nr"); return SwitchShown(s) ? SwitchLock(s,M) : M("bind.Dlss5.why"); } }
    internal static readonly string[] SteerExtras = {"MouseSteer"};
    internal static readonly string[] SprintModes = {"tap","holda","click","hold"};
    internal static readonly double[] WalkScales = {0.2,0.3,0.4,0.5,0.6,0.7,0.8};
    internal static readonly double[] SteerSpeeds = {10,20,30,40,50,60,70,80,90,100};
    const int ExtraBind = 3000;

    internal static string[] ExtrasOf(int context,bool contexts) {
        if (!contexts) return FootExtras.Concat(SteerExtras).ToArray();
        if (context == 0) return FootExtras;
        if (context == 1 || context == 2) return SteerExtras;
        return context == GameMenu.Aircraft ? GameMenu.FlightExtras : new string[0];
    }
    internal static string WithExtraKey(string overlay,int context,string name,int slot,int vk,int[][] padKeys,out int[][] padAfter) {
        padAfter = padKeys.Select(p => p.ToArray()).ToArray();
        var mine = GameMenu.ReadExtraKeys(overlay,context,name);
        int old = mine[slot];
        for (int a = 0; a < padAfter.Length; a++)
            for (int s = 0; s < 2; s++)
                if (padAfter[a][s] == vk) padAfter[a][s] = old;
        if (mine[1 - slot] == vk) mine[1 - slot] = 0;
        mine[slot] = vk;
        return GameMenu.WithSectionField(WithKeySwapped(overlay,context,name,vk,old),GameMenu.ContextSection(context),name,GameMenu.ExtraKeysValue(mine));
    }
    internal static string WithKeySwapped(string overlay,int context,string taker,int vk,int old) {
        string text = overlay;
        foreach (string name in ExtrasOf(context,GameMenu.ContextsOn).Where(x => x != taker)) {
            var theirs = GameMenu.ReadExtraKeys(text,context,name);
            if (theirs.Contains(vk)) text = GameMenu.WithSectionField(text,GameMenu.ContextSection(context),name,
                GameMenu.ExtraKeysValue(theirs.Select(k => k == vk ? old : k).ToArray()));
        }
        return text;
    }

    bool ExtraBinding { get { return bindAction >= ExtraBind && bindAction < ExtraBind + 16; } }
    void ExtraKeyPressed(int vk) {
        var names = ExtrasOf(KeyContextNow,GameMenu.ContextsOn);
        int index = bindAction - ExtraBind;
        if (index < 0 || index >= names.Length) { bindAction = -1; RefreshSection(); return; }
        string name = names[index];
        if (vk == 0) {
            var cleared = GameMenu.ReadExtraKeys(OverlayText(),KeyContextNow,name);
            cleared[bindSlot] = 0;
            SetOverlayField(GameMenu.ContextSection(KeyContextNow),name,GameMenu.ExtraKeysValue(cleared));
        } else {
            var pad = ContextKeys();
            int[][] padAfter;
            int context = KeyContextNow, slot = bindSlot;
            string after = WithExtraKey(demo ? DemoOverlayBase() : OverlayText(),context,name,slot,vk,pad,out padAfter);
            bool padMoved = Enumerable.Range(0,pad.Length).Any(a => pad[a][0] != padAfter[a][0] || pad[a][1] != padAfter[a][1]);
            if (demo) demoMouse = after;
            else {
                try { OverlayKey.Change(SettingsHome,b => { int[][] unused; return WithExtraKey(b,context,name,slot,vk,pad,out unused); }); }
                finally { KeyWritten(); }
            }
            if (padMoved) SaveContextKeys(padAfter);
        }
        bindAction = -1; bindNote = null;
        RefreshSection();
    }
    internal static readonly string[] CameraModes = {"auto","free","console"};
    internal static readonly string[][] CameraKinds = { new[]{"car","bike"}, new[]{"boat"}, new[]{"plane","helicopter"} };
    internal const int KeyRamp = 120, GasRamp = 700;
    internal static int CameraAt(string text,string vehicle) {
        string word = (vehicle == null ? null : GameMenu.SectionField(text,"mouse",vehicle + "_camera")) ?? GameMenu.SectionField(text,"mouse","vehicle_camera") ?? "auto";
        int at = Array.IndexOf(CameraModes,word.Trim().Trim('"').ToLowerInvariant());
        return at < 0 ? 0 : at;
    }
    internal static bool KeysGradual(string text) {
        string word = (GameMenu.SectionField(text,"steering","key_ramp") ?? "").Trim().Trim('"').ToLowerInvariant();
        return !(word == "0" || word == "false" || word == "off" || word == "no");
    }
    internal static bool GasGradual(string text) {
        string word = (GameMenu.SectionField(text,"steering","gas_ramp") ?? "").Trim().Trim('"').ToLowerInvariant();
        return word == "true" || word == "on" || word == "yes" || Number(word,0) > 0;
    }
}
}
