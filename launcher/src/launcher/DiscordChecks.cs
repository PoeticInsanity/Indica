// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Pipes;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Windows;
using System.Windows.Controls;
using JsonMap = System.Collections.Generic.Dictionary<string,object>;

namespace Coroq {
internal sealed partial class Shell {
    static void RequireDiscord(bool ok,string reason) {
        if (!ok) throw new InvalidOperationException("discordGame: " + reason);
    }

    internal static void DiscordGameChecks(string root,string home) {
        const string flag = "COROQ_DISCORD_GAME";
        string saved = Environment.GetEnvironmentVariable(flag), savedId = Environment.GetEnvironmentVariable(PresenceConfig.AppIdVariable);
        UiContext();
        try {
            Environment.SetEnvironmentVariable(flag,null);
            Environment.SetEnvironmentVariable(PresenceConfig.AppIdVariable,null);
            RequireDiscord(PresenceConfig.GameEnabled,"feature default");
            RequireDiscord(PresenceConfig.ClientId == PresenceConfig.OfficialAppId && PresenceConfig.Configured,"the official game application is the built-in default");
            RequireDiscord(PresenceConfig.Resolve(null) == PresenceConfig.OfficialAppId,"no override uses the official application");
            RequireDiscord(PresenceConfig.Resolve("1585909274608013455") == "1585909274608013455","a valid configured override is accepted");
            RequireDiscord(PresenceConfig.Resolve("bad") == PresenceConfig.OfficialAppId,"an invalid configured override falls back to the official application");
            Environment.SetEnvironmentVariable(PresenceConfig.AppIdVariable,"1234567890123456789");
            RequireDiscord(PresenceConfig.Resolve("1585909274608013455") == "1234567890123456789","the environment override wins");
            Environment.SetEnvironmentVariable(PresenceConfig.AppIdVariable,null);

            var fresh = new Preferences();
            RequireDiscord(fresh.qolDiscordPresence && !fresh.discordHidden && fresh.discordAppId == null,"Discord presence is on for a new install");
            Directory.CreateDirectory(home);
            fresh.Write(home);
            string file = Path.Combine(home,"settings");
            var props = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(file));
            props.Remove("qolDiscordPresence");
            props["discordHidden"] = true;
            File.WriteAllText(file,Files.Json.Serialize(props));
            var migrated = Preferences.Load(home);
            RequireDiscord(migrated.qolDiscordPresence && !migrated.discordHidden,"an existing install without the new switch migrates to on");
            props["qolDiscordPresence"] = false;
            props["discordHidden"] = true;
            File.WriteAllText(file,Files.Json.Serialize(props));
            var kept = Preferences.Load(home);
            RequireDiscord(!kept.qolDiscordPresence && kept.discordHidden,"a new explicit off choice stays off");
            kept.Write(home);
            RequireDiscord(Preferences.Load(home).qolDiscordPresence == false,"the off choice round trips");
            Directory.Delete(home,true); Directory.CreateDirectory(home);

            foreach (string key in new[]{"discordIdle","journalRunning","discordGameTitle","discordGameHint"})
                foreach (string code in Locale.Codes)
                    RequireDiscord(!String.IsNullOrWhiteSpace(new Locale(code).T(key)),key + " " + code);
            foreach (string code in Locale.Codes) {
                var l = new Locale(code); string copy = l.T("nothingSent","indica.example");
                RequireDiscord(copy.Contains("indica.example") && copy.Contains("INDICA_DISCORD_APP_ID") && !copy.Contains("{0}"),code + ": nothingSent names the optional app ID and keeps {0}");
                RequireDiscord(copy.IndexOf("GitHub",StringComparison.OrdinalIgnoreCase) < 0,code + ": nothingSent keeps the upstream GitHub removal");
            }
            RequireDiscord(new Locale("en").T("nothingSent","indica.example").Contains("built-in official Discord app"),"nothingSent says the official app is built in and on");

            var on = new Preferences { language = "en", qolDiscordPresence = true, discordGameTitle = true };
            var shell = new Shell(home,on,true);
            try {
                string prefix = "indica-test-" + Guid.NewGuid().ToString("N") + "-";
                using (var pipe = new NamedPipeServerStream(prefix + "0",PipeDirection.InOut,1,PipeTransmissionMode.Byte,PipeOptions.Asynchronous)) {
                    var connected = pipe.WaitForConnectionAsync();
                    shell.ConnectPresence(prefix);
                    RequireDiscord(connected.Wait(5000),"local pipe");
                    var hello = DiscordFrame(pipe,0);
                    RequireDiscord(hello.Count == 2 && (int)hello["v"] == 1 && (string)hello["client_id"] == PresenceConfig.OfficialAppId,"handshake with the official game application");
                    var start = new DateTime(2026,1,1,0,0,0,DateTimeKind.Utc);
                    shell.playing = true; shell.playGame = new GameEntry { title = "Grand Theft Auto VI" }; shell.playStarted = start;
                    shell.PresencePlaying("Grand Theft Auto VI");
                    var activity = DiscordActivityNullable(pipe);
                    RequireDiscord(activity != null && (string)activity["details"] == "In game","activity says In game");
                    var times = activity["timestamps"] as JsonMap;
                    RequireDiscord(times != null && Convert.ToInt64(times["start"]) == 1767225600L,"elapsed timer starts at the session start");
                    RequireDiscord(!activity.ContainsKey("assets") && !activity.ContainsKey("buttons") && !activity.ContainsKey("state") && activity.Count == 2,
                        "official activity stays strictly minimal even with legacy game-title setting: " + String.Join(",",activity.Keys));
                    shell.PresenceIdle();
                    RequireDiscord(DiscordActivityNullable(pipe) == null,"the activity is cleared when the game ends");
                    RequireDiscord(!shell.prefs.discordHidden && shell.prefs.qolDiscordPresence,"enabled state before toggling off");
                }
            } finally { shell.PresenceStop(); shell.Close(); }
            Environment.SetEnvironmentVariable(PresenceConfig.AppIdVariable,"1234567890123456789");
            var custom = new Preferences { language = "en", qolDiscordPresence = true, discordAppId = "1585909274608013455", discordGameTitle = true };
            var cshell = new Shell(home,custom,true);
            try {
                string prefix = "indica-test-" + Guid.NewGuid().ToString("N") + "-";
                using (var pipe = new NamedPipeServerStream(prefix + "0",PipeDirection.InOut,1,PipeTransmissionMode.Byte,PipeOptions.Asynchronous)) {
                    var connected = pipe.WaitForConnectionAsync();
                    cshell.ConnectPresence(prefix);
                    RequireDiscord(connected.Wait(5000),"override local pipe");
                    var hello = DiscordFrame(pipe,0);
                    RequireDiscord((string)hello["client_id"] == "1234567890123456789","environment override has priority over the configured fallback");
                    var start = new DateTime(2026,1,1,0,0,0,DateTimeKind.Utc);
                    cshell.playing = true; cshell.playGame = new GameEntry { title = "Grand Theft Auto VI" }; cshell.playStarted = start;
                    cshell.PresencePlaying("Grand Theft Auto VI");
                    var rich = DiscordActivityNullable(pipe);
                    var state = rich == null ? null : rich["state"] as string;
                    var assets = rich == null ? null : rich["assets"] as JsonMap;
                    RequireDiscord(rich != null && (string)rich["details"] == "In game" && state == "Grand Theft Auto VI"
                        && assets != null && (string)assets["large_image"] == PresenceConfig.LogoAsset,"valid custom override may carry its state and assets: " + (rich == null ? "none" : String.Join(",",rich.Keys)));
                    cshell.prefs.discordGameTitle = false; cshell.UpdateDiscordActivity();
                    var lean = DiscordActivityNullable(pipe);
                    RequireDiscord(lean != null && !lean.ContainsKey("state") && lean["assets"] is JsonMap && lean.Count == 3,"custom override omits state when the title option is off: " + (lean == null ? "none" : String.Join(",",lean.Keys)));
                    cshell.PresenceIdle();
                    RequireDiscord(DiscordActivityNullable(pipe) == null,"custom override is cleared when the game ends");
                }
            } finally { cshell.PresenceStop(); cshell.Close(); }
            Environment.SetEnvironmentVariable(PresenceConfig.AppIdVariable,null);
            var off = new Preferences { language = "en", qolDiscordPresence = false };
            var offline = new Shell(home,off,true);
            try {
                string prefix = "indica-test-" + Guid.NewGuid().ToString("N") + "-";
                using (var pipe = new NamedPipeServerStream(prefix + "0",PipeDirection.InOut,1,PipeTransmissionMode.Byte,PipeOptions.Asynchronous)) {
                    var connected = pipe.WaitForConnectionAsync();
                    offline.ConnectPresence(prefix);
                    RequireDiscord(offline.discord == null && !connected.Wait(500),"off: no connection");
                }
            } finally { offline.PresenceStop(); offline.Close(); }
            Console.WriteLine("discordGame: official app id default, default on for new and migrated installs, override config/env, minimal In game activity, cleared on game exit, silent when off");
        } finally { Environment.SetEnvironmentVariable(flag,saved); Environment.SetEnvironmentVariable(PresenceConfig.AppIdVariable,savedId); }
    }

