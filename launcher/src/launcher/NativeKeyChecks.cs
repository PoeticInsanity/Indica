// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;

namespace Coroq {
internal static class NativeKeyChecks {
    static void Need(bool ok,string what) {
        if (!ok) throw new InvalidOperationException("nativeKeys: " + what);
    }
    static int At(string action) { return Array.IndexOf(GameMenu.Actions,action); }
    const int LAlt = 0xA4, RAlt = 0xA5, CapsLock = 0x14;

    internal static void Run(string home) {
        Defaults();
        Section();
        Holders();
        Switch();
        Texts();
        Map();
        Shell.NativeKeyWindowChecks(home);
        Console.WriteLine("nativeKeys: the gauge on Left Alt by default, [keys.native] read and written as the engine does, a context's key refused, the control map, the controls page");
    }

    static void Defaults() {
        Need(GameMenu.PressureDefault == LAlt && GameMenu.KeyName(GameMenu.PressureDefault) == "LAlt","the gauge's key: Left Alt by default");
        Need(GameMenu.ReadPressure(null) == LAlt && GameMenu.ReadPressure("") == LAlt && GameMenu.ReadPressure("[keys]\nA = \"Enter\"\n") == LAlt,"no section: Left Alt");
        Need(GameMenu.NativeText(LAlt) == null && GameMenu.WithNativeKeys(null,LAlt) == "","nothing written at the default");
        Need(GameMenu.ParseKey("LAlt") == LAlt && GameMenu.ParseKey("RAlt") == RAlt && GameMenu.ParseKey("CapsLock") == CapsLock,"the keys' names, [keys]'s");
        Need(GameMenu.KeyHolder(GameMenu.AllContextKeys(null,true),LAlt) == null,"Left Alt in no context's defaults");
    }

    static void Section() {
        string nl = ((char)10).ToString();
        string head = "[overlay]" + nl + "key = \"Insert\"" + nl + "[keys]" + nl + "X = \"G\"" + nl + "[keys.vehicle]" + nl + GameMenu.ContextComment + nl + "RB = \"Mouse1, Mouse4\"" + nl;
        string tail = "[keys.submarine]" + nl + "RT = \"K\"" + nl + "[mouse]" + nl + "enabled = false" + nl + "[pad]" + nl + "A = \"B\"" + nl + "[window]" + nl + "x = 42" + nl;
        string file = head + "[keys.native]" + nl + GameMenu.NativeComment + nl + "pressure = \"RAlt\" # mine" + nl + tail;
        Need(GameMenu.ReadPressure(file) == RAlt,"the section read");
        Need(GameMenu.ReadPressure("[keys.native]" + nl + "pressure = \"\"" + nl) == 0,"\"\": no key");
        Need(GameMenu.ReadPressure("[keys.native]" + nl + "pressure = \"Nonsense\"" + nl) == LAlt,"a word the engine does not know: Left Alt");
        Need(GameMenu.ReadPressure("[keys.native]" + nl + "Pressure = \"capslock\"" + nl + "pressure = \"RAlt\"" + nl) == RAlt
            && GameMenu.ReadPressure("[keys.native]" + nl + "Pressure = \"capslock\"" + nl) == CapsLock,"any case, the last line");
        Need(GameMenu.ReadPressure("[keys]" + nl + "pressure = \"RAlt\"" + nl + "[keys.natives]" + nl + "pressure = \"RAlt\"" + nl) == LAlt,"another section never read");
        string section = GameMenu.NativeText(CapsLock);
        Need(section == "[keys.native]" + nl + GameMenu.NativeComment + nl + "pressure = \"CapsLock\"" + nl,"written after the engine's comment");
        Need(GameMenu.NativeText(0) == "[keys.native]" + nl + GameMenu.NativeComment + nl + "pressure = \"\"" + nl,"no key written \"\"");
        string written = GameMenu.WithNativeKeys(file,CapsLock);
        Need(GameMenu.ReadPressure(written) == CapsLock && GameMenu.WithNativeKeys(written,CapsLock) == written,"read back the same, written again the same");
        Need(written.EndsWith(section) && written.Split((char)10).Count(l => l.Trim() == "[keys.native]") == 1,"one section, last");
        Need(written.Contains(head) && written.Contains(tail) && KeyContextChecks.Same(GameMenu.ReadKeys(written),GameMenu.ReadKeys(file))
            && KeyContextChecks.Same(GameMenu.ReadContextKeys(written,1),GameMenu.ReadContextKeys(file,1)) && GameMenu.SectionField(written,"mouse","enabled") == "false"
            && GameMenu.SectionField(written,"window","x") == "42" && GameMenu.ReadPad(written)[0] == 1 && OverlayKey.Read(written) == OverlayKey.Insert,
            "the rest of the file as it was");
        string back = GameMenu.WithNativeKeys(written,LAlt);
        Need(!back.Contains("[keys.native]") && !back.Contains(GameMenu.NativeComment) && GameMenu.ReadPressure(back) == LAlt && back.Contains(head) && back.Contains(tail),
            "at the default again: the section gone, the rest kept");
        Need(GameMenu.WithNativeKeys("",0) == GameMenu.NativeText(0),"no file: the section alone");
        var mine = GameMenu.DefaultKeys(); mine[At("Y")] = new[]{0x47,0};
        var flying = GameMenu.ContextDefaults(3); flying[At("RB")] = new[]{0x01,0};
        var others = new[]{GameMenu.WithKeys(written,mine),GameMenu.WithContextKeys(written,flying,3),GameMenu.WithLayout(written,0),
            GameMenu.WithSectionField(written,"mouse","enabled","true"),GameMenu.WithPad(written,new[]{1,0,2,3,4,5,6,7,8,9,10,11,12,13,14,15}),OverlayKey.Merge(written,0x71)};
        foreach (string other in others)
            Need(GameMenu.ReadPressure(other) == CapsLock && other.Contains(section),"another section written: the gauge's kept");
        Need(KeyContextChecks.Same(GameMenu.ReadKeys(others[0]),mine) && KeyContextChecks.Same(GameMenu.ReadContextKeys(others[1],3),flying),"on foot's and the aircraft's written");
    }

