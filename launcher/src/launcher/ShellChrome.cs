// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Shell;
using WinPath = System.Windows.Shapes.Path;

namespace Coroq {
internal sealed partial class Shell {
    internal const double TopBarHeight = 40, CaptionWidth = 46;
    Button minimizeButton, maximizeButton, closeButton;
    WinPath maximizeMark;
    MaximizeHit frameSnap;
    internal MaximizeHit FrameSnap { get { return frameSnap ?? (frameSnap = new MaximizeHit(this,delegate { Guard(ToggleMaximize); })); } }
    Thickness frameInset;

    WindowChrome frameChrome;
    void UseOwnFrame() {
        frameChrome = new WindowChrome {
            CaptionHeight = TopBarHeight,
            ResizeBorderThickness = SystemParameters.WindowResizeBorderThickness,
            GlassFrameThickness = new Thickness(0,0,0,1),
            UseAeroCaptionButtons = false
        };
        WindowChrome.SetWindowChrome(this,frameChrome);
        StateChanged += delegate { FitFrame(); CaptionState(); };
        DpiChanged += delegate { Dispatcher.BeginInvoke(new Action(FitFrame),System.Windows.Threading.DispatcherPriority.Background); };
    }
    void HookFrame() {
        FrameSnap.Attach();
        WindowFrame.Hook(this);
    }

    void FitFrame() {
        var inset = new Thickness(0);
        var hwnd = new WindowInteropHelper(this).Handle;
        if (WindowState == WindowState.Maximized && hwnd != IntPtr.Zero) {
            Rect32 window;
            var info = new MonitorInfo { Size = Marshal.SizeOf(typeof(MonitorInfo)) };
            if (GetWindowRect(hwnd,out window) && GetMonitorInfo(MonitorFromWindow(hwnd,2),ref info)) {
                var dpi = VisualTreeHelper.GetDpi(this);
                inset = new Thickness(Math.Max(0,info.Work.Left - window.Left) / dpi.DpiScaleX,Math.Max(0,info.Work.Top - window.Top) / dpi.DpiScaleY,
                    Math.Max(0,window.Right - info.Work.Right) / dpi.DpiScaleX,Math.Max(0,window.Bottom - info.Work.Bottom) / dpi.DpiScaleY);
            }
        }
        frameInset = inset;
        if (root != null) root.Margin = inset;
    }

