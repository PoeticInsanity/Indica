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
using Request = Coroq.UpdateFeedChecks.Request;
using Server = Coroq.UpdateFeedChecks.Server;

namespace Coroq {
internal static class UpdateMirrorChecks {
    const string Page = "/EternalEXE/coroq/releases/download/", Same = "same.dll", Sums = UpdateFeed.SumsName, List = UpdateManifest.FileList;
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("updateFeed: " + what); }
    static byte[] Text(string text) { return Encoding.UTF8.GetBytes(text); }
    static byte[] Noise(int seed,int size) { var bytes = new byte[size]; new Random(seed).NextBytes(bytes); return bytes; }
    static Answer Status(int status) { return new Answer { Status = status, Body = new byte[0] }; }

    internal sealed class Pair : IDisposable {
        internal readonly string Current = Product.Version, Newer = UpdateFeedChecks.Newer(Product.Version), Small, Full, Tag;
        internal readonly Published Release;
        internal readonly Server Forge, Copy;
        internal readonly List<string> Asked = new List<string>();
        internal Func<int,Answer> Forged, Copied, Paged;
        internal bool Attached;
        readonly Dictionary<string,byte[]> old;
        readonly string root;
        int places, forged, copied, paged;
        internal Pair(string root) {
            this.root = root; Small = UpdateFeed.SmallName(Newer,Current); Full = UpdateFeed.PackageName(Newer); Tag = "v" + Newer;
            old = UpdateFeedChecks.Listed(new Dictionary<string,byte[]>(StringComparer.Ordinal) { {"Coroq.exe",Text("main " + Current)}, {"coroq-desktop.exe",Text("desktop " + Current)}, {Same,Noise(5,1500000)} },true);
            Release = UpdateFeedChecks.Small(UpdateFeedChecks.Make(new Published { Version = Newer, Files = UpdateFeedChecks.Listed(new Dictionary<string,byte[]>(StringComparer.Ordinal) {
                {"Coroq.exe",Text("main " + Newer)}, {"coroq-desktop.exe",Noise(6,4000000)}, {Same,old[Same]} },true) }),Current,old);
            string attached = "/InternalEXE/coroq/releases/download/" + Tag + "/", changes = attached + UpdateSource.AttachedName(Tag,Small);
            Forge = new Server(a => a.Path == changes || a.Path == attached + ProductNames.Portable || a.Path == "/files/8" ?
                Say(a,"page",(Paged == null ? null : Paged(paged++)) ?? Answer.Bytes(a.Path == attached + ProductNames.Portable ? Release.Zip : Changes)) :
                Say(a,"forge",a.Path.EndsWith("/releases/latest",StringComparison.Ordinal) ? Answer.Json(UpdateFeedChecks.ReleaseJson(Forge,Release)) :
                (Name(a).EndsWith(".zip",StringComparison.Ordinal) && Forged != null ? Forged(forged++) : null) ?? UpdateFeedChecks.Serve(a,new[]{ Release })));
            Copy = new Server(a => Say(a,"copy",(Copied == null ? null : Copied(copied++)) ??
                (a.Path == Page + UpdateSource.SmallPage + "/" + Small ? Answer.Bytes(Changes) : a.Path == Page + Tag + "/" + Full || a.Path == "/files/7" ? Answer.Bytes(Release.Zip) :
                a.Path == "/files/9" ? Answer.Bytes(Changes) : a.Path == "/files/10" ? Answer.Moved(Forge.Prefix + "files/8") : null)));
        }
        internal byte[] Changes { get { return Release.Beside[Small]; } }
        static string Name(Request a) { return a.Path.Substring(a.Path.LastIndexOf('/') + 1); }
        Answer Say(Request a,string where,Answer answer) {
            string name = Name(a);
            lock (Asked) Asked.Add(where + " " + (name == Small || name == UpdateSource.AttachedName(Tag,Small) ? "small" : name == Full || name == ProductNames.Portable ? "whole" : name) + (a.Range == null ? "" : "@" + a.Range.Substring(6).TrimEnd('-')));
            return answer;
        }
        internal string All { get { lock (Asked) return String.Join(", ",Asked); } }
        internal string Zips { get { lock (Asked) return String.Join(", ",Asked.Where(x => !x.Contains(" latest") && !x.Contains(Sums) && !x.Contains(List))); } }
        internal UpdateSource Source(bool mirror = true) {
            var source = UpdateSource.Parse(Forge.Prefix + "InternalEXE/coroq",true);
            source.Attachments = Attached;
            if (mirror) source.Mirror = UpdateSource.Parse(Copy.Prefix + "EternalEXE/coroq",true);
            return source;
        }
        internal UpdateStore Lay() {
            string install = Directory.CreateDirectory(Path.Combine(root,"install-" + ++places)).FullName;
            foreach (var pair in old) File.WriteAllBytes(Path.Combine(install,UpdateManifest.Local(pair.Key)),pair.Value);
            return new UpdateStore(Path.Combine(root,"updates-" + places),install);
        }
        internal FeedResult Check(UpdateStore store,bool mirror = true) {
            lock (Asked) Asked.Clear();
            Forge.Forget(); Copy.Forget(); forged = copied = paged = 0;
            return UpdateFeed.Check(new UpdateFeed.Options { Source = Source(mirror), Store = store, Current = Current, Channel = "stable" });
        }
        internal string Said(FeedResult r) { return r.Outcome + ": " + r.Line + " (asked " + All + ")"; }
        internal string Zip(UpdateStore store,string name) { return Path.Combine(store.Folder(Tag),"download",name); }
        internal void Staged(UpdateStore store,FeedResult r,string zips,string what) {
            Need(r.Outcome == UpdateFeed.Staged && r.Fresh && r.Error == null && r.Whole == null && Zips == zips,what + ": " + Said(r) + ", not " + zips);
            foreach (string name in new[]{ "Coroq.exe","coroq-desktop.exe" })
                Need(File.ReadAllBytes(Path.Combine(store.Folder(Tag),"staged",name)).SequenceEqual(Release.Files[name]),what + ": " + name + " is not the one of the release");
            Need(!Directory.Exists(Path.GetDirectoryName(Zip(store,Small))),what + ": something left of the download");
        }
        public void Dispose() { Forge.Dispose(); Copy.Dispose(); }
    }

