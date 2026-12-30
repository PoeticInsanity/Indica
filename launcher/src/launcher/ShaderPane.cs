// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Animation;

namespace Coroq {
internal sealed partial class Shell {
    const double PaneBar = 8, QueueBar = 4;

    bool PaneShows(ShaderState s) { return !playing && s.Phase != ShaderPhase.Ready && s.Phase != ShaderPhase.Unavailable && CopyIssue(s.Game) == null; }
    static bool PaneWorks(ShaderState s) { return s.Running || s.Phase == ShaderPhase.ToPrepare || s.Phase == ShaderPhase.Rebuild || s.Phase == ShaderPhase.Queued; }

    StackPanel shaderPane;
    void PointAtShaders() {
        LayRoot();
        var face = shaderPane == null ? null : shaderPane.Children.OfType<Plate>().FirstOrDefault();
        if (face == null) return;
        face.BringIntoView();
        if (Motion.Still) return;
        var ring = new SolidColorBrush(pal["AccentLine"]);
        var back = new ColorAnimation(pal[ShadersOf(current).Running ? "WorkEdge" : "PaneEdge"],TimeSpan.FromMilliseconds(900)) { BeginTime = TimeSpan.FromMilliseconds(300) };
        face.Stroke = ring; ring.BeginAnimation(SolidColorBrush.ColorProperty,back);
    }

