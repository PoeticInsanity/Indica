// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;

namespace Coroq {
internal sealed class ContentColumn : Decorator {
    internal const double Widest = 1280, Side = 40;
    static double Fit(double width) { return Math.Max(0,Math.Min(Widest,width - 2 * Side)); }
    protected override Size MeasureOverride(Size available) {
        bool open = Double.IsInfinity(available.Width);
        double width = open ? Widest : Fit(available.Width);
        if (Child == null) return new Size(open ? width + 2 * Side : available.Width,0);
        Child.Measure(new Size(width,available.Height));
        return new Size(open ? width + 2 * Side : available.Width,Child.DesiredSize.Height);
    }
    protected override Size ArrangeOverride(Size final) {
        if (Child != null) Child.Arrange(new Rect(Side,0,Fit(final.Width),final.Height));
        return final;
    }
}

internal sealed class PaneRow : Panel {
    internal double Gap = 16, Least = 340;
    int Count(double width) {
        int n = InternalChildren.Count;
        if (n == 0 || Double.IsInfinity(width)) return Math.Max(1,n);
        int most = Math.Max(1,(int)Math.Floor((width + Gap) / (Least + Gap)));
        if (most >= n) return n;
        while (most > 1 && n % most != 0) most--;
        return most;
    }
    protected override Size MeasureOverride(Size available) {
        int n = Count(available.Width);
        double width = Double.IsInfinity(available.Width) ? Least : Math.Max(0,(available.Width - Gap * (n - 1)) / n), high = 0, line = 0;
        for (int i = 0; i < InternalChildren.Count; i++) {
            InternalChildren[i].Measure(new Size(width,Double.PositiveInfinity));
            line = Math.Max(line,InternalChildren[i].DesiredSize.Height);
            if (i % n == n - 1 || i == InternalChildren.Count - 1) { high += (high > 0 ? Gap : 0) + line; line = 0; }
        }
        return new Size(Double.IsInfinity(available.Width) ? n * width + Gap * (n - 1) : available.Width,high);
    }
    protected override Size ArrangeOverride(Size final) {
        int n = Count(final.Width);
        double width = Math.Max(0,(final.Width - Gap * (n - 1)) / n), top = 0;
        for (int first = 0; first < InternalChildren.Count; first += n) {
            int last = Math.Min(first + n,InternalChildren.Count);
            double line = 0;
            for (int i = first; i < last; i++) line = Math.Max(line,InternalChildren[i].DesiredSize.Height);
            for (int i = first; i < last; i++) InternalChildren[i].Arrange(new Rect((i - first) * (width + Gap),top,width,line));
            top += line + Gap;
        }
        return final;
    }
}

internal sealed class EndRow : Panel {
    internal double Gap = 24;
    internal EndRow(UIElement main,UIElement end) { ClipToBounds = true; Children.Add(main); if (end != null) Children.Add(end); }
    protected override Size MeasureOverride(Size available) {
        double high = 0, wide = 0;
        for (int i = InternalChildren.Count - 1; i >= 0; i--) {
            var child = InternalChildren[i];
            child.Measure(new Size(i == 1 ? Double.PositiveInfinity : available.Width,available.Height));
            high = Math.Max(high,child.DesiredSize.Height); wide += child.DesiredSize.Width + (i == 1 ? Gap : 0);
        }
        return new Size(Double.IsInfinity(available.Width) ? wide : available.Width,high);
    }
    protected override Size ArrangeOverride(Size final) {
        var main = InternalChildren[0];
        main.Arrange(new Rect(0,0,Math.Min(final.Width,main.DesiredSize.Width),final.Height));
        if (InternalChildren.Count > 1) {
            var end = InternalChildren[1];
            bool fits = main.DesiredSize.Width + Gap + end.DesiredSize.Width <= final.Width + 0.5;
            end.Arrange(new Rect(fits ? final.Width - end.DesiredSize.Width : final.Width + 8,0,end.DesiredSize.Width,final.Height));
        }
        return final;
    }
}

internal sealed class Flow : Panel {
    internal double Gap = 8;
    internal bool Right, Middle;
    internal Flow(IEnumerable<UIElement> items = null) { if (items != null) foreach (var item in items) if (item != null) Children.Add(item); }
    List<List<UIElement>> Rows(double width) {
        var rows = new List<List<UIElement>>();
        double line = 0;
        foreach (UIElement child in InternalChildren) {
            if (child.Visibility == Visibility.Collapsed) continue;
            double w = child.DesiredSize.Width;
            if (rows.Count == 0 || line + Gap + w > width + 0.5) { rows.Add(new List<UIElement>()); line = w; } else line += Gap + w;
            rows[rows.Count - 1].Add(child);
        }
        return rows;
    }
    double Wide(List<UIElement> row) { return row.Sum(c => c.DesiredSize.Width) + Gap * (row.Count - 1); }
    protected override Size MeasureOverride(Size available) {
        foreach (UIElement child in InternalChildren) child.Measure(new Size(available.Width,Double.PositiveInfinity));
        var rows = Rows(available.Width);
        return rows.Count == 0 ? new Size() : new Size(rows.Max(r => Wide(r)),rows.Sum(r => r.Max(c => c.DesiredSize.Height)) + Gap * (rows.Count - 1));
    }
    protected override Size ArrangeOverride(Size final) {
        double top = 0;
        foreach (var row in Rows(final.Width)) {
            double spare = Math.Max(0,final.Width - Wide(row)), left = Right ? spare : Middle ? Math.Floor(spare / 2) : 0, tall = row.Max(c => c.DesiredSize.Height);
            foreach (var child in row) { child.Arrange(new Rect(left,top,Math.Min(final.Width,child.DesiredSize.Width),tall)); left += child.DesiredSize.Width + Gap; }
            top += tall + Gap;
        }
        return final;
    }
}

internal sealed class SideRow : Panel {
    internal double Gap = 16, Below = 8, Least = 260;
    bool under;
    internal SideRow(UIElement main,UIElement end) { Children.Add(main); if (end != null) Children.Add(end); }
    protected override Size MeasureOverride(Size available) {
        var main = InternalChildren[0]; var end = InternalChildren.Count > 1 ? InternalChildren[1] : null;
        if (end == null) { main.Measure(available); return main.DesiredSize; }
        end.Measure(new Size(available.Width,Double.PositiveInfinity));
        double beside = available.Width - Gap - end.DesiredSize.Width;
        main.Measure(new Size(Double.PositiveInfinity,Double.PositiveInfinity));
        under = beside < Math.Min(Least,main.DesiredSize.Width);
        main.Measure(new Size(under ? available.Width : beside,Double.PositiveInfinity));
        double wide = Double.IsInfinity(available.Width) ? main.DesiredSize.Width + Gap + end.DesiredSize.Width : available.Width;
        return under ? new Size(wide,main.DesiredSize.Height + Below + end.DesiredSize.Height) : new Size(wide,Math.Max(main.DesiredSize.Height,end.DesiredSize.Height));
    }
    protected override Size ArrangeOverride(Size final) {
        var main = InternalChildren[0]; var end = InternalChildren.Count > 1 ? InternalChildren[1] : null;
        if (end == null) { main.Arrange(new Rect(final)); return final; }
        var foot = end.DesiredSize;
        if (under) { main.Arrange(new Rect(0,0,final.Width,main.DesiredSize.Height)); end.Arrange(new Rect(0,main.DesiredSize.Height + Below,Math.Min(final.Width,foot.Width),foot.Height)); }
        else { main.Arrange(new Rect(0,0,Math.Max(0,final.Width - Gap - foot.Width),final.Height)); end.Arrange(new Rect(Math.Max(0,final.Width - foot.Width),0,foot.Width,final.Height)); }
        return final;
    }
}

internal sealed class HeadRow : Panel {
    const double Close = 0.8, Least = 0.55, Gap = 24, Under = 14, Above = 7;
    readonly FrameworkElement name;
    readonly UIElement line, end;
    double scale = 1;
    bool stacked;
    internal HeadRow(FrameworkElement title,UIElement status,UIElement actions) {
        name = title; line = status; end = actions;
        foreach (var part in new[]{ title, status, actions }) if (part != null) Children.Add(part);
    }
    protected override Size MeasureOverride(Size available) {
        var free = new Size(Double.PositiveInfinity,Double.PositiveInfinity);
        name.Measure(free); end.Measure(free);
        double wide = name.DesiredSize.Width, room = Math.Max(0,available.Width - Gap - end.DesiredSize.Width);
        stacked = line != null && wide * Close > room;
        double own = stacked ? available.Width : room;
        scale = line == null || wide <= own || wide <= 0 ? 1 : Math.Max(Least,own / wide);
        name.Measure(new Size(own / scale,Double.PositiveInfinity));
        double names = name.DesiredSize.Height * scale, foot = 0;
        if (line != null) { line.Measure(new Size(room,Double.PositiveInfinity)); foot = line.DesiredSize.Height; }
        double high = stacked ? names + Under + Math.Max(foot,end.DesiredSize.Height) : Math.Max(names + (foot > 0 ? Above + foot : 0),end.DesiredSize.Height);
        return new Size(Double.IsInfinity(available.Width) ? wide + Gap + end.DesiredSize.Width : available.Width,high);
    }
    protected override Size ArrangeOverride(Size final) {
        double names = name.DesiredSize.Height * scale, foot = line == null ? 0 : line.DesiredSize.Height, high = end.DesiredSize.Height;
        double room = Math.Max(0,final.Width - Gap - end.DesiredSize.Width), top = 0;
        if (!stacked) top = line == null ? (final.Height - names) / 2 : final.Height - names - Above - foot;
        name.RenderTransform = scale == 1 ? Transform.Identity : new ScaleTransform(scale,scale);
        name.Arrange(new Rect(0,top,(stacked ? final.Width : room) / scale,name.DesiredSize.Height));
        if (line != null) line.Arrange(new Rect(0,stacked ? final.Height - (high + foot) / 2 : final.Height - foot,room,foot));
        end.Arrange(new Rect(final.Width - end.DesiredSize.Width,line == null ? (final.Height - high) / 2 : final.Height - high,end.DesiredSize.Width,high));
        return final;
    }
}

internal sealed class Fact {
    internal string Label, Note;
    internal string[] Parts;
    internal Action Act;
}

internal sealed partial class Shell {
    internal const double PageTop = 44, TabTop = 22;
    bool pageBleeds;

