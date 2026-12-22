// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void Hdr38Checks(string root) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("hdr38: " + what); };
        string dir = Path.Combine(root,"hdr38"); Directory.CreateDirectory(dir);
        string path = GraphicsSettings.PathIn(dir);
        Func<object,GraphicsSettings> fileWith = display => {
            File.WriteAllText(path,Files.Json.Serialize(new Dictionary<string,object> { {"format",GraphicsSettings.Format}, {"version",1}, {"display",display} }));
            return GraphicsSettings.LoadFile(path);
        };

        var keys = (Dictionary<string,object>)SettingsContractChecks.Contract()["keys"];
        var hdrSpec = (Dictionary<string,object>)keys["display.hdr"];
        var peakSpec = (Dictionary<string,object>)keys["display.hdr_peak"];
        need((string)hdrSpec["default"] == "off" && (string)hdrSpec["effect"] == "next_start" && (string)hdrSpec["label"] == "menu.hdr","display.hdr: default off, next start, menu.hdr");
        need(Convert.ToInt32(peakSpec["default"]) == 0 && (string)peakSpec["effect"] == "next_start" && (string)peakSpec["label"] == "menu.hdr_peak","display.hdr_peak: default 0, next start, menu.hdr_peak");

        var fresh = GraphicsSettings.Defaults();
        need(fresh.DisplayHdr == "off" && fresh.DisplayHdrPeak == 0,"the defaults are off and 0 (the screen's peak)");
        need(GraphicsSettings.HdrModes.SequenceEqual(new[]{"auto","on","off"}) && GraphicsSettings.HdrPeaks.SequenceEqual(new[]{0,400,600,800,1000,1500,2000,4000}),"the lists are the contract's");
        var silent = fileWith(new Dictionary<string,object> { {"mode","borderless"} });
        need(silent.DisplayHdr == "off" && silent.DisplayHdrPeak == 0 && silent.Refused.Count == 0,"a file with no HDR key reads the defaults, refuses nothing");

        foreach (string mode in GraphicsSettings.HdrModes)
            foreach (int peak in GraphicsSettings.HdrPeaks) {
                var g = fileWith(new Dictionary<string,object> { {"hdr",mode}, {"hdr_peak",peak} });
                need(g.Refused.Count == 0 && g.DisplayHdr == mode && g.DisplayHdrPeak == peak,"accepted: hdr " + mode + " peak " + peak + " (refused: " + String.Join(",",g.Refused) + ")");
            }

        foreach (object bad in new object[]{"hdr10","","yes","1",true,1,null}) {
            var g = fileWith(new Dictionary<string,object> { {"hdr",bad} });
            need(g.Refused.Contains("display.hdr") == (bad != null) && g.DisplayHdr == "off","refused unless null: hdr " + (bad ?? "null"));
        }
        foreach (object bad in new object[]{750,-400,5000,400.5,"1000","high",true,null}) {
            var g = fileWith(new Dictionary<string,object> { {"hdr_peak",bad} });
            need(g.Refused.Contains("display.hdr_peak") == (bad != null) && g.DisplayHdrPeak == 0,"refused unless null: hdr_peak " + (bad ?? "null"));
        }
        var loose = fileWith(new Dictionary<string,object> { {"hdr"," ON "} });
        need(loose.Refused.Count == 0 && loose.DisplayHdr == "on","a word in another case, spaces around it, is the word as the engine reads it");
        var both = fileWith(new Dictionary<string,object> { {"hdr","hdr10"}, {"hdr_peak",750} });
        need(both.DisplayHdr == "off" && both.DisplayHdrPeak == 0 && new HashSet<string>(both.Refused).SetEquals(new[]{"display.hdr","display.hdr_peak"}),"hdr and hdr_peak out of their lists: the defaults, both named");

        var mine = fileWith(new Dictionary<string,object> { {"mode","windowed"}, {"future_key",7} });
        mine.SetHdr("on"); mine.SetHdrPeak(1500);
        mine.Save(dir,"launcher");
        var back = GraphicsSettings.Load(dir);
        need(back.DisplayHdr == "on" && back.DisplayHdrPeak == 1500 && (string)back.DisplayValue("mode") == "windowed","the choices written and read back, the others kept");
        string saved = File.ReadAllText(path);
        need(saved.Contains("\"hdr\"") && saved.Contains("\"hdr_peak\"") && saved.Contains("future_key"),"the file holds both keys and the unknown one: " + saved);
        back.SetHdr("off"); back.SetHdrPeak(0);
        back.Save(dir,"launcher");
        var cleared = GraphicsSettings.Load(dir);
        need(cleared.DisplayHdr == "off" && cleared.DisplayHdrPeak == 0 && cleared.DisplayValue("hdr") == null && cleared.DisplayValue("hdr_peak") == null,"back to the defaults: no key written");
        need(File.ReadAllText(path).Contains("future_key"),"the unknown key stays after the choices go back to the defaults");

        foreach (string code in Locale.Codes) {
            var shell = SettingsWindow(dir,code);
            Func<string,int,List<string>> rows = (hdr,nits) => {
                shell.demoGraphics = fileWith(new Dictionary<string,object> { {"hdr",hdr}, {"hdr_peak",nits} });
                shell.RowsShown("display");
                return shell.pane.Rows.Values.SelectMany(r => LogicalTexts(r.View.Host)).ToList();
            };
            string name = GameMenu.Tr(code,"menu.hdr"), peak = GameMenu.Tr(code,"menu.hdr_peak");
            foreach (string key in new[]{"menu.hdr","menu.hdr.auto","menu.hdr.on","menu.hdr.off","menu.hdr.help","menu.hdr_peak","menu.hdr_peak.screen","menu.hdr_peak.nits"})
                need(!String.IsNullOrWhiteSpace(GameMenu.Text(code,key)) && GameMenu.Text(code,key) != key,code + ": the text " + key);
            need(GameMenu.Text(code,"menu.hdr_peak.nits").Contains("{0}"),code + ": the peak's unit takes its number");
            var off = rows("off",0); var kept = rows("off",1000); var auto = rows("auto",0);
            need(off.Contains(name) && !off.Contains(peak),code + ": Off shows the HDR row alone: " + String.Join(" | ",off));
            need(kept.Contains(name) && !kept.Contains(peak),code + ": Off hides the peak's row, a peak kept: " + String.Join(" | ",kept));
            need(auto.Contains(name) && auto.Contains(peak),code + ": Automatic shows the HDR row and the peak's: " + String.Join(" | ",auto));
            need(rows("on",0).Contains(peak),code + ": On shows the peak's row");
        }
        foreach (string code in Locale.Codes) {
            var choices = SettingsWindow(dir,code).RowNow("display.hdr").Labels;
            need(choices.Length == 3 && choices[0] == GameMenu.Tr(code,"menu.hdr.off"),code + ": Off comes first (" + String.Join(" | ",choices) + ")");
        }
        Console.WriteLine("hdr38: display.hdr and display.hdr_peak read, written and refused as the engine does, the contract the engine's bytes, the peak's row hidden in Off, in " + Locale.Codes.Length + " languages");
    }
}
}
