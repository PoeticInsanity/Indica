// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;
using System.Windows.Controls;
using System.Windows.Automation;

namespace Coroq {
internal sealed partial class Shell {
    internal static void Tray38Checks(string root) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("tray38: " + what); };
        string home = Path.Combine(root,"tray38"); Directory.CreateDirectory(home);
        var p = new Preferences { onboarded = true, language = "en" };
        var shell = new Shell(home,p,true);
        Demo.Fill(p);
        shell.warmGame = p.library[1]; shell.warmQueue.Add(p.library[3]);
        shell.page = "library"; shell.RenderPage(false);
        need(LogicalAll<Button>(shell.stage).Any(b => AutomationProperties.GetName(b) == shell.T("warmToTray")),"the queue's button");
        need(shell.PlayMenu(shell.warmGame,true).Any(e => e.Label == shell.T("warmToTray") && e.Line == shell.T("playTrayNote")),"Play's menu while it prepares");
        need(shell.TrayText().StartsWith(ProductNames.Product + "\n" + shell.warmGame.Title,StringComparison.Ordinal) && shell.TrayText().Length <= TrayTextMost,"the icon's words: " + shell.TrayText());
        shell.warmGame.title = new String('x',80);
        need(shell.TrayText().Length <= TrayTextMost && !shell.TrayText().Contains("xx") && shell.TrayText().Contains("\n"),"a long title: " + shell.TrayText());
        shell.warmGame = null; need(shell.TrayText() == ProductNames.Product,"at rest: " + shell.TrayText());
        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            need(l.T("warmToTray") != "warmToTray" && l.T("playTrayNote").Length > l.T("warmToTray").Length && (code == "en" || l.T("playTrayNote") != shell.T("playTrayNote")),code + ": the words");
        }
        Console.WriteLine("tray38: a preparation can go on in the tray, from the queue and from Play's menu; the icon says how far it is, " + Locale.Codes.Length + " languages");
    }
}
}
