// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void IntroOnceChecks(string root) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("graphics: the intro movies: " + what); };
        string home = Path.Combine(root,"intro-once"), title = Path.Combine(home,"games","title"), other = Path.Combine(home,"games","other");
        Func<string,Dictionary<string,object>> read = where => {
            var fields = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(GraphicsSettings.PathIn(where)));
            fields.Remove("updated_at"); fields.Remove("updated_by");
            return fields;
        };
        Func<string,string> rest = where => { var fields = read(where); fields.Remove(SwitchKeys.Intro); return String.Join("\n",GraphicsSettings.Flat(fields).OrderBy(x => x.Key,StringComparer.Ordinal).Select(x => x.Key + "=" + Files.Json.Serialize(x.Value))); };
        Action<string,string> write = (where,word) => { var g = GraphicsSettings.Load(where); g.SetField(SwitchKeys.Intro,word); g.Save(where,"launcher"); };
        foreach (string where in new[]{home,title,other}) {
            Directory.CreateDirectory(where);
            var g = GraphicsSettings.Defaults(); g.Upscaler = "dlss"; g.CrowdDensity = 50; g.SetTitleChoice("gamma","20"); g.Save(where,"launcher");
            need(!read(where).ContainsKey(SwitchKeys.Intro),"nothing said about them in a new file");
        }
        write(home,"off"); write(title,"off"); write(other,"on");
        string before = rest(home) + rest(title) + rest(other);
        var p = new Preferences { onboarded = true, language = "en", lastVersion = "1.2.9" }; p.Write(home);
        using (new FileStream(GraphicsSettings.PathIn(title),FileMode.Open,FileAccess.Read,FileShare.Read)) new Shell(home,Preferences.Load(home),false);
        need(!Preferences.Load(home).introReset && read(title).Get(SwitchKeys.Intro) as string == "off","a file in use: tried again at the next start");
        new Shell(home,Preferences.Load(home),false);
        need(Preferences.Load(home).introReset && !read(home).ContainsKey(SwitchKeys.Intro) && !read(title).ContainsKey(SwitchKeys.Intro) && read(other).Get(SwitchKeys.Intro) as string == "on",
            "the first start takes back the Off that came from the default, and nothing else");
        need(rest(home) + rest(title) + rest(other) == before,"the other settings as they were");
        write(title,"off");
        new Shell(home,Preferences.Load(home),false);
        need(read(title).Get(SwitchKeys.Intro) as string == "off","Off chosen after it stays");

        var saved = new Presets.Preset { Name = "Old", Settings = new Dictionary<string,object> { {SwitchKeys.Intro,"off"}, {"crowd_density",30} } };
        var now = GraphicsSettings.Load(home);
        GraphicsPresets.Write(GraphicsPresets.OwnOf(saved),now,new PresetPc());
        need(now.CrowdDensity == 30 && now.Field(SwitchKeys.Intro) == null,"a preset saved before does not bring it back");
        Console.WriteLine("graphics: the intro movies: Off that came from the default taken back once in every settings file, a file in use tried again, Off chosen later kept, a preset saved before does not bring it back");
    }
}
}
