// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Media;

namespace Coroq {
internal static class WindowFit {
    internal static Func<Rect> AreaProbe;

    internal static Size Within(double width,double height) {
        var area = AreaProbe != null ? AreaProbe() : SystemParameters.WorkArea;
        return area.Width > 0 && area.Height > 0 ? new Size(Math.Min(width,area.Width),Math.Min(height,area.Height)) : new Size(width,height);
    }
    internal static Size Room(Window near) {
        var area = near == null ? Rect.Empty : Area(near);
        if (area.IsEmpty) area = AreaProbe != null ? AreaProbe() : SystemParameters.WorkArea;
        return area.Width > 0 && area.Height > 0 ? area.Size : new Size(Double.PositiveInfinity,Double.PositiveInfinity);
    }
    internal static Rect Inside(Rect window,Rect area) {
        double width = Math.Min(window.Width,area.Width), height = Math.Min(window.Height,area.Height);
        return new Rect(Math.Max(area.Left,Math.Min(window.Left,area.Right - width)),Math.Max(area.Top,Math.Min(window.Top,area.Bottom - height)),width,height);
    }
    static Rect Area(Window window) {
        if (AreaProbe != null) return AreaProbe();
        var handle = new WindowInteropHelper(window).Handle;
        if (handle == IntPtr.Zero) return Rect.Empty;
        var area = System.Windows.Forms.Screen.FromHandle(handle).WorkingArea;
        var dpi = VisualTreeHelper.GetDpi(window);
        return new Rect(area.Left / dpi.DpiScaleX,area.Top / dpi.DpiScaleY,area.Width / dpi.DpiScaleX,area.Height / dpi.DpiScaleY);
    }
    internal static void Keep(Window window) {
        if (window.WindowState != WindowState.Normal) return;
        var area = Area(window);
        if (area.IsEmpty || area.Width <= 0 || area.Height <= 0) return;
        var at = Inside(new Rect(window.Left,window.Top,window.ActualWidth,window.ActualHeight),area);
        if (window.MinWidth > area.Width) window.MinWidth = area.Width;
        if (window.MinHeight > area.Height) window.MinHeight = area.Height;
        if (window.ActualWidth > at.Width) window.Width = at.Width;
        if (window.ActualHeight > at.Height) window.Height = at.Height;
        if (window.Left != at.Left) window.Left = at.Left;
        if (window.Top != at.Top) window.Top = at.Top;
    }
}
}
