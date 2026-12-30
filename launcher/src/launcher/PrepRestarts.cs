// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Text.RegularExpressions;
using System.Threading.Tasks;

namespace Coroq {
internal sealed class PrepRestarts {
    internal const string Switch = "COROQ_PREP_RESTARTS";
    internal const int Most = 20, MostErrors = 4, MostIdle = 4;
    internal static bool Enabled { get { return Product.Enabled(Switch); } }

    readonly bool complete;
    int asked, least, errors, idle;
    bool heard;
    internal int Ended;
    internal Problem Last;

    internal PrepRestarts(bool complete) { this.complete = complete; }

    internal static bool Crash(int code) {
        return code < 0 && code != unchecked((int)0xC000013A) && code != unchecked((int)0xC0000142) && code != unchecked((int)0xC000026B);
    }

    bool Again(Problem p) {
        Ended++; Last = p;
        if (p.Seen == null || p.Seen.Heard || p.Seen.Cause != null) heard = true;
        if (!Enabled) return Ended < 2;
        if (p.Seen != null) asked = Math.Max(asked,p.Seen.Total);
        int left = p.Seen == null ? Int32.MaxValue : p.Seen.Total - Math.Max(0,p.Seen.Done - p.Seen.Failed);
        if (Ended == 1 || left < least) { least = left; idle = 0; } else idle++;
        if (Crash(p.Code)) return idle < MostIdle && Ended < Most;
        errors++;
        return idle == 0 && errors < MostErrors;
    }

    static readonly Regex Removed = new Regex(@"host device (?:was removed \(|removed: )HRESULT 0x887a00(05|06|07|20)",RegexOptions.Compiled | RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
    internal static string CauseOf(string line) {
        if (line.IndexOf("host device",StringComparison.Ordinal) >= 0) {
            var m = Removed.Match(line);
            if (m.Success) return m.Groups[1].Value == "05" ? "stopCardLost" : m.Groups[1].Value == "06" ? "stopCardHung" : m.Groups[1].Value == "07" ? "stopCardReset" : "stopDriverError";
        }
        if (line.IndexOf("insufficient commit headroom",StringComparison.Ordinal) >= 0 || line.StartsWith("memory allocation of ",StringComparison.Ordinal)) return "prepNoMemory";
        if (!line.StartsWith("error[",StringComparison.Ordinal)) return null;
        string known = StopWords.Cause(line);
        if (known == "stopMemory") return "prepNoMemory";
        return known == "stopDiskFull" || known == "stopRefused" || known == "stopInUse" ? known : null;
    }
    internal string Cause { get { return Last == null || Last.Seen == null ? null : Last.Seen.Cause; } }
    internal bool Silent { get { return Ended > 0 && !heard; } }

    WarmupProgress Carry(WarmupProgress value) {
        if (value == null || !Enabled) return value;
        if (Ended == 0 || value.Total >= asked) { asked = value.Total; return value; }
        var whole = value.Copy();
        whole.Done += asked - value.Total; whole.Total = asked;
        return whole;
    }

    sealed class Feed : IProgress<WarmupProgress> {
        internal PrepRestarts Runs;
        internal IProgress<WarmupProgress> To;
        public void Report(WarmupProgress value) { To.Report(Runs.Carry(value)); }
    }

    internal WarmupProgress Through(Func<IProgress<WarmupProgress>,WarmupProgress> run,IProgress<WarmupProgress> report,Func<bool> paused,Action retry) {
        var feed = report == null ? null : new Feed { Runs = this, To = report };
        for (;;) {
            try { return Carry(run(feed)); }
            catch (Problem p) {
                if (p.Message != "warmupFailed" || (paused != null && paused()) || (complete && !Enabled)) throw;
                if (!Again(p)) return null;
                if (retry != null) retry();
            }
        }
    }

    internal string Said {
        get {
            string at = Last == null || Last.Seen == null ? "" : ", " + Last.Seen.Done + " of " + Last.Seen.Total;
            return "run " + Ended + " ended with an error (exit code " + (Last == null ? "unknown" : Last.Code < 0 ? "0x" + Last.Code.ToString("X8") : Last.Code.ToString()) + at + ")";
        }
    }
}

internal sealed partial class Shell {
    Problem GaveUp(PrepRestarts runs,WarmupProgress last,int asked) {
        if (runs.Silent) return new Problem("warmupBlocked");
        return new Problem("warmupGaveUp",Grouped(Math.Max(0,Math.Min(last.Done,asked) - last.Failed)),Grouped(asked)) { Cause = runs.Cause };
    }
    async Task<WarmupProgress> Prepared(GameEntry g,PrepRestarts runs,WarmRetry attempt,PrepFinishState finish,Func<IProgress<WarmupProgress>,WarmupProgress> run) {
        bool used = false;
        Action retry = delegate {
            Diagnostics.LauncherLog(home,"Preparation of " + g.Title + ": " + runs.Said + ", started again (" + PrepRestarts.Switch + "=0: once at most)");
            if (finish != null) finish.Again();
            if (attempt == null) return;
            if (!attempt.retried) { attempt.UseRetry(); used = true; }
            Persist();
        };
        var made = await ObserveWarm<WarmupProgress,WarmupProgress>(ShowWarmProgress,report => runs.Through(run,report,() => warmSkip,delegate { Dispatcher.Invoke(retry); }));
        if (used && PrepRestarts.Enabled && Precompile.Whole(made)) attempt.retried = false;
        return made;
    }
}
}
