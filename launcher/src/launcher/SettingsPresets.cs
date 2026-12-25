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

namespace Coroq {
internal sealed partial class Shell {
    const double PresetListWidth = 440, PresetPickerHeight = 58;

    string PresetHelp(PresetState state,GraphicsSettings g) {
        string help = state.Custom ? M("preset.custom.help") : state.Preset.Help == null ? null : M(state.Preset.Help);
        string warning = state.Custom ? null : PresetDisplayWarning(state.Preset,g);
        return warning == null ? help : (String.IsNullOrEmpty(help) ? warning : help + "\n" + warning);
    }
    SettingRow PresetRow(RowsNow n) {
        var state = PresetStateOf(n.G);
        string name = state.Custom ? M("preset.custom") : PresetTitle(state.Preset), line = state.Custom ? ChangedWords(state) : PresetSubline(state.Preset,n.G,PcFor(n.G));
        var row = Line(n,MenuMap.Preset,M("preset.name"),PresetHelp(state,n.G),null).Else(name);
        row.Draws(name + "\n" + line + (PresetUndoOffered(n.Game) ? "\nundo" : ""),() => {
            Button open = null;
            open = Picker(name,null,delegate { OpenPresets(open,n.Game); },38);
            open.IsEnabled = row.Free;
            AutomationProperties.SetName(open,row.Label + ", " + name);
            return open;
        });
        return row;
    }
    RowView PresetView(SettingRow now) {
        var game = pane.Game;
        var g = pane.Now.G;
        var state = PresetStateOf(g);
        string note = state.Custom ? null : PresetNote(state.Preset,PcFor(g));
        Button open = null;
        open = Picker(now.Other,state.Custom ? ChangedWords(state) : PresetSubline(state.Preset,g,PcFor(g)),delegate { OpenPresets(open,game); },PresetPickerHeight);
        open.IsEnabled = now.Free;
        AutomationProperties.SetName(open,now.Label + ", " + AutomationProperties.GetName(open));
        var words = ((DockPanel)open.Content).Children.OfType<StackPanel>().First();
        if (note != null) ((TextBlock)words.Children[0]).Inlines.Add(new Run("  " + note) { FontSize = 12.5, FontWeight = FontWeights.Normal, Foreground = P("Faint") });
        var row = new PickRow { Pick = open, Words = words };
        row.Children.Add(open);
        Func<StackPanel> strip = () => {
            var s = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0,0,50,0) };
            TextElement.SetFontFamily(s,FontFamily);
            return s;
        };
        StackPanel acts = strip(), marks = strip();
        Action<string,Action,string,string> act = (label,run,style,icon) => {
            Button button = RowButton(label,run,style), mark = RowButton("",run,style,icon);
            mark.MinWidth = mark.MinHeight; mark.Padding = new Thickness(0); mark.ToolTip = label; AutomationProperties.SetName(mark,label);
            button.Margin = mark.Margin = new Thickness(acts.Children.Count == 0 ? 0 : 8,0,0,0);
            acts.Children.Add(button); marks.Children.Add(mark);
        };
        if (now.Free && PresetUndoOffered(game)) act(M("preset.undo"),delegate { UndoPreset(game); },"Ghost","undo-2");
        if (now.Free && state.Custom) {
            act(M("preset.revert"),delegate { RevertPreset(game); },"Ghost","undo-2");
            act(M("preset.save"),delegate { AskPresetName(game); },"Button","save");
        }
        if (acts.Children.Count > 0) { row.Acts = acts; row.Marks = marks; row.Children.Add(acts); row.Children.Add(marks); }
        var view = new RowView { Host = new Border { CornerRadius = Theme.Round("field"), Margin = new Thickness(0,2,0,10), Child = row }, Paint = on => { } };
        view.Host.MouseEnter += delegate { if (view.Picked != null) view.Picked(); };
        view.Host.GotKeyboardFocus += delegate { if (view.Picked != null) view.Picked(); };
        return view;
    }

    void OpenPresets(FrameworkElement anchor,GameEntry game) {
        var g = GraphicsFor(game);
        var pc = PcFor(g);
        var presets = PresetsFor(pc);
        var state = GraphicsPresets.State(g,presets,pc);
        var list = new StackPanel();
        Popover pop = null;
        Action<Action> after = act => { pop.Close(); act(); };
        bool own = false;
        foreach (var p in GraphicsPresets.WithCustom(g,presets,pc)) {
            if ((p.Own || p.Id == GraphicsPresets.Custom) && !own) { own = true; list.Children.Add(PopoverRule()); }
            list.Children.Add(PresetItem(p,g,pc,!state.Custom && state.Preset.Is(p),game,after));
        }
        list.Children.Add(PopoverRule());
        if (!g.ReadOnly) {
            list.Children.Add(PopoverLink(T("presetSaveAs"),"save",delegate { after(delegate { AskPresetName(game); }); }));
            list.Children.Add(PopoverLink(T("presetImport"),"import",delegate { after(delegate { ImportPreset(game); }); }));
        }
        KeyboardNavigation.SetDirectionalNavigation(list,KeyboardNavigationMode.Cycle);
        AutomationProperties.SetName(list,M("preset.name"));
        pop = OpenPopover(anchor,list,PresetListWidth);
    }
    Border PopoverRule() { return new Border { Height = 1, Background = P("Edge"), Margin = new Thickness(10,6,10,6) }; }
    Button PopoverLink(string label,string icon,Action act) {
        var row = new DockPanel();
        var mark = Icons.Draw(icon,16,P("Muted")); mark.Margin = new Thickness(1,0,13,0); mark.VerticalAlignment = VerticalAlignment.Center;
        DockPanel.SetDock(mark,Dock.Left); row.Children.Add(mark);
        row.Children.Add(Words(label,14,19,P("Ink"),500));
        var link = new Button { Style = S("SheetItem"), Content = row, HorizontalContentAlignment = HorizontalAlignment.Stretch, MinHeight = 38 };
        AutomationProperties.SetName(link,label);
        link.Click += delegate { Guard(act); };
        return link;
    }
    FrameworkElement PresetItem(GraphicsPreset p,GraphicsSettings g,PresetPc pc,bool on,GameEntry game,Action<Action> after) {
        string name = PresetTitle(p), note = PresetNote(p,pc), line = PresetLineOf(p,g,pc), hardware = PresetHardware(p), warning = PresetDisplayWarning(p,g);
        var row = new DockPanel();
        if (p.Own) {
            var tools = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(4,0,2,0) };
            Action<string,string,Action> tool = (icon,label,act) => {
                var b = Btn("",delegate { after(act); },"IconStyle",Icons.Of(icon)); b.MinWidth = 30; b.MinHeight = 30;
                b.ToolTip = label; AutomationProperties.SetName(b,label + ", " + name);
                tools.Children.Add(b);
            };
            tool("pencil",T("presetRename"),delegate { AskPresetRename(p); });
            tool("upload",T("presetExport"),delegate { ExportPreset(p); });
            tool("trash",T("presetDelete"),delegate { DeletePreset(p); });
            DockPanel.SetDock(tools,Dock.Right); row.Children.Add(tools);
        }
        var face = new Grid();
        face.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(30) }); face.ColumnDefinitions.Add(new ColumnDefinition());
        if (on) { var check = Icons.Draw("check",18,P("AccentLine")); check.HorizontalAlignment = HorizontalAlignment.Left; check.VerticalAlignment = VerticalAlignment.Center; face.Children.Add(check); }
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        var title = Words(name,14,19,P("Ink"),500);
        if (note != null) title.Inlines.Add(new Run("  " + note) { FontSize = 12.5, FontWeight = FontWeights.Normal, Foreground = P("Faint") });
        words.Children.Add(title);
        if (!String.IsNullOrEmpty(line)) words.Children.Add(Words(line,12.5,16,P("Faint")));
        if (hardware != null) words.Children.Add(Words(T("presetHardware",hardware),12,16,P("Faint")));
        if (!String.IsNullOrEmpty(warning)) words.Children.Add(Words(warning,12,16,P("Amber"),400,true));
        Grid.SetColumn(words,1); face.Children.Add(words);
        var pick = new Button { Style = S("SheetItem"), Content = face, HorizontalContentAlignment = HorizontalAlignment.Stretch, MinHeight = 48, IsEnabled = !g.ReadOnly };
        AutomationProperties.SetName(pick,String.Join(", ",new[]{name,note,line,hardware == null ? null : T("presetHardware",hardware),warning}.Where(x => !String.IsNullOrEmpty(x))));
        if (on) AutomationProperties.SetItemStatus(pick,T("presetInUse"));
        pick.Click += delegate { Guard(delegate { after(delegate { PickPreset(game,p); }); }); };
        row.Children.Add(pick);
        return row;
    }

    void AskName(string title,string message,string kept,string confirm,Action<string> yes) {
        var sheet = OpenSheet(title,message);
        var name = new TextBox { Style = S("FieldStyle"), Tag = T("presetName"), MaxLength = Presets.MostName, MinHeight = 36, Margin = new Thickness(0,18,0,0), Text = kept ?? "" };
        AutomationProperties.SetName(name,T("presetName"));
        sheet.Body.Children.Add(name);
        var ok = Btn(confirm,delegate { string typed = name.Text; sheet.Close(); yes(typed); },"Primary");
        Action look = delegate { ok.IsEnabled = Presets.Clean(name.Text) != null; };
        name.TextChanged += delegate { look(); };
        sheet.Foot(Btn(T("cancel"),delegate { sheet.Close(); },"Ghost"),ok);
        look();
        name.GotKeyboardFocus += delegate { name.SelectAll(); };
    }
    void AskPresetName(GameEntry game) {
        var g = GraphicsFor(game);
        var state = PresetStateOf(g);
        AskName(T("presetSaveAs").TrimEnd('\u2026','.'),T("presetKeeps"),state.Preset.Own ? state.Preset.Name : PresetSuggestion(g,PresetFiles()),M("preset.save"),name => SavePreset(game,name));
    }
    void AskPresetRename(GraphicsPreset p) { AskName(T("presetRenameDo"),null,p.Name,T("presetRenameDo"),name => RenamePreset(p,name)); }
}
}
