// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Threading;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;

namespace Coroq {
internal static class ShaderLeafChecks {
    static readonly Locale En = new Locale("en");
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("shaderLeaf: " + what); }
    static string T(string key, params object[] args) { return En.T(key,args); }
    static string Grouped(int n) { return n.ToString("N0",En.Culture); }
    static string Pct(ShaderState s) {
        if (s == null || !s.Percent.HasValue) return "";
        double p = s.Percent.Value;
        double v = p >= 1 ? 100 : Math.Floor(Math.Min(0.99,p) * 100 + 1e-9);
        return En.T("percent",Math.Round(v).ToString("0",En.Culture));
    }
    static ShaderState St(ShaderPhase phase,bool essential = false,double? percent = null,string failure = null,GameEntry game = null) {
        return new ShaderState { Game = game, Phase = phase, EssentialReady = essential, Percent = percent, Failure = failure };
    }
    static GameEntry Game(string title,int pipelines,int prepared) {
        return new GameEntry { title = title, path = "C:\\leaf\\" + title + "\\game.exe", shaders = prepared >= pipelines ? "ready" : "needed",
            pipelines = pipelines, prepared = prepared, essentialTotal = pipelines };
    }
    static ShaderState With(ShaderState s,int failed = -1,int world = -1,int rest = -1) {
        if (failed >= 0) s.Failed = failed;
        if (world >= 0) s.World = world;
        if (rest >= 0) s.Rest = rest;
        return s;
    }
    static ShaderLeafModel M(params ShaderState[] states) {
        return ShaderLeafModel.Of(states,T,Grouped,Pct);
    }

    internal static void Run(string root) {
        Locales();
        Models();
        Visuals();
        Shell.ShaderLeafWindowChecks(root);
        Console.WriteLine("shaderLeaf: real ShaderState aggregate (Cold/Frozen/Thawing/Ready, no fake percent, all-ready gate, details and counts), " + En.T("warmup")
            + " rail slot with accessible state/tooltip, leaf motion policy (pulse only for thawing without percent, flame tips only for ready; stops on reduced motion/unload/hide/deactivate/minimize) in " + Locale.Codes.Length + " languages");
    }

    static void Locales() {
        Need(En.Strings.ContainsKey("shaderLeafNoGames") && En.T("shaderLeafNoGames") == "No games yet","new main key shaderLeafNoGames");
        Need(En.Strings.ContainsKey("shaderLeafQueued") && En.T("shaderLeafQueued") == "Shaders waiting to prepare","new main key shaderLeafQueued");
        Need(En.Strings.ContainsKey("shaderLeafUnknown") && En.T("shaderLeafUnknown") == "Shader status unknown","new main key shaderLeafUnknown");
        string[] keys = { "warmup","shaderPrepNone","shaderPrepReady","shaderPrepBusy","shaderPrepShaders","shadersToPrepare","shadersToRebuild","shadersPreparing",
            "shadersReady","shadersPaused","shadersPausedAt","shadersStopped","shadersStoppedAt","shadersPartial","shadersUnavailable","shadersMore","warmupFailed",
            "percent","playPreparing","shaderPaneFailed","shaderPaneWorld","shaderPaneRest","shaderLeafNoGames","shaderLeafQueued","shaderLeafUnknown" };
        foreach (string code in Locale.Codes) {
            var locale = new Locale(code,code);
            foreach (string key in keys)
                Need(locale.Strings.ContainsKey(key) && !String.IsNullOrWhiteSpace(locale.Strings[key]),code + ": missing or empty " + key);
            Need(locale.T("shaderLeafNoGames").IndexOf("Coroq",StringComparison.OrdinalIgnoreCase) < 0 && !String.IsNullOrWhiteSpace(locale.T("shaderLeafQueued"))
                && !String.IsNullOrWhiteSpace(locale.T("shaderLeafUnknown")),code + ": new leaf strings");
            Need(locale.T("playPreparing","42%").Contains("42%") && locale.T("shaderPrepReady",1,2).Contains("1") && locale.T("shaderPrepReady",1,2).Contains("2")
                && locale.T("shaderPrepBusy",1,2).Contains("1") && locale.T("shaderPrepBusy",1,2).Contains("2")
                && locale.T("shaderPrepShaders",3,4).Contains("3") && locale.T("shaderPrepShaders",3,4).Contains("4")
                && locale.T("shaderPrepNone").Length > 0,code + ": placeholder formatting");
        }
    }

