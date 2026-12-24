// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using Microsoft.Win32;
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Data;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Shell;
using System.Windows.Threading;
using WinPath = System.Windows.Shapes.Path;

namespace Coroq {
internal static class WindowFrame {
    const int UseDarkMode = 20, UseDarkModeOld = 19, NcRenderingPolicy = 2, NcRenderingEnabled = 2, CornerPreference = 33, RoundCorners = 2,
        BorderColor = 34, CaptionColor = 35, TextColor = 36, SystemBackdrop = 38, MainWindowBackdrop = 2, NoBackdrop = 1;
    const int StyleIndex = -16, SysMenu = 0x00080000, StyleChanging = 0x007C, SysCommand = 0x0112, KeyMenu = 0xF100;
    const uint NoMove = 0x2, NoSize = 0x1, NoZOrder = 0x4, NoActivate = 0x10, FrameChanged = 0x20;
    const int DefaultColor = unchecked((int)0xFFFFFFFF);
    internal const string NeverFullScreen = "NonRudeHWND";
    [StructLayout(LayoutKind.Sequential)] struct StyleChange { public int Old, New; }
    [DllImport("dwmapi.dll")] static extern int DwmSetWindowAttribute(IntPtr hwnd,int attr,ref int value,int size);
    [DllImport("user32.dll",EntryPoint = "GetWindowLongPtrW")] static extern IntPtr GetWindowLongPtr(IntPtr hwnd,int index);
    [DllImport("user32.dll",EntryPoint = "SetWindowLongPtrW")] static extern IntPtr SetWindowLongPtr(IntPtr hwnd,int index,IntPtr value);
    [DllImport("user32.dll")] [return: MarshalAs(UnmanagedType.Bool)] static extern bool SetWindowPos(IntPtr hwnd,IntPtr after,int x,int y,int cx,int cy,uint flags);
    [DllImport("user32.dll",EntryPoint = "SetPropW",CharSet = CharSet.Unicode)] [return: MarshalAs(UnmanagedType.Bool)] static extern bool SetProp(IntPtr hwnd,string name,IntPtr value);
    [DllImport("user32.dll",EntryPoint = "RemovePropW",CharSet = CharSet.Unicode)] static extern IntPtr RemoveProp(IntPtr hwnd,string name);

    static readonly HashSet<IntPtr> glazed = new HashSet<IntPtr>();
    internal static bool Reduced;
    internal static bool SystemOpaque {
        get {
            if (Materials.Contrast) return true;
            try {
                object value = Registry.GetValue(@"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize","EnableTransparency",1);
                return value is int && (int)value == 0;
            } catch (Exception e) { if (e is System.Security.SecurityException || e is UnauthorizedAccessException || e is System.IO.IOException) return false; throw; }
        }
    }
    internal static bool Opaque { get { return Reduced || SystemOpaque; } }
    internal static bool Supported { get { return Environment.OSVersion.Version.Major >= 10 && Environment.OSVersion.Version.Build >= 22621; } }
    internal static bool Glazed(IntPtr hwnd) { lock (glazed) return glazed.Contains(hwnd); }
    internal static int Colorref(Color c) { return c.R | (c.G << 8) | (c.B << 16); }

    internal static void Dress(IntPtr hwnd,bool dark,Color? caption,Color? border,Color? text) {
        if (hwnd == IntPtr.Zero) return;
        int mode = dark ? 1 : 0;
        if (DwmSetWindowAttribute(hwnd,UseDarkMode,ref mode,4) != 0) DwmSetWindowAttribute(hwnd,UseDarkModeOld,ref mode,4);
        int round = RoundCorners;
        DwmSetWindowAttribute(hwnd,CornerPreference,ref round,4);
        int edge = border.HasValue ? Colorref(border.Value) : DefaultColor;
        DwmSetWindowAttribute(hwnd,BorderColor,ref edge,4);
        int head = caption.HasValue ? Colorref(caption.Value) : DefaultColor;
        DwmSetWindowAttribute(hwnd,CaptionColor,ref head,4);
        int ink = text.HasValue ? Colorref(text.Value) : DefaultColor;
        DwmSetWindowAttribute(hwnd,TextColor,ref ink,4);
    }

