// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;

namespace Coroq {
internal static class PresetInUse {
    internal const string FileName = "preset-in-use.json", Format = "coroq-preset-in-use", PreviousName = "graphics-previous.json";
    internal const int Version = 1, MostBytes = 16 * 1024;

    internal static string PathIn(string settings) { return Path.Combine(settings,FileName); }
    internal static string Of(string settings,string player) {
        try {
            var info = new FileInfo(PathIn(settings));
            if (!info.Exists || info.Length > MostBytes) return null;
            string text = File.ReadAllText(info.FullName);
            if (!StrictJson.IsObject(text)) return null;
            var doc = Files.Json.Deserialize<Dictionary<string,object>>(text);
            if (!object.Equals(doc.Get("format"),Format) || !object.Equals(doc.Get("version"),Version)) return null;
            string name = (doc.Get("players") as Dictionary<string,object>).Get(player) as string;
            return name != null && Presets.Clean(name) == name ? name : null;
        } catch (Exception e) { if (!(e is ArgumentException || e is InvalidOperationException || Diagnostics.Unavailable(e))) throw; }
        return null;
    }
    internal static bool Adopt(string home,string settings,string player,DateTime now) {
        if (!File.Exists(PathIn(settings))) return false;
        var g = GraphicsSettings.Load(settings);
        if (g.ReadOnly) return false;
        string name = Of(settings,player);
        var p = name == null ? null : Presets.Find(Presets.List(home),name);
        bool taken = p != null && g.Exists && g.Field(GraphicsPresets.Record) == null;
        if (taken) {
            var held = g.Written();
            if (!p.Settings.ContainsKey(MfgUnlocker.Field)) held.Remove(MfgUnlocker.Field);
            GraphicsPresets.Keep(GraphicsPresets.OwnOf(Presets.Save(home,p.Name,held,now)),g);
            g.Save(settings,"launcher");
        }
        foreach (string old in new[]{FileName,PreviousName}) File.Delete(Path.Combine(settings,old));
        return taken;
    }
}
}
