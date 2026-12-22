// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;

namespace Coroq {
internal sealed partial class Shell {
    ListBox startPointsList;
    TextBlock startPointsEmpty;
    StartPointChannel.Catalog startCatalog;

    void StartPointsPane(Panel parent) {
        var create = PaneLink(T("createNew"),delegate { NewStartPoint(null); },null);
        AutomationProperties.SetName(create,T("startSaveTitle"));
        WhilePlaying(create);
        var body = Pane(parent,T("startPoints"),create);
        startPointsList = SaveList(T("startPoints"),SelectionMode.Single);
        startPointsList.KeyDown += (s,e) => { if (e.Key == Key.Delete) { e.Handled = true; Guard(delegate { RemoveStartPoint(SelectedStartPoint()); }); } };
        startPointsEmpty = Quiet(T("startEmpty"));
        body.Children.Add(startPointsList); body.Children.Add(startPointsEmpty);
        FillStartPoints();
    }
    List<StartPoint> StartPointsShown() {
        if (demo) return demoSavesEmpty ? new List<StartPoint>() : DemoStartPoints();
        if (startCatalog == null) startCatalog = StartPointChannel.Cached(home,Preview);
        bool title = current != null && Benchmark.Supports(current);
        var list = StartPoints.List(home,Benchmark.BundledSave,startCatalog,locale.Code).Where(x => title || x.Origin == StartPoints.OriginOwn).ToList();
        foreach (var x in list.Where(x => x.Origin == StartPoints.OriginBenchmark)) { x.Name = T("startBenchName"); x.Situation = T("startBenchSituation"); }
        return list;
    }
    void FillStartPoints() {
        if (startPointsList == null) return;
        var before = SelectedStartPoint();
        List<StartPoint> points;
        try { points = StartPointsShown(); }
        catch (Exception e) { if (!(e is System.IO.IOException || e is UnauthorizedAccessException || e is Problem)) throw; points = new List<StartPoint>(); }
        startPointsList.Items.Clear();
        foreach (var point in points) {
            var p = point;
            var own = StartProfile(point);
            bool inUse = own != null && own.id == ProfileInUseId;
            var item = SaveRow(point.Name ?? point.Id,point.Situation,null,point,own == null && point.Origin != StartPoints.OriginOwn ? null : (Func<MenuEntry[]>)(() => StartPointMenu(p)),
                T("startOpen"),inUse ? null : (Action)delegate { OpenStartPoint(p,false); },inUse ? T("profileInUse") : null,"Faint",true);
            startPointsList.Items.Add(item);
            if (before != null && before.Id == point.Id) item.IsSelected = true;
        }
        startPointsList.Visibility = points.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        startPointsEmpty.Visibility = points.Count > 0 ? Visibility.Collapsed : Visibility.Visible;
    }
    MenuEntry[] StartPointMenu(StartPoint point) {
        var own = StartProfile(point);
        bool inUse = own != null && own.id == ProfileInUseId;
        return new[]{
            inUse ? null : new MenuEntry("play",T("startOpen"),delegate { OpenStartPoint(point,false); }) { Off = BusyNow },
            own == null ? null : new MenuEntry("rotate-ccw",T("startAgain"),delegate { OpenStartPoint(point,true); }) { Off = BusyNow },
            point.Origin != StartPoints.OriginOwn ? null : new MenuEntry("trash",T("startRemove"),delegate { RemoveStartPoint(point); }) { Danger = true } };
    }
    StartPoint SelectedStartPoint() {
        var item = startPointsList == null ? null : startPointsList.SelectedItem as ListBoxItem;
        return item == null ? null : item.Tag as StartPoint;
    }
    PlayerProfile StartProfile(StartPoint point) {
        return point == null ? null : demo ? DemoProfiles().FirstOrDefault(x => x.point == point.Id) : StartPoints.ProfileFor(prefs,point.Id);
    }

    void OpenStartPoint(StartPoint point,bool again) {
        var own = StartProfile(point);
        if (again && own == null) return;
        if (SavesHeld()) throw new Problem("savesHeld");
        string leaving = ProfileName(demo ? null : PlayerProfiles.InUse(prefs));
        string body = again ? T("startAgainBody",own.name) : own != null ? T("startBackBody",leaving) : T("startOpenBody");
        Ask(T(again ? "startAgainAsk" : "startOpenAsk",point.Name),body,T(again ? "startAgainDo" : "startOpenDo"),delegate {
            if (demo) return;
            if (SavesHeld()) throw new Problem("savesHeld");
            Work(() => QueueSettings(() => StartPoints.Open(point,again,prefs,home,BuildId,EngineRuns,DateTime.UtcNow,x => StartPointChannel.Fetch(home,x.Remote))),
                T("busy"),null,null,T("startOpened",point.Name));
        });
    }

