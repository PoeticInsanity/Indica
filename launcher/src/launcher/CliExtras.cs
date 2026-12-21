// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;

namespace Coroq {
internal static class CliExtras {
    internal static Preferences Prefs(string home) {
        try { return Preferences.LoadForReport(home); } catch (Exception e) { if (!(e is Problem)) throw; return new Preferences(); }
    }
    internal static int NoGame(string said) {
        return Cli.Fail(Cli.NoGame,"not_found","no such game in the library: " + said + " (see \"list\")","missing.game");
    }
    internal static List<int> Engines() { return CliInfo.EnginesProbe != null ? CliInfo.EnginesProbe() : Product.EnginePids(); }
    internal static bool WindowOpen(string home) {
        var holder = AgentStore.Holder(home);
        return holder != null && holder.Get("kind") as string == "window";
    }
    internal static Hardware HardwareOf(string home) {
        var hw = CliInfo.HardwareProbe != null ? CliInfo.HardwareProbe() : Hardware.Cached(home);
        if (hw == null && CliInfo.HardwareProbe == null && Hardware.Enabled && !Product.EnginePids().Any()) {
            try { hw = Hardware.Detect(); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        }
        return hw;
    }
    internal static Func<List<Display>> ScreensProbe;
    internal static List<Display> Screens() {
        if (ScreensProbe != null) return ScreensProbe();
        try { return Displays.Read(); }
        catch (Exception e) { if (!(Diagnostics.Unavailable(e) || e is EntryPointNotFoundException || e is DllNotFoundException)) throw; return new List<Display>(); }
    }
    static Display Primary() {
        var screens = Screens();
        return screens.FirstOrDefault(s => s.Primary) ?? screens.FirstOrDefault();
    }
    internal static string Gb(long bytes) { return (bytes / 1073741824.0).ToString("0.#",CultureInfo.InvariantCulture) + " GB"; }
    static Locale english;
    internal static Locale English { get { if (english == null) english = new Locale("en"); return english; } }

    internal static int Run(Cli.Request r,string home) {
        var prefs = Prefs(home);
        switch (r.Command) {
            case "live": return Live(r,home,prefs);
            case "recommend": return Recommend(r,home,prefs);
            case "vram": return Vram(r,home,prefs);
            case "doctor": return Doctor(home,prefs);
            case "crash": return r.Sub == "show" ? CrashShow(r,home,prefs) : CrashList(r,home,prefs);
            case "logs": return Logs(r,home);
            case "saves": return SavesList(r,home,prefs);
            case "mods": return ModsList(prefs);
            case "shaders": return ShadersStatus(r,home,prefs);
            case "controls": return ControlsExport(r,home,prefs);
            case "version": return Version(home,prefs);
            case "open": return Open(r,home,prefs);
        }
        return Cli.Fail(Cli.Usage,null,"not a read: " + r.Command);
    }

    internal const string LiveFolder = "live", LiveName = "live.json";
    internal static string LiveFile(string home) { return Path.Combine(home,LiveFolder,LiveName); }
    internal static readonly string[] LiveKeys = {"fps","displayed_fps","rendered_fps","frame_ms","low1_fps","cpu_ms","gpu_ms","gpu_busy_percent","limited_by",
        "vram_used_mb","vram_budget_mb","ram_private_mb","shaders","upscaler","console"};
    internal static readonly string[] LiveOut = new[]{"event","running","game"}.Concat(LiveKeys).Concat(new[]{"age_ms"}).ToArray();
    internal static Func<DateTime> Clock = () => DateTime.UtcNow;
    internal static Func<int,int> LiveWait = ms => { System.Threading.Thread.Sleep(ms); return ms; };
    static readonly DateTime Epoch = new DateTime(1970,1,1,0,0,0,DateTimeKind.Utc);
    static long? Whole(object v) {
        if (v is int) return (int)v;
        if (v is long) return (long)v;
        if (v is decimal) return (long)(decimal)v;
        if (v is double) return (long)(double)v;
        return null;
    }
    internal static Dictionary<string,object> LiveNow(string home) {
        Dictionary<string,object> doc;
        try { doc = Confined.ReadJson(home,LiveFile(home),64 * 1024); } catch (Exception e) { if (!(e is InvalidDataException || Diagnostics.Unavailable(e))) throw; doc = null; }
        if (doc == null || !LegacyNames.Format(doc.Get("format"),"coroq-live")) return null;
        long? at = Whole(doc.Get("at_ms")), pid = Whole(doc.Get("pid"));
        if (!at.HasValue || !pid.HasValue) return null;
        long age = (long)(Clock() - Epoch).TotalMilliseconds - at.Value;
        if (age < -5000 || age > 5000) return null;
        if (!Engines().Contains((int)pid.Value)) return null;
        var holder = AgentStore.Holder(home);
        string state = holder != null ? holder.Get("state") as string : null;
        var d = new Dictionary<string,object> { {"running",true}, {"game",state == "playing" || state == "benchmark" || state == "job" ? AgentStore.Bounded(holder.Get("game") as string) : null} };
        foreach (string key in LiveKeys) d[key] = CliInfo.Filtered(doc.Get(key),0);
        d["age_ms"] = Math.Max(0,age);
        return d;
    }
    static string Number(object v,string format) {
        if (v == null) return "?";
        try { return Convert.ToDouble(v,CultureInfo.InvariantCulture).ToString(format,CultureInfo.InvariantCulture); } catch (Exception e) { if (e is FormatException || e is InvalidCastException) return "?"; throw; }
    }
    internal static string LiveText(Dictionary<string,object> d) {
        var parts = new List<string>();
        if (d.Get("game") != null) parts.Add(d["game"] as string);
        parts.Add(Number(d.Get("fps"),"0.0") + " fps" + (d.Get("rendered_fps") != null || d.Get("displayed_fps") != null
            ? " (rendered " + Number(d.Get("rendered_fps"),"0.0") + ", displayed " + Number(d.Get("displayed_fps"),"0.0") + ")" : ""));
        parts.Add(Number(d.Get("frame_ms"),"0.0") + " ms");
        if (d.Get("low1_fps") != null) parts.Add("1% low " + Number(d.Get("low1_fps"),"0"));
        parts.Add("limited by " + (d.Get("limited_by") as string ?? "unknown"));
        if (d.Get("vram_used_mb") != null) parts.Add("VRAM " + Number(d.Get("vram_used_mb"),"0") + (d.Get("vram_budget_mb") != null ? "/" + Number(d.Get("vram_budget_mb"),"0") : "") + " MB");
        var shaders = d.Get("shaders") as Dictionary<string,object>;
        if (shaders != null) parts.Add("shaders " + (shaders.Get("state") as string ?? "?") + (shaders.Get("pending") != null ? " (" + shaders["pending"] + " pending)" : ""));
        var up = d.Get("upscaler") as Dictionary<string,object>;
        if (up != null && up.Get("name") != null) parts.Add((up.Get("chain") as string) ?? ((up["name"] as string) + (up.Get("mode") != null ? " " + up["mode"] : "")));
        return String.Join(" · ",parts);
    }
    static int Live(Cli.Request r,string home,Preferences prefs) {
        var first = LiveNow(home);
        if (first == null) return Cli.Fail(Cli.NoGame,"game_not_running","no game runs now: live figures come from a game under way (start it in Coroq)");
        if (!r.Watch) {
            Cli.Say("live",first,LiveText(first));
            Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","live"}, {"running",true}, {"samples",1} },null);
            return Cli.Ok;
        }
        int samples = 0;
        var now = first;
        while (now != null) {
            Cli.Say("live",now,LiveText(now));
            samples++;
            if (r.Count > 0 && samples >= r.Count) break;
            LiveWait(r.Interval * 1000);
            now = LiveNow(home);
        }
        Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","live"}, {"running",now != null}, {"samples",samples} },
            now == null ? "The game ended (" + samples + " sample(s))." : samples + " sample(s).");
        return Cli.Ok;
    }

