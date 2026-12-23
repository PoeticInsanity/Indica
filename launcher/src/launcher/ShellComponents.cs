// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    async void ComponentRows(Panel panel) {
        if (!demo && !ComponentFiles.Enabled) return;
        var host = new StackPanel { MinHeight = Tokens.Number("control.row") };
        panel.Children.Add(host);
        string engine = Engine.Folder;
        var searched = searchRows;
        List<ComponentFiles.Found> found;
        try { found = demo ? demoComponents ?? ComponentFiles.Samples() : Motion.Still ? ComponentFiles.Read(engine) : await Task.Run(() => ComponentFiles.Read(engine)); }
        catch (Exception ex) { if (ex is OutOfMemoryException) throw; PlainLine(host,locale.Error(ex)); return; }
        var registered = searchRows; searchRows = searched;
        try { ComponentLines(host,found,searched != null); } finally { searchRows = registered; }
        if (searched != null && searchGroups != null && searchGroups.Any(g => g.Rows == searched)) ApplySettingsSearch();
    }
    void ComponentLines(Panel host,List<ComponentFiles.Found> found,bool searching) {
        var broken = found.Where(ComponentFiles.Broken).ToList();
        var rows = new StackPanel();
        host.Children.Add(rows);
        if (broken.Count > 0) {
            var repair = RowButton(T("repair"),RepairEngine);
            WhilePlaying(repair);
            SettingLine(rows,T("componentsBroken"),repair,Listed(broken.Select(f => f.Label)));
        }
        var list = new StackPanel { Margin = new Thickness(0,4,0,6) };
        var face = new Border { CornerRadius = Theme.Round("row"), Background = P("Pane"), Child = list };
        var show = Small(Unfolder(face,"componentsList",T("components"),"Ghost",broken.Count > 0 || searching));
        SettingLine(rows,T("components"),show,broken.Count > 0 ? null : found.Count > 2 && found[0].Version != null ? T("componentsLine",found[0].Version,found.Count - 1) : T("componentsVerified"));
        host.Children.Add(face);
        foreach (var f in found) {
            string state = f.State == "changed" ? T("componentsChanged") : f.State == "missing" ? T("componentsMissing") : null;
            FactLine(list,f.Label,f.Version == null ? state : state == null ? f.Version : locale.Listed(f.Version,state.Substring(0,1).ToLower(locale.Culture) + state.Substring(1)));
        }
    }
    Button Unfolder(FrameworkElement part,string more,string subject,string style,bool open,Action<bool> toggled = null) {
        var button = BtnAfter(T(more),null,style,Icons.Of("chevron-down"));
        var parts = (Panel)button.Content;
        var caption = (TextBlock)parts.Children[0]; var arrow = (FrameworkElement)parts.Children[1];
        var turn = new RotateTransform(open ? 180 : 0);
        arrow.Margin = new Thickness(6,0,-2,0); arrow.RenderTransformOrigin = new Point(0.5,0.5); arrow.RenderTransform = turn;
        Action<bool> set = on => {
            part.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
            caption.Text = T(on ? "listHide" : more);
            AutomationProperties.SetName(button,caption.Text + ", " + subject);
        };
        set(open);
        button.Click += delegate {
            bool on = part.Visibility != Visibility.Visible;
            if (toggled != null) toggled(on);
            set(on);
            Motion.To(turn,RotateTransform.AngleProperty,on ? 180 : 0,Motion.Ms("arrow"));
            if (on) Motion.Come(part,-8,Motion.Ms("fold"),0.3);
        };
        return button;
    }
    internal List<ComponentFiles.Found> demoComponents;
}
}
