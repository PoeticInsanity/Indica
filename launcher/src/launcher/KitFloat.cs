// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Shell;
using System.Windows.Threading;

namespace Coroq {
internal sealed class MenuEntry {
    internal static readonly MenuEntry Rule = new MenuEntry(null,null,null);
    internal readonly string Icon, Label;
    internal readonly Action Act;
    internal string Line, Keys, Off;
    internal bool Danger, On;
    internal MenuEntry(string icon,string label,Action act) { Icon = icon; Label = label; Act = act; }
}

internal sealed class Popover {
    internal Action Closed, Close;
    internal FrameworkElement Box;
}

internal sealed class Sheet {
    internal readonly StackPanel Body = new StackPanel();
    internal Flow Actions;
    internal Action Closed, Close;
    internal Button Enter;
    internal bool Open = true;
    internal void Foot(params Button[] buttons) {
        Actions.Children.Clear();
        foreach (var b in buttons) if (b != null) Actions.Children.Add(b);
        Actions.Margin = new Thickness(0,24,0,0);
        Enter = buttons.LastOrDefault(b => b != null);
    }
}

internal sealed class Layers : Grid {
    internal Action<UIElement> Raised, Dropped;
    protected override void OnVisualChildrenChanged(DependencyObject added,DependencyObject removed) {
        base.OnVisualChildrenChanged(added,removed);
        if (removed is UIElement && Dropped != null) Dropped((UIElement)removed);
        if (added is UIElement && Raised != null) Raised((UIElement)added);
    }
}

internal sealed partial class Shell {
    Effect SheetShadow(double blur) {
        if (Materials.Contrast) return null;
        return new DropShadowEffect { Color = dark ? Colors.Black : pal["Shadow"], BlurRadius = blur, ShadowDepth = blur / 3, Direction = 270, Opacity = dark ? 0.6 : 0.26, RenderingBias = RenderingBias.Performance };
    }
    Grid Floating(string role,FrameworkElement content,double blur) {
        var box = new Grid();
        var ground = new Plate { Role = role, Effect = SheetShadow(blur), IsHitTestVisible = false }; ground.SetResourceReference(Plate.FillProperty,"Sheet");
        var edge = new Border { CornerRadius = Theme.Round(role), Background = Brushes.Transparent, BorderThickness = new Thickness(1), SnapsToDevicePixels = true, Child = content };
        edge.SetResourceReference(Border.BorderBrushProperty,Materials.Contrast ? "Ink" : "PickEdge");
        box.Children.Add(ground); box.Children.Add(edge);
        return box;
    }

