// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text.RegularExpressions;

namespace Coroq {
internal sealed partial class Shell {
    static readonly string[] SyncAdvised = {"upscaler","dlss_mode","reflex","frame_generation","texture_detail","ray_tracing_mode"};

    static Display SyncScreen(int[] size,IEnumerable<int[]> modes) {
        var screen = new Display { Device = @"\\.\DISPLAY1", Name = "Screen", Width = size[0], Height = size[1], NativeWidth = size[0], NativeHeight = size[1], Refresh = 60, Dpi = 96, Primary = true };
        screen.Sizes.AddRange(modes.Select(m => new KeyValuePair<int,int>(m[0],m[1])));
        return screen;
    }
    static string SyncSizes(GraphicsSettings g) {
        int? width = g.DisplayNumber("width"), height = g.DisplayNumber("height"), lines = OutputShapes.LinesOf(g);
        return (g.Resolution ?? "-") + " " + (width.HasValue && height.HasValue ? width.Value + "x" + height.Value : "-") + " " + (lines.HasValue ? lines.Value.ToString(CultureInfo.InvariantCulture) : "-");
    }

    static void SyncRendered(Dictionary<string,object> said,Replayed told) {
        string name = (string)said["output"]; var output = OutputShapes.Parse(name);
        var g = GraphicsSettings.Defaults();
        Action<string,Func<string,int[]>> same = (of,drawn) => {
            foreach (var pair in (Dictionary<string,object>)said[of]) { var size = drawn(pair.Key); told.Same(name,of,pair.Key,(string)pair.Value,size[0] + "x" + size[1]); }
        };
        g.Upscaler = "dlss";
        same("modes",m => OutputShapes.ModeRender(output,g,m));
        same("percents",p => OutputShapes.PercentRender(output,g,Int32.Parse(p,CultureInfo.InvariantCulture)));
        g.Upscaler = "xess";
        same("xess",p => OutputShapes.PercentRender(output,g,Int32.Parse(p,CultureInfo.InvariantCulture)));
        g.Upscaler = "off";
        same("own",s => OutputShapes.TitleRender(output,g,"series-x",s));
        g.FrameGeneration = "2x";
        same("stood_in",s => OutputShapes.TitleRender(output,g,"series-x",s));
    }
    static void SyncSizesChecks(string home) {
        var told = new Replayed(new Dictionary<string,string>());
        var shell = SettingsWindow(home,"en");
        var read = SyncCase<List<Dictionary<string,object>>>("case-output-sizes.json");
        foreach (var said in read.Where(r => r.ContainsKey("output"))) SyncRendered(said,told);
        foreach (var said in read.Where(r => r.ContainsKey("screen"))) {
            string screen = (string)said["screen"], console = (string)said["console"];
            var file = (Dictionary<string,object>)said["file"];
            string where = screen + ", " + console + ", " + Files.Json.Serialize(file);
            var graphics = new Dictionary<string,object>(file); graphics["console_request"] = console;
            shell.displays = new List<Display> { SyncScreen(OutputShapes.Parse(screen),((string)said["modes"]).Split(' ').Where(m => m.Length > 0).Select(OutputShapes.Parse)) };
            var row = shell.MakeRow("resolution",shell.SyncPut(graphics,""));
            told.Same(where,"resolution","sizes",(string)said["sizes"],String.Join(" ",row.Labels.Select(l => Regex.Match(l,@"(\d+)\D+(\d+)").Result("$1x$2"))));
            told.Same(where,"resolution","now",SyncSaid(said["now"]),SyncSaid(row.At));
            told.Same(where,"resolution","chosen",SyncSaid(said["chosen"]),SyncSaid(row.Set));
            var writes = MenuMap.List(said["writes"]);
            for (int k = 0; k < Math.Min(writes.Length,row.Labels.Length); k++) {
                shell.MakeRow("resolution",shell.SyncPut(graphics,"")).Pick(k);
                bool kept = writes[k] == "kept";
                told.Same(where + ", " + row.Labels[k],"resolution","written",kept ? SyncSizes(GraphicsSettings.Of(file)) : writes[k],SyncSizes(GraphicsSettings.Of(shell.demoGraphics.Written())));
            }
        }
        told.End("sizes");
        Console.WriteLine(SyncSuite + ": " + read.Count + " outputs, screens and files, " + told.Count + " comparisons of the sizes offered and drawn");
    }

