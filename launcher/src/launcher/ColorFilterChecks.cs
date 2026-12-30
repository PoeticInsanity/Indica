// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void ColorFilterChecks(string root) {
        const string S = "colorFilter", key = "display.color_filter";
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException(S + ": " + what); };
        string dir = Path.Combine(root,"color-filter"); Directory.CreateDirectory(dir);
        string path = GraphicsSettings.PathIn(dir);
        Func<Dictionary<string,object>,GraphicsSettings> fileWith = display => {
            File.WriteAllText(path,Files.Json.Serialize(new Dictionary<string,object> { {"format",GraphicsSettings.Format}, {"version",GraphicsSettings.Version}, {"display",display} }));
            return GraphicsSettings.LoadFile(path);
        };
        Func<object,Dictionary<string,object>> filter = v => new Dictionary<string,object> { {"hdr","on"}, {"color_filter",v} };
        Func<object,string> json = v => v == null ? "null" : Files.Json.Serialize(v);
        var steps = GraphicsSettings.ColorFilters;

        var contract = SettingsContractChecks.Contract();
        var spec = ((Dictionary<string,object>)contract["keys"]).Get(key) as Dictionary<string,object>;
        need(spec != null && ((ArrayList)spec["values"]).Cast<object>().Select(v => Convert.ToInt32(v)).SequenceEqual(steps) && steps.SequenceEqual(new[]{0,25,50,75,100})
            && Convert.ToInt32(spec.Get("default")) == 0 && !spec.ContainsKey("nullable"),"0, 25, 50, 75 or 100, 0 by default, never null");
        need(spec.Get("effect") as string == "live" && GraphicsSettings.Effects[key] == "live" && When(key) == "live","live");
        var cases = ((ArrayList)contract["cases"]).Cast<Dictionary<string,object>>().Where(c => ((Dictionary<string,object>)c["read"]).ContainsKey(key)).ToList();
        need(cases.Count == 3,"the contract's three cases (" + cases.Count + ")");
        foreach (var one in cases) {
            File.WriteAllText(path,Files.Json.Serialize(one["file"]));
            var g = GraphicsSettings.LoadFile(path);
            need(g.DisplayColorFilter == Convert.ToInt32(((Dictionary<string,object>)one["read"])[key]) && g.Refused.SequenceEqual(((ArrayList)one["refused"]).Cast<string>()),
                "the contract's case '" + one["name"] + "': reads " + g.DisplayColorFilter + ", refused " + String.Join(",",g.Refused));
        }
        foreach (int step in steps) {
            var g = fileWith(filter(step));
            need(g.DisplayColorFilter == step && g.Refused.Count == 0,step + " taken");
            need(Presets.Refused(new Dictionary<string,object> { {"display",filter(step)} }) == null,"a preset takes " + step);
        }
        foreach (object v in new object[]{"on","50","",10,-25,101,50.5,true}) {
            var g = fileWith(filter(v));
            need(g.DisplayColorFilter == 0 && g.Refused.SequenceEqual(new[]{key}),json(v) + ": read as off, refused");
            need(Presets.Refused(new Dictionary<string,object> { {"display",filter(v)} }) != null,"a preset refuses " + json(v));
        }
        var kept = fileWith(filter(25));
        kept.SetColorFilter(75); kept.Save(dir,"launcher");
        var back = GraphicsSettings.Load(dir);
        need(back.DisplayColorFilter == 75 && back.DisplayHdr == "on","75 written and read back, HDR kept");
        back.SetColorFilter(0); back.Save(dir,"launcher");
        need(GraphicsSettings.Load(dir).DisplayValue("color_filter") == null,"off: no key written");

        UiContext();
        Motion.Still = true;
        string variable = GraphicsSettings.ColorFilterVariable, saved = Environment.GetEnvironmentVariable(variable);
        try {
            Environment.SetEnvironmentVariable(variable,null);
            foreach (string code in Locale.Codes) {
                string name = GameMenu.Text(code,"menu.color_filter"), help = GameMenu.Text(code,"menu.color_filter.help");
                var reasons = new[]{"refused","interface"}.ToDictionary(w => w,w => GameMenu.Text(code,"menu.color_filter." + w));
                need(new[]{name,help}.Concat(reasons.Values).All(t => !String.IsNullOrWhiteSpace(t) && !t.StartsWith("menu.",StringComparison.Ordinal)) && reasons["refused"] != reasons["interface"],code + ": its texts");
                need(!help.ToLowerInvariant().Contains(name.ToLowerInvariant()),code + ": the help never says the label");
                var shell = SettingsWindow(dir,code);
                Func<SettingRow> row = () => shell.RowNow(key);
                var labels = new[]{shell.M("off")}.Concat(steps.Skip(1).Select(p => GameMenu.Format(shell.M("panel.percent"),p.ToString(shell.locale.Culture)))).ToArray();
                foreach (string hdr in GraphicsSettings.HdrModes) {
                    shell.demoGraphics = fileWith(new Dictionary<string,object> { {"hdr",hdr} });
                    var ids = shell.RowsShown("display");
                    need(ids.Contains(key) && ids.IndexOf(key) == ids.IndexOf("display.hdr") - 1 && PlaceOf(key) == PlaceOf("display.hdr"),code + ": HDR " + hdr + ": right above HDR, in its group");
                }
                var told = shell.RowSaid(key);
                need(told.Contains(help) && told.Contains(shell.M("menu.when.live")) && row().When == SettingRow.Live && !shell.RowWaits(key),code + ": its help, live, no mark (" + String.Join(" | ",told) + ")");
                need(row().Kind == RowKind.Step && row().Labels.SequenceEqual(labels) && row().At == 0 && row().Rest == 0 && row().Free,code + ": five steps on Off (" + row().Kind + ", " + String.Join(" | ",row().Labels) + ")");
                for (int i = steps.Length - 1; i >= 0; i--) {
                    shell.RowChoose(key,i);
                    object written = shell.demoGraphics.DisplayValue("color_filter");
                    need((i == 0 ? written == null : written != null && Convert.ToInt32(written) == steps[i]) && shell.RowDrawn(key).Now.At == i,code + ": " + steps[i] + " written as " + json(written));
                }
                foreach (var forced in new Dictionary<string,int> { {"0",0}, {" 50 ",2}, {"100",4} }) {
                    Environment.SetEnvironmentVariable(variable,forced.Key);
                    var file = shell.demoGraphics = fileWith(filter(25));
                    string lockWords = GameMenu.Format(shell.M("menu.status.forced"),variable);
                    need(row().At == forced.Value && !row().Free && row().Lock == lockWords,code + ": " + variable + "=" + json(forced.Key) + " locks the row, named");
                    shell.RowChoose(key,3);
                    need(Convert.ToInt32(file.DisplayValue("color_filter")) == 25,code + ": " + variable + "=" + json(forced.Key) + ": the file untouched");
                }
                foreach (string unknown in new[]{"on","30"}) {
                    Environment.SetEnvironmentVariable(variable,unknown);
                    need(row().Free && row().At == 1,code + ": " + unknown + ", a value it does not know, leaves the file's choice, free");
                }
                Environment.SetEnvironmentVariable(variable,null);

                foreach (var reason in reasons) {
                    shell.demoCapabilities = HeldCapabilities(reason.Key);
                    shell.playing = false; shell.playGame = null;
                    need(row().Warn == null && !shell.filterWatched,code + ": no game running, nothing said");
                    shell.playing = true; shell.playGame = shell.current;
                    need(row().Warn == reason.Value && row().Free && row().At == 1,code + ": " + reason.Key + ": said, the choice kept and free");
                    need(shell.RowSaid(key).Any(t => t.Contains(reason.Value)),code + ": " + reason.Key + ": read in the page");
                    shell.demoCapabilities = HeldCapabilities(null);
                    need(shell.ColorFilterTurned() && !shell.ColorFilterTurned() && row().Warn == null,code + ": applied again, the row drawn again, once");
                    shell.demoCapabilities = HeldCapabilities(reason.Key);
                    need(shell.ColorFilterTurned() && !shell.ColorFilterTurned(),code + ": " + reason.Key + " while the page is open: drawn again, once");
                    shell.demoGraphics.SetColorFilter(0);
                    need(row().Warn == null,code + ": off, nothing said");
                    shell.demoGraphics.SetColorFilter(25);
                }
                foreach (var caps in new[]{null,new Dictionary<string,object>(),HeldCapabilities("later")}) {
                    shell.demoCapabilities = caps;
                    need(row().Warn == null,code + ": an engine that says nothing, or a word unknown here, leaves the row alone");
                }
            }
        } finally { Environment.SetEnvironmentVariable(variable,saved); }
        Console.WriteLine("colorFilter: display.color_filter as the contract has it (0, 25, 50, 75, 100; off by default; live), its three cases and every other value read as the engine reads them,"
            + " presets; five steps right above HDR in SDR and in HDR, locked by " + variable + ", the engine's two reasons said while the game runs, in " + Locale.Codes.Length + " languages");
    }
    static Dictionary<string,object> HeldCapabilities(string held) {
        return new Dictionary<string,object> { {"middle_image",new Dictionary<string,object> { {"ready",true} }}, {"color_filter",new Dictionary<string,object> { {"held",held} }} };
    }
}
}
