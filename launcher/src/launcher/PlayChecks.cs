// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;

namespace Coroq {
internal sealed partial class Shell {
    sealed class FaceCase {
        internal string Shot, Label, Status, Tone;
        internal PlayLook Look;
        internal bool Pane, Now, Bare, Wide;
        internal FaceCase(string shot,PlayLook look,string label = null,string status = null,string tone = null) { Shot = shot; Look = look; Label = label; Status = status; Tone = tone; }
    }
    static readonly FaceCase[] FaceCases = {
        new FaceCase("game",PlayLook.Flame,"play","readyToPlay","Ok"),
        new FaceCase("game-running",PlayLook.Live,"playLive",null,"Teal"),
        new FaceCase("game-starting",PlayLook.Live,"phaseStarting",null,"Teal"),
        new FaceCase("game-prepare",PlayLook.Flame,"play") { Pane = true },
        new FaceCase("game-rebuild",PlayLook.Flame,"play") { Pane = true },
        new FaceCase("game-counting",PlayLook.Work) { Pane = true, Now = true },
        new FaceCase("game-reading",PlayLook.Work) { Pane = true, Now = true },
        new FaceCase("game-preparing",PlayLook.Flame,"play","readyToPlay","Ok") { Pane = true },
        new FaceCase("game-preparing-then-play",PlayLook.Work) { Pane = true, Now = true },
        new FaceCase("game-preparing-last",PlayLook.Work) { Pane = true, Now = true, Wide = true },
        new FaceCase("game-preparing-held",PlayLook.Work) { Pane = true, Now = true },
        new FaceCase("game-finalizing",PlayLook.Flame,"play","readyToPlay","Ok") { Pane = true },
        new FaceCase("game-handover",PlayLook.Live,"phaseStarting") { Pane = true, Bare = true },
        new FaceCase("game-paused",PlayLook.Held,"resume") { Pane = true, Now = true },
        new FaceCase("game-stalled",PlayLook.Work,"shadersRetry") { Pane = true, Now = true },
        new FaceCase("game-recovery",PlayLook.Held,"resume") { Pane = true, Now = true },
        new FaceCase("game-shaders-rest",PlayLook.Flame,"play") { Pane = true },
        new FaceCase("game-shaders-partial",PlayLook.Flame,"play") { Pane = true },
        new FaceCase("game-shaders-world",PlayLook.Flame,"play") { Pane = true },
        new FaceCase("game-queued",PlayLook.Flame,"play") { Pane = true },
        new FaceCase("game-repair",PlayLook.Repair,"repair","playRepairNote","Amber") { Bare = true },
        new FaceCase("game-update",PlayLook.Flame,"playUpdate","","Ok"),
        new FaceCase("game-update-shaders",PlayLook.Flame,"playUpdate","","Ok"),
        new FaceCase("game-benchmark",PlayLook.Live,"playBench","playBenchStatus","Teal"),
        new FaceCase("game-other",PlayLook.Off,"play","playOneGame","Amber") { Bare = true },
        new FaceCase("game-missing",PlayLook.Off,"play","playGameMissing","Amber") { Bare = true },
        new FaceCase("game-copy",PlayLook.Repair,"playPick","playPickNote","Amber") { Bare = true },
    };
    static IEnumerable<string> Untrue(Shell shell,GameEntry g,PlayFace face) {
        var rows = shell.ChecksOf(g);
        Func<string,bool> well = key => rows.Any(r => r.Key == key && r.State == CheckState.Ok);
        if (face.Look == PlayLook.Repair && shell.CopyIssue(g) == null && well("engineFiles")) yield return "Repair, and a tick on the engine files";
        if (!shell.ShadersOf(g).EssentialReady && well("shaders")) yield return "shaders to prepare, and a tick on them";
        if ((shell.CopyIssue(g) != null || !shell.GameThere(g)) && well("gameFiles")) yield return "a copy not recognized or not there, and a tick on its files";
        if (face.Status == shell.T("readyToPlay") && rows.Any(r => r.State == CheckState.Fail)) yield return "ready to play, and a check that fails: " + rows.First(r => r.State == CheckState.Fail).Key;
    }
    void Restate(string shot) {
        Demo.Fill(prefs); playing = false; warmGame = null; warmQueue.Clear(); warmThenPlay = null; warmReading = warmChecking = warmSkip = false;
        FrameShot(shot,false); Draw(); Lay();
    }
    void Lay() { for (int pass = 0; pass < 2; pass++) { root.Measure(view); root.Arrange(new Rect(view)); root.UpdateLayout(); } }
    static bool Tidy(string words) { return !String.IsNullOrWhiteSpace(words) && words.IndexOf('·') < 0 && !words.EndsWith(".",StringComparison.Ordinal) && !words.Contains("{"); }
    static bool Again(Shell shell,string label,string words) { return words != null && shell.locale.Culture.CompareInfo.IndexOf(words,label,System.Globalization.CompareOptions.IgnoreCase) >= 0; }

