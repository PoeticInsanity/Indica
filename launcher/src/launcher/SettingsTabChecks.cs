// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Documents;
using System.Windows.Input;

namespace Coroq {
internal sealed partial class Shell {
    internal static Shell SettingsWindow(string home,string code) {
        var p = new Preferences { onboarded = true, language = code };
        var shell = new Shell(home,p,true);
        shell.hardware = Hardware.Sample();
        shell.demoGraphics = GraphicsSettings.Defaults();
        shell.current = p.library[0]; shell.page = "details"; shell.detailsTab = "settings";
        return shell;
    }
    internal static Shell RowsWindow(string home,string code) {
        UndrawnForTests = true;
        try { return SettingsWindow(home,code); } finally { UndrawnForTests = false; }
    }
    internal void CardIs(string name,int vendor,long gib,Dictionary<string,object> caps,GraphicsSettings g) {
        hardware = Hardware.Sample();
        hardware.gpus[0].name = name; hardware.gpus[0].vendor = vendor; hardware.gpus[0].vram = gib << 30;
        demoCapabilities = caps; demoGraphics = g;
    }
    static int rowsRead;
    internal SettingRow RowNow(string id) { rowsRead++; return MakeRow(id,RowsFor(current)); }
    internal string RowRefuses(string id,string label) {
        var row = RowNow(id);
        if (row == null || row.Labels.Contains(label)) return null;
        string between = T("pair","\n","\n").Trim('\n');
        foreach (string note in row.Notes) {
            int at = note.IndexOf(between,StringComparison.Ordinal);
            if (at > 0 && note.Substring(0,at).Split(new[]{", "},StringSplitOptions.None).Contains(label)) return note.Substring(at + between.Length);
        }
        return "";
    }
    static MenuPart PlaceOf(string id) { return MenuMap.HomeOf(id == AntiLagRow ? "reflex" : id); }
    ShownRow RowDrawn(string id) {
        var part = PlaceOf(id);
        page = "details"; detailsTab = "settings"; settingsQuery = ""; settingPage = part.Page.Id; settingPicked = null;
        foreach (var fold in MenuMap.Path(part).Where(p => p.Fold)) settingFolds.Add(fold.Id);
        lastPageFailure = null;
        RenderPage(false);
        if (lastPageFailure != null) throw new InvalidOperationException("the settings page, for " + id + ": " + lastPageFailure.GetType().Name + ": " + lastPageFailure.Message);
        ShownRow row;
        return pane.Rows.TryGetValue(id,out row) ? row : null;
    }
    List<string> RowSaid(string id) {
        if (RowDrawn(id) == null) return new List<string>();
        settingPicked = id; ShowHelp();
        return LogicalTexts(pane.Help).ToList();
    }
    void RowChoose(string id,int at) {
        var row = RowDrawn(id);
        if (row == null) throw new InvalidOperationException("no row " + id);
        ChooseDrawn(row,at);
    }
    void ChooseDrawn(ShownRow row,int at) {
        var now = row.Now;
        bool blank = now.At < 0 && now.Kind != RowKind.Switch;
        int i = blank ? at + 1 : at;
        var step = row.Control as StepControl;
        if (step != null) { step.Choose(i); return; }
        var box = row.Control as ComboBox;
        if (box != null) { box.SelectedIndex = i; return; }
        var slider = LogicalAll<Slider>(row.Control).FirstOrDefault();
        if (slider != null) { slider.Value = i; return; }
        var options = LogicalAll<RadioButton>(row.Control).ToList();
        if (options.Count > 0) { if (options[i].IsEnabled) options[i].IsChecked = true; return; }
        var turn = LogicalAll<CheckBox>(row.Control).Single();
        if (!turn.IsEnabled || turn.IsChecked == (at == 1)) return;
        turn.IsChecked = at == 1; turn.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
    }
    void RowPick(string id,string label) {
        var row = RowDrawn(id);
        if (row == null) throw new InvalidOperationException("no row " + id);
        int at = Array.IndexOf(row.Now.Labels,label);
        if (at < 0) throw new InvalidOperationException(id + " has no choice " + label + " (" + String.Join(" | ",row.Now.Labels) + ")");
        ChooseDrawn(row,at);
    }
    bool RowWaits(string id) {
        var row = RowDrawn(id);
        return row != null && row.Now.Waits && LogicalTexts(row.View.Host).Contains(M("menu.status.next"));
    }
    List<string> RowsShown(string id) {
        page = "details"; detailsTab = "settings"; settingsQuery = ""; settingPage = id;
        foreach (var part in MenuMap.PageOf(id).Parts.Where(p => p.Fold)) settingFolds.Add(part.Id);
        lastPageFailure = null;
        RenderPage(false);
        if (lastPageFailure != null) throw new InvalidOperationException("the page " + id + ": " + lastPageFailure.GetType().Name + ": " + lastPageFailure.Message);
        return pane.Parts.SelectMany(p => p.Models).Select(m => m.Id).ToList();
    }
    List<string> SearchFor(string query) {
        if (!SettingsShown || pane == null) RowsShown(MenuMap.Quick);
        settingsSearch.Text = query;
        return pane.Found.Keys.ToList();
    }

