// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Shapes;

namespace Coroq {
internal enum ShaderLeafMode { Cold, Thawing, Frozen, Ready }
internal enum ShaderLeafCondition { NoGames, Unknown, ToPrepare, Rebuild, Queued, Unavailable, Preparing, Stalled, Paused, Stopped, Partial, World, Rest, Ready }

internal sealed class ShaderLeafGame {
    internal GameEntry Game;
    internal ShaderState State;
    internal ShaderLeafCondition Condition;
    internal string StateText, Detail;
    internal bool Active { get { return Condition == ShaderLeafCondition.Preparing || Condition == ShaderLeafCondition.Stalled; } }
    internal bool Frozen {
        get {
            return Condition == ShaderLeafCondition.Paused || Condition == ShaderLeafCondition.Stopped || Condition == ShaderLeafCondition.Partial
                || Condition == ShaderLeafCondition.World || Condition == ShaderLeafCondition.Rest;
        }
    }
    internal bool Ready { get { return Condition == ShaderLeafCondition.Ready; } }
}

/// <summary>Read-only aggregate of the real shader state of every considered
/// game. The visual mode follows the contract: Thawing only while an engine
/// run is actually Preparing/Stalled, Frozen for paused/stopped/partial/rest,
/// Ready only when every considered game is actually Ready, Cold otherwise.
/// Percent and counts come from ShaderState/GameEntry only; no value is made up.</summary>
internal sealed class ShaderLeafModel {
    internal ShaderLeafMode Mode;
    internal ShaderLeafCondition Primary;
    internal ShaderLeafGame PrimaryGame;
    internal readonly List<ShaderLeafGame> Games = new List<ShaderLeafGame>();
    internal int Count, ReadyCount, ActiveCount, FrozenCount, QueuedCount, Done, Total;
    internal double? Percent;
    internal double VisualProgress;
    internal bool PulseOnly;
    internal string StateText = "", Tooltip = "";

    internal static ShaderLeafModel Of(IList<ShaderState> states, Func<string,object[],string> t, Func<int,string> grouped, Func<ShaderState,string> percentText) {
        return new Builder(t,grouped,percentText).Build(states);
    }

    sealed class Builder {
        readonly Func<string,object[],string> t;
        readonly Func<int,string> grouped;
        readonly Func<ShaderState,string> percentText;

        internal Builder(Func<string,object[],string> t, Func<int,string> grouped, Func<ShaderState,string> percentText) {
            this.t = t; this.grouped = grouped; this.percentText = percentText;
        }
        string T(string key, params object[] args) { return t(key,args); }
        string Grouped(int n) { return grouped(n); }

