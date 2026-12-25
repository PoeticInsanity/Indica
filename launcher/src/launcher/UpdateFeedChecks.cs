// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Net;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Windows;

namespace Coroq {
internal static class UpdateFeedChecks {
    const string Suite = "updateFeed";
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException(Suite + ": " + what); }

    internal sealed class Request {
        internal string Path, Query, Range, IfNoneMatch, Agent;
        internal bool Private;
    }
    internal sealed class Answer {
        internal int Status = 200;
        internal byte[] Body;
        internal string Type = "application/json", Location, ETag, RetryAfter;
        internal bool Ranges, Chunked;
        internal int Cut = -1, Pace;
        internal static Answer Missing() {
            return new Answer { Status = 404, Body = Encoding.UTF8.GetBytes("{\"message\":\"The target couldn't be found.\",\"url\":\"\",\"errors\":[]}") };
        }
        internal static Answer Json(string text) { return new Answer { Body = Encoding.UTF8.GetBytes(text) }; }
        internal static Answer Bytes(byte[] bytes) { return new Answer { Body = bytes, Type = "application/octet-stream", Ranges = true }; }
        internal static Answer Moved(string to) { return new Answer { Status = 302, Location = to, Body = new byte[0], Type = "text/plain" }; }
    }

    internal sealed class Server : IDisposable {
        readonly HttpListener listener;
        readonly Func<Request,Answer> route;
        readonly List<Request> seen = new List<Request>();
        internal readonly int Port;
        internal readonly string Prefix;
        static readonly Random random = new Random();
        internal List<Request> Seen { get { lock (seen) return seen.ToList(); } }
        internal Server(Func<Request,Answer> route) {
            this.route = route;
            for (int attempt = 0; listener == null; attempt++) {
                int port = random.Next(20000,60000);
                var candidate = new HttpListener();
                candidate.Prefixes.Add("http://127.0.0.1:" + port.ToString(CultureInfo.InvariantCulture) + "/");
                try { candidate.Start(); listener = candidate; Port = port; }
                catch (HttpListenerException) { candidate.Close(); if (attempt > 40) throw; }
            }
            Prefix = "http://127.0.0.1:" + Port.ToString(CultureInfo.InvariantCulture) + "/";
            new Thread(Serve) { IsBackground = true, Name = "update test server" }.Start();
        }
        internal bool Holds(Uri url) { return url != null && url.Scheme == Uri.UriSchemeHttp && url.Host == "127.0.0.1" && url.Port == Port; }
        internal void Forget() { lock (seen) seen.Clear(); }
        void Serve() {
            while (true) {
                HttpListenerContext context;
                try { context = listener.GetContext(); }
                catch (Exception e) { if (e is OutOfMemoryException) throw; return; }
                new Thread(() => {
                    try { Handle(context); }
                    catch (Exception e) { if (e is OutOfMemoryException) throw; try { context.Response.Abort(); } catch (Exception) {} }
                }) { IsBackground = true, Name = "update test answer" }.Start();
            }
        }
        void Handle(HttpListenerContext context) {
            var asked = new Request { Path = context.Request.Url.AbsolutePath, Query = context.Request.Url.Query, Range = context.Request.Headers["Range"],
                IfNoneMatch = context.Request.Headers["If-None-Match"], Agent = context.Request.UserAgent,
                Private = context.Request.Headers["Authorization"] != null || context.Request.Headers["Cookie"] != null || context.Request.Headers["Referer"] != null };
            lock (seen) seen.Add(asked);
            var answer = route(asked) ?? Answer.Missing();
            var response = context.Response;
            byte[] body = answer.Body ?? new byte[0];
            int status = answer.Status;
            if (answer.Ranges && asked.Range != null && status == 200) {
                var m = Regex.Match(asked.Range,@"\Abytes=([0-9]+)-\z");
                long from = m.Success ? Int64.Parse(m.Groups[1].Value,CultureInfo.InvariantCulture) : -1;
                if (from >= 0 && from < body.Length) {
                    response.AddHeader("Content-Range","bytes " + from.ToString(CultureInfo.InvariantCulture) + "-" + (body.Length - 1).ToString(CultureInfo.InvariantCulture) + "/" +
                        body.Length.ToString(CultureInfo.InvariantCulture));
                    body = body.Skip((int)from).ToArray();
                    status = 206;
                } else { status = 416; body = new byte[0]; }
            }
            response.StatusCode = status;
            if (answer.Location != null) response.AddHeader("Location",answer.Location);
            if (answer.ETag != null) response.AddHeader("ETag",answer.ETag);
            if (answer.RetryAfter != null) response.AddHeader("Retry-After",answer.RetryAfter);
            response.ContentType = answer.Type;
            if (answer.Chunked) response.SendChunked = true; else response.ContentLength64 = status == 304 ? 0 : body.Length;
            if (answer.Cut >= 0) {
                if (answer.Cut > 0) { response.OutputStream.Write(body,0,Math.Min(answer.Cut,body.Length)); response.OutputStream.Flush(); Thread.Sleep(200); }
                response.Abort();
                return;
            }
            int piece = answer.Pace > 0 ? 65536 : Math.Max(1,body.Length);
            for (int at = 0; status != 304 && at < body.Length; at += piece) {
                response.OutputStream.Write(body,at,Math.Min(piece,body.Length - at));
                if (answer.Pace > 0) { response.OutputStream.Flush(); Thread.Sleep(answer.Pace); }
            }
            response.Close();
        }
        public void Dispose() { try { listener.Close(); } catch (ObjectDisposedException) {} }
    }

    internal sealed class Saved : IDisposable {
        readonly string root = Updater.RootForTests;
        readonly Dictionary<string,string> variables = new Dictionary<string,string>(StringComparer.Ordinal);
        readonly Func<UpdateStore,string,bool> helper = UpdateFeed.HelperProbe;
        readonly TimeSpan[] rests = UpdateHttp.Rests;
        internal Saved() {
            UpdateHttp.Rests = new TimeSpan[0];
            foreach (string n in new[]{ UpdateSource.Variable,UpdateSource.MirrorVariable,UpdateSource.AttachedVariable,UpdateFeed.Switch,UpdateFeed.SmallSwitch,"COROQ_UPDATE_ISOLATION",KeptVersion.Switch })
                variables[n] = Environment.GetEnvironmentVariable(n);
        }
        public void Dispose() {
            Updater.RootForTests = root; UpdateFeed.HelperProbe = helper; UpdateHttp.Rests = rests;
            foreach (var pair in variables) Environment.SetEnvironmentVariable(pair.Key,pair.Value);
        }
    }

    internal sealed class Published {
        internal string Version, Tag;
        internal bool Pre;
        internal Dictionary<string,byte[]> Files;
        internal readonly Dictionary<string,byte[]> Beside = new Dictionary<string,byte[]>(StringComparer.Ordinal);
        internal byte[] Zip;
        internal string Sums;
        internal string PackageName { get { return UpdateFeed.PackageName(Version); } }
        internal string Folder { get { return "/InternalEXE/coroq/raw/branch/" + UpdateSource.Branch + "/" + Tag + "/"; } }
    }
    internal static string Sha(byte[] bytes) {
        using (var sha = System.Security.Cryptography.SHA256.Create()) return BitConverter.ToString(sha.ComputeHash(bytes)).Replace("-","").ToLowerInvariant();
    }
    internal static byte[] ZipOf(Dictionary<string,byte[]> files) {
        using (var memory = new MemoryStream()) {
            using (var zip = new ZipArchive(memory,ZipArchiveMode.Create,true))
                foreach (var pair in files) {
                    var entry = zip.CreateEntry(pair.Key,CompressionLevel.Optimal);
                    using (var s = entry.Open()) s.Write(pair.Value,0,pair.Value.Length);
                }
            return memory.ToArray();
        }
    }
    internal static Published Make(Published r) {
        if (r.Tag == null) r.Tag = "v" + r.Version;
        r.Zip = ZipOf(r.Files);
        if (r.Sums == null) r.Sums = Sha(Encoding.UTF8.GetBytes("setup " + r.Version)) + "  CoroqSetup-" + r.Version + ".exe\n" + Sha(r.Zip) + "  " + r.PackageName + "\n";
        return r;
    }
    internal static Published Add(Published r,string name,byte[] body,string sha = null) {
        r.Beside[name] = body;
        r.Sums += (sha ?? Sha(body)) + "  " + name + "\n";
        return r;
    }
    internal static Dictionary<string,byte[]> Since(Dictionary<string,byte[]> files,Dictionary<string,byte[]> old) {
        return files.Where(f => f.Key == UpdateManifest.FileList || !old.ContainsKey(f.Key) || !old[f.Key].SequenceEqual(f.Value)).ToDictionary(f => f.Key,f => f.Value,StringComparer.Ordinal);
    }
    internal static Published Small(Published r,string from,Dictionary<string,byte[]> old) {
        return Add(Add(r,UpdateFeed.SmallName(r.Version,from),ZipOf(Since(r.Files,old))),UpdateManifest.FileList,r.Files[UpdateManifest.FileList]);
    }
    internal static string ReleaseJson(Server server,Published r,bool elsewhere = false) {
        string repo = server.Prefix + "InternalEXE/coroq/";
        var assets = new List<object>();
        if (elsewhere) {
            string other = "http://localhost:" + server.Port.ToString(CultureInfo.InvariantCulture) + "/";
            assets.Add(new Dictionary<string,object> { {"id",1}, {"name",UpdateFeed.SumsName}, {"size",40}, {"browser_download_url",server.Prefix + "attachments/sums"}, {"type","attachment"} });
            assets.Add(new Dictionary<string,object> { {"id",2}, {"name",r.PackageName}, {"size",r.Zip.Length}, {"browser_download_url",other + "elsewhere/" + r.PackageName}, {"type","external"} });
            assets.Add(new Dictionary<string,object> { {"id",3}, {"name","coroq-update.json"}, {"size",10}, {"browser_download_url",repo + "releases/download/" + r.Tag + "/coroq-update.json"}, {"type","attachment"} });
        } else {
            foreach (string name in new[]{ UpdateFeed.SumsName,r.PackageName })
                assets.Add(new Dictionary<string,object> { {"id",assets.Count + 1}, {"name",name}, {"size",0},
                    {"browser_download_url",repo + "raw/branch/" + UpdateSource.Branch + "/" + r.Tag + "/" + name}, {"type","external"} });
        }
        string body = elsewhere ? "Download " + server.Prefix + "attachments/" + r.PackageName + " and check " + server.Prefix + "attachments/sums" : "Coroq " + r.Version;
        return Files.Json.Serialize(new Dictionary<string,object> { {"id",7}, {"tag_name",r.Tag}, {"name","Coroq " + r.Version}, {"body",body}, {"draft",false},
            {"prerelease",r.Pre}, {"assets",assets} });
    }
    internal static Answer Serve(Request asked,IEnumerable<Published> releases,Func<Published,string,Answer> own = null) {
        foreach (var r in releases) {
            Answer mine = own == null ? null : own(r,asked.Path);
            if (mine != null) return mine;
            if (asked.Path == r.Folder + UpdateFeed.SumsName) return new Answer { Body = Encoding.UTF8.GetBytes(r.Sums), Type = "text/plain" };
            if (asked.Path == r.Folder + r.PackageName) return Answer.Bytes(r.Zip);
            foreach (var file in r.Beside) if (asked.Path == r.Folder + file.Key) return Answer.Bytes(file.Value);
        }
        return null;
    }

