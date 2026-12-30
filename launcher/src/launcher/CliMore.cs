// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text;

namespace Coroq {
internal static partial class Cli {
    internal static string Format;
    internal static bool Quiet;
    static readonly string[] QuietKinds = {"progress","start","started","warning","reading","read"};
    static readonly string[] Plain = {"result","error","progress","start","started","warning","reading","read","job","step"};
    static List<Dictionary<string,object>> rows;

    static string CheckMore(Request r,bool tailSaid) {
        Func<int,int,string> words = (least,most) => r.Words.Count < least ? (r.Command + (r.Sub != null ? " " + r.Sub : "") + ": " + (least == 1 ? "which one?" : least + " words expected"))
            : r.Words.Count > most ? "unexpected argument: " + r.Words[most] : null;
        string said;
        if ((r.Watch || r.Count > 0 || r.Interval != 1) && r.Command != "live") return "--watch, --count and --interval: live only";
        if ((r.Count > 0 || r.Interval != 1) && !r.Watch) return "--count and --interval: with --watch only";
        if ((r.LogSource != null || tailSaid) && r.Command != "logs") return "--launcher, --engine and --tail: logs only";
        if (r.Apply && r.Command != "recommend") return "--apply: recommend only";
        switch (r.Command) {
            case "live": case "stop-game": case "doctor": case "logs": case "version":
                if ((said = words(0,0)) != null) return said;
                break;
            case "crash":
                if ((said = r.Sub == "show" ? words(1,1) : words(0,0)) != null) return said;
                break;
            case "saves": {
                int n = r.Sub == "restore" ? 2 : 1;
                if ((said = words(n,n)) != null) return said;
                r.Game = r.Words[0];
                break;
            }
            case "mods":
                if ((said = r.Sub == "list" || r.Sub == "status" ? words(0,0) : words(1,1)) != null) return said;
                break;
            case "shaders":
                if ((said = r.Sub == "clear" ? words(1,1) : words(0,1)) != null) return said;
                r.Game = r.Words.FirstOrDefault();
                break;
            case "controls":
                if (r.Sub == "export" && (said = words(0,0)) != null) return said;
                if (r.Sub == "import") {
                    if ((said = words(1,1)) != null) return said;
                    if (r.Words[0] != "-") return "controls import -: the bindings on the standard input (controls import - < bindings.json)";
                }
                break;
            case "open":
                if ((said = words(1,1)) != null) return said;
                r.Words[0] = r.Words[0].ToLowerInvariant();
                if (!OpenTargets.Contains(r.Words[0])) return "open: " + String.Join(", ",OpenTargets) + ", not " + r.Words[0];
                break;
        }
        if (r.Console != null && new[]{"live","stop-game","recommend","vram","doctor","crash","logs","saves","mods","shaders","controls","version","open"}.Contains(r.Command))
            return r.Command + " takes no console";
        if ((r.Format == "table" || r.Format == "csv") && CliGate.RouteOf(r) != CliGate.Route.Info) return "--format " + r.Format + ": reads only";
        return null;
    }

    static bool Hushed(string kind) {
        if (!Quiet) return false;
        return AsJson ? kind == "progress" : QuietKinds.Contains(kind);
    }
    static bool Tabled(string kind,Dictionary<string,object> d) {
        if (Format != "table" && Format != "csv") return false;
        if (kind == "result") { Flush(); return Format == "csv"; }
        if (Plain.Contains(kind)) return false;
        if (rows == null) rows = new List<Dictionary<string,object>>();
        rows.Add(d);
        return true;
    }
    internal static void Flush() {
        var kept = rows;
        rows = null;
        if (kept == null || kept.Count == 0) return;
        var columns = new List<string>();
        foreach (var row in kept) foreach (var key in row.Keys) if (key != "event" && !columns.Contains(key)) columns.Add(key);
        var cells = kept.Select(row => columns.Select(c => Cell(row.Get(c))).ToList()).ToList();
        if (Format == "csv") {
            Out(String.Join(",",columns.Select(Csv)));
            foreach (var line in cells) Out(String.Join(",",line.Select(Csv)));
            return;
        }
        var widths = columns.Select((c,i) => Math.Min(48,Math.Max(c.Length,cells.Max(line => line[i].Length)))).ToList();
        Func<List<string>,string> join = line => String.Join("  ",line.Select((x,i) => Fit(x,widths[i]).PadRight(widths[i]))).TrimEnd();
        Out(join(columns));
        Out(join(widths.Select(w => new string('-',w)).ToList()));
        foreach (var line in cells) Out(join(line));
    }
    static string Fit(string text,int width) { return text.Length <= width ? text : text.Substring(0,Math.Max(1,width - 1)) + "…"; }
    static string Cell(object v) {
        if (v == null) return "";
        if (v is string) return (string)v;
        if (v is bool) return (bool)v ? "true" : "false";
        if (v is double) return ((double)v).ToString("0.##",CultureInfo.InvariantCulture);
        if (v is float) return ((float)v).ToString("0.##",CultureInfo.InvariantCulture);
        if (v is IDictionary || (v is IEnumerable && !(v is string))) return Files.Json.Serialize(v);
        return Convert.ToString(v,CultureInfo.InvariantCulture);
    }
    static string Csv(string cell) {
        if (cell.IndexOfAny(new[]{',','"','\r','\n'}) < 0) return cell;
        return "\"" + cell.Replace("\"","\"\"") + "\"";
    }

    internal static string Help(string lang,string topic) {
        if (String.IsNullOrEmpty(topic) || topic == "help") return Help(lang);
        var lines = Help(lang).Replace("\r\n","\n").Split('\n');
        var kept = new List<string>();
        bool inside = false;
        foreach (string line in lines) {
            if (line.StartsWith("  coroq-cli ",StringComparison.Ordinal)) {
                string word = line.Substring(12).Split(' ','\t')[0];
                inside = word == topic;
            } else if (!line.StartsWith("      ",StringComparison.Ordinal) && !line.StartsWith("        ",StringComparison.Ordinal)) inside = false;
            if (inside) kept.Add(line);
        }
        if (kept.Count == 0) return Help(lang);
        kept.Insert(0,lang == "fr" ? "coroq-cli " + topic + " : (docs/cli.fr.md)" : "coroq-cli " + topic + ": (docs/cli.md)");
        kept.Insert(1,"");
        kept.Add("");
        kept.Add(lang == "fr" ? "  --json, --format json|table|csv, --quiet ; coroq-cli help pour toutes les commandes ; coroq-cli explain <code> pour une erreur."
            : "  --json, --format json|table|csv, --quiet; coroq-cli help for every command; coroq-cli explain <code> for an error.");
        return String.Join(Environment.NewLine,kept);
    }
}
}