        internal ShaderLeafModel Build(IList<ShaderState> states) {
            var model = new ShaderLeafModel();
            var seen = new HashSet<GameEntry>();
            if (states != null) {
                foreach (ShaderState s in states) {
                    if (s != null && s.Game != null && !seen.Add(s.Game)) continue;
                    var item = new ShaderLeafGame { State = s, Game = s == null ? null : s.Game };
                    item.Condition = Classify(s);
                    item.StateText = TextOf(item);
                    item.Detail = DetailOf(item);
                    model.Games.Add(item);
                }
            }
            model.Count = model.Games.Count;
            if (model.Count == 0) {
                model.Mode = ShaderLeafMode.Cold;
                model.Primary = ShaderLeafCondition.NoGames;
                model.StateText = T("shaderLeafNoGames");
                model.Tooltip = T("shaderPrepNone");
                return model;
            }
            ShaderLeafGame active = null, frozen = null, cold = null, ready = null;
            foreach (ShaderLeafGame item in model.Games) {
                if (item.Ready) {
                    model.ReadyCount++;
                    if (ready == null) ready = item;
                } else if (item.Active) {
                    model.ActiveCount++;
                    if (active == null || (!active.State.Percent.HasValue && item.State != null && item.State.Percent.HasValue)) active = item;
                } else if (item.Frozen) {
                    model.FrozenCount++;
                    if (frozen == null || FrozenRank(item.Condition) > FrozenRank(frozen.Condition)) frozen = item;
                } else {
                    if (item.Condition == ShaderLeafCondition.Queued) model.QueuedCount++;
                    if (cold == null || ColdRank(item.Condition) > ColdRank(cold.Condition)) cold = item;
                }
                if (item.Game != null) {
                    int total = Math.Max(0,ShaderState.EssentialTotal(item.Game));
                    int done = item.State != null && item.State.EssentialReady ? total : Math.Max(0,ShaderState.EssentialDone(item.Game));
                    model.Total += total; model.Done += done;
                }
            }
            ShaderLeafGame primary;
            if (model.ActiveCount > 0) {
                model.Mode = ShaderLeafMode.Thawing; primary = active; model.Primary = active.Condition;
                double? real = active.State == null ? null : active.State.Percent;
                if (real.HasValue && !Double.IsNaN(real.Value) && !Double.IsInfinity(real.Value)) {
                    double at = Math.Max(0,Math.Min(1,real.Value));
                    model.Percent = at; model.VisualProgress = at; model.PulseOnly = false;
                } else {
                    model.Percent = null; model.VisualProgress = 0.5; model.PulseOnly = true;
                }
            } else if (model.FrozenCount > 0) {
                model.Mode = ShaderLeafMode.Frozen; primary = frozen; model.Primary = frozen.Condition;
            } else if (model.ReadyCount == model.Count) {
                model.Mode = ShaderLeafMode.Ready; primary = ready; model.Primary = ShaderLeafCondition.Ready; model.VisualProgress = 1;
            } else {
                model.Mode = ShaderLeafMode.Cold; primary = cold ?? model.Games[0]; model.Primary = primary.Condition;
            }
            model.PrimaryGame = primary;
            if (model.Count == 1) {
                model.StateText = model.Games[0].StateText;
            } else {
                var parts = new List<string>();
                parts.Add(T("shaderPrepReady",model.ReadyCount,model.Count));
                if (model.Mode != ShaderLeafMode.Ready && primary != null) parts.Add(primary.StateText);
                if (model.ActiveCount > 0 || model.QueuedCount > 0) parts.Add(T("shaderPrepBusy",model.ActiveCount,model.QueuedCount));
                model.StateText = String.Join(" \u00B7 ",parts.ToArray());
            }
            var lines = new List<string>();
            lines.Add(model.StateText);
            if (primary != null && !String.IsNullOrEmpty(primary.Detail) && !lines.Contains(primary.Detail)) lines.Add(primary.Detail);
            if (model.Total > 0) lines.Add(T("shaderPrepShaders",Grouped(model.Done),Grouped(model.Total)));
            model.Tooltip = String.Join("\n",lines.ToArray());
            return model;
        }

