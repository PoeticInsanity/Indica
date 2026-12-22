// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    static bool SimpleTopCenter(string home) { return GameMenu.BandEnabled && OverlayKey.Field(home,"simple_top_center",true) == "true"; }
    static void RequireBand(bool ok,string detail) {
        if (!ok) throw new InvalidOperationException("simpleBand: " + detail);
    }

    internal static void SimpleBandChecks(string home) {
        const string flag = "COROQ_F9_BAND", id = "overlay.simple_top_center";
        string saved = Environment.GetEnvironmentVariable(flag);
        try {
            Environment.SetEnvironmentVariable(flag,null);
            RequireBand(GameMenu.BandEnabled,"choice visible by default");
            BandFileChecks(Path.Combine(home,"band"));
            IndependentPanelChoices(Path.Combine(home,"panel"));
            UiContext();
            Motion.Still = true;
            foreach (string code in Locale.Codes) {
                var menu = GameMenu.Texts(code);
                foreach (string key in new[]{"panel.simple_top_center","panel.help.simple_top_center"})
                    RequireBand(menu.ContainsKey(key) && !String.IsNullOrWhiteSpace(menu[key]),key + " in " + code);
                var shell = SettingsWindow(home,code);
                Func<CheckBox> control = () => {
                    var row = shell.RowDrawn(id);
                    return row == null ? null : (CheckBox)row.Control;
                };
                Environment.SetEnvironmentVariable(flag,null);
                var check = control();
                RequireBand(check != null && NameOf(check) == menu["panel.simple_top_center"] && check.IsChecked == false,"default in " + code);
                RequireBand(shell.RowSaid(id).Contains(menu["panel.help.simple_top_center"]),"help in " + code);
                shell.RowChoose(id,1);
                RequireBand(control().IsChecked == true && GameMenu.Corners[shell.RowNow("overlay.corner").At] == "top-left","preview in " + code);
                Environment.SetEnvironmentVariable(flag,"0");
                RequireBand(control() == null,"hidden in " + code);
                Environment.SetEnvironmentVariable(flag,"1");
                RequireBand(control().IsChecked == true,"preview restored in " + code);
            }
            var page = SettingsWindow(home,"en");
            foreach (string value in new[]{"false","invalid","1","\"true\""}) {
                page.demoMouse = "[overlay]\nsimple_top_center = " + value + "\n";
                RequireBand(page.RowDrawn(id).Now.At == 0,"the page reads " + value + " as off, like the game");
            }
            Console.WriteLine("simpleBand: profile, switch and " + Locale.Codes.Length + " languages OK");
        } finally { Environment.SetEnvironmentVariable(flag,saved); }
    }

    static void IndependentPanelChoices(string home) {
        const string flag = "COROQ_F9_SIMPLE_CLOSE";
        string saved = Environment.GetEnvironmentVariable(flag);
        try {
            Environment.SetEnvironmentVariable(flag,"1");
            Files.WriteAtomic(OverlayKey.PathIn(home),"[overlay]\nsimple_background = false\nsimple_close = true\nsimple_top_center = false\n");
            RequireBand(SimpleClose(home) && !SimpleTopCenter(home),"close without band");
            OverlayKey.SetField(home,"simple_top_center","true");
            OverlayKey.SetField(home,"simple_close","false");
            RequireBand(!SimpleClose(home) && SimpleTopCenter(home),"band without close");
            RequireBand(OverlayKey.Field(home,"simple_background") == "false","independent background");
        } finally { Environment.SetEnvironmentVariable(flag,saved); }
    }

    static void BandFileChecks(string home) {
        string path = OverlayKey.PathIn(home);
        const string key = "simple_top_center";
        const string fields = "corner = \"bottom-right\"\nbench_position = \"bottom-center\"\nbench_size = \"full\"\n"
            + "view = \"simple\"\ncycle_key = \"F2\"\nkey = \"Insert\"\nopacity = 55\nscale = 125\n"
            + "simple_close = true\nsimple_background = false\nfuture = 9\n[mouse]\nenabled = false\n[window]\nx = 42\n";
        RequireBand(!SimpleTopCenter(home),"absent file");
        Files.WriteAtomic(path,"[overlay]\n" + fields);
        RequireBand(!SimpleTopCenter(home),"absent field");
        foreach (string value in new[]{"false","invalid","1","\"true\""}) {
            OverlayKey.SetField(home,key,value);
            RequireBand(!SimpleTopCenter(home),"invalid or off");
        }
        Files.WriteAtomic(path,"[overlay]\nsimple_top_center = true\n" + fields);
        RequireBand(SimpleTopCenter(home),"F10 profile");
        Console.WriteLine("F10 " + Convert.ToBase64String(File.ReadAllBytes(path)));
        OverlayKey.SetField(home,"corner","\"top-right\"");
        RequireBand(SimpleTopCenter(home),"preference lost after corner write");
        string moved = fields.Replace("bottom-right","top-right");
        RequireBand(File.ReadAllText(path) == "[overlay]\nsimple_top_center = true\n" + moved,"other fields after corner write");
        Environment.SetEnvironmentVariable("COROQ_F9_BAND","0");
        OverlayKey.SetField(home,"opacity","55");
        RequireBand(!SimpleTopCenter(home) && OverlayKey.Field(home,key) == "true","disabled");
        Environment.SetEnvironmentVariable("COROQ_F9_BAND","1");
        RequireBand(SimpleTopCenter(home) && OverlayKey.LoadCycle(home) == 0x71 && OverlayKey.Load(home) == OverlayKey.Insert,"bindings");
        OverlayKey.SetField(home,key,"false");
        RequireBand(!SimpleTopCenter(home) && File.ReadAllText(path) == "[overlay]\nsimple_top_center = false\n" + moved,"back to corner");
        Console.WriteLine("LAUNCHER " + Convert.ToBase64String(File.ReadAllBytes(path)));
    }
}
}
