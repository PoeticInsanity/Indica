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
    static bool Same(int[][] a,int[][] b) { return KeyContextChecks.Same(a,b); }
    static readonly string[] LegacyAircraftExtras = {"YawLeft","YawRight","RollLeft","RollRight","AircraftFire"};
    const string HelpEn = "Indica (default): stock Action layout plus Walk on Left Alt at 40% speed, CapsLock on LS/RS, Z on D-pad Down, Mouse1 + Q on RB in vehicles and boats, and mouse on. Modern: unmodified stock Action game defaults. Choosing one applies it at once; anything else shows Custom.";

    static int[][] IndicaKeys() { return GameMenu.IndicaKeys(); }
    static int[][] ExpectedKeys(int context,bool modern) {
        return modern ? GameMenu.ContextDefaults(context) : GameMenu.IndicaContext(context);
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
        // --- API and order ---
        Need(ControlPresets.Default != null && ControlPresets.Default == ControlPresets.Indica && ControlPresets.Default.Id == ControlPresets.IndicaId && ControlPresets.Indica.IsDefault,
            "Indica is the default selection for new installs");
        Need(ControlPresets.IndicaId == "indica" && ControlPresets.ModernId == "modern" && !ControlPresets.Modern.IsDefault && ControlPresets.Modern.Id == "modern",
            "preset ids and default flag");
        Need(ControlPresets.All.Length == 2 && ControlPresets.All[0] == ControlPresets.Indica && ControlPresets.All[1] == ControlPresets.Modern
            && ControlPresets.Find(0) == ControlPresets.Indica && ControlPresets.Find(1) == ControlPresets.Modern && ControlPresets.Find(-1) == null && ControlPresets.Find(2) == null,
            "two presets in order Indica (0, default), Modern (1)");
        foreach (int bad in new[]{-1,2,99}) {
            bool rejected = false;
            try { ControlPresets.Apply("",bad); } catch (ArgumentOutOfRangeException) { rejected = true; }
            Need(rejected,"preset index " + bad + " is rejected");
        }
        Need(ControlPresets.WalkOf(ControlPresets.Indica) == ControlPresets.WalkKey && ControlPresets.WalkKey == "LAlt"
            && ControlPresets.WalkOf(ControlPresets.Modern) == "" && ControlPresets.WalkScaleOf(ControlPresets.Indica) == ControlPresets.WalkScale
            && ControlPresets.WalkScaleOf(ControlPresets.Modern) == ControlPresets.WalkScale && ControlPresets.WalkScale == "0.4"
            && ControlPresets.DpadDownKey == "Z" && ControlPresets.CapsLockKey == "CapsLock",
            "preset constants: Walk LAlt / cleared for Modern, DpadDown Z, CapsLock, walk_scale 0.4");

        // --- locale labels and help (these JSON keys are required) ---
        foreach (string code in Locale.Codes) {
            Need(GameMenu.Text(code,"menu.keys.layout.classic") == "Indica",code + ": menu.keys.layout.classic is literal Indica");
            string modernLabel = GameMenu.Text(code,"menu.keys.layout.action");
            Need(!String.IsNullOrWhiteSpace(modernLabel) && !modernLabel.ToLowerInvariant().Contains("coroq"),code + ": localized Modern label");
            string customLabel = GameMenu.Text(code,"menu.keys.layout.custom");
            Need(!String.IsNullOrWhiteSpace(customLabel) && !customLabel.ToLowerInvariant().Contains("coroq"),code + ": localized Custom label");
            string title = GameMenu.Text(code,"menu.keys.layout");
            Need(!String.IsNullOrWhiteSpace(title) && !title.ToLowerInvariant().Contains("coroq"),code + ": Key layout label");
            string help = GameMenu.Text(code,"menu.keys.layout.help");
            Need(!String.IsNullOrWhiteSpace(help) && !help.ToLowerInvariant().Contains("coroq") && help.Contains("Indica") && help.Contains("40")
                && !help.ToLowerInvariant().Contains("sprint_mode") && !help.ToLowerInvariant().Contains("classic"),
                code + ": help documents Indica (default) and Modern without Coroq/old labels");
            if (code == "en") Need(modernLabel == "Modern" && help == HelpEn,"en: final Modern label and canonical help copy");
        }
        foreach (string code in Locale.Codes)
            foreach (string key in new[]{"bind.Walk","bind.Walk.help","menu.walk_speed","menu.walk_speed.help"})
                Need(!String.IsNullOrWhiteSpace(GameMenu.Text(code,key)),code + ": " + key);

        // --- stock Action keys vs Indica defaults ---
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
            "RightStickMouse is absent from the 1.5.1 controls schema");

        int[][] gameStock = GameMenu.DefaultKeys();
        Need(IsPair(Pair(gameStock,"A"),"Enter","Space") && IsPair(Pair(gameStock,"B"),"Backspace","LCtrl") && IsPair(Pair(gameStock,"X"),"R")
            && IsPair(Pair(gameStock,"Y"),"F") && IsPair(Pair(gameStock,"LB"),"Tab","Mouse4") && IsPair(Pair(gameStock,"RB"),"Q","Mouse5")
            && IsPair(Pair(gameStock,"LT"),"Mouse2") && IsPair(Pair(gameStock,"RT"),"Mouse1") && IsPair(Pair(gameStock,"LS"),"LShift")
            && IsPair(Pair(gameStock,"RS"),"C","Mouse3") && IsPair(Pair(gameStock,"View"),"V") && IsPair(Pair(gameStock,"Menu"),"Esc","P")
            && IsPair(Pair(gameStock,"DpadUp"),"Up") && IsPair(Pair(gameStock,"DpadDown"),"Down") && IsPair(Pair(gameStock,"DpadLeft"),"Left","WheelUp")
            && IsPair(Pair(gameStock,"DpadRight"),"Right","WheelDown") && IsPair(Pair(gameStock,"MoveUp"),"W") && IsPair(Pair(gameStock,"MoveDown"),"S")
            && IsPair(Pair(gameStock,"MoveLeft"),"A") && IsPair(Pair(gameStock,"MoveRight"),"D") && IsPair(Pair(gameStock,"LookUp"),"I")
            && IsPair(Pair(gameStock,"LookDown"),"K") && IsPair(Pair(gameStock,"LookLeft"),"J") && IsPair(Pair(gameStock,"LookRight"),"L"),
            "GameMenu.DefaultKeys is the unmodified stock Coroq 1.5.1 Action game list");
        int[][] baseKeys = IndicaKeys();
        Need(IsPair(Pair(baseKeys,"DpadDown"),"Down","Z") && IsPair(Pair(baseKeys,"LS"),"LShift","CapsLock") && IsPair(Pair(baseKeys,"RS"),"C","CapsLock"),
            "Indica on foot adds only DpadDown Down,Z; LS LShift,CapsLock; RS C,CapsLock");
        Need(IsPair(Pair(baseKeys,"A"),"Enter","Space") && IsPair(Pair(baseKeys,"B"),"Backspace","LCtrl") && IsPair(Pair(baseKeys,"X"),"R")
            && IsPair(Pair(baseKeys,"Y"),"F") && IsPair(Pair(baseKeys,"RB"),"Q","Mouse5") && IsPair(Pair(baseKeys,"RT"),"Mouse1"),
            "Indica keeps stock A/B/X/Y/RB/RT with no A/X/B overrides (R stays X)");
        int[] changedActions = { ActionIndex("DpadDown"), ActionIndex("LS"), ActionIndex("RS") };
        Need(Enumerable.Range(0,GameMenu.Actions.Length).Where(a => !changedActions.Contains(a)).All(a => baseKeys[a].SequenceEqual(gameStock[a])),
            "all other Indica on-foot Action keys are verbatim");
        foreach (int context in new[]{1,2}) {
            int[][] want = ExpectedKeys(context,false), stock = ExpectedKeys(context,true);
            Need(IsPair(Pair(want,"RB"),"Mouse1","Q") && IsPair(Pair(stock,"RB"),"Mouse1","Mouse5")
                && Enumerable.Range(0,GameMenu.Actions.Length).Where(a => a != ActionIndex("RB")).All(a => want[a].SequenceEqual(stock[a])),
                GameMenu.Contexts[context] + ": stock context defaults with only RB = Mouse1, Q (stock Modern RB = Mouse1, Mouse5)");
            Need(Same(GameMenu.IndicaContext(context),want) && Same(GameMenu.ContextDefaults(context),stock),
                GameMenu.Contexts[context] + ": IndicaContext is Indica and ContextDefaults is stock");
        }
        foreach (int context in new[]{3,4,5})
            Need(Same(GameMenu.IndicaContext(context),GameMenu.ContextDefaults(context)),GameMenu.Contexts[context] + ": stock context defaults for both presets");
        Need(Same(GameMenu.IndicaContext(0),baseKeys) && Same(GameMenu.ContextDefaults(0),gameStock),"on foot: IndicaContext Indica, ContextDefaults stock");

        // --- compatibility baseline: absent/empty => Indica; legacy sparse => stock; explicit Indica => Indica ---
        Need(GameMenu.IsEmptyOverlay(null) && GameMenu.IsEmptyOverlay("") && GameMenu.IsEmptyOverlay("  \n\t") && GameMenu.IsEmptyOverlay("[keys]\n# comment\n")
            && GameMenu.IndicaBaseline(null) && GameMenu.IndicaBaseline("") && GameMenu.IndicaBaseline("  \n\t") && GameMenu.IndicaBaseline("[keys]\n# comment\n"),
            "absent, empty, whitespace and comment/section-only overlays are fresh Indica baseline");
        Need(Same(GameMenu.ReadKeys(null),baseKeys) && Same(GameMenu.ReadKeys(""),baseKeys) && Same(GameMenu.ReadContextKeys(null,1),ExpectedKeys(1,false))
            && IsPair(GameMenu.ReadExtraKeys(null,0,"Walk"),"LAlt") && IsPair(GameMenu.ReadExtraKeys("",0,"Walk"),"LAlt"),
            "fresh/absent reads Indica defaults including Walk LAlt and vehicle RB Mouse1/Q");
        string legacySparse = "[keys]\nX = \"X\"\n\n[mouse]\nsensitivity = 2\n";
        Need(!GameMenu.IndicaBaseline(legacySparse) && GameMenu.HasAssignment(legacySparse) && !GameMenu.EstablishesIndica(legacySparse)
            && !GameMenu.HasPresetKeyFields(legacySparse),
            "a non-empty legacy sparse overlay is not Indica baseline and has no explicit preset key fields");
        var legacyFoot = GameMenu.ReadKeys(legacySparse);
        Need(IsPair(Pair(legacyFoot,"X"),"X") && IsPair(Pair(legacyFoot,"DpadDown"),"Down") && IsPair(Pair(legacyFoot,"LS"),"LShift")
            && IsPair(Pair(legacyFoot,"RS"),"C","Mouse3") && IsPair(GameMenu.ReadExtraKeys(legacySparse,0,"Walk"),null)
            && Same(GameMenu.ReadContextKeys(legacySparse,1),GameMenu.ContextDefaults(1)) && Same(GameMenu.ReadContextKeys(legacySparse,2),GameMenu.ContextDefaults(2)),
            "legacy sparse effective map = stock Action baseline + explicit overrides (no Indica LS/RS/DpadDown/Walk/vehicle RB defaults)");
        Need(ControlPresets.Selected(legacySparse) == -1 && !ControlPresets.Matches(legacySparse,ControlPresets.Indica) && !ControlPresets.Matches(legacySparse,ControlPresets.Modern),
            "legacy sparse custom overlay is Custom and matches neither preset");
        string legacyUnrelated = "[mouse]\nsensitivity = 2\n";
        Need(!GameMenu.IndicaBaseline(legacyUnrelated) && ControlPresets.Selected(legacyUnrelated) == -1,
            "legacy sparse overlay with only an unrelated setting is Custom without explicit preset key fields");
        Need(Same(GameMenu.ReadKeys(legacyUnrelated),gameStock),"legacy unrelated overlay keeps the stock Action key map");
        string staleSection = "[keys]\nX = \"X\"\n\n[keys.aircraft]\nYawLeft = \"Q\"\n";
        Need(Same(GameMenu.ReadContextKeys(staleSection,0),GameMenu.ReadKeysFrom(staleSection,false)) && GameMenu.ReadExtraKeys(staleSection,GameMenu.Aircraft,"YawLeft")[0] == Vk("Q"),
            "legacy aircraft yaw values read over the stock baseline");
        string legacyIndica = "# Indica Classic overlay written by 0.3.3\n[keys]\nDpadDown = \"Down, Z\"\nLS = \"LShift, CapsLock\"\nRS = \"C, CapsLock\"\nWalk = \"LAlt\"\n\n"
            + "[keys.vehicle]\nRB = \"Mouse1, Q\"\n\n[keys.boat]\nRB = \"Mouse1, Q\"\n\n[on_foot]\nwalk_scale = 0.4\n\n[mouse]\nenabled = true\n";
        Need(ControlPresets.Matches(legacyIndica,ControlPresets.Indica) && ControlPresets.Selected(legacyIndica) == 0
            && ControlPresets.SelectedId(legacyIndica) == "indica" && !ControlPresets.Matches(legacyIndica,ControlPresets.Modern)
            && GameMenu.IndicaBaseline(legacyIndica) && GameMenu.HasPresetKeyFields(legacyIndica)
            && Same(GameMenu.ReadKeys(legacyIndica),baseKeys) && IsPair(GameMenu.ReadExtraKeys(legacyIndica,0,"Walk"),"LAlt")
            && Enumerable.Range(0,GameMenu.Contexts.Length).All(c => Same(GameMenu.ReadContextKeys(legacyIndica,c),ExpectedKeys(c,false))),
            "an existing 0.3.3 Indica Classic overlay stays Indica with its effective maps and Walk Left Alt");

        // --- fresh Indica Apply: explicit fields enough to stay Indica under the legacy baseline ---
        string indicaText = ControlPresets.Apply(null,0);
        Need(ControlPresets.Matches(indicaText,ControlPresets.Indica) && ControlPresets.Selected(indicaText) == 0 && ControlPresets.SelectedId(indicaText) == "indica"
            && !ControlPresets.Matches(indicaText,ControlPresets.Modern),
            "Indica is detected once applied (" + ControlPresets.Selected(indicaText) + ")");
        Need(ControlPresets.Apply("",0) == indicaText && ControlPresets.Apply(null,0) == indicaText,"empty and missing overlays get the exact fresh Indica preset");
        Need(GameMenu.EstablishesIndica(indicaText) && GameMenu.HasPresetKeyFields(indicaText),"Indica Apply writes the full explicit preset signature");
        for (int context = 0; context < GameMenu.Contexts.Length; context++)
            Need(Same(GameMenu.ReadContextKeys(indicaText,context),ExpectedKeys(context,false)),
                "Apply writes the exact Indica map for " + GameMenu.Contexts[context]);
        Need(Same(GameMenu.RawContextKeys(indicaText,0,false),baseKeys) && Same(GameMenu.RawContextKeys(indicaText,1,false),ExpectedKeys(1,false))
            && Same(GameMenu.RawContextKeys(indicaText,2,false),ExpectedKeys(2,false)) && GameMenu.RawExtraKeys(indicaText,0,"Walk",false)[0] == lalt,
            "explicit Indica fields make the effective map Indica even under the stock Action baseline");
        var baseFoot = GameMenu.ReadContextKeys(indicaText,0);
        Need(IsPair(Pair(baseFoot,"A"),"Enter","Space") && IsPair(Pair(baseFoot,"B"),"Backspace","LCtrl") && IsPair(Pair(baseFoot,"X"),"R")
            && IsPair(Pair(baseFoot,"Y"),"F") && IsPair(Pair(baseFoot,"DpadDown"),"Down","Z") && IsPair(Pair(baseFoot,"LS"),"LShift","CapsLock")
            && IsPair(Pair(baseFoot,"RS"),"C","CapsLock") && IsPair(Pair(baseFoot,"DpadUp"),"Up") && IsPair(Pair(baseFoot,"DpadRight"),"Right","WheelDown"),
            "on-foot Indica: A Enter/Space, B Backspace/LCtrl, X R, Y F, DpadDown Down/Z, LS LShift/CapsLock, RS C/CapsLock, stock keys elsewhere");
        foreach (int context in new[]{1,2}) {
            var map = GameMenu.ReadContextKeys(indicaText,context);
            Need(IsPair(Pair(map,"RB"),"Mouse1","Q"),GameMenu.Contexts[context] + ": RB = Mouse1, Q");
            Need(Enumerable.Range(0,GameMenu.Actions.Length).Where(a => a != ActionIndex("RB")).All(a => map[a].SequenceEqual(GameMenu.ContextDefaults(context)[a])),
                GameMenu.Contexts[context] + ": all other keys stay stock context defaults");
        }
        Need(GameMenu.SectionField(indicaText,"keys","DpadDown") == "Down, Z" && GameMenu.SectionField(indicaText,"keys","LS") == "LShift, CapsLock"
            && GameMenu.SectionField(indicaText,"keys","RS") == "C, CapsLock" && GameMenu.SectionField(indicaText,"keys","Walk") == "LAlt"
            && GameMenu.SectionField(indicaText,"keys.vehicle","RB") == "Mouse1, Q" && GameMenu.SectionField(indicaText,"keys.boat","RB") == "Mouse1, Q",
            "Apply writes explicit Indica [keys] DpadDown/LS/RS/Walk and vehicle/boat RB");
        Need(GameMenu.SectionField(indicaText,"keys","A") == null && GameMenu.SectionField(indicaText,"keys","X") == null
            && GameMenu.SectionField(indicaText,"keys","B") == null && GameMenu.SectionField(indicaText,"keys.vehicle","A") == null
            && GameMenu.SectionField(indicaText,"keys.boat","X") == null,
            "Apply writes no A, X or B overrides");
        Need(GameMenu.SectionField(indicaText,"on_foot","walk_scale") == "0.4" && GameMenu.SectionField(indicaText,"mouse","enabled") == "true"
            && GameMenu.SectionField(indicaText,"mouse","sensitivity") == null && GameMenu.SectionField(indicaText,"mouse","vehicle_camera") == null
            && GameMenu.SectionField(indicaText,"mouse","invert_y") == null && !indicaText.Contains("[prompts]"),
            "Apply writes on_foot.walk_scale 0.4 and only [mouse] enabled = true");
        Need(GameMenu.SectionField(indicaText,"keys","Sprint") == null && !indicaText.Contains("Sprint =") && !indicaText.Contains("sprint_mode")
            && GameMenu.SectionField(indicaText,"on_foot","sprint_mode") == null,
            "Apply writes no [keys] Sprint extra and never writes on_foot.sprint_mode");
        Need(GameMenu.SectionField(indicaText,"keys","Dive") == null && !indicaText.Contains("Dive =") && !indicaText.Contains("RightStickMouse"),
            "Indica-only Dive stays reference metadata, not a shared row");
        Need(!indicaText.Contains("[keys.aircraft]") && !indicaText.Contains("[keys.passenger]") && !indicaText.Contains("[keys.menu]"),
            "Apply writes no aircraft, passenger or menu overrides");
        foreach (string extra in LegacyAircraftExtras)
            Need(GameMenu.SectionField(indicaText,"keys.aircraft",extra) == null && !indicaText.Contains(extra + " ="),"Apply writes no legacy aircraft extra " + extra);
        var footConflicts = KeybindEditor.KeyboardConflicts(indicaText,0);
        Need(footConflicts.Count == 1 && footConflicts[0].Vk == caps && footConflicts[0].Names.Count == 3
            && footConflicts[0].Names.Contains("LS") && footConflicts[0].Names.Contains("RS") && footConflicts[0].Names.Contains("Focus"),
            "on-foot Indica has only the intentional LS/RS/Focus CapsLock chord conflict (" + footConflicts.Count + ")");
        foreach (int context in new[]{1,2}) {
            var vc = KeybindEditor.KeyboardConflicts(indicaText,context);
            Need(vc.Count == 1 && vc[0].Vk == Vk("LShift") && vc[0].Names.Contains("LS") && vc[0].Names.Contains("MoveUp") && vc[0].Names.Count == 2,
                GameMenu.Contexts[context] + ": only the stock Driving LShift LS/MoveUp overlap; RB Mouse1/Q adds no conflict");
        }
        foreach (int context in new[]{3,4,5})
            Need(KeybindEditor.KeyboardConflicts(indicaText,context).Count == 0,"no conflicts in " + GameMenu.Contexts[context]);
        Need(ControlPresets.Apply(indicaText,0) == indicaText,"applying Indica again changes nothing");

        // --- fresh Modern Apply: explicit stock overrides incl Walk cleared, no Indica overrides ---
        string modernText = ControlPresets.Apply(null,1);
        Need(ControlPresets.Matches(modernText,ControlPresets.Modern) && ControlPresets.Selected(modernText) == 1 && ControlPresets.SelectedId(modernText) == "modern"
            && !ControlPresets.Matches(modernText,ControlPresets.Indica),
            "Modern is detected once applied (" + ControlPresets.Selected(modernText) + ")");
        Need(ControlPresets.Apply("",1) == modernText && ControlPresets.Apply(null,1) == modernText,"empty and missing overlays get the exact fresh Modern preset");
        Need(modernText != indicaText && GameMenu.HasPresetKeyFields(modernText) && !GameMenu.IndicaBaseline(modernText)
            && !modernText.Contains("LAlt") && !modernText.Contains("walk_scale") && !modernText.Contains("enabled = true"),
            "Modern writes the explicit preset signature with no leftover Indica Walk, walk_scale or mouse.enabled override");
        for (int context = 0; context < GameMenu.Contexts.Length; context++)
            Need(Same(GameMenu.ReadContextKeys(modernText,context),ExpectedKeys(context,true)),
                "Modern writes the exact stock Action map for " + GameMenu.Contexts[context]);
        Need(GameMenu.SectionField(modernText,"keys","DpadDown") == "Down" && GameMenu.SectionField(modernText,"keys","LS") == "LShift"
            && GameMenu.SectionField(modernText,"keys","RS") == "C, Mouse3" && GameMenu.SectionField(modernText,"keys","Walk") == ""
            && IsPair(GameMenu.ReadExtraKeys(modernText,0,"Walk"),null)
            && GameMenu.SectionField(modernText,"keys.vehicle","RB") == "Mouse1, Mouse5" && GameMenu.SectionField(modernText,"keys.boat","RB") == "Mouse1, Mouse5",
            "Modern writes explicit stock DpadDown/LS/RS, Walk cleared, vehicle/boat RB Mouse1, Mouse5");
        var modernFoot = GameMenu.ReadContextKeys(modernText,0);
        Need(IsPair(Pair(modernFoot,"A"),"Enter","Space") && IsPair(Pair(modernFoot,"B"),"Backspace","LCtrl") && IsPair(Pair(modernFoot,"X"),"R")
            && IsPair(Pair(modernFoot,"Y"),"F") && IsPair(Pair(modernFoot,"DpadDown"),"Down") && IsPair(Pair(modernFoot,"LS"),"LShift")
            && IsPair(Pair(modernFoot,"RS"),"C","Mouse3"),
            "Modern on foot is stock Action: no A/X/B changes, DpadDown Down, LS LShift, RS C/Mouse3");
        Need(GameMenu.SectionField(modernText,"keys","A") == null && GameMenu.SectionField(modernText,"keys","X") == null && GameMenu.SectionField(modernText,"keys","B") == null
            && GameMenu.SectionField(modernText,"on_foot","walk_scale") == null && GameMenu.SectionField(modernText,"mouse","enabled") == null
            && GameMenu.SectionField(modernText,"keys","Sprint") == null && !modernText.Contains("Sprint =") && !modernText.Contains("sprint_mode")
            && !modernText.Contains("[keys.aircraft]") && !modernText.Contains("[keys.passenger]") && !modernText.Contains("[keys.menu]"),
            "Modern writes no A/X/B, Sprint, sprint_mode, legacy extras or extra context sections");
        Need(KeybindEditor.KeyboardConflicts(modernText,0).Count == 0,"stock Modern on foot has no key conflicts");
        foreach (int context in new[]{1,2}) {
            var vc = KeybindEditor.KeyboardConflicts(modernText,context);
            Need(vc.Count == 1 && vc[0].Vk == Vk("LShift") && vc[0].Names.Contains("LS") && vc[0].Names.Contains("MoveUp") && vc[0].Names.Count == 2,
                GameMenu.Contexts[context] + ": stock Driving LShift overlap only");
        }
        foreach (int context in new[]{3,4,5})
            Need(KeybindEditor.KeyboardConflicts(modernText,context).Count == 0,"Modern no conflicts in " + GameMenu.Contexts[context]);
        Need(ControlPresets.Apply(modernText,1) == modernText,"applying Modern again changes nothing");

        // --- transitions Indica -> Modern -> Indica ---
        string toModern = ControlPresets.Apply(indicaText,1);
        Need(ControlPresets.Matches(toModern,ControlPresets.Modern) && ControlPresets.Selected(toModern) == 1
            && Same(GameMenu.ReadContextKeys(toModern,0),ExpectedKeys(0,true)) && Same(GameMenu.ReadContextKeys(toModern,1),ExpectedKeys(1,true))
            && Same(GameMenu.ReadContextKeys(toModern,2),ExpectedKeys(2,true)) && IsPair(GameMenu.ReadExtraKeys(toModern,0,"Walk"),null)
            && GameMenu.HasPresetKeyFields(toModern) && ControlPresets.Apply(toModern,1) == toModern,
            "switching Indica to Modern leaves stock Action keys, Walk cleared, vehicle/boat RB stock and explicit Modern fields");
        string backIndica = ControlPresets.Apply(toModern,0);
        Need(ControlPresets.Matches(backIndica,ControlPresets.Indica) && ControlPresets.Selected(backIndica) == 0
            && Same(GameMenu.ReadContextKeys(backIndica,0),ExpectedKeys(0,false)) && Same(GameMenu.ReadContextKeys(backIndica,1),ExpectedKeys(1,false))
            && Same(GameMenu.ReadContextKeys(backIndica,2),ExpectedKeys(2,false)) && IsPair(GameMenu.ReadExtraKeys(backIndica,0,"Walk"),"LAlt")
            && GameMenu.SectionField(backIndica,"keys","DpadDown") == "Down, Z" && GameMenu.SectionField(backIndica,"keys","LS") == "LShift, CapsLock"
            && GameMenu.SectionField(backIndica,"keys","RS") == "C, CapsLock" && GameMenu.SectionField(backIndica,"keys","Walk") == "LAlt"
            && GameMenu.SectionField(backIndica,"keys.vehicle","RB") == "Mouse1, Q" && GameMenu.SectionField(backIndica,"keys.boat","RB") == "Mouse1, Q"
            && GameMenu.SectionField(backIndica,"on_foot","walk_scale") == "0.4" && GameMenu.SectionField(backIndica,"mouse","enabled") == "true"
            && ControlPresets.Apply(backIndica,0) == backIndica,
            "switching back Modern to Indica restores every Indica field and is idempotent");

        // --- Indica effective matching: explicit defaults, ignored unrelated fields/sprint_mode ---
        Need(ControlPresets.Matches(null,ControlPresets.Indica) && ControlPresets.Matches("",ControlPresets.Indica) && ControlPresets.Matches("  \n\t",ControlPresets.Indica)
            && ControlPresets.Selected(null) == 0 && ControlPresets.Selected("") == 0 && ControlPresets.Selected("  \n\t") == 0
            && ControlPresets.SelectedId(null) == "indica" && !ControlPresets.Matches(null,ControlPresets.Modern) && !ControlPresets.Matches("",ControlPresets.Modern)
            && !ControlPresets.Matches("  \n\t",ControlPresets.Modern),
            "missing and empty overlays are effective Indica and select Indica");
        string clean = indicaText;
        Need(ControlPresets.Matches(clean,ControlPresets.Indica) && ControlPresets.Selected(clean) == 0,
            "Indica map + Walk LAlt + walk_scale 0.4 + mouse.enabled true matches Indica");
        foreach (string field in new[]{"keys.dpadDown","keys.ls","keys.rs","keys.walk","keys.vehicle.rb","keys.boat.rb"}) {
            string without = GameMenu.WithoutFields(clean,k => String.Equals(k,field,StringComparison.OrdinalIgnoreCase));
            Need(ControlPresets.Selected(without) == -1 && !ControlPresets.Matches(without,ControlPresets.Indica),
                "omitting an Indica key override drops the explicit signature and is Custom: " + field);
        }
        Need(ControlPresets.Matches(GameMenu.WithoutFields(clean,k => k == "on_foot.walk_scale"),ControlPresets.Indica)
            && ControlPresets.Matches(GameMenu.WithoutFields(clean,k => k == "mouse.enabled"),ControlPresets.Indica),
            "omitting walk_scale or mouse.enabled keeps Indica (engine defaults 40% and mouse on)");
        Need(ControlPresets.Matches(clean.Replace("walk_scale = 0.4","walk_scale = 0.40"),ControlPresets.Indica)
            && ControlPresets.Matches(clean.Replace("Walk = \"LAlt\"","Walk = \"LAlt, \""),ControlPresets.Indica)
            && ControlPresets.Matches(clean.Replace("enabled = true","enabled = on"),ControlPresets.Indica),
            "Indica values in the engine's written forms match Indica");
        var unrelated = GameMenu.WithSectionField(clean,"mouse","sensitivity","2.5");
        unrelated = GameMenu.WithSectionField(unrelated,"mouse","vehicle_camera","\"free\"");
        unrelated = GameMenu.WithSectionField(unrelated,"mouse","invert_y","true");
        unrelated = GameMenu.WithSectionField(unrelated,"prompts","style","\"console\"");
        unrelated = GameMenu.WithSectionField(unrelated,"steering","gas_ramp","700");
        unrelated = GameMenu.WithSectionField(unrelated,"keys","SteadyAim","\"O\"");
        unrelated = GameMenu.WithSectionField(unrelated,"keys","Dive","\"G\"");
        unrelated = GameMenu.WithSectionField(unrelated,"overlay","opacity","70");
        var unrelatedModern = GameMenu.WithSectionField(modernText,"mouse","sensitivity","2.5");
        unrelatedModern = GameMenu.WithSectionField(unrelatedModern,"keys","SteadyAim","\"O\"");
        unrelatedModern = GameMenu.WithSectionField(unrelatedModern,"overlay","opacity","70");
        Need(ControlPresets.Matches(unrelated,ControlPresets.Indica) && ControlPresets.Selected(unrelated) == 0
            && ControlPresets.Matches(unrelatedModern,ControlPresets.Modern) && ControlPresets.Selected(unrelatedModern) == 1,
            "unrelated mouse/prompts/steering/overlay fields and extra user keys are ignored for both presets");
        foreach (string mode in new[]{"holda","tap","hold","click",null}) {
            string withMode = mode == null ? clean : clean.Replace("walk_scale = 0.4","walk_scale = 0.4\nsprint_mode = \"" + mode + "\"");
            string modernMode = mode == null ? modernText : modernText.Replace("Walk = \"\"","Walk = \"\"\n\n[on_foot]\nsprint_mode = \"" + mode + "\"");
            Need(ControlPresets.Matches(withMode,ControlPresets.Indica) && ControlPresets.Selected(withMode) == 0
                && ControlPresets.Matches(modernMode,ControlPresets.Modern) && ControlPresets.Selected(modernMode) == 1,
                "sprint_mode is ignored by both presets (" + (mode ?? "none") + ")");
        }

        // --- aircraft value-based legacy parity (stock YawLeft/YawRight, zero Roll/Fire allowed) ---
        string stockExtras = "\n[keys.aircraft]\nYawLeft = \"A\"\nYawRight = \"D\"\nRollLeft = \"\"\nRollRight = \"\"\nAircraftFire = \"\"\n";
        Need(ControlPresets.Matches(clean + stockExtras,ControlPresets.Indica) && ControlPresets.Selected(clean + stockExtras) == 0
            && ControlPresets.Matches(modernText + stockExtras,ControlPresets.Modern) && ControlPresets.Selected(modernText + stockExtras) == 1,
            "explicit stock-valued YawLeft/YawRight and empty Roll/Fire are not legacy extras (value-based)");
        Need(!ControlPresets.HasLegacyPresetExtras(clean + stockExtras) && ControlPresets.HasLegacyPresetExtras(clean + "\n[keys.aircraft]\nRollLeft = \"Numpad4\"\n")
            && ControlPresets.HasLegacyPresetExtras(clean + "\n[keys.aircraft]\nAircraftFire = \"Mouse1\"\n")
            && ControlPresets.HasLegacyPresetExtras(clean + "\n[keys.aircraft]\nYawLeft = \"Q\"\n")
            && ControlPresets.HasLegacyPresetExtras(GameMenu.WithSectionField(clean,"keys","Sprint","\"LShift\""))
            && !ControlPresets.HasLegacyPresetExtras(GameMenu.WithSectionField(clean,"keys","Sprint","\"\"")),
            "legacy extras are value-based: nonzero Roll/Fire/Sprint and non-stock Yaw are Custom; stock values are allowed");
        Need(ControlPresets.Selected(clean + "\n[keys.aircraft]\nRollLeft = \"Numpad4\"\n") == -1
            && ControlPresets.Selected(clean + "\n[keys.aircraft]\nYawLeft = \"Q\"\n") == -1,
            "overlays with non-stock legacy aircraft values are Custom");

        // --- anything else is Custom and matches neither preset ---
        var customCases = new List<string>{
            clean.Replace("Walk = \"LAlt\"","Walk = \"RAlt\""),
            clean.Replace("Walk = \"LAlt\"","Walk = \"LAlt, RAlt\""),
            clean.Replace("Walk = \"LAlt\"","Walk = \"\""),
            clean.Replace("Walk = \"LAlt\"","Walk = \"LAlt\"\nSprint = \"LShift\""),
            clean.Replace("Walk = \"LAlt\"","Walk = \"LAlt\"\nSprint = \"RShift\""),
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
            GameMenu.WithSectionField(clean,"keys.vehicle","RB","\"Q, Mouse1\""),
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
            clean.Replace("enabled = true","enabled = false"),
            clean.Replace("enabled = true","enabled = off"),
            clean.Replace("enabled = true","enabled = \"\""),
            modernText.Replace("Walk = \"\"","Walk = \"LAlt\""),
            modernText.Replace("DpadDown = \"Down\"","DpadDown = \"Down, Z\""),
            modernText.Replace("LS = \"LShift\"","LS = \"LShift, CapsLock\""),
            modernText.Replace("RS = \"C, Mouse3\"","RS = \"C, CapsLock\""),
            GameMenu.WithSectionField(modernText,"keys.vehicle","RB","\"Mouse1, Q\""),
            GameMenu.WithSectionField(modernText,"keys.boat","RB","\"Mouse1, Q\""),
            modernText.Replace("Walk = \"\"","Walk = \"\"\nSprint = \"LShift\""),
            GameMenu.WithSectionField(modernText,"mouse","enabled","false"),
            GameMenu.WithSectionField(modernText,"on_foot","walk_scale","0.5")
        };
        foreach (string field in new[]{"keys.walk","keys.dpadDown","keys.ls","keys.rs","keys.vehicle.rb","keys.boat.rb"}) {
            string omitted = GameMenu.WithoutFields(modernText,k => String.Equals(k,field,StringComparison.OrdinalIgnoreCase));
            Need(ControlPresets.Selected(omitted) == -1 && !ControlPresets.Matches(omitted,ControlPresets.Modern) && !ControlPresets.Matches(omitted,ControlPresets.Indica),
                "omitting a Modern stock override shows Custom: " + field);
        }
        foreach (string changed in customCases)
            Need(ControlPresets.Selected(changed) == -1 && !ControlPresets.Matches(changed,ControlPresets.Indica) && !ControlPresets.Matches(changed,ControlPresets.Modern),
                "a custom layout shows Custom (" + changed.Split('\n').FirstOrDefault(l => l.Length > 0) + ")");
        Need(ControlPresets.SelectedId(clean.Replace("Walk = \"LAlt\"","Walk = \"RAlt\"")) == "" && !ControlPresets.Matches(clean, null)
            && !ControlPresets.Matches(clean.Replace("Walk = \"LAlt\"","Walk = \"RAlt\""), null),
            "custom selection has no preset id and a null preset never matches");

        // --- old 0.3.1/0.3.2 overlays become exact Indica or Modern; unrelated fields and user extras stay ---
        foreach (string mode in new[]{"holda","tap","hold","click",null}) {
            string old = OldBadOverlay(mode);
            Need(ControlPresets.Selected(old) == -1 && !ControlPresets.Matches(old,ControlPresets.Indica) && !ControlPresets.Matches(old,ControlPresets.Modern),
                "old overlay is Custom before applying (" + (mode ?? "none") + ")");
            foreach (int presetIndex in new[]{0,1}) {
                string fixedText = ControlPresets.Apply(old,presetIndex);
                bool modernFix = presetIndex == 1;
                Need(ControlPresets.Matches(fixedText,modernFix ? ControlPresets.Modern : ControlPresets.Indica) && ControlPresets.Selected(fixedText) == presetIndex,
                    "old overlay matches " + (modernFix ? "Modern" : "Indica") + " after applying (" + (mode ?? "none") + ")");
                Need(GameMenu.HasPresetKeyFields(fixedText),"Apply writes the explicit preset key signature (" + (mode ?? "none") + ")");
                for (int context = 0; context < GameMenu.Contexts.Length; context++)
                    Need(Same(GameMenu.ReadContextKeys(fixedText,context),ExpectedKeys(context,modernFix)),
                        "old overlay becomes exact " + (modernFix ? "Modern" : "Indica") + " in " + GameMenu.Contexts[context]);
                Need(GameMenu.SectionField(fixedText,"keys","Sprint") == null && !fixedText.Contains("Sprint =") && IsPair(GameMenu.ReadExtraKeys(fixedText,0,"Sprint"),null),
                    "old Sprint extra is removed so Shift can never trigger A via Sprint");
                foreach (string extra in LegacyAircraftExtras)
                    Need(GameMenu.SectionField(fixedText,"keys.aircraft",extra) == null && !fixedText.Contains(extra + " ="),"old legacy aircraft extra " + extra + " is removed");
                Need(!fixedText.Contains("# Extra flight keys") && !fixedText.Contains("YawLeft and YawRight") && !fixedText.Contains("[keys.aircraft]"),
                    "old aircraft section and extra comments are removed");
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
                if (modernFix) {
                    Need(GameMenu.SectionField(fixedText,"keys","DpadDown") == "Down" && GameMenu.SectionField(fixedText,"keys","LS") == "LShift"
                        && GameMenu.SectionField(fixedText,"keys","RS") == "C, Mouse3" && GameMenu.SectionField(fixedText,"keys","Walk") == ""
                        && GameMenu.SectionField(fixedText,"keys.vehicle","RB") == "Mouse1, Mouse5" && GameMenu.SectionField(fixedText,"keys.boat","RB") == "Mouse1, Mouse5"
                        && GameMenu.SectionField(fixedText,"on_foot","walk_scale") == null && GameMenu.SectionField(fixedText,"mouse","enabled") == null
                        && ControlPresets.Apply(fixedText,1) == fixedText,
                        "old overlay Modern: stock overrides explicit, Walk cleared, walk_scale/mouse.enabled overrides removed, idempotent (" + (mode ?? "none") + ")");
                    if (mode != null) Need(GameMenu.SectionField(fixedText,"on_foot","sprint_mode") == mode,"Modern keeps sprint_mode in its section");
                } else {
                    Need(GameMenu.SectionField(fixedText,"keys","Walk") == "LAlt" && GameMenu.SectionField(fixedText,"on_foot","walk_scale") == "0.4"
                        && GameMenu.SectionField(fixedText,"mouse","enabled") == "true"
                        && IsPair(Pair(GameMenu.ReadContextKeys(fixedText,0),"DpadDown"),"Down","Z")
                        && IsPair(Pair(GameMenu.ReadContextKeys(fixedText,0),"LS"),"LShift","CapsLock")
                        && IsPair(Pair(GameMenu.ReadContextKeys(fixedText,0),"RS"),"C","CapsLock")
                        && IsPair(Pair(GameMenu.ReadContextKeys(fixedText,1),"RB"),"Mouse1","Q") && IsPair(Pair(GameMenu.ReadContextKeys(fixedText,2),"RB"),"Mouse1","Q")
                        && ControlPresets.Apply(fixedText,0) == fixedText,
                        "old overlay Indica: DpadDown/LS/RS/Walk, vehicle/boat RB, 40% walk speed, mouse on, idempotent (" + (mode ?? "none") + ")");
                    var fixedConflicts = KeybindEditor.KeyboardConflicts(fixedText,0);
                    Need(fixedConflicts.Count == 1 && fixedConflicts[0].Vk == caps && fixedConflicts[0].Names.Count == 3 && fixedConflicts[0].Names.Contains("LS") && fixedConflicts[0].Names.Contains("RS") && fixedConflicts[0].Names.Contains("Focus"),
                        "old overlay keeps only the intentional LS/RS/Focus CapsLock chord conflict on foot");
                    foreach (int context in new[]{1,2}) {
                        var vc = KeybindEditor.KeyboardConflicts(fixedText,context);
                        Need(vc.Count == 1 && vc[0].Vk == Vk("LShift") && vc[0].Names.Contains("LS") && vc[0].Names.Contains("MoveUp") && vc[0].Names.Count == 2,
                            "old overlay " + GameMenu.Contexts[context] + ": only the stock Driving LShift LS/MoveUp overlap");
                    }
                    foreach (int context in new[]{3,4,5})
                        Need(KeybindEditor.KeyboardConflicts(fixedText,context).Count == 0,"old overlay has no conflicts in " + GameMenu.Contexts[context]);
                    Need(GameMenu.SectionField(fixedText,"on_foot","sprint_mode") == mode,
                        "old overlay Indica does not add on_foot.sprint_mode");
                }
            }
        }
        string oldNoMode = ControlPresets.Apply(OldBadOverlay(null),0);
        Need(GameMenu.SectionField(oldNoMode,"on_foot","sprint_mode") == null && !oldNoMode.Contains("sprint_mode"),
            "Apply never adds on_foot.sprint_mode when the overlay had none");

        // --- merge with unrelated sections, extras and custom pad/mouse/steering settings ---
        string sample = "[keys]\nSprint = \"Z\"\nSteadyAim = \"Mouse4\"\nWalk = \"RAlt\"\n\n[overlay]\nopacity = 20\n\n[steering]\nkey_ramp = 0\ngas_ramp = 700\n\n[pad]\nA = \"B\"\nignore_kbm = true\nbumper_yaw = true\n\n[pad.vehicle]\nX = \"Y\"\n\n[pad.boat]\nRT = \"A\"\n\n[pad.aircraft]\nA = \"X\"\n\n[on_foot]\nsprint_mode = \"click\"\nwalk_scale = 0.5\n\n[mouse]\nsensitivity = 1.5\nenabled = false\n\n[prompts]\nstyle = \"console\"\n";
        foreach (int which in new[]{0,1}) {
            bool modernFix = which == 1;
            string merged = ControlPresets.Apply(sample,which);
            Need(merged.Contains("opacity = 20") && merged.Contains("[pad]") && merged.Contains("A = \"B\"") && GameMenu.SectionField(merged,"mouse","sensitivity") == "1.5"
                && GameMenu.SectionField(merged,"prompts","style") == "console" && GameMenu.SectionField(merged,"on_foot","sprint_mode") == "click"
                && IsPair(GameMenu.ReadExtraKeys(merged,0,"SteadyAim"),"Mouse4"),
                "other settings, sprint_mode and extra binds are kept (" + (modernFix ? "Modern" : "Indica") + ")");
            Need(GameMenu.SectionField(merged,"steering","gas_ramp") == "700" && GameMenu.SectionField(merged,"steering","key_ramp") == "0",
                "Accelerate key gas_ramp and Steering keys key_ramp are kept as they were");
            Need(GameMenu.ReadPad(merged,0)[0] == GameMenu.PadIndex("B") && GameMenu.ReadPad(merged,0)[1] == 1 && GameMenu.ReadBumperYaw(merged)
                && GameMenu.ReadPad(merged,1)[2] == GameMenu.PadIndex("Y") && GameMenu.ReadPad(merged,2)[7] == 0 && GameMenu.ReadPad(merged,3)[0] == 2,
                "on-foot and per-context controller sections are kept");
            Need(GameMenu.SectionField(merged,"keys","Sprint") == null && ControlPresets.Matches(merged,modernFix ? ControlPresets.Modern : ControlPresets.Indica)
                && ControlPresets.Selected(merged) == which,
                "preset selected even with custom gas_ramp, pad and unrelated settings");
            for (int context = 0; context < GameMenu.Contexts.Length; context++)
                Need(Same(GameMenu.ReadContextKeys(merged,context),ExpectedKeys(context,modernFix)),"merged maps exact in " + GameMenu.Contexts[context]);
            Need(ControlPresets.Apply(merged,which) == merged,"applying again changes nothing");
            if (modernFix)
                Need(GameMenu.SectionField(merged,"mouse","enabled") == null && GameMenu.SectionField(merged,"on_foot","walk_scale") == null
                    && GameMenu.SectionField(merged,"keys","Walk") == "" && GameMenu.SectionField(merged,"mouse","sensitivity") == "1.5"
                    && GameMenu.SectionField(merged,"on_foot","sprint_mode") == "click" && ControlPresets.Selected(merged) == 1,
                    "Modern sets stock bindings while keeping mouse sensitivity and sprint_mode, mouse.enabled absent and walk_scale default");
            else
                Need(GameMenu.SectionField(merged,"keys","Walk") == "LAlt" && GameMenu.SectionField(merged,"on_foot","walk_scale") == "0.4"
                    && GameMenu.SectionField(merged,"mouse","enabled") == "true","Indica sets Walk LAlt, 40% walk speed and mouse enabled");
        }

        // --- launcher read/write baseline, materialisation and reset ---
        string stockLine = GameMenu.KeysText(gameStock);
        Need(!stockLine.Contains("DpadDown = ") && !stockLine.Contains("LS = ") && !stockLine.Contains("RS = "),
            "stock Action key text needs no override lines under the stock baseline");
        string indicaFootText = GameMenu.WithKeys(null,baseKeys);
        Need(indicaFootText.Contains("DpadDown = \"Down, Z\"") && indicaFootText.Contains("LS = \"LShift, CapsLock\"") && indicaFootText.Contains("RS = \"C, CapsLock\"")
            && Same(GameMenu.ReadKeys(indicaFootText),baseKeys) && GameMenu.ReadExtraKeys(indicaFootText,0,"Walk")[0] == 0,
            "writing Indica on-foot keys on an empty overlay writes the explicit overrides but no Walk/Modern signature");
        string stockVehicle = GameMenu.WithContextKeys(null,GameMenu.ContextDefaults(1),1);
        Need(stockVehicle == "" && GameMenu.WithContextKeys(null,GameMenu.IndicaContext(1),1).Contains("RB = \"Mouse1, Q\""),
            "context writes diff against the stock baseline: Indica vehicle RB is explicit, stock vehicle section is empty");
        string resetSource = "[keys]\nA = \"F\"\nWalk = \"RAlt\"\nSprint = \"G\"\nDpadDown = \"Z\"\n\n[keys.vehicle]\nRB = \"Q, Mouse1\"\n\n[keys.aircraft]\nRollLeft = \"N\"\n";
        string reset = KeybindEditor.ResetKeyboard(resetSource);
        Need(KeybindEditor.MatchesKeyboard(reset,KeybindEditor.SnapshotKeyboard(null)) && Same(GameMenu.ReadContextKeys(reset,0),ExpectedKeys(0,false))
            && Same(GameMenu.ReadContextKeys(reset,1),ExpectedKeys(1,false)) && Same(GameMenu.ReadContextKeys(reset,2),ExpectedKeys(2,false))
            && IsPair(GameMenu.ReadExtraKeys(reset,0,"Walk"),"LAlt") && GameMenu.SectionField(reset,"keys","Sprint") == null
            && ControlPresets.Selected(reset) == 0 && ControlPresets.Matches(ControlPresets.Apply(reset,0),ControlPresets.Indica)
            && ControlPresets.Selected(ControlPresets.Apply(reset,0)) == 0,
            "launcher Reset restores the Indica default layout (including Walk and vehicle/boat RB) and reads as Indica");

        string dir = Path.Combine(root,"control-presets"); Directory.CreateDirectory(dir);
        foreach (string old in Directory.GetFiles(dir)) File.Delete(old);
        string freshFile = OverlayKey.PathIn(dir);
        Need(!File.Exists(freshFile),"no overlay before the fresh test");
        OverlayKey.Change(dir,before => GameMenu.WithSectionField(before,"mouse","sensitivity","2.5"));
        string freshText = File.ReadAllText(freshFile);
        Need(GameMenu.HasPresetKeyFields(freshText) && GameMenu.EstablishesIndica(freshText) && GameMenu.SectionField(freshText,"mouse","sensitivity") == "2.5"
            && ControlPresets.Selected(freshText) == 0 && Same(GameMenu.ReadContextKeys(freshText,0),baseKeys) && GameMenu.ReadExtraKeys(freshText,0,"Walk")[0] == lalt,
            "the first write to an absent overlay materialises explicit Indica fields so the fresh effective Indica map persists");
        string legacyFileText = "[keys]\nA = \"Z\"\nSprint = \"G\"\nWalk = \"RAlt\"\n\n[mouse]\nenabled = false\nsensitivity = 2.5\n";
        File.WriteAllBytes(freshFile,System.Text.Encoding.UTF8.GetBytes(legacyFileText));
        byte[] legacyBefore = File.ReadAllBytes(freshFile);
        Need(ControlPresets.Selected(legacyFileText) == -1 && !ControlPresets.Matches(legacyFileText,ControlPresets.Indica) && !ControlPresets.Matches(legacyFileText,ControlPresets.Modern)
            && File.ReadAllBytes(freshFile).SequenceEqual(legacyBefore),
            "reading a preexisting legacy custom overlay selects Custom and leaves its bytes untouched");
        Need(GameMenu.ReadKeysFrom(legacyFileText,false)[ActionIndex("A")][0] == Vk("Z") && IsPair(Pair(GameMenu.ReadKeys(legacyFileText),"DpadDown"),"Down")
            && IsPair(GameMenu.ReadExtraKeys(legacyFileText,0,"Walk"),"RAlt"),
            "a preexisting legacy custom overlay keeps its explicit keys over the stock Action baseline for omitted keys");
        OverlayKey.Change(dir,before => GameMenu.WithSectionField(before,"mouse","sensitivity","3"));
        string editedLegacy = File.ReadAllText(freshFile);
        Need(!GameMenu.HasPresetKeyFields(editedLegacy) && GameMenu.SectionField(editedLegacy,"mouse","sensitivity") == "3"
            && Same(GameMenu.ReadKeys(editedLegacy),GameMenu.ReadKeys(legacyFileText)) && !GameMenu.IndicaBaseline(editedLegacy)
            && ControlPresets.Selected(editedLegacy) == -1,
            "editing a legacy custom overlay keeps its stock baseline and does not inject Indica defaults");
        OverlayKey.Change(dir,before => ControlPresets.Apply(before,0));
        string pickedIndica = File.ReadAllText(freshFile);
        Need(ControlPresets.Matches(pickedIndica,ControlPresets.Indica) && ControlPresets.Selected(pickedIndica) == 0
            && GameMenu.SectionField(pickedIndica,"keys","A") == null && IsPair(GameMenu.ReadExtraKeys(pickedIndica,0,"SteadyAim"),null),
            "explicit Indica pick writes the full explicit Indica map over a legacy overlay");
        OverlayKey.Change(dir,before => ControlPresets.Apply(before,1));
        string pickedModern = File.ReadAllText(freshFile);
        Need(ControlPresets.Matches(pickedModern,ControlPresets.Modern) && ControlPresets.Selected(pickedModern) == 1
            && GameMenu.HasPresetKeyFields(pickedModern) && GameMenu.SectionField(pickedModern,"keys","Walk") == ""
            && GameMenu.SectionField(pickedModern,"keys","Sprint") == null && !pickedModern.Contains("sprint_mode"),
            "explicit Modern pick writes explicit stock overrides with Walk cleared even from a legacy custom overlay");
        Need(ControlPresets.Apply(legacyFileText,0) != legacyFileText && ControlPresets.Selected(ControlPresets.Apply(legacyFileText,0)) == 0
            && ControlPresets.Selected(ControlPresets.Apply(legacyFileText,1)) == 1 && File.ReadAllText(freshFile) == pickedModern,
            "switching is computed for an explicit pick and the file stays as last explicitly written");

        Console.WriteLine("controlPresets: two presets Indica (0, default) / Modern (1), Custom -1; compatibility baseline (absent/empty => Indica; legacy non-empty sparse => stock Action baseline + explicit overrides, Custom; explicit Indica/Modern signature => Indica/Modern); Indica = stock Action plus DpadDown Down/Z, LS LShift/CapsLock, RS C/CapsLock, Walk LAlt, 40% walk speed, vehicle/boat RB Mouse1/Q, mouse on, no A/X/B or Sprint/sprint_mode; Modern writes explicit stock overrides incl Walk cleared; legacy extras value-based (stock Yaw A/D and zero Roll/Fire allowed); old overlays cleaned; preexisting files untouched; launcher reset/materialisation; labels Indica/Modern/help in " + Locale.Codes.Length + " languages");
    }
}
}
