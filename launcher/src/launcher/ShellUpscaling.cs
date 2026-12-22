// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal static string When(string key) {
        string effect;
        if (!GraphicsSettings.Effects.TryGetValue(key,out effect)) throw new ArgumentException("no effect for " + key);
        return effect == "live" ? "live" : effect == "next_start" ? "next" : null;
    }
    internal static bool WaitsForStart(string key,string from,string to) {
        string[] waits;
        return from != to && GraphicsSettings.NextStartValues.TryGetValue(key,out waits) && (waits.Contains(from) || waits.Contains(to));
    }
    Dictionary<string,object> RawCapabilities() {
        return demo ? demoCapabilities : FrameGen.Read(Path.Combine(Path.GetDirectoryName(GraphicsSettings.PathIn(SettingsHome)),"capabilities.json"));
    }

    Dictionary<string,object> EngineCapabilities() {
        var caps = RawCapabilities();
        if (!AdapterSettings.Enabled || caps == null) return caps;
        if (demo && caps.Get("card") == null) return caps;
        return !CapabilitiesStale() && AdapterSettings.Matches(SettingsGpu,caps) ? caps : null;
    }

    internal static bool FsrSelected(string upscaler,bool dlss,bool fsr) {
        return upscaler == "fsr" || (upscaler == GraphicsSettings.Auto && !dlss && fsr);
    }

    string UpscalerLock(Dictionary<string,object> caps,string upscaler,bool here,string missing) {
        string refusal = EngineOffer.Refusal(EngineOffer.Upscaler(caps,upscaler),CapabilitiesStale());
        if (refusal != null) return T("fgNotOffered") + (refusal.Length == 0 ? "" : " (" + refusal + ")");
        return here ? null : missing;
    }
    bool CapabilitiesStale() {
        if (demo) return false;
        try {
            string file = Path.Combine(Path.GetDirectoryName(GraphicsSettings.PathIn(SettingsHome)),"capabilities.json");
            var last = Library.Recent(prefs.library);
            return File.Exists(file) && EngineOffer.Stale(File.GetLastWriteTimeUtc(file),last == null ? null : last.LastPlayed);
        } catch (IOException) { return false; } catch (UnauthorizedAccessException) { return false; }
    }
    string ReflexWhyNot(bool nvidia,Dictionary<string,object> caps) {
        if (!nvidia) return Capital(M("panel.not_nvidia"));
        return ReflexRefused(caps) ? T("fgNotOffered") : null;
    }
    bool ReflexRefused(Dictionary<string,object> caps) {
        return AdapterSettings.Enabled && ReflexOffer.Refused(SettingsGpu,caps,ReflexOffer.Early);
    }
    static bool XessGenerates(GraphicsSettings g) { return g.FrameGeneration != "off" && ReflexOffer.XessNext(g.FrameGenerator); }
    internal static int ReflexShown(string reflex,bool nvidia) {
        return nvidia ? Math.Max(0,Array.IndexOf(GraphicsSettings.Reflexes,reflex)) : 0;
    }
    static bool AntiLagReporting {
        get { return Environment.GetEnvironmentVariable("COROQ_ANTILAG2_STATUS") != "0"; }
    }
    string AntiLagSample(Dictionary<string,object> caps) {
        return AntiLagReporting ? EngineOffer.AntiLagState(caps,CapabilitiesStale()) : null;
    }
    string antiLagSeen;

    internal bool AntiLagShown(Dictionary<string,object> caps) {
        if (AdapterSettings.Enabled && !AmdCard()) return false;
        if (AntiLagReporting && CapabilitiesStale()) return AmdCard();
        if (AntiLagReporting && EngineOffer.AntiLagState(caps,false) != null) return true;
        var said = EngineOffer.AntiLag(caps);
        if (AdapterSettings.Enabled) return SettingsGpu != null && SettingsGpu.Amd && said.Available != false;
        return said.Known ? said.Available == true : AmdCard();
    }
}
}
