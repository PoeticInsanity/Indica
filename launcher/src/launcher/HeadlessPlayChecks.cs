// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class HeadlessPlayChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("headlessPlay: " + what); }
    static Dictionary<string,string> Env(ProcessStartInfo s) {
        var d = new Dictionary<string,string>(StringComparer.OrdinalIgnoreCase);
        foreach (string key in s.EnvironmentVariables.Keys) d[key] = s.EnvironmentVariables[key];
        return d;
    }
    internal static void Run(string root,string home) {
        string title = Directory.CreateDirectory(Path.Combine(root,"title")).FullName;
        string game = Path.Combine(title,"title.exe");
        File.WriteAllText(Path.Combine(title,"MicrosoftGame.config"),"<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(game,"a stand-in, not a title");
        string data = Directory.CreateDirectory(Path.Combine(root,"data")).FullName, cache = Directory.CreateDirectory(Path.Combine(root,"cache")).FullName;
        string hook = Path.Combine(Directory.CreateDirectory(Path.Combine(root,"hooks")).FullName,"scripthook.dll");
        File.WriteAllText(hook,"stand-in");
        var prefs = new Preferences { onboarded = true, language = "en", data = data, cache = cache, preload = false };
        prefs.mods.Add("loose.dll"); prefs.scriptHooks.Add(hook);
        prefs.Write(home);
        var calls = new List<ProcessStartInfo>();
        int started = 0, ended = 0;
        string presenceConsole = null;
        GraphicsSettings presenceGraphics = null;
        DateTime presenceAt = default(DateTime);
        int[] exits = { 0 };
        HeadlessPlay.EngineProbe = s => { calls.Add(s); return exits[Math.Min(calls.Count - 1,exits.Length - 1)]; };
        HeadlessPlay.PresenceStarted = (console,g,at) => { started++; presenceConsole = console; presenceGraphics = g; presenceAt = at; };
        HeadlessPlay.PresenceEnded = () => { ended++; };
        try {
            int code = HeadlessPlay.Run(home,prefs,game);
            Need(code == 0,"clean exit 0 (" + code + ")");
            Need(calls.Count == 1,"one engine start (" + calls.Count + ")");
            var first = calls[0]; var env = Env(first);
            Need(first.FileName == Path.Combine(Product.Base,"coroq-cli.exe") && first.Arguments == "play --console series-x -- \"" + game + "\"",
                "the engine's play command (" + first.FileName + " " + first.Arguments + ")");
            var entry = prefs.library.Single();
            Need(entry.path == game && !String.IsNullOrEmpty(entry.Title) && entry.lastPlayed > 0,"the game in the library with its play time");
            Need(File.Exists(Path.Combine(home,"settings")) && Preferences.Load(home).library.Count == 1,"the library saved to disk");
            string titleHome = Path.Combine(home,"games",Shell.TitleKey(entry));
            string graphicsFile = GraphicsSettings.PathIn(titleHome);
            Need(env["COROQ_GRAPHICS_FILE"] == graphicsFile && File.Exists(graphicsFile) && env["COROQ_DATA_DIR"] == data && env["COROQ_CACHE_DIR"] == Path.Combine(cache,"series-x"),
                "settings and folders passed to the engine (" + env["COROQ_GRAPHICS_FILE"] + ")");
            Need(env["COROQ_MODS"] == "loose.dll" && env["COROQ_LOAD_DLLS"] == hook,"user mods and hooks kept");
            Need(env[SessionEnd.RelaunchEnv] == "1" && !String.IsNullOrEmpty(env["COROQ_SESSION_DIR"]) && !String.IsNullOrEmpty(env["COROQ_LIVE_FILE"]),
                "relaunch flag and session channel (" + env[SessionEnd.RelaunchEnv] + ", " + env["COROQ_SESSION_DIR"] + ", " + env["COROQ_LIVE_FILE"] + ")");
            Need(!env.Keys.Any(k => k.StartsWith("BENCHMARK_",StringComparison.OrdinalIgnoreCase) || k.StartsWith("VIRAGE_",StringComparison.OrdinalIgnoreCase)),"no benchmark variable in a normal play");
            Need(started == 1 && ended == 1 && presenceConsole == "series-x" && presenceGraphics != null && presenceAt != default(DateTime),"presence started and cleared on exit");

            exits = new[]{ 7 };
            calls.Clear(); presenceConsole = null; presenceGraphics = null;
            code = HeadlessPlay.Run(home,prefs,game);
            Need(code == 7 && calls.Count == 1 && prefs.library.Count == 1,"a crash's exit code returned, one library entry (" + code + ")");
            Need(started == 2 && ended == 2,"presence cleared after a crash");

            exits = new[]{ SessionEnd.RestartCode, 0 };
            calls.Clear();
            code = HeadlessPlay.Run(home,prefs,game);
            Need(code == 0 && calls.Count == 2,"a restart asked in game starts it again (" + calls.Count + ")");
            Need(started == 4 && ended == 4,"presence restarted with the game and cleared");

            exits = new[]{ SessionEnd.RestartCode, SessionEnd.RestartCode, SessionEnd.RestartCode, 0 };
            calls.Clear();
            code = HeadlessPlay.Run(home,prefs,game);
            Need(code == SessionEnd.RestartCode && calls.Count == 3,"quick restarts gave up after " + SessionEnd.QuickMost + " (" + calls.Count + ", exit " + code + ")");

            int beforeEnded = ended;
            HeadlessPlay.PresenceStarted = delegate { throw new InvalidOperationException("hook"); };
            exits = new[]{ 0 };
            calls.Clear();
            code = HeadlessPlay.Run(home,prefs,game);
            Need(code == 0 && calls.Count == 1 && ended == beforeEnded + 1,"a failing presence hook does not stop the launch or its clear");
        } finally {
            HeadlessPlay.EngineProbe = null; HeadlessPlay.PresenceStarted = null; HeadlessPlay.PresenceEnded = null;
        }
        Console.WriteLine("headlessPlay: --play adds the game, applies settings, user mods and hooks with session env and no benchmark variables, returns the engine exit code, follows restart requests, gives up on quick repeats, and starts and clears presence around every session");
    }
}
}