    static void Holders() {
        string nl = ((char)10).ToString();
        string file = "[keys.vehicle]" + nl + "X = \"CapsLock\"" + nl + "[keys.aircraft]" + nl + "A = \"RAlt\"" + nl;
        var all = GameMenu.AllContextKeys(file,true);
        Need(all.Length == GameMenu.Contexts.Length && GameMenu.AllContextKeys(file,false).Length == 1,"every context's keys, on foot's alone with the contexts off");
        var vehicle = GameMenu.KeyHolder(all,CapsLock);
        Need(vehicle != null && vehicle[0] == 1 && vehicle[1] == At("X"),"a vehicle's key: the vehicle's X");
        var aircraft = GameMenu.KeyHolder(all,RAlt);
        Need(aircraft != null && aircraft[0] == 3 && aircraft[1] == At("A"),"an aircraft's key: the aircraft's A");
        var space = GameMenu.KeyHolder(all,0x20);
        Need(space != null && space[0] == 0 && space[1] == At("A"),"Space: on foot's A first");
        Need(GameMenu.KeyHolder(GameMenu.AllContextKeys(file,false),CapsLock) == null && GameMenu.KeyHolder(all,LAlt) == null && GameMenu.KeyHolder(all,0) == null,
            "a key no context has, or none (legacy file keeps the stock Action baseline)");
    }