    sealed class Layer { internal UIElement Face, Before; internal Action Close; internal Func<UIElement> First; internal Func<Button> Enter; }
    readonly List<Layer> layers = new List<Layer>();
    UIElement focusOwed;
    string focusName;
    bool escaping;
    int pageHeld { get { return layers.Count; } }
    Layer TopLayer { get { return layers.Count == 0 ? null : layers[layers.Count - 1]; } }
    void HoldPage() {
        if (layout == null) return;
        bool free = pageHeld == 0;
        var way = free ? KeyboardNavigationMode.Continue : KeyboardNavigationMode.None;
        layout.IsHitTestVisible = free;
        KeyboardNavigation.SetTabNavigation(layout,way); KeyboardNavigation.SetDirectionalNavigation(layout,way); KeyboardNavigation.SetControlTabNavigation(layout,way);
    }
    void LayerUp(UIElement face) {
        if (!face.IsHitTestVisible) return;
        var at = new[]{ Keyboard.FocusedElement, FocusManager.GetFocusedElement(this) }.OfType<UIElement>().FirstOrDefault(e => e != this && IsDescendant(e));
        var layer = new Layer { Face = face, Before = at ?? focusOwed };
        layers.Add(layer); focusOwed = null;
        HoldPage();
        KeyboardNavigation.SetTabNavigation(face,KeyboardNavigationMode.Cycle); KeyboardNavigation.SetControlTabNavigation(face,KeyboardNavigationMode.Cycle);
        KeyboardNavigation.SetDirectionalNavigation(face,KeyboardNavigationMode.Contained);
        SettleFocus();
    }
    void LayerDown(UIElement face) {
        var layer = layers.LastOrDefault(l => l.Face == face);
        if (layer == null) return;
        layers.Remove(layer);
        HoldPage();
        focusOwed = layer.Before;
        focusName = focusOwed == null ? "" : NameOf(focusOwed);
        SettleFocus();
        if (drawOwed && pageHeld == 0) Dispatcher.BeginInvoke(new Action(DrawOwed),DispatcherPriority.Background);
    }
    void SettleFocus() { Dispatcher.BeginInvoke(new Action(FocusSettled),DispatcherPriority.Input); }
    void FocusSettled() {
        if (!IsActive) return;
        var before = focusOwed; focusOwed = null;
        var top = TopLayer;
        UIElement place = top == null ? layout : top.Face;
        var now = Keyboard.FocusedElement as DependencyObject;
        if (top == null ? now != null && now != this && IsDescendant(now) : place.IsKeyboardFocusWithin) return;
        if (before != null) {
            Func<UIElement,bool> takes = e => e.IsVisible && e.IsEnabled && e.IsHitTestVisible;
            var to = takes(before) && place.IsAncestorOf(before) ? before
                : focusName.Length == 0 ? null : Below<ButtonBase>(place).FirstOrDefault(b => takes(b) && b.Focusable && NameOf(b) == focusName);
            if (to != null && to.Focus()) return;
        }
        if (top != null) FocusIn(top);
    }
    void FocusIn(Layer layer) {
        var to = layer.First == null ? null : layer.First();
        if (to == null || !to.IsVisible || !to.IsEnabled || !to.Focus()) layer.Face.MoveFocus(new TraversalRequest(FocusNavigationDirection.First));
    }
    void FocusLater(UIElement e) { Dispatcher.BeginInvoke(new Action(delegate { if (IsActive && e.IsVisible) e.Focus(); }),DispatcherPriority.Input); }
    static bool DropdownOpen(DependencyObject at) { return OpenDropdown(at) != null; }
    static ComboBox OpenDropdown(DependencyObject at) {
        while (at != null) {
            var box = at as ComboBox ?? ItemsControl.ItemsControlFromItemContainer(at) as ComboBox;
            if (box != null) return box.IsDropDownOpen ? box : null;
            at = LogicalTreeHelper.GetParent(at) ?? (at is Visual ? VisualTreeHelper.GetParent(at) : null);
        }
        return null;
    }
    bool CloseTop() {
        var top = TopLayer;
        if (top == null) return false;
        if (top.Close != null) { Guard(top.Close); return true; }
        var source = PresentationSource.FromVisual(top.Face);
        if (source != null) {
            var e = new KeyEventArgs(Keyboard.PrimaryDevice,source,0,Key.Escape) { RoutedEvent = Keyboard.PreviewKeyDownEvent };
            escaping = true;
            try { top.Face.RaiseEvent(e); } finally { escaping = false; }
            if (e.Handled) return true;
        }
        var ways = new[]{ T("cancel"), T("close"), T("later"), T("dismiss") };
        var way = Below<Button>(top.Face).Where(b => b.IsEnabled && (b.IsCancel || ways.Contains(NameOf(b)))).OrderBy(b => b.IsCancel ? -1 : Array.IndexOf(ways,NameOf(b))).FirstOrDefault();
        if (way != null) way.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
        return true;
    }
    void LayerKeys(KeyEventArgs e) {
        if (e.Key == Key.Escape) { e.Handled = true; CloseTop(); return; }
        var focused = Keyboard.FocusedElement;
        bool inside = TopLayer.Face.IsKeyboardFocusWithin;
        if (e.Key == Key.Enter && Keyboard.Modifiers == ModifierKeys.None && TopLayer.Enter != null && !(focused is Button && inside) && !(focused is TextBox && ((TextBox)focused).AcceptsReturn)
            && !DropdownOpen(focused as DependencyObject)) {
            var enter = TopLayer.Enter();
            if (enter == null || !enter.IsEnabled) return;
            e.Handled = true; enter.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
        } else if (!inside && e.Key == Key.Tab) { e.Handled = true; FocusIn(TopLayer); }
    }

