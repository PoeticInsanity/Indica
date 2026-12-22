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
internal static class FlightKeyChecks {
    static void Need(bool ok,string what) {
        if (!ok) throw new InvalidOperationException("flightKeys: " + what);
    }
    static int At(string action) { return Array.IndexOf(GameMenu.Actions,action); }
    static bool Pair(int[] keys,int first,int second = 0) { return keys[0] == first && keys[1] == second; }
    const int Backspace = 0x08;
    static readonly int A = GameMenu.KeyAtPlace(0x1E), D = GameMenu.KeyAtPlace(0x20), R = GameMenu.KeyAtPlace(0x13), Q = GameMenu.KeyAtPlace(0x10);
    static readonly string Section = "[keys.aircraft]" + (char)10;

    internal static void Run(string home) {
        Defaults();
        OldFiles();
        Written();
        Swapped();
        Shown();
        Texts();
        Shell.FlightKeyWindowChecks(home);
        Console.WriteLine("flightKeys: the yaw on A and D without X and B, a file that moved X or B kept as it is, the roll and fire keys unassigned, the bumpers' yaw off by default, in "
            + Locale.Codes.Length + " languages");
    }

    static bool Reads(string text,int[] left,int[] right,int[] x,int[] b) {
        var yaw = GameMenu.YawKeys(text);
        var keys = GameMenu.ReadContextKeys(text,GameMenu.Aircraft);
        return yaw[0].SequenceEqual(left) && yaw[1].SequenceEqual(right) && keys[At("X")].SequenceEqual(x) && keys[At("B")].SequenceEqual(b);
    }
    static int[] One(int vk) { return new[]{vk,0}; }

    static void Defaults() {
        Need(GameMenu.Contexts[GameMenu.Aircraft] == "aircraft" && Shell.ExtrasOf(GameMenu.Aircraft,true).SequenceEqual(
            new[]{"YawLeft","YawRight","RollLeft","RollRight","AircraftFire","MouseSteer"}),"the aircraft's own keys in F10's order");
        foreach (int context in new[]{0,1,2,4,5})
            Need(!Shell.ExtrasOf(context,true).Any(e => e != "MouseSteer" && GameMenu.FlightExtras.Contains(e)),GameMenu.Contexts[context] + ": no yaw, no roll");
        Need(!Shell.ExtrasOf(0,false).Any(e => e != "MouseSteer" && GameMenu.FlightExtras.Contains(e)),"COROQ_KEY_CONTEXTS=0: the keyboard as before");
        foreach (string text in new[]{null,"","[keys]\nX = \"Q\"\n","[keys.vehicle]\nX = \"Q\"\nB = \"E\"\n",Section + "RB = \"T\"\n"}) {
            Need(Reads(text,One(A),One(D),One(R),One(Backspace)),"the yaw on A and D, X and B elsewhere: " + text);
            foreach (string name in new[]{"RollLeft","RollRight","AircraftFire"})
                Need(Pair(GameMenu.ReadExtraKeys(text,GameMenu.Aircraft,name),0),name + " unassigned: " + text);
        }
        Need(Pair(GameMenu.ReadExtraKeys(null,1,"YawLeft"),0) && Pair(GameMenu.ReadExtraKeys(null,0,"YawRight"),0),"no yaw key out of the aircraft");
    }

