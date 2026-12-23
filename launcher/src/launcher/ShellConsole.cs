// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;

namespace Coroq {
internal sealed partial class Shell {
    string sessionConsole;
    internal static string NextConsoleOf(string request,string game,string launcher) { return request ?? game ?? launcher; }
    string NextConsole(GraphicsSettings g) { return NextConsoleOf(g.ConsoleRequest,current != null ? current.console : null,prefs.console); }
    string NextConsoleOf(GameEntry g) {
        string request = null;
        try { request = GraphicsFor(g).ConsoleRequest; } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        return NextConsoleOf(request,g.console,prefs.console);
    }
    string SessionConsoleOf(GameEntry g) { return playing && playGame == g ? sessionConsole : null; }
    internal static bool ConsolesDiffer(string session,string next) { return session != null && (session == "series-s") != (next == "series-s"); }
    string AskedFor(GameEntry g,string console) { return SessionConsoleOf(g) != null ? console : null; }
    void ChooseConsole(GameEntry g,string console) {
        bool moved = MoveTo(g,console);
        var settings = GraphicsFor(g);
        string asked = AskedFor(g,console);
        if (settings.ConsoleRequest != asked && !settings.ReadOnly) {
            settings.ConsoleRequest = asked;
            SaveFor(g,settings);
        }
        Persist(); UpdateStatus();
        if (moved) AfterConsole();
    }
}
}
