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
/// <summary>Launcher-drawn illustration of a 32:9 screen: the 16:9 safe
/// area, where the HUD sits for each wide-interface choice, the image fit
/// and the black bars in cutscenes. Purely a preview; it writes no settings
/// and needs no engine reader.</summary>
internal sealed class UltrawidePreview : FrameworkElement {
    internal string Shape = "screen", WideUi = "edges";
    internal bool Stretched, CutsceneOn;
    internal int FovOnFoot, FovVehicle, FovFirstPerson;
    internal Brush Screen, Safe, Edge, Hud, Bars;

    internal static void Geometry(double width,double height,bool stretched,string wideUi,bool cutsceneOn,
        out Rect screen,out Rect safe,out Rect[] hud,out Rect[] cutBars) {
        double w = Math.Max(0,width), h = Math.Max(0,height);
        double sw = Math.Min(Math.Max(0,w - 8),Math.Max(0,h - 8) * 32.0 / 9.0);
        double sh = sw * 9.0 / 32.0;
        if (sh > Math.Max(0,h - 8)) { sh = Math.Max(0,h - 8); sw = sh * 32.0 / 9.0; }
        screen = new Rect(Math.Round((w - sw) / 2,2),Math.Round((h - sh) / 2,2),sw,sh);
        double safeW = sh * 16.0 / 9.0;
        safe = new Rect(Math.Round(screen.X + (sw - safeW) / 2,2),screen.Y,safeW,sh);
        double bw = Math.Min(40,Math.Max(10,sw * 0.09)), bh = Math.Min(22,Math.Max(8,sh * 0.26));
        bool centered = wideUi == "centered";
        double left = centered ? safe.X + 8 : screen.X + 8, right = centered ? safe.Right - 8 - bw : screen.Right - 8 - bw;
        hud = new[]{
            new Rect(Math.Round(left,2),Math.Round(screen.Y + 8,2),bw,bh),
            new Rect(Math.Round(right - bw * 0.2,2),Math.Round(screen.Bottom - 8 - bh * 0.72,2),bw * 1.2,bh * 0.72)
        };
        cutBars = cutsceneOn ? new[]{
            new Rect(screen.X,screen.Y,sw,Math.Round(sh * 0.11,2)),
            new Rect(screen.X,Math.Round(screen.Bottom - sh * 0.11,2),sw,Math.Round(sh * 0.11,2))
        } : new Rect[0];
    }

    protected override Size MeasureOverride(Size availableSize) {
        double width = Double.IsInfinity(availableSize.Width) ? 520 : availableSize.Width;
        return new Size(Math.Max(0,width),148);
    }

    protected override void OnRender(DrawingContext dc) {
        double w = ActualWidth, h = ActualHeight;
        if (w <= 0 || h <= 0) return;
        Rect screen, safe; Rect[] hud, cutBars;
        Geometry(w,h,Stretched,WideUi,CutsceneOn,out screen,out safe,out hud,out cutBars);
        var edge = new Pen(Edge ?? Brushes.Gray,1);
        dc.PushClip(new RectangleGeometry(new Rect(0,0,w,h)));
        dc.DrawRectangle(Screen ?? Brushes.Transparent,edge,screen);
        if (Stretched) dc.DrawRectangle(Safe ?? Brushes.Transparent,null,screen);
        else {
            dc.DrawRectangle(Safe ?? Brushes.Transparent,null,safe);
            var side = new SolidColorBrush(Colors.Black) { Opacity = 0.32 };
            dc.DrawRectangle(side,null,new Rect(screen.X,screen.Y,safe.X - screen.X,screen.Height));
            dc.DrawRectangle(side,null,new Rect(safe.Right,screen.Y,screen.Right - safe.Right,screen.Height));
        }
        var safePen = new Pen(Hud ?? Brushes.White,1) { DashStyle = new DashStyle(new double[]{ 3,3 },0) };
        dc.DrawRectangle(null,safePen,safe);
        var hudBrush = Hud ?? Brushes.White;
        dc.PushOpacity(0.9);
        foreach (var r in hud) dc.DrawRectangle(hudBrush,null,r);
        dc.Pop();
        if (cutBars.Length > 0) {
            var barBrush = Bars ?? Brushes.Black;
            dc.PushOpacity(0.86);
            foreach (var r in cutBars) dc.DrawRectangle(barBrush,null,r);
            dc.Pop();
        }
        dc.Pop();
    }
}

