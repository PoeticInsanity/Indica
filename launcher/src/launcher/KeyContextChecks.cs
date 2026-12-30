// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

namespace Coroq {
internal static class KeyContextChecks {
    static void Need(bool ok,string what) {
        if (!ok) throw new InvalidOperationException("keyContexts: " + what);
    }
    static int At(string action) { return Array.IndexOf(GameMenu.Actions,action); }
    static bool Pair(int[] keys,int first,int second) { return keys[0] == first && keys[1] == second; }
    internal static bool Same(int[][] a,int[][] b) {
        return a.Length == b.Length && Enumerable.Range(0,a.Length).All(i => a[i][0] == b[i][0] && a[i][1] == b[i][1]);
    }

    internal static void Run(string home) {
        KeyTexts();
        Tables();
        Sections();
        Rebinding();
        Focus();
        PanelKeys(home);
        Switch();
        Texts();
        PadSections();
        Shell.KeyContextWindowChecks(home);
        Shell.FocusKeyWindowChecks(home);
        Shell.PadContextWindowChecks(home);
        Console.WriteLine("keyContexts: six contexts, their defaults, one section each, read and written as the engine does, the controls page's row; Focus on Caps Lock on foot; the same for the controller's buttons of the three vehicles");
    }

    static void KeyTexts() {
        var read = new Dictionary<string,int>{{"0x41",0x41},{" 0Xa2 ",0xA2},{"0x0041",0x41},{"0x0e",0x0E}};
        foreach (var word in read) Need(GameMenu.ParseKey(word.Key) == word.Value,"a key in hexadecimal: " + word.Key);
        foreach (string word in new[]{"0x","0x+41","0x+1","0x-1","0x 41","0x4 1","0x0x41","0x141","0x4G","0x7A","0xFF"})
            Need(GameMenu.ParseKey(word) == 0,"not a key, as the engine finds: " + word);
        Need(GameMenu.ParseKey("MB4") == 0x05 && GameMenu.ParseKey("mb5") == 0x06 && GameMenu.ParseKey("Bksp") == 0x08 && GameMenu.ParseKey("MB6") == 0
            && GameMenu.KeyName(0x05) == "Mouse4" && GameMenu.KeyName(0x06) == "Mouse5" && GameMenu.KeyName(0x08) == "Backspace","the short names of three keys, as the engine reads them");
        Need(Pair(GameMenu.ReadKeys("[keys]" + ((char)10) + "X = \"0x+47, 0x47\"")[At("X")],0,0x47),"a key's place kept when the first one is refused");
        Need(OverlayKey.Parse("Grave") == 0xC0 && OverlayKey.Parse(" 0x2d ") == OverlayKey.Insert && OverlayKey.Parse("0x+2D") == null && OverlayKey.Parse(null) == null,
            "the panel's key: the same words");
    }

