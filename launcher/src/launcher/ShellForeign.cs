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
        List<string> ours; string active, played = current == null ? null : current.path; List<string> games;
        try {
            ours = ForeignSaves.Ours(prefs,home,history); active = prefs.ActiveData;
            games = prefs.library.Where(g => g != null && !String.IsNullOrEmpty(g.path)).Select(g => g.path).ToList();
        } catch (Exception e) { foreignLooking = false; if (e is OutOfMemoryException) throw; return; }
        List<ForeignSource> found = null; int mine = -1;
        try {
            found = await Task.Run(() => {
                var list = ForeignSaves.Find(ours,active,games,TitleId(played ?? games.FirstOrDefault()));
                try { mine = SaveFiles.List(active).Count(s => !s.Damaged); }
                catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is Problem)) throw; }
                return list;
            });
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Saves: the look for the saves of other programs stopped: " + e.GetType().Name);
            found = new List<ForeignSource>();
        } finally { foreignLooking = false; }
        bool changed = !SameForeign(foreign,found) || (mine == 0) != (foreignOurs == 0);
        foreign = found; foreignOurs = mine;
        if (Diagnostics.Enabled && found.Count > 0)
            Diagnostics.LauncherLog(home,"Saves: saves of other programs on this PC: " + String.Join("; ",found.Select(s =>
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
        if (s.Progress.HasValue) parts.Add(T("saveComplete",(s.Progress.Value * 100).ToString("0.0",locale.Culture)));
        if (s.Newest > DateTime.MinValue) parts.Add(Within(Dated(s.Newest)));
        return locale.Listed(parts.ToArray());
    }
    FrameworkElement ForeignLine(ForeignSource s,Action close) {
        var line = Warning(T("foreignFound",s.Name,ForeignDetail(s)),T("import"),delegate { ImportForeign(s); },close,"Info");
        line.ToolTip = demo ? s.Install : Product.Shown(s.Install);
        foreach (var import in LogicalAll<Button>(line).Where(b => AutomationProperties.GetName(b) == T("import"))) { import.IsEnabled = !working; WhilePlaying(import); }
        return line;
    }
    internal FrameworkElement ForeignStrip() {
        var s = ForeignOffered().FirstOrDefault();
        if (s == null || (!demo && foreignOurs != 0) || (prefs.foreignClosed != null && prefs.foreignClosed.Contains(s.Data,Files.Names))) return null;
        return ForeignLine(s,delegate { (prefs.foreignClosed ?? (prefs.foreignClosed = new List<string>())).Add(s.Data); Persist(); RenderPage(false); });
    }

    void ImportForeign(ForeignSource s) {
        if (demo) return;
        if (SavesHeld()) throw new Problem("savesHeld");
        string data = prefs.ActiveData, from = s.Data, game = current == null ? null : current.path;
        SavesStep(() => {
            var plan = SaveFiles.Plan(new[]{from},true,data,TitleId(game));
            int newer;
            try { newer = ForeignSaves.KeepNewer(plan); } catch { plan.Discard(); throw; }
            return new KeyValuePair<SaveImport,int>(plan,newer);
        },result => {
            var pair = (KeyValuePair<SaveImport,int>)result;
            ConfirmForeign(s,pair.Key,pair.Value);
        });
    }
    void ConfirmForeign(ForeignSource s,SaveImport plan,int newer) {
        string left = LeftOut(plan);
        if (plan.Count == 0) { plan.Discard(); SayNothingNew(left); LookForForeign(true); return; }
        int n = plan.Slots.Count;
        string done = n == 1 ? T("saveImportedOne",plan.Slots[0].Key.Label) : n > 1 ? T("saveImportedMany",n) : T("saveImportedData");
        string data = prefs.ActiveData;
        string body = T("foreignAskBody");
        if (newer > 0) body += "\n" + (newer == 1 ? T("foreignNewerOne") : T("foreignNewerMany",newer));
        Ask(T("foreignAsk",s.Name),body,T("foreignImport"),delegate {
            if (SavesHeld()) { plan.Discard(); throw new Problem("savesHeld"); }
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Saves: import from " + Product.Shown(s.Data) + " (" + plan.Slots.Count + " saves, " + plan.Storage.Count + " files; " + newer + " newer here kept)");
            Work(() => Task.Run(() => SaveFiles.Apply(plan,data,history,BuildId,prefs,EngineRuns)),T("busy"),plan.Discard,delegate { LookForForeign(true); },done,also: left);
        },false,plan.Discard);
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
