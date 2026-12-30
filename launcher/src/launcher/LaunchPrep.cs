// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;

namespace Coroq {
internal sealed class LaunchPrepared {
    internal Installation Game;
    internal GameEntry Entry;
    internal string TitleHome, GraphicsPath, LaunchConsole, GraphicsProblem;
    internal MfgFallback RouteMark;
    internal GraphicsSettings Graphics;
    internal ProcessStartInfo Command;
    internal bool NoMods, ModsLoaded, ConsoleMoved, SpentCardDiagnostics, AutoPrepare;
    internal bool MfgOn, MfgForced, RouteOn, RouteForced, Fsr4On, ReleaseForced;
    internal QolSelection Qol;
}

internal static class LaunchPrep {
    internal static string SettingsPath(string titleHome) { return Path.Combine(titleHome,OverlayKey.FileName); }
    internal static LaunchPrepared Prepare(string home,Preferences prefs,Locale locale,bool dark,Hardware hardware,Func<IList<Display>> monitors,
            GameEntry g,string cliGraphics,string cliConsole,string runConsole,bool noMods,bool safeLaunch,bool playNow,bool benchRun,Action onGraphicsWrote,bool autoPrepareAllowed = false,bool demo = false) {
        var plan = new LaunchPrepared { Entry = g };
        plan.Game = Installation.Select(g.path); GameFolder.Apart(plan.Game.Root,prefs);
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Game folder: " + GameFolder.Report(GameFolder.Inspect(plan.Game.Root)));
        Files.Probe(prefs.ActiveCache,"cacheUnwritable");
        Files.Probe(prefs.ActiveData,"dataUnwritable");
        var displays = monitors();
        string titleHome = LaunchDefaults.TitleHome(home,prefs,hardware,displays,g,
            gs => LaunchDefaults.PcFor(gs,prefs,hardware,displays,LaunchDefaults.Tuned(home,prefs,hardware,displays,demo),g.console),onGraphicsWrote,demo);
        plan.TitleHome = titleHome;
        GraphicsSettings graphics;
        string graphicsProblem = null;
        try {
            graphics = GraphicsSettings.ForLaunch(titleHome,prefs.language);
            if (Shell.KnowMonitor(graphics,monitors)) graphics.Save(titleHome,"launcher");
        }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; graphicsProblem = locale.Error(e); graphics = GraphicsSettings.Load(titleHome); }
        plan.Graphics = graphics; plan.GraphicsProblem = graphicsProblem;
        string preparedConsole = g.shaders == "ready" && g.essentialTotal > 0 ? g.console : null;
        try { if (graphics.TakeConsoleRequest(g,titleHome)) plan.ConsoleMoved = true; }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; if (graphicsProblem == null) { graphicsProblem = locale.Error(e); plan.GraphicsProblem = graphicsProblem; } }
        var effective = prefs.For(g);
        if (QuickPlay.ApplyPending(g,effective) && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Quick Play: new game uses an isolated data profile");
        if (!benchRun && !demo) AchievementsIntegration.BeginSession(home,effective);
        string launchConsole = runConsole ?? cliConsole ?? g.console;
        if (ShaderPrep.PerConsole) g.On(launchConsole,delegate { preparedConsole = g.shaders == "ready" && g.essentialTotal > 0 ? launchConsole : null; });
        plan.LaunchConsole = launchConsole;
        plan.GraphicsPath = GraphicsSettings.PathIn(titleHome);
        var command = Product.Command(plan.Game,effective,locale,dark,hardware,launchConsole);
        if (noMods) {
            command.EnvironmentVariables.Remove(Mods.Variable); command.EnvironmentVariables.Remove("COROQ_LOAD_DLLS");
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,safeLaunch
                ? "Session: safe launch mode: played without mods, script hooks or QoL add-ons; the lists are kept"
                : "Session: played once without mods or script hooks on the player's request; the lists are kept for the next launch");
        }
        plan.NoMods = noMods;
        plan.ModsLoaded = !benchRun && (!String.IsNullOrEmpty(command.EnvironmentVariables[Mods.Variable]) || !String.IsNullOrEmpty(command.EnvironmentVariables["COROQ_LOAD_DLLS"]));
        plan.Qol = Qol.Apply(command.EnvironmentVariables,prefs,!noMods && !benchRun,home);
        int runStream = Tuning.Floored(effective.streamBudget,launchConsole);
        if (runStream != effective.streamBudget && Diagnostics.Enabled && !demo)
            Diagnostics.LauncherLog(home,"Streaming budget " + Tuning.Megabytes(effective.streamBudget) + " raised to " + Tuning.Megabytes(runStream) + " for this Series S run: the Series S floor");
        Precompile.ConfigurePlay(command,preparedConsole != null && preparedConsole == launchConsole,playNow,benchRun);
        if (!benchRun && command.EnvironmentVariables[Precompile.ScopeVariable] == Precompile.Needed && autoPrepareAllowed && g.preload && !g.prepPaused) plan.AutoPrepare = true;
        graphics.Apply(command,plan.GraphicsPath);
        if (!benchRun && String.IsNullOrEmpty(command.EnvironmentVariables["COROQ_SETTINGS"])) command.EnvironmentVariables["COROQ_SETTINGS"] = SettingsPath(titleHome);
        var latencyCard = hardware == null ? null : hardware.Preferred;
        LowLatency.ApplyLaunch(command.EnvironmentVariables,latencyCard,graphics.VendorLatency && !benchRun && cliGraphics == null);
        if (cliGraphics != null && !benchRun) {
            command.EnvironmentVariables["COROQ_GRAPHICS_FILE"] = cliGraphics;
            try { GraphicsSettings.FillDefaults(cliGraphics); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        }
        if (Diagnostics.Enabled) {
            string replaced = Product.Replaced(command,Environment.GetEnvironmentVariable);
            if (replaced != null) Diagnostics.LauncherLog(home,replaced);
        }
        bool mfgOn = MfgUnlocker.On(graphics), mfgForced = MfgUnlocker.Forced(command.EnvironmentVariables[MfgUnlocker.Env]) != null;
        try { MfgUnlocker.Prepare(command,titleHome,graphics); }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"MFG Unlocker settings not written: " + e.Message); }
        bool routeOn = DlssFgRtx2030.On(graphics), routeForced = MfgUnlocker.Forced(command.EnvironmentVariables[DlssFgRtx2030.Env]) != null;
        bool fsr4On = Fsr4Fallback.On(graphics), releaseForced = MfgRelease.HeldBy(name => command.EnvironmentVariables[name]) != null;
        var routeMark = DlssFgRtx2030.Prepare(command,g,graphics);
        if (routeMark != null && Diagnostics.Enabled)
            Diagnostics.LauncherLog(home,"DLSS frame generation on an RTX 20 or 30 kept off by the launcher's guard: " + DlssFgRtx2030.FallbackVariable + "=" + routeMark.cause);
        if (cliGraphics == null && MfgRelease.FileGone(command,g,graphics)) {
            try { MfgRelease.Missed(titleHome,g,MfgRelease.Own,"its file is gone",null,home,DateTime.UtcNow); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
            graphics.SetSwitch(MfgRelease.Field,null);
        }
        string releaseGone = MfgRelease.Prepare(command,g,graphics);
        if (releaseGone != null && Diagnostics.Enabled) Diagnostics.LauncherLog(home,"MFG Unlocker's version stays on Auto: " + MfgRelease.GivenUpVariable + "=" + releaseGone);
        if (Diagnostics.Enabled && DlssFgRtx2030.ThirdParty(null,Engine.Folder))
            Diagnostics.LauncherLog(home,"A " + DlssFgRtx2030.ThirdPartyFile + " beside the engine (a third-party package) takes NGX: DLSS frame generation on an RTX 20 or 30 is not taken with it");
        command.EnvironmentVariables["COROQ_PIPELINE_SHARE"] = "0";
        if (!benchRun && !demo) AchievementsIntegration.ConfigureLaunch(command,effective,home);
        plan.Command = command;
        plan.MfgOn = mfgOn; plan.MfgForced = mfgForced; plan.RouteOn = routeOn; plan.RouteForced = routeForced; plan.Fsr4On = fsr4On; plan.ReleaseForced = releaseForced; plan.RouteMark = routeMark;
        plan.SpentCardDiagnostics = !benchRun && Product.SpendCardDiagnostics(prefs);
        return plan;
    }

    internal static string StartSession(string home,ProcessStartInfo command,Func<string,bool> mark = null) {
        string folder = MeasuredSession.NewFolder(home);
        if (mark != null && !mark(folder)) {
            try { if (Directory.Exists(folder)) Files.RemoveTree(folder); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
            return null;
        }
        command.EnvironmentVariables["COROQ_SESSION_DIR"] = folder;
        string file = CliExtras.LiveFile(home);
        try {
            Directory.CreateDirectory(Path.GetDirectoryName(file));
            if (File.Exists(file)) File.Delete(file);
            command.EnvironmentVariables["COROQ_LIVE_FILE"] = file;
        } catch (IOException) {} catch (UnauthorizedAccessException) {}
        return folder;
    }

    internal static void Persist(Preferences prefs,string home) {
        prefs.Write(home);
    }
}
}