        static ShaderLeafCondition Classify(ShaderState s) {
            if (s == null) return ShaderLeafCondition.Unknown;
            switch (s.Phase) {
                case ShaderPhase.Ready: return s.EssentialReady && s.Failure == null ? ShaderLeafCondition.Ready : ShaderLeafCondition.Unknown;
                case ShaderPhase.Preparing: return ShaderLeafCondition.Preparing;
                case ShaderPhase.Stalled: return ShaderLeafCondition.Stalled;
                case ShaderPhase.Paused: return ShaderLeafCondition.Paused;
                case ShaderPhase.Stopped: return ShaderLeafCondition.Stopped;
                case ShaderPhase.Partial: return ShaderLeafCondition.Partial;
                case ShaderPhase.World: return ShaderLeafCondition.World;
                case ShaderPhase.Rest: return ShaderLeafCondition.Rest;
                case ShaderPhase.Queued: return ShaderLeafCondition.Queued;
                case ShaderPhase.Unavailable: return ShaderLeafCondition.Unavailable;
                case ShaderPhase.ToPrepare: return ShaderLeafCondition.ToPrepare;
                case ShaderPhase.Rebuild: return ShaderLeafCondition.Rebuild;
                default: return ShaderLeafCondition.Unknown;
            }
        }
        static int FrozenRank(ShaderLeafCondition c) {
            switch (c) {
                case ShaderLeafCondition.Stopped: return 5;
                case ShaderLeafCondition.Paused: return 4;
                case ShaderLeafCondition.Partial: return 3;
                case ShaderLeafCondition.World: return 2;
                case ShaderLeafCondition.Rest: return 1;
                default: return 0;
            }
        }
        static int ColdRank(ShaderLeafCondition c) {
            switch (c) {
                case ShaderLeafCondition.Unavailable: return 5;
                case ShaderLeafCondition.Unknown: return 4;
                case ShaderLeafCondition.Rebuild: return 3;
                case ShaderLeafCondition.ToPrepare: return 2;
                case ShaderLeafCondition.Queued: return 1;
                default: return 0;
            }
        }
        static int RestCount(ShaderState s) {
            if (s == null) return 0;
            return s.Rest > 0 ? s.Rest : ShaderPace.RestOf(s.Game);
        }
        string TextOf(ShaderLeafGame item) {
            ShaderState s = item.State;
            switch (item.Condition) {
                case ShaderLeafCondition.NoGames: return T("shaderLeafNoGames");
                case ShaderLeafCondition.Unknown: return T("shaderLeafUnknown");
                case ShaderLeafCondition.Unavailable: return T("shadersUnavailable");
                case ShaderLeafCondition.ToPrepare: return T("shadersToPrepare");
                case ShaderLeafCondition.Rebuild: return T("shadersToRebuild");
                case ShaderLeafCondition.Queued: return T("shaderLeafQueued");
                case ShaderLeafCondition.Ready: return T("shadersReady");
                case ShaderLeafCondition.Preparing:
                case ShaderLeafCondition.Stalled:
                    return s != null && s.Percent.HasValue ? T("playPreparing",percentText(s)) : T("shadersPreparing");
                case ShaderLeafCondition.Paused:
                    return s != null && s.Percent.HasValue && s.Percent.Value >= 0.01 ? T("shadersPausedAt",percentText(s)) : T("shadersPaused");
                case ShaderLeafCondition.Stopped:
                    return s != null && s.Percent.HasValue && s.Percent.Value >= 0.01 ? T("shadersStoppedAt",percentText(s)) : T("shadersStopped");
                case ShaderLeafCondition.Partial: return T("shadersPartial");
                case ShaderLeafCondition.World: return T("shadersMore",Grouped(s == null ? 0 : Math.Max(0,s.World)));
                case ShaderLeafCondition.Rest: return T("shadersMore",Grouped(RestCount(s)));
                default: return T("shaderLeafUnknown");
            }
        }
        string DetailOf(ShaderLeafGame item) {
            ShaderState s = item.State;
            if (item.Condition == ShaderLeafCondition.Partial && s != null && s.Failed > 0) return T("shaderPaneFailed",Grouped(s.Failed));
            if (item.Condition == ShaderLeafCondition.World && s != null) return T("shaderPaneWorld",Grouped(Math.Max(0,s.World)));
            if (item.Condition == ShaderLeafCondition.Rest) return T("shaderPaneRest",Grouped(RestCount(s)));
            if (item.Condition == ShaderLeafCondition.Stopped && s != null && !String.IsNullOrEmpty(s.Failure)) return T("warmupFailed");
            return null;
        }
    }
}

/// <summary>The animated Indica leaf in the rail's Shaders slot. It draws the
/// original Indica leaf vector in the 18 px glyph slot and changes its frozen,
/// thawing or fiery ready look from ShaderLeafModel. Only a Thawing state
/// without a real percent pulses, and only Ready shows flame tips; both stop
/// when motion is reduced, the leaf is unloaded/hidden, the window is
/// deactivated or minimized and when it is closed.</summary>
internal sealed class ShaderLeaf : Grid {
    internal const double Slot = 18;
    static readonly Color ColdTopDark = Rgb(0x9E,0xDC,0xFF), ColdBottomDark = Rgb(0x2F,0x72,0xC4);
    static readonly Color ColdTopLight = Rgb(0x63,0xB8,0xFA), ColdBottomLight = Rgb(0x1E,0x5E,0xAE);
    static readonly Color FrozenTopDark = Rgb(0x93,0xA4,0xC2), FrozenBottomDark = Rgb(0x52,0x5E,0x7A);
    static readonly Color FrozenTopLight = Rgb(0x6F,0x7E,0x9C), FrozenBottomLight = Rgb(0x45,0x50,0x6A);
    static readonly Color ReadyTop = Rgb(0xFF,0xA8,0x3A), ReadyMid = Rgb(0xFF,0x62,0x1E), ReadyBottom = Rgb(0xD9,0x24,0x24);
    static readonly Color ThawBlue = Rgb(0x4F,0xA8,0xE8), ThawPurple = Rgb(0xA8,0x55,0xF7), ThawAmber = Rgb(0xF5,0xA6,0x23);
    static readonly Color FrostTop = Rgb(0xF4,0xFB,0xFF), FrostBottom = Rgb(0xB8,0xE4,0xFF);
    static readonly Geometry FlameShape = FrozenGeometry("M 12,36 C 4,30 1,22 5,13 C 7,17 8,17 9,12 C 10,7 13,3 17,0 C 20,9 23,18 19,26 C 17,31 15,34 12,36 Z");

