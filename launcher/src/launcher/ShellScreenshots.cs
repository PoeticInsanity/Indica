// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace Coroq {
internal sealed partial class Shell {
    internal const int PicturesShown = 12;
    const int PictureWidth = 400;
    Panel shotGrid;
    TextBlock shotEmpty;
    Button shotAll;
    int shotLimit, shotGeneration;

    internal sealed class Screenshot { internal string Path; internal DateTime Time; internal long Size; }
    internal static bool Pictured(string path,FileAttributes listed,long size) { return size >= 64 && !FolderPath.Linked(path,listed); }
    internal static List<Screenshot> Screenshots(string folder) {
        var list = new List<Screenshot>();
        try {
            if (String.IsNullOrEmpty(folder) || !Directory.Exists(folder)) return list;
            foreach (var f in new DirectoryInfo(folder).EnumerateFiles("*.png")) {
                if (!Pictured(f.FullName,f.Attributes,f.Length)) continue;
                list.Add(new Screenshot { Path = f.FullName, Time = f.LastWriteTimeUtc, Size = f.Length });
            }
        } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException)) throw; }
        return list.OrderByDescending(s => s.Time).ToList();
    }
    internal static List<Screenshot> Screenshots(string folder,string kept) {
        return Screenshots(folder).Concat(Files.Names.Equals(folder,kept) ? new List<Screenshot>() : Screenshots(kept)).OrderByDescending(s => s.Time).ToList();
    }
    internal static string KeptScreenshots(string home) { return Path.Combine(home,"screenshots"); }
    internal static string LastScreenshots(string home) {
        var last = Screenshots(ScreenshotsFolder(),KeptScreenshots(home)).FirstOrDefault();
        return last == null ? ScreenshotsFolder() : Path.GetDirectoryName(last.Path);
    }
    static BitmapSource Thumbnail(string path,int width) {
        using (var input = new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.ReadWrite | FileShare.Delete)) {
            var image = new BitmapImage();
            image.BeginInit();
            image.CacheOption = BitmapCacheOption.OnLoad;
            image.CreateOptions = BitmapCreateOptions.IgnoreColorProfile;
            image.DecodePixelWidth = width;
            image.StreamSource = input;
            image.EndInit();
            image.Freeze();
            return image;
        }
    }

    sealed class PictureTile {
        internal Button Host;
        internal Border Frame;
        internal Image Picture;
        internal TextBlock Words;
    }
    Panel PictureGrid(string name) {
        var grid = new TileGrid { MinTile = 200, Gap = 16 };
        KeyboardNavigation.SetDirectionalNavigation(grid,KeyboardNavigationMode.Contained);
        KeyboardNavigation.SetTabNavigation(grid,KeyboardNavigationMode.Once);
        AutomationProperties.SetName(grid,name);
        return grid;
    }
    PictureTile Tile(string name,string when,Action open,Func<MenuEntry[]> menu,Action remove = null) {
        var tile = new PictureTile { Picture = new Image { Stretch = Stretch.UniformToFill } };
        tile.Frame = new Border { Child = tile.Picture };
        var face = Theme.ClipRound(new Border { CornerRadius = Theme.Round("shot"), Background = P("Field"), Child = new Aspect { Child = tile.Frame } },"shot");
        var edge = new Border { CornerRadius = Theme.Round("shot"), BorderBrush = P("PaneEdge"), BorderThickness = new Thickness(1), IsHitTestVisible = false };
        var more = MoreButton(28,"GlassStyle","OnArt"); more.Focusable = false; more.Visibility = Visibility.Hidden;
        more.HorizontalAlignment = HorizontalAlignment.Right; more.VerticalAlignment = VerticalAlignment.Top; more.Margin = new Thickness(0,8,8,0);
        var picture = new Grid(); picture.Children.Add(face); picture.Children.Add(edge); picture.Children.Add(more);
        tile.Words = Words(when,12.5,17,P("Faint")); tile.Words.Margin = new Thickness(0,7,0,0);
        var stack = new StackPanel(); stack.Children.Add(picture); stack.Children.Add(tile.Words);
        var host = tile.Host = new Button { Style = S("Tile"), Content = stack, VerticalAlignment = VerticalAlignment.Top };
        AutomationProperties.SetName(host,name + ", " + when);
        Action show = delegate {
            bool on = host.IsMouseOver || host.IsKeyboardFocused;
            more.Visibility = on ? Visibility.Visible : Visibility.Hidden; edge.BorderBrush = P(on ? "EdgeStrong" : "PaneEdge");
        };
        host.MouseEnter += delegate { show(); }; host.MouseLeave += delegate { show(); };
        host.GotKeyboardFocus += delegate { show(); }; host.LostKeyboardFocus += delegate { show(); };
        host.Click += delegate { Guard(open); };
        more.Click += (s,e) => { e.Handled = true; Guard(delegate { OpenMenu(more,true,menu()); }); };
        host.MouseRightButtonUp += (s,e) => { e.Handled = true; Guard(delegate { OpenMenu(host,true,menu()); }); };
        host.KeyDown += (s,e) => {
            if (e.Key == Key.Delete && remove != null) { e.Handled = true; Guard(remove); }
            else if (e.Key == Key.Apps || e.SystemKey == Key.F10 && (Keyboard.Modifiers & ModifierKeys.Shift) != 0) { e.Handled = true; Guard(delegate { OpenMenu(host,true,menu()); }); }
        };
        return tile;
    }
    DockPanel PictureHead(Panel parent,string title,Button end) {
        var head = new DockPanel { Margin = new Thickness(0,12,0,12), MinHeight = 28 };
        if (end != null) { end.VerticalAlignment = VerticalAlignment.Center; DockPanel.SetDock(end,Dock.Right); head.Children.Add(end); }
        head.Children.Add(Headline(title,CardTitleSize,22,P("Ink")));
        parent.Children.Add(head);
        return head;
    }
    void LoadPicture(PictureTile tile,Func<BitmapSource> read) {
        Task.Run(read).ContinueWith(t => {
            if (t.IsFaulted) { var none = t.Exception; tile.Words.Text = T("photoUnreadable"); return; }
            tile.Picture.Source = t.Result;
        },TaskScheduler.FromCurrentSynchronizationContext());
    }

    void ScreenshotsGroup(Panel body) {
        shotLimit = PicturesShown;
        PictureHead(body,T("screenshots"),PaneLink(T("openFolder"),OpenScreenshots,null));
        shotGrid = PictureGrid(T("screenshots"));
        shotEmpty = Quiet(T("shotsEmpty")); shotEmpty.Visibility = Visibility.Collapsed;
        shotAll = TextLink(T("listShowAll",Grouped(0)),delegate { shotLimit = Int32.MaxValue; FillScreenshots(); });
        shotAll.Visibility = Visibility.Collapsed; shotAll.Margin = new Thickness(0,6,0,0);
        body.Children.Add(shotGrid); body.Children.Add(shotEmpty); body.Children.Add(shotAll);
        FillScreenshots();
    }
    void OpenScreenshots() {
        if (demo) return;
        string folder = LastScreenshots(home);
        Files.Into(folder,() => Directory.CreateDirectory(folder));
        Reveal(folder);
    }
    async void FillScreenshots() {
        if (shotGrid == null) return;
        int generation = ++shotGeneration, limit = shotLimit;
        string folder = ScreenshotsFolder(), kept = KeptScreenshots(home);
        List<Screenshot> shots;
        try { shots = demo ? demoSavesEmpty ? new List<Screenshot>() : DemoScreenshots() : await Task.Run(() => Screenshots(folder,kept)); }
        catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException)) throw; shots = new List<Screenshot>(); }
        if (generation != shotGeneration || shotGrid == null) return;
        shotGrid.Children.Clear();
        foreach (var shot in shots.Take(limit)) {
            var s = shot;
            var tile = Tile(T("screenshots"),Dated(shot.Time),delegate { OpenScreenshot(s); },() => ScreenshotMenu(s),delegate { DeleteScreenshot(s); });
            tile.Host.Tag = shot;
            shotGrid.Children.Add(tile.Host);
            if (s.Path != null) LoadPicture(tile,() => Thumbnail(s.Path,PictureWidth));
            else DemoPicture(tile);
        }
        bool more = shots.Count > limit;
        shotGrid.Visibility = shots.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        shotEmpty.Visibility = shots.Count > 0 && !more ? Visibility.Collapsed : Visibility.Visible;
        shotEmpty.Text = more ? T("shotsMore",Grouped(shots.Count - PicturesShown)) : T("shotsEmpty");
        shotEmpty.Margin = new Thickness(0,shots.Count > 0 ? 12 : 0,0,0);
        shotAll.Visibility = more ? Visibility.Visible : Visibility.Collapsed;
        string all = T("listShowAll",Grouped(shots.Count));
        if (!Equals(shotAll.Content,all)) { shotAll.Content = all; AutomationProperties.SetName(shotAll,all); }
    }
    MenuEntry[] ScreenshotMenu(Screenshot shot) {
        return new[]{ new MenuEntry("image",T("open"),delegate { OpenScreenshot(shot); }), new MenuEntry("folder-open",T("shotShow"),delegate { if (Present(shot)) ShowFile(shot.Path); }),
            new MenuEntry("trash",T("shotDelete"),delegate { DeleteScreenshot(shot); }) { Danger = true } };
    }
    void DemoPicture(PictureTile tile) {
        if (current == null) return;
        var art = ArtFor(current);
        if (art.Ready) tile.Frame.Child = CoverContent(current,"thumb",art);
    }
    static List<Screenshot> DemoScreenshots() {
        return Enumerable.Range(0,3).Select(n => new Screenshot { Time = Demo.Clock.AddHours(-3 - n * 20), Size = 6100000 - n * 420000 }).ToList();
    }
    bool Present(Screenshot shot) {
        if (demo || shot.Path == null) return false;
        if (!File.Exists(shot.Path)) { FillScreenshots(); throw new Problem("fileGone"); }
        return true;
    }
    void OpenScreenshot(Screenshot shot) {
        if (!Present(shot)) return;
        if (OpenProbe != null) { OpenProbe(shot.Path); return; }
        Process.Start(new ProcessStartInfo(shot.Path) { UseShellExecute = true });
    }
    void DeleteScreenshot(Screenshot shot) {
        if (!Present(shot)) return;
        Ask(T("shotDeleteAsk"),Path.GetFileName(shot.Path),T("shotDelete").TrimEnd('…'),delegate {
            try { File.Delete(shot.Path); }
            catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException)) throw; throw new Problem("shotNotDeleted"); }
            FillScreenshots();
        },true);
    }
    void ShowFile(string path) {
        if (demo) return;
        if (!File.Exists(path)) throw new Problem("fileGone");
        Process.Start(new ProcessStartInfo(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows),"explorer.exe"),"/select,\"" + path + "\"") { UseShellExecute = false });
    }
}
}