    static void Switch() {
        string before = Environment.GetEnvironmentVariable("COROQ_NATIVE_KBM");
        try {
            var said = new Dictionary<string,bool> { {"0",false}, {" 0 ",false}, {"off",false}, {"OFF",false}, {" Off ",false}, {"1",true}, {"on",true}, {"",true}, {"false",true}, {"00",true} };
            foreach (var pair in said) {
                Environment.SetEnvironmentVariable("COROQ_NATIVE_KBM",pair.Key);
                Need(GameMenu.NativeOn == pair.Value,"COROQ_NATIVE_KBM=\"" + pair.Key + "\"");
            }
            Environment.SetEnvironmentVariable("COROQ_NATIVE_KBM",null);
            Need(GameMenu.NativeOn,"COROQ_NATIVE_KBM absent: on");
        } finally { Environment.SetEnvironmentVariable("COROQ_NATIVE_KBM",before); }
    }

    static void Texts() {
        var keys = new[]{"menu.keys.native","menu.keys.native.help","menu.keys.native.pressure","menu.keys.native.pressure.help","menu.keys.map","search.menu.keys.native"};
        var fr = new[]{"Clavier-souris natif","Chaque touche déclenche directement les actions du jeu, selon la situation.","Jauge de pression",
            "Appui bref\u00a0: la jauge s’ouvre et la souris règle la pression des gâchettes. Appui long\u00a0: la pression se règle tant que la touche est enfoncée.","Schéma des commandes",
            "clavier, souris, natif, pression, jauge, gâchette, alt"};
        var en = new[]{"Native keyboard and mouse","Each key triggers the game’s own actions, depending on what you are doing.","Pressure gauge",
            "Tap: the gauge opens and the mouse sets the triggers’ pressure. Hold: adjust while held.","Control map","keyboard, mouse, native, pressure, gauge, trigger, alt"};
        for (int i = 0; i < keys.Length; i++) {
            Need(GameMenu.Text("fr",keys[i]) == fr[i],"fr: " + keys[i] + " as the engine says it");
            Need(GameMenu.Text("en",keys[i]) == en[i],"en: " + keys[i] + " as the engine says it");
        }
        foreach (string code in Locale.Codes) {
            var texts = GameMenu.Texts(code);
            for (int i = 0; i < keys.Length; i++) {
                string said;
                Need(texts.TryGetValue(keys[i],out said) && !String.IsNullOrWhiteSpace(said),code + ": " + keys[i]);
                Need(code == "en" || keys[i].StartsWith("search.",StringComparison.Ordinal) || said != en[i],code + ": " + keys[i] + " translated");
            }
            string held;
            Need(new Locale(code).Strings.TryGetValue("nativeKeyHeld",out held) && held.Contains("{0}") && held.Contains("{1}"),code + ": nativeKeyHeld");
        }
    }

