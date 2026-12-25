// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    ChangelogFile changelog;
    readonly HashSet<string> newsOpen = new HashSet<string>();
    string newsShown;
    Action<string> newsTurn;
    bool Preview { get { return Preferences.PreviewChannel(prefs.channel); } }

    ChangelogFile News {
        get {
            if (changelog == null) try { changelog = demo ? Changelog.Packaged(false) : Changelog.Cached(home,Preview); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
            return changelog;
        }
    }
    FrameworkElement NewsPage() {
        var body = new StackPanel();
        var head = new StackPanel { Margin = new Thickness(0,0,0,24) };
        head.Children.Add(Headline(T("news"),PageTitleSize,32,P("Ink"),true));
        var about = Words(T("newsLine"),14,20,P("Muted"),400,true); about.Margin = new Thickness(0,6,0,0);
        head.Children.Add(about);
        body.Children.Add(head);
        var status = new StackPanel(); body.Children.Add(status);
        var list = new StackPanel(); body.Children.Add(list);
        var paint = FeedPainter(status,NewsFeed);
        ChangelogFile shown = null;
        bool filled = false;
        feedPaint = delegate {
            paint();
            var file = News;
            if (filled && file == shown) return;
            filled = true; shown = file;
            NewsNotes(list,file);
        };
        feedPaint();
        return PageView("news",null,body);
    }
    FeedFace NewsFeed(Panel host,FeedView now) {
        bool loading = now.Phase == FeedPhase.Downloading || now.Phase == FeedPhase.Preparing;
        if (now.Waits && !loading) return NewsBanner(host,now);
        var pane = Pane(host);
        ((FrameworkElement)host.Children[0]).Margin = new Thickness(0,0,0,24);
        if (loading) return FeedRow(pane,now,true);
        var row = new DockPanel(); pane.Children.Add(row);
        var mark = FeedMark(now.Phase); mark.Margin = new Thickness(0,10,16,0); mark.VerticalAlignment = VerticalAlignment.Top;
        DockPanel.SetDock(mark,Dock.Left); row.Children.Add(mark);
        return FeedRow(row,now,true,Sections().Contains("updates") ? RowButton(T("newsSettings"),delegate { section = "updates"; Go("settings"); },"Ghost") : null);
    }
    FrameworkElement FeedMark(FeedPhase phase) {
        if (phase == FeedPhase.Checking) return Theme.Spinner(24,P("Muted"));
        if (phase == FeedPhase.Current) return Icons.Draw("circle-check",24,P("Ok"));
        bool wrong = phase == FeedPhase.Refused || phase == FeedPhase.Unreachable;
        return Icons.Draw(wrong ? "triangle-exclamation-point" : "info",24,P(wrong ? "Amber" : "Muted"));
    }
    FeedFace NewsBanner(Panel host,FeedView now) {
        bool ready = now.Phase == FeedPhase.Ready;
        var face = new FeedFace { Buttons = FeedButtons(now,BannerArt ? "GlassStyle" : "Button") };
        var notes = Btn(T("releaseNotes"),delegate { if (newsTurn != null) newsTurn(now.Version); },BannerArt ? "GlassStyle" : "Button",Icons.Of("scroll-text"));
        var label = Words(T(ready ? "updateLabel.ready" : "updateLabel.available"),12.5,18,BannerArt ? OnPoster("brass") : P("Muted"),600);
        var title = Headline("",34,38,P(BannerArt ? "OnArt" : "Ink"),true); title.Margin = new Thickness(0,4,0,0);
        var line = Words("",14,20,BannerArt ? OnPoster("muted") : P("Muted"),400,true); line.Margin = new Thickness(0,6,0,0); line.MaxWidth = 560; line.HorizontalAlignment = HorizontalAlignment.Left;
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Bottom, Children = { label,title,line } };
        var ends = new Flow(new UIElement[]{ notes }.Concat(face.Buttons)) { Gap = 12, VerticalAlignment = VerticalAlignment.Bottom };
        var banner = Banner(200,new SideRow(words,ends) { Gap = 32, Below = 20 });
        banner.Margin = new Thickness(0,0,0,28);
        host.Children.Add(banner);
        face.Say = view => {
            title.Text = ProductNames.Product + " " + view.Version;
            FeedSay(line,view.Line ?? T("updateAvailableBody"));
            notes.Visibility = ReleaseOf(view.Version) == null ? Visibility.Collapsed : Visibility.Visible;
        };
        return face;
    }
    ChangelogRelease ReleaseOf(string version) {
        var file = News;
        return version == null || file == null || file.releases == null ? null : file.releases.FirstOrDefault(r => r.version == version);
    }

    void NewsNotes(Panel host,ChangelogFile file) {
        host.Children.Clear();
        newsTurn = null;
        if (file == null || file.releases == null || file.releases.Count == 0) { host.Children.Add(Nothing(T("newsNone"),null)); return; }
        var mine = ReleaseNumber.Parse(Product.Version);
        Func<ChangelogRelease,bool> coming = r => { var n = ReleaseNumber.Parse(r.version); return n != null && mine != null && n > mine; };
        var installed = ReleaseOf(Product.Version) ?? file.releases.FirstOrDefault(r => !coming(r));
        var first = installed ?? file.releases[0];
        if (ReleaseOf(newsShown) == null || newsShown == first.version) newsShown = null;
        var columns = new PaneRow { Shares = new[]{ 0.6,0.4 } };
        var card = new Swap { VerticalAlignment = VerticalAlignment.Top };
        var side = new StackPanel();
        columns.Children.Add(card);
        var known = installed == null ? null : Changelog.In(installed.notes,locale.Code);
        var beside = known == null || known.known == null ? new List<string>() : known.known;
        if (beside.Count > 0) {
            var issues = NewsPane(side,T("newsGroup_known"));
            foreach (string text in beside) NewsLine(issues,"triangle-exclamation-point","Amber",text);
        }
        var others = file.releases.Where(r => r != first).ToList();
        var rows = new Dictionary<string,Grid>();
        if (others.Count > 0) {
            var list = NewsPane(side,T(others.Any(coming) ? "newsOther" : "newsEarlier"));
            foreach (var r in others) { string version = r.version; rows[version] = NewsRow(list,r,delegate { newsTurn(version); }); }
        }
        if (side.Children.Count > 0) columns.Children.Add(side);
        host.Children.Add(columns);
        Action mark = delegate { foreach (var pair in rows) ((Border)pair.Value.Children[0]).Background = pair.Key == newsShown ? P("RowOn") : null; };
        Func<FrameworkElement> draw = () => newsShown == null ? NewsRelease(first,beside,null) : NewsRelease(ReleaseOf(newsShown),beside,delegate { newsTurn(null); });
        newsTurn = version => {
            string left = newsShown;
            newsShown = version == first.version ? null : version;
            if (left == newsShown) { PageTo(card); return; }
            bool held = card.IsKeyboardFocusWithin;
            mark();
            card.Turn(draw(),new Vector(0,Tokens.Number("motion.rise")),pageScroll);
            PageTo(card);
            if (held && left != null && rows.ContainsKey(left)) FocusLater(rows[left].Children[1]);
        };
        card.Child = draw();
        mark();
    }
    FrameworkElement NewsRelease(ChangelogRelease r,List<string> beside,Action back) {
        var holder = new StackPanel();
        var body = Pane(holder);
        ((FrameworkElement)holder.Children[0]).Margin = new Thickness(0);
        var high = Changelog.In(r.highlights,locale.Code);
        var words = new StackPanel();
        words.Children.Add(Headline(ProductNames.Product + " " + r.version,CardTitleSize,22,P("Ink"),true));
        string said = NewsWhen(r,high);
        if (said != null) { var line = Words(Tied(said),13,20,P("Muted"),400,true); line.Margin = new Thickness(0,2,0,0); words.Children.Add(line); }
        var head = new DockPanel { Margin = new Thickness(0,0,0,6) };
        if (back != null) {
            var arrow = Btn("",back,"IconStyle",Icons.Of("arrow-left"));
            arrow.Margin = new Thickness(-8,-7,6,0); arrow.VerticalAlignment = VerticalAlignment.Top; arrow.ToolTip = T("back"); AutomationProperties.SetName(arrow,T("back"));
            DockPanel.SetDock(arrow,Dock.Left); head.Children.Add(arrow);
        }
        head.Children.Add(words);
        body.Children.Add(head);
        AutomationProperties.SetName(holder,ProductNames.Product + " " + r.version);
        var items = high == null ? null : high.items;
        if (items == null || items.Count == 0) { NewsGroups(body,r,beside); return holder; }
        var list = new StackPanel(); body.Children.Add(list);
        foreach (string item in items) NewsLine(list,"sparkles","Muted",item);
        var groups = new StackPanel();
        bool open = newsOpen.Contains(r.version);
        if (open) NewsGroups(groups,r,beside);
        var all = Unfolder(groups,"whatsNewAll",ProductNames.Product + " " + r.version,"LinkStyle",open,on => {
            if (on) newsOpen.Add(r.version); else newsOpen.Remove(r.version);
            if (on && groups.Children.Count == 0) NewsGroups(groups,r,beside);
        });
        all.HorizontalAlignment = HorizontalAlignment.Left; all.Margin = new Thickness(-8,0,0,-6);
        list.Children.Add(new Border { BorderBrush = P("Edge"), BorderThickness = new Thickness(0,1,0,0), Padding = new Thickness(0,8,0,0), Child = all });
        body.Children.Add(groups);
        return holder;
    }
    StackPanel NewsPane(Panel parent,string title) {
        var body = Pane(parent);
        AutomationProperties.SetName(parent.Children[parent.Children.Count - 1],title);
        var head = Headline(title,CardTitleSize,22,P("Ink"),true); head.Margin = new Thickness(0,0,0,6);
        var list = new StackPanel();
        body.Children.Add(head); body.Children.Add(list);
        return list;
    }
    void NewsLine(Panel list,string icon,string tone,string text) {
        var row = new DockPanel();
        var mark = Icons.Draw(icon,18,P(tone)); mark.Margin = new Thickness(0,1,12,0); mark.VerticalAlignment = VerticalAlignment.Top;
        DockPanel.SetDock(mark,Dock.Left); row.Children.Add(mark);
        row.Children.Add(Words(Tied(text),14,20,P("Ink"),400,true));
        list.Children.Add(new Border { BorderBrush = P("Edge"), BorderThickness = new Thickness(0,list.Children.Count == 0 ? 0 : 1,0,0), Padding = new Thickness(0,10,0,10), Child = row });
    }
    void NewsGroups(Panel list,ChangelogRelease r,List<string> beside) {
        var notes = Changelog.In(r.notes,locale.Code);
        if (notes == null) return;
        foreach (string group in Changelog.Groups) {
            var lines = notes.Group(group);
            if (lines != null && group == "known") lines = lines.Except(beside).ToList();
            if (lines == null || lines.Count == 0) continue;
            var name = Words(T("newsGroup_" + group),14,20,P("Ink"),600); name.Margin = new Thickness(0,12,0,6);
            list.Children.Add(name);
            foreach (string text in lines) {
                var line = Words(Tied(text),13.5,20,P("Muted"),400,true); line.Margin = new Thickness(0,0,0,8);
                list.Children.Add(line);
            }
        }
    }
    Grid NewsRow(Panel list,ChangelogRelease r,Action open) {
        var high = Changelog.In(r.highlights,locale.Code);
        string name = ProductNames.Product + " " + r.version, day = NewsDay(r), title = high == null ? null : high.title;
        var row = new DockPanel { MinHeight = 56, Margin = new Thickness(12,0,8,0) };
        var icon = Icons.Draw("scroll-text",18,P("Muted")); icon.HorizontalAlignment = HorizontalAlignment.Center; icon.VerticalAlignment = VerticalAlignment.Center;
        var tile = new Border { Width = 36, Height = 36, CornerRadius = Theme.Round("control"), Background = P("Hollow"), Margin = new Thickness(0,0,14,0), VerticalAlignment = VerticalAlignment.Center, Child = icon };
        DockPanel.SetDock(tile,Dock.Left); row.Children.Add(tile);
        var arrow = Icons.Draw("chevron-right",16,P("Muted")); arrow.Margin = new Thickness(14,0,0,0); arrow.VerticalAlignment = VerticalAlignment.Center;
        DockPanel.SetDock(arrow,Dock.Right); row.Children.Add(arrow);
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0,8,0,8) };
        words.Children.Add(new Flow(new UIElement[]{ Words(name,14,20,P("Ink"),500), day == null ? null : Words(day,12.5,20,P("Faint")) }));
        if (!String.IsNullOrEmpty(title)) words.Children.Add(Words(Tied(title),12.5,18,P("Muted"),400,true));
        row.Children.Add(words);
        var around = new Thickness(-12,0,-12,0);
        var button = new Button { Style = S("TableRow"), Content = row, HorizontalContentAlignment = HorizontalAlignment.Stretch, Margin = around };
        AutomationProperties.SetName(button,Listed(new[]{ name,day,title }.Where(p => !String.IsNullOrEmpty(p))));
        button.Click += delegate { Guard(open); };
        if (list.Children.Count > 0) list.Children.Add(new Border { Height = 1, Background = P("Edge") });
        var cell = new Grid { Children = { new Border { CornerRadius = Theme.Round("control"), Margin = around },button } };
        list.Children.Add(cell);
        return cell;
    }
    string NewsWhen(ChangelogRelease r,ChangelogHighlights high) {
        string day = NewsDay(r), title = high == null ? null : high.title;
        if (String.IsNullOrEmpty(day) || String.IsNullOrEmpty(title)) return day ?? title;
        bool tight = locale.Code == "zh-CN";
        string stop = tight ? "\u3002" : ".";
        return (day.EndsWith(".",StringComparison.Ordinal) ? day : day + stop) + (tight ? "" : " ") + title + stop;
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
        sheet.Foot(Btn(T("whatsNewAll"),delegate { sheet.Close(); newsOpen.Add(r.version); Go("news"); },"Ghost"),Btn(T("ok"),delegate { sheet.Close(); },"Primary"));
    }
}
}
