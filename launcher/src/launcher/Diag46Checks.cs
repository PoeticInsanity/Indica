// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal static void CardDiag46Checks(string home) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("cardDiag46: " + what); };
        var english = new Locale("en");
        foreach (string code in Locale.Codes) {
            var own = new Locale(code);
            need(own.Code == code,code + ": its own file (" + own.Code + ")");
            string text = own.Strings.ContainsKey("cardDiagnosticsHint") ? own.Strings["cardDiagnosticsHint"] : null;
            need(!String.IsNullOrWhiteSpace(text) && text == text.Trim() && text.IndexOf('{') < 0,code + ": cardDiagnosticsHint in its own file");
            need(code == "en" || text != english.Strings["cardDiagnosticsHint"],code + ": cardDiagnosticsHint translated");
        }

        foreach (string code in Locale.Codes) {
            var p = new Preferences { onboarded = true, language = code };
            var shell = new Shell(home,p,true);
            shell.lastPageFailure = null;
            var panel = new StackPanel();
            shell.BuildSection("privacy",panel);
            need(shell.lastPageFailure == null,code + ": Privacy built" + (shell.lastPageFailure == null ? "" : ": " + shell.lastPageFailure.Message));
            var texts = LogicalTexts(panel).ToList();
            int at = texts.IndexOf(shell.T("cardDiagnostics"));
            need(at >= 0 && at + 1 < texts.Count && texts[at + 1] == shell.T("cardDiagnosticsHint"),code + ": the row, its label and its line");
        }

        var prefs = new Preferences { cardDiagnostics = true };
        bool clean = Product.CleanEngineEnvironment;
        try {
            Product.CleanEngineEnvironment = true;
            need(!Product.SpendCardDiagnostics(prefs) && prefs.cardDiagnostics,"an agent's start spends nothing");
            Product.CleanEngineEnvironment = false;
            var first = new ProcessStartInfo();
            foreach (string name in Product.CardDiagnosticVariables) first.EnvironmentVariables.Remove(name);
            Product.ApplyCardDiagnostics(first,prefs,false);
            need(Product.CardDiagnosticVariables.All(n => first.EnvironmentVariables[n] == "1"),"the game's start given the variables");
            need(Product.SpendCardDiagnostics(prefs) && !prefs.cardDiagnostics,"the switch back to off once given");
            var next = new ProcessStartInfo();
            foreach (string name in Product.CardDiagnosticVariables) next.EnvironmentVariables.Remove(name);
            Product.ApplyCardDiagnostics(next,prefs,false);
            need(Product.CardDiagnosticVariables.All(n => !next.EnvironmentVariables.ContainsKey(n)) && !Product.SpendCardDiagnostics(prefs),"the next start: nothing");
        } finally { Product.CleanEngineEnvironment = clean; }
        Console.WriteLine("cardDiag46: the row of Privacy and its line, the cost and the next game, in " + Locale.Codes.Length + " languages,"
            + " one game given the variables then the switch off, an agent's start untouched");
    }

    internal static void MarkersLoss46Checks(string root,string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("markersLoss46: " + what); };
        System.Windows.Media.RenderOptions.ProcessRenderMode = System.Windows.Interop.RenderMode.SoftwareOnly;
        UiContext();
        string h = Path.Combine(home,"markers46"), title = Path.Combine(root,"title46"), mark = Path.Combine(h,LostCard.Mark);
        foreach (string dir in new[]{ h, title }) { if (Directory.Exists(dir)) Directory.Delete(dir,true); Directory.CreateDirectory(dir); }
        File.WriteAllText(Path.Combine(title,"MicrosoftGame.config"),
            "<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(Path.Combine(title,"title.exe"),"a stand-in, not a title");
        Action<string,string> lose = (line,ours) => File.WriteAllText(mark,line + "\n" + (ours == null ? "" : ours + "\n"));
        const string Lost = "unix time 1796851931, coroq 1.6.0, lost after 900 s, traced ";
        bool running = false, clean = Product.CleanEngineEnvironment, still = Motion.Still, quiet = NoWindowsNotice;
        string byItself = Environment.GetEnvironmentVariable(LostCard.ByItself);
        ProcessStartInfo start = null;
        GpuMarkers.EngineProbe = () => running;
        try {
            Environment.SetEnvironmentVariable(LostCard.ByItself,null);
            need(LostCard.Read(h) == null,"K1 no mark: nothing");
            File.WriteAllText(Path.Combine(h,RunningMark),"unix time 1796851200, process 12345, coroq 1.6.0\n");
            need(UnfinishedSession(h) != null && LostCard.Read(h) == null,"K1 an unclean end alone is no lost card");
            foreach (var said in new[]{ new[]{ null,"True True" }, new[]{ "ours: flow shaders","True True" }, new[]{ "ours: flow","True False" }, new[]{ "ours: shaders","False True" },
                    new[]{ "ours: none","False False" }, new[]{ "ours:","True True" }, new[]{ "ours: other","True True" } }) {
                lose(Lost + "0",said[0]);
                var read = LostCard.Read(h);
                need(read != null && read.Line == Lost + "0" && read.Flow + " " + read.Shaders == said[1],"K2 what ran: " + (said[0] ?? "not said"));
            }
            lose("unix time 1796851931, coroq 1.5.1",null);
            need(LostCard.Read(h) != null,"K2 the short mark of an earlier version");
            foreach (string traced in new[]{ "1","2","10" }) { lose(Lost + traced,null); need(LostCard.Read(h) == null,"K2 left by an earlier version for later sessions: " + traced); }
            lose(Lost + "0","ours: flow shaders");
            running = true; need(LostCard.Read(h) == null,"K3 an engine running: its own session's mark"); running = false;

            Motion.Still = true; NoWindowsNotice = true;
            EngineRunningProbe = () => false; EnginePidsProbe = () => new int[0]; CommitRowProbe = null; Product.CleanEngineEnvironment = false;
            LaunchProbe = s => start = s;
            Func<string,Shell> open = code => {
                var made = new Shell(h,new Preferences { onboarded = true, language = code },false);
                var entry = made.AddGame(Path.Combine(title,"title.exe")); entry.preload = false; entry.shaders = "ready";
                made.commitAccepted = true; start = null;
                return made;
            };
            Func<Shell,string[]> asked = s => LogicalTexts(s.overlay).ToArray();
            Func<bool> started = () => { Pump(() => start != null,8000); return start != null; };
            Action<Shell,string> press = (s,key) => LogicalAll<Button>(s.TopLayer.Face).First(b => NameOf(b) == s.T(key))
                .RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
            Func<string[]> given = () => Product.CardDiagnosticVariables.Where(v => start.EnvironmentVariables[v] == "1").ToArray();
            foreach (string code in Locale.Codes) {
                var s = open(code); var g = s.prefs.library[0];
                s.Launch(g,true);
                var texts = asked(s); string all = String.Join("\n",texts);
                need(start == null && texts.Contains(s.T("lostCardTitle")),code + ": told before the game starts");
                need(all.Contains(s.T("lostCardPaused",s.M("menu.sw.middle_image") + s.Comma + s.T("lostCardShaders"))) && all.Contains(s.T("lostCardBody")),code + ": what is paused, and what the diagnostics cost: " + all);
                need(all.IndexOf('{') < 0 && NameOf(s.TopLayer.Enter()) == s.T("lostCardPlay"),code + ": Enter plays normally");
                press(s,"lostCardPlay");
                need(started() && given().Length == 0 && !s.prefs.cardDiagnostics,code + ": played normally, no diagnostics");
                start = null; s.Launch(g,true);
                need(started(),code + ": asked once");
            }
            {
                var s = open("en"); var g = s.prefs.library[0];
                s.Launch(g,true); press(s,"lostCardTrace");
                need(started() && given().Length == Product.CardDiagnosticVariables.Length,"K4 one session with diagnostics: " + String.Join(" ",given()));
                need(!s.prefs.cardDiagnostics,"K4 that session alone");
                File.Delete(mark); start = null; s.Launch(g,true);
                need(started() && given().Length == 0,"K4 the next one as before");
            }
            foreach (var paused in new[]{ new[]{ "ours: flow","auto","flow" }, new[]{ "ours: flow","on","" }, new[]{ "ours: flow shaders","off","shaders" }, new[]{ "ours: none","auto","" } }) {
                lose(Lost + "0",paused[0]);
                var s = open("en"); var g = s.prefs.library[0]; string folder = s.TitleHome(g);
                var graphics = GraphicsSettings.Ensure(folder,"en"); graphics.SetSwitch(SwitchKeys.MiddleImage,paused[1]); graphics.Save(folder,"launcher");
                s.Launch(g,true); string all = String.Join("\n",asked(s)), flow = s.M("menu.sw.middle_image");
                need(all.Contains(s.T("lostCardBody")) && all.Contains(flow) == (paused[2] == "flow") && all.Contains(s.T("lostCardShaders")) == (paused[2] == "shaders"),"K5 " + String.Join(", ",paused) + ": " + all);
            }
            foreach (string code in Locale.Codes) foreach (bool twice in new[]{ true,false }) {
                lose(Lost + "0","ours: none");
                var s = open(code); var g = s.prefs.library[0]; string folder = s.TitleHome(g), generation = Path.Combine(h,GenerationMark);
                var graphics = GraphicsSettings.Ensure(folder,"en"); graphics.FrameGeneration = "2x"; graphics.FrameGenerator = null; graphics.Save(folder,"launcher");
                s.hardware = CardOf("NVIDIA GeForce RTX 5080",0x10de,16); s.hardware.gpus[0].driver = "32.0.16.2114";
                File.WriteAllText(generation,"coroq " + Product.Version + ", driver 32.0.16.2114, lost " + (twice ? 2 : 1) + ", by dlss, with auto\n");
                s.Launch(g,true); string all = String.Join("\n",asked(s)), why = s.T("pair",s.M("panel.frame_generation"),s.M("menu.fg_lost"));
                need(all.Contains(s.T("lostCardBody")) && all.Contains(why) == twice,code + ": K5b frame generation after " + (twice ? "two losses" : "one loss") + ": " + all);
                need(!all.Contains("menu.fg_lost") && all.Contains("F10") == twice,code + ": K5b in words: " + all);
                need(GraphicsSettings.Load(folder).FrameGeneration == "2x",code + ": K5b the choice is kept");
                graphics.FrameGeneration = "off"; graphics.Save(folder,"launcher"); File.Delete(generation);
            }
            lose(Lost + "0",null);
            {
                var s = open("en"); var g = s.prefs.library[0]; string error;
                s.prefs.cardDiagnostics = true; s.Launch(g,true);
                need(started() && given().Length == Product.CardDiagnosticVariables.Length,"K6 the diagnostics already chosen in the settings: nothing to ask");
                CliRun = Cli.Parse(new[]{ "launch","1" },out error); start = null;
                try { open("en").Launch(g,true); } finally { CliRun = null; }
                need(started() && given().Length == 0,"K6 coroq-cli launch asks nothing");
                Environment.SetEnvironmentVariable(LostCard.ByItself,"3");
                open("en").Launch(g,true);
                need(started(),"K6 " + LostCard.ByItself + " set: the engine does it by itself");
                Environment.SetEnvironmentVariable(LostCard.ByItself,null);
                foreach (int vendor in new[]{ 0x8086,0x10DE,0x1002 }) {
                    s = open("en"); s.hardware = Hardware.Sample(); s.hardware.gpus = new[]{ new Gpu { name = "A card", vendor = vendor, vram = 12L << 30 } };
                    s.Launch(s.prefs.library[0],true);
                    bool told = asked(s).Contains(s.T("lostCardTitle"));
                    need(told == (vendor != 0x8086) && started() == !told,"K6 an Arc is traced in the next game by itself: nothing to ask; the others are asked: " + vendor.ToString("X"));
                }
            }
            var bench = new ProcessStartInfo(); bench.EnvironmentVariables.Remove(LostCard.LeftForLater);
            LostCard.LeaveForLater(bench);
            need(bench.EnvironmentVariables[LostCard.LeftForLater] == "0","K7 a benchmark leaves it to the next game");
            bench.EnvironmentVariables[LostCard.LeftForLater] = "1"; LostCard.LeaveForLater(bench);
            need(bench.EnvironmentVariables[LostCard.LeftForLater] == "1","K7 a value set beforehand stays");
        } finally {
            GpuMarkers.EngineProbe = null; LaunchProbe = null; EngineRunningProbe = null; EnginePidsProbe = null; CliRun = null;
            Motion.Still = still; NoWindowsNotice = quiet; Product.CleanEngineEnvironment = clean; Environment.SetEnvironmentVariable(LostCard.ByItself,byItself);
        }
        Console.WriteLine("markersLoss46: a lost card is told before the next game in " + Locale.Codes.Length + " languages, with what is paused; played normally by default, or one session with"
            + " diagnostics; asked once; nothing after an unclean end alone, for a mark of later sessions, from coroq-cli or in a benchmark");
    }
}

