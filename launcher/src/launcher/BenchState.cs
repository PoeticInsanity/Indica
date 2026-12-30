// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Collections.Specialized;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;

namespace Coroq {
internal static class BenchState {
    internal const string Diagnostics = "diagnostics", OwnShaders = "own_shaders", ByHand = "variables";
    static readonly Regex Ours = new Regex(@"^COROQ_(?!LAUNCHER_)[A-Z0-9_]{1,60}$"), Plain = new Regex(@"^-?[0-9]{1,10}(?:\.[0-9]{1,6})?$");

    static bool On(string value) { return !String.IsNullOrEmpty(value) && value.Trim() != "0"; }
    internal static string Variables(IDictionary here,StringDictionary given) {
        var said = new List<string>();
        foreach (DictionaryEntry one in here) {
            string name = one.Key as string, value = one.Value as string;
            if (name == null || String.IsNullOrEmpty(value) || !Ours.IsMatch(name) || given[name] != value) continue;
            said.Add(Plain.IsMatch(value) ? name + "=" + value : name);
        }
        return said.Count == 0 ? null : String.Join(", ",said.OrderBy(s => s,StringComparer.Ordinal));
    }
    static void Put(Dictionary<string,object> doc,string key,string value) {
        if (value == null) doc.Remove(key); else doc[key] = value;
    }
    internal static void Before(Dictionary<string,object> doc,IDictionary here,StringDictionary given) {
        Put(doc,Diagnostics,On(given[Product.DredVariable]) || On(given[Product.GpuMarkersVariable]) ? "on" : null);
        Put(doc,ByHand,Variables(here,given));
    }
    internal static bool After(Dictionary<string,object> doc,Dictionary<string,object> capabilities) {
        var session = capabilities.Get("session") as Dictionary<string,object>;
        if (session == null || !(session.Get("diagnostics") is bool)) return false;
        Put(doc,Diagnostics,(bool)session["diagnostics"] ? "on" : null);
        var paused = (session.Get("paused_after_loss") as Dictionary<string,object>).Get("own_shaders");
        Put(doc,OwnShaders,paused is bool && (bool)paused ? "off" : null);
        return true;
    }
    internal static void Keep(string run,Action<Dictionary<string,object>> change) {
        string file = Path.Combine(run,Benchmark.SettingsFile);
        var doc = Benchmark.ReadJson(file);
        if (doc == null) return;
        string before = Files.Json.Serialize(doc);
        change(doc);
        string after = Files.Json.Serialize(doc);
        if (after != before) Files.WriteAtomic(file,after);
    }
}
}
