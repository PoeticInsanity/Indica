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
using System.Windows.Media;
using System.Windows.Threading;
using Microsoft.Win32;

namespace Coroq {
internal sealed partial class Shell {
    Plate dropZone;
    Border dropLayer;
    Sheet addSheet;
    StackPanel addSaid;
    bool dropping;

    bool Adding { get { return addSheet != null && addSheet.Open && overlay != null && overlay.IsAncestorOf(addSheet.Body); } }
    bool TakesDrops { get { return !working && (pageHeld == 0 || Adding); } }

    FrameworkElement DropZone(double height,params Button[] buttons) {
        var zone = new Grid { MinHeight = height };
        dropZone = new Plate { Role = "pane", Dashes = new DoubleCollection { 6, 5 } };
        LightZone(false);
        zone.Children.Add(dropZone);
        var middle = new StackPanel { HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(20,18,20,18) };
        var words = Words(T("dropZone"),14,20,P("Muted"),500,true); words.TextAlignment = TextAlignment.Center; words.HorizontalAlignment = HorizontalAlignment.Center;
        middle.Children.Add(words);
        if (buttons.Length > 0) {
            var row = new WrapPanel { HorizontalAlignment = HorizontalAlignment.Center, Margin = new Thickness(0,14,0,-4) };
            foreach (var b in buttons) { b.Margin = new Thickness(4,0,4,4); row.Children.Add(b); }
            middle.Children.Add(row);
        }
        zone.Children.Add(middle);
        return zone;
    }
    void LightZone(bool on) {
        dropZone.Fill = P(on ? "Work" : "Pane"); dropZone.Stroke = P(on ? "AccentLine" : "EdgeStrong"); dropZone.StrokeThickness = on ? 2 : 1;
    }
    void DropOverlay(bool show) {
        dropping = show;
        if (overlay == null) return;
        if (!show) { Dispatcher.BeginInvoke(new Action(delegate { if (!dropping) DropOver(); }),DispatcherPriority.Input); return; }
        if (dropLayer != null && overlay.Children.Contains(dropLayer)) return;
        if (dropZone != null && root.IsAncestorOf(dropZone)) { LightZone(true); return; }
        bool mods = DropKind == "mods";
        var words = new StackPanel { HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(40) };
        var title = Headline(T(mods ? "modsDropTitle" : "dropTitle"),PageTitleSize,32,P("Ink"),true); title.TextAlignment = TextAlignment.Center;
        var line = Words(T(mods ? "modsDropHint" : "dropHint"),14,21,P("Muted"),400,true); line.TextAlignment = TextAlignment.Center; line.Margin = new Thickness(0,8,0,0);
        words.Children.Add(title); words.Children.Add(line);
        var scene = Seam.Cut(new Grid { Background = Palette.Solid(pal["Page"],Materials.Opaque ? 1 : 0.96), Margin = new Thickness(RailWidth,TopBarHeight,0,0), IsHitTestVisible = false });
        scene.Children.Add(new Plate { Role = "pane", Stroke = P("Accent"), StrokeThickness = 2, Margin = new Thickness(8) });
        scene.Children.Add(words);
        dropLayer = new Border { Child = scene, IsHitTestVisible = false };
        overlay.Children.Add(dropLayer);
        Motion.Enter(dropLayer,0,0,Motion.Ms("drop"));
    }
    void DropOver() {
        if (dropLayer != null) overlay.Children.Remove(dropLayer);
        dropLayer = null;
        if (dropZone != null) LightZone(false);
    }

