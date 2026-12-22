// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    ChangelogFile changelog;
    readonly HashSet<string> newsOpen = new HashSet<string>();
    bool Preview { get { return Preferences.PreviewChannel(prefs.channel); } }

    ChangelogFile News {
        get {
            if (changelog == null) try { changelog = demo ? Changelog.Packaged(false) : Changelog.Cached(home,Preview); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
            return changelog;
        }
    }
    FrameworkElement NewsPage() {
        var body = new StackPanel();
        var waiting = new StackPanel();
        var face = Pane(body,null,null,"flame"); face.Children.Add(waiting);
        var frame = (FrameworkElement)body.Children[0];
        var list = new StackPanel();
        body.Children.Add(list);
        var paint = FeedPainter(waiting,false);
        ChangelogFile shown = null;
        bool filled = false;
        feedPaint = delegate {
            bool waits = FeedNow().Waits;
            frame.Visibility = waits ? Visibility.Visible : Visibility.Collapsed;
            if (waits) paint();
            var file = News;
            if (filled && file == shown) return;
            filled = true; shown = file;
            NewsList(list,file);
        };
        feedPaint();
        return PageView("news",T("news"),body);
    }
    void NewsList(StackPanel list,ChangelogFile file) {
        list.Children.Clear();
        if (file == null || file.releases == null || file.releases.Count == 0) { list.Children.Add(Nothing(T("newsNone"),null)); return; }
        var mine = ReleaseNumber.Parse(Product.Version);
        Func<ChangelogRelease,bool> coming = r => { var n = ReleaseNumber.Parse(r.version); return n != null && mine != null && n > mine; };
        var known = file.releases.Where(r => !coming(r)).ToList();
        var installed = known.FirstOrDefault(r => r.version == Product.Version) ?? known.FirstOrDefault();
        foreach (var r in file.releases.Where(coming)) NewsFold(list,r);
        if (installed != null) {
            var head = new Flow(new UIElement[]{ Headline("Coroq " + installed.version,SectionTitleSize,26,P("Ink")), NewsDate(installed) }) { Gap = 12, Margin = new Thickness(0,list.Children.Count == 0 ? 4 : 20,0,14) };
            list.Children.Add(head);
            NewsNotes(list,installed);
        }
        var earlier = known.Where(r => r != installed).ToList();
        if (earlier.Count == 0) return;
        GroupTitle(list,T("newsEarlier"));
        foreach (var r in earlier) NewsFold(list,r);
    }
    void NewsFold(Panel list,ChangelogRelease r) {
        StackPanel body = null;
        bool open = newsOpen.Contains(r.version);
        body = Fold(list,"Coroq " + r.version,open,on => {
            if (on) newsOpen.Add(r.version); else newsOpen.Remove(r.version);
            if (on && body.Children.Count == 0) NewsNotes(body,r);
        },NewsDay(r));
        body.Margin = new Thickness(42,4,16,4);
        if (open) NewsNotes(body,r);
    }
    void NewsNotes(Panel list,ChangelogRelease r) {
        var notes = Changelog.In(r.notes,locale.Code);
        if (notes == null) return;
        var groups = new StackPanel();
        Grid.SetIsSharedSizeScope(groups,true);
        foreach (string group in Changelog.Groups) {
            var lines = notes.Group(group);
            if (lines == null || lines.Count == 0) continue;
            var row = new Grid { Margin = new Thickness(0,0,0,14) };
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto, SharedSizeGroup = "newsGroup" });
            row.ColumnDefinitions.Add(new ColumnDefinition());
            var name = Words(T("newsGroup_" + group),14.5,22,P("Ink"),600,true);
            name.MinWidth = 96; name.MaxWidth = 150; name.Margin = new Thickness(0,0,24,0); name.VerticalAlignment = VerticalAlignment.Top;
            row.Children.Add(name);
            var said = new StackPanel { MaxWidth = 760, HorizontalAlignment = HorizontalAlignment.Left };
            foreach (string text in lines) {
                var line = Words(Tied(text),14.5,22,P("Ink"),400,true); line.Margin = new Thickness(0,0,0,8);
                said.Children.Add(line);
            }
            Grid.SetColumn(said,1); row.Children.Add(said);
            groups.Children.Add(row);
        }
        list.Children.Add(groups);
    }
    UIElement NewsDate(ChangelogRelease r) {
        string day = NewsDay(r);
        if (day == null) return null;
        var said = Words(day,14,26,P("Muted")); said.Margin = new Thickness(0,1,0,0);
        return said;
    }
    string NewsDay(ChangelogRelease r) {
        DateTime date;
        return DateTime.TryParse(r.date,CultureInfo.InvariantCulture,DateTimeStyles.AssumeUniversal | DateTimeStyles.AdjustToUniversal,out date) ? Day(date) : null;
    }
    string Day(DateTime at) {
        return at.ToString(Regex.Replace(locale.Culture.DateTimeFormat.LongDatePattern,@"dddd,?\s*","").Trim(),locale.Culture);
    }

    bool NewsCard() {
        if (demo || prefs.whatsNewOff || !(ReleaseNumber.Current > ReleaseNumber.Parse(prefs.whatsNewSeen))) return false;
        if (page == "setup" || prefs.library.Count == 0) { prefs.whatsNewSeen = Product.Version; Guard(Persist); return false; }
        if (!Settled) return false;
        var file = News;
        var release = file == null || file.releases == null ? null : file.releases.FirstOrDefault(r => r.version == Product.Version);
        if (release == null) return false;
        prefs.whatsNewSeen = Product.Version; Guard(Persist);
        WhatsNewCard(release);
        return true;
    }
    void WhatsNewCard(ChangelogRelease r) {
        var high = Changelog.In(r.highlights,locale.Code);
        var sheet = OpenSheet(T("whatsNewTitle",r.version),high == null ? null : Tied(high.title),560);
        foreach (string item in (high == null || high.items == null ? new List<string>() : high.items).Take(6)) {
            var line = Words(Tied(item),14.5,22,P("Ink"),400,true); line.Margin = new Thickness(0,12,0,0);
            sheet.Body.Children.Add(line);
        }
        if (updatedShaders != null) {
            var again = Words(updatedShaders,13.5,20,P("Muted"),400,true); again.Margin = new Thickness(0,16,0,0);
            sheet.Body.Children.Add(again);
        }
        var off = new DockPanel { Margin = new Thickness(0,22,0,0) };
        var choice = Switch(T("whatsNewOff"),prefs.whatsNewOff,true,on => { prefs.whatsNewOff = on; if (!demo) Guard(Persist); });
        DockPanel.SetDock(choice,Dock.Right); off.Children.Add(choice);
        var label = Words(T("whatsNewOff"),13.5,20,P("Muted"),400,true); label.VerticalAlignment = VerticalAlignment.Center; off.Children.Add(label);
        sheet.Body.Children.Add(off);
        sheet.Foot(Btn(T("whatsNewAll"),delegate { sheet.Close(); Go("news"); },"Ghost"),Btn(T("ok"),delegate { sheet.Close(); },"Primary"));
    }
}
}