    internal static void NextBadgeChecks(string root,string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("nextBadge: " + what); };
        foreach (string code in Locale.Codes) {
            var shell = SettingsWindow(home,code);
            shell.RowChoose("ray_tracing_mode",0);
            need(!shell.RowWaits("ray_tracing_mode") && !LogicalTexts(shell.pane.Bar).Contains(shell.M("menu.when.launch")) && shell.RowSaid("ray_tracing_mode").Contains(shell.M("menu.when.launch")),code + ": changed with no game, no mark: the help alone says when");
            shell.RowChoose("ray_tracing_mode",1);
            shell.playing = true; shell.playGame = shell.current;
            shell.launchedNext = NextLaunch.Of(shell.CurrentGraphics(),shell.OverlayText());
            need(!shell.RowWaits("ray_tracing_mode") && !shell.RowWaits("frame_rate"),code + ": the game started, no mark");
            shell.RowChoose("ray_tracing_mode",0);
            need(shell.RowWaits("ray_tracing_mode") && !shell.RowWaits("texture_budget") && !shell.RowWaits("frame_rate"),code + ": changed during the game, its row alone is marked");
            shell.RowChoose("ray_tracing_mode",1);
            need(!shell.RowWaits("ray_tracing_mode"),code + ": back to what the game started with, no mark");
            shell.RowChoose("ray_tracing_mode",0);
            shell.playing = false; shell.playGame = null; shell.launchedNext = null;
            need(!shell.RowWaits("ray_tracing_mode"),code + ": the game ended, no mark");
            foreach (var card in new[]{ Tuple.Create("NVIDIA GeForce RTX 4070",true), Tuple.Create("NVIDIA GeForce RTX 5080",false) }) {
                string where = code + ": DLSS 5 on " + card.Item1;
                Action start = delegate { shell.playing = true; shell.playGame = shell.current; shell.launchedNext = NextLaunch.Of(shell.CurrentGraphics(),shell.OverlayText()); };
                Func<string,bool> says = when => shell.RowSaid("dlss_nr").Contains(shell.M("menu.when." + when)) && !shell.RowSaid("dlss_nr").Contains(shell.M(when == "live" ? "menu.when.launch" : "menu.when.live"));
                shell.CardIs(card.Item1,0x10de,16,null,GraphicsSettings.Defaults());
                start();
                shell.RowChoose("dlss_nr",2);
                need(shell.RowWaits("dlss_nr") == card.Item2 && says(card.Item2 ? "launch" : "live"),where + ", off at the start: turned on, it " + (card.Item2 ? "waits" : "runs at once"));
                shell.RowChoose("dlss_nr",0);
                need(!shell.RowWaits("dlss_nr"),where + ": back to off, no mark");
                shell.RowChoose("dlss_nr",1);
                start();
                need(says("live"),where + ", on at the start: it changes at once");
                shell.RowChoose("dlss_nr",0);
                need(!shell.RowWaits("dlss_nr") && says("live"),where + ", on at the start: turned off at once");
                shell.playing = false; shell.playGame = null; shell.launchedNext = null;
            }
            {
                string where = code + ": the lighter DLSS";
                Action start = delegate { shell.playing = true; shell.playGame = shell.current; shell.launchedNext = NextLaunch.Of(shell.CurrentGraphics(),shell.OverlayText()); };
                Func<string,bool> says = when => shell.RowSaid("dlss_int8").Contains(shell.M("menu.when." + when)) && !shell.RowSaid("dlss_int8").Contains(shell.M(when == "live" ? "menu.when.launch" : "menu.when.live"));
                shell.CardIs("NVIDIA GeForce RTX 3070",0x10de,8,null,GraphicsSettings.Defaults());
                start();
                shell.RowChoose("dlss_int8",1);
                need(shell.RowWaits("dlss_int8") && says("launch"),where + ", off at the start: turned on, it waits");
                shell.RowChoose("dlss_int8",0);
                need(!shell.RowWaits("dlss_int8"),where + ": back to off, no mark");
                shell.RowChoose("dlss_int8",1);
                start();
                shell.RowChoose("dlss_int8",2);
                need(!shell.RowWaits("dlss_int8") && says("live"),where + ", on at the start: it changes at once");
                shell.RowChoose("dlss_int8",0);
                need(!shell.RowWaits("dlss_int8") && says("live"),where + ", on at the start: turned off at once");
                shell.playing = false; shell.playGame = null; shell.launchedNext = null;
            }
            FlowBadges(shell,code,need);
        }
        Console.WriteLine("nextBadge: a mark only on what waits for the next start, for a change made during the game, until it ends or comes back, in " + Locale.Codes.Length + " languages");
    }

