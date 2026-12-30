// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class PcGameChecks {
    const long G = 1L << 30;
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("readyChecks: " + what); }

    static ReadyFacts Well(Locale l) {
        var f = ReadyFacts.Sample(Hardware.Sample(),l,n => (n >> 30) + " GB",@"C:\cache",@"C:\Coroq\native\coroq-engine.exe");
        f.Today = new DateTime(2026,12,22);
        f.Commit = CommitAdvice.Check(64 * G,96 * G,80 * G,new[]{@"C:\pagefile.sys 32768 32768"},l);
        f.Antivirus = DefenderState.Active; f.Excluded = true;
        f.Shaders = ShaderState.Of(new ShaderFacts { Game = new GameEntry { shaders = "ready", prepared = 100, pipelines = 100 }, Available = true });
        f.ShaderWord = l.T("shadersFit");
        return f;
    }
    static List<HardwareCheck> With(Locale l,Action<ReadyFacts> change) { var f = Well(l); change(f); return ReadyChecks.Rows(f); }
    static HardwareCheck One(List<HardwareCheck> rows,string key) { return rows.Single(c => c.Key == key); }

    internal static void Table() {
        var l = new Locale("en");
        var well = ReadyChecks.Rows(Well(l));
        var bad = well.Where(c => c.State != CheckState.Ok || c.Fix != CheckFix.None).Select(c => c.Key + " " + c.State + " " + c.Fix).ToList();
        Need(bad.Count == 0,"a PC in order: " + String.Join(", ",bad));
        Need(well.Where(c => c.Group == CheckGroup.Game).Select(c => c.Key).SequenceEqual(new[]{ "gameFiles","engineFiles","shaders","commit" }),"the rows of the game: "
            + String.Join(",",well.Where(c => c.Group == CheckGroup.Game).Select(c => c.Key)));
        Need(new[]{ "gpu","driver","vram","rebar","dxr","windows","ram","cpu","disk","antivirus" }.All(k => One(well,k).Group == CheckGroup.Pc),"the rows of the PC");
        Need(well.Select(c => c.Key).Distinct().Count() == well.Count,"a row twice");
        Need(ReadyChecks.Shortlist(well).Select(c => c.Key).SequenceEqual(new[]{ "commit","engineFiles","vram","gameFiles" }),"four rows when all is well: " + String.Join(",",ReadyChecks.Shortlist(well).Select(c => c.Key)));

        Action<string,string,CheckState,CheckFix,Action<ReadyFacts>> row = (what,key,state,fix,change) => {
            var c = One(With(l,change),key);
            Need(c.State == state && c.Fix == fix,what + ": " + c.State + ", " + c.Fix);
            Need(c.Value.Length > 0 && (state == CheckState.Ok || state == CheckState.Unknown || key == "engineFiles" || key == "shaders" || !String.IsNullOrEmpty(c.Advice)),what + ": its words");
        };
        row("a damaged engine","engineFiles",CheckState.Fail,CheckFix.Repair,f => f.EngineProblem = "coroq-engine.exe is missing");
        row("the cache scanned","antivirus",CheckState.Warn,CheckFix.Exclude,f => f.Excluded = false);
        row("another antivirus","antivirus",CheckState.Unknown,CheckFix.None,f => f.Antivirus = DefenderState.Inactive);
        row("little space for the cache","disk",CheckState.Warn,CheckFix.OpenCache,f => f.CacheFree = 5 * G);
        row("an old Windows","windows",CheckState.Fail,CheckFix.WindowsUpdate,f => f.Pc.Build = "19041");
        row("Windows saving power","power",CheckState.Warn,CheckFix.PowerSettings,f => f.Facts.PowerMode = PowerMode.BestEfficiency);
        row("Game Mode off","gameMode",CheckState.Warn,CheckFix.GameMode,f => f.Facts.GameMode = false);
        row("on battery","power",CheckState.Warn,CheckFix.None,f => { f.Facts.PowerMode = PowerMode.EnergySaver; f.Facts.OnBattery = true; });
        row("game files missing","gameFiles",CheckState.Fail,CheckFix.OpenGame,f => f.Files.Missing.Add("MicrosoftGame.Config"));
        row("the main data file missing","gameFiles",CheckState.Fail,CheckFix.OpenGame,f => f.Files.TtpfLength = null);
        row("the main data file of another version","gameBuild",CheckState.Warn,CheckFix.None,f => f.Files.TtpfLength = G);
        Need(One(With(l,f => f.Files.TtpfLength = G),"gameFiles").State == CheckState.Ok,"another version: its files are there");
        Action<ReadyFacts> small = f => f.Commit = CommitAdvice.Check(16 * G,20 * G,12 * G,new[]{@"C:\pagefile.sys 4096 4096"},l);
        row("little memory, a fixed file","commit",CheckState.Warn,CheckFix.PageFile,f => { small(f); f.PageFileFixed = true; });
        row("little memory, nothing to give back","commit",CheckState.Warn,CheckFix.None,small);
        row("memory not read","commit",CheckState.Unknown,CheckFix.None,f => { f.Commit = null; f.Unmeasured = true; });
        Action<GameEntry,ShaderFacts,CheckState,CheckFix,string> shaders = (g,facts,state,fix,what) => {
            facts.Game = g; facts.Available = true;
            row(what,"shaders",state,fix,f => f.Shaders = ShaderState.Of(facts));
        };
        shaders(new GameEntry(),new ShaderFacts(),CheckState.Warn,CheckFix.PrepareShaders,"never prepared");
        shaders(new GameEntry { prepPaused = true, shaders = "needed", prepared = 10, pipelines = 100 },new ShaderFacts(),CheckState.Warn,CheckFix.PrepareShaders,"paused");
        shaders(new GameEntry(),new ShaderFacts { Running = true, Step = ShaderStep.Compiling, Total = 10 },CheckState.Unknown,CheckFix.None,"being prepared");
        shaders(new GameEntry { shaders = "ready", fullLeft = 40, fullChecked = true, fullWanted = true, pipelines = 10, prepared = 10 },new ShaderFacts { CompleteChosen = true },CheckState.Ok,CheckFix.None,"the rest left");

        var none = With(l,f => { f.Files = null; f.Shaders = null; });
        Need(!none.Any(c => c.Key == "shaders" || c.Key == "gameFiles") && One(none,"engineFiles").State == CheckState.Ok,"before a game is chosen");

        var worst = ReadyChecks.Shortlist(With(l,f => {
            f.EngineProblem = "missing"; f.CacheFree = G; f.Excluded = false; small(f); f.Pc.Build = "19041"; f.Pc.ram = 8 * G; f.Pc.physical = 4; f.Pc.gpus[0].vram = 6 * G; }));
        Need(worst.Count == ReadyChecks.MostMain && worst.Take(3).All(c => c.State == CheckState.Fail) && worst.Skip(3).All(c => c.State == CheckState.Warn),
            "the failing ones first: " + String.Join(", ",worst.Select(c => c.Key + " " + c.State)));
        Need(!worst.Any(c => c.Key == "antivirus" || c.Key == "shaders"),"shaders have their own pane, the exclusion is a choice");

        foreach (string code in Locale.Codes) {
            var other = new Locale(code);
            string figure = CommitAdvice.SessionGiB.ToString(other.Culture);
            var fixedFile = CommitAdvice.Check(16 * G,20 * G,12 * G,new[]{@"C:\pagefile.sys 4096 4096"},other);
            var managed = CommitAdvice.Check(16 * G,20 * G,12 * G,new[]{@"?:\pagefile.sys"},other);
            Need(fixedFile.Value.Contains(figure) && managed.Value.Contains(figure),code + ": one figure for the memory");
            foreach (var c in ReadyChecks.Rows(Well(other))) Need(c.Label.Length > 0 && !c.Label.Contains("{") && !c.Value.Contains("{"),code + ": " + c.Key);
            const string refused = "Windows 10 build 18363.1556 is below 19041, the first build the engine runs on: install the latest Windows updates.";
            Func<string,string> advice = reason => One(With(other,f => f.Os = new EngineOs { Supported = false, UnsupportedReason = reason }),"preflight").Advice;
            Need(advice(refused) == StopWords.Why(other,refused) && advice("a new reason") == "a new reason" && advice(null) == other.T("adviceWindowsOld"),code + ": the engine's refusal: " + advice(refused));
        }
        Console.WriteLine("readyChecks: one builder for this PC and the game, a fix only where one exists, the failing ones first, one figure for the memory");
    }

    static EngineOs Told(int build,bool? inPlace) {
        var checks = new Dictionary<string,object> { {"d3d12_device",true}, {"shader_model_6_6",true}, {"mesh_shaders",true}, {"resource_binding_tier_3",true},
            {"enhanced_barriers",true}, {"gpu_upload_heap",build >= 26080} };
        if (inPlace.HasValue) checks["graphics_heap_in_place"] = inPlace.Value;
        var missing = new System.Collections.ArrayList();
        if (build < 26080) missing.Add(new Dictionary<string,object> { {"id","gpu_upload_heap"}, {"since_build",26080} });
        return EngineOs.From(new Dictionary<string,object> { {"os",new Dictionary<string,object> { {"build",build}, {"windows11",build >= 22000}, {"supported",true},
            {"unsupported",false}, {"checks",checks}, {"missing",missing} }} });
    }
    internal static void Windows10() {
        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            Func<int,Action<ReadyFacts>,List<HardwareCheck>> on = (build,change) => With(l,f => {
                f.Pc.Build = build.ToString(); f.Pc.Release = "22H2"; f.Os = Told(build,null);
                if (change != null) change(f);
            });
            Func<List<HardwareCheck>,HardwareCheck> later = rows => rows.SingleOrDefault(c => c.Key == "windows11");
            foreach (int build in new[]{ 19044,19045,22000,22620,22621,26079,26080,26100 }) {
                string at = code + ", build " + build + ": ";
                var rows = on(build,null);
                var windows = One(rows,"windows");
                Need(windows.State == CheckState.Ok && windows.Advice == null && windows.Fix == CheckFix.None,at + "Windows, " + windows.State + ", " + windows.Fix + ", " + windows.Advice);
                Need(Requirements.Verdict(rows) == CheckState.Ok && Shell.Asking(rows).Count == 0,at + "nothing to look at: " + String.Join(", ",Shell.Asking(rows).Select(c => c.Key)));
                var said = later(rows);
                Need((said != null) == (build < 22000),at + "the line of Windows 11");
                if (said == null) continue;
                Need(said.State == CheckState.Ok && said.Advice == null && said.Fix == CheckFix.None && said.Value == l.T("windows11Later"),at + "an information: " + said.State + ", " + said.Value);
                Need(rows.IndexOf(said) == rows.IndexOf(windows) + 1,at + "under Windows");
                Need(!ReadyChecks.Shortlist(rows).Contains(said),at + "not among the game's rows");
            }
            var old = One(on(19043,null),"windows");
            Need(old.State == CheckState.Fail && old.Fix == CheckFix.WindowsUpdate && old.Advice == l.T("adviceWindowsOld"),code + ": below 19044");
            Need(later(on(19045,f => f.Os = Told(19045,true))) == null,code + ": the driver's way serves");
            Need(later(on(19045,f => f.Os = Told(19045,false))) != null,code + ": the driver's way does not serve");
            Need(later(on(26100,f => f.Os = Told(19045,null))) == null,code + ": Windows 11 installed since the engine ran");
            Need(later(on(19045,f => f.Pc.Build = null)) != null,code + ": the engine's word where Windows does not tell its build");
            Need(later(on(19045,f => f.Pc.Preferred.cpu_visible = 256L << 20)) == null,code + ": without Resizable BAR");
            Need(later(on(19045,f => f.Pc.Preferred.uma = true)) == null,code + ": a chip that shares the PC's memory");
            Func<int,string> rebar = build => One(on(build,f => { f.Pc.Preferred.cpu_visible = null; f.Pc.Preferred.upload_heap = null; f.Os = null; }),"rebar").Advice;
            Need(rebar(26079) == l.T("adviceRebarWindows") && rebar(26080) == l.T("adviceRebarUnknown"),code + ": told from the build the engine asks for");
            Need(!l.T("adviceRebarWindows").Contains("26100"),code + ": one name for that Windows");
        }
        Console.WriteLine("windows10: a green line from 19044 on, direct writes to the card's memory an information, gone where they are made");
    }
}

