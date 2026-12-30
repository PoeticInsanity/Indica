// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading.Tasks;

namespace Coroq {
internal enum CheckGroup { Pc, Game }
internal enum CheckFix { None, Repair, PrepareShaders, Exclude, PageFile, FreeSpace, PagingDrive, OpenCache, OpenGame, WindowsUpdate, PowerSettings, GameMode }

internal sealed class MemoryRoom {
    internal long Need, Free;
    internal bool Short, PageFileFixed;
}

internal sealed class ReadyFacts {
    internal Locale Words;
    internal Func<long,string> Size;
    internal DateTime Today;
    internal Hardware Pc;
    internal PcFacts Facts;
    internal EngineOs Os;
    internal GpuPref Choice;
    internal string EngineExe, EngineProblem, RepairWord, RepairWhy, Cache, SystemDrive, GamePath, Folder, ShaderWord;
    internal long? CacheFree, SystemFree;
    internal bool? Scheduling;
    internal int? SchedulingMode;
    internal bool AslrOff, Unmeasured, Excluded, PageFileFixed, Repairing, ScreenElsewhere;
    internal HardwareCheck Commit, DriverCache;
    internal string[] Running = new string[0];
    internal GameFolder.Contents Files;
    internal DefenderState? Antivirus;
    internal ShaderState Shaders;

    static string FolderOf(string path) {
        try { return String.IsNullOrEmpty(path) ? null : Path.GetDirectoryName(path); }
        catch (ArgumentException) { return null; }
    }
    internal static ReadyFacts Read(Hardware pc,PcFacts facts,Locale words,Func<long,string> size,string cache,string capabilities,string game,DateTime? lastPlayed = null) {
        var f = new ReadyFacts { Words = words, Size = size, Today = DateTime.Now, Pc = pc, Facts = facts, Cache = cache, GamePath = game, Folder = FolderOf(game),
            EngineExe = Product.EngineIn(Engine.Folder), SystemDrive = (Environment.GetEnvironmentVariable("SystemDrive") ?? "C:").TrimEnd('\\') };
        f.CacheFree = Requirements.FreeBytes(cache);
        var system = Requirements.DriveSpace(f.SystemDrive + "\\");
        f.SystemFree = system == null ? null : (long?)system[0];
        f.Os = EngineOs.Read(capabilities);
        f.ScreenElsewhere = ConfigReasons.ScreenElsewhere(FrameGen.Read(capabilities)) && !EngineOffer.Stale(File.GetLastWriteTimeUtc(capabilities),lastPlayed);
        f.Choice = GpuPreference.Read(f.EngineExe);
        f.AslrOff = AslrPolicy.SystemDisabled();
        f.Scheduling = Requirements.HagsSetting(Requirements.WindowsBuildNow());
        try { f.SchedulingMode = PcReadiness.Dword(Microsoft.Win32.Registry.LocalMachine,@"SYSTEM\CurrentControlSet\Control\GraphicsDrivers","HwSchMode"); }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        if (facts != null) f.Running = PcReadiness.Running();
        f.Files = GameFolder.Inspect(GameFolder.RootOf(game));
        return f;
    }
    internal static ReadyFacts Sample(Hardware pc,Locale words,Func<long,string> size,string cache,string engine) {
        return new ReadyFacts { Words = words, Size = size, Today = DateTime.Now, Pc = pc, Facts = PcFacts.Sample(), Cache = cache, EngineExe = engine, SystemDrive = "C:",
            Folder = @"C:\XboxGames\Game\Content", CacheFree = 412L << 30, SystemFree = 180L << 30, Files = new GameFolder.Contents { TtpfLength = GameFolder.TtpfBytes } };
    }
}

internal static class ReadyChecks {
    static readonly Dictionary<string,string> Anchors = new Dictionary<string,string> {
        {"cpuFeatures","cpu"}, {"ramSpeed","ram"}, {"ramSticks","ram"}, {"memoryIntegrity","windows"}, {"tdr","driver"}, {"gameDrive","disk"}, {"cacheDrive","disk"} };
    const int ShownImports = 8;
    const string UploadHeap = "gpu_upload_heap", HeapInPlace = "graphics_heap_in_place";