    static void OldFiles() {
        Need(Reads(Section + "X = \"Q\"\nB = \"E\"\nMoveLeft = \"A\"\nMoveRight = \"D\"\n",One(0),One(0),One('Q'),One('E')),"X and B moved: the yaw stays on them");
        Need(Reads(Section + "x = \"T, A\"\n",One(0),One(D),new int[]{'T','A'},One(Backspace)),"X alone moved: the right yaw at its default");
        Need(Reads(Section + "B = \"\"\n",One(A),One(0),One(R),One(0)),"B given no key: no right yaw");
        Need(Reads(Section + "X = \"T\"\nyawleft = \"A\"\n",One('A'),One(D),One('T'),One(Backspace)),"a yaw key given: its line wins");
        Need(Reads(Section + "MoveLeft = \"A\"\n",One(A),One(D),One(R),One(Backspace)),"a key shared by the roll and the yaw stays shared");
        Need(Reads(Section + "Y = \"R\"\nMouseSteer = \"Backspace\"\n",One(A),One(D),One(0),One(0)),"X and B leave their new places to the keys in use");
        Need(Reads(Section + "X = \"R\"\nY = \"R\"\n",One(0),One(D),One('R'),One(Backspace)),"X given: its key kept");
        Need(Reads("[keys]\nY = \"R\"\n[keys.vehicle]\nY = \"Backspace\"\n",One(A),One(D),One(R),One(Backspace)),"another context's keys, not in the way");
    }

    static void Written() {
        var defaults = GameMenu.ContextDefaults(GameMenu.Aircraft);
        foreach (string text in new[]{Section + "X = \"Q\"\nMoveLeft = \"A\"\n",Section + "Y = \"R\"\n",Section + "X = \"T\"\nYawLeft = \"A\"\n",
            Section + "YawLeft = \"\"\nRollLeft = \"Z\"\nAircraftFire = \"T\"\n","[mouse]\nenabled = false\n" + Section + "yawright = \"E, F\" # mine\nB = \"\"\n"}) {
            var keys = GameMenu.ReadContextKeys(text,GameMenu.Aircraft);
            var yaw = GameMenu.YawKeys(text);
            string written = GameMenu.WithContextKeys(text,keys,GameMenu.Aircraft);
            Need(KeyContextChecks.Same(GameMenu.ReadContextKeys(written,GameMenu.Aircraft),keys) && KeyContextChecks.Same(GameMenu.YawKeys(written),yaw),"read back the same: " + text);
            Need(GameMenu.WithContextKeys(written,keys,GameMenu.Aircraft) == written,"written again the same: " + text);
            Need(new[]{"RollLeft","AircraftFire"}.All(e => GameMenu.ReadExtraKeys(written,GameMenu.Aircraft,e).SequenceEqual(GameMenu.ReadExtraKeys(text,GameMenu.Aircraft,e))),"the other keys kept: " + text);
            foreach (string name in GameMenu.YawExtras)
                Need(written.Split((char)10).Count(l => l.StartsWith(name + " = ",StringComparison.OrdinalIgnoreCase)) == 1,name + " said once: " + text);
            Need(written.Contains(String.Join("\n",GameMenu.YawComment) + "\n"),"what they are for: " + text);
            string back = GameMenu.WithContextKeys(text,defaults,GameMenu.Aircraft,GameMenu.YawDefaults());
            Need(KeyContextChecks.Same(GameMenu.ReadContextKeys(back,GameMenu.Aircraft),defaults) && KeyContextChecks.Same(GameMenu.YawKeys(back),GameMenu.YawDefaults()),"at its defaults again: " + text);
        }
        var moved = GameMenu.ContextDefaults(GameMenu.Aircraft); moved[At("X")] = One('T');
        string first = GameMenu.WithContextKeys("",moved,GameMenu.Aircraft);
        Need(Reads(first,One(A),One(D),One('T'),One(Backspace)),"X moved here for the first time: the yaw keeps its keys");
        Need(GameMenu.WithContextKeys(null,defaults,GameMenu.Aircraft) == "" && GameMenu.WithContextKeys(first,defaults,GameMenu.Aircraft) == "","at the defaults: nothing written");
        string old = "[mouse]\nenabled = false\n" + Section + "X = \"Q\"\nB = \"E\"\n";
        Need(GameMenu.WithContextKeys(old,defaults,GameMenu.Aircraft,GameMenu.YawDefaults()) == "[mouse]\nenabled = false\n","an older file's keys restored: the yaw on A and D");
        Need(GameMenu.YawKeys(GameMenu.WithContextKeys(old,defaults,GameMenu.Aircraft)).All(pair => Pair(pair,0)),"its yaw never moved by another change");
        string vehicle = GameMenu.WithContextKeys(old,GameMenu.ContextDefaults(1),1);
        Need(vehicle.Contains(Section + "X = \"Q\"\nB = \"E\"\n") && !vehicle.Contains("Yaw"),"the vehicle written: the aircraft's lines as they were");
    }

