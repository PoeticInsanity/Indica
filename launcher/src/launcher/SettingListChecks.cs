// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace Coroq {
internal sealed partial class Shell {
    static readonly string[] NamedLists = {"upscaler_mode","dlss_preset","middle_image_steps","mfg_unlocker_version","rr_reflections","rr_model","rt_tuning","cpu_placement","efficient_cores","overlay.corner","overlay.bench_position","on_foot.sprint_mode",
        "mouse.vehicle_camera","mouse.car_camera","mouse.bike_camera","mouse.boat_camera","mouse.plane_camera","mouse.helicopter_camera","pad.ignore_kbm","pad.menu_open","prompts.style","dualsense.touchpad","dualsense.light_rest","dualsense.speaker"};
    static readonly string[] OtherLists = {"resolution","display.monitor","audio.device","keys.context","pad.context","language"};

    static List<ComboBoxItem> Entries(ComboBox box) { return box.Items.Cast<ComboBoxItem>().ToList(); }
    static UIElement Focused { get { return Keyboard.FocusedElement as UIElement; } }

    static GraphicsSettings Upscaled(string upscaler,string mode,string size) {
        var g = new GraphicsSettings { Upscaler = upscaler, DlssMode = mode, Resolution = size };
        OutputShapes.SetShape(g,"16:9");
        return g;
    }
    static void OnWideScreen(Shell shell,Action act) {
        string split = Environment.GetEnvironmentVariable(GraphicsSettings.Split8Switch);
        Environment.SetEnvironmentVariable(GraphicsSettings.Split8Switch,"0");
        try {
            shell.displays = new List<Display>{ new Display { Device = "wide", Name = "wide", Width = 7680, Height = 2160, Primary = true } };
            shell.demoGraphics = Upscaled("dlss","quality",null); OutputShapes.SetShape(shell.demoGraphics,"screen"); shell.demoGraphics.SetDisplay("lines",2160);
            act();
        } finally { Environment.SetEnvironmentVariable(GraphicsSettings.Split8Switch,split); }
    }
    static void PictureOf(Shell shell,ComboBox box,string file) {
        var list = (FrameworkElement)((Popup)box.Template.FindName("PART_Popup",box)).Child;
        double scale = 2;
        Func<FrameworkElement,BitmapSource> take = e => {
            var bitmap = new RenderTargetBitmap((int)Math.Ceiling((e.ActualWidth + e.Margin.Left + e.Margin.Right) * scale),(int)Math.Ceiling((e.ActualHeight + e.Margin.Top + e.Margin.Bottom) * scale),96 * scale,96 * scale,PixelFormats.Pbgra32);
            bitmap.Render(e);
            return bitmap;
        };
        BitmapSource page = take(shell.root), over = take(list);
        var at = shell.root.PointFromScreen(list.PointToScreen(new Point()));
        var both = new DrawingVisual();
        using (var ink = both.RenderOpen()) {
            ink.DrawImage(page,new Rect(0,0,page.PixelWidth / scale,page.PixelHeight / scale));
            ink.DrawImage(over,new Rect(at.X - list.Margin.Left,at.Y - list.Margin.Top,over.PixelWidth / scale,over.PixelHeight / scale));
        }
        var whole = new RenderTargetBitmap(page.PixelWidth,page.PixelHeight,96 * scale,96 * scale,PixelFormats.Pbgra32);
        whole.Render(both);
        var png = new PngBitmapEncoder(); png.Frames.Add(BitmapFrame.Create(whole));
        using (var to = File.Create(file)) png.Save(to);
    }

