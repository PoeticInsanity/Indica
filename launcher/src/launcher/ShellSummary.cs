// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Windows;

namespace Coroq {
internal sealed partial class Shell {
    internal string SummaryText() {
        var saved = locale;
        try {
            locale = new Locale("en");
            var g = CheckedGame;
            var lines = new List<string> { ProductNames.Product + " " + Product.Version + ", engine " + EngineVersion };
            foreach (var c in ChecksOf(g))
                lines.Add((c.State == CheckState.Fail ? "Problem, " : c.State == CheckState.Warn ? "To check, " : "") + c.Label + ": " + c.Value);
            var last = g == null || demo || !SessionHistory.Enabled ? null : SessionHistory.Read(TitleFolder(g)).FirstOrDefault();
            if (last != null) lines.Add(SessionLine(last));
            var privacy = demo ? new DiagnosticPrivacy(null,"user","host") : RunNote.Privacy();
            return String.Join("\r\n",lines.Select(l => privacy.Line(l.Replace('\n',' '))));
        } finally { locale = saved; }
    }
    internal static string SessionLine(PastSession s) {
        var said = new List<string>();
        if (s.Started.HasValue) said.Add(s.Started.Value.ToString("yyyy-MM-dd HH:mm",CultureInfo.InvariantCulture) + " UTC");
        said.Add((s.seconds / 60).ToString(CultureInfo.InvariantCulture) + " min");
        said.Add(s.Crashed ? "stopped with 0x" + s.code.ToString("X8",CultureInfo.InvariantCulture) : s.world ? "ended well" : "ended before the world");
        foreach (string word in new[]{ s.console,s.upscaler,s.fg }) if (!String.IsNullOrEmpty(word)) said.Add(word);
        if (!String.IsNullOrEmpty(s.version)) said.Add(ProductNames.Product + " " + s.version);
        return "Last session: " + String.Join(", ",said);
    }
    internal void CopySummary() {
        string text = SummaryText();
        try { if (CopyProbe != null) CopyProbe(text); else Clipboard.SetText(text); }
        catch (ExternalException) { Toast(T("pathNotCopied"),null,"error"); return; }
        Toast(T("summaryCopied"),null,"success");
    }
    internal void OpenLogs() { if (!demo) Reveal(home); }

    static string ProgramVersion(string program) {
        try { return File.Exists(program) ? FileVersionInfo.GetVersionInfo(program).ProductVersion : null; }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return null; }
    }
}
}
