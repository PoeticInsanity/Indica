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
            RequireDiscord(!PresenceConfig.Configured && PresenceConfig.ClientId == "","no built-in application ID without an environment override");
            RequireDiscord(new Preferences().discordHidden,"Discord presence is off by default");
            RequireDiscord(Files.Json.Deserialize<Preferences>("{\"language\":\"fr\"}").discordHidden,"a settings file without the switch stays off");
            var p = Files.Json.Deserialize<Preferences>("{\"language\":\"fr\",\"discordHidden\":false}");
            RequireDiscord(!p.discordHidden && !p.discordGameTitle,"old consent");
            var shell = new Shell(home,p,true);
            try {
                string offline = "indica-test-" + Guid.NewGuid().ToString("N") + "-";
                using (var pipe = new NamedPipeServerStream(offline + "0",PipeDirection.InOut,1,PipeTransmissionMode.Byte,PipeOptions.Asynchronous)) {
                    var connected = pipe.WaitForConnectionAsync();
                    shell.ConnectPresence(offline);
                    RequireDiscord(shell.discord == null && !connected.Wait(500),"no Discord connection without INDICA_DISCORD_APP_ID");
                }
                Environment.SetEnvironmentVariable(PresenceConfig.AppIdVariable,TestId);
                shell.CheckDiscordPipe(root);
                foreach (string code in Locale.Codes) {
                    var words = new Locale(code);
                    foreach (string key in new[]{"discordIdle","journalRunning","discordGameTitle","discordGameHint"})
                        RequireDiscord(!String.IsNullOrWhiteSpace(words.T(key)),key + " " + code);
                }
            } finally { shell.PresenceStop(); shell.Close(); }
            Console.WriteLine("discordGame: off by default, no connection without INDICA_DISCORD_APP_ID, pipe, consent, session, privacy and rollback OK");
        } finally { Environment.SetEnvironmentVariable(flag,saved); Environment.SetEnvironmentVariable(PresenceConfig.AppIdVariable,savedId); }
    }

    static void RequireDiscordApp(bool ok,string reason) {
        if (!ok) throw new InvalidOperationException("discordApp: " + reason);
    }

    const string RetiredAppIdSha256 = "6c98687db80560b0836ade3fc85e91c879e441834b1c7173c20d87591483a750";
    const string CoroqAppIdSha256 = "2bcf512125c115ad371ceda816c2f75f9db672e3adb3917d5d276ae66439adfe";
    const string TestId = "1234567890123456789";
    const int AppIdDigits = 19;
    static readonly string[] SkippedFolders = {".git","target","st-tmp",".vs","__pycache__",".venv"};
    static readonly string[] SkippedFiles = {".log",".etl",".dmp",".dump",".profraw",".pgd",".pgc"};

    internal static void DiscordAppChecks(string root,string home) {
        string saved = Environment.GetEnvironmentVariable(PresenceConfig.AppIdVariable);
        UiContext();
        try {
            Environment.SetEnvironmentVariable(PresenceConfig.AppIdVariable,null);
            RequireDiscordApp(PresenceConfig.ClientId == "" && !PresenceConfig.Configured,"no built-in Discord application ID");
            RequireDiscordApp(typeof(PresenceConfig).GetField("DiscordAppId",System.Reflection.BindingFlags.Static | System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.NonPublic) == null,"the built-in Coroq application ID is removed");
            RequireDiscordApp(new Preferences().discordHidden,"Discord presence is hidden by default");
            RequireDiscordApp(Files.Json.Deserialize<Preferences>("{\"language\":\"fr\"}").discordHidden,"a settings file without the switch stays hidden");
            RequireDiscordApp(PresenceConfig.LogoAsset == "indica_logo" && PresenceConfig.SeriesXAsset == "series_x" && PresenceConfig.SeriesSAsset == "series_s","asset keys");
            foreach (string wrong in new[]{""," ","abc","123","0158468232437170185","1234567890123456","12345678901234567890x",
                                          "+1234567890123456789","-1234567890123456789","12345678901234567 "," 1234567890123456789",
                                          "0000000000000000001","123456789012345678901","99999999999999999999",
                                          "1234567890123456789\n","\uff1134567890123456789","12345678x0123456789"}) {
                Environment.SetEnvironmentVariable(PresenceConfig.AppIdVariable,wrong);
                RequireDiscordApp(PresenceConfig.ClientId == "" && !PresenceConfig.Configured,"an invalid override gives no ID: \"" + wrong + "\"");
            }
            const string chosen = TestId;
            Environment.SetEnvironmentVariable(PresenceConfig.AppIdVariable,chosen);
            RequireDiscordApp(PresenceConfig.ClientId == chosen && PresenceConfig.Configured,"the environment override");
            foreach (string around in new[]{"{0}","id = \"{0}\";","x{0}y","42{0}7"}) {
                string text = String.Format(around,chosen);
                RequireDiscordApp(HoldsId(Encoding.UTF8.GetBytes(text),Sha256(Encoding.ASCII.GetBytes(chosen))) && HoldsId(Encoding.Unicode.GetBytes(text),Sha256(Encoding.ASCII.GetBytes(chosen))) &&
                    HoldsId(new byte[]{0x41}.Concat(Encoding.Unicode.GetBytes(text)).ToArray(),Sha256(Encoding.ASCII.GetBytes(chosen))),"the scan finds an ID in " + text);
            }
            RequireDiscordApp(!HoldsId(Encoding.ASCII.GetBytes(chosen.Substring(1)),Sha256(Encoding.ASCII.GetBytes(chosen))) &&
                !HoldsId(Encoding.ASCII.GetBytes(chosen.Insert(9," ")),Sha256(Encoding.ASCII.GetBytes(chosen))),"the scan needs the whole ID");
            var visible = Files.Json.Deserialize<Preferences>("{\"language\":\"fr\",\"discordHidden\":false}");
            var hidden = new Preferences { onboarded = true, language = "fr" };
            var shell = new Shell(home,visible,true);
            try {
                string prefix = "indica-test-" + Guid.NewGuid().ToString("N") + "-";
                using (var pipe = new NamedPipeServerStream(prefix + "0",PipeDirection.InOut,1,PipeTransmissionMode.Byte,PipeOptions.Asynchronous)) {
                    var connected = pipe.WaitForConnectionAsync();
                    shell.ConnectPresence(prefix);
                    RequireDiscordApp(connected.Wait(5000),"local pipe");
                    var hello = DiscordFrame(pipe,0);
                    RequireDiscordApp(hello.Count == 2 && (string)hello["client_id"] == chosen,"handshake with the configured application");
                    var activity = DiscordActivity(pipe);
                    RequireDiscordApp((string)((JsonMap)activity["assets"])["large_image"] == PresenceConfig.LogoAsset,"the Indica logo asset");
                    shell.PresenceStop();
                }
            } finally { shell.PresenceStop(); shell.Close(); }
            Environment.SetEnvironmentVariable(PresenceConfig.AppIdVariable,null);
            var offline = new Shell(home,visible,true);
            try {
                string prefix = "indica-test-" + Guid.NewGuid().ToString("N") + "-";
                using (var pipe = new NamedPipeServerStream(prefix + "0",PipeDirection.InOut,1,PipeTransmissionMode.Byte,PipeOptions.Asynchronous)) {
                    var connected = pipe.WaitForConnectionAsync();
                    offline.ConnectPresence(prefix);
                    RequireDiscordApp(offline.discord == null && !connected.Wait(500),"no connection without INDICA_DISCORD_APP_ID");
                }
                var rows = new StackPanel();
                offline.PresenceRows(rows);
                RequireDiscordApp(!LogicalAll<CheckBox>(rows).Any(),"no Discord switch without an application ID");
            } finally { offline.PresenceStop(); offline.Close(); }
            Environment.SetEnvironmentVariable(PresenceConfig.AppIdVariable,chosen);
            var quiet = new Shell(home,hidden,true);
            try {
                string prefix = "indica-test-" + Guid.NewGuid().ToString("N") + "-";
                using (var pipe = new NamedPipeServerStream(prefix + "0",PipeDirection.InOut,1,PipeTransmissionMode.Byte,PipeOptions.Asynchronous)) {
                    var connected = pipe.WaitForConnectionAsync();
                    quiet.ConnectPresence(prefix);
                    RequireDiscordApp(quiet.discord == null && !connected.Wait(500),"hidden by default: no connection");
                }
                var cards = new StackPanel();
                quiet.PresenceRows(cards);
                RequireDiscordApp(LogicalAll<CheckBox>(cards).Any(c => NameOf(c) == quiet.T("discordPresence") && c.IsChecked == false),"the switch is shown off when hidden");
            } finally { quiet.PresenceStop(); quiet.Close(); }
            string tree = SourceTree();
            int scanned = 0;
            foreach (string file in tree == null ? new string[0] : TreeFiles(tree)) {
                scanned++;
                byte[] data = File.ReadAllBytes(file);
                RequireDiscordApp(!HoldsId(data,RetiredAppIdSha256),"the retired application's ID in " + file.Substring(tree.Length).TrimStart('\\'));
                RequireDiscordApp(!HoldsId(data,CoroqAppIdSha256),"the former Coroq application's ID in " + file.Substring(tree.Length).TrimStart('\\'));
            }
            RequireDiscordApp(tree == null || scanned > 100,"files scanned: " + scanned);
            Console.WriteLine("discordApp: no built-in application ID, Discord off by default, " + PresenceConfig.AppIdVariable + " validated override in the handshake, indica_logo asset, " +
                (tree == null ? "no source tree here to look through" : "retired and former Coroq IDs absent from " + scanned + " files of " + tree + " (bin aside)"));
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

    void CheckDiscordPipe(string folder) {
        string config = Path.Combine(folder,"MicrosoftGame.Config");
        string path = Path.Combine(folder,"private-file.exe");
        const string manifest = "<Game><ShellVisuals DefaultDisplayName=\"{0}\"/><ExecutableList>"
            + "<Executable Name=\"private-file.exe\"/></ExecutableList></Game>";
        File.WriteAllBytes(path,new byte[0]);
        File.WriteAllText(config,String.Format(manifest,"  Essai   &amp; Éclat  "));
        var game = new GameEntry { path = path, title = GamePackage.Read(folder).Title };
        string declared = Installation.Select(path).DisplayName;
        RequireDiscord(game.Title == "Essai & Éclat" && declared == game.Title,"library title");
        current = new GameEntry { title = "Other selection" };
        var card = new StackPanel();
        PresenceRows(card);
        var switches = LogicalAll<CheckBox>(card).ToList();
        var master = switches.Single(c => NameOf(c) == T("discordPresence"));
        var title = switches.Single(c => NameOf(c) == T("discordGameTitle"));
        RequireDiscord(master.IsChecked == true && title.IsChecked == false && title.IsEnabled,"initial switches");
        Action<CheckBox,bool> select = (control,on) => {
            control.IsChecked = on;
            control.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        };
        var start = new DateTime(2026,1,1,0,0,0,DateTimeKind.Utc);
        string prefix = "indica-test-" + Guid.NewGuid().ToString("N") + "-";
        using (var pipe = new NamedPipeServerStream(prefix + "0",PipeDirection.InOut,1,PipeTransmissionMode.Byte,PipeOptions.Asynchronous)) {
            var connected = pipe.WaitForConnectionAsync();
            select(master,false);
            ConnectPresence(prefix);
            PresencePlaying(declared);
            PresenceIdle();
            RequireDiscord(prefs.discordHidden && !title.IsEnabled && discord == null && !connected.IsCompleted,"disabled connection");
            select(master,true);
            RequireDiscord(title.IsEnabled && discord == null,"demo must stay offline");
            ConnectPresence(prefix);
            RequireDiscord(connected.Wait(5000),"local pipe");
            var hello = DiscordFrame(pipe,0);
            RequireDiscord(hello.Count == 2 && (int)hello["v"] == 1 && (string)hello["client_id"] == PresenceConfig.ClientId,"handshake");
            CheckDiscordActivity(pipe,null,false);

            playing = true; playGame = game; playStarted = start;
            PresencePlaying(declared);
            CheckDiscordActivity(pipe,null,true);
            select(title,true);
            RequireDiscord(Files.Json.Deserialize<Preferences>(Files.Json.Serialize(prefs)).discordGameTitle,"saved choice");
            CheckDiscordActivity(pipe,game.Title,true);
            PresencePlaying(declared);
            CheckDiscordActivity(pipe,game.Title,true);
            select(title,false);
            CheckDiscordActivity(pipe,null,true);
            select(title,true);
            CheckDiscordActivity(pipe,game.Title,true);
            playing = false; playGame = null;
            PresenceIdle();
            CheckDiscordActivity(pipe,null,false);

            File.WriteAllText(config,String.Format(manifest,"ms-resource:label"));
            game.title = GamePackage.Read(folder).Title;
            playing = true; playGame = game;
            PresencePlaying(Installation.Select(path).DisplayName);
            CheckDiscordActivity(pipe,null,true);
            game.title = null;
            RequireDiscord(game.Title == (GameFolder.Enabled ? GameFolder.FallbackTitle(path) : "private-file") && (!GameFolder.Enabled || game.Title != "private-file"),"file fallback");
            PresencePlaying(null);
            CheckDiscordActivity(pipe,null,true);
            game.title = "Old name";
            RequireDiscord(SharedTitle(game,declared) == null,"stale title");
            foreach (string unsafeName in new[]{""," ","X",path,@"\\host\share","dir/file","D:local","private-file.exe",
                                               "a@b","a\nb","bad\uD800",new string('a',121)}) {
                game.title = unsafeName;
                RequireDiscord(SharedTitle(game,unsafeName) == null,"unsafe title");
            }
            foreach (string valid in new[]{"AB","Essai : édition",new string('a',120)}) {
                game.title = valid;
                RequireDiscord(SharedTitle(game,valid) == valid,"title bounds");
            }
            Environment.SetEnvironmentVariable("COROQ_DISCORD_GAME","0");
            var legacy = new StackPanel();
            PresenceRows(legacy);
            RequireDiscord(LogicalAll<CheckBox>(legacy).Count() == 1 &&
                LogicalAll<TextBlock>(legacy).Any(t => t.Text == T("discordPresenceHint")),"legacy setting");
            game.title = declared;
            LegacyPresencePlaying("series-s",null,start);
            var prior = DiscordActivity(pipe);
            RequireDiscord((string)prior["details"] == T("discordPlaying") && (string)prior["state"] == "Series S" &&
                (string)((JsonMap)prior["assets"])["small_image"] == PresenceConfig.SeriesSAsset,"legacy activity");
            Environment.SetEnvironmentVariable("COROQ_DISCORD_GAME","1");
            PresencePlaying(declared);
            CheckDiscordActivity(pipe,game.Title,true);
            select(master,false);
            playing = false; playGame = null;
            PresenceIdle();
            var end = pipe.ReadAsync(new byte[1],0,1);
            RequireDiscord(end.Wait(5000) && end.Result == 0 && discord == null && prefs.discordHidden,"frame after withdrawal");
        }
    }

    static void CheckDiscordActivity(Stream pipe,string title,bool inGame) {
        var activity = DiscordActivity(pipe);
        RequireDiscord((string)activity["state"] == (inGame ? "En jeu" : "Dans le lanceur"),"state");
        var assets = (JsonMap)activity["assets"];
        RequireDiscord(assets.Count == 1 && (string)assets["large_image"] == "indica_logo","logo only");
        RequireDiscord(title == null ? !activity.ContainsKey("details") : (string)activity["details"] == title,"library title in details");
        if (inGame) {
            var times = (JsonMap)activity["timestamps"];
            RequireDiscord(times.Count == 1 && Convert.ToInt64(times["start"]) == 1767225600L,"session clock");
        }
        RequireDiscord(activity.Count == 2 + (inGame ? 1 : 0) + (title == null ? 0 : 1),"extra fields");
    }

    static JsonMap DiscordActivity(Stream pipe) {
        var message = DiscordFrame(pipe,1);
        var args = (JsonMap)message["args"];
        Guid nonce;
        RequireDiscord(message.Count == 3 && (string)message["cmd"] == "SET_ACTIVITY" &&
            Guid.TryParse((string)message["nonce"],out nonce) && args.Count == 2 && (int)args["pid"] > 0,"activity envelope");
        return (JsonMap)args["activity"];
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