    internal static void Hook(Window window) {
        var own = new WindowInteropHelper(window).Handle;
        var source = HwndSource.FromHwnd(own);
        if (source == null) return;
        SetProp(own,NeverFullScreen,new IntPtr(1));
        source.AddHook((IntPtr hwnd,int msg,IntPtr wParam,IntPtr lParam,ref bool handled) => {
            if (msg == StyleChanging && wParam.ToInt64() == StyleIndex && Glazed(hwnd)) {
                var change = (StyleChange)Marshal.PtrToStructure(lParam,typeof(StyleChange));
                if ((change.New & SysMenu) != 0) { change.New &= ~SysMenu; Marshal.StructureToPtr(change,lParam,false); }
            } else if (msg == SysCommand && (wParam.ToInt64() & 0xFFF0) == KeyMenu && lParam.ToInt64() == ' ' && Glazed(hwnd)) {
                handled = true;
                Menu(window);
            }
            return IntPtr.Zero;
        });
        window.Closed += delegate {
            RemoveProp(own,NeverFullScreen);
            lock (glazed) glazed.Remove(own);
        };
    }
    static void Menu(Window window) {
        try {
            var dpi = VisualTreeHelper.GetDpi(window);
            var at = window.PointToScreen(new Point(0,WindowChrome.GetWindowChrome(window).CaptionHeight));
            SystemCommands.ShowSystemMenu(window,new Point(at.X / dpi.DpiScaleX,at.Y / dpi.DpiScaleY));
        } catch (InvalidOperationException) {}
    }
    internal static void SystemMenu(IntPtr hwnd,bool shown) {
        long style = GetWindowLongPtr(hwnd,StyleIndex).ToInt64();
        long next = shown ? style | SysMenu : style & ~(long)SysMenu;
        if (next == style) return;
        SetWindowLongPtr(hwnd,StyleIndex,new IntPtr(next));
        SetWindowPos(hwnd,IntPtr.Zero,0,0,0,0,NoMove | NoSize | NoZOrder | NoActivate | FrameChanged);
    }

    [StructLayout(LayoutKind.Sequential)] struct Rect32 { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] struct MonitorInfo { public int Size; public Rect32 Monitor; public Rect32 Work; public int Flags; }
    [DllImport("user32.dll")] [return: MarshalAs(UnmanagedType.Bool)] static extern bool GetWindowRect(IntPtr hwnd,out Rect32 rect);
    [DllImport("user32.dll")] static extern IntPtr MonitorFromWindow(IntPtr hwnd,int flags);
    [DllImport("user32.dll")] [return: MarshalAs(UnmanagedType.Bool)] static extern bool GetMonitorInfo(IntPtr monitor,ref MonitorInfo info);
    internal static Thickness MaximizedInset(Window window) {
        var hwnd = new WindowInteropHelper(window).Handle;
        Rect32 rect;
        var info = new MonitorInfo { Size = Marshal.SizeOf(typeof(MonitorInfo)) };
        if (hwnd == IntPtr.Zero || !GetWindowRect(hwnd,out rect) || !GetMonitorInfo(MonitorFromWindow(hwnd,2),ref info)) return new Thickness(0);
        var dpi = VisualTreeHelper.GetDpi(window);
        return new Thickness(Math.Max(0,info.Work.Left - rect.Left) / dpi.DpiScaleX,Math.Max(0,info.Work.Top - rect.Top) / dpi.DpiScaleY,
            Math.Max(0,rect.Right - info.Work.Right) / dpi.DpiScaleX,Math.Max(0,rect.Bottom - info.Work.Bottom) / dpi.DpiScaleY);
    }

    internal static bool Glass(Window window,WindowChrome chrome,bool wanted,Color solid) {
        var hwnd = new WindowInteropHelper(window).Handle;
        if (hwnd == IntPtr.Zero) return false;
        var source = HwndSource.FromHwnd(hwnd);
        int policy = NcRenderingEnabled;
        DwmSetWindowAttribute(hwnd,NcRenderingPolicy,ref policy,4);
        bool on = wanted && Supported && !Opaque && source != null && source.CompositionTarget != null
            && RenderOptions.ProcessRenderMode != RenderMode.SoftwareOnly && source.CompositionTarget.RenderMode != RenderMode.SoftwareOnly;
        if (on) {
            int type = MainWindowBackdrop;
            on = DwmSetWindowAttribute(hwnd,SystemBackdrop,ref type,4) == 0;
        }
        if (on) {
            lock (glazed) glazed.Add(hwnd);
            SystemMenu(hwnd,false);
            if (chrome != null) chrome.GlassFrameThickness = new Thickness(-1);
            source.CompositionTarget.BackgroundColor = Colors.Transparent;
            return true;
        }
        lock (glazed) glazed.Remove(hwnd);
        if (Supported) {
            int none = NoBackdrop;
            DwmSetWindowAttribute(hwnd,SystemBackdrop,ref none,4);
        }
        SystemMenu(hwnd,true);
        if (chrome != null) chrome.GlassFrameThickness = new Thickness(0,0,0,1);
        if (source != null && source.CompositionTarget != null) source.CompositionTarget.BackgroundColor = solid;
        return false;
    }
}

internal sealed class MaximizeHit {
    internal const int HitTest = 0x0084, LeftDown = 0x00A1, LeftUp = 0x00A2, LeftDouble = 0x00A3, Leave = 0x02A2, Maximize = 9;
    const int TrackLeave = 0x2, TrackNonClient = 0x10;
    [StructLayout(LayoutKind.Sequential)] struct TrackMouse { public int Size; public int Flags; public IntPtr Window; public int Hover; }
    [DllImport("user32.dll")] [return: MarshalAs(UnmanagedType.Bool)] static extern bool TrackMouseEvent(ref TrackMouse track);
    readonly Window window;
    readonly Action toggle;
    Button button;
    Action<bool,bool> paint;
    internal bool Hover { get; private set; }
    internal bool Pressed { get; private set; }
    internal Button Button { get { return button; } }

