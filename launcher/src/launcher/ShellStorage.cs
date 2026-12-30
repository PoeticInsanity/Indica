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
using System.Windows.Documents;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    void StorageSection(Panel panel) {
        ShaderRows(panel);
        bool folders = demo || Product.Enabled("COROQ_LAUNCHER_STORAGE"), copies = demo || Product.Enabled("COROQ_SAVE_HISTORY");
        DiskRows(panel,folders,copies);
        if (!copies) return;
        var list = RowGroup(panel,T("retention"));
        CountRow(list,"recent",new[]{ 4,8,16,32,64,100 },prefs.recent,n => prefs.recent = n);
        CountRow(list,"days",new[]{ 0,7,14,30,90,365 },prefs.days,n => prefs.days = n);
        SaveCopyRow(list);
    }

    void ShaderRows(Panel panel) {
        var list = RowGroup(panel,T("shaders"));
        RowView level = null, pace = null;
        Action say = delegate {
            level.Note.Text = T(CompleteChosen ? "levelCompleteNote" : "levelEssentialNote");
            pace.Note.Text = PaceNote();
        };
        level = SettingLine(list,T("prepLevel"),Segmented(T("prepLevel"),new[]{T("levelEssential"),T("levelComplete")},CompleteChosen ? 1 : 0,
            i => { SetPrepLevel(i == 1); say(); },notes:LevelNotes(),again:i => { if (i == 1) KeepComplete(); }),T(CompleteChosen ? "levelCompleteNote" : "levelEssentialNote"));
        pace = SettingLine(list,T("warmMode"),Segmented(T("warmMode"),new[]{T("warmModeGentle"),T("warmModeQuiet"),T("warmModeFast")},
            Math.Max(0,Array.IndexOf(Precompile.Intensities,Precompile.Intensity(prefs.warmMode))),
            i => { prefs.warmMode = Precompile.Intensities[i]; Persist(); Guard(IntensityChanged); say(); },Precompile.QuietForced != "1"),PaceNote());
        SettingLine(list,T("preload"),Switch(T("preload"),prefs.preload && Product.PreloadAllowed,Product.PreloadAllowed,on => { prefs.preload = on; Persist(); }),T("preloadHint"));
        AllShadersRow(list);
    }
    string PaceNote() {
        int all = Environment.ProcessorCount, used = ShaderPace.Threads(Precompile.Intensity(prefs.warmMode),all);
        return used >= all ? T("paceAll",all) : T("paceSome",used,all);
    }
    void AllShadersRow(Panel list) {
        if (prefs.library.Count == 0 || !(demo || Precompile.Available)) return;
        var prepare = RowButton(T("warmAll"),PrepareAllShaders);
        var pause = RowButton(T("pause"),PauseAllShaders);
        prepare.IsEnabled = !working; WhilePlaying(prepare);
        var both = new Grid { Tag = BesideTag }; both.Children.Add(prepare); both.Children.Add(pause);
        prepare.HorizontalAlignment = pause.HorizontalAlignment = HorizontalAlignment.Right;
        var row = SettingLine(list,T("shadersEveryGame"),both," ");
        Action paint = delegate {
            var states = prefs.library.Select(ShadersOf).ToList();
            bool busy = ShaderQueue().Count > 0;
            bool left = states.Any(s => s.Offers(ShaderAct.Prepare) || s.Offers(ShaderAct.PrepareRest) || s.Offers(ShaderAct.Resume) || s.Offers(ShaderAct.Retry));
            row.Note.Text = T("preparedOf",states.Count(s => s.EssentialReady),states.Count);
            prepare.Visibility = !busy && left ? Visibility.Visible : Visibility.Collapsed;
            pause.Visibility = busy ? Visibility.Visible : Visibility.Collapsed;
        };
        paint();
        Action<ShaderState> changed = s => Guard(paint);
        WhileShown(row.Host,delegate { ShadersChanged += changed; },delegate { ShadersChanged -= changed; });
    }

    internal static string ScreenshotsFolder() {
        string asked = Environment.GetEnvironmentVariable("COROQ_SCREENSHOTS");
        if (!String.IsNullOrWhiteSpace(asked)) return asked.Trim();
        if (PortableMode.On) return Path.Combine(PortableMode.Root,"Screenshots");
        return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.MyPictures,Environment.SpecialFolderOption.DoNotVerify),"Indica");
    }
    internal static List<StoreClean.Kind> DemoDiskUse() {
        Func<string,long,long,StoreClean.Kind> kind = (k,bytes,free) => new StoreClean.Kind { Key = k, Bytes = bytes, Freeable = free, Measured = true };
        return new List<StoreClean.Kind> { kind("shaders",4402L << 20,0), kind("oldShaders",3820L << 20,3820L << 20), kind("updates",181L << 20,172L << 20),
            kind("logs",46L << 20,0), kind("benches",612L << 20,95L << 20), kind("saves",3L << 20,0), kind("install",432L << 20,0) };
    }
    static long LooseSize(string folder) {
        long n = 0;
        if (!Directory.Exists(folder)) return n;
        foreach (var file in new DirectoryInfo(folder).EnumerateFiles("*",SearchOption.AllDirectories)) n += file.Length;
        return n;
    }
    internal List<StoreClean.Kind> diskUse;
    internal Button diskClean;
    async void DiskRows(Panel panel,bool folders,bool history) {
        var sizes = new Dictionary<string,TextBlock>();
        var list = RowGroup(panel,T("storageFolders"));
        Grid.SetIsSharedSizeScope(list,true);
        string pictures = ScreenshotsFolder();
        FolderRow(list,sizes,"shaders",prefs.cache,@"C:\Indica\cache",folders ? (Action)delegate { MoveStorage(true); } : null,
            delegate { return GameEntry.Consoles.Where(c => demo || Engine.CacheUsed(prefs.ActiveCache,c)).Select(c => Danger(T("deleteShadersOf",ConsoleName(c)),delegate { AskClearConsole(c); },ShadersHeld)).ToArray(); });
        FolderRow(list,sizes,"saves",prefs.ActiveData,@"C:\Indica\data",folders && PlayerProfiles.InUse(prefs) == null ? (Action)delegate { MoveStorage(false); } : null,
            history ? (Func<MenuEntry[]>)delegate { return new[]{ Danger(T("clearData"),AskClearData) }; } : null);
        FolderRow(list,sizes,"screenshots",pictures,@"%USERPROFILE%\Pictures\Indica");
        FolderRow(list,sizes,"benches",Benchmark.Runs(home),@"%APPDATA%\Indica\benchmarks");
        FolderRow(list,sizes,"logs",home,@"%APPDATA%\Indica",null,delegate { return new[]{ Danger(T("clearLogs"),AskClearLogs) }; });
        FolderRow(list,sizes,"install",Product.Base,@"C:\Program Files\Indica");
        PortableRow(list);

        var tidy = RowGroup(panel,T("diskCleanTitle"));
        var places = demo ? null : StoreClean.Places.Of(prefs,home);
        long freeable = 0;
        var clean = RowButton(T("diskClean"),delegate {
            if (demo) return;
            Ask(T("diskCleanTitle"),T("diskCleanConfirm",Size(freeable)),T("diskCleanTitle"),delegate { CleanDisk(places); },true);
        });
        clean.Visibility = Visibility.Collapsed;
        diskClean = clean;
        var unneeded = SettingLine(tidy,T("diskUnneeded"),clean,"\u2026");
        if (NvidiaPc) DriverCacheRow(tidy);

        List<StoreClean.Kind> kinds;
        long shots = -1;
        Func<List<StoreClean.Kind>> measure = delegate {
            try { shots = demo ? 187L << 20 : LooseSize(pictures); }
            catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
            return demo ? DemoDiskUse() : StoreClean.Measure(places,DateTime.UtcNow);
        };
        try { kinds = demo || Motion.Still ? measure() : await Task.Run(measure); }
        catch (Exception ex) {
            if (ex is OutOfMemoryException) throw;
            foreach (var size in sizes.Values) size.Text = "\u2014";
            unneeded.Note.Text = locale.Error(ex);
            return;
        }
        diskUse = kinds;
        Func<string,StoreClean.Kind> of = key => kinds.First(k => k.Key == key);
        foreach (var pair in sizes) {
            long bytes = pair.Key == "screenshots" ? shots : !of(pair.Key).Measured ? -1 : of(pair.Key).Bytes + (pair.Key == "shaders" ? of("oldShaders").Bytes : 0);
            pair.Value.Text = bytes < 0 ? "\u2014" : Size(bytes);
        }
        freeable = kinds.Sum(k => k.Freeable);
        unneeded.Note.Text = freeable > 0 ? String.Join("\n",kinds.Where(k => k.Freeable > 0).Select(k => T("diskPart",T("diskUse." + k.Key),Size(k.Freeable)))) : T("diskNothing");
        clean.Visibility = freeable > 0 ? Visibility.Visible : Visibility.Collapsed;
        WhilePlaying(clean);
    }
    bool ShadersHeld { get { return playing || working || warmGame != null || warmQueue.Count > 0; } }
    MenuEntry Danger(string label,Action act,bool held = false) {
        return new MenuEntry("trash",label,act) { Danger = true, Off = held ? T("savesHeld") : playing || working ? T("whilePlaying") : null };
    }
    void FolderRow(Panel list,Dictionary<string,TextBlock> sizes,string kind,string path,string sample,Action move = null,Func<MenuEntry[]> more = null) {
        string label = T(kind == "screenshots" ? kind : "diskUse." + kind);
        var size = Words("\u2026",13,18,P("Muted")); size.FontFamily = Mono; size.TextAlignment = TextAlignment.Right;
        sizes[kind] = size;
        var open = Btn("",delegate {
            if (demo) return;
            Directory.CreateDirectory(path);
            Reveal(path);
        },"IconStyle",Icons.Of("folder-open"));
        open.ToolTip = T("open"); AutomationProperties.SetName(open,T("open") + ", " + label);
        Button shift = null, menu = null;
        if (move != null) {
            shift = RowButton(T("move"),move);
            WhilePlaying(shift); AutomationProperties.SetName(shift,T("move").TrimEnd('\u2026') + ", " + label);
        }
        if (more != null) {
            menu = MoreButton(Tokens.Number("control.small")); AutomationProperties.SetName(menu,T("more") + ", " + label);
            menu.Click += delegate { Guard(delegate { var entries = more(); if (entries.Length > 0) OpenMenu(menu,true,entries); }); };
            if (more().Length == 0) menu.Visibility = Visibility.Hidden;
        }
        SettingLine(list,label,InColumns("folder",size,open,shift,menu),demo ? sample : Product.Shown(path));
    }
    void AskClearConsole(string console) {
        if (demo || ShadersHeld) return;
        string cache = prefs.ActiveCache;
        Ask(T("deleteShadersOf",ConsoleName(console)).TrimEnd('\u2026'),T("confirmClearConsole",ConsoleName(console)),T("delete"),delegate {
            if (ShadersHeld) { Toast(T("savesHeld"),null,"info"); return; }
            Work(() => Task.Run(delegate { Files.ClearConsoleCache(cache,console); }),T("busy"),delegate {
                foreach (var g in prefs.library) g.Forget(console);
                Persist(); SayShaders();
            },null,T("shadersDeleted",ConsoleName(console)));
        },true);
    }
    void AskClearData() {
        if (demo || working) return;
        string title = T("clearData").TrimEnd('\u2026');
        Ask(title,T("confirmData"),title,delegate { Work(() => Task.Run(delegate { Archives.ClearData(prefs,history,BuildId); }),T("busy"),null,null,T("dataDeleted")); },true);
    }
    void AskClearLogs() {
        if (demo || working) return;
        Ask(T("clearLogs").TrimEnd('\u2026'),T("confirmClearLogs"),T("delete"),delegate {
            int removed = 0;
            Work(() => Task.Run(delegate { removed = LogFiles.Clear(home); }),null,null,delegate { Toast(T("logsCleared",removed),null,"success"); });
        },true);
    }

    internal async void CleanDisk(StoreClean.Places places) {
        if (demo || working) return;
        Func<bool> busy = () => playing || warmGame != null || (EnginePidsProbe != null ? EnginePidsProbe() : Product.EnginePids()).Any();
        if (busy()) { Toast(T("diskCleanTitle"),T("whilePlaying"),"info"); return; }
        string cache = prefs.ActiveCache, failure = null;
        bool deleting = oldCacheDeleting;
        long freed = 0;
        working = true; SetBusy(true,T("busy"));
        try {
            await Task.Run(delegate {
                var done = StoreClean.Run(places,busy,DateTime.UtcNow,line => { if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,line); });
                freed = done.Bytes;
                if (done.Busy || deleting || StoreClean.Updating(places.Updates)) return;
                long old = CacheKeeper.OldSize(cache);
                if (old <= 0) return;
                CacheKeeper.DeleteOld(cache);
                freed += old;
                if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Storage: old shaders deleted on the player's request (" + (old >> 20) + " MB)");
            });
        } catch (Exception ex) { if (ex is OutOfMemoryException) throw; failure = locale.Error(ex); }
        finally { working = false; SetBusy(false,null); }
        cleaned = freed;
        RefreshSection();
        if (failure != null) Toast(T("failedTitle"),failure,"error");
        else Toast(T("diskFreed",Size(freed)),null,"success");
    }
    internal long cleaned = -1;

    void CountRow(Panel list,string key,int[] offered,int now,Action<int> taken) {
        var values = offered.Concat(new[]{ now }).Distinct().OrderBy(n => n).ToArray();
        SettingLine(list,T(key),Dropdown(T(key),values.Select(n => n == 0 ? T("none") : n.ToString(locale.Culture)).ToArray(),Array.IndexOf(values,now),i => { taken(values[i]); Persist(); }));
    }
    void SaveCopyRow(Panel list) {
        string folder = prefs.saveCopy;
        bool on = !String.IsNullOrEmpty(folder);
        var choose = RowButton(T(on ? "saveCopyChange" : "saveCopyChoose"),delegate {
            if (demo) return;
            string chosen = FolderPicker.Show(this,T("saveCopy"),on ? folder : null);
            if (chosen == null) return;
            TakeSaveCopy(chosen); RefreshSection();
        });
        var stop = on ? RowButton(T("saveCopyOff"),delegate { prefs.saveCopy = null; Persist(); RefreshSection(); }) : null;
        SettingLine(list,T("saveCopy"),on ? (UIElement)Beside(choose,stop) : choose,on ? Product.Shown(folder) : T("saveCopyHint"));
    }
    void TakeSaveCopy(string chosen) {
        string full = Files.Full(chosen);
        foreach (string path in new[]{prefs.ActiveData,prefs.ActiveCache,history,home}) Files.Separate(full,path);
        Files.Probe(full,"destinationUnwritable");
        prefs.saveCopy = full; Persist();
    }
    Border missedToast;
    void SayMissedCopies(Dictionary<string,Exception> missed) {
        if (missed.Count == 0) return;
        if (missedToast != null) Dismiss(missedToast);
        missedToast = Toast(T("savesNotCopied"),String.Join("\n",missed.Select(m => m.Value is Problem ? locale.Error(m.Value)
            : m.Key == "saveCopy" ? T("destinationUnwritable",Product.Shown(prefs.saveCopy),Files.Reason(m.Value)) : Files.Reason(m.Value)).Distinct()),"error",null,true);
    }

    void MoveStorage(bool cache,Action after = null) {
        if (demo) return;
        string chosen = FolderPicker.Show(this,T("chooseDestination"),null);
        if (chosen == null) return;
        if (StorageChoice.Enabled && (working || playing || warmGame != null || warmQueue.Count > 0)) throw new Problem("storageBusy");
        var original = prefs;
        var next = StorageChoice.Select(original,home,chosen,cache);
        string dest = cache ? next.cache : next.data;
        var reporter = Progressing(T("move").TrimEnd('\u2026'));
        Work(async delegate {
            if (StoreClean.Enabled) await Task.Run(() => Relocation.Room(cache ? prefs.cache : prefs.data,dest,FormerFolders.Free));
            await Task.Run(() => Relocation.Move(cache ? prefs.cache : prefs.data,dest,reporter.Report,useNew => {
                var selected = useNew ? next : original;
                selected.library = original.library;
                WriteSettings(selected).GetAwaiter().GetResult(); prefs = selected;
            }));
        },T("busy"),after,null,T("formerMoved",Product.Shown(dest)));
    }
    IProgress<int> Progressing(string label) {
        return new System.Progress<int>(v => {
            if (busyText != null) busyText.Text = label + " " + Percent(v);
            if (busyFill != null) Motion.To(busyFill,ScaleTransform.ScaleXProperty,v / 100.0,200);
        });
    }
    void MoveFormerFolders() {
        if (demo || !Product.Enabled("COROQ_LAUNCHER_STORAGE")) return;
        List<FormerFolders.Outcome> outcomes = null;
        QueueSettings(() => outcomes = FormerFolders.Run(prefs,home,Product.Local,
            () => playing || working || warmGame != null || (EngineRunningProbe != null ? EngineRunningProbe() : Product.Engines() != EngineState.None),
            FormerFolders.SameDisk,FormerFolders.Free,DateTime.Now)).GetAwaiter().GetResult();
        if (outcomes.Count > 0 && CliRun == null) Loaded += delegate { Guard(delegate { FormerNotice(outcomes); }); };
    }
    void FormerNotice(List<FormerFolders.Outcome> outcomes) {
        var moved = outcomes.Where(o => o.Result == "moved" || o.Result == "merged").ToList();
        if (moved.Count > 0) {
            string body = T("formerMoved",Listed(moved.Select(o => Product.Shown(o.To))));
            string backup = moved.Select(o => o.Backup).FirstOrDefault(b => b != null);
            if (backup != null) body += "\n" + T("formerSaves",Product.Shown(backup));
            Toast(T("formerMovedTitle"),body,"success");
        }
        var kept = outcomes.Where(o => o.Result == "kept").ToList();
        foreach (var disk in kept.Where(o => FormerBecause(o,"formerNoRoom")).GroupBy(o => Path.GetPathRoot(o.To).TrimEnd('\\'),StringComparer.OrdinalIgnoreCase))
            Toast(T("formerNoRoom",disk.Key,Size(disk.Sum(o => o.Need))),null,"info");
        var taken = kept.Where(o => FormerBecause(o,"formerTaken")).Select(o => Product.Shown(o.To)).ToList();
        if (taken.Count > 0) Toast(T("formerTaken",Listed(taken)),null,"info");
        foreach (string reason in kept.Where(o => !FormerBecause(o,"formerNoRoom") && !FormerBecause(o,"formerTaken")).Select(o => FormerReason(o.Error)).Distinct())
            Toast(T("formerFailed",reason),null,"info");
    }
    static bool FormerBecause(FormerFolders.Outcome o,string key) { var p = o.Error as Problem; return p != null && p.Message == key; }
    string FormerReason(Exception e) { return (e is Problem ? locale.Error(e) : Files.Reason(e)).Replace("\r"," ").Replace("\n"," ").Trim().TrimEnd('.'); }
}
}
