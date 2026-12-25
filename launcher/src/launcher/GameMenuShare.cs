// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;

namespace Coroq {
internal static partial class GameMenu {
    internal const string ShareTag = "# Indica keys";
    internal const string ShareMade = "# made with Indica ";
    internal const int ShareMostBytes = 256 * 1024;
    static readonly string[] ShareSections = {"keys","pad","mouse","sticks","on_foot","steering","dualsense","prompts"};

    internal static bool SharedSection(string name) {
        string n = (name ?? "").Trim();
        return ShareSections.Contains(n) || n.StartsWith("keys.",StringComparison.Ordinal) || PadContextOfSection(n) > 0;
    }

    static string SectionOf(string clean) {
        return clean.StartsWith("[") && clean.EndsWith("]") ? clean.Substring(1,clean.Length - 2).Trim() : null;
    }

    static List<string> SharedLines(string text) {
        var kept = new List<string>();
        bool inside = false;
        foreach (string raw in (text ?? "").Replace(((char)13).ToString(),"").Split((char)10)) {
            string clean = raw.Split('#')[0].Trim();
            string name = SectionOf(clean);
            if (name != null) inside = SharedSection(name);
            if (inside && clean.Length > 0) kept.Add(raw.TrimEnd());
        }
        return kept;
    }

    internal static string ExportKeys(string overlay,string version) {
        var nl = ((char)10).ToString();
        var t = new StringBuilder(ShareTag + nl + ShareMade + version + nl);
        foreach (string line in SharedLines(overlay)) {
            if (SectionOf(line.Trim()) != null && t.Length > 0) t.Append(nl);
            t.Append(line + nl);
        }
        return t.ToString();
    }

    internal static int SharedEntries(string file) {
        return SharedLines(file).Count(l => SectionOf(l.Trim()) == null && l.Contains("="));
    }

    internal static bool KeysFile(string file) {
        return SharedLines(file).Any(l => SectionOf(l.Trim()) != null);
    }

    internal static string WithSharedKeys(string before,string file) {
        var nl = ((char)10).ToString();
        var lines = new List<string>();
        bool inside = false;
        foreach (string raw in (before ?? "").Replace(((char)13).ToString(),"").Split((char)10)) {
            string name = SectionOf(raw.Split('#')[0].Trim());
            if (name != null) inside = SharedSection(name);
            if (!inside) lines.Add(raw);
        }
        while (lines.Count > 0 && lines[lines.Count - 1].Trim().Length == 0) lines.RemoveAt(lines.Count - 1);
        foreach (string line in SharedLines(file)) {
            if (SectionOf(line.Trim()) != null && lines.Count > 0) lines.Add("");
            lines.Add(line);
        }
        return String.Join(nl,lines) + nl;
    }
}
}