    static void RightClickHeld() {
        try {
            GameMenu.RightClickFree = false;
            foreach (int c in new[]{1,2}) {
                Need(Pair(GameMenu.ContextTable(c)[At("LB")],0x02,0x09),GameMenu.Contexts[c] + ": Right click free in vehicles off, the right button opens the weapon wheel (LB) too");
                var tab = GameMenu.ContextDefaults(c); tab[At("LB")] = new[]{0x09,0};
                string written = GameMenu.WithContextKeys("",tab,c);
                Need(written.Contains("LB = \"Tab") && Same(GameMenu.ReadContextKeys(written,c),tab),GameMenu.Contexts[c] + ": Tab alone is written then: " + written);
            }
            Need(Pair(GameMenu.ContextTable(3)[At("LB")],0x02,0x09) && Pair(GameMenu.ContextTable(0)[At("LB")],0x09,0x05),"aircraft and on foot: the same keys as ever");
        } finally { GameMenu.RightClickFree = true; }
        var both = GameMenu.ContextDefaults(1); both[At("LB")] = new[]{0x02,0x09};
        string kept = GameMenu.WithContextKeys("",both,1);
        Need(kept.Contains("LB = \"Mouse2, Tab\"") && Same(GameMenu.ReadContextKeys(kept,1),both),"the right button given to the weapon wheel by the player: written and kept: " + kept);
    }
    static void Tables() {
        const int W = 0x111, S = 0x11F, A = 0x11E, D = 0x120, G = 0x122, Q = 0x110, E = 0x112, R = 0x113;
        Need(GameMenu.Contexts.SequenceEqual(new[]{"on_foot","vehicle","boat","aircraft","passenger","menu"}),"the engine's six contexts in its order");
        var v = GameMenu.ContextTable(1);
        Need(Pair(v[At("RB")],0x01,0x06) && !v[At("RT")].Contains(0x01),"vehicle: the left button fires (RB), never accelerates (RT)");
        Need(Pair(v[At("RT")],W,0) && Pair(v[At("LT")],S,0) && Pair(v[At("LB")],0x09,0),"vehicle: W the gas (RT), S the brake (LT), Tab the weapon wheel (LB), the right button free");
        RightClickHeld();
        Need(Pair(v[At("A")],0x20,0x0D) && Pair(v[At("LS")],G,0xA0) && Pair(v[At("MoveUp")],0xA0,0xA1) && Pair(v[At("MoveDown")],0xA2,0xA3),
            "vehicle: Space the handbrake (A), G and Left Shift (LS), Shift and Ctrl lean");
        Need(Pair(v[At("MoveLeft")],A,0) && Pair(v[At("MoveRight")],D,0) && Pair(v[At("B")],0x123,0x08) && Pair(v[At("Y")],0x121,0),"vehicle: A and D steer, H the lights, F gets out");
        Need(KeyContextChecks.Same(GameMenu.ContextTable(2),v),"boat: the vehicle's keys");
        var f = GameMenu.ContextTable(3);
        Need(Pair(f[At("X")],R,0) && Pair(f[At("B")],0x08,0) && Pair(f[At("RB")],0x01,0x20) && Pair(f[At("LB")],0x02,0x09),"aircraft: X on R and B on Backspace, the left button and Space fire (RB)");
        Need(Pair(f[At("RT")],W,0) && Pair(f[At("LT")],S,0) && Pair(f[At("LS")],G,0) && Pair(f[At("MoveUp")],0xA0,0x68) && Pair(f[At("MoveDown")],0xA2,0x65)
            && Pair(f[At("MoveLeft")],Q,0x64) && Pair(f[At("MoveRight")],E,0x66),"aircraft: W and S the throttle, G the gear, the nose and the roll");
        var foot = GameMenu.ContextTable(0);
        var m = GameMenu.ContextTable(5);
        Need(Pair(m[At("LB")],Q,0x09) && Pair(m[At("RB")],E,0x06) && Enumerable.Range(0,foot.Length).All(i => i == At("LB") || i == At("RB") || Pair(m[i],foot[i][0],foot[i][1])),
            "menu: the tabs on Q (LB) and E (RB), the rest on foot's");
        string kept = Environment.GetEnvironmentVariable("COROQ_MENU_TRIGGER_KEYS");
        try {
            Environment.SetEnvironmentVariable("COROQ_MENU_TRIGGER_KEYS",null);
            var plain = GameMenu.ReadContextKeys("[keys.menu]" + (char)10 + "Y = \"" + GameMenu.KeyName(0x02) + "\"" + (char)10,GameMenu.Menus);
            Need(Pair(plain[At("Y")],0x02,0) && Pair(plain[At("LT")],0x02,0) && Pair(plain[At("RT")],0x01,0),"menu, without COROQ_MENU_TRIGGER_KEYS: the triggers keep the mouse whatever a file says");
            Environment.SetEnvironmentVariable("COROQ_MENU_TRIGGER_KEYS","1"); MenuTriggers(foot);
        }
        finally { Environment.SetEnvironmentVariable("COROQ_MENU_TRIGGER_KEYS",kept); }
        Need(KeyContextChecks.Same(GameMenu.ContextTable(4),foot) && KeyContextChecks.Same(GameMenu.ContextDefaults(0),GameMenu.DefaultKeys()),"passenger: on foot's keys");
        for (int c = 0; c < GameMenu.Contexts.Length; c++) {
            var t = GameMenu.ContextTable(c);
            var placed = GameMenu.ContextDefaults(c);
            string word = GameMenu.Contexts[c];
            Need(t.Length == GameMenu.Actions.Length && t.All(p => p.Length == 2 && p[0] != 0 && p[0] != p[1]),word + ": a first key each action, no key twice in one");
            Need(t.All(p => p.All(k => k < 0x100 || GameMenu.QwertyLetter(k - 0x100) != '\0')),word + ": a QWERTY letter for each place");
            Need(Enumerable.Range(0,t.Length).All(i => Enumerable.Range(0,2).All(s => (t[i][s] == 0) == (placed[i][s] == 0)
                && (t[i][s] >= 0x100 || placed[i][s] == t[i][s]))),word + ": its stock keys with the keyboard's layout now");
            var ind = GameMenu.IndicaContext(c);
            if (c == 0)
                Need(Pair(ind[At("DpadDown")],0x28,GameMenu.ParseKey("Z")) && Pair(ind[At("LS")],0xA0,0x14) && Pair(ind[At("RS")],GameMenu.ParseKey("C"),0x14)
                    && Enumerable.Range(0,ind.Length).Where(i => i != At("DpadDown") && i != At("LS") && i != At("RS")).All(i => Pair(ind[i],placed[i][0],placed[i][1])),
                    "on foot Indica default: only DpadDown Down/Z, LS LShift/CapsLock, RS C/CapsLock over stock Action");
            else if (c == 1 || c == 2)
                Need(Pair(ind[At("RB")],GameMenu.ParseKey("Mouse1"),GameMenu.ParseKey("Q"))
                    && Enumerable.Range(0,ind.Length).Where(i => i != At("RB")).All(i => Pair(ind[i],placed[i][0],placed[i][1])),
                    word + ": Indica default keeps stock context keys with only RB Mouse1/Q");
            else
                Need(Same(ind,placed),word + ": Indica default is the stock context table");
        }
        Need(GameMenu.QwertyLetter(0x22) == 'G' && GameMenu.KeyAtPlace(0x22) != 0,"G's place, the horn's and the gear's");
    }

    static void MenuTriggers(int[][] foot) {
        var m = GameMenu.ContextTable(GameMenu.Menus);
        Need(Pair(m[At("LT")],0x12C,0x02) && Pair(m[At("RT")],0x12D,0x01) && Enumerable.Range(0,foot.Length).All(i => (i >= At("LB") && i <= At("RT")) || Pair(m[i],foot[i][0],foot[i][1])),
            "menu, COROQ_MENU_TRIGGER_KEYS=1: the triggers on Z (LT) and X (RT), the rest unchanged");
        string nl = ((char)10).ToString();
        int lt = GameMenu.KeyAtPlace(0x2C), rt = GameMenu.KeyAtPlace(0x2D);
        var moved = GameMenu.ReadContextKeys("[keys.menu]" + nl + "Y = \"" + GameMenu.KeyName(lt) + "\"" + nl,GameMenu.Menus);
        Need(Pair(moved[At("Y")],lt,0) && Pair(moved[At("LT")],0,0x02) && Pair(moved[At("RT")],rt,0x01),"menu: a key the player gave to another button leaves the trigger, as in the engine");
        string text = GameMenu.WithContextKeys("",moved,GameMenu.Menus);
        Need(Same(GameMenu.ReadContextKeys(text,GameMenu.Menus),moved) && GameMenu.WithContextKeys(text,moved,GameMenu.Menus) == text,"menu: written and read back the same: " + text);
        var both = GameMenu.ReadContextKeys("[keys.menu]" + nl + "Y = \"" + GameMenu.KeyName(lt) + "\"" + nl + "LT = \"" + GameMenu.KeyName(lt) + "\"" + nl,GameMenu.Menus);
        Need(Pair(both[At("LT")],lt,0),"menu: a trigger the player set stays as it is");
    }

