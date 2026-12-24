// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Globalization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    internal static Action<ProcessStartInfo> LaunchProbe;
    internal static Func<HardwareCheck> CommitRowProbe;
    internal static Func<bool> EngineRunningProbe;
    internal static Action<string> CopyProbe, OpenProbe;

    static HashSet<Task> checkWrites;
    internal static void JoinCheckWrites(Action check) {
        var tasks = new HashSet<Task>();
        checkWrites = tasks;
        try { check(); }
        finally {
            try {
                while (true) {
                    Task[] batch;
                    lock (tasks) {
                        if (tasks.Count == 0) break;
                        batch = tasks.ToArray(); tasks.Clear();
                    }
                    Task.WhenAll(batch).GetAwaiter().GetResult();
                }
            } finally { checkWrites = null; }
        }
    }

    static void UiContext() {
        if (!(System.Threading.SynchronizationContext.Current is System.Windows.Threading.DispatcherSynchronizationContext))
            System.Threading.SynchronizationContext.SetSynchronizationContext(
                new System.Windows.Threading.DispatcherSynchronizationContext(System.Windows.Threading.Dispatcher.CurrentDispatcher));
    }
    static void Require(bool ok,string detail) { if (!ok) throw new InvalidOperationException(detail); }
    static void PumpUntil(Func<bool> done,int ms,string what) {
        var until = DateTime.UtcNow.AddMilliseconds(ms);
        while (!done()) {
            if (DateTime.UtcNow > until) throw new TimeoutException(what);
            var frame = new System.Windows.Threading.DispatcherFrame();
            System.Windows.Threading.Dispatcher.CurrentDispatcher.BeginInvoke(System.Windows.Threading.DispatcherPriority.Background,new Action(delegate { frame.Continue = false; }));
            System.Windows.Threading.Dispatcher.PushFrame(frame);
            if (!done()) System.Threading.Thread.Sleep(15);
        }
    }
    static Shell ShellIn(string home,Preferences p) {
        try { File.Delete(GraphicsSettings.PathIn(home)); } catch (IOException) {} catch (UnauthorizedAccessException) {}
        var shell = new Shell(home,p,false);
        if (shell.locale.Code != p.language) throw new InvalidOperationException("the window check runs in " + shell.locale.Code + ", not " + p.language);
        return shell;
    }
    internal static void DialogFitChecks(string home) {
        UiContext();
        Motion.Still = true;
        var problems = new List<string>();
        var sizes = new[]{ new Size(1280,600), new Size(1366,720), new Size(1536,826), WideSize };
        int seen = 0;
        foreach (string lang in new[]{"en","fr","de","ru"})
            foreach (var size in sizes)
                foreach (string kind in new[]{"stop","stop's report","problem"}) {
                    var p = new Preferences { onboarded = true, language = lang };
                    var shell = new Shell(home,p,true);
                    Demo.Fill(p);
                    shell.current = p.library[0]; shell.view = size; shell.Draw();
                    Action lay = delegate { for (int pass = 0; pass < 2; pass++) { shell.root.Measure(size); shell.root.Arrange(new Rect(size)); shell.root.UpdateLayout(); } };
                    lay();
                    var stopped = new Crash { Game = p.library[0], Code = 1, EngineCode = 4, Cause = "device-removed",
                        Summary = "device removed: the graphics card stopped answering (DXGI_ERROR_DEVICE_HUNG)", Engine = "Indica 0.1.0 f962b38e",
                        ReportPath = @"%APPDATA%\Indica\crash-20261128-101500.txt", Duration = TimeSpan.FromMinutes(42), Detail = Demo.LogTail.Last() };
                    if (kind == "stop") shell.ShowReport(stopped);
                    else if (kind == "problem") shell.ShowReport(null,true);
                    else shell.ReportStop(stopped);
                    lay();
                    string where = lang + " " + size.Width + "x" + size.Height + " " + kind;
                    var shade = shell.overlay.Children.OfType<Grid>().LastOrDefault();
                    if (shade == null) { problems.Add(where + ": not shown"); continue; }
                    foreach (string key in new[]{kind == "stop" ? "reportIssue" : "saveReport","close"}) {
                        var label = Below<TextBlock>(shade).FirstOrDefault(t => t.Text == shell.T(key) && t.ActualWidth > 0);
                        if (label == null) { problems.Add(where + ": no " + key); continue; }
                        var at = label.TransformToAncestor(shell.root).TransformBounds(new Rect(label.RenderSize));
                        if (at.Top < -0.5 || at.Bottom > size.Height + 0.5) problems.Add(where + ": " + key + " at " + Math.Round(at.Top) + ".." + Math.Round(at.Bottom) + " of " + size.Height);
                        seen++;
                    }
                }
        {
            var shell = new Shell(home,new Preferences { onboarded = true, language = "en" },true);
            var card = new Grid(); var face = new Plate(); var content = new StackPanel(); var text = new StackPanel(); var actions = new WrapPanel();
            text.Children.Add(actions); content.Children.Add(text); face.Child = content; card.Children.Add(face);
            try {
                shell.FitDialog(card,face,content,actions);
                var dock = face.Child as DockPanel;
                if (dock == null || actions.Parent != dock || text.Children.Contains(actions) || DockPanel.GetDock(actions) != Dock.Bottom) problems.Add("actions in a panel of the content: not at the card's foot");
            } catch (InvalidOperationException e) { problems.Add("actions in a panel of the content: " + e.Message); }
        }
        if (problems.Count > 0) throw new InvalidOperationException("dialogFit: " + problems.Count + " problem(s): " + String.Join(" | ",problems.Take(10)));
        Console.WriteLine("dialogFit: the main action and Close in sight in " + seen / 2 + " dialogs, " + sizes.Length + " window sizes, 4 languages");
    }
    internal static void DialogScrollChecks(string home) {
        UiContext();
        Motion.Still = true;
        var problems = new List<string>();
        int cards = 0, controls = 0;
        foreach (string lang in new[]{"en","fr","de","ru"})
            foreach (var size in new[]{ new Size(1280,560), new Size(1366,540), new Size(1280,520) }) {
                var p = new Preferences { onboarded = true, language = lang };
                var shell = new Shell(home,p,true);
                Demo.Fill(p);
                shell.current = p.library[0]; shell.view = size; shell.Draw();
                Action lay = delegate { for (int pass = 0; pass < 2; pass++) { shell.root.Measure(size); shell.root.Arrange(new Rect(size)); shell.root.UpdateLayout(); } };
                lay();
                shell.AskBenchmark(p.library[0]);
                lay();
                string where = lang + " " + size.Width + "x" + size.Height;
                var shade = shell.overlay.Children.OfType<Grid>().LastOrDefault();
                var scroll = shade == null ? null : Below<ScrollViewer>(shade).FirstOrDefault(s => s.ScrollableHeight > 0);
                if (scroll == null) { problems.Add(where + ": the card does not scroll"); continue; }
                var bar = scroll.Template.FindName("PART_VerticalScrollBar",scroll) as System.Windows.Controls.Primitives.ScrollBar;
                if (bar == null || !VisibleInLayout(bar) || bar.ActualWidth <= 0) { problems.Add(where + ": no bar shown"); continue; }
                var barAt = bar.TransformToAncestor(shell.root).TransformBounds(new Rect(bar.RenderSize));
                var viewAt = scroll.TransformToAncestor(shell.root).TransformBounds(new Rect(scroll.RenderSize));
                var content = scroll.Content as DependencyObject;
                if (content == null) { problems.Add(where + ": no content"); continue; }
                cards++;
                int inSight = 0;
                foreach (var c in Below<Control>(content).Where(c => VisibleInLayout(c) && c.ActualWidth > 0 && c.ActualHeight > 0)) {
                    var at = c.TransformToAncestor(shell.root).TransformBounds(new Rect(c.RenderSize));
                    if (at.Bottom <= viewAt.Top || at.Top >= viewAt.Bottom) continue;
                    controls++; inSight++;
                    if (at.Right > barAt.Left + 0.5 && at.Left < barAt.Right - 0.5)
                        problems.Add(where + ": " + c.GetType().Name + " " + (System.Windows.Automation.AutomationProperties.GetName(c) ?? "") + " at " + Math.Round(at.Left) + ".." + Math.Round(at.Right)
                            + " under the bar at " + Math.Round(barAt.Left) + ".." + Math.Round(barAt.Right));
                }
                if (inSight == 0) problems.Add(where + ": no control in sight");
            }
        if (problems.Count > 0) throw new InvalidOperationException("dialogScroll: " + problems.Count + " problem(s): " + String.Join(" | ",problems.Take(10)));
        Console.WriteLine("dialogScroll: the benchmark sheet scrolls in " + cards + " windows, its bar beside " + controls + " controls in sight, none under it");
    }
    internal static List<string> BenchNoteTexts(string home,List<BenchRecord> runs,BenchRecord a,BenchRecord b,BenchEnv env,string noteFolder) {
        UiContext();
        Motion.Still = true;
        var shell = PerfShell(home,"en",runs.ToArray());
        shell.PerfDraw();
        Func<object,IEnumerable<string>> said = node => LogicalAll<TextBlock>(node).Select(PerfTextOf);
        var texts = said(shell.perfHost.Child).ToList();
        texts.AddRange(said(shell.ComparedTable(a,b,new BenchPacing[2])));
        var body = new StackPanel();
        shell.RunMeasure(body,b,new RunDetail { Result = new Benchmark.Result { Environment = env } });
        shell.RunNoteBox(body,noteFolder);
        texts.AddRange(said(body)); texts.AddRange(LogicalAll<TextBox>(body).Select(f => f.Text));
        return texts;
    }
    internal static void BenchShotsWindow(string home,string run,string bare,BenchRecord a,BenchRecord b) {
        UiContext();
        Motion.Still = true;
        var shell = PerfShell(home,"en",a,b);
        var en = shell.locale;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("benchShots (window): " + what); };
        var click = new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent);
        var body = new StackPanel();
        shell.RunShots(body,new BenchRecord { Folder = bare },Benchmark.Builtin);
        need(body.Children.Count == 0,"nothing without captures");
        shell.RunShots(body,new BenchRecord { Folder = run },Benchmark.Builtin);
        var shown = LogicalTexts(body).ToList();
        Func<int,int,string> under = (zone,hour) => shell.ZoneName(Benchmark.Builtin,zone) + ", " + shell.ShotHour(hour);
        need(shown.SequenceEqual(new[]{ en.T("benchShots"), under(1,12), under(1,22), under(2,12) }),"a tile a capture, its zone and hour under it: " + String.Join(" | ",shown));
        var tiles = LogicalAll<Button>(body).ToList();
        need(tiles.Count == 3 && LogicalAll<Image>(body).Count() == 3 && tiles.Select(t => NameOf(t)).Distinct().Count() == 3,"three tiles, each its own name (" + tiles.Count + ")");
        tiles[0].RaiseEvent(click);
        need(shell.TopLayer != null && LogicalTexts(shell.TopLayer.Face).Contains(NameOf(tiles[0])),"one large: " + (shell.TopLayer == null ? "none" : String.Join(" | ",LogicalTexts(shell.TopLayer.Face))));
        string opened = null; var probe = OpenProbe;
        OpenProbe = url => opened = url;
        try { LogicalAll<Button>(shell.TopLayer.Face).First(x => NameOf(x) == en.T("benchShotOpen")).RaiseEvent(click); } finally { OpenProbe = probe; }
        need(opened != null && Path.GetFileName(opened) == "zone1-12h-q1.jpg" && File.Exists(opened),"« " + en.T("benchShotOpen") + " »: " + opened);
        need(shell.CloseTop() && shell.TopLayer == null,"Escape");
        var both = new StackPanel();
        shell.ComparedShots(both,a,b,Benchmark.Builtin);
        var compared = LogicalTexts(both).ToList();
        need(compared.Contains(en.T("benchShots")) && !compared.Contains(en.T("benchShotNone")) && compared.Count(t => t == "A") == 1 && compared.Count(t => t == "B") == 1
            && compared.Any(t => t.Contains(shell.ShotPlace(Benchmark.Builtin,1,1))),"two runs compared, the place both have: " + String.Join(" | ",compared));
        var lone = new StackPanel();
        shell.ComparedShots(lone,a,new BenchRecord { Folder = bare },Benchmark.Builtin);
        need(LogicalTexts(lone).Count(t => t == en.T("benchShotNone")) == 3,"beside a run without captures: said at each place");
        LogicalAll<Button>(both).First(x => x.IsEnabled && NameOf(x).StartsWith("A, ",StringComparison.Ordinal)).RaiseEvent(click);
        var large = LogicalTexts(shell.TopLayer.Face).ToList();
        need(large.Count(t => t.StartsWith("A, ",StringComparison.Ordinal) || t.StartsWith("B, ",StringComparison.Ordinal)) == 2,"the two of a place side by side, named: " + String.Join(" | ",large));
        shell.CloseTop();
        Console.WriteLine("benchShots (window): a tile a capture, one large, two compared at the places both have");
    }
    static IEnumerable<T> LogicalAll<T>(object node) where T : class {
        var mine = node as T;
        if (mine != null) yield return mine;
        var d = node as DependencyObject;
        if (d == null) yield break;
        foreach (var child in LogicalTreeHelper.GetChildren(d))
            foreach (var found in LogicalAll<T>(child)) yield return found;
    }
    static void Pump(Func<bool> done,int ms) {
        var until = DateTime.UtcNow.AddMilliseconds(ms);
        while (!done() && DateTime.UtcNow < until) {
            var frame = new System.Windows.Threading.DispatcherFrame();
            System.Windows.Threading.Dispatcher.CurrentDispatcher.BeginInvoke(System.Windows.Threading.DispatcherPriority.Background,
                new System.Windows.Threading.DispatcherOperationCallback(f => { ((System.Windows.Threading.DispatcherFrame)f).Continue = false; return null; }),frame);
            System.Windows.Threading.Dispatcher.PushFrame(frame);
            System.Threading.Thread.Sleep(20);
        }
    }
    static IEnumerable<string> LogicalTexts(object node) {
        var text = node as TextBlock;
        if (text != null) yield return text.Text;
        var field = node as TextBox;
        if (field != null) yield return field.Text;
        var d = node as DependencyObject;
        if (d == null) yield break;
        foreach (var child in LogicalTreeHelper.GetChildren(d))
            foreach (var said in LogicalTexts(child)) yield return said;
    }
    static bool VisibleInLayout(DependencyObject node) {
        for (var at = node; at != null; at = VisualTreeHelper.GetParent(at)) {
            var e = at as UIElement;
            if (e != null && e.Visibility != Visibility.Visible) return false;
        }
        return true;
    }
    static IEnumerable<T> Below<T>(DependencyObject node) where T : DependencyObject {
        for (int i = 0; i < VisualTreeHelper.GetChildrenCount(node); i++) {
            var child = VisualTreeHelper.GetChild(node,i);
            var hit = child as T;
            if (hit != null) yield return hit;
            foreach (var deeper in Below<T>(child)) yield return deeper;
        }
    }
    static List<string> Overflows(FrameworkElement line) {
        var items = new List<FrameworkElement>();
        Gather(line,items);
        var said = new List<string>();
        var rects = items.Select(x => x.TransformToAncestor(line).TransformBounds(new Rect(x.RenderSize))).ToList();
        for (int i = 0; i < items.Count; i++) {
            var at = rects[i];
            double left = Math.Min(0,items[i].Margin.Left) - 0.5, right = 0.5 - Math.Min(0,items[i].Margin.Right);
            for (var up = items[i] == line ? null : VisualTreeHelper.GetParent(items[i]) as FrameworkElement; up != null; up = VisualTreeHelper.GetParent(up) as FrameworkElement) {
                var box = up.TransformToAncestor(line).TransformBounds(new Rect(up.RenderSize));
                if (at.Left < box.Left + left || at.Right > box.Right + right) {
                    said.Add(Named(items[i]) + " past its " + up.GetType().Name + " by " + Math.Round(Math.Max(box.Left - at.Left,at.Right - box.Right)) + " px");
                    break;
                }
                if (up == line) break;
            }
            var text = items[i] as TextBlock;
            if (text != null && text.TextWrapping == TextWrapping.NoWrap && text.TextTrimming != TextTrimming.None) {
                var face = new Typeface(text.FontFamily,text.FontStyle,text.FontWeight,text.FontStretch);
                double whole = new FormattedText(text.Text,CultureInfo.InvariantCulture,FlowDirection.LeftToRight,face,text.FontSize,Brushes.Black,1.0).WidthIncludingTrailingWhitespace;
                if (whole > text.ActualWidth + 0.5) said.Add(Named(text) + " trimmed (" + Math.Round(whole) + " px in " + Math.Round(text.ActualWidth) + ")");
            }
            for (int j = i + 1; j < items.Count; j++) {
                var both = Rect.Intersect(at,rects[j]);
                if (!both.IsEmpty && both.Width > 1 && both.Height > 1) said.Add(Named(items[i]) + " over " + Named(items[j]));
            }
        }
        return said;
    }
    static void Gather(DependencyObject node,List<FrameworkElement> items) {
        var ui = node as FrameworkElement;
        if (ui != null && (ui.Visibility != Visibility.Visible || ui.ActualWidth <= 0)) return;
        if (ui is Button) { items.Add(ui); return; }
        var text = ui as TextBlock;
        if (text != null) { if (!String.IsNullOrWhiteSpace(text.Text)) items.Add(text); return; }
        if (ui != null && ui.ClipToBounds) return;
        for (int i = 0; i < VisualTreeHelper.GetChildrenCount(node); i++) Gather(VisualTreeHelper.GetChild(node,i),items);
    }
    static string Named(FrameworkElement e) {
        var text = e as TextBlock;
        string what = text != null ? text.Text : System.Windows.Automation.AutomationProperties.GetName(e);
        if (String.IsNullOrEmpty(what) && e is Button) what = Convert.ToString(((Button)e).Content);
        return (e is Button ? "button " : "") + "«" + (what ?? "").Replace("\n"," ") + "»";
    }

    internal static void StaleBenchChecks(string root,string home) {
        RenderOptions.ProcessRenderMode = System.Windows.Interop.RenderMode.SoftwareOnly;
        UiContext();
        string title = Path.Combine(root,"title"); Directory.CreateDirectory(title);
        File.WriteAllText(Path.Combine(title,"MicrosoftGame.config"),
            "<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(Path.Combine(title,"title.exe"),"a stand-in, not a title");
        string[] hooks = { Path.Combine(root,"hooks","scripthook.dll"), Path.Combine(root,"hooks","trainer.dll") };
        var results = new List<string>();
        int failed = 0;
        ProcessStartInfo got = null;
        LaunchProbe = s => got = s;
        Func<ProcessStartInfo,Preferences,string> normal = (s,p) => {
            if (s == null) return "no play command";
            var env = s.EnvironmentVariables;
            var wrong = new List<string>();
            var keys = env.Keys.Cast<string>().Where(k => k.StartsWith("benchmark_",StringComparison.OrdinalIgnoreCase)).Select(k => k.ToUpperInvariant()).ToList();
            if (keys.Count > 0) wrong.Add(keys.Count + " BENCHMARK_* variable(s)" + (keys.Contains("BENCHMARK_RUN_DIR") ? ", BENCHMARK_RUN_DIR among them" : ""));
            if (env.Keys.Cast<string>().Any(k => k.StartsWith("virage_",StringComparison.OrdinalIgnoreCase))) wrong.Add("VIRAGE_* set (the benchmark's)");
            if (!String.Equals(env["COROQ_DATA_DIR"],p.ActiveData,StringComparison.OrdinalIgnoreCase))
                wrong.Add("COROQ_DATA_DIR " + (env["COROQ_DATA_DIR"] != null && env["COROQ_DATA_DIR"].IndexOf(Path.DirectorySeparatorChar + "benchmarks" + Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase) >= 0
                    ? "is the benchmark's save copy" : "= " + env["COROQ_DATA_DIR"]));
            if (env["COROQ_LOAD_DLLS"] != String.Join(";",hooks)) wrong.Add("COROQ_LOAD_DLLS " + (env["COROQ_LOAD_DLLS"] != null && env["COROQ_LOAD_DLLS"].IndexOf(Benchmark.HookFile,StringComparison.OrdinalIgnoreCase) >= 0
                ? "has the benchmark's hook after the player's" : "= " + (env["COROQ_LOAD_DLLS"] ?? "(unset)")));
            if (env["COROQ_MODS"] != "loose.dll") wrong.Add("COROQ_MODS = " + (env["COROQ_MODS"] ?? "(unset)"));
            foreach (var k in new[]{"COROQ_KEYS_FILE","COROQ_FRAME_FILE"}) if (env.ContainsKey(k)) wrong.Add(k + " set (the benchmark's)");
            if (env["COROQ_KEYS"] == "10:Enter") wrong.Add("COROQ_KEYS = 10:Enter (the benchmark's)");
            if (s.Arguments.IndexOf("benchmark",StringComparison.OrdinalIgnoreCase) >= 0) wrong.Add("the command line names a benchmark");
            if (env[SessionEnd.RelaunchEnv] != "1") wrong.Add(SessionEnd.RelaunchEnv + " = " + (env[SessionEnd.RelaunchEnv] ?? "(unset)"));
            return wrong.Count == 0 ? null : String.Join("; ",wrong);
        };
        Action<string,Action<Shell,GameEntry>,Action<Shell>,Func<Shell,Preferences,ProcessStartInfo,string>> scenario = (name,setup,after,check) => {
            string why;
            try {
                var p = new Preferences { onboarded = true, language = "en" };
                p.scriptHooks.AddRange(hooks); p.mods.Add("loose.dll");
                var shell = new Shell(home,p,false);
                var g = shell.AddGame(Path.Combine(title,"title.exe")); g.preload = false; g.shaders = "ready";
                CommitRowProbe = null; EngineRunningProbe = () => false; shell.commitAccepted = true;
                got = null;
                setup(shell,g);
                if (got != null && after != null) why = "the cancelled benchmark started a play command";
                else {
                    if (after != null) { after(shell); got = null; shell.overlay.Children.Clear(); shell.Launch(g); }
                    why = check(shell,p,got);
                }

            } catch (Exception e) { why = "threw " + e.GetType().Name + ": " + e.Message; }
            if (why != null) failed++;
            results.Add("staleBench " + name + ": " + (why == null ? "PASS" : "FAIL: " + why));
        };
        Func<Shell,Preferences,ProcessStartInfo,string> play = (shell,p,s) => normal(s,p);
        scenario("commit-question",(shell,g) => {
            shell.commitAccepted = false;
            CommitRowProbe = () => new HardwareCheck { Key = "commit", State = CheckState.Warn, Value = "Windows can commit 12 GB", Advice = "Let Windows manage the paging file." };
            shell.RunBenchmark(g);
        },shell => { shell.overlay.Children.Clear(); shell.commitAccepted = true; },play);
        scenario("shader-preparation",(shell,g) => {
            shell.warmGame = new GameEntry { path = g.path };
            shell.RunBenchmark(g);
        },shell => { shell.warmGame = null; },play);
        scenario("engine-running",(shell,g) => {
            EngineRunningProbe = () => true;
            shell.RunBenchmark(g);
        },shell => { EngineRunningProbe = () => false; },play);
        scenario("benchmark-launch",(shell,g) => shell.RunBenchmark(g),null,(shell,p,s) => {
            if (s == null) return "no play command";
            var env = s.EnvironmentVariables;
            string run = env["BENCHMARK_RUN_DIR"];
            if (String.IsNullOrEmpty(run)) return "no BENCHMARK_RUN_DIR";
            string hook = Path.Combine(run,Benchmark.HookFile);
            var wrong = new List<string>();
            string dlls = env["COROQ_LOAD_DLLS"] ?? "";
            if (dlls != hook) wrong.Add(hooks.All(h => dlls.IndexOf(h,StringComparison.OrdinalIgnoreCase) >= 0)
                ? "COROQ_LOAD_DLLS has the player's " + hooks.Length + " hooks before the benchmark's (the tester's case)" : "COROQ_LOAD_DLLS = " + dlls);
            if (env.ContainsKey("COROQ_MODS")) wrong.Add("COROQ_MODS = " + env["COROQ_MODS"] + " (the player's mods in the measure)");
            if (!String.Equals(env["COROQ_DATA_DIR"],Path.Combine(run,"data"),StringComparison.OrdinalIgnoreCase)) wrong.Add("COROQ_DATA_DIR = " + env["COROQ_DATA_DIR"]);
            if (env.ContainsKey("COROQ_KEYS_FILE") || env["COROQ_KEYS"] != "") wrong.Add("scripted keys in a run that starts a new game by itself");
            if (env["VIRAGE_FLIGHT"] != "1" || env["BENCHMARK_BOOT_FALLBACK"] != "1" || env["BENCHMARK_CAMERA_ONLY"] != "1") wrong.Add("the runner's settings for virage.dll missing");
            if (env[SessionEnd.RelaunchEnv] != "1") wrong.Add(SessionEnd.RelaunchEnv + " = " + (env[SessionEnd.RelaunchEnv] ?? "(unset)"));
            return wrong.Count == 0 ? null : String.Join("; ",wrong);
        });
        string log = Path.Combine(home,"launcher.log");
        scenario("left-over-state",(shell,g) => {
            shell.bench = new BenchRun { Folder = Path.Combine(home,"benchmarks","left-over") };
            try { File.Delete(log); } catch (IOException) {}
        },shell => {},(shell,p,s) => {
            string why = normal(s,p);
            if (why != null) return why;
            if (!File.Exists(log) || File.ReadAllText(log).IndexOf("stale benchmark state cleared",StringComparison.Ordinal) < 0) return "launcher.log has no \"stale benchmark state cleared\" line";
            return null;
        });
        LaunchProbe = null; CommitRowProbe = null; EngineRunningProbe = null;
        foreach (var line in results) Console.WriteLine(line);
        Console.WriteLine("staleBench: " + (results.Count - failed) + " of " + results.Count + " passed");
        if (failed > 0) throw new InvalidOperationException("staleBench: " + failed + " of " + results.Count + " failed");
    }
    internal static void BenchConfigsChecks(string home) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("benchConfigs: " + what); };
        foreach (var code in Locale.Codes) {
            var shell = new Shell(home,new Preferences { onboarded = true, language = code },true);
            var g = shell.prefs.library.FirstOrDefault();
            if (AdapterSettings.Enabled) {
                shell.hardware = null;
                need(!shell.NvidiaCard(),code + ": no NVIDIA preview without an adapter");
                shell.hardware = new Hardware { gpus = new[]{ new Gpu { vendor = 0x1002 } } };
                need(!shell.NvidiaCard(),code + ": no NVIDIA preview on AMD");
            }
            shell.hardware = Hardware.Sample();
            need(g != null && shell.NvidiaCard(),code + ": a preview game on an NVIDIA card");
            int before = shell.overlay.Children.Count;
            shell.configsDraft = null;
            try { shell.AskSettings(g); }
            catch (Exception e) { throw new InvalidOperationException("benchConfigs: " + code + ": the start card threw " + e.GetType().Name + ": " + e.Message); }
            need(shell.overlay.Children.Count > before,code + ": the start card is shown");
            need(shell.configsDraft != null && shell.configsDraft.Count >= BenchConfigs.Least,code + ": its configurations drafted");
            var why = shell.UpscalerLocks(shell.EngineCapabilities());
            Func<int[],ConfigOption> dlaa = output => shell.UpscalerOptions(why,output).Single(o => o.Label == "DLSS DLAA");
            int[] most = GraphicsSettings.RenderSize(7680,4320,100);
            var held = dlaa(new[]{7680,4320});
            need(!GraphicsSettings.DlaaOffered(7680,4320) && held.Lock != null && held.Lock.Contains(most[0] + " × " + most[1]),
                code + ": DLAA greyed at 7680 x 4320 with the size it is held at (" + (held.Lock ?? "none") + ")");
            need(dlaa(new[]{3840,2160}).Lock == null && dlaa(new[]{5120,2880}).Lock == null,code + ": DLAA offered at 3840 x 2160 and 5120 x 2880");
            why["dlss"] = shell.T("upscalerMenuNoDlss");
            need(dlaa(new[]{2560,1440}).Lock == why["dlss"],code + ": without DLSS, DLAA greyed with DLSS's own reason");
            foreach (var card in new[]{ new { Name = "NVIDIA GeForce RTX 5080", Vendor = 0x10de, Own = "dlss" }, new { Name = "NVIDIA GeForce GTX 1660", Vendor = 0x10de, Own = "fsr" },
                    new { Name = "AMD Radeon RX 7800 XT", Vendor = 0x1002, Own = "fsr" }, new { Name = "Intel(R) Arc(TM) B580 Graphics", Vendor = 0x8086, Own = "xess" } }) {
                if (!AdapterSettings.Enabled) break;
                string what = code + ", " + card.Name + ": ";
                shell.hardware = new Hardware { gpus = new[]{ new Gpu { name = card.Name, vendor = card.Vendor, vram = 12L << 30 } } };
                var mine = shell.demoGraphics = GraphicsSettings.Defaults();
                mine.Upscaler = GraphicsSettings.Auto; mine.DlssMode = "quality"; mine.FrameGeneration = "2x"; mine.FrameGenerator = null;
                shell.configsDraft = null; shell.AskSettings(g);
                var drafted = shell.configsDraft;
                need(drafted.Count == 2 && drafted[0].Current && drafted[1].Mode == "performance" && drafted.All(c => c.Upscaler == card.Own && c.FrameGeneration == "2x" && c.Generator == card.Own),
                    what + "Auto compared as what it runs (" + String.Join(" | ",drafted.Select(c => c.Key)) + ")");
                string said = shell.ConfigWords(drafted[0],null), name = GameMenu.Choice(card.Own,code);
                need(said == name + " " + shell.ModeName(card.Own,"quality") + " \u00D72",what + "Auto named after it (" + said + ")");
                bool rtx = card.Own == "dlss";
                var ups = shell.UpscalerOptions(shell.UpscalerLocks(shell.EngineCapabilities()),new[]{2560,1440});
                var made = shell.FgOptions(shell.Offered(true,mine));
                Func<List<ConfigOption>,string,int> open = (options,start) => options.Count(o => o.Label.StartsWith(start,StringComparison.Ordinal) && o.Lock == null);
                need(open(ups,"DLSS ") == (rtx ? 5 : 0) && open(ups,"FSR ") == 5 && open(ups,"XeSS ") == 5 && open(made,"FSR ") == 1 && open(made,"XeSS ") >= (card.Own == "xess" ? 3 : 1)
                    && (rtx || !ups.Concat(made).Any(o => o.Label.StartsWith("DLSS",StringComparison.Ordinal))),what + "what the comparison offers (" + String.Join(", ",ups.Concat(made).Where(o => o.Lock == null).Select(o => o.Label)) + ")");
            }
            shell.demoGraphics = null;
        }
        ConfigsEndChecks(home,need);
        Console.WriteLine("benchConfigs: the start card in " + Locale.Codes.Length + " languages with DLSS, DLAA greyed above the engine's most only; what Auto runs, compared and named on four cards; a game of the player's ends a comparison");
    }
    static void ConfigsEndChecks(string home,Action<bool,string> need) {
        var shell = PerfShell(home,"en");
        GameEntry played = new GameEntry { title = "Stand-in", shaders = "ready" }, prepared = new GameEntry { title = "Other" };
        var s = new BenchConfigs.Session { Folder = Directory.CreateDirectory(Path.Combine(Benchmark.Runs(home),"20261221-100000")).FullName, Zones = new[]{ 1 }, Started = DateTime.UtcNow, Begun = 1 };
        s.Configs.Add(new BenchConfig { Current = true }); s.Configs.Add(new BenchConfig { Mode = "performance" });
        var under = shell.configsRun = new ConfigsRun { Session = s, Game = played, At = 1 };
        Action<BenchRun> launch = run => { shell.warmGame = prepared; shell.launchAfterWarm = null; shell.launchAfterWarmRun = null; shell.Launch(played,false,run); };
        LaunchProbe = c => {};
        try {
            launch(new BenchRun { Configs = under });
            need(shell.configsRun == under && s.Ended == null,"a comparison's own next game leaves it under way");
            launch(null);
            need(shell.configsRun == null && BenchConfigs.Read(s.Folder).Ended == "cancelled" && shell.perfAt.View == "runs","a game of the player's between two of them ends it, the page left as it is");
        } finally { LaunchProbe = null; }
    }
    internal static void AutoPrepareChecks(string root,string home) {
        UiContext();
        string title = Path.Combine(root,"title-prep"); Directory.CreateDirectory(title);
        File.WriteAllText(Path.Combine(title,"MicrosoftGame.config"),
            "<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(Path.Combine(title,"title.exe"),"a stand-in, not a title");
        string other = Path.Combine(root,"title-other"); Directory.CreateDirectory(other);
        File.WriteAllText(Path.Combine(other,"MicrosoftGame.config"),
            "<Game><ExecutableList><Executable Name='other.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(Path.Combine(other,"other.exe"),"a stand-in, not a title");
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("autoPrepare: " + what); };
        var started = new List<GameEntry>();
        BackgroundProbe = x => started.Add(x);
        EngineRunningProbe = () => false;
        try {
            var p = new Preferences { onboarded = true, language = "en", prepLevel = "essential" };
            need(p.preload,"preload on by default");
            var shell = new Shell(home,p,false);
            var g = shell.AddGame(Path.Combine(title,"title.exe"));
            var h = shell.AddGame(Path.Combine(other,"other.exe"));
            string key = Product.Build().cache_digest;
            foreach (var x in new[]{ g, h }) { x.shaders = "ready"; x.shaderBuild = "engine-a"; x.shaderCache = "cache-key-1"; x.pipelines = 102000; x.prepared = 102000; }
            h.preload = false;
            shell.outdatedPrepare = null;
            var games = shell.Outdated(null);
            need(games.Count == 2 && key != "cache-key-1","a new engine: both games outdated");
            shell.PrepareOutdated(games,false);
            need(g.autoPrepare && !h.autoPrepare,"the game prepared again by itself; the one with preload off is not");
            need(started.Count == 1 && started[0] == g && shell.bgWarm == g && shell.warmGame == g,"its preparation started in the background");
            need(shell.outdatedPrepare != null,"the game with preload off: the notice and its button, as before");
            string tone;
            need(shell.GameNote(g,out tone,true) != null && tone == "Accent","the rail shows it");
            shell.PrepareThenPlay(g);
            need(shell.warmThenPlay == g && shell.page == "details" && shell.current == g && !shell.warmSkip,"Prepare, then play on its game joins it");
            need(shell.FaceOf(g).Look == PlayLook.Work,"joined: its Play says it prepares");
            need(shell.FaceOf(h).Look != PlayLook.Work,"another game is not held by it");
            shell.Launch(h);
            need(shell.launchAfterWarm == h && shell.warmSkip,"Play on another game: the preparation pauses for it");
            shell.warmGame = null; shell.bgWarm = null; shell.launchAfterWarm = null; shell.warmSkip = false;
            g.shaders = "needed"; g.prepared = 42870;
            started.Clear();
            need(shell.ResumeBackground() && started.Count == 1 && started[0] == g,"taken up again after the game");
            shell.warmGame = null; shell.bgWarm = null; shell.bgHeld.Add(g); started.Clear();
            need(!shell.ResumeBackground() && started.Count == 0,"paused by the player: not taken up again in this run");
            shell.SettingsSaved.GetAwaiter().GetResult();
            var saved = Preferences.Load(home);
            var again = saved.library.FirstOrDefault(x => x.path == g.path);
            var other2 = saved.library.FirstOrDefault(x => x.path == h.path);
            need(again != null && other2 != null && again.autoPrepare && again.shaders != "ready" && !other2.autoPrepare,"the pending preparation saved");
            var next = new Shell(home,saved,false);
            started.Clear();
            need(next.ResumeBackground() && started.Count == 1 && started[0] == again && next.bgWarm == again,"the next start takes it up");
            again.shaders = "ready"; again.autoPrepare = false;
            next.warmGame = null; next.bgWarm = null; started.Clear();
            need(!next.ResumeBackground() && started.Count == 0,"done: nothing left to take up");
            need(NextBackground(saved.library,new List<GameEntry>(),path => true) == null,"nothing pending");
        } finally { BackgroundProbe = null; EngineRunningProbe = null; }
        Console.WriteLine("autoPrepare: background after a new engine, joined by Prepare, then play, paused for another game, taken up again, next start");
    }
    internal static void DriverNoticeChecks(string root,string home) {
        UiContext();
        var titles = new[]{ Path.Combine(root,"title-driver-a"), Path.Combine(root,"title-driver-b") };
        foreach (string t in titles) {
            Directory.CreateDirectory(t);
            File.WriteAllText(Path.Combine(t,"MicrosoftGame.config"),
                "<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
            File.WriteAllText(Path.Combine(t,"title.exe"),"a stand-in, not a title");
        }
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("driverNotice: " + what); };
        var started = new List<GameEntry>();
        BackgroundProbe = x => started.Add(x);
        EngineRunningProbe = () => false;
        try {
            var p = new Preferences { onboarded = true, language = "en" };
            var shell = new Shell(home,p,false);
            var g = shell.AddGame(Path.Combine(titles[0],"title.exe"));
            var h = shell.AddGame(Path.Combine(titles[1],"title.exe"));
            string key = Product.Build().cache_digest;
            foreach (var x in new[]{ g, h }) { x.shaders = "ready"; x.shaderBuild = "engine-b"; x.shaderCache = key; x.shaderDriver = "566.36"; x.pipelines = 1000; x.prepared = 1000; }
            h.preload = false;
            Func<string,Hardware> machine = driver => new Hardware { gpus = new[]{ new Gpu { name = "NVIDIA Quadro RTX 4000", vendor = 0x10DE, fl12 = true, driver = driver } } };
            need(shell.Outdated(machine("566.36")).Count == 0 && g.shaders == "ready" && h.shaders == "ready","the same driver: nothing to prepare again");
            var games = shell.Outdated(machine("572.16"));
            need(games.Count == 2 && g.shaders == "needed" && h.shaders == "needed","a new driver: both games to prepare again");
            shell.PrepareOutdated(games,true);
            need(g.autoPrepare && !h.autoPrepare && started.Count == 1 && started[0] == g,"preload on: prepared again by itself, in the background");
            need(shell.outdatedTitle == shell.T("driverUpdatedTitle"),"the driver named in the title (" + shell.outdatedTitle + ")");
            string line = shell.ShadersAgain(new List<GameEntry>{ g }) + "\n" + shell.T("shadersAgainYou",1);
            need(shell.outdatedLine == line,"what runs, then what waits (" + shell.outdatedLine + ")");
            need(shell.outdatedPrepare != null && shell.outdatedFollow != null,"its two buttons");
            shell.outdatedFollow.RaiseEvent(new System.Windows.RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
            need(shell.page == "details" && shell.current == g && shell.detailsTab == "overview","See progress opens the game's shaders (" + shell.page + ")");
            foreach (var x in new[]{ g, h }) { x.shaders = "ready"; x.autoPrepare = false; x.preload = true; }
            shell.ReportOutdated(new List<GameEntry>(),false,new List<GameEntry>{ g, h });
            need(shell.outdatedTitle == shell.T("engineUpdatedTitle") && shell.outdatedLine == shell.ShadersAgain(new List<GameEntry>{ g, h }),"a new engine: said too");
            need(shell.outdatedPrepare == null && shell.outdatedFollow != null,"nothing left to the player: See progress alone");
            foreach (string code in Locale.Codes) {
                var l = new Locale(code,code);
                need(l.T("shadersAgainAuto").Length > 0 && !l.T("shadersAgainAuto").Contains("{") && l.T("shadersAgainYou","7").Contains("7") && l.T("prepFollow").Length > 0,"the words in " + code);
            }
        } finally { BackgroundProbe = null; EngineRunningProbe = null; }
        Console.WriteLine("driverNotice: a new driver said in one line, the games prepared again by themselves and the others, See progress");
    }
    internal static void ReadyOnceChecks(string root,string home) {
        UiContext();
        string title = Path.Combine(root,"title-ready"); Directory.CreateDirectory(title);
        File.WriteAllText(Path.Combine(title,"MicrosoftGame.config"),
            "<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(Path.Combine(title,"title.exe"),"a stand-in, not a title");
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("readyOnce: " + what); };
        var p = new Preferences { onboarded = true, language = "en" };
        var shell = new Shell(home,p,false);
        var g = shell.AddGame(Path.Combine(title,"title.exe"));
        g.pipelines = 1000; g.fullChecked = true;
        string console = shell.ConsoleName(g.console ?? p.console), manifests = Directory.CreateDirectory(Path.Combine(Engine.Folder,"manifest")).FullName;
        foreach (string made in new[]{ "series-x", "series-s" }) File.WriteAllText(Path.Combine(manifests,"pipelines-" + made + ".cqm"),"a stand-in manifest");
        Action<string,int,string> state = (shaders,prepared,words) => {
            g.shaders = shaders; g.prepared = prepared;
            var tab = shell.OverviewTab(g);
            var texts = LogicalTexts(tab).Where(t => t != null).ToList();
            var face = shell.FaceOf(g);
            need(Logical(tab).OfType<Plate>().Any(e => NameOf(e) == shell.T("shaderPane")) == (shaders != "ready"),(shaders ?? "never") + ": the shaders' pane only while something is left to do");
            need(face.Sub.Contains(words) && texts.Count(t => t == face.Sub) == 0,(shaders ?? "never") + ": Play says «" + face.Sub + "», not «" + words + "», or the page says it twice");
        };
        state("ready",1000,console);
        state("needed",0,shell.T("shadersFirst"));
        state(null,0,shell.T("shadersFirst"));
        Console.WriteLine("readyOnce: the shaders' state said on Play, their pane only when something is left to do, Play's line says the console once they are ready");
    }
    internal static void NewsChannelChecks(string home) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("newsChannel: " + what); };
        string before = Changelog.ChannelForTests; Changelog.ChannelForTests = null;
        try {
            foreach (var pair in new[]{ new[]{ "stable", "stable" }, new[]{ "preview", "beta" } }) {
                var p = new Preferences { onboarded = true, language = "en", channel = pair[0] };
                p.Validate(home);
                need(p.channel == pair[0],pair[0] + ": kept by the settings");
                var shell = new Shell(home,p,false);
                need(shell.Preview == (pair[0] == "preview"),pair[0] + ": the shell's channel (" + shell.Preview + ")");
                string name = Changelog.Channel(shell.Preview), wanted = pair[1];
                need(name == wanted,pair[0] + ": the news read " + name + ", not " + wanted);
            }
            need(!Preferences.PreviewChannel("beta") && !Preferences.PreviewChannel(null) && Preferences.PreviewChannel("preview"),"only \"preview\" is the preview channel");
        } finally { Changelog.ChannelForTests = before; }
        Console.WriteLine("newsChannel: stable reads stable, preview reads beta");
    }
    internal static void PrepLevelsChecks(string root,string home) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("prepLevels: " + what); };
        var s = Precompile.ParseScope("precompile-check 5792\nprecompile-manifest 102394 101900 494\nprecompile scope essential 5792 5792\n");
        need(s != null && s.Left == 5792 && s.Total == 5792,"the engine's level line");
        need(Precompile.ParseScope("precompile-check 102394\n") == null && Precompile.ParseScope("precompile scope essential 9 8") == null,"no level line: an engine without levels");
        Func<double,int> min = x => (int)Math.Round(x / 60);
        var six = FirstPrep.EssentialSeconds(5792,0,6);
        need(min(six[0]) == 14 && min(six[1]) == 20,"Essential on 6 cores: " + min(six[0]) + " to " + min(six[1]) + " min");
        var eight = FirstPrep.EssentialSeconds(5792,0,8);
        need(min(eight[0]) == 10 && min(eight[1]) == 14,"Essential on 8 cores: " + min(eight[0]) + " to " + min(eight[1]) + " min");
        var sixteen = FirstPrep.EssentialSeconds(5792,0,16);
        need(min(sixteen[0]) == 6 && min(sixteen[1]) == 9,"Essential on 16 cores: " + min(sixteen[0]) + " to " + min(sixteen[1]) + " min");
        need(FirstPrep.EssentialSeconds(5792,0,16,3)[0] > sixteen[1],"fewer threads: longer");
        need(FirstPrep.EssentialPerThread(5) == 1.6 && FirstPrep.EssentialPerThread(12) == 1.2 && FirstPrep.EssentialPerThread(10) > 1.2,"the measured curve");
        need(FirstPrep.EssentialSeconds(0,0,6)[1] == FirstPrep.EssentialSeconds(FirstPrep.TypicalEssential,0,6)[1],"Essential not counted yet: a typical one");
        var measured = FirstPrep.EssentialSeconds(5792,4,6);
        need(measured[0] == measured[1] && min(measured[0]) == 24,"Essential at a measured pace");
        var rest = FirstPrep.Seconds(96602,0,6);
        need(min(rest[0]) == 50 && min(rest[1]) == 90,"the rest on 6 cores: " + min(rest[0]) + " to " + min(rest[1]) + " min");
        string title = Path.Combine(root,"title-levels"); Directory.CreateDirectory(title);
        File.WriteAllText(Path.Combine(title,"MicrosoftGame.config"),
            "<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(Path.Combine(title,"title.exe"),"a stand-in, not a title");
        string other = Path.Combine(root,"title-levels-2"); Directory.CreateDirectory(other);
        File.WriteAllText(Path.Combine(other,"MicrosoftGame.config"),
            "<Game><ExecutableList><Executable Name='other.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(Path.Combine(other,"other.exe"),"a stand-in, not a title");
        var started = new List<GameEntry>();
        BackgroundProbe = x => started.Add(x); EngineRunningProbe = () => false;
        try {
            var p = new Preferences { onboarded = true, language = "en" };
            var shell = new Shell(home,p,false);
            var g = shell.AddGame(Path.Combine(title,"title.exe"));
            var h = shell.AddGame(Path.Combine(other,"other.exe"));
            need(shell.CompleteChosen && g.fullWanted && h.fullWanted,"Complete the level by default: a game added asks its rest");
            g.shaders = "ready"; g.essentialTotal = 5792; g.pipelines = 5792; g.prepared = 5792; g.fullLeft = 96602; g.fullChecked = true; g.preload = true;
            h.shaders = "ready"; h.fullChecked = true; h.preload = true;
            string line = shell.CompleteLine(g);
            need(line != null && line.Contains(shell.Grouped(96602)),"Complete's line: " + line);
            need(shell.CompleteLine(h) == null,"nothing left: no Complete line");
            h.autoPrepare = true; h.shaders = "needed";
            need(shell.ResumeBackground() && started.Count == 1 && started[0] == h && !shell.warmFull,"Essential still to do goes first (" + started.Count + ")");
            shell.PrepareThenPlay(h);
            need(shell.warmThenPlay == h && shell.page == "details" && shell.current == h && !shell.warmSkip,"Prepare, then play joins a background Essential");
            shell.CancelShaders(h);
            need(shell.warmThenPlay == null && shell.warmSkip && !h.prepPaused,"Cancel: the run stops, the game does not start, nothing is paused");
            shell.warmGame = null; shell.bgWarm = null; shell.warmSkip = false; h.autoPrepare = false; h.shaders = "ready"; started.Clear();
            need(shell.ResumeBackground() && started.Count == 1 && started[0] == g && shell.warmFull,"Complete goes in the background");
            shell.page = "details";
            need(shell.FaceOf(g).Look != PlayLook.Work,"a background Complete leaves Play open");
            shell.Launch(g);
            need(shell.launchAfterWarm == g && !shell.launchAfterWarmNow && shell.warmSkip && shell.warmThenPlay == null,"Play does not wait for a background Complete, which gives way");
            shell.launchAfterWarm = null; shell.warmSkip = false;
            shell.PrepareThenPlay(g);
            need(shell.warmThenPlay == g && !shell.warmSkip && shell.warmGame == g && shell.bgWarm == g,"Prepare, then play joins a background Complete");
            shell.warmThenPlay = null;
            shell.SetPrepLevel(false);
            need(!shell.CompleteChosen && !g.fullWanted && shell.warmSkip,"Essential chosen: the Complete under way pauses");
            shell.warmGame = null; shell.bgWarm = null; shell.warmFull = false; shell.warmSkip = false; started.Clear();
            shell.StartComplete(g);
            need(g.fullWanted && started.Count == 1 && started[0] == g && shell.warmFull,"Prepare the rest: Complete in the background");
            shell.Launch(g);
            need(shell.warmThenPlay == null && shell.launchAfterWarm == g && shell.warmSkip,"Essential chosen: Play does not wait for Complete");
            shell.warmGame = null; shell.bgWarm = null; shell.launchAfterWarm = null; shell.warmSkip = false; started.Clear();
            shell.bgHeld.Add(g);
            need(!shell.ResumeBackground() && started.Count == 0,"Complete paused by the player waits for the next start");
            bool full;
            need(NextBackground(new[]{ g, h },new List<GameEntry>(),x => true,out full) == g && full,"Complete when no Essential is left");
            g.fullLeft = 0; g.fullChecked = true;
            need(NextBackground(new[]{ g, h },new List<GameEntry>(),x => true,out full) == null,"Complete done: nothing left");
            g.fullChecked = false;
            need(NextBackground(new[]{ g, h },new List<GameEntry>(),x => true,out full) == g && full,"a rest never counted: taken");
            g.fullChecked = true;
        } finally { BackgroundProbe = null; EngineRunningProbe = null; }
        Console.WriteLine("prepLevels: Essential first, Complete next in the background and never waited for by Play, joined by Prepare, then play, stopped when Essential is chosen");
    }
    internal static void CompleteRunsChecks(string root,string home) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("completeRuns: " + what); };
        Func<string,string,string> title = (folder,exe) => {
            string dir = Path.Combine(root,folder); Directory.CreateDirectory(dir);
            File.WriteAllText(Path.Combine(dir,"MicrosoftGame.config"),"<Game><ExecutableList><Executable Name='" + exe + "' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
            File.WriteAllText(Path.Combine(dir,exe),"a stand-in, not a title");
            return Path.Combine(dir,exe);
        };
        string one = title("title-complete","title.exe"), two = title("title-complete-2","other.exe");
        var started = new List<GameEntry>();
        BackgroundProbe = x => started.Add(x); EngineRunningProbe = () => false;
        Action reset = null;
        try {
            var p = new Preferences { onboarded = true, language = "en", prepLevel = "essential" };
            var shell = new Shell(home,p,false);
            reset = () => { shell.warmGame = null; shell.bgWarm = null; shell.warmFull = false; started.Clear(); };
            var g = shell.AddGame(one);
            g.shaders = "ready"; g.essentialTotal = 5792; g.pipelines = 5792; g.prepared = 5792; g.fullLeft = 0; g.fullChecked = false; g.preload = true;
            need(!g.fullWanted && !shell.ResumeBackground() && started.Count == 0,"Essential chosen: nothing more");
            shell.SetPrepLevel(true);
            need(g.fullWanted && started.Count == 1 && started[0] == g && shell.warmFull,"Complete chosen: the complete preparation starts (" + started.Count + ")");
            reset();
            g.fullChecked = true; g.fullLeft = 0;
            need(!shell.ResumeBackground() && started.Count == 0,"Complete done: nothing starts");
            g.fullLeft = 1000; p.preload = false;
            need(shell.ResumeBackground() && started.Count == 1 && started[0] == g && shell.warmFull,"preload off: Complete still runs");
            reset();
            shell.bgHeld.Add(g);
            need(!shell.ResumeBackground() && started.Count == 0,"paused: held");
            shell.SetPrepLevel(true);
            need(started.Count == 1 && started[0] == g && !shell.bgHeld.Contains(g),"Complete clicked again: the paused one taken up");
            reset();
            var h = shell.AddGame(two);
            need(h.fullWanted,"a game added with Complete chosen asks its rest");
            h.autoPrepare = true; h.shaders = "needed"; h.preload = true; g.fullLeft = 0;
            need(!shell.ResumeBackground() && started.Count == 0,"preload off: no Essential by itself");
            p.preload = true;
            need(shell.ResumeBackground() && started.Count == 1 && started[0] == h && !shell.warmFull,"preload on: the Essential first");
            reset();
            h.shaders = "ready"; h.autoPrepare = false; h.fullWanted = false; h.fullChecked = false; h.fullLeft = 0;
            shell.WarmAll(false);
            need(h.fullWanted && started.Count == 1 && started[0] == h && shell.warmFull,"Warm up all: the rest of every game (" + started.Count + ")");
        } finally { BackgroundProbe = null; EngineRunningProbe = null; }
        Console.WriteLine("completeRuns: Complete starts the complete preparation, a game prepared earlier counted first, the preload off or a pause no obstacle, Warm up all asks every game's rest");
    }
    internal static void PrepEngineGuardChecks(string root,string home) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("prepEngineGuard: " + what); };
        string title = Path.Combine(root,"title-guard"); Directory.CreateDirectory(title);
        File.WriteAllText(Path.Combine(title,"MicrosoftGame.config"),
            "<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(Path.Combine(title,"title.exe"),"a stand-in, not a title");
        var started = new List<GameEntry>();
        BackgroundProbe = x => started.Add(x);
        bool engineLive = true;
        EngineRunningProbe = () => engineLive;
        try {
            var p = new Preferences { onboarded = true, language = "en" };
            var shell = new Shell(home,p,false);
            var g = shell.AddGame(Path.Combine(title,"title.exe"));
            g.autoPrepare = true; g.shaders = "needed"; g.preload = true;
            need(!shell.ResumeBackground() && started.Count == 0,"an engine runs: the preparation does not start");
            engineLive = false;
            need(shell.ResumeBackground() && started.Count == 1,"no engine: it starts");
            Precompile.Register(7001);
            EnginePidsProbe = () => new[]{ 7001 };
            shell.PrepGuardTick();
            need(!shell.warmSkip && !shell.warmEngine,"its own engine: it goes on");
            EnginePidsProbe = () => new[]{ 7001, 9002 };
            shell.PrepGuardTick();
            need(shell.warmSkip && shell.warmEngine,"another engine: paused at once");
            need(!HoldAfter(false,true,false,true,false),"paused for another engine: not held until the next start");
            need(HoldAfter(false,true,false,false,false) && HoldAfter(true,false,false,false,false) && !HoldAfter(false,true,true,false,false),
                "the player's pause and a failure hold it; a game does not");
            need(Precompile.Foreign(new[]{ 9002 }) && !Precompile.Foreign(new[]{ 7001 }) && !Precompile.Foreign(new int[0]),"foreign engines");
            Precompile.Forget(7001);
            need(Precompile.Foreign(new[]{ 7001 }),"an engine it no longer runs is another's");
        } finally { BackgroundProbe = null; EngineRunningProbe = null; EnginePidsProbe = null; }
        Console.WriteLine("prepEngineGuard: no start beside another engine, paused at once when one starts, taken up again after");
    }
    static IEnumerable<DependencyObject> Logical(DependencyObject node) {
        foreach (object child in LogicalTreeHelper.GetChildren(node)) {
            var d = child as DependencyObject;
            if (d == null) continue;
            yield return d;
            foreach (var deeper in Logical(d)) yield return deeper;
        }
    }
    static string NameOf(DependencyObject d) { return System.Windows.Automation.AutomationProperties.GetName(d) ?? ""; }
    internal static void PadMenuOpenWindowChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("padMenuOpen: " + what); };
        const string id = "pad.menu_open";
        string nl = ((char)10).ToString();
        string file = "[pad]" + nl + "A = \"B\"" + nl + "B = \"A\"" + nl + String.Join(nl,GameMenu.MenuOpenComment) + nl + "menu_open = \"view_menu\"" + nl;
        foreach (string code in Locale.Codes) {
            var shell = SettingsWindow(home,code);
            shell.demoMouse = file;
            string name = GameMenu.Tr(code,"menu.pad.open");
            var wanted = new[]{"off","menu.pad.open.auto","menu.pad.open.guide","menu.pad.open.view_menu"}.Select(k => GameMenu.Tr(code,k)).ToList();
            var row = shell.RowDrawn(id);
            need(row != null && row.Now.Label == name && NameOf(row.Control).StartsWith(name,StringComparison.Ordinal),code + ": the row");
            need(wanted.All(w => w.Length > 0 && !w.StartsWith("menu.",StringComparison.Ordinal)) && row.Now.Labels.SequenceEqual(wanted),code + ": the four choices, Off first (" + String.Join(" | ",row.Now.Labels) + ")");
            need(row.Now.Value == wanted[3],code + ": the file's way picked (" + row.Now.Value + ")");
            need(shell.RowSaid(id).Contains(GameMenu.Tr(code,"menu.pad.open.help")),code + ": its help");
            shell.RowChoose(id,2);
            need(GameMenu.ReadPadMenuOpen(shell.demoMouse) == 1 && GameMenu.ReadPad(shell.demoMouse).SequenceEqual(GameMenu.ReadPad(file))
                && shell.demoMouse.Contains("B = \"A\"" + nl + String.Join(nl,GameMenu.MenuOpenComment) + nl + "menu_open = \"guide\""),code + ": the choice written, the buttons kept");
            shell.demoMouse = GameMenu.WithPadMenuOpen(file,3);
            need(shell.RowDrawn(id).Now.At == 0,code + ": F10's choice shown");
            need(shell.SearchFor("shortcut").Contains(id) && (code != "fr" || shell.SearchFor("raccourci").Contains(id))
                && (code != "ru" || shell.SearchFor("сочетание").Contains(id) && shell.SearchFor("геймпад").Contains(id)),code + ": found by its keywords");
        }
        Console.WriteLine("padMenuOpen: the row in " + Locale.Codes.Length + " languages, its four choices, the file's way, a choice written with the buttons kept, F10's shown, its keywords");
    }
    internal static void SettingsSearchChecks(string root,string home) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("settingsSearch: " + what); };
        need(SearchMatches("prechargement",new[]{ "Préchargement des shaders" }) && SearchMatches("PRÉCH",new[]{ "Préchargement des shaders" }),"no case, no accents");
        need(!SearchMatches("chargement",new[]{ "Préchargement des shaders" }) && SearchMatches("shad",new[]{ "Préchargement des shaders" }),"from a word's start");
        need(SearchMatches("shader preload",new[]{ "Shader preload" }) && !SearchMatches("shader zzz",new[]{ "Shader preload" }),"every word");
        need(SearchMatches("",new[]{ "x" }) && !SearchMatches("x",new string[0]),"empty query, no text");
        need(OpensSearch(true,System.Windows.Input.Key.F,null,false) && OpensSearch(false,System.Windows.Input.Key.None,"/",false),"Ctrl+F and / open it");
        need(!OpensSearch(false,System.Windows.Input.Key.A,"a",false) && !OpensSearch(false,System.Windows.Input.Key.None,"/",true) && !OpensSearch(true,System.Windows.Input.Key.K,null,false),
            "never a letter, nor / in a text field, nor another shortcut");
        var p = new Preferences { onboarded = true, language = "fr" };
        var shell = new Shell(home,p,false);
        shell.page = "settings";
        shell.SettingsPage();
        need(shell.settingsSearch != null && shell.settingsTabs != null && LogicalAll<System.Windows.Controls.RadioButton>(shell.settingsTabs).Count() == shell.Sections().Count,"the field and the list of pages");
        shell.settingsSearch.Text = "preload";
        string preload = shell.T("preload");
        Func<int> chosen = () => LogicalAll<System.Windows.Controls.RadioButton>(shell.settingsTabs).Count(t => t.IsChecked == true);
        need(shell.SearchFound().Contains(preload) && chosen() == 0,"English words, no page chosen");
        shell.settingsSearch.Text = "précompilation";
        need(shell.SearchFound().Contains(preload),"its keywords");
        shell.settingsSearch.Text = "zzzzqq";
        need(shell.SearchFound().Count == 0 && shell.searchNone.Visibility == System.Windows.Visibility.Visible,"nothing found: said");
        need(shell.SearchEscape() == "cleared" && shell.settingsSearch.Text == "" && chosen() == 1,"Esc clears");
        need(shell.SearchEscape() == "closed","a second Esc closes");
        var sync = GameMenu.Settings.First(x => x.Key == "sync_interval");
        need(SearchMatches("vsync",shell.SearchTexts(GameMenu.Label(sync,"fr",false),null,"sync_interval"))
            && SearchMatches("synchronisation verticale",shell.SearchTexts(GameMenu.Label(sync,"fr",false),null,"sync_interval")),"a setting's keywords, French and English");
        need(SearchMatches("curseur",shell.SearchTexts(GameMenu.Tr("fr","menu.mouse"),null,null)) && SearchMatches("wasd",shell.SearchTexts(GameMenu.Tr("fr","menu.keys.layout"),null,null)),
            "a row's keywords by its label's key");
        Console.WriteLine("settingsSearch: accents, case, word starts, English, keywords (the menu's too), nothing found, Ctrl+F and / only, Esc clears then closes");
    }
    internal static void PageNetChecks(string root,string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("pageNet: " + what); };
        string title = Path.Combine(root,"title"); Directory.CreateDirectory(title);
        File.WriteAllText(Path.Combine(title,"MicrosoftGame.config"),
            "<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(Path.Combine(title,"title.exe"),"a stand-in, not a title");
        File.WriteAllText(Path.Combine(home,"session.log"),"2026-12-08T22:31:02Z Session started | profile=Automatic\n2026-12-08T22:34:5");
        File.WriteAllText(Path.Combine(home,"launcher.log"),"2026-12-08T22:34:58Z Session exit code ");
        File.WriteAllText(Path.Combine(home,"hardware.json"),"{\"gpus\":[{\"name\":\"NVIDIA GeForce RTX 3070\",\"vram\":85899");
        File.WriteAllText(Path.Combine(home,"latest-release.json"),"{\"tag_name\":\"v0.3.1-te");
        File.WriteAllText(Path.Combine(home,"notices-shown.json"),"{\"vram\":");
        string measured = Path.Combine(home,MeasuredSession.Folder,"20261208-222000"); Directory.CreateDirectory(measured);
        File.WriteAllText(Path.Combine(measured,MeasuredSession.Lines),"{\"t\":0.0,\"fps\":61.2}\n{\"t\":1.0,\"fp");
        File.WriteAllText(Path.Combine(measured,MeasuredSession.Frames),"frame,ms\n1,16.6\n2,");
        string run = Path.Combine(Benchmark.Runs(home),"20261208-221000"); Directory.CreateDirectory(run);
        File.WriteAllText(Path.Combine(run,"results.json"),"{\"schema\":1,\"passes\":[{\"fps\":4");
        File.WriteAllText(Path.Combine(run,"scenario.jsonl"),"{\"t\":0");
        File.WriteAllText(Path.Combine(home,"crash-20261208-223000.txt"),"cause: device-removed\ncode: 0x887A");
        var p = new Preferences { onboarded = true, language = "en", console = "series-s",
            streamBudget = 4000, cardBudget = 8192, cardDiagnostics = true, sessionLog = true };
        var shell = new Shell(home,p,false);
        var g = shell.AddGame(Path.Combine(title,"title.exe"));
        g.shaders = "ready"; g.pipelines = 6977; g.prepared = 6977;
        string titleHome = shell.TitleHome(g);
        File.WriteAllText(Path.Combine(titleHome,GraphicsSettings.FileName),"{\"upscaler\":\"dlss\",\"dlss_mode\":\"bal");
        File.WriteAllText(Path.Combine(titleHome,OverlayKey.FileName),"[overlay]\nkey = \"Ins");
        var machine = Hardware.Sample();
        machine.gpus[0].name = "NVIDIA GeForce RTX 3070"; machine.gpus[0].vram = 8L << 30; machine.gpus[0].budget = 7L << 30; machine.gpus[0].cpu_visible = 256L << 20;
        shell.hardware = machine;
        need(machine.Preferred.Rebar == false,"the 8 GB card's Resizable BAR measured off");
        Func<System.Windows.DependencyObject,List<string>> words = top => {
            var found = new List<string>(); var todo = new Stack<object>(); todo.Push(top);
            while (todo.Count > 0) {
                object o = todo.Pop();
                var t = o as System.Windows.Controls.TextBlock; if (t != null) found.Add(t.Text);
                var box = o as System.Windows.Controls.TextBox; if (box != null) found.Add(box.Text);
                var d = o as System.Windows.DependencyObject;
                if (d != null) foreach (object c in System.Windows.LogicalTreeHelper.GetChildren(d)) todo.Push(c);
            }
            return found;
        };
        Action<System.Windows.FrameworkElement> layOut = e => {
            foreach (double width in new[]{ 760.0, 1280.4, 1900.0, 2600.0 }) {
                e.Measure(new System.Windows.Size(width,1000)); e.Arrange(new System.Windows.Rect(0,0,width,1000));
            }
        };
        Func<string> why = () => shell.lastPageFailure == null ? "" : ": " + shell.lastPageFailure.GetType().Name + ": " + shell.lastPageFailure.Message;
        foreach (string page in new[]{ "library", "news", "help", "settings", "details:overview", "details:settings", "details:mods" }) {
            shell.lastPageFailure = null;
            shell.page = page.Split(':')[0]; shell.current = g;
            if (page.StartsWith("details:")) shell.detailsTab = page.Substring(8);
            shell.RenderPage(false);
            layOut(shell.stage);
            need(shell.lastPageFailure == null,"the page " + page + " built and laid out" + why());
        }
        foreach (string which in new[]{ "general", "pc", "storage", "updates", "privacy", "agents", "about" }) {
            shell.lastPageFailure = null;
            var panel = new Columns();
            shell.BuildSection(which,panel);
            layOut(panel);
            need(shell.lastPageFailure == null && panel.Children.Count > 0,"the section " + which + " built and laid out" + why());
        }
        shell.page = "settings"; shell.section = "general"; shell.current = null;
        shell.RenderPage(false);
        need(words(shell.stage).Contains(shell.T("theme")),"General's « Theme » shown");
        string log = Path.Combine(home,"launcher.log");
        LogFiles.CrashFolder = home;
        try {
            FailProbe = name => name == "section:general";
            try {
                shell.lastPageFailure = null;
                shell.RenderPage(false);
                layOut(shell.stage);
                var said = words(shell.stage);
                need(shell.lastPageFailure != null && said.Contains(shell.T("theme")) && said.Contains(shell.T("cardFailed")) && said.Contains(shell.T("failedLogged")),
                    "the section's cards kept, its error said");
                need(File.ReadAllText(log).Contains("Page failed (settings section general): InvalidOperationException"),"the section's failure in launcher.log");
            } finally { FailProbe = null; }
            FailProbe = name => name == "page:news";
            try {
                shell.lastPageFailure = null; shell.page = "news";
                shell.RenderPage(false);
                layOut(shell.stage);
                need(shell.lastPageFailure != null && words(shell.stage).Contains(shell.T("pageFailed")) && File.ReadAllText(log).Contains("Page failed (page news)"),"the page's error in its place");
            } finally { FailProbe = null; }
            System.Windows.Controls.Button retry = null;
            var walk = new Stack<object>(); walk.Push(shell.stage);
            while (walk.Count > 0 && retry == null) {
                object o = walk.Pop();
                var b = o as System.Windows.Controls.Button;
                if (b != null && System.Windows.Automation.AutomationProperties.GetName(b) == shell.T("pageRetry")) retry = b;
                var d = o as System.Windows.DependencyObject;
                if (d != null) foreach (object c in System.Windows.LogicalTreeHelper.GetChildren(d)) walk.Push(c);
            }
            need(retry != null,"Try again offered");
            shell.lastPageFailure = null;
            retry.RaiseEvent(new System.Windows.RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
            need(shell.lastPageFailure == null && !words(shell.stage).Contains(shell.T("pageFailed")),"Try again builds the page");
            need(shell.ShowPageError(new InvalidOperationException("a layout")) && words(shell.stage).Contains(shell.T("pageFailed"))
                && File.ReadAllText(log).Contains("Page failed (window, page news): InvalidOperationException: a layout"),"a failure of the window in the page's place");
        } finally { LogFiles.CrashFolder = null; }
        Console.WriteLine("pageNet: every page and section with a player's profile over a cut session; a failing section keeps its cards, a failing page says it in its place and in launcher.log");
    }
    internal static void DlssFgRtx2030RowChecks(string root,string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("dlssFgRtx2030: " + what); };
        bool unlocked = MfgUnlocker.Forced(Environment.GetEnvironmentVariable(DlssFgRtx2030.Env)) == null;
        const string id = "dlss_fg_rtx2030", mfg = "mfg_unlocker", generation = "frame_generation", generator = "frame_generator";
        foreach (string code in new[]{"fr","en","ru"}) {
            var shell = SettingsWindow(home,code);
            string caption = shell.M(DlssFgRtx2030.MenuKey);
            Action<string,int,string,string> build = (gpu,vendor,tier,state) => {
                shell.hardware = Hardware.Sample();
                shell.hardware.gpus[0].name = gpu; shell.hardware.gpus[0].vendor = vendor; shell.hardware.gpus[0].vram = 8L << 30;
                shell.demoCapabilities = tier == null ? null : Files.Json.Deserialize<Dictionary<string,object>>(Demo.RouteCapabilities(tier,state,state == "failed" ? "sr_failed" : null));
                var g = GraphicsSettings.Defaults(); g.Upscaler = "dlss"; g.FrameGeneration = "2x"; DlssFgRtx2030.Set(g,true);
                shell.demoGraphics = g;
                shell.RowDrawn(id);
            };
            Func<string,bool> shown = row => shell.pane.Rows.ContainsKey(row);
            Func<string,List<string>> said = row => shell.pane.Rows[row].Now.Notes;
            Func<bool> experimental = () => shell.pane.Rows[generation].Now.Flag == shell.T("fgExperimental");
            Func<bool> noDlssLine = () => said(generation).Any(t => t.StartsWith(shell.T("fgNoDlssStreamline"),StringComparison.Ordinal));
            foreach (var gpu in new[]{"NVIDIA GeForce RTX 3070","NVIDIA GeForce RTX 2070 SUPER","NVIDIA RTX A4000"}) {
                build(gpu,0x10de,null,null);
                need(shown(id) && !shown(mfg),code + ": the row on an " + gpu + ", the RTX 40's not");
            }
            foreach (var other in new Dictionary<string,int> { {"NVIDIA GeForce RTX 4070",0x10de}, {"NVIDIA GeForce RTX 5080",0x10de}, {"AMD Radeon RX 7900 XTX",0x1002},
                    {"Intel Arc A770",0x8086}, {"NVIDIA GeForce GTX 1660",0x10de} }) {
                build(other.Key,other.Value,null,null);
                need(!shown(id),code + ": no row on an " + other.Key);
            }
            build("NVIDIA GeForce RTX 4070",0x10de,null,null);
            need(shown(mfg),code + ": the RTX 40's own row on an RTX 4070");
            build("NVIDIA GeForce RTX 4070",0x10de,"rtx30","off");
            need(shown(id) == !AdapterSettings.Enabled,code + ": RTX 4070 with an older RTX 30 report");
            foreach (var tier in new[]{"rtx40","rtx50","amd"}) {
                build("NVIDIA GeForce RTX 3070",0x10de,tier,"off");
                need(shown(id) == AdapterSettings.Enabled,code + ": RTX 3070 with an older " + tier + " report");
            }

            build("NVIDIA GeForce RTX 3070",0x10de,"rtx30","on");
            need(shown(id) && !shown(mfg),code + ": the row after a game that took it, the RTX 40's not");
            var now = shell.pane.Rows[id].Now;
            need(now.Label == WithoutAside(caption) && now.When == SettingRow.Next && now.Flag != null,code + ": F10's name, its flag, the next start (" + now.Label + ")");
            need(shell.RowSaid(id).Contains(shell.M(DlssFgRtx2030.MenuKey + ".help")),code + ": F10's line");
            string failedLine = shell.T("dlssFg2030Failed",shell.T("dlssFg2030WhySr"));
            need(!said(id).Contains(failedLine) && now.At == 1 && now.Free == unlocked,code + ": no failure said, its switch on");
            need(shell.pane.Rows[generation].Now.Value == "\u00D72" && experimental(),code + ": x2 chosen, said experimental");
            need(!shown(generator) || shell.pane.Rows[generator].Now.Value == GameMenu.Choice("dlss",code),code + ": DLSS takes it");
            need(!noDlssLine(),code + ": no line of DLSS frame generation missing");
            if (unlocked) {
                shell.RowChoose(id,0);
                need(!DlssFgRtx2030.On(shell.demoGraphics) && shell.demoGraphics.Field(DlssFgRtx2030.Field) is bool,code + ": off written as false");
                need(!experimental() && shell.pane.Rows[generation].Now.Value == "\u00D72" && noDlssLine() && shell.pane.Rows[id].Now.At == 0,
                    code + ": off, x2 as on these cards, with their line");
            }

            build("NVIDIA GeForce RTX 3070",0x10de,"rtx30","failed");
            need(shown(id) && said(id).Contains(failedLine),code + ": the line after a game that let it go (" + String.Join(" | ",said(id)) + ")");
            need(shell.pane.Rows[id].Now.At == 1 && DlssFgRtx2030.On(shell.demoGraphics) && noDlssLine() && !shown(mfg) && !experimental(),
                code + ": the switch still on, DLSS frame generation not there, the RTX 40's row not either");

            build("NVIDIA GeForce RTX 3070",0x10de,null,null);
            foreach (string query in new[]{"streamline","rtx 30","unofficial dlss",code == "fr" ? "officielle" : code == "ru" ? "неофициально" : "frame generation"})
                need(shell.SearchFor(query).Contains(id),code + ": found by \"" + query + "\" (" + String.Join(" | ",shell.pane.Found.Keys) + ")");
            build("NVIDIA GeForce RTX 4070",0x10de,null,null);
            need(!shell.SearchFor("streamline").Contains(id),code + ": not found on an RTX 40");
        }

        var prefs = new Preferences { onboarded = true, language = "en" };
        var window = new Shell(home,prefs,true);
        var entry = prefs.library[0];
        string title = Path.Combine(root,"fg2030-title");
        var file = GraphicsSettings.Ensure(title,"en"); DlssFgRtx2030.Set(file,true); file.Save(title,"launcher");
        var journal = new JournalSession();
        journal.Push("mfg unlocker   loading MFG Unlocker 1.7.3 (unofficial) on this rtx30: mfg-unlocker\\MFGUnlocker.dll, its menu on F24, no log file of its own");
        need(journal.MfgAsked && journal.SceneAt == null,"the engine's line read");
        foreach (var gpu in new[]{"NVIDIA GeForce RTX 3070","NVIDIA GeForce RTX 2060"}) {
            window.hardware = Hardware.Sample(); window.hardware.gpus[0].name = gpu;
            var stop = new Crash { Game = entry, Code = 1, EngineCode = 3, Duration = TimeSpan.FromSeconds(20) };
            window.MfgFallBack(stop,title,true,false,journal,DateTime.UtcNow.AddSeconds(-20));
            var after = GraphicsSettings.Load(title);
            need(stop.MfgFallback == null && entry.mfgFallback == null && MfgUnlocker.ByDefault(after) && DlssFgRtx2030.On(after),"nothing turned off after a stop on an " + gpu);
        }
        window.hardware = Hardware.Sample(); window.hardware.gpus[0].name = "NVIDIA GeForce RTX 4070";
        var stopped = new Crash { Game = entry, Code = 1, EngineCode = 3, Duration = TimeSpan.FromSeconds(20) };
        window.MfgFallBack(stopped,title,true,false,journal,DateTime.UtcNow.AddSeconds(-20));
        need(stopped.MfgFallback == "before_world" && !MfgUnlocker.On(GraphicsSettings.Load(title)) && DlssFgRtx2030.On(GraphicsSettings.Load(title)),
            "the RTX 40's fallback still there, this option untouched");
        entry.mfgFallback = null;
    }
    internal static void OutdatedChecks(string root,string home) {
        UiContext();
        string title = Path.Combine(root,"title"); Directory.CreateDirectory(title);
        File.WriteAllText(Path.Combine(title,"MicrosoftGame.config"),
            "<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(Path.Combine(title,"title.exe"),"a stand-in, not a title");
        Func<bool,string,string> say = (ok,what) => { if (!ok) throw new InvalidOperationException("outdatedNotice: " + what); return what; };
        var p = new Preferences { onboarded = true, language = "en" };
        var shell = new Shell(home,p,false);
        var g = shell.AddGame(Path.Combine(title,"title.exe"));
        string key = Product.Build().cache_digest;
        say(key == "cache-key-2","the stand-in package's key: " + (key ?? "none"));
        g.shaders = "ready"; g.shaderBuild = "engine-a"; g.shaderCache = key;
        say(shell.Outdated(null).Count == 0 && g.shaders == "ready","same key, another engine build: no notice");
        foreach (string by in new[]{ "engine-b", null }) {
            g.shaderCache = null; g.shaderBuild = by;
            say(shell.Outdated(null).Count == 0 && g.shaders == "ready" && g.shaderCache == key,"no key recorded, prepared by " + (by == null ? "a build not recorded" : "this very build") + ": takes it, no notice");
        }
        g.shaderCache = null; g.shaderBuild = "engine-a";
        say(shell.Outdated(null).Count == 1 && g.shaders == "needed" && g.staleBy == "engine" && g.shaderCache == null,"prepared by a version without a key: to prepare again");
        g.shaders = "ready"; g.staleBy = null; g.shaderCache = "cache-key-1";
        var games = shell.Outdated(null);
        say(games.Count == 1 && games[0] == g && g.shaders == "needed","another key: the game to prepare again");
        var asked = new List<GameEntry>();
        WarmProbe = x => asked.Add(x);
        try {
            shell.ReportOutdated(games,false);
            say(shell.outdatedPrepare != null,"the notice has its button");
            shell.outdatedPrepare.RaiseEvent(new System.Windows.RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
            say(asked.Count == 1 && asked[0] == g,"the button starts that game's preparation (" + asked.Count + ")");
            say(shell.page == "details" && shell.current == g,"the button opens the game's shaders (" + shell.page + ")");
        } finally { WarmProbe = null; }
        Console.WriteLine("outdatedNotice: the same key or a key taken from this very build, no notice; a version without a key or another key, notice and preparation");
    }
    internal static void AliasShareWarnChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("aliasShareWarn: " + what); };
        Func<long,Gpu> card = bytes => new Gpu { name = "NVIDIA GeForce RTX 5080", vendor = 0x10de, vram = bytes };
        need(AliasShareWarned(card(16L << 30),"on") && AliasShareWarned(card(15995L << 20),"on") && AliasShareWarned(card(24L << 30),"on"),"on, 16 GB or more: the line");
        need(!AliasShareWarned(card(16L << 30),"auto") && !AliasShareWarned(card(16L << 30),"off") && !AliasShareWarned(card(16L << 30),null),"Auto or off on 16 GB: no line");
        need(!AliasShareWarned(card(12L << 30),"on") && !AliasShareWarned(card(8L << 30),"on") && !AliasShareWarned(card(0),"on") && !AliasShareWarned(null,"on"),
            "on under 16 GB or on a card unknown: no line");
        foreach (string code in Locale.Codes) {
            var menu = GameMenu.Texts(code);
            string help;
            need(menu.TryGetValue("panel.help.alias_share",out help) && help.Contains("16") && (code == "en" || help != GameMenu.Texts("en")["panel.help.alias_share"]),
                code + ": the row's help, with 16");
            need(code != "fr" || help.Contains(" ;") && help.Contains(" :") && !help.Contains(" ;") && !help.Contains(" :"),code + ": the help's spaces before ; and :");
            var l = new Locale(code,code);
            string warn;
            need(l.Strings.TryGetValue("aliasShareWarn",out warn) && warn.Contains("16") && warn.Contains("{0}") && warn.Contains("{1}")
                && (code == "en" || warn != new Locale("en","en").Strings["aliasShareWarn"]),code + ": the line's text");
        }
        int pages = 0;
        foreach (string code in Locale.Codes) {
            var shell = SettingsWindow(home,code);
            var names = new[]{"off","on","menu.sw.auto"}.Select(shell.M).ToArray();
            string line = shell.T("aliasShareWarn",names[1],names[2]);
            need(line.Contains(names[1]) && line.Contains(names[2]) && !line.Contains("{"),code + ": the line names On and Auto");
            Action<long,string> build = (bytes,chosen) => {
                shell.hardware = Hardware.Sample(); shell.hardware.gpus[0].vram = bytes;
                shell.demoGraphics = GraphicsSettings.Defaults(); shell.demoGraphics.SetField("alias_share",chosen);
                pages++;
            };
            Action<string,bool> lineSaid = (where,wanted) => {
                bool said = shell.RowSaid("alias_share").Contains(line);
                need(said == wanted && (shell.RowNow("alias_share").Warn == line) == wanted,code + " " + where + ": " + (wanted ? "the line in the row's help" : "no line"));
            };
            Action<int> pick = i => {
                var row = shell.RowDrawn("alias_share");
                need(row.Now.Labels.SequenceEqual(names),code + ": the row's three choices (" + String.Join(" | ",row.Now.Labels) + ")");
                shell.ChooseDrawn(row,i);
                pages++;
            };
            build(16L << 30,"on");
            need(shell.RowNow("alias_share").Value == names[1],code + ": On chosen");
            lineSaid("16 GB on",true);
            pick(2);
            need(shell.demoGraphics.Field("alias_share") == null,code + ": Auto written");
            lineSaid("16 GB, Auto taken",false);
            pick(0);
            need(Convert.ToString(shell.demoGraphics.Field("alias_share"),CultureInfo.InvariantCulture) == "off",code + ": Off written");
            lineSaid("16 GB, Off taken",false);
            pick(1);
            need(Convert.ToString(shell.demoGraphics.Field("alias_share"),CultureInfo.InvariantCulture) == "on",code + ": On written");
            lineSaid("16 GB, On taken again",true);
            build(16L << 30,null);
            lineSaid("16 GB Auto",false);
            build(16L << 30,"off");
            lineSaid("16 GB off",false);
            build(8L << 30,"on");
            lineSaid("8 GB on",false);
            pick(2); pick(1);
            lineSaid("8 GB, On taken again",false);
            build(12L << 30,"on");
            lineSaid("12 GB on",false);
        }
        Console.WriteLine("aliasShareWarn: the line under \"Shared surface memory\" for On on a card of 16 GB or more only, gone with Auto or Off taken on the row and back with On;"
            + " none on 8 and 12 GB; the help (with 16) and the line in " + Locale.Codes.Length + " languages, each page in its own; " + pages + " pages drawn");
    }
    internal static void UpscalerPageChecks(string root,string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("upscalerPage: " + what); };

        string game = Path.Combine(root,"upscaler-page"); Directory.CreateDirectory(game);
        string path = GraphicsSettings.PathIn(game);
        Action<Dictionary<string,object>> write = d => File.WriteAllText(path,Files.Json.Serialize(d));
        Func<Dictionary<string,object>> read = () => Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
        Func<object,Dictionary<string,object>> custom = scale => new Dictionary<string,object> { {"format",GraphicsSettings.Format}, {"version",1},
            {"upscaler","dlss"}, {"dlss_mode","custom"}, {"render_scale",scale} };
        need(GraphicsSettings.RenderScaleLeast == 33,"the custom part from 33 %");
        foreach (int taken in new[]{ 33, 40, 100 }) {
            write(custom(taken));
            need(GraphicsSettings.Load(game).RenderScale == taken,"render_scale " + taken + " taken");
        }
        foreach (object left in new object[]{ 32, 101, 40.5 }) {
            write(custom(left));
            need(GraphicsSettings.Load(game).RenderScale == null,"render_scale " + Convert.ToString(left,CultureInfo.InvariantCulture) + " set aside");
        }
        Func<string,object,bool> shared = (key,value) => Presets.Refused(new Dictionary<string,object> { {key,value} }) == null;
        need(shared("render_scale",33) && shared("render_scale",40) && !shared("render_scale",32),"a shared preset's render_scale: 33 and 40 taken, 32 refused");
        need(GraphicsSettings.SharpenUpscalers.Select(u => GraphicsSettings.SharpenKey(u)).SequenceEqual(new[]{"sharpen_dlss","sharpen_fsr","sharpen_xess"})
            && GraphicsSettings.SharpenKey("off") == null && GraphicsSettings.SharpenKey("auto") == null,"a key kept for DLSS, FSR and XeSS, none for off or auto");
        foreach (string up in GraphicsSettings.SharpenUpscalers) {
            string key = GraphicsSettings.SharpenKey(up);
            need(shared(key,0) && shared(key,0.4) && shared(key,1) && !shared(key,1.5) && !shared(key,-0.1) && !shared(key,"0.4"),key + ": sharpen's bounds");
        }
        var forty = new Dictionary<string,object> { {"upscaler","fsr"}, {"dlss_mode","custom"}, {"render_scale",40}, {"sharpen",0.5},
            {"sharpen_dlss",0.2}, {"sharpen_fsr",0.5}, {"sharpen_xess",0.8} };
        var back = Presets.Import(Presets.Export(new Presets.Preset { Name = "Forty", Settings = forty }));
        need(Convert.ToInt32(back.Settings["render_scale"]) == 40 && new[]{"sharpen_dlss","sharpen_fsr","sharpen_xess"}.All(back.Settings.ContainsKey),
            "a preset at 40 % with the kept strengths, shared and read back");

        need(GraphicsSettings.Sharpens.Length == 11 && GraphicsSettings.Sharpens[0] == 0 && GraphicsSettings.Sharpens[10] == 1,"eleven steps, 0 to 1 in the file");
        need(!GraphicsSettings.SharpenShown("off") && GraphicsSettings.SharpenShown("dlss") && GraphicsSettings.SharpenShown("fsr") && GraphicsSettings.SharpenShown("auto"),
            "the sharpening hidden with the title's own upscaler only");
        File.Delete(path);
        var g = GraphicsSettings.Defaults();
        need(g.Upscaler == "dlss","DLSS by default");
        g.Sharpen = GraphicsSettings.Sharpens[3]; g.Save(game,"self-test");
        var json = read();
        need(Convert.ToDouble(json["sharpen"]) == 0.3 && Convert.ToDouble(json["sharpen_dlss"]) == 0.3 && !json.ContainsKey("sharpen_fsr"),"3 written 0.3, in force and kept for DLSS");
        g = GraphicsSettings.Load(game); g.ChooseUpscaler("fsr");
        need(g.Upscaler == "fsr" && Math.Abs(g.Sharpen - 0.3) < 1e-9,"FSR, none kept for it: the strength stays");
        g.Sharpen = GraphicsSettings.Sharpens[7]; g.Save(game,"self-test");
        json = read();
        need(Convert.ToDouble(json["sharpen"]) == 0.7 && Convert.ToDouble(json["sharpen_fsr"]) == 0.7 && Convert.ToDouble(json["sharpen_dlss"]) == 0.3,"FSR's 0.7, DLSS's 0.3 kept");
        g = GraphicsSettings.Load(game); g.ChooseUpscaler("dlss"); g.Save(game,"self-test");
        json = read();
        need((string)json["upscaler"] == "dlss" && Convert.ToDouble(json["sharpen"]) == 0.3,"back to DLSS: its 0.3 again");
        g = GraphicsSettings.Load(game); g.ChooseUpscaler("fsr");
        need(Math.Abs(g.Sharpen - 0.7) < 1e-9,"back to FSR: its 0.7 again");
        g.ChooseUpscaler("off");
        need(g.Upscaler == "off" && Math.Abs(g.Sharpen - 0.7) < 1e-9,"off: none kept for it, the strength stays");
        json = read(); json["sharpen_fsr"] = null; json["sharpen_xess"] = 0.5; json["sharpen_dlss"] = "x"; write(json);
        g = GraphicsSettings.Load(game); g.ChooseUpscaler("fsr"); g.Save(game,"self-test");
        json = read();
        need(g.Sharpen == 0 && json.ContainsKey("sharpen") && json["sharpen"] == null && json.ContainsKey("sharpen_fsr") && json["sharpen_fsr"] == null,"FSR's none kept: the default");
        need(Convert.ToDouble(json["sharpen_xess"]) == 0.5 && (string)json["sharpen_dlss"] == "x","XeSS's and the word kept as written");
        g.ChooseUpscaler("dlss");
        need(g.Upscaler == "dlss" && g.Sharpen == 0,"a word kept for DLSS: left alone");
        json = read(); json["sharpen_fsr"] = 0.35; json["sharpen"] = 0.6; write(json);
        g = GraphicsSettings.Load(game); g.ChooseUpscaler("fsr"); g.Save(game,"self-test");
        json = read();
        need(g.Sharpen == 0 && json["sharpen"] == null && json["sharpen_fsr"] == null,"a strength kept off F10's steps: the default, as F10 gives it");

        var at75 = GraphicsSettings.RenderSize(2560,1440,75);
        need(at75[0] == 1920 && at75[1] == 1080,"75 % of 2560 x 1440: 1920 x 1080");
        need(GraphicsSettings.FullSizeKey("dlss") == "choice.dlaa" && GraphicsSettings.FullSizeKey("auto") == "choice.dlaa" && GraphicsSettings.FullSizeKey("fsr") == "choice.native_aa"
            && GraphicsSettings.FullSizeKey("xess") == "choice.native_aa" && GraphicsSettings.FullSizeKey("off") == "choice.native_aa","DLAA under DLSS and the default, native AA otherwise");
        var natives = new Dictionary<string,string> { {"zh-CN","原生抗锯齿"}, {"pl","Natywne AA"}, {"en","Native AA"}, {"fr","AA natif"}, {"de","Natives AA"}, {"es","AA nativo"}, {"it","AA nativo"}, {"pt-BR","AA nativo"},
            {"ru","Нативное AA"} };
        need(Locale.Codes.All(natives.ContainsKey),"native AA in every language");
        foreach (string code in Locale.Codes) {
            var menu = GameMenu.Texts(code);
            string said;
            need(menu.TryGetValue("choice.native_aa",out said) && said == natives[code],code + ": choice.native_aa, the engine's text (" + said + ")");
            need(menu.ContainsKey("choice.dlaa") && menu["choice.dlaa"].Length > 0 && menu["choice.dlaa"] != said,code + ": DLAA's own name beside it");
        }

        int pages = 0;
        foreach (string code in Locale.Codes) {
            var shell = SettingsWindow(home,code);
            need(shell.locale.Code == code,code + ": the page runs in " + shell.locale.Code);
            const string upscaler = "upscaler", mode = "upscaler_mode", part = "render_scale", sharpen = "upscaler_sharpening", own = "scaling_mode", model = "dlss_preset", generation = "frame_generation",
                generator = "frame_generator", reflex = "reflex", rr = "dlss_rr";
            string dlaaName = GameMenu.Choice("dlaa",code), nativeName = GameMenu.Tr(code,"choice.native_aa");
            Func<string,GraphicsSettings,List<string>> build = (what,settings) => {
                shell.hardware = Hardware.Sample(); shell.demoCapabilities = null;
                shell.demoGraphics = settings;
                pages++;
                return shell.RowsShown("graphics");
            };
            Action<string,List<string>,string[]> inOrder = (what,list,names) => {
                var at = names.Select(n => list.IndexOf(n)).ToList();
                bool ok = at.All(i => i >= 0) && Enumerable.Range(1,at.Count - 1).All(i => at[i] > at[i - 1]);
                need(ok,code + " " + what + ": " + String.Join(" < ",names) + " (" + String.Join(" | ",list) + ")");
            };
            Func<string,string[]> choices = id => shell.RowNow(id).Labels;
            Func<int> strength = () => { var row = shell.RowNow(sharpen); return row == null ? -1 : row.At == 0 ? 0 : (row.At - 1) % 10 + 1; };

            bool reconstruction = Environment.GetEnvironmentVariable("COROQ_DLSS_RR_UI") != "0";
            var dlss = GraphicsSettings.Defaults(); dlss.Upscaler = "dlss"; dlss.DlssMode = "quality"; dlss.FrameGeneration = "2x";
            dlss.Sharpen = GraphicsSettings.Sharpens[3];
            var o = build("DLSS",dlss);
            inOrder("DLSS",o,new[]{upscaler,mode,sharpen,model});
            need(o.IndexOf(upscaler) + 1 == o.IndexOf(mode) && o.Contains(generation) && o.Contains(reflex) && o.Contains(rr) == reconstruction,code + " DLSS: its rows (" + String.Join(" | ",o) + ")");
            need(!o.Contains(part) && !o.Contains(own),code + " DLSS: neither the custom part nor the title's scale");
            need(choices(mode).Contains(dlaaName) && !choices(mode).Contains(nativeName),code + " DLSS: the full size named " + dlaaName);
            need(strength() == 3 && shell.RowNow(sharpen).Value.EndsWith("3",StringComparison.Ordinal),code + " DLSS: 0.3 shown 3 (" + shell.RowNow(sharpen).Value + ")");

            var ups = choices(upscaler);
            need(ups.Length == 4 && ups[0] == shell.M("off") && ups[3] == "XeSS",code + ": the upscaler's four choices, XeSS last");
            shell.RowChoose(upscaler,2); pages++;
            need(shell.demoGraphics.Upscaler == "fsr" && Math.Abs(shell.demoGraphics.Sharpen - 0.3) < 1e-9,code + ": FSR picked, the strength kept");
            o = shell.RowsShown("graphics");
            inOrder("FSR",o,new[]{upscaler,mode,sharpen});
            need(!o.Contains(model) && !o.Contains(rr),code + " FSR: no DLSS model or reconstruction");
            need(choices(mode).Contains(nativeName) && !choices(mode).Contains(dlaaName),code + " FSR: the full size named " + nativeName);
            shell.demoGraphics.Sharpen = GraphicsSettings.Sharpens[7];
            need(strength() == 7,code + " FSR: 0.7 shown 7");
            shell.RowChoose(upscaler,1); pages++;
            need(shell.demoGraphics.Upscaler == "dlss" && Math.Abs(shell.demoGraphics.Sharpen - 0.3) < 1e-9 && strength() == 3,code + ": DLSS picked again, its 3 again");
            shell.RowChoose(upscaler,2); pages++;
            need(shell.demoGraphics.Upscaler == "fsr" && Math.Abs(shell.demoGraphics.Sharpen - 0.7) < 1e-9 && strength() == 7,code + ": FSR picked again, its 7 again");

            shell.RowChoose(upscaler,0); pages++;
            need(shell.demoGraphics.Upscaler == "off" && strength() == -1,code + " off: the sharpening hidden");
            o = shell.RowsShown("graphics");
            need(!o.Contains(sharpen) && !o.Contains(mode) && !o.Contains(model) && !o.Contains(rr) && o.Contains(own),code + " off: the title's scale, no sharpening or DLSS controls (" + String.Join(" | ",o) + ")");

            var mine = GraphicsSettings.Defaults(); mine.Upscaler = "dlss"; mine.DlssMode = "custom"; mine.RenderScale = 75; mine.Resolution = "2560x1440";
            OutputShapes.SetShape(mine,"16:9");
            o = build("custom",mine);
            inOrder("custom",o,new[]{upscaler,mode,part,sharpen,model});
            var scale = shell.RowNow(part);
            need(scale.Kind == RowKind.Slide && scale.Labels.Length == 68 && scale.Value == shell.Percent(75) && scale.Labels[0] == shell.Percent(33) && scale.Labels[67] == shell.Percent(100),
                code + " custom: a slider from 33 to 100, at 75");
            need(scale.Facts.Any(f => f[0] == shell.Percent(75) && f[1].Contains("1920")),code + " custom: the size drawn (" + String.Join(" | ",scale.Facts.Select(f => f[0] + " " + f[1])) + ")");
            need(shell.RowNow(mode).Value == GameMenu.Choice("custom",code),code + " custom: Custom chosen");
        }
        Console.WriteLine("upscalerPage: render_scale from 33 (32 set aside, 40 taken, in graphics.json and shared presets), sharpen_dlss/fsr/xess within sharpen's bounds;"
            + " the sharpening 0 to 10 on the row, 0 to 1 in the file, kept by upscaler and given back on the row; the custom part from 33 to 100 with its size;"
            + " DLAA under DLSS, native AA under FSR; the rows of each upscaler, in " + Locale.Codes.Length + " languages; " + pages + " pages drawn");
    }
}
}