    sealed class Fixture {
        internal string Root, Install, Updates;
        internal UpdateStore Store;
        internal UpdateSource Source;
        internal string Current = Product.Version;
        internal Dictionary<string,byte[]> Old;
    }
    static Dictionary<string,byte[]> Tree(string version,bool newer) {
        var files = new Dictionary<string,byte[]>(StringComparer.Ordinal) {
            {"Coroq.exe",Encoding.UTF8.GetBytes("main " + version)},
            {"coroq-desktop.exe",Encoding.UTF8.GetBytes("desktop " + version + new string('d',70000))},
            {"same.dll",Encoding.UTF8.GetBytes("unchanged library")} };
        if (newer) files["native/new.dll"] = Encoding.UTF8.GetBytes("added in " + version);
        else {
            files["old-only.txt"] = Encoding.UTF8.GetBytes("left by " + version);
            files[ProductNames.Setup] = Encoding.UTF8.GetBytes("setup " + version);
        }
        return Listed(files,newer);
    }
    internal static Dictionary<string,byte[]> Launchers(string version) {
        return new Dictionary<string,byte[]>(StringComparer.Ordinal) { {"Coroq.exe",Encoding.UTF8.GetBytes("main " + version)}, {"coroq-desktop.exe",Encoding.UTF8.GetBytes("desktop " + version)} };
    }
    internal static Dictionary<string,byte[]> Listed(Dictionary<string,byte[]> files,bool hashes) {
        var names = files.Keys.Where(k => k != UpdateManifest.FileList).OrderBy(k => k,StringComparer.Ordinal).ToList();
        string sums = !hashes ? "" : "\"sha256\":{" + String.Join(",",names.Select(n => "\"" + n + "\":\"" + Sha(files[n]) + "\"")) + "},";
        files[UpdateManifest.FileList] = Encoding.UTF8.GetBytes("{\"format\":1," + sums + "\"files\":[" + String.Join(",",names.Concat(new[]{UpdateManifest.FileList}).Select(n => "\"" + n + "\"")) + "]}");
        return files;
    }
    static Fixture Prepare(string root,string name,Server server) {
        var f = new Fixture { Root = Path.Combine(root,name) };
        f.Install = Directory.CreateDirectory(Path.Combine(f.Root,"install")).FullName;
        f.Updates = Path.Combine(f.Root,"updates");
        Updater.RootForTests = f.Updates;
        f.Store = new UpdateStore(f.Updates,f.Install);
        f.Source = UpdateSource.Parse(server.Prefix + "InternalEXE/coroq",true);
        f.Old = Tree(f.Current,false);
        foreach (var pair in f.Old) {
            string file = Path.Combine(f.Install,UpdateManifest.Local(pair.Key));
            Directory.CreateDirectory(Path.GetDirectoryName(file));
            File.WriteAllBytes(file,pair.Value);
        }
        return f;
    }
    static FeedResult Check(Fixture f,string channel = "stable",bool manual = false,long most = UpdateFeed.MostPackage) {
        return UpdateFeed.Check(new UpdateFeed.Options { Source = f.Source, Store = f.Store, Current = f.Current, Channel = channel, Manual = manual, Most = most });
    }
    internal static string Newer(string current,int step = 1) {
        var n = ReleaseNumber.Parse(current);
        return (n.Core.Major + step).ToString(CultureInfo.InvariantCulture) + ".0.0";
    }
    static string Said(FeedResult r) { return r == null ? "no result" : r.Outcome + " " + (r.Version ?? "-") + ": " + r.Line; }
    static bool Zips(Server server) { return server.Seen.Any(s => s.Path.EndsWith(".zip",StringComparison.Ordinal)); }

