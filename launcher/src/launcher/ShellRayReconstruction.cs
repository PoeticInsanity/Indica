// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    const string RrVariable = "COROQ_DLSS_RR";

    static bool? ForcedReconstruction(string value) {
        switch ((value ?? "").Trim()) {
            case "0": return false;
            case "1": return true;
            default: return null;
        }
    }

    static string ReconstructionSaid(Dictionary<string,object> caps) {
        string locked = (caps.Get("ray_reconstruction") as Dictionary<string,object>).Get("locked_id") as string;
        return locked == "no_dlss" && EngineOffer.Upscaler(caps,"dlss").Available != false ? null : locked;
    }
    static string ReconstructionBlock(bool model,bool titleAa,string rt,string last) {
        if (!model) return "model_missing";
        if (titleAa) return "upscaler_not_dlss";
        if (rt == "off") return "rt_off";
        switch (last) {
            case "no_dlss": case "driver_old": case "not_available": return last;
            default: return null;
        }
    }
}
}
