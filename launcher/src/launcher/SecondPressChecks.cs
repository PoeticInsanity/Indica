// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    internal static void SecondPressChecks(string home) {
        UiContext();
        bool still = Motion.Still; Motion.Still = true;
        int seen = 0, time = Environment.TickCount;
        Action<bool,string> need = (ok,what) => { seen++; if (!ok) throw new InvalidOperationException("secondPress: " + what); };
        Func<UIElement,int,bool> taken = (on,after) => {
            time += after;
            var e = new MouseButtonEventArgs(Mouse.PrimaryDevice,time,MouseButton.Left) { RoutedEvent = Mouse.PreviewMouseDownEvent };
            on.RaiseEvent(e);
            return !e.Handled;
        };
        Func<UIElement,int,bool> pressed = (on,after) => {
            if (!taken(on,after)) return false;
            on.RaiseEvent(new MouseButtonEventArgs(Mouse.PrimaryDevice,time,MouseButton.Left) { RoutedEvent = Mouse.MouseDownEvent }); Settle();
            return true;
        };
        const int Later = 5000, Soon = 120;
        Action<ButtonBase> click = b => { b.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent)); Settle(); };
        Func<Shell,IEnumerable<ButtonBase>> buttons = s => Below<ButtonBase>(s.stage).Where(b => b.IsVisible && b.IsEnabled && b.TemplatedParent == null);
        var shell = KitWindow(home,"en");
        try {
            var game = shell.prefs.library[0];
            shell.current = game; shell.detailsTab = "overview"; shell.Go("details",game); Settle();
            var play = Below<SplitPart>(shell.stage).First(b => NameOf(b) == shell.T("play") + " " + game.Title);
            need(taken(play,Later),"a press on Play");
            shell.playGame = game; shell.playing = true; shell.SayPlay(); Settle();
            need(NameOf(play) != shell.T("play") + " " + game.Title && play.IsEnabled,"the button of Play now shows the game under way");
            need(!taken(play,Soon),"the second press of a double click on Play opens the log over the game");
            need(!taken(play,Soon),"nor does the third");
            need(taken(play,Later),"a press of its own on the game under way");
            shell.playGame = null; shell.playing = false; shell.SayPlay(); Settle();
            need(taken(shell.stage,Later) && !taken(play,Soon),"the press that follows one on an empty place, such as Setup's opening picture");

            bool shut = false;
            var menu = shell.OpenMenu(play,true,new MenuEntry("play","One",delegate {})); menu.Closed = delegate { shut = true; }; Settle();
            need(pressed((UIElement)VisualTreeHelper.GetParent(menu.Box),Later) && shut,"a press beside a menu closes it");
            need(taken(play,Soon),"the press on Play after the one that closed a menu is lost");

            shell.Go("library"); Settle();
            var tile = FindTile(shell.stage);
            need(taken(tile,Later),"a press on a game's tile");
            click(tile);
            need(shell.page == "details","the tile opens the game's page");
            int others = 0;
            foreach (var b in buttons(shell)) { others++; need(!taken(b,0),"the second press of a double click on a tile takes " + NameOf(b)); }
            need(others > 5,"the page's buttons: " + others);

            foreach (bool danger in new[]{ false, true }) {
                shell.OpenTab(game,"saves"); Settle();
                var asks = buttons(shell).First(b => NameOf(b).Length > 0);
                need(taken(asks,Later),"a press on a button that asks");
                bool done = false;
                shell.Ask("Title","Message","Confirm",delegate { done = true; },danger); Settle();
                var confirm = Below<Button>(shell.overlay).Single(b => NameOf(b) == "Confirm");
                need(!taken(confirm,Soon),"the second press of a double click answers the question it has just opened");
                need(taken(confirm,Later),"a press of its own on the answer");
                click(confirm); need(done && shell.pageHeld == 0,"the question answered");
            }

            shell.demoGraphics = GraphicsSettings.Defaults(); shell.settingPage = "graphics"; shell.OpenTab(game,"settings"); Settle();
            var rows = shell.pane.Rows.Values.Where(r => r.View.Host.IsVisible && Below<StepControl>(r.View.Host).Any(c => c.IsEnabled && c.Labels.Length > 4)).Select(r => r.Id).ToList();
            need(rows.Count > 0,"a setting with arrows");
            foreach (string id in rows) {
                Func<StepControl> step = () => Below<StepControl>(shell.pane.Rows[id].View.Host).First();
                int from = step().At, by = from > step().Labels.Length / 2 ? 0 : 1, moved = 0;
                for (int i = 0; i < 4; i++) {
                    var arrow = Below<Button>(step()).ElementAt(by);
                    if (!arrow.IsEnabled) break;
                    need(taken(arrow,i == 0 ? Later : Soon),id + ": a fast press on its arrow is lost, number " + (i + 1));
                    click(arrow); moved++;
                }
                need(moved > 0 && step().At != from,id + ": its arrow, pressed fast " + moved + " times, moves it");
            }

            var list = Below<ComboBox>(shell.stage).First(c => c.IsVisible && c.IsEnabled && c.Items.Count > 1);
            list.IsDropDownOpen = true; Settle();
            need(taken(list,Later),"a press beside an open list, which the list takes to close");
            list.IsDropDownOpen = false; Settle();
            need(taken(buttons(shell).First(),Soon),"the press on a button after the one that closed a list is lost");

            var plain = buttons(shell).First(b => b.Focusable && b.IsTabStop);
            var repeat = typeof(KeyEventArgs).GetMethod("SetRepeat",BindingFlags.Instance | BindingFlags.NonPublic);
            Func<UIElement,bool,int,bool> enter = (on,held,after) => {
                on.Focus(); Settle(); time += after;
                var e = new KeyEventArgs(Keyboard.PrimaryDevice,PresentationSource.FromVisual(shell),time,Key.Enter) { RoutedEvent = Keyboard.PreviewKeyDownEvent };
                repeat.Invoke(e,new object[]{ held });
                on.RaiseEvent(e);
                return !e.Handled;
            };
            need(enter(plain,false,Later),"Enter pressed on a button");
            need(!enter(plain,true,500) && !enter(plain,true,33),"Enter held on a button presses it again and again");
            need(enter(plain,true,Later),"Enter is lost once its release went to another window");
            var lines = new TextBox { AcceptsReturn = true }; shell.toastHost.Children.Add(lines); Settle();
            need(enter(lines,true,33),"Enter held in a text of several lines");
            shell.toastHost.Children.Remove(lines);

            var again = new Button { Content = "Again" };
            System.Windows.Automation.AutomationProperties.SetName(again,"Again");
            var window = new GlassWindow(true,"Coroq") { Content = again, Width = 300, Height = 200, ShowInTaskbar = false, ShowActivated = false };
            window.Show(); Settle();
            try {
                need(taken(plain,Later),"a press on a page");
                need(!taken(again,Soon),"the second press of a double click falls in the window it has just opened");
                need(taken(again,Later) && taken(again,Soon),"two presses on the same button of another window");
            } finally { window.Close(); }
        } finally { shell.playGame = null; shell.playing = false; shell.Close(); Motion.Still = still; }
        Console.WriteLine("secondPress: " + seen + " checks: a second press falls on what took the first or on nothing, in the pages, the questions and the other windows; fast presses on an arrow all count; Enter held presses once");
    }
}
}