    internal static void PlayFaceChecks(string home) {
        UiContext();
        Motion.Still = true;
        int seen = 0;
        var problems = new List<string>();
        foreach (string lang in Locale.Codes)
            foreach (var size in new[]{ new Size(1280,800), new Size(960,520) }) {
                var shell = new Shell(home,new Preferences { onboarded = true, language = lang },true) { view = size };
                Rect? place = null;
                foreach (var c in FaceCases) {
                    string at = c.Shot + " " + lang + " " + size.Width;
                    shell.Restate(c.Shot);
                    Action<bool,string> need = (ok,what) => { seen++; if (!ok) problems.Add(at + ": " + what); };
                    var splits = Below<PlaySplit>(shell.stage).ToList();
                    need(splits.Count == 1,splits.Count + " Play buttons");
                    if (splits.Count != 1) continue;
                    var face = splits[0].Face;
                    need(face.Look == c.Look,"looks " + face.Look);
                    need(c.Label == null || face.Label == shell.T(c.Label),"says " + face.Label);
                    need(c.Status == "" || (c.Pane && c.Status == null) ? face.Status == null : c.Status == null || face.Status == shell.T(c.Status),"under the title: " + face.Status);
                    need(c.Pane || face.Tone == c.Tone,"tone " + face.Tone);
                    var now = Below<Button>(shell.stage).FirstOrDefault(b => NameOf(b).StartsWith(shell.T("playNow"),StringComparison.Ordinal) && b.Visibility == Visibility.Visible);
                    need((now != null) == c.Now && (face.Now != null) == c.Now,"Play now beside it: " + !c.Now);
                    need(face.Menu != c.Bare && splits[0].More.Visibility == (face.Menu ? Visibility.Visible : Visibility.Collapsed),"its chevron: " + face.Menu);
                    var title = Below<HeadRow>(shell.stage).Single().Children.OfType<TextBlock>().First();
                    Func<FrameworkElement,Rect> box = e => e.TransformToAncestor(shell.stage).TransformBounds(new Rect(e.RenderSize));
                    var name = box(title);
                    if (place == null) place = name;
                    need(NearRect(place.Value,name),"the title moves from " + place + " to " + name);
                    var first = box(now ?? (FrameworkElement)splits[0]);
                    need(first.Left >= name.Right + 9.5 && Math.Abs(first.Bottom - box(splits[0]).Bottom) < 1,"the buttons beside the title: " + first + " after " + name);
                    need(lang != "en" || now == null || c.Wide || Math.Abs(splits[0].ActualWidth - 230) < 1,"Play takes " + splits[0].ActualWidth + " px");
                    need(!c.Wide || face.Sub == shell.Cap(shell.T("shadersLeft",shell.T("shaderUnderMinute"))),"not the last minute: " + face.Sub);
                    foreach (string untrue in Untrue(shell,shell.current,face)) need(false,untrue);
                    need(Tidy(face.Label) && Tidy(face.Sub),"words " + face.Label + " / " + face.Sub);
                    need(face.Status != face.Sub && face.Status != face.Label && face.Sub != face.Label,"the same thing twice: " + face.Label + " / " + face.Sub + " / " + face.Status);
                    need(c.Look != PlayLook.Live || (!Again(shell,face.Label,face.Sub) && !Again(shell,face.Label,face.Status)),"its label again: " + face.Label + " / " + face.Sub + " / " + face.Status);
                    need(shell.railLines.Where(l => l.Game == shell.current).All(l => l.Row.Visibility == Visibility.Collapsed),"its state once more in the rail");
                    need(Below<FrameworkElement>(shell.stage).Any(e => e.IsVisible | e.ActualHeight > 0 && NameOf(e) == shell.T("shaderPane")) == c.Pane,"the shaders on the page: " + !c.Pane);
                    int flames = splits.Count(s => s.Face.Look == PlayLook.Flame || s.Face.Look == PlayLook.Repair) + Below<Button>(shell.stage).Count(b => b.Style == shell.S("Primary") && b.ActualHeight > 0);
                    need(flames <= 1,flames + " main buttons on one page");
                    foreach (string cut in Overflows(splits[0]).Concat(now == null ? new List<string>() : Overflows(now))) need(false,cut);
                    var menu = shell.PlayMenu(shell.current,now != null).Where(m => m != MenuEntry.Rule).ToList();
                    need(menu.Any(m => m.Off == null) != c.Bare,"what its menu offers");
                    need(menu.All(m => Tidy(m.Label) && (m.Line == null || Tidy(m.Line)) && (m.Off == null || Tidy(m.Off))),"the menu's words: " + String.Join(" / ",menu.Select(m => m.Label + ", " + m.Line + ", " + m.Off)));
                    need(menu.Select(m => m.Label).Distinct().Count() == menu.Count && menu.All(m => m.Label != face.Label && (now == null || m.Label != shell.T("playNow"))),"a menu that repeats itself: " + String.Join(" / ",menu.Select(m => m.Label)));
                }
            }
        foreach (string lang in Locale.Codes) {
            var asked = new Shell(home,new Preferences { onboarded = true, language = lang },true) { view = new Size(960,520) };
            asked.Restate("game-prepare"); asked.ShowGate(asked.current); asked.Lay();
            var ways = Below<Button>(asked.TopLayer.Face).Where(b => b.ActualHeight > 0).ToList();
            seen++;
            if (ways.Count != 3 || ways.Select(b => Math.Round(b.TransformToAncestor(asked.root).Transform(new Point()).Y)).Distinct().Count() != 1) problems.Add("the shaders' question in " + lang + ": " + ways.Count + " ways out, not on one line");
        }
        var all = new Shell(home,new Preferences { onboarded = true, language = "en" },true) { view = new Size(1280,800) };
        foreach (string shot in GameStates.Concat(LibraryStates)) {
            all.Restate(shot);
            foreach (var split in Below<PlaySplit>(all.stage)) foreach (string untrue in Untrue(all,all.current ?? all.Featured,split.Face)) problems.Add(shot + ": " + untrue);
            seen++;
        }
        if (problems.Count > 0) throw new InvalidOperationException("playFaces: " + problems.Count + " problem(s): " + String.Join(" | ",problems.Take(24)));
        Console.WriteLine("playFaces: " + seen + " checks: " + FaceCases.Length + " states of Play in " + Locale.Codes.Length + " languages, their words, their menu and the shaders of the page");
    }