    static void Models() {
        var none = M();
        Need(none.Mode == ShaderLeafMode.Cold && none.Primary == ShaderLeafCondition.NoGames && none.Count == 0 && none.StateText == T("shaderLeafNoGames")
            && none.Tooltip == T("shaderPrepNone") && !none.PulseOnly,"no games: Cold NoGames with its own text and shaderPrepNone tooltip");
        foreach (ShaderState unknown in new[]{ (ShaderState)null, St(ShaderPhase.Ready,false), St(ShaderPhase.Ready,true,null,"boom") }) {
            var m = M(unknown);
            Need(m.Mode == ShaderLeafMode.Cold && m.Primary == ShaderLeafCondition.Unknown && m.StateText == T("shaderLeafUnknown") && m.StateText != T("shadersReady"),
                "invalid/null/uneasy Ready state is Cold Unknown, never ready");
        }
        var toPrepare = M(St(ShaderPhase.ToPrepare));
        Need(toPrepare.Mode == ShaderLeafMode.Cold && toPrepare.StateText == T("shadersToPrepare"),"ToPrepare is Cold shadersToPrepare");
        var rebuild = M(St(ShaderPhase.Rebuild));
        Need(rebuild.Mode == ShaderLeafMode.Cold && rebuild.StateText == T("shadersToRebuild") && rebuild.StateText != toPrepare.StateText,"Rebuild is distinct from ToPrepare");
        var queued = M(St(ShaderPhase.Queued));
        Need(queued.Mode == ShaderLeafMode.Cold && queued.StateText == T("shaderLeafQueued") && queued.QueuedCount == 1 && !queued.PulseOnly,"Queued is Cold shaderLeafQueued and does not pulse");
        var unavailable = M(St(ShaderPhase.Unavailable));
        Need(unavailable.Mode == ShaderLeafMode.Cold && unavailable.StateText == T("shadersUnavailable"),"Unavailable is Cold shadersUnavailable");

        var prep = M(St(ShaderPhase.Preparing,false,0.42));
        Need(prep.Mode == ShaderLeafMode.Thawing && prep.Primary == ShaderLeafCondition.Preparing && prep.Percent.HasValue && Math.Abs(prep.Percent.Value - 0.42) < 1e-9
            && Math.Abs(prep.VisualProgress - 0.42) < 1e-9 && !prep.PulseOnly && prep.StateText == T("playPreparing","42%") && prep.StateText.Contains("42%"),
            "Preparing with real percent: Thawing at that percent and playPreparing(42%)");
        var prepNo = M(St(ShaderPhase.Preparing));
        Need(prepNo.Mode == ShaderLeafMode.Thawing && prepNo.PulseOnly && !prepNo.Percent.HasValue && Math.Abs(prepNo.VisualProgress - 0.5) < 1e-9
            && prepNo.StateText == T("shadersPreparing") && prepNo.StateText.IndexOf("%",StringComparison.Ordinal) < 0 && prepNo.Tooltip.IndexOf("%",StringComparison.Ordinal) < 0,
            "Preparing without percent: fixed mid-thaw pulse, no fake percent or % anywhere");
        var stalled = M(St(ShaderPhase.Stalled,false,0.25));
        Need(stalled.Mode == ShaderLeafMode.Thawing && Math.Abs(stalled.Percent.Value - 0.25) < 1e-9 && stalled.StateText == T("playPreparing","25%") && !stalled.PulseOnly,
            "Stalled with real percent is still Thawing using only that percent");
        var stalledNo = M(St(ShaderPhase.Stalled));
        Need(stalledNo.Mode == ShaderLeafMode.Thawing && stalledNo.PulseOnly && stalledNo.StateText == T("shadersPreparing") && stalledNo.Tooltip.IndexOf("%",StringComparison.Ordinal) < 0,
            "Stalled without percent: mid-thaw pulse with no fake percent");
        var clamped = M(St(ShaderPhase.Preparing,false,1.5));
        Need(clamped.Mode == ShaderLeafMode.Thawing && clamped.Percent.HasValue && Math.Abs(clamped.Percent.Value - 1) < 1e-9 && Math.Abs(clamped.VisualProgress - 1) < 1e-9,
            "visual interpolation clamps real percent to 0..1");

        var paused = M(St(ShaderPhase.Paused,true,0.25));
        Need(paused.Mode == ShaderLeafMode.Frozen && paused.StateText == T("shadersPausedAt","25%") && !paused.PulseOnly,"Paused at real percent is Frozen and still");
        Need(M(St(ShaderPhase.Paused)).StateText == T("shadersPaused") && M(St(ShaderPhase.Paused,false,0)).StateText == T("shadersPaused"),"Paused without usable percent is plain shadersPaused");
        var stopped = M(St(ShaderPhase.Stopped,false,0.3,"engine stopped"));
        Need(stopped.Mode == ShaderLeafMode.Frozen && stopped.StateText == T("shadersStoppedAt","30%") && stopped.Tooltip.Contains(T("warmupFailed")),
            "Stopped with failure and percent: Frozen shadersStoppedAt plus warmupFailed detail");
        var stoppedPlain = M(St(ShaderPhase.Stopped));
        Need(stoppedPlain.Mode == ShaderLeafMode.Frozen && stoppedPlain.StateText == T("shadersStopped") && !stoppedPlain.Tooltip.Contains(T("warmupFailed")),
            "Stopped without failure: plain shadersStopped and no warmupFailed detail");
        var partial = M(With(St(ShaderPhase.Partial,true,0.8),5));
        Need(partial.Mode == ShaderLeafMode.Frozen && partial.StateText == T("shadersPartial") && partial.Tooltip.Contains(T("shaderPaneFailed",Grouped(5))),
            "Partial: Frozen shadersPartial plus shaderPaneFailed detail when Failed>0");
        partial = M(St(ShaderPhase.Partial,true,0.8));
        Need(partial.StateText == T("shadersPartial") && !partial.Tooltip.Contains(T("shaderPaneFailed",Grouped(1))),"Partial with Failed=0 has no failed detail");
        var world = M(With(St(ShaderPhase.World,true,0.8),-1,7));
        Need(world.Mode == ShaderLeafMode.Frozen && world.StateText == T("shadersMore",Grouped(7)) && world.Tooltip.Contains(T("shaderPaneWorld",Grouped(7))),
            "World: shadersMore(world) with shaderPaneWorld detail, Frozen");
        var rest = M(With(St(ShaderPhase.Rest,true,0.8),-1,-1,12));
        Need(rest.Mode == ShaderLeafMode.Frozen && rest.StateText == T("shadersMore",Grouped(12)) && rest.StateText != T("shadersReady")
            && rest.Tooltip.Contains(T("shaderPaneRest",Grouped(12))),"Rest: shadersMore(rest), never Shaders ready, with shaderPaneRest detail");

        var readyGame = Game("Ready One",100,100);
        var single = M(St(ShaderPhase.Ready,true,null,null,readyGame));
        Need(single.Mode == ShaderLeafMode.Ready && single.Primary == ShaderLeafCondition.Ready && single.StateText == T("shadersReady") && single.PulseOnly == false
            && single.Total == 100 && single.Done == 100 && single.Tooltip.Contains(T("shaderPrepShaders",Grouped(100),Grouped(100))),
            "single Ready: shadersReady with the real prepared shader count in the tooltip");
        var multiAll = M(St(ShaderPhase.Ready,true,null,null,Game("A",10,10)),St(ShaderPhase.Ready,true,null,null,Game("B",20,20)));
        Need(multiAll.Mode == ShaderLeafMode.Ready && multiAll.StateText == T("shaderPrepReady",2,2) && multiAll.Total == 30 && multiAll.Done == 30
            && multiAll.Tooltip.Contains(T("shaderPrepShaders",Grouped(30),Grouped(30))),"two Ready games: Ready only when every considered game is Ready");

        var mixed = M(St(ShaderPhase.Ready,true),St(ShaderPhase.ToPrepare));
        Need(mixed.Mode == ShaderLeafMode.Cold && mixed.Primary == ShaderLeafCondition.ToPrepare && mixed.ReadyCount == 1 && mixed.Count == 2
            && mixed.StateText.Contains(T("shaderPrepReady",1,2)) && mixed.StateText.Contains(T("shadersToPrepare")) && mixed.StateText != T("shadersReady"),
            "Ready mixed with ToPrepare: Cold, never fire, multi text keeps counts and primary state");
        var mixedUnknown = M(St(ShaderPhase.Ready,true),St(ShaderPhase.Ready,false));
        Need(mixedUnknown.Mode == ShaderLeafMode.Cold && mixedUnknown.Primary == ShaderLeafCondition.Unknown && mixedUnknown.StateText.Contains(T("shaderLeafUnknown")),
            "Ready mixed with unexpected non-ready state: Cold Unknown");
        var mixedQueued = M(St(ShaderPhase.Ready,true),St(ShaderPhase.Queued));
        Need(mixedQueued.Mode == ShaderLeafMode.Cold && mixedQueued.StateText.Contains(T("shaderLeafQueued")) && mixedQueued.StateText.Contains(T("shaderPrepBusy",0,1))
            && mixedQueued.QueuedCount == 1,"Ready mixed with Queued: Cold with queued text and busy line");

        var thawMix = M(St(ShaderPhase.Ready,true),St(ShaderPhase.Preparing,false,0.3),St(ShaderPhase.Queued));
        Need(thawMix.Mode == ShaderLeafMode.Thawing && Math.Abs(thawMix.Percent.Value - 0.3) < 1e-9 && !thawMix.PulseOnly
            && thawMix.StateText.Contains(T("shaderPrepReady",1,3)) && thawMix.StateText.Contains(T("playPreparing","30%"))
            && thawMix.StateText.Contains(T("shaderPrepBusy",1,1)) && !thawMix.StateText.Contains("%%"),
            "Active wins over Ready/Queued; multi text has ready, real percent and busy line (" + thawMix.StateText + ")");
        var thawNo = M(St(ShaderPhase.Ready,true),St(ShaderPhase.Preparing));
        Need(thawNo.Mode == ShaderLeafMode.Thawing && thawNo.PulseOnly && !thawNo.Percent.HasValue && thawNo.StateText.Contains(T("shadersPreparing"))
            && thawNo.StateText.IndexOf("%",StringComparison.Ordinal) < 0 && thawNo.Tooltip.IndexOf("%",StringComparison.Ordinal) < 0,
            "Active without real percent wins with no fake percent anywhere");
        var twoActive = M(St(ShaderPhase.Preparing),St(ShaderPhase.Stalled,false,0.6));
        Need(twoActive.Mode == ShaderLeafMode.Thawing && twoActive.ActiveCount == 2 && !twoActive.PulseOnly && twoActive.Percent.HasValue
            && Math.Abs(twoActive.Percent.Value - 0.6) < 1e-9,"when two are active the one with a real percent is primary");

        var frozenMix = M(St(ShaderPhase.Ready,true),St(ShaderPhase.Paused,true,0.4));
        Need(frozenMix.Mode == ShaderLeafMode.Frozen && frozenMix.StateText.Contains(T("shaderPrepReady",1,2)) && frozenMix.StateText.Contains(T("shadersPausedAt","40%"))
            && !frozenMix.PulseOnly,"Ready mixed with Paused: Frozen still, never fire");
        var rank = M(With(St(ShaderPhase.Rest,true),-1,-1,3),With(St(ShaderPhase.World,true),-1,4),St(ShaderPhase.Paused,true),St(ShaderPhase.Partial,true));
        Need(rank.Mode == ShaderLeafMode.Frozen && rank.Primary == ShaderLeafCondition.Paused && rank.FrozenCount == 4 && rank.ActiveCount == 0,
            "frozen priority picks Stopped/Paused/Partial/World/Rest deterministically");
        var failedRank = M(St(ShaderPhase.Paused,true),St(ShaderPhase.Stopped,false,0.5,"lost"));
        Need(failedRank.Primary == ShaderLeafCondition.Stopped && failedRank.StateText.Contains(T("shadersStoppedAt","50%")) && failedRank.Tooltip.Contains(T("warmupFailed")),
            "Stopped outranks Paused in a mixed aggregate and carries its detail");

        var g = Game("Dedupe",10,0);
        var dup = M(St(ShaderPhase.Preparing,false,0.5,null,g),St(ShaderPhase.Ready,true,null,null,g));
        Need(dup.Count == 1 && dup.Mode == ShaderLeafMode.Thawing,"states are deduplicated by game reference");
    }

