// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Shell;

namespace Coroq {
internal sealed partial class Shell {
    const int DpiChangedMessage = 0x02E0;
    static readonly string[] TextSizePages = { "library","details","settings-general","settings-storage","settings-about","help" };

    void LayWindow(Size window) {
        See(window); Draw();
        for (int pass = 0; pass < 2; pass++) { root.Measure(window); root.Arrange(new Rect(window)); root.UpdateLayout(); }
    }
    static bool Near(double a,double b,double by = 0.01) { return Math.Abs(a - b) <= by; }
    Rect InWindow(FrameworkElement part) {
        var at = part.TransformToAncestor(root).TransformBounds(new Rect(part.RenderSize));
        return new Rect(at.X * zoom,at.Y * zoom,at.Width * zoom,at.Height * zoom);
    }

    internal static void TextSizeChecks(string home) {
        UiContext();
        bool still = Motion.Still; var probe = WindowFit.AreaProbe;
        Motion.Still = true;
        int seen = 0;
        Action<bool,string> need = (ok,what) => { seen++; if (!ok) throw new InvalidOperationException("textSize: " + what); };
        try {
            TextSizeRule(home,need);
            foreach (string code in Locale.Codes) TextSizeChoice(home,code,need);
            TextSizePagesFit(home,need);
            TextSizeWindows(need);
            TextSizeLive(home,need);
        } finally { Motion.Still = still; WindowFit.AreaProbe = probe; TextSize.Choose("small"); }
        Console.WriteLine("textSize: " + seen + " checks: three sizes kept and applied at once in " + Locale.Codes.Length + " languages, " + TextSizePages.Length
            + " pages whole in " + PageSizes.Length + " windows with Play in sight, held back where the window is small, the windows beside it, the notes and the menus the same");
    }
    static void TextSizeRule(string home,Action<bool,string> need) {
        need(new Preferences().textSize == "small" && TextSize.Of("small") == 1 && TextSize.Of("medium") == 1.15 && TextSize.Of("large") == 1.3,"the three sizes, the small one first");
        foreach (string odd in new[]{ null,"","huge","Large" }) need(TextSize.Clean(odd) == "small" && TextSize.Of(odd) == 1,"\u00AB" + odd + "\u00BB read as " + TextSize.Clean(odd));
        foreach (var window in PageSizes.Concat(new[]{ new Size(700,400), new Size(1109,630) })) foreach (string name in TextSize.Names) {
            double at = TextSize.In(TextSize.Of(name),window);
            need(at >= 1 && at <= TextSize.Of(name),name + " in " + window + ": " + at);
            need(at == 1 || window.Width / at > TextSize.Least.Width - 0.01 && window.Height / at > TextSize.Least.Height - 0.01,name + " in " + window + " leaves " + window.Width / at + " by " + window.Height / at);
            need(at == TextSize.Of(name) || window.Width / TextSize.Of(name) < TextSize.Least.Width || window.Height / TextSize.Of(name) < TextSize.Least.Height,name + " in " + window + " held back at " + at);
        }
        need(TextSize.In(1.3,new Size(1280,800)) == 1.3 && TextSize.In(1.3,new Size(853,485)) == 1,"whole in the first window, none in the smallest");
        string folder = Path.Combine(home,"text-size"); Directory.CreateDirectory(folder);
        need(TextSize.Kept(folder) == 1,"no settings yet");
        foreach (string name in TextSize.Names) {
            var p = new Preferences { textSize = name }; p.Write(folder);
            need(Preferences.Load(folder).textSize == name && TextSize.Kept(folder) == TextSize.Of(name),name + " written, then read back");
        }
        File.WriteAllText(Path.Combine(folder,"settings"),File.ReadAllText(Path.Combine(folder,"settings")).Replace("\"textSize\":\"large\"","\"textSize\":\"enormous\""));
        need(Preferences.Load(folder).textSize == "small" && TextSize.Kept(folder) == 1,"an unknown size read as the small one");
        File.WriteAllText(Path.Combine(folder,"settings"),"{");
        need(TextSize.Kept(folder) == 1,"settings that cannot be read");
    }
    static void TextSizeChoice(string home,string code,Action<bool,string> need) {
        var shell = new Shell(home,new Preferences { onboarded = true, language = code },true) { page = "settings", section = "general" };
        foreach (var window in new[]{ new Size(1280,800), new Size(960,620), new Size(853,485) }) {
            shell.prefs.textSize = "small"; shell.LayWindow(window);
            need(shell.zoom == 1 && shell.view == window && shell.root.LayoutTransform == Transform.Identity && !shell.Resources.Contains("TextZoom") && shell.frameChrome.CaptionHeight == TopBarHeight,
                code + ": nothing changes at the small size");
            foreach (int pick in new[]{ 2,1,0 }) {
                string where = code + ", " + window + ", " + TextSize.Names[pick];
                var box = Below<ComboBox>(shell.sectionHost).Single(b => NameOf(b) == shell.T("textSize"));
                need(box.Items.Cast<ComboBoxItem>().Select(i => (string)i.Content).SequenceEqual(new[]{ shell.T("textSmall"), shell.T("textMedium"), shell.T("textLarge") }),where + ": the three names");
                box.SelectedIndex = pick;
                double at = TextSize.In(TextSize.Of(TextSize.Names[pick]),window);
                need(shell.prefs.textSize == TextSize.Names[pick] && Near(TextSize.Chosen,TextSize.Of(TextSize.Names[pick])),where + ": kept as " + shell.prefs.textSize);
                need(Near(shell.zoom,at) && Near(shell.root.LayoutTransform.Value.M11,at) && Near(shell.root.LayoutTransform.Value.M22,at),where + ": drawn at " + shell.root.LayoutTransform.Value.M11 + ", not " + at);
                need(Near(shell.view.Width * at,window.Width) && Near(shell.view.Height * at,window.Height) && Near(shell.frameChrome.CaptionHeight,TopBarHeight * at),where + ": the window and its bar");
                need((shell.Resources["TextZoom"] as Transform ?? Transform.Identity).Value.M11 == shell.root.LayoutTransform.Value.M11,where + ": the notes and the menus");
                shell.root.Measure(window); shell.root.Arrange(new Rect(window)); shell.root.UpdateLayout();
                bool held = at < TextSize.Of(TextSize.Names[pick]);
                need((shell.textSizeRow.Note.Visibility == Visibility.Visible) == held && shell.TextHeld == held && shell.textSizeRow.Note.Text == shell.T("textSizeHeld"),where + ": what holds it back " + (held ? "is not said" : "is said"));
                NeedFit(shell.sectionHost,where,need);
            }
        }
    }
    static IEnumerable<string> SizesIn(Size window) {
        return TextSize.Names.Where(n => TextSize.Of(n) > 1).GroupBy(n => TextSize.In(TextSize.Of(n),window)).Where(g => g.Key > 1).Select(g => g.First());
    }
    static void TextSizePagesFit(string home,Action<bool,string> need) {
        foreach (string code in Locale.Codes) foreach (var window in code == "fr" || code == "de" || code == "ru" ? PageSizes : PageSizes.Take(2)) foreach (string name in SizesIn(window)) {
            var shell = new Shell(home,new Preferences { onboarded = true, language = code, textSize = name },true);
            foreach (string at in TextSizePages) {
                string where = code + ", " + name + ", " + window + ", " + at;
                Demo.Fill(shell.prefs);
                var parts = at.Split('-');
                shell.page = parts[0]; if (parts.Length > 1) shell.section = parts[1];
                shell.current = shell.prefs.library[0]; shell.detailsTab = "overview";
                shell.LayWindow(window);
                need(Near(shell.root.ActualWidth * shell.zoom,window.Width,1) && Near(shell.root.ActualHeight * shell.zoom,window.Height,1),where + ": " + shell.root.ActualWidth + " by " + shell.root.ActualHeight + " at " + shell.zoom);
                var close = shell.InWindow(shell.closeButton);
                need(Near(close.Right,window.Width,1) && Near(close.Top,0,1) && Near(close.Width,CaptionWidth * shell.zoom,1),where + ": the close button at " + close);
                foreach (var item in shell.navigation.Values.Where(i => i.ActualHeight > 0 && i.IsDescendantOf(shell.root)))
                    need(shell.InWindow(item).Bottom <= window.Height + 0.5 || Above<ScrollViewer>(item) != null,where + ": " + NameOf(item) + " at " + shell.InWindow(item));
                if (at == "details" || at == "library") {
                    var play = Below<PlaySplit>(shell.stage).First();
                    var seat = shell.InWindow(play);
                    need(seat.Height > 0 && seat.Top >= 0 && seat.Bottom <= window.Height && seat.Left >= 0 && seat.Right <= window.Width,where + ": Play at " + seat);
                    need(Overflows(play).Count == 0,where + ": " + String.Join(" | ",Overflows(play).Take(3)));
                } else if (at.StartsWith("settings",StringComparison.Ordinal)) NeedFit(shell.sectionHost,where,need);
            }
        }
    }
    static T Above<T>(DependencyObject part) where T : DependencyObject {
        for (var up = VisualTreeHelper.GetParent(part); up != null; up = VisualTreeHelper.GetParent(up)) { var hit = up as T; if (hit != null) return hit; }
        return null;
    }
    static void TextSizeWindows(Action<bool,string> need) {
        var areas = new[]{ new Rect(0,0,2560,1392), new Rect(0,0,1280,672), new Rect(0,0,1024,592), new Rect(0,0,853,485) };
        foreach (string code in new[]{ "de","ru" }) foreach (var area in areas) foreach (string name in SizesIn(area.Size).DefaultIfEmpty("large").Concat(area == areas[0] ? new[]{ "small" } : new string[0])) {
            WindowFit.AreaProbe = () => area;
            TextSize.Choose(name);
            var words = new Locale(code);
            double by = TextSize.In(TextSize.Of(name),area.Size);
            var import = new ImportWindow.View(words,true); import.Show(1830L << 20,4210L << 20);
            var refusal = FolderWindow(true);
            refusal.Content = RefusalPanel(new FolderIssue("cache",@"D:\Coroq\cache","folderLink",@"%LOCALAPPDATA%\Coroq\cache"),words,true,delegate {});
            var asked = GlassDialog.Build(true,GlassDialog.Tone.Question,GlassDialog.Words.Of(words.T("launcherCrashed") + "\n\n" + words.T("launcherCrashReport",@"%APPDATA%\Coroq\crash-20261220-101500.txt"),words.T("featureYes"),words.T("featureNo")));
            GlassDialog.Fitted(asked,null);
            var consent = (GlassWindow)new AgentBanner.ConsentDialog(new AgentPolicy.Ask { Language = code, Game = "Neon Harbor", Games = 3, Allowed = 5, Minutes = 12, WindowCloses = true },AgentPolicy.ConsentSeconds).View;
            var log = new GlassWindow(true,"Coroq",ResizeMode.CanResize) { Width = 1080, Height = 680, MinWidth = 760, MinHeight = 420, Content = new Border() };
            TextSize.Fit(log,null);
            var plain = new Dictionary<GlassWindow,double> { { import.Window,480 }, { asked,500 }, { consent,520 } };
            foreach (var window in new[]{ import.Window,refusal,asked,consent,log }) {
                string where = code + ", " + area.Size + ", " + name + ": \u00AB" + window.Title + "\u00BB of " + window.Width;
                window.ShowActivated = false; window.ShowInTaskbar = false; window.Topmost = false;
                window.Show(); Settle();
                try {
                    var frame = (GlassFrame)VisualTreeHelper.GetChild(window,0);
                    need(Near(window.Zoom,by) && Near(frame.LayoutTransform.Value.M11,by) && Near(WindowChrome.GetWindowChrome(window).CaptionHeight,GlassFrame.BarHeight * by),where + ": drawn at " + frame.LayoutTransform.Value.M11 + ", not " + by);
                    double wide;
                    if (plain.TryGetValue(window,out wide)) need(Math.Abs(window.ActualWidth - wide * by) <= 1,where + ": " + window.ActualWidth + " wide, not " + wide * by);
                    if (window == log) need(window.ActualWidth <= (by == 1 ? 1080 : Math.Min(1080 * by,area.Width)) + 1 && window.MinWidth <= area.Width && Near(window.MinWidth,760 * by),where + ": " + window.ActualWidth + " wide, " + window.MinWidth + " at least");
                    else need(window.ActualWidth <= area.Width && (by == 1 || window.ActualHeight <= area.Height),where + ": " + window.ActualWidth + " by " + window.ActualHeight + " in " + area.Size);
                    var bad = Overflows(frame).Concat(BrokenWords(frame)).Distinct().ToList();
                    need(bad.Count == 0,where + ": " + String.Join(" | ",bad.Take(4)));
                    foreach (var button in Below<Button>(frame).Where(b => b.ActualHeight > 0)) {
                        var at = button.TransformToAncestor(window).TransformBounds(new Rect(button.RenderSize));
                        need(at.Left >= -0.5 && at.Top >= -0.5 && at.Right <= window.ActualWidth + 0.5 && at.Bottom <= window.ActualHeight + 0.5,where + ": " + Named(button) + " at " + at);
                    }
                } finally { window.Close(); }
            }
        }
    }
    static void OtherScreen(IntPtr hwnd,double scale,Rect pixels) {
        var to = new Rect32 { Left = (int)pixels.Left, Top = (int)pixels.Top, Right = (int)pixels.Right, Bottom = (int)pixels.Bottom };
        var memory = Marshal.AllocHGlobal(Marshal.SizeOf(typeof(Rect32)));
        try {
            Marshal.StructureToPtr(to,memory,false);
            int dots = (int)(96 * scale);
            SendFrameMessage(hwnd,DpiChangedMessage,new IntPtr(dots << 16 | dots),memory);
        } finally { Marshal.FreeHGlobal(memory); }
    }
    static void TextSizeLive(string home,Action<bool,string> need) {
        var area = new Rect(0,0,2560,1392);
        WindowFit.AreaProbe = () => area;
        var shell = new Shell(home,new Preferences { onboarded = true, language = "en", textSize = "large" },true) {
            ShowActivated = false, ShowInTaskbar = false, WindowStartupLocation = WindowStartupLocation.Manual, Left = 40, Top = 40, Width = 1280, Height = 800, page = "settings", section = "general" };
        shell.Draw(); shell.Show();
        try {
            PumpUntil(() => shell.maximizeButton != null && shell.maximizeButton.IsVisible && shell.maximizeButton.ActualWidth > 0,10000,"textSize: the window");
            var hwnd = new WindowInteropHelper(shell).Handle;
            Func<double,double,int> hit = (x,y) => HitAt(hwnd,shell.PointToScreen(new Point(x,y)));
            Action<double,string> at = (scale,when) => {
                need(Near(shell.zoom,scale) && Near(shell.root.LayoutTransform.Value.M11,scale) && Near(shell.root.ActualWidth * scale,shell.ActualWidth,1) && Near(shell.view.Width * scale,shell.ActualWidth),
                    when + ": " + shell.zoom + " in " + shell.ActualWidth + " by " + shell.ActualHeight + ", the page " + shell.root.ActualWidth);
                need(shell.TextHeld == scale < TextSize.Of(shell.prefs.textSize) && (shell.textSizeRow.Note.Visibility == Visibility.Visible) == shell.TextHeld,when + ": what holds it back");
                double middle = shell.ActualWidth / 2, bar = TopBarHeight * scale + shell.frameChrome.ResizeBorderThickness.Top;
                need(hit(middle,bar - 2) == HitCaption && hit(middle,bar + 2) == HitClient,when + ": the title bar ends at " + bar + ", " + hit(middle,bar - 2) + " above and " + hit(middle,bar + 2) + " under");
                var button = shell.maximizeButton;
                need(HitAt(hwnd,button.PointToScreen(new Point(button.ActualWidth / 2,button.ActualHeight - 2))) == MaximizeHit.Maximize,when + ": the maximize button down to its foot");
            };
            at(1.3,"at the start");
            shell.Width = 960; shell.Height = 620; Settle();
            at(960 / TextSize.Least.Width,"made small");
            shell.Width = 1280; shell.Height = 800; Settle();
            at(1.3,"made large again");
            area = new Rect(0,0,853,485); WindowFit.Keep(shell); Settle();
            at(1,"on a screen of 853 by 485");
            need(shell.ActualWidth <= 854 && shell.ActualHeight <= 486,"that screen holds it: " + shell.ActualWidth + " by " + shell.ActualHeight);
            area = new Rect(0,0,2560,1392); shell.Width = 1280; shell.Height = 800; Settle();
            at(1.3,"back on the large screen");
            shell.WindowState = WindowState.Maximized; Settle();
            need(Near(shell.zoom,TextSize.In(1.3,new Size(shell.ActualWidth,shell.ActualHeight))),"maximized: " + shell.zoom);
            shell.WindowState = WindowState.Normal; Settle();

            var box = Below<ComboBox>(shell.sectionHost).Single(b => NameOf(b) == shell.T("textSize"));
            box.IsDropDownOpen = true; Settle();
            var list = (FrameworkElement)((Popup)box.Template.FindName("PART_Popup",box)).Child;
            Func<FrameworkElement,double> wide = e => e.PointToScreen(new Point(e.ActualWidth,0)).X - e.PointToScreen(new Point()).X;
            double pixels = VisualTreeHelper.GetDpi(shell).DpiScaleX;
            need(Math.Abs(wide(list) / list.ActualWidth / pixels - 1.3) < 0.02 && wide(list) >= wide(box) - 1,"the open list: " + wide(list) + " on the screen for " + list.ActualWidth);
            box.IsDropDownOpen = false; Settle();
            var tip = new ToolTip { Content = "A note", PlacementTarget = box, IsOpen = true }; Settle();
            need(Near(tip.LayoutTransform.Value.M11,1.3),"a note: " + tip.LayoutTransform.Value.M11);
            tip.IsOpen = false;
            var menu = shell.OpenTrayMenu(); Settle();
            need(Near(menu.LayoutTransform.Value.M11,1.3),"a menu: " + menu.LayoutTransform.Value.M11);
            menu.IsOpen = false; Settle();

            OtherScreen(hwnd,1.5,new Rect(60,60,1920,1200)); Settle();
            need(Near(VisualTreeHelper.GetDpi(shell).DpiScaleX,1.5),"a second screen at 150 %: " + VisualTreeHelper.GetDpi(shell).DpiScaleX);
            at(1.3,"on a second screen at 150 %");
            area = new Rect(0,0,1024,592); WindowFit.Keep(shell); Settle();
            at(TextSize.In(1.3,new Size(shell.ActualWidth,shell.ActualHeight)),"on a second screen of 1024 by 592 at 150 %");
            need(shell.ActualWidth <= 1025 && shell.ActualHeight <= 593,"that screen holds it: " + shell.ActualWidth + " by " + shell.ActualHeight);
            OtherScreen(hwnd,1,new Rect(60,60,1280,800)); area = new Rect(0,0,2560,1392); Settle();
            at(1.3,"back on the first screen");

            box = Below<ComboBox>(shell.sectionHost).Single(b => NameOf(b) == shell.T("textSize"));
            box.SelectedIndex = 0; Settle();
            box = Below<ComboBox>(shell.sectionHost).Single(b => NameOf(b) == shell.T("textSize"));
            at(1,"the small size taken");
            tip = new ToolTip { Content = "A note", PlacementTarget = box, IsOpen = true }; Settle();
            need(tip.LayoutTransform.Value.IsIdentity,"a note at the small size: " + tip.LayoutTransform.Value.M11);
            tip.IsOpen = false; Settle();
        } finally { shell.Close(); }
    }
}
}
