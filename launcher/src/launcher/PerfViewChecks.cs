// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Documents;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    static BenchRecord FlownRun(string folder,string asked,params double?[] zones) {
        return new BenchRecord { Folder = folder, At = new DateTime(2026,12,21,19,0,0,DateTimeKind.Utc), Status = "complete", Fps = zones.Average(), Low1 = 30, Generated = 0, Route = Benchmark.DefaultRoute, Zones = zones,
            Settings = new Dictionary<string,object> { {"upscaler","off"}, {"frame_generation","2x"}, {"route",Benchmark.DefaultRoute}, {"zones",asked}, {"gpu","NVIDIA GeForce RTX 5080"}, {"gpu_driver","32.0.16.2114"} } };
    }
    static void PerfZoneChecks(string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("perfViews (zones): " + what); };
        var shell = PerfShell(home,"en");
        var en = shell.locale;
        BenchRecord whole = FlownRun("whole",null,50,40,45,52,47), one = FlownRun("one","2",null,44,null,null,null), two = FlownRun("two","1,2",51,43,null,null,null);
        var names = Enumerable.Range(1,5).Select(n => shell.ZoneName(shell.RouteFor(one),n)).ToArray();
        need(whole.Asked == null && one.Asked.SequenceEqual(new[]{ 2 }) && two.Asked.SequenceEqual(new[]{ 1, 2 }) && FlownRun("odd","x",50).Asked == null,"the zones asked for");
        need(shell.SetupWords(whole) == "TAA ×2" && shell.SetupWords(one) == names[1] + ", TAA ×2" && shell.SetupWords(two) == en.T("perfZones",2) + ", TAA ×2","named in the row: " + shell.SetupWords(one));
        need(shell.SettingWords(whole,"zones") == en.T("perfZones",shell.RouteFor(whole).Zones.Length) && shell.SettingWords(one,"zones") == names[1],"named in Compare");
        need(shell.SettingWords(one,"gpu_driver") == "621.14","the driver's own number: " + shell.SettingWords(one,"gpu_driver"));

        var result = new Benchmark.Result { Overall = new Benchmark.Stats { Samples = 900, Fps = 44, P50 = 22, P99 = 40, Low1 = 30 } };
        for (int n = 1; n <= 5; n++) { result.Zones.Add(n == 2 ? result.Overall : null); result.Series.Add(n == 2 ? new double[]{ 21, 24, 22 } : null); }
        Func<BenchRecord,List<string>> chart = r => { var body = new StackPanel(); shell.FrameTimes(body,r,new RunDetail { Result = result, Route = shell.RouteFor(r) }); return LogicalTexts(body).ToList(); };
        List<string> alone = chart(one), both = chart(two);
        need(alone.Contains(names[1]) && !alone.Contains(names[0]) && !alone.Contains(en.T("perfNotMeasured")),"only the zone flown: " + String.Join(" | ",alone));
        need(both.Contains(names[0]) && both.Contains(names[1]) && !both.Contains(names[2]) && both.Count(t => t == en.T("perfNotMeasured")) == 1,"a zone asked for and not reached is said: " + String.Join(" | ",both));

        Func<BenchRecord,BenchRecord,List<string>> compared = (a,b) => LogicalAll<TextBlock>(shell.ComparedTable(a,b,new BenchPacing[2])).Select(PerfTextOf).ToList();
        var apart = compared(whole,one);
        need(apart.Contains(names[1]) && !apart.Contains(names[0]) && apart.Count(t => t.EndsWith("%",StringComparison.Ordinal)) == 1 && apart.Contains(shell.Signed(10)),"a change only for the zone both flew: " + String.Join(" | ",apart));
        var level = compared(whole,FlownRun("again",null,55,44,45,52,47));
        need(level.Count(t => t.EndsWith("%",StringComparison.Ordinal)) == 3,"the same zones: every change: " + String.Join(" | ",level));
        need(shell.RunWarnings(one,new RunDetail { Result = result }).SequenceEqual(new[]{ en.T("perfNoneGenerated") }),"generation on, nothing generated: said");
    }
    static void PerfLatencyChecks(string home) {
        var shell = new Shell(home,new Preferences { onboarded = true, language = "en" },true) { perfGame = new GameEntry { title = "Stand-in" } };
        foreach (var card in new[]{ new { Name = "NVIDIA GeForce RTX 5080", Vendor = 0x10de, Maker = (string)null, Said = "Reflex" },
                new { Name = "AMD Radeon RX 7800 XT", Vendor = 0x1002, Maker = LowLatency.AntiLag, Said = "AMD Anti-Lag 2" }, new { Name = "Intel Arc B580", Vendor = 0x8086, Maker = LowLatency.Xell, Said = "Intel XeLL" } }) {
            Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("perfViews (latency): " + card.Name + ": " + what); };
            shell.hardware = new Hardware { gpus = new[]{ new Gpu { name = card.Name, vendor = card.Vendor, vram = 12L << 30 } } };
            int runs = 0;
            Func<Action<GraphicsSettings>,Dictionary<string,object>> with = change => {
                string folder = Directory.CreateDirectory(Path.Combine(home,"latency-" + card.Vendor + "-" + ++runs)).FullName;
                var g = GraphicsSettings.Defaults(); g.Reflex = "on"; change(g); g.Save(folder,"self-test");
                shell.WriteBenchSettings(shell.perfGame,folder,false,false,GraphicsSettings.PathIn(folder));
                return Benchmark.ReadJson(Path.Combine(folder,Benchmark.SettingsFile));
            };
            Func<bool,string,Dictionary<string,object>> written = (asked,generation) => with(g => { g.VendorLatency = asked; g.FrameGeneration = generation; });
            if (card.Maker == null) GeForceLatencyChecks(shell,with,need);
            var first = written(false,"off"); var second = written(true,"off"); var made = written(false,"2x");
            need(first.Get("latency") as string == (card.Maker ?? LowLatency.Own) && first.Get("reflex") as string == (card.Maker == null ? "on" : "off") && second.Get("reflex") as string == "on",
                "written: " + first.Get("latency") + " " + first.Get("reflex") + ", asked for: " + second.Get("reflex"));
            need(made.Get("reflex") as string == "on" && made.Get("latency") as string == (card.Maker == LowLatency.Xell ? card.Maker : LowLatency.Own),
                "with frame generation: " + made.Get("latency") + " " + made.Get("reflex"));
            if (card.Maker == LowLatency.AntiLag) {
                LowLatency.OwnWaitForTests = false;
                try { var alone = written(false,"2x"); need(alone.Get("latency") as string == card.Maker && alone.Get("reflex") as string == "off","the engine's own wait off: " + alone.Get("latency") + " " + alone.Get("reflex")); }
                finally { LowLatency.OwnWaitForTests = null; }
            }
            var run = FlownRun("latency",null,50); run.Settings["gpu"] = card.Name; run.Settings["reflex"] = "on";
            var old = shell.SetupWords(run,new[]{"reflex"});
            need(old == (card.Maker == null ? "TAA ×2, Reflex on" : "TAA ×2") && (shell.SettingWords(run,"reflex") == null) == (card.Maker != null),"a run of an older launcher: " + old);
            if (card.Maker != null) run.Settings["latency"] = card.Maker;
            need(shell.LatencyName(run) == card.Said && shell.SetupWords(run,new[]{"reflex"}) == "TAA ×2, " + card.Said + " on","named: " + shell.SetupWords(run,new[]{"reflex"}));
            var own = FlownRun("latency-own",null,50); own.Settings["gpu"] = card.Name; own.Settings["reflex"] = "on"; own.Settings["latency"] = LowLatency.Own;
            need(shell.SetupWords(own,new[]{"reflex"}) == "TAA ×2, " + shell.M("menu.latency") + " " + LowLatency.OwnName && Varied(new[]{run,own}).Contains("reflex") && !Varied(new[]{own,own}).Contains("reflex"),
                "a run with each told apart: " + shell.SetupWords(own,new[]{"reflex"}));
            foreach (var pair in new[]{ new[]{ run, own }, new[]{ own, run } }) {
                var said = LogicalAll<TextBlock>(shell.ComparedTable(pair[0],pair[1],new BenchPacing[2])).Select(PerfTextOf).ToList();
                need(said.Contains(card.Said) && said.Contains(LowLatency.OwnName) && said.Contains(shell.T("on")) && !said.Contains(shell.T("perfNothingDiffers")),"compared: " + String.Join(" | ",said));
            }
            need(shell.DifferingSettings(own,own).Count == 0 && shell.DifferingSettings(run,run).Count == 0,"the same low latency differs from itself");
            own.Settings["reflex"] = "boost";
            need(shell.SettingWords(own,"reflex") == ProductNames.Product + " " + GameMenu.Choice("boost","en"),"the engine's own with Boost: " + shell.SettingWords(own,"reflex"));
            own.Settings["reflex"] = "off";
            need(shell.SettingWords(own,"reflex") == shell.T("off"),"the engine's own, off: " + shell.SettingWords(own,"reflex"));
            if (card.Maker == null) continue;
            LowLatency.OwnWaitForTests = true;
            try {
                var ours = written(false,"dynamic"); var makers = written(true,"dynamic");
                need(ours.Get("latency") as string == LowLatency.Own && ours.Get("reflex") as string == "on" && makers.Get("latency") as string == card.Maker && makers.Get("reflex") as string == "on",
                    "the engine's own beside it: " + ours.Get("latency") + " " + ours.Get("reflex") + ", " + makers.Get("latency") + " " + makers.Get("reflex"));
            } finally { LowLatency.OwnWaitForTests = null; }
        }
    }
    static void GeForceLatencyChecks(Shell shell,Func<Action<GraphicsSettings>,Dictionary<string,object>> with,Action<bool,string> need) {
        const string tearing = "COROQ_PRESENT_TEARING";
        string wait = Environment.GetEnvironmentVariable(LowLatency.OwnWaitSwitch), forced = Environment.GetEnvironmentVariable(tearing);
        Action<string,string,string,Action<GraphicsSettings>> told = (what,maker,level,change) => {
            var run = with(change);
            need(run.Get("latency") as string == maker && run.Get("reflex") as string == level,what + ": " + (run.Get("latency") ?? "Reflex") + " " + run.Get("reflex"));
        };
        try {
            foreach (string name in new[]{ LowLatency.OwnWaitSwitch, tearing }) Environment.SetEnvironmentVariable(name,null);
            told("no limit",LowLatency.Own,"on",g => { });
            told("Boost",LowLatency.Own,"boost",g => g.Reflex = "boost");
            told("Off",null,"off",g => g.Reflex = "off");
            told("a limit",null,"on",g => g.Cap = 60);
            told("the game's own rate",null,"on",g => g.Cap = 30);
            told("a limit for variable refresh",null,"on",g => g.FrameRateVrr = true);
            told("presents that wait for the screen",null,"on",g => g.AllowTearing(false));
            told("Off, FSR generating",LowLatency.Own,"on",g => { g.Reflex = "off"; g.FrameGeneration = "2x"; g.FrameGenerator = "fsr"; });
            told("Boost and a limit, FSR generating",LowLatency.Own,"boost",g => { g.Reflex = "boost"; g.Cap = 60; g.FrameGeneration = "2x"; g.FrameGenerator = "fsr"; });
            Environment.SetEnvironmentVariable(tearing,"0"); told(tearing + "=0",null,"on",g => { });
            Environment.SetEnvironmentVariable(tearing,"1"); told(tearing + "=1",LowLatency.Own,"on",g => g.AllowTearing(false));
            Environment.SetEnvironmentVariable(tearing,null);
            foreach (string value in new[]{ "frames", " Frames " }) {
                Environment.SetEnvironmentVariable(LowLatency.OwnWaitSwitch,value);
                told("the engine's wait with generated frames only",null,"on",g => { });
                told("the same, FSR generating",LowLatency.Own,"on",g => { g.FrameGeneration = "2x"; g.FrameGenerator = "fsr"; });
            }
            Environment.SetEnvironmentVariable(LowLatency.OwnWaitSwitch,"0");
            told("the engine's wait off",null,"on",g => { });
            told("the same, FSR generating",null,"on",g => { g.FrameGeneration = "2x"; g.FrameGenerator = "fsr"; });
            Environment.SetEnvironmentVariable(LowLatency.OwnWaitSwitch,null);
        } finally {
            Environment.SetEnvironmentVariable(LowLatency.OwnWaitSwitch,wait); Environment.SetEnvironmentVariable(tearing,forced);
        }
        Func<string,FrameGen,GraphicsSettings,string> ours = (generator,made,g) => { g.FrameGeneration = "2x"; g.FrameGenerator = generator; return OursForReflex(g,made) + " " + XessGenerates(g,made); };
        Func<Action<FrameGen>,FrameGen> offer = change => { var made = new FrameGen(); foreach (string g in FrameGen.Asked) { made.Available[g] = true; made.Accepts[g].Add("2x"); } change(made); return made; };
        string layer = ours("dlss",offer(m => m.RtxSeries = 50),GraphicsSettings.Defaults()), route = ours("dlss",offer(m => { m.RtxSeries = 30; m.RouteOn = true; }),GraphicsSettings.Defaults());
        string warp = ours("xess",offer(m => m.RtxSeries = 50),GraphicsSettings.Defaults());
        need(layer == "True False" && route == "False False" && warp == "False True","DLSS by the engine " + layer + ", through Streamline " + route + ", XeSS " + warp);
    }
    static void PerfSessionChecks(string home) {
        var shell = PerfShell(home,"en");
        Func<string,bool> said = key => LogicalTexts(shell.perfHost).Contains(shell.T(key));
        Action<GameEntry> ends = g => shell.RecordSession(g,DateTime.UtcNow.AddMinutes(-42),false,0,true,null,null);
        shell.perfAt = new PerfPlace("sessions"); shell.PerfDraw();
        bool none = said("perfNoSessions");
        ends(new GameEntry { title = "Other" });
        bool still = said("perfNoSessions");
        ends(shell.perfGame);
        if (!none || !still || said("perfNoSessions") || !said("pastEnded")) throw new InvalidOperationException("perfViews (sessions): the session that ends joins the list on screen");
    }
    static void PerfStopChecks(string home) {
        var shell = PerfShell(home,"en");
        Func<string,string,double?,bool> offered = (kind,cause,seconds) => {
            var body = new StackPanel();
            shell.Stopped(body,new BenchRecord { Folder = "stopped", Status = "failed", Failure = kind, FailureCause = cause },
                new RunDetail { Result = new Benchmark.Result { Failure = kind, FailureCause = cause, FailureSeconds = seconds } });
            return LogicalAll<Button>(body).Any(b => NameOf(b) == shell.T("reportIssue"));
        };
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("perfViews (stops): " + what); };
        need(offered("crashed",null,null) && offered("frames",null,null) && offered("stalled",null,null) && offered("plugin","flight_position_mismatch",null),"the report offered where the advice asks for one");
        need(!offered("cancelled",null,null) && !offered("save",null,null) && !offered("plugin","flight_position_mismatch",12),"no report offered where the advice is another");
    }
    internal static void PerfViewChecks(string home) {
        UiContext();
        bool still = Motion.Still;
        Motion.Still = true;
        int views = 0, texts = 0;
        var wrong = new List<string>();
        try {
            PerfZoneChecks(home); PerfLatencyChecks(home); PerfStopChecks(home); PerfSessionChecks(home);
            foreach (string code in Locale.Codes) {
                var shell = new Shell(home,new Preferences { onboarded = true, language = code },true);
                var keys = new HashSet<string>(shell.locale.Strings.Keys.Concat(GameMenu.Texts(code).Keys).Where(k => k.Length > 5));
                var sizes = new List<Size> { new Size(960,620) };
                if (code == "de" || code == "ru" || code == "pt-BR") sizes.Add(new Size(1920,1080));
                foreach (var size in sizes)
                    foreach (string shot in PerfShotNames.Where(s => !s.EndsWith("-end",StringComparison.Ordinal))) {
                        string where = code + " " + size.Width + " " + shot + ": ";
                        shell.view = size;
                        shell.PerfSet(shot); shell.Draw(); shell.PerfShot(shot,true);
                        shell.root.Measure(size); shell.root.Arrange(new Rect(size)); shell.root.UpdateLayout();
                        views++;
                        var parts = new List<DependencyObject> { shell.perfHost, shell.perfBar };
                        if (shell.TopLayer != null) parts.Add(shell.TopLayer.Face);
                        var all = parts.SelectMany(p => LogicalAll<FrameworkElement>(p)).Distinct().ToList();
                        foreach (var element in all) {
                            var text = element as TextBlock;
                            var button = element as ButtonBase;
                            string name = AutomationProperties.GetName(element), said = text != null ? PerfTextOf(text) : name;
                            if (said.Length > 0) {
                                texts++;
                                if (said.IndexOfAny(new[]{ '·', '!', '！', '{', '}' }) >= 0 || keys.Contains(said)) wrong.Add(where + "\"" + said + "\"");
                            }
                            if ((text != null || button != null) && PerfSeen(element) && PerfCut(element)) wrong.Add(where + "cut: " + element.GetType().Name + " \"" + said + "\"");
                            if (button != null && button.TemplatedParent == null && name.Length == 0 && !(button.Content is string) && !LogicalAll<TextBlock>(button).Any(t => PerfTextOf(t).Length > 0))
                                wrong.Add(where + button.GetType().Name + " without a name");
                        }
                        if (shell.TopLayer != null && shot != "perf-ask" && LogicalAll<ScrollViewer>(shell.TopLayer.Face).Any(s => s.ScrollableHeight > 0)) wrong.Add(where + "the dialog does not show whole");
                        foreach (var text in all.OfType<TextBlock>().Where(t => t.TextWrapping == TextWrapping.NoWrap && PerfSeen(t) && PerfTextOf(t).Length > 0)) {
                            double shown = text.ActualWidth;
                            text.Measure(new Size(Double.PositiveInfinity,Double.PositiveInfinity));
                            bool whole = text.DesiredSize.Width - text.Margin.Left - text.Margin.Right <= shown + 1;
                            if (!whole && (text.FontFamily == shell.Mono || PerfTip(text) == null)) wrong.Add(where + "shortened: \"" + PerfTextOf(text) + "\"");
                        }
                    }
            }
        } finally { Motion.Still = still; }
        if (wrong.Count > 0) throw new InvalidOperationException("perfViews: " + wrong.Count + "\n" + String.Join("\n",wrong.Distinct().Take(80)));
        Console.WriteLine("perfViews: " + views + " views in " + Locale.Codes.Length + " languages, narrow, and wide in the longest three, " + texts + " texts: none cut, every button named");
    }
    static bool PerfSeen(FrameworkElement element) {
        for (DependencyObject at = element; at != null; at = VisualTreeHelper.GetParent(at)) {
            var ui = at as UIElement;
            if (ui != null && ui.Visibility != Visibility.Visible) return false;
        }
        return element.ActualWidth > 0;
    }
    static object PerfTip(DependencyObject at) {
        for (; at != null; at = VisualTreeHelper.GetParent(at)) {
            var element = at as FrameworkElement;
            if (element != null && element.ToolTip != null) return element.ToolTip;
            if (at is ButtonBase) return null;
        }
        return null;
    }
    static string PerfTextOf(TextBlock text) {
        return text.Inlines.Count == 0 ? text.Text : String.Concat(text.Inlines.OfType<Run>().Select(r => r.Text));
    }
    static bool PerfCut(FrameworkElement part) {
        var whole = new Rect(part.RenderSize);
        for (DependencyObject at = part; at != null; at = VisualTreeHelper.GetParent(at)) {
            var element = at as FrameworkElement;
            if (element == null) continue;
            var clip = LayoutInformation.GetLayoutClip(element);
            bool scrolls = element is ScrollContentPresenter;
            if (clip != null || element.ClipToBounds || scrolls) {
                var room = clip != null && !scrolls ? clip.Bounds : new Rect(element.RenderSize);
                var seen = part.TransformToAncestor(element).TransformBounds(whole);
                if (seen.Left < room.Left - 1 || seen.Right > room.Right + 1) return true;
                if (!scrolls && (seen.Top < room.Top - 1 || seen.Bottom > room.Bottom + 1)) return true;
            }
            if (scrolls) return false;
        }
        return false;
    }
}
}
