// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using Microsoft.Win32;
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Markup;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Imaging;
using Rectangle = System.Windows.Shapes.Rectangle;
using System.Windows.Threading;
using Forms = System.Windows.Forms;

namespace Coroq {
internal sealed partial class Shell : Window {
    readonly string home;
    readonly bool demo;
    readonly Product.Receipt build;
    Preferences prefs;
    Hardware hardware;
    Locale locale;
    Palette pal;
    bool dark, working;
    bool playing, stoppedByPlayer;
    DateTime playStarted;
    GameEntry playGame;
    TextBlock sessionClock;
    bool Locked { get { return working && !playing; } }
    void WhilePlaying(FrameworkElement e) {
        if (!playing || e == null) return;
        e.IsEnabled = false; e.ToolTip = T("whilePlaying"); ToolTipService.SetShowOnDisabled(e,true);
    }
    string page = "library", section = "general", query = "";
    GameEntry current;
    Grid root, layout, stage, overlay;
    StackPanel toastHost;
    TextBox search;
    Size view = new Size(1280,800);


    internal int ExitStatus;
    readonly Dictionary<string,RadioButton> navigation = new Dictionary<string,RadioButton>();

    bool Cyrillic { get { return locale != null && locale.Code == "ru"; } }
    FontFamily Display { get { return Cyrillic ? Theme.DisplayPlain : Theme.Display; } }
    FontFamily TextFace { get { return Theme.Text; } }
    FontFamily Mono { get { return Theme.Mono; } }

