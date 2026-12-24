// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;

namespace Coroq {
internal sealed partial class SetupWindow {
    internal void ShowSample(string name,string lang) {
        if (name == "progress-frame") {
            SamplePhase = SampleDone >= SampleTotal ? "finish" : "copy"; page = "progress"; Build(); return;
        }
        if (String.IsNullOrEmpty(lang)) { SampleTotal = 1840; return; }
        text = new SetupText(lang);
        if (name == "welcome-all") { allUsers = true; folder = SetupPlaces.DefaultFolder(true); }
        licenseOpen = name == "welcome-license"; cancelState.Open = name == "progress-cancel" || name == "progress-cancel-update"; cancelState.Requested = false;
        SampleTotal = 1840; SamplePhase = cancelState.Open ? "prepare" : "copy"; SampleDone = 912;
        if (name == "progress-runtime") { SamplePhase = "runtime"; SampleDone = 0; SampleTotal = 0; }
        if (name == "uninstall-progress") { SamplePhase = "uninstall"; SampleDone = 1203; SampleTotal = 1840; }
        SampleLocked = name == "uninstalled-locked" ? new List<string>{ System.IO.Path.Combine(SetupPlaces.DefaultFolder(false),"Indica.exe"), System.IO.Path.Combine(SetupPlaces.DefaultFolder(false),"vcruntime140.dll") } : new List<string>();
        if (name == "failed") failure = T("failLocked","Indica");
        removalRefused = name == "uninstall-admin" ? "removeDataAdmin" : name == "uninstall-playing" ? "removeDataPlaying" : null;
        removal = name == "uninstalled-removed" ? SampleRemoval() : name == "uninstalled-partly" ? SampleRemoval(ProfileRemoval.Why.Chosen,ProfileRemoval.Why.Bin) : null;
        string target = name.StartsWith("welcome") ? "welcome" : name.StartsWith("progress") || name == "uninstall-progress" ? "progress" : name == "uninstall-running" ? "running" : name.StartsWith("uninstalled") ? "uninstalled" : name.StartsWith("uninstall-") ? "uninstall" : name;
        page = target == "cancelled-update" ? "cancelled" : target;
        Build();
    }
    internal static ProfileRemoval SampleRemoval(params ProfileRemoval.Why[] left) {
        var sample = new ProfileRemoval { Saves = 12, Bytes = 243L << 20, CacheBytes = 18842L << 20, Taken = 1 };
        sample.Left.AddRange(left.Select(why => new ProfileRemoval.Kept { Path = why == ProfileRemoval.Why.Chosen ? @"D:\Indica-data" : System.IO.Path.Combine(SetupPlaces.Roaming,ProductNames.Product), Reason = why }));
        return sample;
    }
    internal FrameworkElement Root { get { return root; } }
}
}
