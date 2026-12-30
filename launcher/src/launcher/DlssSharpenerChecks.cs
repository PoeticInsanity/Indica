// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void DlssSharpenerChecks(string root,string home) {
        const string S = "dlssSharpener", key = "dlss_sharpener";
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException(S + ": " + what); };
        Func<IEnumerable<string>,string> list = words => words.Any() ? String.Join(",",words) : "none";
        string dir = Path.Combine(root,"dlss-sharpener"); Directory.CreateDirectory(dir);
        string path = GraphicsSettings.PathIn(dir);
        Func<Dictionary<string,object>,GraphicsSettings> fileWith = fields => {
            var all = new Dictionary<string,object> { {"format",GraphicsSettings.Format}, {"version",GraphicsSettings.Version} };
            foreach (var pair in fields) all[pair.Key] = pair.Value;
            File.WriteAllText(path,Files.Json.Serialize(all));
            return GraphicsSettings.LoadFile(path);
        };
        Func<Dictionary<string,object>> disk = () => Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
        Func<object,string> json = v => v == null ? "null" : Files.Json.Serialize(v);
        var filters = GraphicsSettings.DlssSharpeners;

        var contract = SettingsContractChecks.Contract();
        var spec = ((Dictionary<string,object>)contract["keys"]).Get(key) as Dictionary<string,object>;
        need(spec != null,key + " in the contract");
        var values = ((ArrayList)spec["values"]).Cast<object>().Select(v => v as string).ToArray();
        need(spec.Get("type") as string == "word" && values.SequenceEqual(filters) && filters.SequenceEqual(new[]{"nis","cas","rcas"})
            && spec.Get("default") as string == "nis" && !spec.ContainsKey("nullable"),"a word of nis, cas and rcas, nis by default, never null");
        need(spec.Get("effect") as string == "live" && GraphicsSettings.Effects[key] == "live" && When(key) == "live","live");
        need(spec.Get("label") as string == "menu.dlss_sharpener" && spec.Get("card") as string == "NVIDIA RTX","its label menu.dlss_sharpener, NVIDIA RTX");
        var texts = new[]{"menu.dlss_sharpener","menu.dlss_sharpener.nis","menu.row.sharpening.dlss","search.menu.dlss_sharpener"};
        foreach (string code in Locale.Codes) {
            var menu = GameMenu.Texts(code);
            var lacks = texts.Where(k => !menu.ContainsKey(k) || String.IsNullOrWhiteSpace(menu[k])).ToList();
            need(lacks.Count == 0,code + ": F10's texts (" + list(lacks) + ")");
            need(menu["menu.dlss_sharpener.nis"] == "NIS",code + ": NIS by its name");
            foreach (string helped in new[]{"ui.help.sharpen","menu.row.sharpening.help"})
                need(new[]{"DLSS","FSR","XeSS"}.All(menu[helped].Contains),code + ": " + helped + " names each upscaler whose picture is sharpened (" + menu[helped] + ")");
        }

        var cases = ((ArrayList)contract["cases"]).Cast<Dictionary<string,object>>()
            .Where(c => ((Dictionary<string,object>)c["read"]).ContainsKey(key)).ToList();
        need(cases.Select(c => c.Get("name") as string).SequenceEqual(new[]{"dlss sharpener missing","dlss sharpener chosen",
            "dlss sharpener out of its list","dlss sharpener as a number"}),"the contract's four cases");
        foreach (var one in cases) {
            File.WriteAllText(path,Files.Json.Serialize(one["file"]));
            var g = GraphicsSettings.LoadFile(path);
            string want = (string)((Dictionary<string,object>)one["read"])[key];
            var refused = ((ArrayList)one["refused"]).Cast<object>().Select(x => (string)x).ToList();
            need(g.DlssSharpener == want && g.Refused.SequenceEqual(refused),"the contract's case '" + one["name"] + "': reads " + g.DlssSharpener + ", refused "
                + list(g.Refused) + "; the contract says " + want + ", refused " + list(refused));
        }
        foreach (string filter in filters) {
            var g = fileWith(new Dictionary<string,object> { {key,filter} });
            need(g.DlssSharpener == filter && g.Refused.Count == 0,filter + " taken");
        }
        foreach (var loose in new Dictionary<string,string> { {" CAS ","cas"}, {"NIS","nis"}, {"\tcas","cas"}, {"Rcas ","rcas"} }) {
            var g = fileWith(new Dictionary<string,object> { {key,loose.Key} });
            need(g.DlssSharpener == loose.Value && g.Refused.Count == 0,json(loose.Key) + " taken as " + loose.Value);
        }
        foreach (object v in new object[]{"lanczos","fsr","nvidia","none","off","","0","1",1,0,true,null}) {
            var g = fileWith(new Dictionary<string,object> { {key,v} });
            need(g.DlssSharpener == "nis" && g.Refused.SequenceEqual(v == null ? new string[0] : new[]{key}),json(v) + ": read as nis, refused unless null (" + g.DlssSharpener + ", refused " + list(g.Refused) + ")");
        }

        fileWith(new Dictionary<string,object> { {"future_key",7}, {"upscaler","dlss"} });
        var mine = GraphicsSettings.LoadFile(path);
        mine.DlssSharpener = "cas";
        var f10 = disk(); f10["upscaler"] = "auto"; f10["updated_by"] = "overlay"; Files.WriteAtomic(path,Files.Json.Serialize(f10));
        mine.Save(dir,"launcher");
        need(disk().Get(key) as string == "cas","cas written as the word \"cas\" (" + json(disk().Get(key)) + ")");
        need(disk().Get("upscaler") as string == "auto" && disk().ContainsKey("future_key"),"F10's change and an unknown key kept");
        var back = GraphicsSettings.LoadFile(path);
        need(back.DlssSharpener == "cas" && back.Refused.Count == 0,"read back as written");
        back.DlssSharpener = "nis"; back.Save(dir,"launcher");
        need(disk().Get(key) as string == "nis","nis written as the word \"nis\" (" + json(disk().Get(key)) + ")");
        foreach (string word in new[]{"lanczos","CAS",null}) {
            bool thrown = false;
            try { back.DlssSharpener = word; } catch (ArgumentException) { thrown = true; }
            need(thrown && back.DlssSharpener == "nis",json(word) + " never set");
        }
        fileWith(new Dictionary<string,object> { {"frame_rate_cap",60} });
        var other = GraphicsSettings.LoadFile(path); other.Cap = 40; other.Save(dir,"launcher");
        need(!disk().ContainsKey(key),"a save of other keys writes none");
        fileWith(new Dictionary<string,object> { {key,"cas"} });
        other = GraphicsSettings.LoadFile(path); other.Cap = 40; other.Save(dir,"launcher");
        need(disk().Get(key) as string == "cas","F10's filter left as the file says it");
        foreach (string filter in filters)
            need(Presets.Refused(new Dictionary<string,object> { {key,filter} }) == null,"a preset takes " + filter);
        foreach (object v in new object[]{"lanczos",1,null,true})
            need(Presets.Refused(new Dictionary<string,object> { {key,v} }) != null,"a preset refuses " + json(v));

        UiContext();
        Motion.Still = true;
        string savedVariable = Environment.GetEnvironmentVariable(SharpenModeVariable);
        try {
            Environment.SetEnvironmentVariable(SharpenModeVariable,null);
            const string sharpening = "upscaler_sharpening";
            var words = new Dictionary<string,string[]> {
                {"en",new[]{"Sharpening with DLSS","Three filters, each from 1 to 10. CAS is gentler on edges that are already sharp and leaves fewer halos than NIS. RCAS is FSR\u2019s own filter."}},
                {"fr",new[]{"Nettet\u00E9 avec DLSS","Trois filtres, chacun de 1 \u00E0 10. CAS est plus doux sur les contours d\u00E9j\u00E0 nets et laisse moins de halos que NIS. RCAS est le filtre de FSR."}} };
            foreach (string code in new[]{"en","fr"}) {
                var shell = SettingsWindow(Path.Combine(root,"dlss-sharpener-" + code),code);
                need(shell.locale.Code == code,code + ": the window in its language");
                string name = shell.M("menu.dlss_sharpener"), help = shell.M("menu.row.sharpening.dlss"), off = shell.M("off");
                need(name == words[code][0] && help == words[code][1],code + ": F10's words (" + name + " | " + help + ")");
                Action<GraphicsSettings,bool> build = (g,nvidia) => {
                    shell.hardware = Hardware.Sample(); shell.demoCapabilities = null;
                    if (!nvidia) { shell.hardware.gpus[0].name = "AMD Radeon RX 7900 XTX"; shell.hardware.gpus[0].vendor = 0x1002; }
                    shell.demoGraphics = g;
                };
                Func<string,double,GraphicsSettings> settings = (upscaler,strength) => {
                    var g = GraphicsSettings.Defaults(); g.Upscaler = upscaler; g.Sharpen = strength; return g;
                };
                Func<SettingRow> row = () => shell.RowNow(sharpening);
                Func<string,bool> offered = filter => row() != null && row().Labels.Any(l => l.StartsWith(filter + " ",StringComparison.Ordinal));
                Func<string,string[]> steps = filter => Enumerable.Range(1,GraphicsSettings.Sharpens.Length - 1).Select(i => filter + " " + i.ToString(shell.locale.Culture)).ToArray();
                build(settings("dlss",0.5),true);
                foreach (var page in MenuMap.Pages) {
                    int times = shell.RowsShown(page.Id).Count(id => id == sharpening);
                    need(times == (page.Id == "graphics" ? 1 : 0),code + ": the sharpening on the page " + page.Id + " " + times + " times");
                }
                need(MenuMap.RowOf(key) == sharpening && row().Label == GameMenu.Label(Setting(sharpening),code,false),code + ": the filter on the sharpening's row (" + MenuMap.RowOf(key) + ")");
                var said = shell.RowSaid(sharpening);
                need(said.Contains(help) && said.Contains(shell.M("menu.when.live")) && row().When == SettingRow.Live && !shell.RowWaits(sharpening),code + ": F10's line in its help, live (" + String.Join(" | ",said) + ")");
                need(row().Labels.SequenceEqual(new[]{off}.Concat(steps("NIS")).Concat(steps("CAS")).Concat(steps("RCAS"))) && steps("CAS").Length == 10,code + ": Off, NIS 1 to 10, CAS 1 to 10, RCAS 1 to 10 (" + String.Join(" | ",row().Labels) + ")");
                need(row().Free && row().Value == "NIS 5" && shell.demoGraphics.Field(key) == null,code + ": NIS picked and free, nothing written (" + row().Value + ")");
                shell.RowPick(sharpening,"CAS 5");
                need(shell.demoGraphics.Field(key) as string == "cas" && shell.demoGraphics.Sharpen == 0.5 && shell.RowDrawn(sharpening).Now.Value == "CAS 5",code + ": CAS written \"cas\", picked once drawn again");
                shell.RowPick(sharpening,"NIS 8");
                need(shell.demoGraphics.Field(key) as string == "nis" && shell.demoGraphics.Sharpen == 0.8 && shell.RowDrawn(sharpening).Now.Value == "NIS 8",code + ": NIS written \"nis\" with its strength, picked once drawn again");
                shell.RowPick(sharpening,"RCAS 3");
                need(shell.demoGraphics.Field(key) as string == "rcas" && shell.demoGraphics.Sharpen == 0.3 && shell.RowDrawn(sharpening).Now.Value == "RCAS 3",code + ": RCAS written \"rcas\" with its strength, picked once drawn again");
                build(GraphicsSettings.FromText("{\"format\":\"coroq-graphics\",\"version\":1,\"upscaler\":\"dlss\",\"sharpen\":0.4,\"dlss_sharpener\":\"cas\"}"),true);
                need(row().Value == "CAS 4" && row().Free,code + ": the file's cas picked (" + row().Value + ")");
                row().Reset();
                need(shell.demoGraphics.Sharpen == 0 && shell.demoGraphics.Field(key) == null && row().Value == off && !row().Resets,code + ": put back: Off, its filter too (" + row().Value + ")");
                foreach (string upscaler in new[]{"dlss","auto","fsr","xess","off"}) {
                    foreach (bool nvidia in new[]{true,false}) {
                        build(settings(upscaler,0.5),nvidia);
                        bool dlss = upscaler == "dlss" || upscaler == "auto", shown = offered("CAS"), model = shell.RowNow("dlss_preset") != null;
                        need(shown == model && (shown || !(upscaler == "dlss" && nvidia)) && (!shown || dlss),
                            code + " " + upscaler + (nvidia ? " RTX" : " AMD") + ": the filters " + (shown ? "offered" : "left out") + ", the DLSS model " + (model ? "shown" : "hidden"));
                    }
                }
                build(settings("dlss",0),true);
                need(row().Free && row().At == 0 && row().Value == off,code + ": Off first, picked without a strength (" + row().Value + ")");
                shell.RowPick(sharpening,"CAS 1");
                need(shell.demoGraphics.Sharpen == 0.1 && shell.demoGraphics.Field(key) as string == "cas",code + ": a filter picked at Off comes with its strength");
                shell.RowPick(sharpening,off);
                need(shell.demoGraphics.Sharpen == 0 && shell.demoGraphics.Field(key) as string == "cas" && row().Value == off,code + ": Off keeps the filter");
                string keyword = code == "fr" ? "accentuation" : "fidelityfx";
                need(shell.M("search.menu.dlss_sharpener").Split(',').Select(w => w.Trim()).Contains(keyword)
                    && !SearchMatches(keyword,new[]{name,help,GameMenu.Tr("en","menu.dlss_sharpener"),GameMenu.Tr("en","menu.row.sharpening.dlss")}),code + ": " + keyword + " among F10's keywords only");
                build(settings("dlss",0.5),true);
                var found = shell.SearchFor(keyword);
                shell.settingsSearch.Text = "";
                need(found.Contains(sharpening),code + ": found by " + keyword + " (" + String.Join(" | ",found) + ")");

                string forcedWords = GameMenu.Format(shell.M("menu.status.forced"),SharpenModeVariable);
                foreach (var forced in new Dictionary<string,string> { {"cas","CAS"}, {" NIS ","NIS"}, {"0","NIS"}, {"CAS","CAS"}, {"Rcas","RCAS"} }) {
                    Environment.SetEnvironmentVariable(SharpenModeVariable,forced.Key);
                    string written = forced.Value == "CAS" ? "nis" : "cas";
                    var file = GraphicsSettings.FromText("{\"format\":\"coroq-graphics\",\"version\":1,\"upscaler\":\"dlss\",\"sharpen\":0.5,\"dlss_sharpener\":\"" + written + "\"}");
                    build(file,true);
                    need(row().Value == forced.Value + " 5" && row().Labels.SequenceEqual(new[]{off}.Concat(steps(forced.Value))) && shell.RowSaid(sharpening).Contains(forcedWords),
                        code + ": " + SharpenModeVariable + "=" + json(forced.Key) + " leaves its filter alone, named (" + String.Join(" | ",row().Labels) + ")");
                    shell.RowPick(sharpening,forced.Value + " 7");
                    need(file.Field(key) as string == written && file.Sharpen == 0.7,code + ": " + SharpenModeVariable + "=" + json(forced.Key) + ": the strength written, the file's filter untouched");
                }
                Environment.SetEnvironmentVariable(SharpenModeVariable,"cas");
                build(settings("dlss",0),true);
                need(row().Value == off && row().Labels.SequenceEqual(new[]{off}.Concat(steps("CAS"))) && shell.RowSaid(sharpening).Contains(forcedWords),code + ": the variable and the sharpening off, both said");
                foreach (string ignored in new[]{"lanczos","1",""}) {
                    Environment.SetEnvironmentVariable(SharpenModeVariable,ignored);
                    build(GraphicsSettings.FromText("{\"format\":\"coroq-graphics\",\"version\":1,\"upscaler\":\"dlss\",\"sharpen\":0.5,\"dlss_sharpener\":\"cas\"}"),true);
                    need(row().Free && row().Value == "CAS 5" && offered("NIS") && !shell.RowSaid(sharpening).Contains(forcedWords),code + ": " + SharpenModeVariable + "=" + json(ignored) + " leaves the file's choice, every filter");
                }
                Environment.SetEnvironmentVariable(SharpenModeVariable,null);
            }
        } finally { Environment.SetEnvironmentVariable(SharpenModeVariable,savedVariable); }
        Console.WriteLine("dlssSharpener: dlss_sharpener as the contract has it (nis, cas, rcas; nis by default; live; NVIDIA RTX; F10's texts in " + Locale.Codes.Length + " languages),"
            + " its four cases and every other value read as the engine reads them, written as its word, presets;"
            + " on the sharpening's row where the DLSS model shows, live, Off first, NIS, CAS and RCAS from 1 to 10 written with their strength, found by F10's keywords;"
            + " " + SharpenModeVariable + " leaves its filter alone; English and French");
    }
}
}