    internal MaximizeHit(Window window,Action toggle) { this.window = window; this.toggle = toggle; }
    internal void Bind(Button target,Action<bool,bool> painter) {
        button = target; paint = painter; Hover = false; Pressed = false;
        Paint();
    }
    internal void Attach() {
        var source = HwndSource.FromHwnd(new WindowInteropHelper(window).Handle);
        if (source != null) source.AddHook(Message);
    }
    internal bool Over(IntPtr lParam) {
        if (button == null || !button.IsVisible || !button.IsEnabled || PresentationSource.FromVisual(button) == null) return false;
        long v = lParam.ToInt64();
        var screen = new Point((short)(v & 0xFFFF),(short)((v >> 16) & 0xFFFF));
        Point at;
        try { at = button.PointFromScreen(screen); } catch (InvalidOperationException) { return false; }
        double top = window.WindowState == WindowState.Maximized || window.ResizeMode == ResizeMode.NoResize || window.ResizeMode == ResizeMode.CanMinimize
            ? 0 : SystemParameters.WindowResizeBorderThickness.Top;
        return at.X >= 0 && at.X < button.ActualWidth && at.Y >= top && at.Y < button.ActualHeight;
    }
    void SetHover(bool on) {
        if (on == Hover) { if (on) Paint(); return; }
        Hover = on;
        if (!on) Pressed = false;
        else {
            var track = new TrackMouse { Size = Marshal.SizeOf(typeof(TrackMouse)), Flags = TrackLeave | TrackNonClient, Window = new WindowInteropHelper(window).Handle };
            TrackMouseEvent(ref track);
        }
        Paint();
    }
    void Paint() { if (paint != null && button != null) paint(Hover,Pressed); }
    internal IntPtr Message(IntPtr hwnd,int msg,IntPtr wParam,IntPtr lParam,ref bool handled) {
        if (button == null) return IntPtr.Zero;
        switch (msg) {
            case HitTest:
                if (Over(lParam)) { SetHover(true); handled = true; return new IntPtr(Maximize); }
                SetHover(false);
                break;
            case LeftDown:
            case LeftDouble:
                if (wParam.ToInt64() == Maximize) { Pressed = true; Paint(); handled = true; }
                break;
            case LeftUp:
                if (wParam.ToInt64() == Maximize) {
                    bool was = Pressed; Pressed = false; Paint(); handled = true;
                    if (was) toggle();
                }
                break;
            case Leave:
                SetHover(false);
                break;
        }
        return IntPtr.Zero;
    }
}

public sealed class GlassFrame : Grid {
    internal const double BarHeight = 40, CaptionWidth = 46;
    readonly Border fill = new Border(), sheen = new Border { Height = 44, VerticalAlignment = VerticalAlignment.Top, IsHitTestVisible = false };
    readonly Grid bar = new Grid { Height = BarHeight, Background = Brushes.Transparent };
    readonly StackPanel brand = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(16,0,0,0), VerticalAlignment = VerticalAlignment.Center };
    readonly StackPanel buttons = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right };
    internal readonly ContentPresenter Host = new ContentPresenter();
    Palette pal;
    bool dark = true, glazed;
    string caption = "Coroq";
    bool minimize, maximize;
    Button maximizeButton;
    WinPath maximizeMark;

    public GlassFrame() {
        SnapsToDevicePixels = true; UseLayoutRounding = true;
        Children.Add(fill); Children.Add(sheen);
        var dock = new DockPanel { LastChildFill = true };
        bar.ColumnDefinitions.Add(new ColumnDefinition());
        bar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        bar.Children.Add(brand);
        Grid.SetColumn(buttons,1); bar.Children.Add(buttons);
        DockPanel.SetDock(bar,Dock.Top);
        dock.Children.Add(bar);
        dock.Children.Add(new AdornerDecorator { Child = Host });
        Children.Add(dock);
        Loaded += delegate { Adopt(); };
        Paint();
    }

    internal void Set(bool night,string title,bool canMinimize,bool canMaximize,bool glass) {
        dark = night; caption = title ?? "Coroq"; minimize = canMinimize; maximize = canMaximize; glazed = glass;
        Paint();
    }
    internal UIElement Body { get { return Host.Content as UIElement; } set { Host.Content = value; } }

    GlassWindow Owner { get { return TemplatedParent as GlassWindow ?? Window.GetWindow(this) as GlassWindow; } }
    void Adopt() {
        var window = Owner;
        if (window == null) return;
        if (BindingOperations.GetBinding(Host,ContentPresenter.ContentProperty) == null && Host.Content == null)
            Host.SetBinding(ContentPresenter.ContentProperty,new Binding("Content") { Source = window });
        Set(window.Dark,window.Title,window.ResizeMode != ResizeMode.NoResize,window.ResizeMode == ResizeMode.CanResize || window.ResizeMode == ResizeMode.CanResizeWithGrip,window.Glazed);
        window.StateChanged += delegate { MaximizeState(); };
    }

    internal void Paint() {
        pal = new Palette(dark);
        string theme = "glass." + (dark ? "dark" : "light") + ".";
        fill.Background = Materials.Contrast ? pal.Brush("Window") : glazed ? Palette.Solid(Tokens.Color(Tokens.Text(theme + "frosted.tint"))) : Palette.Solid(Tokens.Color(Tokens.Text(theme + "opaque")));
        var shine = Tokens.Color(Tokens.Text(theme + "sheen"));
        var gradient = new LinearGradientBrush { StartPoint = new Point(0.5,0), EndPoint = new Point(0.5,1) };
        gradient.GradientStops.Add(new GradientStop(shine,0));
        gradient.GradientStops.Add(new GradientStop(Color.FromArgb(0,shine.R,shine.G,shine.B),1));
        gradient.Freeze();
        sheen.Background = gradient;
        sheen.Visibility = glazed && !Materials.Contrast ? Visibility.Visible : Visibility.Collapsed;
        TextElement.SetForeground(this,pal.Brush("Ink"));
        brand.Children.Clear();
        brand.Children.Add(Theme.Logo(18,pal.Brush("Copper")));
        if (caption == "Coroq") {
            var word = Theme.Logotype(13,pal.Brush("Ink")); word.Margin = new Thickness(10,0,0,0);
            brand.Children.Add(word);
        } else {
            var words = new TextBlock { Text = caption, FontFamily = Theme.Title, FontWeight = Theme.WeightOf("title"), FontStretch = Theme.StretchOf("title"),
                FontSize = 13, Foreground = pal.Brush("Ink"), VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(10,0,0,0),
                TextTrimming = TextTrimming.CharacterEllipsis };
            brand.Children.Add(words);
        }
        AutomationProperties.SetName(brand,caption);
        buttons.Children.Clear();
        maximizeButton = null;
        if (minimize) buttons.Children.Add(Caption("M0,5.5 H10",Words.Minimize,false,delegate { var w = Window.GetWindow(this); if (w != null) w.WindowState = WindowState.Minimized; }));
        if (maximize) {
            maximizeButton = Caption("M0.5,0.5 H9.5 V9.5 H0.5 Z",Words.Maximize,false,delegate {
                var w = Window.GetWindow(this);
                if (w != null) w.WindowState = w.WindowState == WindowState.Maximized ? WindowState.Normal : WindowState.Maximized;
            });
            maximizeMark = (WinPath)maximizeButton.Content;
            buttons.Children.Add(maximizeButton);
            MaximizeState();
            var owner = Owner;
            if (owner != null) {
                Brush hover = pal.Brush("Hover"), press = pal.Brush("Edge"), onHover = pal.Brush("Ink"), rest = pal.Brush("Muted");
                var target = maximizeButton;
                owner.Snap.Bind(target,(over,down) => {
                    target.Background = down ? press : over ? hover : Brushes.Transparent;
                    target.Foreground = over || down ? onHover : rest;
                });
            }
        }
        buttons.Children.Add(Caption("M0,0 L10,10 M10,0 L0,10",Words.Close,true,delegate { var w = Window.GetWindow(this); if (w != null) w.Close(); }));
    }
    void MaximizeState() {
        if (maximizeButton == null) return;
        var w = Window.GetWindow(this);
        bool max = w != null && w.WindowState == WindowState.Maximized;
        maximizeMark.Data = Geometry.Parse(max ? "M0.5,2.5 H7.5 V9.5 H0.5 Z M2.5,2.5 V0.5 H9.5 V7.5 H7.5" : "M0.5,0.5 H9.5 V9.5 H0.5 Z");
        string name = max ? Words.Restore : Words.Maximize;
        maximizeButton.ToolTip = name; AutomationProperties.SetName(maximizeButton,name);
    }
    Button Caption(string data,string name,bool close,Action act) {
        var mark = new WinPath { Data = Geometry.Parse(data), Width = 10, Height = 10, StrokeThickness = 1, Stretch = Stretch.None, SnapsToDevicePixels = true,
            HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
        var face = new FrameworkElementFactory(typeof(Border));
        face.SetValue(Border.BackgroundProperty,new TemplateBindingExtension(Control.BackgroundProperty));
        var content = new FrameworkElementFactory(typeof(ContentPresenter));
        content.SetValue(FrameworkElement.HorizontalAlignmentProperty,HorizontalAlignment.Center);
        content.SetValue(FrameworkElement.VerticalAlignmentProperty,VerticalAlignment.Center);
        face.AppendChild(content);
        var b = new Button { Content = mark, Width = CaptionWidth, Height = BarHeight, Background = Brushes.Transparent, Foreground = pal.Brush("Muted"),
            Template = new ControlTemplate(typeof(Button)) { VisualTree = face }, Focusable = false, ToolTip = name, Cursor = Cursors.Arrow };
        mark.SetBinding(WinPath.StrokeProperty,new Binding("Foreground") { Source = b });
        Brush hover = close ? Palette.Solid(pal["CloseHover"]) : pal.Brush("Hover"), press = close ? Palette.Solid(pal["CloseHover"],0.8) : pal.Brush("Edge");
        Brush onHover = close ? Brushes.White : pal.Brush("Ink"), rest = pal.Brush("Muted");
        b.MouseEnter += delegate { b.Background = hover; b.Foreground = onHover; };
        b.MouseLeave += delegate { b.Background = Brushes.Transparent; b.Foreground = rest; };
        b.PreviewMouseLeftButtonDown += delegate { b.Background = press; };
        b.Click += delegate { act(); };
        WindowChrome.SetIsHitTestVisibleInChrome(b,true);
        AutomationProperties.SetName(b,name);
        return b;
    }

    internal static class Words {
        internal static string Minimize = "Minimize", Maximize = "Maximize", Restore = "Restore", Close = "Close";
    }
}

