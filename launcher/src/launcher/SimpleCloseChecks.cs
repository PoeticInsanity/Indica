// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;
using System.Text;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal static void SimpleCloseChecks(string home) {
        UiContext();
        const string flag = "COROQ_F9_SIMPLE_CLOSE", id = "overlay.simple_close", binding = "overlay.cycle_key";
        string before = Environment.GetEnvironmentVariable(flag);
        bool motion = Motion.Still;
        try {
            Motion.Still = true;
            Environment.SetEnvironmentVariable(flag,null);
            RequireSimpleClose(OverlayKey.SimpleCloseEnabled,"choice visible by default");
            SimpleCloseFile(home);
            foreach (string code in Locale.Codes) {
                var shell = SettingsWindow(home,code);
                shell.demoCycle = 0x71;
                foreach (string key in new[]{"panel.simple_close","panel.help.simple_close","panel.help.direct_cycle"})
                    RequireSimpleClose(!String.IsNullOrWhiteSpace(shell.M(key)) && shell.M(key) != key,code + " " + key);
                Func<CheckBox> choice = () => {
                    var row = shell.RowDrawn(id);
                    return row == null ? null : (CheckBox)row.Control;
                };
                Func<string,bool> hint = key => shell.RowSaid(binding).Contains(shell.M(key));
                Environment.SetEnvironmentVariable(flag,null);
                var toggle = choice();
                RequireSimpleClose(toggle != null && NameOf(toggle) == shell.M("panel.simple_close") && toggle.IsChecked == false,code + " unchecked");
                RequireSimpleClose(shell.RowSaid(id).Contains(shell.M("panel.help.simple_close")),code + " help");
                shell.RowChoose(id,1);
                RequireSimpleClose(GameMenu.SectionField(shell.demoMouse,"overlay","simple_close") == "true" && choice().IsChecked == true,code + " click");
                RequireSimpleClose(hint("panel.help.direct_cycle") && LogicalTexts(shell.RowDrawn(binding).Control).Contains("F2"),code + " direct hint and binding");
                shell.RowPick("overlay.view",shell.M("panel.adv.views.1"));
                RequireSimpleClose(choice().IsChecked == true && hint("panel.help.cycle_key"),code + " advanced first");
                shell.RowPick("overlay.view",shell.M("panel.adv.views.0"));
                RequireSimpleClose(hint("panel.help.direct_cycle"),code + " simple again");
                Environment.SetEnvironmentVariable(flag,"0");
                RequireSimpleClose(choice() == null && hint("panel.help.cycle_key"),code + " rollback");
            }
            Environment.SetEnvironmentVariable(flag,null);
            var page = SettingsWindow(home,"en");
            foreach (string value in new[]{"false","invalid","1","\"true\""}) {
                page.demoMouse = "[overlay]\nsimple_close = " + value + "\n";
                RequireSimpleClose(page.RowDrawn(id).Now.At == 0,"the page reads " + value + " as off, like the game");
            }
        } finally {
            Motion.Still = motion;
            Environment.SetEnvironmentVariable(flag,before);
        }
        Console.WriteLine("simpleClose: profile round trip, binding, switch and " + Locale.Codes.Length + " languages OK");
    }

    static bool SimpleClose(string home) { return OverlayKey.SimpleCloseEnabled && OverlayKey.Field(home,"simple_close",true) == "true"; }
    static void RequireSimpleClose(bool ok,string what) {
        if (!ok) throw new InvalidOperationException("simpleClose: " + what);
    }

    static void SimpleCloseFile(string home) {
        string path = OverlayKey.PathIn(home);
        foreach (string value in new[]{"false","invalid","1","\"true\""}) {
            File.WriteAllText(path,"[overlay]\nsimple_close = " + value + "\n");
            RequireSimpleClose(!SimpleClose(home),"expected off for " + value);
        }
        File.WriteAllText(path,"[window]\nsimple_close = true\n");
        RequireSimpleClose(!SimpleClose(home),"missing field");
        const string f10 = "[overlay]\nsimple_close = true\nview = \"simple\"\ncycle_key = \"F2\"\nkey = \"Insert\"\n"
            + "opacity = 55\nsimple_background = false\nfuture = 9\n[mouse]\nenabled = false\n[window]\nx = 42\n";
        File.WriteAllText(path,f10);
        RequireSimpleClose(SimpleClose(home) && OverlayKey.LoadCycle(home) == 0x71
            && OverlayKey.Load(home) == OverlayKey.Insert,"read F10");
        OverlayKey.SetField(home,"view","\"advanced\"");
        RequireSimpleClose(SimpleClose(home),"preference lost after view write");
        OverlayKey.SetField(home,"view","\"simple\"");
        OverlayKey.SetField(home,"simple_close","false");
        string returned = File.ReadAllText(path);
        RequireSimpleClose(!SimpleClose(home) && returned == f10.Replace("simple_close = true","simple_close = false"),
            "launcher write changed another field");
        Console.WriteLine("F10 " + Convert.ToBase64String(Encoding.UTF8.GetBytes(f10)));
        Console.WriteLine("LAUNCHER " + Convert.ToBase64String(Encoding.UTF8.GetBytes(returned)));
        OverlayKey.SetField(home,"simple_close","true");
        Environment.SetEnvironmentVariable("COROQ_F9_SIMPLE_CLOSE","0");
        RequireSimpleClose(!SimpleClose(home),"disabled read");
        OverlayKey.SaveCycle(home,0x72);
        RequireSimpleClose(File.ReadAllText(path) == f10.Replace("F2","F3"),"disabled write");
        Environment.SetEnvironmentVariable("COROQ_F9_SIMPLE_CLOSE","1");
        RequireSimpleClose(SimpleClose(home),"restore");
    }
}
}
