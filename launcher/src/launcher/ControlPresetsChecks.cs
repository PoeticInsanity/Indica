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
    static string Sample {
        get {
            return "[overlay]\nopacity = 20\n\n[steering]\nkey_ramp = 0\ngas_ramp = 700\n\n[pad]\nA = \"B\"\nignore_kbm = true\nbumper_yaw = true\n\n[pad.vehicle]\nX = \"Y\"\n\n[pad.boat]\nRT = \"A\"\n\n[pad.aircraft]\nA = \"X\"\n\n[mouse]\nsensitivity = 1.5\n";
        }
    }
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
            Need(GameMenu.SectionField(text,"keys","Dive") == null,preset.Id + ": Indica-only Dive stays reference metadata, not a shared row");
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
                Need(IsPair(Pair(keys,"A"),"Shift","Enter") && IsPair(Pair(keys,"Y"),"F") && IsPair(Pair(keys,"DpadRight"),"E","Right") && IsPair(Pair(keys,"LT"),"Mouse2") && IsPair(Pair(keys,"RT"),"Mouse1")
                    && IsPair(Pair(keys,"MoveUp"),"W") && IsPair(Pair(keys,"MoveDown"),"S") && IsPair(Pair(keys,"MoveLeft"),"A") && IsPair(Pair(keys,"MoveRight"),"D"),
                    preset.Id + ": " + GameMenu.Contexts[context] + " keeps the same shared map");
            }
            var air = GameMenu.ReadContextKeys(text,3);
            Need(IsPair(Pair(air,"MoveUp"),"Numpad8") && IsPair(Pair(air,"MoveDown"),"Numpad5") && Pair(air,"MoveLeft")[0] == 0 && Pair(air,"MoveRight")[0] == 0,
                preset.Id + ": aircraft pitch on Numpads and roll keys left to yaw");
            Need(IsPair(GameMenu.YawKeys(text)[0],"A") && IsPair(GameMenu.YawKeys(text)[1],"D"),preset.Id + ": aircraft yaw A/D");
            Need(IsPair(GameMenu.ReadExtraKeys(text,3,"RollLeft"),"Numpad4") && IsPair(GameMenu.ReadExtraKeys(text,3,"RollRight"),"Numpad6")
                && IsPair(GameMenu.ReadExtraKeys(text,3,"AircraftFire"),"Mouse1"),preset.Id + ": aircraft roll and fire extras");
            int[] forbidden = {0x73,0x74,0x75,0x76,0x77,0x78,0x79,0x7A,0x7B,0x2D};
            foreach (int context in Enumerable.Range(0,GameMenu.Contexts.Length)) {
                var keys = GameMenu.ReadContextKeys(text,context);
                foreach (int vk in keys.SelectMany(p => p).Concat(GameMenu.Contexts[context] == "aircraft"
                    ? GameMenu.FlightExtras.SelectMany(e => GameMenu.ReadExtraKeys(text,context,e)) : new int[0]).Where(v => v != 0)) {
                    Need(!forbidden.Contains(vk),preset.Id + ": " + GameMenu.Contexts[context] + " uses reserved function/overlay key " + GameMenu.KeyName(vk));
                    Need(!OverlayKey.Allowed(vk),preset.Id + ": " + GameMenu.KeyName(vk) + " is an overlay key");
                }
            }
            Need(GameMenu.SectionField(text,"steering","gas_ramp") == null && GameMenu.SectionField(text,"steering","key_ramp") == null,
                preset.Id + ": the 1.5.0 Accelerate key ramp is not invented or reset by a preset");
            foreach (int pad in new[]{0,1,2,3})
                Need(GameMenu.ReadPad(text,pad).SequenceEqual(GameMenu.OwnPad()),preset.Id + ": pad context " + GameMenu.Contexts[pad] + " stays at its own buttons");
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
        foreach (int which in new[]{0,1}) {
            string merged = ControlPresets.Apply(Sample,which);
            var preset = ControlPresets.All[which];
            Need(merged.Contains("opacity = 20") && merged.Contains("[pad]") && merged.Contains("A = \"B\"") && merged.Contains("sensitivity = 1.5")
                && GameMenu.SectionField(merged,"mouse","sensitivity") == "1.5",preset.Id + ": other settings kept");
            Need(GameMenu.SectionField(merged,"steering","gas_ramp") == "700" && GameMenu.SectionField(merged,"steering","key_ramp") == "0",
                preset.Id + ": Accelerate key gas_ramp and Steering keys key_ramp kept as they were");
            Need(GameMenu.ReadPad(merged,0)[0] == GameMenu.PadIndex("B") && GameMenu.ReadPad(merged,0)[1] == 1 && GameMenu.ReadBumperYaw(merged),
                preset.Id + ": on-foot pad buttons and bumper yaw kept");
            Need(GameMenu.ReadPad(merged,1)[2] == GameMenu.PadIndex("Y") && GameMenu.ReadPad(merged,2)[7] == 0 && GameMenu.ReadPad(merged,3)[0] == 2,
                preset.Id + ": [pad.vehicle], [pad.boat] and [pad.aircraft] kept");
            Need(GameMenu.PadContextOfSection("pad.vehicle") == 1 && GameMenu.PadContextOfSection("pad.boat") == 2 && GameMenu.PadContextOfSection("pad.aircraft") == 3,
                preset.Id + ": pad context sections present as 1.5.0 names them");
            Need(ControlPresets.Matches(merged,preset) && ControlPresets.Selected(merged) == which,preset.Id + ": selected even with custom gas_ramp and per-context pad");
            Need(ControlPresets.Apply(merged,which) == merged,preset.Id + ": applying again changes nothing");
        }
        string custom = modern.Replace("sprint_mode = \"tap\"","sprint_mode = \"click\"");
        Need(ControlPresets.Selected(custom) == -1,"a custom layout stays custom");
        string customPad = ControlPresets.Apply(Sample,0).Replace("gas_ramp = 700","gas_ramp = 0");
        Need(ControlPresets.Selected(customPad) == 0,"gas_ramp alone does not make an Indica Classic layout custom");
        string dir = Path.Combine(root,"control-presets"); Directory.CreateDirectory(dir);
        string file = Path.Combine(dir,OverlayKey.FileName);
        byte[] before = System.Text.Encoding.UTF8.GetBytes(Sample.Replace("[steering]\nkey_ramp = 0\ngas_ramp = 700\n\n","[steering]\nkey_ramp = 0\ngas_ramp = 700\n\n") + modern);
        File.WriteAllBytes(file,before);
        string existing = File.ReadAllText(file);
        Need(ControlPresets.Selected(existing) == 1 && File.ReadAllBytes(file).SequenceEqual(before),"reading the existing layout writes nothing");
        string picked = ControlPresets.Apply(existing,0);
        Need(ControlPresets.Matches(picked,ControlPresets.Classic) && GameMenu.SectionField(picked,"steering","gas_ramp") == "700"
            && File.ReadAllBytes(file).SequenceEqual(before),"switching is computed for an explicit pick, the existing file and its gas_ramp stay untouched until then");
        Console.WriteLine("controlPresets: Indica Classic is the default selection (holda sprint on Shift, Dive Z, Y F, DpadRight E/Right, aim Mouse2, shoot Mouse1),"
            + " Indica Modern is the previous layout (tap sprint, Dive Ctrl), existing layouts map to Modern, custom stays custom, labels in " + Locale.Codes.Length + " languages,"
            + " no function/overlay hotkey conflict, keyboard and mouse only, gas_ramp and per-context pad sections kept, other settings kept and no silent overwrite");
    }
}
}