    readonly bool forDark;
    readonly Func<bool> reduced;
    readonly Viewbox box;
    readonly ScaleTransform swell = new ScaleTransform(1,1);
    readonly Ellipse glow;
    readonly Canvas flameLayer, frostHost;
    readonly Path leafPath, frostPath, veinPath, stemPath;
    readonly Path[] flames;
    readonly TranslateTransform[] drifts;
    readonly RectangleGeometry frostClip = new RectangleGeometry(new Rect(0,0,128,128));
    ShaderLeafModel model;
    bool animating, windowClosed;
    double baseGlow, frostHeight;
    Window hookedWindow;
    EventHandler windowMotion, windowClosedHandler;
    DependencyPropertyChangedEventHandler windowVisibleHandler;

    internal ShaderLeafModel Model { get { return model; } }
    internal ShaderLeafMode Mode { get { return model == null ? ShaderLeafMode.Cold : model.Mode; } }
    internal bool Animating { get { return animating; } }
    internal bool FlamesVisible { get { return flameLayer.Visibility == Visibility.Visible; } }
    internal int FlameCount { get { return flames.Length; } }
    internal double FrostHeight { get { return frostHeight; } }
    internal Brush LeafBrush { get { return leafPath.Fill; } }
    internal Brush FlameBrush { get { return flames.Length > 0 ? flames[0].Fill : null; } }
    internal double GlowOpacity { get { return glow.Opacity; } }
    internal double LeafScale { get { return swell.ScaleX; } }
    internal Path LeafPath { get { return leafPath; } }
    internal Canvas FlameLayer { get { return flameLayer; } }
    internal Canvas FrostLayer { get { return frostHost; } }

