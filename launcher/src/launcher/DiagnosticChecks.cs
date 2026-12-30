// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;

namespace Coroq {
internal static class DiagnosticChecks {
    static void Require(bool ok,string reason) { if (!ok) throw new InvalidOperationException(reason); }
    static Dictionary<string,string> Read(string zip) {
        using (var bytes = File.OpenRead(zip))
        using (var archive = new ZipArchive(bytes,ZipArchiveMode.Read)) {
            return archive.Entries.ToDictionary(e => e.FullName,e => {
                using (var r = new StreamReader(e.Open())) return r.ReadToEnd();
            });
        }
    }
    internal static void Run(string root,string home,Preferences p) {
        var profile = Path.Combine(root,"Users","SampleAccount");
        var privacy = new DiagnosticPrivacy(profile,"SampleAccount","sample-host");
        var dest = Path.Combine(root,"exports");
        p.data = Path.Combine(profile,"data"); p.cache = Path.Combine(profile,"cache");
        var empty = new Hardware();
        string system = DiagnosticSystem.Describe(p,empty,new Product.Receipt(),new Locale("en"),false,privacy);
        string fallback = Environment.GetEnvironmentVariable(Gpu.BarycentricsFallback);
        try {
            foreach (string value in new[]{ null, "0" })
            foreach (var reads in new bool?[]{ null, false, true }) {
                Environment.SetEnvironmentVariable(Gpu.BarycentricsFallback,value);
                var card = new Gpu { name = "Intel(R) Arc(TM) A750 Graphics", vendor = 0x8086, fl12 = true, mesh = true, barycentrics = reads };
                string said = DiagnosticSystem.Describe(p,new Hardware { gpus = new[]{ card } },new Product.Receipt(),new Locale("en"),false,privacy);
                Require(said.Contains("| barycentrics: " + (reads.HasValue ? reads.Value.ToString() : "unknown") + " |"),"what the card says of barycentrics");
                Require(said.Contains("Known on this card: wire fences, foliage and some surfaces are missing") == (reads == false && value == "0"),"the surfaces a card misses");
            }
        } finally { Environment.SetEnvironmentVariable(Gpu.BarycentricsFallback,fallback); }
        var first = Diagnostics.Write(home,p,dest,system,privacy,4096);
        var missing = Read(first);
        Require(missing.Count == 3 && missing["system.txt"].Contains("GPU: unknown") && missing["README.txt"].Contains("defaults"),"missing hardware or folders");
        Require(Regex.IsMatch(Path.GetFileName(first),@"^indica-diagnostics-\d{8}-\d{6}\.zip$"),"filename");
        string temp = Path.Combine(p.data,"12345678","temp"), pipelines = Path.Combine(p.cache,"pipelines");
        Directory.CreateDirectory(temp); Directory.CreateDirectory(pipelines);
        p.Write(home);
        var raw = Path.Combine(home,"settings");
        File.WriteAllText(raw,File.ReadAllText(raw).TrimEnd('}') + ",\"token\":\"sample-secret\"}");
        File.WriteAllText(Path.Combine(temp,"SampleAccount.crash.log"),profile.ToUpperInvariant() +
            "\r\nSampleAccount sample-host\r\nexception 0xc0000005\nAuthorization: Bearer sample-secret\n192.0.2.1\n" +
            "Cookie: theme=dark; sid=sample-cookie\ntoken: Basic sample-basic\n{\"access_token\": \"sample-token\", \"clientSecret\":\"sample-client\"}\n" +
            "LoadLibrary failed: nvngx_dlss.dll not found in C:\\Games\\Sample Studio\\Title\\bin\\nvngx_dlss.dll\nunknownOpaqueValue");
        File.WriteAllText(Path.Combine(p.data,"crashes.log"),"fatal exception 0x80",Encoding.Unicode);
        File.WriteAllText(Path.Combine(temp,"bad.crash.log"),"\0binary");
        File.WriteAllText(Path.Combine(temp,"save.dat"),"private-save");
        string game = Path.Combine(p.data,"installation");
        Directory.CreateDirectory(game); File.WriteAllText(Path.Combine(game,"MicrosoftGame.Config"),"");
        File.WriteAllText(Path.Combine(game,"never.crash.log"),"draws=731946285");
        File.WriteAllText(Path.Combine(pipelines,"precompiled-v1.txt"),"precompiled 123");
        File.WriteAllText(Path.Combine(home,"session.log"),"frame 24");
        var launch = new System.Diagnostics.ProcessStartInfo();
        launch.EnvironmentVariables["COROQ_WIDE_THREADS"] = "7";
        Diagnostics.RecordLaunch(home,launch);
        string stopped = Shell.SessionFailure(new InvalidOperationException("worker\r\n  stopped"));
        Require(stopped == "Session: the launch stopped on an error: InvalidOperationException: worker stopped","a work stop in one line (" + stopped + ")");
        string refused = Shell.SessionFailure(new Problem("engineStartFailed","engine.exe","access denied"));
        Require(refused.StartsWith("Session: the launch stopped on an error: ",StringComparison.Ordinal) && refused.Contains("engine.exe") && refused.Contains("access denied")
            && refused.IndexOf('\n') < 0,"a refused start in English words (" + refused + ")");
        Diagnostics.LauncherLog(home,stopped);
        string pace = ThreadPace.Ended(false,11099,13215,new ThreadPace.Trial { Best = 22.04, Whole = 250 });
        Diagnostics.LauncherLog(home,pace);
        File.WriteAllText(Path.Combine(home,"precompile.log"),"precompile total=14");
        string zip = Diagnostics.Write(home,p,dest,profile.Replace('\\','/') + " sample-host",privacy,4096);
        Require(zip != first && File.Exists(first),"no replacement on collision");
        var files = Read(zip);
        string all = String.Join("\n",files.Select(kv => kv.Key + "\n" + kv.Value));
        Require(files.Count == 9 && files.Keys.Count(k => k.StartsWith("logs/crash-")) == 2,"eligible sources");
        Require(files["system.txt"].Contains("%USERPROFILE%") && files["config/settings.json"].Contains("%USERPROFILE%"),"profile masking");
        Require(all.Contains("exception 0xc0000005"),"diagnostic values");
        Require(files["logs/launcher.log"].Contains("COROQ_WIDE_THREADS=7"),"profile at launch");
        Require(files["logs/launcher.log"].Contains("Session: the launch stopped on an error: InvalidOperationException: worker stopped"),"a session's work stopped on an error, kept with its launch");
        Require(files["logs/launcher.log"].Contains(pace),"the pace of a preparation, for another processor's times");
        Require(all.Contains("LoadLibrary failed: nvngx_dlss.dll not found in [folder]\\nvngx_dlss.dll"),"engine words kept");
        Require(all.Contains("\nunknownOpaqueValue\n"),"unknown words kept");
        foreach (string secret in new[]{"SampleAccount","sample-host","sample-secret","192.0.2.1","private-save","private.exe","731946285",
                                        "sample-cookie","sample-basic","sample-token","sample-client","Sample Studio"})
            Require(all.IndexOf(secret,StringComparison.OrdinalIgnoreCase) < 0,"private data: " + secret);
        Require(files.Keys.All(k => files["README.txt"].Contains(k)) && files["README.txt"].Contains("non-text"),"manifest");
        File.WriteAllText(Path.Combine(home,"session.log"),"draws=7");
        File.SetLastWriteTimeUtc(Path.Combine(home,"session.log"),DateTime.UtcNow.AddDays(1));
        foreach (string name in new[]{ "engine.log","engine.1.log","engine.4.log" }) Require(Diagnostics.Parts.Of("logs/" + name) == "engine",name + " with the engine's logs");
        Require(Diagnostics.Parts.Of("logs/engine-precompile.log") == "shaders" && Diagnostics.Parts.Of("config/engine.json") == "system","the engine's logs only");
        var capped = Read(Diagnostics.Write(home,p,dest,system,privacy,10));
        Require(capped["logs/session.log"] == "draws=7\n" && capped["README.txt"].Contains("size limit"),"newest logs first");
        Require(capped.Where(kv => kv.Key.StartsWith("logs/")).Sum(kv => Encoding.UTF8.GetByteCount(kv.Value)) <= 10,"byte cap");
        var counts = Diagnostics.Available(home,p);
        Require(counts["engine"] == 1 && counts["crash"] == 3 && counts["shaders"] == 2 && counts["launcher"] == 1,"available parts");
        var parts = new Diagnostics.Parts();
        parts.Included.Remove("engine"); parts.Included.Remove("system");
        var chosen = Read(Diagnostics.Write(home,p,dest,system,privacy,4096,parts));
        Require(!chosen.ContainsKey("logs/session.log") && !chosen.ContainsKey("system.txt") && !chosen.ContainsKey("config/settings.json"),"left out");
        Require(chosen.ContainsKey("logs/launcher.log") && chosen.Keys.Count(k => k.StartsWith("logs/crash-")) == 2 && chosen.ContainsKey("logs/precompile.log"),"kept");
        Require(chosen["README.txt"].Contains("Left out by the person") && chosen["README.txt"].Contains("logs/session.log") && chosen["README.txt"].Contains("system.txt"),"manifest of choices");
        string older = Path.Combine(Benchmark.Runs(home),"20261207-101500"), newest = Path.Combine(Benchmark.Runs(home),"20261207-161000");
        Directory.CreateDirectory(older); Directory.CreateDirectory(newest);
        File.WriteAllText(Path.Combine(older,"scenario.jsonl"),"{\"event\":\"finish\",\"name\":\"session\"}\n");
        File.WriteAllText(Path.Combine(newest,"scenario.jsonl"),"{\"event\":\"error\",\"name\":\"flight_position_mismatch\"}\n");
        File.WriteAllText(Path.Combine(newest,"virage-loaded.txt"),"load-time thread " + profile + "\nmapped-title call\n");
        File.WriteAllText(Path.Combine(newest,"frames.csv"),"elapsed_seconds\n1\n");
        Require(Diagnostics.Available(home,p)["benchmark"] == 2,"benchmark part: " + Diagnostics.Available(home,p)["benchmark"]);
        var sent = Read(Diagnostics.Write(home,p,dest,system,privacy,4096));
        Require(sent.ContainsKey("logs/benchmark/scenario.jsonl") && sent["logs/benchmark/scenario.jsonl"].Contains("flight_position_mismatch")
            && sent.ContainsKey("logs/benchmark/virage-loaded.txt") && sent["logs/benchmark/virage-loaded.txt"].Contains("mapped-title call")
            && !sent["logs/benchmark/virage-loaded.txt"].Contains("SampleAccount") && !sent.ContainsKey("logs/benchmark/frames.csv"),"benchmark run in the report");
        string frames = Path.Combine(newest,"presents.csv");
        File.WriteAllText(frames,"qpc_ticks,qpc_hz,swap_chain,generated\n112253310060,10000000,0000027A007C7BD0,0\n" + profile + " SampleAccount\n"
            + "112253476727,10000000,0000027A007C7BD0,1\n112253643394,10000000,0000031B00AA0010,0\n112253810061,10000000,0000027A007C7BD0,0\n");
        Require(Diagnostics.Available(home,p)["benchmark"] == 3,"benchmark part with its frame file: " + Diagnostics.Available(home,p)["benchmark"]);
        var timed = Read(Diagnostics.Write(home,p,dest,system,privacy,4096));
        string carried = timed.ContainsKey("logs/benchmark/presents.csv") ? timed["logs/benchmark/presents.csv"] : "";
        Require(carried == "qpc_ticks,qpc_hz,swap_chain,generated\n112253310060,10000000,0000000000000001,0\n112253476727,10000000,0000000000000001,1\n"
            + "112253643394,10000000,0000000000000002,0\n112253810061,10000000,0000000000000001,0\n","frame file in the report: " + carried);
        Require(timed["README.txt"].Contains("logs/benchmark/presents.csv  (4 frames"),"frame file in the manifest");
        int kept, total;
        string last = Encoding.ASCII.GetString(Diagnostics.Presents(frames,40 + 2 * 41,out kept,out total));
        Require(kept == 2 && total == 4 && last.StartsWith("qpc_ticks,") && last.Contains("112253643394,") && last.Contains("112253810061,") && !last.Contains("112253476727,"),
            "frame file capped to its last lines: " + kept + " of " + total);
        File.WriteAllText(frames,"qpc_ticks,qpc_hz,swap_chain,generated\n");
        Require(Diagnostics.Presents(frames,1 << 20,out kept,out total) == null && !Read(Diagnostics.Write(home,p,dest,system,privacy,4096)).ContainsKey("logs/benchmark/presents.csv"),
            "an empty frame file stays out");
        var noBench = new Diagnostics.Parts(); noBench.Included.Remove("benchmark");
        Require(!Read(Diagnostics.Write(home,p,dest,system,privacy,4096,noBench)).Keys.Any(k => k.StartsWith("logs/benchmark/")),"benchmark part left out");
        foreach (var code in Locale.Codes) Require(new Locale(code).T("exportDiagnostics").Length > 0,"locale");
        string mfg = Path.Combine(home,"games","0123456789abcdef","mfg-unlocker");
        Directory.CreateDirectory(mfg);
        File.WriteAllText(Path.Combine(mfg,"RTXMFG-Universal.json"),"{\"followGame\": true, \"multiplier\": 4}");
        File.WriteAllText(Path.Combine(mfg,"RTXMFG-Universal.status.json"),"{\"loaded\": true, \"config\": \"" + profile.Replace("\\","\\\\") + "\\x.json\"}");
        var games = Read(Diagnostics.Write(home,p,dest,system,privacy,4096));
        Require(games["config/games/0123456789abcdef/mfg-unlocker/RTXMFG-Universal.json"].Contains("\"multiplier\": 4"),"MFG Unlocker settings");
        string state = games["config/games/0123456789abcdef/mfg-unlocker/RTXMFG-Universal.status.json"];
        Require(state.Contains("\"loaded\": true") && state.IndexOf("SampleAccount",StringComparison.OrdinalIgnoreCase) < 0,"MFG Unlocker state, masked");
        Require(games["README.txt"].Contains("config/games/0123456789abcdef/mfg-unlocker/RTXMFG-Universal.status.json"),"manifest of MFG Unlocker");
        Require(!games.ContainsKey(Diagnostics.SaidEntry),"no words of the player, no " + Diagnostics.SaidEntry);
        string gpu;
        Func<string,Dictionary<string,string>> tell = words => Read(Diagnostics.Write(home,p,dest,system,privacy,4096,null,null,null,out gpu,words));
        var spoken = tell("  Black screen at the harbor, 21:30\r\nin " + profile + "\\Saves of SampleAccount on sample-host, token: sample-secret\r\n");
        string own = spoken[Diagnostics.SaidEntry];
        Require(own.StartsWith("Black screen at the harbor, 21:30\n",StringComparison.Ordinal) && spoken["README.txt"].Contains(Diagnostics.SaidEntry),"the player's words in the report, in its list: " + own);
        foreach (string secret in new[]{ "SampleAccount","sample-host","sample-secret" }) Require(own.IndexOf(secret,StringComparison.OrdinalIgnoreCase) < 0,"the player's words masked: " + own);
        Require(!tell(" \r\n ").ContainsKey(Diagnostics.SaidEntry) && Encoding.UTF8.GetByteCount(tell(new string('a',Diagnostics.SaidMost + 50))[Diagnostics.SaidEntry]) == Diagnostics.SaidMost + 1,"blank words left out, long ones cut");
    }
}
}
