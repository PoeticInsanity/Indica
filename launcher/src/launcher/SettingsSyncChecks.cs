// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Threading;

namespace Coroq {
internal sealed partial class Shell {
    const string SyncSuite = "settingsSync";
    static void SyncNeeds(bool ok,string what) { if (!ok) throw new InvalidOperationException(SyncSuite + ": " + what); }

    static long WhileGameWrites(string path,Func<string,string> change,Action mine) {
        var holding = new ManualResetEventSlim(false);
        var game = new Thread(() => SettingsWriteLock.Run(() => {
            string before = File.Exists(path) ? File.ReadAllText(path) : null;
            holding.Set();
            Thread.Sleep(400);
            Files.WriteAtomic(path,change(before));
        }));
        game.Start();
        SyncNeeds(holding.Wait(5000),"the game's write never began");
        var waited = Stopwatch.StartNew();
        mine();
        waited.Stop();
        game.Join();
        return waited.ElapsedMilliseconds;
    }

    static void SyncWritersChecks(string home) {
        string path = OverlayKey.PathIn(home);
        var shell = ShellIn(home,new Preferences { onboarded = true, language = "en" });
        int x = Array.IndexOf(GameMenu.Actions,"X"), late = SettingsWriteLock.Late;
        var writers = new List<KeyValuePair<string,Action>> {
            new KeyValuePair<string,Action>("the pressure key",() => shell.SavePressure(0x14)),
            new KeyValuePair<string,Action>("the native keyboard",() => shell.SaveNativeEnabled(!GameMenu.NativeKbmDefault)),
            new KeyValuePair<string,Action>("the keys on foot",() => { shell.keyContext = 0; var keys = shell.ContextKeys(); keys[x][0] = 0x47; shell.SaveContextKeys(keys); }),
            new KeyValuePair<string,Action>("the keys in a vehicle",() => { shell.keyContext = 1; var keys = shell.ContextKeys(); keys[x][0] = 0x47; shell.SaveContextKeys(keys); }),
            new KeyValuePair<string,Action>("a panel setting",() => OverlayKey.SetField(home,"corner","\"top-right\"")),
            new KeyValuePair<string,Action>("a mouse setting",() => shell.SetOverlayField("mouse","invert_y","true")),
        };
        Func<string,IEnumerable<string>> others = text => text.Split('\n').Where(line => line.Trim() != "" && !line.StartsWith("opacity",StringComparison.Ordinal)).OrderBy(line => line,StringComparer.Ordinal);
        foreach (var writer in writers) {
            File.WriteAllText(path,"[overlay]\nkey = \"Insert\"\n");
            writer.Value();
            string alone = File.ReadAllText(path);
            SyncNeeds(alone.Contains("Insert") && alone != "[overlay]\nkey = \"Insert\"\n",writer.Key + ": written, the rest kept");
            File.WriteAllText(path,"[overlay]\nkey = \"Insert\"\n");
            long waited = WhileGameWrites(path,before => OverlayKey.MergeField(before,"opacity","55"),writer.Value);
            string both = File.ReadAllText(path);
            SyncNeeds(GameMenu.SectionField(both,"overlay","opacity") == "55",writer.Key + " during a write of the game: the game's change lost");
            SyncNeeds(others(both).SequenceEqual(others(alone)),writer.Key + " during a write of the game: the launcher's change lost");
            SyncNeeds(waited >= 200 && SettingsWriteLock.Late == late,writer.Key + ": waited for the game's write (" + waited + " ms)");
        }
        File.Delete(path);
    }

    internal static void SettingsSyncChecks(string root) {
        UiContext();
        Motion.Still = true;
        string home = Path.Combine(root,"settings-sync"); Directory.CreateDirectory(home);
        SyncWritersChecks(home);
        Console.WriteLine(SyncSuite + ": each writer of overlay.toml waits for the game's");
    }
}
}
