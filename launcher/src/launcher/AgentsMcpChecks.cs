// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;

namespace Coroq {
internal static partial class AgentsMcpChecks {
    const string Owner = "fedcba9876543210fedcba9876543210";
    static string suite;
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException(suite + ": " + what); }
    static Cli.Request Req(params string[] words) { string error; var r = Cli.Parse(words,out error); Need(r != null,"parsed: " + String.Join(" ",words) + " (" + error + ")"); return r; }
    static Cli.Request AgentReq(params string[] words) { return Req(words.Concat(new[]{"--json","--origin","agent","--owner",Owner}).ToArray()); }
    static string Refusal(params string[] words) { string error; return Cli.Parse(words,out error) == null ? error : null; }
    static List<string> lines = new List<string>();
    static int Said(Func<int> run) {
        lines.Clear();
        Cli.Sink = lines.Add; Cli.AsJson = true;
        try { return run(); } finally { Cli.Sink = null; Cli.AsJson = false; }
    }
    static int Run(Cli.Request r,string home) {
        return Said(() => {
            int gate = CliGate.Pass(r,home,new string[0]);
            if (gate != Cli.Ok) return gate;
            var route = CliGate.RouteOf(r);
            int code = route == CliGate.Route.Info ? CliInfo.Run(r,home) : CliInfo.Change(r,home);
            Cli.Flush();
            return code;
        });
    }
    static List<Dictionary<string,object>> Docs() {
        return lines.Where(l => l.StartsWith("{",StringComparison.Ordinal)).Select(l => Files.Json.Deserialize<Dictionary<string,object>>(l)).ToList();
    }
    static Dictionary<string,object> Result() { return Docs().LastOrDefault(d => d.Get("event") as string == "result"); }
    static List<Dictionary<string,object>> Events(string kind) { return Docs().Where(d => d.Get("event") as string == kind).ToList(); }

    internal static void Run(string name,string root,string home) {
        suite = name;
        string mcp = Environment.GetEnvironmentVariable("COROQ_MCP");
        try {
            Environment.SetEnvironmentVariable("COROQ_MCP",null);
            AgentPolicy.AvailableProbe = () => true;
            AgentPolicy.LockedProbe = () => false;
            AgentPolicy.NotificationProbe = () => 5;
            AgentPolicy.PowerProbe = () => new AgentPolicy.Power { Battery = false, OnBattery = false };
            AgentPolicy.BusyProbe = () => 0.01;
            CliInfo.EnginesProbe = () => new List<int>();
            switch (name) {
                case "agentsOnByDefault": OnByDefault(root,home); break;
                case "cliFamilies": Families(root,home); break;
                case "cliMoreReads": Reads(root,home); break;
                case "cliMoreChanges": Changes(root,home); break;
                case "cliSettings": EverySetting(root,home); break;
                default: Format(root,home); break;
            }
        } finally {
            Environment.SetEnvironmentVariable("COROQ_MCP",mcp);
            Cli.Sink = null; Cli.AsJson = false; Cli.Format = null; Cli.Quiet = false;
            AgentPolicy.AvailableProbe = null; AgentPolicy.LockedProbe = null; AgentPolicy.NotificationProbe = null; AgentPolicy.PowerProbe = null;
            AgentPolicy.BusyProbe = null; AgentPolicy.ConsentProbe = null; AgentGate.Owner = null; AgentGate.Job = null;
            CliInfo.EnginesProbe = null; CliInfo.HardwareProbe = null; CliExtras.ScreensProbe = null; CliExtras.ChecksProbe = null; CliExtras.OpenProbe = null;
            CliExtras.ModFolders = () => Mods.Folders(); CliExtras.Clock = () => DateTime.UtcNow; CliExtras.SideBySideProbe = null;
            CliExtras.LiveWait = ms => { System.Threading.Thread.Sleep(ms); return ms; };
            CliChanges.StopProbe = null; CliChanges.RunningProbe = null; McpClients.CoroqProbe = null; McpClients.Forget();
        }
        Console.WriteLine(name + ": " + Summary(name));
    }
    static string Summary(string name) {
        switch (name) {
            case "agentsOnByDefault": return "AI agents on for a new install and for an older one that never chose, kept off for a player who turned them off (the switch, the bounds touched or the journal), COROQ_MCP=0 closes them";
            case "cliFamilies": return "every new command classed once (read, change, job; its family), a family turned off refused with permission_off before any question, reads asked when the player wants it, the consent time the player's";
            case "cliMoreReads": return "live, recommend, vram, doctor, crash, logs, saves, mods, shaders, controls, version and open answer headlessly with closed events, paths masked, refusals named";
            case "cliMoreChanges": return "settings set and reset, recommend --apply, saves snapshot and restore, mods, shaders clear, controls import and stop-game ask first, do nothing when refused or changed after the question, and keep a backup";
            case "cliSettings": return "every setting and every value written as the window writes it, read back and shown, whatever the game's menu wrote; the reset, a file in use, a game that runs, the profiles";
            default: return "--format table and csv, --quiet, help per command, the new options refused where they do not belong, the schema and the error codes list the new reasons";
        }
    }

