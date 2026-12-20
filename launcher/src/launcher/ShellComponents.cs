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
    FrameworkElement componentsCard;
    internal const string ComponentsShot = "settings-diagnostics-components";
    void ComponentsShotTaken(string shot) { if (shot == ComponentsShot) ShotScrollTo(componentsCard); }
    async void ComponentsCard(Panel panel) {
        if (!demo && !ComponentFiles.Enabled) return;
        var card = Card(panel,T("components"),null);
        componentsCard = card;
        var host = new StackPanel();
        host.Children.Add(new Border { CornerRadius = Theme.Round("bar"), Width = 160, Height = 14, Background = Motion.Shimmer(pal), HorizontalAlignment = HorizontalAlignment.Left, Margin = new Thickness(0,8,0,12) });
        card.Children.Add(host);
        string engine = Engine.Folder;
        List<ComponentFiles.Found> found;
        try { found = demo ? ComponentFiles.Samples() : await Task.Run(() => ComponentFiles.Read(engine)); }
        catch (Exception ex) { if (ex is OutOfMemoryException) throw; host.Children.Clear(); host.Children.Add(Text(locale.Error(ex),13,P("Danger"))); return; }
        host.Children.Clear();
        foreach (var f in found) {
            var version = Text(f.Version ?? "—",13,P(f.State == "missing" ? "Faint" : "Ink"),500);
            version.FontFamily = Mono;
            string state = f.State == "verified" ? T("componentsVerified") : f.State == "changed" ? T("componentsChanged") : f.State == "missing" ? T("componentsMissing") : null;
            Row(host,f.Label,state,version);
        }
        if (found.Any(f => f.State == "changed" || (f.State == "missing" && !ComponentFiles.Parts.First(p => p.Label == f.Label).Optional))) {
            var actions = Actions(host,4);
            var repair = Add(actions,Btn(T("repair"),delegate { if (!demo) RepairEngine(); },"Button",GlyphOf(0xE90F)));
            WhilePlaying(repair);
        }
    }
}
}
