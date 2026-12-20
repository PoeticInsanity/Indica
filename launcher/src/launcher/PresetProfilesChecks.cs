// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

namespace Coroq {
internal static class PresetProfilesChecks {
    static readonly DateTime Now = new DateTime(2026,12,19,12,0,0,DateTimeKind.Utc);
    const string Me = PlayerProfiles.DefaultId, Second = "4c1d9e07a2b3";
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("presetProfiles: " + what); }
    static string Why(Action act) {
        try { act(); } catch (Problem p) { return p.Message; }
        return null;
    }
    static Dictionary<string,object> Read(string file) { return Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(file)); }
    static Dictionary<string,object> Inner(Dictionary<string,object> d,string key) { return d.Get(key) as Dictionary<string,object> ?? new Dictionary<string,object>(); }
    static void WriteGraphics(string dir,Dictionary<string,object> d) {
        Directory.CreateDirectory(dir);
        Files.WriteAtomic(GraphicsSettings.PathIn(dir),Files.Json.Serialize(d));
    }
    static Dictionary<string,object> Graphics(string upscaler) {
        return new Dictionary<string,object> { {"format",GraphicsSettings.Format}, {"version",GraphicsSettings.Version}, {"language","fr"}, {"console_request","series-s"},
            {"upscaler",upscaler}, {"dlss_mode","quality"},
            {"display",new Dictionary<string,object> { {"mode","borderless"}, {"monitor",@"\\.\DISPLAY2"} }},
            {"audio",new Dictionary<string,object> { {"device","{0.0.0.00000000}.{mine}"}, {"device_name","Speakers"}, {"volume",70} }} };
    }
    static Presets.Preset Named(string home,string name) { return Presets.Find(Presets.List(home),name); }

    internal static void Run(string root) {
        Strict(root);
        Local();
        InUse(root);
        Previous(root);
        Words();
        Console.WriteLine("presetProfiles: shared files plain JSON only (a setting given twice, lenient quotes, comments, depth refused), the size limit before reading, the byte-order mark;"
            + " language, console, screen and speakers never taken from a preset nor shared; HDR, refresh and gamma never shared, this PC's kept at import;"
            + " the settings before a preset is loaded kept once per player profile and restored with the preset in use before it;"
            + " the preset in use per game and per player profile keeps the changes made while in use,"
            + " a switch keeps the add-ons file untouched, rename follows in every game, delete and tampered files leave none in use, a newer settings file never kept; the words in every language");
    }

    static void Strict(string root) {
        string head = "{\"format\":\"coroq-preset\",\"version\":1,\"name\":\"X\",\"settings\":";
        string good = head + "{\"upscaler\":\"dlss\",\"display\":{\"mode\":\"borderless\"}}}";
        Need(StrictJson.IsObject(good) && Presets.Import(good).Name == "X","a plain preset read");
        Need(StrictJson.IsObject(" \r\n\t{\"a\":[1,-2.5e3,0.25,0,true,false,null,\"\\u00e9\\n\\/\"],\"b\":{},\"c\":[]} \n"),"every JSON form taken");
        var refused = new[]{
            head + "{\"upscaler\":\"dlss\",\"upscaler\":\"fsr\"}}",
            head.Replace("\"name\":\"X\"","\"name\":\"X\",\"name\":\"Y\"") + "{\"upscaler\":\"dlss\"}}",
            head + "{\"display\":{\"mode\":\"borderless\",\"mode\":\"windowed\"}}}",
            head + "{\"upscaler\":\"dlss\",\"upsc\\u0061ler\":\"fsr\"}}",
            "{'format':'coroq-preset'}", "{format:1}", good + " x", good + "/*c*/", "[" + good + "]", "null", "", "{", "\"text\"",
            head + "{\"upscaler\":\"dl\u0001ss\"}}", head + "{\"render_scale\":077}}", head + "{\"render_scale\":.5}}", head + "{\"render_scale\":+5}}",
            head + "{\"render_scale\":5.}}", head + "{\"render_scale\":-}}", head + "{\"upscaler\":\"\\x41\"}}", head + "{\"upscaler\":\"\\u00\"}}",
            head + "{\"upscaler\":tru}}", head + "{\"upscaler\":\"dlss\",}}", "{\"__type\":\"System.IO.File\"}",
            "{\"a\":" + new string('[',StrictJson.MostDepth) + new string(']',StrictJson.MostDepth) + "}" };
        for (int i = 0; i < refused.Length; i++) {
            Need(!StrictJson.IsObject(refused[i]),"refused as JSON: case " + i);
            Need(Why(() => Presets.Import(refused[i])) == "presetBadFormat","the import refuses case " + i);
        }
        Need(StrictJson.IsObject("{\"a\":" + new string('[',StrictJson.MostDepth - 1) + new string(']',StrictJson.MostDepth - 1) + "}"),"the deepest nesting allowed");
        foreach (string local in new[]{"{\"language\":\"fr\"}","{\"console_request\":\"series-x\"}","{\"display\":{\"monitor\":\"X\"}}","{\"audio\":{\"device\":\"X\"}}","{\"audio\":{\"device_name\":\"X\"}}"})
            Need(Why(() => Presets.Import(head + local + "}")) == "presetBadKey","a shared file never sets " + local);

        string folder = Path.Combine(root,"preset-files"); Directory.CreateDirectory(folder);
        string file = Path.Combine(folder,"shared.json");
        string padded = good + new string(' ',Presets.MostBytes - Encoding.UTF8.GetByteCount(good));
        File.WriteAllText(file,padded,new UTF8Encoding(false));
        Need(Presets.Import(Presets.ReadFile(file)).Name == "X","a file of exactly the size limit read");
        File.WriteAllText(file,padded + " ",new UTF8Encoding(false));
        Need(Why(() => Presets.ReadFile(file)) == "presetBadFormat","one byte over the limit refused");
        File.WriteAllText(file,good,new UTF8Encoding(true));
        Need(Presets.Import(Presets.ReadFile(file)).Name == "X","a byte-order mark skipped");
        File.WriteAllBytes(file,new byte[]{ (byte)'{', 0xC3, 0x28, (byte)'}' });
        Need(Why(() => Presets.ReadFile(file)) == "presetBadFormat","bytes that are not UTF-8 refused");
    }

    static void Local() {
        var mine = Graphics("dlss");
        var theirs = new Presets.Preset { Name = "Theirs", Settings = new Dictionary<string,object> { {"upscaler","fsr"}, {"language","de"}, {"console_request","series-x"},
            {"display",new Dictionary<string,object> { {"mode","windowed"}, {"monitor",@"\\.\DISPLAY9"} }},
            {"audio",new Dictionary<string,object> { {"device","{other}"}, {"device_name","Headset"}, {"volume",20} }} } };
        var put = Presets.Applied(mine,theirs,Now);
        var shown = Inner(put,"display"); var heard = Inner(put,"audio");
        Need(put.Get("upscaler") as string == "fsr" && put.Get("language") as string == "fr" && put.Get("console_request") as string == "series-s","the preset's settings taken, the language and console kept");
        Need(shown.Get("mode") as string == "windowed" && shown.Get("monitor") as string == @"\\.\DISPLAY2","the screen kept, the display mode taken");
        Need(heard.Get("device") as string == "{0.0.0.00000000}.{mine}" && heard.Get("device_name") as string == "Speakers" && Convert.ToInt32(heard.Get("volume")) == 20,
            "the speakers kept, the volume taken");
        var bare = new Dictionary<string,object> { {"format",GraphicsSettings.Format}, {"upscaler","dlss"} };
        var machine = new Presets.Preset { Name = "Machine", Settings = new Dictionary<string,object> { {"upscaler","xess"},
            {"display",new Dictionary<string,object> { {"monitor","X"} }}, {"audio",new Dictionary<string,object> { {"device","Y"}, {"device_name","Z"} }} } };
        put = Presets.Applied(bare,machine,Now);
        Need(put.Get("upscaler") as string == "xess" && !put.ContainsKey("display") && !put.ContainsKey("audio"),"a preset's own screen and speakers never taken");
        string text = Presets.Export(theirs);
        Need(!text.Contains("DISPLAY9") && !text.Contains("Headset") && !text.Contains("{other}") && !text.Contains("series-x") && !text.Contains("\"language\""),
            "a shared copy carries no language, console, screen nor speakers");

        var bright = new Presets.Preset { Name = "Bright", Settings = new Dictionary<string,object> { {"upscaler","fsr"},
            {"display",new Dictionary<string,object> { {"mode","windowed"}, {"hdr","on"}, {"hdr_peak",1000}, {"hdr_paper_white",250}, {"hdr_black",10}, {"refresh",144} }},
            {"title_settings",new Dictionary<string,object> { {"frame_rate","60"}, {"gamma","20"}, {"hdr_peak_brightness","1000"}, {"hdr_black_level","40"}, {"hdr_brightness","60"} }} } };
        var sent = Presets.Import(Presets.Export(bright));
        var sentShown = Inner(sent.Settings,"display"); var sentTitle = Inner(sent.Settings,"title_settings");
        Need(sentShown.Get("mode") as string == "windowed" && sentTitle.Get("frame_rate") as string == "60"
            && Presets.ThisScreen["display"].All(k => !sentShown.ContainsKey(k)) && Presets.ThisScreen["title_settings"].All(k => !sentTitle.ContainsKey(k)),
            "a shared copy carries no HDR, refresh nor gamma, the display mode and frame rate kept");
        var here = Graphics("dlss");
        Inner(here,"display")["hdr"] = "off"; Inner(here,"display")["hdr_peak"] = 600;
        here["title_settings"] = new Dictionary<string,object> { {"gamma","12"}, {"frame_rate","30"} };
        var got = Presets.Received(bright,here);
        var gotShown = Inner(got.Settings,"display"); var gotTitle = Inner(got.Settings,"title_settings");
        Need(got.Name == "Bright" && got.Settings.Get("upscaler") as string == "fsr" && gotShown.Get("mode") as string == "windowed" && gotTitle.Get("frame_rate") as string == "60",
            "a received preset keeps the friend's settings");
        Need(gotShown.Get("hdr") as string == "off" && Convert.ToInt32(gotShown.Get("hdr_peak")) == 600 && !gotShown.ContainsKey("hdr_paper_white") && !gotShown.ContainsKey("hdr_black")
            && !gotShown.ContainsKey("refresh") && !gotShown.ContainsKey("monitor") && gotTitle.Get("gamma") as string == "12" && !gotTitle.ContainsKey("hdr_brightness"),
            "a received preset takes this PC's HDR, refresh and gamma, never its screen");
        Need(Inner(bright.Settings,"display").Get("hdr") as string == "on" && Inner(bright.Settings,"title_settings").Get("gamma") as string == "20","the file read left untouched");
        var alone = Presets.Received(new Presets.Preset { Name = "Alone", Settings = new Dictionary<string,object> { {"upscaler","xess"},
            {"display",new Dictionary<string,object> { {"hdr","on"} }}, {"title_settings",new Dictionary<string,object> { {"gamma","20"} }} } },null);
        Need(!alone.Settings.ContainsKey("display") && !alone.Settings.ContainsKey("title_settings") && alone.Settings.Get("upscaler") as string == "xess",
            "nothing of this PC's to keep: the friend's HDR and gamma left out");
    }

    static void Previous(string root) {
        string home = Path.Combine(root,"previous"), game = Path.Combine(home,"games","3333333333333333");
        WriteGraphics(game,Graphics("dlss"));
        string mine = File.ReadAllText(GraphicsSettings.PathIn(game));
        Presets.Save(home,"Theirs",new Dictionary<string,object> { {"upscaler","xess"} },Now);
        Need(!PresetInUse.HasPrevious(game,Me) && !PresetInUse.RestorePrevious(home,game,Me,Now),"nothing to restore before a preset is loaded");
        PresetInUse.Switch(home,game,Me,Named(home,"Theirs"),Now);
        Need(PresetInUse.Of(game,Me) == "Theirs" && Read(GraphicsSettings.PathIn(game)).Get("upscaler") as string == "xess","the preset loaded");
        Need(PresetInUse.HasPrevious(game,Me) && !PresetInUse.HasPrevious(game,Second),"the settings before it kept for this player profile only");
        var edited = Read(GraphicsSettings.PathIn(game)); edited["dlss_mode"] = "performance"; WriteGraphics(game,edited);
        Need(PresetInUse.RestorePrevious(home,game,Me,Now.AddMinutes(1)),"the previous settings restored");
        Need(File.ReadAllText(GraphicsSettings.PathIn(game)) == mine && PresetInUse.Of(game,Me) == null,"the file as it was, no preset in use as before");
        Need(Named(home,"Theirs").Settings.Get("dlss_mode") as string == "performance","the change made while it was in use kept in the preset left");
        Need(!PresetInUse.HasPrevious(game,Me) && !File.Exists(PresetInUse.PreviousIn(game)),"restored once: the copy gone");

        Presets.Save(home,"Mine",Read(GraphicsSettings.PathIn(game)),Now);
        PresetInUse.Set(game,Me,"Mine");
        PresetInUse.Switch(home,game,Me,Named(home,"Theirs"),Now.AddMinutes(2));
        Need(PresetInUse.RestorePrevious(home,game,Me,Now.AddMinutes(3)) && PresetInUse.Of(game,Me) == "Mine"
            && Read(GraphicsSettings.PathIn(game)).Get("upscaler") as string == "dlss","the preset in use before it in use again");

        Func<string,object,string> doc = (player,graphics) => Files.Json.Serialize(new Dictionary<string,object> { {"format",PresetInUse.PreviousFormat},
            {"version",PresetInUse.Version}, {"player",player}, {"preset",null}, {"graphics",graphics} });
        foreach (string bad in new[]{ doc(Me,"{\"format\":\"coroq-graphics\",\"version\":99}"), doc(Second,mine), doc(Me,"not json"), doc(Me,null),
                doc(Me,mine).Replace(PresetInUse.PreviousFormat,"other"), "not json" }) {
            File.WriteAllText(PresetInUse.PreviousIn(game),bad);
            Need(!PresetInUse.HasPrevious(game,Me),"a copy refused: " + bad);
        }
        File.WriteAllText(PresetInUse.PreviousIn(game),doc(Me,mine));
        Need(PresetInUse.HasPrevious(game,Me),"a sound copy offered");
        File.Delete(GraphicsSettings.PathIn(game));
        PresetInUse.KeepPrevious(game,Me);
        Need(!File.Exists(PresetInUse.PreviousIn(game)),"no settings file: an older copy never offered");
    }

    static void InUse(string root) {
        string home = Path.Combine(root,"in-use");
        string game = Path.Combine(home,"games","1111111111111111"), other = Path.Combine(home,"games","2222222222222222");
        var homes = new[]{ home, game, other };
        WriteGraphics(game,Graphics("dlss")); WriteGraphics(other,Graphics("xess"));
        string overlay = Path.Combine(game,OverlayKey.FileName);
        const string Addons = "[dlc]\nenabled = true\ndisabled = [\"preorderpack\"]\n";
        File.WriteAllText(overlay,Addons);
        Need(PresetInUse.Of(game,Me) == null && PresetInUse.Find(game,Me,Presets.List(home)) == null,"none in use at first");

        var quality = Presets.Save(home,"Quality",Read(GraphicsSettings.PathIn(game)),Now);
        PresetInUse.Set(game,Me,quality.Name);
        Need(PresetInUse.Of(game,Me) == "Quality" && PresetInUse.Of(game,Second) == null && PresetInUse.Of(other,Me) == null,"one game and one player profile");
        var edited = Graphics("fsr"); edited["dlss_mode"] = "performance"; WriteGraphics(game,edited);
        Presets.Save(home,"Speed",new Dictionary<string,object> { {"upscaler","xess"}, {"dlss_mode","balanced"},
            {"display",new Dictionary<string,object> { {"mode","windowed"}, {"monitor",@"\\.\DISPLAY7"} }} },Now);
        PresetInUse.Switch(home,game,Me,Named(home,"Speed"),Now);
        var kept = Named(home,"Quality").Settings;
        Need(kept.Get("upscaler") as string == "fsr" && kept.Get("dlss_mode") as string == "performance","the changes made while Quality was in use kept in it");
        var now = Read(GraphicsSettings.PathIn(game));
        Need(now.Get("upscaler") as string == "xess" && now.Get("dlss_mode") as string == "balanced" && PresetInUse.Of(game,Me) == "Speed","Speed loaded and in use");
        Need(now.Get("language") as string == "fr" && now.Get("console_request") as string == "series-s" && Inner(now,"display").Get("monitor") as string == @"\\.\DISPLAY2"
            && Inner(now,"display").Get("mode") as string == "windowed" && Inner(now,"audio").Get("device") as string == "{0.0.0.00000000}.{mine}",
            "the language, console, screen and speakers of this PC kept");
        Need(File.ReadAllText(overlay) == Addons,"the add-ons chosen untouched");
        string before = File.ReadAllText(GraphicsSettings.PathIn(game));
        PresetInUse.Switch(home,game,Me,Named(home,"speed"),Now.AddMinutes(1));
        Need(File.ReadAllText(GraphicsSettings.PathIn(game)) == before && PresetInUse.Of(game,Me) == "Speed","the preset in use asked again: nothing written");
        Need(PresetInUse.Keep(home,game,Me,Now) && Inner(Named(home,"Speed").Settings,"display").Get("monitor") as string == @"\\.\DISPLAY2","the state kept in the preset in use");
        string speedText = File.ReadAllText(Named(home,"Speed").File);
        Need(!PresetInUse.Keep(home,game,Me,Now.AddMinutes(3)) && File.ReadAllText(Named(home,"Speed").File) == speedText,"nothing changed: nothing written");

        PresetInUse.Leave(home,game,Me,Now);
        Need(PresetInUse.Of(game,Me) == null && !File.Exists(PresetInUse.PathIn(game)),"left: none in use, the marker file gone");

        PresetInUse.Set(game,Me,"Speed"); PresetInUse.Set(game,Second,"Quality"); PresetInUse.Set(other,Me,"Quality");
        Need(PresetInUse.Of(game,Second) == "Quality" && PresetInUse.Of(game,Me) == "Speed" && PresetInUse.Of(other,Me) == "Quality","each player profile and game its own");
        Need(Why(() => Presets.Rename(home,Named(home,"Speed"),"  quality ")) == "presetNameTaken","a name taken, whatever its case");
        Need(Why(() => Presets.Rename(home,Named(home,"Speed")," \t ")) == "presetBadName","an empty name refused");
        Need(Why(() => Presets.Rename(home,new Presets.Preset { Name = "Gone", File = Path.Combine(Presets.Folder(home),"gone.json") },"Other")) == "presetMissing","a preset gone");
        var renamed = Presets.Rename(home,Named(home,"Quality"),"  Night\u0007 drive ");
        PresetInUse.Renamed(homes,"Quality",renamed.Name);
        var list = Presets.List(home);
        Need(renamed.Name == "Night drive" && Presets.Find(list,"Quality") == null && Presets.Find(list,"Night drive") != null && list.Count == 2,"renamed in its own file");
        Need(Read(Presets.Find(list,"Night drive").File).Get("format") as string == Presets.Format
            && Presets.Find(list,"Night drive").Settings.Get("upscaler") as string == "fsr","the renamed file still the same preset");
        Need(PresetInUse.Of(game,Second) == "Night drive" && PresetInUse.Of(other,Me) == "Night drive" && PresetInUse.Of(game,Me) == "Speed","every game's preset in use follows the name");
        Need(Presets.Rename(home,Named(home,"Speed"),"SPEED").Name == "SPEED","its own name in another case");
        PresetInUse.Renamed(homes,"Speed","SPEED");
        Need(PresetInUse.Of(game,Me) == "SPEED","the new case followed");

        Presets.Delete(Named(home,"SPEED"));
        Need(PresetInUse.Find(game,Me,Presets.List(home)) == null && !PresetInUse.Keep(home,game,Me,Now),"a deleted preset never kept again");
        Need(Presets.List(home).Count == 1,"the deleted preset not written back");
        PresetInUse.Forget(homes,"speed");
        Need(PresetInUse.Of(game,Me) == null && PresetInUse.Of(game,Second) == "Night drive","forgotten in every game, the others kept");

        PresetInUse.Set(game,Me,"Night drive");
        var newer = Graphics("dlss"); newer["version"] = GraphicsSettings.Version + 1; WriteGraphics(game,newer);
        string night = File.ReadAllText(Named(home,"Night drive").File);
        Need(!PresetInUse.Keep(home,game,Me,Now) && File.ReadAllText(Named(home,"Night drive").File) == night,"a newer version's settings never kept");
        bool refusedPlayer = false;
        try { PresetInUse.Set(game,"../x","Night drive"); } catch (ArgumentException) { refusedPlayer = true; }
        Need(refusedPlayer,"a player profile id checked");

        foreach (string bad in new[]{
                "{\"format\":\"coroq-preset-in-use\",\"version\":1,\"players\":{\"../x\":\"Night drive\"}}",
                "{\"format\":\"coroq-preset-in-use\",\"version\":1,\"players\":{\"default\":\"a\",\"default\":\"b\"}}",
                "{\"format\":\"coroq-preset-in-use\",\"version\":2,\"players\":{\"default\":\"Night drive\"}}",
                "{\"format\":\"coroq-preset-in-use\",\"version\":1,\"players\":{\"default\":\"  Night drive\"}}",
                "{\"format\":\"other\"}", "not json" }) {
            File.WriteAllText(PresetInUse.PathIn(other),bad);
            Need(PresetInUse.Of(other,Me) == null && PresetInUse.Read(other).Count == 0,"a tampered marker file read as none: " + bad);
        }
    }

    static void Words() {
        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            foreach (string key in new[]{"presetInUseHint","presetRename","presetRenameDo","presetRenamed","presetMissing","presetExportOwnFile","presetRestore"})
                Need(l.T(key).Trim().Length > 0,code + ": " + key);
            Need(l.T("presetNameTaken","Night drive").Contains("Night drive"),code + ": presetNameTaken names the preset");
            Need(l.T("presetRename").EndsWith("…",StringComparison.Ordinal) && !l.T("presetRenameDo").EndsWith("…",StringComparison.Ordinal),code + ": Rename… opens the field, Rename does it");
        }
    }
}

