// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.RegularExpressions;

namespace Coroq {
internal static class CrashRules {
    internal sealed class Rule {
        internal string Id, Cause, Subject, Page;
        internal string[] Steps;
    }
    internal const string GenerationState = "frame generation", BackgroundState = "driver background work", DeveloperPage = "ms-settings:developers";
    internal static readonly string[] States = { GenerationState, BackgroundState };
    internal const uint Access = 0xC0000005, Instruction = 0xC000001D, Breakpoint = 0x80000003, Heap = 0xC0000374;
    internal const string ModsHint = "mods";
    internal const int StackFrames = 8, FramesMost = 24;
    static readonly string[] Heaps = { "ntdll.dll", "kernelbase.dll", "kernel32.dll", "ucrtbase.dll", "ucrtbased.dll", "msvcrt.dll", "combase.dll", "oleaut32.dll", "vcruntime140.dll" };
    internal static bool WithoutModsFirst(bool modsLoaded,bool unsupported,bool game) { return modsLoaded && !unsupported && game; }
    static readonly string[] FrameGeneration = { "nvwgf2umx.dll", "sl.interposer.dll", "sl.dlss_g.dll", "nvngx_dlssg.dll", "mfgunlocker.dll",
        "amd_fidelityfx_dx12.dll", "amdxcffx64.dll", "libxess_fg.dll" };
    static readonly string[][] Overlays = {
        new[]{"rtsshooks","RivaTuner Statistics Server"}, new[]{"gameoverlayrenderer","Steam"}, new[]{"discordhook","Discord"}, new[]{"nvspcap","NVIDIA"},
        new[]{"amdihk","AMD Software"}, new[]{"graphics-hook","OBS"}, new[]{"obs-vulkan","OBS"}, new[]{"owclient","Overwolf"}, new[]{"overwolf","Overwolf"},
        new[]{"reshade","ReShade"}, new[]{"medalhook","Medal"}, new[]{"eosovh","Epic Games"}, new[]{"igo64","EA app"}, new[]{"nahimic","Nahimic"},
        new[]{"gtiii-osd","ASUS GPU Tweak III"}, new[]{"specialk","Special K"}, new[]{"bdcam","Bandicam"}, new[]{"fraps","Fraps"}, new[]{"dxtory","Dxtory"} };
    internal static string OverlayOf(string module) {
        foreach (var known in Overlays) if (module.StartsWith(known[0],StringComparison.OrdinalIgnoreCase)) return known[1];
        return null;
    }
    static readonly string[] Direct3D = { "d3d12core.dll", "d3d12.dll", "dxgi.dll", "d3d12sdklayers.dll" };
    static readonly Dictionary<ulong,string> TitleAssertions = new Dictionary<ulong,string> {
        {0x1330a44,"damaged-archive"}, {0x1330a4a,"damaged-archive"}, {0x1ce6e13,"damaged-archive"}, {0x29defb1,"damaged-archive"} };
    static readonly string[] RtssWithFrameGeneration = { "nvpresent64.dll", "rtsshooks64.dll", "sl.dlss_g.dll" };
    static readonly Regex TitleImage = new Regex(@"^(?:" + ProductNames.Images + @")-image-[0-9a-f]+\.dll$",RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
    static readonly Regex Frame = new Regex(@"^\s+#([0-9]{1,2})\s+([a-z0-9._-]{1,96}\+0x[0-9a-f]{1,16}|0x[0-9a-f]{1,16})(?:\s|$)",RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);

    internal static Rule Match(WindowsEvents.Fault fault) { return Match(fault,null,null); }
    internal static Rule Match(WindowsEvents.Fault fault,IList<string> frames,IDictionary<string,string> states) {
        if (fault == null || fault.Code == Heap) return null;
        string module = (fault.Module ?? "").ToLowerInvariant();
        string name;
        if (fault.Code == Breakpoint && TitleImage.IsMatch(module) && TitleAssertions.TryGetValue(fault.Offset,out name))
            return new Rule { Id = name, Cause = "crashRuleArchive", Steps = new[]{"crashStepRecopy"} };
        if (fault.Code == Access && RtssInFrameGeneration(frames))
            return new Rule { Id = "rtss-frame-generation", Cause = "crashRuleRtssFg", Steps = new[]{"crashStepRtss","crashStepFgOff"} };
        if (module == "amdxc64.dll") return new Rule { Id = "amd-compiler", Cause = "crashRuleAmdCompiler", Steps = new[]{"crashStepDriver","crashStepSeriesS"} };
        if (module == "nvwgf2umx.dll" && State(states,GenerationState) == "off") {
            if (State(states,BackgroundState).IndexOf("0x887a002d",StringComparison.OrdinalIgnoreCase) >= 0)
                return new Rule { Id = "nvidia-background", Cause = "crashRuleNvidiaBackground", Steps = new[]{"crashStepDriver","crashStepDeveloperMode"}, Page = DeveloperPage };
            return new Rule { Id = "driver", Cause = "crashRuleDriver", Steps = new[]{"crashStepDriver"} };
        }
        if (FrameGeneration.Contains(module)) return new Rule { Id = "frame-generation", Cause = "crashRuleFrameGen", Steps = new[]{"crashStepFgOff","crashStepDriver"} };
        name = OverlayOf(module);
        if (name != null) return new Rule { Id = "overlay", Cause = "crashRuleOverlay", Subject = name, Steps = new[]{"crashStepOverlay"} };
        if (fault.Code == Instruction) return new Rule { Id = "instruction", Cause = "crashRuleInstruction", Steps = new[]{"crashStepHardware"} };
        if (Direct3D.Contains(module)) return new Rule { Id = "direct3d", Cause = "crashRuleDirect3D", Steps = new[]{"crashStepDriver","crashStepHardware"} };
        if (module.StartsWith("nv",StringComparison.Ordinal) || module.StartsWith("amd",StringComparison.Ordinal) || module.StartsWith("igxx",StringComparison.Ordinal)
            || module.StartsWith("igd",StringComparison.Ordinal))
            return new Rule { Id = "driver", Cause = "crashRuleDriver", Steps = new[]{"crashStepDriver"} };
        return null;
    }
    static string State(IDictionary<string,string> states,string name) {
        string value;
        return states != null && states.TryGetValue(name,out value) ? value : "";
    }
    internal static bool TakeFrame(List<string> frames,string line) {
        if (frames == null || frames.Count >= FramesMost) return false;
        var m = Frame.Match(line ?? "");
        int index;
        if (!m.Success || !Int32.TryParse(m.Groups[1].Value,System.Globalization.NumberStyles.None,System.Globalization.CultureInfo.InvariantCulture,out index)
            || index != frames.Count) return false;
        frames.Add(m.Groups[2].Value);
        return true;
    }
    internal static bool RtssInFrameGeneration(IList<string> frames) {
        if (frames == null) return false;
        int most = Math.Min(frames.Count,StackFrames);
        for (int i = 0; i + RtssWithFrameGeneration.Length <= most; i++) {
            bool all = true;
            for (int k = 0; k < RtssWithFrameGeneration.Length && all; k++) all = ModuleOf(frames[i + k]) == RtssWithFrameGeneration[k];
            if (all) return true;
        }
        return false;
    }
    internal static WindowsEvents.Fault Finder(WindowsEvents.Fault fault,IList<string> frames) {
        if (fault == null || fault.Code != Heap || frames == null) return fault;
        string caller = frames.FirstOrDefault(f => ModuleOf(f) != null && !Heaps.Contains(ModuleOf(f)));
        return caller == null ? fault : Shell.Crash.PrimaryFrom("0x" + Heap.ToString("X8",System.Globalization.CultureInfo.InvariantCulture) + " at " + caller);
    }
    internal static string Where(WindowsEvents.Fault fault) {
        string module = fault.Module ?? Heaps[0];
        if (Heaps.Contains(module,StringComparer.OrdinalIgnoreCase)) return null;
        return TitleImage.IsMatch(module) ? "the game's code" : Product.EngineNames.Contains(module,StringComparer.OrdinalIgnoreCase) ? "the engine" : module;
    }
    internal static string Owner(IEnumerable<string> callers) {
        var modules = callers.Select(ModuleOf).Where(m => m != null).ToList();
        return modules.FirstOrDefault(m => !Heaps.Contains(m)) ?? modules.FirstOrDefault();
    }
    internal static bool IsTheGame(string module) { return TitleImage.IsMatch(module); }
    static string ModuleOf(string location) {
        int at = (location ?? "").IndexOf("+0x",StringComparison.OrdinalIgnoreCase);
        return at > 0 ? location.Substring(0,at).ToLowerInvariant() : null;
    }
}
}
