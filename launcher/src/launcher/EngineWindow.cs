// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;

namespace Coroq {
internal static class EngineWindow {
    const int Restore = 9, Edge = 16;
    struct Bounds { internal int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr window,int command);
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr window);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window,out Bounds bounds);

    internal static bool Show() {
        if (Product.TestHeadless) return false;
        foreach (int id in CliExtras.Engines()) {
            try {
                using (var engine = Process.GetProcessById(id)) {
                    if (engine.MainWindowHandle == IntPtr.Zero) continue;
                    if (IsIconic(engine.MainWindowHandle)) ShowWindow(engine.MainWindowHandle,Restore);
                    return SetForegroundWindow(engine.MainWindowHandle);
                }
            } catch (ArgumentException) {} catch (InvalidOperationException) {} catch (Win32Exception) {}
        }
        return false;
    }
    internal static bool Hides(IntPtr window) {
        IntPtr front = GetForegroundWindow();
        Bounds over, under;
        return front != IntPtr.Zero && front != window && GetWindowRect(front,out over) && GetWindowRect(window,out under) && Hides(over.Left,over.Top,over.Right,over.Bottom,under.Left,under.Top,under.Right,under.Bottom);
    }
    internal static bool Hides(int left,int top,int right,int bottom,int underLeft,int underTop,int underRight,int underBottom) {
        return left - Edge <= underLeft && top - Edge <= underTop && right + Edge >= underRight && bottom + Edge >= underBottom;
    }
}
}
