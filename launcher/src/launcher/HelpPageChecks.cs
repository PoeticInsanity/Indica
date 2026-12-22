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
    static string StopFile(string home,DateTime at,string cause) {
        string path = Path.Combine(home,"crash-" + at.ToString("yyyyMMdd-HHmmss",CultureInfo.InvariantCulture) + ".txt");
        File.WriteAllText(path,"cause: " + cause + "\ncode: 0x3\nengine: coroq 1.3.0\nconsole: series-x\ntime: " + at.ToString("yyyy-MM-dd'T'HH:mm:ss'Z'",CultureInfo.InvariantCulture)
            + "\nsummary: A test stop\n\nthread: main\n");
        File.SetLastWriteTimeUtc(path,at);
        return path;
    }
    static Button RowNamed(DependencyObject page,string start) {
        return Logical(page).OfType<Button>().FirstOrDefault(b => NameOf(b).StartsWith(start,StringComparison.Ordinal));
    }
    static void PastStopsChecks(string root,Action<bool,string> need) {
        string home = Directory.CreateDirectory(Path.Combine(root,"help","home")).FullName;
        var clock = DateTime.UtcNow;
        var now = new DateTime(clock.Year,clock.Month,clock.Day,clock.Hour,clock.Minute,0,DateTimeKind.Utc);
        var shell = ShellIn(home,new Preferences { onboarded = true, language = "en", updateChecks = false });
        shell.hardware = Hardware.Sample();
        var probe = OpenProbe;
        string opened = null;
        try {
            OpenProbe = path => opened = path;
            need(shell.LastStops().Count == 0,"no report, no session: no stop");
            var quiet = LogicalTexts(shell.HelpPage()).ToList();
            need(!quiet.Contains(shell.T("helpStops")) && new[]{ "helpGuides","helpLogs","helpKeys" }.All(k => quiet.Contains(shell.T(k))),"no stop, no empty pane (" + String.Join(" | ",quiet) + ")");

            var first = new GameEntry { path = Path.Combine(root,"help","one","first.exe") };
            var second = new GameEntry { path = Path.Combine(root,"help","two","second.exe") };
            shell.prefs.library.Add(first); shell.prefs.library.Add(second); shell.prefs.library.Add(new GameEntry { path = Path.Combine(root,"help","copy","first.exe") });
            var started = now.AddHours(-3);
            SessionHistory.Add(shell.TitleFolder(second),SessionHistory.Of(now.AddDays(-5),TimeSpan.FromMinutes(20),true,6,true,"series-x",null));
            SessionHistory.Add(shell.TitleFolder(first),SessionHistory.Of(now.AddDays(-1),TimeSpan.FromMinutes(90),false,0,true,"series-x",null));
            SessionHistory.Add(shell.TitleFolder(first),SessionHistory.Of(started,TimeSpan.FromMinutes(12),true,3,true,"series-x",null));
            string told = StopFile(home,started.AddMinutes(12).AddSeconds(-20),"crash"), alone = StopFile(home,now.AddDays(-3),"device-removed");
            string log = Path.Combine(home,"session.log"), before = Path.Combine(home,"session-previous.log");
            File.WriteAllText(log,"a later session\n"); File.SetLastWriteTimeUtc(log,now.AddMinutes(-30));
            File.WriteAllText(before,"the session that stopped\n"); File.SetLastWriteTimeUtc(before,started.AddMinutes(12));
            StopFile(home,now.AddDays(-StopDays - 1),"crash");
            var stops = shell.LastStops();
            need(stops.Count == 3 && stops[0].At > stops[1].At && stops[1].At > stops[2].At,"three stops of the last two weeks, newest first (" + stops.Count + ")");
            need(stops[0].Crash.Game == first && stops[0].Crash.ReportPath == told && stops[0].Crash.Duration == TimeSpan.FromMinutes(12) && stops[0].Crash.EngineCode == 3,"a session and its report are one stop");
            need(shell.LogTail(stops[0].Crash,8).SequenceEqual(new[]{ "the session that stopped" }) && shell.LogTail(stops[2].Crash,8).Length == 0,"the log of a stop is that of its own session");
            need(stops[1].Crash.Game == null && stops[1].Crash.ReportPath == alone && stops[1].Crash.Cause == "device-removed","a report without its session");
            need(stops[2].Crash.Game == second && stops[2].Crash.ReportPath == null && stops[2].Crash.EngineCode == 6,"a session without its report");

            var page = shell.HelpPage();
            var said = LogicalTexts(page).ToList();
            need(said.Contains(shell.T("helpStops")) && stops.All(s => said.Contains(StopWords.Of(s.Crash,null,shell.locale).Title)),"each stop in plain words (" + String.Join(" | ",said) + ")");
            need(said.Any(t => t.Contains(first.Title)) && said.Any(t => t.Contains(shell.Duration(720))),"the game and how long it ran");
            Push(RowNamed(page,StopWords.Of(stops[1].Crash,null,shell.locale).Title));
            need(opened == alone,"a report alone opens as text (" + opened + ")");
            need(!LogicalAll<Button>(shell.overlay).Any(),"no window yet");
            Push(RowNamed(page,StopWords.Of(stops[0].Crash,null,shell.locale).Title));
            need(LogicalAll<Button>(shell.overlay).Any(),"a stop opens its window");
            foreach (var pair in new Dictionary<string,string> { {"1","reasonStart"}, {"3","reasonCrash"}, {"C0000005","reasonMemory"} }) {
                string other = StopFile(home,now.AddDays(-2),"other");
                File.WriteAllText(other,File.ReadAllText(other).Replace("code: 0x3","code: 0x" + pair.Key));
                need(ReadStop(other).ReasonKey == pair.Value,"a report without a known cause goes by its code: " + ReadStop(other).ReasonKey);
                File.WriteAllText(other,"cause: other\n\n");
                need(ReadStop(other).ReasonKey != "reasonNormal","a report without a cause or a code is still a stop");
                File.Delete(other);
            }
            for (int i = 1; i <= StopsShown; i++) StopFile(home,now.AddMinutes(-10 * i),"hang");
            need(shell.LastStops().Count == StopsShown,"at most " + StopsShown + " stops");
        } finally { OpenProbe = probe; shell.Close(); }
    }
    static void ReportSheetChecks(string home,string code,Action<bool,string> need) {
        var shell = new Shell(home,new Preferences { onboarded = true, language = code },true) { hardware = Hardware.Sample() };
        try {
            shell.LayPage(new Size(960,1400));
            foreach (bool problem in new[]{ true,false }) {
                shell.ShowReport(null,problem);
                for (int pass = 0; pass < 2; pass++) { shell.root.Measure(shell.view); shell.root.Arrange(new Rect(shell.view)); shell.root.UpdateLayout(); }
                string where = code + (problem ? ": Report a problem" : ": Export diagnostics");
                var texts = LogicalTexts(shell.overlay).ToList();
                need(texts.Contains(shell.T("reportNothingSent")) && texts.Contains(shell.T("reportPrivacy")),where + ": what is masked, and that nothing is sent");
                var on = LogicalAll<CheckBox>(shell.overlay).Where(c => c.IsChecked == true).Select(NameOf).ToList();
                var expected = (problem ? ProblemParts : Diagnostics.Parts.Names.Where(n => n != "monitor")).Select(n => shell.T("part_" + n)).ToList();
                need(on.OrderBy(n => n,StringComparer.Ordinal).SequenceEqual(expected.OrderBy(n => n,StringComparer.Ordinal)),where + ": the parts on (" + String.Join(", ",on) + ")");
                need(LogicalAll<TextBox>(shell.overlay).Count() == (problem ? 1 : 0),where + ": a field for the player's words");
                need(LogicalAll<Button>(shell.overlay).Count(b => b.Style == shell.S("Primary")) == 1,where + ": one main button");
                NeedFit(shell.overlay,where,need);
                NeedStops(shell.overlay,where,need);
                var fold = LogicalAll<ToggleButton>(shell.overlay).Single(b => NameOf(b) == shell.T("reportPreview"));
                fold.IsChecked = true; Push(fold);
                var shown = LogicalAll<TextBox>(shell.overlay).Single(b => NameOf(b) == shell.T("reportPreview"));
                need(shown.Text.Contains(shell.T("crashLog")),where + ": the end of the engine's log in the text shown");
                if (problem) { LogicalAll<TextBox>(shell.overlay).First(b => b != shown).Text = "it stopped at the bridge"; need(shown.Text.StartsWith("it stopped at the bridge",StringComparison.Ordinal),where + ": the player's words follow in the text shown"); }
                var engine = LogicalAll<CheckBox>(shell.overlay).Single(c => NameOf(c) == shell.T("part_engine"));
                engine.IsChecked = false; Push(engine);
                need(!shown.Text.Contains(shell.T("crashLog")),where + ": a part left out leaves the text shown");
                Push(LogicalAll<Button>(shell.overlay).First(b => NameOf(b) == shell.T("close")));
                need(shell.overlay.Children.Count == 0,where + ": closed");
            }
        } finally { shell.Close(); }
    }
    static void ContrastKeysChecks(string home,Action<bool,string> need) {
        var before = Materials.Probe;
        try {
            foreach (var look in ContrastLooks) {
                Materials.Probe = look.Value;
                var shell = new Shell(home,new Preferences { onboarded = true, language = "en" },true) { hardware = Hardware.Sample() };
                try {
                    shell.page = "help"; shell.current = null; shell.LayPage(new Size(1280,800));
                    var search = new TextBox { Style = shell.S("Search") };
                    Kit.SetKeys(search,"Ctrl F"); shell.root.Children.Add(search);
                    shell.root.Measure(shell.view); shell.root.Arrange(new Rect(shell.view)); shell.root.UpdateLayout();
                    var filled = Below<Border>(shell.root).Where(b => b.Child is TextBlock && b.Visibility == Visibility.Visible && b.Background is SolidColorBrush && ((SolidColorBrush)b.Background).Color.A == 255).ToList();
                    foreach (string key in new[]{ "F1","Ctrl F" }) need(filled.Any(b => ((TextBlock)b.Child).Text == key),look.Key + ": the key " + key + " drawn");
                    foreach (var mark in filled.Concat(new[]{ shell.Count("3"), shell.Count("3",true) })) {
                        var words = (TextBlock)mark.Child;
                        need(PlayTint.Contrast(((SolidColorBrush)words.Foreground).Color,((SolidColorBrush)mark.Background).Color) >= 4.5,look.Key + ": \"" + words.Text + "\" read on its ground");
                    }
                } finally { shell.Close(); }
            }
        } finally { Materials.Probe = before; }
    }
    internal static void HelpPageChecks(string root) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("helpPage: " + what); };
        PastStopsChecks(root,need);
        string home = Directory.CreateDirectory(Path.Combine(root,"help","demo")).FullName;
        foreach (string code in Locale.Codes) {
            var shell = new Shell(home,new Preferences { onboarded = true, language = code },true) { hardware = Hardware.Sample() };
            var probe = OpenProbe;
            var opened = new List<string>();
            try {
                OpenProbe = opened.Add;
                shell.demoStops = shell.DemoStops();
                foreach (string name in new[]{ "help","news" }) {
                    shell.page = name; shell.current = null; shell.lastPageFailure = null;
                    if (name == "news") shell.demoFeed = shell.DemoFeedOf("waiting");
                    foreach (var size in new[]{ new Size(960,620),new Size(1600,1000) }) {
                        shell.LayPage(size);
                        need(shell.lastPageFailure == null,code + ": " + name + " drawn");
                        NeedFit(shell.stage,code + ": " + name + " at " + size.Width + " x " + size.Height,need);
                        if (name == "help") NeedStops(shell.stage,code + ": " + name,need);
                    }
                }
                shell.page = "help"; shell.RenderPage(false);
                foreach (var guide in HelpGuides) Push(RowNamed(shell.stage,shell.T(guide[0])));
                need(opened.Count == HelpGuides.Length && opened.Distinct().Count() == opened.Count,code + ": each guide opens (" + String.Join(", ",opened) + ")");
                need(Logical(shell.stage).OfType<Button>().Count(b => b.Style == shell.S("Primary")) == 1,code + ": one main button in Help");
                var said = LogicalTexts(shell.stage).ToList();
                need(said.Contains(Tied(shell.T("antivirusCost"))) && !said.Contains(Tied(shell.T("antivirusScans"))) && !said.Any(t => t.Contains(shell.T("defenderHint"))),code + ": what the antivirus costs and what its button does, in one sentence");
                string forced = Environment.GetEnvironmentVariable(AslrPolicy.Switch);
                try {
                    shell.demoAslrOff = true;
                    foreach (bool settled in new[]{ true,false }) {
                        Environment.SetEnvironmentVariable(AslrPolicy.Switch,settled ? null : "0"); shell.RenderPage(false);
                        need(LogicalTexts(shell.stage).Contains(shell.T("checkAslr")) != settled,code + ": the addresses Windows no longer mixes are a row only when Coroq leaves them so");
                    }
                } finally { Environment.SetEnvironmentVariable(AslrPolicy.Switch,forced); }
            } finally { OpenProbe = probe; shell.Close(); }
            ReportSheetChecks(home,code,need);
        }
        ContrastKeysChecks(home,need);
        Console.WriteLine("helpPage: the last stops from the reports and the sessions, one line each, four at most; Help, What's new and the report's window in " + Locale.Codes.Length
            + " languages, at 960 x 620 and 1600 x 1000, nothing cut; what is kept, masked and never sent is said; the keys and the counts are read in high contrast");
    }
}
}