    void AddGamesDialog() {
        if (RefusedWhilePlaying() || working || Adding) return;
        if (page == "setup") { SetupPickFolder(); return; }
        addSheet = OpenSheet(T("addGames"));
        var zone = DropZone(140); zone.Margin = new Thickness(0,20,0,0); addSheet.Body.Children.Add(zone);
        addSaid = new StackPanel(); addSheet.Body.Children.Add(addSaid);
        var exe = PaneLink(T("chooseExe"),delegate { AddGames(AskExe(null)); },null);
        exe.HorizontalAlignment = HorizontalAlignment.Left; exe.Margin = new Thickness(-8,10,0,0); addSheet.Body.Children.Add(exe);
        addSheet.Foot(Btn(T("cancel"),addSheet.Close,"Ghost"),Btn(T("findGames"),FindGames,"Button"),Btn(T("chooseFolder"),PickGameFolder,"Primary"));
    }
    void PickGameFolder() { if (!RefusedWhilePlaying() && !working) AddGames(AskFolder()); }
    string[] AskFolder() {
        if (demo) return null;
        string folder = FolderPicker.Show(this,T("chooseFolder"),PickerStart());
        if (folder == null) return null;
        try { Installation.Select(folder); }
        catch (Problem p) { if (p.Message == "ambiguous") return AskExe(p.Args.Length > 0 && p.Args[0] is string ? (string)p.Args[0] : folder); }
        return new[]{folder};
    }
    string[] AskExe(string start) {
        if (demo) return null;
        var d = new OpenFileDialog { Filter = T("execFilter") + " (*.exe)|*.exe", CheckFileExists = true, Title = T(start == null ? "chooseExe" : "ambiguous"), Multiselect = true };
        if (start == null) start = PickerStart();
        if (start != null && Directory.Exists(start)) d.InitialDirectory = start;
        return d.ShowDialog(this) == true ? d.FileNames : null;
    }
    FrameworkElement AddNote(string text,string path,string tone) {
        var row = new DockPanel { Margin = new Thickness(0,16,0,0) };
        var mark = Icons.Draw(tone == "Danger" ? "circle-exclamation-point" : "info",16,P(tone)); mark.VerticalAlignment = VerticalAlignment.Top; mark.Margin = new Thickness(0,2,10,0);
        DockPanel.SetDock(mark,Dock.Left); row.Children.Add(mark);
        var words = new StackPanel();
        words.Children.Add(Words(text,14,20,P("Ink"),400,true));
        if (path != null) { var where = Words(Product.Shown(path),12.5,18,P("Muted"),400,true); where.FontFamily = Mono; where.Margin = new Thickness(0,4,0,0); words.Children.Add(where); }
        row.Children.Add(words);
        AutomationProperties.SetLiveSetting(row,AutomationLiveSetting.Polite);
        AutomationProperties.SetName(row,text);
        return row;
    }

