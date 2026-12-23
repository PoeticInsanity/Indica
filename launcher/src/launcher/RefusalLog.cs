// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text.RegularExpressions;

namespace Coroq {
internal static class RefusalLog {
    internal static bool Enabled { get { return Product.Enabled("COROQ_REFUSAL_LOG"); } }

    internal static void Write(string home,string area,string reason,int status = 0) {
        if (!Enabled || String.IsNullOrEmpty(home)) return;
        string http = status == 0 ? "" : " HTTP " + status.ToString(CultureInfo.InvariantCulture);
        Diagnostics.LauncherLog(home,"raison exacte - " + area + http + ": " + reason);
    }
}

internal sealed class EngineErrors {
    readonly bool enabled = Product.Enabled("COROQ_ENGINE_STDERR");
    readonly Queue<string> tail = new Queue<string>();
    static readonly Regex Private = new Regex(@"(?i)\b(?:token|secret|password|authorization|cookie|bearer)\b|[A-Za-z0-9_+/=-]{32,}|\b[A-Z2-7]{4}(?:-?[A-Z2-7]{4}){2,3}\b|://|[\\/]",RegexOptions.CultureInvariant);

    static readonly Regex Stopped = new Regex(@"\A(thread '[^'\\/]{0,64}'(?: \([0-9]{1,10}\))? panicked at )(?:[^\r\n""<>|]{0,400}[\\/])?([A-Za-z0-9_-]{1,64}\.rs:[0-9]{1,7}:[0-9]{1,5}:?)\s*\z");

    internal static string Shown(string line) {
        if (line.Length > 512) return "[private]";
        var stopped = Stopped.Match(line);
        if (stopped.Success) return stopped.Groups[1].Value + stopped.Groups[2].Value;
        return Private.IsMatch(line) ? "[private]" : line;
    }
    internal void Read(string line) {
        if (!enabled || String.IsNullOrWhiteSpace(line)) return;
        if (tail.Count >= 8) tail.Dequeue();
        tail.Enqueue(Shown(line));
    }
    internal void Flush(string home,string text) {
        if (!enabled || String.IsNullOrEmpty(home)) return;
        if (text != null) using (var stream = new StringReader(text)) {
            string line;
            while ((line = stream.ReadLine()) != null) Read(line);
        }
        if (tail.Count == 0) return;
        var privacy = RunNote.Privacy();
        foreach (var line in tail)
            Diagnostics.LauncherLog(home,"engine stderr: " + privacy.Line(line));
    }
}
}
