// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;

namespace Coroq {
internal static class CrashLog {
    internal const string FileName = "crashes.log", Unreported = "without its own report";
    internal const int TailMost = 256 << 10;
    static readonly TimeSpan Near = TimeSpan.FromSeconds(10);
    static readonly DateTime Epoch = new DateTime(1970,1,1,0,0,0,DateTimeKind.Utc);
    static readonly Regex Begins = new Regex(@"^unix time ([0-9]{1,11}), process ([0-9]{1,9})\s*$",RegexOptions.CultureInvariant);
    static readonly Regex Found = new Regex(@"^Coroq: unhandled exception (0x[0-9a-f]{8} at \S+)(?:\s|$)",RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
    internal static bool Enabled { get { return Product.Enabled("COROQ_CRASH_LOG_READ"); } }

    internal sealed class Entry {
        internal DateTime At;
        internal int Pid;
        internal WindowsEvents.Fault Fault;
        internal readonly List<string> Frames = new List<string>();
        internal string Summary {
            get {
                bool heap = Fault.Code == CrashRules.Heap;
                string where = CrashRules.Where(CrashRules.Finder(Fault,Frames));
                return "The game crashed: " + (heap ? "a heap corruption" + (where == null ? "" : " found") : "exception 0x" + Fault.Code.ToString("X8",CultureInfo.InvariantCulture))
                    + (where == null ? "" : " in " + where) + ".";
            }
        }
    }

    internal static List<Entry> Read(TextReader reader) {
        var entries = new List<Entry>();
        Entry entry = null;
        string line;
        while ((line = reader.ReadLine()) != null) {
            var begins = Begins.Match(line);
            if (begins.Success) {
                entry = new Entry { At = Epoch.AddSeconds(Int64.Parse(begins.Groups[1].Value,CultureInfo.InvariantCulture)), Pid = Int32.Parse(begins.Groups[2].Value,CultureInfo.InvariantCulture) };
                entries.Add(entry);
            } else if (entry != null && entry.Fault != null) CrashRules.TakeFrame(entry.Frames,line);
            else if (entry != null) {
                var found = Found.Match(line);
                if (found.Success) entry.Fault = Shell.Crash.PrimaryFrom(found.Groups[1].Value);
            }
        }
        entries.RemoveAll(e => e.Fault == null);
        return entries;
    }
    static IEnumerable<Entry> In(string data) {
        var entries = new List<Entry>();
        try {
            if (!Directory.Exists(data)) return entries;
            foreach (string folder in Directory.EnumerateDirectories(data)) {
                string file = Path.Combine(folder,FileName);
                if (!File.Exists(file)) continue;
                Files.NoLinks(file);
                using (var stream = new FileStream(file,FileMode.Open,FileAccess.Read,FileShare.ReadWrite | FileShare.Delete)) {
                    if (stream.Length > TailMost) stream.Seek(-TailMost,SeekOrigin.End);
                    using (var reader = new StreamReader(stream,Encoding.UTF8)) entries.AddRange(Read(reader));
                }
            }
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        return entries;
    }
    internal static void Complete(Shell.Crash crash,string data) {
        if (!Enabled || crash.Primary != null) return;
        bool run = crash.Pid > 0 && crash.Started != default(DateTime);
        if (!run && !crash.ReportTime.HasValue) return;
        DateTime end = run ? crash.Started + crash.Duration : crash.ReportTime.Value, from = run ? crash.Started.AddSeconds(-1) : end - Near;
        var entry = In(data).Where(e => e.At >= from && e.At <= end + Near && (!run || e.Pid == crash.Pid) && crash.EndsWith(e.Fault.Code)).OrderBy(e => (e.At - end).Duration()).FirstOrDefault();
        if (entry == null) return;
        crash.Primary = CrashRules.Finder(entry.Fault,entry.Frames);
        crash.Frames.Clear(); crash.Frames.AddRange(entry.Frames);
        if (!crash.ReportTime.HasValue) crash.ReportTime = entry.At;
        if (crash.Summary == null || crash.Summary.Contains(Unreported)) crash.Summary = entry.Summary;
        crash.FindRule();
    }
}
}
