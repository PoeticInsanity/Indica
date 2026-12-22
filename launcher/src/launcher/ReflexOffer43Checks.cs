// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows.Controls;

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
                var shell = new Shell(home,new Preferences { onboarded = true, language = code },true);
                string reflexName = GameMenu.Label(Setting("reflex"),code,false), warpName = shell.M("menu.frame_warp");
                string xellNote = shell.M("menu.xell.with_xess"), notOffered = shell.T("fgNotOffered");
                Func<string,string,GraphicsSettings> generating = (generator,generation) => {
                    var g = GraphicsSettings.Defaults(); g.Upscaler = "dlss"; g.FrameGeneration = generation; g.FrameGenerator = generator; g.Reflex = "on"; return g;
                };
                Func<string,GraphicsSettings> settings = generator => generating(generator,"off");
                Func<OptRow> reflexRow = () => RowNamed(shell,reflexName);
                Func<CheckBox> warp = () => { var row = RowNamed(shell,warpName); return row == null ? null : Logical(row).OfType<CheckBox>().FirstOrDefault(); };
                Func<string> reflexSays = () => {
                    var row = reflexRow();
                    if (row == null) return "no row";
                    return RowSays(row,notOffered) ? notOffered : (RowOpen(row,reflexName) ? "free" : "locked") + (RowSays(row,xellNote) ? ", Xe Low Latency named" : "");
                };
                const string gpu = "NVIDIA GeForce RTX 5070";

                BuildUpscaling(shell,"reflexOffer43",gpu,0x10de,12,ReflexOffer43Checks.AfterGame(true),settings(null));
                need(reflexRow() != null && RowOpen(reflexRow(),reflexName) && !RowSays(reflexRow(),notOffered) && ChoicesOf(reflexRow())[1].IsChecked == true,
                    code + ": after a game with XeSS as the generator, Automatique now: Reflex free, the file's On (" + reflexSays() + ")");
                need(warp() != null && warp().IsEnabled && !RowSays(RowNamed(shell,warpName),notOffered),code + ": Frame Warp free");
                BuildUpscaling(shell,"reflexOffer43",gpu,0x10de,12,ReflexOffer43Checks.AfterGame(true),settings("xess"));
                need(RowOpen(reflexRow(),reflexName) && !RowSays(reflexRow(),xellNote) && !RowSays(reflexRow(),notOffered),code + ": XeSS chosen, no generation: Reflex free (" + reflexSays() + ")");
                need(warp() != null && warp().IsEnabled,code + ": XeSS chosen: Frame Warp free");
                BuildUpscaling(shell,"reflexOffer43",gpu,0x10de,12,ReflexOffer43Checks.AfterGame(true),generating("xess","2x"));
                need(RowOpen(reflexRow(),reflexName) && RowSays(reflexRow(),xellNote) && ChoicesOf(reflexRow())[0].IsEnabled,
                    code + ": XeSS generates: Reflex free, Off too, Xe Low Latency named (" + reflexSays() + ")");
                BuildUpscaling(shell,"reflexOffer43",gpu,0x10de,12,ReflexOffer43Checks.AfterGame(true),generating("dlss","2x"));
                need(RowOpen(reflexRow(),reflexName) && !RowSays(reflexRow(),xellNote) && !ChoicesOf(reflexRow())[0].IsEnabled,
                    code + ": DLSS generates: Reflex kept on, no word of Xe Low Latency (" + reflexSays() + ")");
                BuildUpscaling(shell,"reflexOffer43",gpu,0x10de,12,ReflexOffer43Checks.AfterGame(false),settings(null));
                need(!RowOpen(reflexRow(),reflexName) && RowSays(reflexRow(),notOffered),code + ": the driver's refusal: Reflex not offered (" + reflexSays() + ")");
                need(warp() != null && !warp().IsEnabled && RowSays(RowNamed(shell,warpName),notOffered),code + ": the driver's refusal: Frame Warp not offered");
                BuildUpscaling(shell,"reflexOffer43",gpu,0x10de,12,null,settings("xess"));
                need(RowOpen(reflexRow(),reflexName) && warp() != null && warp().IsEnabled,code + ": before any game: Reflex and Frame Warp free (" + reflexSays() + ")");
                Environment.SetEnvironmentVariable(ReflexOffer.Variable,"0");
                BuildUpscaling(shell,"reflexOffer43",gpu,0x10de,12,ReflexOffer43Checks.AfterGame(true),settings(null));
                need(!RowOpen(reflexRow(),reflexName) && RowSays(reflexRow(),notOffered) && warp() != null && !warp().IsEnabled,
                    code + ": " + ReflexOffer.Variable + "=0: test.42's lock (" + reflexSays() + ")");
                Environment.SetEnvironmentVariable(ReflexOffer.Variable,null);
            }
        } finally { foreach (var pair in kept) Environment.SetEnvironmentVariable(pair.Key,pair.Value); }
        Console.WriteLine("reflexOffer43 (window): on an RTX 5070 after a game with XeSS as the generator, Reflex and Frame Warp free, Xe Low Latency named under Reflex while XeSS"
            + " generates; the driver's refusal locks both; free before any game; " + ReflexOffer.Variable + "=0 test.42's lock; English and French");
    }
}
}