internal sealed partial class Shell {
    internal static void PresetProfilesWindowChecks(string root,string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("presetProfiles (window): " + what); };
        Action<Button> click = b => b.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
        string title = Path.Combine(root,"title-presets"); Directory.CreateDirectory(title);
        File.WriteAllText(Path.Combine(title,"MicrosoftGame.config"),"<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(Path.Combine(title,"title.exe"),"a stand-in, not a title");
        var p = new Preferences { onboarded = true, language = "en", data = Path.Combine(root,"presets-data"), cache = Path.Combine(root,"presets-cache") };
        var shell = new Shell(home,p,false);
        var game = shell.AddGame(Path.Combine(title,"title.exe"));
        string settings = shell.TitleHome(game), me = PlayerProfiles.DefaultId;
        shell.hardware = Hardware.Sample();
        var start = GraphicsSettings.Defaults(); start.Upscaler = "dlss"; start.DlssMode = "quality"; start.Save(settings,"self-test");
        Presets.Save(home,"Quality",Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(GraphicsSettings.PathIn(settings))),DateTime.UtcNow);
        Presets.Save(home,"Speed",new Dictionary<string,object> { {"upscaler","fsr"}, {"dlss_mode","performance"} },DateTime.UtcNow);
        PresetInUse.Set(settings,me,"Quality");
        var edit = GraphicsSettings.Load(settings); edit.DlssMode = "balanced"; edit.Save(settings,"self-test");