    static void Sections() {
        string nl = ((char)10).ToString();
        for (int c = 1; c < GameMenu.Contexts.Length; c++) {
            Need(GameMenu.ContextSection(c) == "keys." + GameMenu.Contexts[c] && GameMenu.ContextOfSection("keys." + GameMenu.Contexts[c]) == c,"the sections' names");
            Need(GameMenu.ContextText(GameMenu.ContextDefaults(c),c) == null,GameMenu.Contexts[c] + ": nothing written at its defaults");
        }
        Need(GameMenu.ContextSection(0) == "keys" && GameMenu.ContextOfSection("keys") == 0 && GameMenu.ContextOfSection(" keys.boat ") == 2
            && GameMenu.ContextOfSection("keys. aircraft") == 3 && GameMenu.ContextOfSection("keys.on_foot") < 0 && GameMenu.ContextOfSection("keys.submarine") < 0
            && GameMenu.ContextOfSection("Keys.Vehicle") < 0 && GameMenu.ContextOfSection("keys.") < 0 && GameMenu.ContextOfSection("mouse") < 0,
            "a section's context as the engine finds it");
        string head = "[overlay]" + nl + "key = \"Insert\"" + nl + "[keys]" + nl + "A = \"Enter\"" + nl;
        string tail = "[keys.submarine]" + nl + "RT = \"K\"" + nl + "[mouse]" + nl + "enabled = false" + nl + "[pad]" + nl + "A = \"B\"" + nl + "[window]" + nl + "x = 42" + nl;
        string file = head + "[keys.vehicle]" + nl + GameMenu.ContextComment + nl + "RT = \"Up, Numpad0\"" + nl + "rb = \"Mouse1, Mouse4\" # mine" + nl + tail;
        var read = GameMenu.ReadContextKeys(file,1);
        var want = GameMenu.ContextDefaults(1);
        want[At("RT")] = new[]{0x26,0x60}; want[At("RB")] = new[]{0x01,0x05};
        Need(Same(read,want),"vehicle: its section read, its defaults elsewhere");
        Need(Enumerable.Range(2,4).All(c => Same(GameMenu.ReadContextKeys(file,c),GameMenu.ContextDefaults(c))),"the other contexts at their defaults");
        var foot = GameMenu.ReadContextKeys(file,0);
        Need(Pair(foot[At("A")],0x0D,0) && Same(foot,GameMenu.ReadKeys(file)),"on foot: [keys] alone");
        Need(Enumerable.Range(0,GameMenu.Contexts.Length).All(c => !GameMenu.ReadContextKeys(file,c)[At("RT")].Contains((int)'K')),"a context the engine does not know, never read");
        string section = GameMenu.ContextText(read,1);
        Need(section == "[keys.vehicle]" + nl + GameMenu.ContextComment + nl + "RB = \"Mouse1, Mouse4\"" + nl + "RT = \"Up, Numpad0\"" + nl,
            "vehicle: its differences alone, after the engine's comment");
        string written = GameMenu.WithContextKeys(file,read,1);
        Need(Same(GameMenu.ReadContextKeys(written,1),read) && GameMenu.WithContextKeys(written,read,1) == written,"vehicle: read back the same, written again the same");
        Need(written.EndsWith(section) && written.Split((char)10).Count(l => l.Trim() == "[keys.vehicle]") == 1,"vehicle: one section");
        Need(written.Contains(head) && written.Contains(tail) && Same(GameMenu.ReadKeys(written),foot) && GameMenu.SectionField(written,"mouse","enabled") == "false"
            && GameMenu.SectionField(written,"window","x") == "42" && GameMenu.ReadPad(written)[0] == 1,"vehicle written: the rest of the file as it was");
        string back = GameMenu.WithContextKeys(written,GameMenu.ContextDefaults(1),1);
        Need(!back.Contains("[keys.vehicle]") && Same(GameMenu.ReadContextKeys(back,1),GameMenu.ContextDefaults(1)) && back.Contains(head) && back.Contains(tail),
            "vehicle at its defaults again: its section gone, the rest kept");
        Need(GameMenu.WithContextKeys(null,GameMenu.ContextDefaults(4),4) == "" && GameMenu.WithContextKeys("",want,1) == section,"no file: nothing, or the section alone");
        var mine = GameMenu.DefaultKeys(); mine[At("X")] = new[]{0x47,0};
        var flying = GameMenu.ContextDefaults(3); flying[At("RB")] = new[]{0x01,0};
        var others = new[]{GameMenu.WithKeys(written,mine),GameMenu.WithLayout(written,0),GameMenu.WithSectionField(written,"mouse","enabled","true"),
            GameMenu.WithPad(written,new[]{1,0,2,3,4,5,6,7,8,9,10,11,12,13,14,15}),GameMenu.WithPadMenuOpen(written,2),GameMenu.WithContextKeys(written,flying,3)};
        foreach (string other in others)
            Need(Same(GameMenu.ReadContextKeys(other,1),read) && other.Contains(section) && other.Contains("[keys.submarine]" + nl + "RT = \"K\""),"another section written: the vehicle's kept");
        Need(Same(GameMenu.ReadKeys(others[0]),mine) && Same(GameMenu.ReadContextKeys(others[5],3),flying) && Same(GameMenu.ReadKeys(others[5]),foot),"on foot's and the aircraft's written");
    }