    static void FlowBadges(Shell shell,string code,Action<bool,string> need) {
        const string Row = "middle_image"; const int Off = 0, On = 1, Auto = 2;
        Func<string,bool> says = when => shell.RowSaid(Row).Contains(shell.M("menu.when." + when)) && !shell.RowSaid(Row).Contains(shell.M(when == "live" ? "menu.when.launch" : "menu.when.live"));
        foreach (var start in new[]{ Tuple.Create(Auto,(bool?)null,true), Tuple.Create(On,(bool?)null,true), Tuple.Create(Off,(bool?)null,false),
            Tuple.Create(Auto,(bool?)true,true), Tuple.Create(Auto,(bool?)false,false), Tuple.Create(Off,(bool?)false,false) }) {
            var caps = start.Item2 == null ? null : new Dictionary<string,object> { {Row,new Dictionary<string,object> { {"ready",start.Item2.Value} }} };
            shell.CardIs("NVIDIA GeForce RTX 5080",0x10de,16,caps,GraphicsSettings.Defaults());
            shell.RowChoose(Row,start.Item1);
            need(!shell.RowWaits(Row) && says("live"),code + ": Indica Flow, no game: no mark");
            shell.playing = true; shell.playGame = shell.current; shell.launchedNext = NextLaunch.Of(shell.CurrentGraphics(),shell.OverlayText());
            foreach (int now in new[]{start.Item1,Off,On,Auto,Off,Auto,On}) {
                shell.RowChoose(Row,now);
                string where = code + ": Indica Flow, started with " + start.Item1 + ", ready " + (start.Item2 == null ? "not told" : start.Item2.Value.ToString()) + ", now " + now;
                need(shell.RowWaits(Row) == (!start.Item3 && now != Off && now != start.Item1),where + ": the mark");
                need(says(start.Item3 ? "live" : "launch"),where + ": when it applies");
            }
            shell.playing = false; shell.playGame = null; shell.launchedNext = null;
        }
    }
    internal static void NarrowRowsChecks(string home) {
        UiContext();
        Motion.Still = true;
        var problems = new List<string>();
        int rows = 0;
        foreach (string code in new[]{"en","fr","de","ru"})
            foreach (var size in new[]{ new Size(853,900), new Size(960,620), new Size(1100,900), new Size(1280,900), WideSize }) {
                var shell = SettingsWindow(home,code);
                shell.view = size; shell.Draw();
                foreach (var part in MenuMap.Pages.SelectMany(p => p.Parts).Where(p => p.Fold)) shell.settingFolds.Add(part.Id);
                foreach (var page in MenuMap.Pages) {
                    string where = code + " " + size.Width + " " + page.Id;
                    shell.settingPage = page.Id; shell.lastPageFailure = null;
                    shell.RenderPage(false);
                    for (int pass = 0; pass < 2; pass++) { shell.root.Measure(size); shell.root.Arrange(new Rect(size)); shell.root.UpdateLayout(); }
                    if (shell.lastPageFailure != null) { problems.Add(where + ": " + shell.lastPageFailure.Message); continue; }
                    var pane = shell.pane;
                    foreach (var words in Below<TextBlock>(pane.Help).Where(t => System.Windows.Controls.Primitives.LayoutInformation.GetLayoutClip(t) != null)) problems.Add(where + ": the help cuts \u00ab " + words.Text + " \u00bb");
                    double left = pane.List.TransformToAncestor(shell.root).Transform(new Point()).X, right = left + pane.List.ActualWidth;
                    foreach (var row in pane.Rows.Values) {
                        var host = row.View.Host;
                        if (host.ActualWidth <= 0) { problems.Add(where + ": " + row.Id + " has no width"); continue; }
                        rows++;
                        var at = host.TransformToAncestor(shell.root).TransformBounds(new Rect(host.RenderSize));
                        if (at.Left < left - 0.5 || at.Right > right + 0.5) problems.Add(where + ": " + row.Id + " out of the list");
                        if (row.Control == null || row.Control.ActualWidth <= 0) continue;
                        if (row.Now.Kind == RowKind.Switch && LogicalAll<CheckBox>(row.Control).Single().IsChecked.HasValue != row.Now.At >= 0) problems.Add(where + ": " + row.Id + " looks turned while it is left to the game");
                        var control = row.Control.TransformToAncestor(shell.root).TransformBounds(new Rect(row.Control.RenderSize));
                        if (control.Left < at.Left - 0.5 || control.Right > at.Right + 0.5 || control.Top < at.Top - 0.5 || control.Bottom > at.Bottom + 0.5) problems.Add(where + ": the control of " + row.Id + " out of its row");
                        if (row.Now.Kind == RowKind.Segment && Math.Abs(control.Width - ControlColumn) > 0.5) problems.Add(where + ": the choices of " + row.Id + " are " + control.Width + " wide, not " + ControlColumn);
                        var label = row.View.Label.TransformToAncestor(shell.root).TransformBounds(new Rect(row.View.Label.RenderSize));
                        if (label.Right > control.Left + 0.5 && label.Bottom > control.Top + 0.5 && label.Top < control.Bottom - 0.5) problems.Add(where + ": the name of " + row.Id + " under its control");
                    }
                    problems.AddRange(BrokenWords(pane.List).Select(w => where + ": " + w));
                }
                shell.playing = true; shell.playGame = shell.current; shell.launchedNext = NextLaunch.Of(shell.CurrentGraphics(),shell.OverlayText());
                shell.RowChoose("ray_tracing_mode",0); shell.RowChoose("texture_detail",1);
                shell.settingPage = "graphics"; shell.RenderPage(false);
                for (int pass = 0; pass < 2; pass++) { shell.root.Measure(size); shell.root.Arrange(new Rect(size)); shell.root.UpdateLayout(); }
                var said = LogicalAll<TextBlock>(shell.pane.Bar).FirstOrDefault(t => t.Text == shell.PresetLine(shell.current));
                if (said == null) { problems.Add(code + " " + size.Width + ": two changes, the bar does not say them"); continue; }
                double given = said.ActualWidth;
                foreach (var button in LogicalAll<Button>(shell.pane.Bar)) {
                    var at = button.TransformToAncestor(shell.pane.Bar).TransformBounds(new Rect(button.RenderSize));
                    if (at.Left < 17 || at.Right > shell.pane.Bar.ActualWidth - 17) problems.Add(code + " " + size.Width + ": " + NameOf(button) + " out of the bar");
                }
                said.Measure(new Size(Double.PositiveInfinity,Double.PositiveInfinity));
                if (said.DesiredSize.Width > given + 0.5) problems.Add(code + " " + size.Width + ": the bar cuts \u00ab " + said.Text + " \u00bb");
                shell.settingPage = MenuMap.Pages[0].Id; shell.RenderPage(false);
                for (int pass = 0; pass < 2; pass++) { shell.root.Measure(size); shell.root.Arrange(new Rect(size)); shell.root.UpdateLayout(); }
                var card = shell.pane.Rows[MenuMap.Preset].View.Host;
                Func<FrameworkElement,Rect> inCard = e => e.TransformToAncestor(card).TransformBounds(new Rect(e.RenderSize));
                var acts = Below<Button>(card).Where(b => VisibleInLayout(b) && new[]{ shell.M("preset.revert"), shell.M("preset.save") }.Contains(NameOf(b))).ToList();
                if (acts.Count != 2) problems.Add(code + " " + size.Width + ": " + acts.Count + " buttons on the preset, not Revert and Save");
                foreach (var words in Below<TextBlock>(card).Where(t => VisibleInLayout(t) && t.ActualWidth > 0 && !acts.Any(b => b.IsAncestorOf(t))).ToList()) {
                    var at = inCard(words); double shown = words.ActualWidth;
                    if (at.Top < 5 || at.Bottom > card.ActualHeight - 5 || acts.Any(b => inCard(b).IntersectsWith(at))) problems.Add(code + " " + size.Width + ": \u00ab " + words.Text + " \u00bb does not fit the preset");
                    words.Measure(new Size(Double.PositiveInfinity,Double.PositiveInfinity));
                    if (words.TextWrapping == TextWrapping.NoWrap && words.DesiredSize.Width - words.Margin.Left - words.Margin.Right > shown + 0.5) problems.Add(code + " " + size.Width + ": the preset cuts \u00ab " + words.Text + " \u00bb");
                }
            }
        if (rows == 0) problems.Add("no row measured");
        if (problems.Count > 0) throw new InvalidOperationException("narrowRows: " + problems.Count + " problem(s): " + String.Join(" | ",problems.Take(12)));
        Console.WriteLine("narrowRows: " + rows + " rows whole inside the list, their names beside their controls, every page with its folds open, no word cut in two, the first help, the bar of the changes and the preset with its two buttons whole, 5 window widths, 4 languages");
    }