    FrameworkElement ShaderPane(GameEntry g) {
        var host = shaderPane = new StackPanel();
        string shown = null;
        TextBlock made = null, time = null, held = null; ScaleTransform fill = null;
        Action say = delegate {
            var s = ShadersOf(g);
            string key = !PaneShows(s) ? null : String.Join("|",s.Phase,s.EssentialReady,s.Stopping,s.Can,s.Main,s.Running && !s.Percent.HasValue,PaneBarShown(s));
            if (key != shown) {
                bool had = host.IsKeyboardFocusWithin;
                shown = key; made = time = held = null; fill = null;
                host.Children.Clear();
                if (key != null) BuildShaderPane(host,g,s,out made,out time,out held,out fill);
                if (had && host.IsVisible) { var first = Below<Button>(host).FirstOrDefault(b => b.IsEnabled); if (first != null) first.Focus(); }
            }
            if (key == null) return;
            made.Text = PaneMade(s); time.Text = PaneTime(s);
            time.Visibility = time.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
            SayHeld(held,s);
            if (fill != null && s.Percent.HasValue) Motion.To(fill,ScaleTransform.ScaleXProperty,s.Percent.Value,600);
        };
        say(); pageSays.Add(say);
        return host;
    }
    static bool PaneBarShown(ShaderState s) {
        switch (s.Phase) {
            case ShaderPhase.Preparing: case ShaderPhase.Stalled: return true;
            case ShaderPhase.Paused: case ShaderPhase.Stopped: return s.Percent.HasValue && s.Percent.Value > 0;
            default: return false;
        }
    }
    void BuildShaderPane(Panel host,GameEntry g,ShaderState s,out TextBlock made,out TextBlock time,out TextBlock held,out ScaleTransform fill) {
        fill = null;
        var tools = new Flow { Right = true };
        if (PaneWorks(s) && !s.Stopping) {
            var pace = (FrameworkElement)WarmModeChoice();
            pace.ToolTip = T("warmMode"); pace.VerticalAlignment = VerticalAlignment.Center;
            tools.Children.Add(pace);
        }
        foreach (var b in PaneButtons(g,s)) { b.VerticalAlignment = VerticalAlignment.Center; tools.Children.Add(b); }
        var title = Headline(T("shaderPane"),16,22,P("Ink")); title.VerticalAlignment = VerticalAlignment.Center;
        var body = Pane(host,null,null,s.Running ? "flame" : null);
        AutomationProperties.SetName((FrameworkElement)host.Children[host.Children.Count - 1],T("shaderPane"));
        ((FrameworkElement)host.Children[host.Children.Count - 1]).Margin = new Thickness(0,0,0,26);
        body.Children.Add(new SideRow(title,tools.Children.Count > 0 ? tools : null));
        if (PaneBarShown(s)) {
            var bar = Progress(s.Percent ?? -1,out fill,PaneBar,new Thickness(0,12,0,0));
            if (!s.Running) bar.Opacity = 0.55;
            body.Children.Add(bar);
        }
        made = Words("",13,18,P("Muted"),400,true); time = Words("",13,18,P("Muted"));
        body.Children.Add(new SideRow(made,time) { Below = 2, Least = 200, Margin = new Thickness(0,9,0,0) });
        body.Children.Add(held = HeldLine(4));
        string why = s.Phase == ShaderPhase.Rebuild ? null : WhyAgain(g);
        if (why != null) { var line = Words(why,13,18,P("Muted"),400,true); line.Margin = new Thickness(0,4,0,0); body.Children.Add(line); }
    }
    TextBlock HeldLine(double above) {
        var line = Words("",13,18,P("Muted"),400,true);
        line.Margin = new Thickness(0,above,0,0); line.Visibility = Visibility.Collapsed;
        return line;
    }
    void SayHeld(TextBlock line,ShaderState s) {
        line.Text = s.Held ? T("warmHeld") : "";
        line.Visibility = s.Held ? Visibility.Visible : Visibility.Collapsed;
    }
    IEnumerable<Button> PaneButtons(GameEntry g,ShaderState s) {
        Func<ShaderAct,string,Button> act = (what,label) => Small(Btn(label ?? ShaderActWord(what),delegate { DoShaders(g,what); },"Button",Icons.Of(ActIcon(what))));
        Func<ShaderAct,bool> open = what => what != s.Main && s.Offers(what);
        if (s.Phase == ShaderPhase.Stopped || s.Phase == ShaderPhase.Stalled || s.Phase == ShaderPhase.Partial) yield return Small(Btn(T("shaderLog"),ShowShaderLog,"Ghost",Icons.Of("scroll-text")));
        if (open(ShaderAct.Retry)) yield return act(ShaderAct.Retry,null);
        if (open(ShaderAct.Pause)) { yield return act(ShaderAct.Pause,null); yield break; }
        if (open(ShaderAct.Resume)) { yield return act(ShaderAct.Resume,null); yield break; }
        if (s.Phase == ShaderPhase.Queued && open(ShaderAct.Cancel)) { yield return act(ShaderAct.Cancel,null); yield break; }
        if (s.Phase == ShaderPhase.Rest && open(ShaderAct.PrepareRest)) yield return act(ShaderAct.PrepareRest,null);
        else if (s.Phase == ShaderPhase.Partial && open(ShaderAct.Prepare)) yield return act(ShaderAct.Prepare,T("shaderPaneAgain"));
        else if (open(ShaderAct.Prepare)) yield return act(ShaderAct.Prepare,T("warmUp"));
    }
    string PaneMade(ShaderState s) {
        string count = s.Total > 0 ? T(s.Renews ? s.CanWait ? "shaderPaneMeanwhile" : "shaderPaneOf" : !s.Complete ? "shaderPanePart" : !s.EssentialReady ? "shaderPaneOf" : s.CanWait ? "shaderPaneMeanwhile" : "shaderPaneEssential",Grouped(s.Done),Grouped(s.Total)) : "";
        switch (s.Phase) {
            case ShaderPhase.Preparing:
                if (s.Stopping && launchAfterWarm == s.Game) return count;
                if (s.Step == ShaderStep.Finishing && !s.Stopping && !warmValue.Finishing && s.Still > 0) return T(s.CanWait && s.Offers(ShaderAct.Play) ? "shaderPaneDriverPlay" : "shaderPaneDriver");
                if (s.Stopping || s.Step == ShaderStep.Finishing) return T("shaderPaneSaving");
                if (s.Step == ShaderStep.Reading) return warmRead > 0 ? T("shaderPaneRead",Grouped(warmRead)) : T("shaderPaneReading");
                return s.Step == ShaderStep.Counting ? T("shaderPaneCounting") : count;
            case ShaderPhase.Stalled: return T("shaderPaneStill");
            case ShaderPhase.Stopped: return s.Failure ?? T("playHeld");
            case ShaderPhase.Renewed: return T("shaderPaneRenewed",Grouped(s.Renewed));
            case ShaderPhase.World: return T("shaderPaneWorld",Grouped(s.World));
            case ShaderPhase.Partial: return T("shaderPaneFailed",Grouped(Math.Max(1,s.Failed)));
            case ShaderPhase.Rest: return T("shaderPaneRest",Grouped(s.Rest > 0 ? s.Rest : ShaderPace.RestOf(s.Game)));
            case ShaderPhase.Rebuild: return WhyAgain(s.Game);
            case ShaderPhase.Queued: return warmGame != null && warmGame != s.Game ? T("playAfterGame",warmGame.Title) : T("shaderPaneFirst");
            default: return count.Length > 0 && s.Done > 0 ? count : T("shaderPaneFirst");
        }
    }
    string WhyAgain(GameEntry g) {
        if (g.shaders == "ready" || g.staleBy == null) return null;
        return T(g.staleBy == "driver" ? "playNewDriver" : g.staleBy == "folder" ? "playNewFolder" : g.staleBy == WindowsCache.Cause ? "playEmptied" : "playNewEngine");
    }
    string PaneTime(ShaderState s) {
        if (s.Stopping || s.Phase == ShaderPhase.Stalled || s.Phase == ShaderPhase.Partial) return "";
        var left = s.Running && s.ThenPlay ? s.UntilPlay : s.Left;
        if (!left.Known) return "";
        string time = ShaderTimeText(left);
        if (s.Running) return s.ThenPlay && s.EssentialReady ? T("shadersThenPlayIn",time) : Cap(T("shadersLeft",time));
        return s.EssentialReady || !CompleteChosen ? Cap(time) : T("shaderPaneTimes",time,ShaderTimeText(ShaderTimeFor(s.Game,true,prefs.warmMode)));
    }
    void ShowShaderLog() {
        if (demo) return;
        string log = WarmLog;
        if (File.Exists(log)) Open(log); else Reveal(home);
    }