    static void Rebinding() {
        string nl = ((char)10).ToString();
        string file = "[keys]" + nl + "X = \"G\"" + nl + "[keys.boat]" + nl + "LT = \"Numpad2\"" + nl + "[mouse]" + nl + "sensitivity = 1.5" + nl;
        var keys = GameMenu.ReadContextKeys(file,1);
        Need(Same(keys,GameMenu.ContextDefaults(1)),"vehicle: at its defaults");
        GameMenu.Bind(keys,At("RB"),1,0x05);
        Need(GameMenu.ContextText(keys,1) == "[keys.vehicle]" + nl + GameMenu.ContextComment + nl + "RB = \"Mouse1, Mouse4\"" + nl,"vehicle: the key given, written alone");
        string after = GameMenu.WithContextKeys(file,keys,1);
        Need(Same(GameMenu.ReadContextKeys(after,1),keys) && Same(GameMenu.ReadKeys(after),GameMenu.ReadKeys(file)) && Pair(GameMenu.ReadContextKeys(after,2)[At("LT")],0x62,0)
            && Enumerable.Range(3,3).All(c => Same(GameMenu.ReadContextKeys(after,c),GameMenu.ContextDefaults(c))) && GameMenu.SectionField(after,"mouse","sensitivity") == "1.5",
            "a key given in the vehicle: that context alone changes");
        var swap = GameMenu.ContextDefaults(1);
        int gas = swap[At("RT")][0];
        GameMenu.Bind(swap,At("RT"),0,0x01);
        Need(Pair(swap[At("RT")],0x01,0) && Pair(swap[At("RB")],gas,0x06),"vehicle: a key another action has, swapped");
    }

    internal static string Plays(int[] map) { return String.Join(" ",map.Take(4).Select(i => GameMenu.PadButtons[i])); }

    static void PadSections() {
        string nl = ((char)10).ToString();
        Need(GameMenu.PadContextOfSection("pad") == 0 && GameMenu.PadContextOfSection(" pad.vehicle ") == 1 && GameMenu.PadContextOfSection("pad. boat") == 2 && GameMenu.PadContextOfSection("pad.aircraft") == 3
            && new[]{"pad.passenger","pad.menu","pad.on_foot","pad.submarine","pad.","Pad.Vehicle","keys.vehicle","mouse",null}.All(name => GameMenu.PadContextOfSection(name) < 0),
            "the sections of the controller's buttons, as the engine finds them");
        string rest = "[pad.submarine]" + nl + "A = \"Y\"" + nl + nl + "[mouse]" + nl + "invert_y = true" + nl;
        string file = "[pad]" + nl + "A = \"B\"" + nl + "B = \"A\"" + nl + "menu_open = \"view_menu\"" + nl + nl + "[pad.vehicle]" + nl + "X = \"Y\"" + nl + "Square = \"Y\"" + nl + "Y = \"X\"" + nl + nl
            + "[pad.aircraft]" + nl + nl + rest;
        Func<string,string> all = text => String.Join(", ",Enumerable.Range(0,GameMenu.PadContexts).Select(c => Plays(GameMenu.ReadPad(text,c))));
        Need(all(file) == "B A X Y, A B Y X, B A X Y, A B X Y","a vehicle's section alone, on foot's without one, each its own in an empty one (" + all(file) + ")");
        Need(all(null) == "A B X Y, A B X Y, A B X Y, A B X Y" && all("[pad.boat]" + nl + "A = \"X\"" + nl) == "A B X Y, A B X Y, X B X Y, A B X Y","no file, and no section on foot");
        var boat = GameMenu.ReadPad(file,2); boat[2] = 3; boat[3] = 2;
        string written = GameMenu.WithPad(file,boat,2);
        string section = "[pad.boat]" + nl + GameMenu.PadContextComment + nl + "A = \"B\"" + nl + "B = \"A\"" + nl + "X = \"Y\"" + nl + "Y = \"X\"" + nl;
        Need(all(written) == "B A X Y, A B Y X, B A Y X, A B X Y" && written == file + nl + section && GameMenu.WithPad(written,boat,2) == written,"the boat's written once, the rest of the file as it was");
        Need(GameMenu.WithPad(written,GameMenu.ReadPad(written),2) == file,"the boat's as on foot again: its section gone");
        string plain = GameMenu.WithPad(file,GameMenu.OwnPad(),1);
        Need(all(plain) == "B A X Y, A B X Y, B A X Y, A B X Y" && plain.Contains(rest) && plain.Split((char)10).Count(l => l == "[pad.vehicle]") == 1,"each its own in a vehicle, although two are swapped on foot");
        var others = new[]{GameMenu.WithPad(written,GameMenu.OwnPad()),GameMenu.WithPad(written,GameMenu.OwnPad(),0),GameMenu.WithPadMenuOpen(written,1),GameMenu.WithKeys(written,GameMenu.DefaultKeys())};
        Need(others.All(text => Plays(GameMenu.ReadPad(text,1)) == "A B Y X" && Plays(GameMenu.ReadPad(text,2)) == "B A Y X" && text.Contains(rest.TrimEnd())) && others[0] == others[1]
            && Plays(GameMenu.ReadPad(others[0])) == "A B X Y" && GameMenu.ReadPadMenuOpen(others[0]) == 2,"another section written: the vehicles' kept");
        Need(GameMenu.WithPad(null,GameMenu.OwnPad(),1) == "" && GameMenu.WithPad("",boat,2) == section,"no file: nothing, or the section alone");
        string shared = GameMenu.ExportKeys(written,"1");
        Need(all(GameMenu.WithSharedKeys("[pad.aircraft]" + nl + "A = \"X\"" + nl + nl + "[window]" + nl + "x = 1" + nl,shared)) == all(written) && !shared.Contains("submarine"),"the vehicles' buttons go with the shared keys");
        var keys = new[]{"menu.pad.context","menu.pad.context.help","menu.pad.reset.done","menu.pad.reset.help","search.menu.pad.context"};
        foreach (string code in Locale.Codes) foreach (string key in keys) {
            string said;
            Need(GameMenu.Texts(code).TryGetValue(key,out said) && !String.IsNullOrWhiteSpace(said) && (code == "en" || said != GameMenu.Text("en",key)),code + ": " + key);
        }
    }