public class GlassWindow : Window {
    internal bool Dark { get; private set; }
    internal bool Glazed { get; private set; }
    internal bool WantGlass = true;
    readonly WindowChrome chrome;
    internal static bool Headless;
    internal readonly MaximizeHit Snap;

    internal GlassWindow(bool dark,string title,ResizeMode resize = ResizeMode.NoResize) {
        Dark = dark;
        Title = title ?? "Coroq";
        ResizeMode = resize;
        WindowStyle = WindowStyle.SingleBorderWindow;
        UseLayoutRounding = true; SnapsToDevicePixels = true;
        FontFamily = Theme.Text; FontSize = 14;
        TextOptions.SetTextFormattingMode(this,TextFormattingMode.Ideal);
        var pal = new Palette(dark);
        Foreground = pal.Brush("Ink");
        Background = Palette.Solid(Tokens.Color(Tokens.Text("glass." + (dark ? "dark" : "light") + ".opaque")));
        chrome = new WindowChrome {
            CaptionHeight = GlassFrame.BarHeight,
            ResizeBorderThickness = resize == ResizeMode.CanResize || resize == ResizeMode.CanResizeWithGrip ? SystemParameters.WindowResizeBorderThickness : new Thickness(0),
            GlassFrameThickness = new Thickness(0,0,0,1),
            UseAeroCaptionButtons = false
        };
        WindowChrome.SetWindowChrome(this,chrome);
        Snap = new MaximizeHit(this,delegate { WindowState = WindowState == WindowState.Maximized ? WindowState.Normal : WindowState.Maximized; });
        var root = new FrameworkElementFactory(typeof(GlassFrame));
        Template = new ControlTemplate(typeof(Window)) { VisualTree = root };
        SecondPress.Watch(this);
        SourceInitialized += delegate { Frame(); WindowFrame.Hook(this); Snap.Attach(); };
        StateChanged += delegate { Fit(); };
    }

