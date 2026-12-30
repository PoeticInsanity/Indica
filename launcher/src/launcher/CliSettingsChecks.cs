// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;

namespace Coroq {
internal static partial class AgentsMcpChecks {
    const string FromGame = "{\"format\":\"coroq-graphics\",\"version\":1,\"language\":\"en\",\"upscaler\":\"dlss\",\"dlss_mode\":\"quality\",\"reflex\":\"on\",\"frame_generation\":\"off\","
        + "\"updated_by\":\"overlay\",\"a_newer_field\":\"kept\"}";
    static readonly string[] Elsewhere = {"language","display.monitor","display.monitor_id","audio.device","audio.device_name"};
    static readonly Dictionary<string,string[]> Together = new Dictionary<string,string[]> {
        {"upscaler",new[]{"upscaler","sharpen","sharpen_dlss","sharpen_fsr","sharpen_xess"}}, {"upscaler_mode",new[]{"dlss_mode","render_scale"}}, {"render_scale",new[]{"render_scale"}},
        {"upscaler_sharpening",new[]{"sharpen","sharpen_dlss"}}, {"frame_rate",new[]{"frame_rate_cap","title_settings.frame_rate"}},
        {"frame_generation",new[]{"frame_generation","frame_generation_multiplier",MfgUnlocker.Field}}, {"display.aspect",new[]{"display.aspect","display.shape"}} };

