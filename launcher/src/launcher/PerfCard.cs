// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    sealed class ProgressCard {
        internal BenchRun Run;
        internal TextBlock Line, Rate, RateOf, Slow, Made;
        internal Decorator Waits, Steps;
        internal WrapPanel Figures;
        internal FrameworkElement MadeBox;
        internal string Drawn, Waited;
        internal List<ScaleTransform> Fills = new List<ScaleTransform>();
        internal List<TextBlock> Names = new List<TextBlock>();
        internal double Widest;
    }
    ProgressCard perfCard;
    BenchRun demoBench;

    string LeftWords(double seconds) { return T("benchLeft",Length(seconds)); }
    double? WholeLeft(BenchRun run) {
        var p = run.Progress;
        if (p == null || !p.Left.HasValue) return null;
        if (run.Configs == null) return p.Left;
        return p.Left + Math.Max(0,run.Configs.Session.Configs.Count - run.Config) * Benchmark.Estimate(run.Plan,run.Timing ?? new Benchmark.Timing(),run.Route);
    }
    string ProgressWords(BenchRun run,bool zones,bool where = false) {
        var p = run.Progress;
        if (p == null || p.Now == BenchProgress.Stage.Loading && zones && run.Configs == null) return Cap(T("benchLoading"));
        if (p.Now == BenchProgress.Stage.Finishing) return T("benchFinishing");
        if (p.Now == BenchProgress.Stage.Waiting && zones) return T("benchWaitBar");
        var parts = new List<string>();
        if (run.Configs != null) {
            int all = run.Configs.Session.Configs.Count;
            parts.Add(T("perfSettingsOf",run.Config,all));
            if (!zones && run.Config >= 1 && run.Config <= all) parts.Add(ConfigWords(run.Configs.Session.Configs[run.Config - 1],null));
        } else if (run.Rounds > 1 && !p.Lap) parts.Add(T("perfRunOf",p.Run,run.Rounds));
        if (p.Now == BenchProgress.Stage.Loading) parts.Add(T("benchLoading"));
        else if (p.Lap) parts.Add(T("perfLap"));
        if (zones && p.Now != BenchProgress.Stage.Loading) parts.Add(T("perfZoneOf",p.Step + 1,Math.Max(1,p.Zones.Count)));
        if (where && (p.Now == BenchProgress.Stage.Approach || p.Now == BenchProgress.Stage.Flight) && p.Step < p.Zones.Count) parts.Add(ZoneName(run.Route,p.Zones[p.Step]));
        bool flying = p.Now != BenchProgress.Stage.Loading && p.Now != BenchProgress.Stage.Waiting;
        var left = zones == flying ? WholeLeft(run) : null;
        if (left >= 1) parts.Add(LeftWords(left.Value));
        return Cap(String.Join(Comma,parts));
    }

    void RunningCard(Panel body) {
        var run = demo ? demoBench : bench;
        if (run == null || !demo && playGame != perfGame) return;
        var card = new ProgressCard { Run = run };
        var stop = Btn(T("stopGame"),delegate { AskStop(playGame ?? perfGame,run); },"Ghost",Icons.Of("circle-stop"));
        var inside = Pane(body,T("perfRunning"),Side(LogButton(),stop),"flame");
        card.Line = Words("",14,20,P("Muted"),400,true); card.Line.Margin = new Thickness(0,-6,0,16); inside.Children.Add(card.Line);
        AutomationProperties.SetLiveSetting(card.Line,AutomationLiveSetting.Off);
        card.Waits = new Decorator(); inside.Children.Add(card.Waits);
        card.Steps = new Decorator(); inside.Children.Add(card.Steps);
        card.Figures = new WrapPanel { Margin = new Thickness(0,18,0,-4), Visibility = Visibility.Collapsed };
        card.Rate = CardFigure(card.Figures,T("perfRenderedNow"),FpsUnit);
        card.RateOf = (TextBlock)((StackPanel)card.Figures.Children[0]).Children[1];
        card.Slow = CardFigure(card.Figures,T("perfSlow"),null);
        card.Made = CardFigure(card.Figures,T("perfMadeNow"),null);
        card.MadeBox = (FrameworkElement)card.Figures.Children[2];
        inside.Children.Add(card.Figures);
        perfCard = card;
        CardShow();
        CardFigures();
    }
    TextBlock CardFigure(Panel parent,string label,string unit) {
        var figure = Headline("",26,32,P("Ink"));
        var line = new StackPanel { Orientation = Orientation.Horizontal };
        line.Children.Add(figure);
        if (unit != null) { var of = Words(unit,13,18,P("Muted")); of.VerticalAlignment = VerticalAlignment.Bottom; of.Margin = new Thickness(5,0,0,4); line.Children.Add(of); }
        var box = new StackPanel { Margin = new Thickness(0,0,40,4) };
        box.Children.Add(line); box.Children.Add(Words(label,13,18,P("Muted")));
        parent.Children.Add(box);
        return figure;
    }
    void CardSay(string words) {
        perfCard.Line.Text = words;
        perfCard.Line.Visibility = words.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
    }
    void CardShow() {
        var card = perfCard;
        if (card == null) return;
        var p = card.Run.Progress;
        if (p == null) { CardSay(ProgressWords(card.Run,false)); return; }
        string wanted = p.Now == BenchProgress.Stage.Waiting ? p.WaitingFor ?? "" : null;
        if (wanted != card.Waited) {
            card.Waited = wanted;
            card.Waits.Child = wanted == null ? null : Warning(Follow(T(Benchmark.WaitWords(wanted)),T("benchWaitWhat")),T("perfToGame"),ToGame);
        }
        CardSteps(card,p);
        double room = card.Names.Count == 0 ? 0 : ((FrameworkElement)card.Names[0].Parent).ActualWidth;
        bool named = room <= 0 || card.Widest <= room;
        CardSay(ProgressWords(card.Run,false,!named));
        for (int i = 0; i < card.Fills.Count; i++) {
            card.Names[i].Visibility = named ? Visibility.Visible : Visibility.Collapsed;
            card.Fills[i].ScaleX = i < p.Step || p.Now == BenchProgress.Stage.Finishing ? 1 : i > p.Step ? 0 : p.Fraction;
            card.Names[i].Foreground = P(i == p.Step && p.Now != BenchProgress.Stage.Loading ? "Ink" : "Faint");
        }
    }
    void CardSteps(ProgressCard card,BenchProgress p) {
        string key = String.Join(",",p.Zones);
        if (key == card.Drawn) return;
        card.Drawn = key;
        card.Fills.Clear(); card.Names.Clear();
        var steps = new ZoneCells { Axis = 0 };
        foreach (int zone in p.Zones) {
            ScaleTransform fill;
            string where = ZoneName(card.Run.Route,zone);
            var cell = new StackPanel();
            cell.Children.Add(Progress(0,out fill,6));
            var name = Words(where,12.5,17,P("Faint")); name.Margin = new Thickness(0,7,0,0); cell.Children.Add(name);
            card.Fills.Add(fill); card.Names.Add(name);
            steps.Children.Add(cell);
        }
        card.Widest = Widest(card.Names.Select(n => n.Text),12.5);
        steps.SizeChanged += (s,e) => { if (e.WidthChanged && perfCard == card) CardShow(); };
        card.Steps.Child = steps;
    }
    void CardFigures() {
        var card = perfCard;
        if (card == null) return;
        var run = card.Run;
        if (!run.Rate.HasValue && run.Slow == 0) { card.Figures.Visibility = Visibility.Collapsed; return; }
        card.Figures.Visibility = Visibility.Visible;
        card.Rate.Text = run.Rate.HasValue ? Rate(run.Rate) : Rate(0);
        card.RateOf.Text = T("perfRenderedNow") + FlowBeside(run.Flow);
        card.Slow.Text = Whole(run.Slow);
        card.Made.Text = Whole(run.Made);
        card.MadeBox.Visibility = run.Made > 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    void ShowProgress(BenchRun run,List<Benchmark.Event> events) {
        run.Progress = BenchProgress.Of(events,run.Plan,run.Route,run.Timing,run.StartNs,Benchmark.NowNs());
        SayBench(ProgressWords(run,true));
        if (perfCard == null || perfCard.Run != run || !IsVisible || WindowState == WindowState.Minimized) return;
        CardShow();
        if (run.Reading || run.Progress.Now == BenchProgress.Stage.Loading || SynchronizationContext.Current == null) return;
        run.Reading = true;
        if (run.Frames == null) run.Frames = new BenchFrames(Path.Combine(run.Folder,"presents.csv"));
        var windows = BenchFrames.Measured(events,run.Plan);
        Task.Run(() => { run.Frames.Follow(windows); return BenchPipelines.CompiledSoFar(run.Folder,run.Plan); }).ContinueWith(t => {
            run.Reading = false;
            if (t.Status != TaskStatus.RanToCompletion || bench != run) return;
            run.Rate = run.Frames.Rate; run.Flow = run.Frames.Flow; run.Slow = run.Frames.Slow; run.Made = t.Result;
            Guard(CardFigures);
        },TaskScheduler.FromCurrentSynchronizationContext());
    }
    void SayStopping(string words) {
        SayBench(words);
        if (perfCard != null) CardSay(words);
    }
    void ToGame() { if (!demo) EngineWindow.Show(); }
}
}
