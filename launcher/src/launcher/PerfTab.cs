// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    FrameworkElement PerformanceTab(GameEntry g) {
        var body = new Columns { MinColumn = 440 };
        if ((Benchmark.Supports(g) && Benchmark.Available) || demo) BenchCard(body,g);
        GameOptions(body,g);
        SessionsCard(body,g);
        return TabView(TabKey(g,"performance"),body);
    }
    void OpenPerformance(GameEntry g,string view,string folder) {
        OpenTab(g,"performance");
        if (view == "runs" || view == "series" || view == "compare") ShowBenchHistory(g);
    }
    void BenchCard(Panel column,GameEntry g) {
        var card = Card(column,T("benchButton"),null);
        double fps = demo && g.benchAt == 0 ? 59.2 : g.benchFps;
        long at = demo && g.benchAt == 0 ? DateTimeOffset.UtcNow.AddDays(-1).ToUnixTimeSeconds() : g.benchAt;
        string last = at > 0 ? T(g.benchPartial ? "benchLastPartial" : "benchLast",fps.ToString("0.0",locale.Culture),
            DateTimeOffset.FromUnixTimeSeconds(at).ToLocalTime().ToString("d",locale.Culture)) : null;
        if (last != null) { var said = Text(last,13,P("Muted")); said.Margin = new Thickness(0,2,0,0); card.Children.Add(said); }
        var actions = Actions(card,last != null ? 14 : 4);
        var run = Add(actions,Btn(T("benchStart"),delegate { StartBenchmark(g); },"Button",GlyphOf(0xEC4A)));
        run.IsEnabled = demo || (!working && (warmGame == null || warmGame == bgWarm));
        WhilePlaying(run);
        tourTargets["bench"] = run;
        Add(actions,Btn(T("benchHistory"),delegate { ShowBenchHistory(g); },"Ghost",GlyphOf(0xE81C)));
    }
}
}