    internal static void Run(string root) {
        Addresses();
        TimeSpan after = UpdateHttp.BackAfter, slow = UpdateHttp.SlowAfter;
        using (var b = new Pair(root)) {
            try { UpdateHttp.Rests = Enumerable.Repeat(TimeSpan.FromMilliseconds(10),3).ToArray(); Right(b); Refused(b); Cut(b); Wrong(b); Back(b); Attached(b); Waits(b); }
            finally { UpdateHttp.BackAfter = after; UpdateHttp.SlowAfter = slow; UpdateHttp.Rests = new TimeSpan[0]; }
        }
        Console.WriteLine("updateFeed: the archives taken from the copy of the releases first, at addresses made from the version alone, without anything that tells who asks; the versions, the SHA-256 and the lists from the forge alone; " +
            "a copy that refuses, does not answer, sends elsewhere, is cut, too slow or gives another file leaves the forge to go on at the same byte in the same check, and one that answers again takes the download back; " + UpdateSource.MirrorVariable + "=0 keeps to the forge; " +
            "the files of the release's page before that copy, under names no older launcher asks for, from wherever the forge sends in two steps at most, with nothing that tells who asks; a file of theirs that is not the one of the release sends to the copy, then to the forge; " + UpdateSource.AttachedVariable + "=0 leaves them aside");
    }

