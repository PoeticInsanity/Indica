// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Windows.Controls;

namespace Coroq {
internal static class MfgReleaseChecks {
    internal const string Usual = "mfg unlocker   loading MFG Unlocker 1.7.3 (unofficial) on this rtx40: mfg-unlocker\\MFGUnlocker.dll (sha256 ae31d1d40ad47c01...), its menu on F24, no log file of its own";
    internal const string Chosen = "mfg unlocker   loading MFG Unlocker 1.8.1 (unofficial) on this rtx40, chosen instead of 1.7.3: mfg-unlocker-1.8.1\\MFGUnlocker.dll (sha256 9e2173a119684b03...), its menu on F24, no log file of its own";
    internal const string NotLoaded = "mfg unlocker   MFG Unlocker 1.8.1, chosen instead of 1.7.3, was not loaded (files_missing)";
    internal const string Own = "mfg unlocker   loading the player's own file (unofficial) on this rtx30, chosen instead of 1.8.1: version.dll, 877296 bytes, sha256 0f1e2d3c, not checked by the engine";
    internal const string OwnNotLoaded = "mfg unlocker   the player's own file, chosen instead of 1.8.1, was not loaded (load_failed)";
    internal static readonly string OwnBuiltIn = Own.Replace("rtx30","rtx50").Replace("instead of 1.8.1","instead of nothing"), OwnBuiltInNotLoaded = OwnNotLoaded.Replace("1.8.1","nothing").Replace("load_failed","own_unread");

    internal static JournalSession Journal(params string[] lines) {
        var journal = new JournalSession();
        foreach (string line in lines) journal.Push(line);
        return journal;
    }
    internal static MfgTried Mark(string release,int missed) { return new MfgTried { release = release, missed = missed, at = "2026-12-25T20:00:00Z" }; }

    internal static void Run(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("mfgRelease: " + what); };
        var s = SwitchKeys.Find("mfg_unlocker_version");
        need(s != null && s.Env == "COROQ_MFG_UNLOCKER_VERSION" && s.Words.SequenceEqual(new[]{"auto","1.7.3","1.8.1","own"}) && s.Advanced && s.Group == SwitchKeys.Generation && !s.Live,"its variable, its words, its place");
        foreach (string code in Locale.Codes) {
            Func<string,string> m = key => { string text = GameMenu.Text(code,key); need(!String.IsNullOrWhiteSpace(text),code + ": " + key); return text; };
            Func<string,string> spaced = key => m(key).Replace('-',' ');
            need(spaced(MfgRelease.Label).Contains("MFG Unlocker"),code + ": its name");
            foreach (string help in new[]{MfgRelease.Label + ".help",MfgRelease.BuiltInKey})
                need(m(help).Split(' ').Count(w => w.Any(Char.IsLetterOrDigit)) <= 15,code + ": fifteen words at most (" + help + ")");
            need(m(MfgRelease.GivenUpKey).Contains("{0}") && m(MfgRelease.GivenUpKey).Contains(m("menu.sw.auto")),code + ": the version set aside, and Auto as the row says it");
            need(spaced(MfgRelease.BuiltInKey).Contains("RTX 50"),code + ": what it is for on an RTX 50");
            need(m(MfgRelease.OwnNoteKey).Contains("{0}") && m(MfgRelease.OwnNoteKey).Contains(ProductNames.Product) && m(MfgRelease.OwnGivenUpKey).Contains(m("menu.sw.auto")) && m(MfgRelease.OwnKey) != m("menu.sw.auto"),
                code + ": the player's own file, named, not checked by " + ProductNames.Product + ", and Auto once it is set aside");
            need(m(MfgRelease.OwnStreamlineKey).Contains("{0}=1") && m(MfgRelease.OwnStreamlineKey).Contains("Streamline"),code + ": what keeps the player's own file out");
            foreach (var why in new[]{new[]{".why.unlock","menu.mfg_unlocker"},new[]{".why.route",DlssFgRtx2030.MenuKey}})
                need(m(MfgRelease.Label + why[0]).Contains(Shell.WithoutAside(m(why[1]))),code + ": the setting it waits for (" + why[1] + ")");
        }

