// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using System.Windows.Controls;
using Published = Coroq.UpdateFeedChecks.Published;
using Answer = Coroq.UpdateFeedChecks.Answer;

namespace Coroq {
internal static class FileRepairChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("repairFiles: " + what); }
    sealed class Cut : Exception {}
    static byte[] Text(string s) { return Encoding.UTF8.GetBytes(s); }
    const string Engine = "native/coroq-engine.exe", Shader = "native/shader-replace/a.txt", Guide = "docs/guide.md", Library = "coroq_simd.dll", Setup = "CoroqSetup.exe";

    internal static Dictionary<string,byte[]> Package(string version) {
        return new Dictionary<string,byte[]>(StringComparer.Ordinal) {
            {"Coroq.exe",Text("starter " + version)}, {"coroq-desktop.exe",Text("desktop " + version + new string('d',70000))}, {Library,Text("library " + version)},
            {Engine,Text("engine " + version + new string('e',90000))}, {Shader,Text("shader")}, {"runtime/pkg/__init__.py",new byte[0]}, {Guide,Text("guide of " + version)} };
    }
    sealed class Place {
        internal string Install;
        internal UpdateStore Store;
        internal Dictionary<string,byte[]> Whole;
        internal readonly List<RepairState> Said = new List<RepairState>();
        internal readonly List<string> Log = new List<string>();
        internal readonly Dictionary<string,DateTime> Written = new Dictionary<string,DateTime>();
        internal Published Release;
        internal FileRepair Work;

        internal string At(string name) { return Path.Combine(Install,UpdateManifest.Local(name)); }
        internal string Downloads { get { return Path.Combine(Store.Root,FileRepair.FolderName); } }
        internal string Aside { get { return Path.Combine(Install,FileRepair.AsideName); } }
        internal string Zip { get { return Path.Combine(Downloads,Release.PackageName); } }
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
        var p = new Place { Install = Directory.CreateDirectory(Path.Combine(root,"install-" + ++places)).FullName, Whole = UpdateFeedChecks.Listed(Package(Product.Version),hashes), Release = release };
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
        return p.Work = new FileRepair { Install = p.Install, Version = Product.Version, Store = p.Store, Source = source, Said = p.Said.Add, Log = p.Log.Add, Free = f => 1L << 40, Pause = 10 };
    }
    static bool Untouched(Place p,string name) { return File.GetLastWriteTimeUtc(p.At(name)) == new DateTime(2026,1,2,3,4,5,DateTimeKind.Utc); }
    static bool Same(IEnumerable<string> found,params string[] want) { return found.Select(x => x.Replace('\\','/')).OrderBy(x => x,StringComparer.Ordinal).SequenceEqual(want.OrderBy(x => x,StringComparer.Ordinal)); }

    internal static void Run(string root) {
        using (new UpdateFeedChecks.Saved()) {
            int retries = Updater.LockedRetries;
            try { Updater.LockedRetries = 2; All(root); }
            finally { Updater.LockedRetries = retries; }
        }
        Console.WriteLine("repairFiles: missing, changed and empty files replaced from the archive of the same version, checked by SHA-256, with or without hashes in the list; nothing else touched; "
            + "the archive taken from the copy of the releases, then from the downloads branch or, when it is not there, from the release's page, never a small one; an update takes the small one again once the files are repaired; a source that is absent, silent or wrong, a full drive, a folder that refuses, a file held open and a cut each end with the installed files as they were or put back");
    }
    static void All(string root) {
        Lists();
        string version = Product.Version;
        Func<bool,Published> make = hashes => {
            var files = Package(version); files[Setup] = Text("setup");
            return UpdateFeedChecks.Make(new Published { Version = version, Files = UpdateFeedChecks.Listed(files,hashes) });
        };
        Published hashed = make(true), plain = make(false), served = hashed;
        Func<Published,string,Answer> own = null;
        using (var server = new UpdateFeedChecks.Server(asked => UpdateFeedChecks.Serve(asked,new[]{ served },own))) {
            var source = UpdateSource.Parse(server.Prefix + "InternalEXE/coroq",true);

            var p = Lay(root,source,true,served);
            var r = p.Work.Run();
            Need(r.Phase == RepairPhase.Sound && !r.Broken && server.Seen.Count == 0,"a sound copy with hashes: " + r.Phase + ", asked " + server.Seen.Count);
            r = Again(p,source).Check();
            Need(r.Phase == RepairPhase.Sound && server.Seen.Count == 0 && !r.CanRepair,"a sound copy checked: " + r.Phase);
            p.AsShipped(null,"a sound copy"); p.Clean("a sound copy");

            Action<Place> harm = x => {
                File.Delete(x.At(Shader));
                var changed = File.ReadAllBytes(x.At(Guide)); changed[0] ^= 1; File.WriteAllBytes(x.At(Guide),changed);
                File.WriteAllBytes(x.At(Library),new byte[0]);
            };
            harm(p);
            r = Again(p,source).Check();
            Need(r.Phase == RepairPhase.Damaged && Same(r.Missing,Shader) && Same(r.Changed,Guide,Library) && r.Source == RepairSource.Found && r.CanRepair,
                "a check names what is broken: " + r.Phase + ", missing " + String.Join(",",r.Missing) + ", changed " + String.Join(",",r.Changed) + ", " + r.Source);
            Need(r.Bytes == served.Zip.Length && server.Seen.Count == 2 && server.Seen[0].Path.EndsWith(UpdateFeed.SumsName,StringComparison.Ordinal) && server.Seen[1].Range == "bytes=0-","the size of the archive: " + r.Bytes);
            Need(!File.Exists(p.At(Shader)) && !Directory.Exists(p.Downloads),"a check downloads or replaces something");
            own = (x,path) => path.EndsWith(".zip",StringComparison.Ordinal) ? Answer.Missing() : null;
            r = Again(p,source).Check();
            Need(r.Phase == RepairPhase.Damaged && r.Source == RepairSource.Absent && !r.CanRepair && r.Reason.Message == "repairAbsent" && r.Bytes == 0,"a check when the archive is not there: " + r.Source);
            own = null;
            server.Forget();
            r = Again(p,source).Run();
            Need(r.Phase == RepairPhase.Done && Same(r.Replaced,Shader,Guide,Library) && r.Restart && !r.Broken && r.Percent == null,"three broken files: " + r.Phase + ", " + String.Join(",",r.Replaced) + "; " + p.Line);
            Need(p.Phases == "Checking Fetching Checking Replacing Done","the steps: " + p.Phases);
            Need(p.Said.Where(s => s.Phase == RepairPhase.Fetching).All(s => s.Percent >= 0 && s.Percent <= 1) && p.Said.Last(s => s.Phase == RepairPhase.Fetching).Percent == 1,"the percentage of the download");
            Need(r.Replaced.Last() == Library,"the launcher's own files come last");
            p.AsShipped(null,"three broken files"); p.Clean("three broken files");
            Need(new[]{ "Coroq.exe","coroq-desktop.exe",Engine,"runtime/pkg/__init__.py",UpdateManifest.FileList }.All(n => Untouched(p,n)),"a sound file rewritten");
            Need(File.ReadAllText(p.At("settings.json")) == "the player's" && File.ReadAllText(p.At("saves/slot.bin")) == "progress" && !File.Exists(p.At(Setup)),"the player's files, or a file this copy never had");
            Need(server.Seen.All(s => !s.Private),"credentials sent");

            File.Delete(p.At(Shader));
            string page = "/InternalEXE/coroq/releases/download/" + served.Tag + "/" + served.PackageName;
            own = (x,path) => path == x.Folder + x.PackageName ? Answer.Missing() : path == page ? Answer.Bytes(x.Zip) : null;
            r = Again(p,source).Check();
            Need(r.CanRepair && r.Bytes == served.Zip.Length,"the size of an archive kept on the release's page: " + r.Source + " " + r.Bytes);
            r = Again(p,source).Run();
            Need(r.Phase == RepairPhase.Done && Same(r.Replaced,Shader),"an archive kept on the release's page: " + r.Phase + "; " + p.Line); p.AsShipped(null,"the release's page"); p.Clean("the release's page");
            own = null;

            File.Delete(p.At(Engine));
            r = Again(p,source).Run();
            Need(r.Phase == RepairPhase.Done && !r.Restart,"an engine file alone asks for a restart of the launcher"); p.AsShipped(null,"the engine alone");

            served = plain;
            p = Lay(root,source,false,served); harm(p);
            r = p.Work.Check();
            Need(r.Phase == RepairPhase.Damaged && Same(r.Missing,Shader) && Same(r.Changed,Library),"without hashes, the missing and the empty: " + String.Join(",",r.Missing.Concat(r.Changed)));
            r = Again(p,source).Run();
            Need(r.Phase == RepairPhase.Done && Same(r.Replaced,Shader,Guide,Library),"without hashes, compared with the archive: " + r.Phase + " " + String.Join(",",r.Replaced)); p.AsShipped(null,"without hashes"); p.Clean("without hashes");
            server.Forget();
            r = Again(p,source).Run();
            Need(r.Phase == RepairPhase.Sound && server.Seen.Count == 2,"without hashes, a sound copy: " + r.Phase); p.Clean("without hashes, sound");

            served = hashed;
            p = Lay(root,source,true,served);
            string text = Encoding.UTF8.GetString(p.Whole[UpdateManifest.FileList]);
            File.Delete(p.At(UpdateManifest.FileList));
            Need(Again(p,source).Run().Reason.Message == "repairUnlisted" && server.Seen.Count == 2,"no list: something compared or asked");
            File.WriteAllText(p.At(UpdateManifest.FileList),"{broken");
            Need(Again(p,source).Check().Reason.Message == "repairUnlisted","an unreadable list");
            Action<Place,Dictionary<string,byte[]>> record = (x,files) => Files.WriteAtomic(KeptVersion.InstalledPath(x.Store),Files.Json.Serialize(new UpdateManifest { format = 1, product = ProductNames.Id,
                channel = "stable", version = version, files = files.Select(f => new UpdateFile { path = f.Key, size = f.Value.Length, sha256 = UpdateFeedChecks.Sha(f.Value) }).ToList() }));
            record(p,hashed.Files);
            r = Again(p,source).Run();
            Need(r.Phase == RepairPhase.Done && Same(r.Replaced,UpdateManifest.FileList,Setup) && PackageList.In(p.Install) != null,"the list restored from what the update recorded: " + r.Phase + " " + String.Join(",",r.Replaced) + "; " + p.Line);
            Need(Again(p,source).Check().Phase == RepairPhase.Sound,"sound after the list came back");

            p = Lay(root,source,false,served);
            record(p,p.Whole); harm(p);
            r = p.Work.Check();
            Need(Same(r.Missing,Shader) && Same(r.Changed,Guide,Library),"the hashes an update recorded: " + String.Join(",",r.Missing.Concat(r.Changed)));

            Refusals(root,server,source,hashed,x => served = x,x => own = x,harm);
            Swaps(root,source,hashed,harm);
        }
        Smalls(root,hashed);
        Copies(root,hashed);
        var gone = Lay(root,null,true,hashed); Lose(gone);
        var end = gone.Work.Run();
        Need(end.Phase == RepairPhase.Failed && end.Source == RepairSource.Unreachable && end.Reason.Message == "repairUnreachable" && !File.Exists(gone.At(Shader)),"no source: " + end.Phase);
        var closed = Lay(root,UpdateSource.Parse("http://127.0.0.1:9/InternalEXE/coroq",true),true,hashed); Lose(closed);
        end = closed.Work.Check();
        Need(end.Phase == RepairPhase.Damaged && end.Source == RepairSource.Unreachable && !end.CanRepair && end.Reason.Message == "repairUnreachable","a silent source, checked: " + end.Phase + " " + end.Source);
        end = Again(closed,UpdateSource.Parse("http://127.0.0.1:9/InternalEXE/coroq",true)).Run();
        Need(end.Phase == RepairPhase.Failed && end.Reason.Message == "repairUnreachable","a silent source: " + end.Phase); closed.Clean("a silent source");
    }
    static void Lose(Place p) { File.Delete(p.At(Shader)); }
    static void Smalls(string root,Published right) {
        string version = Product.Version, newer = UpdateFeedChecks.Newer(version);
        var mine = UpdateFeedChecks.Small(UpdateFeedChecks.Make(new Published { Version = version, Files = right.Files }),"0.0.1",UpdateFeedChecks.Listed(Package("0.0.1"),true));
        var next = UpdateFeedChecks.Small(UpdateFeedChecks.Make(new Published { Version = newer, Files = UpdateFeedChecks.Listed(Package(newer),true) }),version,UpdateFeedChecks.Listed(Package(version),true));
        UpdateFeedChecks.Server server = null;
        using (server = new UpdateFeedChecks.Server(asked => asked.Path.EndsWith("/releases/latest",StringComparison.Ordinal) ? Answer.Json(UpdateFeedChecks.ReleaseJson(server,next)) : UpdateFeedChecks.Serve(asked,new[]{ mine,next }))) {
            var source = UpdateSource.Parse(server.Prefix + "InternalEXE/coroq",true);
            var p = Lay(root,source,true,mine); Lose(p);
            Func<string> asks = () => String.Join(" ",server.Seen.Select(s => s.Path.Substring(s.Path.LastIndexOf('/') + 1)));
            Func<FeedResult> update = () => { server.Forget(); return UpdateFeed.Check(new UpdateFeed.Options { Source = source, Store = p.Store, Current = version, Channel = "stable", Manual = true }); };
            var r = update();
            Need(r.Outcome == UpdateFeed.Staged && r.Whole != null && asks() == "latest " + UpdateFeed.SumsName + " " + UpdateManifest.FileList + " " + next.PackageName,"an update over a broken file that the small archive leaves out: " + asks() + "; " + r.Line);
            server.Forget();
            var end = p.Work.Run();
            Need(end.Phase == RepairPhase.Done && Same(end.Replaced,Shader) && asks() == UpdateFeed.SumsName + " " + mine.PackageName,"a release with small archives: " + end.Phase + ", " + asks() + "; " + p.Line);
            p.AsShipped(null,"a release with small archives"); p.Clean("a release with small archives");
            Files.RemoveTree(p.Store.Root);
            r = update();
            Need(r.Outcome == UpdateFeed.Staged && r.Whole == null && asks() == "latest " + UpdateFeed.SumsName + " " + UpdateManifest.FileList + " " + UpdateFeed.SmallName(newer,version),"an update once the file is repaired: " + asks() + "; " + r.Line);
        }
    }

    static void Copies(string root,Published right) {
        Func<UpdateFeedChecks.Request,Answer> give = null;
        var other = right.Zip.ToArray(); other[other.Length / 2] ^= 1;
        bool files = false;
        using (var copy = new UpdateFeedChecks.Server(asked => give(asked)))
        using (var forge = new UpdateFeedChecks.Server(asked => files && asked.Path == "/InternalEXE/coroq/releases/download/" + right.Tag + "/" + ProductNames.Portable ? Answer.Bytes(right.Zip) : UpdateFeedChecks.Serve(asked,new[]{ right }))) {
            var source = UpdateSource.Parse(forge.Prefix + "InternalEXE/coroq",true);
            source.Mirror = UpdateSource.Parse(copy.Prefix + "copy/coroq",true);
            string page = "/copy/coroq/releases/download/" + right.Tag + "/" + right.PackageName;
            Func<UpdateFeedChecks.Server,string> asks = server => { string all = String.Join(" ",server.Seen.Select(s => s.Path.Substring(s.Path.LastIndexOf('/') + 1))); server.Forget(); return all; };
            Action<string,string,string,bool> repairs = (what,ofCopy,ofForge,said) => {
                var p = Lay(root,source,true,right); Lose(p);
                var r = p.Work.Run();
                string copied = asks(copy), forged = asks(forge);
                Need(r.Phase == RepairPhase.Done && Same(r.Replaced,Shader) && copied == ofCopy && forged == ofForge && p.Line.Contains(" left aside") == said,what + ": " + r.Phase + ", the copy asked " + copied + ", the forge " + forged + "; " + p.Line);
                p.AsShipped(null,what); p.Clean(what);
            };
            give = asked => asked.Path == page ? Answer.Bytes(right.Zip) : null;
            var place = Lay(root,source,true,right); Lose(place);
            var state = place.Work.Check();
            Need(state.CanRepair && state.Bytes == right.Zip.Length && asks(copy) == right.PackageName && asks(forge) == UpdateFeed.SumsName,"the size of the archive on the copy: " + state.Source + " " + state.Bytes);
            repairs("an archive from the copy",right.PackageName,UpdateFeed.SumsName,false);
            give = asked => Answer.Missing();
            state = Again(place,source).Check();
            Need(state.CanRepair && state.Bytes == right.Zip.Length && asks(copy) == right.PackageName && asks(forge) == UpdateFeed.SumsName + " " + right.PackageName,"the size of an archive the copy does not have: " + state.Source + " " + state.Bytes);
            repairs("an archive the copy does not have",right.PackageName,UpdateFeed.SumsName + " " + right.PackageName,true);
            give = asked => Answer.Bytes(other);
            repairs("a copy with another file",right.PackageName,UpdateFeed.SumsName + " " + right.PackageName,true);
            source.Attachments = true;
            repairs("an archive the page of the release does not have either",right.PackageName,UpdateFeed.SumsName + " " + ProductNames.Portable + " " + ProductNames.Portable + " " + right.PackageName,true);
            files = true;
            repairs("an archive from the page of the release","",UpdateFeed.SumsName + " " + ProductNames.Portable,false);
        }
    }

    static void Lists() {
        Func<string,PackageList> parse = PackageList.Parse;
        var both = parse("{\"format\":1,\"sha256\":{\"a/b.dll\":\"" + new string('a',64) + "\",\"other\":\"" + new string('b',64) + "\",\"c\":\"short\"},\"files\":[\"a/b.dll\",\"c\"]}");
        Need(both.Names.SequenceEqual(new[]{ "a/b.dll","c" }) && both.Sum("A/B.dll") == new string('a',64) && both.Sum("c") == null && both.Sum("other") == null,"a list with hashes");
        Need(parse("{\"format\":1,\"files\":[\"a\"]}").Sum("a") == null,"a list without hashes");
        foreach (string bad in new[]{ "","[]","{}","{\"files\":\"a\"}","{\"files\":[1]}","{\"files\":[\"../a\"]}","{\"files\":[\"C:/a\"]}","{\"files\":[\"a\",\"A\"]}","{\"files\":[\".coroq-repair/a\"]}","{\"files\"" })
            Need(parse(bad) == null,"a list to refuse: " + bad);
    }

    static void Refusals(string root,UpdateFeedChecks.Server server,UpdateSource source,Published right,Action<Published> serve,Action<Func<Published,string,Answer>> own,Action<Place> harm) {
        Action<string,string,string,Place> refused = (what,key,left,p) => {
            var r = Again(p,source).Run();
            Need(r.Phase == RepairPhase.Failed && r.Reason != null && r.Reason.Message == key && r.Replaced.Count == 0,what + ": " + r.Phase + " " + (r.Reason == null ? "" : r.Reason.Message) + "; " + p.Line);
            Need(!File.Exists(p.At(Shader)) && File.ReadAllBytes(p.At(Library)).Length == 0 && Untouched(p,Engine) && !Directory.Exists(p.Aside) && !Directory.Exists(Path.Combine(p.Install,FileRepair.IncomingName)),what + ": something was replaced");
            Need(File.Exists(p.Zip) == (left == "zip"),what + ": the archive kept or lost");
        };
        var place = Lay(root,source,true,right); harm(place);

        serve(UpdateFeedChecks.Make(new Published { Version = right.Version, Files = right.Files, Sums = new string('0',64) + "  " + right.PackageName + "\n" }));
        refused("a wrong checksum","repairRefused",null,place);
        serve(UpdateFeedChecks.Make(new Published { Version = right.Version, Files = right.Files, Sums = new string('0',64) + "  CoroqSetup-" + right.Version + ".exe\n" }));
        refused("no line for the package","repairAbsent",null,place);
        serve(right);
        own((r,path) => path.EndsWith(UpdateFeed.SumsName,StringComparison.Ordinal) ? Answer.Missing() : null);
        refused("a version that is not there","repairAbsent",null,place);
        own((r,path) => path.EndsWith(".zip",StringComparison.Ordinal) ? Answer.Missing() : null);
        refused("an archive that is not there","repairAbsent",null,place);
        own((r,path) => new Answer { Status = 503, Body = new byte[0] });
        refused("a server in trouble","repairUnreachable",null,place);
        own((r,path) => path.EndsWith(".zip",StringComparison.Ordinal) ? Answer.Moved("http://localhost:1/other.zip") : null);
        refused("an archive sent elsewhere","repairRefused",null,place);
        own(null);

        Func<Dictionary<string,byte[]>,Published> odd = files => UpdateFeedChecks.Make(new Published { Version = right.Version, Files = files });
        var more = UpdateFeedChecks.Listed(Package(right.Version),true); more["extra.dll"] = Text("not listed");
        serve(odd(more)); refused("an archive with a file its list does not name","repairRefused","zip",place);
        var climbs = UpdateFeedChecks.Listed(Package(right.Version),true); climbs["../out.dll"] = Text("out");
        serve(odd(climbs)); refused("a path that climbs","repairRefused","zip",place);
        Need(!File.Exists(Path.Combine(root,"out.dll")),"a path that climbs: written");
        var lies = UpdateFeedChecks.Listed(Package(right.Version),true); lies[Shader] = Text("another");
        serve(odd(lies)); refused("a file that is not the one its list gives","repairRefused","zip",place);
        serve(UpdateFeedChecks.Make(new Published { Version = right.Version, Files = Package(right.Version) }));
        refused("an archive without a list","repairRefused","zip",place);
        serve(right);

        server.Forget();
        var closed = Again(place,source); closed.CanWrite = f => false;
        var end = closed.Check();
        Need(end.Phase == RepairPhase.Damaged && !end.CanRepair && end.Source == RepairSource.Unknown && end.Reason.Message == "repairUnwritable" && Same(end.Missing,Shader),"a folder that refuses, checked: " + place.Line);
        closed = Again(place,source); closed.CanWrite = f => false;
        end = closed.Run();
        Need(end.Phase == RepairPhase.Failed && end.Reason.Message == "repairUnwritable" && server.Seen.Count == 0 && !File.Exists(place.At(Shader)),"a folder that refuses: " + place.Line);

        var full = Again(place,source); full.Free = f => 3L << 20;
        end = full.Run();
        Need(end.Reason.Message == "repairNoRoom" && (long)end.Reason.Args[1] >= 64 && (long)end.Reason.Args[2] == 3 && ((string)end.Reason.Args[0]).EndsWith(":",StringComparison.Ordinal),"a full drive: " + place.Line);
        full = Again(place,source); full.Free = f => f.StartsWith(place.Install,StringComparison.OrdinalIgnoreCase) ? 0 : 1L << 40;
        Need(full.Run().Reason.Message == "repairNoRoom" && !File.Exists(place.At(Shader)),"a full drive for the installed files");

        var few = new Published { Version = right.Version, Files = Package(right.Version) }; few.Files.Remove(Shader); UpdateFeedChecks.Listed(few.Files,true);
        serve(UpdateFeedChecks.Make(few));
        end = Again(place,source).Run();
        Need(end.Phase == RepairPhase.Failed && end.Reason.Message == "repairFailed" && Same(new[]{ (string)end.Reason.Args[0] },Shader) && Same(end.Replaced,Guide,Library),"a file the archive does not have: " + place.Line);
        serve(right);

        var stop = Again(place,source); stop.Stop = () => place.Said.Any(s => s.Phase == RepairPhase.Fetching);
        end = stop.Run();
        Need(end.Phase == RepairPhase.Damaged && Same(end.Missing,Shader) && end.Reason == null && !File.Exists(place.At(Shader)),"stopped by the player: " + end.Phase);
        File.WriteAllBytes(place.Zip + ".part",right.Zip.Take(1000).ToArray());
        server.Forget();
        end = Again(place,source).Run();
        Need(end.Phase == RepairPhase.Done && server.Seen.Last().Range == "bytes=1000-","taken up where it was cut: " + end.Phase + ", " + server.Seen.Last().Range); place.AsShipped(null,"taken up again"); place.Clean("taken up again");
        harm(place); Directory.CreateDirectory(place.Downloads);
        File.WriteAllBytes(place.Zip + ".part",new byte[1000]);
        server.Forget();
        end = Again(place,source).Run();
        Need(end.Phase == RepairPhase.Done && server.Seen.Count == 3 && server.Seen.Last().Range == null,"a bad beginning is downloaded again from zero: " + end.Phase + ", " + server.Seen.Count); place.AsShipped(null,"a bad beginning");
    }

    static void Cuts(Place p,UpdateSource source,Action<Place> harm,string when) {
        for (int cut = 0; ; cut++) {
            harm(p); File.WriteAllText(p.At("Coroq.exe"),"broken"); File.WriteAllBytes(p.At(Engine),Text("cut"));
            int step = 0; bool starter = true;
            FileSwap.Step = () => { starter &= File.Exists(p.At("Coroq.exe")); if (step++ == cut) throw new Cut(); };
            try { Again(p,source).Run(); } catch (Cut) {} finally { FileSwap.Step = null; }
            Need(starter && p.Whole.Keys.All(n => n == Shader || File.Exists(p.At(n))),when + ", cut at step " + cut + ": a file is missing");
            Need(!Files.Tree(p.Install).Any(FileSwap.Unfinished),when + ", cut at step " + cut + ": a half-made copy is left");
            bool whole = step <= cut;
            Need(whole == (Again(p,source).Check().Phase == RepairPhase.Sound),when + ", cut at step " + cut + ": taken for repaired, or not");
            if (whole) { Need(cut > 5,when + ", no cut tried: " + cut); break; }
        }
        p.AsShipped(null,when); p.Clean(when);
    }
    static void Swaps(string root,UpdateSource source,Published right,Action<Place> harm) {
        var p = Lay(root,source,true,right); harm(p); File.WriteAllBytes(p.At(Engine),Text("cut"));
        using (new FileStream(p.At(Engine),FileMode.Open,FileAccess.Read,FileShare.Read)) {
            var held = p.Work.Run();
            Need(held.Phase == RepairPhase.Failed && held.Reason.Message == "repairLocked" && Same(new[]{ (string)held.Reason.Args[0] },Engine),"a file held open: " + held.Phase + "; " + p.Line);
            Need(File.ReadAllText(p.At(Engine)) == "cut" && File.ReadAllBytes(p.At(Library)).Length == 0 && !Directory.Exists(p.Aside),"a file held open: lost, or the launcher's files replaced before it");
            Need(held.Broken,"a file held open: taken for repaired");
        }
        int asked = 0;
        var waits = Again(p,source); waits.Begin = () => ++asked > 3;
        var end = waits.Run();
        Need(end.Phase == RepairPhase.Done && asked == 4 && p.Phases.EndsWith("Checking Waiting Replacing Done",StringComparison.Ordinal),"waits for its turn: " + p.Phases); p.AsShipped(null,"waits for its turn"); p.Clean("waits for its turn");
        harm(p);
        var tired = Again(p,source); tired.Begin = () => false; tired.Stop = () => p.Said.Any(s => s.Phase == RepairPhase.Waiting);
        end = tired.Run();
        Need(end.Phase == RepairPhase.Damaged && !File.Exists(p.At(Shader)) && File.Exists(p.Zip),"stopped while it waits: " + end.Phase);
        Need(Again(p,source).Run().Phase == RepairPhase.Done,"after a stop while waiting"); p.Clean("after a stop while waiting");

        Cuts(p,source,harm,"after the cuts");
        UpdateResumeChecks.Linkless(() => Cuts(p,source,harm,"after the cuts on a disk that makes no hard link"));

        string desktop = p.At("coroq-desktop.exe"), ping = Path.Combine(Environment.SystemDirectory,"ping.exe");
        File.Copy(ping,desktop,true);
        using (var running = Process.Start(new ProcessStartInfo(desktop,"-n 60 127.0.0.1") { UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true })) {
            try {
                end = Again(p,source).Run();
                Need(end.Phase == RepairPhase.Done && end.Restart && Same(end.Replaced,"coroq-desktop.exe") && !running.HasExited,"a program at work: " + end.Phase + "; " + p.Line);
                p.AsShipped(null,"a program at work");
                Need(File.Exists(Path.Combine(p.Aside,"coroq-desktop.exe")),"a program at work: its old file");
            } finally { if (!running.HasExited) running.Kill(); running.WaitForExit(10000); }
        }
        for (int i = 0; i < 20 && Directory.Exists(p.Aside); i++) { if (i > 0) Thread.Sleep(100); FileRepair.Recover(p.Install); }
        p.AsShipped(null,"after the program ended"); p.Clean("after the program ended");

        string old = Path.Combine(p.Aside,UpdateManifest.Local(Engine)), kept = Path.Combine(p.Aside,UpdateManifest.Local(Guide)), fresh = Path.Combine(p.Install,FileRepair.IncomingName,"x.dll");
        foreach (string file in new[]{ old,kept,fresh }) Directory.CreateDirectory(Path.GetDirectoryName(file));
        File.Move(p.At(Engine),old); File.WriteAllText(kept,"an old one"); File.WriteAllText(fresh,"half");
        Need(FileRepair.Recover(p.Install) == 1,"a cut between two moves"); p.AsShipped(null,"a cut between two moves"); p.Clean("a cut between two moves");
        Need(FileRepair.Recover(p.Install) == 0,"nothing to put back");
        Need(FileRepair.Recover(Path.Combine(root,"nowhere")) == 0,"no folder");
    }
}

