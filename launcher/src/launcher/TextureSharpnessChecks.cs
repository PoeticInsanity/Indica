// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void TextureSharpnessChecks(string root,string home) {
        const string S = "textureSharpness", key = "texture_sharpness";
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException(S + ": " + what); };
        Func<IEnumerable<string>,string> list = said => said.Any() ? String.Join(",",said) : "none";
        string dir = Path.Combine(root,"texture-sharpness"); Directory.CreateDirectory(dir);
        string path = GraphicsSettings.PathIn(dir);
        Func<object,GraphicsSettings> fileWith = v => {
            File.WriteAllText(path,Files.Json.Serialize(new Dictionary<string,object> { {"format",GraphicsSettings.Format}, {"version",GraphicsSettings.Version}, {key,v} }));
            return GraphicsSettings.LoadFile(path);
        };
        Func<Dictionary<string,object>> disk = () => Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
        Func<object,string> json = v => v == null ? "null" : Files.Json.Serialize(v);
        var words = GraphicsSettings.TextureSharpnesses;

        var contract = SettingsContractChecks.Contract();
        var spec = ((Dictionary<string,object>)contract["keys"]).Get(key) as Dictionary<string,object>;
        need(spec != null,key + " in the contract");
        need(((ArrayList)spec["values"]).Cast<string>().SequenceEqual(words) && words.SequenceEqual(new[]{"off","soft","sharp"})
            && spec.Get("default") as string == GraphicsSettings.TextureSharpnessDefault && !spec.ContainsKey("nullable"),"a word of off, soft, sharp, sharp by default, never null");
        need(spec.Get("effect") as string == "live" && GraphicsSettings.Effects[key] == "live" && When(key) == "live","live");
        var cases = ((ArrayList)contract["cases"]).Cast<Dictionary<string,object>>().Where(c => ((Dictionary<string,object>)c["read"]).ContainsKey(key)).ToList();
        need(cases.Count == 4,"the contract's four cases (" + cases.Count + ")");
        foreach (var one in cases) {
            File.WriteAllText(path,Files.Json.Serialize(one["file"]));
            var g = GraphicsSettings.LoadFile(path);
            string want = (string)((Dictionary<string,object>)one["read"])[key];
            var refused = ((ArrayList)one["refused"]).Cast<string>().ToList();
            need(g.TextureSharpness == want && g.Refused.SequenceEqual(refused),"the contract's case '" + one["name"] + "': reads " + g.TextureSharpness + ", refused " + list(g.Refused));
        }
        foreach (string word in words) {
            var g = fileWith(" " + word.ToUpperInvariant());
            need(g.TextureSharpness == word && g.Refused.Count == 0,word + " taken with a space and in capitals");
            need(Presets.Refused(new Dictionary<string,object> { {key,word} }) == null,"a preset takes " + word);
        }
        foreach (object v in new object[]{"on","0","1","auto","",0,1,true,null}) {
            var g = fileWith(v);
            need(g.TextureSharpness == "sharp" && g.Refused.SequenceEqual(v == null ? new string[0] : new[]{key}),json(v) + ": read as sharp, refused unless null (" + g.TextureSharpness + ", refused " + list(g.Refused) + ")");
            need(Presets.Refused(new Dictionary<string,object> { {key,v} }) != null,"a preset refuses " + json(v));
        }
        var kept = fileWith("soft");
        kept.TextureSharpness = "off"; kept.Save(dir,"launcher");
        need(disk().Get(key) as string == "off","off written as its word (" + json(disk().Get(key)) + ")");
        kept.TextureSharpness = "sharp"; kept.Save(dir,"launcher");
        need(!disk().ContainsKey(key),"sharp: no key (" + json(disk().Get(key)) + ")");

        UiContext();
        Motion.Still = true;
        string saved = Environment.GetEnvironmentVariable(TextureSharpnessVariable);
        try {
            Environment.SetEnvironmentVariable(TextureSharpnessVariable,null);
            foreach (string code in new[]{"en","fr"}) {
                var shell = SettingsWindow(Path.Combine(root,"texture-sharpness-" + code),code);
                Func<SettingRow> row = () => shell.RowNow(key);
                string name = shell.M("menu.texture_sharpness"), help = shell.M("menu.texture_sharpness.help");
                foreach (var page in MenuMap.Pages) {
                    var ids = shell.RowsShown(page.Id);
                    int named = shell.pane.Parts.SelectMany(p => p.Models).Count(r => r.Label == name);
                    need(named == (page.Id == "graphics" ? 1 : 0),code + ": the row on the page " + page.Id + " " + named + " times");
                    if (page.Id == "graphics") need(ids.IndexOf(key) == ids.IndexOf("anisotropic_filtering") + 1 && PlaceOf(key) == PlaceOf("anisotropic_filtering"),code + ": right under the anisotropic filtering, in its group");
                }
                var told = shell.RowSaid(key);
                need(told.Contains(help) && told.Contains(shell.M("menu.when.live")) && row().When == SettingRow.Live && !shell.RowWaits(key),code + ": its help, live, no mark (" + String.Join(" | ",told) + ")");
                need(row().Labels.SequenceEqual(new[]{shell.M("off"),shell.M("menu.texture_sharpness.soft"),shell.M("menu.texture_sharpness.sharp")}),code + ": off, soft, sharp (" + String.Join(" | ",row().Labels) + ")");
                need(row().Free && row().At == 2 && shell.demoGraphics.Field(key) == null,code + ": sharp picked and free, nothing written");
                for (int i = 0; i < words.Length; i++) {
                    shell.RowChoose(key,i);
                    object written = shell.demoGraphics.Field(key);
                    need((i == 2 ? written == null : written as string == words[i]) && shell.RowDrawn(key).Now.At == i,code + ": " + words[i] + " written as " + json(written));
                }
                foreach (string keyword in code == "fr" ? new[]{"flou","scintillement"} : new[]{"blur","shimmer"}) {
                    var found = shell.SearchFor(keyword);
                    shell.settingsSearch.Text = "";
                    need(found.Contains(key),code + ": found by " + keyword + " (" + String.Join(" | ",found) + ")");
                }
                foreach (var forced in new Dictionary<string,int> { {"0",0}, {" soft ",1}, {"1",2}, {"SHARP",2} }) {
                    Environment.SetEnvironmentVariable(TextureSharpnessVariable,forced.Key);
                    var file = shell.demoGraphics = GraphicsSettings.FromText("{\"format\":\"coroq-graphics\",\"version\":1,\"texture_sharpness\":\"off\"}");
                    string lockWords = GameMenu.Format(shell.M("menu.status.forced"),TextureSharpnessVariable);
                    need(row().At == forced.Value && !row().Free && row().Lock == lockWords && shell.RowSaid(key).Contains(lockWords),code + ": " + TextureSharpnessVariable + "=" + json(forced.Key) + " locks the row, named");
                    shell.RowChoose(key,1);
                    need(file.Field(key) as string == "off",code + ": " + TextureSharpnessVariable + "=" + json(forced.Key) + ": the file untouched");
                }
                Environment.SetEnvironmentVariable(TextureSharpnessVariable,"2");
                need(row().Free && row().At == 0,code + ": a value it does not know leaves the file's choice, free");
                Environment.SetEnvironmentVariable(TextureSharpnessVariable,null);
            }
        } finally { Environment.SetEnvironmentVariable(TextureSharpnessVariable,saved); }
        Console.WriteLine("textureSharpness: texture_sharpness as the contract has it (off, soft, sharp; sharp by default; live), its four cases and every other value read as the engine reads them,"
            + " presets; the row once, under the anisotropic filtering, found by F10's keywords, locked by " + TextureSharpnessVariable + "; English and French");
    }
}
}
