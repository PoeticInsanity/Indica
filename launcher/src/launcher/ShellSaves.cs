// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using Microsoft.Win32;
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;

namespace Coroq {
internal sealed class ActItem : ListBoxItem {
    internal Action Act;
    internal Func<MenuEntry[]> Menu;
}

internal sealed class ActLine : Panel {
    const double Gap = 14;
    readonly UIElement words, still, act;
    bool open;
    internal ActLine(UIElement words,UIElement still,UIElement act) {
        this.words = words; this.still = still; this.act = act;
        foreach (var part in new[]{ words, still, act }) if (part != null) Children.Add(part);
        Open(false);
    }
    internal void Open(bool on) {
        open = on && act != null;
        if (act != null) act.Visibility = open ? Visibility.Visible : Visibility.Hidden;
        if (still != null) still.Visibility = open ? Visibility.Hidden : Visibility.Visible;
        InvalidateMeasure();
    }
    double Left(double width,bool acting) {
        var side = acting ? act : still;
        return Math.Max(0,width - (side == null ? 0 : side.DesiredSize.Width + Gap));
    }
    protected override Size MeasureOverride(Size available) {
        if (still != null) still.Measure(available);
        if (act != null) act.Measure(available);
        words.Measure(new Size(Left(available.Width,false),available.Height));
        double tall = words.DesiredSize.Height, wide = words.DesiredSize.Width;
        if (open) words.Measure(new Size(Left(available.Width,true),tall));
        return new Size(Double.IsInfinity(available.Width) ? wide : available.Width,tall);
    }
    protected override Size ArrangeOverride(Size final) {
        words.Arrange(new Rect(0,0,Left(final.Width,open),final.Height));
        foreach (var side in new[]{ still, act }) if (side != null)
            side.Arrange(new Rect(Math.Max(0,final.Width - side.DesiredSize.Width),0,Math.Min(final.Width,side.DesiredSize.Width),final.Height));
        return final;
    }
}

internal sealed partial class Shell {
    ListBox saveFilesList, historyList;
    TextBlock saveFilesEmpty, historyEmpty;
    StackPanel saveFilesElsewhere;
    FileSystemWatcher savesWatch, historyWatch, shotsWatch, keptShotsWatch;
    DispatcherTimer savesCalm;
    DateTime savesStirred;
    bool savesDirty, historyDirty, shotsDirty;
    HashSet<string> historyPins = new HashSet<string>();
    const int CalmMs = 600, FirstMs = 3000, CopiesShown = 4;

    bool SavesHeld() { return !demo && (playing || warmGame != null || EngineRuns()); }
    static bool EngineRuns() { return EngineRunningProbe != null ? EngineRunningProbe() : Product.Engines() != EngineState.None; }

    FrameworkElement SavesTab(GameEntry g) {
        var body = new StackPanel();
        foreach (var line in ForeignLines()) body.Children.Add(line);
        ForeignStale();
        bool kept = demo || Product.Enabled("COROQ_SAVE_HISTORY");
        if (kept) { var row = Panes(body); SaveFilesPane(row); CopiesPane(row); }
        if (demo || (kept && Product.Enabled("COROQ_LAUNCHER_STORAGE"))) { var row = Panes(body); StartPointsPane(row); ProfilesPane(row); }
        ScreenshotsGroup(body);
        PhotosGroup(body);
        return TabView(TabKey(g,"saves"),body);
    }