    internal static void SettingListChecks(string home) {
        UiContext();
        bool still = Motion.Still;
        Motion.Still = true;
        int seen = 0;
        var closedUp = new List<string>();
        Action<bool,string> need = (ok,what) => { seen++; if (!ok) throw new InvalidOperationException("settingLists: " + what); };
        try {
            foreach (string code in Locale.Codes) {
                var shell = SettingsWindow(home,code);
                foreach (string upscaler in new[]{"dlss","fsr","xess"}) {
                    shell.demoGraphics = Upscaled(upscaler,"quality","2560x1440");
                    var row = shell.RowNow("upscaler_mode");
                    var names = ModeOrder.Select(m => shell.UpscalerModeName(shell.RowsFor(shell.current),m)).ToList();
                    int places = 0;
                    foreach (var page in MenuMap.Pages) {
                        if (!shell.RowsShown(page.Id).Contains("upscaler_mode")) continue;
                        string where = code + ", " + upscaler + ", " + page.Id;
                        var box = shell.pane.Rows["upscaler_mode"].Control as ComboBox;
                        need(box != null,where + ": the upscaling mode is not a list but " + shell.pane.Rows["upscaler_mode"].Control.GetType().Name);
                        var entries = Entries(box);
                        need(entries.Select(e => (string)e.Content).SequenceEqual(names),where + ": the choices and their order (" + String.Join(" | ",entries.Select(e => e.Content)) + ")");
                        need(box.SelectedIndex == Array.IndexOf(ModeOrder,"quality"),where + ": the choice in use");
                        for (int i = 0; i < ModeOrder.Length; i++) {
                            string size = ModeOrder[i] == "custom" ? "" : SizeText(OutputShapes.ModeRender(shell.RowsFor(shell.current).Plan.Scene,shell.demoGraphics,ModeOrder[i]));
                            need(Kit.GetBeside(entries[i]) == size && entries[i].IsEnabled,where + ": " + names[i] + " beside " + Kit.GetBeside(entries[i]) + ", not " + size);
                            need(size.Length == 0 || AutomationProperties.GetName(entries[i]) == names[i] + ", " + size,where + ": " + names[i] + " and its size are not read aloud");
                        }
                        places++;
                    }
                    need(places >= 2,code + ", " + upscaler + ": the mode shows on " + places + " page(s)");
                    shell.RowsShown(MenuMap.Quick);
                    need(shell.SearchFor(row.Label).Contains("upscaler_mode") && Below<ComboBox>(shell.pane.List).Concat(LogicalAll<ComboBox>(shell.pane.List)).Any(b => NameOf(b) == row.Label),code + ", " + upscaler + ": found by its name, it is a list");
                }

                foreach (var page in MenuMap.Pages) foreach (string id in shell.RowsShown(page.Id)) {
                    ShownRow shown;
                    if (!shell.pane.Rows.TryGetValue(id,out shown) || shown.Control == null) continue;
                    if (shown.Now.Kind == RowKind.Segment && shown.Control is ComboBox) closedUp.Add(code + " " + id);
                    need(!(shown.Control is StepControl) || shown.Now.Levels || shown.Now.Labels.Any(l => l.Any(Char.IsDigit)),
                        code + ", " + id + ": names on arrows (" + String.Join(" | ",shown.Now.Labels) + ")");
                    need(shown.Now.Kind != RowKind.Segment || !(shown.Control is StepControl),code + ", " + id + ": segments that became arrows (" + String.Join(" | ",shown.Now.Labels) + ")");
                }

                var sizes = shell.RowNow("resolution").Facts.Take(2).Select(f => f[0]).ToArray();
                need(sizes.SequenceEqual(new[]{GameMenu.Tr(code,"ui.render_scale"),shell.T("benchCfgOutput")}),code + ": the two sizes of the resolution row are named " + String.Join(" | ",sizes));

                OnWideScreen(shell,() => {
                    shell.RowsShown(MenuMap.Quick);
                    var closed = Entries((ComboBox)shell.pane.Rows["upscaler_mode"].Control).Where(e => !e.IsEnabled).ToList();
                    need(closed.Count == 2 && closed.All(e => Kit.GetReason(e).Length > 0 && Kit.GetBeside(e) == "" && AutomationProperties.GetHelpText(e) == Kit.GetReason(e)),
                        code + ": above what a mode can render, it is grayed out with the reason and no size (" + String.Join(" | ",closed.Select(e => e.Content + ": " + Kit.GetReason(e))) + ")");
                });
            }

            var all = SettingsWindow(home,"en");
            all.demoGraphics = Upscaled("dlss","quality","2560x1440"); all.demoGraphics.RayTracingMode = "ultra"; all.demoGraphics.RayReconstruction = true;
            int lists = 0;
            foreach (string id in MenuMap.Pages.SelectMany(p => all.RowsShown(p.Id)).Distinct().ToList()) {
                var row = all.RowNow(id);
                if (row == null || row.Labels.Length == 0) continue;
                bool named = NamedLists.Contains(id);
                need((row.Kind == RowKind.Drop) == (named || OtherLists.Contains(id) || GameMenu.PadButtons.Any(b => id == MenuMap.PadRows + b)),id + " is a " + row.Kind + " (" + String.Join(" | ",row.Labels.Take(8)) + ")");
                if (named) lists++;
            }
            need(lists == NamedLists.Length,"rows of names seen: " + lists);

            string before = Environment.GetEnvironmentVariable("COROQ_LAUNCHER_LISTS");
            try {
                Environment.SetEnvironmentVariable("COROQ_LAUNCHER_LISTS","0");
                foreach (string id in NamedLists) { var row = all.RowNow(id); need(row.Kind == RowKind.Step && row.Levels == (id == "upscaler_mode"),id + ": the arrows come back with COROQ_LAUNCHER_LISTS=0"); }
            } finally { Environment.SetEnvironmentVariable("COROQ_LAUNCHER_LISTS",before); }
            SettingListKeyChecks(home,need);
            SettingArrowChecks(home,need);
        } finally { Motion.Still = still; }
        Console.WriteLine("settingLists: " + seen + " checks: the upscaling mode is a list on every page and in the search, with the size of each mode and the reason of the ones out of reach, in " + Locale.Codes.Length
            + " languages; names open as a list, figures do not; segments too wide for their row close into a list (" + String.Join(", ",closedUp) + "); the keyboard and the controller open it, move in it, take a choice or leave it; nothing is on the left of a value left to the game, for the keys, the controller and the wheel");
    }

