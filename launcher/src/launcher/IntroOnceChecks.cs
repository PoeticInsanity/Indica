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
        Func<List<string>> pending = () => Preferences.Load(home).introPending;
        using (new FileStream(GraphicsSettings.PathIn(title),FileMode.Open,FileAccess.Read,FileShare.Read)) new Shell(home,Preferences.Load(home),false);
        need(Preferences.Load(home).introReset && !read(home).ContainsKey(SwitchKeys.Intro) && read(title).Get(SwitchKeys.Intro) as string == "off" && read(other).Get(SwitchKeys.Intro) as string == "on",
            "the first start takes back the Off that came from the default, and nothing else");
        need(pending() != null && pending().SequenceEqual(new[]{title}),"a file in use: it alone is tried again at the next start");
        need(Preferences.Load(home).changedOnce != null && Preferences.Load(home).changedOnce.SequenceEqual(new[]{"skip_intro"}),"kept until it is said");
        write(home,"off");
        using (new FileStream(GraphicsSettings.PathIn(title),FileMode.Open,FileAccess.Read,FileShare.Read)) new Shell(home,Preferences.Load(home),false);
        need(read(home).Get(SwitchKeys.Intro) as string == "off" && pending() != null,"Off chosen after it stays while another file is still in use");
        new Shell(home,Preferences.Load(home),false);
        need(pending() == null && !read(title).ContainsKey(SwitchKeys.Intro) && read(home).Get(SwitchKeys.Intro) as string == "off","the file in use is done once it is free, the others are left alone");
        need(rest(home) + rest(title) + rest(other) == before,"the other settings as they were");
        write(title,"off");
        new Shell(home,Preferences.Load(home),false);
        need(read(title).Get(SwitchKeys.Intro) as string == "off","Off chosen after it stays");

        string kept = Path.Combine(root,"intro-kept");
        Directory.CreateDirectory(kept);
        GraphicsSettings.Defaults().Save(kept,"launcher"); write(kept,"off");
        new Preferences { onboarded = true, language = "en", lastVersion = "1.5.1" }.Write(kept);
        new Shell(kept,Preferences.Load(kept),false);
        need(Preferences.Load(kept).introReset && read(kept).Get(SwitchKeys.Intro) as string == "off","Off is the player's own once 1.3.0 or a later version has run");

        write(home,null);
        var saved = new Presets.Preset { Name = "Old", Settings = new Dictionary<string,object> { {SwitchKeys.Intro,"off"}, {"crowd_density",30} } };
        var now = GraphicsSettings.Load(home);
        GraphicsPresets.Write(GraphicsPresets.OwnOf(saved),now,new PresetPc());
        need(now.CrowdDensity == 30 && now.Field(SwitchKeys.Intro) == null,"a preset saved before does not bring it back");
        Console.WriteLine("graphics: the intro movies: Off that came from the default taken back once in every settings file, a file in use tried again without the others, Off chosen later kept, a preset saved before does not bring it back");
    }
    internal static void ChangedOnceChecks(string root) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("settingsRefused: what a version changed: " + what); };
        foreach (string code in Locale.Codes) {
            string home = Path.Combine(root,"changed-" + code); Directory.CreateDirectory(home);
            new Preferences { onboarded = true, language = code, changedOnce = new List<string>{"fg_auto","ray_tracing","skip_intro","something else"} }.Write(home);
            var shell = new Shell(home,Preferences.Load(home),false);
            shell.SayChanged(); shell.SayChanged(); shell.FinishSettings();
            var words = LogicalTexts(shell.toastHost).ToList();
            need(words.Count(t => t == shell.T("changedOnce")) == 1 && words.Any(t => t.Contains(shell.M("menu.fg_auto")) && t.Contains(shell.M("menu.rt")) && t.Contains(shell.M("menu.sw.skip_intro")) && !t.Contains("{"))
                && Preferences.Load(home).changedOnce == null,code + ": said once: " + String.Join("|",words));
            if (code != "en") continue;
            bool still = Motion.Still;
            try {
                Motion.Still = false;
                shell.toastHost.Children.Clear();
                shell.Toast("brief",null,"info");
                shell.KeepChanged("fg_auto"); shell.SayChanged();
                Pump(TimeSpan.FromSeconds(6.5));
                words = LogicalTexts(shell.toastHost).ToList();
                need(!words.Contains("brief") && words.Contains(shell.T("changedOnce")),"it stays until it is closed: " + String.Join("|",words));
            } finally { Motion.Still = still; }
        }
        Console.WriteLine("settingsRefused: what a version changed is said once, in " + Locale.Codes.Length + " languages, and stays until it is closed");
    }
}
}
