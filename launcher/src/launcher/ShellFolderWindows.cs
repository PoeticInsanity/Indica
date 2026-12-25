// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal static string ShowFolderConflict(FolderConflict issue,Locale words) {
        bool night = SystemDark();
        var dialog = FolderWindow(night);
        string chosen = null;
        dialog.Content = ConflictPanel(issue,words,night,delegate {
            try { chosen = FolderPicker.Show(dialog,words.T("folderConflictPick").TrimEnd('…'),null); }
            catch (COMException) {
                GlassDialog.Show(dialog,night,GlassDialog.Tone.Warning,new GlassDialog.Words { Title = words.T("folderConflictInvalid"), Message = "", Confirm = words.T("ok") });
            }
            dialog.Close();
        });
        dialog.ShowDialog();
        return chosen;
    }
    internal static bool ConfirmCacheFolder(string path,Locale words) {
        var ask = GlassDialog.Words.Of(words.T("folderConflictConfirm",Product.Shown(path)),words.T("folderConflictUse"),words.T("cancel"));
        ask.SafeDefault = true;
        return GlassDialog.Show(null,SystemDark(),GlassDialog.Tone.Question,ask);
    }
    internal static bool ConfirmLocalFolder(FolderIssue issue,string language) {
        bool night = SystemDark();
        var dialog = FolderWindow(night);
        dialog.Content = RefusalPanel(issue,new Locale(language),night,delegate { dialog.DialogResult = true; });
        return dialog.ShowDialog() == true;
    }
    static GlassWindow FolderWindow(bool night) {
        var window = new GlassWindow(night,ProductNames.Product) { WindowStartupLocation = WindowStartupLocation.CenterScreen, SizeToContent = SizeToContent.WidthAndHeight };
        TextSize.Fit(window,null);
        return window;
    }

    static Border RefusalPanel(FolderIssue issue,Locale words,bool night,Action accept) {
        var colors = new Palette(night);
        var body = FolderTitle(words.T(issue.Role == "cache" ? "folderUnusableShaders" : "folderUnusableSaves"),colors);
        FolderLine(body,issue.Place(words),"Ink",8,colors,true);
        FolderLine(body,issue.Why(words),"Muted",4,colors);
        FolderLine(body,words.T("folderSuggested"),"Ink",20,colors);
        FolderLine(body,Product.Shown(issue.Suggestion),"Ink",0,colors,true);
        FolderLine(body,words.T(issue.Role == "cache" ? "folderConfirm" : "folderSavesStay"),"Muted",4,colors);
        return FolderPanel(540,body,colors,words.T("cancel"),words.T("folderApply"),accept,issue.Away);
    }
    static Border ConflictPanel(FolderConflict issue,Locale words,bool night,Action pick) {
        var colors = new Palette(night);
        var body = FolderTitle(words.T("folderConflictTitle"),colors);
        FolderLine(body,words.T(issue.First),"Ink",16,colors);
        FolderLine(body,Product.Shown(issue.FirstPath),"Muted",0,colors,true);
        FolderLine(body,words.T(issue.Second),"Ink",12,colors);
        FolderLine(body,Product.Shown(issue.SecondPath),"Muted",0,colors,true);
        FolderLine(body,words.T(issue.Advice,issue.Options),"Ink",20,colors);
        return FolderPanel(530,body,colors,words.T(issue.CanChoose ? "cancel" : "close"),issue.CanChoose ? words.T("folderConflictPick") : null,pick);
    }
    static StackPanel FolderTitle(string text,Palette colors) {
        var body = new StackPanel();
        body.Children.Add(new TextBlock { Text = text, FontFamily = Theme.Title, FontWeight = Theme.WeightOf("title"), FontStretch = Theme.StretchOf("title"), Foreground = colors.Brush("Ink"),
            FontSize = Tokens.Number("type.sectionTitle.size"), LineHeight = Tokens.Number("type.sectionTitle.line"), LineStackingStrategy = LineStackingStrategy.BlockLineHeight, TextWrapping = TextWrapping.Wrap });
        return body;
    }
    static void FolderLine(Panel body,string text,string ink,double above,Palette colors,bool path = false) {
        body.Children.Add(new TextBlock { Text = text, FontFamily = path ? Theme.Mono : Theme.Text, FontSize = path ? 13 : Tokens.Number("type.body.size"), Foreground = colors.Brush(ink),
            LineHeight = Tokens.Number("type.body.line"), LineStackingStrategy = LineStackingStrategy.BlockLineHeight, TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0,above,0,0) });
    }
    static Border FolderPanel(double width,Panel body,Palette colors,string leave,string label,Action act,bool stay = false) {
        var actions = new Flow { Right = true, Margin = new Thickness(0,24,0,0) };
        var close = GlassDialog.Pill(leave,stay || label == null,colors);
        close.IsCancel = true; close.IsDefault = stay;
        close.Click += delegate { var w = Window.GetWindow(close); if (w != null) w.Close(); };
        actions.Children.Add(close);
        if (label != null) {
            var go = GlassDialog.Pill(label,!stay,colors);
            go.IsDefault = !stay;
            go.Click += delegate { act(); };
            actions.Children.Add(go);
        }
        body.Children.Add(actions);
        return new Border { Width = width, Padding = new Thickness(28,8,28,24), Child = body, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
    }
}
}
