// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Media;

namespace Coroq {
internal sealed class ShotStrip : Panel {
    internal const int Most = 8;
    const double Gap = 12, Least = 175, Height = 92;
    static int Count(double width) { return Math.Max(1,Math.Min(Most,(int)((width + Gap) / (Least + Gap)))); }
    protected override Size MeasureOverride(Size available) {
        double width = Double.IsInfinity(available.Width) ? ContentColumn.Widest : available.Width;
        int n = Count(width);
        for (int i = 0; i < InternalChildren.Count; i++) {
            InternalChildren[i].Visibility = i < n ? Visibility.Visible : Visibility.Collapsed;
            InternalChildren[i].Measure(new Size(Math.Max(0,(width - Gap * (n - 1)) / n),Height));
        }
        return new Size(width,InternalChildren.Count == 0 ? 0 : Height);
    }
    protected override Size ArrangeOverride(Size final) {
        int n = Count(final.Width);
        double wide = Math.Max(0,(final.Width - Gap * (n - 1)) / n);
        for (int i = 0; i < InternalChildren.Count && i < n; i++) InternalChildren[i].Arrange(new Rect(i * (wide + Gap),0,wide,Height));
        return final;
    }
}

internal sealed partial class Shell {
    static readonly TimeSpan HomeFresh = TimeSpan.FromSeconds(30), ChecksFresh = TimeSpan.FromSeconds(5);
    const int PictureAfter = 10;
    readonly Dictionary<string,List<HardwareCheck>> checksSeen = new Dictionary<string,List<HardwareCheck>>(Files.Names);
    DateTime checksRead;
    sealed class HomeFacts {
        internal string Save;
        internal DateTime? SaveAt;
        internal double? Progress;
        internal BenchRecord Bench;
        internal List<PastSession> Sessions = new List<PastSession>();
        internal List<Screenshot> Shots = new List<Screenshot>();
        internal DateTime Read;
        internal bool Reading, Again;
    }
    readonly Dictionary<string,HomeFacts> homeFacts = new Dictionary<string,HomeFacts>(Files.Names);

    HomeFacts FactsOf(GameEntry g) {
        HomeFacts facts;
        if (homeFacts.TryGetValue(g.path,out facts) && (demo || facts.Reading || DateTime.UtcNow - facts.Read < HomeFresh)) return facts;
        if (demo) return homeFacts[g.path] = DemoFacts(g);
        if (facts == null) homeFacts[g.path] = facts = new HomeFacts { Sessions = SessionsOf(g) };
        facts.Reading = true;
        string path = g.path, data = prefs.ActiveData, runs = Benchmark.Supports(g) ? Benchmark.Runs(home) : null, played = TitleFolder(g), shots = ScreenshotsFolder(), kept = KeptScreenshots(home);
        bool only = prefs.library.Count == 1;
        var since = playing && playGame == g ? playStarted : DateTime.MaxValue;
        Task.Run(() => ReadFacts(path,data,runs,played,shots,kept,only,since)).ContinueWith(t => Dispatcher.BeginInvoke(new Action(delegate {
            facts.Reading = false;
            if (t.IsFaulted) { facts.Read = DateTime.UtcNow; return; }
            homeFacts[path] = t.Result;
            if (facts.Again) t.Result.Read = DateTime.MinValue;
            SayPlay();
        })));
        return facts;
    }
    void ReadFactsAgain(GameEntry g) {
        HomeFacts facts;
        if (homeFacts.TryGetValue(g.path,out facts)) { facts.Again = facts.Reading; facts.Read = DateTime.MinValue; }
        SayPlay();
    }
    static string TitleId(string path) {
        try { return path == null ? null : GamePackage.Read(Path.GetDirectoryName(path)).Id; }
        catch (Exception e) { if (!(e is Problem || Diagnostics.Unavailable(e))) throw; return null; }
    }
    static HomeFacts ReadFacts(string path,string data,string runs,string played,string shots,string kept,bool only,DateTime since) {
        var facts = new HomeFacts { Read = DateTime.UtcNow };
        try {
            string title = TitleId(path);
            var slots = SaveFiles.List(data).Where(s => title != null ? String.Equals(s.Title,title,StringComparison.OrdinalIgnoreCase) : only).ToList();
            var newest = slots.FirstOrDefault(StorySave) ?? slots.FirstOrDefault();
            if (newest != null) { facts.Save = newest.Label; facts.SaveAt = newest.Saved ?? newest.Time; facts.Progress = newest.Progress; }
        } catch (Exception e) { if (!(e is Problem || Diagnostics.Unavailable(e))) throw; }
        try { facts.Bench = runs == null ? null : BenchHistory.Load(runs,12).FirstOrDefault(r => r.Complete); }
        catch (Exception e) { if (!(e is Problem || Diagnostics.Unavailable(e))) throw; }
        if (SessionHistory.Enabled) facts.Sessions = SessionHistory.Read(played);
        facts.Shots = Screenshots(shots,kept).Where(s => s.Time >= since || facts.Sessions.Any(p => s.Time >= p.Started.Value && s.Time <= p.Started.Value.AddSeconds(p.seconds + PictureAfter))).Take(ShotStrip.Most).ToList();
        return facts;
    }
    static bool StorySave(SaveSlot s) { return s.Progress.HasValue || (s.Name ?? "").StartsWith("SLOT",StringComparison.OrdinalIgnoreCase); }
    HomeFacts DemoFacts(GameEntry g) {
        if (g.lastPlayed <= 0) return new HomeFacts();
        var newest = SaveSamples().First(StorySave);
        return new HomeFacts { Save = newest.Label, SaveAt = newest.Time, Progress = newest.Progress, Bench = DemoRuns().First(r => r.Complete), Sessions = DemoSessions(), Shots = DemoScreenshots() };
    }

