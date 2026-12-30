// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;

namespace Coroq {
internal static partial class Cli {
    internal const int Ok = 0, Failed = 1, Usage = 2, NoGame = 3, Busy = 4, Interrupted = 5, Refused = 6, Consent = 7, Quota = 8;
    internal const int Schema = 1;
    internal const string SendRemoved = "Results are no longer sent: they stay on this PC.";
    static readonly string[] AllCommands = {"list","prepare","warmup","launch","bench","settings","config","status","schema","profile","results","sessions","shots","stop","changelog",
        "live","stop-game","recommend","vram","doctor","crash","logs","saves","mods","shaders","controls","version","open","help"};
    internal static IEnumerable<string> Commands {
        get { return CliChangelog.Enabled ? AllCommands : AllCommands.Where(c => c != "changelog"); }
    }
    static readonly string[] WithGame = {"prepare","warmup","launch","bench","recommend","vram"};
    internal static readonly string[] OpenTargets = {"data","logs","captures","saves","shaders"};
    internal static HashSet<string> Words { get { return new HashSet<string>(Commands.Concat(Subs.Values.SelectMany(v => v))); } }
    static readonly Dictionary<string,string[]> Subs = new Dictionary<string,string[]> {
        {"settings",new[]{"catalogue","get","validate","apply","restore","set","reset"}}, {"profile",new[]{"list","show","save","delete"}},
        {"results",new[]{"list","show","compare","frames","csv"}}, {"sessions",new[]{"list","show"}}, {"shots",new[]{"list","get","pair"}},
        {"crash",new[]{"list","show"}}, {"saves",new[]{"list","snapshot","restore"}}, {"mods",new[]{"list","check","add","enable","disable","status"}}, {"shaders",new[]{"status","clear"}},
        {"controls",new[]{"export","import"}} };
    internal static readonly string[] Reasons = {
        "agent_disabled","agent_unavailable",
        "consent_refused","consent_timeout",
        "on_battery","player_busy_fullscreen","session_locked","pc_busy",
        "window_busy","prep_running","engine_running","prep_incomplete","first_screens",
        "value_not_offered","forbidden_variable","heavy_instrumentation","budget_exceeded",
        "player_wants_to_play",
        "quota_local","quota_server","intake_refused","intake_not_ready",
        "not_found","bad_id","outside_root","too_large","not_comparable","no_job",
        "profile_changes_disabled","output_disabled","job_store_unavailable",
        "permission_off","game_not_running","not_for_agents"};
    internal sealed class Request {
        internal string Command, Sub, Game, Level = "essential", Console, Lang, Profile, Sweep;
        internal bool Json, Help, Warm;
        internal bool PrepEssential;
        internal List<string> Words = new List<string>();
        internal int[] Zones;
        internal bool AllZones;
        internal string[] Values;
        internal int ReferenceRuns = CliBench.ReferenceRuns;
        internal string Origin = "cli";
        internal string Job;
        internal bool Agent { get { return Origin == "agent"; } }
        internal string ApprovedSettings;
        internal string ApprovedChange;
        internal string Owner;
        internal int Cursor, Wait;
        internal bool Inline;
        internal string Input;
        internal string Scope = "all", Detail;
        internal int? Zone;
        internal int StepMs = 100, Offset, Limit = -1, MaxWidth = CliShots.DefaultWidth;
        internal int[] Crop;
        internal bool WaitPrep;
        internal int Timeout = 3600;
        internal string From, Backup;
        internal List<KeyValuePair<string,string>> Sets = new List<KeyValuePair<string,string>>();
        internal string Matrix, MatrixFile, Strategy = "oat", Order = "interleaved", Throwaway = "auto", Shots = "default", Resume;
        internal int? Seed, MaxGames;
        internal int Repeat = 1;
        internal bool DryRun, AllowIncompletePrep;
        internal bool Apply, Watch, Quiet, Replace;
        internal int Count, Interval = 1, Tail = 200;
        internal string LogSource, Format;
        internal bool Matrixed { get { return Sets.Count > 0 || Matrix != null || MatrixFile != null || Resume != null; } }
    }
    internal static bool ReadOnly(Request r) {
        return r != null && CliGate.RouteOf(r) == CliGate.Route.Info;
    }
    static readonly Regex OwnerWord = new Regex(@"^[0-9a-f]{32}$");
    internal static string Input(Request r) {
        if (r.Input == null) r.Input = Confined.ReadInput(Presets.MostBytes);
        return r.Input;
    }
    static readonly Regex SetWord = new Regex(@"^([a-z][a-z0-9_.]{0,63})=(.{1,64})$");
    static bool Int(string value,int least,int most,out int n) {
        return Int32.TryParse(value ?? "",NumberStyles.None,CultureInfo.InvariantCulture,out n) && n >= least && n <= most;
    }
    internal static bool JsonSaid(string[] args) {
        return args.Contains("--json") || Enumerable.Range(1,Math.Max(0,args.Length - 1)).Any(i => args[i - 1] == "--format" && args[i] == "json");
    }
    internal static Request Parse(string[] args,out string error) {
        error = null;
        var r = new Request();
        if (args.Length == 0) { r.Command = "help"; return r; }
        r.Command = args[0].ToLowerInvariant();
        if (r.Command == "send") { r.Json = args.Contains("--json"); return r; }
        if (!Commands.Contains(r.Command)) { error = "unknown command: " + args[0]; return null; }
        bool levelSaid = false, runsSaid = false, scopeSaid = false, sawFrames = false, sawShots = false, tailSaid = false;
        var positional = new List<string>();
        for (int i = 1; i < args.Length; i++) {
            string a = args[i];
            string value = i + 1 < args.Length ? args[i + 1] : null;
            int n;
            if (r.Command == "changelog" && a.StartsWith("-",StringComparison.Ordinal) && !CliChangelog.Options.Contains(a)) {
                error = CliChangelog.Usage; return null;
            }
            switch (a) {
                case "--json": r.Json = true; break;
                case "--color":
                    if (value != "auto" && value != "always" && value != "never") { error = "--color: auto, always or never"; return null; }
                    ErrorCodes.ColourChoice = value; i++; break;
                case "--help": case "-h": r.Help = true; break;
                case "--warm": r.Warm = true; break;
                case "--prep-essential": r.PrepEssential = true; break;
                case "--lang":
                    if (r.Command == "changelog") {
                        if (!Locale.Codes.Contains(value)) { error = "--lang: " + String.Join(", ",Locale.Codes); return null; }
                    } else if (value != "en" && value != "fr") { error = "--lang: en or fr"; return null; }
                    r.Lang = value; i++; break;
                case "--job":
                    if (!AgentStore.IsJob(value)) { error = "--job: job:<yyyyMMdd>-<HHmmss>-<4 hex>"; return null; }
                    r.Job = value; i++; break;
                case "--owner":
                    if (!OwnerWord.IsMatch(value ?? "")) { error = "--owner: 32 hexadecimal digits"; return null; }
                    r.Owner = value; i++; break;
                case "--cursor":
                    if (!Int(value,0,10000000,out n)) { error = "--cursor: 0 or more"; return null; }
                    r.Cursor = n; i++; break;
                case "--wait":
                    if (!Int(value,1,50,out n)) { error = "--wait: 1 to 50 seconds"; return null; }
                    r.Wait = n; i++; break;
                case "--inline": r.Inline = true; break;
                case "--origin":
                    if (value != "agent" && value != "cli") { error = "--origin: agent or cli"; return null; }
                    r.Origin = value; i++; break;
                case "--level":
                    if (value != "essential" && value != "complete") { error = "--level: essential or complete"; return null; }
                    r.Level = value; levelSaid = true; i++; break;
                case "--console":
                    if (value != "series-x" && value != "series-s") { error = "--console: series-x or series-s"; return null; }
                    r.Console = value; i++; break;
                case "--profile":
                    if (String.IsNullOrWhiteSpace(value) || value.StartsWith("--",StringComparison.Ordinal) || value.IndexOfAny(new[]{'\\','/',':'}) >= 0 || value.Length > 64) {
                        error = "--profile: a preset's or a profile's name (a preset file goes in through Indica's Profiles, or profile save NAME --from - < file)"; return null;
                    }
                    r.Profile = value.Trim(); i++; break;
                case "--zones":
                    r.Zones = ParseZones(value,out error);
                    if (error != null) return null;
                    r.AllZones = r.Zones == null;
                    i++; break;
                case "--sweep":
                    if (value == null || GameMenu.Swept(value) == null) {
                        error = "--sweep: " + (CliSettings.Find(value) != null ? value + " is not a setting a sweep varies (change it with \"settings set\", then measure)"
                            : "a setting's key (see \"coroq-cli settings\")" + (value != null ? ", not " + value : "")); return null;
                    }
                    r.Sweep = value; i++; break;
                case "--values":
                    if (String.IsNullOrWhiteSpace(value)) { error = "--values: the setting's values, separated by commas"; return null; }
                    r.Values = value.Split(',').Select(v => v.Trim()).Where(v => v.Length > 0).Distinct().ToArray(); i++; break;
                case "--reference-runs":
                    if (!Int(value,1,CliBench.MostReferenceRuns,out n)) { error = "--reference-runs: 1 to " + CliBench.MostReferenceRuns; return null; }
                    r.ReferenceRuns = n; runsSaid = true; i++; break;
                case "--scope":
                    if (!new[]{"graphics","title",CliSettings.Scope,"all"}.Contains(value)) { error = "--scope: graphics, title, " + CliSettings.Scope + " or all"; return null; }
                    r.Scope = value; scopeSaid = true; i++; break;
                case "--detail":
                    if (value != "full" && value != "summary") { error = "--detail: full or summary"; return null; }
                    r.Detail = value; i++; break;
                case "--zone":
                    if (!Int(value,1,Benchmark.MostZones,out n)) { error = "--zone: 1 to " + Benchmark.MostZones; return null; }
                    r.Zone = n; sawFrames = true; i++; break;
                case "--step-ms":
                    if (!Int(value,10,10000,out n)) { error = "--step-ms: 10 to 10000"; return null; }
                    r.StepMs = n; sawFrames = true; i++; break;
                case "--offset":
                    if (!Int(value,0,100000000,out n)) { error = "--offset: a line number, 0 or more"; return null; }
                    r.Offset = n; i++; break;
                case "--limit":
                    if (!Int(value,1,100000,out n)) { error = "--limit: 1 to 100000"; return null; }
                    r.Limit = n; i++; break;
                case "--max-width":
                    if (!Int(value,CliShots.LeastWidth,CliShots.MostWidth,out n)) { error = "--max-width: " + CliShots.LeastWidth + " to " + CliShots.MostWidth; return null; }
                    r.MaxWidth = n; sawShots = true; i++; break;
                case "--crop": {
                    var parts = (value ?? "").Split(',');
                    var crop = new int[4];
                    if (parts.Length != 4 || !Int(parts[0],0,16384,out crop[0]) || !Int(parts[1],0,16384,out crop[1]) || !Int(parts[2],16,16384,out crop[2]) || !Int(parts[3],16,16384,out crop[3])) {
                        error = "--crop: x,y,w,h in the original's pixels (w and h 16 or more)"; return null;
                    }
                    r.Crop = crop; sawShots = true; i++; break;
                }
                case "--wait-prep": r.WaitPrep = true; break;
                case "--timeout":
                    if (!Int(value,1,86400,out n)) { error = "--timeout: 1 to 86400 seconds"; return null; }
                    r.Timeout = n; i++; break;
                case "--from":
                    if (value != "-") { error = "--from: - (the standard input: profile save NAME --from - < file.json)"; return null; }
                    r.From = value; i++; break;
                case "--backup":
                    if (String.IsNullOrWhiteSpace(value)) { error = "--backup: a backup's id (see \"settings restore --help\")"; return null; }
                    r.Backup = value; i++; break;
                case "--set": {
                    var m = SetWord.Match(value ?? "");
                    if (!m.Success) { error = "--set: key=value (a setting of \"coroq-cli settings\")"; return null; }
                    r.Sets.Add(new KeyValuePair<string,string>(m.Groups[1].Value,m.Groups[2].Value.Trim())); i++; break;
                }
                case "--matrix":
                    if (String.IsNullOrWhiteSpace(value) || value.Length > 4096) { error = "--matrix: \"key=a,b;key2=c,d\" or a JSON object"; return null; }
                    r.Matrix = value; i++; break;
                case "--matrix-file":
                    if (value != "-") { error = "--matrix-file: - (the standard input: bench GAME --matrix-file - < matrix.json)"; return null; }
                    r.MatrixFile = value; i++; break;
                case "--strategy":
                    if (value != "oat" && value != "grid") { error = "--strategy: oat or grid"; return null; }
                    r.Strategy = value; i++; break;
                case "--order":
                    if (value != "interleaved" && value != "random") { error = "--order: interleaved or random"; return null; }
                    r.Order = value; i++; break;
                case "--seed":
                    if (!Int(value,0,Int32.MaxValue,out n)) { error = "--seed: a whole number, 0 or more"; return null; }
                    r.Seed = n; i++; break;
                case "--max-games":
                    if (!Int(value,1,AgentPolicy.MostGames,out n)) { error = "--max-games: 1 to " + AgentPolicy.MostGames; return null; }
                    r.MaxGames = n; i++; break;
                case "--throwaway":
                    if (value != "auto" && value != "on" && value != "off") { error = "--throwaway: auto, on or off"; return null; }
                    r.Throwaway = value; i++; break;
                case "--repeat":
                    if (!Int(value,1,5,out n)) { error = "--repeat: 1 to 5"; return null; }
                    r.Repeat = n; i++; break;
                case "--shots":
                    if (value != "default" && value != "all" && value != "off") { error = "--shots: default, all or off"; return null; }
                    r.Shots = value; i++; break;
                case "--dry-run": r.DryRun = true; break;
                case "--replace": r.Replace = true; break;
                case "--resume":
                    if (String.IsNullOrWhiteSpace(value)) { error = "--resume: a sweep's id (sweep:<folder>)"; return null; }
                    r.Resume = value; i++; break;
                case "--allow-incomplete-prep": r.AllowIncompletePrep = true; break;
                case "--apply": r.Apply = true; break;
                case "--watch": r.Watch = true; break;
                case "--count":
                    if (!Int(value,1,3600,out n)) { error = "--count: 1 to 3600"; return null; }
                    r.Count = n; i++; break;
                case "--interval":
                    if (!Int(value,1,60,out n)) { error = "--interval: 1 to 60 seconds"; return null; }
                    r.Interval = n; i++; break;
                case "--launcher": case "--engine":
                    if (r.LogSource != null && r.LogSource != a.Substring(2)) { error = "--launcher and --engine: one or the other"; return null; }
                    r.LogSource = a.Substring(2); break;
                case "--tail":
                    if (!Int(value,1,5000,out n)) { error = "--tail: 1 to 5000 lines"; return null; }
                    r.Tail = n; tailSaid = true; i++; break;
                case "--format":
                    if (value != "json" && value != "table" && value != "csv" && value != "text") { error = "--format: json, table, csv or text"; return null; }
                    r.Format = value; if (value == "json") r.Json = true; i++; break;
                case "--quiet": case "-q": r.Quiet = true; break;
                default:
                    if (a.StartsWith("-",StringComparison.Ordinal) && a != "-") { error = "unexpected argument: " + a; return null; }
                    positional.Add(a); break;
            }
        }
        if (r.Help || r.Command == "help") {
            if (r.Command == "help") {
                if (positional.Count > 1) { error = "unexpected argument: " + positional[1]; return null; }
                if (positional.Count == 1 && !Commands.Contains(positional[0].ToLowerInvariant())) { error = "unknown command: " + positional[0]; return null; }
                r.Words = positional.Select(w => w.ToLowerInvariant()).ToList();
            }
            return r;
        }
        if (r.Format != null && r.Json && r.Format != "json") { error = "--format " + r.Format + " and --json: one or the other"; return null; }
        string[] subs;
        if (Subs.TryGetValue(r.Command,out subs)) {
            if (positional.Count > 0 && subs.Contains(positional[0].ToLowerInvariant())) { r.Sub = positional[0].ToLowerInvariant(); positional.RemoveAt(0); }
            else if (r.Command == "settings" && positional.Count > 0) { error = "settings: get, validate, apply, restore, set or reset, not " + positional[0]; return null; }
            else r.Sub = subs[0];
        }
        if (WithGame.Contains(r.Command)) {
            if (positional.Count > 1) { error = "unexpected argument: " + positional[1]; return null; }
            r.Game = positional.FirstOrDefault();
            if (String.IsNullOrWhiteSpace(r.Game) && r.Resume == null) { error = r.Command + ": which game? Its number in \"list\", its title or its path."; return null; }
        } else r.Words = positional;
        error = Check(r,levelSaid,runsSaid,scopeSaid,sawFrames,sawShots) ?? CheckMore(r,tailSaid);
        if (error != null) return null;
        if (r.Command == "warmup") r.Level = "complete";
        return r;
    }
    static string Check(Request r,bool levelSaid,bool runsSaid,bool scopeSaid,bool sawFrames,bool sawShots) {
        Func<int,int,string> words = (least,most) => r.Words.Count < least ? (r.Command + (r.Sub != null ? " " + r.Sub : "") + ": " + (least == 1 ? "which one?" : least + " words expected"))
            : r.Words.Count > most ? "unexpected argument: " + r.Words[most] : null;
        string said;
        switch (r.Command) {
            case "changelog":
                if (r.Words.Count > 1 || (r.Words.Count == 1 && ReleaseNumber.Parse(r.Words[0]) == null)) return CliChangelog.Usage;
                break;
            case "list": case "config": case "schema": case "stop":
                if ((said = words(0,0)) != null) return said;
                break;
            case "status":
                if ((said = words(0,1)) != null) return said;
                if (r.Job != null && r.Words.Count > 0) return "status --job: the job only, no game";
                r.Game = r.Words.FirstOrDefault();
                if (r.WaitPrep && r.Game == null) return "--wait-prep: which game? (status <game> --wait-prep)";
                break;
            case "settings":
                if (r.Sub == "catalogue" && (said = words(0,0)) != null) return said;
                if ((r.Sub == "get" || r.Sub == "apply" || r.Sub == "restore" || r.Sub == "reset") && (said = words(1,1)) != null) return said;
                if (r.Sub == "set") {
                    if (r.Words.Count < 1) return "settings set: which game? (settings set <game> key=value ...)";
                    foreach (string pair in r.Words.Skip(1)) {
                        var m = SetWord.Match(pair);
                        if (!m.Success) return "settings set: key=value (a setting of \"coroq-cli settings\"), not " + pair;
                        r.Sets.Add(new KeyValuePair<string,string>(m.Groups[1].Value,m.Groups[2].Value.Trim()));
                    }
                    if (r.Sets.Count == 0) return "settings set: at least one key=value (a setting of \"coroq-cli settings\")";
                    if (r.Sets.Count > 32) return "settings set: 32 settings at most";
                    r.Words = r.Words.Take(1).ToList();
                    r.Game = r.Words[0];
                }
                if (r.Sub == "validate" && (said = words(1,1)) != null) return said;
                if (r.Sub == "validate" && r.Words[0] != "-") return "settings validate -: the settings on the standard input (settings validate - < file.json)";
                if (r.Sub == "get" || r.Sub == "apply" || r.Sub == "restore" || r.Sub == "reset") r.Game = r.Words[0];
                if (r.Sub == "apply" && r.Profile == null) return "settings apply: --profile <name> (a profile of \"coroq-cli profile list\", or a preset's name)";
                if (r.Sub != "catalogue" && scopeSaid) return "--scope: the catalogue only (coroq-cli settings --scope ...)";
                if (r.Backup != null && r.Sub != "restore") return "--backup: settings restore only";
                break;
            case "profile":
                if (r.Sub == "list" && (said = words(0,0)) != null) return said;
                if (r.Sub != "list" && (said = words(1,1)) != null) return said;
                if (r.Sub == "save" && r.From == null && r.Sets.Count == 0) return "profile save: --from - (the standard input) or --set key=value";
                if (r.Sub != "save" && (r.From != null || r.Sets.Count > 0)) return "--from and --set: profile save only";
                break;
            case "results":
                if (r.Sub == "list" && (said = words(0,0)) != null) return said;
                if ((r.Sub == "show" || r.Sub == "frames" || r.Sub == "csv") && (said = words(1,1)) != null) return said;
                if (r.Sub == "compare" && (said = words(2,2)) != null) return said;
                if (sawFrames && r.Sub != "frames") return "--zone and --step-ms: results frames only";
                if (r.Detail != null && r.Sub != "show") return "--detail: results show only";
                break;
            case "sessions":
                if ((said = words(r.Sub == "list" ? 0 : 1,r.Sub == "list" ? 0 : 1)) != null) return said;
                break;
            case "shots":
                if ((r.Sub == "list") && (said = words(1,1)) != null) return said;
                if ((r.Sub == "get" || r.Sub == "pair") && (said = words(2,2)) != null) return said;
                if ((sawShots || r.Inline) && r.Sub != "get") return "--max-width, --crop and --inline: shots get only";
                break;
        }
        if (r.Command != "settings" && scopeSaid) return "--scope: settings only";
        if (r.Command != "results" && (sawFrames || r.Detail != null)) return "--zone, --step-ms and --detail: results only";
        if (r.Command != "shots" && sawShots) return "--max-width and --crop: shots get only";
        if (r.Offset > 0 && r.Command != "results") return "--offset: results only";
        if (r.Limit > 0 && r.Command != "results" && !(r.Command == "sessions" && r.Sub == "list") && !(r.Command == "crash" && r.Sub == "list")) return "--limit: results, sessions list and crash list only";
        if (r.WaitPrep && r.Command != "status") return "--wait-prep: status only";
        if (r.Backup != null && r.Command != "settings") return "--backup: settings restore only";
        if (r.From != null && r.Command != "profile") return "--from: profile save only";
        if ((r.Command == "list" || r.Command == "config" || r.Command == "schema" || r.Command == "stop") && r.Console != null) return r.Command + " takes no console";
        if (r.Command == "settings" && r.Console != null) return "settings takes no console";
        if (levelSaid && r.Command != "prepare") return r.Command + " takes no level (warmup prepares every shader)";
        if (r.Profile != null && r.Command != "launch" && r.Command != "bench" && !(r.Command == "settings" && r.Sub == "apply")) return "--profile: launch, bench and settings apply only";
        if (r.Agent && r.Profile != null && (r.Profile.IndexOfAny(new[]{'\\','/',':'}) >= 0 || r.Profile.EndsWith(".json",StringComparison.OrdinalIgnoreCase))) return "--profile: an agent gives a profile's name, never a file";
        if ((r.Zones != null || r.AllZones) && r.Command != "bench") return "--zones: bench only";
        if (r.PrepEssential && r.Command != "bench") return "--prep-essential: bench only";
        if (r.Warm && (r.Command != "bench" || r.Sweep != null || r.Matrixed)) return "--warm: bench without --sweep or a matrix only";
        if (r.Sweep != null && r.Command != "bench") return "--sweep: bench only";
        if ((r.Values != null || runsSaid) && r.Sweep == null) return (r.Values != null ? "--values" : "--reference-runs") + ": with --sweep only";
        if (r.Values != null) {
            var s = GameMenu.Swept(r.Sweep);
            var wrong = r.Values.FirstOrDefault(v => v != "default" && !s.Choices.Contains(v));
            if (wrong != null) return "--values: " + wrong + " is not a value of " + s.Key + " (" + String.Join(", ",s.Choices) + ", or default)";
        }
        bool matrixWords = r.Matrix != null || r.MatrixFile != null || r.Strategy != "oat" || r.Order != "interleaved" || r.Seed.HasValue || r.MaxGames.HasValue
            || r.Throwaway != "auto" || r.Repeat != 1 || r.Shots != "default" || r.DryRun && !(r.Command == "mods" && r.Sub == "add") || r.Resume != null || r.AllowIncompletePrep;
        if (r.Replace && !(r.Command == "mods" && r.Sub == "add")) return "--replace: mods add only";
        if (r.Sets.Count > 0 && r.Command != "bench" && r.Command != "profile" && r.Command != "vram" && !(r.Command == "settings" && r.Sub == "set")) return "--set: bench, profile save, settings set and vram only";
        if (matrixWords && r.Command != "bench") return "--matrix, --strategy, --order, --seed, --max-games, --throwaway, --repeat, --shots, --dry-run, --resume: bench only";
        if (r.Command == "bench" && r.Sweep != null && r.Matrixed) return "--sweep and a matrix (--set, --matrix, --resume): one or the other";
        if (r.Matrix != null && r.MatrixFile != null) return "--matrix and --matrix-file: one or the other";
        if (r.Seed.HasValue && r.Order != "random") return "--seed: with --order random only";
        if (r.Resume != null && (r.Matrix != null || r.MatrixFile != null || r.Sets.Count > 0)) return "--resume: the sweep's own plan, nothing else";
        if (r.Command == "bench" && r.Resume == null && r.Game == null) return "bench: which game?";
        if (r.Job != null && !r.Agent) return "--job: an agent's job only (--origin agent)";
        if (r.Job != null && r.Command != "bench" && r.Command != "prepare" && r.Command != "warmup" && r.Command != "settings" && r.Command != "status" && r.Command != "stop" && r.Command != "launch")
            return "--job: a job's command, status or stop only";
        if (r.Owner != null && !r.Agent) return "--owner: an agent's session only (--origin agent)";
        if ((r.Cursor > 0 || r.Wait > 0) && !(r.Command == "status" && r.Job != null)) return "--cursor and --wait: status --job only";
        if (r.Inline && r.Command != "shots") return "--inline: shots get only";
        return null;
    }
    static int[] ParseZones(string value,out string error) {
        error = null;
        if (value == "all") return null;
        var zones = new List<int>();
        foreach (var part in (value ?? "").Split(',')) {
            int z;
            if (!Int32.TryParse(part.Trim(),NumberStyles.None,CultureInfo.InvariantCulture,out z) || z < 1 || z > Benchmark.MostZones) {
                error = "--zones: zone numbers from 1 to " + Benchmark.MostZones + ", separated by commas (\"1,2\"), or all"; return null;
            }
            zones.Add(z);
        }
        return zones.Distinct().OrderBy(z => z).ToArray();
    }
    internal static string HelpLine() { return "coroq-cli <command> --help [--lang en|fr]"; }
    internal static string Help(string lang) {
        if (lang == "fr") return String.Join(Environment.NewLine,
            "coroq-cli : le lanceur Indica sans sa fenêtre, pour les scripts et les agents (docs/cli.md).",
            "",
            "  coroq-cli list [--json]",
            "      Les jeux de la bibliothèque : numéro, titre, console, état des shaders.",
            "  coroq-cli prepare <jeu> [--level essential|complete] [--console series-x|series-s] [--json]",
            "      Prépare les shaders du jeu. essential : ce qu'il faut pour jouer sans saccades ; complete : tous.",
            "  coroq-cli warmup <jeu> [--console …] [--json]",
            "      Prépare tous les shaders du jeu, comme le lanceur : la passe cachée d'abord sur une installation neuve.",
            "  coroq-cli launch <jeu> [--profile <préréglage>] [--console …] [--json]",
            "      Lance le jeu et attend sa fin.",
            "  coroq-cli bench <jeu> [--zones 1,2|all] [--warm] [--prep-essential] [--profile <préréglage>] [--console …] [--json]",
            "      Le benchmark intégré (toutes les zones, ou celles données) : par zone, fps, 1 % low, images de plus de 100 ms.",
            "  coroq-cli bench <jeu> --sweep <paramètre> [--values a,b] [--zones 1,2] [--reference-runs 1-5] [--profile …] [--json]",
            "      Un passage court par valeur du paramètre, comparé à la référence rejouée pour mesurer le bruit :",
            "      « sans effet mesurable » quand l'écart reste dans ce bruit.",
            "  coroq-cli bench <jeu> [--set k=v]… [--matrix \"k=a,b;k2=c\"|--matrix-file -] [--strategy oat|grid]",
            "        [--order interleaved|random --seed n] [--max-games N] [--throwaway auto|on|off] [--repeat N]",
            "        [--shots default|all|off] [--dry-run] [--resume sweep:<dossier>] [--json]",
            "      Une matrice de paramètres : contraintes respectées, références intercalées, bornes de 24 parties et 90 min.",
            "  coroq-cli settings [--scope graphics|title|engine|all] [--json]",
            "      Le catalogue des paramètres : clés, valeurs, moment d'effet, variable qui s'impose.",
            "  coroq-cli settings get <jeu> | validate - | apply <jeu> --profile P | restore <jeu> [--backup id]",
            "      Les valeurs effectives d'un jeu ; un fichier vérifié clé par clé ; un profil écrit après sauvegarde.",
            "  coroq-cli config [--json]",
            "      Ce PC : cartes, processeur, mémoire, Windows, écrans, alimentation ; ce que le moteur a vu de chaque jeu.",
            "  coroq-cli status [<jeu>] [--wait-prep [--timeout s]] [--json]",
            "      Ce qui tourne (moteur, fenêtre, tâche d'agent) et l'état des shaders ; --wait-prep attend la fin de leur préparation.",
            CliChangelog.Help("fr") + "  coroq-cli schema [--json]",
            "      Les clés de chaque ligne JSON, les codes de retour et d'erreur et les reason_id.",
            "  coroq-cli profile list | show <nom> | save <nom> (--from - | --set k=v…) | delete <nom>",
            "      Les profils d'agent (agent\\profiles), séparés des préréglages du joueur.",
            "  coroq-cli results list | show <id> [--detail full] | compare <a> <b> | frames <id> [--zone z] [--step-ms 100]",
            "  coroq-cli sessions list | show <id>",
            "      Les résultats des benchmarks et des parties mesurées ; frames : temps par image par tranches, saccades.",
            "  coroq-cli shots list <id> | get <id> <nom> [--max-width 1280] [--crop x,y,w,h] | pair <a> <b>",
            "      Les captures d'un passage ; get en écrit une copie réduite dans agent\\view.",
            "  coroq-cli stop [--json]",
            "      Arrête la tâche d'agent en cours (code 5 pour elle).",
            "  coroq-cli live [--watch [--count N] [--interval s]] [--json]",
            "      Pendant une partie : FPS affichés et rendus, temps par image, 1 % low, limite, VRAM, shaders, upscaler.",
            "  coroq-cli stop-game [--json]",
            "      Arrête le jeu en cours, comme Échap puis Quitter (le joueur confirme).",
            "  coroq-cli recommend <jeu> [--apply] [--json]",
            "      Les paramètres conseillés pour ce PC, chacun avec sa raison ; --apply les écrit après une sauvegarde.",
            "  coroq-cli settings set <jeu> clé=valeur… | reset <jeu>",
            "      Change des paramètres du jeu (sauvegarde d'abord) ; reset revient aux paramètres conseillés.",
            "  coroq-cli vram <jeu> [--set k=v]… [--json]",
            "      La mémoire vidéo que demandent les paramètres du jeu sur cette carte, et la marge.",
            "  coroq-cli doctor [--json]",
            "      Les vérifications du PC (ReBAR, mémoire, délai du pilote, disque, logiciels en conflit, mode jeu, alimentation…) et comment corriger.",
            "  coroq-cli crash list [--limit N] | show <id>",
            "  coroq-cli logs [--launcher|--engine] [--tail N]",
            "      Les plantages (cause, module fautif) et la fin des journaux, chemins masqués.",
            "  coroq-cli saves list <jeu> | snapshot <jeu> | restore <jeu> <id>",
            "      Les instantanés des sauvegardes ; restore garde d'abord un instantané des sauvegardes actuelles.",
            "  coroq-cli mods list | status | enable <nom> | disable <nom>",
            "  coroq-cli mods check <chemin> | add <chemin> [--dry-run] [--replace]",
            "      Les mods : leur liste, ce que la dernière partie a chargé ou refusé, et pourquoi ; check lit un fichier ou un dossier",
            "      sans le lancer ; add le met à sa place (le joueur confirme), --dry-run dit seulement ce qui serait fait.",
            "  coroq-cli shaders status [<jeu>] | clear <jeu>",
            "  coroq-cli controls export | import -",
            "      Le cache des shaders et les touches (import depuis l'entrée standard, sauvegarde d'abord).",
            "  coroq-cli version [--json]",
            "      La version, le canal et le moteur.",
            "  coroq-cli open data|logs|captures|saves|shaders",
            "      Ouvre le dossier dans l'Explorateur.",
            "  coroq-cli help [<commande>]",
            "      L'aide d'une commande.",
            "  coroq-cli send",
            "      N'est plus disponible : les résultats restent sur ce PC.",
            "",
            "  <jeu> : son numéro dans « list », son titre ou le chemin de son exécutable.",
            "  <id> : run:<dossier>, sweep:<dossier>, sweep:<dossier>/step-<n> (results list les donne).",
            "  --profile : un préréglage enregistré dans le lanceur (son nom), un profil d'agent, ou un fichier de préréglage ;",
            "      appliqué à une copie des paramètres du jeu, jamais aux siens (sauf settings apply).",
            "  --prep-essential : un jeu dont l'Essentiel est prêt est mesuré avant la fin de son Complet (de même avec",
            "      COROQ_BENCH_ALLOW_ESSENTIAL=1) ; le passage est marqué shaders incomplets.",
            "  --json : un objet JSON par ligne (la progression, puis le résultat) ; sinon du texte.",
            "  --format json|table|csv : json comme --json ; table et csv pour les listes. --quiet : sans la progression.",
            "  --lang en|fr : la langue de cette aide.",
            "",
            "Codes de retour : 0 réussi, 1 échec, 2 arguments invalides, 3 jeu introuvable,",
            "4 occupé (la fenêtre du lanceur est occupée ou un moteur tourne : jamais deux sur la carte),",
            "5 interrompu, 6 refusé, 7 accord absent ou refusé, 8 quota atteint.",
            "Chaque code a sa famille : 1 failed, 2 usage, 3 missing, 4 busy, 5 stopped, 6 refused, 7 consent, 8 quota.",
            "Une erreur s'écrit error[famille.motif] : ce qui s'est passé, puis une ligne fix ; coroq-cli explain <code> en dit plus.",
            "  --color auto|always|never : la couleur des erreurs (NO_COLOR l'emporte).");
        return String.Join(Environment.NewLine,
            "coroq-cli: the Indica launcher without its window, for scripts and agents (docs/cli.md).",
            "",
            "  coroq-cli list [--json]",
            "      The games of the library: number, title, console, shader state.",
            "  coroq-cli prepare <game> [--level essential|complete] [--console series-x|series-s] [--json]",
            "      Prepares the game's shaders. essential: what it needs to run smoothly; complete: all of them.",
            "  coroq-cli warmup <game> [--console ...] [--json]",
            "      Prepares every shader of the game, as the launcher does: the hidden pass first on a new installation.",
            "  coroq-cli launch <game> [--profile <preset>] [--console ...] [--json]",
            "      Starts the game and waits for its end.",
            "  coroq-cli bench <game> [--zones 1,2|all] [--warm] [--prep-essential] [--profile <preset>] [--console ...] [--json]",
            "      The built-in benchmark (every zone, or those given): each zone's fps, 1% low, frames over 100 ms.",
            "  coroq-cli bench <game> --sweep <setting> [--values a,b] [--zones 1,2] [--reference-runs 1-5] [--profile ...] [--json]",
            "      One short run a value of the setting, against the reference replayed to measure the noise:",
            "      \"no measurable effect\" when the change stays within that noise.",
            "  coroq-cli bench <game> [--set k=v]... [--matrix \"k=a,b;k2=c\"|--matrix-file -] [--strategy oat|grid]",
            "        [--order interleaved|random --seed n] [--max-games N] [--throwaway auto|on|off] [--repeat N]",
            "        [--shots default|all|off] [--dry-run] [--resume sweep:<folder>] [--json]",
            "      A matrix of settings: its constraints kept, references interleaved, at most 24 games and 90 min.",
            "  coroq-cli settings [--scope graphics|title|engine|all] [--json]",
            "      The settings' catalogue: keys, values, when they apply, the variable that overrides them.",
            "  coroq-cli settings get <game> | validate - | apply <game> --profile P | restore <game> [--backup id]",
            "      A game's values in effect; a file checked key by key; a profile written after a backup.",
            "  coroq-cli config [--json]",
            "      This PC: cards, processor, memory, Windows, displays, power; what the engine saw of each game.",
            "  coroq-cli status [<game>] [--wait-prep [--timeout s]] [--json]",
            "      What runs (an engine, the window, an agent's job) and the shaders' state; --wait-prep waits while they are being prepared.",
            CliChangelog.Help(lang) + "  coroq-cli schema [--json]",
            "      The keys of each JSON line, the exit and error codes and the reason_id values.",
            "  coroq-cli profile list | show <name> | save <name> (--from - | --set k=v...) | delete <name>",
            "      The agents' profiles (agent\\profiles), apart from the player's presets.",
            "  coroq-cli results list | show <id> [--detail full] | compare <a> <b> | frames <id> [--zone z] [--step-ms 100]",
            "  coroq-cli sessions list | show <id>",
            "      The benchmarks' and the measured sessions' results; frames: frame times by slices, stutters.",
            "  coroq-cli shots list <id> | get <id> <name> [--max-width 1280] [--crop x,y,w,h] | pair <a> <b>",
            "      A run's captures; get writes a smaller copy into agent\\view.",
            "  coroq-cli stop [--json]",
            "      Stops the agent's job under way (code 5 for it).",
            "  coroq-cli live [--watch [--count N] [--interval s]] [--json]",
            "      While a game runs: displayed and rendered fps, frame time, 1% low, what limits, VRAM, shaders, upscaler.",
            "  coroq-cli stop-game [--json]",
            "      Stops the game under way, as Esc then Quit does (the player confirms).",
            "  coroq-cli recommend <game> [--apply] [--json]",
            "      The settings advised for this PC, each with its reason; --apply writes them after a backup.",
            "  coroq-cli settings set <game> key=value... | reset <game>",
            "      Changes some of the game's settings (a backup first); reset goes back to the advised settings.",
            "  coroq-cli vram <game> [--set k=v]... [--json]",
            "      The video memory the game's settings ask for on this card, and what is left.",
            "  coroq-cli doctor [--json]",
            "      This PC's checks (ReBAR, memory, the driver's timeout, the disk, conflicting software, game mode, power...) and how to fix them.",
            "  coroq-cli crash list [--limit N] | show <id>",
            "  coroq-cli logs [--launcher|--engine] [--tail N]",
            "      The crashes (cause, faulting module) and the end of the logs, paths masked.",
            "  coroq-cli saves list <game> | snapshot <game> | restore <game> <id>",
            "      The saves' snapshots; restore keeps a snapshot of the current saves first.",
            "  coroq-cli mods list | status | enable <name> | disable <name>",
            "  coroq-cli mods check <path> | add <path> [--dry-run] [--replace]",
            "      The mods: their list, what the last game loaded or refused, and why; check reads a file or a folder without",
            "      running it; add puts it in its place (the player confirms), --dry-run only says what it would do.",
            "  coroq-cli shaders status [<game>] | clear <game>",
            "  coroq-cli controls export | import -",
            "      The shader cache and the keys (import from the standard input, a backup first).",
            "  coroq-cli version [--json]",
            "      The version, the channel and the engine.",
            "  coroq-cli open data|logs|captures|saves|shaders",
            "      Opens the folder in Explorer.",
            "  coroq-cli help [<command>]",
            "      One command's help.",
            "  coroq-cli send",
            "      No longer available: results stay on this PC.",
            "",
            "  <game>: its number in \"list\", its title or the path of its executable.",
            "  <id>: run:<folder>, sweep:<folder>, sweep:<folder>/step-<n> (results list gives them).",
            "  --profile: a preset saved in the launcher (its name), an agent's profile, or an exported preset file;",
            "      applied to a copy of the game's settings, never to its own (but by settings apply).",
            "  --prep-essential: a game whose Essential is ready is measured before its Complete ends (likewise with",
            "      COROQ_BENCH_ALLOW_ESSENTIAL=1); the run is marked as having incomplete shaders.",
            "  --json: one JSON object a line (progress, then the result); otherwise text.",
            "  --format json|table|csv: json as --json; table and csv for lists. --quiet: no progress lines.",
            "  --lang en|fr: the language of this help.",
            "",
            "Exit codes: 0 done, 1 failed, 2 wrong arguments, 3 game not found,",
            "4 busy (the launcher's window is busy or an engine runs: never two on the card),",
            "5 interrupted, 6 refused, 7 consent missing or refused, 8 quota reached.",
            "Each code has its family: 1 failed, 2 usage, 3 missing, 4 busy, 5 stopped, 6 refused, 7 consent, 8 quota.",
            "An error reads error[family.motif]: what happened, then a fix line; coroq-cli explain <code> says more.",
            "  --color auto|always|never: colour in the errors (NO_COLOR wins).");
    }
    internal static int Settings(string scope = "all") {
        int n = 0;
        foreach (var s in CliSettings.All) {
            if (scope != "all" && scope != s.Scope) continue;
            n++;
            Say("setting",SettingJson(s),s.Key + "  [" + (s.Choices != null && s.Choices.Length > 12 ? String.Join(", ",s.Choices.Take(3).Concat(new[]{"…"}).Concat(s.Choices.Skip(s.Choices.Length - 1))) : s.Offered)
                + "]  " + s.Label + (s.NoReader ? "  (no reader found in the game)" : ""));
        }
        Say("result",new Dictionary<string,object> { {"schema",Schema}, {"command","settings"}, {"scope",scope}, {"settings",n} },n + " setting(s).");
        return Ok;
    }
    internal static readonly string[] SettingKeys = {"event","key","label","applies","choices","no_reader","variable","scope","default","about","requires","agent","range"};
    internal static Dictionary<string,object> SettingJson(CliSetting s) {
        return new Dictionary<string,object> { {"event","setting"}, {"key",s.Key}, {"label",s.Label}, {"applies",s.Applies}, {"choices",s.Choices == null ? null : s.Choices.ToList()},
            {"no_reader",s.NoReader}, {"variable",s.Env}, {"scope",s.Scope}, {"default",s.Default}, {"about",s.About},
            {"requires",CliMatrix.RulesOf(s.Key)}, {"agent",s.NoReader ? "no" : s.Menu != null ? "bench" : "set"}, {"range",s.Range} };
    }

