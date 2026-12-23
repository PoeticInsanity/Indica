// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static readonly string[][] PlayerSwitches = {
        new[]{"fsr_version","COROQ_FSR_VERSION","auto","4","4-light","3.1"},
        new[]{"fsr_sharpener","COROQ_FSR_SHARPENER","rcas","nis"},
        new[]{"rr_raw_shadows","COROQ_RAW_SHADOWS","off","sun","both"},
        new[]{"full_reflections","COROQ_RT_SPECULAR_FULL","off","on"},
        new[]{"xbox_light","COROQ_XBOX_LED","on","off"},
        new[]{"rumble_glow","COROQ_LED_ACCENT","on","off"},
        new[]{"player_light","COROQ_DS_PLAYER_LED","on","off"},
        new[]{"ps5_feel","COROQ_DS_PS5_FEEL","off","auto","on"},
        new[]{"ccd_placement","COROQ_CORES_CCD","ccd","split","off"},
    };

    internal static void PlayerSwitchesChecks(string root,string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("playerSwitches: " + what); };
        foreach (var one in PlayerSwitches) {
            var s = SwitchKeys.Find(one[0]);
            need(s != null && s.Env == one[1] && s.Words.SequenceEqual(one.Skip(2)),one[0] + ": its variable and words");
            foreach (string code in Locale.Codes) {
                foreach (string key in new[]{s.Label,s.Label + ".help"})
                    need(GameMenu.Tr(code,key) != key && GameMenu.Tr(code,key).Trim().Length > 0,code + ": " + key);
                foreach (string word in s.Words.Where(w => w != "on" && w != "off" && w != "auto"))
                    need(!String.IsNullOrWhiteSpace(GameMenu.Text(code,s.Label + "." + word)),code + ": " + s.Label + "." + word);
            }
        }
        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            need(l.T("mfgNative2x") != "mfgNative2x" && l.T("mfgNative2x").Contains("×2"),code + ": mfgNative2x");
        }
        need(FsrSelected("fsr","dlss") && FsrSelected("auto","fsr") && !FsrSelected("auto","dlss") && !FsrSelected("auto","xess") && !FsrSelected("dlss","fsr") && !FsrSelected("off","fsr"),
            "FSR chosen, or Auto's own");
        var arc = new Gpu { name = "Intel(R) Arc(TM) B580 Graphics", vendor = 0x8086 };
        var amd = new Gpu { name = "AMD Radeon RX 9070 XT", vendor = 0x1002 };
        need(AutoUpscaler(arc,false,true,true) == "xess" && AutoUpscaler(arc,false,true,false) == "fsr" && AutoUpscaler(amd,false,true,true) == "fsr"
            && AutoUpscaler(null,false,true,true) == "fsr" && AutoUpscaler(amd,true,true,true) == "dlss" && AutoUpscaler(arc,false,false,false) == "off",
            "Auto: DLSS, then XeSS on an Intel Arc, then FSR");

        string dir = Path.Combine(root,"player-switches"); Directory.CreateDirectory(dir);
        var g = GraphicsSettings.Defaults();
        g.SetSwitch("fsr_version","3.1"); g.SetSwitch("fsr_sharpener","nis"); g.SetSwitch("xbox_light","off"); g.SetSwitch("rr_raw_shadows","sun");
        g.Save(dir,"self-test");
        var back = GraphicsSettings.Load(dir);
        need(back.SwitchWord("fsr_version") == "3.1" && back.SwitchWord("fsr_sharpener") == "nis" && back.SwitchWord("xbox_light") == "off" && back.SwitchWord("rr_raw_shadows") == "sun" && back.Refused.Count == 0,
            "the words written and read back");
        back.SetSwitch("fsr_version","auto"); back.Save(dir,"self-test");
        var json = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(GraphicsSettings.PathIn(dir)));
        need(!json.ContainsKey("fsr_version") || json["fsr_version"] == null,"Auto written as no key");
        File.WriteAllText(GraphicsSettings.PathIn(dir),"{\"format\":\"" + GraphicsSettings.Format + "\",\"version\":1,\"fsr_version\":\"3\"}");
        need(GraphicsSettings.LoadFile(GraphicsSettings.PathIn(dir)).Refused.Contains("fsr_version"),"a version the menu does not offer refused");

        var last = new MfgReport { Loaded = false, ReasonId = "rtx40_native_2x", Reason = "words" };
        need(MfgUnlocker.Status(last,null,true,true).SequenceEqual(new[]{"mfgNative2x"}) && MfgUnlocker.Status(last,null,false,true)[0] == "mfgOffNext","the RTX 40 started at x2: its own words");

        string forcedBefore = Environment.GetEnvironmentVariable("COROQ_FSR_VERSION");
        try {
            foreach (string code in new[]{"en","fr","zh-CN"}) {
                var shell = SettingsWindow(home,code);
                Action<string,int,string> build = (gpu,vendor,upscaler) => {
                    shell.demoGraphics.Upscaler = upscaler;
                    BuildUpscaling(shell,"playerSwitches",gpu,vendor,16,null,shell.demoGraphics);
                };
                Func<string,bool> hidden = id => shell.RowNow(id) == null && !shell.pane.Rows.ContainsKey(id);
                Func<string,string> labels = id => String.Join(" | ",shell.RowNow(id).Labels);
                const string radeon = "AMD Radeon RX 7900 XTX", geforce = "NVIDIA GeForce RTX 4080";
                Environment.SetEnvironmentVariable("COROQ_FSR_VERSION",null);
                build(radeon,0x1002,"fsr");
                var ids = shell.RowsShown("graphics");
                need(ids.Count(i => i == "fsr_version") == 1 && ids.IndexOf("fsr_version") == ids.IndexOf("upscaler") + 1 && MenuMap.HomeOf("fsr_version") == MenuMap.HomeOf("upscaler"),
                    code + " FSR: its version once, right under the upscaler (" + String.Join(" | ",ids) + ")");
                var version = shell.RowNow("fsr_version");
                need(version.Label == shell.M("menu.sw.fsr_version") && version.Labels.SequenceEqual(new[]{shell.M("menu.sw.auto"),"FSR 4",shell.M("menu.sw.fsr_version.4-light"),"FSR 3.1"}) && version.Value == shell.M("menu.sw.auto"),
                    code + " FSR: Auto, FSR 4, the light FSR 4, FSR 3.1, Auto chosen (" + labels("fsr_version") + ")");
                shell.RowPick("fsr_version",shell.M("menu.sw.fsr_version.4-light"));
                need(shell.demoGraphics.SwitchWord("fsr_version") == "4-light",code + " FSR: the light FSR 4 picked (" + shell.demoGraphics.SwitchWord("fsr_version") + ")");
                need(shell.RowSaid("fsr_version").Contains(shell.M("menu.sw.fsr_version.help")),code + " FSR: its help line");
                need(shell.RowSaid("frame_generation").Contains(shell.M("ui.help.fg_other")) && !shell.RowSaid("frame_generation").Contains(shell.M("ui.help.fg")),code + " a Radeon: frame generation, not a word of Reflex");
                shell.RowPick("fsr_version","FSR 3.1");
                need(shell.demoGraphics.SwitchWord("fsr_version") == "3.1",code + " FSR: FSR 3.1 picked (" + shell.demoGraphics.SwitchWord("fsr_version") + ")");
                var sharpening = shell.RowNow("upscaler_sharpening");
                need(!ids.Contains("fsr_sharpener") && sharpening.Labels[0] == shell.M("off") && sharpening.Labels.Skip(1).Select(l => l.Split(' ')[0]).Distinct().SequenceEqual(new[]{"RCAS","NIS"}),
                    code + " FSR on a Radeon: RCAS and NIS inside the sharpening (" + labels("upscaler_sharpening") + ")");
                shell.RowPick("upscaler_sharpening",sharpening.Labels.Last());
                need(shell.demoGraphics.SwitchWord("fsr_sharpener") == "nis" && shell.demoGraphics.Sharpen == GraphicsSettings.Sharpens.Last(),code + " FSR: NIS picked with its strength");
                shell.RowPick("upscaler_sharpening",sharpening.Labels[1]);
                need(shell.demoGraphics.SwitchWord("fsr_sharpener") == "rcas" && shell.demoGraphics.Sharpen == GraphicsSettings.Sharpens[1],code + " FSR: RCAS picked with its strength");
                Environment.SetEnvironmentVariable("COROQ_FSR_VERSION","4");
                need(!shell.RowNow("fsr_version").Free && shell.RowSaid("fsr_version").Contains(GameMenu.Format(shell.M("menu.status.forced"),"COROQ_FSR_VERSION")),code + " FSR: set by COROQ_FSR_VERSION, said for the row");
                Environment.SetEnvironmentVariable("COROQ_FSR_VERSION",null);
                Func<string,bool> cardHas = key => shell.CardHas(SwitchKeys.Find(key));
                need(cardHas("fsr_version") && cardHas("fsr_sharpener"),code + " a Radeon: the FSR version to choose");
                build("Intel(R) Arc(TM) B580 Graphics",0x8086,"fsr");
                need(!cardHas("fsr_version") && cardHas("fsr_sharpener"),code + " FSR on an Arc: a version to choose only once its driver runs FSR 4");
                build(geforce,0x10de,"fsr");
                need(!cardHas("fsr_version") && cardHas("fsr_sharpener"),code + " FSR on a GeForce: a version to choose only once its driver runs FSR 4");
                need(shell.RowSaid("frame_generation").Contains(shell.M("ui.help.fg")),code + " a GeForce: frame generation turns Reflex on");
                build(geforce,0x10de,"dlss");
                need(hidden("fsr_version") && !shell.RowNow("upscaler_sharpening").Labels.Any(l => l.StartsWith("RCAS",StringComparison.Ordinal)) && MenuMap.HomeOf("rr_raw_shadows").Id == "advanced_ray_tracing",
                    code + " DLSS on a GeForce: no FSR rows (" + labels("upscaler_sharpening") + ")");
                need(shell.RowNow("rr_raw_shadows") != null && shell.RowNow("rr_raw_shadows").Labels.SequenceEqual(new[]{"off","sun","both"}.Select(w => shell.M("menu.sw.rr_raw_shadows." + w))),
                    code + " DLSS: the Ray Reconstruction shadows and their three choices");
                Action<string,string> traced = (console,mode) => {
                    shell.demoGraphics.ConsoleRequest = console; shell.demoGraphics.RayTracingMode = mode;
                    build(geforce,0x10de,"dlss"); shell.RowsShown("graphics");
                };
                foreach (string console in new[]{"series-x","series-s"}) {
                    traced(console,"dxr");
                    var reflections = shell.RowNow("full_reflections");
                    need(reflections != null && reflections.Labels.SequenceEqual(new[]{shell.M("off"),shell.M("on")}) && reflections.At == 0 && reflections.When == SettingRow.Next
                        && MenuMap.HomeOf("full_reflections").Id == "advanced_ray_tracing" && shell.RowSaid("full_reflections").Contains(shell.M("menu.sw.full_reflections.help")),
                        code + " " + console + ": the full-resolution reflections, off, at the next start, with their cost");
                    shell.RowPick("full_reflections",shell.M("on"));
                    need(shell.demoGraphics.SwitchWord("full_reflections") == "on",code + " " + console + ": turned on");
                    shell.RowPick("full_reflections",shell.M("off"));
                    traced(console,"off");
                    need(hidden("full_reflections"),code + " " + console + " without ray tracing: no full-resolution reflections");
                }
                shell.demoGraphics.ConsoleRequest = null;
                build(geforce,0x10de,"auto");
                need(hidden("fsr_version"),code + " the default on a GeForce: DLSS, no FSR version");
                build(radeon,0x1002,"off");
                need(hidden("fsr_version"),code + " the title's own: no FSR version");
                foreach (var other in new Dictionary<string,int> { {radeon,0x1002}, {geforce,0x10de}, {"Intel(R) Arc(TM) B580 Graphics",0x8086} }) {
                    build(other.Key,other.Value,"auto");
                    need(shell.RowNow("menu_fg_pause") != null && hidden("fg_motion_repair"),code + " " + other.Key + ": the pause in game menus, without the motion repair, which acts through Streamline alone");
                }
                build("NVIDIA GeForce RTX 3070",0x10de,"dlss");
                need(shell.RowNow("menu_fg_pause") != null && shell.RowNow("fg_motion_repair") != null,code + " an RTX 30 through Streamline: both");
                build(geforce,0x10de,"dlss");
                var lights = new[]{"xbox_light","rumble_glow","player_light"};
                shell.settingFolds.Clear(); shell.settingPage = "controls"; shell.RenderPage(false);
                need(lights.All(id => shell.RowNow(id) != null && MenuMap.HomeOf(id).Id == "dualsense" && !shell.pane.Rows.ContainsKey(id)),code + " controls: the light rows closed with the controller's group");
                ids = shell.RowsShown("controls");
                need(lights.All(id => ids.Contains(id) && shell.pane.Rows[id].Now.Label == shell.M("menu.sw." + id)),code + " controls: the three light rows once it opens (" + String.Join(" | ",ids) + ")");
                need(ids.Contains("ps5_feel") && shell.RowNow("ps5_feel").Labels.SequenceEqual(new[]{shell.M("off"),shell.M("menu.sw.auto"),shell.M("on")}) && shell.RowNow("ps5_feel").At == 0,
                    code + " controls: the PS5 haptics, Off, Auto or On, Off by default (" + labels("ps5_feel") + ")");
            }
        } finally { Environment.SetEnvironmentVariable("COROQ_FSR_VERSION",forcedBefore); }
        Console.WriteLine("playerSwitches: FSR version (Auto, FSR 4, the light FSR 4, FSR 3.1) with FSR alone, its sharpener with its strength, Ray Reconstruction shadows with DLSS, full-resolution reflections with ray tracing on both consoles, the controller lights,"
            + " written to graphics.json and set aside by COROQ_FSR_VERSION, the RTX 40 started at x2, in " + Locale.Codes.Length + " languages");
    }
}
}
