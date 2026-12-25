// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Threading;

namespace Coroq {
internal sealed partial class Shell {
    static void Settle() { Dispatcher.CurrentDispatcher.Invoke(new Action(delegate {}),DispatcherPriority.ContextIdle); }
    static void PressKey(Shell shell,Key key) {
        foreach (var route in new[]{ Keyboard.PreviewKeyDownEvent, Keyboard.PreviewKeyUpEvent }) {
            var source = PresentationSource.FromVisual(shell);
            if (source != null) InputManager.Current.ProcessInput(new KeyEventArgs(Keyboard.PrimaryDevice,source,Environment.TickCount,key) { RoutedEvent = route });
            Settle();
        }
    }
    static Shell KitWindow(string home,string language) {
        var shell = new Shell(home,new Preferences { onboarded = true, language = language },true) {
            ShowInTaskbar = false, WindowStartupLocation = WindowStartupLocation.Manual, Left = 40, Top = 40, Width = 1280, Height = 800 };
        if (shell.hardware == null) shell.hardware = Hardware.Sample();
        shell.Show(); shell.Activate();
        PumpUntil(() => shell.IsActive && shell.layout != null && shell.layout.ActualWidth > 0,10000,"the window of the kit's checks");
        return shell;
    }

    internal static void KitLayerChecks(string home) {
        UiContext();
        bool still = Motion.Still;
        Motion.Still = true;
        int seen = 0;
        Action<bool,string> need = (ok,what) => { seen++; if (!ok) throw new InvalidOperationException("kitLayers: " + what); };
        Func<string> at = () => { var e = Keyboard.FocusedElement as DependencyObject; return e == null ? "nothing" : e.GetType().Name + " " + NameOf(e); };
        var shell = KitWindow(home,"en");
        try {
            shell.current = shell.prefs.library[0];
            shell.Go("details",shell.current); Settle();
            Func<Button> opener = () => Below<Button>(shell.layout).First(b => NameOf(b) == shell.T("menuGame"));
            Action<string> ground = where => {
                need(shell.pageHeld == 0 && shell.overlay.Children.Count == 0,where + ": the layer is gone");
                need(shell.layout.IsHitTestVisible && KeyboardNavigation.GetTabNavigation(shell.layout) == KeyboardNavigationMode.Continue,where + ": the page is free again");
                need(opener().IsKeyboardFocused,where + ": the focus is back on the button that opened it, not on " + at());
            };
            Action<string> held = where => {
                need(!shell.layout.IsHitTestVisible && KeyboardNavigation.GetTabNavigation(shell.layout) == KeyboardNavigationMode.None,where + ": the page under it is held");
                need(shell.TopLayer.Face.IsKeyboardFocusWithin,where + ": the focus is inside, not on " + at());
            };

            int yes = 0, no = 0;
            foreach (bool danger in new[]{false,true}) {
                string kind = danger ? "a dangerous question" : "a question";
                opener().Focus(); Settle();
                need(opener().IsKeyboardFocused,"the button takes the focus");
                Action ask = delegate { shell.Ask("Title","Body","Go",delegate { yes++; },danger,delegate { no++; }); Settle(); };
                ask(); held(kind);
                need(at() == "Button " + (danger ? shell.T("cancel") : "Go"),kind + ": the focus on " + (danger ? "Cancel" : "the main button") + ", not on " + at());
                PressKey(shell,Key.F1);
                need(shell.tour == null && shell.pageHeld == 1,kind + ": the page's shortcuts are off");
                for (int i = 0; i < 5; i++) { PressKey(shell,Key.Tab); need(shell.TopLayer.Face.IsKeyboardFocusWithin,kind + ": Tab stays inside, not on " + at()); }
                yes = no = 0;
                PressKey(shell,Key.Escape);
                need(yes == 0 && no == 1,kind + ": Escape answers as Cancel does"); ground(kind + ", Escape");
                ask(); shell.Back(Keyboard.FocusedElement as UIElement); Settle();
                need(yes == 0 && no == 2,kind + ": the controller's B answers as Cancel does"); ground(kind + ", controller");
                ask(); PressKey(shell,Key.Enter);
                need(yes == (danger ? 0 : 1) && no == (danger ? 3 : 2),kind + ": Enter " + (danger ? "keeps" : "accepts")); ground(kind + ", Enter");
                ask();
                shell.RenderPage(false); Settle();
                held(kind + ", the page drawn again under it");
                PressKey(shell,Key.Escape); ground(kind + ", the page drawn again");
            }
            yes = no = 0;
            Action choice = delegate { shell.Ask("Title","Body","Go",delegate { yes++; },false,delegate { no++; },"Stay"); Settle(); };
            choice(); PressKey(shell,Key.Escape);
            need(yes == 0 && no == 0,"two answers: Escape gives neither"); ground("two answers, Escape");
            choice(); shell.Back(Keyboard.FocusedElement as UIElement); Settle();
            need(yes == 0 && no == 0,"two answers: the controller's B gives neither"); ground("two answers, controller");
            choice(); Below<Button>(shell.TopLayer.Face).First(b => NameOf(b) == "Stay").RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent)); Settle();
            need(yes == 0 && no == 1,"two answers: the second button gives its own"); ground("two answers, the second");
            var repair = new RepairRun { Read = new NvRead { Engine = "elsewhere", Holder = "Another profile" }, Found = new List<Leftovers.Found> { new Leftovers.Found { Kind = "build", Place = home, Path = System.IO.Path.Combine(home,"no such installation") } } };
            shell.RepairNext(repair); Settle(); PressKey(shell,Key.Escape);
            need(repair.LeftoversAsked && shell.pageHeld == 1,"a repair: Escape on its first question goes on to the second");
            PressKey(shell,Key.Escape);
            need(repair.Removed != null && repair.Removed.Refused && shell.pageHeld == 0 && LogicalTexts(shell.toastHost).Contains(shell.T("done")),"a repair: Escape on the second one removes nothing and ends it with its summary");