    internal sealed class Advice {
        internal Tuning Tuning;
        internal GraphicsSettings Graphics;
        internal List<TuneChange> Changes, Proposals;
        internal bool Wide;
        internal Hardware Hardware;
        internal string TitleHome;
    }
    internal static GraphicsSettings GraphicsOf(string home,GameEntry g) {
        string path = GraphicsSettings.PathIn(CliInfo.TitleHome(home,g));
        string text = Confined.ReadText(home,path,Confined.MostSettings);
        var gs = text != null ? GraphicsSettings.FromText(text) : GraphicsSettings.Defaults();
        if (!gs.Exists) {
            var shared = GraphicsSettings.FromText(Confined.ReadRootFile(home,GraphicsSettings.FileName,Confined.MostSettings));
            if (shared.Exists) gs = shared;
        }
        return gs;
    }
    internal static Tuning TuningFor(string home,Preferences prefs,GameEntry g,Hardware hw,out bool wide) {
        wide = false;
        if (hw == null) return null;
        var engine = FrameGen.FromFile(Path.Combine(CliInfo.TitleHome(home,g),"capabilities.json"));
        var gpu = hw.Preferred;
        if (gpu != null) gpu.EngineSeries = Shell.EngineSeriesFor(gpu,engine);
        var t = Tuning.For(hw,Engine.HasFsr(Engine.Folder),Engine.HasXess(Engine.Folder));
        if (t == null) return null;
        if (engine != null && gpu != null && (engine.VideoMemoryGiB == 0 || Math.Abs(engine.VideoMemoryGiB - Hardware.GiB(gpu.vram)) <= 1)) t.AfterGame(engine);
        var screen = Primary();
        if (screen != null) { t.FitOutput(screen.Width,screen.Height); wide = screen.Wide; }
        return GraphicsGoal.For(t,GraphicsGoal.Offered ? GraphicsGoal.Of(g.goal) : GraphicsGoal.Quality);
    }
    internal static Advice AdviceFor(string home,Preferences prefs,GameEntry g) {
        var hw = HardwareOf(home);
        bool wide;
        var t = TuningFor(home,prefs,g,hw,out wide);
        if (t == null) return null;
        var gs = GraphicsOf(home,g);
        return new Advice { Tuning = t, Graphics = gs, Changes = Optimizer.Diff(t,gs,g,prefs,wide), Proposals = Optimizer.Proposals(t,gs), Wide = wide, Hardware = hw,
            TitleHome = CliInfo.TitleHome(home,g) };
    }
    static readonly Dictionary<string,string> SettingKeys = new Dictionary<string,string> {
        {"upscalerMode","upscaler_mode"}, {"rayTracing","ray_tracing"}, {"frameGeneration","frame_generation"}, {"textureDetail","texture_detail"},
        {"frameRate","frame_rate"}, {"streamBudget","stream_budget"}, {"cardBudget","card_budget"} };
    internal static string SettingKey(string key) { string s; return SettingKeys.TryGetValue(key,out s) ? s : key; }
    internal static readonly string[] LauncherKeys = {"console","streamBudget","cardBudget"};
    internal static string Why(TuneChange c,Hardware hw) {
        var l = English;
        var gpu = hw == null ? null : hw.Preferred;
        if (c.Reason == "goal") return l.T("optReasonGoal");
        if (Optimizer.ReasonOf(c,hw) == "rebar") return l.T("optReasonRebar");
        if (c.Reason == "vram" && gpu != null && gpu.vram > 0) return l.T("optReasonVram",Hardware.GiB(gpu.vram));
        if (c.Reason == "ram" && hw != null && hw.ram.HasValue && hw.ram.Value > 0) return l.T("optReasonRam",Hardware.GiB(hw.ram.Value));
        if (c.Reason == "nvidia") return l.T("optReasonNvidia");
        if (c.Reason == "family" && c.Family != null) return l.T("optReasonFamily",c.Family);
        if (c.Reason == "laptop") return l.T("optReasonLaptop");
        if (c.Reason == "unmeasured") return l.T("optReasonUnmeasured");
        if ((c.Reason == "measured" || c.Reason == "estimated") && c.BaseFps > 0)
            return l.T(c.Reason == "measured" ? "optReasonMeasured" : "optReasonEstimated",c.BaseFps.ToString("0",CultureInfo.InvariantCulture),c.Target.ToString("0",CultureInfo.InvariantCulture));
        return null;
    }
    internal static Dictionary<string,object> ChangeJson(TuneChange c,Hardware hw) {
        return new Dictionary<string,object> { {"key",SettingKey(c.Key)}, {"from",c.Now}, {"to",c.Picked}, {"reason",Optimizer.ReasonOf(c,hw) == "rebar" ? "rebar" : c.Reason},
            {"why",Why(c,hw)}, {"proposal",c.Proposal}, {"launcher",LauncherKeys.Contains(c.Key)} };
    }
    static string Shown(object v) { return v == null ? "default" : v is bool ? ((bool)v ? "on" : "off") : Convert.ToString(v,CultureInfo.InvariantCulture); }
    internal static string ChangeText(Dictionary<string,object> d) {
        return d["key"] + ": " + Shown(d["from"]) + " -> " + Shown(d["to"]) + (d["why"] != null ? " (" + d["why"] + ")" : "") + ((bool)d["proposal"] ? " [proposal]" : "");
    }
    internal static int AdviceRefused() {
        return Cli.Fail(Cli.Refused,null,"no advice yet: Coroq has not read this PC's graphics card and memory (open Coroq once)");
    }
    static int Recommend(Cli.Request r,string home,Preferences prefs) {
        var g = CliInfo.Game(prefs,r.Game);
        if (g == null) return NoGame(r.Game);
        Advice a;
        try { a = AdviceFor(home,prefs,g); }
        catch (InvalidDataException) { return Cli.Fail(Cli.Refused,"too_large","the game's settings are larger than 1 MB"); }
        if (a == null) return AdviceRefused();
        int n = 0;
        foreach (var c in a.Changes.Concat(a.Proposals)) {
            var d = ChangeJson(c,a.Hardware);
            Cli.Say("change",d,ChangeText(d));
            if (!c.Proposal) n++;
        }
        Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","recommend"}, {"game",g.Title}, {"changes",n}, {"proposals",a.Proposals.Count}, {"applied",false} },
            n == 0 ? g.Title + ": the settings already follow the advice for this PC." : g.Title + ": " + n + " change(s) advised; recommend " + (prefs.library.IndexOf(g) + 1) + " --apply writes them.");
        return Cli.Ok;
    }