    static void PanelKeys(string home) {
        string nl = ((char)10).ToString(), path = OverlayKey.PathIn(home);
        Directory.CreateDirectory(home);
        File.WriteAllText(path,"[keys.vehicle]" + nl + "Y = \"F2\"" + nl + "[keys.submarine]" + nl + "Y = \"F3\"" + nl);
        Need(OverlayKey.Held(home,0x71) && !OverlayKey.Held(home,0x72),"a panel key a context has, refused; a key of an unknown section, not");
        File.Delete(path);
    }

    static void Switch() {
        Need(GameMenu.ContextsSwitch(null) && GameMenu.ContextsSwitch("") && GameMenu.ContextsSwitch("1") && GameMenu.ContextsSwitch("on")
            && GameMenu.ContextsSwitch("false") && GameMenu.ContextsSwitch("00"),"COROQ_KEY_CONTEXTS: on unless 0 or off");
        Need(!GameMenu.ContextsSwitch("0") && !GameMenu.ContextsSwitch(" 0 ") && !GameMenu.ContextsSwitch("off") && !GameMenu.ContextsSwitch("OFF")
            && !GameMenu.ContextsSwitch(" Off "),"COROQ_KEY_CONTEXTS: off for 0 and off, any case");
        string before = Environment.GetEnvironmentVariable("COROQ_KEY_CONTEXTS");
        try {
            Environment.SetEnvironmentVariable("COROQ_KEY_CONTEXTS","Off");
            bool off = GameMenu.ContextsOn;
            Environment.SetEnvironmentVariable("COROQ_KEY_CONTEXTS",null);
            Need(!off && GameMenu.ContextsOn,"COROQ_KEY_CONTEXTS read from the environment");
        } finally { Environment.SetEnvironmentVariable("COROQ_KEY_CONTEXTS",before); }
    }

    static void Focus() {
        string nl = ((char)10).ToString();
        Func<string,int[]> read = text => GameMenu.ReadExtraKeys(text,0,"Focus");
        Need(new[]{true,false}.All(on => Shell.ExtrasOf(0,on)[0] == "Focus") && Enumerable.Range(1,5).All(c => !Shell.ExtrasOf(c,true).Contains("Focus")),"Focus: on foot, first after the buttons");
        foreach (string text in new[]{null,"","[keys]" + nl + "Y = \"T\"" + nl,"[keys.vehicle]" + nl + "MouseSteer = \"CapsLock\"" + nl})
            Need(Pair(read(text),0x14,0),"Focus on Caps Lock: " + text);
        foreach (string line in new[]{"Y = \"CapsLock\"","Walk = \"F, capslock\"","MouseSteer = \"CapsLock\"","Focus = \"\""})
            Need(Pair(read("[keys]" + nl + line + nl),0,0),"Focus without a key: " + line);
        Need(Pair(read("[keys.native]" + nl + "pressure = \"CapsLock\"" + nl),0,0) && Pair(read("[keys]" + nl + "focus = \"LAlt, T\"" + nl),0xA4,'T'),"Caps Lock left to the gauge, a key given kept");
        int x = GameMenu.DefaultKeys()[At("X")][0];
        int[][] after;
        string given = Shell.WithExtraKey(null,0,"Focus",0,x,GameMenu.DefaultKeys(),out after);
        Need(Pair(read(given),x,0) && after[At("X")][0] == 0x14,"X's key given to Focus: swapped");
        Need(Pair(read(Shell.WithKeySwapped(null,0,null,0x14,x)),x,0) && Pair(read(Shell.WithKeySwapped(null,0,"Walk",0x14,0)),0,0),"Caps Lock given to a button or to Walk: Focus takes the key it had, or none");
        foreach (string code in Locale.Codes) {
            var texts = GameMenu.Texts(code);
            foreach (string key in new[]{"bind.Focus","bind.Focus.help","search.bind.Focus"}) {
                string said;
                Need(texts.TryGetValue(key,out said) && !String.IsNullOrWhiteSpace(said) && (code == "en" || key == "bind.Focus" || said != GameMenu.Text("en",key)),code + ": " + key);
            }
            Need(texts["bind.Focus.help"].Contains("L3") && texts["bind.Focus.help"].Contains("R3"),code + ": both stick clicks named");
        }
    }

