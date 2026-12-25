// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;

namespace Coroq {
internal sealed partial class Shell {
    internal static readonly Regex HiddenInTexts = new Regex("vi" + "rage",RegexOptions.IgnoreCase | RegexOptions.CultureInvariant | RegexOptions.Compiled);
    internal static void ToolName38Checks(string root) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("toolName38: " + what); };
        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            var hits = l.Strings.Where(p => HiddenInTexts.IsMatch(p.Value)).Select(p => p.Key).ToList();
            need(hits.Count == 0,code + ": " + String.Join(",",hits));
            foreach (string key in new[]{"benchCredit","benchAuthors"}) {
                string credit = l.T(key);
                need(credit.Contains("enzo_frnt") && credit.Contains("GPL-3.0") && !credit.Contains("MIT") && credit.Contains("Indica") && (code == "en" || credit != new Locale("en").T(key)),code + ": the credit " + credit);
            }
            foreach (string key in new[]{"benchByCamera","benchByRoute","benchByBuiltin","benchByVaried","benchBy_atlantic","benchBy_atlantic_day_night"})
                need(l.T(key,3).Length > 0 && !l.T(key,3).Contains("enzo_frnt"),code + ": " + key + " leaves the credit to its own line");
            need(!l.Strings.ContainsKey("benchViragePage"),code + ": no page of the tool");
            foreach (string key in new[]{"benchRun","benchTitle"}) need(l.T(key).Length > 0 && !l.T(key).Contains("("),code + ": " + key + " " + l.T(key));
        }
        foreach (string lang in new[]{"en","fr"}) need(!HiddenInTexts.IsMatch(Cli.Help(lang)),lang + ": the command line's help");
        var p2 = new Preferences { onboarded = true, language = "en" };
        var shell = new Shell(Path.Combine(root,"toolname38"),p2,true);
        shell.page = "settings"; shell.section = "about"; shell.RenderPage(false);
        var texts = LogicalTexts(shell.stage).ToList();
        need(texts.Contains(shell.T("benchAuthors")),"the credit on the About page");
        need(!texts.Any(t => HiddenInTexts.IsMatch(t)),"nothing of the tool's name or of github on the About page");
        string head = shell.SummaryHead(shell.DemoRuns()[0]);
        need(head.StartsWith(ProductNames.Product + " ") && !HiddenInTexts.IsMatch(head),"the copied summary's first line: " + head);
        Console.WriteLine("toolName38: the tool's name in no language file and no help text, once on the About page; the author's credit (GPL-3.0) in " + Locale.Codes.Length + " languages");
    }
}
}
