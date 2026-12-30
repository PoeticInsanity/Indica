// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Threading;

namespace Coroq {
internal sealed partial class Shell {
    static readonly string[] ModShots = {"mods","mods-game","mods-empty","mods-drop","details-mods-menu","details-mods-removed","details-mods-refused"};
    const string ScreenshotsShot = "details-saves-shots";
    static readonly string[] SavesShots = {"details-saves","details-saves-menu","details-saves-restore","details-saves-delete","details-saves-copy-menu","details-saves-copy-delete","details-saves-replace","details-saves-refused","details-saves-empty",
        "details-profiles","details-profile-new","details-profile-switch","details-start-points","details-start-open","details-start-save"};
    static readonly string[] ForeignShots = {"details-saves-foreign","details-foreign-ask","details-foreign-strip"};
    static readonly string[] LibraryShots = {"library-add","empty-library","drop","ask-remove"};
    static readonly string[] SetupShots = {"setup-welcome","setup-import","setup-game","setup-game-error","setup-game-added","setup-pc","setup-look","setup-shaders","setup-folders","setup-running","setup-paused","setup-stopped","setup-ready"};
    bool demoSavesEmpty;

    partial void StartShots(List<string> names) {
        names.AddRange(ModShots);
        names.AddRange(SavesShots); names.AddRange(ForeignShots); names.Add(ScreenshotsShot);
        names.AddRange(LibraryShots);
        names.AddRange(SetupShots);
    }
    partial void StartShot(string shot,bool drawn) {
        if (drawn) { root.Measure(WindowSize); root.Arrange(new Rect(WindowSize)); root.UpdateLayout(); }
        if (ModShots.Contains(shot)) ModShot(shot,drawn);
        if (SavesShots.Contains(shot) || ForeignShots.Contains(shot) || shot == ScreenshotsShot) SaveShot(shot,drawn);
        if (LibraryShots.Contains(shot)) LibraryShot(shot,drawn);
        if (SetupShots.Contains(shot)) SetupShot(shot,drawn);
    }
    void ModShot(string shot,bool drawn) {
        if (!drawn) {
            current = prefs.library[shot == "mods-game" ? 1 : 0]; page = "details"; detailsTab = "mods";
            demoModsEmpty = shot == "mods-empty"; removedOpen = shot == "details-mods-removed";
            if (demoModsEmpty) { prefs.mods.Clear(); prefs.scriptHooks.Clear(); }
            if (shot == "mods-game") {
                current.ownMods = true; current.mods = new List<string> { "photo-filters.dll","free-camera.dll" }; current.scriptHooks = new List<string>(prefs.scriptHooks); current.scriptHooksOff = new List<string>();
            }
            return;
        }
        Func<string,Button> named = name => Below<Button>(stage).First(b => NameOf(b).StartsWith(name + ", ",StringComparison.Ordinal));
        if (shot == "details-mods-menu") OpenMenu(named(T("more")),true,ModMenu(current,ModEntries(current)[0]));
        if (shot == "details-mods-removed") ScrollToShow(named(T("modsRestore")));
        if (shot == "mods-drop") DropOverlay(true);
        if (shot == "details-mods-refused") Toast(T("modsNotAdded"),T("modsRefusal","camera.asi",T("modsAsi","ScriptHook")),"error");
    }
    void SaveShot(string shot,bool drawn) {
        if (!drawn) {
            page = "details"; current = prefs.library[0]; detailsTab = shot == "details-foreign-strip" ? "overview" : "saves";
            demoForeign = ForeignShots.Contains(shot); demoSavesEmpty = shot == "details-saves-empty";
            return;
        }
        demoSavesEmpty = false;
        if (shot == ScreenshotsShot) ShotScrollTo(shotGrid);
        if (shot.StartsWith("details-profile",StringComparison.Ordinal)) { ShotScrollTo(profilesList); ((ListBoxItem)profilesList.Items[1]).IsSelected = true; }
        if (shot.StartsWith("details-start",StringComparison.Ordinal)) { ShotScrollTo(startPointsList); ((ListBoxItem)startPointsList.Items[2]).IsSelected = true; }
        var files = saveFilesList == null ? new List<ActItem>() : saveFilesList.Items.Cast<ActItem>().ToList();
        if (shot == "details-saves-menu") RowMenu(files[2],Below<Button>(files[2]).Last());
        if (shot == "details-saves-restore") { var copy = (ActItem)historyList.Items[1]; copy.IsSelected = true; copy.Act(); }
        if (shot == "details-saves-copy-menu") { var copy = (ActItem)historyList.Items[2]; RowMenu(copy,Below<Button>(copy).Last()); }
        if (shot == "details-saves-copy-delete") DeleteCopy((Snapshot)((ListBoxItem)historyList.Items[2]).Tag);
        if (shot == "details-saves-delete") { files[2].IsSelected = true; DeleteSaves(); }
        if (shot == "details-saves-replace") Ask(T("saveReplaceMany",2),T("saveReplaceBody"),T("saveReplace"),delegate {});
        if (shot == "details-saves-refused") Toast(T("saveRefused"),locale.Error(new Problem("saveSignature","SLOT0003")),"error");
        if (shot == "details-foreign-ask") AskImport(T("foreignAsk","Portable 0.6.2"),T("foreignAskBody"),T("foreignTakeAll"),"Portable 0.6.2",DemoPlan(),delegate {});
        if (shot == "details-profile-new") NewProfile();
        if (shot == "details-profile-switch") ((ActItem)profilesList.Items[1]).Act();
        if (shot == "details-start-open") ((ActItem)startPointsList.Items[2]).Act();
        if (shot == "details-start-save") NewStartPoint(null);
    }
    void LibraryShot(string shot,bool drawn) {
        if (!drawn) {
            page = "library";
            if (shot == "empty-library") { prefs.library.Clear(); current = null; }
            return;
        }
        if (shot == "library-add") AddGamesDialog();
        if (shot == "drop") DropOverlay(true);
        if (shot == "ask-remove") Remove(prefs.library[0]);
    }
    void SetupShot(string shot,bool drawn) {
        if (drawn) { if (shot == "setup-game-error") Dispatcher.Invoke(new Action(delegate {}),DispatcherPriority.Background); return; }
        page = "setup"; setupError = setupPicked = null; setupGame = null; setupReached = 0; setupFolders = false; demoImport = shot == "setup-import" ? new Problem("kelvaroqImportOpen") : null;
        string step = shot == "setup-welcome" || shot == "setup-import" ? "welcome" : shot.StartsWith("setup-game",StringComparison.Ordinal) ? "game" : shot == "setup-pc" ? "pc" : shot == "setup-look" ? "look" : "shaders";
        bool chosen = step != "welcome" && (step != "game" || shot == "setup-game-added");
        if (chosen) { setupGame = current = prefs.library[0]; setupGame.lastPlayed = 0; prefs.library.RemoveRange(1,prefs.library.Count - 1); }
        else { prefs.library.Clear(); current = null; }
        if (shot == "setup-game-error") { setupError = T("pcVersion"); setupPicked = @"C:\Games\Glass Meridian PC"; }
        setupStep = setupReached = SetupIndex(step);
        setupFolders = shot == "setup-folders";
        if (shot == "setup-shaders" || setupFolders) setupGame.shaders = "needed";
        if (shot == "setup-paused" || shot == "setup-stopped") {
            setupGame.shaders = "needed"; setupGame.prepared = setupGame.pipelines / 3;
            if (shot == "setup-paused") setupGame.prepPaused = true; else prepFailures[setupGame] = T("warmupFailed");
        }
        if (shot == "setup-running") {
            setupGame.shaders = "needed"; warmGame = setupGame; warmScoped = true; warmValue = new WarmupProgress { Done = 1950, Total = 5792 };
            warmStart = Demo.Clock.AddSeconds(-60); warmClock = new WarmClock(); warmClock.Add(20,650); warmClock.Add(60,1950);
        }
    }
}
}