        Func<string,string,Func<string,string>> given = (older,own) => name => name == "COROQ_MFG_UNLOCKER" ? older : name == "COROQ_MFG_UNLOCKER_VERSION" ? own : null;
        need(new[]{given(null,null),given("1"," "),given("force",null),given("0","")}.All(v => MfgRelease.HeldBy(v) == null),"no variable names a version");
        need(MfgRelease.HeldBy(given("1.7.3","1.8.1")) == "COROQ_MFG_UNLOCKER" && MfgRelease.HeldBy(given("force, 1.8.1",null)) == "COROQ_MFG_UNLOCKER"
            && MfgRelease.HeldBy(given("force","1.8.1")) == "COROQ_MFG_UNLOCKER_VERSION","the variable that holds it");

        var said = Journal(Usual);
        need(said.MfgChosen == null && said.MfgAsked,"the usual version: nothing chosen");
        said = Journal(Chosen);
        need(said.MfgChosen == "1.8.1" && said.MfgChosenLoaded && said.MfgAsked,"the version chosen, loaded");
        said = Journal("2026-12-25T20:00:00Z  INFO coroq_engine::mfg_unlocker: " + Chosen.Replace("rtx40,","rtx40 (forced),"));
        need(said.MfgChosen == "1.8.1" && said.MfgChosenLoaded,"traced, on a card named by hand");
        said = Journal(NotLoaded);
        need(said.MfgChosen == "1.8.1" && !said.MfgChosenLoaded && !said.MfgAsked,"the version chosen, not loaded");
        said = Journal(Chosen,NotLoaded.Replace("files_missing","load_failed"));
        need(said.MfgChosen == "1.8.1" && !said.MfgChosenLoaded,"tried, then not loaded");
        need(Journal(NotLoaded.Replace("1.8.1","2.0.0")).MfgChosen == null,"a version this launcher does not offer");
        said = Journal(Own);
        need(said.MfgChosen == "own" && said.MfgChosenLoaded && said.MfgAsked,"the player's own file, loaded");
        said = Journal(Own,OwnNotLoaded);
        need(said.MfgChosen == "own" && !said.MfgChosenLoaded,"the player's own file, refused by Windows");
        said = Journal("2026-12-25T20:00:00Z  INFO coroq_engine::mfg_unlocker: " + Own.Replace("rtx30,","rtx30 (forced),"));
        need(said.MfgChosen == "own" && said.MfgChosenLoaded,"the player's own file, traced");
        said = Journal(OwnBuiltIn);
        need(said.MfgChosen == "own" && said.MfgChosenLoaded,"the player's own file on an RTX 50, where nothing is loaded without it");
        said = Journal(OwnBuiltInNotLoaded);
        need(said.MfgChosen == "own" && !said.MfgChosenLoaded,"the player's own file, not loaded on an RTX 50");
        need(Journal("mfg unlocker   the player's own file is not given to the engine: MFG Unlocker 1.8.1 is taken").MfgChosen == null,"a file the engine was not given: Auto's version, not judged");

        var at = new DateTime(2026,12,25,20,0,0,DateTimeKind.Utc);
        need(MfgRelease.Held(null,false,true,null,at) == null,"the usual version: not judged");
        need(MfgRelease.Held("1.8.1",true,true,null,at) == false && MfgRelease.Held("1.8.1",true,true,at,at.AddSeconds(59)) == false,"a stop before the world or as it entered it: missed");
        need(MfgRelease.Held("1.8.1",true,true,at,at.AddSeconds(60)) == true && MfgRelease.Held("1.8.1",true,false,at,at.AddSeconds(5)) == true,"the world reached: it holds");
        need(MfgRelease.Held("1.8.1",true,false,null,at) == null,"closed by the player before the world: not judged");
        need(MfgRelease.Held("1.8.1",false,false,at,at.AddHours(1)) == false,"not loaded: missed, whatever the game did");
        need(MfgRelease.Held("own",true,true,at,at.AddHours(3)) == false && MfgRelease.Held("own",true,true,null,at) == false && MfgRelease.Held("own",false,false,at,at.AddHours(1)) == false,
            "the player's own file: any stop with it, or not loaded");
        need(MfgRelease.Held("own",true,false,at,at.AddSeconds(5)) == true && MfgRelease.Held("own",true,false,null,at) == null,"the player's own file: the game closed by the player");