    string Moment(DateTime utc,bool exact = false) {
        DateTime local = utc.ToLocalTime(), now = Now.ToLocalTime();
        string time = Locale.Clock(local);
        int days = (now.Date - local.Date).Days;
        if (days == 0) return T("momentToday",time);
        if (days == 1) return T("momentYesterday",time);
        string day = local.ToString(T(local.Year == now.Year ? "momentDayMonth" : "momentDayYear"),locale.Culture);
        return exact ? T("momentDay",day,time) : T("momentDate",day);
    }
    static string[] Figures(string said) {
        var parts = new List<string>();
        foreach (Match m in Regex.Matches(said ?? "",@"(\d[\d.,\u00A0\u202F]*)\s*([^\d]*)")) { parts.Add(m.Groups[1].Value.Trim('\u00A0','\u202F')); parts.Add(m.Groups[2].Value.Trim()); }
        return parts.ToArray();
    }
    string SaveLine(HomeFacts facts) {
        if (facts.Save == null) return null;
        string percent = facts.Progress.HasValue ? T("percent",(facts.Progress.Value * 100).ToString("0.0",locale.Culture)) : null;
        if (!facts.SaveAt.HasValue) return locale.Listed(facts.Save,percent);
        string at = Whole(Moment(facts.SaveAt.Value));
        return percent == null ? T("saveLineSaved",facts.Save,at) : T("saveLineAt",facts.Save,percent,at);
    }
    static string Whole(string words) { return words.Replace(' ','\u00A0'); }

