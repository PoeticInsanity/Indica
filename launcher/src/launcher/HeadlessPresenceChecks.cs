// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Pipes;
using System.Threading.Tasks;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal static void HeadlessPresenceChecks(string home) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("headlessPresence: " + what); };
        var savedStarted = HeadlessPlay.PresenceStarted;
        var savedEnded = HeadlessPlay.PresenceEnded;
        var savedProbe = PresenceHeadless.PreferencesProbe;
        var savedActive = PresenceHeadless.ActivePreferences;
        string savedPrefix = PresenceHeadless.PipePrefix;
        try {
            need(HeadlessPlay.PresenceStarted != null && HeadlessPlay.PresenceStarted.Method.DeclaringType == typeof(PresenceHeadless) && HeadlessPlay.PresenceStarted.Method.Name == "Started",
                "HeadlessPlay.PresenceStarted is wired directly to PresenceHeadless.Started");
            need(HeadlessPlay.PresenceEnded != null && HeadlessPlay.PresenceEnded.Method.DeclaringType == typeof(PresenceHeadless) && HeadlessPlay.PresenceEnded.Method.Name == "Ended",
                "HeadlessPlay.PresenceEnded is wired directly to PresenceHeadless.Ended");
            string dir = Path.Combine(home,"headless-presence");
            if (Directory.Exists(dir)) Directory.Delete(dir,true);
            Directory.CreateDirectory(dir);

            var on = new Preferences { language = "en", qolDiscordPresence = true, discordGameTitle = true };
            PresenceHeadless.PreferencesProbe = () => on;
            string prefix = "indica-headless-" + Guid.NewGuid().ToString("N") + "-";
            PresenceHeadless.PipePrefix = prefix;
            var start = new DateTime(2026,1,2,3,4,5,DateTimeKind.Utc);
            using (var pipe = new NamedPipeServerStream(prefix + "0",PipeDirection.InOut,1,PipeTransmissionMode.Byte,PipeOptions.Asynchronous)) {
                var connected = pipe.WaitForConnectionAsync();
                HeadlessPlay.PresenceStarted("series-x",null,start);
                need(connected.Wait(5000),"headless start connects to the local Discord pipe");
                var hello = DiscordFrame(pipe,0);
                need((int)hello["v"] == 1 && (string)hello["client_id"] == PresenceConfig.OfficialAppId,"handshake carries the official built-in app ID");
                var activity = DiscordActivityNullable(pipe);
                need(activity != null && (string)activity["details"] == "In game","activity says In game");
                var times = activity["timestamps"] as Dictionary<string,object>;
                need(times != null && Convert.ToInt64(times["start"]) == 1767323045L,"timer uses the headless session start");
                need(activity.Count == 2 && !activity.ContainsKey("assets") && !activity.ContainsKey("state") && !activity.ContainsKey("buttons"),
                    "official headless activity is strictly minimal: " + String.Join(",",activity.Keys));
                var ending = Task.Run(() => HeadlessPlay.PresenceEnded());
                var cleared = DiscordActivityNullable(pipe);
                need(cleared == null,"headless exit clears the activity");
                need(ending.Wait(5000),"headless presence stops on exit");
            }

            var off = new Preferences { language = "en", qolDiscordPresence = false };
            PresenceHeadless.PreferencesProbe = () => off;
            string silentPrefix = "indica-headless-off-" + Guid.NewGuid().ToString("N") + "-";
            PresenceHeadless.PipePrefix = silentPrefix;
            using (var pipe = new NamedPipeServerStream(silentPrefix + "0",PipeDirection.InOut,1,PipeTransmissionMode.Byte,PipeOptions.Asynchronous)) {
                var connected = pipe.WaitForConnectionAsync();
                HeadlessPlay.PresenceStarted("series-x",null,start);
                need(!connected.Wait(700),"presence off: headless launch never connects");
                HeadlessPlay.PresenceEnded();
            }

            // The headless prefs handed to HeadlessPlay.Run by the caller are authoritative.
            PresenceHeadless.PreferencesProbe = null;
            PresenceHeadless.ActivePreferences = off;
            string activeOffPrefix = "indica-headless-active-off-" + Guid.NewGuid().ToString("N") + "-";
            PresenceHeadless.PipePrefix = activeOffPrefix;
            using (var pipe = new NamedPipeServerStream(activeOffPrefix + "0",PipeDirection.InOut,1,PipeTransmissionMode.Byte,PipeOptions.Asynchronous)) {
                var connected = pipe.WaitForConnectionAsync();
                HeadlessPlay.PresenceStarted("series-x",null,start);
                need(!connected.Wait(700),"loaded headless preferences off: headless launch never connects");
                HeadlessPlay.PresenceEnded();
            }
            PresenceHeadless.ActivePreferences = null;

            var custom = new Preferences { language = "en", qolDiscordPresence = true, discordAppId = "1585909274608013455", discordGameTitle = true };
            PresenceHeadless.PreferencesProbe = () => custom;
            string customPrefix = "indica-headless-custom-" + Guid.NewGuid().ToString("N") + "-";
            PresenceHeadless.PipePrefix = customPrefix;
            using (var pipe = new NamedPipeServerStream(customPrefix + "0",PipeDirection.InOut,1,PipeTransmissionMode.Byte,PipeOptions.Asynchronous)) {
                var connected = pipe.WaitForConnectionAsync();
                HeadlessPlay.PresenceStarted("series-s",null,start);
                need(connected.Wait(5000),"custom override connects");
                var hello = DiscordFrame(pipe,0);
                need((string)hello["client_id"] == "1585909274608013455","valid custom app override is used");
                var activity = DiscordActivityNullable(pipe);
                need(activity != null && (string)activity["details"] == "In game" && activity["assets"] is Dictionary<string,object>
                    && !activity.ContainsKey("state") && !activity.ContainsKey("buttons"),"custom headless override may carry assets but no legacy state");
                var ending = Task.Run(() => HeadlessPlay.PresenceEnded());
                need(DiscordActivityNullable(pipe) == null && ending.Wait(5000),"custom headless activity clears on exit");
            }
        } finally {
            PresenceHeadless.PreferencesProbe = savedProbe;
            PresenceHeadless.ActivePreferences = savedActive;
            PresenceHeadless.PipePrefix = savedPrefix;
            PresenceHeadless.Ended();
            HeadlessPlay.PresenceStarted = savedStarted;
            HeadlessPlay.PresenceEnded = savedEnded;
        }
        Console.WriteLine("headlessPresence: HeadlessPlay hooks wired directly to PresenceHeadless (no reflection); headless starts connect with official default ID, send minimal In game+timer, clear on exit, stay silent when off, and allow assets only for a valid custom override");
    }
}
}
