// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;

namespace Coroq {
internal static class KeybindEditorChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("keybindEditor: " + what); }
    internal static int Vk(string name) { return GameMenu.ParseKey(name); }
    internal static bool IsPair(int[][] keys,string action,string a,string b = null) {
        int[] pair = keys[Array.IndexOf(GameMenu.Actions,action)];
        return pair != null && pair[0] == Vk(a) && pair[1] == (b == null ? 0 : Vk(b));
    }
    static int[] Pair(int[][] table,string action) { return table[Array.IndexOf(GameMenu.Actions,action)]; }
    internal static int[][] ExpectedKeys(int context) {
        if (context == 0) {
            var keys = GameMenu.DefaultKeys();
            keys[Array.IndexOf(GameMenu.Actions,"DpadDown")] = new[]{ Vk("Down"), Vk("Z") };
            keys[Array.IndexOf(GameMenu.Actions,"LS")] = new[]{ Vk("LShift"), Vk("CapsLock") };
            keys[Array.IndexOf(GameMenu.Actions,"RS")] = new[]{ Vk("C"), Vk("CapsLock") };
            return keys;
        }
        var table = GameMenu.ContextDefaults(context);
        if (context == 1 || context == 2)
            table[Array.IndexOf(GameMenu.Actions,"RB")] = new[]{ Vk("Mouse1"), Vk("Q") };
        return table;
    }
    internal static int[][] ClassicKeys() { return ExpectedKeys(0); }
    internal static bool StockContextConflictsOnly(string overlay) {
        for (int c = 1; c <= 2; c++) {
            var list = KeybindEditor.KeyboardConflicts(overlay,c);
            if (list.Count != 1 || list[0].Vk != Vk("LShift") || list[0].Names.Count != 2 || !list[0].Names.Contains("LS") || !list[0].Names.Contains("MoveUp")) return false;
        }
        for (int c = 3; c <= 5; c++) if (KeybindEditor.KeyboardConflicts(overlay,c).Count != 0) return false;
        return true;
    }
    static bool HasConflict(List<BindConflict> list,string a,string b) {
        return list.Any(c => c.Names.Contains(a) && c.Names.Contains(b));
    }
    internal static string Fresh(string folder) {
        if (Directory.Exists(folder)) Directory.Delete(folder,true);
        Directory.CreateDirectory(folder);
        return folder;
    }
    static int FreeKey(string overlay,int context) {
        var used = new HashSet<int>();
        foreach (var pair in GameMenu.ReadContextKeys(overlay,context))
            for (int s = 0; s < 2; s++) if (pair[s] != 0) used.Add(pair[s]);
        foreach (string name in Shell.ExtrasOf(context,true)) {
            var pair = GameMenu.ReadExtraKeys(overlay,context,name);
            if (pair[0] != 0) used.Add(pair[0]);
            if (pair[1] != 0) used.Add(pair[1]);
        }
        foreach (string word in new[]{"Z","N","M","K","J","I","O","P","G","H","C","V"}) {
            int vk = Vk(word);
            if (vk != 0 && !used.Contains(vk) && KeybindEditor.RefuseKey(vk,OverlayKey.Insert,OverlayKey.F9) == null) return vk;
        }
        throw new InvalidOperationException("keybindEditor: no free key in the test keys");
    }

    internal static void Run(string root) {
        string baseDir = Fresh(Path.Combine(root,"keybind-editor"));
        // --- store path, names, save/load/update/delete, atomic and limits ---
        string home = Directory.CreateDirectory(Path.Combine(baseDir,"Roaming","Indica")).FullName;
        string expected = Path.Combine(home,KeybindProfiles.FolderName,KeybindProfiles.FileName);
        Need(KeybindProfiles.StorePath(home) == expected,"the profile store sits under %APPDATA%\\Indica\\keybinds\\profiles.json");
        bool refused = false;
        try { KeybindProfiles.StorePath(@"relative\Indica"); } catch (ArgumentException) { refused = true; }
        Need(refused,"a relative home is refused for the profile store");
        Need(KeybindProfiles.CleanName("  My   Aim  ") == "My Aim" && KeybindProfiles.CleanName("") == null && KeybindProfiles.CleanName(new string('x',49)) == null
            && KeybindProfiles.CleanName("a\u0001b") == null,"profile names trim, collapse spaces and stay within 1 to 48 clean characters");
        string keyboardOverlay = "[keys]\nA = \"F\"\nSprint = \"G\"\n\n[keys.vehicle]\nA = \"F\"\n\n[pad]\nA = \"B\"\n\n[mouse]\nsensitivity = 1.5\n\n[dualsense]\nhaptics = false\n";
        string padOverlay = "[keys]\nA = \"F\"\n\n[pad]\nA = \"B\"\nRT = \"A\"\n\n[pad.vehicle]\nX = \"Y\"\n\n[mouse]\nsensitivity = 2.5\n";
        var kbSnap = KeybindEditor.SnapshotKeyboard(keyboardOverlay);
        var padSnap = KeybindEditor.SnapshotGamepad(padOverlay);
        var savedKb = KeybindProfiles.SaveProfile(home,KeybindProfiles.Keyboard,"Aim Layout",kbSnap);
        var savedPad = KeybindProfiles.SaveProfile(home,KeybindProfiles.Gamepad,"Flight Pad",padSnap);
        Need(File.Exists(expected) && savedKb.id != null && savedPad.id != null && savedKb.device == "keyboard" && savedPad.device == "gamepad","profiles save to the confined JSON store");
        var loaded = KeybindProfiles.LoadStrict(home);
        Need(loaded.profiles.Count == 2 && KeybindProfiles.Find(loaded,"keyboard",savedKb.id).name == "Aim Layout" && KeybindProfiles.Find(loaded,"gamepad",savedPad.id).name == "Flight Pad",
            "profiles load back per device");
        var again = KeybindProfiles.SaveProfile(home,KeybindProfiles.Keyboard,"aim layout",KeybindEditor.SnapshotKeyboard(null));
        Need(again.id == savedKb.id && KeybindProfiles.LoadStrict(home).profiles.Count == 2,"saving the same name on the same device updates the profile");
        KeybindProfiles.SaveProfile(home,KeybindProfiles.Keyboard,"Aim Layout",kbSnap);

        // applying one device leaves the other device and unrelated sections untouched
        string applyBase = "[keys]\nA = \"Z\"\n\n[keys.boat]\nB = \"Q\"\n\n[pad]\nA = \"X\"\n\n[pad.boat]\nY = \"B\"\n\n[mouse]\nsensitivity = 2.5\n";
        string afterKb = KeybindEditor.ApplySnapshotKeyboard(applyBase,savedKb.data);
        Need(KeybindEditor.MatchesKeyboard(afterKb,savedKb.data) && KeybindEditor.MatchesGamepad(afterKb,KeybindEditor.SnapshotGamepad(applyBase))
            && GameMenu.SectionField(afterKb,"mouse","sensitivity") == "2.5","applying a keyboard profile changes only keyboard bindings");
        Need(KeybindEditor.MatchesKeyboard(afterKb,kbSnap) && GameMenu.ReadPad(afterKb,1).SequenceEqual(GameMenu.ReadPad(applyBase,1)),
            "the keyboard profile keeps its own bindings and the controller context stays untouched");
        string afterPad = KeybindEditor.ApplySnapshotGamepad(afterKb,savedPad.data);
        Need(KeybindEditor.MatchesGamepad(afterPad,savedPad.data) && KeybindEditor.MatchesKeyboard(afterPad,KeybindEditor.SnapshotKeyboard(afterKb)),
            "applying a controller profile changes only controller bindings and leaves keyboard bindings untouched");
        Need(GameMenu.SectionField(afterPad,"mouse","sensitivity") == "2.5" && KeybindEditor.MatchesFull(afterPad,null) == false,"unrelated settings stay after applying a controller profile");
        Need(KeybindProfiles.LoadStrict(home).profiles.Count == 2,"applying a profile does not clobber the profile store");

        // My Keybinds: full layout save/apply, unrelated settings kept, named profiles untouched
        string myOriginal = "[keys]\nA = \"F\"\n\n[keys.vehicle]\nY = \"N\"\n\n[pad]\nA = \"B\"\n\n[pad.aircraft]\nX = \"Y\"\n\n[mouse]\nsensitivity = 1.25\n\n[dualsense]\ntouchpad = \"split\"\n";
        var mySnap = KeybindProfiles.SaveMy(home,KeybindEditor.SnapshotFull(myOriginal));
        Need(KeybindProfiles.LoadStrict(home).my != null && KeybindProfiles.LoadStrict(home).profiles.Count == 2,"saving My Keybinds keeps named profiles");
        string myApplied = KeybindEditor.ApplySnapshotFull("[keys]\nA = \"Z\"\n\n[pad]\nA = \"A\"\n\n[mouse]\nsensitivity = 3\n\n[dualsense]\ntouchpad = \"off\"\n",mySnap);
        Need(KeybindEditor.MatchesFull(myApplied,mySnap),"My Keybinds applies the saved layout");
        Need(GameMenu.SectionField(myApplied,"mouse","sensitivity") == "3" && GameMenu.SectionField(myApplied,"dualsense","touchpad") == "off" && KeybindProfiles.LoadStrict(home).profiles.Count == 2,
            "My Keybinds leaves unrelated settings and the profile store unchanged");

        // delete one device's profile leaves the other
        Need(KeybindProfiles.DeleteProfile(home,"keyboard",savedKb.id) && KeybindProfiles.LoadStrict(home).profiles.Count == 1
            && KeybindProfiles.LoadStrict(home).profiles[0].id == savedPad.id && !KeybindProfiles.DeleteProfile(home,"keyboard",savedKb.id),
            "deleting a keyboard profile removes only that profile");

        // limits, corrupt and oversized stores are refused without clobbering the file
        string limitHome = Directory.CreateDirectory(Path.Combine(baseDir,"limits")).FullName;
        for (int i = 0; i < KeybindProfiles.MaxProfiles; i++) KeybindProfiles.SaveProfile(limitHome,"gamepad","Pad " + i,padSnap);
        bool full = false;
        try { KeybindProfiles.SaveProfile(limitHome,"gamepad","One too many",padSnap); } catch (InvalidOperationException e) { full = e.Message == "too_many_profiles"; }
        Need(full,"the profile count limit is enforced");
        string badHome = Directory.CreateDirectory(Path.Combine(baseDir,"bad")).FullName;
        KeybindProfiles.SaveProfile(badHome,"keyboard","Good",kbSnap);
        string storeFile = KeybindProfiles.StorePath(badHome);
        File.WriteAllText(storeFile,new string('x',KeybindProfiles.MaxBytes + 8));
        byte[] huge = File.ReadAllBytes(storeFile);
        bool oversized = false;
        try { KeybindProfiles.SaveProfile(badHome,"keyboard","Later",kbSnap); } catch (InvalidDataException) { oversized = true; }
        Need(oversized && File.ReadAllBytes(storeFile).SequenceEqual(huge) && KeybindProfiles.LoadSafe(badHome).profiles.Count == 0,"an oversized store is refused on load and save without being clobbered");
        File.WriteAllText(storeFile,"{ not json");
        bool corrupt = false;
        try { KeybindProfiles.LoadStrict(badHome); } catch (InvalidDataException) { corrupt = true; }
        Need(corrupt && KeybindProfiles.LoadSafe(badHome).profiles.Count == 0,"a corrupt store is reported strictly and read safely as empty");
        File.Delete(storeFile);
        KeybindProfiles.SaveProfile(badHome,"keyboard","Good",kbSnap);
        Need(Directory.GetFiles(Path.GetDirectoryName(storeFile)).All(f => Path.GetFileName(f) == KeybindProfiles.FileName),"atomic writes leave no temporary file behind");

        // --- conflicts: keyboard/mouse + extras + controller ---
        int keyF = Vk("F");
        string conflict = "[keys]\nA = \"F\"\nY = \"F\"\nMoveUp = \"W\"\nSprint = \"W\"\n";
        var kbConflicts = KeybindEditor.KeyboardConflicts(conflict,0);
        Need(HasConflict(kbConflicts,"A","Y") && HasConflict(kbConflicts,"MoveUp","Sprint"),"keyboard conflicts name both actions sharing a key and an extra sharing a key");
        int free = FreeKey(conflict,0);
        string resolvedAction = KeybindEditor.AssignAction(conflict,0,3,0,free);
        Need(!HasConflict(KeybindEditor.KeyboardConflicts(resolvedAction,0),"A","Y") && Pair(GameMenu.ReadContextKeys(resolvedAction,0),"Y")[0] == free && Pair(GameMenu.ReadContextKeys(resolvedAction,0),"A")[0] == keyF,
            "assigning a different key resolves the action conflict by replacing the slot");
        string resolvedExtra = KeybindEditor.AssignExtra(conflict,0,"Sprint",0,free);
        Need(!HasConflict(KeybindEditor.KeyboardConflicts(resolvedExtra,0),"MoveUp","Sprint") && GameMenu.ReadExtraKeys(resolvedExtra,0,"Sprint")[0] == free
            && Pair(GameMenu.ReadContextKeys(resolvedExtra,0),"MoveUp")[0] == Vk("W"),"assigning a different key resolves the extra conflict");
        var defaults = GameMenu.ReadContextKeys(null,0);
        int heldKey = defaults[0][0], oldY = defaults[3][0];
        string swapped = KeybindEditor.AssignAction(null,0,3,0,heldKey);
        var afterSwap = GameMenu.ReadContextKeys(swapped,0);
        Need(afterSwap[3][0] == heldKey && afterSwap[0][0] == oldY,"binding a key held by another action swaps the two keys");
        Need(!KeybindEditor.KeyboardConflicts(swapped,0).Any(c => c.Vk == heldKey),"the swap leaves no duplicate for the bound key");
        string extraSwapped = KeybindEditor.AssignExtra("[keys]\nSprint = \"G\"\n",0,"Sprint",0,defaults[4][0]);
        Need(GameMenu.ReadExtraKeys(extraSwapped,0,"Sprint")[0] == defaults[4][0] && GameMenu.ReadContextKeys(extraSwapped,0)[4][0] == Vk("G"),
            "binding an extra to a key held by an action swaps the action's key");
        string padConflict = "[pad]\nA = \"B\"\nB = \"B\"\n";
        var padConflicts = KeybindEditor.PadConflicts(padConflict,0);
        Need(padConflicts.Count == 1 && padConflicts[0].Names.Contains("A") && padConflicts[0].Names.Contains("B") && padConflicts[0].Physical == GameMenu.PadIndex("A"),
            "controller conflicts name both actions sharing a physical button");
        string padResolved = KeybindEditor.ApplyPadSelection(padConflict,0,0,0);
        Need(KeybindEditor.PadConflicts(padResolved,0).Count == 0 && GameMenu.ReadPad(padResolved,0)[0] == 0 && GameMenu.ReadPad(padResolved,0)[1] == 1,
            "choosing a different controller button resolves the duplicate by swapping into a complete mapping");
        string padSwapped = KeybindEditor.ApplyPadSelection(null,0,0,GameMenu.PadIndex("B"));
        var padMap = GameMenu.ReadPad(padSwapped,0);
        Need(padMap[1] == 0 && padMap[0] == 1 && KeybindEditor.PadConflicts(padSwapped,0).Count == 0,"choosing a used controller button swaps the two actions");
        var dpadConflicts = KeybindEditor.PadConflicts("[pad]\nDPadUp = \"Y\"\nY = \"X\"\n",0);
        Need(dpadConflicts.Count == 1 && dpadConflicts[0].Pad && dpadConflicts[0].KeyLabel == "DpadUp" && dpadConflicts[0].Physical == GameMenu.PadIndex("DPadUp")
            && dpadConflicts[0].Names.Contains("DpadUp") && dpadConflicts[0].Names.Contains("Y"),
            "controller conflicts keep action names for D-pad rows and the physical button label for display");

        // reserved / overlay keys refused
        Need(KeybindEditor.RefuseKey(0x79,OverlayKey.Insert,OverlayKey.F9) == "panel" && KeybindEditor.RefuseKey(0x78,OverlayKey.Insert,OverlayKey.F9) == "panel"
            && KeybindEditor.RefuseKey(0x7A,OverlayKey.Insert,OverlayKey.F9) == "window" && KeybindEditor.RefuseKey(0x87+1,OverlayKey.Insert,OverlayKey.F9) == "system"
            && KeybindEditor.RefuseKey(Vk("F2"),OverlayKey.Insert,Vk("F2")) == "panel" && KeybindEditor.RefuseKey(Vk("Z"),OverlayKey.Insert,OverlayKey.F9) == null,
            "panel, window, system and the current overlay cycle key are refused while free keys pass");

        // reset per device, preset apply
        string resetSource = "[keys]\nA = \"F\"\nSprint = \"G\"\nDive = \"Z\"\n\n[keys.aircraft]\nMoveUp = \"N\"\nRollLeft = \"N\"\n\n[pad]\nA = \"B\"\n\n[pad.vehicle]\nX = \"Y\"\n\n[mouse]\nsensitivity = 2\n";
        string resetKb = KeybindEditor.ResetKeyboard(resetSource);
        Need(KeybindEditor.MatchesKeyboard(resetKb,KeybindEditor.SnapshotKeyboard(null)),"reset keyboard puts every keyboard binding including extras back to defaults");
        Need(GameMenu.SectionField(resetKb,"keys","Dive") == "Z" && GameMenu.ReadPad(resetKb,0)[0] == 1 && GameMenu.ReadPad(resetKb,1)[2] == 3
            && GameMenu.SectionField(resetKb,"mouse","sensitivity") == "2","reset keyboard keeps legacy reference fields, controller maps and unrelated settings");
        string resetPad = KeybindEditor.ResetGamepad(resetSource);
        Need(KeybindEditor.MatchesGamepad(resetPad,KeybindEditor.SnapshotGamepad(null)) && KeybindEditor.MatchesKeyboard(resetPad,KeybindEditor.SnapshotKeyboard(resetSource))
            && GameMenu.SectionField(resetPad,"mouse","sensitivity") == "2","reset controller puts every controller map back to defaults and leaves keyboard bindings alone");
        string presetSource = "[keys]\nA = \"Z\"\n\n[pad]\nA = \"B\"\n\n[pad.vehicle]\nX = \"Y\"\n\n[mouse]\nsensitivity = 2\n";
        string presetApplied = ControlPresets.Apply(presetSource,0);
        Need(ControlPresets.All.Length == 1 && ControlPresets.All[0].Id == "classic" && ControlPresets.Matches(presetApplied,ControlPresets.Classic) && ControlPresets.Selected(presetApplied) == 0,
            "Indica Classic is the only preset and applies through ControlPresets");
        Need(GameMenu.ReadPad(presetApplied,0)[0] == 1 && GameMenu.ReadPad(presetApplied,1)[2] == 3 && GameMenu.SectionField(presetApplied,"mouse","sensitivity") == "2",
            "Indica Classic keeps controller maps and unrelated settings");
        Need(KeybindEditor.MatchesGamepad(presetApplied,KeybindEditor.SnapshotGamepad(presetSource)),"Indica Classic keeps every controller context unchanged");
        Need(ControlPresets.Selected(null) == 0 && KeybindProfiles.LoadStrict(home).my != null,"Indica Classic is the shown default without writing and My Keybinds stays saved");
        Need(Enumerable.Range(0,GameMenu.Contexts.Length).All(c => KeyContextChecks.Same(GameMenu.ReadContextKeys(presetApplied,c),ExpectedKeys(c)))
            && GameMenu.SectionField(presetApplied,"keys","Walk") == "LAlt"
            && GameMenu.SectionField(presetApplied,"on_foot","walk_scale") == "0.4" && GameMenu.SectionField(presetApplied,"mouse","enabled") == "true"
            && GameMenu.SectionField(presetApplied,"keys","Sprint") == null && GameMenu.SectionField(presetApplied,"on_foot","sprint_mode") == null,
            "Indica Classic writes the exact stock Action plus DpadDown/LS/RS overrides, vehicle/boat RB, Walk Left Alt, 40% walk speed and mouse enabled true without Sprint or sprint_mode");

        // locale completeness, placeholders and 9 languages
        var en = new Locale("en","en").Strings;
        var newKeys = en.Keys.Where(k => k == "section_controls" || k == "section_safety" || k == "safeLaunch" || k == "safeLaunchHint" || k.StartsWith("kb",StringComparison.Ordinal) || k.StartsWith("stock",StringComparison.Ordinal)).ToList();
        Need(newKeys.Count >= 60,"the new launcher strings are present in English (" + newKeys.Count + ")");
        foreach (string code in Locale.Codes) {
            var strings = new Locale(code,code).Strings;
            foreach (string key in newKeys) {
                string words;
                Need(strings.TryGetValue(key,out words) && !String.IsNullOrWhiteSpace(words),code + ": missing or empty " + key);
                Need(Args(words).SequenceEqual(Args(en[key])),code + ": placeholders of " + key);
                Need(!words.Contains("Coroq"),code + ": " + key + " names Coroq");
            }
        }
        Console.WriteLine("keybindEditor: per-device profiles in a confined atomic JSON store with name/count/size limits; apply keyboard or controller without touching the other device or unrelated settings; My Keybinds and the Indica Classic preset; keyboard/mouse and controller conflict detection and swap/replacement; reserved key refusal; per-device reset; " + newKeys.Count + " new strings in " + Locale.Codes.Length + " languages");
    }
    static List<string> Args(string text) {
        var found = new List<string>();
        int at = 0;
        while (at < text.Length) {
            int open = text.IndexOf('{',at);
            if (open < 0) break;
            int close = text.IndexOf('}',open);
            if (close < 0) break;
            string one = text.Substring(open,close - open + 1);
            if (one.Length > 2 && one[1] >= '0' && one[1] <= '9' && !found.Contains(one)) found.Add(one);
            at = close + 1;
        }
        found.Sort(StringComparer.Ordinal);
        return found;
    }
}