    internal static void Run(string root) {
        using (new Saved()) {
            Environment.SetEnvironmentVariable(UpdateFeed.Switch,null);
            Environment.SetEnvironmentVariable(UpdateFeed.SmallSwitch,null);
            Environment.SetEnvironmentVariable("COROQ_UPDATE_ISOLATION",null);
            Sources();
            Channels();
            Checksums();
            string current = Product.Version, newer = Newer(current), older = "0.1.0";
            var releases = new List<Published>();
            Func<Published,string,Answer> own = null;
            Answer latest = null;
            using (var server = new Server(asked => {
                if (asked.Path == "/api/v1/repos/InternalEXE/coroq/releases/latest") return latest;
                return Serve(asked,releases,own);
            })) {
                serverOf = server;
                var f = Prepare(root,"feed-a",server);
                f.Current = current;

                latest = Answer.Missing();
                var r = Check(f);
                Need(r.Outcome == UpdateFeed.Unreachable && r.Error == null && r.Line.Contains("HTTP 404") && server.Seen.Count == 1,
                    "a 404 (the private repository) taken as no update reachable, quietly: " + Said(r));
                Need(server.Seen.All(s => !s.Private && s.Agent == "Coroq/" + Product.Version && s.Path.StartsWith("/api/v1/repos/InternalEXE/coroq/releases/latest",StringComparison.Ordinal)),
                    "the check: one GET of releases/latest, no credential or cookie, Coroq's name only as its agent");

                var old = Make(new Published { Version = older, Files = Tree(older,true) });
                releases.Clear(); releases.Add(old);
                latest = Answer.Json(ReleaseJson(server,old));
                server.Forget();
                r = Check(f);
                Need(r.Outcome == UpdateFeed.Current && server.Seen.Count == 1,"an older release ignored without downloading anything: " + Said(r) + " (" + server.Seen.Count + " requests)");
                var same = Make(new Published { Version = current, Files = Tree(current,true) });
                releases.Clear(); releases.Add(same);
                latest = Answer.Json(ReleaseJson(server,same));
                server.Forget();
                r = Check(f);
                Need(r.Outcome == UpdateFeed.Current && server.Seen.Count == 1,"the installed version itself ignored: " + Said(r));

                foreach (string tag in new[]{ "v" + newer + "-rc1", "V" + newer, newer, "v" + newer + "+build.1", "v" + newer + "-Beta.1", "v" + newer + ".0", "release-" + newer,
                    "v0" + newer, "v" + newer + "\n", "v" + newer + "-beta." }) {
                    var odd = Make(new Published { Version = newer, Tag = tag, Files = Tree(newer,true) });
                    releases.Clear(); releases.Add(odd);
                    latest = Answer.Json(ReleaseJson(server,odd));
                    server.Forget();
                    r = Check(f);
                    Need(r.Outcome == UpdateFeed.Current && server.Seen.Count == 1 && f.Store.Load() == null,"a tag outside vX.Y.Z(-word.N) ignored (" + tag.Trim() + "): " + Said(r));
                }

                Func<Request,Answer> conditional = asked => asked.IfNoneMatch == "\"feed-1\"" ? new Answer { Status = 304, Body = new byte[0] } :
                    new Answer { Body = Encoding.UTF8.GetBytes(ReleaseJson(server,old)), ETag = "\"feed-1\"" };
                using (var second = new Server(asked => asked.Path.EndsWith("/releases/latest",StringComparison.Ordinal) ? conditional(asked) : null)) {
                    var g = Prepare(root,"feed-etag",second);
                    second.Forget();
                    var first = UpdateFeed.Check(new UpdateFeed.Options { Source = g.Source, Store = g.Store, Current = current, Channel = "stable" });
                    var again = UpdateFeed.Check(new UpdateFeed.Options { Source = g.Source, Store = g.Store, Current = current, Channel = "stable" });
                    Need(first.Outcome == UpdateFeed.Current && again.Outcome == UpdateFeed.Current && second.Seen.Count == 2 && second.Seen[0].IfNoneMatch == null &&
                        second.Seen[1].IfNoneMatch == "\"feed-1\"" && again.Line.Contains("not modified"),"a known ETag sent back, 304 taken as up to date: " + Said(again));
                }

                var good = Make(new Published { Version = newer, Files = Tree(newer,true) });
                releases.Clear(); releases.Add(good);
                latest = Answer.Json(ReleaseJson(server,good));
                own = (rel,path) => path == rel.Folder + UpdateFeed.SumsName ? Answer.Missing() : null;
                server.Forget();
                r = Check(f);
                Need(r.Outcome == UpdateFeed.Absent && r.Error == null && f.Store.Load() == null && !Zips(server),
                    "a release whose " + UpdateFeed.SumsName + " is not on the downloads branch: nothing downloaded, quietly: " + Said(r));

                var unlisted = Make(new Published { Version = newer, Files = Tree(newer,true), Sums = Sha(new byte[]{1}) + "  CoroqSetup-" + newer + ".exe\n" });
                releases.Clear(); releases.Add(unlisted);
                own = null;
                server.Forget();
                r = Check(f);
                Need(r.Outcome == UpdateFeed.Refused && r.Error is Problem && r.Error.Message == "updateUntrusted" && f.Store.Load() == null && !Zips(server),
                    "no " + UpdateFeed.SumsName + " entry for the package: refused before any download: " + Said(r));
                foreach (string sums in new[]{ good.Sums + good.Sums.Split('\n')[1] + "\n", "not a checksum line\n" + good.Sums, good.Sums.Replace("  ","\t") }) {
                    var odd = Make(new Published { Version = newer, Files = Tree(newer,true), Sums = sums });
                    releases.Clear(); releases.Add(odd);
                    server.Forget();
                    r = Check(f);
                    Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == "updateUntrusted" && !Zips(server),"a " + UpdateFeed.SumsName + " given twice or with a malformed line refused: " + Said(r));
                }

                var forged = Make(new Published { Version = newer, Files = Tree(newer,true) });
                forged.Sums = forged.Sums.Replace(Sha(forged.Zip),Sha(forged.Zip.Concat(new byte[]{0}).ToArray()));
                releases.Clear(); releases.Add(forged);
                server.Forget();
                r = Check(f);
                Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == "updateUntrusted" && f.Store.Load() == null && Zips(server) &&
                    !File.Exists(Path.Combine(f.Store.Folder(forged.Tag),"download",forged.PackageName)),"a package whose SHA-256 differs from " + UpdateFeed.SumsName + ": refused and deleted: " + Said(r));
                Settled(f,server,"updateUntrusted");

                var bad = new Dictionary<string,byte[]>(Tree(newer,true),StringComparer.Ordinal);
                bad["extra.dll"] = Encoding.UTF8.GetBytes("not in the list");
                var extra = Make(new Published { Version = newer, Files = bad });
                releases.Clear(); releases.Add(extra);
                r = Check(f);
                Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == "updatePackage" && f.Store.Load() == null,"a package holding a file its " + UpdateManifest.FileList + " does not list: refused: " + Said(r));
                Need(!Directory.Exists(Path.Combine(f.Store.Folder(extra.Tag),"staged")) && !File.Exists(Path.Combine(f.Store.Folder(extra.Tag),"download",extra.PackageName)),"what a refused package leaves on the disk");
                Settled(f,server,"updatePackage");
                var missing = Tree(newer,true);
                missing.Remove("same.dll");
                var lacking = Make(new Published { Version = newer, Files = missing });
                releases.Clear(); releases.Add(lacking);
                r = Check(f);
                Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == "updatePackage" && f.Store.Load() == null,"a package lacking a file its list names: refused: " + Said(r));
                foreach (string path in new[]{ "../escape.dll", "native/../../escape.dll", "C:/escape.dll", ".coroq-backup-1/x.dll", "native/nul.txt" }) {
                    var unsafeFiles = Listed(new Dictionary<string,byte[]>(Tree(newer,true),StringComparer.Ordinal) { { path,Encoding.UTF8.GetBytes("x") } },true);
                    var escaping = Make(new Published { Version = newer, Files = unsafeFiles });
                    releases.Clear(); releases.Add(escaping);
                    r = Check(f);
                    Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == "updatePackage" && f.Store.Load() == null && !File.Exists(Path.Combine(f.Root,"escape.dll")) &&
                        !File.Exists(Path.Combine(f.Store.Root,"escape.dll")),"a package with the path " + path + " refused: " + Said(r));
                }

                releases.Clear(); releases.Add(good);
                own = (rel,path) => path == rel.Folder + rel.PackageName ? Answer.Moved("http://localhost:" + server.Port.ToString(CultureInfo.InvariantCulture) + rel.Folder + rel.PackageName) : null;
                r = Check(f);
                Need(r.Outcome == UpdateFeed.Refused && r.Line.Contains("place") && f.Store.Load() == null,"a redirect to another host refused: " + Said(r));
                own = (rel,path) => path == rel.Folder + UpdateFeed.SumsName ? Answer.Moved("http://localhost:" + server.Port.ToString(CultureInfo.InvariantCulture) + rel.Folder + UpdateFeed.SumsName) : null;
                server.Forget();
                r = Check(f);
                Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == "updateUntrusted" && !Zips(server),"a redirect of " + UpdateFeed.SumsName + " to another host refused: " + Said(r));

                Attached(Prepare(root,"feed-page",server),server,good,x => own = x);
                Tight(Prepare(root,"feed-room",server),server,good);
                Spoiled(Prepare(root,"feed-part",server),server,good);
                var next = Make(new Published { Version = Newer(current,2), Files = Tree(Newer(current,2),true) });
                Left(Prepare(root,"feed-left",server),server,good,() => { releases.Add(next); latest = Answer.Json(ReleaseJson(server,next)); });
                releases.Remove(next); latest = Answer.Json(ReleaseJson(server,good));
                var heavy = new Dictionary<string,byte[]>(good.Files,StringComparer.Ordinal) { { "native/heavy.bin",new byte[400000] } };
                new Random(1).NextBytes(heavy["native/heavy.bin"]);
                var large = Make(new Published { Version = newer, Files = Listed(heavy,true) });
                releases.Clear(); releases.Add(large);
                Held(root,server,large);
                releases.Clear(); releases.Add(good);
                Updater.RootForTests = f.Updates;
                string part = Path.Combine(f.Store.Folder(good.Tag),"download",good.PackageName + ".part");
                r = Check(f,most: good.Zip.Length - 1);
                Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == "updatePackage" && r.Line.Contains("size") && !File.Exists(part) && f.Store.Load() == null,
                    "a package over the size limit refused (length announced): " + Said(r));
                own = (rel,path) => path == rel.Folder + rel.PackageName ? new Answer { Body = rel.Zip, Type = "application/zip", Chunked = true } : null;
                r = Check(f,most: good.Zip.Length - 1);
                Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == "updatePackage" && !File.Exists(part) && f.Store.Load() == null,
                    "a package over the size limit refused (sent in chunks): " + Said(r));
                own = (rel,path) => path == rel.Folder + UpdateFeed.SumsName ? new Answer { Body = new byte[UpdateFeed.SumsLimit + 1], Type = "text/plain", Chunked = true } : null;
                server.Forget();
                r = Check(f);
                Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == "updateUntrusted" && !Zips(server),UpdateFeed.SumsName + " over 64 KiB refused: " + Said(r));
                latest = new Answer { Body = new byte[UpdateFeed.ApiLimit + 1], Chunked = true };
                own = null;
                r = Check(f);
                Need(r.Outcome == UpdateFeed.Unreachable && r.Line.Contains("size"),"a release answer over 4 MiB refused quietly: " + Said(r));

                latest = Answer.Json(ReleaseJson(server,good,true));
                string media = "/InternalEXE/coroq/media/branch/" + UpdateSource.Branch + "/" + good.Tag + "/" + good.PackageName;
                own = (rel,path) => path == rel.Folder + rel.PackageName ? Answer.Moved(media) : path == media ? Answer.Bytes(rel.Zip) : null;
                Directory.CreateDirectory(Path.GetDirectoryName(part));
                File.WriteAllBytes(part,good.Zip.Take(good.Zip.Length / 2).ToArray());
                server.Forget();
                r = Check(f);
                var record = f.Store.Load();
                Need(r.Outcome == UpdateFeed.Staged && r.Fresh && r.Version == newer && record != null && record.state == "staged" && f.Store.Ready(good.Tag) != null,
                    "a newer release downloaded, checked against " + UpdateFeed.SumsName + " and staged: " + Said(r));
                Need(server.Seen.Any(s => s.Range == "bytes=" + (good.Zip.Length / 2).ToString(CultureInfo.InvariantCulture) + "-"),
                    "the half-downloaded package resumed with a range request");
                Need(server.Seen.Any(s => s.Path == media),"a redirect on the forge itself followed");
                var paths = server.Seen.Select(s => s.Path).Distinct().OrderBy(x => x,StringComparer.Ordinal).ToList();
                var fixedPaths = new[]{ "/api/v1/repos/InternalEXE/coroq/releases/latest", good.Folder + UpdateFeed.SumsName, good.Folder + good.PackageName, media }
                    .OrderBy(x => x,StringComparer.Ordinal).ToList();
                Need(paths.SequenceEqual(fixedPaths),"a release whose assets and text point elsewhere: only the fixed downloads paths read (" + String.Join(", ",paths) + ")");
                string staged = record.staged;
                Need(File.ReadAllBytes(Path.Combine(staged,"Coroq.exe")).SequenceEqual(good.Files["Coroq.exe"]) &&
                    File.ReadAllBytes(Path.Combine(staged,"native","new.dll")).SequenceEqual(good.Files["native/new.dll"]) &&
                    !File.Exists(Path.Combine(staged,"same.dll")) && record.removed.SequenceEqual(new[]{ "old-only.txt" }),
                    "staged: the changed and added files, not the unchanged one; the file the release drops listed for removal, Coroq Setup never");
                string list = Path.Combine(f.Store.Folder(good.Tag),KeptVersion.StagedName);
                var made = KeptVersion.Channel(list,newer) == null ? null : UpdateManifest.Open(File.ReadAllText(list),newer);
                Need(made != null && made.channel == "stable" && made.files.Count == good.Files.Count &&
                    made.files.All(x => good.Files.ContainsKey(x.path) && x.sha256 == Sha(good.Files[x.path]) && x.size == good.Files[x.path].Length) &&
                    !File.Exists(Path.Combine(f.Store.Folder(good.Tag),"download",good.PackageName)),
                    "the file list made from the package kept beside the staged files, the package removed once staged");
                server.Forget();
                r = Check(f);
                Need(r.Outcome == UpdateFeed.Staged && !r.Fresh && !Zips(server) && !server.Seen.Any(s => s.Path.EndsWith(UpdateFeed.SumsName,StringComparison.Ordinal)),
                    "checked again: already staged, nothing downloaded twice: " + Said(r));

                string outcome = Updater.Run(f.Store,good.Tag,0,folder => { Updater.Confirm(f.Store,newer); return Wait(); },TimeSpan.FromSeconds(30));
                Need(outcome == "confirmed","the staged update applied by the existing path and confirmed: " + outcome);
                Need(File.ReadAllBytes(Path.Combine(f.Install,"Coroq.exe")).SequenceEqual(good.Files["Coroq.exe"]) && File.Exists(Path.Combine(f.Install,"native","new.dll")) &&
                    !File.Exists(Path.Combine(f.Install,"old-only.txt")) && File.Exists(Path.Combine(f.Install,ProductNames.Setup)) && File.ReadAllBytes(Path.Combine(f.Install,"same.dll")).SequenceEqual(good.Files["same.dll"]),
                    "the installation holds the new release's files after the restart");
                Need(Encoding.UTF8.GetString(good.Files[UpdateManifest.FileList]).Contains("\"sha256\"") && Updater.Shipped(f.Install).Count == good.Files.Count - 1,
                    "a list that gives the SHA-256 of its files: every name read, by the launcher that installs it and by the one it installs");

                f.Current = newer;
                releases.Clear(); releases.Add(old);
                latest = Answer.Json(ReleaseJson(server,old));
                server.Forget();
                r = Check(f,manual: true);
                Need(r.Outcome == UpdateFeed.Current && server.Seen.Count == 1,"once updated, the older release never offered back: " + Said(r));

                Environment.SetEnvironmentVariable(UpdateFeed.Switch,"0");
                server.Forget();
                r = Check(f);
                Need(r.Outcome == UpdateFeed.Off && server.Seen.Count == 0,"COROQ_LAUNCHER_UPDATES=0: no request at all");
                Environment.SetEnvironmentVariable(UpdateFeed.Switch,null);

                var h = Prepare(root,"feed-channels",server);
                var stable = Make(new Published { Version = older, Files = Tree(older,true) });
                var testers = Make(new Published { Version = newer + "-test.1", Files = Tree(newer + "-test.1",true), Pre = true });
                releases.Clear(); releases.Add(stable); releases.Add(testers);
                latest = Answer.Json(ReleaseJson(server,stable));
                string page = new string('x',70000), pages = String.Concat(Enumerable.Range(1,18).Select(n => ",{\"tag_name\":\"v0.0." + n.ToString(CultureInfo.InvariantCulture) + "\",\"body\":\"" + page + "\"}"));
                string listed = "[" + ReleaseJson(server,testers) + "," + ReleaseJson(server,stable) + pages + "]";
                using (var lister = new Server(asked => asked.Path == "/api/v1/repos/InternalEXE/coroq/releases" ? Answer.Json(listed) : null)) {
                    var forList = UpdateSource.Parse(lister.Prefix + "InternalEXE/coroq",true);
                    var beta = UpdateFeed.Check(new UpdateFeed.Options { Source = forList, Store = h.Store, Current = current, Channel = "beta" });
                    Need(beta.Outcome == UpdateFeed.Current && lister.Seen.Count == 1 && lister.Seen[0].Query.Contains("limit="),
                        "the beta channel reads a list of twenty long pages (" + (listed.Length >> 10) + " KiB) and leaves -test pre-releases: " + Said(beta));
                    var test = UpdateFeed.Check(new UpdateFeed.Options { Source = forList, Store = h.Store, Current = current, Channel = "testers" });
                    Need(test.Version == newer + "-test.1" && test.Outcome == UpdateFeed.Absent && lister.Seen.Last().Path == testers.Folder + UpdateFeed.SumsName,
                        "the testers channel takes the -test pre-release and looks for it on its own forge's downloads branch: " + Said(test));
                }
                var stableOnly = Check(h,"stable");
                Need(stableOnly.Outcome == UpdateFeed.Current,"the stable channel reads releases/latest only: " + Said(stableOnly));
            }
            Reasons(root);
            Waits(root);
            Slow(root);
            Choices(root);
            UpdateSmallChecks.Run(Path.Combine(root,"small"));
            UpdateMirrorChecks.Run(Path.Combine(root,"copy"));
        }
        Console.WriteLine("updateFeed: a refused package downloaded again only from Check now or once the release changes, no download without room for it, a spoiled " +
            "half-download started over in the same check, the version the player went back from left alone until Check now or a later release, " +
            "a check stopped by a game picked up again after it, a server that asks to wait left alone until the time it gives, a download that was cut going on in the same check as long as it moves");
        Console.WriteLine("updateFeed: a 404 quiet, an older release and the installed one ignored, odd tags ignored, the ETag sent back, " + UpdateFeed.SumsName +
            " absent, without the package, malformed or redirected away refused, a SHA-256 mismatch refused, unlisted, missing and unsafe paths refused, a redirect away " +
            "refused, an oversize package (announced or chunked) and oversize answers refused, a newer release resumed from the fixed downloads paths only, or from its page when the branch does not hold it, checked, " +
            "staged and applied by the existing path, COROQ_LAUNCHER_UPDATES=0, the channels and COROQ_UPDATE_SOURCE, a reason for each unreachable source, " +
            "a download that waits for the player, stopped and resumed, an undone version and one the player left never downloaded by themselves");
    }
    static void Reasons(string root) {
        var expected = new Dictionary<int,string> { {401,UpdateFeed.Login}, {403,UpdateFeed.Login}, {404,UpdateFeed.Hidden}, {418,UpdateFeed.Answer}, {429,UpdateFeed.Crowded}, {500,UpdateFeed.Server}, {502,UpdateFeed.Server}, {503,UpdateFeed.Crowded} };
        foreach (var pair in expected)
            using (var server = new Server(asked => new Answer { Status = pair.Key, Body = new byte[0] })) {
                var r = Check(Prepare(root,"feed-reason-" + pair.Key.ToString(CultureInfo.InvariantCulture),server));
                Need(r.Outcome == UpdateFeed.Unreachable && r.Cause == pair.Value && r.Error == null && server.Seen.Count == 1,"HTTP " + pair.Key + " taken as " + pair.Value + ": " + r.Cause + ", " + Said(r));
            }
        using (var server = new Server(asked => asked.Path.EndsWith("/releases/latest",StringComparison.Ordinal) ? Answer.Moved("/user/login?redirect_to=%2f") : Answer.Json("<html></html>"))) {
            var r = Check(Prepare(root,"feed-reason-login",server));
            Need(r.Outcome == UpdateFeed.Unreachable && r.Cause == UpdateFeed.Login && server.Seen.Count == 1,"a redirect to the sign-in page not followed: " + r.Cause + ", " + Said(r));
        }
        using (var server = new Server(asked => Answer.Json("<html><body>maintenance</body></html>"))) {
            var r = Check(Prepare(root,"feed-reason-answer",server));
            Need(r.Outcome == UpdateFeed.Unreachable && r.Cause == UpdateFeed.Answer,"an answer that is no release list: " + r.Cause + ", " + Said(r));
        }
        Fixture closed;
        using (var server = new Server(asked => null)) closed = Prepare(root,"feed-reason-offline",server);
        var none = Check(closed);
        Need(none.Outcome == UpdateFeed.Unreachable && none.Cause == UpdateFeed.Offline,"a source that does not answer: " + none.Cause + ", " + Said(none));
        Need(UpdateFeed.CauseOf(new UpdateHttp.Failure("network",0,"TrustFailure")) == UpdateFeed.Insecure && UpdateFeed.CauseOf(new UpdateHttp.Failure("network",0,"SecureChannelFailure")) == UpdateFeed.Insecure &&
            UpdateFeed.CauseOf(new UpdateHttp.Failure("network",0,"NameResolutionFailure")) == UpdateFeed.Offline && UpdateFeed.CauseOf(new UpdateHttp.Failure("timeout",0,"Timeout")) == UpdateFeed.Slow &&
            UpdateFeed.CauseOf(new UpdateHttp.Failure("status",407,"HTTP 407")) == UpdateFeed.Offline && UpdateFeed.CauseOf(new UpdateHttp.Failure("short",200,"1 of 2 bytes")) == UpdateFeed.Offline,
            "a refused certificate, an unknown name, a proxy, a slow answer and a cut one");
        foreach (string code in Locale.Codes) {
            var words = new Locale(code,code).Strings;
            Need(UpdateFeed.Causes.All(c => words.ContainsKey("updateWhy." + c)) && Preferences.UpdateChannels.All(c => words.ContainsKey("updateChannel." + c) && words.ContainsKey("updateChannelHint." + c)),
                code + ": a sentence for each reason and each channel");
        }
    }
    static void Waits(string root) {
        const string at = "Wed, 23 Dec 2026 19:29:00 GMT", later = "Wed, 23 Dec 2026 19:31:00 GMT";
        double most = UpdateHttp.LongestPause.TotalSeconds;
        Need(UpdateHttp.PauseOf("120",null).TotalSeconds == 120 && UpdateHttp.PauseOf(later,at).TotalSeconds == 120 && UpdateHttp.PauseOf(at,later).TotalSeconds == 0 && UpdateHttp.PauseOf(at,null).TotalSeconds >= 0 &&
            UpdateHttp.PauseOf("9999999999",at).TotalSeconds == most && UpdateHttp.PauseOf("Fri, 31 Dec 9999 23:59:59 GMT",at).TotalSeconds == most,"the time a server asks for, in seconds or as a date");
        foreach (string odd in new[]{ null,"","0","-5","1.5","12/24","soon","NaN","99999999999999999999" }) Need(UpdateHttp.PauseOf(odd,at) == TimeSpan.Zero,"taken as a time to wait: " + odd);

        foreach (int status in new[]{ 429,503 }) {
            string after = status == 429 ? "300" : DateTime.UtcNow.AddMinutes(5).ToString("r",CultureInfo.InvariantCulture), what = "HTTP " + status + " for five minutes";
            using (var server = new Server(asked => new Answer { Status = status, RetryAfter = after, Body = new byte[0] })) {
                var f = Prepare(root,"feed-wait-" + status.ToString(CultureInfo.InvariantCulture),server);
                var began = DateTime.UtcNow;
                var r = Check(f);
                Need(r.Outcome == UpdateFeed.Unreachable && r.Cause == UpdateFeed.Crowded && r.Error == null && server.Seen.Count == 1 && Math.Abs((r.Until - began).TotalSeconds - 300) < 30,what + ": " + r.Cause + " until " + r.Until + ", " + Said(r));
                foreach (bool manual in new[]{ false,true }) {
                    var again = Check(f,manual: manual);
                    Need(again.Outcome == UpdateFeed.Unreachable && again.Cause == UpdateFeed.Crowded && again.Until == r.Until && server.Seen.Count == 1,what + ", asked before: " + server.Seen.Count + ", " + Said(again));
                }
            }
        }
        string wait = null;
        using (var server = new Server(asked => new Answer { Status = 429, RetryAfter = wait, Body = new byte[0] })) {
            var f = Prepare(root,"feed-wait-over",server);
            var r = Check(f);
            Need(r.Until == default(DateTime) && Check(f).Cause == UpdateFeed.Crowded && server.Seen.Count == 2,"a busy server that gives no time: asked at each check (" + server.Seen.Count + ", until " + r.Until + "), " + Said(r));
            wait = "2";
            r = Check(f);
            Check(f);
            Need(server.Seen.Count == 3,"a server that asks for two seconds: asked before");
            while (DateTime.UtcNow < r.Until) Thread.Sleep(100);
            Check(f);
            Need(server.Seen.Count == 4,"a server that asked for two seconds: not asked after them");
        }
        string newer = Newer(Product.Version), busy = null;
        var release = Make(new Published { Version = newer, Files = Tree(newer,true) });
        foreach (string name in new[]{ Changelog.CacheName,UpdateFeed.SumsName,release.PackageName }) {
            Server server = null;
            using (server = new Server(asked => asked.Path.EndsWith("/releases/latest",StringComparison.Ordinal) ? Answer.Json(ReleaseJson(server,release)) :
                asked.Path == release.Folder + name && busy != null ? new Answer { Status = 429, RetryAfter = busy, Body = new byte[0] } : Serve(asked,new[]{ release }))) {
                var f = Prepare(root,"feed-wait-at-" + name,server);
                Func<FeedResult> check = () => UpdateFeed.Check(new UpdateFeed.Options { Source = f.Source, Store = f.Store, Current = f.Current, Channel = "stable", Home = f.Root });
                busy = "2";
                var r = check();
                int asked = server.Seen.Count;
                Need(r.Outcome == UpdateFeed.Unreachable && r.Cause == UpdateFeed.Crowded && r.Version == newer && r.Error == null && server.Seen.Last().Path == release.Folder + name && f.Store.Load() == null,"a server that asks to wait at " + name + ": " + Said(r));
                check();
                Need(server.Seen.Count == asked,"a server that asked to wait at " + name + ", asked before the time it gave");
                busy = null;
                while (DateTime.UtcNow < r.Until) Thread.Sleep(100);
                r = check();
                Need(r.Outcome == UpdateFeed.Staged && r.Version == newer,"a server that asked to wait at " + name + ", after the time it gave: " + Said(r));
            }
        }
    }
    static void Slow(string root) {
        var body = new byte[5 << 20];
        new Random(9).NextBytes(body);
        string file = Path.Combine(Directory.CreateDirectory(Path.Combine(root,"feed-slow")).FullName,"slow.zip"), part = file + ".part";
        int asked = 0;
        Func<int,Answer> turn = null, cut = bytes => { var a = Answer.Bytes(body); a.Cut = bytes; return a; }, refused = status => new Answer { Status = status, Body = new byte[0] };
        using (var server = new Server(a => turn(asked++))) {
            var places = new[]{ new UpdatePlace { Of = UpdateSource.Parse(server.Prefix + "InternalEXE/coroq",true), Url = new Uri(server.Prefix + "slow.zip") } };
            Func<Func<bool>,string> take = stop => {
                asked = 0; server.Forget();
                try { UpdateHttp.Download(places,file,UpdateFeed.MostPackage,new UpdateHttp.Trip(),null,stop); return "all"; }
                catch (UpdateHttp.Failure e) { return e.Kind == "network" || e.Kind == "short" ? "cut" : e.Kind == "status" ? e.Message : e.Kind; }
            };
            Action<string,int,string> need = (what,requests,end) => {
                long had = File.Exists(part) ? new FileInfo(part).Length : 0;
                string got = take(null);
                var from = server.Seen.Select(r => r.Range == null ? 0 : Int64.Parse(r.Range.Substring(6).TrimEnd('-'),CultureInfo.InvariantCulture)).ToList();
                Need(got == end && asked == requests && from[0] == had && from.Zip(from.Skip(1),(x,y) => x < y || (x == y && x > 0)).All(x => x),what + ": " + got + ", " + asked + " requests, from " + String.Join(", ",from) + " with " + had);
                if (end != "all") { Need(!File.Exists(file) && new FileInfo(part).Length >= from.Last(),what + ": what was here is gone"); return; }
                Need(File.ReadAllBytes(file).SequenceEqual(body) && !File.Exists(part),what + ": not the file of the server");
                File.Delete(file);
            };
            UpdateHttp.Rests = Enumerable.Repeat(TimeSpan.FromMilliseconds(10),3).ToArray();
            turn = n => cut(n < 4 ? 1200000 : -1);
            need("a download cut every 1.2 MB",5,"all");
            turn = n => n == 0 ? cut(3000000) : n == 1 ? refused(502) : cut(n == 2 ? 0 : -1);
            need("a download cut, then two requests that give nothing",4,"all");
            turn = n => cut(200000);
            need("a download cut every 200 KB",4,"cut");
            turn = n => refused(502);
            need("a download that gives nothing",1,"HTTP 502");
            turn = n => n == 0 ? cut(1200000) : refused(502);
            need("a download cut, then nothing any more",4,"HTTP 502");
            foreach (int status in new[]{ 429,503,404 }) {
                turn = n => n == 0 ? cut(100000) : refused(status);
                need("a download cut, then HTTP " + status,2,"HTTP " + status);
            }
            UpdateHttp.Rests = Enumerable.Repeat(TimeSpan.FromMinutes(1),3).ToArray();
            turn = n => cut(100000);
            var watch = Stopwatch.StartNew();
            string stopped = take(() => watch.Elapsed.TotalSeconds > 2);
            Need(stopped == "stopped" && asked == 1 && watch.Elapsed.TotalSeconds < 20,"stopped between two requests: " + stopped + ", " + asked + " requests, " + watch.Elapsed);
            UpdateHttp.Rests = new TimeSpan[0];
            turn = n => cut(-1);
            need("a download gone on with later",1,"all");
        }
    }
    static void Choices(string root) {
        string current = Product.Version, newer = Newer(current);
        var noise = new byte[400000];
        new Random(7).NextBytes(noise);
        var tree = Tree(newer,true);
        tree["native/large.dll"] = noise;
        var release = Make(new Published { Version = newer, Files = Listed(tree,true) });
        Server server = null;
        using (server = new Server(asked => asked.Path.EndsWith("/releases/latest",StringComparison.Ordinal) ? Answer.Json(ReleaseJson(server,release)) : Serve(asked,new[]{release}))) {
            var f = Prepare(root,"feed-choices",server);
            string part = Path.Combine(f.Store.Folder(release.Tag),"download",release.PackageName + ".part");
            int moved = 0;
            Func<bool,bool,FeedResult> check = (fetch,stop) => { moved = 0; server.Forget(); return UpdateFeed.Check(new UpdateFeed.Options { Source = f.Source, Store = f.Store, Current = current, Channel = "stable",
                Manual = true, Fetch = (version,aside) => fetch, Progress = (version,got,size) => moved++, Stop = () => stop && moved > 0 }); };
            var r = check(false,false);
            Need(r.Outcome == UpdateFeed.Available && r.Version == newer && r.Cause == null && r.Have == 0 && !Zips(server) && f.Store.Load() == null && !File.Exists(part),"a release the player has not asked for: named, not downloaded: " + Said(r));
            r = check(true,true);
            long have = r.Have;
            Need(r.Outcome == UpdateFeed.Stopped && r.Error == null && have > 0 && have < release.Zip.Length && File.Exists(part) && new FileInfo(part).Length == have,"a download stopped by the player: what arrived stays: " + have + ", " + Said(r));
            r = check(false,false);
            Need(r.Outcome == UpdateFeed.Available && r.Have == have && !Zips(server),"the part already there named: " + r.Have + ", " + Said(r));
            r = check(true,false);
            Need(r.Outcome == UpdateFeed.Staged && f.Store.Ready(release.Tag) != null && server.Seen.Any(s => s.Range == "bytes=" + have.ToString(CultureInfo.InvariantCulture) + "-"),"asked again: resumed where it stopped: " + Said(r));
            r = check(false,false);
            Need(r.Outcome == UpdateFeed.Staged && !Zips(server),"a downloaded version is offered whatever the choice: " + Said(r));

            var record = f.Store.Load();
            record.state = "rolledback"; f.Store.Save(record);
            server.Forget();
            r = Check(f);
            Need(r.Outcome == UpdateFeed.Available && r.Cause == UpdateFeed.Undone && !Zips(server),"a version undone after its start waits for the player: " + r.Cause + ", " + Said(r));
        }
        var prefs = new Preferences();
        Need(prefs.updateChannel == null && prefs.updateDownload && UpdateFeed.ChannelFor("1.2.8",prefs) == "stable" && UpdateFeed.ChannelFor("1.3.0-test.2",prefs) == "testers","no channel chosen: the installed version's own");
        foreach (string name in Preferences.UpdateChannels) {
            prefs.TakeChannel(name);
            Need(UpdateFeed.ChannelFor("1.2.8",prefs) == name && UpdateFeed.ChannelFor("1.3.0-test.2",prefs) == name && Preferences.PreviewChannel(prefs.channel) == (name != "stable") &&
                Preferences.Channels.Contains(prefs.channel),"the channel chosen in Settings: " + name);
        }
    }
    static void Settled(Fixture f,Server server,string problem) {
        for (int i = 0; i < 2; i++) {
            server.Forget();
            var r = Check(f);
            Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == problem && !Zips(server),"a refused package downloaded again by an automatic check: " + Said(r));
        }
        server.Forget();
        var asked = Check(f,manual: true);
        Need(asked.Outcome == UpdateFeed.Refused && asked.Error.Message == problem && Zips(server),"a refused package not downloaded again from Check now: " + Said(asked));
    }
    static void Tight(Fixture f,Server server,Published release) {
        var free = Updater.FreeSpace;
        try {
            string zip = Path.Combine(f.Store.Folder(release.Tag),"download",release.PackageName);
            foreach (long mb in new[]{ 0L,511L }) {
                Updater.FreeSpace = folder => mb << 20;
                var r = Check(f);
                Need(r.Outcome == UpdateFeed.Refused && r.Error is Problem && r.Error.Message == "updateNoRoom" && Equals(((Problem)r.Error).Args[2],mb) && f.Store.Load() == null &&
                    !File.Exists(zip) && !File.Exists(zip + ".part"),"a package downloaded with " + mb + " MB free: " + Said(r));
            }
            int asked = 0;
            Updater.FreeSpace = folder => asked++ == 0 ? FormerFolders.Free(folder) : 1L << 20;
            var late = Check(f);
            Need(late.Outcome == UpdateFeed.Refused && late.Error.Message == "updateNoRoom" && f.Store.Load() == null && File.Exists(zip) && !Directory.Exists(Path.Combine(f.Store.Folder(release.Tag),"staged")),
                "no room for the package's files: " + Said(late));
            Updater.FreeSpace = FormerFolders.Free;
            server.Forget();
            var after = Check(f);
            Need(after.Outcome == UpdateFeed.Staged && !Zips(server),"the package already here not used once there is room: " + Said(after));
        } finally { Updater.FreeSpace = free; }
        foreach (string code in Locale.Codes) {
            string text = new Locale(code).Error(new Problem("updateNoRoom","C:",700,100));
            Need(text.Contains("C:") && text.Contains("700") && text.Contains("100") && !text.Contains("{"),code + ": what a full disk says: " + text);
        }
    }
    static void Spoiled(Fixture f,Server server,Published release) {
        string part = Path.Combine(f.Store.Folder(release.Tag),"download",release.PackageName + ".part");
        Directory.CreateDirectory(Path.GetDirectoryName(part));
        File.WriteAllBytes(part,new byte[release.Zip.Length / 2]);
        server.Forget();
        var r = Check(f);
        var asked = server.Seen.Where(s => s.Path.EndsWith(".zip",StringComparison.Ordinal)).Select(s => s.Range).ToList();
        Need(r.Outcome == UpdateFeed.Staged && asked.Count == 2 && asked[0] != null && asked[1] == null,"a spoiled half-download not started over in the same check: " + Said(r));
    }
    static void Left(Fixture f,Server server,Published release,Action publish) {
        KeptVersion.Leave(f.Store,release.Version,f.Current);
        server.Forget();
        var r = Check(f);
        Need(r.Outcome == UpdateFeed.Available && r.Cause == UpdateFeed.Left && r.Error == null && r.Version == release.Version && !Zips(server) && f.Store.Load() == null,
            "the version the player went back from, from an automatic check: " + r.Cause + ", " + Said(r));
        bool told = false;
        r = UpdateFeed.Check(new UpdateFeed.Options { Source = f.Source, Store = f.Store, Current = f.Current, Channel = "stable", Fetch = (version,aside) => { told = aside; return !aside; } });
        Need(r.Outcome == UpdateFeed.Available && told && !Zips(server),"the window told that the version was left: " + Said(r));
        r = Check(f,manual: true);
        Need(r.Outcome == UpdateFeed.Staged && r.Version == release.Version,"the version the player went back from, from Check now: " + Said(r));
        publish();
        r = Check(f);
        Need(r.Outcome == UpdateFeed.Staged && r.Version != release.Version,"a release after the one the player went back from: " + Said(r));
    }
    static void Held(string root,Server server,Published release) {
        foreach (bool downloading in new[]{ true,false }) {
            string at = downloading ? "the download" : "the unpacking";
            var f = Prepare(root,"feed-held-" + (downloading ? "download" : "stage"),server);
            string zip = Path.Combine(f.Store.Folder(release.Tag),"download",release.PackageName);
            long got = 0;
            var r = UpdateFeed.Check(new UpdateFeed.Options { Source = f.Source, Store = f.Store, Current = f.Current, Channel = "stable", Progress = (version,had,size) => got = had,
                Stop = () => downloading ? got > 0 : File.Exists(zip) });
            var half = new FileInfo(zip + ".part");
            Need(r.Outcome == UpdateFeed.Stopped && r.Error == null && f.Store.Load() == null && (downloading ? half.Exists && half.Length > 0 && r.Have == half.Length : File.Exists(zip)) && (r.Have == release.Zip.Length) != downloading,
                "a game started during " + at + ": " + Said(r));
            server.Forget();
            r = Check(f);
            Need(r.Outcome == UpdateFeed.Staged && (downloading ? server.Seen.Any(s => s.Range == "bytes=" + half.Length.ToString(CultureInfo.InvariantCulture) + "-") : !Zips(server)),
                "the check after the game goes on from where " + at + " stopped: " + Said(r));
        }
    }
    static void Attached(Fixture f,Server server,Published good,Action<Func<Published,string,Answer>> route) {
        Updater.RootForTests = f.Updates;
        string branch = good.Folder + good.PackageName, page = "/InternalEXE/coroq/releases/download/" + good.Tag + "/" + good.PackageName, kept = "/attachments/0f1e2d3c";
        route((rel,path) => path == branch ? Answer.Missing() : null);
        server.Forget();
        var r = Check(f,manual: true);
        Need(r.Outcome == UpdateFeed.Absent && f.Store.Ready(good.Tag) == null && server.Seen.Count(s => s.Path == page) == 1,"an archive neither on the downloads branch nor on the release's page: " + Said(r));
        byte[] served = good.Zip.Concat(new byte[]{0}).ToArray();
        route((rel,path) => path == branch ? Answer.Missing() : path == page ? Answer.Moved(kept) : path == kept ? Answer.Bytes(served) : null);
        r = Check(f,manual: true);
        Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == "updateUntrusted" && f.Store.Ready(good.Tag) == null,"an archive of the release's page with another SHA-256 than the branch gives: refused: " + Said(r));
        served = good.Zip;
        server.Forget();
        r = Check(f,manual: true);
        Need(r.Outcome == UpdateFeed.Staged && f.Store.Ready(good.Tag) != null,"an archive kept on the release's page, checked against " + UpdateFeed.SumsName + " of the branch: " + Said(r));
        var paths = server.Seen.Select(s => s.Path).Distinct().OrderBy(x => x,StringComparer.Ordinal).ToList();
        Need(paths.SequenceEqual(new[]{ "/api/v1/repos/InternalEXE/coroq/releases/latest", good.Folder + UpdateFeed.SumsName, branch, page, kept }.OrderBy(x => x,StringComparer.Ordinal)),
            "the branch first, then the release's page, at paths made from the tag alone (" + String.Join(", ",paths) + ")");
        route(null);
    }
    static Server serverOf;
    internal static Process Wait() {
        return Process.Start(new ProcessStartInfo(Path.Combine(Environment.SystemDirectory,"cmd.exe"),"/c ping -n 2 127.0.0.1 >nul") { UseShellExecute = false, CreateNoWindow = true });
    }

    static void Sources() {
        var d = UpdateSource.Parse(UpdateSource.Default,false);
        Need(d != null && d.Root.AbsoluteUri == "https://git.gtahub.st/" && d.Owner == "InternalEXE" && d.Repo == "coroq" && !d.Overridden &&
            d.Releases(true).AbsoluteUri == "https://git.gtahub.st/api/v1/repos/InternalEXE/coroq/releases/latest" &&
            d.Releases(false).AbsoluteUri == "https://git.gtahub.st/api/v1/repos/InternalEXE/coroq/releases?draft=false&limit=20","the default source");
        Need(d.Download("v9.9.9",UpdateFeed.PackageName("9.9.9")).AbsoluteUri == "https://git.gtahub.st/InternalEXE/coroq/raw/branch/downloads/v9.9.9/Coroq-9.9.9-update.zip" &&
            d.Download("v9.9.9-test.2",UpdateFeed.SumsName).AbsoluteUri == "https://git.gtahub.st/InternalEXE/coroq/raw/branch/downloads/v9.9.9-test.2/SHA256SUMS.txt",
            "the downloads: built from the tag on the downloads branch");
        Need(d.Packages("v9.9.9",UpdateFeed.PackageName("9.9.9")).Select(x => x.Url.AbsoluteUri).SequenceEqual(new[]{ "https://git.gtahub.st/InternalEXE/coroq/raw/branch/downloads/v9.9.9/Coroq-9.9.9-update.zip",
            "https://git.gtahub.st/InternalEXE/coroq/releases/download/v9.9.9/Coroq-9.9.9-update.zip" }),"the archive: the downloads branch, then the release of the same tag");
        foreach (var odd in new[]{ new[]{"9.9.9","SHA256SUMS.txt"}, new[]{"v9.9.9/../x","SHA256SUMS.txt"}, new[]{"v9.9.9","../SHA256SUMS.txt"}, new[]{"v9.9.9","a/b.zip"} }) {
            bool refused;
            try { d.Download(odd[0],odd[1]); refused = false; } catch (ArgumentException) { refused = true; }
            Need(refused,"a download outside the release folder refused: " + odd[0] + " " + odd[1]);
        }
        foreach (string bad in new[]{ "http://git.gtahub.st/InternalEXE/coroq", "https://user:secret@git.gtahub.st/InternalEXE/coroq", "https://git.gtahub.st/InternalEXE",
            "https://git.gtahub.st/InternalEXE/coroq/extra", "https://git.gtahub.st/InternalEXE/coroq?x=1", "https://git.gtahub.st/InternalEXE/coroq#top", "ftp://host/a/b",
            "https://git.gtahub.st/../coroq", "not a url", "" })
            Need(UpdateSource.Parse(bad,true) == null,"a source refused: " + bad);
        Need(UpdateSource.Parse("http://127.0.0.1:8123/a/b",true) != null && UpdateSource.Parse("http://localhost:8123/a/b/",true) != null &&
            UpdateSource.Parse("https://forge.example/team/coroq",true) != null,"loopback over HTTP for tests, HTTPS elsewhere");
        Need(d.SameOrigin(new Uri("https://git.gtahub.st/InternalEXE/coroq/media/branch/downloads/v9.9.9/x.zip")) && !d.SameOrigin(new Uri("https://cdn.example/InternalEXE/coroq/raw/x.zip")) &&
            !d.SameOrigin(new Uri("http://git.gtahub.st/InternalEXE/coroq/raw/x.zip")) && !d.SameOrigin(new Uri("https://git.gtahub.st:8443/InternalEXE/coroq/raw/x.zip")),
            "redirects: the forge itself only, over HTTPS");
        string saved = Environment.GetEnvironmentVariable(UpdateSource.Variable);
        try {
            Environment.SetEnvironmentVariable(UpdateSource.Variable,null);
            Need(UpdateSource.ForTests && UpdateSource.Current == null,"during a self-test the default source is never used");
            Environment.SetEnvironmentVariable(UpdateSource.Variable,"https://forge.example/team/coroq");
            Need(UpdateSource.Current == null,"during a self-test only a loopback COROQ_UPDATE_SOURCE is used");
            Environment.SetEnvironmentVariable(UpdateSource.Variable,"http://127.0.0.1:8123/team/coroq");
            var o = UpdateSource.Current;
            Need(o != null && o.Overridden && o.Owner == "team" && o.Text == "http://127.0.0.1:8123/team/coroq","COROQ_UPDATE_SOURCE read");
            Environment.SetEnvironmentVariable(UpdateSource.Variable,"https://user@forge.example/team/coroq");
            Need(UpdateSource.Current == null,"a malformed COROQ_UPDATE_SOURCE turns the check off instead of falling back");
        } finally { Environment.SetEnvironmentVariable(UpdateSource.Variable,saved); }
    }
    static void Channels() {
        Need(UpdateFeed.ChannelFor("1.2.8",false) == "stable" && UpdateFeed.ChannelFor("1.2.8",true) == "beta" && UpdateFeed.ChannelFor("1.3.0-beta.1",false) == "beta" &&
            UpdateFeed.ChannelFor("1.3.0-test.2",false) == "testers","the channel of a version");
        Need(UpdateFeed.Accepts("stable","stable") && !UpdateFeed.Accepts("stable","beta") && !UpdateFeed.Accepts("stable","testers") &&
            UpdateFeed.Accepts("beta","stable") && UpdateFeed.Accepts("beta","beta") && !UpdateFeed.Accepts("beta","testers") &&
            UpdateFeed.Accepts("testers","stable") && UpdateFeed.Accepts("testers","beta") && UpdateFeed.Accepts("testers","testers") && !UpdateFeed.Accepts("testers",null),"what each channel takes");
        Func<string,bool,string> of = (tag,pre) => new FeedRelease { Tag = tag, Pre = pre }.Channel;
        Need(of("v1.3.0",false) == "stable" && of("v1.3.0",true) == "beta" && of("v1.3.0-test.4",true) == "testers" && of("v1.3.0-test.4",false) == null &&
            of("1.3.0",false) == null && of("v01.3.0",false) == null && of("v1.3.0-rc1",true) == null && of("v1.3.0-Test.4",true) == null && of("v1.3.0+x",false) == null,
            "Forgejo's prerelease flag and a tag of the shape vX.Y.Z(-word.N) give the channel");
    }
    static void Checksums() {
        string a = new string('a',64), b = new string('B',64);
        string both = a + "  Coroq-9.9.9-update.zip\n" + b + " *CoroqSetup-9.9.9.exe\r\n";
        Need(Sums.Find(Encoding.UTF8.GetBytes(both),"Coroq-9.9.9-update.zip") == a && Sums.Find(Encoding.UTF8.GetBytes(both),"CoroqSetup-9.9.9.exe") == b.ToLowerInvariant(),
            "the GNU format, text and binary marks, LF and CRLF");
        foreach (string text in new[]{ "", b + "  other.zip\n", a + "  Coroq-9.9.9-update.zip\n" + b + "  Coroq-9.9.9-update.zip\n", a + " Coroq-9.9.9-update.zip\n",
            a.Substring(1) + "  Coroq-9.9.9-update.zip\n", a + "  ./Coroq-9.9.9-update.zip\n", "# sums\n" + a + "  Coroq-9.9.9-update.zip\n", a + "  coroq-9.9.9-update.zip\n" })
            Need(Sums.Find(Encoding.UTF8.GetBytes(text),"Coroq-9.9.9-update.zip") == null,"a checksum file without one exact line for the package refused: " + text.Replace("\n"," | "));
    }

    internal static void Tool(string root) {
        string dir = Environment.GetEnvironmentVariable("COROQ_TEST_UPDATE_TOOL_DIR");
        if (String.IsNullOrEmpty(dir)) { Console.WriteLine("updateFeedTool: no make-update.sh output given (COROQ_TEST_UPDATE_TOOL_DIR); nothing to check"); return; }
        using (new Saved()) {
            Environment.SetEnvironmentVariable(UpdateFeed.Switch,null);
            string package = Directory.GetFiles(dir,"Coroq-*-update.zip").Single(), name = Path.GetFileName(package);
            string version = name.Substring("Coroq-".Length,name.Length - "Coroq-".Length - "-update.zip".Length);
            byte[] zip = File.ReadAllBytes(package), sums = File.ReadAllBytes(Path.Combine(dir,UpdateFeed.SumsName));
            Need(Sums.Find(sums,name) == Sha(zip),"make-update.sh's " + UpdateFeed.SumsName + " gives the package's SHA-256");
            string install = Path.Combine(dir,"install"), from = File.ReadAllText(Path.Combine(dir,"from.txt")).Trim();
            var tool = new Published { Version = version, Tag = "v" + version, Pre = ReleaseNumber.Parse(version).Pre != null, Zip = zip, Sums = Encoding.UTF8.GetString(sums) };
            string small = UpdateFeed.SmallName(version,from);
            foreach (string file in Directory.GetFiles(dir).Where(x => Path.GetFileName(x) == UpdateManifest.FileList || Regex.IsMatch(Path.GetFileName(x),@"\ACoroq-.+-from-.+\.zip\z"))) {
                tool.Beside[Path.GetFileName(file)] = File.ReadAllBytes(file);
                Need(Sums.Find(sums,Path.GetFileName(file)) == Sha(tool.Beside[Path.GetFileName(file)]),"make-update.sh's " + UpdateFeed.SumsName + " gives the SHA-256 of " + Path.GetFileName(file));
            }
            bool light = tool.Beside.ContainsKey(small);
            using (var server = new Server(asked => {
                if (asked.Path.StartsWith("/api/v1/repos/InternalEXE/coroq/releases",StringComparison.Ordinal))
                    return Answer.Json(tool.Pre ? "[" + ReleaseJson(serverOf,tool) + "]" : ReleaseJson(serverOf,tool));
                return Serve(asked,new[]{ tool });
            })) {
                serverOf = server;
                string updates = Path.Combine(root,"tool-updates");
                Updater.RootForTests = updates;
                var store = new UpdateStore(updates,install);
                var r = UpdateFeed.Check(new UpdateFeed.Options { Source = UpdateSource.Parse(server.Prefix + "InternalEXE/coroq",true), Store = store, Current = from,
                    Channel = tool.Pre ? "testers" : "stable" });
                Need(r.Outcome == UpdateFeed.Staged && r.Version == version,"make-update.sh's files staged by the launcher: " + Said(r));
                Need(server.Seen.Any(s => s.Path == tool.Folder + small) == light && server.Seen.Any(s => s.Path == tool.Folder + name) != light && r.Whole == null,"the small archive from " + from + ", " + (light ? "there" : "not there") + ": " + Said(r));
                string outcome = Updater.Run(store,"v" + version,0,folder => { Updater.Confirm(store,version); return Wait(); },TimeSpan.FromSeconds(30));
                Need(outcome == "confirmed","make-update.sh's update applied: " + outcome);
                int count = 0;
                using (var archive = new ZipArchive(new MemoryStream(zip),ZipArchiveMode.Read))
                    foreach (var entry in archive.Entries.Where(e => !e.FullName.EndsWith("/",StringComparison.Ordinal))) {
                        byte[] bytes;
                        using (var input = entry.Open()) using (var memory = new MemoryStream()) { input.CopyTo(memory); bytes = memory.ToArray(); }
                        Need(Updater.HashFile(Path.Combine(install,UpdateManifest.Local(entry.FullName))) == Sha(bytes),"installed as packaged: " + entry.FullName);
                        count++;
                    }
                Console.WriteLine("updateFeedTool: " + version + " (" + count + " files, package " + zip.Length + " bytes" + (light ? ", " + small + " " + tool.Beside[small].Length + " bytes" : "") + ") from make-update.sh checked, staged over " + from + " and applied");
            }
        }
    }
}