    static void Swapped() {
        var pad = GameMenu.ContextDefaults(GameMenu.Aircraft);
        int[][] after;
        string text = Shell.WithExtraKey(null,GameMenu.Aircraft,"YawLeft",0,Q,pad,out after);
        Need(Pair(GameMenu.YawKeys(text)[0],Q) && after[At("MoveLeft")][0] == A,"the roll's key given to the yaw: swapped");
        text = Shell.WithExtraKey(null,GameMenu.Aircraft,"RollLeft",0,A,pad,out after);
        Need(Pair(GameMenu.ReadExtraKeys(text,GameMenu.Aircraft,"RollLeft"),A) && Pair(GameMenu.YawKeys(text)[0],0) && Pair(GameMenu.YawKeys(text)[1],D),"the yaw's key given to the roll: taken from it");
        text = Shell.WithKeySwapped(null,GameMenu.Aircraft,null,D,'T');
        Need(Pair(GameMenu.YawKeys(text)[1],'T') && Pair(GameMenu.YawKeys(text)[0],A),"the yaw's key given to a button: the yaw takes the button's");
        string foot = "[keys]\nSprint = \"Z\"\n";
        Need(Shell.WithKeySwapped(foot,0,null,'Y','G') == foot && Pair(GameMenu.ReadExtraKeys(Shell.WithKeySwapped(foot,0,null,'Z','G'),0,"Sprint"),'G'),"on foot: the same");
    }

    static void Shown() {
        var keys = GameMenu.ContextDefaults(GameMenu.Aircraft);
        var map = GameMenu.ControlMap("en",keys,0xA4,GameMenu.YawKeys(null));
        int buttons = GameMenu.Actions.Length;
        Need(map.Count == buttons + 3 && map[buttons].Key == "Yaw left" && map[buttons].Value == GameMenu.KeyLabel(A) && map[buttons + 1].Key == "Yaw right"
            && map[buttons + 1].Value == GameMenu.KeyLabel(D) && map.Last().Key == GameMenu.Tr("en","menu.keys.native.pressure"),"the aircraft's map: its yaw after the buttons, the gauge last");
        Need(!GameMenu.ReadBumperYaw(null) && !GameMenu.ReadBumperYaw("[pad]\nignore_kbm = true\n") && !GameMenu.ReadBumperYaw("[pad]\nbumper_yaw = maybe\n")
            && GameMenu.ReadBumperYaw("[pad]\nBumper_Yaw = on\n") && !GameMenu.ReadBumperYaw("[mouse]\nbumper_yaw = true\n"),"the bumpers' yaw: off unless asked");
        Need(GameMenu.ReadBumperYaw(GameMenu.WithPad("[pad]\nbumper_yaw = true\n",new[]{1,0,2,3,4,5,6,7,8,9,10,11,12,13,14,15})),"the buttons written: the bumpers' yaw kept");
        string native = Environment.GetEnvironmentVariable("COROQ_NATIVE_KBM"), flight = Environment.GetEnvironmentVariable("COROQ_FLIGHT_YAW");
        try {
            Environment.SetEnvironmentVariable("COROQ_NATIVE_KBM",null);
            Environment.SetEnvironmentVariable("COROQ_FLIGHT_YAW",null);
            bool on = GameMenu.FlightYawOff == null;
            Environment.SetEnvironmentVariable("COROQ_FLIGHT_YAW"," Off ");
            string own = GameMenu.FlightYawOff;
            Environment.SetEnvironmentVariable("COROQ_NATIVE_KBM","0");
            Need(on && own == "COROQ_FLIGHT_YAW" && GameMenu.FlightYawOff == "COROQ_NATIVE_KBM","COROQ_FLIGHT_YAW and COROQ_NATIVE_KBM");
        } finally {
            Environment.SetEnvironmentVariable("COROQ_NATIVE_KBM",native);
            Environment.SetEnvironmentVariable("COROQ_FLIGHT_YAW",flight);
        }
    }