    internal ShaderLeaf() : this(Slot, true, null) { UseRailSlot(); }
    internal ShaderLeaf(bool forDark, Func<bool> reduced) : this(Slot, forDark, reduced) { UseRailSlot(); }
    internal ShaderLeaf(double size, bool forDark, Func<bool> reduced) {
        this.forDark = forDark; this.reduced = reduced;
        Width = size; Height = size; SnapsToDevicePixels = true; IsHitTestVisible = false;
        box = new Viewbox { Width = size, Height = size, Stretch = Stretch.Uniform, RenderTransformOrigin = new Point(0.5,0.5), IsHitTestVisible = false };
        swell.ScaleX = 1; swell.ScaleY = 1;
        box.RenderTransform = swell;
        var art = new Canvas { Width = 128, Height = 128, IsHitTestVisible = false };
        box.Child = art;
        Children.Add(box);

        glow = new Ellipse { Width = 116, Height = 116, IsHitTestVisible = false, Opacity = 0 };
        Canvas.SetLeft(glow,6); Canvas.SetTop(glow,2);
        art.Children.Add(glow);

        flameLayer = new Canvas { Width = 128, Height = 128, Visibility = Visibility.Collapsed, IsHitTestVisible = false };
        art.Children.Add(flameLayer);
        double[] fx = { 57.5, 30.3, 85.7 }, fy = { 2, 21, 21 };
        flames = new Path[fx.Length]; drifts = new TranslateTransform[fx.Length];
        var flameFill = Vertical(Rgb(0xFF,0xE0,0x8A),Rgb(0xE0,0x24,0x1C),Rgb(0xFF,0x9A,0x2E));
        for (int i = 0; i < flames.Length; i++) {
            var drift = new TranslateTransform(0,0); drifts[i] = drift;
            var flame = new Path {
                Data = FlameShape, Fill = flameFill, Width = i == 0 ? 13 : 12, Height = i == 0 ? 18 : 17,
                Stretch = Stretch.Uniform, RenderTransform = drift, IsHitTestVisible = false, Opacity = 0.95
            };
            Canvas.SetLeft(flame,fx[i]); Canvas.SetTop(flame,fy[i]);
            flames[i] = flame; flameLayer.Children.Add(flame);
        }

        leafPath = new Path { Data = Theme.Leaf, IsHitTestVisible = false };
        art.Children.Add(leafPath);

        frostHost = new Canvas { Width = 128, Height = 128, Clip = frostClip, IsHitTestVisible = false, Visibility = Visibility.Collapsed };
        frostPath = new Path { Data = Theme.Leaf, IsHitTestVisible = false, Fill = Vertical(FrostTop,FrostBottom) };
        frostHost.Children.Add(frostPath);
        art.Children.Add(frostHost);

        veinPath = new Path {
            Data = Theme.LeafVeins, StrokeThickness = 2.4, StrokeLineJoin = PenLineJoin.Round, StrokeStartLineCap = PenLineCap.Round,
            StrokeEndLineCap = PenLineCap.Round, IsHitTestVisible = false
        };
        art.Children.Add(veinPath);
        stemPath = new Path {
            Data = Theme.LeafStem, StrokeThickness = 4.2, StrokeLineJoin = PenLineJoin.Round, StrokeStartLineCap = PenLineCap.Round,
            StrokeEndLineCap = PenLineCap.Round, IsHitTestVisible = false
        };
        art.Children.Add(stemPath);

        Loaded += delegate { HookWindow(); RefreshMotion(); };
        Unloaded += delegate { UnhookWindow(); windowClosed = true; StopAnimation(); };
        IsVisibleChanged += delegate { RefreshMotion(); };
    }

    void UseRailSlot() {
        Width = Slot; Height = Slot; Margin = new Thickness(0,0,12,0); VerticalAlignment = VerticalAlignment.Center;
    }