    internal static void PlayUpdateChecks(string root,string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("playUpdate: " + what); };
        string title = Directory.CreateDirectory(Path.Combine(root,"title")).FullName, path = Path.Combine(title,"title.exe");
        File.WriteAllText(Path.Combine(title,"MicrosoftGame.config"),"<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(path,"stand-in");
        ProcessStartInfo play = null;
        bool quiet = NoWindowsNotice;
        string needed = Environment.GetEnvironmentVariable(Precompile.NeededVariable);
        Environment.SetEnvironmentVariable(Precompile.NeededVariable,null);
        LaunchProbe = start => play = start; EngineRunningProbe = () => false; EnginePidsProbe = () => new int[0]; NoWindowsNotice = true;
        try {
            Func<UpdatePlay,Shell> open = asked => {
                play = null;
                var p = new Preferences { onboarded = true, language = "en", data = Path.Combine(root,"data"), cache = Path.Combine(root,"cache"), updatePlay = asked };
                var made = new Shell(home,p,false); made.commitAccepted = true;
                var g = made.AddGame(path); g.shaders = "ready"; g.preload = false;
                made.PlayAfterUpdate(); Pump(() => play != null,800);
                need(p.updatePlay == null,"the wish is spent");
                return made;
            };
            Func<string,string,TimeSpan,UpdatePlay> wish = (where,version,ago) => new UpdatePlay { path = where, version = version, at = (DateTime.UtcNow - ago).Ticks };
            var shell = open(wish(path,Product.Version,TimeSpan.FromMinutes(1)));
            need(play != null && shell.page == "details" && shell.current != null && shell.current.path == path,"updated, the game starts on its page");
            open(wish(path,"0.0.1",TimeSpan.FromMinutes(1))); need(play == null,"another version than the one asked: no start");
            open(wish(path,Product.Version,TimeSpan.FromHours(2))); need(play == null,"two hours later: no start");
            open(wish(path + "x",Product.Version,TimeSpan.FromMinutes(1))); need(play == null,"a game that left the library: no start");
            open(null); need(play == null,"nothing asked: no start");
            var lost = open(null);
            lost.feedReady = "9.9.9"; lost.UpdateThenPlay(lost.prefs.library[0]);
            need(lost.prefs.updatePlay == null && lost.feedReady == null && LogicalTexts(lost.toastHost).Contains(lost.T("updateLost","9.9.9")),"the update is gone: it says so, and nothing waits for it");

            const int essential = 5900;
            int prepared = 0, atPlay = -1;
            LaunchProbe = start => { play = start; atPlay = prepared; };
            Precompile.ReadProbe = (console,progress) => 0; Precompile.ScopeProbe = console => essential;
            Precompile.CheckProbe = (console,level) => level == "essential" ? essential - prepared : essential - prepared + 36770;
            Precompile.RunProbe = (console,total) => { prepared += total; return new WarmupProgress { Done = total, Total = total }; };
            Func<UpdatePlay,Shell> begin = asked => {
                play = null; prepared = 0; atPlay = -1;
                var p = new Preferences { onboarded = true, language = "en", console = "series-s", data = Path.Combine(root,"data"), cache = Path.Combine(root,"cache"),
                    updatePlay = asked, lastVersion = Product.Version, whatsNewSeen = DemoPrevious(Product.Version) };
                p.library.Add(new GameEntry { path = path, title = "Title", console = "series-s", shaders = "ready", shaderCache = "cache-a", essentialTotal = essential, preload = true });
                var made = new Shell(home,p,false) { changelog = new ChangelogFile { releases = new List<ChangelogRelease> { ChangelogNote(Product.Version,"A note") } } };
                made.commitAccepted = true;
                need(p.library[0].shaders == "needed","the update left the shaders to prepare again");
                made.RaiseEvent(new RoutedEventArgs(LoadedEvent));
                return made;
            };
            Func<Shell,bool> card = made => LogicalTexts(made.overlay).Contains(made.T("whatsNewTitle",Product.Version));
            var updated = begin(wish(path,Product.Version,TimeSpan.FromMinutes(1)));
            need(updated.page == "details" && updated.warmThenPlay == updated.prefs.library[0],"the shaders first, then the game");
            Pump(() => play != null,30000);
            need(play != null && atPlay == essential && updated.prefs.library[0].shaders == "ready","the essential part, then the game: " + atPlay);
            need(updated.prefs.library[0].fullWanted,"the rest is made afterwards");
            Pump(TimeSpan.FromMilliseconds(400));
            need(!card(updated) && updated.prefs.whatsNewSeen != Product.Version,"no card over a game that starts");
            Environment.SetEnvironmentVariable(Precompile.NeededVariable,"1");
            var soon = begin(wish(path,Product.Version,TimeSpan.FromMinutes(1))); Pump(() => play != null,30000);
            need(play != null && atPlay == 0 && soon.warmThenPlay == null && play.EnvironmentVariables[Precompile.ScopeVariable] == Precompile.Needed,"the most useful ones, then the game: " + atPlay);
            Environment.SetEnvironmentVariable(Precompile.NeededVariable,null);
            var ordinary = begin(null); Pump(TimeSpan.FromMilliseconds(800));
            need(play == null && card(ordinary),"an ordinary start shows what is new: " + String.Join(" | ",LogicalTexts(ordinary.overlay)));
        } finally {
            LaunchProbe = null; EngineRunningProbe = null; EnginePidsProbe = null; NoWindowsNotice = quiet;
            Precompile.ReadProbe = null; Precompile.ScopeProbe = null; Precompile.CheckProbe = null; Precompile.RunProbe = null;
            Environment.SetEnvironmentVariable(Precompile.NeededVariable,needed);
        }
        Console.WriteLine("playUpdate: Update and play starts the game once, in the version asked, within ten minutes; shaders of another engine are prepared first");
    }

