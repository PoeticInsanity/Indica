// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;

namespace Coroq {
internal static class SettingsApart {
    internal const string FolderName = "settings-apart";
    internal sealed class Kept { internal string Folder, Refused; internal bool Choices, Taken, Unwritable; }
    static readonly string[] Stamps = {"updated_at","updated_by"};
    delegate string Merge(string start,string kept,string now,bool later);

    internal static List<Kept> TakeBack(string home,string data) {
        var found = new List<Kept>();
        try {
            string all = String.IsNullOrEmpty(data) ? null : Path.Combine(data,FolderName);
            if (all == null || !Directory.Exists(all)) return found;
            foreach (string from in Directory.GetDirectories(all).Where(d => ProfileGraphics.Key(Path.GetFileName(d)))) {
                try {
                    string to = Path.Combine(home,"games",Path.GetFileName(from));
                    var kept = new[]{ Take(from,to,GraphicsSettings.FileName,Graphics), Take(from,to,OverlayKey.FileName,Panel) }.Where(k => k != null).ToList();
                    found.AddRange(kept);
                    if (kept.All(k => k.Taken) && !GpuMarkers.EngineRuns()) Files.RemoveTree(from);
                } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
            }
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        return found;
    }
    static string StartOf(string file) { return Path.ChangeExtension(file,".start" + Path.GetExtension(file)); }
    static string Read(string file) { return File.Exists(file) ? GraphicsSettings.ReadShared(file) : null; }

    static Kept Take(string from,string to,string name,Merge merge) {
        string mine = Path.Combine(from,name), file = Path.Combine(to,name);
        string start = Read(StartOf(mine)), kept = Read(mine);
        if (start == null || String.IsNullOrWhiteSpace(kept)) return null;
        var one = new Kept { Folder = from, Refused = file, Choices = merge(start,kept,start,true) != start };
        if (!one.Choices) { one.Taken = true; return one; }
        try {
            using (SettingsWriteLock.Hold(name)) {
                string now = Read(file);
                bool later = now == null || File.GetLastWriteTimeUtc(mine) > File.GetLastWriteTimeUtc(file);
                string next = merge(start,kept,now,later);
                if (next == null) return one;
                if (next != now) { Directory.CreateDirectory(to); Files.WriteAtomic(file,next); }
            }
            one.Taken = true;
            Files.WriteAtomic(StartOf(mine),kept);
        } catch (Exception e) {
            if (!Diagnostics.Unavailable(e)) throw;
            one.Unwritable = !one.Taken;
        }
        return one;
    }

    static Dictionary<string,object> Json(string text) {
        if (String.IsNullOrWhiteSpace(text)) return new Dictionary<string,object>();
        var read = GraphicsSettings.FromText(text);
        return read.Corrupt || read.ReadOnly ? null : MenuMap.IntoPlace(Files.Json.Deserialize<Dictionary<string,object>>(text));
    }
    static string Graphics(string start,string kept,string now,bool later) {
        if (now == null) return kept;
        Dictionary<string,object> was = Json(start), mine = Json(kept), next = Json(now);
        if (was == null || mine == null || next == null) return null;
        Dictionary<string,object> from = GraphicsSettings.Flat(was), to = GraphicsSettings.Flat(mine), here = GraphicsSettings.Flat(next);
        bool changed = false;
        foreach (string key in from.Keys.Union(to.Keys).Except(Stamps)) {
            object value;
            bool given = to.TryGetValue(key,out value);
            if (Same(from,to,key) || Same(here,to,key) || (!later && !Same(here,from,key))) continue;
            Put(next,key,given,value);
            changed = true;
        }
        if (!changed) return now;
        foreach (string stamp in Stamps.Where(mine.ContainsKey)) next[stamp] = mine[stamp];
        return Files.Json.Serialize(next);
    }
    static bool Same(Dictionary<string,object> a,Dictionary<string,object> b,string key) {
        object x, y;
        bool one = a.TryGetValue(key,out x), other = b.TryGetValue(key,out y);
        return one == other && (!one || Files.Json.Serialize(x) == Files.Json.Serialize(y));
    }
    static void Put(Dictionary<string,object> settings,string key,bool given,object value) {
        int dot = key.IndexOf('.');
        var inside = settings;
        if (dot > 0) {
            string name = key.Substring(0,dot);
            inside = settings.Get(name) as Dictionary<string,object>;
            if (inside == null) settings[name] = inside = new Dictionary<string,object>();
            key = key.Substring(dot + 1);
        }
        if (given) inside[key] = value; else inside.Remove(key);
    }

    static List<string[]> Lines(string text) {
        var lines = new List<string[]>();
        string section = "";
        foreach (string raw in (text ?? "").Replace("\r","").Split('\n')) {
            string line = raw.Split('#')[0].Trim();
            if (line.StartsWith("[",StringComparison.Ordinal) && line.EndsWith("]",StringComparison.Ordinal)) { section = line.Substring(1,line.Length - 2).Trim(); continue; }
            int eq = line.IndexOf('=');
            if (eq > 0) lines.Add(new[]{ section,line.Substring(0,eq).Trim().ToLowerInvariant(),line.Substring(0,eq).Trim() });
        }
        return lines;
    }
    static string Panel(string start,string kept,string now,bool later) {
        if (now == null) return kept;
        string next = now;
        foreach (var line in Lines(start).Concat(Lines(kept)).GroupBy(l => l[0] + "." + l[1]).Select(l => l.First())) {
            string was = GameMenu.SectionField(start,line[0],line[1],true), mine = GameMenu.SectionField(kept,line[0],line[1],true), here = GameMenu.SectionField(now,line[0],line[1],true);
            if (was == mine || here == mine || (!later && here != was)) continue;
            next = mine != null ? GameMenu.WithSectionField(next,line[0],line[2],mine) : GameMenu.WithoutFields(next,field => field == line[0] + "." + line[1]);
        }
        return next;
    }
}
}
