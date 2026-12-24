// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Windows;
using System.Windows.Threading;

namespace Coroq {
internal static class WindowFitChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("windowFit: " + what); }
    static void Pump() {
        var frame = new DispatcherFrame();
        Dispatcher.CurrentDispatcher.BeginInvoke(DispatcherPriority.ApplicationIdle,new Action(delegate { frame.Continue = false; }));
        Dispatcher.PushFrame(frame);
    }

    internal static void Run() {
        var before = WindowFit.AreaProbe;
        var areas = new[]{ new Rect(0,0,2560,1392), new Rect(0,0,1280,672), new Rect(0,0,1097,569), new Rect(0,0,1093,574), new Rect(0,0,960,492), new Rect(0,48,853,485), new Rect(-1097,-617,1097,569) };
        try {
            foreach (var area in areas) {
                WindowFit.AreaProbe = () => area;
                var size = WindowFit.Within(880,660);
                Need(size.Width == Math.Min(880,area.Width) && size.Height == Math.Min(660,area.Height),area + ": a first size of " + size);
                foreach (var start in new[]{ size, new Size(880,660) }) {
                    var window = new GlassWindow(true,"Coroq",ResizeMode.CanMinimize) { Width = start.Width, Height = start.Height, MinHeight = 400, ShowActivated = false, ShowInTaskbar = false,
                        Left = area.Left + (area.Width - start.Width) / 2, Top = area.Top + (area.Height - start.Height) / 2 };
                    try {
                        window.Show(); Pump();
                        WindowFit.Keep(window); Pump();
                        var at = new Rect(window.Left,window.Top,window.ActualWidth,window.ActualHeight);
                        Need(at.Left >= area.Left - 1 && at.Top >= area.Top - 1 && at.Right <= area.Right + 1 && at.Bottom <= area.Bottom + 1,area + ": a window of " + start + " at " + at);
                        Need(Math.Abs(at.Width - size.Width) <= 1 && Math.Abs(at.Height - size.Height) <= 1,area + ": a window of " + start + " made " + at.Size);
                    } finally { window.Close(); }
                }
            }
        } finally { WindowFit.AreaProbe = before; }
        Console.WriteLine("windowFit: a window of 880 by 660 whole in " + areas.Length + " screens, down to 853 by 485");
    }
}
}
