// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class ConsoleValuesChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("console values: " + what); }
    static void Played(string dir,object titleOwn,string format = "coroq-capabilities") {
        var root = new Dictionary<string,object> { {"format",format}, {"version",1}, {"title_own",titleOwn} };
        File.WriteAllText(Path.Combine(dir,"capabilities.json"),Files.Json.Serialize(root));
    }
    static Dictionary<string,object> Own(string console,Dictionary<string,object> values) {
        return new Dictionary<string,object> { {"console",console}, {"values",values} };
    }
    static string Value(Dictionary<string,Dictionary<string,string>> all,string console,string key) {
        Dictionary<string,string> values; string v;
        return all.TryGetValue(console,out values) && values.TryGetValue(key,out v) ? v : null;
    }
    internal static void Run(string root) {
        string dir = Path.Combine(root,"console-values"), file = Path.Combine(dir,ConsoleValues.FileName);
        Directory.CreateDirectory(dir);
        Need(ConsoleValues.Take(dir).Count == 0 && !File.Exists(file),"nothing before a run");
        Played(dir,Own("series-x",new Dictionary<string,object> { {"resolution","3840x2160"}, {"frame_rate","unlocked"}, {"directional_shadow_quality","high"}, {"taa",1} }));
        var x = ConsoleValues.Take(dir);
        Need(x.Count == 1 && File.Exists(file),"a Series X run kept");
        Need(Value(x,"series-x","resolution") == "3840x2160" && Value(x,"series-x","taa") == "1" && Value(x,"series-x","volumetrics_lighting_quality") == null,"the values the run said, a number as its text");
        Played(dir,Own("series-s",new Dictionary<string,object> { {"resolution","1920x1080"}, {"frame_rate","30"}, {"directional_shadow_quality","medium"} }));
        var both = ConsoleValues.Take(dir);
        Need(both.Count == 2 && Value(both,"series-x","directional_shadow_quality") == "high" && Value(both,"series-s","directional_shadow_quality") == "medium","each profile its own values");
        var read = ConsoleValues.Load(dir);
        Need(read.Count == 2 && both.All(console => console.Value.Count == read[console.Key].Count && console.Value.All(v => Value(read,console.Key,v.Key) == v.Value)),"read back from the file");
        Played(dir,Own("series-x",new Dictionary<string,object> { {"directional_shadow_quality","ultra"} }));
        var again = ConsoleValues.Take(dir);
        Need(Value(again,"series-x","directional_shadow_quality") == "ultra" && Value(again,"series-x","resolution") == null
            && Value(again,"series-s","directional_shadow_quality") == "medium","a new run replaces its profile's values only");
        var kept = Files.Json.Serialize(ConsoleValues.Load(dir));
        foreach (var bad in new object[] { null, Own("ps5",new Dictionary<string,object> { {"taa","2"} }), Own("series-s",null),
                Own("series-s",new Dictionary<string,object>()), "series-s" }) {
            Played(dir,bad);
            ConsoleValues.Take(dir);
            Need(Files.Json.Serialize(ConsoleValues.Load(dir)) == kept,"ignored: " + Files.Json.Serialize(bad));
        }
        Played(dir,Own("series-s",new Dictionary<string,object> { {"taa","2"} }),"something-else");
        ConsoleValues.Take(dir);
        Need(Files.Json.Serialize(ConsoleValues.Load(dir)) == kept,"another file's title_own ignored");
        File.WriteAllText(file,"{ not json");
        Need(ConsoleValues.Load(dir).Count == 0,"an unreadable file: no values");
        Played(dir,Own("series-s",new Dictionary<string,object> { {"taa","2"} }));
        var fresh = ConsoleValues.Take(dir);
        Need(fresh.Count == 1 && Value(fresh,"series-s","taa") == "2","written again after an unreadable file");
    }
}
}