    FrameworkElement TopBar() {
        var bar = new Grid { Height = TopBarHeight, VerticalAlignment = VerticalAlignment.Top, Background = Brushes.Transparent };
        bar.ColumnDefinitions.Add(new ColumnDefinition());
        bar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var brand = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(22,0,0,0), VerticalAlignment = VerticalAlignment.Center };
        brand.Children.Add(Theme.Logo(22,P("Copper")));
        var word = Theme.Logotype(13,P("Ink"),Cyrillic ? Theme.DisplayPlain : null); word.Margin = new Thickness(10,1,0,0);
        brand.Children.Add(word);
        AutomationProperties.SetName(brand,"Coroq");
        bar.Children.Add(brand);
        GlassFrame.Words.Minimize = T("windowMinimize"); GlassFrame.Words.Maximize = T("windowMaximize");
        GlassFrame.Words.Restore = T("windowRestore"); GlassFrame.Words.Close = T("close");
        var buttons = new StackPanel { Orientation = Orientation.Horizontal };
        minimizeButton = CaptionButton("Caption",CaptionMark("M0,5.5 H10"),T("windowMinimize"),delegate { WindowState = WindowState.Minimized; });
        maximizeMark = CaptionMark(MaximizeGeometry);
        maximizeButton = CaptionButton("Caption",maximizeMark,T("windowMaximize"),ToggleMaximize);
        closeButton = CaptionButton("CaptionClose",CaptionMark("M0,0 L10,10 M10,0 L0,10"),T("close"),Close);
        buttons.Children.Add(minimizeButton); buttons.Children.Add(maximizeButton); buttons.Children.Add(closeButton);
        Grid.SetColumn(buttons,1); bar.Children.Add(buttons);
        FrameSnap.Bind(maximizeButton,PaintMaximize);
        CaptionState();
        return bar;
    }
    Button CaptionButton(string style,UIElement mark,string name,Action act) {
        var b = new Button { Style = S(style), Content = mark, Height = TopBarHeight, Width = CaptionWidth, ToolTip = name };
        mark.SetValue(UIElement.SnapsToDevicePixelsProperty,true);
        ((WinPath)mark).SetBinding(WinPath.StrokeProperty,new System.Windows.Data.Binding("Foreground") { Source = b });
        WindowChrome.SetIsHitTestVisibleInChrome(b,true);
        AutomationProperties.SetName(b,name);
        b.Click += delegate { Guard(act); };
        return b;
    }
    static WinPath CaptionMark(string data) { return CaptionMark(Geometry.Parse(data)); }
    static WinPath CaptionMark(Geometry data) {
        return new WinPath { Data = data, Width = 10, Height = 10, StrokeThickness = 1, Stretch = Stretch.None,
            HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
    }
    static readonly Geometry MaximizeGeometry = Geometry.Parse("M0.5,0.5 H9.5 V9.5 H0.5 Z");
    static readonly Geometry RestoreGeometry = Geometry.Parse("M0.5,2.5 H7.5 V9.5 H0.5 Z M2.5,2.5 V0.5 H9.5 V7.5 H7.5");
    void CaptionState() {
        if (maximizeButton == null) return;
        bool max = WindowState == WindowState.Maximized;
        maximizeMark.Data = max ? RestoreGeometry : MaximizeGeometry;
        string name = T(max ? "windowRestore" : "windowMaximize");
        maximizeButton.ToolTip = name; AutomationProperties.SetName(maximizeButton,name);
    }
    void ToggleMaximize() { WindowState = WindowState == WindowState.Maximized ? WindowState.Normal : WindowState.Maximized; }
    void PaintMaximize(bool hover,bool pressed) {
        if (maximizeButton == null) return;
        if (pressed) maximizeButton.Background = P("Edge");
        else if (hover) maximizeButton.Background = P("Hover");
        else maximizeButton.ClearValue(Control.BackgroundProperty);
        if (hover || pressed) maximizeButton.Foreground = P("Ink"); else maximizeButton.ClearValue(Control.ForegroundProperty);
    }

    void Seam(FrameworkElement surface) {
        SizeChangedEventHandler cut = delegate {
            double w = surface.ActualWidth, h = surface.ActualHeight, r = Math.Min(Tokens.Number("shape.seam.radius"),Math.Min(w,h) / 2);
            if (w <= 0 || h <= 0) return;
            var figure = new PathFigure { StartPoint = new Point(0,r), IsClosed = true, IsFilled = true };
            figure.Segments.Add(new ArcSegment(new Point(r,0),new Size(r,r),0,false,SweepDirection.Clockwise,false));
            figure.Segments.Add(new LineSegment(new Point(w,0),false));
            figure.Segments.Add(new LineSegment(new Point(w,h),false));
            figure.Segments.Add(new LineSegment(new Point(0,h),false));
            var shape = new PathGeometry(); shape.Figures.Add(figure); shape.Freeze();
            surface.Clip = shape;
        };
        surface.SizeChanged += cut;
    }

    [StructLayout(LayoutKind.Sequential)] struct Rect32 { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] struct MonitorInfo { public int Size; public Rect32 Monitor; public Rect32 Work; public int Flags; }
    [DllImport("user32.dll")] [return: MarshalAs(UnmanagedType.Bool)] static extern bool GetWindowRect(IntPtr hwnd,out Rect32 rect);
    [DllImport("user32.dll")] static extern IntPtr MonitorFromWindow(IntPtr hwnd,int flags);
    [DllImport("user32.dll")] [return: MarshalAs(UnmanagedType.Bool)] static extern bool GetMonitorInfo(IntPtr monitor,ref MonitorInfo info);
}
}
