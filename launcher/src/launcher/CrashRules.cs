// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;

namespace Coroq {
internal static class CrashRules {
    internal sealed class Rule {
        internal string Id, Cause, Subject;
        internal string[] Steps;
    }
    internal const uint Access = 0xC0000005, Instruction = 0xC000001D;
    internal const string ModsHint = "mods";
    internal static bool WithoutModsFirst(bool modsLoaded,bool unsupported,bool game) { return modsLoaded && !unsupported && game; }
    static readonly string[] FrameGeneration = { "nvwgf2umx.dll", "sl.interposer.dll", "sl.dlss_g.dll", "nvngx_dlssg.dll", "mfgunlocker.dll",
        "amd_fidelityfx_dx12.dll", "amdxcffx64.dll", "libxess_fg.dll" };
    static readonly Dictionary<string,string> Overlays = new Dictionary<string,string>(StringComparer.OrdinalIgnoreCase) {
        {"rtsshooks64.dll","RivaTuner Statistics Server"}, {"gameoverlayrenderer64.dll","Steam"}, {"discordhook64.dll","Discord"},
        {"nvspcap64.dll","NVIDIA overlay"}, {"owclient.dll","Overwolf"}, {"reshade64.dll","ReShade"}, {"obs-vulkan64.dll","OBS"},
        {"graphics-hook64.dll","OBS"}, {"medalhook64.dll","Medal"} };
    static readonly string[] Direct3D = { "d3d12core.dll", "d3d12.dll", "dxgi.dll", "d3d12sdklayers.dll" };

    internal static Rule Match(WindowsEvents.Fault fault) {
        if (fault == null) return null;
        string module = (fault.Module ?? "").ToLowerInvariant();
        string name;
        if (module == "amdxc64.dll") return new Rule { Id = "amd-compiler", Cause = "crashRuleAmdCompiler", Steps = new[]{"crashStepDriver","crashStepSeriesS"} };
        if (FrameGeneration.Contains(module)) return new Rule { Id = "frame-generation", Cause = "crashRuleFrameGen", Steps = new[]{"crashStepFgOff","crashStepDriver"} };
        if (Overlays.TryGetValue(module,out name)) return new Rule { Id = "overlay", Cause = "crashRuleOverlay", Subject = name, Steps = new[]{"crashStepOverlay"} };
        if (fault.Code == Instruction) return new Rule { Id = "instruction", Cause = "crashRuleInstruction", Steps = new[]{"crashStepHardware"} };
        if (Direct3D.Contains(module)) return new Rule { Id = "direct3d", Cause = "crashRuleDirect3D", Steps = new[]{"crashStepDriver","crashStepHardware"} };
        if (module.StartsWith("nv",StringComparison.Ordinal) || module.StartsWith("amd",StringComparison.Ordinal) || module.StartsWith("igxx",StringComparison.Ordinal)
            || module.StartsWith("igd",StringComparison.Ordinal))
            return new Rule { Id = "driver", Cause = "crashRuleDriver", Steps = new[]{"crashStepDriver"} };
        return null;
    }
}
}
