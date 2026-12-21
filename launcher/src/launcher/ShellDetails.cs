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
            Array.IndexOf(GameTabs,detailsTab),i => OpenTab(g,GameTabs[i]),detailsTab == "settings" ? SameInGame() : null);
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
    double HeroHeight { get { return Math.Round(Math.Max(264,Math.Min(620,view.Height * 0.49))); } }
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
        if (!compact) pageFit = delegate { host.Height = picture.Height = HeroHeight; };
        var row = new DockPanel { VerticalAlignment = VerticalAlignment.Bottom, Margin = new Thickness(0,0,0,compact ? 12 : 22) };
        bool small = !compact && height < 300;
        var cover = CoverBox(g,compact ? 45 : small ? 90 : 120,compact ? 60 : small ? 120 : 160,compact ? "thumb" : "control",!compact);
        cover.Margin = new Thickness(0,0,compact ? 16 : 24,0);
        DockPanel.SetDock(cover,Dock.Left); row.Children.Add(cover);
        var actions = new StackPanel { Orientation = Orientation.Horizontal };
        var play = PlayButton(g,!compact);
        if (!compact) { var menu = GameMenuButton(g,play.MinHeight); menu.Margin = new Thickness(0,0,10,0); actions.Children.Add(menu); }
        actions.Children.Add(play);
        if (g == warmThenPlay) {
            Button skip;
            var ways = ThenPlayButtons(g,play.MinHeight,"GlassStyle","GlassStyle",out skip); ways.Margin = new Thickness(10,0,0,0); actions.Children.Add(ways);
        }
        var title = Headline(g.Title,compact ? 22 : small ? 34 : 42,compact ? 26 : small ? 38 : 46,P("Ink"));
        title.ToolTip = demo ? Demo.Folder(g.Title) : Path.GetDirectoryName(g.path);
        row.Children.Add(new HeadRow(title,compact ? null : GameStatus(g),actions) { VerticalAlignment = compact ? VerticalAlignment.Center : VerticalAlignment.Bottom });
        host.Children.Add(new ContentColumn { Child = row });
        return host;
    }
    FrameworkElement GameStatus(GameEntry g) {
        string reason, state, tone; bool act = false;
        var play = PlayStateOf(g,out reason);
        if (g == warmGame) { state = T("prepPill") + " " + WarmPercent(); tone = "Accent"; act = true; }
        else if (warmQueue.Contains(g)) { state = T("queued"); tone = "Faint"; act = true; }
        else if (play == PlayState.Playing) { state = T("playLive"); tone = "Teal"; }
        else if (play == PlayState.Repair || play == PlayState.Unavailable) { state = FirstLine(reason); tone = "Amber"; }
        else if (ShaderPillSays(g)) { state = ShaderLabel(g); tone = "Amber"; act = true; }
        else { state = T("readyToPlay"); tone = "Ok"; }
        var row = new DockPanel { HorizontalAlignment = HorizontalAlignment.Left };
        var dot = Dot(P(tone)); dot.Margin = new Thickness(0,0,10,0); DockPanel.SetDock(dot,Dock.Left); row.Children.Add(dot);
        var said = Words(state,14,20,dark ? P("OnArtSoft") : P("Ink")); said.ToolTip = reason ?? state;
        if (g == warmGame) warmPercents.Add(said);
        row.Children.Add(said);
        AutomationProperties.SetName(row,state);
        if (!act) return row;
        var open = new Button { Style = S("Plain"), FocusVisualStyle = S("RingSquare"), Content = row, HorizontalAlignment = HorizontalAlignment.Left };
        AutomationProperties.SetName(open,state);
        open.Click += delegate { Guard(delegate { Go("warmup"); }); };
        return open;
    }
    bool ShaderPillSays(GameEntry g) { return g.shaders != "ready" || g == warmGame || warmQueue.Contains(g) || CopyIssue(g) != null; }
    Button GameMenuButton(GameEntry g,double size) {
        var b = MoreButton(size,"GlassStyle","OnArt");
        b.ToolTip = T("menuGame"); AutomationProperties.SetName(b,T("menuGame"));
        b.Click += delegate { Guard(delegate { OpenGameMenu(g,b); }); };
        tourTargets["menu"] = b;
        return b;
    }
    void OpenGameMenu(GameEntry g,FrameworkElement anchor) {
        bool held = playing || working;
        var list = new List<MenuEntry> {
            new MenuEntry("folder-open",T("openGameFolder"),delegate { Reveal(Path.GetDirectoryName(g.path)); }),
            new MenuEntry("save",T("openSaves"),delegate { Reveal(prefs.ActiveData); }),
            new MenuEntry("hard-drive",T("openCache"),delegate { Reveal(prefs.ActiveCache); }),
            MenuEntry.Rule };
        var steam = SteamEntry(g);
        if (steam != null) list.Add(steam);
        list.AddRange(ShortcutEntries(g));
        list.Add(MenuEntry.Rule);
        list.Add(new MenuEntry("refresh-cw",T("warmAgain"),delegate { StartWarmup(g); Go("warmup"); }) {
            Off = held ? T(playing ? "whilePlaying" : "playBusy") : g == warmGame || warmQueue.Contains(g) ? T("warming") : null });
        list.Add(new MenuEntry("scroll-text",T("journalButton"),delegate { if (!demo) ShowJournal(true); }));
        list.Add(MenuEntry.Rule);
        list.Add(new MenuEntry("trash",T("removeGame"),delegate { Remove(g); }) { Danger = true, Off = held ? T(playing ? "whilePlaying" : "playBusy") : g == warmGame ? T("warming") : null });
        OpenMenu(anchor,true,list.ToArray());
    }
    FrameworkElement OverviewTab(GameEntry g) {
        var body = new StackPanel();
        AddPageFileNotice(body);
        if (lastCrash != null && lastCrash.Game == g) body.Children.Add(CrashStrip(lastCrash));
        foreach (var strip in new[]{ ForeignStrip(), OutputStrip(g), FgBaseStrip(g), HeavyStrip(g), VramStrip(g), SettingsWarningStrip(g) })
            if (strip != null) body.Children.Add(strip);
        var columns = new Columns { MinColumn = 440, Margin = new Thickness(0,body.Children.Count > 0 ? 16 : 0,0,0) };
        ShadersCard(columns,g);
        body.Children.Add(columns);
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
    void ShadersCard(Panel column,GameEntry g) {
        var card = Card(column,T("shaders"),null);
        string caption, detail = null;
        if (g == warmGame) caption = T("warming");
        else if (warmQueue.Contains(g)) caption = T("queued");
        else {
            caption = ShaderLabel(g);
            string left = LeftByPrep(g);
            detail = left ?? (g.pipelines > 0 ? T("pipelineCount",Grouped(g.pipelines)) : null);
        }
        bool busy = g == warmGame || warmQueue.Contains(g);
        var warm = busy ? Btn(T("warmup"),delegate { Go("warmup"); },"Button","\uE945")
            : Btn(T(g.shaders == "ready" ? "warmAgain" : g.shaders == "needed" && g.prepared > 0 ? "resume" : "warmUp"),delegate { StartWarmup(g); Go("warmup"); },"Button","\uE945");
        warm.IsEnabled = busy || ((demo || Precompile.Available) && !working);
        WhilePlaying(warm);
        Row(card,caption,detail,warm);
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
    void RuleRows(Panel card,GameEntry g) {
        var effective = prefs.For(g);
        var list = new StackPanel { Margin = new Thickness(0,0,0,8) };
        foreach (var rule in ProfileRule.Rules) {
            var value = rule.Value(hardware,effective);
            string inherited = Environment.GetEnvironmentVariable(rule.Key);
            if (!value.HasValue && inherited == null) continue;
            UIElement control;
            if (inherited != null) control = Text(T("environmentValue",inherited),14,P("Ink"));
            else {
                var combo = new ComboBox { Width = 96, ItemsSource = rule.Choices, SelectedItem = value.Value };
                AutomationProperties.SetName(combo,T(rule.Label));
                combo.SelectionChanged += delegate { Guard(delegate { g.profileValues[rule.Key] = (int)combo.SelectedItem; Persist(); }); };
                control = combo;
            }
            list.Children.Add(RuleLine(T(rule.Label),rule.Key,control));
        }
        card.Children.Add(new Border { CornerRadius = Theme.Round("list"), Background = P("Field"), Padding = new Thickness(16,4,12,4), Child = list, Margin = new Thickness(0,0,0,10) });
    }
    FrameworkElement RuleLine(string label,string key,UIElement control) {
        var dock = new DockPanel { Margin = new Thickness(0,7,0,7) };
        var host = new Border { Child = control, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(16,0,0,0) };
        DockPanel.SetDock(host,Dock.Right); dock.Children.Add(host);
        var text = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        text.Children.Add(Text(label,14,P("Ink"),500));
        var k = Text(key,11.5,P("Faint")); k.FontFamily = Mono; k.Margin = new Thickness(0,2,0,0); text.Children.Add(k);
        dock.Children.Add(text);
        return dock;
    }
    Crash lastCrash;
    StackPanel CrashStrip(Crash crash) {
        var strip = new Border { CornerRadius = Theme.Round("notice"), Background = P("DangerSoft"), Padding = new Thickness(16,10,10,10), Margin = new Thickness(0,16,0,0) };
        var found = new StackPanel();
        var buttons = new Flow(new[]{ Btn(T("lastCrash"),delegate { ShowReport(crash); },"Button",GlyphOf(0xE783)), DiagnoseButton(found,delegate { ShowReport(crash); }),
            Btn(T("journalButton"),delegate { if (!demo) ShowJournal(true); },"Button",GlyphOf(0xE7C3)) });
        var line = new DockPanel { VerticalAlignment = VerticalAlignment.Center };
        var mark = Glyph(GlyphOf(0xE783),15,P("Danger")); DockPanel.SetDock(mark,Dock.Left); line.Children.Add(mark);
        var words = Text(T("lastCrashStrip",Lowered(T(crash.AloneKey,crash.Status))),14,P("Ink"),500); words.Margin = new Thickness(10,0,0,0); words.TextWrapping = TextWrapping.Wrap;
        line.Children.Add(words);
        strip.Child = new SideRow(line,buttons);
        var whole = new StackPanel();
        whole.Children.Add(strip); whole.Children.Add(found);
        return whole;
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
        string sentence = T("outputPast",SizeText(output),SizeText(screen));
        var strip = new Border { CornerRadius = Theme.Round("notice"), Background = P("AmberSoft"), Padding = new Thickness(16,10,8,10), Margin = new Thickness(0,16,0,0) };
        var dock = new DockPanel();
        var buttons = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        var fitButton = Btn(T("outputFit"),delegate {
            Guard(delegate {
                var now = GraphicsFor(g);
                if (now.ReadOnly) return;
                now.Resolution = fit[0].ToString(System.Globalization.CultureInfo.InvariantCulture) + "x" + fit[1].ToString(System.Globalization.CultureInfo.InvariantCulture);
                now.Save(TitleHome(g),"launcher"); SharedWritten();
                LogImage("the output fitted to the screen (" + SizeText(output) + " past " + SizeText(screen) + ")",now);
            });
            RenderPage(false);
        },"Button",GlyphOf(0xE740));
        fitButton.IsEnabled = !working && !(playing && playGame == g); fitButton.Margin = new Thickness(10,0,0,0);
        AutomationProperties.SetName(fitButton,T("outputFit") + ", " + SizeText(fit));
        buttons.Children.Add(fitButton);
        var hide = Btn("",delegate { outputClosed.Add(closedKey); RenderPage(false); },"IconStyle",GlyphOf(0xE711));
        hide.ToolTip = T("close"); AutomationProperties.SetName(hide,T("close")); hide.Margin = new Thickness(4,0,0,0);
        buttons.Children.Add(hide);
        DockPanel.SetDock(buttons,Dock.Right); dock.Children.Add(buttons);
        var line = new DockPanel { VerticalAlignment = VerticalAlignment.Center };
        var mark = Glyph(GlyphOf(0xE7BA),15,P("Amber")); mark.VerticalAlignment = VerticalAlignment.Top; mark.Margin = new Thickness(0,2,0,0);
        DockPanel.SetDock(mark,Dock.Left); line.Children.Add(mark);
        var words = Text(sentence,14,P("Ink"),600); words.TextWrapping = TextWrapping.Wrap; words.Margin = new Thickness(10,0,0,0);
        line.Children.Add(words);
        dock.Children.Add(line);
        strip.Child = dock;
        AutomationProperties.SetName(strip,sentence);
        return strip;
    }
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
        string sentence = T("fgBaseLow");
        var strip = new Border { CornerRadius = Theme.Round("notice"), Background = P("AmberSoft"), Padding = new Thickness(16,10,8,10), Margin = new Thickness(0,16,0,0) };
        var dock = new DockPanel();
        var buttons = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        if (lower != null && !settings.ReadOnly) {
            var notch = Btn(T("fgBaseLower"),delegate {
                Guard(delegate {
                    var now = GraphicsFor(g);
                    if (now.ReadOnly) return;
                    now.DlssMode = lower; now.Save(TitleHome(g),"launcher"); SharedWritten();
                    LogImage("the upscaler one notch lower after a benchmark's base under 30 frames a second with frame generation",now);
                });
                fgLowClosed.Add(key); RenderPage(false);
            },"Button",GlyphOf(0xE74A));
            notch.IsEnabled = !working && !(playing && playGame == g); notch.Margin = new Thickness(10,0,0,0);
            buttons.Children.Add(notch);
        }
        var hide = Btn("",delegate { fgLowClosed.Add(key); RenderPage(false); },"IconStyle",GlyphOf(0xE711));
        hide.ToolTip = T("close"); AutomationProperties.SetName(hide,T("close")); hide.Margin = new Thickness(4,0,0,0);
        buttons.Children.Add(hide);
        DockPanel.SetDock(buttons,Dock.Right); dock.Children.Add(buttons);
        var line = new DockPanel { VerticalAlignment = VerticalAlignment.Center };
        var mark = Glyph(GlyphOf(0xE7BA),15,P("Amber")); mark.VerticalAlignment = VerticalAlignment.Top; mark.Margin = new Thickness(0,2,0,0);
        DockPanel.SetDock(mark,Dock.Left); line.Children.Add(mark);
        var words = Text(sentence,14,P("Ink"),600); words.TextWrapping = TextWrapping.Wrap; words.Margin = new Thickness(10,0,0,0);
        line.Children.Add(words);
        dock.Children.Add(line);
        strip.Child = dock;
        AutomationProperties.SetName(strip,sentence);
        return strip;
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
        var strip = new Border { CornerRadius = Theme.Round("notice"), Background = P("AmberSoft"), Padding = new Thickness(16,10,8,10), Margin = new Thickness(0,16,0,0) };
        var dock = new DockPanel();
        var buttons = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        var optimize = Btn(T("optOpen"),delegate { if (current == g) ShowOptimize(t); },"Button",GlyphOf(0xE9F5));
        optimize.IsEnabled = !working; optimize.Margin = new Thickness(10,0,0,0);
        buttons.Children.Add(optimize);
        var hide = Btn("",delegate { heavyClosed.Add(closedKey); RenderPage(false); },"IconStyle",GlyphOf(0xE711));
        hide.ToolTip = T("close"); AutomationProperties.SetName(hide,T("close")); hide.Margin = new Thickness(4,0,0,0);
        buttons.Children.Add(hide);
        DockPanel.SetDock(buttons,Dock.Right); dock.Children.Add(buttons);
        var line = new DockPanel { VerticalAlignment = VerticalAlignment.Center };
        var mark = Glyph(GlyphOf(0xE7BA),15,P("Amber")); mark.VerticalAlignment = VerticalAlignment.Top; mark.Margin = new Thickness(0,2,0,0);
        DockPanel.SetDock(mark,Dock.Left); line.Children.Add(mark);
        var words = new StackPanel { Margin = new Thickness(10,0,0,0) };
        var title = Text(T("heavyTitle"),14,P("Ink"),600); title.TextWrapping = TextWrapping.Wrap; words.Children.Add(title);
        var why2 = Text(detail,13,P("Muted")); why2.Margin = new Thickness(0,2,0,0); words.Children.Add(why2);
        line.Children.Add(words);
        dock.Children.Add(line);
        strip.Child = dock;
        AutomationProperties.SetName(strip,T("heavyTitle") + ". " + detail);
        return strip;
    }
    Button ExportButton() {
        return Btn(T("exportDiagnostics"),delegate { ShowReport(null); },"Button","\uE9D9");
    }
}
}
