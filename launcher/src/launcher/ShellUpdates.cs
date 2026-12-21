// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Linq;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    void UpdatesSection(Panel panel) {
        var card = Card(panel,T("updates"),null);
        var status = new StackPanel();
        card.Children.Add(status);
        feedPaint = delegate { FeedLine(status); };
        feedPaint();
        if (!UpdateFeed.Enabled) { KeptRow(card); return; }
        Row(card,T("updateChoice"),T("updateChoiceHint"),Segmented(T("updateChoice"),FeedChoices.Select(c => T("updateChoice." + c)).ToArray(),FeedChoice,TakeFeedChoice));
        string channel = UpdateFeed.ChannelFor(Product.Version,prefs);
        Row(card,T("updateChannel"),T("updateChannelHint." + channel),Segmented(T("updateChannel"),Preferences.UpdateChannels.Select(c => T("updateChannel." + c)).ToArray(),
            Array.IndexOf(Preferences.UpdateChannels,channel),i => { FeedChannel(Preferences.UpdateChannels[i]); RefreshSection(); }));
        KeptRow(card);
    }
    void FeedLine(Panel host) {
        var now = FeedNow();
        host.Children.Clear();
        Row(host,now.Title,now.Line,FeedButton(now));
    }
    Button FeedButton(FeedView now) {
        var shown = DateTime.UtcNow;
        Func<Action,Action> settled = act => delegate { if (Motion.Still || (DateTime.UtcNow - shown).TotalMilliseconds >= 400) act(); };
        switch (now.Phase) {
            case FeedPhase.Off: case FeedPhase.Preparing: return null;
            case FeedPhase.Ready: return Btn(T("updateRestart"),settled(FeedRestart),"Primary",GlyphOf(0xE72C));
            case FeedPhase.Downloading: return Btn(T("cancel"),settled(FeedHold),"Button");
            case FeedPhase.Available:
                var get = Btn(T("updateDownload"),settled(delegate { FeedCheck(true,true); }),"Primary",GlyphOf(0xE896));
                get.IsEnabled = !now.Ending;
                return get;
            default:
                var check = Btn(T("updateCheckNow"),settled(delegate { FeedCheck(true); }),"Button",GlyphOf(0xE72C));
                check.IsEnabled = now.Phase != FeedPhase.Checking;
                return check;
        }
    }
}
}
