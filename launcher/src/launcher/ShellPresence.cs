// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    DiscordPresence discord;
    string sessionDisplayName;
    void PresenceStart() {
        if (!demo && !Product.TestHeadless) ConnectPresence("discord-ipc-");
    }
    void ConnectPresence(string pipePrefix) {
        if (discord != null || !prefs.qolDiscordPresence) return;
        string id = PresenceConfig.Resolve(prefs.discordAppId);
        discord = new DiscordPresence(id,pipePrefix);
        UpdateDiscordActivity();
    }
    void PresenceStop() {
        var d = discord; discord = null;
        if (d != null) d.Stop(true);
    }
    internal void PresenceClear() {
        sessionDisplayName = null;
        if (discord != null) discord.Show(null);
    }
    void UpdateDiscordActivity() {
        if (discord == null || !prefs.qolDiscordPresence) return;
        if (!playing || playGame == null) { discord.Show(null); return; }
        string title = prefs.discordGameTitle ? SharedTitle(playGame,sessionDisplayName) : null;
        var activity = new Dictionary<string,object> {
            {"details","In game"},
            {"timestamps",SessionTime(playStarted)}
        };
        if (title != null) activity["state"] = title;
        discord.Show(activity);
    }
    static Dictionary<string,object> SessionTime(DateTime since) {
        return new Dictionary<string,object> { {"start",new DateTimeOffset(since).ToUnixTimeSeconds()} };
    }
    static string SharedTitle(GameEntry game,string declared) {
        if (String.IsNullOrWhiteSpace(declared) || declared != game.title || declared.Length < 2 || declared.Length > 120 ||
            declared.IndexOfAny(new[]{'\\','/','@'}) >= 0 || declared[1] == ':' ||
            declared.EndsWith(".exe",StringComparison.OrdinalIgnoreCase) || Char.IsHighSurrogate(declared[declared.Length - 1])) return null;
        foreach (char c in declared) if (Char.IsControl(c)) return null;
        return game.Title;
    }
    void PresenceIdle() { PresenceClear(); }
    void PresencePlaying(string displayName) {
        sessionDisplayName = displayName;
        UpdateDiscordActivity();
    }
    void LegacyPresencePlaying(string console,GraphicsSettings g,DateTime started) {
        UpdateDiscordActivity();
    }
    void PresenceRows(Panel list) {
        SettingLine(list,T("discordPresence"),Switch(T("discordPresence"),prefs.qolDiscordPresence,true,on => {
            prefs.qolDiscordPresence = on;
            prefs.discordHidden = !on;
            if (!on) PresenceStop();
            Persist();
            if (on) PresenceStart();
        }),T("discordGameHint"));
    }
}
}