    static void SettingArrowChecks(string home,Action<bool,string> need) {
        var shell = KitWindow(home,"en");
        try {
            shell.demoGraphics = GraphicsSettings.Defaults();
            shell.OpenTab(shell.prefs.library[0],"settings"); Settle();
            foreach (string id in new[]{"gamma","ambient_lighting_quality"}) {
                need(shell.RowDrawn(id) != null,id + " has a row"); Settle();
                Func<StepControl> step = () => shell.pane.Rows[id].Control as StepControl;
                Func<string> value = () => shell.RowNow(id).Value;
                need(step() != null && value() == shell.M("menu.hint.default"),id + " starts left to the game (" + value() + ")");
                var lit = Below<Button>(step()).Select(b => b.IsEnabled).ToArray();
                need(lit.SequenceEqual(new[]{false,true}),id + ": nothing on the left of a value left to the game (" + String.Join(", ",lit) + ")");
                FocusStop(shell.pane.Rows[id].View.Host); Settle();
                need(step().IsKeyboardFocused,id + " takes the focus");
                PressKey(shell,Key.Left); need(value() == shell.M("menu.hint.default"),id + ": the left arrow (" + value() + ")");
                shell.Move(Focused,FocusNavigationDirection.Left); Settle(); need(value() == shell.M("menu.hint.default"),id + ": the controller (" + value() + ")");
                foreach (int turn in new[]{120,-120}) { Wheel(step(),turn); need(value() == shell.M("menu.hint.default"),id + ": the wheel (" + value() + ")"); }
                shell.Move(Focused,FocusNavigationDirection.Right); Settle();
                need(value() == shell.RowNow(id).Labels[0],id + ": right takes the first value (" + value() + ")");
            }
            shell.demoGraphics = GraphicsSettings.Defaults();
            foreach (string id in new[]{"ambient_lighting_quality","lighting_quality"}) {
                var now = shell.RowsFor(shell.current);
                shell.consoleValues[now.Console][id] = "4";
                string shown = shell.MakeRow(id,now).Value;
                need(shell.OwnValue(now,id) == "4" && shown == shell.M("menu.hint.default"),id + ": a value of the game without a name is left to the game (" + shown + ")");
            }
            foreach (string id in MenuMap.Pages.SelectMany(p => shell.RowsShown(p.Id)).Distinct()) {
                var now = shell.RowNow(id);
                need(now == null || now.Kind == RowKind.Act || now.Kind == RowKind.Own || !String.IsNullOrWhiteSpace(now.Value),id + " says its value");
            }
            foreach (bool up in new[]{false,true}) foreach (bool pad in new[]{false,true}) {
                const string id = "ray_tracing_quality";
                shell.demoGraphics = GraphicsSettings.Defaults();
                foreach (var set in new[]{"bvh_quality:high","rt_directional_shadows:low","rt_local_shadows:low","rt_lod_light_shadows:off","rt_dynamic_shadows:on"})
                    shell.demoGraphics.SetTitleChoice(set.Split(':')[0],set.Split(':')[1]);
                need(shell.RowDrawn(id) != null && shell.RowNow(id).Value == shell.M("menu.mixed"),id + " is mixed"); Settle();
                var step = (StepControl)shell.pane.Rows[id].Control;
                need(Below<Button>(step).All(b => b.IsEnabled),id + ": something on each side of a mixed level");
                FocusStop(shell.pane.Rows[id].View.Host); Settle();
                if (pad) { shell.Move(Focused,up ? FocusNavigationDirection.Right : FocusNavigationDirection.Left); Settle(); } else PressKey(shell,up ? Key.Right : Key.Left);
                string wanted = GameMenu.Choice(up ? "high" : "low","en"), got = shell.RowNow(id).Value;
                need(got == wanted,id + ": " + (up ? "right raises" : "left lowers") + " a mixed level to " + wanted + " (" + got + ")");
            }
        } finally { shell.Close(); }
    }