internal static class AgentSwitches46Checks {
    internal static void Run(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("agentSwitches46: " + what); };
        string dir = Path.Combine(root,"agent-switches46");
        if (Directory.Exists(dir)) Directory.Delete(dir,true);
        Directory.CreateDirectory(dir);
        File.WriteAllText(EngineSwitches.PathIn(dir),"COROQ_SMALL_CARD_STREAM=0\nCOROQ_SEND_EARLY=0\n");
        bool clean = Product.CleanEngineEnvironment;
        try {
            Product.CleanEngineEnvironment = true;
            var agent = new ProcessStartInfo();
            agent.EnvironmentVariables["COROQ_SEND_EARLY"] = "1";
            agent.EnvironmentVariables["COROQ_GPU_MARKERS"] = "1";
            agent.EnvironmentVariables["COROQ_PROFILE_DIR"] = dir;
            AgentPolicy.CleanStart(agent);
            if (Product.EngineSwitchesForGames) EngineSwitches.ForGame(agent,dir);
            need(agent.EnvironmentVariables["COROQ_SMALL_CARD_STREAM"] == "0" && agent.EnvironmentVariables["COROQ_SEND_EARLY"] == "0",
                "1 the file's switches on an agent's start");
            need(!agent.EnvironmentVariables.ContainsKey("COROQ_GPU_MARKERS") && agent.EnvironmentVariables["COROQ_PROFILE_DIR"] == dir,
                "1 the PC's other variables cleaned, the kept ones kept");
            var preparation = new ProcessStartInfo();
            preparation.EnvironmentVariables.Remove("COROQ_SMALL_CARD_STREAM"); preparation.EnvironmentVariables.Remove("COROQ_SEND_EARLY");
            Precompile.PreparationSwitches(preparation,dir);
            need(preparation.EnvironmentVariables["COROQ_SMALL_CARD_STREAM"] == "0" && preparation.EnvironmentVariables["COROQ_SEND_EARLY"] == "0",
                "2 an agent's preparation as its game");
            Product.CleanEngineEnvironment = false;
            var player = new ProcessStartInfo();
            player.EnvironmentVariables["COROQ_SEND_EARLY"] = "1";
            player.EnvironmentVariables.Remove("COROQ_SMALL_CARD_STREAM");
            EngineSwitches.ForGame(player,dir);
            need(player.EnvironmentVariables["COROQ_SEND_EARLY"] == "1" && player.EnvironmentVariables["COROQ_SMALL_CARD_STREAM"] == "0","3 a player's game, the player first");
        } finally {
            Product.CleanEngineEnvironment = clean;
            try { Directory.Delete(dir,true); } catch (IOException) { } catch (UnauthorizedAccessException) { }
        }
        Console.WriteLine("agentSwitches46: an agent's game and preparation take engine-switches.txt after the PC's COROQ_ variables are cleaned; a player's as before");
    }
}

