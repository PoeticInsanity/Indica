// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void AnisotropyChecks(string root,string home) {
        const string S = "aniso", key = "anisotropic_filtering";
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException(S + ": " + what); };
        Func<IEnumerable<string>,string> list = words => words.Any() ? String.Join(",",words) : "none";
        string dir = Path.Combine(root,"aniso"); Directory.CreateDirectory(dir);
        string path = GraphicsSettings.PathIn(dir);
        Func<Dictionary<string,object>,GraphicsSettings> fileWith = fields => {
            var all = new Dictionary<string,object> { {"format",GraphicsSettings.Format}, {"version",GraphicsSettings.Version} };
            foreach (var pair in fields) all[pair.Key] = pair.Value;
            File.WriteAllText(path,Files.Json.Serialize(all));
            return GraphicsSettings.LoadFile(path);
        };
        Func<Dictionary<string,object>> disk = () => Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
        Func<object,string> json = v => v == null ? "null" : Files.Json.Serialize(v);
        var levels = GraphicsSettings.Anisotropies;

        var contract = SettingsContractChecks.Contract();
        var spec = ((Dictionary<string,object>)contract["keys"]).Get(key) as Dictionary<string,object>;
        need(spec != null,key + " in the contract");
        var values = ((ArrayList)spec["values"]).Cast<object>().Select(v => v as string).ToArray();
        need(spec.Get("type") as string == "word" && values.SequenceEqual(levels) && levels.SequenceEqual(new[]{"auto","2","4","8","16"})
            && spec.Get("default") as string == "auto" && !spec.ContainsKey("nullable"),"a word of auto, 2, 4, 8, 16, auto by default, never null");
        need(spec.Get("effect") as string == "live" && GraphicsSettings.Effects[key] == "live" && When(key) == "live","live");
        need(spec.Get("label") as string == "menu.anisotropy","its label menu.anisotropy");
        var texts = new[]{"menu.anisotropy","menu.anisotropy.help","menu.anisotropy.auto","search.menu.anisotropy"};
        foreach (string code in Locale.Codes) {
            var menu = GameMenu.Texts(code);
            var lacks = texts.Where(k => !menu.ContainsKey(k) || String.IsNullOrWhiteSpace(menu[k])).ToList();
            need(lacks.Count == 0,code + ": F10's texts (" + list(lacks) + ")");
        }

        var cases = ((ArrayList)contract["cases"]).Cast<Dictionary<string,object>>()
            .Where(c => ((Dictionary<string,object>)c["read"]).ContainsKey(key)).ToList();
        need(cases.Select(c => c.Get("name") as string).SequenceEqual(new[]{"anisotropic filtering missing","anisotropic filtering chosen",
            "anisotropic filtering out of its list","anisotropic filtering as a number"}),"the contract's four cases");
        foreach (var one in cases) {
            File.WriteAllText(path,Files.Json.Serialize(one["file"]));
            var g = GraphicsSettings.LoadFile(path);
            string want = (string)((Dictionary<string,object>)one["read"])[key];
            var refused = ((ArrayList)one["refused"]).Cast<object>().Select(x => (string)x).ToList();
            need(g.Anisotropy == want && g.Refused.SequenceEqual(refused),"the contract's case '" + one["name"] + "': reads " + g.Anisotropy + ", refused "
                + list(g.Refused) + "; the contract says " + want + ", refused " + list(refused));
        }
        foreach (string level in levels) {
            var g = fileWith(new Dictionary<string,object> { {key,level} });
            need(g.Anisotropy == level && g.Refused.Count == 0,level + " taken");
        }
        foreach (var loose in new Dictionary<string,string> { {" 8 ","8"}, {"AUTO","auto"}, {"\t2","2"} }) {
            var g = fileWith(new Dictionary<string,object> { {key,loose.Key} });
            need(g.Anisotropy == loose.Value && g.Refused.Count == 0,json(loose.Key) + " taken as " + loose.Value);
        }
        foreach (object v in new object[]{"32","1","0","8x","x16","16.0","",8,16,0,true,null}) {
            var g = fileWith(new Dictionary<string,object> { {key,v} });
            need(g.Anisotropy == "auto" && g.Refused.SequenceEqual(v == null ? new string[0] : new[]{key}),json(v) + ": read as auto, refused unless null (" + g.Anisotropy + ", refused " + list(g.Refused) + ")");
        }

        fileWith(new Dictionary<string,object> { {"future_key",7}, {"upscaler","fsr"} });
        var mine = GraphicsSettings.LoadFile(path);
        mine.Anisotropy = "16";
        var f10 = disk(); f10["upscaler"] = "xess"; f10["updated_by"] = "overlay"; Files.WriteAtomic(path,Files.Json.Serialize(f10));
        mine.Save(dir,"launcher");
        need(disk().Get(key) as string == "16","16 written as the word \"16\" (" + json(disk().Get(key)) + ")");
        need(disk().Get("upscaler") as string == "xess" && disk().ContainsKey("future_key"),"F10's change and an unknown key kept");
        var back = GraphicsSettings.LoadFile(path);
        need(back.Anisotropy == "16" && back.Refused.Count == 0,"read back as written");
        foreach (string level in levels.Skip(1)) {
            back.Anisotropy = level; back.Save(dir,"launcher");
            need(disk().Get(key) as string == level,level + " written as its word (" + json(disk().Get(key)) + ")");
        }
        back.Anisotropy = "auto"; back.Save(dir,"launcher");
        need(!disk().ContainsKey(key) && disk().Get("upscaler") as string == "xess","auto: no key (" + json(disk().Get(key)) + ")");
        fileWith(new Dictionary<string,object> { {"frame_rate_cap",60} });
        var other = GraphicsSettings.LoadFile(path); other.Cap = 40; other.Save(dir,"launcher");
        need(!disk().ContainsKey(key),"a save of other keys writes none");
        fileWith(new Dictionary<string,object> { {key,"4"} });
        other = GraphicsSettings.LoadFile(path); other.Cap = 40; other.Save(dir,"launcher");
        need(disk().Get(key) as string == "4","F10's level left as the file says it");
        foreach (string level in levels)
            need(Presets.Refused(new Dictionary<string,object> { {key,level} }) == null,"a preset takes " + level);
        foreach (object v in new object[]{"32",8,null,true})
            need(Presets.Refused(new Dictionary<string,object> { {key,v} }) != null,"a preset refuses " + json(v));

        UiContext();
        Motion.Still = true;
        string savedVariable = Environment.GetEnvironmentVariable(AnisotropyVariable);
        try {
            Environment.SetEnvironmentVariable(AnisotropyVariable,null);
            var words = new Dictionary<string,string[]> {
                {"en",new[]{"Anisotropic filtering","Sharper surfaces at an angle; a little more work for the card.","Auto"}},
                {"fr",new[]{"Filtrage anisotrope","Surfaces plus nettes de biais\u00A0; un peu plus de travail pour la carte.","Auto"}} };
            foreach (string code in new[]{"en","fr"}) {
                var shell = SettingsWindow(Path.Combine(root,"aniso-" + code),code);
                need(shell.locale.Code == code,code + ": the window in its language");
                string name = shell.M("menu.anisotropy"), help = shell.M("menu.anisotropy.help");
                need(name == words[code][0] && help == words[code][1] && shell.M("menu.anisotropy.auto") == words[code][2],code + ": F10's words (" + name + " | " + help + ")");
                Func<SettingRow> row = () => shell.RowNow(key);
                foreach (var page in MenuMap.Pages) {
                    var ids = shell.RowsShown(page.Id);
                    int named = shell.pane.Parts.SelectMany(p => p.Models).Count(r => r.Label == name);
                    need(named == (page.Id == "graphics" ? 1 : 0),code + ": the row on the page " + page.Id + " " + named + " times");
                    if (page.Id != "graphics") continue;
                    int detail = ids.IndexOf("texture_detail"), at = ids.IndexOf(key);
                    need(detail >= 0 && at == detail + 1 && PlaceOf(key) == PlaceOf("texture_detail"),code + ": right under the texture detail, in its group (" + at + " after " + detail + ")");
                }
                var said = shell.RowSaid(key);
                need(row().Label == name && said.Contains(help) && said.Contains(shell.M("menu.when.live")) && row().When == SettingRow.Live && !shell.RowWaits(key),
                    code + ": F10's line in its help, live, no mark (" + String.Join(" | ",said) + ")");
                need(row().Labels.SequenceEqual(new[]{words[code][2],"2\u00D7","4\u00D7","8\u00D7","16\u00D7"}),code + ": Auto, 2x, 4x, 8x, 16x (" + String.Join(" | ",row().Labels) + ")");
                need(row().Free && row().At == 0 && shell.demoGraphics.Field(key) == null,code + ": Auto picked and free, nothing written");
                for (int i = levels.Length - 1; i >= 0; i--) {
                    shell.RowChoose(key,i);
                    object written = shell.demoGraphics.Field(key);
                    need(i == 0 ? written == null : written as string == levels[i],code + ": " + levels[i] + " written as " + json(written));
                    need(shell.RowDrawn(key).Now.At == i,code + ": " + levels[i] + " picked once drawn again");
                }
                shell.demoGraphics = GraphicsSettings.FromText("{\"format\":\"coroq-graphics\",\"version\":1,\"anisotropic_filtering\":\"8\"}");
                need(row().Value == "8\u00D7",code + ": the file's 8 picked");
                string keyword = code == "fr" ? "nettet\u00E9" : "sharpness";
                need(shell.M("search.menu.anisotropy").Split(',').Select(w => w.Trim()).Contains(keyword)
                    && !SearchMatches(keyword,new[]{name,help,GameMenu.Tr("en","menu.anisotropy"),GameMenu.Tr("en","menu.anisotropy.help")}),code + ": " + keyword + " among F10's keywords only");
                var found = shell.SearchFor(keyword);
                shell.settingsSearch.Text = "";
                need(found.Contains(key),code + ": found by " + keyword + " (" + String.Join(" | ",found) + ")");

                foreach (var forced in new Dictionary<string,int> { {"16",4}, {" 2 ",1}, {"0",0}, {"AUTO",0} }) {
                    Environment.SetEnvironmentVariable(AnisotropyVariable,forced.Key);
                    var file = GraphicsSettings.FromText("{\"format\":\"coroq-graphics\",\"version\":1,\"anisotropic_filtering\":\"8\"}");
                    shell.demoGraphics = file;
                    string lockWords = GameMenu.Format(shell.M("menu.status.forced"),AnisotropyVariable);
                    need(row().At == forced.Value && !row().Free && row().Lock == lockWords && shell.RowSaid(key).Contains(lockWords),
                        code + ": " + AnisotropyVariable + "=" + json(forced.Key) + " locks the row at its level, named");
                    shell.RowChoose(key,2);
                    need(file.Field(key) as string == "8" && shell.demoGraphics == file,code + ": " + AnisotropyVariable + "=" + json(forced.Key) + ": the file untouched");
                }
                foreach (string ignored in new[]{"32","x8",""}) {
                    Environment.SetEnvironmentVariable(AnisotropyVariable,ignored);
                    shell.demoGraphics = GraphicsSettings.FromText("{\"format\":\"coroq-graphics\",\"version\":1,\"anisotropic_filtering\":\"8\"}");
                    need(row().Free && row().At == 3,code + ": " + AnisotropyVariable + "=" + json(ignored) + " leaves the file's choice, free");
                }
                Environment.SetEnvironmentVariable(AnisotropyVariable,null);
            }
        } finally { Environment.SetEnvironmentVariable(AnisotropyVariable,savedVariable); }
        Console.WriteLine("aniso: anisotropic_filtering as the contract has it (auto, 2, 4, 8, 16; auto by default; live; F10's texts in " + Locale.Codes.Length + " languages),"
            + " its four cases and every other value read as the engine reads them, written as its word with auto as no key, presets;"
            + " the row once, on the Graphics page under the texture detail, live, Auto to 16x written, found by F10's keywords; locked by " + AnisotropyVariable + "; English and French");
    }
}
}
