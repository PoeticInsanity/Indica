// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;

namespace Coroq {
internal static partial class App {
    static partial void SelfTest(string[] args,ref int? status) {
        if (args.Length >= 2 && args[0] == "--stand-in-engine") { status = Checks.StandInEngine(args); return; }
        if (args.Length != 2 || args[0] != "--self-test") return;
        string profile = Product.ProfileDir == null ? Files.Unique(Path.GetTempPath()) : null;
        if (profile != null) Environment.SetEnvironmentVariable("COROQ_PROFILE_DIR",profile);
        if (Product.TestHeadless) System.Windows.Media.RenderOptions.ProcessRenderMode = System.Windows.Interop.RenderMode.SoftwareOnly;
        GlassWindow.Headless = Product.TestHeadless;
        GlassDialog.Fitted = TextSize.Fit;
        string home = Files.Unique(Path.GetTempPath());
        try {
            Directory.CreateDirectory(home);
            StoreClean.Automatic = false;
            UpdateSource.TestRun = true;
            Shell.JoinCheckWrites(() => Checks.Run(args[1],home));
            status = 0;
        } catch (Exception ex) {
            Console.Error.WriteLine(ex);
            status = 1;
        } finally {
            bool swept = Swept(home);
            if (profile != null) Swept(profile);
            if (!swept) Environment.Exit(1);
        }
    }
}
}
