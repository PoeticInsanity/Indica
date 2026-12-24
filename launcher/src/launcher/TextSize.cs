// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;

namespace Coroq {
internal static class TextSize {
    internal static readonly string[] Names = {"small","medium","large"};
    static readonly double[] Scales = {1,1.15,1.3};
    internal static readonly Size Least = new Size(853,485);
    static double? chosen;

    internal static string Clean(string name) { return Names[Math.Max(0,Array.IndexOf(Names,name))]; }
    internal static double Of(string name) { return Scales[Math.Max(0,Array.IndexOf(Names,name))]; }
    internal static double In(double wanted,Size room) {
        return Math.Max(1,Math.Min(wanted,Math.Min(room.Width / Least.Width,room.Height / Least.Height)));
    }
    internal static Transform By(double scale) {
        var by = new ScaleTransform(scale,scale);
        by.Freeze();
        return by;
    }
    internal static void Choose(string name) { chosen = Of(name); }
    internal static double Chosen { get { return chosen ?? (chosen = Kept(App.RoamingHome)).Value; } }
    internal static double Kept(string home) {
        try {
            string file = Path.Combine(home,"settings");
            var kept = File.Exists(file) ? Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(file)) : null;
            object name;
            return Of(kept != null && kept.TryGetValue("textSize",out name) ? name as string : null);
        } catch (Exception e) { if (Diagnostics.Unavailable(e) || e is ArgumentException || e is InvalidOperationException) return 1; throw; }
    }
    internal static double Over(Visual part) {
        var source = PresentationSource.FromVisual(part);
        return source == null ? 1 : Math.Round(part.TransformToAncestor(source.RootVisual).TransformBounds(new Rect(0,0,1,1)).Width,3);
    }
    internal static void Fit(GlassWindow window,Window near) {
        var room = WindowFit.Room(near);
        window.Enlarge(In(Chosen,room),room);
    }
}

internal sealed partial class Shell {
    double zoom = 1;
    RowView textSizeRow;

    bool TextHeld { get { return zoom < TextSize.Of(prefs.textSize); } }
    Size WindowSize { get { return zoom == 1 ? view : new Size(view.Width * zoom,view.Height * zoom); } }

    void See(Size window) {
        double now = TextSize.In(TextSize.Of(prefs.textSize),window);
        view = now == 1 ? window : new Size(window.Width / now,window.Height / now);
        if (now != zoom) { zoom = now; Zoomed(); }
        SayTextHeld();
    }
    void SayTextHeld() { if (textSizeRow != null) textSizeRow.Note.Visibility = TextHeld ? Visibility.Visible : Visibility.Collapsed; }
    void Zoomed() {
        if (zoom == 1) Resources.Remove("TextZoom"); else Resources["TextZoom"] = TextSize.By(zoom);
        if (frameChrome != null) frameChrome.CaptionHeight = TopBarHeight * zoom;
        if (root != null) root.LayoutTransform = zoom == 1 ? Transform.Identity : TextSize.By(zoom);
    }
    void Seen() {
        bool tall = view.Height >= 960, wide = WideView; double max = ContentMax;
        See(ActualWidth > 0 ? new Size(ActualWidth,ActualHeight) : WindowSize);
        if ((tall != view.Height >= 960 || wide != WideView || max != ContentMax) && !Locked && stage != null) RenderPage(false);
        else if (pageFit != null) pageFit();
    }
    void TextSizeLine(Panel list) {
        textSizeRow = SettingLine(list,T("textSize"),Dropdown(T("textSize"),new[]{ T("textSmall"), T("textMedium"), T("textLarge") },Array.IndexOf(TextSize.Names,prefs.textSize),i => {
            prefs.textSize = TextSize.Names[i]; Persist();
            TextSize.Choose(prefs.textSize);
            var journal = journalWindow as GlassWindow;
            if (journal != null) TextSize.Fit(journal,journal);
            KeepFocus(Seen);
        }));
        textSizeRow.Note.Text = T("textSizeHeld");
        SayTextHeld();
    }
}
}
