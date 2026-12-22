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
        feedPaint = FeedPainter(status,true);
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

    Action FeedPainter(Panel host,bool page) {
        FeedView last = null;
        TextBlock title = null, line = null;
        ScaleTransform fill = null;
        host.Focusable = true; host.FocusVisualStyle = null; KeyboardNavigation.SetIsTabStop(host,false);
        return delegate {
            var now = FeedNow();
            string said = page || now.Phase != FeedPhase.Ready ? now.Line : UpdateAgainText();
            if (last != null && last.Phase == now.Phase && last.Version == now.Version && last.Page == now.Page && last.Ending == now.Ending) {
                title.Text = now.Title; FeedSay(line,said);
                if (fill != null && now.Phase == FeedPhase.Downloading) Motion.To(fill,ScaleTransform.ScaleXProperty,now.Fraction,200);
                last = now;
                return;
            }
            bool held = host.IsKeyboardFocusWithin;
            last = now; fill = null;
            host.Children.Clear();
            var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
            title = Headline(now.Title,page ? SectionTitleSize : CardTitleSize,page ? 26 : 22,P("Ink"),true);
            line = Words("",14,20,P("Muted"),400,true); line.Margin = new Thickness(0,3,0,0);
            FeedSay(line,said);
            words.Children.Add(title); words.Children.Add(line);
            var buttons = FeedButtons(now);
            FrameworkElement bar = null; ScaleTransform still;
            if (now.Phase == FeedPhase.Downloading) bar = Progress(now.Fraction,out fill,4,new Thickness(0,12,0,2));
            else if (now.Phase == FeedPhase.Preparing) bar = Progress(-1,out still,4,new Thickness(0,12,0,2));
            host.Children.Add(new SideRow(words,buttons.Count == 0 ? null : new Flow(buttons.Cast<UIElement>()) { Right = true, VerticalAlignment = VerticalAlignment.Center },bar) {
                MinHeight = bar == null ? 44 : 62, Below = 14, Whole = title });
            AutomationProperties.SetName(host,now.Title + (said == null ? "" : ", " + said));
            if (held) {
                host.Focus();
                Dispatcher.BeginInvoke(DispatcherPriority.Loaded,new Action(delegate { var next = buttons.FirstOrDefault(b => b.IsEnabled); if (next != null && host.IsKeyboardFocusWithin) next.Focus(); }));
            }
        };
    }
    static void FeedSay(TextBlock line,string said) {
        line.Text = said ?? "";
        line.Visibility = String.IsNullOrEmpty(said) ? Visibility.Collapsed : Visibility.Visible;
    }
    List<Button> FeedButtons(FeedView now) {
        var shown = DateTime.UtcNow;
        Func<Action,Action> settled = act => delegate { if (demo || Motion.Still || (DateTime.UtcNow - shown).TotalMilliseconds >= 400) act(); };
        var buttons = new List<Button>();
        if (now.Page) buttons.Add(Btn(T("updateOpenPage"),delegate { Open(UpdateSource.Current.Text + "/releases"); },"Button",Icons.Of("external-link")));
        switch (now.Phase) {
            case FeedPhase.Off: case FeedPhase.Preparing: break;
            case FeedPhase.Ready: buttons.Add(Btn(T("updateRestart"),settled(delegate { FeedRestart(); }),"Primary")); break;
            case FeedPhase.Downloading: buttons.Add(Btn(T("cancel"),settled(FeedHold),"Button")); break;
            case FeedPhase.Available:
                var get = Btn(T("updateDownload"),settled(delegate { FeedCheck(true,true); }),now.Page ? "Button" : "Primary");
                get.IsEnabled = !now.Ending;
                buttons.Add(get);
                break;
            default:
                var check = Btn(T("updateCheckNow"),settled(delegate { FeedCheck(true); }),"Button");
                check.IsEnabled = now.Phase != FeedPhase.Checking;
                if (now.Phase == FeedPhase.Unwritable) buttons.Add(SiteButton());
                buttons.Add(check);
                break;
        }
        return buttons;
    }
    Button SiteButton() { return Btn(T("openSite"),delegate { Open(Brand.Site); },"Primary",Icons.Of("globe")); }
}
}
