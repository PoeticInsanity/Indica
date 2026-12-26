// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    GraphicsSettings ChangesOf(GameEntry g) {
        var s = GraphicsFor(g);
        var t = Tuned;
        if (!demo && t != null && !s.ReadOnly && !s.HasRecommended(t)) s.SetRecommended(t);
        return s;
    }
    bool DefaultsOffered(GameEntry g,GraphicsSettings s,int n) { return n > 0 && !s.ReadOnly && !working && !(playing && playGame == g); }
    static readonly string[] BackSections = {"mouse","steering","sticks","dualsense","prompts","on_foot","overlay","dlc"};
    static readonly string[] BackFields = {"pad.ignore_kbm","pad.bumper_yaw",GameMenu.NativeSection + ".enabled"}, PanelKeys = {"overlay.key","overlay.cycle_key"};
    static bool GoesBack(string field) { return BackFields.Contains(field) || BackSections.Contains(field.Split('.')[0]) && !PanelKeys.Contains(field); }
    int StreamRest { get { var t = Tuned; return t == null ? 0 : t.StreamBudget; } }
    List<string> ChangedIn(GameEntry g,GraphicsSettings s) {
        var names = SettingsChanged.Every(s,SettingsChanged.HeldFor(g,s));
        var n = new RowsNow { Game = g, G = s, Edit = true, Text = OverlayText() };
        names.AddRange(MenuMap.Pages.SelectMany(p => p.Parts).SelectMany(MenuMap.RowsOf).Where(GoesBack).Select(id => MakeRow(id,n)).Where(r => r != null && r.Resets).Select(r => r.Id));
        if (prefs.streamPicked && prefs.streamBudget != StreamRest) names.Add("prefs.streamBudget");
        if (prefs.cardBudget > 0) names.Add("prefs.cardBudget");
        if (!g.preload) names.Add("prefs.preload");
        return names;
    }
    readonly HashSet<string> warningsClosed = new HashSet<string>();
    FrameworkElement SettingsWarningStrip(GameEntry g) {
        var s = ChangesOf(g);
        var warnings = SettingsWarnings(s);
        if (warnings.Count == 0) return null;
        string key = TitleKey(g) + "|" + String.Join("|",warnings);
        if (warningsClosed.Contains(key)) return null;
        int n = ChangedIn(g,s).Count;
        return Warning(locale.Sentences(warnings),DefaultsOffered(g,s,n) ? T("settingsDefaults") : null,delegate { AskDefaults(g); },delegate { warningsClosed.Add(key); RenderPage(false); });
    }
    List<string> SettingsWarnings(GraphicsSettings s) {
        var list = new List<string>();
        long over = AdapterSettings.Enabled && prefs.cardBudget > 0 ? 0 : SettingsChanged.VramLimitOver(s,SettingsGpu);
        if (over > 0) list.Add(T("vramLimitOver",Size(over << 20),M("menu.prompts.auto")));
        if (SettingsChanged.AliasOffWarned(s,hardware == null ? null : hardware.ram)) list.Add(T("aliasOffWarn",M("menu.sw.auto"),Requirements.CommitNowRamGiB));
        return list;
    }
    void AskDefaults(GameEntry g) {
        Ask(T("settingsDefaults"),T("settingsDefaultsBody"),T("settingsDefaultsYes"),delegate { ResetDefaults(g); });
    }
    void ResetDefaults(GameEntry g) {
        var s = ChangesOf(g);
        if (s.ReadOnly) return;
        var names = ChangedIn(g,s);
        try {
            SettingsChanged.Reset(s,SettingsChanged.HeldFor(g,s));
            SaveFor(g,s);
            if (names.Any(GoesBack)) ResetOverlay();
            prefs.TakeStream(StreamRest); prefs.cardBudget = 0; g.preload = true;
            if (!demo) Persist();
        } finally { RefreshSection(); }
        if (!demo && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Game settings: back to the defaults, " + names.Count + " setting(s): " + String.Join(", ",names));
    }
    void ResetOverlay() {
        if (demo) { demoMouse = GameMenu.WithoutFields(DemoOverlayBase(),GoesBack); demoNativeEnabled = GameMenu.NativeKbmDefault; return; }
        try { OverlayKey.Change(SettingsHome,before => GameMenu.WithoutFields(before,GoesBack)); } finally { KeyWritten(); }
    }

    static void EveryRow(string home,Action<bool,string> need) {
        var shell = SettingsWindow(home,"en");
        shell.demoGraphics.Upscaler = "dlss"; shell.demoGraphics.DlssMode = "quality";
        shell.RowsShown(MenuMap.Quick);
        shell.ResetDefaults(shell.current);
        need(!shell.pane.Defaults.IsEnabled,"nothing to put back at first (" + String.Join(", ",shell.ChangedIn(shell.current,shell.demoGraphics)) + ")");
        int rows = 0;
        foreach (string id in MenuMap.Pages.SelectMany(p => p.Parts).SelectMany(MenuMap.RowsOf).Distinct().ToList()) {
            bool key = id.StartsWith(MenuMap.KeyRows,StringComparison.Ordinal) || id.StartsWith(MenuMap.PadRows,StringComparison.Ordinal) || PanelKeys.Contains(id);
            if (SettingsChanged.Stay.Contains(id) || key && !GoesBack(id)) continue;
            var row = shell.RowNow(id);
            if (row == null || !row.Free || row.Pick == null || row.Rest < 0) continue;
            int other = Enumerable.Range(0,row.Labels.Length).FirstOrDefault(i => i != row.At && i != row.Rest && WhyNot(row.Off,i) == null), rest = row.At;
            if (other == row.At || other == row.Rest) other = Enumerable.Range(0,row.Labels.Length).First(i => i != row.At);
            row.Pick(other);
            need(shell.pane.Defaults.IsEnabled,id + " at " + row.Labels[other] + ": it can be put back");
            shell.ResetDefaults(shell.current);
            var now = shell.RowNow(id);
            need(now != null && now.At == rest && !shell.pane.Defaults.IsEnabled,id + ": put back (" + (now == null ? "gone" : now.Value) + ", " + String.Join(", ",shell.ChangedIn(shell.current,shell.demoGraphics)) + ")");
            rows++;
        }
        need(rows > 160,"every page's rows (" + rows + ")");
        Console.WriteLine("settingsChanged (window): " + rows + " rows of the seven pages, each changed, then put back by Reset to defaults");
    }

    internal static void SettingsChangedWindowChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("settingsChanged (window): " + what); };
        var click = new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent);
        int pages = 0;
        foreach (string code in new[]{"en","fr","ru"}) {
            var p = new Preferences { onboarded = true, language = code };
            var shell = new Shell(home,p,true);
            need(shell.locale.Code == code,code + ": the page runs in " + shell.locale.Code);
            shell.hardware = Hardware.Sample();
            shell.hardware.ram = (16L << 30) - (300L << 20);
            shell.hardware.gpus[0].vram = 12L << 30; shell.hardware.gpus[0].budget = 11293L << 20;
            var game = p.library[0];
            Func<GraphicsSettings> tester = () => {
                var g = GraphicsSettings.Defaults();
                g.SetField("vram_limit_mb",12288); g.SetField("alias_share","off"); g.Reflex = "boost"; g.SetTitleChoice("directional_shadow_quality","medium");
                g.Language = code; g.ConsoleRequest = "series-s";
                return g;
            };
            string vramWarn = Tied(shell.T("vramLimitOver",shell.Size(11293L << 20),shell.M("menu.prompts.auto")));
            string aliasWarn = Tied(shell.T("aliasOffWarn",shell.M("menu.sw.auto"),Requirements.CommitNowRamGiB));
            Func<bool> vramSaid = () => LogicalTexts(shell.stage).Any(t => t != null && t.Contains(vramWarn)), aliasSaid = () => LogicalTexts(shell.stage).Any(t => t != null && t.Contains(aliasWarn));
            Func<Button> button = () => Logical(shell.stage).OfType<Button>().FirstOrDefault(b => NameOf(b) == shell.T("settingsDefaults"));
            Func<string,Button> inAsk = name => {
                var shade = shell.overlay.Children.OfType<Grid>().LastOrDefault();
                return shade == null ? null : Logical(shade).OfType<Button>().FirstOrDefault(b => NameOf(b) == name);
            };
            Func<int> changed = () => shell.ChangedIn(game,shell.demoGraphics).Count;
            Action<GraphicsSettings> draw = g => {
                shell.demoGraphics = g; shell.lastPageFailure = null;
                shell.RenderPage(false);
                pages++;
                need(shell.lastPageFailure == null,code + ": the page built" + (shell.lastPageFailure == null ? "" : " (" + shell.lastPageFailure.Message + ")"));
            };
            Action confirm = delegate { button().RaiseEvent(click); inAsk(shell.T("settingsDefaultsYes")).RaiseEvent(click); pages++; };
            shell.current = game; shell.page = "details"; shell.detailsTab = "settings";
            draw(tester());
            need(changed() == 4,code + ": tester's four settings (" + String.Join(", ",shell.ChangedIn(game,shell.demoGraphics)) + ")");
            need(button() == shell.pane.Defaults && button().IsEnabled,code + ": the button on, at the foot of the pages");
            need(vramSaid() && aliasSaid(),code + ": both warnings");
            int before = shell.overlay.Children.Count;
            button().RaiseEvent(click);
            need(shell.overlay.Children.Count == before + 1 && inAsk(shell.T("settingsDefaultsYes")) != null,code + ": the button asks");
            need(changed() == 4 && Convert.ToInt32(shell.demoGraphics.Field("vram_limit_mb")) == 12288,code + ": nothing changed while asked");
            inAsk(shell.T("cancel")).RaiseEvent(click);
            need(shell.overlay.Children.Count == before && changed() == 4,code + ": Cancel changes nothing");
            confirm();
            var after = shell.demoGraphics;
            need(shell.overlay.Children.Count == before && changed() == 0 && !button().IsEnabled,code + ": confirmed, every setting at its default, the button greyed (" + changed() + ")");
            need(after.Field("vram_limit_mb") == null && after.Field("alias_share") == null && after.Reflex == "on" && after.TitleChoice("directional_shadow_quality",new[]{"medium"}) == null,
                code + ": the four put back");
            need(after.Language == code && after.ConsoleRequest == "series-s",code + ": the language and the console asked kept");
            need(!vramSaid() && !aliasSaid(),code + ": the warnings gone");
            shell.hardware.ram = 32L << 30;
            var within = tester(); within.SetField("vram_limit_mb",8192);
            draw(within);
            need(!vramSaid() && !aliasSaid() && changed() == 4,code + ": no warning where none applies");
            var cut = tester(); MfgUnlocker.Set(cut,false);
            game.mfgFallback = new MfgFallback { at = "2026-12-09T17:20:00Z", code = 1, cause = "before_world" };
            draw(cut);
            need(changed() == 4,code + ": the launcher's cut not counted");
            confirm();
            need(Equals(shell.demoGraphics.Field(MfgUnlocker.Field),false) && game.mfgFallback != null && changed() == 0,code + ": the launcher's cut kept off by the reset, its mark kept");
            game.mfgFallback = null;
            var mine = tester(); MfgUnlocker.Set(mine,false);
            draw(mine);
            need(changed() == 5,code + ": the player's cut counted");
            confirm();
            need(shell.demoGraphics.Field(MfgUnlocker.Field) == null && MfgUnlocker.On(shell.demoGraphics) && changed() == 0,code + ": the player's cut put back on");
            shell.hardware.ram = (16L << 30) - (300L << 20);
            shell.detailsTab = "overview";
            draw(tester());
            need(vramSaid() && aliasSaid() && button() != null,code + ": the overview says both warnings with the same way back");
            confirm();
            need(changed() == 0 && !vramSaid() && !aliasSaid(),code + ": and it puts everything back too");
        }
        EveryRow(home,need);
        Console.WriteLine("settingsChanged (window): four settings away from their defaults and both warnings on the settings and on the overview, asked before anything changes, then all back,"
            + " the language and the console asked kept, the button greyed; MFG Unlocker kept off by the launcher after a crash left off, the player's own cut put back on; en, fr, ru; " + pages + " pages drawn");
    }
}
}
