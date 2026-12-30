// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class OldSettingsChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("oldSettings: " + what); }
    static readonly string[] Gone = {"whilePlaying","benchSave","warmRate","monitor","customProfile","profileValues","executable"}, GoneFromGames = {"profile","profileValues","monitor","lastProfile"};

    static Preferences Sample(string root) {
        var p = new Preferences { language = "fr", recent = 12, days = 30, theme = "dark", console = "series-s", channel = "preview", sort = "time", prepRate = 4.5, warmMode = "gentle",
            prepLevel = "essential", updateChecks = false, onboarded = true, agentGames = 3, stayOpenWhilePlaying = true, streamBudget = 4500, streamPicked = true,
            cache = Path.Combine(root,"store","cache"), data = Path.Combine(root,"store","data") };
        p.library.Add(new GameEntry { path = Path.Combine(root,"one","title.exe"), title = "One", added = 5, lastPlayed = 7, playSeconds = 600, shaders = "ready", pipelines = 4210, prepared = 4210, console = "series-s", fullLeft = 12, fullChecked = true });
        p.library.Add(new GameEntry { path = Path.Combine(root,"two","title.exe"), title = "Two", shaders = "needed", prepPaused = true, preload = false });
        return p;
    }
    static Dictionary<string,object> Doc(string text) { return Files.Json.Deserialize<Dictionary<string,object>>(text); }
    static string ByName(object value) {
        var names = value as Dictionary<string,object>; var list = value as System.Collections.ArrayList;
        if (names != null) return "{" + String.Join(",",names.OrderBy(p => p.Key,StringComparer.Ordinal).Select(p => p.Key + ":" + ByName(p.Value))) + "}";
        return list != null ? "[" + String.Join(",",list.Cast<object>().Select(ByName)) + "]" : Files.Json.Serialize(value);
    }
    static string Text(Preferences p) { return ByName(Doc(Files.Json.Serialize(p))); }
    static IEnumerable<Dictionary<string,object>> Games(Dictionary<string,object> doc) { return ((System.Collections.ArrayList)doc["library"]).Cast<Dictionary<string,object>>(); }

    internal static void Run(string root) {
        string clean = Files.Json.Serialize(Sample(root));
        Need(!Gone.Any(Doc(clean).ContainsKey) && !Games(Doc(clean)).Any(g => GoneFromGames.Any(g.ContainsKey)),"a removed setting is still written");
        var usual = new object[]{ "minimize","own",3.5,true,true,new Dictionary<string,object> { {"COROQ_WIDE_THREADS",6} },Path.Combine(root,"one","title.exe") };
        var odd = new object[]{ "later",17,"fast","yes",new object[]{ 1 },"none",new object[]{ 3 } };
        var games = new object[]{ "custom",new Dictionary<string,object> { {"COROQ_CARD_BUFFERS_MB",512} },true,"automatic" };
        var oddGames = new object[]{ "neon",new object[]{ 1,2 },"maybe",42 };
        int n = 0;
        foreach (int schema in new[]{ 2,1 }) foreach (bool strange in new[]{ false,true }) {
            string at = "schema " + schema + (strange ? ", odd values" : ""), home = Directory.CreateDirectory(Path.Combine(root,"home-" + ++n)).FullName, file = Path.Combine(home,"settings");
            var old = Doc(clean);
            old["schema_version"] = schema;
            for (int i = 0; i < Gone.Length; i++) old[Gone[i]] = strange ? odd[i] : usual[i];
            foreach (var g in Games(old)) for (int i = 0; i < GoneFromGames.Length; i++) g[GoneFromGames[i]] = strange ? oddGames[i] : games[i];
            File.WriteAllText(file,Files.Json.Serialize(old));
            string aside;
            var read = Preferences.LoadOrRecover(home,out aside);
            Need(aside == null,at + ": set aside as unreadable");
            var want = Sample(root);
            if (schema == 1) { want.recent = 8; want.days = 14; }
            want.Validate(home); read.agentChosen = want.agentChosen;
            Need(Text(read) == Text(want),at + ": something else was lost: " + Text(read) + " instead of " + Text(want));
            read.Write(home);
            var now = Doc(File.ReadAllText(file));
            Need(!Gone.Any(now.ContainsKey) && !Games(now).Any(g => GoneFromGames.Any(g.ContainsKey)),at + ": still in the file");
            Need(Text(Preferences.Load(home)) == Text(read),at + ": read again");
        }
        string install = Directory.CreateDirectory(Path.Combine(root,"title","Content")).FullName, exe = Path.Combine(install,"title.exe");
        File.WriteAllText(Path.Combine(install,GameFolder.Manifest),"<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllBytes(exe,new byte[0]);
        foreach (int schema in new[]{ 1,2 }) foreach (string single in new[]{ exe,Path.Combine(root,"gone","title.exe"),null }) {
            string home = Directory.CreateDirectory(Path.Combine(root,"one-" + ++n)).FullName, file = Path.Combine(home,"settings"), at = "one game, schema " + schema + ", " + (single ?? "none");
            var old = Doc(clean);
            old.Remove("library"); old["schema_version"] = schema; old["executable"] = single;
            File.WriteAllText(file,Files.Json.Serialize(old));
            var read = Preferences.Load(home);
            Need(read.library.Count == (single == exe ? 1 : 0) && (single != exe || Files.Names.Equals(read.library[0].path,exe)),at + ": " + read.library.Count + " in the library");
            Need(schema == 2 || !Doc(File.ReadAllText(file)).ContainsKey("executable"),at + ": still in the file");
            Need(Preferences.Load(home).library.Count == read.library.Count,at + ": read again");
        }
        Need(Library.LastFolder(new List<GameEntry>()) == null,"a folder without a game");
        Need(Library.LastFolder(new[]{ new GameEntry { path = @"C:\A\a.exe", added = 9, lastPlayed = 3 }, new GameEntry { path = @"C:\B\b.exe", added = 2, lastPlayed = 12 }, new GameEntry { path = @"C:\C\c.exe", added = 11 } }) == @"C:\B","the folder of the game used last");
        Console.WriteLine("oldSettings: a settings file of an earlier version keeps its games and every setting that is read, loses the " + (Gone.Length + GoneFromGames.Length) + " that were not, whatever they held; the one game of the first versions goes into the library");
    }
}
}
