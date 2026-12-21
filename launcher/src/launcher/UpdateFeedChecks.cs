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
        internal string Type = "application/json", Location, ETag;
        internal bool Ranges, Chunked;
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
        internal List<Request> Seen { get { lock (seen) return seen.ToList(); } }
        internal Server(Func<Request,Answer> route) {
            this.route = route;
            var random = new Random();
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
                try { Handle(context); }
                catch (Exception e) { if (e is OutOfMemoryException) throw; try { context.Response.Abort(); } catch (Exception) {} }
            }
        }
        void Handle(HttpListenerContext context) {
            var asked = new Request { Path = context.Request.Url.AbsolutePath, Query = context.Request.Url.Query, Range = context.Request.Headers["Range"],
                IfNoneMatch = context.Request.Headers["If-None-Match"], Agent = context.Request.UserAgent,
                Private = context.Request.Headers["Authorization"] != null || context.Request.Headers["Cookie"] != null };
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
            response.ContentType = answer.Type;
            if (answer.Chunked) response.SendChunked = true; else response.ContentLength64 = status == 304 ? 0 : body.Length;
            if (status != 304 && body.Length > 0) response.OutputStream.Write(body,0,body.Length);
            response.Close();
        }
        public void Dispose() { try { listener.Close(); } catch (ObjectDisposedException) {} }
    }

    internal sealed class Saved : IDisposable {
        readonly string root = Updater.RootForTests;
        readonly bool keys = UpdateKeys.TestKeysForTests;
        readonly Dictionary<string,string> variables = new Dictionary<string,string>(StringComparer.Ordinal);
        readonly Func<UpdateStore,string,bool> helper = UpdateFeed.HelperProbe;
        internal Saved() {
            foreach (string n in new[]{ "COROQ_UPDATE_TEST_KEY","COROQ_UPDATE_TEST_KEY_PQ1",UpdateSource.Variable,UpdateFeed.Switch,"COROQ_UPDATE_ISOLATION",KeptVersion.Switch })
                variables[n] = Environment.GetEnvironmentVariable(n);
        }
        public void Dispose() {
            Updater.RootForTests = root; UpdateKeys.TestKeysForTests = keys; UpdateFeed.HelperProbe = helper;
            foreach (var pair in variables) Environment.SetEnvironmentVariable(pair.Key,pair.Value);
        }
    }

    internal static Pub46Checks.Keys TrustTestKeys() {
        Need(PqNative.Available,"coroq_pq.dll beside the launcher, ABI 1");
        var keys = new Pub46Checks.Keys();
        UpdateKeys.TestKeysForTests = true;
        Environment.SetEnvironmentVariable("COROQ_UPDATE_TEST_KEY",keys.Classical);
        Environment.SetEnvironmentVariable("COROQ_UPDATE_TEST_KEY_PQ1",keys.PqPublic);
        Need(UpdateKeys.Trusted().ContainsKey("pub46") && UpdateKeys.Hybrid() != null,"the tests' k1 and pq1 stand-ins trusted during a self-test");
        return keys;
    }

    internal sealed class Published {
        internal string Version, Channel = "stable", Expires = "2099-01-01T00:00:00Z";
        internal bool Pre, Classical = true, Hybrid = true, Tamper;
        internal int Rollout = 100;
        internal Dictionary<string,byte[]> Files;
        internal byte[] Zip, Payload;
        internal string Signed;
        internal string Tag { get { return "v" + Version; } }
        internal string PackageName { get { return "Coroq-" + Version + "-update.zip"; } }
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
    internal static Published Make(Pub46Checks.Keys keys,Published r) {
        r.Zip = ZipOf(r.Files);
        var files = r.Files.Select(p => (object)new Dictionary<string,object> { {"path",p.Key}, {"size",(long)p.Value.Length}, {"sha256",Pub46Checks.Sha(p.Value)},
            {"blob_size",Math.Max(1L,(long)p.Value.Length)} }).ToList();
        var manifest = new Dictionary<string,object> { {"format",1}, {"product","coroq"}, {"channel",r.Channel}, {"version",r.Version}, {"sequence",1L},
            {"published","2026-12-21T00:00:00Z"}, {"expires",r.Expires}, {"rollout",r.Rollout}, {"notes",new Dictionary<string,string> { {"en","Update self-test"} }},
            {"files",files}, {"package",new Dictionary<string,object> { {"path",r.PackageName}, {"size",(long)r.Zip.Length}, {"sha256",Pub46Checks.Sha(r.Zip)} }} };
        r.Payload = Encoding.UTF8.GetBytes(Files.Json.Serialize(manifest));
        byte[] pq = r.Hybrid ? Pub46Checks.Pq1(r.Payload,keys) : null;
        var signedPayload = r.Payload;
        if (r.Tamper) { signedPayload = (byte[])r.Payload.Clone(); signedPayload[signedPayload.Length / 2] ^= 1; }
        r.Signed = Pub46Checks.Channel(r.Payload,keys,r.Classical,pq,null);
        if (r.Tamper) r.Signed = r.Signed.Replace(Convert.ToBase64String(r.Payload),Convert.ToBase64String(signedPayload));
        return r;
    }
    internal static string ReleaseJson(Server server,Published r,bool attachments = true,string manifestUrl = null) {
        string repo = server.Prefix + "InternalEXE/coroq/";
        var assets = new List<object> {
            new Dictionary<string,object> { {"id",1}, {"name",UpdateFeed.ManifestName}, {"size",Encoding.UTF8.GetByteCount(r.Signed ?? "")},
                {"browser_download_url",manifestUrl ?? repo + "releases/download/" + r.Tag + "/" + UpdateFeed.ManifestName}, {"type","attachment"} },
            new Dictionary<string,object> { {"id",2}, {"name",r.PackageName}, {"size",0},
                {"browser_download_url",repo + "raw/branch/downloads/" + r.Tag + "/" + r.PackageName}, {"type","external"} } };
        return Files.Json.Serialize(new Dictionary<string,object> { {"id",7}, {"tag_name",r.Tag}, {"name","Coroq " + r.Version}, {"draft",false}, {"prerelease",r.Pre},
            {"assets",attachments ? assets : new List<object>()} });
    }
    internal static Answer Serve(Server server,Request asked,IEnumerable<Published> releases,Func<Published,string,Answer> own = null) {
        foreach (var r in releases) {
            string manifest = "/InternalEXE/coroq/releases/download/" + r.Tag + "/" + UpdateFeed.ManifestName, package = "/InternalEXE/coroq/raw/branch/downloads/" + r.Tag + "/" + r.PackageName;
            Answer mine = own == null ? null : own(r,asked.Path);
            if (mine != null) return mine;
            if (asked.Path == manifest) return new Answer { Body = Encoding.UTF8.GetBytes(r.Signed), Type = "application/octet-stream" };
            if (asked.Path == package) return Answer.Bytes(r.Zip);
        }
        return null;
    }

    sealed class Fixture : IDisposable {
        internal string Root, Install, Updates;
        internal UpdateStore Store;
        internal UpdateSource Source;
        internal string Current = Product.Version;
        internal Dictionary<string,byte[]> Old;
        public void Dispose() {}
    }
    static Dictionary<string,byte[]> Tree(string version,bool newer) {
        var files = new Dictionary<string,byte[]>(StringComparer.Ordinal) {
            {"Coroq.exe",Encoding.UTF8.GetBytes("main " + version)},
            {"coroq-desktop.exe",Encoding.UTF8.GetBytes("desktop " + version + new string('d',70000))},
            {"same.dll",Encoding.UTF8.GetBytes("unchanged library")} };
        if (newer) files["native/new.dll"] = Encoding.UTF8.GetBytes("added in " + version);
        else files["old-only.txt"] = Encoding.UTF8.GetBytes("left by " + version);
        var listed = files.Keys.Concat(new[]{UpdateManifest.FileList}).OrderBy(k => k,StringComparer.Ordinal).ToList();
        files[UpdateManifest.FileList] = Encoding.UTF8.GetBytes("{\"format\":1,\"files\":[" + String.Join(",",listed.Select(k => "\"" + k + "\"")) + "]}");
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
    static FeedResult Check(Fixture f,string channel = "stable",bool manual = false) {
        return UpdateFeed.Check(new UpdateFeed.Options { Source = f.Source, Store = f.Store, Current = f.Current, Channel = channel, Manual = manual });
    }
    internal static string Newer(string current,int step = 1) {
        var n = ReleaseNumber.Parse(current);
        return (n.Core.Major + step).ToString(CultureInfo.InvariantCulture) + ".0.0";
    }
    static string Said(FeedResult r) { return r == null ? "no result" : r.Outcome + " " + (r.Version ?? "-") + ": " + r.Line; }

    internal static void Run(string root) {
        using (new Saved()) {
            var keys = TrustTestKeys();
            Environment.SetEnvironmentVariable(UpdateFeed.Switch,null);
            Environment.SetEnvironmentVariable("COROQ_UPDATE_ISOLATION",null);
            Sources();
            Channels();
            string current = Product.Version, newer = Newer(current), older = "0.1.0";
            var releases = new List<Published>();
            Func<Published,string,Answer> own = null;
            Answer latest = null;
            using (var server = new Server(asked => {
                if (asked.Path == "/api/v1/repos/InternalEXE/coroq/releases/latest") return latest;
                return Serve(serverOf,asked,releases,own);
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

                var old = Make(keys,new Published { Version = older, Files = Tree(older,true) });
                releases.Clear(); releases.Add(old);
                latest = Answer.Json(ReleaseJson(server,old));
                server.Forget();
                r = Check(f);
                Need(r.Outcome == UpdateFeed.Current && server.Seen.Count == 1,"an older release ignored without downloading anything: " + Said(r) + " (" + server.Seen.Count + " requests)");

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

                var forged = Make(keys,new Published { Version = newer, Files = Tree(newer,true), Tamper = true });
                releases.Clear(); releases.Add(forged);
                latest = Answer.Json(ReleaseJson(server,forged));
                server.Forget();
                r = Check(f);
                Need(r.Outcome == UpdateFeed.Refused && r.Error is Problem && r.Error.Message == "updateUntrusted" && f.Store.Load() == null &&
                    !server.Seen.Any(s => s.Path.EndsWith(".zip",StringComparison.Ordinal)),"a payload changed after signing refused before its package: " + Said(r));
                foreach (var half in new[]{ new[]{ true, false }, new[]{ false, true } }) {
                    var lone = Make(keys,new Published { Version = newer, Files = Tree(newer,true), Classical = half[0], Hybrid = half[1] });
                    releases.Clear(); releases.Add(lone);
                    latest = Answer.Json(ReleaseJson(server,lone));
                    r = Check(f);
                    Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == "updateUntrusted" && f.Store.Load() == null,
                        (half[0] ? "k1 alone" : "pq1 alone") + " refused online, both are required: " + Said(r));
                }
                var expired = Make(keys,new Published { Version = newer, Files = Tree(newer,true), Expires = "2001-01-01T00:00:00Z" });
                releases.Clear(); releases.Add(expired);
                latest = Answer.Json(ReleaseJson(server,expired));
                r = Check(f);
                Need(r.Outcome == UpdateFeed.Refused && r.Line.Contains("expired"),"expired update information refused: " + Said(r));
                var mislabelled = Make(keys,new Published { Version = newer, Files = Tree(newer,true), Channel = "beta" });
                releases.Clear(); releases.Add(mislabelled);
                latest = Answer.Json(ReleaseJson(server,mislabelled));
                r = Check(f);
                Need(r.Outcome == UpdateFeed.Refused && r.Line.Contains("beta"),"a beta signature on a stable release refused: " + Said(r));

                var good = Make(keys,new Published { Version = newer, Files = Tree(newer,true) });
                releases.Clear(); releases.Add(good);
                latest = Answer.Json(ReleaseJson(server,good,true,"http://localhost:" + server.Port.ToString(CultureInfo.InvariantCulture) + "/InternalEXE/coroq/releases/download/" + good.Tag + "/" + UpdateFeed.ManifestName));
                r = Check(f);
                Need(r.Outcome == UpdateFeed.Refused && f.Store.Load() == null,"update information on another host refused: " + Said(r));
                latest = Answer.Json(ReleaseJson(server,good));
                own = (rel,path) => path.EndsWith("/" + UpdateFeed.ManifestName,StringComparison.Ordinal) ? Answer.Moved("http://localhost:" + server.Port.ToString(CultureInfo.InvariantCulture) + "/attachments/1") : null;
                r = Check(f);
                Need(r.Outcome == UpdateFeed.Refused && r.Line.Contains("place"),"a redirect to another host refused: " + Said(r));

                own = (rel,path) => path.EndsWith(".zip",StringComparison.Ordinal) ? new Answer { Body = rel.Zip.Concat(new byte[4096]).ToArray(), Type = "application/zip" } : null;
                r = Check(f);
                string part = Path.Combine(f.Store.Folder(good.Tag),"download",good.PackageName + ".part");
                Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == "updatePackage" && r.Line.Contains("size") && !File.Exists(part) && f.Store.Load() == null,
                    "a package larger than its signed size refused (length announced): " + Said(r));
                own = (rel,path) => path.EndsWith(".zip",StringComparison.Ordinal) ? new Answer { Body = rel.Zip.Concat(new byte[4096]).ToArray(), Type = "application/zip", Chunked = true } : null;
                r = Check(f);
                Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == "updatePackage" && !File.Exists(part) && f.Store.Load() == null,
                    "a package larger than its signed size refused (sent in chunks): " + Said(r));
                own = (rel,path) => path.EndsWith("/releases/download/" + rel.Tag + "/" + UpdateFeed.ManifestName,StringComparison.Ordinal) ?
                    new Answer { Body = new byte[UpdateManifest.MaxText + 1], Type = "application/octet-stream", Chunked = true } : null;
                r = Check(f);
                Need(r.Outcome == UpdateFeed.Refused && r.Error.Message == "updateUntrusted","update information over 4 MiB refused: " + Said(r));
                latest = new Answer { Body = new byte[UpdateFeed.ApiLimit + 1], Chunked = true };
                own = null;
                r = Check(f);
                Need(r.Outcome == UpdateFeed.Unreachable && r.Line.Contains("size"),"a release answer over 1 MiB refused quietly: " + Said(r));

                latest = Answer.Json(ReleaseJson(server,good));
                own = (rel,path) => path.EndsWith("/" + UpdateFeed.ManifestName,StringComparison.Ordinal) && !path.StartsWith("/attachments/",StringComparison.Ordinal) ?
                    Answer.Moved("/attachments/" + rel.Version) : path == "/attachments/" + rel.Version ? new Answer { Body = Encoding.UTF8.GetBytes(rel.Signed), Type = "application/octet-stream" } : null;
                Directory.CreateDirectory(Path.GetDirectoryName(part));
                File.WriteAllBytes(part,good.Zip.Take(good.Zip.Length / 2).ToArray());
                server.Forget();
                r = Check(f);
                var record = f.Store.Load();
                Need(r.Outcome == UpdateFeed.Staged && r.Fresh && r.Version == newer && record != null && record.state == "staged" && f.Store.Ready(good.Tag) != null,
                    "a newer signed release downloaded, checked and staged: " + Said(r));
                Need(UpdateHttp.Resumed && server.Seen.Any(s => s.Range == "bytes=" + (good.Zip.Length / 2).ToString(CultureInfo.InvariantCulture) + "-"),
                    "the half-downloaded package resumed with a range request");
                Need(server.Seen.Any(s => s.Path.StartsWith("/attachments/",StringComparison.Ordinal)),"a redirect on the forge itself followed");
                string staged = record.staged;
                Need(File.ReadAllBytes(Path.Combine(staged,"Coroq.exe")).SequenceEqual(good.Files["Coroq.exe"]) &&
                    File.ReadAllBytes(Path.Combine(staged,"native","new.dll")).SequenceEqual(good.Files["native/new.dll"]) &&
                    !File.Exists(Path.Combine(staged,"same.dll")) && record.removed.Contains("old-only.txt"),
                    "staged: the changed and added files, not the unchanged one; the file the release drops listed for removal");
                Need(KeptVersion.Channel(Path.Combine(f.Store.Folder(good.Tag),KeptVersion.StagedName),newer) != null && !File.Exists(Path.Combine(f.Store.Folder(good.Tag),"download",good.PackageName)),
                    "the signed update information kept beside the staged files, the package removed once staged");
                server.Forget();
                r = Check(f);
                Need(r.Outcome == UpdateFeed.Staged && !r.Fresh && !server.Seen.Any(s => s.Path.EndsWith(".zip",StringComparison.Ordinal) || s.Path.StartsWith("/attachments/",StringComparison.Ordinal)),
                    "checked again: already staged, nothing downloaded twice: " + Said(r));

                string outcome = Updater.Run(f.Store,good.Tag,0,folder => { Updater.Confirm(f.Store,newer); return Wait(); },TimeSpan.FromSeconds(30));
                Need(outcome == "confirmed","the staged update applied by the existing path and confirmed: " + outcome);
                Need(File.ReadAllBytes(Path.Combine(f.Install,"Coroq.exe")).SequenceEqual(good.Files["Coroq.exe"]) && File.Exists(Path.Combine(f.Install,"native","new.dll")) &&
                    !File.Exists(Path.Combine(f.Install,"old-only.txt")) && File.ReadAllBytes(Path.Combine(f.Install,"same.dll")).SequenceEqual(good.Files["same.dll"]),
                    "the installation holds the new release's files after the restart");

                Environment.SetEnvironmentVariable(UpdateFeed.Switch,"0");
                server.Forget();
                r = Check(f);
                Need(r.Outcome == UpdateFeed.Off && server.Seen.Count == 0,"COROQ_LAUNCHER_UPDATES=0: no request at all");
                Environment.SetEnvironmentVariable(UpdateFeed.Switch,null);

                var h = Prepare(root,"feed-channels",server);
                var stable = Make(keys,new Published { Version = older, Files = Tree(older,true) });
                var testers = Make(keys,new Published { Version = newer + "-test.1", Files = Tree(newer + "-test.1",true), Channel = "testers", Pre = true });
                releases.Clear(); releases.Add(stable); releases.Add(testers);
                latest = Answer.Json(ReleaseJson(server,stable));
                string list = "[" + ReleaseJson(server,testers) + "," + ReleaseJson(server,stable) + "]";
                using (var lister = new Server(asked => asked.Path == "/api/v1/repos/InternalEXE/coroq/releases" ? Answer.Json(list) : null)) {
                    var forList = UpdateSource.Parse(lister.Prefix + "InternalEXE/coroq",true);
                    var beta = UpdateFeed.Check(new UpdateFeed.Options { Source = forList, Store = h.Store, Current = current, Channel = "beta" });
                    Need(beta.Outcome == UpdateFeed.Current && lister.Seen.Count == 1 && lister.Seen[0].Query.Contains("limit="),
                        "the beta channel reads the release list and leaves -test pre-releases: " + Said(beta));
                    var test = UpdateFeed.Check(new UpdateFeed.Options { Source = forList, Store = h.Store, Current = current, Channel = "testers" });
                    Need(test.Version == newer + "-test.1" && test.Outcome == UpdateFeed.Refused,
                        "the testers channel takes the -test pre-release (its files live on another host here, so they are refused): " + Said(test));
                }
                var stableOnly = Check(h,"stable");
                Need(stableOnly.Outcome == UpdateFeed.Current,"the stable channel reads releases/latest only: " + Said(stableOnly));
            }
        }
        Console.WriteLine("updateFeed: a 404 quiet, an older release ignored, the ETag sent back, a forged payload, k1 or pq1 alone, an expired or mislabelled update refused, " +
            "another host and a redirect away refused, an oversize package (announced or chunked) and oversize answers refused, a newer release resumed, checked, staged " +
            "and applied by the existing path, COROQ_LAUNCHER_UPDATES=0, the channels and COROQ_UPDATE_SOURCE");
    }
    static Server serverOf;
    static Process Wait() {
        return Process.Start(new ProcessStartInfo(Path.Combine(Environment.SystemDirectory,"cmd.exe"),"/c ping -n 2 127.0.0.1 >nul") { UseShellExecute = false, CreateNoWindow = true });
    }

    static void Sources() {
        var d = UpdateSource.Parse(UpdateSource.Default,false);
        Need(d != null && d.Root.AbsoluteUri == "https://git.gtahub.st/" && d.Owner == "InternalEXE" && d.Repo == "coroq" && !d.Overridden &&
            d.Releases(true).AbsoluteUri == "https://git.gtahub.st/api/v1/repos/InternalEXE/coroq/releases/latest" &&
            d.Releases(false).AbsoluteUri == "https://git.gtahub.st/api/v1/repos/InternalEXE/coroq/releases?draft=false&limit=20","the default source");
        foreach (string bad in new[]{ "http://git.gtahub.st/InternalEXE/coroq", "https://user:secret@git.gtahub.st/InternalEXE/coroq", "https://git.gtahub.st/InternalEXE",
            "https://git.gtahub.st/InternalEXE/coroq/extra", "https://git.gtahub.st/InternalEXE/coroq?x=1", "https://git.gtahub.st/InternalEXE/coroq#top", "ftp://host/a/b",
            "https://git.gtahub.st/../coroq", "not a url", "" })
            Need(UpdateSource.Parse(bad,true) == null,"a source refused: " + bad);
        Need(UpdateSource.Parse("http://127.0.0.1:8123/a/b",true) != null && UpdateSource.Parse("http://localhost:8123/a/b/",true) != null &&
            UpdateSource.Parse("https://forge.example/team/coroq",true) != null,"loopback over HTTP for tests, HTTPS elsewhere");
        Need(d.Asset(new Uri("https://git.gtahub.st/InternalEXE/coroq/raw/branch/downloads/v9.9.9/Coroq-9.9.9-update.zip")) &&
            d.Asset(new Uri("https://git.gtahub.st/InternalEXE/coroq/releases/download/v9.9.9/coroq-update.json")) && d.Asset(new Uri("https://git.gtahub.st/attachments/abc")) &&
            !d.Asset(new Uri("https://git.gtahub.st/someone/else/raw/branch/downloads/x.zip")) && !d.Asset(new Uri("https://cdn.example/InternalEXE/coroq/raw/x.zip")) &&
            !d.Asset(new Uri("http://git.gtahub.st/InternalEXE/coroq/raw/x.zip")) && !d.Asset(new Uri("https://git.gtahub.st:8443/InternalEXE/coroq/raw/x.zip")) &&
            !d.Asset(new Uri("https://git.gtahub.st/InternalEXE/coroq/raw/../../someone/else/raw/x.zip")),"downloads: the forge's release files and raw paths of the repository only");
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
        if (!Product.Tester) {
            Need(UpdateFeed.ChannelFor("1.2.8",false) == "stable" && UpdateFeed.ChannelFor("1.2.8",true) == "beta" && UpdateFeed.ChannelFor("1.3.0-beta.1",false) == "beta" &&
                UpdateFeed.ChannelFor("1.3.0-test.2",false) == "testers","stable, beta and testers");
        }
        Need(UpdateFeed.Accepts("stable","stable") && !UpdateFeed.Accepts("stable","beta") && !UpdateFeed.Accepts("stable","testers") &&
            UpdateFeed.Accepts("beta","stable") && UpdateFeed.Accepts("beta","beta") && !UpdateFeed.Accepts("beta","testers") &&
            UpdateFeed.Accepts("testers","stable") && UpdateFeed.Accepts("testers","beta") && UpdateFeed.Accepts("testers","testers") && !UpdateFeed.Accepts("testers",null),"what each channel takes");
        Func<string,bool,string> of = (tag,pre) => new FeedRelease { Tag = tag, Pre = pre }.Channel;
        Need(of("v1.3.0",false) == "stable" && of("v1.3.0",true) == "beta" && of("v1.3.0-test.4",true) == "testers" && of("v1.3.0-test.4",false) == null &&
            of("1.3.0",false) == null && of("v01.3.0",false) == null,"Forgejo's prerelease flag and the tag give the channel");
    }

    internal static void Tool(string root) {
        string dir = Environment.GetEnvironmentVariable("COROQ_TEST_UPDATE_TOOL_DIR");
        if (String.IsNullOrEmpty(dir)) { Console.WriteLine("updateFeedTool: no make-update.sh output given (COROQ_TEST_UPDATE_TOOL_DIR); nothing to check"); return; }
        using (new Saved()) {
            UpdateKeys.TestKeysForTests = Environment.GetEnvironmentVariable("COROQ_UPDATE_TEST_KEY") != null;
            Environment.SetEnvironmentVariable(UpdateFeed.Switch,null);
            string text = File.ReadAllText(Path.Combine(dir,UpdateFeed.ManifestName),Encoding.UTF8);
            var signed = Files.Json.Deserialize<SignedChannel>(text);
            var m = Files.Json.Deserialize<UpdateManifest>(Encoding.UTF8.GetString(Convert.FromBase64String(signed.payload)));
            byte[] zip = File.ReadAllBytes(Path.Combine(dir,m.package.path));
            string install = Path.Combine(dir,"install"), from = File.ReadAllText(Path.Combine(dir,"from.txt")).Trim();
            var tool = new Published { Version = m.version, Pre = m.channel != "stable", Signed = text, Zip = zip };
            using (var server = new Server(asked => {
                if (asked.Path.StartsWith("/api/v1/repos/InternalEXE/coroq/releases",StringComparison.Ordinal))
                    return Answer.Json(tool.Pre ? "[" + ReleaseJson(serverOf,tool).Replace(tool.PackageName,m.package.path) + "]" : ReleaseJson(serverOf,tool).Replace(tool.PackageName,m.package.path));
                if (asked.Path.EndsWith("/" + UpdateFeed.ManifestName,StringComparison.Ordinal)) return new Answer { Body = Encoding.UTF8.GetBytes(text), Type = "application/octet-stream" };
                if (asked.Path.EndsWith("/" + m.package.path,StringComparison.Ordinal)) return Answer.Bytes(zip);
                return null;
            })) {
                serverOf = server;
                string updates = Path.Combine(root,"tool-updates");
                Updater.RootForTests = updates;
                var store = new UpdateStore(updates,install);
                var r = UpdateFeed.Check(new UpdateFeed.Options { Source = UpdateSource.Parse(server.Prefix + "InternalEXE/coroq",true), Store = store, Current = from, Channel = m.channel });
                Need(r.Outcome == UpdateFeed.Staged && r.Version == m.version,"make-update.sh's files staged by the launcher: " + Said(r));
                string outcome = Updater.Run(store,"v" + m.version,0,folder => { Updater.Confirm(store,m.version); return Wait(); },TimeSpan.FromSeconds(30));
                Need(outcome == "confirmed","make-update.sh's update applied: " + outcome);
                foreach (var file in m.files)
                    Need(Updater.HashFile(Path.Combine(install,UpdateManifest.Local(file.path))) == file.sha256,"installed as signed: " + file.path);
            }
            Console.WriteLine("updateFeedTool: " + m.version + " (" + m.channel + ", " + m.files.Count + " files, package " + zip.Length + " bytes) from make-update.sh verified, staged over " +
                from + " and applied");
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
            var keys = UpdateFeedChecks.TrustTestKeys();
            Environment.SetEnvironmentVariable(UpdateFeed.Switch,null);
            Environment.SetEnvironmentVariable("COROQ_UPDATE_ISOLATION",null);
            string newer = UpdateFeedChecks.Newer(Product.Version);
            var release = UpdateFeedChecks.Make(keys,new UpdateFeedChecks.Published { Version = newer, Files = new Dictionary<string,byte[]> { {"Coroq.exe",Encoding.UTF8.GetBytes("x")} } });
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
                var toggle = Logical(shell.stage).OfType<System.Windows.Controls.CheckBox>().FirstOrDefault(c => NameOf(c) == shell.T("updateAuto"));
                need(toggle != null && toggle.IsChecked == false,"Check for updates automatically, off as saved");
                var restart = Logical(shell.stage).OfType<System.Windows.Controls.Button>().FirstOrDefault(b => NameOf(b) == shell.T("updateRestart"));
                need(restart != null,"Restart now on the Updates page");

                string asked = null;
                UpdateFeed.HelperProbe = (s,tag) => { asked = tag; return true; };
                shell.playing = true;
                shell.FeedRestart();
                need(asked == null && LogicalTexts(shell.toastHost).Contains(shell.T("updateBusy")),"during a game the update waits: nothing applied");
                shell.playing = false;
                shell.FeedRestart();
                need(asked == release.Tag,"the game closed: the existing helper applies the staged update (" + (asked ?? "none") + ")");

                shell.feedReady = null;
                shell.playing = true;
                var shown = shell.feedToast;
                shell.FeedDone(new FeedResult { Outcome = UpdateFeed.Staged, Version = newer, Line = "staged", Fresh = true, When = DateTime.UtcNow },false);
                need(shell.feedToast == shown && shell.feedReady == newer,"a release staged during a game: no prompt while it runs");
                shell.playing = false;
                Pump(() => shell.feedToast != shown && shell.feedToast != null && shell.feedToast.Parent != null,9000);
                need(shell.feedToast != shown && shell.feedToast != null && shell.feedToast.Parent != null,"a release staged during a game: the restart offered once it closes");

                toggle.IsChecked = true;
                toggle.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
                Pump(() => shell.feedChecks == 1 && !shell.feedRunning,15000);
                need(shell.prefs.updateChecks && shell.feedChecks == 1 && server.Seen.Count == 1 && shell.feedResult.Outcome == UpdateFeed.Staged,
                    "turned on: one check at once (" + (shell.feedResult == null ? "none" : shell.feedResult.Line) + ")");
                shell.OnActivated(EventArgs.Empty);
                Pump(() => false,300);
                need(shell.feedChecks == 1,"back to the window within a minute: no second check");
                shell.feedLast = DateTime.UtcNow.AddMinutes(-2);
                shell.OnActivated(EventArgs.Empty);
                Pump(() => shell.feedChecks == 2 && !shell.feedRunning,15000);
                need(shell.feedChecks == 2 && server.Seen.Count == 2,"back to the window after a minute: checked again");
                shell.Close();
            }
        }
        Console.WriteLine("updateFeedShell: checks off by the switch (none at start or on return), a staged update offered at start, applied by the helper only once the game closed, " +
            "a release staged during a game offered after it, one check when turned on, the window's return checked at most once a minute, a 10-minute timer");
    }
}
}