    TextBlock Words(string s,double size,double line,Brush ink,int weight = 400,bool wrap = false) {
        var t = wrap ? Text(s,size,ink,weight) : Line(s,size,ink,weight);
        t.LineStackingStrategy = LineStackingStrategy.BlockLineHeight; t.LineHeight = line;
        return t;
    }
    TextBlock Headline(string s,double size,double line,Brush ink,bool wrap = false) {
        var t = Heading(s,size,ink);
        t.LineStackingStrategy = LineStackingStrategy.BlockLineHeight; t.LineHeight = line;
        if (!wrap) { t.TextWrapping = TextWrapping.NoWrap; t.TextTrimming = TextTrimming.CharacterEllipsis; }
        return t;
    }

    FrameworkElement PageView(string key,string title,Panel body,UIElement end = null) {
        var column = new StackPanel();
        if (title != null) {
            var head = new DockPanel { Margin = new Thickness(0,0,0,22), MinHeight = 34 };
            if (end != null) { DockPanel.SetDock(end,Dock.Right); head.Children.Add(end); }
            head.Children.Add(Headline(title,PageTitleSize,32,P("Ink")));
            column.Children.Add(head);
        }
        column.Children.Add(body);
        return PageScroll(key,column,PageTop,0);
    }
    FrameworkElement TabView(string key,Panel body) { return ColumnScroll(key,body,TabTop); }
    ScrollViewer ColumnScroll(string key,UIElement content,double top) {
        var column = new ContentColumn { Child = content, Margin = new Thickness(0,top,0,40) };
        var scroll = PageScroller(new ScrollViewer { Style = S("PageScroll"), Content = column, VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Focusable = false, PanningMode = PanningMode.VerticalOnly });
        if (key != null) KeepScroll(scroll,key);
        return scroll;
    }
    FrameworkElement PageScroll(string key,UIElement content,double top,double picture) {
        pageBleeds = true;
        var scroll = ColumnScroll(key,content,top);
        return UnderCaption(scroll,picture);
    }
    FrameworkElement UnderCaption(ScrollViewer scroll,double picture) {
        var page = new Grid();
        page.Children.Add(scroll);
        var c = pal["Page"];
        var fade = new LinearGradientBrush { StartPoint = new Point(0.5,0), EndPoint = new Point(0.5,1) };
        fade.GradientStops.Add(new GradientStop(c,0)); fade.GradientStops.Add(new GradientStop(c,0.6)); fade.GradientStops.Add(new GradientStop(Color.FromArgb(0,c.R,c.G,c.B),1));
        fade.Freeze();
        var band = new Border { Height = TopBarHeight + 8, VerticalAlignment = VerticalAlignment.Top, Background = fade, IsHitTestVisible = false, Opacity = 0 };
        page.Children.Add(band);
        bool onArt = picture > 0;
        double from = Math.Max(0,picture - TopBarHeight);
        scroll.ScrollChanged += delegate {
            double at = scroll.VerticalOffset;
            band.Opacity = Math.Max(0,Math.Min(1,(at - from) / 16));
            if (onArt && page.IsLoaded) CaptionTone(at < from);
        };
        return page;
    }

