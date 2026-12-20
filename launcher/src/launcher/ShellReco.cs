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
    Dictionary<string,TuneChange> recoDiff;
    bool recoEdit;
    double recoAim;
    static readonly Dictionary<string,int> RecoPage = new Dictionary<string,int> {
        {"console",0},{"display",0},{"resolution",0},{"frameRate",0},{"textureDetail",0},{"upscaler",1},{"upscalerMode",1},{"frameGeneration",1},{"frameGenerationAuto",1},{"reflex",1},{"rayTracing",2} };

    void RecoBegin(GraphicsSettings g) {
        recoDiff = null; recoEdit = !g.ReadOnly; recoAim = 0;
        var t = TunedFor(current);
        if (t == null || current == null) return;
        recoDiff = Optimizer.Diff(t,g,current,prefs,WideDisplay).ToDictionary(c => c.Key);
        if (Optimizer.Proposals(t,g).Count > 0) recoAim = t.Target;
    }
    int RecoCount(int page) { return recoDiff == null ? 0 : recoDiff.Keys.Count(k => RecoPage.ContainsKey(k) && RecoPage[k] == page); }
    bool RecoDiffers(string key) { return key != null && recoDiff != null && recoDiff.ContainsKey(key); }
    string RecoDifferWords(int n) { return n == 1 ? M("menu.reco.differ_one") : GameMenu.Format(M("menu.reco.differ"),n.ToString(locale.Culture)); }
    Brush Faded(string key,double alpha) {
        var solid = P(key) as SolidColorBrush;
        return solid == null ? P(key) : Palette.Solid(solid.Color,alpha);
    }

    FrameworkElement RecoPill(bool edit) {
        if (recoDiff == null) return null;
        int n = recoDiff.Count;
        var row = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        if (n == 0) {
            var check = Glyph(Icons.Of("circle-check"),16,P("Teal")); check.Margin = new Thickness(0,0,8,0); check.VerticalAlignment = VerticalAlignment.Center;
            row.Children.Add(check);
            var matches = Text(T("recoMatches"),13,P("Muted")); matches.TextWrapping = TextWrapping.NoWrap; row.Children.Add(matches);
            if (recoAim > 0) {
                var aim = Btn(T("optProposeOpen",recoAim.ToString("0",locale.Culture)),delegate { var t = TunedFor(current); if (t != null) ShowOptimize(t); },"Ghost",Icons.Of("gauge"));
                aim.MinHeight = Tokens.Number("control.buttonSmall"); aim.Margin = new Thickness(8,0,0,0); aim.IsEnabled = edit && !working;
                row.Children.Add(aim);
            }
            var ok = new Border { Child = row, VerticalAlignment = VerticalAlignment.Center };
            AutomationProperties.SetName(ok,T("recoMatches"));
            return ok;
        }
        string says = RecoDifferWords(n);
        row.Children.Add(Status(says,P("Accent"),P("Ink")));
        var restore = Btn(M("menu.reco.restore"),delegate { var t = TunedFor(current); if (t != null) ShowOptimize(t); },"Ghost",Icons.Of("rotate-ccw"));
        restore.MinHeight = Tokens.Number("control.buttonSmall"); restore.Margin = new Thickness(8,0,0,0);
        restore.ToolTip = T("recoRestoreHint"); restore.IsEnabled = edit && !working;
        row.Children.Add(restore);
        var pill = new Border { Child = row, VerticalAlignment = VerticalAlignment.Center };
        AutomationProperties.SetName(pill,says);
        return pill;
    }

    UIElement RecoLine(string key) {
        TuneChange c;
        if (recoDiff == null || !recoDiff.TryGetValue(key,out c)) return null;
        var line = new WrapPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0,6,0,0), Background = Brushes.Transparent };
        var said = new TextBlock { FontSize = 13, VerticalAlignment = VerticalAlignment.Center, TextWrapping = TextWrapping.Wrap };
        said.Inlines.Add(new System.Windows.Documents.Run(T("recoPicked") + " ") { Foreground = P("Muted") });
        said.Inlines.Add(new System.Windows.Documents.Run(OptValue(key,c.Picked)) { Foreground = P("Ink"), FontWeight = FontWeight.FromOpenTypeWeight(600) });
        line.Children.Add(said);
        var apply = Btn(T("recoApply"),delegate {
            var t = TunedFor(current); if (t == null || current == null) return;
            ApplyOptimize(current,t,new List<TuneChange> { c },WideDisplay);
        },"Ghost");
        apply.Foreground = P("AccentLine"); apply.FontSize = 13; apply.FontWeight = FontWeights.SemiBold; apply.MinHeight = 24; apply.Padding = new Thickness(8,0,8,0); apply.Margin = new Thickness(2,0,0,0);
        apply.IsEnabled = recoEdit && !working;
        AutomationProperties.SetName(apply,T("recoApply") + ": " + OptLabel(key) + ", " + OptValue(key,c.Picked));
        line.Children.Add(apply);
        string why = OptReason(c);
        if (why != null) line.ToolTip = why;
        return line;
    }
}
}
