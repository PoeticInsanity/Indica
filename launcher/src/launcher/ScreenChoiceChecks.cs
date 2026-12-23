// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void ScreenChoiceChecks(string root,string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("shapeRow: " + what); };
        const string identity = "COROQ_SCREEN_IDENTITY", second = @"\\.\DISPLAY2";
        string was = Environment.GetEnvironmentVariable(identity);
        Action<bool> kept = on => Environment.SetEnvironmentVariable(identity,on ? null : "0");
        try {
            kept(true);
            int tried = 0;
            string name = null, number = null, id = null;
            var screens = new List<Display>();
            Func<string,string> given = word => word == "-" ? null : word;
            foreach (string line in SyncResource("case-screens.txt").Replace("\r","").Split('\n').Where(l => l.Length > 0)) {
                var words = line.Split(' ');
                if (words[0] == "case") { name = line; screens = new List<Display>(); }
                else if (words[0] == "chosen") { number = given(words[1]); id = given(words[2]); }
                else if (words[0] == "found") {
                    var found = Displays.Chosen(screens,number,id);
                    need((found == null ? null : found.Device) == given(words[1]),name + " (" + (found == null ? "none" : found.Device) + ")");
                    tried++;
                }
                else screens.Add(new Display { Device = words[1], Id = given(words[2]) ?? "", Primary = words[0] == "primary" });
            }
            need(tried == 20,"the cases the engine reads (" + tried + ")");

            UiContext();
            Motion.Still = true;
            var shell = SettingsWindow(home,"en");
            try {
                var sample = Displays.Sample();
                var g = shell.demoGraphics = GraphicsSettings.Defaults();
                Func<SettingRow> row = () => shell.RowNow("display.monitor");
                shell.RowChoose("display.monitor",1);
                need(g.DisplayValue("monitor") as string == second && g.DisplayValue("monitor_id") as string == sample[1].Id,"the second screen, with its identity");
                need(row().At == 1 && row().Warn == null && row().Labels.Length == 2,"the second screen shown as chosen");

                var moved = Displays.Sample();
                moved[1].Device = @"\\.\DISPLAY5"; moved[0].Device = second;
                shell.displays = moved; shell.RefreshSection();
                need(row().At == 1 && shell.GameMonitor(g) == moved[1] && row().Warn == null,"found again under another number");
                kept(false);
                need(shell.GameMonitor(g) == moved[0],"by its number alone with " + identity + "=0");
                kept(true);

                shell.displays = moved.Take(1).ToList(); shell.RefreshSection();
                need(row() != null && row().Labels.Length == 2 && row().At == 1 && row().Value == shell.T("displayAway") && row().Warn == shell.T("displayAwayHint"),"a chosen screen that is gone is said");
                need(shell.GameMonitor(g) == moved[0],"the primary screen in its place");
                shell.RowChoose("display.monitor",0);
                need(g.DisplayValue("monitor") == null && g.DisplayValue("monitor_id") == null && row() == null,"the primary screen chosen: nothing kept, no list of one");

                shell.displays = sample; shell.RefreshSection();
                need(row() != null && row().At == 0 && row().Labels.Length == 2,"both screens back in the list");
                sample[0].BuiltIn = true; shell.RefreshSection();
                need(row().Labels[0] == "1. " + shell.T("displayBuiltIn") + " (" + shell.T("primaryMonitor") + ")" && row().Labels[1] == "2. " + sample[1].Name
                    && row().Facts[0][0] == shell.T("displayBuiltIn"),"a laptop's own screen named so (" + String.Join(" | ",row().Labels) + ")");
            } finally { shell.Close(); }

            string at = Path.Combine(root,"screen-choice");
            Directory.CreateDirectory(at);
            var saved = GraphicsSettings.Defaults();
            Func<IList<Display>> both = Displays.Sample, one = () => Displays.Sample().Take(1).ToList();
            need(!KnowMonitor(saved,both),"nothing to learn with no screen chosen");
            saved.SetDisplay("monitor",second);
            need(!KnowMonitor(saved,one) && saved.DisplayValue("monitor_id") == null,"nothing to learn of a screen that is gone");
            kept(false);
            need(!KnowMonitor(saved,both),"nothing learnt with " + identity + "=0");
            kept(true);
            need(KnowMonitor(saved,both) && saved.DisplayValue("monitor_id") as string == Displays.Sample()[1].Id,"a screen chosen by its number gets its identity");
            need(!KnowMonitor(saved,both),"once");
            saved.Save(at,"launcher");
            var back = GraphicsSettings.Load(at);
            need(back.DisplayValue("monitor") as string == second && back.DisplayValue("monitor_id") as string == Displays.Sample()[1].Id && back.Refused.Count == 0,"both written and read again");
            need(!Presets.Portable("display.monitor_id") && Presets.Portable("display.mode"),"no preset carries a screen");
            foreach (var here in Displays.Read()) need(!String.IsNullOrWhiteSpace(here.Name) && (here.Id == "" || Displays.Model(here.Id) != null),"this PC's screens have a name, and an identity that holds a model");
            Console.WriteLine("shapeRow: the chosen screen found by what it is under another number or port, said when it is gone, its identity kept beside its number");
        } finally { Environment.SetEnvironmentVariable(identity,was); }
    }
}
}
