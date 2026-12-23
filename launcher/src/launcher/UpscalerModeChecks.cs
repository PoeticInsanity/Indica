// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void UltraQualityChecks(string root,string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("scaleUltra: " + what); };
        string game = Directory.CreateDirectory(Path.Combine(root,"scale")).FullName;
        string path = GraphicsSettings.PathIn(game);
        var defaults = GraphicsSettings.Defaults();
        need(defaults.DlssMode == "quality" && !defaults.RenderScale.HasValue,"profile");
        need(!UpscalerModes.Fits(new[]{7680,4320}) && UpscalerModes.Fits(new[]{3840,2160}),"tile limit");
        need(!GraphicsSettings.DlssModes.Contains(UpscalerModes.Ultra),"wire vocabulary");
        foreach (string up in new[]{"dlss","xess","fsr"}) {
            var fields = new Dictionary<string,object> { {"format",GraphicsSettings.Format},{"version",1},
                {"upscaler",up},{"dlss_mode","quality"},{"updated_by","overlay"},{"future",42} };
            Action write = () => File.WriteAllText(path,Files.Json.Serialize(fields));
            write();
            var g = GraphicsSettings.Load(game);
            need(UpscalerModes.Selected(g) == "quality" && !g.RenderScale.HasValue,"legacy " + up);
            need(UpscalerModes.Choices(g).SequenceEqual(new[]{"dlaa","ultra_quality","quality","balanced",
                "performance","ultra_performance","custom"}),"order " + up);
            UpscalerModes.Choose(g,UpscalerModes.Ultra);
            g.Save(game,"launcher");
            var saved = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
            need((string)saved["dlss_mode"] == "custom" && (int)saved["render_scale"] == 77,"wire 77");
            need((int)saved["future"] == 42 && (string)saved["upscaler"] == up,"unrelated keys");
            Console.WriteLine("scale-file " + up + " " + Convert.ToBase64String(File.ReadAllBytes(path)));
            saved["updated_by"] = "overlay";
            string returned = Files.Json.Serialize(saved);
            need(UpscalerModes.Selected(GraphicsSettings.FromText(returned)) == UpscalerModes.Ultra,"F10 " + up);
            g = GraphicsSettings.Load(game);
            need(UpscalerModes.Selected(g) == UpscalerModes.Ultra,"reload " + up);
            foreach (string standard in GraphicsSettings.DlssModes.Where(m => m != "custom")) {
                UpscalerModes.Choose(g,standard);
                need(UpscalerModes.Selected(g) == standard && g.RenderScale == 77,"inactive scale " + standard);
            }
            fields["dlss_mode"] = "custom";
            foreach (int percent in Enumerable.Range(33,68)) {
                fields["render_scale"] = percent;
                write();
                g = GraphicsSettings.Load(game);
                need(g.RenderScale == percent && UpscalerModes.Selected(g) == (percent == 77 ? UpscalerModes.Ultra : "custom"),up + " " + percent);
            }
            foreach (object bad in new object[]{32,101,77.5,"77",null}) {
                fields["render_scale"] = bad;
                write();
                g = GraphicsSettings.Load(game);
                need(g.RenderScale == null && UpscalerModes.Selected(g) == "custom","invalid scale");
            }
        }

        string previous = Environment.GetEnvironmentVariable("COROQ_SCALE_ULTRAQ");
        try {
            Environment.SetEnvironmentVariable("COROQ_SCALE_ULTRAQ","0");
            var old = new GraphicsSettings { Upscaler = "dlss", DlssMode = "custom", RenderScale = 77 };
            need(UpscalerModes.Choices(old).SequenceEqual(GraphicsSettings.DlssModes) && UpscalerModes.Selected(old) == "custom","switch");
            UpscalerModes.Choose(old,"custom");
            need(old.RenderScale == 77,"retained stop");
            old.DlssMode = "quality";
            UpscalerModes.Choose(old,UpscalerModes.Ultra);
            need(old.DlssMode == "quality","hidden choice");
        } finally { Environment.SetEnvironmentVariable("COROQ_SCALE_ULTRAQ",previous); }

        foreach (string code in Locale.Codes) {
            var shell = SettingsWindow(home,code);
            Func<SettingRow> modes = () => shell.RowNow("upscaler_mode"), scale = () => shell.RowNow("render_scale");
            string name = GameMenu.Texts(code)["choice.ultra_quality"], custom = GameMenu.Choice("custom",code);
            need(!String.IsNullOrWhiteSpace(name) && (code != "fr" || name == "Ultra qualité") && (code != "en" || name == "Ultra Quality"),code);
            foreach (string up in new[]{"dlss","xess","fsr"}) {
                shell.demoGraphics = new GraphicsSettings { Upscaler = up, DlssMode = "quality", Resolution = "2560x1440" };
                OutputShapes.SetShape(shell.demoGraphics,"16:9");
                var now = modes();
                need(now.Label == GameMenu.Label(Setting("upscaler_mode"),code,false) && now.Labels.Length == 7 && now.Value == shell.DlssName("quality") && now.Labels[now.At + 1] == name
                    && now.Labels.Last() == custom,"quality " + code + " (" + String.Join(" | ",now.Labels) + ")");
                shell.RowPick("upscaler_mode",name);
                need(modes().Value == name && shell.demoGraphics.DlssMode == "custom" && shell.demoGraphics.RenderScale == 77 && scale().Value == shell.Percent(77),"Ultra Quality, its scale under it " + code + " " + up);
                need(modes().Facts.Any(f => f[0] == name && f[1] == "1968\u00A0×\u00A01104" && f[2] != null) && shell.RowSaid("upscaler_mode").Contains("1968\u00A0×\u00A01104"),
                    "size " + code + " " + up + " (" + String.Join(" | ",modes().Facts.Select(f => f[0] + " " + f[1])) + ")");
                shell.RowPick("upscaler_mode",custom);
                need(modes().Value == custom && scale().Label == GameMenu.Label(Setting("render_scale"),code,false) && scale().Value == shell.Percent(75) && shell.demoGraphics.RenderScale == 75,"custom default");
                shell.RowPick("render_scale",shell.Percent(76));
                need(modes().Value == custom && scale().Value == shell.Percent(76) && shell.demoGraphics.RenderScale == 76,"custom below");
                shell.RowPick("render_scale",shell.Percent(77));
                need(modes().Value == name && scale().Value == shell.Percent(77) && shell.demoGraphics.RenderScale == 77,"slider 77");
                shell.RowPick("render_scale",shell.Percent(78));
                need(modes().Value == custom && scale().Value == shell.Percent(78) && shell.demoGraphics.RenderScale == 78,"custom above");
            }
        }
        Console.WriteLine("scaleUltra OK");
    }
}
}
