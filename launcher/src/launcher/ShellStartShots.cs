// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    const string ScreenshotsShot = "details-saves-shots";
    static readonly string[] SavesShots = {"details-saves","details-saves-menu","details-saves-restore","details-saves-delete","details-saves-replace","details-saves-refused","details-saves-empty",
        "details-profiles","details-profile-new","details-profile-switch","details-start-points","details-start-open","details-start-save"};
    static readonly string[] ForeignShots = {"details-saves-foreign","details-foreign-ask","details-foreign-strip"};
    bool demoSavesEmpty;

    partial void StartShots(List<string> names) {
        names.AddRange(SavesShots); names.AddRange(ForeignShots); names.Add(ScreenshotsShot);
    }
    partial void StartShot(string shot,bool drawn) {
        if (drawn) { root.Measure(view); root.Arrange(new Rect(view)); root.UpdateLayout(); }
        if (SavesShots.Contains(shot) || ForeignShots.Contains(shot) || shot == ScreenshotsShot) SaveShot(shot,drawn);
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
        if (shot == "details-saves-restore") ((ActItem)historyList.Items[1]).Act();
        if (shot == "details-saves-delete") { files[2].IsSelected = true; DeleteSaves(); }
        if (shot == "details-saves-replace") Ask(T("saveReplaceMany",2),T("saveReplaceBody"),T("saveReplace"),delegate {});
        if (shot == "details-saves-refused") Toast(T("saveRefused"),locale.Error(new Problem("saveSignature","SLOT0003")),"error");
        if (shot == "details-foreign-ask") Ask(T("foreignAsk","Portable 0.6.2"),T("foreignAskBody") + "\n" + T("foreignNewerOne"),T("foreignImport"),delegate {});
        if (shot == "details-profile-new") NewProfile();
        if (shot == "details-profile-switch") ((ActItem)profilesList.Items[1]).Act();
        if (shot == "details-start-open") ((ActItem)startPointsList.Items[1]).Act();
        if (shot == "details-start-save") NewStartPoint(null);
    }
    void SavesShot(string shot) {}
    void ForeignShot(string shot) {}
    void ScreenshotsShotTaken(string shot) {}
}
}
