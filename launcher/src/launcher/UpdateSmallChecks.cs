// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using Answer = Coroq.UpdateFeedChecks.Answer;
using Published = Coroq.UpdateFeedChecks.Published;
using Server = Coroq.UpdateFeedChecks.Server;

namespace Coroq {
internal static class UpdateSmallChecks {
    const string List = UpdateManifest.FileList, Sums = UpdateFeed.SumsName, Large = "native/large.dll", Same = "same.dll", Desktop = "coroq-desktop.exe", Added = "native/new.dll";
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("updateFeed: " + what); }
    static byte[] Text(string s) { return Encoding.UTF8.GetBytes(s); }
    static byte[] Noise(int seed,int size) { var bytes = new byte[size]; new Random(seed).NextBytes(bytes); return bytes; }
    sealed class Crash : Exception {}

    sealed class Place {
        internal string Install;
        internal UpdateStore Store;
        internal readonly List<long> Sizes = new List<long>();
        internal string At(string name) { return Path.Combine(Install,UpdateManifest.Local(name)); }
        internal bool Holds(Dictionary<string,byte[]> files,Dictionary<string,byte[]> others) {
            return files.All(f => File.Exists(At(f.Key)) && File.ReadAllBytes(At(f.Key)).SequenceEqual(f.Value)) &&
                others.Keys.Where(k => !files.ContainsKey(k) && k != ProductNames.Setup).All(k => !File.Exists(At(k)));
        }
        internal string Picture { get { return String.Join("\n",Files.Tree(Store.Root).Where(f => File.Exists(f) && Path.GetFileName(f) != FeedState.FileName)
            .Select(f => f.Substring(Store.Root.Length + 1) + " " + Updater.HashFile(f)).OrderBy(x => x,StringComparer.Ordinal)); } }
    }
    sealed class Bench : IDisposable {
        internal readonly string Root, Current = Product.Version, Newer = UpdateFeedChecks.Newer(Product.Version), Small, Full, Tag;
        internal readonly Dictionary<string,byte[]> Old, New;
        internal readonly Server Server;
        internal readonly byte[] Changes;
        internal readonly string[] Lightly, Wholly;
        internal Published Release;
        internal Func<Published,string,Answer> Own;
        int places;
        internal Bench(string root) {
            Root = root; Small = UpdateFeed.SmallName(Newer,Current); Full = UpdateFeed.PackageName(Newer); Tag = "v" + Newer;
            var large = Noise(3,300000);
            Old = UpdateFeedChecks.Listed(new Dictionary<string,byte[]>(StringComparer.Ordinal) { {"Coroq.exe",Text("main " + Current)}, {Desktop,Text("desktop " + Current)}, {Same,Text("unchanged library")},
                {Large,large}, {"native/old.dll",Text("left by " + Current)}, {ProductNames.Setup,Text("setup " + Current)} },true);
            New = UpdateFeedChecks.Listed(new Dictionary<string,byte[]>(StringComparer.Ordinal) { {"Coroq.exe",Text("main " + Newer)}, {Desktop,Text("desktop " + Newer)}, {Same,Old[Same]},
                {Large,large}, {Added,Noise(4,200000)} },true);
            Changes = UpdateFeedChecks.ZipOf(UpdateFeedChecks.Since(New,Old));
            Lightly = new[]{ "latest",Sums,List,Small }; Wholly = new[]{ "latest",Sums,Full };
            Release = With(Changes);
            Server = new Server(asked => asked.Path.EndsWith("/releases/latest",StringComparison.Ordinal) ? Answer.Json(UpdateFeedChecks.ReleaseJson(Server,Release)) : UpdateFeedChecks.Serve(asked,new[]{ Release },Own));
        }
        internal Published Plain() { return UpdateFeedChecks.Make(new Published { Version = Newer, Files = New }); }
        internal Published With(byte[] small,string sha = null) { return UpdateFeedChecks.Add(UpdateFeedChecks.Add(Plain(),Small,small,sha),List,New[List]); }
        internal Place Lay() {
            var p = new Place { Install = Directory.CreateDirectory(Path.Combine(Root,"install-" + ++places)).FullName };
            foreach (var pair in Old) { Directory.CreateDirectory(Path.GetDirectoryName(p.At(pair.Key))); File.WriteAllBytes(p.At(pair.Key),pair.Value); }
            p.Store = new UpdateStore(Path.Combine(Root,"updates-" + places),p.Install);
            return p;
        }
        internal FeedResult Check(Place p,Func<bool> stop = null,bool manual = false,Func<string,bool,bool> fetch = null,long most = UpdateFeed.MostPackage,Action<string> downloaded = null) {
            Server.Forget(); p.Sizes.Clear();
            return UpdateFeed.Check(new UpdateFeed.Options { Source = UpdateSource.Parse(Server.Prefix + "InternalEXE/coroq",true), Store = p.Store, Current = Current, Channel = "stable", Manual = manual,
                Stop = stop, Fetch = fetch, Most = most, Downloaded = downloaded, Progress = (version,got,size) => { if (!p.Sizes.Contains(size)) p.Sizes.Add(size); } });
        }
        internal List<string> Asked { get { return Server.Seen.Select(s => s.Path.Substring(s.Path.LastIndexOf('/') + 1)).ToList(); } }
        internal string Said(FeedResult r) { return r.Outcome + ": " + r.Line + " (asked " + String.Join(", ",Asked) + ")"; }
        internal string Zip(Place p,string name) { return Path.Combine(p.Store.Folder(Tag),"download",name); }
        internal string Staged(Place p,string name) { return Path.Combine(p.Store.Folder(Tag),"staged",UpdateManifest.Local(name)); }
        internal void AsWhole(Place p,string what) {
            string found = p.Picture;
            Files.RemoveTree(p.Store.Root);
            var release = Release; var own = Own;
            Release = Plain(); Own = null;
            var r = Check(p);
            Release = release; Own = own;
            Need(r.Outcome == UpdateFeed.Staged && p.Picture == found,what + ": what is staged, its list or its journal is not what the full archive gives\n" + found + "\n\n" + p.Picture);
        }
        internal void Fallen(Place p,FeedResult r,string what,bool tried) {
            Need(r.Outcome == UpdateFeed.Staged && r.Fresh && r.Error == null && r.Whole != null && r.Line.Contains(Small + " was left aside (") && Asked.Contains(Small) == tried && Asked.Last() == Full,
                what + ": not staged from the full archive in the same check: " + Said(r));
            Need(p.Sizes.Last() == Release.Zip.Length && p.Sizes.Count <= (tried ? 2 : 1) && !Directory.Exists(Path.GetDirectoryName(Zip(p,Small))),what + ": the size said, or something left of the small archive: " + String.Join(", ",p.Sizes));
            AsWhole(p,what);
        }
        internal void Missed(Place p,string what,string cause) {
            var r = Check(p);
            Need(r.Outcome == UpdateFeed.Unreachable && r.Cause == cause && r.Error == null && r.Version == Newer && !Asked.Contains(Full) && p.Store.Load() == null,what + ": the full archive asked too early: " + Said(r));
        }
        internal void Tired(Place p,string what,string cause) {
            for (int i = 1; i < UpdateFeed.MostMisses; i++) {
                Missed(p,what,cause);
                Missed(p,what + ", asked again at once",cause);
                File.SetLastWriteTimeUtc(Zip(p,Small) + ".missed",DateTime.UtcNow.AddMinutes(-10));
            }
        }
        public void Dispose() { Server.Dispose(); }
    }

