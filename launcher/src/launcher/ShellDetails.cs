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
    sealed class GameTop { internal FrameworkElement Whole, Picture, Cover, Title, Play, Status; }
    GameTop detailsHead;
    FrameworkElement detailsSwitch, detailsAside, tabBody;
    FrameworkElement DetailsPage(GameEntry g) {
        if (Array.IndexOf(GameTabs,detailsTab) < 0) detailsTab = "overview";
        var page = new DockPanel { LastChildFill = true };
        detailsHead = GameHead(g,detailsTab != "overview");
        DockPanel.SetDock(detailsHead.Whole,Dock.Top); page.Children.Add(detailsHead.Whole);
        detailsAside = detailsTab == "settings" ? SameInGame() : null;
        detailsSwitch = Tabs(T("gameView"),new[]{T("gameOverview"),T("gameSettings"),T("gameTabPerformance"),T("gameTabSaves"),T("gameTabMods")},
            Array.IndexOf(GameTabs,detailsTab),i => OpenTab(g,GameTabs[i]),detailsAside,GameMenuButton(g));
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
    static List<RadioButton> Options(FrameworkElement strip) { return Below<RadioButton>(strip).OrderBy(r => ((Panel)VisualTreeHelper.GetParent(r)).Children.IndexOf(r)).ToList(); }
    void TurnTab(FrameworkElement next,GameTop head,FrameworkElement strip,FrameworkElement body,int from,int to) {
        bool held = from != to && stage.IsKeyboardFocusWithin;
        var old = stage.Over(next);
        bool built = head != null && detailsHead != head && next.IsAncestorOf(detailsSwitch);
        var tabs = built ? Options(detailsSwitch) : null;
        if (old != null && built) {
            stage.UpdateLayout();
            double turn = Math.Sign(to - from) * Tokens.Number("motion.turn"), drop = strip.TranslatePoint(new Point(),stage).Y - detailsSwitch.TranslatePoint(new Point(),stage).Y;
            head.Whole.Opacity = strip.Opacity = 0;
            if (Math.Abs(drop) < 1) drop = 0;
            else {
                Resize(head,detailsHead);
                Motion.Settle(detailsSwitch,new Vector(0,drop));
                stage.UpdateLayout();
            }
            var were = Options(strip);
            if (from >= 0 && from < were.Count && to < tabs.Count) Marks.Carry(were[from],tabs[to],"Mark");
            if (from == to) { Motion.Settle(tabBody,new Vector(0,drop)); stage.Rid(old); }
            else {
                Motion.Fade(detailsAside);
                Motion.Arrive(tabBody,new Vector(turn,drop));
                Motion.Leave(body,new Vector(-turn / 2,-drop));
                Motion.After(Motion.Gone,delegate { stage.Rid(old); });
            }
            if (drop < 0) { var now = tabBody; Motion.Soon(delegate { Spring.Reach(now,-drop); }); }
        } else if (old != null) stage.Rid(old);
        if (held && built) FocusLater(tabs.Count > to ? tabs[to] : detailsSwitch);
    }
    static void Resize(GameTop from,GameTop to) {
        double was = from.Picture.ActualHeight, now = to.Picture.ActualHeight;
        to.Picture.Height = was;
        Motion.Soon(delegate { Spring.Move(to.Picture,HeightProperty,was,now); });
        Motion.After(Spring.Length("soft") + 60,delegate { to.Picture.BeginAnimation(HeightProperty,null); to.Picture.Height = to.Whole.Height; });
        if (!Marks.Hand(from.Cover,to.Cover)) Motion.Fade(to.Cover);
        Marks.Hand(from.Title,to.Title); Marks.Hand(from.Play,to.Play);
        Motion.Fade(to.Status);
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
    double HeroHeight { get { return Math.Round(Math.Max(264,Math.Min(620,view.Height * 0.46))) - TopBarHeight; } }
    double ColumnWidth { get { return Math.Min(ContentColumn.Widest,Math.Max(0,view.Width - RailWidth - 2 * ContentColumn.Side)); } }
    FrameworkElement CoverBox(GameEntry g,double width,double height,string role,bool lifted) {
        var box = new Grid { Width = width, Height = height, VerticalAlignment = VerticalAlignment.Bottom };
        if (lifted) box.Children.Add(new Border { CornerRadius = Theme.Round(role), Background = P("Surface"), Effect = pal.Shadow(34,14,0.7), IsHitTestVisible = false });
        box.Children.Add(Theme.ClipRound(new Grid { Children = { CoverHost(g,height < 100 ? "rail" : "cover") } },role));
        box.Children.Add(new Border { CornerRadius = Theme.Round(role), BorderBrush = P("GlassEdge"), BorderThickness = new Thickness(1), IsHitTestVisible = false });
        return box;
    }
    GameTop GameHead(GameEntry g,bool compact) {
        double height = compact ? 108 - TopBarHeight : HeroHeight;
        var host = new Grid { Height = height };
        var picture = PagePicture(g,height);
        host.Children.Add(new Loose { Child = picture });
        var row = new DockPanel { VerticalAlignment = VerticalAlignment.Bottom, Margin = new Thickness(0,0,0,compact ? 8 : 22) };
        bool small = !compact && view.Height < LowWindow;
        var cover = CoverBox(g,compact ? 39 : small ? 90 : 120,compact ? 52 : small ? 120 : 160,compact ? "thumb" : "control",!compact);
        cover.Margin = new Thickness(0,0,compact ? 16 : 24,0);
        DockPanel.SetDock(cover,Dock.Left); row.Children.Add(cover);
        if (!compact) {
            pageFit = delegate { host.Height = picture.Height = HeroHeight; cover.Visibility = ColumnWidth < CoverFrom ? Visibility.Collapsed : Visibility.Visible; };
            pageFit();
        }
        var title = Headline(g.Title,compact ? 22 : small ? 34 : 42,compact ? 26 : small ? 38 : 46,P("Ink"));
        title.ToolTip = demo ? Demo.Folder(g.Title) : Path.GetDirectoryName(g.path);
        var status = compact ? null : GameStatus(g);
        var head = PlayHead(g,title,status,!compact);
        head.VerticalAlignment = compact ? VerticalAlignment.Center : VerticalAlignment.Bottom;
        row.Children.Add(head);
        host.Children.Add(new ContentColumn { Child = row });
        return new GameTop { Whole = host, Picture = picture, Cover = cover, Title = title, Play = tourTargets["play"], Status = status };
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
        var again = s.Offers(ShaderAct.Prepare) ? ShaderAct.Prepare : ShaderAct.Resume;
        list.Add(new MenuEntry("refresh-cw",T("gameMenuAgain"),delegate { DoShaders(g,again); OpenShaders(g); }) {
            Off = held ?? (s.Running || s.Phase == ShaderPhase.Queued ? ShaderWord(s) : s.Offers(again) ? null : T("shadersUnavailable")) });
        list.Add(new MenuEntry("shield-check",T("gameMenuCheck"),delegate { CheckGameFiles(g); }) { Off = held });
        list.Add(new MenuEntry("scroll-text",T("gameMenuJournal"),delegate { if (!demo) ShowJournal(true); }));
        list.Add(MenuEntry.Rule);
        list.Add(new MenuEntry("trash",T("gameMenuRemove"),delegate { Remove(g); }) { Danger = true, Off = held ?? (g == warmGame ? ShaderWord(s) : null) });
        OpenMenu(anchor,true,list.ToArray());
    }
    void CheckGameFiles(GameEntry g) {
        if (demo || working) return;
        var issue = CheckCopy(g);
        var rows = issue != null ? new List<HardwareCheck>() : ChecksOf(g).Where(c => c.Key == "gameFiles" || c.Key == "gameBuild" || c.Key == TrueKeys.Key).ToList();
        var wrong = rows.Where(c => c.State != CheckState.Ok).ToList();
        if (issue == null && rows.Count == 0) Toast(T("gameFilesUnread"),null,"info");
        else if (issue == null && wrong.Count == 0) Say(T("gameFilesSound"));
        else Toast(issue != null || wrong.Any(c => c.Key == "gameFiles") ? T("gameFilesWrong") : wrong[0].Label,
            issue != null ? locale.Error(issue) : String.Join("\n",wrong.Select(c => (c.Value + "\n" + c.Advice).Trim())),"error",Btn(T("chooseFolder"),PickGameFolder,"Button"));
        SayPlay(); RefreshRail();
    }
    FrameworkElement OverviewTab(GameEntry g) {
        var body = new StackPanel();
        if (lastCrash != null && lastCrash.Game == g) body.Children.Add(CrashStrip(lastCrash));
        AddPageFileNotice(body,true);
        var asked = new Func<FrameworkElement>[]{ () => SettingsWarningStrip(g), () => OutputStrip(g), () => ConsoleStrip(g), () => VramStrip(g), () => FgBaseStrip(g), () => HeavyStrip(g), ForeignStrip }.Select(f => f()).FirstOrDefault(x => x != null);
        if (asked != null) { asked.Margin = new Thickness(0,0,0,16); body.Children.Add(asked); }
        body.Children.Add(ShaderPane(g));
        AddQuickPlayPane(body,g);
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
        need(FitOffer(mine,"series-x",3840,2160) == null,"an output within the screen: nothing");
        var own = GraphicsSettings.Defaults();
        need(own.Resolution == null && FitOffer(own,"series-x",2560,1440) == null,"none chosen on a 1440p screen: no strip (the engine fits the output to the screen)");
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
        string lower = GraphicsSettings.Upscales(settings.Upscaler) ? NotchLower(settings.DlssMode) : null;
        return Warning(T("fgBaseLow"),lower == null || settings.ReadOnly || Held(g) ? null : T("fgBaseLower"),delegate {
            var now = GraphicsFor(g);
            if (now.ReadOnly) return;
            now.DlssMode = lower; now.Save(TitleHome(g),"launcher"); SharedWritten();
            LogImage("the upscaler one notch lower after a benchmark's base under 30 frames a second with frame generation",now);
            fgLowClosed.Add(key); RenderPage(false);
        },delegate { fgLowClosed.Add(key); RenderPage(false); });
    }
    readonly HashSet<string> heavyClosed = new HashSet<string>();
    static readonly string[] HeavyShots = { "details-heavy" };
    static string HeavyRow(string key) { return key == "rayTracing" ? "ray_tracing_mode" : CliExtras.SettingKey(key); }
    FrameworkElement HeavyStrip(GameEntry g) {
        var t = Tuned;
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
        return Warning(detail,T("gameSettings"),delegate { if (current == g) ShowSetting(g,HeavyRow(Optimizer.HeavierSettings(t,settings,display).First())); },delegate { heavyClosed.Add(closedKey); RenderPage(false); });
    }
}
}
