// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    List<ForeignSource> foreign;
    int foreignOurs = -1;
    bool foreignLooking, demoForeign;
    DateTime foreignAt;
    readonly HashSet<string> foreignClosed = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
    internal static readonly string[] ForeignShots = {"details-saves-foreign","details-foreign-ask","details-foreign-strip"};

    List<ForeignSource> ForeignOffered() {
        if (demo) return demoForeign ? DemoForeign() : new List<ForeignSource>();
        if (!ForeignSaves.Enabled || foreign == null) return new List<ForeignSource>();
        return foreign.Where(s => s.Fresh > 0).ToList();
    }
    List<ForeignSource> DemoForeign() {
        return new List<ForeignSource> { new ForeignSource { Name = "Portable 0.6.2", Data = @"C:\Users\Player\Desktop\portable-0.6.2\data",
            Install = @"C:\Users\Player\Desktop\portable-0.6.2", Slots = 4, Fresh = 4, Newest = Demo.Clock.AddDays(-3), Progress = 0.412, Settings = true } };
    }

    async void LookForForeign(bool force) {
        if (demo || CliRun != null || !ForeignSaves.Enabled || foreignLooking || (!force && foreign != null)) return;
        foreignLooking = true; foreignAt = DateTime.UtcNow;
        List<string> ours; string active; List<string> games;
        try {
            ours = ForeignSaves.Ours(prefs,home,history); active = prefs.ActiveData;
            games = prefs.library.Where(g => g != null && !String.IsNullOrEmpty(g.path)).Select(g => g.path).ToList();
        } catch (Exception e) { foreignLooking = false; if (e is OutOfMemoryException) throw; return; }
        List<ForeignSource> found = null; int mine = -1;
        try {
            found = await Task.Run(() => {
                var list = ForeignSaves.Find(ours,active,games);
                try { mine = SaveFiles.List(active).Count(s => !s.Damaged); }
                catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is Problem)) throw; }
                return list;
            });
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Saves: the look for other emulators' saves stopped: " + e.GetType().Name);
            found = new List<ForeignSource>();
        } finally { foreignLooking = false; }
        bool changed = !SameForeign(foreign,found) || (mine == 0) != (foreignOurs == 0);
        foreign = found; foreignOurs = mine;
        if (Diagnostics.Enabled && found.Count > 0)
            Diagnostics.LauncherLog(home,"Saves: other emulators' saves on this PC: " + String.Join("; ",found.Select(s =>
                Product.Shown(s.Data) + " (" + s.Slots + " saves, " + s.Fresh + " to bring)")));
        if (changed && page == "details" && (detailsTab == "saves" || detailsTab == "overview") && !working && !Locked) RenderPage(false);
    }
    void ForeignStale() {
        if (foreign != null && (DateTime.UtcNow - foreignAt).TotalMinutes >= 3) LookForForeign(true);
    }
    static bool SameForeign(List<ForeignSource> before,List<ForeignSource> after) {
        var a = (before ?? new List<ForeignSource>()).Where(s => s.Fresh > 0).ToList();
        var b = (after ?? new List<ForeignSource>()).Where(s => s.Fresh > 0).ToList();
        if (a.Count != b.Count) return false;
        for (int i = 0; i < a.Count; i++)
            if (!Files.Names.Equals(a[i].Data,b[i].Data) || a[i].Fresh != b[i].Fresh || a[i].Slots != b[i].Slots) return false;
        return true;
    }
    string ForeignDetail(ForeignSource s) {
        var parts = new List<string> { s.Slots == 1 ? T("foreignOne") : T("foreignMany",s.Slots) };
        if (s.Progress.HasValue) parts.Add(T("saveProgress",(s.Progress.Value * 100).ToString("0.0",locale.Culture)));
        if (s.Newest > DateTime.MinValue) parts.Add(s.Newest.ToLocalTime().ToString("g",locale.Culture));
        return String.Join("  ·  ",parts);
    }

    internal void ForeignCard(Panel column) {
        var offered = ForeignOffered();
        if (offered.Count == 0) return;
        var card = Card(column,T("foreignTitle"),null);
        foreach (var source in offered) {
            var s = source;
            var import = Btn(T("foreignImport"),delegate { ImportForeign(s); },"Button",Icons.Of("folder-input"));
            WhilePlaying(import);
            var where = Text(demo ? s.Install : Product.Shown(s.Install),13,P("Faint"));
            where.FontFamily = Mono; where.TextTrimming = TextTrimming.CharacterEllipsis; where.TextWrapping = TextWrapping.NoWrap; where.Margin = new Thickness(0,3,0,0);
            where.ToolTip = s.Install;
            Row(card,s.Name,ForeignDetail(s),import,where);
        }
    }

    internal FrameworkElement ForeignStrip() {
        var s = ForeignOffered().FirstOrDefault();
        if (s == null || (!demo && foreignOurs != 0) || foreignClosed.Contains(s.Data)) return null;
        string sentence = T("foreignFound",s.Name);
        var strip = new Border { CornerRadius = Theme.Round("notice"), Background = P("AmberSoft"), Padding = new Thickness(16,10,8,10), Margin = new Thickness(0,16,0,0) };
        var dock = new DockPanel();
        var buttons = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        var import = Btn(T("foreignImport"),delegate { ImportForeign(s); },"Button",Icons.Of("folder-input"));
        import.Margin = new Thickness(10,0,0,0); import.IsEnabled = !working;
        WhilePlaying(import);
        buttons.Children.Add(import);
        var hide = Btn("",delegate { foreignClosed.Add(s.Data); RenderPage(false); },"IconStyle",GlyphOf(0xE711));
        hide.ToolTip = T("close"); AutomationProperties.SetName(hide,T("close")); hide.Margin = new Thickness(4,0,0,0);
        buttons.Children.Add(hide);
        DockPanel.SetDock(buttons,Dock.Right); dock.Children.Add(buttons);
        var line = new DockPanel { VerticalAlignment = VerticalAlignment.Center };
        var mark = Glyph(Icons.Of("folder-input"),15,P("Amber")); mark.VerticalAlignment = VerticalAlignment.Top; mark.Margin = new Thickness(0,2,0,0);
        DockPanel.SetDock(mark,Dock.Left); line.Children.Add(mark);
        var words = new StackPanel { Margin = new Thickness(10,0,0,0) };
        var title = Text(sentence,14,P("Ink"),600); title.TextWrapping = TextWrapping.Wrap; words.Children.Add(title);
        var detail = Text(ForeignDetail(s),13,P("Muted")); detail.Margin = new Thickness(0,2,0,0); words.Children.Add(detail);
        line.Children.Add(words);
        dock.Children.Add(line);
        strip.Child = dock;
        AutomationProperties.SetName(strip,sentence + ". " + ForeignDetail(s));
        return strip;
    }

    void ImportForeign(ForeignSource s) {
        if (demo) return;
        if (SavesHeld()) throw new Problem("savesHeld");
        string data = prefs.ActiveData, from = s.Data;
        SavesStep(() => {
            var plan = SaveFiles.Plan(new[]{from},true,data);
            int newer;
            try { newer = ForeignSaves.KeepNewer(plan); } catch { plan.Discard(); throw; }
            return new KeyValuePair<SaveImport,int>(plan,newer);
        },result => {
            var pair = (KeyValuePair<SaveImport,int>)result;
            ConfirmForeign(s,pair.Key,pair.Value);
        });
    }
    void ConfirmForeign(ForeignSource s,SaveImport plan,int newer) {
        if (plan.Count == 0) { plan.Discard(); Toast(T("saveImportedSame"),null,"info"); LookForForeign(true); return; }
        int n = plan.Slots.Count;
        string done = n == 1 ? T("saveImportedOne",plan.Slots[0].Key.Label) : n > 1 ? T("saveImportedMany",n) : T("saveImportedData");
        string data = prefs.ActiveData;
        string body = T("foreignAskBody");
        if (newer > 0) body += "\n\n" + (newer == 1 ? T("foreignNewerOne") : T("foreignNewerMany",newer));
        Ask(T("foreignAsk",s.Name),body,T("foreignImport"),delegate {
            if (SavesHeld()) { plan.Discard(); throw new Problem("savesHeld"); }
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Saves: import from " + Product.Shown(s.Data) + " (" + plan.Slots.Count + " saves, " + plan.Storage.Count + " files; " + newer + " newer here kept)");
            Work(() => Task.Run(() => SaveFiles.Apply(plan,data,history,BuildId,prefs,EngineRuns)),T("busy"),plan.Discard,delegate { LookForForeign(true); },done);
        },false,plan.Discard,null,Icons.Of("folder-input"));
    }

    void ForeignShot(string shot) {
        if (!ForeignShots.Contains(shot)) return;
        if (shot == "details-foreign-ask") Ask(T("foreignAsk","Portable 0.6.2"),T("foreignAskBody") + "\n\n" + T("foreignNewerOne"),T("foreignImport"),delegate {},false,null,null,Icons.Of("folder-input"));
    }
    void ShotScrollTo(FrameworkElement target) {
        if (target == null) return;
        root.Measure(view); root.Arrange(new Rect(view)); root.UpdateLayout();
        ScrollViewer scroller = null;
        for (DependencyObject up = target; up != null && scroller == null; up = System.Windows.Media.VisualTreeHelper.GetParent(up)) scroller = up as ScrollViewer;
        if (scroller != null && scroller.Style != S("PageScroll"))
            for (DependencyObject up = System.Windows.Media.VisualTreeHelper.GetParent(scroller); up != null; up = System.Windows.Media.VisualTreeHelper.GetParent(up))
                if (up is ScrollViewer && ((ScrollViewer)up).Style == S("PageScroll")) { scroller = (ScrollViewer)up; break; }
        var content = scroller == null ? null : scroller.Content as System.Windows.Media.Visual;
        if (content == null || !target.IsDescendantOf(content)) return;
        scroller.ScrollToVerticalOffset(Math.Max(0,target.TransformToAncestor(content).Transform(new Point(0,0)).Y - 80));
        root.UpdateLayout();
    }
}
}
