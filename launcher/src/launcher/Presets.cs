// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class Presets {
    internal const string Format = "coroq-preset";
    internal const int Version = 1, MostName = 40, Most = 50;
    internal static readonly HashSet<string> Left = new HashSet<string>(new[]{"format","version","updated_by","updated_at","language","console_request","recommended","preset","custom"});
    internal const string OfThisPc = "vram_limit_mb";
    static readonly Dictionary<string,string[]> Machine = new Dictionary<string,string[]> {
        {"display",new[]{"monitor","monitor_id"}}, {"audio",new[]{"device","device_name"}} };
    internal static readonly Dictionary<string,string[]> ThisScreen = new Dictionary<string,string[]> {
        {"display",new[]{"color_filter","hdr","hdr_look","hdr_peak","hdr_paper_white","hdr_black","refresh"}},
        {"title_settings",new[]{"gamma","hdr_peak_brightness","hdr_black_level","hdr_brightness"}} };

    internal static bool Portable(string key) {
        int dot = key.IndexOf('.');
        string name = dot < 0 ? key : key.Substring(0,dot);
        string[] here;
        return name != OfThisPc && !Left.Contains(name) && !(dot > 0 && Machine.TryGetValue(name,out here) && here.Contains(key.Substring(dot + 1)));
    }
    internal static bool OfThisScreen(string key) {
        int dot = key.IndexOf('.');
        string[] here;
        return dot > 0 && ThisScreen.TryGetValue(key.Substring(0,dot),out here) && here.Contains(key.Substring(dot + 1));
    }
    internal static bool SameName(string a,string b) { return a != null && b != null && String.Equals(a,b,StringComparison.CurrentCultureIgnoreCase); }

    internal const int MostBytes = 64 * 1024;
    static bool Num(object v,out double d) {
        d = 0;
        if (v is int) d = (int)v; else if (v is long) d = (long)v; else if (v is decimal) d = (double)(decimal)v; else if (v is double) d = (double)v; else return false;
        return !Double.IsNaN(d) && !Double.IsInfinity(d);
    }
    static Func<object,bool> Word(params string[] allowed) { return v => v is string && allowed.Contains((string)v); }
    static Func<object,bool> WordOrNull(params string[] allowed) { return v => v == null || (v is string && allowed.Contains((string)v)); }
    static Func<object,bool> IntIn(params long[] allowed) { return v => { double d; return Num(v,out d) && d == Math.Floor(d) && allowed.Contains((long)d); }; }
    static Func<object,bool> IntInOrNull(int[] allowed) { var whole = IntIn(Longs(allowed)); return v => v == null || whole(v); }
    static Func<object,bool> IntRange(long least,long most) { return v => { double d; return Num(v,out d) && d == Math.Floor(d) && d >= least && d <= most; }; }
    static Func<object,bool> NumRange(double least,double most) { return v => { double d; return Num(v,out d) && d >= least && d <= most; }; }
    static readonly Func<object,bool> BoolOrNull = v => v == null || v is bool;
    static Func<object,bool> NumRangeOrNull(double least,double most) { var number = NumRange(least,most); return v => v == null || number(v); }
    static long[] Longs(IEnumerable<int> values) { return values.Select(x => (long)x).ToArray(); }
    static readonly Dictionary<string,Func<object,bool>> Fields = WithSwitches(new Dictionary<string,Func<object,bool>> {
        {"frame_rate_cap",IntIn(Longs(GraphicsSettings.Caps))},
        {"upscaler",Word(GraphicsSettings.Upscalers.Concat(new[]{GraphicsSettings.Auto,"native"}).ToArray())}, {"dlss_mode",Word(GraphicsSettings.DlssModes)},
        {"render_scale",IntRange(GraphicsSettings.RenderScaleLeast,100)}, {"frame_generation",Word(GraphicsSettings.FrameGenerations)},
        {"frame_generation_multiplier",IntIn(Longs(GraphicsSettings.Multipliers))}, {"frame_generator",WordOrNull(GraphicsSettings.FrameGenerators.Where(x => x != null).ToArray())},
        {"reflex",Word(GraphicsSettings.Reflexes)}, {"anti_lag",v => v is bool},
        {"ray_tracing_mode",WordOrNull("console","dxr","off")}, {"sharpen",NumRange(0,1)}, {"dlss_preset",Word(GameMenu.Presets)},
        {"sharpen_dlss",NumRangeOrNull(0,1)}, {"sharpen_fsr",NumRangeOrNull(0,1)}, {"sharpen_xess",NumRangeOrNull(0,1)},
        {"dlss_sharpener",Word(GraphicsSettings.DlssSharpeners)},
        {"texture_budget",Word(GraphicsSettings.TextureBudgets)}, {"rt_off_light",Word(GraphicsSettings.RtOffLights)},
        {"anisotropic_filtering",Word(GraphicsSettings.Anisotropies)}, {"texture_sharpness",Word(GraphicsSettings.TextureSharpnesses)},
        {"alias_share",Word(GraphicsSettings.AliasShares)}, {"vram_limit_mb",IntIn(Longs(GameMenu.Limits))}, {"mfg_unlocker",BoolOrNull},
        {"dlss_fg_rtx2030",BoolOrNull}, {"xefg_mfg",BoolOrNull}, {"frame_generation_auto",BoolOrNull}, {"dlss_rr",BoolOrNull}, {"fsr_rr",BoolOrNull},
        {"frame_rate_cap_frames",WordOrNull(GraphicsSettings.CapFramesWords)},
        {"frame_rate_vrr",BoolOrNull}, {"background_frame_cap",IntInOrNull(GraphicsSettings.BackgroundCaps)},
        {"first_person",BoolOrNull}, {"first_person_fov",IntInOrNull(GraphicsSettings.FirstPersonFovs)}, {"rain_fix",BoolOrNull},
        {"fov_on_foot",IntInOrNull(GraphicsSettings.CameraFovs)}, {"fov_vehicle",IntInOrNull(GraphicsSettings.CameraFovs)},
        {"vignette",BoolOrNull}, {"depth_of_field",BoolOrNull}, {"heat_haze",BoolOrNull},
        {"dark_edges",BoolOrNull}, {"aim_vignette",BoolOrNull}, {"speed_vignette",BoolOrNull}, {"film_grain",BoolOrNull}, {"lens_flares",BoolOrNull},
        {"texture_detail",v => IntRange(0,2)(v) || Word(GraphicsSettings.TextureDetailWords)(v)},
        {"draw_distance",IntInOrNull(GraphicsSettings.DrawDistances)}, {"crowd_density",IntInOrNull(GraphicsSettings.Densities)}, {"traffic_density",IntInOrNull(GraphicsSettings.Densities)},
        {"process_priority",Word(GraphicsSettings.ProcessPriorities)}, {"cpu_placement",Word(GraphicsSettings.CpuPlacements)},
        {"efficient_cores",Word(GraphicsSettings.EfficientCoreUses)}, {"pipeline_workers",IntIn(Longs(GraphicsSettings.PipelineWorkerCounts))}, {"keep_awake",v => v is bool},
        {"vendor_latency",v => v is bool},
        {"frame_warp",v => v is bool}, {"frame_warp_reach",IntIn(Longs(GraphicsSettings.FrameWarpReaches))}, {"frame_warp_edges",Word(GraphicsSettings.FrameWarpEdgeFills)} });
    static Dictionary<string,Func<object,bool>> WithSwitches(Dictionary<string,Func<object,bool>> fields) {
        foreach (var s in SwitchKeys.All) fields[s.Key] = Word(s.Words);
        return fields;
    }
    static readonly Dictionary<string,Func<object,bool>> DisplayFields = new Dictionary<string,Func<object,bool>> {
        {"mode",Word(GraphicsSettings.DisplayModes)}, {"width",IntRange(320,16384)}, {"height",IntRange(320,16384)},
        {"tearing",v => v is bool}, {"refresh",NumRange(1,1000)}, {"shape",Word(OutputShapes.Shapes)}, {"lines",IntRange(720,2160)}, {"wide_ui",Word(OutputShapes.WideUis)}, {"aspect",Word(GraphicsSettings.Aspects)},
        {"color_filter",IntInOrNull(GraphicsSettings.ColorFilters)}, {"hdr",Word(GraphicsSettings.HdrModes)}, {"hdr_look",Word(GraphicsSettings.HdrLooks)}, {"hdr_peak",IntInOrNull(GraphicsSettings.HdrPeaks)},
        {"hdr_paper_white",IntInOrNull(GraphicsSettings.HdrPaperWhites)}, {"hdr_black",IntInOrNull(GraphicsSettings.HdrBlacks)} };
    static readonly Dictionary<string,Func<object,bool>> AudioFields = new Dictionary<string,Func<object,bool>> {
        {"channels",Word(GraphicsSettings.AudioChannels)}, {"volume",IntRange(0,100)}, {"mute_unfocused",v => v is bool}, {"latency",Word(GraphicsSettings.AudioLatencies)} };
    static string Choice(object v) {
        double d;
        if (v is string) return (string)v;
        return Num(v,out d) && d == Math.Floor(d) && d >= 0 ? ((long)d).ToString(CultureInfo.InvariantCulture) : null;
    }
    internal static KeyValuePair<string,string>? Refused(Dictionary<string,object> settings) {
        if (settings == null || settings.Count == 0) return new KeyValuePair<string,string>("presetBadEmpty","");
        foreach (var pair in settings) {
            Func<object,bool> ok;
            if (MenuMap.Retired.Contains(pair.Key)) continue;
            if (pair.Key == "title_settings") {
                var picks = pair.Value as Dictionary<string,object>;
                if (picks == null || picks.Count > 128) return new KeyValuePair<string,string>("presetBadValue",pair.Key);
                foreach (var pick in picks) {
                    if (MenuMap.Retired.Contains(MenuMap.TitlePrefix + pick.Key)) continue;
                    var s = GameMenu.Settings.FirstOrDefault(x => x.Key == pick.Key);
                    if (s == null) return new KeyValuePair<string,string>("presetBadKey","title_settings." + pick.Key);
                    string said = Choice(pick.Value);
                    if (said == null || s.Choices == null || !s.Choices.Contains(said)) return new KeyValuePair<string,string>("presetBadValue","title_settings." + pick.Key);
                }
            } else if (pair.Key == "display" || pair.Key == "audio") {
                var inner = pair.Value as Dictionary<string,object>;
                if (inner == null) return new KeyValuePair<string,string>("presetBadValue",pair.Key);
                var known = pair.Key == "display" ? DisplayFields : AudioFields;
                foreach (var field in inner) {
                    if (!known.TryGetValue(field.Key,out ok)) return new KeyValuePair<string,string>("presetBadKey",pair.Key + "." + field.Key);
                    if (!ok(field.Value)) return new KeyValuePair<string,string>("presetBadValue",pair.Key + "." + field.Key);
                }
                if (pair.Key == "display" && inner.ContainsKey("width") != inner.ContainsKey("height")) return new KeyValuePair<string,string>("presetBadValue","display.width");
            } else {
                if (!Fields.TryGetValue(pair.Key,out ok)) return new KeyValuePair<string,string>("presetBadKey",pair.Key);
                if (pair.Key == "vram_limit_mb" && VideoBudget.Wide)
                    ok = v => (v is int || v is long) && VideoBudget.Accepts(Convert.ToInt64(v));
                if (!ok(pair.Value)) return new KeyValuePair<string,string>("presetBadValue",pair.Key);
            }
        }
        return null;
    }
    internal static Dictionary<string,object> Shared(Dictionary<string,object> settings) {
        var shared = new Dictionary<string,object>();
        foreach (var pair in settings ?? new Dictionary<string,object>()) {
            if (pair.Key == OfThisPc || !MenuMap.Shown(pair.Key)) continue;
            object value = pair.Value;
            var inner = value as Dictionary<string,object>;
            if (inner != null && (pair.Key == "display" || pair.Key == "audio" || pair.Key == "title_settings")) {
                var kept = new Dictionary<string,object>();
                foreach (var field in inner) {
                    var one = new Dictionary<string,object> { {pair.Key,new Dictionary<string,object> { {field.Key,field.Value} }} };
                    if (Refused(one) == null) kept[field.Key] = field.Value;
                }
                if (pair.Key == "display" && kept.ContainsKey("width") != kept.ContainsKey("height")) { kept.Remove("width"); kept.Remove("height"); }
                if (kept.Count > 0) shared[pair.Key] = kept;
                continue;
            }
            if (Refused(new Dictionary<string,object> { {pair.Key,value} }) == null) shared[pair.Key] = value;
        }
        foreach (var own in ThisScreen) {
            object got;
            var inner = shared.TryGetValue(own.Key,out got) ? got as Dictionary<string,object> : null;
            if (inner == null) continue;
            foreach (string field in own.Value) inner.Remove(field);
            if (inner.Count == 0) shared.Remove(own.Key);
        }
        return shared;
    }
    internal static Preset Received(Preset theirs,Dictionary<string,object> mine) {
        var settings = new Dictionary<string,object>(theirs.Settings);
        foreach (var own in ThisScreen) {
            object got;
            var given = settings.TryGetValue(own.Key,out got) ? got as Dictionary<string,object> : null;
            var inner = given != null ? new Dictionary<string,object>(given) : new Dictionary<string,object>();
            var here = mine != null && mine.TryGetValue(own.Key,out got) ? got as Dictionary<string,object> : null;
            foreach (string field in own.Value) {
                inner.Remove(field);
                object v;
                if (here != null && here.TryGetValue(field,out v)) inner[field] = v;
            }
            if (inner.Count > 0) settings[own.Key] = inner; else settings.Remove(own.Key);
        }
        return new Preset { Name = theirs.Name, Of = theirs.Of, Hardware = theirs.Hardware, Settings = settings };
    }
    internal static string CleanHardware(string text) {
        if (text == null) return null;
        var kept = new string(text.Where(c => !Char.IsControl(c)).ToArray()).Trim();
        if (kept.Length > 160) kept = kept.Substring(0,160).TrimEnd();
        return kept.Length == 0 ? null : kept;
    }
    internal static string Export(Preset p) {
        var doc = new Dictionary<string,object> { {"format",Format}, {"version",Version}, {"name",p.Name}, {"graphics_version",p.Of}, {"settings",Shared(p.Settings)} };
        if (!String.IsNullOrEmpty(p.Hardware)) doc["hardware"] = p.Hardware;
        return Files.Json.Serialize(doc);
    }
    internal static string ReadFile(string path) {
        try {
            using (var stream = new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.Read)) {
                if (stream.Length > MostBytes) throw new Problem("presetBadFormat");
                var bytes = new byte[MostBytes + 1];
                int total = 0, n;
                while (total < bytes.Length && (n = stream.Read(bytes,total,bytes.Length - total)) > 0) total += n;
                if (total > MostBytes) throw new Problem("presetBadFormat");
                int skip = total >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF ? 3 : 0;
                return new System.Text.UTF8Encoding(false,true).GetString(bytes,skip,total - skip);
            }
        } catch (System.Text.DecoderFallbackException) { throw new Problem("presetBadFormat"); }
    }
    internal static Preset Import(string text) {
        if (text == null || text.Length > MostBytes || !StrictJson.IsObject(text)) throw new Problem("presetBadFormat");
        Dictionary<string,object> doc;
        try { doc = Files.Json.Deserialize<Dictionary<string,object>>(text); }
        catch (Exception e) { if (!(e is ArgumentException || e is InvalidOperationException)) throw; doc = null; }
        object format, version, name, of, settings, hardware = null;
        if (doc == null || doc.Keys.Any(k => k != "format" && k != "version" && k != "name" && k != "graphics_version" && k != "settings" && k != "saved_at" && k != "hardware")
            || !doc.TryGetValue("format",out format) || !object.Equals(format,Format) || !doc.TryGetValue("version",out version) || !(version is int) || (int)version < 1 || (int)version > Version)
            throw new Problem("presetBadFormat");
        if (doc.TryGetValue("hardware",out hardware) && hardware != null && !(hardware is string)) throw new Problem("presetBadFormat");
        if (!doc.TryGetValue("name",out name) || !(name is string) || Clean((string)name) == null || ((string)name).Length > MostName * 2) throw new Problem("presetBadName");
        int graphics = GraphicsSettings.Version;
        if (doc.TryGetValue("graphics_version",out of)) { if (!(of is int) || (int)of < 1) throw new Problem("presetBadFormat"); graphics = (int)of; }
        if (graphics > GraphicsSettings.Version) throw new Problem("presetNewer");
        if (!doc.TryGetValue("settings",out settings) || !(settings is Dictionary<string,object>)) throw new Problem("presetBadFormat");
        var held = MenuMap.PresetIntoPlace((Dictionary<string,object>)settings);
        var refused = Refused(held);
        if (refused.HasValue) throw new Problem(refused.Value.Key,refused.Value.Value);
        foreach (string key in held.Keys.Where(k => !MenuMap.Shown(k)).ToList()) held.Remove(key);
        return new Preset { Name = Clean((string)name), Of = graphics, Hardware = CleanHardware(hardware as string), Settings = held };
    }
    internal sealed class Preset {
        internal string Name, File, Hardware;
        internal DateTime Saved;
        internal int Of = GraphicsSettings.Version;
        internal Dictionary<string,object> Settings = new Dictionary<string,object>();
        internal bool Merge, Whole;
    }
    internal static string Folder(string home) { return Path.Combine(home,"presets"); }
    internal static string Clean(string name) {
        var kept = new string((name ?? "").Where(c => !Char.IsControl(c)).ToArray()).Trim();
        if (kept.Length > MostName) kept = kept.Substring(0,MostName).TrimEnd();
        return kept.Length == 0 ? null : kept;
    }
    internal static List<Preset> List(string home) { return List(home,System.IO.File.ReadAllText); }
    internal static List<Preset> List(string home,Func<string,string> read) {
        var found = new List<Preset>();
        string folder = Folder(home);
        if (!Directory.Exists(folder)) return found;
        foreach (string file in Directory.GetFiles(folder,"*.json")) {
            try {
                string text = read(file);
                if (text == null) continue;
                var doc = Files.Json.Deserialize<Dictionary<string,object>>(text);
                object format, name, settings, of, saved, hardware;
                if (doc == null || !doc.TryGetValue("format",out format) || !object.Equals(format,Format)) continue;
                if (!doc.TryGetValue("name",out name) || Clean(name as string) == null || !doc.TryGetValue("settings",out settings) || !(settings is Dictionary<string,object>)) continue;
                var p = new Preset { Name = Clean((string)name), File = file, Settings = MenuMap.PresetIntoPlace((Dictionary<string,object>)settings) };
                if (doc.TryGetValue("hardware",out hardware) && hardware is string) p.Hardware = CleanHardware((string)hardware);
                if (doc.TryGetValue("graphics_version",out of) && of is int) p.Of = (int)of;
                DateTime when;
                if (doc.TryGetValue("saved_at",out saved) && DateTime.TryParse(saved as string,CultureInfo.InvariantCulture,DateTimeStyles.AdjustToUniversal | DateTimeStyles.AssumeUniversal,out when)) p.Saved = when;
                found.Add(p);
            } catch (Exception e) { if (!(e is ArgumentException || e is InvalidOperationException || Diagnostics.Unavailable(e))) throw; }
        }
        return found.OrderBy(p => p.Name,StringComparer.CurrentCultureIgnoreCase).ToList();
    }
    internal static Preset Find(IEnumerable<Preset> list,string name) { return list.FirstOrDefault(p => SameName(p.Name,name)); }
    internal static Dictionary<string,object> Kept(Dictionary<string,object> graphics) {
        var kept = new Dictionary<string,object>();
        foreach (var pair in graphics ?? new Dictionary<string,object>()) if (!Left.Contains(pair.Key)) kept[pair.Key] = pair.Value;
        return kept;
    }
    internal static Preset Save(string home,string name,Dictionary<string,object> graphics,DateTime now,string hardware = null) {
        name = Clean(name);
        if (name == null) throw new ArgumentException("name");
        var list = List(home);
        var same = Find(list,name);
        if (same == null && list.Count >= Most) throw new Problem("presetsFull",Most.ToString(CultureInfo.InvariantCulture));
        string folder = Folder(home);
        Directory.CreateDirectory(folder);
        string file = same != null ? same.File : null;
        if (file == null) {
            var stem = new string(name.Select(c => Char.IsLetterOrDigit(c) || c == ' ' || c == '-' || c == '_' ? c : '_').ToArray()).Trim();
            if (stem.Length == 0) stem = "preset";
            file = Path.Combine(folder,stem + ".json");
            for (int n = 2; System.IO.File.Exists(file); n++) file = Path.Combine(folder,stem + " " + n.ToString(CultureInfo.InvariantCulture) + ".json");
        }
        var p = new Preset { Name = name, File = file, Saved = now, Hardware = CleanHardware(hardware), Settings = Kept(graphics) };
        p.Settings.Remove(OfThisPc);
        var doc = new Dictionary<string,object> { {"format",Format}, {"version",Version}, {"name",name}, {"graphics_version",p.Of},
            {"saved_at",now.ToUniversalTime().ToString("yyyy-MM-dd'T'HH:mm:ss'Z'",CultureInfo.InvariantCulture)}, {"settings",p.Settings} };
        if (p.Hardware != null) doc["hardware"] = p.Hardware;
        Files.WriteAtomic(file,Files.Json.Serialize(doc));
        return p;
    }
    internal static Dictionary<string,object> Applied(Dictionary<string,object> current,Preset p,DateTime now) {
        if (p.Merge) return Merged(current,p,now);
        if (!p.Whole) return Stamped(Picked(current,p),now);
        var next = new Dictionary<string,object>();
        foreach (var pair in current ?? new Dictionary<string,object>()) if (Left.Contains(pair.Key) && !GraphicsPresets.Marks.Contains(pair.Key)) next[pair.Key] = pair.Value;
        foreach (var pair in p.Settings) if (!Left.Contains(pair.Key) || GraphicsPresets.Marks.Contains(pair.Key)) next[pair.Key] = pair.Value;
        foreach (var machine in Machine) {
            object had; var mine = current != null && current.TryGetValue(machine.Key,out had) ? had as Dictionary<string,object> : null;
            object got; var theirs = next.TryGetValue(machine.Key,out got) ? got as Dictionary<string,object> : null;
            if (mine == null && theirs == null) continue;
            var merged = theirs != null ? new Dictionary<string,object>(theirs) : new Dictionary<string,object>();
            foreach (string field in machine.Value) {
                merged.Remove(field);
                object v; if (mine != null && mine.TryGetValue(field,out v)) merged[field] = v;
            }
            if (merged.Count > 0) next[machine.Key] = merged; else next.Remove(machine.Key);
        }
        return Stamped(next,now);
    }
    static Dictionary<string,object> Picked(Dictionary<string,object> current,Preset p) {
        var g = current == null ? new GraphicsSettings() : GraphicsSettings.Of(current);
        GraphicsPresets.Write(GraphicsPresets.OwnOf(p),g,new PresetPc());
        g.SetField(GraphicsPresets.Custom,null);
        return g.Written();
    }
    static Dictionary<string,object> Stamped(Dictionary<string,object> next,DateTime now) {
        next["format"] = GraphicsSettings.Format;
        if (!next.ContainsKey("version")) next["version"] = GraphicsSettings.Version;
        next["updated_by"] = "launcher"; next["updated_at"] = now.ToUniversalTime().ToString("yyyy-MM-dd'T'HH:mm:ss'Z'",CultureInfo.InvariantCulture);
        return GraphicsSettings.BoxLeft(next,false);
    }
    static Dictionary<string,object> Merged(Dictionary<string,object> current,Preset p,DateTime now) {
        var next = (Dictionary<string,object>)Overlay(current,new Dictionary<string,object>());
        foreach (var pair in p.Settings) if (!Left.Contains(pair.Key)) next[pair.Key] = Overlay(next.ContainsKey(pair.Key) ? next[pair.Key] : null,pair.Value);
        return Stamped(next,now);
    }
    static object Overlay(object under,object over) {
        var top = over as Dictionary<string,object>;
        if (top == null) return over;
        var lower = under as Dictionary<string,object>;
        var merged = lower != null ? new Dictionary<string,object>(lower) : new Dictionary<string,object>();
        foreach (var pair in top) { object had; merged[pair.Key] = Overlay(merged.TryGetValue(pair.Key,out had) ? had : null,pair.Value); }
        return merged;
    }
    internal static Dictionary<string,object> Planned(string readFrom,Preset p,DateTime now) { return Applied(Current(readFrom,p),p,now); }
    internal static void Store(string home,Dictionary<string,object> settings) {
        using (SettingsWriteLock.Hold(GraphicsSettings.FileName)) Write(GraphicsSettings.PathIn(home),settings);
    }
    internal static void Load(string home,Preset p,DateTime now) {
        string path = GraphicsSettings.PathIn(home);
        using (SettingsWriteLock.Hold(GraphicsSettings.FileName)) {
            var applied = Applied(Current(path,p),p,now);
            GraphicsSettings.LoadFile(path).KeepAside(path);
            Write(path,applied);
        }
    }
    internal static string WriteCopy(string gameFile,string folder,Preset p,DateTime now) {
        var applied = Applied(Current(gameFile,p),p,now);
        System.IO.Directory.CreateDirectory(folder);
        string path = GraphicsSettings.PathIn(folder);
        Write(path,applied);
        string notices = Path.Combine(Path.GetDirectoryName(gameFile),"notices-shown.json");
        if (System.IO.File.Exists(notices)) System.IO.File.Copy(notices,Path.Combine(folder,"notices-shown.json"),true);
        return path;
    }
    static Dictionary<string,object> Current(string path,Preset p) {
        if (p.Of > GraphicsSettings.Version) throw new Problem("presetNewer");
        var current = GraphicsSettings.LoadFile(path);
        current.NeedWritable(path);
        return current.Exists ? MenuMap.IntoPlace(Files.Json.Deserialize<Dictionary<string,object>>(System.IO.File.ReadAllText(path))) : null;
    }
    static void Write(string path,Dictionary<string,object> settings) {
        try { Files.WriteAtomic(path,Files.Json.Serialize(settings)); }
        catch (Exception e) {
            if (e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException) throw new Problem("graphicsUnwritable",path,Files.Reason(e));
            throw;
        }
    }
    internal static Preset Rename(string home,Preset p,string typed) {
        string name = Clean(typed);
        if (name == null) throw new Problem("presetBadName");
        var list = List(home);
        var same = p == null || p.File == null ? null : list.FirstOrDefault(x => String.Equals(x.File,p.File,StringComparison.OrdinalIgnoreCase));
        if (same == null) throw new Problem("presetMissing");
        var other = Find(list,name);
        if (other != null && other != same) throw new Problem("presetNameTaken",name);
        var doc = Files.Json.Deserialize<Dictionary<string,object>>(System.IO.File.ReadAllText(same.File));
        if (doc == null || !object.Equals(doc.Get("format"),Format)) throw new Problem("presetMissing");
        doc["name"] = name;
        Files.WriteAtomic(same.File,Files.Json.Serialize(doc));
        same.Name = name;
        return same;
    }
    internal static void Delete(Preset p) { if (p != null && p.File != null && System.IO.File.Exists(p.File)) System.IO.File.Delete(p.File); }
}
}
