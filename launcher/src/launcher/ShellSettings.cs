// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using Forms = System.Windows.Forms;

namespace Coroq {
internal sealed partial class Shell {
    static readonly Dictionary<string,string> SectionIcons = new Dictionary<string,string> { {"general","settings"}, {"pc","cpu"}, {"storage","hard-drive"},
        {"updates","download"}, {"privacy","shield-check"}, {"agents","wand-sparkles"}, {"about","info"} };
    List<string> Sections() {
        var list = new List<string> { "general", "pc" };
        if (demo || Product.Enabled("COROQ_LAUNCHER_STORAGE") || Product.Enabled("COROQ_SAVE_HISTORY")) list.Add("storage");
        if (Product.Enabled("COROQ_LAUNCHER_UPDATES")) list.Add("updates");
        if (Diagnostics.Enabled) list.Add("privacy");
        if (AgentsOffered) list.Add("agents");
        list.Add("about");
        return list;
    }
    FrameworkElement SettingsPage() {
        var sections = Sections();
        if (!sections.Contains(section)) section = "general";
        var side = new StackPanel();
        side.Children.Add(SideSearch());
        ScrollViewer scroll = null;
        Func<string,string> place = s => "settings|" + s;
        var list = (Panel)SideList(T("settings"),sections.Select(s => SectionIcons[s]).ToArray(),sections.Select(s => T("section_" + s)).ToArray(),
            settingsQuery.Length > 0 ? -1 : sections.IndexOf(section),i => {
                bool asked = settingsQuery.Length > 0;
                if (!asked && sections[i] == section) return;
                if (!asked) scrollKept[place(section)] = scroll.VerticalOffset;
                section = sections[i];
                if (asked) settingsSearch.Text = ""; else sectionHost.Child = Section();
                Motion.Come((FrameworkElement)sectionHost.Child,6,240);
                BackTo(scroll,place(section));
            });
        settingsTabs = list;
        side.Children.Add(list);
        sectionHost = new Border { Child = Section() };
        var page = SideView(side,sectionHost,out scroll);
        scroll.ScrollChanged += delegate { if (scroll.IsLoaded && scroll.IsVisible && settingsQuery.Length == 0 && this.page == "settings") scrollKept[place(section)] = scroll.VerticalOffset; };
        if (settingsQuery.Length == 0) scroll.Loaded += delegate { BackTo(scroll,place(section)); };
        settingsSearch.TextChanged += delegate {
            scroll.ScrollToTop();
            for (int i = 0; i < sections.Count; i++) ((RadioButton)list.Children[i]).IsChecked = settingsQuery.Length == 0 && sections[i] == section;
        };
        return page;
    }
    Border sectionHost;
    FrameworkElement Section() {
        if (settingsQuery.Length > 0 && page == "settings") return SearchView();
        var panel = new StackPanel();
        BuildSection(section,panel);
        UpdateStatus();
        return panel;
    }
    void BuildSection(string which,Panel panel) {
        string kept = section;
        section = which;
        try {
            BuildSectionRows(panel);
            if (FailProbe != null && FailProbe("section:" + which)) throw new InvalidOperationException("self-test: the section " + which + " fails");
        } catch (Exception ex) { SectionFailed(panel,which,ex); }
        finally { section = kept; }
    }
    void BuildSectionRows(Panel panel) {
        switch (section) {
            case "pc": PcSection(panel); break;
            case "storage": StorageSection(panel); break;
            case "updates": UpdatesSection(panel); break;
            case "privacy": PrivacySection(panel); break;
            case "agents": AgentsSection(panel); break;
            case "about": AboutSection(panel); break;
            default: GeneralSection(panel); break;
        }
    }

    static bool WindowsCalm { get { try { return !SystemParameters.ClientAreaAnimation; } catch (Exception) { return false; } } }
    void GeneralSection(Panel panel) {
        var look = RowGroup(panel);
        if (demo || Product.Enabled("COROQ_LAUNCHER_I18N"))
            SettingLine(look,T("language"),Dropdown(T("language"),new[]{ T("system") }.Concat(Locale.Names).ToArray(),Array.IndexOf(Locale.Codes,prefs.language) + 1,
                i => KeepFocus(delegate { SetLanguage(i == 0 ? "system" : Locale.Codes[i - 1]); })),T("languageHint"));
        SettingLine(look,T("theme"),Segmented(T("theme"),new[]{ T("themeSystem"), T("dark"), T("light") },Array.IndexOf(Preferences.Themes,prefs.theme),i => {
            prefs.theme = Preferences.Themes[i]; Persist();
            bool next = ThemeDark();
            if (next != dark) { dark = next; KeepFocus(delegate { Chrome(); Draw(); }); }
        }));
        bool solid = Materials.SystemOpaque, calm = !demo && WindowsCalm;
        SettingLine(look,T("reduceTransparency"),Switch(T("reduceTransparency"),prefs.solidPanels || solid,!solid,on => {
            prefs.solidPanels = on; if (!demo) Persist(); KeepFocus(delegate { Chrome(); Draw(); });
        }),T(solid ? "setByWindows" : "reduceTransparencyHint"));
        SettingLine(look,T("reduceMotion"),Switch(T("reduceMotion"),prefs.reduceMotion || calm,!calm,on => {
            prefs.reduceMotion = on; if (!demo) Persist(); KeepFocus(Draw);
        }),calm ? T("setByWindows") : null);

        var start = RowGroup(panel);
        SettingLine(start,T("onStart"),Segmented(T("onStart"),new[]{ T("library"), T("lastPlayedGame") },Array.IndexOf(Preferences.StartPages,prefs.startPage),
            i => { prefs.startPage = Preferences.StartPages[i]; Persist(); }));
        SettingLine(start,T("minimizeWhilePlaying"),Switch(T("minimizeWhilePlaying"),!prefs.stayOpenWhilePlaying,true,on => { prefs.stayOpenWhilePlaying = !on; if (!demo) Persist(); }));
        SettingLine(start,T("consoleNewGames"),Segmented(T("consoleNewGames"),new[]{ T("seriesX"), T("seriesS") },prefs.console == "series-s" ? 1 : 0,
            i => { prefs.console = GameEntry.Consoles[i]; StreamLog(Tuning.RaiseToFloor(prefs)); Persist(); UpdateStatus(); }));

        if (PresenceConfig.Configured) PresenceRows(RowGroup(panel));
    }

