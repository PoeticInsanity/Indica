// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

namespace Coroq {
internal sealed partial class Shell {
    internal static void BenchRoutesChecks(string home) {
        UiContext();
        string before = Environment.GetEnvironmentVariable("COROQ_BENCH_ROUTES");
        try {
            Environment.SetEnvironmentVariable("COROQ_BENCH_ROUTES",null);
            RouteSettings();
            RouteHistory(home);
            RouteWindow(home);
        } finally { Environment.SetEnvironmentVariable("COROQ_BENCH_ROUTES",before); }
    }
    static void RouteSettings() {
        var weather = Benchmark.Weather;
        var plan = Benchmark.Plan(false,1,weather);
        var env = Benchmark.PassEnvironment(plan,weather);
        var sent = Enumerable.Range(1,plan.Count).Select(i => env["BENCHMARK_P" + i + "_FLIGHT_WEATHER"]).ToList();
        var table = new[] { 0xD61BDE01L,0x7C1C4A13L,0xBB898D2DL,0xD61BDE01L,0x7C1C4A13L }.Select(w => w.ToString()).ToList();
        VerifySuggestion(sent.SequenceEqual(table) && sent.Distinct().Count() == 3,"each zone's weather goes to the plugin as written");
        VerifySuggestion(Enumerable.Range(1,plan.Count).All(i => env["BENCHMARK_P" + i + "_FLIGHT_WEATHER_AFTER_HALF"] == sent[i - 1]),"the weather holds after the half");
        VerifySuggestion(weather.Variant && weather.Zones.Select(z => z.Part).SequenceEqual(Benchmark.Builtin.Zones.Select(z => z.Part)),"the same zones as the built-in route");
        var again = Benchmark.PassEnvironment(Benchmark.Plan(false,1,weather),weather);
        VerifySuggestion(env.Keys.OrderBy(k => k).SequenceEqual(again.Keys.OrderBy(k => k)) && env.All(p => again[p.Key] == p.Value),"the same on every pass");
        var standard = Benchmark.PassEnvironment(Benchmark.Plan(false,1,Benchmark.Builtin),Benchmark.Builtin);
        VerifySuggestion(Enumerable.Range(1,5).All(i => standard["BENCHMARK_P" + i + "_FLIGHT_WEATHER"] == "1632247697" && standard["BENCHMARK_P" + i + "_FLIGHT_WEATHER_AFTER_HALF"] == "0"),"the built-in route stays sunny");
        VerifySuggestion(!Benchmark.Builtin.Variant && Benchmark.Routes().All(r => !r.Variant) && Benchmark.Current.Name != weather.Name,"never the default");
        VerifySuggestion(Benchmark.Offered().Count > 1 && Benchmark.Offered()[0].Name == Benchmark.Current.Name && Benchmark.Offered().Any(r => r == weather),"offered after the default");
        Environment.SetEnvironmentVariable("COROQ_BENCH_ROUTES","0");
        VerifySuggestion(Benchmark.Offered().Count == 1 && Benchmark.Route(weather.Name) == null,"switched off: the default alone");
        Environment.SetEnvironmentVariable("COROQ_BENCH_ROUTES",null);
    }
    static void RouteHistory(string home) {
        var records = new List<BenchRecord>();
        foreach (var route in new[] { Benchmark.Builtin,Benchmark.Weather }) {
            string folder = Directory.CreateDirectory(Path.Combine(home,"routes-" + route.Name)).FullName;
            var plan = Benchmark.Plan(false,1,route);
            Benchmark.SavePlan(folder,plan,0,0,route);
            var shell = new Shell(home,new Preferences { language = "en" },true);
            shell.WriteBenchSettings(shell.prefs.library[0],folder,false,false,null,plan,null,route,0);
            Benchmark.Save(folder,BenchChecks.MeasurePlan(folder,plan,route));
            var record = BenchHistory.Read(folder);
            VerifySuggestion(record != null && record.Route == route.Name,"the run keeps its route's name");
            VerifySuggestion(Benchmark.RouteOf(folder).Name == route.Name && Benchmark.RouteOf(folder).Variant == route.Variant,"the route is read back from the plan");
            records.Add(record);
        }
        VerifySuggestion(records[0].Fingerprint != records[1].Fingerprint,"the variant route has a fingerprint of its own");
        records[1].At = records[0].At.AddMinutes(5);
        VerifySuggestion(BenchHistory.Comparable(new List<BenchRecord> { records[0] },records[1]).Count == 0,"no comparison with the standard route");
        VerifySuggestion(Benchmark.Ranked(records[0].Folder) && !Benchmark.Ranked(records[1].Folder),"only the standard route ranks");
    }
    internal static void BenchRouteAskedChecks(string home) {
        UiContext();
        string at = Directory.CreateDirectory(Path.Combine(home,"routes-asked")).FullName, log = Path.Combine(at,"launcher.log");
        string before = Environment.GetEnvironmentVariable(Benchmark.RouteVariable), tracksBefore = Benchmark.TracksForTests;
        var routeBefore = Benchmark.RouteForTests;
        try {
            Benchmark.RouteForTests = null;
            Benchmark.TracksForTests = Path.Combine(at,Benchmark.TracksFile);
            File.WriteAllText(Benchmark.TracksForTests,BenchChecks.Fixture(BenchChecks.CameraFixture));
            var shell = new Shell(at,new Preferences { language = "en" },true);
            shell.hardware = Hardware.Sample();
            var game = shell.prefs.library[0];
            Func<string,string> flown = asked => {
                Environment.SetEnvironmentVariable(Benchmark.RouteVariable,asked);
                if (File.Exists(log)) File.Delete(log);
                var run = shell.PrepareBench(game,false,false,1,Path.Combine(at,"run-" + asked));
                return run == null ? null : run.Route.Name;
            };
            VerifySuggestion(flown("virage-nothing") == Benchmark.DefaultRoute,"a route this package does not have: the usual one is flown, the player is not held back");
            var said = File.ReadAllLines(log).Where(l => l.Contains("virage-nothing")).ToList();
            VerifySuggestion(said.Count == 1 && said[0].Contains(Benchmark.BuiltinRoute + ", " + Benchmark.DefaultRoute + ", atlantic, atlantic-day-night") && said[0].EndsWith("the route " + Benchmark.DefaultRoute + " is flown",StringComparison.Ordinal),
                "one line of the log names the route asked for, those of this package and the one flown: " + String.Join(" | ",said));
            VerifySuggestion(flown("atlantic") == "atlantic" && !File.ReadAllText(log).Contains("no such route"),"a route it has: flown, nothing to say");
        } finally { Benchmark.TracksForTests = tracksBefore; Benchmark.RouteForTests = routeBefore; Environment.SetEnvironmentVariable(Benchmark.RouteVariable,before); }
    }
    static void RouteWindow(string home) {
        var shell = new Shell(home,new Preferences { language = "en" },true);
        shell.hardware = Hardware.Sample();
        var game = shell.prefs.library[0];
        shell.Draw(); shell.AskBenchmark(game);
        Func<string,ComboBox> choice = key => LogicalAll<ComboBox>(shell.overlay).SingleOrDefault(c => NameOf(c) == shell.T(key));
        Func<List<string>> texts = () => LogicalTexts(shell.overlay).ToList();
        var routes = choice("benchRouteChoice");
        VerifySuggestion(routes != null && routes.Items.Count == shell.OfferedRoutes().Count && routes.SelectedIndex == 0,"route choice, the default first");
        var tool = LogicalAll<Button>(shell.overlay).Where(b => NameOf(b) == shell.T("open") + ", " + ProductNames.BenchTool).ToList();
        VerifySuggestion(texts().Contains(shell.BenchBy(shell.OfferedRoutes()[0])) && texts().Count(t => t == shell.T("benchPowered")) == 1 && tool.Count == 1,"its line, the tool named once");
        string page = null; var probe = OpenProbe; OpenProbe = url => page = url;
        try { tool[0].RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent)); } finally { OpenProbe = probe; }
        VerifySuggestion(page == ProductNames.BenchToolPage,"the tool's page: " + page);
        int variant = shell.OfferedRoutes().FindIndex(r => r == Benchmark.Weather);
        choice("benchCfgZones").SelectedIndex = 2;
        routes.SelectedIndex = variant;
        VerifySuggestion(Benchmark.Weather.Zones.Length == 5 && texts().Contains(shell.T("benchByVaried",5)),"the variant route's line");
        VerifySuggestion(Equals(((ComboBoxItem)routes.SelectedItem).Content,shell.T("benchRouteWeather")),"its name in the choice");
        VerifySuggestion(choice("benchCfgZones").Items.Count == 6 && choice("benchCfgZones").SelectedIndex == 0,"zones of the chosen route, all of them again");
        VerifySuggestion(shell.CloseTop() && shell.TopLayer == null,"Escape leaves the sheet");
        shell.AskBenchmark(game);
        VerifySuggestion(choice("benchRouteChoice").SelectedIndex == 0,"the choice lasts one window");
        shell.CloseTop();
        Environment.SetEnvironmentVariable("COROQ_BENCH_ROUTES","0");
        shell.AskBenchmark(game);
        VerifySuggestion(choice("benchRouteChoice") == null,"switched off: the default route alone");
    }
}
}
