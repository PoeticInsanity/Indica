// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;

namespace Coroq {
internal sealed class LoadNote { internal bool Loaded, Conflict, Left, Hook; internal string Reason, Path; }
internal sealed class ModLoads {
    internal const string LogFile = "session.log", EarlierFile = "session-previous.log";
    internal const long Part = 4L << 20;
    static readonly Regex Line = new Regex(@"^\s*(mod|host dll)\s+""?(.+?)""?\s+(loaded|did not load|refused|not found|left to its loader)\b:?(.*)$");
    static readonly Regex Stamp = new Regex(@"\b(20\d\d-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?Z)");
    internal readonly Dictionary<string,LoadNote> Notes = new Dictionary<string,LoadNote>(StringComparer.OrdinalIgnoreCase);
    internal DateTime? Began;
    static readonly Regex Start = new Regex(@"^\s*build\s{2,}\S");
    internal bool Found, Cut;

    static List<string> Lines(string file) {
        var lines = new List<string>();
        using (var disk = new FileStream(file,FileMode.Open,FileAccess.Read,FileShare.ReadWrite | FileShare.Delete))
        using (var read = new StreamReader(disk)) for (string line = read.ReadLine(); line != null; line = read.ReadLine()) lines.Add(line);
        return lines;
    }
    static string NameOf(string path) { return path.Substring(path.LastIndexOfAny(new[]{'\\','/'}) + 1); }
    internal static ModLoads Read(string home) {
        var said = new ModLoads();
        string log = Path.Combine(home,LogFile), earlier = Path.Combine(home,EarlierFile);
        List<string> lines;
        DateTime ended;
        try {
            if (!File.Exists(log)) return said;
            lines = Lines(log); ended = File.GetLastWriteTimeUtc(log);
            if (File.Exists(earlier) && new FileInfo(earlier).Length == Part) { lines.InsertRange(0,Lines(earlier)); said.Cut = !lines.Any(Start.IsMatch); }
        }
        catch (Exception e) { if (e is IOException || e is UnauthorizedAccessException) return said; throw; }
        said.Found = true;
        var hooks = new List<string>();
        foreach (string raw in lines) {
            if (!said.Began.HasValue) { var s = Stamp.Match(raw); DateTime t; if (s.Success && DateTime.TryParse(s.Groups[1].Value,CultureInfo.InvariantCulture,DateTimeStyles.AdjustToUniversal | DateTimeStyles.AssumeUniversal,out t)) said.Began = t; }
            var m = Line.Match(raw);
            if (!m.Success) continue;
            string name = m.Groups[2].Value.Trim().Replace(@"\\",@"\"), verb = m.Groups[3].Value, rest = m.Groups[4].Value.Trim();
            if (m.Groups[1].Value == "host dll" && verb == "loaded") hooks.Add(name);
            bool left = verb == "left to its loader", loaded = left || verb == "loaded" && !rest.Contains("no entry") && !rest.Contains("(refused");
            said.Notes[NameOf(name)] = new LoadNote { Loaded = loaded, Left = left, Hook = m.Groups[1].Value == "host dll", Path = name, Reason = loaded ? null : (verb + " " + rest).Trim() };
        }
        if (hooks.Count >= 2) foreach (string hook in hooks) {
            try {
                string shvi = Path.Combine(Path.GetDirectoryName(hook),"shvi.log");
                if (!File.Exists(shvi)) continue;
                DateTime written = File.GetLastWriteTimeUtc(shvi);
                if (written > ended.AddMinutes(1) || (said.Began.HasValue && written < said.Began.Value.AddSeconds(-5)) || (!said.Began.HasValue && written < ended.AddHours(-12))) continue;
                string text = File.ReadAllText(shvi);
                if (text.Contains("tick hook failed") || text.Contains(" 0 raw hits") || text.Contains("tick needs the script_call detour")) {
                    LoadNote note;
                    if (said.Notes.TryGetValue(NameOf(hook),out note)) note.Conflict = true;
                }
            } catch (Exception e) { if (!(e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is NotSupportedException)) throw; }
        }
        return said;
    }

    internal static string Why(string raw) {
        Func<string,bool> has = part => raw != null && raw.IndexOf(part,StringComparison.OrdinalIgnoreCase) >= 0;
        if (has("missing from mods folder") || has("os error 2)") || has("os error 3)")) return "modsWhyGone";
        if (has("os error 126)")) return "modsWhyLibrary";
        if (has("os error 193)") || has("os error 216)")) return "modsWhyKind";
        if (has("os error 1114)")) return "modsWhyStart";
        if (has("os error 5)") || has("os error 225)") || has("os error 577)")) return "modsWhyBlocked";
        if (has("callback returned")) return "modsWhyItself";
        if (has("missing mapped-title callback") || has("no entry")) return "modsWhyNotHook";
        return null;
    }
    internal static string[] MissingFiles(string raw) {
        var missing = Regex.Match(raw ?? "","; missing: (.+)$");
        return missing.Success ? missing.Groups[1].Value.Split(new[]{", "},StringSplitOptions.RemoveEmptyEntries) : new string[0];
    }
    internal static string Why(Locale words,bool script,string raw) {
        string why = Why(raw);
        var files = MissingFiles(raw);
        if (why != "modsWhyLibrary" || files.Length == 0) return why == null ? null : words.T(why);
        return words.T(script && !files.All(Mods.Runtime) ? "modsWhyLoader" : "modsWhyFiles",words.Listed(files));
    }
}
}
