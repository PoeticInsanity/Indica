// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;

namespace Coroq {
internal sealed partial class Shell {
    internal const string RowTag = "row", KickerTag = "kicker";
    Border Separator() { return new Border { Height = 1, Background = P("Edge"), Margin = new Thickness(0,2,0,2) }; }
    static bool AfterKicker(Panel card) {
        var last = card.Children.Count == 0 ? null : card.Children[card.Children.Count - 1] as FrameworkElement;
        return last != null && (last.Tag as string) == KickerTag;
    }

    void ConsoleCard(Panel panel) {
        var card = Card(panel,T("consoleMemory"),null);
        Row(card,T("consoleNewGames"),null,Segmented(T("consoleNewGames"),new[]{T("seriesX"),T("seriesS")},prefs.console == "series-s" ? 1 : 0,
            i => { prefs.console = GameEntry.Consoles[i]; StreamLog(Tuning.RaiseToFloor(prefs)); Persist(); UpdateStatus(); RefreshSection(); }));
    }

    List<AudioOutput> audioOutputs;
    List<AudioOutput> Outputs() { return audioOutputs ?? (audioOutputs = demo ? AudioOutputs.Sample() : AudioOutputs.Read()); }

    void SaveAudio(GraphicsSettings g) {
        if (demo) return;
        try { g.Save(SettingsHome,"launcher"); } finally { SharedWritten(); }
    }
    static Style volumeStyle;
    static Style VolumeStyle() {
        return volumeStyle ?? (volumeStyle = (Style)System.Windows.Markup.XamlReader.Parse(Theme.Xaml(
            "<Style xmlns='http://schemas.microsoft.com/winfx/2006/xaml/presentation' xmlns:x='http://schemas.microsoft.com/winfx/2006/xaml' xmlns:k='clr-namespace:Coroq;assembly=@ASSEMBLY@' TargetType='Slider'>" +
            "<Setter Property='FocusVisualStyle' Value='{x:Null}'/><Setter Property='Template'><Setter.Value><ControlTemplate TargetType='Slider'>" +
            "<Grid Height='24' Background='Transparent'>" +
            "<k:Plate Height='{{shape.slider.track}}' Role='bar' Fill='{DynamicResource Field}' Stroke='{DynamicResource Edge}' StrokeThickness='1' VerticalAlignment='Center'/>" +
            "<Track x:Name='PART_Track'>" +
            "<Track.DecreaseRepeatButton><RepeatButton Command='Slider.DecreaseLarge' Focusable='False'><RepeatButton.Template><ControlTemplate TargetType='RepeatButton'>" +
            "<k:Plate Height='{{shape.slider.track}}' Role='bar' Fill='{DynamicResource AccentLine}' VerticalAlignment='Center'/></ControlTemplate></RepeatButton.Template></RepeatButton></Track.DecreaseRepeatButton>" +
            "<Track.IncreaseRepeatButton><RepeatButton Command='Slider.IncreaseLarge' Focusable='False'><RepeatButton.Template><ControlTemplate TargetType='RepeatButton'>" +
            "<Border Background='Transparent'/></ControlTemplate></RepeatButton.Template></RepeatButton></Track.IncreaseRepeatButton>" +
            "<Track.Thumb><Thumb Width='{{shape.slider.knob}}' Height='{{shape.slider.knob}}'><Thumb.Template><ControlTemplate TargetType='Thumb'>" +
            "<k:Plate x:Name='Knob' Role='knob' Fill='{DynamicResource Accent}' Stroke='{DynamicResource Surface}' StrokeThickness='2'/>" +
            "</ControlTemplate></Thumb.Template></Thumb></Track.Thumb></Track></Grid>" +
            "<ControlTemplate.Triggers><Trigger Property='IsEnabled' Value='False'><Setter Property='Opacity' Value='0.45'/></Trigger>" +
            "<Trigger Property='IsKeyboardFocused' Value='True'><Setter Property='Effect'><Setter.Value><DropShadowEffect Color='{{color.dark.focus}}' BlurRadius='8' ShadowDepth='0' Opacity='0.6'/></Setter.Value></Setter></Trigger>" +
            "</ControlTemplate.Triggers></ControlTemplate></Setter.Value></Setter></Style>",
            System.Reflection.Assembly.GetExecutingAssembly().GetName().Name)));
    }