    static void Addresses() {
        var forge = UpdateSource.Parse(UpdateSource.Default,false); var github = UpdateSource.Parse(ProductNames.Mirror,false);
        forge.Mirror = github;
        string small = "Coroq-9.9.9-from-9.9.8.zip", whole = UpdateFeed.PackageName("9.9.9");
        Func<UpdatePlace[],string> said = places => String.Join(" ",places.Select(p => p.Url.AbsoluteUri));
        Need(said(forge.Packages("v9.9.9",small,true)) == "https://github.com/EternalEXE/coroq/releases/download/updates/" + small + " https://git.gtahub.st/InternalEXE/coroq/raw/branch/downloads/v9.9.9/" + small +
            " https://git.gtahub.st/InternalEXE/coroq/releases/download/v9.9.9/" + small,"where a small archive is: " + said(forge.Packages("v9.9.9",small,true)));
        Need(said(forge.Packages("v9.9.9",whole)) == "https://github.com/EternalEXE/coroq/releases/download/v9.9.9/" + whole + " https://git.gtahub.st/InternalEXE/coroq/raw/branch/downloads/v9.9.9/" + whole +
            " https://git.gtahub.st/InternalEXE/coroq/releases/download/v9.9.9/" + whole,"where the full archive is: " + said(forge.Packages("v9.9.9",whole)));
        Need(forge.Packages("v9.9.9",whole,false,new[]{ "github.com" }).All(p => !p.Mirror && p.Url.Host == "git.gtahub.st"),"the forge alone");
        foreach (string held in new[]{ "https://github.com/EternalEXE/coroq/releases/download/v9.9.9/x.zip","https://release-assets.githubusercontent.com/github-production-release-asset/1/2?sig=3","https://objects.githubusercontent.com/x" })
            Need(github.Serves(new Uri(held)) && !forge.SameOrigin(new Uri(held)) && !forge.Redirect(new Uri(held)),"an address of the copy, and of the copy alone: " + held);
        foreach (string other in new[]{ "http://github.com/x","http://objects.githubusercontent.com/x","https://github.com:444/x","https://objects.githubusercontent.com:444/x","https://me@github.com/x","https://me@objects.githubusercontent.com/x",
            "https://githubusercontent.com/x","https://evilgithubusercontent.com/x","https://objects.githubusercontent.com.example.org/x","https://github.com.example.org/x","https://api.github.com/x","https://git.gtahub.st/InternalEXE/coroq" })
            Need(!github.Serves(new Uri(other)),"not an address of the copy: " + other);
        Need(!forge.Serves(new Uri("https://objects.githubusercontent.com/x")),"the forge sends nobody to the hosts of the copy");
        forge.Attachments = true;
        string page = "https://git.gtahub.st/InternalEXE/coroq/releases/download/v9.9.9/";
        Need(said(forge.Packages("v9.9.9",small,true)).StartsWith(page + "launcher-update-9.9.8-to-9.9.9.zip https://github.com/",StringComparison.Ordinal) && forge.Packages("v9.9.9",small,true).Length == 4,"a small archive on the page: " + said(forge.Packages("v9.9.9",small,true)));
        Need(said(forge.Packages("v9.9.9",whole)).StartsWith(page + "Coroq-windows-x64.zip https://github.com/",StringComparison.Ordinal) && forge.Packages("v9.9.9",whole).Length == 4,"the full archive on the page: " + said(forge.Packages("v9.9.9",whole)));
        var every = forge.Packages("v9.9.9",whole);
        Need(said(forge.Packages("v9.9.9",whole,false,new[]{ every[0].Name })).StartsWith("https://github.com/",StringComparison.Ordinal) && said(forge.Packages("v9.9.9",whole,false,new[]{ "github.com" })).StartsWith(page + "Coroq-windows-x64.zip https://git.gtahub.st/InternalEXE/coroq/raw/",StringComparison.Ordinal),"without a place that gave another file");
        var branch = forge.Packages("v9.9.9",whole,false,every.Select(p => p.Name).ToArray());
        Need(branch.Length == 2 && branch.All(p => !p.Mirror && p.Url.Host == "git.gtahub.st" && p.Url.AbsoluteUri.EndsWith("/" + whole,StringComparison.Ordinal)),"the branch alone");
        foreach (var name in new[]{ new[]{"v1.5.1","1.5.1","1.5.0"}, new[]{"v1.6.0-test.2","1.6.0-test.2","1.5.1"}, new[]{"v1.6.0","1.6.0","1.6.0-test.2"} }) {
            string given = UpdateSource.AttachedName(name[0],UpdateFeed.SmallName(name[1],name[2]));
            Need(given == "launcher-update-" + name[2] + "-to-" + name[1] + ".zip" && !given.EndsWith("-update.zip",StringComparison.Ordinal) && !given.Contains("-from-"),"a name no older launcher asks for: " + given);
        }
        foreach (string held in new[]{ "https://files.example.org/git/InternalEXE/coroq/v9.9.9/1/x.zip","https://files.example.org/x?a=b","https://files.example.org:8443/x","https://git.gtahub.st/attachments/1" }) {
            var url = new Uri(held);
            Need(every[0].Holds(url) && every.Skip(1).All(p => p.Holds(url) == (url.Host == "git.gtahub.st" && p.Of == forge)) && forge.Redirect(url) == (url.Host == "git.gtahub.st"),"where the forge sends for the files of a page, and for them alone: " + held);
        }
        foreach (string other in new[]{ "http://files.example.org/x","http://git.gtahub.st/x","https://me@files.example.org/x","https://me:secret@git.gtahub.st/x","ftp://files.example.org/x","https://localhost/x","https://127.0.0.1/x","https://[::1]/x","https://192.168.1.1/x" })
            Need(!every.Any(p => p.Holds(new Uri(other))),"never asked, whoever sends there: " + other);
        Need(every[0].Hops == 2 && every.Skip(1).All(p => p.Hops == UpdateHttp.Hops),"how many times each place may send elsewhere");

        string source = Environment.GetEnvironmentVariable(UpdateSource.Variable), mirror = Environment.GetEnvironmentVariable(UpdateSource.MirrorVariable), files = Environment.GetEnvironmentVariable(UpdateSource.AttachedVariable);
        bool test = UpdateSource.TestRun;
        try {
            Func<string,string,string> set = (from,copy) => {
                Environment.SetEnvironmentVariable(UpdateSource.Variable,from); Environment.SetEnvironmentVariable(UpdateSource.MirrorVariable,copy);
                var now = UpdateSource.Current;
                return now == null ? "none" : now.Text + " " + (now.Mirror == null ? "alone" : now.Mirror.Text);
            };
            Func<string,string,bool> asks = (from,attached) => { Environment.SetEnvironmentVariable(UpdateSource.AttachedVariable,attached); set(from,null); var now = UpdateSource.Current; return now != null && now.Attachments; };
            string here = "http://127.0.0.1:8080/a/b", there = "http://127.0.0.1:8081/c/d";
            UpdateSource.TestRun = true;
            Need(set(null,null) == "none" && set(null,there) == "none" && set(here,null) == here + " alone" && set(here,there) == here + " " + there && set(here,ProductNames.Mirror) == here + " alone","the copy during the tests: on this PC only");
            Need(!asks(here,null) && !asks(here,"0") && asks(here,"1"),"the files of the page of another forge: only when asked");
            UpdateSource.TestRun = false;
            if (!UpdateSource.ForTests) {
                Need(asks(null,null) && !asks(null,"0") && !asks("https://example.org/a/b",null),"the files of the page, by themselves");
                Need(set(null,null) == ProductNames.Repository + " " + ProductNames.Mirror,"the copy, by itself: " + set(null,null));
                foreach (string off in new[]{ "0","off","http://example.org/a/b","https://example.org/a" }) Need(set(null,off) == ProductNames.Repository + " alone",UpdateSource.MirrorVariable + "=" + off + ": " + set(null,off));
                Need(set("https://example.org/a/b",null) == "https://example.org/a/b alone" && set("https://example.org/a/b","https://example.org/c/d") == "https://example.org/a/b https://example.org/c/d","another source, and a copy of its own");
            }
        } finally {
            UpdateSource.TestRun = test;
            Environment.SetEnvironmentVariable(UpdateSource.Variable,source); Environment.SetEnvironmentVariable(UpdateSource.MirrorVariable,mirror); Environment.SetEnvironmentVariable(UpdateSource.AttachedVariable,files);
        }
    }

