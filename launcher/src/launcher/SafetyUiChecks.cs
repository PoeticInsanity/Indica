// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

namespace Coroq {
internal sealed partial class Shell {
    internal static void SafetyUiChecks(string root,string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("safetyUi: " + what); };
        string baseDir = KeybindEditorChecks.Fresh(Path.Combine(root,"safety-ui"));
        string dir = Directory.CreateDirectory(Path.Combine(baseDir,"Roaming","Indica")).FullName;
        var game = new GameEntry { title = "Stand-in", path = Path.Combine(baseDir,"title.exe") };
        var prefs = new Preferences { onboarded = true, language = "fr", data = Path.Combine(baseDir,"data"), cache = Path.Combine(baseDir,"cache") };
        prefs.library.Add(game);
        prefs.mods.Add("kept.dll"); prefs.scriptHooks.Add(Path.Combine(dir,"kept.dll"));
        string gameHome = LaunchDefaults.TitleFolder(dir,game);
        Directory.CreateDirectory(gameHome);
        var shared = GraphicsSettings.Defaults(); shared.Language = "fr"; shared.Upscaler = "fsr"; shared.FrameGeneration = "2x"; shared.Save(dir,"launcher");
        var perGame = GraphicsSettings.Defaults(); perGame.Language = "fr"; perGame.Upscaler = "fsr"; perGame.FrameGeneration = "2x"; perGame.CrowdDensity = 80; perGame.Save(gameHome,"launcher");
        string sharedBefore = File.ReadAllText(GraphicsSettings.PathIn(dir)), gameBefore = File.ReadAllText(GraphicsSettings.PathIn(gameHome));
        var shell = new Shell(dir,prefs,false) { hardware = Hardware.Sample() };
        try {
            shell.page = "settings"; shell.section = "safety"; shell.lastPageFailure = null;
            shell.LayPage(new Size(1280,800));
            need(shell.lastPageFailure == null && shell.sectionHost != null,"the safety page builds" + (shell.lastPageFailure == null ? "" : ": " + shell.lastPageFailure));
            var texts = LogicalTexts(shell.sectionHost).ToList();
            var visibleButtons = LogicalAll<Button>(shell.sectionHost).Select(NameOf).Where(x => x != null).ToList();
            need(texts.Contains(shell.T("safeLaunch")) && texts.Contains(shell.T("safeLaunchHint")) && texts.Contains(shell.T("stockRepairGroup"))
                && visibleButtons.Contains(shell.T("stockRepairDo")) && visibleButtons.Contains(shell.T("stockRestoreDo")),
                "the safe launch switch and stock graphics repair controls are visible");
            need(texts.Contains(shell.T("stockTargetAll")) || LogicalAll<ComboBox>(shell.sectionHost).Any(b => NameOf(b) == shell.T("stockTarget")),"the graphics target control is visible");
            need(texts.Contains(shell.T("stockBackupNone")) && texts.Contains(shell.T("stockStatusReady")),"absent backups and status are shown gracefully");
            need((shell.prefs.mods.SequenceEqual(new[]{"kept.dll"}) && shell.prefs.scriptHooks.SequenceEqual(new[]{ Path.Combine(dir,"kept.dll") })),"safe launch keeps the stored lists");

            // safe launch toggle persists through Preferences and is off by default
            need(!new Preferences().safeLaunch && !Preferences.Load(dir).safeLaunch,"safe launch is off by default");
            var toggle = LogicalAll<CheckBox>(shell.sectionHost).Single(c => NameOf(c) == shell.T("safeLaunch"));
            toggle.IsChecked = true; toggle.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
            shell.SettingsSaved.GetAwaiter().GetResult();
            need(shell.prefs.safeLaunch && Preferences.Load(dir).safeLaunch && shell.prefs.mods.SequenceEqual(new[]{"kept.dll"}) && shell.prefs.scriptHooks.Contains(Path.Combine(dir,"kept.dll")),
                "the visible switch turns safe launch on, persists it and keeps mod and hook lists");
            shell.LayPage(new Size(1280,800));
            toggle = LogicalAll<CheckBox>(shell.sectionHost).Single(c => NameOf(c) == shell.T("safeLaunch"));
            need(toggle.IsChecked == true,"the switch shows the saved on state after redraw");
            toggle.IsChecked = false; toggle.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
            shell.SettingsSaved.GetAwaiter().GetResult();
            need(!Preferences.Load(dir).safeLaunch,"the visible switch turns safe launch off and persists it");

            // shared + all games repair asks first, Cancel changes nothing, confirm repairs with backups and language kept
            Action<Button> click = b => b.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
            Func<string,Button> rowButton = caption => LogicalAll<Button>(shell.sectionHost).First(b => NameOf(b) == caption);
            Func<string,Button> inAsk = caption => {
                var shade = shell.overlay.Children.OfType<Grid>().LastOrDefault();
                return shade == null ? null : LogicalAll<Button>(shade).FirstOrDefault(b => NameOf(b) == caption);
            };
            shell.LayPage(new Size(1280,800));
            click(rowButton(shell.T("stockRepairDo")));
            need(shell.overlay.Children.Count > 0 && inAsk(shell.T("stockRepairDo")) != null,"Repair asks for confirmation before overwriting");
            need(File.ReadAllText(GraphicsSettings.PathIn(dir)) == sharedBefore && File.ReadAllText(GraphicsSettings.PathIn(gameHome)) == gameBefore,"nothing changes while the confirmation is open");
            click(inAsk(shell.T("cancel")));
            need(shell.overlay.Children.Count == 0 && File.ReadAllText(GraphicsSettings.PathIn(dir)) == sharedBefore && File.ReadAllText(GraphicsSettings.PathIn(gameHome)) == gameBefore,
                "Cancel on the repair confirmation changes nothing");
            click(rowButton(shell.T("stockRepairDo")));
            click(inAsk(shell.T("stockRepairDo")));
            var toastTexts = LogicalTexts(shell.toastHost).ToList();
            shell.LayPage(new Size(1280,800));
            need(Safety.StockBackups(dir).Count == 1 && Safety.StockBackups(gameHome).Count == 1,"confirming Repair backs up the shared and game graphics files");
            var stockShared = GraphicsSettings.Load(dir); var stockGame = GraphicsSettings.Load(gameHome);
            need(stockShared.Language == "fr" && stockGame.Language == "fr" && stockShared.Upscaler == "dlss" && stockGame.Upscaler == "dlss" && stockGame.FrameGeneration == "off",
                "shared and all game graphics settings are repaired to stock defaults and keep the language");
            need(toastTexts.Contains(shell.T("stockRepairDone")) && !String.IsNullOrEmpty(shell.safetyResult),"result and backup status show in the toast and status notice (toasts: " + String.Join(" | ",toastTexts) + "; result: " + shell.safetyResult + ")");
            need(LogicalTexts(shell.sectionHost).Any(t => t != null && (t == Tied(shell.safetyResult) || t == shell.safetyResult || t.Contains(Tied(shell.T("stockRepairCount","2"))))),
                "the repair status row shows the result count and backup status (" + String.Join(" | ",LogicalTexts(shell.sectionHost).Where(x => x != null && x.Contains("2"))) + ")");
            need(LogicalTexts(shell.sectionHost).Contains(Tied(shell.T("stockBackupReady","2"))),"the all-games target shows the number of ready backups");

            // Restore all restores the latest backup across the shared home AND every game home with backups, consuming both
            click(rowButton(shell.T("stockRestoreDo")));
            need(inAsk(shell.T("stockRestoreDo")) != null,"Restore all asks for confirmation");
            click(inAsk(shell.T("stockRestoreDo")));
            var restoreAllToast = LogicalTexts(shell.toastHost).ToList();
            shell.LayPage(new Size(1280,800));
            need(File.ReadAllText(GraphicsSettings.PathIn(dir)) == sharedBefore && File.ReadAllText(GraphicsSettings.PathIn(gameHome)) == gameBefore,
                "Restore all restores the shared and the game's graphics from their latest backups");
            need(Safety.StockBackups(dir).Count == 0 && Safety.StockBackups(gameHome).Count == 0,"Restore all consumes both restored backups");
            need(shell.safetyResult == shell.T("stockRestoreCount","2") && restoreAllToast.Contains(shell.T("stockRestored")) && restoreAllToast.Contains(shell.T("stockRestoreCount","2")),
                "Restore all reports the restored count in the status and toast (" + shell.safetyResult + " / " + String.Join(" | ",restoreAllToast) + ")");
            need(LogicalTexts(shell.sectionHost).Any(t => t != null && (t == Tied(shell.safetyResult) || t == shell.safetyResult)),"the restore count is shown in the status row");

            // selected single game repair leaves the shared file alone
            shell.safetyTarget = 1; shell.RefreshSection(); shell.LayPage(new Size(1280,800));
            var targetBox = LogicalAll<ComboBox>(shell.sectionHost).First(b => NameOf(b) == shell.T("stockTarget"));
            var selectedItem = targetBox.SelectedItem as ComboBoxItem;
            need(selectedItem != null && Convert.ToString(selectedItem.Content) == "Stand-in","the selected game is shown as the target (" + (selectedItem == null ? "none" : Convert.ToString(selectedItem.Content)) + ")");
            string sharedAfterAll = File.ReadAllText(GraphicsSettings.PathIn(dir));
            var perGame2 = GraphicsSettings.Defaults(); perGame2.Language = "fr"; perGame2.Upscaler = "fsr"; perGame2.CrowdDensity = 80;
            perGame2.Save(gameHome,"launcher");
            click(rowButton(shell.T("stockRepairDo"))); click(inAsk(shell.T("stockRepairDo")));
            shell.LayPage(new Size(1280,800));
            need(File.ReadAllText(GraphicsSettings.PathIn(dir)) == sharedAfterAll && GraphicsSettings.Load(gameHome).Upscaler == "dlss" && Safety.StockBackups(gameHome).Count == 1,
                "a selected single game's repair changes only that game and keeps its backup");
            // restore latest backup for the selected single game
            var gameBackup = Safety.StockBackups(gameHome)[0];
            string backupText = File.ReadAllText(gameBackup);
            click(rowButton(shell.T("stockRestoreDo")));
            need(inAsk(shell.T("stockRestoreDo")) != null,"Restore asks for confirmation");
            click(inAsk(shell.T("stockRestoreDo")));
            shell.LayPage(new Size(1280,800));
            need(File.ReadAllText(GraphicsSettings.PathIn(gameHome)) == backupText && !File.Exists(gameBackup) && Safety.StockBackups(gameHome).Count == 0 && GraphicsSettings.Load(gameHome).Upscaler == "fsr",
                "confirming Restore puts the game's latest backup back and consumes it");
            need(File.ReadAllText(GraphicsSettings.PathIn(dir)) == sharedAfterAll,"restoring the single game leaves the shared file alone");

            // absent backup is refused gracefully without a confirmation or a file change
            shell.safetyTarget = 0; shell.RefreshSection(); shell.LayPage(new Size(1280,800));
            string sharedAfterRestore = File.ReadAllText(GraphicsSettings.PathIn(dir));
            int overlays = shell.overlay.Children.Count;
            click(rowButton(shell.T("stockRestoreDo")));
            var restoreNoneToast = LogicalTexts(shell.toastHost).ToList();
            shell.LayPage(new Size(1280,800));
            need(shell.overlay.Children.Count == overlays && shell.safetyResult == shell.T("stockRestoreNone") && File.ReadAllText(GraphicsSettings.PathIn(dir)) == sharedAfterRestore,
                "Restore with no backup refuses gracefully, asks nothing and changes no file");
            need(restoreNoneToast.Contains(shell.T("stockRestoreNone")),"absent backup shows an informational notice (" + String.Join(" | ",restoreNoneToast) + ")");

            // a selected game with no settings folder and no backup is handled gracefully too
            var extra = new GameEntry { title = "No Settings", path = Path.Combine(baseDir,"missing.exe") };
            shell.prefs.library.Add(extra);
            shell.safetyTarget = 2; shell.RefreshSection(); shell.LayPage(new Size(1280,800));
            click(rowButton(shell.T("stockRepairDo"))); click(inAsk(shell.T("stockRepairDo")));
            shell.LayPage(new Size(1280,800));
            need(shell.safetyResult == shell.T("stockNothingToRepair"),"repairing a target with no graphics file reports nothing to repair");
            shell.safetyTarget = 2; shell.RefreshSection(); shell.LayPage(new Size(1280,800));
            int before = shell.overlay.Children.Count;
            click(rowButton(shell.T("stockRestoreDo")));
            need(shell.overlay.Children.Count == before && shell.safetyResult == shell.T("stockRestoreNone"),"restoring a target with no backup is refused gracefully");

            // partial failure: one target's restore fails while the other targets are restored and their backups consumed
            shell.safetyTarget = 0; shell.RefreshSection(); shell.LayPage(new Size(1280,800));
            var repaired = Safety.RepairStockGraphics(dir,shell.prefs);
            need(repaired.Count >= 2 && Safety.StockBackups(dir).Count == 1 && Safety.StockBackups(gameHome).Count == 1,"repair prepares shared and game backups for the partial restore test");
            string brokenHome = Path.Combine(dir,"games","broken");
            Directory.CreateDirectory(brokenHome);
            File.Copy(Safety.StockBackups(dir)[0],Path.Combine(brokenHome,"graphics.json.stock-backup-20990101-000000"),false);
            Directory.CreateDirectory(GraphicsSettings.PathIn(brokenHome));
            shell.safetyTarget = 0; shell.RefreshSection(); shell.LayPage(new Size(1280,800));
            click(rowButton(shell.T("stockRestoreDo")));
            need(inAsk(shell.T("stockRestoreDo")) != null,"Restore all asks when a target has backups");
            click(inAsk(shell.T("stockRestoreDo")));
            var partialToast = LogicalTexts(shell.toastHost).ToList();
            shell.LayPage(new Size(1280,800));
            need(shell.safetyResult == shell.T("stockRestorePartial","2","1") && partialToast.Contains(shell.T("stockRestorePartial","2","1")),
                "partial restore reports restored and failed counts in status and toast (" + shell.safetyResult + " / " + String.Join(" | ",partialToast) + ")");
            need(Safety.StockBackups(dir).Count == 0 && Safety.StockBackups(gameHome).Count == 0 && Safety.StockBackups(brokenHome).Count == 1,
                "partial restore consumes the restored backups and keeps the failed target's backup");
        } finally { shell.Close(); }
        Console.WriteLine("safetyUi: visible safe-launch switch bound to prefs.safeLaunch and persisted (off by default, lists kept); visible stock graphics repair for shared/all and a selected game, confirmation and Cancel, exact backups, language kept; Restore all restores shared and every game with backups and consumes each backup; selected-game restore; partial restore reports restored/failed counts; absent backup refusal; status/toast notices, all in 9 languages with the settings page checks");
    }
}
}
