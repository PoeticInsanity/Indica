// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal static void ConsoleMomentsChecks(string root,string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("consoleMoments: " + what); };
        UiContext();
        need(NextConsoleOf(null,"series-s","series-x") == "series-s" && NextConsoleOf("series-x","series-s","series-x") == "series-x"
            && NextConsoleOf(null,null,"series-s") == "series-s","the next start: the request, else the game's, else the launcher's");
        string title = Path.Combine(root,"title-console"); Directory.CreateDirectory(title);
        File.WriteAllText(Path.Combine(title,"MicrosoftGame.config"),"<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(Path.Combine(title,"title.exe"),"a stand-in, not a title");
        var started = new List<GameEntry>();
        WarmProbe = x => started.Add(x); BackgroundProbe = x => started.Add(x);
        try {
            var shell = ShellIn(home,new Preferences { onboarded = true, language = "en", console = "series-x" });
            var g = shell.AddGame(Path.Combine(title,"title.exe"));
            g.console = "series-s"; g.shaders = "ready"; g.pipelines = 4000; g.prepared = 4000;
            string titleHome = shell.TitleHome(g);
            Func<List<string>> play = () => { var face = shell.FaceOf(g); return new List<string> { face.Label, face.Sub, face.Status }; };
            Func<List<string>> options = () => { shell.current = g; return shell.RowSaid("console_request"); };
            string s = shell.T("seriesS"), x = shell.T("seriesX"), nextX = shell.T("consoleNextLaunch",x), nextS = shell.T("consoleNextLaunch",s);
            shell.playing = true; shell.playGame = g; shell.sessionConsole = "series-s";
            need(!play().Any(t => t.Contains(nextX) || t.Contains(nextS)),"started in S: Play names no other console (" + String.Join(" | ",play()) + ")");
            need(!options().Contains(shell.T("consoleThisSession",s)),"started in S: the launch options name no other console");
            var asked = GraphicsSettings.Load(titleHome); asked.ConsoleRequest = "series-x"; asked.Save(titleHome,"engine");
            need(play().Contains(nextX),"X asked: Play names the next launch's X (" + String.Join(" | ",play()) + ")");
            need(options().Contains(shell.T("consoleThisSession",s)),"X asked: the launch options say this session runs S");
            shell.playing = false; shell.playGame = null; shell.sessionConsole = null;
            need(!options().Contains(shell.T("consoleThisSession",s)) && shell.NextConsoleOf(g) == "series-x","ended: the next start's X alone");
            need(g.console == "series-s" && g.shaders == "ready" && g.prepared == 4000 && started.Count == 0 && shell.warmGame == null
                && GraphicsSettings.Load(titleHome).ConsoleRequest == "series-x","looking: no request taken, no preparation, the shaders as they were");
            need(GraphicsSettings.Load(titleHome).TakeConsoleRequest(g,titleHome) && g.console == "series-x","started again: the request taken at the start");
            shell.playing = true; shell.playGame = g; shell.sessionConsole = "series-x";
            need(!play().Any(t => t.Contains(nextS) || t.Contains(nextX)) && !options().Contains(shell.T("consoleThisSession",x)),"started again in X: X alone");
            shell.playing = false; shell.playGame = null; shell.sessionConsole = null;
            asked = GraphicsSettings.Load(titleHome); asked.ConsoleRequest = "series-x"; asked.Save(titleHome,"engine");
            shell.ChooseConsole(g,"series-s");
            need(g.console == "series-s" && GraphicsSettings.Load(titleHome).ConsoleRequest == null && shell.NextConsoleOf(g) == "series-s","the page's choice: the other request dropped");
            shell.playing = true; shell.playGame = g; shell.sessionConsole = "series-s";
            shell.ChooseConsole(g,"series-x");
            need(g.console == "series-x" && GraphicsSettings.Load(titleHome).ConsoleRequest == "series-x" && options().Contains(shell.T("consoleThisSession",s)),
                "chosen on the page during the game: asked in the file, where the game's menu reads it");
            shell.ChooseConsole(g,"series-s");
            need(g.console == "series-s" && GraphicsSettings.Load(titleHome).ConsoleRequest == "series-s" && !options().Contains(shell.T("consoleThisSession",s)),"back to the console of this session");
            shell.playing = false; shell.playGame = null; shell.sessionConsole = null;
            foreach (string code in Locale.Codes) {
                var l = new Locale(code,code);
                need(l.T("consoleNextLaunch","Series X").Contains("Series X") && l.T("consoleThisSession","Series S").Contains("Series S") && l.T("consoleNewGames").Length > 0,"the words in " + code);
            }
        } finally { WarmProbe = null; BackgroundProbe = null; }
        foreach (string code in Locale.Codes) {
            var window = SettingsWindow(home,code);
            string said = GameMenu.Format(window.M("upscaler.status.for_console"),GameMenu.Choice("fsr",code));
            Func<string,string,string,bool> says = (console,upscaler,made) => {
                var g = GraphicsSettings.Defaults(); g.ConsoleRequest = console; g.Upscaler = upscaler; g.FrameGeneration = made;
                window.CardIs("AMD Radeon RX 6600",0x1002,8,null,g);
                return window.RowSaid("upscaler").Contains(said);
            };
            need(said.Contains("FSR") && said.IndexOf('{') < 0 && says("series-s","off","off"),code + ": upscaling off on Series S, FSR named (" + said + ")");
            need(!says("series-x","off","off") && !says("series-s","fsr","off") && !says("series-s","off","2x"),code + ": nothing on Series X, with an upscaler or with generated frames");
        }
        Console.WriteLine("consoleMoments: started in S, X asked during the game (both named), ended (X), started again (X alone); looking takes no request and prepares nothing;"
            + " upscaling off names FSR on Series S alone, in " + Locale.Codes.Length + " languages");
    }

    static void SmallCard(Shell shell,long mb,bool shares = false) {
        shell.hardware = Hardware.Sample();
        var gpu = shell.hardware.gpus[0];
        gpu.name = "NVIDIA GeForce RTX 4060"; gpu.vram = mb << 20; gpu.budget = null; gpu.uma = shares;
    }
    static string SaidOf(Shell shell,GameEntry g) {
        shell.FinishSettings();
        var asked = GraphicsSettings.Load(shell.TitleHome(g));
        var saved = Preferences.Load(shell.home).library.FirstOrDefault(x => x.path == g.path);
        return String.Join(" ",new object[]{ g.console, g.shaders, g.prepared, g.fullLeft, PrepText(g), "asked " + asked.ConsoleRequest, "taken up " + (shell.bgWarm == g) + " " + shell.warmFull,
            "saved " + (saved == null ? "nowhere" : saved.console) });
    }
    internal static void SeriesXStripChecks(string root,string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("seriesXStrip: " + what); };
        UiContext(); Motion.Still = true;
        Func<long,bool?,bool> past = (mb,shares) => SeriesXPast(new Gpu { vram = mb << 20, uma = shares });
        need(new long[]{ 3965, 5955, 7957, 8146, 8192 }.All(mb => past(mb,false) && past(mb,null) && !past(mb,true)),"a card of less than 10 GB, not a chip that shares the PC's memory");
        need(!SeriesXPast(null) && !new long[]{ 128, 421, 10053, 10195, 11106, 12242, 15977 }.Any(mb => past(mb,false)),"no card, a card of 10 GB or more");

        const string seriesX = "series-x", seriesS = "series-s";
        var started = new List<GameEntry>();
        WarmProbe = x => started.Add(x); BackgroundProbe = x => started.Add(x);
        try {
            int made = 0;
            foreach (string code in Locale.Codes) {
                string sentence = GameMenu.Text(code,"panel.help.console_small_card"), away = new Locale(code,code).T("consoleToSeriesS");
                need(sentence.Contains("Series X") && sentence.Contains("Series S") && away.Contains("Series S") && !away.Contains("Series X"),"the words in " + code);
                Func<Shell,Border> strip = shell => { shell.page = "details"; shell.detailsTab = "overview"; shell.RenderPage(false); return Logical(shell.stage).OfType<Border>().FirstOrDefault(b => NameOf(b) == sentence); };
                Func<long,bool,Shell> window = (mb,asks) => {
                    started.Clear();
                    var shell = ShellIn(home,new Preferences { onboarded = true, language = code, console = seriesX });
                    SmallCard(shell,mb);
                    var g = shell.AddGame(PrepTitle(root,"title-strip-" + ++made));
                    Action<int,int> ready = (n,left) => {
                        g.shaders = "ready"; g.essentialTotal = g.pipelines = g.prepared = n; g.fullChecked = true; g.fullLeft = left; g.manifestTotal = g.manifestBuildable = n + left; g.shaderCache = shell.CacheKey;
                    };
                    ready(5792,0);
                    shell.ChooseConsole(g,seriesS);
                    ready(5100,90000);
                    shell.ChooseConsole(g,seriesX);
                    shell.warmGame = null; shell.bgWarm = null; started.Clear();
                    if (asks) { var asked = GraphicsSettings.Load(shell.TitleHome(g)); asked.ConsoleRequest = seriesX; asked.Save(shell.TitleHome(g),"engine"); }
                    shell.current = g;
                    return shell;
                };
                foreach (bool asks in new[]{ false, true }) {
                    string what = code + (asks ? ", Series X asked in the game: " : ": ");
                    var set = window(7957,asks); var bySetting = set.current;
                    set.RowChoose("console_request",1);
                    string wanted = SaidOf(set,bySetting);
                    var shell = window(7957,asks); var g = shell.current;
                    var shown = strip(shell);
                    need(shown != null,what + "nothing said on the game's page");
                    ClickOn(ButtonIn(shown,away));
                    need(g.console == seriesS && g.prepared == 5100 && started.Count == 1 && SaidOf(shell,g) == wanted,what + "the button did " + SaidOf(shell,g) + ", the setting " + wanted);
                    need(!shell.prefs.seriesXKept && !Logical(shell.stage).OfType<Border>().Any(b => NameOf(b) == sentence),what + "still said on Series S");
                    shell.ChooseConsole(g,seriesX);
                    need(strip(shell) != null,what + "said no more, back on Series X");
                }
                var at = window(7957,false); var game = at.current;
                at.playing = true; at.playGame = game; at.sessionConsole = seriesX;
                ClickOn(ButtonIn(strip(at),away));
                need(game.console == seriesS && GraphicsSettings.Load(at.TitleHome(game)).ConsoleRequest == seriesS && strip(at) == null,code + ": pressed during the game: not asked for the next start");
                at.playing = false; at.playGame = null; at.sessionConsole = null;

                at = window(7957,false); game = at.current;
                Func<List<string>> help = () => at.RowSaid("console_request");
                need(at.RowNow("console_request").Warn == sentence && help().Contains(sentence) && help().Contains(at.M("menu.part.memory")),code + ": the setting does not say it on Series X");
                at.ChooseConsole(game,seriesS);
                need(at.RowNow("console_request").Warn != sentence && at.RowNow("console_request").Notes.Contains(sentence) && help().Contains(sentence),code + ": the setting does not say it on Series S");
                at.ChooseConsole(game,seriesX);
                ClickOn(ButtonIn(strip(at),at.T("close")));
                at.FinishSettings();
                need(strip(at) == null && game.console == seriesX && Preferences.Load(home).seriesXKept,code + ": closed, and still there or not kept");
                need(at.RowNow("console_request").Warn == null && help().Contains(sentence),code + ": closed, the setting still warns");
                at.ChooseConsole(game,seriesS); at.ChooseConsole(game,seriesX);
                need(strip(at) == null,code + ": closed, said again after a change");
                at.FinishSettings();
                var next = ShellIn(home,Preferences.Load(home)); SmallCard(next,7957); next.current = next.prefs.library.First(x => x.path == game.path);
                need(next.NextConsoleOf(next.current) == seriesX && strip(next) == null,code + ": closed, back at the next start");
            }

            var en = new Preferences { onboarded = true, language = "en", console = seriesX };
            var some = ShellIn(home,en); var one = some.AddGame(PrepTitle(root,"title-strip-cards")); some.current = one;
            string told = some.M("panel.help.console_small_card"), over = some.T("vramFitOver","\u00A7","\u00A7").Split('\u00A7')[0];
            Func<string,Border> band = start => { some.page = "details"; some.detailsTab = "overview"; some.RenderPage(false); return Logical(some.stage).OfType<Border>().FirstOrDefault(b => NameOf(b).StartsWith(start,StringComparison.Ordinal)); };
            foreach (long mb in new long[]{ 10053, 12242, 15977 }) {
                SmallCard(some,mb);
                need(band(told) == null && !some.RowSaid("console_request").Contains(told),mb + " MB: said on a card with the room for Series X");
            }
            SmallCard(some,512,true);
            need(band(told) == null && !some.RowSaid("console_request").Contains(told),"said on a chip that shares the PC's memory");
            SmallCard(some,7957);
            Action<string,string> picture = (resolution,made2x) => {
                var g = GraphicsSettings.Load(some.TitleHome(one));
                g.Upscaler = "dlss"; g.DlssMode = "performance"; g.TextureDetail = 0; OutputShapes.ChooseResolution(g,resolution,null,null); g.FrameGeneration = made2x; OutputShapes.SetShape(g,"16:9");
                g.Save(some.TitleHome(one),"launcher");
            };
            picture("3840x2160","2x");
            need(band(told) != null && band(over) == null,"one notice at a time");
            en.seriesXKept = true;
            need(band(over) == null,"Series X kept: told that it does not fit, with nothing that would make it fit");
            picture("1920x1080","2x");
            need(ButtonIn(band(over),some.T("vramFitReduce")) != null,"Series X kept: no word of what would make it fit");
            some.ChooseConsole(one,seriesS);
            need(band(over) == null,"Series S fits");

            File.WriteAllText(GraphicsSettings.PathIn(some.TitleHome(one)),"{\"format\":\"coroq-graphics\",\"version\":99}");
            some.ChooseConsole(one,seriesX); en.seriesXKept = false;
            need(band(told) != null && ButtonIn(band(told),some.T("consoleToSeriesS")) == null,"settings of a newer Coroq: a button that could not do it all");
            File.Delete(GraphicsSettings.PathIn(some.TitleHome(one)));

            foreach (string console in GameEntry.Consoles) foreach (string resolution in new[]{ "1920x1080", "2560x1440" }) {
                one.console = console; picture(resolution,"off");
                var settings = GraphicsSettings.Load(some.TitleHome(one));
                var here = some.FitCard(settings,one); var there = CliExtras.CardFor(settings,some.hardware,one,en);
                need(FitSignature(here,VramFit.Choice.Of(settings,some.SettingsGpu)) == FitSignature(there,VramFit.Choice.Of(settings,some.SettingsGpu)) && here.Vendor == there.Vendor && here.StreamMib > 0,
                    console + " " + resolution + ": the window and the command line count another card");
            }
        } finally { WarmProbe = null; BackgroundProbe = null; }
        Console.WriteLine("seriesXStrip: on a card of less than 10 GB in Series X, one sentence on the game's page; its button does what the setting does (console, request, shaders of Series S taken up again), in a game too;"
            + " closed, it stays away; the setting says it as well; nothing from 10 GB on, nor on a chip that shares the PC's memory; the command line counts the same card");
    }
}
}