    static void Texts() {
        var keys = new[]{"menu.keys.context","menu.keys.context.help","search.menu.keys.context"}.Concat(GameMenu.Contexts.Select(c => "menu.keys.context." + c)).ToArray();
        foreach (string code in Locale.Codes) {
            var texts = GameMenu.Texts(code);
            foreach (string key in keys) {
                string said;
                Need(texts.TryGetValue(key,out said) && !String.IsNullOrWhiteSpace(said),code + ": " + key);
            }
            foreach (string key in new[]{"menu.keys.context","menu.keys.context.help"})
                Need(code == "en" || GameMenu.Text(code,key) != GameMenu.Text("en",key),code + ": " + key + " translated");
        }
    }
}

internal sealed partial class Shell {
    internal static void KeyContextWindowChecks(string home) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("keyContexts: " + what); };
        bool still = Motion.Still;
        string contextsWas = Environment.GetEnvironmentVariable("COROQ_KEY_CONTEXTS"), bindingsWas = Environment.GetEnvironmentVariable("COROQ_KEY_BINDINGS");
        const string id = "keys.context";
        Action<Button> click = b => b.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
        int rb = Array.IndexOf(GameMenu.Actions,"RB"), lt = Array.IndexOf(GameMenu.Actions,"LT"), x = Array.IndexOf(GameMenu.Actions,"X");
        try {
            Motion.Still = true;
            Environment.SetEnvironmentVariable("COROQ_KEY_CONTEXTS",null);
            Environment.SetEnvironmentVariable("COROQ_KEY_BINDINGS",null);
            foreach (string code in Locale.Codes) {
                var shell = SettingsWindow(home,code);
                need(shell.locale.Code == code,code + ": the window in its language (" + shell.locale.Code + ")");
                Func<string,int,int,Button> key = (action,slot,vk) => LogicalAll<Button>(shell.RowDrawn("keys." + action).Control)
                    .FirstOrDefault(b => NameOf(b) == GameMenu.Tr(code,"bind." + action) + ", " + (slot + 1) + ", " + GameMenu.KeyLabel(code,vk));
                Func<int,bool> chosen = context => shell.keyContext == context && ((ComboBox)shell.RowDrawn(id).Control).SelectedIndex == context;
                var row = shell.RowDrawn(id);
                need(row != null && row.Now.Label == GameMenu.Tr(code,"menu.keys.context") && row.Now.Labels.SequenceEqual(GameMenu.Contexts.Select(c => GameMenu.Tr(code,"menu.keys.context." + c))),
                    code + ": the six contexts in F10's order");
                need(row.Now.At == 0 && chosen(0),code + ": on foot at first");
                var rows = shell.RowsShown("controls");
                int at = rows.IndexOf(id);
                need(at > 0 && at + 1 < rows.Count && rows[at + 1] == "keys.A" && rows.LastIndexOf(id) == at,code + ": right before the keys' rows (" + String.Join(" | ",rows.Skip(Math.Max(0,at - 2)).Take(4)) + ")");
                need(shell.RowSaid(id).Contains(GameMenu.Tr(code,"menu.keys.context.help")),code + ": its help");
                need(shell.SearchFor("driving").Contains(id),code + ": found by its keywords");
                if (code != "fr") continue;
                need(shell.SearchFor("conduite").Contains(id) && shell.SearchFor("helicoptere").Contains(id),"fr: found by its French keywords");
                var vehicle = GameMenu.IndicaContext(1);
                shell.RowChoose(id,1);
                need(chosen(1),"fr: the vehicle chosen");
                need(key("RB",0,0x01) != null && key("RT",0,vehicle[Array.IndexOf(GameMenu.Actions,"RT")][0]) != null && key("A",0,0x20) != null && key("LT",0,0x02) == null,
                    "fr: the vehicle's keys shown");
                need(key("LB",0,0x09) != null && key("LB",0,0x02) == null,"fr: Tab alone opens the vehicle's weapon wheel");
                shell.demoGraphics.SetSwitch(GameMenu.RightClickKey,"off");
                need(key("LB",0,0x02) != null && key("LB",1,0x09) != null,"fr: Right click free in vehicles off, the right button shown");
                shell.demoGraphics.SetSwitch(GameMenu.RightClickKey,"on");
                need(key("LB",0,0x09) != null,"fr: on again");
                var layout = shell.RowNow("keys.layout");
                need(layout.Labels.Length == 2 && layout.At == 0 && layout.Value == GameMenu.Tr(code,"menu.keys.layout.classic"),"fr: the layout row shows the Indica default on a fresh profile");
                var second = key("RB",1,GameMenu.ParseKey("Q"));
                need(second != null,"fr: the vehicle's RB, second place (Q on Indica)");
                click(second);
                need(shell.bindAction == rb && shell.bindSlot == 1,"fr: a key waited for");
                shell.RowChoose(id,2);
                need(chosen(2) && shell.bindAction == -1,"fr: another context gives up the key waited for");
                shell.RowChoose(id,1);
                second = key("RB",1,GameMenu.ParseKey("Q"));
                need(second != null,"fr: the vehicle again");
                click(second);
                shell.BindMousePressed(0x05);
                need(shell.bindAction == -1 && shell.demoContextKeys != null && shell.demoContextKeys[1] != null && Pair(shell.demoContextKeys[1][rb],0x01,0x05),
                    "fr: the key given in the vehicle");
                need(KeyContextChecks.Same(shell.PadKeys(),GameMenu.IndicaKeys()) && shell.demoContextKeys[2] == null,"fr: on foot and the boat unchanged");
                need(key("RB",1,0x05) != null,"fr: the vehicle's new key shown");
                shell.demoKeys = GameMenu.IndicaKeys(); shell.demoKeys[x] = new[]{0x47,0};
                var reset = shell.RowDrawn("keys.reset");
                need(reset != null && reset.Now.Label == GameMenu.Tr(code,"menu.keys.reset"),"fr: Restore all keys");
                click((Button)reset.Control);
                need(KeyContextChecks.Same(shell.demoContextKeys[1],vehicle) && Pair(shell.demoKeys[x],0x47,0),"fr: Restore all keys, the vehicle's alone");
                string other = GameMenu.Tr(code,"menu.keys.layout.custom");
                shell.demoMouse = "[keys]\nX = \"G\"\n";
                layout = shell.RowNow("keys.layout");
                var layouts = (ComboBox)shell.RowDrawn("keys.layout").Control;
                need(layout.At < 0 && layout.Value == other && Equals(Entries(layouts)[layouts.SelectedIndex].Content,other),"fr: a custom overlay shows Custom in the layout row (" + layout.Value + ")");
                Environment.SetEnvironmentVariable("COROQ_KEY_BINDINGS","0");
                string forced = GameMenu.Format(GameMenu.Tr(code,"menu.status.forced"),"COROQ_KEY_BINDINGS");
                foreach (string held in new[]{"keys.layout","keys.reset","keys.RB",id}) {
                    row = shell.RowDrawn(held);
                    need(row != null && row.Now.Lock == forced && (held == "keys.RB" ? LogicalAll<Button>(row.Control).Count(b => !b.IsEnabled) == 2 : !row.Control.IsEnabled) && shell.RowSaid(held).Contains(forced),
                        "fr: locked by COROQ_KEY_BINDINGS=0: " + held);
                }
                Environment.SetEnvironmentVariable("COROQ_KEY_BINDINGS",null);
                Environment.SetEnvironmentVariable("COROQ_KEY_CONTEXTS","0");
                need(shell.RowDrawn(id) == null,"fr: COROQ_KEY_CONTEXTS=0, no row");
                need(key("LT",0,0x02) != null && key("A",0,0x0D) != null,"fr: COROQ_KEY_CONTEXTS=0, on foot's keys");
                shell.bindAction = lt; shell.bindSlot = 1;
                shell.BindMousePressed(0x05);
                need(Pair(shell.demoKeys[lt],0x02,0x05) && KeyContextChecks.Same(shell.demoContextKeys[1],vehicle),"fr: COROQ_KEY_CONTEXTS=0, a key given on foot");
                Environment.SetEnvironmentVariable("COROQ_KEY_CONTEXTS",null);
            }
            string nl = ((char)10).ToString(), path = OverlayKey.PathIn(home);
            File.WriteAllText(path,"[keys]" + nl + "X = \"G\"" + nl + "[mouse]" + nl + "enabled = false" + nl);
            var real = ShellIn(home,new Preferences { onboarded = true, language = "en" });
            real.keyContext = 1;
            var keys = real.ContextKeys();
            need(KeyContextChecks.Same(keys,GameMenu.ContextDefaults(1)),"the file: the vehicle at its defaults");
            GameMenu.Bind(keys,rb,1,0x05);
            real.SaveContextKeys(keys);
            string text = File.ReadAllText(path);
            need(KeyContextChecks.Same(GameMenu.ReadContextKeys(text,1),keys) && KeyContextChecks.Same(real.ContextKeys(),keys) && GameMenu.ReadKeys(text)[x][0] == 0x47
                && GameMenu.SectionField(text,"mouse","enabled") == "false","the file: the vehicle's section written, the rest kept");
            real.ResetContextKeys();
            text = File.ReadAllText(path);
            need(GameMenu.SectionField(text,"keys.vehicle","RB") == "Mouse1, Q" && KeyContextChecks.Same(GameMenu.ReadContextKeys(text,1),GameMenu.IndicaContext(1))
                && GameMenu.ReadKeys(text)[x][0] == 0x47,"the file: the vehicle reset to the Indica default RB Mouse1, Q and kept the rest");
            File.Delete(path);
        } finally {
            Motion.Still = still;
            Environment.SetEnvironmentVariable("COROQ_KEY_CONTEXTS",contextsWas);
            Environment.SetEnvironmentVariable("COROQ_KEY_BINDINGS",bindingsWas);
        }
    }
    static bool Pair(int[] keys,int first,int second) { return keys[0] == first && keys[1] == second; }

    internal static void FocusKeyWindowChecks(string home) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("keyContexts: " + what); };
        const string id = "keys.Focus";
        bool still = Motion.Still;
        var variables = new[]{"COROQ_KEY_CONTEXTS","COROQ_KEY_BINDINGS"};
        var before = variables.Select(Environment.GetEnvironmentVariable).ToArray();
        int x = Array.IndexOf(GameMenu.Actions,"X");
        try {
            Motion.Still = true;
            foreach (string variable in variables) Environment.SetEnvironmentVariable(variable,null);
            foreach (string code in Locale.Codes) {
                var shell = SettingsWindow(home,code);
                Func<int,int,Button> key = (slot,vk) => LogicalAll<Button>(shell.RowDrawn(id).Control)
                    .FirstOrDefault(b => NameOf(b) == GameMenu.Tr(code,"bind.Focus") + ", " + (slot + 1) + ", " + GameMenu.KeyLabel(code,vk));
                var rows = shell.RowsShown("controls");
                need(rows.IndexOf(id) == rows.IndexOf(MenuMap.KeyRows + GameMenu.Actions.Last()) + 1 && rows.IndexOf(MenuMap.KeyRows + "Sprint") == rows.IndexOf(id) + 1,code + ": Focus right after the buttons, before Sprint");
                need(key(0,0x14) != null && key(1,0) != null && shell.RowSaid(id).Contains(GameMenu.Tr(code,"bind.Focus.help")),code + ": on Caps Lock, its help");
                need(new[]{"special ability","l3 r3",GameMenu.Tr(code,"bind.Focus")}.All(asked => shell.SearchFor(asked).Contains(id)),code + ": found by its keywords");
                if (code != "fr") continue;
                key(0,0x14).RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                need(shell.ExtraBinding && shell.bindSlot == 0,"fr: a key waited for");
                shell.BindMousePressed('T');
                need(key(0,'T') != null && GameMenu.SectionField(shell.demoMouse,"keys","Focus") == "T, ","fr: Focus's new key shown");
                shell.bindAction = x; shell.bindSlot = 1;
                shell.BindMousePressed('T');
                need(Pair(shell.PadKeys()[x],GameMenu.DefaultKeys()[x][0],'T') && key(0,0) != null,"fr: its key given to X, swapped");
                ((Button)shell.RowDrawn("keys.reset").Control).RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                need(Pair(shell.PadKeys()[x],GameMenu.DefaultKeys()[x][0],GameMenu.DefaultKeys()[x][1]) && key(0,0x14) != null,"fr: every key at its default, Focus on Caps Lock again");
                shell.RowChoose("keys.context",1);
                need(shell.RowNow(id) == null,"fr: not listed in a vehicle");
            }
            string path = OverlayKey.PathIn(home);
            Directory.CreateDirectory(home);
            File.WriteAllText(path,"[keys]\nX = \"G\"\nFocus = \"T\"\nwalk = \"F\"\n[keys.vehicle]\nMouseSteer = \"H\"\n[mouse]\nenabled = false\n");
            var real = ShellIn(home,new Preferences { onboarded = true, language = "en" });
            real.ResetContextKeys();
            string text = File.ReadAllText(path);
            need(KeyContextChecks.Same(real.ContextKeys(),GameMenu.IndicaContext(0)) && Pair(GameMenu.ReadExtraKeys(text,0,"Focus"),0x14,0) && Pair(GameMenu.ReadExtraKeys(text,0,"Walk"),0,0),
                "the file: on foot at its Indica defaults, Focus too and Walk cleared");
            need(Pair(GameMenu.ReadExtraKeys(text,1,"MouseSteer"),'H',0) && GameMenu.SectionField(text,"mouse","enabled") == "false","the file: the vehicle's keys and the rest kept");
            real.keyContext = 1;
            real.ResetContextKeys();
            need(Pair(GameMenu.ReadExtraKeys(File.ReadAllText(path),1,"MouseSteer"),0,0),"the file: the vehicle at its defaults, no key to steer with the mouse");
            File.Delete(path);
        } finally {
            Motion.Still = still;
            for (int n = 0; n < variables.Length; n++) Environment.SetEnvironmentVariable(variables[n],before[n]);
        }
    }

    internal static void PadContextWindowChecks(string home) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("keyContexts: " + what); };
        const string id = "pad.context", variable = "COROQ_PAD_CONTEXTS";
        bool still = Motion.Still;
        string was = Environment.GetEnvironmentVariable(variable), held = Environment.GetEnvironmentVariable("COROQ_PAD_MAP");
        try {
            Motion.Still = true;
            Environment.SetEnvironmentVariable(variable,null);
            Environment.SetEnvironmentVariable("COROQ_PAD_MAP",null);
            foreach (string code in Locale.Codes) {
                var shell = SettingsWindow(home,code);
                var row = shell.RowDrawn(id);
                need(row != null && row.Now.Label == GameMenu.Tr(code,"menu.pad.context") && row.Now.At == 0
                    && row.Now.Labels.SequenceEqual(new[]{"on_foot","vehicle","boat","aircraft"}.Select(c => GameMenu.Tr(code,"menu.keys.context." + c))),code + ": on foot and the three vehicles, for the buttons");
                var rows = shell.RowsShown("controls");
                need(rows.IndexOf("pad.A") == rows.IndexOf(id) + 1,code + ": right before the buttons");
                need(shell.RowSaid(id).Contains(GameMenu.Tr(code,"menu.pad.context.help")) && shell.RowSaid("pad.reset").Contains(GameMenu.Tr(code,"menu.pad.reset.help"))
                    && shell.SearchFor("remap").Contains(id),code + ": the buttons' help and keywords");
            }
            var fr = SettingsWindow(home,"fr");
            Func<string> shown = () => String.Join(" ",new[]{"A","B","X","Y"}.Select(b => GameMenu.PadButtons[fr.RowNow("pad." + b).At]));
            Func<string,int> first = b => fr.RowNow("pad." + b).Rest;
            fr.RowChoose("pad.A",1);
            need(shown() == "B A X Y" && first("A") == 0,"on foot: two swapped");
            fr.RowChoose(id,1);
            need(fr.padContext == 1 && fr.demoContextPads == null && shown() == "B A X Y" && first("A") == 1 && first("X") == 2,"in a vehicle: those used on foot at first, and their default (" + shown() + ")");
            fr.RowChoose("pad.X",3);
            need(shown() == "B A Y X" && KeyContextChecks.Plays(fr.demoPad) == "B A X Y","in a vehicle: two more swapped, on foot unchanged (" + shown() + ")");
            fr.RowChoose(id,2);
            need(shown() == "B A X Y","in a boat: those used on foot");
            fr.RowChoose(id,1);
            LogicalAll<Button>(fr.RowDrawn("pad.reset").Control).First().RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
            need(shown() == "B A X Y" && fr.demoContextPads[1] == null && KeyContextChecks.Plays(fr.demoPad) == "B A X Y","in a vehicle: reset to those used on foot");
            Environment.SetEnvironmentVariable(variable,"0");
            need(fr.RowNow(id) == null && fr.PadContextNow == 0 && String.IsNullOrEmpty(fr.RowNow("pad.reset").Help),variable + "=0: no row, and nothing about it");
            Environment.SetEnvironmentVariable(variable,null);
            Environment.SetEnvironmentVariable("COROQ_PAD_MAP","0");
            need(fr.RowNow(id).Lock == GameMenu.Format(GameMenu.Tr("fr","menu.status.forced"),"COROQ_PAD_MAP"),"locked by COROQ_PAD_MAP=0");
            Environment.SetEnvironmentVariable("COROQ_PAD_MAP",null);

            string nl = ((char)10).ToString(), path = OverlayKey.PathIn(home);
            File.WriteAllText(path,"[pad]" + nl + "A = \"B\"" + nl + "B = \"A\"" + nl + "[mouse]" + nl + "enabled = false" + nl);
            var real = ShellIn(home,new Preferences { onboarded = true, language = "en" });
            real.padContext = 3;
            real.SavePadMap(GameMenu.OwnPad());
            string text = File.ReadAllText(path);
            need(text.Contains("[pad.aircraft]") && KeyContextChecks.Plays(real.PadMap(3)) == "A B X Y" && KeyContextChecks.Plays(real.PadMap(1)) == "B A X Y" && GameMenu.SectionField(text,"mouse","enabled") == "false",
                "the file: the aircraft's section written, the rest kept");
            real.SavePadMap(real.FirstPadMap(3));
            need(!File.ReadAllText(path).Contains("[pad.aircraft]") && KeyContextChecks.Plays(real.PadMap(0)) == "B A X Y","the file: the aircraft's section gone");
            File.Delete(path);
        } finally {
            Motion.Still = still;
            Environment.SetEnvironmentVariable(variable,was);
            Environment.SetEnvironmentVariable("COROQ_PAD_MAP",held);
        }
    }
}
}
