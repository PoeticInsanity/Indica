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
    static int[] Pair(int[][] table,string action) { return table[Array.IndexOf(GameMenu.Actions,action)]; }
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
        Need(ControlPresets.All.Length >= 1 && ControlPresets.Find(0) == ControlPresets.Default && ControlPresets.Matches(presetApplied,ControlPresets.Default)
            && ControlPresets.Selected(presetApplied) == 0 && ControlPresets.SelectedId(presetApplied) == ControlPresets.Default.Id,
            "preset index 0 (Indica) is the default and applies through ControlPresets");
        Need(GameMenu.ReadPad(presetApplied,0)[0] == 1 && GameMenu.ReadPad(presetApplied,1)[2] == 3 && GameMenu.SectionField(presetApplied,"mouse","sensitivity") == "2",
            "preset index 0 keeps controller maps and unrelated settings");
        Need(KeybindEditor.MatchesGamepad(presetApplied,KeybindEditor.SnapshotGamepad(presetSource)),"preset index 0 keeps every controller context unchanged");
        Need(ControlPresets.Selected(null) == 0 && ControlPresets.Selected("") == 0 && KeybindProfiles.LoadStrict(home).my != null,
            "a fresh/absent overlay shows Indica without writing and My Keybinds stays saved");
        Need(GameMenu.SectionField(presetApplied,"keys","Sprint") == null && GameMenu.SectionField(presetApplied,"on_foot","sprint_mode") == null,
            "preset index 0 removes legacy Sprint extras without adding sprint_mode");
        if (ControlPresets.All.Length > 1) {
            string modern = ControlPresets.Apply(presetSource,1);
            Need(ControlPresets.Selected(modern) == 1 && ControlPresets.SelectedId(modern) == ControlPresets.Find(1).Id
                && GameMenu.ReadPad(modern,0)[0] == 1 && GameMenu.SectionField(modern,"mouse","sensitivity") == "2",
                "preset index 1 (Modern) applies through ControlPresets and keeps controller maps/unrelated settings");
            Need(KeyContextChecks.Same(GameMenu.ReadContextKeys(modern,0),GameMenu.StockContextDefaults(0))
                && GameMenu.SectionField(modern,"keys","Sprint") == null && GameMenu.SectionField(modern,"on_foot","sprint_mode") == null,
                "Modern is the unmodified stock keyboard/mouse layout with no legacy extras or sprint_mode");
        }

        // locale completeness, placeholders and 9 languages (kept UI strings only; removed Controls page strings are not required)
        var en = new Locale("en","en").Strings;
        var newKeys = en.Keys.Where(k => k == "section_safety" || k == "safeLaunch" || k == "safeLaunchHint" || k.StartsWith("stock",StringComparison.Ordinal)).ToList();
        Need(newKeys.Count >= 4,"the remaining added launcher strings are present in English (" + newKeys.Count + ")");
        foreach (string code in Locale.Codes) {
            var strings = new Locale(code,code).Strings;
            foreach (string key in newKeys) {
                string words;
                Need(strings.TryGetValue(key,out words) && !String.IsNullOrWhiteSpace(words),code + ": missing or empty " + key);
                Need(Args(words).SequenceEqual(Args(en[key])),code + ": placeholders of " + key);
                Need(!words.Contains("Coroq"),code + ": " + key + " names Coroq");
            }
        }
        Console.WriteLine("keybindEditor: per-device profiles in a confined atomic JSON store with name/count/size limits; apply keyboard or controller without touching the other device or unrelated settings; My Keybinds; keyboard/mouse and controller conflict detection and swap/replacement; reserved key refusal; per-device reset; " + newKeys.Count + " remaining added strings in " + Locale.Codes.Length + " languages");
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
    internal static void KeybindEditorWindowChecks(string home) {
        UiContext();
        bool still = Motion.Still;
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("keybindEditor (window): " + what); };
        Func<ShownRow,string> shownChoice = row => {
            var options = LogicalAll<RadioButton>(row.Control).ToList();
            if (options.Count > 0) {
                var on = options.FirstOrDefault(o => o.IsChecked == true);
                return on == null ? null : Convert.ToString(on.Content is TextBlock ? ((TextBlock)on.Content).Text : on.Content);
            }
            var box = row.Control as ComboBox;
            if (box != null && box.SelectedIndex >= 0) return Convert.ToString(((ComboBoxItem)box.Items[box.SelectedIndex]).Content);
            var step = row.Control as StepControl;
            if (step != null && step.Labels != null && step.At >= 0 && step.At < step.Labels.Length) return step.Labels[step.At];
            return null;
        };
        try {
            // The added global Settings > Controls page is gone in every language; the stock Game settings > Controls page carries the only preset selector.
            foreach (string code in Locale.Codes) {
                var shell = SettingsWindow(home,code);
                try {
                    need(!shell.Sections().Contains("controls"),code + ": no added global Settings > Controls page (" + String.Join(",",shell.Sections()) + ")");
                    var rows = shell.RowsShown("controls");
                    need(rows.Contains("keys.layout") && !rows.Contains("keys.preset") && rows.IndexOf("keys.layout") < rows.IndexOf("keys.context"),
                        code + ": stock Game settings > Controls keeps keys.layout above the keys and has no keys.preset (" + String.Join(" | ",rows.Take(8)) + ")");
                    var row = shell.RowDrawn("keys.layout");
                    need(row != null && row.Now.Kind == RowKind.Segment && row.Now.Label == shell.M("menu.keys.layout")
                        && row.Now.Labels.Length == 2 && row.Now.Labels[0] == shell.M("menu.keys.layout.classic") && row.Now.Labels[1] == shell.M("menu.keys.layout.action")
                        && row.Now.At == 0 && row.Now.Value == shell.M("menu.keys.layout.classic") && row.Now.Other == shell.M("menu.keys.layout.custom") && row.Now.Rest == 0,
                        code + ": keys.layout is a two-stop Indica/Modern segment with Custom else and Indica selected on a fresh profile (" + row.Now.At + ")");
                    need(row.Now.Help == shell.M("menu.keys.layout.help") && GameMenu.Text(code,"menu.keys.layout.classic") == "Indica"
                        && !String.IsNullOrWhiteSpace(GameMenu.Text(code,"menu.keys.layout.action")) && !String.IsNullOrWhiteSpace(GameMenu.Text(code,"menu.keys.layout.help"))
                        && shell.demoMouse == null,code + ": labels/help localized, Indica literal, no write on view");
                    need(shell.RowDrawn("keys.preset") == null,code + ": the added keys.preset row is gone");
                } finally { shell.Close(); }
            }
            // English copy contract for the canonical slider help and labels.
            var en = SettingsWindow(home,"en");
            try {
                string help = en.M("menu.keys.layout.help");
                need(help.Contains("Indica") && help.Contains("Modern") && help.Contains("Custom") && help.Contains("Left Alt") && help.Contains("CapsLock")
                    && help.Contains("Z") && help.Contains("Mouse1") && help.Contains("40%") && help.IndexOf("Coroq",StringComparison.OrdinalIgnoreCase) < 0,
                    "English menu.keys.layout.help carries the canonical Indica/Modern/Custom slider description (" + help + ")");
                need(en.M("menu.keys.layout.classic") == "Indica" && en.M("menu.keys.layout.action") == "Modern" && en.M("menu.keys.layout.custom") == "Custom",
                    "English slider labels are Indica / Modern / Custom");
                var row = en.RowDrawn("keys.layout");
                need(row != null && row.Now.At == 0 && row.Now.Value == en.M("menu.keys.layout.classic") && en.demoMouse == null,
                    "a fresh overlay shows Indica selected without writing");
                en.demoMouse = "";
                row = en.RowDrawn("keys.layout");
                need(row != null && row.Now.At == 0 && row.Now.Value == en.M("menu.keys.layout.classic") && en.demoMouse == "",
                    "an empty overlay shows Indica selected without being rewritten");
                string legacyDemo = "[overlay]\nopacity = 55\n[keys]\nX = \"G\"\n";
                en.demoMouse = legacyDemo;
                row = en.RowDrawn("keys.layout");
                need(row != null && row.Now.At == -1 && row.Now.Value == en.M("menu.keys.layout.custom") && ControlPresets.Selected(en.demoMouse) == -1
                    && en.demoMouse == legacyDemo,"a legacy sparse custom overlay shows Custom and is not rewritten");
                en.RowChoose("keys.layout",1);
                need(en.demoMouse != null && ControlPresets.Selected(en.demoMouse) == 1 && ControlPresets.SelectedId(en.demoMouse) == ControlPresets.Find(1).Id,
                    "choosing the second stop from Custom writes Modern through ControlPresets");
                row = en.RowDrawn("keys.layout");
                need(row != null && row.Now.At == 1 && row.Now.Value == en.M("menu.keys.layout.action") && row.Now.Help == help
                    && shownChoice(row) == en.M("menu.keys.layout.action"),
                    "keys.layout shows Modern selected after choosing it (" + (row == null ? "no row" : shownChoice(row)) + ")");
                en.RowChoose("keys.layout",0);
                need(ControlPresets.Selected(en.demoMouse) == 0 && ControlPresets.SelectedId(en.demoMouse) == ControlPresets.Find(0).Id,
                    "choosing the first stop writes Indica through ControlPresets");
                row = en.RowDrawn("keys.layout");
                need(row != null && row.Now.At == 0 && row.Now.Value == en.M("menu.keys.layout.classic") && shownChoice(row) == en.M("menu.keys.layout.classic"),
                    "keys.layout shows Indica selected after choosing it");
                en.demoMouse = "[keys]\nA = \"Z\"\n\n[mouse]\nsensitivity = 2\n";
                row = en.RowDrawn("keys.layout");
                need(row != null && row.Now.At == -1 && row.Now.Value == en.M("menu.keys.layout.custom") && shownChoice(row) == en.M("menu.keys.layout.custom"),
                    "a custom overlay shows Custom in the stock keys.layout row");
                en.RowChoose("keys.layout",0);
                need(ControlPresets.Selected(en.demoMouse) == 0 && ControlPresets.SelectedId(en.demoMouse) == ControlPresets.Find(0).Id,
                    "choosing Indica from a custom overlay writes Indica through ControlPresets");
                string beforeCustom = en.demoMouse;
                en.demoMouse = "[keys]\nX = \"G\"\n";
                en.RowChoose("keys.layout",1);
                need(ControlPresets.Selected(en.demoMouse) == 1 && en.demoMouse != beforeCustom,"choosing Modern replaces the custom overlay with Modern");
                need(KeyContextChecks.Same(en.PadKeys(),GameMenu.StockContextDefaults(0)) && KeyContextChecks.Same(en.KeysIn(1),GameMenu.StockContextDefaults(1)),
                    "a demo Modern pick refreshes the cached demo key rows and context rows to stock");
                en.RowChoose("keys.layout",0);
                need(ControlPresets.Selected(en.demoMouse) == 0 && KeyContextChecks.Same(en.PadKeys(),GameMenu.IndicaContext(0))
                    && KeyContextChecks.Same(en.KeysIn(1),GameMenu.IndicaContext(1)),
                    "a demo Indica pick refreshes the cached demo key rows and context rows to Indica");
                var panel = new StackPanel(); en.lastPageFailure = null; en.BuildSection("general",panel);
                need(en.lastPageFailure == null && panel.Children.Count > 0,"General settings builds without the removed Controls page");
            } finally { en.Close(); }
            var fieldDemo = SettingsWindow(home,"en");
            try {
                fieldDemo.demoMouse = null;
                fieldDemo.SetOverlayField("mouse","sensitivity","1.5");
                need(fieldDemo.demoMouse != null && GameMenu.SectionField(fieldDemo.demoMouse,"mouse","sensitivity") == "1.5"
                    && ControlPresets.Selected(fieldDemo.demoMouse) == 0 && KeyContextChecks.Same(GameMenu.ReadContextKeys(fieldDemo.demoMouse,0),GameMenu.IndicaContext(0))
                    && GameMenu.ReadExtraKeys(fieldDemo.demoMouse,0,"Walk")[0] == GameMenu.ParseKey("LAlt"),
                    "the first demo field write materialises Indica like the real overlay");
                fieldDemo.demoMouse = "";
                fieldDemo.SetOverlayField("overlay","opacity","70");
                need(ControlPresets.Selected(fieldDemo.demoMouse) == 0 && GameMenu.SectionField(fieldDemo.demoMouse,"overlay","opacity") == "70"
                    && KeyContextChecks.Same(GameMenu.ReadContextKeys(fieldDemo.demoMouse,0),GameMenu.IndicaContext(0)),
                    "an empty demo overlay's first field write materialises Indica");
                fieldDemo.demoMouse = null;
                fieldDemo.DropOverlayField("mouse","sensitivity");
                need(fieldDemo.demoMouse != null && ControlPresets.Selected(fieldDemo.demoMouse) == 0 && GameMenu.SectionField(fieldDemo.demoMouse,"mouse","sensitivity") == null
                    && KeyContextChecks.Same(GameMenu.ReadContextKeys(fieldDemo.demoMouse,0),GameMenu.IndicaContext(0)),
                    "a demo drop on an absent overlay materialises Indica like the real overlay");
                string legacyField = "[keys]\nX = \"G\"\n";
                fieldDemo.demoMouse = legacyField;
                fieldDemo.SetOverlayField("mouse","sensitivity","2");
                need(ControlPresets.Selected(fieldDemo.demoMouse) == -1
                    && KeyContextChecks.Same(GameMenu.ReadContextKeys(fieldDemo.demoMouse,0),GameMenu.ReadContextKeys(legacyField,0)),
                    "a legacy sparse demo overlay keeps its stock baseline on a field write");
            } finally { fieldDemo.Close(); }
            // Real files: choosing keys.layout writes the selected game's title overlay, never the root overlay, after a keys backup.
            string baseDir = KeybindEditorChecks.Fresh(Path.Combine(home,"keybind-layout"));
            string dir = Directory.CreateDirectory(Path.Combine(baseDir,"Roaming","Indica")).FullName;
            string rootOverlay = OverlayKey.PathIn(dir);
            var prefs = new Preferences { onboarded = true, language = "en", data = Path.Combine(baseDir,"data"), cache = Path.Combine(baseDir,"cache") };
            var game = new GameEntry { title = "Layout Title", path = Path.Combine(baseDir,"title.exe") };
            prefs.library.Add(game);
            Directory.CreateDirectory(dir);
            string rootSeed = "[keys]\nA = \"Z\"\n\n[mouse]\nsensitivity = 2\n";
            string titleHome = LaunchDefaults.TitleFolder(dir,game), titleOverlay = OverlayKey.PathIn(titleHome);
            var existingProfile = KeybindProfiles.SaveProfile(dir,KeybindProfiles.Keyboard,"Existing Profile",KeybindEditor.SnapshotKeyboard(rootSeed));
            var real = new Shell(dir,prefs,false) { hardware = Hardware.Sample() };
            try {
                real.current = game; real.page = "settings"; real.section = "general"; real.detailsTab = "overview";
                real.LayPage(new Size(1280,800));
                need(real.lastPageFailure == null,"the shell lays out before the stock keys.layout action" + (real.lastPageFailure == null ? "" : ": " + real.lastPageFailure.Message));
                Func<SettingRow> currentRow = () => real.MakeRow("keys.layout",real.RowsFor(real.current));
                var row = currentRow();
                need(row != null && row.At == 0 && row.Value == real.M("menu.keys.layout.classic"),
                    "an absent title overlay effectively shows Indica without writing (" + (row == null ? "no row" : row.At.ToString()) + ")");
                need(KeyContextChecks.Same(GameMenu.ReadContextKeys(null,0),GameMenu.IndicaContext(0)) && GameMenu.ReadExtraKeys(null,0,"Walk")[0] == GameMenu.ParseKey("LAlt")
                    && KeyContextChecks.Same(GameMenu.ReadContextKeys(null,1),GameMenu.IndicaContext(1)),"the absent overlay's effective map is Indica (walk Left Alt, vehicle RB Mouse1/Q)");
                need(!File.Exists(rootOverlay) && !File.Exists(titleOverlay),"reading the row writes nothing: no root or title overlay is made");
                Directory.CreateDirectory(titleHome);
                File.WriteAllText(titleOverlay,"");
                File.WriteAllText(rootOverlay,rootSeed);
                row = currentRow();
                need(row != null && row.At == 0 && row.Value == real.M("menu.keys.layout.classic") && File.ReadAllText(titleOverlay) == ""
                    && File.ReadAllText(rootOverlay) == rootSeed,
                    "an empty title overlay shows Indica without being rewritten and the root overlay is only read");
                need(KeyContextChecks.Same(GameMenu.ReadContextKeys("",0),GameMenu.IndicaContext(0)) && GameMenu.ReadExtraKeys("",0,"Walk")[0] == GameMenu.ParseKey("LAlt"),
                    "the empty overlay's effective map is Indica");
                string legacy = "[overlay]\nopacity = 55\n[keys]\nX = \"G\"\n";
                File.WriteAllText(titleOverlay,legacy);
                row = currentRow();
                need(row != null && row.At == -1 && row.Value == real.M("menu.keys.layout.custom") && File.ReadAllText(titleOverlay) == legacy,
                    "a legacy sparse title overlay shows Custom and stays untouched until a pick");
                int[][] legacyFoot = GameMenu.StockContextDefaults(0);
                legacyFoot[Array.IndexOf(GameMenu.Actions,"X")] = new[]{ GameMenu.ParseKey("G"), 0 };
                need(KeyContextChecks.Same(GameMenu.ReadContextKeys(legacy,0),legacyFoot) && GameMenu.ReadExtraKeys(legacy,0,"Walk")[0] == 0
                    && KeyContextChecks.Same(GameMenu.ReadContextKeys(legacy,1),GameMenu.StockContextDefaults(1)),
                    "a legacy sparse overlay's effective map keeps the stock Action baseline (no silent Indica defaults)");
                row = currentRow(); row.Pick(1);
                string modernText = File.ReadAllText(titleOverlay);
                need(ControlPresets.Selected(modernText) == 1 && ControlPresets.Matches(modernText,ControlPresets.Find(1))
                    && GameMenu.SectionField(modernText,"overlay","opacity") == "55" && File.ReadAllText(rootOverlay) == rootSeed,
                    "choosing Modern writes an explicit Modern title overlay, keeps unrelated fields and leaves the root overlay untouched");
                need(KeyContextChecks.Same(GameMenu.ReadContextKeys(modernText,0),GameMenu.StockContextDefaults(0)) && GameMenu.ReadExtraKeys(modernText,0,"Walk")[0] == 0
                    && KeyContextChecks.Same(GameMenu.ReadContextKeys(modernText,1),GameMenu.StockContextDefaults(1)),
                    "the explicit Modern overlay's effective map is the unmodified stock Action defaults");
                need(SettingsBackup.List(dir).Any(i => i.Reason == "keys" && i.Valid),"a keys backup is taken before applying the preset");
                row = currentRow();
                need(row != null && row.At == 1 && row.Value == real.M("menu.keys.layout.action"),"the row reflects Modern after applying it");
                var relaunched = new Shell(dir,prefs,false) { hardware = Hardware.Sample() };
                try {
                    relaunched.current = game; relaunched.page = "settings"; relaunched.section = "general"; relaunched.detailsTab = "overview";
                    relaunched.LayPage(new Size(1280,800));
                    var kept = relaunched.MakeRow("keys.layout",relaunched.RowsFor(relaunched.current));
                    need(kept != null && kept.At == 1 && kept.Value == relaunched.M("menu.keys.layout.action"),
                        "after a relaunch the explicit Modern title overlay still shows Modern (" + (kept == null ? "no row" : kept.At.ToString()) + ")");
                } finally { relaunched.Close(); }
                row = currentRow(); row.Pick(0);
                string indicaText = File.ReadAllText(titleOverlay);
                need(ControlPresets.Selected(indicaText) == 0 && ControlPresets.Matches(indicaText,ControlPresets.Find(0))
                    && GameMenu.SectionField(indicaText,"overlay","opacity") == "55" && File.ReadAllText(rootOverlay) == rootSeed,
                    "choosing Indica writes an explicit Indica title overlay, keeps unrelated fields and leaves the root overlay untouched");
                need(KeyContextChecks.Same(GameMenu.ReadContextKeys(indicaText,0),GameMenu.IndicaContext(0)) && GameMenu.ReadExtraKeys(indicaText,0,"Walk")[0] == GameMenu.ParseKey("LAlt")
                    && KeyContextChecks.Same(GameMenu.ReadContextKeys(indicaText,1),GameMenu.IndicaContext(1)),
                    "the explicit Indica overlay's effective map is Indica (walk Left Alt, vehicle RB Mouse1/Q)");
                row = currentRow();
                need(row != null && row.At == 0 && row.Value == real.M("menu.keys.layout.classic"),"the row reflects Indica after applying it");
                File.WriteAllText(titleOverlay,legacy);
                row = currentRow();
                need(row != null && row.At == -1 && File.ReadAllText(titleOverlay) == legacy,"legacy sparse overlay back to Custom, untouched");
                row.Pick(0);
                string fromLegacy = File.ReadAllText(titleOverlay);
                need(ControlPresets.Selected(fromLegacy) == 0 && ControlPresets.Matches(fromLegacy,ControlPresets.Find(0))
                    && GameMenu.SectionField(fromLegacy,"overlay","opacity") == "55","choosing Indica from a legacy sparse overlay writes explicit Indica");
                need(KeyContextChecks.Same(GameMenu.ReadContextKeys(fromLegacy,0),GameMenu.IndicaContext(0)) && GameMenu.ReadExtraKeys(fromLegacy,0,"Walk")[0] == GameMenu.ParseKey("LAlt"),
                    "Indica chosen from a legacy sparse overlay establishes the Indica effective map");
                var store = KeybindProfiles.LoadStrict(dir);
                var keptProfile = KeybindProfiles.Find(store,KeybindProfiles.Keyboard,existingProfile.id);
                need(keptProfile != null && keptProfile.name == "Existing Profile" && KeybindEditor.MatchesKeyboard(rootSeed,keptProfile.data),
                    "preset selection leaves an existing keybind profile store untouched");
            } finally { real.Close(); }
            // The safety page still renders with its remaining added strings in every language.
            foreach (string code in Locale.Codes) {
                var p = new Preferences { onboarded = true, language = code };
                var demo = new Shell(Path.Combine(baseDir,"safety-" + code),p,true);
                try {
                    var panel = new StackPanel();
                    demo.lastPageFailure = null; demo.searchRows = new List<SearchRow>();
                    demo.BuildSection("safety",panel);
                    need(demo.lastPageFailure == null && panel.Children.Count > 0 && demo.searchRows.Count > 0,code + ": safety renders with rows");
                } finally { demo.Close(); }
            }
            Console.WriteLine("keybindEditor (window): no added global Controls page; stock Game settings > Controls keys.layout is the only Indica/Modern/Custom preset selector, writes title overlays only for the selected game with a keys backup, and renders in " + Locale.Codes.Length + " languages");
        } finally { Motion.Still = still; }
    }
}
}
