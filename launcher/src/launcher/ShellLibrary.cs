// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Shapes;

namespace Coroq {
internal sealed class Scene : FrameworkElement {
    const double Down = 0.58;
    internal ImageSource Source;
    internal Scene() { RenderOptions.SetBitmapScalingMode(this,BitmapScalingMode.HighQuality); }
    protected override void OnRender(DrawingContext to) {
        if (Source.Width <= 0 || Source.Height <= 0) return;
        double scale = Math.Max(ActualWidth / Source.Width,ActualHeight / Source.Height), wide = Source.Width * scale, tall = Source.Height * scale;
        to.DrawImage(Source,new Rect((ActualWidth - wide) / 2,(ActualHeight - tall) * Down,wide,tall));
    }
}

internal sealed partial class Shell {
    internal string forceHover;

    FrameworkElement libraryFeature;
    Border libraryGrid;

    FrameworkElement LibraryPage() {
        libraryFeature = null; libraryGrid = null;
        if (!SearchShown) query = "";
        if (prefs.library.Count == 0) return KeptScroll(EmptyLibrary(),"library");
        var body = new StackPanel();
        bool alone = prefs.library.Count == 1;
        AddPageFileNotice(body);
        body.Children.Add(QueuePane());
        var foreign = ForeignStrip();
        if (foreign != null) { foreign.Margin = new Thickness(0,0,0,16); body.Children.Add(foreign); }
        libraryFeature = Feature(Featured,alone);
        body.Children.Add(libraryFeature);
        libraryGrid = new Border();
        body.Children.Add(libraryGrid);
        RefillLibrary(true);
        return PageView("library",T("library"),body,alone ? null : LibraryTools());
    }
    GameEntry Featured { get { return playing && playGame != null ? playGame : Library.Recent(prefs.library) ?? prefs.library.OrderByDescending(g => g.added).First(); } }
    FrameworkElement LibraryTools() {
        var tools = new StackPanel { Orientation = Orientation.Horizontal };
        if (demo || Precompile.Available) {
            var all = Small(Btn(T("queueAll"),delegate { PrepareAllShaders(); SayPlay(); },"Ghost",Icons.Of("zap")));
            Action say = delegate { all.Visibility = !playing && prefs.library.Any(g => g != warmGame && !warmQueue.Contains(g) && !ShadersOf(g).EssentialReady && ShadersOf(g).Offers(ShaderAct.Prepare)) ? Visibility.Visible : Visibility.Collapsed; };
            say(); pageSays.Add(say);
            all.Margin = new Thickness(0,0,8,0);
            tools.Children.Add(all);
        }
        var sort = Dropdown(T("sortBy"),new[]{T("sortRecent"),T("sortTitle"),T("sortTime")},Math.Max(0,Array.IndexOf(Library.Sorts,prefs.sort)),
            i => { prefs.sort = Library.Sorts[i]; Persist(); RefillLibrary(); RefreshRail(); },180);
        tools.Children.Add(sort);
        if (SearchShown) { search = SearchField(); search.Width = 220; search.Margin = new Thickness(8,0,0,0); tools.Children.Add(search); }
        return tools;
    }
    const int SearchFrom = 8;
    bool searchAsked;
    bool SearchShown { get { return prefs.library.Count >= SearchFrom || (prefs.library.Count > 1 && (searchAsked || query.Length > 0)); } }
    void OpenSearch() {
        bool shown = page == "library" && SearchShown;
        searchAsked = true;
        if (page != "library") Go("library"); else if (!shown && SearchShown) RenderPage(false);
        if (SearchShown) { search.Focus(); search.SelectAll(); }
    }
    void LeaveSearch() {
        searchAsked = false;
        if (!SearchShown) RenderPage(false);
        Keyboard.Focus(stage);
    }
    void RefillLibrary(bool animate = false) {
        if (libraryGrid == null || libraryFeature == null) { RenderPage(false); return; }
        bool searching = query.Trim().Length > 0;
        libraryFeature.Visibility = searching ? Visibility.Collapsed : Visibility.Visible;
        libraryGrid.Margin = new Thickness(0,searching ? 0 : prefs.library.Count == 1 ? 16 : 22,0,0);
        if (prefs.library.Count == 1 && !searching) { libraryGrid.Child = AddRow(); return; }
        var featured = searching ? null : Featured;
        var games = Library.View(prefs.library,prefs.sort,query,locale.Culture).Where(g => g != featured).ToList();
        if (searching && games.Count == 0) { libraryGrid.Child = NoMatches(); return; }
        var grid = new TileGrid { MinTile = 170, Gap = 18 };
        KeyboardNavigation.SetDirectionalNavigation(grid,KeyboardNavigationMode.Contained);
        int i = 0;
        foreach (var g in games) grid.Children.Add(Tile(g));
        if (!searching) grid.Children.Add(AddTile());
        if (animate) foreach (FrameworkElement tile in grid.Children) Motion.Enter(tile,8,30 * Math.Min(12,i++),240);
        libraryGrid.Child = grid;
    }