        string game = Path.Combine(root,"release-game"), report = Path.Combine(root,"crash-20261225-200020.txt");
        var g = GraphicsSettings.Ensure(game,"en");
        var entry = new GameEntry { path = Path.Combine(root,"bin","sample.exe") };
        Func<string> word = () => GraphicsSettings.Load(game).SwitchWord(MfgRelease.Field);
        Func<string,string,int> missed = (why,to) => MfgRelease.Missed(game,entry,"1.8.1",why,to,root,at);
        need(missed("not loaded",null) == 0 && entry.mfgTried == null,"left for Auto during the game: nothing counted");
        g.SetSwitch(MfgRelease.Field,"1.8.1"); g.Save(game,"launcher");
        File.WriteAllText(report,"cause: crash");
        const string line = "\nmfg unlocker version: 1.8.1, chosen in the settings, did not hold (";
        need(missed("exit 3, before the world",report) == 1 && word() == "1.8.1" && entry.mfgTried.release == "1.8.1" && entry.mfgTried.missed == 1
            && MfgRelease.GivenUp(entry,GraphicsSettings.Load(game)) == null,"one start missed: the version stays");
        need(missed("not loaded",report) == 2 && word() == "auto" && GraphicsSettings.Load(game).Field(MfgRelease.Field) == null && entry.mfgTried.missed == 2
            && MfgRelease.GivenUp(entry,GraphicsSettings.Load(game)) == "1.8.1","two in a row: back to Auto, no key left");
        need(File.ReadAllText(report) == "cause: crash" + line + "1 of 2: exit 3, before the world)" + line + "2 of 2: not loaded), set back to Auto for the next session by the launcher\n",
            "both said at the end of the engine's report");
        g.SetSwitch(MfgRelease.Field,"1.8.1"); g.Save(game,"launcher"); entry.mfgTried = Mark("1.7.3",1);
        need(missed("not loaded",null) == 1 && entry.mfgTried.release == "1.8.1","another version counts from its own first start");

        var p = new Preferences { data = Path.Combine(root,"release-data"), cache = Path.Combine(root,"release-cache") };
        string prefsHome = Path.Combine(root,"release-prefs"); p.library.Add(entry);
        Func<MfgTried,MfgTried> kept = mark => { entry.mfgTried = mark; p.Write(prefsHome); return Preferences.Load(prefsHome).library.Single().mfgTried; };
        var back = kept(Mark("1.8.1",2));
        need(back != null && back.release == "1.8.1" && back.missed == 2,"kept in the settings");
        need(kept(Mark("1.9.9",2)) == null && kept(Mark("1.8.1",3)) == null && kept(Mark("1.8.1",0)) == null && kept(Mark("own",2)) == null && kept(Mark("own",1)) != null,"an unknown mark dropped");

        var start = new ProcessStartInfo();
        Func<string,MfgTried,string> told = (picked,mark) => {
            var x = GraphicsSettings.Defaults(); x.SetSwitch(MfgRelease.Field,picked); entry.mfgTried = mark;
            string release = MfgRelease.Prepare(start,entry,x);
            need((start.EnvironmentVariables.ContainsKey("COROQ_MFG_UNLOCKER_GIVEN_UP") ? start.EnvironmentVariables["COROQ_MFG_UNLOCKER_GIVEN_UP"] : null) == release,"what the engine is told: " + release);
            return release;
        };
        need(told("auto",Mark("1.8.1",2)) == "1.8.1" && entry.mfgTried != null,"on Auto after two missed starts: said in F10");
        need(told("1.7.3",Mark("1.8.1",2)) == null && entry.mfgTried == null && told("1.8.1",Mark("1.8.1",2)) == null && entry.mfgTried == null,"a version picked since: nothing said, its count starts over");
        need(told("1.8.1",Mark("1.8.1",1)) == null && entry.mfgTried != null,"one start missed: still counted");
        need(told("auto",Mark("1.8.1",1)) == null && entry.mfgTried == null,"a start on Auto in between: no longer in a row");
        need(told("auto",null) == null,"never tried");
        need(told("auto",Mark("own",1)) == "own" && entry.mfgTried != null && told("own",Mark("own",1)) == null && entry.mfgTried == null,"the player's own file: said after one stop, a new count once picked again");

