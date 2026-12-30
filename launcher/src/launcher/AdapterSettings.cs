// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Windows.Controls;

namespace Coroq {
internal static class AdapterSettings {
    internal static bool Enabled { get { return Environment.GetEnvironmentVariable("COROQ_OVERLAY_ADAPTER") != "0"; } }

    internal static bool Matches(Gpu gpu,Dictionary<string,object> caps) {
        var card = caps.Get("card") as Dictionary<string,object>;
        if (card == null || gpu == null) return false;
        string tier = card.Get("tier") as string;
        int series = GpuFamily.OfTier(tier);
        bool sameVendor = tier == "amd" && gpu.Amd || tier == "intel" && gpu.vendor == 0x8086
            || (tier == "nvidia" || series != 0) && gpu.Nvidia;
        if (!sameVendor) return false;
        if (card.Get("device_id") is int && gpu.device.HasValue)
            return gpu.device.Value == (int)card.Get("device_id");
        int local = gpu.device.HasValue ? GpuFamily.OfDevice(gpu.device.Value) : 0;
        if (local == 0) local = GpuFamily.OfName(gpu.name);
        if (series > 0 && local > 0 && local != series) return false;
        return !(card.Get("video_memory_mb") is int) || gpu.vram <= 0 ||
            Math.Abs((gpu.vram >> 20) - (int)card.Get("video_memory_mb")) <= 1024;
    }

    internal static bool Lacks(Gpu gpu,Dictionary<string,object> caps,string feature) {
        return Matches(gpu,caps) && Object.Equals(((Dictionary<string,object>)caps["card"]).Get(feature),false);
    }

    internal static bool Reflex(Gpu gpu,Dictionary<string,object> caps) {
        var card = caps.Get("card") as Dictionary<string,object>;
        return gpu != null && gpu.Nvidia && !Object.Equals(card.Get("reflex_available"),false);
    }

    internal static bool Rtx(Gpu gpu,Dictionary<string,object> caps) {
        var card = caps.Get("card") as Dictionary<string,object>;
        return gpu != null && gpu.Nvidia && (gpu.Rtx || GpuFamily.OfTier(card.Get("tier") as string) > 0);
    }

    internal static FrameGen Family(Gpu gpu,bool fsr,string tier,int? runtimeMost = null) {
        if (Enabled && gpu != null && gpu.EngineSeries != 0)
            gpu = new Gpu { vendor = gpu.vendor, device = gpu.device, name = gpu.name, vram = gpu.vram };
        return FrameGen.For(gpu,fsr,tier,runtimeMost);
    }

    internal static void Restrict(FrameGen f,Gpu gpu,bool packaged) {
        if (gpu != null) { f.Intel = gpu.vendor == 0x8086; f.XessFirst = FrameGen.ArcTakesXess(gpu); }
        if (packaged && gpu != null && gpu.Nvidia && (f.RtxSeries >= 40 || f.RouteOn)) return;
        f.Available["dlss"] = false;
        f.Accepts["dlss"].Clear();
        f.AfterGame.Clear();
        f.DlssNeedsHags = false;
        f.EngineReason.Remove("dlss");
    }

    internal static int Limit(int global,int saved) { return global > 0 ? global : saved; }

    internal static string Size(int mib,Func<string,string> translate) {
        return mib % 1024 == 0 ? (mib / 1024).ToString(CultureInfo.InvariantCulture) + " " + translate("panel.binary_unit")
            : mib.ToString(CultureInfo.InvariantCulture) + " " + translate("panel.mib");
    }
}

internal sealed partial class Shell {
    Gpu SettingsGpu {
        get {
            var preferred = hardware == null ? null : hardware.Preferred;
            if (!AdapterSettings.Enabled || !playing || preferred == null || !hardware.Multiple || CapabilitiesStale())
                return preferred;
            var caps = RawCapabilities();
            return hardware.gpus.FirstOrDefault(gpu => AdapterSettings.Matches(gpu,caps)) ?? preferred;
        }
    }

    string BudgetText(int mib) { return AdapterSettings.Size(mib,M); }
    string StreamRaised(int chosen) { return T("streamRaised",BudgetText(Tuning.Floored(chosen,"series-s")),BudgetText(chosen)); }
}
}
