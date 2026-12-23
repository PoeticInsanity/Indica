// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal static class Fsr4FallbackChecks {
    internal static void Run(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("fsr4Line43 (after a stop): " + what); };
        var journal = new JournalSession();
        journal.Push("coroq-state fsr4"); journal.Push("coroq-state anti-lag on");
        need(!journal.Fsr4Early,"other words of the engine");
        journal.Push("coroq-state fsr4 early");
        need(journal.Fsr4Early && journal.AntiLagActive,"FSR 4 on a card before its own, as the engine says it");
        journal.Push("coroq-state fsr4 refused");
        need(!journal.Fsr4Early,"refused by the driver: FSR 3.1 runs, a stop is not FSR 4's");

        var at = new DateTime(2026,12,23,10,0,0,DateTimeKind.Utc);
        string game = Path.Combine(root,"fsr4-game"), file = GraphicsSettings.PathIn(game), report = Path.Combine(root,"crash-20261223-100020.txt");
        var g = GraphicsSettings.Ensure(game,"en");
        var entry = new GameEntry { path = Path.Combine(root,"bin","sample.exe") };
        need(!Fsr4Fallback.On(g) && !Fsr4Fallback.TurnOff(game,entry,3,"3","before_world",null,root,at) && entry.fsr4Fallback == null,"Auto: nothing to turn off");
        g.SetSwitch(Fsr4Fallback.Field,"3.1"); g.Save(game,"launcher");
        need(!Fsr4Fallback.TurnOff(game,entry,3,"3","before_world",null,root,at) && GraphicsSettings.Load(game).SwitchWord(Fsr4Fallback.Field) == "3.1","FSR 3.1 picked: kept");
        g.SetSwitch(Fsr4Fallback.Field,"4"); g.Save(game,"launcher");
        File.WriteAllText(report,"cause: crash\nsummary: the device was removed");
        need(Fsr4Fallback.TurnOff(game,entry,-2005270523,"0x887A0005","before_world",report,root,at),"turned off");
        var after = GraphicsSettings.Load(game);
        need(after.SwitchWord(Fsr4Fallback.Field) == "auto" && after.Field(Fsr4Fallback.Field) == null,"back to Auto, no key left");
        need(entry.fsr4Fallback != null && entry.fsr4Fallback.cause == "before_world" && entry.fsr4Fallback.code == -2005270523 && entry.fsr4Fallback.at == "2026-12-23T10:00:00Z"
            && entry.mfgFallback == null && entry.routeFallback == null && Fsr4Fallback.Shown(entry,after) == entry.fsr4Fallback,"the game marked");
        need(File.ReadAllText(report) == "cause: crash\nsummary: the device was removed\nfsr 4 fallback: the FSR version set back to Auto for the next session"
            + " by the launcher (exit 0x887A0005, before the world)\n","the line at the end of the engine's report");
        var p = new Preferences { data = Path.Combine(root,"fsr4-data"), cache = Path.Combine(root,"fsr4-cache") };
        string prefsHome = Path.Combine(root,"fsr4-prefs"); p.library.Add(entry); p.Write(prefsHome);
        var back = Preferences.Load(prefsHome).library.Single();
        need(back.fsr4Fallback != null && back.fsr4Fallback.cause == "before_world" && back.fsr4Fallback.code == -2005270523,"kept in the settings");
        entry.fsr4Fallback.cause = "other"; p.Write(prefsHome);
        need(Preferences.Load(prefsHome).library.Single().fsr4Fallback == null,"an unknown cause dropped");
        entry.fsr4Fallback = new MfgFallback { at = "2026-12-23T10:00:30Z", code = 3, cause = "entering_world" };
        Fsr4Fallback.Reactivate(game,entry);
        var again = GraphicsSettings.Load(game);
        need(Fsr4Fallback.On(again) && entry.fsr4Fallback == null,"turned on again: FSR 4, the mark gone");
        entry.fsr4Fallback = new MfgFallback { at = "2026-12-23T10:00:30Z", code = 3, cause = "before_world" };
        need(Fsr4Fallback.Shown(entry,again) == null,"FSR 4 picked again elsewhere: the mark no longer counts");
        need(Fsr4Fallback.TurnOff(game,entry,3,"3","before_world",null,root,at) && entry.fsr4Fallback.choice == "4","the model noted");
        Fsr4Fallback.Reactivate(game,entry);
        var light = GraphicsSettings.Load(game); light.SetSwitch(Fsr4Fallback.Field,Fsr4Fallback.Light); light.Save(game,"launcher");
        need(Fsr4Fallback.On(light) && Fsr4Fallback.TurnOff(game,entry,3,"3","before_world",null,root,at) && GraphicsSettings.Load(game).SwitchWord(Fsr4Fallback.Field) == "auto","the light FSR 4 turned off as well");
        p.Write(prefsHome); entry = Preferences.Load(prefsHome).library.Single();
        need(entry.fsr4Fallback != null && entry.fsr4Fallback.choice == "4-light","the light model kept in the settings");
        Fsr4Fallback.Reactivate(game,entry);
        need(GraphicsSettings.Load(game).SwitchWord(Fsr4Fallback.Field) == "4-light" && entry.fsr4Fallback == null,"turned on again: the light FSR 4");
        need(!new MfgFallback { at = "2026-12-23T10:00:30Z", code = 3, cause = "before_world", choice = "3.1" }.Valid,"a choice that is not FSR 4 dropped");
        entry.fsr4Fallback = null;
        var raw = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(file)); raw["version"] = 99; File.WriteAllText(file,Files.Json.Serialize(raw));
        need(!Fsr4Fallback.TurnOff(game,entry,3,"3","before_world",null,root,at) && entry.fsr4Fallback == null,"a newer graphics.json: left as it is");

        var en = new Locale("en");
        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            string auto = GameMenu.Text(code,"menu.sw.auto");
            foreach (string key in new[]{"fsr4FallbackBefore","fsr4FallbackEntering","fsr4Reactivated"}) {
                string text;
                need(l.Strings.TryGetValue(key,out text) && text.Contains("FSR 4") && text.Length <= 170 && text.IndexOf('\n') < 0 && text.IndexOf('{') < 0,code + ": " + key);
                need(code == "en" || text != en.Strings[key],code + ": " + key + ": its own words");
                need(key == "fsr4Reactivated" || text.Contains(auto),code + ": " + key + " names the choice as the row does (" + auto + ")");
            }
            need(l.T("fsr4FallbackBefore") != l.T("fsr4FallbackEntering"),code + ": the two causes");
        }
        Console.WriteLine("fsr4Line43 (after a stop): the engine's word read, FSR 4 back to Auto and never another choice, the game marked and kept, the report's line, on again,"
            + " a newer file left alone, the words in " + Locale.Codes.Length + " languages");
    }
}