    bool windowsSaid;
    void CheckWindows() {
        int build;
        if (demo || windowsSaid || hardware == null || !Int32.TryParse(hardware.Build,out build) || build >= Requirements.MinimumBuild) return;
        windowsSaid = true;
        Toast(T("windowsTooOldTitle"),T("adviceWindowsOld"),"error",null,true);
    }
    DateTime engineSaid = DateTime.MinValue, endingSaid = DateTime.MinValue;
    bool EngineBusy(Action then = null,bool quiet = false) {
        if (!demo && Product.TestHeadless) return true;
        if (demo) return false;
        var state = EngineRunningProbe != null ? (EngineRunningProbe() ? EngineState.Live : EngineState.None) : Product.Engines();
        if (state == EngineState.Ending && then != null && !endingOver) {
            if (!quiet && DateTime.UtcNow - endingSaid > TimeSpan.FromSeconds(5)) { endingSaid = DateTime.UtcNow; Toast(T("engineEnding"),T("engineEndingBody"),"info"); }
            AfterEnding(then);
            return true;
        }
        if (state != EngineState.Live) return false;
        if (quiet) {
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"An engine is running on this PC" + Product.LiveEngines() + ": the preparation after the session waits for it to end");
            WaitForEngines(then);
            return true;
        }
        if (DateTime.UtcNow - engineSaid > TimeSpan.FromSeconds(5)) { engineSaid = DateTime.UtcNow; Toast(T("engineRunningTitle"),T("engineRunning"),"error",null,true); }
        return true;
    }
    DispatcherTimer engineWait;
    Action afterEngines;
    void WaitForEngines(Action then) {
        if (then == null) return;
        afterEngines = then;
        if (engineWait != null) return;
        var since = DateTime.UtcNow;
        engineWait = new DispatcherTimer(DispatcherPriority.Background) { Interval = AfterSession.Every };
        engineWait.Tick += delegate {
            var next = AfterSession.Next(Product.Engines(),playing,DateTime.UtcNow - since);
            if (next == AfterSession.Step.Wait) return;
            engineWait.Stop(); engineWait = null;
            var run = afterEngines; afterEngines = null;
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"The preparation after the session: " + (next == AfterSession.Step.Run
                ? "no engine running any more after " + (int)(DateTime.UtcNow - since).TotalSeconds + " s, it starts"
                : next == AfterSession.Step.Played ? "a game started meanwhile, its end starts it" : "an engine still running after " + (int)AfterSession.Longest.TotalHours + " h, not waited for any longer"));
            if (next == AfterSession.Step.Run) Guard(run);
        };
        engineWait.Start();
    }
    static readonly TimeSpan EndingLimit = TimeSpan.FromSeconds(30);
    DispatcherTimer endingWait;
    Action afterEnding;
    bool endingOver;
    void AfterEnding(Action then) {
        afterEnding = then;
        if (endingWait != null) return;
        var since = DateTime.UtcNow;
        endingWait = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(250) };
        endingWait.Tick += delegate {
            bool late = DateTime.UtcNow - since > EndingLimit;
            if (!late && Product.Engines() == EngineState.Ending) return;
            endingWait.Stop(); endingWait = null;
            var next = afterEnding; afterEnding = null;
            if (late && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"An engine still ending after " + (int)EndingLimit.TotalSeconds + " s: not waited for any longer");
            endingOver = late;
            try { Guard(next); } finally { endingOver = false; }
        };
        endingWait.Start();
    }
    bool WindowsRefused(bool say) {
        if (!Requirements.WindowsTooOld(Requirements.WindowsBuildNow())) return false;
        if (say || !windowsSaid) { windowsSaid = true; Toast(T("windowsRequired"),T("adviceWindowsOld"),"error",null,true); }
        return true;
    }

    Dictionary<string,object> demoCapabilities;
    FrameGen Offered(bool fsr,GraphicsSettings g) {
        var caps = EngineCapabilities();
        if (!AdapterSettings.Enabled) HeedEngineCard();
        bool mfgOn = MfgUnlocker.Effective(g,Environment.GetEnvironmentVariable(MfgUnlocker.Env));
        bool mfgPackaged = demo || MfgUnlocker.Packaged(Engine.Folder);
        bool routeOn = DlssFgRtx2030.On(g);
        string xefgVariable = Environment.GetEnvironmentVariable(XefgMfg.Env);
        bool xess = demo || Engine.HasXess(Engine.Folder);
        if (!demo || demoCapabilities != null) {
            var engine = FrameGen.From(caps);
            if (engine != null) {
                if (!engine.HagsReason.HasValue) { var os = EngineOs.From(caps); engine.DlssNeedsHags = os != null && os.DlssNeedsHags; }
                var family = AdapterSettings.Family(SettingsGpu,fsr,null,engine.RuntimeMost);
                foreach (string name in FrameGen.Generators) {
                    if (engine.Available[name] || engine.EngineReason.ContainsKey(name) || (name == "dlss" && engine.HagsReason == true)) continue;
                    engine.Available[name] = family.Available[name];
                    foreach (var c in family.Accepts[name]) engine.Accepts[name].Add(c);
                    if (name == "dlss") foreach (var c in family.AfterGame) engine.AfterGame.Add(c);
                }
                if (engine.RtxSeries == 0) engine.RtxSeries = family.RtxSeries;
                if (!engine.Intel.HasValue) engine.Intel = family.Intel;
                engine.MfgNext(mfgOn,mfgPackaged);
                RouteNextOf(engine,routeOn,fsr);
                engine.XessNext(xess);
                engine.XefgNext(xefgVariable);
                if (AdapterSettings.Enabled) AdapterSettings.Restrict(engine,SettingsGpu,demo || Engine.HasDlss(Engine.Folder));
                return engine;
            }
        }
        var t = Tuned;
        var gpu = SettingsGpu;
        var f = AdapterSettings.Family(gpu,fsr,t == null ? null : t.Tier);
        int build = demo ? 0 : Requirements.WindowsBuildNow();
        f.DlssNeedsHags = build > 0 && Requirements.HagsSetting(build) == false;
        f.MfgNext(mfgOn,mfgPackaged);
        RouteNextOf(f,routeOn,fsr);
        f.XessNext(xess);
        f.XefgNext(xefgVariable);
        if (AdapterSettings.Enabled) AdapterSettings.Restrict(f,gpu,demo || Engine.HasDlss(Engine.Folder));
        return f;
    }
    void RouteNextOf(FrameGen f,bool routeOn,bool fsr) {
        bool thirdParty = DlssFgRtx2030.ThirdParty(f.Route,demo ? null : Engine.Folder);
        f.RouteNext(routeOn,fsr,thirdParty,DlssFgRtx2030.OfferEarly,DlssFgRtx2030.Bound(Environment.GetEnvironmentVariable(DlssFgRtx2030.MfgVariable)));
    }
    string GeneratorName(string choice,string asked) {
        string c = choice == null || choice == "off" ? "2x" : choice;
        var f = Offered(demo || Engine.HasFsr(Engine.Folder),demo ? demoGraphics ?? GraphicsSettings.Defaults() : GraphicsSettings.Load(SettingsHome));
        string word = FrameGen.Asked.Contains(asked) ? asked : null;
        if (word == null && !demo) {
            var caps = EngineCapabilities();
            string said = (caps.Get("frame_generation") as Dictionary<string,object>).Get("engine_choice") as string;
            if (f.EngineChoiceHolds(c,said)) word = said;
        }
        return GameMenu.Choice(word ?? f.Generator(c,null),"en");
    }
    static readonly string[] BaseWarnings = {"fgLowBase","fgLowBaseVram","fgWarnBase30","fgWarnBase40","fgWarnMemory"};
    static string RouteFallbackKey(string cause) { return cause == "entering_world" ? "dlssFg2030FallbackEntering" : "dlssFg2030FallbackBefore"; }
    void RouteReactivate(GameEntry game) {
        if (demo) { if (demoGraphics != null) DlssFgRtx2030.Set(demoGraphics,true); if (game != null) game.routeFallback = null; return; }
        string where = game != null ? TitleHome(game) : SettingsHome;
        try { DlssFgRtx2030.Reactivate(where,game); } finally { SharedWritten(); }
        Persist();
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"DLSS frame generation on an RTX 20 or 30 turned on again by the player for the next session");
    }
    bool RouteOffered(FrameGen f) {
        if (AdapterSettings.Enabled && (!NvidiaCard() || (!demo && !Engine.HasDlss(Engine.Folder)))) return false;
        return DlssFgRtx2030.Card(f.Tier,f.RtxSeries);
    }
    static string MfgFallbackKey(string cause) { return cause == "entering_world" ? "mfgFallbackEntering" : "mfgFallbackBefore"; }
    string MfgStatusText(string[] s) {
        if (s == null) return null;
        if (s[0] == "mfgLoaded" || s[0] == "mfgLoadedForced") {
            string most = s.Length > 2 ? s[2] : null;
            return T(s[0],"×" + (most != null && Regex.IsMatch(most,@"^[2-8]x$") ? most.TrimEnd('x') : "6"));
        }
        if (s[0] == "mfgNotLoaded") {
            string why = s[1] != null ? T(s[1]) : null, engine = s.Length > 2 ? s[2] : null;
            return T("mfgNotLoaded",why != null && engine != null ? why + " (" + engine + ")" : why ?? engine ?? "");
        }
        if (s[0] == "mfgRtx2030Route") return T(s[0],M(DlssFgRtx2030.MenuKey));
        return T(s[0]);
    }
    void MfgReactivate(GameEntry game) {
        if (demo) { if (demoGraphics != null) MfgUnlocker.Set(demoGraphics,true); if (game != null) game.mfgFallback = null; return; }
        string where = game != null ? TitleHome(game) : SettingsHome;
        try { MfgUnlocker.Reactivate(where,game,Environment.GetEnvironmentVariable(MfgUnlocker.Env)); } finally { SharedWritten(); }
        Persist();
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"MFG Unlocker turned on by the player for the next session");
    }
    void MfgConfigWritten(GraphicsSettings g) {
        if (demo) return;
        try { MfgUnlocker.WriteConfig(SettingsHome,g,Environment.GetEnvironmentVariable(MfgUnlocker.Env)); }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
    }
    UIElement LockedSegments(string name,string[] labels,int selected,string[] reasons,Action<int> changed,bool enabled,bool respectAvailability = false) {
        if (respectAvailability && AdapterSettings.Enabled)
            selected = AdapterSettings.AvailablePick(selected,reasons);
        return Segmented(name,labels,selected,changed,enabled,off:reasons);
    }

    void ClearLogsRow(Panel card) {
        long size = demo ? 18874368L : LogFiles.Size(home);
        var clear = Btn(T("clearLogs"),delegate {
            if (demo || working) return;
            Ask(T("clearLogs"),T("confirmClearLogs"),T("clearLogs"),delegate {
                int removed = 0;
                Work(() => Task.Run(delegate { removed = LogFiles.Clear(home); }),null,null,delegate { Toast(T("logsCleared",removed),null,"success"); });
            },true);
        },"DangerStyle",GlyphOf(0xE74D));
        WhilePlaying(clear);
        Row(card,T("clearLogs"),T("clearLogsHint",Size(size)),clear);
    }
    internal static string HdrBlackNits(int units) { return (units / 10000.0).ToString("0.####",CultureInfo.InvariantCulture); }

    void ShadersCard(Panel panel) {
        var prep = Card(panel,T("warmup"),null);
        Row(prep,T("preload"),T("preloadHint"),Switch(T("preload"),prefs.preload && Product.PreloadAllowed,Product.PreloadAllowed,
            on => { prefs.preload = on; Persist(); }));
        int processors = Environment.ProcessorCount;
        Row(prep,T("warmMode"),WarmModeHint(processors),WarmModeChoice());
        Row(prep,T("prepLevel"),T("prepLevelHint"),LevelChoice());
        if (demo || Precompile.Available) {
            var now = Btn(T("prepareNow"),delegate { PrepareAllShaders(); OpenShaders(null); },"Button",GlyphOf(0xE945));
            now.IsEnabled = prefs.library.Count > 0 && !working;
            WhilePlaying(now);
            Add(Actions(prep,6),now);
        }
        var card = Card(panel,T("shadersCache"),T("shadersCacheHint"));
        foreach (string console in GameEntry.Consoles) ConsoleCacheRow(card,console);
        if (NvidiaPc) DriverCacheRow(card);
        DefenderRow(card);
    }
    internal string WarmModeHint(int processors) {
        string hint = T(Precompile.CompleteCores ? "warmModeHintCores" : "warmModeHint",Precompile.Workers("gentle",processors),
            Precompile.Workers("quiet",processors));
        if (Precompile.QuietForced == "0") return hint;
        return hint + (hint.EndsWith("\u3002",StringComparison.Ordinal) ? "" : " ") + T("warmModeQuietHint");
    }
    async void ConsoleCacheRow(Panel card,string console) {
        string path = Engine.CacheFor(prefs.ActiveCache,console);
        var size = new Border { CornerRadius = Theme.Round("bar"), Width = 70, Height = 14, Background = Motion.Shimmer(pal), HorizontalAlignment = HorizontalAlignment.Left };
        var sizeHost = new Border { Child = size, Margin = new Thickness(0,6,0,0), MinHeight = 18 };
        var clear = Btn(T("clearConsoleCache"),delegate {
            if (demo || working) return;
            string what = T(console == "series-s" ? "cacheSeriesS" : "cacheSeriesX");
            Ask(what,T("confirmClearConsole",ConsoleName(console)),T("clearConsoleCache").TrimEnd('\u2026'),delegate {
                Work(() => Task.Run(delegate { Files.ClearConsoleCache(prefs.ActiveCache,console); }),T("busy"),delegate {
                    foreach (var g in prefs.library.Where(x => x.console == console)) { g.shaders = "never"; g.pipelines = 0; g.prepared = 0; }
                    Persist(); RefreshSection();
                });
            },true);
        },"DangerStyle",GlyphOf(0xE74D));
        WhilePlaying(clear);
        Row(card,T(console == "series-s" ? "cacheSeriesS" : "cacheSeriesX"),null,clear,sizeHost);
        Func<string> measure = () => Size(demo ? (console == "series-s" ? 1288490188L : 5905580032L) : Directory.Exists(path) ? Files.Size(path) : 0);
        try { sizeHost.Child = Text(demo || Motion.Still ? measure() : await Task.Run(measure),14,P("Ink"),600); }
        catch (Exception ex) { sizeHost.Child = Text(locale.Error(ex),13,P("Danger")); }
    }

    [StructLayout(LayoutKind.Sequential)] struct PadState { public uint Packet; public ushort Buttons; public byte LeftTrigger, RightTrigger; public short LX, LY, RX, RY; }
    [DllImport("xinput1_4.dll")] static extern int XInputGetState(int user,out PadState state);
    DispatcherTimer padTimer;
    ushort padHeld;
    DateTime padRepeat;
    void StartPad() {
        if (demo || padTimer != null) return;
        padTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(50) };
        padTimer.Tick += delegate { try { PollPad(); } catch (DllNotFoundException) { padTimer.Stop(); } catch (EntryPointNotFoundException) { padTimer.Stop(); } };
        padTimer.Start();
    }
    void PollPad() {
        if (!IsActive) { padHeld = 0; return; }
        ushort buttons = 0;
        for (int user = 0; user < 4; user++) {
            PadState s;
            if (XInputGetState(user,out s) != 0) continue;
            buttons |= s.Buttons;
            const short dead = 16000;
            if (s.LY > dead) buttons |= 0x0001; else if (s.LY < -dead) buttons |= 0x0002;
            if (s.LX < -dead) buttons |= 0x0004; else if (s.LX > dead) buttons |= 0x0008;
        }
        ushort pressed = (ushort)(buttons & ~padHeld);
        if ((buttons & 0x000F) != 0 && (buttons & 0x000F) == (padHeld & 0x000F) && DateTime.UtcNow >= padRepeat) { pressed |= (ushort)(buttons & 0x000F); padRepeat = DateTime.UtcNow.AddMilliseconds(120); }
        else if ((pressed & 0x000F) != 0) padRepeat = DateTime.UtcNow.AddMilliseconds(400);
        padHeld = buttons;
        if (pressed == 0) return;
        padLast = true; UpdateSearchHint();
        var focused = Keyboard.FocusedElement as UIElement;
        bool free = pageHeld == 0;
        if (!free && !TopLayer.Face.IsKeyboardFocusWithin && !DropdownOpen(focused)) { FocusIn(TopLayer); focused = Keyboard.FocusedElement as UIElement; }
        if ((pressed & 0x0020) != 0 && free && SearchablePage) { OpenSettingsSearch(true); return; }
        if ((pressed & 0x0001) != 0) Move(focused,FocusNavigationDirection.Up);
        if ((pressed & 0x0002) != 0) Move(focused,FocusNavigationDirection.Down);
        if ((pressed & 0x0004) != 0) Move(focused,FocusNavigationDirection.Left);
        if ((pressed & 0x0008) != 0) Move(focused,FocusNavigationDirection.Right);
        if ((pressed & 0x1000) != 0) Press(focused);
        if ((pressed & 0x2000) != 0) Back(focused);
        if ((pressed & 0x0100) != 0 && free) NextSection(-1);
        if ((pressed & 0x0200) != 0 && free) NextSection(1);
    }
    void Move(UIElement focused,FocusNavigationDirection direction) {
        if (SettingByPad(focused,direction)) return;
        var combo = focused as ComboBox;
        if (combo != null && combo.IsDropDownOpen) return;
        if (focused == null) { MoveFocus(new TraversalRequest(FocusNavigationDirection.First)); return; }
        if (focused.MoveFocus(new TraversalRequest(direction))) return;
        bool forward = direction == FocusNavigationDirection.Down || direction == FocusNavigationDirection.Right;
        focused.MoveFocus(new TraversalRequest(forward ? FocusNavigationDirection.Next : FocusNavigationDirection.Previous));
    }
    void Press(UIElement focused) {
        var item = focused as ComboBoxItem;
        if (item != null) {
            item.IsSelected = true;
            var owner = ItemsControl.ItemsControlFromItemContainer(item) as ComboBox;
            if (owner != null) { owner.IsDropDownOpen = false; owner.Focus(); }
            return;
        }
        var combo = focused as ComboBox;
        if (combo != null) { combo.IsDropDownOpen = !combo.IsDropDownOpen; return; }
        if (focused is ButtonBase && focused.IsEnabled) {
            var source = PresentationSource.FromVisual(focused);
            if (source == null) return;
            focused.RaiseEvent(new KeyEventArgs(Keyboard.PrimaryDevice,source,0,Key.Space) { RoutedEvent = Keyboard.KeyDownEvent });
            focused.RaiseEvent(new KeyEventArgs(Keyboard.PrimaryDevice,source,0,Key.Space) { RoutedEvent = Keyboard.KeyUpEvent });
        }
    }
    void Back(UIElement focused) {
        var combo = focused as ComboBox;
        if (combo != null && combo.IsDropDownOpen) { combo.IsDropDownOpen = false; return; }
        if (tour == null && CloseTop()) return;
        var source = PresentationSource.FromVisual(this);
        if (source == null) return;
        var e = new KeyEventArgs(Keyboard.PrimaryDevice,source,0,Key.Escape) { RoutedEvent = Keyboard.PreviewKeyDownEvent };
        padSending = true;
        try { RaiseEvent(e); } finally { padSending = false; }
        if (!e.Handled && page != "library") Go("library");
    }
    void NextSection(int by) {
        if (SettingsShown) { NextSettingPage(by); return; }
        if (page != "settings") return;
        var sections = Sections();
        int at = Math.Max(0,sections.IndexOf(section));
        section = sections[(at + by + sections.Count) % sections.Count];
        RenderPage(false);
    }
}

}
