// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using Microsoft.Win32;
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    StackPanel photoGroup;
    Panel photoGrid;
    TextBlock photoMore;
    Button photoAll;
    int photoLimit, photoGeneration;

    void PhotosGroup(Panel body) {
        photoLimit = PicturesShown;
        photoGroup = new StackPanel { Margin = new Thickness(0,16,0,0), Visibility = Visibility.Collapsed };
        PictureHead(photoGroup,T("photos"),PaneLink(T("photoExportAll"),ExportPhotos,null));
        photoGrid = PictureGrid(T("photos"));
        photoMore = Quiet(""); photoMore.Margin = new Thickness(0,12,0,0);
        photoAll = TextLink(T("listShowAll",Grouped(0)),delegate { photoLimit = Int32.MaxValue; FillPhotos(); });
        photoAll.Visibility = Visibility.Collapsed; photoAll.Margin = new Thickness(0,6,0,0);
        photoGroup.Children.Add(photoGrid); photoGroup.Children.Add(photoMore); photoGroup.Children.Add(photoAll);
        body.Children.Add(photoGroup);
        FillPhotos();
    }
    async void FillPhotos() {
        if (photoGrid == null) return;
        int generation = ++photoGeneration, limit = photoLimit;
        List<PhonePhotos.Photo> photos;
        string data = prefs.ActiveData;
        try { photos = demo ? DemoPhotos() : await Task.Run(() => PhonePhotos.List(data)); }
        catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is InvalidDataException)) throw; photos = new List<PhonePhotos.Photo>(); }
        if (generation != photoGeneration || photoGrid == null) return;
        photoGrid.Children.Clear();
        foreach (var photo in photos.Take(limit)) {
            var p = photo;
            var tile = Tile(T("photos"),Dated(photo.Time),delegate { ShowPhoto(p); },() => new[]{ new MenuEntry("image",T("open"),delegate { ShowPhoto(p); }),
                new MenuEntry("download",T("photoExport"),delegate { ExportPhoto(p); }) });
            tile.Host.Tag = photo;
            photoGrid.Children.Add(tile.Host);
            if (demo) DemoPicture(tile); else LoadPicture(tile,() => PhonePhotos.Read(p,PictureWidth));
        }
        bool more = photos.Count > limit;
        photoGroup.Visibility = photos.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        photoMore.Visibility = more ? Visibility.Visible : Visibility.Collapsed;
        photoMore.Text = T("photosMore",Grouped(Math.Max(0,photos.Count - PicturesShown)));
        photoAll.Visibility = more ? Visibility.Visible : Visibility.Collapsed;
        string all = T("listShowAll",Grouped(photos.Count));
        if (!Equals(photoAll.Content,all)) { photoAll.Content = all; AutomationProperties.SetName(photoAll,all); }
    }
    List<PhonePhotos.Photo> DemoPhotos() {
        return Enumerable.Range(0,demoSavesEmpty ? 0 : 2).Select(n => new PhonePhotos.Photo { Time = Demo.Clock.AddHours(-5 - n * 26) }).ToList();
    }
    void ShowPhoto(PhonePhotos.Photo photo) {
        if (demo) return;
        var image = PhonePhotos.Read(photo,0);
        var sheet = OpenSheet(Dated(photo.Time),null,Math.Max(480,Math.Min(1120,view.Width - 160)));
        sheet.Body.Children.Add(Theme.ClipRound(new Border { CornerRadius = Theme.Round("shot"), Margin = new Thickness(0,16,0,0), HorizontalAlignment = HorizontalAlignment.Center,
            Child = new Image { Source = image, Stretch = Stretch.Uniform, StretchDirection = StretchDirection.DownOnly, MaxHeight = Math.Max(240,view.Height - 280) } },"shot"));
        sheet.Foot(Btn(T("close"),sheet.Close,"Ghost"),Btn(T("photoExport"),delegate { sheet.Close(); ExportPhoto(photo); },"Primary"));
    }
    void ExportPhoto(PhonePhotos.Photo photo) {
        if (demo) return;
        var save = new SaveFileDialog { Filter = "PNG (*.png)|*.png", DefaultExt = ".png", Title = T("photoExport").TrimEnd('…'), FileName = PhonePhotos.ExportName(photo,0) };
        if (save.ShowDialog(this) != true) return;
        string target = save.FileName;
        Work(() => Task.Run(() => Files.Into(System.IO.Path.GetDirectoryName(target),() => PhonePhotos.Export(PhonePhotos.Read(photo,0),target))),T("busy"),null,null,T("photoExported"),duringGame: true);
    }
    void ExportPhotos() {
        if (demo) return;
        string folder = FolderPicker.Show(this,T("photoExportAll").TrimEnd('…'),null);
        if (folder == null) return;
        string data = prefs.ActiveData;
        Work(() => Task.Run(() => Files.Into(folder,() => PhonePhotos.ExportAll(data,folder))),T("busy"),null,null,T("photosExported"),duringGame: true);
    }
}
}