    internal static void PlayFolderChecks(string root,string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("playFolder: " + what); };
        string title = Directory.CreateDirectory(Path.Combine(root,"title")).FullName, away = title + "-away";
        File.WriteAllText(Path.Combine(title,"MicrosoftGame.config"),"<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(Path.Combine(title,"title.exe"),"stand-in");
        bool quiet = NoWindowsNotice;
        var passes = new List<string>();
        EngineRunningProbe = () => false; EnginePidsProbe = () => new int[0]; NoWindowsNotice = true;
        try {
            var p = new Preferences { onboarded = true, language = "en", data = Path.Combine(root,"data"), cache = Path.Combine(root,"cache") };
            p.library.Add(new GameEntry { path = Path.Combine(title,"title.exe"), title = "Title", shaders = "ready" });
            var shell = new Shell(home,p,false) { view = new Size(1280,800), engineProblem = null, engineChecked = DateTime.UtcNow.AddHours(1) };
            shell.Go("details",p.library[0]); shell.Lay();
            Func<PlayFace> face = () => Below<PlaySplit>(shell.stage).Single().Face;
            Pump(() => false,400);
            need(face().Look == PlayLook.Flame,"the game is there: " + face().Look + ", " + face().Sub);
            Directory.Move(title,away);
            Pump(() => { shell.SayPlay(); return face().Look == PlayLook.Off; },8000);
            need(face().Sub == shell.T("playNoFolder") && face().Status == shell.T("playGameMissing"),"its drive is gone: " + face().Look + ", " + face().Sub);
            Directory.Move(away,title);
            Pump(() => face().Look == PlayLook.Flame,12000);
            need(face().Look == PlayLook.Flame,"its drive is back, and the page says so by itself: " + face().Look + ", " + face().Sub);

            Pump(() => LogicalTexts(shell.stage).Contains(shell.T("checkEngineFiles")),8000);
            need(LogicalTexts(shell.stage).Contains(shell.T("checkEngineFiles")),"This PC is read beside the window's thread, then shown");
            ShaderState one = null, two = null;
            shell.pageSays.Add(delegate { one = shell.ShadersOf(p.library[0]); two = shell.ShadersOf(p.library[0]); });
            shell.SayPlay();
            need(one != null && ReferenceEquals(one,two),"a pass works a game's shaders out once");
            need(!ReferenceEquals(shell.ShadersOf(p.library[0]),shell.ShadersOf(p.library[0])),"between two passes they are read anew");
            for (int i = 2; i < 7; i++) p.library.Add(new GameEntry { path = Path.Combine(title,"title" + i + ".exe"), title = "Title " + i, shaders = "needed" });
            foreach (string where in new[]{ "details", "library" }) {
                shell.page = where; shell.current = p.library[0]; shell.RenderPage(false); shell.RefreshRail(); shell.Lay();
                Pump(() => false,400);
                var watch = Stopwatch.StartNew();
                for (int i = 0; i < 200; i++) shell.SayPlay();
                passes.Add(where + " " + (watch.Elapsed.TotalMilliseconds / 200).ToString("0.00",System.Globalization.CultureInfo.InvariantCulture) + " ms");
            }
        } finally { EngineRunningProbe = null; EnginePidsProbe = null; NoWindowsNotice = quiet; }
        Console.WriteLine("playFolder: Play follows a game's drive that goes away and comes back; a pass over the page: " + String.Join(", ",passes));
    }

