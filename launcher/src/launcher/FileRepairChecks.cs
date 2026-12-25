// Copyright (C) 2026 the Indica contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using System.Windows.Controls;
using Answer = Coroq.UpdateFeedChecks.Answer;
using Published = Coroq.UpdateFeedChecks.Published;
using Request = Coroq.UpdateFeedChecks.Request;
using Server = Coroq.UpdateFeedChecks.Server;

namespace Coroq {
internal static class FileRepairChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("repairFiles: " + what); }
    sealed class Cut : Exception {}
    static byte[] Text(string s) { return Encoding.UTF8.GetBytes(s); }
    static byte[] Noise(int seed,int size) { var b = new byte[size]; new Random(seed).NextBytes(b); return b; }
    internal const string Engine = @"native\coroq-engine.exe", Shader = "native/shader-replace/a.txt", Guide = "docs/guide.md", Library = "coroq_simd.dll";

    internal static Dictionary<string,byte[]> Package(string version) {
        return new Dictionary<string,byte[]>(StringComparer.Ordinal) {
            {ProductNames.Launcher,Text("starter " + version)}, {ProductNames.Desktop,Text("desktop " + version + new string('d',70000))}, {Library,Text("library " + version)},
            {Engine.Replace('\\','/'),Text("engine " + version + new string('e',90000))}, {Shader,Text("shader")}, {"runtime/pkg/__init__.py",new byte[0]}, {Guide,Text("guide of " + version)},
            {"native/blob.bin",Noise(3,180000)} };
    }
    sealed class Place {
        internal string Install;
        internal UpdateStore Store;
        internal Dictionary<string,byte[]> Whole;
        internal readonly List<RepairState> Said = new List<RepairState>();
        internal readonly List<string> Log = new List<string>();
        internal Published Release;
        internal FileRepair Work;
        internal string Channel;
        internal string At(string name) { return Path.Combine(Install,UpdateManifest.Local(name)); }
        internal string Downloads { get { return Path.Combine(Store.Root,FileRepair.FolderName); } }
        internal string Aside { get { return Path.Combine(Install,FileRepair.AsideName); } }
        internal string Zip { get { return Path.Combine(Downloads,IndicaUpdate.PayloadAsset); } }
        internal void AsShipped(string but,string what) {
            foreach (var pair in Whole) {
                if (pair.Key == but) continue;
                Need(File.Exists(At(pair.Key)) && File.ReadAllBytes(At(pair.Key)).SequenceEqual(pair.Value),what + ": " + pair.Key + " is not the shipped one");
            }
        }
        internal void Clean(string what) {
            Need(!Directory.Exists(Aside) && !Directory.Exists(Path.Combine(Install,FileRepair.IncomingName)) && !Directory.Exists(Downloads),what + ": something left behind");
        }
        internal string Phases { get { return String.Join(" ",Said.Select(s => s.Phase).Where((p,i) => i == 0 || p != Said[i - 1].Phase)); } }
        internal string Line { get { return String.Join(" | ",Log); } }
    }
    static int places;
    static Place Lay(string root,UpdateSource source,bool hashes,Published release) {
        string channel = IndicaUpdate.DefaultChannel(Product.Version);
        var files = Package(Product.Version);
        var p = new Place { Install = Directory.CreateDirectory(Path.Combine(root,"install-" + ++places)).FullName, Whole = UpdateFeedChecks.Listed(new Dictionary<string,byte[]>(files,StringComparer.Ordinal),hashes), Release = release, Channel = channel };
        foreach (var pair in p.Whole) {
            Directory.CreateDirectory(Path.GetDirectoryName(p.At(pair.Key)));
            File.WriteAllBytes(p.At(pair.Key),pair.Value);
            File.SetLastWriteTimeUtc(p.At(pair.Key),new DateTime(2026,1,2,3,4,5,DateTimeKind.Utc));
        }
        File.WriteAllText(p.At("settings.json"),"the player's"); Directory.CreateDirectory(p.At("saves")); File.WriteAllText(p.At("saves/slot.bin"),"progress");
        p.Store = new UpdateStore(Path.Combine(root,"updates-" + places),p.Install);
        p.Work = Again(p,source);
        return p;
    }
    static FileRepair Again(Place p,UpdateSource source) {
        p.Said.Clear(); p.Log.Clear();
        return p.Work = new FileRepair { Install = p.Install, Version = Product.Version, Channel = p.Channel, Store = p.Store, Source = source, Said = p.Said.Add, Log = p.Log.Add, Free = f => 1L << 40, Pause = 10 };
    }
    static bool Untouched(Place p,string name) { return File.GetLastWriteTimeUtc(p.At(name)) == new DateTime(2026,1,2,3,4,5,DateTimeKind.Utc); }
    static bool Same(IEnumerable<string> found,params string[] want) { return found.Select(x => x.Replace('\\','/')).OrderBy(x => x,StringComparer.Ordinal).SequenceEqual(want.OrderBy(x => x,StringComparer.Ordinal)); }

    static Server Serve(UpdateSource[] source,Func<Server,Request,Answer> route) {
        Server server = null; server = new Server(asked => route(server,asked));
        source[0] = UpdateSource.Parse(server.Prefix + "feed/" + IndicaUpdate.DefaultChannel(Product.Version) + "/latest.json",true);
        return server;
    }

    internal static void Run(string root) {
        using (new UpdateFeedChecks.Saved()) {
            int retries = Updater.LockedRetries;
            try { Updater.LockedRetries = 2; All(root); SwapChecks(root); }
            finally { Updater.LockedRetries = retries; }
        }
        Console.WriteLine("repairFiles: same-version files repaired only from the signed Indica feed payload (signature, size and SHA-256 checked), missing/extra/escaping entries refused, same transaction recovery, no upstream or mirror requests");
    }

    static void All(string root) {
        Lists();
        string version = Product.Version, channel = IndicaUpdate.DefaultChannel(version);
        var files = Package(version); files[ProductNames.Setup] = Text("setup");
        Published hashed = UpdateFeedChecks.Make(new Published { Version = version, Files = UpdateFeedChecks.Listed(files,true) });
        var fed = new UpdateSource[1];
        using (var server = Serve(fed,(srv,asked) => asked.Path == hashed.FeedPath(channel) ? Answer.Json(UpdateFeedChecks.FeedJson(srv,hashed,channel)) : asked.Path == hashed.PayloadPath ? Answer.Bytes(hashed.Zip) : null)) {
            var source = fed[0];
            var p = Lay(root,source,true,hashed);
            var r = p.Work.Run();
            Need(r.Phase == RepairPhase.Sound && !r.Broken && server.Seen.Count == 0,"a sound copy asks nothing: " + r.Phase + ", asked " + server.Seen.Count);
            r = Again(p,source).Check();
            Need(r.Phase == RepairPhase.Sound && server.Seen.Count == 0 && !r.CanRepair,"a sound copy checked: " + r.Phase);
            p.AsShipped(null,"a sound copy");

            Action<Place> harm = x => {
                File.Delete(x.At(Shader));
                var changed = File.ReadAllBytes(x.At(Guide)); changed[0] ^= 1; File.WriteAllBytes(x.At(Guide),changed);
                File.WriteAllBytes(x.At(Library),new byte[0]);
            };
            harm(p);
            r = Again(p,source).Check();
            Need(r.Phase == RepairPhase.Damaged && Same(r.Missing,Shader) && Same(r.Changed,Guide,Library) && r.Source == RepairSource.Found && r.CanRepair,"a check names what is broken: " + r.Phase + ", missing " + String.Join(",",r.Missing) + ", changed " + String.Join(",",r.Changed) + ", " + r.Source);
            Need(r.Bytes == hashed.Zip.Length && server.Seen.Count == 1 && server.Seen[0].Path == hashed.FeedPath(channel) &&
                server.Seen[0].Agent == "Indica/" + Product.Version && !server.Seen[0].Private,"one signed-feed check, Indica agent, no credentials: " + r.Bytes + ", asked " + server.Seen.Count);
            Need(!File.Exists(p.At(Shader)) && !Directory.Exists(p.Downloads),"a check downloads or replaces something");

            server.Forget();
            r = Again(p,source).Run();
            Need(r.Phase == RepairPhase.Done && Same(r.Replaced,Shader,Guide,Library) && r.Restart && !r.Broken && r.Percent == null,"three broken files: " + r.Phase + ", " + String.Join(",",r.Replaced) + "; " + p.Line);
            Need(p.Phases == "Checking Fetching Checking Replacing Done","the steps: " + p.Phases);
            Need(p.Said.Where(s => s.Phase == RepairPhase.Fetching).All(s => s.Percent >= 0 && s.Percent <= 1) && p.Said.Last(s => s.Phase == RepairPhase.Fetching).Percent == 1,"the percentage of the download");
            Need(r.Replaced.Last() == Library,"the launcher's own files come last");
            Need(server.Seen.Count == 2 && server.Seen[0].Path == hashed.FeedPath(channel) && server.Seen[1].Path == hashed.PayloadPath && server.Seen.All(s => !s.Private),"repair asks the signed feed and payload only");
            p.AsShipped(null,"three broken files"); p.Clean("three broken files");
            Need(new[]{ ProductNames.Launcher,ProductNames.Desktop,Engine.Replace('\\','/'),"runtime/pkg/__init__.py",UpdateManifest.FileList,"native/blob.bin" }.All(n => Untouched(p,n)),"a sound file rewritten");
            Need(File.ReadAllText(p.At("settings.json")) == "the player's" && File.ReadAllText(p.At("saves/slot.bin")) == "progress" && !File.Exists(p.At(ProductNames.Setup)),"the player's files, or a file this copy never had");

            // Same version feed without hashes in the installed list.
            var filesPlain = Package(version); filesPlain[ProductNames.Setup] = Text("setup");
            Published plain = UpdateFeedChecks.Make(new Published { Version = version, Files = UpdateFeedChecks.Listed(filesPlain,false) });
            using (var plainServer = Serve(fed,(srv,asked) => asked.Path == plain.FeedPath(channel) ? Answer.Json(UpdateFeedChecks.FeedJson(srv,plain,channel)) : asked.Path == plain.PayloadPath ? Answer.Bytes(plain.Zip) : null)) {
                var psource = fed[0];
                var pp = Lay(root,psource,false,plain); harm(pp);
                var pr = pp.Work.Check();
                Need(pr.Phase == RepairPhase.Damaged && Same(pr.Missing,Shader) && Same(pr.Changed,Library),"without hashes, missing and empty only: " + String.Join(",",pr.Missing.Concat(pr.Changed)));
                pr = Again(pp,psource).Run();
                Need(pr.Phase == RepairPhase.Done && Same(pr.Replaced,Shader,Guide,Library),"without hashes, compared with the signed payload: " + pr.Phase + " " + String.Join(",",pr.Replaced)); pp.AsShipped(null,"without hashes"); pp.Clean("without hashes");
            }

            // Wrong feed version (only latest available) -> repair absent, fail closed.
            harm(p);
            Published newerRelease = UpdateFeedChecks.Make(new Published { Version = UpdateFeedChecks.Newer(version), Files = UpdateFeedChecks.Listed(files,true) });
            using (var wrong = Serve(fed,(srv,asked) => asked.Path == hashed.FeedPath(channel) ? Answer.Json(UpdateFeedChecks.FeedJson(srv,newerRelease,channel)) : null)) {
                r = Again(p,fed[0]).Check();
                Need(r.Phase == RepairPhase.Damaged && r.Source == RepairSource.Absent && !r.CanRepair && r.Reason != null && r.Reason.Message == "repairAbsent","a feed for another version cannot repair this one: " + r.Source + " " + (r.Reason == null ? "" : r.Reason.Message));
                r = Again(p,fed[0]).Run();
                Need(r.Phase == RepairPhase.Failed && r.Reason.Message == "repairAbsent" && !File.Exists(p.At(Shader)),"run refuses a feed for another version: " + r.Phase);
            }
            // Invalid feed signature -> refused with updateUntrusted, nothing replaced.
            using (var badSig = Serve(fed,(srv,asked) => asked.Path == hashed.FeedPath(channel) ? Answer.Json(UpdateFeedChecks.FeedJson(srv,hashed,channel).Replace("\"notes\":\"","\"notes\":\"tampered ")) : asked.Path == hashed.PayloadPath ? Answer.Bytes(hashed.Zip) : null)) {
                r = Again(p,fed[0]).Check();
                Need(r.Phase == RepairPhase.Damaged && !r.CanRepair && r.Source == RepairSource.Absent && r.Reason != null && r.Reason.Message == "updateUntrusted","a tampered feed cannot repair: " + (r.Reason == null ? "" : r.Reason.Message));
            }
            // Payload 404, wrong bytes, 500, redirect, wrong size.
            using (var missing = Serve(fed,(srv,asked) => asked.Path == hashed.FeedPath(channel) ? Answer.Json(UpdateFeedChecks.FeedJson(srv,hashed,channel)) : null)) {
                r = Again(p,fed[0]).Run();
                Need(r.Phase == RepairPhase.Failed && r.Reason.Message == "repairAbsent" && !File.Exists(p.At(Shader)),"missing payload: " + r.Phase + " " + r.Reason.Message);
            }
            byte[] wrongBytes = (byte[])hashed.Zip.Clone(); wrongBytes[wrongBytes.Length - 1] ^= 1;
            using (var corrupt = Serve(fed,(srv,asked) => asked.Path == hashed.FeedPath(channel) ? Answer.Json(UpdateFeedChecks.FeedJson(srv,hashed,channel)) : asked.Path == hashed.PayloadPath ? Answer.Bytes(wrongBytes) : null)) {
                r = Again(p,fed[0]).Run();
                Need(r.Phase == RepairPhase.Failed && r.Reason.Message == "repairRefused" && !File.Exists(p.At(Shader)) && File.ReadAllBytes(p.At(Library)).Length == 0,"wrong payload SHA-256 refused: " + r.Phase + " " + r.Reason.Message);
            }
            using (var broken = Serve(fed,(srv,asked) => asked.Path == hashed.FeedPath(channel) ? Answer.Json(UpdateFeedChecks.FeedJson(srv,hashed,channel)) : asked.Path == hashed.PayloadPath ? new Answer { Status = 500, Body = new byte[0] } : null)) {
                r = Again(p,fed[0]).Run();
                Need(r.Phase == RepairPhase.Failed && r.Reason.Message == "repairUnreachable" && !File.Exists(p.At(Shader)),"payload server error: " + r.Phase + " " + r.Reason.Message);
            }
            using (var redirect = Serve(fed,(srv,asked) => asked.Path == hashed.FeedPath(channel) ? Answer.Json(UpdateFeedChecks.FeedJson(srv,hashed,channel)) : asked.Path == hashed.PayloadPath ? Answer.Moved("http://127.0.0.1:9/other.zip") : null)) {
                r = Again(p,fed[0]).Run();
                Need(r.Phase == RepairPhase.Failed && r.Reason.Message == "repairRefused" && !File.Exists(p.At(Shader)),"payload redirect to another origin refused: " + r.Phase + " " + r.Reason.Message);
            }
            using (var shortZip = Serve(fed,(srv,asked) => asked.Path == hashed.FeedPath(channel) ? Answer.Json(UpdateFeedChecks.FeedJson(srv,hashed,channel)) : asked.Path == hashed.PayloadPath ? Answer.Bytes(hashed.Zip.Take(hashed.Zip.Length - 100).ToArray()) : null)) {
                r = Again(p,fed[0]).Run();
                Need(r.Phase == RepairPhase.Failed && r.Reason.Message == "repairRefused","payload size mismatch refused: " + r.Phase + " " + r.Reason.Message);
            }
            // Payload manifest mismatch: extra file and escaping path.
            foreach (var variant in new Action[] {
                () => BadPayload(root,version,channel,m => m["extra.dll"] = Text("unlisted"),"extra file"),
                () => BadPayload(root,version,channel,m => m["../escape.dll"] = Text("escape"),"escaping path"),
                () => { var missing = UpdateFeedChecks.Listed(Package(version),true); missing.Remove(UpdateManifest.FileList); BadPayloadRaw(root,version,channel,missing,"missing manifest"); }
            }) variant();

            // Stop during payload fetch leaves nothing replaced.
            using (var stoppable = Serve(fed,(srv,asked) => asked.Path == hashed.FeedPath(channel) ? Answer.Json(UpdateFeedChecks.FeedJson(srv,hashed,channel)) : asked.Path == hashed.PayloadPath ? Answer.Bytes(hashed.Zip) : null)) {
                var stop = Again(p,fed[0]); stop.Stop = () => p.Said.Any(s => s.Phase == RepairPhase.Fetching);
                r = stop.Run();
                Need(r.Phase == RepairPhase.Damaged && Same(r.Missing,Shader) && r.Reason == null && !File.Exists(p.At(Shader)) && File.ReadAllBytes(p.At(Library)).Length == 0,"stopped during fetch changes nothing: " + r.Phase + " " + p.Line);
            }
            r = Again(p,source).Run();
            Need(r.Phase == RepairPhase.Done && Same(r.Replaced,Shader,Guide,Library),"after a stop, repair completes: " + r.Phase + " " + p.Line); p.AsShipped(null,"after stop"); p.Clean("after stop");

            // No source / silent source fail closed.
            var noSource = Lay(root,null,true,hashed); harm(noSource);
            r = noSource.Work.Run();
            Need(r.Phase == RepairPhase.Failed && r.Source == RepairSource.Unreachable && r.Reason.Message == "repairUnreachable" && !File.Exists(noSource.At(Shader)),"no source: " + r.Phase);
            var silent = Lay(root,UpdateSource.Parse("http://127.0.0.1:9/feed/rc/latest.json",true),true,hashed); harm(silent);
            r = silent.Work.Check();
            Need(r.Phase == RepairPhase.Damaged && r.Source == RepairSource.Unreachable && !r.CanRepair && r.Reason.Message == "repairUnreachable","a silent source checked: " + r.Phase + " " + r.Source);
            r = silent.Work.Run();
            Need(r.Phase == RepairPhase.Failed && r.Reason.Message == "repairUnreachable","a silent source: " + r.Phase); silent.Clean("silent source");

            // Unwritable and no room.
            harm(p);
            var closed = Again(p,source); closed.CanWrite = f => false;
            r = closed.Check();
            Need(r.Phase == RepairPhase.Damaged && !r.CanRepair && r.Reason.Message == "repairUnwritable","a folder that refuses: " + r.Reason.Message);
            var full = Again(p,source); full.Free = f => 3L << 20;
            r = full.Run();
            Need(r.Phase == RepairPhase.Failed && r.Reason.Message == "repairNoRoom" && (long)r.Reason.Args[1] >= 64 && (long)r.Reason.Args[2] == 3,"a full drive: " + r.Reason.Message + " " + p.Line);
        }
    }
    static void BadPayloadRaw(string root,string version,string channel,Dictionary<string,byte[]> files,string what) {
        var release = new Published { Version = version, Tag = "v" + version, Channel = channel, Notes = "notes", Files = files, Zip = UpdateFeedChecks.ZipOf(files) };
        var fed = new UpdateSource[1];
        using (var server = Serve(fed,(srv,asked) => asked.Path == release.FeedPath(channel) ? Answer.Json(UpdateFeedChecks.FeedJson(srv,release,channel)) : asked.Path == release.PayloadPath ? Answer.Bytes(release.Zip) : null)) {
            var p = Lay(root,fed[0],true,release); Lose(p);
            var r = p.Work.Run();
            Need(r.Phase == RepairPhase.Failed && r.Reason != null && r.Reason.Message == "repairRefused" && !File.Exists(p.At(Shader)),"bad payload refused (" + what + "): " + r.Phase + " " + (r.Reason == null ? "" : r.Reason.Message));
        }
    }
    static void BadPayload(string root,string version,string channel,Action<Dictionary<string,byte[]>> tweak,string what) {
        var files = Package(version); UpdateFeedChecks.Listed(files,true); tweak(files);
        var release = UpdateFeedChecks.Make(new Published { Version = version, Files = files });
        var fed = new UpdateSource[1];
        using (var server = Serve(fed,(srv,asked) => asked.Path == release.FeedPath(channel) ? Answer.Json(UpdateFeedChecks.FeedJson(srv,release,channel)) : asked.Path == release.PayloadPath ? Answer.Bytes(release.Zip) : null)) {
            var p = Lay(root,fed[0],true,release); Lose(p);
            var r = p.Work.Run();
            Need(r.Phase == RepairPhase.Failed && r.Reason != null && r.Reason.Message == "repairRefused" && !File.Exists(p.At(Shader)) && !Directory.Exists(Path.Combine(root,"escape.dll")) && !Directory.Exists(Path.Combine(root,"out.dll")),"bad payload refused (" + what + "): " + r.Phase + " " + (r.Reason == null ? "" : r.Reason.Message));
        }
    }
    static void Lose(Place p) { File.Delete(p.At(Shader)); }

    static void Cuts(Place p,UpdateSource source,Action<Place> harm,string when) {
        for (int cut = 0; ; cut++) {
            harm(p); File.WriteAllText(p.At(ProductNames.Launcher),"broken"); File.WriteAllBytes(p.At(Engine.Replace('\\','/')),Text("cut"));
            int step = 0; bool starter = true;
            FileSwap.Step = () => { starter &= File.Exists(p.At(ProductNames.Launcher)); if (step++ == cut) throw new Cut(); };
            try { Again(p,source).Run(); } catch (Cut) {} finally { FileSwap.Step = null; }
            Need(starter && p.Whole.Keys.All(n => n == Shader || File.Exists(p.At(n))),when + ", cut at step " + cut + ": a file is missing");
            Need(!Files.Tree(p.Install).Any(FileSwap.Unfinished),when + ", cut at step " + cut + ": a half-made copy is left");
            bool whole = step <= cut;
            Need(whole == (Again(p,source).Check().Phase == RepairPhase.Sound),when + ", cut at step " + cut + ": taken for repaired, or not");
            if (whole) { Need(cut > 5,when + ", no cut tried: " + cut); break; }
        }
        p.AsShipped(null,when); p.Clean(when);
    }

    static void SwapChecks(string root) {
        string version = Product.Version, channel = IndicaUpdate.DefaultChannel(version);
        var files = Package(version); files[ProductNames.Setup] = Text("setup");
        Published right = UpdateFeedChecks.Make(new Published { Version = version, Files = UpdateFeedChecks.Listed(files,true) });
        var fed = new UpdateSource[1];
        using (var server = Serve(fed,(srv,asked) => asked.Path == right.FeedPath(channel) ? Answer.Json(UpdateFeedChecks.FeedJson(srv,right,channel)) : asked.Path == right.PayloadPath ? Answer.Bytes(right.Zip) : null)) {
            var source = fed[0];
            var p = Lay(root,source,true,right); Lose(p);
            // A locked engine file: nothing replaced.
            File.WriteAllBytes(p.At(Engine.Replace('\\','/')),Text("cut"));
            using (new FileStream(p.At(Engine.Replace('\\','/')),FileMode.Open,FileAccess.Read,FileShare.Read)) {
                var held = p.Work.Run();
                Need(held.Phase == RepairPhase.Failed && held.Reason.Message == "repairLocked" && !File.Exists(p.At(Shader)) && File.ReadAllBytes(p.At(Library)).Length > 0,"a file held open: " + held.Phase + "; " + p.Line);
            }
            int asked = 0;
            var waits = Again(p,source); waits.Begin = () => ++asked > 3;
            var end = waits.Run();
            Need(end.Phase == RepairPhase.Done && asked == 4 && p.Phases.EndsWith("Checking Waiting Replacing Done",StringComparison.Ordinal),"waits for its turn: " + p.Phases);
            p.AsShipped(null,"waits for its turn"); p.Clean("waits for its turn");

            // Recovery of cut swaps (local FileSwap mechanics), with and without hard links.
            Action<Place> harm = q => Lose(q);
            Cuts(p,source,harm,"after the cuts");
            UpdateResumeChecks.Linkless(() => Cuts(p,source,harm,"after the cuts on a disk that makes no hard link"));
        }
    }

    static void Lists() {
        Func<string,PackageList> parse = PackageList.Parse;
        var both = parse("{\"format\":1,\"sha256\":{\"a/b.dll\":\"" + new string('a',64) + "\",\"other\":\"" + new string('b',64) + "\",\"c\":\"short\"},\"files\":[\"a/b.dll\",\"c\"]}");
        Need(both.Names.SequenceEqual(new[]{ "a/b.dll","c" }) && both.Sum("A/B.dll") == new string('a',64) && both.Sum("c") == null && both.Sum("other") == null,"a list with hashes");
        Need(parse("{\"format\":1,\"files\":[\"a\"]}").Sum("a") == null,"a list without hashes");
        foreach (string bad in new[]{ "","[]","{}","{\"files\":\"a\"}","{\"files\":[1]}","{\"files\":[\"../a\"]}","{\"files\":[\"C:/a\"]}","{\"files\":[\"a\",\"A\"]}","{\"files\":[\"" + ProductNames.Marker + "repair/a\"]}","{\"files\"" })
            Need(parse(bad) == null,"a list to refuse: " + bad);
    }
}