        shell.current = game; shell.page = "details"; shell.detailsTab = "settings"; shell.gamePage = 0;
        shell.lastPageFailure = null;
        shell.RenderPage(false);
        need(shell.lastPageFailure == null,"the game's settings drawn" + (shell.lastPageFailure == null ? "" : ": " + shell.lastPageFailure.Message));
        Func<Button> opener = () => shell.gameHeadHost == null ? null
            : Logical(shell.gameHeadHost).OfType<Button>().FirstOrDefault(b => NameOf(b).StartsWith(GameMenu.Tr("en","menu.presets"),StringComparison.Ordinal));
        Func<List<Button>> buttons = () => shell.presetsMenu == null ? new List<Button>() : Logical(shell.presetsMenu).OfType<Button>().ToList();
        Func<string,Button> line = name => buttons().FirstOrDefault(b => NameOf(b).StartsWith(shell.T("presetLoad") + ": " + name,StringComparison.Ordinal));
        Func<string,Button> named = name => buttons().FirstOrDefault(b => NameOf(b) == name);
        Func<bool> ruleShown = () => shell.presetsMenu != null && Logical(shell.presetsMenu).OfType<TextBlock>().Any(t => t.Text == shell.T("presetInUseHint"));

        need(opener() != null,"the Presets button");
        click(opener());
        need(shell.presetsOpen && shell.presetsMenu != null,"the menu opens");
        var quality = line("Quality");
        need(quality != null && NameOf(quality) == shell.T("presetLoad") + ": Quality, " + shell.T("selected") && !quality.IsEnabled,"Quality ticked as in use, not offered again");
        need(line("Speed") != null && line("Speed").IsEnabled && NameOf(line("Speed")) == shell.T("presetLoad") + ": Speed","Speed offered");
        need(named(shell.T("presetRename")) != null && ruleShown(),"Rename… and the rule of the preset in use");
        click(line("Speed"));
        need(PresetInUse.Of(settings,me) == "Speed" && GraphicsSettings.Load(settings).Upscaler == "fsr","Speed loaded and in use");
        need(Presets.Find(Presets.List(home),"Quality").Settings.Get("dlss_mode") as string == "balanced","Quality kept the change made while it was in use");