    internal static List<HardwareCheck> Rows(ReadyFacts f) {
        var rows = Pc(f);
        foreach (var row in Game(f)) { row.Group = CheckGroup.Game; rows.Add(row); }
        foreach (var row in rows) row.Fix = FixOf(row,f);
        return rows;
    }
    internal static Func<string> EngineProbe;
    internal static string EngineProblem(Locale l) {
        if (EngineProbe != null) return EngineProbe();
        try {
            if (!File.Exists(Product.EngineIn(Coroq.Engine.Folder))) return l.T("engineMissing");
            Coroq.Engine.Check(Coroq.Engine.Folder);
            return null;
        } catch (Problem p) { return l.Error(p); }
        catch (Exception e) { if (Diagnostics.Unavailable(e)) return l.Error(e); throw; }
    }
    static HardwareCheck Row(string key,string glyph,string label,string value,CheckState state,string advice = null) {
        return new HardwareCheck { Key = key, Glyph = glyph, Label = label, Value = value, State = state, Advice = advice };
    }

    static List<HardwareCheck> Pc(ReadyFacts f) {
        var l = f.Words;
        var rows = Requirements.Checks(f.Pc,l,f.Today,f.CacheFree,f.Cache,f.Size,f.EngineExe,f.Os != null && f.Os.Checks.Count > 0 ? f.Os.Checks : null,f.Choice);
        if (AslrPolicy.Check && f.AslrOff) rows.Insert(0,AslrPolicy.Row(l,AslrPolicy.Force));
        var system = Requirements.SystemDiskCheck(f.SystemFree,f.SystemDrive,l,f.Size);
        string cacheDrive = (Path.GetPathRoot(f.Cache ?? "") ?? "").TrimEnd('\\');
        bool said = String.Equals(cacheDrive,f.SystemDrive,StringComparison.OrdinalIgnoreCase) && rows.Any(c => c.Key == "disk" && c.State != CheckState.Ok);
        if (system != null && !said) rows.Add(system);
        if (f.Unmeasured && !f.SystemFree.HasValue) rows.Add(Row("systemDisk","\uEDA2",l.T("checkSystemDisk"),l.T("unknown"),CheckState.Unknown));
        if (f.DriverCache != null) rows.Add(f.DriverCache);
        bool dlss = GeneratesWithDlss(f);
        if (f.Os == null) {
            if (dlss && f.Scheduling == false) rows.Add(Row("hags",Shell.GlyphOf(0xE7F4),l.T("checkHags"),l.T("hagsOffSetting"),CheckState.Warn,l.T("adviceHags")));
        } else Engine(rows,f,dlss);
        ThisPc(rows,f,dlss);
        var antivirus = Antivirus(f);
        if (antivirus != null) rows.Add(antivirus);
        return rows;
    }
    static bool GeneratesWithDlss(ReadyFacts f) { var card = f.Pc == null ? null : f.Pc.Preferred; return card != null && card.Rtx; }
    static void Engine(List<HardwareCheck> rows,ReadyFacts f,bool dlss) {
        var os = f.Os; var l = f.Words;
        string imports = os.MissingImports.Count == 0 ? null
            : l.T("missingImports",l.Series(os.MissingImports.Take(ShownImports).Concat(os.MissingImports.Skip(ShownImports).Take(1).Select(more => "…"))));
        if (os.Supported == false || os.Unsupported)
            rows.Add(Row("preflight",Shell.GlyphOf(0xE7BA),l.T("checkPreflight"),l.T("preflightRefused"),CheckState.Fail,
                (StopWords.Why(l,os.UnsupportedReason) ?? os.UnsupportedReason ?? l.T("adviceWindowsOld")) + (imports == null ? "" : "\n" + imports)));
        else if (imports != null)
            rows.Add(Row("preflight",Shell.GlyphOf(0xE7BA),l.T("checkPreflight"),l.T("importsMissing",os.MissingImports.Count),CheckState.Warn,imports));
        if (dlss && os.Hags == false && os.HagsSupported != false) rows.Add(Row("hags",Shell.GlyphOf(0xE7F4),l.T("checkHags"),l.T("hagsOff"),CheckState.Warn,l.T("adviceHags")));
        if (WritesLater(f)) rows.Insert(rows.FindLastIndex(c => c.Key == "windows") + 1,
            Row("windows11",Shell.GlyphOf(0xE770),l.T("checkWindows11"),l.T("windows11Later"),CheckState.Ok));
    }
    static bool WritesLater(ReadyFacts f) {
        var os = f.Os; var card = f.Pc == null ? null : f.Pc.Preferred;
        int build;
        bool windows10 = f.Pc != null && Int32.TryParse(f.Pc.Build,out build) ? build < Requirements.Windows11Build : os.Windows11 == false, inPlace;
        if (!windows10 || !os.Missing.Any(m => m.Key == UploadHeap) || os.Checks.TryGetValue(HeapInPlace,out inPlace) && inPlace) return false;
        return card == null || card.uma != true && card.Rebar != false;
    }
    static void ThisPc(List<HardwareCheck> rows,ReadyFacts f,bool dlss) {
        if (f.Facts == null) return;
        var l = f.Words;
        var rebar = rows.FirstOrDefault(c => c.Key == "rebar" && c.State == CheckState.Warn && c.Value == l.T("rebarOff"));
        if (rebar != null) rebar.Advice = PcReadiness.RebarAdvice(f.Pc,f.Facts,l);
        foreach (var row in PcReadiness.Rows(f.Facts,l,f.Folder,f.Cache,f.Running)) {
            string anchor;
            int at = Anchors.TryGetValue(row.Key,out anchor) ? rows.FindLastIndex(c => c.Key == anchor) : -1;
            if (at >= 0) rows.Insert(at + 1,row); else rows.Add(row);
        }
        var twin = f.ScreenElsewhere ? PcReadiness.TwinScreen(f.Pc,f.Facts,l) : null;
        if (twin != null) rows.Add(twin);
        if (dlss) PcReadiness.Hags(rows,f.Facts.Hags,f.SchedulingMode,l);
    }
    static HardwareCheck Antivirus(ReadyFacts f) {
        if (!f.Antivirus.HasValue) return null;
        var l = f.Words;
        var row = Row("antivirus","\uE72E",l.T("checkAntivirus"),l.T("defenderUnknown"),CheckState.Unknown);
        if (f.Antivirus == DefenderState.Inactive) row.Value = l.T("defenderOff");
        else if (f.Antivirus == DefenderState.Active) {
            row.Value = l.T(f.Excluded ? "antivirusExcluded" : "antivirusScans");
            row.State = f.Excluded ? CheckState.Ok : CheckState.Warn;
            row.Advice = f.Excluded ? null : l.T("defenderHint");
        }
        return row;
    }

