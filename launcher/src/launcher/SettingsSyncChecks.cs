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

    const string SyncText = "{\"format\":\"coroq-graphics\",\"version\":1,\"language\":\"fr\",\"upscaler\":\"fsr\",\"frame_rate_cap\":40,\"a_newer_field\":\"kept\","
        + "\"display\":{\"mode\":\"windowed\"},\"title_settings\":{\"gamma\":\"17\"}}";
    static string SyncRefused(Action write) {
        try { write(); return null; } catch (Problem e) { return e.Message; }
    }
    static void SyncKept(string path,string text,string what) { SyncNeeds(File.ReadAllText(path) == text,what + ": the file unchanged"); }

    static void SyncHeldFileChecks(string root) {
        string title = Path.Combine(root,"held-title"), all = Path.Combine(root,"settings-held"); Directory.CreateDirectory(title); Directory.CreateDirectory(all);
        File.WriteAllText(Path.Combine(title,"MicrosoftGame.config"),
            "<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(Path.Combine(title,"title.exe"),"a stand-in, not a title");
        var shell = ShellIn(all,new Preferences { onboarded = true, language = "fr" });
        shell.current = shell.AddGame(Path.Combine(title,"title.exe"));
        string home = shell.SettingsHome, path = GraphicsSettings.PathIn(home);
        File.WriteAllText(path,SyncText);
        var mine = GraphicsSettings.LoadFile(path);
        SyncNeeds(mine.Exists && !mine.ReadOnly && mine.Unread == null && !mine.Corrupt,"a sound file");
        mine.Upscaler = "xess";
        GraphicsSettings blind;
        using (new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.None)) {
            blind = GraphicsSettings.LoadFile(path);
            SyncNeeds(blind.Unread != null && blind.ReadOnly && !blind.Exists && !blind.Corrupt,"a file another program holds is not an absent one");
            SyncNeeds(SyncRefused(() => mine.Save(home,"launcher")) == "graphicsUnwritable","a change while the file is held: refused");
            SyncNeeds(SyncRefused(() => GraphicsSettings.Ensure(home,"en")) == "graphicsUnwritable","a start while the file is held: said");
            SyncNeeds(SyncRefused(() => GraphicsSettings.SaveLanguage(home,"en")) == "graphicsUnwritable","the language while the file is held: refused");
            SyncNeeds(SyncRefused(() => Presets.Load(home,new Presets.Preset { Name = "one", Settings = new Dictionary<string,object> { {"upscaler","dlss"} } },DateTime.UtcNow)) == "graphicsUnwritable","a preset while the file is held: refused");
            SyncNeeds(GraphicsSettings.FillDefaults(path).Count == 0 && GraphicsSettings.SetAsideIfCorrupt(home,"en") == null,"neither filled nor set aside while it is held");
            var row = shell.RowNow("gamma");
            SyncNeeds(row != null && !row.Free,"the page is locked while the file is held");
            shell.RowsShown("graphics");
            SyncNeeds(LogicalTexts((System.Windows.DependencyObject)shell.pane.Notice).Any(text => text.Contains(blind.Unread)),"the page says why");
        }
        SyncKept(path,SyncText,"after a program held it");
        blind.Upscaler = "dlss";
        SyncNeeds(SyncRefused(() => blind.Save(home,"launcher")) == "graphicsUnwritable","a copy that never read the file does not write over it");
        SyncKept(path,SyncText,"after a blind copy");
        SyncNeeds(shell.RowNow("gamma").Free && shell.RowNow("gamma").Value == "17","the page is back once the file is free");

        using (var taken = new ManualResetEventSlim(false)) {
            var brief = new Thread(() => { using (new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.None)) { taken.Set(); Thread.Sleep(45); } });
            brief.Start(); taken.Wait(5000);
            SyncNeeds(GraphicsSettings.LoadFile(path).Upscaler == "fsr","a file held for a moment is read all the same");
            brief.Join();
        }
        mine.Save(home,"launcher");
        var after = GraphicsSettings.LoadFile(path);
        SyncNeeds(after.Upscaler == "xess" && after.Cap == 40 && after.Field("a_newer_field") as string == "kept" && after.DisplayValue("mode") as string == "windowed","the change goes through once the file is free");

        File.WriteAllText(path,SyncText);
        var full = GraphicsSettings.LoadFile(path); full.Upscaler = "dlss";
        File.SetAttributes(path,FileAttributes.ReadOnly);
        try { SyncNeeds(SyncRefused(() => full.Save(home,"launcher")) == "graphicsUnwritable","a file that cannot be replaced: said"); }
        finally { File.SetAttributes(path,FileAttributes.Normal); }
        SyncKept(path,SyncText,"after a write that failed");
        SyncNeeds(Directory.GetFiles(home,".coroq-*").Length == 0,"nothing left behind by a write that failed");
        full.Save(home,"launcher");
        SyncNeeds(GraphicsSettings.LoadFile(path).Upscaler == "dlss","the same change again, written");
    }

    static void SyncCutFileChecks(string home) {
        string path = GraphicsSettings.PathIn(home), own = Path.Combine(home,"games","0123456789abcdef"), ownPath = GraphicsSettings.PathIn(own);
        var said = new List<string>();
        var before = GraphicsSettings.KeptAside;
        GraphicsSettings.KeptAside = kept => { lock (said) said.Add(kept); };
        Func<string,string[]> asides = folder => Directory.GetFiles(folder,GraphicsSettings.FileName + ".unreadable-*");
        try {
            Directory.CreateDirectory(own);
            foreach (string cut in new[]{SyncText.Substring(0,60),"","\0\0\0\0","null","[1,2]","{}","{\"format\":\"another\",\"upscaler\":\"fsr\"}"}) {
                string what = cut.Length == 0 ? "an empty file" : "a file with " + cut.Replace("\0","0");
                foreach (string old in asides(home).Concat(asides(own))) File.Delete(old);
                said.Clear();
                File.WriteAllText(path,cut); File.WriteAllText(ownPath,cut);
                SyncNeeds(GraphicsSettings.LoadFile(path).Corrupt && !GraphicsSettings.LoadFile(path).Exists,what + ": known to be damaged");
                var kept = ProfileGraphics.SetAsideIfCorrupt(home,"fr");
                SyncNeeds(kept.Length == 2 && said.SequenceEqual(kept) && kept.All(file => File.ReadAllText(file) == cut),what + ": the shared one and the game's are kept (" + kept.Length + ")");
                SyncNeeds(GraphicsSettings.LoadFile(path).Language == "fr" && !File.Exists(ownPath),what + ": the shared one is made again, the game's comes from it");

                foreach (string old in asides(home)) File.Delete(old);
                said.Clear();
                File.WriteAllText(path,SyncText);
                var mine = GraphicsSettings.LoadFile(path); mine.Upscaler = "xess";
                File.WriteAllText(path,cut);
                mine.Save(home,"launcher");
                var now = GraphicsSettings.LoadFile(path);
                SyncNeeds(now.Upscaler == "xess" && now.Cap == 40 && now.Language == "fr" && now.Field("a_newer_field") as string == "kept" && now.TitleSettings["gamma"] as string == "17",what + ": an open page puts its settings back");
                SyncNeeds(asides(home).Length == 1 && said.Count == 1 && File.ReadAllText(said[0]) == cut,what + ": kept by a save too");
            }
        } finally { GraphicsSettings.KeptAside = before; }
        SyncNeeds(ProfileGraphics.SetAsideIfCorrupt(home,"fr").Length == 0,"a sound file stays where it is");
    }

    internal static void SettingsSyncChecks(string root) {
        UiContext();
        Motion.Still = true;
        string home = Path.Combine(root,"settings-sync"); Directory.CreateDirectory(home);
        SyncWritersChecks(home);
        SyncHeldFileChecks(root);
        SyncCutFileChecks(home);
        Console.WriteLine(SyncSuite + ": each writer of overlay.toml waits for the game's; graphics.json held, refused or damaged loses nothing");
    }
}
}