    static GameEntry Library(string root,string home,Preferences prefs) {
        string title = Path.Combine(root,"title-mcp"); Directory.CreateDirectory(title);
        File.WriteAllText(Path.Combine(title,"title.exe"),"a stand-in, not a title");
        var game = new GameEntry { path = Path.Combine(title,"title.exe"), title = "Stand-in", console = "series-x", shaders = "ready", pipelines = 100, prepared = 100, fullChecked = true };
        prefs.library.Add(game);
        prefs.data = Path.Combine(root,"data"); prefs.cache = Path.Combine(root,"cache");
        Directory.CreateDirectory(prefs.data); Directory.CreateDirectory(prefs.cache);
        prefs.Write(home);
        string titleHome = CliInfo.TitleHome(home,game); Directory.CreateDirectory(titleHome);
        GraphicsSettings.Ensure(titleHome,"en");
        return game;
    }
    const long G = 1L << 30;
    static Hardware Pc() {
        return new Hardware { gpus = new[]{ new Gpu { name = "NVIDIA GeForce RTX 4070", vendor = 0x10de, vram = 12 * G, fl12 = true, uma = false, sm66 = true, mesh = true, bindless = true,
            root11 = true, upload_heap = true, dxr = 11, probed = true, driver = "591.44", driver_date = "2026-11-20" } }, physical = 8, logical = 16, ram = 32 * G, available_ram = 20 * G,
            Cpu = "AMD Ryzen 7 7800X3D", Build = "26100" };
    }

    static void OnByDefault(string root,string home) {
        Need(new Preferences().agentOn && AgentPolicy.Of(new Preferences()).Enabled && AgentPolicy.Closed(new Preferences()) == Cli.Ok,"a new install: AI agents on");
        Func<string,Preferences> load = json => {
            string h = Path.Combine(root,"home-" + Guid.NewGuid().ToString("N")); Directory.CreateDirectory(h);
            File.WriteAllText(Path.Combine(h,"settings"),json);
            return Preferences.Load(h);
        };
        string older = "{\"schema_version\":2,\"language\":\"en\",\"recent\":8,\"days\":14,\"agentOn\":false,\"agentGames\":0,\"agentMinutes\":0,\"agentShots\":false}";
        var never = load(older);
        Need(never.agentOn && !never.agentChosen && AgentPolicy.Of(never).Enabled,"an older install that never chose: on");
        var bounded = load(older.Replace("\"agentGames\":0","\"agentGames\":12"));
        Need(!bounded.agentOn && bounded.agentChosen && !AgentPolicy.Of(bounded).Enabled,"an older install whose bounds were set, then turned off: kept off");
        var shots = load(older.Replace("\"agentShots\":false","\"agentShots\":true"));
        Need(!shots.agentOn && !AgentPolicy.Of(shots).Enabled,"captures allowed once, then turned off: kept off");
        string h2 = Path.Combine(root,"home-journal"); Directory.CreateDirectory(Path.Combine(h2,AgentStore.Folder));
        File.WriteAllText(Path.Combine(h2,AgentStore.Folder,AgentStore.AuditFile),"{\"command\":\"list\"}\n");
        File.WriteAllText(Path.Combine(h2,"settings"),older);
        var journal = Preferences.Load(h2);
        Need(!journal.agentOn && journal.agentChosen,"used once (a journal), then turned off: kept off");
        var on = load(older.Replace("\"agentOn\":false","\"agentOn\":true"));
        Need(on.agentOn && on.agentChosen,"turned on: on, a choice");
        var chosen = load(older.Replace("\"agentOn\":false","\"agentOn\":false,\"agentChosen\":true"));
        Need(!chosen.agentOn && !AgentPolicy.Of(chosen).Enabled,"turned off in this version: off");
        var p = new Preferences();
        AgentPolicy.Choose(p,false);
        Need(!p.agentOn && p.agentChosen,"the switch records the choice");
        string h3 = Path.Combine(root,"home-written"); Directory.CreateDirectory(h3);
        p.Write(h3);
        Need(!Preferences.Load(h3).agentOn,"the choice survives a reload");
        var p2 = new Preferences(); p2.agentConsent = 30; p2.agentOff = new List<string>{ "mods","captures","nonsense","mods" };
        string h4 = Path.Combine(root,"home-clean"); Directory.CreateDirectory(h4); p2.Write(h4);
        var back = Preferences.Load(h4);
        Need(back.agentConsent == 0 && back.agentOff.SequenceEqual(new[]{"mods"}),"bounds cleaned: consent 60 to 300 s, known families only (" + String.Join(",",back.agentOff) + ")");
        Environment.SetEnvironmentVariable("COROQ_MCP","0");
        AgentPolicy.AvailableProbe = null;
        Need(!AgentPolicy.Available && AgentPolicy.Closed(new Preferences()) == Cli.Refused && Cli.LastReason == "agent_unavailable","COROQ_MCP=0 closes them, the default included");
        Environment.SetEnvironmentVariable("COROQ_MCP",null);
        var block = AgentPolicy.Json(AgentPolicy.Of(new Preferences()));
        Need(block.ContainsKey("families") && block.ContainsKey("consent_seconds") && block.ContainsKey("ask_reads") && (bool)block["enabled"],"the agent block names the families, the consent time, the reads");
    }

