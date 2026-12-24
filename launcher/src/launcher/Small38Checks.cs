// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;

namespace Coroq {
internal sealed partial class Shell {
    internal static void Small38Checks(string root) {
        UiContext();
        var failed = new List<string>();
        Action<string,Action> part = (name,run) => { try { run(); } catch (Exception e) { failed.Add(name + ": " + e.Message); } };
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException(what); };
        string home = Path.Combine(root,"small38"); Directory.CreateDirectory(home);
        const long G = 1L << 30;
        Func<string,long,long,Hardware> pc = (name,vram,ram) => new Hardware { gpus = new[]{ new Gpu { name = name, vendor = 0x10de, vram = vram * G, fl12 = true, uma = false,
            sm66 = true, mesh = true, bindless = true, root11 = true, upload_heap = true, dxr = 11, probed = true, cpu_visible = vram * G } },
            physical = 8, logical = 16, ram = ram * G, available_ram = ram * G / 2, Build = "26100" };
        Func<Hardware> rtx4060 = () => pc("NVIDIA GeForce RTX 4060",8,16);
        Func<Hardware,Tuning> tuned = h => { var t = Tuning.For(h,true,true); if (t != null) t.FitOutput(1920,1080); return t; };
        Func<Tuning,string> said = t => t == null ? "none" : t.Console + " " + t.Resolution + " " + t.Upscaler + " " + t.DlssMode + " fg " + t.FrameGeneration
            + " textures -" + t.TextureDetail + " stream " + t.StreamBudget + " rt " + t.RayTracing + " rate " + t.FrameRate
            + " base " + t.AdvisedBase.ToString("0.00",System.Globalization.CultureInfo.InvariantCulture);
        Func<IEnumerable<TuneChange>,string> keys = list => String.Join(",",list.Select(c => c.Key + "=" + c.Picked + (c.Proposal ? "?" : "")));
        Func<double,FrameGen> measure = median => FrameGen.From(Files.Json.Deserialize<Dictionary<string,object>>(
            "{\"format\":\"coroq-capabilities\",\"measured_with\":{\"segment_since_s\":600,\"seconds\":600,\"base_fps\":{\"median\":"
            + median.ToString(System.Globalization.CultureInfo.InvariantCulture) + ",\"low_1pct\":18,\"run_average\":" + median.ToString(System.Globalization.CultureInfo.InvariantCulture)
            + "},\"console\":\"series-s\",\"upscaler\":{\"running\":\"dlss\",\"mode\":\"quality\",\"custom_percent\":null,\"scale\":0.667},"
            + "\"render\":{\"width\":1280,\"height\":720,\"from\":\"dlss_feature\"},\"output\":{\"width\":1920,\"height\":1080},\"frame_generation\":null,"
            + "\"ray_tracing\":\"dxr\",\"title_rate\":30,\"frame_rate_cap\":null}}"));
        string was = Environment.GetEnvironmentVariable(Optimizer.ProposalsSwitch);
        try {
            Environment.SetEnvironmentVariable(Optimizer.ProposalsSwitch,null);

            part("rtx4060",() => {
                var t = tuned(rtx4060());
                need(t != null && t.Console == "series-s" && t.Resolution == "1920x1080" && t.Upscaler == "dlss" && t.DlssMode == "quality" && t.FrameGeneration == "off"
                    && t.TextureDetail == 1 && t.Target == 30 && t.FrameGenerationOffered && t.TwoX,"the picked settings: " + said(t));
                need(!t.BaseMeasured && t.AdvisedBase > 23.5 && t.AdvisedBase < 24.1,"the estimated base at Quality: " + said(t));
                var g = GraphicsSettings.Defaults(); g.Recommend(t);
                var game = new GameEntry { console = "series-s" }; var p = new Preferences();
                var offered = Optimizer.Proposals(t,g);
                need(offered.Count == 2,"two proposals: " + keys(offered));
                var mode = offered[0]; var fg = offered[1];
                need(mode.Key == "upscalerMode" && mode.Proposal && (string)mode.Now == "quality" && (string)mode.Picked == "performance" && mode.Reason == "estimated"
                    && mode.Target == 30 && mode.BaseFps > 28.0 && mode.BaseFps < 28.5,"Performance, its estimated base: " + mode.Picked + " " + mode.BaseFps);
                need(fg.Key == "frameGeneration" && fg.Proposal && (string)fg.Picked == "2x" && fg.Reason == "display" && Math.Abs(fg.BaseFps - t.AdvisedBase) < 1e-9
                    && fg.Bases != null && fg.Bases["performance"] == mode.BaseFps,"x2, the base at Quality: " + fg.Picked + " " + fg.BaseFps);
                var all = Optimizer.Diff(t,g,game,p,false);
                need(!all.Any(c => c.Proposal || c.Key == "upscalerMode" || c.Key == "frameGeneration"),"Apply all: " + keys(all));
                var before = Optimizer.Remember(g,game,p);
                Optimizer.Apply(new[]{ mode, new TuneChange { Key = "upscalerMode", Now = "quality", Picked = t.DlssMode } },t,g,game,p,false);
                need(g.DlssMode == "performance","the proposal wins over the picked mode: " + g.DlssMode);
                Optimizer.Apply(new[]{ fg },t,g,game,p,false);
                need(g.FrameGeneration == "2x" && g.TextureDetail == 1,"x2 applied when ticked, nothing else: " + g.FrameGeneration);
                Optimizer.Undo(before,g,game,p);
                need(g.DlssMode == "quality" && g.FrameGeneration == "off","undone: " + g.DlssMode + " " + g.FrameGeneration);
                g.DlssMode = "performance"; g.FrameGeneration = "2x";
                need(Optimizer.Proposals(t,g).Count == 0,"held already: " + keys(Optimizer.Proposals(t,g)));
            });

            part("6gb",() => {
                var t = tuned(pc("NVIDIA GeForce RTX 2060",6,16));
                var g = GraphicsSettings.Defaults(); g.Recommend(t);
                need(t.SixGb && t.TwoX && t.DlssMode == "performance" && t.AdvisedBase < 28.5 && Optimizer.Proposals(t,g).Count == 0,
                    "6 GB, in Performance from the start, no memory for x2: " + keys(Optimizer.Proposals(t,g)) + " (" + said(t) + ")");
            });

            part("12gb",() => {
                foreach (var h in new[]{ pc("NVIDIA GeForce RTX 3060",12,16), pc("NVIDIA GeForce RTX 4070",12,32) }) {
                    var t = tuned(h);
                    var g = GraphicsSettings.Defaults(); g.Recommend(t);
                    need(t != null && t.VideoGiB == 12 && Optimizer.Proposals(t,g).Count == 0,h.Preferred.name + " 12 GB: " + keys(Optimizer.Proposals(t,g)) + " (" + said(t) + ")");
                }
                var low = tuned(pc("NVIDIA GeForce RTX 3060",12,16));
                need(low.AdvisedBase < 28.5,"the 12 GB case is under the floor: " + said(low));
            });

            part("measured",() => {
                var held = Tuning.For(rtx4060(),true,true); held.AfterGame(measure(31)); held.FitOutput(1920,1080);
                var g = GraphicsSettings.Defaults(); g.Recommend(held);
                need(held.BaseMeasured && held.AdvisedBase >= 28.5 && held.DlssMode == "quality" && Optimizer.Proposals(held,g).Count == 0,
                    "a measured base of 31: " + keys(Optimizer.Proposals(held,g)) + " (" + said(held) + ")");
                var slow = Tuning.For(rtx4060(),true,true); slow.AfterGame(measure(22)); slow.FitOutput(1920,1080);
                var gs = GraphicsSettings.Defaults(); gs.Recommend(slow);
                var offered = Optimizer.Proposals(slow,gs);
                need(slow.BaseMeasured && offered.Count == 2 && (string)offered[0].Picked == "performance" && offered[0].Reason == "measured" && slow.FrameGeneration == "off",
                    "a measured base of 22: " + keys(offered) + " (" + said(slow) + ")");
            });

            part("switch",() => {
                var t = tuned(rtx4060());
                var g = GraphicsSettings.Defaults(); g.Recommend(t);
                Environment.SetEnvironmentVariable(Optimizer.ProposalsSwitch,"0");
                try {
                    need(Optimizer.Proposals(t,g).Count == 0,"switched off: " + keys(Optimizer.Proposals(t,g)));
                } finally { Environment.SetEnvironmentVariable(Optimizer.ProposalsSwitch,null); }
                need(Optimizer.Proposals(t,g).Count == 2,"on again");
            });

            part("firstStart",() => {
                var files = new List<string>();
                var tables = new List<string>();
                foreach (string value in new[]{ null, "0" }) {
                    Environment.SetEnvironmentVariable(Optimizer.ProposalsSwitch,value);
                    try {
                        var t = tuned(rtx4060());
                        tables.Add(said(t));
                        need(t.DlssMode == "quality" && t.FrameGeneration == "off" && t.TextureDetail == 1 && t.Resolution == "1920x1080","Tuning.For (" + value + "): " + said(t));
                        var shell = SmallShell(home,"en",rtx4060());
                        Func<string,GraphicsSettings> with = id => { var g = GraphicsSettings.Defaults(); GraphicsPresets.Write(GraphicsPresets.Find(id),g,shell.PcFor(g)); return g; };
                        var seriesS = with(GraphicsPresets.Balanced); var ultra = with(GraphicsPresets.Quality);
                        need(seriesS.Upscaler == "off" && seriesS.FrameGeneration == "off" && seriesS.TextureDetail == 0 && seriesS.ConsoleRequest == "series-s" && seriesS.TitleSettings.Count == 0,
                            "the preset Series S on 8 GB (" + value + "): " + seriesS.Upscaler + " " + seriesS.FrameGeneration + " " + seriesS.TextureDetail);
                        need(ultra.Upscaler == "dlss" && ultra.DlssMode == "quality" && ultra.FrameGeneration == "2x" && ultra.TextureDetail == 0,
                            "the preset Ultra (" + value + "): " + ultra.DlssMode + " " + ultra.FrameGeneration + " " + ultra.TextureDetail);
                        shell.demoGraphics = null;
                        shell.ApplyTuning(shell.Tuned,true);
                        var first = shell.demoGraphics;
                        need(first != null && first.Upscaler == "dlss" && first.DlssMode == "quality" && first.FrameGeneration == "off" && first.TextureDetail == 1,
                            "the first start (" + value + "): " + (first == null ? "nothing" : first.Upscaler + " " + first.DlssMode + " " + first.FrameGeneration + " " + first.TextureDetail));
                        string dir = Path.Combine(home,"fresh-" + (value ?? "on"));
                        if (Directory.Exists(dir)) Directory.Delete(dir,true);
                        Directory.CreateDirectory(dir);
                        shell.RecommendFresh(dir,shell.current);
                        var made = GraphicsSettings.Load(dir);
                        need(made.Upscaler == "dlss" && made.DlssMode == "quality" && made.FrameGeneration == "2x" && made.TextureDetail == 0 && made.Resolution == "2560x1440",
                            "the first start's file (" + value + "): " + made.Upscaler + " " + made.DlssMode + " " + made.FrameGeneration + " " + made.TextureDetail + " " + made.Resolution);
                        var json = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(GraphicsSettings.PathIn(dir)));
                        files.Add(String.Join(";",json.Keys.Where(k => k != "updated_at" && k != "updated_by").OrderBy(k => k,StringComparer.Ordinal)
                            .Select(k => k + "=" + Files.Json.Serialize(json[k]))));
                    } finally { Environment.SetEnvironmentVariable(Optimizer.ProposalsSwitch,null); }
                }
                need(tables[0] == tables[1],"Tuning.For the same either way: " + tables[0] + " / " + tables[1]);
                need(files[0] == files[1],"the first start's file the same either way");
            });
        } finally { Environment.SetEnvironmentVariable(Optimizer.ProposalsSwitch,was); }
        if (failed.Count > 0) throw new InvalidOperationException("small38: " + String.Join(" | ",failed));
        Console.WriteLine("small38: Performance and x2 proposed on an 8 GB card under its target, out of what is applied by itself, applied when taken and undone; none on 6 GB, on 12 GB, "
            + "on a measured base that holds, or switched off; the first start and the presets Balanced and Performance the same either way");
    }
    static Shell SmallShell(string home,string code,Hardware h) {
        var p = new Preferences { onboarded = true, language = code };
        var shell = new Shell(home,p,true);
        Demo.Fill(p);
        shell.hardware = h;
        if (OutputShapes.Precedence()) {
            var screen = new Display { Device = @"\\.\DISPLAY1", Name = "24\" FHD", Width = 1920, Height = 1080, Refresh = 60, Dpi = 96, Primary = true,
                NativeWidth = 1920, NativeHeight = 1080 };
            screen.Sizes.Add(new KeyValuePair<int,int>(1920,1080));
            shell.displays = new List<Display>{ screen };
        }
        var game = p.library[0];
        var t = shell.Tuned;
        var g = GraphicsSettings.Defaults();
        if (t != null) {
            game.console = t.Console;
            Optimizer.Apply(Optimizer.Diff(t,g,game,p,false),t,g,game,p,false);
        }
        shell.demoGraphics = g;
        shell.current = game; shell.page = "details"; shell.detailsTab = "settings";
        shell.lastPageFailure = null;
        shell.Draw();
        if (shell.lastPageFailure != null) throw new InvalidOperationException("the game's settings page: " + shell.lastPageFailure.Message);
        return shell;
    }
}
}
