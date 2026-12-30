// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;

namespace Coroq {
internal sealed partial class Shell {
    void UpdatesSection(Panel panel) {
        var top = RowGroup(panel);
        var status = new StackPanel { Margin = new Thickness(16,2,10,0) };
        top.Children.Add(status);
        feedPaint = FeedPainter(status,(host,now) => FeedRow(host,now,false));
        feedPaint();
        RegisterSearchRow(top,status,T("section_updates"),null);
        var list = RowGroup(panel);
        if (UpdateFeed.Enabled) {
            SettingLine(list,T("updateChoice"),Dropdown(T("updateChoice"),FeedChoices.Select(c => T("updateChoice." + c)).ToArray(),FeedChoice,TakeFeedChoice));
            string channel = UpdateFeed.ChannelFor(Product.Version,prefs);
            RowView row = null;
            row = SettingLine(list,T("updateChannel"),Segmented(T("updateChannel"),Preferences.UpdateChannels.Select(c => T("updateChannel." + c)).ToArray(),
                Array.IndexOf(Preferences.UpdateChannels,channel),i => {
                    FeedChannel(Preferences.UpdateChannels[i]);
                    row.Note.Text = T("updateChannelHint." + Preferences.UpdateChannels[i]);
                    if (feedPaint != null) feedPaint();
                }),T("updateChannelHint." + channel));
        }
        SettingLine(list,T("whatsNewShow"),Switch(T("whatsNewShow"),!prefs.whatsNewOff,true,on => { prefs.whatsNewOff = !on; Persist(); }));
        KeptRow(list);
    }

    sealed class FeedFace {
        internal List<Button> Buttons;
        internal ScaleTransform Fill;
        internal Action<FeedView> Say;
    }
    Action FeedPainter(Panel host,Func<Panel,FeedView,FeedFace> draw) {
        FeedView last = null;
        FeedFace face = null;
        host.Focusable = true; host.FocusVisualStyle = null; KeyboardNavigation.SetIsTabStop(host,false);
        return delegate {
            var now = FeedNow();
            if (last != null && last.Phase == now.Phase && last.Version == now.Version && last.Page == now.Page && last.Link == now.Link && last.Ending == now.Ending) {
                face.Say(now);
                if (face.Fill != null && now.Phase == FeedPhase.Downloading) Motion.To(face.Fill,ScaleTransform.ScaleXProperty,now.Fraction,200);
                last = now;
                return;
            }
            bool held = host.IsKeyboardFocusWithin;
            last = now;
            host.Children.Clear();
            face = draw(host,now);
            face.Say(now);
            AutomationProperties.SetName(host,now.Title + (now.Line == null ? "" : ", " + now.Line));
            if (held) {
                var buttons = face.Buttons;
                host.Focus();
                Dispatcher.BeginInvoke(DispatcherPriority.Loaded,new Action(delegate { var next = buttons.FirstOrDefault(b => b.IsEnabled); if (next != null && host.IsKeyboardFocusWithin) next.Focus(); }));
            }
        };
    }
    FeedFace FeedRow(Panel host,FeedView now,bool card,UIElement more = null) {
        bool loading = now.Phase == FeedPhase.Downloading || now.Phase == FeedPhase.Preparing;
        var face = new FeedFace { Buttons = FeedButtons(now,card && loading ? "Ghost" : "Button") };
        if (card) foreach (var button in face.Buttons) Small(button);
        var ends = new Flow(face.Buttons.Concat(new[]{ more })) { VerticalAlignment = VerticalAlignment.Center };
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        var title = Headline(now.Title,card ? CardTitleSize : SectionTitleSize,card ? 22 : 26,P("Ink"),true);
        var line = card ? Words("",13,20,P("Muted"),400,true) : Words("",14,20,P("Muted"),400,true); line.Margin = new Thickness(0,card ? 2 : 3,0,0);
        words.Children.Add(title); words.Children.Add(line);
        FrameworkElement bar = null; ScaleTransform still;
        double thick = card ? 6 : 4; var around = new Thickness(0,card ? 14 : 12,0,2);
        if (now.Phase == FeedPhase.Downloading) bar = Progress(now.Fraction,out face.Fill,thick,around);
        else if (now.Phase == FeedPhase.Preparing) bar = Progress(-1,out still,thick,around);
        host.Children.Add(new SideRow(words,ends.Children.Count == 0 ? null : ends,bar) { MinHeight = bar == null ? 44 : 62, Below = 14, Whole = title });
        face.Say = view => { title.Text = view.Title; FeedSay(line,view.Line); };
        return face;
    }
    static void FeedSay(TextBlock line,string said) {
        line.Text = said ?? "";
        line.Visibility = String.IsNullOrEmpty(said) ? Visibility.Collapsed : Visibility.Visible;
    }
    List<Button> FeedButtons(FeedView now,string plain) {
        var shown = DateTime.UtcNow;
        Func<Action,Action> settled = act => delegate { if (demo || Motion.Still || (DateTime.UtcNow - shown).TotalMilliseconds >= 400) act(); };
        var buttons = new List<Button>();
        if (now.Page) buttons.Add(Btn(T("updateOpenPage"),delegate { Open(IndicaUpdate.ReleasesUrl); },plain,Icons.Of("external-link")));
        if (now.Link != null) buttons.Add(Btn(T("updateOpenDirect"),delegate { Open(now.Link); },"Primary",Icons.Of("external-link")));
        switch (now.Phase) {
            case FeedPhase.Off: case FeedPhase.Preparing: break;
            case FeedPhase.Ready: buttons.Add(Btn(T("updateRestart"),settled(delegate { FeedRestart(); }),"Primary",GlyphOf(0xE72C))); break;
            case FeedPhase.Downloading: buttons.Add(Btn(T("cancel"),settled(FeedHold),plain)); break;
            case FeedPhase.Available:
                var get = Btn(T("updateDownload"),settled(delegate { FeedCheck(true,true); }),now.Page || now.Link != null ? plain : "Primary",Icons.Of("download"));
                get.IsEnabled = !now.Ending;
                buttons.Add(get);
                break;
            default:
                var check = Btn(T("updateCheckNow"),settled(delegate { FeedCheck(true); }),plain,Icons.Of("refresh-cw"));
                check.IsEnabled = now.Phase != FeedPhase.Checking;
                if (now.Phase == FeedPhase.Unwritable) buttons.Add(ReleaseButton());
                buttons.Add(check);
                break;
        }
        return buttons;
    }
    Button ReleaseButton(string style = "Primary") { return Btn(T("updateOpenPage"),delegate { Open(IndicaUpdate.ReleasesUrl); },style,Icons.Of("external-link")); }
}
}