    static void Families(string root,string home) {
        var rows = new[] {
            Tuple.Create(new[]{"live"},CliGate.Access.Read,CliGate.Route.Info,"read"), Tuple.Create(new[]{"recommend","1"},CliGate.Access.Read,CliGate.Route.Info,"read"),
            Tuple.Create(new[]{"recommend","1","--apply"},CliGate.Access.Change,CliGate.Route.Change,"settings"), Tuple.Create(new[]{"vram","1"},CliGate.Access.Read,CliGate.Route.Info,"read"),
            Tuple.Create(new[]{"doctor"},CliGate.Access.Read,CliGate.Route.Info,"read"), Tuple.Create(new[]{"crash","list"},CliGate.Access.Read,CliGate.Route.Info,"read"),
            Tuple.Create(new[]{"crash","show","crash:20261210-180000"},CliGate.Access.Read,CliGate.Route.Info,"read"), Tuple.Create(new[]{"logs","--engine"},CliGate.Access.Read,CliGate.Route.Info,"read"),
            Tuple.Create(new[]{"saves","list","1"},CliGate.Access.Read,CliGate.Route.Info,"read"), Tuple.Create(new[]{"saves","snapshot","1"},CliGate.Access.Change,CliGate.Route.Change,"saves"),
            Tuple.Create(new[]{"saves","restore","1","save:x"},CliGate.Access.Change,CliGate.Route.Change,"saves"), Tuple.Create(new[]{"mods","list"},CliGate.Access.Read,CliGate.Route.Info,"read"),
            Tuple.Create(new[]{"mods","enable","a.dll"},CliGate.Access.Change,CliGate.Route.Change,"mods"), Tuple.Create(new[]{"mods","disable","a.dll"},CliGate.Access.Change,CliGate.Route.Change,"mods"),
            Tuple.Create(new[]{"mods","status"},CliGate.Access.Read,CliGate.Route.Info,"read"), Tuple.Create(new[]{"mods","check",@"C:\a.dll"},CliGate.Access.Read,CliGate.Route.Info,"read"),
            Tuple.Create(new[]{"mods","add",@"C:\a.dll","--dry-run"},CliGate.Access.Read,CliGate.Route.Info,"read"), Tuple.Create(new[]{"mods","add",@"C:\a.dll"},CliGate.Access.Change,CliGate.Route.Change,"mods"),
            Tuple.Create(new[]{"shaders","status"},CliGate.Access.Read,CliGate.Route.Info,"read"), Tuple.Create(new[]{"shaders","clear","1"},CliGate.Access.Change,CliGate.Route.Change,"prep"),
            Tuple.Create(new[]{"controls","export"},CliGate.Access.Read,CliGate.Route.Info,"read"), Tuple.Create(new[]{"controls","import","-"},CliGate.Access.Change,CliGate.Route.Change,"settings"),
            Tuple.Create(new[]{"settings","set","1","upscaler=off"},CliGate.Access.Change,CliGate.Route.Change,"settings"), Tuple.Create(new[]{"settings","reset","1"},CliGate.Access.Change,CliGate.Route.Change,"settings"),
            Tuple.Create(new[]{"settings","apply","1","--profile","x"},CliGate.Access.Change,CliGate.Route.Window,"settings"), Tuple.Create(new[]{"stop-game"},CliGate.Access.Change,CliGate.Route.Change,"game"),
            Tuple.Create(new[]{"launch","1"},CliGate.Access.Job,CliGate.Route.Window,"game"), Tuple.Create(new[]{"prepare","1"},CliGate.Access.Job,CliGate.Route.Window,"prep"),
            Tuple.Create(new[]{"bench","1"},CliGate.Access.Job,CliGate.Route.Window,"bench"), Tuple.Create(new[]{"bench","1","--dry-run"},CliGate.Access.Read,CliGate.Route.Plan,"read"),
            Tuple.Create(new[]{"shots","get","run:20261209-120000","zone1-12h-q1"},CliGate.Access.Captures,CliGate.Route.Info,"captures"),
            Tuple.Create(new[]{"version"},CliGate.Access.Public,CliGate.Route.Info,(string)null), Tuple.Create(new[]{"open","logs"},CliGate.Access.Read,CliGate.Route.Info,"read"),
            Tuple.Create(new[]{"profile","save","x","--set","upscaler=off"},CliGate.Access.Change,CliGate.Route.Profile,"settings") };
        foreach (var row in rows) {
            var r = Req(row.Item1);
            Need(CliGate.Of(r) == row.Item2 && CliGate.RouteOf(r) == row.Item3 && CliGate.FamilyOf(r) == row.Item4,
                String.Join(" ",row.Item1) + ": " + CliGate.Of(r) + "/" + CliGate.RouteOf(r) + "/" + CliGate.FamilyOf(r));
            Need(Cli.ReadOnly(r) == (row.Item3 == CliGate.Route.Info),String.Join(" ",row.Item1) + ": a read runs as a read, a change never");
        }
        var prefs = new Preferences { onboarded = true, language = "en" };
        var game = Library(root,home,prefs);
        AgentPolicy.Ask asked = null;
        string answer = "granted";
        AgentPolicy.ConsentProbe = ask => { asked = ask; return answer; };
        foreach (string family in AgentPolicy.Families.Where(f => f != "captures")) {
            prefs.agentOff = new List<string>{ family }; prefs.Write(home);
            foreach (var row in rows.Where(x => x.Item4 == family && x.Item1[0] != "open")) {
                asked = null;
                var r = AgentReq(row.Item1);
                int code = Said(() => CliGate.Pass(r,home,new string[0]));
                Need(code == Cli.Refused && Cli.LastReason == "permission_off" && asked == null,String.Join(" ",row.Item1) + " with " + family + " off: refused before any question (" + code + " " + Cli.LastReason + ")");
                Need(Docs().Any(d => d.Get("error_code") as string == "refused.permission-off"),String.Join(" ",row.Item1) + ": error code refused.permission-off");
                if (family == "read") continue;
                var mine = Req(row.Item1);
                Need(CliGate.FamilyOf(mine) == family,"the player's own command line keeps " + family);
            }
        }
        prefs.agentOff = null; prefs.Write(home);
        Need(Run(Req("live","--json"),home) == Cli.NoGame && Cli.LastReason == "game_not_running","the player's live without a game: game_not_running");
        prefs.agentAskReads = true; prefs.agentConsent = 200; prefs.Write(home);
        answer = "refused"; asked = null;
        Need(Run(AgentReq("list"),home) == Cli.Consent && asked != null && asked.Kind == "read" && asked.Seconds == 200 && asked.Changes.Contains("list"),"ask every time: a read asks, refused = code 7");
        answer = "timeout";
        Need(Run(AgentReq("list"),home) == Cli.Consent && Cli.LastReason == "consent_timeout" && Docs().Any(d => (d.Get("message") as string ?? "").Contains("200 s")),"the timeout says the player's 200 s");
        answer = "granted"; asked = null;
        Need(Run(AgentReq("list"),home) == Cli.Ok && asked != null && Events("game").Count == 1,"a read allowed: answered");
        asked = null;
        Need(Run(Req("list","--json"),home) == Cli.Ok && asked == null,"the player's own reads never ask");
        prefs.agentAskReads = false; prefs.Write(home);
        asked = null;
        Need(Run(AgentReq("list"),home) == Cli.Ok && asked == null,"reads without asking (the default)");
        Need(Run(AgentReq("open","logs"),home) == Cli.Refused && Cli.LastReason == "not_for_agents","open: the player's only");
        Need(Cli.Reasons.Contains("permission_off") && Cli.Reasons.Contains("game_not_running") && Cli.Reasons.Contains("not_for_agents"),"the closed list of reasons");
        foreach (string code in new[]{"refused.permission-off","missing.game-not-running","refused.not-for-agents","missing.crash","missing.save","missing.mod","missing.client",
            "refused.client-config","refused.print-only","consent.not-confirmed"})
            Need(ErrorCodes.Codes.ContainsKey(code),"the registry lists " + code);
        Need(ErrorCodes.Of(Cli.Refused,"permission_off") == "refused.permission-off" && ErrorCodes.Of(Cli.NoGame,"game_not_running") == "missing.game-not-running","codes of the new reasons");
        prefs.agentConsent = 0; prefs.Write(home);
    }

