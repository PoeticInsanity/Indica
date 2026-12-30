// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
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
            Need(env["COROQ_SETTINGS"] == LaunchPrep.SettingsPath(titleHome) && env["COROQ_SETTINGS"] == OverlayKey.PathIn(titleHome) && LaunchPrep.SettingsPath(titleHome) == OverlayKey.PathIn(titleHome),
                "launch prep points COROQ_SETTINGS at the title overlay (" + env["COROQ_SETTINGS"] + ")");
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

            string packageQol = Path.Combine(Product.Base,"qol"), packageLive = Path.Combine(packageQol,"live");
            Directory.CreateDirectory(packageLive);
            byte[] loader = System.Text.Encoding.UTF8.GetBytes("ql-loader"), adapterBytes = System.Text.Encoding.UTF8.GetBytes("ql-adapter"),
                fairBytes = System.Text.Encoding.UTF8.GetBytes("ql-fair"), motels = System.Text.Encoding.UTF8.GetBytes("ql-motels");
            File.WriteAllBytes(Path.Combine(packageLive,"ViceHook.dll"),loader);
            File.WriteAllBytes(Path.Combine(packageLive,"ViceHookKelvaroq.dll"),adapterBytes);
            File.WriteAllBytes(Path.Combine(packageLive,"FairRaces.asi"),fairBytes);
            Func<byte[],string> sha = b => { using (var m = new MemoryStream(b)) return Files.Hash(m); };
            Func<string,byte[],Dictionary<string,object>> pin = (p,b) => new Dictionary<string,object> { {"path",p}, {"size",(long)b.Length}, {"sha256",sha(b)} };
            File.WriteAllText(Path.Combine(packageQol,"manifest.json"),Files.Json.Serialize(new Dictionary<string,object> {
                {"schema",1},
                {"components",new ArrayList { new Dictionary<string,object> { {"id","fairraces"}, {"default_enabled",true} }, new Dictionary<string,object> { {"id","kerosene"}, {"default_enabled",false} }, new Dictionary<string,object> { {"id","spotify_radio"}, {"default_enabled",false} } }},
                {"download_only",new Dictionary<string,object> { {"entries",new ArrayList { new Dictionary<string,object> { {"id","leonida_motels"}, {"default_enabled",false}, {"download",new Dictionary<string,object> { {"runtime_files",new ArrayList { pin("Motels.dll",motels) }} }} } }} }},
                {"files",new ArrayList { pin("live/ViceHook.dll",loader), pin("live/ViceHookKelvaroq.dll",adapterBytes), pin("live/FairRaces.asi",fairBytes) }},
            }));
            Directory.CreateDirectory(Qol.NativeFolder);
            File.WriteAllBytes(Path.Combine(Qol.NativeFolder,"Motels.dll"),motels);
            Directory.CreateDirectory(Qol.StoreRoot);
            File.WriteAllText(Qol.StateFile,Files.Json.Serialize(new Dictionary<string,object> { {"schema",1}, {"items",new ArrayList {
                new Dictionary<string,object> { {"id","fairraces"}, {"enabled",true}, {"installed",true}, {"healthy",true} },
                new Dictionary<string,object> { {"id","leonida_motels"}, {"enabled",true}, {"installed",true}, {"healthy",true} },
            }}}));
            HeadlessPlay.PresenceStarted = (console,g,at) => { started++; };
            HeadlessPlay.PresenceEnded = () => { ended++; };
            exits = new[]{ 0 }; calls.Clear();
            code = HeadlessPlay.Run(home,prefs,game);
            var qenv = Env(calls[0]);
            string qadapter = Path.Combine(Qol.LiveFolder,"ViceHookKelvaroq.dll");
            Need(code == 0 && calls.Count == 1 && qenv["COROQ_LOAD_DLLS"] == hook + ";" + qadapter && qenv[Qol.NativeVariable] == "Motels.dll" && qenv["COROQ_MODS"] == "loose.dll",
                "QoL: adapter after user hooks and native basename passed to the engine (" + qenv["COROQ_LOAD_DLLS"] + " | " + qenv[Qol.NativeVariable] + ")");
            Need(prefs.mods.SequenceEqual(new[]{"loose.dll"}) && prefs.scriptHooks.SequenceEqual(new[]{hook}),"QoL leaves prefs mod/hook lists untouched");

            prefs.safeLaunch = true;
            exits = new[]{ 0 }; calls.Clear();
            code = HeadlessPlay.Run(home,prefs,game);
            var senv = Env(calls[0]);
            Need(code == 0 && calls.Count == 1 && !senv.ContainsKey("COROQ_MODS") && !senv.ContainsKey("COROQ_LOAD_DLLS") && !senv.ContainsKey(Qol.NativeVariable),
                "safe launch mode strips user mods, hooks and QoL add-ons");
            Need(prefs.mods.SequenceEqual(new[]{"loose.dll"}) && prefs.scriptHooks.SequenceEqual(new[]{hook}) && Preferences.Load(home).safeLaunch,"safe launch keeps the stored lists and persists the mode");
            prefs.safeLaunch = false;
            exits = new[]{ 0 }; calls.Clear();
            code = HeadlessPlay.Run(home,prefs,game);
            var nenv = Env(calls[0]);
            Need(code == 0 && nenv["COROQ_MODS"] == "loose.dll" && nenv["COROQ_LOAD_DLLS"] == hook + ";" + qadapter && nenv[Qol.NativeVariable] == "Motels.dll",
                "leaving safe launch mode restores mods, hooks and QoL add-ons");

            string pendingDir = Directory.CreateDirectory(Path.Combine(root,"pending-profile")).FullName;
            QuickPlay.BeginNewGame(prefs.library[0],pendingDir);
            exits = new[]{ 0 }; calls.Clear();
            code = HeadlessPlay.Run(home,prefs,game);
            Need(code == 0 && calls.Count == 1 && !QuickPlay.IsPending(prefs.library[0]) && Env(calls[0])["COROQ_DATA_DIR"] == data,
                "a headless --play launch ignores and clears any in-process Quick Play pending profile");

            string titleGraphics = GraphicsSettings.PathIn(titleHome);
            var raceGraphics = GraphicsSettings.Load(titleHome);
            MfgUnlocker.Set(raceGraphics,true);
            DlssFgRtx2030.Set(raceGraphics,true);
            raceGraphics.SetSwitch(Fsr4Fallback.Field,Fsr4Fallback.Four);
            raceGraphics.Save(titleHome,"launcher");
            var g0 = prefs.library.Single();
            g0.mfgFallback = null; g0.routeFallback = null; g0.fsr4Fallback = null;
            int countBefore = g0.gamesSincePrep, sessionsBefore = SessionHistory.Read(titleHome).Count;
            HeadlessPlay.JournalProbe = delegate(JournalSession j) {
                j.Push("mfg unlocker loaded");
                j.Push("mfg unlocker DLSS frame generation on an RTX 20 or 30 (unofficial, experimental): taken on this rtx20 (on)");
                j.Push(Fsr4Fallback.Line);
            };
            exits = new[]{ 7 }; calls.Clear();
            code = HeadlessPlay.Run(home,prefs,game);
            HeadlessPlay.JournalProbe = null;
            var afterCrash = GraphicsSettings.Load(titleHome);
            Need(code == 7,"crash exit returned (" + code + ")");
            Need(!MfgUnlocker.On(afterCrash) && !DlssFgRtx2030.On(afterCrash) && !Fsr4Fallback.On(afterCrash),
                "headless crash applies MFG/DLSS-route/FSR4 fallbacks to the title graphics (" + MfgUnlocker.On(afterCrash) + ", " + DlssFgRtx2030.On(afterCrash) + ", " + Fsr4Fallback.On(afterCrash) + ")");
            var savedCrash = Preferences.Load(home).library.Single();
            Need(savedCrash.mfgFallback != null && savedCrash.routeFallback != null && savedCrash.fsr4Fallback != null,"fallback records saved on the game entry");
            var historyAfter = SessionHistory.Read(titleHome);
            Need(historyAfter.Count == sessionsBefore + 1 && historyAfter[0].Crashed && historyAfter[0].code == 7,
                "headless crash recorded in Perf session history (" + historyAfter.Count + " vs " + sessionsBefore + ", " + historyAfter[0].end + " " + historyAfter[0].code + ")");
            Need(savedCrash.gamesSincePrep == countBefore + 1,"prep cadence advances after a headless session (" + countBefore + " -> " + savedCrash.gamesSincePrep + ")");

            // SettingsApart.TakeBack after a headless run merges a kept settings file back into the title home.
            GraphicsSettings.Load(titleHome).Save(titleHome,"launcher");
            string apartDir = Path.Combine(data,SettingsApart.FolderName,Shell.TitleKey(entry));
            Directory.CreateDirectory(apartDir);
            File.WriteAllText(Path.Combine(apartDir,"graphics.start.json"),File.ReadAllText(titleGraphics));
            var keptApart = GraphicsSettings.Load(titleHome);
            keptApart.Upscaler = "fsr";
            keptApart.Save(apartDir,"overlay");
            File.SetLastWriteTimeUtc(Path.Combine(apartDir,"graphics.json"),DateTime.UtcNow.AddSeconds(5));
            exits = new[]{ 0 }; calls.Clear();
            code = HeadlessPlay.Run(home,prefs,game);
            Need(code == 0 && GraphicsSettings.Load(titleHome).Upscaler == "fsr" && !Directory.Exists(apartDir),
                "headless run takes settings kept apart back into the title home (" + GraphicsSettings.Load(titleHome).Upscaler + ")");
        } finally {
            HeadlessPlay.EngineProbe = null; HeadlessPlay.JournalProbe = null; HeadlessPlay.PresenceStarted = null; HeadlessPlay.PresenceEnded = null;
        }
        Console.WriteLine("headlessPlay: --play adds the game, applies settings, user mods and hooks with session env and no benchmark variables, returns the engine exit code, follows restart requests, gives up on quick repeats, clears presence, records crash fallbacks/session history/prep cadence, and takes kept-apart settings back");
    }
}
}