    static List<HardwareCheck> Game(ReadyFacts f) {
        var l = f.Words;
        var rows = GameFolder.Rows(f.Files,l);
        if (f.Files != null && f.Files.Lacking.Count == 0) rows.Insert(0,Row("gameFiles","\uE8B7",l.T("checkGameFiles"),l.T("gameFilesFound"),CheckState.Ok));
        rows.Add(Row("engineFiles","\uE90F",l.T("checkEngineFiles"),f.RepairWord ?? l.T(f.EngineProblem != null ? "engineFilesMissing" : "filesComplete"),
            f.Repairing ? CheckState.Unknown : f.EngineProblem != null ? CheckState.Fail : f.RepairWord != null ? CheckState.Warn : CheckState.Ok,f.RepairWhy ?? f.EngineProblem));
        if (f.Shaders != null) rows.Add(Row("shaders","\uE945",l.T("warmup"),f.ShaderWord,Shaders(f.Shaders)));
        if (f.Commit != null) rows.Add(f.Commit);
        else if (f.Unmeasured) rows.Add(Row("commit","\uE964",l.T("checkCommit"),l.T("unknown"),CheckState.Unknown));
        return rows;
    }
    static CheckState Shaders(ShaderState s) {
        if (s.EssentialReady) return CheckState.Ok;
        return s.Phase == ShaderPhase.Unavailable || s.Phase == ShaderPhase.Preparing || s.Phase == ShaderPhase.Queued ? CheckState.Unknown : CheckState.Warn;
    }

