// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Automation.Provider;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Media;

namespace Coroq {
internal sealed class SegmentRow : Panel {
    internal bool Wraps = true;
    protected override Size MeasureOverride(Size available) {
        double wide = 0, high = 0, line = 0, tall = 0;
        foreach (UIElement child in InternalChildren) {
            child.Measure(new Size(Wraps ? available.Width : Double.PositiveInfinity,Double.PositiveInfinity));
            var size = child.DesiredSize;
            if (Wraps && line > 0 && line + size.Width > available.Width + 0.5) { wide = Math.Max(wide,line); high += tall; line = tall = 0; }
            line += size.Width; tall = Math.Max(tall,size.Height);
        }
        return new Size(Math.Max(wide,line),high + tall);
    }
    protected override Size ArrangeOverride(Size final) {
        int count = InternalChildren.Count;
        double top = 0;
        for (int from = 0; from < count; ) {
            int to = from;
            double line = 0, tall = 0, widest = 0;
            for (; to < count; to++) {
                var size = InternalChildren[to].DesiredSize;
                if (Wraps && to > from && line + size.Width > final.Width + 0.5) break;
                line += size.Width; tall = Math.Max(tall,size.Height); widest = Math.Max(widest,size.Width);
            }
            int n = to - from;
            bool even = widest * n <= final.Width + 0.5;
            double spare = Math.Max(0,(final.Width - line) / n), left = 0;
            for (int i = from; i < to; i++) {
                double width = even ? final.Width / n : InternalChildren[i].DesiredSize.Width + spare;
                InternalChildren[i].Arrange(new Rect(left,top,width,tall));
                left += width;
            }
            top += tall; from = to;
        }
        return final;
    }
}

internal static class WordFit {
    static readonly char[] Breaks = { ' ','\n','-','/','\u2011' }, Ends = { '.',',',';',':','!','?','(',')','\u00AB','\u00BB','\u201C','\u201D','\u201E','\u2026' };
    static double Wide(DependencyObject font,string text) {
        if (text.Length == 0) return 0;
        var face = new Typeface((FontFamily)font.GetValue(TextElement.FontFamilyProperty),(FontStyle)font.GetValue(TextElement.FontStyleProperty),
            (FontWeight)font.GetValue(TextElement.FontWeightProperty),(FontStretch)font.GetValue(TextElement.FontStretchProperty));
        return new FormattedText(text,CultureInfo.InvariantCulture,FlowDirection.LeftToRight,face,(double)font.GetValue(TextElement.FontSizeProperty),Brushes.Black,1.0).WidthIncludingTrailingWhitespace;
    }
    static bool Whole(string word) { word = word.Trim(Ends); return word.Length > 1 && word.All(c => Char.IsLetter(c) && c < 0x2E80); }
    internal static IEnumerable<KeyValuePair<string,double>> Cut(TextBlock text,double width,double spare = 1) {
        if (text.TextWrapping != TextWrapping.Wrap) yield break;
        var parts = LogicalTreeHelper.GetChildren(text).OfType<Run>().Select(r => new KeyValuePair<DependencyObject,string>(r,r.Text)).ToList();
        if (parts.Count == 0) parts.Add(new KeyValuePair<DependencyObject,string>(text,text.Text ?? ""));
        string word = ""; double wide = 0;
        for (int p = 0; p < parts.Count; p++) {
            string said = parts[p].Value;
            for (int from = 0; from <= said.Length; ) {
                int to = said.IndexOfAny(Breaks,from);
                string piece = said.Substring(from,(to < 0 ? said.Length : to) - from);
                word += piece; wide += Wide(parts[p].Key,piece);
                if (to < 0 && p < parts.Count - 1) break;
                if (wide > width + spare && Whole(word)) yield return new KeyValuePair<string,double>(word,wide);
                word = ""; wide = 0;
                if (to < 0) break;
                from = to + 1;
            }
        }
    }
}

internal sealed class RowGrid : Grid {
    internal const double Gap = 14, Below = 8, Least = 140, Cramped = 230;
    internal FrameworkElement Place, Mark;
    internal Panel Words;
    internal RowGrid() {
        ColumnDefinitions.Add(new ColumnDefinition());
        ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        RowDefinitions.Add(new RowDefinition());
        RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
    }
    internal bool Under { get { return Place != null && GetRow(Place) == 1; } }
    protected override Size MeasureOverride(Size available) {
        if (Place != null) Put(Tight(available.Width));
        return base.MeasureOverride(available);
    }
    bool Tight(double width) {
        var all = new Size(Double.PositiveInfinity,Double.PositiveInfinity);
        Place.Measure(all);
        if (Mark != null) { Mark.Measure(all); width = Math.Max(0,width - Mark.DesiredSize.Width); }
        double room = Math.Max(0,width - Gap - Place.DesiredSize.Width + Place.Margin.Left), edge = Words.Margin.Left + Words.Margin.Right;
        if (room - edge >= Cramped) return false;
        double gain = Tall(room) - Tall(width), cost = Below + Place.DesiredSize.Height - Place.Margin.Top;
        return gain > 1.2 * cost || room - edge < Least && (gain > 0.7 * cost || Splits(room - edge) && !Splits(width - edge));
    }
    bool Splits(double width) { return Words.Children.OfType<TextBlock>().Any(t => t.Visibility == Visibility.Visible && WordFit.Cut(t,width,-1).Any()); }
    double Tall(double width) {
        Words.Measure(new Size(width,Double.PositiveInfinity));
        return Words.DesiredSize.Height;
    }
    void Put(bool under) {
        SetRow(Place,under ? 1 : 0); SetColumn(Place,under ? 0 : 2); SetColumnSpan(Place,under ? 3 : 1);
        Place.Margin = under ? new Thickness(Words.Margin.Left,Below,0,0) : new Thickness(Gap,0,0,0);
        Place.HorizontalAlignment = under ? HorizontalAlignment.Left : HorizontalAlignment.Stretch;
    }
}

internal sealed class PickRow : Grid {
    internal Button Pick;
    internal FrameworkElement Words, Acts, Marks;
    static readonly Size All = new Size(Double.PositiveInfinity,Double.PositiveInfinity);
    protected override Size MeasureOverride(Size available) {
        if (Acts != null) {
            bool whole = Fits(Acts,available.Width);
            if (!whole) Fits(Marks,available.Width);
            Acts.Visibility = whole ? Visibility.Visible : Visibility.Collapsed; Marks.Visibility = whole ? Visibility.Collapsed : Visibility.Visible;
        }
        return base.MeasureOverride(available);
    }
    bool Fits(FrameworkElement acts,double width) {
        acts.Visibility = Visibility.Visible; acts.Measure(All);
        Words.Margin = new Thickness(0,Words.Margin.Top,acts.DesiredSize.Width - 36,Words.Margin.Bottom); Pick.Measure(All);
        return Pick.DesiredSize.Width <= width;
    }
}

internal sealed class StepControl : ContentControl {
    internal string[] Labels;
    internal int At;
    internal Action<int> Choose;
    internal StepControl() { Focusable = true; IsTabStop = true; HorizontalContentAlignment = HorizontalAlignment.Stretch; VerticalContentAlignment = VerticalAlignment.Stretch; }
    protected override AutomationPeer OnCreateAutomationPeer() { return new Peer(this); }
    sealed class Peer : FrameworkElementAutomationPeer, IValueProvider {
        readonly StepControl step;
        internal Peer(StepControl owner) : base(owner) { step = owner; }
        protected override AutomationControlType GetAutomationControlTypeCore() { return AutomationControlType.Spinner; }
        protected override string GetClassNameCore() { return "Stepper"; }
        public override object GetPattern(PatternInterface pattern) { return pattern == PatternInterface.Value ? this : base.GetPattern(pattern); }
        public bool IsReadOnly { get { return !step.IsEnabled; } }
        public string Value { get { return step.Labels[step.At]; } }
        public void SetValue(string value) {
            int at = Array.IndexOf(step.Labels,value);
            if (at >= 0 && step.IsEnabled) step.Choose(at);
        }
    }
}

internal sealed class PickButton : RadioButton {
    internal Action Again;
    internal void Press() { OnClick(); }
    protected override void OnClick() {
        bool picked = IsChecked == true;
        base.OnClick();
        if (picked && Again != null) Again();
    }
}

internal sealed class SwitchBox : CheckBox {
    internal bool FromUnset { get; private set; }
    protected override void OnToggle() {
        FromUnset = !IsChecked.HasValue;
        if (FromUnset) SetCurrentValue(IsCheckedProperty,true);
        else base.OnToggle();
    }
}

internal sealed class RowView {
    internal Border Host;
    internal TextBlock Label, Note;
    internal Action Picked;
    internal Action<bool> Paint;
    bool selected;
    internal bool Selected { get { return selected; } set { selected = value; Paint(value); } }
}

internal sealed class KitColumn {
    internal readonly string Title;
    internal readonly double Width;
    internal bool Figures, Sorts;
    internal KitColumn(string title,double width = 0) { Title = title; Width = width; }
}

internal sealed partial class Shell {
    const string FoldTag = "fold", BesideTag = "beside";
    const double ControlColumn = 232;