    FrameworkElement Tabs(string name,string[] labels,int selected,Action<int> changed,UIElement end = null) {
        var row = new StackPanel { Orientation = Orientation.Horizontal };
        string group = "tab" + Guid.NewGuid().ToString("N");
        for (int i = 0; i < labels.Length; i++) {
            int index = i;
            var tab = new RadioButton { Style = S("Tab"), Content = labels[i], GroupName = group, IsChecked = i == selected };
            AutomationProperties.SetName(tab,labels[i]);
            tab.Checked += delegate { Guard(delegate { changed(index); }); };
            row.Children.Add(tab);
        }
        KeyboardNavigation.SetDirectionalNavigation(row,KeyboardNavigationMode.Cycle);
        var strip = new Border { BorderBrush = P("PaneEdge"), BorderThickness = new Thickness(0,0,0,1), Child = new ContentColumn { Child = new EndRow(row,end) } };
        AutomationProperties.SetName(strip,name);
        return strip;
    }
    FrameworkElement Views(string name,string[] labels,int selected,Action<int> changed,UIElement end = null) {
        var pick = (FrameworkElement)Segmented(name,labels,selected,changed,true,null,null,false);
        return new EndRow(pick,end) { Margin = new Thickness(0,0,0,18) };
    }
    FrameworkElement ViewHead(string title,Action back,UIElement end = null) {
        var row = new DockPanel { Margin = new Thickness(0,0,0,18), MinHeight = 34 };
        var arrow = Btn("",back,"IconStyle",Icons.Of("arrow-left"));
        arrow.Margin = new Thickness(-10,0,6,0); arrow.ToolTip = T("back"); AutomationProperties.SetName(arrow,T("back"));
        DockPanel.SetDock(arrow,Dock.Left); row.Children.Add(arrow);
        if (end != null) { DockPanel.SetDock(end,Dock.Right); row.Children.Add(end); }
        row.Children.Add(Headline(title,SectionTitleSize,24,P("Ink")));
        return row;
    }

