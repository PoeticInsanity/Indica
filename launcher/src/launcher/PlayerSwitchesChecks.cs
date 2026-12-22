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
    internal static readonly string[][] PlayerSwitches = {
        new[]{"fsr_version","COROQ_FSR_VERSION","auto","4","3.1"},
        new[]{"fsr_sharpener","COROQ_FSR_SHARPENER","rcas","nis"},
        new[]{"rr_raw_shadows","COROQ_RAW_SHADOWS","off","sun","both"},
        new[]{"xbox_light","COROQ_XBOX_LED","on","off"},
        new[]{"rumble_glow","COROQ_LED_ACCENT","on","off"},
        new[]{"player_light","COROQ_DS_PLAYER_LED","on","off"},
        new[]{"ps5_feel","COROQ_DS_PS5_FEEL","auto","on","off"},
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
            need(GameMenu.Tr(code,"menu.pad.lights") != "menu.pad.lights",code + ": menu.pad.lights");
            var l = new Locale(code,code);
            need(l.T("mfgNative2x") != "mfgNative2x" && l.T("mfgNative2x").Contains("×2"),code + ": mfgNative2x");
        }
        need(FsrSelected("fsr",true,true) && FsrSelected("auto",false,true) && !FsrSelected("auto",true,true) && !FsrSelected("dlss",false,true) && !FsrSelected("off",false,true),
            "FSR chosen, or the default where DLSS is not offered");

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
                var shell = new Shell(home,new Preferences { onboarded = true, language = code },true);
                string version = shell.M("menu.sw.fsr_version"), sharpener = shell.M("menu.sw.fsr_sharpener"), shadows = shell.M("menu.sw.rr_raw_shadows");
                string sharpen = GameMenu.Label(Setting("upscaler_sharpening"),code,false), kicker = "#" + shell.M("panel.frame_generation").ToUpper(shell.locale.Culture);
                Func<string,OptRow> row = name => Logical(shell.stage).OfType<OptRow>().FirstOrDefault(r => NameOf(r) == name);
                Func<List<string>> card = () => {
                    var rows = Logical(shell.stage).OfType<StackPanel>().FirstOrDefault(sp => sp.Children.OfType<FrameworkElement>().Any(e => (e.Tag as string) == RowTag && NameOf(e) == sharpen));
                    need(rows != null,code + ": the upscaling card");
                    return rows.Children.OfType<FrameworkElement>().Where(e => (e.Tag as string) == RowTag || (e.Tag as string) == KickerTag)
                        .Select(e => (e.Tag as string) == KickerTag ? "#" + ((TextBlock)e).Text : NameOf(e)).ToList();
                };
                Action<string,int,string,bool,int> build = (gpu,vendor,upscaler,advanced,page) => {
                    var settings = shell.demoGraphics ?? GraphicsSettings.Defaults();
                    settings.Upscaler = upscaler;
                    shell.hardware = Hardware.Sample();
                    shell.hardware.gpus[0].name = gpu; shell.hardware.gpus[0].vendor = vendor;
                    shell.demoCapabilities = null; shell.demoGraphics = settings;
                    shell.current = shell.prefs.library[0]; shell.page = "details"; shell.detailsTab = "settings"; shell.gamePage = page;
                    shell.advancedOpen.Clear(); shell.unavailableOpen.Clear();
                    if (advanced) shell.advancedOpen.Add(page);
                    shell.lastPageFailure = null;
                    shell.RenderPage(false);
                    need(shell.lastPageFailure == null,code + " " + gpu + " " + upscaler + ": the page built" + (shell.lastPageFailure == null ? "" : " (" + shell.lastPageFailure.Message + ")"));
                };
                const string radeon = "AMD Radeon RX 7900 XTX", geforce = "NVIDIA GeForce RTX 4080";
                Environment.SetEnvironmentVariable("COROQ_FSR_VERSION",null);
                shell.demoGraphics = GraphicsSettings.Defaults();
                build(radeon,0x1002,"fsr",false,1);
                var o = card();
                int at = o.IndexOf(version);
                need(at > o.IndexOf(sharpen) && at < o.IndexOf(kicker) && o.Count(n => n == version) == 1,code + " FSR: its version after the sharpening, before frame generation (" + String.Join(" | ",o) + ")");
                need(!o.Contains(sharpener) && row(sharpener) == null,code + " FSR: the sharpener left to Advanced");
                var choices = Logical(row(version)).OfType<RadioButton>().ToList();
                need(choices.Select(c => c.Content as string).SequenceEqual(new[]{shell.M("menu.sw.auto"),"FSR 4","FSR 3.1"}) && choices[0].IsChecked == true,
                    code + " FSR: Auto, FSR 4, FSR 3.1, Auto chosen (" + String.Join(" | ",choices.Select(c => c.Content as string)) + ")");
                need(Logical(row(version)).OfType<TextBlock>().Any(t => t.Text == shell.M("menu.sw.fsr_version.help")),code + " FSR: its help line");
                choices[2].IsChecked = true;
                need(shell.demoGraphics.SwitchWord("fsr_version") == "3.1",code + " FSR: FSR 3.1 picked (" + shell.demoGraphics.SwitchWord("fsr_version") + ")");
                build(radeon,0x1002,"fsr",true,1);
                need(row(sharpener) != null,code + " FSR on a Radeon: Advanced holds the sharpener");
                var two = Logical(row(sharpener)).OfType<RadioButton>().Select(c => c.Content as string).ToList();
                need(two.SequenceEqual(new[]{"RCAS","NIS"}),code + " FSR: RCAS and NIS (" + String.Join(" | ",two) + ")");
                Environment.SetEnvironmentVariable("COROQ_FSR_VERSION","4");
                build(radeon,0x1002,"fsr",false,1);
                need(PageSays(shell,GameMenu.Format(shell.M("menu.status.forced"),"COROQ_FSR_VERSION")),code + " FSR: set by COROQ_FSR_VERSION, said on the row");
                Environment.SetEnvironmentVariable("COROQ_FSR_VERSION",null);
                build(geforce,0x10de,"dlss",true,1);
                need(row(version) == null && row(sharpener) == null && row(shadows) != null,code + " DLSS on a GeForce: no FSR rows, the Ray Reconstruction shadows in Advanced");
                var three = Logical(row(shadows)).OfType<RadioButton>().Select(c => c.Content as string).ToList();
                need(three.SequenceEqual(new[]{shell.M("menu.sw.rr_raw_shadows.off"),shell.M("menu.sw.rr_raw_shadows.sun"),shell.M("menu.sw.rr_raw_shadows.both")}),
                    code + " DLSS: the shadows' three choices (" + String.Join(" | ",three) + ")");
                build(geforce,0x10de,"auto",false,1);
                need(row(version) == null,code + " the default on a GeForce: DLSS, no FSR version");
                build(radeon,0x1002,"off",false,1);
                need(row(version) == null,code + " the title's own: no FSR version");
                build(geforce,0x10de,"dlss",true,5);
                var lights = new[]{"menu.sw.xbox_light","menu.sw.rumble_glow","menu.sw.player_light"}.Select(shell.M).ToList();
                need(lights.All(n => row(n) != null),code + " controls: the three light rows in Advanced");
                need(Logical(shell.stage).OfType<TextBlock>().Any(t => t.Text == shell.M("menu.pad.lights").ToUpper(shell.locale.Culture)),code + " controls: their kicker");
                string wireless = shell.M("menu.sw.ps5_feel");
                need(row(wireless) != null && Logical(row(wireless)).OfType<RadioButton>().Select(c => c.Content as string).SequenceEqual(new[]{shell.M("menu.sw.auto"),shell.M("on"),shell.M("off")}),
                    code + " controls: the haptics over Bluetooth, Auto, On or Off, in Advanced");
                build(geforce,0x10de,"dlss",false,5);
                need(lights.All(n => row(n) == null) && row(wireless) == null,code + " controls: the light and haptics rows closed with Advanced");
            }
        } finally { Environment.SetEnvironmentVariable("COROQ_FSR_VERSION",forcedBefore); }
        Console.WriteLine("playerSwitches: FSR version (Auto, FSR 4, FSR 3.1) on the FSR card, sharpening with FSR and Ray Reconstruction shadows in Advanced, the controller lights,"
            + " written to graphics.json and set aside by COROQ_FSR_VERSION, the RTX 40 started at x2, in " + Locale.Codes.Length + " languages");
    }
}
}
