// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    static readonly Size[] PageSizes = { new Size(1280,800), new Size(960,620), new Size(960,520), new Size(1920,1080), new Size(3440,1440), new Size(853,485) };
    static readonly string[] HomeStates = { "game","game-running","game-prepare","game-counting","game-preparing","game-preparing-then-play","game-preparing-held","game-preparing-last","game-paused","game-stalled","game-shaders-partial","game-repair" };

    static IEnumerable<TextBlock> ShownTexts(Shell shell) {
        foreach (var text in Below<TextBlock>(shell.root)) {
            if (text.ActualWidth <= 0 || String.IsNullOrWhiteSpace(text.Text)) continue;
            bool shown = true;
            for (DependencyObject up = text; up != null && up != shell.root; up = VisualTreeHelper.GetParent(up)) { var e = up as UIElement; if (e != null && (e.Visibility != Visibility.Visible || e.Opacity == 0)) { shown = false; break; } }
            if (shown) yield return text;
        }
    }
    static IEnumerable<string> PageWords(Shell shell) {
        return ShownTexts(shell).Select(t => Tuple.Create(t,t.TransformToAncestor(shell.root).TransformBounds(new Rect(t.RenderSize)))).OrderBy(t => Math.Round(t.Item2.Y / 6)).ThenBy(t => t.Item2.X)
            .Select(t => Math.Round(t.Item2.X) + "\t" + Math.Round(t.Item2.Y) + "\t" + Math.Round(t.Item2.Width) + "\t" + t.Item1.FontSize.ToString("0.#",CultureInfo.InvariantCulture) + "\t" + t.Item1.Text.Replace("\n"," / "));
    }
    static List<string> PageFaults(Shell shell,string at) {
        var said = new List<string>();
        foreach (var head in Below<HeadRow>(shell.root)) {
            var boxes = new List<Rect>();
            foreach (var part in head.Children.OfType<FrameworkElement>().Where(e => e.ActualWidth > 0 && e.Visibility == Visibility.Visible)) {
                var box = part.TransformToAncestor(head).TransformBounds(new Rect(part.RenderSize));
                if (box.Left < -0.5 || box.Right > head.ActualWidth + 0.5 || box.Top < -0.5) said.Add(at + ": the head's " + part.GetType().Name + " takes " + Math.Round(box.Width) + " of " + Math.Round(head.ActualWidth) + " px");
                foreach (var other in boxes) { var both = Rect.Intersect(other,box); if (!both.IsEmpty && both.Width > 1 && both.Height > 1) said.Add(at + ": the head's " + part.GetType().Name + " lies over another part"); }
                boxes.Add(box);
            }
        }
        foreach (var text in ShownTexts(shell).Where(t => shell.prefs.library.All(g => g.Title != t.Text))) {
            var box = text.TransformToAncestor(shell.root).TransformBounds(new Rect(text.RenderSize));
            if (box.Left < -0.5 || box.Right > shell.root.ActualWidth + 0.5) said.Add(at + ": " + Named(text) + " leaves the window");
            var face = new Typeface(text.FontFamily,text.FontStyle,text.FontWeight,text.FontStretch);
            var whole = new FormattedText(text.Text,CultureInfo.InvariantCulture,FlowDirection.LeftToRight,face,text.FontSize,Brushes.Black,1.0);
            if (text.TextWrapping == TextWrapping.NoWrap) { if (whole.WidthIncludingTrailingWhitespace > text.ActualWidth + 1) said.Add(at + ": " + Named(text) + " cut (" + Math.Round(whole.WidthIncludingTrailingWhitespace) + " px in " + Math.Round(text.ActualWidth) + ")"); }
            else if (!Double.IsInfinity(text.MaxHeight)) {
                double one = whole.Height;
                whole.MaxTextWidth = text.ActualWidth + 0.5;
                int lines = (int)Math.Round(whole.Height / one);
                if (lines * text.LineHeight > text.MaxHeight + 1) said.Add(at + ": " + Named(text) + " takes " + lines + " lines");
            }
        }
        return said;
    }

    internal static void GameFactChecks(string root,string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("gameFacts: " + what); };
        string title = Directory.CreateDirectory(Path.Combine(root,"title")).FullName, shots = Directory.CreateDirectory(Path.Combine(root,"shots")).FullName;
        File.WriteAllText(Path.Combine(title,"title.exe"),"stand-in");
        string asked = Environment.GetEnvironmentVariable("COROQ_SCREENSHOTS");
        bool quiet = NoWindowsNotice;
        Environment.SetEnvironmentVariable("COROQ_SCREENSHOTS",shots);
        EngineRunningProbe = () => false; EnginePidsProbe = () => new int[0]; NoWindowsNotice = true;
        try {
            var p = new Preferences { onboarded = true, language = "en", data = Path.Combine(root,"data"), cache = Path.Combine(root,"cache") };
            var g = new GameEntry { path = Path.Combine(title,"title.exe"), title = "Title", shaders = "ready", playSeconds = 7200 };
            p.library.Add(g);
            var shell = new Shell(home,p,false) { view = new Size(1280,800) };
            DateTime now = DateTime.UtcNow, before = now.AddDays(-2);
            Action<DateTime,int> session = (at,minutes) => SessionHistory.Add(shell.TitleFolder(g),SessionHistory.Of(at,TimeSpan.FromMinutes(minutes),false,0,true,"series-x",null));
            Action<string,DateTime> picture = (name,at) => { string path = Path.Combine(shots,name + ".png"); File.WriteAllBytes(path,new byte[256]); File.SetLastWriteTimeUtc(path,at); };
            session(before,60);
            picture("during",before.AddMinutes(20)); picture("after",before.AddHours(5));
            shell.ReadFactsAgain(g);
            shell.Go("details",g); shell.Lay();
            Func<ShotStrip> strip = () => Below<ShotStrip>(shell.stage).Single();
            Func<TextBlock> played = () => Below<TextBlock>(shell.stage).Single(t => t.Text == shell.T("factPlayed"));
            Pump(() => strip().Children.Count > 0,8000); shell.Lay();
            var facts = shell.homeFacts[g.path];
            need(strip().Children.Count == 1,"the pictures of its own sessions only: " + strip().Children.Count + " of " + Screenshots(shots).Count + ", " + facts.Sessions.Count + " sessions" + (facts.Reading ? ", still reading" : ""));
            need(LogicalTexts(shell.stage).Contains(shell.T("factSession")),"one session: " + String.Join(" | ",LogicalTexts(shell.stage)));
            var words = played(); var shot = strip().Children[0];
            DateTime read = shell.homeFacts[g.path].Read;
            shell.ReadFactsAgain(g); Pump(() => shell.homeFacts[g.path].Read > read,8000); shell.Lay();
            need(shell.homeFacts[g.path].Read > read && ReferenceEquals(played(),words) && ReferenceEquals(strip().Children[0],shot),"read again without anything new: nothing is drawn again");
            session(now.AddMinutes(-30),25); picture("last",now.AddMinutes(-10));
            shell.ReadFactsAgain(g); Pump(() => strip().Children.Count == 2,8000); shell.Lay();
            need(strip().Children.Count == 2 && LogicalTexts(shell.stage).Contains(shell.T("factSessions",2)),"the session that has just ended, and its picture: " + strip().Children.Count);
            var benchFacts = shell.FactsShown(g,new HomeFacts { Bench = new BenchRecord { Fps = 59.6, Low1 = 30, At = now } });
            var benchFact = benchFacts.FirstOrDefault(f => f.Label == shell.T("factBench"));
            need(benchFact != null && benchFact.Parts != null && benchFact.Parts.Length == 2 && benchFact.Parts[0] == "59.6" && benchFact.Parts[1] == shell.T("factFps"),
                "the benchmark fact names rendered FPS: " + (benchFact == null ? "no fact" : String.Join(" ",benchFact.Parts)));
            foreach (string code in Locale.Codes) {
                var l = new Locale(code);
                need(l.T("factFps").Trim().Length > 0 && l.T("factFps") != "FPS" && !l.T("factFps").Contains("{") && !l.T("factFps").Contains("?"),code + ": factFps names rendered FPS (" + l.T("factFps") + ")");
            }
        } finally { Environment.SetEnvironmentVariable("COROQ_SCREENSHOTS",asked); EngineRunningProbe = null; EnginePidsProbe = null; NoWindowsNotice = quiet; }
        Console.WriteLine("gameFacts: the facts and the pictures of a game are its own, follow its sessions, and stay still when nothing is new; the benchmark fact names rendered FPS in " + Locale.Codes.Length + " languages");
    }

    internal static void GamePageChecks(string home) {
        UiContext();
        Motion.Still = true;
        int seen = 0;
        var problems = new List<string>();
        foreach (string lang in Locale.Codes)
            foreach (var size in lang == "en" || lang == "de" || lang == "ru" ? PageSizes : PageSizes.Take(2)) {
                var shell = new Shell(home,new Preferences { onboarded = true, language = lang },true) { view = size };
                foreach (string shot in HomeStates) {
                    string at = shot + " " + lang + " " + size.Width + "x" + size.Height;
                    Action<bool,string> need = (ok,what) => { seen++; if (!ok) problems.Add(at + ": " + what); };
                    shell.Restate(shot);
                    var body = (Panel)Below<ContentColumn>(shell.tabBody).First().Child;
                    var parts = body.Children.OfType<FrameworkElement>().Where(e => e.ActualHeight > 0).ToList();
                    var pane = Below<FrameworkElement>(shell.tabBody).FirstOrDefault(e => e.ActualHeight > 0 && NameOf(e) == shell.T("shaderPane"));
                    need(pane == null || parts[0].IsAncestorOf(pane) || parts[0] == pane,"the shaders come first");
                    var facts = Below<Button>(shell.tabBody).Where(b => new[]{"factPlayed","homeLastSession","factSave","factBench"}.Any(k => NameOf(b).StartsWith(shell.T(k),StringComparison.Ordinal))).ToList();
                    need(facts.Count == 4,facts.Count + " facts of 4");
                    foreach (string word in new[]{"pictureTitle","pcTitle"}) need(Below<TextBlock>(shell.tabBody).Any(t => t.Text == shell.T(word)),"no " + word);
                    var shots = Below<ShotStrip>(shell.tabBody).SelectMany(s => s.Children.OfType<FrameworkElement>()).Where(e => e.ActualWidth > 0).ToList();
                    need(shots.Count >= 1 && shots.Select(e => Math.Round(e.TransformToAncestor(shell.stage).Transform(new Point()).Y)).Distinct().Count() == 1 && shots.All(e => NameOf(e).Length > 0),"the last screenshots, in one row, each with a name");
                    problems.AddRange(PageFaults(shell,at));
                }
                if (size != PageSizes[0]) continue;
                foreach (var fact in new[]{ Tuple.Create("factSave","saves"),Tuple.Create("factPlayed","sessions"),Tuple.Create("homeLastSession","sessions"),Tuple.Create("factBench","runs") }) {
                    shell.Restate("game");
                    Below<Button>(shell.tabBody).First(b => NameOf(b).StartsWith(shell.T(fact.Item1),StringComparison.Ordinal)).RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                    string place = shell.detailsTab == "performance" ? shell.perfAt.View : shell.detailsTab;
                    seen++; if (place != fact.Item2) problems.Add(lang + ": " + fact.Item1 + " opens " + place);
                }
            }
        if (problems.Count > 0) throw new InvalidOperationException("gamePage: " + problems.Count + " problem(s): " + String.Join(" | ",problems.Take(40)));
        Console.WriteLine("gamePage: " + seen + " checks: shaders first, four facts that open their place, two panes, the last screenshots; nothing cut from 853 x 485 to 3440 x 1440");
    }

    internal static void LibraryPageChecks(string home) {
        UiContext();
        Motion.Still = true;
        int seen = 0;
        var problems = new List<string>();
        foreach (string lang in new[]{"en","fr","de","ru","pl"})
            foreach (var size in PageSizes)
                foreach (int count in new[]{1,2,5,8}) {
                    string at = count + " " + lang + " " + size.Width + "x" + size.Height;
                    Action<bool,string> need = (ok,what) => { seen++; if (!ok) problems.Add(at + ": " + what); };
                    var shell = new Shell(home,new Preferences { onboarded = true, language = lang },true) { view = size };
                    Demo.Fill(shell.prefs);
                    var games = shell.prefs.library;
                    while (games.Count < count) games.Add(new GameEntry { title = "Harbor " + games.Count, path = Demo.Folder("Harbor " + games.Count) + @"\Harbor.exe", shaders = "never", console = "series-x", added = games.Count });
                    if (games.Count > count) games.RemoveRange(count,games.Count - count);
                    shell.page = "library"; shell.Draw(); shell.Lay();
                    var featured = shell.Featured;
                    need(Below<PlaySplit>(shell.stage).Count() == 1,"one Play button");
                    var tiles = Below<TileGrid>(shell.stage).SelectMany(t => t.Children.OfType<Button>()).ToList();
                    need(count == 1 ? tiles.Count == 0 : tiles.Count == count,tiles.Count + " tiles");
                    need(tiles.All(t => t.Tag != featured),"the first game twice");
                    need(Below<Button>(shell.stage).Any(b => NameOf(b) == shell.T("openGame",featured.Title)),"the large picture opens its page");
                    need((shell.search != null && Below<TextBox>(shell.stage).Any()) == count >= SearchFrom,"the search from " + SearchFrom + " games");
                    need(Below<ComboBox>(shell.stage).Any() == count > 1,"the sorting from two games");
                    need(shell.tourTargets["add"].ActualHeight > 0,"a way to add a game");
                    if (count > 1) { shell.tourTargets["add"].RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent)); shell.Lay(); }
                    var ways = Below<Button>(count == 1 ? (DependencyObject)shell.stage : shell.overlay).Select(NameOf).ToList();
                    need(ways.Contains(shell.T("findGames")) && ways.Contains(shell.T("chooseFolder")),"a way to look for the other games and one to point at a folder");
                    if (count > 1) { shell.addSheet.Close(); shell.Lay(); }
                    problems.AddRange(PageFaults(shell,at));
                    if (count < SearchFrom) {
                        shell.OpenSearch(); shell.Lay();
                        need(Below<TextBox>(shell.stage).Any() == count > 1,"Ctrl K shows the search when there is a choice");
                        problems.AddRange(PageFaults(shell,at + " search"));
                        shell.LeaveSearch(); shell.Lay();
                        need(!Below<TextBox>(shell.stage).Any(),"the search leaves with Escape");
                        shell.query = "zzzz"; shell.RenderPage(false); shell.Lay();
                        need(Below<TextBox>(shell.stage).Any() == count > 1 && shell.query == (count > 1 ? "zzzz" : ""),"what is searched for is always in sight");
                        continue;
                    }
                    shell.query = "zzzz"; shell.RefillLibrary(); shell.Lay();
                    need(shell.libraryFeature.Visibility == Visibility.Collapsed && Below<TextBlock>(shell.libraryGrid).Count(t => t.Text == shell.T("noMatches")) == 1,"nothing found, said once");
                    shell.query = "harbor"; shell.RefillLibrary(); shell.Lay();
                    var found = Below<TileGrid>(shell.libraryGrid).SelectMany(t => t.Children.OfType<Button>()).ToList();
                    need(found.Count == games.Count(g => g.Title.IndexOf("harbor",StringComparison.OrdinalIgnoreCase) >= 0) && found.All(t => t.Tag != null),"the games found, without the tile that adds one");
                    need(shell.tileSays.Count == found.Count,shell.tileSays.Count + " tiles kept up to date for " + found.Count + " shown");
                }
        if (problems.Count > 0) throw new InvalidOperationException("libraryPage: " + problems.Count + " problem(s): " + String.Join(" | ",problems.Take(40)));
        Console.WriteLine("libraryPage: " + seen + " checks: the last game large, the others once each, sorting from two, search from " + SearchFrom + "; nothing cut from 853 x 485 to 3440 x 1440");
    }
}
}
