// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

namespace Coroq {
internal static class PresetLibraryChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("presetLibrary: " + what); }
    internal static void Run(string root) {
        string dir = Path.Combine(root,"preset-library");
        if (Directory.Exists(dir)) Directory.Delete(dir,true);
        string home = Path.Combine(dir,"home");
        Directory.CreateDirectory(home);
        string a = "{\"format\":\"coroq-graphics\",\"version\":1,\"upscaler\":\"off\"}\n";
        string b = "{\"format\":\"coroq-graphics\",\"version\":1,\"upscaler\":\"dlss\"}\n";
        string c = "{\"format\":\"coroq-graphics\",\"version\":1,\"upscaler\":\"fsr\"}\n";
        Need(!PresetHistory.CanUndo(home,"game",a),"nothing to undo at first");
        PresetHistory.Record(home,"game",a,b,"preset one","series-x","series-s","never","always",0,1);
        Need(PresetHistory.All(home,"game").Count == 1 && PresetHistory.CanUndo(home,"game",b) && !PresetHistory.CanUndo(home,"game",c),
            "a recorded step can be undone only from the settings it wrote");
        var peek = PresetHistory.Peek(home,"game",b);
        Need(peek != null && peek.before == a && peek.after == b && peek.beforeConsole == "series-x" && peek.afterConsole == "series-s"
            && peek.beforeShaders == "never" && peek.afterShaders == "always" && peek.beforePrepared == 0 && peek.afterPrepared == 1,
            "a step keeps settings, console, shaders and prepared state");
        PresetHistory.Record(home,"game",b,c,"preset two","series-s","series-x","always","auto",1,2);
        PresetHistory.Record(home,"game",c,c,"same","series-x","series-x","auto","auto",2,2);
        Need(PresetHistory.All(home,"game").Count == 2,"an unchanged action records no step");
        var reloaded = PresetHistory.All(home,"game");
        Need(reloaded.Count == 2 && reloaded[0].after == c && reloaded[1].after == b,"history survives a fresh read, newest first");
        var top = PresetHistory.Peek(home,"game",c);
        Need(top != null && top.before == b,"second step peeks B");
        PresetHistory.Consume(top);
        Need(PresetHistory.CanUndo(home,"game",b) && !PresetHistory.CanUndo(home,"game",c),"after consume the previous step is offered");
        PresetHistory.Consume(PresetHistory.Peek(home,"game",b));
        Need(!PresetHistory.CanUndo(home,"game",a) && PresetHistory.All(home,"game").Count == 0,"undo walks all the way back");
        for (int n = 0; n < PresetHistory.Keep + 3; n++) {
            PresetHistory.Record(home,"game",n % 2 == 0 ? a : b,n % 2 == 0 ? b : a,"step " + n,"series-x","series-x","never","never",0,0);
        }
        Need(PresetHistory.All(home,"game").Count == PresetHistory.Keep,"history is capped at " + PresetHistory.Keep);
        Need(PresetHistory.All(home,"other-game").Count == 0,"games keep separate histories");

        var wide = GraphicsSettings.Defaults();
        var pc = new PresetPc();
        GraphicsPresets.Write(GraphicsPresets.Find("ps5pro"),wide,pc);
        var saved = Presets.Save(home,"Wide evening",wide.Written(),new DateTime(2026,12,25,3,0,0,DateTimeKind.Utc),"NVIDIA GeForce RTX 4090 · 24 GB · 5120x1440");
        Need(saved.Hardware == "NVIDIA GeForce RTX 4090 · 24 GB · 5120x1440","hardware note saved");
        var list = Presets.List(home);
        Need(list.Count == 1 && list[0].Hardware == saved.Hardware,"hardware note read back");
        var exported = Presets.Export(saved);
        Need(exported.Contains("\"hardware\"") && exported.Contains("5120x1440"),"hardware note exported");
        var imported = Presets.Import(exported);
        Need(imported.Hardware == saved.Hardware && imported.Name == "Wide evening","hardware note imported");
        string legacyJson = "{\"format\":\"coroq-preset\",\"version\":1,\"name\":\"Legacy\",\"graphics_version\":" + GraphicsSettings.Version.ToString(System.Globalization.CultureInfo.InvariantCulture) + ",\"settings\":{\"upscaler\":\"dlss\"}}";
        var legacy = Presets.Import(legacyJson);
        Need(legacy.Hardware == null && legacy.Name == "Legacy","a preset without a hardware note still imports");
        Need(Presets.CleanHardware("  Card\u0001 · 16 GB  ") == "Card · 16 GB" && Presets.CleanHardware("   ") == null && Presets.CleanHardware(new string('x',200)).Length == 160,
            "hardware notes are cleaned and capped");
        bool bad = false;
        try {
            Presets.Import("{\"format\":\"coroq-preset\",\"version\":1,\"name\":\"Bad\",\"graphics_version\":" + GraphicsSettings.Version.ToString(System.Globalization.CultureInfo.InvariantCulture) + ",\"settings\":{\"upscaler\":\"dlss\"},\"hardware\":7}");
        } catch (Problem) { bad = true; }
        Need(bad,"a non-text hardware note is refused");
        var en = new Locale("en");
        foreach (string code in Locale.Codes) {
            Need(!String.IsNullOrWhiteSpace(new Locale(code).T("presetHardware","Card")),"presetHardware " + code);
            Need(new Locale(code).T("presetHardware","Card").Contains("Card"),"presetHardware placeholder " + code);
        }
        Console.WriteLine("presetLibrary: multi-step history persists, walks back across restarts, ignores no-op steps and manual edits, caps at " + PresetHistory.Keep
            + "; hardware notes save/read/export/import, are cleaned and capped, refused when not text, shown in " + Locale.Codes.Length + " languages");
    }

}
}

