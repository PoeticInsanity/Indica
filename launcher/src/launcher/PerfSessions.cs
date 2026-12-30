// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Windows.Automation;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    void RecordSession(GameEntry g,DateTime started,bool crashed,int code,bool world,string console,GraphicsSettings graphics) {
        if (demo || !SessionHistory.Enabled || g == null) return;
        SessionFollowUp.RecordSession(home,g,started,crashed,code,world,console,graphics);
        if (perfHost != null && perfGame == g && perfAt.View == "sessions") PerfDraw();
    }
    List<PastSession> SessionsOf(GameEntry g) {
        return demo ? DemoSessions() : SessionHistory.Enabled ? SessionHistory.Read(TitleFolder(g)) : new List<PastSession>();
    }
    string SessionSettings(PastSession s,bool console) {
        var parts = new List<string>();
        if (s.upscaler == "off") parts.Add("TAA");
        else if (s.upscaler != null) parts.Add(GameMenu.Choice(s.upscaler,locale.Code) + (s.mode != null ? " " + ModeName(s.upscaler,s.mode) : ""));
        int times;
        if (s.fg != null && s.fg.EndsWith("x",StringComparison.Ordinal) && Int32.TryParse(s.fg.TrimEnd('x'),NumberStyles.None,CultureInfo.InvariantCulture,out times) && times > 1) {
            string made = "×" + times.ToString(CultureInfo.InvariantCulture);
            if (parts.Count > 0 && s.upscaler != "off") parts[0] += " " + made; else parts.Add(made);
        }
        if (console && s.console != null) parts.Add(ConsoleName(s.console));
        return String.Join(Comma,parts);
    }
    string PastEnd(PastSession s) {
        if (!s.Crashed) return T(s.world ? "pastEnded" : "pastEndedEarly");
        return T("pastStopped","0x" + s.code.ToString("X8",CultureInfo.InvariantCulture));
    }
    Button LogButton() { return Btn(T("journalButton"),delegate { if (!demo) ShowJournal(true); },"Ghost",Icons.Of("scroll-text")); }

    void SessionsView(StackPanel body,GameEntry g) {
        var sessions = SessionsOf(g);
        if (sessions.Count == 0) {
            body.Children.Add(!demo && !SessionHistory.Enabled ? Nothing(T("perfNoSessions"),T("perfSessionsOff")) : Nothing(T("perfNoSessions")));
            return;
        }
        bool consoles = sessions.Select(s => s.console).Where(c => c != null).Distinct().Count() > 1;
        Func<PastSession,string> lasted = s => Played(Math.Max(60,s.seconds));
        double setups = perfWide ? 0 : Math.Min(220,Math.Ceiling(Widest(sessions.Select(s => SessionSettings(s,consoles)).Concat(new[]{ T("benchHistorySettings") }),13.5)) + 20);
        var table = Table(new KitColumn(T("perfStarted"),DateWidth(sessions.Select(s => s.Started.Value),perfWide ? 168 : 112)),new KitColumn(T("benchHistorySettings"),setups),new KitColumn(T("perfEnded")),
            FigureColumn(T("benchDurationHead"),perfWide ? 124 : 92,sessions.Select(lasted)));
        foreach (var s in sessions) {
            string when = When(s.Started.Value), length = lasted(s), settings = SessionSettings(s,consoles), end = PastEnd(s);
            bool plain = !s.Crashed && s.world;
            var ended = Words(end,13.5,18,P(s.Crashed ? "Danger" : plain ? "Faint" : "Muted"),400,true);
            var row = table.Add(when,settings,ended,length);
            row.Host.Style = S("Plain");
            AutomationProperties.SetName(row.Host,String.Join(Comma,new[]{ when, settings, end, length }.Where(w => w.Length > 0)));
        }
        body.Children.Add(table.View);
    }
}
}