    void NewStartPoint(SaveSlot from) {
        var saves = SaveSlots().Where(s => demo ? StorySave(s) : StartPoints.Starts(s)).ToList();
        if (saves.Count == 0) throw new Problem("startNoSaves");
        int at = from == null ? 0 : Math.Max(0,saves.FindIndex(s => SlotKey(s) == SlotKey(from)));
        var sheet = OpenSheet(T("startSaveTitle"),T("startSaveBody"));
        var name = SheetField(sheet.Body,T("startName"),Presets.MostName,saves[at].Label);
        name.SelectAll();
        var over = Words(T("startSaveWhich"),13,18,P("Muted")); over.Margin = new Thickness(0,16,0,6); sheet.Body.Children.Add(over);
        var which = Dropdown(T("startSaveWhich"),saves.Select(s => locale.Listed(s.Label,Within(SaveDetail(s)))).ToArray(),at,i => {
            if (name.Text.Trim() == saves[at].Label) name.Text = saves[i].Label;
            at = i;
        });
        which.HorizontalAlignment = HorizontalAlignment.Stretch; sheet.Body.Children.Add(which);
        var situation = SheetField(sheet.Body,T("startSituation"),StartPoints.MostSituation,null);
        var keep = Btn(T("startSaveDo"),delegate {
            string chosen = Presets.Clean(name.Text), words = situation.Text, only = saves[at].Folder, data = prefs.ActiveData;
            if (chosen == null) throw new Problem("startNameEmpty");
            if (SavesHeld()) throw new Problem("savesHeld");
            sheet.Close();
            if (!demo) Work(() => Task.Run(delegate { StartPoints.SaveOwn(home,data,BuildId,chosen,words,DateTime.UtcNow,only); }),T("busy"),null,null,T("startSaved",chosen));
        },"Primary");
        sheet.Foot(Btn(T("cancel"),sheet.Close,"Ghost"),keep);
    }
    void RemoveStartPoint(StartPoint point) {
        if (point == null || point.Origin != StartPoints.OriginOwn) return;
        Ask(T("startRemoveAsk",point.Name),T("startRemoveBody"),T("startRemoveDo"),delegate {
            if (demo) return;
            StartPoints.RemoveOwn(home,point);
            FillStartPoints();
        },true);
    }

    List<StartPoint> DemoStartPoints() {
        return new List<StartPoint> {
            new StartPoint { Id = StartPoints.OriginBenchmark, Origin = StartPoints.OriginBenchmark, Name = T("startBenchName"), Situation = T("startBenchSituation") },
            new StartPoint { Id = "team-harbor-night", Origin = StartPoints.OriginTeam,
                Name = StartPointChannel.Localized(new Dictionary<string,string> { {"en","Harbor at night"} },locale.Code),
                Situation = StartPointChannel.Localized(DemoHarborSituation,locale.Code) },
            new StartPoint { Id = "own-5e2a7c90d1f3", Origin = StartPoints.OriginOwn, Name = "Lighthouse climb", Situation = "Halfway up, rain starting", Added = Demo.Clock.AddDays(-1) } };
    }
    internal static readonly Dictionary<string,string> DemoHarborSituation = new Dictionary<string,string> {
        {"en","Docks district, 22:00, the last ferry about to leave"},
        {"fr","Quartier des docks, 22 h, le dernier ferry sur le départ"},
        {"es","Barrio de los muelles, 22:00, el último ferri a punto de zarpar"},
        {"de","Hafenviertel, 22:00 Uhr, die letzte Fähre legt gleich ab"},
        {"it","Quartiere del porto, ore 22:00, l’ultimo traghetto sta per partire"},
        {"zh-CN","港区，22:00，末班渡轮即将启航"},
        {"pl","Dzielnica portowa, 22:00, za chwilę odpływa ostatni prom"},
        {"pt-BR","Bairro das docas, 22h, a última balsa prestes a partir"},
        {"ru","Район доков, 22:00, последний паром вот-вот отойдёт"} };
}
}