    ListBox SaveList(string title,SelectionMode mode,int rows = ListRows) {
        var list = new ListBox { Background = Brushes.Transparent, BorderThickness = new Thickness(0), Padding = new Thickness(0),
            Margin = new Thickness(-17,-4,-17,0), Foreground = P("Ink"), SelectionMode = mode };
        ScrollViewer.SetHorizontalScrollBarVisibility(list,ScrollBarVisibility.Disabled);
        ScrollViewer.SetCanContentScroll(list,false);
        ListMore(list,rows);
        AutomationProperties.SetName(list,title);
        list.KeyDown += (s,e) => {
            var item = ItemsControl.ContainerFromElement(list,e.OriginalSource as DependencyObject) as ActItem;
            if (item == null) return;
            bool menu = e.Key == Key.Apps || e.SystemKey == Key.F10 && (Keyboard.Modifiers & ModifierKeys.Shift) != 0;
            if (!menu && e.Key != Key.Enter) return;
            e.Handled = true;
            if (!menu && item.Act != null) { if (!playing) Guard(item.Act); }
            else Guard(delegate { RowMenu(item,item); });
        };
        return list;
    }
    TextBlock Quiet(string text) { return Words(text,14,20,P("Muted"),400,true); }
    ActItem SaveRow(string name,string detail,string figure,object tag,Func<MenuEntry[]> menu = null,string doing = null,Action act = null,string mark = null,string tone = "Faint",bool wrap = false) {
        var item = new ActItem { Style = (Style)Resources[typeof(ListBoxItem)], Tag = tag, Menu = menu, Act = act };
        var line = new DockPanel { MinHeight = 37 };
        Button more = null, go = null;
        if (menu != null) {
            more = MoreButton(28); more.Focusable = false; more.VerticalAlignment = VerticalAlignment.Center; more.Margin = new Thickness(8,0,-8,0);
            more.Click += delegate { Guard(delegate { RowMenu(item,more); }); };
            DockPanel.SetDock(more,Dock.Right); line.Children.Add(more);
        }
        TextBlock still = null;
        if (mark != null) still = Words(mark,13,18,P("AccentLine"),500);
        else if (figure != null) { still = Words(figure,13,18,P("Muted")); still.FontFamily = Mono; }
        if (still != null) still.VerticalAlignment = VerticalAlignment.Center;
        if (act != null) {
            go = Small(Btn(doing,act,"Button")); go.Focusable = false; go.VerticalAlignment = VerticalAlignment.Center; go.Margin = new Thickness(0,-2,0,-2);
            AutomationProperties.SetName(go,doing.TrimEnd('…') + ", " + name);
            WhilePlaying(go);
        }
        var words = new DockPanel { VerticalAlignment = VerticalAlignment.Center };
        var head = Words(name,14.5,20,P("Ink"),500); DockPanel.SetDock(head,Dock.Top); words.Children.Add(head);
        if (!String.IsNullOrEmpty(detail)) {
            var under = Words(detail,12.5,17,P(tone),400,wrap); under.TextTrimming = TextTrimming.CharacterEllipsis;
            if (wrap) under.MaxHeight = 34;
            words.Children.Add(under);
        }
        var body = new ActLine(words,still,go);
        if (act != null) {
            Action show = delegate { body.Open(item.IsSelected || item.IsMouseOver); };
            item.Selected += delegate { show(); }; item.Unselected += delegate { show(); };
            item.MouseEnter += delegate { show(); }; item.MouseLeave += delegate { show(); };
        }
        line.Children.Add(body);
        item.Content = line;
        AutomationProperties.SetName(item,String.Join(", ",new[]{ name, detail, mark ?? figure }.Where(x => !String.IsNullOrEmpty(x))));
        item.MouseRightButtonUp += (s,e) => { if (item.Menu == null) return; e.Handled = true; Guard(delegate { RowMenu(item,item); }); };
        item.MouseDoubleClick += (s,e) => {
            if (item.Act == null || playing || e.ChangedButton != MouseButton.Left || (more != null && more.IsMouseOver) || go.IsMouseOver) return;
            e.Handled = true; Guard(item.Act);
        };
        return item;
    }
    void RowMenu(ActItem item,FrameworkElement anchor) {
        if (item.Menu == null) return;
        var list = ItemsControl.ItemsControlFromItemContainer(item) as ListBox;
        if (list != null && !item.IsSelected) { if (list.SelectionMode != SelectionMode.Single) list.UnselectAll(); item.IsSelected = true; }
        var entries = item.Menu().Where(e => e != null).ToArray();
        if (entries.Length > 0) OpenMenu(anchor,true,entries);
    }
    TextBox SheetField(Panel body,string label,int most,string text) {
        var over = Words(label,13,18,P("Muted")); over.Margin = new Thickness(0,16,0,6);
        body.Children.Add(over);
        var box = new TextBox { Style = S("FieldStyle"), MaxLength = most, MinHeight = Tokens.Number("control.drop"), Text = text ?? "" };
        AutomationProperties.SetName(box,label);
        body.Children.Add(box);
        return box;
    }
    string BusyNow { get { return playing ? T("whilePlaying") : null; } }
    string Dated(DateTime utc) { return locale.RunDate(utc,Now.ToLocalTime()); }
    string Within(string text) { return text.StartsWith(T("dateToday","").TrimEnd('\u00A0',','),StringComparison.Ordinal) ? Char.ToLower(text[0],locale.Culture) + text.Substring(1) : text; }