    double FeatureHeight(bool alone) {
        return Math.Round(Math.Max(236,Math.Min(ColumnWidth * (alone ? 0.414 : 0.338),view.Height * (alone ? 0.56 : 0.46))));
    }
    FrameworkElement Feature(GameEntry g,bool alone) {
        var host = new Grid { Height = FeatureHeight(alone) };
        pageFit = delegate { host.Height = FeatureHeight(alone); };
        host.Children.Add(new Border { CornerRadius = Theme.Round("hero"), Background = P("Surface"), Effect = pal.Shadow(60,24,0.5), IsHitTestVisible = false });
        var scene = new Grid();
        var zoom = new ScaleTransform(1,1);
        var picture = CoverHost(g,"banner"); picture.RenderTransform = zoom; picture.RenderTransformOrigin = new Point(0.5,0.58);
        scene.Children.Add(picture);
        var c = pal["Scrim"];
        Func<double,Color> at = alpha => Color.FromArgb((byte)Math.Round(255 * alpha),c.R,c.G,c.B);
        var side = new LinearGradientBrush { StartPoint = new Point(0,0.5), EndPoint = new Point(1,0.5) };
        side.GradientStops.Add(new GradientStop(at(0.55),0)); side.GradientStops.Add(new GradientStop(at(0),0.6)); side.Freeze();
        var floor = new LinearGradientBrush { StartPoint = new Point(0.5,0), EndPoint = new Point(0.5,1) };
        floor.GradientStops.Add(new GradientStop(at(0),0.4)); floor.GradientStops.Add(new GradientStop(at(0.82),1)); floor.Freeze();
        foreach (var shade in new Brush[]{ side, floor }) scene.Children.Add(new Border { Background = shade, IsHitTestVisible = false });
        var open = new Button { Style = S("Plain"), FocusVisualStyle = S("RingHero"), Content = Theme.ClipRound(scene,"hero"), HorizontalContentAlignment = HorizontalAlignment.Stretch, VerticalContentAlignment = VerticalAlignment.Stretch };
        AutomationProperties.SetName(open,T("openGame",g.Title));
        open.Click += delegate { Guard(delegate { Go("details",g); }); };
        open.MouseEnter += delegate { Motion.To(zoom,ScaleTransform.ScaleXProperty,1.02,700); Motion.To(zoom,ScaleTransform.ScaleYProperty,1.02,700); };
        open.MouseLeave += delegate { Motion.To(zoom,ScaleTransform.ScaleXProperty,1,500); Motion.To(zoom,ScaleTransform.ScaleYProperty,1,500); };
        host.Children.Add(open);
        host.Children.Add(new Border { CornerRadius = Theme.Round("hero"), BorderBrush = P("GlassEdge"), BorderThickness = new Thickness(1), IsHitTestVisible = false });
        var line = Words("",14,20,P("OnArtSoft"),400,true); line.IsHitTestVisible = false;
        Action say = delegate { line.Text = SaveLine(FactsOf(g)) ?? (g.lastPlayed > 0 ? T("featurePlayed",Whole(Moment(g.LastPlayed.Value))) : T("notPlayed")); };
        say(); pageSays.Add(say);
        var title = Headline(g.Title,36,40,P("OnArt")); title.IsHitTestVisible = false;
        var head = PlayHead(g,title,line,true);
        head.VerticalAlignment = VerticalAlignment.Bottom; head.Margin = new Thickness(32,0,32,28);
        host.Children.Add(head);
        return host;
    }
    FrameworkElement AddRow() {
        var row = new Grid { MinHeight = 76 };
        row.Children.Add(new Border { CornerRadius = Theme.Round("pane"), BorderBrush = P("PaneEdge"), BorderThickness = new Thickness(1) });
        var words = new DockPanel { VerticalAlignment = VerticalAlignment.Center };
        var plus = Icons.Draw("plus",18,P("AccentLine")); plus.Margin = new Thickness(0,0,18,0); plus.VerticalAlignment = VerticalAlignment.Center;
        DockPanel.SetDock(plus,Dock.Left); words.Children.Add(plus);
        var text = new StackPanel(); words.Children.Add(text);
        text.Children.Add(Words(T("addGames"),14.5,20,P("Ink"),500));
        text.Children.Add(Words(T("addGamesHint"),13,18,P("Faint"),400,true));
        var pick = Btn(T("chooseFolder"),AddGamesDialog,"Button"); pick.VerticalAlignment = VerticalAlignment.Center;
        row.Children.Add(new SideRow(words,Small(pick)) { Margin = new Thickness(20,14,20,14), VerticalAlignment = VerticalAlignment.Center });
        tourTargets["add"] = row;
        return row;
    }
    Button TileButton(string name,FrameworkElement face,string title,TextBlock line,Action act,out Border edge) {
        var stack = new StackPanel();
        var cover = new Aspect { Ratio = 4.0 / 3 };
        var box = new Grid(); cover.Child = box;
        box.Children.Add(Theme.ClipRound(new Grid { Children = { face } },"cover"));
        edge = new Border { CornerRadius = Theme.Round("cover"), BorderBrush = P("GlassEdge"), BorderThickness = new Thickness(1), IsHitTestVisible = false };
        box.Children.Add(edge);
        stack.Children.Add(cover);
        var named = Words(title,14,18,P("Ink"),500); named.Margin = new Thickness(0,9,0,0); stack.Children.Add(named);
        line.Margin = new Thickness(0,1,0,0); stack.Children.Add(line);
        var lift = new TranslateTransform(); cover.RenderTransform = lift;
        var button = new Button { Style = S("Plain"), FocusVisualStyle = S("RingCard"), Content = stack, HorizontalContentAlignment = HorizontalAlignment.Stretch, VerticalAlignment = VerticalAlignment.Top };
        AutomationProperties.SetName(button,name);
        var rim = edge;
        button.MouseEnter += delegate { rim.BorderBrush = P("AccentLine"); Motion.To(lift,TranslateTransform.YProperty,-3,160); };
        button.MouseLeave += delegate { rim.BorderBrush = P("GlassEdge"); Motion.To(lift,TranslateTransform.YProperty,0,220); };
        button.Click += delegate { Guard(act); };
        return button;
    }
    Button Tile(GameEntry g) {
        var line = Words("",12.5,16,P("Faint"));
        Border edge;
        var button = TileButton(g.Title,CoverHost(g,"tile"),g.Title,line,delegate { Go("details",g); },out edge);
        button.Tag = g;
        Action say = delegate {
            string tone, note = GameNote(g,out tone);
            line.Text = note ?? (g.playSeconds > 0 ? Played(g.playSeconds) : T("notPlayed"));
            AutomationProperties.SetName(button,g.Title + ", " + line.Text);
        };
        say(); pageSays.Add(say);
        button.KeyDown += (s,e) => { if (ShortcutOf(e.Key,Keyboard.Modifiers,false) == "play") { Guard(delegate { PlayPressed(g); }); e.Handled = true; } };
        button.ContextMenuOpening += (s,e) => { e.Handled = true; Guard(delegate { OpenGameMenu(g,button); }); };
        return button;
    }
    Button AddTile() {
        var face = new Grid { Background = P("Pane") };
        var plus = Icons.Draw("plus",28,P("AccentLine")); plus.HorizontalAlignment = HorizontalAlignment.Center; plus.VerticalAlignment = VerticalAlignment.Center;
        face.Children.Add(plus);
        Border edge;
        var button = TileButton(T("addGames"),face,T("addGames"),Words(T("addTileHint"),12.5,16,P("Faint"),400,true),AddGamesDialog,out edge);
        tourTargets["add"] = button;
        return button;
    }

