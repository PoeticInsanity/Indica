// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;

namespace Coroq {
internal static class CliChanges {
    internal const string StopGameRequest = "stop-game.request";
    internal const string Absent = "{\"format\":\"coroq-settings-absent\"}";

    internal sealed class Plan {
        internal string Kind, Game, Detail, Seal;
        internal object[] Args = new object[0];
        internal GameEntry Entry;
        internal List<string> Changes = new List<string>();
        internal bool Nothing;
    }

    static string Hash(string text) {
        using (var sha = System.Security.Cryptography.SHA256.Create())
            return BitConverter.ToString(sha.ComputeHash(new UTF8Encoding(false).GetBytes(text ?? ""))).Replace("-","").ToLowerInvariant();
    }
    static string What(Cli.Request r) { return r.Command + (r.Sub != null ? " " + r.Sub : ""); }
    static int Busy() { return Cli.Fail(Cli.Busy,"engine_running","an engine runs: this changes only while the game is closed"); }
    static int WindowBusy() { return Cli.Fail(Cli.Busy,"window_busy","the launcher's window is open and keeps this in memory: close it first"); }

    internal static int Ask(Cli.Request r,string home,Preferences prefs) {
        r.ApprovedChange = null;
        int code;
        var plan = PlanOf(r,home,prefs,out code);
        if (plan == null) return Audit(r,home,null,code);
        if (plan.Nothing) return Cli.Ok;
        var bounds = AgentPolicy.Of(prefs);
        if (r.Agent) {
            if (AgentPolicy.SessionLocked()) return Audit(r,home,null,Cli.Fail(Cli.Refused,"session_locked","the Windows session is locked: no one can answer"));
            if (AgentPolicy.FullScreen(AgentPolicy.NotificationState()))
                return Audit(r,home,null,Cli.Fail(Cli.Busy,"player_busy_fullscreen","a program is in full screen: the player is busy (an agent stops its own game with its job's stop)"));
        }
        var ask = new AgentPolicy.Ask { Kind = plan.Kind + (r.Agent ? "" : "-cli"), Game = plan.Game, Changes = plan.Changes, DetailKey = plan.Detail, DetailArgs = plan.Args,
            Language = prefs.language, Seconds = bounds.Consent };
        string answer = AgentPolicy.Consent(ask);
        if (r.Agent) AgentStore.Audit(home,"agent",What(r),AgentStore.ArgsOf(r),answer,answer == "granted" ? Cli.Ok : Cli.Consent,0);
        if (answer == "granted") { r.ApprovedChange = plan.Seal; return Cli.Ok; }
        return AgentPolicy.Refuse(answer,ask.Seconds);
    }
    static int Audit(Cli.Request r,string home,string consent,int code) {
        if (r.Agent) AgentStore.Audit(home,"agent",What(r),AgentStore.ArgsOf(r),consent,code,0);
        return code;
    }

    internal static Plan PlanOf(Cli.Request r,string home,Preferences prefs,out int code) {
        code = Cli.Ok;
        switch (r.Command) {
            case "stop-game": return StopPlan(home,out code);
            case "settings": return r.Sub == "reset" ? ResetPlan(r,home,prefs,out code) : SetPlan(r,home,prefs,out code);
            case "recommend": return ApplyPlan(r,home,prefs,out code);
            case "saves": return r.Sub == "restore" ? RestorePlan(r,home,prefs,out code) : SnapshotPlan(r,home,prefs,out code);
            case "mods": return ModPlan(r,home,prefs,out code);
            case "shaders": return ClearPlan(r,home,prefs,out code);
            case "controls": return ControlsPlan(r,home,prefs,out code);
        }
        code = Cli.Fail(Cli.Usage,null,"not a change: " + What(r));
        return null;
    }