    static void RequireDiscordApp(bool ok,string reason) {
        if (!ok) throw new InvalidOperationException("discordApp: " + reason);
    }

    const string RetiredAppIdSha256 = "6c98687db80560b0836ade3fc85e91c879e441834b1c7173c20d87591483a750";
    const string CoroqAppIdSha256 = "2bcf512125c115ad371ceda816c2f75f9db672e3adb3917d5d276ae66439adfe";
    const int AppIdDigits = 19;
    static readonly string[] SkippedFolders = {".git","target","st-tmp",".vs","__pycache__",".venv"};
    static readonly string[] SkippedFiles = {".log",".etl",".dmp",".dump",".profraw",".pgd",".pgc"};

    internal static void DiscordAppChecks(string root,string home) {
        string saved = Environment.GetEnvironmentVariable(PresenceConfig.AppIdVariable);
        UiContext();
        try {
            Environment.SetEnvironmentVariable(PresenceConfig.AppIdVariable,null);
            RequireDiscordApp(PresenceConfig.ClientId == PresenceConfig.OfficialAppId && PresenceConfig.Configured,"official game app id is built in");
            RequireDiscordApp(PresenceConfig.LogoAsset == "indica_logo" && PresenceConfig.SeriesXAsset == "series_x" && PresenceConfig.SeriesSAsset == "series_s","asset names");
            foreach (string wrong in new[]{""," ","abc","123","0158468232437170185","1234567890123456","12345678901234567890x",
                                          "+1234567890123456789","-1234567890123456789","12345678901234567 "," 1234567890123456789",
                                          "0000000000000000001","123456789012345678901","99999999999999999999",
                                          "1234567890123456789\n","\uff1134567890123456789","12345678x0123456789"}) {
                RequireDiscordApp(!PresenceConfig.ValidId(wrong) && PresenceConfig.Resolve(wrong) == PresenceConfig.OfficialAppId,"an invalid id gives the official default: " + wrong);
            }
            const string chosen = "1234567890123456789";
            Environment.SetEnvironmentVariable(PresenceConfig.AppIdVariable,chosen);
            RequireDiscordApp(PresenceConfig.ClientId == chosen && PresenceConfig.Configured,"the environment override");
            RequireDiscordApp(PresenceConfig.Resolve("1585909274608013455") == chosen,"the environment override wins");
            Environment.SetEnvironmentVariable(PresenceConfig.AppIdVariable,null);
            RequireDiscordApp(PresenceConfig.Resolve("1585909274608013455") == "1585909274608013455","optional configured override");
            RequireDiscordApp(PresenceConfig.Resolve("") == PresenceConfig.OfficialAppId && PresenceConfig.Resolve(null) == PresenceConfig.OfficialAppId,"empty override falls back");

            var visible = new Preferences { language = "en", qolDiscordPresence = true };
            var shell = new Shell(home,visible,true);
            try {
                var card = new StackPanel();
                shell.PresenceRows(card);
                var master = LogicalAll<CheckBox>(card).SingleOrDefault(c => NameOf(c) == shell.T("discordPresence"));
                RequireDiscordApp(master != null && master.IsChecked == true,"the single presence switch is shown on by default");
                master.IsChecked = false;
                master.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
                RequireDiscordApp(!shell.prefs.qolDiscordPresence && shell.prefs.discordHidden,"turning the switch off saves the off choice");
                master.IsChecked = true;
                master.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
                RequireDiscordApp(shell.prefs.qolDiscordPresence && !shell.prefs.discordHidden,"turning the switch on saves the on choice");
            } finally { shell.PresenceStop(); shell.Close(); }

            string tree = SourceTree();
            int scanned = 0;
            foreach (string file in tree == null ? new string[0] : TreeFiles(tree)) {
                scanned++;
                byte[] data = File.ReadAllBytes(file);
                RequireDiscordApp(!HoldsId(data,RetiredAppIdSha256),"the retired application's ID in " + file.Substring(tree.Length).TrimStart('\\'));
                RequireDiscordApp(!HoldsId(data,CoroqAppIdSha256),"the former Coroq application's ID in " + file.Substring(tree.Length).TrimStart('\\'));
            }
            RequireDiscordApp(tree == null || scanned > 100,"files scanned: " + scanned);
            Console.WriteLine("discordApp: official built-in app id, optional override validation, single switch on by default, retired and former Coroq IDs absent from " + scanned + " files");
        } finally { Environment.SetEnvironmentVariable(PresenceConfig.AppIdVariable,saved); }
    }

