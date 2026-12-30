// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text.RegularExpressions;

namespace Coroq {
internal sealed class DriverWork {
    internal const string Line = ProductNames.State + "driver-work ";
    const long Most = 1L << 40;
    public long read { get; set; }
    public long again { get; set; }
    public long againMs { get; set; }
    public long longestMs { get; set; }
    public long unprepared { get; set; }
    public long unpreparedMs { get; set; }
    public int session { get; set; }
    public string console { get; set; }
    public string version { get; set; }
    public string driver { get; set; }
    public long at { get; set; }

    internal static DriverWork Read(string raw) {
        if (raw == null || !raw.StartsWith(Line,StringComparison.Ordinal)) return null;
        var words = raw.Substring(Line.Length).Trim().Split(' ');
        var n = new long[6];
        if (words.Length < n.Length) return null;
        for (int i = 0; i < n.Length; i++)
            if (!Int64.TryParse(words[i],NumberStyles.None,CultureInfo.InvariantCulture,out n[i]) || n[i] > Most) return null;
        return new DriverWork { read = n[0], again = n[1], againMs = n[2], longestMs = n[3], unprepared = n[4], unpreparedMs = n[5] };
    }
    internal bool Any { get { return read > 0 || unprepared > 0; } }
    internal bool Valid { get {
        return new[]{ read, again, againMs, longestMs, unprepared, unpreparedMs, at }.All(n => n >= 0 && n <= Most) && session > 0
            && GameEntry.Consoles.Contains(console) && (version ?? "").Length <= 128 && (driver ?? "").Length <= 128;
    } }
    internal DriverWork In(int nth,string on,string launcher,string card,long now) {
        var kept = (DriverWork)MemberwiseClone();
        kept.session = nth; kept.console = on; kept.version = launcher; kept.driver = card; kept.at = now;
        return kept;
    }
    internal bool Replaces(DriverWork kept,long prepared) {
        return kept == null || kept.at < prepared || kept.console != console || kept.version != version || kept.driver != driver || again > kept.again;
    }

    static string Seconds(long ms) { return (ms / 1000.0).ToString("0.0",CultureInfo.InvariantCulture) + " s"; }
    internal string Said { get {
        return again + " of " + read + " prepared shaders took the driver 100 ms or more, as if it made them again (" + Seconds(againMs) + " in all, "
            + Seconds(longestMs) + " the longest); " + unprepared + " made without being prepared (" + Seconds(unpreparedMs) + ")";
    } }
    internal string InSession { get { return "Session " + session + " since the preparation: " + Said; } }
    internal string Report { get {
        var day = new DateTime(1970,1,1,0,0,0,DateTimeKind.Utc).AddSeconds(at);
        return InSession + "; " + day.ToString("yyyy-MM-dd",CultureInfo.InvariantCulture) + ", " + console + ", version " + (version ?? "unknown")
            + ", graphics driver " + (String.IsNullOrEmpty(driver) ? "unknown" : driver);
    } }
}

internal sealed class DriverFiles {
    static readonly Regex Worker = new Regex(@"precompile: worker ([0-9]{1,3}): the files of the driver's own cache open in this process: (.*)$",RegexOptions.Compiled);
    static readonly Regex Series = new Regex(@"\.([0-9]{1,3})\.parc ([0-9]{1,7}) MB written",RegexOptions.Compiled);
    readonly SortedDictionary<int,string> workers = new SortedDictionary<int,string>();
    static int Number(Group g) { return Int32.Parse(g.Value,CultureInfo.InvariantCulture); }
    internal bool Add(string line) {
        var said = Worker.Match(line);
        if (!said.Success) return false;
        if (said.Groups[2].Value.IndexOf(".parc ",StringComparison.Ordinal) < 0) return true;
        var series = Series.Matches(said.Groups[2].Value).Cast<Match>().GroupBy(m => Number(m.Groups[1])).OrderBy(s => s.Key)
            .Select(s => s.Key + " (" + s.Sum(m => Number(m.Groups[2])) + " MB)").ToList();
        workers[Number(said.Groups[1])] = series.Count > 0 ? "series " + String.Join(" and ",series) : "none";
        return true;
    }
    internal string Said { get { return workers.Count == 0 ? null : String.Join(", ",workers.Select(w => "program " + w.Key + " writes " + w.Value)); } }
}

internal sealed partial class Shell {
    void NoteDriverFiles(GameEntry g,WarmupProgress run) {
        if (run != null && run.DriverFiles != null && Diagnostics.Enabled)
            Diagnostics.LauncherLog(home,"Preparation of " + g.Title + ": in the driver's own cache, " + run.DriverFiles);
    }
    void NoteDriverWork(GameEntry g,string console,JournalSession journal) {
        var work = journal == null ? null : journal.DriverWork;
        if (demo || g == null || work == null || !work.Any) return;
        var gpu = hardware != null ? hardware.Preferred : null;
        bool kept = false;
        g.On(console,delegate {
            work = work.In(FirstAfterPrep(g) ? 1 : g.gamesSincePrep + 1,g.console,Product.Version,gpu != null ? gpu.driver : null,DateTimeOffset.UtcNow.ToUnixTimeSeconds());
            if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,work.InSession);
            if (!work.Replaces(g.driverWork,g.prepAt)) return;
            g.driverWork = work; kept = true;
        });
        if (kept) Persist();
    }
}
}