    const double FactWidest = 226;
    FrameworkElement GameFacts(GameEntry g) {
        var host = new Border();
        string shown = null;
        Action say = delegate {
            var list = FactsShown(g,FactsOf(g));
            string key = String.Join("|",list.Select(f => f.Label + "=" + String.Join(" ",f.Parts) + "=" + f.Note));
            if (key == shown) return;
            shown = key;
            host.Margin = new Thickness(0,0,0,list.Count == 0 ? 0 : 24);
            if (list.Count == 0) { host.Child = null; return; }
            var row = (PaneRow)Facts(list.ToArray());
            TextElement.SetFontFamily(row,Theme.Text);
            foreach (UIElement fact in row.Children) { fact.Measure(new Size(Double.PositiveInfinity,Double.PositiveInfinity)); row.Least = Math.Max(row.Least,Math.Min(FactWidest,Math.Ceiling(fact.DesiredSize.Width))); }
            while (row.Children.Count < 4) row.Children.Add(new Border());
            host.Child = row;
        };
        say(); pageSays.Add(say);
        return host;
    }
    List<Fact> FactsShown(GameEntry g,HomeFacts facts) {
        var list = new List<Fact>();
        var sessions = facts.Sessions;
        Action times = delegate { OpenPerformance(g,"sessions"); };
        if (g.playSeconds > 0) {
            int recent = sessions.Count(s => s.Started.HasValue && Now - s.Started.Value < TimeSpan.FromDays(14));
            list.Add(new Fact { Label = T("factPlayed"), Parts = Figures(Played(g.playSeconds)), Note = recent == 0 ? null : recent == 1 ? T("factSession") : T("factSessions",recent), Act = times });
        }
        var last = sessions.FirstOrDefault(s => s.Started.HasValue);
        if (last != null) list.Add(new Fact { Label = T("homeLastSession"), Parts = Figures(Played(Math.Max(60,last.seconds))), Note = last.Crashed ? T("factCrashed",Moment(last.Started.Value)) : Cap(Moment(last.Started.Value)), Act = times });
        else if (g.lastPlayed > 0) list.Add(new Fact { Label = T("homeLastSession"), Parts = new[]{ "", Cap(Moment(g.LastPlayed.Value)) }, Act = times });
        if (facts.Save != null) {
            string at = facts.SaveAt.HasValue ? T("saveLine",facts.Save,Moment(facts.SaveAt.Value)) : facts.Save;
            list.Add(new Fact { Label = T("factSave"), Parts = facts.Progress.HasValue ? new[]{ (facts.Progress.Value * 100).ToString("0.0",locale.Culture), "%" } : new[]{ "", facts.Save },
                Note = facts.Progress.HasValue || !facts.SaveAt.HasValue ? at : Cap(Moment(facts.SaveAt.Value)), Act = delegate { OpenTab(g,"saves"); } });
        }
        if (facts.Bench != null) list.Add(new Fact { Label = T("factBench"), Parts = new[]{ facts.Bench.Rendered.Fps.Value.ToString("0.0",locale.Culture), T("factFps") }, More = FlowWords(facts.Bench.Flow),
            Note = facts.Bench.Rendered.Low1.HasValue ? T("factLow",facts.Bench.Rendered.Low1.Value.ToString("0.0",locale.Culture),Moment(facts.Bench.At)) : Cap(Moment(facts.Bench.At)), Act = delegate { OpenPerformance(g,"runs"); } });
        return list;
    }