internal sealed partial class Shell {
    void WideWrite(GameEntry game,string what,Action<GraphicsSettings> change) {
        var g = GraphicsFor(game);
        if (g.ReadOnly) return;
        AutoBackup("preset");
        change(g);
        LogImage("ultrawide quick: " + what,g);
        SaveGraphics(g);
    }
    internal void UltrawideSetShape(GameEntry game,string shape) {
        if (shape != "32:9" && shape != "screen") return;
        WideWrite(game,"aspect " + shape,g => OutputShapes.SetShape(g,shape));
    }
    internal void UltrawideSetWideUi(GameEntry game,string word) {
        if (!OutputShapes.WideUis.Contains(word)) return;
        WideWrite(game,"interface " + word,g => OutputShapes.SetWideUi(g,word));
    }
    internal void UltrawideSetStretch(GameEntry game,bool stretched) {
        WideWrite(game,stretched ? "image stretched" : "image black bars",g => OutputShapes.SetFit(g,stretched));
    }
    internal void UltrawideSetCutsceneBars(GameEntry game,bool on) {
        WideWrite(game,on ? "cutscene bars on" : "cutscene bars off",g => g.SetSwitch("cutscene_bars",on ? "on" : "off"));
    }
    internal void UltrawideSetFov(GameEntry game,string which,int value) {
        WideWrite(game,"FOV " + which + " " + value,g => {
            if (which == "first_person") g.FirstPersonFov = value;
            else if (which == "vehicle") g.FovVehicle = value;
            else g.FovOnFoot = value;
        });
    }

    void FillWide() {
        if (pane == null) return;
        if (pane.Wide != null) {
            var old = pane.Wide.Parent as Panel;
            if (old != null) old.Children.Remove(pane.Wide);
            pane.Wide = null;
        }
        if (settingPage != "display" || settingsQuery.Length > 0 || pane.Game == null) return;
        pane.Wide = UltrawidePanel(pane.Game);
        pane.List.Children.Insert(0,pane.Wide);
    }

    FrameworkElement WideDropdown(string label,string name,int[] values,int current,Action<int> changed,bool enabled) {
        string[] labels = values.Select(v => v == 0 ? M("menu.hint.default") : v.ToString(System.Globalization.CultureInfo.InvariantCulture) + "°").ToArray();
        int at = Math.Max(0,Array.IndexOf(values,current));
        return Dropdown(name,labels,at,i => changed(values[i]),190,enabled);
    }

