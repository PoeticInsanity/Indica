// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using Microsoft.Win32;
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;
using Forms = System.Windows.Forms;

namespace Coroq {
internal sealed partial class Shell {
    internal static readonly string[] GameTabs = {"overview","settings","performance","saves","mods"};
    FrameworkElement detailsSwitch, tabBody;
    FrameworkElement DetailsPage(GameEntry g) {
        if (Array.IndexOf(GameTabs,detailsTab) < 0) detailsTab = "overview";
        var page = new DockPanel { LastChildFill = true };
        var head = GameHead(g,detailsTab != "overview");
        DockPanel.SetDock(head,Dock.Top); page.Children.Add(head);
        detailsSwitch = Tabs(T("gameView"),new[]{T("gameOverview"),T("gameSettings"),T("gameTabPerformance"),T("gameTabSaves"),T("gameTabMods")},
            Array.IndexOf(GameTabs,detailsTab),i => OpenTab(g,GameTabs[i]),detailsTab == "settings" ? SameInGame() : null,GameMenuButton(g));
        DockPanel.SetDock(detailsSwitch,Dock.Top); page.Children.Add(detailsSwitch);
        switch (detailsTab) {
            case "settings": tabBody = SettingsTab(g); break;
            case "performance": tabBody = PerformanceTab(g); break;
            case "saves": tabBody = SavesTab(g); break;
            case "mods": tabBody = ModsTab(g); break;
            default: tabBody = OverviewTab(g); break;
        }
        page.Children.Add(tabBody);
        return page;
    }
    string TabKey(GameEntry g,string tab) { return "details|" + TitleKey(g) + "|" + tab; }
    FrameworkElement SameInGame() {
        const string key = "F10";
        string line = T("sameInGame",key);
        int at = line.IndexOf(key,StringComparison.Ordinal);
        var row = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        Action<string,Thickness> words = (part,margin) => { if (part.Trim().Length == 0) return; var t = Words(part.Trim(),13,18,P("Faint")); t.Margin = margin; row.Children.Add(t); };
        words(line.Substring(0,at),new Thickness(0,0,8,0));
        row.Children.Add(KeyCap(key));
        words(line.Substring(at + key.Length),new Thickness(8,0,0,0));
        AutomationProperties.SetName(row,line);
        return row;
    }
    const double CoverFrom = 750, LowWindow = 612;
    double HeroHeight { get { return Math.Round(Math.Max(264,Math.Min(620,view.Height * 0.46))); } }
    double ColumnWidth { get { return Math.Min(ContentColumn.Widest,Math.Max(0,view.Width - RailWidth - 2 * ContentColumn.Side)); } }
    FrameworkElement CoverBox(GameEntry g,double width,double height,string role,bool lifted) {
        var box = new Grid { Width = width, Height = height, VerticalAlignment = VerticalAlignment.Bottom };
        if (lifted) box.Children.Add(new Border { CornerRadius = Theme.Round(role), Background = P("Surface"), Effect = pal.Shadow(34,14,0.7), IsHitTestVisible = false });
        box.Children.Add(Theme.ClipRound(new Grid { Children = { CoverHost(g,height < 100 ? "rail" : "cover") } },role));
        box.Children.Add(new Border { CornerRadius = Theme.Round(role), BorderBrush = P("GlassEdge"), BorderThickness = new Thickness(1), IsHitTestVisible = false });
        return box;
    }
    FrameworkElement GameHead(GameEntry g,bool compact) {
        double height = compact ? 108 : HeroHeight;
        var host = new Grid { Height = height };
        var picture = PagePicture(g,height);
        host.Children.Add(picture);
        var row = new DockPanel { VerticalAlignment = VerticalAlignment.Bottom, Margin = new Thickness(0,0,0,compact ? 12 : 22) };
        bool small = !compact && view.Height < LowWindow;
        var cover = CoverBox(g,compact ? 45 : small ? 90 : 120,compact ? 60 : small ? 120 : 160,compact ? "thumb" : "control",!compact);
        cover.Margin = new Thickness(0,0,compact ? 16 : 24,0);
        DockPanel.SetDock(cover,Dock.Left); row.Children.Add(cover);
        if (!compact) {
            pageFit = delegate { host.Height = picture.Height = HeroHeight; cover.Visibility = ColumnWidth < CoverFrom ? Visibility.Collapsed : Visibility.Visible; };
            pageFit();
        }
        var title = Headline(g.Title,compact ? 22 : small ? 34 : 42,compact ? 26 : small ? 38 : 46,P("Ink"));
        title.ToolTip = demo ? Demo.Folder(g.Title) : Path.GetDirectoryName(g.path);
        var head = PlayHead(g,title,compact ? null : GameStatus(g),!compact);
        head.VerticalAlignment = compact ? VerticalAlignment.Center : VerticalAlignment.Bottom;
        row.Children.Add(head);
        host.Children.Add(new ContentColumn { Child = row });
        return host;
    }
    Button GameMenuButton(GameEntry g) {
        var b = MoreButton(Tokens.Number("control.small"));
        b.Margin = new Thickness(0,0,-9,0); b.VerticalAlignment = VerticalAlignment.Center; b.ToolTip = T("menuGame"); AutomationProperties.SetName(b,T("menuGame"));
        b.Click += delegate { Guard(delegate { OpenGameMenu(g,b); }); };
        tourTargets["menu"] = b;
        return b;
    }
    void OpenGameMenu(GameEntry g,FrameworkElement anchor) {
        string held = playing ? T("whilePlaying") : working ? T("playBusy") : null;
        var s = ShadersOf(g);
        var list = new List<MenuEntry> {
            new MenuEntry("folder-open",T("gameMenuFolder"),delegate { Reveal(Path.GetDirectoryName(g.path)); }),
            new MenuEntry("save",T("gameMenuSaves"),delegate { Reveal(prefs.ActiveData); }),
            new MenuEntry("hard-drive",T("gameMenuCache"),delegate { Reveal(prefs.ActiveCache); }),
            MenuEntry.Rule };
        var steam = SteamEntry(g);
        if (steam != null) list.Add(steam);
        list.AddRange(ShortcutEntries(g));
        list.Add(MenuEntry.Rule);
        list.Add(new MenuEntry("refresh-cw",T("gameMenuAgain"),delegate { DoShaders(g,ShaderAct.Prepare); OpenShaders(g); }) {
            Off = held ?? (s.Running || s.Phase == ShaderPhase.Queued ? ShaderWord(s) : s.Offers(ShaderAct.Prepare) ? null : T("shadersUnavailable")) });
        list.Add(new MenuEntry("shield-check",T("gameMenuCheck"),delegate { CheckGameFiles(g); }) { Off = held });
        list.Add(new MenuEntry("scroll-text",T("gameMenuJournal"),delegate { if (!demo) ShowJournal(true); }));
        list.Add(MenuEntry.Rule);
        list.Add(new MenuEntry("trash",T("gameMenuRemove"),delegate { Remove(g); }) { Danger = true, Off = held ?? (g == warmGame ? ShaderWord(s) : null) });
        OpenMenu(anchor,true,list.ToArray());
    }
    void CheckGameFiles(GameEntry g) {
        if (demo || working) return;
        var issue = CheckCopy(g);
        var row = issue != null ? null : ChecksOf(g).FirstOrDefault(c => c.Key == "gameFiles");
        if (issue == null && (row == null || row.State == CheckState.Ok)) Say(T("gameFilesSound"));
        else Toast(T("gameFilesWrong"),issue != null ? locale.Error(issue) : (row.Value + "\n" + row.Advice).Trim(),"error",Btn(T("chooseFolder"),AddGamesDialog,"Button"));
        SayPlay(); RefreshRail();
    }
    FrameworkElement OverviewTab(GameEntry g) {
        var body = new StackPanel();
        if (lastCrash != null && lastCrash.Game == g) body.Children.Add(CrashStrip(lastCrash));
        AddPageFileNotice(body,true);
        var asked = new Func<FrameworkElement>[]{ ForeignStrip, () => SettingsWarningStrip(g), () => OutputStrip(g), () => VramStrip(g), () => FgBaseStrip(g), () => HeavyStrip(g) }.Select(f => f()).FirstOrDefault(x => x != null);
        if (asked != null) { asked.Margin = new Thickness(0,0,0,16); body.Children.Add(asked); }
        body.Children.Add(ShaderPane(g));
        body.Children.Add(GameFacts(g));
        var panes = Panes(body);
        PicturePane(panes,g);
        PcPane(panes,g);
        body.Children.Add(ShotRow(g));
        return TabView(TabKey(g,"overview"),body);
    }
    readonly Dictionary<string,double> scrollKept = new Dictionary<string,double>();
    void BackTo(ScrollViewer scroll,string key) {
        double at;
        if (!scrollKept.TryGetValue(key,out at) || at <= 0) { scroll.ScrollToTop(); return; }
        scroll.ScrollToTop();
        Dispatcher.BeginInvoke(new Action(delegate { scroll.ScrollToVerticalOffset(at); }),System.Windows.Threading.DispatcherPriority.Loaded);
    }
    void KeepScroll(ScrollViewer scroll,string key) {
        double at;
        if (scrollKept.TryGetValue(key,out at) && at > 0)
            scroll.Loaded += delegate { Dispatcher.BeginInvoke(new Action(delegate { scroll.ScrollToVerticalOffset(at); }),System.Windows.Threading.DispatcherPriority.Loaded); };
        scroll.ScrollChanged += delegate { if (scroll.IsLoaded && scroll.IsVisible) scrollKept[key] = scroll.VerticalOffset; };
    }
    void GameOptions(Panel column,GameEntry g) {
        var card = Card(column,T("launchOptions"),null);
        string session = SessionConsoleOf(g), next = NextConsoleOf(g);
        Row(card,T("consoleProfile"),ConsolesDiffer(session,next) ? T("consoleThisSession",ConsoleName(session)) : null,Segmented(T("consoleProfile"),
            new[]{T("seriesX"),T("seriesS")},next == "series-s" ? 1 : 0,i => { ChooseConsole(g,GameEntry.Consoles[i]); RenderPage(false); }));
        Row(card,T("preload"),T("preloadHint"),Switch(T("preload"),g.preload && Product.PreloadAllowed,Product.PreloadAllowed,
            on => { g.preload = on; Persist(); }));
        if (demo || HasMods(g)) {
            var once = Btn(T("playWithoutMods"),delegate { PlayWithoutMods(g); },"Button",Icons.Of("puzzle"));
            WhilePlaying(once);
            Row(card,T("modsOnce"),T("modsOnceHint"),once);
        }
        ChangedRow(card,g);
    }
    Crash lastCrash;
    FrameworkElement CrashStrip(Crash crash) {
        return Warning(T("lastCrashStrip",Lowered(T(crash.AloneKey,crash.Status))),T("crashSee"),delegate { ShowReport(crash); },delegate { lastCrash = null; RenderPage(false); },"Danger");
    }
    internal static int[] PanelSize(Display d) {
        if (d == null) return null;
        return d.NativeWidth > 0 && d.NativeHeight > 0 ? new[]{ d.NativeWidth, d.NativeHeight } : new[]{ d.Width, d.Height };
    }
    readonly HashSet<string> outputClosed = new HashSet<string>();
    FrameworkElement OutputStrip(GameEntry g) {
        if (demo) return null;
        var settings = GraphicsFor(g);
        var screen = PanelSize(GameMonitor(settings));
        if (screen == null) return null;
        string console = NextConsole(settings);
        var fit = FitOffer(settings,console,screen[0],screen[1]);
        if (fit == null) return null;
        var output = OutputShapes.OutputOf(settings,console,screen[0],screen[1]);
        string closedKey = TitleKey(g) + "|" + SizeText(output) + "|" + SizeText(screen);
        if (outputClosed.Contains(closedKey)) return null;
        return Warning(T("outputPast",SizeText(output),SizeText(screen)),Held(g) ? null : T("outputFit"),delegate {
            var now = GraphicsFor(g);
            if (now.ReadOnly) return;
            now.Resolution = fit[0].ToString(System.Globalization.CultureInfo.InvariantCulture) + "x" + fit[1].ToString(System.Globalization.CultureInfo.InvariantCulture);
            now.Save(TitleHome(g),"launcher"); SharedWritten();
            LogImage("the output fitted to the screen (" + SizeText(output) + " past " + SizeText(screen) + ")",now);
            RenderPage(false);
        },delegate { outputClosed.Add(closedKey); RenderPage(false); });
    }
    bool Held(GameEntry g) { return working || (playing && playGame == g); }
    internal static void OutputStripChecks() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("outputStrip: " + what); };
        var dsr = new Display { Width = 3840, Height = 2160, NativeWidth = 2560, NativeHeight = 1440 };
        var plain = new Display { Width = 1920, Height = 1080 };
        need(PanelSize(dsr)[0] == 2560 && PanelSize(dsr)[1] == 1440 && PanelSize(plain)[0] == 1920 && PanelSize(null) == null,"the panel's own size, DSR left out");
        var mine = GraphicsSettings.Defaults(); mine.Resolution = "3840x2160";
        var fit = FitOffer(mine,"series-x",2560,1440);
        need(fit != null && fit[0] == 2560 && fit[1] == 1440,"the player's 4K on a 1440p screen: 2560x1440");
        var at1080 = FitOffer(mine,"series-x",1920,1080);
        need(at1080 != null && at1080[0] == 1920 && at1080[1] == 1080,"the player's 4K on a 1080p screen: 1920x1080");
        need(ScreenOffer(mine,"series-x",2560,1440) == null,"a size chosen: no question at Play");
        need(FitOffer(mine,"series-x",3840,2160) == null,"an output within the screen: nothing");
        var own = GraphicsSettings.Defaults();
        need(own.Resolution == null && FitOffer(own,"series-x",2560,1440) == null && ScreenOffer(own,"series-x",2560,1440) == null,
            "none chosen on a 1440p screen: no strip, no question at Play (the engine fits the output to the screen)");
        need(FitOffer(own,"series-x",1920,1080) == null && FitOffer(own,"series-s",2560,1440) == null && FitOffer(own,"series-x",3840,2160) == null,
            "none chosen: nothing on any screen");
        var small = GraphicsSettings.Defaults(); small.Resolution = "1920x1080";
        need(FitOffer(small,"series-x",2560,1440) == null,"1080p on a 1440p screen: nothing");
        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            need(l.T("outputPast","3840 × 2160","2560 × 1440").Contains("2560 × 1440") && l.T("outputFit").Length > 0,"the words in " + code);
        }
        Console.WriteLine("outputStrip: an output the player chose past the panel's own size offered the screen's; none chosen, nothing (the engine fits it); nothing changed without the click");
    }
    internal static string NotchLower(string mode) {
        switch (mode) {
            case "dlaa": return "quality";
            case "quality": return "balanced";
            case "balanced": return "performance";
            default: return null;
        }
    }
    internal static bool FgBaseLow(bool benchFg,double benchFps,string frameGenerationNow) {
        return benchFg && benchFps > 0 && benchFps < 30 && frameGenerationNow != null && frameGenerationNow != "off";
    }
    readonly HashSet<string> fgLowClosed = new HashSet<string>();
    FrameworkElement FgBaseStrip(GameEntry g) {
        if (demo) return null;
        var settings = GraphicsFor(g);
        if (!FgBaseLow(g.benchFg,g.benchFps,settings.FrameGeneration)) return null;
        string key = TitleKey(g) + "|" + g.benchAt;
        if (fgLowClosed.Contains(key)) return null;
        string lower = settings.Upscaler == "dlss" || settings.Upscaler == "fsr" ? NotchLower(settings.DlssMode) : null;
        return Warning(T("fgBaseLow"),lower == null || settings.ReadOnly || Held(g) ? null : T("fgBaseLower"),delegate {
            var now = GraphicsFor(g);
            if (now.ReadOnly) return;
            now.DlssMode = lower; now.Save(TitleHome(g),"launcher"); SharedWritten();
            LogImage("the upscaler one notch lower after a benchmark's base under 30 frames a second with frame generation",now);
            fgLowClosed.Add(key); RenderPage(false);
        },delegate { fgLowClosed.Add(key); RenderPage(false); });
    }
    readonly HashSet<string> heavyClosed = new HashSet<string>();
    static readonly string[] HeavyShots = { "details-heavy", "details-heavy-optimize" };
    static readonly string[] PcDefaultsShots = { "details-optimize-8g", "details-optimize-rx9000" };
    static readonly string[] SmallCardShots = { "details-optimize-small", "details-settings-small" };
    FrameworkElement HeavyStrip(GameEntry g) {
        var t = TunedFor(g);
        if (t == null) return null;
        var settings = GraphicsFor(g);
        var primary = Monitors().FirstOrDefault(m => m.Primary);
        int display = settings.DisplayNumber("height") ?? (primary != null ? primary.Height : 0);
        double? lastFps = null;
        if (!demo) {
            var engine = FrameGen.FromFile(Path.Combine(TitleHome(g),"capabilities.json"));
            if (engine != null && engine.FromEngine) lastFps = engine.Measured != null ? engine.Measured.Median : engine.BaseFps;
        }
        string why = Optimizer.Heavier(t,settings,display,lastFps,NextConsole(settings));
        if (why == null) return null;
        string closedKey = TitleKey(g) + "|" + why;
        if (heavyClosed.Contains(closedKey)) return null;
        var output = OutputOf(settings);
        string detail = why == "slow" ? T("heavySlow",lastFps.Value.ToString("0",locale.Culture)) : T("heavyNative",output[0] + " × " + output[1]);
        return Warning(detail,Held(g) ? null : T("optOpen"),delegate { if (current == g) ShowOptimize(t); },delegate { heavyClosed.Add(closedKey); RenderPage(false); });
    }
    Button ExportButton() {
        return Btn(T("exportDiagnostics"),delegate { ShowReport(null); },"Button","\uE9D9");
    }
}
}
