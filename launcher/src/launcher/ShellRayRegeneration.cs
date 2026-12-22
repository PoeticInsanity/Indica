// SPDX-License-Identifier: GPL-3.0-or-later

using System;
using System.Collections.Generic;
using System.IO;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    const string RegenerationVariable = "COROQ_FSR_RR";
    const string DenoiserFile = "amd_fidelityfx_denoiser_dx12.dll";

    static bool RegenerationOffered(Gpu gpu,Dictionary<string,object> caps,bool stale,bool packaged) {
        if (gpu == null || !gpu.Amd || !gpu.device.HasValue || gpu.sm66 == false || (gpu.dxr.HasValue && gpu.dxr.Value < 11)
            || stale || !packaged || caps == null || !AdapterSettings.Matches(gpu,caps)) return false;
        int device = gpu.device.Value;
        if (device < 0x7540 || device > 0x75ff) return false;
        var measured = caps.Get("measured_with") as Dictionary<string,object>;
        var report = measured.Get("ray_regeneration") as Dictionary<string,object>;
        return report != null && Object.Equals(report.Get("available"),true)
            && Object.Equals(report.Get("device_id"),device)
            && !String.IsNullOrWhiteSpace(report.Get("version") as string);
    }

    static bool? ForcedRegeneration(string value) {
        var word = (value ?? "").Trim();
        if (word.Length == 0 || String.Equals(word,"auto",StringComparison.OrdinalIgnoreCase)) return null;
        return word == "1";
    }
}
}