    void SyncPcIs(Dictionary<string,object> said) {
        hardware = Hardware.Sample();
        var gpu = hardware.gpus[0];
        gpu.name = (string)said["name"]; gpu.vendor = (int)said["vendor"]; gpu.vram = Convert.ToInt64(said["mib"],CultureInfo.InvariantCulture) << 20;
        gpu.cpu_visible = gpu.vram; gpu.dxr = (bool)said["traces"] ? 11 : 0;
        hardware.ram = Convert.ToInt64(said["ram_gib"],CultureInfo.InvariantCulture) << 30;
        displays = new List<Display> { SyncScreen(((ArrayList)said["screen"]).Cast<int>().ToArray(),new int[0][]) };
        current.console = "series-x";
    }
    static Dictionary<string,object> SyncBlock(object block,GraphicsSettings g) {
        var settings = new Dictionary<string,object>((block as Dictionary<string,object>).Get("settings") as Dictionary<string,object> ?? new Dictionary<string,object>());
        settings["recommended"] = g.Field("recommended");
        return SyncMeaning(settings);
    }
    static Dictionary<string,object> SyncRecord(object kept,GraphicsSettings g) {
        var record = (kept as Dictionary<string,object>).Get(GraphicsPresets.Record) as Dictionary<string,object>;
        var means = SyncBlock(record,g);
        means["id"] = record.Get("id"); means["name"] = record.Get("name");
        return means;
    }
    static string[] SyncCustomKeys(object custom) {
        return custom == null ? new string[0] : GraphicsSettings.Flat((Dictionary<string,object>)((Dictionary<string,object>)custom)["settings"]).Keys.OrderBy(k => k,StringComparer.Ordinal).ToArray();
    }
    static void SyncWhole(object custom,string[] keys) {
        if (custom == null) return;
        var block = (Dictionary<string,object>)custom; var settings = GraphicsSettings.Flat((Dictionary<string,object>)block["settings"]);
        foreach (string key in keys.Where(k => !settings.ContainsKey(k))) settings[key] = null;
        block["settings"] = GraphicsSettings.Nested(settings);
    }
    void SyncAct(Dictionary<string,object> act,GraphicsSettings g,List<Presets.Preset> files) {
        var pc = PcFor(g);
        var list = GraphicsPresets.List(files,pc);
        string id = act.ContainsKey("back") ? GraphicsPresets.Custom : act.Get("pick") as string;
        if (id != null) GraphicsPresets.Pick(GraphicsPresets.WithCustom(g,list,pc).First(p => (p.Own ? p.Name : p.Id) == id),g,list,pc);
        else if (act.ContainsKey("revert")) GraphicsPresets.Revert(g,list,pc);
        else foreach (var pair in GraphicsSettings.Flat((Dictionary<string,object>)act["put"])) g.Put(pair.Key,pair.Value);
    }