    void Frame() {
        var hwnd = new WindowInteropHelper(this).Handle;
        var pal = new Palette(Dark);
        WindowFrame.Dress(hwnd,Dark,null,Edge(pal),null);
        Glazed = WindowFrame.Glass(this,chrome,WantGlass && !Headless && !Motion.Still,Tokens.Color(Tokens.Text("glass." + (Dark ? "dark" : "light") + ".opaque")));
        if (Glazed) Background = Brushes.Transparent;
        var frame = VisualTreeHelper.GetChildrenCount(this) > 0 ? VisualTreeHelper.GetChild(this,0) as GlassFrame : null;
        if (frame != null) frame.Set(Dark,Title,ResizeMode != ResizeMode.NoResize,ResizeMode == ResizeMode.CanResize || ResizeMode == ResizeMode.CanResizeWithGrip,Glazed);
    }
    protected override void OnPropertyChanged(DependencyPropertyChangedEventArgs e) {
        base.OnPropertyChanged(e);
        if (e.Property != TitleProperty || new WindowInteropHelper(this).Handle == IntPtr.Zero) return;
        var frame = VisualTreeHelper.GetChildrenCount(this) > 0 ? VisualTreeHelper.GetChild(this,0) as GlassFrame : null;
        if (frame != null) frame.Set(Dark,Title,ResizeMode != ResizeMode.NoResize,ResizeMode == ResizeMode.CanResize || ResizeMode == ResizeMode.CanResizeWithGrip,Glazed);
    }
    internal void Restyle(bool dark) {
        if (dark == Dark) return;
        Dark = dark;
        var pal = new Palette(dark);
        Foreground = pal.Brush("Ink");
        if (!Glazed) Background = Palette.Solid(Tokens.Color(Tokens.Text("glass." + (dark ? "dark" : "light") + ".opaque")));
        if (new WindowInteropHelper(this).Handle != IntPtr.Zero) Frame();
    }
    double zoom = 1;
    internal double Zoom { get { return zoom; } }
    internal void Enlarge(double to,Size room) {
        if (to == zoom) return;
        double by = to / zoom;
        zoom = to;
        chrome.CaptionHeight = GlassFrame.BarHeight * zoom;
        MinWidth *= by; MinHeight *= by;
        if (!Double.IsNaN(Width)) Width = Math.Min(Width * by,room.Width);
        if (!Double.IsNaN(Height)) Height = Math.Min(Height * by,room.Height);
        Scale();
    }
    public override void OnApplyTemplate() { base.OnApplyTemplate(); if (zoom != 1) Scale(); }
    void Scale() {
        var frame = VisualTreeHelper.GetChildrenCount(this) > 0 ? VisualTreeHelper.GetChild(this,0) as GlassFrame : null;
        if (frame != null) frame.LayoutTransform = new ScaleTransform(zoom,zoom);
    }
    internal static Color Edge(Palette pal) {
        var line = pal["EdgeStrong"]; var under = pal["Base"];
        double a = line.A / 255.0;
        return Color.FromRgb((byte)Math.Round(under.R + (line.R - under.R) * a),(byte)Math.Round(under.G + (line.G - under.G) * a),(byte)Math.Round(under.B + (line.B - under.B) * a));
    }
    void Fit() {
        var frame = VisualTreeHelper.GetChildrenCount(this) > 0 ? VisualTreeHelper.GetChild(this,0) as FrameworkElement : null;
        if (frame != null) frame.Margin = WindowState == WindowState.Maximized ? WindowFrame.MaximizedInset(this) : new Thickness(0);
    }