    static void Texts() {
        var keys = GameMenu.FlightExtras.Take(5).SelectMany(e => new[]{"bind." + e,"bind." + e + ".help"}).Concat(new[]{"menu.pad.bumper_yaw","menu.pad.bumper_yaw.help"}).ToArray();
        foreach (string code in Locale.Codes) {
            var texts = GameMenu.Texts(code);
            foreach (string key in keys.Concat(new[]{"search.menu.pad.bumper_yaw"})) {
                string said;
                Need(texts.TryGetValue(key,out said) && !String.IsNullOrWhiteSpace(said) && (code == "en" || said != GameMenu.Text("en",key)),code + ": " + key);
            }
            Need(keys.Select(k => texts[k]).Distinct().Count() == keys.Length,code + ": each its own words");
        }
    }
}

internal sealed partial class Shell {
    internal static void FlightKeyWindowChecks(string home) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("flightKeys: " + what); };
        bool still = Motion.Still;
        var variables = new[]{"COROQ_KEY_CONTEXTS","COROQ_KEY_BINDINGS","COROQ_NATIVE_KBM","COROQ_FLIGHT_YAW","COROQ_PAD_MAP"};
        var before = variables.Select(Environment.GetEnvironmentVariable).ToArray();
        int moveLeft = Array.IndexOf(GameMenu.Actions,"MoveLeft"), rb = Array.IndexOf(GameMenu.Actions,"RB");
        int a = GameMenu.KeyAtPlace(0x1E), q = GameMenu.KeyAtPlace(0x10);
        try {
            Motion.Still = true;
            foreach (string variable in variables) Environment.SetEnvironmentVariable(variable,null);
            foreach (string code in Locale.Codes) {
                var p = new Preferences { onboarded = true, language = code };
                var shell = new Shell(home,p,true);
                shell.hardware = Hardware.Sample();
                shell.current = p.library[0]; shell.page = "details"; shell.detailsTab = "settings";
                shell.demoGraphics = GraphicsSettings.Defaults();
                shell.gamePage = 5; shell.advancedOpen.Add(5);
                shell.demoNativeEnabled = true;
                shell.keyContext = GameMenu.Aircraft;
                Action build = () => {
                    shell.RenderPage(false);
                    need(shell.lastPageFailure == null && shell.locale.Code == code,code + ": the controls page built (" + (shell.lastPageFailure == null ? "" : shell.lastPageFailure.Message) + ")");
                };
                Func<string,int,int,Button> key = (action,slot,vk) => Logical(shell.sectionHost).OfType<Button>()
                    .FirstOrDefault(b => NameOf(b) == GameMenu.Tr(code,"bind." + action) + ", " + (slot + 1) + ", " + GameMenu.KeyLabel(vk));
                string label = GameMenu.Tr(code,"menu.pad.bumper_yaw");
                Func<CheckBox> option = () => Logical(shell.sectionHost).OfType<CheckBox>().Single(c => NameOf(c) == label);
                build();
                need(key("YawLeft",0,a) != null && key("YawRight",0,GameMenu.KeyAtPlace(0x20)) != null && key("X",0,GameMenu.KeyAtPlace(0x13)) != null && key("B",0,0x08) != null,
                    code + ": the yaw's keys and the buttons'");
                need(new[]{"RollLeft","RollRight","AircraftFire"}.All(e => key(e,0,0) != null && key(e,1,0) != null),code + ": the roll and fire keys without a key");
                need(Logical(shell.sectionHost).OfType<StackPanel>().Any(s => NameOf(s) == GameMenu.Tr(code,"bind.YawLeft") + ", " + GameMenu.KeyLabel(a)),code + ": the yaw in the control map");
                need(option().IsChecked == false && option().IsEnabled,code + ": the bumpers' yaw off at first");
                need(SearchMatches("lb rb",shell.SearchTexts(label,null,null)),code + ": found by its keywords");
                if (code != "fr") continue;
                need(SearchMatches("helicoptere lacet",shell.SearchTexts(label,null,null)),"fr: found by its French keywords");
                var bumpers = option(); bumpers.IsChecked = true; bumpers.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                need(GameMenu.ReadBumperYaw(shell.demoMouse),"fr: the bumpers' yaw asked");
                build();
                need(option().IsChecked == true,"fr: its choice shown");
                Environment.SetEnvironmentVariable("COROQ_FLIGHT_YAW","0");
                build();
                need(option().IsChecked == false && !option().IsEnabled && Logical(shell.sectionHost).OfType<TextBlock>().Any(t => t.Text == GameMenu.Format(GameMenu.Tr(code,"menu.status.forced"),"COROQ_FLIGHT_YAW")),
                    "fr: locked by COROQ_FLIGHT_YAW=0");
                Environment.SetEnvironmentVariable("COROQ_FLIGHT_YAW",null);
                build();
                key("YawLeft",0,a).RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                need(shell.ExtraBinding && shell.bindSlot == 0,"fr: a key waited for");
                shell.BindMousePressed(0x05);
                build();
                need(key("YawLeft",0,0x05) != null && key("YawRight",0,GameMenu.KeyAtPlace(0x20)) != null,"fr: the yaw's new key shown");
                need(shell.PressureRefusal(0x05) == shell.T("nativeKeyHeld",GameMenu.Tr(code,"bind.YawLeft"),GameMenu.Tr(code,"menu.keys.context.aircraft")),"fr: the yaw's key, refused for the gauge");
                shell.bindAction = rb; shell.bindSlot = 1;
                shell.BindMousePressed(0x05);
                build();
                need(key("RB",1,0x05) != null && key("YawLeft",0,0x20) != null,"fr: the yaw's key given to a button: swapped");
                var reset = Logical(shell.sectionHost).OfType<Button>().Single(b => NameOf(b) == GameMenu.Tr(code,"menu.keys.reset"));
                reset.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                build();
                need(key("YawLeft",0,a) != null && key("RB",1,0x20) != null && GameMenu.ReadBumperYaw(shell.demoMouse),"fr: every key at its default, the controller's option kept");
            }
            string path = OverlayKey.PathIn(home), old = "[keys.aircraft]\nX = \"T\"\nB = \"G\"\n[mouse]\nenabled = false\n";
            Directory.CreateDirectory(home);
            File.WriteAllText(path,old);
            var real = ShellIn(home,new Preferences { onboarded = true, language = "en" });
            real.keyContext = GameMenu.Aircraft;
            need(GameMenu.YawKeys(real.OverlayText()).All(pair => pair[0] == 0),"an older file: its yaw on X and B");
            var keys = real.ContextKeys();
            GameMenu.Bind(keys,moveLeft,1,0x05);
            real.SaveContextKeys(keys);
            string text = File.ReadAllText(path);
            need(GameMenu.YawKeys(text).All(pair => pair[0] == 0) && KeyContextChecks.Same(GameMenu.ReadContextKeys(text,GameMenu.Aircraft),keys) && GameMenu.SectionField(text,"mouse","enabled") == "false",
                "an older file, another key given: its yaw stays on X and B");
            real.ResetContextKeys();
            text = File.ReadAllText(path);
            need(text == "[mouse]\nenabled = false\n" && GameMenu.YawKeys(text)[0][0] == a && GameMenu.ReadContextKeys(text,GameMenu.Aircraft)[moveLeft][0] == q,"its keys restored: the yaw on A and D");
            File.Delete(path);
        } finally {
            Motion.Still = still;
            for (int n = 0; n < variables.Length; n++) Environment.SetEnvironmentVariable(variables[n],before[n]);
        }
    }
}
}
