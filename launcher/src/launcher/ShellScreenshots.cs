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
    internal const int ShotsShown = 24;
    internal const string ScreenshotsShot = "details-saves-shots";
    ListBox shotList;
    TextBlock shotEmpty;
    readonly List<Button> shotButtons = new List<Button>();
    int shotGeneration;

    internal sealed class Screenshot { internal string Path; internal DateTime Time; internal long Size; }
    internal static List<Screenshot> Screenshots(string folder) {
        var list = new List<Screenshot>();
        foreach (string one in ScreenshotFolders(folder)) {
            try {
                if (String.IsNullOrEmpty(one) || !Directory.Exists(one)) continue;
                foreach (var f in new DirectoryInfo(one).EnumerateFiles("*.png")) {
                    if ((f.Attributes & FileAttributes.ReparsePoint) != 0 || f.Length < 64) continue;
                    list.Add(new Screenshot { Path = f.FullName, Time = f.LastWriteTimeUtc, Size = f.Length });
                }
            } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException)) throw; }
        }
        return list.OrderByDescending(s => s.Time).ToList();
    }
    static IEnumerable<string> ScreenshotFolders(string folder) {
        yield return folder;
        string pictures = Environment.GetFolderPath(Environment.SpecialFolder.MyPictures);
        if (!String.IsNullOrEmpty(folder) && !String.IsNullOrEmpty(pictures) && Files.Names.Equals(folder,Path.Combine(pictures,LegacyNames.Product)))
            foreach (string name in LegacyNames.OldFolders) yield return Path.Combine(pictures,name);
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

    void ScreenshotsCard(Panel column) {
        var refresh = Btn("",delegate { FillScreenshots(); },"IconStyle",Icons.Of("refresh-cw"));
        refresh.ToolTip = T("shotsRefresh"); AutomationProperties.SetName(refresh,T("shotsRefresh"));
        var card = Card(column,T("screenshots"),null,refresh);
        shotList = SaveList(T("screenshots"),SelectionMode.Single);
        shotList.MouseDoubleClick += (s,e) => Guard(delegate { OpenScreenshot(shotList.SelectedItem as ListBoxItem); });
        shotList.KeyDown += (s,e) => {
            if (e.Key == Key.Enter) { e.Handled = true; Guard(delegate { OpenScreenshot(shotList.SelectedItem as ListBoxItem); }); }
            else if (e.Key == Key.Delete) { e.Handled = true; Guard(delegate { DeleteScreenshot(shotList.SelectedItem as ListBoxItem); }); }
        };
        shotEmpty = Text(T("shotsEmpty"),14,P("Muted")); shotEmpty.Margin = new Thickness(0,6,0,6);
        card.Children.Add(shotList); card.Children.Add(shotEmpty);
        var actions = Actions(card,12);
        shotButtons.Clear();
        shotButtons.Add(Add(actions,Btn(T("open"),delegate { OpenScreenshot(shotList.SelectedItem as ListBoxItem); },"Button",Icons.Of("image"))));
        shotButtons.Add(Add(actions,Btn(T("shotShow"),delegate { ShowScreenshot(shotList.SelectedItem as ListBoxItem); },"Button","")));
        shotButtons.Add(Add(actions,Btn(T("shotDelete"),delegate { DeleteScreenshot(shotList.SelectedItem as ListBoxItem); },"Ghost",GlyphOf(0xE74D))));
        FillScreenshots();
    }
    async void FillScreenshots() {
        if (shotList == null) return;
        int generation = ++shotGeneration;
        shotList.Items.Clear();
        string folder = ScreenshotsFolder();
        List<Screenshot> shots;
        try { shots = demo ? DemoScreenshots() : await Task.Run(() => Screenshots(folder)); }
        catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException)) throw; shots = new List<Screenshot>(); }
        if (generation != shotGeneration || shotList == null) return;
        var shown = shots.Take(ShotsShown).ToList();
        foreach (var shot in shown) {
            var line = new DockPanel();
            var thumb = new Image { Width = 96, Height = 54, Stretch = Stretch.UniformToFill };
            var frame = Theme.ClipRound(new Border { CornerRadius = Theme.Round("cover"), Background = P("Field"), Child = thumb, Width = 96, Height = 54, Margin = new Thickness(0,0,12,0) },"cover");
            DockPanel.SetDock(frame,Dock.Left); line.Children.Add(frame);
            var text = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
            string when = shot.Time.ToLocalTime().ToString("g",locale.Culture);
            text.Children.Add(Line(when,14,P("Ink"),600));
            var detail = Line(Size(shot.Size),13,P("Muted"));
            text.Children.Add(detail);
            line.Children.Add(text);
            var item = new ListBoxItem { Content = line, Tag = shot };
            AutomationProperties.SetName(item,T("screenshots") + ", " + when);
            shotList.Items.Add(item);
            var s = shot;
            if (s.Path == null) continue;
            var loading = Task.Run(() => Thumbnail(s.Path,192)).ContinueWith(t => {
                if (t.IsFaulted) { var none = t.Exception; detail.Text = T("photoUnreadable"); return; }
                thumb.Source = t.Result;
            },TaskScheduler.FromCurrentSynchronizationContext());
        }
        if (shotList.SelectedItem == null && shown.Count > 0) shotList.SelectedIndex = 0;
        shotList.Visibility = shown.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        shotEmpty.Visibility = shown.Count > 0 && shots.Count <= shown.Count ? Visibility.Collapsed : Visibility.Visible;
        shotEmpty.Text = shots.Count > shown.Count ? T("shotsMore",shots.Count - shown.Count) : T("shotsEmpty");
        foreach (var b in shotButtons) b.IsEnabled = shown.Count > 0;
    }
    void ScreenshotsShotTaken(string shot) { if (shot == ScreenshotsShot) ShotScrollTo(shotList); }
    static List<Screenshot> DemoScreenshots() {
        return Enumerable.Range(0,3).Select(n => new Screenshot { Time = Demo.Clock.AddHours(-3 - n * 20), Size = 6100000 - n * 420000 }).ToList();
    }
    Screenshot ShotOf(ListBoxItem item) {
        var shot = item == null ? null : item.Tag as Screenshot;
        if (shot == null || demo) return null;
        if (!File.Exists(shot.Path)) { FillScreenshots(); throw new Problem("folderMissing"); }
        return shot;
    }
    void OpenScreenshot(ListBoxItem item) {
        var shot = ShotOf(item);
        if (shot == null) return;
        if (OpenProbe != null) { OpenProbe(shot.Path); return; }
        Process.Start(new ProcessStartInfo(shot.Path) { UseShellExecute = true });
    }
    void ShowScreenshot(ListBoxItem item) {
        var shot = ShotOf(item);
        if (shot == null) return;
        Process.Start(new ProcessStartInfo(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows),"explorer.exe"),
            "/select,\"" + shot.Path + "\"") { UseShellExecute = false });
    }
    void DeleteScreenshot(ListBoxItem item) {
        var shot = ShotOf(item);
        if (shot == null) return;
        Ask(T("shotDeleteAsk"),Path.GetFileName(shot.Path),T("shotDelete").TrimEnd('…'),delegate {
            try { File.Delete(shot.Path); }
            catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException)) throw; throw new Problem("shotNotDeleted"); }
            FillScreenshots();
        },true);
    }
}
}