    FrameworkElement UltrawidePanel(GameEntry game) {
        var g = GraphicsFor(game);
        var outer = new StackPanel { Margin = new Thickness(0,0,0,24) };
        var body = Pane(outer,T("ultraQuickTitle"));
        body.Children.Add(Words(T("ultraQuickHint"),12.5,17,P("Muted"),400,true));
        string shape = OutputShapes.ShapeOf(g), wideUi = OutputShapes.WideUiOf(g);
        bool stretched = OutputShapes.Stretched(g), cutscene = g.SwitchWord("cutscene_bars") == "on";
        var preview = new UltrawidePreview {
            Shape = shape, WideUi = wideUi, Stretched = stretched, CutsceneOn = cutscene,
            FovOnFoot = g.FovOnFoot, FovVehicle = g.FovVehicle, FovFirstPerson = g.FirstPersonFov,
            Screen = P("Surface"), Safe = P("Field"), Edge = P("Edge"), Hud = P("AccentLine"), Bars = P("Ink")
        };
        string shapeWord = shape == "32:9" ? M("menu.shape.32_9") : shape == "screen" ? M("menu.shape.screen") : shape == "21:9" ? M("menu.shape.21_9") : M("menu.shape.16_9");
        string wideWord = M("menu.wide_ui." + wideUi), cutWord = M("menu.sw.cutscene_bars") + " " + (cutscene ? M("on") : M("off"));
        string fovText = g.FovOnFoot == 0 ? M("menu.hint.default") : g.FovOnFoot.ToString(System.Globalization.CultureInfo.InvariantCulture) + "°";
        AutomationProperties.SetName(preview,T("ultraQuickPreview",shapeWord,wideWord,cutWord,fovText));
        var frame = new Border { Margin = new Thickness(0,10,0,0), Child = preview, CornerRadius = Theme.Round("field"), Background = P("Field"), BorderBrush = P("Edge"), BorderThickness = new Thickness(1), Padding = new Thickness(2) };
        body.Children.Add(frame);
        var legend = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(2,6,0,0) };
        legend.Children.Add(Words(T("ultraQuickSafe"),12,16,P("Faint")));
        var placement = Words(wideUi == "centered" ? M("menu.wide_ui.centered") : M("menu.wide_ui.edges"),12,16,P("Faint"));
        placement.Margin = new Thickness(16,0,0,0);
        legend.Children.Add(placement);
        body.Children.Add(legend);

        var controls = new StackPanel();
        body.Children.Add(controls);
        Action<FrameworkElement> add = row => { row.Margin = new Thickness(0,10,0,0); controls.Children.Add(row); };
        Action<string,UIElement> line = (label,control) => add(new SideRow(Words(label,13.5,18,P("Ink"),500),control) { Least = 170 });
        int shapeAt = shape == "32:9" ? 0 : shape == "screen" ? 1 : -1;
        line(M("menu.shape"),(FrameworkElement)Segmented(M("menu.shape"),new[]{M("menu.shape.32_9"),M("menu.shape.screen")},shapeAt,
            i => UltrawideSetShape(game,i == 0 ? "32:9" : "screen"),!g.ReadOnly,wrap:false));
        line(M("menu.wide_ui"),(FrameworkElement)Segmented(M("menu.wide_ui"),new[]{M("menu.wide_ui.edges"),M("menu.wide_ui.centered")},
            Math.Max(0,Array.IndexOf(OutputShapes.WideUis,wideUi)),i => UltrawideSetWideUi(game,OutputShapes.WideUis[i]),!g.ReadOnly,wrap:false));
        line(M("panel.aspect"),(FrameworkElement)Segmented(M("panel.aspect"),new[]{M("panel.aspects.1"),M("panel.aspects.2")},stretched ? 1 : 0,
            i => UltrawideSetStretch(game,i == 1),!g.ReadOnly,wrap:false));
        line(M("menu.sw.cutscene_bars"),Switch(M("menu.sw.cutscene_bars"),cutscene,!g.ReadOnly,on => UltrawideSetCutsceneBars(game,on)));
        line(M("menu.fov_on_foot"),WideDropdown(M("menu.fov_on_foot"),M("menu.fov_on_foot") + ", " + T("ultraQuickTitle"),GraphicsSettings.CameraFovs,g.FovOnFoot,v => UltrawideSetFov(game,"on_foot",v),!g.ReadOnly));
        line(M("menu.fov_vehicle"),WideDropdown(M("menu.fov_vehicle"),M("menu.fov_vehicle"),GraphicsSettings.CameraFovs,g.FovVehicle,v => UltrawideSetFov(game,"vehicle",v),!g.ReadOnly));
        line(M("menu.first_person_fov"),WideDropdown(M("menu.first_person_fov"),M("menu.first_person_fov"),GraphicsSettings.FirstPersonFovs,g.FirstPersonFov,v => UltrawideSetFov(game,"first_person",v),!g.ReadOnly));
        return outer;
    }
}
}