    internal static void PlayGateChecks(string home) {
        UiContext();
        bool still = Motion.Still;
        string needed = Environment.GetEnvironmentVariable(Precompile.NeededVariable);
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("playGate: " + what); };
        var shell = KitWindow(home,"en");
        try {
            shell.FrameShot("game-prepare",false); shell.Draw(); Settle();
            var play = Below<PlaySplit>(shell.stage).Single();
            play.Main.Focus(); Settle();
            foreach (string first in new[]{ "1", null }) {
                Environment.SetEnvironmentVariable(Precompile.NeededVariable,first);
                shell.ShowGate(shell.current); Settle();
                var ways = shell.TopLayer == null ? new List<Button>() : Below<Button>(shell.TopLayer.Face).Where(b => NameOf(b).Length > 0).ToList();
                string main = shell.T(first == null ? "prepareThenPlay" : "playNow"), other = shell.T(first == null ? "playNow" : "prepareThenPlay");
                need(ways.Select(NameOf).SequenceEqual(new[]{ shell.T("cancel"),other,main }) && ways.Single(b => b.Style == shell.S("Primary")) == ways[2],"its three ways out: " + String.Join(" / ",ways.Select(NameOf)));
                if (first != null) shell.CloseTop();
            }
            PressKey(shell,Key.Escape);
            need(shell.TopLayer == null && shell.pageHeld == 0,"Escape leaves it");
            need(play.Main.IsKeyboardFocused,"and the focus is back on Play");
            shell.ShowGate(shell.current); Settle();
            Below<Button>(shell.TopLayer.Face).First(b => NameOf(b) == shell.T("prepareThenPlay")).RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent)); Settle();
            need(shell.TopLayer == null,"a choice closes it");
        } finally { shell.Close(); Motion.Still = still; Environment.SetEnvironmentVariable(Precompile.NeededVariable,needed); }
        Console.WriteLine("playGate: three ways out, the main one with and without the useful ones first, Escape cancels, the focus goes back to Play");
    }

    internal static void PlayQuestionChecks(string root,string home) {
        UiContext();
        bool still = Motion.Still, quiet = NoWindowsNotice;
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("playUpdate: " + what); };
        string title = Directory.CreateDirectory(Path.Combine(root,"title")).FullName, path = Path.Combine(title,"title.exe");
        File.WriteAllText(Path.Combine(title,"MicrosoftGame.config"),"<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(path,"stand-in");
        int starts = 0;
        LaunchProbe = start => starts++; EngineRunningProbe = () => false; EnginePidsProbe = () => new int[0]; NoWindowsNotice = true;
        try {
            var p = new Preferences { onboarded = true, language = "en", data = Path.Combine(root,"data"), cache = Path.Combine(root,"cache") };
            var shell = new Shell(home,p,false) { commitAccepted = true, view = PageSizes[0] };
            var g = shell.AddGame(path); g.shaders = "ready"; g.preload = false;
            shell.Go("details",g);
            Action ask = delegate {
                shell.AskTake(g,false,null,"Another profile");
                need(shell.overlay.Children.Count == 1,"asked");
                shell.Lay();
            };
            ask(); shell.CloseTop(); Pump(() => starts > 0,1500);
            need(starts == 0 && shell.overlay.Children.Count == 0,"Escape starts nothing");
            ask(); Below<Button>(shell.TopLayer.Face).First(b => b != shell.TopLayer.Enter()).RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent)); Pump(() => starts > 0,8000);
            need(starts == 1 && shell.overlay.Children.Count == 0,"the second button starts the game, once");
            MissingFilesAsked(root,home,title,() => starts,need);
        } finally { LaunchProbe = null; CommitRowProbe = null; EngineRunningProbe = null; EnginePidsProbe = null; NoWindowsNotice = quiet; Motion.Still = still; }
        Console.WriteLine("playUpdate: Escape on the question asked at Play starts nothing; game files missing are named at Play, which goes on if asked; another version starts at once");
    }
    static void MissingFilesAsked(string root,string home,string title,Func<int> starts,Action<bool,string> need) {
        CommitRowProbe = () => null;
        Action<Action<Shell,GameEntry>> game = act => {
            var p = new Preferences { onboarded = true, language = "en", data = Path.Combine(root,"data"), cache = Path.Combine(root,"cache") };
            var shell = new Shell(home,p,false) { view = PageSizes[0] };
            var g = shell.AddGame(Path.Combine(title,"title.exe")); g.shaders = "ready"; g.preload = false;
            shell.Go("details",g);
            act(shell,g);
        };
        Action<Shell,GameEntry,string> plays = (shell,g,what) => {
            int before = starts();
            shell.Launch(g); Pump(() => starts() > before,8000);
            need(starts() == before + 1 && shell.overlay.Children.Count == 0,what);
        };
        Action<Shell,GameEntry,string> asked = (shell,g,missing) => {
            int before = starts();
            shell.Launch(g); shell.Lay();
            var said = LogicalTexts(shell.overlay);
            need(starts() == before && shell.overlay.Children.Count == 1 && said.Contains(shell.T("checkGameFiles")) && said.Any(t => t != null && t.Contains(missing)) && said.Contains(shell.T("adviceGameFiles")),
                missing + ": named before the start, with what to do: " + String.Join(" | ",said));
            var ways = Below<Button>(shell.TopLayer.Face).Select(NameOf).Where(n => n.Length > 0).ToList();
            need(ways.SequenceEqual(new[]{ shell.T("cancel"),shell.T("playAnyway"),shell.T("diagOpenLocation") }),"its three ways out: " + String.Join(" / ",ways));
        };
        game((shell,g) => {
            asked(shell,g,GameFolder.Needed[0]);
            int before = starts();
            shell.CloseTop(); Pump(() => starts() > before,400);
            need(starts() == before && shell.overlay.Children.Count == 0,"Escape on the missing files starts nothing");
        });
        foreach (string name in GameFolder.Needed) File.WriteAllText(Path.Combine(title,name),"stand-in");
        game((shell,g) => {
            asked(shell,g,GameFolder.Ttpf);
            int before = starts();
            Below<Button>(shell.TopLayer.Face).Single(b => NameOf(b) == shell.T("playAnyway")).RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent)); Pump(() => starts() > before,8000);
            need(starts() == before + 1 && shell.overlay.Children.Count == 0,"Play anyway starts the game, once");
            plays(shell,g,"and it is not asked again");
        });
        string data = Path.Combine(title,GameFolder.Ttpf);
        Directory.CreateDirectory(Path.GetDirectoryName(data));
        foreach (long length in new[]{ GameFolder.TtpfBytes + 1, GameFolder.TtpfBytes }) {
            using (var file = File.Create(data)) file.SetLength(length);
            game((shell,g) => plays(shell,g,"nothing asked with the file there, " + length + " bytes"));
        }
    }
}
}
