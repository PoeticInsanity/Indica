// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal static void StartObstacleChecks() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("startObstacle: " + what); };
        const long G = 1L << 30;
        var en = new Locale("en","en");
        Func<long,string> size = n => (n / (double)G).ToString("0.#",CultureInfo.InvariantCulture) + " GiB";
        string cache = @"E:\Coroq\cache";
        Func<long?,List<HardwareCheck>> pc = bytes => Requirements.Checks(Hardware.Sample(),en,new DateTime(2026,12,10,0,0,0,DateTimeKind.Utc),bytes,cache,size,
            @"C:\Program Files\Coroq\native\coroq-engine.exe");
        Func<string,CheckState,HardwareCheck> row = (id,state) => new HardwareCheck { Key = id, Label = id, Value = id + " value", State = state, Advice = id + " advice" };
        var refused = new HardwareCheck { Key = "preflight", Label = en.T("checkPreflight"), Value = en.T("preflightRefused"), State = CheckState.Fail,
            Advice = "Windows 10 build 19042.746 is below 19042.789, the first update the engine runs on: install the latest Windows updates." };
        var at = new DateTime(2026,12,10,9,0,0,DateTimeKind.Utc);
        Func<DateTime,string> ago = t => "AGO " + t.ToString("o",CultureInfo.InvariantCulture);
        Func<List<HardwareCheck>,StartObstacle.Finding> find = list => StartObstacle.Find(list,cache,"C:",at);
        need(pc(1 * G).Single(c => c.Key == "disk").State == CheckState.Fail && pc(6 * G).Single(c => c.Key == "disk").State == CheckState.Warn
            && pc(400 * G).Single(c => c.Key == "disk").State == CheckState.Ok && pc(null).Single(c => c.Key == "disk").State == CheckState.Unknown,"the sample's disk row");

        foreach (long free in new[]{ 1 * G, 6 * G }) {
            var rows = pc(free); rows.Add(row("commit",CheckState.Warn)); rows.Add(row("systemDisk",CheckState.Warn)); rows.Add(refused);
            var f = find(rows);
            need(f.Check == refused && f.Action == StartObstacle.Act.None && f.Target == null,"refused with " + size(free) + " free: the engine's refusal (" + (f.Check == null ? "none" : f.Check.Key) + ")");
            var said = StartObstacle.Words(f,en,ago);
            need(said.Title == en.T("diagEngineRefused") && said.Measure == null && said.Advice == refused.Advice && said.Action == null,"refused: its title and the engine's sentence");
        }
        var full = find(pc(1 * G));
        need(full.Check != null && full.Check.Key == "disk" && full.Action == StartObstacle.Act.Reveal && full.Target == cache && full.Drive == "E:","the cache's volume full: E: opened");
        var fullSaid = StartObstacle.Words(full,en,ago);
        need(fullSaid.Title == en.T("diagCacheFull") && fullSaid.Measure == en.T("diskValue",size((long)(1 * G)),"E:") && fullSaid.Action == en.T("diagOpenLocation")
            && fullSaid.Advice == en.T("adviceDisk",Requirements.FreeWarnGiB),"the cache's volume full: its words (" + fullSaid.Title + " / " + fullSaid.Measure + ")");
        var both = pc(1 * G); both.Add(new HardwareCheck { Key = "systemDisk", Label = en.T("checkSystemDisk"), Value = en.T("diskValue","12 GiB","C:"), State = CheckState.Warn });
        var first = find(both);
        need(first.Check.Key == "disk" && first.Drive == "E:","the cache's volume refused, the system drive warned: E: first");
        need(StartObstacle.Words(find(pc(6 * G)),en,ago).Title == en.T("diagCacheLow"),"the cache's volume under its margin: almost full");
        var sys = pc(400 * G); sys.Add(new HardwareCheck { Key = "systemDisk", Label = en.T("checkSystemDisk"), Value = en.T("diskValue","12 GiB","C:"), State = CheckState.Warn });
        var system = find(sys);
        need(system.Check.Key == "systemDisk" && system.Action == StartObstacle.Act.Reveal && system.Target == @"C:\" && system.Drive == "C:"
            && StartObstacle.Words(system,en,ago).Title == en.T("diagSystemLow"),"the system drive alone: C:");
        var order = new List<HardwareCheck> { row("commit",CheckState.Warn), row("disk",CheckState.Warn), row("gpu",CheckState.Fail), row("windows",CheckState.Fail) };
        need(find(order).Check.Key == "windows" && find(order).Action == StartObstacle.Act.WindowsUpdate,"a refused row before a warning: Windows too old");
        order.RemoveAt(3);
        need(find(order).Check.Key == "gpu" && find(order).Action == StartObstacle.Act.None,"the card refused: its advice alone");
        order.RemoveAt(2);
        need(find(order).Check.Key == "commit" && find(order).Action == StartObstacle.Act.PerformanceOptions,"the commit limit short before a volume under its margin");
        var imports = row("preflight",CheckState.Warn); imports.Value = en.T("importsMissing",3);
        order.Add(imports);
        var lacking = find(order);
        need(lacking.Check == imports && lacking.Action == StartObstacle.Act.WindowsUpdate,"functions this Windows lacks: Windows Update");
        var lackingSaid = StartObstacle.Words(lacking,en,ago);
        need(lackingSaid.Title == imports.Value && lackingSaid.Measure == null,"functions this Windows lacks: said once, as the title");
        need(find(new List<HardwareCheck> { row("commit",CheckState.Warn), row("future",CheckState.Fail) }).Check.Key == "future","a refused row of another kind before any warning");
        var advice = pc(400 * G);
        foreach (string key in new[]{ "hags", "windows11", "driverShaderCache", "driver", "ram", "cpu", "vram", "rebar", "dxr", "windows", "gpu" }) advice.Add(row(key,CheckState.Warn));
        var none = find(advice);
        need(none.Check == null && none.Action == StartObstacle.Act.Report && none.Unmeasured.Count == 0,"warnings of speed and picture: no obstacle");
        var noneSaid = StartObstacle.Words(none,en,ago);
        need(noneSaid.Title == en.T("diagNone") && noneSaid.Measure == null && noneSaid.Advice == null && noneSaid.Action == en.T("diagReport") && noneSaid.Unmeasured == null,"no obstacle: the report offered");
        var unread = pc(null);
        unread.Add(new HardwareCheck { Key = "commit", Label = en.T("checkCommit"), Value = en.T("unknown"), State = CheckState.Unknown });
        unread.Add(new HardwareCheck { Key = "systemDisk", Label = en.T("checkSystemDisk"), Value = en.T("unknown"), State = CheckState.Unknown });
        unread.Add(row("driver",CheckState.Unknown));
        var blind = find(unread);
        need(blind.Check == null && blind.Action == StartObstacle.Act.Report && String.Join(",",blind.Unmeasured.Select(u => u.Key)) == "disk,commit,systemDisk","unread rows: not measured, not a cause");
        var blindSaid = StartObstacle.Words(blind,en,ago);
        need(blindSaid.Unmeasured == en.T("diagUnmeasured",en.T("checkDisk") + ", " + en.T("checkCommit") + ", " + en.T("checkSystemDisk")) && !blindSaid.Unmeasured.Any(ch => Char.IsDigit(ch)),
            "unread rows: their names, no figure (" + blindSaid.Unmeasured + ")");
        unread.Add(row("commit",CheckState.Warn));
        var partly = find(unread);
        need(partly.Check != null && partly.Check.Key == "commit" && partly.Unmeasured.Any(u => u.Key == "disk"),"an obstacle found beside an unread volume: both said");
        need(StartObstacle.Words(full,en,ago).Engine == en.T("diagEngineAt",ago(at)),"the engine's last check dated");
        var never = StartObstacle.Find(pc(1 * G),cache,"C:",null);
        need(never.EngineAt == null && StartObstacle.Words(never,en,ago).Engine == en.T("diagEngineNever"),"no check by the engine yet: said so");
        string spoken = StartObstacle.Spoken(fullSaid);
        need(spoken.StartsWith(fullSaid.Title + ". " + fullSaid.Measure + ". ",StringComparison.Ordinal) && spoken.Contains(fullSaid.Action) && spoken.Contains(fullSaid.Engine)
            && !spoken.Contains(".."),"spoken whole (" + spoken + ")");
        Action<string,bool,string,HardwareCheck[]> behind = (cause,refusal,expected,list) => {
            var f = StartObstacle.Behind(cause,refusal,list,cache,"C:",at);
            string got = (f.Check == null ? "nothing" : f.Check.Key) + ", " + f.Action;
            need(got == expected,"behind a stop, " + (cause ?? "no cause named") + (refusal ? ", refused" : "") + ", " + String.Join("+",list.Select(c => c.Key + " " + c.State)) + ": " + got);
        };
        var low = row("disk",CheckState.Warn); var fullDisk = row("disk",CheckState.Fail); var systemLow = row("systemDisk",CheckState.Warn); var commit = row("commit",CheckState.Warn);
        behind(null,false,"nothing, Report",new[]{ low, systemLow });
        behind(null,false,"disk, Reveal",new[]{ systemLow, fullDisk });
        behind(null,false,"commit, PerformanceOptions",new[]{ low, commit });
        behind("stopCardHung",false,"nothing, Report",new[]{ fullDisk, commit });
        behind("stopDiskFull",false,"disk, Reveal",new[]{ commit, low });
        behind("stopDiskFull",false,"systemDisk, Reveal",new[]{ commit, systemLow });
        behind("stopMemory",false,"commit, PerformanceOptions",new[]{ fullDisk, commit });
        behind("stopWindowsOld",true,"nothing, WindowsUpdate",new[]{ fullDisk });
        behind("stopWindowsOld",true,"preflight, WindowsUpdate",new[]{ fullDisk, refused });
        behind("stopDriverLacks",true,"nothing, Report",new[]{ fullDisk, refused });
        behind(null,true,"gpu, None",new[]{ fullDisk, commit, row("gpu",CheckState.Fail) });
        string[] keys = { "diagCheck", "diagEngineRefused", "diagWindowsOld", "diagGpuMissing", "diagCacheFull", "diagCacheLow", "diagSystemLow", "diagCommitShort",
            "diagNone", "diagOpenLocation", "diagWindowsUpdate", "diagPerformanceOptions", "diagReport", "diagEngineAt", "diagEngineNever", "diagUnmeasured" };
        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            foreach (string key in keys) {
                string said = l.T(key,"X");
                need(said.Trim().Length > 0 && !said.EndsWith(".",StringComparison.Ordinal) && !said.Contains("!"),code + ": " + key + " (" + said + ")");
                if (code != "en" && key != "diagWindowsUpdate") need(l.T(key,"X") != en.T(key,"X"),code + ": " + key + " in its own words");
            }
            need(l.T("diagEngineAt","X").Contains("X") && l.T("diagUnmeasured","X").Contains("X"),code + ": the date and the rows in their sentence");
        }
        Console.WriteLine("startObstacle: the engine's refusal before a low disk, the cache's own volume (E:) before the system's, refused before warned, speed advice never a cause, unread rows not measured, the engine's last check dated");
    }

    internal static void StartObstacleWindowChecks(string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("startObstacle (window): " + what); };
        UiContext();
        bool still = Motion.Still; Motion.Still = true;
        Action<Button> press = b => b.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        var opened = new List<string>(); var probe = OpenProbe;
        var previousCommit = CommitRowProbe;
        OpenProbe = url => opened.Add(url);
        Func<DependencyObject,List<string>> words = node => LogicalTexts(node).Where(t => t != null && t.Any(ch => Char.IsLetterOrDigit(ch))).ToList();
        string caps = Path.Combine(Path.GetDirectoryName(GraphicsSettings.PathIn(home)),"capabilities.json");
        var checkedAt = DateTime.UtcNow.AddHours(-2);
        try {
            foreach (string code in Locale.Codes) {
                var shell = ShellIn(home,new Preferences { onboarded = true, language = code });
                File.WriteAllText(caps,"{\"format\":\"coroq-capabilities\",\"os\":{\"build\":26100,\"windows11\":true,\"supported\":true}}");
                File.SetLastWriteTimeUtc(caps,checkedAt);
                string cache = shell.prefs.ActiveCache, drive = StartObstacle.Volume(cache);
                Func<long?,List<HardwareCheck>> pc = bytes => Requirements.Checks(Hardware.Sample(),shell.locale,DateTime.UtcNow,bytes,cache,shell.Size,"coroq-engine.exe");
                var rows = pc(1L << 30);
                StartChecksProbe = () => rows;
                var crash = new Crash { Code = 1, EngineCode = 1, Duration = TimeSpan.FromSeconds(4), Detail = "" };
                var strip = shell.CrashStrip(crash);
                need(Logical(strip).OfType<Button>().Any(b => NameOf(b) == shell.T("crashSee")),code + ": the strip opens what happened");
                var place = new StackPanel();
                var check = shell.DiagnoseButton(place,delegate {});
                press(check);
                Func<Border> box = () => place.Children.OfType<Border>().FirstOrDefault(b => b.Tag is StartObstacle.Finding);
                var shown = box();
                need(shown != null && shown.Focusable,code + ": the finding shown, able to take the focus");
                var found = (StartObstacle.Finding)shown.Tag;
                var texts = words(shown);
                string measure = shell.T("diskValue",shell.Size(1L << 30),drive), engine = shell.T("diagEngineAt",shell.Ago(checkedAt));
                need(found.Check != null && found.Check.Key == "disk" && found.Target == cache && found.Drive == drive,code + ": the cache's own volume (" + found.Drive + ")");
                need(texts.Count > 2 && texts[0] == shell.T("diagCacheFull") && texts.Contains(measure) && texts.Any(t => t.Contains(engine)),
                    code + ": title, measure, the engine's last check (" + String.Join(" | ",texts) + ")");
                var reveal = Logical(shown).OfType<Button>().SingleOrDefault();
                need(reveal != null && NameOf(reveal) == shell.T("diagOpenLocation") + ", " + drive,code + ": Open its location, on " + drive);
                string name = NameOf(shown);
                need(name.StartsWith(shell.T("diagCacheFull") + ". " + measure,StringComparison.Ordinal) && name.Contains(shell.T("diagOpenLocation")) && name.Contains(engine),
                    code + ": named whole (" + name + ")");
                rows = pc(6L << 30);
                rows.Add(new HardwareCheck { Key = "preflight", Label = shell.T("checkPreflight"), Value = shell.T("preflightRefused"), State = CheckState.Fail,
                    Advice = "This graphics card lacks mesh shaders." });
                press(check);
                shown = box();
                need(place.Children.OfType<Border>().Count(b => b.Tag is StartObstacle.Finding) == 1 && ((StartObstacle.Finding)shown.Tag).Check.Key == "preflight",code + ": the refusal in its place");
                texts = words(shown);
                need(texts[0] == shell.T("diagEngineRefused") && texts.Contains("This graphics card lacks mesh shaders.") && !texts.Contains(shell.T("preflightRefused"))
                    && !Logical(shown).OfType<Button>().Any(),code + ": the refusal and the engine's sentence, said once (" + String.Join(" | ",texts) + ")");
                rows = pc(400L << 30);
                int reported = 0;
                var host = new StackPanel();
                var alone = shell.DiagnoseButton(host,delegate { reported++; });
                press(alone);
                var plain = host.Children.OfType<Border>().Single();
                texts = words(plain);
                var report = Logical(plain).OfType<Button>().SingleOrDefault();
                need(((StartObstacle.Finding)plain.Tag).Check == null && texts[0] == shell.T("diagNone") && report != null && NameOf(report) == shell.T("diagReport"),code + ": no obstacle, the report offered");
                press(report);
                need(reported == 1,code + ": Report the problem hands over to the report");
                need(NameOf(plain).StartsWith(shell.T("diagNone") + ". " + shell.T("diagReport"),StringComparison.Ordinal),code + ": no obstacle, named whole (" + NameOf(plain) + ")");
                rows = pc(null);
                rows.Add(new HardwareCheck { Key = "commit", Label = shell.T("checkCommit"), Value = shell.T("unknown"), State = CheckState.Unknown });
                press(alone);
                texts = words(host.Children.OfType<Border>().Single());
                string unmeasured = shell.T("diagUnmeasured",shell.Listed(new[]{ shell.T("checkDisk"),shell.T("checkCommit") }));
                need(texts.Any(t => t.Contains(unmeasured)) && !texts.Any(t => t.Contains(shell.Size(0))),code + ": not measured, by name (" + String.Join(" | ",texts) + ")");
                rows = pc(400L << 30);
                rows.Add(new HardwareCheck { Key = "preflight", Label = shell.T("checkPreflight"), Value = shell.T("importsMissing",3), State = CheckState.Warn });
                press(alone);
                opened.Clear();
                press(Logical(host).OfType<Button>().Single(b => NameOf(b) == shell.T("diagWindowsUpdate")));
                need(opened.Count == 1 && opened[0] == "ms-settings:windowsupdate",code + ": Windows Update (" + String.Join(",",opened) + ")");
                rows = pc(400L << 30);
                rows.Add(new HardwareCheck { Key = "commit", Label = shell.T("checkCommit"), Value = shell.T("commitRoom",CommitAdvice.SessionGiB,12), State = CheckState.Warn,
                    Advice = shell.T("crashHint_pagefile") });
                press(alone);
                need(words(host).FirstOrDefault() == shell.T("diagCommitShort"),code + ": the commit limit short, its title");
                opened.Clear();
                press(Logical(host).OfType<Button>().Single(b => NameOf(b) == shell.T("diagPerformanceOptions")));
                need(opened.Count == 1 && opened[0].EndsWith(@"\SystemPropertiesPerformance.exe",StringComparison.OrdinalIgnoreCase),code + ": Performance Options (" + String.Join(",",opened) + ")");
                StartChecksProbe = null;
                press(alone);
                need(host.Children.OfType<Border>().Count(b => b.Tag is StartObstacle.Finding) == 1,code + ": this PC's own rows read");
                var p = new Preferences { onboarded = true, language = code };
                var captures = new Shell(home,p,true);
                Demo.Fill(p);
                captures.current = p.library[0];
                crash.Hints.Add("pagefile");
                CommitRowProbe = () => CommitAdvice.Check(16L << 30,20L << 30,0,new[]{@"?:\pagefile.sys"},captures.locale);
                captures.ShowReport(crash);
                need(!words(captures.overlay).Contains(CommitAdvice.Hint(captures.locale)),code + ": managed page file after a stop");
                CommitRowProbe = previousCommit;
                need(words(captures.overlay).Contains(captures.T("diagCacheFull")) && Logical(captures.overlay).OfType<Button>().Any(b => NameOf(b) == captures.T("diagOpenLocation") + ", C:"),
                    code + ": a start that fails says that the drive with the shaders is full and opens it");
                need(captures.reportDiagnose != null && NameOf(captures.reportDiagnose) == captures.T("diagCheck"),code + ": the report's Check this PC");
                press(captures.reportDiagnose);
                var inReport = Logical(captures.overlay).OfType<Border>().FirstOrDefault(b => b.Tag is StartObstacle.Finding);
                need(inReport != null && ((StartObstacle.Finding)inReport.Tag).Drive == "C:" && words(inReport).FirstOrDefault() == captures.T("diagCacheFull"),
                    code + ": in the report, the cache's volume C:");
                captures.overlay.Children.Clear();
                captures.ShowReport(new Crash { Game = p.library[0], Code = 1, EngineCode = 2, Cause = "unsupported", Duration = TimeSpan.FromSeconds(2), Detail = "",
                    Summary = "Windows 10 build 19042.746 is below 19042.789, the first update the engine runs on: install the latest Windows updates." });
                texts = words(captures.overlay);
                need(texts.Any(t => t.Contains("19042.789")) && !texts.Contains(captures.T("diagCacheFull"))
                    && Logical(captures.overlay).OfType<Button>().Any(b => NameOf(b) == captures.T("diagWindowsUpdate")),code + ": the reason the engine gave, not the full drive (" + String.Join(" | ",texts) + ")");
                captures.overlay.Children.Clear();
                rows = pc(400L << 30);
                rows.Add(new HardwareCheck { Key = "commit", Label = shell.T("checkCommit"), Value = shell.T("commitRoom",CommitAdvice.SessionGiB,12), State = CheckState.Warn,
                    Advice = shell.T("crashHint_pagefile") });
                StartChecksProbe = () => rows;
                foreach (bool known in new[]{false,true}) {
                    var compiler = new Crash { Game = p.library[0], Code = unchecked((int)0xC0000409), EngineCode = unchecked((int)0xC0000409), Duration = TimeSpan.FromSeconds(4), Detail = "",
                        Engine = known ? "coroq 1.5.2" : null, Fault = new WindowsEvents.Fault { Code = 0xC0000409, Module = "nvgpucomp64.dll", Offset = 0x1234 } };
                    compiler.FindRule();
                    captures.ShowReport(compiler);
                    texts = words(captures.overlay);
                    bool button = Logical(captures.overlay).OfType<Button>().Any(b => NameOf(b) == captures.T("diagPerformanceOptions"));
                    need(compiler.Rule != null && compiler.Rule.Id == "driver" && texts.Contains(captures.T("crashStepDriver")),code + ": the driver's compiler named, and its rule");
                    need(texts.Contains(captures.T("diagCommitShort")) == !known && button == !known,
                        code + ": the commit limit short behind the driver's compiler, " + (known ? "left to the engine's own report" : "said with its button") + " (" + String.Join(" | ",texts) + ")");
                    captures.overlay.Children.Clear();
                }
                StartChecksProbe = null;
                captures.ShowReport(LauncherBatchChecks.NvidiaStop(p.library[0]));
                texts = words(captures.overlay);
                need(new[]{"crashRuleDriver","crashStepDriver"}.All(k => texts.Contains(captures.T(k))),code + ": the NVIDIA driver named, and what helps (" + String.Join(" | ",texts) + ")");
                captures.overlay.Children.Clear();
            }
        } finally {
            CommitRowProbe = previousCommit;
            StartChecksProbe = null; OpenProbe = probe; Motion.Still = still;
            try { File.Delete(caps); } catch (IOException) {} catch (UnauthorizedAccessException) {}
        }
        Console.WriteLine("startObstacle (window): the strip's and the report's Check this PC in " + Locale.Codes.Length + " languages: the cache's volume, the engine's refusal in its place, nothing known and the report, Windows' pages, each named whole");
    }
}
}