        string mine = Path.Combine(root,"release-own"), dll = Path.Combine(mine,"version.dll");
        Directory.CreateDirectory(mine); File.WriteAllBytes(dll,ModFilesChecks.Mod);
        Func<string,string> handed = path => {
            entry.mfgFile = path; entry.mfgTried = null;
            var command = new ProcessStartInfo(); command.EnvironmentVariables.Remove(MfgRelease.FileVariable);
            var x = GraphicsSettings.Defaults(); x.SetSwitch(MfgRelease.Field,"own");
            bool gone = MfgRelease.FileGone(command,entry,x);
            MfgRelease.Prepare(command,entry,x);
            string to = command.EnvironmentVariables[MfgRelease.FileVariable];
            need(gone == (to == null),"a file gone is what the engine is not given: " + path);
            return to;
        };
        need(handed(dll) == dll && handed(Path.Combine(mine,"gone.dll")) == null && handed(null) == null,"the engine is given the file while it is there");
        Func<string,string> keptFile = path => { entry.mfgFile = path; p.Write(prefsHome); return Preferences.Load(prefsHome).library.Single().mfgFile; };
        need(keptFile(dll) == dll && keptFile("version.dll") == null && keptFile(@"\\server\share\version.dll") == null && keptFile(Path.Combine(mine,"notes.txt")) == null,"kept in the settings, a local library only");
        entry.mfgFile = null;
        g.SetSwitch(MfgRelease.Field,"own"); g.Save(game,"launcher"); entry.mfgTried = null;
        File.WriteAllText(report,"cause: crash");
        need(MfgRelease.Missed(game,entry,"own","exit 3, in the world",report,root,at) == 1 && word() == "auto" && entry.mfgTried.Over && MfgRelease.GivenUp(entry,GraphicsSettings.Load(game)) == "own"
            && File.ReadAllText(report) == "cause: crash\nmfg unlocker version: the player's own file, chosen in the settings, did not hold (1 of 1: exit 3, in the world), set back to Auto for the next session by the launcher\n",
            "one stop with the player's own file: Auto");

        g.SetSwitch(MfgRelease.Field,"1.8.1"); g.Save(game,"launcher"); entry.mfgTried = null;
        string file = GraphicsSettings.PathIn(game);
        var raw = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(file)); raw["version"] = 99; File.WriteAllText(file,Files.Json.Serialize(raw));
        need(missed("not loaded",null) == 0 && entry.mfgTried == null,"a newer graphics.json: left as it is");
        Console.WriteLine("mfgRelease: MFG Unlocker's version, its words in " + Locale.Codes.Length + " languages, the variables that hold it, the engine's lines read, a start that holds or not,"
            + " back to Auto after two missed in a row, the mark kept and told to the engine");
    }
}

