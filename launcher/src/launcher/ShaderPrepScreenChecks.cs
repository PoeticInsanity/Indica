// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Linq;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal static void ShaderPrepScreenChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("shaderPrepScreen: " + what); };
        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            try {
                foreach (string key in new[]{"shaderPrepNav","shaderPrepReady","shaderPrepShaders","shaderPrepBusy","shaderPrepNone","shaderPrepCount"})
                    need(l.Strings.ContainsKey(key) && !String.IsNullOrWhiteSpace(l.Strings[key]),code + ": " + key);
                need(l.T("shaderPrepReady",1,2).Contains("1") && l.T("shaderPrepReady",1,2).Contains("2"),code + ": ready counts");
                need(l.T("shaderPrepShaders",3,4).Contains("3") && l.T("shaderPrepShaders",3,4).Contains("4"),code + ": shader counts");
                need(l.T("shaderPrepBusy",1,2).Contains("1") && l.T("shaderPrepBusy",1,2).Contains("2"),code + ": busy counts");
                need(l.T("shaderPrepCount",5,6).Contains("5") && l.T("shaderPrepCount",5,6).Contains("6"),code + ": game counts");
            } catch (Exception e) { if (e is InvalidOperationException) throw; throw new InvalidOperationException(code + ": locale formatting: " + e.Message + " | " + l.Strings["shaderPrepReady"] + " | " + l.Strings["shaderPrepShaders"],e); }
        }
        var shell = KitWindow(home,"en");
        try {
            need(shell.navigation.ContainsKey("shaders") && NameOf(shell.navigation["shaders"]) == shell.T("warmup"),"Shader Prep sits in the rail");
            shell.Go("shaders"); Settle();
            var s = shell.ShaderPrepSummary();
            need(shell.page == "shaders" && s.Games == shell.prefs.library.Count && s.Ready == 2 && s.Total > 0 && s.Done > 0 && s.Left == 3,
                "summary counts the demo library: " + s.Ready + "/" + s.Games + ", shaders " + s.Done + "/" + s.Total);
            var texts = LogicalTexts(shell.stage).ToList();
            need(texts.Contains(shell.T("shaderPrepReady",s.Ready,s.Games)),"summary shows ready games");
            need(texts.Contains(shell.T("shaderPrepShaders",shell.Grouped(s.Done),shell.Grouped(s.Total))),"summary shows prepared shaders");
            need(texts.Contains(shell.T("shaderPrepBusy",s.Busy,s.Queued)),"summary shows busy and queued games");
            foreach (var g in shell.prefs.library) need(texts.Contains(g.Title),"each game has a card: " + g.Title);
            var buttons = LogicalAll<Button>(shell.stage).ToList();
            need(buttons.Any(b => NameOf(b) == shell.T("warmAll")) && buttons.Any(b => NameOf(b) == shell.T("pause")),"Prepare all and Pause actions");
            var game = shell.prefs.library[1];
            game.shaders = "ready"; game.prepared = game.pipelines;
            shell.SayShaders(); Settle();
            var next = shell.ShaderPrepSummary();
            need(next.Ready == 3 && next.Left == 2,"a game made ready updates the summary (" + next.Ready + "/" + next.Games + ")");
            var again = LogicalTexts(shell.stage).ToList();
            need(again.Contains(shell.T("shaderPrepReady",next.Ready,next.Games)),"the page updates live");
            shell.Go("library"); Settle();
            need(shell.page == "library","leaving Shader Prep returns to the library");
        } finally { shell.Close(); }
        Console.WriteLine("shaderPrepScreen: dedicated rail page with live ready/busy/shaders counts, per-game cards reusing ShaderPane and actions, in " + Locale.Codes.Length + " languages");
    }
}
}