        click(opener());
        need(named(shell.T("presetRename")) != null,"Rename… for Speed");
        click(named(shell.T("presetRename")));
        var field = shell.presetsMenu == null ? null : Logical(shell.presetsMenu).OfType<TextBox>().FirstOrDefault();
        need(field != null && field.Text == "Speed","the name to change given");
        field.Text = "Fast";
        need(named(shell.T("presetRenameDo")) != null,"the Rename button");
        click(named(shell.T("presetRenameDo")));
        var list = Presets.List(home);
        need(Presets.Find(list,"Fast") != null && Presets.Find(list,"Speed") == null && PresetInUse.Of(settings,me) == "Fast","renamed and still in use");

        click(opener());
        var console = named(shell.T("consoleImage"));
        need(console != null && console.IsEnabled,"the console's picture offered");
        click(console);
        need(PresetInUse.Of(settings,me) == null,"the console's picture: no preset in use");
        click(opener());
        need(named(shell.T("presetRename")) == null && !ruleShown() && line("Fast") != null && line("Fast").IsEnabled,"nothing in use: no Rename…, no rule, Fast offered");
        need(shell.ClosePresets(),"the menu closes");
        click(opener());
        var restore = named(shell.T("presetRestore"));
        need(restore != null && restore.IsEnabled,"the settings before the last preset loaded offered back");
        click(restore);
        var back = GraphicsSettings.Load(settings);
        need(PresetInUse.Of(settings,me) == "Quality" && back.Upscaler != "fsr" && back.DlssMode == "balanced","the settings before Speed back, Quality in use again");
        click(opener());
        need(named(shell.T("presetRestore")) == null,"restored once: no longer offered");
        need(shell.ClosePresets(),"the menu closes after the restore");
        Console.WriteLine("presetProfiles (window): the preset in use ticked in the Presets menu and not offered again, Rename… and its rule; another preset loaded keeps the changes"
            + " in the one left; Rename… gives the name and renames it in use; the console's picture leaves it; the settings before the last preset loaded restored once");
    }
}
}