    static void Reads(string root,string home) {
        var prefs = new Preferences { onboarded = true, language = "en" };
        var game = Library(root,home,prefs);
        CliInfo.HardwareProbe = Pc;
        CliExtras.ScreensProbe = () => new List<Display> { new Display { Width = 2560, Height = 1440, Refresh = 144, Primary = true } };
        int pid; using (var self = Process.GetCurrentProcess()) pid = self.Id;
        var now = new DateTime(2026,12,20,12,0,0,DateTimeKind.Utc);
        CliExtras.Clock = () => now;
        long ms = (long)(now - new DateTime(1970,1,1,0,0,0,DateTimeKind.Utc)).TotalMilliseconds;
        Directory.CreateDirectory(Path.GetDirectoryName(CliExtras.LiveFile(home)));
        File.WriteAllText(CliExtras.LiveFile(home),"{\"format\":\"coroq-live\",\"version\":1,\"at_ms\":" + (ms - 400) + ",\"pid\":" + pid + ",\"fps\":59.94,\"displayed_fps\":119.88,"
            + "\"rendered_fps\":59.94,\"frame_ms\":16.68,\"low1_fps\":51.2,\"limited_by\":\"gpu\",\"vram_used_mb\":7012,\"vram_budget_mb\":10240,\"shaders\":{\"state\":\"compiling\",\"pending\":12},"
            + "\"upscaler\":{\"name\":\"dlss\",\"mode\":\"quality\",\"exe\":\"C:\\\\Users\\\\x\\\\a.exe\"},\"console\":\"series-x\",\"secret\":\"no\"}");
        Need(Run(AgentReq("live"),home) == Cli.NoGame && Cli.LastReason == "game_not_running","a live file without its engine: no game");
        CliInfo.EnginesProbe = () => new List<int>{ pid };
        Need(Run(AgentReq("live"),home) == Cli.Ok,"live: read");
        var live = Events("live").Single();
        Need((bool)live["running"] && Convert.ToDouble(live["fps"]) > 59 && live["limited_by"] as string == "gpu" && !live.ContainsKey("secret") && live.ContainsKey("age_ms")
            && !Files.Json.Serialize(live).Contains("a.exe") && live.Keys.All(k => CliExtras.LiveOut.Contains(k)),"live: the engine's figures, known keys only, paths dropped");
        now = now.AddSeconds(30);
        Need(Run(AgentReq("live"),home) == Cli.NoGame,"a stale live file: no game");
        now = now.AddSeconds(-30);
        int waits = 0;
        CliExtras.LiveWait = x => { waits++; return x; };
        Need(Run(Req("live","--watch","--count","3","--json"),home) == Cli.Ok && Events("live").Count == 3 && waits == 2,"live --watch --count 3");
        CliInfo.EnginesProbe = () => new List<int>();

        Need(Run(AgentReq("recommend","1"),home) == Cli.Ok,"recommend: read");
        var changes = Events("change");
        Need(changes.All(c => c.ContainsKey("key") && c.ContainsKey("from") && c.ContainsKey("to") && c.ContainsKey("reason") && c.ContainsKey("why")),"recommend: each change with its reason");
        Need(Result()["command"] as string == "recommend" && !(bool)Result()["applied"],"recommend writes nothing");
        CliInfo.HardwareProbe = () => null;
        Need(Run(AgentReq("recommend","1"),home) == Cli.Refused,"recommend without the PC read: refused");
        CliInfo.HardwareProbe = Pc;
        Need(Run(AgentReq("recommend","9"),home) == Cli.NoGame,"recommend: no such game");

        Need(Run(AgentReq("vram","1","--set","upscaler=dlss"),home) == Cli.Ok,"vram: read");
        var vram = Result();
        Need(vram.ContainsKey("estimate_mb") && vram.ContainsKey("budget_mb") && Convert.ToInt32(vram["card_mb"]) == 12288 && vram.ContainsKey("fits") && vram.ContainsKey("headroom_mb"),"vram: the fit");
        Need(Run(AgentReq("vram","1","--set","upscaler=bogus"),home) == Cli.Refused && Cli.LastReason == "value_not_offered","vram: a value not offered");

        CliExtras.SideBySideProbe = what => what == "common-controls";
        CliExtras.ChecksProbe = () => new List<HardwareCheck> { new HardwareCheck { Key = "rebar", Label = "Resizable BAR", Value = "off", State = CheckState.Warn, Advice = "Turn it on in the firmware." },
            new HardwareCheck { Key = "driver", Label = "Driver", Value = "591.44", State = CheckState.Ok }, CliExtras.CommonControls() };
        Need(Run(AgentReq("doctor"),home) == Cli.Ok && Events("check").Count == 3 && Convert.ToInt32(Result()["warn"]) == 1 && Convert.ToInt32(Result()["ok"]) == 2
            && Events("check").First()["fix"] as string == "Turn it on in the firmware.","doctor: checks, counts and fixes");
        CliExtras.SideBySideProbe = what => false;
        Need(CliExtras.CommonControls().State == CheckState.Warn && CliExtras.CommonControls().Advice != null,"Common Controls missing: a fix");

        File.WriteAllText(Path.Combine(home,"crash-20261210-180000.txt"),"cause: gpu\ncode: 0xC0000005\nsummary: the card stopped\nengine: test\ntime: 2026-12-10T18:00:00Z\n\nexception: 0xC0000005 at nvwgf2umx.dll+0x1234\n"
            + "path: " + home + "\\games\\x\n");
        Need(Run(AgentReq("crash","list"),home) == Cli.Ok && Events("crash").Count == 1 && Events("crash")[0]["id"] as string == "crash:20261210-180000"
            && Events("crash")[0]["cause"] as string == "gpu" && Events("crash")[0]["module"] as string == "nvwgf2umx.dll" && Events("crash")[0]["rule"] as string == "frame-generation","crash list");
        Need(Run(AgentReq("crash","show","crash:20261210-180000"),home) == Cli.Ok && ((ArrayList)Result()["report"]).Cast<string>().Any(l => l.Contains("%COROQ%"))
            && Result()["exit"] as string == "0xC0000005" && Convert.ToInt32(Result()["offset"]) == 0x1234 && ((ArrayList)Result()["steps"]).Count == 2
            && !Files.Json.Serialize(Result()).Contains(home.Replace("\\","\\\\")),"crash show: the report, the Coroq folder masked");
        Need(Run(AgentReq("crash","show","crash:20991231-000000"),home) == Cli.NoGame && Cli.LastReason == "not_found","crash show: not found");
        Need(Run(AgentReq("crash","show","crash:..x"),home) == Cli.Usage,"crash show: a bad id");

        File.WriteAllLines(Path.Combine(home,"launcher.log"),Enumerable.Range(1,50).Select(i => "line " + i + " at " + home + "\\x").ToArray());
        Need(Run(AgentReq("logs","--tail","5"),home) == Cli.Ok && ((ArrayList)Result()["lines"]).Count == 5 && (bool)Result()["truncated"]
            && ((ArrayList)Result()["lines"]).Cast<string>().All(l => l.Contains("%COROQ%")),"logs: the tail, masked");
        Need(Run(AgentReq("logs","--engine"),home) == Cli.Ok && ((ArrayList)Result()["lines"]).Count == 0,"logs --engine: none yet");

        Need(Files.Names.Equals(prefs.ActiveData,Path.Combine(root,"data")),"the test's data folder (" + prefs.ActiveData + ")");
        File.WriteAllText(Path.Combine(prefs.ActiveData,"slot.bin"),"save");
        string history = CliExtras.History(home,prefs);
        Archives.Write(prefs.ActiveData,history,"unknown","manual",null);
        Need(Run(AgentReq("saves","list","1"),home) == Cli.Ok && Events("save").Count == 1 && (Events("save")[0]["id"] as string).StartsWith("save:",StringComparison.Ordinal),"saves list");

        string mods = Path.Combine(root,"mods"); Directory.CreateDirectory(mods);
        File.WriteAllText(Path.Combine(mods,"demo.dll"),"MZ");
        CliExtras.ModFolders = () => new[]{ mods };
        Need(Run(AgentReq("mods","list"),home) == Cli.Ok && Events("mod").Count == 1 && !(bool)Events("mod")[0]["enabled"],"mods list");
        ModReads(root,home);

        Need(Run(AgentReq("shaders","status"),home) == Cli.Ok && Events("shaders").Count == 1 && Events("shaders")[0]["shaders"] as string == "ready","shaders status");
        Need(Run(AgentReq("shaders","status","7"),home) == Cli.NoGame,"shaders status: no such game");

        File.WriteAllText(OverlayKey.PathIn(home),"[keys]\nJump = \"Space\"\n[overlay]\nkey = \"F10\"\n");
        Need(Run(AgentReq("controls","export"),home) == Cli.Ok,"controls export");
        var bindings = Result()["bindings"] as Dictionary<string,object>;
        Need(bindings != null && bindings.ContainsKey("keys") && !bindings.ContainsKey("overlay") && (bindings["keys"] as Dictionary<string,object>)["Jump"] as string == "Space","controls: the shared sections only");

        Need(Run(AgentReq("version"),home) == Cli.Ok && Result()["version"] as string == Product.Version && Result().ContainsKey("channel"),"version");
        string opened = null;
        CliExtras.OpenProbe = folder => { opened = folder; return true; };
        Need(Run(Req("open","logs","--json"),home) == Cli.Ok && opened == home,"open logs: the Coroq folder, through the probe only");
        Need(Run(Req("open","saves","--json"),home) == Cli.Ok && Files.Names.Equals(opened,prefs.ActiveData),"open saves");
    }

