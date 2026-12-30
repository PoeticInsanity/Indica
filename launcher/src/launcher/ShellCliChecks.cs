// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Threading;

namespace Coroq {
internal sealed partial class Shell {
    internal static void CliChecks(string root,string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("cliCommands: " + what); };
        string error;
        var r = Cli.Parse(new[]{ "prepare", "2", "--level", "complete", "--console", "series-s", "--json" },out error);
        need(r != null && r.Command == "prepare" && r.Game == "2" && r.Level == "complete" && r.Console == "series-s" && r.Json,"prepare's arguments");
        need(Cli.Parse(new[]{ "launch", "My Game", "--console", "series-x" },out error).Game == "My Game","launch's arguments");
        need(Cli.Parse(new[]{ "prepare" },out error) == null && error.Contains("which game"),"a game needed");
        need(Cli.Parse(new[]{ "prepare", "1", "--level", "all" },out error) == null && Cli.Parse(new[]{ "launch", "1", "--console", "ps5" },out error) == null
            && Cli.Parse(new[]{ "dance" },out error) == null && Cli.Parse(new[]{ "list", "1" },out error) == null && Cli.Parse(new[]{ "launch", "1", "--level", "complete" },out error) == null,
            "wrong arguments refused");
        need(Cli.Parse(new string[0],out error).Command == "help" && Cli.Parse(new[]{ "prepare", "--help" },out error).Help,"help");
        need(Cli.Help("en").Contains("Exit codes") && Cli.Help("fr").Contains("Codes de retour") && Cli.Help("fr").Contains("prepare <jeu>"),"the help in English and French");
        need(Cli.Ok == 0 && Cli.Failed == 1 && Cli.Usage == 2 && Cli.NoGame == 3 && Cli.Busy == 4 && Cli.Interrupted == 5 && Cli.Refused == 6,"the exit codes");
        r = Cli.Parse(new[]{ "warmup", "1", "--json" },out error);
        need(r != null && r.Command == "warmup" && r.Level == "complete" && Cli.Parse(new[]{ "warmup", "1", "--level", "essential" },out error) == null,"warmup is the complete preparation");
        r = Cli.Parse(new[]{ "bench", "1", "--zones", "3,1,3", "--warm", "--profile", "4K RT" },out error);
        need(r != null && r.Zones.SequenceEqual(new[]{1,3}) && r.Warm && r.Profile == "4K RT" && r.Sweep == null,"bench's arguments");
        need(Cli.Parse(new[]{ "bench", "1", "--zones", "all" },out error).Zones == null,"--zones all");
        r = Cli.Parse(new[]{ "bench", "1", "--sweep", "upscaler_mode", "--values", "ultra performance,dlaa", "--reference-runs", "3" },out error);
        need(r != null && r.Sweep == "upscaler_mode" && r.Values.SequenceEqual(new[]{"ultra performance","dlaa"}) && r.ReferenceRuns == 3
            && Cli.Parse(new[]{ "bench", "1", "--sweep", "reflex", "--reference-runs", "1" },out error).ReferenceRuns == 1,"a sweep's arguments");
        need(Cli.Parse(new[]{ "bench", "1", "--sweep", "nonsense" },out error) == null && error.Contains("settings")
            && Cli.Parse(new[]{ "bench", "1", "--sweep", "reflex", "--values", "maybe" },out error) == null && error.Contains("not a value")
            && Cli.Parse(new[]{ "bench", "1", "--values", "on" },out error) == null && Cli.Parse(new[]{ "bench", "1", "--sweep", "reflex", "--reference-runs", "0" },out error) == null
            && Cli.Parse(new[]{ "bench", "1", "--sweep", "reflex", "--warm" },out error) == null && Cli.Parse(new[]{ "bench", "1", "--zones", "0" },out error) == null
            && Cli.Parse(new[]{ "bench", "1", "--zones", "17" },out error) == null && Cli.Parse(new[]{ "prepare", "1", "--profile", "x" },out error) == null
            && Cli.Parse(new[]{ "launch", "1", "--zones", "1" },out error) == null && Cli.Parse(new[]{ "launch", "1", "--zones", "all" },out error) == null && Cli.Parse(new[]{ "settings", "1" },out error) == null
            && Cli.Parse(new[]{ "bench" },out error) == null,"phase 2's wrong arguments refused");
        need(new[]{"warmup","bench <game> --sweep","settings","--profile","--reference-runs"}.All(w => Cli.Help("en").Contains(w))
            && new[]{"warmup","bench <jeu> --sweep","settings","--profile","sans effet mesurable"}.All(w => Cli.Help("fr").Contains(w)),"phase 2 in both helps");
        UiContext();
        string title = Path.Combine(root,"title-cli"); Directory.CreateDirectory(title);
        File.WriteAllText(Path.Combine(title,"MicrosoftGame.config"),"<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(Path.Combine(title,"title.exe"),"a stand-in, not a title");
        var engines = new List<int>();
        EnginePidsProbe = () => engines;
        var lines = new List<string>();
        try {
            var p = new Preferences { onboarded = true, language = "en" };
            var shell = new Shell(home,p,false);
            shell.hardware = Hardware.Sample();
            var g = shell.AddGame(Path.Combine(title,"title.exe"));
            need(shell.CliGame("1") == g && shell.CliGame(g.Title) == g && shell.CliGame(Path.Combine(title,"title.exe")) == g && shell.CliGame("2") == null
                && shell.CliGame("nothing") == null,"a game by number, title and path");
            need(!shell.CliBusy(),"nothing runs: not busy");
            engines.Add(4242);
            need(shell.CliBusy(),"an engine runs: busy");
            engines.Clear();
            string said = "unset";
            shell.CliWarmEnded = (x,failure) => said = failure;
            var end = shell.CliWarmEnded; shell.CliWarmEnded = null; end(g,null);
            need(said == null,"a run's end reaches the command");
            Cli.Sink = lines.Add; Cli.AsJson = true;
            Presets.Save(home,"4K RT",new Dictionary<string,object> { {"upscaler","dlss"}, {"dlss_mode","performance"} },DateTime.UtcNow);
            int code;
            need(shell.CliProfile("4k rt",out code) != null && code == Cli.Ok,"a profile by its name");
            string file = Path.Combine(root,"shared-preset.json");
            File.WriteAllText(file,Presets.Export(new Presets.Preset { Name = "Shared", Settings = new Dictionary<string,object> { {"reflex","boost"} } }));
            need(shell.CliProfile(file,out code) == null && code == Cli.Usage,"a preset file never read where it lies: not found");
            need(Cli.Parse(new[]{ "bench", "1", "--profile", file },out error) == null,"a path as --profile refused as typed");
            Presets.Save(home,"Shared",new Dictionary<string,object> { {"reflex","boost"} },DateTime.UtcNow);
            var shared = shell.CliProfile("Shared",out code);
            need(shared != null && shared.Name == "Shared" && code == Cli.Ok,"the preset by its name");
            need(shell.CliProfile("none",out code) == null && code == Cli.Usage,"an unknown profile: wrong argument");
            string copy = Presets.WriteCopy(GraphicsSettings.PathIn(shell.TitleHome(g)),Path.Combine(root,"profile-copy"),shared,DateTime.UtcNow);
            need(GraphicsSettings.LoadFile(copy).Reflex == "boost","the profile in its own copy");
            string titleHome = shell.TitleHome(g);
            GraphicsSettings.Ensure(titleHome,"en");
            GraphicsSettings.Defaults().Save(titleHome,"launcher");
            var seen = new List<string>();
            var fps = new Dictionary<string,double[]> { {"on#1",new[]{59.7,45.0}}, {"off",new[]{60.3,45.2}}, {"boost",new[]{66.0,50.0}}, {"on#2",new[]{60.3,45.4}} };
            shell.CliBenchProbe = job => {
                var gs = GraphicsSettings.LoadFile(job.Graphics);
                string key = gs.Reflex + (job.SweepStep.Reference ? "#" + (seen.Count(x => x.StartsWith("on#",StringComparison.Ordinal)) + 1) : "");
                seen.Add(key);
                return Task.FromResult(new CliRunEnd { Folder = job.Folder, Result = CliChecksResult(job.Plan,fps[key][0],fps[key][1]) });
            };
            var sweep = Cli.Parse(new[]{ "bench", "1", "--sweep", "reflex", "--json" },out error);
            if (AdapterSettings.Enabled) {
                shell.hardware = null;
                lines.Clear();
                const string unavailable = "20261209-110000-sweep";
                var blocked = shell.CliSweepRun(sweep,g,"series-x",Benchmark.Builtin,null,unavailable,GraphicsSettings.PathIn(titleHome));
                need(blocked.Wait(TimeSpan.FromSeconds(30)) && blocked.Result == Cli.Refused && seen.Count == 0
                    && !Directory.Exists(Path.Combine(Benchmark.Runs(home),unavailable)),"Reflex refused without an adapter before any step");
                var refusal = Docs(lines).Single();
                need((string)refusal["event"] == "error" && ((string)refusal["message"]).Contains("NVIDIA Reflex needs an NVIDIA card"),
                    "the sweep reports the missing adapter");
                shell.hardware = Hardware.Sample();
            }
            lines.Clear();
            var task = shell.CliSweepRun(sweep,g,"series-x",Benchmark.Builtin,null,"20261209-120000-sweep",GraphicsSettings.PathIn(titleHome));
            need(task.Wait(TimeSpan.FromSeconds(30)) && task.Result == Cli.Ok,"the simulated sweep ends done (" + (task.IsCompleted ? task.Result.ToString(CultureInfo.InvariantCulture) : "waiting") + ")");
            need(seen.SequenceEqual(new[]{"on#1","off","boost","on#2"}),"the reference first and last, each value in its own copy (" + String.Join(",",seen) + ")");
            var docs = lines.Select(l => Files.Json.Deserialize<Dictionary<string,object>>(l)).ToList();
            need(docs.Count == 6 && docs[0]["event"] as string == "start" && docs.Skip(1).Take(4).All(d => d["event"] as string == "step") && docs[5]["event"] as string == "result","its lines: start, 4 steps, result");
            var result = docs[5];
            need(result.Keys.SequenceEqual(CliBench.SweepKeys),"the sweep's result: its keys (" + String.Join(",",result.Keys) + ")");
            need(docs[1].Keys.SequenceEqual(CliBench.StepKeys),"a step's keys (" + String.Join(",",docs[1].Keys) + ")");
            need((int)result["schema"] == Cli.Schema && result["status"] as string == "done" && result["setting"] as string == "reflex" && (bool)result["possibly_placebo"] == false,"the sweep's result");
            var values = ((System.Collections.ArrayList)result["values"]).Cast<Dictionary<string,object>>().ToList();
            need(values.Count == 2 && values[0]["value"] as string == "off" && values[0]["verdict"] as string == CliBench.NoEffect
                && values[1]["value"] as string == "boost" && values[1]["verdict"] as string == CliBench.Effect,"off within the noise, boost beyond it");
            var refBlock = (Dictionary<string,object>)result["reference"];
            need(refBlock["value"] as string == "on" && (int)refBlock["complete"] == 2 && Convert.ToDouble(((Dictionary<string,object>)refBlock["noise"])["fps_pct"],CultureInfo.InvariantCulture) == 1.0,
                "the noise measured from the reference's two runs (1 %)");
            need(File.Exists(Path.Combine(Benchmark.Runs(home),"20261209-120000-sweep",CliBench.SweepFile)),"sweep.json written");
            string swept = Path.Combine(Benchmark.Runs(home),"20261209-120000-sweep");
            need(File.Exists(Path.Combine(swept,CliResults.MarksFile)) && File.Exists(Path.Combine(swept,"step-1",CliResults.MarksFile))
                && (bool)CliResults.Marks(Path.Combine(swept,"step-2"))["automated"],
                "the sweep and its games marked automated (cli-marks.json)");
            need(Cli.Parse(new[]{ "bench", "1", "--sweep", "middle_image", "--values", "off,maybe" },out error) == null && error.Contains("maybe") && Cli.Parse(new[]{ "bench", "1", "--sweep", "display.width" },out error) == null && error.Contains("settings set")
                && Cli.Parse(new[]{ "bench", "1", "--sweep", "COROQ_MIDDLE_IMAGE" },out error) == null,"a switch's wrong value, a setting without words and a variable refused");
            var flow = Cli.Parse(new[]{ "bench", "1", "--sweep", "middle_image", "--values", "off,on", "--json" },out error);
            need(flow != null,"Indica Flow swept: " + error);
            var games = new List<string>(); var folders = new List<string>();
            string mine = File.ReadAllText(GraphicsSettings.PathIn(titleHome));
            shell.CliBenchProbe = job => {
                var written = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(job.Graphics));
                string word = written.Get("middle_image") as string ?? "auto";
                games.Add(word); folders.Add(job.Folder);
                need(GraphicsSettings.LoadFile(job.Graphics).Reflex == GraphicsSettings.LoadFile(GraphicsSettings.PathIn(titleHome)).Reflex,"the player's own settings beside Indica Flow");
                var played = CliChecksResult(job.Plan,word == "off" ? 60 : 59 + games.Count * 0.1,45);
                if (word != "off") { played.Overall.Extra = played.Overall.Fps; played.Overall.Rendered = new Benchmark.Stats { Samples = 7000, Fps = played.Overall.Fps * 2, Low1 = 80 }; }
                return Task.FromResult(new CliRunEnd { Folder = job.Folder, Result = played });
            };
            lines.Clear();
            var flown = shell.CliSweepRun(flow,g,"series-x",Benchmark.Builtin,null,"20261209-123000-sweep",GraphicsSettings.PathIn(titleHome));
            need(flown.Wait(TimeSpan.FromSeconds(30)) && flown.Result == Cli.Ok && games.SequenceEqual(new[]{ "auto", "off", "on", "auto" }) && folders.Distinct().Count() == 4,
                "one game a value, each with its own settings: " + String.Join(",",games));
            need(File.ReadAllText(GraphicsSettings.PathIn(titleHome)) == mine,"the player's file untouched");
            var gain = Docs(lines).Last();
            var gained = ((System.Collections.ArrayList)gain["values"]).Cast<Dictionary<string,object>>().ToList();
            Func<object,double> real = v => Convert.ToDouble(v,CultureInfo.InvariantCulture);
            need(gain["setting"] as string == "middle_image" && gained.Select(v => v["value"] as string).SequenceEqual(new[]{ "off", "on" }) && gained.All(v => v.Keys.SequenceEqual(CliBench.ValueKeys))
                && gained[0]["verdict"] as string == CliBench.Effect && gained[1]["verdict"] as string == CliBench.NoEffect,"off then on, against the player's own Auto");
            need(real(gained[0]["rendered_fps"]) == 60 && real(gained[0]["fps"]) == 60 && real(gained[1]["rendered_fps"]) == 118.6 && real(gained[1]["fps"]) == 59.3 && real(gained[1]["rendered_low_1pct_fps"]) == 80
                && real(gained[0]["rendered_fps_pct"]) < -49,"the frames rendered, their 1 % low and the game's own: " + Files.Json.Serialize(gained));
            Func<string,Action<GraphicsSettings>,string> rests = (key,change) => { var with = GraphicsSettings.LoadFile(GraphicsSettings.PathIn(titleHome)); if (change != null) change(with);
                string why; CliBench.Values(GameMenu.Swept(key),with,null,shell.CliSweepLock(GameMenu.Swept(key),with,"series-x"),v => null,out why); return why; };
            need(rests("middle_image_steps",null) == null && (rests("middle_image_steps",x => x.SetSwitch("middle_image","on")) ?? "").Contains("because of middle_image")
                && (rests("middle_image_steps",x => x.SetSwitch("middle_image","off")) ?? "").Contains("because of middle_image"),"what only counts on Auto is refused beside On and Off: " + rests("middle_image_steps",x => x.SetSwitch("middle_image","on")));
            need((rests("dlss_nr_tone",null) ?? "").Contains("no value of dlss_nr_tone") && (rests("amd_wave32",null) ?? "").Contains("not offered on this card")
                && (rests("hdr_refresh",x => x.Put("display.hdr","off")) ?? "").Contains("does nothing") && rests("middle_image",x => x.SetSwitch("middle_image","on")) == null,
                "a switch that does nothing with the reference's settings refused: " + rests("dlss_nr_tone",null) + " / " + rests("amd_wave32",null) + " / " + rests("hdr_refresh",x => x.Put("display.hdr","off")));
            var both = GraphicsSettings.LoadFile(GraphicsSettings.PathIn(titleHome));
            foreach (var pick in SwitchKeys.All) {
                bool shown = shell.SwitchLine(shell.RowsFor(null,both),pick) != null;
                need((shell.CliSweepLock(GameMenu.Swept(pick.Key),both,"series-x") == null) == shown,pick.Key + ": swept exactly when the settings page offers it");
            }
            shell.CliBenchProbe = job => Task.FromResult(new CliRunEnd { Folder = job.Folder, Result = CliChecksResult(job.Plan,60,48) });
            var idle = Cli.Parse(new[]{ "bench", "1", "--sweep", "middle_image", "--values", "off", "--json" },out error);
            lines.Clear();
            var undrawn = shell.CliSweepRun(idle,g,"series-x",Benchmark.Builtin,null,"20261209-124500-sweep",GraphicsSettings.PathIn(titleHome));
            need(undrawn.Wait(TimeSpan.FromSeconds(30)) && undrawn.Result == Cli.Ok && Docs(lines).Last()["possibly_placebo"] == null,"Indica Flow never drawn by the reference: off beside it is no proof of a placebo");
            string copied = null;
            shell.CliBenchProbe = job => { copied = job.Graphics; return Task.FromResult(new CliRunEnd { Folder = job.Folder, Result = CliChecksResult(job.Plan,60,48) }); };
            string standIn = Confined.CardStandIns[0], cardWas = Environment.GetEnvironmentVariable(standIn);
            foreach (string card in new[]{ "rtx4060", null }) {
                Environment.SetEnvironmentVariable(standIn,card);
                try {
                    var alone = shell.CliBenchFrom(Cli.Parse(new[]{ "bench", "1", "--json" },out error),g,"series-x",Benchmark.Builtin,null,GraphicsSettings.PathIn(titleHome));
                    need(alone.Wait(TimeSpan.FromSeconds(30)) && alone.Result == Cli.Ok && (copied != null) == (card != null) && (card == null || copied != GraphicsSettings.PathIn(titleHome)),
                        "a run without a profile: on the player's settings, on a copy with a card that stands in for this one (" + (card ?? "none") + ")");
                } finally { Environment.SetEnvironmentVariable(standIn,cardWas); }
            }
            string planned, plannedWhy;
            need(CliPlanner.Spec(flow,home,out planned,out plannedWhy) == null && planned.Contains("typed by a person"),"a sweep of a switch planned for an agent or with --dry-run: " + planned);
            int launched = 0;
            shell.CliBenchProbe = job => { launched++; return Task.FromResult(new CliRunEnd { Folder = job.Folder, Result = CliChecksResult(job.Plan,60,48) }); };
            var wide = Cli.Parse(new[]{ "bench", "1", "--sweep", "gamma", "--json" },out error);
            lines.Clear();
            string wideFolder = Path.Combine(Benchmark.Runs(home),"20261209-130000-sweep");
            var refusedSweep = shell.CliSweepRun(wide,g,"series-x",Benchmark.Builtin,null,Path.GetFileName(wideFolder),GraphicsSettings.PathIn(titleHome));
            need(refusedSweep.Wait(TimeSpan.FromSeconds(30)) && refusedSweep.Result == Cli.Refused && Cli.LastReason == "budget_exceeded" && launched == 0 && !Directory.Exists(wideFolder),
                "a sweep of gamma over the games a job may play: refused, budget_exceeded, nothing started (" + launched + " games)");
        } finally { EnginePidsProbe = null; Cli.Sink = null; Cli.AsJson = false; }
        Console.WriteLine("cliCommands: arguments of every command, help in English and French, exit codes, a game by number, title and path, the busy refusal, profiles, a simulated sweep, Indica Flow off then on with its frames counted, a sweep over the games a job may play refused");
    }
    internal static Benchmark.Result CliChecksResult(List<BenchPass> plan,double fps,double low1) {
        var r = new Benchmark.Result { Status = "complete", Measured = plan.Count(p => !p.Warmup) };
        int last = plan.Max(p => p.Zone);
        for (int z = 1; z <= Math.Max(last,Benchmark.ZoneCount(Benchmark.Builtin)); z++)
            r.Zones.Add(plan.Any(p => !p.Warmup && p.Zone == z) ? new Benchmark.Stats { Samples = 3600, Fps = fps, Low1 = low1, P50 = 1000 / fps, P95 = 1000 / fps * 1.2, P99 = 1000 / fps * 1.4, Worst = 40 } : null);
        r.Overall = new Benchmark.Stats { Samples = 3600 * r.Measured, Fps = fps, Low1 = low1, P50 = 1000 / fps, P95 = 1000 / fps * 1.2, P99 = 1000 / fps * 1.4, Worst = 40 };
        return r;
    }
}
}
