// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void Warp42KeysChecks(string root,string home) {
        const string S = "warp42Keys";
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException(S + ": " + what); };
        Func<IEnumerable,string> words = values => String.Join(",",values.Cast<object>().Select(v => Convert.ToString(v,CultureInfo.InvariantCulture)));
        string dir = Path.Combine(root,"warp42-keys"); Directory.CreateDirectory(dir);
        string path = GraphicsSettings.PathIn(dir);
        Func<Dictionary<string,object>,GraphicsSettings> fileWith = fields => {
            var all = new Dictionary<string,object> { {"format",GraphicsSettings.Format}, {"version",GraphicsSettings.Version} };
            foreach (var pair in fields) all[pair.Key] = pair.Value;
            File.WriteAllText(path,Files.Json.Serialize(all));
            return GraphicsSettings.LoadFile(path);
        };
        Func<Dictionary<string,object>> disk = () => Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
        var warp = new[]{"frame_warp","frame_warp_reach","frame_warp_edges"};

        var contract = SettingsContractChecks.Contract();
        var keys = (Dictionary<string,object>)contract["keys"];
        need(FrameWarpKeys.SequenceEqual(warp),"the three keys in F10's order");
        foreach (string key in warp) {
            var spec = keys.Get(key) as Dictionary<string,object>;
            need(spec != null,key + " in the contract");
            need(spec.Get("effect") as string == "live" && GraphicsSettings.Effects[key] == "live" && When(key) == "live",key + ": live");
            need(spec.Get("label") as string == "menu." + key,key + ": its label (" + spec.Get("label") + ")");
        }
        var on = (Dictionary<string,object>)keys["frame_warp"];
        need(on.Get("type") as string == "bool" && Equals(on.Get("default"),false) && !on.ContainsKey("values") && !on.ContainsKey("card"),
            "frame_warp: a switch, off by default, for every card");
        var reach = (Dictionary<string,object>)keys["frame_warp_reach"];
        need(reach.Get("type") as string == "integer" && words((ArrayList)reach["values"]) == words(GraphicsSettings.FrameWarpReaches)
            && words(GraphicsSettings.FrameWarpReaches) == "10,15,19,25,30,40" && Convert.ToInt32(reach["default"]) == GraphicsSettings.FrameWarpReachDefault
            && GraphicsSettings.FrameWarpReachDefault == 19 && reach.Get("unit") as string == "0.1 degree",
            "frame_warp_reach: " + words((ArrayList)reach["values"]) + " in tenths of a degree, 19 by default");
        var edges = (Dictionary<string,object>)keys["frame_warp_edges"];
        need(edges.Get("type") as string == "word" && words((ArrayList)edges["values"]) == words(GraphicsSettings.FrameWarpEdgeFills)
            && words(GraphicsSettings.FrameWarpEdgeFills) == "mirror,stretch" && edges.Get("default") as string == GraphicsSettings.FrameWarpEdgeFills[0],
            "frame_warp_edges: mirror, stretch, mirror by default");
        var cases = ((ArrayList)contract["cases"]).Cast<Dictionary<string,object>>().Select(c => c.Get("name") as string).ToList();
        need(new[]{"frame warp missing","frame warp chosen","frame warp out of its lists"}.All(cases.Contains),"the contract's three cases");
        var menuKeys = new List<string> { "menu.frame_warp", "menu.frame_warp.help", "menu.frame_warp_reach", "menu.frame_warp_reach.help", "menu.frame_warp_edges",
            "menu.frame_warp_edges.help", "search.menu.frame_warp", "search.menu.frame_warp_reach", "search.menu.frame_warp_edges" };
        menuKeys.AddRange(GraphicsSettings.FrameWarpEdgeFills.Select(w => "menu.frame_warp_edges." + w));
        foreach (string code in Locale.Codes) {
            var menu = GameMenu.Texts(code);
            var lacks = menuKeys.Where(k => !menu.ContainsKey(k) || String.IsNullOrWhiteSpace(menu[k])).ToList();
            need(lacks.Count == 0,code + ": F10's texts (" + String.Join(",",lacks) + ")");
        }

        var none = fileWith(new Dictionary<string,object>());
        need(!none.FrameWarp && none.FrameWarpReach == 19 && none.FrameWarpEdges == "mirror" && none.Refused.Count == 0,"no key: off, 19, mirror, nothing refused");
        foreach (int tenths in GraphicsSettings.FrameWarpReaches) {
            var g = fileWith(new Dictionary<string,object> { {"frame_warp_reach",tenths} });
            need(g.Refused.Count == 0 && g.FrameWarpReach == tenths,"frame_warp_reach = " + tenths + " taken");
        }
        foreach (string word in GraphicsSettings.FrameWarpEdgeFills) {
            var g = fileWith(new Dictionary<string,object> { {"frame_warp_edges",word} });
            need(g.Refused.Count == 0 && g.FrameWarpEdges == word,"frame_warp_edges = " + word + " taken");
        }
        var loose = fileWith(new Dictionary<string,object> { {"frame_warp",true}, {"frame_warp_edges"," Stretch "} });
        need(loose.Refused.Count == 0 && loose.FrameWarp && loose.FrameWarpEdges == "stretch","true, another case and spaces around a word: taken");
        foreach (var bad in new Dictionary<string,object[]> {
                {"frame_warp",new object[]{"yes","true",0,1,null}}, {"frame_warp_reach",new object[]{0,5,12,20,45,50,-1,1.9,"19",true,null}},
                {"frame_warp_edges",new object[]{"clamp","",1,true,null}} })
            foreach (object v in bad.Value) {
                var g = fileWith(new Dictionary<string,object> { {bad.Key,v} });
                object read = bad.Key == "frame_warp" ? (object)g.FrameWarp : bad.Key == "frame_warp_reach" ? (object)g.FrameWarpReach : g.FrameWarpEdges;
                object kept = bad.Key == "frame_warp" ? (object)false : bad.Key == "frame_warp_reach" ? (object)19 : "mirror";
                need(g.Refused.SequenceEqual(v == null ? new string[0] : new[]{bad.Key}) && Equals(read,kept),
                    bad.Key + " = " + (v == null ? "null" : Files.Json.Serialize(v)) + ": read at the default, refused unless null (" + String.Join(",",g.Refused) + ")");
            }

        fileWith(new Dictionary<string,object> { {"future_key",7}, {"upscaler","fsr"} });
        var mine = GraphicsSettings.LoadFile(path);
        mine.FrameWarp = true; mine.FrameWarpReach = 30; mine.FrameWarpEdges = "stretch";
        var f10 = disk(); f10["upscaler"] = "xess"; f10["updated_by"] = "overlay"; Files.WriteAtomic(path,Files.Json.Serialize(f10));
        mine.Save(dir,"launcher");
        var saved = disk();
        need(Equals(saved.Get("frame_warp"),true) && saved.Get("frame_warp_reach") is int && (int)saved["frame_warp_reach"] == 30 && saved.Get("frame_warp_edges") as string == "stretch",
            "true, a whole number and a word written (" + Files.Json.Serialize(saved.Get("frame_warp")) + "," + Files.Json.Serialize(saved.Get("frame_warp_reach")) + "," + Files.Json.Serialize(saved.Get("frame_warp_edges")) + ")");
        need(saved.Get("upscaler") as string == "xess" && saved.ContainsKey("future_key"),"F10's change and an unknown key kept");
        var back = GraphicsSettings.LoadFile(path);
        need(back.FrameWarp && back.FrameWarpReach == 30 && back.FrameWarpEdges == "stretch" && back.Refused.Count == 0,"read back as written");
        back.FrameWarp = false; back.FrameWarpReach = 19; back.FrameWarpEdges = "mirror"; back.Save(dir,"launcher");
        need(warp.All(k => !disk().ContainsKey(k)) && disk().Get("upscaler") as string == "xess","the defaults: no key (" + String.Join(",",warp.Where(disk().ContainsKey)) + ")");
        fileWith(new Dictionary<string,object> { {"frame_rate_cap",60} });
        var other = GraphicsSettings.LoadFile(path); other.Cap = 40; other.Save(dir,"launcher");
        need(warp.All(k => !disk().ContainsKey(k)),"a save of other keys writes none of the three");
        fileWith(new Dictionary<string,object> { {"frame_warp",true}, {"frame_warp_reach",25} });
        other = GraphicsSettings.LoadFile(path); other.Cap = 40; other.Save(dir,"launcher");
        need(Equals(disk().Get("frame_warp"),true) && (int)disk()["frame_warp_reach"] == 25 && !disk().ContainsKey("frame_warp_edges"),"F10's values left as the file says them");
        foreach (var taken in new Dictionary<string,object[]> {
                {"frame_warp",new object[]{true,false}}, {"frame_warp_reach",GraphicsSettings.FrameWarpReaches.Cast<object>().ToArray()},
                {"frame_warp_edges",GraphicsSettings.FrameWarpEdgeFills} }) {
            foreach (object v in taken.Value) need(Presets.Refused(new Dictionary<string,object> { {taken.Key,v} }) == null,"a preset takes " + taken.Key + " = " + Convert.ToString(v,CultureInfo.InvariantCulture));
        }
        need(Presets.Refused(new Dictionary<string,object> { {"frame_warp","yes"} }) != null && Presets.Refused(new Dictionary<string,object> { {"frame_warp_reach",20} }) != null
            && Presets.Refused(new Dictionary<string,object> { {"frame_warp_edges","clamp"} }) != null,"a preset refuses a value out of the lists");

        UiContext();
        Motion.Still = true;
        foreach (string code in new[]{"en","fr"}) {
            var shell = SettingsWindow(home,code);
            need(shell.locale.Code == code,code + ": the window in its language");
            Action<GraphicsSettings,string,int> build = (g,card,vendor) => {
                shell.hardware = Hardware.Sample(); shell.demoCapabilities = null;
                shell.hardware.gpus[0].name = card; shell.hardware.gpus[0].vendor = vendor; shell.hardware.gpus[0].device = null;
                shell.demoGraphics = g;
            };
            Func<List<string>> shown = () => shell.RowsShown("graphics").Where(warp.Contains).ToList();
            Func<string,SettingRow> row = shell.RowNow;
            string nvidia = "NVIDIA GeForce RTX 4070";
            build(GraphicsSettings.Defaults(),nvidia,0x10de);
            need(shown().SequenceEqual(warp.Take(1)),code + ": the switch alone while it is off, the reach and the edges hidden (" + String.Join(",",shown()) + ")");
            var said = shell.RowSaid("frame_warp");
            need(row("frame_warp").Label == WithoutAside(shell.M("menu.frame_warp")) && said.Contains(shell.M("menu.frame_warp.help")) && said.Contains(shell.M("menu.when.live"))
                && row("frame_warp").When == SettingRow.Live && !shell.RowWaits("frame_warp"),code + ": F10's name and line, live (" + String.Join(" | ",said) + ")");
            need(row("frame_warp").Kind == RowKind.Switch && row("frame_warp").Free && row("frame_warp").At == 0,code + ": the switch free and off by default");
            need(warp.All(k => shell.demoGraphics.Field(k) == null),code + ": nothing written by showing the page");
            shell.RowChoose("frame_warp",1);
            need(Equals(shell.demoGraphics.Field("frame_warp"),true),code + ": the switch written true");
            need(row("frame_warp").At == 1 && shown().SequenceEqual(warp) && row("frame_warp_reach").Free && row("frame_warp_edges").Free,
                code + ": the three rows in F10's order once it is on, the reach and the edges open (" + String.Join(",",shown()) + ")");
            foreach (string key in warp.Skip(1)) need(row(key).Label == shell.M("menu." + key) && shell.RowSaid(key).Contains(shell.M("menu." + key + ".help")),code + " " + key + ": F10's name and line");
            string[] degrees = GraphicsSettings.FrameWarpReaches.Select(t => (t / 10.0).ToString("0.#",shell.locale.Culture) + "\u00B0").ToArray();
            need(row("frame_warp_reach").Labels.SequenceEqual(degrees) && degrees[0] == "1\u00B0" && degrees[2] == (code == "fr" ? "1,9\u00B0" : "1.9\u00B0"),
                code + ": the reach's choices in degrees (" + String.Join(" | ",row("frame_warp_reach").Labels) + ")");
            string mirror = shell.M("menu.frame_warp_edges.mirror"), stretch = shell.M("menu.frame_warp_edges.stretch");
            need(row("frame_warp_edges").Labels.SequenceEqual(new[]{mirror,stretch}),code + ": the edges' two choices");
            need(row("frame_warp_reach").Value == degrees[2] && row("frame_warp_edges").Value == mirror,code + ": 1.9 and mirror picked by default");
            need(shell.demoGraphics.Field("frame_warp_reach") == null && shell.demoGraphics.Field("frame_warp_edges") == null,code + ": neither written by turning it on");
            shell.RowPick("frame_warp_reach",degrees[4]);
            need(shell.demoGraphics.Field("frame_warp_reach") is int && (int)shell.demoGraphics.Field("frame_warp_reach") == 30 && row("frame_warp_reach").Value == degrees[4],code + ": 3.0 written 30");
            shell.RowPick("frame_warp_edges",stretch);
            need(shell.demoGraphics.Field("frame_warp_edges") as string == "stretch" && row("frame_warp_edges").Value == stretch,code + ": stretched written");
            shell.RowPick("frame_warp_reach",degrees[2]); shell.RowPick("frame_warp_edges",mirror);
            need(shell.demoGraphics.Field("frame_warp_reach") == null && shell.demoGraphics.Field("frame_warp_edges") == null,code + ": 1.9 and mirror back to no key");
            shell.RowChoose("frame_warp",0);
            need(shell.demoGraphics.Field("frame_warp") == null && shown().SequenceEqual(warp.Take(1)),code + ": off again: no key, the two hidden");
            foreach (bool another in new[]{true,false}) {
                build(GraphicsSettings.FromText("{\"format\":\"coroq-graphics\",\"version\":1,\"upscaler\":\"dlss\",\"frame_warp\":true}"),nvidia,0x10de);
                shell.demoCapabilities = new Dictionary<string,object> { {"frame_warp",new Dictionary<string,object> { {"available",true}, {"reason_id",null}, {"next_start",another} }} };
                string when = another ? "menu.when.launch" : "menu.when.live";
                need(shown().SequenceEqual(warp) && warp.All(k => row(k).When == (another ? SettingRow.Next : SettingRow.Live) && shell.RowSaid(k).Contains(shell.M(when))),
                    code + ": in a game where " + (another ? "another program presents, at the next launch" : "the engine presents, at once"));
            }
            build(GraphicsSettings.FromText("{\"format\":\"coroq-graphics\",\"version\":1,\"upscaler\":\"dlss\",\"frame_warp\":true,\"frame_warp_reach\":15,\"frame_warp_edges\":\"stretch\"}"),nvidia,0x10de);
            need(row("frame_warp").At == 1 && row("frame_warp_reach").Value == degrees[1] && row("frame_warp_edges").Value == stretch && row("frame_warp_reach").Free,code + ": the file's values picked");

            foreach (bool warped in new[]{true,false}) {
                var played = GraphicsSettings.FromText("{\"format\":\"coroq-graphics\",\"version\":1,\"upscaler\":\"dlss\",\"frame_generation\":\"2x\"}"); played.FrameWarp = warped;
                build(played,nvidia,0x10de);
                string why = shell.CliSweepLock(GameMenu.Find("frame_generator"),played,"series-x")("xess");
                need(warped == (why == new Locale("en").T(FrameGen.WarpKey)),code + ": a sweep of the generators leaves XeSS out with Frame Warp on, and for no such reason without it (" + why + ")");
            }

            foreach (var card in new Dictionary<string,int> { {"AMD Radeon RX 9070 XT",0x1002}, {"Intel Arc B580",0x8086}, {"NVIDIA GeForce GTX 1660 SUPER",0x10de} }) {
                var file = GraphicsSettings.FromText("{\"format\":\"coroq-graphics\",\"version\":1,\"upscaler\":\"auto\",\"frame_warp\":true,\"frame_warp_reach\":30}");
                build(file,card.Key,card.Value);
                need(shown().SequenceEqual(warp) && warp.All(k => shell.RowNow(k).Free) && row("frame_warp").At == 1 && row("frame_warp_reach").Value == degrees[4],
                    code + " " + card.Key + ": the three rows, free, as on a GeForce RTX (" + String.Join(",",shown()) + ")");
                if (card.Value == 0x8086) {
                    need(shell.Offered(true,file).Generator("2x",null) == "fsr" && shell.Offered(true,file).Locked("3x",null) != null,code + ": Frame Warp leaves an Arc card to FSR, twice at most");
                    file.FrameWarp = false;
                    need(shell.Offered(true,file).Generator("2x",null) == "xess",code + ": XeSS without it");
                    file.FrameWarp = true;
                }
                file.Upscaler = "off"; build(file,card.Key,card.Value);
                need(shown().Count == 0 && warp.All(k => shell.RowNow(k) == null),code + " " + card.Key + ": none of the three while the upscaler is off (" + String.Join(",",shown()) + ")");
                need(Equals(file.Field("frame_warp"),true) && Equals(file.Field("frame_warp_reach"),30),code + " " + card.Key + ": the file left as it is");
            }
        }
        Console.WriteLine("warp42Keys: frame_warp, frame_warp_reach and frame_warp_edges as the contract has them (lists, defaults, live, F10's texts in " + Locale.Codes.Length + " languages, its three cases), read and refused as the engine reads them,"
            + " written in their forms with each default as no key and nothing written in passing, presets; the three rows (off by default, the reach and the edges hidden until it is on, degrees and words,"
            + " each choice written); the same rows on every card, none while the upscaler is off, the file kept; English and French");
    }
}
}