internal sealed partial class Shell {
    internal static void MfgReleaseWindowChecks(string root,string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("mfgRelease (window): " + what); };
        const string field = MfgRelease.Field, scene = "scene          shown: the title's first frame of 500 draws or more";
        var variables = new[]{MfgUnlocker.Env,MfgRelease.Env,MfgRelease.StreamlineEnv,DlssFgRtx2030.Env}.ToDictionary(name => name,name => Environment.GetEnvironmentVariable(name));
        try {
            foreach (string name in variables.Keys) Environment.SetEnvironmentVariable(name,null);
            var window = new Shell(home,SettingsWindow(home,"en").prefs,true);
            window.CardIs("NVIDIA GeForce RTX 4070",0x10de,12,null,GraphicsSettings.Defaults());
            var entry = window.prefs.library[0];
            string title = Path.Combine(root,"release-title");
            Func<GraphicsSettings> now = () => GraphicsSettings.Load(title);
            Action<string> pick = word => {
                var x = GraphicsSettings.Ensure(title,"en"); x.SetSwitch(field,word); MfgUnlocker.Set(x,true); x.Save(title,"launcher");
                entry.mfgTried = null; entry.mfgFallback = null;
            };
            Func<bool,TimeSpan,TimeSpan,string[],Crash> stop = (forced,lasted,ago,lines) => {
                var stopped = new Crash { Game = entry, Code = 1, EngineCode = 3, Duration = lasted };
                window.GenerationFallBack(stopped,title,true,forced,true,false,forced,MfgReleaseChecks.Journal(lines),DateTime.UtcNow - ago);
                return stopped;
            };
            Func<string[],Crash> soon = lines => stop(false,TimeSpan.FromSeconds(20),TimeSpan.FromSeconds(20),lines);
            Action<string[]> closed = lines => window.MfgReleaseEnded(null,entry,title,MfgReleaseChecks.Journal(lines),DateTime.UtcNow - TimeSpan.FromMinutes(9));
            string chosen = MfgReleaseChecks.Chosen, notLoaded = MfgReleaseChecks.NotLoaded;
            pick("1.8.1");
            var crash = soon(new[]{chosen});
            need(crash.MfgGivenUp == null && crash.MfgFallback == null && entry.mfgFallback == null && now().SwitchWord(field) == "1.8.1" && MfgUnlocker.On(now()) && entry.mfgTried.missed == 1,
                "a first stop before the world: the version stays, and what it unlocks");
            crash = soon(new[]{chosen,scene});
            need(crash.MfgGivenUp == "1.8.1" && crash.MfgFallback == null && now().SwitchWord(field) == "auto" && MfgUnlocker.On(now()) && entry.mfgTried.missed == 2,"a second in a row: Auto, what it unlocks still on");
            crash = soon(new[]{MfgReleaseChecks.Usual});
            need(crash.MfgGivenUp == null && crash.MfgFallback == "before_world" && !MfgUnlocker.On(now()),"Auto's own version stopped as well: the guard of every start");
            pick("1.8.1");
            soon(new[]{chosen}); closed(new[]{chosen,scene});
            need(entry.mfgTried == null,"a start that holds in between");
            soon(new[]{chosen}); closed(new[]{chosen});
            need(entry.mfgTried.missed == 1 && now().SwitchWord(field) == "1.8.1","closed before the world: neither held nor missed");
            crash = stop(false,TimeSpan.FromMinutes(10),TimeSpan.FromMinutes(8),new[]{chosen,scene});
            need(crash.MfgGivenUp == null && crash.MfgFallback == null && entry.mfgTried == null && now().SwitchWord(field) == "1.8.1","a stop long after the world: it held");
            closed(new[]{notLoaded,scene}); closed(new[]{notLoaded,scene});
            need(now().SwitchWord(field) == "auto" && entry.mfgTried.missed == 2 && entry.mfgTried.release == "1.8.1","not loaded twice, the game played: Auto");
            pick("1.8.1");
            crash = stop(true,TimeSpan.FromSeconds(20),TimeSpan.FromSeconds(20),new[]{chosen});
            need(crash.MfgGivenUp == null && entry.mfgTried == null && now().SwitchWord(field) == "1.8.1","a version held by a variable: not counted");
            pick("own");
            crash = stop(false,TimeSpan.FromHours(2),TimeSpan.FromHours(1),new[]{MfgReleaseChecks.Own,scene});
            need(crash.MfgGivenUp == "own" && crash.MfgFallback == null && crash.RouteFallback == null && now().SwitchWord(field) == "auto" && MfgUnlocker.On(now()) && entry.mfgTried.Over,
                "the player's own file, one stop after two hours: set aside, nothing else turned off");
            pick("own"); closed(new[]{MfgReleaseChecks.Own,scene});
            need(entry.mfgTried == null && now().SwitchWord(field) == "own","the player's own file, the game closed by the player: kept");
            closed(new[]{MfgReleaseChecks.Own,MfgReleaseChecks.OwnNotLoaded,scene});
            need(entry.mfgTried.release == "own" && now().SwitchWord(field) == "auto","the player's own file refused by Windows: Auto at once");
            pick("auto");
            crash = soon(new[]{chosen});
            need(crash.MfgGivenUp == null && crash.MfgFallback == null && entry.mfgTried == null && MfgUnlocker.On(now()),"left for Auto during the game: nothing to count, nothing turned off");
            window.CardIs("NVIDIA GeForce RTX 5080",0x10de,16,null,GraphicsSettings.Defaults());
            pick("own");
            crash = soon(new[]{MfgReleaseChecks.OwnBuiltIn});
            need(crash.MfgGivenUp == "own" && crash.MfgFallback == null && now().SwitchWord(field) == "auto" && MfgUnlocker.On(now()),"the player's own file on an RTX 50, one stop: Auto, nothing else turned off");
            pick("own"); closed(new[]{MfgReleaseChecks.OwnBuiltInNotLoaded,scene});
            need(entry.mfgTried.release == "own" && now().SwitchWord(field) == "auto","the player's own file not loaded on an RTX 50: Auto at once");
            pick("own");
            crash = new Crash { Game = entry, Code = 1, EngineCode = 3, Duration = TimeSpan.FromSeconds(20) };
            window.GenerationFallBack(crash,title,true,false,true,false,true,MfgReleaseChecks.Journal(MfgReleaseChecks.OwnBuiltIn),DateTime.UtcNow - TimeSpan.FromSeconds(20));
            need(crash.MfgGivenUp == null && crash.MfgFallback == null && MfgUnlocker.On(now()),"held by a variable on an RTX 50: what serves an RTX 40 stays as it is");

            foreach (string code in new[]{"en","fr","zh-CN"}) {
                var shell = SettingsWindow(home,code);
                var game = shell.prefs.library[0];
                string auto = shell.M("menu.sw.auto"), where = code;
                Action<string,int> card = (gpu,vendor) => {
                    var g = GraphicsSettings.Defaults(); g.Upscaler = "dlss"; g.FrameGeneration = "2x"; MfgUnlocker.Set(g,true);
                    where = code + " " + gpu;
                    BuildUpscaling(shell,"mfgRelease",gpu,vendor,12,null,g);
                };
                Func<SettingRow> row = () => shell.RowNow(field);
                foreach (string gpu in new[]{"NVIDIA GeForce RTX 4070","NVIDIA GeForce RTX 3070","NVIDIA GeForce RTX 2080"}) {
                    card(gpu,0x10de);
                    need(row() != null && row().Free && row().Labels.SequenceEqual(new[]{auto,"1.7.3","1.8.1"}) && row().At == 0 && row().Kind == (SettingRow.Lists ? RowKind.Drop : RowKind.Step),where + ": a list, on Auto");
                    need(row().When == SettingRow.Next && row().Flag != null && MenuMap.HomeOf(field).Id == "advanced_frame_generation" && shell.RowSaid(field).Contains(shell.M(MfgRelease.Label + ".help")),
                        where + ": unofficial, at the next start, its help");
                    foreach (string release in MfgRelease.Releases) {
                        shell.RowPick(field,release);
                        need(shell.demoGraphics.SwitchWord(field) == release && row().Value == release,where + ": " + release + " picked");
                    }
                    shell.RowPick(field,auto);
                    need(shell.demoGraphics.Field(field) == null,where + ": Auto, no key");
                    bool unlock = gpu.Contains("4070");
                    if (unlock) MfgUnlocker.Set(shell.demoGraphics,false); else DlssFgRtx2030.Set(shell.demoGraphics,false);
                    need(!row().Free && row().Apart && row().Lock == shell.M(MfgRelease.Label + (unlock ? ".why.unlock" : ".why.route")),where + ": grey while what it serves is off (" + row().Lock + ")");
                }
                card("NVIDIA GeForce RTX 5080",0x10de);
                need(row() != null && row().Free && row().Labels.SequenceEqual(new[]{auto}) && row().At == 0,where + ": Auto alone (" + (row() == null ? "no row" : row().Lock) + ")");
                need(shell.RowSaid(field).Contains(shell.M(MfgRelease.BuiltInKey)) && !shell.RowSaid(field).Contains(shell.M(MfgRelease.Label + ".help")),where + ": what it is for");
                shell.demoGraphics.SetSwitch(field,"1.8.1"); MfgUnlocker.Set(shell.demoGraphics,false);
                need(row().Free && !row().Apart && row().Labels.SequenceEqual(new[]{auto}) && row().Value == auto,where + ": a version saved with another card, not used");
                foreach (var other in new Dictionary<string,int> { {"NVIDIA GeForce GTX 1660",0x10de}, {"AMD Radeon RX 7900 XTX",0x1002}, {"Intel(R) Arc(TM) B580 Graphics",0x8086} }) {
                    card(other.Key,other.Value);
                    need(row() == null && !shell.pane.Rows.ContainsKey(field),where + ": no row");
                }

                Environment.SetEnvironmentVariable(MfgRelease.Env,"1.8.1");
                card("NVIDIA GeForce RTX 4070",0x10de);
                need(row().Lock == shell.ForcedBy(MfgRelease.Env) && row().Value == "1.8.1",where + ": its variable");
                Environment.SetEnvironmentVariable(MfgUnlocker.Env,"1.7.3");
                need(row().Lock == shell.ForcedBy(MfgUnlocker.Env) && row().Value == "1.7.3",where + ": the older variable goes first");
                card("NVIDIA GeForce RTX 5080",0x10de);
                need(row().Lock == shell.ForcedBy(MfgUnlocker.Env) && row().Value == auto,where + ": a version named by hand, not used");
                Environment.SetEnvironmentVariable(MfgRelease.Env,null); Environment.SetEnvironmentVariable(MfgUnlocker.Env,"0");
                need(row().Lock == shell.ForcedBy(MfgUnlocker.Env) && row().FixLabel == null,where + ": turned off by hand");
                Environment.SetEnvironmentVariable(MfgUnlocker.Env,null);

                string gone = shell.MfgGivenUpText("1.8.1");
                game.mfgTried = MfgReleaseChecks.Mark("1.8.1",1);
                card("NVIDIA GeForce RTX 4070",0x10de);
                need(gone.Contains("1.8.1") && !shell.RowSaid(field).Contains(gone),where + ": one start missed, not a word");
                game.mfgTried = MfgReleaseChecks.Mark("1.8.1",2);
                need(shell.RowSaid(field).Contains(gone) && row().Free && row().At == 0,where + ": set back to Auto, said on its row");
                shell.RowPick(field,"1.8.1");
                need(game.mfgTried == null && shell.demoGraphics.SwitchWord(field) == "1.8.1" && !shell.RowSaid(field).Contains(gone),where + ": picked again, a new count");
                MfgOwnRow(root,shell,game,card,need);
                var note = shell.MfgGivenUpNote(new Crash { Game = game, Code = 1, MfgGivenUp = "1.8.1" });
                need(LogicalTexts(note).SequenceEqual(new[]{shell.M(MfgRelease.Label),gone}) && !LogicalAll<Button>(note).Any(),where + ": said after the stop (" + String.Join(" | ",LogicalTexts(note)) + ")");
            }
            MfgReleaseTold(root,need);
        } finally { foreach (var pair in variables) Environment.SetEnvironmentVariable(pair.Key,pair.Value); }
        Console.WriteLine("mfgRelease (window): a list on RTX 20, 30 and 40, Auto and the player's own file alone on RTX 50, grey while what it serves is off, no row elsewhere; two starts missed in a row set it back to Auto and turn nothing else off; said on its row, after the stop and to the next start");
    }
    static void MfgOwnRow(string root,Shell shell,GameEntry game,Action<string,int> card,Action<bool,string> need) {
        const string field = MfgRelease.Field;
        string own = shell.M(MfgRelease.OwnKey), choose = shell.T("chooseFile"), where = shell.locale.Code + ": the player's own file";
        string folder = Directory.CreateDirectory(Path.Combine(root,"release-row-" + shell.locale.Code)).FullName, dll = Path.Combine(folder,"version.dll"), text = Path.Combine(folder,"notes.dll");
        File.WriteAllBytes(dll,ModFilesChecks.Mod); File.WriteAllText(text,"not a library");
        Func<SettingRow> row = () => shell.RowNow(field);
        string note = GameMenu.Format(shell.M(MfgRelease.OwnNoteKey),"version.dll"), gone = shell.MfgGivenUpText(MfgRelease.Own);
        string streamline = GameMenu.Format(shell.M(MfgRelease.OwnStreamlineKey),MfgRelease.StreamlineEnv);
        try {
            foreach (string gpu in new[]{"NVIDIA GeForce RTX 5080","NVIDIA GeForce RTX 4070","NVIDIA GeForce RTX 3070","NVIDIA GeForce RTX 2080"}) {
                bool builtIn = gpu.Contains("5080"), unlock = gpu.Contains("4070");
                string auto = shell.M("menu.sw.auto"), other = builtIn ? auto : "1.8.1";
                game.mfgFile = null; game.mfgTried = null;
                card(gpu,0x10de);
                need(row().FixLabel == choose && !row().Asks && !row().Labels.Contains(own),where + ", " + gpu + ": a button, no choice before a file is given");
                UnlockerFileProbe = () => null; row().Fix();
                need(game.mfgFile == null && shell.demoGraphics.SwitchWord(field) == "auto",where + ": closed without a file");
                UnlockerFileProbe = () => text;
                string why = null; try { row().Fix(); } catch (Problem e) { why = shell.locale.T(e.Message,e.Args); }
                need(why == shell.T("modsRefusal","notes.dll",shell.T("modsBroken")) && game.mfgFile == null,where + ": a file that is no library (" + why + ")");
                UnlockerFileProbe = () => dll; row().Fix();
                need(game.mfgFile == dll && shell.demoGraphics.SwitchWord(field) == "own" && row().Value == own && shell.RowSaid(field).Contains(note),where + ": given, picked, said");
                need(row().Labels.SequenceEqual(builtIn ? new[]{auto,own} : new[]{auto,"1.7.3","1.8.1",own}),where + ", " + gpu + ": its choices (" + String.Join(" | ",row().Labels) + ")");
                need(row().Warn == null,where + ", " + gpu + ": nothing to warn of");
                foreach (var asked in new Dictionary<string,bool> { {"1",true}, {" ON ",true}, {"0",false}, {"2",false} }) {
                    Environment.SetEnvironmentVariable(MfgRelease.StreamlineEnv,asked.Key);
                    need(row().Warn == (asked.Value && (builtIn || unlock) ? streamline : null) && row().Value == own && row().Free,where + ", " + gpu + ": Streamline asked with \"" + asked.Key + "\"");
                }
                Environment.SetEnvironmentVariable(MfgRelease.StreamlineEnv,"1");
                shell.RowPick(field,other);
                need(row().Warn == null,where + ", " + gpu + ": Streamline keeps nothing out while the file is not picked");
                Environment.SetEnvironmentVariable(MfgRelease.StreamlineEnv,null);
                need(row().Value == other && row().Labels.Contains(own) && !shell.RowSaid(field).Contains(note),where + ", " + gpu + ": still a choice while another is picked");
                game.mfgTried = MfgReleaseChecks.Mark("own",1); shell.demoGraphics.SetSwitch(field,null);
                need(shell.RowSaid(field).Contains(gone) && row().Labels.Contains(own),where + ": set aside, said on its row, still there to be picked");
                shell.RowPick(field,own);
                need(game.mfgTried == null && shell.demoGraphics.SwitchWord(field) == "own" && !shell.RowSaid(field).Contains(gone),where + ": picked again");
                DlssFgRtx2030.Set(shell.demoGraphics,unlock); MfgUnlocker.Set(shell.demoGraphics,false);
                need(row().Free == builtIn && (row().FixLabel == choose) == builtIn && !row().Asks,where + ", " + gpu + ": no button while what it serves is off, and nothing else to turn on with an RTX 50");
            }
            foreach (var none in new Dictionary<string,int> { {"NVIDIA GeForce GTX 1660",0x10de}, {"AMD Radeon RX 7900 XTX",0x1002}, {"Intel(R) Arc(TM) B580 Graphics",0x8086} }) {
                card(none.Key,none.Value);
                need(row() == null,where + ", " + none.Key + ": no row, a file known or not");
            }
        } finally { UnlockerFileProbe = null; game.mfgFile = null; game.mfgTried = null; }
    }
    static void MfgReleaseTold(string root,Action<bool,string> need) {
        ProcessStartInfo started = null;
        bool quiet = NoWindowsNotice;
        LaunchProbe = start => started = start; EngineRunningProbe = () => false; EnginePidsProbe = () => new int[0]; NoWindowsNotice = true;
        try {
            foreach (string picked in new[]{"auto","1.7.3"}) {
                string folder = Directory.CreateDirectory(Path.Combine(root,"release-told-" + picked)).FullName;
                var shell = new Shell(Directory.CreateDirectory(Path.Combine(folder,"home")).FullName,new Preferences { onboarded = true, language = "en", lastVersion = Product.Version, whatsNewSeen = Product.Version,
                    data = Path.Combine(folder,"data"), cache = Path.Combine(folder,"cache") },false);
                var game = shell.AddGame(StandInTitle(folder,"title")); game.shaders = "ready"; game.preload = false;
                game.mfgTried = MfgReleaseChecks.Mark("1.8.1",2);
                shell.commitAccepted = true;
                var g = GraphicsSettings.Ensure(shell.TitleHome(game),"en"); g.SetSwitch(MfgRelease.Field,picked); g.Save(shell.TitleHome(game),"launcher");
                shell.current = null; shell.Go("home");
                started = null;
                shell.Launch(game);
                need(started != null,"a start on " + picked);
                need(started.EnvironmentVariables[MfgRelease.GivenUpVariable] == (picked == "auto" ? "1.8.1" : null) && (game.mfgTried != null) == (picked == "auto"),"what the engine is told on " + picked);
                shell.Close();
            }
        } finally { LaunchProbe = null; EngineRunningProbe = null; EnginePidsProbe = null; NoWindowsNotice = quiet; }
    }
}
}