    static void Map() {
        string nl = ((char)10).ToString();
        string file = "[keys.vehicle]" + nl + "RB = \"Mouse1, Mouse4\"" + nl + "[keys.native]" + nl + "pressure = \"CapsLock\"" + nl;
        int rb = At("RB");
        var vehicle = GameMenu.ControlMap("fr",GameMenu.ReadContextKeys(file,1),GameMenu.ReadPressure(file));
        var foot = GameMenu.ControlMap("fr",GameMenu.ReadContextKeys(file,0),GameMenu.ReadPressure(file));
        string given = GameMenu.KeyLabel("fr",0x01) + ", " + GameMenu.KeyLabel("fr",0x05);
        Need(vehicle.Count == GameMenu.Actions.Length + 1 && Enumerable.Range(0,GameMenu.Actions.Length).All(a => vehicle[a].Key == GameMenu.Tr("fr","bind." + GameMenu.Actions[a])),
            "the 24 functions in the rows' order");
        Need(vehicle[GameMenu.Actions.Length].Key == "Jauge de pression" && vehicle[GameMenu.Actions.Length].Value == GameMenu.KeyLabel("fr",CapsLock),"the gauge's key last");
        Need(vehicle[rb].Value == given && given == "Clic gauche, Souris 4","the vehicle: the key given in its map");
        Need(foot[rb].Value == GameMenu.KeysLabel("fr",GameMenu.DefaultKeys()[rb]) && foot[rb].Value != given,"on foot: the vehicle's key not in its map");
        Need(GameMenu.KeysLabel("en",new[]{0,0}) == "—" && GameMenu.KeysLabel("en",new[]{0,0x0D}) == "Enter" && GameMenu.KeysLabel("fr",new[]{0x20,0x0D}) == "Espace, Entrée","a place's keys as the map says them");
        Need(GameMenu.ControlMap("en",GameMenu.ContextDefaults(3),0).Last().Value == "—","no gauge key: the dash");
    }
}

internal sealed partial class Shell {
    internal static void NativeKeyWindowChecks(string home) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("nativeKeys: " + what); };
        bool still = Motion.Still;
        string nativeWas = Environment.GetEnvironmentVariable("COROQ_NATIVE_KBM"), contextsWas = Environment.GetEnvironmentVariable("COROQ_KEY_CONTEXTS"),
            bindingsWas = Environment.GetEnvironmentVariable("COROQ_KEY_BINDINGS");
        const string id = "keys.native.pressure";
        Action<Button> click = b => b.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
        int rb = Array.IndexOf(GameMenu.Actions,"RB"), x = Array.IndexOf(GameMenu.Actions,"X");
        try {
            Motion.Still = true;
            Environment.SetEnvironmentVariable("COROQ_NATIVE_KBM",null);
            Environment.SetEnvironmentVariable("COROQ_KEY_CONTEXTS",null);
            Environment.SetEnvironmentVariable("COROQ_KEY_BINDINGS",null);
            foreach (string code in Locale.Codes) {
                var shell = SettingsWindow(home,code);
                need(shell.locale.Code == code,code + ": the window in its language (" + shell.locale.Code + ")");
                shell.demoNativeEnabled = true;
                string gauge = GameMenu.Tr(code,"menu.keys.native.pressure");
                Func<int,string> named = vk => gauge + ", " + GameMenu.KeyLabel(code,vk);
                Func<Button> key = () => LogicalAll<Button>(shell.RowDrawn(id).Control).Single();
                Func<List<string>> map = () => {
                    var help = shell.RowSaid(id); var facts = shell.pane.Rows[id].Now.Facts;
                    int first = facts.Count > 0 ? help.IndexOf(facts[0][0]) : 0;
                    need(first > 0 && help[first - 1] == GameMenu.Tr(code,"menu.keys.map") && help.Skip(first).Take(facts.Count * 2).SequenceEqual(facts.SelectMany(f => f.Take(2))),
                        code + ": the map in the gauge's help, under its name (" + String.Join(" | ",help.Take(6)) + ")");
                    return facts.Select(f => f[0] + ", " + f[1]).ToList();
                };
                var rows = shell.RowsShown("controls");
                int at = rows.IndexOf(id);
                need(at > 0 && rows[at - 1] == "keys.native.enabled" && rows.LastIndexOf(id) == at,code + ": the gauge after the switch (" + String.Join(" | ",rows.Skip(Math.Max(0,at - 1)).Take(3)) + ")");
                need(shell.RowSaid("keys.native.enabled").Contains(GameMenu.Tr(code,"menu.keys.native.help")) && shell.RowSaid(id).Contains(GameMenu.Tr(code,"menu.keys.native.pressure.help")),code + ": the helps");
                var shown = key();
                need(NameOf(shown) == named(GameMenu.PressureDefault) && LogicalTexts(shown).Single() == GameMenu.Tr(code,"key.lalt") && shown.IsEnabled,code + ": Left Alt shown (" + NameOf(shown) + ")");
                var footDefaults = GameMenu.ControlMap(code,GameMenu.IndicaKeys(),GameMenu.PressureDefault).Select(l => l.Key + ", " + l.Value).ToList();
                need(map().SequenceEqual(footDefaults),code + ": on foot's map (" + String.Join(" | ",map().Take(3)) + ")");
                need(shell.SearchFor("gauge").Contains(id) && shell.SearchFor("alt").Contains(id),code + ": found by its keywords");
                if (code != "fr") continue;
                need(shell.SearchFor("jauge").Contains(id) && shell.SearchFor("gachette").Contains(id),"fr: found by its French keywords");
                shell.RowChoose("keys.context",1);
                var vehicleDefaults = GameMenu.ControlMap(code,GameMenu.IndicaContext(1),GameMenu.PressureDefault).Select(l => l.Key + ", " + l.Value).ToList();
                need(shell.keyContext == 1 && map().SequenceEqual(vehicleDefaults),"fr: the vehicle's map");
                var second = LogicalAll<Button>(shell.RowDrawn("keys.RB").Control).FirstOrDefault(b => NameOf(b) == GameMenu.Tr(code,"bind.RB") + ", 2, " + GameMenu.KeyLabel(code,GameMenu.ParseKey("Q")));
                need(second != null,"fr: the vehicle's RB, second place (Q on Indica)");
                click(second);
                shell.BindMousePressed(0x05);
                string given = GameMenu.Tr(code,"bind.RB") + ", " + GameMenu.KeyLabel(code,0x01) + ", " + GameMenu.KeyLabel(code,0x05);
                need(map()[rb] == given,"fr: the key given in the vehicle's map (" + map()[rb] + ")");
                shell.RowChoose("keys.context",0);
                need(shell.keyContext == 0 && map()[rb] == footDefaults[rb] && !map().Contains(given),"fr: not in on foot's map (" + map()[rb] + ")");
                click(key());
                need(shell.bindAction == PressureBind && shell.RowSaid(id).Contains(shell.T("bindKeyHint")) && LogicalTexts(key()).Single() == shell.T("pressKey"),"fr: the gauge's key waited for");
                shell.PressurePressed(0x20);
                string onFoot = shell.T("nativeKeyHeld",GameMenu.Tr(code,"bind.A"),GameMenu.Tr(code,"menu.keys.context.on_foot"));
                need(shell.bindNote == onFoot && shell.bindAction == PressureBind && shell.demoPressure == GameMenu.PressureDefault && shell.RowSaid(id).Contains(onFoot),
                    "fr: Space refused, on foot's A (" + shell.bindNote + ")");
                int lights = GameMenu.KeyAtPlace(0x23);
                shell.PressurePressed(lights);
                string inVehicle = shell.T("nativeKeyHeld",GameMenu.Tr(code,"bind.B"),GameMenu.Tr(code,"menu.keys.context.vehicle"));
                need(shell.bindNote == inVehicle && shell.bindAction == PressureBind && shell.demoPressure == GameMenu.PressureDefault,"fr: H refused, the vehicle's lights (" + shell.bindNote + ")");
                shell.PressurePressed(0x79);
                need(shell.bindNote == shell.T("bindRefused_panel") && shell.bindAction == PressureBind,"fr: F10 refused, the panel's");
                shell.BindMousePressed(0x02);
                need(shell.bindAction == PressureBind && shell.demoPressure == GameMenu.PressureDefault,"fr: the right button refused, on foot's aim");
                shell.PressurePressed(0x14);
                string chordHeld = shell.T("nativeKeyHeld",GameMenu.Tr(code,"bind.LS"),GameMenu.Tr(code,"menu.keys.context.on_foot"));
                need(shell.bindAction == PressureBind && shell.bindNote == chordHeld && shell.demoPressure == GameMenu.PressureDefault,
                    "fr: Caps Lock refused, on foot's LS/RS chord (" + shell.bindNote + ")");
                shell.PressurePressed(0xA5);
                need(shell.bindAction == -1 && shell.bindNote == null && shell.demoPressure == 0xA5,"fr: Right Alt taken");
                Func<Button> back = () => { shell.RowSaid(id); return LogicalAll<Button>(shell.pane.Help).FirstOrDefault(b => NameOf(b) == shell.T("settingsBack")); };
                need(NameOf(key()) == named(0xA5) && back() != null && map().Last() == named(0xA5),"fr: Right Alt shown, in the map, the default one click away");
                click(back());
                need(shell.demoPressure == GameMenu.PressureDefault,"fr: back to Left Alt");
                need(NameOf(key()) == named(GameMenu.PressureDefault) && back() == null,"fr: at the default, no way back");
                click(key());
                shell.PressureKey(Key.Delete);
                need(shell.bindAction == -1 && shell.demoPressure == 0,"fr: Delete, no key");
                need(NameOf(key()) == named(0) && LogicalTexts(key()).Single() == GameMenu.KeyLabel(code,0) && map().Last() == named(0),"fr: no key shown (" + NameOf(key()) + ")");
                click(key());
                shell.PressureKey(Key.Escape);
                need(shell.bindAction == -1 && shell.demoPressure == 0,"fr: Escape gives up");
                click(key());
                shell.RowChoose("keys.context",2);
                need(shell.bindAction == -1 && shell.keyContext == 2 && shell.demoPressure == 0,"fr: another context gives up the gauge's wait");
                shell.demoPressure = GameMenu.PressureDefault; shell.keyContext = 0;
                Environment.SetEnvironmentVariable("COROQ_KEY_BINDINGS","0");
                string forced = GameMenu.Format(GameMenu.Tr(code,"menu.status.forced"),"COROQ_KEY_BINDINGS");
                need(NameOf(key()) == named(GameMenu.PressureDefault) && !key().IsEnabled && shell.RowNow(id).Lock == forced && shell.RowSaid(id).Contains(forced),"fr: locked by COROQ_KEY_BINDINGS=0");
                Environment.SetEnvironmentVariable("COROQ_KEY_BINDINGS",null);
                Environment.SetEnvironmentVariable("COROQ_NATIVE_KBM","0");
                rows = shell.RowsShown("controls");
                need(!rows.Contains(id) && !rows.Contains("keys.native.enabled") && rows.Contains("keys.reset") && rows.Contains("keys.context"),"fr: COROQ_NATIVE_KBM=0, no gauge and no map");
                Environment.SetEnvironmentVariable("COROQ_NATIVE_KBM",null);
            }
            string nl = ((char)10).ToString(), path = OverlayKey.PathIn(home);
            File.WriteAllText(path,"[keys]" + nl + "X = \"G\"" + nl + "[keys.vehicle]" + nl + "RB = \"Mouse1, Mouse4\"" + nl + "[mouse]" + nl + "enabled = false" + nl);
            var real = ShellIn(home,new Preferences { onboarded = true, language = "en" });
            need(real.PressureNow() == GameMenu.PressureDefault,"the file: Left Alt");
            need(real.PressureRefusal(0x47) == real.T("nativeKeyHeld",GameMenu.Tr("en","bind.X"),GameMenu.Tr("en","menu.keys.context.on_foot"))
                && real.PressureRefusal(0x91) == null,"the file (legacy stock baseline): G refused (on foot's X), Scroll Lock free");
            real.SavePressure(0x91);
            string text = File.ReadAllText(path);
            need(GameMenu.ReadPressure(text) == 0x91 && real.PressureNow() == 0x91 && text.EndsWith(GameMenu.NativeText(0x91)) && GameMenu.ReadKeys(text)[x][0] == 0x47
                && KeyContextChecks.Same(GameMenu.ReadContextKeys(text,1),real.KeysIn(1)) && real.KeysIn(1)[rb][1] == 0x05 && GameMenu.SectionField(text,"mouse","enabled") == "false",
                "the file: [keys.native] written, the rest kept");
            real.SavePressure(GameMenu.PressureDefault);
            text = File.ReadAllText(path);
            need(!text.Contains("[keys.native]") && GameMenu.ReadKeys(text)[x][0] == 0x47 && real.KeysIn(1)[rb][1] == 0x05,"the file: at the default, the section gone");
            File.Delete(path);
        } finally {
            Motion.Still = still;
            Environment.SetEnvironmentVariable("COROQ_NATIVE_KBM",nativeWas);
            Environment.SetEnvironmentVariable("COROQ_KEY_CONTEXTS",contextsWas);
            Environment.SetEnvironmentVariable("COROQ_KEY_BINDINGS",bindingsWas);
        }
    }
}
}