internal sealed partial class Shell {
    internal static void Fsr4FallbackWindowChecks(string root,string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("fsr4Line43 (after a stop, window): " + what); };
        string variable = SwitchKeys.Find(Fsr4Fallback.Field).Env, kept = Environment.GetEnvironmentVariable(variable);
        const string early = "coroq-state fsr4 early", scene = "scene          shown: the title's first frame of 500 draws or more";
        try {
            Environment.SetEnvironmentVariable(variable,null);
            var prefs = SettingsWindow(home,"en").prefs;
            var window = new Shell(home,prefs,true);
            var entry = prefs.library[0];
            string title = Path.Combine(root,"fsr4-title");
            Func<string,TimeSpan,TimeSpan,string[],Crash> session = (picked,lasted,ago,lines) => {
                var x = GraphicsSettings.Ensure(title,"en"); x.SetSwitch(Fsr4Fallback.Field,picked); x.Save(title,"launcher");
                entry.fsr4Fallback = null;
                var journal = new JournalSession();
                foreach (string line in lines) journal.Push(line);
                var stopped = new Crash { Game = entry, Code = 1, EngineCode = unchecked((int)0x887A0005), Duration = lasted };
                window.Fsr4FallBack(stopped,title,Fsr4Fallback.Asks(picked),journal,DateTime.UtcNow - ago);
                return stopped;
            };
            Func<string> version = () => GraphicsSettings.Load(title).SwitchWord(Fsr4Fallback.Field);
            var soon = TimeSpan.FromSeconds(20);
            var crash = session("4",soon,soon,new[]{early});
            need(crash.Fsr4Fallback == "before_world" && version() == "auto" && entry.fsr4Fallback != null && entry.fsr4Fallback.cause == "before_world","a lost card before the world: back to Auto, the game marked");
            crash = session("4",soon,soon,new[]{early,scene});
            need(crash.Fsr4Fallback == "entering_world" && version() == "auto" && entry.fsr4Fallback.cause == "entering_world","a stop as it entered the world: back to Auto");
            crash = session("4-light",soon,soon,new[]{early});
            need(crash.Fsr4Fallback == "before_world" && version() == "auto" && entry.fsr4Fallback.choice == "4-light","the light FSR 4 the same way");
            crash = session("4",soon,soon,new[]{early,"coroq-state fsr4 refused"});
            need(crash.Fsr4Fallback == null && version() == "4" && entry.fsr4Fallback == null,"refused, then a stop under FSR 3.1: kept");
            crash = session("4",TimeSpan.FromMinutes(10),TimeSpan.FromMinutes(8),new[]{early,scene});
            need(crash.Fsr4Fallback == null && version() == "4" && entry.fsr4Fallback == null,"a session that reached the world keeps FSR 4");
            crash = session("4",soon,soon,new string[0]);
            need(crash.Fsr4Fallback == null && version() == "4","FSR 4 not run, or on a card made for it: kept");
            crash = session("auto",soon,soon,new[]{early});
            need(crash.Fsr4Fallback == null && version() == "auto" && entry.fsr4Fallback == null,"Auto picked: nothing");
            Environment.SetEnvironmentVariable(variable,"4");
            crash = session("4",soon,soon,new[]{early});
            need(crash.Fsr4Fallback == null && version() == "4","the tests' variable: kept");
            Environment.SetEnvironmentVariable(variable,null);

            foreach (string code in new[]{"fr","en","ru"}) {
                var shell = SettingsWindow(home,code);
                var game = shell.prefs.library[0];
                string before = shell.T("fsr4FallbackBefore"), entering = shell.T("fsr4FallbackEntering"), reactivate = shell.T("mfgReactivate");
                Func<string,GraphicsSettings> settings = picked => { var g = GraphicsSettings.Defaults(); g.Upscaler = "fsr"; g.FrameGeneration = "off"; g.SetSwitch(Fsr4Fallback.Field,picked); return g; };
                Func<List<string>> said = () => shell.RowSaid(Fsr4Fallback.Field);
                Func<Button> again = () => LogicalAll<Button>(shell.pane.Help).FirstOrDefault(b => NameOf(b) == reactivate);
                Action<string> show = picked => shell.CardIs("AMD Radeon RX 6800 XT",0x1002,16,Fsr4Line43Checks.AmdCaps("3.1.6",true,null),settings(picked));
                game.fsr4Fallback = new MfgFallback { at = "2026-12-23T10:00:00Z", code = 3, cause = "before_world" };
                show("auto");
                need(said().Contains(before) && again() != null && again().IsEnabled && shell.RowNow(Fsr4Fallback.Field).Free,code + ": the row's line and Turn back on (" + String.Join(" | ",said()) + ")");
                string advice = shell.M("menu.sw.fsr_version.advice").Replace("{0}","FSR 4");
                need(!said().Contains(advice) && shell.RowNow("upscaler").FixLabel == null,code + ": FSR 4 not advised after its stop");
                again().RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
                need(Fsr4Fallback.On(shell.demoGraphics) && game.fsr4Fallback == null && !said().Contains(before) && again() == null,code + ": turned back on, the line gone");
                game.fsr4Fallback = new MfgFallback { at = "2026-12-23T10:00:00Z", code = 3, cause = "entering_world" };
                show("auto");
                need(said().Contains(entering) && !said().Contains(before),code + ": the line as it entered the world");
                shell.RowPick(Fsr4Fallback.Field,"FSR 3.1");
                need(shell.demoGraphics.SwitchWord(Fsr4Fallback.Field) == "3.1" && game.fsr4Fallback == null,code + ": a version picked by the player: the mark gone");
                show("auto");
                need(!said().Contains(before) && !said().Contains(entering) && again() == null && said().Contains(advice),code + ": Auto by the player: no line, FSR 4 advised (" + String.Join(" | ",said()) + ")");
                game.fsr4Fallback = new MfgFallback { at = "2026-12-23T10:00:00Z", code = 3, cause = "before_world" };
                shell.demoGraphics = settings("auto");
                var stopped = new Crash { Game = game, Code = 1, Fsr4Fallback = "before_world" };
                var note = shell.Fsr4FallbackNote(stopped);
                var button = Logical(note).OfType<Button>().FirstOrDefault(b => NameOf(b) == reactivate);
                Func<List<string>> words = () => Logical(note).OfType<TextBlock>().Select(t => t.Text ?? "").ToList();
                need(words().Contains("FSR 4") && words().Contains(before) && button != null,code + ": the lines after the stop (" + String.Join(" | ",words()) + ")");
                button.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
                need(stopped.Fsr4Fallback == null && game.fsr4Fallback == null && Fsr4Fallback.On(shell.demoGraphics) && words().Contains(shell.T("fsr4Reactivated")) && !button.IsEnabled,
                    code + ": Turn back on after the stop");
            }
        } finally { Environment.SetEnvironmentVariable(variable,kept); }
        Console.WriteLine("fsr4Line43 (after a stop, window): FSR 4 on a card before its own goes back to Auto after a stop before the world or as it entered it, never after"
            + " a session in the world, without FSR 4 or under the tests' variable; the row's line, Turn back on, the player's pick, the sheet of the stop");
    }
}
}
