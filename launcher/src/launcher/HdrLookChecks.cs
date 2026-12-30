// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void HdrLookChecks(string root) {
        const string S = "hdrLook", key = "display.hdr_look";
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException(S + ": " + what); };
        string dir = Path.Combine(root,"hdr-look"); Directory.CreateDirectory(dir);
        string path = GraphicsSettings.PathIn(dir);
        Func<Dictionary<string,object>,GraphicsSettings> fileWith = display => {
            File.WriteAllText(path,Files.Json.Serialize(new Dictionary<string,object> { {"format",GraphicsSettings.Format}, {"version",GraphicsSettings.Version}, {"display",display} }));
            return GraphicsSettings.LoadFile(path);
        };
        Func<object,Dictionary<string,object>> look = v => new Dictionary<string,object> { {"hdr","on"}, {"hdr_look",v} };
        Func<object,string> json = v => v == null ? "null" : Files.Json.Serialize(v);
        var words = GraphicsSettings.HdrLooks;

        var contract = SettingsContractChecks.Contract();
        var spec = ((Dictionary<string,object>)contract["keys"]).Get(key) as Dictionary<string,object>;
        need(spec != null && ((ArrayList)spec["values"]).Cast<string>().SequenceEqual(words) && words.SequenceEqual(new[]{"original","soft","contrast"})
            && spec.Get("default") as string == words[0] && !spec.ContainsKey("nullable"),"a word of original, soft, contrast, original by default, never null");
        need(spec.Get("effect") as string == "live" && GraphicsSettings.Effects[key] == "live" && When(key) == "live","live");
        var cases = ((ArrayList)contract["cases"]).Cast<Dictionary<string,object>>().Where(c => ((Dictionary<string,object>)c["read"]).ContainsKey(key)).ToList();
        need(cases.Count == 3,"the contract's three cases (" + cases.Count + ")");
        foreach (var one in cases) {
            File.WriteAllText(path,Files.Json.Serialize(one["file"]));
            var g = GraphicsSettings.LoadFile(path);
            need(g.DisplayHdrLook == (string)((Dictionary<string,object>)one["read"])[key] && g.Refused.SequenceEqual(((ArrayList)one["refused"]).Cast<string>()),
                "the contract's case '" + one["name"] + "': reads " + g.DisplayHdrLook + ", refused " + String.Join(",",g.Refused));
        }
        foreach (string word in words) {
            var g = fileWith(look(" " + word.ToUpperInvariant()));
            need(g.DisplayHdrLook == word && g.Refused.Count == 0,word + " taken with a space and in capitals");
            need(Presets.Refused(new Dictionary<string,object> { {"display",look(word)} }) == null,"a preset takes " + word);
        }
        foreach (object v in new object[]{"on","0","","hdr10",0,1,true}) {
            var g = fileWith(look(v));
            need(g.DisplayHdrLook == words[0] && g.Refused.SequenceEqual(new[]{key}),json(v) + ": read as original, refused");
            need(Presets.Refused(new Dictionary<string,object> { {"display",look(v)} }) != null,"a preset refuses " + json(v));
        }
        var kept = fileWith(look("soft"));
        kept.SetHdrLook("contrast"); kept.Save(dir,"launcher");
        var back = GraphicsSettings.Load(dir);
        need(back.DisplayHdrLook == "contrast" && back.DisplayHdr == "on","contrast written and read back, HDR kept");
        back.SetHdrLook(words[0]); back.Save(dir,"launcher");
        need(GraphicsSettings.Load(dir).DisplayValue("hdr_look") == null,"original: no key written");

        UiContext();
        Motion.Still = true;
        string variable = GraphicsSettings.HdrLookVariable, saved = Environment.GetEnvironmentVariable(variable);
        try {
            Environment.SetEnvironmentVariable(variable,null);
            foreach (string code in Locale.Codes) {
                string name = GameMenu.Text(code,"menu.hdr_look"), help = GameMenu.Text(code,"menu.hdr_look.help");
                var labels = words.Select(w => GameMenu.Text(code,"menu.hdr_look." + w)).ToArray();
                need(new[]{name,help}.Concat(labels).All(t => !String.IsNullOrWhiteSpace(t) && !t.StartsWith("menu.",StringComparison.Ordinal)) && labels.Distinct().Count() == labels.Length,code + ": its texts");
                need(help.Contains(labels[1]) && help.Contains(labels[2]) && !help.ToLowerInvariant().Contains(name.ToLowerInvariant()),code + ": the help names both looks and never the label");
                var shell = SettingsWindow(dir,code);
                Func<SettingRow> row = () => shell.RowNow(key);
                foreach (string hdr in GraphicsSettings.HdrModes) {
                    shell.demoGraphics = fileWith(new Dictionary<string,object> { {"hdr",hdr} });
                    var ids = shell.RowsShown("display");
                    need(ids.Contains(key) == (hdr != "off"),code + ": HDR " + hdr + ": the row " + (hdr == "off" ? "shown" : "missing"));
                    if (hdr != "off") need(ids.IndexOf(key) == ids.IndexOf("display.hdr") + 1 && PlaceOf(key) == PlaceOf("display.hdr"),code + ": right under HDR, in its group");
                }
                shell.demoGraphics = fileWith(new Dictionary<string,object> { {"hdr","on"} });
                shell.RowsShown("display");
                var told = shell.RowSaid(key);
                need(told.Contains(help) && told.Contains(shell.M("menu.when.live")) && row().When == SettingRow.Live && !shell.RowWaits(key),code + ": its help, live, no mark (" + String.Join(" | ",told) + ")");
                need(row().Kind == RowKind.Drop && row().Labels.SequenceEqual(labels) && row().At == 0 && row().Free,code + ": a list of three names on Original (" + row().Kind + ", " + String.Join(" | ",row().Labels) + ")");
                for (int i = words.Length - 1; i >= 0; i--) {
                    shell.RowChoose(key,i);
                    object written = shell.demoGraphics.DisplayValue("hdr_look");
                    need((i == 0 ? written == null : written as string == words[i]) && shell.RowDrawn(key).Now.At == i,code + ": " + words[i] + " written as " + json(written));
                }
                foreach (var forced in new Dictionary<string,int> { {"original",0}, {" Soft ",1}, {"CONTRAST",2} }) {
                    Environment.SetEnvironmentVariable(variable,forced.Key);
                    var file = shell.demoGraphics = fileWith(look("soft"));
                    string lockWords = GameMenu.Format(shell.M("menu.status.forced"),variable);
                    need(row().At == forced.Value && !row().Free && row().Lock == lockWords,code + ": " + variable + "=" + json(forced.Key) + " locks the row, named");
                    shell.RowChoose(key,2);
                    need(file.DisplayValue("hdr_look") as string == "soft",code + ": " + variable + "=" + json(forced.Key) + ": the file untouched");
                }
                Environment.SetEnvironmentVariable(variable,"vivid");
                need(row().Free && row().At == 1,code + ": a value it does not know leaves the file's choice, free");
                Environment.SetEnvironmentVariable(variable,null);
            }
        } finally { Environment.SetEnvironmentVariable(variable,saved); }
        Console.WriteLine("hdrLook: display.hdr_look as the contract has it (original, soft, contrast; original by default; live), its three cases and every other value read as the engine reads them,"
            + " presets; a list right under HDR, hidden in Off, locked by " + variable + ", in " + Locale.Codes.Length + " languages");
    }
}
}
