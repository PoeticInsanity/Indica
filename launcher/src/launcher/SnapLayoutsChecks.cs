// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Linq;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    [DllImport("user32.dll",EntryPoint = "SendMessageW")] static extern IntPtr SendFrameMessage(IntPtr hwnd,int msg,IntPtr wParam,IntPtr lParam);
    [DllImport("user32.dll",EntryPoint = "GetWindowLongPtrW")] static extern IntPtr FrameStyle(IntPtr hwnd,int index);
    [DllImport("user32.dll",EntryPoint = "GetPropW",CharSet = CharSet.Unicode)] static extern IntPtr FrameProperty(IntPtr hwnd,string name);
    [DllImport("user32.dll",EntryPoint = "IsWindowVisible")] [return: MarshalAs(UnmanagedType.Bool)] static extern bool FrameShown(IntPtr hwnd);
    const int StyleSysMenu = 0x00080000, StyleMaximizeBox = 0x00010000, StyleSizing = 0x00040000, HitCaption = 2, HitClient = 1;

    internal static void SnapLayoutsChecks(string home) {
        UiContext();
        bool still = Motion.Still;
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("snapLayouts: " + what); };
        int cases = 0;
        try {
            var shell = new Shell(home,new Preferences { onboarded = true, language = "en" },true) {
                ShowActivated = false, ShowInTaskbar = false, WindowStartupLocation = WindowStartupLocation.Manual, Left = 40, Top = 40, Width = 1280, Height = 800 };
            var toldInTime = LeavesTheTaskbar(shell);
            shell.Show();
            try {
                need(toldInTime(),"main window: Windows told before it shows that it is never a full-screen program");
                PumpUntil(() => shell.maximizeButton != null && shell.maximizeButton.IsVisible && shell.maximizeButton.ActualWidth > 0,10000,"the main window's caption buttons");
                Func<string,Color> tone = key => ((SolidColorBrush)shell.Resources[key]).Color;
                cases += SnapCase(shell,shell.FrameSnap,shell.closeButton,tone("CaptionWash"),tone("CaptionPress"),
                    () => shell.maximizeButton,() => AutomationName(shell.maximizeButton),shell.T("windowMaximize"),shell.T("windowRestore"),"main window",need);
            } finally { shell.Close(); }

            foreach (bool dark in new[]{true,false}) {
                var glass = new GlassWindow(dark,"Coroq: snap",ResizeMode.CanResize) {
                    ShowActivated = false, ShowInTaskbar = false, WindowStartupLocation = WindowStartupLocation.Manual, Left = 60, Top = 60, Width = 820, Height = 520,
                    Content = new Border() };
                toldInTime = LeavesTheTaskbar(glass);
                glass.Show();
                try {
                    need(toldInTime(),"glass window: Windows told before it shows that it is never a full-screen program");
                    PumpUntil(() => glass.Snap.Button != null && glass.Snap.Button.IsVisible && glass.Snap.Button.ActualWidth > 0,10000,"the glass window's caption buttons");
                    var frame = (GlassFrame)VisualTreeHelper.GetChild(glass,0);
                    var close = Logical(frame).OfType<Button>().Last();
                    var pal = new Palette(dark);
                    cases += SnapCase(glass,glass.Snap,close,pal["Hover"],pal["Edge"],() => glass.Snap.Button,() => AutomationName(glass.Snap.Button),
                        GlassFrame.Words.Maximize,GlassFrame.Words.Restore,"glass window (" + (dark ? "dark" : "light") + ")",need);
                } finally { glass.Close(); }
            }

            var fixedSize = new GlassWindow(true,"Coroq: fixed") { ShowActivated = false, ShowInTaskbar = false, Width = 500, Height = 300, Content = new Border() };
            fixedSize.Show();
            try {
                PumpUntil(() => fixedSize.IsLoaded,10000,"the fixed window");
                var hwnd = new WindowInteropHelper(fixedSize).Handle;
                var corner = fixedSize.PointToScreen(new Point(fixedSize.ActualWidth - 70,20));
                need(fixedSize.Snap.Button == null && HitAt(hwnd,corner) != MaximizeHit.Maximize,"a window that cannot be maximized never answers the maximize button");
                cases++;
            } finally { fixedSize.Close(); }
        } finally { Motion.Still = still; }
        Console.WriteLine("snapLayouts: " + cases + " windows answer HTMAXBUTTON over their own maximize button, with and without the system menu style (Mica), restored and maximized;"
            + " hover and press painted from the non-client messages, a click on release toggles; the caption around it stays HTCAPTION, the close button HTCLIENT;"
            + " Windows is told before each shows, and while maximized, to keep the taskbar above it");
    }

    static bool LeftToTheTaskbar(IntPtr hwnd) { return FrameProperty(hwnd,WindowFrame.NeverFullScreen) == new IntPtr(1); }
    static Func<bool> LeavesTheTaskbar(Window window) {
        bool told = false;
        window.SourceInitialized += delegate {
            var hwnd = new WindowInteropHelper(window).Handle;
            told = !FrameShown(hwnd) && LeftToTheTaskbar(hwnd);
        };
        return () => told;
    }

    static string AutomationName(Button b) { return b == null ? null : System.Windows.Automation.AutomationProperties.GetName(b); }

    static int HitAt(IntPtr hwnd,Point screen) {
        long packed = ((long)(short)Math.Round(screen.Y) << 16) | ((long)(short)Math.Round(screen.X) & 0xFFFF);
        return SendFrameMessage(hwnd,MaximizeHit.HitTest,IntPtr.Zero,new IntPtr(packed)).ToInt32();
    }

    static int SnapCase(Window window,MaximizeHit hit,Button close,Color hover,Color press,Func<Button> maximize,Func<string> name,string maximizeName,string restoreName,
            string who,Action<bool,string> need) {
        var hwnd = new WindowInteropHelper(window).Handle;
        need(hwnd != IntPtr.Zero && maximize() != null && hit.Button == maximize(),who + ": the maximize button is bound");
        long style = FrameStyle(hwnd,-16).ToInt64();
        need((style & StyleMaximizeBox) != 0 && (style & StyleSizing) != 0,who + ": WS_MAXIMIZEBOX and WS_THICKFRAME set (0x" + style.ToString("X") + ")");
        Func<Button,Color?> fill = b => { var s = b.Background as SolidColorBrush; return s == null ? (Color?)null : s.Color; };
        Func<Button,Point> middle = b => b.PointToScreen(new Point(b.ActualWidth / 2,b.ActualHeight / 2));
        foreach (bool menu in new[]{true,false}) {
            WindowFrame.SystemMenu(hwnd,menu);
            long now = FrameStyle(hwnd,-16).ToInt64();
            string how = who + (menu ? " with WS_SYSMENU" : " without WS_SYSMENU");
            need(((now & StyleSysMenu) != 0) == menu && (now & StyleMaximizeBox) != 0,how + ": the style as asked (0x" + now.ToString("X") + ")");
            need(window.WindowState == WindowState.Normal,how + ": restored at the start");

            var button = maximize();
            int answer = HitAt(hwnd,middle(button));
            need(answer == MaximizeHit.Maximize,how + ": HTMAXBUTTON over the maximize button (" + answer + ")");
            need(hit.Hover && !hit.Pressed && fill(button) == hover,how + ": the hover shown while Windows owns the hit test");
            var edge = button.PointToScreen(new Point(2,SystemParameters.WindowResizeBorderThickness.Top + 1));
            need(HitAt(hwnd,edge) == MaximizeHit.Maximize,how + ": HTMAXBUTTON just under the sizing border");
            var bar = window.PointToScreen(new Point(window.ActualWidth / 2,20));
            int caption = HitAt(hwnd,bar);
            need(caption == HitCaption && !hit.Hover && fill(button) != hover,how + ": the title bar beside it HTCAPTION, the hover gone (" + caption + ")");
            int onClose = HitAt(hwnd,middle(close));
            need(onClose == HitClient,how + ": the close button stays a client button (" + onClose + ")");

            HitAt(hwnd,middle(button));
            SendFrameMessage(hwnd,MaximizeHit.Leave,IntPtr.Zero,IntPtr.Zero);
            need(!hit.Hover && fill(button) != hover,how + ": WM_NCMOUSELEAVE clears the hover");

            HitAt(hwnd,middle(button));
            SendFrameMessage(hwnd,MaximizeHit.LeftDown,new IntPtr(MaximizeHit.Maximize),IntPtr.Zero);
            need(hit.Pressed && fill(button) == press && window.WindowState == WindowState.Normal,how + ": pressed shown, nothing toggled on the press");
            SendFrameMessage(hwnd,MaximizeHit.LeftUp,new IntPtr(MaximizeHit.Maximize),IntPtr.Zero);
            PumpUntil(() => window.WindowState == WindowState.Maximized,5000,how + ": maximized on release");
            PumpUntil(() => maximize() != null && maximize().IsVisible && maximize().ActualWidth > 0,5000,how + ": the button after maximizing");
            need(name() == restoreName,how + ": the button says " + restoreName + " (" + name() + ")");
            need(LeftToTheTaskbar(hwnd),how + ": maximized, still not a full-screen program for Windows");

            button = maximize();
            var top = button.PointToScreen(new Point(button.ActualWidth / 2,1));
            need(HitAt(hwnd,top) == MaximizeHit.Maximize,how + ": maximized, HTMAXBUTTON up to the screen's edge");
            HitAt(hwnd,middle(button));
            SendFrameMessage(hwnd,MaximizeHit.LeftDown,new IntPtr(MaximizeHit.Maximize),IntPtr.Zero);
            HitAt(hwnd,window.PointToScreen(new Point(window.ActualWidth / 2,20)));
            SendFrameMessage(hwnd,MaximizeHit.LeftUp,new IntPtr(MaximizeHit.Maximize),IntPtr.Zero);
            need(window.WindowState == WindowState.Maximized && !hit.Pressed,how + ": a press dragged off the button does nothing on release");

            HitAt(hwnd,middle(maximize()));
            SendFrameMessage(hwnd,MaximizeHit.LeftDown,new IntPtr(MaximizeHit.Maximize),IntPtr.Zero);
            SendFrameMessage(hwnd,MaximizeHit.LeftUp,new IntPtr(MaximizeHit.Maximize),IntPtr.Zero);
            PumpUntil(() => window.WindowState == WindowState.Normal,5000,how + ": restored on the second click");
            PumpUntil(() => maximize() != null && maximize().IsVisible && maximize().ActualWidth > 0,5000,how + ": the button after restoring");
            need(name() == maximizeName,how + ": the button says " + maximizeName + " again (" + name() + ")");
            SendFrameMessage(hwnd,MaximizeHit.Leave,IntPtr.Zero,IntPtr.Zero);
        }
        WindowFrame.SystemMenu(hwnd,true);
        return 1;
    }
}
}