    static void Right(Pair b) {
        var store = b.Lay();
        var r = b.Check(store);
        b.Staged(store,r,"copy small","a small archive from the copy");
        Need(b.All == "forge latest, forge " + Sums + ", forge " + List + ", copy small" && !r.Line.Contains("left aside"),"what the forge and its copy are asked: " + b.Said(r));
        var asked = b.Copy.Seen.Single();
        Need(!asked.Private && asked.Agent == "Coroq/" + Product.Version && asked.Query == "" && asked.IfNoneMatch == null,"what the copy is told: " + asked.Agent + " " + asked.Query);
        Environment.SetEnvironmentVariable(UpdateFeed.SmallSwitch,"0");
        try {
            store = b.Lay();
            b.Copied = n => n == 0 ? Answer.Moved(b.Copy.Prefix + "files/7") : null;
            b.Staged(store,b.Check(store),"copy whole, copy 7","the full archive from the copy, which sends to its own files");
        } finally { Environment.SetEnvironmentVariable(UpdateFeed.SmallSwitch,null); b.Copied = null; }
        store = b.Lay();
        b.Staged(store,b.Check(store,false),"forge small","no copy");
    }
    static void Refused(Pair b) {
        foreach (int status in new[]{ 400,403,404,416,429,451,500,503 }) {
            var store = b.Lay();
            b.Copied = n => Status(status);
            var r = b.Check(store);
            b.Staged(store,r,"copy small, forge small","a copy that answers HTTP " + status);
            Need(r.Line.EndsWith("; 127.0.0.1 (HTTP " + status + ") was left aside",StringComparison.Ordinal),"a copy that answers HTTP " + status + ", said: " + r.Line);
        }
        foreach (string to in new[]{ b.Forge.Prefix + "x.zip","http://localhost:" + b.Copy.Port + "/files/7" }) {
            var store = b.Lay();
            b.Copied = n => Answer.Moved(to);
            b.Staged(store,b.Check(store),"copy small, forge small","a copy that sends to " + to);
        }
        var later = b.Lay();
        b.Copied = n => Closed();
        var said = b.Check(later);
        Need(said.Outcome == UpdateFeed.Staged && said.Whole == null && b.Asked.Contains("copy small") && b.Asked.Last() == "forge small" && !Directory.Exists(Path.GetDirectoryName(b.Zip(later,b.Small))),"a copy that does not answer: " + b.Said(said));
        b.Forged = n => Status(503);
        later = b.Lay();
        said = b.Check(later);
        Need(said.Outcome == UpdateFeed.Unreachable && said.Cause == UpdateFeed.Crowded && said.Version == b.Newer && later.Load() == null && said.Line.Contains("(HTTP 503); the next check resumes it; 127.0.0.1 (") &&
            said.Line.EndsWith(") was left aside",StringComparison.Ordinal),"neither the copy nor the forge: " + b.Said(said));
        b.Copied = b.Forged = n => Status(404);
        later = b.Lay();
        said = b.Check(later);
        Need(said.Outcome == UpdateFeed.Absent && later.Load() == null && b.Zips == "copy small, forge small, forge small, copy whole, forge whole, forge whole" && said.Line.Contains(" on its page; 127.0.0.1 (HTTP 404) was left aside"),
            "neither the copy nor the forge has the archives: " + b.Said(said));
        b.Copied = b.Forged = null;
    }
    static Answer Closed() { return new Answer { Body = new byte[1], Cut = 0 }; }
    static Answer Short(byte[] body,int bytes) { var a = Answer.Bytes(body); a.Cut = bytes; return a; }
    static void Cut(Pair b) {
        const int much = 2 << 20, little = 300000;
        var store = b.Lay();
        b.Copied = n => n == 0 ? Short(b.Changes,much) : Status(404);
        b.Staged(store,b.Check(store),"copy small, copy small@" + much + ", forge small@" + much,"a copy cut halfway, then gone");
        store = b.Lay();
        b.Copied = n => n == 0 ? Short(b.Changes,much) : null;
        b.Staged(store,b.Check(store),"copy small, copy small@" + much,"a copy cut halfway");
        store = b.Lay();
        b.Copied = n => Short(b.Changes,little);
        b.Staged(store,b.Check(store),"copy small, forge small@" + little,"a copy that gives little");
        store = b.Lay();
        b.Copied = n => Status(404); b.Forged = n => Short(b.Changes,little);
        UpdateHttp.Rests = new TimeSpan[0];
        var r = b.Check(store);
        Need(r.Outcome == UpdateFeed.Unreachable && r.Have == little && b.Zips == "copy small, forge small","a forge cut, without its copy: " + b.Said(r));
        UpdateHttp.Rests = Enumerable.Repeat(TimeSpan.FromMilliseconds(10),3).ToArray();
        b.Copied = b.Forged = null;
        b.Staged(store,b.Check(store),"copy small@" + little,"what the forge began, gone on with by the copy");
        store = b.Lay();
        b.Copied = n => n == 0 ? Short(b.Changes,much) : n == 1 ? Status(500) : null; b.Forged = n => Status(500);
        b.Staged(store,b.Check(store),"copy small, copy small@" + much + ", forge small@" + much + ", copy small@" + much,"nobody answers for a moment: the copy is asked again");
        store = b.Lay();
        b.Copied = n => n == 0 ? Short(b.Changes,much) : new Answer { Body = Text("<html>"), Type = "text/html" }; b.Forged = null;
        b.Staged(store,b.Check(store),"copy small, copy small@" + much + ", forge small@" + much,"a copy that answers with a page: what is here is kept");
        b.Copied = null;
    }
    static void Wrong(Pair b) {
        var other = b.Changes.ToArray(); other[other.Length / 2] ^= 1;
        var store = b.Lay();
        b.Copied = n => Answer.Bytes(other);
        b.Staged(store,b.Check(store),"copy small, forge small","a copy with another file");
        store = b.Lay();
        Directory.CreateDirectory(Path.GetDirectoryName(b.Zip(store,b.Small)));
        File.WriteAllBytes(b.Zip(store,b.Small) + ".part",b.Changes.Take(5000).ToArray());
        b.Staged(store,b.Check(store),"copy small@5000, copy small, forge small","a copy with another file, asked for the rest of what is here");
        store = b.Lay();
        b.Forged = n => Short(b.Changes,300000);
        UpdateHttp.Rests = new TimeSpan[0];
        var r = b.Check(store);
        Need(r.Outcome == UpdateFeed.Unreachable && r.Have == 300000 && b.Zips == "copy small, forge small","a copy with another file, then a forge that is cut: " + b.Said(r));
        b.Forged = null;
        b.Staged(store,b.Check(store),"forge small@300000","a copy with another file is not asked again");
        b.Copied = null;
        UpdateHttp.Rests = Enumerable.Repeat(TimeSpan.FromMilliseconds(10),3).ToArray();
    }
    static void Attached(Pair b) {
        const int much = 2 << 20, little = 300000;
        b.Attached = true;
        var store = b.Lay();
        var r = b.Check(store);
        b.Staged(store,r,"page small","a small archive from the page of the release");
        Need(!r.Line.Contains("left aside") && r.Line.Contains(", the release's page)") && b.Forge.Seen.All(a => !a.Private && a.Query == "" && a.Agent == "Coroq/" + Product.Version),"what the page is told: " + b.Said(r));
        b.Paged = n => n == 0 ? Answer.Moved(b.Forge.Prefix + "files/8") : null;
        b.Staged(store = b.Lay(),b.Check(store),"page small, page 8","a page that sends to the files of the forge");
        b.Paged = n => Answer.Moved(b.Copy.Prefix + "files/9");
        b.Staged(store = b.Lay(),r = b.Check(store),"page small, copy 9","a page that sends to another site");
        Need(!r.Line.Contains("left aside") && b.Copy.Seen.All(a => !a.Private && a.Query == "" && a.IfNoneMatch == null && a.Agent == "Coroq/" + Product.Version),"what the other site is told: " + b.Said(r));
        b.Paged = n => n == 0 ? Answer.Moved(b.Copy.Prefix + "files/10") : null;
        b.Staged(store = b.Lay(),b.Check(store),"page small, copy 10, page 8","a page that sends elsewhere in two steps");
        b.Paged = n => Answer.Moved(b.Copy.Prefix + (n == 0 ? "files/10" : "files/9"));
        b.Staged(store = b.Lay(),r = b.Check(store),"page small, copy 10, page 8, copy small","a page that sends elsewhere in three steps");
        Need(r.Line.EndsWith("; the release's page (redirect, redirect) was left aside",StringComparison.Ordinal),"a page that sends elsewhere in three steps, said: " + r.Line);
        foreach (string to in new[]{ "https://files.example.org/x.zip","http://files.example.org/x.zip","http://me@127.0.0.1:" + b.Copy.Port + "/files/9",b.Forge.Prefix + "user/login" }) {
            b.Paged = n => Answer.Moved(to);
            b.Staged(store = b.Lay(),b.Check(store),"page small, copy small","a page that sends to " + to);
        }
        foreach (int status in new[]{ 403,404,500 }) {
            b.Paged = n => Status(status);
            b.Staged(store = b.Lay(),r = b.Check(store),"page small, copy small","a page that answers HTTP " + status);
            Need(r.Line.EndsWith("; the release's page (HTTP " + status + ") was left aside",StringComparison.Ordinal),"a page that answers HTTP " + status + ", said: " + r.Line);
        }
        b.Paged = n => Status(404); b.Copied = n => Status(503);
        b.Staged(store = b.Lay(),r = b.Check(store),"page small, copy small, forge small","neither the page nor the copy");
        Need(r.Line.EndsWith("; the release's page (HTTP 404) and 127.0.0.1 (HTTP 503) were left aside",StringComparison.Ordinal),"neither the page nor the copy, said: " + r.Line);
        b.Staged(store = b.Lay(),b.Check(store,false),"page small, forge small","no page and no copy");
        b.Copied = null;
        b.Paged = n => n == 0 ? Short(b.Changes,much) : null;
        b.Staged(store = b.Lay(),b.Check(store),"page small, page small@" + much,"a page cut halfway");
        b.Paged = n => n == 0 ? Short(b.Changes,much) : Status(404);
        b.Staged(store = b.Lay(),b.Check(store),"page small, page small@" + much + ", copy small@" + much,"a page cut halfway, then gone");
        b.Paged = n => Short(b.Changes,little);
        b.Staged(store = b.Lay(),b.Check(store),"page small, copy small@" + little,"a page that gives little");
        var other = b.Changes.ToArray(); other[other.Length / 2] ^= 1;
        b.Paged = n => Answer.Bytes(other);
        b.Staged(store = b.Lay(),r = b.Check(store),"page small, copy small","a page with another file");
        Need(r.Line.EndsWith("; the release's page (another file) was left aside",StringComparison.Ordinal),"a page with another file, said: " + r.Line);
        b.Copied = n => Answer.Bytes(other);
        b.Staged(store = b.Lay(),r = b.Check(store),"page small, copy small, forge small","a page and a copy with another file");
        Need(r.Line.EndsWith("; the release's page (another file) and 127.0.0.1 (another file) were left aside",StringComparison.Ordinal),"a page and a copy with another file, said: " + r.Line);
        b.Copied = n => Status(503); b.Forged = n => Short(b.Changes,little);
        UpdateHttp.Rests = new TimeSpan[0];
        r = b.Check(store = b.Lay());
        Need(r.Outcome == UpdateFeed.Unreachable && r.Have == little && b.Zips == "page small, copy small, forge small" && r.Line.EndsWith("; the release's page (another file) and 127.0.0.1 (HTTP 503) were left aside",StringComparison.Ordinal),"a page with another file, then a forge that is cut: " + b.Said(r));
        UpdateHttp.Rests = Enumerable.Repeat(TimeSpan.FromMilliseconds(10),3).ToArray();
        b.Copied = b.Forged = null;
        b.Staged(store,b.Check(store),"copy small@" + little,"a page with another file is not asked again");
        Environment.SetEnvironmentVariable(UpdateFeed.SmallSwitch,"0");
        try { b.Paged = null; b.Staged(store = b.Lay(),b.Check(store),"page whole","the full archive from the page of the release"); }
        finally { Environment.SetEnvironmentVariable(UpdateFeed.SmallSwitch,null); }
        UpdateHttp.BackAfter = TimeSpan.FromMilliseconds(100);
        b.Forged = n => { var a = Answer.Bytes(b.Changes); a.Pace = 60; return a; };
        b.Paged = n => Status(404); b.Copied = n => n == 0 ? Status(404) : null;
        r = b.Check(store = b.Lay());
        Need(b.Zips.StartsWith("page small, copy small, forge small, page small@0, copy small@0, page small@",StringComparison.Ordinal) && b.Zips.Split(',').Length == 7 && b.Asked.Last().StartsWith("copy small@",StringComparison.Ordinal),"a copy that comes later, without the page: " + b.Said(r));
        b.Staged(store,r,b.Zips,"a copy that comes later, without the page");
        b.Forged = b.Copied = b.Paged = null;
        b.Attached = false;
    }
    static void Waits(Pair b) {
        b.Copied = n => { var a = Status(429); a.RetryAfter = "3600"; return a; };
        for (int turn = 0; turn < 2; turn++) {
            var store = b.Lay();
            var r = b.Check(store);
            b.Staged(store,r,turn == 0 ? "copy small, forge small" : "forge small","a copy that asks to wait, turn " + turn);
            Need(r.Line.Contains("127.0.0.1 (HTTP 429, not to be asked before "),"a copy that asks to wait, said: " + r.Line);
        }
        b.Copied = null;
    }
    static void Back(Pair b) {
        UpdateHttp.BackAfter = TimeSpan.FromMilliseconds(100);
        b.Forged = n => { var a = Answer.Bytes(b.Changes); a.Pace = 60; return a; };
        var store = b.Lay();
        b.Copied = n => n < 2 ? Status(404) : null;
        var r = b.Check(store);
        var asked = b.Zips.Split(new[]{ ", " },StringSplitOptions.None);
        Need(asked.Length == 5 && String.Join(", ",asked.Take(4)) == "copy small, forge small, copy small@0, copy small@0" && asked[4].StartsWith("copy small@",StringComparison.Ordinal) && Int64.Parse(asked[4].Substring(11),CultureInfo.InvariantCulture) > 0,
            "a copy that comes later: " + b.Said(r));
        b.Staged(store,r,b.Zips,"a copy that comes later");
        store = b.Lay();
        b.Copied = n => n % 2 == 0 ? Status(404) : Answer.Bytes(b.Changes.Take(900000).ToArray());
        r = b.Check(store);
        Need(b.Zips.StartsWith("copy small, forge small, copy small@0",StringComparison.Ordinal) && !b.Asked.Any(x => x.StartsWith("copy small@",StringComparison.Ordinal) && x != "copy small@0"),"a copy of another size: " + b.Said(r));
        b.Staged(store,r,b.Zips,"a copy of another size");
        b.Forged = null;
        UpdateHttp.BackAfter = TimeSpan.FromMinutes(2); UpdateHttp.SlowAfter = TimeSpan.FromMilliseconds(100);
        store = b.Lay();
        b.Copied = n => { var a = Answer.Bytes(b.Changes); a.Pace = 60; return a; };
        r = b.Check(store);
        asked = b.Zips.Split(new[]{ ", " },StringSplitOptions.None);
        Need(asked.Length == 2 && asked[0] == "copy small" && asked[1].StartsWith("forge small@",StringComparison.Ordinal) && r.Line.Contains("; 127.0.0.1 (slow, "),"a slow copy: " + b.Said(r));
        b.Staged(store,r,b.Zips,"a slow copy");
        b.Copied = null;
    }
}
}
