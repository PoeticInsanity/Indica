// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Markup;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Imaging;
using System.Windows.Shapes;
using System.Windows.Threading;
using Microsoft.Win32;

namespace Coroq {
internal sealed partial class SetupWindow : GlassWindow {
    SetupText text;
    Look look;
    readonly bool dark, uninstall;
    readonly Payload payload;
    Installed installed;
    string folder;
    bool detailsOpen;
    bool allUsers, licenseOpen, removeData, weighing, removing, desktop = true, startMenu = true;
    string removalRefused;
    ProfileRemoval removal;
    BackendRun run;
    string page = "welcome", failure;
    readonly Grid root = new Grid();
    readonly Border host = new Border(), footerHost = new Border();
    DispatcherTimer poll;
    double shownPercent;
    internal int ExitStatus;
    internal readonly bool Capturing;
    internal string SamplePhase; internal long SampleDone, SampleTotal;

    internal SetupWindow(string language,Payload payload,Installed installed,bool uninstall,bool capturing = false,bool? forceDark = null,
            Installed personal = null,Installed shared = null) : base(forceDark ?? SystemDark(),ProductNames.Product,ResizeMode.CanMinimize) {
        personalCopy = personal;
        sharedCopy = shared;
        this.payload = payload; this.installed = installed; this.uninstall = uninstall; Capturing = capturing;
        text = new SetupText(language);
        FieldMenu.Speak(name => T(name),null);
        dark = forceDark ?? SystemDark();
        string glass = capturing ? Environment.GetEnvironmentVariable("COROQ_CAPTURE_GLASS") : null;
        look = new Look(dark,capturing ? glass == "opaque" : Look.TransparencyOff,capturing ? glass == "contrast" : SystemParameters.HighContrast);
        look.Publish(Resources);
        using (var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("setup.xaml"))
        using (var reader = new StreamReader(stream))
            Resources.MergedDictionaries.Add((ResourceDictionary)XamlReader.Parse(Theme.Xaml(reader.ReadToEnd(),Assembly.GetExecutingAssembly().GetName().Name)));
        if (!capturing) Look.Current = look;
        WindowFrame.Reduced = look.Opaque; Materials.Reduced = look.Opaque; GlassWindow.Headless = capturing; GlassDialog.Preferred = dark;
        Glass.SetDark(root,dark);
        root.SetValue(TextElement.FontFamilyProperty,SetupType.Text);
        TextOptions.SetTextFormattingMode(root,TextFormattingMode.Display);
        allUsers = installed != null ? installed.AllUsers : false;
        folder = installed != null ? installed.Location : SetupPlaces.DefaultFolder(false);
        var size = WindowFit.Within(880,660);
        Width = size.Width; Height = size.Height; WindowStartupLocation = WindowStartupLocation.CenterScreen;
        Loaded += delegate { WindowFit.Keep(this); };
        DpiChanged += delegate { Dispatcher.BeginInvoke(new Action(delegate { WindowFit.Keep(this); }),DispatcherPriority.Background); };
        FontFamily = SetupType.Text;
        UseLayoutRounding = true; TextOptions.SetTextFormattingMode(this,TextFormattingMode.Display);
        using (var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("indica.ico"))
            if (stream != null) { var icon = BitmapFrame.Create(stream,BitmapCreateOptions.None,BitmapCacheOption.OnLoad); icon.Freeze(); Icon = icon; }
        Closing += (s,e) => { if (removing || run != null && !run.Finished && !Capturing) { e.Cancel = true; AskCancel(); } };
        Activated += delegate { if (page == "uninstall" && !Capturing && !weighing && SetupPlaces.RemovalRefused != removalRefused) Show("uninstall",false); };
        Content = root;
        page = uninstall ? (installed == null ? "notinstalled" : "uninstall") : "welcome";
        if (personalCopy != null && sharedCopy != null) page = "choose";
        Build();
        if (page == "welcome" && !capturing && SetupMark.Animated) Intro();
    }
    internal static bool SystemDark() {
        try {
            using (var key = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"))
                return key == null || !(key.GetValue("AppsUseLightTheme") is int) || (int)key.GetValue("AppsUseLightTheme") == 0;
        } catch (Exception) { return true; }
    }
    // A folder with Indica markers but no matching uninstall entry is updated only after the player confirms.
    internal static bool ConfirmUncertain(Window owner,string language,SetupTarget target,string version) {
        var messages = new SetupText(language);
        string act = SetupTarget.Action(target.Existing,version);
        string shown = SetupVersion.Shown(target.Existing.Version,"?");
        var ask = GlassDialog.Words.Of(messages.T("confirmExistingAsk",SetupPlaces.Shown(target.Folder),shown),
            messages.T(act == "reinstall" ? "reinstall" : "update"),messages.T("cancel"));
        ask.SafeDefault = true;
        return GlassDialog.Show(owner,SystemDark(),GlassDialog.Tone.Question,ask);
    }
    string T(string key,params object[] args) { return text.T(key,args); }
    Brush P(string key) { return look.Brush(key); }
    Style S(string key) { return (Style)Resources[key]; }
    TextBlock Text(string s,double size,Brush color,int weight = 400) {
        return new TextBlock { Text = s, Foreground = color, FontSize = size, FontWeight = FontWeight.FromOpenTypeWeight(weight), TextWrapping = TextWrapping.Wrap, VerticalAlignment = VerticalAlignment.Center };
    }
    TextBlock Mono(string s,double size,Brush color) {
        var t = Text(s,size,color,500); t.FontFamily = SetupType.Mono; return t;
    }
    static double Pt(string role) { return Tokens.Number("type." + role + ".size"); }
    TextBlock Mixed(string key,double size,Brush color,params string[] values) {
        var t = Text("",size,color);
        var slots = new object[values.Length];
        for (int i = 0; i < values.Length; i++) slots[i] = ((char)(0xE000 + i)).ToString();
        var piece = new System.Text.StringBuilder();
        foreach (char ch in T(key,slots)) {
            int slot = ch - 0xE000;
            if (slot < 0 || slot >= values.Length) { piece.Append(ch); continue; }
            if (piece.Length > 0) { t.Inlines.Add(new Run(piece.ToString())); piece.Clear(); }
            t.Inlines.Add(new Run(values[slot]) { FontWeight = FontWeights.SemiBold });
        }
        if (piece.Length > 0) t.Inlines.Add(new Run(piece.ToString()));
        return t;
    }
    TextBlock Heading(string s) {
        var t = new TextBlock { Text = s, Foreground = P("Ink"), TextWrapping = TextWrapping.Wrap, FontFamily = SetupType.Title, FontWeight = FontWeights.Bold,
            FontSize = Pt("pageTitle"), LineHeight = Tokens.Number("type.pageTitle.line"), LineStackingStrategy = LineStackingStrategy.BlockLineHeight,
            VerticalAlignment = VerticalAlignment.Center };
        TextOptions.SetTextFormattingMode(t,TextFormattingMode.Ideal);
        return t;
    }
    FrameworkElement Glyph(string name,double size,Brush color) {
        var icon = Icons.Draw(name,size,color);
        icon.VerticalAlignment = VerticalAlignment.Center;
        return icon;
    }
    Button Btn(string caption,Action act,string style = "Button",string icon = null) {
        var button = new Button { Style = S(style) };
        if (icon == null) button.Content = caption;
        else {
            var row = new StackPanel { Orientation = Orientation.Horizontal };
            var g = Icons.Draw(icon,Tokens.Number("size.icon"),null);
            Icons.Follow(g,button,Control.ForegroundProperty);
            g.Margin = new Thickness(0,0,8,0); g.VerticalAlignment = VerticalAlignment.Center;
            var words = new TextBlock { Text = caption, VerticalAlignment = VerticalAlignment.Center };
            Kit.SetCenterText(words,true);
            row.Children.Add(g); row.Children.Add(words);
            button.Content = row;
        }
        AutomationProperties.SetName(button,caption);
        if (act != null) button.Click += delegate { Guard(act); };
        return button;
    }
    Button Main(string caption,string sub,string icon,Action act) {
        var button = Btn(caption,act,"Primary",icon);
        if (!String.IsNullOrEmpty(sub)) { button.ToolTip = sub; AutomationProperties.SetHelpText(button,sub); }
        return button;
    }
    void Guard(Action act) {
        try { act(); }
        catch (Exception ex) {
            if (ex is OutOfMemoryException) throw;
            var p = ex as SetupProblem;
            failure = p != null ? T(p.Message,p.Args) : T("failError","?") + "\n" + ex.Message;
            Show("failed");
        }
    }
    string Version { get { return payload != null && !String.IsNullOrEmpty(payload.version) ? payload.version : Assembly.GetExecutingAssembly().GetName().Version.ToString(3); } }

    void Build() {
        GlassFrame.Words.Close = T("close"); GlassFrame.Words.Minimize = T("minimize");
        root.Children.Clear();
        foreach (var b in new[]{host,footerHost}) { var parent = b.Parent as Panel; if (parent != null) parent.Children.Remove(b); }
        root.Background = P("Base");
        foreach (var glow in look.Glows()) root.Children.Add(new Border { Background = glow, IsHitTestVisible = false });
        var layout = new Grid();
        layout.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        layout.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1,GridUnitType.Star) });
        layout.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        var head = new DockPanel { Margin = new Thickness(40,24,40,0), LastChildFill = false };
        var language = new ComboBox { Style = S("Picker"), Width = 196, VerticalAlignment = VerticalAlignment.Center };
        foreach (var name in SetupText.Names) language.Items.Add(name);
        language.SelectedIndex = Array.IndexOf(SetupText.Codes,text.Code);
        AutomationProperties.SetName(language,T("language"));
        language.SelectionChanged += delegate { text = new SetupText(SetupText.Codes[language.SelectedIndex]); Build(); };
        language.IsEnabled = run == null || run.Finished;
        DockPanel.SetDock(language,Dock.Right); head.Children.Add(language);
        layout.Children.Add(head);
        host.Margin = new Thickness(32,12,16,0);
        Grid.SetRow(host,1); layout.Children.Add(host);
        footerHost.Margin = new Thickness(40,8,40,24);
        Grid.SetRow(footerHost,2); layout.Children.Add(footerHost);
        root.Children.Add(layout);
        Title = T(uninstall ? "windowUninstall" : "windowInstall");
        Show(page,false);
    }
    void Show(string next,bool animate = true) {
        if (next == "failed" && ExitStatus == 0 && Environment.GetEnvironmentVariable("COROQ_SETUP_STATUS") != "0")
            ExitStatus = 1;
        page = next;
        var content = new StackPanel { Margin = new Thickness(8,0,24,24) };
        var buttons = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right };
        switch (page) {
            case "choose": CopyChoices(content,buttons); break;
            case "welcome": Welcome(content,buttons); break;
            case "progress": Progress(content,buttons); break;
            case "done": KeepLanguage(); Done(content,buttons); break;
            case "failed": Failed(content,buttons); break;
            case "cancelled": Cancelled(content,buttons); break;
            case "uninstall": UninstallConfirm(content,buttons); break;
            case "running": StillRunning(content,buttons); break;
            case "uninstalled": Uninstalled(content,buttons); break;
            case "notinstalled": NotInstalled(content,buttons); break;
        }
        var scroll = new ScrollViewer { Style = S("PageScroll"), VerticalScrollBarVisibility = ScrollBarVisibility.Auto, Content = content };
        ScrollFade.SetSoft(scroll,true);
        host.Child = scroll;
        var foot = new DockPanel();
        DockPanel.SetDock(buttons,Dock.Right); foot.Children.Add(buttons);
        if (footNote != null) { footNote.VerticalAlignment = VerticalAlignment.Center; foot.Children.Add(footNote); footNote = null; }
        footerHost.Child = foot;
        if (animate) Motion.Enter(content,10,0,Motion.Ms("setup"));
    }
    FrameworkElement footNote;
    void SayVersion(string version) { footNote = Text(T("version",version),Pt("detail"),P("Muted")); }
    StackPanel Card(Panel content,double top = 16) {
        var rows = new StackPanel();
        content.Children.Add(new Plate { Role = "pane", Fill = (Brush)Resources["Pane"], Stroke = (Brush)Resources["PaneEdge"], Padding = new Thickness(20,8,20,8), Child = rows,
            Margin = new Thickness(0,top,0,0) });
        return rows;
    }
    TextBlock Hint(string s) { var t = Hints.Mark(Text(s,Pt("detail"),P("Muted"))); return t; }
    TextBlock Readout(string s) { var t = Mono(s,Pt("readout"),P("Muted")); t.TextWrapping = TextWrapping.Wrap; return t; }
    void Row(Panel card,string caption,FrameworkElement detail,UIElement action,params FrameworkElement[] below) {
        var dock = new DockPanel { Margin = new Thickness(0,12,0,12) };
        if (action != null) {
            var holder = new Border { Child = action, Margin = new Thickness(20,0,0,0), VerticalAlignment = VerticalAlignment.Center };
            DockPanel.SetDock(holder,Dock.Right); dock.Children.Add(holder);
        }
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        if (caption != null) words.Children.Add(Text(caption,Pt("label"),P("Ink"),600));
        if (detail != null) { detail.Margin = new Thickness(0,caption != null ? 3 : 0,0,0); words.Children.Add(detail); }
        foreach (var more in below) if (more != null) words.Children.Add(more);
        dock.Children.Add(words);
        card.Children.Add(dock);
    }
    FrameworkElement Status(string s,string tone,double size,int weight = 400) {
        var line = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        var dot = Theme.Dot(P(tone)); dot.Margin = new Thickness(0,0,8,0);
        line.Children.Add(dot);
        var words = Text(s,size,P(tone),weight); words.TextWrapping = TextWrapping.Wrap;
        line.Children.Add(words);
        return line;
    }
    FrameworkElement StepMark(int state,int number) {
        var mark = new Border { Width = 24, Height = 24, CornerRadius = Theme.Round("icon"), VerticalAlignment = VerticalAlignment.Center,
            Background = state < 0 ? (Brush)Resources["AccentFill"] : state == 0 ? P("FlameSoft") : P("Field"),
            BorderBrush = state < 0 ? (Brush)Resources["AccentRing"] : state == 0 ? P("AccentText") : P("Line"), BorderThickness = new Thickness(state == 0 ? 1.5 : 1) };
        FrameworkElement inside = state < 0 ? (FrameworkElement)Glyph("check",14,(Brush)Resources["AccentInk"])
            : Text(number.ToString(text.Culture),Pt("detail"),state == 0 ? P("AccentText") : P("Faint"),600);
        inside.HorizontalAlignment = HorizontalAlignment.Center;
        mark.Child = inside;
        return mark;
    }
    void AddButton(StackPanel buttons,Button b) { b.Margin = new Thickness(8,0,0,0); buttons.Children.Add(b); }

    Brush Halo() {
        var halo = new RadialGradientBrush();
        var c = look["Copper"];
        halo.GradientStops.Add(new GradientStop(Look.Fade(c,dark ? 0.42 : 0.30),0));
        halo.GradientStops.Add(new GradientStop(Look.Fade(c,0),1));
        halo.Freeze();
        return halo;
    }
    Grid Stage(out Ellipse halo,out SetupMark mark,out FrameworkElement word) {
        var intro = new Grid { Background = P("Base") };
        foreach (var glow in look.Glows()) intro.Children.Add(new Border { Background = glow, IsHitTestVisible = false });
        halo = new Ellipse { Width = 560, Height = 560, Fill = Halo(), IsHitTestVisible = false };
        intro.Children.Add(halo);
        var stack = new StackPanel { HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
        mark = new SetupMark(196,false,0.22,P("Copper"));
        mark.View.HorizontalAlignment = HorizontalAlignment.Center;
        word = Theme.BrandLockup(240,dark);
        word.HorizontalAlignment = HorizontalAlignment.Center; word.Margin = new Thickness(0,0,0,0);
        stack.Children.Add(word);
        intro.Children.Add(stack);
        Glass.SetDark(intro,dark);
        intro.SetValue(TextElement.FontFamilyProperty,SetupType.Text);
        return intro;
    }
    void Intro() {
        Ellipse halo; SetupMark mark; FrameworkElement word;
        var intro = Stage(out halo,out mark,out word);
        halo.Opacity = 0; mark.View.Opacity = 0;
        root.Children.Add(intro);
        var smooth = new CubicEase { EasingMode = EasingMode.EaseOut };
        halo.BeginAnimation(OpacityProperty,new DoubleAnimation(0,1,TimeSpan.FromMilliseconds(700)) { EasingFunction = smooth });
        mark.Reveal();
        Motion.Enter(word,12,900,420);
        bool gone = false;
        Action leave = delegate {
            if (gone) return; gone = true;
            var stack = (FrameworkElement)word.Parent;
            var shrink = new ScaleTransform(1,1); stack.RenderTransformOrigin = new Point(0.5,0.5); stack.RenderTransform = shrink;
            shrink.BeginAnimation(ScaleTransform.ScaleXProperty,new DoubleAnimation(1,0.92,TimeSpan.FromMilliseconds(420)) { EasingFunction = smooth });
            shrink.BeginAnimation(ScaleTransform.ScaleYProperty,new DoubleAnimation(1,0.92,TimeSpan.FromMilliseconds(420)) { EasingFunction = smooth });
            var fade = new DoubleAnimation(1,0,TimeSpan.FromMilliseconds(420)) { EasingFunction = smooth };
            fade.Completed += delegate { root.Children.Remove(intro); };
            intro.BeginAnimation(OpacityProperty,fade);
        };
        var timer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(2400) };
        timer.Tick += delegate { timer.Stop(); leave(); };
        timer.Start();
        intro.MouseLeftButtonDown += delegate { leave(); };
        PreviewKeyDown += (s,e) => { if (!gone && (e.Key == Key.Enter || e.Key == Key.Space || e.Key == Key.Escape)) { leave(); e.Handled = true; } };
    }
    internal FrameworkElement IntroScene(out Action<double> at) {
        Ellipse halo; SetupMark mark; FrameworkElement word;
        var intro = Stage(out halo,out mark,out word);
        intro.Width = 880; intro.Height = 620;
        Func<double,double> clamp = v => Math.Max(0,Math.Min(1,v));
        Func<double,double> cubic = v => 1 - Math.Pow(1 - v,3);
        Func<double,double> back = v => { double x = 1 - v; return 1 - (x * x * x - x * 0.35 * Math.Sin(Math.PI * x)); };
        at = t => {
            halo.Opacity = cubic(clamp(t / 0.7));
            double u = (t - 0.7) / 0.82;
            mark.Pose(0.72 + 0.28 * back(clamp((t - 0.12) / 0.76)),u >= 0 && u <= 1 ? (double?)(-1 + 2 * (0.5 - 0.5 * Math.Cos(Math.PI * u))) : null,
                cubic(clamp((t - 0.12) / 0.52)));
            word.Opacity = cubic(clamp((t - 0.9) / 0.42));
        };
        return intro;
    }
    internal FrameworkElement IntroStill() {
        Ellipse halo; SetupMark mark; FrameworkElement word;
        var intro = Stage(out halo,out mark,out word);
        mark.Pose(1,null);
        return intro;
    }

    InstallCancellation cancelState = new InstallCancellation();
    SetupProfile profile;
    volatile InstallBackup backup;
    void ReleaseProfile() {
        if (profile != null) profile.Dispose();
        profile = null;
    }
    void ResetAttempt() {
        if (backup != null) { backup.Discard(); backup = null; }
        ReleaseProfile();
        cancelState = new InstallCancellation();
        run = null;
        cancelButton = null;
        shownPercent = 0;
    }
    const long SpareBytes = 64L << 20;
    long Needed { get { return payload.installed_bytes + SpareBytes + (installed == null && SetupPlaces.SameDrive(folder,System.IO.Path.GetTempPath()) ? payload.size : 0); } }
    void Room(string at,long need) {
        long free = SetupPlaces.Free(at);
        if (free >= 0 && free < need) throw new SetupProblem("noSpace",System.IO.Path.GetPathRoot(at),SetupPlaces.Size(need,text.Culture),SetupPlaces.Size(free,text.Culture));
    }
    void StartInstall() {
        ResetAttempt();
        var confirmed = Selection();
        confirmed.Recheck();
        if (payload == null) throw new SetupProblem("failNoPayload",ProductNames.LatestShown);
        Room(folder,Needed);
        Room(System.IO.Path.GetTempPath(),payload.size + SpareBytes + (installed != null ? Math.Max(0,payload.installed_bytes) : 0));
        run = new BackendRun(BackendRun.NewFolder());
        Show("progress");
        var work = run;
        Task.Run(delegate {
            try {
                confirmed.Recheck();
                profile = SetupProfile.Open(confirmed);
                string options = confirmed.DirectoryArgument +
                    " /LANG=" + text.Backend + " /MERGETASKS=" + BackendRun.Quote("desktopicon") + " /PROGRESS=" + BackendRun.Quote(run.ProgressFile) +
                    " /CANCEL=" + BackendRun.Quote(run.CancelFile) + " /LOG=" + BackendRun.Quote(run.LogFile);
                string exe = payload.Extract(work.Folder,v => {});
                confirmed.Recheck();
                profile.BeforeCopy();
                if (confirmed.Existing != null) backup = InstallBackup.Capture(confirmed.Folder,Version);
                string args = "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART " + (allUsers ? "/ALLUSERS " : "/CURRENTUSER ") + options;
                run.Start(exe,args,false);
            } catch (Exception ex) {
                if (backup != null) { backup.Discard(); backup = null; }
                ReleaseProfile();
                work.DropInstaller();
                var p = ex as SetupProblem;
                SetupPlaces.Refusal(p == null ? ex.GetType().Name : p.Message);
                Dispatcher.BeginInvoke(new Action(delegate { failure = p != null ? T(p.Message,p.Args) : T("failStart",ex.Message); run = null; Show("failed"); }));
            }
        });
        StartPolling(false);
    }
    void RemoveCancelled() {
        try {
            var current = Installed.Find(allUsers);
            new SetupTarget { AllUsers = allUsers, Folder = folder }.Verify(current);
            if (!cancelState.CanUndo(run,installed) || !SetupVersion.Same(current.Version,Version))
                throw new SetupProblem("failTarget");
            var undo = new BackendRun(BackendRun.NewFolder());
            undo.Start(current.Uninstaller,undo.UninstallArguments(),true);
            run = undo;
            var wait = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(150) };
            wait.Tick += delegate {
                undo.Poll();
                if (!undo.Finished) return;
                wait.Stop();
                if (undo.ExitCode == 0 && undo.Locked().Count == 0 && Installed.Find(allUsers) == null &&
                        !File.Exists(current.Uninstaller)) {
                    ExitStatus = 2;
                    Show("cancelled");
                } else {
                    ExitStatus = 1;
                    failure = T("uninstallFailed",undo.ExitCode == 0 ? 1 : undo.ExitCode.Value);
                    Show("failed");
                }
            };
            wait.Start();
        } catch (Exception ex) {
            if (ex is OutOfMemoryException) throw;
            ExitStatus = 1;
            failure = T("failTarget");
            Show("failed");
        }
    }
    void StartPolling(bool uninstalling) {
        poll = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(100) };
        poll.Tick += delegate {
            if (run == null) { poll.Stop(); return; }
            run.Poll();
            UpdateProgress(uninstalling);
            if (!run.Finished) return;
            poll.Stop();
            run.DropInstaller();
            try { Finish(uninstalling); }
            finally { ReleaseProfile(); }
        };
        poll.Start();
    }
    void Finish(bool uninstalling) {
        int code = run.ExitCode.Value;
        ExitStatus = code;
        if (uninstalling) {
            if (code == 0) {
                if (!Capturing) installed.Forget();
                if (removeData && !Capturing) RemoveProfile(); else Show("uninstalled");
            }
            else { failure = T("uninstallFailed",code); Show("failed"); }
            return;
        }
        if (code == 0) {
            Installed actual;
            try {
                var choice = new SetupTarget { AllUsers = allUsers, Folder = folder };
                actual = Installed.Find(allUsers);
                choice.Verify(actual);
            }
            catch (Exception ex) {
                if (ex is OutOfMemoryException) throw;
                if (backup != null && backup.Rollback()) backup = null;
                ExitStatus = 1;
                SetupPlaces.Refusal(ex is SetupProblem ? "failPayload" : ex.GetType().Name);
                var problem = ex as SetupProblem;
                failure = problem != null && (problem.Message == "failTarget" || problem.Message == "failInUse") ? T(problem.Message) : T("failError",1);
                Show("failed");
                return;
            }
            if (backup != null) { backup.Discard(); backup = null; }
            try { profile.Retire(actual,Version); }
            catch (Exception ex) {
                if (ex is OutOfMemoryException) throw;
                ExitStatus = 1;
                SetupPlaces.Refusal(ex is SetupProblem ? "failPayload" : ex.GetType().Name);
                var problem = ex as SetupProblem;
                failure = problem != null && (problem.Message == "failTarget" || problem.Message == "failInUse") ? T(problem.Message) : T("failError",1);
                Show("failed");
                return;
            }
            if (cancelState.CanUndo(run,installed)) { RemoveCancelled(); return; }
            Show("done");
            return;
        }
        if (code == 2 || (code == 7 && run.Phase == "cancelled")) {
            if (backup != null) { backup.Discard(); backup = null; }
            Show("cancelled"); return;
        }
        if (backup != null && backup.Rollback()) backup = null;
        SetupPlaces.Refusal("backend " + code);
        if (code == 5) { string who = run.LockedBy(); failure = who != null ? T("failLocked",who) : T("failInUse"); }
        else if (code == 7 || code == 8) failure = T("failStop",code);
        else failure = T("failError",code);
        Show("failed");
    }
    double Target(string phase,long done,long total,bool uninstalling) {
        double part = total > 0 ? Math.Min(1.0,(double)done / total) : 0;
        if (uninstalling) return phase == "done" ? 100 : 4 + 94 * part;
        switch (phase) {
            case "copy": return 5 + 89 * part;
            case "finish": return 95;
            case "done": return 100;
            default: return 2 + 3 * part;
        }
    }
    TextBlock percentText, detailText;
    Gauge gauge;
    StackPanel stepsPanel;
    string shownPhase;
    SetupMark progressMark;
    void Progress(StackPanel content,StackPanel buttons) {
        bool uninstalling = uninstall;
        content.Children.Add(Heading(T(uninstalling ? "uninstalling" : installed != null ? "updatingTitle" : "progressTitle")));
        var box = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        var top = new DockPanel();
        percentText = new TextBlock { FontFamily = SetupType.Text, FontWeight = FontWeights.SemiBold, FontSize = Pt("heroTitle"), Foreground = P("AccentText"),
            VerticalAlignment = VerticalAlignment.Bottom, Margin = new Thickness(12,0,0,-6) };
        TextOptions.SetTextFormattingMode(percentText,TextFormattingMode.Ideal);
        Typography.SetNumeralAlignment(percentText,FontNumeralAlignment.Tabular);
        DockPanel.SetDock(percentText,Dock.Right); top.Children.Add(percentText);
        detailText = Text("",Pt("body"),P("Muted")); detailText.VerticalAlignment = VerticalAlignment.Bottom;
        top.Children.Add(detailText);
        box.Children.Add(top);
        gauge = new Gauge { Height = 4, Margin = new Thickness(0,16,0,0), Fraction = shownPercent / 100 };
        gauge.Paint(look);
        box.Children.Add(gauge);
        stepsPanel = new StackPanel { Margin = new Thickness(0,16,0,0) };
        box.Children.Add(stepsPanel);
        progressMark = new SetupMark(128,true,dark ? 0.2 : 0.26,P("Copper"));
        progressMark.View.Margin = new Thickness(0,0,24,0);
        progressMark.View.VerticalAlignment = VerticalAlignment.Center;
        var row = new DockPanel { Margin = new Thickness(0,16,0,16) };
        DockPanel.SetDock(progressMark.View,Dock.Left); row.Children.Add(progressMark.View);
        row.Children.Add(box);
        Card(content).Children.Add(row);
        shownPhase = null;
        if (!uninstalling) {
            if (cancelState.Open) {
                bool upgrade = installed != null;
                var ask = Text(T(upgrade ? "confirmCancelUpdate" : "confirmCancel"),Pt("body"),P("Ink"));
                ask.Margin = new Thickness(0,16,0,0);
                content.Children.Add(ask);
                AddButton(buttons,Btn(T("keepGoing"),delegate { cancelState.Open = false; Show("progress",false); }));
                AddButton(buttons,Btn(T(upgrade ? "cancelUpdate" : "cancelInstall"),delegate {
                    cancelState.Confirm(run,installed);
                    Show("progress",false);
                },"DangerStyle","x"));
            } else {
                string current = Capturing ? SamplePhase : run != null ? run.Phase : "prepare";
                if (installed != null && !cancelState.Requested && current != "prepare")
                    footNote = Status(T("updateNoPowerOff"),"Amber",Pt("detail"),600);
                var cancel = Btn(cancelState.Requested ? T("cancelling") : T(installed != null ? "cancelUpdate" : "cancelInstall"),AskCancel);
                cancel.IsEnabled = !cancelState.Requested && CanCancel;
                cancelButton = cancel;
                AddButton(buttons,cancel);
            }
        }
        UpdateProgress(uninstalling);
    }
    Button cancelButton;
    bool CanCancel { get { return Capturing ? SamplePhase == "prepare" : cancelState.Allowed(run,installed); } }
    void AskCancel() {
        if (uninstall || run == null || run.Finished || cancelState.Requested || !CanCancel) return;
        cancelState.Open = true; Show("progress",false);
    }
    void UpdateProgress(bool uninstalling) {
        if (!uninstalling && !Capturing && cancelState.Open) {
            cancelState.Refresh(run,installed);
            if (!cancelState.Open && run != null && !run.Finished) { Show("progress",false); return; }
        }
        if (percentText == null) return;
        string phase = Capturing ? SamplePhase : run != null ? run.Phase : "prepare";
        long done = Capturing ? SampleDone : run != null ? run.Done : 0, total = Capturing ? SampleTotal : run != null ? run.Total : 0;
        double target = Target(phase,done,total,uninstalling);
        shownPercent = Capturing ? target : Math.Max(shownPercent,shownPercent + (target - shownPercent) * 0.25);
        if (Capturing || target - shownPercent < 0.3) shownPercent = Math.Max(shownPercent,target);
        percentText.Text = T("percent",(int)Math.Floor(shownPercent));
        if (gauge != null) gauge.Fraction = shownPercent / 100;
        if (progressMark != null) progressMark.Fill(shownPercent / 100);
        if (uninstalling) detailText.Text = removing ? T("removeDataStep") : total > 0 ? T("uninstallDetail",done.ToString("N0",text.Culture),total.ToString("N0",text.Culture)) : T("uninstallStep");
        else if (phase == "copy" && total > 0) detailText.Text = T("copyDetail",done.ToString("N0",text.Culture),total.ToString("N0",text.Culture));
        else if (phase == "finish" || phase == "done") detailText.Text = T("stepFinish");
        else detailText.Text = T("stepPrepare");
        if (cancelButton != null && !cancelState.Requested) cancelButton.IsEnabled = CanCancel;
        if (phase == shownPhase) return;
        shownPhase = phase;
        stepsPanel.Children.Clear();
        var steps = uninstalling ? new[]{"uninstall","done"} : new[]{"prepare","copy","finish"};
        int at = Array.IndexOf(steps,phase == "done" && !uninstalling ? "finish" : phase);
        if (phase == "done") at = steps.Length;
        for (int i = 0; i < steps.Length; i++) {
            if (uninstalling && steps[i] == "done") continue;
            var row = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0,0,0,8) };
            row.Children.Add(StepMark(i < at ? -1 : i == at ? 0 : 1,i + 1));
            var name = Text(T("step_" + steps[i]),Pt("body"),i <= at ? P("Ink") : P("Muted"),i == at ? 600 : 400);
            name.Margin = new Thickness(12,0,0,0);
            row.Children.Add(name);
            stepsPanel.Children.Add(row);
        }
    }
    void KeepLanguage() { if (!Capturing) InterfaceLanguages.KeepPicked(Installed.ProfileHome,text.Code,SetupText.FromSystem()); }
    void Done(StackPanel content,StackPanel buttons) {
        var head = new StackPanel { Orientation = Orientation.Horizontal };
        var mark = new SetupMark(56,false,0.22,P("Copper"));
        mark.View.Margin = new Thickness(0,0,16,0);
        head.Children.Add(mark.View);
        if (Capturing) mark.Pose(1,null); else mark.Celebrate();
        head.Children.Add(Heading(T("doneTitle")));
        content.Children.Add(head);
        var choices = Card(content);
        foreach (var pair in new[]{ new KeyValuePair<string,bool>("desktopShortcut",true), new KeyValuePair<string,bool>("startMenu",false) }) {
            bool isDesktop = pair.Value;
            var sw = new CheckBox { Style = S("Switch"), IsChecked = isDesktop ? desktop : startMenu };
            AutomationProperties.SetName(sw,T(pair.Key));
            sw.Checked += delegate { if (isDesktop) desktop = true; else startMenu = true; };
            sw.Unchecked += delegate { if (isDesktop) desktop = false; else startMenu = false; };
            Row(choices,T(pair.Key),null,sw);
        }
        var where = Mixed("installedIn",Pt("detail"),P("Muted"),SetupPlaces.Shown(folder)); where.Margin = new Thickness(0,16,0,0); content.Children.Add(where);
        if (SetupPlaces.TestMode) {
            var note = Text(T("testNoLaunch"),Pt("detail"),P("Amber")); note.Margin = new Thickness(0,8,0,0); content.Children.Add(note);
            var close = Main(T("close"),null,"check",delegate { ApplyShortcuts(); Close(); });
            AddButton(buttons,close);
            if (!Capturing) Dispatcher.BeginInvoke(new Action(delegate { close.Focus(); }),DispatcherPriority.Input);
            return;
        }
        AddButton(buttons,Btn(T("close"),delegate { ApplyShortcuts(); Close(); }));
        var launch = Main(T("launch"),ProductNames.Product + " " + Version,"play",delegate {
            try { Installed.RequireIdleProfile(); }
            catch (SetupProblem problem) {
                GlassDialog.Show(this,dark,GlassDialog.Tone.Info,GlassDialog.Words.Of(T(problem.Message),T("ok")));
                return;
            }
            ApplyShortcuts();
            Process.Start(new ProcessStartInfo(System.IO.Path.Combine(folder,ProductNames.Launcher)) { UseShellExecute = true, WorkingDirectory = folder });
            Close();
        });
        AddButton(buttons,launch);
        if (!Capturing) Dispatcher.BeginInvoke(new Action(delegate { launch.Focus(); }),DispatcherPriority.Input);
    }
    void Failed(StackPanel content,StackPanel buttons) {
        content.Children.Add(Heading(T(uninstall ? "uninstallFailedTitle" : "failedTitle")));
        var why = Text(failure ?? "",Pt("body"),P("Ink")); why.Margin = new Thickness(0,16,0,0); content.Children.Add(why);
        var tail = run != null ? run.LogTail(8).ToList() : (Capturing ? new List<string>{ "2026-12-06 14:02:11.410   RestartManager found an application using one of our files: Indica", "2026-12-06 14:02:11.412   Can use RestartManager to avoid reboot? No (0: Not shut down)", "2026-12-06 14:02:11.420   Setup cannot continue." } : new List<string>());
        if (tail.Count > 0) {
            var details = new DockPanel { Margin = new Thickness(0,16,0,0) };
            var copy = Btn(T("copy"),delegate { Clipboard.SetText(String.Join("\r\n",tail)); },"ButtonSmall","copy");
            copy.Visibility = detailsOpen ? Visibility.Visible : Visibility.Collapsed;
            DockPanel.SetDock(copy,Dock.Right); details.Children.Add(copy);
            var toggle = Btn(T("details"),delegate { detailsOpen = !detailsOpen; Show("failed",false); },"ButtonSmall",detailsOpen ? "chevron-up" : "chevron-down");
            toggle.HorizontalAlignment = HorizontalAlignment.Left; details.Children.Add(toggle);
            content.Children.Add(details);
            if (detailsOpen) {
                var box = new TextBox { Style = S("FieldStyle"), Text = String.Join("\n",tail), MaxHeight = 170, Margin = new Thickness(0,8,0,0) };
                content.Children.Add(box);
            }
        }
        if (run != null && File.Exists(run.LogFile))
            AddButton(buttons,Btn(T("openLog"),delegate { Process.Start(new ProcessStartInfo(run.LogFile) { UseShellExecute = true }); },"Button","file-text"));
        AddButton(buttons,Btn(T("close"),delegate { Close(); }));
        if (!uninstall) AddButton(buttons,Main(T("retry"),ProductNames.Product + " " + Version,"refresh-cw",delegate { ResetAttempt(); Show("welcome"); }));
    }
    void Cancelled(StackPanel content,StackPanel buttons) {
        content.Children.Add(Heading(T(installed != null ? "cancelledUpdate" : "cancelledTitle")));
        var l = Text(T(installed != null ? "keptVersion" : "cancelledLine"),Pt("body"),P("Muted")); l.Margin = new Thickness(0,16,0,0); content.Children.Add(l);
        AddButton(buttons,Btn(T("close"),delegate { Close(); }));
        AddButton(buttons,Main(T("retry"),ProductNames.Product + " " + Version,"refresh-cw",delegate { ResetAttempt(); Show("welcome"); }));
    }

    void UninstallConfirm(StackPanel content,StackPanel buttons) {
        content.Children.Add(Heading(T("uninstallTitle")));
        var l = Mixed("uninstallLine",Pt("body"),P("Muted"),installed.Version,SetupPlaces.Shown(installed.Location));
        l.Margin = new Thickness(0,8,0,0); content.Children.Add(l);
        if (!Capturing) removalRefused = SetupPlaces.RemovalRefused;
        if (removalRefused != null) removeData = false;
        var check = new CheckBox { Style = S("Switch"), IsChecked = removeData, IsEnabled = removalRefused == null && !weighing };
        AutomationProperties.SetName(check,T("removeData"));
        AutomationProperties.SetHelpText(check,T(removalRefused ?? "removeDataHint"));
        check.Checked += delegate { removeData = true; }; check.Unchecked += delegate { removeData = false; };
        Row(Card(content),T("removeData"),removalRefused == null ? Hint(T("removeDataHint")) : Status(T(removalRefused),"Amber",Pt("detail")),check);
        if (weighing) footNote = Text(T("removeDataSize"),Pt("detail"),P("Muted"));
        AddButton(buttons,Btn(T("cancel"),delegate { Close(); }));
        var start = Btn(T("uninstall"),delegate { if (removeData) AskRemoval(); else StartUninstall(); },"DangerStyle","trash");
        start.IsEnabled = !weighing;
        AddButton(buttons,start);
    }
    void AskRemoval() {
        var running = installed.Running();
        foreach (var p in running) p.Dispose();
        weighing = true;
        Show("uninstall",false);
        Task.Run(delegate {
            var found = SetupPlaces.LookAtProfile(running.Count > 0);
            Dispatcher.BeginInvoke(new Action(delegate { Guard(delegate { AskRemoval(found); }); }));
        });
    }
    void AskRemoval(ProfileRemoval found) {
        weighing = false;
        if (!IsLoaded) return;
        Show("uninstall",false);
        if (!removeData) return;
        if (found.Held) GlassDialog.Show(this,dark,GlassDialog.Tone.Info,GlassDialog.Words.Of(T("removeDataHeld"),T("ok")));
        else if (found.Nothing || GlassDialog.Show(this,dark,GlassDialog.Tone.Question,RemovalWords(text,found))) StartUninstall();
    }
    internal static GlassDialog.Words RemovalWords(SetupText text,ProfileRemoval found) {
        var lines = new List<string>{ text.T("removeDataAsk") };
        if (found.Bytes > 0) lines.Add(text.T("removeDataBin",found.Saves.ToString("N0",text.Culture),SetupPlaces.Size(found.Bytes,text.Culture)));
        if (found.CacheBytes > 0) lines.Add(text.T("removeDataCache",SetupPlaces.Size(found.CacheBytes,text.Culture)));
        lines.AddRange(found.Left.Take(4).Select(kept => text.T("removeDataStays",SetupPlaces.Shown(kept.Path))));
        if (found.Left.Count > 4) lines.Add("…");
        var words = GlassDialog.Words.Of(String.Join("\n",lines),text.T("removeDataYes"),text.T("cancel"));
        words.SafeDefault = words.Danger = true;
        return words;
    }
    void RemoveProfile() {
        removing = true;
        UpdateProgress(true);
        Task.Run(delegate {
            var done = SetupPlaces.RemoveProfile();
            Dispatcher.BeginInvoke(new Action(delegate {
                removing = false;
                removal = done;
                Show("uninstalled");
            }));
        });
    }
    void StillRunning(StackPanel content,StackPanel buttons) {
        content.Children.Add(Heading(T("runningTitle")));
        var l = Text(T("runningLine"),Pt("body"),P("Muted")); l.Margin = new Thickness(0,16,0,0); content.Children.Add(l);
        AddButton(buttons,Btn(T("cancel"),delegate { Close(); }));
        AddButton(buttons,Btn(T("closeAndUninstall"),delegate {
            var running = Capturing ? new List<Process>() : installed.Running();
            if (!Installed.Close(running)) { failure = T("failInUse"); Show("failed"); return; }
            StartUninstall();
        },"DangerStyle","trash"));
    }
    void StartUninstall() {
        if (!Capturing) {
            var running = installed.Running();
            bool open = running.Count > 0;
            foreach (var p in running) p.Dispose();
            if (open && page != "running") { Show("running"); return; }
        }
        run = new BackendRun(BackendRun.NewFolder());
        Show("progress");
        if (Capturing) { run.Start(installed.Uninstaller,run.UninstallArguments(),true); StartPolling(true); return; }
        var current = run; var target = installed;
        Task.Run(delegate {
            try {
                DriverCacheGiveBack.Run(target,true);
                current.Start(target.Uninstaller,current.UninstallArguments(),true);
            } catch (Exception ex) {
                var p = ex as SetupProblem;
                SetupPlaces.Refusal(p == null ? ex.GetType().Name : p.Message);
                Dispatcher.BeginInvoke(new Action(delegate { failure = p != null ? T(p.Message,p.Args) : T("failStart",ex.Message); run = null; Show("failed"); }));
            }
        });
        StartPolling(true);
    }
    void Uninstalled(StackPanel content,StackPanel buttons) {
        content.Children.Add(Heading(T("uninstalledTitle")));
        string outcome = removal == null ? "uninstalledKept" : removal.Outcome;
        if (outcome != null) { var l = Text(T(outcome),Pt("body"),P("Muted")); l.Margin = new Thickness(0,16,0,0); content.Children.Add(l); }
        if (removal != null)
            foreach (var kept in removal.Left.GroupBy(k => k.Reason)) Paths(content,T("left" + kept.Key),kept.Select(k => k.Path).ToList());
        var locked = Capturing ? SampleLocked : run == null ? new List<string>() : run.Locked();
        if (locked.Count > 0) Paths(content,T("lockedAtRestart"),locked);
        AddButton(buttons,Main(T("close"),null,"check",delegate { Close(); }));
    }
    void Paths(StackPanel content,string title,List<string> paths) {
        var files = new StackPanel { Margin = new Thickness(16,0,0,0) };
        foreach (var path in paths.Take(6)) { var f = Readout(SetupPlaces.Shown(path)); f.Margin = new Thickness(0,8,0,0); files.Children.Add(f); }
        if (paths.Count > 6) { var more = Text("…",Pt("detail"),P("Muted")); more.Margin = new Thickness(0,4,0,0); files.Children.Add(more); }
        Row(Card(content),null,Status(title,"Amber",Pt("label"),600),null,files);
    }
    List<string> SampleLocked = new List<string>();
    void NotInstalled(StackPanel content,StackPanel buttons) {
        content.Children.Add(Heading(T("notInstalled")));
        AddButton(buttons,Main(T("close"),null,"check",delegate { Close(); }));
    }

    internal void Preset(string dir,bool everyone) {
        if (installed != null) return;
        if (everyone) allUsers = true;
        if (!String.IsNullOrWhiteSpace(dir) && System.IO.Path.IsPathRooted(dir)) folder = dir.TrimEnd('\\');
        else if (everyone) folder = SetupPlaces.DefaultFolder(true);
        Show(page,false);
    }
}
}