internal static class DiagDred46Checks {
    internal static void Run(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("diagDred46: " + what); };
        string dir = Path.Combine(root,"diag-dred46");
        if (Directory.Exists(dir)) Directory.Delete(dir,true);
        Directory.CreateDirectory(dir);
        File.WriteAllText(EngineSwitches.PathIn(dir),Product.DredVariable + "=0\n" + Product.GpuMarkersVariable + "=0\n");
        Func<ProcessStartInfo> fresh = () => {
            var start = new ProcessStartInfo("cmd.exe") { UseShellExecute = false };
            foreach (string key in start.EnvironmentVariables.Keys.Cast<string>().ToList())
                if (key.StartsWith("COROQ_",StringComparison.OrdinalIgnoreCase)) start.EnvironmentVariables.Remove(key);
            return start;
        };
        Func<ProcessStartInfo,string,string> value = (start,name) => start.EnvironmentVariables[name] ?? "unset";
        bool clean = Product.CleanEngineEnvironment;
        try {
            Product.CleanEngineEnvironment = false;
            var asked = fresh();
            Product.CardDiagnosticsThenSwitches(asked,new Preferences { cardDiagnostics = true },dir);
            need(value(asked,Product.DredVariable) == "1" && value(asked,Product.GpuMarkersVariable) == "1",
                "D1 diagnostics asked, the file turning DRED off: DRED=" + value(asked,Product.DredVariable) + ", markers=" + value(asked,Product.GpuMarkersVariable));
            var plain = fresh();
            Product.CardDiagnosticsThenSwitches(plain,new Preferences { cardDiagnostics = false },dir);
            need(value(plain,Product.DredVariable) == "0" && value(plain,Product.GpuMarkersVariable) == "0",
                "D2 not asked: DRED=" + value(plain,Product.DredVariable) + ", markers=" + value(plain,Product.GpuMarkersVariable));
            Product.CleanEngineEnvironment = true;
            var agent = fresh();
            Product.CardDiagnosticsThenSwitches(agent,new Preferences { cardDiagnostics = true },dir);
            need(value(agent,Product.DredVariable) == "0" && value(agent,Product.GpuMarkersVariable) == "0",
                "D3 an agent's start: DRED=" + value(agent,Product.DredVariable) + ", markers=" + value(agent,Product.GpuMarkersVariable));
        } finally {
            Product.CleanEngineEnvironment = clean;
            try { Directory.Delete(dir,true); } catch (IOException) { } catch (UnauthorizedAccessException) { }
        }
        Console.WriteLine("diagDred46: the player's detailed card diagnostics before the package's switches: DRED=1 when asked, the file's 0 otherwise and for an agent");
    }
}
}
