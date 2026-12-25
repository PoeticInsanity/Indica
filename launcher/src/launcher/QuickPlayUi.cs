// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    void ContinueGame(GameEntry g) {
        if (g == null) return;
        Launch(g);
    }

    void StartNewGame(GameEntry g) {
        if (g == null || demo || working || playing) return;
        string dir;
        try { dir = QuickPlay.CreateNewGame(TitleKey(g),DateTime.UtcNow); }
        catch (Exception e) {
            if (!Diagnostics.Unavailable(e)) throw;
            Toast(T("failedTitle"),locale.Error(e),"error");
            return;
        }
        QuickPlay.BeginNewGame(g,dir);
        try { Launch(g); }
        catch {
            // A thrown launch is a definitive failure; deferred launches (hardware wait,
            // shader gate, warm-up hand-off or engine ending) return normally and keep
            // the pending fresh profile until LaunchPrep consumes it.
            if (QuickPlay.IsPending(g)) QuickPlay.ClearPending();
            throw;
        }
    }

    void AddQuickPlayPane(Panel body,GameEntry g) {
        var pane = Pane(body,T("quickPlayTitle"));
        pane.Margin = new Thickness(0,0,0,22);
        var actions = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        var cont = Btn(T("quickContinue"),delegate { ContinueGame(g); },"Button",Icons.Of("play"));
        var fresh = Btn(T("quickNewGame"),delegate { StartNewGame(g); },"Button",Icons.Of("plus"));
        fresh.Margin = new Thickness(8,0,0,0);
        cont.ToolTip = T("quickContinueNote");
        fresh.ToolTip = T("quickNewGameNote");
        AutomationProperties.SetName(cont,T("quickContinue") + ", " + T("quickContinueNote"));
        AutomationProperties.SetName(fresh,T("quickNewGame") + ", " + T("quickNewGameNote"));
        WhilePlaying(cont); WhilePlaying(fresh);
        actions.Children.Add(cont); actions.Children.Add(fresh);
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        words.Children.Add(Words(T("quickContinueNote"),13.5,18,P("Ink"),500,true));
        var note = Words(T("quickNewGameNote"),12.5,17,P("Muted"),400,true);
        note.Margin = new Thickness(0,3,0,0);
        words.Children.Add(note);
        pane.Children.Add(new SideRow(words,actions) { Least = 300, Gap = 20 });
    }
}
}