    static Color Rgb(int r,int g,int b) { return Color.FromRgb((byte)r,(byte)g,(byte)b); }
    static byte MixByte(byte a,byte b,double t) { t = Double.IsNaN(t) ? 0 : Math.Max(0,Math.Min(1,t)); return (byte)Math.Round(a + (b - a) * t); }
    static Color Mix(Color a,Color b,double t) { return Color.FromRgb(MixByte(a.R,b.R,t),MixByte(a.G,b.G,t),MixByte(a.B,b.B,t)); }
    static Color Lighten(Color c,double amount) { return Mix(c,Colors.White,amount); }
    static Color Darken(Color c,double amount) { return Mix(c,Colors.Black,amount); }
    static SolidColorBrush Solid(Color c) { var b = new SolidColorBrush(c); b.Freeze(); return b; }
    static LinearGradientBrush Vertical(Color top,Color bottom,Color? mid = null) {
        var b = new LinearGradientBrush { StartPoint = new Point(0.5,0), EndPoint = new Point(0.5,1) };
        b.GradientStops.Add(new GradientStop(top,0));
        if (mid.HasValue) b.GradientStops.Add(new GradientStop(mid.Value,0.52));
        b.GradientStops.Add(new GradientStop(bottom,1));
        b.Freeze();
        return b;
    }
    static Geometry FrozenGeometry(string data) { var g = Geometry.Parse(data); g.Freeze(); return g; }

    internal static Color ThawColor(double progress) {
        double t = Double.IsNaN(progress) ? 0 : Math.Max(0,Math.Min(1,progress));
        if (t <= 0.5) return Mix(ThawBlue,ThawPurple,t / 0.5);
        return Mix(ThawPurple,ThawAmber,(t - 0.5) / 0.5);
    }
    internal static Color ColdColor(bool dark) { return dark ? ColdBottomDark : ColdBottomLight; }
    internal static Color FrozenColor(bool dark) { return dark ? FrozenBottomDark : FrozenBottomLight; }

    internal void Show(ShaderLeafModel next) {
        if (next == null) return;
        ShaderLeafModel was = model;
        bool visualChanged = was == null || was.Mode != next.Mode || was.PulseOnly != next.PulseOnly
            || (next.Mode == ShaderLeafMode.Thawing && Math.Abs(was.VisualProgress - next.VisualProgress) > 0.0005);
        model = next;
        if (visualChanged) {
            ClearAnimations(); animating = false;
            ApplyVisuals();
        }
        RefreshMotion();
    }

    void ApplyVisuals() {
        Color top, mid, bottom, vein, stem, glowColor;
        double glowBase, frostOpacity, frostH;
        bool showFlames = false;
        switch (model.Mode) {
            case ShaderLeafMode.Thawing: {
                Color ramp = ThawColor(model.VisualProgress);
                top = Lighten(ramp,forDark ? 0.30 : 0.24); mid = ramp; bottom = Darken(ramp,forDark ? 0.24 : 0.30);
                vein = Rgb(0xF6,0xFA,0xFF); stem = vein; glowColor = ramp;
                glowBase = model.PulseOnly ? 0.16 : 0.14 + 0.10 * model.VisualProgress;
                frostH = 128.0 * (1.0 - model.VisualProgress);
                frostOpacity = 0.58 * (1.0 - 0.35 * model.VisualProgress);
                break;
            }
            case ShaderLeafMode.Frozen: {
                Color ft = forDark ? FrozenTopDark : FrozenTopLight, fb = forDark ? FrozenBottomDark : FrozenBottomLight;
                top = ft; mid = Mix(ft,fb,0.5); bottom = fb;
                vein = Rgb(0xDC,0xE4,0xF2); stem = vein; glowColor = Rgb(0x9A,0xAA,0xC8); glowBase = 0.06;
                frostH = 66; frostOpacity = 0.55;
                break;
            }
            case ShaderLeafMode.Ready: {
                top = ReadyTop; mid = ReadyMid; bottom = ReadyBottom;
                vein = Rgb(0xFF,0xF1,0xB8); stem = Rgb(0xFF,0xCE,0x66); glowColor = Rgb(0xFF,0x7A,0x1A); glowBase = 0.34;
                frostH = 0; frostOpacity = 0; showFlames = true;
                break;
            }
            default: {
                Color ct = forDark ? ColdTopDark : ColdTopLight, cb = forDark ? ColdBottomDark : ColdBottomLight;
                top = ct; mid = Mix(ct,cb,0.5); bottom = cb;
                vein = Rgb(0xF2,0xFB,0xFF); stem = vein; glowColor = Rgb(0x8F,0xD6,0xFF); glowBase = 0.10;
                frostH = 128; frostOpacity = 0.62;
                break;
            }
        }
        leafPath.Fill = Vertical(top,bottom,mid);
        veinPath.Stroke = Solid(vein);
        stemPath.Stroke = Solid(stem);
        frostH = Math.Max(0,Math.Min(128,frostH)); frostHeight = frostH;
        frostClip.Rect = new Rect(0,0,128,frostH);
        frostHost.Visibility = frostH > 0.5 ? Visibility.Visible : Visibility.Collapsed;
        frostHost.Opacity = frostOpacity;
        var radial = new RadialGradientBrush { Center = new Point(0.5,0.5), GradientOrigin = new Point(0.5,0.5), RadiusX = 0.5, RadiusY = 0.5 };
        radial.GradientStops.Add(new GradientStop(Color.FromArgb(170,glowColor.R,glowColor.G,glowColor.B),0));
        radial.GradientStops.Add(new GradientStop(Color.FromArgb(0,glowColor.R,glowColor.G,glowColor.B),1));
        radial.Freeze();
        glow.Fill = radial;
        baseGlow = glowBase; glow.Opacity = glowBase;
        flameLayer.Visibility = showFlames ? Visibility.Visible : Visibility.Collapsed;
        for (int i = 0; i < flames.Length; i++) { drifts[i].Y = 0; flames[i].Opacity = 0.95; }
    }

