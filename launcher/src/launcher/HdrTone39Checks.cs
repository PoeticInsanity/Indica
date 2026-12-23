// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void HdrTone39Checks(string root) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("hdrTone39: " + what); };
        string dir = Path.Combine(root,"hdrTone39"); Directory.CreateDirectory(dir);
        string path = GraphicsSettings.PathIn(dir);
        Func<object,GraphicsSettings> fileWith = display => {
            File.WriteAllText(path,Files.Json.Serialize(new Dictionary<string,object> { {"format",GraphicsSettings.Format}, {"version",1}, {"display",display} }));
            return GraphicsSettings.LoadFile(path);
        };

        var keys = (Dictionary<string,object>)SettingsContractChecks.Contract()["keys"];
        var paperSpec = (Dictionary<string,object>)keys["display.hdr_paper_white"];
        var blackSpec = (Dictionary<string,object>)keys["display.hdr_black"];
        need(Convert.ToInt32(paperSpec["default"]) == 200 && (string)paperSpec["effect"] == "live" && (string)paperSpec["label"] == "menu.hdr_paper_white","display.hdr_paper_white: default 200 (the console's), live, menu.hdr_paper_white");
        need(Convert.ToInt32(blackSpec["default"]) == 0 && (string)blackSpec["effect"] == "next_start" && (string)blackSpec["label"] == "menu.hdr_black","display.hdr_black: default 0 (the screen's), next start, menu.hdr_black");
        need(GraphicsSettings.HdrPaperWhites.SequenceEqual(new[]{80,100,120,150,180,200,250,300,400,500}) && GraphicsSettings.HdrBlacks.SequenceEqual(new[]{0,1,10,50,100,500,1000}),"the lists are the contract's");

        var fresh = GraphicsSettings.Defaults();
        need(fresh.DisplayHdrPaperWhite == 200 && fresh.DisplayHdrBlack == 0,"the defaults are 200 and 0");
        var silent = fileWith(new Dictionary<string,object> { {"mode","windowed"} });
        need(silent.DisplayHdrPaperWhite == 200 && silent.DisplayHdrBlack == 0 && silent.Refused.Count == 0,"a file without them reads the defaults, refuses nothing");

        foreach (int nits in GraphicsSettings.HdrPaperWhites) {
            var g = fileWith(new Dictionary<string,object> { {"hdr_paper_white",nits} });
            need(g.Refused.Count == 0 && g.DisplayHdrPaperWhite == nits,"accepted: hdr_paper_white " + nits);
        }
        foreach (int units in GraphicsSettings.HdrBlacks) {
            var g = fileWith(new Dictionary<string,object> { {"hdr_black",units} });
            need(g.Refused.Count == 0 && g.DisplayHdrBlack == units,"accepted: hdr_black " + units);
        }
        foreach (object bad in new object[]{0,79,130,501,-200,200.5,"200",true,null}) {
            var g = fileWith(new Dictionary<string,object> { {"hdr_paper_white",bad} });
            need(g.Refused.Contains("display.hdr_paper_white") == (bad != null) && g.DisplayHdrPaperWhite == 200,"refused unless null: hdr_paper_white " + (bad ?? "null"));
        }
        foreach (object bad in new object[]{2,20000,-1,0.5,"10",true,null}) {
            var g = fileWith(new Dictionary<string,object> { {"hdr_black",bad} });
            need(g.Refused.Contains("display.hdr_black") == (bad != null) && g.DisplayHdrBlack == 0,"refused unless null: hdr_black " + (bad ?? "null"));
        }

        var mine = fileWith(new Dictionary<string,object> { {"mode","windowed"}, {"future_key",7} });
        mine.SetHdrPaperWhite(300); mine.SetHdrBlack(100);
        mine.Save(dir,"launcher");
        var back = GraphicsSettings.Load(dir);
        need(back.DisplayHdrPaperWhite == 300 && back.DisplayHdrBlack == 100 && (string)back.DisplayValue("mode") == "windowed","the choices written and read back, the others kept");
        string saved = File.ReadAllText(path);
        need(saved.Contains("\"hdr_paper_white\"") && saved.Contains("\"hdr_black\"") && saved.Contains("future_key"),"the file holds both keys and the unknown one: " + saved);
        back.SetHdrPaperWhite(200); back.SetHdrBlack(0);
        back.Save(dir,"launcher");
        var cleared = GraphicsSettings.Load(dir);
        need(cleared.DisplayHdrPaperWhite == 200 && cleared.DisplayHdrBlack == 0 && cleared.DisplayValue("hdr_paper_white") == null && cleared.DisplayValue("hdr_black") == null,"back to the console's values: no key written");
        need(File.ReadAllText(path).Contains("future_key"),"the unknown key stays after the choices go back to the defaults");

        foreach (string code in Locale.Codes) {
            var shell = SettingsWindow(dir,code);
            string paper = GameMenu.Tr(code,"menu.hdr_paper_white"), black = GameMenu.Tr(code,"menu.hdr_black"), screen = GameMenu.Tr(code,"menu.hdr_peak.screen");
            Func<string,string> nits = v => GameMenu.Format(GameMenu.Tr(code,"menu.hdr_peak.nits"),v.Replace(".",shell.locale.Culture.NumberFormat.NumberDecimalSeparator));
            Func<string,List<string>> rows = hdr => {
                shell.demoGraphics = fileWith(new Dictionary<string,object> { {"hdr",hdr} });
                shell.RowsShown("display");
                if (hdr != "off") {
                    SettingRow white = shell.pane.Rows["display.hdr_paper_white"].Now, dark = shell.pane.Rows["display.hdr_black"].Now;
                    need(white.Value == nits("200") && dark.Value == screen,code + ": " + hdr + " shows the console white and the screen black (" + white.Value + ", " + dark.Value + ")");
                    need(dark.Labels.SequenceEqual(new[]{screen}.Concat(new[]{"0.0001","0.001","0.005","0.01","0.05","0.1"}.Select(nits))),code + ": the black levels in nits (" + String.Join(" | ",dark.Labels) + ")");
                }
                return shell.pane.Rows.Values.SelectMany(r => LogicalTexts(r.View.Host)).ToList();
            };
            foreach (string key in new[]{"menu.hdr_paper_white","menu.hdr_paper_white.help","menu.hdr_black","menu.hdr_black.help"})
                need(!String.IsNullOrWhiteSpace(GameMenu.Text(code,key)) && GameMenu.Text(code,key) != key,code + ": the text " + key);
            foreach (string row in new[]{"menu.hdr_paper_white","menu.hdr_black"})
                need(!GameMenu.Text(code,row + ".help").ToLowerInvariant().Contains(GameMenu.Text(code,row).ToLowerInvariant()),code + ": the help of " + row + " does not say the label again");
            var off = rows("off"); var auto = rows("auto");
            need(!off.Contains(paper) && !off.Contains(black),code + ": Off shows neither row: " + String.Join(" | ",off));
            need(auto.Contains(paper) && auto.Contains(black),code + ": Automatic shows both rows: " + String.Join(" | ",auto));
            need(rows("on").Contains(paper) && rows("on").Contains(black),code + ": On shows both rows");
        }
        Console.WriteLine("hdrTone39: display.hdr_paper_white and display.hdr_black read, written and refused as the engine does, the console's defaults writing nothing, the rows hidden in Off, in " + Locale.Codes.Length + " languages");
    }
}
}