namespace Coroq {
internal sealed partial class Shell {
    internal static void PresetLibraryWindowChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("presetLibrary (window): " + what); };
        Action<Button> click = b => b.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
        var shell = SettingsWindow(home,"en");
        shell.settingPage = MenuMap.Quick; shell.RenderPage(false);
        shell.current.console = "series-x";
        var wide = shell.QuickWidePresets().FirstOrDefault();
        need(wide != null && wide.Label == "preset.ultrawide","the contract's Ultrawide pick is found (" + (wide == null ? "none" : wide.Id + ", " + wide.Label) + ")");
        var foot = (DependencyObject)shell.pane.Guide.Parent;
        var sideButtons = LogicalAll<Button>(foot).ToList();
        need(sideButtons.All(b => NameOf(b) != shell.M("preset.ultrawide") + ", 32:9" && NameOf(b) != shell.M("preset.ultrawidemax") + ", 32:9"),
            "no Ultrawide / Ultrawide Max sidebar shortcut sits beside the pages: " + String.Join(" | ",sideButtons.Select(NameOf)));
        need(sideButtons.Count == 2 && NameOf(sideButtons[0]) == shell.T("docsGuide") && NameOf(sideButtons[1]) == shell.T("settingsDefaults"),
            "the page foot keeps only Guide and Reset (" + String.Join(" | ",sideButtons.Select(NameOf)) + ")");
        shell.PickPreset(shell.current,wide);
        need(shell.PresetName(shell.current) == shell.M("preset.ultrawide") && !shell.PresetCustom(shell.current),
            "Ultrawide still applies 32:9 through the preset picker (got " + shell.PresetName(shell.current) + ")");
        need(shell.GraphicsFor(shell.current).DisplayValue("shape") as string == "32:9","Ultrawide writes 32:9");
        var picker = GraphicsPresets.Find("quality");
        shell.PickPreset(shell.current,picker);
        need(shell.PresetName(shell.current) == shell.M("preset.ultra"),"picking another preset replaces Ultrawide");

        var own = shell.PresetsFor(shell.PcFor(shell.GraphicsFor(shell.current))).First(p => p.Own && p.Name == "1440p, evening");
        shell.PickPreset(shell.current,own);
        need(shell.PresetName(shell.current) == "1440p, evening" && shell.PresetLine(shell.current).Contains("Saved on Demo GPU · 16 GB"),
            "the selected saved preset shows its hardware note (" + shell.PresetLine(shell.current) + ")");
        click(Logical(shell.pane.Rows[MenuMap.Preset].View.Host).OfType<Button>().First());
        var texts = LogicalTexts(Logical(shell.TopLayer.Face).OfType<StackPanel>().First(p => System.Windows.Automation.AutomationProperties.GetName(p) == shell.M("preset.name")));
        shell.CloseTop();
        need(texts.Contains(shell.T("presetHardware","Demo GPU · 16 GB")),"the preset list shows the hardware note");
        shell.displays = new System.Collections.Generic.List<Display> { new Display { Device = "display", Name = "16:9", Width = 1920, Height = 1080, NativeWidth = 1920, NativeHeight = 1080, Primary = true } };
        shell.settingPage = "display"; shell.RenderPage(false);
        need(shell.pane.Wide != null && LogicalAll<UltrawidePreview>(shell.pane.Wide).Any(),"the Display page keeps its Ultrawide quick controls");
        var displayFoot = LogicalAll<Button>((DependencyObject)shell.pane.Guide.Parent).ToList();
        need(displayFoot.All(b => NameOf(b) != shell.M("preset.ultrawidemax") + ", 32:9") && displayFoot.Count == 2,
            "the Ultrawide Max sidebar shortcut is gone on Display too (" + String.Join(" | ",displayFoot.Select(NameOf)) + ")");
        var max = shell.QuickWidePresets().FirstOrDefault(p => p.Id == "ultrawidemax");
        need(max != null,"Ultrawide Max remains offered by the preset picker");
        shell.PickPreset(shell.current,max);
        need(shell.PresetName(shell.current) == shell.M("preset.ultrawidemax") && !shell.PresetCustom(shell.current) && shell.TopLayer == null,
            "Ultrawide Max is still selectable as a preset without the removed sidebar link or an unexpected dialog");
        Console.WriteLine("presetLibrary (window): Ultrawide/Ultrawide Max sidebar shortcuts removed while Guide/Reset and Display quick controls stay; Ultrawide applies 32:9 and hardware notes still show on picker and in list");
    }
}
}