    FrameworkElement NoMatches() {
        return Nothing(T("noMatches"),T("noMatchesHint"),Btn(T("clearSearch"),delegate { search.Text = ""; }));
    }
    FrameworkElement EmptyLibrary() {
        var body = Page();
        AddPageFileNotice(body);
        var hero = new Grid { MinHeight = Math.Max(420,view.Height - TopBarHeight - 160) };
        var center = new StackPanel { HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center, MaxWidth = 640 };
        var logo = Theme.Logo(96,P("Copper")); logo.HorizontalAlignment = HorizontalAlignment.Center;
        center.Children.Add(logo);
        var word = Theme.Logotype(22,P("Ink"),Cyrillic ? Theme.DisplayPlain : null); word.HorizontalAlignment = HorizontalAlignment.Center; word.Margin = new Thickness(0,14,0,0);
        center.Children.Add(word);
        var title = Heading(T("emptyTitle"),PageTitleSize,P("Ink")); title.HorizontalAlignment = HorizontalAlignment.Center; title.Margin = new Thickness(0,28,0,8);
        title.TextAlignment = TextAlignment.Center;
        center.Children.Add(title);
        var hint = Text(T("emptyHint"),15,P("Muted")); hint.TextAlignment = TextAlignment.Center; hint.HorizontalAlignment = HorizontalAlignment.Center; hint.MaxWidth = 520;
        center.Children.Add(hint);
        var actions = new WrapPanel { HorizontalAlignment = HorizontalAlignment.Center, Margin = new Thickness(0,32,0,0) };
        var add = Btn(T("chooseFolder"),AddGamesDialog,"Primary","\uE8B7"); add.MinHeight = 44; add.Padding = new Thickness(24,0,24,0);
        actions.Children.Add(add);
        var find = Btn(T("findGames"),FindGames,"Button","\uE721"); find.MinHeight = 44; find.Margin = new Thickness(12,0,0,0);
        actions.Children.Add(find);
        var exe = Btn(T("chooseExe"),delegate { AddExeDialog(null); },"Ghost"); exe.MinHeight = 44; exe.Margin = new Thickness(12,0,0,0);
        actions.Children.Add(exe);
        center.Children.Add(actions);
        var zone = new Grid { Height = 112, Margin = new Thickness(0,32,0,0), MinWidth = 560 };
        zone.Children.Add(new Border { CornerRadius = Theme.Round("panel"), Background = P("Field"), Opacity = 0.6 });
        zone.Children.Add(new Plate { Stroke = P("EdgeStrong"), StrokeThickness = 1, Dashes = new DoubleCollection { 6, 4 }, Role = "panel" });
        var zoneText = Text(T("dropFolder"),14,P("Muted"),500); zoneText.HorizontalAlignment = HorizontalAlignment.Center;
        zone.Children.Add(zoneText);
        center.Children.Add(zone);
        var file = News;
        var release = file == null || file.releases == null ? null : file.releases.FirstOrDefault(r => r.version == Product.Version) ?? file.releases.FirstOrDefault();
        if (release != null) {
            var notes = LinkBtn(T("whatsNewEyebrow","v" + release.version),delegate { Go("news"); });
            notes.HorizontalAlignment = HorizontalAlignment.Center; notes.Margin = new Thickness(0,24,0,0);
            center.Children.Add(notes);
        }
        hero.Children.Add(center);
        body.Children.Add(hero);
        Motion.Enter(center,16);
        return body;
    }
    Art ArtFor(GameEntry g) {
        Art a;
        if (art.TryGetValue(g.path,out a)) return a;
        if (demo) { a = Demo.ArtFor(g.Title); art[g.path] = a; return a; }
        a = new Art(); art[g.path] = a;
        string path = g.path;
        Task.Run(() => {
            try { var package = GamePackage.Read(Installation.Select(path).Root); return Tuple.Create(package,Covers.For(package),(Problem)null); }
            catch (Problem problem) { return Tuple.Create((GamePackage)null,Art.None,problem); }
            catch (Exception ex) { if (ex is OutOfMemoryException) throw; return null; }
        }).ContinueWith(t => Dispatcher.BeginInvoke(new Action(delegate {
            var result = t.IsFaulted ? null : t.Result;
            art[path] = result == null ? Art.None : result.Item2;
            var entry = Library.Find(prefs,path);
            if (result != null && result.Item1 != null && entry != null && !String.IsNullOrEmpty(result.Item1.Title) && entry.title != result.Item1.Title && !working) {
                entry.title = result.Item1.Title;
                try { Persist(); } catch (Exception) {}
            }
            RefreshCovers(path);
            RefreshTint(path);
            if (result != null) CopyChecked(path,result.Item3);
        })));
        return a;
    }
    readonly List<Tuple<string,Action<PlayTint>>> tintSlots = new List<Tuple<string,Action<PlayTint>>>();
    void Tinted(GameEntry g,Action<PlayTint> paint) {
        Art a;
        if (art.TryGetValue(g.path,out a) && a.Ready) { if (a.Tint != null) paint(a.Tint); return; }
        tintSlots.Add(Tuple.Create(g.path,paint));
    }
    void RefreshTint(string path) {
        Art a;
        if (!art.TryGetValue(path,out a)) return;
        foreach (var slot in tintSlots.Where(s => Files.Names.Equals(s.Item1,path)).ToList()) {
            tintSlots.Remove(slot);
            if (a.Tint != null) slot.Item2(a.Tint);
        }
    }
    readonly Dictionary<string,Art> art = new Dictionary<string,Art>(Files.Names);
    Border CoverHost(GameEntry g,string kind) {
        var host = new Border { ClipToBounds = true };
        var a = ArtFor(g);
        host.Child = a.Ready ? CoverContent(g,kind,a) : new Border { Background = Motion.Shimmer(pal) };
        coverHosts.Add(Tuple.Create(g.path,host,kind));
        return host;
    }
    void RefreshCovers(string path) {
        var entry = Library.Find(prefs,path);
        if (entry == null) return;
        foreach (var slot in coverHosts.Concat(railCovers).Where(c => Files.Names.Equals(c.Item1,path)).ToList()) {
            var content = CoverContent(entry,slot.Item3,art[path]);
            slot.Item2.Child = content;
            Motion.Enter(content,0,0,320);
        }
    }
    FrameworkElement CoverContent(GameEntry g,string kind,Art a) {
        var grid = new Grid();
        if (a.Wide != null) {
            if (kind == "hero") grid.Children.Add(new Scene { Source = a.Wide });
            else grid.Children.Add(new Image { Source = a.Wide, Stretch = Stretch.UniformToFill, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center });
        } else if (a.Logo != null) {
            var back = a.Backdrop ?? Tokens.Color(Tokens.Text("gradient.affiche.base"));
            var fill = new LinearGradientBrush { StartPoint = new Point(0,0), EndPoint = new Point(1,1) };
            fill.GradientStops.Add(new GradientStop(Mix(back,Colors.White,0.10),0)); fill.GradientStops.Add(new GradientStop(Mix(back,Colors.Black,0.35),1));
            grid.Background = fill;
            bool wide = kind == "hero" || kind == "banner";
            grid.Children.Add(new Image { Source = a.Logo, Stretch = Stretch.Uniform, HorizontalAlignment = wide ? HorizontalAlignment.Right : HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center, Margin = wide ? new Thickness(0,40,90,40) : kind == "rail" ? new Thickness(3,2,3,2) : kind == "cover" ? new Thickness(12) : new Thickness(28,18,28,18) });
        } else grid.Children.Add(Fallback(g.Title,kind));
        return grid;
    }
    static Color Mix(Color a,Color b,double t) {
        return Color.FromRgb((byte)(a.R + (b.R - a.R) * t),(byte)(a.G + (b.G - a.G) * t),(byte)(a.B + (b.B - a.B) * t));
    }
    FrameworkElement Fallback(string title,string kind) {
        var grid = new Grid();
        grid.Children.Add(Affiche());
        if (kind == "rail" || kind == "hero" || kind == "banner") return grid;
        double size = kind == "thumb" ? 11 : kind == "cover" ? 15 : 21;
        var name = new TextBlock { Text = title, FontFamily = Display, FontWeight = FontWeights.SemiBold, FontSize = size, Foreground = Materials.Solid(Tokens.Color(Tokens.Text("color.dark.onArt.value"))),
            TextWrapping = TextWrapping.Wrap, TextTrimming = TextTrimming.WordEllipsis, MaxHeight = size * 2.7, LineHeight = size * 1.18,
            VerticalAlignment = VerticalAlignment.Bottom, Margin = kind == "thumb" ? new Thickness(8,0,8,6) : kind == "cover" ? new Thickness(11,0,11,11) : new Thickness(18,0,18,16) };
        grid.Children.Add(name);
        if (kind == "tile") { var symbol = Theme.Glyph(18,Materials.Solid(Tokens.Color(Tokens.Text("color.dark.copper.value")))); symbol.Opacity = 0.7; symbol.HorizontalAlignment = HorizontalAlignment.Right;
            symbol.VerticalAlignment = VerticalAlignment.Top; symbol.Margin = new Thickness(0,14,16,0); grid.Children.Add(symbol); }
        return grid;
    }
}
}
