// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal const string SessionsShot = "details-tools-sessions";

    void RecordSession(GameEntry g,DateTime started,bool crashed,int code,bool world,string console,GraphicsSettings graphics) {
        if (demo || !SessionHistory.Enabled || g == null) return;
        SessionHistory.Add(TitleFolder(g),SessionHistory.Of(started,DateTime.UtcNow - started,crashed,code,world,console,graphics));
    }
    List<PastSession> DemoSessions() {
        var now = Demo.Clock;
        Func<double,long,bool,string,string,string,PastSession> one = (hours,minutes,crashed,upscaler,mode,fg) => new PastSession {
            started = now.AddHours(-hours).ToUniversalTime().ToString("o",CultureInfo.InvariantCulture), seconds = minutes * 60, end = crashed ? "crashed" : "ended",
            code = crashed ? unchecked((int)0xC0000005) : 0, world = true, console = "series-x", upscaler = upscaler, mode = mode, fg = fg, version = Product.Version };
        return new List<PastSession> { one(2,74,false,"dlss","quality","2x"), one(27,12,true,"dlss","quality","2x"), one(50,131,false,"dlss","balanced","off"),
            one(98,45,false,"fsr","quality","off") };
    }
    string SessionSettings(PastSession s) {
        var parts = new List<string>();
        if (s.console != null) parts.Add(ConsoleName(s.console));
        if (s.upscaler != null) parts.Add(s.upscaler == "off" ? T("gameDefault") : s.upscaler.ToUpperInvariant() + (s.mode != null ? " " + ModeName(s.upscaler,s.mode) : ""));
        int times;
        if (s.fg != null && s.fg.EndsWith("x",StringComparison.Ordinal) && Int32.TryParse(s.fg.TrimEnd('x'),NumberStyles.None,CultureInfo.InvariantCulture,out times) && times > 1)
            parts.Add(T("summaryFg","×" + times.ToString(CultureInfo.InvariantCulture)));
        return String.Join(" · ",parts);
    }
    string PastEnd(PastSession s) {
        if (!s.Crashed) return T(s.world ? "pastEnded" : "pastEndedEarly");
        return T("pastStopped","0x" + s.code.ToString("X8",CultureInfo.InvariantCulture));
    }
    void SessionsCard(Panel column,GameEntry g) {
        if (!demo && !SessionHistory.Enabled) return;
        var sessions = demo ? DemoSessions() : SessionHistory.Read(TitleFolder(g));
        if (sessions.Count == 0) return;
        var card = Card(column,T("pastSessions"),null);
        var list = SaveList(T("pastSessions"),SelectionMode.Single);
        list.Focusable = true;
        foreach (var s in sessions) {
            var line = new DockPanel();
            var length = Text(Played(Math.Max(60,s.seconds)),13,P("Muted")); DockPanel.SetDock(length,Dock.Right); line.Children.Add(length);
            var text = new StackPanel();
            string when = s.Started.Value.ToLocalTime().ToString("g",locale.Culture);
            text.Children.Add(Line(when,14,P("Ink"),600));
            string detail = PastEnd(s);
            string settings = SessionSettings(s);
            if (settings.Length > 0) detail += "  ·  " + settings;
            text.Children.Add(Line(detail,13,s.Crashed ? P("Danger") : P("Muted")));
            line.Children.Add(text);
            var item = new ListBoxItem { Content = line, Tag = s, Focusable = true };
            AutomationProperties.SetName(item,when + ", " + detail + ", " + Played(Math.Max(60,s.seconds)));
            list.Items.Add(item);
        }
        card.Children.Add(list);
    }
}
}