    internal static VramFit.Card CardFor(GraphicsSettings gs,Gpu gpu,GameEntry g,Preferences prefs) {
        if (gpu == null || gpu.uma == true || gpu.vram < (2L << 30)) return null;
        string console = Shell.NextConsoleOf(gs.ConsoleRequest,g.console,prefs.console) ?? "series-x";
        var screen = Primary();
        var output = OutputShapes.OutputOf(gs,console,screen != null ? screen.Width : 1920,screen != null ? screen.Height : 1080);
        if (output == null) return null;
        return new VramFit.Card { Vram = gpu.vram, Rtx = gpu.Rtx, Arch = GpuFamily.Architecture(gpu.name), Console = console, Width = output[0], Height = output[1] };
    }
    static int Vram(Cli.Request r,string home,Preferences prefs) {
        var g = CliInfo.Game(prefs,r.Game);
        if (g == null) return NoGame(r.Game);
        var hw = HardwareOf(home);
        var gpu = hw != null ? hw.Preferred : null;
        if (gpu == null) return Cli.Fail(Cli.Refused,null,"Coroq has not read this PC's graphics card yet (open Coroq once)");
        if (gpu.uma == true) return Cli.Fail(Cli.Refused,null,"an integrated card shares the PC's memory: there is no separate video memory to fit");
        GraphicsSettings gs;
        try { gs = GraphicsOf(home,g); } catch (InvalidDataException) { return Cli.Fail(Cli.Refused,"too_large","the game's settings are larger than 1 MB"); }
        var asked = new Dictionary<string,object>();
        foreach (var pair in r.Sets) {
            var s = CliMatrix.Setting(pair.Key);
            if (s == null) return Cli.Fail(Cli.Usage,null,"--set " + pair.Key + ": not a setting (see \"coroq-cli settings\")");
            if (!s.Choices.Contains(pair.Value)) return Cli.Fail(Cli.Refused,"value_not_offered","--set " + s.Key + ": " + pair.Value + " is not one of its values (" + String.Join(", ",s.Choices) + ")");
            GameMenu.Choose(gs,s,pair.Value);
            asked[s.Key] = pair.Value;
        }
        var card = CardFor(gs,gpu,g,prefs);
        if (card == null) return Cli.Fail(Cli.Refused,null,"the card has less than 2 GB of video memory, or no output size is known");
        var fit = VramFit.Measure(card,VramFit.Choice.Of(gs,gpu));
        var parts = new List<object>();
        for (int i = 0; i < fit.Parts.Count; i++) parts.Add(new Dictionary<string,object> { {"part",fit.Parts[i]}, {"mb",i < fit.Costs.Count ? (object)fit.Costs[i] : null} });
        var said = new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","vram"}, {"game",g.Title}, {"estimate_mb",fit.Estimate}, {"budget_mb",fit.Budget},
            {"card_mb",(int)(gpu.vram >> 20)}, {"fits",fit.Verdict != "over"}, {"verdict",fit.Verdict}, {"headroom_mb",fit.Budget - fit.Estimate}, {"parts",parts},
            {"flagged",fit.Flagged.ToList()}, {"below_minimum",fit.BelowMinimum}, {"console",card.Console}, {"output",new List<int>{card.Width,card.Height}}, {"settings",asked} };
        Cli.Say("result",said,g.Title + ": about " + Gb(fit.Estimate * 1048576L) + " of " + Gb(fit.Budget * 1048576L) + " usable (" + Gb(gpu.vram) + " card), " + fit.Verdict
            + (fit.Parts.Count > 0 ? "; heavy: " + String.Join(", ",fit.Parts) : ""));
        return Cli.Ok;
    }

    internal static Func<List<HardwareCheck>> ChecksProbe;
    internal static string StateWord(CheckState s) { return s == CheckState.Ok ? "ok" : s == CheckState.Warn ? "warn" : s == CheckState.Fail ? "fail" : "unknown"; }
    static int Doctor(string home,Preferences prefs) {
        var list = ChecksProbe != null ? ChecksProbe() : PcChecks(home,prefs);
        var count = new Dictionary<string,int> { {"ok",0}, {"warn",0}, {"fail",0}, {"unknown",0} };
        foreach (var c in list) {
            string state = StateWord(c.State);
            count[state]++;
            Cli.Say("check",new Dictionary<string,object> { {"id",c.Key}, {"label",c.Label}, {"status",state}, {"value",AgentStore.Bounded(c.Value)}, {"fix",AgentStore.Bounded(c.Advice)} },
                "[" + state + "] " + c.Label + ": " + c.Value + (c.Advice != null && c.State != CheckState.Ok ? Environment.NewLine + "      fix: " + c.Advice.Replace("\n"," ") : ""));
        }
        string verdict = count["fail"] > 0 ? "fail" : count["warn"] > 0 ? "warn" : "ok";
        Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","doctor"}, {"ok",count["ok"]}, {"warn",count["warn"]}, {"fail",count["fail"]},
            {"unknown",count["unknown"]}, {"verdict",verdict} },count["ok"] + " ok, " + count["warn"] + " to look at, " + count["fail"] + " failing, " + count["unknown"] + " unknown.");
        return Cli.Ok;
    }
    static string SizeWords(long n) {
        return n >= 1073741824 ? (n / 1073741824.0).ToString("0.#",CultureInfo.InvariantCulture) + " GB" : (n / 1048576.0).ToString("0.#",CultureInfo.InvariantCulture) + " MB";
    }
    internal static List<HardwareCheck> PcChecks(string home,Preferences prefs) {
        var l = English;
        var hw = HardwareOf(home);
        string cache = prefs.ActiveCache;
        long? free = Requirements.FreeBytes(cache);
        string engine = Product.EngineIn(Engine.Folder);
        var first = prefs.library.FirstOrDefault(x => x != null);
        string capabilities = Path.Combine(first != null ? CliInfo.TitleHome(home,first) : home,"capabilities.json");
        var os = EngineOs.Read(capabilities);
        var checks = Requirements.Checks(hw,l,DateTime.Now,free,cache,SizeWords,engine,os != null && os.Checks.Count > 0 ? os.Checks : null,GpuPreference.Read(engine));
        if (AslrPolicy.Check && AslrPolicy.SystemDisabled()) checks.Insert(0,AslrPolicy.Warning(l,AslrPolicy.Force));
        long ram, limit, available;
        if (HardwareProbe.CommitLimit(out ram,out limit,out available)) {
            var commit = CommitAdvice.Check(ram,limit,available,Requirements.PagingFiles(),l);
            if (commit != null) checks.Add(commit);
        }
        if (os == null && Requirements.HagsSetting(Requirements.WindowsBuildNow()) == false)
            checks.Add(new HardwareCheck { Key = "hags", Glyph = Shell.GlyphOf(0xE7F4), Label = l.T("checkHags"), Value = l.T("hagsOffSetting"), State = CheckState.Warn, Advice = l.T("adviceHags") });
        var folders = prefs.library.Where(x => x != null && !String.IsNullOrEmpty(x.path)).Select(x => x.path).ToList();
        folders.Add(cache);
        PcFacts facts = null;
        try { facts = PcReadiness.Read(hw,folders); } catch (Exception e) { if (!(Diagnostics.Unavailable(e) || e is InvalidOperationException)) throw; }
        if (facts != null) {
            var rebar = checks.FirstOrDefault(c => c.Key == "rebar" && c.State == CheckState.Warn && c.Value == l.T("rebarOff"));
            if (rebar != null && hw != null) rebar.Advice = PcReadiness.RebarAdvice(hw.Preferred,hw.Cpu,facts,l);
            string gameFolder = null;
            try { gameFolder = first != null && !String.IsNullOrEmpty(first.path) ? Path.GetDirectoryName(first.path) : null; } catch (ArgumentException) {}
            checks.AddRange(PcReadiness.Rows(facts,l,gameFolder,cache,PcReadiness.Running()));
            int? mode = null;
            try { mode = PcReadiness.Dword(Microsoft.Win32.Registry.LocalMachine,@"SYSTEM\CurrentControlSet\Control\GraphicsDrivers","HwSchMode"); }
            catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
            var card = hw == null ? null : hw.Preferred;
            PcReadiness.Hags(checks,facts.Hags,mode,l,card != null && card.vendor == 0x10de);
        }
        if (first != null) checks.AddRange(GameFolder.Rows(GameFolder.Inspect(GameFolder.RootOf(first.path)),l));
        checks.Add(CommonControls());
        return checks;
    }
    internal static Func<string,bool> SideBySideProbe;
    internal static HardwareCheck CommonControls() {
        bool found;
        if (SideBySideProbe != null) found = SideBySideProbe("common-controls");
        else {
            string windows = Environment.GetEnvironmentVariable("windir") ?? @"C:\Windows";
            try { found = Directory.EnumerateDirectories(Path.Combine(windows,"WinSxS"),"*microsoft.windows.common-controls_6595b64144ccf1df_6.*").Any(); }
            catch (Exception e) { if (!(Diagnostics.Unavailable(e) || e is ArgumentException)) throw; return new HardwareCheck { Key = "commonControls", Label = "Common Controls 6", Value = "unknown", State = CheckState.Unknown }; }
        }
        return new HardwareCheck { Key = "commonControls", Glyph = Shell.GlyphOf(0xE90F), Label = "Common Controls 6", Value = found ? "present" : "missing",
            State = found ? CheckState.Ok : CheckState.Warn,
            Advice = found ? null : "Windows lacks the Common Controls 6 library that Coroq's own windows use: run Windows Update, then sfc /scannow in an administrator terminal." };
    }

    static readonly Regex CrashName = new Regex(@"^crash-([A-Za-z0-9][A-Za-z0-9_.-]{0,79})\.txt$",RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
    static readonly Regex CrashWord = new Regex(@"^crash:([A-Za-z0-9][A-Za-z0-9_.-]{0,79})$",RegexOptions.CultureInvariant);
    internal static bool IsCrash(string id) { return id != null && CrashWord.IsMatch(id) && !id.Contains(".."); }
    internal static List<string> CrashFiles(string home) {
        var found = new List<string>();
        foreach (string file in Confined.RootEntries(home,"crash-*.txt"))
            if (CrashName.IsMatch(Path.GetFileName(file))) found.Add(file);
        return found.OrderByDescending(f => Path.GetFileName(f),StringComparer.OrdinalIgnoreCase).ToList();
    }
    internal static Shell.Crash ReadCrash(string home,string file) {
        var crash = new Shell.Crash { ReportPath = file };
        string text = Confined.ReadRootFile(home,Path.GetFileName(file),1L << 20);
        if (text == null) return null;
        using (var reader = new StringReader(text)) Shell.ReadReport(crash,reader);
        return crash;
    }
    static string GameOfCrash(string home,Preferences prefs,DateTime? at) {
        if (!at.HasValue) return null;
        foreach (var g in prefs.library) {
            if (g == null) continue;
            List<PastSession> past;
            try { past = SessionHistory.Read(CliInfo.TitleHome(home,g)); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; continue; }
            foreach (var s in past ?? new List<PastSession>()) {
                if (!s.Crashed || !s.Started.HasValue) continue;
                var start = s.Started.Value.ToUniversalTime();
                if (at.Value >= start.AddMinutes(-1) && at.Value <= start.AddSeconds(Math.Max(0,s.seconds)).AddMinutes(5)) return g.Title;
            }
        }
        return null;
    }
    internal static Dictionary<string,object> CrashJson(string home,Preferences prefs,string file,Shell.Crash c) {
        string stem = CrashName.Match(Path.GetFileName(file)).Groups[1].Value;
        DateTime at = c.ReportTime ?? File.GetLastWriteTimeUtc(file);
        var fault = c.Named;
        return new Dictionary<string,object> { {"id","crash:" + stem}, {"at",at.ToString("yyyy-MM-dd'T'HH:mm:ss'Z'",CultureInfo.InvariantCulture)},
            {"game",GameOfCrash(home,prefs,c.ReportTime ?? at)}, {"cause",AgentStore.Bounded(c.Cause)}, {"module",fault != null ? AgentStore.Bounded(fault.Module) : null},
            {"summary",AgentStore.Bounded(c.Summary)}, {"rule",c.Rule != null ? c.Rule.Id : null}, {"frozen",c.Frozen} };
    }
    static int CrashList(Cli.Request r,string home,Preferences prefs) {
        int most = r.Limit > 0 ? Math.Min(r.Limit,200) : 20, n = 0;
        foreach (string file in CrashFiles(home).Take(most)) {
            var c = ReadCrash(home,file);
            if (c == null) continue;
            var d = CrashJson(home,prefs,file,c);
            n++;
            Cli.Say("crash",d,d["id"] + "  " + d["at"] + "  " + (d["cause"] ?? "?") + (d["module"] != null ? " in " + d["module"] : "") + (d["game"] != null ? "  (" + d["game"] + ")" : ""));
        }
        Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","crash"}, {"crashes",n} },n == 0 ? "No crash report." : n + " crash report(s).");
        return Cli.Ok;
    }
    static int CrashShow(Cli.Request r,string home,Preferences prefs) {
        string id = r.Words[0];
        if (!IsCrash(id)) return Cli.Fail(Cli.Usage,"bad_id","a crash's id: crash:<name> (see \"crash list\")");
        string name = "crash-" + id.Substring(6) + ".txt";
        string file = Confined.RootEntries(home,"crash-*.txt").FirstOrDefault(f => String.Equals(Path.GetFileName(f),name,StringComparison.OrdinalIgnoreCase));
        if (file == null) return Cli.Fail(Cli.NoGame,"not_found","no crash report " + id + " (see \"crash list\")","missing.crash");
        var c = ReadCrash(home,file);
        if (c == null) return Cli.Fail(Cli.NoGame,"not_found","no crash report " + id,"missing.crash");
        var d = CrashJson(home,prefs,file,c);
        var fault = c.Named;
        d["schema"] = Cli.Schema; d["command"] = "crash";
        d["exit"] = fault != null ? "0x" + fault.Code.ToString("X8",CultureInfo.InvariantCulture) : null;
        d["offset"] = fault != null ? (object)fault.Offset : null;
        d["engine"] = AgentStore.Bounded(c.Engine);
        d["hints"] = c.Hints.ToList();
        d["steps"] = c.Rule != null ? c.Rule.Steps : null;
        string text = Confined.ReadRootFile(home,Path.GetFileName(file),1L << 20);
        d["report"] = MaskedLines(home,(text ?? "").Replace("\r\n","\n").Split('\n'),200);
        Cli.Say("result",d,d["id"] + ": " + (d["cause"] ?? "?") + (d["module"] != null ? " in " + d["module"] : "") + (d["summary"] != null ? Environment.NewLine + "  " + d["summary"] : ""));
        return Cli.Ok;
    }

    internal static List<string> MaskedLines(string home,IEnumerable<string> lines,int most) {
        var privacy = new DiagnosticPrivacy(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile),Environment.UserName,Environment.MachineName);
        string root = (home ?? "").TrimEnd('\\');
        var kept = new List<string>();
        foreach (string line in lines.Take(most)) {
            string s = line ?? "";
            if (root.Length > 3) s = Regex.Replace(s,Regex.Escape(root),"%COROQ%",RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
            s = Product.Shown(privacy.Line(s));
            kept.Add(AgentStore.Bounded(s));
        }
        return kept;
    }
    internal static string LogFile(string home,string source) { return Path.Combine(home,source == "engine" ? "engine.log" : "launcher.log"); }
    static int Logs(Cli.Request r,string home) {
        string source = r.LogSource ?? "launcher", file = LogFile(home,source);
        string text;
        try { text = Confined.ReadRootFile(home,Path.GetFileName(file),64L << 20); }
        catch (IOException) { return Cli.Fail(Cli.Refused,"outside_root","the log is not a plain file of the Coroq folder"); }
        var all = text == null ? new List<string>() : text.Replace("\r\n","\n").TrimEnd('\n').Split('\n').ToList();
        if (text != null && text.Length == 0) all.Clear();
        int skip = Math.Max(0,all.Count - r.Tail);
        var lines = MaskedLines(home,all.Skip(skip),r.Tail);
        var said = new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","logs"}, {"source",source}, {"file",AgentStore.Masked(home,file)}, {"lines",lines},
            {"truncated",skip > 0}, {"exists",text != null} };
        Cli.Say("result",said,lines.Count == 0 ? "The " + source + " log is empty." : String.Join(Environment.NewLine,lines));
        return Cli.Ok;
    }

    internal static string History(string home,Preferences prefs) { return PlayerProfiles.HistoryOf(prefs,home); }
    static readonly Regex SaveWord = new Regex(@"^save:([A-Za-z0-9][A-Za-z0-9_.-]{0,79})$",RegexOptions.CultureInvariant);
    internal static bool IsSave(string id) { return id != null && SaveWord.IsMatch(id) && !id.Contains(".."); }
    internal static string SaveId(Snapshot s) { return "save:" + Path.GetFileNameWithoutExtension(s.Path); }
    internal static Dictionary<string,object> SaveJson(Snapshot s) {
        var info = s.Info ?? new Manifest();
        long bytes = 0;
        try { bytes = new FileInfo(s.Path).Length; } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        return new Dictionary<string,object> { {"id",SaveId(s)}, {"at",info.created_at}, {"reason",info.reason}, {"label",AgentStore.Bounded(info.label)},
            {"save",AgentStore.Bounded(info.save_label)}, {"progress",info.save_progress}, {"files",info.files != null ? info.files.Count : 0}, {"bytes",bytes}, {"damaged",s.Damaged} };
    }
    static int SavesList(Cli.Request r,string home,Preferences prefs) {
        var g = CliInfo.Game(prefs,r.Game);
        if (g == null) return NoGame(r.Game);
        string history = History(home,prefs);
        var all = Archives.History(history);
        foreach (var s in all) {
            var d = SaveJson(s);
            Cli.Say("save",d,d["id"] + "  " + d["at"] + "  " + d["reason"] + (d["save"] != null ? "  " + d["save"] : "") + "  " + d["files"] + " file(s)" + (s.Damaged ? "  DAMAGED" : ""));
        }
        int slots = 0;
        try { slots = SaveFiles.List(prefs.ActiveData).Count; } catch (Exception e) { if (!(Diagnostics.Unavailable(e) || e is Problem)) throw; }
        Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","saves"}, {"game",g.Title}, {"snapshots",all.Count}, {"slots",slots},
            {"history",AgentStore.Masked(home,history)} },all.Count + " snapshot(s) of the saves, " + slots + " save slot(s) now.");
        return Cli.Ok;
    }

    internal static List<string> ModNames(Preferences prefs) { return prefs.mods ?? new List<string>(); }
    internal static Func<string[]> ModFolders = () => Mods.Folders();
    static int ModsList(Preferences prefs) {
        var enabled = ModNames(prefs);
        var rows = Mods.Rows(enabled,Mods.Scan(ModFolders()));
        foreach (var row in rows) {
            bool on = row.Order > 0;
            Cli.Say("mod",new Dictionary<string,object> { {"name",row.Name}, {"enabled",on}, {"order",on ? (object)row.Order : null}, {"kind","dll"}, {"found",row.File != null},
                {"legacy",row.File != null && row.File.Legacy} },(on ? "[on]  " : "[off] ") + row.Name + (row.File == null ? "  (file missing)" : ""));
        }
        var own = prefs.library.Where(x => x != null && x.ownMods).Select(x => x.Title).ToList();
        Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","mods"}, {"mods",rows.Count}, {"enabled",rows.Count(x => x.Order > 0)}, {"own_lists",own} },
            rows.Count + " mod(s), " + rows.Count(x => x.Order > 0) + " on." + (own.Count > 0 ? " Games with their own list: " + String.Join(", ",own) + "." : ""));
        return Cli.Ok;
    }

    internal static Dictionary<string,object> ShaderJson(Preferences prefs,GameEntry g,int n) {
        return new Dictionary<string,object> { {"number",n}, {"title",g.Title}, {"console",g.console ?? prefs.console ?? "series-x"},
            {"shaders",g.shaders == "ready" ? (g.PartlyPrepared ? "partial" : "ready") : g.shaders ?? "never"}, {"prepared",g.prepared}, {"pipelines",g.pipelines},
            {"complete_left",g.fullChecked ? (object)g.fullLeft : null}, {"prep_incomplete",Shell.PrepIncomplete(g)} };
    }
    internal static long FolderBytes(string folder) {
        long total = 0;
        try {
            if (!Directory.Exists(folder)) return 0;
            foreach (var f in new DirectoryInfo(folder).EnumerateFiles("*",SearchOption.AllDirectories)) total += f.Length;
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        return total;
    }
    static int ShadersStatus(Cli.Request r,string home,Preferences prefs) {
        GameEntry only = null;
        if (r.Game != null) { only = CliInfo.Game(prefs,r.Game); if (only == null) return NoGame(r.Game); }
        int n = 0, shown = 0;
        var consoles = new Dictionary<string,long>();
        foreach (var g in prefs.library) {
            n++;
            if (g == null || (only != null && g != only)) continue;
            var d = ShaderJson(prefs,g,n);
            string console = (string)d["console"];
            if (!consoles.ContainsKey(console)) consoles[console] = FolderBytes(Engine.CacheFor(prefs.ActiveCache,console));
            d["cache_mb"] = consoles[console] >> 20;
            shown++;
            Cli.Say("shaders",d,n + "  " + g.Title + "  " + d["shaders"] + " (" + g.prepared + "/" + g.pipelines + ")  cache " + SizeWords(consoles[console]) + " (" + console + ")");
        }
        Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","shaders"}, {"games",shown}, {"cache",AgentStore.Masked(home,prefs.ActiveCache)},
            {"cache_mb",FolderBytes(prefs.ActiveCache) >> 20} },null);
        return Cli.Ok;
    }

    internal static string KeysFile(string home,GameEntry g) { return OverlayKey.PathIn(g != null ? CliInfo.TitleHome(home,g) : home); }
    internal static string KeysText(string home,string keysHome) {
        if (Files.Names.Equals(keysHome.TrimEnd('\\'),home.TrimEnd('\\'))) return Confined.ReadRootFile(home,OverlayKey.FileName,GameMenu.ShareMostBytes);
        return Confined.ReadText(home,OverlayKey.PathIn(keysHome),GameMenu.ShareMostBytes);
    }
    internal static Dictionary<string,object> KeysJson(string text) {
        var sections = new Dictionary<string,object>();
        Dictionary<string,object> at = null;
        foreach (string raw in (text ?? "").Replace("\r","").Split('\n')) {
            string line = raw.Trim();
            if (line.Length == 0 || line.StartsWith("#",StringComparison.Ordinal)) continue;
            if (line.StartsWith("[",StringComparison.Ordinal) && line.EndsWith("]",StringComparison.Ordinal)) {
                string name = line.Substring(1,line.Length - 2).Trim();
                at = sections.Get(name) as Dictionary<string,object>;
                if (at == null) { at = new Dictionary<string,object>(); sections[name] = at; }
                continue;
            }
            int eq = line.IndexOf('=');
            if (at == null || eq <= 0) continue;
            string key = line.Substring(0,eq).Trim(), value = line.Substring(eq + 1).Trim();
            int hash = value.StartsWith("\"",StringComparison.Ordinal) ? value.IndexOf('#',Math.Max(1,value.LastIndexOf('"'))) : value.IndexOf('#');
            if (hash > 0) value = value.Substring(0,hash).Trim();
            at[key] = TomlValue(value);
        }
        return sections;
    }
    static object TomlValue(string v) {
        if (v.Length >= 2 && v.StartsWith("\"",StringComparison.Ordinal) && v.EndsWith("\"",StringComparison.Ordinal)) return v.Substring(1,v.Length - 2).Replace("\\\"","\"").Replace("\\\\","\\");
        if (v == "true") return true;
        if (v == "false") return false;
        int i; double d;
        if (Int32.TryParse(v,NumberStyles.AllowLeadingSign,CultureInfo.InvariantCulture,out i)) return i;
        if (Double.TryParse(v,NumberStyles.Float,CultureInfo.InvariantCulture,out d)) return d;
        return v;
    }
    static int ControlsExport(Cli.Request r,string home,Preferences prefs) {
        var g = prefs.library.Count == 1 ? prefs.library[0] : null;
        string file = KeysFile(home,g);
        if (g == null || !Confined.FileExists(home,file)) { g = null; file = KeysFile(home,null); }
        string text;
        try { text = KeysText(home,g != null ? CliInfo.TitleHome(home,g) : home); }
        catch (InvalidDataException) { return Cli.Fail(Cli.Refused,"too_large","the key file is larger than 256 KB"); }
        string shared = GameMenu.ExportKeys(text ?? "",Product.Version);
        var said = new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","controls"}, {"game",g != null ? g.Title : null}, {"file",AgentStore.Masked(home,file)},
            {"bindings",KeysJson(shared)}, {"entries",GameMenu.SharedEntries(shared)} };
        Cli.Say("result",said,shared.TrimEnd());
        return Cli.Ok;
    }

    internal static string EngineWords() {
        try {
            string note = Path.Combine(Engine.Folder,"COMMIT.txt");
            if (File.Exists(note)) {
                var words = File.ReadAllText(note).Split(new[]{' ','\t','\r','\n'},StringSplitOptions.RemoveEmptyEntries);
                if (words.Length > 0 && Regex.IsMatch(words[0],"^[0-9a-f]{7,40}$"))
                    return words[0].Substring(0,Math.Min(8,words[0].Length));
            }
            var build = Product.Build();
            if (build != null && !String.IsNullOrEmpty(build.revision)) return build.revision.Substring(0,Math.Min(8,build.revision.Length));
            if (build != null && !String.IsNullOrEmpty(build.patched_tree)) return build.patched_tree.Substring(0,Math.Min(12,build.patched_tree.Length));
        } catch (Exception e) { if (!(Diagnostics.Unavailable(e) || e is ArgumentException || e is InvalidOperationException)) throw; }
        return null;
    }
    internal static string Channel(Preferences prefs) { return Product.Tester ? "testers" : Preferences.PreviewChannel(prefs.channel) ? "preview" : "stable"; }
    static int Version(string home,Preferences prefs) {
        var said = new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","version"}, {"version",Product.Version}, {"channel",Channel(prefs)},
            {"engine_version",EngineWords()}, {"cli_schema",Cli.Schema} };
        Cli.Say("result",said,"Coroq " + Product.Version + " · " + Channel(prefs) + (said["engine_version"] != null ? " · engine " + said["engine_version"] : ""));
        return Cli.Ok;
    }

    internal static Func<string,bool> OpenProbe;
    internal static string FolderOf(string target,string home,Preferences prefs) {
        switch (target) {
            case "data": case "logs": return home;
            case "captures": return Shell.ScreenshotsFolder();
            case "saves": return prefs.ActiveData;
            default: return prefs.ActiveCache;
        }
    }
    static int Open(Cli.Request r,string home,Preferences prefs) {
        string folder = FolderOf(r.Words[0],home,prefs);
        if (String.IsNullOrEmpty(folder) || !Directory.Exists(folder)) return Cli.Fail(Cli.NoGame,"not_found","the folder is not there yet: " + Product.Shown(folder ?? "?"));
        bool opened;
        if (OpenProbe != null) opened = OpenProbe(folder);
        else {
            try { using (System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("explorer.exe","\"" + folder + "\"") { UseShellExecute = false })) {} opened = true; }
            catch (Exception e) { if (!(e is System.ComponentModel.Win32Exception || e is InvalidOperationException)) throw; opened = false; }
        }
        if (!opened) return Cli.Fail(Cli.Failed,null,"Explorer did not open " + Product.Shown(folder));
        Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","open"}, {"target",r.Words[0]}, {"folder",Product.Shown(folder)} },"Opened " + Product.Shown(folder) + ".");
        return Cli.Ok;
    }
}
}
