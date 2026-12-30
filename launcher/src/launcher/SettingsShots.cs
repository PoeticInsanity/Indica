// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    static readonly string[] SettingStates = { "game-settings-open","game-settings-shadows","game-settings-memory","game-settings-keys","game-settings-steering","game-settings-presets","game-settings-custom",
        "game-settings-undo","game-settings-changed","game-settings-waiting","game-settings-search","game-settings-search-none","game-settings-search-hidden","game-settings-amd","game-settings-fsr4","game-settings-fsr4-version","game-settings-intel","game-settings-rtx30","game-settings-small",
        "game-settings-nodxr","game-settings-newer","game-settings-warned","game-settings-binding","game-settings-save","game-settings-help","game-settings-size","game-settings-list",
        "game-settings-dlss5","game-settings-dlss5-missing","game-settings-dlss5-rtx40","game-settings-dlss5-version",
        "game-settings-flow","game-settings-flow-waiting" };
    const string SettingShotPrefix = "game-settings-", NeuralShot = "dlss5", Fsr4Shot = "fsr4", FlowShot = "flow";

    partial void SettingShots(List<string> names) {
        names.AddRange(MenuMap.Pages.Select(p => SettingShotPrefix + p.Id));
        names.AddRange(SettingStates);
    }
    void DemoCard(string name,int vendor,int gib) {
        var card = hardware.gpus[0];
        card.name = name; card.vendor = vendor; card.vram = (long)gib << 30; card.budget = card.vram - (1L << 30); card.cpu_visible = card.vram; card.device = null;
    }
    void DemoPreset(string id) {
        demoGraphics = GraphicsSettings.Defaults();
        GraphicsPresets.Write(GraphicsPresets.Find(id),demoGraphics,PcFor(demoGraphics));
    }
    partial void SettingShot(string shot,bool drawn) {
        string which = shot.Substring(SettingShotPrefix.Length);
        if (drawn) { SettingDrawn(which); return; }
        current = prefs.library[0]; page = "details"; detailsTab = "settings";
        journalSession = null; settingFolds.Clear(); settingPicked = null; barGame = null; barBefore = null; bindAction = -1; bindNote = null; demoMouse = null; prefs.streamBudget = prefs.cardBudget = 0;
        settingPage = MenuMap.Pages.Any(p => p.Id == which) ? which : MenuMap.Quick;
        if (which == "amd") DemoCard("AMD Radeon RX 9070 XT",0x1002,16);
        if (which == "intel") DemoCard("Intel Arc B580",0x8086,12);
        if (which == "rtx30") DemoCard("NVIDIA GeForce RTX 3070",0x10de,8);
        if (which == "small") DemoCard("NVIDIA GeForce RTX 4060",0x10de,8);
        if (which == "nodxr") { DemoCard("AMD Radeon RX 5700 XT",0x1002,8); hardware.gpus[0].dxr = 0; }
        DemoPreset(which == "custom" || which == "list" ? GraphicsPresets.Quality : GraphicsPresets.Balanced);
        if (which == "nodxr") demoGraphics.RayTracingMode = "off";
        if (which.StartsWith(Fsr4Shot,StringComparison.Ordinal)) {
            DemoCard("AMD Radeon RX 6700 XT",0x1002,12); demoGraphics.Upscaler = "fsr";
            demoCapabilities = Demo.GameCaps("amd",12288,"3.1.6"); Demo.SetFsr4(demoCapabilities,true,true,Fsr4Fallback.Four,"3.1.6",null);
        }
        if (which == "search-hidden") demoGraphics.Upscaler = "off";
        if (which == "custom") { demoGraphics.CrowdDensity = 60; demoGraphics.Sharpen = GraphicsSettings.Sharpens[4]; }
        if (which == "newer") demoGraphics = GraphicsSettings.FromText("{\"format\":\"coroq-graphics\",\"version\":99}");
        if (which.StartsWith(NeuralShot,StringComparison.Ordinal)) {
            DemoCard(which == "dlss5-rtx40" ? "NVIDIA GeForce RTX 4080" : "NVIDIA GeForce RTX 5080",0x10de,16);
            demoGraphics.SetSwitch("dlss_nr",which == "dlss5-rtx40" ? "off" : "on"); EngineFolderProbe = @"C:\Indica\native";
            NvidiaFiles.Imposed[NvidiaFiles.NeuralRendering] = which == NeuralShot ? NvidiaFiles.State.Verified : which == "dlss5-missing" ? NvidiaFiles.State.Missing : NvidiaFiles.State.OtherVersion;
        }
        if (which.StartsWith(FlowShot,StringComparison.Ordinal)) demoGraphics.FrameGeneration = "off";
        if (which == FlowShot + "-waiting") { demoGraphics.SetSwitch(SwitchKeys.MiddleImage,"off"); GameState("game-running",current); launchedNext = NextLaunch.Of(CurrentGraphics(),OverlayText()); }
        if (which == "warned") { hardware.gpus[0].budget = 11293L << 20; demoGraphics.VramLimit = 14336; }
        if (which == "waiting") { GameState("game-running",current); launchedNext = NextLaunch.Of(CurrentGraphics(),OverlayText()); }
        var open = which == "open" || which.StartsWith(NeuralShot,StringComparison.Ordinal) ? "advanced_upscaling" : which == "shadows" ? "shadows" : which == "memory" ? "memory" : which == "keys" || which == "binding" ? "keys" : which == "steering" ? "steering" : null;
        if (open != null) OpenDemoFold(open);
    }
    void OpenDemoFold(string id) {
        var part = MenuMap.PartOf(id);
        settingPage = part.Page.Id;
        foreach (var at in MenuMap.Path(part).Where(p => p.Fold)) settingFolds.Add(at.Id);
        settingPicked = FoldPicked + id;
    }
    void SettingDrawn(string which) {
        root.Measure(WindowSize); root.Arrange(new Rect(WindowSize)); root.UpdateLayout();
        switch (which) {
            case "open": case "shadows": case "memory": case "steering": case "keys": ShowFold(settingPicked); break;
            case "presets": OpenPresets((FrameworkElement)pane.Rows[MenuMap.Preset].View.Host,current); break;
            case "undo": PickPreset(current,PresetsFor(PcFor(CurrentGraphics())).First(p => p.Id == GraphicsPresets.Quality)); break;
            case "changed": ChangeShown("texture_detail",0); ChangeShown("ray_tracing_mode",0); OpenSettingPage("graphics"); break;
            case "waiting":
                ChangeShown("ray_tracing_mode",0); ChangeShown("texture_detail",1); OpenSettingPage("graphics");
                break;
            case "search": settingsSearch.Text = "sha"; break;
            case "search-none": settingsSearch.Text = "zzzz"; break;
            case "search-hidden": settingsSearch.Text = M("ui.render_scale"); break;
            case "binding": bindAction = 0; bindSlot = 0; RefreshSection(); ShowFold(settingPicked); break;
            case "save": AskPresetName(current); break;
            case "help": PickSetting("upscaler_mode"); break;
            case "size": OpenSettingPage("display"); PickSetting("resolution"); break;
            case "list": OpenSettingPage("graphics"); PickSetting("upscaler_mode"); ShowList(pane.Rows["upscaler_mode"].Control as ComboBox); break;
            case "small": OpenSettingPage("graphics"); break;
            case Fsr4Shot: OpenSettingPage("graphics"); PickSetting("upscaler"); break;
            case Fsr4Shot + "-version": OpenSettingPage("graphics"); PickSetting(Fsr4Fallback.Field); break;
            case FlowShot: OpenSettingPage("graphics"); PickSetting(SwitchKeys.MiddleImage); ScrollToShow(pane.Rows["reflex"].View.Host); break;
            case FlowShot + "-waiting": OpenSettingPage("graphics"); ChangeShown(SwitchKeys.MiddleImage,1); PickSetting(SwitchKeys.MiddleImage); ScrollToShow(pane.Rows["reflex"].View.Host); break;
            case NeuralShot: case "dlss5-missing": case "dlss5-rtx40": case "dlss5-version": PickSetting("dlss_nr"); ScrollToShow(pane.Rows["dlss_nr"].View.Host); break;
        }
        root.Measure(WindowSize); root.Arrange(new Rect(WindowSize)); root.UpdateLayout();
    }
    void ShowList(ComboBox box) {
        if (box == null) return;
        root.Measure(WindowSize); root.Arrange(new Rect(WindowSize)); root.UpdateLayout();
        var popup = (Popup)box.Template.FindName("PART_Popup",box);
        var list = (FrameworkElement)popup.Child;
        var at = box.TransformToVisual(overlay).Transform(new Point(0,box.ActualHeight + popup.VerticalOffset));
        popup.Child = null;
        list.MinWidth = box.ActualWidth; list.Margin = new Thickness(at.X,at.Y,0,0);
        list.HorizontalAlignment = HorizontalAlignment.Left; list.VerticalAlignment = VerticalAlignment.Top;
        overlay.Children.Add(list);
    }
    void ShowFold(string picked) {
        var shown = pane.Parts.First(p => FoldPicked + p.Part.Id == picked);
        root.UpdateLayout();
        pane.Scroll.ScrollToVerticalOffset(Math.Max(0,shown.Frame.TransformToAncestor(pane.List).Transform(new Point()).Y - 12));
    }
    void ChangeShown(string id,int at) {
        ShownRow row;
        if (pane.Rows.TryGetValue(id,out row)) ChooseSetting(row,at,false);
    }
    void ScrollToShow(FrameworkElement row) {
        if (row == null) return;
        root.Measure(WindowSize); root.Arrange(new Rect(WindowSize)); root.UpdateLayout();
        ScrollViewer scroller = null;
        for (DependencyObject up = row; up != null && scroller == null; up = VisualTreeHelper.GetParent(up)) scroller = up as ScrollViewer;
        var content = scroller == null ? null : scroller.Content as Visual;
        if (content == null || !row.IsDescendantOf(content)) return;
        double top = row.TransformToAncestor(content).Transform(new Point(0,0)).Y;
        scroller.ScrollToVerticalOffset(Math.Max(0,top + row.ActualHeight - scroller.ViewportHeight * 0.85));
        root.UpdateLayout();
    }
}
}