    static void Changes(string root,string home) {
        var prefs = new Preferences { onboarded = true, language = "en" };
        var game = Library(root,home,prefs);
        CliInfo.HardwareProbe = Pc;
        CliExtras.ScreensProbe = () => new List<Display> { new Display { Width = 2560, Height = 1440, Refresh = 144, Primary = true } };
        AgentPolicy.Ask asked = null;
        string answer = "refused";
        AgentPolicy.ConsentProbe = ask => { asked = ask; return answer; };
        string file = GraphicsSettings.PathIn(CliInfo.TitleHome(home,game));
        string before = File.ReadAllText(file);
        string backups = CliChanges.BackupsOf(home,game);
        Func<int> kept = () => Directory.Exists(backups) ? Directory.GetFiles(backups,"*.json").Length : 0;

        Need(Run(AgentReq("settings","set","1","upscaler=fsr"),home) == Cli.Consent && asked != null && asked.Kind == "apply" && asked.Changes.Contains("upscaler=fsr")
            && File.ReadAllText(file) == before && kept() == 0,"settings set refused: nothing written, no backup");
        answer = "timeout";
        Need(Run(AgentReq("settings","set","1","upscaler=fsr"),home) == Cli.Consent && Cli.LastReason == "consent_timeout","timeout: consent_timeout");
        answer = "granted";
        Need(Run(AgentReq("settings","set","1","upscaler=fsr"),home) == Cli.Ok && GraphicsSettings.LoadFile(file).Upscaler == "fsr" && kept() == 1
            && Result()["backup"] != null && Result()["mode"] as string == "set","settings set: written after a backup");
        Need(Run(AgentReq("settings","set","1","upscaler=nonsense"),home) == Cli.Refused && Cli.LastReason == "value_not_offered" && kept() == 1,"a value not offered: refused before the question");
        Need(Refusal("settings","set","1","COROQ_TRACY=1") != null,"an engine variable's name: not a setting's");
        Need(Run(AgentReq("settings","set","1","coroq_tracy=1"),home) != Cli.Ok && kept() == 1,"an engine variable: refused");
        var r = AgentReq("settings","set","1","upscaler=off");
        Need(Said(() => CliGate.Pass(r,home,new string[0])) == Cli.Ok,"allowed");
        var gs = GraphicsSettings.LoadFile(file); GameMenu.Choose(gs,GameMenu.Find("reflex"),"boost"); gs.Save(CliInfo.TitleHome(home,game),"launcher");
        Need(Said(() => CliInfo.Change(r,home)) == Cli.Consent && GraphicsSettings.LoadFile(file).Upscaler == "fsr","the file changed after the question: nothing done");
        Need(Run(Req("settings","set","1","upscaler=off","--json"),home) == Cli.Ok && asked.Kind == "apply-cli","the player's command line asks too, as a command");
        Need(kept() == 2 && Directory.GetFiles(backups,"*.json").All(f => AgentStore.IsBackup(Path.GetFileNameWithoutExtension(f))),"the backups are settings restore's");

        CliInfo.EnginesProbe = () => new List<int>{ 4242 };
        asked = null;
        Need(Run(AgentReq("settings","set","1","upscaler=off"),home) == Cli.Busy && Cli.LastReason == "engine_running" && asked == null,"a game runs: refused before the question");
        CliInfo.EnginesProbe = () => new List<int>();

        asked = null;
        Need(Run(AgentReq("settings","reset","1"),home) == Cli.Ok && asked != null && asked.DetailKey == "agentConsentRestDefault" && Result()["mode"] as string == "reset","settings reset: asked, written");
        asked = null;
        int code = Run(AgentReq("recommend","1","--apply"),home);
        Need(code == Cli.Ok && Result()["command"] as string == "recommend","recommend --apply: " + code);

        Need(Files.Names.Equals(prefs.ActiveData,Path.Combine(root,"data")),"the test's data folder");
        File.WriteAllText(Path.Combine(prefs.ActiveData,"slot.bin"),"first");
        answer = "refused";
        string history = CliExtras.History(home,prefs);
        Need(Run(AgentReq("saves","snapshot","1"),home) == Cli.Consent && Archives.History(history).Count == 0,"snapshot refused: none");
        answer = "granted";
        Need(Run(AgentReq("saves","snapshot","1"),home) == Cli.Ok && Archives.History(history).Count == 1,"snapshot");
        string id = Result()["id"] as string;
        File.WriteAllText(Path.Combine(prefs.ActiveData,"slot.bin"),"second");
        Need(Run(AgentReq("saves","restore","1","save:nope"),home) == Cli.NoGame,"restore: an unknown snapshot");
        Need(Run(AgentReq("saves","restore","1",id),home) == Cli.Ok && File.ReadAllText(Path.Combine(prefs.ActiveData,"slot.bin")) == "first"
            && Result()["backup"] != null && Archives.History(history).Any(s => s.Info.reason == "beforeRestore"),"restore: the saves back, the replaced ones kept first");

        string mods = Path.Combine(root,"mods"); Directory.CreateDirectory(mods);
        File.WriteAllBytes(Path.Combine(mods,"demo.dll"),ModFilesChecks.Mod);
        CliExtras.ModFolders = () => new[]{ mods };
        AgentStore.SayHolder(home,"window","idle",null,"library");
        Need(Run(AgentReq("mods","enable","demo.dll"),home) == Cli.Busy && Cli.LastReason == "window_busy","mods with the window open: window_busy");
        AgentStore.ForgetHolder(home);
        answer = "granted"; asked = null;
        Need(Run(AgentReq("mods","enable","demo.dll"),home) == Cli.Ok && asked.Kind == "mod-on" && Preferences.Load(home).mods.Contains("demo.dll"),"mods enable");
        asked = null;
        Need(Run(AgentReq("mods","enable","demo.dll"),home) == Cli.Ok && asked == null,"already on: nothing asked");
        Need(Run(AgentReq("mods","disable","demo.dll"),home) == Cli.Ok && !Preferences.Load(home).mods.Contains("demo.dll"),"mods disable");
        Need(Run(AgentReq("mods","enable","ghost.dll"),home) == Cli.NoGame,"mods enable: no such file");
        File.WriteAllBytes(Path.Combine(mods,"walk.asi"),ModFilesChecks.Mod); File.WriteAllBytes(Path.Combine(mods,"script.asi"),ModFilesChecks.Plugin("shvi_plugin_load"));
        Need(Run(AgentReq("mods","enable","walk.asi"),home) == Cli.Ok && Preferences.Load(home).mods.Contains("walk.asi") && Run(AgentReq("mods","disable","walk.asi"),home) == Cli.Ok,"mods enable: an .asi");
        asked = null;
        Need(Run(AgentReq("mods","enable","script.asi"),home) == Cli.Refused && asked == null && !Preferences.Load(home).mods.Contains("script.asi"),"mods enable: an .asi its own loader has to start");
        ModChanges(root,home);

        Need(Files.Names.Equals(prefs.ActiveCache,Path.Combine(root,"cache")),"the test's cache folder");
        string cache = Engine.CacheFor(prefs.ActiveCache,"series-x"); Directory.CreateDirectory(cache);
        File.WriteAllText(Path.Combine(cache,"x.bin"),"pipelines");
        Need(Run(AgentReq("shaders","clear","1"),home) == Cli.Ok && asked.Kind == "shaders-clear" && !Directory.Exists(cache)
            && Preferences.Load(home).library[0].shaders == "never","shaders clear: the console's cache cleared, the game to prepare again");

        File.WriteAllText(OverlayKey.PathIn(home),"[keys]\nJump = \"Space\"\n[overlay]\nkey = \"F10\"\n");
        var import = AgentReq("controls","import","-");
        import.Input = "{\"bindings\":{\"keys\":{\"Jump\":\"Enter\"}}}";
        Need(Run(import,home) == Cli.Ok && asked.Kind == "controls" && File.ReadAllText(OverlayKey.PathIn(home)).Contains("Enter") && File.ReadAllText(OverlayKey.PathIn(home)).Contains("F10")
            && Directory.Exists(Path.Combine(AgentStore.Sub(home,AgentStore.Backups),"controls")),"controls import: the keys changed, the rest kept, a backup");
        var bad = AgentReq("controls","import","-");
        bad.Input = "{\"bindings\":{\"overlay\":{\"key\":\"F1\"}}}";
        Need(Run(bad,home) == Cli.Refused,"controls import: a section that is not the keys refused");

        Need(Run(AgentReq("stop-game"),home) == Cli.NoGame && Cli.LastReason == "game_not_running","stop-game without a game");
        CliInfo.EnginesProbe = () => new List<int>{ 4242 };
        bool stopAsked = false;
        CliChanges.StopProbe = (h,wait) => { stopAsked = true; CliInfo.EnginesProbe = () => new List<int>(); return true; };
        answer = "refused";
        Need(Run(AgentReq("stop-game"),home) == Cli.Consent && !stopAsked,"stop-game refused: the game runs on");
        AgentPolicy.NotificationProbe = () => 3;
        asked = null;
        Need(Run(AgentReq("stop-game"),home) == Cli.Busy && Cli.LastReason == "player_busy_fullscreen" && asked == null,"stop-game while the player is in full screen: refused before the question");
        AgentPolicy.NotificationProbe = () => 5;
        answer = "granted";
        Need(Run(AgentReq("stop-game"),home) == Cli.Ok && stopAsked && Result()["status"] as string == "stopped","stop-game");
        string audit = File.ReadAllText(Path.Combine(AgentStore.Agent(home),AgentStore.AuditFile));
        Need(audit.Contains("\"stop-game\"") && audit.Contains("\"mods enable\"") && audit.Contains("\"saves restore\""),"every change in the journal");
    }

