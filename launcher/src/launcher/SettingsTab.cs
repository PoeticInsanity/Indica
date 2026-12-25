// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    const double SettingsHelpWidth = 272, SettingsWidest = ContentColumn.Side + ContentColumn.Widest;
    const string FoldPicked = "fold:";

    sealed class ShownRow {
        internal string Id, Drawn, Place;
        internal SettingRow Now;
        internal RowView View;
        internal FrameworkElement Control;
        internal bool Inner;
    }
    sealed class ShownPart {
        internal MenuPart Part;
        internal FrameworkElement Frame;
        internal ToggleButton Head;
        internal StackPanel Rows, Inner;
        internal List<SettingRow> Models = new List<SettingRow>();
        internal bool Open { get { return Head == null || Head.IsChecked == true; } }
    }
    sealed class SettingsPane {
        internal GameEntry Game;
        internal bool Narrow;
        internal RowsNow Now;
        internal StackPanel List;
        internal ScrollViewer Scroll;
        internal Swap Turned;
        internal ScrollViewer Help;
        internal Border Bar, Notice, Beside;
        internal Panel Pages;
        internal FrameworkElement Wide;
        internal Button Defaults, Guide;
        internal readonly List<ShownPart> Parts = new List<ShownPart>();
        internal readonly Dictionary<string,ShownRow> Rows = new Dictionary<string,ShownRow>();
        internal readonly Dictionary<string,MenuPart> Found = new Dictionary<string,MenuPart>();
    }
    SettingsPane pane;
    string settingPage = MenuMap.Quick, settingPicked;
    readonly HashSet<string> settingFolds = new HashSet<string>();
    void SetFolds() {
        removedOpen = setupFolders = prefs.expandSections;
        settingFolds.Clear();
        if (prefs.expandSections) settingFolds.UnionWith(MenuMap.Pages.SelectMany(p => p.Parts).Where(p => p.Fold).Select(p => p.Id));
    }

    bool SettingsShown { get { return page == "details" && detailsTab == "settings"; } }
    string SettingsPlace(GameEntry g) { return TabKey(g,"settings") + "|" + settingPage; }

    FrameworkElement SettingsTab(GameEntry g) {
        StartBar(g);
        double beside = SettingsSide();
        bool narrow = view.Width - RailWidth < beside + SettingsHelpWidth + 520;
        pane = new SettingsPane { Game = g, Narrow = narrow };
        var mine = pane;
        var root = new Grid();
        root.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(beside) });
        root.ColumnDefinitions.Add(new ColumnDefinition { MaxWidth = SettingsWidest - beside - (narrow ? 0 : SettingsHelpWidth) });
        if (narrow) { root.RowDefinitions.Add(new RowDefinition()); root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto }); }
        else root.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(SettingsHelpWidth) });

        var side = SettingsPages(g);
        if (narrow) Grid.SetRowSpan(side,2);
        root.Children.Add(side);

        pane.List = SettingsList();
        pane.Turned = new Swap { Child = pane.List };
        pane.Scroll = PageScroller(new ScrollViewer { Style = S("PageScroll"), Content = pane.Turned, VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Focusable = false, PanningMode = PanningMode.VerticalOnly });
        pane.Scroll.ScrollChanged += delegate { if (pane == mine && mine.Scroll.IsLoaded && mine.Scroll.IsVisible && settingsQuery.Length == 0) scrollKept[SettingsPlace(g)] = mine.Scroll.VerticalOffset; };
        pane.Bar = new Border { Visibility = Visibility.Collapsed };
        pane.Notice = new Border { Margin = new Thickness(18,TabTop - 4,18,0), Visibility = Visibility.Collapsed };
        var middle = new DockPanel();
        DockPanel.SetDock(pane.Bar,Dock.Bottom); middle.Children.Add(pane.Bar);
        DockPanel.SetDock(pane.Notice,Dock.Top); middle.Children.Add(pane.Notice);
        middle.Children.Add(pane.Scroll);
        middle.PreviewKeyDown += SettingKeys;
        Grid.SetColumn(middle,1); root.Children.Add(middle);

        pane.Help = new ScrollViewer { Style = S("PageScroll"), VerticalScrollBarVisibility = ScrollBarVisibility.Auto, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Focusable = false };
        pane.Beside = new Border { BorderBrush = P("Edge"), BorderThickness = narrow ? new Thickness(0,1,0,0) : new Thickness(1,0,0,0), Child = pane.Help,
            Margin = narrow ? new Thickness(18,0,18,0) : new Thickness(), MaxHeight = narrow ? 148 : Double.PositiveInfinity };
        Grid.SetColumn(pane.Beside,narrow ? 1 : 2); Grid.SetRow(pane.Beside,narrow ? 1 : 0);
        root.Children.Add(pane.Beside);
        if (narrow) {
            ScrollFade.SetSoft(pane.Scroll,true); ScrollFade.SetSoft(pane.Help,true);
            root.SizeChanged += delegate { mine.Beside.MaxHeight = Math.Min(148,Math.Round(root.ActualHeight * 0.36)); };
        }

        ShowSettings();
        if (settingsQuery.Length == 0) pane.Scroll.Loaded += delegate { BackTo(mine.Scroll,SettingsPlace(g)); };
        root.Unloaded += delegate { FlushSlide(); };
        TakeMeasuredRuns();
        return root;
    }

    double SettingsSide() {
        Func<string,double,FontWeight,double> length = (text,size,weight) => new FormattedText(text,CultureInfo.InvariantCulture,FlowDirection.LeftToRight,
            new Typeface(Theme.Text,FontStyles.Normal,weight,FontStretches.Normal),size,Brushes.Black,1.0).WidthIncludingTrailingWhitespace;
        double names = MenuMap.Pages.Max(p => length(M(p.Label),Tokens.Number("type.nav.size"),FontWeights.Medium)) + 56;
        double words = new[]{T("docsGuide"),T("settingsDefaults")}.SelectMany(l => l.Split(' ')).Max(w => length(w,13,FontWeights.Normal)) + 52;
        return ContentColumn.Side - 4 + Math.Ceiling(Math.Max(SideLeast,Math.Min(SideMost,Math.Max(names,words))));
    }
    FrameworkElement SettingsPages(GameEntry g) {
        var pages = MenuMap.Pages;
        var column = new DockPanel { Margin = new Thickness(ContentColumn.Side - 12,TabTop - 4,8,18), LastChildFill = false };
        var search = SideSearch();
        settingsSearch.PreviewKeyDown += SearchToFirst;
        DockPanel.SetDock(search,Dock.Top); column.Children.Add(search);
        var list = (Panel)SideList(T("gameSettings"),pages.Select(p => p.Icon).ToArray(),pages.Select(p => M(p.Label)).ToArray(),
            settingsQuery.Length > 0 ? -1 : pages.FindIndex(p => p.Id == settingPage),i => OpenSettingPage(pages[i].Id));
        pane.Pages = list; list.KeyDown += PageKeys;
        var body = new ScrollViewer { Style = S("PageScroll"), Content = list, VerticalScrollBarVisibility = ScrollBarVisibility.Auto, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Focusable = false,
            Margin = new Thickness(0,0,-8,0) };
        list.Margin = new Thickness(0,0,8,0); ScrollFade.SetSoft(body,true);
        var foot = new StackPanel { Margin = new Thickness(0,10,0,0) };
        try {
            var settingsNow = GraphicsFor(g);
            var state = PresetStateOf(settingsNow);
            foreach (var wide in QuickWidePresets()) {
                var chosen = wide;
                string label = PresetTitle(chosen), line = PresetLineOf(chosen,settingsNow,PcFor(settingsNow));
                string warning = PresetDisplayWarning(chosen,settingsNow);
                var link = SideLink(label,"monitor",delegate {
                    if (warning != null) Ask(label,warning + "\n" + line,T("goalApply"),delegate { PickPreset(g,chosen); });
                    else PickPreset(g,chosen);
                });
                link.ToolTip = warning == null ? line : line + "\n" + warning;
                AutomationProperties.SetHelpText(link,link.ToolTip as string ?? "");
                AutomationProperties.SetName(link,label + ", 32:9");
                link.IsEnabled = !state.Preset.Is(chosen) || state.Custom;
                foot.Children.Add(link);
            }
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        foot.Children.Add(pane.Guide = SideLink(T("docsGuide"),"file-text",delegate { OpenGuide(PageGuide); }));
        foot.Children.Add(pane.Defaults = SideLink(T("settingsDefaults"),"rotate-ccw",delegate { AskDefaults(g); }));
        DockPanel.SetDock(foot,Dock.Bottom); column.Children.Add(foot);
        DockPanel.SetDock(body,Dock.Top); column.Children.Add(body);
        return column;
    }
    Button SideLink(string label,string icon,Action act) {
        var row = new DockPanel();
        var mark = Icons.Draw(icon,16,null); mark.Margin = new Thickness(0,1,13,0); mark.VerticalAlignment = VerticalAlignment.Top;
        DockPanel.SetDock(mark,Dock.Left); row.Children.Add(mark);
        var words = Words(label,13,18,P("Muted"),400,true); row.Children.Add(words);
        var link = new Button { Style = S("SheetItem"), Content = row, HorizontalContentAlignment = HorizontalAlignment.Stretch, MinHeight = 34, Padding = new Thickness(13,6,8,6) };
        Icons.Follow(mark,words,TextBlock.ForegroundProperty);
        link.MouseEnter += delegate { words.Foreground = P("Ink"); };
        link.MouseLeave += delegate { words.Foreground = P("Muted"); };
        AutomationProperties.SetName(link,label);
        link.Click += delegate { Guard(act); };
        return link;
    }
    void OpenSettingPage(string id) {
        bool asked = settingsQuery.Length > 0;
        if (!asked && id == settingPage) return;
        Guard(FlushSlide);
        int way = MenuMap.Pages.FindIndex(p => p.Id == id) - MenuMap.Pages.FindIndex(p => p.Id == settingPage);
        settingPage = id; settingPicked = null; LetKeyGo();
        if (asked) { settingsSearch.Text = ""; return; }
        pane.List = SettingsList();
        ShowSettings();
        pane.Turned.Turn(pane.List,Rise(way),pane.Scroll);
        BackTo(pane.Scroll,SettingsPlace(pane.Game));
    }
    static StackPanel SettingsList() { return new StackPanel { Margin = new Thickness(18,TabTop - 4,18,28) }; }
    string PageGuide { get { return GuidePath(Guides.MenuPages[MenuMap.Pages.FindIndex(p => p.Id == settingPage)]); } }
    void MarkPages() {
        string guide = PageGuide;
        pane.Guide.Visibility = guide == null ? Visibility.Collapsed : Visibility.Visible;
        pane.Guide.ToolTip = guide == null ? null : System.IO.Path.GetFileName(guide);
        for (int i = 0; i < pane.Pages.Children.Count; i++) {
            var item = pane.Pages.Children[i] as RadioButton;
            bool on = settingsQuery.Length == 0 && MenuMap.Pages[i].Id == settingPage;
            if (item != null && item.IsChecked != on) item.IsChecked = on;
        }
    }

    void ShowSettings() {
        pane.Parts.Clear(); pane.Rows.Clear(); pane.Found.Clear(); pane.List.Children.Clear();
        MarkPages();
        if (settingsQuery.Length == 0) foreach (var part in MenuMap.PageOf(settingPage).Parts) pane.Parts.Add(DrawPart(part));
        FillSettings();
    }
    ShownPart DrawPart(MenuPart part) {
        var outer = part.Within == null ? null : pane.Parts.First(p => p.Part.Id == part.Within);
        Panel place = outer == null ? pane.List : outer.Inner;
        var shown = new ShownPart { Part = part, Rows = new StackPanel(), Inner = new StackPanel() };
        Panel body;
        if (part.Fold) {
            var inside = Fold(place,M(part.Label),settingFolds.Contains(part.Id),open => FoldTurned(shown,open),part.Support ? M("menu.flag.support") : null);
            var stack = (StackPanel)inside.Parent;
            shown.Head = (ToggleButton)stack.Children[0]; shown.Frame = (FrameworkElement)stack.Parent; shown.Rows.Tag = FoldTag;
            shown.Head.MouseEnter += delegate { PickSetting(FoldPicked + part.Id); };
            shown.Head.GotKeyboardFocus += delegate { PickSetting(FoldPicked + part.Id); };
            body = inside;
        } else {
            var group = new StackPanel { Margin = new Thickness(0,outer == null && place.Children.Count == 0 ? 0 : part.Label == null ? 14 : 24,0,0) };
            if (part.Label != null) GroupTitle(group,M(part.Label)).Margin = new Thickness(16,0,10,6);
            place.Children.Add(group);
            shown.Frame = group; body = group;
        }
        body.Children.Add(shown.Rows); body.Children.Add(shown.Inner);
        return shown;
    }
    void FoldTurned(ShownPart shown,bool open) {
        if (open) settingFolds.Add(shown.Part.Id); else settingFolds.Remove(shown.Part.Id);
        if (!open) foreach (var nested in pane.Parts.Where(p => p.Part.Within == shown.Part.Id && p.Head != null && p.Open)) {
            nested.Head.IsChecked = false;
            nested.Head.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
        }
        if (open) FillSettings();
    }

    bool RefreshSettings() {
        if (!SettingsShown || pane == null || pane.Game != current) return false;
        FillSettings();
        return true;
    }
    void FillSettings() {
        if (sliding != null) return;
        pane.Now = RowsFor(pane.Game);
        waitingRows = WaitingRows(pane.Now);
        if (settingsQuery.Length > 0) FillFound();
        else {
            foreach (var shown in pane.Parts) shown.Models = ModelsOf(shown.Part,pane.Now);
            var filled = new HashSet<string>(pane.Parts.Where(p => p.Models.Count > 0).SelectMany(p => MenuMap.Path(p.Part)).Select(p => p.Id));
            var kept = new HashSet<string>();
            foreach (var shown in pane.Parts) {
                shown.Frame.Visibility = filled.Contains(shown.Part.Id) ? Visibility.Visible : Visibility.Collapsed;
                if (!MenuMap.Path(shown.Part).All(p => !p.Fold || settingFolds.Contains(p.Id))) { shown.Rows.Children.Clear(); continue; }
                PlaceRows(shown.Rows,shown.Models,null);
                kept.UnionWith(shown.Models.Select(m => m.Id));
            }
            foreach (string gone in pane.Rows.Keys.Where(id => !kept.Contains(id)).ToList()) pane.Rows.Remove(gone);
        }
        pane.Defaults.IsEnabled = DefaultsOffered(pane.Game,pane.Now.G,ChangedIn(pane.Game,pane.Now.G).Count);
        ShowNotice();
        ShowBar();
        ShowHelp();
        FillWide();
    }
    List<SettingRow> ModelsOf(MenuPart part,RowsNow n) {
        var rows = new List<SettingRow>();
        foreach (string id in part.Shortcuts.Length > 0 ? part.Written.Concat(part.Shortcuts) : MenuMap.RowsOf(part)) AddModel(rows,id,n);
        return rows;
    }
    void AddModel(List<SettingRow> rows,string id,RowsNow n) {
        var row = MakeRow(id,n);
        if (row != null) { row.Waits = waitingRows.Contains(id); rows.Add(row); }
        if (id == "reflex") AddModel(rows,AntiLagRow,n);
    }

    void PlaceRows(StackPanel rows,List<SettingRow> models,Func<string,string> place) {
        for (int i = 0; i < models.Count; i++) {
            var now = models[i];
            ShownRow row;
            if (!pane.Rows.TryGetValue(now.Id,out row)) pane.Rows[now.Id] = row = new ShownRow { Id = now.Id, Inner = rows.Tag as string == FoldTag };
            row.Now = now;
            row.Place = place == null ? null : place(now.Id);
            var old = row.View == null ? null : row.View.Host;
            bool held = old != null && old.IsKeyboardFocusWithin;
            if (old == null || row.Drawn != FaceOf(row)) DrawRow(row);
            var host = row.View.Host;
            if (old != null && old != host && old.Parent != null) ((Panel)old.Parent).Children.Remove(old);
            if (host.Parent != rows || rows.Children.IndexOf(host) != i) {
                if (host.Parent != null) ((Panel)host.Parent).Children.Remove(host);
                rows.Children.Insert(i,host);
            }
            if (old != host || place != null) NameRow(row);
            if (held && old != host) FocusRow(row);
        }
        while (rows.Children.Count > models.Count) rows.Children.RemoveAt(rows.Children.Count - 1);
    }
    void NameRow(ShownRow row) {
        if (row.Id == MenuMap.Preset && row.Place == null) return;
        ShowFound(row.View.Label,row.Now.Label,settingsQuery);
        if (row.Now.Flag != null) row.View.Label.Inlines.Add(new Run("  " + row.Now.Flag) { FontSize = 12.5, FontWeight = FontWeights.Normal, Foreground = P("Faint") });
    }
    static string FaceOf(ShownRow row) { return row.Now.Face + "\n" + row.Place; }
    void DrawRow(ShownRow row) {
        var now = row.Now;
        if (now.Id == MenuMap.Preset && row.Place == null) row.View = PresetView(now);
        else {
            var bench = new StackPanel { Tag = row.Inner ? FoldTag : null };
            row.Control = SettingControl(row);
            row.View = Entry(bench,now.Label,row.Control,row.Place,SettingMark(now));
            bench.Children.Clear();
            if (row.Place != null) LeadsHome(row);
            if (now.HiddenBy != null) row.View.Label.Foreground = P("Muted");
        }
        string id = row.Id;
        row.View.Picked = delegate { PickSetting(id); };
        if (!now.Free) {
            row.View.Host.Focusable = true; row.View.Host.FocusVisualStyle = S("RingSquare");
            AutomationProperties.SetName(row.View.Host,String.Join(", ",new[]{now.Label,now.Value,now.Lock}.Where(x => !String.IsNullOrEmpty(x))));
        }
        if (row.Control != null && now.Help != null) AutomationProperties.SetHelpText(row.Control,now.Help);
        row.View.Selected = settingPicked == id;
        row.Drawn = FaceOf(row);
    }
    FrameworkElement SettingMark(SettingRow now) {
        if (now.Asks) return Icons.Draw("triangle-exclamation-point",16,P("Amber"));
        if (!now.Waits) return null;
        var row = new StackPanel { Orientation = Orientation.Horizontal, ToolTip = M(now.When == SettingRow.Pause ? "menu.when.pause" : "menu.when.launch") };
        var dot = Theme.Dot(P(now.When == SettingRow.Pause ? "Teal" : "Amber")); dot.VerticalAlignment = VerticalAlignment.Center; dot.Margin = new Thickness(0,1,7,0);
        row.Children.Add(dot);
        row.Children.Add(Words(M("menu.status.next"),12.5,17,P("Muted")));
        return row;
    }

    FrameworkElement SettingControl(ShownRow row) {
        var now = row.Now;
        string name = now.Label;
        bool blank = now.At < 0 && now.Kind != RowKind.Switch && now.Labels.Length > 0;
        var labels = blank ? new[]{now.Other ?? ""}.Concat(now.Labels).ToArray() : now.Labels;
        Func<string[],string[]> under = list => blank && list != null ? new string[]{null}.Concat(list).ToArray() : list;
        string[] off = under(now.Off), beside = under(now.Beside);
        int at = blank ? 0 : now.At;
        Action<int> pick = i => ChooseSetting(row,blank ? i - 1 : i,!blank);
        switch (now.Kind) {
            case RowKind.Switch: {
                var turn = Switch(name,now.At < 0 ? (bool?)null : now.At == 1,now.Free,on => ChooseSetting(row,on ? 1 : 0,now.At >= 0));
                if (now.At >= 0) return turn;
                return Beside(Words(now.Other ?? "",13.5,18,P("Faint")),turn);
            }
            case RowKind.Segment: {
                double pad = blank ? 0 : SegmentPad(labels);
                if (pad > 0) return SettingSegments(name,labels,at,pick,now.Free,off,pad,now.Idle);
                return SettingRow.Lists ? Dropdown(name,labels,at,pick,ControlColumn,now.Free,off,beside) : Stepper(name,labels,at,pick,false,now.Free,false,off);
            }
            case RowKind.Drop: return Dropdown(name,labels,at,pick,ControlColumn,now.Free,off,beside);
            case RowKind.Slide: return blank ? Stepper(name,labels,at,pick,false,now.Free,true,off) : Slider(name,labels,at,i => Slid(row,i),now.Free,off);
            case RowKind.Act: { var button = RowButton(now.Other,now.Act); button.IsEnabled = now.Free; return button; }
            case RowKind.Say: { var said = Words(now.Other,14,20,P("Muted"),400,true); said.TextAlignment = TextAlignment.Right; said.MaxWidth = 300; return said; }
            case RowKind.Own: return now.Own();
            default: return Stepper(name,labels,at,pick,now.Levels,now.Free,blank || !now.Levels || LowestIsNothing(now),off,blank ? null : now.Lit,blank ? new[]{now.Below,now.Above} : null);
        }
    }
    bool LowestIsNothing(SettingRow now) { return new[]{M("off"),M("menu.hint.default"),"0"}.Contains(now.Labels[0]); }
    static readonly double[] SegmentPads = {8,7};
    static readonly Dictionary<string,double> choiceWidths = new Dictionary<string,double>();
    double ChoiceWidth(string label) {
        double wide;
        if (choiceWidths.TryGetValue(label,out wide)) return wide;
        var words = Words(label,13.5,18,P("Ink"),500); words.FontFamily = FontFamily;
        words.Measure(new Size(Double.PositiveInfinity,Double.PositiveInfinity));
        return choiceWidths[label] = Math.Ceiling(words.DesiredSize.Width);
    }
    double SegmentPad(string[] labels) {
        double wide = labels.Sum(l => ChoiceWidth(l));
        return SegmentPads.FirstOrDefault(pad => wide + 2 * pad * labels.Length <= ControlColumn - 6);
    }
    FrameworkElement SettingSegments(string name,string[] labels,int at,Action<int> pick,bool free,string[] off,double pad,bool idle) {
        var frame = (FrameworkElement)Segmented(name,labels,at,pick,free,wrap:false,off:off);
        var options = Logical(frame).OfType<RadioButton>().ToList();
        foreach (var option in options) option.Padding = new Thickness(pad,0,pad,0);
        if (idle && at >= 0) Unavailable(options[at],off,at);
        return frame;
    }

    void ChooseSetting(ShownRow row,int at,bool shown) {
        FlushSlide();
        var now = row.Now;
        if (!now.Free) return;
        if (at < 0) { if (now.Clear != null) now.Clear(); return; }
        if (at == now.At) return;
        now.At = at;
        if (shown) row.Drawn = FaceOf(row);
        PickSetting(row.Id);
        bool written = false;
        try { now.Pick(at); written = true; } finally { if (!written) { row.Drawn = null; RefreshSection(); } }
    }
    ShownRow sliding;
    int slidTo;
    System.Windows.Threading.DispatcherTimer slideTimer;
    void Slid(ShownRow row,int at) {
        if (sliding != null && sliding != row) FlushSlide();
        sliding = row; slidTo = at;
        if (Motion.Still) { FlushSlide(); return; }
        if (slideTimer == null) {
            slideTimer = new System.Windows.Threading.DispatcherTimer { Interval = TimeSpan.FromMilliseconds(400) };
            slideTimer.Tick += delegate { Guard(FlushSlide); };
        }
        slideTimer.Stop(); slideTimer.Start();
    }
    void FlushSlide() {
        if (sliding == null) return;
        var row = sliding;
        sliding = null;
        if (slideTimer != null) slideTimer.Stop();
        ChooseSetting(row,slidTo,true);
    }

    void PickSetting(string id) {
        if (pane == null || settingPicked == id) return;
        ShownRow row;
        if (settingPicked != null && pane.Rows.TryGetValue(settingPicked,out row)) row.View.Selected = false;
        settingPicked = id;
        if (pane.Rows.TryGetValue(id,out row)) row.View.Selected = true;
        ShowHelp();
    }
    void ShowNotice() {
        var g = pane.Now.G;
        FrameworkElement said = null;
        if (g.Unread != null) said = Warning(T("graphicsUnread",g.Unread),T("pageRetry"),RefreshSection);
        else if (g.ReadOnly) said = Warning(T("graphicsNewer"));
        else {
            var warnings = SettingsWarnings(g);
            if (warnings.Count > 0) said = Warning(locale.Sentences(warnings),T("settingsShow"),delegate { ShowSetting(pane.Game,SettingsChanged.VramLimitOver(g,SettingsGpu) > 0 ? "vram_limit_mb" : "alias_share"); });
        }
        if (said != null) said.Margin = new Thickness();
        pane.Notice.Child = said;
        pane.Notice.Visibility = said == null ? Visibility.Collapsed : Visibility.Visible;
    }

    internal void ShowSetting(GameEntry g,string id) {
        var part = MenuMap.HomeOf(id);
        settingsQuery = "";
        settingPage = part.Page.Id; settingPicked = id;
        foreach (var fold in MenuMap.Path(part).Where(p => p.Fold)) settingFolds.Add(fold.Id);
        scrollKept.Remove(SettingsPlace(g));
        OpenTab(g,"settings");
        ShownRow row;
        if (pane == null || !pane.Rows.TryGetValue(id,out row)) return;
        var shown = row;
        Dispatcher.BeginInvoke(new Action(delegate { shown.View.Host.BringIntoView(new Rect(0,-80,1,shown.View.Host.ActualHeight + 160)); FocusRow(shown); }),System.Windows.Threading.DispatcherPriority.Loaded);
    }
}
}
