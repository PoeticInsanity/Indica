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
    internal static readonly string[] GameTabs = {"overview","settings","saves","tools","mods"};
    FrameworkElement DetailsPage(GameEntry g) {
        var top = new StackPanel { Margin = new Thickness(40,32,40,0) };
        AddPageFileNotice(top);
        top.Children.Add(Banner(g));
        if (Array.IndexOf(GameTabs,detailsTab) < 0) detailsTab = "overview";
        var tabs = TabStrip(T("gameView"),new[]{T("gameOverview"),T("gameSettings"),T("gameTabSaves"),T("tools"),T("gameTabMods")},Array.IndexOf(GameTabs,detailsTab),
            i => { detailsTab = GameTabs[i]; RenderPage(false); });
        tabs.Margin = new Thickness(0,24,0,0);
        top.Children.Add(tabs);
        detailsSwitch = tabs;
        var body = new StackPanel { Margin = new Thickness(40,0,40,40) };
        string kept = "details|" + TitleKey(g) + "|" + detailsTab;
        if (detailsTab == "settings") {
            section = "game";
            settingsTabs = null; presetsOpen = false; presetsNaming = false; presetsRenaming = false;
            if (!presetsHooked) { presetsHooked = true; PreviewMouseDown += PresetsOutside; }
            return GameSettingsView(top,g);
        }
        var columns = new Columns { MinColumn = 440, Margin = new Thickness(0,24,0,0) };
        if (detailsTab == "saves") {
            ForeignCard(columns);
            ForeignStale();
            if (demo || Product.Enabled("COROQ_SAVE_HISTORY")) { SaveFilesCard(columns); Saves(columns); }
            if (demo || (Product.Enabled("COROQ_SAVE_HISTORY") && Product.Enabled("COROQ_LAUNCHER_STORAGE"))) { StartPointsCard(columns); ProfilesCard(columns); }
            PhotosCard(columns);
            ScreenshotsCard(columns);
            body.Children.Add(columns);
            return Pinned(top,body,kept);
        }
        if (detailsTab == "tools") {
            GameOptions(columns,g);
            Tools(columns,g);
            SessionsCard(columns,g);
            body.Children.Add(columns);
            return Pinned(top,body,kept);
        }
        if (detailsTab == "mods") {
            ModsTab(body,g);
            return Pinned(top,body,kept);
        }
        var notices = new StackPanel { Margin = new Thickness(0,8,0,0) };
        if (lastCrash != null && lastCrash.Game == g) notices.Children.Add(CrashStrip(lastCrash));
        foreach (var strip in new[]{ ForeignStrip(), OutputStrip(g), FgBaseStrip(g), HeavyStrip(g), VramStrip(g), SettingsWarningStrip(g) })
            if (strip != null) notices.Children.Add(strip);
        if (notices.Children.Count > 0) body.Children.Add(notices);
        ShadersCard(columns,g);
        if ((Benchmark.Supports(g) && Benchmark.Available) || demo) BenchCard(columns,g);
        body.Children.Add(columns);
        return Pinned(top,body,kept);
    }
    FrameworkElement Pinned(Panel head,Panel body,string key) {
        var page = new DockPanel { LastChildFill = true };
        var frame = new Border { Child = head, MaxWidth = ContentMax };
        DockPanel.SetDock(frame,Dock.Top); page.Children.Add(frame);
        var scroll = Scroll(body);
        KeepScroll(scroll,key);
        page.Children.Add(scroll);
        return page;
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
    Border gameColumnHost;
    Grid gameSplit;
    ScrollViewer gameScroll;
    string GameScrollKey(int category) { return "details|" + (current == null ? "" : TitleKey(current)) + "|settings|" + category.ToString(System.Globalization.CultureInfo.InvariantCulture); }
    FrameworkElement GameSettingsView(Panel top,GameEntry g) {
        var head = new DockPanel { LastChildFill = false, Margin = new Thickness(0,24,0,24) };
        gameHeadHost = new Border { VerticalAlignment = VerticalAlignment.Center };
        DockPanel.SetDock(gameHeadHost,Dock.Right); head.Children.Add(gameHeadHost);
        head.Children.Add(GameSearchField());
        top.Children.Add(head);
        var view = new DockPanel { LastChildFill = true };
        var frame = new Border { Child = top, MaxWidth = ContentMax };
        DockPanel.SetDock(frame,Dock.Top); Panel.SetZIndex(frame,1); view.Children.Add(frame);
        var split = new Grid { Margin = new Thickness(40,0,0,0) };
        split.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(SideWidth) });
        split.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(SideGap) });
        split.ColumnDefinitions.Add(new ColumnDefinition());
        gameColumnHost = new Border { Margin = new Thickness(0,0,SideGap,24) };
        var column = new ScrollViewer { Style = S("PageScroll"), Content = gameColumnHost, VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Focusable = false, PanningMode = PanningMode.VerticalOnly };
        Glide(column);
        Grid.SetColumnSpan(column,2); split.Children.Add(column);
        sectionHost = new Border { Margin = new Thickness(0,0,40,40) };
        var scroll = new ScrollViewer { Style = S("PageScroll"), Content = sectionHost, VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Focusable = false, PanningMode = PanningMode.VerticalOnly };
        Grid.SetColumn(scroll,2); split.Children.Add(scroll);
        gameSplit = split;
        sectionHost.Child = Section();
        PageScroller(scroll);
        gameScroll = scroll;
        double at;
        if (scrollKept.TryGetValue(GameScrollKey(gamePage),out at) && at > 0)
            scroll.Loaded += delegate { Dispatcher.BeginInvoke(new Action(delegate { scroll.ScrollToVerticalOffset(at); }),System.Windows.Threading.DispatcherPriority.Loaded); };
        scroll.ScrollChanged += delegate { if (scroll.IsLoaded && scroll.IsVisible && settingsQuery.Length == 0) scrollKept[GameScrollKey(gamePage)] = scroll.VerticalOffset; };
        view.Children.Add(new Border { Child = split, MaxWidth = ContentMax });
        return view;
    }
    double SideWidth { get { return view.Width < 1200 ? 200 : 236; } }
    double SideGap { get { return view.Width < 1200 ? 24 : 32; } }
    void ShowGameColumn(FrameworkElement column) {
        column.VerticalAlignment = VerticalAlignment.Top;
        if (gameColumnHost != null) gameColumnHost.Child = column;
    }
    bool presetsHooked;
    FrameworkElement detailsSwitch;
    FrameworkElement Banner(GameEntry g) {
        bool compact = detailsTab != "overview";
        double height = compact ? 112 : Math.Max(280,Math.Min(WideView ? 460 : 420,(view.Height - TopBarHeight) * 0.44));
        var host = new Grid { Height = height };
        var clip = new Grid();
        var scene = new Grid();
        clip.Children.Add(scene);
        Glass.SetBackdrop(clip,scene);
        scene.Children.Add(CoverHost(g,"banner"));
        var s = pal["Scrim"];
        var floor = new LinearGradientBrush { StartPoint = new Point(0.5,0), EndPoint = new Point(0.5,1) };
        floor.GradientStops.Add(new GradientStop(Color.FromArgb(0,s.R,s.G,s.B),0.3));
        floor.GradientStops.Add(new GradientStop(Color.FromArgb(150,s.R,s.G,s.B),0.62));
        floor.GradientStops.Add(new GradientStop(Color.FromArgb(235,s.R,s.G,s.B),1));
        scene.Children.Add(new Border { Background = floor });
        var side = new LinearGradientBrush { StartPoint = new Point(0,0.5), EndPoint = new Point(1,0.5) };
        side.GradientStops.Add(new GradientStop(Color.FromArgb((byte)(compact ? 220 : 170),s.R,s.G,s.B),0));
        side.GradientStops.Add(new GradientStop(Color.FromArgb((byte)(compact ? 90 : 0),s.R,s.G,s.B),0.6));
        side.GradientStops.Add(new GradientStop(Color.FromArgb((byte)(compact ? 150 : 0),s.R,s.G,s.B),1));
        scene.Children.Add(new Border { Background = side });
        var words = new StackPanel { VerticalAlignment = compact ? VerticalAlignment.Center : VerticalAlignment.Bottom };
        var title = Heading(g.Title,compact ? PageTitleSize : height > 380 ? 44 : 40,P("OnArt")); title.Margin = new Thickness(0,0,0,compact ? 4 : 8);
        title.TextTrimming = TextTrimming.CharacterEllipsis; title.TextWrapping = TextWrapping.NoWrap;
        title.ToolTip = demo ? Demo.Folder(g.Title) : Path.GetDirectoryName(g.path);
        words.Children.Add(title);
        words.Children.Add(GameStatus(g,true));
        var actions = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0,compact ? 0 : 24,0,0), VerticalAlignment = VerticalAlignment.Center };
        var play = PlayButton(g,true);
        actions.Children.Add(play);
        bool thenPlay = g == warmThenPlay;
        if (thenPlay) { Button skip; var ways = ThenPlayButtons(g,play.MinHeight,"GlassStyle","GlassStyle",out skip); ways.Margin = new Thickness(12,0,0,0); actions.Children.Add(ways); }
        if (compact) {
            var row = new DockPanel { Margin = new Thickness(36,0,32,0), VerticalAlignment = VerticalAlignment.Center };
            DockPanel.SetDock(actions,Dock.Right); row.Children.Add(actions);
            words.Margin = new Thickness(0,0,24,0); row.Children.Add(words);
            clip.Children.Add(row);
        } else {
            var bottom = new StackPanel { VerticalAlignment = VerticalAlignment.Bottom, HorizontalAlignment = HorizontalAlignment.Left, Margin = new Thickness(40,0,32,36) };
            bottom.Children.Add(words);
            bottom.Children.Add(actions);
            if (thenPlay) bottom.Children.Add(SkipCost(true));
            clip.Children.Add(bottom);
        }
        Plate under, edge;
        host.Children.Add(CutBox("banner",clip,P("Surface"),pal.Shadow(40,14,0.5),P("GlassEdge"),out under,out edge));
        Tinted(g,t => edge.Stroke = Palette.Solid(t.Fill,Tokens.Number("tint.edgeAlpha")));
        return host;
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
    void BenchCard(Panel column,GameEntry g) {
        var card = Card(column,T("benchButton"),null);
        double fps = demo && g.benchAt == 0 ? 59.2 : g.benchFps;
        long at = demo && g.benchAt == 0 ? DateTimeOffset.UtcNow.AddDays(-1).ToUnixTimeSeconds() : g.benchAt;
        string last = at > 0 ? T(g.benchPartial ? "benchLastPartial" : "benchLast",fps.ToString("0.0",locale.Culture),
            DateTimeOffset.FromUnixTimeSeconds(at).ToLocalTime().ToString("d",locale.Culture)) : null;
        if (last != null) { var said = Text(last,13,P("Muted")); said.Margin = new Thickness(0,2,0,0); card.Children.Add(said); }
        var actions = Actions(card,last != null ? 14 : 4);
        var run = Add(actions,Btn(T("benchStart"),delegate { StartBenchmark(g); },"Button",GlyphOf(0xEC4A)));
        run.IsEnabled = demo || (!working && (warmGame == null || warmGame == bgWarm));
        WhilePlaying(run);
        tourTargets["bench"] = run;
        Add(actions,Btn(T("benchHistory"),delegate { ShowBenchHistory(g); },"Ghost",GlyphOf(0xE81C)));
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
    void Tools(Panel column,GameEntry g) {
        var card = Card(column,T("tools"),null);
        var actions = Actions(card,4);
        Add(actions,Btn(T("journalButton"),delegate { if (!demo) ShowJournal(true); },"Button",GlyphOf(0xE7C3)));
        if (Diagnostics.Enabled) Add(actions,ExportButton());
        Add(actions,Btn(T("reportIssue"),delegate { ShowReport(null,true); },"Button",Icons.Of("flag")));
        Add(actions,Btn(T("openGameFolder"),delegate { Reveal(Path.GetDirectoryName(g.path)); },"Button","\uE838"));
        Add(actions,Btn(T("openSaves"),delegate { Reveal(prefs.ActiveData); },"Button","\uE8B7"));
        Add(actions,Btn(T("openCache"),delegate { Reveal(prefs.ActiveCache); },"Button","\uE8B7"));
        SteamButton(actions,g);
        ShortcutButtons(actions,g);
        var remove = Add(actions,Btn(T("removeGame"),delegate { Remove(g); },"DangerStyle","\uE74D"));
        WhilePlaying(remove);
        remove.IsEnabled = g != warmGame;
    }
    Crash lastCrash;
    StackPanel CrashStrip(Crash crash) {
        var strip = new Border { CornerRadius = Theme.Round("notice"), Background = P("DangerSoft"), Padding = new Thickness(16,10,10,10), Margin = new Thickness(0,16,0,0) };
        var dock = new DockPanel();
        var buttons = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        var report = Btn(T("lastCrash"),delegate { ShowReport(crash); },"Button",GlyphOf(0xE783)); report.Margin = new Thickness(10,0,0,0);
        var found = new StackPanel();
        var check = DiagnoseButton(found,delegate { ShowReport(crash); }); check.Margin = new Thickness(10,0,0,0);
        var journal = Btn(T("journalButton"),delegate { if (!demo) ShowJournal(true); },"Button",GlyphOf(0xE7C3)); journal.Margin = new Thickness(10,0,0,0);
        buttons.Children.Add(report); buttons.Children.Add(check); buttons.Children.Add(journal);
        DockPanel.SetDock(buttons,Dock.Right); dock.Children.Add(buttons);
        var line = new DockPanel { VerticalAlignment = VerticalAlignment.Center };
        var mark = Glyph(GlyphOf(0xE783),15,P("Danger")); DockPanel.SetDock(mark,Dock.Left); line.Children.Add(mark);
        var words = Text(T("lastCrashStrip",Lowered(T(crash.AloneKey,crash.Status))),14,P("Ink"),500); words.Margin = new Thickness(10,0,0,0); words.TextWrapping = TextWrapping.Wrap;
        line.Children.Add(words);
        dock.Children.Add(line);
        strip.Child = dock;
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
