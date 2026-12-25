// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;

namespace Coroq {
/// <summary>Discord Rich Presence for headless --play launches, where no Shell
/// window exists. Wired directly to HeadlessPlay.PresenceStarted/Ended. The
/// payload helper is shared with the windowed launcher: official built-in app
/// is strictly minimal, only a valid custom app override gets assets/state.</summary>
internal static class PresenceHeadless {
    static readonly object gate = new object();
    static DiscordPresence active;
    internal static Func<Preferences> PreferencesProbe;
    // The headless --play preferences already loaded and migrated by the caller.
    internal static Preferences ActivePreferences;
    internal static string PipePrefix = "discord-ipc-";

    internal static void Started(string console,GraphicsSettings graphics,DateTime started) {
        Preferences prefs;
        try { prefs = PreferencesProbe != null ? PreferencesProbe() : ActivePreferences ?? Preferences.Load(App.RoamingHome); }
        catch (Exception e) { if (e is OutOfMemoryException) throw; return; }
        if (prefs == null || !prefs.qolDiscordPresence) return;
        string id = PresenceConfig.Resolve(prefs.discordAppId);
        var activity = DiscordPayload.InGame(id,null,started);
        lock (gate) {
            var old = active; active = null;
            if (old != null) old.Stop(false);
            var made = new DiscordPresence(id,String.IsNullOrEmpty(PipePrefix) ? "discord-ipc-" : PipePrefix);
            made.Show(activity);
            active = made;
        }
    }

    internal static void Ended() {
        lock (gate) {
            var d = active; active = null;
            if (d != null) d.Stop(true);
        }
    }

    internal static void Reset() {
        PreferencesProbe = null;
        ActivePreferences = null;
        PipePrefix = "discord-ipc-";
        Ended();
    }
}
}