    PaneRow Panes(Panel parent) {
        var row = new PaneRow { Margin = new Thickness(0,0,0,16) };
        parent.Children.Add(row);
        return row;
    }
    StackPanel Pane(Panel parent,string title = null,UIElement end = null,string tone = null) {
        bool work = tone == "flame";
        var body = new StackPanel();
        Grid.SetIsSharedSizeScope(body,true);
        var stack = new StackPanel();
        if (title != null || end != null) {
            var head = new DockPanel { Margin = new Thickness(0,0,0,12), MinHeight = 22 };
            if (end != null) { DockPanel.SetDock(end,Dock.Right); head.Children.Add(end); }
            head.Children.Add(Headline(title ?? "",16,22,P("Ink")));
            stack.Children.Add(head);
        }
        stack.Children.Add(body);
        var face = new Border { CornerRadius = Theme.Round("pane"), Background = P(work ? "Work" : "Pane"), BorderBrush = P(work ? "WorkEdge" : "PaneEdge"),
            BorderThickness = new Thickness(1), Padding = new Thickness(19,17,19,19), Child = stack, Margin = new Thickness(0,0,0,parent is PaneRow ? 0 : 16) };
        if (title != null) AutomationProperties.SetName(face,title);
        parent.Children.Add(face);
        return body;
    }
    Button PaneLink(string label,Action act,string icon = "chevron-right") {
        var link = icon == null ? Btn(label,act,"LinkStyle") : BtnAfter(label,act,"LinkStyle",Icons.Of(icon));
        var row = link.Content as StackPanel;
        if (row != null) ((FrameworkElement)row.Children[1]).Margin = new Thickness(6,0,0,0);
        link.Margin = new Thickness(0,-3,-8,-3);
        return link;
    }
    TextBlock GroupTitle(Panel parent,string title) {
        var t = Headline(title,CardTitleSize,22,P("Ink"));
        t.Margin = new Thickness(0,parent.Children.Count == 0 ? 0 : 28,0,8);
        parent.Children.Add(t);
        return t;
    }
    FrameworkElement Facts(params Fact[] facts) {
        var row = new PaneRow { Gap = 24, Least = 170 };
        foreach (var fact in facts) {
            if (fact == null) continue;
            var f = fact;
            var stack = new StackPanel();
            var label = Words(f.Label,13,18,P("Muted")); stack.Children.Add(label);
            var value = Words("",25,30,P("Ink")); value.Margin = new Thickness(0,3,0,3);
            Typography.SetNumeralAlignment(value,FontNumeralAlignment.Tabular);
            for (int i = 0; f.Parts != null && i < f.Parts.Length; i++) {
                bool figure = i % 2 == 0;
                if (String.IsNullOrEmpty(f.Parts[i])) continue;
                if (!figure) value.Inlines.Add(new Run(" ") { FontSize = 12 });
                else if (i > 0) value.Inlines.Add(new Run("  ") { FontSize = 13 });
                value.Inlines.Add(figure
                    ? new Run(f.Parts[i]) { FontFamily = Cyrillic ? Theme.DisplayPlain : Theme.Title, FontWeight = Theme.WeightOf("title"), FontStretch = Cyrillic ? FontStretches.Normal : Theme.StretchOf("title") }
                    : new Run(f.Parts[i]) { FontSize = 14, Foreground = P("Muted") });
            }
            stack.Children.Add(value);
            if (!String.IsNullOrEmpty(f.Note)) { var note = Words(f.Note,13,18,P("Faint")); note.ToolTip = f.Note; stack.Children.Add(note); }
            string said = f.Label + ", " + String.Join(" ",(f.Parts ?? new string[0]).Where(p => !String.IsNullOrEmpty(p))) + (String.IsNullOrEmpty(f.Note) ? "" : ", " + f.Note);
            if (f.Act == null) { AutomationProperties.SetName(stack,said); row.Children.Add(stack); continue; }
            var open = new Button { Style = S("Plain"), FocusVisualStyle = S("RingSquare"), Content = stack, HorizontalContentAlignment = HorizontalAlignment.Stretch, VerticalAlignment = VerticalAlignment.Top };
            AutomationProperties.SetName(open,said);
            open.MouseEnter += delegate { label.Foreground = P("Ink"); };
            open.MouseLeave += delegate { label.Foreground = P("Muted"); };
            open.Click += delegate { Guard(f.Act); };
            row.Children.Add(open);
        }
        return row;
    }
    FrameworkElement CheckLine(string tone,string name,string value,string fixLabel = null,Action fix = null) {
        var row = new Grid { Margin = new Thickness(0,0,0,9) };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(28) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto, SharedSizeGroup = "checkName" });
        row.ColumnDefinitions.Add(new ColumnDefinition());
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        string icon = tone == "Ok" ? "check" : tone == "Amber" ? "triangle-exclamation-point" : tone == "Danger" ? "circle-x" : "info";
        var mark = Icons.Draw(icon,16,P(tone)); mark.HorizontalAlignment = HorizontalAlignment.Left; mark.VerticalAlignment = VerticalAlignment.Top; mark.Margin = new Thickness(0,1,0,0);
        row.Children.Add(mark);
        var label = Words(name,13.5,18,P("Ink"),500); label.MinWidth = 90; label.MaxWidth = 200; label.Margin = new Thickness(0,0,16,0); label.VerticalAlignment = VerticalAlignment.Top;
        Grid.SetColumn(label,1); row.Children.Add(label);
        var said = Words(value ?? "",13.5,18,P("Muted"),400,true); said.VerticalAlignment = VerticalAlignment.Top;
        Grid.SetColumn(said,2); row.Children.Add(said);
        if (fixLabel != null) {
            var act = Btn(fixLabel,fix,"LinkStyle"); act.Foreground = P("AccentLine"); act.Margin = new Thickness(12,-5,-8,-5); act.VerticalAlignment = VerticalAlignment.Top;
            AutomationProperties.SetName(act,fixLabel + ", " + name);
            Grid.SetColumn(act,3); row.Children.Add(act);
        }
        AutomationProperties.SetName(row,name + ", " + value);
        return row;
    }
    Button Small(Button b) {
        b.MinHeight = Tokens.Number("control.small"); b.FontSize = 13.5;
        if (b.Padding.Left > 13) b.Padding = new Thickness(13,0,13,0);
        return b;
    }
    FrameworkElement Warning(string text,string label = null,Action act = null,Action close = null,string tone = "Amber") {
        var row = new DockPanel { MinHeight = 34 };
        string icon = tone == "Ok" ? "circle-check" : tone == "Teal" || tone == "Info" ? "info" : tone == "Danger" ? "circle-exclamation-point" : "triangle-exclamation-point";
        var mark = Icons.Draw(icon,16,P(tone)); mark.Margin = new Thickness(0,0,10,0); mark.VerticalAlignment = VerticalAlignment.Center;
        DockPanel.SetDock(mark,Dock.Left); row.Children.Add(mark);
        if (close != null) {
            var hide = Btn("",close,"IconStyle",Icons.Of("x")); hide.MinHeight = 30; hide.MinWidth = 30; hide.Margin = new Thickness(4,0,0,0);
            hide.ToolTip = T("close"); AutomationProperties.SetName(hide,T("close"));
            DockPanel.SetDock(hide,Dock.Right); row.Children.Add(hide);
        }
        var go = label == null ? null : Small(Btn(label,act,"Button"));
        if (go != null) go.VerticalAlignment = VerticalAlignment.Center;
        var said = Words(text,14,20,P("Ink"),500,true);
        row.Children.Add(go == null ? (UIElement)said : new SideRow(said,go));
        string soft = tone == "Ok" ? "OkSoft" : tone == "Teal" ? "TealSoft" : tone == "Info" ? "InfoSoft" : tone == "Danger" ? "DangerSoft" : "AmberSoft";
        var strip = new Border { CornerRadius = Theme.Round("notice"), Background = P(soft), Padding = new Thickness(16,5,close != null ? 7 : 16,5), Margin = new Thickness(0,0,0,16), Child = row };
        if (label != null && close == null) strip.Padding = new Thickness(16,5,6,5);
        AutomationProperties.SetName(strip,text);
        return strip;
    }
    FrameworkElement Nothing(string title,string line = null,params Button[] actions) {
        var box = new StackPanel { HorizontalAlignment = HorizontalAlignment.Center, Margin = new Thickness(0,72,0,72), MaxWidth = 560 };
        var head = Headline(title,SectionTitleSize,24,P("Ink"),true); head.HorizontalAlignment = HorizontalAlignment.Center; head.TextAlignment = TextAlignment.Center;
        box.Children.Add(head);
        if (!String.IsNullOrEmpty(line)) {
            var more = Words(line,14,22,P("Muted"),400,true); more.TextAlignment = TextAlignment.Center; more.HorizontalAlignment = HorizontalAlignment.Center; more.Margin = new Thickness(0,8,0,0);
            box.Children.Add(more);
        }
        if (actions.Length > 0) box.Children.Add(new Flow(actions) { Middle = true, Margin = new Thickness(0,20,0,0) });
        return box;
    }

    FrameworkElement PagePicture(GameEntry g,double height) {
        pageBleeds = true;
        var scene = new Grid { Height = height, ClipToBounds = true, VerticalAlignment = VerticalAlignment.Top };
        if (Materials.Contrast) return scene;
        if (g == null) { scene.Children.Add(FaintMark(height)); return scene; }
        captionArt = true;
        scene.Children.Add(CoverHost(g,"banner"));
        var c = pal["Page"]; var s = pal["Scrim"];
        Func<double,Color,Color> at = (alpha,tone) => Color.FromArgb((byte)Math.Round(255 * alpha),tone.R,tone.G,tone.B);
        double band = Math.Min(0.5,72 / Math.Max(72,height));
        var top = new LinearGradientBrush { StartPoint = new Point(0.5,0), EndPoint = new Point(0.5,1) };
        top.GradientStops.Add(new GradientStop(at(0.42,s),0)); top.GradientStops.Add(new GradientStop(at(0,s),band)); top.Freeze();
        var floor = new LinearGradientBrush { StartPoint = new Point(0.5,0), EndPoint = new Point(0.5,1) };
        floor.GradientStops.Add(new GradientStop(at(0,c),0.38)); floor.GradientStops.Add(new GradientStop(at(0.62,c),0.72)); floor.GradientStops.Add(new GradientStop(at(1,c),1)); floor.Freeze();
        var side = new LinearGradientBrush { StartPoint = new Point(0,0.5), EndPoint = new Point(1,0.5) };
        side.GradientStops.Add(new GradientStop(at(0.62,c),0)); side.GradientStops.Add(new GradientStop(at(0,c),0.58)); side.Freeze();
        foreach (var shade in new Brush[]{ side, floor, top }) scene.Children.Add(new Border { Background = shade, IsHitTestVisible = false });
        return scene;
    }
    FrameworkElement FaintMark(double height) {
        var box = new Canvas { ClipToBounds = true, IsHitTestVisible = false };
        double size = Math.Max(420,height * 1.35);
        var mark = Theme.Logo(size,P("Copper")); mark.Opacity = dark ? 0.09 : 0.14;
        Canvas.SetRight(mark,-size * 0.18); Canvas.SetTop(mark,-size * 0.12);
        box.Children.Add(mark);
        return box;
    }
}
}
