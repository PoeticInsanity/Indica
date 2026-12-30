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
    bool foreignLooking, foreignEverywhere, foreignAgain, demoForeign;
    DateTime foreignAt;

    List<ForeignSource> ForeignOffered() {
        if (demo) return demoForeign ? DemoForeign() : new List<ForeignSource>();
        if (!ForeignSaves.Enabled || foreign == null) return new List<ForeignSource>();
        return foreign.Where(s => s.Offered).ToList();
    }
    List<ForeignSource> DemoForeign() {
        return new List<ForeignSource> { new ForeignSource { Name = "Portable 0.6.2", Data = @"C:\Profile\Player\Desktop\portable-0.6.2\data",
            Install = @"C:\Profile\Player\Desktop\portable-0.6.2", Slots = 4, Fresh = 4, Newest = Demo.Clock.AddDays(-3), Progress = 0.412, Settings = true } };
    }

    void ForeignAtStart() {
        // Option A: no automatic scan of other folders or products at start.
    }
    async void LookForForeign(bool everywhere) {
        if (demo || CliRun != null || !ForeignSaves.Enabled) return;
        if (foreignLooking) { foreignAgain |= everywhere && !foreignEverywhere; return; }
        foreignLooking = true; foreignEverywhere = everywhere; foreignAt = DateTime.UtcNow;
        List<string> ours, games, known; string active, played = current == null ? null : current.path;
        try {
            ours = ForeignSaves.Ours(prefs,home,history); active = prefs.ActiveData; known = ForeignSaves.Kept(PortableMode.Saves().Concat(prefs.foreignFolders ?? new List<string>()));
            games = prefs.library.Where(g => g != null && !String.IsNullOrEmpty(g.path)).Select(g => g.path).ToList();
        } catch (Exception e) { foreignLooking = false; if (e is OutOfMemoryException) throw; return; }
        List<ForeignSource> found = null; List<string> kept = null; int mine = -1;
        try {
            found = await Task.Run(() => {
                string game = TitleId(played ?? games.FirstOrDefault());
                var list = everywhere ? ForeignSaves.Find(ours,active,games,known,game) : ForeignSaves.Again(ours,active,known,game);
                kept = everywhere && games.Count > 0 ? ForeignSaves.Kept(list.Select(s => s.Data).Concat(known)) : null;
                try { mine = SaveFiles.List(active).Count(s => !s.Damaged); }
                catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is Problem)) throw; }
                return list;
            });
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Saves: the look for the saves of other programs stopped: " + e.GetType().Name);
            found = new List<ForeignSource>(); kept = null;
        } finally { foreignLooking = false; }
        if (kept != null && (prefs.foreignFolders == null || !prefs.foreignFolders.SequenceEqual(kept,Files.Names))) { prefs.foreignFolders = kept; Persist(); }
        bool changed = !SameForeign(foreign,found) || (mine == 0) != (foreignOurs == 0);
        foreign = found; foreignOurs = mine;
        if (Diagnostics.Enabled && found.Count > 0)
            Diagnostics.LauncherLog(home,"Saves: saves of other programs on this PC: " + String.Join("; ",found.Select(s =>
                Product.Shown(s.Data) + " (" + s.Slots + " saves, " + s.Fresh + " to bring)")));
        if (changed && page == "details" && (detailsTab == "saves" || detailsTab == "overview") && !working && !Locked) RenderPage(false);
        if (foreignAgain) { foreignAgain = false; LookForForeign(true); }
    }
    void ForeignStale() {
        // Option A: no automatic scan of other folders or products.
    }
    static bool SameForeign(List<ForeignSource> before,List<ForeignSource> after) {
        if (before == null || after == null || before.Count != after.Count) return false;
        for (int i = 0; i < before.Count; i++)
            if (!Files.Names.Equals(before[i].Data,after[i].Data) || before[i].Fresh != after[i].Fresh || before[i].Offered != after[i].Offered || before[i].Slots != after[i].Slots) return false;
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
        var s = ForeignOffered().FirstOrDefault(x => (demo || foreignOurs == 0 || x.Further) && !ForeignClosed(x));
        return s == null ? null : ForeignLine(s,delegate { CloseForeign(s); });
    }
    bool ForeignClosed(ForeignSource s) { return prefs.foreignClosed != null && prefs.foreignClosed.Contains(s.Data,Files.Names); }
    void CloseForeign(ForeignSource s) { (prefs.foreignClosed ?? (prefs.foreignClosed = new List<string>())).Add(s.Data); Persist(); RenderPage(false); }
    IEnumerable<FrameworkElement> ForeignLines() {
        return ForeignOffered().Where(s => s.Fresh > 0 || !ForeignClosed(s)).Select(s => ForeignLine(s,s.Fresh > 0 ? (Action)null : delegate { CloseForeign(s); }));
    }

    void ImportForeign(ForeignSource s) {
        if (demo) return;
        if (SavesHeld()) throw new Problem("savesHeld");
        string data = prefs.ActiveData, from = s.Data, game = current == null ? null : current.path;
        SavesStep(() => {
            return Weighed(SaveFiles.Plan(new[]{from},true,data,TitleId(game)),data);
        },result => ConfirmForeign(s,(SaveImport)result));
    }
    static SaveImport Weighed(SaveImport plan,string data) {
        try { return ForeignSaves.Weigh(plan,data); } catch { plan.Discard(); throw; }
    }
    string SideOf(SaveSlot slot) {
        return locale.Listed(slot.Progress.HasValue ? T("saveComplete",(slot.Progress.Value * 100).ToString("0.0",locale.Culture)) : slot.Label,Within(Dated(slot.Saved ?? slot.Time)));
    }
    void AskImport(string title,string body,string all,string from,SaveImport plan,Action go) {
        if (overlay == null) { plan.Discard(); return; }
        if (plan.NewerHere == 0) { Ask(title,body,all,go,false,plan.Discard); return; }
        string newer = plan.NewerHere == 1 ? T("foreignNewerOne") : T("foreignNewerMany",plan.NewerHere);
        if (plan.Foremost != null && plan.AtStake != null) newer += "\n" + T("foreignSides",SideOf(plan.AtStake),from,SideOf(plan.Foremost));
        var sheet = OpenSheet(title,newer + "\n\n" + body);
        sheet.Closed = plan.Discard;
        Func<string,Action,bool,Button> does = (label,act,first) => Btn(label,delegate { sheet.Closed = null; sheet.Close(); act(); },first ? "Primary" : "Button");
        var cancel = Btn(T("cancel"),sheet.Close,"Ghost");
        var every = does(all,go,plan.Further);
        if (plan.Slots.Count == plan.NewerHere) { sheet.Foot(cancel,every); if (!plan.Further) sheet.Enter = cancel; return; }
        var keep = does(T("foreignKeepNewer"),delegate { ForeignSaves.KeepNewer(plan); go(); },!plan.Further);
        if (plan.Further) sheet.Foot(cancel,keep,every); else sheet.Foot(cancel,every,keep);
    }
    SaveImport DemoPlan() {
        Func<string,double,double,SaveSlot> slot = (name,days,progress) => new SaveSlot { Name = name, Display = name, Time = Demo.Clock.AddDays(-days), Progress = progress };
        var plan = new SaveImport { NewerHere = 1, Foremost = slot("SLOT0000",3,0.412), AtStake = slot("SLOT0000",0,0.005) };
        foreach (string name in new[]{ "SLOT0000","SLOT0001" }) plan.Slots.Add(new KeyValuePair<SaveSlot,string>(slot(name,3,0.412),name));
        return plan;
    }
    void ConfirmForeign(ForeignSource s,SaveImport plan) {
        string left = LeftOut(plan);
        if (plan.Count == 0) { plan.Discard(); SayNothingNew(left); LookForForeign(true); return; }
        int planned = plan.Slots.Count;
        if (plan.NewerHere == 0) ForeignSaves.KeepNewer(plan);
        AskImport(T("foreignAsk",s.Name),T("foreignAskBody"),plan.NewerHere == 0 ? T("foreignImport") : T("foreignTakeAll"),s.Name,plan,delegate {
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Saves: import from " + Product.Shown(s.Data) + " (" + plan.Slots.Count + " saves, " + plan.Storage.Count + " files; " + plan.NewerHere + " newer here, "
                + (planned > plan.Slots.Count ? "kept" : "replaced") + ")");
            TakeSaves(plan,left,delegate { LookForForeign(true); });
        });
    }

    void ShotScrollTo(FrameworkElement target) {
        if (target == null) return;
        root.Measure(WindowSize); root.Arrange(new Rect(WindowSize)); root.UpdateLayout();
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
