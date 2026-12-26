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
    static readonly string[] LegacyAircraftExtras = {"YawLeft","YawRight","RollLeft","RollRight","AircraftFire"};
    static readonly Regex ForbiddenWords = new Regex(@"\b(modern|holda|tap|hold|click)\b",RegexOptions.IgnoreCase);

    static int[][] BaseKeys() {
        int[][] keys = GameMenu.DefaultKeys();
        int caps = Vk("CapsLock");
        keys[ActionIndex("DpadDown")] = new[]{ Vk("Down"), Vk("Z") };
        keys[ActionIndex("LS")] = new[]{ Vk("LShift"), caps };
        keys[ActionIndex("RS")] = new[]{ Vk("C"), caps };
        return keys;
    }
    static int[][] ExpectedKeys(int context) {
        if (context == 0) return BaseKeys();
        int[][] keys = GameMenu.ContextDefaults(context);
        if (context == 1 || context == 2)
            keys[ActionIndex("RB")] = new[]{ Vk("Mouse1"), Vk("Q") };
        return keys;
    }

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
            && ControlPresets.WalkScaleOf(ControlPresets.Classic) == ControlPresets.WalkScale && ControlPresets.WalkScale == "0.4"
            && ControlPresets.DpadDownKey == "Z" && ControlPresets.CapsLockKey == "CapsLock",
            "Indica Classic constants: Walk LAlt, DpadDown Z, CapsLock, walk_scale 0.4");
        foreach (string code in Locale.Codes) {
            Need(GameMenu.Text(code,"menu.keys.preset.classic") == "Indica Classic",code + ": Indica Classic label");
            Need(GameMenu.Text(code,"menu.keys.preset.modern") == null,code + ": removed Indica Modern label");
            foreach (string key in new[]{"menu.keys.preset","menu.keys.preset.custom","menu.keys.preset.help"}) {
                string words = GameMenu.Text(code,key);
                Need(!String.IsNullOrWhiteSpace(words),code + ": " + key);
                Need(!words.ToLowerInvariant().Contains("coroq"),code + ": " + key + " names Coroq");
            }
            string help = GameMenu.Text(code,"menu.keys.preset.help");
            Need(help.Contains("Alt") && help.Contains("Z") && help.Contains("CapsLock") && help.Contains("Mouse1") && help.Contains("Q") && help.Contains("40"),
                code + ": preset help documents Walk Alt 40%, D-pad Down Z, CapsLock LS/RS and vehicle/boat RB Mouse1, Q");
            Need(!help.Contains("RightStickMouse = ") && !help.ToLowerInvariant().Contains("indica modern")
                && !help.ToLowerInvariant().Contains("sprint_mode") && !ForbiddenWords.IsMatch(help),
                code + ": preset help has no RightStickMouse, Modern/sprint_mode/holda/tap/hold/click claims");
            string hint = new Locale(code,code).Strings["kbPresetSliderHint"];
            Need(!String.IsNullOrWhiteSpace(hint) && hint.Contains("Alt") && hint.Contains("Z") && hint.Contains("CapsLock") && hint.Contains("Mouse1")
                && hint.Contains("Q") && hint.Contains("40") && !hint.ToLowerInvariant().Contains("coroq"),
                code + ": preset slider hint documents Alt 40%, Z on D-pad Down, CapsLock LS/RS and vehicle/boat RB Mouse1, Q");
            Need(!hint.ToLowerInvariant().Contains("indica modern") && !hint.ToLowerInvariant().Contains("sprint_mode")
                && !ForbiddenWords.IsMatch(hint) && !hint.EndsWith(".",StringComparison.Ordinal) && !hint.EndsWith("\u3002",StringComparison.Ordinal),
                code + ": preset slider hint has no Modern/sprint_mode/holda/tap/hold/click claims and no terminal stop");
        }
        Need(ControlPresets.Selected(null) == 0 && ControlPresets.Selected("") == 0 && ControlPresets.Selected("  \n\t") == 0
            && ControlPresets.SelectedId(null) == "classic" && ControlPresets.Matches(null,ControlPresets.Classic) == false,
            "a new install selects Indica Classic without writing a file");
        int lalt = Vk("LAlt"), z = Vk("Z"), caps = Vk("CapsLock");
        Need(lalt == 0xA4 && GameMenu.KeyName(lalt) == "LAlt" && GameMenu.KeyLabel("en",lalt) == "Left Alt","Left Alt is VK 0xA4, written LAlt");
        Need(!OverlayKey.Allowed(lalt) && GameMenu.Reserved(lalt,OverlayKey.Insert) == null,"Left Alt is free of overlay, panel and system reservations");
        Need(z == 0x5A && GameMenu.KeyName(z) == "Z" && GameMenu.Reserved(z,OverlayKey.Insert) == null && KeybindEditor.RefuseKey(z,OverlayKey.Insert,OverlayKey.F9) == null,
            "Z is VK 0x5A and free of overlay, panel and system reservations");
        Need(caps == 0x14 && GameMenu.KeyName(caps) == "CapsLock" && GameMenu.Reserved(caps,OverlayKey.Insert) == null && KeybindEditor.RefuseKey(caps,OverlayKey.Insert,OverlayKey.F9) == null,
            "CapsLock is VK 0x14 and free of overlay, panel and system reservations");
        Need(GameMenu.Actions.Contains("LS") && GameMenu.Actions.Contains("RS") && GameMenu.Actions.Contains("DpadDown") && GameMenu.Actions.Contains("RB"),
            "LS, RS, DpadDown and RB are stock action names");
        Need(!GameMenu.Actions.Contains("RightStickMouse") && !Shell.FootExtras.Contains("RightStickMouse") && !GameMenu.FlightExtras.Contains("RightStickMouse"),
            "RightStickMouse is absent from the 1.5.0 controls schema");
        foreach (string code in Locale.Codes) {
            foreach (string key in new[]{"bind.Walk","bind.Walk.help","menu.walk_speed","menu.walk_speed.help"}) {
                string words = GameMenu.Text(code,key);
                Need(!String.IsNullOrWhiteSpace(words),code + ": " + key);
            }
        }

        // Stock maps: DefaultKeys plus only DpadDown Down/Z, LS LShift/CapsLock, RS C/CapsLock on foot; vehicle/boat RB Mouse1/Q.
        int[][] gameStock = GameMenu.DefaultKeys();
        int[][] baseKeys = BaseKeys();
        Need(IsPair(Pair(gameStock,"A"),"Enter","Space") && IsPair(Pair(gameStock,"B"),"Backspace","LCtrl") && IsPair(Pair(gameStock,"X"),"R")
            && IsPair(Pair(gameStock,"Y"),"F") && IsPair(Pair(gameStock,"LB"),"Tab","Mouse4") && IsPair(Pair(gameStock,"RB"),"Q","Mouse5")
            && IsPair(Pair(gameStock,"LT"),"Mouse2") && IsPair(Pair(gameStock,"RT"),"Mouse1") && IsPair(Pair(gameStock,"LS"),"LShift")
            && IsPair(Pair(gameStock,"RS"),"C","Mouse3") && IsPair(Pair(gameStock,"View"),"V") && IsPair(Pair(gameStock,"Menu"),"Esc","P")
            && IsPair(Pair(gameStock,"DpadUp"),"Up") && IsPair(Pair(gameStock,"DpadDown"),"Down") && IsPair(Pair(gameStock,"DpadLeft"),"Left","WheelUp")
            && IsPair(Pair(gameStock,"DpadRight"),"Right","WheelDown") && IsPair(Pair(gameStock,"MoveUp"),"W") && IsPair(Pair(gameStock,"MoveDown"),"S")
            && IsPair(Pair(gameStock,"MoveLeft"),"A") && IsPair(Pair(gameStock,"MoveRight"),"D") && IsPair(Pair(gameStock,"LookUp"),"I")
            && IsPair(Pair(gameStock,"LookDown"),"K") && IsPair(Pair(gameStock,"LookLeft"),"J") && IsPair(Pair(gameStock,"LookRight"),"L"),
            "GameMenu.DefaultKeys is the stock Action game list");
        Need(IsPair(Pair(baseKeys,"DpadDown"),"Down","Z") && IsPair(Pair(baseKeys,"LS"),"LShift","CapsLock") && IsPair(Pair(baseKeys,"RS"),"C","CapsLock"),
            "Indica Classic base adds only DpadDown Down,Z; LS LShift,CapsLock; RS C,CapsLock");
        Need(IsPair(Pair(baseKeys,"A"),"Enter","Space") && IsPair(Pair(baseKeys,"B"),"Backspace","LCtrl") && IsPair(Pair(baseKeys,"X"),"R")
            && IsPair(Pair(baseKeys,"Y"),"F") && IsPair(Pair(baseKeys,"RB"),"Q","Mouse5") && IsPair(Pair(baseKeys,"RT"),"Mouse1"),
            "Indica Classic keeps stock A/X/B/Y/RB/RT with no A/X/B overrides");
        int[] changedActions = { ActionIndex("DpadDown"), ActionIndex("LS"), ActionIndex("RS") };
        Need(Enumerable.Range(0,GameMenu.Actions.Length).Where(a => !changedActions.Contains(a)).All(a => baseKeys[a].SequenceEqual(gameStock[a])),
            "all other stock Action keys are verbatim");
        foreach (int context in new[]{1,2}) {
            int[][] want = ExpectedKeys(context);
            Need(IsPair(Pair(want,"RB"),"Mouse1","Q") && Enumerable.Range(0,GameMenu.Actions.Length).Where(a => a != ActionIndex("RB")).All(a => want[a].SequenceEqual(GameMenu.ContextDefaults(context)[a])),
                GameMenu.Contexts[context] + ": stock context defaults with only RB = Mouse1, Q");
        }
        foreach (int context in new[]{3,4,5})
            Need(Same(ExpectedKeys(context),GameMenu.ContextDefaults(context)),GameMenu.Contexts[context] + ": stock context defaults");

        // Fresh Apply: exact preset + Walk LAlt + walk_scale 0.4 + mouse.enabled true only.
        string classic = ControlPresets.Apply(null,0);
        Need(ControlPresets.Matches(classic,ControlPresets.Classic) && ControlPresets.Selected(classic) == 0 && ControlPresets.SelectedId(classic) == "classic",
            "Indica Classic is detected once applied (" + ControlPresets.Selected(classic) + ")");
        for (int context = 0; context < GameMenu.Contexts.Length; context++)
            Need(Same(GameMenu.ReadContextKeys(classic,context),ExpectedKeys(context)),
                "Apply writes the exact Classic map for " + GameMenu.Contexts[context]);
        var baseFoot = GameMenu.ReadContextKeys(classic,0);
        Need(IsPair(Pair(baseFoot,"A"),"Enter","Space") && IsPair(Pair(baseFoot,"B"),"Backspace","LCtrl") && IsPair(Pair(baseFoot,"X"),"R")
            && IsPair(Pair(baseFoot,"Y"),"F") && IsPair(Pair(baseFoot,"DpadDown"),"Down","Z") && IsPair(Pair(baseFoot,"LS"),"LShift","CapsLock")
            && IsPair(Pair(baseFoot,"RS"),"C","CapsLock") && IsPair(Pair(baseFoot,"DpadUp"),"Up") && IsPair(Pair(baseFoot,"DpadRight"),"Right","WheelDown"),
            "on-foot Classic: A Enter/Space, B Backspace/LCtrl, X R, Y F, DpadDown Down/Z, LS LShift/CapsLock, RS C/CapsLock, Down/Right stock remain");
        foreach (int context in new[]{1,2}) {
            var map = GameMenu.ReadContextKeys(classic,context);
            Need(IsPair(Pair(map,"RB"),"Mouse1","Q"),GameMenu.Contexts[context] + ": RB = Mouse1, Q");
            Need(Enumerable.Range(0,GameMenu.Actions.Length).Where(a => a != ActionIndex("RB")).All(a => map[a].SequenceEqual(GameMenu.ContextDefaults(context)[a])),
                GameMenu.Contexts[context] + ": all other keys stay stock context defaults");
        }
        Need(GameMenu.SectionField(classic,"keys.vehicle","RB") == "Mouse1, Q" && GameMenu.SectionField(classic,"keys.boat","RB") == "Mouse1, Q",
            "Apply writes [keys.vehicle] RB = Mouse1, Q and [keys.boat] RB = Mouse1, Q");
        Need(GameMenu.SectionField(classic,"keys","DpadDown") == "Down, Z" && GameMenu.SectionField(classic,"keys","LS") == "LShift, CapsLock"
            && GameMenu.SectionField(classic,"keys","RS") == "C, CapsLock",
            "Apply writes [keys] DpadDown Down/Z, LS LShift/CapsLock, RS C/CapsLock");
        Need(GameMenu.SectionField(classic,"keys","A") == null && GameMenu.SectionField(classic,"keys","X") == null
            && GameMenu.SectionField(classic,"keys","B") == null && GameMenu.SectionField(classic,"keys.vehicle","A") == null
            && GameMenu.SectionField(classic,"keys.boat","X") == null,
            "Apply writes no A, X or B overrides");
        Need(GameMenu.SectionField(classic,"keys","Walk") == "LAlt" && IsPair(GameMenu.ReadExtraKeys(classic,0,"Walk"),"LAlt"),
            "Apply writes only the approved Walk = LAlt extra in [keys]");
        Need(GameMenu.SectionField(classic,"on_foot","walk_scale") == "0.4","Apply writes on_foot.walk_scale = 0.4");
        Need(GameMenu.SectionField(classic,"mouse","enabled") == "true" && GameMenu.SectionField(classic,"mouse","sensitivity") == null
            && GameMenu.SectionField(classic,"mouse","vehicle_camera") == null && GameMenu.SectionField(classic,"mouse","invert_y") == null
            && !classic.Contains("[prompts]"),
            "Apply writes only [mouse] enabled = true and no other mouse or prompts fields");
        Need(GameMenu.SectionField(classic,"keys","Sprint") == null && IsPair(GameMenu.ReadExtraKeys(classic,0,"Sprint"),null) && !classic.Contains("Sprint ="),
            "Apply writes no [keys] Sprint extra");
        Need(GameMenu.SectionField(classic,"on_foot","sprint_mode") == null && !classic.Contains("sprint_mode"),
            "Apply does not write on_foot.sprint_mode");
        Need(GameMenu.SectionField(classic,"keys","Dive") == null && !classic.Contains("Dive =") && !classic.Contains("RightStickMouse"),
            "Indica-only Dive stays reference metadata, not a shared row");
        Need(!classic.Contains("[keys.aircraft]") && !classic.Contains("[keys.passenger]") && !classic.Contains("[keys.menu]"),
            "Apply writes no aircraft, passenger or menu overrides");
        foreach (string extra in LegacyAircraftExtras)
            Need(GameMenu.SectionField(classic,"keys.aircraft",extra) == null && !classic.Contains(extra + " ="),"Apply writes no legacy aircraft extra " + extra);
        var footConflicts = KeybindEditor.KeyboardConflicts(classic,0);
        Need(footConflicts.Count == 1 && footConflicts[0].Vk == caps && footConflicts[0].Names.Count == 2
            && footConflicts[0].Names.Contains("LS") && footConflicts[0].Names.Contains("RS"),
            "on-foot Classic has only the intentional LS/RS CapsLock chord conflict (" + footConflicts.Count + ")");
        foreach (int context in new[]{1,2}) {
            var vc = KeybindEditor.KeyboardConflicts(classic,context);
            Need(vc.Count == 1 && vc[0].Vk == Vk("LShift") && vc[0].Names.Contains("LS") && vc[0].Names.Contains("MoveUp") && vc[0].Names.Count == 2,
                GameMenu.Contexts[context] + ": only the stock Driving LShift LS/MoveUp overlap; RB Mouse1/Q adds no conflict");
        }
        foreach (int context in new[]{3,4,5})
            Need(KeybindEditor.KeyboardConflicts(classic,context).Count == 0,"no conflicts in " + GameMenu.Contexts[context]);
        Need(ControlPresets.Apply(classic,0) == classic,"applying Indica Classic again changes nothing");
        Need(ControlPresets.Apply("",0) == classic,"empty overlay gets the exact fresh Classic preset");

        // Clean Classic matches; missing walk_scale uses the engine default; unrelated fields/extra user binds are ignored.
        string clean = classic;
        Need(ControlPresets.Matches(clean,ControlPresets.Classic) && ControlPresets.Selected(clean) == 0,
            "Classic map + Walk LAlt + walk_scale 0.4 + mouse.enabled true matches Indica Classic");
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
        string unrelated = GameMenu.WithSectionField(clean,"mouse","sensitivity","2.5");
        unrelated = GameMenu.WithSectionField(unrelated,"mouse","vehicle_camera","\"free\"");
        unrelated = GameMenu.WithSectionField(unrelated,"mouse","invert_y","true");
        unrelated = GameMenu.WithSectionField(unrelated,"prompts","style","\"console\"");
        unrelated = GameMenu.WithSectionField(unrelated,"steering","gas_ramp","700");
        unrelated = GameMenu.WithSectionField(unrelated,"on_foot","sprint_mode","\"holda\"");
        unrelated = GameMenu.WithSectionField(unrelated,"keys","SteadyAim","\"O\"");
        unrelated = GameMenu.WithSectionField(unrelated,"keys","Dive","\"G\"");
        Need(ControlPresets.Matches(unrelated,ControlPresets.Classic) && ControlPresets.Selected(unrelated) == 0,
            "unrelated mouse/prompts/steering/sprint_mode fields and extra user keys are ignored by Matches");

        // Anything else shows Custom and never matches.
        var customCases = new List<string>{
            GameMenu.WithoutFields(clean,k => k == "keys.walk"),
            clean.Replace("Walk = \"LAlt\"","Walk = \"RAlt\""),
            clean.Replace("Walk = \"LAlt\"","Walk = \"LAlt, RAlt\""),
            clean.Replace("Walk = \"LAlt\"","Walk = \"\""),
            clean.Replace("Walk = \"LAlt\"","Walk = \"LAlt\"\nSprint = \"LShift\""),
            clean.Replace("Walk = \"LAlt\"","Walk = \"LAlt\"\nSprint = \"RShift\""),
            clean.Replace("Walk = \"LAlt\"","Walk = \"LAlt\"\nSprint = \"\""),
            GameMenu.WithSectionField(clean,"keys","A","\"Enter\""),
            GameMenu.WithSectionField(clean,"keys","X","\"X\""),
            GameMenu.WithSectionField(clean,"keys","B","\"R, Backspace\""),
            clean.Replace("DpadDown = \"Down, Z\"","DpadDown = \"Down\""),
            clean.Replace("DpadDown = \"Down, Z\"","DpadDown = \"Z\""),
            clean.Replace("DpadDown = \"Down, Z\"","DpadDown = \"Down, X\""),
            clean.Replace("DpadDown = \"Down, Z\"","DpadDown = \"Z, Down\""),
            clean.Replace("LS = \"LShift, CapsLock\"","LS = \"LShift\""),
            clean.Replace("LS = \"LShift, CapsLock\"","LS = \"LShift, RShift\""),
            clean.Replace("LS = \"LShift, CapsLock\"","LS = \"CapsLock, LShift\""),
            clean.Replace("RS = \"C, CapsLock\"","RS = \"C\""),
            clean.Replace("RS = \"C, CapsLock\"","RS = \"C, Mouse3\""),
            clean.Replace("RS = \"C, CapsLock\"","RS = \"C, LShift\""),
            clean.Replace("RS = \"C, CapsLock\"","RS = \"CapsLock\""),
            GameMenu.WithSectionField(clean,"keys.vehicle","RB","\"Q, Mouse5\""),
            GameMenu.WithSectionField(clean,"keys.vehicle","RB","\"Mouse1, Mouse5\""),
            GameMenu.WithSectionField(clean,"keys.vehicle","RB","\"Mouse1\""),
            GameMenu.WithSectionField(clean,"keys.vehicle","RB","\"Q\""),
            GameMenu.WithSectionField(clean,"keys.boat","RB","\"Mouse1, Mouse5\""),
            GameMenu.WithSectionField(clean,"keys.vehicle","A","\"F\""),
            GameMenu.WithSectionField(clean,"keys.vehicle","DpadDown","\"Down, Z\""),
            GameMenu.WithSectionField(clean,"keys.aircraft","X","\"F\""),
            GameMenu.WithSectionField(clean,"keys.passenger","A","\"F\""),
            GameMenu.WithSectionField(clean,"keys.menu","A","\"F\""),
            clean.Replace("walk_scale = 0.4","walk_scale = 0.5"),
            clean.Replace("walk_scale = 0.4","walk_scale = 40"),
            clean.Replace("walk_scale = 0.4","walk_scale = fast"),
            clean.Replace("walk_scale = 0.4","walk_scale = \"\""),
            GameMenu.WithoutFields(clean,k => k == "mouse.enabled"),
            clean.Replace("enabled = true","enabled = false"),
            clean.Replace("enabled = true","enabled = off"),
            clean.Replace("enabled = true","enabled = \"\""),
            clean + "\n[keys.aircraft]\nRollLeft = \"Numpad4\"\n",
            clean + "\n[keys.aircraft]\nYawLeft = \"A\"\n"};
        foreach (string changed in customCases)
            Need(ControlPresets.Selected(changed) == -1 && !ControlPresets.Matches(changed,ControlPresets.Classic),
                "a custom layout shows Custom (" + changed.Split('\n').FirstOrDefault(l => l.Length > 0) + ")");
        Need(ControlPresets.SelectedId(clean.Replace("Walk = \"LAlt\"","Walk = \"RAlt\"")) == "" && !ControlPresets.Matches(clean, null),
            "custom selection has no preset id and a null preset never matches");

        // Old 0.3.1/0.3.2-bad overlays become the exact new Classic preset while unrelated settings/extras stay.
        foreach (string mode in new[]{"holda","tap","hold","click",null}) {
            string old = OldBadOverlay(mode);
            Need(ControlPresets.Selected(old) == -1 && !ControlPresets.Matches(old,ControlPresets.Classic),"old overlay is Custom before applying (" + (mode ?? "none") + ")");
            string fixedText = ControlPresets.Apply(old,0);
            Need(ControlPresets.Matches(fixedText,ControlPresets.Classic) && ControlPresets.Selected(fixedText) == 0,"old overlay matches Indica Classic after applying (" + (mode ?? "none") + ")");
            for (int context = 0; context < GameMenu.Contexts.Length; context++)
                Need(Same(GameMenu.ReadContextKeys(fixedText,context),ExpectedKeys(context)),"old overlay becomes exact Classic in " + GameMenu.Contexts[context]);
            var oldFoot = GameMenu.ReadContextKeys(fixedText,0);
            Need(IsPair(Pair(oldFoot,"DpadDown"),"Down","Z") && IsPair(Pair(oldFoot,"LS"),"LShift","CapsLock") && IsPair(Pair(oldFoot,"RS"),"C","CapsLock")
                && IsPair(Pair(GameMenu.ReadContextKeys(fixedText,1),"RB"),"Mouse1","Q") && IsPair(Pair(GameMenu.ReadContextKeys(fixedText,2),"RB"),"Mouse1","Q"),
                "old overlay gets DpadDown/LS/RS CapsLock and vehicle/boat RB Mouse1, Q");
            var fixedConflicts = KeybindEditor.KeyboardConflicts(fixedText,0);
            Need(fixedConflicts.Count == 1 && fixedConflicts[0].Vk == caps && fixedConflicts[0].Names.Contains("LS") && fixedConflicts[0].Names.Contains("RS"),
                "old overlay keeps only the intentional LS/RS CapsLock chord conflict on foot");
            foreach (int context in new[]{1,2}) {
                var vc = KeybindEditor.KeyboardConflicts(fixedText,context);
                Need(vc.Count == 1 && vc[0].Vk == Vk("LShift") && vc[0].Names.Contains("LS") && vc[0].Names.Contains("MoveUp") && vc[0].Names.Count == 2,
                    "old overlay " + GameMenu.Contexts[context] + ": only the stock Driving LShift LS/MoveUp overlap");
            }
            foreach (int context in new[]{3,4,5})
                Need(KeybindEditor.KeyboardConflicts(fixedText,context).Count == 0,"old overlay has no conflicts in " + GameMenu.Contexts[context]);
            Need(GameMenu.SectionField(fixedText,"keys","Sprint") == null && !fixedText.Contains("Sprint =") && IsPair(GameMenu.ReadExtraKeys(fixedText,0,"Sprint"),null),
                "old Sprint extra is removed so Shift can never trigger A via Sprint");
            foreach (string extra in LegacyAircraftExtras)
                Need(GameMenu.SectionField(fixedText,"keys.aircraft",extra) == null && !fixedText.Contains(extra + " ="),"old legacy aircraft extra " + extra + " is removed");
            Need(!fixedText.Contains("# Extra flight keys") && !fixedText.Contains("YawLeft and YawRight") && !fixedText.Contains("[keys.aircraft]"),
                "old aircraft section and extra comments are removed");
            Need(GameMenu.SectionField(fixedText,"keys","Walk") == "LAlt" && GameMenu.SectionField(fixedText,"on_foot","walk_scale") == "0.4"
                && GameMenu.SectionField(fixedText,"mouse","enabled") == "true",
                "old overlay gets Walk LAlt, walk_scale 0.4 and mouse enabled true");
            Need(GameMenu.SectionField(fixedText,"on_foot","sprint_mode") == mode,
                "on_foot.sprint_mode is left untouched (" + (mode ?? "absent") + ")");
            Need(IsPair(GameMenu.ReadExtraKeys(fixedText,0,"SteadyAim"),"O") && IsPair(GameMenu.ReadExtraKeys(fixedText,0,"Dive"),"G"),
                "extra user keys SteadyAim and Dive are preserved");
            Need(GameMenu.SectionField(fixedText,"mouse","sensitivity") == "1.5" && GameMenu.SectionField(fixedText,"mouse","vehicle_camera") == "free"
                && GameMenu.SectionField(fixedText,"mouse","invert_y") == "true" && GameMenu.SectionField(fixedText,"prompts","style") == "console"
                && GameMenu.SectionField(fixedText,"steering","gas_ramp") == "700" && GameMenu.SectionField(fixedText,"steering","key_ramp") == "0",
                "other mouse, prompts and steering settings are preserved untouched");
            Need(GameMenu.ReadPad(fixedText,0)[0] == GameMenu.PadIndex("B") && GameMenu.ReadPad(fixedText,1)[2] == GameMenu.PadIndex("Y"),
                "controller bindings are preserved untouched");
            Need(ControlPresets.Apply(fixedText,0) == fixedText,"applying Indica Classic to the fixed overlay again changes nothing");
        }
        string oldNoMode = ControlPresets.Apply(OldBadOverlay(null),0);
        Need(GameMenu.SectionField(oldNoMode,"on_foot","sprint_mode") == null && !oldNoMode.Contains("sprint_mode"),
            "Apply never adds on_foot.sprint_mode when the overlay had none");

        // Merge with unrelated sections, extras and custom gas_ramp/pad/mouse settings.
        string sample = "[keys]\nSprint = \"Z\"\nSteadyAim = \"Mouse4\"\nWalk = \"RAlt\"\n\n[overlay]\nopacity = 20\n\n[steering]\nkey_ramp = 0\ngas_ramp = 700\n\n[pad]\nA = \"B\"\nignore_kbm = true\nbumper_yaw = true\n\n[pad.vehicle]\nX = \"Y\"\n\n[pad.boat]\nRT = \"A\"\n\n[pad.aircraft]\nA = \"X\"\n\n[mouse]\nsensitivity = 1.5\nenabled = false\n\n[prompts]\nstyle = \"console\"\n\n[on_foot]\nsprint_mode = \"click\"\nwalk_scale = 0.5\n";
        string merged = ControlPresets.Apply(sample,0);
        Need(merged.Contains("opacity = 20") && merged.Contains("[pad]") && merged.Contains("A = \"B\"") && GameMenu.SectionField(merged,"mouse","sensitivity") == "1.5",
            "other settings and sections are kept");
        Need(GameMenu.SectionField(merged,"steering","gas_ramp") == "700" && GameMenu.SectionField(merged,"steering","key_ramp") == "0",
            "Accelerate key gas_ramp and Steering keys key_ramp are kept as they were");
        Need(GameMenu.ReadPad(merged,0)[0] == GameMenu.PadIndex("B") && GameMenu.ReadPad(merged,0)[1] == 1 && GameMenu.ReadBumperYaw(merged)
            && GameMenu.ReadPad(merged,1)[2] == GameMenu.PadIndex("Y") && GameMenu.ReadPad(merged,2)[7] == 0 && GameMenu.ReadPad(merged,3)[0] == 2,
            "on-foot and per-context controller sections are kept");
        Need(GameMenu.SectionField(merged,"mouse","enabled") == "true" && GameMenu.SectionField(merged,"prompts","style") == "console"
            && GameMenu.SectionField(merged,"on_foot","sprint_mode") == "click" && IsPair(GameMenu.ReadExtraKeys(merged,0,"SteadyAim"),"Mouse4"),
            "mouse enabled is set true while other mouse/prompts fields, sprint_mode and extra binds are kept");
        Need(ControlPresets.Matches(merged,ControlPresets.Classic) && ControlPresets.Selected(merged) == 0,
            "Indica Classic is selected even with custom gas_ramp, pad and unrelated settings");
        for (int context = 0; context < GameMenu.Contexts.Length; context++)
            Need(Same(GameMenu.ReadContextKeys(merged,context),ExpectedKeys(context)),"merged Classic maps exact in " + GameMenu.Contexts[context]);
        Need(GameMenu.SectionField(merged,"keys","Sprint") == null && GameMenu.SectionField(merged,"keys","Walk") == "LAlt"
            && GameMenu.SectionField(merged,"on_foot","walk_scale") == "0.4" && GameMenu.SectionField(merged,"mouse","enabled") == "true",
            "Walk LAlt, 40% walk speed and mouse enabled applied while Sprint is removed");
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
        Console.WriteLine("controlPresets: Indica Classic is the only preset and default selection (stock Action game bindings with DpadDown Down/Z, LS LShift/CapsLock, RS C/CapsLock, Walk Left Alt, 40% walk speed, stock context defaults with vehicle/boat RB Mouse1/Q, mouse enabled true, no Sprint extra or sprint_mode write, legacy extras removed, custom keys/Walk/Dpad/LS/RS/RB/walk speed/Sprint/mouse enabled show Custom, unrelated settings kept, labels in " + Locale.Codes.Length + " languages)");
    }
}
}
