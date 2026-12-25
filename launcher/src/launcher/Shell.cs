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
    bool dark, working, beside, drawOwed;
    bool playing, stoppedByPlayer;
    DateTime playStarted;
    GameEntry playGame;
    bool Locked { get { return beside || working && !playing; } }
    void WhilePlaying(FrameworkElement e) {
        if (!playing || e == null) return;
        e.IsEnabled = false; e.ToolTip = T("whilePlaying"); ToolTipService.SetShowOnDisabled(e,true);
    }
    string page = "library", section = "general", query = "";
    GameEntry current;
    Grid root, layout, overlay;
    Swap stage;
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
        home = folder; prefs = preferences; SetFolds();
        demo = preview; build = Product.Build(); locale = new Locale(prefs.language);
        if (!demo) SettingsWriteLock.Said = line => { if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,line); };
        if (!demo) GraphicsSettings.KeptAside = path => Dispatcher.BeginInvoke(new Action(delegate { GraphicsSetAside(path); }));
        if (Hardware.Enabled) hardware = demo ? Hardware.Sample() : Hardware.Cached(home);
        NvProfile.RamBytes = hardware != null ? hardware.ram : (long?)null;
        NvHeapSettle();
        if (demo) Demo.Fill(prefs);
        else if (Library.Migrate(prefs)) Guard(Persist);
        if (!demo && CliRun == null) Guard(CompleteByDefault);
        if (!demo) Guard(FgAutoResetOnce);
        if (!demo) Guard(IntroOnce);
        Guard(AdoptPresets);
        Guard(delegate { SettleStream(hardware); });
        string previous = prefs.lastVersion;
        if (!demo && CliRun == null && previous != Product.Version) {
            prefs.lastVersion = Product.Version; Guard(Persist);
            updated = previous != null && !KelvaroqImport.Imported;
            if (previous != null) Guard(delegate { ProgramIcons.DrawAgain(Product.Base); });
        }
        if (!demo && CliRun == null) Loaded += delegate { Guard(ImportSaid); };
        if (!demo) {
            Guard(MoveFormerFolders);
            Guard(CacheTidy);
            Guard(delegate { DriverCacheNewKey(DriverCache.Folder); });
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
            Guard(PlayAfterUpdate);
            ClearNoticeIfApplied();
            DetectHardware();
        };
        FieldMenu.Speak(name => T(name),WithCtrl);
        LoadStyles();
        using (var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("coroq.ico"))
            if (stream != null) { var icon = BitmapFrame.Create(stream,BitmapCreateOptions.None,BitmapCacheOption.OnLoad); icon.Freeze(); Icon = icon; }
        if (!demo) ShareLanguage();
        Title = "Coroq";
        Width = Math.Min(1280,SystemParameters.WorkArea.Width); Height = Math.Min(800,SystemParameters.WorkArea.Height);
        MinWidth = Math.Min(960,Width); MinHeight = Math.Min(620,Height);
        TextSize.Choose(prefs.textSize);
        if (TextSize.Chosen != 1) See(new Size(Width,Height));
        FontFamily = TextFace; FontSize = 14;
        UseLayoutRounding = true; SnapsToDevicePixels = true; WindowStartupLocation = WindowStartupLocation.CenterScreen;
        TextOptions.SetTextFormattingMode(this,TextFormattingMode.Ideal);
        dark = ThemeDark();
        if (prefs.startPage == "recent" && Library.Recent(prefs.library) != null) { current = Library.Recent(prefs.library); page = "details"; }
        if (!demo && FirstRun) { page = "setup"; prefs.adviceOwed = true; }
        AllowDrop = !demo && Product.Enabled("COROQ_LAUNCHER_DROP");
        DragEnter += (s,e) => { if (TakesDrops && e.Data.GetDataPresent(DataFormats.FileDrop)) DropOverlay(true); };
        DragLeave += (s,e) => DropOverlay(false);
        DragOver += (s,e) => { e.Effects = TakesDrops && e.Data.GetDataPresent(DataFormats.FileDrop) ? DragDropEffects.Copy : DragDropEffects.None; e.Handled = true; };
        Drop += (s,e) => { DropOverlay(false); Guard(delegate {
            if (!TakesDrops || demo) return;
            var paths = e.Data.GetData(DataFormats.FileDrop) as string[];
            if (paths == null || paths.Length == 0) throw new Problem("selectExe");
            string kind = DropKind;
            if (kind == "setup") SetupTake(paths); else if (kind == "mods") AddMods(paths); else AddGames(paths);
        }); };
        SecondPress.Watch(this);
        PreviewKeyDown += Keys;
        PreviewTextInput += (s,e) => {
            if (pageHeld == 0 && OpensSearch(false,Key.None,e.Text,Keyboard.FocusedElement is System.Windows.Controls.Primitives.TextBoxBase) && SearchablePage) { OpenSettingsSearch(false); e.Handled = true; }
        };
        PreviewMouseWheel += (s,e) => {
            if (!KeyAwaited) return;
            e.Handled = true; int vk = e.Delta > 0 ? 0x0E : 0x0F; Guard(delegate { BindMousePressed(vk); });
        };
        PreviewMouseDown += (s,e) => {
            if (!KeyAwaited || e.ChangedButton == MouseButton.Left) return;
            int vk = e.ChangedButton == MouseButton.Right ? 0x02 : e.ChangedButton == MouseButton.Middle ? 0x04 : e.ChangedButton == MouseButton.XButton1 ? 0x05 : 0x06;
            e.Handled = true; Guard(delegate { BindMousePressed(vk); });
        };
        SizeChanged += delegate { Seen(); };
        Closing += (s,e) => {
            Guard(FlushSlide);
            if (StopForClose()) { e.Cancel = true; return; }
            e.Cancel = working || beside;
            if (!e.Cancel && !SettingsSaved.IsCompleted) {
                e.Cancel = true;
                SettingsSaved.ContinueWith(t => Dispatcher.BeginInvoke(new Action(Close)),TaskScheduler.Default);
            }
        };
        RepairChanged += delegate { SayPlay(); };
        ChecksChanged += delegate { checksRead = DateTime.MinValue; kept.Clear(); SayPlay(); };
        UseOwnFrame();
        SourceInitialized += delegate { Chrome(); HookFrame(); FitFrame(); };
        Loaded += delegate { FitToWorkArea(); };
        DpiChanged += delegate { Dispatcher.BeginInvoke(new Action(FitToWorkArea),DispatcherPriority.Background); TourRescaled(); };
        SystemEvents.UserPreferenceChanged += ThemeChanged;
        Closed += delegate { SystemEvents.UserPreferenceChanged -= ThemeChanged; if (sharedWatch != null) sharedWatch.Dispose(); PresenceStop(); };
        Activated += delegate { SettleFocus(); SayPlay(); };
        if (!demo && CliRun == null) Activated += delegate { Guard(RefreshPageFileNotice); LookForEmptied(); LookForTrueKeys(); };
        if (!demo && CliRun == null) Loaded += delegate { Guard(ShowRequested); };
        if (!demo) { WatchShared(); SayHolderEvery(); Activated += delegate { SharedChanged(); }; if (CliRun == null) Loaded += delegate { StartPad(); Guard(CheckEngineFolder); Guard(PresenceStart); if (!startsGame) { Guard(delegate { ShowWhatsNew(true); }); TourWhenReady(); } LookForForeign(false); }; }
        Draw();
    }

    FileSystemWatcher sharedWatch;
    DispatcherTimer sharedTimer;
    string sharedSeen, keySeen, playedSeen;
    readonly Dictionary<string,string> languageSeen = new Dictionary<string,string>(Files.Names);
    string PlayedText { get { return demo || !playing || playGame == null || playGame == current ? null : Snapshot(GraphicsSettings.PathIn(TitleFolder(playGame))); } }
    string LanguageAt(string where) {
        try { return GraphicsSettings.LanguageIn(where); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return null; }
    }
    void ShareLanguage() {
        try {
            var shared = GraphicsSettings.LanguageIn(home);
            if (shared != null && shared != prefs.language) { prefs.language = shared; locale = new Locale(prefs.language); Persist(); }
            else if (shared == null) GraphicsSettings.Ensure(home,prefs.language,Tuned);
            string picked = LanguagePickedInGame();
            if (picked != null && picked != prefs.language) AdoptLanguage(picked);
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        NoteLanguages();
        sharedSeen = Snapshot(GraphicsSettings.PathIn(SettingsHome)); keySeen = Snapshot(OverlayKey.PathIn(SettingsHome));
    }
    static string LanguageMark(string where) {
        try {
            var g = GraphicsSettings.Load(where);
            return !g.Exists || !g.HasLanguage ? null : g.UpdatedBy == "overlay" ? g.Language + " " + g.UpdatedAt : g.Language;
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return null; }
    }
    void NoteLanguages() {
        foreach (string where in AllSettingsHomes().ToList()) {
            string mark = LanguageMark(where);
            if (mark != null) languageSeen[where] = mark;
        }
    }
    bool LanguagePicked(string where) {
        string now = LanguageAt(where), seen;
        return now != null && now != prefs.language && !(languageSeen.TryGetValue(where,out seen) && seen == LanguageMark(where));
    }
    string LanguagePickedInGame() {
        string last = GraphicsSettings.Load(home).UpdatedAt ?? "", picked = null;
        foreach (string where in AllSettingsHomes().Where(h => h != home)) {
            GraphicsSettings g;
            try { g = GraphicsSettings.Load(where); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; continue; }
            if (!g.HasLanguage || g.UpdatedBy != "overlay" || String.CompareOrdinal(g.UpdatedAt ?? "",last) < 0) continue;
            last = g.UpdatedAt; picked = g.Language;
        }
        return picked;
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
                    Dispatcher.BeginInvoke(new Action(ReadSharedSoon));
            };
            sharedWatch.Changed += touched; sharedWatch.Created += touched;
            sharedWatch.Renamed += (s,e) => touched(s,e);
            sharedWatch.EnableRaisingEvents = true;
        } catch (Exception e) {
            if (!(Diagnostics.Unavailable(e) || e is ArgumentException || e is PlatformNotSupportedException)) throw;
            sharedWatch = null;
        }
    }
    void ReadSharedSoon() {
        if (RestingInGame) { deferShared = true; return; }
        sharedTimer.Stop(); sharedTimer.Start();
    }
    void SharedChanged() {
        if (demo || layout == null) return;
        string graphics = Snapshot(GraphicsSettings.PathIn(SettingsHome)), key = Snapshot(OverlayKey.PathIn(SettingsHome)), played = PlayedText;
        if (played != null && played != playedSeen) {
            playedSeen = played;
            if (Adopted(LanguageAt(TitleFolder(playGame)))) return;
        }
        if (graphics == sharedSeen && key == keySeen) {
            if (SettingsShown && !Locked && bindAction < 0
                && (AntiLagReporting && AntiLagSample(EngineCapabilities()) != antiLagSeen || neuralHeld != null && NeuralWhyNot(EngineCapabilities()) != neuralHeld)) RefreshSection();
            return;
        }
        bool image = graphics != sharedSeen;
        SettingsChangedOutside();
        sharedSeen = graphics; keySeen = key;
        if (image && Adopted(LanguageAt(SettingsHome))) return;
        bool said = SettingsShown || page == "settings" && section == "general" || image && page == "details" && detailsTab == "overview";
        if (!Locked && bindAction < 0 && said) RefreshSection();
    }
    bool Adopted(string language) {
        if (language == null || language == prefs.language) return false;
        AdoptLanguage(language);
        DrawSoon();
        return true;
    }
    void AdoptLanguage(string language) {
        prefs.language = Locale.Clean(language); Guard(Persist);
        locale = new Locale(prefs.language);
        LanguageToGames();
        if (!demo && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Language " + prefs.language + " chosen in the game's menu: the launcher and every game's settings follow");
    }
    void SetLanguage(string choice) {
        prefs.language = Locale.Clean(choice); Persist();
        locale = new Locale(prefs.language); Draw();
        LanguageToGames();
    }
    void LanguageToGames() {
        if (demo) return;
        try {
            foreach (string where in AllSettingsHomes().ToList()) {
                try { if (GraphicsSettings.LanguageIn(where) != prefs.language) GraphicsSettings.SaveLanguage(where,prefs.language); }
                catch (Exception e) {
                    if (!Diagnostics.Unavailable(e)) throw;
                    if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Language not written in " + Path.GetFileName(where) + "'s settings: " + e.Message);
                }
            }
        } finally { NoteLanguages(); SharedWritten(); }
    }
    void SharedWritten() {
        if (demo) return;
        if (sharedTimer != null && (LanguagePicked(SettingsHome) || playing && playGame != null && LanguagePicked(TitleFolder(playGame)))) { ReadSharedSoon(); return; }
        sharedSeen = Snapshot(GraphicsSettings.PathIn(SettingsHome)); playedSeen = PlayedText;
    }
    void FgAutoResetOnce() {
        bool changed;
        int reset = FgAutoReset.Run(home,prefs,out changed);
        if (!changed) return;
        Persist();
        if (Diagnostics.Enabled)
            Diagnostics.LauncherLog(home,"Frame generation's automatic mode: off in " + reset + " settings file(s), once"
                + (prefs.fgAutoPending != null ? "; " + prefs.fgAutoPending.Count + " to try again at the next start" : ""));
    }
    void IntroOnce() {
        if (prefs.introReset) return;
        int files = 0;
        try {
            foreach (string where in AllSettingsHomes().ToList()) {
                var g = GraphicsSettings.Load(where);
                if (g.ReadOnly || g.Field(SwitchKeys.Intro) as string != "off") continue;
                g.SetField(SwitchKeys.Intro,null);
                g.Save(where,"launcher");
                files++;
            }
        } catch (Exception e) {
            if (!Diagnostics.Unavailable(e)) throw;
            return;
        } finally { SharedWritten(); }
        prefs.introReset = true;
        Persist();
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Intro movies: skipped again in " + files + " settings file(s) where Off came from the default, once (1.3.0)");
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
        if (root == null) return;
        root.Background = RailFill;
        railGlow.Visibility = windowGlass ? Visibility.Collapsed : Visibility.Visible;
    }
    FrameworkElement railGlow;
    void FitToWorkArea() {
        if (WindowState != WindowState.Normal || demo || Product.TestHeadless || keepOffScreen) return;
        WindowFit.Keep(this);
    }
    void ThemeChanged(object sender,UserPreferenceChangedEventArgs e) {
        Dispatcher.BeginInvoke(new Action(delegate {
            if (dark != ThemeDark() || drawnFor != Materials.Seen || stylesCalm != Motion.Calm) DrawSoon();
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
    Border Count(string text,bool asks = false) {
        var words = new TextBlock { Text = text, FontFamily = Mono, FontWeight = FontWeights.Medium, FontSize = Tokens.Number("type.tag.size"),
            Foreground = asks ? P("AccentLine") : P("Muted"), VerticalAlignment = VerticalAlignment.Center, HorizontalAlignment = HorizontalAlignment.Center };
        var pill = new Border { CornerRadius = Theme.Round("tag"), Background = asks ? P("AccentSoft") : P("Track"),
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
            var head = new DockPanel { Margin = new Thickness(0,0,0,4) };
            if (action != null) { DockPanel.SetDock(action,Dock.Right); head.Children.Add(action); }
            head.Children.Add(Heading(title,CardTitleSize,P("Ink")));
            stack.Children.Add(head);
            if (!String.IsNullOrEmpty(hint)) { var h = Hints.Mark(Text(hint,13,P("Muted"))); h.Margin = new Thickness(0,0,0,8); stack.Children.Add(h); }
        }
        var rows = new StackPanel();
        stack.Children.Add(rows);
        face.Child = stack; shell.Children.Add(face);
        parent.Children.Add(shell);
        return rows;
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
    UIElement Segmented(string name,string[] labels,int selected,Action<int> changed,bool enabled = true,string[] notes = null,bool wrap = true,string[] off = null) {
        var row = new SegmentRow { Wraps = wrap };
        string group = "seg" + Guid.NewGuid().ToString("N");
        var left = Rect.Empty;
        for (int i = 0; i < labels.Length; i++) {
            int index = i;
            string note = notes != null && i < notes.Length ? notes[i] : null;
            var option = new RadioButton { Style = S("Segment"), Content = note != null ? (object)Noted(labels[i],note) : labels[i], GroupName = group, IsChecked = i == selected };
            if (note != null) AutomationProperties.SetName(option,labels[i] + ", " + note);
            if (i != selected) Unavailable(option,off,i);
            option.Unchecked += delegate { left = Marks.Place(option,"Face",root); };
            option.Checked += delegate {
                var was = left; left = Rect.Empty;
                Guard(delegate { changed(index); });
                Regrouped(name,row,index,was);
            };
            row.Children.Add(option);
        }
        Marks.Follow(row,"Face","Top");
        return SegmentFrame(name,row,enabled);
    }
    void Regrouped(string name,Panel old,int index,Rect was) {
        if (was.IsEmpty || Motion.Calm || old.IsDescendantOf(root) && old.IsHitTestVisible) return;
        root.UpdateLayout();
        var again = Below<SegmentRow>(root).FirstOrDefault(r => r != old && r.IsHitTestVisible && r.Children.Count > index && NameOf((UIElement)r.Parent) == name);
        if (again == null) return;
        var now = (RadioButton)again.Children[index];
        if (Math.Abs(Marks.Place(now,"Face",root).Top - was.Top) < 2) foreach (string part in new[]{"Face","Top"}) Marks.Slide(Marks.Part(now,part),e => root.TransformToVisual(e).TransformBounds(was));
    }
    UIElement Noted(string label,string note) {
        var row = new StackPanel { Orientation = Orientation.Horizontal };
        var words = new TextBlock { Text = label, VerticalAlignment = VerticalAlignment.Center }; Kit.SetCenterText(words,true);
        var faint = new TextBlock { Text = note, Opacity = 0.65, Margin = new Thickness(8,0,0,0), VerticalAlignment = VerticalAlignment.Center };
        Kit.SetCenterText(faint,true);
        row.Children.Add(words); row.Children.Add(faint);
        return row;
    }
    CheckBox Switch(string name,bool? on,bool enabled,Action<bool> changed) {
        var check = new SwitchBox { Style = S("Switch"), IsChecked = on, IsEnabled = enabled };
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
                        return words.Length > 1 && System.Text.RegularExpressions.Regex.IsMatch(words[1],"^kv[0-9]+[a-z]?$") ? words[1] + ", " + commit : commit;
                    }
                }
            } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException)) throw; }
            if (!String.IsNullOrEmpty(build.revision)) return (String.IsNullOrEmpty(build.name) ? "" : build.name + ", ") + build.revision.Substring(0,Math.Min(8,build.revision.Length));
            string version = BuildId == "unknown" ? ProgramVersion(EnginePath) : null;
            return String.IsNullOrEmpty(version) ? BuildText(BuildId) : version;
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
    void KeepRecommended() {
        var tuned = Tuned;
        if (demo || tuned == null) return;
        foreach (string where in AllSettingsHomes().ToList()) {
            if (!File.Exists(GraphicsSettings.PathIn(where))) continue;
            var g = GraphicsSettings.Load(where);
            if (g.ReadOnly || g.HasRecommended(tuned)) continue;
            g.SetRecommended(tuned);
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
            Diagnostics.LauncherLog(home,"Intel Arc: ray tracing off in " + off + " settings file(s) where it came from the default, once"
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
            MoveTo(game,t.Console);
        }
        Persist(); UpdateStatus();
        var primary = Monitors().FirstOrDefault(m => m.Primary);
        if (demo) {
            var d = demoGraphics ?? (demoGraphics = GraphicsSettings.Defaults());
            d.RecommendPicture(t); d.SetRecommended(t); d.DisplayDefaults(primary != null && primary.Wide);
            return;
        }
        foreach (string where in AllSettingsHomes().ToList()) {
            var game = allGames ? null : GameOfHome(where);
            if (game != null && game.lastPlayed != 0) continue;
            var g = GraphicsSettings.Ensure(where,prefs.language);
            if (g.ReadOnly) continue;
            g.RecommendPicture(t); g.SetRecommended(t);
            g.DisplayDefaults(primary != null && primary.Wide);
            try { g.Save(where,"launcher"); } finally { SharedWritten(); }
        }
    }
    DateTime Now { get { return demo ? Demo.Clock : DateTime.UtcNow; } }

    string Size(long n) {
        string unit = n >= 1073741824 ? "gib" : n >= 1048576 ? "mib" : n >= 1024 ? "kib" : "bytes";
        double divisor = unit == "gib" ? 1073741824 : unit == "mib" ? 1048576 : unit == "kib" ? 1024 : 1;
        return (n / divisor).ToString("0.#",locale.Culture) + " " + T(unit);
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
        return locale.Day(utc.Value.ToLocalTime(),Now.ToLocalTime());
    }
    string Grouped(int n) { return n.ToString("N0",locale.Culture); }
    string ShaderLabel(GameEntry g) { return CopyIssue(g) != null ? T("copyUnrecognized") : g.PartlyPrepared ? T("shadersPartial") : ShaderLabel(g.shaders); }
    Brush ShaderBrush(GameEntry g) { return CopyIssue(g) != null || g.PartlyPrepared ? P("Amber") : ShaderBrush(g.shaders); }
    string LeftByPrep(GameEntry g) {
        var parts = new List<string>();
        if (g.shaders == "ready" && g.prepMissing > 0) parts.Add(T("prepWaitingWorld",Grouped(g.prepMissing)));
        if (g.shaders == "ready" && g.prepFailed > 0) parts.Add(T("prepFailedLine",Grouped(g.prepFailed)));
        return parts.Count == 0 ? null : String.Join("\n",parts);
    }
    string ShaderLabel(string state) {
        return T(state == "ready" ? "shadersReady" : state == "needed" ? "warmupNeeded" : "neverWarmed");
    }
    Brush ShaderBrush(string state) { return P(state == "ready" ? "AccentLine" : state == "needed" ? "Amber" : "Never"); }
    string ConsoleName(string console) { return T(console == "series-s" ? "seriesS" : "seriesX"); }

    bool DrawWaits { get { return Locked || pageHeld > 0 || RestingInGame; } }
    void DrawSoon() { drawOwed = true; DrawOwed(); }
    void DrawOwed() {
        if (!drawOwed || DrawWaits) return;
        var notices = toastHost.Children.Cast<UIElement>().ToList();
        toastHost.Children.Clear();
        KeepFocus(delegate {
            if (dark != ThemeDark() || drawnFor != Materials.Seen) { dark = ThemeDark(); Chrome(); }
            Draw();
        });
        foreach (var notice in notices) toastHost.Children.Add(notice);
    }
    void PublishLook() {
        pal = new Palette(dark); pal.Publish(Resources); Resources["TextFace"] = TextFace; Resources["MonoFace"] = Mono; FontFamily = TextFace;
    }
    void Draw() {
        drawOwed = false;
        CloseTour(false);
        navigation.Clear(); checksSeen.Clear();
        LoadStyles();
        drawnFor = Materials.Seen;
        PublishLook();
        Language = XmlLanguage.GetLanguage(locale.Culture.IetfLanguageTag);
        Materials.Reduced = prefs.solidPanels; WindowFrame.Reduced = prefs.solidPanels; GlassDialog.Preferred = dark;
        Background = windowGlass ? Brushes.Transparent : P("Window");
        root = new Grid { Background = RailFill, Margin = frameInset }; Content = root;
        if (zoom != 1) root.LayoutTransform = TextSize.By(zoom);
        Glass.SetDark(root,dark);
        layers.Clear(); focusOwed = null;
        layout = new Grid();
        layout.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(RailWidth) });
        layout.ColumnDefinitions.Add(new ColumnDefinition());
        layout.Children.Add(Rail());
        var surface = Seam.Cut(new Grid { Background = P("Page"), ClipToBounds = true, Margin = new Thickness(0,TopBarHeight,0,0) }); Grid.SetColumn(surface,1);
        surface.Children.Add(Glows(dark ? "gradient.sky" : "gradient.skyLight"));
        surface.Children.Add(new Seam(P("PaneEdge")));
        search = SearchField();
        stage = new Swap(); surface.Children.Add(stage);
        layout.Children.Add(surface);
        railGlow = Glows(dark ? "gradient.rail" : "gradient.railLight",3); railGlow.Width = 3 * RailWidth; railGlow.HorizontalAlignment = HorizontalAlignment.Left;
        railGlow.Visibility = windowGlass ? Visibility.Collapsed : Visibility.Visible;
        root.Children.Add(railGlow); root.Children.Add(layout);
        overlay = new Layers { Raised = LayerUp, Dropped = LayerDown }; root.Children.Add(overlay);
        toastHost = new StackPanel { HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(RailWidth + 16,TopBarHeight + 18,16,0) };
        root.Children.Add(toastHost);
        CaptionTone();
        root.Children.Add(CaptionButtons());
        RenderPage(false);
        UpdateStatus();
    }
    static FrameworkElement Glows(string name,double beyond = 1) {
        var host = new Grid { IsHitTestVisible = false, ClipToBounds = true };
        if (Materials.Contrast) return host;
        Func<object,double> number = o => Convert.ToDouble(o,CultureInfo.InvariantCulture);
        foreach (Dictionary<string,object> glow in (System.Collections.ArrayList)Tokens.Get(name + ".glows")) {
            var c = Tokens.Color((string)glow["color"]);
            var center = (System.Collections.ArrayList)glow["center"]; var radius = (System.Collections.ArrayList)glow["radius"];
            var at = new Point(number(center[0]) / beyond,number(center[1]));
            var brush = new RadialGradientBrush { Center = at, GradientOrigin = at, RadiusX = number(radius[0]) / beyond, RadiusY = number(radius[1]) };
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
        Marks.Follow(rail,"Face","Mark");
        if (railSetup) { rail.Children.Add(steps); return rail; }
        var head = new StackPanel { Margin = new Thickness(12,0,12,0) };
        NavItem(head,"library",Icons.Of("library-big"),T("library"),null);
        var games2 = new DockPanel { Margin = new Thickness(12,18,6,6), Height = 26 };
        var add = Btn("",AddGamesDialog,"IconStyle",Icons.Of("plus")); add.MinHeight = 26; add.MinWidth = 26;
        add.ToolTip = T("addGames") + "  " + WithCtrl("O"); AutomationProperties.SetName(add,T("addGames")); add.IsEnabled = !demo || Motion.Still;
        WhilePlaying(add);
        tourTargets["add"] = add;
        DockPanel.SetDock(add,Dock.Right); games2.Children.Add(add);
        games2.Children.Add(Words(T("railGames"),12.5,20,P("Faint"),500));
        head.Children.Add(games2);
        DockPanel.SetDock(head,Dock.Top); rail.Children.Add(head);
        foreach (var g in games) steps.Children.Add(GameNavItem(g));
        var scroll = new ScrollViewer { Style = S("PageScroll"), Content = steps, VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Focusable = false };
        Glide(scroll); ScrollFade.SetSoft(scroll,true);
        rail.Children.Add(scroll);
        return rail;
    }
    void NavItem(Panel nav,string key,string glyph,string label,string tag) {
        var item = new RadioButton { Style = S("Nav"), GroupName = "nav", IsChecked = railSelected == key };
        var row = new DockPanel();
        var icon = Glyph(glyph,18,null); icon.Margin = new Thickness(0,0,12,0); icon.VerticalAlignment = VerticalAlignment.Center;
        icon.SetBinding(TextBlock.ForegroundProperty,new System.Windows.Data.Binding { Path = new PropertyPath(Kit.IconBrushProperty), Source = item });
        DockPanel.SetDock(icon,Dock.Left); row.Children.Add(icon);
        if (!String.IsNullOrEmpty(tag)) {
            var said = new Border { CornerRadius = Theme.Round("tag"), Background = pal.AccentFill, Padding = new Thickness(7,2,7,2), Margin = new Thickness(8,0,0,0), VerticalAlignment = VerticalAlignment.Center, Child = Words(tag,12,16,P("AccentInk"),600) };
            DockPanel.SetDock(said,Dock.Right); row.Children.Add(said);
        }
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
        var name = new TextBlock { Text = g.Title, TextTrimming = TextTrimming.CharacterEllipsis, LineHeight = 20, LineStackingStrategy = LineStackingStrategy.BlockLineHeight };
        words.Children.Add(name); Kit.TipWhenCut(name,item);
        var second = new DockPanel();
        line.Dot = (Border)Dot(P("Amber")); line.Dot.Margin = new Thickness(0,0,6,0); DockPanel.SetDock(line.Dot,Dock.Left); second.Children.Add(line.Dot);
        line.Words = Words("",12,16,P("Faint")); second.Children.Add(line.Words);
        line.Row = second; words.Children.Add(second);
        row.Children.Add(words);
        item.Content = row;
        item.Checked += delegate { if (item.IsLoaded && !navSetting && !(page == "details" && current == g)) Go("details",g); };
        navigation[key] = item;
        railLines.Add(line);
        RailSay(line);
        return item;
    }
    string GameNote(GameEntry g,out string tone,bool under = false) {
        tone = "Teal";
        if (playing && playGame == g) return T(bench != null ? "playBench" : "playLive");
        if (launchAfterWarm == g) return T("phaseStarting");
        var s = ShadersOf(g);
        tone = "Amber";
        if (!GameThere(g)) return T("playNoFolder");
        if (CopyIssue(g) != null) return T("copyUnrecognized");
        if (!under && !s.Running && EngineProblemNow() != null) return T("railRepair");
        switch (s.Phase) {
            case ShaderPhase.Ready: case ShaderPhase.World: case ShaderPhase.Rest: case ShaderPhase.Unavailable: return null;
            case ShaderPhase.Preparing: tone = "Accent"; break;
            case ShaderPhase.Queued: tone = "Faint"; break;
            case ShaderPhase.Stalled: case ShaderPhase.Stopped: tone = "Danger"; break;
            default: if (under) return null; break;
        }
        return ShaderWord(s);
    }
    void RailSay(RailLine line) {
        string tone, note = GameNote(line.Game,out tone,true);
        line.Row.Visibility = note == null || page == "details" && current == line.Game ? Visibility.Collapsed : Visibility.Visible;
        line.Dot.Background = P(tone); line.Words.Text = note ?? "";
        AutomationProperties.SetName(line.Item,note == null ? line.Game.Title : line.Game.Title + ", " + note);
    }
    void UpdateStatus() { foreach (var line in railLines) RailSay(line); }
    internal static string ChannelOf(string version) {
        return version != null && version.Contains("-test.") ? "testers" : version != null && version.Contains("-beta.") ? "beta" : "stable";
    }
    void Go(string next,GameEntry game = null) {
        Guard(FlushSlide);
        if (page == "setup" && next != "setup") LeaveSetup();
        if (next != page) { settingsQuery = ""; searchGroups = null; newsShown = null; }
        double? before = RailAt(RailHere);
        if (game != null) current = game;
        if (next == page && game == null) return;
        page = next;
        if (layout != null && (railSetup || page == "details" && current != null && !navigation.ContainsKey(GameKey(current)))) RefreshRail();
        string key = RailHere;
        navSetting = true;
        try {
            foreach (var pair in navigation) {
                bool on = pair.Key == key;
                if (pair.Value.IsChecked != on) pair.Value.IsChecked = on;
            }
        } finally { navSetting = false; }
        double rise = Tokens.Number("motion.rise");
        double? here = RailAt(key);
        RenderPage(tour == null,content => stage.Turn(content,new Vector(0,here < before ? -rise : rise)));
        UpdateStatus();
        if (page == "details") GameTourWhenReady();
    }
    string RailHere { get { return page != "details" ? page : current != null && navigation.ContainsKey(GameKey(current)) ? GameKey(current) : "library"; } }
    double? RailAt(string key) {
        RadioButton item;
        return navigation.TryGetValue(key,out item) && layout != null && item.ActualHeight > 0 && item.IsDescendantOf(layout) ? item.TranslatePoint(new Point(),layout).Y : (double?)null;
    }
    TextBox SearchField() {
        var box = new TextBox { Style = S("Search"), Tag = T("searchShort"), Text = query, Width = 280 };
        Kit.SetKeys(box,WithCtrl("K")); AutomationProperties.SetName(box,T("searchHint"));
        box.TextChanged += delegate {
            if (box.Text == query) return;
            query = box.Text;
            if (page != "library") Go("library"); else RefillLibrary();
        };
        return box;
    }
    readonly List<Tuple<string,Border,string>> coverHosts = new List<Tuple<string,Border,string>>();
    void OpenTab(GameEntry g,string tab) {
        Guard(FlushSlide);
        bool same = page == "details" && current == g;
        int from = Array.IndexOf(GameTabs,detailsTab), to = Array.IndexOf(GameTabs,tab);
        detailsTab = tab;
        if (!same) { Go("details",g); return; }
        var head = detailsHead; var strip = detailsSwitch; var body = tabBody;
        RenderPage(tour == null,content => TurnTab(content,head,strip,body,from,to));
    }
    Action<FrameworkElement> Resumed() {
        var head = detailsHead; var strip = detailsSwitch;
        int at = Array.IndexOf(GameTabs,detailsTab);
        if (page != "details" || head == null || stage.Child == null || !head.Whole.IsDescendantOf(stage.Child) || head.Picture.ActualHeight == head.Whole.ActualHeight) return null;
        return content => TurnTab(content,head,strip,null,at,at);
    }
    Action pageFit;
    void RenderPage(bool animate,Action<FrameworkElement> show = null) {
        if (!animate) show = tour == null ? Resumed() : null;
        pageFit = null; pageSays.Clear(); tileSays.Clear(); kept.Clear();
        coverHosts.Clear(); tintSlots.Clear();
        pageScroll = null; LeaveSettings();
        FrameworkElement content;
        if (page == "details" && (current == null || !prefs.library.Contains(current))) page = "library";
        try {
            switch (page) {
                case "details": content = DetailsPage(current); break;
                case "settings": content = SettingsPage(); break;
                case "setup": content = SetupPage(); break;
                case "news": content = NewsPage(); break;
                case "help": content = HelpPage(); break;
                default: content = LibraryPage(); break;
            }
            if (FailProbe != null && FailProbe("page:" + page)) throw new InvalidOperationException("self-test: the page " + page + " fails");
        } catch (Exception ex) { content = PageFailed("page " + page,ex); }
        if (show != null) show(content); else stage.Child = content;
        if (railSetup != (page == "setup")) RefreshRail();
    }
    void Keys(object sender,KeyEventArgs e) {
        if (escaping || FieldMenu.Holds(e)) return;
        if (TourKeys(e)) { e.Handled = true; return; }
        if (KeyAwaited) { Guard(delegate { BindKeyPressed(e); }); e.Handled = true; return; }
        if (e.Key == Key.Escape && DropdownOpen(Keyboard.FocusedElement as DependencyObject)) return;
        if (pageHeld > 0) { LayerKeys(e); return; }
        if (PageKeys(e)) { e.Handled = true; return; }
        string shortcut = ShortcutOf(e.Key,Keyboard.Modifiers,TypingIn(Keyboard.FocusedElement));
        bool ctrl = shortcut != null;
        if (e.Key == Key.Escape && page == "details" && PerfEscape()) { e.Handled = true; return; }
        if (SearchablePage && OpensSearch(shortcut == "search-settings",e.Key,null,false)) { OpenSettingsSearch(false); e.Handled = true; return; }
        if (SearchablePage && e.Key == Key.Escape && settingsSearch != null && (settingsSearch.IsKeyboardFocused || settingsSearch.Text.Length > 0)) {
            SearchEscape(); e.Handled = true; return;
        }
        if (shortcut == "search") { OpenSearch(); e.Handled = true; }
        else if (shortcut == "add" && !Locked) { Guard(AddGamesDialog); e.Handled = true; }
        else if (shortcut == "play" && !working && !(Keyboard.FocusedElement is Button && page == "library")) {
            var g = page == "details" ? current : page == "library" && prefs.library.Count > 0 ? Featured : null;
            if (g != null) { Guard(delegate { PlayPressed(g); }); e.Handled = true; }
        }
        else if (shortcut == "section" && SearchablePage) { NextSection((Keyboard.Modifiers & ModifierKeys.Shift) != 0 ? -1 : 1); e.Handled = true; }
        else if (ctrl && shortcut.StartsWith("page:",StringComparison.Ordinal) && !Locked) { Go(shortcut.Substring(5)); e.Handled = true; }
        else if (e.Key == Key.Escape) {
            if (search.IsKeyboardFocused && search.Text.Length > 0) { search.Text = ""; e.Handled = true; }
            else if (search.IsKeyboardFocused) { LeaveSearch(); e.Handled = true; }
            else if (page != "library") { Go("library"); e.Handled = true; }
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

    internal void FolderWarnings() {
        var message = Text(prefs.ProfileIssue.Text(locale) + "\n" + T("folderProfileOff"),13,null);
        message.SetResourceReference(TextBlock.ForegroundProperty,"Muted");
        Toast(T("settings"),null,"error",sticky:true,content:message);
    }
    internal void HomeFallback(string wanted,string reason) {
        if (FolderPath.Enabled && reason.StartsWith("folder",StringComparison.Ordinal) && locale.Strings.ContainsKey(reason))
            reason = T(reason);
        Toast(T("homeFallbackTitle"),T("homeFallback",wanted,reason,home),"error",Btn(T("logsFolder"),delegate { Reveal(home); },"Button",GlyphOf(0xE838)),true);
    }
    internal void GraphicsSetAside(string path) {
        Toast(T("graphicsSetAsideTitle"),T("graphicsSetAside",Path.GetFileName(path)),"error",Btn(T("logsFolder"),delegate { Reveal(Path.GetDirectoryName(path)); },"Button",GlyphOf(0xE838)),true);
    }
    internal void SaySettingsApart(List<SettingsApart.Kept> found) {
        if (Diagnostics.Enabled) foreach (var one in found)
            Diagnostics.LauncherLog(home,"Settings: the game could not write " + one.Refused + "; " + (!one.Choices ? "nothing was changed in the game" : one.Taken ? "its choices are put back in it" : "its choices stay in " + one.Folder));
        var said = found.FirstOrDefault(k => k.Unwritable) ?? found.FirstOrDefault(k => k.Choices && k.Taken) ?? found.FirstOrDefault(k => !k.Choices);
        if (said == null) return;
        Toast(T("settingsApartTitle"),said.Unwritable ? T("settingsApartKept",said.Refused,said.Folder) : T(said.Choices ? "settingsApart" : "settingsApartNone",said.Refused),"error",
            Btn(T("showFile"),delegate { Reveal(Path.GetDirectoryName(said.Refused)); },"Button",GlyphOf(0xE838)),true);
    }
    internal void SettingsSetAside(string path) {
        Toast(T("settingsSetAsideTitle"),T("settingsSetAside",Path.GetFileName(path)),"error",Btn(T("logsFolder"),delegate { Reveal(home); },"Button","\uE838"),true);
    }
    FrameworkElement Progress(double fraction,out ScaleTransform fill,double height = 4,Thickness margin = default(Thickness)) {
        var track = Theme.ClipRound(new Grid { Height = height, Margin = margin },"bar");
        track.Children.Add(new Border { Background = P("Track") });
        fill = new ScaleTransform(0,1);
        track.Children.Add(new BarFill(fill,Materials.Contrast ? P("Accent") : pal.Gradient("progress")));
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
                segment.Width = part; segment.CornerRadius = Theme.RoundFit("bar",part,track.ActualHeight);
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
    bool RefusedWhilePlaying() {
        if (playing) Toast(T("whilePlaying"),null,"info");
        return playing;
    }
    async void Work(Func<Task> action,string message,Action after = null,Action finished = null,string success = null,bool session = false,bool duringGame = false,string also = null) {
        bool side = duringGame && playing && working;
        if (side ? beside : working || beside && !session) { RefusedWhilePlaying(); return; }
        if (side) beside = true; else working = true;
        if (!session) SetBusy(true,message);
        string failure = null; bool release = false;
        try { await action(); }
        catch (Exception ex) { release = ex is Problem && PageHelps.Contains(ex.Message); failure = ex is Problem ? RepairWhy((Problem)ex) : locale.Error(ex); if (session && Diagnostics.Enabled) Diagnostics.LauncherLog(home,SessionFailure(ex)); }
        finally {
            if (side) beside = false; else working = false;
            if (after != null) try { after(); } catch (Exception ex) { if (failure == null) failure = locale.Error(ex); }
            if (side || !beside) SetBusy(false,null);
        }
        if (drawOwed && !DrawWaits) DrawOwed(); else KeepFocus(delegate { RenderPage(false); RefreshRail(); });
        if (failure != null) Toast(T("failedTitle"),failure,"error",release ? ReleaseButton() : null,release);
        else if (also != null) Toast(success ?? T("done"),also,"info",null,true);
        else if (success != null || message != null) Say(success ?? T("done"));
        if (finished != null) Guard(finished);
    }
    internal static string SessionFailure(Exception ex) {
        string words = ex is Problem ? new Locale("en","en").Error(ex) : ex.GetType().Name + ": " + ex.Message;
        return "Session: the launch stopped on an error: " + System.Text.RegularExpressions.Regex.Replace(words ?? "",@"\s*[\r\n]+\s*"," ").Trim();
    }

    internal void OpenArgument(string path) {
        if (page == "setup") LeaveSetup();
        Guard(delegate {
            var entry = AddGame(path); Persist();
            current = entry; page = "details"; Draw(); Launch(entry);
        });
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
    internal static string GlyphOf(int code) { return ((char)code).ToString(); }

    void Launch(GameEntry g,bool playNow = false,BenchRun run = null) {
        Guard(WarnLowDisk);
        if (demo || working) return;
        LeaveConfigs(run);
        if (bench != null) {
            if (bench.Watch != null) bench.Watch.Stop();
            if (bench.Clocks != null) { bench.Clocks.Dispose(); bench.Clocks = null; }
            StaleBench("its run " + Product.Shown(bench.Folder ?? "?"),run);
        }
        bench = null; benchSaid = null;
        launchBegan = false;
        if (run == null) TakeAskedConsole(g);
        if (launchAfterWarmRun != null && launchAfterWarmRun != run) { StaleBench("a run waiting for the preparation to give way",run); launchAfterWarmRun = null; launchAfterWarm = null; }
        if (warmGame != null) {
            if (ReadOnThenPlay(g,playNow,run)) return;
            if (playNow || run != null || !PlayGate(g)) GiveWay(g,playNow,run);
            return;
        }
        if (WindowsRefused(true) || EngineBusy(() => Launch(g,playNow,run))) return;
        Guard(delegate { CheckUnfinished(false); });
        if (CommitGate(g,playNow,run)) return;
        if (NvGate(g,playNow,run)) return;
        if (!playNow && PlayGate(g)) return;
        if (detecting != null && !detecting.IsCompleted && !hardwareWaited) { WaitForHardware(() => Launch(g,playNow,run)); return; }
        if (playNow && ReadThenPlay(g,run)) return;
        var game = Installation.Select(g.path); GameFolder.Apart(game.Root,prefs);
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Game folder: " + GameFolder.Report(GameFolder.Inspect(game.Root)));
        Files.Probe(prefs.ActiveCache,"cacheUnwritable");
        Files.Probe(prefs.ActiveData,"dataUnwritable");
        GraphicsSettings graphics;
        string graphicsProblem = null;
        string titleHome = TitleHome(g);
        try {
            graphics = GraphicsSettings.ForLaunch(titleHome,prefs.language);
            if (KnowMonitor(graphics,Displays.Read)) graphics.Save(titleHome,"launcher");
        }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; graphicsProblem = locale.Error(e); graphics = GraphicsSettings.Load(titleHome); }
        string preparedConsole = g.shaders == "ready" && g.essentialTotal > 0 ? g.console : null;
        try { if (graphics.TakeConsoleRequest(g,titleHome)) { ConsoleMoved(g); Persist(); } }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; if (graphicsProblem == null) graphicsProblem = locale.Error(e); }
        SharedWritten();
        var effective = prefs.For(g);
        string launchConsole = run != null && run.Console != null ? run.Console : cliConsole ?? g.console;
        if (ShaderPrep.PerConsole) g.On(launchConsole,delegate { preparedConsole = g.shaders == "ready" && g.essentialTotal > 0 ? launchConsole : null; });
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
        Precompile.ConfigurePlay(command,preparedConsole != null && preparedConsole == launchConsole,playNow,run != null);
        if (run == null && command.EnvironmentVariables[Precompile.ScopeVariable] == Precompile.Needed && AutoPrepareAllowed && g.preload && !g.prepPaused) { g.autoPrepare = true; Guard(Persist); }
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
        bool fsr4On = Fsr4Fallback.On(graphics);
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
        if (Diagnostics.Enabled) Diagnostics.RecordLaunch(home,command);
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
        g.lastPlayed = started.Ticks;
        Persist();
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
        var missed = new Dictionary<string,Exception>();
        var apart = new List<SettingsApart.Kept>();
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
                catch (System.ComponentModel.Win32Exception e) { throw StartRefusal.Of(command.FileName,e); }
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
                    StartRefusal.Of(journal,Product.EngineIn(Engine.Folder));
                    if (run == null) Stability.Read(home,child.Id,started,error);
                    if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Session exit code " + child.ExitCode);
                    return child.ExitCode;
                }
            },(copy,e) => {
                missed[copy] = e;
                if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Saves: the copy " + copy + " was not made: " + e.GetType().Name + ": " + e.Message);
            });
            sessionError = error;
            apart = SettingsApart.TakeBack(home,prefs.ActiveData);
            var lasted = DateTime.UtcNow - started;
            quickRestarts = ExitStatus == SessionEnd.RestartCode && lasted < SessionEnd.Quick ? quickRestarts + 1 : 0;
            end = SessionEnd.Of(ExitStatus,stoppedByPlayer,bench != null,quickRestarts);
            if (restartAsked && end == SessionEnd.Kind.Ended) end = SessionEnd.Kind.Restart;
            restartAsked = false;
            if (end == SessionEnd.Kind.BenchStopped) stoppedByPlayer = true;
            if (end == SessionEnd.Kind.Crashed) { crash = new Crash { Game = g, Code = ExitStatus, Detail = error.Trim(), Duration = lasted, Pid = enginePid, Started = started }; crash.NoteMods(modsLoaded); }
            if (crash != null) crash.LookForFault();
        }),null,delegate {
            bool again = end == SessionEnd.Kind.Restart;
            EndSessionView(again);
            launchedNext = null;
            Guard(delegate { DriverCacheAfterRun(g); });
            if (!again) PresenceIdle();
            if (playTimer != null) playTimer.Stop();
            g.playSeconds += played.Take();
            if (effective.preload && Product.PreloadAllowed) g.On(launchConsole,delegate { Preloaded(g,started); });
            if (nvResult != null) { prefs.nvProfileApplied = nvResult; nvStatus = null; }
            Persist();
        },delegate {
            SayMissedCopies(missed);
            SaySettingsApart(apart);
            var outdated = Outdated(hardware);
            if (outdated.Count > 0) { Persist(); RenderPage(false); RefreshRail(); Guard(delegate { PrepareOutdated(outdated,true); }); }
            if (journal != null && journal.WorldAt > 0) { g.On(launchConsole,delegate { g.worldAt = DateTimeOffset.UtcNow.ToUnixTimeSeconds(); }); Guard(Persist); }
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
                CrashLog.Complete(crash,command.EnvironmentVariables["COROQ_DATA_DIR"] ?? prefs.ActiveData);
                crash.NoteAntiLag(journal);
                if (crash.Frozen && run != null) crash.BenchTeleport = Crash.AtTeleport(Benchmark.Events(run.Folder));
                MfgFallBack(crash,titleHome,mfgOn,mfgForced,journal,started);
                RouteFallBack(crash,titleHome,routeOn,routeForced,journal,started);
                Fsr4FallBack(crash,titleHome,fsr4On,journal,started);
                lastCrash = crash; RenderPage(false); if (CliRun == null) ShowReport(crash);
            } else if (run == null && CliRun == null) Guard(delegate { SayDamage(g,command.EnvironmentVariables["COROQ_DATA_DIR"] ?? prefs.ActiveData,enginePid,started); });
            if (run == null) Guard(delegate { RecordSession(g,shown,crash != null,ExitStatus,journal != null && journal.WorldAt > 0,launchConsole,graphics); });
            ReadFactsAgain(g);
            Guard(delegate { CountGame(g,launchConsole); });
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
            : "Session: Skip asked, but the engine has no skip event (an older engine, or past its start)");
        if (set == 0) Toast(T("skipStartShadersNone"),null,"info");
        SayPlay();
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
            if (g.shaders == "ready" && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Shaders prepared before the game of " + g.Title + ": " + result.Done + " of " + result.Total);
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
    DispatcherTimer sessionTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
    void ShowSession(GameEntry g,DateTime started) {
        playing = true; playGame = g; playStarted = started; startSkipped = false;
        RenderPage(false); RefreshRail();
        sessionTimer.Stop();
        sessionTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
        sessionTimer.Tick += delegate { SayPlay(); };
        if (!Motion.Still) sessionTimer.Start();
        if (bench != null) WatchBench();
    }
    bool startSkipped;
    internal static bool SkipOffered(JournalSession s,bool skipped) {
        return s != null && !s.Ended && !s.InGame && s.Startup == "shaders" && s.StartTotal > 0 && !skipped;
    }
    Task<Hardware> detecting;
    async void DetectHardware(bool again = false) {
        if (!Hardware.Enabled || (detecting != null && !(again && detecting.IsCompleted))) return;
        detecting = Task.Run(() => Hardware.Detect());
        Hardware fresh;
        try { fresh = await detecting; }
        catch (Exception) {
            if (hardware == null) { hardware = new Hardware(); if (!Locked && (page == "settings" || page == "setup")) RenderPage(false); SayChecks(); }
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
        if (page == "setup") { if (SetupAt == "pc") Guard(AdviseConsole); }
        else Guard(delegate { if (AdviseSkipped()) { changed = true; AfterConsole(); } });
        if (SettleForHardware(fresh)) changed = true;
        Guard(CheckWindows);
        Guard(delegate { ReadPcFacts(fresh); });
        SayChecks();
        if (changed && !Locked) KeepFocus(delegate { RenderPage(false); RefreshRail(); });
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

    string EngineProblem() { return ReadyChecks.EngineProblem(locale); }
    void CheckEngineFolder() {
        if (demo) return;
        int back = FileRepair.Recover(RepairInstall);
        if (back > 0 && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Repair: " + back + " file(s) put back after a repair that was cut");
        string problem = EngineProblem();
        if (problem == null) {
            var missing = StartupRepair.Check(Product.Base);
            if (missing != null) problem = locale.Error(missing);
        }
        if (problem == null) { CheckNvidiaFiles(); return; }
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Engine folder check: " + problem.Replace('\n',' '));
        EndRepairToast(Toast(T("engineDamagedTitle"),problem,"error",Btn(T("repair"),RepairEngine,"Primary",GlyphOf(0xE90F)),true));
    }
    void ImportSaid() {
        var trouble = KelvaroqImport.Trouble;
        if (trouble != null && page == "setup") return;
        bool open = trouble != null && trouble.Message == "kelvaroqImportOpen";
        if (trouble != null && (!open || prefs.library.Count == 0)) Toast(T("kelvaroqImportTitle"),locale.Error(trouble),open ? "info" : "error",null,true);
        else if (trouble == null) {
            string said = KelvaroqImport.Library ? T("kelvaroqImport") : null;
            int kept = KelvaroqImport.SavesKept;
            if (kept == 0) { if (said != null) Toast(T("kelvaroqImportTitle"),said,"success"); return; }
            Border holder = null;
            var g = page == "setup" ? null : current ?? prefs.library.FirstOrDefault();
            var see = g == null ? null : Btn(T("gameTabSaves"),delegate { Dismiss(holder); OpenTab(g,"saves"); });
            holder = Toast(T("kelvaroqImportTitle"),locale.Follow(said,kept == 1 ? T("kelvaroqImportKeptOne") : T("kelvaroqImportKeptMany",kept)),"info",see,true);
        }
    }
    void UpdateOnStart() {
        if (demo) return;
        UpdateRecord r = null;
        try { r = UpdateStore.Current.Load(); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        if (r == null) return;
        bool undone = r.state == "rolledback";
        if (!undone && (r.state != "staged" || r.reason == null)) return;
        if (!undone || r.reason == "damaged") Toast(T("updateNotInstalledTitle"),UpdateNext(T("updateNotInstalled",r.tag.Substring(1),UpdateReason(r.reason),Product.Version),r.reason),"error",null,true);
        else Toast(T("updateRolledBackTitle"),T("updateRolledBack",r.tag.Substring(1),UpdateReason(r.reason),Product.Version),"error",null,true);
        if (undone) r.state = "reported"; else r.reason = null;
        try { UpdateStore.Current.Save(r); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
    }
    string UpdateNext(string said,string reason) {
        return reason.StartsWith("room:",StringComparison.Ordinal) ? Follow(said,T("updateAfterRoom")) : reason.StartsWith("locked:",StringComparison.Ordinal) ? Follow(said,T("updateAfterLocked")) : said;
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
        string plain = System.Text.RegularExpressions.Regex.Replace(reason ?? "","^(apply|switch): ","");
        return plain == "updatePackage" ? T("updateReasonDamaged") : plain.Length == 0 || locale.Strings.ContainsKey(plain) ? T("updateReasonInterrupted") : plain;
    }
}
}
