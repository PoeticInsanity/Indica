// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;

namespace Coroq {
/// <summary>Persistent multi-step history of changes to a game's graphics.json.
/// Each preset action records the settings before and after, so Undo keeps
/// walking back across restarts until the history runs out or the file was
/// changed by hand.</summary>
internal static class PresetHistory {
    internal const string Format = "indica-preset-history";
    internal const int Version = 1, Keep = 20;
    internal sealed class Step {
        public string format { get; set; }
        public int version { get; set; }
        public string game { get; set; }
        public string at { get; set; }
        public string label { get; set; }
        public string before { get; set; }
        public string after { get; set; }
        public string beforeConsole { get; set; }
        public string afterConsole { get; set; }
        public string beforeShaders { get; set; }
        public string afterShaders { get; set; }
        public int beforePrepared { get; set; }
        public int afterPrepared { get; set; }
        public string file { get; set; }
    }
    internal static string Folder(string home,string gameKey) { return Path.Combine(home,"preset-history",gameKey); }
    static bool SafeKey(string key) { return !String.IsNullOrEmpty(key) && key.IndexOfAny(new[]{'/','\\',':','\0'}) < 0 && key.Length <= 64; }
    static List<Step> Steps(string home,string gameKey) {
        var found = new List<Step>();
        if (!SafeKey(gameKey)) return found;
        string folder = Folder(home,gameKey);
        if (!Directory.Exists(folder)) return found;
        foreach (string path in Directory.GetFiles(folder,"*.json")) {
            try {
                if (new FileInfo(path).Length > 256 * 1024) continue;
                var step = Files.Json.Deserialize<Step>(File.ReadAllText(path));
                if (step == null || step.format != Format || step.version != Version || step.game != gameKey ||
                    step.before == null || step.after == null) continue;
                step.file = path;
                found.Add(step);
            } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is InvalidOperationException || e is FormatException || e is OverflowException)) throw; }
        }
        return found.OrderByDescending(s => Path.GetFileName(s.file),StringComparer.Ordinal).ToList();
    }
    internal static void Record(string home,string gameKey,string before,string after,string label,string beforeConsole,string afterConsole,string beforeShaders,string afterShaders,int beforePrepared,int afterPrepared) {
        if (!SafeKey(gameKey) || before == null || after == null || before == after) return;
        string folder = Folder(home,gameKey);
        Directory.CreateDirectory(folder);
        var step = new Step { format = Format, version = Version, game = gameKey, at = DateTime.UtcNow.ToString("o",CultureInfo.InvariantCulture), label = label,
            before = before, after = after, beforeConsole = beforeConsole, afterConsole = afterConsole, beforeShaders = beforeShaders, afterShaders = afterShaders,
            beforePrepared = beforePrepared, afterPrepared = afterPrepared };
        string name = DateTime.UtcNow.ToString("yyyyMMdd-HHmmss-fff",CultureInfo.InvariantCulture) + "-" + Guid.NewGuid().ToString("N").Substring(0,8) + ".json";
        string path = Path.Combine(folder,name);
        Files.WriteAtomic(path,Files.Json.Serialize(step));
        Prune(folder);
    }
    static void Prune(string folder) {
        try {
            var files = Directory.GetFiles(folder,"*.json").OrderByDescending(p => Path.GetFileName(p),StringComparer.Ordinal).Skip(Keep).ToList();
            foreach (string file in files) File.Delete(file);
        } catch (IOException) {} catch (UnauthorizedAccessException) {}
    }
    internal static bool CanUndo(string home,string gameKey,string current) {
        if (current == null) return false;
        var steps = Steps(home,gameKey);
        return steps.Count > 0 && steps[0].after == current;
    }
    internal static Step Peek(string home,string gameKey,string current) {
        if (current == null) return null;
        var steps = Steps(home,gameKey);
        return steps.Count == 0 || steps[0].after != current ? null : steps[0];
    }
    internal static void Consume(Step step) {
        if (step == null || step.file == null) return;
        try { File.Delete(step.file); } catch (IOException) {} catch (UnauthorizedAccessException) {}
    }
    internal static List<Step> All(string home,string gameKey) { return Steps(home,gameKey); }
}
}