    internal static int Run(Cli.Request r,string home) {
        var prefs = CliExtras.Prefs(home);
        int code;
        var plan = PlanOf(r,home,prefs,out code);
        if (plan == null) return code;
        if (plan.Nothing) return Nothing(r,plan);
        if (r.ApprovedChange == null) return Cli.Fail(Cli.Consent,"consent_refused","the player did not allow this change");
        if (r.ApprovedChange != plan.Seal) return Cli.Fail(Cli.Consent,"consent_refused","what the player allowed changed before it ran: nothing done");
        r.ApprovedChange = null;
        switch (r.Command) {
            case "stop-game": return StopGame(home,plan);
            case "settings": return r.Sub == "reset" ? Reset(r,home,prefs,plan) : Set(r,home,prefs,plan);
            case "recommend": return ApplyAdvice(r,home,prefs,plan);
            case "saves": return r.Sub == "restore" ? Restore(r,home,prefs,plan) : TakeSnapshot(r,home,prefs,plan);
            case "mods": return SetMod(r,home,plan);
            case "shaders": return ClearShaders(home,prefs,plan);
            default: return ImportControls(r,home,prefs,plan);
        }
    }
    static int Nothing(Cli.Request r,Plan plan) {
        if (r.Command == "mods") {
            Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","mods"}, {"name",r.Words[0]}, {"enabled",r.Sub == "enable"}, {"changed",false} },
                r.Words[0] + " is already " + (r.Sub == "enable" ? "on." : "off."));
            return Cli.Ok;
        }
        Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command",r.Command}, {"mode",r.Command == "recommend" ? "apply" : r.Sub}, {"game",plan.Game},
            {"changed",new Dictionary<string,object>()}, {"backup",null}, {"applied",false}, {"changes",0} },(plan.Game != null ? plan.Game + ": " : "") + "nothing to change.");
        return Cli.Ok;
    }

    internal static Func<List<int>> RunningProbe;
    static bool EngineRuns() { return (RunningProbe != null ? RunningProbe() : CliExtras.Engines()).Count > 0; }
    static bool Held(Cli.Request r) { return EngineRuns() && (r.Agent || !Product.Enabled("COROQ_CLI_WHILE_PLAYING")); }
    static GameEntry Game(Preferences prefs,string said,out int code) {
        code = Cli.Ok;
        var g = CliInfo.Game(prefs,said);
        if (g == null) code = CliExtras.NoGame(said);
        return g;
    }
    internal static int InUse() { return Cli.Fail(Cli.Refused,null,"the game's settings are held by another program: nothing done, try again"); }
    static string FileText(string home,string path,out int code) {
        code = Cli.Ok;
        string reason, text;
        try { text = Confined.ReadText(home,path,Confined.MostSettings,out reason); }
        catch (InvalidDataException) { code = Cli.Fail(Cli.Refused,"too_large","the file is larger than 1 MB"); return null; }
        if (text == null && reason == Confined.InUse) code = InUse();
        return text;
    }

    static Plan StopPlan(string home,out int code) {
        code = Cli.Ok;
        var engines = CliExtras.Engines();
        if (engines.Count == 0) { code = Cli.Fail(Cli.NoGame,"game_not_running","no game runs now","missing.game-not-running"); return null; }
        var holder = AgentStore.Holder(home);
        string state = holder != null ? holder.Get("state") as string : null;
        string game = holder != null && (state == "playing" || state == "benchmark" || state == "job") ? AgentStore.Bounded(holder.Get("game") as string) : null;
        return new Plan { Kind = "stop-game", Game = game, Detail = "agentConsentStopGameHint",
            Seal = Hash("stop\n" + String.Join(",",engines.OrderBy(x => x).Select(x => x.ToString(CultureInfo.InvariantCulture))) + "\n" + game) };
    }
    internal static Func<string,int,bool> StopProbe;
    static int StopGame(string home,Plan plan) {
        bool asked = false;
        var holder = AgentStore.Holder(home);
        if (StopProbe != null) asked = StopProbe(home,30000);
        else if (holder != null) {
            try { Confined.WriteText(home,Path.Combine(home,StopGameRequest),"stop"); asked = true; } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        }
        if (StopProbe == null && !asked)
            foreach (string name in Product.EngineNames) ProcessTree.QuitFile(Path.Combine(Engine.Folder,name),30000,said => {});
        bool stopped = false;
        for (int i = 0; i < 80; i++) {
            if (CliExtras.Engines().Count == 0) { stopped = true; break; }
            CliExtras.LiveWait(500);
        }
        Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","stop-game"}, {"game",plan.Game}, {"status",stopped ? "stopped" : "asked"} },
            stopped ? "Stopped " + (plan.Game ?? "the game") + "." : "Asked " + (plan.Game ?? "the game") + " to stop; it has not ended yet.");
        return Cli.Ok;
    }

    internal static string BackupsOf(string home,GameEntry g) { return Path.Combine(AgentStore.Sub(home,AgentStore.Backups),Shell.TitleKey(g)); }
    internal static string Backup(string home,GameEntry g,out int code) {
        code = Cli.Ok;
        string backups = BackupsOf(home,g), reason;
        if (Confined.Check(home,backups,out reason) == null) { code = Cli.Fail(Cli.Refused,reason,"agent\\backups is outside the Indica folder"); return null; }
        var now = DateTime.UtcNow;
        string id = now.ToString("yyyyMMdd-HHmmss",CultureInfo.InvariantCulture);
        for (int n = 2; Confined.FileExists(home,Path.Combine(backups,id + ".json")); n++) id = now.ToString("yyyyMMdd-HHmmss",CultureInfo.InvariantCulture) + "-" + n.ToString(CultureInfo.InvariantCulture);
        string file = GraphicsSettings.PathIn(CliInfo.TitleHome(home,g)), to = Path.Combine(backups,id + ".json");
        using (var s = Confined.OpenRead(home,file,out reason)) {
            if (s == null && reason != "not_found") {
                code = reason == Confined.InUse ? InUse() : Cli.Fail(Cli.Refused,"outside_root","the game's settings are not a plain file of the Indica folder");
                return null;
            }
            try {
                if (s == null) { Confined.WriteText(home,to,Absent); return id; }
                if (s.Length > Confined.MostSettings) { code = Cli.Fail(Cli.Refused,"too_large","the game's settings are larger than 1 MB"); return null; }
                var bytes = new MemoryStream();
                s.CopyTo(bytes);
                Confined.WriteBytes(home,to,bytes.ToArray());
            } catch (IOException e) { code = Cli.Fail(Cli.Refused,"outside_root","cannot keep a backup: " + e.Message); return null; }
        }
        return id;
    }
    static bool EnsureTitle(string home,GameEntry g) {
        string folder = CliInfo.TitleHome(home,g), reason;
        if (Confined.Check(home,folder,out reason) == null) return false;
        if (!Confined.FolderExists(home,folder)) using (Confined.Make(home,folder)) {}
        return Confined.FolderExists(home,folder);
    }

    static Plan SetPlan(Cli.Request r,string home,Preferences prefs,out int code) {
        var g = Game(prefs,r.Game,out code);
        if (g == null) return null;
        if (Held(r)) { code = Busy(); return null; }
        string path = GraphicsSettings.PathIn(CliInfo.TitleHome(home,g));
        string text = FileText(home,path,out code);
        if (code != Cli.Ok) return null;
        var gs = text != null ? GraphicsSettings.FromText(text) : CliExtras.GraphicsOf(home,g);
        if (gs.ReadOnly) { code = Cli.Fail(Cli.Refused,null,"the game's settings were written by a newer Indica: not changed"); return null; }
        var changed = CliSettings.Read(r.Sets,"",out code);
        if (changed == null) return null;
        CliSettings.Apply(gs,changed);
        string broken = CliSettings.Broken(gs,changed);
        if (broken != null) { code = Cli.Fail(Cli.Refused,"value_not_offered",broken); return null; }
        var shown = changed.Select(p => p.Key + "=" + p.Value).ToList();
        return new Plan { Kind = "apply", Game = g.Title, Entry = g, Changes = shown, Seal = Hash("set\n" + g.Title + "\n" + (text ?? "none") + "\n" + String.Join("\n",shown)) };
    }
    static Func<string,bool> NextStart(string home,string titleHome) {
        bool warp = ConfigReasons.WarpAtNextStart(Confined.ReadJson(home,Path.Combine(titleHome,"capabilities.json"),AgentStore.MostResults));
        return key => CliSettings.Find(key).Waits || warp && ConfigReasons.WarpSettings.Contains(key);
    }
    static int Set(Cli.Request r,string home,Preferences prefs,Plan plan) {
        var g = plan.Entry;
        if (!EnsureTitle(home,g)) return Cli.Fail(Cli.Refused,"outside_root","the game's folder is outside the Indica folder");
        int code;
        string id = Backup(home,g,out code);
        if (id == null) return code;
        string titleHome = CliInfo.TitleHome(home,g);
        var changed = CliSettings.Read(r.Sets,"",out code);
        if (changed == null) return code;
        GraphicsSettings now;
        try {
            var gs = GraphicsSettings.LoadFile(GraphicsSettings.PathIn(titleHome));
            if (!gs.Exists) {
                var shared = GraphicsSettings.FromText(Confined.ReadRootFile(home,GraphicsSettings.FileName,Confined.MostSettings));
                if (shared.Exists) gs = shared;
                if (!gs.HasLanguage && !gs.ReadOnly) gs.Language = Locale.Clean(prefs.language);
            }
            CliSettings.Apply(gs,changed);
            gs.Save(titleHome,r.Agent ? "agent" : "cli");
            now = gs;
        } catch (Problem e) { return Cli.Fail(Cli.Refused,null,CliExtras.English.Error(e)); }
        catch (IOException e) { return Cli.Fail(Cli.Refused,"outside_root","the game's settings could not be written: " + e.Message); }
        var imposed = changed.Keys.Where(k => CliSettings.Imposed(CliSettings.Find(k)) != null).ToList();
        var waits = EngineRuns() ? changed.Keys.Where(NextStart(home,titleHome)).ToList() : new List<string>();
        var lockOf = CliPlanner.StaticLock(CliExtras.HardwareOf(home),Shell.NextConsoleOf(now.ConsoleRequest,g.console,prefs.console));
        var refused = changed.Where(p => !CliSettings.Find(p.Key).AtRest(p.Value) && lockOf(p.Key,p.Value) != null).ToDictionary(p => p.Key,p => (object)lockOf(p.Key,p.Value));
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Command line: settings set on " + g.Title + " (" + changed.Count + " setting(s), backup " + id + ")");
        Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","settings"}, {"mode","set"}, {"game",g.Title}, {"changed",changed}, {"backup",id},
            {"imposed",imposed}, {"next_start",waits}, {"not_offered",refused} },"Changed " + String.Join(", ",changed.Select(p => p.Key + "=" + p.Value)) + " for " + g.Title + "; backup " + id
            + " (settings restore " + (prefs.library.IndexOf(g) + 1) + " --backup " + id + ")" + (imposed.Count > 0 ? Environment.NewLine + "imposed by a variable for now: " + String.Join(", ",imposed) : "")
            + (waits.Count > 0 ? Environment.NewLine + "a game runs: at its next start for " + String.Join(", ",waits) : "")
            + String.Concat(refused.Select(p => Environment.NewLine + p.Key + "=" + changed[p.Key] + ": " + p.Value)));
        return Cli.Ok;
    }

    static Dictionary<string,object> GraphicsOnly(CliExtras.Advice a,GameEntry g,Preferences prefs,bool launcherToo,out List<TuneChange> chosen,out List<string> skipped) {
        chosen = new List<TuneChange>(); skipped = new List<string>();
        var picked = new Dictionary<string,object>();
        foreach (var c in a.Changes) {
            bool launcher = CliExtras.LauncherKeys.Contains(c.Key);
            if (launcher && !launcherToo) { skipped.Add(CliExtras.SettingKey(c.Key)); continue; }
            chosen.Add(c);
            picked[CliExtras.SettingKey(c.Key)] = c.Picked;
        }
        return picked;
    }
    static string PickedText(Dictionary<string,object> picked) {
        return String.Join("\n",picked.OrderBy(p => p.Key,StringComparer.Ordinal).Select(p => p.Key + "=" + Files.Json.Serialize(p.Value)));
    }
    static Plan ApplyPlan(Cli.Request r,string home,Preferences prefs,out int code) {
        var g = Game(prefs,r.Game,out code);
        if (g == null) return null;
        if (Held(r)) { code = Busy(); return null; }
        FileText(home,GraphicsSettings.PathIn(CliInfo.TitleHome(home,g)),out code);
        if (code != Cli.Ok) return null;
        CliExtras.Advice a;
        try { a = CliExtras.AdviceFor(home,prefs,g); }
        catch (InvalidDataException) { code = Cli.Fail(Cli.Refused,"too_large","the game's settings are larger than 1 MB"); return null; }
        if (a == null) { code = CliExtras.AdviceRefused(); return null; }
        bool launcherToo = !CliExtras.WindowOpen(home);
        List<TuneChange> chosen; List<string> skipped;
        var picked = GraphicsOnly(a,g,prefs,launcherToo,out chosen,out skipped);
        var plan = new Plan { Kind = "apply", Game = g.Title, Entry = g, Nothing = chosen.Count == 0,
            Changes = picked.Select(p => p.Key + "=" + Convert.ToString(p.Value,CultureInfo.InvariantCulture)).ToList(),
            Detail = skipped.Count > 0 ? "agentConsentSkipped" : null, Args = new object[]{ String.Join(", ",skipped) },
            Seal = Hash("apply\n" + g.Title + "\n" + PickedText(picked) + "\n" + String.Join(",",skipped)) };
        return plan;
    }
    static int ApplyAdvice(Cli.Request r,string home,Preferences prefs,Plan plan) {
        var g = plan.Entry;
        if (!EnsureTitle(home,g)) return Cli.Fail(Cli.Refused,"outside_root","the game's folder is outside the Indica folder");
        int code;
        string id = Backup(home,g,out code);
        if (id == null) return code;
        bool launcherToo = !CliExtras.WindowOpen(home);
        Preferences fresh = prefs;
        if (launcherToo) { try { fresh = Preferences.Load(home); } catch (Exception e) { if (!(e is Problem || Diagnostics.Unavailable(e))) throw; launcherToo = false; } }
        var entry = launcherToo ? fresh.library.FirstOrDefault(x => x != null && x.Title == g.Title && x.path == g.path) ?? g : g;
        var a = CliExtras.AdviceFor(home,fresh,entry);
        if (a == null) return CliExtras.AdviceRefused();
        List<TuneChange> chosen; List<string> skipped;
        var picked = GraphicsOnly(a,entry,fresh,launcherToo,out chosen,out skipped);
        if (Hash("apply\n" + g.Title + "\n" + PickedText(picked) + "\n" + String.Join(",",skipped)) != plan.Seal)
            return Cli.Fail(Cli.Consent,"consent_refused","the advice changed before it ran: nothing done");
        string titleHome = CliInfo.TitleHome(home,entry);
        try {
            var gs = a.Graphics;
            if (!gs.HasLanguage && !gs.ReadOnly) gs.Language = Locale.Clean(fresh.language);
            Optimizer.Apply(chosen,a.Tuning,gs,entry,fresh,a.Wide);
            gs.Save(titleHome,"launcher");
            if (launcherToo && chosen.Any(c => CliExtras.LauncherKeys.Contains(c.Key))) fresh.Write(home);
        } catch (Problem e) { return Cli.Fail(Cli.Refused,null,CliExtras.English.Error(e)); }
        catch (IOException e) { return Cli.Fail(Cli.Refused,"outside_root","the game's settings could not be written: " + e.Message); }
        Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","recommend"}, {"mode","apply"}, {"game",g.Title}, {"changed",picked}, {"skipped",skipped},
            {"backup",id}, {"applied",true}, {"changes",picked.Count} },"Applied " + picked.Count + " advised change(s) to " + g.Title + "; backup " + id
            + (skipped.Count > 0 ? Environment.NewLine + "left for the launcher's window (it is open): " + String.Join(", ",skipped) : ""));
        return Cli.Ok;
    }

    static string ResetText(string home,CliExtras.Advice a,GameEntry g,Preferences prefs,out Dictionary<string,object> picked) {
        var fresh = GraphicsSettings.Defaults();
        fresh.Language = Locale.Clean(a.Graphics.HasLanguage ? a.Graphics.Language : prefs.language);
        fresh.ConsoleRequest = a.Graphics.ConsoleRequest;
        foreach (string field in new[]{"device","device_name"}) if (a.Graphics.AudioValue(field) != null) fresh.SetAudio(field,a.Graphics.AudioValue(field));
        var changes = Optimizer.Diff(a.Tuning,fresh,g,prefs,a.Wide).Where(c => !CliExtras.LauncherKeys.Contains(c.Key)).ToList();
        picked = new Dictionary<string,object>();
        foreach (var c in changes) picked[CliExtras.SettingKey(c.Key)] = c.Picked;
        var copy = new Preferences();
        Optimizer.Apply(changes,a.Tuning,fresh,null,copy,a.Wide);
        foreach (string field in new[]{"monitor","monitor_id"}) if (a.Graphics.DisplayValue(field) != null) fresh.SetDisplay(field,a.Graphics.DisplayValue(field));
        using (var scratch = new Confined.Scratch(home)) {
            fresh.Save(scratch.Path,"launcher");
            return Confined.ReadText(home,GraphicsSettings.PathIn(scratch.Path),Confined.MostSettings);
        }
    }
    static Plan ResetPlan(Cli.Request r,string home,Preferences prefs,out int code) {
        var g = Game(prefs,r.Game,out code);
        if (g == null) return null;
        if (Held(r)) { code = Busy(); return null; }
        FileText(home,GraphicsSettings.PathIn(CliInfo.TitleHome(home,g)),out code);
        if (code != Cli.Ok) return null;
        CliExtras.Advice a;
        try { a = CliExtras.AdviceFor(home,prefs,g); }
        catch (InvalidDataException) { code = Cli.Fail(Cli.Refused,"too_large","the game's settings are larger than 1 MB"); return null; }
        if (a == null) { code = CliExtras.AdviceRefused(); return null; }
        Dictionary<string,object> picked;
        string text = ResetText(home,a,g,prefs,out picked);
        if (text == null) { code = Cli.Fail(Cli.Failed,null,"the advised settings could not be made"); return null; }
        var changes = picked.Select(p => p.Key + "=" + Convert.ToString(p.Value,CultureInfo.InvariantCulture)).ToList();
        return new Plan { Kind = "apply", Game = g.Title, Entry = g, Changes = changes, Detail = "agentConsentRestDefault", Seal = Hash("reset\n" + g.Title + "\n" + PickedText(picked)) };
    }
    static int Reset(Cli.Request r,string home,Preferences prefs,Plan plan) {
        var g = plan.Entry;
        if (!EnsureTitle(home,g)) return Cli.Fail(Cli.Refused,"outside_root","the game's folder is outside the Indica folder");
        int code;
        string id = Backup(home,g,out code);
        if (id == null) return code;
        var a = CliExtras.AdviceFor(home,prefs,g);
        if (a == null) return CliExtras.AdviceRefused();
        Dictionary<string,object> picked;
        string text = ResetText(home,a,g,prefs,out picked);
        if (text == null) return Cli.Fail(Cli.Failed,null,"the advised settings could not be made");
        string file = GraphicsSettings.PathIn(CliInfo.TitleHome(home,g));
        try { using (SettingsWriteLock.Hold(GraphicsSettings.FileName)) Confined.WriteText(home,file,text); }
        catch (IOException e) { return Cli.Fail(Cli.Refused,"outside_root","the game's settings could not be written: " + e.Message); }
        Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","settings"}, {"mode","reset"}, {"game",g.Title}, {"changed",picked}, {"backup",id} },
            "Reset " + g.Title + "'s settings to the advice for this PC (" + picked.Count + " advised value(s), the rest at their defaults); backup " + id);
        return Cli.Ok;
    }

    static string BuildId() { var b = Product.Build(); return b != null && b.patched_tree != null ? b.patched_tree : "unknown"; }
    static Plan SnapshotPlan(Cli.Request r,string home,Preferences prefs,out int code) {
        var g = Game(prefs,r.Game,out code);
        if (g == null) return null;
        if (EngineRuns()) { code = Busy(); return null; }
        string data = prefs.ActiveData;
        if (!Directory.Exists(data)) { code = Cli.Fail(Cli.NoGame,"not_found","no saves yet: " + Product.Shown(data),"missing.save"); return null; }
        return new Plan { Kind = "save-snapshot", Game = g.Title, Entry = g, Detail = "agentConsentSaveSnapshotHint", Seal = Hash("snapshot\n" + g.Title + "\n" + data) };
    }
    static int TakeSnapshot(Cli.Request r,string home,Preferences prefs,Plan plan) {
        string history = CliExtras.History(home,prefs), written;
        try {
            written = Archives.Write(prefs.ActiveData,history,BuildId(),"manual",r.Agent ? "AI agent" : null);
            Archives.Prune(history,prefs);
        } catch (Problem e) { return Cli.Fail(Cli.Refused,null,CliExtras.English.Error(e)); }
        catch (IOException e) { return Cli.Fail(Cli.Failed,null,"the snapshot could not be written: " + e.Message); }
        string id = "save:" + Path.GetFileNameWithoutExtension(written);
        Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","saves"}, {"mode","snapshot"}, {"game",plan.Game}, {"id",id} },"Kept the saves as " + id + ".");
        return Cli.Ok;
    }
    static string SnapshotFile(string home,Preferences prefs,string id) {
        if (!CliExtras.IsSave(id)) return null;
        string history = CliExtras.History(home,prefs), file = Path.Combine(history,id.Substring(5) + ".zip");
        try { return File.Exists(file) && Files.Names.Equals(Path.GetDirectoryName(Path.GetFullPath(file)),Path.GetFullPath(history).TrimEnd('\\')) ? file : null; }
        catch (Exception e) { if (e is ArgumentException || e is NotSupportedException || e is PathTooLongException) return null; throw; }
    }
    static Plan RestorePlan(Cli.Request r,string home,Preferences prefs,out int code) {
        var g = Game(prefs,r.Game,out code);
        if (g == null) return null;
        string id = r.Words[1];
        if (!CliExtras.IsSave(id)) { code = Cli.Fail(Cli.Usage,"bad_id","a snapshot's id: save:<name> (see \"saves list\")"); return null; }
        if (EngineRuns()) { code = Busy(); return null; }
        string file = SnapshotFile(home,prefs,id);
        if (file == null) { code = Cli.Fail(Cli.NoGame,"not_found","no snapshot " + id + " (see \"saves list " + (prefs.library.IndexOf(g) + 1) + "\")","missing.save"); return null; }
        var info = new FileInfo(file);
        var snapshot = Archives.History(CliExtras.History(home,prefs)).FirstOrDefault(s => Files.Names.Equals(s.Path,file));
        if (snapshot != null && snapshot.Damaged) { code = Cli.Fail(Cli.Refused,null,"the snapshot " + id + " is damaged: not restored"); return null; }
        string when = snapshot != null && snapshot.Info != null ? snapshot.Info.created_at : null;
        return new Plan { Kind = "save-restore", Game = g.Title, Entry = g, Changes = new List<string>(),
            Detail = "agentConsentSaveRestoreHint", Args = new object[]{ id + (when != null ? " (" + when + ")" : "") },
            Seal = Hash("restore\n" + id + "\n" + info.Length.ToString(CultureInfo.InvariantCulture) + "\n" + info.LastWriteTimeUtc.Ticks.ToString(CultureInfo.InvariantCulture)) };
    }
    static int Restore(Cli.Request r,string home,Preferences prefs,Plan plan) {
        string id = r.Words[1], file = SnapshotFile(home,prefs,id), history = CliExtras.History(home,prefs);
        if (file == null) return Cli.Fail(Cli.NoGame,"not_found","no snapshot " + id,"missing.save");
        var before = new HashSet<string>(Archives.History(history).Select(s => s.Path),StringComparer.OrdinalIgnoreCase);
        try { Archives.Restore(file,prefs,history,BuildId()); }
        catch (Problem e) { return Cli.Fail(Cli.Refused,null,CliExtras.English.Error(e)); }
        catch (IOException e) { return Cli.Fail(Cli.Failed,null,"the saves could not be restored: " + e.Message); }
        var kept = Archives.History(history).FirstOrDefault(s => !before.Contains(s.Path) && s.Info != null && s.Info.reason == "beforeRestore");
        string backup = kept != null ? CliExtras.SaveId(kept) : null;
        Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","saves"}, {"mode","restore"}, {"game",plan.Game}, {"restored",id}, {"backup",backup} },
            "Restored the saves from " + id + (backup != null ? "; the saves replaced are kept as " + backup : "") + ".");
        return Cli.Ok;
    }

    static Plan ModPlan(Cli.Request r,string home,Preferences prefs,out int code) {
        code = Cli.Ok;
        string name = r.Words[0];
        bool on = r.Sub == "enable";
        if (!Mods.ValidName(name)) { code = Cli.Fail(Cli.Usage,"bad_id","a mod's name: its file name, such as mod.dll (see \"mods list\")"); return null; }
        var enabled = CliExtras.ModNames(prefs);
        var found = Mods.Scan(CliExtras.ModFolders());
        var file = found.FirstOrDefault(f => Files.Names.Equals(f.Name,name));
        bool isOn = enabled.Contains(name,Files.Names);
        if (on && file == null) { code = Cli.Fail(Cli.NoGame,"not_found","no mod " + name + " in the mods folder (see \"mods list\")","missing.mod"); return null; }
        if (!on && !isOn && file == null) { code = Cli.Fail(Cli.NoGame,"not_found","no mod " + name + " (see \"mods list\")","missing.mod"); return null; }
        if (on == isOn) return new Plan { Nothing = true, Game = null };
        if (CliExtras.WindowOpen(home)) { code = WindowBusy(); return null; }
        if (EngineRuns()) { code = Busy(); return null; }
        string shown = file != null ? file.Name : name;
        return new Plan { Kind = on ? "mod-on" : "mod-off", Detail = "agentConsentMod", Args = new object[]{ shown }, Seal = Hash("mod\n" + shown + "\n" + on + "\n" + String.Join(";",enabled)) };
    }
    static int SetMod(Cli.Request r,string home,Plan plan) {
        string name = r.Words[0];
        bool on = r.Sub == "enable";
        Preferences fresh;
        try { fresh = Preferences.Load(home); } catch (Problem e) { return Cli.Fail(Cli.Refused,null,CliExtras.English.Error(e)); }
        var found = Mods.Scan(CliExtras.ModFolders()).FirstOrDefault(f => Files.Names.Equals(f.Name,name));
        string shown = found != null ? found.Name : (fresh.mods ?? new List<string>()).FirstOrDefault(n => Files.Names.Equals(n,name)) ?? name;
        if (fresh.mods == null) fresh.mods = new List<string>();
        Mods.Toggle(fresh.mods,shown,on);
        try { fresh.Write(home); } catch (IOException e) { return Cli.Fail(Cli.Failed,null,"the launcher's settings could not be written: " + e.Message); }
        Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","mods"}, {"name",shown}, {"enabled",on} },(on ? "Turned on " : "Turned off ") + shown + " (from the next start).");
        return Cli.Ok;
    }

    static Plan ClearPlan(Cli.Request r,string home,Preferences prefs,out int code) {
        var g = Game(prefs,r.Game,out code);
        if (g == null) return null;
        if (CliExtras.WindowOpen(home)) { code = WindowBusy(); return null; }
        if (EngineRuns()) { code = Busy(); return null; }
        string console = g.console ?? prefs.console ?? "series-x";
        long bytes = CliExtras.FolderBytes(Engine.CacheFor(prefs.ActiveCache,console));
        return new Plan { Kind = "shaders-clear", Game = g.Title, Entry = g, Detail = "agentConsentShadersClearHint", Args = new object[]{ console,CliExtras.Gb(bytes) },
            Seal = Hash("clear\n" + g.Title + "\n" + console) };
    }
    static int ClearShaders(string home,Preferences prefs,Plan plan) {
        Preferences fresh;
        try { fresh = Preferences.Load(home); } catch (Problem e) { return Cli.Fail(Cli.Refused,null,CliExtras.English.Error(e)); }
        var g = fresh.library.FirstOrDefault(x => x != null && x.Title == plan.Entry.Title && x.path == plan.Entry.path) ?? plan.Entry;
        string console = g.console ?? fresh.console ?? "series-x";
        long bytes = CliExtras.FolderBytes(Engine.CacheFor(fresh.ActiveCache,console));
        try { Files.ClearConsoleCache(fresh.ActiveCache,console); }
        catch (Problem e) { return Cli.Fail(Cli.Refused,null,CliExtras.English.Error(e)); }
        catch (IOException e) { return Cli.Fail(Cli.Failed,null,"the shader cache could not be cleared: " + e.Message); }
        foreach (var x in fresh.library.Where(x => x != null)) x.Forget(console);
        try { fresh.Write(home); } catch (IOException e) { return Cli.Fail(Cli.Failed,null,"the launcher's settings could not be written: " + e.Message); }
        Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","shaders"}, {"mode","clear"}, {"game",plan.Game}, {"console",console}, {"cleared_mb",bytes >> 20} },
            "Cleared the " + console + " shader cache (" + CliExtras.Gb(bytes) + "); the next start prepares the shaders again.");
        return Cli.Ok;
    }

    static string KeysText(Cli.Request r,out int code) {
        code = Cli.Ok;
        string text;
        try { text = Cli.Input(r); }
        catch (InvalidDataException) { code = Cli.Fail(Cli.Refused,"too_large","the input is larger than 64 KB"); return null; }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; code = Cli.Fail(Cli.Usage,null,"cannot read the standard input: " + e.Message); return null; }
        Dictionary<string,object> doc = null;
        try { doc = Files.Json.Deserialize<Dictionary<string,object>>(text); } catch (Exception e) { if (!(e is ArgumentException || e is InvalidOperationException)) throw; }
        if (doc == null) { code = Cli.Fail(Cli.Refused,null,"not a JSON object: {\"bindings\": {\"keys\": {\"Action\": \"Key\"}}}"); return null; }
        var sections = doc.Get("bindings") as Dictionary<string,object> ?? doc;
        var b = new StringBuilder(GameMenu.ShareTag + "\n" + GameMenu.ShareMade + Product.Version + "\n");
        foreach (var section in sections) {
            var entries = section.Value as Dictionary<string,object>;
            if (!GameMenu.SharedSection(section.Key) || entries == null || section.Key.IndexOfAny(new[]{'[',']','\n','\r','#'}) >= 0) {
                code = Cli.Fail(Cli.Refused,null,section.Key + ": not a section of the keys (keys, keys.*, pad, mouse, sticks, on_foot, steering, dualsense, prompts)"); return null;
            }
            b.Append("\n[" + section.Key + "]\n");
            foreach (var entry in entries) {
                if (entry.Key.Length == 0 || entry.Key.Length > 64 || !entry.Key.All(c => Char.IsLetterOrDigit(c) || c == '_' || c == '.' || c == '-')) {
                    code = Cli.Fail(Cli.Refused,null,section.Key + "." + entry.Key + ": not a key's name"); return null;
                }
                string value;
                if (entry.Value is string) {
                    string s = (string)entry.Value;
                    if (s.Length > 128 || s.Any(Char.IsControl)) { code = Cli.Fail(Cli.Refused,null,section.Key + "." + entry.Key + ": a value of 128 characters at most"); return null; }
                    value = "\"" + s.Replace("\\","\\\\").Replace("\"","\\\"") + "\"";
                } else if (entry.Value is bool) value = (bool)entry.Value ? "true" : "false";
                else if (entry.Value is int || entry.Value is long || entry.Value is decimal || entry.Value is double)
                    value = Convert.ToString(entry.Value,CultureInfo.InvariantCulture);
                else { code = Cli.Fail(Cli.Refused,null,section.Key + "." + entry.Key + ": a text, a number or true/false"); return null; }
                b.Append(entry.Key + " = " + value + "\n");
            }
        }
        string file = b.ToString();
        if (!GameMenu.KeysFile(file) || GameMenu.SharedEntries(file) == 0) { code = Cli.Fail(Cli.Refused,null,"no key in the input"); return null; }
        return file;
    }
    static List<string> KeyHomes(string home,Preferences prefs) {
        var homes = new List<string> { home };
        foreach (var g in prefs.library.Where(x => x != null)) {
            string t = CliInfo.TitleHome(home,g);
            if (Confined.FileExists(home,OverlayKey.PathIn(t))) homes.Add(t);
        }
        return homes;
    }
    static Plan ControlsPlan(Cli.Request r,string home,Preferences prefs,out int code) {
        string file = KeysText(r,out code);
        if (file == null) return null;
        if (Held(r)) { code = Busy(); return null; }
        int entries = GameMenu.SharedEntries(file);
        return new Plan { Kind = "controls", Changes = new List<string>(), Detail = "agentConsentControlsHint", Args = new object[]{ entries,KeyHomes(home,prefs).Count },
            Seal = Hash("controls\n" + file) };
    }
    static int ImportControls(Cli.Request r,string home,Preferences prefs,Plan plan) {
        int code;
        string file = KeysText(r,out code);
        if (file == null) return code;
        string stamp = DateTime.UtcNow.ToString("yyyyMMdd-HHmmss",CultureInfo.InvariantCulture);
        string folder = Path.Combine(AgentStore.Sub(home,AgentStore.Backups),"controls",stamp), reason;
        if (Confined.Check(home,folder,out reason) == null) return Cli.Fail(Cli.Refused,reason,"agent\\backups is outside the Indica folder");
        int n = 0;
        foreach (string keysHome in KeyHomes(home,prefs)) {
            string path = OverlayKey.PathIn(keysHome);
            try {
                string before = CliExtras.KeysText(home,keysHome);
                Confined.WriteText(home,Path.Combine(folder,(n == 0 ? "coroq" : Path.GetFileName(keysHome)) + ".toml"),before ?? "");
                OverlayKey.Change(keysHome,was => GameMenu.WithSharedKeys(was,file));
                n++;
            } catch (InvalidDataException) { return Cli.Fail(Cli.Refused,"too_large","a key file is larger than 256 KB"); }
            catch (IOException e) { return Cli.Fail(Cli.Failed,null,"the keys could not be written: " + e.Message); }
        }
        Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","controls"}, {"status","imported"}, {"files",n}, {"entries",GameMenu.SharedEntries(file)},
            {"backup","controls/" + stamp} },"Imported " + GameMenu.SharedEntries(file) + " key(s) into " + n + " file(s); the previous ones are kept in agent\\backups\\controls\\" + stamp + ".");
        return Cli.Ok;
    }
}
}
