// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Linq;

namespace Coroq {
internal static class VehicleCameraRowsChecks {
    internal static void Run() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("vehicleCameraRows: " + what); };
        string mixed = "[mouse]\nvehicle_camera = \"free\"\ncar_camera = \"console\"\n\n[steering]\nkey_ramp = 0\n";
        need(Shell.CameraAt(mixed,"car") == 2 && Shell.CameraAt(mixed,"bike") == 1 && Shell.CameraAt(mixed,"helicopter") == 1 && Shell.CameraAt(mixed,null) == 1,"a kind of its own, the others follow vehicle_camera");
        need(Shell.CameraAt("","boat") == 0 && Shell.CameraAt("[mouse]\nplane_camera = \"sideways\"\n","plane") == 0,"auto when unset or unknown");
        need(!Shell.KeysGradual(mixed) && Shell.KeysGradual("") && Shell.KeysGradual("[steering]\nkey_ramp = 200\n") && !Shell.KeysGradual("[steering]\nkey_ramp = false\n"),"the steering keys: gradual unless 0");
        need(!Shell.GasGradual(mixed) && !Shell.GasGradual("") && Shell.GasGradual("[steering]\ngas_ramp = 700\n") && Shell.GasGradual("[steering]\ngas_ramp = true\n")
            && !Shell.GasGradual("[steering]\ngas_ramp = 0\n") && !Shell.GasGradual("[steering]\ngas_ramp = soon\n"),"the accelerate key: instant unless a time is set");
        need(Shell.CameraKinds.SelectMany(k => k).SequenceEqual(new[]{"car","bike","boat","plane","helicopter"}) && Shell.KeyRamp == 120 && Shell.GasRamp == 700,"five kinds over three key contexts, 120 and 700 ms");
        foreach (string code in Locale.Codes)
            foreach (string key in Shell.CameraKinds.SelectMany(k => k).Select(k => "menu.steer.camera." + k)
                .Concat(Shell.CameraModes.Select(m => "menu.mouse.vehicle_camera." + m))
                .Concat(new[]{"menu.steer.camera.help","menu.steer.keys","menu.steer.keys.gradual","menu.steer.keys.instant","menu.steer.keys.help","menu.steer.gas","menu.steer.gas.help"}))
                need(GameMenu.Tr(code,key) != key && GameMenu.Tr(code,key).Trim().Length > 0,code + ": " + key);
        Console.WriteLine("vehicleCameraRows: a camera row for each kind of vehicle, the steering keys and the accelerate key, read and written as F10 does, nine languages");
    }
}
}
