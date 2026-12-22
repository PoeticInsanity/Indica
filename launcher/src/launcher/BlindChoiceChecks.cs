// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace Coroq {
internal sealed partial class Shell {
    static readonly string[] BlindWords = { "blindOpen", "blindTitle", "blindAsk", "blindLeft", "blindRight", "blindNone", "blindLeftPicture", "blindRightPicture",
        "blindChose", "blindChosen", "blindFigures", "blindStill", "blindAnother", "blindPictureSaid" };

    internal static void BlindChoiceChecks(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("blindChoice: " + what); };
        var a = BlindFixture(root,"20261209-120000","quality",38.2,27.4,"0.3.1-test.32",false);
        var b = BlindFixture(root,"20261210-120000","performance",41.6,29.9,"0.3.1-test.33",true);
        List<BenchCaptures.Shot> shotsA = BenchCaptures.Read(a.Folder), shotsB = BenchCaptures.Read(b.Folder);
        need(shotsA.Count == 5 && shotsB.Count == 5,"the fixtures' captures (" + shotsA.Count + ", " + shotsB.Count + ")");
        var places = BlindChoice.Places(a,shotsA,b,shotsB);
        need(BlindChoice.Comparable(a,b) && places.Count == 2 && places[0].Zone == 1 && places[0].Point == 1 && places[1].Zone == 2 && places[1].Point == 3,
            "the places both runs captured alike: " + String.Join(", ",places.Select(p => p.Zone + "/" + p.Point)));
        need(places.All(p => BlindFrom(p.A,a) && BlindFrom(p.B,b)),"each place's A from the first run, B from the second");
        need(BlindChoice.Places(a,shotsA,b,new List<BenchCaptures.Shot>()).Count == 0 && BlindChoice.Places(a,shotsA,b,null).Count == 0,"no captures on a side: none");
        Func<Action<BenchRecord>,BenchRecord> butB = change => { var copy = BlindCopy(b); change(copy); return copy; };
        var wider = butB(r => r.Settings["resolution"] = "3840x2160");
        need(!BlindChoice.Comparable(a,wider) && BlindChoice.Places(a,shotsA,wider,shotsB).Count == 0,"another output size: refused");
        var unknownA = BlindCopy(a); unknownA.Settings.Remove("resolution");
        need(!BlindChoice.Comparable(unknownA,butB(r => r.Settings.Remove("resolution"))),"the output size unknown: refused");
        need(!BlindChoice.Comparable(a,butB(r => r.Route = "virage-camera-1")),"another route: refused");
        need(BlindChoice.Comparable(a,butB(r => r.Route = Benchmark.BuiltinRoute)),"the built-in route named or not: the same");
        need(!BlindChoice.Comparable(a,butB(r => { r.Status = "failed"; r.Fps = null; })),"an incomplete run: refused");
        need(!BlindChoice.Comparable(a,a) && !BlindChoice.Comparable(a,BlindCopy(a)) && !BlindChoice.Comparable(a,null),"the same run twice: refused");