    static void Wheel(UIElement over,int delta) {
        var turned = new MouseWheelEventArgs(Mouse.PrimaryDevice,Environment.TickCount,delta) { RoutedEvent = UIElement.PreviewMouseWheelEvent };
        over.RaiseEvent(turned);
        if (!turned.Handled) over.RaiseEvent(new MouseWheelEventArgs(Mouse.PrimaryDevice,Environment.TickCount,delta) { RoutedEvent = UIElement.MouseWheelEvent });
        Settle();
    }
    static void Letters(string typed) {
        foreach (char c in typed) TextCompositionManager.StartComposition(new TextComposition(InputManager.Current,Keyboard.FocusedElement,c.ToString()));
        Settle();
    }
    static void LettersForgotten() {
        var until = DateTime.UtcNow.AddMilliseconds(2 * System.Windows.Forms.SystemInformation.DoubleClickTime + 300);
        PumpUntil(() => DateTime.UtcNow > until,10000,"the letters typed before are forgotten");
    }

    static void SettingListKeyChecks(string home,Action<bool,string> need) {
        string pictures = Environment.GetEnvironmentVariable("COROQ_LIST_PICTURES");
        if (pictures != null) Directory.CreateDirectory(pictures);
        var shell = KitWindow(home,"en");
        try {
            var game = shell.prefs.library[0];
            shell.demoGraphics = Upscaled("dlss","quality","2560x1440");
            shell.settingPage = MenuMap.Quick; shell.OpenTab(game,"settings"); Settle();
            Func<ComboBox> box = () => (ComboBox)shell.pane.Rows["upscaler_mode"].Control;
            Func<string> mode = () => UpscalerModes.Selected(shell.demoGraphics);
            Func<int> on = () => Entries(box()).FindIndex(e => e.IsHighlighted);
            Func<string> at = () => { var e = Keyboard.FocusedElement as DependencyObject; return e == null ? "nothing" : e.GetType().Name + " " + NameOf(e); };
            Func<string,bool> shown = part => Entries(box()).Count(e => ((FrameworkElement)e.Template.FindName(part,e)).Visibility == Visibility.Visible) > 0;
            Action focus = delegate { FocusStop(shell.pane.Rows["upscaler_mode"].View.Host); Settle(); need(box().IsKeyboardFocused,"the row takes the focus, not " + at()); };
            int quality = Array.IndexOf(ModeOrder,"quality");
            focus();

            PressKey(shell,Key.Enter);
            need(box().IsDropDownOpen && on() == quality,"Enter opens the list on the choice in use (" + on() + ")");
            var marks = Entries(box()).Select(e => ((FrameworkElement)e.Template.FindName("Mark",e)).Visibility == Visibility.Visible).ToList();
            need(marks.Count(m => m) == 1 && marks[quality],"the choice in use is the only one marked");
            need(shown("Beside") && !shown("Reason"),"the sizes are drawn");
            if (pictures != null) PictureOf(shell,box(),Path.Combine(pictures,"list-dark.png"));
            PressKey(shell,Key.Down);
            need(box().IsDropDownOpen && on() == quality + 1 && mode() == "quality","Down moves in the list and changes nothing");
            PressKey(shell,Key.Escape);
            need(!box().IsDropDownOpen && mode() == "quality" && shell.page == "details" && box().IsKeyboardFocused,"Escape leaves the list, nothing changed");
            PressKey(shell,Key.Enter); PressKey(shell,Key.Up); PressKey(shell,Key.Enter);
            need(!box().IsDropDownOpen && mode() == ModeOrder[quality - 1] && box().SelectedIndex == quality - 1 && box().IsKeyboardFocused,"Enter takes the choice (" + mode() + ", the focus on " + at() + ")");
            PressKey(shell,Key.Right);
            need(mode() == "quality" && !box().IsDropDownOpen && box().IsKeyboardFocused,"Right changes the choice without opening the list (" + mode() + ")");

            double tall = shell.Height;
            foreach (double height in new[]{tall,460.0}) {
                shell.Height = height; Settle();
                focus();
                shell.pane.Scroll.ScrollToTop(); Settle();
                bool moves = shell.pane.Scroll.ScrollableHeight > 0;
                need(moves || height == tall,"the page is longer than a short window");
                foreach (int turn in new[]{-120,120,120,-120}) {
                    Wheel(box(),turn);
                    need(mode() == "quality" && !box().IsDropDownOpen,"the wheel over a list that is closed leaves its choice alone (" + mode() + ", " + height + ", " + turn + ")");
                    if (turn == -120 && moves) need(shell.pane.Scroll.VerticalOffset > 0,"the wheel over a list that is closed moves the page");
                }
            }
            shell.Height = tall; Settle();
            focus();
            Letters("z");
            need(mode() == "quality" && !box().IsDropDownOpen,"a letter that begins no choice does nothing (" + mode() + ")");
            Letters("d");
            need(mode() == "quality" && box().IsDropDownOpen && on() == Array.IndexOf(ModeOrder,"dlaa"),"a letter opens the list on the choice it begins, and takes nothing (" + mode() + ", " + on() + ")");
            LettersForgotten(); Letters("p");
            need(mode() == "quality" && box().IsDropDownOpen && on() == Array.IndexOf(ModeOrder,"performance"),"a letter goes on in the list (" + mode() + ", " + on() + ")");
            PressKey(shell,Key.Escape);
            need(mode() == "quality" && !box().IsDropDownOpen && box().IsKeyboardFocused,"Escape leaves the list a letter opened, nothing changed (" + mode() + ")");
            LettersForgotten(); Letters("b"); PressKey(shell,Key.Enter);
            need(mode() == "balanced" && !box().IsDropDownOpen,"Enter takes the choice a letter found (" + mode() + ")");
            PressKey(shell,Key.Right);

            shell.Press(Focused); Settle();
            need(box().IsDropDownOpen && on() == quality,"the controller's button opens the list");
            shell.Move(Focused,FocusNavigationDirection.Down); Settle();
            need(box().IsDropDownOpen && on() == quality + 1 && mode() == "quality","the controller moves in the list (" + on() + ")");
            for (int i = 0; i < ModeOrder.Length; i++) { shell.Move(Focused,FocusNavigationDirection.Down); Settle(); }
            need(box().IsDropDownOpen && on() == ModeOrder.Length - 1 && DropdownOpen(Focused as DependencyObject),"the controller stays in the list at its end (" + on() + ", the focus on " + at() + ")");
            shell.Back(Focused); Settle();
            need(!box().IsDropDownOpen && shell.page == "details" && mode() == "quality" && box().IsKeyboardFocused,"the controller's back button closes the list and stays on the page (" + shell.page + ", the focus on " + at() + ")");
            shell.Press(Focused); Settle(); shell.Move(Focused,FocusNavigationDirection.Up); Settle(); shell.Press(Focused); Settle();
            need(!box().IsDropDownOpen && mode() == ModeOrder[quality - 1] && box().IsKeyboardFocused,"the controller takes a choice (" + mode() + ", the focus on " + at() + ")");
            shell.Move(Focused,FocusNavigationDirection.Right); Settle();
            need(mode() == "quality" && !box().IsDropDownOpen,"the controller changes the choice without opening the list");

            OnWideScreen(shell,() => {
                shell.RenderPage(false); Settle();
                focus(); PressKey(shell,Key.Enter);
                need(shown("Reason") && Entries(box()).Where(e => !e.IsEnabled).All(e => ((TextBlock)e.Template.FindName("Reason",e)).ActualHeight > 0),"the reason is drawn under a choice out of reach");
                if (pictures != null) PictureOf(shell,box(),Path.Combine(pictures,"list-held-dark.png"));
                int first = Entries(box()).FindIndex(e => !e.IsEnabled), next = Entries(box()).FindIndex(first,e => e.IsEnabled);
                for (int i = quality; i < first; i++) PressKey(shell,Key.Down);
                need(on() == next,"the arrows pass over a choice out of reach (" + on() + ", not " + next + ")");
                PressKey(shell,Key.Escape);
                string held = (string)Entries(box())[first].Content, was = mode();
                foreach (bool open in new[]{false,true}) {
                    if (open && !box().IsDropDownOpen) PressKey(shell,Key.Enter);
                    LettersForgotten(); Letters(held);
                    need(mode() == was && on() != first,"letters find no choice out of reach in a list " + (open ? "open" : "closed") + " (" + held + ", " + mode() + ", " + on() + ")");
                }
                PressKey(shell,Key.Enter);
                need(mode() != ModeOrder[first] && !box().IsDropDownOpen,"letters and Enter take no choice out of reach (" + held + ", " + mode() + ")");
            });
        } finally { shell.Close(); }
    }
}
}