    void ClearAnimations() {
        swell.BeginAnimation(ScaleTransform.ScaleXProperty,null);
        swell.BeginAnimation(ScaleTransform.ScaleYProperty,null);
        glow.BeginAnimation(UIElement.OpacityProperty,null);
        for (int i = 0; i < flames.Length; i++) {
            flames[i].BeginAnimation(UIElement.OpacityProperty,null);
            drifts[i].BeginAnimation(TranslateTransform.YProperty,null);
        }
        swell.ScaleX = 1; swell.ScaleY = 1; glow.Opacity = baseGlow;
        for (int i = 0; i < flames.Length; i++) { drifts[i].Y = 0; flames[i].Opacity = 0.95; }
    }

    void StopAnimation() {
        ClearAnimations();
        animating = false;
    }

    internal bool MotionAllowed() {
        if (model == null) return false;
        if (Motion.Still || Motion.Calm || Motion.Held) return false;
        if (reduced != null && reduced()) return false;
        if (!IsLoaded || !IsVisible) return false;
        Window w = hookedWindow ?? Window.GetWindow(this);
        if (w == null || windowClosed || !w.IsVisible || !w.IsActive || w.WindowState == WindowState.Minimized) return false;
        return model.Mode == ShaderLeafMode.Ready || (model.Mode == ShaderLeafMode.Thawing && model.PulseOnly);
    }

    internal void RefreshMotion() {
        if (model == null) { if (animating) StopAnimation(); return; }
        bool want = MotionAllowed();
        if (want) { if (!animating) StartAnimation(); }
        else if (animating) StopAnimation();
    }

