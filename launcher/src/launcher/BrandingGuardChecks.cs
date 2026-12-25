// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;

namespace Coroq {
// Branding guard for shipped UI, locale, setup and documentation strings. Visible occurrences of the
// former product name are refused; legal notices and technical identifiers (binary names, env vars,
// format names, namespace and ABI names) are stripped before the check.
internal static class BrandingGuardChecks {
    const string Suite = "brandGuard";
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException(Suite + ": " + what); }
    static readonly Regex Technical = new Regex(
        "coroq-[a-z0-9.-]+|\\.coroq-[A-Za-z0-9_<>{}.-]+|coroq_on_title_mapped|coroq_simd\\.dll|coroq_state|coroq://[A-Za-z0-9_./{}?=&-]*|" +
        "%COROQ%|COROQ_[A-Z0-9_]*|CoroqTitleInfo|Coroq contributors|clr-namespace:Coroq|global::Coroq\\.|Coroq\\.|engine: coroq <version> <commit>",
        RegexOptions.CultureInvariant);
    static readonly Regex AnyCase = new Regex("coroq",RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
    static readonly Regex StandaloneCoroq = new Regex(@"(?<![A-Za-z0-9_])Coroq(?![A-Za-z0-9_-])",RegexOptions.CultureInvariant);
    static readonly Regex InstallerTechnical = new Regex("SignTool=coroq",RegexOptions.CultureInvariant);
    static readonly HashSet<string> LegalKeys = new HashSet<string>(StringComparer.OrdinalIgnoreCase) {
        "trademarkNotice","licenceIndica","licenceCoroq","menu.about.authors.value","menu.about.license.help"
    };
    // Lines that keep the former name only as a technical or legacy identifier. Updater status strings
    // are replaced by A3's IndicaUpdate rewrite (8df9b568 on the enhanced core) when A1 cherry-picks.
    static readonly Dictionary<string,string> UiAllowlist = new Dictionary<string,string>(StringComparer.Ordinal) {
        {"ForeignSaves.cs","legacy folder skip list (Coroq/Kelvaroq/VODKA)"},
        {"Leftovers.cs","legacy folder skip list (Coroq/VODKA)"},
        {"KelvaroqImport.cs","inert legacy set-aside log line"},
        {"McpClients.cs","internal helper names; the binary path coroq-cli.exe stays"},
        {"UpdateFeed.cs","updater status strings pending A3 IndicaUpdate rewrite (8df9b568 on enhanced core)"},
        {"Updater.cs","updater legacy strings pending A3 rewrite (8df9b568 on enhanced core)"},
    };

    static string Clean(string text) { return Technical.Replace(text,""); }
    static void Walk(object node,string path,List<KeyValuePair<string,string>> output) {
        var map = node as IDictionary;
        if (map != null) {
            foreach (DictionaryEntry pair in map) {
                string key = Convert.ToString(pair.Key,System.Globalization.CultureInfo.InvariantCulture);
                Walk(pair.Value,String.IsNullOrEmpty(path) ? key : path + "." + key,output);
            }
            return;
        }
        if (node is string) { output.Add(new KeyValuePair<string,string>(path,(string)node)); return; }
        var list = node as IEnumerable;
        if (list != null) foreach (object item in list) Walk(item,path,output);
    }
    static void CheckJson(string label,object doc,List<string> findings) {
        var pairs = new List<KeyValuePair<string,string>>();
        Walk(doc,"",pairs);
        foreach (var pair in pairs) {
            if (LegalKeys.Contains(pair.Key)) continue;
            if (AnyCase.IsMatch(Clean(pair.Value))) findings.Add(label + ": " + pair.Key + " = " + pair.Value);
        }
    }
    static string FindTree() {
        foreach (string start in new[]{AppDomain.CurrentDomain.BaseDirectory,Environment.CurrentDirectory})
            for (var dir = new DirectoryInfo(start); dir != null; dir = dir.Parent)
                if (File.Exists(Path.Combine(dir.FullName,"launcher","src","launcher","BrandingGuardChecks.cs"))) return dir.FullName.TrimEnd('\\');
        return null;
    }
    static bool UiSource(string path) {
        string name = Path.GetFileName(path);
        return name.EndsWith(".cs",StringComparison.OrdinalIgnoreCase) && !name.Contains("Checks") && !name.StartsWith("Demo",StringComparison.Ordinal);
    }
    static string SourceLine(string line) {
        string trimmed = line.Trim();
        if (trimmed.Length == 0 || trimmed.StartsWith("//",StringComparison.Ordinal) || trimmed.StartsWith("*",StringComparison.Ordinal) ||
            trimmed.StartsWith("/*",StringComparison.Ordinal) || trimmed.StartsWith("using ",StringComparison.Ordinal) ||
            trimmed.StartsWith("namespace ",StringComparison.Ordinal)) return null;
        return trimmed;
    }

    internal static void Run() {
        var findings = new List<string>();
        string tree = FindTree();
        int jsonFiles = 0, docFiles = 0, codeFiles = 0, allowedFiles = 0;
        if (tree != null) {
            var jsonPaths = new List<string>();
            jsonPaths.AddRange(Directory.GetFiles(Path.Combine(tree,"launcher","src","launcher","locales"),"*.json").OrderBy(p => p,StringComparer.OrdinalIgnoreCase));
            jsonPaths.AddRange(Directory.GetFiles(Path.Combine(tree,"launcher","src","launcher","menu"),"*.json").OrderBy(p => p,StringComparer.OrdinalIgnoreCase));
            jsonPaths.AddRange(Directory.GetFiles(Path.Combine(tree,"launcher","src","setup","locales"),"*.json").OrderBy(p => p,StringComparer.OrdinalIgnoreCase));
            jsonPaths.Add(Path.Combine(tree,"launcher","src","launcher","contract","error-codes.json"));
            jsonPaths.Add(Path.Combine(tree,"launcher","changelog.json"));
            foreach (string path in jsonPaths) {
                Need(File.Exists(path),"missing shipped text " + path);
                var doc = new System.Web.Script.Serialization.JavaScriptSerializer { MaxJsonLength = 16 * 1024 * 1024 }
                    .Deserialize<object>(File.ReadAllText(path,System.Text.Encoding.UTF8));
                Need(doc != null,"not a JSON object: " + path);
                CheckJson(path.Substring(tree.Length + 1),doc,findings);
                jsonFiles++;
            }
            foreach (string path in Directory.GetFiles(Path.Combine(tree,"launcher","docs"),"*.md").OrderBy(p => p,StringComparer.OrdinalIgnoreCase)) {
                if (Path.GetFileName(path).Equals("manual-migration.md",StringComparison.OrdinalIgnoreCase)) { docFiles++; continue; }
                foreach (string line in File.ReadAllLines(path)) if (AnyCase.IsMatch(Clean(line))) findings.Add("docs/" + Path.GetFileName(path) + ": " + line.Trim());
                docFiles++;
            }
            string installer = Path.Combine(tree,"launcher","installer","indica.iss");
            if (File.Exists(installer)) {
                int lineNo = 0;
                foreach (string line in File.ReadAllLines(installer)) {
                    lineNo++;
                    string cleaned = InstallerTechnical.Replace(Clean(line),"");
                    if (AnyCase.IsMatch(cleaned)) findings.Add("installer/indica.iss:" + lineNo + ": " + line.Trim());
                }
                docFiles++;
            }
            foreach (string path in Directory.GetFiles(Path.Combine(tree,"launcher","src","launcher"),"*.cs").OrderBy(p => p,StringComparer.OrdinalIgnoreCase)) {
                if (!UiSource(path)) continue;
                string name = Path.GetFileName(path);
                if (UiAllowlist.ContainsKey(name)) { allowedFiles++; continue; }
                int lineNo = 0;
                foreach (string line in File.ReadAllLines(path)) {
                    lineNo++;
                    string source = SourceLine(line);
                    if (source == null) continue;
                    if (StandaloneCoroq.IsMatch(Clean(source))) findings.Add(name + ":" + lineNo + ": " + source);
                }
                codeFiles++;
            }
            foreach (string path in Directory.GetFiles(Path.Combine(tree,"launcher","src","setup"),"*.cs").OrderBy(p => p,StringComparer.OrdinalIgnoreCase)) {
                string name = Path.GetFileName(path);
                if (name == "SetupSimulation.cs" || !UiSource(path)) continue;
                int lineNo = 0;
                foreach (string line in File.ReadAllLines(path)) {
                    lineNo++;
                    string source = SourceLine(line);
                    if (source == null) continue;
                    if (StandaloneCoroq.IsMatch(Clean(source))) findings.Add("setup/" + name + ":" + lineNo + ": " + source);
                }
                codeFiles++;
            }
            string xaml = Path.Combine(tree,"launcher","src","setup","setup.xaml");
            if (File.Exists(xaml))
                foreach (string line in File.ReadAllLines(xaml)) if (StandaloneCoroq.IsMatch(Clean(line))) findings.Add("setup/setup.xaml: " + line.Trim());
        } else {
            var assembly = typeof(BrandingGuardChecks).Assembly;
            var shipped = new Regex(@"^(?:(?:menu|ux|agents|tools)-)?(?:en|fr|de|es|it|pt-BR|ru|pl|zh-CN)\.json$|^error-codes\.json$",RegexOptions.CultureInvariant);
            foreach (string name in assembly.GetManifestResourceNames().Where(n => shipped.IsMatch(n)).OrderBy(n => n,StringComparer.OrdinalIgnoreCase)) {
                using (var reader = new StreamReader(assembly.GetManifestResourceStream(name)))
                    CheckJson("resource " + name,new System.Web.Script.Serialization.JavaScriptSerializer { MaxJsonLength = 16 * 1024 * 1024 }.Deserialize<object>(reader.ReadToEnd()),findings);
                jsonFiles++;
            }
        }
        Need(findings.Count == 0,"visible Coroq in shipped text:\n  " + String.Join("\n  ",findings.Take(40)));
        Need(tree == null || (jsonFiles >= 40 && docFiles >= 30 && codeFiles >= 100),"too little scanned: " + jsonFiles + " json, " + docFiles + " docs, " + codeFiles + " code files");
        Console.WriteLine(Suite + ": " + jsonFiles + " shipped locale/menu/setup/error/changelog JSON, " + docFiles + " docs/installer files and " + codeFiles +
            " UI source files scanned; no visible Coroq outside legal notices and technical identifiers" +
            (tree == null ? " (embedded resources only: no source tree)" : " (allowlist: " + String.Join(", ",UiAllowlist.Keys.OrderBy(k => k,StringComparer.Ordinal)) + "; docs/manual-migration.md approved migration guide)"));
    }
}
}
