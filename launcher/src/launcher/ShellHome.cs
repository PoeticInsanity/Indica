// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    internal const double HomeGap = 24;
    FrameworkElement homeCards;

    FrameworkElement HomeCards(GameEntry g,bool addCard) {
        var stack = new StackPanel { Margin = new Thickness(0,HomeGap,0,0) };
        stack.Children.Add(HomePanel(SessionCard(g),ShadersHomeCard(g),SavesHomeCard(g)));
        var pair = new Grid { Margin = new Thickness(0,HomeGap,0,0) };
        pair.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1,GridUnitType.Star) });
        pair.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(HomeGap) });
        pair.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1,GridUnitType.Star) });
        var settings = HomePanel(SettingsHomeCard(g));
        pair.Children.Add(settings);
        var notes = NotesHomeCard();
        if (notes != null) { var n = HomePanel(notes); Grid.SetColumn(n,2); pair.Children.Add(n); }
        else Grid.SetColumnSpan(settings,3);
        stack.Children.Add(pair);
        var shots = CapturesHomeCard(g);
        if (shots != null) { var strip = HomePanel(shots); strip.Margin = new Thickness(0,HomeGap,0,0); stack.Children.Add(strip); }
        if (addCard) { var add = AddGamesCard(); add.Margin = new Thickness(0,HomeGap,0,0); stack.Children.Add(add); }
        homeCards = stack;
        return stack;
    }
    void HomeCardsAgain(GameEntry g) {
        var host = homeCards == null ? null : homeCards.Parent as Panel;
        if (host == null || page != "library" || !prefs.library.Contains(g)) return;
        int at = host.Children.IndexOf(homeCards);
        var fresh = HomeCards(g,prefs.library.Count < 2);
        fresh.Visibility = host.Children[at].Visibility;
        host.Children.RemoveAt(at); host.Children.Insert(at,fresh);
    }

    FrameworkElement HomePanel(params FrameworkElement[] cells) {
        var shell = new Grid();
        shell.Children.Add(new Glass { Role = "card" });
        var face = new Plate { Role = "card", Padding = new Thickness(24) };
        var row = new Grid();
        for (int i = 0; i < cells.Length; i++) {
            if (i > 0) {
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(49) });
                var rule = new Border { Width = 1, Background = P("Edge"), HorizontalAlignment = HorizontalAlignment.Center, Margin = new Thickness(0,-4,0,-4) };
                Grid.SetColumn(rule,row.ColumnDefinitions.Count - 1); row.Children.Add(rule);
            }
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1,GridUnitType.Star) });
            Grid.SetColumn(cells[i],row.ColumnDefinitions.Count - 1); row.Children.Add(cells[i]);
        }
        face.Child = row;
        shell.Children.Add(face);
        if (cells.Length == 1) AutomationProperties.SetName(shell,AutomationProperties.GetName(cells[0]));
        return shell;
    }
    FrameworkElement HomeCard(string label,Panel content,FrameworkElement action) {
        var dock = new DockPanel { LastChildFill = true };
        var kicker = Theme.Eyebrow(label,P("Muted"),locale.Culture); kicker.Margin = new Thickness(0,0,0,12);
        DockPanel.SetDock(kicker,Dock.Top); dock.Children.Add(kicker);
        if (action != null) { action.Margin = new Thickness(0,16,0,0); action.VerticalAlignment = VerticalAlignment.Bottom; DockPanel.SetDock(action,Dock.Bottom); dock.Children.Add(action); }
        content.VerticalAlignment = VerticalAlignment.Top;
        dock.Children.Add(content);
        AutomationProperties.SetName(dock,label);
        return dock;
    }
    Button CardAction(string caption,Action act) {
        var b = Btn(caption,act,"Button");
        b.MinHeight = Tokens.Number("control.buttonSmall"); b.Padding = new Thickness(16,0,16,0); b.HorizontalAlignment = HorizontalAlignment.Left;
        return b;
    }
    TextBlock HomeValue(string text,Brush tone = null) {
        var value = Heading(text,CardTitleSize,tone ?? P("Ink"));
        value.TextTrimming = TextTrimming.WordEllipsis; value.MaxHeight = 46; value.VerticalAlignment = VerticalAlignment.Top;
        return value;
    }
    TextBlock HomeDetail(string text) {
        var detail = Text(text,13,P("Muted"));
        detail.Margin = new Thickness(0,4,0,0); detail.VerticalAlignment = VerticalAlignment.Top;
        detail.TextTrimming = TextTrimming.WordEllipsis; detail.MaxHeight = 40;
        return detail;
    }

    FrameworkElement SessionCard(GameEntry g) {
        var body = new StackPanel();
        var last = demo ? DemoSessions().FirstOrDefault() : SessionHistory.Enabled ? SessionHistory.Read(TitleFolder(g)).FirstOrDefault() : null;
        DateTime? when = last != null ? last.Started : g.lastPlayed > 0 ? (DateTime?)g.LastPlayed : null;
        body.Children.Add(HomeValue(when.HasValue ? Cap(Ago(when)) : T("notPlayed")));
        if (last != null) {
            var line = HomeDetail(Played(Math.Max(60,last.seconds)) + "  \u00B7  " + PastEnd(last));
            if (last.Crashed) line.Foreground = P("Danger");
            body.Children.Add(line);
        }
        if (g.playSeconds > 0) body.Children.Add(HomeDetail(T("playedFor",Played(g.playSeconds))));
        var more = last != null ? CardAction(T("pastSessions"),delegate { detailsTab = "tools"; Go("details",g); }) : null;
        return HomeCard(T("homeLastSession"),body,more);
    }

    FrameworkElement ShadersHomeCard(GameEntry g) {
        var body = new StackPanel();
        bool busy = g == warmGame || warmQueue.Contains(g);
        string value = g == warmGame ? T("prepPill") + " " + WarmPercent() : warmQueue.Contains(g) ? T("queued")
            : g.shaders == "ready" && CopyIssue(g) == null && !g.PartlyPrepared ? T("homeReady") : ShaderLabel(g);
        bool asks = !busy && (g.shaders != "ready" || CopyIssue(g) != null || g.PartlyPrepared);
        var said = HomeValue(value,asks ? P("Amber") : null);
        if (g == warmGame) warmPercents.Add(said);
        if (asks || busy) {
            var open = new Button { Style = S("Tile"), FocusVisualStyle = S("RingSquare"), Content = said, HorizontalAlignment = HorizontalAlignment.Left, ToolTip = T("warmup") };
            AutomationProperties.SetName(open,value + ", " + T("warmup"));
            open.Click += delegate { Guard(delegate { Go("warmup"); }); };
            body.Children.Add(open);
        } else body.Children.Add(said);
        string detail = busy ? null : LeftByPrep(g) ?? (g.pipelines > 0 ? T("pipelineCount",Grouped(g.pipelines)) : null);
        if (detail != null) body.Children.Add(HomeDetail(detail));
        Button action = null;
        if (asks && !busy && (demo || Precompile.Available)) {
            action = CardAction(T(g.shaders == "needed" && g.prepared > 0 ? "resume" : "warmUp"),delegate { StartWarmup(g); Go("warmup"); });
            action.IsEnabled = !working; WhilePlaying(action);
        } else action = CardAction(T("warmup"),delegate { Go("warmup"); });
        return HomeCard(T("shaders"),body,action);
    }

    sealed class SaveFacts {
        internal string Latest;
        internal DateTime? At;
        internal double? Progress;
        internal int Snapshots;
        internal DateTime? SnapshotAt;
    }
    SaveFacts saveFacts;
    DateTime saveFactsRead;
    bool saveFactsReading;
    FrameworkElement SavesHomeCard(GameEntry g) {
        var body = new StackPanel();
        var value = HomeValue("");
        var detail = HomeDetail(""); var kept = HomeDetail("");
        body.Children.Add(value); body.Children.Add(detail); body.Children.Add(kept);
        Action<SaveFacts> show = facts => {
            value.Text = facts == null ? "…" : facts.Latest ?? T("homeNoSaves");
            var parts = new List<string>();
            if (facts != null && facts.Progress.HasValue) parts.Add(T("saveProgress",(facts.Progress.Value * 100).ToString("0.0",locale.Culture)));
            if (facts != null && facts.At.HasValue) parts.Add(Ago(facts.At));
            detail.Text = String.Join("  ·  ",parts); detail.Visibility = parts.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
            kept.Text = facts != null && facts.Snapshots > 0 ? T("homeSnapshots",Grouped(facts.Snapshots),Ago(facts.SnapshotAt)) : "";
            kept.Visibility = kept.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        };
        show(demo ? DemoSaveFacts() : saveFacts);
        saveShow = show;
        if (!demo && (saveFacts == null || DateTime.UtcNow - saveFactsRead > TimeSpan.FromSeconds(30))) ReadSaveFacts();
        var open = CardAction(T("homeManageSaves"),delegate { detailsTab = "saves"; Go("details",g); });
        return HomeCard(T("gameTabSaves"),body,open);
    }
    Action<SaveFacts> saveShow;
    void ReadSaveFacts() {
        if (saveFactsReading) return;
        saveFactsReading = true;
        string data = prefs.ActiveData, kept = history;
        Task.Run(() => {
            var facts = new SaveFacts();
            try {
                var slots = SaveFiles.List(data);
                var newest = slots.FirstOrDefault(StorySave) ?? slots.FirstOrDefault();
                if (newest != null) { facts.Latest = newest.Label; facts.At = newest.Saved ?? newest.Time; facts.Progress = newest.Progress; }
            } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is Problem)) throw; }
            try {
                if (!String.IsNullOrEmpty(kept) && Directory.Exists(kept)) {
                    var zips = new DirectoryInfo(kept).GetFiles("*.zip");
                    facts.Snapshots = zips.Length;
                    if (zips.Length > 0) facts.SnapshotAt = zips.Max(z => z.LastWriteTimeUtc);
                }
            } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is ArgumentException)) throw; }
            return facts;
        }).ContinueWith(t => Dispatcher.BeginInvoke(new Action(delegate {
            saveFactsReading = false;
            if (t.IsFaulted) return;
            saveFacts = t.Result; saveFactsRead = DateTime.UtcNow;
            if (page == "library" && saveShow != null) saveShow(saveFacts);
        })));
    }
    static bool StorySave(SaveSlot s) { return s.Progress.HasValue || (s.Name ?? "").StartsWith("SLOT",StringComparison.OrdinalIgnoreCase); }
    SaveFacts DemoSaveFacts() {
        var newest = SaveSamples().First(StorySave);
        var snaps = Samples();
        return new SaveFacts { Latest = newest.Label, At = newest.Time, Progress = 0.642, Snapshots = snaps.Count, SnapshotAt = snaps.Max(s => s.Time) };
    }

    List<Screenshot> shotFacts;
    DateTime shotFactsRead;
    bool shotFactsReading;
    FrameworkElement CapturesHomeCard(GameEntry g) {
        var shots = demo ? DemoScreenshots() : shotFacts;
        if (!demo && !shotFactsReading && (shotFacts == null || DateTime.UtcNow - shotFactsRead > TimeSpan.FromSeconds(30))) {
            shotFactsReading = true;
            string folder = ScreenshotsFolder();
            int before = shotFacts == null ? 0 : shotFacts.Count;
            Task.Run(() => Screenshots(folder)).ContinueWith(t => Dispatcher.BeginInvoke(new Action(delegate {
                shotFactsReading = false;
                if (t.IsFaulted) return;
                shotFacts = t.Result; shotFactsRead = DateTime.UtcNow;
                if ((before == 0) != (shotFacts.Count == 0) || (shotFacts.Count > 0 && before != shotFacts.Count)) HomeCardsAgain(g);
            })));
        }
        if (shots == null || shots.Count == 0) return null;
        var strip = new UniformGrid { Columns = 4, Margin = new Thickness(-6,0,-6,0) };
        foreach (var shot in shots.Take(4)) {
            var frame = Theme.ClipRound(new Border { CornerRadius = Theme.Round("cover"), Background = P("Field"), BorderBrush = P("Edge"), BorderThickness = new Thickness(1), Margin = new Thickness(6,0,6,0) },"cover");
            var fit = new Aspect();
            frame.Child = fit;
            if (shot.Path == null) { var a = ArtFor(g); if (a.Ready) fit.Child = CoverContent(g,"thumb",a); }
            else {
                var image = new Image { Stretch = Stretch.UniformToFill };
                fit.Child = image;
                string path = shot.Path;
                Task.Run(() => Thumbnail(path,192)).ContinueWith(t => { if (!t.IsFaulted) image.Source = t.Result; },TaskScheduler.FromCurrentSynchronizationContext());
            }
            strip.Children.Add(frame);
        }
        var body = new StackPanel();
        body.Children.Add(strip);
        var open = CardAction(T("shotShow"),delegate { Reveal(ScreenshotsFolder()); });
        var card = HomeCard(T("screenshots"),body,null);
        var head = new DockPanel { LastChildFill = true };
        var dock = (DockPanel)card;
        var kicker = dock.Children[0] as FrameworkElement;
        dock.Children.Remove(kicker);
        var age = Text(Cap(Ago(shots[0].Time)),13,P("Muted")); age.Margin = new Thickness(12,0,0,0); age.TextWrapping = TextWrapping.NoWrap;
        open.Margin = new Thickness(16,0,0,0); open.VerticalAlignment = VerticalAlignment.Center;
        DockPanel.SetDock(open,Dock.Right); head.Children.Add(open);
        kicker.Margin = new Thickness(0); kicker.VerticalAlignment = VerticalAlignment.Center;
        var left = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        left.Children.Add(kicker); left.Children.Add(age);
        head.Children.Add(left);
        head.Margin = new Thickness(0,0,0,16);
        DockPanel.SetDock(head,Dock.Top);
        dock.Children.Insert(0,head);
        return card;
    }

    FrameworkElement NotesHomeCard() {
        var file = News;
        var release = file == null || file.releases == null ? null : file.releases.FirstOrDefault(r => r.version == Product.Version) ?? file.releases.FirstOrDefault();
        if (release == null) return null;
        var high = Changelog.In(release.highlights,locale.Code);
        string title = high != null && !String.IsNullOrEmpty(high.title) ? high.title : T("whatsNewTitle","v" + release.version);
        var body = new StackPanel();
        body.Children.Add(HomeValue(title));
        var items = high == null || high.items == null ? new List<string>() : high.items.Where(i => !String.IsNullOrWhiteSpace(i)).Take(3).ToList();
        var list = new StackPanel { Margin = new Thickness(0,8,0,0) };
        foreach (string item in items) {
            var line = new DockPanel { Margin = new Thickness(0,4,0,0) };
            var mark = Theme.Dot(P("Copper"),6); mark.Margin = new Thickness(0,6,10,0); mark.VerticalAlignment = VerticalAlignment.Top;
            DockPanel.SetDock(mark,Dock.Left); line.Children.Add(mark);
            var words = Text(item,13,P("Muted")); words.TextTrimming = TextTrimming.WordEllipsis; words.MaxHeight = 40;
            line.Children.Add(words);
            list.Children.Add(line);
        }
        if (items.Count > 0) body.Children.Add(list);
        return HomeCard(T("whatsNewEyebrow","v" + release.version),body,CardAction(T("whatsNewAll"),delegate { Go("news"); }));
    }

    FrameworkElement SettingsHomeCard(GameEntry g) {
        var s = GraphicsFor(g);
        var rows = new StackPanel();
        if (GraphicsGoal.Offered) {
            string goal = GoalOf(g);
            var tuned = Tuned;
            bool ps5 = tuned != null && BuiltInPresets.Offered && BuiltInPresets.Ps5ProShown(s,tuned,NextConsoleOf(s.ConsoleRequest,g.console,prefs.console));
            bool custom = tuned != null && !ps5 && GraphicsGoal.Shown(tuned,goal,s,g,prefs) == GraphicsGoal.Custom;
            SettingLink(rows,g,T("goalName"),ps5 ? BuiltInPresets.Ps5ProName : custom ? T("custom") : GoalName(goal),0);
        }
        SettingLink(rows,g,M("panel.upscaler"),s.Upscaler == "off" ? T("gameDefault") : s.Upscaler.ToUpperInvariant() + "  ·  " + ModeName(s.Upscaler,s.DlssMode),1);
        string fg = s.FrameGeneration ?? "off";
        SettingLink(rows,g,M("panel.frame_generation"),fg == "off" ? T("off") : fg == "dynamic" ? T("fgDynamic") : "×" + FrameGen.Multiplier(fg),1);
        SettingLink(rows,g,M(GameMenu.Tabs[2]),s.RayTracingMode == "off" ? T("off") : T("on"),2);
        var all = CardAction(T("homeAllSettings"),delegate { detailsTab = "settings"; Go("details",g); });
        return HomeCard(T("gameSettings"),rows,all);
    }
    void SettingLink(Panel rows,GameEntry g,string label,string value,int category) {
        if (rows.Children.Count > 0) rows.Children.Add(new Border { Height = 1, Background = P("Edge") });
        var line = new DockPanel { LastChildFill = true };
        var shown = new TextBlock { Text = value, FontSize = 14, FontWeight = FontWeights.Medium, Foreground = P("Ink"), VerticalAlignment = VerticalAlignment.Center,
            TextTrimming = TextTrimming.CharacterEllipsis, Margin = new Thickness(16,0,0,0) };
        DockPanel.SetDock(shown,Dock.Right); line.Children.Add(shown);
        line.Children.Add(new TextBlock { Text = label, FontSize = 14, Foreground = P("Muted"), VerticalAlignment = VerticalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis });
        var go = new Button { Style = S("Ghost"), Content = line, HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch,
            Padding = new Thickness(0), MinHeight = 40, FontWeight = FontWeights.Normal };
        Kit.SetRole(go,"row");
        go.ToolTip = M(GameMenu.Tabs[category]);
        AutomationProperties.SetName(go,label + ", " + value);
        go.Click += delegate { Guard(delegate { detailsTab = "settings"; gamePage = category; Go("details",g); }); };
        rows.Children.Add(go);
    }

    FrameworkElement AddGamesCard() {
        var line = new DockPanel { LastChildFill = true };
        var actions = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        var folder = Btn(T("chooseFolder"),AddGamesDialog,"Button"); folder.Margin = new Thickness(16,0,0,0);
        var find = Btn(T("findGames"),FindGames,"Ghost"); find.Margin = new Thickness(8,0,0,0);
        actions.Children.Add(folder); actions.Children.Add(find);
        DockPanel.SetDock(actions,Dock.Right); line.Children.Add(actions);
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        words.Children.Add(Heading(T("addGames"),CardTitleSize,P("Ink")));
        var hint = Text(T("emptyHint"),13,P("Muted")); hint.Margin = new Thickness(0,4,0,0); words.Children.Add(hint);
        line.Children.Add(words);
        AutomationProperties.SetName(line,T("addGames"));
        return HomePanel(line);
    }
}
}