    Sheet OpenSheet(string title,string message = null,double width = 480) {
        var sheet = new Sheet();
        var host = overlay;
        var shade = new Grid { Background = P("Veil") };
        var card = new Grid { Width = width, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
        var content = new StackPanel();
        content.Children.Add(Headline(title,SectionTitleSize,24,P("Ink"),true));
        if (!String.IsNullOrEmpty(message)) { var words = Words(message,14,22,P("Muted"),400,true); words.Margin = new Thickness(0,8,0,0); content.Children.Add(words); }
        content.Children.Add(sheet.Body);
        sheet.Actions = new Flow { Right = true };
        content.Children.Add(sheet.Actions);
        var face = new Border { Padding = new Thickness(28,26,28,24), Child = content };
        card.Children.Add(Floating("dialog",null,60)); card.Children.Add(face);
        FitDialog(card,face,content,sheet.Actions);
        AutomationProperties.SetName(card,title);
        shade.Children.Add(card);
        sheet.Close = delegate {
            if (!sheet.Open) return;
            sheet.Open = false;
            host.Children.Remove(shade);
            if (sheet.Closed != null) sheet.Closed();
        };
        host.Children.Add(shade);
        TopLayer.Close = sheet.Close; TopLayer.Enter = () => sheet.Enter;
        TopLayer.First = () => FirstIn(sheet.Body,sheet);
        if (!Motion.Calm) { shade.Opacity = 0; Motion.To(shade,OpacityProperty,1,Motion.Ms("shade")); }
        Motion.Come(card,10,Motion.Ms("sheet"),0,0.985);
        return sheet;
    }
    static Control FirstIn(Panel part,Sheet sheet) { return Below<Control>(part).FirstOrDefault(c => c.Focusable && c.IsTabStop && c.IsVisible && c.IsEnabled) ?? sheet.Enter; }
    void Ask(string title,string message,string confirm,Action yes,bool danger = false,Action no = null,string keep = null,string glyph = null,bool closing = false,double width = 480) {
        if (overlay == null) return;
        var sheet = OpenSheet(title,message,width);
        if (keep == null) closing = true;
        if (closing) sheet.Closed = no;
        var cancel = Btn(keep ?? T("cancel"),delegate { sheet.Close(); if (!closing && no != null) no(); },"Ghost");
        var ok = Btn(confirm,delegate { sheet.Closed = null; sheet.Close(); yes(); },danger ? "DangerFill" : "Primary",glyph);
        sheet.Foot(cancel,ok);
        if (danger) sheet.Enter = cancel;
    }

    Popover OpenPopover(FrameworkElement anchor,FrameworkElement content,double width,bool right = false) {
        var pop = new Popover();
        var host = overlay;
        bool typed = InputManager.Current.MostRecentInputDevice is KeyboardDevice;
        var layer = new Grid { Background = Brushes.Transparent };
        WindowChrome.SetIsHitTestVisibleInChrome(layer,true);
        var scroll = new ScrollViewer { Style = S("DialogScroll"), Content = content, VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Focusable = false, Margin = new Thickness(6) };
        var box = Floating("menu",scroll,36);
        box.HorizontalAlignment = HorizontalAlignment.Left; box.VerticalAlignment = VerticalAlignment.Top; box.Focusable = true; box.FocusVisualStyle = null; KeyboardNavigation.SetIsTabStop(box,false);
        if (width > 0) box.Width = width;
        layer.Children.Add(box);
        pop.Box = box;
        bool open = true;
        SizeChangedEventHandler resized = null;
        pop.Close = delegate {
            if (!open) return;
            open = false;
            host.SizeChanged -= resized;
            host.Children.Remove(layer);
            if (pop.Closed != null) pop.Closed();
        };
        resized = delegate { pop.Close(); };
        layer.MouseDown += (s,e) => { if (!box.IsMouseOver) { e.Handled = true; SecondPress.Forget(); Guard(pop.Close); } };
        host.Children.Add(layer);
        TopLayer.Close = pop.Close; TopLayer.First = () => typed ? null : box;
        Place(host,anchor,box,right);
        host.SizeChanged += resized;
        Motion.Come(box,-6,Motion.Ms("menu"));
        return pop;
    }
    void Place(FrameworkElement host,FrameworkElement anchor,Grid box,bool right) {
        double w = host.ActualWidth > 0 ? host.ActualWidth : view.Width, h = host.ActualHeight > 0 ? host.ActualHeight : view.Height;
        Rect at;
        try { at = anchor.TransformToVisual(host).TransformBounds(new Rect(anchor.RenderSize)); } catch (InvalidOperationException) { at = new Rect(w / 2,h / 3,0,0); }
        box.Measure(new Size(w - 16,Double.PositiveInfinity));
        var size = box.DesiredSize;
        const double near = 6, edge = 8;
        double head = TopBarHeight + 4, foot = h - edge, below = foot - at.Bottom - near, above = at.Top - near - head;
        double left = right ? at.Right - size.Width : at.Left, aside = right ? at.Left - near - size.Width : at.Right + near;
        bool under = size.Height <= below, over = !under && size.Height <= above;
        bool beside = !under && !over && aside >= edge && aside + size.Width <= w - edge;
        if (!beside && !over) under = under || below >= above;
        box.MaxHeight = Math.Max(120,beside ? foot - head : under ? below : above);
        double high = Math.Min(size.Height,box.MaxHeight);
        double top = beside ? Math.Max(head,Math.Min(at.Top,foot - high)) : under ? at.Bottom + near : at.Top - near - high;
        box.Margin = new Thickness(Math.Max(edge,Math.Min(w - size.Width - edge,beside ? aside : left)),Math.Max(edge,top),0,0);
    }
    Popover OpenMenu(FrameworkElement anchor,bool right,params MenuEntry[] entries) {
        var list = new StackPanel { MinWidth = 228, MaxWidth = 372 };
        Popover pop = null;
        bool icons = entries.Any(e => e.Icon != null);
        for (int i = 0; i < entries.Length; i++) {
            var entry = entries[i];
            if (entry == MenuEntry.Rule) {
                if (i > 0 && i < entries.Length - 1) list.Children.Add(new Border { Height = 1, Background = P("Edge"), Margin = new Thickness(8,5,8,5) });
                continue;
            }
            var ink = P(entry.Danger ? "Danger" : "Ink");
            var row = new DockPanel();
            if (icons) {
                var icon = entry.Icon == null ? new Border { Width = 16 } : Icons.Draw(entry.Icon,16,entry.Danger ? ink : P("Muted"));
                icon.Margin = new Thickness(0,0,12,0); icon.VerticalAlignment = VerticalAlignment.Center;
                DockPanel.SetDock(icon,Dock.Left); row.Children.Add(icon);
            }
            if (entry.On) { var on = Icons.Draw("check",16,P("AccentLine")); on.Margin = new Thickness(16,0,0,0); DockPanel.SetDock(on,Dock.Right); row.Children.Add(on); }
            if (entry.Keys != null) {
                var keys = Words(entry.Keys,11.5,16,P("Faint")); keys.FontFamily = Mono; keys.Margin = new Thickness(20,0,0,0); keys.VerticalAlignment = VerticalAlignment.Center;
                DockPanel.SetDock(keys,Dock.Right); row.Children.Add(keys);
            }
            string more = entry.Off ?? entry.Line;
            var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
            words.Children.Add(Words(entry.Label,14,19,ink,500));
            if (!String.IsNullOrEmpty(more)) words.Children.Add(Words(more,12,16,P("Faint"),400,true));
            row.Children.Add(words);
            var item = new Button { Style = S("SheetItem"), Content = row, HorizontalContentAlignment = HorizontalAlignment.Stretch, IsEnabled = entry.Off == null };
            if (!String.IsNullOrEmpty(more)) { item.MinHeight = 48; item.Padding = new Thickness(12,6,12,6); }
            AutomationProperties.SetName(item,String.IsNullOrEmpty(more) ? entry.Label : entry.Label + ", " + more);
            item.Click += delegate { pop.Close(); if (entry.Act != null) Guard(entry.Act); };
            list.Children.Add(item);
        }
        KeyboardNavigation.SetDirectionalNavigation(list,KeyboardNavigationMode.Cycle);
        pop = OpenPopover(anchor,list,0,right);
        var box = pop.Box;
        box.PreviewKeyDown += (s,e) => {
            if (!box.IsFocused || e.Key != Key.Down && e.Key != Key.Up && e.Key != Key.Home && e.Key != Key.End) return;
            box.MoveFocus(new TraversalRequest(e.Key == Key.Up || e.Key == Key.End ? FocusNavigationDirection.Last : FocusNavigationDirection.First)); e.Handled = true;
        };
        return pop;
    }

    Border Toast(string title,string body,string kind,Button primary = null,bool sticky = false,Button secondary = null,FrameworkElement content = null) {
        Tell(kind,title,body);
        bool brief = String.IsNullOrEmpty(body) && content == null;
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0,5,0,5) };
        var head = Words(title,14,20,null,brief ? 500 : 600,true); head.SetResourceReference(TextBlock.ForegroundProperty,"Ink");
        words.Children.Add(head);
        if (!String.IsNullOrEmpty(body)) {
            var more = Words(body,13,18,null,400,true); more.SetResourceReference(TextBlock.ForegroundProperty,"Muted"); more.Margin = new Thickness(0,2,0,0); more.TextTrimming = TextTrimming.WordEllipsis;
            more.MaxHeight = kind == "error" || kind == "update" ? 126 : 90;
            words.Children.Add(more);
        }
        if (content != null) { content.Margin = new Thickness(0,4,0,0); words.Children.Add(content); }
        var buttons = new[]{ primary, secondary }.Where(b => b != null).ToList();
        foreach (var b in buttons) { Small(b); b.MinHeight = 30; b.FontSize = 13; }
        bool beside = brief && buttons.Count == 1;
        if (buttons.Count > 0 && !beside) words.Children.Add(new Flow(buttons) { Margin = new Thickness(0,10,0,2) });
        Border holder = null;
        var end = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(beside ? 16 : 6,0,0,0) };
        if (beside) { buttons[0].Margin = new Thickness(0,0,2,0); end.Children.Add(buttons[0]); }
        var close = Btn("",delegate { Dismiss(holder); },"IconStyle",Icons.Of("x")); close.MinHeight = 30; close.MinWidth = 30;
        AutomationProperties.SetName(close,T("dismiss")); end.Children.Add(close);
        holder = Slip(kind == "error" ? "Danger" : kind == "update" ? "Accent" : kind == "success" ? "Ok" : "Teal",title,words,end);
        if (kind == "error") AutomationProperties.SetLiveSetting(holder,AutomationLiveSetting.Assertive);
        if (!sticky && !Motion.Still) {
            var timer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(kind == "error" ? 9 : 5) };
            timer.Tick += delegate { if (holder.IsMouseOver || holder.IsKeyboardFocusWithin) return; timer.Stop(); Dismiss(holder); };
            timer.Start();
        }
        return holder;
    }
    void Tell(string kind,string title,string body) {
        if (CliRun != null) Cli.Say("notice",new Dictionary<string,object> { {"kind",kind}, {"title",title}, {"message",body} },"notice: " + title + (String.IsNullOrEmpty(body) ? "" : ": " + body));
    }
    Border Slip(string tone,string name,FrameworkElement words,FrameworkElement end) {
        var row = new DockPanel();
        if (end != null) { DockPanel.SetDock(end,Dock.Right); row.Children.Add(end); }
        var mark = Theme.Dot(null); mark.SetResourceReference(Border.BackgroundProperty,tone); mark.VerticalAlignment = VerticalAlignment.Top; mark.Margin = new Thickness(0,11,11,0);
        DockPanel.SetDock(mark,Dock.Left); row.Children.Add(mark);
        row.Children.Add(words);
        var holder = new Border { Margin = new Thickness(0,0,0,8), HorizontalAlignment = HorizontalAlignment.Center, MaxWidth = 560,
            Child = Floating("toast",new Border { Padding = new Thickness(16,6,end == null ? 16 : 6,6), Child = row },32) };
        AutomationProperties.SetName(holder,name);
        AutomationProperties.SetLiveSetting(holder,AutomationLiveSetting.Polite);
        toastHost.Children.Add(holder);
        Motion.Come(holder,-10,Motion.Ms("toast"),0.2);
        return holder;
    }
    void Say(string text,string tone = "Ok",string label = null,Action act = null) {
        Border holder = null;
        var button = label == null ? null : Btn(label,delegate { Dismiss(holder); if (act != null) act(); },"Button");
        holder = Toast(text,null,tone == "Danger" ? "error" : tone == "Accent" ? "update" : tone == "Teal" ? "info" : "success",button);
    }
    void Dismiss(FrameworkElement toast) {
        Motion.To(toast,OpacityProperty,0,Motion.Ms("toastOut"));
        var timer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(Motion.Calm ? 0 : Motion.Ms("toastOut") + 10) };
        timer.Tick += delegate { timer.Stop(); var parent = toast.Parent as Panel; if (parent != null) parent.Children.Remove(toast); };
        timer.Start();
    }
    Border busySlip; TextBlock busyText; ScaleTransform busyFill;
    void SetBusy(bool on,string message) {
        layout.IsEnabled = !on;
        if (!on) {
            if (busySlip != null) toastHost.Children.Remove(busySlip);
            busySlip = null;
            if (drawOwed) Dispatcher.BeginInvoke(new Action(DrawOwed),DispatcherPriority.Background);
            return;
        }
        if (message == null) return;
        Tell("info",message,null);
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0,5,0,5), MinWidth = 280 };
        busyText = Words(message,14,20,P("Ink"),500,true);
        words.Children.Add(busyText);
        words.Children.Add(Progress(-1,out busyFill,3,new Thickness(0,8,0,2)));
        busySlip = Slip("Teal",message,words,null);
    }
}
}