internal sealed partial class Shell {
    internal static void RepairShellChecks(string root) {
        ReadyChecks.EngineProbe = () => "The engine's folder is not complete.";
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("repairShell: " + what); };
        UiContext();
        Motion.Still = true;
        using (new UpdateFeedChecks.Saved()) {
            Environment.SetEnvironmentVariable(UpdateFeed.Switch,null);
            string install = Directory.CreateDirectory(Path.Combine(root,"install")).FullName;
            var whole = UpdateFeedChecks.Listed(FileRepairChecks.Package(Product.Version),true);
            Action<bool> lay = sound => {
                foreach (var pair in whole) {
                    string file = Path.Combine(install,UpdateManifest.Local(pair.Key));
                    Directory.CreateDirectory(Path.GetDirectoryName(file));
                    if (sound || pair.Key != "coroq_simd.dll") File.WriteAllBytes(file,pair.Value); else File.Delete(file);
                }
                if (!sound) File.WriteAllText(Path.Combine(install,"docs","guide.md"),"changed");
            };
            bool absent = false;
            var release = UpdateFeedChecks.Make(new Published { Version = Product.Version, Files = whole });
            var restarts = new List<ProcessStartInfo>();
            var opened = new List<string>();
            try {
                RepairInstallProbe = install; EnginePidsProbe = () => new int[0]; RestartProbe = restarts.Add; OpenProbe = opened.Add;
                using (var server = new UpdateFeedChecks.Server(asked => absent ? null : UpdateFeedChecks.Serve(asked,new[]{ release }))) {
                    Environment.SetEnvironmentVariable(UpdateSource.Variable,server.Prefix + "InternalEXE/coroq");
                    Updater.RootForTests = Path.Combine(root,"updates");
                    var shell = ShellIn(Directory.CreateDirectory(Path.Combine(root,"home")).FullName,new Preferences { onboarded = true, language = "en", updateChecks = false });
                    var told = new List<RepairState>(); shell.RepairChanged += told.Add;
                    int rows = 0; shell.ChecksChanged += () => rows++;
                    Func<List<string>> toasts = () => LogicalTexts(shell.toastHost).ToList();
                    Action settle = () => { Pump(() => !shell.repairs.Busy && !shell.working && shell.repairToast == null,20000); need(!shell.repairs.Busy && !shell.working,"never ended: " + shell.repairs.Phase); };
                    Func<HardwareCheck> row = () => shell.ChecksOf(null).Single(c => c.Key == "engineFiles");
                    need(shell.Repairs.Phase == RepairPhase.Unknown && shell.RepairWord(shell.Repairs) == "","before any check: " + shell.Repairs.Phase);

                    lay(true);
                    shell.CheckFiles();
                    need(shell.Repairs.Busy && shell.UpdateWork.Busy && row().State == CheckState.Unknown && row().Value == "Checking the files" && row().Fix == CheckFix.None,"while the files are checked: " + row().Value);
                    settle();
                    need(shell.Repairs.Phase == RepairPhase.Sound && shell.toastHost.Children.Count == 0 && server.Seen.Count == 0 && !shell.UpdateWork.Busy,"a sound copy checked: " + shell.Repairs.Phase);
                    shell.RepairEngine(); settle();
                    need(toasts().Contains("The files are complete"),"Repair on a sound copy: " + String.Join(" | ",toasts()));
                    shell.toastHost.Children.Clear();

                    lay(false);
                    shell.CheckEngineFolder();
                    var notice = shell.repairEnd;
                    need(notice != null && toasts().Contains(shell.T("engineDamagedTitle")),"the notice of the start: " + String.Join(" | ",toasts()));
                    shell.playing = true; shell.RepairFiles(); shell.playing = false;
                    need(shell.repairEnd == notice,"the notice of the start gone before anything was done");
                    shell.CheckFiles(); settle();
                    need(shell.repairEnd == notice && notice.Parent != null,"the notice of the start gone with a check");
                    shell.toastHost.Children.Clear();
                    need(shell.Repairs.CanRepair && row().Value == "Files missing: 1, changed: 1" && row().Fix == CheckFix.Repair && (row().State == CheckState.Warn || row().State == CheckState.Fail),"broken files in the checks: " + row().Value + " " + row().Fix);
                    need(rows >= 4 && told.Any(s => s.Phase == RepairPhase.Checking) && told.Last().Phase == RepairPhase.Damaged && shell.toastHost.Children.Count == 0,"the changes said: " + String.Join(" ",told.Select(s => s.Phase)));

                    shell.playing = true;
                    shell.RepairFiles();
                    need(!shell.Repairs.Busy && toasts().Contains(shell.T("repairLater")),"during a game");
                    shell.playing = false; shell.toastHost.Children.Clear();

                    var game = new GameEntry { path = Path.Combine(root,"game","default.exe"), shaders = "needed" };
                    shell.warmGame = game; shell.warmSkip = false;
                    shell.FixCheck(row(),null);
                    need(toasts().Contains("Checking the files") && toasts().Contains(shell.T("repairTitle")),"the progress: " + String.Join(" | ",toasts()));
                    Pump(() => shell.repairs.Phase == RepairPhase.Waiting,20000);
                    need(shell.repairs.Phase == RepairPhase.Waiting && shell.warmSkip && shell.warmYield && toasts().Contains(shell.T("repairWaiting")) && !shell.working,"a preparation at work: " + shell.repairs.Phase);
                    need(!File.Exists(Path.Combine(install,"coroq_simd.dll")),"replaced while a preparation runs");
                    shell.warmGame = null; shell.warmQueue.Add(game);
                    need(!shell.GoOnPreparing() && !shell.ResumeBackground() && shell.warmGame == null,"another preparation starts while the repair waits");
                    settle(); shell.warmQueue.Clear();
                    need(shell.repairEnd != null && shell.repairEnd != notice,"the result in place of the notice");
                    need(shell.Repairs.Phase == RepairPhase.Done && shell.Repairs.Restart && shell.Repairs.Replaced.Count == 2 && File.ReadAllBytes(Path.Combine(install,"coroq_simd.dll")).SequenceEqual(whole["coroq_simd.dll"]),"repaired: " + shell.Repairs.Phase);
                    need(toasts().Contains("Files replaced: 2") && toasts().Any(t => t.Contains("coroq_simd.dll") && t.Contains(shell.T("repairRestart"))) && !toasts().Contains(shell.T("repairWaiting")),"the result: " + String.Join(" | ",toasts()));
                    need(row().Fix == CheckFix.None || shell.EngineProblem() != null,"the checks after the repair: " + row().Value);
                    var restart = Logical(shell.toastHost).OfType<Button>().FirstOrDefault(b => NameOf(b) == shell.T("updateRestart"));
                    need(restart != null,"no restart offered");
                    restart.RaiseEvent(new System.Windows.RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
                    need(restarts.Count == 1 && restarts[0].FileName == Path.Combine(install,"coroq-desktop.exe") && restarts[0].Arguments == "--after-agent " + shell.ReopenWhere() + " " + Process.GetCurrentProcess().Id && restarts[0].WorkingDirectory == install,"the restart");
                    int asked = server.Seen.Count;
                    shell.RepairFiles();
                    need(!shell.Repairs.Busy && server.Seen.Count == asked,"repaired again before the restart");

                    lay(false); shell.toastHost.Children.Clear();
                    shell.repairs = new RepairState { Phase = RepairPhase.Failed, Restart = true, Replaced = new[]{ "coroq-desktop.exe" }, Missing = new[]{ "coroq_simd.dll" }, Reason = new Problem("repairLocked","coroq_simd.dll") };
                    shell.RepairFiles(); settle();
                    need(shell.Repairs.Phase == RepairPhase.Done && shell.Repairs.Restart && shell.Repairs.Replaced.Count == 2 && File.ReadAllBytes(Path.Combine(install,"coroq_simd.dll")).SequenceEqual(whole["coroq_simd.dll"]),
                        "a repair that stopped after one of the launcher's own files, tried again: " + shell.Repairs.Phase + ", " + String.Join(",",shell.Repairs.Replaced));

                    shell.repairs = new RepairState(); shell.toastHost.Children.Clear();
                    lay(false); absent = true;
                    shell.RepairFiles(); settle();
                    string portable = "The update server does not offer this version. Download Coroq from the release page and extract it again over its folder. Your games, saves and settings stay.",
                        installed = "The update server does not offer this version. Download Coroq Setup from the release page and run it again. Your games, saves and settings stay.", broken = "Files missing: 1, changed: 1\n", names = "\ncoroq_simd.dll\n" + Path.Combine("docs","guide.md");
                    Func<string,Button> offered = text => Logical(shell.toastHost).OfType<Button>().LastOrDefault(b => NameOf(b) == text);
                    Action<Button> press = b => b.RaiseEvent(new System.Windows.RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
                    need(shell.Repairs.Phase == RepairPhase.Failed && shell.Repairs.Why == portable && toasts().Contains(broken + portable + names) && toasts().Contains(shell.T("repairFailedTitle")),"not offered: " + String.Join(" | ",toasts()));
                    need(offered("Open the release page") != null && offered("Try again") == null,"the way out of a version that is not offered");
                    press(offered("Open the release page"));
                    need(opened.SequenceEqual(new[]{ ProductNames.Latest }),"the latest release: " + String.Join(" ",opened));
                    need(row().Value == "Files missing: 1, changed: 1" && row().Advice == portable,"what is broken and what to do, in the checks: " + row().Value + " / " + row().Advice);
                    File.WriteAllText(Path.Combine(install,"CoroqSetup.exe"),"setup");
                    shell.RepairFiles(); settle();
                    need(shell.Repairs.Why == portable,"a portable copy that holds Coroq Setup: " + shell.Repairs.Why);
                    WindowsEntryChecks.Uninstaller(install,"unins000",WindowsEntry.Own);
                    shell.toastHost.Children.Clear();
                    shell.RepairFiles(); settle();
                    need(shell.Repairs.Why == installed && toasts().Contains(broken + installed + names),"not offered, an installed copy: " + String.Join(" | ",toasts()));
                    Environment.SetEnvironmentVariable(UpdateSource.Variable,"http://127.0.0.1:9/InternalEXE/coroq");
                    shell.toastHost.Children.Clear();
                    shell.RepairFiles(); settle();
                    need(toasts().Contains(broken + "The update server does not respond. Check this PC’s connection, then try again. " + shell.T("repairInstallerElse") + names),"no answer: " + String.Join(" | ",toasts()));
                    need(offered("Open the release page") != null && offered("Try again") != null,"the ways out of no answer");
                    var failed = shell.repairEnd;
                    press(offered("Try again"));
                    need(shell.Repairs.Busy && shell.repairEnd == null,"tried again: " + shell.Repairs.Phase);
                    settle(); Pump(() => failed.Parent == null,5000);
                    need(failed.Parent == null && toasts().Count(t => t == shell.T("repairFailedTitle")) == 1,"one message at a time: " + String.Join(" | ",toasts()));
                    Environment.SetEnvironmentVariable(UpdateSource.Variable,server.Prefix + "InternalEXE/coroq");
                    shell.CheckFiles(); settle();
                    need(shell.Repairs.Phase == RepairPhase.Damaged && !shell.Repairs.CanRepair && row().Advice == installed,"checked only: " + row().Advice);
                    need(row().Value == "Files missing: 1, changed: 1","the checks after a failure: " + row().Value);
                    shell.Close();
                }
                Words(root,need);
            } finally { ReadyChecks.EngineProbe = null; RepairInstallProbe = null; EnginePidsProbe = null; RestartProbe = null; OpenProbe = null; }
        }
        Console.WriteLine("repairShell: the state told at each step, the row of the checks, a preparation that gives way, no other starting meanwhile, the restart offered after the launcher's own files, "
            + "the way out said to installed and portable copies, the words in nine languages");
    }
    static void Words(string root,Action<bool,string> need) {
        var names = new[]{ "one" };
        var states = new[]{ new RepairState { Phase = RepairPhase.Checking }, new RepairState { Phase = RepairPhase.Fetching, Percent = 0.42 }, new RepairState { Phase = RepairPhase.Waiting }, new RepairState { Phase = RepairPhase.Replacing },
            new RepairState { Phase = RepairPhase.Sound }, new RepairState { Phase = RepairPhase.Done, Replaced = names }, new RepairState { Phase = RepairPhase.Failed },
            new RepairState { Phase = RepairPhase.Damaged, Missing = names }, new RepairState { Phase = RepairPhase.Damaged, Changed = names }, new RepairState { Phase = RepairPhase.Damaged, Missing = names, Changed = names } };
        var reasons = new[]{ new Problem("repairUnlisted"), new Problem("repairAbsent"), new Problem("repairUnreachable"), new Problem("repairRefused"), new Problem("repairUnwritable"),
            new Problem("repairNoRoom","C:",540L,12L), new Problem("repairLocked","native\\coroq-engine.exe"), new Problem("repairFailed","x.dll") };
        foreach (string lang in Locale.Codes) {
            var shell = ShellIn(Directory.CreateDirectory(Path.Combine(root,"words-" + lang)).FullName,new Preferences { onboarded = true, language = lang, updateChecks = false });
            var said = states.Select(shell.RepairWord).ToList();
            need(said.All(w => w.Length > 0 && !w.Contains("{") && !w.EndsWith(".",StringComparison.Ordinal)) && said.Distinct().Count() == states.Length && said[1].Contains("42"),lang + ": " + String.Join(" | ",said));
            foreach (bool setup in new[]{ false,true }) {
                RepairInstallProbe = Directory.CreateDirectory(Path.Combine(root,"words-" + (setup ? "setup" : "package"))).FullName;
                if (setup) WindowsEntryChecks.Uninstaller(RepairInstallProbe,"unins000",WindowsEntry.Own);
                foreach (var reason in reasons) {
                    string why = shell.RepairWhy(reason);
                    need(why.Length > 0 && !why.Contains("{") && !why.Contains("repair" + reason.Message.Substring(6)) && reason.Args.All(a => why.Contains(Convert.ToString(a))),lang + ": " + why);
                    need(!why.Contains("coroq.app") && (!PageHelps.Contains(reason.Message) || why.Contains("Coroq Setup") == setup),lang + ", the way out: " + why);
                    need(PageHelps.Contains(reason.Message) || AgainHelps.Contains(reason.Message),"no next step: " + reason.Message);
                }
                string closed = shell.FeedReason(new FeedResult { Error = new Problem("updateFolderUnwritable",RepairInstallProbe,"denied") });
                need(closed == shell.Follow(shell.T("updateClosed",Unbroken(RepairInstallProbe)),shell.T(setup ? "updateClosedSetup" : "updateClosedMove")) && !closed.Contains("denied"),lang + ", an update in a folder that refuses: " + closed);
            }
            shell.Close();
        }
    }
}
}