    static void SyncPresetsChecks(string home) {
        var told = new Replayed(new Dictionary<string,string>());
        var read = SyncCase<Dictionary<string,object>>("case-settings-presets.json");
        var files = ((ArrayList)read["own"]).Cast<Dictionary<string,object>>().Select(o => new Presets.Preset { Name = (string)o["name"], Settings = (Dictionary<string,object>)o["settings"] }).ToList();
        var shells = Locale.Codes.Select(code => SettingsWindow(home,code)).ToArray();
        var shell = shells[Array.IndexOf(Locale.Codes,"en")];
        var whole = MenuMap.List(read[GraphicsPresets.Custom]);
        int steps = 0, kept = 0;
        foreach (Dictionary<string,object> said in (ArrayList)read["pcs"]) {
            string card = (string)said["name"];
            foreach (var one in shells) one.SyncPcIs(said);
            var gets = (Dictionary<string,object>)said["gets"];
            var block = GraphicsSettings.RecommendedBlock(shell.Tuned);
            foreach (string key in SyncAdvised) told.Same(card,"preset","advised " + key,SyncSaid(gets.Get(key)),SyncSaid(block.Get(key)));
            told.Same(card,"preset","list",String.Join(" ",MenuMap.List(said["list"])),String.Join(" ",GraphicsPresets.List(null,shell.PcFor(GraphicsSettings.Defaults())).Select(p => p.Id)));
            int walk = 0;
            foreach (Dictionary<string,object> way in (ArrayList)said["walks"]) {
                walk++;
                var file = GraphicsSettings.Flat((Dictionary<string,object>)way["file"]);
                file["recommended"] = gets;
                var mine = GraphicsSettings.Of(GraphicsSettings.Nested(file));
                string lines = null;
                int at = 0;
                foreach (Dictionary<string,object> step in (ArrayList)way["steps"]) {
                    var act = (Dictionary<string,object>)step["do"];
                    string where = card + ", walk " + walk + ", step " + ++at + " " + Files.Json.Serialize(act);
                    var after = SyncWritten(file,step["wrote"]);
                    SyncWhole(after.Get(GraphicsPresets.Custom),whole);
                    var menu = GraphicsSettings.Of(GraphicsSettings.Nested(after));
                    var beside = GraphicsSettings.Of(GraphicsSettings.Nested(file));
                    foreach (var g in new[]{beside,mine}) {
                        shell.SyncAct(act,g,files);
                        string by = g == mine ? "all in the launcher" : "after the menu";
                        told.Same(where,"preset","written, " + by,null,SyncDiffers(SyncMeaning(menu.Written()),SyncMeaning(g.Written())));
                        told.Same(where,"preset","record, " + by,null,SyncDiffers(SyncRecord(menu.Written(),menu),SyncRecord(g.Written(),g)));
                        object custom = g.Field(GraphicsPresets.Custom), theirs = menu.Field(GraphicsPresets.Custom);
                        told.Same(where,"preset","settings kept, " + by,String.Join(" ",SyncCustomKeys(theirs)),String.Join(" ",SyncCustomKeys(custom)));
                        told.Same(where,"preset","kept, " + by,null,SyncDiffers(SyncBlock(theirs,menu),SyncBlock(custom,g)) ?? SyncDiffers(SyncRecord(theirs,menu),SyncRecord(custom,g)));
                        if (custom != null) kept++;
                    }
                    mine = GraphicsSettings.Of(mine.Written());
                    var pc = shell.PcFor(menu);
                    var list = GraphicsPresets.List(files,pc);
                    var state = GraphicsPresets.State(menu,list,pc);
                    list = GraphicsPresets.WithCustom(menu,list,pc);
                    told.Same(where,"preset","in use",(string)step["in_use"],state.Preset.Own ? state.Preset.Name : state.Preset.Id);
                    told.Same(where,"preset","changed",SyncSaid(step["changed"]),state.Rows.Count + (SyncSaid(step["changed"]) == state.Rows.Count.ToString(CultureInfo.InvariantCulture) ? "" : " (" + String.Join(", ",state.Rows) + ")"));
                    lines = step.ContainsKey("lines") ? String.Join("\n",MenuMap.List(step["lines"])) : lines;
                    told.Same(where,"preset","lines",lines,String.Join("\n",list.Select(p => shell.PresetLineOf(p,menu,pc) ?? "")));
                    var texts = ((string)step["texts"]).Split(' ');
                    for (int i = 0; i < shells.Length; i++) {
                        string here = String.Join("\n",list.Select(p => shells[i].PresetLineOf(p,menu,pc) ?? ""));
                        told.Count++;
                        if (texts[i] != SyncHash(here)) told.Say(where + " (" + Locale.Codes[i] + ")","preset","texts",texts[i],"\"" + here + "\"");
                    }
                    file = after;
                    steps++;
                }
            }
        }
        SyncNeeds(kept > 0,"a step with settings kept from before a preset");
        told.End("presets");
        Console.WriteLine(SyncSuite + ": " + steps + " presets picked, changed or put back on " + ((ArrayList)read["pcs"]).Count + " PCs, " + told.Count + " comparisons");
    }
}
}
