// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    static string AnswerFolder(string cache,string console) { return Directory.CreateDirectory(Path.Combine(cache,console,"pipelines",console)).FullName; }
    static void KeepAnswer(string folder,string name,string least,int minute) {
        string path = Path.Combine(folder,name);
        File.WriteAllText(path,"coroq-check 1\n" + (least == null ? "" : "least " + least + "\n") + "answer precompile-check 0\nend\n");
        File.SetLastWriteTimeUtc(path,new DateTime(2026,12,24,10,minute,0,DateTimeKind.Utc));
    }

    internal static void EmptiedCacheChecks(string root,string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("emptiedCache: " + what); };
        UiContext();
        string kept = Environment.GetEnvironmentVariable(WindowsCache.Switch);
        try {
            Environment.SetEnvironmentVariable(WindowsCache.Switch,null);
            EmptiedReadChecks(root,need);
            foreach (string console in GameEntry.Consoles) EmptiedRunChecks(root,home,console,need);
        } finally { Environment.SetEnvironmentVariable(WindowsCache.Switch,kept); }
        Console.WriteLine("emptiedCache: a ready game whose half at Windows is gone is counted when the launcher comes to the front, once for each answer kept;"
            + " nothing left: nothing said; something left: prepared again in the background and why, or offered when the player turned that off; Play first, a pause and a failed count respected");
    }
    static void EmptiedReadChecks(string root,Action<bool,string> need) {
        const string Essential = "check-answer-essential.txt", Complete = "check-answer.txt";
        string cache = Path.Combine(root,"emptied-read"), file = Path.Combine(root,"windows & cache.dxcache");
        Action<int> holds = bytes => File.WriteAllBytes(file,new byte[bytes]);
        foreach (string console in GameEntry.Consoles) {
            Func<bool> gone = () => WindowsCache.Emptied(cache,console).HasValue;
            need(!gone(),console + ": no folder, something said");
            string folder = AnswerFolder(cache,console);
            KeepAnswer(folder,Essential,null,5); holds(1);
            need(!gone(),console + ": a card without a size in its answer, something said");
            foreach (string path in new[]{ file, @"\\?\" + file }) {
                KeepAnswer(folder,Essential,"100 " + path,5);
                holds(100); need(!gone(),console + ": as much as the least of " + path);
                holds(99); need(gone(),console + ": less than the least of " + path + ", not seen");
                File.Delete(file); need(gone(),console + ": " + path + " deleted, not seen");
            }
            foreach (string odd in new[]{ "", "100", "many " + file, "-5 " + file, " " + file }) {
                KeepAnswer(folder,Essential,odd,5);
                need(!gone(),console + ": something said for \"least " + odd + "\"");
            }
            KeepAnswer(folder,Essential,"100 " + file,5); KeepAnswer(folder,Complete,"50 " + file,6); holds(60);
            need(!gone(),console + ": the older of two answers read");
            KeepAnswer(folder,Complete,"50 " + file,4);
            need(WindowsCache.Emptied(cache,console) == File.GetLastWriteTimeUtc(Path.Combine(folder,Essential)),console + ": the last of two answers not read");
            Environment.SetEnvironmentVariable(WindowsCache.Switch,"0");
            need(!gone(),console + ": " + WindowsCache.Switch + "=0: looked at");
            Environment.SetEnvironmentVariable(WindowsCache.Switch,null);
            File.Delete(file);
        }
        foreach (string code in Locale.Codes) {
            var words = new Locale(code);
            var said = new[]{ "playEmptied", "playNewFolder", "playNewDriver", "playNewEngine", "cacheEmptiedTitle", "folderChangedTitle", "driverUpdatedTitle", "engineUpdatedTitle" }.Select(word => words.T(word)).ToList();
            need(said.All(Tidy) && said.Distinct().Count() == said.Count && said[0].StartsWith(said[4],StringComparison.Ordinal),code + ": the words: " + String.Join(" | ",said));
        }
    }
    static void EmptiedRunChecks(string root,string home,string console,Action<bool,string> need) {
        const int essential = 6000;
        File.WriteAllText(Path.Combine(Engine.Folder,"manifest","pipelines-" + console + ".cqm"),"a stand-in manifest");
        string cache = Path.Combine(root,"emptied-run"), folder = AnswerFolder(cache,console), gone = "100 " + Path.Combine(root,"no such file.dxcache");
        File.WriteAllText(Path.Combine(folder,Engine.PipelinesFile),"VICPSOS1 a stand-in");
        bool quiet = NoWindowsNotice, counted = true;
        int left = 0, checks = 0, minute = 0, titles = 0;
        ProcessStartInfo play = null;
        var runs = new List<int>();
        Shell shell = null; GameEntry g = null;
        string during = null;
        Action meanwhile = null;
        LaunchProbe = start => play = start; EngineRunningProbe = () => false; EnginePidsProbe = () => new int[0];
        Precompile.ReadProbe = (on,progress) => 0;
        Precompile.ScopeProbe = on => essential;
        Precompile.CheckProbe = (on,level) => {
            if (level != "essential") return 0;
            checks++;
            if (meanwhile != null) { var act = meanwhile; meanwhile = null; shell.Dispatcher.Invoke(act); }
            return counted && on == console ? left : (int?)null;
        };
        Precompile.RunProbe = (on,total) => {
            shell.Dispatcher.Invoke(new Action(delegate { during = g.shaders + " " + g.staleBy; }));
            runs.Add(total); left = 0;
            return new WarmupProgress { Done = total, Total = total };
        };
        Action<bool,bool> open = (ahead,mine) => {
            var p = new Preferences { onboarded = true, console = console, language = "en", prepLevel = "essential", preload = ahead, data = Path.Combine(root,"data"), cache = cache };
            shell = new Shell(home,p,false) { commitAccepted = true };
            g = shell.AddGame(PrepTitle(root,"title-emptied-" + console + "-" + titles++));
            g.shaders = "ready"; g.essentialTotal = g.pipelines = g.prepared = essential; g.fullChecked = true; g.preload = mine; g.shaderCache = shell.CacheKey;
            runs.Clear(); checks = 0; counted = true; during = null; play = null;
            KeepAnswer(folder,"check-answer-essential.txt",gone,minute = (minute + 1) % 60);
        };
        Action<int> look = asked => {
            shell.LookForEmptied(true);
            var until = DateTime.UtcNow.AddMilliseconds(400);
            Pump(() => checks >= asked && shell.warmGame == null && DateTime.UtcNow > until,30000);
            need(checks == asked && shell.warmGame == null,console + ": " + checks + " counts, not " + asked);
        };
        Func<string> state = () => g.shaders + ", " + g.prepared + " of " + g.pipelines + ", cause " + (g.staleBy ?? "none") + ", runs " + String.Join(" ",runs) + ", title " + (shell.outdatedTitle ?? "none")
            + ", " + shell.toastHost.Children.Count + " toasts: " + String.Join(" | ",LogicalTexts(shell.toastHost));
        Func<bool> silent = () => g.shaders == "ready" && g.prepared == essential && g.staleBy == null && runs.Count == 0 && shell.toastHost.Children.Count == 0 && shell.outdatedTitle == null && !shell.prepFailures.ContainsKey(g);
        try {
            NoWindowsNotice = true;
            open(true,true); left = 0;
            look(1); need(silent(),console + ", nothing left: " + state());
            look(1); need(silent(),console + ", the same answer once more: " + state());
            KeepAnswer(folder,"check-answer-essential.txt",gone,minute = (minute + 1) % 60);
            look(2); need(silent(),console + ", another answer: " + state());

            open(true,true); left = 5000;
            look(1);
            need(runs.SequenceEqual(new[]{ 5000 }) && during == "needed emptied",console + ", 5000 left, while they are made: " + (during ?? "nothing made") + "; " + state());
            need(g.shaders == "ready" && g.prepared == essential && g.staleBy == null && !g.autoPrepare && shell.outdatedTitle == shell.T("cacheEmptiedTitle") && shell.outdatedPrepare == null,console + ", 5000 made: " + state());

            foreach (bool ahead in new[]{ true, false }) {
                open(ahead,!ahead); left = 5000;
                look(1);
                need(runs.Count == 0 && g.shaders == "needed" && g.staleBy == "emptied" && !g.autoPrepare && shell.outdatedTitle == shell.T("cacheEmptiedTitle") && shell.outdatedPrepare != null,
                    console + ", the preparation turned off " + (ahead ? "for the game" : "for all") + ": " + state());
                var again = Files.Json.Deserialize<GameEntry>(Files.Json.Serialize(g)); again.Validate();
                need(again.staleBy == "emptied" && shell.PaneMade(ShaderState.Of(new ShaderFacts { Game = again, Available = true })) == shell.T("playEmptied"),console + ": why, lost by a restart of the launcher");
                need(!WarmRetry.Blocked(g,false,Product.Version) && (g.prepRetries == null || g.prepRetries.Count == 0),console + ": a count kept as an attempt to prepare");
            }

            open(true,true); left = 5000; counted = false;
            look(1); need(silent(),console + ", the count failed: " + state());

            open(true,true); left = 0;
            meanwhile = delegate { shell.Launch(g); };
            shell.LookForEmptied(true);
            Pump(() => play != null,30000);
            need(play != null && checks == 1 && !shell.emptiedSeen.ContainsKey(console),console + ", Play during the count: " + checks + " counts, the game " + (play == null ? "not started" : "started"));

            open(true,true); left = 5000; g.prepPaused = true;
            look(0); need(silent() && g.prepPaused,console + ", paused by the player: " + state());
            open(true,true); left = 5000; g.shaders = "needed";
            look(0); need(runs.Count == 0 && g.staleBy == null,console + ", not ready: " + state());
            open(true,true); left = 5000; shell.playing = true;
            look(0); need(silent(),console + ", during a game: " + state());
            open(true,true); left = 5000; Environment.SetEnvironmentVariable(WindowsCache.Switch,"0");
            look(0); need(silent(),console + ", " + WindowsCache.Switch + "=0: " + state());
            Environment.SetEnvironmentVariable(WindowsCache.Switch,null);
        } finally {
            LaunchProbe = null; EngineRunningProbe = null; EnginePidsProbe = null; NoWindowsNotice = quiet;
            Precompile.ReadProbe = null; Precompile.ScopeProbe = null; Precompile.CheckProbe = null; Precompile.RunProbe = null;
        }
    }
}
}