    static string SourceTree() {
        foreach (string start in new[]{AppDomain.CurrentDomain.BaseDirectory,Environment.CurrentDirectory})
            for (var dir = new DirectoryInfo(start); dir != null; dir = dir.Parent)
                if (File.Exists(Path.Combine(dir.FullName,"launcher","src","launcher","Discord.cs"))) return dir.FullName.TrimEnd('\\');
        return null;
    }

    static IEnumerable<string> TreeFiles(string root) {
        var pending = new Stack<string>();
        pending.Push(root);
        while (pending.Count > 0) {
            string dir = pending.Pop();
            foreach (string sub in Directory.GetDirectories(dir)) {
                string name = Path.GetFileName(sub);
                if (SkippedFolders.Contains(name,StringComparer.OrdinalIgnoreCase) || (dir == root && name.Equals("bin",StringComparison.OrdinalIgnoreCase))) continue;
                if ((File.GetAttributes(sub) & FileAttributes.ReparsePoint) != 0) continue;
                pending.Push(sub);
            }
            foreach (string file in Directory.GetFiles(dir)) {
                string name = Path.GetFileName(file);
                if (name.Equals(".git",StringComparison.OrdinalIgnoreCase) || SkippedFiles.Contains(Path.GetExtension(name),StringComparer.OrdinalIgnoreCase)) continue;
                yield return file;
            }
        }
    }

