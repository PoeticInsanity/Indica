// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static readonly string[] RoundedShots = {"library","details","game-settings-quick","game-settings-open","game-settings-presets","game-settings-changed","game-settings-list","settings-general",
        "settings-pc","settings-storage","settings-updates","settings-privacy","settings-agents","settings-search","game-prepare","game-preparing","library-queue","settings-about","perf-live","perf-runs","perf-run","perf-start","news","help",
        "whats-new","session","journal","journal-error","journal-window","empty-library","setup-game","setup-pc","setup-shaders","ask-remove",
        "error-toast","report-problem","dialog-question","dialog-error","tour-1","drop","mods-empty"};

    internal static void RoundedOnlyChecks(string root,string home) {
        UiContext();
        bool still = Motion.Still;
        var saved = new Dictionary<string,string>();
        var asked = new Dictionary<string,string> { {"COROQ_CAPTURE_SHOTS",String.Join(",",RoundedShots)}, {"COROQ_CAPTURE_LANGS","en"},
            {"COROQ_CAPTURE_THEMES",""}, {"COROQ_CAPTURE_SIZE","1280x800"}, {"COROQ_CAPTURE_QUICK",null}, {"COROQ_CAPTURE_SCALE",null} };
        string shots = Path.Combine(root,"rounded-shots");
        if (Directory.Exists(shots)) Directory.Delete(shots,true);
        Directory.CreateDirectory(shots);
        try {
            foreach (var pair in asked) { saved[pair.Key] = Environment.GetEnvironmentVariable(pair.Key); Environment.SetEnvironmentVariable(pair.Key,pair.Value); }
            var shell = new Shell(home,new Preferences { onboarded = true, language = "en" },true);
            shell.Capture(shots);
        } finally {
            foreach (var pair in saved) Environment.SetEnvironmentVariable(pair.Key,pair.Value);
            Motion.Still = still;
        }
        string metrics = Path.Combine(shots,"shape-metrics.jsonl");
        if (!File.Exists(metrics)) throw new InvalidOperationException("roundedOnly: no shape-metrics.jsonl written by the capture");
        var found = new List<string>();
        var seen = new HashSet<string>();
        foreach (string line in File.ReadAllLines(metrics)) {
            if (String.IsNullOrWhiteSpace(line)) continue;
            var entry = Files.Json.Deserialize<Dictionary<string,object>>(line);
            seen.Add((string)entry["shot"]);
            var capsules = entry["capsules"] as System.Collections.ArrayList;
            if (capsules == null) continue;
            foreach (object c in capsules) found.Add(entry["theme"] + " " + entry["shot"] + ": " + c);
        }
        var missing = RoundedShots.Where(s => !seen.Contains(s)).ToList();
        if (missing.Count > 0) throw new InvalidOperationException("roundedOnly: shots not rendered: " + String.Join(", ",missing));
        if (found.Count > 0) throw new InvalidOperationException("roundedOnly: " + found.Count + " capsules or ovals: " + String.Join(" | ",found.Take(40)));
        Console.WriteLine("roundedOnly: " + RoundedShots.Length + " screens in both themes rendered without a capsule or an oval (every Border, Rectangle, Plate, clip and ellipse"
            + " checked: radius under half the short side)");
    }
}
}