    internal static bool AsJson;
    internal static Action<string> Sink;
    internal static string JobHome, JobId;
    internal static void Say(string kind,Dictionary<string,object> fields,string text) {
        var d = new Dictionary<string,object> { {"event",kind} };
        if (fields != null) foreach (var p in fields) d[p.Key] = p.Value;
        if (JobId != null) AgentStore.JobEvent(JobHome,JobId,Files.Json.Serialize(d));
        if (Hushed(kind)) return;
        if (AsJson) Out(Files.Json.Serialize(d));
        else if (Tabled(kind,d)) return;
        else if (text != null) Out(text);
    }
    internal static void Out(string line) {
        if (Sink != null) { Sink(line); return; }
        try { Console.Out.WriteLine(line); Console.Out.Flush(); } catch (IOException) {} catch (ObjectDisposedException) {}
    }
    internal static void Error(string message) { Error(message,null,Failed); }
    internal static void Error(string message,string reason) { Error(message,reason,ExitOf(reason)); }
    internal static string LastReason, LastCode;
    internal static void Error(string message,string reason,int exit,string code = null) {
        if (reason != null && !Reasons.Contains(reason)) throw new ArgumentException("reason_id not in the closed list: " + reason);
        if (code == null) code = ErrorCodes.Of(exit,reason);
        LastReason = reason; LastCode = code;
        var e = new Dictionary<string,object> { {"event","error"}, {"message",message} };
        if (reason != null) e["reason_id"] = reason;
        e["error_code"] = code;
        if (JobId != null) AgentStore.JobEvent(JobHome,JobId,Files.Json.Serialize(e));
        if (AsJson) { Out(Files.Json.Serialize(e)); return; }
        bool terminal = Sink == null && !ErrorRedirected();
        string block = ErrorCodes.Block(code,message,ErrorCodes.Fix(code),exit,Sink == null && ErrorCodes.Colour(terminal),terminal);
        if (Sink != null) { Sink(block); return; }
        try { Console.Error.WriteLine(block.Replace("\n",Environment.NewLine)); Console.Error.Flush(); } catch (IOException) {} catch (ObjectDisposedException) {}
    }
    internal static bool ErrorRedirected() { try { return Console.IsErrorRedirected; } catch (IOException) { return true; } }
    internal static int ExitOf(string reason) {
        switch (reason) {
            case null: return Failed;
            case "consent_refused": case "consent_timeout": return Consent;
            case "engine_running": case "window_busy": case "prep_running": case "pc_busy": case "player_busy_fullscreen": return Busy;
            case "not_found": case "no_job": return NoGame;
            case "bad_id": return Usage;
            case "player_wants_to_play": return Interrupted;
            case "quota_local": case "quota_server": return Quota;
            default: return Refused;
        }
    }
    internal static int Sending() { return Fail(Usage,null,SendRemoved,"usage.removed"); }
    internal static int Fail(int code,string reason,string message,string text = null) { Error(message,reason,code,text); return code; }
    [DllImport("kernel32.dll")] static extern bool AttachConsole(int processId);
    [DllImport("kernel32.dll")] static extern IntPtr GetStdHandle(int which);
    static bool Unset(IntPtr handle) { return handle == IntPtr.Zero || handle == new IntPtr(-1); }
    internal static void AttachParent() {
        try {
            if (!Unset(GetStdHandle(-10)) && !Unset(GetStdHandle(-11)) && !Unset(GetStdHandle(-12))) return;
            if (AttachConsole(-1) && (!Console.IsOutputRedirected || !Console.IsErrorRedirected)) Console.OutputEncoding = new System.Text.UnicodeEncoding(false,false);
        } catch (Exception e) { if (!(e is IOException || e is EntryPointNotFoundException)) throw; }
    }
}
}
