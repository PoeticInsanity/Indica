// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class PrepStateLog {
    internal static string Level(Preferences p) { return p != null && p.prepLevel == "essential" ? "Essential" : "Complete"; }
    internal static string Game(GameEntry g) {
        return g.shaders + " (" + g.prepared + " of " + g.pipelines + "), Complete " + (g.fullChecked ? g.fullLeft + " left" : "not counted");
    }
    internal static string RunEnd(string who,string title,bool full,string outcome,WarmupProgress run,string chosen,GameEntry g) {
        return "Preparation of " + title + " " + who + " (" + (full ? "Complete" : "Essential") + ", the level chosen " + chosen + "): " + outcome
            + (run != null && run.Total > 0 ? ", " + run.Done + " of " + run.Total + " made in this run" : "") + "; the game " + Game(g);
    }
    internal static string Counted(string title,bool full,int left,ScopeCount scoped) {
        return "Shaders of " + title + " counted (" + (full ? "Complete" : "Essential") + "): " + left + " to make"
            + (scoped == null ? "" : (scoped.Waiting.HasValue ? ", " + scoped.Waiting.Value + " waiting for the game to give them" : "") + ", " + scoped.Total + " in all");
    }
    internal static string Play(string title,string decision,string chosen,GameEntry g) {
        return "Play: " + title + ": " + decision + " (the level chosen " + chosen + "); the game " + Game(g);
    }
}

internal sealed partial class Shell {
    void PlayLog(GameEntry g,string decision) {
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,PrepStateLog.Play(g.Title,decision,PrepStateLog.Level(prefs),g));
    }
    internal static void PrepStateLogChecks(string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("prepStateLog: " + what); };
        UiContext();
        bool still = Motion.Still; Motion.Still = true;
        try {
            string dir = Path.Combine(home,"prep-state-log");
            if (Directory.Exists(dir)) Directory.Delete(dir,true);
            Directory.CreateDirectory(dir);
            Func<string,bool,string,bool,int,GameEntry> game = (shaders,preload,title,fullChecked,fullLeft) => new GameEntry {
                title = title, shaders = shaders, preload = preload, prepared = shaders == "ready" ? 9582 : 1200, pipelines = 9582,
                fullChecked = fullChecked, fullLeft = fullLeft };
            foreach (string level in new[]{null,"essential","complete"}) {
                var p = new Preferences { onboarded = true, language = "en", prepLevel = level };
                var shell = new Shell(dir,p,true);
                shell.view = new System.Windows.Size(1440,900); shell.Draw();
                need(PrepStateLog.Level(p) == (level == "essential" ? "Essential" : "Complete"),"the level chosen: " + level);
                foreach (string shaders in GameEntry.ShaderStates)
                foreach (bool preload in new[]{false,true})
                foreach (bool counted in new[]{false,true})
                foreach (int left in new[]{0,3900}) {
                    var g = game(shaders,preload,"Stand-in",counted,left);
                    need(shell.PlayGate(g) == (preload && shaders != "ready"),"Play held by something else than Essential: " + level + " " + shaders + " " + preload + " " + counted + " " + left);
                    shell.overlay.Children.Clear();
                }
            }
            string log = Path.Combine(dir,"launcher.log");
            Func<string,GameEntry,bool,string> play = (level,g,expect) => {
                var p = new Preferences { onboarded = true, language = "en", prepLevel = level };
                var shell = new Shell(dir,p,true);
                shell.view = new System.Windows.Size(1440,900); shell.Draw();
                if (File.Exists(log)) File.Delete(log);
                bool held = shell.PlayGate(g);
                need(held == expect,"PlayGate answered " + held + " for " + PrepStateLog.Game(g));
                var lines = File.Exists(log) ? File.ReadAllLines(log).Where(l => l.Contains(" Play: ")).ToList() : new List<string>();
                need(lines.Count == 1,"one line of Play for " + PrepStateLog.Game(g) + ": " + lines.Count);
                return lines[0];
            };
            string line = play("essential",game("ready",true,"Stand-in",false,0),false);
            need(line.Contains("Play: Stand-in: Essential ready, starts (the level chosen Essential); the game ready (9582 of 9582), Complete not counted"),line);
            line = play(null,game("ready",true,"Stand-in",true,3900),false);
            need(line.Contains("Essential ready, starts (the level chosen Complete); the game ready (9582 of 9582), Complete 3900 left"),line);
            line = play(null,game("needed",true,"Stand-in",false,0),true);
            need(line.Contains("Play: Stand-in: Essential not ready, the gate shown (the level chosen Complete); the game needed (1200 of 9582), Complete not counted"),line);
            line = play(null,game("needed",false,"Stand-in",false,0),false);
            need(line.Contains("starts without the preparation's gate: its shader preload is off"),line);
            {
                var p = new Preferences { onboarded = true, language = "en" };
                var g = game("needed",true,"Stand-in",false,0);
                var shell = new Shell(dir,p,true);
                if (File.Exists(log)) File.Delete(log);
                foreach (string choice in new[]{"prepare, then play","play now","cancelled"}) shell.GateChoice(g,choice);
                var said = File.ReadAllLines(log);
                need(said.Length == 3 && said[1].Contains("Play: Stand-in: the gate: play now (the level chosen Complete); the game needed (1200 of 9582)"),String.Join(" | ",said));
            }
            {
                var g = game("ready",true,"Stand-in",true,3900);
                string end = PrepStateLog.RunEnd("in the foreground","Stand-in",false,"ended",new WarmupProgress { Done = 8382, Total = 8382 },"Complete",g);
                need(end == "Preparation of Stand-in in the foreground (Essential, the level chosen Complete): ended, 8382 of 8382 made in this run; the game ready (9582 of 9582), Complete 3900 left",end);
                end = PrepStateLog.RunEnd("after the session","Stand-in",false,"ended",new WarmupProgress(),"Essential",game("needed",true,"Stand-in",false,0));
                need(end == "Preparation of Stand-in after the session (Essential, the level chosen Essential): ended; the game needed (1200 of 9582), Complete not counted",end);
            }
            {
                var p = new Preferences { onboarded = true, language = "en", prepLevel = "essential" };
                p.library.Add(game("ready",true,"A private title",true,3900));
                string json = new DiagnosticPrivacy(null,"user","host").Settings(p);
                var doc = Files.Json.Deserialize<Dictionary<string,object>>(json);
                need((doc["prepLevel"] as string) == "essential","prepLevel: " + json);
                need(!json.Contains("A private title") && !doc.ContainsKey("library"),"a title in the report's settings: " + json);
                var games = (System.Collections.IList)doc["games"];
                var first = (Dictionary<string,object>)games[0];
                need(Convert.ToInt32(first["prepared"]) == 9582 && Convert.ToInt32(first["pipelines"]) == 9582
                    && (bool)first["fullChecked"] && Convert.ToInt32(first["fullLeft"]) == 3900,"a game's counts: " + json);
                p.prepLevel = null;
                doc = Files.Json.Deserialize<Dictionary<string,object>>(new DiagnosticPrivacy(null,"user","host").Settings(p));
                need(doc.ContainsKey("prepLevel") && doc["prepLevel"] == null,"prepLevel never chosen");
                p.prepLevel = "c:\\private";
                need(new DiagnosticPrivacy(null,"user","host").Settings(p).Contains("\"prepLevel\":\"[other]\""),"an unknown level kept");
            }
        } finally { Motion.Still = still; }
        Console.WriteLine("prepStateLog: Play held by Essential alone at every level, one Play line per way through the gate with its answer unchanged, the gate's choices, a run's end, the level and counts in the report");
    }
}
}
