// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;

namespace Coroq {
internal sealed partial class Shell {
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
        string game = Path.Combine(root,"reconstruction");
        var g = GraphicsSettings.Ensure(game,"en");
        need(!g.RayReconstruction,"default");
        g.DlssPreset = "k"; g.RayReconstruction = true; g.Save(game,"launcher");
        g = GraphicsSettings.Load(game);
        need(g.RayReconstruction && g.DlssPreset == "k","saved choice");
        g.RayReconstruction = false; g.Save(game,"launcher");
        need(!GraphicsSettings.Load(game).RayReconstruction,"withdrawn");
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
        Console.WriteLine("rayReconstruction: shared choice, reasons and cost in " + Locale.Codes.Length + " languages, the row with DLSS alone, held without ray tracing");
    }
}
}
