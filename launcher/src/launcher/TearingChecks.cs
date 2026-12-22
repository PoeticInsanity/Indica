// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void TearingChecks(string root) {
        const string sync = "COROQ_TEARING_SYNC", offer = "COROQ_DISPLAY_TEARING", force = "COROQ_PRESENT_TEARING";
        string oldSync = Environment.GetEnvironmentVariable(sync), oldOffer = Environment.GetEnvironmentVariable(offer),
            oldForce = Environment.GetEnvironmentVariable(force);
        Action<bool,string> need = (ok,why) => { if (!ok) throw new InvalidOperationException("tearing: " + why); };
        string dir = Path.Combine(root,"tearing");
        Directory.CreateDirectory(dir);
        try {
            Environment.SetEnvironmentVariable(sync,null);
            Environment.SetEnvironmentVariable(offer,null);
            Environment.SetEnvironmentVariable(force,null);
            var g = GraphicsSettings.Defaults();
            g.AllowTearing(false);
            g.DisplayDefaults(true);
            need(!g.TearingAllowed,"display recommendations must preserve OFF");
            Environment.SetEnvironmentVariable(sync,"0");
            g.DisplayDefaults(false);
            need(g.TearingAllowed,"legacy display recommendations");
            Environment.SetEnvironmentVariable(sync,null);

            string path = GraphicsSettings.PathIn(dir);
            foreach (string mode in GraphicsSettings.DisplayModes)
            foreach (string generation in new[]{"off","2x"})
            foreach (int cap in new[]{0,60})
            foreach (bool allowed in new[]{false,true}) {
                g.SetDisplay("mode",mode);
                g.FrameGeneration = generation;
                g.Cap = cap;
                g.Reflex = generation == "off" ? "off" : "on";
                g.AntiLag = cap != 0;
                g.AllowTearing(allowed);
                g.Save(dir,"launcher");
                var start = new ProcessStartInfo { UseShellExecute = false };
                g.Apply(start,path);
                string file = start.EnvironmentVariables["COROQ_GRAPHICS_FILE"];
                need(file == path && start.EnvironmentVariables[force] == null,"shared path without override");
                var disk = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(file));
                var display = (Dictionary<string,object>)disk["display"];
                need(allowed ? !display.ContainsKey("tearing") : Object.Equals(display["tearing"],false),"boolean OFF or implicit ON");
                g = GraphicsSettings.LoadFile(file);
                need(g.TearingAllowed == allowed && Object.Equals(g.DisplayValue("mode"),mode),"mode and tearing");
                need(g.FrameGeneration == generation && g.Cap == cap && g.AntiLag == (cap != 0),"pacing settings");
                need(g.Reflex == (generation == "off" ? "off" : "on"),"Reflex setting");
            }

            var menu = GraphicsSettings.Load(dir);
            menu.SetDisplay("tearing",false);
            menu.Save(dir,"engine");
            g.SetDisplay("mode","windowed");
            g.Save(dir,"launcher");
            need(!GraphicsSettings.Load(dir).TearingAllowed,"a concurrent menu edit survives");

            UiContext();
            Motion.Still = true;
            foreach (string code in Locale.Codes) {
                var shell = SettingsWindow(Directory.CreateDirectory(Path.Combine(dir,code)).FullName,code);
                need(shell.locale.Code == code,"display language");
                const string id = "display.tearing";
                Func<SettingRow> row = () => { var drawn = shell.RowDrawn(id); return drawn == null ? null : drawn.Now; };
                Environment.SetEnvironmentVariable(offer,null);
                Environment.SetEnvironmentVariable(force,null);
                foreach (bool allowed in new[]{false,true}) {
                    need(row() != null && row().Label == shell.T("displayTearing") && row().Free && row().At == (allowed ? 0 : 1),"display switch before click");
                    shell.RowChoose(id,allowed ? 1 : 0);
                    need(shell.demoGraphics.TearingAllowed == allowed && row().At == (allowed ? 1 : 0),"display switch after click");
                }
                foreach (string forced in new[]{"0","1"}) {
                    Environment.SetEnvironmentVariable(force,forced);
                    need(!row().Free && row().At == (forced == "1" ? 1 : 0) && shell.demoGraphics.TearingAllowed,"locked override");
                }
                Environment.SetEnvironmentVariable(offer," 0 ");
                need(row() == null,"hidden switch");
            }
        } finally {
            Environment.SetEnvironmentVariable(force,oldForce);
            Environment.SetEnvironmentVariable(offer,oldOffer);
            Environment.SetEnvironmentVariable(sync,oldSync);
        }
        Console.WriteLine("tearing: display defaults, 24 launch configurations and nine languages checked");
    }
}
}