internal sealed partial class Shell {
    internal static void UpdateFeedShellChecks(string root) {
        const string suite = "updateFeedShell";
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException(suite + ": " + what); };
        UiContext();
        Motion.Still = true;
        using (new UpdateFeedChecks.Saved()) {
            Environment.SetEnvironmentVariable(UpdateFeed.Switch,null);
            Environment.SetEnvironmentVariable("COROQ_UPDATE_ISOLATION",null);
            string newer = UpdateFeedChecks.Newer(Product.Version);
            var release = UpdateFeedChecks.Make(new UpdateFeedChecks.Published { Version = newer, Files = new Dictionary<string,byte[]> { {"Coroq.exe",Encoding.UTF8.GetBytes("x")} } });
            UpdateFeedChecks.Server server = null;
            using (server = new UpdateFeedChecks.Server(asked => asked.Path.EndsWith("/releases/latest",StringComparison.Ordinal) ? UpdateFeedChecks.Answer.Json(UpdateFeedChecks.ReleaseJson(server,release)) : null)) {
                Environment.SetEnvironmentVariable(UpdateSource.Variable,server.Prefix + "InternalEXE/coroq");
                Updater.RootForTests = Path.Combine(root,"shell-updates");
                var store = UpdateStore.Current;
                store.Begin(release.Tag);
                string staged = Directory.CreateDirectory(Path.Combine(store.Folder(release.Tag),"staged")).FullName;
                store.Publish(new UpdateRecord { tag = release.Tag, from = Product.Version, install = store.Install, staged = staged,
                    backup = Path.Combine(store.Install,".coroq-backup-" + Product.Version), state = "staged" });
                need(store.Ready(release.Tag) != null,"a staged update for the window");

                string home = Directory.CreateDirectory(Path.Combine(root,"shell-home")).FullName;
                var shell = ShellIn(home,new Preferences { onboarded = true, language = "en", updateChecks = false });
                shell.RaiseEvent(new RoutedEventArgs(FrameworkElement.LoadedEvent));
                Pump(() => false,600);
                need(shell.feedTimer != null && shell.feedTimer.Interval == TimeSpan.FromMinutes(10) && shell.feedTimer.IsEnabled,"a check every 10 minutes while the launcher runs, tray included");
                need(shell.feedChecks == 0 && server.Seen.Count == 0,"automatic checks off: no request at start");
                need(shell.feedReady == newer && LogicalTexts(shell.toastHost).Contains(shell.T("updateReadyTitle",newer)),"the update staged earlier offered at start, checks off or not");
                shell.OnActivated(EventArgs.Empty);
                Pump(() => false,300);
                need(shell.feedChecks == 0 && server.Seen.Count == 0,"automatic checks off: none when the window comes back");

                shell.page = "settings"; shell.section = "updates"; shell.current = null;
                shell.RenderPage(false); Pump(() => false,200);
                Func<string,System.Windows.Controls.RadioButton> choice = key => Logical(shell.stage).OfType<System.Windows.Controls.RadioButton>().FirstOrDefault(c => (c.Content as string) == shell.T(key));
                Func<System.Windows.Controls.ComboBox> versions = () => Logical(shell.stage).OfType<System.Windows.Controls.ComboBox>().FirstOrDefault(c => NameOf(c) == shell.T("updateChoice"));
                need(versions() != null && versions().SelectedIndex == 2 && choice("updateChannel.stable") != null && choice("updateChannel.stable").IsChecked == true,
                    "New versions on Do not check and the Stable channel, as saved");
                var restart = Logical(shell.stage).OfType<System.Windows.Controls.Button>().FirstOrDefault(b => NameOf(b) == shell.T("updateRestart"));
                need(restart != null,"Restart now on the Updates page");

                string asked = null;
                UpdateFeed.HelperProbe = (s,tag) => { asked = tag; return true; };
                shell.playing = true;
                need(!shell.FeedRestart() && asked == null && LogicalTexts(shell.toastHost).Contains(shell.T("updateBusy")),"during a game the update waits: nothing applied");
                shell.playing = false;
                shell.beside = true;
                need(!shell.FeedRestart() && asked == null,"a copy that outlasts the game: the update waits, the window would not close");
                shell.beside = false;
                need(shell.FeedRestart() && asked == release.Tag,"the game closed: the existing helper applies the staged update (" + (asked ?? "none") + ")");

                shell.feedReady = null;
                var shown = shell.feedToast;
                shell.FeedDone(new FeedResult { Outcome = UpdateFeed.Staged, Version = newer, Line = "staged", Fresh = true, When = DateTime.UtcNow },false);
                need(shell.feedToast == shown && LogicalTexts(shell.stage).Contains(shell.T("updateReadyTitle",newer)),"a release staged while the Updates page is open: the page says it, no prompt over it");
                shell.page = "library"; shell.RenderPage(false);
                shell.feedReady = null;
                shell.playing = true;
                shell.FeedDone(new FeedResult { Outcome = UpdateFeed.Staged, Version = newer, Line = "staged", Fresh = true, When = DateTime.UtcNow },false);
                need(shell.feedToast == shown && shell.feedReady == newer,"a release staged during a game: no prompt while it runs");
                shell.playing = false;
                Pump(() => shell.feedToast != shown && shell.feedToast != null && shell.feedToast.Parent != null,9000);
                need(shell.feedToast != shown && shell.feedToast != null && shell.feedToast.Parent != null,"a release staged during a game: the restart offered once it closes");

                shell.page = "settings"; shell.section = "updates"; shell.RenderPage(false); Pump(() => false,200);
                versions().SelectedIndex = 0;
                Pump(() => shell.feedChecks == 1 && !shell.feedRunning,60000);
                Func<int> releasesAsked = () => server.Seen.Count(s => s.Path.EndsWith("/releases/latest",StringComparison.Ordinal));
                Func<int> notesAsked = () => server.Seen.Count(s => s.Path == release.Folder + Changelog.CacheName);
                need(server.Seen.Count == releasesAsked() + notesAsked(),"only the release and its notes asked (" + String.Join(" | ",server.Seen.Select(s => s.Path)) + ")");
                need(shell.prefs.updateChecks && shell.feedChecks == 1 && releasesAsked() == 1 && notesAsked() == 1 && shell.feedResult.Outcome == UpdateFeed.Staged,
                    "turned on: one check at once (" + (shell.feedResult == null ? "none" : shell.feedResult.Line) + ")");
                need(shell.prefs.updateDownload && shell.UpdateWaiting == newer && NameOf(shell.navigation["news"]) == shell.T("news") + ", " + newer,"the version that waits, beside What's new (" + NameOf(shell.navigation["news"]) + ")");
                shell.OnActivated(EventArgs.Empty);
                Pump(() => false,300);
                need(shell.feedChecks == 1,"back to the window within a minute: no second check");
                shell.feedLast = DateTime.UtcNow.AddMinutes(-2);
                shell.playing = true;
                shell.OnActivated(EventArgs.Empty);
                Pump(() => false,300);
                need(shell.feedChecks == 1 && !shell.feedRunning,"during a game: no automatic check");
                shell.playing = false;
                shell.OnActivated(EventArgs.Empty);
                Pump(() => shell.feedChecks == 2 && !shell.feedRunning,60000);
                need(shell.feedChecks == 2 && releasesAsked() == 2 && notesAsked() == 2 && server.Seen.Count == 4,"back to the window after a minute: checked again");
                foreach (var pair in new Dictionary<string,string> { {"room:C:|700|100","Free some space, then restart Coroq to install the update."}, {@"locked:native\coroq-engine.exe","Close that program, then restart Coroq to install the update."} }) {
                    var kept = UpdateStore.Current.Load(); kept.reason = pair.Key; UpdateStore.Current.Save(kept);
                    shell.toastHost.Children.Clear();
                    shell.UpdateOnStart();
                    need(LogicalTexts(shell.toastHost).Any(t => t.EndsWith(" " + pair.Value,StringComparison.Ordinal)) && UpdateStore.Current.Load().reason == null,"an update that was not installed says what to do: " + String.Join(" | ",LogicalTexts(shell.toastHost)));
                }
                var undone = UpdateStore.Current.Load(); undone.state = "rolledback"; undone.reason = "timeout"; UpdateStore.Current.Save(undone);
                shell.toastHost.Children.Clear();
                shell.UpdateOnStart();
                need(LogicalTexts(shell.toastHost).Any(t => t.StartsWith("Coroq\u00a0" + newer + " ",StringComparison.Ordinal)) && UpdateStore.Current.Load().state == "reported","a version that was undone is named once: " + String.Join(" | ",LogicalTexts(shell.toastHost)));
                undone.state = "rolledback"; undone.reason = "apply: Access is denied"; UpdateStore.Current.Save(undone);
                shell.toastHost.Children.Clear();
                shell.UpdateOnStart();
                need(LogicalTexts(shell.toastHost).Contains(shell.T("updateRolledBack",newer,"Access is denied",Product.Version)),"an update put back, said with its number and a plain reason: " + String.Join(" | ",LogicalTexts(shell.toastHost)));
                need(shell.UpdateReason("switch: Access is denied") == "Access is denied" && shell.UpdateReason("apply: updatePackage") == shell.T("updateReasonDamaged") && shell.UpdateReason("switch: unsafePath") == shell.T("updateReasonInterrupted")
                    && shell.UpdateReason(null) == shell.T("updateReasonInterrupted"),"a reason in the launcher's own words");
                undone.state = "staged"; undone.reason = null; UpdateStore.Current.Save(undone);
                FeedStates(shell,newer,need);
                shell.Close();
            }
        }
        Console.WriteLine("updateFeedShell: checks off by the switch (none at start or on return), a staged update offered at start, applied by the helper only once the game closed, " +
            "a release staged during a game offered after it, one check when turned on, the window's return checked at most once a minute, and every 10 minutes when the release page is in high demand, a 10-minute timer that waits longer when the page asks to, " +
            "each state said once with its button, the pace of a download, a download cancelled and left alone, an update whose files are gone downloaded again");
    }

    static void FeedStates(Shell shell,string newer,Action<bool,string> need) {
        shell.feedReady = null;
        Func<FeedResult,FeedView> after = r => { r.Line = "test"; r.When = DateTime.UtcNow; shell.feedReady = null; shell.FeedDone(r,false); return shell.FeedNow(); };
        Func<string,System.Windows.Controls.Button> button = key => Logical(shell.stage).OfType<System.Windows.Controls.Button>().FirstOrDefault(b => NameOf(b) == shell.T(key));
        Func<List<string>> buttons = () => Logical(shell.stage).OfType<System.Windows.Controls.Button>().Select(NameOf).Where(n => new[]{ "updateOpenPage","updateCheckNow","updateDownload" }.Any(k => n == shell.T(k))).ToList();
        var now = after(new FeedResult { Outcome = UpdateFeed.Available, Version = newer });
        need(now.Phase == FeedPhase.Available && now.Line == null && shell.UpdateWaiting == newer && button("updateDownload") != null && button("updateCheckNow") == null,"available: Download and nothing else");
        now = after(new FeedResult { Outcome = UpdateFeed.Stopped, Version = newer, Have = 12L << 20 });
        need(now.Phase == FeedPhase.Available && now.Line == shell.T("updatePartly",shell.Size(12L << 20)),"stopped: what is already here: " + now.Line);
        need(after(new FeedResult { Outcome = UpdateFeed.Available, Version = newer, Cause = UpdateFeed.Undone }).Line == shell.T("updateUndone") &&
            after(new FeedResult { Outcome = UpdateFeed.Available, Version = newer, Cause = UpdateFeed.Left }).Line == shell.T("updateLeft"),"why a version is not downloaded by itself");
        now = after(new FeedResult { Outcome = UpdateFeed.Absent, Version = newer });
        need(now.Phase == FeedPhase.Absent && shell.UpdateWaiting == null && button("updateCheckNow") != null,"announced without its files: nothing waits yet");
        now = after(new FeedResult { Outcome = UpdateFeed.Refused, Version = newer, Error = new Problem("updateUntrusted") });
        need(now.Phase == FeedPhase.Refused && now.Line == shell.T("updateUntrusted") && shell.UpdateWaiting == null,"refused: the reason");
        now = after(new FeedResult { Outcome = UpdateFeed.Unwritable, Version = newer, Error = new Problem("updateFolderUnwritable","C:\\Coroq","denied") });
        need(now.Phase == FeedPhase.Unwritable && now.Line.Contains(Unbroken("C:\\Coroq")) && shell.UpdateWaiting == newer &&
            !now.Line.Contains("denied") && buttons().SequenceEqual(new[]{ shell.T("updateOpenPage"),shell.T("updateCheckNow") }),"a folder it cannot write to: the version, the folder and where to get Coroq again, first (" + now.Line + ")");
        now = after(new FeedResult { Outcome = UpdateFeed.Unwritable, Version = newer, Error = new Problem("updateDriveRoot","C:\\") });
        need(now.Phase == FeedPhase.Unwritable && now.Line == shell.T("updateDriveRoot","C:\\"),"at the root of a drive: the version, and what to do (" + now.Line + ")");
        foreach (string cause in UpdateFeed.Causes) {
            now = after(new FeedResult { Outcome = UpdateFeed.Unreachable, Cause = cause });
            need(now.Phase == FeedPhase.Unreachable && now.Line.StartsWith(shell.T("updateWhy." + cause),StringComparison.Ordinal) && now.Line.Contains(Product.Version) &&
                now.Page == (cause == UpdateFeed.Login || cause == UpdateFeed.Hidden) && LogicalTexts(shell.stage).Contains(now.Title) && buttons().Last() == shell.T("updateCheckNow") && buttons().Count == (now.Page ? 2 : 1),
                "unreachable (" + cause + "): " + now.Line + " (" + String.Join(", ",buttons()) + ")");
        }
        bool alone = shell.prefs.updateChecks;
        Func<FeedResult,double,string,string> busy = (r,minutes,key) => {
            var at = DateTime.UtcNow.AddMinutes(minutes);
            string line = after(r).Line, clock = Locale.Clock(shell.feedNext.AddSeconds(59).ToLocalTime());
            need(Math.Abs((shell.feedNext - at).TotalSeconds) < 20 && Math.Abs((shell.feedTimer.Interval - (at - DateTime.UtcNow)).TotalSeconds) < 20 && shell.feedTimer.IsEnabled && line.StartsWith(shell.T("updateWhy.crowded") + " " + shell.T(key,clock),StringComparison.Ordinal),
                "a page in high demand: the next check in " + minutes + " minutes, said (" + shell.feedNext + ", " + shell.feedTimer.Interval + ", " + line + ")");
            return line;
        };
        Func<double,string,FeedResult> crowded = (minutes,version) => new FeedResult { Outcome = UpdateFeed.Unreachable, Cause = UpdateFeed.Crowded, Version = version, Until = minutes == 0 ? default(DateTime) : DateTime.UtcNow.AddMinutes(minutes) };
        shell.prefs.updateChecks = true;
        shell.FeedPlan();
        shell.feedNext = DateTime.UtcNow.AddMinutes(4);
        need(busy(crowded(0,null),10,"updateAgain").EndsWith(shell.T("updateKeeps",Product.Version),StringComparison.Ordinal),"a page in high demand: the version installed keeps working");
        busy(crowded(1,null),10,"updateAgain");
        busy(crowded(20,null),20,"updateAgain");
        busy(crowded(12,null),20,"updateAgain");
        busy(crowded(0,newer),10,"updateAgain");
        shell.prefs.updateDownload = false;
        busy(crowded(0,newer),10,"updateAgainYourself");
        busy(crowded(0,null),10,"updateAgain");
        shell.prefs.updateChecks = false;
        busy(crowded(0,null),10,"updateAgainYourself");
        shell.prefs.updateDownload = true; shell.prefs.updateChecks = alone;
        foreach (string cause in new[]{ UpdateFeed.Crowded,UpdateFeed.Server,UpdateFeed.Offline }) {
            after(new FeedResult { Outcome = UpdateFeed.Unreachable, Cause = cause });
            int before = shell.feedChecks;
            shell.feedLast = DateTime.UtcNow.AddMinutes(-9);
            shell.FeedFocus();
            Pump(() => !shell.feedRunning,15000);
            need(shell.feedChecks - before == (cause == UpdateFeed.Crowded ? 0 : 1),"back to the window nine minutes after a check that ended by " + cause + ": " + (shell.feedChecks - before) + " more");
        }
        need(after(new FeedResult { Outcome = UpdateFeed.Current }).Phase == FeedPhase.Current && LogicalTexts(shell.stage).Contains(shell.T("updateUpToDate",Product.Version)),"up to date");
        need(NameOf(shell.navigation["news"]) == shell.T("news"),"nothing waits any more: no version beside What's new");

        after(new FeedResult { Outcome = UpdateFeed.Available, Version = newer });
        shell.feedRunning = true;
        need(shell.FeedNow().Phase == FeedPhase.Available,"a check of the timer keeps what is known on the page");
        shell.FeedCheck(true);
        need(shell.FeedNow().Phase == FeedPhase.Checking && button("updateCheckNow") != null && !button("updateCheckNow").IsEnabled,"Check now during a check of the timer: said at once");
        shell.FeedEnded();
        bool checks = shell.prefs.updateChecks, download = shell.prefs.updateDownload;
        foreach (int choice in new[]{ 1,2 }) {
            shell.prefs.updateChecks = shell.prefs.updateDownload = true; shell.feedHeld = null; shell.feedRunning = true;
            shell.FeedProgress(newer,10L << 20,50L << 20,DateTime.UtcNow);
            need(shell.FeedNow().Phase == FeedPhase.Downloading,"a download by itself");
            shell.TakeFeedChoice(choice);
            need(!shell.FeedAlone && shell.FeedNow().Phase == FeedPhase.Available && shell.FeedNow().Ending,"it ends when the player chooses " + FeedChoices[choice]);
            int before = shell.feedChecks;
            shell.TakeFeedChoice(0);
            need(shell.FeedNow().Phase == FeedPhase.Downloading,"Download chosen again before it ended: still a download");
            shell.FeedDone(new FeedResult { Outcome = UpdateFeed.Stopped, Version = newer, Line = "test", When = DateTime.UtcNow },false);
            need(shell.feedChecks == before + 1 && shell.feedRunning,"and it starts again by itself");
            Pump(() => !shell.feedRunning,15000);
            need(shell.feedReady == newer,"the version is there");
            shell.feedReady = null;
        }
        shell.feedRunning = true; shell.feedAsked = true; shell.feedHeld = null;
        shell.FeedProgress(newer,10L << 20,50L << 20,DateTime.UtcNow);
        need(shell.FeedNow().Phase == FeedPhase.Downloading,"a download the player asked for goes on, whatever the setting");
        shell.prefs.updateChecks = shell.prefs.updateDownload = false;
        Action<bool,string> ticks = (more,what) => {
            int before = shell.feedChecks;
            shell.feedTimer.Interval = TimeSpan.FromMilliseconds(1);
            Pump(() => shell.feedChecks > before,more ? 15000 : 500);
            Pump(() => !shell.feedRunning,15000);
            need(shell.feedChecks == before + (more ? 1 : 0) && shell.feedTimer.Interval > TimeSpan.FromMinutes(9),what + ": " + (shell.feedChecks - before) + " checks, the next one in " + shell.feedTimer.Interval);
        };
        foreach (bool changed in new[]{ true,false }) {
            shell.feedAsked = shell.feedRunning = true;
            now = after(new FeedResult { Outcome = UpdateFeed.Unreachable, Cause = UpdateFeed.Crowded, Version = newer, Have = 10L << 20 });
            need(now.Phase == FeedPhase.Available && now.Line == String.Join(" ",shell.T("updateWhy.crowded"),shell.T("updateAgain",Locale.Clock(shell.feedNext.AddSeconds(59).ToLocalTime())),shell.T("updatePartly",shell.Size(10L << 20))),"a download the player asked for, cut: the launcher goes on by itself, and says when (" + now.Line + ")");
            if (changed) { shell.TakeFeedChoice(2); ticks(false,"a download the player asked for, cut, then Do not check"); continue; }
            ticks(true,"a download the player asked for, cut: gone on with by itself");
            need(shell.feedReady == newer && !shell.feedAsked,"a download the player asked for, cut: there in the end");
            shell.feedReady = null;
            ticks(false,"a download the player asked for, ended: automatic checks are still off");
        }
        shell.FeedEnded();
        shell.prefs.updateChecks = checks; shell.prefs.updateDownload = download; shell.feedHeld = null;

        var began = DateTime.UtcNow.AddSeconds(-10);
        shell.feedResult = null; shell.feedRunning = true;
        need(shell.FeedNow().Phase == FeedPhase.Checking,"checking");
        shell.FeedProgress(newer,10L << 20,50L << 20,began);
        need(shell.FeedAmount(began.AddSeconds(1)) == shell.T("updateAmount",shell.Size(10L << 20),shell.Size(50L << 20)),"a download that just began: no time left yet");
        shell.FeedProgress(newer,30L << 20,50L << 20,began.AddSeconds(10));
        need(shell.FeedAmount(began.AddSeconds(10)) == shell.T("updateAmountLeft",shell.Size(30L << 20),shell.Size(50L << 20),shell.Duration(10)),"the time left at the pace measured: " + shell.FeedAmount(began.AddSeconds(10)));
        now = shell.FeedNow();
        need(now.Phase == FeedPhase.Downloading && Math.Abs(now.Fraction - 0.6) < 0.001 && button("cancel") != null && shell.UpdateWaiting == newer,"downloading: how much, and Cancel");
        button("cancel").RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        now = shell.FeedNow();
        need(shell.feedHeld == newer && now.Phase == FeedPhase.Available && now.Ending && button("updateDownload") != null && !button("updateDownload").IsEnabled,"cancelled: Download again once the last request ended");
        shell.FeedProgress(newer,50L << 20,50L << 20,began.AddSeconds(12));
        need(shell.FeedNow().Ending,"a late answer changes nothing");
        shell.FeedEnded(); shell.feedHeld = null; shell.feedRunning = true; shell.feedAsked = true;
        shell.FeedProgress(newer,10L << 20,50L << 20,began);
        shell.FeedProgress(newer,50L << 20,50L << 20,began.AddSeconds(4));
        need(shell.FeedNow().Phase == FeedPhase.Preparing,"a small archive that arrived");
        shell.FeedProgress(newer,0,400L << 20,began.AddSeconds(5));
        now = shell.FeedNow();
        need(now.Phase == FeedPhase.Downloading && now.Fraction == 0 && shell.FeedAmount(began.AddSeconds(6)) == shell.T("updateAmount",shell.Size(0),shell.Size(400L << 20)),
            "the full archive after a small one: its own size, no time left yet: " + shell.FeedAmount(began.AddSeconds(6)));
        shell.FeedProgress(newer,100L << 20,400L << 20,began.AddSeconds(15));
        need(shell.FeedAmount(began.AddSeconds(15)) == shell.T("updateAmountLeft",shell.Size(100L << 20),shell.Size(400L << 20),shell.Duration(30)),"the full archive after a small one: the time left at its own pace: " + shell.FeedAmount(began.AddSeconds(15)));
        long size = 400L << 20, got = 100L << 20;
        shell.FeedEnded(); shell.feedRunning = true; shell.feedAsked = true;
        shell.FeedProgress(newer,0,size,began);
        shell.FeedProgress(newer,got,size,began.AddSeconds(10));
        for (int i = 11; i <= 100; i++) shell.FeedProgress(newer,got += 40 << 10,size,began.AddSeconds(i));
        need(shell.FeedAmount(began.AddSeconds(100)) == shell.T("updateAmountLeft",shell.Size(got),shell.Size(size),shell.Duration((size - got) / 40960.0)),"a download that became slow: the time left at the pace of now: " + shell.FeedAmount(began.AddSeconds(100)));
        shell.feedAsked = false;
        now = after(new FeedResult { Outcome = UpdateFeed.Stopped, Version = newer, Have = 30L << 20 });
        need(!shell.feedRunning && !now.Ending && button("updateDownload").IsEnabled,"ended: Download offered");
        shell.feedRunning = true;
        shell.FeedProgress(newer,50L << 20,50L << 20,DateTime.UtcNow);
        need(shell.FeedNow().Phase == FeedPhase.Preparing,"everything arrived: its files are checked");
        shell.page = "library"; shell.RenderPage(false);
        int said = 0;
        shell.pageSays.Add(delegate { said++; });
        shell.FeedDone(new FeedResult { Outcome = UpdateFeed.Staged, Version = newer, Line = "test", When = DateTime.UtcNow },false);
        need(said == 1 && shell.UpdateWaiting == newer,"the download ended: Play says it, though the version that waits is the same");
        Directory.Delete(UpdateStore.Current.Load().staged,true);
        shell.toastHost.Children.Clear();
        int asked = shell.feedChecks;
        need(!shell.FeedRestart() && shell.feedReady == null && shell.feedChecks == asked + 1 && said == 2 && LogicalTexts(shell.toastHost).Where(t => t.Length > 0).SequenceEqual(new[]{ shell.T("updateLost",newer) }),
            "its files are gone: said, and downloaded again (" + String.Join(" | ",LogicalTexts(shell.toastHost)) + ")");
        Pump(() => !shell.feedRunning,15000);
        shell.feedRunning = false; shell.feedResult = null; shell.feedHeld = null; shell.feedReady = null;
        need(shell.FeedNow().Phase == FeedPhase.Idle && shell.UpdateWaiting == null,"nothing known yet");
    }
}
}