    static string Sha256(byte[] data) {
        using (var sha = SHA256.Create()) return BitConverter.ToString(sha.ComputeHash(data)).Replace("-","").ToLowerInvariant();
    }

    static bool HoldsId(byte[] data,string idSha256) {
        using (var sha = SHA256.Create()) {
            for (int step = 1; step <= 2; step++)
                for (int phase = 0; phase < step; phase++) {
                    var run = new StringBuilder();
                    for (int i = phase; ; i += step) {
                        bool end = i >= data.Length;
                        if (!end && data[i] >= '0' && data[i] <= '9' && (step == 1 || (i + 1 < data.Length && data[i + 1] == 0))) { run.Append((char)data[i]); continue; }
                        for (int at = 0; at + AppIdDigits <= run.Length; at++) {
                            byte[] hash = sha.ComputeHash(Encoding.ASCII.GetBytes(run.ToString(at,AppIdDigits)));
                            if (BitConverter.ToString(hash).Replace("-","").ToLowerInvariant() == idSha256) return true;
                        }
                        run.Clear();
                        if (end) break;
                    }
                }
        }
        return false;
    }

    static JsonMap DiscordActivityNullable(Stream pipe) {
        var message = DiscordFrame(pipe,1);
        var args = (JsonMap)message["args"];
        return args.ContainsKey("activity") ? args["activity"] as JsonMap : null;
    }

    static JsonMap DiscordFrame(Stream pipe,int opcode) {
        var header = DiscordBytes(pipe,8);
        int size = BitConverter.ToInt32(header,4);
        RequireDiscord(BitConverter.ToInt32(header,0) == opcode && size > 0 && size < 4096,"frame header");
        var frame = Files.Json.Deserialize<JsonMap>(new UTF8Encoding(false,true).GetString(DiscordBytes(pipe,size)));
        byte[] response = Encoding.UTF8.GetBytes(opcode == 0 ? "{\"evt\":\"READY\"}" : "{}");
        byte[] bytes = BitConverter.GetBytes(1).Concat(BitConverter.GetBytes(response.Length)).Concat(response).ToArray();
        pipe.Write(bytes,0,bytes.Length);
        return frame;
    }

    static byte[] DiscordBytes(Stream pipe,int count) {
        var bytes = new byte[count];
        for (int n = 0; n < count;) {
            var read = pipe.ReadAsync(bytes,n,count - n);
            RequireDiscord(read.Wait(5000) && read.Result > 0,"incomplete frame");
            n += read.Result;
        }
        return bytes;
    }
}
}