internal sealed partial class Shell {
    internal static void OneSourceChecks(string root,string home) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("readySource: " + what); };
        string folder = Directory.CreateDirectory(Path.Combine(root,"title-ready")).FullName;
        File.WriteAllText(Path.Combine(folder,"MicrosoftGame.config"),"<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
        File.WriteAllText(Path.Combine(folder,"title.exe"),"stand-in");
        var hw = Hardware.Sample();
        var before = CliInfo.HardwareProbe;
        var defender = DefenderStateProbe; var powerBefore = PowerMode.Probe;
        CliInfo.HardwareProbe = () => hw;
        DefenderStateProbe = () => DefenderState.Unknown;
        try {
            var p = new Preferences { onboarded = true, language = "en" };
            var shell = new Shell(home,p,false) { hardware = hw };
            var g = shell.AddGame(Path.Combine(folder,"title.exe"));
            shell.pcFacts = PcReadiness.Read(hw,new[]{ g.path, p.ActiveCache });
            shell.defenderState = DefenderState.Unknown; shell.defenderReadAt = DateTime.UtcNow;
            var window = shell.ChecksOf(g).Where(c => c.Key != "driverShaderCache").ToList();
            var cli = CliExtras.PcChecks(home,p).Where(c => c.Key != "commonControls").ToList();
            need(window.Select(c => c.Key + " " + c.State).SequenceEqual(cli.Select(c => c.Key + " " + c.State)),"the window and coroq-cli doctor differ: "
                + String.Join(", ",window.Select(c => c.Key + " " + c.State)) + " / " + String.Join(", ",cli.Select(c => c.Key + " " + c.State)));
            need(shell.ChecksOf(null).All(c => c.Key != "shaders" && c.Key != "gameFiles") && shell.ChecksOf(null).Any(c => c.Key == "commit" || c.Key == "engineFiles"),"without a game");
            var watch = System.Diagnostics.Stopwatch.StartNew();
            for (int i = 0; i < 10; i++) shell.ChecksOf(g);
            Console.WriteLine("readySource: the same rows in the window and in coroq-cli, " + (watch.ElapsedMilliseconds / 10) + " ms each time");
            int said = 0;
            shell.ChecksChanged += () => said++;
            shell.SayChecks();
            need(said == 1,"the pages are told");
            var back = new Shell(home,p,false) { hardware = hw };
            back.defenderState = DefenderState.Unknown; back.defenderReadAt = DateTime.UtcNow;
            bool? mode = false; int? power = PowerMode.BestEfficiency;
            PcReadiness.GameModeProbe = () => mode; PowerMode.Probe = () => power;
            back.pcFacts = PcReadiness.Read(hw,new[]{ g.path });
            var disks = back.pcFacts.Seek;
            int told = 0;
            back.ChecksChanged += () => told++;
            Func<string,CheckFix> offered = key => { var c = back.ChecksOf(g).FirstOrDefault(r => r.Key == key); return c == null ? CheckFix.None : c.Fix; };
            Func<int,bool> returns = times => { back.OnActivated(EventArgs.Empty); Pump(() => told == times && !back.choicesReading,5000); Pump(() => false,100); return told == times; };
            need(offered("gameMode") == CheckFix.GameMode,"Game Mode off: " + offered("gameMode"));
            need(returns(0),"back to the window with nothing changed: the pages are left alone");
            mode = true;
            need(returns(1) && back.ChecksOf(g).All(c => c.Key != "gameMode"),"Game Mode turned on in Windows: the row leaves when the window comes back, " + told);
            power = PowerMode.Balanced;
            need(returns(2) && back.pcFacts.PowerMode == PowerMode.Balanced && back.pcFacts.Seek == disks,"another power mode: read again, the rest kept, " + told);
            mode = false;
            need(returns(3) && offered("gameMode") == CheckFix.GameMode,"Game Mode turned off again: the row is back, " + told);
            foreach (CheckFix fix in Enum.GetValues(typeof(CheckFix))) {
                string word = shell.FixWord(new HardwareCheck { Fix = fix });
                need((word == null) == (fix == CheckFix.None) && (word == null || word.Length > 0),"the word of " + fix);
            }
            Func<string,bool> answers = key => { shell.toastHost.Children.Clear(); shell.CheckGameFiles(g); return LogicalTexts(shell.toastHost).Contains(shell.T(key)); };
            need(answers("gameFilesWrong"),"files missing: " + String.Join(" | ",LogicalTexts(shell.toastHost)));
            foreach (string name in GameFolder.Needed) File.WriteAllText(Path.Combine(folder,name),"stand-in");
            need(answers("gameFilesWrong") && LogicalTexts(shell.toastHost).Any(t => t != null && t.Contains(GameFolder.Ttpf)),"the main data file missing: " + String.Join(" | ",LogicalTexts(shell.toastHost)));
            string data = Path.Combine(folder,GameFolder.Ttpf);
            Directory.CreateDirectory(Path.GetDirectoryName(data));
            using (var file = File.Create(data)) file.SetLength(GameFolder.TtpfBytes + 1);
            need(answers("checkGameBuild") && !LogicalTexts(shell.toastHost).Contains(shell.T("gameFilesSound")),"another version: " + String.Join(" | ",LogicalTexts(shell.toastHost)));
            using (var file = File.Create(data)) file.SetLength(GameFolder.TtpfBytes);
            need(answers("gameFilesSound"),"all there: " + String.Join(" | ",LogicalTexts(shell.toastHost)));
            var room = shell.RoomForSession();
            need(room == null || (room.Need == CommitAdvice.SessionBytes && room.Free >= 0 && (!room.Short || room.PageFileFixed)),"the memory of a session");
        } finally { CliInfo.HardwareProbe = before; DefenderStateProbe = defender; PcReadiness.GameModeProbe = null; PowerMode.Probe = powerBefore; }
    }
    internal static void SummaryChecks(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("supportSummary: " + what); };
        UiContext();
        var probe = CopyProbe;
        string copied = null;
        try {
            CopyProbe = text => copied = text;
            string home = Directory.CreateDirectory(Path.Combine(root,"home")).FullName;
            var shell = ShellIn(home,new Preferences { onboarded = true, language = "fr", updateChecks = false });
            shell.hardware = Hardware.Sample(); shell.defenderState = DefenderState.Unknown; shell.defenderReadAt = DateTime.UtcNow;
            need(shell.SummaryText().StartsWith(ProductNames.Product + " " + Product.Version + ", engine ",StringComparison.Ordinal) && !shell.SummaryText().Contains("Last session"),"without a game: " + shell.SummaryText());
            var g = new GameEntry { path = Path.Combine(root,"title","default.exe") };
            shell.prefs.library.Add(g);
            var at = new DateTime(2026,12,20,21,5,0,DateTimeKind.Utc);
            SessionHistory.Add(shell.TitleFolder(g),SessionHistory.Of(at.AddDays(-1),TimeSpan.FromMinutes(90),false,0,true,"series-s",null));
            var crash = SessionHistory.Of(at,TimeSpan.FromSeconds(754),true,unchecked((int)0xC0000005),true,"series-x",null);
            crash.upscaler = "dlss"; crash.fg = "dlssg"; crash.version = "1.2.8";
            SessionHistory.Add(shell.TitleFolder(g),crash);
            string said = shell.SummaryText();
            var lines = said.Split(new[]{"\r\n"},StringSplitOptions.None);
            need(lines.Length == shell.ChecksOf(g).Count() + 2 && !said.Contains("{"),"a line for the version, each check and the last session: " + lines.Length);
            need(lines.Last() == "Last session: 2026-12-20 21:05 UTC, 12 min, stopped with 0xC0000005, series-x, dlss, dlssg, " + ProductNames.Product + " 1.2.8","the last session: " + lines.Last());
            var english = new Locale("en"); var french = new Locale("fr");
            need(said.Contains(english.T("checkEngineFiles")) && !said.Contains(french.T("checkEngineFiles")) && shell.locale.Code == "fr","in English whatever the language of the window: " + said);
            string profile = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
            need(said.IndexOf(profile,StringComparison.OrdinalIgnoreCase) < 0 && !new[]{ Environment.UserName,Environment.MachineName }.Any(n => n.Length > 3 && said.IndexOf(n,StringComparison.OrdinalIgnoreCase) >= 0),"the name of the player or of the PC");
            shell.CopySummary();
            need(copied == said && LogicalTexts(shell.toastHost).Contains(shell.T("summaryCopied")),"copied");
            need(SessionLine(new PastSession { seconds = 40, end = "ended" }) == "Last session: 0 min, ended before the world","a session cut short");
            need(ProgramVersion(Path.Combine(Environment.SystemDirectory,"ping.exe")).StartsWith("1",StringComparison.Ordinal) && ProgramVersion(Path.Combine(home,"none.exe")) == null,"the version of a program");
            need(!String.IsNullOrEmpty(shell.EngineVersion),"the engine's version");
            shell.Close();
        } finally { CopyProbe = probe; }
        Console.WriteLine("supportSummary: the version, the engine, each check and the last session in English, without the name of the player or of the PC; copied with one click");
    }
}
}
