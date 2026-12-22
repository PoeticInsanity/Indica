// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Linq;
using Doc = System.Collections.Generic.Dictionary<string,object>;

namespace Coroq {
internal static class StabilityChecks {
    static void Check(bool ok,string reason) {
        if (!ok) throw new InvalidOperationException("stability: " + reason);
    }

    static void Report(string home) {
        var privacy = new DiagnosticPrivacy(home,"synthetic-account","synthetic-host");
        var prefs = new Preferences { data = Path.Combine(home,"data"), cache = Path.Combine(home,"cache") };
        string file = Diagnostics.Write(home,prefs,Path.Combine(home,"app"),Path.Combine(home,"out"),"fixture",privacy,1 << 20);
        using (var zip = new ZipArchive(File.OpenRead(file),ZipArchiveMode.Read)) {
            Check(zip.GetEntry("logs/exit-origin.txt") == null,"raw milestones");
            using (var reader = new StreamReader(zip.GetEntry("logs/launcher.log").Open())) {
                string log = reader.ReadToEnd();
                Check(log.Contains("Stability ") && log.Contains("stall_ms") && log.Contains("30500") && log.Contains("origin"),"report observations");
                Check(!log.Contains("pid=") && !log.Contains("synthetic-account") && !log.Contains("@"),"identifying fields");
            }
        }
        Console.WriteLine("stability: report bytes=" + new FileInfo(file).Length.ToString(CultureInfo.InvariantCulture));
    }

    static void StoppedPrograms() {
        Check(EngineErrors.Shown(@"thread 'main' (4242) panicked at src\launcher\visual.rs:160:5:") == "thread 'main' (4242) panicked at visual.rs:160:5:","the line of an error of ours");
        Check(EngineErrors.Shown("thread '<unnamed>' panicked at /home/someone/coroq/engine/crates/coroq-hle/src/lib.rs:7:1:") == "thread '<unnamed>' panicked at lib.rs:7:1:","no folder in it");
        foreach (string hidden in new[]{ @"thread 'main' panicked at C:\Users\someone\secret.txt:1:1:", @"C:\Users\someone\save.bin", "token abc", "thread 'a/b' panicked at x.rs:1:1:", new string('y',513) })
            Check(EngineErrors.Shown(hidden) == "[private]","a private line shown: " + hidden.Substring(0,Math.Min(40,hidden.Length)));
        Check(EngineErrors.Shown("no entry found for key") == "no entry found for key","the reason itself");
    }

    internal static void Run(string home) {
        StoppedPrograms();
        string[] names = { "COROQ_STABILITY_REPORT","COROQ_LAUNCHER_DIAGNOSTICS" };
        var before = names.Select(k => Environment.GetEnvironmentVariable(k)).ToArray();
        try {
            Directory.CreateDirectory(home);
            Environment.SetEnvironmentVariable(names[0],null);
            Environment.SetEnvironmentVariable(names[1],"1");
            var now = DateTimeOffset.UtcNow;
            string file = Path.Combine(home,"exit-origin.txt");
            string header = "v=1 unix=" + now.ToUnixTimeSeconds().ToString(CultureInfo.InvariantCulture) + " pid=37 phase=before origin=unknown\n";
            File.WriteAllText(file,header + "phase=thread origin=unknown\norigin=title_return code=1\nsynthetic-account@example.invalid\n");
            string tail = "stability; profile=series-s frame_stall_ms=30500 pipelines=4 resumed=true last_pipeline_ms=29000";
            Check(Stability.Read(home,38,now.UtcDateTime,"WARN guest: " + tail) == null,"foreign child");
            Check(Stability.Read(home,37,now.UtcDateTime.AddSeconds(3),"") == null,"stale launch");
            var d = Stability.Read(home,37,now.UtcDateTime,"WARN coroq_gpu::diag::stall: " + tail);
            Check(d != null && (int)d["origin"] == 3 && (int)d["failed"] == 1 && (int)d["thread"] == 1 &&
                (int)d["profile"] == 1 && (int)d["pipelines"] == 4 && (int)d["resumed"] == 1,"child evidence");
            var line = Stability.Read(home,37,now.UtcDateTime,"2026-12-20T01:00:00.000Z  warn   stall: " + tail);
            var guest = Stability.Read(home,37,now.UtcDateTime,"2026-12-20T01:00:00.000Z  warn   guest: " + tail);
            Check(line != null && (int)line["pipelines"] == 4 && (guest == null || !guest.ContainsKey("stall_ms")),"the engine's line in the book's format, a guest's refused");
            Report(home);
            File.WriteAllText(file,new string('x',321));
            Check(Stability.Read(home,37,now.UtcDateTime,"") == null,"oversized file");
            Environment.SetEnvironmentVariable(names[0],"0");
            Check(Stability.Read(home,37,now.UtcDateTime,"WARN coroq_gpu::diag::stall: " + tail) == null,"off switch");
        } finally {
            for (int i = 0; i < names.Length; ++i) Environment.SetEnvironmentVariable(names[i],before[i]);
        }
    }
}
}