    void SaveFilesPane(Panel parent) {
        Button import = null;
        import = PaneLink(T("foreignImport"),delegate {
            OpenMenu(import,true,new MenuEntry("import",T("saveImportFiles"),delegate { ImportSaves(false); }),new MenuEntry("folder-input",T("saveImportFolder"),delegate { ImportSaves(true); }));
        },"chevron-down");
        WhilePlaying(import);
        var body = Pane(parent,T("saveFiles"),import);
        saveFilesList = SaveList(T("saveFiles"),SelectionMode.Extended);
        saveFilesList.KeyDown += (s,e) => { if (e.Key == Key.Delete) { e.Handled = true; Guard(DeleteSaves); } };
        saveFilesEmpty = Quiet(T("saveFilesEmpty"));
        saveFilesElsewhere = new StackPanel { Margin = new Thickness(0,8,0,0) };
        var choose = Btn(T("chooseFolder"),delegate { ImportSaves(true); },"Button");
        choose.HorizontalAlignment = HorizontalAlignment.Left; choose.Margin = new Thickness(0,14,0,0); WhilePlaying(choose);
        saveFilesElsewhere.Children.Add(Quiet(T("saveFilesElsewhere"))); saveFilesElsewhere.Children.Add(choose);
        body.Children.Add(saveFilesList); body.Children.Add(saveFilesEmpty); body.Children.Add(saveFilesElsewhere);
        FillSaveFiles();
        WatchSaves();
    }
    List<SaveSlot> SaveSlots() {
        try { return demo ? demoSavesEmpty ? new List<SaveSlot>() : SaveSamples() : SaveFiles.List(prefs.ActiveData); }
        catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is Problem)) throw; return new List<SaveSlot>(); }
    }
    string SaveDetail(SaveSlot slot) {
        if (slot.Damaged) return T("saveDamaged");
        string when = Dated(slot.Saved ?? slot.Time);
        return locale.Listed(when,slot.Progress.HasValue ? T("saveComplete",(slot.Progress.Value * 100).ToString("0.0",locale.Culture)) : null);
    }
    void FillSaveFiles() {
        if (saveFilesList == null) return;
        var kept = new HashSet<string>(PickedSaves().Select(SlotKey),Files.Names);
        var slots = SaveSlots();
        saveFilesList.Items.Clear();
        foreach (var slot in slots) {
            var s = slot;
            var item = SaveRow(slot.Label,SaveDetail(slot),Size(slot.Size),slot,() => SaveMenu(s),null,null,null,slot.Damaged ? "Danger" : "Faint");
            item.ToolTip = slot.Label == slot.Name ? null : slot.Name;
            saveFilesList.Items.Add(item);
            if (kept.Contains(SlotKey(slot))) item.IsSelected = true;
        }
        saveFilesList.Visibility = slots.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        saveFilesEmpty.Visibility = slots.Count > 0 ? Visibility.Collapsed : Visibility.Visible;
        saveFilesElsewhere.Visibility = slots.Count == 0 && NoneElsewhere ? Visibility.Visible : Visibility.Collapsed;
    }
    bool NoneElsewhere { get { return demo ? !demoForeign : ForeignSaves.Enabled && foreign != null && ForeignOffered().Count == 0; } }
    static string SlotKey(SaveSlot slot) { return slot.Folder ?? slot.Name; }
    List<SaveSlot> PickedSaves() { return saveFilesList == null ? new List<SaveSlot>() : saveFilesList.SelectedItems.Cast<ListBoxItem>().Select(i => (SaveSlot)i.Tag).ToList(); }
    MenuEntry[] SaveMenu(SaveSlot slot) {
        var picked = PickedSaves();
        string many = picked.Count > 1 ? T("foreignMany",picked.Count) : null;
        bool start = many == null && !slot.Damaged && StorySave(slot) && (demo || Product.Enabled("COROQ_LAUNCHER_STORAGE"));
        return new[]{
            start ? new MenuEntry("flag",T("startSave"),delegate { NewStartPoint(slot); }) { Off = BusyNow } : null,
            new MenuEntry("download",T("export"),delegate { ExportSaves(picked); }) { Line = many, Off = picked.Any(s => s.Damaged) ? T("saveDamaged") : null },
            new MenuEntry("trash",T("saveDelete"),DeleteSaves) { Line = many, Off = BusyNow, Danger = true } };
    }
    List<SaveSlot> SaveSamples() {
        var now = Demo.Clock;
        Func<string,string,long,double,double?,SaveSlot> slot = (name,caption,size,hours,progress) =>
            new SaveSlot { Name = name, Display = name, Caption = caption, Size = size, Time = now.AddHours(-hours), Progress = progress };
        return new List<SaveSlot> { slot("SLOT0002","Harbor lights",309168,0.2,0.412), slot("Player","Player",2012,0.2,null),
            slot("SLOT0001","Night ferry",296240,5,0.387), slot("SLOT0000","Coastal road",276272,26,0.204), slot("SettingsProfileSettings","Profile Settings",7344,50,null) };
    }

    void DeleteSaves() {
        var slots = PickedSaves();
        if (slots.Count == 0) return;
        if (SavesHeld()) throw new Problem("savesHeld");
        string title = slots.Count == 1 ? T("saveDeleteOne",slots[0].Label) : T("saveDeleteMany",slots.Count);
        string done = slots.Count == 1 ? T("saveDeletedOne",slots[0].Label) : T("saveDeletedMany",slots.Count);
        string data = prefs.ActiveData;
        Ask(title,T("saveDeleteBody"),T("saveDelete").TrimEnd('…'),delegate {
            if (demo) return;
            if (SavesHeld()) throw new Problem("savesHeld");
            Work(() => Task.Run(() => SaveFiles.Delete(slots,data,history,BuildId,prefs,EngineRuns)),T("busy"),null,null,done);
        },true);
    }
    string AskZip(string title,string name) {
        var save = new SaveFileDialog { Filter = T("zipFilter") + " (*.zip)|*.zip", DefaultExt = ".zip", Title = title.TrimEnd('…'), FileName = name };
        if (save.ShowDialog(this) != true) return null;
        foreach (var path in new[]{prefs.data,prefs.cache,home}) Files.Separate(save.FileName,path);
        return save.FileName;
    }
    void ExportSaves(List<SaveSlot> slots) {
        if (demo || slots.Count == 0) return;
        string data = prefs.ActiveData, stamp = SaveFiles.DayStamp(DateTime.Today);
        string target = AskZip(T("export"),(slots.Count == 1 ? Path.GetFileName(slots[0].Name) : ProductNames.Product) + "-" + stamp);
        if (target == null) return;
        Work(() => Task.Run(() => Files.Into(Path.GetDirectoryName(target),() => SaveFiles.Export(slots,data,target))),T("busy"),null,null,slots.Count == 1 ? T("saveExportedOne",slots[0].Label) : T("saveExportedMany",slots.Count),duringGame: true);
    }

    void ImportSaves(bool folder) {
        if (demo) return;
        if (SavesHeld()) throw new Problem("savesHeld");
        string[] picked;
        if (folder) {
            string chosen = FolderPicker.Show(this,T("foreignImport"),null);
            if (chosen == null) return;
            picked = new[]{chosen};
        } else {
            var open = new OpenFileDialog { Filter = T("saveFilesFilter") + "|*.*|" + T("zipFilter") + " (*.zip)|*.zip", CheckFileExists = true,
                Multiselect = true, Title = T("foreignImport") };
            if (open.ShowDialog(this) != true) return;
            picked = open.FileNames;
        }
        string active = Files.Full(prefs.ActiveData);
        foreach (var path in picked) {
            string full = Files.Full(path);
            if (Files.Within(full,active) || folder && Files.Within(active,full)) throw new Problem("saveSameFolder");
        }
        if (!folder && picked.Length == 1 && SaveFiles.IsSnapshot(picked[0])) { Restore(picked[0],T("importCopyAsk"),T("saveReplaceBody"),T("saveReplace")); return; }
        string data = prefs.ActiveData, game = current == null ? null : current.path;
        SavesStep(() => Weighed(SaveFiles.Plan(picked,folder,data,TitleId(game)),data),plan => ConfirmImport((SaveImport)plan,SaveFiles.Shown(Path.GetFileName(picked[0].TrimEnd('\\')))));
    }
    void ConfirmImport(SaveImport plan,string from) {
        string left = LeftOut(plan);
        if (plan.Count == 0) { plan.Discard(); SayNothingNew(left); return; }
        Action go = delegate { TakeSaves(plan,left,null); };
        if (plan.Replaced.Count == 0) { go(); return; }
        string title = plan.Replaced.Count == 1 ? T("saveReplaceOne",plan.Replaced[0]) : T("saveReplaceMany",plan.Replaced.Count);
        AskImport(title,T("saveReplaceBody"),T("saveReplace"),from,plan,go);
    }
    void TakeSaves(SaveImport plan,string left,Action after) {
        if (SavesHeld()) { plan.Discard(); throw new Problem("savesHeld"); }
        int n = plan.Slots.Count;
        if (plan.Count == 0) { plan.Discard(); SayNothingNew(left); return; }
        string done = n == 1 ? T("saveImportedOne",plan.Slots[0].Key.Label) : n > 1 ? T("saveImportedMany",n) : T("saveImportedData"), data = prefs.ActiveData;
        Work(() => Task.Run(() => SaveFiles.Apply(plan,data,history,BuildId,prefs,EngineRuns)),T("busy"),plan.Discard,after,done,also: left);
    }
    string LeftOut(SaveImport plan) { return plan.Unread.Count == 0 ? null : plan.Unread.Count == 1 ? T("saveLeftOne",plan.Unread[0].Key) : T("saveLeftMany",plan.Unread.Count); }
    void SayNothingNew(string left) { if (left == null) Say(T("saveImportedSame"),"Teal"); else Toast(T("saveImportedSame"),left,"info",null,true); }
    async void SavesStep(Func<object> step,Action<object> then) {
        if (working) return;
        working = true; SetBusy(true,T("busy"));
        object result = null; Exception failure = null;
        try { result = await Task.Run(step); }
        catch (Exception ex) { failure = ex; }
        finally { working = false; SetBusy(false,null); }
        if (failure is OutOfMemoryException) throw failure;
        if (failure != null) { Toast(T("saveRefused"),locale.Error(failure),"error"); return; }
        Guard(delegate { then(result); });
    }

    void CopiesPane(Panel parent) {
        var copy = PaneLink(T("snapshot"),CopyNow,null); WhilePlaying(copy);
        var body = Pane(parent,T("saves"),copy);
        historyList = SaveList(T("saves"),SelectionMode.Single,CopiesShown);
        historyList.KeyDown += (s,e) => { if (e.Key == Key.Delete) { e.Handled = true; Guard(delegate { DeleteCopy(SelectedCopy()); }); } };
        historyEmpty = Quiet(T("historyHint"));
        body.Children.Add(historyList); body.Children.Add(historyEmpty);
        FillHistory();
    }
    static readonly string[] SnapshotReasons = {"beforeLaunch","afterExit","beforeRestore","beforeDelete","beforeImport","badArchive","beforeSwitch","beforeStart"};
    void FillHistory() {
        if (historyList == null) return;
        var selected = SelectedCopy();
        string kept = selected == null ? null : selected.Path;
        List<Snapshot> entries;
        try { entries = demo ? demoSavesEmpty ? new List<Snapshot>() : Samples() : Archives.History(history); }
        catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException)) throw; entries = new List<Snapshot>(); }
        historyPins = demo ? new HashSet<string>() : Archives.Pinned(history);
        historyList.Items.Clear();
        foreach (var snap in entries) {
            var s = snap;
            bool named = !String.IsNullOrEmpty(snap.Info.label);
            string when = Dated(snap.Time), held = SnapshotSave(snap.Info);
            string detail = locale.Listed(named ? when : T(SnapshotReasons.Contains(snap.Info.reason) ? snap.Info.reason : "manual"),held,Pinned(snap) ? T("snapshotPinned") : null);
            var item = SaveRow(named ? snap.Info.label : when,detail,Size(snap.Info.files.Sum(f => f.size)),snap,() => CopyMenu(s),
                T("restore"),snap.Damaged ? null : (Action)delegate { RestoreCopy(s); },null,snap.Damaged ? "Danger" : "Faint");
            historyList.Items.Add(item);
            if (kept != null && kept == snap.Path) item.IsSelected = true;
        }
        if (historyList.SelectedItem == null && entries.Count > 0) historyList.SelectedIndex = 0;
        historyList.Visibility = entries.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        historyEmpty.Visibility = entries.Count > 0 ? Visibility.Collapsed : Visibility.Visible;
    }
    Snapshot SelectedCopy() { var row = historyList.SelectedItem as ListBoxItem; return row == null ? null : (Snapshot)row.Tag; }
    bool Pinned(Snapshot snap) { return snap.Path != null && historyPins.Contains(Path.GetFileName(snap.Path)); }
    string SnapshotSave(Manifest m) {
        if (m == null || String.IsNullOrEmpty(m.save_label)) return null;
        string label = SaveFiles.Shown(m.save_label);
        return m.save_progress.HasValue ? label + " " + T("saveProgress",(m.save_progress.Value * 100).ToString("0.0",locale.Culture)) : label;
    }
    MenuEntry[] CopyMenu(Snapshot snap) {
        var check = new MenuEntry("shield-check",T("verify"),delegate { CheckCopy(snap); });
        var delete = new MenuEntry("trash",T("snapshotDelete"),delegate { DeleteCopy(snap); }) { Danger = true, Off = BusyNow ?? (SavesHeld() ? T("savesHeld") : null) };
        if (snap.Damaged) return new[]{ check,delete };
        return new[]{
            new MenuEntry("rotate-ccw",T("restore"),delegate { RestoreCopy(snap); }) { Off = BusyNow },
            new MenuEntry("lock",T("snapshotPin"),delegate { PinSnapshot(snap); }) { On = Pinned(snap) },
            new MenuEntry("file-text",T("snapshotName"),delegate { NameCopy(snap); }),
            check,
            new MenuEntry("download",T("export"),delegate { ExportCopy(snap); }),
            delete };
    }
    void CopyNow() {
        if (demo) return;
        string data = prefs.ActiveData, kept = history;
        if (!Directory.Exists(data)) throw new Problem("saveFilesEmpty");
        Work(() => Task.Run(delegate { Archives.Write(data,kept,BuildId,"manual",null); Archives.Prune(kept,prefs); }),T("busy"),null,null,T("snapshotMade"));
    }
    void PinSnapshot(Snapshot snap) {
        if (demo || snap.Path == null || snap.Damaged) return;
        Archives.Pin(history,snap.Path,!Pinned(snap));
        FillHistory();
    }
    void NameCopy(Snapshot snap) {
        var sheet = OpenSheet(T("snapshotNameTitle"),null,440);
        var name = SheetField(sheet.Body,T("label"),120,snap.Info.label);
        name.SelectAll();
        sheet.Foot(Btn(T("cancel"),sheet.Close,"Ghost"),Btn(T("startSaveDo"),delegate {
            string label = name.Text.Trim();
            sheet.Close();
            if (!demo && label != (snap.Info.label ?? "")) Work(() => Task.Run(() => Archives.Relabel(snap.Path,label)),null,duringGame: true);
        },"Primary"));
    }
    void DeleteCopy(Snapshot snap) {
        if (snap == null) return;
        if (SavesHeld()) throw new Problem("savesHeld");
        bool named = !String.IsNullOrEmpty(snap.Info.label);
        string kept = history, when = Dated(snap.Time);
        string about = locale.Listed(named ? when : null,SnapshotSave(snap.Info),Pinned(snap) ? T("snapshotPinned") : null);
        Ask(T("saveDeleteOne",named ? snap.Info.label : when),(about.Length > 0 ? about + "\n" : "") + T("modsDeleteBody"),T("delete"),delegate {
            if (demo) return;
            if (SavesHeld()) throw new Problem("savesHeld");
            Work(() => Task.Run(() => Archives.Delete(kept,snap.Path)),null,null,null,T("snapshotDeleted"));
        },true);
    }
    void CheckCopy(Snapshot snap) {
        if (!demo) Work(() => Task.Run(() => Archives.Inspect(snap.Path,null)),T("busy"),null,null,T("verified"),duringGame: true);
    }
    void ExportCopy(Snapshot snap) {
        if (demo) return;
        string target = AskZip(T("export"),ProductNames.Product + "-" + SaveFiles.MinuteStamp(snap.Time.ToLocalTime()));
        if (target != null) Work(() => Task.Run(() => Files.Into(Path.GetDirectoryName(target),() => Archives.Export(snap.Path,target))),T("busy"),null,null,T("snapshotExported"),duringGame: true);
    }
    void RestoreCopy(Snapshot snap) {
        string held = SnapshotSave(snap.Info), when = Dated(snap.Time);
        Restore(snap.Path,T("restoreAsk"),locale.Listed(when,held) + "\n" + T("saveReplaceBody"),T("restore").TrimEnd('…'));
    }
    void Restore(string file,string title,string body,string confirm) {
        if (SavesHeld()) throw new Problem("savesHeld");
        Ask(title,body,confirm,delegate {
            if (demo) return;
            if (SavesHeld()) throw new Problem("savesHeld");
            Work(() => Task.Run(() => Archives.Restore(file,prefs,history,BuildId)),T("busy"),null,null,T("restored"));
        });
    }
    List<Snapshot> Samples() {
        var saves = SaveSamples().Where(StorySave).ToList();
        return Enumerable.Range(0,6).Select(n => new Snapshot { Info = new Manifest { created_at = Demo.Clock.AddMinutes(-12 - n * n * 97).ToString("o"),
            reason = n == 2 ? "manual" : n % 2 == 1 ? "beforeLaunch" : "afterExit", label = n == 2 ? T("sampleLabel") : null,
            save_label = saves[Math.Min(n / 2,saves.Count - 1)].Label, save_progress = saves[Math.Min(n / 2,saves.Count - 1)].Progress,
            launcher_version = Product.Version, engine_build = "2c83edaa3c7d",
            files = new List<SavedFile> { new SavedFile { size = 11430000 - n * 61440 } } } }).ToList();
    }

    void WatchSaves() {
        if (demo) return;
        if (savesCalm == null) {
            savesCalm = new DispatcherTimer(DispatcherPriority.Background,Dispatcher) { Interval = TimeSpan.FromMilliseconds(CalmMs) };
            savesCalm.Tick += delegate {
                savesCalm.Stop();
                if (working) { savesCalm.Start(); return; }
                Guard(delegate { RefreshSaves(savesDirty,historyDirty); });
            };
            Closed += delegate { savesCalm.Stop(); Unwatch(ref savesWatch); Unwatch(ref historyWatch); Unwatch(ref shotsWatch); Unwatch(ref keptShotsWatch); };
        }
        savesWatch = Watch(savesWatch,prefs.ActiveData,"*",true,path => {
            if (path != null && path.IndexOf(@"\saves",StringComparison.OrdinalIgnoreCase) < 0 && path.IndexOf(@"\storage\GA",StringComparison.OrdinalIgnoreCase) < 0) return;
            savesDirty = true; Stirred();
        });
        historyWatch = Watch(historyWatch,history,"*.zip",false,path => { historyDirty = true; Stirred(); });
        shotsWatch = Watch(shotsWatch,ScreenshotsFolder(),"*.png",false,path => { shotsDirty = true; Stirred(); });
        keptShotsWatch = Watch(keptShotsWatch,KeptScreenshots(home),"*.png",false,path => { shotsDirty = true; Stirred(); });
    }
    static void Unwatch(ref FileSystemWatcher watch) { if (watch != null) { watch.Dispose(); watch = null; } }
    FileSystemWatcher Watch(FileSystemWatcher old,string folder,string filter,bool deep,Action<string> stirred) {
        if (old != null && Files.Names.Equals(old.Path,folder) && old.EnableRaisingEvents) return old;
        Unwatch(ref old);
        try {
            if (!Directory.Exists(folder)) return null;
            var watch = new FileSystemWatcher(folder,filter) { IncludeSubdirectories = deep, InternalBufferSize = 65536,
                NotifyFilter = NotifyFilters.FileName | NotifyFilters.DirectoryName | NotifyFilters.LastWrite | NotifyFilters.Size };
            Action<string> told = path => Dispatcher.BeginInvoke(new Action(delegate { if (watch.EnableRaisingEvents) stirred(path); }));
            FileSystemEventHandler changed = (s,e) => told(e.FullPath);
            watch.Created += changed; watch.Deleted += changed; watch.Changed += changed;
            watch.Renamed += (s,e) => told(e.FullPath);
            watch.Error += (s,e) => told(null);
            watch.EnableRaisingEvents = true;
            return watch;
        } catch (Exception e) {
            if (e is ArgumentException || e is IOException || e is UnauthorizedAccessException || e is PlatformNotSupportedException) return null;
            throw;
        }
    }
    void Stirred() {
        if (savesCalm == null || RestingInGame) return;
        var now = DateTime.UtcNow;
        if (!savesCalm.IsEnabled) { savesStirred = now; savesCalm.Start(); }
        else if ((now - savesStirred).TotalMilliseconds < FirstMs) { savesCalm.Stop(); savesCalm.Start(); }
    }
    void RefreshSaves(bool files,bool snapshots) {
        if (files) { savesDirty = false; if (saveFilesList != null && saveFilesList.IsLoaded) { FillSaveFiles(); FillPhotos(); } }
        if (snapshots) { historyDirty = false; if (historyList != null && historyList.IsLoaded) FillHistory(); }
        if (shotsDirty) { shotsDirty = false; if (shotGrid != null && shotGrid.IsLoaded) FillScreenshots(); }
        WatchSaves();
    }
}
}
