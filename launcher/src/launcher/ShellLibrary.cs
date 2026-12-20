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
internal sealed partial class Shell {
    internal string forceHover;

    FrameworkElement libraryHero;
    DockPanel libraryHead;
    TextBlock libraryTitle;
    Border libraryGrid;
    readonly List<TextBlock> warmPercents = new List<TextBlock>();

    FrameworkElement LibraryPage() {
        libraryHero = null; libraryHead = null; libraryTitle = null; libraryGrid = null; homeCards = null;
        if (prefs.library.Count == 0) return KeptScroll(EmptyLibrary(),"library");
        var body = Page();
        AddPageFileNotice(body);
        var recent = Library.Recent(prefs.library);
        var featured = recent ?? prefs.library.OrderByDescending(g => g.added).First();
        libraryHero = Hero(featured);
        body.Children.Add(libraryHero);
        var foreign = ForeignStrip();
        if (foreign != null) { foreign.Margin = new Thickness(0,HomeGap,0,0); body.Children.Add(foreign); }
        body.Children.Add(HomeCards(featured,prefs.library.Count < 2));
        if (prefs.library.Count < 2 && query.Trim().Length == 0) return KeptScroll(body,"library");
        var head = new DockPanel { LastChildFill = false };
        libraryTitle = Heading(T("allGames"),SectionTitleSize,P("Ink")); libraryTitle.VerticalAlignment = VerticalAlignment.Center;
        head.Children.Add(libraryTitle);
        var tools = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center }; DockPanel.SetDock(tools,Dock.Right);
        search = SearchField(); search.Margin = new Thickness(0,0,12,0);
        tools.Children.Add(search);
        var sort = new ComboBox { MinWidth = 170, ItemsSource = new[]{T("sortRecent"),T("sortTitle"),T("sortTime")},
            SelectedIndex = Array.IndexOf(Library.Sorts,prefs.sort) };
        AutomationProperties.SetName(sort,T("sortBy"));
        sort.ToolTip = T("sortBy");
        sort.SelectionChanged += delegate { Guard(delegate { prefs.sort = Library.Sorts[sort.SelectedIndex]; Persist(); RefillLibrary(); RefreshRail(); }); };
        tools.Children.Add(sort);
        head.Children.Add(tools);
        libraryHead = head;
        body.Children.Add(head);
        libraryGrid = new Border();
        body.Children.Add(libraryGrid);
        RefillLibrary(true);
        return KeptScroll(body,"library");
    }
    void RefillLibrary(bool animate = false) {
        if (libraryGrid == null || libraryHead == null) { RenderPage(false); return; }
        bool searching = query.Trim().Length > 0;
        libraryHero.Visibility = searching ? Visibility.Collapsed : Visibility.Visible;
        if (homeCards != null) homeCards.Visibility = libraryHero.Visibility;
        libraryHead.Margin = new Thickness(0,searching ? 0 : 48,0,16);
        libraryTitle.Text = searching ? T("results") : T("allGames");
        var games = Library.View(prefs.library,prefs.sort,query,locale.Culture);
        if (searching && games.Count == 0) { libraryGrid.Child = NoMatches(); return; }
        var grid = new TileGrid { MinTile = view.Width >= 1500 ? 232 : 214, Gap = HomeGap };
        KeyboardNavigation.SetDirectionalNavigation(grid,KeyboardNavigationMode.Contained);
        int i = 0;
        foreach (var g in games) { var tile = Tile(g); grid.Children.Add(tile); if (animate) Motion.Enter(tile,10,40 + 35 * i++,300); }
        libraryGrid.Child = grid;
    }

    FrameworkElement Hero(GameEntry g) {
        bool hover = forceHover == "hero";
        double height = Math.Max(300,Math.Min(440,(view.Height - TopBarHeight) * 0.46));
        var host = new Grid { Height = height };
        var clip = new Grid();
        var scene = new Grid();
        clip.Children.Add(scene);
        Glass.SetBackdrop(clip,scene);
        var artScale = new ScaleTransform(hover ? 1.035 : 1,hover ? 1.035 : 1);
        var art = CoverHost(g,"hero"); art.RenderTransform = artScale; art.RenderTransformOrigin = new Point(0.7,0.5);
        scene.Children.Add(art);
        var s = pal["Scrim"];
        var scrim = new LinearGradientBrush { StartPoint = new Point(0,0.5), EndPoint = new Point(1,0.5) };
        scrim.GradientStops.Add(new GradientStop(Color.FromArgb(235,s.R,s.G,s.B),0));
        scrim.GradientStops.Add(new GradientStop(Color.FromArgb(150,s.R,s.G,s.B),0.4));
        scrim.GradientStops.Add(new GradientStop(Color.FromArgb(0,s.R,s.G,s.B),0.75));
        scene.Children.Add(new Border { Background = scrim });
        var floor = new LinearGradientBrush { StartPoint = new Point(0.5,0), EndPoint = new Point(0.5,1) };
        floor.GradientStops.Add(new GradientStop(Color.FromArgb(0,s.R,s.G,s.B),0.45));
        floor.GradientStops.Add(new GradientStop(Color.FromArgb(200,s.R,s.G,s.B),1));
        scene.Children.Add(new Border { Background = floor });

        var content = new StackPanel { VerticalAlignment = VerticalAlignment.Bottom, Margin = new Thickness(44,0,40,40), MaxWidth = 640, HorizontalAlignment = HorizontalAlignment.Left };
        var title = Heading(g.Title,Tokens.Number("type.heroTitle.size"),P("OnArt")); title.Margin = new Thickness(0,0,0,8);
        title.TextWrapping = TextWrapping.Wrap; title.MaxHeight = 116; title.TextTrimming = TextTrimming.WordEllipsis;
        content.Children.Add(title);
        var actions = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0,24,0,0) };
        var play = PlayButton(g,true);
        actions.Children.Add(play);
        var details = Btn(T("details"),delegate { Go("details",g); },"GlassStyle");
        details.MinHeight = play.MinHeight; details.Padding = new Thickness(24,0,24,0); details.Margin = new Thickness(12,0,0,0); details.FontSize = 15;
        actions.Children.Add(details);
        tourTargets["details"] = details;
        content.Children.Add(actions);
        clip.Children.Add(content);
        Plate shadow, glow;
        host.Children.Add(CutBox("banner",clip,P("Surface"),pal.Shadow(40,14,0.55),P("GlassEdge"),out shadow,out glow));
        var ring = Theme.Plate("banner"); ring.Stroke = Palette.Solid(pal["Accent"],0.65); ring.StrokeThickness = 1.5; ring.IsHitTestVisible = false; ring.Opacity = hover ? 1 : 0;
        host.Children.Add(ring);
        Tinted(g,t => ring.Stroke = Palette.Solid(t.Fill,Tokens.Number("tint.ringAlpha")));
        if (hover) { shadow.Effect = new DropShadowEffect { Color = pal["Accent"], BlurRadius = 46, ShadowDepth = 0, Opacity = dark ? 0.22 : 0.35 }; }
        host.Cursor = Cursors.Hand;
        host.MouseLeftButtonUp += (sender,args) => { if (!args.Handled) { args.Handled = true; Guard(delegate { Go("details",g); }); } };
        host.MouseEnter += delegate {
            Motion.To(artScale,ScaleTransform.ScaleXProperty,1.035,700); Motion.To(artScale,ScaleTransform.ScaleYProperty,1.035,700);
            Motion.To(ring,OpacityProperty,1,220);
        };
        host.MouseLeave += delegate {
            if (forceHover == "hero") return;
            Motion.To(artScale,ScaleTransform.ScaleXProperty,1,600); Motion.To(artScale,ScaleTransform.ScaleYProperty,1,600);
            Motion.To(ring,OpacityProperty,0,260);
        };
        return host;
    }
    FrameworkElement GameStatus(GameEntry g,bool onArt) {
        string state = null; Brush tone = null; bool act = false, live = false;
        string reason;
        if (g == warmGame) {
            if (PlayStateOf(g,out reason) != PlayState.Preparing) { state = T("prepPill") + " " + WarmPercent(); tone = onArt ? P("Accent") : P("AccentLine"); act = true; live = true; }
        } else if (warmQueue.Contains(g)) { state = T("queued"); tone = onArt ? P("OnArt") : P("Ink"); act = true; }
        else if (ShaderPillSays(g)) { state = ShaderLabel(g); tone = P("Amber"); act = true; }
        var facts = new List<string>();
        if (g.playSeconds > 0) facts.Add(T("playedFor",Played(g.playSeconds)));
        if (g.lastPlayed > 0) facts.Add(T("lastPlayed",Ago(g.LastPlayed)));
        if (facts.Count == 0) facts.Add(T("notPlayed"));
        Brush muted = onArt ? P("OnArtMuted") : P("Muted");
        var row = new StackPanel { Orientation = Orientation.Horizontal };
        if (state != null) {
            var dot = Dot(tone); dot.Margin = new Thickness(0,0,9,0); dot.VerticalAlignment = VerticalAlignment.Center;
            if (live) Motion.Pulse(dot);
            row.Children.Add(dot);
            var said = Text(state,14,tone,600); said.TextWrapping = TextWrapping.NoWrap;
            if (live) warmPercents.Add(said);
            row.Children.Add(said);
            var gap = Text("  ·  ",14,muted); gap.TextWrapping = TextWrapping.NoWrap; row.Children.Add(gap);
        }
        var rest = Text(String.Join("  ·  ",facts),14,muted,500); rest.TextWrapping = TextWrapping.NoWrap; rest.TextTrimming = TextTrimming.CharacterEllipsis;
        row.Children.Add(rest);
        AutomationProperties.SetName(row,(state != null ? state + ", " : "") + String.Join(", ",facts));
        if (!act) return row;
        var open = new Button { Style = S("Tile"), FocusVisualStyle = S("RingSquare"), Content = row, HorizontalAlignment = HorizontalAlignment.Left, ToolTip = T("warmup") };
        AutomationProperties.SetName(open,AutomationProperties.GetName(row) + ", " + T("warmup"));
        open.Click += delegate { Guard(delegate { Go("warmup"); }); };
        return open;
    }
    bool ShaderPillSays(GameEntry g) { return g.shaders != "ready" || g == warmGame || warmQueue.Contains(g) || CopyIssue(g) != null; }

    Button Tile(GameEntry g) {
        var button = new Button { Style = S("Tile"), Tag = g };
        AutomationProperties.SetName(button,g.Title + ", " + ShaderLabel(g));
        var card = new Grid();
        var lift = new TranslateTransform(); card.RenderTransform = lift;
        var effect = (DropShadowEffect)pal.Shadow(22,6,0.32);
        var stack = new StackPanel();
        var cover = new Grid();
        var art = new Aspect { Child = CoverHost(g,"tile") };
        cover.Children.Add(art);
        var veil = new Border { Background = Palette.Solid(pal["Scrim"],0.38), Opacity = 0, IsHitTestVisible = false };
        cover.Children.Add(veil);
        var play = new Button { Style = S("Disc"), Width = 50, Height = 50, MinHeight = 50, Padding = new Thickness(0), Opacity = 0,
            HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center, Content = Glyph("\uE768",16,P("AccentInk")),
            IsEnabled = (warmGame == null || WarmGivesWay) && !working, Focusable = false };
        ((TextBlock)play.Content).Margin = new Thickness(3,0,0,0);
        WhilePlaying(play);
        AutomationProperties.SetName(play,T("play") + " " + g.Title);
        play.Click += delegate { Guard(delegate { Launch(g); }); };
        cover.Children.Add(play);
        stack.Children.Add(cover);
        var info = new StackPanel { Margin = new Thickness(16,13,16,15) };
        { var named = Heading(g.Title,CardTitleSize,P("Ink")); named.TextWrapping = TextWrapping.NoWrap; named.TextTrimming = TextTrimming.CharacterEllipsis; info.Children.Add(named); }
        var meta = Line(g.lastPlayed > 0 ? Played(g.playSeconds) + "  ·  " + Ago(g.LastPlayed) : T("notPlayed"),13,P("Muted"));
        meta.Margin = new Thickness(0,4,0,0); info.Children.Add(meta);
        if (ShaderPillSays(g)) {
            var state = Status(g == warmGame ? T("warming") : warmQueue.Contains(g) ? T("queued") : ShaderLabel(g),
                g == warmGame ? P("Accent") : g.shaders == "ready" ? P("Teal") : P("Amber"),P("Muted"),13);
            state.Margin = new Thickness(0,6,0,0);
            info.Children.Add(state);
        }
        stack.Children.Add(info);
        Plate shadow, face;
        card.Children.Add(CutBox("tile",stack,P("Glass"),effect,P("Edge"),out shadow,out face));
        button.Content = card;
        Brush hoverEdge = P("EdgeStrong"); double edgeWidth = Tokens.Number("shape.edgeWidth"), hoverWidth = edgeWidth;
        bool raised = false;
        Action edge = delegate { face.Stroke = raised ? hoverEdge : P("Edge"); face.StrokeThickness = raised ? hoverWidth : edgeWidth; };
        Tinted(g,t => { hoverEdge = Palette.Solid(t.Line(dark)); hoverWidth = Tokens.Number("tint.ringWidth"); edge(); });
        Action raise = delegate {
            Motion.To(lift,TranslateTransform.YProperty,-5,180);
            Motion.To(effect,DropShadowEffect.OpacityProperty,dark ? 0.6 : 0.3,180);
            Motion.To(effect,DropShadowEffect.BlurRadiusProperty,34,180);
            Motion.To(veil,OpacityProperty,1,180); Motion.To(play,OpacityProperty,play.IsEnabled ? 1 : 0,180);
            raised = true; edge();
        };
        Action settle = delegate {
            if (button.IsMouseOver || button.IsKeyboardFocused) return;
            Motion.To(lift,TranslateTransform.YProperty,0,240);
            Motion.To(effect,DropShadowEffect.OpacityProperty,dark ? 0.32 : 0.144,240);
            Motion.To(effect,DropShadowEffect.BlurRadiusProperty,22,240);
            Motion.To(veil,OpacityProperty,0,200); Motion.To(play,OpacityProperty,0,200);
            raised = false; edge();
        };
        button.MouseEnter += delegate { raise(); };
        button.MouseLeave += delegate { settle(); };
        button.GotKeyboardFocus += delegate { raise(); };
        button.LostKeyboardFocus += delegate { settle(); };
        button.Click += delegate { Guard(delegate { Go("details",g); }); };
        button.KeyDown += (s,e) => { if (ShortcutOf(e.Key,Keyboard.Modifiers,false) == "play") { Guard(delegate { Launch(g); }); e.Handled = true; } };
        if (forceHover == "tile:" + g.Title) raise();
        return button;
    }

    FrameworkElement NoMatches() {
        var clear = Btn(T("clearSearch"),delegate { search.Text = ""; },"Button","\uE711");
        var add = Btn(T("addGames"),AddGamesDialog,"Ghost","\uE710");
        var find = Btn(T("findGames"),FindGames,"Ghost","\uE721");
        return EmptyState("\uE721",T("noMatches"),T("noMatchesHint"),clear,add,find);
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
            grid.Children.Add(new Image { Source = a.Wide, Stretch = Stretch.UniformToFill, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center });
        } else if (a.Logo != null) {
            var back = a.Backdrop ?? Tokens.Color(Tokens.Text("gradient.affiche.base"));
            var fill = new LinearGradientBrush { StartPoint = new Point(0,0), EndPoint = new Point(1,1) };
            fill.GradientStops.Add(new GradientStop(Mix(back,Colors.White,0.10),0)); fill.GradientStops.Add(new GradientStop(Mix(back,Colors.Black,0.35),1));
            grid.Background = fill;
            bool wide = kind == "hero" || kind == "banner";
            grid.Children.Add(new Image { Source = a.Logo, Stretch = Stretch.Uniform, HorizontalAlignment = wide ? HorizontalAlignment.Right : HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center, Margin = wide ? new Thickness(0,40,90,40) : kind == "rail" ? new Thickness(3,2,3,2) : new Thickness(28,18,28,18) });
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
        double size = kind == "thumb" ? 11 : 21;
        var name = new TextBlock { Text = title, FontFamily = Display, FontWeight = FontWeights.SemiBold, FontSize = size, Foreground = Materials.Solid(Tokens.Color(Tokens.Text("color.dark.onArt.value"))),
            TextWrapping = TextWrapping.Wrap, TextTrimming = TextTrimming.WordEllipsis, MaxHeight = size * 2.7, LineHeight = size * 1.18,
            VerticalAlignment = VerticalAlignment.Bottom, Margin = kind == "thumb" ? new Thickness(8,0,8,6) : new Thickness(18,0,18,16) };
        grid.Children.Add(name);
        if (kind != "thumb") { var symbol = Theme.Glyph(18,Materials.Solid(Tokens.Color(Tokens.Text("color.dark.copper.value")))); symbol.Opacity = 0.7; symbol.HorizontalAlignment = HorizontalAlignment.Right;
            symbol.VerticalAlignment = VerticalAlignment.Top; symbol.Margin = new Thickness(0,14,16,0); grid.Children.Add(symbol); }
        return grid;
    }
}
}
