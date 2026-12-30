// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Interop;
using Forms = System.Windows.Forms;

namespace Coroq {
internal struct UpdateActivity {
    internal bool Game, Benchmark, Warmup, Working;
    internal bool Busy { get { return Game || Benchmark || Warmup || Working; } }
}

internal sealed partial class Shell {
    Forms.NotifyIcon tray;

    UpdateActivity UpdateWork { get {
        return new UpdateActivity { Game = playing && bench == null, Benchmark = playing && bench != null,
            Warmup = warmGame != null || warmQueue.Count > 0, Working = beside || (working && !playing) || repairs.Busy };
    } }
    internal static string StartMinimizedPath { get { return Path.Combine(Updater.Root,"start-minimized"); } }
    bool StartMinimized() {
        return UpdateStore.Current.TakeMinimized(Product.Version,DateTime.UtcNow);
    }

    void TrayStart() {
        if (tray != null) return;
        tray = new Forms.NotifyIcon { Text = TrayText(), Visible = true };
        try { tray.Icon = System.Drawing.Icon.ExtractAssociatedIcon(System.Reflection.Assembly.GetExecutingAssembly().Location); } catch (Exception e) { if (!(e is ArgumentException || e is IOException)) throw; }
        tray.MouseUp += (s,e) => { if (e.Button == Forms.MouseButtons.Right) Dispatcher.BeginInvoke(new Action(delegate { Guard(delegate { OpenTrayMenu(); }); })); };
        tray.DoubleClick += delegate { Dispatcher.BeginInvoke(new Action(BringBack)); };
        tray.BalloonTipClicked += delegate { Dispatcher.BeginInvoke(new Action(BringBack)); };
        Closed += delegate { if (tray != null) { tray.Visible = false; tray.Dispose(); tray = null; } };
    }
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] static extern IntPtr SetActiveWindow(IntPtr window);
    [DllImport("user32.dll",EntryPoint = "GetForegroundWindow")] static extern IntPtr ForegroundWindow();
    const int WmActivate = 6;
    ContextMenu TrayMenu() {
        var menu = new ContextMenu { Resources = Resources, Placement = PlacementMode.MousePoint };
        Action<string,Action> add = (word,act) => {
            var item = new MenuItem { Header = T(word) };
            item.Click += delegate { Dispatcher.BeginInvoke(act); };
            menu.Items.Add(item);
        };
        add("trayOpen",BringBack); add("trayQuit",Close);
        return menu;
    }
    ContextMenu OpenTrayMenu() {
        var owner = new WindowInteropHelper(this).Handle;
        bool foreground = ForegroundWindow() == owner || SetForegroundWindow(owner);
        var menu = TrayMenu();
        menu.IsOpen = true;
        var over = PresentationSource.FromVisual(menu) as HwndSource;
        if (over == null) return menu;
        over.AddHook(delegate(IntPtr window,int message,IntPtr w,IntPtr l,ref bool handled) {
            if (message == WmActivate && (w.ToInt64() & 0xFFFF) == 0) Dispatcher.BeginInvoke(new Action(delegate { menu.IsOpen = false; }));
            return IntPtr.Zero;
        });
        if (foreground && !SetForegroundWindow(over.Handle)) SetActiveWindow(over.Handle);
        return menu;
    }
    const int TrayTextMost = 63;
    string TrayText() {
        var g = playing ? playGame : warmGame;
        string tone, note = g == null ? null : GameNote(g,out tone), said = note == null ? ProductNames.Product : ProductNames.Product + "\n" + locale.Listed(g.Title,note);
        return said.Length <= TrayTextMost ? said : ProductNames.Product + "\n" + (note.Length <= TrayTextMost - 6 ? note : note.Substring(0,TrayTextMost - 6));
    }
    void BringBack() {
        if (WindowState == WindowState.Minimized) WindowState = WindowState.Normal;
        Show(); Activate();
    }

    internal static readonly string[] StartOptions = {"--minimized","--tray"};
    internal static string StartAs;
    internal const string ShowRequest = "show.request";
    internal static bool AskShow(string home,Func<bool> closed = null) {
        string request = Path.Combine(home,ShowRequest);
        try {
            File.WriteAllText(request,"show");
            for (int i = 0; i < (closed == null ? 30 : 300); i++) {
                System.Threading.Thread.Sleep(100);
                if (!File.Exists(request)) return true;
                if (closed != null && closed()) break;
            }
            File.Delete(request);
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        return false;
    }
    void ShowRequested() {
        string request = Path.Combine(home,ShowRequest);
        if (!File.Exists(request)) return;
        try { File.Delete(request); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        BringBack();
    }

    void ClearNoticeIfApplied() {
        if (!demo) UpdateStore.Current.ClearNotice(Product.Version);
    }
}
}