    static void Visuals() {
        Color b = ShaderLeaf.ThawColor(0), p = ShaderLeaf.ThawColor(0.5), a = ShaderLeaf.ThawColor(1);
        Need(b.B > b.R && b.B > b.G,"thaw at 0 is blue (" + b + ")");
        Need(p.R > p.G && p.B > p.G && p.B >= p.R - 4,"thaw at 0.5 is purple (" + p + ")");
        Need(a.R > a.B && a.R > a.G,"thaw at 1 is amber (" + a + ")");
        double last = -1;
        for (int i = 0; i <= 20; i++) {
            Color c = ShaderLeaf.ThawColor(i / 20.0);
            Need(c.R + 0.001 >= last,"thaw ramp is monotonic toward warm (" + i + ")"); last = c.R;
        }
        Color cold = ShaderLeaf.ColdColor(true), frozen = ShaderLeaf.FrozenColor(true);
        Need(cold.B > cold.R && cold.B > cold.G,"cold has an icy blue base");
        int coldSpread = Math.Max(cold.R,Math.Max(cold.G,cold.B)) - Math.Min(cold.R,Math.Min(cold.G,cold.B));
        int frozenSpread = Math.Max(frozen.R,Math.Max(frozen.G,frozen.B)) - Math.Min(frozen.R,Math.Min(frozen.G,frozen.B));
        Need(frozenSpread < coldSpread && frozen.B >= frozen.R,"frozen is muted compared with cold (" + frozenSpread + " < " + coldSpread + ")");

        var leaf = new ShaderLeaf(128,true,null);
        var coldModel = M(St(ShaderPhase.ToPrepare));
        leaf.Show(coldModel);
        Need(leaf.Mode == ShaderLeafMode.Cold && !leaf.FlamesVisible && !leaf.Animating && leaf.FrostHeight == 128,"Cold draws the full frost cap statically");
        var coldStops = ((LinearGradientBrush)leaf.LeafBrush).GradientStops;
        Need(coldStops.Count == 3 && coldStops[2].Color.B > coldStops[2].Color.R,"Cold leaf fill is a blue gradient");
        var queuedModel = M(St(ShaderPhase.Queued));
        leaf.Show(queuedModel);
        Need(leaf.Mode == ShaderLeafMode.Cold && !leaf.Animating && leaf.FrostHeight == 128,"Queued is Cold frosted blue and static");
        leaf.Show(M(St(ShaderPhase.Paused,true,0.4)));
        Need(leaf.Mode == ShaderLeafMode.Frozen && !leaf.FlamesVisible && !leaf.Animating && leaf.FrostHeight == 66,"Frozen is a muted partial frost and still");
        var frozenStops = ((LinearGradientBrush)leaf.LeafBrush).GradientStops;
        Need(frozenStops[2].Color.B >= frozenStops[2].Color.R && frozenStops[2].Color.R < coldStops[2].Color.R + 60,"Frozen leaf fill is muted slate");
        foreach (double at in new[]{ 0.0,0.25,0.5,0.75,1.0 }) {
            var m = M(St(ShaderPhase.Preparing,false,at));
            leaf.Show(m);
            var stops = ((LinearGradientBrush)leaf.LeafBrush).GradientStops;
            Need(leaf.Mode == ShaderLeafMode.Thawing && !leaf.FlamesVisible && !leaf.Animating,"Thawing with percent " + at + " is static and has no flame tips");
            Need(stops[1].Color == ShaderLeaf.ThawColor(at),"Thawing fill at " + at + " equals the real-percent ramp");
            Need(Math.Abs(leaf.FrostHeight - 128.0 * (1.0 - at)) < 0.001,"Thawing frost recedes with real progress " + at + " (" + leaf.FrostHeight + ")");
        }
        leaf.Show(M(St(ShaderPhase.Preparing)));
        Need(leaf.Mode == ShaderLeafMode.Thawing && leaf.FrostHeight == 64 && !leaf.FlamesVisible,"Thawing without percent sits at the fixed midpoint 0.5 with no flames");
        var readyModel = M(St(ShaderPhase.Ready,true));
        leaf.Show(readyModel);
        Need(leaf.Mode == ShaderLeafMode.Ready && leaf.FlamesVisible && leaf.FlameCount == 3 && leaf.FrostHeight == 0 && !leaf.Animating,
            "Ready draws three static flame tips (no animation until hosted and allowed) and no frost");
        var readyStops = ((LinearGradientBrush)leaf.LeafBrush).GradientStops;
        Need(readyStops[2].Color.R > readyStops[2].Color.G && readyStops[2].Color.R > readyStops[2].Color.B && readyStops[0].Color.R > 200,
            "Ready leaf fill is fiery orange/red");
        foreach (var neverFire in new[]{ M(St(ShaderPhase.Ready,true),St(ShaderPhase.ToPrepare)), M(St(ShaderPhase.Ready,true),St(ShaderPhase.Paused,true)),
            M(St(ShaderPhase.Ready,true),St(ShaderPhase.Unavailable)), M(St(ShaderPhase.Ready,true),St(ShaderPhase.Preparing,false,0.9)) }) {
            leaf.Show(neverFire);
            Need(!(leaf.Mode == ShaderLeafMode.Ready) && !leaf.FlamesVisible,"mixed/unresolved/unavailable/active states never show flames (" + neverFire.Mode + ")");
        }
    }
}