    FrameworkElement QueuePane() {
        var host = new StackPanel();
        string shown = null;
        var says = new List<Action>();
        Action say = delegate {
            var queue = playing ? new List<ShaderState>() : ShaderQueue();
            string key = queue.Count < 2 ? null : String.Join("|",queue.Select(s => s.Game.path + s.Phase + s.Stopping));
            if (key != shown) {
                shown = key; says.Clear(); host.Children.Clear();
                if (key != null) BuildQueue(host,queue,says);
            }
            foreach (var one in says) one();
        };
        say(); pageSays.Add(say);
        return host;
    }
    void BuildQueue(Panel host,List<ShaderState> queue,List<Action> says) {
        var tools = new Flow(new UIElement[] {
            Small(Btn(T("warmToTray"),ToTray,"Ghost",Icons.Of("shrink"))),
            Small(Btn(T("queuePause"),PauseAllShaders,"Button",Icons.Of("pause"))) }) { Right = true };
        var more = Small(Btn("",delegate { section = "storage"; Go("settings"); },"IconStyle",Icons.Of("settings")));
        more.ToolTip = T("queueSettings"); AutomationProperties.SetName(more,T("queueSettings")); tools.Children.Insert(0,more);
        var title = Headline(T("queueTitle",queue.Count),16,22,P("Ink")); title.VerticalAlignment = VerticalAlignment.Center;
        var body = Pane(host,null,null,"flame");
        var face = (FrameworkElement)host.Children[host.Children.Count - 1];
        face.Margin = new Thickness(0,0,0,22); AutomationProperties.SetName(face,T("queueTitle",queue.Count));
        body.Children.Add(new SideRow(title,tools));
        for (int i = 0; i < queue.Count; i++) body.Children.Add(QueueRow(queue[i].Game,i,says));
        var first = queue[0].Game; var held = HeldLine(12);
        body.Children.Add(held);
        says.Add(delegate { SayHeld(held,ShadersOf(first)); });
    }
    FrameworkElement QueueRow(GameEntry g,int place,List<Action> says) {
        var row = new Grid { Margin = new Thickness(0,12,0,0) };
        foreach (var width in new[]{ GridLength.Auto, new GridLength(1,GridUnitType.Star), new GridLength(150), GridLength.Auto }) row.ColumnDefinitions.Add(new ColumnDefinition { Width = width });
        var cover = CoverBox(g,36,48,"thumb",false); cover.Margin = new Thickness(0,0,14,0); row.Children.Add(cover);
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0,0,16,0) }; Grid.SetColumn(words,1); row.Children.Add(words);
        words.Children.Add(Words(g.Title,14,20,P("Ink"),500));
        var line = Words("",13,18,P("Muted")); words.Children.Add(line);
        var pace = new StackPanel { VerticalAlignment = VerticalAlignment.Center }; Grid.SetColumn(pace,2); row.Children.Add(pace);
        var state = Words("",13,18,P("Ink"),500); state.TextAlignment = TextAlignment.Right; pace.Children.Add(state);
        ScaleTransform fill;
        var bar = Progress(0,out fill,QueueBar,new Thickness(0,6,0,0)); pace.Children.Add(bar);
        var acts = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(16,0,0,0) }; Grid.SetColumn(acts,3); row.Children.Add(acts);
        var up = QueueButton(g,"chevron-up","queueUp",delegate { QueueUp(g); }); up.Visibility = place > 1 ? Visibility.Visible : Visibility.Hidden;
        acts.Children.Add(place == 0 ? QueueButton(g,"pause","pause",delegate { DoShaders(g,ShaderAct.Pause); }) : up);
        acts.Children.Add(QueueButton(g,"x",place == 0 ? "cancel" : "queueRemove",delegate { DoShaders(g,ShaderAct.Cancel); }));
        says.Add(delegate {
            var s = ShadersOf(g);
            line.Text = s.Running ? s.Left.Known ? Cap(T("shadersLeft",ShaderTimeText(s.Left))) : RunStep(s) : s.Left.Known ? Cap(ShaderTimeText(s.Left)) : ShaderWord(s);
            state.Text = s.Running && s.Percent.HasValue ? ShaderPercent(s) : s.Running ? T("shadersPreparing") : T("queued");
            state.Foreground = P(s.Running ? "Ink" : "Faint");
            bar.Visibility = s.Running ? Visibility.Visible : Visibility.Collapsed;
            Motion.To(fill,ScaleTransform.ScaleXProperty,s.Percent ?? 0,600);
        });
        AutomationProperties.SetName(row,g.Title);
        return row;
    }
    Button QueueButton(GameEntry g,string icon,string word,Action act) {
        var b = Small(Btn("",act,"IconStyle",Icons.Of(icon)));
        b.ToolTip = T(word); AutomationProperties.SetName(b,T(word) + ", " + g.Title);
        return b;
    }
    void QueueUp(GameEntry g) {
        int at = warmQueue.IndexOf(g);
        if (demo || at < 1) return;
        warmQueue.RemoveAt(at); warmQueue.Insert(at - 1,g);
        RefreshWarm();
    }

    bool PlayGate(GameEntry g) {
        if (!g.preload || !Product.PreloadAllowed || !(demo || Precompile.Available)) {
            PlayLog(g,"starts without the preparation's gate: " + (!g.preload ? "its shader preload is off"
                : !Product.PreloadAllowed ? "the preparation is off (COROQ_PIPELINE_PRECOMPILE=0)" : "the engine's precompile unavailable"));
            return false;
        }
        if (g.shaders == "ready") { PlayLog(g,"Essential ready, starts"); return false; }
        if (FirstStateOf(g) == "launchOnce") { PlayLog(g,"nothing to prepare before a first launch, starts"); return false; }
        if (warmThenPlay == g && warmGame == g) { OpenShaders(g); return true; }
        PlayLog(g,"Essential not ready, the gate shown");
        ShowGate(g);
        return true;
    }
    const double GateWidth = 520;
    void GateChoice(GameEntry g,string choice) { PlayLog(g,"the gate: " + choice); }
    string GateText(GameEntry g) {
        var s = ShadersOf(g);
        bool rest = RestWaited(g);
        var wait = !rest && s.UntilPlay.Known ? s.UntilPlay : s.Wait;
        string all = wait.Known ? ShaderTimeText(wait) : null, first = s.UntilPlay.Known ? ShaderTimeText(s.UntilPlay) : all;
        if (!Precompile.NeededFirst) return all == null ? T("gateBody") : first == all ? T("gateBodyTime",all) : T("gateBodyTwo",all,first);
        var needed = NeededTimeFor(g);
        if (!rest) all = ShaderTimeText(ShaderTimeFor(g,true,prefs.warmMode));
        string now = needed.Known ? T("gateNeededSoon",ShaderTimeText(needed)) : T("gateNeededNow");
        return all == null ? now : Follow(now,first == all ? T("gateAll",all) : T("gateAllTwo",all,first));
    }
    void ShowGate(GameEntry g) {
        var sheet = OpenSheet(T("gateTitle"),GateText(g),GateWidth);
        if (WhyAgain(g) != null) { var why = Words(WhyAgain(g),13.5,20,P("Muted"),400,true); why.Margin = new Thickness(0,12,0,0); sheet.Body.Children.Add(why); }
        string choice = "cancelled";
        Action then = null;
        Func<string,string,Action,string,Button> way = (label,said,act,style) => Btn(label,delegate { choice = said; then = act; sheet.Close(); },style);
        sheet.Closed = delegate { if (choice == "cancelled") QuickPlay.ClearPending(); GateChoice(g,choice); if (then != null) then(); };
        Func<string,Button> now = style => way(T("playNow"),"play now",delegate { Launch(g,true); },style), whole = style => way(T("prepareThenPlay"),"prepare, then play",delegate { PrepareThenPlay(g); },style);
        var cancel = Btn(T("cancel"),delegate { sheet.Close(); },"Ghost");
        if (Precompile.NeededFirst) sheet.Foot(cancel,whole("Button"),now("Primary")); else sheet.Foot(cancel,now("Button"),whole("Primary"));
    }
}
}
