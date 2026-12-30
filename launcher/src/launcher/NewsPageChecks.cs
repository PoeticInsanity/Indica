// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    static readonly Dictionary<string,string[]> NewsButtons = new Dictionary<string,string[]> { { "", new[]{ "updateCheckNow","newsSettings" } }, { "waiting", new[]{ "updateDownload" } }, { "ready", new[]{ "updateRestart" } },
        { "downloading", new[]{ "cancel" } }, { "refused", new[]{ "updateCheckNow","newsSettings" } }, { "login", new[]{ "updateOpenPage","updateCheckNow","newsSettings" } }, { "closed", new[]{ "updateOpenPage","updateCheckNow" } },
        { "blocked", new[]{ "updateOpenDirect","updateDownload" } } };

    internal static void NewsPageChecks(string root) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("newsPage: " + what); };
        string shipped = ShippedChangelog(), before = Changelog.PackagedForTests, channel = Changelog.ChannelForTests;
        need(shipped != null,"changelog.json beside the program or in the tree");
        string home = Directory.CreateDirectory(Path.Combine(root,"news","demo")).FullName, coming = Path.Combine(home,"coming.json");
        int pages = 0;
        try {
            Changelog.ChannelForTests = null; Changelog.PackagedForTests = shipped;
            var file = Changelog.Packaged(false);
            foreach (string code in Locale.Codes) {
                var shell = new Shell(home,new Preferences { onboarded = true, language = code },true) { hardware = Hardware.Sample(), page = "news", current = null };
                try {
                    pages += shell.NewsStates(code,need);
                    shell.NewsVersions(file,code,need);
                } finally { shell.Close(); }
            }
            var same = Changelog.Packaged(false);
            same.releases[0].notes["en"].known = new List<string> { "Still there" };
            same.releases[1].notes["en"].known = new List<string> { "Still there","Gone since" };
            File.WriteAllText(coming,ChangelogText("stable",null,same.releases));
            Changelog.PackagedForTests = coming;
            var kept = new Shell(home,new Preferences { onboarded = true, language = "en" },true) { hardware = Hardware.Sample(), page = "news", current = null };
            try { kept.LayPage(new Size(1280,800)); kept.NewsVersions(same,"en",(ok,what) => need(ok,"a known issue of two versions: " + what)); } finally { kept.Close(); }
            File.WriteAllText(coming,ChangelogText("stable",null,new[]{ ChangelogNote("9.9.9","What comes") }.Concat(file.releases)));
            Changelog.PackagedForTests = coming;
            var next = new Shell(home,new Preferences { onboarded = true, language = "en" },true) { hardware = Hardware.Sample(), page = "news", current = null };
            try {
                next.demoFeed = FeedAs(FeedPhase.Available,"9.9.9",next.T("updateAvailable","9.9.9"),null);
                next.LayPage(new Size(1280,800));
                need(LogicalTexts(next.stage).Contains(next.T("newsOther")) && !LogicalTexts(next.stage).Contains("What comes"),"the version that comes is one of the other versions");
                Push(next.NewsButton("releaseNotes"));
                need(next.newsShown == "9.9.9" && LogicalTexts(next.stage).Contains("What comes"),"the notes of the version that comes, from its banner");
                next.Go("help"); need(next.newsShown == null,"another page forgets the version shown");
            } finally { next.Close(); }
        } finally { Changelog.PackagedForTests = before; Changelog.ChannelForTests = channel; }
        Console.WriteLine("newsPage: " + NewsButtons.Count + " states of the update at 853 x 485, 960 x 620, 1280 x 800 and 2560 x 1400 in " + Locale.Codes.Length + " languages (" + pages + " pages), nothing cut, one main button at most;"
            + " each version opens in the card with all its notes and goes back, the known issues of this version stay beside it and are said once");
    }
    Button NewsButton(string key) { return Logical(stage).OfType<Button>().SingleOrDefault(b => b.Visibility == Visibility.Visible && NameOf(b) == T(key)); }
    List<string> NewsActs() {
        var keys = NewsButtons.Values.SelectMany(k => k).Concat(new[]{ "releaseNotes" }).Distinct().ToList();
        return Logical(stage).OfType<Button>().Where(b => b.Visibility == Visibility.Visible).Select(b => keys.FirstOrDefault(k => T(k) == NameOf(b))).Where(k => k != null).ToList();
    }
    int NewsStates(string code,Action<bool,string> need) {
        int seen = 0;
        foreach (var state in NewsButtons) {
            feedReady = state.Key == "ready" ? DemoNext() : null; updateRebuilds = state.Key == "ready";
            demoFeed = DemoFeedOf(state.Key);
            string at = code + ": " + (state.Key.Length == 0 ? "up to date" : state.Key);
            foreach (var size in new[]{ new Size(853,485), new Size(960,620), new Size(1280,800), new Size(2560,1400) }) {
                lastPageFailure = null;
                LayPage(size);
                need(lastPageFailure == null,at + ": drawn at " + size + ": " + lastPageFailure);
                NeedFit(stage,at + " at " + size,need);
                need(NewsActs().SequenceEqual(state.Value),at + " at " + size + ": the buttons " + String.Join(", ",NewsActs()));
                need(Logical(stage).OfType<Button>().Count(b => b.Style == S("Primary")) <= 1,at + ": one main button at most");
                var columns = Logical(stage).OfType<PaneRow>().Single(p => p.Shares != null);
                var parts = columns.Children.Cast<FrameworkElement>().ToList();
                var places = parts.Select(p => p.TranslatePoint(new Point(),columns)).ToList();
                bool beside = size.Width >= 1280;
                need(parts.Count == 2 && (beside ? places[0].Y == places[1].Y && Math.Abs(parts[0].ActualWidth - 1.5 * parts[1].ActualWidth) < 1.5 : places[1].Y > places[0].Y + parts[0].ActualHeight),
                    at + " at " + size + ": the notes and the versions " + (beside ? "side by side, 3 to 2" : "one under the other"));
                seen++;
            }
            NeedStops(Logical(stage).OfType<StackPanel>().First(p => p.Focusable),at,need);
        }
        demoFeed = DemoFeedOf("downloading"); feedReady = null; updateRebuilds = false;
        RenderPage(false);
        var cancel = NewsButton("cancel");
        demoFeed = DemoFeedOf("downloading"); demoFeed.Fraction = 0.9; demoFeed.Line = "9 / 10";
        feedPaint();
        need(cancel != null && NewsButton("cancel") == cancel && LogicalTexts(stage).Contains("9 / 10"),code + ": a download goes on in place");
        demoFeed = null;
        LayPage(new Size(960,620));
        Push(NewsButton("newsSettings"));
        need(page == "settings" && section == "updates",code + ": the update settings, from What's new");
        page = "news"; RenderPage(false);
        return seen;
    }
    void NewsVersions(ChangelogFile file,string code,Action<bool,string> need) {
        var first = file.releases.FirstOrDefault(r => r.version == Product.Version) ?? file.releases[0];
        Func<ChangelogRelease,string,List<string>> lines = (r,group) => (r.notes[code].Group(group) ?? new List<string>()).Select(Tied).ToList();
        Func<ChangelogRelease,List<string>> whole = r => Changelog.Groups.SelectMany(g => lines(r,g)).ToList(), brief = r => r.highlights[code].items.Select(Tied).ToList();
        Func<List<string>> said = () => LogicalTexts(stage).ToList();
        Func<string,Button> named = name => Logical(stage).OfType<Button>().SingleOrDefault(b => NameOf(b) == name);
        var known = lines(first,"known");
        string comma = Listed(new[]{ "","" });
        foreach (var r in file.releases) {
            string name = ProductNames.Product + " " + r.version, at = code + ": " + r.version;
            if (r != first) Push(RowNamed(stage,name + comma));
            var now = said();
            need(newsShown == (r == first ? null : r.version) && brief(r).All(now.Contains) && known.All(now.Contains),at + ": what it brings, with the known issues of this version");
            need(!whole(r).Except(known).Except(brief(r)).Any(now.Contains),at + ": its other notes folded");
            need(named(T("back")) == null == (r == first),at + ": back to this version from another one only");
            Push(named(T("whatsNewAll") + ", " + name));
            now = said();
            need(whole(r).All(now.Contains) && Changelog.Groups.All(g => now.Contains(T("newsGroup_" + g)) == (lines(r,g).Count > 0 || g == "known" && known.Count > 0)),at + ": all its notes in their groups, none empty");
            need(now.Count(t => known.Contains(t)) == known.Count,at + ": a known issue said once");
            Push(named(T("listHide") + ", " + name));
            need(!newsOpen.Contains(r.version),at + ": its notes folded again");
            if (r != first) Push(named(T("back")));
        }
        need(newsShown == null && brief(first).All(said().Contains),code + ": back to this version");
    }
}
}