    static void Format(string root,string home) {
        var prefs = new Preferences { onboarded = true, language = "en" };
        Library(root,home,prefs);
        var collected = new List<string>();
        Cli.Sink = collected.Add;
        try {
            Cli.Format = "csv";
            Cli.Say("game",new Dictionary<string,object> { {"number",1}, {"title","A, \"B\""} },"x");
            Cli.Say("game",new Dictionary<string,object> { {"number",2}, {"title","C"}, {"extra",true} },"y");
            Cli.Say("result",new Dictionary<string,object> { {"games",2} },"2 game(s).");
            Need(collected.Count == 3 && collected[0] == "number,title,extra" && collected[1] == "1,\"A, \"\"B\"\"\"," && collected[2] == "2,C,true","csv: " + String.Join(" | ",collected));
            collected.Clear();
            Cli.Format = "table";
            Cli.Say("game",new Dictionary<string,object> { {"number",1}, {"title","Alpha"} },"x");
            Cli.Say("result",new Dictionary<string,object> { {"games",1} },"1 game(s).");
            Need(collected.Count == 4 && collected[0].StartsWith("number",StringComparison.Ordinal) && collected[1].StartsWith("------",StringComparison.Ordinal) && collected[3] == "1 game(s).",
                "table: " + String.Join(" | ",collected));
            collected.Clear();
            Cli.Format = null; Cli.Quiet = true;
            Cli.Say("progress",new Dictionary<string,object>(),"p");
            Cli.Say("warning",new Dictionary<string,object>(),"w");
            Cli.Say("result",new Dictionary<string,object>(),"done");
            Need(collected.Count == 1 && collected[0] == "done","quiet text: the result only");
            collected.Clear(); Cli.AsJson = true;
            Cli.Say("progress",new Dictionary<string,object>(),"p");
            Cli.Say("warning",new Dictionary<string,object>(),"w");
            Need(collected.Count == 1 && collected[0].Contains("warning"),"quiet JSON: no progress");
        } finally { Cli.Sink = null; Cli.Format = null; Cli.Quiet = false; Cli.AsJson = false; }
        Need(Req("list","--format","json").Json && Req("list","--format","table").Format == "table" && Req("list","-q").Quiet,"--format and --quiet parsed");
        foreach (var words in new[]{ new[]{"bench","1","--format","csv"}, new[]{"list","--format","xml"}, new[]{"list","--watch"}, new[]{"live","--count","2"}, new[]{"list","--tail","3"},
            new[]{"list","--apply"}, new[]{"logs","--engine","--launcher"}, new[]{"crash","show"}, new[]{"saves","restore","1"}, new[]{"mods","enable"}, new[]{"controls","import","x.json"},
            new[]{"open","nowhere"}, new[]{"settings","set","1"}, new[]{"settings","set","1","upscaler"}, new[]{"help","nonsense"}, new[]{"list","--json","--format","csv"},
            new[]{"mods","add"}, new[]{"mods","check"}, new[]{"mods","status","1"}, new[]{"mods","enable","a.dll","--dry-run"}, new[]{"mods","check",@"C:\a.dll","--replace"}, new[]{"list","--replace"},
            new[]{"vram"}, new[]{"recommend"}, new[]{"shaders","clear"}, new[]{"stop-game","1"} })
            Need(Refusal(words) != null,"refused: " + String.Join(" ",words));
        foreach (var words in new[]{ new[]{"live","--watch","--count","2","--interval","5"}, new[]{"logs","--engine","--tail","20"}, new[]{"crash","list","--limit","5"},
            new[]{"saves","restore","1","save:x"}, new[]{"settings","set","1","upscaler=dlss","upscaler_mode=quality"}, new[]{"vram","1","--set","upscaler=dlss"},
            new[]{"mods","add",@"C:\a b\a.dll","--dry-run","--replace"}, new[]{"mods","check","%USERPROFILE%\\a.asi"}, new[]{"help","mods"}, new[]{"help","bench"}, new[]{"open","captures"}, new[]{"launch","1","--origin","agent","--owner",Owner,"--job","job:20261220-120000-00aa"} })
            Need(Refusal(words) == null,"taken: " + String.Join(" ",words) + " (" + Refusal(words) + ")");
        var set = Req("settings","set","1","upscaler=dlss","upscaler_mode=quality");
        Need(set.Game == "1" && set.Sets.Count == 2 && set.Words.Count == 1,"settings set: the pairs");
        foreach (string lang in new[]{"en","fr"}) {
            string bench = Cli.Help(lang,"bench"), all = Cli.Help(lang);
            Need(bench.Contains("coroq-cli bench") && !bench.Contains("coroq-cli list ") && all.Contains("coroq-cli doctor") && all.Contains("coroq-cli live") && all.Contains("coroq-cli saves"),lang + ": help per command");
        }
        var schema = CliInfo.SchemaDoc();
        var events = (Dictionary<string,object>)schema["events"];
        Need(events.ContainsKey("live") && events.ContainsKey("doctor.check") && events.ContainsKey("crash") && ((List<string>)schema["commands"]).Contains("doctor")
            && ((List<string>)schema["reasons"]).Contains("permission_off"),"the schema lists the new events and reasons");
        McpClients.CoroqProbe = args => args.Contains("--clients")
            ? Tuple.Create(0,"{\"event\":\"client\",\"id\":\"cursor\",\"name\":\"Cursor\",\"mode\":\"install\",\"file\":\"%USERPROFILE%\\\\.cursor\\\\mcp.json\",\"found\":true,\"installed\":false}\n"
                + "{\"event\":\"client\",\"id\":\"opencode\",\"name\":\"OpenCode\",\"mode\":\"install\",\"file\":\"%USERPROFILE%\\\\.config\\\\opencode\\\\opencode.json\",\"found\":true,\"installed\":false}\n"
                + "{\"event\":\"client\",\"id\":\"zed\",\"name\":\"Zed\",\"mode\":\"print\",\"file\":null,\"found\":false,\"installed\":false}\n{\"event\":\"result\",\"clients\":3}\n","")
            : args.Contains("--install") ? Tuple.Create(6,"","{\"event\":\"error\",\"message\":\"not plain JSON\",\"error_code\":\"refused.client-config\"}")
            : Tuple.Create(0,"{\"mcpServers\":{}}\n","");
        var clients = McpClients.Read();
        Need(clients.Count == 3 && clients[0].Id == "cursor" && clients[0].Found && !clients[0].Installed && clients[1].Id == "opencode" && clients[1].Mode == "install" && clients[1].Found && !clients[1].Installed && clients[1].File.EndsWith("opencode.json",StringComparison.Ordinal) && clients[2].Mode == "print","the clients read from coroq-cli.exe, including opencode");
        Need(McpClients.Change("cursor",true) == "not plain JSON" && McpClients.PrintConfig("zed") == "{\"mcpServers\":{}}","install failures and printed configurations");
        var watch = System.Diagnostics.Stopwatch.StartNew();
        var hung = McpClients.Answer(Path.Combine(Environment.SystemDirectory,"ping.exe"),"-n 30 127.0.0.1",400);
        Need(hung.Item1 == -1 && hung.Item3.Length > 0 && watch.Elapsed < TimeSpan.FromSeconds(10),"a program that does not end, left at its limit: " + hung.Item1 + " after " + watch.ElapsedMilliseconds + " ms");
        Shell.CopyConfigChecks(home);
    }
}
}
