// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed class PresetChoice {
    internal string Id, Name, Line, Note, Warning;
}

internal sealed partial class Shell {
    sealed class PresetBack {
        internal string Game, Before, After, Console, Shaders;
        internal int Prepared;
    }
    PresetBack presetBack;

    GraphicsSettings GraphicsFor(GameEntry game) {
        if (demo) return demoGraphics ?? (demoGraphics = GraphicsSettings.Defaults());
        string path = GraphicsSettings.PathIn(TitleHome(game));
        var g = GraphicsSettings.LoadFile(path);
        SayRefused(path,g);
        return g;
    }
    void SaveFor(GameEntry game,GraphicsSettings g) {
        if (demo) { demoGraphics = g; return; }
        try { g.Save(TitleHome(game),"launcher"); } finally { SharedWritten(); }
    }

    PresetPc PcFor(GraphicsSettings g) {
        var output = OutputOf(g);
        var gpu = SettingsGpu;
        return new PresetPc { Tuned = Tuned, Hardware = hardware, Lines = output == null ? 0 : output[1], Dxr = gpu == null || gpu.Dxr11 };
    }
    PresetPc PcForLaunch(GraphicsSettings g) { return LaunchDefaults.PcFor(g,prefs,hardware,Monitors(),Tuned,current != null ? current.console : null); }
    List<Presets.Preset> PresetFiles() {
        if (demo) return DemoPresets();
        try { return Presets.List(home).Take(Presets.Most).ToList(); }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return new List<Presets.Preset>(); }
    }
    static List<Presets.Preset> DemoPresets() {
        return new List<Presets.Preset> {
            new Presets.Preset { Name = "1440p, evening", File = "1440p, evening.json", Saved = Demo.Clock.AddDays(-1), Hardware = "Demo GPU · 16 GB", Settings = new Dictionary<string,object> {
                {"upscaler","dlss"}, {"dlss_mode","quality"}, {"frame_generation","2x"}, {"reflex","on"}, {"title_settings",new Dictionary<string,object> { {"resolution","2560x1440"} }} } },
            new Presets.Preset { Name = "4K RT", File = "4K RT.json", Saved = Demo.Clock.AddDays(-2), Settings = new Dictionary<string,object> {
                {"upscaler","dlss"}, {"dlss_mode","balanced"}, {"reflex","on"}, {"ray_tracing_mode","dxr"}, {"title_settings",new Dictionary<string,object> { {"resolution","3840x2160"} }} } } };
    }
    List<GraphicsPreset> PresetsFor(PresetPc pc) { return GraphicsPresets.List(PresetFiles(),pc); }
    PresetState PresetStateOf(GraphicsSettings g) {
        var pc = PcFor(g);
        return GraphicsPresets.State(g,PresetsFor(pc),pc);
    }

    string PresetTitle(GraphicsPreset p) { return p.Own ? p.Name : M(p.Label); }
    string PresetNote(GraphicsPreset p,PresetPc pc) {
        string note = GraphicsPresets.NoteOf(p,pc);
        return note == null ? null : M(note);
    }
    string PresetDisplayWarning(GraphicsPreset p,GraphicsSettings g) {
        if (p == null || p.Id != GraphicsPresets.UltrawideMax || !GraphicsPresets.WideShape(p)) return null;
        var screen = GameMonitor(g);
        if (screen == null || screen.Height <= 0) return null;
        return Math.Abs((double)screen.Width / screen.Height - 32.0 / 9.0) <= 0.05 ? null : M("preset.wideWarning");
    }
    string PresetLineOf(GraphicsPreset p,GraphicsSettings g,PresetPc pc) {
        var then = GraphicsPresets.Then(p,g,pc);
        string upscaling = UpscalingWords(then,pc), latency = LatencyWords(then), generation = GenerationWords(then);
        if (p.Line == null) {
            string own = String.Join(", ",new[]{upscaling,OutputWords(then),generation}.Where(x => x != null));
            return own == p.Name ? null : own;
        }
        string line = M(p.Line);
        if (latency == null && line.Contains("{1}")) return upscaling;
        if (p.Plain != null && (!pc.Dxr || then.RayTracingMode == "off")) line = M(p.Plain);
        return GameMenu.Format(line,upscaling,latency);
    }
    string UpscalingWords(GraphicsSettings g,PresetPc pc) {
        string upscaler = GraphicsPresets.UpscalerOf(g,pc);
        if (!GraphicsSettings.Upscales(upscaler)) return M("preset.none");
        bool dlss = upscaler == "dlss";
        string maker = dlss ? "DLSS" : GameMenu.Choice(upscaler,locale.Code), mode = UpscalerModes.Selected(g);
        if (mode == "dlaa") return dlss ? "DLAA" : maker + " " + M("choice.native_aa");
        if (mode == UpscalerModes.Ultra) return maker + " " + M("choice.ultra_quality");
        return maker + " " + (mode == "custom" ? Percent(g.RenderScale ?? GraphicsSettings.RenderScaleDefault) : DlssName(mode));
    }
    string LatencyWords(GraphicsSettings g) {
        string maker = LatencyMaker();
        if (maker == null ? g.Reflex == "off" || !NvidiaCard() : LatencyAt(maker,g,Offered(demo || Engine.HasFsr(Engine.Folder),g)) == 0) return null;
        return maker == null ? GameMenu.Label(Setting("reflex"),locale.Code,false) : M(LowLatency.NameKey(LowLatency.Beside(maker) ? LowLatency.Own : maker));
    }
    string Percent(double value) { return T("percent",Math.Round(value).ToString("0",locale.Culture)); }
    static string GenerationWords(GraphicsSettings g) {
        string made = g.FrameGeneration;
        return made == null || made == "off" || made == "dynamic" ? null : "×" + FrameGen.Multiplier(made).ToString(CultureInfo.InvariantCulture);
    }
    string OutputWords(GraphicsSettings g) {
        var size = OutputShapes.Chosen(g) ? OutputOf(g) : null;
        return size == null ? null : size[1] >= 2160 && size[0] == 3840 ? "4K" : size[1].ToString(CultureInfo.InvariantCulture) + "p";
    }
    string PresetSuggestion(GraphicsSettings g,List<Presets.Preset> files) {
        string said = Presets.Clean(String.Join(", ",new[]{UpscalingWords(g,PcFor(g)),OutputWords(g)}.Where(x => x != null))), name = said;
        for (int n = 2; Presets.Find(files,name) != null; n++) name = said + " " + n.ToString(CultureInfo.InvariantCulture);
        return name;
    }
    string ChangedWords(PresetState state) {
        string from = PresetTitle(state.Preset);
        return state.Rows.Count == 1 ? GameMenu.Format(M("preset.changed.one"),from) : GameMenu.Format(M("preset.changed"),from,state.Rows.Count.ToString(locale.Culture));
    }

    string PresetHardware(GraphicsPreset p) {
        return p == null || !p.Own || p.File == null || String.IsNullOrEmpty(p.File.Hardware) ? null : p.File.Hardware;
    }
    string PresetSubline(GraphicsPreset p,GraphicsSettings g,PresetPc pc) {
        string line = PresetLineOf(p,g,pc), hardware = PresetHardware(p);
        if (hardware == null) return line;
        string note = T("presetHardware",hardware);
        return String.IsNullOrEmpty(line) ? note : line + " · " + note;
    }
    List<GraphicsPreset> QuickWidePresets() {
        var pc = PcFor(CurrentGraphics());
        return PresetsFor(pc).Where(p => !p.Own && IsWidePreset(p)).ToList();
    }
    static bool IsWidePreset(GraphicsPreset p) {
        return p.Id == "ultrawide" || p.Id == "ps5pro" || p.Id == "ultrawidemax" || p.Label == "preset.ultrawide" || p.Label == "preset.ultrawidemax";
    }
    string PresetName(GameEntry game) { var state = PresetStateOf(GraphicsFor(game)); return state.Custom ? M("preset.custom") : PresetTitle(state.Preset); }
    string PresetLine(GameEntry game) {
        var g = GraphicsFor(game);
        var state = PresetStateOf(g);
        string line = state.Custom ? ChangedWords(state) : PresetSubline(state.Preset,g,PcFor(g));
        return line;
    }
    bool PresetCustom(GameEntry game) { return PresetStateOf(GraphicsFor(game)).Custom; }

    string GraphicsText(GameEntry game) {
        return demo ? Files.Json.Serialize((demoGraphics ?? (demoGraphics = GraphicsSettings.Defaults())).Written()) : Snapshot(GraphicsSettings.PathIn(TitleHome(game)));
    }
    string HardwareNoteNow() {
        try {
            var parts = new List<string>();
            var hw = hardware ?? CurrentHardware();
            var gpu = hw == null ? null : hw.Preferred;
            if (gpu != null && !String.IsNullOrWhiteSpace(gpu.name)) parts.Add(gpu.name.Trim());
            if (gpu != null && gpu.vram > 0) parts.Add(((gpu.vram + (1L << 30) - 1) >> 30).ToString(System.Globalization.CultureInfo.InvariantCulture) + " GB");
            var screen = GameMonitor(CurrentGraphics());
            if (screen != null && screen.Width > 0 && screen.Height > 0) parts.Add(screen.Width + "x" + screen.Height);
            return String.Join(" · ",parts);
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return null; }
    }
    void ChangePreset(GameEntry game,string said,Action<GraphicsSettings> change) {
        var now = GraphicsFor(game);
        if (now.ReadOnly) return;
        AutoBackup("preset");
        var back = new PresetBack { Game = TitleKey(game), Before = GraphicsText(game), Console = game.console, Shaders = game.shaders, Prepared = game.prepared };
        change(now);
        SaveFor(game,now);
        MfgConfigWrittenIn(TitleHome(game),now);
        back.After = GraphicsText(game);
        if (!demo) {
            PresetHistory.Record(home,TitleKey(game),back.Before,back.After,said,back.Console,game.console,back.Shaders,game.shaders,back.Prepared,game.prepared);
            presetBack = null;
        } else presetBack = back.Before == null || back.Before == back.After ? null : back;
        if (!demo) Persist();
        LogImage(said,demo ? now : GraphicsFor(game));
        if (game.console != back.Console) AfterConsole();
        UpdateStatus(); RenderPage(false);
    }
    bool PresetUndoOffered(GameEntry game) {
        if (demo) return presetBack != null && presetBack.Game == TitleKey(game) && presetBack.After == GraphicsText(game);
        return PresetHistory.CanUndo(home,TitleKey(game),GraphicsText(game));
    }
    void UndoPreset(GameEntry game) {
        if (!PresetUndoOffered(game)) return;
        AutoBackup("presetUndo");
        string before, beforeConsole, beforeShaders;
        int beforePrepared;
        if (demo) {
            var back = presetBack;
            presetBack = null;
            before = back.Before; beforeConsole = back.Console; beforeShaders = back.Shaders; beforePrepared = back.Prepared;
            demoGraphics = GraphicsSettings.FromText(before);
        } else {
            var step = PresetHistory.Peek(home,TitleKey(game),GraphicsText(game));
            if (step == null) return;
            before = step.before; beforeConsole = step.beforeConsole; beforeShaders = step.beforeShaders; beforePrepared = step.beforePrepared;
            try { using (SettingsWriteLock.Hold(GraphicsSettings.FileName)) Files.WriteAtomic(GraphicsSettings.PathIn(TitleHome(game)),before); }
            finally { SharedWritten(); }
            PresetHistory.Consume(step);
        }
        bool moved = game.console != beforeConsole;
        game.BackTo(beforeConsole,beforeShaders,beforePrepared);
        if (moved) ConsoleMoved(game);
        var now = GraphicsFor(game);
        MfgConfigWrittenIn(TitleHome(game),now);
        if (!demo) Persist();
        LogImage("preset undone",now);
        if (moved) AfterConsole();
        UpdateStatus(); RenderPage(false);
    }
    void PickPreset(GameEntry game,GraphicsPreset p) {
        Action write = delegate {
            bool gone = false;
            ChangePreset(game,"preset \"" + (p.Own ? p.Name : p.Id) + "\" picked",g => {
                var pc = PcFor(g); string look = PictureLook.Of(g);
                GraphicsPresets.Pick(p,g,PresetsFor(pc),pc);
                gone = look == PictureLook.Pc && PictureLook.Of(g) != look;
                if (p.Console != null) { MoveTo(game,p.Console); g.ConsoleRequest = AskedFor(game,p.Console); }
            });
            if (gone) Toast(T("pictureLook"),T("pictureLookGone",PresetTitle(p)),"info");
        };
        if (p.Console != null && game.console != p.Console && game.shaders != "never" && !game.ReadyOn(p.Console) && !demo)
            Ask(T("goalConsoleAsk",PresetTitle(p)),T("goalConsoleBody",ConsoleName(p.Console)),T("goalApply"),write);
        else write();
    }
    void RevertPreset(GameEntry game) {
        ChangePreset(game,"back to the preset",g => { var pc = PcFor(g); GraphicsPresets.Revert(g,PresetsFor(pc),pc); });
    }

    void PresetFailed(Exception e) {
        if (!(e is Problem || e is ArgumentException || e is InvalidOperationException || Diagnostics.Unavailable(e))) System.Runtime.ExceptionServices.ExceptionDispatchInfo.Capture(e).Throw();
        Toast(T("failedTitle"),locale.Error(e),"error");
        RenderPage(false);
    }
    void PresetSaid(string line) { if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Game settings: preset " + line); }
    void SavePreset(GameEntry game,string typed) {
        string name = Presets.Clean(typed);
        if (name == null || demo) return;
        Action save = delegate {
            try {
                var g = GraphicsFor(game);
                AutoBackup("preset");
                var made = Presets.Save(home,name,GraphicsPresets.Kept(g),DateTime.UtcNow,HardwareNoteNow());
                GraphicsPresets.Keep(GraphicsPresets.OwnOf(made),g);
                SaveFor(game,g);
                PresetSaid("\"" + made.Name + "\" saved and in use");
                Toast(T("presetSaved"),made.Name,"success");
            } catch (Exception e) { PresetFailed(e); return; }
            RenderPage(false);
        };
        if (Presets.Find(PresetFiles(),name) != null) Ask(T("presetSave"),T("presetReplace",name),T("presetReplaceYes"),save);
        else save();
    }
    static Dictionary<string,object> PresetRenamed(Dictionary<string,object> kept,string name,string to) {
        var record = kept.Get(GraphicsPresets.Record) as Dictionary<string,object>;
        if (!Presets.SameName(record.Get("name") as string,name)) return null;
        var next = new Dictionary<string,object>(kept);
        if (to == null) { next.Remove(GraphicsPresets.Record); return next; }
        record = new Dictionary<string,object>(record); record["name"] = to;
        next[GraphicsPresets.Record] = record;
        return next;
    }
    void EachPresetRecord(string name,string to) {
        try {
            foreach (string where in AllSettingsHomes().ToList()) {
                var g = GraphicsSettings.Load(where);
                var file = PresetRenamed(g.Written(),name,to); var custom = PresetRenamed(g.Field(GraphicsPresets.Custom) as Dictionary<string,object>,name,to);
                if (g.ReadOnly || file == null && custom == null) continue;
                if (file != null) g.SetField(GraphicsPresets.Record,file.Get(GraphicsPresets.Record));
                if (custom != null) g.SetField(GraphicsPresets.Custom,custom);
                g.Save(where,"launcher");
            }
        } finally { SharedWritten(); }
    }
    void RenamePreset(GraphicsPreset p,string typed) {
        if (!p.Own || demo) return;
        try {
            string from = p.Name;
            var named = Presets.Rename(home,p.File,typed);
            EachPresetRecord(from,named.Name);
            bool seeds = false;
            foreach (var x in prefs.profiles ?? new List<PlayerProfile>())
                if (x != null && Presets.SameName(x.preset,from)) { x.preset = named.Name; seeds = true; }
            if (seeds) Persist();
            PresetSaid("\"" + from + "\" renamed \"" + named.Name + "\"");
        } catch (Exception e) { PresetFailed(e); return; }
        RenderPage(false);
    }
    void DeletePreset(GraphicsPreset p) {
        if (!p.Own) return;
        Ask(T("presetDelete"),T("presetDeleteAsk",p.Name),T("presetDelete"),delegate {
            if (!demo) try {
                Presets.Delete(p.File);
                EachPresetRecord(p.Name,null);
                PresetSaid("\"" + p.Name + "\" deleted");
            } catch (Exception e) { PresetFailed(e); return; }
            RenderPage(false);
        },true);
    }
    void ExportPreset(GraphicsPreset p) {
        if (!p.Own || demo) return;
        var save = new Microsoft.Win32.SaveFileDialog { Filter = T("presetFilter") + " (*.json)|*.json", DefaultExt = ".json", Title = T("presetExport"),
            FileName = new string(p.Name.Select(c => Path.GetInvalidFileNameChars().Contains(c) ? '_' : c).ToArray()) + ".json" };
        if (save.ShowDialog(this) != true) return;
        try {
            string target = Files.Full(save.FileName);
            if (Files.Names.Equals(Path.GetFileName(target),GraphicsSettings.FileName) || Files.Within(target,Files.Full(Presets.Folder(home)))) throw new Problem("presetExportOwnFile");
            Files.Into(Path.GetDirectoryName(target),() => Files.WriteAtomic(save.FileName,Presets.Export(p.File)));
            PresetSaid("\"" + p.Name + "\" exported");
            Toast(T("presetExported"),p.Name,"success");
        } catch (Exception e) { PresetFailed(e); }
    }
    void ImportPreset(GameEntry game) {
        if (demo) return;
        var open = new Microsoft.Win32.OpenFileDialog { Filter = T("presetFilter") + " (*.json)|*.json", CheckFileExists = true, Title = T("presetImport") };
        if (open.ShowDialog(this) != true) return;
        Presets.Preset p;
        try { p = Presets.Received(Presets.Import(Presets.ReadFile(open.FileName)),GraphicsFor(game).Written()); }
        catch (Exception e) {
            if (!(e is Problem || Diagnostics.Unavailable(e))) throw;
            PresetSaid("file refused: " + e.Message);
            Toast(T("presetImportRefused"),locale.Error(e),"error");
            return;
        }
        Action keep = delegate {
            try {
                AutoBackup("preset");
                Presets.Save(home,p.Name,p.Settings,DateTime.UtcNow,p.Hardware);
                PresetSaid("\"" + p.Name + "\" imported");
                Toast(T("presetImported"),p.Name,"success");
            } catch (Exception e) { PresetFailed(e); return; }
            RenderPage(false);
        };
        if (Presets.Find(PresetFiles(),p.Name) != null) Ask(T("presetImport"),T("presetReplace",p.Name),T("presetReplaceYes"),keep);
        else keep();
    }

    string PlayerNow { get { return PlayerProfiles.IdOf(PlayerProfiles.InUse(prefs)); } }
    string FirstPreset { get { return LaunchDefaults.FirstPreset(prefs,Tuned,hardware); } }
    List<PresetChoice> FirstPresets() {
        var g = demo ? demoGraphics ?? GraphicsSettings.Defaults() : GraphicsSettings.Load(home);
        var pc = PcFor(g);
        return GraphicsPresets.First.Select(GraphicsPresets.Find).Select(p => new PresetChoice { Id = p.Id, Name = PresetTitle(p), Line = PresetLineOf(p,g,pc), Note = PresetNote(p,pc), Warning = PresetDisplayWarning(p,g) }).ToList();
    }
    void ChooseFirstPreset(string id) { ChooseFirstPreset(id,!prefs.onboarded); }
    void ChooseFirstPreset(string id,bool writeHomes) {
        if (!GraphicsPresets.First.Contains(id)) throw new ArgumentException("preset " + id);
        WriteFirstPreset(id,writeHomes);
        prefs.firstPreset = id;
        Persist();
        if (!demo) PresetSaid("\"" + id + "\" picked for new games");
    }
    static bool UserOwnedGraphics(GraphicsSettings g) {
        var record = g.Field(GraphicsPresets.Record) as Dictionary<string,object>;
        return record != null && record.ContainsKey("name") || g.Field(GraphicsPresets.Custom) != null;
    }
    bool SafeFirstPresetHome(string where) {
        string file = GraphicsSettings.PathIn(where);
        if (!File.Exists(file)) return true;
        var g = GraphicsSettings.Load(where);
        if (UserOwnedGraphics(g) || g.ReadOnly) return false;
        if (LeftAlone(where)) return true;
        foreach (var pc in new[]{ PcFor(g), PcForLaunch(g) }) {
            var state = GraphicsPresets.State(g,GraphicsPresets.BuiltIn,pc);
            if (!state.Custom && !state.Preset.Own) return true;
        }
        var tuning = Tuned;
        if (tuning != null) {
            var primary = Monitors().FirstOrDefault(m => m.Primary) ?? Monitors().FirstOrDefault();
            var record = g.Field(GraphicsPresets.Record) as Dictionary<string,object>;
            string id = record == null ? null : record.Get("id") as string;
            foreach (var pc in new[]{ PcFor(g), PcForLaunch(g) }) {
                if (id != null) {
                    var preset = GraphicsPresets.Find(id);
                    if (preset != null) {
                        var own = GraphicsSettings.Defaults();
                        GraphicsPresets.Write(preset,own,pc);
                        own.RecommendPicture(tuning); own.SetRecommended(tuning); own.DisplayDefaults(primary != null && primary.Wide);
                        if (SettingsChanged.Between(g,GraphicsSettings.Of(own.Written())).All(key => key == GraphicsPresets.Record || key == "recommended")) return true;
                    }
                }
                var bare = GraphicsSettings.Defaults();
                bare.RecommendPicture(tuning); bare.SetRecommended(tuning); bare.DisplayDefaults(primary != null && primary.Wide);
                if (SettingsChanged.Between(g,GraphicsSettings.Of(bare.Written())).All(key => key == GraphicsPresets.Record || key == "recommended")) return true;
            }
        }
        return false;
    }
    void WriteFirstPreset(string id) { WriteFirstPreset(id,!prefs.onboarded); }
    void WriteFirstPreset(string id,bool writeHomes) {
        var p = GraphicsPresets.Find(id);
        if (demo) {
            if (writeHomes) GraphicsPresets.Write(p,demoGraphics ?? (demoGraphics = GraphicsSettings.Defaults()),PcFor(demoGraphics));
            return;
        }
        if (!writeHomes) return;
        EachUnplayed(g => {
            GraphicsPresets.Write(p,g,PcFor(g));
            if (hardware != null && ArcRt.OffByDefault(hardware.Preferred) && g.RayTracingMode == "dxr") g.RayTracingMode = "off";
        });
    }
    void EachUnplayed(Action<GraphicsSettings> write,bool safeFirstPreset = true) {
        if (demo) { write(demoGraphics ?? (demoGraphics = GraphicsSettings.Defaults())); return; }
        foreach (string where in AllSettingsHomes().ToList()) {
            var game = GameOfHome(where);
            if (game != null && game.lastPlayed != 0) continue;
            if (safeFirstPreset && !SafeFirstPresetHome(where)) continue;
            var g = GraphicsSettings.Ensure(where,prefs.language);
            if (g.ReadOnly) continue;
            write(g);
            try { g.Save(where,"launcher"); } finally { SharedWritten(); }
        }
    }
    GameEntry GameOfHome(string dir) {
        if (dir == null || Files.Names.Equals(dir,home)) return null;
        string key = Path.GetFileName(dir.TrimEnd('\\','/'));
        return prefs.library.FirstOrDefault(x => x.path != null && TitleKey(x) == key);
    }
    void AdoptPresets() {
        if (demo) return;
        try {
            foreach (string where in AllSettingsHomes().ToList()) {
                if (PresetInUse.Adopt(home,where,PlayerNow,DateTime.UtcNow)) continue;
                var game = GameOfHome(where);
                if ((game != null ? game.goal : prefs.goal) != "performance") continue;
                var g = GraphicsSettings.Load(where);
                if (!g.Exists || g.ReadOnly || g.Field(GraphicsPresets.Record) != null) continue;
            }
        } finally { SharedWritten(); }
        if (prefs.goal == null && prefs.library.All(x => x.goal == null)) return;
        prefs.goal = null;
        foreach (var game in prefs.library) game.goal = null;
        Persist();
    }
}
}