    internal FrameworkElement Picture(double width,double height = Double.NaN) {
        var body = Content as UIElement;
        Content = null;
        var frame = new GlassFrame { Width = width, Height = height, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
        if (zoom != 1) frame.LayoutTransform = new ScaleTransform(zoom,zoom);
        frame.Set(Dark,Title,ResizeMode != ResizeMode.NoResize,ResizeMode == ResizeMode.CanResize || ResizeMode == ResizeMode.CanResizeWithGrip,false);
        frame.Body = body;
        TextElement.SetFontFamily(frame,FontFamily); TextElement.SetFontSize(frame,FontSize); TextOptions.SetTextFormattingMode(frame,TextFormattingMode.Ideal);
        var edge = new Palette(Dark);
        var holder = new Border { BorderBrush = Palette.Solid(Edge(edge)), BorderThickness = new Thickness(1), CornerRadius = new CornerRadius(8), Child = frame,
            HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center,
            Effect = new DropShadowEffect { Color = Colors.Black, BlurRadius = 32, ShadowDepth = 12, Direction = 270, Opacity = Dark ? 0.55 : 0.22 } };
        frame.SizeChanged += delegate {
            double w = frame.ActualWidth, h = frame.ActualHeight;
            if (w > 0 && h > 0) frame.Clip = Plate.Outline(new Size(w,h),Theme.Radius("control") - 1,0);
        };
        return holder;
    }
}

internal static class GlassDialog {
    internal enum Tone { Error, Warning, Info, Question }
    internal sealed class Words {
        internal string Title = "", Message = "", Confirm = "OK", Cancel;
        internal bool SafeDefault, Danger = false;
        internal static Words Of(string text,string confirm,string cancel = null) {
            text = (text ?? "").Replace("\r\n","\n").Trim();
            int at = text.IndexOf('\n');
            var words = new Words { Confirm = confirm, Cancel = cancel };
            if (at < 0) words.Message = text;
            else { words.Title = text.Substring(0,at).Trim(); words.Message = text.Substring(at + 1).Trim(); }
            return words;
        }
    }
    internal static bool? Preferred;
    internal static Action<GlassWindow,Window> Fitted = null;

    internal static bool Show(Window owner,bool dark,Tone tone,Words words) {
        if (Preferred.HasValue) dark = Preferred.Value;
        if (Thread.CurrentThread.GetApartmentState() != ApartmentState.STA) {
            bool answer = false;
            var thread = new Thread(() => {
                try { answer = Show(null,dark,tone,words); }
                finally { Dispatcher.CurrentDispatcher.InvokeShutdown(); }
            });
            thread.SetApartmentState(ApartmentState.STA);
            thread.IsBackground = true;
            thread.Start();
            thread.Join();
            return answer;
        }
        try {
            var window = Build(dark,tone,words);
            if (owner == null && Application.Current != null && Application.Current.CheckAccess()) owner = Application.Current.MainWindow;
            if (owner != null && owner.CheckAccess() && owner.IsVisible && owner.WindowState != WindowState.Minimized) {
                window.Owner = owner; window.WindowStartupLocation = WindowStartupLocation.CenterOwner;
            }
            if (Fitted != null) Fitted(window,window.Owner);
            window.ShowDialog();
            return window.Answer;
        } catch (Exception e) {
            if (e is OutOfMemoryException || e is ThreadAbortException) throw;
            return Native(words,tone);
        }
    }
    static bool Native(Words words,Tone tone) {
        var image = tone == Tone.Error ? MessageBoxImage.Error : tone == Tone.Warning ? MessageBoxImage.Warning : tone == Tone.Question ? MessageBoxImage.Question : MessageBoxImage.Information;
        string text = String.IsNullOrEmpty(words.Message) || words.Message == words.Title ? words.Title : words.Title + Environment.NewLine + Environment.NewLine + words.Message;
        var result = MessageBox.Show(text,"Coroq",words.Cancel != null ? MessageBoxButton.YesNo : MessageBoxButton.OK,image,
            words.Cancel != null ? MessageBoxResult.No : MessageBoxResult.OK);
        return result == MessageBoxResult.Yes || (words.Cancel == null && result == MessageBoxResult.OK);
    }