            var sheet = shell.OpenSheet("Sheet","Message");
            var field = new TextBox(); var pick = shell.Btn("Pick",delegate {},"Button");
            sheet.Body.Children.Add(field); sheet.Body.Children.Add(pick);
            int done = 0;
            sheet.Foot(shell.Btn(shell.T("cancel"),delegate { sheet.Close(); },"Ghost"),shell.Btn("Done",delegate { done++; sheet.Close(); },"Primary"));
            Settle();
            need(field.IsKeyboardFocused,"a sheet: its first field has the focus, not " + at());
            pick.Focus(); Settle();
            var pop = shell.OpenMenu(pick,false,new MenuEntry("copy","One",delegate { done += 10; }),MenuEntry.Rule,new MenuEntry("trash","Two",delegate {}) { Off = "Not now" },new MenuEntry("plus","Three",delegate {}));
            Settle();
            need(shell.pageHeld == 2 && shell.TopLayer.Face.IsKeyboardFocusWithin,"a menu over a sheet: two layers, the focus in the top one, not on " + at());
            var entries = Below<Button>(pop.Box).ToList();
            need(entries.Count == 3 && !entries[1].IsEnabled && NameOf(entries[1]) == "Two, Not now","a menu: a closed entry says why");
            PressKey(shell,Key.Down); PressKey(shell,Key.Down);
            need(entries.Any(b => b.IsEnabled && b.IsKeyboardFocused),"a menu: the arrows reach its entries, not " + at());
            PressKey(shell,Key.Escape);
            need(shell.pageHeld == 1 && sheet.Open && pick.IsKeyboardFocused,"Escape closes the top one only, the focus back in the sheet, not on " + at());
            field.Focus(); Settle(); PressKey(shell,Key.Enter);
            need(done == 1 && !sheet.Open,"Enter in a field presses the main button");
            ground("a sheet");

            foreach (bool own in new[]{true,false}) {
                var shade = new Grid(); var close = shell.Btn(shell.T("close"),delegate { shell.overlay.Children.Remove(shade); },"Ghost");
                shade.Children.Add(close);
                if (own) shade.PreviewKeyDown += (s,e) => { if (e.Key == Key.Escape) { e.Handled = true; shell.overlay.Children.Remove(shade); } };
                shell.overlay.Children.Add(shade); Settle();
                held("a layer built by hand");
                PressKey(shell,Key.Escape); ground("a layer built by hand, " + (own ? "its own Escape" : "its Close button"));
            }

