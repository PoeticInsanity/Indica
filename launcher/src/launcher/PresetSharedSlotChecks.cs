// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;

namespace Coroq {
internal static class PresetSharedSlotChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("presetSharedSlot: " + what); }
    static Dictionary<string,object> Block(Dictionary<string,object> settings,string key) {
        object value;
        return settings.TryGetValue(key,out value) ? value as Dictionary<string,object> : null;
    }
    static bool IsUltrawideShared(Dictionary<string,object> settings,bool withMonitor) {
        var display = Block(settings,"display");
        var title = Block(settings,"title_settings");
        object width, height;
        return display != null && display.Count == (withMonitor ? 6 : 5)
            && display.TryGetValue("width",out width) && Convert.ToInt32(width) == 5120
            && display.TryGetValue("height",out height) && Convert.ToInt32(height) == 1440
            && Equals(display["shape"],"32:9") && Equals(display["mode"],"borderless") && Equals(display["wide_ui"],"edges")
            && title != null && title.Count == 1 && Equals(title["resolution"],"2560x1440");
    }
    internal static void Run() {
        var now = new DateTime(2026,12,24,2,0,0,DateTimeKind.Utc);
        var settings = new Dictionary<string,object> {
            {"display",new Dictionary<string,object> { {"mode","borderless"}, {"width",5120}, {"height",1440}, {"shape","32:9"}, {"wide_ui","edges"} }},
            {"title_settings",new Dictionary<string,object> { {"resolution","2560x1440"} }} };
        Need(Presets.Refused(settings) == null,"the shared slot 5120x1440 32:9 borderless edges with title 2560x1440 is accepted");
        Need(IsUltrawideShared(Presets.Shared(settings),false),"Shared keeps display 5120x1440 32:9 borderless edges and title resolution 2560x1440 apart");
        var preset = new Presets.Preset { Name = "Ultrawide Shared", Of = GraphicsSettings.Version, Settings = settings };
        string exported = Presets.Export(preset);
        var imported = Presets.Import(exported);
        Need(imported.Name == "Ultrawide Shared" && IsUltrawideShared(imported.Settings,false),
            "Export and Import keep display 5120x1440 32:9 borderless edges and title resolution 2560x1440 apart");
        var current = new Dictionary<string,object> {
            {"format",GraphicsSettings.Format}, {"version",GraphicsSettings.Version},
            {"display",new Dictionary<string,object> { {"monitor",@"\\.\DISPLAY1"}, {"mode","windowed"}, {"width",1920}, {"height",1080}, {"shape","16:9"}, {"wide_ui","centered"} }},
            {"title_settings",new Dictionary<string,object> { {"resolution","3840x2160"} }} };
        var applied = Presets.Applied(current,imported,now);
        Need(IsUltrawideShared(applied,true),"Applied writes display 5120x1440 32:9 borderless edges and keeps title resolution 2560x1440 apart");
        Need(Equals(Block(applied,"display")["monitor"],@"\\.\DISPLAY1"),"Applied keeps this PC's monitor out of the shared slot");
        var sharedBack = Presets.Shared(Presets.Kept(applied));
        Need(IsUltrawideShared(sharedBack,false) && Presets.Refused(sharedBack) == null,"the applied shared slot is accepted again");
        var half = new Dictionary<string,object> { {"display",new Dictionary<string,object> { {"width",5120} }} };
        Need(Presets.Refused(half) != null && !Presets.Shared(half).ContainsKey("display"),"a display size without both width and height stays refused");
        var wrong = new Dictionary<string,object> { {"display",new Dictionary<string,object> { {"width",5120}, {"height",1440}, {"shape","21:9"} }} };
        Need(Presets.Refused(wrong) == null && Presets.Shared(wrong)["display"] is Dictionary<string,object> && Convert.ToInt32(Block(Presets.Shared(wrong),"display")["width"]) == 5120,
            "a 21:9 display size is carried by Shared once both width and height are given");
        var badSize = new Dictionary<string,object> { {"display",new Dictionary<string,object> { {"width",5120}, {"height",100}, {"shape","32:9"} }} };
        var badDisplay = Block(Presets.Shared(badSize),"display");
        Need(badDisplay == null || !badDisplay.ContainsKey("width") && !badDisplay.ContainsKey("height"),"an invalid width and height pair is left out of Shared");
        Console.WriteLine("presetSharedSlot: display 5120x1440 32:9 borderless wide_ui edges with title_settings.resolution 2560x1440 accepted and kept by Refused, Shared, Export, Import and Applied, display and title sizes separate");
    }
}
}
