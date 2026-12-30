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
        Names(root);
        Words();
        Console.WriteLine("presetProfiles: shared files plain JSON only (a setting given twice, lenient quotes, comments, depth refused), the size limit before reading, the byte-order mark;"
            + " language, console, screen and speakers never taken from a preset nor shared; HDR, refresh and gamma never shared, this PC's kept at import;"
            + " an older preset in use taken over once with the changes made while it was, its files gone, a tampered one read as none, a newer settings file untouched;"
            + " renamed in its own file, a name taken refused; the words in every language");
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
            {"display",new Dictionary<string,object> { {"mode","windowed"}, {"color_filter",50}, {"hdr","on"}, {"hdr_look","soft"}, {"hdr_peak",1000}, {"hdr_paper_white",250}, {"hdr_black",10}, {"refresh",144} }},
            {"title_settings",new Dictionary<string,object> { {"frame_rate","60"}, {"gamma","20"}, {"hdr_peak_brightness","1000"}, {"hdr_black_level","40"}, {"hdr_brightness","60"} }} } };
        var sent = Presets.Import(Presets.Export(bright));
        var sentShown = Inner(sent.Settings,"display"); var sentTitle = Inner(sent.Settings,"title_settings");
        Need(sentShown.Get("mode") as string == "windowed" && sentTitle.Get("frame_rate") as string == "60"
            && Presets.ThisScreen["display"].All(k => !sentShown.ContainsKey(k)) && Presets.ThisScreen["title_settings"].All(k => !sentTitle.ContainsKey(k)),
            "a shared copy carries no color filter, HDR, refresh nor gamma, the display mode and frame rate kept");
        var here = Graphics("dlss");
        Inner(here,"display")["hdr"] = "off"; Inner(here,"display")["hdr_peak"] = 600;
        here["title_settings"] = new Dictionary<string,object> { {"gamma","12"}, {"frame_rate","30"} };
        var got = Presets.Received(bright,here);
        var gotShown = Inner(got.Settings,"display"); var gotTitle = Inner(got.Settings,"title_settings");
        Need(got.Name == "Bright" && got.Settings.Get("upscaler") as string == "fsr" && gotShown.Get("mode") as string == "windowed" && gotTitle.Get("frame_rate") as string == "60",
            "a received preset keeps the friend's settings");
        Need(gotShown.Get("hdr") as string == "off" && Convert.ToInt32(gotShown.Get("hdr_peak")) == 600 && !gotShown.ContainsKey("color_filter") && !gotShown.ContainsKey("hdr_look") && !gotShown.ContainsKey("hdr_paper_white") && !gotShown.ContainsKey("hdr_black")
            && !gotShown.ContainsKey("refresh") && !gotShown.ContainsKey("monitor") && gotTitle.Get("gamma") as string == "12" && !gotTitle.ContainsKey("hdr_brightness"),
            "a received preset takes this PC's color filter, HDR, refresh and gamma, never its screen");
        Need(Inner(bright.Settings,"display").Get("hdr") as string == "on" && Inner(bright.Settings,"title_settings").Get("gamma") as string == "20","the file read left untouched");
        var alone = Presets.Received(new Presets.Preset { Name = "Alone", Settings = new Dictionary<string,object> { {"upscaler","xess"},
            {"display",new Dictionary<string,object> { {"hdr","on"} }}, {"title_settings",new Dictionary<string,object> { {"gamma","20"} }} } },null);
        Need(!alone.Settings.ContainsKey("display") && !alone.Settings.ContainsKey("title_settings") && alone.Settings.Get("upscaler") as string == "xess",
            "nothing of this PC's to keep: the friend's HDR and gamma left out");
    }

    internal static void Mark(string settings,string player,string name) {
        File.WriteAllText(PresetInUse.PathIn(settings),Files.Json.Serialize(new Dictionary<string,object> { {"format",PresetInUse.Format}, {"version",PresetInUse.Version},
            {"players",new Dictionary<string,object> { {player,name} }} }));
    }
    static PresetState StateIn(string home,string settings) {
        var pc = new PresetPc();
        return GraphicsPresets.State(GraphicsSettings.Load(settings),GraphicsPresets.List(Presets.List(home),pc),pc);
    }
    static void InUse(string root) {
        string home = Path.Combine(root,"in-use");
        string game = Path.Combine(home,"games","1111111111111111"), other = Path.Combine(home,"games","2222222222222222");
        WriteGraphics(game,Graphics("dlss")); WriteGraphics(other,Graphics("xess"));
        string overlay = Path.Combine(game,OverlayKey.FileName), previous = Path.Combine(game,PresetInUse.PreviousName);
        const string Addons = "[dlc]\nenabled = true\ndisabled = [\"preorderpack\"]\n";
        File.WriteAllText(overlay,Addons);
        Need(PresetInUse.Of(game,Me) == null && !PresetInUse.Adopt(home,game,Me,Now),"nothing to take over at first");

        Presets.Save(home,"Quality",Read(GraphicsSettings.PathIn(game)),Now);
        Mark(game,Me,"Quality"); File.WriteAllText(previous,"{}");
        Need(PresetInUse.Of(game,Me) == "Quality" && PresetInUse.Of(game,Second) == null && PresetInUse.Of(other,Me) == null,"one game and one player profile");
        var edited = Graphics("fsr"); edited["dlss_mode"] = "performance"; edited["frame_generation"] = "4x"; WriteGraphics(game,edited);
        Need(PresetInUse.Adopt(home,game,Me,Now),"the preset in use taken over");
        var kept = Named(home,"Quality").Settings;
        Need(kept.Get("upscaler") as string == "fsr" && kept.Get("dlss_mode") as string == "performance","the changes made while Quality was in use kept in it");
        Need(!kept.ContainsKey(MfgUnlocker.Field) && Equals(Read(GraphicsSettings.PathIn(game)).Get(MfgUnlocker.Field),true),"MFG Unlocker's box: ticked in the settings at 4x, not named by the preset");
        var state = StateIn(home,game);
        Need(state.Recorded && state.Preset.Own && state.Preset.Name == "Quality" && !state.Custom,"in use as it is (" + String.Join(",",state.Rows) + ")");
        var now = Read(GraphicsSettings.PathIn(game));
        Need(now.Get("language") as string == "fr" && now.Get("console_request") as string == "series-s" && now.Get("upscaler") as string == "fsr"
            && Inner(now,"display").Get("monitor") as string == @"\\.\DISPLAY2" && Inner(now,"audio").Get("device") as string == "{0.0.0.00000000}.{mine}","the game's settings as they were");
        Need(!File.Exists(PresetInUse.PathIn(game)) && !File.Exists(previous) && File.ReadAllText(overlay) == Addons,"the older files gone, the add-ons chosen untouched");
        Need(!PresetInUse.Adopt(home,game,Me,Now),"taken over once");

        string plain = File.ReadAllText(GraphicsSettings.PathIn(other));
        Mark(other,Me,"Gone");
        Need(!PresetInUse.Adopt(home,other,Me,Now) && File.ReadAllText(GraphicsSettings.PathIn(other)) == plain && !File.Exists(PresetInUse.PathIn(other)),"a preset that no longer exists: nothing written");
        Mark(other,Second,"Quality");
        Need(!PresetInUse.Adopt(home,other,Me,Now) && File.ReadAllText(GraphicsSettings.PathIn(other)) == plain,"another player profile's preset not taken");

        var newer = Graphics("dlss"); newer["version"] = GraphicsSettings.Version + 1; WriteGraphics(other,newer); Mark(other,Me,"Quality");
        string quality = File.ReadAllText(Named(home,"Quality").File), ahead = File.ReadAllText(GraphicsSettings.PathIn(other));
        Need(!PresetInUse.Adopt(home,other,Me,Now) && File.ReadAllText(Named(home,"Quality").File) == quality && File.ReadAllText(GraphicsSettings.PathIn(other)) == ahead
            && File.Exists(PresetInUse.PathIn(other)),"a newer version's settings never kept, left for that version");

        foreach (string bad in new[]{
                "{\"format\":\"coroq-preset-in-use\",\"version\":1,\"players\":{\"default\":\"a\",\"default\":\"b\"}}",
                "{\"format\":\"coroq-preset-in-use\",\"version\":2,\"players\":{\"default\":\"Quality\"}}",
                "{\"format\":\"coroq-preset-in-use\",\"version\":1,\"players\":{\"default\":\"  Quality\"}}",
                "{\"format\":\"other\"}", "not json" }) {
            File.WriteAllText(PresetInUse.PathIn(other),bad);
            Need(PresetInUse.Of(other,Me) == null,"a tampered marker file read as none: " + bad);
        }
    }

    static void Names(string root) {
        string home = Path.Combine(root,"names");
        Presets.Save(home,"Quality",Graphics("fsr"),Now); Presets.Save(home,"Speed",Graphics("xess"),Now);
        Need(Why(() => Presets.Rename(home,Named(home,"Speed"),"  quality ")) == "presetNameTaken","a name taken, whatever its case");
        Need(Why(() => Presets.Rename(home,Named(home,"Speed")," \t ")) == "presetBadName","an empty name refused");
        Need(Why(() => Presets.Rename(home,new Presets.Preset { Name = "Gone", File = Path.Combine(Presets.Folder(home),"gone.json") },"Other")) == "presetMissing","a preset gone");
        var renamed = Presets.Rename(home,Named(home,"Quality"),"  Night\u0007 drive ");
        var list = Presets.List(home);
        Need(renamed.Name == "Night drive" && Presets.Find(list,"Quality") == null && Presets.Find(list,"Night drive") != null && list.Count == 2,"renamed in its own file");
        Need(Read(Presets.Find(list,"Night drive").File).Get("format") as string == Presets.Format
            && Presets.Find(list,"Night drive").Settings.Get("upscaler") as string == "fsr","the renamed file still the same preset");
        Need(Presets.Rename(home,Named(home,"Speed"),"SPEED").Name == "SPEED","its own name in another case");
        Presets.Delete(Named(home,"SPEED"));
        Need(Presets.List(home).Count == 1,"deleted");
    }

    static void Words() {
        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            foreach (string key in new[]{"presetInUse","presetKeeps","presetSaveAs","presetRename","presetRenameDo","presetMissing","presetExportOwnFile"})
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
        Presets.Save(home,"Evening",Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(GraphicsSettings.PathIn(settings))),DateTime.UtcNow);
        Presets.Save(home,"Speed",new Dictionary<string,object> { {"upscaler","fsr"}, {"dlss_mode","performance"} },DateTime.UtcNow);
        PresetProfilesChecks.Mark(settings,me,"Evening");
        var edit = GraphicsSettings.Load(settings); edit.DlssMode = "balanced"; edit.Save(settings,"self-test");
        shell.AdoptPresets();
        need(Presets.Find(Presets.List(home),"Evening").Settings.Get("dlss_mode") as string == "balanced" && !File.Exists(PresetInUse.PathIn(settings)),"an older preset in use taken over with its changes");

        shell.current = game; shell.page = "details"; shell.detailsTab = "settings";
        Action<string> draw = what => {
            shell.lastPageFailure = null; shell.RenderPage(false);
            need(shell.lastPageFailure == null,what + ": the page drawn" + (shell.lastPageFailure == null ? "" : ": " + shell.lastPageFailure.Message));
        };
        Func<GraphicsSettings> now = () => GraphicsSettings.Load(settings);
        Func<PresetState> state = () => shell.PresetStateOf(now());
        Func<List<Button>> offered = () => shell.pageHeld == 0 ? new List<Button>() : Logical(shell.TopLayer.Face).OfType<Button>().ToList();
        Func<string,Button> named = name => offered().FirstOrDefault(b => NameOf(b) == name || NameOf(b).StartsWith(name + ", ",StringComparison.Ordinal));
        Func<Button> picker = () => Logical(shell.pane.Rows[MenuMap.Preset].View.Host).OfType<Button>().First(b => NameOf(b).StartsWith(shell.M("preset.name"),StringComparison.Ordinal));
        Func<string,Button> beside = key => Logical(shell.pane.Rows[MenuMap.Preset].View.Host).OfType<Button>().FirstOrDefault(b => NameOf(b) == shell.M(key));
        Func<string,Button> inSheet = name => Logical(shell.TopLayer.Face).OfType<Button>().First(b => NameOf(b) == name);
        Action<string> open = what => { click(picker()); need(shell.pageHeld == 1 && offered().Count > 4,what + ": the list opens"); };

        draw("at first");
        need(!state().Custom && state().Preset.Name == "Evening" && NameOf(picker()).Contains("Evening"),"Evening in use, said on the picker (" + NameOf(picker()) + ")");
        need(beside("preset.undo") == null && beside("preset.revert") == null && beside("preset.save") == null,"nothing to undo, to go back to or to save");
        open("at first");
        need(System.Windows.Automation.AutomationProperties.GetItemStatus(named("Evening")) == shell.T("presetInUse")
            && System.Windows.Automation.AutomationProperties.GetItemStatus(named("Speed")).Length == 0,"Evening ticked, Speed not");
        click(named("Speed"));
        need(shell.pageHeld == 0 && state().Preset.Name == "Speed" && !state().Custom && now().Upscaler == "fsr" && now().DlssMode == "performance","Speed picked");
        need(Presets.Find(Presets.List(home),"Evening").Settings.Get("dlss_mode") as string == "balanced","Evening left as it was");
        need(beside("preset.undo") != null,"the pick can be undone");
        click(beside("preset.undo"));
        need(state().Preset.Name == "Evening" && now().Upscaler == "dlss" && now().DlssMode == "balanced" && beside("preset.undo") == null,"undone: the settings before it, Evening in use again");

        open("again"); click(named("Speed"));
        var g = now(); g.CrowdDensity = 50; g.TextureDetail = 2; shell.SaveGraphics(g); draw("two changes");
        need(state().Custom && state().Preset.Name == "Speed" && state().Rows.Count == 2 && beside("preset.undo") == null && beside("preset.revert") != null && beside("preset.save") != null,
            "two changes: Custom, from Speed (" + String.Join(",",state().Rows) + ")");
        click(beside("preset.revert"));
        need(!state().Custom && state().Preset.Name == "Speed" && now().CrowdDensity != 50 && now().TextureDetail != 2,"Revert: Speed as picked");

        open("to rename"); click(named(shell.T("presetRename") + ", Speed"));
        var field = Logical(shell.TopLayer.Face).OfType<TextBox>().Single();
        need(field.Text == "Speed" && inSheet(shell.T("presetRenameDo")).IsEnabled,"the name to change given");
        field.Text = " ";
        need(!inSheet(shell.T("presetRenameDo")).IsEnabled,"no empty name");
        field.Text = "Fast";
        click(inSheet(shell.T("presetRenameDo")));
        need(Presets.Find(Presets.List(home),"Fast") != null && Presets.Find(Presets.List(home),"Speed") == null && state().Preset.Name == "Fast" && !state().Custom,"renamed and still in use");

        g = now(); g.TrafficDensity = 50; shell.SaveGraphics(g); draw("one change");
        click(beside("preset.save"));
        field = Logical(shell.TopLayer.Face).OfType<TextBox>().Single();
        need(field.Text == "Fast","its name proposed");
        click(inSheet(shell.M("preset.save")));
        need(shell.pageHeld == 1 && state().Custom,"a preset of that name exists: asked first");
        click(inSheet(shell.T("presetReplaceYes")));
        need(!state().Custom && Presets.Find(Presets.List(home),"Fast").Settings.Get("traffic_density").Equals(50),"saved in Fast, no longer Custom");

        open("to delete"); click(named(shell.T("presetDelete") + ", Fast"));
        need(shell.pageHeld == 1 && Presets.Find(Presets.List(home),"Fast") != null,"asked before it goes");
        click(inSheet(shell.T("presetDelete")));
        need(Presets.Find(Presets.List(home),"Fast") == null && now().Upscaler == "fsr" && now().Field(GraphicsPresets.Record) == null,"deleted, the settings stay");
        Console.WriteLine("presetProfiles (window): an older preset in use taken over with its changes; the list, the one in use ticked, a pick and its Undo, Custom counted and Revert,"
            + " Rename and Save with the name given, asked before a preset is replaced or deleted");
    }
}
}