    internal sealed class View : GlassWindow {
        internal bool Answer;
        internal Button Confirm, Cancel;
        internal TextBlock Heading, Message;
        internal View(bool dark) : base(dark,"Coroq") {}
    }

    internal static View Build(bool dark,Tone tone,Words words) {
        var pal = new Palette(dark);
        var window = new View(dark) { Width = 500, SizeToContent = SizeToContent.Height, ShowInTaskbar = true, Topmost = false,
            WindowStartupLocation = WindowStartupLocation.CenterScreen };
        window.Content = Body(window,pal,words);
        window.PreviewKeyDown += (s,e) => {
            if (e.Key == Key.Escape) { window.Answer = false; window.Close(); e.Handled = true; }
            else if (e.Key == Key.C && (Keyboard.Modifiers & ModifierKeys.Control) != 0) {
                try { Clipboard.SetText(words.Title + Environment.NewLine + words.Message); } catch (ExternalException) {}
                e.Handled = true;
            }
        };
        window.Loaded += delegate {
            window.Activate();
            var first = words.Cancel != null && words.SafeDefault ? window.Cancel : window.Confirm;
            if (first != null) first.Focus();
        };
        return window;
    }

    static FrameworkElement Body(View window,Palette pal,Words words) {
        var body = new StackPanel { Margin = new Thickness(28,8,28,24) };
        var text = new StackPanel();
        window.Heading = new TextBlock { Text = words.Title, FontFamily = Theme.Title, FontWeight = Theme.WeightOf("title"), FontStretch = Theme.StretchOf("title"),
            FontSize = Tokens.Number("type.sectionTitle.size"), LineHeight = Tokens.Number("type.sectionTitle.line"), LineStackingStrategy = LineStackingStrategy.BlockLineHeight,
            Foreground = pal.Brush("Ink"), TextWrapping = TextWrapping.Wrap };
        bool headed = !String.IsNullOrEmpty(words.Title);
        if (headed) text.Children.Add(window.Heading);
        window.Message = new TextBlock { Text = words.Message ?? "", FontFamily = Theme.Text, FontSize = Tokens.Number("type.body.size"), Foreground = pal.Brush("Ink"),
            TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0,8,0,0), LineHeight = Tokens.Number("type.body.line"), LineStackingStrategy = LineStackingStrategy.BlockLineHeight };
        if (!String.IsNullOrEmpty(words.Message))
            text.Children.Add(new ScrollViewer { Content = window.Message, MaxHeight = 320, VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
                HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Focusable = false });
        body.Children.Add(text);
        var row = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right, Margin = new Thickness(0,24,0,0) };
        if (words.Cancel != null) {
            window.Cancel = Pill(words.Cancel,false,pal);
            window.Cancel.IsCancel = true;
            window.Cancel.Click += delegate { window.Answer = false; window.Close(); };
            row.Children.Add(window.Cancel);
        }
        window.Confirm = Pill(words.Confirm,true,pal,words.Danger);
        window.Confirm.IsDefault = true;
        if (words.Cancel == null) window.Confirm.IsCancel = true;
        window.Confirm.Margin = new Thickness(words.Cancel != null ? 8 : 0,0,0,0);
        window.Confirm.Click += delegate { window.Answer = true; window.Close(); };
        row.Children.Add(window.Confirm);
        body.Children.Add(row);
        AutomationProperties.SetName(body,String.IsNullOrEmpty(words.Title) ? words.Message : words.Title);
        return body;
    }

    internal static Button Pill(string caption,bool primary,Palette pal,bool danger = false) {
        Func<string,FrameworkElementFactory> plate = name => {
            var f = new FrameworkElementFactory(typeof(Plate),name);
            f.SetValue(Plate.RoleProperty,"button");
            return f;
        };
        var root = new FrameworkElementFactory(typeof(Grid),"Root");
        root.SetValue(UIElement.RenderTransformOriginProperty,new Point(0.5,0.5));
        root.SetValue(UIElement.SnapsToDevicePixelsProperty,true);
        root.SetValue(UIElement.RenderTransformProperty,new ScaleTransform(1,1));
        var face = plate("Face");
        face.SetValue(Plate.FillProperty,new TemplateBindingExtension(Control.BackgroundProperty));
        face.SetValue(Plate.StrokeProperty,new TemplateBindingExtension(Control.BorderBrushProperty));
        face.SetValue(Plate.StrokeThicknessProperty,Tokens.Number("shape.edgeWidth"));
        root.AppendChild(face);
        if (primary && !danger) {
            var sheen = plate("Sheen");
            sheen.SetValue(Plate.FillProperty,pal.Gradient("shine"));
            sheen.SetValue(UIElement.IsHitTestVisibleProperty,false);
            root.AppendChild(sheen);
        }
        var wash = plate("Wash");
        wash.SetValue(Plate.FillProperty,primary ? (Brush)Palette.Solid(Color.FromArgb(0x1F,0xFF,0xFF,0xFF)) : pal.Brush("Hover"));
        wash.SetValue(UIElement.OpacityProperty,0.0);
        wash.SetValue(UIElement.IsHitTestVisibleProperty,false);
        root.AppendChild(wash);
        var content = new FrameworkElementFactory(typeof(ContentPresenter));
        content.SetValue(FrameworkElement.HorizontalAlignmentProperty,HorizontalAlignment.Center);
        content.SetValue(FrameworkElement.VerticalAlignmentProperty,VerticalAlignment.Center);
        content.SetValue(FrameworkElement.MarginProperty,new TemplateBindingExtension(Control.PaddingProperty));
        content.SetValue(ContentPresenter.RecognizesAccessKeyProperty,false);
        root.AppendChild(content);
        double offset = Tokens.Number("shape.focusRing.offset");
        var ring = plate("Ring");
        ring.SetValue(Plate.SpreadProperty,offset);
        ring.SetValue(FrameworkElement.MarginProperty,new Thickness(-offset));
        ring.SetValue(Plate.StrokeThicknessProperty,Tokens.Number("shape.focusRing.width"));
        ring.SetValue(UIElement.IsHitTestVisibleProperty,false);
        root.AppendChild(ring);
        var template = new ControlTemplate(typeof(Button)) { VisualTree = root };
        Func<string,DependencyProperty,double,int,System.Windows.Media.Animation.BeginStoryboard> to = (target,property,value,ms) => {
            var a = new System.Windows.Media.Animation.DoubleAnimation(value,TimeSpan.FromMilliseconds(Motion.Still ? 0 : ms));
            System.Windows.Media.Animation.Storyboard.SetTargetName(a,target);
            System.Windows.Media.Animation.Storyboard.SetTargetProperty(a,new PropertyPath(property));
            var board = new System.Windows.Media.Animation.Storyboard(); board.Children.Add(a);
            return new System.Windows.Media.Animation.BeginStoryboard { Storyboard = board };
        };
        Func<double,int,System.Windows.Media.Animation.BeginStoryboard> scale = (value,ms) => {
            var board = new System.Windows.Media.Animation.Storyboard();
            foreach (var axis in new[]{"ScaleX","ScaleY"}) {
                var a = new System.Windows.Media.Animation.DoubleAnimation(value,TimeSpan.FromMilliseconds(Motion.Still ? 0 : ms));
                System.Windows.Media.Animation.Storyboard.SetTargetName(a,"Root");
                System.Windows.Media.Animation.Storyboard.SetTargetProperty(a,new PropertyPath("(UIElement.RenderTransform).(ScaleTransform." + axis + ")"));
                board.Children.Add(a);
            }
            return new System.Windows.Media.Animation.BeginStoryboard { Storyboard = board };
        };
        var hover = new Trigger { Property = UIElement.IsMouseOverProperty, Value = true };
        if (!primary) hover.Setters.Add(new Setter(Plate.StrokeProperty,pal.Brush("EdgeHover"),"Face"));
        hover.EnterActions.Add(to("Wash",UIElement.OpacityProperty,1,(int)Tokens.Number("motion.hoverIn")));
        hover.ExitActions.Add(to("Wash",UIElement.OpacityProperty,0,(int)Tokens.Number("motion.hoverOut")));
        var pressed = new Trigger { Property = System.Windows.Controls.Primitives.ButtonBase.IsPressedProperty, Value = true };
        pressed.EnterActions.Add(scale(Tokens.Number("motion.pressScale"),(int)Tokens.Number("motion.press")));
        pressed.ExitActions.Add(scale(1,(int)Tokens.Number("motion.release")));
        var focus = new Trigger { Property = Kit.KeyedProperty, Value = true };
        focus.Setters.Add(new Setter(Plate.StrokeProperty,pal.Brush("Focus"),"Ring"));
        var off = new Trigger { Property = UIElement.IsEnabledProperty, Value = false };
        off.Setters.Add(new Setter(UIElement.OpacityProperty,0.42,"Root"));
        template.Triggers.Add(hover); template.Triggers.Add(pressed); template.Triggers.Add(focus); template.Triggers.Add(off);
        var b = new Button { Content = caption, MinWidth = 112, MinHeight = Tokens.Number("control.button"), Padding = new Thickness(18,0,18,0), FontFamily = Theme.Text,
            FontSize = Tokens.Number("type.label.size"), FontWeight = FontWeights.SemiBold, Cursor = Cursors.Hand, FocusVisualStyle = null, Template = template,
            Background = danger ? pal.DangerPaint : primary ? pal.AccentFill : pal.Brush("Hollow"), Foreground = danger ? pal.DangerInk : pal.Brush(primary ? "AccentInk" : "Ink"),
            BorderBrush = danger ? null : primary ? (Brush)Palette.Solid(pal.Glass("amber.edge")) : pal.Brush("EdgeStrong") };
        AutomationProperties.SetName(b,caption);
        return b;
    }
}
}
