// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;

namespace Coroq {
internal static class ControlPresetsChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("controlPresets: " + what); }
    static int Vk(string name) { return GameMenu.ParseKey(name); }
    static int ActionIndex(string name) { return Array.IndexOf(GameMenu.Actions,name); }
    static int[] Pair(int[][] keys,string action) { return keys[ActionIndex(action)]; }
    static bool IsPair(int[] pair,string a,string b = null) { return pair != null && pair[0] == Vk(a) && pair[1] == (b == null ? 0 : Vk(b)); }
    static bool Same(int[][] a,int[][] b) { return KeyContextChecks.Same(a,b); }
    static int[][] ClassicKeys() {
        var keys = GameMenu.DefaultKeys();
        keys[ActionIndex("DpadDown")] = new[]{ Vk("Down"), Vk("Z") };
        return keys;
    }
    static readonly string[] LegacyAircraftExtras = {"YawLeft","YawRight","RollLeft","RollRight","AircraftFire"};
    static readonly Regex ForbiddenWords = new Regex(@"\b(modern|holda|tap|hold|click)\b",RegexOptions.IgnoreCase);

    static string OldBadOverlay(string sprintMode) {
        return "[keys]\nA = \"Space, Enter\"\nSprint = \"LShift\"\nX = \"X\"\nDive = \"G\"\nSteadyAim = \"O\"\nWalk = \"RAlt\"\n\n"
            + "[keys.vehicle]\nA = \"Space, Enter\"\nX = \"X\"\n\n"
            + "[keys.boat]\nX = \"X\"\n\n"
            + "[keys.aircraft]\nA = \"Enter, Space\"\nX = \"R\"\nY = \"F\"\nYawLeft = \"A\"\nYawRight = \"D\"\nRollLeft = \"Numpad4\"\nRollRight = \"Numpad6\"\nAircraftFire = \"Mouse1\"\n\n"
            + "[keys.menu]\nA = \"Space, Enter\"\n\n"
            + "[keys.passenger]\nA = \"Space, Enter\"\n\n"
            + (sprintMode == null ? "" : "[on_foot]\nsprint_mode = \"" + sprintMode + "\"\nwalk_scale = 0.5\n\n")
            + "[mouse]\nenabled = false\nsensitivity = 1.5\nvehicle_camera = \"free\"\ninvert_y = true\n\n"
            + "[prompts]\nstyle = \"console\"\n\n"
            + "[steering]\nkey_ramp = 0\ngas_ramp = 700\n\n"
            + "[pad]\nA = \"B\"\n\n[pad.vehicle]\nX = \"Y\"\n";
    }

    internal static void Run(string root) {
        Need(ControlPresets.Default != null && ControlPresets.Default.Id == ControlPresets.ClassicId && ControlPresets.Classic.IsDefault,
            "Indica Classic is the default selection for new installs");
        Need(ControlPresets.All.Length == 1 && ControlPresets.All[0] == ControlPresets.Classic && ControlPresets.All[0].Id == "classic"
            && ControlPresets.Find(0) == ControlPresets.Classic && ControlPresets.Find(1) == null,
            "Indica Classic is the only offered preset (Indica Modern is dropped)");
        bool rejected = false;
        try { ControlPresets.Apply(null,1); } catch (ArgumentOutOfRangeException) { rejected = true; }
        Need(rejected,"only preset index 0 exists");
        Need(ControlPresets.WalkOf(ControlPresets.Classic) == ControlPresets.WalkKey && ControlPresets.WalkKey == "LAlt"
            && ControlPresets.WalkScaleOf(ControlPresets.Classic) == ControlPresets.WalkScale && ControlPresets.WalkScale == "0.4",
            "Indica Classic's only additions are Walk LAlt and walk_scale 0.4");
        foreach (string code in Locale.Codes) {
            Need(GameMenu.Text(code,"menu.keys.preset.classic") == "Indica Classic",code + ": Indica Classic label");
            Need(GameMenu.Text(code,"menu.keys.preset.modern") == null,code + ": removed Indica Modern label");
            foreach (string key in new[]{"menu.keys.preset","menu.keys.preset.custom","menu.keys.preset.help"}) {
                string words = GameMenu.Text(code,key);
                Need(!String.IsNullOrWhiteSpace(words),code + ": " + key);
                Need(!words.ToLowerInvariant().Contains("coroq"),code + ": " + key + " names Coroq");
            }
            string help = GameMenu.Text(code,"menu.keys.preset.help");
            Need(help.Contains("Alt") && help.Contains("Z") && !help.Contains("RightStickMouse = ") && help.Contains("40"),code + ": preset help documents Walk on Alt at 40%, D-pad Down on Z and never binds RightStickMouse");
            Need(!help.ToLowerInvariant().Contains("indica modern") && !help.ToLowerInvariant().Contains("sprint_mode") && !ForbiddenWords.IsMatch(help),
                code + ": preset help has no Modern/sprint_mode/holda/tap/hold/click claims");
            string hint = new Locale(code,code).Strings["kbPresetSliderHint"];
            Need(!String.IsNullOrWhiteSpace(hint) && hint.Contains("Alt") && hint.Contains("Z") && hint.Contains("40") && !hint.ToLowerInvariant().Contains("coroq"),code + ": preset slider hint documents Walk Alt 40% and Z on D-pad Down");
            Need(!hint.ToLowerInvariant().Contains("indica modern") && !hint.ToLowerInvariant().Contains("sprint_mode") && !ForbiddenWords.IsMatch(hint),
                code + ": preset slider hint has no Modern/sprint_mode/holda/tap/hold/click claims");
        }
        Need(ControlPresets.Selected(null) == 0 && ControlPresets.Selected("") == 0 && ControlPresets.Selected("  \n\t") == 0
            && ControlPresets.SelectedId(null) == "classic",
            "a new install selects Indica Classic without writing a file");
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
        }

        // Apply to a fresh overlay: stock Action game bindings in every context except DpadDown = Down, Z, plus Walk LAlt and walk_scale 0.4 only.
        int[][] gameStock = GameMenu.DefaultKeys();
        int[][] stock = ClassicKeys();
        Need(IsPair(Pair(gameStock,"DpadDown"),"Down") && !Pair(gameStock,"DpadDown").Contains(Vk("Z")),"stock DefaultKeys has DpadDown on Down only");
        Need(IsPair(Pair(stock,"DpadDown"),"Down","Z") && Enumerable.Range(0,GameMenu.Actions.Length).Where(a => a != ActionIndex("DpadDown")).All(a => stock[a].SequenceEqual(gameStock[a])),
            "Indica Classic equals stock DefaultKeys except DpadDown = Down, Z (Down arrow still works, Z is second, all other stock keys exact)");
        int zvk = Vk("Z");
        Need(zvk == 0x5A && GameMenu.KeyName(zvk) == "Z" && !GameMenu.Actions.Contains("Z") && !gameStock.SelectMany(p => p).Contains(zvk),
            "Z is VK 0x5A and unused in the stock Action map");
        Need(Enumerable.Range(0,GameMenu.Contexts.Length).All(c => GameMenu.ContextDefaults(c).SelectMany(p => p).All(v => v != zvk)),
            "Z is unused in the stock DRIVING/FLYING/MENUS tables");
        Need(GameMenu.Reserved(zvk,OverlayKey.Insert) == null && KeybindEditor.RefuseKey(zvk,OverlayKey.Insert,OverlayKey.F9) == null,
            "Z is free of overlay, panel and system reservations");
        Need(IsPair(Pair(stock,"A"),"Enter","Space") && IsPair(Pair(stock,"B"),"Backspace","LCtrl") && IsPair(Pair(stock,"X"),"R")
            && IsPair(Pair(stock,"Y"),"F") && IsPair(Pair(stock,"LB"),"Tab","Mouse4") && IsPair(Pair(stock,"RB"),"Q","Mouse5")
            && IsPair(Pair(stock,"LT"),"Mouse2") && IsPair(Pair(stock,"RT"),"Mouse1") && IsPair(Pair(stock,"LS"),"LShift")
            && IsPair(Pair(stock,"RS"),"C","Mouse3") && IsPair(Pair(stock,"View"),"V") && IsPair(Pair(stock,"Menu"),"Esc","P")
            && IsPair(Pair(stock,"DpadUp"),"Up") && IsPair(Pair(stock,"DpadDown"),"Down","Z") && IsPair(Pair(stock,"DpadLeft"),"Left","WheelUp")
            && IsPair(Pair(stock,"DpadRight"),"Right","WheelDown") && IsPair(Pair(stock,"MoveUp"),"W") && IsPair(Pair(stock,"MoveDown"),"S")
            && IsPair(Pair(stock,"MoveLeft"),"A") && IsPair(Pair(stock,"MoveRight"),"D") && IsPair(Pair(stock,"LookUp"),"I")
            && IsPair(Pair(stock,"LookDown"),"K") && IsPair(Pair(stock,"LookLeft"),"J") && IsPair(Pair(stock,"LookRight"),"L"),
            "Indica Classic list: A Enter/Space, B Backspace/LCtrl, X R, Y F, LB Tab/Mouse4, RB Q/Mouse5, LT Mouse2, RT Mouse1, LS LShift, RS C/Mouse3, View V, Menu Esc/P, Dpad Up/Down+Z/Left+WheelUp/Right+WheelDown, Move W/S/A/D, Look I/K/J/L");

        string classic = ControlPresets.Apply(null,0);
        Need(ControlPresets.Matches(classic,ControlPresets.Classic) && ControlPresets.Selected(classic) == 0 && ControlPresets.SelectedId(classic) == "classic",
            "Indica Classic is detected once applied (" + ControlPresets.Selected(classic) + ")");
        for (int context = 0; context < GameMenu.Contexts.Length; context++) {
            Need(Same(GameMenu.ReadContextKeys(classic,context),stock),
                "Apply writes stock DefaultKeys for " + GameMenu.Contexts[context]);
            Need(KeybindEditor.KeyboardConflicts(classic,context).Count == 0,
                "Apply leaves no keyboard conflicts in " + GameMenu.Contexts[context]);
        }
        Need(GameMenu.SectionField(classic,"keys","Walk") == "LAlt" && IsPair(GameMenu.ReadExtraKeys(classic,0,"Walk"),"LAlt"),
            "Apply writes only the approved Walk = LAlt extra in [keys]");
        Need(GameMenu.SectionField(classic,"on_foot","walk_scale") == "0.4","Apply writes on_foot.walk_scale = 0.4");
        Need(GameMenu.SectionField(classic,"keys","Sprint") == null && IsPair(GameMenu.ReadExtraKeys(classic,0,"Sprint"),null) && !classic.Contains("Sprint ="),
            "Apply writes no [keys] Sprint extra");
        Need(GameMenu.SectionField(classic,"on_foot","sprint_mode") == null && !classic.Contains("sprint_mode"),
            "Apply does not write on_foot.sprint_mode");
        Need(!classic.Contains("[mouse]") && !classic.Contains("[prompts]") && GameMenu.SectionField(classic,"mouse","vehicle_camera") == null
            && GameMenu.SectionField(classic,"mouse","invert_y") == null && GameMenu.SectionField(classic,"prompts","style") == null,
            "Apply writes no mouse, prompts, vehicle_camera or invert_y settings");
        Need(GameMenu.SectionField(classic,"keys","Dive") == null && !classic.Contains("Dive =") && !classic.Contains("RightStickMouse"),
            "Indica-only Dive stays reference metadata, not a shared row");
        foreach (string extra in LegacyAircraftExtras)
            Need(GameMenu.SectionField(classic,"keys.aircraft",extra) == null && IsPair(GameMenu.ReadExtraKeys(classic,GameMenu.Aircraft,extra),null)
                && !classic.Contains(extra + " ="),"Apply writes no legacy aircraft extra " + extra);
        Need(!classic.Contains("# Extra flight keys") && !classic.Contains("YawLeft and YawRight"),"Apply writes no legacy aircraft extra comments");
        Need(ControlPresets.Apply(classic,0) == classic,"applying Indica Classic again changes nothing");

        // Classic map + Walk + 0.4 matches; a missing walk_scale matches the engine's 40% default; sprint_mode/mouse/prompts are ignored.
        string clean = classic;
        Need(ControlPresets.Matches(clean,ControlPresets.Classic) && ControlPresets.Selected(clean) == 0,
            "Classic map (DpadDown Down, Z) + Walk LAlt + walk_scale 0.4 matches Indica Classic");
        string cleanNoScale = GameMenu.WithoutFields(clean,k => k == "on_foot.walk_scale");
        Need(ControlPresets.Matches(cleanNoScale,ControlPresets.Classic) && ControlPresets.Selected(cleanNoScale) == 0,
            "a missing walk_scale matches the engine's 40 percent default");
        Need(ControlPresets.Selected(clean.Replace("walk_scale = 0.4","walk_scale = 0.40")) == 0
            && ControlPresets.Selected(clean.Replace("Walk = \"LAlt\"","Walk = \"LAlt, \"")) == 0,
            "Walk and walk_scale in the engine's written form still match Indica Classic");
        foreach (string mode in new[]{"holda","tap","hold","click",null}) {
            string withMode = mode == null ? clean : clean.Replace("walk_scale = 0.4","walk_scale = 0.4\nsprint_mode = \"" + mode + "\"");
            Need(ControlPresets.Matches(withMode,ControlPresets.Classic) && ControlPresets.Selected(withMode) == 0,
                "sprint_mode is ignored by Matches (" + (mode ?? "none") + ")");
        }
        string unrelated = clean.Replace("walk_scale = 0.4","walk_scale = 0.4\nsprint_mode = \"holda\"\n\n[mouse]\nenabled = false\nsensitivity = 2.5\n\n[prompts]\nstyle = \"console\"\n\n[steering]\ngas_ramp = 700");
        Need(ControlPresets.Matches(unrelated,ControlPresets.Classic) && ControlPresets.Selected(unrelated) == 0,
            "unrelated sprint_mode, mouse, prompts and steering settings are ignored by Matches");

        // Anything else shows Custom and never matches.
        foreach (string changed in new[]{
            GameMenu.WithoutFields(clean,k => k == "keys.walk"),
            clean.Replace("Walk = \"LAlt\"","Walk = \"RAlt\""),
            clean.Replace("Walk = \"LAlt\"","Walk = \"LAlt, RAlt\""),
            clean.Replace("Walk = \"LAlt\"","Walk = \"\""),
            clean.Replace("Walk = \"LAlt\"","Walk = \"LAlt\"\nSprint = \"LShift\""),
            clean.Replace("Walk = \"LAlt\"","Walk = \"LAlt\"\nSprint = \"RShift\""),
            clean.Replace("Walk = \"LAlt\"","Walk = \"LAlt\"\nSprint = \"\""),
            clean.Replace("Walk = \"LAlt\"","Walk = \"LAlt\"\nA = \"Enter\""),
            clean.Replace("Walk = \"LAlt\"","Walk = \"LAlt\"\nX = \"X\""),
            clean.Replace("Walk = \"LAlt\"","Walk = \"LAlt\"\nLS = \"Ctrl\""),
            clean.Replace("DpadDown = \"Down, Z\"","DpadDown = \"Down\""),
            clean.Replace("DpadDown = \"Down, Z\"","DpadDown = \"Z\""),
            clean.Replace("DpadDown = \"Down, Z\"","DpadDown = \"Down, X\""),
            clean.Replace("DpadDown = \"Down, Z\"","DpadDown = \"Z, Down\""),
            GameMenu.WithSectionField(clean,"keys.vehicle","DpadDown","\"Down\""),
            clean.Replace("walk_scale = 0.4","walk_scale = 0.5"),
            clean.Replace("walk_scale = 0.4","walk_scale = 40"),
            clean.Replace("walk_scale = 0.4","walk_scale = fast"),
            clean.Replace("walk_scale = 0.4","walk_scale = \"\""),
            clean + "\n[keys.vehicle]\nA = \"F\"\n",
            clean + "\n[keys.aircraft]\nX = \"F\"\n",
            clean + "\n[keys.aircraft]\nRollLeft = \"Numpad4\"\n",
            clean + "\n[keys.aircraft]\nYawLeft = \"A\"\n"})
            Need(ControlPresets.Selected(changed) == -1 && !ControlPresets.Matches(changed,ControlPresets.Classic),
                "a custom layout shows Custom (" + changed.Split('\n').FirstOrDefault(l => l.Length > 0) + ")");
        Need(ControlPresets.SelectedId(clean.Replace("Walk = \"LAlt\"","Walk = \"RAlt\"")) == "" && !ControlPresets.Matches(clean, null),
            "custom selection has no preset id and a null preset never matches");

        // Old 0.3.1/0.3.2-bad preset overlays become clean stock Action + Walk + walk_scale while unrelated settings stay.
        foreach (string mode in new[]{"holda","tap","hold","click",null}) {
            string old = OldBadOverlay(mode);
            Need(ControlPresets.Selected(old) == -1 && !ControlPresets.Matches(old,ControlPresets.Classic),"old custom preset overlay is Custom before applying (" + (mode ?? "none") + ")");
            string fixedText = ControlPresets.Apply(old,0);
            Need(ControlPresets.Matches(fixedText,ControlPresets.Classic) && ControlPresets.Selected(fixedText) == 0,"old preset overlay matches Indica Classic after applying (" + (mode ?? "none") + ")");
            for (int context = 0; context < GameMenu.Contexts.Length; context++) {
                Need(Same(GameMenu.ReadContextKeys(fixedText,context),stock),"old overlay becomes stock Action in " + GameMenu.Contexts[context]);
                Need(KeybindEditor.KeyboardConflicts(fixedText,context).Count == 0,"old overlay has no conflicts in " + GameMenu.Contexts[context]);
            }
            Need(GameMenu.SectionField(fixedText,"keys","Sprint") == null && !fixedText.Contains("Sprint =") && IsPair(GameMenu.ReadExtraKeys(fixedText,0,"Sprint"),null),
                "old Sprint extra is removed so Shift can never trigger A via Sprint");
            foreach (string extra in LegacyAircraftExtras)
                Need(GameMenu.SectionField(fixedText,"keys.aircraft",extra) == null && IsPair(GameMenu.ReadExtraKeys(fixedText,GameMenu.Aircraft,extra),null)
                    && !fixedText.Contains(extra + " ="),"old legacy aircraft extra " + extra + " is removed");
            Need(!fixedText.Contains("# Extra flight keys") && !fixedText.Contains("YawLeft and YawRight"),"old legacy aircraft extra comments are removed");
            Need(GameMenu.SectionField(fixedText,"keys","Walk") == "LAlt" && GameMenu.SectionField(fixedText,"on_foot","walk_scale") == "0.4",
                "old overlay gets Walk LAlt and walk_scale 0.4");
            Need(GameMenu.SectionField(fixedText,"on_foot","sprint_mode") == mode,
                "on_foot.sprint_mode is left untouched (" + (mode ?? "absent") + ")");
            Need(IsPair(GameMenu.ReadExtraKeys(fixedText,0,"SteadyAim"),"O") && IsPair(GameMenu.ReadExtraKeys(fixedText,0,"Dive"),"G"),
                "extra user keys SteadyAim and Dive are preserved");
            Need(IsPair(Pair(GameMenu.ReadContextKeys(fixedText,0),"DpadDown"),"Down","Z"),
                "old overlay gets DpadDown = Down, Z (Z alternative for map/character wheel)");
            Need(GameMenu.SectionField(fixedText,"mouse","enabled") == "false" && GameMenu.SectionField(fixedText,"mouse","sensitivity") == "1.5"
                && GameMenu.SectionField(fixedText,"mouse","vehicle_camera") == "free" && GameMenu.SectionField(fixedText,"mouse","invert_y") == "true"
                && GameMenu.SectionField(fixedText,"prompts","style") == "console" && GameMenu.SectionField(fixedText,"steering","gas_ramp") == "700"
                && GameMenu.SectionField(fixedText,"steering","key_ramp") == "0",
                "mouse, prompts and steering settings are preserved untouched");
            Need(GameMenu.ReadPad(fixedText,0)[0] == GameMenu.PadIndex("B") && GameMenu.ReadPad(fixedText,1)[2] == GameMenu.PadIndex("Y"),
                "controller bindings are preserved untouched");
            Need(ControlPresets.Apply(fixedText,0) == fixedText,"applying Indica Classic to the fixed overlay again changes nothing");
        }
        string oldNoMode = ControlPresets.Apply(OldBadOverlay(null),0);
        Need(GameMenu.SectionField(oldNoMode,"on_foot","sprint_mode") == null && !oldNoMode.Contains("sprint_mode"),
            "Apply never adds on_foot.sprint_mode when the overlay had none");

        // Merge with unrelated sections, extras and custom gas_ramp/pad settings.
        string sample = "[keys]\nSprint = \"Z\"\nSteadyAim = \"Mouse4\"\nWalk = \"RAlt\"\n\n[overlay]\nopacity = 20\n\n[steering]\nkey_ramp = 0\ngas_ramp = 700\n\n[pad]\nA = \"B\"\nignore_kbm = true\nbumper_yaw = true\n\n[pad.vehicle]\nX = \"Y\"\n\n[pad.boat]\nRT = \"A\"\n\n[pad.aircraft]\nA = \"X\"\n\n[mouse]\nsensitivity = 1.5\nenabled = false\n\n[prompts]\nstyle = \"console\"\n\n[on_foot]\nsprint_mode = \"click\"\nwalk_scale = 0.5\n";
        string merged = ControlPresets.Apply(sample,0);
        Need(merged.Contains("opacity = 20") && merged.Contains("[pad]") && merged.Contains("A = \"B\"") && GameMenu.SectionField(merged,"mouse","sensitivity") == "1.5",
            "other settings and sections are kept");
        Need(GameMenu.SectionField(merged,"steering","gas_ramp") == "700" && GameMenu.SectionField(merged,"steering","key_ramp") == "0",
            "Accelerate key gas_ramp and Steering keys key_ramp are kept as they were");
        Need(GameMenu.ReadPad(merged,0)[0] == GameMenu.PadIndex("B") && GameMenu.ReadPad(merged,0)[1] == 1 && GameMenu.ReadBumperYaw(merged)
            && GameMenu.ReadPad(merged,1)[2] == GameMenu.PadIndex("Y") && GameMenu.ReadPad(merged,2)[7] == 0 && GameMenu.ReadPad(merged,3)[0] == 2,
            "on-foot and per-context controller sections are kept");
        Need(GameMenu.SectionField(merged,"mouse","enabled") == "false" && GameMenu.SectionField(merged,"prompts","style") == "console"
            && GameMenu.SectionField(merged,"on_foot","sprint_mode") == "click" && IsPair(GameMenu.ReadExtraKeys(merged,0,"SteadyAim"),"Mouse4"),
            "mouse, prompts, sprint_mode and extra binds are kept");
        Need(ControlPresets.Matches(merged,ControlPresets.Classic) && ControlPresets.Selected(merged) == 0,
            "Indica Classic is selected even with custom gas_ramp, pad and unrelated settings");
        Need(GameMenu.SectionField(merged,"keys","Sprint") == null && GameMenu.SectionField(merged,"keys","Walk") == "LAlt"
            && GameMenu.SectionField(merged,"on_foot","walk_scale") == "0.4" && IsPair(GameMenu.ReadExtraKeys(merged,0,"Walk"),"LAlt"),
            "Walk LAlt and 40% walk speed applied while Sprint is removed");
        Need(ControlPresets.Apply(merged,0) == merged,"applying again changes nothing");

        // Applying is a pure string operation: reading/selecting never writes the existing file.
        string dir = Path.Combine(root,"control-presets"); Directory.CreateDirectory(dir);
        string file = Path.Combine(dir,OverlayKey.FileName);
        byte[] before = System.Text.Encoding.UTF8.GetBytes(OldBadOverlay("holda"));
        File.WriteAllBytes(file,before);
        string existing = File.ReadAllText(file);
        Need(ControlPresets.Selected(existing) == -1 && File.ReadAllBytes(file).SequenceEqual(before),
            "reading an old custom overlay selects Custom and writes nothing");
        string picked = ControlPresets.Apply(existing,0);
        Need(ControlPresets.Matches(picked,ControlPresets.Classic) && ControlPresets.Selected(picked) == 0
            && GameMenu.SectionField(picked,"steering","gas_ramp") == "700" && File.ReadAllBytes(file).SequenceEqual(before),
            "switching is computed for an explicit pick and the existing file stays untouched until then");
        Console.WriteLine("controlPresets: Indica Classic is the only preset and default selection (stock Action game bindings in every context except DpadDown = Down, Z, Walk Left Alt at 40%, no Sprint extra, no sprint_mode/holda/tap, legacy Yaw/Roll/Fire extras removed, custom keys/Walk/walk speed/Sprint/DpadDown show Custom, unrelated settings kept, labels in " + Locale.Codes.Length + " languages, no conflicts)");
    }
}
}
