// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;

namespace Coroq {
internal static class ReflexOffer43Checks {
    internal static Dictionary<string,object> AfterGame(bool xell) {
        var caps = Demo.GameCaps("rtx50",12227,null);
        ((Dictionary<string,object>)caps["card"])["reflex_available"] = false;
        ((Dictionary<string,object>)caps["frame_generation"])["reflex_forced"] = false;
        ((Dictionary<string,object>)caps["frame_generation"])["xess"] = xell
            ? new Dictionary<string,object> { {"available",true}, {"most","2x"}, {"reason",null}, {"reason_id",null}, {"version","frame generation 1.3.1, low latency 1.3.2"} }
            : new Dictionary<string,object> { {"available",null}, {"most",null}, {"reason",null}, {"reason_id","not_asked"}, {"version",null} };
        return caps;
    }
    internal static Gpu Rtx5070() { return new Gpu { name = "NVIDIA GeForce RTX 5070", vendor = 0x10de, vram = 12L << 30 }; }

    internal static void Run() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("reflexOffer43: " + what); };
        string forcedBefore = Environment.GetEnvironmentVariable("COROQ_FRAME_GENERATOR"), earlyBefore = Environment.GetEnvironmentVariable(ReflexOffer.Variable);
        try {
            Environment.SetEnvironmentVariable("COROQ_FRAME_GENERATOR",null);
            var gpu = Rtx5070();
            var xell = AfterGame(true);
            var driver = AfterGame(false);
            need(!ReflexOffer.Refused(gpu,xell,true),"RTX 5070, the last game with XeSS as the generator and no Reflex: offered");
            need(ReflexOffer.XellRan(xell) && !ReflexOffer.XellRan(driver) && !ReflexOffer.XellRan(null),"Xe Low Latency read from frame_generation.xess");
            need(ReflexOffer.Refused(gpu,driver,true),"the driver's refusal: not offered");
            var ran = Demo.GameCaps("rtx50",12227,null);
            ((Dictionary<string,object>)ran["card"])["reflex_available"] = true;
            need(!ReflexOffer.Refused(gpu,null,true),"before any game: offered");
            need(!ReflexOffer.Refused(gpu,ran,true),"after a game that ran Reflex: offered");
            need(ReflexOffer.XessNext("xess") && !ReflexOffer.XessNext("dlss") && !ReflexOffer.XessNext(null),"the file's generator");
            Environment.SetEnvironmentVariable("COROQ_FRAME_GENERATOR"," XeSS ");
            need(ReflexOffer.XessNext("dlss"),"COROQ_FRAME_GENERATOR=XeSS: XeSS next");
            Environment.SetEnvironmentVariable("COROQ_FRAME_GENERATOR","dlss");
            need(!ReflexOffer.XessNext("xess"),"COROQ_FRAME_GENERATOR=dlss: DLSS next");
            Environment.SetEnvironmentVariable("COROQ_FRAME_GENERATOR",null);
            need(ReflexOffer.Refused(gpu,xell,false),"without early: test.42's lock");
            Environment.SetEnvironmentVariable(ReflexOffer.Variable,null);
            need(ReflexOffer.Early,ReflexOffer.Variable + ": on by default");
            Environment.SetEnvironmentVariable(ReflexOffer.Variable,"0");
            need(!ReflexOffer.Early,ReflexOffer.Variable + "=0: off");
            var amd = new Gpu { name = "AMD Radeon RX 9070 XT", vendor = 0x1002, vram = 16L << 30 };
            need(ReflexOffer.Refused(amd,null,true) && ReflexOffer.Refused(null,null,true),"no NVIDIA card: no Reflex");
        } finally {
            Environment.SetEnvironmentVariable("COROQ_FRAME_GENERATOR",forcedBefore);
            Environment.SetEnvironmentVariable(ReflexOffer.Variable,earlyBefore);
        }
        Console.WriteLine("reflexOffer43: Reflex offered after a game with XeSS as the generator and before any game; the driver's refusal locked as before;"
            + " COROQ_FRAME_GENERATOR as the engine takes it; " + ReflexOffer.Variable + "=0 test.42's lock");
    }
}

