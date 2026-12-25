// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;

namespace Coroq {
internal sealed partial class Shell {
    bool demoModsEmpty;
    FileSystemWatcher modsWatch;
    DispatcherTimer modsCalm;
    const string DragFormat = "Indica.ModLine";

    List<string> ModList(GameEntry g) { return g != null && g.ownMods ? (g.mods ?? (g.mods = new List<string>())) : prefs.mods; }
    List<string> HookList(GameEntry g) { return g != null && g.ownMods ? (g.scriptHooks ?? (g.scriptHooks = new List<string>())) : prefs.scriptHooks; }
    List<string> HooksOff(GameEntry g) { return g != null && g.ownMods ? (g.scriptHooksOff ?? (g.scriptHooksOff = new List<string>())) : prefs.scriptHooksOff; }
    bool OnModsTab { get { return page == "details" && detailsTab == "mods" && current != null; } }
    GameEntry ModsGame { get { return OnModsTab ? current : null; } }
    string DropKind { get { return page == "setup" ? "setup" : OnModsTab ? "mods" : "games"; } }
    string ModsFolder { get { return Mods.Folders()[0]; } }
    string RemovedFolder { get { return Path.Combine(ModsFolder,"removed"); } }

    sealed class ModEntry {
        internal string Name, Path;
        internal bool Hook, On, Missing;
        internal int At, Of;
        internal string Bad;
        internal string File { get { return System.IO.Path.GetFileName(Path ?? Name); } }
    }
    List<ModEntry> ModEntries(GameEntry g) {
        var hooks = HookList(g); var rest = HooksOff(g);
        var files = demoModsEmpty ? new List<ModFile>() : ModFiles().Where(f => !hooks.Concat(rest).Contains(f.Path,Files.Names)).ToList();
        var rows = Mods.Rows(ModList(g),files);
        int on = rows.Count(r => r.Order > 0);
        Func<ModRow,ModEntry> mod = r => {
            var kind = r.File == null || demo ? DllKind.Mod : KindIn(r.File.Path);
            return new ModEntry { Name = r.Name, Path = r.File == null ? null : r.File.Path, On = r.Order > 0, At = r.Order - 1, Of = on, Missing = r.File == null, Hook = kind == DllKind.Hook,
                Bad = kind == DllKind.Narrow ? "modsNarrow" : kind == DllKind.Wrong ? "modsBroken" : null };
        };
        Func<string,int,int,ModEntry> hook = (path,at,of) => new ModEntry { Name = path, Path = path, Hook = true, On = at >= 0, At = at, Of = of, Missing = !demo && !File.Exists(path) };
        return rows.Where(r => r.Order > 0).Select(mod).Concat(hooks.Select((p,i) => hook(p,i,hooks.Count)))
            .Concat(rows.Where(r => r.Order == 0).Select(mod)).Concat(rest.Select(p => hook(p,-1,0))).ToList();
    }
    static readonly Dictionary<string,DllKind> kinds = new Dictionary<string,DllKind>(Files.Names);
    static DllKind KindIn(string path) {
        DllKind kind;
        try {
            string key = path + "|" + File.GetLastWriteTimeUtc(path).Ticks;
            if (!kinds.TryGetValue(key,out kind)) kinds[key] = kind = Mods.KindOf(path);
            return kind;
        } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException)) throw; return DllKind.Mod; }
    }

    FrameworkElement ModsTab(GameEntry g) {
        var body = new StackPanel();
        var mods = ModEntries(g);
        var removed = demoModsEmpty ? new List<ModFile>() : RemovedMods();
        if (mods.Count == 0) NoMods(body); else ModsPane(body,g,mods);
        TrueKeysPane(body,g);
        if (removed.Count > 0) RemovedFold(body,removed);
        WatchMods();
        return TabView(TabKey(g,"mods"),body);
    }
    void ModsChanged() { Persist(); DrawAgain(null); }
    void DrawAgain(Func<Button> otherwise) {
        var at = Keyboard.FocusedElement as FrameworkElement;
        string name = at != null && stage.IsAncestorOf(at) ? NameOf(at) : "";
        RenderPage(false);
        if (name.Length == 0) return;
        Dispatcher.BeginInvoke(new Action(delegate {
            var to = Below<ButtonBase>(stage).FirstOrDefault(b => b.IsVisible && b.IsEnabled && b.Focusable && NameOf(b) == name) ?? (otherwise == null ? null : otherwise());
            if (to != null && pageHeld == 0) to.Focus();
        }),DispatcherPriority.Input);
    }
    Button ModsGuideButton() {
        var guide = GuideButton(demo ? @"docs\mods.md" : Mods.Guide(locale.Code),T("modsGuide"),"LinkStyle");
        if (guide != null) guide.VerticalAlignment = VerticalAlignment.Center;
        return guide;
    }
    void NoMods(Panel body) {
        var add = Btn(T("modsAdd"),AddModDialog,"Button"); WhilePlaying(add);
        var box = (StackPanel)Nothing(T("modsEmptyTitle"),T("modsEmptyBody"),add,Btn(T("openModsFolder"),OpenModsFolder,"Ghost"));
        var guide = ModsGuideButton();
        if (guide != null) { guide.HorizontalAlignment = HorizontalAlignment.Center; guide.Margin = new Thickness(0,10,0,0); box.Children.Add(guide); }
        var trust = Words(T("modsWarning"),13,18,P("Faint"),400,true); trust.TextAlignment = TextAlignment.Center; trust.Margin = new Thickness(0,20,0,0); box.Children.Add(trust);
        body.Children.Add(box);
    }
    void ModsPane(Panel body,GameEntry g,List<ModEntry> mods) {
        var add = PaneLink(T("modsAdd"),AddModDialog,null); WhilePlaying(add);
        var folder = PaneLink(T("openFolder"),OpenModsFolder,null); folder.Margin = new Thickness(8,-3,-8,-3);
        var ends = new StackPanel { Orientation = Orientation.Horizontal }; ends.Children.Add(add); ends.Children.Add(folder);
        var pane = Pane(body,T("modsTitle"),ends);
        var order = Words(T("modsOrderHint"),13,18,P("Muted"),400,true); order.Margin = new Thickness(0,-9,0,10);
        pane.Children.Add(order);
        var loads = LastSessionLoads();
        var rows = new StackPanel { Margin = new Thickness(-13,0,-9,0) };
        bool grips = !playing && mods.Any(m => m.On && m.Of > 1);
        foreach (var mod in mods) rows.Children.Add(ModLine(g,mod,loads,grips));
        pane.Children.Add(rows);
        var more = new StackPanel { Margin = new Thickness(-16,8,-10,0) };
        if (prefs.library.Count > 1 || g.ownMods) Entry(more,T("modsOwnList"),OwnList(g),T(g.ownMods ? "modsOwnOnly" : "modsFollowsCommon"));
        if (demo || HasMods(g)) {
            var once = Small(Btn(T("playWithoutMods"),delegate { PlayWithoutMods(g); },"Button")); WhilePlaying(once);
            Entry(more,T("modsTrouble"),once,T("modsOnceHint"));
        }
        if (more.Children.Count > 0) pane.Children.Add(more);
        var trust = Words(T("modsWarning"),13,18,P("Faint"),400,true); trust.VerticalAlignment = VerticalAlignment.Center;
        var guide = ModsGuideButton();
        if (guide != null) guide.Margin = new Thickness(0,0,-8,0);
        pane.Children.Add(new SideRow(trust,guide) { Margin = new Thickness(0,14,0,0) });
    }
    CheckBox OwnList(GameEntry g) {
        return Switch(T("modsOwnList"),g.ownMods,!playing,on => {
            if (on && g.mods == null) g.mods = new List<string>(prefs.mods);
            if (on && g.scriptHooks == null) { g.scriptHooks = new List<string>(prefs.scriptHooks); g.scriptHooksOff = new List<string>(prefs.scriptHooksOff); }
            g.ownMods = on; ModsChanged();
        });
    }

    FrameworkElement ModLine(GameEntry g,ModEntry mod,Dictionary<string,LoadNote> loads,bool grips) {
        var info = DllInfo(mod.Path,mod.File);
        bool edit = !playing, moves = edit && mod.On && mod.Of > 1;
        var row = new DockPanel { MinHeight = 37 };
        if (grips) {
            var grip = new Border { Width = 26, Background = Brushes.Transparent, Margin = new Thickness(-6,0,2,0) };
            if (moves) { grip.Child = Icons.Draw("grip-vertical",16,P("Faint")); grip.Cursor = Cursors.SizeNS; grip.ToolTip = T("modsDrag"); }
            DockPanel.SetDock(grip,Dock.Left); row.Children.Add(grip);
        }
        var more = MoreButton(28); more.Margin = new Thickness(10,0,0,0); more.VerticalAlignment = VerticalAlignment.Center;
        AutomationProperties.SetName(more,T("more") + ", " + mod.File);
        more.Click += delegate { Guard(delegate { OpenMenu(more,true,ModMenu(g,mod)); }); };
        DockPanel.SetDock(more,Dock.Right); row.Children.Add(more);
        var toggle = Switch(mod.File,mod.On,edit && (mod.On || mod.Bad == null && !mod.Missing),on => ToggleMod(g,mod,on));
        toggle.VerticalAlignment = VerticalAlignment.Center; toggle.Margin = new Thickness(16,0,0,0);
        if (!edit) { toggle.ToolTip = T("whilePlaying"); ToolTipService.SetShowOnDisabled(toggle,true); }
        DockPanel.SetDock(toggle,Dock.Right); row.Children.Add(toggle);
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        words.Children.Add(Words(info.Title,14.5,20,P(mod.On ? "Ink" : "Muted"),500));
        var parts = new List<string>();
        if (mod.Hook) parts.Add(T("modsHook"));
        if (info.Title != mod.File) parts.Add(mod.File);
        if (info.Version != null) parts.Add(info.Version);
        if (info.Size != null) parts.Add(info.Size);
        if (parts.Count > 0) { var line = Words(locale.Listed(parts.ToArray()),12.5,17,P("Faint")); line.ToolTip = demo ? mod.Path : Product.Shown(mod.Path ?? mod.Name); words.Children.Add(line); }
        var trouble = ModTrouble(mod,loads);
        if (trouble != null) { var said = Words(trouble.Text,12.5,17,P(trouble.Tone),400,true); said.ToolTip = trouble.Raw; words.Children.Add(said); }
        row.Children.Add(words);

        var face = new Border { CornerRadius = Theme.Round("row"), Padding = new Thickness(13,6,9,6), Background = Brushes.Transparent, Child = row };
        face.MouseEnter += delegate { face.Background = P("RowHover"); };
        face.MouseLeave += delegate { face.Background = Brushes.Transparent; };
        face.MouseRightButtonUp += (s,e) => { e.Handled = true; Guard(delegate { OpenMenu(face,true,ModMenu(g,mod)); }); };
        face.PreviewKeyDown += (s,e) => {
            if (!moves || (Keyboard.Modifiers & ModifierKeys.Alt) == 0 || e.SystemKey != Key.Up && e.SystemKey != Key.Down) return;
            e.Handled = true; Guard(delegate { MoveMod(g,mod,mod.At + (e.SystemKey == Key.Up ? -1 : 1)); });
        };
        return moves ? Movable(g,mod,face) : face;
    }
    MenuEntry[] ModMenu(GameEntry g,ModEntry mod) {
        bool moves = mod.On && mod.Of > 1;
        return new[]{
            moves ? new MenuEntry("chevron-up",T("modUp"),delegate { MoveMod(g,mod,mod.At - 1); }) { Off = BusyNow ?? (mod.At == 0 ? T("modFirst") : null) } : null,
            moves ? new MenuEntry("chevron-down",T("modDown"),delegate { MoveMod(g,mod,mod.At + 1); }) { Off = BusyNow ?? (mod.At == mod.Of - 1 ? T("modLast") : null) } : null,
            mod.Missing ? null : new MenuEntry("folder-open",T("shotShow"),delegate { ShowFile(mod.Path); }),
            new MenuEntry("trash",T("modsRemove"),delegate { RemoveMod(g,mod); }) { Off = BusyNow, Danger = true } }.Where(e => e != null).ToArray();
    }
    void ToggleMod(GameEntry g,ModEntry mod,bool on) {
        if (!mod.Hook) Mods.Toggle(ModList(g),mod.Name,on);
        else if (mod.Name == mod.Path) Mods.ToggleHook(HookList(g),HooksOff(g),mod.Path,on);
        else { Mods.Toggle(ModList(g),mod.Name,false); if (on) Mods.ToggleHook(HookList(g),HooksOff(g),mod.Path,true); }
        ModsChanged();
    }
    void MoveMod(GameEntry g,ModEntry mod,int to) {
        var list = mod.Hook ? HookList(g) : ModList(g);
        int from = list.FindIndex(n => Files.Names.Equals(n,mod.Name));
        if (playing || from < 0 || to < 0 || to >= list.Count || to == from) return;
        string item = list[from]; list.RemoveAt(from); list.Insert(to,item);
        ModsChanged();
    }
    FrameworkElement Movable(GameEntry g,ModEntry mod,Border face) {
        var place = new Grid { AllowDrop = true, Background = Brushes.Transparent, Tag = mod };
        place.Children.Add(face);
        var mark = new Plate { Role = "bar", Height = 3, Fill = P("Accent"), IsHitTestVisible = false, Visibility = Visibility.Collapsed, Margin = new Thickness(6,-1.5,6,-1.5) };
        place.Children.Add(mark);
        Point start = new Point(); bool armed = false;
        Func<DragEventArgs,ModEntry> dragged = e => {
            var other = e.Data.GetData(DragFormat) as ModEntry;
            return other != null && other != mod && other.Hook == mod.Hook ? other : null;
        };
        face.PreviewMouseLeftButtonDown += (s,e) => { armed = !OnButton(e.OriginalSource as DependencyObject,face); start = e.GetPosition(face); };
        face.PreviewMouseLeftButtonUp += delegate { armed = false; };
        face.MouseMove += (s,e) => {
            if (!armed || e.LeftButton != MouseButtonState.Pressed) return;
            var at = e.GetPosition(face);
            if (Math.Abs(at.Y - start.Y) < SystemParameters.MinimumVerticalDragDistance + 2) return;
            armed = false; face.Opacity = 0.5;
            DragDrop.DoDragDrop(place,new DataObject(DragFormat,mod),DragDropEffects.Move);
            face.Opacity = 1;
        };
        place.DragOver += (s,e) => {
            if (!e.Data.GetDataPresent(DragFormat)) return;
            bool fits = dragged(e) != null;
            e.Handled = true; e.Effects = fits ? DragDropEffects.Move : DragDropEffects.None;
            mark.Visibility = fits ? Visibility.Visible : Visibility.Collapsed;
            mark.VerticalAlignment = e.GetPosition(place).Y < place.ActualHeight / 2 ? VerticalAlignment.Top : VerticalAlignment.Bottom;
        };
        place.DragLeave += delegate { mark.Visibility = Visibility.Collapsed; };
        place.Drop += (s,e) => {
            if (!e.Data.GetDataPresent(DragFormat)) return;
            e.Handled = true; mark.Visibility = Visibility.Collapsed;
            var other = dragged(e);
            if (other == null) return;
            int to = mod.At + (e.GetPosition(place).Y < place.ActualHeight / 2 ? 0 : 1);
            Guard(delegate { MoveMod(g,other,other.At < to ? to - 1 : to); });
        };
        return place;
    }
    static bool OnButton(DependencyObject at,DependencyObject within) {
        for (; at != null && at != within; at = Above(at)) if (at is ButtonBase) return true;
        return false;
    }

    List<ModFile> RemovedMods() {
        if (demo) return new List<ModFile> { new ModFile { Name = "old-hud.dll", Path = @"%LOCALAPPDATA%\Indica\mods\removed\old-hud.dll" } };
        return Mods.Scan(new[]{ RemovedFolder });
    }
    bool removedOpen;
    void RemovedFold(Panel body,List<ModFile> removed) {
        var fold = Fold(body,T("modsRemovedTitle"),removedOpen,on => { removedOpen = on; },removed.Count.ToString(locale.Culture));
        foreach (var file in removed) {
            var f = file;
            var info = DllInfo(f.Path,f.Name);
            var back = Small(Btn(T("modsRestore"),delegate { RestoreMod(f); },"Button")); WhilePlaying(back);
            AutomationProperties.SetName(back,T("modsRestore") + ", " + f.Name);
            var more = MoreButton(28); AutomationProperties.SetName(more,T("more") + ", " + f.Name);
            more.Click += delegate { Guard(delegate { OpenMenu(more,true,new MenuEntry("folder-open",T("shotShow"),delegate { ShowFile(f.Path); }),
                new MenuEntry("trash",T("modsDelete"),delegate { DeleteMod(f); }) { Danger = true, Off = BusyNow }); }); };
            Entry(fold,info.Title,new Flow(new UIElement[]{ back, more }) { Right = true },locale.Listed(info.Title == f.Name ? null : f.Name,info.Version,info.Size));
        }
    }
    void DeleteMod(ModFile file) {
        Ask(T("modsDeleteTitle",file.Name),T("modsDeleteBody"),T("modsDelete").TrimEnd('…'),delegate { if (!demo) File.Delete(file.Path); RenderPage(false); },true);
    }

    sealed class DllDetails { internal string Title, Version, Size; }
    DllDetails DllInfo(string path,string name) {
        var d = new DllDetails { Title = name };
        if (demo) {
            int seed = name.Sum(c => (int)c) % 900;
            d.Size = Size((seed + 120) * 1024L); d.Version = (1 + seed % 3) + "." + (seed % 10);
            d.Title = CultureInfo.InvariantCulture.TextInfo.ToTitleCase(Path.GetFileNameWithoutExtension(name).Replace('-',' '));
            return d;
        }
        try {
            if (path == null || !File.Exists(path)) return d;
            d.Size = Size(new FileInfo(path).Length);
            var v = FileVersionInfo.GetVersionInfo(path);
            string said = new[]{ v.FileDescription, v.ProductName }.Select(s => s == null ? "" : s.Trim()).FirstOrDefault(s => s.Length > 0);
            if (said != null && !Files.Names.Equals(said,Path.GetFileNameWithoutExtension(name))) d.Title = said;
            if (!String.IsNullOrWhiteSpace(v.FileVersion)) d.Version = v.FileVersion.Trim();
        } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is NotSupportedException)) throw; }
        return d;
    }

    sealed class LoadNote { internal bool Loaded, Conflict; internal string Reason; }
    sealed class ModNote { internal string Text, Tone, Raw; }
    Dictionary<string,LoadNote> LastSessionLoads() {
        var notes = new Dictionary<string,LoadNote>(StringComparer.OrdinalIgnoreCase);
        if (demo) {
            notes["loose-files.dll"] = new LoadNote { Loaded = false, Reason = "refused: The specified module could not be found. (os error 126)" };
            return notes;
        }
        string log = Path.Combine(home,"session.log");
        string[] lines;
        DateTime ended;
        try { if (!File.Exists(log)) return notes; lines = File.ReadAllLines(log); ended = File.GetLastWriteTimeUtc(log); }
        catch (Exception e) { if (e is IOException || e is UnauthorizedAccessException) return notes; throw; }
        var line = new Regex(@"^\s*(mod|host dll)\s+""?(.+?)""?\s+(loaded|did not load|refused|not found)\b:?(.*)$");
        var hooks = new List<string>();
        DateTime? began = null;
        var stamp = new Regex(@"\b(20\d\d-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?Z)");
        foreach (string raw in lines) {
            if (!began.HasValue) { var s = stamp.Match(raw); DateTime t; if (s.Success && DateTime.TryParse(s.Groups[1].Value,CultureInfo.InvariantCulture,DateTimeStyles.AdjustToUniversal | DateTimeStyles.AssumeUniversal,out t)) began = t; }
            var m = line.Match(raw);
            if (!m.Success) continue;
            string name = m.Groups[2].Value.Trim().Replace(@"\\",@"\"), verb = m.Groups[3].Value, rest = m.Groups[4].Value.Trim();
            if (m.Groups[1].Value == "host dll" && verb == "loaded") hooks.Add(name);
            bool loaded = verb == "loaded" && !rest.Contains("no entry") && !rest.Contains("(refused");
            notes[Path.GetFileName(name)] = new LoadNote { Loaded = loaded, Reason = loaded ? null : (verb + " " + rest).Trim() };
        }
        if (hooks.Count >= 2) foreach (string hook in hooks) {
            try {
                string shvi = Path.Combine(Path.GetDirectoryName(hook),"shvi.log");
                if (!File.Exists(shvi)) continue;
                DateTime written = File.GetLastWriteTimeUtc(shvi);
                if (written > ended.AddMinutes(1) || (began.HasValue && written < began.Value.AddSeconds(-5)) || (!began.HasValue && written < ended.AddHours(-12))) continue;
                string text = File.ReadAllText(shvi);
                if (text.Contains("tick hook failed") || text.Contains(" 0 raw hits") || text.Contains("tick needs the script_call detour")) {
                    LoadNote note;
                    if (notes.TryGetValue(Path.GetFileName(hook),out note)) note.Conflict = true;
                }
            } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is NotSupportedException)) throw; }
        }
        return notes;
    }
    internal static string WhyNotLoaded(string raw) {
        Func<string,bool> has = part => raw != null && raw.IndexOf(part,StringComparison.OrdinalIgnoreCase) >= 0;
        if (has("missing from mods folder") || has("os error 2)") || has("os error 3)")) return "modsWhyGone";
        if (has("os error 126)")) return "modsWhyLibrary";
        if (has("os error 193)") || has("os error 216)")) return "modsWhyKind";
        if (has("os error 1114)")) return "modsWhyStart";
        if (has("os error 5)") || has("os error 225)") || has("os error 577)")) return "modsWhyBlocked";
        if (has("callback returned")) return "modsWhyItself";
        if (has("missing mapped-title callback") || has("no entry")) return "modsWhyNotHook";
        return null;
    }
    ModNote ModTrouble(ModEntry mod,Dictionary<string,LoadNote> loads) {
        if (mod.Missing) return new ModNote { Text = mod.Hook ? Cap(T("modsWhyGone")) : T("modMissing"), Tone = "Danger" };
        if (mod.Bad != null) return new ModNote { Text = Cap(T(mod.Bad)), Tone = "Danger" };
        LoadNote note;
        if (!mod.On || !loads.TryGetValue(mod.File,out note)) return null;
        if (note.Conflict) return new ModNote { Text = T("modsStateConflict"), Tone = "Amber" };
        if (note.Loaded) return null;
        string why = WhyNotLoaded(note.Reason);
        return new ModNote { Text = why == null ? T("modsRefused") : T("modsStateRefused",T(why)), Tone = "Danger", Raw = note.Reason };
    }

    void AddModDialog() {
        if (demo || playing) return;
        var dialog = new Microsoft.Win32.OpenFileDialog { Filter = T("dllFilter") + " (*.dll)|*.dll", CheckFileExists = true, Multiselect = true, Title = T("modsAdd").TrimEnd('…') };
        if (dialog.ShowDialog(this) == true) AddMods(dialog.FileNames);
    }
    void AddMods(IEnumerable<string> paths) {
        if (demo) return;
        if (playing) throw new Problem("whilePlaying");
        var refused = new List<string>(); var mods = new List<string>(); var hooks = new List<string>();
        Action<string,string> refuse = (name,why) => refused.Add(T("modsRefusal",name,T(why)));
        foreach (string path in paths.Select(Files.Full)) {
            string name = Path.GetFileName(path);
            if (!File.Exists(path) || !Mods.ValidName(name)) { refuse(name,Mods.Scripts(new[]{path}) ? "modsAsi" : "modsNotDll"); continue; }
            DllKind kind;
            try { kind = Mods.KindOf(path); }
            catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException)) throw; refused.Add(T("modsRefusal",name,Files.Reason(e))); continue; }
            if (kind == DllKind.Narrow || kind == DllKind.Wrong) refuse(name,kind == DllKind.Narrow ? "modsNarrow" : "modsBroken");
            else if (kind == DllKind.Hook && Preferences.HookPath(path)) hooks.Add(path);
            else mods.Add(path);
        }
        string folder = ModsFolder;
        Func<string,string> dest = path => Path.Combine(folder,Path.GetFileName(path));
        var same = mods.Where(p => File.Exists(dest(p)) && !Files.Names.Equals(p,dest(p))).Select(Path.GetFileName).ToList();
        Action add = delegate {
            var g = ModsGame;
            var names = new List<string>();
            if (mods.Count > 0) { Files.NoLinks(folder); Directory.CreateDirectory(folder); }
            try {
                foreach (string path in mods) {
                    string name = Path.GetFileName(path);
                    try { CopyMod(path,dest(path)); }
                    catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException)) throw; refused.Add(T("modsRefusal",name,Files.Reason(e))); continue; }
                    Mods.Toggle(ModList(g),name,true); names.Add(name);
                }
                foreach (string path in hooks) { Mods.ToggleHook(HookList(g),HooksOff(g),path,true); names.Add(Path.GetFileName(path)); }
            } finally { ModsChanged(); }
            if (names.Count > 0) Say(names.Count == 1 ? T("modsAdded",names[0]) : T("modsAddedMany",names.Count));
            if (refused.Count > 0) Toast(T("modsNotAdded"),String.Join("\n",refused),"error");
        };
        if (same.Count == 0) { add(); return; }
        Ask(T("modsReplaceTitle",locale.Listed(same.ToArray())),T("modsReplaceBody"),T("modsReplace"),add);
    }
    void CopyMod(string path,string to) {
        if (Files.Names.Equals(path,to)) return;
        string made = Files.Unique(Path.GetDirectoryName(to));
        try { File.Copy(path,made); PutMod(made,to); }
        finally { File.Delete(made); }
    }
    void PutMod(string from,string to) {
        string old = File.Exists(to) ? SetAside(to) : null;
        try { Files.Publish(from,to); }
        catch { if (old != null) File.Move(old,to); throw; }
    }
    void RemoveMod(GameEntry g,ModEntry mod) {
        if (playing) return;
        bool hook = mod.Name == mod.Path, aside = mod.Path != null && (!hook || !mod.Missing && Files.Names.Equals(Path.GetDirectoryName(mod.Path),ModsFolder));
        Ask(T("modsRemoveTitle",mod.File),T(aside ? "modsRemoveBody" : mod.Hook ? "modsHookRemoveBody" : "modsGoneRemoveBody"),T("modsRemove").TrimEnd('…'),delegate {
            if (demo) return;
            if (aside) SetAside(mod.Path);
            if (hook) {
                var lists = new List<List<string>> { HookList(g),HooksOff(g) };
                if (aside) { lists.Add(prefs.scriptHooks); lists.Add(prefs.scriptHooksOff); foreach (var other in prefs.library) { lists.Add(other.scriptHooks); lists.Add(other.scriptHooksOff); } }
                foreach (var list in lists) if (list != null) list.RemoveAll(p => Files.Names.Equals(p,mod.Path));
            }
            else {
                Mods.Toggle(prefs.mods,mod.Name,false);
                foreach (var other in prefs.library) if (other.mods != null) Mods.Toggle(other.mods,mod.Name,false);
            }
            ModsChanged();
        });
    }
    string SetAside(string path) {
        Directory.CreateDirectory(RemovedFolder);
        string dest = Path.Combine(RemovedFolder,Path.GetFileName(path));
        if (File.Exists(dest)) dest = Path.Combine(RemovedFolder,Path.GetFileNameWithoutExtension(path) + "-" + DateTime.Now.ToString("yyyyMMdd-HHmmss",CultureInfo.InvariantCulture) + ".dll");
        File.Move(path,dest);
        return dest;
    }
    void RestoreMod(ModFile file) {
        if (demo || playing) return;
        string dest = Path.Combine(ModsFolder,file.Name);
        Action back = delegate { PutMod(file.Path,dest); ModsChanged(); };
        if (File.Exists(dest)) Ask(T("modsReplaceTitle",file.Name),T("modsReplaceBody"),T("modsReplace"),back); else back();
    }
    void OpenModsFolder() {
        if (demo) return;
        string folder = ModsFolder;
        Files.NoLinks(folder); Directory.CreateDirectory(folder); Reveal(folder);
    }

    void WatchMods() {
        if (demo) return;
        if (modsCalm == null) {
            modsCalm = new DispatcherTimer(DispatcherPriority.Background,Dispatcher) { Interval = TimeSpan.FromMilliseconds(CalmMs) };
            modsCalm.Tick += delegate {
                if (working || RestingInGame || pageHeld > 0) return;
                modsCalm.Stop();
                if (OnModsTab) Guard(ModsChanged);
            };
            Closed += delegate { modsCalm.Stop(); Unwatch(ref modsWatch); };
        }
        modsWatch = Watch(modsWatch,Directory.Exists(ModsFolder) ? ModsFolder : Path.GetDirectoryName(ModsFolder),"*",false,path => {
            modsCalm.Stop(); modsCalm.Start();
        });
    }
}
}