    void StartAnimation() {
        if (model == null) return;
        ClearAnimations();
        var ease = new SineEase { EasingMode = EasingMode.EaseInOut };
        if (model.Mode == ShaderLeafMode.Ready) {
            var halo = new DoubleAnimation(baseGlow,Math.Min(0.95,baseGlow + 0.26),TimeSpan.FromMilliseconds(1050)) { AutoReverse = true, RepeatBehavior = RepeatBehavior.Forever, EasingFunction = ease };
            glow.BeginAnimation(UIElement.OpacityProperty,halo);
            for (int i = 0; i < flames.Length; i++) {
                var rise = new DoubleAnimation(0,-(2.6 + i * 0.35),TimeSpan.FromMilliseconds(820 + i * 170)) { AutoReverse = true, RepeatBehavior = RepeatBehavior.Forever, EasingFunction = ease };
                drifts[i].BeginAnimation(TranslateTransform.YProperty,rise);
                var flick = new DoubleAnimation(0.58,1.0,TimeSpan.FromMilliseconds(640 + i * 130)) { AutoReverse = true, RepeatBehavior = RepeatBehavior.Forever, EasingFunction = ease };
                flames[i].BeginAnimation(UIElement.OpacityProperty,flick);
            }
        } else if (model.Mode == ShaderLeafMode.Thawing && model.PulseOnly) {
            double ms = Math.Max(600,Motion.Ms("spinner"));
            var pulse = new DoubleAnimation(0.93,1.07,TimeSpan.FromMilliseconds(ms)) { AutoReverse = true, RepeatBehavior = RepeatBehavior.Forever, EasingFunction = ease };
            swell.BeginAnimation(ScaleTransform.ScaleXProperty,pulse);
            swell.BeginAnimation(ScaleTransform.ScaleYProperty,pulse);
            var halo = new DoubleAnimation(baseGlow,Math.Min(0.95,baseGlow + 0.18),TimeSpan.FromMilliseconds(ms)) { AutoReverse = true, RepeatBehavior = RepeatBehavior.Forever, EasingFunction = ease };
            glow.BeginAnimation(UIElement.OpacityProperty,halo);
        }
        animating = true;
    }

    void HookWindow() {
        Window w = Window.GetWindow(this);
        if (w == hookedWindow) { windowClosed = false; return; }
        UnhookWindow();
        hookedWindow = w; windowClosed = false;
        if (w == null) return;
        windowMotion = delegate { RefreshMotion(); };
        windowVisibleHandler = delegate { RefreshMotion(); };
        windowClosedHandler = delegate { windowClosed = true; RefreshMotion(); };
        w.Activated += windowMotion; w.Deactivated += windowMotion; w.StateChanged += windowMotion;
        w.IsVisibleChanged += windowVisibleHandler; w.Closed += windowClosedHandler;
    }
    void UnhookWindow() {
        if (hookedWindow == null) return;
        hookedWindow.Activated -= windowMotion; hookedWindow.Deactivated -= windowMotion; hookedWindow.StateChanged -= windowMotion;
        hookedWindow.IsVisibleChanged -= windowVisibleHandler; hookedWindow.Closed -= windowClosedHandler;
        hookedWindow = null;
    }
}

internal sealed partial class Shell {
    ShaderLeaf shaderLeaf;
    internal ShaderLeaf Leaf { get { return shaderLeaf; } }

    internal ShaderLeafModel ShaderLeafNow() {
        var states = new List<ShaderState>();
        if (prefs != null && prefs.library != null)
            foreach (GameEntry g in prefs.library) if (g != null) states.Add(ShadersOf(g));
        foreach (ShaderState s in ShaderQueue()) if (s != null) states.Add(s);
        return ShaderLeafModel.Of(states,T,Grouped,ShaderPercent);
    }

    void UpdateShaderLeaf() {
        if (shaderLeaf == null) return;
        ShaderLeafModel leafNow = ShaderLeafNow();
        shaderLeaf.Show(leafNow);
        RadioButton item;
        if (navigation != null && navigation.TryGetValue("shaders",out item) && item != null) {
            AutomationProperties.SetHelpText(item,leafNow.Tooltip);
            AutomationProperties.SetItemStatus(item,leafNow.StateText);
            item.ToolTip = leafNow.Tooltip;
        }
        AutomationProperties.SetName(shaderLeaf,T("warmup") + ", " + leafNow.StateText);
        AutomationProperties.SetHelpText(shaderLeaf,leafNow.Tooltip);
    }
}
}
