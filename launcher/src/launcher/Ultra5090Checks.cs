// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class Ultra5090Checks {
    const long G = 1L << 30;
    static Hardware Pc(string name,int vendor,long vram) {
        var gpu = new Gpu { name = name, vendor = vendor, vram = vram, fl12 = true, uma = false, sm66 = true, mesh = true, bindless = true,
            root11 = true, upload_heap = true, dxr = 11, probed = true, cpu_visible = vram };
        return new Hardware { gpus = new[]{ gpu }, physical = 8, logical = 16, ram = 64 * G, available_ram = 32 * G, Build = "26100" };
    }

    internal static void Run(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("ultra5090: " + what); };
        need(BuiltInPresets.Ultra5090Card(Pc("NVIDIA GeForce RTX 5090",0x10de,32 * G)),"a desktop RTX 5090 with 32 GB");
        need(BuiltInPresets.Ultra5090Card(Pc("NVIDIA GeForce RTX 5090 D",0x10de,0)),"a 5090 whose memory is not known, by its name");
        need(!BuiltInPresets.Ultra5090Card(Pc("NVIDIA GeForce RTX 5090 D v2",0x10de,24 * G)),"not the 24 GB 5090 D v2");
        need(!BuiltInPresets.Ultra5090Card(Pc("NVIDIA GeForce RTX 5090 Laptop GPU",0x10de,24 * G)),"not a laptop's 5090");
        need(!BuiltInPresets.Ultra5090Card(Pc("NVIDIA GeForce RTX 5080",0x10de,16 * G)) && !BuiltInPresets.Ultra5090Card(null),"not a 5080, not without a card");
        foreach (string goal in BuiltInPresets.Ultra5090) {
            var s = BuiltInPresets.Ultra5090Settings(goal);
            var shareable = new Dictionary<string,object>(s);
            need(Equals(shareable["dlss_rr"],true) && shareable.Remove("dlss_rr"),goal + ": Ray Reconstruction on, the one machine switch it names");
            need(Presets.Refused(shareable) == null,goal + ": every other value taken by a preset (" + Presets.Refused(shareable) + ")");
            var title = (Dictionary<string,object>)s["title_settings"];
            need(title.Count == 78,goal + ": the title's 78 settings");
            need(title["shadow_alpha_shadow_quality"] as string == "high" && title["lod_scale"] as string == "4" && Equals(s["draw_distance"],200),
                goal + ": see-through shadows at full resolution (high), the distances as before");
            foreach (var pair in title) {
                var setting = GameMenu.Find(pair.Key);
                need(setting != null && setting.Choices.Contains((string)pair.Value),goal + ": the catalogue offers " + pair.Key + " = " + pair.Value);
            }
            need(Equals(s["upscaler"],"dlss") && Equals(s["dlss_mode"],BuiltInPresets.Ultra5090Mode(goal)),goal + ": DLSS " + BuiltInPresets.Ultra5090Mode(goal));
            foreach (string key in new[]{"dlss_nr","tree_distance","dolby_vision","dolby_vision_hold","rt_tuning","rt_experimental","rt_probes","gi_ultra"}) {
                var sw = SwitchKeys.Find(key);
                need(sw != null && sw.Words.Contains((string)s[key]),goal + ": " + key + " = " + s[key] + " is one of the switch's words");
            }
            string dir = Path.Combine(root,"ultra5090-" + goal);
            Directory.CreateDirectory(dir);
            var g = GraphicsSettings.Defaults();
            g.SetTitleChoice("gamma","20");
            g.ConsoleRequest = "series-s";
            BuiltInPresets.ApplyUltra5090(g,goal);
            g.Save(dir,"launcher");
            var read = GraphicsSettings.Load(dir);
            need(read.Refused.Count == 0,goal + ": read back without a refusal (" + String.Join(",",read.Refused) + ")");
            var differ = BuiltInPresets.Ultra5090Differs(read,goal);
            need(differ.Count == 0,goal + ": every value in force after it is applied (" + String.Join(",",differ) + ")");
            need(BuiltInPresets.Ultra5090Shown(read) == goal,goal + ": its tile shows picked");
            read.SetTitleChoice("gamma","20");
            need(BuiltInPresets.Ultra5090Shown(read) == null,goal + ": a title setting of the player's own: neither tile picked");
        }
        var dlaa = BuiltInPresets.Ultra5090Settings(BuiltInPresets.Ultra5090Dlaa);
        var quality = BuiltInPresets.Ultra5090Settings(BuiltInPresets.Ultra5090Quality);
        dlaa.Remove("dlss_mode"); quality.Remove("dlss_mode");
        need(Files.Json.Serialize(dlaa) == Files.Json.Serialize(quality),"the two differ in the DLSS mode alone");
        foreach (string code in Locale.Codes) {
            var locale = new Locale(code,code);
            foreach (string key in new[]{"goal5090DlaaShort","goal5090QualityShort"})
                need(!String.IsNullOrWhiteSpace(locale.T(key)) && locale.T(key) != key,code + ": " + key);
            var words = GameMenu.Texts(code);
            foreach (string key in new[]{"menu.sw.tree_distance","menu.sw.tree_distance.help","menu.sw.trees_after_world","menu.sw.trees_after_world.help",
                                         "menu.sw.dolby_vision","menu.sw.dolby_vision.help","menu.sw.dolby_vision_hold","menu.sw.dolby_vision_hold.help",
                                         "menu.sw.resizable_bar","menu.sw.resizable_bar.help"}) {
                string said;
                need(words.TryGetValue(key,out said) && !String.IsNullOrWhiteSpace(said),code + ": " + key);
            }
        }
        var rtx = Pc("NVIDIA GeForce RTX 5080",0x10de,16 * G).Preferred;
        need(Shell.NvRebarFor(rtx,null,null) && Shell.NvRebarFor(rtx,"on",null),"the driver profile's Resizable BAR on by default with Resizable BAR");
        need(!Shell.NvRebarFor(rtx,"off",null) && !Shell.NvRebarFor(rtx,null,"0") && Shell.NvRebarFor(rtx,"off","1"),"the switch and its variable turn it off or on");
        rtx.cpu_visible = 256L << 20;
        need(!Shell.NvRebarFor(rtx,null,null),"not where the card's window is small");
        need(!Shell.NvRebarFor(Pc("AMD Radeon RX 9070 XT",0x1002,16 * G).Preferred,null,null) && !Shell.NvRebarFor(null,null,null),"NVIDIA only");
        Console.WriteLine("ultra5090: two 5090 UltraHQ profiles (4K DLAA and DLSS Quality) for a desktop RTX 5090 of 32 GB, every value the launcher's, picked once applied; "
            + "their strings and the new switches' in " + Locale.Codes.Length + " languages; the driver profile's Resizable BAR with the switch");
    }
}
}
