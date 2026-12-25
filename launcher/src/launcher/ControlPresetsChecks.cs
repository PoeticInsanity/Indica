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
            return "[keys]\nSprint = \"Z\"\nSteadyAim = \"Mouse4\"\n\n[overlay]\nopacity = 20\n\n[steering]\nkey_ramp = 0\ngas_ramp = 700\n\n[pad]\nA = \"B\"\nignore_kbm = true\nbumper_yaw = true\n\n[pad.vehicle]\nX = \"Y\"\n\n[pad.boat]\nRT = \"A\"\n\n[pad.aircraft]\nA = \"X\"\n\n[mouse]\nsensitivity = 1.5\n";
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
            string help = GameMenu.Text(code,"menu.keys.preset.help");
            Need(help.Contains("Alt") && !help.Contains("RightStickMouse = "),code + ": preset help documents Walk on Alt and never binds RightStickMouse");
        }
        Need(ControlPresets.Selected(null) == 0 && ControlPresets.Selected("") == 0 && ControlPresets.SelectedId(null) == "classic","a new install selects Indica Classic without writing a file");
        int lalt = Vk("LAlt");
        Need(lalt == 0xA4 && GameMenu.KeyName(lalt) == "LAlt" && GameMenu.KeyLabel("en",lalt) == "Left Alt","Left Alt is VK 0xA4, written LAlt");
        Need(!OverlayKey.Allowed(lalt) && GameMenu.Reserved(lalt,OverlayKey.Insert) == null,"Left Alt is free of overlay, panel and system reservations");
        Need(!GameMenu.Actions.Contains("RightStickMouse") && !Shell.FootExtras.Contains("RightStickMouse") && !GameMenu.FlightExtras.Contains("RightStickMouse"),
            "RightStickMouse is absent from the 1.5.0 controls schema");
        foreach (string code in Locale.Codes) {
            foreach (string key in new[]{"bind.Walk","bind.Walk.help","menu.walk_speed","menu.walk_speed.help"}) {
                string words = GameMenu.Text(code,key);
                Need(!String.IsNullOrWhiteSpace(words),code + ": " + key);
            }
            Need(GameMenu.Text(code,"menu.walk_speed.help") != null && GameMenu.Text(code,"bind.Walk.help") != null,code + ": Walk help");
        }

        // Preset sprint modes are left-stick based only: hold (HoldLs) or click (Click), never holda/tap
        // (HoldA/TapA emit gamepad A, which is jump/confirm, so Shift would jump).
        Need(ControlPresets.All.Select(p => p.SprintMode).SequenceEqual(new[]{"hold","click"})
            && !ControlPresets.All.Any(p => p.SprintMode == "holda" || p.SprintMode == "tap")
            && ControlPresets.Apply(null,0).Contains("sprint_mode = \"hold\"") && ControlPresets.Apply(null,1).Contains("sprint_mode = \"click\"")
            && !ControlPresets.Apply(null,0).Contains("sprint_mode = \"holda\"") && !ControlPresets.Apply(null,1).Contains("sprint_mode = \"tap\"")
            && !ControlPresets.Apply(null,0).Contains("sprint_mode = \"tap\"") && !ControlPresets.Apply(null,1).Contains("sprint_mode = \"holda\""),
            "preset sprint modes are limited to hold (HoldLs) and click (Click) on the left stick; holda/tap (emit gamepad A/jump) are never used");
        for (int which = 0; which < ControlPresets.All.Length; which++) {
            var preset = ControlPresets.All[which];
            string text = ControlPresets.Apply(null,which);
            Need(ControlPresets.Matches(text,preset) && ControlPresets.Selected(text) == which,preset.Id + ": detected once applied (" + ControlPresets.Selected(text) + ")");
            Need(ControlPresets.WalkOf(preset) == ControlPresets.WalkKey && ControlPresets.WalkKey == "LAlt" && ControlPresets.WalkScaleOf(preset) == "0.4",
                preset.Id + ": Walk on Left Alt at 40 percent");
            Need(GameMenu.SectionField(text,"keys","Walk") == "LAlt",preset.Id + ": [keys] Walk = LAlt is written");
            Need(IsPair(GameMenu.ReadExtraKeys(text,0,"Walk"),"LAlt"),preset.Id + ": Walk reads back as Left Alt in the on-foot keys");
            Need(ControlPresets.SprintKey == "LShift" && GameMenu.SectionField(text,"keys","Sprint") == "LShift" && IsPair(GameMenu.ReadExtraKeys(text,0,"Sprint"),"LShift"),
                preset.Id + ": Sprint on Left Shift is written in [keys] and reads back as the on-foot extra");
            Need(GameMenu.SectionField(text,"on_foot","walk_scale") == "0.4",preset.Id + ": on_foot.walk_scale = 0.4 is written");
            Need(GameMenu.SectionField(text,"on_foot","sprint_mode") == preset.SprintMode,preset.Id + ": sprint mode " + preset.SprintMode);
            Need(ControlPresets.DiveOf(preset) == preset.Dive && ControlPresets.SprintModeOf(preset) == preset.SprintMode,preset.Id + ": reference Dive " + preset.Dive + " and sprint " + preset.SprintMode);
            Need(GameMenu.SectionField(text,"keys","Dive") == null,preset.Id + ": Indica-only Dive stays reference metadata, not a shared row");
            Need(GameMenu.SectionField(text,"mouse","vehicle_camera") == "free",preset.Id + ": vehicle camera free");
            var foot = GameMenu.ReadContextKeys(text,0);
            Need(IsPair(Pair(foot,"A"),"Space","Enter") && !Pair(foot,"A").Contains(Vk("Shift")) && !Pair(foot,"A").Contains(Vk("LShift")),
                preset.Id + ": A is Space, Enter and Shift no longer jumps");
            Need(IsPair(Pair(foot,"X"),"X") && !Pair(foot,"X").Contains(Vk("Space")),preset.Id + ": X is X only and Space is no longer mapped to X");
            Need(IsPair(Pair(foot,"Y"),"F"),preset.Id + ": Y stays F");
            Need(IsPair(Pair(foot,"DpadRight"),"E","Right"),preset.Id + ": DpadRight stays E, Right");
            Need(IsPair(Pair(foot,"LT"),"Mouse2"),preset.Id + ": aim is Mouse2");
            Need(IsPair(Pair(foot,"RT"),"Mouse1"),preset.Id + ": shoot is Mouse1");
            Need(IsPair(Pair(foot,"LS"),"Ctrl"),preset.Id + ": LS Ctrl");
            Need(IsPair(Pair(foot,"B"),"R","Backspace") && IsPair(Pair(foot,"LB"),"Tab") && IsPair(Pair(foot,"RB"),"Q","Mouse5"),
                preset.Id + ": other face and shoulder rows kept");
            foreach (var context in new[]{1,2,4,5}) {
                var keys = GameMenu.ReadContextKeys(text,context);
                Need(IsPair(Pair(keys,"A"),"Space","Enter") && IsPair(Pair(keys,"Y"),"F") && IsPair(Pair(keys,"DpadRight"),"E","Right") && IsPair(Pair(keys,"LT"),"Mouse2") && IsPair(Pair(keys,"RT"),"Mouse1")
                    && IsPair(Pair(keys,"X"),"X") && IsPair(Pair(keys,"B"),"R","Backspace") && IsPair(Pair(keys,"LB"),"Tab") && IsPair(Pair(keys,"RB"),"Q","Mouse5") && IsPair(Pair(keys,"LS"),"Ctrl")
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
                Need(!keys.SelectMany(p => p).Contains(lalt),preset.Id + ": Left Alt stays free of the pad and movement keys in " + GameMenu.Contexts[context]);
                foreach (int vk in keys.SelectMany(p => p).Concat(GameMenu.Contexts[context] == "aircraft"
                    ? GameMenu.FlightExtras.SelectMany(e => GameMenu.ReadExtraKeys(text,context,e)) : new int[0]).Where(v => v != 0)) {
                    Need(!forbidden.Contains(vk),preset.Id + ": " + GameMenu.Contexts[context] + " uses reserved function/overlay key " + GameMenu.KeyName(vk));
                    Need(!OverlayKey.Allowed(vk),preset.Id + ": " + GameMenu.KeyName(vk) + " is an overlay key");
                }
            }
            foreach (string extra in new[]{"SteadyAim","SensitivityDown","SensitivityUp","FreeCursor","FirstPerson"})
                Need(IsPair(GameMenu.ReadExtraKeys(text,0,extra),null),preset.Id + ": " + extra + " stays at its own value");
            Need(GameMenu.SectionField(text,"steering","gas_ramp") == null && GameMenu.SectionField(text,"steering","key_ramp") == null,
                preset.Id + ": the 1.5.0 Accelerate key ramp is not invented or reset by a preset");
            foreach (int pad in new[]{0,1,2,3})
                Need(GameMenu.ReadPad(text,pad).SequenceEqual(GameMenu.OwnPad()),preset.Id + ": pad context " + GameMenu.Contexts[pad] + " stays at its own buttons");
            if (preset == ControlPresets.Classic) {
                var footKeys = GameMenu.ReadContextKeys(text,0).SelectMany(p => p).Where(v => v != 0).ToList();
                Need(footKeys.Distinct().Count() == footKeys.Count,"Classic: no duplicate key on foot");
                Need(!footKeys.Contains(Vk("LShift")) && footKeys.Count(v => v == Vk("Space")) == 1 && footKeys.Count(v => v == Vk("X")) == 1,
                    "Classic: Shift is only Sprint and Space/X each appear once in the shared map");
                Need(!footKeys.Contains(Vk("Z")),"Classic: reference Dive Z is free of the pad keys and resolves the old duplicate Ctrl");
                Need(ControlPresets.DiveOf(preset) == "Z" && preset.SprintMode == "hold","Classic: reference Dive Z and hold (left stick) sprint");
                Need(!footKeys.Contains(Vk("Z")) && footKeys.Contains(Vk("Ctrl")),"Classic: LS keeps Ctrl, Z free for the reference Dive");
            } else {
                Need(ControlPresets.DiveOf(preset) == "Ctrl" && preset.SprintMode == "click","Modern: previous layout with reference Dive Ctrl and click (left stick) sprint");
                Need(Pair(GameMenu.ReadContextKeys(text,0),"LS")[0] == Vk("Ctrl"),"Modern: LS stays Ctrl with Dive Ctrl as in the previous layout");
            }
        }
        Need(!ControlPresets.Apply(null,0).Contains("Dive =") && !ControlPresets.Apply(null,1).Contains("Dive ="),"Indica-only Dive is not written into the shared keys section");
        Need(ControlPresets.Apply(null,0).Replace("sprint_mode = \"hold\"","sprint_mode = \"click\"") == ControlPresets.Apply(null,1),
            "Classic and Modern shared keys differ only in on_foot.sprint_mode (hold vs click, both left-stick based); Walk is Left Alt and Sprint is Left Shift in both, Dive and other Indica-only binds stay reference-only");
        string classic = ControlPresets.Apply(null,0);
        string modern = ControlPresets.Apply(null,1);
        Need(ControlPresets.Selected(classic) == 0 && ControlPresets.Selected(modern) == 1 && ControlPresets.SelectedId(modern) == "modern"
            && ControlPresets.Matches(classic,ControlPresets.Classic) && !ControlPresets.Matches(classic,ControlPresets.Modern)
            && ControlPresets.Matches(modern,ControlPresets.Modern) && !ControlPresets.Matches(modern,ControlPresets.Classic),
            "Classic and Modern remain distinguishable by their written sprint_mode (hold vs click, never holda/tap) while sharing keys");
        string legacyModern = GameMenu.WithoutFields(modern,k => k == "keys.walk" || k == "keys.sprint" || k == "on_foot.walk_scale");
        string legacyClassic = GameMenu.WithoutFields(classic,k => k == "keys.walk" || k == "keys.sprint" || k == "on_foot.walk_scale");
        Need(GameMenu.SectionField(legacyModern,"keys","Walk") == null && GameMenu.SectionField(legacyModern,"keys","Sprint") == null && GameMenu.SectionField(legacyModern,"on_foot","walk_scale") == null,"legacy Modern has no Walk, Sprint or walk_scale");
        Need(ControlPresets.Selected(legacyModern) == -1 && !ControlPresets.Matches(legacyModern,ControlPresets.Modern) && !ControlPresets.Matches(legacyModern,ControlPresets.Classic),
            "a pre-Walk Modern layout shows Custom until Classic or Modern is picked again");
        Need(ControlPresets.Selected(legacyClassic) == -1 && !ControlPresets.Matches(legacyClassic,ControlPresets.Classic) && !ControlPresets.Matches(legacyClassic,ControlPresets.Modern),
            "a pre-Walk Classic layout shows Custom until Classic or Modern is picked again");
        string backModern = ControlPresets.Apply(legacyModern,1);
        Need(ControlPresets.Matches(backModern,ControlPresets.Modern) && ControlPresets.Selected(backModern) == 1
            && GameMenu.SectionField(backModern,"keys","Walk") == "LAlt" && GameMenu.SectionField(backModern,"keys","Sprint") == "LShift" && GameMenu.SectionField(backModern,"on_foot","walk_scale") == "0.4"
            && GameMenu.SectionField(backModern,"on_foot","sprint_mode") == "click",
            "selecting the preset writes Walk, Sprint, 40 percent walk speed and click (left stick) sprint back into a legacy Modern layout");
        string backClassic = ControlPresets.Apply(legacyClassic,0);
        Need(ControlPresets.Selected(backClassic) == 0 && GameMenu.SectionField(backClassic,"keys","Walk") == "LAlt" && GameMenu.SectionField(backClassic,"keys","Sprint") == "LShift"
            && GameMenu.SectionField(backClassic,"on_foot","walk_scale") == "0.4" && GameMenu.SectionField(backClassic,"on_foot","sprint_mode") == "hold",
            "selecting the preset writes Walk, Sprint, 40 percent walk speed and hold (left stick) sprint back into a legacy Classic layout");
        Need(ControlPresets.Selected(GameMenu.WithoutFields(modern,k => k == "on_foot.walk_scale")) == 1
            && ControlPresets.Matches(GameMenu.WithoutFields(modern,k => k == "on_foot.walk_scale"),ControlPresets.Modern),
            "a missing walk_scale matches the engine's 40 percent default");
        Need(ControlPresets.Selected(GameMenu.WithoutFields(modern,k => k == "on_foot.sprint_mode")) == -1
            && ControlPresets.Selected(GameMenu.WithoutFields(classic,k => k == "on_foot.sprint_mode")) == -1
            && !ControlPresets.Matches(GameMenu.WithoutFields(modern,k => k == "on_foot.sprint_mode"),ControlPresets.Modern),
            "a missing sprint_mode never matches a preset and shows Custom");
        Need(ControlPresets.Selected(GameMenu.WithoutFields(modern,k => k == "keys.walk")) == -1,
            "a missing Walk row never matches a preset");
        Need(ControlPresets.Selected(GameMenu.WithoutFields(modern,k => k == "keys.sprint")) == -1 && ControlPresets.Selected(GameMenu.WithoutFields(classic,k => k == "keys.sprint")) == -1
            && !ControlPresets.Matches(GameMenu.WithoutFields(modern,k => k == "keys.sprint"),ControlPresets.Modern),
            "a missing Sprint row never matches a preset and shows Custom");
        foreach (string changed in new[]{
            modern.Replace("Walk = \"LAlt\"","Walk = \"RAlt\""),
            modern.Replace("Walk = \"LAlt\"","Walk = \"LAlt, RAlt\""),
            modern.Replace("Walk = \"LAlt\"","Walk = \"\""),
            modern.Replace("walk_scale = 0.4","walk_scale = 0.5"),
            modern.Replace("walk_scale = 0.4","walk_scale = 40"),
            modern.Replace("walk_scale = 0.4","walk_scale = fast"),
            modern.Replace("walk_scale = 0.4","walk_scale = \"\""),
            modern.Replace("Sprint = \"LShift\"","Sprint = \"RShift\""),
            modern.Replace("Sprint = \"LShift\"","Sprint = \"LShift, RShift\""),
            modern.Replace("Sprint = \"LShift\"","Sprint = \"\"")})
            Need(ControlPresets.Selected(changed) == -1,"a custom Walk, Sprint or walk speed stays Custom (" + changed.Split('\n').First(l => l.StartsWith("Walk =") || l.StartsWith("Sprint =") || l.StartsWith("walk_scale =")) + ")");
        Need(ControlPresets.Selected(modern.Replace("walk_scale = 0.4","walk_scale = 0.40")) == 1 && ControlPresets.Selected(modern.Replace("Walk = \"LAlt\"","Walk = \"LAlt, \"")) == 1
            && ControlPresets.Selected(modern.Replace("Sprint = \"LShift\"","Sprint = \"LShift, \"")) == 1,
            "Walk, Sprint and walk_scale in the engine's written form still match the preset");
        string customWalk = modern.Replace("Walk = \"LAlt\"","Walk = \"RAlt\"").Replace("walk_scale = 0.4","walk_scale = 0.5");
        foreach (int which in new[]{0,1}) {
            string restored = ControlPresets.Apply(customWalk,which);
            Need(ControlPresets.Selected(restored) == which && GameMenu.SectionField(restored,"keys","Walk") == "LAlt" && GameMenu.SectionField(restored,"keys","Sprint") == "LShift"
                && GameMenu.SectionField(restored,"on_foot","walk_scale") == "0.4"
                && GameMenu.SectionField(restored,"on_foot","sprint_mode") == ControlPresets.All[which].SprintMode,
                "an explicit preset pick restores Walk LAlt, Sprint LShift, 40 percent and the preset's sprint mode");
        }
        Need(ControlPresets.Selected(ControlPresets.Apply(classic,1)) == 1 && ControlPresets.Selected(ControlPresets.Apply(modern,0)) == 0
            && GameMenu.SectionField(ControlPresets.Apply(modern,0),"on_foot","sprint_mode") == "hold"
            && GameMenu.SectionField(ControlPresets.Apply(modern,0),"keys","Walk") == "LAlt"
            && GameMenu.SectionField(ControlPresets.Apply(modern,0),"keys","Sprint") == "LShift",
            "switching between Classic and Modern changes only the shared preset fields cleanly");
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
            Need(IsPair(GameMenu.ReadExtraKeys(merged,0,"Walk"),"LAlt") && IsPair(GameMenu.ReadExtraKeys(merged,0,"Sprint"),"LShift") && IsPair(GameMenu.ReadExtraKeys(merged,0,"SteadyAim"),"Mouse4")
                && GameMenu.SectionField(merged,"on_foot","walk_scale") == "0.4",
                preset.Id + ": Walk LAlt, Sprint LShift and 40% walk speed applied while other extra binds stay");
            Need(ControlPresets.Apply(merged,which) == merged,preset.Id + ": applying again changes nothing");
        }
        string custom = modern.Replace("sprint_mode = \"click\"","sprint_mode = \"holda\"");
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
        Console.WriteLine("controlPresets: Indica Classic is the default selection (A Space/Enter jump, X X only, Sprint Left Shift hold left stick, Walk Left Alt at 40%, Dive Z, Y F, DpadRight E/Right, aim Mouse2, shoot Mouse1),"
            + " Indica Modern shares the same keys/Walk/Sprint with click left stick sprint and Dive Ctrl and stays distinct by sprint_mode, never holda/tap (which emit gamepad A/jump), pre-Walk/Sprint layouts show Custom until re-picked, custom Walk/Sprint/walk speed stays custom,"
            + " labels in " + Locale.Codes.Length + " languages, no function/overlay hotkey conflict, Left Alt free of pad keys, gas_ramp and per-context pad sections kept,"
            + " other settings and extra binds kept, no silent overwrite");
    }
}
}
