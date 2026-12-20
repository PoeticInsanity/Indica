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
using System.Windows.Media.Imaging;

namespace Coroq {
internal sealed partial class Shell {
    internal const int PhotosShown = 24;
    ListBox photoList;
    TextBlock photoEmpty;
    readonly List<Button> photoButtons = new List<Button>();
    int photoGeneration;

    void PhotosCard(Panel column) {
        var refresh = Btn("",delegate { FillPhotos(); },"IconStyle",Icons.Of("refresh-cw"));
        refresh.ToolTip = T("photosRefresh"); AutomationProperties.SetName(refresh,T("photosRefresh"));
        var card = Card(column,T("photos"),null,refresh);
        photoList = SaveList(T("photos"),SelectionMode.Single);
        photoEmpty = Text(T("photosEmpty"),14,P("Muted")); photoEmpty.Margin = new Thickness(0,6,0,6);
        card.Children.Add(photoList); card.Children.Add(photoEmpty);
        var actions = Actions(card,12);
        photoButtons.Clear();
        photoButtons.Add(Add(actions,Btn(T("photoExport"),delegate { if (!demo) ExportPhoto(photoList.SelectedItem as ListBoxItem); },"Button",Icons.Of("image"))));
        photoButtons.Add(Add(actions,Btn(T("photoExportAll"),delegate { if (!demo) ExportPhotos(); },"Button",Icons.Of("save"))));
        FillPhotos();
    }
    async void FillPhotos() {
        if (photoList == null) return;
        int generation = ++photoGeneration;
        photoList.Items.Clear();
        List<PhonePhotos.Photo> photos;
        string data = prefs.ActiveData;
        try { photos = demo ? new List<PhonePhotos.Photo>() : await Task.Run(() => PhonePhotos.List(data)); }
        catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is InvalidDataException)) throw; photos = new List<PhonePhotos.Photo>(); }
        if (generation != photoGeneration || photoList == null) return;
        var shown = photos.Take(PhotosShown).ToList();
        foreach (var photo in shown) {
            var line = new DockPanel();
            var thumb = new Image { Width = 96, Height = 54, Stretch = Stretch.UniformToFill, Margin = new Thickness(0,0,12,0) };
            var frame = Theme.ClipRound(new Border { CornerRadius = Theme.Round("cover"), Background = P("Field"), Child = thumb, Width = 96, Height = 54, Margin = new Thickness(0,0,12,0) },"cover");
            thumb.Margin = new Thickness(0);
            DockPanel.SetDock(frame,Dock.Left); line.Children.Add(frame);
            var text = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
            string when = photo.Time.ToLocalTime().ToString("g",locale.Culture);
            text.Children.Add(Line(when,14,P("Ink"),600));
            var detail = Line(Size(photo.Size),13,P("Muted"));
            text.Children.Add(detail);
            line.Children.Add(text);
            var item = new ListBoxItem { Content = line, Tag = photo };
            AutomationProperties.SetName(item,T("photos") + ", " + when);
            photoList.Items.Add(item);
            var p = photo;
            Task.Run(() => PhonePhotos.Read(p,192)).ContinueWith(t => {
                if (t.IsFaulted) { var none = t.Exception; detail.Text = T("photoUnreadable"); return; }
                thumb.Source = t.Result;
                detail.Text = Size(p.Size);
            },TaskScheduler.FromCurrentSynchronizationContext());
        }
        if (photoList.SelectedItem == null && shown.Count > 0) photoList.SelectedIndex = 0;
        photoList.Visibility = shown.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        photoEmpty.Visibility = shown.Count > 0 ? Visibility.Collapsed : Visibility.Visible;
        if (photos.Count > shown.Count) { photoEmpty.Text = T("photosMore",photos.Count - shown.Count); photoEmpty.Visibility = Visibility.Visible; }
        else photoEmpty.Text = T("photosEmpty");
        foreach (var b in photoButtons) b.IsEnabled = shown.Count > 0;
    }
    void ExportPhoto(ListBoxItem item) {
        if (item == null) return;
        var photo = (PhonePhotos.Photo)item.Tag;
        var save = new SaveFileDialog { Filter = "PNG (*.png)|*.png", DefaultExt = ".png", Title = T("photoExport"), FileName = PhonePhotos.ExportName(photo,0) };
        if (save.ShowDialog(this) != true) return;
        string target = save.FileName;
        Work(() => Task.Run(delegate {
            if (File.Exists(target)) File.Delete(target);
            PhonePhotos.ExportPng(PhonePhotos.Read(photo,0),target);
        }),T("busy"),null,null,T("photoExported"));
    }
    void ExportPhotos() {
        string folder = FolderPicker.Show(this,T("photoExportAll").TrimEnd('…'),null);
        if (folder == null) return;
        string data = prefs.ActiveData;
        Work(() => Task.Run(delegate {
            var photos = PhonePhotos.List(data);
            var used = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (var photo in photos) {
                string name = PhonePhotos.ExportName(photo,0);
                for (int n = 1; used.Contains(name) || File.Exists(Path.Combine(folder,name)); n++) name = PhonePhotos.ExportName(photo,n);
                used.Add(name);
                try { PhonePhotos.ExportPng(PhonePhotos.Read(photo,0),Path.Combine(folder,name)); }
                catch (InvalidDataException) {}
            }
        }),T("busy"),null,null,T("photosExported"));
    }
}
}