    RowView Entry(Panel list,string label,UIElement control = null,string note = null,UIElement mark = null) {
        bool inner = list.Tag as string == FoldTag;
        var row = new RowView();
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        var grid = new RowGrid { MinHeight = (inner ? 46 : Tokens.Number("control.row")) - 12, Words = words };
        row.Label = Words(label,14.5,20,P("Ink"),inner ? 400 : 500,true); words.Children.Add(row.Label);
        row.Note = Words(note ?? "",12.5,17,P("Faint"),400,true);
        row.Note.Visibility = String.IsNullOrEmpty(note) ? Visibility.Collapsed : Visibility.Visible;
        words.Children.Add(row.Note);
        grid.Children.Add(words);
        var flag = mark as FrameworkElement;
        if (flag != null) { flag.Margin = new Thickness(14,0,0,0); flag.VerticalAlignment = VerticalAlignment.Center; Grid.SetColumn(flag,1); grid.Children.Add(flag); grid.Mark = flag; }
        var held = control as FrameworkElement;
        if (held != null) {
            bool quiet = held is ToggleButton || held is Button || held is TextBlock || held.Tag as string == BesideTag;
            held.HorizontalAlignment = quiet ? HorizontalAlignment.Right : HorizontalAlignment.Stretch;
            held.VerticalAlignment = VerticalAlignment.Center;
            grid.Place = new Border { MinWidth = quiet ? 0 : ControlColumn, Child = held, Margin = new Thickness(RowGrid.Gap,0,0,0) };
            Grid.SetColumn(grid.Place,2); grid.Children.Add(grid.Place);
        }
        var bar = new Plate { Role = "bar", Width = 3, Height = 22, Fill = P("Accent"), HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Center,
            Margin = new Thickness(-16,0,0,0), Visibility = Visibility.Hidden, IsHitTestVisible = false };
        grid.Children.Add(bar);
        row.Host = new Border { CornerRadius = Theme.Round("row"), Padding = new Thickness(16,6,10,6), Background = Brushes.Transparent, Child = grid };
        row.Paint = on => {
            bar.Visibility = on ? Visibility.Visible : Visibility.Hidden;
            row.Host.Background = on ? P("RowOn") : row.Host.IsMouseOver ? P("RowHover") : Brushes.Transparent;
        };
        row.Host.MouseEnter += delegate { row.Paint(row.Selected); if (row.Picked != null) row.Picked(); };
        row.Host.MouseLeave += delegate { row.Paint(row.Selected); };
        row.Host.GotKeyboardFocus += delegate { if (row.Picked != null) row.Picked(); };
        list.Children.Add(row.Host);
        return row;
    }
    StackPanel Fold(Panel list,string title,bool open,Action<bool> toggled,string note = null) {
        var body = new StackPanel { Tag = FoldTag, Margin = new Thickness(16,0,6,6), Visibility = open ? Visibility.Visible : Visibility.Collapsed };
        var arrow = Icons.Draw("chevron-right",20,P("Muted"));
        var turn = new RotateTransform(open ? 90 : 0);
        arrow.RenderTransformOrigin = new Point(0.5,0.5); arrow.RenderTransform = turn; arrow.Margin = new Thickness(0,0,10,0);
        var row = new DockPanel { MinHeight = Tokens.Number("control.row"), Margin = new Thickness(12,0,16,0) };
        DockPanel.SetDock(arrow,Dock.Left); row.Children.Add(arrow);
        if (!String.IsNullOrEmpty(note)) {
            var more = Words(note,12.5,17,P("Faint")); more.Margin = new Thickness(14,0,0,0);
            DockPanel.SetDock(more,Dock.Right); row.Children.Add(more);
        }
        row.Children.Add(Words(title,14.5,20,P("Ink"),600));
        var head = new ToggleButton { Style = S("Fold"), Content = row, IsChecked = open };
        AutomationProperties.SetName(head,title);
        var frame = new Border { CornerRadius = Theme.Round("row"), Margin = new Thickness(0,4,0,4) };
        Action paint = delegate { frame.Background = body.Visibility == Visibility.Visible ? P("Pane") : Brushes.Transparent; };
        paint();
        var stack = new StackPanel(); stack.Children.Add(head); stack.Children.Add(body);
        frame.Child = stack;
        bool aimed = false;
        head.PreviewMouseLeftButtonDown += delegate { aimed = true; };
        head.Click += delegate {
            bool on = head.IsChecked == true;
            body.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
            Motion.To(turn,RotateTransform.AngleProperty,on ? 90 : 0,Motion.Ms("arrow"));
            if (on) Motion.Come(body,-8,Motion.Ms("fold"),0.3);
            paint();
            if (toggled != null) Guard(delegate { toggled(on); });
            if (on && !aimed) ShowInside(frame);
            aimed = false;
        };
        list.Children.Add(frame);
        return body;
    }
    Button Picker(string name,string line,Action act,double height = 54) {
        var row = new DockPanel();
        var arrow = Icons.Draw("chevron-down",18,P("Muted")); arrow.Margin = new Thickness(14,0,0,0);
        DockPanel.SetDock(arrow,Dock.Right); row.Children.Add(arrow);
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0,8,0,8) };
        words.Children.Add(Words(name,14.5,19,P("Ink"),600));
        if (!String.IsNullOrEmpty(line)) words.Children.Add(Words(line,12.5,16,P("Faint"),400,true));
        row.Children.Add(words);
        var button = new Button { Style = S("FieldButton"), Content = row, MinHeight = height, HorizontalAlignment = HorizontalAlignment.Stretch };
        AutomationProperties.SetName(button,String.IsNullOrEmpty(line) ? name : name + ", " + line);
        button.Click += delegate { Guard(act); };
        return button;
    }
    FrameworkElement Stepper(string name,string[] labels,int selected,Action<int> changed,bool levels = true,bool enabled = true,bool zero = true,string[] off = null,int[] lit = null,int[] around = null) {
        var step = new StepControl { Labels = labels, At = Math.Max(0,Math.Min(labels.Length - 1,selected)), IsEnabled = enabled, FocusVisualStyle = S("RingSquare"), MinWidth = ControlColumn, MinHeight = 38 };
        var row = new Grid { Background = Brushes.Transparent };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(30) });
        row.ColumnDefinitions.Add(new ColumnDefinition());
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(30) });
        var middle = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        var value = Words(labels[step.At],14,20,P("Ink")); value.TextAlignment = TextAlignment.Center; middle.Children.Add(value);
        Border[] bars = null;
        bool shown = levels && labels.Length > 1 && labels.Length <= 9;
        if (shown) {
            var strip = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Center, Margin = new Thickness(0,4,0,0) };
            bars = new Border[lit != null ? lit.Max() : zero ? labels.Length - 1 : labels.Length];
            for (int i = 0; i < bars.Length; i++) {
                bars[i] = new Border { Width = 14, Height = 3, CornerRadius = Theme.RoundFit("bar",14,3), Margin = new Thickness(i == 0 ? 0 : 4,0,0,0) };
                strip.Children.Add(bars[i]);
            }
            middle.Children.Add(strip);
        }
        Grid.SetColumn(middle,1); row.Children.Add(middle);
        Button less = null, more = null;
        Func<int,int,int> next = (from,by) => { int to = around == null || from != 0 ? from + by : by < 0 ? around[0] : around[1] + 1; while (to >= 0 && to < labels.Length && WhyNot(off,to) != null) to += by; return to >= 0 && to < labels.Length ? to : from; };
        Action show = delegate {
            value.Text = labels[step.At];
            for (int i = 0; bars != null && i < bars.Length; i++) bars[i].Background = i < (lit != null ? lit[step.At] : zero ? step.At : step.At + 1) ? P("Accent") : P("EdgeStrong");
            less.IsEnabled = next(step.At,-1) != step.At; more.IsEnabled = next(step.At,1) != step.At;
            string reason = WhyNot(off,step.At) ?? (step.At > 0 ? WhyNot(off,step.At - 1) : null) ?? (step.At < labels.Length - 1 ? WhyNot(off,step.At + 1) : null);
            step.ToolTip = reason; AutomationProperties.SetHelpText(step,reason ?? "");
            AutomationProperties.SetName(step,name + ", " + labels[step.At]);
        };
        step.Choose = to => {
            to = Math.Max(0,Math.Min(labels.Length - 1,to));
            if (to == step.At || WhyNot(off,to) != null) return;
            step.At = to; show();
            Guard(delegate { changed(to); });
        };
        Func<string,int,Button> arrow = (icon,by) => {
            var b = new Button { Style = S("ArrowStyle"), Content = null, Focusable = false };
            var mark = Icons.Draw(icon,16,null); Icons.Follow(mark,b,Control.ForegroundProperty); b.Content = mark;
            b.Click += delegate { step.Choose(next(step.At,by)); };
            row.Children.Add(b);
            return b;
        };
        less = arrow("chevron-left",-1); more = arrow("chevron-right",1); Grid.SetColumn(more,2);
        step.PreviewKeyDown += (s,e) => {
            int to = e.Key == Key.Left || e.Key == Key.Subtract || e.Key == Key.OemMinus ? next(step.At,-1) : e.Key == Key.Right || e.Key == Key.Add || e.Key == Key.OemPlus ? next(step.At,1)
                : e.Key == Key.Home ? next(-1,1) : e.Key == Key.End ? next(labels.Length,-1) : -2;
            if (to == -2 || (Keyboard.Modifiers & (ModifierKeys.Control | ModifierKeys.Alt)) != 0) return;
            step.Choose(to); e.Handled = true;
        };
        step.Content = row;
        if (!enabled) row.Opacity = 0.45;
        show();
        return step;
    }
    static string WhyNot(string[] off,int at) { return off == null || at < 0 || at >= off.Length || String.IsNullOrEmpty(off[at]) ? null : off[at]; }
    ComboBox Dropdown(string name,string[] labels,int selected,Action<int> changed,double width = 232,bool enabled = true,string[] off = null,string[] beside = null) {
        var box = new ComboBox { MinWidth = width, IsEnabled = enabled, HorizontalAlignment = HorizontalAlignment.Left };
        for (int i = 0; i < labels.Length; i++) {
            var item = new ComboBoxItem { Content = labels[i] };
            string more = WhyNot(beside,i), reason = i == selected ? null : WhyNot(off,i);
            if (more != null) { Kit.SetBeside(item,more); AutomationProperties.SetName(item,labels[i] + ", " + more); }
            if (reason != null) { item.IsEnabled = false; TextSearch.SetText(item,"\uE000"); Kit.SetReason(item,reason); AutomationProperties.SetHelpText(item,reason); }
            box.Items.Add(item);
        }
        box.SelectedIndex = selected;
        AutomationProperties.SetName(box,name);
        box.SelectionChanged += delegate { int at = box.SelectedIndex; if (at >= 0) Guard(delegate { changed(at); }); };
        box.PreviewMouseWheel += (s,e) => {
            var above = Above(box) as UIElement;
            if (box.IsDropDownOpen || above == null) return;
            e.Handled = true;
            above.RaiseEvent(new MouseWheelEventArgs(e.MouseDevice,e.Timestamp,e.Delta) { RoutedEvent = UIElement.MouseWheelEvent });
        };
        box.PreviewTextInput += (s,e) => {
            if (box.IsDropDownOpen) return;
            e.Handled = true;
            string typed = e.Text;
            if (String.IsNullOrEmpty(typed) || !Begins(box,typed)) return;
            box.IsDropDownOpen = true;
            Dispatcher.BeginInvoke(new Action(delegate {
                if (box.IsDropDownOpen) TextCompositionManager.StartComposition(new TextComposition(InputManager.Current,box,typed));
            }),System.Windows.Threading.DispatcherPriority.Input);
        };
        return box;
    }
    static bool Begins(ComboBox box,string typed) {
        return box.Items.Cast<ComboBoxItem>().Any(i => i.IsEnabled && ((string)i.Content).StartsWith(typed,StringComparison.CurrentCultureIgnoreCase));
    }
    void Unavailable(FrameworkElement choice,string[] off,int at) { string reason = WhyNot(off,at); if (reason != null) Unavailable(choice,reason); }
    FrameworkElement Slider(string name,string[] labels,int selected,Action<int> changed,bool enabled = true,string[] off = null) {
        var row = new DockPanel { MinWidth = ControlColumn, IsEnabled = enabled };
        var value = new TextBlock { FontFamily = Mono, FontSize = 13, Foreground = P("Ink"), MinWidth = 52, Margin = new Thickness(0,0,14,0), VerticalAlignment = VerticalAlignment.Center, TextAlignment = TextAlignment.Right };
        DockPanel.SetDock(value,Dock.Left); row.Children.Add(value);
        var track = new System.Windows.Controls.Slider { Style = VolumeStyle(), Minimum = 0, Maximum = labels.Length - 1, SmallChange = 1, LargeChange = Math.Max(1,labels.Length / 10), TickFrequency = 1,
            IsSnapToTickEnabled = true, IsMoveToPointEnabled = true, Value = Math.Max(0,Math.Min(labels.Length - 1,selected)), VerticalAlignment = VerticalAlignment.Center };
        int at = (int)Math.Round(track.Value);
        Action show = delegate { value.Text = labels[at]; AutomationProperties.SetName(track,name); AutomationProperties.SetItemStatus(track,labels[at]); };
        show();
        track.ValueChanged += delegate {
            int to = (int)Math.Round(track.Value);
            if (to == at) return;
            if (WhyNot(off,to) != null) {
                int by = to > at ? 1 : -1, free = to;
                while (free != at && WhyNot(off,free) != null) free -= by;
                track.Value = free;
                return;
            }
            at = to; show();
            Guard(delegate { changed(to); });
        };
        row.Children.Add(track);
        return row;
    }
    void SlideKnob(CheckBox check) {
        var knob = check.Template == null ? null : check.Template.FindName("Knob",check) as FrameworkElement;
        if (knob == null) return;
        double way = Tokens.Number("shape.switch.width") - Tokens.Number("shape.switch.knob") - 8;
        var pressed = check as SwitchBox;
        if (pressed != null && pressed.FromUnset) way /= 2;
        var shift = new TranslateTransform(check.IsChecked == true ? -way : way,0);
        knob.RenderTransform = shift;
        Motion.To(shift,TranslateTransform.XProperty,0,Motion.Ms("knob"));
    }

    KitTable Table(params KitColumn[] columns) { return new KitTable(this,columns); }

    internal sealed class KitRow {
        internal Button Host;
        internal CheckBox Box;
        internal object Tag;
        internal Func<MenuEntry[]> Menu;
        Action act;
        bool dim;
        internal Style Resting, Pressable;
        internal Action Act { get { return act; } set { act = value; Host.Cursor = value == null ? Cursors.Arrow : Cursors.Hand; if (Resting != null) { Host.Focusable = value != null; Host.Style = value == null ? Resting : Pressable; } } }
        internal bool Dim {
            get { return dim; }
            set {
                dim = value; var line = (FrameworkElement)Host.Content;
                if (value) line.SetResourceReference(UIElement.OpacityProperty,"Dim"); else line.ClearValue(UIElement.OpacityProperty);
            }
        }
        internal bool Ticked { get { return Box != null && Box.IsChecked == true; } set { if (Box != null) Box.IsChecked = value; } }
    }

    internal sealed class KitTable {
        const double TickWidth = 34, MoreWidth = 38, Pad = 12;
        readonly Shell shell;
        readonly KitColumn[] columns;
        readonly StackPanel view = new StackPanel(), rows = new StackPanel();
        readonly List<FrameworkElement> arrows = new List<FrameworkElement>();
        internal readonly List<KitRow> Rows = new List<KitRow>();
        internal bool Ticks, Menus;
        internal Action<int,bool> Sorted;
        internal Action<KitRow> Toggled;
        int sortedBy = -1;
        bool sortedUp, headed;

        internal KitTable(Shell owner,KitColumn[] list) {
            shell = owner; columns = list;
            KeyboardNavigation.SetDirectionalNavigation(rows,KeyboardNavigationMode.Contained);
            view.Children.Add(rows);
        }
        internal FrameworkElement View { get { Head(); return view; } }

        Grid Line(double height) {
            var line = new Grid { MinHeight = height, Margin = new Thickness(Pad,0,Pad,0) };
            if (Ticks) line.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(TickWidth) });
            foreach (var c in columns) line.ColumnDefinitions.Add(new ColumnDefinition { Width = c.Width > 0 ? new GridLength(c.Width) : new GridLength(1,GridUnitType.Star), MinWidth = c.Width > 0 ? 0 : 120 });
            if (Menus) line.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(MoreWidth) });
            return line;
        }
        int First { get { return Ticks ? 1 : 0; } }
        void Head() {
            if (headed) return;
            headed = true;
            var line = Line(32);
            for (int i = 0; i < columns.Length; i++) {
                int at = i;
                var c = columns[i];
                var title = shell.Words(c.Title ?? "",12.5,17,shell.P("Faint"),500);
                var arrow = Icons.Draw("chevron-down",12,shell.P("Muted")); arrow.Margin = new Thickness(4,0,0,0); arrow.Visibility = Visibility.Collapsed;
                arrow.RenderTransformOrigin = new Point(0.5,0.5);
                arrows.Add(arrow);
                var words = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = c.Figures ? HorizontalAlignment.Right : HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Center };
                words.Children.Add(title); words.Children.Add(arrow);
                FrameworkElement cell = words;
                if (c.Sorts) {
                    var press = new Button { Style = shell.S("Plain"), Content = words, HorizontalAlignment = words.HorizontalAlignment, VerticalAlignment = VerticalAlignment.Center };
                    AutomationProperties.SetName(press,c.Title);
                    press.MouseEnter += delegate { title.Foreground = shell.P("Ink"); };
                    press.MouseLeave += delegate { title.Foreground = shell.P("Faint"); };
                    press.Click += delegate { shell.Guard(delegate { bool up = sortedBy == at && !sortedUp; SortedBy(at,up); if (Sorted != null) Sorted(at,up); }); };
                    cell = press;
                }
                cell.Margin = new Thickness(i == 0 ? 0 : 12,0,0,0);
                Grid.SetColumn(cell,First + i); line.Children.Add(cell);
            }
            view.Children.Insert(0,line);
            SortedBy(sortedBy,sortedUp);
        }
        internal void SortedBy(int column,bool up) {
            sortedBy = column; sortedUp = up;
            for (int i = 0; i < arrows.Count; i++) {
                arrows[i].Visibility = i == column ? Visibility.Visible : Visibility.Collapsed;
                arrows[i].RenderTransform = new RotateTransform(up ? 180 : 0);
            }
        }
        internal KitRow Add(params object[] cells) {
            Head();
            var row = new KitRow();
            var line = Line(36);
            var said = new List<string>();
            if (Ticks) {
                row.Box = new CheckBox { Style = shell.S("Check"), HorizontalAlignment = HorizontalAlignment.Left };
                row.Box.Click += delegate { if (Toggled != null) shell.Guard(delegate { Toggled(row); }); };
                line.Children.Add(row.Box);
            }
            for (int i = 0; i < columns.Length && i < cells.Length; i++) {
                var c = columns[i];
                var cell = cells[i] as FrameworkElement;
                if (cell == null) {
                    string s = Convert.ToString(cells[i],shell.locale.Culture) ?? "";
                    if (s.Length > 0) said.Add(s);
                    var t = shell.Words(s,c.Figures ? 13 : 13.5,18,shell.P(i == 0 || c.Figures ? "Ink" : "Muted"));
                    if (c.Figures) { t.FontFamily = shell.Mono; t.TextAlignment = TextAlignment.Right; }
                    cell = t;
                }
                cell.VerticalAlignment = VerticalAlignment.Center;
                if (c.Figures) cell.HorizontalAlignment = HorizontalAlignment.Right;
                var text = cell as TextBlock;
                double over = text != null && text.TextWrapping == TextWrapping.Wrap ? 4 : 0;
                cell.Margin = new Thickness(i == 0 ? 0 : 12,over,0,over);
                Grid.SetColumn(cell,First + i); line.Children.Add(cell);
            }
            row.Host = new Button { Style = shell.S("TableRow"), Content = line, HorizontalContentAlignment = HorizontalAlignment.Stretch, Cursor = Cursors.Arrow };
            AutomationProperties.SetName(row.Host,String.Join(", ",said));
            if (row.Box != null) AutomationProperties.SetName(row.Box,String.Join(", ",said));
            Action<FrameworkElement> open = anchor => { var entries = row.Menu == null ? null : row.Menu(); if (entries != null && entries.Length > 0) shell.OpenMenu(anchor,true,entries); };
            if (Menus) {
                var more = shell.MoreButton(28); more.HorizontalAlignment = HorizontalAlignment.Right;
                more.Click += delegate { shell.Guard(delegate { open(more); }); };
                Grid.SetColumn(more,First + columns.Length); line.Children.Add(more);
            }
            row.Host.Click += delegate { if (row.Act != null) shell.Guard(row.Act); };
            row.Host.MouseRightButtonUp += (s,e) => { if (row.Menu == null) return; shell.Guard(delegate { open(row.Host); }); e.Handled = true; };
            row.Host.PreviewKeyDown += (s,e) => {
                bool menu = e.Key == Key.Apps || e.SystemKey == Key.F10 && (Keyboard.Modifiers & ModifierKeys.Shift) != 0;
                if (menu && row.Menu != null) { shell.Guard(delegate { open(row.Host); }); e.Handled = true; }
                else if (e.Key == Key.Space && row.Box != null && row.Host.IsKeyboardFocused) { row.Box.IsChecked = row.Box.IsChecked != true; if (Toggled != null) shell.Guard(delegate { Toggled(row); }); e.Handled = true; }
            };
            Rows.Add(row); rows.Children.Add(row.Host);
            return row;
        }
        internal KitRow Group(string title,UIElement end = null) {
            Head();
            var line = new DockPanel { MinHeight = 34, Margin = new Thickness(Pad,0,Pad,0) };
            if (end != null) { DockPanel.SetDock(end,Dock.Right); line.Children.Add(end); }
            var name = shell.Words(title,13,18,shell.P("Ink"),600); Kit.TipWhenCut(name); line.Children.Add(name);
            var band = new KitRow { Resting = shell.S("Plain"), Pressable = shell.S("TableRow") };
            band.Host = new Button { Content = line, HorizontalContentAlignment = HorizontalAlignment.Stretch };
            AutomationProperties.SetName(band.Host,title);
            band.Host.Click += delegate { if (band.Act != null) shell.Guard(band.Act); };
            band.Act = null;
            rows.Children.Add(new Border { Background = shell.P("Work"), CornerRadius = Theme.Round("control"), Child = band.Host, Margin = new Thickness(0,rows.Children.Count == 0 ? 0 : 6,0,2) });
            return band;
        }
        internal void Clear() { Rows.Clear(); rows.Children.Clear(); }
    }

    Button MoreButton(double size,string style = "IconStyle",string ink = "Muted") {
        var dots = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
        for (int i = 0; i < 3; i++) { var dot = Theme.Dot(P(ink),3); dot.Margin = new Thickness(i == 0 ? 0 : 3,0,0,0); dots.Children.Add(dot); }
        var more = new Button { Style = S(style), Content = dots, MinHeight = size, MinWidth = size, Padding = new Thickness(0), ToolTip = T("more") };
        AutomationProperties.SetName(more,T("more"));
        return more;
    }
}
}
