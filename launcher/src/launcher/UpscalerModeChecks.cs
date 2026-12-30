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
            need(!String.IsNullOrWhiteSpace(name) && (code != "fr" || name == "Ultra qualité") && (code != "en" || name == "Ultra quality"),code);
            foreach (string up in new[]{"dlss","xess","fsr"}) {
                shell.demoGraphics = new GraphicsSettings { Upscaler = up, DlssMode = "quality", Resolution = "2560x1440" };
                OutputShapes.SetShape(shell.demoGraphics,"16:9");
                var now = modes();
                need(now.Label == GameMenu.Label(Setting("upscaler_mode"),code,false) && now.Labels.Length == 7 && now.Value == shell.DlssName("quality") && now.Labels[now.At + 1] == name
                    && now.Labels.Last() == custom,"quality " + code + " (" + String.Join(" | ",now.Labels) + ")");
                shell.RowPick("upscaler_mode",name);
                need(modes().Value == name && shell.demoGraphics.DlssMode == "custom" && shell.demoGraphics.RenderScale == 77 && scale().Value == shell.Percent(77),"Ultra quality, its scale under it " + code + " " + up);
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
        AdvisedModes(game,home,need);
        Console.WriteLine("scaleUltra OK");
    }

    static void AdvisedModes(string game,string home,Action<bool,string> need) {
        string path = GraphicsSettings.PathIn(game), was = Environment.GetEnvironmentVariable("COROQ_MODE_ADVISED");
        Func<object,object,string> file = (mode,advised) => Files.Json.Serialize(new Dictionary<string,object> { {"format",GraphicsSettings.Format}, {"version",1},
            {"upscaler","dlss"}, {"dlss_mode",mode}, {"recommended",new Dictionary<string,object> { {"dlss_mode",advised} }} });
        Func<object,object,string> read = (mode,advised) => { var g = GraphicsSettings.FromText(file(mode,advised)); return g.DlssMode + (g.Refused.Contains("dlss_mode") ? ", refused" : ""); };
        try {
            Environment.SetEnvironmentVariable("COROQ_MODE_ADVISED",null);
            foreach (string advised in GraphicsSettings.DlssModes.Where(m => m != "custom")) {
                need(read(null,advised) == advised,"left alone: the mode advised for the card, " + advised + " (" + read(null,advised) + ")");
                need(read("balanced",advised) == "balanced","chosen: kept beside the advice " + advised);
                need(read("a newer mode",advised) == advised + ", refused","a word not known: told, and the mode advised (" + read("a newer mode",advised) + ")");
            }
            need(GraphicsSettings.FromText(file("a newer mode","performance")).ModeAdvised() == "performance" && GraphicsSettings.FromText(file(null,"performance")).ModeAdvised() == "performance"
                && GraphicsSettings.FromText(file("balanced","performance")).ModeAdvised() == null,"the advice is said wherever it decides");
            foreach (object advised in new object[]{null,"custom","a newer mode",7}) need(read(null,advised) == "quality","no advice (" + advised + "): Quality");
            File.WriteAllText(path,file(null,"performance"));
            var kept = GraphicsSettings.Load(game);
            kept.SetTitleChoice("gamma","20"); kept.Save(game,"launcher");
            var saved = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
            need(saved.ContainsKey("dlss_mode") && saved["dlss_mode"] == null,"another choice leaves the mode alone (" + saved.Get("dlss_mode") + ")");
            CliSettings.Choose(kept,CliSettings.Find("upscaler_mode"),"quality");
            need(kept.DlssMode == "quality","chosen by the command line");
            CliSettings.Choose(kept,CliSettings.Find("upscaler_mode"),CliSettings.Rest);
            need(kept.DlssMode == "performance","put back by the command line (" + kept.DlssMode + ")");
            Func<GraphicsSettings,string> said = g => g.Written().Get("dlss_mode") as string ?? "left alone";
            need(said(kept) == "left alone","put back: the mode follows the advice again (" + said(kept) + ")");
            UpscalerModes.Choose(kept,"performance"); kept.Save(game,"launcher");
            need(said(GraphicsSettings.Load(game)) == "performance","the mode advised, chosen by the player: written, so that it stays when the advice changes (" + said(kept) + ")");
            kept.Put("dlss_mode",null); kept.Save(game,"launcher");
            need(said(GraphicsSettings.Load(game)) == "left alone","and given back: gone from the file (" + said(kept) + ")");
            var pc = new PresetPc { Lines = 1440 };
            var picked = GraphicsSettings.FromText(file(null,"quality")); GraphicsPresets.Write(GraphicsPresets.Find(GraphicsPresets.Quality),picked,pc);
            need(said(picked) == "quality","the preset Quality writes its mode, even the one advised (" + said(picked) + ")");
            var shell = SettingsWindow(home,"en");
            shell.demoGraphics = GraphicsSettings.FromText(file(null,"performance"));
            Func<SettingRow> row = () => shell.RowNow("upscaler_mode");
            string performance = shell.DlssName("performance"), quality = shell.DlssName("quality");
            need(row().Value == performance && !row().Changed,"the page: the mode advised, not marked as changed (" + row().Value + ")");
            Func<bool> follows = () => row().Notes.Contains(GameMenu.Format(shell.M("menu.mode.advised"),performance));
            need(follows(),"the page says that the mode follows the advice (" + String.Join(" / ",row().Notes) + ")");
            shell.RowPick("upscaler_mode",quality);
            need(row().Value == quality && row().Resets && !follows(),"another mode: changed, and it can be put back");
            row().Reset();
            need(row().Value == performance && !row().Changed && follows() && said(shell.demoGraphics) == "left alone","put back: the mode advised (" + row().Value + ", " + said(shell.demoGraphics) + ")");
            Environment.SetEnvironmentVariable("COROQ_MODE_ADVISED","0");
            need(read(null,"performance") == "quality" && read("balanced","performance") == "balanced","the switch: Quality on every card");
            shell.demoGraphics = GraphicsSettings.FromText(file(null,"performance"));
            need(row().Value == quality && !follows(),"the switch: nothing follows the advice (" + row().Value + ")");
        } finally { Environment.SetEnvironmentVariable("COROQ_MODE_ADVISED",was); }
    }
}
}