    GameEntry AddGame(string path) {
        var game = Installation.Select(path); GameFolder.Apart(game.Root,prefs);
        var existing = Library.Find(prefs,game.Image);
        if (GameFolder.Enabled) existing = TakeStale(game,existing);
        if (existing != null) return existing;
        if (prefs.library.Count >= Library.Limit) throw new Problem("libraryFull");
        var entry = new GameEntry { path = game.Image, added = DateTime.UtcNow.Ticks, preload = prefs.preload, console = prefs.console,
            fullWanted = CompleteChosen };
        try { entry.title = GamePackage.Read(game.Root).Title; } catch (Problem) {}
        prefs.library.Add(entry);
        gamesTaken++;
        return entry;
    }
    GameEntry TakeGames(IEnumerable<string> paths,out int added,List<KeyValuePair<string,string>> refused) {
        GameEntry taken = null;
        int before = prefs.library.Count;
        gamesTaken = 0; libraryTidied = false;
        foreach (string path in paths) {
            try { taken = AddGame(path) ?? taken; }
            catch (Exception e) { if (e is OutOfMemoryException) throw; refused.Add(new KeyValuePair<string,string>(path,locale.Error(e))); }
        }
        taken = prefs.library.Skip(before).FirstOrDefault() ?? taken;
        added = GameFolder.Enabled ? gamesTaken : prefs.library.Count - before;
        if (taken != null || libraryTidied) Persist();
        return taken;
    }
    void AddGames(IEnumerable<string> paths) {
        if (paths == null) return;
        int added;
        var refused = new List<KeyValuePair<string,string>>();
        var g = TakeGames(paths,out added,refused);
        if (g == null && Adding) {
            addSaid.Children.Clear();
            foreach (var r in refused.Take(3)) addSaid.Children.Add(AddNote(r.Value,r.Key,"Danger"));
            return;
        }
        if (g != null) {
            if (Adding) addSheet.Close();
            query = "";
            if (added < 2) { current = g; detailsTab = "overview"; page = "details"; } else page = "library";
            Draw();
            if (page == "details") GameTourWhenReady();
            if (added > 1) Say(T("added",added)); else if (added == 0) Say(T("alreadyAdded"),"Teal");
        }
        if (refused.Count == 1) Toast(T("notAdded"),refused[0].Value,"error");
        else if (refused.Count > 1) Toast(T("notAdded"),String.Join("\n",refused.Take(3).Select(r => Path.GetFileName(r.Key.TrimEnd('\\')) + "\n" + r.Value)),"error");
    }
    async void FindGames() {
        if (demo || RefusedWhilePlaying() || working) return;
        var sheet = Adding ? addSheet : null;
        var known = prefs.library.Select(g => g.path).ToList();
        List<string> found = null;
        working = true; SetBusy(true,T("findGamesBusy"));
        if (sheet != null) { addSaid.Children.Clear(); sheet.Body.IsEnabled = sheet.Actions.IsEnabled = false; }
        try {
            found = await Task.Run(() => GameSearch.Find().Where(folder => {
                try {
                    var game = Installation.Select(folder);
                    return !known.Any(k => Files.Names.Equals(k,game.Image));
                } catch (Exception e) { if (e is Problem || e is IOException || e is UnauthorizedAccessException || GameFolder.Expected(e)) return false; throw; }
            }).ToList());
        } finally {
            working = false; SetBusy(false,null);
            if (sheet != null) sheet.Body.IsEnabled = sheet.Actions.IsEnabled = true;
        }
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Library: game search found " + found.Count + " new game folder(s)");
        if (sheet != null && !sheet.Open) return;
        if (found.Count > 0) { if (page == "setup") SetupTake(found); else AddGames(found); return; }
        string none = T("findGamesNone") + "\n" + T("findGamesNoneHint");
        if (sheet != null) addSaid.Children.Add(AddNote(none,null,"Teal"));
        else if (page == "setup") { setupError = none; setupPicked = null; RenderPage(false); }
        else Toast(T("findGamesNone"),T("findGamesNoneHint"),"info");
    }

    FrameworkElement EmptyLibrary() {
        var page = new Grid { MinHeight = PageHeight };
        if (!Materials.Contrast) page.Children.Add(FaintMark(view.Height));
        var notice = new StackPanel();
        AddPageFileNotice(notice);
        page.Children.Add(new ContentColumn { Child = notice, VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(0,PageTop + 12,0,0) });
        var column = new StackPanel { HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Center, MaxWidth = 560, Margin = new Thickness(ContentColumn.Side,0,ContentColumn.Side,0) };
        column.Children.Add(Headline(T("emptyTitle"),34,40,P("Ink"),true));
        foreach (string key in new[]{"emptyPick","emptyRead","emptyShaders"}) {
            var line = Words(T(key),15,22,P("Muted"),400,true); line.Margin = new Thickness(0,key == "emptyPick" ? 14 : 4,0,0); column.Children.Add(line);
        }
        var actions = new WrapPanel { Margin = new Thickness(0,28,0,0) };
        actions.Children.Add(Btn(T("addGames"),AddGamesDialog,"Primary"));
        var steps = Btn(T("setupAgain"),OpenSetup,"Ghost"); steps.Margin = new Thickness(8,0,0,0); actions.Children.Add(steps);
        column.Children.Add(actions);
        page.Children.Add(column);
        var scroll = PageScroller(new ScrollViewer { Style = S("PageScroll"), Content = page, VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Focusable = false, PanningMode = PanningMode.VerticalOnly });
        KeepScroll(scroll,"library");
        return scroll;
    }
}
}
