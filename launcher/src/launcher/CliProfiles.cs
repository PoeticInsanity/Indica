// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;

namespace Coroq {
internal static class CliProfiles {
    internal static readonly string[] ProfileKeys = {"name","settings","saved_at","origin","changes"};
    internal static readonly string[] GetKeys = {"event","schema","command","game","file","settings","refused","imposed","exists"};
    internal static readonly string[] ValidateKeys = {"event","schema","command","kind","valid","keys","constraints"};
    internal static string Folder(string home) { return AgentStore.Sub(home,AgentStore.Profiles); }
    internal static List<Presets.Preset> List(string home,List<object> unusable = null) {
        var found = new List<Presets.Preset>();
        foreach (string file in Confined.Entries(home,Folder(home),"*.json",false)) {
            string why;
            var p = Read(home,file,out why);
            if (p != null) found.Add(p);
            else if (unusable != null) unusable.Add(new Dictionary<string,object> { {"file","agent\\profiles\\" + Path.GetFileName(file)}, {"why",why} });
        }
        return found.OrderBy(p => p.Name,StringComparer.OrdinalIgnoreCase).ToList();
    }
    static Presets.Preset Read(string home,string file,out string why) {
        why = null;
        try {
            string held, text = Confined.ReadText(home,file,Presets.MostBytes,out held);
            if (text == null && held == Confined.InUse) { why = "another program holds it"; return null; }
            var p = Presets.Import(text);
            p.File = file; p.Merge = true;
            var doc = Confined.ReadJson(home,file,Presets.MostBytes);
            DateTime when;
            if (doc.Get("saved_at") is string && DateTime.TryParse((string)doc["saved_at"],CultureInfo.InvariantCulture,DateTimeStyles.AdjustToUniversal | DateTimeStyles.AssumeUniversal,out when)) p.Saved = when;
            return p;
        } catch (Exception e) {
            if (!(e is Problem || e is InvalidDataException || Diagnostics.Unavailable(e))) throw;
            why = e is Problem ? Words(e.Message,((Problem)e).Args) : Files.Reason(e);
            return null;
        }
    }
    static string Words(string key,params object[] about) {
        string said = new Locale("en","en").T(key,about).TrimEnd('.');
        return Char.ToLowerInvariant(said[0]) + said.Substring(1);
    }
    internal static string Unusable(string home,string name) {
        foreach (string file in Confined.Entries(home,Folder(home),"*.json",false)) {
            string why;
            if (Files.Names.Equals(Path.GetFileNameWithoutExtension(file),name) && Read(home,file,out why) == null) return "; agent\\profiles\\" + Path.GetFileName(file) + " is there but cannot be used: " + why;
        }
        return "";
    }
    internal static Presets.Preset Find(string home,string name) {
        return Presets.Find(PlayerPresets(home),name) ?? Presets.Find(List(home),name);
    }
    internal static List<Presets.Preset> PlayerPresets(string home) {
        string reason;
        if (!Confined.FolderExists(home,Presets.Folder(home)) || Confined.Folder(home,Presets.Folder(home),out reason) == null) return new List<Presets.Preset>();
        return Presets.List(home,file => { try { return Confined.ReadText(home,file,Presets.MostBytes); } catch (InvalidDataException) { return null; } });
    }
    internal static int Profile(Cli.Request r,string home) {
        switch (r.Sub) {
            case "show": {
                var p = Presets.Find(List(home),r.Words[0]);
                if (p == null) return Cli.Fail(Cli.NoGame,"not_found","no such agent profile: " + r.Words[0] + " (see \"profile list\")" + Unusable(home,r.Words[0]),"missing.profile");
                var d = Json(p);
                Cli.Say("result",new Dictionary<string,object>(d) { {"schema",Cli.Schema}, {"command","profile"} },p.Name + ": " + Files.Json.Serialize(p.Settings));
                return Cli.Ok;
            }
            case "delete": {
                var p = Presets.Find(List(home),r.Words[0]);
                if (p == null) return Cli.Fail(Cli.NoGame,"not_found","no such agent profile: " + r.Words[0] + Unusable(home,r.Words[0]),"missing.profile");
                if (r.ApprovedChange == null || r.ApprovedChange != CliGate.ChangeSeal(r,p))
                    return Cli.Fail(Cli.Consent,"consent_refused",r.ApprovedChange == null ? "the player did not allow this delete" : "the profile changed after the delete was allowed");
                string reason;
                string checkedFolder = Confined.Folder(home,Folder(home),out reason), file = Confined.Check(home,p.File,out reason);
                if (checkedFolder == null || file == null || !Files.Names.Equals(Path.GetDirectoryName(file),checkedFolder))
                    return Cli.Fail(Cli.Refused,"outside_root","the profile's file is outside the Indica folder");
                try { Confined.Delete(home,file); } catch (IOException e) { return Cli.Fail(Cli.Refused,"outside_root",e.Message); }
                Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","profile"}, {"name",p.Name}, {"status","deleted"} },"Deleted " + p.Name + ".");
                return Cli.Ok;
            }
            case "save": return Save(r,home);
            default: {
                var unusable = new List<object>();
                var list = List(home,unusable);
                foreach (var p in list) Cli.Say("profile",Json(p),p.Name + "  " + String.Join(", ",p.Settings.Keys));
                Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","profile"}, {"profiles",list.Count}, {"unusable",unusable} },(list.Count == 0 ? "No agent profile." : list.Count + " profile(s).")
                    + String.Concat(unusable.Cast<Dictionary<string,object>>().Select(u => Environment.NewLine + u["file"] + " is there but cannot be used: " + u["why"])));
                return Cli.Ok;
            }
        }
    }
    static Dictionary<string,object> Json(Presets.Preset p) {
        return new Dictionary<string,object> { {"name",p.Name}, {"settings",p.Settings}, {"saved_at",p.Saved == default(DateTime) ? null : p.Saved.ToString("yyyy-MM-dd'T'HH:mm:ss'Z'",CultureInfo.InvariantCulture)},
            {"origin","agent"}, {"changes",null} };
    }
    static string FromText(Cli.Request r,string home,out int code) {
        code = Cli.Ok;
        try { return Cli.Input(r); }
        catch (InvalidDataException) { code = Cli.Fail(Cli.Refused,"too_large","the input is larger than 64 KB"); return null; }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; code = Cli.Fail(Cli.Usage,null,"cannot read the standard input: " + e.Message); return null; }
    }
    static string Fail(out int code,int c,string reason,string message) { code = Cli.Fail(c,reason,message); return null; }
    static Dictionary<string,object> Wanted(Cli.Request r,string home,string text,Dictionary<string,object> changes) {
        var doc = new Dictionary<string,object>();
        if (r.From == null) {
            foreach (var s in r.Sets) doc[s.Key] = s.Value;
            return Keyed(home,doc,changes);
        } else {
            try { doc = Files.Json.Deserialize<Dictionary<string,object>>(text); } catch (Exception e) { if (!(e is ArgumentException || e is InvalidOperationException)) throw; doc = null; }
            if (doc == null) throw new ArgumentException("not a JSON object");
            if (object.Equals(doc.Get("format"),Presets.Format)) return Presets.Import(text).Settings;
        }
        return FromKeys(home,doc,changes);
    }
    internal static bool Holds(Cli.Request r,string home,Presets.Preset kept) {
        Func<Dictionary<string,object>,IEnumerable<string>> shown = settings => CliPlanner.Shown(settings).OrderBy(line => line,StringComparer.Ordinal);
        try { return shown(Wanted(r,home,r.Input,new Dictionary<string,object>())).SequenceEqual(shown(kept.Settings)); }
        catch (Exception e) { if (!(e is ArgumentException || e is Problem)) throw; return false; }
    }
    static int Save(Cli.Request r,string home) {
        string name = Presets.Clean(r.Words[0]);
        if (name == null || name.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0) return Cli.Fail(Cli.Usage,"bad_id","a profile's name: letters, digits, spaces, - and _, 40 at most");
        if (r.ApprovedChange == null) return Cli.Fail(Cli.Consent,"consent_refused","the player did not allow this save");
        if (r.From != null && r.Input == null) { int code0; if (FromText(r,home,out code0) == null) return code0; }
        if (r.ApprovedChange != CliGate.ChangeSeal(r,Presets.Find(List(home),name)))
            return Cli.Fail(Cli.Consent,"consent_refused","the profile changed (or appeared) after the save was allowed");
        Dictionary<string,object> settings;
        var changes = new Dictionary<string,object>();
        string text = null;
        if (r.From != null) { int code; text = FromText(r,home,out code); if (text == null) return code; }
        try { settings = Wanted(r,home,text,changes); }
        catch (Problem p) { return Cli.Fail(Cli.Refused,null,"refused: " + Words(p.Message,p.Args)); }
        catch (ArgumentException e) { return Cli.Fail(Cli.Refused,e.Message.StartsWith("forbidden",StringComparison.Ordinal) ? "forbidden_variable" : null,e.Message); }
        var refused = Presets.Refused(settings);
        if (refused.HasValue) return Cli.Fail(Cli.Refused,null,"refused: " + Words(refused.Value.Key,refused.Value.Value));
        var list = List(home);
        var same = Presets.Find(list,name);
        if (r.ApprovedChange != CliGate.ChangeSeal(r,same)) return Cli.Fail(Cli.Consent,"consent_refused","the profile changed (or appeared) after the save was allowed");
        if (same == null && list.Count >= Presets.Most) return Cli.Fail(Cli.Refused,null,"at most " + Presets.Most + " agent profiles: delete one first");
        string folder = Folder(home);
        string reason;
        if (Confined.Check(home,folder,out reason) == null) return Cli.Fail(Cli.Refused,reason,"agent\\profiles is outside the Indica folder");
        string file = same != null ? same.File : null;
        if (file == null) {
            var stem = new string(name.Select(c => Char.IsLetterOrDigit(c) || c == ' ' || c == '-' || c == '_' ? c : '_').ToArray()).Trim();
            file = Path.Combine(folder,(stem.Length == 0 ? "profile" : stem) + ".json");
            for (int n = 2; Confined.FileExists(home,file); n++) file = Path.Combine(folder,stem + " " + n.ToString(CultureInfo.InvariantCulture) + ".json");
        }
        var now = DateTime.UtcNow;
        var saved = new Dictionary<string,object> { {"format",Presets.Format}, {"version",Presets.Version}, {"name",name}, {"graphics_version",GraphicsSettings.Version},
            {"saved_at",now.ToString("yyyy-MM-dd'T'HH:mm:ss'Z'",CultureInfo.InvariantCulture)}, {"settings",settings} };
        try { Confined.WriteText(home,file,Files.Json.Serialize(saved),same != null); }
        catch (IOException e) { return Cli.Fail(Cli.Refused,"outside_root","agent\\profiles: " + e.Message); }
        Cli.Say("result",new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","profile"}, {"name",name}, {"settings",settings}, {"saved_at",saved["saved_at"]},
            {"origin","agent"}, {"changes",changes.Count > 0 ? changes : null}, {"status",same != null ? "replaced" : "saved"} },"Saved " + name + ": " + Files.Json.Serialize(settings));
        return Cli.Ok;
    }
    static bool ByKeys(Dictionary<string,object> doc) {
        return doc.Keys.Any(k => CliMatrix.Setting(k) != null || ProductNames.IsVariable(k)) || Presets.Refused(doc).HasValue && doc.Keys.Any(k => CliSettings.Find(k) != null);
    }
    static readonly Dictionary<string,string[]> Writes = new Dictionary<string,string[]> {
        {"frame_rate",new[]{"frame_rate_cap",MenuMap.TitlePrefix + "frame_rate"}}, {"upscaler",new[]{"upscaler"}}, {"upscaler_mode",new[]{"dlss_mode"}}, {"render_scale",new[]{"render_scale"}}, {"upscaler_sharpening",new[]{"sharpen"}},
        {"frame_generation",new[]{"frame_generation","frame_generation_multiplier"}}, {"frame_generator",new[]{"frame_generator"}}, {"reflex",new[]{"reflex"}},
        {"texture_detail",new[]{"texture_detail"}}, {"draw_distance",new[]{"draw_distance"}}, {"crowd_density",new[]{"crowd_density"}}, {"traffic_density",new[]{"traffic_density"}} };
    internal static Dictionary<string,object> FromKeys(string home,Dictionary<string,object> doc,Dictionary<string,object> changes) {
        if (doc.Count == 0) throw new ArgumentException("no setting given");
        if (ByKeys(doc)) return Keyed(home,GraphicsSettings.Flat(doc),changes);
        var refused = Presets.Refused(doc);
        if (refused.HasValue) throw new ArgumentException(Words(refused.Value.Key,refused.Value.Value));
        return doc;
    }
    static Dictionary<string,object> Keyed(string home,Dictionary<string,object> doc,Dictionary<string,object> changes) {
        var taken = new Dictionary<string,string>();
        foreach (var p in doc) {
            string reason, why = CliSettings.Take(taken,p.Key,CliSettings.Said(p.Value),out reason);
            if (why != null) throw new ArgumentException((reason == "forbidden_variable" ? "forbidden: " : "") + why);
        }
        foreach (var p in taken) {
            if (CliSettings.Find(p.Key).AtRest(p.Value)) throw new ArgumentException(p.Key + ": a profile holds values, leave the setting out for its default");
            if (!Presets.Portable(CliSettings.Find(p.Key).Path)) throw new ArgumentException(p.Key + ": this PC's own, never in a profile");
            changes[p.Key] = p.Value;
        }
        var g = GraphicsSettings.Defaults();
        CliSettings.Apply(g,taken);
        using (var temp = new Confined.Scratch(home)) {
            g.Save(temp.Path,"cli");
            var raw = GraphicsSettings.Flat(Files.Json.Deserialize<Dictionary<string,object>>(Confined.ReadText(home,GraphicsSettings.PathIn(temp.Path),Confined.MostSettings)));
            var kept = new Dictionary<string,object>();
            foreach (string key in taken.Keys) {
                string[] fields;
                if (!Writes.TryGetValue(key,out fields)) fields = new[]{CliSettings.Find(key).Path};
                foreach (string f in fields) if (raw.ContainsKey(f)) kept[f] = raw[f];
            }
            if (taken.ContainsKey("display.aspect") && !kept.ContainsKey("display.shape") && raw.Get("display.shape") != null) kept["display.shape"] = raw["display.shape"];
            if (kept.ContainsKey("frame_generation") && raw.ContainsKey("reflex") && !kept.ContainsKey("reflex") && (raw["frame_generation"] as string) != "off") kept["reflex"] = raw["reflex"];
            return GraphicsSettings.Nested(kept);
        }
    }

    internal static int Get(Cli.Request r,string home,Preferences prefs) {
        var g = CliInfo.Game(prefs,r.Game);
        if (g == null) return Cli.Fail(Cli.NoGame,"not_found","no such game in the library: " + r.Game + " (see \"list\")","missing.game");
        string path = GraphicsSettings.PathIn(CliInfo.TitleHome(home,g)), reason;
        GraphicsSettings gs;
        string text;
        try { text = Confined.ReadText(home,path,Confined.MostSettings,out reason); }
        catch (InvalidDataException) { return Cli.Fail(Cli.Refused,"too_large","the game's settings are larger than 1 MB"); }
        if (text == null && reason == Confined.InUse) return CliChanges.InUse();
        if (text == null && Confined.Check(home,path,out reason) == null) return Cli.Fail(Cli.Refused,"outside_root","the game's settings are outside the Indica folder");
        gs = text != null ? GraphicsSettings.FromText(text) : GraphicsSettings.Defaults();
        if (!gs.Exists && !r.Agent) { var shared = GraphicsSettings.FromText(Confined.ReadRootFile(home,GraphicsSettings.FileName,Confined.MostSettings)); if (shared.Exists) gs = shared; }
        var values = new Dictionary<string,object>();
        var imposed = new List<object>();
        foreach (var s in CliSettings.All) {
            values[s.Key] = (s.Key == CliSettings.Console ? Shell.NextConsoleOf(gs.ConsoleRequest,g.console,prefs.console) : CliSettings.Chosen(gs,s)) ?? CliSettings.Rest;
            string env = CliSettings.Imposed(s);
            if (env != null) imposed.Add(new Dictionary<string,object> { {"key",s.Key}, {"variable",s.Env}, {"value",env.Length == 0 ? null : env} });
        }
        var said = new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","settings"}, {"game",g.Title}, {"file",AgentStore.Masked(home,path)}, {"settings",values},
            {"refused",gs.Refused.Cast<object>().ToList()}, {"imposed",imposed}, {"exists",gs.Exists} };
        Cli.Say("result",said,g.Title + ": " + String.Join(", ",CliSettings.All.Where(s => !s.AtRest((string)values[s.Key]) && (s.Menu != null || (string)values[s.Key] != s.Default)).Select(s => s.Key + "=" + values[s.Key]))
            + (gs.Refused.Count > 0 ? Environment.NewLine + "refused (read at their defaults): " + String.Join(", ",gs.Refused.ToArray()) : "")
            + (imposed.Count > 0 ? Environment.NewLine + "imposed by a variable: " + String.Join(", ",imposed.Cast<Dictionary<string,object>>().Select(i => i["key"] + " (" + i["variable"] + ")")) : ""));
        return Cli.Ok;
    }
    internal static int Validate(Cli.Request r,string home) {
        int code;
        string text = FromText(r,home,out code);
        if (text == null) return code;
        Dictionary<string,object> doc;
        try { doc = Files.Json.Deserialize<Dictionary<string,object>>(text); } catch (Exception e) { if (!(e is ArgumentException || e is InvalidOperationException)) throw; doc = null; }
        if (doc == null) return Cli.Fail(Cli.Refused,null,"not a JSON object");
        string kind;
        var keys = new List<object>();
        var constraints = new List<object>();
        if (object.Equals(doc.Get("format"),Presets.Format)) {
            kind = "preset";
            string why = null;
            try { Presets.Import(text); } catch (Problem p) { why = Words(p.Message,p.Args); }
            var settings = doc.Get("settings") as Dictionary<string,object> ?? new Dictionary<string,object>();
            foreach (var p in settings) {
                var one = Presets.Refused(new Dictionary<string,object> { {p.Key,p.Value} });
                keys.Add(new Dictionary<string,object> { {"key",p.Key}, {"ok",!one.HasValue}, {"reason",one.HasValue ? one.Value.Key : null}, {"why",one.HasValue ? Words(one.Value.Key,one.Value.Value) : null} });
            }
            if (why != null && keys.Cast<Dictionary<string,object>>().All(k => (bool)k["ok"])) keys.Add(new Dictionary<string,object> { {"key","(file)"}, {"ok",false}, {"reason",why} });
        } else if (ByKeys(doc)) {
            kind = "settings";
            var values = new Dictionary<string,string>();
            foreach (var p in GraphicsSettings.Flat(doc)) {
                string reason, why = CliSettings.Take(values,p.Key,CliSettings.Said(p.Value),out reason);
                keys.Add(new Dictionary<string,object> { {"key",p.Key}, {"ok",why == null}, {"reason",reason}, {"why",why} });
            }
            var g = GraphicsSettings.Defaults();
            CliSettings.Apply(g,values);
            string broken = CliSettings.Broken(g,values);
            if (broken != null) constraints.Add(broken);
        } else {
            kind = "graphics";
            foreach (var p in doc) {
                var one = Presets.Refused(new Dictionary<string,object> { {p.Key,p.Value} });
                keys.Add(new Dictionary<string,object> { {"key",p.Key}, {"ok",!one.HasValue}, {"reason",one.HasValue ? one.Value.Key : null}, {"why",one.HasValue ? Words(one.Value.Key,one.Value.Value) : null} });
            }
        }
        bool valid = keys.Cast<Dictionary<string,object>>().All(k => (bool)k["ok"]) && constraints.Count == 0;
        var said = new Dictionary<string,object> { {"schema",Cli.Schema}, {"command","settings"}, {"kind",kind}, {"valid",valid}, {"keys",keys}, {"constraints",constraints} };
        Cli.Say("result",said,(valid ? "valid" : "not valid") + " (" + kind + ")" + String.Concat(keys.Cast<Dictionary<string,object>>().Where(k => !(bool)k["ok"])
            .Select(k => Environment.NewLine + "  " + k["key"] + ": " + (k.Get("why") ?? k["reason"]))) + String.Concat(constraints.Select(c => Environment.NewLine + "  " + c)));
        return valid ? Cli.Ok : Cli.Refused;
    }
}
}