        foreach (int forced in new[]{ 0, 1 })
            foreach (var place in places) {
                var round = BlindChoice.Draw(a,b,place,new BlindDrawStandIn(forced));
                BenchRecord left = forced == 0 ? a : b, right = forced == 0 ? b : a;
                string where = "draw " + forced + " at " + place.Zone + "/" + place.Point;
                need(round.AOnLeft == (forced == 0) && round.LeftRun == left && round.RightRun == right && round.Place == place,where + ": the sides");
                need(BlindFrom(round.LeftShot,left) && BlindFrom(round.RightShot,right),where + ": each picture its side's run");
                need(round.Chosen(BlindChoice.Vote.Left) == left && round.Chosen(BlindChoice.Vote.Right) == right && round.Chosen(BlindChoice.Vote.None) == null,
                    where + ": the vote gives back the run on its side, no preference none");
            }
        var drawn = new HashSet<bool>();
        for (int seed = 0; seed < 64; seed++) {
            var one = BlindChoice.Draw(a,b,places[1],new Random(seed));
            need(one.AOnLeft == BlindChoice.Draw(a,b,places[1],new Random(seed)).AOnLeft,"seed " + seed + ": drawn again alike");
            need(BlindFrom(one.LeftShot,one.Chosen(BlindChoice.Vote.Left)) && BlindFrom(one.RightShot,one.Chosen(BlindChoice.Vote.Right)),"seed " + seed + ": each picture its side's run");
            drawn.Add(one.AOnLeft);
        }
        need(drawn.Count == 2,"64 seeds: both orders drawn");
        ArgumentNullException without = null;
        try { BlindChoice.Draw(a,b,places[0],null); } catch (ArgumentNullException e) { without = e; }
        need(without != null,"no draw without a Random");
        need(BlindKey(Key.Left,ModifierKeys.None) == BlindChoice.Vote.Left && BlindKey(Key.Right,ModifierKeys.None) == BlindChoice.Vote.Right
            && BlindKey(Key.Down,ModifierKeys.None) == BlindChoice.Vote.None && BlindKey(Key.Up,ModifierKeys.None) == null && BlindKey(Key.Enter,ModifierKeys.None) == null
            && BlindKey(Key.Left,ModifierKeys.Alt) == null && BlindKey(Key.Right,ModifierKeys.Control) == null,"the keys: ← → ↓, none with a modifier");
        Console.WriteLine("blindChoice: places of one route and one output size, both captured alike; both orders drawn, each vote gives back the run on its side; no preference; the keys");
    }

    static Shell PerfShell(string home,string code,params BenchRecord[] runs) {
        var shell = ShellIn(home,new Preferences { onboarded = true, language = code });
        shell.page = "details"; shell.detailsTab = "performance";
        shell.perfGame = new GameEntry { title = "Stand-in" }; shell.perfRuns = runs.OrderByDescending(r => r.At).ToList();
        shell.perfHost = new Decorator(); shell.perfBar = new Grid(); shell.perfWide = true;
        shell.perfAt = new PerfPlace("runs");
        return shell;
    }
    internal static void BlindChoiceWindowChecks(string root,string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("blindChoice (window): " + what); };
        var a = BlindFixture(root,"20261209-120000","quality",38.2,27.4,"0.3.1-test.32",false);
        var b = BlindFixture(root,"20261210-120000","performance",41.6,29.9,"0.3.1-test.33",true);
        var places = BlindChoice.Places(a,BenchCaptures.Read(a.Folder),b,BenchCaptures.Read(b.Folder));
        need(places.Count == 2,"two places (" + places.Count + ")");
        var click = new RoutedEventArgs(ButtonBase.ClickEvent);
        var source = new BlindKeySource();
        var english = new Locale("en","en");
        int votes = BlindVotes.Between(a,b).All, before = votes;
        foreach (string code in Locale.Codes) {
            var shell = PerfShell(home,code,a,b);
            Func<FrameworkElement> page = () => (FrameworkElement)shell.perfHost.Child;
            Action<Key> press = key => page().RaiseEvent(new KeyEventArgs(Keyboard.PrimaryDevice,source,0,key) { RoutedEvent = Keyboard.PreviewKeyDownEvent });
            Func<BenchRecord,List<string>> naming = r => {
                var words = new List<string> { shell.SetupWords(r), shell.ModeName("dlss",r.Setting("upscaler_mode")), r.Version, shell.Rate(r.Fps), shell.Rate(r.Low1), shell.When(r.At), r.Folder, ".jpg" };
                words.AddRange(BenchCaptures.Read(r.Folder).Select(s => s.Name));
                return words;
            };
            Action<string> neutral = where => {
                var t = shell.blindTry;
                where = code + " " + where;
                need(shell.perfAt.View == "blind" && t != null && t.Vote == null && t.Title.Text == shell.T("blindAsk"),where + ": the question, no vote yet");
                var said = BlindSaid(page());
                foreach (var r in new[]{ a, b })
                    foreach (string word in naming(r)) need(!said.Any(s => s.Contains(word)),where + ": « " + word + " » before the vote");
                need(LogicalAll<FrameworkElement>(page()).All(e => e.ToolTip == null || object.Equals(e.ToolTip,shell.T("back"))),where + ": a tooltip before the vote");
                need(AutomationProperties.GetName(t.Pictures[0]) == shell.T("blindLeftPicture") && AutomationProperties.GetName(t.Pictures[1]) == shell.T("blindRightPicture"),
                    where + ": the pictures' names (" + AutomationProperties.GetName(t.Pictures[0]) + ", " + AutomationProperties.GetName(t.Pictures[1]) + ")");
                need(new[]{ t.Left, t.None, t.Right }.All(x => x.IsEnabled && x.Focusable && x.IsTabStop),where + ": the votes reachable by Tab");
            };
            Action<BlindChoice.Vote,string> revealed = (vote,where) => {
                var t = shell.blindTry;
                where = code + " " + where;
                var chosen = t.Round.Chosen(vote);
                need(t.Vote == vote && !LogicalAll<Button>(page()).Any(x => x == t.Left || x == t.None || x == t.Right),where + ": the vote taken, its buttons gone");
                string summary = AutomationProperties.GetName(t.Title);
                for (int i = 0; i < 2; i++) {
                    var r = i == 0 ? t.Round.LeftRun : t.Round.RightRun;
                    string name = AutomationProperties.GetName(t.Pictures[i]);
                    foreach (string part in new[]{ shell.T(i == 0 ? "blindLeftPicture" : "blindRightPicture"), shell.SetupWords(r), shell.Rate(r.Fps), shell.Rate(r.Low1) })
                        need(name.Contains(part) && summary.Contains(part),where + ": « " + part + " » in the names (" + name + " | " + summary + ")");
                }
                var marks = LogicalAll<TextBlock>(page()).Where(x => x.Text == shell.T("blindChosen")).ToList();
                need(marks.Count == (chosen == null ? 0 : 1),where + ": « " + shell.T("blindChosen") + " » " + marks.Count + " times");
                if (chosen != null) {
                    var side = (FrameworkElement)marks[0];
                    while (!(side.Parent is Grid)) side = (FrameworkElement)side.Parent;
                    need(Grid.GetColumn(side) == (chosen == t.Round.LeftRun ? 0 : 1) && LogicalTexts(side).Any(x => x.Contains(shell.SetupWords(chosen))),where + ": on the side chosen");
                }
                string expected = vote == BlindChoice.Vote.None ? shell.T("blindNone") : shell.T("blindChose",chosen == a ? "A" : "B");
                need(t.Title.Text == expected && summary.StartsWith(expected,StringComparison.Ordinal) && summary.EndsWith(shell.T("blindStill"),StringComparison.Ordinal),where + ": what was chosen (" + t.Title.Text + ")");
                var tally = BlindVotes.Between(a,b);
                need(tally.All == ++votes && LogicalTexts(page()).Contains(shell.TallyWords(a,b)),where + ": the votes of the two runs so far (" + tally.All + ", expected " + votes + ")");
            };
            shell.PerfGo("compare",a.Folder,b.Folder);
            Func<Button> open = () => LogicalAll<Button>(page()).FirstOrDefault(x => AutomationProperties.GetName(x) == shell.T("blindOpen"));
            PumpUntil(() => open() != null,10000,code + ": « " + shell.T("blindOpen") + " » in the comparison");
            open().RaiseEvent(click);
            neutral("opened");
            need(shell.PerfEscape() && shell.perfAt.View == "compare" && shell.blindTry == null,code + ": Escape gives the comparison back");
            foreach (int forced in new[]{ 0, 1 }) {
                string where = "draw " + forced;
                var t = new BlindTry { A = a, B = b, Route = Benchmark.Builtin, Places = places, Random = new BlindDrawStandIn(forced) };
                t.Next(0);
                shell.blindTry = t; shell.PerfGo("blind",a.Folder,b.Folder);
                need(shell.blindTry == t,code + " " + where + ": the draw kept");
                neutral(where);
                press(Key.Right);
                need(t.Round.RightRun == (forced == 0 ? b : a) && BlindFrom(t.Round.RightShot,t.Round.RightRun),code + " " + where + ": → is the run on the right");
                revealed(BlindChoice.Vote.Right,where);
                press(Key.Left);
                need(t.Vote == BlindChoice.Vote.Right && BlindVotes.Between(a,b).All == votes,code + " " + where + ": a key after the vote changes nothing");
                need(t.Another != null && LogicalAll<Button>(page()).Contains(t.Another),code + " " + where + ": « " + shell.T("blindAnother") + " » after the vote");
                t.Another.RaiseEvent(click);
                need(t.At == 1 && t.Round.Place == places[1],code + " " + where + ": the next place");
                neutral(where + ", another capture");
                press(Key.Down);
                revealed(BlindChoice.Vote.None,where + ", no preference");
                need(t.Another == null,code + " " + where + ": nothing after the last capture");
                shell.PerfBack();
            }
            var mouse = new BlindTry { A = a, B = b, Route = Benchmark.Builtin, Places = places, Random = new BlindDrawStandIn(1) };
            mouse.Next(0);
            shell.blindTry = mouse; shell.PerfGo("blind",a.Folder,b.Folder);
            mouse.Left.RaiseEvent(click);
            need(mouse.Round.LeftRun == b,code + ": the second run drawn on the left");
            revealed(BlindChoice.Vote.Left,"the left button");
            foreach (string key in BlindWords) {
                string value;
                need(shell.locale.Strings.TryGetValue(key,out value) && value.Trim().Length > 0
                    && (code == "en" || key == "blindPictureSaid" || value != english.Strings[key]) && value.IndexOf('!') < 0 && !value.Any(ch => Char.IsControl(ch) && ch != '\n'),
                    code + ": " + key);
            }
            need(shell.T("blindFigures","38.2","27.4").Contains("38.2") && shell.T("blindFigures","38.2","27.4").Contains("27.4")
                && shell.T("blindChose","B").Contains("B")
                && new[]{ "x1", "y2", "z3" }.All(w => shell.T("blindPictureSaid","x1","y2","z3").Contains(w)),code + ": the words' values");
        }
        var kept = BlindVotes.Between(b,a); var other = BlindVotes.Between(a,b);
        need(kept.A == other.B && kept.B == other.A && kept.None == other.None,"the same votes read from the other run");
        Console.WriteLine("blindChoice (window): in " + Locale.Codes.Length + " languages, nothing names a run before the vote; " + (votes - before)
            + " votes by the keyboard and the mouse, each revealing the run on its side and kept with both runs; another capture neutral again; no preference");
    }

    internal static void BlindWideChecks(string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("blindWide: " + what); };
        UiContext();
        bool still = Motion.Still;
        Motion.Still = true;
        try {
            foreach (string code in new[]{ "fr", "de" }) {
                var shell = new Shell(home,new Preferences { onboarded = true, language = code },true);
                double last = 0;
                foreach (var size in new[]{ new Size(960,620), new Size(1280,720), new Size(1920,1080), new Size(2560,1440), new Size(3440,1440) }) {
                    shell.view = size;
                    shell.PerfSet("perf-blind");
                    shell.Draw();
                    Func<string,Rect[]> drawn = where => {
                        shell.root.Measure(size); shell.root.Arrange(new Rect(size)); shell.root.UpdateLayout();
                        where = code + " " + size.Width + "x" + size.Height + " " + where;
                        var t = shell.blindTry;
                        Func<FrameworkElement,Rect> bounds = e => e.TransformToAncestor(shell.root).TransformBounds(new Rect(e.RenderSize));
                        var window = new Rect(size);
                        var frames = t.Frames.Select(f => bounds(f)).ToArray();
                        need(Math.Abs(frames[0].Width - frames[1].Width) <= 1 && Math.Abs(frames[0].Height - frames[1].Height) <= 1 && Math.Abs(frames[0].Top - frames[1].Top) <= 0.5 && frames[0].Right < frames[1].Left,
                            where + ": two pictures of one size, level: " + frames[0] + ", " + frames[1]);
                        foreach (var frame in frames) need(window.Contains(frame) && Math.Abs(frame.Height - frame.Width * 9 / 16) <= 1.1,where + ": a picture cut or stretched: " + frame);
                        for (int i = 0; i < 2; i++) {
                            var picture = t.Pictures[i].Source as BitmapSource;
                            need(picture != null && picture.IsFrozen && t.Pictures[i].Stretch == Stretch.Uniform,where + ": picture " + i + " not decoded");
                        }
                        foreach (var button in t.Vote.HasValue ? new[]{ t.Another } : new[]{ t.Left, t.None, t.Right }) {
                            var box = bounds(button);
                            need(button.IsEnabled && button.IsTabStop && box.Width > 0 && box.Height > 0 && window.Contains(box) && frames.All(f => !f.IntersectsWith(box)),where + ": a button out of reach: " + box);
                        }
                        return frames;
                    };
                    var ask = drawn("ask");
                    shell.BlindVote(shell.blindTry,BlindChoice.Vote.Right);
                    var reveal = drawn("reveal");
                    need(Math.Abs(ask[0].Top - reveal[0].Top) <= 0.5 && Math.Abs(ask[0].Width - reveal[0].Width) <= 0.5,code + " " + size + ": the pictures move at the vote: " + ask[0] + ", " + reveal[0]);
                    need(ask[0].Width > last,code + " " + size + ": the pictures do not grow with the window (" + ask[0].Width + " after " + last + ")");
                    if (size.Width < 3440) last = ask[0].Width; else last = 0;
                    Console.WriteLine(String.Format(CultureInfo.InvariantCulture,"blindWide {0} {1}x{2}: pictures {3:0}x{4:0}",code,size.Width,size.Height,ask[0].Width,ask[0].Height));
                }
            }
        } finally { Motion.Still = still; }
    }

    static bool BlindFrom(BenchCaptures.Shot shot,BenchRecord run) {
        if (shot == null || run == null) return false;
        string folder = Path.GetFullPath(Path.Combine(run.Folder,BenchCaptures.FolderName)) + Path.DirectorySeparatorChar;
        return Path.GetFullPath(shot.FilePath).StartsWith(folder,StringComparison.OrdinalIgnoreCase);
    }

    static BenchRecord BlindFixture(string root,string name,string mode,double fps,double low,string version,bool second) {
        string run = Path.Combine(root,"blind-runs",name), shots = Path.Combine(run,BenchCaptures.FolderName);
        Directory.CreateDirectory(shots);
        var files = second ? new[]{ "zone1-12h-q1.jpg", "zone2-22h-q3.jpg", "zone4-12h-q1.jpg", "zone5-13h-q1.jpg", "zone6-12h-q2.jpg" }
            : new[]{ "zone1-12h-q1.jpg", "zone2-22h-q3.jpg", "zone3-12h-q1.jpg", "zone4-12h-q1.jpg", "zone5-12h-q1.jpg" };
        var entries = new List<string>();
        for (int i = 0; i < files.Length; i++) {
            File.WriteAllBytes(Path.Combine(shots,files[i]),BenchCapturesChecks.Jpeg(640,360,i + (second ? 10 : 1)));
            bool larger = second && files[i].StartsWith("zone4-",StringComparison.Ordinal);
            entries.Add("{\"file\":\"" + files[i] + "\",\"width\":" + (larger ? "1920" : "1280") + ",\"height\":" + (larger ? "1080" : "720") + "}");
        }
        File.WriteAllText(Path.Combine(shots,BenchCaptures.ManifestFile),"{\"format\":\"" + BenchCaptures.Format + "\",\"version\":"
            + BenchCaptures.Version.ToString(CultureInfo.InvariantCulture) + ",\"shots\":[" + String.Join(",",entries) + "]}");
        var at = DateTime.ParseExact(name,"yyyyMMdd-HHmmss",CultureInfo.InvariantCulture,DateTimeStyles.AssumeUniversal | DateTimeStyles.AdjustToUniversal);
        return new BenchRecord { Folder = run, Status = "complete", Fps = fps, Low1 = low, Launcher = version, At = at, Warm = true,
            Settings = new Dictionary<string,object> { {"launcher",version}, {"console","series-x"}, {"resolution","2560x1440"}, {"upscaler","dlss"}, {"upscaler_mode",mode},
                {"frame_generation","off"}, {"ray_tracing","console"}, {"gpu","NVIDIA GeForce RTX 4070"} } };
    }
    static BenchRecord BlindCopy(BenchRecord r) {
        return new BenchRecord { Folder = r.Folder, Status = r.Status, Fps = r.Fps, Low1 = r.Low1, Launcher = r.Launcher, At = r.At, Warm = r.Warm, Route = r.Route,
            Settings = new Dictionary<string,object>(r.Settings) };
    }
    static List<string> BlindSaid(DependencyObject node) {
        var said = new List<string>();
        foreach (var e in LogicalAll<FrameworkElement>(node)) {
            var text = e as TextBlock;
            if (text != null) said.Add(text.Text);
            var content = e as ContentControl;
            if (content != null && content.Content is string) said.Add((string)content.Content);
            if (e.ToolTip != null) said.Add(Convert.ToString(e.ToolTip,CultureInfo.InvariantCulture));
            said.Add(AutomationProperties.GetName(e)); said.Add(AutomationProperties.GetHelpText(e)); said.Add(AutomationProperties.GetItemStatus(e));
        }
        return said.Where(s => !String.IsNullOrEmpty(s)).ToList();
    }
    sealed class BlindDrawStandIn : Random {
        readonly int value;
        internal BlindDrawStandIn(int value) { this.value = value; }
        public override int Next(int maxValue) { return Math.Min(value,maxValue - 1); }
        protected override double Sample() { return value == 0 ? 0.25 : 0.75; }
    }
    sealed class BlindKeySource : PresentationSource {
        Visual root;
        public override Visual RootVisual { get { return root; } set { root = value; } }
        public override bool IsDisposed { get { return false; } }
        protected override CompositionTarget GetCompositionTargetCore() { return null; }
    }
}
}