    static CheckFix FixOf(HardwareCheck row,ReadyFacts f) {
        if (row.State == CheckState.Ok || row.State == CheckState.Unknown) return CheckFix.None;
        switch (row.Key) {
            case "engineFiles": return CheckFix.Repair;
            case "shaders": return f.Shaders.Offers(ShaderAct.Prepare) || f.Shaders.Offers(ShaderAct.Resume) || f.Shaders.Offers(ShaderAct.Retry) ? CheckFix.PrepareShaders : CheckFix.None;
            case "antivirus": return CheckFix.Exclude;
            case "commit": case CommitAdvice.LargeFile: return row.ByWindows ? row.Fix : f.PageFileFixed ? CheckFix.PageFile : CheckFix.None;
            case "disk": return CheckFix.OpenCache;
            case "gameFiles": return CheckFix.OpenGame;
            case "windows": return CheckFix.WindowsUpdate;
            case "power": return row.Value == f.Words.T("powerMode") ? CheckFix.PowerSettings : CheckFix.None;
            case "gameMode": return CheckFix.GameMode;
            default: return CheckFix.None;
        }
    }

    internal const int MostMain = 5, LeastMain = 4;
    static readonly string[] Optional = { "shaders", "antivirus" };
    static readonly string[] Always = { "commit", "engineFiles", "vram", "gameFiles", "driver", "disk" };
    internal static List<HardwareCheck> Shortlist(List<HardwareCheck> rows) {
        var said = rows.Where(c => !Optional.Contains(c.Key)).ToList();
        var main = said.Where(c => c.State == CheckState.Fail).Concat(said.Where(c => c.State == CheckState.Warn)).Take(MostMain).ToList();
        foreach (string key in Always) {
            if (main.Count >= LeastMain) break;
            var row = said.FirstOrDefault(c => c.Key == key);
            if (row != null && !main.Contains(row)) main.Add(row);
        }
        return main;
    }
}

internal sealed partial class Shell {
    internal event Action ChecksChanged;
    void SayChecks() { if (ChecksChanged != null) ChecksChanged(); }

    internal List<HardwareCheck> ChecksOf(GameEntry g) { return ReadyChecks.Rows(ReadyNow(g,false)); }
    List<HardwareCheck> HardwareChecks(bool unmeasured = false) { return ReadyChecks.Rows(ReadyNow(CheckedGame,unmeasured && !demo)); }

    Func<ReadyFacts> ReadyReader(GameEntry g) {
        if (demo) return () => ReadyFacts.Sample(hardware,locale,Size,CheckedCache,EnginePath);
        var pc = hardware; var facts = pcFacts; var words = locale;
        string cache = prefs.ActiveCache, capabilities = CapabilitiesPath, path = g == null ? null : g.path;
        var last = Library.Recent(prefs.library); var played = last == null ? null : last.LastPlayed;
        return () => ReadyFacts.Read(pc,facts,words,Size,cache,capabilities,path,played);
    }
    void ChecksLater(GameEntry g,Action<List<HardwareCheck>> then) {
        Task.Run(ReadyReader(g)).ContinueWith(t => Dispatcher.BeginInvoke(new Action(delegate { then(t.IsFaulted ? null : ReadyChecks.Rows(ReadyWith(t.Result,g,false))); })));
    }
    ReadyFacts ReadyNow(GameEntry g,bool unmeasured) { return ReadyWith(ReadyReader(g)(),g,unmeasured); }
    ReadyFacts ReadyWith(ReadyFacts f,GameEntry g,bool unmeasured) {
        f.Today = Now; f.Unmeasured = unmeasured;
        if (demo) { f.AslrOff = demoAslrOff; f.Os = demoOs; f.Facts.GameMode = !demoGameModeOff; if (demoMissing || demoCopy) f.Files = null; }
        f.Commit = CommitRow();
        f.PageFileFixed = ReadPageFileNotice() == PageFileNotice.Fixed;
        f.DriverCache = Requirements.DriverShaderCacheCheck(NvidiaPc,demo ? NvGlobalCache.Text(NvGlobalCache.Wanted) : nvGlobal,prefs.nvGlobalCache,locale,Size,NvGlobalSwitchPath,NvRepairPath);
        f.Antivirus = DefenderNow();
        f.Excluded = DefenderExcluded;
        f.EngineProblem = EngineProblemNow();
        f.Repairing = repairs.Busy;
        f.RepairWord = repairs.Busy || repairs.Broken ? RepairWord(repairs) : null;
        f.RepairWhy = !repairs.Busy && repairs.Broken ? repairs.Why : null;
        if (g != null) { f.Shaders = ShadersOf(g); f.ShaderWord = ShaderRow(f.Shaders); }
        return f;
    }