internal sealed partial class Shell {
    static string LeafEvidenceDir() {
        string dir = Environment.GetEnvironmentVariable("COROQ_LEAF_EVIDENCE");
        return String.IsNullOrWhiteSpace(dir) ? null : dir.Trim();
    }
    static void LeafCapture(FrameworkElement element,string file,double scale) {
        if (element == null) return;
        element.UpdateLayout();
        double w = Math.Max(1,element.ActualWidth), h = Math.Max(1,element.ActualHeight);
        if (w <= 1 || h <= 1) { w = Math.Max(1,element.Width); h = Math.Max(1,element.Height); }
        var bmp = new RenderTargetBitmap(Math.Max(1,(int)Math.Ceiling(w * scale)),Math.Max(1,(int)Math.Ceiling(h * scale)),96 * scale,96 * scale,PixelFormats.Pbgra32);
        bmp.Render(element);
        var png = new PngBitmapEncoder(); png.Frames.Add(BitmapFrame.Create(bmp));
        using (var stream = File.Create(file)) png.Save(stream);
    }
    static void LeafSheet(Shell shell,string file,bool dark,double dpi) {
        Color bg = dark ? Color.FromRgb(0x0A,0x06,0x12) : Color.FromRgb(0xFA,0xF7,0xFF);
        Color ink = dark ? Color.FromRgb(0xF4,0xEC,0xFF) : Color.FromRgb(0x12,0x0B,0x1D);
        var outer = new StackPanel { Background = new SolidColorBrush(bg), Width = 780 };
        var title = new TextBlock { Text = "Indica shader leaf - " + (dark ? "dark" : "light") + " (" + dpi + " dpi)", Foreground = new SolidColorBrush(ink),
            FontSize = 18, FontWeight = FontWeights.SemiBold, Margin = new Thickness(18,14,18,4) };
        outer.Children.Add(title);
        var grid = new WrapPanel { Margin = new Thickness(12,6,12,14), Width = 756 };
        Action<string,ShaderLeafModel> add = (label,model) => {
            var cell = new StackPanel { Width = 120, Margin = new Thickness(4,6,4,6) };
            var leaf = new ShaderLeaf(112,dark,null);
            leaf.Show(model);
            cell.Children.Add(leaf);
            cell.Children.Add(new TextBlock { Text = label, Foreground = new SolidColorBrush(ink), FontSize = 12, TextAlignment = TextAlignment.Center, Margin = new Thickness(0,4,0,0) });
            cell.Children.Add(new TextBlock { Text = model.StateText, Foreground = new SolidColorBrush(Color.FromArgb(190,ink.R,ink.G,ink.B)), FontSize = 11, TextAlignment = TextAlignment.Center, TextWrapping = TextWrapping.Wrap });
            grid.Children.Add(cell);
        };
        add("Cold",ShaderLeafModel.Of(new[]{ new ShaderState { Phase = ShaderPhase.ToPrepare } },shell.T,shell.Grouped,shell.ShaderPercent));
        add("Frozen",ShaderLeafModel.Of(new[]{ new ShaderState { Phase = ShaderPhase.Paused, EssentialReady = true, Percent = 0.4 } },shell.T,shell.Grouped,shell.ShaderPercent));
        double[] steps = { 0, 0.25, 0.5, 0.75, 1 };
        foreach (double at in steps)
            add(Math.Round(at * 100) + "%",ShaderLeafModel.Of(new[]{ new ShaderState { Phase = ShaderPhase.Preparing, Percent = at } },shell.T,shell.Grouped,shell.ShaderPercent));
        add("Thaw (no percent)",ShaderLeafModel.Of(new[]{ new ShaderState { Phase = ShaderPhase.Preparing } },shell.T,shell.Grouped,shell.ShaderPercent));
        add("Ready",ShaderLeafModel.Of(new[]{ new ShaderState { Phase = ShaderPhase.Ready, EssentialReady = true } },shell.T,shell.Grouped,shell.ShaderPercent));
        outer.Children.Add(grid);
        var sizes = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(18,2,18,16) };
        double[] px = { 18, 36, 54 };
        foreach (double size in px) {
            var leaf = new ShaderLeaf(size,dark,null);
            leaf.Show(ShaderLeafModel.Of(new[]{ new ShaderState { Phase = ShaderPhase.Ready, EssentialReady = true } },shell.T,shell.Grouped,shell.ShaderPercent));
            leaf.VerticalAlignment = VerticalAlignment.Bottom;
            var holder = new StackPanel { Margin = new Thickness(0,0,18,0), Width = 62 };
            holder.Children.Add(leaf);
            holder.Children.Add(new TextBlock { Text = size + " px", FontSize = 11, Foreground = new SolidColorBrush(Color.FromArgb(190,ink.R,ink.G,ink.B)) });
            sizes.Children.Add(holder);
        }
        outer.Children.Add(sizes);
        outer.Measure(new Size(780,Double.PositiveInfinity));
        var sz = outer.DesiredSize;
        outer.Arrange(new Rect(sz)); outer.UpdateLayout();
        double scale = dpi / 96.0;
        var bitmap = new RenderTargetBitmap((int)Math.Ceiling(sz.Width * scale),(int)Math.Ceiling(sz.Height * scale),dpi,dpi,PixelFormats.Pbgra32);
        bitmap.Render(outer);
        var png = new PngBitmapEncoder(); png.Frames.Add(BitmapFrame.Create(bitmap));
        using (var stream = File.Create(file)) png.Save(stream);
    }

    internal static void ShaderLeafWindowChecks(string root) {
        UiContext();
        bool stillWas = Motion.Still, askedWas = Motion.Asked;
        var probe = EngineRunningProbe; EngineRunningProbe = () => false;
        try {
            Motion.Still = true; Motion.Asked = false;
            string leafHome = Directory.CreateDirectory(Path.Combine(root,"shader-leaf-window")).FullName;
            var shell = KitWindow(leafHome,"en");
            bool closed = false;
            try {
                shell.Go("library"); Settle();
                Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("shaderLeaf (window): " + what); };
                RadioButton item = shell.navigation["shaders"];
                ShaderLeaf leaf = shell.Leaf;
                need(item != null && leaf != null,"Shaders rail item and leaf exist");
                need(NameOf(item) == shell.T("warmup"),"rail item accessible name stays the localized Shaders label (" + NameOf(item) + ")");
                need(leaf.Width == 18 && leaf.Height == 18 && leaf.Margin == new Thickness(0,0,12,0) && leaf.VerticalAlignment == VerticalAlignment.Center
                    && DockPanel.GetDock(leaf) == Dock.Left,"leaf sits in the 18 px slot with margin 0,0,12,0 and vertical centering");
                var row = item.Content as DockPanel;
                need(row != null && row.Children.Count == 2 && row.Children[0] == leaf,"leaf replaces the flame glyph in the rail row");
                ShaderLeafModel m = shell.ShaderLeafNow();
                need(m.Count == shell.prefs.library.Count && m.Mode == ShaderLeafMode.Frozen && m.ActiveCount == 0 && m.ReadyCount == 0 && m.FrozenCount == 2
                    && !leaf.FlamesVisible && !leaf.Animating && !m.PulseOnly,
                    "demo library (essential-ready games still have complete rest left, others unresolved): Frozen leaf, never ready ("
                    + m.Mode + ", " + m.ReadyCount + "/" + m.Count + ", frozen " + m.FrozenCount + ")");
                need(AutomationProperties.GetHelpText(item) == m.Tooltip && AutomationProperties.GetItemStatus(item) == m.StateText && Equals(item.ToolTip,m.Tooltip),
                    "rail item HelpText/ToolTip and ItemStatus carry the tooltip and state text");
                need(AutomationProperties.GetName(leaf) == shell.T("warmup") + ", " + m.StateText && AutomationProperties.GetHelpText(leaf) == m.Tooltip,
                    "leaf accessible name is warmup plus state and HelpText is the full tooltip");
                need(m.Total > 0 && m.Tooltip.Contains(shell.T("shaderPrepShaders",shell.Grouped(m.Done),shell.Grouped(m.Total))),
                    "tooltip appends the real prepared shader counts when total > 0");
                need(m.StateText.Contains(shell.T("shaderPrepReady",0,m.Count)) && m.Tooltip.Contains(shell.T("shaderPrepShaders",shell.Grouped(m.Done),shell.Grouped(m.Total))),
                    "multi-game state carries ready/total games (" + m.StateText + ")");
                shell.Go("shaders"); Settle();
                need(shell.page == "shaders","activating Shaders still opens the shader page");
                shell.Go("library"); Settle();

                foreach (GameEntry g in shell.prefs.library) { g.shaders = "ready"; g.prepared = g.pipelines; g.prepMissing = 0; g.fullChecked = true; g.fullLeft = 0; }
                shell.SayShaders(); shell.UpdateStatus(); Settle();
                m = shell.ShaderLeafNow();
                need(m.Mode == ShaderLeafMode.Ready && m.ReadyCount == m.Count && m.Count == shell.prefs.library.Count && !leaf.Animating,
                    "all games actually Ready: Ready leaf, static under Motion.Still (" + m.Mode + ")");
                need(m.StateText == shell.T("shaderPrepReady",m.Count,m.Count) && leaf.FlamesVisible && leaf.FlameCount == 3 && leaf.FrostHeight == 0,
                    "all-ready shows the multi ready line and three flame tips");
                need(AutomationProperties.GetItemStatus(item) == m.StateText && AutomationProperties.GetName(leaf) == shell.T("warmup") + ", " + m.StateText,
                    "accessible state follows ready");
                string evidence = LeafEvidenceDir();
                if (evidence != null) {
                    Directory.CreateDirectory(evidence);
                    LeafCapture(item,Path.Combine(evidence,"rail-shaders-ready.png"),2);
                }

                // Motion policy on the real window (only when this desktop allows animations).
                Motion.Still = false; Motion.Asked = false;
                leaf.RefreshMotion();
                bool motionPossible = !Motion.Calm;
                if (motionPossible) {
                    PumpUntil(() => shell.IsActive,3000,"the launcher window is active");
                    PumpUntil(() => leaf.Animating,3000,"Ready flames animate in the active window");
                    need(leaf.MotionAllowed(),"Ready leaf reports motion allowed while active");
                    var other = new Window { Width = 220, Height = 160, ShowInTaskbar = false, WindowStartupLocation = WindowStartupLocation.Manual, Left = 20, Top = 20 };
                    other.Show(); other.Activate();
                    PumpUntil(() => !shell.IsActive,3000,"the second window takes activation");
                    need(!leaf.Animating && !leaf.MotionAllowed(),"deactivation stops the flame animation");
                    other.Close(); shell.Activate();
                    PumpUntil(() => shell.IsActive && leaf.Animating,3000,"reactivation restarts the flame animation");
                    shell.Hide();
                    PumpUntil(() => !leaf.Animating,3000,"hiding stops the leaf animation");
                    shell.Show();
                    PumpUntil(() => shell.IsVisible,3000,"showing makes the window visible");
                    shell.Activate();
                    PumpUntil(() => shell.IsActive && leaf.Animating,3000,"showing and activating restarts the leaf animation");
                    shell.WindowState = WindowState.Minimized;
                    PumpUntil(() => shell.WindowState == WindowState.Minimized && !leaf.Animating,3000,"minimizing stops the leaf animation");
                    shell.WindowState = WindowState.Normal;
                    PumpUntil(() => shell.WindowState == WindowState.Normal,3000,"the window restores from minimized");
                    shell.Activate();
                    PumpUntil(() => shell.IsActive && leaf.Animating,3000,"restoring and activating restarts the leaf animation");
                    Motion.Asked = true;
                    leaf.RefreshMotion();
                    need(!leaf.Animating && !leaf.MotionAllowed(),"Motion.Asked (Reduce motion) stops the animation at once");
                    Motion.Asked = false;
                    leaf.RefreshMotion();
                    need(leaf.Animating,"motion allowed again restarts the animation");
                    shell.prefs.reduceMotion = true;
                    leaf.RefreshMotion();
                    need(!leaf.Animating,"prefs.reduceMotion stops the animation at once");
                    shell.prefs.reduceMotion = false;
                    leaf.RefreshMotion();
                    need(leaf.Animating,"clearing prefs.reduceMotion restarts the animation");
                    Motion.Still = true;
                    leaf.RefreshMotion();
                    need(!leaf.Animating && leaf.LeafScale == 1 && leaf.GlowOpacity == 0.34,"Motion.Still stops and restores the static ready base pose");
                } else {
                    need(!leaf.Animating,"when Windows animations are off the leaf stays static");
                    shell.prefs.reduceMotion = true; leaf.RefreshMotion(); need(!leaf.Animating,"reduced motion static leaf");
                    shell.prefs.reduceMotion = false; leaf.RefreshMotion(); need(!leaf.Animating,"Motion.Calm static leaf");
                }

                // Synthetic control models on the live leaf: pulse only for Thawing without percent, flames only for Ready.
                Motion.Still = true; Motion.Asked = false;
                if (motionPossible) {
                    Motion.Still = false; leaf.RefreshMotion();
                    shell.Leaf.Show(ShaderLeafModel.Of(new[]{ new ShaderState { Phase = ShaderPhase.Preparing } },shell.T,shell.Grouped,shell.ShaderPercent));
                    PumpUntil(() => leaf.Animating,3000,"Thawing without percent pulses");
                    need(leaf.Mode == ShaderLeafMode.Thawing && !leaf.FlamesVisible && leaf.MotionAllowed(),"Thawing without percent pulses without flame tips");
                    if (evidence != null) LeafCapture(item,Path.Combine(evidence,"rail-shaders-thawing-pulse.png"),2);
                    shell.Leaf.Show(ShaderLeafModel.Of(new[]{ new ShaderState { Phase = ShaderPhase.Preparing, Percent = 0.42 } },shell.T,shell.Grouped,shell.ShaderPercent));
                    PumpUntil(() => !leaf.Animating,3000,"Thawing with percent is static");
                    need(Math.Abs(leaf.FrostHeight - 128.0 * 0.58) < 0.001 && !leaf.FlamesVisible,"Thawing with real percent does not pulse and has no flames");
                    if (evidence != null) LeafCapture(item,Path.Combine(evidence,"rail-shaders-thawing-42.png"),2);
                    shell.Leaf.Show(ShaderLeafModel.Of(new[]{ new ShaderState { Phase = ShaderPhase.Unavailable } },shell.T,shell.Grouped,shell.ShaderPercent));
                    PumpUntil(() => leaf.LeafScale == 1 && !leaf.Animating,3000,"Cold stops the pulse and restores the static pose");
                    if (evidence != null) LeafCapture(item,Path.Combine(evidence,"rail-shaders-cold.png"),2);
                    Motion.Still = true;
                }

                // No games through the real shell path.
                shell.prefs.library.Clear(); shell.UpdateStatus(); Settle();
                m = shell.ShaderLeafNow();
                need(m.Count == 0 && m.Mode == ShaderLeafMode.Cold && m.StateText == shell.T("shaderLeafNoGames") && m.Tooltip == shell.T("shaderPrepNone"),
                    "empty library: Cold leaf, 'No games yet' text with shaderPrepNone tooltip");
                need(AutomationProperties.GetItemStatus(item) == shell.T("shaderLeafNoGames") && AutomationProperties.GetName(leaf) == shell.T("warmup") + ", " + shell.T("shaderLeafNoGames")
                    && AutomationProperties.GetHelpText(leaf) == shell.T("shaderPrepNone"),"empty library accessible state and tooltip");
                if (motionPossible) {
                    Motion.Still = false; Motion.Asked = false;
                    leaf.Show(ShaderLeafModel.Of(new[]{ new ShaderState { Phase = ShaderPhase.Ready, EssentialReady = true } },shell.T,shell.Grouped,shell.ShaderPercent));
                    PumpUntil(() => leaf.Animating,3000,"a synthetic Ready leaf animates again before closing");
                }
                shell.Close(); closed = true;
                need(!leaf.Animating,"closing the window stops any leaf animation");
            } finally {
                if (!closed) shell.Close();
            }
            if (LeafEvidenceDir() != null) {
                string dir = LeafEvidenceDir(); Directory.CreateDirectory(dir);
                LeafSheet(shell,Path.Combine(dir,"leaf-states-dark.png"),true,96);
                LeafSheet(shell,Path.Combine(dir,"leaf-states-light.png"),false,96);
                LeafSheet(shell,Path.Combine(dir,"leaf-states-dark@2x.png"),true,192);
                LeafSheet(shell,Path.Combine(dir,"leaf-states-light@2x.png"),false,192);
            }
        } finally {
            Motion.Still = stillWas; Motion.Asked = askedWas; EngineRunningProbe = probe;
        }
    }
}
}
