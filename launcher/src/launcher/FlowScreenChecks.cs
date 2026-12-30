// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    static Dictionary<string,object> FlowCapabilities(object middle) {
        return new Dictionary<string,object> { {"format","coroq-capabilities"}, {"version",1}, {"card",new Dictionary<string,object> { {"tier","rtx50"} }}, {"middle_image",middle} };
    }
    static Dictionary<string,object> ScreenAt(object elsewhere) {
        return new Dictionary<string,object> { {"format","coroq-capabilities"}, {"version",1}, {"card",new Dictionary<string,object> { {"tier","rtx50"}, {"screen_elsewhere",elsewhere} }} };
    }
    static Dictionary<string,object> FlowHeldBy(string held) { return FlowCapabilities(new Dictionary<string,object> { {"ready",true}, {"held",held} }); }

    internal static void FlowScreenChecks(string root) {
        const string key = SwitchKeys.MiddleImage, state = "menu.sw.middle_image.state.";
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("flowScreen: " + what); };
        string home = Directory.CreateDirectory(Path.Combine(root,"flow-screen")).FullName;
        UiContext();
        Motion.Still = true;
        var older = new[]{ null, new Dictionary<string,object>(), FlowCapabilities(null), FlowCapabilities(new Dictionary<string,object> { {"ready",true} }), FlowHeldBy(null), FlowHeldBy("later") };
        var reasons = new[]{ "screen", "virtual_screen" };
        var variables = new[]{ SwitchKeys.Find(key).Env, GeneratedWithFlowVariable, FlowOnAnyScreen };
        var before = variables.Select(Environment.GetEnvironmentVariable).ToArray();
        try {
            foreach (string variable in variables) Environment.SetEnvironmentVariable(variable,null);
            foreach (string code in Locale.Codes) {
                var words = reasons.ToDictionary(w => w,w => GameMenu.Text(code,state + w));
                need(words.All(w => !String.IsNullOrWhiteSpace(w.Value) && w.Value != state + w.Key) && words.Values.Distinct().Count() == reasons.Length,code + ": its texts");
                var shell = SettingsWindow(home,code);
                var g = shell.demoGraphics;
                foreach (var rule in MenuMap.Apart[key]) g.Put(rule.With,rule.At[0]);
                int plain = 0;
                Func<string> said = () => {
                    var notes = shell.RowNow(key).Notes;
                    string held = reasons.SingleOrDefault(w => notes.Contains(words[w]));
                    return notes.Count == plain + (held == null ? 0 : 1) ? held : String.Join(" | ",notes);
                };
                foreach (string word in new[]{"auto","on","off"}) foreach (bool playing in new[]{false,true}) {
                    string at = code + ", " + word + (playing ? ", in the game: " : ": ");
                    shell.playing = playing; shell.playGame = playing ? shell.current : null;
                    g.SetSwitch(key,word);
                    shell.demoCapabilities = null; plain = shell.RowNow(key).Notes.Count;
                    foreach (var caps in older) { shell.demoCapabilities = caps; need(said() == null && !shell.FlowTurned(),at + "nothing known said by the engine, nothing said here"); }
                    foreach (string held in reasons) {
                        shell.demoCapabilities = FlowHeldBy(held);
                        need(shell.FlowTurned() == (word != "off") && !shell.FlowTurned(),at + held + " told while the page is open: drawn again, once, and not when it is off");
                        need(said() == (word == "off" ? null : held) && shell.RowNow(key).Free,at + held + ": " + said());
                        need(word == "off" || shell.RowSaid(key).Any(t => t.Contains(words[held])),at + held + " read in the page");
                    }
                    shell.demoCapabilities = FlowHeldBy(null);
                    need(shell.FlowTurned() == (word != "off") && !shell.FlowTurned() && said() == null,at + "shown again: drawn again, once");
                }
                shell.demoCapabilities = FlowHeldBy("screen");
                g.SetSwitch(key,"on"); plain = 0;
                foreach (bool playing in new[]{false,true}) foreach (string screen in new[]{null,"the game's","another"}) {
                    shell.playing = playing; shell.playGame = playing ? shell.current : null;
                    shell.pcFacts = new PcFacts { ScreenCard = screen, GameCard = "the game's", ScreenApart = screen == "another" };
                    need(said() == (playing || screen != "the game's" ? "screen" : null),code + ": the screen now on " + (screen ?? "a card not told apart") + (playing ? ", in the game" : ""));
                }
                shell.pcFacts = null;
                Environment.SetEnvironmentVariable(variables[0],"on");
                need(said() == null && !shell.RowNow(key).Free,code + ": set by its variable, the row says that alone");
                Environment.SetEnvironmentVariable(variables[0],null);
                Environment.SetEnvironmentVariable(variables[1],"0");
                g.FrameGeneration = "2x";
                need(said() == null && shell.RowNow(key).Lock == shell.M("menu.sw.middle_image.why.generation"),code + ": held by a setting, the row says that alone");
                Environment.SetEnvironmentVariable(variables[1],null);
                g.FrameGeneration = "off";
                need(said() == "screen",code + ": the setting turned back");
                string card = shell.SettingsGpu.name;
                foreach (var caps in older.Concat(new[]{ FlowHeldBy(null) })) foreach (string word in new[]{"auto","on","off"}) foreach (string game in new[]{card,"another"}) foreach (bool playing in new[]{false,true}) {
                    shell.playing = playing; shell.playGame = playing ? shell.current : null;
                    shell.demoCapabilities = caps; shell.pcFacts = null; g.SetSwitch(key,word); plain = shell.RowNow(key).Notes.Count;
                    shell.pcFacts = new PcFacts { ScreenCard = "the screen's", GameCard = game, ScreenApart = true };
                    bool wanted = !playing && word != "off" && game == card && ConfigReasons.FlowReady(caps) == null;
                    need(said() == (wanted ? "screen" : null),code + ", " + word + ", the screen on another card before any session" + (playing ? ", in the game" : "") + ": " + said());
                    Environment.SetEnvironmentVariable(variables[2],"1");
                    need(said() == null,code + ": let go on any screen, nothing said");
                    Environment.SetEnvironmentVariable(variables[2],null);
                }
                shell.playing = false; shell.playGame = null; g.SetSwitch(key,"on");
                var primary = shell.GameMonitor(g); var beside = shell.Monitors().First(m => !m.Primary);
                foreach (var chosen in new[]{primary,beside,primary}) {
                    ChooseMonitor(g,chosen);
                    foreach (bool apart in new[]{true,false}) foreach (string held in new[]{null,"screen"}) {
                        shell.demoCapabilities = held == null ? null : FlowHeldBy(null);
                        shell.pcFacts = null; plain = shell.RowNow(key).Notes.Count;
                        if (held != null) shell.demoCapabilities = FlowHeldBy(held);
                        shell.pcFacts = new PcFacts { ScreenCard = apart ? "the screen's" : card, GameCard = card, ScreenApart = apart };
                        string wanted = chosen.Primary ? (apart ? "screen" : null) : held;
                        need(said() == wanted,code + ": the game on the " + (chosen.Primary ? "primary screen" : "screen beside it") + ", the primary one on " + (apart ? "another card" : "the game's card") + ", the last session " + (held ?? "said nothing") + ": " + said());
                    }
                }
            }
            FlowScreenFresh(root,need);
        } finally { for (int i = 0; i < variables.Length; i++) Environment.SetEnvironmentVariable(variables[i],before[i]); }
        TwinScreens(home,need);
        Console.WriteLine("flowScreen: Indica Flow on Auto or On says that the screen is virtual or on another card where the last session's engine said so, or where Windows says it before any session, in " + Locale.Codes.Length
            + " languages; not when it is off, held by a setting, played again since, or with an older engine; cards of one model told apart by the engine's word on the screen");
    }
    static void FlowScreenFresh(string root,Action<bool,string> need) {
        string title = Directory.CreateDirectory(Path.Combine(root,"flow-screen-title")).FullName, home = Directory.CreateDirectory(Path.Combine(root,"flow-screen-home")).FullName;
        File.WriteAllText(Path.Combine(title,"MicrosoftGame.config"),"<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(Path.Combine(title,"title.exe"),"stand-in");
        var shell = new Shell(home,new Preferences { onboarded = true, language = "en" },false) { hardware = Hardware.Sample() };
        var game = shell.AddGame(Path.Combine(title,"title.exe"));
        shell.current = game;
        string file = Path.Combine(Path.GetDirectoryName(GraphicsSettings.PathIn(shell.SettingsHome)),"capabilities.json");
        Directory.CreateDirectory(Path.GetDirectoryName(file));
        File.WriteAllText(file,Files.Json.Serialize(FlowHeldBy("screen")));
        var written = File.GetLastWriteTimeUtc(file);
        foreach (int minutes in new[]{-1,1}) {
            game.lastPlayed = written.AddMinutes(minutes).Ticks;
            need(shell.RowNow(SwitchKeys.MiddleImage).Notes.Contains(shell.M("menu.sw.middle_image.state.screen")) == minutes < 0,"a report written " + (minutes < 0 ? "in" : "before") + " the last session");
        }
    }
    static void TwinScreens(string home,Action<bool,string> need) {
        Func<string,int,int,bool,Gpu> card = (name,vendor,device,shared) => new Gpu { name = name, vendor = vendor, device = device, uma = shared, vram = (shared ? 1L : 16L) << 30, fl12 = true, sm66 = true, mesh = true, bindless = true, root11 = true, barriers = true };
        const string Model = "NVIDIA GeForce RTX 5060 Ti";
        Func<Gpu> twin = () => card(Model,0x10de,0x2d04,false);
        var chip = card("AMD Radeon(TM) Graphics",0x1002,0x13c0,true);
        var twins = new[]{ new[]{ twin(), twin() }, new[]{ twin(), twin(), twin() }, new[]{ chip, twin(), twin() } };
        string file = Path.Combine(home,"capabilities.json");
        Func<string,Gpu[],PcFacts,DateTime?,Locale,HardwareCheck> row = (at,gpus,facts,played,words) => {
            var f = ReadyFacts.Read(new Hardware { gpus = gpus },facts,words,n => n.ToString(),home,at,null,played);
            return ReadyChecks.Rows(f).SingleOrDefault(c => c.Key == "screenCard");
        };
        var english = new Locale("en","en");
        File.WriteAllText(file,Files.Json.Serialize(ScreenAt(true)));
        var written = File.GetLastWriteTimeUtc(file);
        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            var said = row(file,twins[1],new PcFacts(),written.AddHours(-1),l);
            need(said != null && said.State == CheckState.Warn && said.Value == Model && said.Advice == l.T("adviceScreenTwin",Model) && said.Advice.Contains(Model),code + ": three cards of one model, the screen on another one");
        }
        Func<PcFacts> plugged = () => {
            var f = new PcFacts { PrimaryDevice = @"\\.\DISPLAY1" };
            f.Links.Add(new DisplayColor.Link { Device = f.PrimaryDevice, Technology = 5, Hz = 144, PreferredHz = 144, Adapter = 0x70000E5F6L });
            return f;
        };
        foreach (var gpus in twins) {
            string at = gpus.Length + " cards" + (gpus.Contains(chip) ? ", one of another model: " : ": ");
            need(row(file,gpus,plugged(),null,english) != null,at + "told apart by the last session");
            need(row(file,gpus,plugged(),written.AddMinutes(1),english) == null,at + "played again since: nothing said");
            need(row(Path.Combine(home,"none.json"),gpus,plugged(),null,english) == null,at + "no session yet: nothing said");
            need((row(file,gpus,new PcFacts(),null,english) != null) == !gpus.Contains(chip),at + "Windows does not tell the screen's connection");
        }
        need(row(file,new[]{ chip, twin() },new PcFacts(),null,english) == null,"cards of two models: the live row alone");
        need(row(file,twins[2],new PcFacts { ScreenCard = chip.name, GameCard = Model },null,english) == null,"the screen's card known now: the live row alone");
        foreach (var caps in new[]{ ScreenAt(false), ScreenAt(null), ScreenAt("screen"), FlowHeldBy("screen"), FlowCapabilities(null) }) {
            File.WriteAllText(file,Files.Json.Serialize(caps));
            need(row(file,twins[0],new PcFacts(),null,english) == null,"nothing said by the engine: " + Files.Json.Serialize(caps));
        }
    }
}
}