    internal static void Run(string root) {
        using (var b = new Bench(root)) {
            Right(b); None(b); Lies(b); Twice(b); Home(b); Cuts(b); Crashes(b); Pages(b); Lists(b); Stops(b); Rooms(b); Helds(b);
        }
        Console.WriteLine("updateFeed: a small archive gives the staged files, the list and the journal of the full one, asked only when " + Sums + " names one for the installed version and every file it leaves out is at home; " +
            "one with another SHA-256, one that lies about its content, a list that is missing or wrong, a file missing or damaged at home and an archive that is nowhere each end with the full archive in the same check, without an error, and a refused one is not asked again; " +
            "a server that is in trouble or silent is asked again at the next check, and the full archive only follows an hour of misses, never a server in high demand; a file held or taken away on this PC ends with the full archive too, and an archive taken away twice is no longer downloaded by itself; " +
            "one cut halfway goes on where it stopped, even after the full archive was tried, a check cut at any moment leaves the installation as it was");
    }

    static void Right(Bench b) {
        Need(b.Small == "Coroq-" + b.Newer + "-from-" + b.Current + ".zip" && b.Changes.Length < b.Release.Zip.Length / 2,"the name of the small archive: " + b.Small);
        var p = b.Lay();
        var r = b.Check(p,fetch: (version,aside) => false);
        Need(r.Outcome == UpdateFeed.Available && b.Asked.SequenceEqual(new[]{ "latest",Sums }),"a small archive before the player asked for the download: " + b.Said(r));
        r = b.Check(p);
        Need(r.Outcome == UpdateFeed.Staged && r.Fresh && r.Error == null && r.Whole == null && b.Asked.SequenceEqual(b.Lightly) && r.Line.Contains(b.Small),"a small archive: " + b.Said(r));
        Need(p.Sizes.SequenceEqual(new[]{ (long)b.Changes.Length }) && !Directory.Exists(Path.GetDirectoryName(b.Zip(p,b.Small))),"the size of a small archive: " + String.Join(", ",p.Sizes));
        b.AsWhole(p,"a small archive");
        Files.RemoveTree(p.Store.Root);
        b.Check(p);
        string outcome = Updater.Run(p.Store,b.Tag,0,folder => { Updater.Confirm(p.Store,b.Newer); return UpdateFeedChecks.Wait(); },TimeSpan.FromSeconds(30));
        Need(outcome == "confirmed" && p.Holds(b.New,b.Old) && File.Exists(p.At(ProductNames.Setup)),"an update from a small archive applied: " + outcome);
        Need(UpdateManifest.Open(File.ReadAllText(KeptVersion.InstalledPath(p.Store)),b.Newer).files.Count == b.New.Count,"the list of the installed version after a small archive");

        p = b.Lay();
        Environment.SetEnvironmentVariable(UpdateFeed.SmallSwitch,"0");
        r = b.Check(p);
        Environment.SetEnvironmentVariable(UpdateFeed.SmallSwitch,null);
        Need(r.Outcome == UpdateFeed.Staged && r.Whole == null && b.Asked.SequenceEqual(b.Wholly),UpdateFeed.SmallSwitch + "=0: " + b.Said(r));
    }
    static void None(Bench b) {
        var release = b.Release;
        foreach (string from in new[]{ null,"0.0.1",b.Current + "0" }) {
            b.Release = from == null ? b.Plain() : UpdateFeedChecks.Small(b.Plain(),from,b.Old);
            var p = b.Lay();
            var r = b.Check(p);
            Need(r.Outcome == UpdateFeed.Staged && r.Whole == null && b.Asked.SequenceEqual(b.Wholly) && p.Sizes.SequenceEqual(new[]{ (long)b.Release.Zip.Length }),"a release with " + (from == null ? "no small archive" : "one from " + from) + ": " + b.Said(r));
        }
        foreach (string name in new[]{ b.Small,List }) {
            b.Release = b.With(b.Changes);
            b.Release.Sums += b.Release.Sums.Split('\n').Single(line => line.EndsWith("  " + name,StringComparison.Ordinal)) + "\n";
            var r = b.Check(b.Lay());
            Need(r.Outcome == UpdateFeed.Staged && b.Asked.SequenceEqual(b.Wholly),name + " twice in " + Sums + ": " + b.Said(r));
        }
        b.Release = release;
    }
    static void Lies(Bench b) {
        var release = b.Release;
        Func<Action<Dictionary<string,byte[]>>,byte[]> lie = change => { var held = UpdateFeedChecks.Since(b.New,b.Old); change(held); return UpdateFeedChecks.ZipOf(held); };
        var lies = new Dictionary<string,byte[]> {
            {"another content for a file",lie(h => h[Added] = Noise(5,200000))}, {"another size for a file",lie(h => h["Coroq.exe"] = Text("main of someone else"))}, {"a file the list does not name",lie(h => h["extra.dll"] = Text("extra"))},
            {"a changed file left out",lie(h => h.Remove(Desktop))}, {"an added file left out",lie(h => h.Remove(Added))}, {"another list",lie(h => h[List] = b.Old[List])}, {"no list",lie(h => h.Remove(List))},
            {"a path that climbs",lie(h => h["../escape.dll"] = Text("escape"))}, {"a file given twice",lie(h => h["COROQ.EXE"] = h["Coroq.exe"])}, {"nothing",lie(h => h.Clear())}, {"a page instead of an archive",Text("<html>not an archive</html>")},
            {"an archive without its end",b.Changes.Take(b.Changes.Length / 2).ToArray()} };
        foreach (var pair in lies) {
            b.Release = b.With(pair.Value);
            var p = b.Lay();
            b.Fallen(p,b.Check(p),"a small archive with " + pair.Key,true);
            Need(!File.Exists(Path.Combine(p.Store.Folder(b.Tag),"escape.dll")) && p.Holds(b.Old,b.New),"a small archive with " + pair.Key + ": something written elsewhere");
        }
        b.Release = b.With(b.Changes,new string('0',64));
        var wrong = b.Lay();
        b.Fallen(wrong,b.Check(wrong),"a small archive with another SHA-256",true);

        var spoiled = b.Lay();
        b.Release = release;
        Directory.CreateDirectory(Path.GetDirectoryName(b.Zip(spoiled,b.Small)));
        File.WriteAllBytes(b.Zip(spoiled,b.Small) + ".part",new byte[1000]);
        var r = b.Check(spoiled);
        Need(r.Outcome == UpdateFeed.Staged && r.Whole == null && b.Asked.SequenceEqual(b.Lightly.Concat(new[]{ b.Small })),"a small archive whose beginning is spoiled not started over: " + b.Said(r));
        File.WriteAllBytes(spoiled.At(Added),b.New[Added]);
        Files.RemoveTree(spoiled.Store.Root);
        r = b.Check(spoiled);
        Need(r.Outcome == UpdateFeed.Staged && r.Whole == null && b.Asked.SequenceEqual(b.Lightly) && !File.Exists(b.Staged(spoiled,Added)),"a file of the small archive that is already at home: " + b.Said(r));
        b.AsWhole(spoiled,"a file of the small archive that is already at home");
    }
    static void Twice(Bench b) {
        var release = b.Release;
        foreach (bool untrusted in new[]{ true,false }) {
            b.Release = untrusted ? b.With(b.Changes,new string('0',64)) : b.With(UpdateFeedChecks.ZipOf(new Dictionary<string,byte[]> { {List,b.New[List]} }));
            b.Own = (rel,path) => path.EndsWith("/" + b.Full,StringComparison.Ordinal) ? new Answer { Status = 503, Body = new byte[0] } : null;
            var p = b.Lay();
            var r = b.Check(p);
            Need(r.Outcome == UpdateFeed.Unreachable && r.Cause == UpdateFeed.Crowded && r.Error == null && r.Have == 0 && b.Asked.Contains(b.Small) && b.Asked.Contains(b.Full) && !File.Exists(b.Zip(p,b.Small)) && p.Store.Load() == null,
                "a refused small archive, the full one not reachable: " + b.Said(r));
            foreach (bool manual in new[]{ false,true }) {
                r = b.Check(p,manual: manual);
                Need(r.Outcome == UpdateFeed.Unreachable && !b.Asked.Contains(b.Small) && !b.Asked.Contains(List) && b.Asked.Contains(b.Full),"a refused small archive asked again: " + b.Said(r));
            }
            b.Own = null;
            r = b.Check(p);
            b.Fallen(p,r,"a small archive refused before",false);
        }
        b.Release = UpdateFeedChecks.Make(new Published { Version = b.Newer, Files = b.New, Sums = new string('0',64) + "  " + b.Full + "\n" });
        UpdateFeedChecks.Add(UpdateFeedChecks.Add(b.Release,b.Small,b.Changes,new string('1',64)),List,b.New[List]);
        var none = b.Lay();
        var both = b.Check(none);
        Need(both.Outcome == UpdateFeed.Refused && both.Error.Message == "updateUntrusted" && none.Store.Load() == null && b.Asked.Last() == b.Full,"both archives with another SHA-256: " + b.Said(both));
        both = b.Check(none);
        Need(both.Outcome == UpdateFeed.Refused && both.Error.Message == "updateUntrusted" && b.Asked.SequenceEqual(new[]{ "latest",Sums }),"both archives refused, downloaded again by themselves: " + b.Said(both));
        b.Release = release;
    }
    static void Home(Bench b) {
        var harms = new Dictionary<string,Action<Place>> {
            {"missing",p => File.Delete(p.At(Large))}, {"damaged",p => { var bytes = File.ReadAllBytes(p.At(Large)); bytes[1000] ^= 1; File.WriteAllBytes(p.At(Large),bytes); }}, {"cut short",p => File.WriteAllBytes(p.At(Large),new byte[10])},
            {"replaced by a folder",p => { File.Delete(p.At(Same)); Directory.CreateDirectory(p.At(Same)); }} };
        foreach (var pair in harms) {
            var p = b.Lay();
            pair.Value(p);
            var r = b.Check(p);
            if (pair.Key != "replaced by a folder") Need(File.ReadAllBytes(b.Staged(p,Large)).SequenceEqual(b.New[Large]),"a file left out of the small archive, " + pair.Key + " at home: not among the staged ones");
            b.Fallen(p,r,"a file left out of the small archive, " + pair.Key + " at home",false);
        }
        var changed = b.Lay();
        File.WriteAllText(changed.At(Desktop),"damaged"); File.Delete(changed.At("Coroq.exe"));
        var done = b.Check(changed);
        Need(done.Outcome == UpdateFeed.Staged && done.Whole == null && b.Asked.SequenceEqual(b.Lightly),"files damaged at home that the small archive brings: " + b.Said(done));
        b.AsWhole(changed,"files damaged at home that the small archive brings");

        foreach (string how in new[]{ "without SHA-256","that is not there","that is not one","that lies" }) {
            var p = b.Lay();
            var names = b.Old.Where(f => f.Key != List).ToDictionary(f => f.Key,f => f.Value);
            if (how == "without SHA-256") File.WriteAllBytes(p.At(List),UpdateFeedChecks.Listed(names,false)[List]);
            else if (how == "that is not there") File.Delete(p.At(List));
            else if (how == "that is not one") File.WriteAllText(p.At(List),"{broken");
            else { names[Added] = b.New[Added]; File.WriteAllBytes(p.At(List),UpdateFeedChecks.Listed(names,true)[List]); }
            b.Fallen(p,b.Check(p),"an installed list " + how,false);
        }
    }
    static void Cuts(Bench b) {
        int half = b.Changes.Length / 2;
        Func<int,Func<Published,string,Answer>> cut = bytes => (rel,path) => { if (!path.EndsWith("/" + b.Small,StringComparison.Ordinal)) return null; var a = Answer.Bytes(b.Changes); a.Cut = bytes; return a; };
        var p = b.Lay();
        b.Own = cut(half);
        var r = b.Check(p);
        string part = b.Zip(p,b.Small) + ".part";
        long have = File.Exists(part) ? new FileInfo(part).Length : 0;
        Need(r.Outcome == UpdateFeed.Unreachable && r.Cause == UpdateFeed.Offline && r.Error == null && have > 0 && have <= half && r.Have == have && !b.Asked.Contains(b.Full) && p.Store.Load() == null,"a small archive cut halfway: " + have + ", " + b.Said(r));
        r = b.Check(p,fetch: (version,aside) => false);
        Need(r.Outcome == UpdateFeed.Available && r.Have == have,"what is here of a small archive: " + r.Have + ", " + b.Said(r));
        b.Own = null;
        r = b.Check(p);
        Need(r.Outcome == UpdateFeed.Staged && r.Whole == null && b.Asked.SequenceEqual(b.Lightly) && b.Server.Seen.Last().Range == "bytes=" + have.ToString(CultureInfo.InvariantCulture) + "-","a small archive cut halfway not gone on with: " + b.Said(r));
        b.AsWhole(p,"a small archive cut halfway");

        p = b.Lay();
        b.Own = cut(half); b.Check(p);
        have = new FileInfo(b.Zip(p,b.Small) + ".part").Length;
        b.Own = cut(0);
        b.Missed(p,"a small archive that no longer moves",UpdateFeed.Offline);
        Need(new FileInfo(b.Zip(p,b.Small) + ".part").Length == have,"what was here of a small archive that no longer moves");
        b.Own = null;
        r = b.Check(p);
        Need(r.Outcome == UpdateFeed.Staged && r.Whole == null && !b.Asked.Contains(b.Full) && b.Server.Seen.Last().Range != null,"a small archive that moves again: " + b.Said(r));
        p = b.Lay();
        b.Own = cut(half); b.Check(p);
        have = new FileInfo(b.Zip(p,b.Small) + ".part").Length;
        b.Own = cut(0);
        b.Tired(p,"a small archive that no longer moves",UpdateFeed.Offline);
        b.Own = (rel,path) => path.EndsWith("/" + b.Full,StringComparison.Ordinal) ? new Answer { Status = 503, Body = new byte[0] } : cut(0)(rel,path);
        r = b.Check(p);
        Need(r.Outcome == UpdateFeed.Unreachable && r.Cause == UpdateFeed.Crowded && b.Asked.Contains(b.Small) && b.Asked.Last() == b.Full,"neither archive moves: " + b.Said(r));
        b.Own = null;
        r = b.Check(p);
        Need(r.Outcome == UpdateFeed.Staged && r.Whole == null && b.Asked.SequenceEqual(b.Lightly) && b.Server.Seen.Last().Range == "bytes=" + have.ToString(CultureInfo.InvariantCulture) + "-","a small archive that moves again after the full one was tried: " + b.Said(r));
        p = b.Lay();
        b.Own = cut(half); b.Check(p);
        b.Own = cut(0);
        b.Tired(p,"a small archive that no longer moves",UpdateFeed.Offline);
        b.Fallen(p,b.Check(p),"a small archive that no longer moves, for an hour",true);
        p = b.Lay();
        b.Tired(p,"a small archive that gives nothing",UpdateFeed.Offline);
        b.Fallen(p,b.Check(p),"a small archive that gives nothing, for an hour",true);
        foreach (int status in new[]{ 403,404,500 }) {
            b.Own = (rel,path) => path.EndsWith("/" + b.Small,StringComparison.Ordinal) ? new Answer { Status = status, Body = new byte[0] } : null;
            p = b.Lay();
            if (status >= 500) b.Tired(p,"a small archive answered by HTTP " + status,UpdateFeed.Server);
            b.Fallen(p,b.Check(p),"a small archive answered by HTTP " + status,true);
        }
        foreach (int status in new[]{ 429,503 }) {
            p = b.Lay();
            b.Own = cut(half); b.Check(p);
            have = new FileInfo(b.Zip(p,b.Small) + ".part").Length;
            b.Own = (rel,path) => path.EndsWith("/" + b.Small,StringComparison.Ordinal) ? new Answer { Status = status, Body = new byte[0] } : null;
            for (int i = 0; i < 3; i++) b.Missed(p,"a small archive in high demand, HTTP " + status,UpdateFeed.Crowded);
            Need(new FileInfo(b.Zip(p,b.Small) + ".part").Length == have,"what was here of a small archive in high demand, HTTP " + status);
            b.Own = null;
            r = b.Check(p);
            Need(r.Outcome == UpdateFeed.Staged && r.Whole == null && !b.Asked.Contains(b.Full) && b.Server.Seen.Last().Range == "bytes=" + have.ToString(CultureInfo.InvariantCulture) + "-","a small archive that was in high demand, HTTP " + status + ": " + b.Said(r));
        }
        b.Own = (rel,path) => path.EndsWith("/" + b.Small,StringComparison.Ordinal) ? Answer.Moved("http://localhost:" + b.Server.Port.ToString(CultureInfo.InvariantCulture) + "/other.zip") : null;
        p = b.Lay();
        b.Fallen(p,b.Check(p),"a small archive sent elsewhere",true);
        b.Own = null;
        p = b.Lay();
        r = b.Check(p,most: b.Changes.Length - 1);
        Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == "updatePackage" && r.Line.Contains("size") && p.Store.Load() == null && !File.Exists(b.Zip(p,b.Small) + ".part") && !File.Exists(b.Zip(p,b.Full) + ".part"),"both archives over the size limit: " + b.Said(r));
    }
    static void Crashes(Bench b) {
        int moments = 0;
        for (; ; moments++) {
            var p = b.Lay();
            int asked = 0;
            try { b.Check(p,() => { if (asked++ == moments) throw new Crash(); return false; }); break; } catch (Crash) {}
            string at = "a check cut at moment " + moments;
            Need(p.Store.Load() == null && p.Holds(b.Old,b.New),at + ": something staged or changed");
            var r = b.Check(p);
            Need(r.Outcome == UpdateFeed.Staged && r.Whole == null && !b.Asked.Contains(b.Full),at + ": the next one did not end with the small archive: " + b.Said(r));
            b.AsWhole(p,at);
        }
        Need(moments > 10,"only " + moments + " moments tried");
    }
    static void Pages(Bench b) {
        string branch = b.Release.Folder + b.Small, page = "/InternalEXE/coroq/releases/download/" + b.Tag + "/" + b.Small;
        b.Own = (rel,path) => path == branch ? Answer.Missing() : path == page ? Answer.Bytes(b.Changes) : null;
        var p = b.Lay();
        var r = b.Check(p);
        Need(r.Outcome == UpdateFeed.Staged && r.Whole == null && b.Server.Seen.Select(s => s.Path).Skip(3).SequenceEqual(new[]{ branch,page }),"a small archive kept on the release's page: " + b.Said(r));
        b.AsWhole(p,"a small archive kept on the release's page");
        b.Own = null;
    }
    static void Lists(Bench b) {
        var release = b.Release;
        var answers = new Dictionary<string,Answer> { {"missing",Answer.Missing()}, {"of another version",Answer.Bytes(b.Old[List])}, {"empty",Answer.Json("")}, {"in trouble",new Answer { Status = 500, Body = new byte[0] }},
            {"over the limit",Answer.Bytes(new byte[PackageList.MaxText + 1])}, {"sent elsewhere",Answer.Moved("http://localhost:" + b.Server.Port.ToString(CultureInfo.InvariantCulture) + "/list.json")}, {"cut",new Answer { Body = b.New[List], Cut = 40 }} };
        foreach (var pair in answers) {
            b.Own = (rel,path) => path.EndsWith("/" + List,StringComparison.Ordinal) ? pair.Value : null;
            var p = b.Lay();
            if (pair.Key == "in trouble" || pair.Key == "cut") b.Tired(p,"a list of the release " + pair.Key,pair.Key == "cut" ? UpdateFeed.Offline : UpdateFeed.Server);
            b.Fallen(p,b.Check(p),"a list of the release " + pair.Key,false);
        }
        b.Own = null;
        string text = Encoding.UTF8.GetString(b.New[List]), line = "\"" + Same + "\":\"" + UpdateFeedChecks.Sha(b.New[Same]) + "\"";
        foreach (string odd in new[]{ text.Replace("," + line,""), text.Replace("\"" + List + "\"","\"other.json\""), "{\"format\":1}", "[]", text.Substring(0,text.Length / 2) }) {
            Need(odd != text,"a list to refuse");
            b.Release = UpdateFeedChecks.Add(UpdateFeedChecks.Add(b.Plain(),b.Small,b.Changes),List,Text(odd));
            var p = b.Lay();
            b.Fallen(p,b.Check(p),"a list of the release that does not give each file: " + odd.Substring(0,Math.Min(odd.Length,40)),false);
        }
        b.Release = release;
    }
    static void Stops(Bench b) {
        var p = b.Lay();
        var r = b.Check(p,() => true);
        Need(r.Outcome == UpdateFeed.Stopped && r.Error == null && r.Have == 0 && b.Asked.SequenceEqual(new[]{ "latest",Sums,List }) && p.Store.Load() == null,"stopped while the files at home are read: " + b.Said(r));
        r = b.Check(p,() => p.Sizes.Count > 0);
        string zip = b.Zip(p,b.Small);
        Need(r.Outcome == UpdateFeed.Stopped && r.Have > 0 && new FileInfo(zip + ".part").Length == r.Have && !b.Asked.Contains(b.Full),"stopped during a small archive: " + b.Said(r));
        long have = r.Have;
        r = b.Check(p,() => File.Exists(zip));
        Need(r.Outcome == UpdateFeed.Stopped && r.Have == b.Changes.Length && File.Exists(zip) && b.Server.Seen.Last().Range == "bytes=" + have.ToString(CultureInfo.InvariantCulture) + "-","stopped while the files of a small archive are prepared: " + b.Said(r));
        r = b.Check(p);
        Need(r.Outcome == UpdateFeed.Staged && r.Whole == null && b.Asked.SequenceEqual(new[]{ "latest",Sums,List }),"a small archive already here downloaded again: " + b.Said(r));
        b.AsWhole(p,"stopped three times");
    }
    static void Helds(Bench b) {
        var p = b.Lay();
        string zip = b.Zip(p,b.Small);
        Directory.CreateDirectory(zip);
        b.Fallen(p,b.Check(p),"a small archive whose name a folder has",true);

        p = b.Lay();
        zip = b.Zip(p,b.Small);
        Directory.CreateDirectory(Path.GetDirectoryName(zip));
        File.WriteAllBytes(zip,b.Changes);
        FeedResult r;
        using (new FileStream(zip,FileMode.Open,FileAccess.Read,FileShare.None)) r = b.Check(p);
        Need(r.Outcome == UpdateFeed.Staged && r.Error == null && r.Whole != null && b.Asked.SequenceEqual(b.Lightly.Take(3).Concat(new[]{ b.Full })),"a small archive held by another program: " + b.Said(r));
        Files.RemoveTree(Path.GetDirectoryName(zip));
        b.AsWhole(p,"a small archive held by another program");

        p = b.Lay();
        r = b.Check(p,downloaded: file => { if (file.EndsWith(b.Small,StringComparison.Ordinal)) File.Delete(file); });
        Need(b.Asked.Count(name => name == b.Small) == 2,"a small archive taken away once downloaded: " + b.Said(r));
        b.Fallen(p,r,"a small archive taken away once downloaded",true);

        p = b.Lay();
        r = b.Check(p,downloaded: File.Delete);
        Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == UpdateFeed.Held && r.Version == b.Newer && p.Store.Load() == null && b.Asked.Count(name => name == b.Small) == 2 && b.Asked.Count(name => name == b.Full) == 2,
            "both archives taken away once downloaded: " + b.Said(r));
        r = b.Check(p);
        Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == UpdateFeed.Held && b.Asked.SequenceEqual(new[]{ "latest",Sums }),"an archive taken away twice downloaded again by itself: " + b.Said(r));
        r = b.Check(p,manual: true);
        Need(r.Outcome == UpdateFeed.Staged && r.Error == null,"an archive taken away twice, asked by the player once nothing takes it: " + b.Said(r));
        FileStream lent = null;
        Action<string> lend = file => { if (file.EndsWith(b.Small,StringComparison.Ordinal)) File.Delete(file); else lent = new FileStream(file,FileMode.Open,FileAccess.Read,FileShare.Delete); };
        foreach (bool gone in new[]{ false,true }) {
            p = b.Lay();
            string whole = b.Zip(p,b.Full), what = "a full archive held once downloaded, then " + (gone ? "taken away" : "given back") + ": ";
            Action free = () => { lent.Dispose(); lent = null; if (gone) File.Delete(whole); };
            r = b.Check(p,downloaded: lend); free();
            Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == UpdateFeed.Held && b.Asked.Count(name => name == b.Full) == 1 && p.Store.Load() == null,what + b.Said(r));
            r = gone ? b.Check(p,downloaded: lend) : b.Check(p);
            if (!gone) {
                Need(r.Outcome == UpdateFeed.Staged && r.Error == null && !b.Asked.Contains(b.Full) && !Directory.Exists(Path.GetDirectoryName(whole)),what + b.Said(r));
                continue;
            }
            free();
            Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == UpdateFeed.Held && b.Asked.Count(name => name == b.Full) == 1,what + "a second time: " + b.Said(r));
            r = b.Check(p);
            Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == UpdateFeed.Held && b.Asked.SequenceEqual(new[]{ "latest",Sums }),what + "downloaded again by itself: " + b.Said(r));
            r = b.Check(p,manual: true);
            Need(r.Outcome == UpdateFeed.Staged && r.Error == null,what + "asked by the player: " + b.Said(r));
        }
        foreach (string way in new[]{ "refused","taken away" }) foreach (bool each in new[]{ false,true }) {
            p = b.Lay();
            string what = "a file " + way + " while the archives are unpacked, " + (each ? "each time" : "once") + ": ", first = b.Staged(p,"Coroq.exe"), last = b.Staged(p,Added);
            Func<bool> guard = () => { if (File.Exists(first)) { if (way == "refused") Directory.CreateDirectory(last); else File.Delete(first); } return false; };
            r = b.Check(p,guard);
            Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == UpdateFeed.Held && b.Asked.Contains(b.Small) && b.Asked.Last() == b.Full && p.Store.Load() == null && p.Holds(b.Old,b.New),what + b.Said(r));
            if (each) {
                r = b.Check(p,guard);
                Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == UpdateFeed.Held && !b.Asked.Contains(b.Full) && p.Store.Load() == null,what + "a second time: " + b.Said(r));
                r = b.Check(p);
                Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == UpdateFeed.Held && b.Asked.SequenceEqual(new[]{ "latest",Sums }),what + "prepared again by itself: " + b.Said(r));
            }
            r = b.Check(p,manual: each);
            Need(r.Outcome == UpdateFeed.Staged && r.Error == null && !b.Asked.Contains(b.Full),what + "then left alone" + (each ? ", asked by the player: " : ": ") + b.Said(r));
            b.AsWhole(p,what + "then left alone");
        }
        foreach (string code in Locale.Codes) {
            string text = new Locale(code).Error(new Problem(UpdateFeed.Held));
            Need(text.Contains("Windows") && text.Contains("Coroq") && !text.Contains("{") && !text.Contains(UpdateFeed.Held),code + ": what a held update says: " + text);
        }
    }
    static void Rooms(Bench b) {
        var free = Updater.FreeSpace;
        try {
            var p = b.Lay();
            Updater.FreeSpace = folder => 0;
            var r = b.Check(p);
            Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == "updateNoRoom" && !b.Asked.Contains(b.Full) && p.Store.Load() == null && !File.Exists(b.Zip(p,b.Small) + ".part"),"no room for a small archive: " + b.Said(r));
            int asked = 0;
            Updater.FreeSpace = folder => asked++ == 0 ? 1L << 40 : 0;
            r = b.Check(p);
            Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == "updateNoRoom" && !b.Asked.Contains(b.Full) && File.Exists(b.Zip(p,b.Small)) && p.Store.Load() == null,"no room for the files of a small archive: " + b.Said(r));
            Updater.FreeSpace = free;
            r = b.Check(p);
            Need(r.Outcome == UpdateFeed.Staged && r.Whole == null && b.Asked.SequenceEqual(new[]{ "latest",Sums,List }),"a small archive already here, once there is room: " + b.Said(r));
        } finally { Updater.FreeSpace = free; }
    }
}
}