internal sealed partial class Shell {
    internal static void ReflexOffer43WindowChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("reflexOffer43: " + what); };
        var kept = new Dictionary<string,string>();
        foreach (string name in new[]{"COROQ_FRAME_GENERATOR",ReflexOffer.Variable,"COROQ_OVERLAY_ADAPTER"}) {
            kept[name] = Environment.GetEnvironmentVariable(name);
            Environment.SetEnvironmentVariable(name,null);
        }
        try {
            foreach (string code in new[]{"en","fr"}) {
                var shell = SettingsWindow(home,code);
                string reflexName = GameMenu.Label(Setting("reflex"),code,false);
                string xellNote = shell.M("menu.xell.with_xess"), notOffered = shell.T("fgNotOffered"), keptOn = shell.M("menu.reflex.with_fg");
                Func<string,string,GraphicsSettings> generating = (generator,generation) => {
                    var g = GraphicsSettings.Defaults(); g.Upscaler = "dlss"; g.FrameGeneration = generation; g.FrameGenerator = generator; g.Reflex = "on"; return g;
                };
                Func<string,GraphicsSettings> settings = generator => generating(generator,"off");
                Action<Dictionary<string,object>,GraphicsSettings> build = (caps,g) => {
                    shell.hardware = Hardware.Sample();
                    shell.hardware.gpus[0].name = "NVIDIA GeForce RTX 5070"; shell.hardware.gpus[0].vram = 12L << 30;
                    shell.demoCapabilities = caps; shell.demoGraphics = g;
                };
                Func<SettingRow> reflex = () => shell.RowNow("reflex"), warp = () => shell.RowNow("frame_warp");
                Func<string> reflexSays = () => reflex() == null ? "no row" : (reflex().Lock ?? "free") + ", " + String.Join(" ",reflex().Notes);

                build(ReflexOffer43Checks.AfterGame(true),settings(null));
                need(reflex() != null && reflex().Label == reflexName && reflex().Free && !shell.RowSaid("reflex").Contains(notOffered) && reflex().Value == shell.M("on"),
                    code + ": after a game with XeSS as the generator, Automatique now: Reflex free, the file's On (" + reflexSays() + ")");
                need(warp() != null && warp().Free && !shell.RowSaid("frame_warp").Contains(notOffered),code + ": Frame Warp free");
                build(ReflexOffer43Checks.AfterGame(true),settings("xess"));
                need(reflex().Free && !shell.RowSaid("reflex").Contains(xellNote) && !shell.RowSaid("reflex").Contains(notOffered),code + ": XeSS chosen, no generation: Reflex free (" + reflexSays() + ")");
                need(warp() != null && warp().Free,code + ": XeSS chosen: Frame Warp free");
                build(ReflexOffer43Checks.AfterGame(true),generating("xess","2x"));
                need(reflex().Free && shell.RowSaid("reflex").Contains(xellNote) && !shell.RowSaid("reflex").Contains(keptOn),
                    code + ": XeSS generates: Reflex free, Xe Low Latency named (" + reflexSays() + ")");
                shell.RowChoose("reflex",0);
                need(shell.demoGraphics.Reflex == "off" && reflex().At == 0,code + ": XeSS generates: Off free too");
                foreach (string generator in new[]{"dlss","fsr"}) {
                    build(ReflexOffer43Checks.AfterGame(true),generating(generator,"2x"));
                    need(reflex().Free && !shell.RowSaid("reflex").Contains(xellNote) && shell.RowSaid("reflex").Contains(keptOn),
                        code + ": " + generator + " generates: Reflex kept on with its reason, no word of Xe Low Latency (" + reflexSays() + ")");
                    var levels = reflex().Labels;
                    need(levels.Length == 2 && levels[0] == shell.M("on") && reflex().At == 0 && reflex().Rest == 0,code + ": " + generator + " generates: Off not offered, " + String.Join(", ",levels));
                    shell.RowChoose("reflex",1);
                    need(shell.demoGraphics.Reflex == "boost" && reflex().At == 1,code + ": " + generator + " generates: Boost");
                    shell.demoGraphics.Reflex = "off";
                    need(reflex().Labels.Length == 3 && reflex().At == 0 && reflex().Off != null && reflex().Off[0] == keptOn,code + ": " + generator + " generates: Off, chosen before, still said, with its reason");
                }
                build(ReflexOffer43Checks.AfterGame(false),settings(null));
                need(!reflex().Free && reflex().Lock == notOffered && shell.RowSaid("reflex").Contains(notOffered),code + ": the driver's refusal: Reflex not offered (" + reflexSays() + ")");
                need(warp() != null && warp().Free && !shell.RowSaid("frame_warp").Contains(notOffered),code + ": the driver's refusal of Reflex: Frame Warp free, it does not use it");
                build(null,settings("xess"));
                need(reflex().Free && warp() != null && warp().Free,code + ": before any game: Reflex and Frame Warp free (" + reflexSays() + ")");
                Environment.SetEnvironmentVariable(ReflexOffer.Variable,"0");
                build(ReflexOffer43Checks.AfterGame(true),settings(null));
                need(!reflex().Free && reflex().Lock == notOffered && warp() != null && warp().Free,code + ": " + ReflexOffer.Variable + "=0: test.42's lock (" + reflexSays() + ")");
                Environment.SetEnvironmentVariable(ReflexOffer.Variable,null);
            }
        } finally { foreach (var pair in kept) Environment.SetEnvironmentVariable(pair.Key,pair.Value); }
        Console.WriteLine("reflexOffer43 (window): on an RTX 5070 after a game with XeSS as the generator, Reflex and Frame Warp free, Xe Low Latency named under Reflex while XeSS"
            + " generates; the driver's refusal locks Reflex alone; free before any game; " + ReflexOffer.Variable + "=0 test.42's lock; English and French");
    }
}
}
