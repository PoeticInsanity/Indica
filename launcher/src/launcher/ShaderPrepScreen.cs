// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    internal sealed class ShaderSummary {
        internal int Games, Ready, Busy, Queued, Done, Total, Left;
        internal double Percent { get { return Total > 0 ? Math.Min(1.0,(double)Done / Total) : 0; } }
    }

    ShaderSummary ShaderPrepSummary() {
        var summary = new ShaderSummary();
        foreach (var g in prefs.library) {
            var s = ShadersOf(g);
            summary.Games++;
            if (s.EssentialReady) summary.Ready++;
            if (s.Running) summary.Busy++;
            if (s.Phase == ShaderPhase.Queued) summary.Queued++;
            int total = ShaderState.EssentialTotal(g), done = s.EssentialReady ? total : ShaderState.EssentialDone(g);
            summary.Total += Math.Max(0,total); summary.Done += Math.Max(0,done);
            if (!s.EssentialReady) summary.Left++;
        }
        return summary;
    }

    FrameworkElement ShaderPrepPage() {
        var body = new StackPanel();
        var summaryPane = Pane(body);
        var ready = Headline("",22,28,P("Ink"),true);
        var counts = Words("",14,20,P("Muted"),400,true);
        var busy = Words("",13,18,P("Muted"),400,true);
        ScaleTransform fill;
        var bar = Progress(0,out fill,QueueBar,new Thickness(0,10,0,0));
        var prepare = Btn(T("warmAll"),PrepareAllShaders,"Button",Icons.Of("zap"));
        var pause = Btn(T("pause"),PauseAllShaders,"Ghost",Icons.Of("pause"));
        var actions = new Flow(new UIElement[]{ prepare, pause }) { Margin = new Thickness(0,10,0,0) };
        Action say = delegate {
            var now = ShaderPrepSummary();
            ready.Text = T("shaderPrepReady",now.Ready,now.Games);
            counts.Text = T("shaderPrepShaders",Grouped(now.Done),Grouped(now.Total));
            busy.Text = T("shaderPrepBusy",now.Busy,now.Queued);
            busy.Visibility = now.Games > 0 ? Visibility.Visible : Visibility.Collapsed;
            bar.Visibility = now.Total > 0 ? Visibility.Visible : Visibility.Collapsed;
            Motion.To(fill,ScaleTransform.ScaleXProperty,now.Percent,600);
            prepare.IsEnabled = !working && prefs.library.Any(g => OffersPrep(ShadersOf(g)));
            pause.IsEnabled = ShaderQueue().Count > 0;
        };
        summaryPane.Children.Add(ready);
        summaryPane.Children.Add(counts);
        summaryPane.Children.Add(bar);
        summaryPane.Children.Add(busy);
        summaryPane.Children.Add(actions);
        AutomationProperties.SetName(summaryPane,T("shaderPrepNav"));
        var cards = new StackPanel();
        body.Children.Add(cards);
        if (prefs.library.Count == 0) {
            cards.Children.Add(Nothing(T("shaderPrepNone"),null));
        } else {
            foreach (var g in prefs.library.ToList()) cards.Children.Add(ShaderPrepCard(g));
        }
        say();
        pageSays.Add(say);
        return PageView("shaders",T("shaderPrepNav"),body);
    }

    static bool OffersPrep(ShaderState s) {
        return s.Offers(ShaderAct.Prepare) || s.Offers(ShaderAct.PrepareRest) || s.Offers(ShaderAct.Resume) || s.Offers(ShaderAct.Retry);
    }

    FrameworkElement ShaderPrepCard(GameEntry g) {
        var host = new StackPanel { Margin = new Thickness(0,0,0,18) };
        var head = new DockPanel { Margin = new Thickness(0,0,0,8) };
        head.Children.Add(Headline(g.Title,16,22,P("Ink")));
        var tail = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(16,0,0,0) };
        var status = Words("",13,18,P("Ink"),500); status.TextAlignment = TextAlignment.Right;
        var count = Words("",12.5,17,P("Muted")); count.Margin = new Thickness(14,0,0,0);
        tail.Children.Add(status); tail.Children.Add(count);
        DockPanel.SetDock(tail,Dock.Right); head.Children.Add(tail);
        host.Children.Add(head);
        ScaleTransform fill;
        var bar = Progress(0,out fill,QueueBar,new Thickness(0,0,0,8));
        host.Children.Add(bar);
        host.Children.Add(ShaderPane(g));
        Action say = delegate {
            var s = ShadersOf(g);
            status.Text = ShaderWord(s);
            int total = ShaderState.EssentialTotal(g);
            count.Text = T("shaderPrepCount",Grouped(s.EssentialReady ? total : ShaderState.EssentialDone(g)),Grouped(total));
            bar.Visibility = s.Percent.HasValue ? Visibility.Visible : Visibility.Collapsed;
            Motion.To(fill,ScaleTransform.ScaleXProperty,s.EssentialReady ? 1.0 : (s.Percent ?? 0),600);
        };
        say();
        pageSays.Add(say);
        AutomationProperties.SetName(host,g.Title + ", " + ShaderWord(ShadersOf(g)));
        return host;
    }
}
}
