// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    async void ComponentRows(Panel panel) {
        if (!demo && !ComponentFiles.Enabled) return;
        var host = new StackPanel { Margin = new Thickness(0,8,0,0) };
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
        if (broken.Count > 0) {
            var repair = RowButton(T("repair"),RepairEngine);
            WhilePlaying(repair);
            SettingLine(host,T("componentsBroken"),repair,Listed(broken.Select(f => f.Label)));
        }
        var list = Fold(host,T("components"),broken.Count > 0 || searching,null,broken.Count == 0 ? T("componentsVerified") : null);
        foreach (var f in found) {
            string state = f.State == "changed" ? T("componentsChanged") : f.State == "missing" ? T("componentsMissing") : null;
            FactLine(list,f.Label,f.Version == null ? state : state == null ? f.Version : f.Version + ", " + state.Substring(0,1).ToLower(locale.Culture) + state.Substring(1));
        }
    }
    internal List<ComponentFiles.Found> demoComponents;
}
}
