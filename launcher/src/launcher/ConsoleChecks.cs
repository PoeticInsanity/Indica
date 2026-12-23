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
}
}
