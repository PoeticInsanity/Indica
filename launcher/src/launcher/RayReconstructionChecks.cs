// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    static Dictionary<string,object> ReconstructionWritten(bool? dlss,string locked) {
        Func<object,object,Dictionary<string,object>> said = (there,why) => new Dictionary<string,object> { {"available",there}, {"reason_id",why} };
        var rays = said(false,"off_by_player"); rays["locked_id"] = locked;
        return new Dictionary<string,object> { {"card",new Dictionary<string,object> { {"tier","rtx40"} }}, {"ray_reconstruction",rays},
            {"upscalers",new Dictionary<string,object> { {"dlss",said(dlss,dlss == null ? "not_asked" : dlss == true ? null : "not_on_this_card")} }} };
    }
    internal static void RayReconstructionChecks(string root,string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("rayReconstruction: " + what); };
        need(When("dlss_rr") == "live","effect");
        need(ForcedReconstruction(" 1 ") == true && ForcedReconstruction("0") == false &&
            ForcedReconstruction(null) == null && ForcedReconstruction("auto") == null && ForcedReconstruction("on") == null,"override");
        need(ReconstructionBlock(false,false,"dxr",null) == "model_missing","model");
        need(ReconstructionBlock(true,true,"dxr",null) == "upscaler_not_dlss","console AA");
        need(ReconstructionBlock(true,false,"console",null) == null,"host RT");
        need(ReconstructionBlock(true,false,"off",null) == "rt_off","RT disabled");
        need(ReconstructionBlock(true,false,"dxr","driver_old") == "driver_old","driver");
        need(ReconstructionBlock(true,false,"dxr","rt_off") == null,"previous mode");
        foreach (var c in new[]{ Tuple.Create((bool?)null,"no_dlss",(string)null), Tuple.Create((bool?)true,"no_dlss",(string)null), Tuple.Create((bool?)false,"no_dlss","no_dlss"),
            Tuple.Create((bool?)true,"driver_old","driver_old"), Tuple.Create((bool?)true,"not_available","not_available"), Tuple.Create((bool?)null,(string)null,(string)null) })
            need(ReconstructionSaid(ReconstructionWritten(c.Item1,c.Item2)) == c.Item3,"the last session said " + (c.Item2 ?? "nothing") + ", DLSS " + (c.Item1 == null ? "not asked for" : c.Item1 == true ? "there" : "refused"));
        need(ReconstructionSaid(null) == null && ReconstructionSaid(new Dictionary<string,object>()) == null,"nothing written yet");
        string game = Path.Combine(root,"reconstruction");
        var g = GraphicsSettings.Ensure(game,"en");
        need(!g.RayReconstruction,"default");
        g.DlssPreset = "k"; g.RayReconstruction = true; g.Save(game,"launcher");
        g = GraphicsSettings.Load(game);
        need(g.RayReconstruction && g.DlssPreset == "k","saved choice");
        g.RayReconstruction = false; g.Save(game,"launcher");
        need(!GraphicsSettings.Load(game).RayReconstruction,"withdrawn");
        Func<string,bool,bool> looked = (rt,on) => {
            g.RayTracingMode = rt; g.RayReconstruction = on;
            return NvidiaFilesInUse(g).Contains(NvidiaFiles.RayReconstruction);
        };
        need(new[]{null,"console","dxr"}.All(rt => looked(rt,true) && !looked(rt,false)),"its file is looked at when it is on");
        need(!looked("off",true) && !looked("off",false) && NvidiaFilesInUse(g).Contains(NvidiaFiles.Dlss),"its file is left alone without ray tracing");
        g.RayTracingMode = null; g.RayReconstruction = false;
        foreach (string code in Locale.Codes) {
            var words = GameMenu.Texts(code);
            string hint = words["menu.dlss_rr.help"];
            need(hint.Length > 0 && !System.Text.RegularExpressions.Regex.IsMatch(hint,"[0-9]") && words["search.menu.dlss_rr"].Contains("dlss"),code);
        }
        UiContext();
        Motion.Still = true;
        var shell = SettingsWindow(home,"fr");
        shell.hardware.gpus[0].vendor = 0x10de;
        shell.hardware.gpus[0].name = "NVIDIA GeForce RTX 4070";
        shell.demoGraphics = g;
        g.DlssMode = "quality";
        Func<string,string,SettingRow> row = (up,rt) => {
            g.Upscaler = up; g.RayTracingMode = rt;
            var shown = shell.RowDrawn("dlss_rr");
            return shown == null ? null : shown.Now;
        };
        var available = row("dlss","dxr");
        need(available != null && available.Label == shell.M("menu.dlss_rr") && available.Free && available.Kind == RowKind.Switch && available.At == 0,"DLSS");
        string rays = shell.M("menu.dlss_rr.why.rt_off");
        var held = row("dlss","off");
        need(held != null && !held.Free && held.Lock == rays && held.Labels.Length == 2 && shell.RowSaid("dlss_rr").Contains(rays),"without ray tracing, held with its reason");
        g.RayReconstruction = true;
        var asked = row("dlss","off");
        need(asked.Free && asked.At == 1 && asked.Warn == rays,"on without ray tracing, still to turn off and warned of");
        g.RayReconstruction = false;
        need(row("fsr","dxr") == null,"FSR");
        foreach (bool on in new[]{false,true}) {
            g.RayReconstruction = on; shell.demoCapabilities = ReconstructionWritten(null,"no_dlss");
            var after = row("dlss","dxr");
            need(after != null && after.Free && after.Lock == null && after.Warn == null,"after a session without an upscaler, " + (on ? "on" : "off") + " (" + (after == null ? "no row" : after.Lock ?? after.Warn) + ")");
        }
        g.RayReconstruction = false; shell.demoCapabilities = ReconstructionWritten(true,"driver_old");
        need(row("dlss","dxr").Lock == shell.M("menu.dlss_rr.why.driver_old"),"what NVIDIA refused still holds it");
        shell.demoCapabilities = null;
        Console.WriteLine("rayReconstruction: shared choice, reasons and cost in " + Locale.Codes.Length + " languages, the row with DLSS alone, held without ray tracing and by what NVIDIA refused, not by a session without DLSS");
    }
}
}
