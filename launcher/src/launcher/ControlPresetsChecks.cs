// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class ControlPresetsChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("controlPresets: " + what); }
    static int Vk(string name) { return GameMenu.ParseKey(name); }
    static int ActionIndex(string name) { return Array.IndexOf(GameMenu.Actions,name); }
    static int[] Pair(int[][] keys,string action) { return keys[ActionIndex(action)]; }
    static bool IsPair(int[] pair,string a,string b = null) { return pair != null && pair[0] == Vk(a) && pair[1] == (b == null ? 0 : Vk(b)); }
    internal static void Run(string root) {
        Need(ControlPresets.Default != null && ControlPresets.Default.Id == ControlPresets.ClassicId && ControlPresets.Classic.IsDefault && !ControlPresets.Modern.IsDefault,
            "Indica Classic is the default selection for new installs");
        Need(ControlPresets.All.Length == 2 && ControlPresets.All.Select(p => p.Id).SequenceEqual(new[]{"classic","modern"}),"two offered presets");
        foreach (string code in Locale.Codes) {
            Need(GameMenu.Text(code,"menu.keys.preset.classic") == "Indica Classic",code + ": Indica Classic label");
            Need(GameMenu.Text(code,"menu.keys.preset.modern") == "Indica Modern",code + ": Indica Modern label");
            foreach (string key in new[]{"menu.keys.preset","menu.keys.preset.custom","menu.keys.preset.help"}) {
                string words = GameMenu.Text(code,key);
                Need(!String.IsNullOrWhiteSpace(words),code + ": " + key);
                Need(!words.ToLowerInvariant().Contains("coroq"),code + ": " + key + " names Coroq");
            }
        }
        Need(ControlPresets.Selected(null) == 0 && ControlPresets.Selected("") == 0 && ControlPresets.SelectedId(null) == "classic","a new install selects Indica Classic without writing a file");

        for (int which = 0; which < ControlPresets.All.Length; which++) {
            var preset = ControlPresets.All[which];
            string text = ControlPresets.Apply(null,which);
            Need(ControlPresets.Matches(text,preset) && ControlPresets.Selected(text) == which,preset.Id + ": detected once applied (" + ControlPresets.Selected(text) + ")");
            Need(GameMenu.SectionField(text,"on_foot","sprint_mode") == preset.SprintMode,preset.Id + ": sprint mode " + preset.SprintMode);
            Need(ControlPresets.DiveOf(preset) == preset.Dive && ControlPresets.SprintModeOf(preset) == preset.SprintMode,preset.Id + ": reference Dive " + preset.Dive + " and sprint " + preset.SprintMode);
            Need(GameMenu.SectionField(text,"keys","Dive") == null,preset.Id + ": Indica-only Dive stays reference metadata, not a Coroq shared row");
            Need(GameMenu.SectionField(text,"mouse","vehicle_camera") == "free",preset.Id + ": vehicle camera free");
            var foot = GameMenu.ReadContextKeys(text,0);
            Need(IsPair(Pair(foot,"A"),"Shift","Enter"),preset.Id + ": A Shift, Enter (hold Shift sprint)");
            Need(IsPair(Pair(foot,"Y"),"F"),preset.Id + ": Y stays F");
            Need(IsPair(Pair(foot,"DpadRight"),"E","Right"),preset.Id + ": DpadRight stays E, Right");
            Need(IsPair(Pair(foot,"LT"),"Mouse2"),preset.Id + ": aim is Mouse2");
            Need(IsPair(Pair(foot,"RT"),"Mouse1"),preset.Id + ": shoot is Mouse1");
            Need(IsPair(Pair(foot,"LS"),"Ctrl"),preset.Id + ": LS Ctrl");
            Need(IsPair(Pair(foot,"X"),"Space") && IsPair(Pair(foot,"B"),"R","Backspace") && IsPair(Pair(foot,"LB"),"Tab") && IsPair(Pair(foot,"RB"),"Q","Mouse5"),
                preset.Id + ": other face and shoulder rows kept");
            foreach (var context in new[]{1,2,4,5}) {
                var keys = GameMenu.ReadContextKeys(text,context);
                Need(IsPair(Pair(keys,"A"),"Shift","Enter") && IsPair(Pair(keys,"Y"),"F") && IsPair(Pair(keys,"DpadRight"),"E","Right") && IsPair(Pair(keys,"LT"),"Mouse2") && IsPair(Pair(keys,"RT"),"Mouse1"),
                    preset.Id + ": " + GameMenu.Contexts[context] + " keeps the same shared map");
            }
            var air = GameMenu.ReadContextKeys(text,3);
            Need(IsPair(Pair(air,"MoveUp"),"Numpad8") && IsPair(Pair(air,"MoveDown"),"Numpad5") && Pair(air,"MoveLeft")[0] == 0 && Pair(air,"MoveRight")[0] == 0,
                preset.Id + ": aircraft pitch on Numpads and roll keys left to yaw");
            Need(IsPair(GameMenu.YawKeys(text)[0],"A") && IsPair(GameMenu.YawKeys(text)[1],"D"),preset.Id + ": aircraft yaw A/D");
            Need(IsPair(GameMenu.ReadExtraKeys(text,3,"RollLeft"),"Numpad4") && IsPair(GameMenu.ReadExtraKeys(text,3,"RollRight"),"Numpad6")
                && IsPair(GameMenu.ReadExtraKeys(text,3,"AircraftFire"),"Mouse1"),preset.Id + ": aircraft roll and fire extras");
            // KBM only and no overlay hotkey or Windows function-key conflict in any context.
            int[] forbidden = {0x73,0x74,0x75,0x76,0x77,0x78,0x79,0x7A,0x7B,0x2D}; // F4, F5..F8, F9, F10, F11, F12, Insert
            foreach (int context in Enumerable.Range(0,GameMenu.Contexts.Length)) {
                var keys = GameMenu.ReadContextKeys(text,context);
                foreach (int vk in keys.SelectMany(p => p).Where(v => v != 0)) {
                    Need(!forbidden.Contains(vk),preset.Id + ": " + GameMenu.Contexts[context] + " uses reserved function/overlay key " + GameMenu.KeyName(vk));
                    Need(!OverlayKey.Allowed(vk),preset.Id + ": " + GameMenu.KeyName(vk) + " is an overlay key");
                }
            }
            Need(!text.Contains("[pad]"),preset.Id + ": keyboard and mouse only, no pad mapping");
            if (preset == ControlPresets.Classic) {
                var footKeys = GameMenu.ReadContextKeys(text,0).SelectMany(p => p).Where(v => v != 0).ToList();
                Need(footKeys.Distinct().Count() == footKeys.Count,"Classic: no duplicate key on foot");
                Need(!footKeys.Contains(Vk("Z")),"Classic: reference Dive Z is free of the pad keys and resolves the old duplicate Ctrl");
                Need(ControlPresets.DiveOf(preset) == "Z" && preset.SprintMode == "holda","Classic: reference Dive Z and holda sprint");
                Need(!footKeys.Contains(Vk("Z")) && footKeys.Contains(Vk("Ctrl")),"Classic: LS keeps Ctrl, Z free for the reference Dive");
            } else {
                Need(ControlPresets.DiveOf(preset) == "Ctrl" && preset.SprintMode == "tap","Modern: previous layout with reference Dive Ctrl and tap sprint");
                Need(Pair(GameMenu.ReadContextKeys(text,0),"LS")[0] == Vk("Ctrl"),"Modern: LS stays Ctrl with Dive Ctrl as in the previous layout");
            }
        }
        Need(!ControlPresets.Apply(null,0).Contains("Dive =") && !ControlPresets.Apply(null,1).Contains("Dive ="),"Indica-only Dive is not written into the shared keys section");
        Need(ControlPresets.Apply(null,0).Replace("sprint_mode = \"holda\"","sprint_mode = \"tap\"") == ControlPresets.Apply(null,1),
            "Classic and Modern shared keys differ only in on_foot.sprint_mode; Dive and other Indica-only binds stay reference-only");
        string modern = ControlPresets.Apply(null,1);
        Need(ControlPresets.Selected(modern) == 1 && ControlPresets.SelectedId(modern) == "modern","existing current bindings map to Indica Modern");
        string legacy = "[overlay]\nopacity = 20\n\n[pad]\nA = \"B\"\n\n[mouse]\nsensitivity = 1.5\n";
        foreach (int which in new[]{0,1}) {
            string merged = ControlPresets.Apply(legacy,which);
            Need(merged.Contains("opacity = 20") && merged.Contains("[pad]") && merged.Contains("A = \"B\"") && merged.Contains("sensitivity = 1.5"),
                "applying " + ControlPresets.All[which].Id + " keeps the panel, pad and other mouse settings");
        }
        string custom = modern.Replace("sprint_mode = \"tap\"","sprint_mode = \"click\"");
        Need(ControlPresets.Selected(custom) == -1,"a custom layout stays custom");
        // Taking a selection is a pure text operation here; no existing file is silently rewritten.
        string dir = Path.Combine(root,"control-presets"); Directory.CreateDirectory(dir);
        string file = Path.Combine(dir,OverlayKey.FileName);
        byte[] before = System.Text.Encoding.UTF8.GetBytes(modern);
        File.WriteAllBytes(file,before);
        Need(ControlPresets.Selected(File.ReadAllText(file)) == 1 && File.ReadAllBytes(file).SequenceEqual(before),"reading the existing layout writes nothing");
        string picked = ControlPresets.Apply(File.ReadAllText(file),0);
        Need(ControlPresets.Matches(picked,ControlPresets.Classic) && File.ReadAllBytes(file).SequenceEqual(before),"switching is computed for an explicit pick, the existing file untouched until then");
        Console.WriteLine("controlPresets: Indica Classic is the default selection (holda sprint on Shift, Dive Z, Y F, DpadRight E/Right, aim Mouse2, shoot Mouse1),"
            + " Indica Modern is the previous layout (tap sprint, Dive Ctrl), existing layouts map to Modern, custom stays custom, labels in " + Locale.Codes.Length + " languages,"
            + " no function/overlay hotkey conflict, keyboard and mouse only, other settings kept and no silent overwrite");
    }
}
}