internal sealed partial class Shell {
    static bool KbPair(int[][] keys,string action,string a,string b = null) { return KeybindEditorChecks.IsPair(keys,action,a,b); }
    internal static void KeybindEditorWindowChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("keybindEditor (window): " + what); };
        string baseDir = KeybindEditorChecks.Fresh(Path.Combine(home,"keybind-ui"));
        string dir = Directory.CreateDirectory(Path.Combine(baseDir,"Roaming","Indica")).FullName;
        string overlayFile = OverlayKey.PathIn(dir), storeFile = KeybindProfiles.StorePath(dir);
        var p = new Preferences { onboarded = true, language = "en", data = Path.Combine(baseDir,"data"), cache = Path.Combine(baseDir,"cache") };
        p.mods.Add("sample.dll"); p.scriptHooks.Add(Path.Combine(dir,"sample.dll"));
        p.library.Add(new GameEntry { title = "Stand-in", path = Path.Combine(dir,"title.exe") });
        var shell = new Shell(dir,p,false) { hardware = Hardware.Sample() };
        try {
            shell.page = "settings"; shell.section = "controls"; shell.lastPageFailure = null;
            shell.LayPage(new Size(1280,800));
            need(shell.lastPageFailure == null && shell.sectionHost != null,"the controls page builds" + (shell.lastPageFailure == null ? "" : ": " + shell.lastPageFailure));
            var texts = LogicalTexts(shell.sectionHost).ToList();
            need(texts.Contains(shell.T("kbPresetsGroup")) && texts.Contains(shell.T("kbKeyboardGroup")) && texts.Contains(shell.T("kbGamepadGroup")),"the presets and both device groups are visible");
            var buttons = LogicalAll<Button>(shell.sectionHost).ToList();
            need(buttons.Any(b => NameOf(b) == shell.T("kbMyApply") && !b.IsEnabled) && texts.Contains(shell.T("kbMyNone")),"My Keybinds is shown disabled with a hint until saved");
            need(!buttons.Any(b => NameOf(b) != null && (NameOf(b).Contains(shell.M("menu.keys.preset.classic")) || NameOf(b).Contains("Indica Modern")))
                && !texts.Any(t => t.Contains("Indica Modern")),
                "the old Apply preset buttons and Indica Modern UI are gone");
            var classicStops = LogicalAll<RadioButton>(shell.sectionHost).Where(r => Convert.ToString(r.Content) == shell.M("menu.keys.preset.classic")).ToList();
            need(classicStops.Count == 1 && !String.IsNullOrEmpty(classicStops[0].GroupName) && classicStops[0].IsChecked == true
                && LogicalAll<RadioButton>(shell.sectionHost).Count(r => r.GroupName == classicStops[0].GroupName) == 1,
                "the native Control preset segmented slider has a single Indica Classic stop, selected by default");
            need(texts.Contains(shell.T("kbPresetSlider")) && texts.Contains(shell.T("kbPresetSliderHint")),"the Control preset slider row and hint are visible");
            var initialCombos = LogicalAll<ComboBox>(shell.sectionHost).ToList();
            need(initialCombos.Count >= 2,"context and controller choice controls are visible");
            need(!initialCombos.Any(c => c.Items.Cast<object>().Any(item => Convert.ToString(item is ComboBoxItem ? ((ComboBoxItem)item).Content : item) == shell.M("menu.keys.layout.action")))
                && !texts.Contains(shell.M("menu.keys.layout.action")) && !texts.Any(t => t == "Keyboard layout"),
                "the editor has no legacy Keyboard layout / Classic / Action game dropdown");
            need(!File.Exists(overlayFile) && !File.Exists(storeFile) && SettingsBackup.List(dir).Count == 0,"opening the fresh editor writes neither overlay.toml, profile store nor a backup");
            var myButton = buttons.FirstOrDefault(b => NameOf(b) == shell.T("kbMyApply"));
            if (!myButton.IsEnabled) myButton.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
            need(!File.Exists(overlayFile),"an unavailable My Keybinds action writes nothing");

            // keyboard capture writes with an automatic backup, clears, refuses reserved keys and cancels
            shell.KbBeginCapture(0,0);
            need(shell.KbCapturing && shell.bindAction < 0,"the editor capture does not alter the F10 binding state");
            shell.KbCaptureKeyForTests(Key.Z);
            need(!shell.KbCapturing && File.Exists(overlayFile) && GameMenu.ReadContextKeys(File.ReadAllText(overlayFile),0)[0][0] == KeybindEditorChecks.Vk("Z"),"capturing a key writes the slot to the shared overlay.toml");
            need(SettingsBackup.List(dir).Any(i => i.Reason == "keys" && i.Valid),"a keys backup is written before the first editor write");
            shell.KbBeginCapture(0,0); shell.KbCaptureKeyForTests(Key.Delete);
            need(GameMenu.ReadContextKeys(File.ReadAllText(overlayFile),0)[0][0] == 0,"Delete clears the captured slot");
            string beforeReserved = File.ReadAllText(overlayFile);
            shell.KbBeginCapture(0,0); shell.KbCaptureKeyForTests(Key.F10);
            need(shell.KbCapturing && shell.kbCaptureNote == shell.T("bindRefused_panel") && File.ReadAllText(overlayFile) == beforeReserved,"F10 is refused and keeps the capture waiting");
            shell.KbCaptureKeyForTests(Key.Escape);
            need(!shell.KbCapturing && shell.kbCaptureNote == null && File.ReadAllText(overlayFile) == beforeReserved,"Escape cancels without writing");
            shell.KbBeginCapture(1,1); shell.KbCaptureMouse(0x0E);
            need(GameMenu.ReadContextKeys(File.ReadAllText(overlayFile),0)[1][1] == 0x0E,"a mouse wheel binds as a key slot");
            shell.KbBeginCapture(1,1); shell.KbCaptureMouse(0x02);
            need(GameMenu.ReadContextKeys(File.ReadAllText(overlayFile),0)[1][1] == 0x02,"a mouse side button binds as a key slot");

            // per-device profile save/apply/delete through the visible editor
            shell.KbSaveProfile(KeybindProfiles.Keyboard,"Aim Setup");
            shell.KbSaveProfile(KeybindProfiles.Gamepad,"Pad Setup");
            var store = KeybindProfiles.LoadStrict(dir);
            need(store.profiles.Count == 2 && File.Exists(storeFile),"the editor saves keyboard and controller profiles");
            shell.LayPage(new Size(1280,800));
            need(LogicalTexts(shell.sectionHost).Contains("Aim Setup") && LogicalTexts(shell.sectionHost).Contains("Pad Setup"),"saved profile names are visible");
            string padBefore = GameMenu.ReadPad(File.ReadAllText(overlayFile),0).Aggregate("",(s,v) => s + v + ",");
            string keyboardBefore = GameMenu.ReadContextKeys(File.ReadAllText(overlayFile),0).SelectMany(x => x).Aggregate("",(s,v) => s + v + ",");
            var padProfile = KeybindProfiles.Find(store,KeybindProfiles.Gamepad,store.profiles.First(x => x.name == "Pad Setup").id);
            shell.KbApplyProfile(KeybindProfiles.Gamepad,padProfile.id);
            need(GameMenu.ReadContextKeys(File.ReadAllText(overlayFile),0).SelectMany(x => x).Aggregate("",(s,v) => s + v + ",") == keyboardBefore,
                "applying a controller profile from the editor leaves keyboard bindings untouched");
            var kbProfile = KeybindProfiles.Find(store,KeybindProfiles.Keyboard,store.profiles.First(x => x.name == "Aim Setup").id);
            shell.KbApplyProfile(KeybindProfiles.Keyboard,kbProfile.id);
            need(GameMenu.ReadPad(File.ReadAllText(overlayFile),0).Aggregate("",(s,v) => s + v + ",") == padBefore,
                "applying a keyboard profile from the editor leaves controller bindings untouched");
            shell.KbApplyPreset(0);
            need(ControlPresets.Selected(File.ReadAllText(overlayFile)) == 0 && ControlPresets.All.Length == 1,"KbApplyPreset(0) writes Indica Classic (the only preset)");
            shell.KbSaveMy();
            need(KeybindProfiles.LoadStrict(dir).my != null && KeybindProfiles.LoadStrict(dir).profiles.Count == 2,"Save current as My Keybinds stores the layout without changing saved profiles");
            shell.KbWrite(text => KeybindEditor.AssignAction(text,1,0,0,KeybindEditorChecks.Vk("N")));
            shell.KbApplyMy();
            need(KeybindEditor.MatchesFull(File.ReadAllText(overlayFile),KeybindProfiles.LoadStrict(dir).my) && KeybindProfiles.LoadStrict(dir).profiles.Count == 2,
                "Apply My Keybinds restores the saved layout without changing the profile store");
            shell.kbPickKb = kbProfile.id;
            shell.KbAskDelete(KeybindProfiles.Keyboard,kbProfile.id);
            var shade = shell.overlay.Children.OfType<Grid>().LastOrDefault();
            need(shade != null && LogicalAll<Button>(shade).Any(b => NameOf(b) == shell.T("kbProfileDeleteDo")),"Delete asks for confirmation");
            LogicalAll<Button>(shade).First(b => NameOf(b) == shell.T("kbProfileDeleteDo")).RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
            need(!KeybindProfiles.LoadStrict(dir).profiles.Any(x => x.id == kbProfile.id) && KeybindProfiles.LoadStrict(dir).profiles.Count == 1,"confirming Delete removes only that profile");
            shell.KbAskReset(KeybindProfiles.Keyboard);
            shade = shell.overlay.Children.OfType<Grid>().LastOrDefault();
            need(shade != null,"Reset asks for confirmation");
            LogicalAll<Button>(shade).First(b => NameOf(b) == shell.T("cancel")).RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
            need(KeybindEditor.MatchesFull(File.ReadAllText(overlayFile),KeybindProfiles.LoadStrict(dir).my),"Cancel on Reset changes nothing");
            shell.KbAskReset(KeybindProfiles.Keyboard);
            shade = shell.overlay.Children.OfType<Grid>().LastOrDefault();
            LogicalAll<Button>(shade).First(b => NameOf(b) == shell.T("kbResetDo")).RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
            string reset = File.ReadAllText(overlayFile);
            need(KeybindEditor.MatchesKeyboard(reset,KeybindEditor.SnapshotKeyboard(null)) && KeybindProfiles.LoadStrict(dir).profiles.Count == 1,"confirming Reset resets keyboard bindings and keeps saved profiles");

            // single-stop Indica Classic preset writes the stock Action bindings, Walk Left Alt and 40% walk speed and refreshes visible Walk/current rows
            string customOverlay = "[keys]\nA = \"Z\"\n\n[mouse]\nenabled = false\n";
            shell.KbWrite(text => customOverlay);
            shell.kbContext = 0; shell.kbPadContext = 0;
            shell.RefreshSection(); shell.LayPage(new Size(1280,800));
            need(GameMenu.LayoutOf(GameMenu.ReadKeys(File.ReadAllText(overlayFile))) == -1,"the test overlay is a custom layout");
            Func<string,List<string>> rowTexts = label => {
                var caption = LogicalAll<TextBlock>(shell.sectionHost).FirstOrDefault(t => t.Text == label);
                if (caption == null) return new List<string>();
                DependencyObject host = System.Windows.Media.VisualTreeHelper.GetParent(caption);
                host = host == null ? null : System.Windows.Media.VisualTreeHelper.GetParent(host);
                return host == null ? new List<string>() : LogicalTexts(host).ToList();
            };
            Func<string,int,Button> slotButton = (label,slot) => {
                string prefix = label + ", " + slot.ToString(shell.locale.Culture) + ",";
                return LogicalAll<Button>(shell.sectionHost).FirstOrDefault(b => NameOf(b) != null && NameOf(b).StartsWith(prefix,StringComparison.Ordinal));
            };
            need(rowTexts(shell.T("kbPresetCurrent")).Contains(shell.M("menu.keys.preset.custom")),"the current layout row shows Custom for a custom overlay");
            string sliderHint = shell.T("kbPresetSliderHint");
            need(sliderHint.Contains("Action") && sliderHint.Contains("Left Alt") && sliderHint.Contains("40%") && sliderHint.Contains("Custom")
                && sliderHint.Contains("CapsLock") && sliderHint.Contains("Mouse1") && sliderHint.Contains("Q") && sliderHint.Contains("Z")
                && !sliderHint.ToLowerInvariant().Contains("modern") && !sliderHint.ToLowerInvariant().Contains("sprint_mode")
                && !sliderHint.ToLowerInvariant().Contains("holda") && !sliderHint.ToLowerInvariant().Contains("tap")
                && !sliderHint.ToLowerInvariant().Contains("click left stick") && !sliderHint.ToLowerInvariant().Contains("hold left stick"),
                "the Control preset slider hint states stock Action bindings with CapsLock LS/RS, D-pad Down Z, vehicle/boat RB Mouse1/Q, Walk Left Alt at 40% and Custom");
            Func<string,RadioButton> presetStop = target => LogicalAll<RadioButton>(shell.sectionHost).FirstOrDefault(r => Convert.ToString(r.Content) == target);
            var customClassicStop = presetStop(shell.M("menu.keys.preset.classic"));
            need(customClassicStop != null && customClassicStop.IsEnabled && customClassicStop.IsChecked != true
                && LogicalAll<RadioButton>(shell.sectionHost).Count(r => r.GroupName == customClassicStop.GroupName) == 1
                && rowTexts(shell.T("kbPresetSlider")).Contains(shell.M("menu.keys.preset.custom")),
                "the single-stop Control preset slider shows Custom (stop not selected) for a custom overlay");
            string walkLabel = shell.T("kbKeyRow",shell.M("bind.Walk").TrimEnd('.','。'));
            string leftAlt = GameMenu.KeyLabel(shell.locale.Code,KeybindEditorChecks.Vk("LAlt"));
            var classicBackups = new HashSet<string>(SettingsBackup.List(dir).Where(i => i.Reason == "keys" && i.Valid).Select(i => i.File));
            customClassicStop.IsChecked = true;
            shell.LayPage(new Size(1280,800));
            string afterClassic = File.ReadAllText(overlayFile);
            var classicFoot = GameMenu.ReadContextKeys(afterClassic,0);
            var classicConflicts = KeybindEditor.KeyboardConflicts(afterClassic,0);
            need(KbPair(classicFoot,"A","Enter","Space") && KbPair(classicFoot,"B","Backspace","LCtrl") && KbPair(classicFoot,"X","R")
                && KbPair(classicFoot,"Y","F") && KbPair(classicFoot,"LS","LShift","CapsLock") && KbPair(classicFoot,"RS","C","CapsLock")
                && KbPair(classicFoot,"DpadDown","Down","Z")
                && GameMenu.SectionField(afterClassic,"keys","Walk") == "LAlt" && GameMenu.ReadExtraKeys(afterClassic,0,"Walk")[0] == KeybindEditorChecks.Vk("LAlt") && GameMenu.ReadExtraKeys(afterClassic,0,"Walk")[1] == 0
                && GameMenu.SectionField(afterClassic,"on_foot","walk_scale") == "0.4"
                && GameMenu.SectionField(afterClassic,"keys","Sprint") == null && GameMenu.SectionField(afterClassic,"on_foot","sprint_mode") == null
                && GameMenu.SectionField(afterClassic,"mouse","enabled") == "true" && GameMenu.SectionField(afterClassic,"mouse","vehicle_camera") == null
                && ControlPresets.Selected(afterClassic) == 0
                && Enumerable.Range(0,GameMenu.Contexts.Length).All(c => KeyContextChecks.Same(GameMenu.ReadContextKeys(afterClassic,c),KeybindEditorChecks.ExpectedKeys(c)))
                && classicConflicts.Count == 1 && classicConflicts[0].Vk == KeybindEditorChecks.Vk("CapsLock") && classicConflicts[0].Names.Contains("LS") && classicConflicts[0].Names.Contains("RS")
                && KeybindEditorChecks.StockContextConflictsOnly(afterClassic),
                "Apply Indica Classic writes A Enter/Space, B Backspace/LCtrl, X R, LS LShift/CapsLock, RS C/CapsLock, DpadDown Down/Z, vehicle/boat RB Mouse1/Q, Walk Left Alt, 40% walk speed, mouse.enabled=true, no Sprint/sprint_mode; only LS/RS CapsLock chord conflict on foot plus stock context overlaps");
            need(SettingsBackup.List(dir).Any(i => i.Reason == "keys" && i.Valid && !classicBackups.Contains(i.File)),"applying Indica Classic takes a new keys backup first");
            var walkAfterClassic = slotButton(walkLabel,1);
            need(walkAfterClassic != null && NameOf(walkAfterClassic) == walkLabel + ", 1, " + leftAlt,
                "the visible Walk row refreshes to Left Alt after Apply Indica Classic (" + (walkAfterClassic == null ? "missing" : NameOf(walkAfterClassic)) + ")");
            need(rowTexts(shell.T("kbPresetCurrent")).Contains(shell.M("menu.keys.preset.classic")),"the current layout row shows Indica Classic after applying it");
            var appliedClassicStop = presetStop(shell.M("menu.keys.preset.classic"));
            need(appliedClassicStop != null && appliedClassicStop.IsChecked == true && LogicalAll<RadioButton>(shell.sectionHost).Count(r => r.GroupName == appliedClassicStop.GroupName) == 1,
                "the single-stop Control preset slider selects Indica Classic after applying it");

            // duplicate controller bindings including D-pad: localized physical button label + inline warnings on D-pad/Y rows
            var dupPad = GameMenu.OwnPad();
            dupPad[GameMenu.PadIndex("DPadUp")] = GameMenu.PadIndex("Y");
            dupPad[GameMenu.PadIndex("Y")] = GameMenu.PadIndex("X");
            shell.kbPadContext = 0;
            shell.KbWrite(text => GameMenu.WithPad(text,dupPad,0));
            shell.RefreshSection(); shell.LayPage(new Size(1280,800));
            var padConflicts = KeybindEditor.PadConflicts(File.ReadAllText(overlayFile),0);
            need(padConflicts.Count == 1 && padConflicts[0].Pad && padConflicts[0].Names.Contains("DpadUp") && padConflicts[0].Names.Contains("Y"),
                "the controller overlay has a D-pad conflict using action names");
            string dpadName = shell.M("bind.DpadUp"), yName = shell.M("bind.Y");
            string expectedSummary = shell.T("kbConflictLine",dpadName,String.Join(", ",padConflicts[0].Names.Select(n => shell.M("bind." + n))));
            var padTexts = LogicalTexts(shell.sectionHost).ToList();
            need(padTexts.Contains(expectedSummary),"the controller conflict summary shows the localized physical button label (" + expectedSummary + ")");
            need(padTexts.Contains(shell.T("kbPadConflictWarn",yName)) && padTexts.Contains(shell.T("kbPadConflictWarn",dpadName)),
                "inline warnings on the D-pad and Y action rows name the conflicting actions");
        } finally { shell.Close(); }

        // P0: with a real library game selected, editor writes the title overlay (games/<TitleKey>) and never the root overlay
        string selectedBase = Path.Combine(baseDir,"selected-game");
        string selectedDir = Directory.CreateDirectory(Path.Combine(selectedBase,"Roaming","Indica")).FullName;
        var selectedPrefs = new Preferences { onboarded = true, language = "en", data = Path.Combine(selectedBase,"data"), cache = Path.Combine(selectedBase,"cache") };
        var selectedGame = new GameEntry { title = "Selected", path = Path.Combine(selectedBase,"title.exe") };
        selectedPrefs.library.Add(selectedGame);
        string selectedTitleHome = LaunchDefaults.TitleFolder(selectedDir,selectedGame);
        string rootOverlay = OverlayKey.PathIn(selectedDir), titleOverlay = OverlayKey.PathIn(selectedTitleHome);
        need(titleOverlay != rootOverlay && selectedTitleHome.StartsWith(Path.Combine(selectedDir,"games") + "\\",StringComparison.OrdinalIgnoreCase),
            "the selected game's title settings folder differs from the root home");
        string rootSeed = "[keys]\nA = \"Z\"\n\n[mouse]\nenabled = false\n";
        Directory.CreateDirectory(selectedDir);
        File.WriteAllText(rootOverlay,rootSeed);
        string rootBefore = File.ReadAllText(rootOverlay);
        var selectedShell = new Shell(selectedDir,selectedPrefs,false) { hardware = Hardware.Sample() };
        try {
            selectedShell.current = selectedGame; selectedShell.page = "settings"; selectedShell.section = "controls"; selectedShell.lastPageFailure = null;
            selectedShell.LayPage(new Size(1280,800));
            need(selectedShell.lastPageFailure == null && selectedShell.sectionHost != null,"the controls page builds with a library game selected" + (selectedShell.lastPageFailure == null ? "" : ": " + selectedShell.lastPageFailure));
            need(File.ReadAllText(rootOverlay) == rootBefore,"opening the editor with a selected game leaves the root overlay untouched");
            need(!LogicalAll<Button>(selectedShell.sectionHost).Any(b => NameOf(b) != null && NameOf(b).Contains(selectedShell.M("menu.keys.preset.classic")))
                && !LogicalTexts(selectedShell.sectionHost).Any(t => t.Contains("Indica Modern")),
                "the old Apply preset buttons and Indica Modern UI are gone with a selected game");
            Func<string,RadioButton> selectedStop = target => LogicalAll<RadioButton>(selectedShell.sectionHost).FirstOrDefault(r => Convert.ToString(r.Content) == target);
            var selectedClassicStop = selectedStop(selectedShell.M("menu.keys.preset.classic"));
            need(selectedClassicStop != null && selectedClassicStop.IsChecked != true
                && LogicalAll<RadioButton>(selectedShell.sectionHost).Count(r => r.GroupName == selectedClassicStop.GroupName) == 1,
                "the single-stop Control preset slider shows Custom for the copied custom title overlay");
            selectedClassicStop.IsChecked = true;
            selectedShell.LayPage(new Size(1280,800));
            need(File.Exists(titleOverlay),"Apply Indica Classic with a selected game creates the title overlay");
            string titleClassic = File.ReadAllText(titleOverlay);
            var titleClassicFoot = GameMenu.ReadContextKeys(titleClassic,0);
            var titleConflicts = KeybindEditor.KeyboardConflicts(titleClassic,0);
            need(KbPair(titleClassicFoot,"A","Enter","Space") && KbPair(titleClassicFoot,"B","Backspace","LCtrl") && KbPair(titleClassicFoot,"X","R")
                && KbPair(titleClassicFoot,"Y","F") && KbPair(titleClassicFoot,"LS","LShift","CapsLock") && KbPair(titleClassicFoot,"RS","C","CapsLock")
                && KbPair(titleClassicFoot,"DpadDown","Down","Z")
                && GameMenu.SectionField(titleClassic,"keys","Walk") == "LAlt" && GameMenu.ReadExtraKeys(titleClassic,0,"Walk")[0] == KeybindEditorChecks.Vk("LAlt") && GameMenu.ReadExtraKeys(titleClassic,0,"Walk")[1] == 0
                && GameMenu.SectionField(titleClassic,"on_foot","walk_scale") == "0.4"
                && GameMenu.SectionField(titleClassic,"keys","Sprint") == null && GameMenu.SectionField(titleClassic,"on_foot","sprint_mode") == null
                && GameMenu.SectionField(titleClassic,"mouse","enabled") == "true"
                && ControlPresets.Selected(titleClassic) == 0
                && Enumerable.Range(0,GameMenu.Contexts.Length).All(c => KeyContextChecks.Same(GameMenu.ReadContextKeys(titleClassic,c),KeybindEditorChecks.ExpectedKeys(c)))
                && titleConflicts.Count == 1 && titleConflicts[0].Vk == KeybindEditorChecks.Vk("CapsLock") && titleConflicts[0].Names.Contains("LS") && titleConflicts[0].Names.Contains("RS")
                && KeybindEditorChecks.StockContextConflictsOnly(titleClassic),
                "Apply Indica Classic writes the exact Classic maps (DpadDown Down/Z, LS LShift/CapsLock, RS C/CapsLock, vehicle/boat RB Mouse1/Q), Walk Left Alt, 40% walk speed and mouse.enabled=true to the selected game's title overlay without Sprint or sprint_mode; only LS/RS CapsLock chord conflict on foot plus stock context overlaps");
            need(File.ReadAllText(rootOverlay) == rootBefore,"Apply Indica Classic with a selected game leaves the root overlay untouched");
            string prepSettings = LaunchPrep.SettingsPath(selectedTitleHome);
            need(prepSettings == titleOverlay && prepSettings == OverlayKey.PathIn(selectedTitleHome) && Path.GetDirectoryName(GraphicsSettings.PathIn(selectedTitleHome)) == selectedTitleHome,
                "launch-prep COROQ_SETTINGS resolves to the title overlay (" + prepSettings + ")");
            need(File.ReadAllText(prepSettings) == titleClassic && GameMenu.SectionField(File.ReadAllText(prepSettings),"keys","Walk") == "LAlt",
                "the launch-prep settings file contains the applied stock keys, Walk and walk_scale");
            selectedShell.KbBeginCapture(0,0); selectedShell.KbCaptureKeyForTests(Key.Z);
            need(GameMenu.ReadContextKeys(File.ReadAllText(titleOverlay),0)[0][0] == KeybindEditorChecks.Vk("Z") && File.ReadAllText(rootOverlay) == rootBefore,
                "editing a key with a selected game writes the title overlay and leaves the root overlay untouched");
            selectedShell.KbSaveProfile(KeybindProfiles.Keyboard,"Selected Profile");
            string selectedStore = KeybindProfiles.StorePath(selectedDir);
            need(File.Exists(selectedStore) && !File.Exists(KeybindProfiles.StorePath(selectedTitleHome)),"the keybind profile store stays under the root home (%APPDATA%\\Indica\\keybinds)");
            string profileId = KeybindProfiles.LoadStrict(selectedDir).profiles.Single(x => x.name == "Selected Profile").id;
            string snapshotTitle = File.ReadAllText(titleOverlay);
            need(GameMenu.ReadContextKeys(snapshotTitle,0)[0][0] == KeybindEditorChecks.Vk("Z"),"the saved profile captures the title overlay's current key");
            selectedShell.KbBeginCapture(0,0); selectedShell.KbCaptureKeyForTests(Key.C);
            need(GameMenu.ReadContextKeys(File.ReadAllText(titleOverlay),0)[0][0] == KeybindEditorChecks.Vk("C") && File.ReadAllText(rootOverlay) == rootBefore,
                "a second edit with a selected game again writes only the title overlay");
            selectedShell.KbApplyProfile(KeybindProfiles.Keyboard,profileId);
            string afterApply = File.ReadAllText(titleOverlay);
            var savedProfile = KeybindProfiles.LoadStrict(selectedDir).profiles.Single(x => x.name == "Selected Profile");
            need(GameMenu.ReadContextKeys(afterApply,0)[0][0] == KeybindEditorChecks.Vk("Z") && KeybindEditor.MatchesKeyboard(afterApply,savedProfile.data)
                && GameMenu.SectionField(afterApply,"on_foot","sprint_mode") == null && File.ReadAllText(rootOverlay) == rootBefore,
                "applying a keyboard profile with a selected game writes the title overlay only, leaves unrelated settings and the root overlay untouched");
            selectedShell.KbAskReset(KeybindProfiles.Keyboard);
            var resetShade = selectedShell.overlay.Children.OfType<Grid>().LastOrDefault();
            need(resetShade != null,"Reset with a selected game asks for confirmation");
            LogicalAll<Button>(resetShade).First(b => NameOf(b) == selectedShell.T("kbResetDo")).RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
            selectedShell.LayPage(new Size(1280,800));
            need(KeybindEditor.MatchesKeyboard(File.ReadAllText(titleOverlay),KeybindEditor.SnapshotKeyboard(null)) && File.ReadAllText(rootOverlay) == rootBefore,
                "resetting keyboard defaults with a selected game writes the title overlay and leaves the root overlay untouched");
            string titleBeforeClear = File.ReadAllText(titleOverlay);
            selectedShell.current = null; selectedShell.page = "settings"; selectedShell.section = "controls"; selectedShell.RefreshSection(); selectedShell.LayPage(new Size(1280,800));
            var rootClassicStop = selectedStop(selectedShell.M("menu.keys.preset.classic"));
            need(rootClassicStop != null && rootClassicStop.IsChecked != true,"the root custom overlay starts as Custom in the slider");
            rootClassicStop.IsChecked = true;
            selectedShell.LayPage(new Size(1280,800));
            need(ControlPresets.Selected(File.ReadAllText(rootOverlay)) == 0 && GameMenu.SectionField(File.ReadAllText(rootOverlay),"keys","Walk") == "LAlt",
                "with no game selected the editor still writes the root/home overlay");
            need(File.ReadAllText(titleOverlay) == titleBeforeClear,"with no game selected the editor leaves the title overlay untouched");
        } finally { selectedShell.Close(); }

        // TrueKeys and KeysHeld lock coverage in the new editor
        var lockPrefs = new Preferences { onboarded = true, language = "en", data = Path.Combine(baseDir,"lock-data"), cache = Path.Combine(baseDir,"lock-cache") };
        var lockGame = new GameEntry { title = "Locked", path = Path.Combine(baseDir,"title.exe") };
        lockPrefs.library.Add(lockGame);
        string lockDir = Directory.CreateDirectory(Path.Combine(baseDir,"lock","Roaming","Indica")).FullName;
        var lockShell = new Shell(lockDir,lockPrefs,false) { hardware = Hardware.Sample() };
        string forcedWas = Environment.GetEnvironmentVariable("COROQ_KEY_BINDINGS");
        try {
            lockShell.current = lockGame; lockShell.page = "settings"; lockShell.section = "controls";
            TrueKeys.ForTests = new TrueKeys { Version = "0.6.2", LoaderKept = true };
            lockShell.lastPageFailure = null; lockShell.LayPage(new Size(1280,800));
            need(lockShell.lastPageFailure == null && lockShell.KbTrueKeysLock() == lockShell.M("menu.sw.truekeys.has_it"),"active TrueKeys locks the launcher keybind editor");
            string aLabel = lockShell.T("kbKeyRow",lockShell.M("bind.A").TrimEnd('.','。'));
            var lockedButtons = LogicalAll<Button>(lockShell.sectionHost).Where(b => NameOf(b) != null).ToList();
            need(lockedButtons.Any(b => NameOf(b).StartsWith(aLabel + ",",StringComparison.Ordinal) && !b.IsEnabled),"TrueKeys disables the keyboard binding slot buttons");
            Func<string,RadioButton> lockStop = target => LogicalAll<RadioButton>(lockShell.sectionHost).FirstOrDefault(r => Convert.ToString(r.Content) == target);
            var lockClassic = lockStop(lockShell.M("menu.keys.preset.classic"));
            need(lockClassic != null && !lockClassic.IsEnabled && LogicalAll<RadioButton>(lockShell.sectionHost).Count(r => r.GroupName == lockClassic.GroupName) == 1,
                "TrueKeys disables the single-stop Control preset slider");
            string lockOverlay = OverlayKey.PathIn(lockDir);
            lockShell.KbBeginCapture(0,0); lockShell.KbCaptureKeyForTests(Key.Z);
            need(!File.Exists(lockOverlay) && lockShell.kbCaptureNote == lockShell.M("menu.sw.truekeys.has_it"),"TrueKeys refuses capture without writing");
            lockShell.KbCancelCapture();
            TrueKeys.ForTests = null;
            Environment.SetEnvironmentVariable("COROQ_KEY_BINDINGS","0");
            lockShell.lastPageFailure = null; lockShell.LayPage(new Size(1280,800));
            need(lockShell.KeysHeld != null && lockShell.KbTrueKeysLock() == null,"COROQ_KEY_BINDINGS=0 activates the forced keyboard lock");
            lockedButtons = LogicalAll<Button>(lockShell.sectionHost).Where(b => NameOf(b) != null).ToList();
            need(lockedButtons.Any(b => NameOf(b).StartsWith(aLabel + ",",StringComparison.Ordinal) && !b.IsEnabled),"the forced keyboard lock disables the binding slot buttons");
            lockClassic = lockStop(lockShell.M("menu.keys.preset.classic"));
            need(lockClassic != null && !lockClassic.IsEnabled && LogicalAll<RadioButton>(lockShell.sectionHost).Count(r => r.GroupName == lockClassic.GroupName) == 1,
                "the forced keyboard lock disables the single-stop Control preset slider");
            lockShell.KbBeginCapture(0,0); lockShell.KbCaptureKeyForTests(Key.Z);
            need(!File.Exists(lockOverlay) && lockShell.kbCaptureNote == lockShell.KeysHeld,"the forced keyboard lock refuses capture without writing");
            lockShell.KbCancelCapture();
        } finally {
            TrueKeys.ForTests = null;
            Environment.SetEnvironmentVariable("COROQ_KEY_BINDINGS",forcedWas);
            lockShell.Close();
        }

        // controls + safety render headlessly in every launcher language
        string labels = Directory.CreateDirectory(Path.Combine(baseDir,"demo")).FullName;
        foreach (string code in Locale.Codes) {
            var p2 = new Preferences { onboarded = true, language = code };
            var demo = new Shell(labels,p2,true);
            try {
                foreach (string section in new[]{"controls","safety"}) {
                    var panel = new StackPanel();
                    demo.lastPageFailure = null; demo.searchRows = new List<SearchRow>();
                    demo.BuildSection(section,panel);
                    need(demo.lastPageFailure == null && panel.Children.Count > 0 && demo.searchRows.Count > 0,code + ": " + section + " renders with rows" + (demo.lastPageFailure == null ? "" : ": " + demo.lastPageFailure));
                }
            } finally { demo.Close(); }
        }
        Console.WriteLine("keybindEditor (window): the dedicated Controls page shows presets and both device groups, My Keybinds disabled with a hint on a fresh install, capture/clear/mouse/reserved keys, profile save/apply/delete and My Keybinds with confirmation, no overlay.toml or backup on view, and both new sections render in " + Locale.Codes.Length + " languages");
    }
}
}