            var other = new Window { Width = 200, Height = 100, ShowInTaskbar = false, WindowStartupLocation = WindowStartupLocation.Manual, Left = 20, Top = 20 };
            other.Show(); other.Activate();
            PumpUntil(() => other.IsActive && !shell.IsActive,5000,"another window in front");
            shell.Ask("Title","Body","Go",delegate {}); Settle();
            need(other.IsActive && !shell.IsActive && shell.pageHeld == 1,"a question never takes the front from another window");
            other.Close(); shell.Activate();
            PumpUntil(() => shell.IsActive,5000,"the launcher in front again"); Settle();
            held("a question asked behind another window");
            PressKey(shell,Key.Escape); ground("a question asked behind another window");
        } finally { shell.Close(); Motion.Still = still; }
        Console.WriteLine("kitLayers: " + seen + " checks: questions, sheets, menus and layers built by hand hold the page, keep the focus and give it back; Escape, Enter and the controller reach the top one only");
    }

    internal static void KitPartChecks(string home) {
        UiContext();
        bool still = Motion.Still;
        Motion.Still = true;
        int seen = 0;
        Action<bool,string> need = (ok,what) => { seen++; if (!ok) throw new InvalidOperationException("kitParts: " + what); };
        var shell = KitWindow(home,"en");
        try {
            Func<UIElement,double,Size> lay = (e,width) => {
                shell.stage.Children.Clear();
                var host = new Border { Width = width, HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Top, Child = e };
                shell.stage.Children.Add(host); shell.UpdateLayout(); Settle();
                var size = e.RenderSize; return size;
            };
            Action drop = delegate { ((Border)shell.stage.Children[0]).Child = null; };
            Func<UIElement,UIElement,Rect> place = (e,within) => e.TransformToAncestor(within).TransformBounds(new Rect(e.RenderSize));
            Action<DependencyObject,string> shaded = (top,what) => {
                var cast = Below<FrameworkElement>(top).First(e => e.Effect is DropShadowEffect);
                var fall = (DropShadowEffect)cast.Effect;
                var room = cast.Margin == new Thickness() ? ((FrameworkElement)VisualTreeHelper.GetParent(cast)).Margin : cast.Margin;
                need(room.Left >= fall.BlurRadius && room.Right >= fall.BlurRadius && room.Bottom >= fall.BlurRadius + fall.ShadowDepth,what + ": its shadow fits in its window (" + room + " for " + fall.BlurRadius + " and " + fall.ShadowDepth + ")");
            };

            var three = Enumerable.Range(1,3).Select(i => (UIElement)new Border { Width = 100, Height = 30 }).ToArray();
            foreach (string side in new[]{"left","right","middle"}) {
                var flow = new Flow(three) { Right = side == "right", Middle = side == "middle" };
                need(lay(flow,400).Height == 30,"buttons: one row when there is room, " + side);
                double left = place(three[0],flow).Left;
                need(Math.Abs(left - (side == "left" ? 0 : side == "right" ? 84 : 42)) <= 1,"buttons: " + side + " starts at " + left);
                need(place(three[1],flow).Left - place(three[0],flow).Right == 8,"buttons: 8 px between two");
                drop();
                need(lay(flow,220).Height == 68 && place(three[2],flow).Top == 38,"buttons: a second row keeps the gap, " + side);
                drop(); flow.Children.Clear();
            }

            var words = shell.Words("The last session stopped: the graphics card was removed by the driver",14,20,shell.P("Ink"),500,true);
            var act = new Border { Width = 300, Height = 34 };
            var pair = new SideRow(words,act);
            lay(pair,900); need(place(act,pair).Right == 900 && place(act,pair).Top < 1 && place(words,pair).Right <= 584.5,"words and buttons side by side when there is room");
            drop();
            lay(pair,420); need(place(act,pair).Left == 0 && place(act,pair).Top >= place(words,pair).Bottom + 7.5,"the buttons under the words when there is not");
            drop();

            int took = -1;
            var labels = new[]{"Off","Low","High","Ultra"}; var off = new string[]{null,null,"Not on this card",null};
            var step = shell.Stepper("Shadows",labels,1,i => { took = i; },true,true,true,off);
            lay(step,232);
            var control = Below<StepControl>(step).FirstOrDefault() ?? (step as StepControl);
            need(control != null && control.Focus(),"a stepper takes the focus");
            PressKey(shell,Key.Right); need(took == 3,"a stepper passes over a closed value (" + took + ")");
            PressKey(shell,Key.Left); need(took == 1,"and back (" + took + ")");
            drop();

            took = -1;
            var drops = shell.Dropdown("Mode",labels,0,i => { took = i; },232,true,off); lay(drops,232);
            need(!((ComboBoxItem)drops.Items[2]).IsEnabled && Kit.GetReason((ComboBoxItem)drops.Items[2]) == off[2],"a dropdown says why a value is closed");
            drops.SelectedIndex = 3; need(took == 3,"a dropdown gives the value taken");
            drops.IsDropDownOpen = true; Settle();
            var list = (FrameworkElement)((Popup)drops.Template.FindName("PART_Popup",drops)).Child;
            double beside = list.PointToScreen(new Point()).X - drops.PointToScreen(new Point()).X;
            shaded(list,"a list"); need(Math.Abs(beside) < 1.5,"a list opens in line with its field, not " + beside + " beside it");
            drops.IsDropDownOpen = false; Settle(); drop();

            var segments = (FrameworkElement)shell.Segmented("Mode",new[]{"A choice whose name is far too long for a narrow row","On"},0,delegate {}); lay(segments,200);
            foreach (var one in Below<RadioButton>(segments)) need(place(one,segments).Right <= 200.5,"a long choice stays in its row"); drop();

            var hovered = shell.Btn("Hovered",delegate {},"Button"); lay(hovered,200);
            var tip = new ToolTip { Content = "A note", PlacementTarget = hovered, IsOpen = true }; Settle();
            need(tip.FontFamily.Equals(shell.TextFace),"a note shown on hover is in the launcher's letters, not in " + tip.FontFamily.Source);
            shaded(tip,"a note shown on hover");
            tip.IsOpen = false; drop();

            foreach (string code in new[]{"en","ru"}) {
                shell.SetLanguage(code); Settle();
                var menu = shell.OpenTrayMenu(); Settle();
                var acts = Below<MenuItem>(menu).ToList();
                need(menu.IsOpen && acts.Select(a => a.Header as string).SequenceEqual(new[]{ shell.T("trayOpen"), shell.T("trayQuit") }),code + ": the menu of the icon by the clock says what it does");
                need(menu.FontFamily.Equals(shell.TextFace) && Below<Plate>(menu).Any(p => p.Fill == shell.P("Sheet")),code + ": it is drawn as the launcher's other menus");
                shaded(menu,code + ": the menu of the icon by the clock");
                var elsewhere = new Window { Width = 200, Height = 100, ShowInTaskbar = false, WindowStartupLocation = WindowStartupLocation.Manual, Left = 20, Top = 20 };
                elsewhere.Show(); elsewhere.Activate();
                PumpUntil(() => !menu.IsOpen,5000,"the menu of the icon by the clock, closed when another window comes in front");
                elsewhere.Close(); shell.Activate(); PumpUntil(() => shell.IsActive,5000,"the launcher in front again"); Settle();
            }
            foreach (bool readOnly in new[]{false,true}) {
                var asked = shell.OpenSheet("A sheet","Message");
                var field = new TextBox { Style = shell.S("FieldStyle"), Text = "Neon Harbor", IsReadOnly = readOnly }; asked.Body.Children.Add(field);
                asked.Foot(shell.Btn("Send",delegate {},"Primary")); shell.UpdateLayout(); Settle();
                field.Focus(); Settle(); PressKey(shell,Key.Apps);
                need(field.ContextMenu != null && field.ContextMenu.IsOpen,"the menu key opens a field's menu");
                var acts = Below<MenuItem>(field.ContextMenu).ToList();
                need(acts.Select(a => a.Header as string).SequenceEqual((readOnly ? new[]{"copy","selectAll"} : new[]{"cut","copy","paste","selectAll"}).Select(k => shell.T(k))),"a field's menu speaks the launcher's language and offers what the field allows");
                need(field.ContextMenu.FontFamily.Equals(shell.TextFace) && !acts.First(a => a.Command == ApplicationCommands.Copy).IsEnabled,"nothing chosen, nothing to copy");
                PressKey(shell,Key.Escape);
                need(!field.ContextMenu.IsOpen && shell.TopLayer != null,"Escape closes a field's menu and leaves the sheet it is on");
                field.Focus(); field.SelectAll(); Settle(); PressKey(shell,Key.Apps);
                need(field.SelectionLength == field.Text.Length && Below<MenuItem>(field.ContextMenu).First(a => a.Command == ApplicationCommands.Copy).IsEnabled,"all of it chosen, it can be copied");
                PressKey(shell,Key.Escape);
                asked.Close(); Settle();
            }

            ScaleTransform level;
            var bar = shell.Progress(0,out level,8); lay(bar,400);
            var filled = Below<BarFill>(bar).Single();
            Action<double> ends = part => {
                shell.UpdateLayout(); Settle();
                var shape = ((GeometryDrawing)VisualTreeHelper.GetDrawing(filled).Children[0]).Geometry as RectangleGeometry;
                need(shape != null && Math.Abs(shape.Rect.Width - 400 * part) < 0.01 && shape.Rect.Height == 8 && Math.Abs(shape.RadiusX - Theme.Fit(Theme.Radius("bar"),400 * part,8)) < 0.001 && shape.RadiusX > 0,
                    "the filled part of a bar ends round at " + part);
            };
            foreach (double part in new[]{0.42,1.0,0.01}) { level.ScaleX = part; ends(part); }
            Motion.Still = false;
            Motion.To(level,ScaleTransform.ScaleXProperty,0.6,40); Pump(() => Math.Abs(level.ScaleX - 0.6) < 0.000001,4000); ends(0.6);
            Motion.Still = true; drop();

            var table = shell.Table(new KitColumn("Name",0),new KitColumn("Average",96) { Figures = true, Sorts = true });
            table.Ticks = true; table.Menus = true;
            int pressed = 0, ticked = 0, sorted = 0;
            table.Toggled = r => { ticked++; }; table.Sorted = (c,up) => { sorted = up ? 1 : 2; };
            var band = table.Group("Today"); var group = table.Group("Yesterday"); group.Act = delegate { pressed += 10; };
            var row = table.Add("Run",52.9); row.Act = delegate { pressed++; }; row.Menu = () => new[]{ new MenuEntry("copy","Copy",delegate {}) };
            lay(table.View,700);
            need(!band.Host.Focusable && group.Host.Focusable && group.Host.IsEnabled,"a table's band takes the focus only when it does something");
            group.Host.Focus(); PressKey(shell,Key.Enter); need(pressed == 10,"Enter presses a band (" + pressed + ")");
            row.Host.Focus(); PressKey(shell,Key.Enter); need(pressed == 11,"Enter presses a row (" + pressed + ")");
            PressKey(shell,Key.Space); need(row.Ticked && ticked == 1,"Space ticks a row");
            row.Dim = true; need(Math.Abs(((UIElement)row.Host.Content).Opacity - (double)shell.Resources["Dim"]) < 0.001,"a dimmed row keeps the readable opacity");
            PressKey(shell,Key.Apps); need(shell.pageHeld == 1,"the menu key opens a row's menu"); PressKey(shell,Key.Escape); need(shell.pageHeld == 0,"and Escape closes it");
            var heads = Below<Button>(table.View).First(b => NameOf(b) == "Average"); heads.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent)); need(sorted != 0,"a head sorts"); drop();

            foreach (string size in new[]{"1280x800","960x620","960x520"}) {
                var wh = size.Split('x').Select(Double.Parse).ToArray();
                shell.Width = wh[0]; shell.Height = wh[1]; shell.UpdateLayout(); Settle();
                var sheet = shell.OpenSheet("A tall sheet","Message");
                for (int i = 0; i < 30; i++) sheet.Body.Children.Add(shell.Words("Line " + i,14,22,shell.P("Ink")));
                sheet.Foot(shell.Btn("Later",delegate {},"Ghost"),shell.Btn("Send",delegate {},"Primary"));
                shell.UpdateLayout(); Settle();
                var shade = (Grid)shell.TopLayer.Face; var card = (FrameworkElement)shade.Children[0]; var foot = sheet.Actions;
                var box = place(card,shell.overlay); var under = place(foot,shell.overlay);
                need((box.Top >= TopBarHeight || box.Right <= shell.overlay.ActualWidth - 3 * CaptionWidth) && box.Bottom <= shell.overlay.ActualHeight && under.Bottom <= box.Bottom && under.Top > box.Top,"a tall sheet at " + size + ": clear of the caption buttons, its buttons in sight (" + box + ")");
                sheet.Close(); Settle();
            }
        } finally { shell.Close(); Motion.Still = still; }
        Console.WriteLine("kitParts: " + seen + " checks: rows of buttons, words with buttons, steppers, dropdowns, segments, hover notes, the menu by the clock, the menu of a field, tables and tall sheets");
    }
}
}
