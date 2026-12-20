// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class PresetInUse {
    internal const string FileName = "preset-in-use.json", Format = "coroq-preset-in-use";
    internal const int Version = 1, MostBytes = 16 * 1024, MostPlayers = 256;

    internal static string PathIn(string settings) { return Path.Combine(settings,FileName); }
    static bool PlayerId(string id) {
        return id == PlayerProfiles.DefaultId || (id != null && id.Length == 12 && id.All(c => (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f')));
    }

    internal static Dictionary<string,string> Read(string settings) {
        var map = new Dictionary<string,string>(StringComparer.Ordinal);
        try {
            var info = new FileInfo(PathIn(settings));
            if (!info.Exists || info.Length > MostBytes) return map;
            string text = File.ReadAllText(info.FullName);
            if (!StrictJson.IsObject(text)) return map;
            var doc = Files.Json.Deserialize<Dictionary<string,object>>(text);
            var players = doc.Get("players") as Dictionary<string,object>;
            if (!LegacyNames.Format(doc.Get("format"),Format) || !(doc.Get("version") is int) || (int)doc.Get("version") != Version || players == null) return map;
            foreach (var pair in players) {
                string name = pair.Value as string;
                if (map.Count < MostPlayers && PlayerId(pair.Key) && name != null && Presets.Clean(name) == name) map[pair.Key] = name;
            }
        } catch (Exception e) { if (!(e is ArgumentException || e is InvalidOperationException || Diagnostics.Unavailable(e))) throw; }
        return map;
    }
    static void Write(string settings,Dictionary<string,string> map) {
        string file = PathIn(settings);
        if (map.Count == 0) { if (File.Exists(file)) File.Delete(file); return; }
        var players = new Dictionary<string,object>();
        foreach (var pair in map.OrderBy(x => x.Key,StringComparer.Ordinal)) players[pair.Key] = pair.Value;
        Files.WriteAtomic(file,Files.Json.Serialize(new Dictionary<string,object> { {"format",Format}, {"version",Version}, {"players",players} }));
    }

    internal static string Of(string settings,string player) {
        string name;
        return Read(settings).TryGetValue(player,out name) ? name : null;
    }
    internal static Presets.Preset Find(string settings,string player,List<Presets.Preset> list) {
        string name = Of(settings,player);
        return name == null ? null : Presets.Find(list,name);
    }
    internal static void Set(string settings,string player,string name) {
        if (!PlayerId(player)) throw new ArgumentException("player");
        var map = Read(settings);
        if (name == null) { if (!map.Remove(player)) return; }
        else {
            string had;
            if (map.TryGetValue(player,out had) && had == name) return;
            map[player] = name;
        }
        Write(settings,map);
    }
    static void Each(IEnumerable<string> homes,Func<string,string> change) {
        foreach (string settings in homes) {
            var map = Read(settings);
            bool changed = false;
            foreach (string player in map.Keys.ToList()) {
                string next = change(map[player]);
                if (next == map[player]) continue;
                if (next == null) map.Remove(player); else map[player] = next;
                changed = true;
            }
            if (changed) Write(settings,map);
        }
    }
    static bool Same(string a,string b) { return a != null && b != null && String.Equals(a,b,StringComparison.CurrentCultureIgnoreCase); }
    internal static void Renamed(IEnumerable<string> homes,string from,string to) { Each(homes,name => Same(name,from) ? to : name); }
    internal static void Forget(IEnumerable<string> homes,string name) { Each(homes,had => Same(had,name) ? null : had); }

    internal static bool Keep(string home,string settings,string player,DateTime now) {
        var p = Find(settings,player,Presets.List(home));
        if (p == null) return false;
        string path = GraphicsSettings.PathIn(settings);
        var read = GraphicsSettings.LoadFile(path);
        if (!read.Exists || read.ReadOnly) return false;
        var raw = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
        if (raw == null) return false;
        if (Files.Json.Serialize(Presets.Kept(raw)) == Files.Json.Serialize(p.Settings)) return false;
        Presets.Save(home,p.Name,raw,now);
        return true;
    }
    internal static void Leave(string home,string settings,string player,DateTime now) {
        Keep(home,settings,player,now);
        Set(settings,player,null);
    }
    internal static void Switch(string home,string settings,string player,Presets.Preset to,DateTime now) {
        if (to == null) throw new Problem("presetMissing");
        if (Same(Of(settings,player),to.Name)) return;
        KeepPrevious(settings,player);
        Leave(home,settings,player,now);
        Presets.Load(settings,to,now);
        Set(settings,player,to.Name);
    }

    internal const string PreviousName = "graphics-previous.json", PreviousFormat = "coroq-graphics-previous";
    internal const int MostPreviousBytes = 1024 * 1024;
    internal static string PreviousIn(string settings) { return Path.Combine(settings,PreviousName); }
    internal static void KeepPrevious(string settings,string player) {
        if (!PlayerId(player)) throw new ArgumentException("player");
        string file = PreviousIn(settings);
        var read = GraphicsSettings.LoadFile(GraphicsSettings.PathIn(settings));
        string doc = !read.Exists || read.ReadOnly || read.Text == null ? null
            : Files.Json.Serialize(new Dictionary<string,object> { {"format",PreviousFormat}, {"version",Version}, {"player",player},
                {"preset",Of(settings,player)}, {"graphics",read.Text} });
        if (doc == null || System.Text.Encoding.UTF8.GetByteCount(doc) > MostPreviousBytes) {
            if (File.Exists(file)) File.Delete(file);
            return;
        }
        Files.WriteAtomic(file,doc);
    }
    static string Previous(string settings,string player,out string preset) {
        preset = null;
        try {
            var info = new FileInfo(PreviousIn(settings));
            if (!info.Exists || info.Length > MostPreviousBytes) return null;
            string text = File.ReadAllText(info.FullName);
            if (!StrictJson.IsObject(text)) return null;
            var doc = Files.Json.Deserialize<Dictionary<string,object>>(text);
            string graphics = doc.Get("graphics") as string, named = doc.Get("preset") as string;
            if (!LegacyNames.Format(doc.Get("format"),PreviousFormat) || !(doc.Get("version") is int) || (int)doc.Get("version") != Version
                || doc.Get("player") as string != player || graphics == null || (named != null && Presets.Clean(named) != named)) return null;
            var kept = GraphicsSettings.FromText(graphics);
            if (!kept.Exists || kept.ReadOnly) return null;
            preset = named;
            return graphics;
        } catch (Exception e) { if (!(e is ArgumentException || e is InvalidOperationException || Diagnostics.Unavailable(e))) throw; }
        return null;
    }
    internal static bool HasPrevious(string settings,string player) {
        string preset;
        return PlayerId(player) && Previous(settings,player,out preset) != null;
    }
    internal static bool RestorePrevious(string home,string settings,string player,DateTime now) {
        if (!PlayerId(player)) return false;
        string preset;
        string graphics = Previous(settings,player,out preset);
        if (graphics == null) return false;
        string path = GraphicsSettings.PathIn(settings);
        if (GraphicsSettings.LoadFile(path).ReadOnly) throw new Problem("graphicsNewer");
        Leave(home,settings,player,now);
        using (SettingsWriteLock.Hold(GraphicsSettings.FileName)) {
            try { Files.WriteAtomic(path,graphics); }
            catch (Exception e) {
                if (e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException) throw new Problem("graphicsUnwritable",path,Files.Reason(e));
                throw;
            }
        }
        Set(settings,player,preset != null && Presets.Find(Presets.List(home),preset) != null ? preset : null);
        try { File.Delete(PreviousIn(settings)); }
        catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException)) throw; }
        return true;
    }
}
}