    GraphicsSettings demoGraphics;
    GraphicsSettings CurrentGraphics() {
        if (demo) return demoGraphics ?? (demoGraphics = GraphicsSettings.Defaults());
        string path = GraphicsSettings.PathIn(SettingsHome);
        var g = GraphicsSettings.LoadFile(path);
        SayRefused(path,g);
        return g;
    }
    void SayRefused(string path,GraphicsSettings g) {
        if (!demo && Diagnostics.Enabled) GraphicsRefusals.Say(path,g,line => Diagnostics.LauncherLog(home,line));
    }
    void LogImage(string gesture,GraphicsSettings g) {
        if (demo || !Diagnostics.Enabled) return;
        Diagnostics.LauncherLog(home,"Game settings: " + gesture + " (upscaler " + g.Upscaler + " " + g.DlssMode + ", ray tracing " + (g.RayTracingMode ?? "default")
            + ", resolution " + (g.Resolution ?? "the game's") + ", texture detail " + g.TextureDetail + ")");
    }
    void SaveGraphics(GraphicsSettings s) {
        if (demo) demoGraphics = s;
        else try { s.Save(SettingsHome,"launcher"); } finally { SharedWritten(); }
        RefreshSection();
    }
    string DlssName(string mode) {
        if (mode == "custom") return GameMenu.Choice("custom",locale.Code);
        return mode == "dlaa" ? "DLAA" : T(mode == "quality" ? "qQuality" : mode == "balanced" ? "qBalanced" : mode == "ultra_performance" ? "qUltraPerformance" : "qPerformance");
    }
    string ModeName(string upscaler,string mode) {
        return mode == "dlaa" && !GraphicsSettings.DlssChosen(upscaler) ? M("choice.native_aa") : DlssName(mode);
    }
    bool NvidiaCard() {
        if (AdapterSettings.Enabled) return SettingsGpu != null && SettingsGpu.Nvidia;
        if (demo) return true;
        var gpu = hardware == null ? null : hardware.Preferred;
        return gpu == null || gpu.vendor == 0x10de;
    }
    bool AmdCard() {
        var gpu = hardware == null ? null : hardware.Preferred;
        return gpu != null && gpu.vendor == 0x1002;
    }

    ComboBox Choices(string name,string[] labels,int selected,Action<int> changed,bool enabled,string[] marks = null) {
        var combo = new ComboBox { MinWidth = 150, IsEnabled = enabled };
        for (int i = 0; i < labels.Length; i++) combo.Items.Add(WithMark(labels[i],marks != null && i < marks.Length ? marks[i] : null));
        combo.SelectedIndex = Math.Max(0,selected);
        AutomationProperties.SetName(combo,name);
        combo.SelectionChanged += delegate { if (combo.SelectedIndex >= 0) Guard(delegate { changed(combo.SelectedIndex); }); };
        return combo;
    }
    static string WithMark(string label,string mark) { return mark == null ? label : label + "  ·  " + mark; }

    int demoCycle = OverlayKey.F9;
    int CycleKeyNow() { return demo ? demoCycle : OverlayKey.LoadCycle(SettingsHome); }
    int demoKey = OverlayKey.Insert;
    int OverlayKeyNow() { return demo ? demoKey : OverlayKey.Load(SettingsHome); }
    string KeyName(int vk) { return vk == OverlayKey.Insert ? T("keyInsert") : OverlayKey.Name(vk); }
    string CycleKeyName(int vk) { return vk == OverlayKey.F9 ? OverlayKey.CycleName(vk) : KeyName(vk); }
    internal static bool KeyFits(string field,int vk,int other,bool held) {
        bool taken = field == "cycle_key" ? OverlayKey.CycleAllowed(vk) : OverlayKey.Offered(vk);
        return taken && !held && vk != other;
    }

    string Known(string value) { return String.IsNullOrWhiteSpace(value) ? T("unknown") : value; }
    FrameworkElement Callout(string text) {
        var row = new DockPanel();
        var icon = Glyph("\uE7BA",14,P("Amber")); icon.VerticalAlignment = VerticalAlignment.Top; icon.Margin = new Thickness(0,1,10,0);
        DockPanel.SetDock(icon,Dock.Left); row.Children.Add(icon);
        row.Children.Add(Text(text,14,P("Ink"),500));
        return new Border { CornerRadius = Theme.Round("notice"), Child = row, Background = P("AmberSoft"), Padding = new Thickness(14,10,14,11), Margin = new Thickness(0,4,0,6) };
    }

    List<ModFile> ModFiles() { return demo ? Demo.ModFiles() : Mods.Scan(Mods.Folders()); }
    void RefreshSection() {
        if (RefreshSettings()) return;
        if (sectionHost == null || (page == "details" && detailsTab != "settings")) { RenderPage(false); return; }
        var content = Section(); sectionHost.Child = content;
    }
}
}