    void PicturePane(Panel panes,GameEntry g) {
        var body = Pane(panes,T("pictureTitle"),PaneLink(T("homeAllSettings"),delegate { OpenTab(g,"settings"); }));
        Button pick = null;
        pick = Picker(PresetName(g),PresetLine(g),delegate { OpenPresets(pick,g); });
        tourTargets["preset"] = pick;
        body.Children.Add(pick);
        var settings = GraphicsFor(g);
        var output = OutputNow(settings);
        var drawn = output == null ? null : OutputShapes.RenderOf(output,settings,NextConsole(settings));
        var rows = new StackPanel { Margin = new Thickness(0,14,0,0) };
        body.Children.Add(rows);
        if (drawn != null) {
            bool whole = drawn[0] == output[0] && drawn[1] == output[1];
            var size = ValueLine(T("benchSet_resolution"),whole ? SizeText(output) : SizeText(drawn) + " → " + SizeText(output));
            if (!whole) { size.ToolTip = T("pictureSizes",SizeText(drawn),SizeText(output)); AutomationProperties.SetName(size,(string)size.ToolTip); }
            rows.Children.Add(size);
        }
        string made = settings.FrameGeneration;
        rows.Children.Add(ValueLine(T("frameGen"),made == null || made == "off" ? T("off") : made == "dynamic" ? M("fg.dynamic") : "×" + FrameGen.Multiplier(made)));
        rows.Children.Add(ValueLine(T("rayTracing"),T(GraphicsSettings.RayTracingInEffect(settings.RayTracingMode) == "off" ? "off" : "on")));
        LastLine(rows);
    }
    static void LastLine(Panel rows) { if (rows.Children.Count > 0) ((FrameworkElement)rows.Children[rows.Children.Count - 1]).Margin = new Thickness(); }
    void PcPane(Panel panes,GameEntry g) {
        var door = PaneLink("",delegate { section = Sections().Contains("pc") ? "pc" : "hardware"; Go("settings"); });
        door.ToolTip = T("pcTitle"); AutomationProperties.SetName(door,T("pcTitle"));
        var body = Pane(panes,T("pcTitle"),door);
        var list = new StackPanel();
        Grid.SetIsSharedSizeScope(list,true);
        body.Children.Add(list);
        string shown = null;
        bool reading = false;
        checksRead = DateTime.MinValue;
        Action<List<HardwareCheck>> show = all => {
            var rows = ReadyChecks.Shortlist(all);
            if (ShadersOf(g).Phase == ShaderPhase.Ready) rows.AddRange(all.Where(c => c.Key == "shaders"));
            string key = String.Join("|",rows.Select(c => c.Key + c.Value + c.State));
            if (key == shown) return;
            shown = key;
            list.MinHeight = 0; list.Children.Clear();
            foreach (var row in rows) {
                var c = row;
                string fix = c.State == CheckState.Ok ? null : FixWord(c);
                var line = CheckLine(CheckTone(c.State),c.Label,c.Shown ?? c.Value,fix,delegate { FixCheck(c,g); });
                if (c.State != CheckState.Ok && !String.IsNullOrEmpty(c.Advice)) line.ToolTip = c.Advice;
                list.Children.Add(line);
            }
            LastLine(list);
        };
        Action say = delegate {
            if (reading || DateTime.UtcNow - checksRead < ChecksFresh) return;
            checksRead = DateTime.UtcNow;
            if (demo) { show(ChecksOf(g)); return; }
            reading = true;
            ChecksLater(g,all => {
                reading = false;
                if (all != null) { checksSeen[g.path] = all; show(all); }
                if (checksRead == DateTime.MinValue) SayPlay();
            });
        };
        List<HardwareCheck> before;
        if (checksSeen.TryGetValue(g.path,out before)) show(before); else if (!demo) list.MinHeight = (ReadyChecks.LeastMain + 1) * 27;
        say(); pageSays.Add(say);
    }
    static string CheckTone(CheckState state) { return state == CheckState.Ok ? "Ok" : state == CheckState.Warn ? "Amber" : state == CheckState.Fail ? "Danger" : "Faint"; }

    FrameworkElement ShotRow(GameEntry g) {
        var strip = new ShotStrip();
        string shown = null;
        Action say = delegate {
            var facts = FactsOf(g);
            string key = String.Join("|",facts.Shots.Select(s => s.Path + "=" + s.Time.Ticks));
            if (key == shown) return;
            shown = key;
            strip.Children.Clear();
            strip.Margin = new Thickness(0,facts.Shots.Count > 0 ? 6 : 0,0,0);
            foreach (var shot in facts.Shots) strip.Children.Add(ShotThumb(g,shot));
        };
        say(); pageSays.Add(say);
        return strip;
    }
    FrameworkElement ShotThumb(GameEntry g,Screenshot shot) {
        var frame = new Grid();
        var picture = Theme.ClipRound(new Grid { Background = P("Field") },"shot");
        frame.Children.Add(picture);
        frame.Children.Add(new Border { CornerRadius = Theme.Round("shot"), BorderBrush = P("PaneEdge"), BorderThickness = new Thickness(1), IsHitTestVisible = false });
        if (shot.Path == null) picture.Children.Add(CoverHost(g,"tile"));
        else {
            var image = new Image { Stretch = Stretch.UniformToFill, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
            picture.Children.Add(image);
            string path = shot.Path;
            Task.Run(() => Thumbnail(path,480)).ContinueWith(t => { if (!t.IsFaulted) image.Source = t.Result; },TaskScheduler.FromCurrentSynchronizationContext());
        }
        var open = new Button { Style = S("Plain"), FocusVisualStyle = S("RingButton"), Content = frame, HorizontalContentAlignment = HorizontalAlignment.Stretch, VerticalContentAlignment = VerticalAlignment.Stretch,
            ToolTip = Cap(Moment(shot.Time,true)) };
        AutomationProperties.SetName(open,T("shotNamed",Moment(shot.Time,true)));
        open.Click += delegate { Guard(delegate { if (shot.Path != null) Open(shot.Path); }); };
        return open;
    }
}
}