internal sealed partial class Shell {
    internal static void RepairShellChecks(string root) {
        ReadyChecks.EngineProbe = () => "The engine's folder is not complete.";
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("repairShell: " + what); };
        UiContext();
        bool still = Motion.Still; Motion.Still = true;
        try {
            using (new UpdateFeedChecks.Saved()) {
                Environment.SetEnvironmentVariable(UpdateFeed.Switch,null);
                string install = Directory.CreateDirectory(Path.Combine(root,"install")).FullName;
                var package = FileRepairChecks.Package(Product.Version);
                var whole = UpdateFeedChecks.Listed(package,true);
                string channel = IndicaUpdate.DefaultChannel(Product.Version);
                Action<bool> lay = sound => {
                    foreach (var pair in whole) {
                        string file = Path.Combine(install,UpdateManifest.Local(pair.Key));
                        Directory.CreateDirectory(Path.GetDirectoryName(file));
                        if (sound || pair.Key != FileRepairChecks.Library) File.WriteAllBytes(file,pair.Value); else File.Delete(file);
                    }
                    if (!sound) File.WriteAllText(Path.Combine(install,"docs","guide.md"),"changed");
                };
                bool absent = false;
                var release = UpdateFeedChecks.Make(new UpdateFeedChecks.Published { Version = Product.Version, Files = whole });
                var restarts = new List<ProcessStartInfo>();
                var opened = new List<string>();
                try {
                    RepairInstallProbe = install; EnginePidsProbe = () => new int[0]; RestartProbe = restarts.Add; OpenProbe = opened.Add;
                    UpdateFeedChecks.Server server = null;
                    using (server = new UpdateFeedChecks.Server(asked => absent ? null : asked.Path == release.FeedPath(channel) ?
                        UpdateFeedChecks.Answer.Json(UpdateFeedChecks.FeedJson(server,release,channel)) : asked.Path == release.PayloadPath ? UpdateFeedChecks.Answer.Bytes(release.Zip) : null)) {
                        Environment.SetEnvironmentVariable(UpdateSource.Variable,server.Prefix + "feed/" + channel + "/latest.json");
                        Updater.RootForTests = Path.Combine(root,"updates");
                        var shell = ShellIn(Directory.CreateDirectory(Path.Combine(root,"home")).FullName,new Preferences { onboarded = true, language = "en", updateChecks = false });
                        var told = new List<RepairState>(); shell.RepairChanged += told.Add;
                        Func<List<string>> toasts = () => LogicalTexts(shell.toastHost).ToList();
                        Action settle = () => { Pump(() => !shell.repairs.Busy && !shell.working && shell.repairToast == null,20000); need(!shell.repairs.Busy && !shell.working,"never ended: " + shell.repairs.Phase); };
                        Func<HardwareCheck> row = () => shell.ChecksOf(null).Single(c => c.Key == "engineFiles");

                        lay(true);
                        shell.CheckFiles(); settle();
                        need(shell.Repairs.Phase == RepairPhase.Sound && server.Seen.Count == 0 && shell.toastHost.Children.Count == 0,"a sound copy checked: " + shell.Repairs.Phase);
                        lay(false);
                        shell.CheckFiles(); settle();
                        need(shell.Repairs.CanRepair && row().Value == "Files missing: 1, changed: 1" && row().Fix == CheckFix.Repair,"broken files in the checks: " + row().Value);
                        shell.playing = true; shell.RepairFiles();
                        need(!shell.Repairs.Busy && toasts().Contains(shell.T("repairLater")),"during a game"); shell.playing = false; shell.toastHost.Children.Clear();
                        shell.RepairFiles(); settle();
                        need(shell.Repairs.Phase == RepairPhase.Done && shell.Repairs.Restart && File.ReadAllBytes(Path.Combine(install,"coroq_simd.dll")).SequenceEqual(whole["coroq_simd.dll"]),"the repair finished: " + shell.Repairs.Phase + " " + String.Join(",",shell.Repairs.Replaced));
                        need(toasts().Any(t => t.Contains("coroq_simd.dll") && t.Contains(shell.T("repairRestart"))),"the restart offered: " + String.Join(" | ",toasts()));
                        var restart = Logical(shell.toastHost).OfType<Button>().FirstOrDefault(b => NameOf(b) == shell.T("updateRestart"));
                        need(restart != null,"no restart offered");
                        restart.RaiseEvent(new System.Windows.RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
                        need(restarts.Count == 1 && restarts[0].FileName == Path.Combine(install,ProductNames.Desktop),"restart target: " + (restarts.Count == 0 ? "none" : restarts[0].FileName));
                        string[] askedRepair = server.Seen.Select(s => s.Path).ToArray();
                        need(askedRepair.Length >= 2 && askedRepair.Last() == release.PayloadPath && askedRepair.Take(askedRepair.Length - 1).All(p => p == release.FeedPath(channel)),"repair asked only the signed feed and payload: " + String.Join(" | ",askedRepair));

                        shell.repairs = new RepairState(); shell.toastHost.Children.Clear(); lay(false); absent = true;
                        shell.RepairFiles(); settle();
                        need(shell.Repairs.Phase == RepairPhase.Failed && shell.Repairs.Reason != null && shell.Repairs.Reason.Message == "repairAbsent","a missing feed reports repairAbsent: " + shell.Repairs.Phase + " " + (shell.Repairs.Reason == null ? "" : shell.Repairs.Reason.Message));
                        string portable = "The update server does not offer this version. Download Indica from the release page and extract it again over its folder. Your games, saves and settings stay.",
                            installed = "The update server does not offer this version. Download Indica Setup from the release page and run it again. Your games, saves and settings stay.",
                            broken = "Files missing: 1, changed: 1\n", names = "coroq_simd.dll\ndocs\\guide.md";
                        Func<string,Button> offered = text => Logical(shell.toastHost).OfType<Button>().LastOrDefault(b => NameOf(b) == text);
                        Action<Button> press = b => b.RaiseEvent(new System.Windows.RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
                        Func<string,bool> said = why => toasts().Any(t => t.Contains("Files missing: 1, changed: 1") && t.Contains(why) && t.Contains("coroq_simd.dll") && t.Contains("docs\\guide.md"));
                        need(said(portable) && offered("Open the release page") != null,"the way out of a missing feed: " + String.Join(" | ",toasts()));
                        press(offered("Open the release page"));
                        need(opened.SequenceEqual(new[]{ IndicaUpdate.ReleasesUrl }),"the release page: " + String.Join(" ",opened));
                        File.WriteAllText(Path.Combine(install,ProductNames.Setup),"setup");
                        shell.toastHost.Children.Clear(); shell.RepairFiles(); settle();
                        need(shell.Repairs.Reason.Message == "repairAbsent" && said(portable),"a portable copy that holds Setup: " + String.Join(" | ",toasts()));
                        WindowsEntryChecks.Uninstaller(install,"unins000",WindowsEntry.Own,ProductNames.Product);
                        shell.toastHost.Children.Clear(); shell.RepairFiles(); settle();
                        need(said(installed),"an installed copy: " + String.Join(" | ",toasts()));
                        Environment.SetEnvironmentVariable(UpdateSource.Variable,"http://127.0.0.1:9/feed/" + channel + "/latest.json");
                        shell.toastHost.Children.Clear(); shell.RepairFiles(); settle();
                        need(toasts().Any(t => t.Contains("Files missing: 1, changed: 1") && (t.Contains(shell.T("repairUnreachable")) || t.Contains(shell.T("repairInstallerElse")))),"no answer: " + String.Join(" | ",toasts()));
                        shell.Close();
                    }
                } finally { ReadyChecks.EngineProbe = null; RepairInstallProbe = null; EnginePidsProbe = null; RestartProbe = null; OpenProbe = null; }
            }
        } finally { Motion.Still = still; }
        Console.WriteLine("repairShell: checks and repair use the signed Indica feed payload; broken, absent and unreachable states say what to do in every language");
    }
}
}
