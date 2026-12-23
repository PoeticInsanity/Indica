// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal static void SharedSyncPackage(string folder) {
        foreach (var name in new[]{"streamline","xess","fsr"})
            Directory.CreateDirectory(Path.Combine(folder,name));
        File.WriteAllText(Path.Combine(folder,"streamline","nvngx_dlss.dll"),"");
        File.WriteAllText(Path.Combine(folder,"fsr",DenoiserFile),"");
    }

    internal static void SharedSyncWindowChecks(string root,string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("sharedSync (window): " + what); };
        string title = Path.Combine(root,"sync-title"); Directory.CreateDirectory(title);
        File.WriteAllText(Path.Combine(title,"MicrosoftGame.config"),
            "<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(Path.Combine(title,"title.exe"),"a stand-in, not a title");
        var p = new Preferences { onboarded = true, language = "en" };
        var shell = ShellIn(home,p);
        var game = shell.AddGame(Path.Combine(title,"title.exe"));
        string path = GraphicsSettings.PathIn(shell.TitleHome(game));
        need(File.Exists(path),"the game's own graphics.json");
        Func<Shell,string,string,bool> shows = (s,id,label) => {
            ShownRow row;
            if (!s.pane.Rows.TryGetValue(id,out row) || row.Now.Value != label) return false;
            var step = row.Control as StepControl;
            if (step != null) return step.Labels[step.At] == label;
            var picked = LogicalAll<RadioButton>(row.Control).SingleOrDefault(o => o.IsChecked == true);
            return picked != null && picked.Content as string == label;
        };

        shell.current = game;
        string original = File.ReadAllText(path);
        need(GraphicsSettings.LoadFile(path).Upscaler == "dlss","initial DLSS preference");
        shell.RowsShown("graphics");
        var stored = shell.pane.Rows["upscaler"].Now;
        need(shows(shell,"upscaler","DLSS") && stored.Set,"the stored DLSS stays, without selecting a substitute");
        if (AdapterSettings.Enabled) need(stored.Warn == shell.M("panel.nvidia_only") && shell.RowSaid("upscaler").Contains(stored.Warn),"unavailable DLSS says why");
        need(File.ReadAllText(path) == original,"opening the page preserves DLSS");
        need(stored.Free && stored.Labels.Contains("Off"),"Off available");
        shell.RowPick("upscaler","Off");
        var mine = shell.CurrentGraphics();
        need(mine.Upscaler == "off" && shows(shell,"upscaler","Off"),"Off selected and saved");
        if (AdapterSettings.Enabled) need(!shell.pane.Rows["upscaler"].Now.Labels.Contains("DLSS"),"unavailable DLSS cannot be chosen");

        var fields = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
        fields["upscaler"] = "xess"; fields["frame_rate_cap"] = 40; fields["updated_by"] = "overlay";
        ((Dictionary<string,object>)fields["title_settings"])["motion_blur"] = "off";
        Files.WriteAtomic(path,Files.Json.Serialize(fields));
        string text = File.ReadAllText(path);
        DateTime at = File.GetLastWriteTimeUtc(path);
        shell.SharedChanged();
        need(shows(shell,"upscaler","XeSS"),"F10's XeSS on the page, without a launch");
        need(shows(shell,"frame_rate","40 FPS"),"F10's cap of 40 on the frame rate's row");
        need(File.ReadAllText(path) == text && File.GetLastWriteTimeUtc(path) == at,"read again, nothing written");
        shell.RowsShown(MenuMap.Quick);
        need(shows(shell,"upscaler","XeSS") && shows(shell,"frame_rate","40 FPS"),"F10's choices on the quick settings too");
        shell.SharedChanged(); shell.SharedChanged();
        need(File.ReadAllText(path) == text && File.GetLastWriteTimeUtc(path) == at,"no loop: still nothing written");

        shell.OpenTab(game,"overview");
        Func<string,bool> summed = said => LogicalTexts(shell.stage.Child).Contains(said);
        need(!summed("×2"),"the game's Overview, frame generation off");
        fields["frame_generation"] = "2x"; fields["frame_generation_multiplier"] = 2;
        Files.WriteAtomic(path,Files.Json.Serialize(fields));
        shell.SharedChanged();
        need(summed("×2"),"F10's frame generation on the game's Overview at once");
        fields["frame_generation"] = "off";
        Files.WriteAtomic(path,Files.Json.Serialize(fields));
        shell.SharedChanged();
        need(!summed("×2"),"and off again");
        shell.RowsShown(MenuMap.Quick);

        mine.Reflex = "boost";
        shell.SaveGraphics(mine);
        var saved = GraphicsSettings.LoadFile(path);
        need(saved.Upscaler == "xess" && saved.Cap == 40 && saved.TitleSettings.Get("motion_blur") as string == "off"
            && saved.Reflex == "boost" && saved.UpdatedBy == "launcher","window save preserves F10 changes");

        shell.SharedRegenerationChecks(path,need);

        string ownRate = shell.M("menu.rate.own");
        shell.RowPick("frame_rate","60 FPS");
        shell.RowPick("frame_rate",ownRate);
        saved = GraphicsSettings.LoadFile(path);
        need(saved.MenuFrameRate == null && saved.Cap == 30 && saved.TitleFrameRate == null && shows(shell,"frame_rate",ownRate),"the game's own frame rate can be picked again");

        string beside = Path.Combine(root,"sync-title-beside"); Directory.CreateDirectory(beside);
        File.WriteAllText(Path.Combine(beside,"MicrosoftGame.config"),
            "<Game><ExecutableList><Executable Name='another.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(Path.Combine(beside,"another.exe"),"a stand-in, not a title");
        var other = shell.AddGame(Path.Combine(beside,"another.exe"));
        string theirs = GraphicsSettings.PathIn(shell.TitleHome(other));
        need(theirs != path && File.Exists(theirs),"a second game, with its own graphics.json");
        shell.current = game;
        Func<string,int> crowd = file => GraphicsSettings.LoadFile(file).CrowdDensity;
        int before = crowd(theirs);
        Motion.Still = false;
        try {
            foreach (string leave in new[]{"another game","another page of settings","another tab"}) {
                var row = shell.RowDrawn("crowd_density");
                int to = row.Now.At == 0 ? 1 : 0, was = crowd(path);
                shell.Slid(row,to);
                need(shell.sliding == row && crowd(path) == was,"a slider waits before it writes");
                if (leave == "another game") shell.Go("details",other);
                else if (leave == "another tab") shell.OpenTab(game,"saves");
                else shell.OpenSettingPage(MenuMap.Quick == shell.settingPage ? "graphics" : MenuMap.Quick);
                need(shell.sliding == null && crowd(path) != was,leave + ", at once after a slider: its value is not written");
                need(crowd(theirs) == before,leave + ", at once after a slider: its value goes to the other game");
                shell.current = game;
            }
        } finally { Motion.Still = true; }

        var view = SettingsWindow(home,"en");
        view.demoGraphics.FrameGeneration = "2x";
        view.playing = true; view.playGame = view.current; view.launchedNext = NextLaunch.Of(view.CurrentGraphics(),view.OverlayText());
        view.RowsShown("graphics");
        Func<string,bool> marked = id => LogicalTexts(view.pane.Rows[id].View.Host).Contains(view.M("menu.status.next"));
        need(!marked("dlss_preset") && !marked("reflex") && !marked("frame_generator"),"nothing changed yet: no mark");
        view.RowPick("dlss_preset","K");
        need(view.demoGraphics.DlssPreset == "k" && marked("dlss_preset"),"the DLSS model changed during a game: its mark on the page at once");
        view.RowPick("reflex",GameMenu.Choice("boost","en"));
        need(view.demoGraphics.Reflex == "boost" && !marked("reflex") && marked("dlss_preset"),"Reflex changed: live, no mark; the model's stays");
        need(view.pane.Rows["frame_generator"].Now.Labels.Contains("XeSS"),"XeSS offered as the generator");
        view.RowPick("frame_generator","XeSS");
        need(view.demoGraphics.FrameGenerator == "xess" && marked("frame_generator"),"the generator moved to XeSS: its mark, at the next start");
        view.playing = false; view.playGame = null; view.launchedNext = null; view.RefreshSection();
        need(!marked("dlss_preset") && !marked("frame_generator"),"the game over: no mark");
        need(view.pane.Rows["frame_generator"].Now.When == SettingRow.Next && view.RowSaid("frame_generator").Contains(view.M("menu.when.launch")),"XeSS chosen: the generator waits for the next launch");

        try {
            Environment.SetEnvironmentVariable("COROQ_UPSCALER","xess");
            Environment.SetEnvironmentVariable("COROQ_FRAME_GENERATOR","XeSS");
            foreach (var pair in new Dictionary<string,string> { {"upscaler","COROQ_UPSCALER"}, {"frame_generator","COROQ_FRAME_GENERATOR"} }) {
                var held = view.RowDrawn(pair.Key);
                string why = held.Now.Lock ?? "";
                need(why.Contains(pair.Value + " = XeSS") && view.RowSaid(pair.Key).Contains(why),"the variable's XeSS named on the row of " + pair.Key);
                need(!held.Now.Free && !held.Control.IsEnabled,pair.Key + " locked");
            }
        } finally {
            Environment.SetEnvironmentVariable("COROQ_UPSCALER",null);
            Environment.SetEnvironmentVariable("COROQ_FRAME_GENERATOR",null);
        }

        view.demoCapabilities = Files.Json.Deserialize<Dictionary<string,object>>("{\"format\":\"coroq-capabilities\",\"version\":1,\"upscalers\":{"
            + "\"dlss\":{\"available\":false,\"reason\":\"no RTX card\",\"reason_id\":null,\"version\":null},"
            + "\"fsr\":{\"available\":null,\"reason\":null,\"reason_id\":\"not_asked\",\"version\":null},"
            + "\"xess\":{\"available\":true,\"reason\":null,\"reason_id\":null,\"version\":\"3.0.2\"}},"
            + "\"anti_lag\":{\"available\":true,\"reason\":null,\"reason_id\":null,\"version\":null}}");
        var after = GraphicsSettings.Defaults(); after.ChooseUpscaler("xess"); view.demoGraphics = after;
        var offered = view.RowDrawn("upscaler").Now;
        need(offered.Facts.Any(f => f[0] == view.T("loadedLastSession") && f[1] == "XeSS 3.0.2") && view.RowSaid("upscaler").Contains("XeSS 3.0.2"),"XeSS's version, loaded at the last game, in the row's help");
        need(!offered.Labels.Contains("DLSS") && view.RowSaid("upscaler").Any(t => t.Contains("no RTX card")) && offered.Labels.Contains("FSR"),
            "DLSS refused with the engine's reason, FSR never asked: offered");
        view.demoGraphics.Upscaler = GraphicsSettings.Auto;
        view.RefreshSection();
        need(shows(view,"upscaler","FSR") && !view.pane.Rows["upscaler"].Now.Set,"Auto respects a DLSS refusal even on RTX");
        string oneRowBefore = Environment.GetEnvironmentVariable(LowLatency.OneRowSwitch);
        Environment.SetEnvironmentVariable(LowLatency.OneRowSwitch,"0");
        view.RefreshSection();
        if (AdapterSettings.Enabled)
            need(!view.pane.Rows.ContainsKey(AntiLagRow),"stale AMD report on NVIDIA");
        view.hardware.Preferred.vendor = 0x1002;
        view.hardware.Preferred.name = "AMD Radeon RX 7800 XT";
        view.RefreshSection();
        ShownRow lag;
        need(view.pane.Rows.TryGetValue(AntiLagRow,out lag) && lag.Now.Label == view.M("menu.antilag") && LogicalAll<CheckBox>(lag.Control).Single().IsChecked == true,
            "Anti-Lag 2 where the engine says the card takes it, on by default");
        string advice = view.T("antiLagAdvice");
        need(view.RowSaid(AntiLagRow).Contains(advice),"enabled Anti-Lag 2 shows the recovery step");
        view.RowChoose(AntiLagRow,0);
        need(!view.demoGraphics.AntiLag && Equals(view.demoGraphics.Field("anti_lag"),false),"Anti-Lag 2 turned off: false in the file");
        need(LogicalTexts(view.pane.Help).First() == view.M("menu.antilag") && !LogicalTexts(view.pane.Help).Contains(advice),"disabled Anti-Lag 2 clears the notice");
        var sample = (Dictionary<string,object>)view.demoCapabilities["anti_lag"];
        need(EngineOffer.AntiLagState(view.demoCapabilities,false) == null,"no SDK state in an older file");
        sample["state"] = "on";
        need(EngineOffer.AntiLagState(view.demoCapabilities,true) == null,"ignore a stale SDK sample");
        sample["available"] = false;
        need(EngineOffer.AntiLagState(view.demoCapabilities,false) == null,"a refused SDK cannot be on");
        sample["available"] = true;
        sample["state"] = "invalid";
        need(EngineOffer.AntiLagState(view.demoCapabilities,false) == null,"unknown SDK state");
        string previous = Environment.GetEnvironmentVariable("COROQ_ANTILAG2_STATUS");
        try {
            Environment.SetEnvironmentVariable("COROQ_ANTILAG2_STATUS",null);
            Func<string> sampled = () => { var said = view.RowSaid(AntiLagRow); int i = said.IndexOf(view.M("menu.antilag.sample")); return i < 0 ? null : said[i + 1]; };
            sample["state"] = "on";
            need(sampled() == view.M("on") && !view.demoGraphics.AntiLag,"last SDK sample separate from preference");
            view.demoGraphics.AntiLag = true;
            foreach (string state in new[]{"off","paused","pending","failed","unavailable","bypassed"}) {
                sample["state"] = state;
                sample["available"] = state != "unavailable";
                if (state == "bypassed") { sample["available"] = null; sample["reason_id"] = "not_asked"; }
                string key = state == "off" ? "off" : state == "unavailable" ? "unknown" : "menu.antilag." + state, now = sampled();
                need(now == view.M(key) + (state == "bypassed" ? " (COROQ_ANTILAG2=0)" : ""),"SDK sample " + state + " (" + now + ")");
                var toggle = LogicalAll<CheckBox>(view.pane.Rows[AntiLagRow].Control).Single();
                bool locked = state == "failed" || state == "unavailable" || state == "bypassed";
                need(toggle.IsEnabled == !locked && toggle.IsChecked == !locked && view.demoGraphics.AntiLag,"SDK control " + state);
            }
            Environment.SetEnvironmentVariable("COROQ_ANTILAG2_STATUS","0");
            sample["available"] = true; sample["state"] = "on"; sample["reason_id"] = null;
            need(view.RowDrawn(AntiLagRow) != null && sampled() == null,"SDK status hidden");
            Console.WriteLine("Anti-Lag 2 SDK samples checked");
        } finally {
            Environment.SetEnvironmentVariable("COROQ_ANTILAG2_STATUS",previous);
        }
        sample.Remove("state");
        view.hardware = Hardware.Sample();
        view.RefreshSection();
        if (AdapterSettings.Enabled)
            need(!view.pane.Rows.ContainsKey(AntiLagRow),"return to NVIDIA clears the AMD row");
        view.demoGraphics.Upscaler = GraphicsSettings.Auto;
        view.demoCapabilities["anti_lag"] = new Dictionary<string,object> { {"available",false}, {"reason","the card is not AMD's"}, {"reason_id",null} };
        view.RefreshSection();
        need(shows(view,"upscaler","FSR") && !view.pane.Rows["upscaler"].Now.Set,"Auto: the engine's choice, FSR where DLSS is refused");
        need(!view.pane.Rows.ContainsKey(AntiLagRow),"Anti-Lag 2 hidden where the engine says the card has none");
        Environment.SetEnvironmentVariable(LowLatency.OneRowSwitch,oneRowBefore);
        shell.SharedPromptChecks(need);
        Console.WriteLine("sharedSync (window): F10's XeSS and cap of 40 drawn at once by the window's reading again, nothing written, no loop; during a game the DLSS model's"
            + " and XeSS generator's marks at once, none on Reflex, none once the game is over; a variable's XeSS named on the upscaler's and the generator's rows;"
            + " the last game's XeSS version, DLSS refused with its reason, Auto's choice, Anti-Lag 2 shown and hidden by the engine's word");
    }
}
}