    internal string FixWord(HardwareCheck c) {
        switch (c == null ? CheckFix.None : c.Fix) {
            case CheckFix.Repair: return T("repair");
            case CheckFix.PrepareShaders: return T("prepareShaders");
            case CheckFix.Exclude: return T("fixExclude");
            case CheckFix.PageFile: return T("pageFileRestore");
            case CheckFix.FreeSpace: return T("fixFreeSpace");
            case CheckFix.PagingDrive: return T("diagPerformanceOptions");
            case CheckFix.OpenCache: case CheckFix.OpenGame: return T("diagOpenLocation");
            case CheckFix.WindowsUpdate: return T("diagWindowsUpdate");
            case CheckFix.PowerSettings: return T("fixPowerSettings");
            case CheckFix.GameMode: return T("fixGameMode");
            default: return null;
        }
    }
    internal void FixCheck(HardwareCheck c,GameEntry g) {
        if (demo || c == null) return;
        switch (c.Fix) {
            case CheckFix.Repair: RepairEngine(); break;
            case CheckFix.PrepareShaders: FixShaders(g); break;
            case CheckFix.Exclude: DefenderChange(true,SayChecks); break;
            case CheckFix.PageFile: LetWindowsManagePageFile(); break;
            case CheckFix.FreeSpace: Open(StoragePage); break;
            case CheckFix.PagingDrive: Open(PerformanceOptions); break;
            case CheckFix.OpenCache: Reveal(Directory.Exists(prefs.ActiveCache) ? prefs.ActiveCache : Path.GetPathRoot(prefs.ActiveCache)); break;
            case CheckFix.OpenGame: if (g != null) Reveal(Path.GetDirectoryName(g.path)); break;
            case CheckFix.WindowsUpdate: Open("ms-settings:windowsupdate"); break;
            case CheckFix.PowerSettings: Open("ms-settings:powersleep"); break;
            case CheckFix.GameMode: Open("ms-settings:gaming-gamemode"); break;
        }
    }
    void FixShaders(GameEntry g) {
        if (g == null) return;
        var now = ShadersOf(g);
        DoShaders(g,now.Offers(ShaderAct.Retry) ? ShaderAct.Retry : now.Offers(ShaderAct.Resume) ? ShaderAct.Resume : ShaderAct.Prepare);
    }
    internal void LetWindowsManagePageFile() { RestorePageFile(SayChecks); }
    internal const string StoragePage = "ms-settings:storagesense";
    internal static string PerformanceOptions { get { return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.System),"SystemPropertiesPerformance.exe"); } }

    internal MemoryRoom RoomForSession() {
        if (demo) return new MemoryRoom { Need = CommitAdvice.SessionBytes, Free = 52L << 30 };
        var entries = Requirements.PagingFiles();
        long? room = CommitAdvice.RoomNow(entries);
        if (!room.HasValue) return null;
        bool chosen = CommitAdvice.Chosen(entries);
        return new MemoryRoom { Need = CommitAdvice.SessionBytes, Free = room.Value, PageFileFixed = chosen, Short = chosen && CommitAdvice.Short(room) };
    }
}
}
