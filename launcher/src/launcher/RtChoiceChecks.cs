// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void RtChoiceChecks(string root) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("rtChoice: " + what); };
        const long G = 1L << 30;
        Func<string,int,long,int,Gpu> card = (name,vendor,vram,dxr) => new Gpu { name = name, vendor = vendor, vram = vram * G, fl12 = true, uma = false,
            sm66 = true, mesh = true, bindless = true, root11 = true, upload_heap = true, dxr = dxr, probed = true };
        Func<Gpu,long,Hardware> pc = (g,ram) => new Hardware { gpus = new[]{ g }, physical = 8, logical = 16, ram = ram * G, available_ram = ram * G / 2 };
        var rtx = pc(card("NVIDIA GeForce RTX 4070",0x10de,12,11),32);
        var noDxr = pc(card("AMD Radeon RX 5700 XT",0x1002,8,0),16);

        foreach (var h in new[]{ rtx, pc(card("NVIDIA GeForce RTX 3050",0x10de,8,11),16), pc(card("NVIDIA GeForce RTX 2060",0x10de,6,11),16),
                pc(card("AMD Radeon RX 6600",0x1002,8,11),16) }) {
            var t = Tuning.For(h,false);
            var g = GraphicsSettings.Defaults();
            if (t != null) g.Recommend(t);
            need(t != null && t.RayTracing && g.RayTracingMode == "dxr",h.Preferred.name + " (" + (t == null ? "no table" : t.Tier) + "): ray tracing on by default");
        }
        var without = Tuning.For(noDxr,false);
        need(without != null && !without.RayTracing && GraphicsSettings.RayTracingFor(without) == "off","without DXR 1.1: off by default");

        foreach (string code in new[]{ "en", "fr", "ru" }) {
            string home = Path.Combine(root,"rtchoice-" + code);
            Directory.CreateDirectory(home);
            Func<string,string> standIn = exe => {
                string folder = Path.Combine(root,"rtchoice-" + code + "-" + Path.GetFileNameWithoutExtension(exe));
                Directory.CreateDirectory(folder);
                File.WriteAllText(Path.Combine(folder,"MicrosoftGame.config"),
                    "<Game><ExecutableList><Executable Name='" + exe + "' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
                File.WriteAllText(Path.Combine(folder,exe),"a stand-in, not a title");
                return Path.Combine(folder,exe);
            };
            var p = new Preferences { onboarded = true, language = code };
            var shell = ShellIn(home,p);
            shell.hardware = rtx;
            var game = shell.AddGame(standIn("title.exe"));
            const string id = "ray_tracing_mode";
            Func<Shell,GameEntry,SettingRow> row = (s,entry) => {
                s.current = entry;
                var shown = s.RowDrawn(id);
                need(shown != null && s.pane.Rows.Values.Count(r => r.Now.Label == s.M("menu.rt")) == 1,code + ": one ray tracing row");
                need(shown.Now.Kind == RowKind.Switch && shown.Now.Labels.SequenceEqual(new[]{ s.M("off"), s.M("on") }),code + ": Off and On (" + String.Join(" | ",shown.Now.Labels) + ")");
                return shown.Now;
            };
            Func<Shell,int> notes = s => s.RowSaid(id).Count(line => line == s.T("rtNoDxrWarning"));

            var rt = row(shell,game);
            string own = shell.TitleHome(game);
            need(GraphicsSettings.Load(own).RayTracingMode == "dxr",code + ": a new game's settings on a DXR 1.1 card are on (" + GraphicsSettings.Load(own).RayTracingMode + ")");
            need(rt.Free && rt.At == 1,code + ": On chosen, the switch free");
            need(notes(shell) == 0,code + ": no note on a DXR 1.1 card");

            shell.RowChoose(id,0);
            need(GraphicsSettings.Load(own).RayTracingMode == "off",code + ": Off written to the game's graphics.json (" + GraphicsSettings.Load(own).RayTracingMode + ")");
            rt = row(shell,game);
            need(rt.At == 0 && rt.Free,code + ": Off shown, On still free");
            var shared = GraphicsSettings.Load(home);
            shared.RayTracingMode = "off"; shared.Language = code;
            shared.Save(home,"launcher");

            p.lastVersion = "0.3.0";
            var next = new Shell(home,p,false);
            next.hardware = rtx;
            next.SettleForHardware(rtx);
            var tuned = next.Tuned;
            foreach (string where in new[]{ own, home }) {
                var g = GraphicsSettings.Load(where);
                string which = where == home ? "the launcher's" : "the game's";
                need(tuned != null && g.HasRecommended(tuned),code + ": the next start settled " + which + " recommended settings");
                need(g.RayTracingMode == "off",code + ": " + which + " Off kept by the next start (" + g.RayTracingMode + ")");
            }
            rt = row(next,game);
            need(rt.At == 0 && rt.Free,code + ": after the next start, Off shown and On free");
            var bench = next.RayTracingOptions(new BenchConfig { RayTracing = "dxr" });
            need(bench.Count == 2 && bench[1].Label == next.T("off") && bench[0].Lock == null && bench[1].Lock == null,code + ": the benchmark's On and Off free on a DXR 1.1 card");

            next.hardware = noDxr;
            var other = next.AddGame(standIn("other.exe"));
            rt = row(next,other);
            string otherOwn = next.TitleHome(other);
            need(GraphicsSettings.Load(otherOwn).RayTracingMode == "off",code + ": a new game's settings without DXR 1.1 are off (" + GraphicsSettings.Load(otherOwn).RayTracingMode + ")");
            need(rt.At == 0 && !rt.Free,code + ": without DXR 1.1, Off shown and the row locked");
            need(rt.Lock == next.T("rtNoDxr") && next.RowSaid(id).Contains(next.T("rtNoDxr")),code + ": its reason without DXR 1.1 (" + rt.Lock + ")");
            need(notes(next) == 1,code + ": the note in its help without DXR 1.1 (" + notes(next) + ")");
            bench = next.RayTracingOptions(new BenchConfig { RayTracing = "dxr" });
            need(bench[0].Lock == next.T("rtNoDxr") && bench[1].Lock == null,code + ": the benchmark's On locked, Off free without DXR 1.1");
            var carried = GraphicsSettings.Load(own);
            carried.RayTracingMode = "dxr";
            carried.Save(own,"launcher");
            rt = row(next,game);
            need(rt.At == 0 && rt.Lock == next.T("rtNoDxr") && notes(next) == 1,code + ": a file that says on without DXR 1.1: Off, what the game runs with, locked with its reason and the note");
            next.RowChoose(id,1);
            need(GraphicsSettings.Load(own).RayTracingMode == "dxr",code + ": the file left as it is, for a DXR 1.1 card (" + GraphicsSettings.Load(own).RayTracingMode + ")");
        }

        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            need(!l.Strings.ContainsKey("rtOffLocked") && !l.Strings.ContainsKey("rtOffLockedRow"),code + ": the texts of the lock on Off gone");
            need(l.T("rtNoDxr").Length > 0 && l.T("rtNoDxrWarning").Contains("DXR 1.1"),code + ": the reason and the note");
        }
        Console.WriteLine("rtChoice: on by default on every DXR 1.1 card, Off free and kept by the next start, the benchmark's Off free; without DXR 1.1 off by default, locked at Off with its reason and the note, whatever the file says");
    }
}
}
