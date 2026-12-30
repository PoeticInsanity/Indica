// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

namespace Coroq {
internal sealed partial class Shell {
    internal static bool PrepIncomplete(GameEntry g,GameEntry warming = null,bool essentialOnly = false) {
        return g != null && (PrepHoldsBench(g) || g.PartlyPrepared || (!essentialOnly && (g == warming || RenewedShaders.Left(g) || CompleteDue(g))));
    }
    internal const string AllowEssentialVariable = "COROQ_BENCH_ALLOW_ESSENTIAL";
    internal static bool AllowEssential { get { return Environment.GetEnvironmentVariable(AllowEssentialVariable) == "1"; } }
    string PrepLeftTime(GameEntry g) {
        double seconds = 0;
        bool running = g == warmGame && warmValue.Total > 0 && !warmChecking && !warmReading;
        if (PrepHoldsBench(g) || g.PartlyPrepared) {
            int left = running && !warmFull ? warmValue.Total - warmValue.Done : Math.Max(0,g.pipelines - g.prepared);
            if (left <= 0 || prefs.essentialRate <= 0) return null;
            seconds += PrepSeconds(left,true)[0];
        }
        if (RenewedShaders.Left(g)) {
            int threads = ShaderThreads(WorkersFor(false,true));
            seconds += RenewedTime(g,threads).Part(running && warmRenews ? 1 - (double)warmValue.Done / warmValue.Total : 1).High;
        }
        if (CompleteDue(g)) {
            int left = running && warmFull ? warmValue.Total - warmValue.Done : g.fullLeft;
            if (left <= 0 || prefs.prepRate <= 0) return null;
            seconds += PrepSeconds(left,false)[0];
        }
        return seconds > 0 ? T("aboutTime",Duration(seconds)) : null;
    }
    string PrepLeft(GameEntry g) {
        string left = Outstanding(g);
        if (left != null) return left;
        if (g.PartlyPrepared) return T("shadersPartial");
        if (RenewedShaders.Left(g)) return T("shadersRenewed",Grouped(g.renewed));
        if (CompleteDue(g) && CompleteLine(g) != null) return CompleteLine(g);
        return T(warmGame == g ? "prepPill" : "warmupNeeded");
    }
    void FinishPrepFirst(GameEntry g) {
        if (warmGame == g) Precompile.Hurry(WorkersFor(warmFull,true));
        else if (PrepHoldsBench(g) || g.PartlyPrepared || RenewedShaders.Left(g)) {
            if (warmGame != null) Ahead(g); else StartWarmup(g);
        }
        else {
            StartComplete(g);
        }
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Benchmark: the preparation of " + g.Title + " finished first (" + (warmGame == g ? "under way" : g.shaders ?? "never") + ")");
        OpenShaders(g);
    }
    void KeepPrepMark(GameEntry g,string run) {
        if (!PrepIncompleteOn(g,g.console)) return;
        try { BenchPrepMark.Write(RunNote.Home(run),g); }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; Diagnostics.LauncherLog(home,"Benchmark: the incomplete preparation not noted beside the run: " + e.Message); }
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"Benchmark: started with the preparation incomplete (" + PrepLeft(g) + "), the run marked");
    }
}

internal static class BenchPrepMark {
    internal const string FileName = "bench-prep.json", Format = "coroq-bench-prep";
    internal const string Key = "preparation_incomplete";
    internal static void Write(string folder,GameEntry g) {
        if (String.IsNullOrEmpty(folder) || g == null) return;
        Directory.CreateDirectory(folder);
        Files.WriteAtomic(Path.Combine(folder,FileName),Files.Json.Serialize(new Dictionary<string,object> { {"format",Format}, {"version",1}, {Key,true},
            {"shaders",g.shaders ?? "never"}, {"prepared",g.prepared}, {"pipelines",g.pipelines}, {"partial",g.PartlyPrepared},
            {"complete_wanted",g.fullWanted}, {"complete_left",g.fullChecked ? (object)g.fullLeft : null},
            {"written_utc",DateTime.UtcNow.ToString("o",CultureInfo.InvariantCulture)} }));
    }
    internal static bool Read(string folder) { return Read(folder,Benchmark.ReadJson); }
    internal static bool Read(string folder,Func<string,Dictionary<string,object>> json) {
        if (String.IsNullOrEmpty(folder)) return false;
        var doc = json(Path.Combine(folder,FileName));
        return doc != null && object.Equals(doc.Get("format"),Format) && doc.Get(Key) is bool && (bool)doc[Key];
    }
}
}