    static Dictionary<string,object> Fields(string path) { return GraphicsSettings.Flat(Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path))); }
    static IEnumerable<string> WordsOf(CliSetting s) {
        if (s.Choices != null) return s.Choices;
        return new[]{ s.Least,Math.Floor((s.Least + s.Most) / 2),s.Most }.Select(CliSettings.Figure);
    }
    static readonly string[] Unused = MenuMap.List(MenuMap.Contract["unused"]);
    static readonly List<string> amiss = new List<string>();
    static void Look(bool ok,string what) { if (!ok) amiss.Add(what); }
    static void Looked(string where) {
        foreach (string line in amiss) Console.WriteLine("cliSettings, " + where + ": " + line);
        Need(amiss.Count == 0,where + ": " + amiss.Count + " amiss, the first: " + amiss.FirstOrDefault());
    }
    static string Moved(Dictionary<string,object> before,Dictionary<string,object> after,IEnumerable<string> allowed) {
        string moved = String.Join(", ",before.Keys.Union(after.Keys).Where(k => k != "updated_at" && k != "updated_by" && !allowed.Contains(k) && !Unused.Contains(k)
            && !GraphicsSettings.SameValue(before.Get(k),after.Get(k))));
        return moved.Length == 0 ? null : moved;
    }
    static Dictionary<string,object> Shown(string home) {
        Need(Run(Req("settings","get","1","--json"),home) == Cli.Ok,"settings get");
        return (Dictionary<string,object>)Result()["settings"];
    }
    static int Set(string home,params string[] pairs) { return Run(Req(new[]{"settings","set","1"}.Concat(pairs).Concat(new[]{"--json"}).ToArray()),home); }

    static void SettingsListed() {
        var keys = (Dictionary<string,object>)MenuMap.Contract["keys"];
        var all = CliSettings.All;
        Need(all.Select(s => s.Key).Distinct().Count() == all.Length,"each setting once");
        foreach (var pair in keys) {
            var said = (Dictionary<string,object>)pair.Value;
            var s = CliSettings.Find(pair.Key);
            if (said.Get("effect") as string == "kept" || Elsewhere.Contains(pair.Key) || !MenuMap.Shown(pair.Key)) Need(s == null,pair.Key + ": not one of the command line's");
            else Need(s != null,pair.Key + ": a setting of the contract the command line does not have");
        }
        foreach (var s in all) {
            Need(!String.IsNullOrWhiteSpace(s.Label) && s.Label != s.Key,s.Key + ": named (" + s.Label + ")");
            Need(s.Default == null || s.Word(s.Default) == s.Default,s.Key + ": its default is one of its values (" + s.Default + ")");
            Need(s.Choices != null ? s.Choices.Length > 1 : s.Most > s.Least,s.Key + ": its values");
            Need(s.Word("no such word") == null && s.Word("") == null && s.Word("-99") == null,s.Key + ": another word refused");
        }
        Need(CliSettings.Find("dlss_mode").Key == "upscaler_mode" && CliSettings.Find("title_settings.taa").Key == "taa","the file's own names too");
        lines.Clear();
        Need(Said(() => Cli.Settings()) == Cli.Ok && Docs().Count == all.Length + 1,"every setting listed");
        int whole = 0;
        foreach (string scope in new[]{"graphics","title","engine"}) {
            string only = scope;
            Need(Said(() => Cli.Settings(only)) == Cli.Ok && Docs().Count > 1 && Docs().Take(Docs().Count - 1).All(d => d["scope"] as string == only),scope + ": its own settings");
            whole += Docs().Count - 1;
        }
        Need(whole == all.Length,"every setting has one scope (" + whole + " of " + all.Length + ")");
    }

    static readonly string[] Size = {"display.width","display.height"};
    static int EveryValue(string titleHome,string path) {
        int written = 0;
        foreach (var s in CliSettings.All) {
            var allowed = Together.ContainsKey(s.Key) ? Together[s.Key] : new[]{s.Path};
            foreach (string word in WordsOf(s).Concat(new[]{CliSettings.Rest})) {
                string what = s.Key + "=" + word;
                File.WriteAllText(path,FromGame);
                var before = Fields(path);
                var g = GraphicsSettings.LoadFile(path);
                CliSettings.Choose(g,s,word);
                g.Save(titleHome,"cli");
                var after = Fields(path);
                Look(after.Get("a_newer_field") as string == "kept",what + ": a newer version's field lost");
                string moved = Moved(before,after,allowed);
                Look(moved == null,what + ": " + moved + " changed too");
                var read = GraphicsSettings.LoadFile(path);
                Look(read.Refused.Count == 0,what + ": written, then refused (" + String.Join(", ",read.Refused) + ")");
                Look(s.Key != "frame_generation" || !MfgUnlocker.On(read),what + ": MFG Unlocker turned on by it");
                string back = CliSettings.Chosen(read,s);
                Look(s.AtRest(word) ? back == null || back == s.Default : back == word,what + ": reads " + (back ?? "nothing"));
                foreach (string key in allowed.Where(k => after.Get(k) != null && Presets.Portable(k)))
                    Look(Presets.Refused(GraphicsSettings.Nested((Size.Contains(key) ? Size : new[]{key}).Select(k => new KeyValuePair<string,object>(k,after.Get(k) ?? after[key])))) == null,
                        what + ": " + key + " holds " + after[key]);
                written++;
            }
        }
        Looked("every value written");
        return written;
    }

    static void EverySettingAsked(string home,string titleHome,string path) {
        foreach (var s in CliSettings.All) {
            string word = WordsOf(s).Last(w => w != s.Default && (s.Key != "taa" || w != "0"));
            var pairs = new List<string> { s.Key + "=" + word };
            if (s.Key == "render_scale") pairs.Insert(0,"upscaler_mode=custom");
            if (s.Key == "display.width") pairs.Add("display.height=1080");
            if (s.Key == "display.height") pairs.Add("display.width=1920");
            File.WriteAllText(path,FromGame);
            bool set = Set(home,pairs.ToArray()) == Cli.Ok;
            Look(set,String.Join(" ",pairs) + ": set (" + Cli.LastReason + " " + String.Join(" ",lines) + ")");
            if (!set) continue;
            Look(((Dictionary<string,object>)Result()["changed"]).Get(s.Key) as string == word,s.Key + ": told");
            Look(((ArrayList)Result()["next_start"]).Count == 0,s.Key + ": no game runs");
            Look(Shown(home)[s.Key] as string == word,s.Key + "=" + word + ": shown by settings get (" + Shown(home)[s.Key] + ")");
            Look(Set(home,s.Key + "=" + (s.AtRest(CliSettings.Rest) ? CliSettings.Rest : s.Default)) == Cli.Ok || s.Key.StartsWith("display.",StringComparison.Ordinal),s.Key + ": put back");
            if (s.Key == "display.width" || s.Key == "display.height") Look(Set(home,"display.width=default","display.height=default") == Cli.Ok,s.Key + ": both put back");
            string back = Shown(home)[s.Key] as string;
            Look(back == CliSettings.Rest || back == s.Default,s.Key + "=default: shown at its default (" + back + ")");
        }
        Looked("every setting asked");
    }

    static void GameThenCommand(string home,string path) {
        foreach (Dictionary<string,object> one in ((ArrayList)MenuMap.Contract["cases"])) {
            File.WriteAllText(path,Files.Json.Serialize(one["file"]));
            var shown = Shown(home);
            foreach (var pair in (Dictionary<string,object>)one["read"]) {
                var s = CliSettings.Find(pair.Key);
                if (s == null || s.Menu != null) continue;
                string said = s.WordOf(pair.Value) ?? (s.Key == CliSettings.Console ? s.Default : CliSettings.Rest);
                Look(shown[s.Key] as string == said,one["name"] + ": " + pair.Key + " is " + pair.Value + ", settings get says " + shown[s.Key]);
            }
        }
        Looked("the contract's cases");
        File.WriteAllText(path,FromGame.Replace("\"reflex\":\"on\"","\"reflex\":\"off\",\"vignette\":false,\"display\":{\"shape\":\"21:9\",\"hdr\":\"on\"},\"audio\":{\"volume\":40},\"texture_budget\":\"reduced\",\"title_settings\":{\"taa\":\"0\"}"));
        var game = Shown(home);
        Need(game["vignette"] as string == "off" && game["display.shape"] as string == "21:9" && game["display.hdr"] as string == "on" && game["audio.volume"] as string == "40"
            && game["texture_budget"] as string == "reduced" && game["taa"] as string == "0" && game["reflex"] as string == "off","what the game's menu wrote is shown");
        Need(Set(home,"frame_generation=2x") == Cli.Ok,"frame generation over a Reflex left off: as in the window");
        Need(Set(home,"upscaler=fsr") == Cli.Ok,"an upscaler over an anti-aliasing left off: as in the window");
        Need(Set(home,"upscaler=xess","upscaler_mode=quality") == Cli.Ok,"a mode with XeSS");
        Need(Set(home,"render_scale=60%","upscaler_mode=custom") == Cli.Ok,"a render scale with the custom mode, in any order");
        Need(Set(home,"upscaler=off") == Cli.Ok && Set(home,"upscaler_mode=quality") == Cli.Refused && Cli.LastReason == "value_not_offered","a mode without an upscaler: refused");
        Need(Set(home,"upscaler=default") == Cli.Ok && Set(home,"upscaler_mode=quality") == Cli.Ok,"a mode with the automatic upscaler");
        Need(Set(home,"taa=0") == Cli.Refused,"no anti-aliasing while an upscaler runs: refused");
        Need(Set(home,"display.width=1920") == Cli.Refused,"a width without its height: refused");
        Need(Set(home,"vignette=maybe") == Cli.Refused && Cli.LastReason == "value_not_offered" && Set(home,"display.monitor=x") == Cli.Usage,"another word, and a setting chosen in the window");
        Need(Set(home,"vignette=true","vignette=false") == Cli.Usage,"a setting given twice");
        Need(Set(home,"vignette=true","display.mode=fullscreen") == Cli.Ok && Shown(home)["vignette"] as string == "on" && Shown(home)["display.mode"] as string == "borderless","the file's own words are taken");
    }

    static void ConsoleOfTheGame(string home,string path,Preferences prefs,GameEntry game) {
        File.WriteAllText(path,FromGame);
        game.console = "series-s"; prefs.Write(home);
        Need(Shown(home)["console_request"] as string == "series-s","the console chosen in the window is the one shown");
        Need(Set(home,"console_request=series-x") == Cli.Ok && Shown(home)["console_request"] as string == "series-x","another one asked");
        Need(Set(home,"console_request=default") == Cli.Ok && Shown(home)["console_request"] as string == "series-s","nothing asked: the window's again");
        game.console = "series-x"; prefs.Write(home);
    }

    static void WhileItRuns(string home,string path) {
        string old = Environment.GetEnvironmentVariable("COROQ_CLI_WHILE_PLAYING");
        CliInfo.EnginesProbe = () => new List<int>{ 4242 };
        try {
            Environment.SetEnvironmentVariable("COROQ_CLI_WHILE_PLAYING",null);
            File.WriteAllText(path,FromGame);
            Need(Set(home,"rain_fix=off","texture_budget=reduced") == Cli.Ok && ((ArrayList)Result()["next_start"]).Cast<string>().SequenceEqual(new[]{"texture_budget"}),"while the game runs: written, and what waits for its next start is told");
            string caps = Path.Combine(Path.GetDirectoryName(path),"capabilities.json");
            foreach (string another in new[]{"true","false"}) {
                File.WriteAllText(caps,"{\"format\":\"coroq-capabilities\",\"frame_warp\":{\"available\":true,\"next_start\":" + another + "}}");
                Need(Set(home,"rain_fix=on","frame_warp=on") == Cli.Ok && ((ArrayList)Result()["next_start"]).Cast<string>().SequenceEqual(another == "true" ? new[]{"frame_warp"} : new string[0]),
                    "Frame Warp waits for the next start of a game another program presents, and of no other (" + another + ")");
                Need(Set(home,"rain_fix=off","frame_warp=off") == Cli.Ok,"Frame Warp off again");
            }
            foreach (string ready in new[]{"true","false","null"}) foreach (string word in new[]{"on","off","auto"}) {
                File.WriteAllText(caps,"{\"format\":\"coroq-capabilities\",\"middle_image\":{\"ready\":" + ready + "}}");
                Need(Set(home,"middle_image=" + word) == Cli.Ok && ((ArrayList)Result()["next_start"]).Cast<string>().SequenceEqual(ready == "false" && word != "off" ? new[]{"middle_image"} : new string[0]),
                    "Indica Flow waits for the next start of a game that started without what it needs, never to be turned off (" + ready + ", " + word + ")");
            }
            File.Delete(caps);
            Need(Run(AgentReq("settings","set","1","rain_fix=on"),home) == Cli.Busy && Cli.LastReason == "engine_running","an agent waits for the game's end");
            Need(Run(Req("settings","reset","1","--json"),home) == Cli.Ok,"the reset too");
            Environment.SetEnvironmentVariable("COROQ_CLI_WHILE_PLAYING","0");
            Need(Set(home,"rain_fix=off") == Cli.Busy,"COROQ_CLI_WHILE_PLAYING=0: refused while the game runs");
        } finally { Environment.SetEnvironmentVariable("COROQ_CLI_WHILE_PLAYING",old); CliInfo.EnginesProbe = () => new List<int>(); }
    }

    static void ResetKeeps(string home,string path) {
        File.WriteAllText(path,FromGame.Replace("\"reflex\":\"on\"","\"reflex\":\"on\",\"console_request\":\"series-s\",\"vignette\":false,\"display\":{\"monitor\":\"\\\\\\\\.\\\\DISPLAY2\",\"hdr\":\"on\"},"
            + "\"audio\":{\"device\":\"{a device}\",\"device_name\":\"Headphones\",\"volume\":40}"));
        Need(Run(Req("settings","reset","1","--json"),home) == Cli.Ok,"settings reset");
        var after = Fields(path);
        foreach (var kept in new Dictionary<string,string> { {"console_request","series-s"}, {"display.monitor",@"\\.\DISPLAY2"}, {"audio.device","{a device}"}, {"audio.device_name","Headphones"}, {"language","en"} })
            Look(after.Get(kept.Key) as string == kept.Value,kept.Key + ": kept, as in the window (" + after.Get(kept.Key) + ")");
        foreach (string back in new[]{"vignette","display.hdr","audio.volume"}) Look(after.Get(back) == null,back + ": put back (" + after.Get(back) + ")");
        Looked("settings reset");
    }

    static void HeldFile(string home,string path) {
        File.WriteAllText(path,FromGame);
        int kept = Directory.GetFiles(home,"*.json",SearchOption.AllDirectories).Length;
        using (new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.None)) {
            Need(Set(home,"vignette=off") == Cli.Refused && Run(Req("settings","get","1","--json"),home) == Cli.Refused,"the file held by another program: said, nothing asked nor written");
        }
        Need(File.ReadAllText(path) == FromGame && Directory.GetFiles(home,"*.json",SearchOption.AllDirectories).Length == kept,"nothing written, no backup of a file that was not read");
        Need(Checks.ReadWhileHeld(path,() => Run(Req("settings","get","1","--json"),home) == Cli.Ok && ((Dictionary<string,object>)Result()["settings"])["reflex"] as string == "on"),
            "held for a moment: read all the same");
    }

    static void ProfilesTake(string home,string path) {
        Need(Run(Req("profile","save","Wide","--set","display.shape=21:9","--set","vignette=off","--set","frame_rate=unlocked","--set","taa=2","--json"),home) == Cli.Ok,"a profile with settings of the window");
        var said = (Dictionary<string,object>)Result()["settings"];
        Need(((Dictionary<string,object>)said["display"])["shape"] as string == "21:9" && Object.Equals(said["vignette"],false) && Convert.ToInt32(said["frame_rate_cap"],CultureInfo.InvariantCulture) == 0
            && ((Dictionary<string,object>)said["title_settings"])["taa"] as string == "2","each in its place in the file (" + Files.Json.Serialize(said) + ")");
        Need(Run(Req("profile","save","Bad","--set","vignette=default","--json"),home) == Cli.Refused && Run(Req("profile","save","Bad","--set","console_request=series-s","--json"),home) == Cli.Refused
            && Run(Req("profile","save","Bad","--set","display.monitor=x","--json"),home) == Cli.Refused,"no default, nor what belongs to this PC, in a profile");
        Func<string,int> check = text => {
            Confined.InputProbe = () => new MemoryStream(Encoding.UTF8.GetBytes(text));
            try { return Run(Req("settings","validate","-","--json"),home); } finally { Confined.InputProbe = null; }
        };
        Need(check("{\"display.shape\":\"21:9\",\"vignette\":\"off\",\"audio.volume\":40}") == Cli.Ok && Result()["kind"] as string == "settings","the catalogue's keys checked");
        Need(check("{\"display\":{\"shape\":\"21:9\"},\"vignette\":false}") == Cli.Ok && Result()["kind"] as string == "graphics","the file's fields checked");
        Need(check("{\"display.shape\":\"round\"}") == Cli.Refused && check("{\"reflex\":\"off\"}") == Cli.Ok && check("{\"reflex\":\"off\",\"frame_generation\":\"2x\"}") == Cli.Refused,"a wrong value and two that do not go together");
        File.WriteAllText(path,FromGame);
    }

    static void EverySetting(string root,string home) {
        var prefs = new Preferences { onboarded = true, language = "en" };
        var game = Library(root,home,prefs);
        CliInfo.HardwareProbe = Pc;
        CliExtras.ScreensProbe = () => new List<Display> { new Display { Width = 2560, Height = 1440, Refresh = 144, Primary = true } };
        AgentPolicy.ConsentProbe = ask => "granted";
        string titleHome = CliInfo.TitleHome(home,game), path = GraphicsSettings.PathIn(titleHome);
        SettingsListed();
        int written = EveryValue(titleHome,path);
        EverySettingAsked(home,titleHome,path);
        GameThenCommand(home,path);
        ConsoleOfTheGame(home,path,prefs,game);
        WhileItRuns(home,path);
        ResetKeeps(home,path);
        HeldFile(home,path);
        ProfilesTake(home,path);
        Console.WriteLine("cliSettings: " + CliSettings.All.Length + " settings, " + written + " values written and read back");
    }
}
}
