// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class SafetyChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("safeModes: " + what); }
    internal static void Run(string root) {
        string baseDir = Path.Combine(root,"safety"), home = Path.Combine(baseDir,"home");
        Directory.CreateDirectory(home);
        var prefs = new Preferences { onboarded = true, language = "fr", data = Path.Combine(baseDir,"data"), cache = Path.Combine(baseDir,"cache") };
        Need(!new Preferences().safeLaunch,"safe launch mode is off by default");
        prefs.safeLaunch = true; prefs.Write(home);
        Need(Preferences.Load(home).safeLaunch,"safe launch mode round-trips through settings");
        prefs.safeLaunch = false; prefs.Write(home);
        Need(!Preferences.Load(home).safeLaunch,"safe launch mode turns off and round-trips");

        var game = new GameEntry { path = Path.Combine(baseDir,"title","title.exe"), title = "Title" };
        prefs.library.Add(game);
        string gameHome = Path.Combine(home,"games",Shell.TitleKey(game));
        Directory.CreateDirectory(gameHome);
        var customShared = GraphicsSettings.Defaults();
        customShared.Language = "fr"; customShared.Upscaler = "fsr"; customShared.DlssMode = "dlaa"; customShared.FrameGeneration = "2x";
        customShared.CrowdDensity = 50; customShared.TextureDetail = 2; customShared.Resolution = "2560x1440"; customShared.SetTitleChoice("gamma","12"); customShared.SetAudio("volume",40);
        customShared.Save(home,"launcher");
        var customGame = GraphicsSettings.Defaults();
        customGame.Language = "fr"; customGame.Upscaler = "fsr"; customGame.FrameGeneration = "2x"; customGame.CrowdDensity = 80; customGame.SetTitleChoice("gamma","12"); customGame.Save(gameHome,"launcher");
        string oldShared = File.ReadAllText(GraphicsSettings.PathIn(home)), oldGame = File.ReadAllText(GraphicsSettings.PathIn(gameHome));

        var repaired = Safety.RepairStockGraphics(home,prefs);
        Need(repaired.Count == 2 && repaired.Any(r => r.SettingsHome == home) && repaired.Any(r => r.SettingsHome == gameHome),"repair covers the shared file and the game's file (" + repaired.Count + ")");
        foreach (var result in repaired) {
            Need(result.Backup != null && File.Exists(result.Backup) && result.Backup.StartsWith(result.SettingsHome,StringComparison.OrdinalIgnoreCase),"a backup is kept beside each repaired file (" + result.Backup + ")");
            var stock = GraphicsSettings.Load(result.SettingsHome);
            Need(stock.Exists && stock.HasLanguage && stock.Language == "fr","stock file keeps the language (" + stock.Language + ")");
            Need(stock.Upscaler == "dlss" && stock.DlssMode == "quality" && stock.FrameGeneration == "off" && stock.Reflex == "on" && stock.RayTracingMode == null && stock.Resolution == null,
                "stock values are back (" + stock.Upscaler + ", " + stock.DlssMode + ", " + stock.FrameGeneration + ", " + stock.Resolution + ")");
            Need(stock.TitleSettings.Count == 0 && stock.AudioValue("volume") == null && stock.DisplayValue("mode") == null,"title, audio and display overrides are cleared");
            string text = File.ReadAllText(GraphicsSettings.PathIn(result.SettingsHome));
            Need(!text.Contains("\"preset\"") && !text.Contains("\"custom\"") && !text.Contains("gamma") && !text.Contains("fsr"),"no preset record, custom block or old tweak remains");
        }
        Need(File.ReadAllText(repaired.First(r => r.SettingsHome == home).Backup) == oldShared && File.ReadAllText(repaired.First(r => r.SettingsHome == gameHome).Backup) == oldGame,
            "backups hold the exact previous files");
        Need(File.Exists(GraphicsSettings.PathIn(gameHome)) && GraphicsSettings.Load(gameHome).CrowdDensity == new GraphicsSettings().CrowdDensity,"the game's file is repaired too");

        Need(Safety.RestoreStockGraphics(gameHome),"restore the game's previous graphics");
        var back = GraphicsSettings.Load(gameHome);
        Need(back.Upscaler == "fsr" && back.FrameGeneration == "2x" && back.CrowdDensity == 80 && back.TitleChoice("gamma",GraphicsSettings.TitlePicture.First(p => p.Key == "gamma").Value) == "12","restore puts the previous game's settings back");
        Need(Safety.StockBackups(gameHome).Count == 0,"a used backup is consumed");
        Need(Safety.RestoreStockGraphics(home) && GraphicsSettings.Load(home).Upscaler == "fsr" && Safety.StockBackups(home).Count == 0,"restore puts the shared previous settings back too");

        var onlyGame = Safety.RepairStockGraphics(home,prefs,game);
        Need(onlyGame.Count == 1 && onlyGame[0].SettingsHome == gameHome && File.ReadAllText(GraphicsSettings.PathIn(home)).Contains("fsr"),
            "a per-game repair leaves the shared file alone");

        for (int i = 0; i < 7; i++) Safety.RepairStockGraphics(home,prefs,game);
        Need(Safety.StockBackups(gameHome).Count == Safety.KeepBackups,"old stock backups are pruned to " + Safety.KeepBackups + " (" + Safety.StockBackups(gameHome).Count + ")");

        string fresh = Path.Combine(baseDir,"fresh"); Directory.CreateDirectory(fresh);
        var made = Safety.RepairStockGraphics(fresh,prefs);
        Need(made.Count == 1 && made[0].Backup == null && GraphicsSettings.Load(fresh).Language == "fr" && GraphicsSettings.Load(fresh).Upscaler == "dlss","a home with no graphics file gets a stock file with no backup");

        string corrupt = Path.Combine(baseDir,"corrupt"); Directory.CreateDirectory(corrupt);
        File.WriteAllText(GraphicsSettings.PathIn(corrupt),"not a graphics file");
        var fixedCorrupt = Safety.RepairStockGraphics(corrupt,prefs);
        Need(fixedCorrupt.Count == 1 && fixedCorrupt[0].Backup != null && File.ReadAllText(fixedCorrupt[0].Backup) == "not a graphics file" && GraphicsSettings.Load(corrupt).Exists,
            "a corrupt graphics file is kept as the backup and replaced by a valid stock file");

        Console.WriteLine("safeModes: persisted safe launch preference; stock graphics repair resets shared and game files with exact backups, preserves language, prunes to " + Safety.KeepBackups + ", restores, handles missing and corrupt files");
    }
}
}