    void OpenedFoldsSeen(Action<bool,string> need) {
        int moved = 0;
        foreach (var page in MenuMap.Pages) {
            settingFolds.Clear(); settingPage = page.Id; LayPage(new Size(960,620));
            var scroll = pane.Scroll;
            foreach (var shown in pane.Parts.Where(p => p.Head != null && p.Frame.Visibility == Visibility.Visible && MenuMap.Path(p.Part).Count(x => x.Fold) == 1).ToList()) {
                string name = page.Id + ", " + shown.Part.Id;
                scroll.ScrollToVerticalOffset(scroll.VerticalOffset + shown.Head.TranslatePoint(new Point(0,shown.Head.ActualHeight),scroll).Y - scroll.ViewportHeight);
                root.UpdateLayout();
                double before = scroll.VerticalOffset;
                shown.Head.RaiseEvent(new MouseButtonEventArgs(Mouse.PrimaryDevice,0,MouseButton.Left) { RoutedEvent = PreviewMouseLeftButtonDownEvent });
                Press(shown.Head,true); root.UpdateLayout();
                need(Math.Abs(scroll.VerticalOffset - before) < 0.5,name + ": a click of the mouse moves the page under it");
                Press(shown.Head,false); root.UpdateLayout();
                Press(shown.Head,true); root.UpdateLayout();
                double top = shown.Frame.TranslatePoint(new Point(),scroll).Y, bottom = top + shown.Frame.ActualHeight;
                need(top >= 0 && top + shown.Head.ActualHeight <= scroll.ViewportHeight + 0.5,name + ": its name leaves the page when a key opens it (" + top + ")");
                need(bottom <= scroll.ViewportHeight + 0.5 || top <= 12.5,name + ": its rows stay under the page when a key opens it (" + top + " to " + bottom + " of " + scroll.ViewportHeight + ")");
                if (scroll.VerticalOffset > before + 0.5) moved++;
                Press(shown.Head,false); root.UpdateLayout();
            }
        }
        need(moved > 0,"no fold opened at the end of a page");
    }
    static void SectionsLeftOpenSeen(string home,Action<bool,string> need) {
        var shell = SettingsWindow(home,"en");
        var games = shell.prefs.library.ToList();
        var general = new StackPanel(); shell.BuildSection("general",general);
        var choice = LogicalAll<CheckBox>(general).Single(b => NameOf(b) == shell.T("expandSections"));
        Func<FrameworkElement,string,bool> opened = (part,title) => LogicalAll<ToggleButton>(part).Single(b => NameOf(b) == shell.T(title)).IsChecked == true;
        foreach (bool open in new[]{ false,true,false }) {
            string where = open ? "every section open, " : "sections closed, ";
            Press(choice,open);
            need(shell.prefs.expandSections == open,where + "not kept");
            shell.page = "details"; shell.detailsTab = "settings";
            foreach (var page in MenuMap.Pages) {
                shell.settingPage = page.Id; shell.RenderPage(false);
                foreach (var shown in shell.pane.Parts.Where(p => p.Head != null && p.Frame.Visibility == Visibility.Visible))
                    need(shown.Open == open && shown.Rows.Children.Count == (open ? shown.Models.Count : 0),where + page.Id + ": " + shown.Part.Id);
            }
            shell.detailsTab = "mods"; shell.RenderPage(false);
            need(opened(shell.stage,"modsRemovedTitle") == open,where + "the mods taken out");
            shell.prefs.library.Clear(); shell.OpenSetup(); shell.setupStep = SetupIndex("shaders"); shell.RenderPage(false);
            need(opened(shell.stage,"setupFolders") == open,where + "the folders of the setup");
            shell.prefs.library.AddRange(games); shell.current = games[0];
            shell.overlay.Children.Clear();
            shell.BuildStopped(new Crash { Game = games[0], Code = 1, EngineCode = 4, Cause = "crash", Summary = "the game crashed", Duration = TimeSpan.FromMinutes(3), Detail = "a line" });
            need(opened(shell.overlay,"details") == open,where + "the details after a stop");
            shell.overlay.Children.Clear();
            shell.BuildReport(null,Diagnostics.Parts.Names.ToDictionary(n => n,n => 1),true);
            need(!opened(shell.overlay,"reportPreview"),where + "the preview of a report, read before anyone asks for it");
            shell.overlay.Children.Clear();
        }
        string folder = Path.Combine(home,"sections"); Directory.CreateDirectory(folder);
        foreach (bool open in new[]{ true,false }) {
            new Preferences { expandSections = open }.Write(folder);
            var kept = Preferences.Load(folder);
            need(kept.expandSections == open && new Shell(home,kept,true).settingFolds.Count > 0 == open,"sections " + (open ? "open" : "closed") + ", lost by the next start");
        }
    }
    internal static void SettingsLayoutChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("settingsLayout: " + what); };
        var places = new Dictionary<string,string>();
        foreach (string code in Locale.Codes) {
            var shell = SettingsWindow(home,code);
            shell.RenderPage(false);
            need(shell.lastPageFailure == null,code + ": the page is built (" + (shell.lastPageFailure == null ? "" : shell.lastPageFailure.Message) + ")");
            var pages = LogicalAll<RadioButton>(shell.pane.Pages).ToList();
            need(pages.Select(NameOf).SequenceEqual(MenuMap.Pages.Select(p => shell.M(p.Label))),code + ": F10's pages in its order (" + String.Join(" | ",pages.Select(NameOf)) + ")");
            need(pages.Count(p => p.IsChecked == true) == 1 && pages[0].IsChecked == true,code + ": Quick settings first");
            need(LogicalTexts(shell.pane.Help).FirstOrDefault() == shell.pane.Rows[MenuMap.Preset].Now.Label && shell.pane.Rows[MenuMap.Preset].View.Selected,code + ": the help starts on the first row (" + LogicalTexts(shell.pane.Help).FirstOrDefault() + ")");
            for (int i = 0; i < MenuMap.Pages.Count; i++) {
                var page = MenuMap.Pages[i];
                shell.settingFolds.Clear();
                pages = LogicalAll<RadioButton>(shell.pane.Pages).ToList();
                pages[i].IsChecked = true;
                need(shell.settingPage == page.Id && shell.pane.Parts.Select(p => p.Part.Id).SequenceEqual(page.Parts.Select(p => p.Id)),code + " " + page.Id + ": its groups");
                foreach (var shown in shell.pane.Parts.Where(p => p.Head != null)) {
                    need(!shown.Open && shown.Rows.Children.Count == 0,code + " " + shown.Part.Id + ": closed at first");
                    need(NameOf(shown.Head).StartsWith(shell.M(shown.Part.Label),StringComparison.Ordinal),code + " " + shown.Part.Id + ": its name (" + NameOf(shown.Head) + ")");
                }
                foreach (var shown in shell.pane.Parts.Where(p => p.Head != null && p.Frame.Visibility == Visibility.Visible).ToList()) {
                    shown.Head.IsChecked = true; shown.Head.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                    need(shell.settingFolds.Contains(shown.Part.Id) && shown.Rows.Children.Count == shown.Models.Count,code + " " + shown.Part.Id + ": it opens on its rows");
                }
                foreach (var shown in shell.pane.Parts) foreach (var row in shown.Models) {
                    need(row.Label.Length > 0 && !row.Label.StartsWith("menu.",StringComparison.Ordinal) && !row.Label.StartsWith("panel.",StringComparison.Ordinal),code + " " + row.Id + ": its name (" + row.Label + ")");
                    need(row.Labels.All(l => l != null && !l.StartsWith("menu.",StringComparison.Ordinal) && !l.StartsWith("choice.",StringComparison.Ordinal)),code + " " + row.Id + ": its values (" + String.Join(" | ",row.Labels) + ")");
                    need(row.Kind != RowKind.Switch && Array.IndexOf(row.Labels,shell.M("off")) > 0 == false || row.Kind == RowKind.Switch,code + " " + row.Id + ": Off comes first (" + String.Join(" | ",row.Labels) + ")");
                    string place = row.Labels.Length + " " + row.At + " " + row.Rest, first;
                    if (!places.TryGetValue(row.Id,out first)) places[row.Id] = place;
                    else if (row.Id != "language") need(place == first,code + " " + row.Id + ": its choices in the order of the other languages (" + String.Join(" | ",row.Labels) + ")");
                }
            }
            foreach (var shown in shell.pane.Parts.Where(p => p.Head != null && p.Open).Take(1)) {
                shown.Head.IsChecked = false; shown.Head.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                need(!shell.settingFolds.Contains(shown.Part.Id),code + ": a fold closes");
            }
            shell.LayPage(new Size(960,620));
            need(((ScrollViewer)LogicalTreeHelper.GetParent(shell.pane.Pages)).ScrollableHeight < 0.5,code + ": the list of the pages scrolls at 960 x 620");
            if (code == "en") shell.OpenedFoldsSeen(need);
        }
        SectionsLeftOpenSeen(home,need);
        Console.WriteLine("settingsLayout: F10's " + MenuMap.Pages.Count + " pages in its order, their groups and folds closed at first, the help on the first row, every name and value said, Off first, in " + Locale.Codes.Length + " languages; every section open at first when asked, but the preview of a report");
    }
}
}
