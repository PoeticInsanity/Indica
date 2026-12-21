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
        var f = ReadyFacts.Sample(Hardware.Sample(),l,n => (n >> 30) + " GB",@"D:\cache",@"C:\Coroq\native\coroq-engine.exe");
        f.Today = new DateTime(2026,12,22);
        f.Commit = CommitAdvice.Check(64 * G,96 * G,80 * G,new[]{@"C:\pagefile.sys 32768 32768"},l);
        f.Antivirus = DefenderState.Active; f.Excluded = true;
        f.Shaders = ShaderState.Of(new ShaderFacts { Game = new GameEntry { shaders = "ready", prepared = 100, pipelines = 100 }, Available = true });
        f.ShaderWord = l.T("shadersReady");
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
        Need(ReadyChecks.Shortlist(well).Select(c => c.Key).SequenceEqual(new[]{ "commit","engineFiles","vram" }),"three rows when all is well: " + String.Join(",",ReadyChecks.Shortlist(well).Select(c => c.Key)));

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
        row("game files missing","gameFiles",CheckState.Fail,CheckFix.OpenGame,f => f.Files.Missing.Add("MicrosoftGame.Config"));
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
            Need(fixedFile.Value.Contains(figure) && managed.Value.Contains(figure) && other.T("commitGateBody",CommitAdvice.SessionGiB).Contains(figure),code + ": one figure for the memory");
            foreach (var c in ReadyChecks.Rows(Well(other))) Need(c.Label.Length > 0 && !c.Label.Contains("{") && !c.Value.Contains("{"),code + ": " + c.Key);
        }
        Console.WriteLine("readyChecks: one builder for this PC and the game, a fix only where one exists, the failing ones first, one figure for the memory");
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
        var defender = DefenderStateProbe;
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
            foreach (CheckFix fix in Enum.GetValues(typeof(CheckFix))) {
                string word = shell.FixWord(new HardwareCheck { Fix = fix });
                need((word == null) == (fix == CheckFix.None) && (word == null || word.Length > 0),"the word of " + fix);
            }
            var room = shell.RoomForSession();
            need(room == null || (room.Need == CommitAdvice.SessionBytes && room.Free >= 0 && (!room.Short || room.PageFileFixed)),"the memory of a session");
        } finally { CliInfo.HardwareProbe = before; DefenderStateProbe = defender; }
    }
}
}