    internal Shell(string folder, Preferences preferences, bool preview) {
        home = folder; prefs = preferences;
        demo = preview; build = Product.Build(); locale = new Locale(prefs.language);
        if (!demo) SettingsWriteLock.Said = line => { if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,line); };
        if (CliRun == null) StreamLog("COROQ_BLIND_WIDE=" + (blindWide ? "1" : "0"));
        if (Hardware.Enabled) hardware = demo ? Hardware.Sample() : Hardware.Cached(home);
        NvProfile.RamBytes = hardware != null ? hardware.ram : (long?)null;
        NvHeapSettle();
        if (demo) Demo.Fill(prefs);
        else if (Library.Migrate(prefs)) Guard(Persist);
        if (!demo && CliRun == null) Guard(CompleteByDefault);
        if (!demo) Guard(FgAutoResetOnce);
        Guard(delegate { SettleStream(hardware); });
        string previous = prefs.lastVersion;
        if (!demo) Guard(ResetDevelopmentProfiles);
        if (!demo && CliRun == null && previous != Product.Version) {
            prefs.lastVersion = Product.Version; Guard(Persist);
            if (previous != null && !KelvaroqImport.Imported) Loaded += delegate {
                var whatsNew = NotesButton(T("whatsNew"),"Button");
                Toast(T("updatedTitle",Product.Version),T("updatedBody"),"success",whatsNew);
            };
        }
        if (!demo && CliRun == null) Loaded += delegate { Guard(ImportSaid); };
        if (!demo) {
            Guard(MoveFormerFolders);
            Guard(CacheTidy);
            Guard(StoreTidy);
            var outdated = Outdated(null);
            if (outdated.Count > 0) Guard(Persist);
            Loaded += delegate { Guard(delegate { PrepareOutdated(outdated,false); ResumeBackground(); }); };
            Loaded += delegate { Guard(delegate { CheckUnfinished(true); }); };
        }
        if (!demo && (StartMinimized() | StartAs != null)) { WindowState = WindowState.Minimized; ShowActivated = false; }
        if (!demo && StartAs == "tray" && CliRun == null) Loaded += delegate { Guard(delegate { TrayStart(); Hide(); }); };
        if (!demo) Loaded += delegate {
            if (CliRun != null) { DetectHardware(); return; }
            try { Updater.Confirm(UpdateStore.Current,Product.Version); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
            try { VersionSwitch.Confirm(UpdateStore.Current,Product.Version); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
            UpdateOnStart();
            SwitchOnStart();
            LookForKept();
            Guard(FeedStart);
            ClearNoticeIfApplied();
            DetectHardware();
        };
        LoadStyles();
        using (var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("coroq.ico"))
            if (stream != null) { var icon = BitmapFrame.Create(stream,BitmapCreateOptions.None,BitmapCacheOption.OnLoad); icon.Freeze(); Icon = icon; }
        if (!demo) ShareLanguage();
        Title = "Coroq";
        Width = Math.Min(1280,SystemParameters.WorkArea.Width); Height = Math.Min(800,SystemParameters.WorkArea.Height);
        MinWidth = Math.Min(960,Width); MinHeight = Math.Min(620,Height);
        FontFamily = TextFace; FontSize = 14;
        UseLayoutRounding = true; SnapsToDevicePixels = true; WindowStartupLocation = WindowStartupLocation.CenterScreen;
        TextOptions.SetTextFormattingMode(this,TextFormattingMode.Ideal);
        dark = ThemeDark();
        if (prefs.startPage == "recent" && Library.Recent(prefs.library) != null) { current = Library.Recent(prefs.library); page = "details"; }
        if (!demo && FirstRun) page = "setup";
        AllowDrop = !demo && Product.Enabled("COROQ_LAUNCHER_DROP");
        DragEnter += (s,e) => { if (!working && e.Data.GetDataPresent(DataFormats.FileDrop)) DropOverlay(true); };
        DragLeave += (s,e) => DropOverlay(false);
        DragOver += (s,e) => { e.Effects = !working && e.Data.GetDataPresent(DataFormats.FileDrop) ? DragDropEffects.Copy : DragDropEffects.None; e.Handled = true; };
        Drop += (s,e) => { DropOverlay(false); Guard(delegate {
            if (working || demo) return;
            var paths = e.Data.GetData(DataFormats.FileDrop) as string[];
            if (paths == null || paths.Length == 0) throw new Problem("selectExe");
            string kind = DropKind;
            if (kind == "setup") SetupAdd(paths[0]); else if (kind == "mods") AddMods(paths); else AddGames(paths);
        }); };
        PreviewKeyDown += Keys;
        PreviewTextInput += (s,e) => {
            if (!padSending) padLast = false;
            if (pageHeld == 0 && OpensSearch(false,Key.None,e.Text,Keyboard.FocusedElement is System.Windows.Controls.Primitives.TextBoxBase) && SearchablePage) { OpenSettingsSearch(false); e.Handled = true; }
        };
        PreviewMouseWheel += (s,e) => {
            if (bindAction < 0 || !(page == "settings" || page == "details")) return;
            e.Handled = true; int vk = e.Delta > 0 ? 0x0E : 0x0F; Guard(delegate { BindMousePressed(vk); });
        };
        PreviewMouseDown += (s,e) => {
            if (bindAction < 0 || !(page == "settings" || page == "details") || e.ChangedButton == MouseButton.Left) return;
            int vk = e.ChangedButton == MouseButton.Right ? 0x02 : e.ChangedButton == MouseButton.Middle ? 0x04 : e.ChangedButton == MouseButton.XButton1 ? 0x05 : 0x06;
            e.Handled = true; Guard(delegate { BindMousePressed(vk); });
        };
        SizeChanged += delegate {
            bool tall = view.Height >= 960, wide = WideView; double max = ContentMax;
            view = new Size(ActualWidth,ActualHeight);
            if ((tall != view.Height >= 960 || wide != WideView || max != ContentMax) && !Locked && stage != null) RenderPage(false);
            else if (pageFit != null) pageFit();
        };
        Closing += (s,e) => {
            if (StopForClose()) { e.Cancel = true; return; }
            e.Cancel = working;
            if (!e.Cancel && !SettingsSaved.IsCompleted) {
                e.Cancel = true;
                SettingsSaved.ContinueWith(t => Dispatcher.BeginInvoke(new Action(Close)),TaskScheduler.Default);
            }
        };
        UseOwnFrame();
        SourceInitialized += delegate { Chrome(); HookFrame(); FitFrame(); };
        Loaded += delegate { FitToWorkArea(); };
        DpiChanged += delegate { Dispatcher.BeginInvoke(new Action(FitToWorkArea),DispatcherPriority.Background); TourRescaled(); };
        SystemEvents.UserPreferenceChanged += ThemeChanged;
        Closed += delegate { SystemEvents.UserPreferenceChanged -= ThemeChanged; if (sharedWatch != null) sharedWatch.Dispose(); PresenceStop(); };
        Activated += delegate { SettleFocus(); };
        if (!demo && CliRun == null) Activated += delegate { Guard(RefreshPageFileNotice); };
        if (!demo) { WatchShared(); SayHolderEvery(); Activated += delegate { SharedChanged(); }; if (CliRun == null) Loaded += delegate { StartPad(); Guard(CheckEngineFolder); Guard(PresenceStart); Guard(delegate { ShowWhatsNew(true); }); TourWhenReady(); LookForForeign(false); }; }
        Draw();
    }

    FileSystemWatcher sharedWatch;
    DispatcherTimer sharedTimer;
    string sharedSeen, keySeen;
    void ShareLanguage() {
        try {
            var shared = GraphicsSettings.LanguageIn(home);
            if (shared != null && shared != prefs.language) { prefs.language = shared; locale = new Locale(prefs.language); Persist(); }
            else if (shared == null) GraphicsSettings.Ensure(home,prefs.language,TunedFor(null));
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        sharedSeen = Snapshot(GraphicsSettings.PathIn(SettingsHome)); keySeen = Snapshot(OverlayKey.PathIn(SettingsHome));
    }
    static string Snapshot(string path) {
        try {
            using (var stream = new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.ReadWrite | FileShare.Delete))
            using (var reader = new StreamReader(stream)) return reader.ReadToEnd();
        } catch (Exception e) { if (Diagnostics.Unavailable(e) || e is ArgumentException) return null; throw; }
    }
    void WatchShared() {
        sharedTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(250) };
        sharedTimer.Tick += delegate { sharedTimer.Stop(); SharedChanged(); };
        try {
            sharedWatch = new FileSystemWatcher(home) { NotifyFilter = NotifyFilters.FileName | NotifyFilters.LastWrite | NotifyFilters.Size, IncludeSubdirectories = true };
            FileSystemEventHandler touched = (s,e) => {
                string name = Path.GetFileName(e.Name ?? "");
                if (Files.Names.Equals(name,Product.SteamRequest)) { Dispatcher.BeginInvoke(new Action(delegate { Guard(delegate { if (!CliSteamRequested()) SteamRequested(); }); })); return; }
                if (Files.Names.Equals(name,AgentStore.RunRequest)) { Dispatcher.BeginInvoke(new Action(delegate { Guard(AgentRunRequested); })); return; }
                if (Files.Names.Equals(name,AgentStore.OpenRequest)) { Dispatcher.BeginInvoke(new Action(delegate { Guard(OpenRequested); })); return; }
                if (Files.Names.Equals(name,ShowRequest) && CliRun == null) { Dispatcher.BeginInvoke(new Action(delegate { Guard(ShowRequested); })); return; }
                if (Files.Names.Equals(name,CliChanges.StopGameRequest)) { Dispatcher.BeginInvoke(new Action(delegate { Guard(StopGameRequested); })); return; }
                if (Files.Names.Equals(name,GraphicsSettings.FileName) || Files.Names.Equals(name,OverlayKey.FileName)
                    || (AntiLagReporting && Files.Names.Equals(name,"capabilities.json")))
                    Dispatcher.BeginInvoke(new Action(delegate {
                        if (RestingInGame) { deferShared = true; return; }
                        sharedTimer.Stop(); sharedTimer.Start();
                    }));
            };
            sharedWatch.Changed += touched; sharedWatch.Created += touched;
            sharedWatch.Renamed += (s,e) => touched(s,e);
            sharedWatch.EnableRaisingEvents = true;
        } catch (Exception e) {
            if (!(Diagnostics.Unavailable(e) || e is ArgumentException || e is PlatformNotSupportedException)) throw;
            sharedWatch = null;
        }
    }
    void SharedChanged() {
        if (demo || layout == null) return;
        string graphics = Snapshot(GraphicsSettings.PathIn(SettingsHome)), key = Snapshot(OverlayKey.PathIn(SettingsHome));
        if (graphics == sharedSeen && key == keySeen) {
            if (AntiLagReporting && page == "details" && detailsTab == "settings" && gamePage == 1
                && !Locked && !keyCapture && bindAction < 0 && AntiLagSample(EngineCapabilities()) != antiLagSeen)
                RefreshSection();
            return;
        }
        bool image = graphics != sharedSeen;
        sharedSeen = graphics; keySeen = key;
        string language = null;
        if (image) try { language = GraphicsSettings.LanguageIn(SettingsHome); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        if (language != null && language != prefs.language) {
            AdoptLanguage(language);
            if (!Locked) Draw();
            return;
        }
        if (!Locked && !keyCapture && bindAction < 0 && ((page == "settings" && section == "general") || (page == "details" && detailsTab == "settings"))) RefreshSection();
    }
    void AdoptLanguage(string language) {
        prefs.language = Locale.Clean(language); Guard(Persist);
        locale = new Locale(prefs.language);
        if (demo) return;
        try {
            foreach (string where in AllSettingsHomes().ToList()) {
                try { if (GraphicsSettings.LanguageIn(where) != prefs.language) GraphicsSettings.SaveLanguage(where,prefs.language); }
                catch (Exception e) {
                    if (!Diagnostics.Unavailable(e)) throw;
                    if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Language not written in " + Path.GetFileName(where) + "'s settings: " + e.Message);
                }
            }
        } finally { SharedWritten(); }
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Language " + prefs.language + " chosen in the game's menu: the launcher and every game's settings follow");
    }
    void SetLanguage(string choice) {
        prefs.language = Locale.Clean(choice); Persist();
        locale = new Locale(prefs.language); Draw();
        if (!demo) {
            try { foreach (string where in AllSettingsHomes().ToList()) GraphicsSettings.SaveLanguage(where,prefs.language); }
            finally { SharedWritten(); }
        }
    }
    void SharedWritten() { if (!demo) sharedSeen = Snapshot(GraphicsSettings.PathIn(SettingsHome)); }
    void FgAutoResetOnce() {
        bool changed;
        int reset = FgAutoReset.Run(home,prefs,out changed);
        if (!changed) return;
        Persist();
        if (Diagnostics.Enabled)
            Diagnostics.LauncherLog(home,"Frame generation's automatic mode: off in " + reset + " settings file(s), once (test.46)"
                + (prefs.fgAutoPending != null ? "; " + prefs.fgAutoPending.Count + " to try again at the next start" : ""));
    }
    void KeyWritten() { if (!demo) keySeen = Snapshot(OverlayKey.PathIn(SettingsHome)); }

    internal static bool SystemDark() {
        return Convert.ToInt32(Registry.GetValue(@"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize","AppsUseLightTheme",1) ?? 1) == 0;
    }
    string drawnFor;
    bool ThemeDark() { return Materials.Contrast ? Materials.ContrastDark : prefs.theme == "dark" || (prefs.theme == "system" && SystemDark()); }
    bool stylesCalm;
    void LoadStyles() {
        Motion.Asked = prefs.reduceMotion;
        bool calm = Motion.Calm;
        if (Resources.MergedDictionaries.Count > 0 && calm == stylesCalm) return;
        stylesCalm = calm;
        var assembly = Assembly.GetExecutingAssembly();
        using (var stream = assembly.GetManifestResourceStream("controls.xaml"))
        using (var reader = new StreamReader(stream)) {
            var styles = (ResourceDictionary)XamlReader.Parse(Theme.Xaml(reader.ReadToEnd(),assembly.GetName().Name));
            Resources.MergedDictionaries.Clear(); Resources.MergedDictionaries.Add(styles);
        }
    }
    void Chrome() {
        var hwnd = new WindowInteropHelper(this).Handle;
        if (hwnd == IntPtr.Zero) return;
        Materials.Reduced = prefs.solidPanels;
        WindowFrame.Reduced = prefs.solidPanels;
        var colors = new Palette(dark);
        bool wanted = !Motion.Still && !Product.TestHeadless && !keepOffScreen;
        windowGlass = WindowFrame.Glass(this,frameChrome,wanted && !Materials.Opaque,colors["Window"]);
        WindowFrame.Dress(hwnd,dark,windowGlass ? (Color?)null : colors["Window"],colors["Window"],windowGlass ? (Color?)null : colors["Ink"]);
        PaintRail();
    }
    bool windowGlass;
    Brush RailFill { get { return windowGlass && pal != null ? (Brush)Palette.Solid(pal.Glass("window.tint")) : P("Window"); } }
    void PaintRail() {
        if (pal == null) return;
        Background = windowGlass ? Brushes.Transparent : P("Window");
        if (root != null) root.Background = RailFill;
    }
    void FitToWorkArea() {
        if (WindowState != WindowState.Normal || demo || Product.TestHeadless || keepOffScreen) return;
        var hwnd = new WindowInteropHelper(this).Handle;
        if (hwnd == IntPtr.Zero) return;
        var area = System.Windows.Forms.Screen.FromHandle(hwnd).WorkingArea;
        var dpi = VisualTreeHelper.GetDpi(this);
        double left = area.Left / dpi.DpiScaleX, top = area.Top / dpi.DpiScaleY, width = area.Width / dpi.DpiScaleX, height = area.Height / dpi.DpiScaleY;
        if (width <= 0 || height <= 0) return;
        if (MinWidth > width) MinWidth = width;
        if (MinHeight > height) MinHeight = height;
        if (ActualWidth > width) Width = width;
        if (ActualHeight > height) Height = height;
        double w = Math.Min(ActualWidth,width), h = Math.Min(ActualHeight,height);
        if (Left + w > left + width) Left = left + width - w;
        if (Top + h > top + height) Top = top + height - h;
        if (Left < left) Left = left;
        if (Top < top) Top = top;
    }
    void ThemeChanged(object sender,UserPreferenceChangedEventArgs e) {
        Dispatcher.BeginInvoke(new Action(delegate {
            if (dark != ThemeDark() || drawnFor != Materials.Seen) { dark = ThemeDark(); Chrome(); if (!Locked) Draw(); }
            else if (stylesCalm != Motion.Calm && !Locked) Draw();
        }));
    }

    string T(string key,params object[] args) { return locale.T(key,args); }
    Brush P(string key) { return pal.Brush(key); }
    Style S(string key) { return (Style)Resources[key]; }
    TextBlock Text(string s,double size,Brush color,int weight = 400) {
        return new TextBlock { Text = s, Foreground = color, FontSize = size, FontWeight = FontWeight.FromOpenTypeWeight(weight),
            TextWrapping = TextWrapping.Wrap, VerticalAlignment = VerticalAlignment.Center };
    }
    TextBlock Heading(string s,double size,Brush color) {
        var t = Text(s,size,color,600);
        Theme.Face(t,"title",Cyrillic ? Theme.DisplayPlain : null);
        if (size >= 26) { t.LineStackingStrategy = LineStackingStrategy.BlockLineHeight; t.LineHeight = Math.Round(size * 1.1); }
        return t;
    }
    TextBlock Line(string s,double size,Brush color,int weight = 400) {
        var t = Text(s,size,color,weight); t.TextWrapping = TextWrapping.NoWrap; t.TextTrimming = TextTrimming.CharacterEllipsis; return t;
    }
    TextBlock Glyph(string glyph,double size,Brush color) { return Icons.Text(glyph,size,color); }
    void Guard(Action act) {
        try { act(); } catch (Exception ex) {
            if (ex is OutOfMemoryException) throw;
            if (toastHost != null && pal != null) Toast(T("failedTitle"),locale.Error(ex),"error");
            else GlassDialog.Show(this,dark,GlassDialog.Tone.Warning,GlassDialog.Words.Of(locale.Error(ex),T("ok")));
        }
    }
    Button Btn(string caption,Action act,string style = "Button",string glyph = null) {
        var button = new Button { Style = S(style) };
        if (glyph == null) button.Content = caption;
        else {
            var row = new StackPanel { Orientation = Orientation.Horizontal };
            var icon = Glyph(glyph,15,null);
            icon.SetBinding(TextBlock.ForegroundProperty,Kit.GetIconBrush(button) != null
                ? new System.Windows.Data.Binding { Path = new PropertyPath(Kit.IconBrushProperty), Source = button }
                : new System.Windows.Data.Binding("Foreground") { Source = button });
            row.Children.Add(icon);
            if (!String.IsNullOrEmpty(caption)) {
                icon.Margin = new Thickness(0,0,9,0);
                var words = new TextBlock { Text = caption, VerticalAlignment = VerticalAlignment.Center }; Kit.SetCenterText(words,true);
                row.Children.Add(words);
            }
            button.Content = row;
        }
        AutomationProperties.SetName(button,caption);
        if (act != null) button.Click += delegate { Guard(act); };
        return button;
    }
    Border Badge(string text,Brush fill,Brush ink) {
        var solid = ink as SolidColorBrush;
        bool neutral = solid == null || ink == P("Muted") || ink == P("Faint") || ink == P("Ink");
        return TagPill(text,neutral ? null : ink);
    }
    Border TagPill(string text,Brush dot = null) {
        var words = new TextBlock { Text = text, FontSize = Tokens.Number("type.tag.size"), FontWeight = FontWeights.Medium, Foreground = P("Muted"),
            VerticalAlignment = VerticalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis };
        UIElement child = words;
        if (dot != null) {
            var row = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
            var mark = Dot(dot); mark.Margin = new Thickness(0,0,Tokens.Number("badge.tag.gap"),0);
            row.Children.Add(mark); row.Children.Add(words);
            child = row;
        }
        var tag = new Border { Height = Tokens.Number("badge.tag.height"), VerticalAlignment = VerticalAlignment.Center, HorizontalAlignment = HorizontalAlignment.Left,
            SnapsToDevicePixels = true, Child = child };
        return tag;
    }
    Border Count(string text,bool asks = false) {
        var words = new TextBlock { Text = text, FontFamily = Mono, FontWeight = FontWeights.Medium, FontSize = Tokens.Number("type.tag.size"),
            Foreground = asks ? P("AccentLine") : P("Muted"), VerticalAlignment = VerticalAlignment.Center, HorizontalAlignment = HorizontalAlignment.Center };
        var pill = new Border { CornerRadius = Theme.Round("tag"), Background = asks ? P("AccentSoft") : P("Edge"),
            Height = Tokens.Number("badge.count.height"), MinWidth = Tokens.Number("badge.count.minWidth"),
            Padding = new Thickness(Tokens.Number("badge.count.padding"),0,Tokens.Number("badge.count.padding"),0), VerticalAlignment = VerticalAlignment.Center,
            SnapsToDevicePixels = true, Child = words };
        return pill;
    }
    FrameworkElement Status(string text,Brush dot,Brush ink = null,double size = 13) {
        var row = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        var mark = Dot(dot); mark.Margin = new Thickness(0,0,8,0); row.Children.Add(mark);
        var words = Text(text,size,ink ?? P("Muted")); words.TextWrapping = TextWrapping.NoWrap; words.TextTrimming = TextTrimming.CharacterEllipsis;
        row.Children.Add(words);
        return row;
    }
    FrameworkElement Dot(Brush color,bool large = false) { return Theme.Dot(color,large); }
    StackPanel Card(Panel parent,string title,string hint = null,UIElement action = null) {
        var shell = new Grid { Margin = new Thickness(0,0,0,Columns.CardGap), Tag = Columns.Card };
        var face = new Plate { Role = "pane", Fill = P("Pane"), Stroke = P("PaneEdge"), StrokeThickness = 1, Padding = new Thickness(20,18,20,10) };
        var stack = new StackPanel();
        if (title != null) {
            var head = new DockPanel { Margin = new Thickness(0,0,0,hint == null ? 4 : 4) };
            if (action != null) { DockPanel.SetDock(action,Dock.Right); head.Children.Add(action); }
            head.Children.Add(Heading(title,CardTitleSize,P("Ink")));
            stack.Children.Add(head);
            if (!String.IsNullOrEmpty(hint)) { var h = Hints.Mark(Text(hint,13,P("Muted"))); h.Margin = new Thickness(0,0,0,8); stack.Children.Add(h); }
        }
        var rows = new StackPanel();
        stack.Children.Add(rows);
        face.Child = stack; shell.Children.Add(face);
        parent.Children.Add(shell);
        lastCard = rows;
        return rows;
    }
    StackPanel lastCard;
    void Row(Panel card,string caption,string detail,UIElement action = null,UIElement below = null,UIElement beside = null) {
        if (card.Children.Count > 0 && !AfterKicker(card)) card.Children.Add(Separator());
        var tipped = action as FrameworkElement;
        if (tipped != null && tipped.ToolTip == null && !String.IsNullOrEmpty(detail) && !(tipped is Panel)) tipped.ToolTip = detail;
        var dock = new DockPanel { Margin = new Thickness(0,12,0,12), LastChildFill = true, Tag = RowTag };
        if (action != null) {
            var host = new Border { Child = action, Margin = new Thickness(20,0,0,0), VerticalAlignment = VerticalAlignment.Center };
            DockPanel.SetDock(host,Dock.Right); dock.Children.Add(host);
        }
        var text = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        if (beside == null) text.Children.Add(Text(caption,14,P("Ink"),600));
        else {
            var head = new WrapPanel();
            head.Children.Add(Text(caption,14,P("Ink"),600));
            var fe = beside as FrameworkElement;
            if (fe != null) { fe.Margin = new Thickness(8,1,0,1); fe.VerticalAlignment = VerticalAlignment.Center; }
            head.Children.Add(beside);
            text.Children.Add(head);
        }
        if (!String.IsNullOrEmpty(detail)) { var d = Hints.Mark(Text(detail,13,P("Muted"))); d.Margin = new Thickness(0,3,0,0); text.Children.Add(d); }
        if (below != null) text.Children.Add(below);
        dock.Children.Add(text);
        card.Children.Add(dock);
        RegisterSearchRow(card,dock,caption,detail);
    }
    WrapPanel Actions(Panel panel,double top = 10) {
        var w = new WrapPanel { Margin = new Thickness(0,top,0,6) }; panel.Children.Add(w); return w;
    }
    Button Add(WrapPanel actions,Button b) { b.Margin = new Thickness(0,0,10,8); actions.Children.Add(b); return b; }
    Border SegmentFrame(string name,Panel row,bool enabled) {
        Border track = SegmentTrack.Enabled ? new SegmentTrack() : new Border();
        track.Background = P("Hollow"); track.CornerRadius = Theme.Round("segment");
        track.Padding = new Thickness(3); track.HorizontalAlignment = HorizontalAlignment.Left; track.IsEnabled = enabled;
        track.SizeChanged += delegate {
            var first = row.Children.Count > 0 ? row.Children[0] as FrameworkElement : null;
            if (first != null && first.ActualHeight > 0) track.CornerRadius = Theme.RoundCapsule(first.ActualHeight + 6);
        };
        AutomationProperties.SetName(track,name);
        track.Child = row;
        return track;
    }
    UIElement Segmented(string name,string[] labels,int selected,Action<int> changed,bool enabled = true,string[] marks = null,string[] notes = null,bool wrap = true,string[] off = null) {
        var row = new SegmentRow { Wraps = wrap };
        string group = "seg" + Guid.NewGuid().ToString("N");
        for (int i = 0; i < labels.Length; i++) {
            int index = i;
            string mark = marks != null && i < marks.Length ? marks[i] : null, note = notes != null && i < notes.Length ? notes[i] : null;
            var option = new RadioButton { Style = S("Segment"), Content = note != null && mark == null ? (object)Noted(labels[i],note) : labels[i],
                GroupName = group, IsChecked = i == selected };
            if (mark != null) { AutomationProperties.SetName(option,labels[i] + ", " + MarkName(mark)); option.ToolTip = MarkName(mark) + "\n" + T("consoleMarksHint"); }
            else if (note != null) AutomationProperties.SetName(option,labels[i] + ", " + note);
            if (i != selected) Unavailable(option,off,i);
            option.Checked += delegate { Guard(delegate { changed(index); }); };
            row.Children.Add(option);
        }
        return SegmentFrame(name,row,enabled);
    }
    FrameworkElement TabStrip(string name,string[] labels,int selected,Action<int> changed) {
        var row = new StackPanel { Orientation = Orientation.Horizontal };
        string group = "tab" + Guid.NewGuid().ToString("N");
        for (int i = 0; i < labels.Length; i++) {
            int index = i;
            var tab = new RadioButton { Style = S("Tab"), Content = labels[i], GroupName = group, IsChecked = i == selected };
            tab.Checked += delegate { Guard(delegate { changed(index); }); };
            row.Children.Add(tab);
        }
        KeyboardNavigation.SetDirectionalNavigation(row,KeyboardNavigationMode.Cycle);
        var strip = new Border { BorderBrush = P("Edge"), BorderThickness = new Thickness(0,0,0,1), Child = row };
        AutomationProperties.SetName(strip,name);
        return strip;
    }
    UIElement Noted(string label,string note) {
        var row = new StackPanel { Orientation = Orientation.Horizontal };
        var words = new TextBlock { Text = label, VerticalAlignment = VerticalAlignment.Center }; Kit.SetCenterText(words,true);
        var faint = new TextBlock { Text = note, Opacity = 0.65, Margin = new Thickness(8,0,0,0), VerticalAlignment = VerticalAlignment.Center };
        Kit.SetCenterText(faint,true);
        row.Children.Add(words); row.Children.Add(faint);
        return row;
    }
    UIElement Marked(string label,string mark) {
        var row = new StackPanel { Orientation = Orientation.Horizontal };
        var words = new TextBlock { Text = label, VerticalAlignment = VerticalAlignment.Center }; Kit.SetCenterText(words,true);
        var letters = new TextBlock { Text = mark, FontSize = 10.5, Opacity = 0.65, Margin = new Thickness(6,0,0,0), VerticalAlignment = VerticalAlignment.Center,
            ToolTip = MarkName(mark) + "\n" + T("consoleMarksHint") };
        Kit.SetCenterText(letters,true);
        row.Children.Add(words); row.Children.Add(letters);
        return row;
    }
    string MarkName(string mark) { return mark == "S" ? "Series S" : mark == "X" ? "Series X" : T("consoleMarkBoth"); }
    CheckBox Switch(string name,bool on,bool enabled,Action<bool> changed) {
        var check = new CheckBox { Style = S("Switch"), IsChecked = on, IsEnabled = enabled };
        AutomationProperties.SetName(check,name);
        check.Click += delegate { SlideKnob(check); Guard(delegate { changed(check.IsChecked == true); }); };
        return check;
    }
    double ContentMax { get { return view.Width >= 3200 ? 2400 : 2000; } }
    bool WideView { get { return view.Width >= 2200; } }
    ScrollViewer Scroll(UIElement content) {
        var frame = new Border { Child = content, MaxWidth = ContentMax };
        var page = new ScrollViewer { Style = S("PageScroll"), Content = frame, VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Focusable = false, PanningMode = PanningMode.VerticalOnly };
        return PageScroller(page);
    }
    StackPanel Page() { return new StackPanel { Margin = new Thickness(40,32,40,40) }; }
    internal const double PageTitleSize = 28, SectionTitleSize = 20, CardTitleSize = 17;
    internal const double SideItemHeight = 40;
    void PageTitle(Panel body,string title,string subtitle) {
        var head = Heading(title,PageTitleSize,P("Ink")); body.Children.Add(head);
        if (!String.IsNullOrEmpty(subtitle)) { var s = Hints.Mark(Text(subtitle,14,P("Muted"))); s.Margin = new Thickness(0,6,0,0); s.MaxWidth = 720; s.HorizontalAlignment = HorizontalAlignment.Left; body.Children.Add(s); }
        body.Children.Add(new Border { Height = 24 });
    }
    string BuildId { get { return build.patched_tree ?? "unknown"; } }
    string BuildText(string id) { return id == "unknown" ? T("unknown") : id.Substring(0,Math.Min(12,id.Length)); }
    string EngineVersion {
        get {
            if (demo) return "a8639551";
            try {
                string note = Path.Combine(Engine.Folder,"COMMIT.txt");
                if (File.Exists(note)) {
                    var words = File.ReadAllText(note).Split(new[]{' ','\t','\r','\n'},StringSplitOptions.RemoveEmptyEntries);
                    if (words.Length > 0 && System.Text.RegularExpressions.Regex.IsMatch(words[0],"^[0-9a-f]{7,40}$")) {
                        string commit = words[0].Substring(0,Math.Min(8,words[0].Length));
                        return words.Length > 1 && System.Text.RegularExpressions.Regex.IsMatch(words[1],"^kv[0-9]+[a-z]?$") ? words[1] + " · " + commit : commit;
                    }
                }
            } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException)) throw; }
            if (!String.IsNullOrEmpty(build.revision)) return (String.IsNullOrEmpty(build.name) ? "" : build.name + " · ") + build.revision.Substring(0,Math.Min(8,build.revision.Length));
            return BuildText(BuildId);
        }
    }
    Tuning Tuned {
        get {
            var engine = HeedEngineCard();
            var t = Tuning.For(hardware,demo || Engine.HasFsr(Engine.Folder),demo || Engine.HasXess(Engine.Folder));
            if (t != null && engine != null && (engine.VideoMemoryGiB == 0 || Math.Abs(engine.VideoMemoryGiB - Hardware.GiB(hardware.Preferred.vram)) <= 1))
                t.AfterGame(engine);
            var screen = t == null ? null : Monitors().FirstOrDefault(m => m.Primary) ?? Monitors().FirstOrDefault();
            if (screen != null) t.FitOutput(screen.Width,screen.Height);
            return t;
        }
    }
    FrameGen HeedEngineCard() {
        var engine = demo ? null : FrameGen.FromFile(Path.Combine(Path.GetDirectoryName(GraphicsSettings.PathIn(LatestHome)),"capabilities.json"));
        var gpu = hardware == null ? null : hardware.Preferred;
        if (gpu != null) gpu.EngineSeries = EngineSeriesFor(gpu,engine);
        return engine;
    }
    internal static int EngineSeriesFor(Gpu gpu,FrameGen engine) {
        return engine != null && gpu != null && gpu.Nvidia && engine.RtxSeries >= 20
            && (engine.VideoMemoryGiB == 0 || Math.Abs(engine.VideoMemoryGiB - Hardware.GiB(gpu.vram)) <= 1) ? engine.RtxSeries : 0;
    }
    bool FrameGenerationOffered { get { var t = Tuned; return t == null || t.FrameGenerationOffered; } }
    string TuningSummary(Tuning t,bool everything) {
        var parts = new List<string>();
        if (everything) {
            parts.Add(ConsoleName(t.Console));
            parts.Add(T("summaryStream",(t.StreamBudget == 0 ? T("budgetGame") : T("megabytes",t.StreamBudget.ToString("N0",locale.Culture))).ToLower(locale.Culture)));
        }
        parts.Add(t.Upscaler == "off" ? T("gameDefault") : t.Upscaler.ToUpperInvariant() + " " + ModeName(t.Upscaler,t.DlssMode));
        parts.Add(T("fps",t.FrameRate));
        if (t.Reflex == "on") parts.Add("Reflex");
        if (t.FrameGeneration != null && t.FrameGeneration != "off") parts.Add(T("summaryFg",GeneratorName(t.FrameGeneration,null) + " ×" + FrameGen.Multiplier(t.FrameGeneration)));
        parts.Add(t.RayTracing ? T("summaryRtOn") + (Tuning.RayTracingToConfirm ? " " + T("toConfirm") : "") : T("summaryRtOff"));
        parts.Add(T("summaryTextures",T(t.TextureDetail == 0 ? "textureFull" : t.TextureDetail == 1 ? "textureDown1" : "textureDown2").ToLower(locale.Culture)));
        if (everything && t.NoRebar) parts.Add(T("summaryNoRebar"));
        return String.Join(" · ",parts);
    }
    void KeepRecommended() {
        var tuned = Tuned;
        if (demo || tuned == null) return;
        foreach (string where in AllSettingsHomes().ToList()) {
            if (!File.Exists(GraphicsSettings.PathIn(where))) continue;
            var g = GraphicsSettings.Load(where);
            var t = GraphicsGoal.For(tuned,GoalOf(GameOfHome(where)));
            if (g.ReadOnly || g.HasRecommended(t)) continue;
            g.SetRecommended(t);
            try { g.Save(where,"launcher"); } finally { SharedWritten(); }
        }
    }
    bool SettleForHardware(Hardware fresh) {
        bool changed = false;
        Guard(delegate { if (SettleStream(fresh)) changed = true; });
        Guard(delegate { if (ArcRtOnce(fresh)) changed = true; });
        Guard(KeepRecommended);
        return changed;
    }
    bool ArcRtOnce(Hardware h) {
        var gpu = h == null ? null : h.Preferred;
        if (demo || !ArcRt.OffByDefault(gpu) || prefs.arcRtReset) return false;
        bool changed;
        int off;
        try { off = ArcRt.Run(home,prefs,gpu,AllSettingsHomes().ToList(),out changed); } finally { SharedWritten(); }
        if (!changed && off == 0) return false;
        if (changed) Persist();
        if (Diagnostics.Enabled)
            Diagnostics.LauncherLog(home,"Intel Arc: ray tracing off in " + off + " settings file(s) where it came from the default, once (test.46)"
                + (changed ? "" : "; a file to try again at the next start"));
        return off > 0;
    }
    bool SettleStream(Hardware h) {
        if (demo) return false;
        var said = Tuning.Settle(prefs,h);
        if (said.Count == 0) return false;
        Persist();
        foreach (string line in said) StreamLog(line);
        return true;
    }
    void StreamLog(string line) { if (line != null && !demo && Diagnostics.Enabled) Diagnostics.LauncherLog(home,line); }
    void ApplyTuning(Tuning t,bool allGames) {
        if (t == null) return;
        prefs.console = t.Console; prefs.TakeStream(t.StreamBudget); prefs.cardBudget = t.CardBudget;
        foreach (var game in prefs.library) {
            if (!allGames && game.lastPlayed != 0) continue;
            if (game.console != t.Console) { game.shaders = "never"; game.prepared = 0; }
            game.console = t.Console;
        }
        Persist(); UpdateStatus();
        var primary = Monitors().FirstOrDefault(m => m.Primary);
        if (demo) {
            var d = demoGraphics ?? (demoGraphics = GraphicsSettings.Defaults());
            d.RecommendPicture(t); d.SetRecommended(t); d.DisplayDefaults(primary != null && primary.Wide);
            return;
        }
        foreach (string where in AllSettingsHomes().ToList()) {
            var g = GraphicsSettings.Ensure(where,prefs.language);
            if (g.ReadOnly) continue;
            g.RecommendPicture(t); g.SetRecommended(t);
            g.DisplayDefaults(primary != null && primary.Wide);
            try { g.Save(where,"launcher"); } finally { SharedWritten(); }
        }
    }
    DateTime Now { get { return demo ? Demo.Clock : DateTime.UtcNow; } }

    string Size(long n) {
        var unit = n >= 1073741824 ? "GiB" : n >= 1048576 ? "MiB" : n >= 1024 ? "KiB" : "B";
        double divisor = unit == "GiB" ? 1073741824 : unit == "MiB" ? 1048576 : unit == "KiB" ? 1024 : 1;
        return (n / divisor).ToString("0.#",locale.Culture) + " " + T(unit == "B" ? "bytes" : unit.ToLowerInvariant());
    }
    string Played(long seconds) {
        if (seconds <= 0) return T("notPlayed");
        long minutes = Math.Max(1,seconds / 60);
        if (minutes < 60) return T("durationMinutes",minutes);
        return minutes % 60 == 0 ? T("durationHours",minutes / 60) : T("durationHoursMinutes",minutes / 60,minutes % 60);
    }
    string Cap(string s) { return s.Length == 0 ? s : Char.ToUpper(s[0],locale.Culture) + s.Substring(1); }
    string Ago(DateTime? utc) {
        if (!utc.HasValue) return T("never");
        var span = Now - utc.Value;
        if (span.TotalMinutes < 1) return T("justNow");
        if (span.TotalHours < 1) return T("minutesAgo",(int)span.TotalMinutes);
        int days = (Now.ToLocalTime().Date - utc.Value.ToLocalTime().Date).Days;
        if (days == 0) return T("hoursAgo",(int)span.TotalHours);
        if (days == 1) return T("yesterday");
        if (days < 7) return T("daysAgo",days);
        return utc.Value.ToLocalTime().ToString("d MMM yyyy",locale.Culture);
    }
    string Grouped(int n) { return n.ToString("N0",locale.Culture); }
    string ShaderLabel(GameEntry g) { return CopyIssue(g) != null ? T("copyUnrecognized") : g.PartlyPrepared ? T("shadersPartial") : ShaderLabel(g.shaders); }
    Brush ShaderBrush(GameEntry g) { return CopyIssue(g) != null || g.PartlyPrepared ? P("Amber") : ShaderBrush(g.shaders); }
    string LeftByPrep(GameEntry g) {
        var parts = new List<string>();
        if (g.shaders == "ready" && g.prepMissing > 0) parts.Add(T("prepWaitingWorld",Grouped(g.prepMissing)));
        if (g.shaders == "ready" && g.prepFailed > 0) parts.Add(T("prepFailedLine",Grouped(g.prepFailed)));
        return parts.Count == 0 ? null : String.Join("  ·  ",parts);
    }
    string ShaderLabel(string state) {
        return T(state == "ready" ? "shadersReady" : state == "needed" ? "warmupNeeded" : "neverWarmed");
    }
    Brush ShaderBrush(string state) { return P(state == "ready" ? "AccentLine" : state == "needed" ? "Amber" : "Never"); }
    string ConsoleName(string console) { return T(console == "series-s" ? "seriesS" : "seriesX"); }

    void Draw() {
        CloseTour(false);
        navigation.Clear();
        LoadStyles();
        drawnFor = Materials.Seen;
        pal = new Palette(dark); pal.Publish(Resources); Resources["MonoFace"] = Mono; FontFamily = TextFace;
        Language = XmlLanguage.GetLanguage(locale.Culture.IetfLanguageTag);
        Materials.Reduced = prefs.solidPanels; WindowFrame.Reduced = prefs.solidPanels; GlassDialog.Preferred = dark;
        Background = windowGlass ? Brushes.Transparent : P("Window");
        root = new Grid { Background = RailFill, Margin = frameInset }; Content = root;
        Glass.SetDark(root,dark);
        layers.Clear(); focusOwed = null;
        layout = new Grid();
        layout.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(RailWidth) });
        layout.ColumnDefinitions.Add(new ColumnDefinition());
        layout.Children.Add(Rail());
        var surface = new Grid { Background = P("Page"), ClipToBounds = true }; Grid.SetColumn(surface,1);
        surface.Children.Add(Ambient());
        surface.Children.Add(new Border { Width = 1, HorizontalAlignment = HorizontalAlignment.Left, Background = P("PaneEdge"), IsHitTestVisible = false });
        var main = new Grid();
        main.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        main.RowDefinitions.Add(new RowDefinition());
        if (playing && playGame != null) main.Children.Add(SessionBar());
        search = SearchField();
        stage = new Grid(); Grid.SetRow(stage,1); main.Children.Add(stage);
        surface.Children.Add(main);
        layout.Children.Add(surface);
        root.Children.Add(layout);
        overlay = new Layers { Raised = LayerUp, Dropped = LayerDown }; root.Children.Add(overlay);
        toastHost = new StackPanel { HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(RailWidth + 16,TopBarHeight + 18,16,0) };
        root.Children.Add(toastHost);
        root.Children.Add(CaptionButtons());
        RenderPage(false);
        UpdateStatus();
    }
    UIElement Ambient() {
        var host = new Grid { IsHitTestVisible = false, ClipToBounds = true };
        if (Materials.Contrast) return host;
        Func<object,double> number = o => Convert.ToDouble(o,CultureInfo.InvariantCulture);
        foreach (Dictionary<string,object> glow in (System.Collections.ArrayList)Tokens.Get(dark ? "gradient.sky.glows" : "gradient.skyLight.glows")) {
            var c = Tokens.Color((string)glow["color"]);
            var center = (System.Collections.ArrayList)glow["center"]; var radius = (System.Collections.ArrayList)glow["radius"];
            var at = new Point(number(center[0]),number(center[1]));
            var brush = new RadialGradientBrush { Center = at, GradientOrigin = at, RadiusX = number(radius[0]), RadiusY = number(radius[1]) };
            brush.GradientStops.Add(new GradientStop(Color.FromArgb((byte)Math.Round(255 * number(glow["alpha"])),c.R,c.G,c.B),0));
            brush.GradientStops.Add(new GradientStop(Color.FromArgb(0,c.R,c.G,c.B),1));
            brush.Freeze();
            host.Children.Add(new Border { Background = brush });
        }
        return host;
    }
    internal const double RailWidth = 224;
    internal const int RailGames = 12;
    string railSelected;
    bool navSetting, railSetup;
    readonly List<Tuple<string,Border,string>> railCovers = new List<Tuple<string,Border,string>>();
    sealed class RailLine { internal GameEntry Game; internal RadioButton Item; internal FrameworkElement Row; internal Border Dot; internal TextBlock Words; }
    readonly List<RailLine> railLines = new List<RailLine>();
    static string GameKey(GameEntry g) { return "game:" + g.path; }
    List<GameEntry> RailList() {
        var list = Library.View(prefs.library,prefs.sort,"",locale.Culture).Take(RailGames).ToList();
        foreach (var keep in new[]{ playing ? playGame : null, warmGame, page == "details" ? current : null }) {
            if (keep == null || list.Contains(keep) || !prefs.library.Contains(keep)) continue;
            if (list.Count >= RailGames) list.RemoveAt(list.Count - 1);
            list.Add(keep);
        }
        return list;
    }
    string RailKey(List<GameEntry> games) {
        if (page != "details") return page;
        return current != null && games.Contains(current) ? GameKey(current) : "library";
    }
    partial void SetupRail(Panel steps,Panel foot);
    UIElement Rail() {
        railCovers.Clear(); navigation.Clear(); railLines.Clear();
        railSetup = page == "setup";
        var games = RailList();
        railSelected = RailKey(games);
        var rail = new DockPanel { Background = Brushes.Transparent, LastChildFill = true };
        var brand = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(24,20,12,26), Height = 24, HorizontalAlignment = HorizontalAlignment.Left };
        brand.Children.Add(Theme.Logo(24,P("Copper")));
        var word = Theme.Logotype(17.5,P("Ink"),Cyrillic ? Theme.DisplayPlain : null); word.Margin = new Thickness(6,0,0,0); brand.Children.Add(word);
        AutomationProperties.SetName(brand,"Coroq");
        DockPanel.SetDock(brand,Dock.Top); rail.Children.Add(brand);
        var foot = new StackPanel { Margin = new Thickness(12,8,12,18) };
        var steps = new StackPanel { Margin = new Thickness(12,0,12,12) };
        if (railSetup) SetupRail(steps,foot);
        else {
            NavItem(foot,"news",Icons.Of("sparkles"),T("news"),UpdateWaiting);
            NavItem(foot,"help",Icons.Of("life-buoy"),T("navHelp"),null);
            NavItem(foot,"settings",Icons.Of("settings"),T("settings"),null);
            tourTargets["news"] = navigation["news"]; tourTargets["help"] = tourTargets["report"] = navigation["help"];
        }
        var version = Words(T("railVersion",Product.Version),12.5,16,P("Faint")); version.Margin = new Thickness(12,12,12,0); foot.Children.Add(version);
        DockPanel.SetDock(foot,Dock.Bottom); rail.Children.Add(foot);
        if (railSetup) { rail.Children.Add(steps); return rail; }
        var head = new StackPanel { Margin = new Thickness(12,0,12,0) };
        NavItem(head,"library",Icons.Of("library-big"),T("library"),null);
        var games2 = new DockPanel { Margin = new Thickness(12,18,6,6), Height = 26 };
        var add = Btn("",AddGamesDialog,"IconStyle",Icons.Of("plus")); add.MinHeight = 26; add.MinWidth = 26;
        add.ToolTip = T("addGames") + "  Ctrl+O"; AutomationProperties.SetName(add,T("addGames")); add.IsEnabled = !demo || Motion.Still;
        tourTargets["add"] = add;
        DockPanel.SetDock(add,Dock.Right); games2.Children.Add(add);
        games2.Children.Add(Words(T("railGames"),12.5,20,P("Faint"),500));
        head.Children.Add(games2);
        DockPanel.SetDock(head,Dock.Top); rail.Children.Add(head);
        foreach (var g in games) steps.Children.Add(GameNavItem(g));
        var scroll = new ScrollViewer { Style = S("PageScroll"), Content = steps, VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Focusable = false };
        Glide(scroll);
        rail.Children.Add(scroll);
        return rail;
    }
    void NavItem(Panel nav,string key,string glyph,string label,string tag) {
        var item = new RadioButton { Style = S("Nav"), GroupName = "nav", IsChecked = railSelected == key };
        var row = new DockPanel();
        var icon = Glyph(glyph,18,null); icon.Margin = new Thickness(0,0,12,0); icon.VerticalAlignment = VerticalAlignment.Center;
        icon.SetBinding(TextBlock.ForegroundProperty,new System.Windows.Data.Binding { Path = new PropertyPath(Kit.IconBrushProperty), Source = item });
        DockPanel.SetDock(icon,Dock.Left); row.Children.Add(icon);
        if (!String.IsNullOrEmpty(tag)) { var said = Words(tag,12.5,16,P("AccentLine"),500); said.Margin = new Thickness(8,0,0,0); DockPanel.SetDock(said,Dock.Right); row.Children.Add(said); }
        var text = new TextBlock { Text = label, VerticalAlignment = VerticalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis };
        Kit.SetCenterText(text,true);
        row.Children.Add(text);
        item.Content = row;
        AutomationProperties.SetName(item,String.IsNullOrEmpty(tag) ? label : label + ", " + tag);
        item.Checked += delegate { if (item.IsLoaded && !navSetting) Go(key); };
        navigation[key] = item;
        nav.Children.Add(item);
    }
    FrameworkElement GameNavItem(GameEntry g) {
        string key = GameKey(g);
        var item = new RadioButton { Style = S("Nav"), GroupName = "nav", IsChecked = railSelected == key, MinHeight = Tokens.Number("control.railGame") };
        var row = new DockPanel { Margin = new Thickness(-2,0,0,0) };
        var thumb = Theme.ClipRound(new Grid { Width = 30, Height = 40, Margin = new Thickness(0,0,12,0), VerticalAlignment = VerticalAlignment.Center },"thumb");
        var cover = new Border { ClipToBounds = true };
        var a = ArtFor(g);
        cover.Child = a.Ready ? CoverContent(g,"rail",a) : new Border { Background = P("Field") };
        railCovers.Add(Tuple.Create(g.path,cover,"rail"));
        thumb.Children.Add(cover);
        thumb.Children.Add(new Border { CornerRadius = Theme.Round("thumb"), BorderBrush = P("Edge"), BorderThickness = new Thickness(1) });
        DockPanel.SetDock(thumb,Dock.Left); row.Children.Add(thumb);
        var line = new RailLine { Game = g, Item = item };
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        words.Children.Add(new TextBlock { Text = g.Title, TextTrimming = TextTrimming.CharacterEllipsis, LineHeight = 20, LineStackingStrategy = LineStackingStrategy.BlockLineHeight });
        var second = new DockPanel();
        line.Dot = (Border)Dot(P("Amber")); line.Dot.Margin = new Thickness(0,0,6,0); DockPanel.SetDock(line.Dot,Dock.Left); second.Children.Add(line.Dot);
        line.Words = Words("",12,16,P("Faint")); second.Children.Add(line.Words);
        line.Row = second; words.Children.Add(second);
        row.Children.Add(words);
        item.Content = row;
        item.ToolTip = g.Title;
        item.Checked += delegate { if (item.IsLoaded && !navSetting && !(page == "details" && current == g)) Go("details",g); };
        navigation[key] = item;
        railLines.Add(line);
        RailSay(line);
        return item;
    }
    string RailNote(GameEntry g,out string tone) {
        tone = "Teal";
        if (playing && playGame == g) return T("playLive");
        tone = "Accent";
        if (g == warmGame) return T("railPreparing",WarmPercent());
        tone = "Faint";
        if (warmQueue.Contains(g)) return T("queued");
        tone = "Amber";
        if (CopyIssue(g) != null || EngineProblemNow() != null) return T("railRepair");
        return g.shaders == "ready" && !g.PartlyPrepared ? null : T("railToPrepare");
    }
    void RailSay(RailLine line) {
        string tone, note = RailNote(line.Game,out tone);
        line.Row.Visibility = note == null ? Visibility.Collapsed : Visibility.Visible;
        line.Dot.Background = P(tone); line.Words.Text = note ?? "";
        AutomationProperties.SetName(line.Item,note == null ? line.Game.Title : line.Game.Title + ", " + note);
    }
    void UpdateStatus() { foreach (var line in railLines) RailSay(line); }
    internal string UpdateWaiting { get { return feedReady; } }
    internal static string ChannelOf(string version) {
        return version != null && version.Contains("-test.") ? "testers" : version != null && version.Contains("-beta.") ? "beta" : "stable";
    }
    internal string ChannelLine() {
        string channel = ChannelOf(Product.Version);
        string literal = T(channel == "testers" ? "channelTesters" : channel == "beta" ? "channelBeta" : "channelStable");
        return "Coroq " + Product.Version + " \u00B7 " + literal;
    }
    void Go(string next,GameEntry game = null) {
        if (page == "setup" && next != "setup") LeaveSetup();
        if (next != page) { settingsQuery = ""; searchGroups = null; gameRows = null; }
        if (game != null) current = game;
        if (next == page && game == null) return;
        page = next;
        if (layout != null && (railSetup || page == "details" && current != null && !navigation.ContainsKey(GameKey(current)))) RefreshRail();
        string key = page == "details" && current != null && navigation.ContainsKey(GameKey(current)) ? GameKey(current) : page == "details" ? "library" : page;
        navSetting = true;
        try {
            foreach (var pair in navigation) {
                bool on = pair.Key == key;
                if (pair.Value.IsChecked != on) pair.Value.IsChecked = on;
            }
        } finally { navSetting = false; }
        RenderPage(tour == null);
        UpdateStatus();
        if (page == "details") GameTourWhenReady();
    }
    internal static string ShortVersion(string version) {
        if (String.IsNullOrEmpty(version)) return version ?? "";
        int at = version.LastIndexOf('-');
        return at >= 0 && at < version.Length - 1 ? version.Substring(at + 1) : version;
    }
    TextBox SearchField() {
        var box = new TextBox { Style = S("Search"), Tag = T("searchHint"), Text = query, Width = 280 };
        AutomationProperties.SetName(box,T("searchHint"));
        box.TextChanged += delegate {
            if (box.Text == query) return;
            query = box.Text;
            if (page != "library") Go("library"); else RefillLibrary();
        };
        return box;
    }
    readonly List<Tuple<string,Border,string>> coverHosts = new List<Tuple<string,Border,string>>();
    void OpenTab(GameEntry g,string tab) {
        bool same = page == "details" && current == g;
        detailsTab = tab;
        if (!same) { Go("details",g); return; }
        RenderPage(false);
        if (tour == null) Motion.Come(tabBody,6,240);
    }
    Action pageFit;
    void RenderPage(bool animate) {
        pageBleeds = captionArt = false; pageFit = null;
        coverHosts.Clear(); tintSlots.Clear(); warmRow = null; warmPercents.Clear();
        pageScroll = null; gameColumnHost = null; gameSplit = null; gameScroll = null;
        FrameworkElement content;
        if (page == "details" && (current == null || !prefs.library.Contains(current))) page = "library";
        try {
            switch (page) {
                case "details": content = DetailsPage(current); break;
                case "warmup": content = WarmupPage(); break;
                case "settings": content = SettingsPage(); break;
                case "setup": content = SetupPage(); break;
                case "news": content = NewsPage(); break;
                case "help": content = HelpPage(); break;
                default: content = LibraryPage(); break;
            }
            if (FailProbe != null && FailProbe("page:" + page)) throw new InvalidOperationException("self-test: the page " + page + " fails");
        } catch (Exception ex) { content = PageFailed("page " + page,ex); }
        stage.Children.Clear(); stage.Children.Add(content);
        bool barred = playing && playGame != null;
        stage.Margin = new Thickness(0,pageBleeds || barred ? 0 : TopBarHeight,0,0);
        CaptionTone(captionArt && !barred);
        if (railSetup != (page == "setup")) RefreshRail();
        if (animate) Motion.Come(content,6,280);
    }
    void Keys(object sender,KeyEventArgs e) {
        if (escaping) return;
        if (TourKeys(e)) { e.Handled = true; return; }
        if (keyCapture && (page == "settings" || page == "details")) { Guard(delegate { OverlayKeyPressed(e); }); e.Handled = true; return; }
        if (bindAction >= 0 && (page == "settings" || page == "details")) { Guard(delegate { BindKeyPressed(e); }); e.Handled = true; return; }
        if (e.Key == Key.Escape && DropdownOpen(Keyboard.FocusedElement as DependencyObject)) return;
        if (pageHeld > 0) { LayerKeys(e); return; }
        if (PageKeys(e)) { e.Handled = true; return; }
        string shortcut = ShortcutOf(e.Key,Keyboard.Modifiers,TypingIn(Keyboard.FocusedElement));
        bool ctrl = shortcut != null;
        if (!padSending) padLast = false;
        if (e.Key == Key.Escape && page == "details" && ClosePresets()) { e.Handled = true; return; }
        if (SearchablePage && OpensSearch(shortcut == "search-settings",e.Key,null,false)) { OpenSettingsSearch(false); e.Handled = true; return; }
        if (SearchablePage && e.Key == Key.Escape && settingsSearch != null && (settingsSearch.IsKeyboardFocused || settingsSearch.Text.Length > 0)) {
            SearchEscape(); e.Handled = true; return;
        }
        if (shortcut == "search") { if (page != "library") Go("library"); search.Focus(); search.SelectAll(); e.Handled = true; }
        else if (shortcut == "add" && !working) { Guard(AddGamesDialog); e.Handled = true; }
        else if (shortcut == "play" && !working && !(Keyboard.FocusedElement is Button && page == "library")) {
            var g = page == "details" ? current : page == "library" ? Library.Recent(prefs.library) : null;
            if (g != null) { Guard(delegate { Launch(g); }); e.Handled = true; }
        }
        else if (shortcut == "section" && page == "settings") { NextSection((Keyboard.Modifiers & ModifierKeys.Shift) != 0 ? -1 : 1); e.Handled = true; }
        else if (ctrl && shortcut.StartsWith("page:",StringComparison.Ordinal) && !working) { Go(shortcut.Substring(5)); e.Handled = true; }
        else if (e.Key == Key.Escape) {
            if (search.IsKeyboardFocused && search.Text.Length > 0) { search.Text = ""; e.Handled = true; }
            else if (search.IsKeyboardFocused) { Keyboard.Focus(stage); e.Handled = true; }
            else if (page == "details") { Go("library"); e.Handled = true; }
        } else if (e.Key == Key.Down && search.IsKeyboardFocused && page == "library") {
            var first = FindTile(stage); if (first != null) { first.Focus(); e.Handled = true; }
        }
    }
    internal static string ShortcutOf(Key key,ModifierKeys modifiers,bool typing) {
        if ((modifiers & ModifierKeys.Control) == 0 || (modifiers & ModifierKeys.Alt) != 0 || typing) return null;
        switch (key) {
            case Key.D1: return "page:library";
            case Key.D2: return "page:news";
            case Key.D3: return "page:help";
            case Key.D4: return "page:settings";
            case Key.K: return "search";
            case Key.F: return "search-settings";
            case Key.O: return "add";
            case Key.Enter: return "play";
            case Key.Tab: return "section";
            default: return null;
        }
    }
    internal static bool TypingIn(object focused) { return focused is System.Windows.Controls.Primitives.TextBoxBase || focused is PasswordBox; }
    static Button FindTile(DependencyObject node) {
        for (int i = 0; i < VisualTreeHelper.GetChildrenCount(node); i++) {
            var child = VisualTreeHelper.GetChild(node,i);
            var b = child as Button;
            if (b != null && b.Tag is GameEntry) return b;
            var found = FindTile(child);
            if (found != null) return found;
        }
        return null;
    }

    Border dropLayer;
    void DropOverlay(bool show) {
        if (overlay == null) return;
        if (!show) { if (dropLayer != null) overlay.Children.Remove(dropLayer); dropLayer = null; return; }
        if (dropLayer != null) return;
        var frame = new Grid { Margin = new Thickness(20) };
        frame.Children.Add(new Plate { Stroke = P("AccentLine"), StrokeThickness = 2, Dashes = new DoubleCollection { 6, 5 }, Role = "dialog" });
        var center = new StackPanel { HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
        var tile = IconTile("\uE896","Accent",72); tile.HorizontalAlignment = HorizontalAlignment.Center;
        center.Children.Add(tile);
        var t = Heading(T(DropKind == "mods" ? "modsDropTitle" : "dropTitle"),PageTitleSize,P("Ink")); t.Margin = new Thickness(0,18,0,6); t.HorizontalAlignment = HorizontalAlignment.Center; center.Children.Add(t);
        var d = Text(T(DropKind == "mods" ? "modsDropHint" : "dropHint"),14,P("Muted")); d.HorizontalAlignment = HorizontalAlignment.Center; d.TextAlignment = TextAlignment.Center; center.Children.Add(d);
        frame.Children.Add(center);
        dropLayer = new Border { Background = P("Shade"), Child = frame, IsHitTestVisible = false };
        overlay.Children.Add(dropLayer);
        Motion.Enter(dropLayer,0,0,160);
    }
    internal void FolderWarnings() {
        var message = Text(prefs.ProfileIssue.Text(locale) + "\n" + T("folderProfileOff"),13,P("Muted"));
        Toast(T("settings"),null,"error",sticky:true,content:message);
    }
    internal void HomeFallback(string wanted,string reason) {
        if (FolderPath.Enabled && reason.StartsWith("folder",StringComparison.Ordinal) && locale.Strings.ContainsKey(reason))
            reason = T(reason);
        Toast(T("homeFallbackTitle"),T("homeFallback",wanted,reason,home),"error",Btn(T("logsFolder"),delegate { Reveal(home); },"Button",""),true);
    }
    internal void GraphicsSetAside(string path) {
        Toast(T("graphicsSetAsideTitle"),T("graphicsSetAside",Path.GetFileName(path)),"error",Btn(T("logsFolder"),delegate { Reveal(home); },"Button",GlyphOf(0xE838)),true);
    }
    internal void SettingsSetAside(string path) {
        Toast(T("settingsSetAsideTitle"),T("settingsSetAside",Path.GetFileName(path)),"error",Btn(T("logsFolder"),delegate { Reveal(home); },"Button","\uE838"),true);
    }
    FrameworkElement Progress(double fraction,out ScaleTransform fill,double height = 4,Thickness margin = default(Thickness)) {
        var track = Theme.ClipRound(new Grid { Height = height, Margin = margin },"bar");
        track.Children.Add(new Border { Background = P("Edge") });
        var bar = new LinearGradientBrush { StartPoint = new Point(0,0), EndPoint = new Point(1,0) };
        bar.GradientStops.Add(new GradientStop(pal["Copper"],0)); bar.GradientStops.Add(new GradientStop(pal["AccentLine"],1));
        fill = new ScaleTransform(0,1);
        var indicator = new Border { Background = bar, RenderTransform = fill, RenderTransformOrigin = new Point(0,0.5) };
        track.Children.Add(indicator);
        if (fraction < 0) {
            var flow = new LinearGradientBrush { StartPoint = new Point(0,0), EndPoint = new Point(1,0) };
            flow.GradientStops.Add(new GradientStop(Color.FromArgb(0,pal["Copper"].R,pal["Copper"].G,pal["Copper"].B),0));
            flow.GradientStops.Add(new GradientStop(pal["Copper"],0.55)); flow.GradientStops.Add(new GradientStop(pal["Accent"],1));
            var segment = new Border { Background = flow, HorizontalAlignment = HorizontalAlignment.Left, IsHitTestVisible = false };
            var shift = new TranslateTransform();
            segment.RenderTransform = shift;
            track.SizeChanged += delegate {
                double w = track.ActualWidth; if (w <= 0) return;
                double part = w * Tokens.Number("motion.still.segment");
                segment.Width = part;
                if (Motion.Still) { shift.X = (w - part) / 2; return; }
                Motion.Endless(shift,TranslateTransform.XProperty,new DoubleAnimation(-part,w + part * 0.5,TimeSpan.FromMilliseconds(Tokens.Number("motion.still.flow"))) {
                    RepeatBehavior = RepeatBehavior.Forever, EasingFunction = new CubicEase { EasingMode = EasingMode.EaseInOut } },segment);
            };
            track.Children.Add(segment);
            return track;
        }
        Motion.To(fill,ScaleTransform.ScaleXProperty,Math.Max(0,Math.Min(1,fraction)),Motion.Still ? 0 : 500);
        return track;
    }
    async void Work(Func<Task> action,string message,Action after = null,Action finished = null,string success = null,bool session = false) {
        if (working) return;
        working = true; if (!session) SetBusy(true,message);
        string failure = null;
        try { await action(); }
        catch (Exception ex) { failure = locale.Error(ex); if (session && Diagnostics.Enabled) Diagnostics.LauncherLog(home,SessionFailure(ex)); }
        finally {
            working = false;
            if (after != null) try { after(); } catch (Exception ex) { if (failure == null) failure = locale.Error(ex); }
            SetBusy(false,null);
        }
        Draw();
        if (failure != null) Toast(T("failedTitle"),failure,"error");
        else if (success != null || message != null) Toast(T("done"),success ?? message,"success");
        if (finished != null) Guard(finished);
    }
    internal static string SessionFailure(Exception ex) {
        string words = ex is Problem ? new Locale("en","en").Error(ex) : ex.GetType().Name + ": " + ex.Message;
        return "Session: the launch stopped on an error: " + System.Text.RegularExpressions.Regex.Replace(words ?? "",@"\s*[\r\n]+\s*"," ").Trim();
    }

    GameEntry AddGame(string path) {
        var game = Installation.Select(path); Files.Separate(game.Root,prefs.ActiveData); Files.Separate(game.Root,prefs.ActiveCache);
        var existing = Library.Find(prefs,game.Image);
        if (GameFolder.Enabled) existing = TakeStale(game,existing);
        if (existing != null) return existing;
        if (prefs.library.Count >= Library.Limit) throw new Problem("libraryFull");
        var entry = new GameEntry { path = game.Image, added = DateTime.UtcNow.Ticks, monitor = prefs.monitor, preload = prefs.preload, console = prefs.console,
            fullWanted = CompleteChosen, goal = prefs.goal };
        try { entry.title = GamePackage.Read(game.Root).Title; } catch (Problem) {}
        prefs.library.Add(entry);
        gamesTaken++;
        return entry;
    }
    void AddGames(IEnumerable<string> paths) {
        GameEntry last = null; var errors = new List<string>(); int added = 0, before = prefs.library.Count;
        gamesTaken = 0; libraryTidied = false;
        foreach (var path in paths) {
            try { last = AddGame(path); }
            catch (Exception ex) { if (ex is OutOfMemoryException) throw; errors.Add(Path.GetFileName(path.TrimEnd('\\')) + " · " + locale.Error(ex)); }
        }
        added = GameFolder.Enabled ? gamesTaken : prefs.library.Count - before;
        if (added > 0 || libraryTidied) { if (last != null) prefs.executable = last.path; Persist(); }
        query = ""; page = "library"; Draw();
        if (added > 0) Toast(T("added",added),added == 1 && last != null ? last.Title : null,"success");
        else if (last != null) Toast(T("alreadyAdded"),last.Title,"info");
        if (errors.Count > 0) Toast(T("notAdded"),String.Join("\n",errors.Take(3)),"error");
    }
    void AddGamesDialog() {
        if (demo) return;
        if (page == "setup") { SetupPickFolder(); return; }
        string folder = FolderPicker.Show(this,T("chooseFolder"),PickerStart());
        if (folder == null) return;
        try { Installation.Select(folder); }
        catch (Problem p) {
            if (p.Message == "ambiguous") { AddExeDialog(p.Args.Length > 0 && p.Args[0] is string ? (string)p.Args[0] : folder); return; }
        }
        AddGames(new[]{folder});
    }
    async void FindGames() {
        if (demo || working) return;
        var known = prefs.library.Select(g => g.path).ToList();
        List<string> found = null;
        working = true; SetBusy(true,T("findGamesBusy"));
        try {
            found = await Task.Run(() => GameSearch.Find().Where(folder => {
                try {
                    var game = Installation.Select(folder);
                    return !known.Any(k => Files.Names.Equals(k,game.Image));
                } catch (Exception e) { if (e is Problem || e is IOException || e is UnauthorizedAccessException || GameFolder.Expected(e)) return false; throw; }
            }).ToList());
        } finally { working = false; SetBusy(false,null); }
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Library: game search found " + found.Count + " new game folder(s)");
        if (found.Count == 0) { Toast(T("findGamesNone"),T("findGamesNoneHint"),"info"); return; }
        AddGames(found);
    }
    void AddExeDialog(string start) {
        if (demo) return;
        var d = new OpenFileDialog { Filter = T("execFilter") + " (*.exe)|*.exe", CheckFileExists = true, Title = T("chooseExe"), Multiselect = true };
        if (start == null && !String.IsNullOrEmpty(prefs.executable) && File.Exists(prefs.executable)) start = Path.GetDirectoryName(prefs.executable);
        if (start != null && Directory.Exists(start)) d.InitialDirectory = start;
        if (d.ShowDialog(this) == true) AddGames(d.FileNames);
    }
    internal void OpenArgument(string path) {
        if (page == "setup") LeaveSetup();
        Guard(delegate {
            var entry = AddGame(path); prefs.executable = entry.path; Persist();
            current = entry; page = "details"; Draw(); Launch(entry);
        });
    }
    void Remove(GameEntry g) {
        if (demo || working || g == warmGame) return;
        Ask(T("removeGame"),T("confirmRemove",g.Title),T("removeGame"),delegate {
            prefs.library.Remove(g); warmQueue.Remove(g);
            if (Files.Names.Equals(prefs.executable,g.path)) prefs.executable = Library.Recent(prefs.library) == null ? null : Library.Recent(prefs.library).path;
            Persist(); page = "library"; Draw();
        },true);
    }
    void Reveal(string folder) {
        if (demo) return;
        if (!Directory.Exists(folder)) throw new Problem("folderMissing");
        Process.Start(new ProcessStartInfo(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows),"explorer.exe"),"\"" + folder + "\"") { UseShellExecute = false });
    }
    void Open(string url) {
        if (OpenProbe != null) { OpenProbe(url); return; }
        if (!demo) Process.Start(new ProcessStartInfo(url) { UseShellExecute = true });
    }
    Button IconBtn(string caption,Action act,string style,Geometry mark) {
        var button = new Button { Style = S(style), ToolTip = caption };
        var row = new StackPanel { Orientation = Orientation.Horizontal };
        var shape = new System.Windows.Shapes.Path { Data = mark, Width = 15, Height = 15, Stretch = Stretch.Uniform,
            VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0,0,9,0) };
        shape.SetBinding(System.Windows.Shapes.Shape.FillProperty,new System.Windows.Data.Binding("Foreground") { Source = button });
        row.Children.Add(shape);
        row.Children.Add(new TextBlock { Text = caption, VerticalAlignment = VerticalAlignment.Center });
        button.Content = row;
        AutomationProperties.SetName(button,caption);
        if (act != null) button.Click += delegate { Guard(act); };
        return button;
    }
    internal static string GlyphOf(int code) { return ((char)code).ToString(); }

    void Launch(GameEntry g,bool playNow = false,BenchRun run = null) {
        Guard(WarnLowDisk);
        if (demo || working) return;
        if (bench != null) {
            if (bench.Watch != null) bench.Watch.Stop();
            if (bench.Clocks != null) { bench.Clocks.Dispose(); bench.Clocks = null; }
            StaleBench("its run " + Product.Shown(bench.Folder ?? "?"),run);
        }
        bench = null; benchNote = null;
        launchBegan = false;
        if (launchAfterWarmRun != null && launchAfterWarmRun != run) { StaleBench("a run waiting for the preparation to give way",run); launchAfterWarmRun = null; launchAfterWarm = null; }
        if (warmGame != null) {
            if (playNow || run != null || !PlayGate(g)) GiveWay(g,playNow,run);
            return;
        }
        if (WindowsRefused(true) || EngineBusy(() => Launch(g,playNow,run))) return;
        Guard(delegate { CheckUnfinished(false); });
        if (CommitGate(g,playNow,run)) return;
        if (OutputGate(g,playNow,run)) return;
        if (NvGate(g,playNow,run)) return;
        if (!playNow && PlayGate(g)) return;
        if (detecting != null && !detecting.IsCompleted && !hardwareWaited) { WaitForHardware(() => Launch(g,playNow,run)); return; }
        var game = Installation.Select(g.path); Files.Separate(game.Root,prefs.ActiveData); Files.Separate(game.Root,prefs.ActiveCache);
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Game folder: " + GameFolder.Report(GameFolder.Inspect(game.Root)));
        Files.Probe(prefs.ActiveCache,"cacheUnwritable");
        Files.Probe(prefs.ActiveData,"dataUnwritable");
        GraphicsSettings graphics;
        string graphicsProblem = null;
        string titleHome = TitleHome(g);
        try { graphics = GraphicsSettings.ForLaunch(titleHome,prefs.language); }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; graphicsProblem = locale.Error(e); graphics = GraphicsSettings.Load(titleHome); }
        string preparedConsole = g.shaders == "ready" && g.essentialTotal > 0 ? g.console : null;
        try { if (graphics.TakeConsoleRequest(g,titleHome)) Persist(); }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; if (graphicsProblem == null) graphicsProblem = locale.Error(e); }
        SharedWritten();
        var effective = prefs.For(g);
        string launchConsole = run != null && run.Console != null ? run.Console : cliConsole ?? g.console;
        var command = Product.Command(game,effective,locale,dark,CurrentHardware(),launchConsole);
        bool noMods = run == null && WithoutModsNow(g);
        if (noMods) {
            command.EnvironmentVariables.Remove(Mods.Variable); command.EnvironmentVariables.Remove("COROQ_LOAD_DLLS");
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Session: played once without mods or script hooks on the player's request; the lists are kept for the next launch");
        }
        bool modsLoaded = run == null && (!String.IsNullOrEmpty(command.EnvironmentVariables[Mods.Variable]) || !String.IsNullOrEmpty(command.EnvironmentVariables["COROQ_LOAD_DLLS"]));
        Product.ApplyMarkersAfterLoss(command,MarkersAfterLoss(home));
        int runStream = Tuning.Floored(effective.streamBudget,launchConsole);
        if (runStream != effective.streamBudget)
            StreamLog("Streaming budget " + Tuning.Megabytes(effective.streamBudget) + " raised to " + Tuning.Megabytes(runStream) + " for this Series S run: the Series S floor");
        if (run != null) try { Benchmark.RecordConsole(run.Folder,launchConsole); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        Precompile.ConfigurePlay(command,preparedConsole != null && preparedConsole == launchConsole,playNow);
        graphics.Apply(command,GraphicsSettings.PathIn(titleHome));
        var latencyCard = CurrentHardware() == null ? null : CurrentHardware().Preferred;
        LowLatency.ApplyLaunch(command.EnvironmentVariables,latencyCard,graphics.VendorLatency && run == null && cliGraphics == null);
        if (cliGraphics != null && run == null) {
            command.EnvironmentVariables["COROQ_GRAPHICS_FILE"] = cliGraphics;
            try { GraphicsSettings.FillDefaults(cliGraphics); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
            if (String.IsNullOrEmpty(command.EnvironmentVariables["COROQ_SETTINGS"])) command.EnvironmentVariables["COROQ_SETTINGS"] = Path.Combine(titleHome,OverlayKey.FileName);
        }
        bool mfgOn = MfgUnlocker.On(graphics), mfgForced = MfgUnlocker.Forced(command.EnvironmentVariables[MfgUnlocker.Env]) != null;
        try { MfgUnlocker.Prepare(command,titleHome,graphics); }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"MFG Unlocker settings not written: " + e.Message); }
        if (!mfgForced && MfgUnlocker.ByDefault(graphics) && Diagnostics.Enabled) Diagnostics.LauncherLog(home,MfgUnlocker.DefaultOnLine);
        bool routeOn = DlssFgRtx2030.On(graphics), routeForced = MfgUnlocker.Forced(command.EnvironmentVariables[DlssFgRtx2030.Env]) != null;
        var routeMark = DlssFgRtx2030.Prepare(command,g,graphics);
        if (routeMark != null && Diagnostics.Enabled)
            Diagnostics.LauncherLog(home,"DLSS frame generation on an RTX 20 or 30 kept off by the launcher's guard: " + DlssFgRtx2030.FallbackVariable + "=" + routeMark.cause);
        if (Diagnostics.Enabled && DlssFgRtx2030.ThirdParty(null,Engine.Folder))
            Diagnostics.LauncherLog(home,"A " + DlssFgRtx2030.ThirdPartyFile + " beside the engine (a third-party package) takes NGX: DLSS frame generation on an RTX 20 or 30 is not taken with it");
        bench = run;
        command.EnvironmentVariables["COROQ_PIPELINE_SHARE"] = "0";
        ApplyBench(command);
        command.EnvironmentVariables[SessionEnd.RelaunchEnv] = "1";
        sessionFolder = null;
        cliUnmarked = false;
        if (run == null && !ApplySession(command)) { cliUnmarked = true; return; }
        if (Diagnostics.Enabled) Diagnostics.RecordLaunch(home,effective,command);
        if (Product.SpendCardDiagnostics(prefs)) {
            Persist();
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Detailed card diagnostics given to this game; back to off for the next one");
        }
        launchBegan = true;
        if (LaunchProbe != null) { LaunchProbe(command); return; }
        if (bench != null) bench.Clocks = BenchEnvironmentNow(bench.Folder);
        DateTime started = DateTime.UtcNow;
        DateTime shown = relaunchGame == g && relaunchFrom.HasValue && relaunchAt.HasValue && started - relaunchAt.Value < SessionEnd.RelaunchWithin ? relaunchFrom.Value : started;
        relaunchFrom = null; relaunchAt = null; relaunchGame = null;
        g.lastProfile = effective.customProfile ? "custom" : "automatic"; g.lastPlayed = started.Ticks;
        prefs.executable = g.path; Persist();
        current = g;
        sessionConsole = launchConsole == "series-s" ? "series-s" : "series-x";
        if (run == null && cliGraphics == null) TakeLaunched(titleHome); else launchedNext = null;
        ShowSession(g,shown);
        var played = new PlayClock();
        int playTicks = 0;
        if (playTimer != null) playTimer.Stop();
        playTimer = new DispatcherTimer { Interval = TimeSpan.FromMinutes(1) };
        playTimer.Tick += delegate { g.playSeconds += played.Take(); if (++playTicks % 5 == 0) Guard(Persist); };
        playTimer.Start();
        if (!PresenceConfig.GameEnabled) LegacyPresencePlaying(sessionConsole,graphics,shown);
        if (graphicsProblem != null) Toast(T("graphicsNotSaved"),graphicsProblem,"error");
        Crash crash = null; lastCrash = null; stoppedByPlayer = false;
        var end = SessionEnd.Kind.Ended;
        bool nvDue = NvWatch;
        string nvResult = null, sessionError = null;
        int enginePid = 0;
        var journal = StartJournal(g);
        QuietStart(shown != started);
        if (bench != null) { bench.Journal = journal; bench.Started = DateTime.UtcNow; }
        Work(() => Task.Run(delegate {
            if (nvDue) nvResult = NvBeforeLaunch();
            bool snapshots = Product.Enabled("COROQ_SAVE_HISTORY") && Product.Enabled("COROQ_SAVE_SNAPSHOTS");
            string error = "";
            ExitStatus = Session.Run(prefs,history,BuildId,snapshots,delegate {
                Product.HandForeground();
                Process engineProcess;
                try { engineProcess = Process.Start(command); sessionChild = engineProcess; }
                catch (System.ComponentModel.Win32Exception e) { throw new Problem("engineStartFailed",Product.Shown(command.FileName),e.Message); }
                if (PresenceConfig.GameEnabled) Dispatcher.BeginInvoke(new Action(delegate {
                    if (playing && playGame == g && sessionChild == engineProcess) PresencePlaying(game.DisplayName);
                }));
                using (var child = engineProcess) {
                    try { enginePid = child.Id; } catch (InvalidOperationException) {}
                    child.OutputDataReceived += (s,e) => {
                        journal.Push(e.Data);
                        if (GpuPreference.Fallback(e.Data))
                            Dispatcher.BeginInvoke(new Action(delegate { Toast(T("checkGpu"),T("gpuFallback"),"error",null,true); }));
                    };
                    child.BeginOutputReadLine();
                    error = child.StandardError.ReadToEnd(); child.WaitForExit();
                    new EngineErrors().Flush(home,error);
                    if (run == null) Stability.Read(home,child.Id,started,error);
                    if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Session exit code " + child.ExitCode);
                    return child.ExitCode;
                }
            });
            sessionError = error;
            var lasted = DateTime.UtcNow - started;
            quickRestarts = ExitStatus == SessionEnd.RestartCode && lasted < SessionEnd.Quick ? quickRestarts + 1 : 0;
            end = SessionEnd.Of(ExitStatus,stoppedByPlayer,bench != null,quickRestarts);
            if (end == SessionEnd.Kind.BenchStopped) stoppedByPlayer = true;
            if (end == SessionEnd.Kind.Crashed) { crash = new Crash { Game = g, Code = ExitStatus, Detail = error.Trim(), Duration = lasted, Pid = enginePid, Started = started }; crash.NoteMods(modsLoaded); }
            if (crash != null) crash.LookForFault();
        }),null,delegate {
            bool again = end == SessionEnd.Kind.Restart;
            EndSessionView(again);
            ClearPendingNext();
            Guard(delegate { DriverCacheAfterRun(g); });
            if (!again) PresenceIdle();
            if (playTimer != null) playTimer.Stop();
            g.playSeconds += played.Take();
            if (effective.preload && Product.PreloadAllowed) Preloaded(g,started);
            if (nvResult != null) prefs.nvProfileApplied = nvResult;
            Persist();
        },delegate {
            var outdated = Outdated(hardware);
            if (outdated.Count > 0) { Persist(); RenderPage(false); RefreshRail(); Guard(delegate { PrepareOutdated(outdated,true); }); }
            if (journal != null && journal.WorldAt > 0) { g.worldAt = DateTimeOffset.UtcNow.ToUnixTimeSeconds(); Guard(Persist); }
            JournalStopped(journal,ExitStatus,sessionError,end == SessionEnd.Kind.Restart ? "journalEnd_restart" : SessionEndedBy());
            sessionChild = null;
            if (end == SessionEnd.Kind.Restart) {
                if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Session: restart asked in game (exit " + SessionEnd.RestartCode + "), " + g.Title + " starts again"
                    + (outdated.Count > 0 ? "; a new graphics driver outdated its shaders" : ""));
                relaunchFrom = shown; relaunchAt = DateTime.UtcNow; relaunchGame = g;
                if (noMods) PlayWithoutModsNext(g);
                LogFiles.Prune(home);
                Guard(delegate { Launch(g,playNow && g.shaders != "ready" && outdated.Count == 0); });
                return;
            }
            if (end == SessionEnd.Kind.GaveUp && Diagnostics.Enabled)
                Diagnostics.LauncherLog(home,"Session: restart asked in game " + SessionEnd.QuickMost + " times within " + (int)SessionEnd.Quick.TotalSeconds + " s each: not started again");
            if (CliRun == null) Guard(delegate { StartAutoWarm(g); });
            Guard(delegate { GoOnPreparing(); });
            if (closeAfterPlay && crash == null && autoWarm == null) { closeAfterPlay = false; Close(); }
            if (FinishBench(g)) crash = null;
            sessionFolder = null;
            if (crash != null) {
                crash.EngineCode = journal.EngineCode; FindCrashReport(crash,started,journal);
                crash.NoteAntiLag(journal);
                if (crash.Frozen && run != null) crash.BenchTeleport = Crash.AtTeleport(Benchmark.Events(run.Folder));
                MfgFallBack(crash,titleHome,mfgOn,mfgForced,journal,started);
                RouteFallBack(crash,titleHome,routeOn,routeForced,journal,started);
                lastCrash = crash; RenderPage(false); if (CliRun == null) ShowReport(crash);
            }
            if (run == null) Guard(delegate { RecordSession(g,started,crash != null,ExitStatus,journal != null && journal.WorldAt > 0,launchConsole,graphics); });
            Guard(delegate { CountGame(g); });
            if (CliSessionEnded != null) { var ended = CliSessionEnded; CliSessionEnded = null; ended(g,crash,started); }
            LogFiles.Prune(home);
        },null,true);
    }
    DispatcherTimer playTimer;
    GameEntry withoutModsGame;
    DateTime withoutModsAt;
    static readonly TimeSpan WithoutModsFor = TimeSpan.FromMinutes(2);
    void PlayWithoutModsNext(GameEntry g) { withoutModsGame = g; withoutModsAt = DateTime.UtcNow; }
    bool WithoutModsNow(GameEntry g) {
        bool asked = withoutModsGame == g && DateTime.UtcNow - withoutModsAt < WithoutModsFor;
        withoutModsGame = null;
        return asked;
    }
    internal bool HasMods(GameEntry g) {
        if (g == null) return false;
        var effective = prefs.For(g);
        return (effective.mods != null && effective.mods.Count > 0) || (effective.scriptHooks != null && effective.scriptHooks.Count > 0);
    }
    void PlayWithoutMods(GameEntry g) {
        if (demo || g == null) return;
        PlayWithoutModsNext(g);
        Launch(g);
    }
    DateTime? relaunchFrom, relaunchAt;
    GameEntry relaunchGame;
    int quickRestarts;
    void SkipStartShaders() {
        var child = sessionChild;
        if (demo || child == null || startSkipped) return;
        int set = ProcessTree.SkipShaders(child,Product.EngineNames);
        startSkipped = set > 0;
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,set > 0 ? "Session: the start's shaders skipped by the player; the rest is made in the background"
            : "Session: Skip asked, but the engine has no skip event (an engine before test.26, or past its start)");
        if (set == 0) Toast(T("skipStartShadersNone"),null,"info");
        if (sessionSkip != null) sessionSkip.Visibility = Visibility.Collapsed;
        if (sessionWhat != null && playGame != null) sessionWhat.Text = SessionLine(locale,journalSession,playGame.Title,ConsoleName(sessionConsole ?? playGame.console ?? prefs.console),startSkipped);
    }
    void StaleBench(string what,BenchRun run) {
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Benchmark: stale benchmark state cleared before " + (run == null ? "a normal Play" : "a benchmark run") + " (" + what + ")");
    }
    void Preloaded(GameEntry g,DateTime started) {
        string log = Path.Combine(home,"precompile.log");
        try {
            if (!File.Exists(log) || File.GetLastWriteTimeUtc(log) < started.AddSeconds(-2)) return;
            string text = File.ReadAllText(log);
            var result = Precompile.ParseLog(text);
            if (result == null) {
                if (text.Contains("exit=failed")) {
                    var m = System.Text.RegularExpressions.Regex.Match(text,@"total=([0-9]{1,9}) exit=failed");
                    int left;
                    if (g.shaders == "ready" && g.waiting > 0 && m.Success && Int32.TryParse(m.Groups[1].Value,out left) && left <= g.waiting) return;
                    g.shaders = "needed";
                    if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Shader preload failed: " + text.Trim());
                }
                return;
            }
            string state = Precompile.State(result);
            if (state == "ready" && !Precompile.PreloadReady(state,g.shaders,Precompile.ManifestIn(Engine.Folder,g.console) != null)) {
                if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Shader preload: " + result.Done + " of " + result.Total + " pipelines of the start; " + g.Title + " stays " + g.shaders + " until its Essential");
                return;
            }
            CountPreload(g,state,result);
            if (result.Failed > 0 && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Shader preload left " + result.Failed + " of " + result.Total + " pipelines failed");
            Stamp(g,hardware);
        } catch (IOException) {} catch (UnauthorizedAccessException) {}
    }
    internal static void CountPreload(GameEntry g,string state,WarmupProgress result) {
        int left = Math.Max(result.Failed,result.Total - result.Done);
        if (g.shaders == "ready" && (state == "ready" || left <= g.waiting)) return;
        if (g.pipelines < result.Total) g.pipelines = result.Total;
        g.shaders = state; g.prepared = state == "ready" ? g.pipelines : Math.Max(0,g.pipelines - left);
    }
    void ResetDevelopmentProfiles() {
        bool changed = prefs.customProfile || (prefs.profileValues != null && prefs.profileValues.Count > 0);
        prefs.customProfile = false;
        if (prefs.profileValues != null) prefs.profileValues.Clear();
        foreach (var g in prefs.library) {
            if (g.profile == "custom" || (g.profileValues != null && g.profileValues.Count > 0)) changed = true;
            if (g.profile == "custom") g.profile = "default";
            if (g.profileValues != null) g.profileValues.Clear();
        }
        if (!changed) return;
        Persist();
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Engine profile Custom set back to Recommended: development variables (COROQ_CARD_BUFFERS_MB, COROQ_WIDE_THREADS, COROQ_WAVE64_PAIRED) are no longer passed to the engine");
    }
    DispatcherTimer sessionTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
    void ShowSession(GameEntry g,DateTime started) {
        playing = true; playGame = g; playStarted = started; startSkipped = false;
        Draw();
        sessionTimer.Stop();
        sessionTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
        sessionTimer.Tick += delegate { if (sessionClock != null) sessionClock.Text = Elapsed(); };
        if (!Motion.Still) sessionTimer.Start();
        if (bench != null) WatchBench();
    }
    string Elapsed() { var span = DateTime.UtcNow - playStarted; return ((int)span.TotalHours).ToString("00") + span.ToString(@"\:mm\:ss"); }
    TextBlock sessionWhat;
    Button sessionSkip;
    bool startSkipped;
    internal static bool SkipOffered(JournalSession s,bool skipped) {
        return s != null && !s.Ended && !s.InGame && s.Startup == "shaders" && s.StartTotal > 0 && !skipped;
    }
    internal static string SessionLine(Locale l,JournalSession s,string title,string console,bool skipped = false) {
        if (s == null || s.Ended || s.InGame) return l.T("playingBar",title,console);
        if (skipped && s.Startup == "shaders" && s.StartTotal > 0)
            return l.T("phaseStartupShadersBehind",s.StartDone.ToString("N0",l.Culture),s.StartTotal.ToString("N0",l.Culture)) + "  ·  " + title + "  ·  " + console;
        string phase;
        if (s.Phase == "preparing" && s.Total > 0)
            phase = l.T("journalPreparing",s.Done.ToString("N0",l.Culture),s.Total.ToString("N0",l.Culture),(100L * s.Done / s.Total).ToString(l.Culture));
        else if (s.Startup == "loading") phase = l.T("phaseLoading");
        else if (s.Startup == "shaders" && s.StartTotal > 0) phase = l.T("phaseStartupShaders",s.StartDone.ToString("N0",l.Culture),s.StartTotal.ToString("N0",l.Culture));
        else phase = l.T("phaseStarting");
        return phase + "  ·  " + title + "  ·  " + console;
    }
    FrameworkElement SessionBar() {
        var g = playGame;
        var bar = new Border { Background = P("Surface"), BorderBrush = P("Edge"), BorderThickness = new Thickness(0,0,0,1), Padding = new Thickness(40,10,3 * CaptionWidth + 12,10) };
        var dock = new DockPanel();
        var actions = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        var skip = Btn(T("skip"),delegate { SkipStartShaders(); },"Button","\uE768");
        skip.MinHeight = 34; skip.Margin = new Thickness(0,0,8,0); skip.ToolTip = T("skipStartShadersHint");
        AutomationProperties.SetHelpText(skip,T("skipStartShadersHint"));
        skip.Visibility = SkipOffered(journalSession,startSkipped) ? Visibility.Visible : Visibility.Collapsed;
        sessionSkip = skip; actions.Children.Add(skip);
        var journalNow = Btn(T("journalButton"),delegate { if (!demo) ShowJournal(true); },"Ghost",GlyphOf(0xE7C3));
        journalNow.MinHeight = 34; actions.Children.Add(journalNow);
        var stop = Btn(T("stopGame"),delegate {
            Ask(T("stopGame"),bench != null && bench.Configs != null ? T("benchCfgStop") : bench != null && bench.Rounds > 1 ? T("benchStopSeries") : T("stopGameBody",g.Title),T("stopGame"),
                delegate { stoppedByPlayer = true; StopSession(); },true);
        },"DangerStyle",GlyphOf(0xE71A));
        stop.MinHeight = 34; stop.Margin = new Thickness(8,0,0,0); actions.Children.Add(stop);
        DockPanel.SetDock(actions,Dock.Right); dock.Children.Add(actions);
        var line = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        var live = Dot(P("Teal")); Motion.Pulse(live); line.Children.Add(live);
        var what = Text(SessionLine(locale,journalSession,g.Title,ConsoleName(sessionConsole ?? g.console ?? prefs.console),startSkipped),14,P("Ink"),600); what.Margin = new Thickness(10,0,0,0); line.Children.Add(what);
        sessionWhat = what;
        sessionClock = Text(Elapsed(),14,P("Muted"),500); sessionClock.FontFamily = Mono; sessionClock.Margin = new Thickness(10,0,0,0); line.Children.Add(sessionClock);
        if (bench != null) {
            benchNote = Text(T("benchLoading"),13,P("AccentLine"),600); benchNote.Margin = new Thickness(16,0,0,0); line.Children.Add(benchNote);
        }
        dock.Children.Add(line);
        bar.Child = dock;
        return bar;
    }
    Task<Hardware> detecting;
    async void DetectHardware() {
        if (!Hardware.Enabled || detecting != null) return;
        detecting = Task.Run(() => Hardware.Detect());
        Hardware fresh;
        try { fresh = await detecting; }
        catch (Exception) {
            if (hardware == null) { hardware = new Hardware(); if (!Locked && (page == "settings" || page == "setup")) RenderPage(false); }
            return;
        }
        bool changed = hardware == null || Files.Json.Serialize(hardware) != Files.Json.Serialize(fresh);
        hardware = fresh;
        NvProfile.RamBytes = fresh.ram;
        NvHeapSettle();
        Guard(delegate { DriverCacheTidy(false); });
        Guard(NvReadGlobal);
        Guard(DriverCachePrune);
        try { fresh.Save(home); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        var outdated = working ? new List<GameEntry>() : Outdated(fresh);
        if (outdated.Count > 0) { Guard(Persist); changed = true; }
        if (!working) Guard(delegate { PrepareOutdated(outdated,true); ResumeBackground(); });
        if (page == "setup" && setupStep == 1) Guard(AdviseConsole);
        if (SettleForHardware(fresh)) changed = true;
        Guard(CheckWindows);
        Guard(delegate { ReadPcFacts(fresh); });
        if (changed && !Locked) { RenderPage(false); RefreshRail(); }
    }
    void RefreshRail() { if (layout != null) { layout.Children.RemoveAt(0); layout.Children.Insert(0,Rail()); } }
    Hardware CurrentHardware() {
        if (detecting != null && detecting.IsCompleted && !detecting.IsFaulted && detecting.Result != null) hardware = detecting.Result;
        return hardware;
    }
    bool hardwareWaited;
    async void WaitForHardware(Action next) {
        hardwareWaited = true;
        SetBusy(true,T("checkingShort"));
        try { await Task.WhenAny(detecting,Task.Delay(5000)); }
        catch (Exception) {}
        finally { SetBusy(false,null); }
        Guard(next);
    }

    string EngineProblem() {
        try {
            if (!File.Exists(Product.EngineIn(Engine.Folder))) return T("engineMissing");
            Engine.Check(Engine.Folder);
            return null;
        } catch (Problem p) { return locale.Error(p); }
        catch (Exception e) { if (Diagnostics.Unavailable(e)) return locale.Error(e); throw; }
    }
    void CheckEngineFolder() {
        if (demo) return;
        string problem = EngineProblem();
        if (problem == null) {
            var missing = StartupRepair.Check(Product.Base);
            if (missing != null) problem = locale.Error(missing);
        }
        if (problem == null) { CheckNvidiaFiles(); return; }
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Engine folder check: " + problem.Replace('\n',' '));
        Toast(T("engineDamagedTitle"),problem,"error",Btn(T("repair"),RepairEngine,"Primary",GlyphOf(0xE90F)),true);
    }
    void RepairEngine() {
        if (demo || working) return;
        Toast(T("repairTitle"),T("repairUnavailable"),"error",null,true);
    }
    void ImportSaid() {
        var trouble = KelvaroqImport.Trouble;
        bool open = trouble != null && trouble.Message == "kelvaroqImportOpen";
        if (trouble != null && (!open || prefs.library.Count == 0)) Toast(T("kelvaroqImportTitle"),locale.Error(trouble),open ? "info" : "error",null,true);
        else if (trouble == null && KelvaroqImport.Library) Toast(T("kelvaroqImportTitle"),T("kelvaroqImport"),"success");
    }
    void UpdateOnStart() {
        if (demo) return;
        UpdateRecord r = null;
        try { r = UpdateStore.Current.Load(); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        if (r == null) return;
        bool undone = r.state == "rolledback";
        if (!undone && (r.state != "staged" || r.reason == null)) return;
        if (!undone || r.reason == "damaged") Toast(T("updateNotInstalledTitle"),T("updateNotInstalled",r.tag.Substring(1),UpdateReason(r.reason),Product.Version),"error",null,true);
        else Toast(T("updateRolledBackTitle"),T("updateRolledBack",r.tag,UpdateReason(r.reason),Product.Version),"error",null,true);
        if (undone) r.state = "reported"; else r.reason = null;
        try { UpdateStore.Current.Save(r); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
    }
    string UpdateReason(string reason) {
        if (reason == "exited") return T("updateReasonExited");
        if (reason == "timeout") return T("updateReasonTimeout",Updater.ConfirmSeconds);
        if (reason == "interrupted") return T("updateReasonInterrupted");
        if (reason != null && reason.StartsWith("locked:",StringComparison.Ordinal)) return T("updateReasonLocked",reason.Substring(7));
        if (reason == "damaged") return T("updateReasonDamaged");
        if (reason != null && reason.StartsWith("room:",StringComparison.Ordinal)) {
            var room = reason.Substring(5).Split('|');
            if (room.Length == 3) return T("updateReasonRoom",room[0],room[1],room[2]);
        }
        return reason ?? T("unknown");
    }
}
}
