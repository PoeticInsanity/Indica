// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;

namespace Coroq {
internal static class FgAutoChecks {
    internal static void Run() {
        var failed = new List<string>();
        Action<string,bool,string> rule = (id,ok,what) => { if (!ok) failed.Add(id + " " + what); };
        const long G = 1L << 30;

        var g = GraphicsSettings.Defaults();
        rule("A1",!FgAuto.On(g) && g.Field(FgAuto.Field) == null,"off without the key");
        FgAuto.Set(g,true);
        rule("A1",FgAuto.On(g) && Equals(g.Field(FgAuto.Field),true),"true written");
        string effect;
        rule("A1",GraphicsSettings.Effects.TryGetValue(FgAuto.Field,out effect) && effect == "live","live");

        rule("A2",FgAuto.ForcedOn("0") == false && FgAuto.ForcedOn("off") == false && FgAuto.ForcedOn("1") == true && FgAuto.ForcedOn("yes") == true
            && FgAuto.ForcedOn(null) == null && FgAuto.ForcedOn("") == null,"the variable's words");
        var off = GraphicsSettings.Defaults();
        rule("A2",FgAuto.Effective(g,"0") == false && FgAuto.Effective(off,"1") == true && FgAuto.Effective(g,null) == true && FgAuto.Effective(off,null) == false,"the variable over the option");
        rule("A2",FgAuto.Lock("1","{0}") == FgAuto.Env && FgAuto.Lock(null,"{0}") == null,"locked while the variable is set");

        Func<string,int,long,long,Hardware> pc = (name,vendor,vram,ram) => new Hardware { gpus = new[]{ new Gpu { name = name, vendor = vendor, vram = vram * G, dxr = 11 } },
            physical = 8, logical = 16, ram = ram * G, available_ram = ram * G / 2 };
        var pcs = new[]{ pc("NVIDIA GeForce RTX 3060",0x10de,8,16), pc("NVIDIA GeForce RTX 4060 Laptop GPU",0x10de,8,16), pc("AMD Radeon RX 6600",0x1002,8,16),
            pc("AMD Radeon RX 9070 XT",0x1002,16,16), pc("Intel(R) Arc(TM) B580 Graphics",0x8086,12,32), pc("NVIDIA GeForce RTX 5080",0x10de,16,32) };
        foreach (var h in pcs) {
            string card = h.gpus[0].name;
            var t = Tuning.For(h,true);
            var fresh = GraphicsSettings.Defaults(); fresh.Recommend(t);
            rule("A3",fresh.Field(FgAuto.Field) == null && !FgAuto.On(fresh) && !GraphicsSettings.RecommendedBlock(t).ContainsKey(FgAuto.Field),
                "the first start and the recommended block leave it off (" + card + ")");
            foreach (var preset in GraphicsPresets.BuiltIn) {
                var picked = GraphicsSettings.Defaults(); picked.Recommend(t);
                GraphicsPresets.Write(preset,picked,new PresetPc { Tuned = t, Hardware = h, Lines = 1440 });
                bool faster = preset.Id == GraphicsPresets.Performance && h.gpus[0].vram > 8 * G;
                rule("A3",FgAuto.On(picked) == faster && (!faster || picked.FrameGeneration == "2x"),
                    "Performance alone turns it on, with the x2 it adds above 8 GB (" + preset.Id + ", " + card + ")");
            }
        }
        var bare = pc("NVIDIA GeForce RTX 3060",0x10de,12,32);
        var made = GraphicsSettings.Defaults();
        GraphicsPresets.Write(GraphicsPresets.Find(GraphicsPresets.Performance),made,new PresetPc { Tuned = Tuning.For(bare,false), Hardware = bare, Lines = 1440 });
        rule("A3",!FgAuto.On(made) && made.FrameGeneration == "off","Performance on a card that generates nothing leaves both off");

        var rtx = Tuning.For(pc("NVIDIA GeForce RTX 4070",0x10de,12,32),true);
        var file = GraphicsSettings.Defaults();
        var game = new GameEntry { console = rtx.Console };
        var prefs = new Preferences { console = rtx.Console };
        rule("A4",!Optimizer.Diff(rtx,file,game,prefs,false).Any(c => c.Key == "frameGenerationAuto"),"Optimize: not listed while off");
        foreach (bool chosen in new[]{ true, false }) {
            FgAuto.Set(file,chosen);
            var all = Optimizer.Diff(rtx,file,game,prefs,false);
            rule("A4",!all.Any(c => c.Key == "frameGenerationAuto"),"Optimize: not listed while the player has it " + (chosen ? "on" : "off"));
            var before = Optimizer.Remember(file,game,prefs);
            Optimizer.Apply(all,rtx,file,game,prefs,false);
            rule("A4",Equals(file.Field(FgAuto.Field),chosen),"Optimize applied: the player's " + (chosen ? "on" : "off") + " kept");
            Optimizer.Undo(before,file,game,prefs);
            rule("A4",Equals(file.Field(FgAuto.Field),chosen),"Optimize undone: the player's " + (chosen ? "on" : "off") + " kept");
        }

        var contract = SettingsContractChecks.Contract();
        var keys = contract.Get("keys") as Dictionary<string,object>;
        var key = keys == null ? null : keys.Get(FgAuto.Field) as Dictionary<string,object>;
        rule("A5",key != null && key.Get("type") as string == "bool" && Equals(key.Get("default"),false) && key.Get("effect") as string == "live"
            && key.Get("label") as string == FgAuto.MenuKey,"the contract's key");
        foreach (string code in Locale.Codes) {
            var menu = GameMenu.Texts(code);
            foreach (string k in new[]{ FgAuto.MenuKey, FgAuto.MenuKey + ".help", "search." + FgAuto.MenuKey })
                rule("A5",menu.ContainsKey(k) && menu[k].Length > 0,code + ": " + k);
        }

        if (failed.Count > 0) throw new InvalidOperationException("fgAuto: " + failed.Count + " failed: " + String.Join(" | ",failed));
        Console.WriteLine("fgAuto: off without the key, true written, live; COROQ_FG_AUTO locks it and decides; no key at the first start or in the recommended block; of the built-in"
            + " presets Performance alone turns it on, with its x2, above 8 GB; Optimize never lists it and keeps the player's choice; the contract's key; F10's words in "
            + Locale.Codes.Length + " languages");
    }
}

internal sealed partial class Shell {
    internal static void FgAutoRowChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("fgAuto (window): " + what); };
        string variableBefore = Environment.GetEnvironmentVariable(FgAuto.Env);
        try {
            Environment.SetEnvironmentVariable(FgAuto.Env,null);
            foreach (string code in new[]{"fr","en","ru"}) {
                var shell = SettingsWindow(home,code);
                Action<GraphicsSettings> build = g => BuildUpscaling(shell,"fgAuto (window)","NVIDIA GeForce RTX 4070",0x10de,12,null,g);
                Func<GraphicsSettings> twoX = () => { var g = GraphicsSettings.Defaults(); g.Upscaler = "dlss"; g.FrameGeneration = "2x"; return g; };
                Func<bool,bool> stands = turned => { var row = shell.RowNow(FgAuto.Field); return row != null && row.Kind == RowKind.Switch && row.Value == shell.M(turned ? "on" : "off"); };

                build(twoX());
                var ids = shell.RowsShown("graphics");
                int at = ids.IndexOf(FgAuto.Field), generatorAt = ids.IndexOf("frame_generator"), reflexAt = ids.IndexOf("reflex");
                need(generatorAt >= 0 && at > generatorAt && reflexAt > at,code + ": after the frame generator, before Reflex (" + String.Join(" | ",ids.Take(20)) + ")");
                var texts = shell.RowSaid(FgAuto.Field);
                need(texts.Contains(shell.M(FgAuto.MenuKey)) && texts.Contains(shell.M(FgAuto.MenuKey + ".help")) && texts.Contains(shell.M("menu.when.live")),
                    code + ": F10's name and line, live (" + String.Join(" | ",texts) + ")");
                need(stands(false) && shell.RowNow(FgAuto.Field).Free,code + ": its switch, off without the key");
                var on = twoX(); FgAuto.Set(on,true); build(on);
                need(stands(true) && shell.RowNow(FgAuto.Field).Free,code + ": on, the player's");
                build(twoX());
                shell.RowChoose(FgAuto.Field,1);
                need(Equals(shell.demoGraphics.Field(FgAuto.Field),true) && stands(true),code + ": on written true");
                shell.RowChoose(FgAuto.Field,0);
                need(Equals(shell.demoGraphics.Field(FgAuto.Field),false) && stands(false),code + ": off written false");

                Environment.SetEnvironmentVariable(FgAuto.Env,"1");
                try {
                    build(twoX());
                    need(stands(true) && !shell.RowNow(FgAuto.Field).Free && shell.RowSaid(FgAuto.Field).Any(t => t.Contains(FgAuto.Env)),code + ": locked by the variable, on");
                    shell.RowChoose(FgAuto.Field,0);
                    need(shell.demoGraphics.Field(FgAuto.Field) == null && stands(true),code + ": a press on it writes nothing");
                } finally { Environment.SetEnvironmentVariable(FgAuto.Env,null); }
            }
        } finally { Environment.SetEnvironmentVariable(FgAuto.Env,variableBefore); }
        Console.WriteLine("fgAuto (window): the row after the frame generator and before Reflex, F10's name and line, live, true and false written, the variable's lock");
    }
}
}
