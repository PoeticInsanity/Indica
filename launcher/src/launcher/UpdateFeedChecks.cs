// Copyright (C) 2026 the Indica contributors.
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
using System.Windows.Controls;

namespace Coroq {
internal static class UpdateFeedChecks {
    const string Suite = "updateFeed";
    internal const string Current = "0.3.0-rc.1", Rc2 = "0.3.0-rc.2", Stable = "0.3.0";
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException(Suite + ": " + what); }
    internal static readonly byte[] TestSeed = Encoding.UTF8.GetBytes("indica-update-self-test-key-0001");
    internal static readonly string TestPublicKeyHex = Hex(Ed25519.PublicKey(TestSeed));

    internal static string Hex(byte[] bytes) { return BitConverter.ToString(bytes).Replace("-","").ToLowerInvariant(); }
    internal static string Sha(byte[] bytes) {
        using (var sha = System.Security.Cryptography.SHA256.Create()) return Hex(sha.ComputeHash(bytes));
    }
    internal static byte[] Text(string s) { return Encoding.UTF8.GetBytes(s); }
    internal static string Newer(string current,int step = 1) {
        ReleaseNumber n = ReleaseNumber.Parse(current);
        if (n == null) return current;
        if (n.Pre != null) return n.Core.ToString(3) + "-" + n.Pre + "." + (n.PreNumber + step).ToString(CultureInfo.InvariantCulture);
        return n.Core.Major.ToString(CultureInfo.InvariantCulture) + "." + n.Core.Minor.ToString(CultureInfo.InvariantCulture) + "." +
            (n.Core.Build + step).ToString(CultureInfo.InvariantCulture);
    }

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
        internal static Answer Missing() { return new Answer { Status = 404, Body = Encoding.UTF8.GetBytes("{\"message\":\"Not Found\"}") }; }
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
        readonly bool testRun = UpdateSource.TestRun;
        readonly string testKey = UpdateSource.TestKeyPublicHex;
        readonly Func<UpdateStore,string,bool> helper = UpdateFeed.HelperProbe;
        readonly Dictionary<string,string> variables = new Dictionary<string,string>(StringComparer.Ordinal);
        static readonly string[] Names = { UpdateSource.Variable, UpdateFeed.Switch, "COROQ_UPDATE_ISOLATION", KeptVersion.Switch, "COROQ_UPDATE_MIRROR", "COROQ_UPDATE_ATTACHED" };
        internal Saved() {
            foreach (string n in Names) variables[n] = Environment.GetEnvironmentVariable(n);
            UpdateSource.TestRun = true;
            UpdateSource.TestKeyPublicHex = TestPublicKeyHex;
        }
        public void Dispose() {
            Updater.RootForTests = root; UpdateSource.TestRun = testRun; UpdateSource.TestKeyPublicHex = testKey; UpdateFeed.HelperProbe = helper;
            foreach (var pair in variables) Environment.SetEnvironmentVariable(pair.Key,pair.Value);
        }
    }

    internal sealed class Published {
        internal string Version, Tag, Channel, Notes;
        internal Dictionary<string,byte[]> Files;
        internal byte[] Zip;
        internal string PackageName { get { return IndicaUpdate.PayloadAsset; } }
        internal long PayloadSize { get { return Zip == null ? 0 : Zip.Length; } }
        internal string Sha256 { get { return Zip == null ? null : Sha(Zip); } }
        internal string PayloadPath { get { return "/files/" + Version + "/" + IndicaUpdate.PayloadAsset; } }
        internal string FeedPath(string channel = null) { return "/feed/" + (channel ?? Channel) + "/latest.json"; }
    }
    internal static byte[] ZipOf(Dictionary<string,byte[]> files) {
        using (var memory = new MemoryStream()) {
            using (var zip = new ZipArchive(memory,ZipArchiveMode.Create,true))
                foreach (var pair in files.OrderBy(f => f.Key,StringComparer.Ordinal)) {
                    var entry = zip.CreateEntry(pair.Key,CompressionLevel.Optimal);
                    using (var s = entry.Open()) s.Write(pair.Value,0,pair.Value.Length);
                }
            return memory.ToArray();
        }
    }
    internal static Published Make(Published r) {
        if (r.Zip != null) return r;
        if (r.Files == null) r.Files = new Dictionary<string,byte[]>(StringComparer.Ordinal);
        if (!r.Files.ContainsKey(UpdateManifest.FileList)) Listed(r.Files,false);
        if (r.Tag == null) r.Tag = "v" + r.Version;
        if (r.Channel == null) r.Channel = IndicaUpdate.DefaultChannel(r.Version);
        if (r.Notes == null) r.Notes = "Indica " + r.Version + " notes";
        r.Zip = ZipOf(r.Files);
        return r;
    }
    internal static Dictionary<string,byte[]> Tree(string version,bool newer) {
        var files = new Dictionary<string,byte[]>(StringComparer.Ordinal) {
            {ProductNames.Launcher,Text("main " + version)},
            {ProductNames.Desktop,Text("desktop " + version + new string('d',70000))},
            {"shared.dll",Text("unchanged library")},
            {"docs/script-hooks.md",Text("script hooks " + version)},
            {"docs/mods.md",Text("mods " + version)},
            {"licenses/GPL-3.0.txt",Text("license text fixed")},
            {"native/shader-replace/demo.dxil",Text("shader " + version)},
            {"runtime/marker.txt",Text("runtime marker")},
            {"native/tool.dll",Text("tool " + version)} };
        if (newer) files["native/new.dll"] = Text("added in " + version);
        else {
            files["old-only.txt"] = Text("left by " + version);
            files[ProductNames.Setup] = Text("setup " + version);
        }
        return Listed(files,true);
    }
    internal static Dictionary<string,byte[]> Listed(Dictionary<string,byte[]> files,bool hashes) {
        var names = files.Keys.Where(k => k != UpdateManifest.FileList).OrderBy(k => k,StringComparer.Ordinal).ToList();
        string sums = !hashes ? "" : "\"sha256\":{" + String.Join(",",names.Select(n => "\"" + n + "\":\"" + Sha(files[n]) + "\"")) + "},";
        var all = names.Concat(new[]{ UpdateManifest.FileList }).OrderBy(k => k,StringComparer.Ordinal).ToList();
        files[UpdateManifest.FileList] = Encoding.UTF8.GetBytes("{\"format\":1," + sums + "\"files\":[" + String.Join(",",all.Select(n => "\"" + n + "\"")) + "]}");
        return files;
    }

    static void JsonString(StringBuilder sb,string value) {
        sb.Append('"');
        foreach (char c in value ?? "") {
            switch (c) {
                case '"': sb.Append("\\\""); break;
                case '\\': sb.Append("\\\\"); break;
                case '\b': sb.Append("\\b"); break;
                case '\f': sb.Append("\\f"); break;
                case '\n': sb.Append("\\n"); break;
                case '\r': sb.Append("\\r"); break;
                case '\t': sb.Append("\\t"); break;
                default:
                    if (c < 0x20) sb.Append("\\u").Append(((int)c).ToString("x4",CultureInfo.InvariantCulture));
                    else sb.Append(c);
                    break;
            }
        }
        sb.Append('"');
    }
    internal static string Canonical(IDictionary<string,string> fields) {
        return "indica-update-v2\n" + fields["schema"] + "\n" + fields["channel"] + "\n" + fields["version"] + "\n" + fields["build_id"] + "\n" +
            fields["published"] + "\n" + fields["payload_url"] + "\n" + fields["payload_sha256"] + "\n" + fields["payload_size"] + "\n" + fields["notes"];
    }
    internal static string SignFields(IDictionary<string,string> fields,byte[] seed = null) {
        var all = new Dictionary<string,string>(fields,StringComparer.Ordinal);
        all["signature"] = Hex(Ed25519.Sign(seed ?? TestSeed,Encoding.UTF8.GetBytes(Canonical(all))));
        var sb = new StringBuilder();
        sb.Append("{");
        bool first = true;
        foreach (string key in new[]{ "schema","channel","version","build_id","published","notes","payload_url","payload_sha256","payload_size","signature" }) {
            if (!first) sb.Append(",");
            first = false;
            sb.Append("\"").Append(key).Append("\":");
            bool integer = key == "schema" || key == "payload_size";
            if (integer) sb.Append(all[key]); else JsonString(sb,all[key]);
        }
        sb.Append("}");
        return sb.ToString();
    }
    internal static Dictionary<string,string> Fields(string prefix,Published release,string channel = null,string version = null,string payloadUrl = null,
        string notes = null,string buildId = null,string published = null,string payloadSha = null,long? payloadSize = null,string schema = null) {
        var f = new Dictionary<string,string>(StringComparer.Ordinal);
        f["schema"] = schema ?? IndicaUpdate.FeedSchema.ToString(CultureInfo.InvariantCulture);
        f["channel"] = channel ?? release.Channel;
        f["version"] = version ?? release.Version;
        f["build_id"] = buildId ?? "000000000000-20261224100000";
        f["published"] = published ?? "2026-12-24T10:00:00Z";
        f["notes"] = notes ?? release.Notes ?? "Indica notes";
        f["payload_url"] = payloadUrl ?? (prefix + "files/" + (version ?? release.Version) + "/" + IndicaUpdate.PayloadAsset);
        f["payload_sha256"] = payloadSha ?? release.Sha256;
        f["payload_size"] = (payloadSize ?? release.PayloadSize).ToString(CultureInfo.InvariantCulture);
        return f;
    }
    internal static string FeedJson(string prefix,Published release,string channel = null,string version = null,string payloadUrl = null,
        string notes = null,string buildId = null,string published = null,string payloadSha = null,long? payloadSize = null,string schema = null,
        byte[] seed = null,Action<Dictionary<string,string>> tweak = null) {
        var f = Fields(prefix,release,channel,version,payloadUrl,notes,buildId,published,payloadSha,payloadSize,schema);
        if (tweak != null) tweak(f);
        return SignFields(f,seed);
    }
    internal static string FeedJson(Server server,Published release,string channel = null,string version = null,string payloadUrl = null,
        string notes = null,string buildId = null,string published = null,string payloadSha = null,long? payloadSize = null,string schema = null,
        byte[] seed = null,Action<Dictionary<string,string>> tweak = null) {
        return FeedJson(server.Prefix,release,channel,version,payloadUrl,notes,buildId,published,payloadSha,payloadSize,schema,seed,tweak);
    }

    internal sealed class Bench : IDisposable {
        internal readonly string Root, Install, Updates;
        internal readonly UpdateStore Store;
        internal readonly Published Release;
        internal readonly Dictionary<string,string> Vars = new Dictionary<string,string>();
        internal Bench(string root,Published release,bool installOld = true) {
            Root = root; Install = Directory.CreateDirectory(Path.Combine(root,"install")).FullName; Updates = Path.Combine(root,"updates");
            Store = new UpdateStore(Updates,Install);
            Release = Make(release);
            if (installOld) {
                foreach (var pair in Tree(Current,false)) {
                    string file = Path.Combine(Install,UpdateManifest.Local(pair.Key));
                    Directory.CreateDirectory(Path.GetDirectoryName(file));
                    File.WriteAllBytes(file,pair.Value);
                }
                File.WriteAllText(Path.Combine(Install,"user.toml"),"mine");
            }
        }
        internal UpdateSource Source(Server server,string channel = "rc") {
            return UpdateSource.Parse(server.Prefix + "feed/" + channel + "/latest.json",true);
        }
        internal FeedResult Check(Server server,string channel = "rc",string current = Current,bool manual = true,long most = UpdateFeed.MostPackage,
            Func<bool> stop = null,Action<string,long,long> progress = null) {
            return UpdateFeed.Check(new UpdateFeed.Options { Source = Source(server,channel), Store = Store, Current = current, Channel = channel, Manual = manual,
                Most = most, Stop = stop, Progress = progress, Home = null });
        }
        public void Dispose() {}
    }
    static Answer Routes(Server server,Published release,Func<Request,Answer> extra = null) {
        return null;
    }
    static Func<Request,Answer> Router(Server[] holder,Published release,string channel = null,Func<Request,Answer> extra = null) {
        return asked => {
            if (extra != null) { var answer = extra(asked); if (answer != null) return answer; }
            if (asked.Path == release.FeedPath(channel)) return Answer.Json(FeedJson(holder[0],release,channel));
            if (asked.Path == release.PayloadPath) return Answer.Bytes(release.Zip);
            return null;
        };
    }
    static Server NewServer(Func<Server,Request,Answer> route) {
        Server server = null;
        server = new Server(asked => route(server,asked));
        return server;
    }
    internal static Server Serve(Published release,string channel = null,Func<Request,Answer> extra = null) {
        var holder = new Server[1];
        holder[0] = new Server(Router(holder,release,channel,extra));
        return holder[0];
    }
    internal static Process Wait() {
        return Process.Start(new ProcessStartInfo(Path.Combine(Environment.SystemDirectory,"cmd.exe"),"/c ping -n 2 127.0.0.1 >nul") { UseShellExecute = false, CreateNoWindow = true });
    }

    // RFC 8032 section 7.1 test vector 1, strict verification and signing self-check.
    static void Ed25519Vector() {
        byte[] seed = IndicaUpdate.HexBytes("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60");
        byte[] pub = IndicaUpdate.HexBytes("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
        byte[] sig = IndicaUpdate.HexBytes("e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b");
        Need(Ed25519.PublicKey(seed).SequenceEqual(pub),"RFC8032 public key");
        byte[] made = Ed25519.Sign(seed,new byte[0]);
        Need(made.SequenceEqual(sig),"RFC8032 signature");
        Need(Ed25519.Verify(pub,new byte[0],sig),"RFC8032 verify");
        Need(!Ed25519.Verify(pub,new byte[]{1},sig),"RFC8032 message tamper");
        byte[] bad = (byte[])sig.Clone(); bad[0] ^= 1;
        Need(!Ed25519.Verify(pub,new byte[0],bad),"RFC8032 signature tamper");
        byte[] high = (byte[])sig.Clone();
        for (int i = 32; i < 64; i++) high[i] = 0xff;
        Need(!Ed25519.Verify(pub,new byte[0],high),"non-canonical S refused");
        byte[] identity = new byte[32]; identity[0] = 1;
        Need(!Ed25519.Verify(identity,new byte[0],sig),"small-order public key refused");
        byte[] zero = new byte[64];
        Need(!Ed25519.Verify(pub,new byte[0],zero),"identity signature refused");
        byte[] bigY = new byte[32]; for (int i = 0; i < 32; i++) bigY[i] = 0xff;
        Need(!Ed25519.Verify(bigY,new byte[0],sig),"non-canonical public key y refused");
        byte[] smallR = new byte[64]; smallR[0] = 1;
        Need(!Ed25519.Verify(pub,new byte[0],smallR),"small-order R refused");
        byte[] lS = new byte[64]; Array.Copy(sig,0,lS,0,32);
        byte[] lBytes = { 0xed,0xd3,0xf5,0x5c,0x1a,0x63,0x12,0x58,0xd6,0x9c,0xf7,0xa2,0xde,0xf9,0xde,0x14,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0x10 };
        Array.Copy(lBytes,0,lS,32,32);
        Need(!Ed25519.Verify(pub,new byte[0],lS),"non-canonical S == L refused");
        Console.WriteLine("updateFeed: RFC8032 Ed25519 test vector, strict constant-time verification checks");
    }

    static void Sources() {
        Need(IndicaUpdate.PublicKeyHex == "df891c2727a8a82d8253a4b4d0a961e536be6f2068b2d571a164a3cce1078edd","embedded public key");
        Need(IndicaUpdate.FeedUrl("stable") == "https://raw.githubusercontent.com/PoeticInsanity/Indica/indica-update-stable/latest.json" &&
            IndicaUpdate.FeedUrl("rc") == "https://raw.githubusercontent.com/PoeticInsanity/Indica/indica-update-rc/latest.json" &&
            IndicaUpdate.PayloadUrl("0.3.0-rc.2") == "https://github.com/PoeticInsanity/Indica/releases/download/v0.3.0-rc.2/indica-payload.zip","exact Indica feed and payload URLs");
        foreach (string good in new[]{ IndicaUpdate.FeedUrl("stable"), IndicaUpdate.FeedUrl("rc"), "http://127.0.0.1:8123/feed/rc/latest.json" })
            Need(UpdateSource.Parse(good,true) != null,"source accepted: " + good);
        foreach (string bad in new[]{ "https://git.gtahub.st/InternalEXE/coroq", "https://github.com/EternalEXE/coroq", "https://github.com/PoeticInsanity/Indica",
            "https://raw.githubusercontent.com/PoeticInsanity/Indica/feed-stable/latest.json", "https://raw.githubusercontent.com/PoeticInsanity/Indica/feed-experimental/latest.json",
            "https://raw.githubusercontent.com/PoeticInsanity/Indica/indica-update-rc/other.json", "https://raw.githubusercontent.com/PoeticInsanity/Indica/indica-update-rc/latest.json?x=1",
            "https://raw.githubusercontent.com/PoeticInsanity/Indica/indica-update-rc/latest.json#x", "https://user@raw.githubusercontent.com/PoeticInsanity/Indica/indica-update-rc/latest.json",
            "http://raw.githubusercontent.com/PoeticInsanity/Indica/indica-update-rc/latest.json", "http://localhost:8123/feed/rc/latest.json",
            "http://127.0.0.1:8123/feed/rc/latest.json?x=1", "http://127.0.0.1:8123/feed/rc/latest.json#x", "https://forge.example/team/Indica", "" })
            Need(UpdateSource.Parse(bad,true) == null,"source refused: " + bad);
        var prod = UpdateSource.Parse(IndicaUpdate.FeedUrl("rc"),true);
        Need(prod != null && prod.AcceptsChannel("rc") && !prod.AcceptsChannel("stable") && prod.FeedUri("rc").AbsoluteUri == IndicaUpdate.FeedUrl("rc") && prod.FeedUri("stable") == null,"production override channel locked");
        var loop = UpdateSource.Parse("http://127.0.0.1:8123/feed/rc/latest.json",true);
        Need(loop != null && loop.Loopback && loop.AcceptsChannel("rc") && loop.AcceptsChannel("stable"),"loopback source observed");
        string expected = IndicaUpdate.PayloadUrl("0.3.0-rc.2");
        Need(prod.AcceptsPayloadUrl(new Uri(expected),"0.3.0-rc.2"),"production payload URL accepted");
        foreach (string bad in new[]{ "https://git.gtahub.st/InternalEXE/coroq/releases/download/v0.3.0-rc.2/indica-payload.zip",
            "https://github.com/EternalEXE/coroq/releases/download/v0.3.0-rc.2/indica-payload.zip", "https://github.com/PoeticInsanity/Indica/releases/download/v0.3.0-rc.3/indica-payload.zip",
            "https://github.com/PoeticInsanity/Indica/releases/download/v0.3.0-rc.2/other.zip", expected + "?x=1", expected + "#x",
            expected.Replace("https://","http://"), expected.Replace("github.com","user@github.com"), "https://github.com:444/PoeticInsanity/Indica/releases/download/v0.3.0-rc.2/indica-payload.zip" })
            Need(!prod.AcceptsPayloadUrl(new Uri(bad),"0.3.0-rc.2"),"production payload URL refused: " + bad);
        var payload = new Uri(IndicaUpdate.PayloadUrl("0.3.0-rc.2"));
        Need(prod.AcceptsPayloadHop(payload,0,new SignedFeed { Version = "0.3.0-rc.2" }),"production payload hop 0");
        foreach (string asset in new[]{ "https://release-assets.githubusercontent.com/github-production-release-asset/1/2?x=1", "https://objects.githubusercontent.com/abc?y=2" }) {
            var feed = new SignedFeed { Version = "0.3.0-rc.2" };
            Need(prod.AcceptsPayloadHop(new Uri(asset),1,feed),"GitHub asset CDN redirect accepted: " + asset);
            Need(!prod.AcceptsPayloadHop(new Uri(asset),2,feed),"second GitHub redirect refused: " + asset);
        }
        var f2 = new SignedFeed { Version = "0.3.0-rc.2" };
        foreach (string bad in new[]{ "https://release-assets.githubusercontent.com.evil/1", "https://evil-release-assets.githubusercontent.com/1", "http://release-assets.githubusercontent.com/1",
            "https://release-assets.githubusercontent.com:444/1", "https://user@release-assets.githubusercontent.com/1", "https://github.com/PoeticInsanity/Indica/releases/download/v0.3.0-rc.2/indica-payload.zip" })
            Need(!prod.AcceptsPayloadHop(new Uri(bad),1,f2),"payload redirect refused: " + bad);
        Need(loop.AcceptsPayloadUrl(new Uri("http://127.0.0.1:8123/files/x/indica-payload.zip"),"0.3.0-rc.2"),"loopback payload accepted");
        Need(!loop.AcceptsPayloadUrl(new Uri("http://127.0.0.1:8124/files/x/indica-payload.zip"),"0.3.0-rc.2") &&
            !loop.AcceptsPayloadUrl(new Uri("http://127.0.0.1:8123/files/x/indica-payload.zip?x=1"),"0.3.0-rc.2") &&
            !loop.AcceptsPayloadUrl(new Uri("https://github.com/PoeticInsanity/Indica/releases/download/v0.3.0-rc.2/indica-payload.zip"),"0.3.0-rc.2"),"loopback payload must stay on the test origin");
        string saved = Environment.GetEnvironmentVariable(UpdateSource.Variable), savedHeadless = Environment.GetEnvironmentVariable("COROQ_TEST_HEADLESS");
        try {
            UpdateSource.TestRun = true;
            Environment.SetEnvironmentVariable(UpdateSource.Variable,null);
            Need(UpdateSource.Current == null,"self-tests never use the production default source");
            var prodSource = UpdateSource.Production();
            Need(prodSource != null && !prodSource.Loopback && prodSource.FeedUri("rc").AbsoluteUri == IndicaUpdate.FeedUrl("rc") &&
                prodSource.FeedUri("stable").AbsoluteUri == IndicaUpdate.FeedUrl("stable") && !prodSource.Overridden,"production default source is the Indica rc/stable feeds");
            Environment.SetEnvironmentVariable(UpdateSource.Variable,"https://git.gtahub.st/InternalEXE/coroq");
            Need(UpdateSource.Current == null,"an invalid override turns updates off instead of falling back");
            Environment.SetEnvironmentVariable(UpdateSource.Variable,"http://127.0.0.1:8123/feed/rc/latest.json");
            var o = UpdateSource.Current;
            Need(o != null && o.Loopback && o.Overridden && o.FeedUri("rc").AbsoluteUri == "http://127.0.0.1:8123/feed/rc/latest.json","loopback override read in self-test");
            Environment.SetEnvironmentVariable(UpdateSource.Variable,IndicaUpdate.FeedUrl("stable"));
            Need(UpdateSource.Current == null,"production HTTPS override not used in self-test");
            var fixedSource = UpdateSource.Parse(IndicaUpdate.FeedUrl("stable"),true);
            Need(fixedSource != null && fixedSource.AcceptsChannel("stable") && !fixedSource.AcceptsChannel("rc"),"allowlisted Indica feed override accepted for matching channel only");
            // Normal (non-test) launch: loopback override is refused; only exact allowlisted Indica HTTPS feeds are accepted.
            UpdateSource.TestRun = false;
            Environment.SetEnvironmentVariable("COROQ_TEST_HEADLESS",null);
            Environment.SetEnvironmentVariable(UpdateSource.Variable,"http://127.0.0.1:8123/feed/rc/latest.json");
            Need(UpdateSource.Current == null,"a normal launch refuses a loopback COROQ_UPDATE_SOURCE override");
            Environment.SetEnvironmentVariable(UpdateSource.Variable,IndicaUpdate.FeedUrl("rc"));
            var releaseSource = UpdateSource.Current;
            Need(releaseSource != null && !releaseSource.Loopback && releaseSource.AcceptsChannel("rc") && !releaseSource.AcceptsChannel("stable"),"a normal launch accepts an exact allowlisted Indica HTTPS feed override");
            Environment.SetEnvironmentVariable(UpdateSource.Variable,"https://git.gtahub.st/InternalEXE/coroq");
            Need(UpdateSource.Current == null,"a normal launch refuses an upstream override");
            UpdateSource.TestRun = true;
        } finally {
            Environment.SetEnvironmentVariable(UpdateSource.Variable,saved);
            Environment.SetEnvironmentVariable("COROQ_TEST_HEADLESS",savedHeadless);
        }
        Need(IndicaUpdate.Display("0.3.0-rc.2") == "0.3.0 RC.2" && IndicaUpdate.Display("0.4.0-alpha.1") == "0.4.0 Alpha 1" && IndicaUpdate.Display("0.3.0") == "0.3.0","display version");
        Need(IndicaUpdate.DefaultChannel("0.3.0-rc.2") == "rc" && IndicaUpdate.DefaultChannel("0.3.0") == "stable","default channel by version");
        Need(IndicaUpdate.Accepts("rc","0.3.0-rc.2") && !IndicaUpdate.Accepts("stable","0.3.0-rc.2") && IndicaUpdate.Accepts("stable","0.3.0") && !IndicaUpdate.Accepts("rc","0.3.0"),"channel/version pairing");
        Need(IndicaUpdate.Accepts("rc","0.3.0-rc.1") && !IndicaUpdate.Accepts("rc","0.3.0-rc.0") && IndicaUpdate.Accepts("rc","0.3.0-alpha.1") &&
            !IndicaUpdate.Accepts("rc","0.3.0-alpha.0") && !IndicaUpdate.Accepts("rc","0.3.0-beta.1") &&
            !IndicaUpdate.Accepts("rc","0.3.0-test.1") && !IndicaUpdate.Accepts("rc","0.3.0-exp.5"),"rc channel accepts alpha.N and rc.N with N >= 1");
        string guardChannel; ReleaseNumber guardNumber;
        Need(!IndicaUpdate.Accepts("stable","1.5.0") && !IndicaUpdate.Accepts("rc","1.5.0-rc.1") && !IndicaUpdate.ChannelOf("1.5.0",out guardChannel,out guardNumber),"major 0 guard rejects upstream 1.x versions");
        Need(UpdateFeed.ChannelFor("0.3.0-rc.2",new Preferences()) == "rc" && UpdateFeed.ChannelFor("0.3.0",new Preferences()) == "stable" &&
            UpdateFeed.ChannelFor("0.3.0",new Preferences { updateChannel = "rc" }) == "rc" && UpdateFeed.ChannelFor("0.3.0-rc.2",new Preferences { updateChannel = "stable" }) == "stable","channel selection and explicit setting");
        var legacy = new Preferences { updateChannel = "beta" }; legacy.Validate(Path.Combine(Product.Roaming,"prefs-home"));
        Need(legacy.updateChannel == null,"legacy beta update pref maps to default");
        var legacy2 = new Preferences { updateChannel = "testers" }; legacy2.Validate(Path.Combine(Product.Roaming,"prefs-home2"));
        Need(legacy2.updateChannel == null,"legacy testers update pref maps to default");
        Need(UpdateFeed.Accepts("stable","stable") && UpdateFeed.Accepts("rc","rc") && !UpdateFeed.Accepts("stable","rc") && !UpdateFeed.Accepts("rc","stable"),"never cross-channel");
        Need(ReleaseNumber.Parse("0.3.0-rc.2") > ReleaseNumber.Parse("0.3.0-rc.1") && ReleaseNumber.Parse("0.3.0") > ReleaseNumber.Parse("0.3.0-rc.2") &&
            ReleaseNumber.Parse("0.3.0-rc.1") > ReleaseNumber.Parse("0.2.0"),"semantic ordering rc.2 > rc.1 and stable > rc");
        ReleaseNumber product = ReleaseNumber.Parse(Product.Version);
        Need(product != null && Product.DisplayVersion == Product.ForDisplay(Product.Version) && Product.DisplayVersion.Length > 0,
            "this build has an Indica version (" + Product.Version + " / " + Product.DisplayVersion + ")");
        string productChannel = product.Pre == null ? "stable" : "rc";
        Need(IndicaUpdate.DefaultChannel(Product.Version) == productChannel && UpdateFeed.ChannelFor(Product.Version,new Preferences()) == productChannel &&
            UpdateFeed.ChannelFor(Product.Version,new Preferences { updateChannel = "rc" }) == "rc" &&
            UpdateFeed.ChannelFor("0.3.3-rc.1",new Preferences()) == "rc",
            "the build's channel follows its version; explicit rc choice and rc builds stay rc");
        var stableSource = UpdateSource.Production();
        Need(stableSource.FeedUri("stable").AbsoluteUri == IndicaUpdate.FeedUrl("stable") &&
            stableSource.FeedUri("stable").AbsoluteUri == "https://raw.githubusercontent.com/PoeticInsanity/Indica/indica-update-stable/latest.json",
            "default stable channel uses the exact Indica signed stable feed");
        var lockedStable = UpdateSource.Parse(IndicaUpdate.FeedUrl("stable"),true);
        Need(lockedStable != null && lockedStable.AcceptsChannel("stable") && !lockedStable.AcceptsChannel("rc") &&
            lockedStable.FeedUri("stable").AbsoluteUri == IndicaUpdate.FeedUrl("stable") && lockedStable.FeedUri("rc") == null,
            "an explicit stable source stays locked to the stable channel");
        Need(IndicaUpdate.PayloadUrl("0.3.3") == "https://github.com/PoeticInsanity/Indica/releases/download/v0.3.3/indica-payload.zip" &&
            stableSource.AcceptsPayloadUrl(new Uri(IndicaUpdate.PayloadUrl("0.3.3")),"0.3.3") &&
            !stableSource.AcceptsPayloadUrl(new Uri(IndicaUpdate.PayloadUrl("0.3.3-rc.1")),"0.3.3"),
            "stable payload URL must be the exact v0.3.3 Indica release asset");
        Need(IndicaUpdate.Accepts("stable","0.3.3") && !IndicaUpdate.Accepts("stable","0.3.3-rc.1") && !IndicaUpdate.Accepts("rc","0.3.3") &&
            !UpdateFeed.Accepts("stable","0.3.3-rc.1") && !UpdateFeed.Accepts("rc","0.3.3"),
            "stable and rc channels stay strictly separated");
    }

    static void StrictFeed() {
        var release = Make(new Published { Version = Rc2, Files = Tree(Rc2,true) });
        var source = UpdateSource.Parse("http://127.0.0.1:8123/feed/rc/latest.json",true);
        SignedFeed feed; Problem problem; string why;
        State("valid",FeedJson("http://127.0.0.1:8123/",release,"rc"),true,source,"rc",out feed,out problem,out why);
        Need(feed != null && feed.Version == Rc2 && feed.Channel == "rc" && feed.PayloadSize == release.Zip.Length && feed.PayloadSha256 == release.Sha256,"parsed signed feed");
        Action<string,string> bad = (what,text) => State(what,text,false,source,"rc",out feed,out problem,out why);
        string valid = FeedJson("http://127.0.0.1:8123/",release,"rc");
        bad("duplicate field",valid.Replace("\"channel\":\"rc\"","\"channel\":\"rc\",\"channel\":\"rc\""));
        bad("unknown field",valid.Replace("\"version\":", "\"extra\":1,\"version\":"));
        bad("missing field",Regex.Replace(valid,",\"published\":\"[^\"]*\"",""));
        bad("trailing data",valid + " x");
        bad("trailing object",valid + "{}");
        bad("BOM","\uFEFF" + valid);
        bad("non-UTF8",Encoding.UTF8.GetString(new byte[]{ 0xff, 0xfe }));
        bad("unpaired surrogate",valid.Replace("\"notes\":\"Indica 0.3.0-rc.2 notes\"","\"notes\":\"\\ud800\""));
        bad("schema as string",valid.Replace("\"schema\":2","\"schema\":\"2\""));
        bad("float size",valid.Replace("\"payload_size\":" + release.Zip.Length.ToString(CultureInfo.InvariantCulture),"\"payload_size\":" + release.Zip.Length.ToString(CultureInfo.InvariantCulture) + ".0"));
        bad("string size",valid.Replace("\"payload_size\":" + release.Zip.Length.ToString(CultureInfo.InvariantCulture),"\"payload_size\":\"" + release.Zip.Length.ToString(CultureInfo.InvariantCulture) + "\""));
        bad("bad signature",valid.Replace("\"signature\":\"","\"signature\":\"00").Substring(0,valid.Length - 1));
        var otherSeed = Encoding.UTF8.GetBytes("indica-update-other-test-key-002");
        bad("wrong key",FeedJson("http://127.0.0.1:8123/",release,"rc",seed:otherSeed));
        bad("uppercase signature",valid.Replace(FeedJson("http://127.0.0.1:8123/",release,"rc").Split(new[]{ "\"signature\":\"" },StringSplitOptions.None)[1].TrimEnd('}'),FeedJson("http://127.0.0.1:8123/",release,"rc").Split(new[]{ "\"signature\":\"" },StringSplitOptions.None)[1].TrimEnd('}').ToUpperInvariant()));
        // Every signed field must be covered by the signature.
        foreach (var pair in new Dictionary<string,string> {
            { "schema","1" }, { "channel","stable" }, { "version","0.3.0-rc.3" }, { "build_id","other" }, { "published","2026-12-24T10:00:01Z" },
            { "notes",release.Notes + "!" }, { "payload_url","http://127.0.0.1:8123/other/indica-payload.zip" }, { "payload_sha256",new string('0',64) }, { "payload_size",(release.Zip.Length + 1).ToString(CultureInfo.InvariantCulture) } }) {
            string signed = FeedJson("http://127.0.0.1:8123/",release,"rc");
            var fields = Fields("http://127.0.0.1:8123/",release,"rc");
            string original = fields[pair.Key];
            string tampered = signed.Replace("\"" + pair.Key + "\":" + (pair.Key == "schema" || pair.Key == "payload_size" ? original : "\"" + original + "\""),
                "\"" + pair.Key + "\":" + (pair.Key == "schema" || pair.Key == "payload_size" ? pair.Value : "\"" + pair.Value + "\""));
            Need(tampered != signed,"tamper changed " + pair.Key);
            State("tampered " + pair.Key,tampered,false,source,"rc",out feed,out problem,out why);
            Need(why != null && why.Contains("signature"),"tampering " + pair.Key + " is refused as a signature failure (" + why + ")");
        }
        // Semantically invalid feeds signed with the test key are refused after verification.
        State("wrong feed channel",FeedJson("http://127.0.0.1:8123/",release,"stable"),false,source,"rc",out feed,out problem,out why);
        State("unsupported schema",FeedJson("http://127.0.0.1:8123/",release,"rc",schema:"1"),false,source,"rc",out feed,out problem,out why);
        State("beta version on rc",FeedJson("http://127.0.0.1:8123/",release,"rc",version:"0.3.0-beta.1"),false,source,"rc",out feed,out problem,out why);
        State("test version on rc",FeedJson("http://127.0.0.1:8123/",release,"rc",version:"0.3.0-test.1"),false,source,"rc",out feed,out problem,out why);
        State("rc.0 version on rc",FeedJson("http://127.0.0.1:8123/",release,"rc",version:"0.3.0-rc.0"),false,source,"rc",out feed,out problem,out why);
        State("upstream 1.5.0",FeedJson("http://127.0.0.1:8123/",release,"stable",version:"1.5.0",tweak:f => f["payload_url"] = "http://127.0.0.1:8123/files/1.5.0/indica-payload.zip"),false,source,"stable",out feed,out problem,out why);
        State("upstream github payload",FeedJson("http://127.0.0.1:8123/",release,"rc",payloadUrl:"https://github.com/EternalEXE/coroq/releases/download/v0.3.0-rc.2/indica-payload.zip"),false,source,"rc",out feed,out problem,out why);
        State("wrong repo payload",FeedJson("http://127.0.0.1:8123/",release,"rc",payloadUrl:"http://127.0.0.1:8124/files/x/" + IndicaUpdate.PayloadAsset),false,source,"rc",out feed,out problem,out why);
        State("query payload",FeedJson("http://127.0.0.1:8123/",release,"rc",payloadUrl:"http://127.0.0.1:8123/files/x/" + IndicaUpdate.PayloadAsset + "?x=1"),false,source,"rc",out feed,out problem,out why);
        State("zero size",FeedJson("http://127.0.0.1:8123/",release,"rc",payloadSize:0L),false,source,"rc",out feed,out problem,out why);
        State("huge size",FeedJson("http://127.0.0.1:8123/",release,"rc",payloadSize:IndicaUpdate.MaxPayloadBytes + 1),false,source,"rc",out feed,out problem,out why);
    }
    static void State(string what,string text,bool ok,UpdateSource source,string channel,out SignedFeed feed,out Problem problem,out string why) {
        feed = null; problem = null; why = null;
        bool got = IndicaUpdate.Read(Encoding.UTF8.GetBytes(text),source,channel,out feed,out problem,out why);
        Need(got == ok,what + " expected " + ok + " got " + got + (why == null ? "" : " (" + why + ")"));
        if (!got) Need(problem != null && problem.Message == "updateUntrusted",what + " problem");
    }

    static void GoodStaging(string root) {
        var bench = new Bench(Path.Combine(root,"good"),new Published { Version = Rc2, Files = Tree(Rc2,true) });
        using (var server = Serve(bench.Release)) {
            long lastGot = 0;
            var r = bench.Check(server,"rc",Current,true,UpdateFeed.MostPackage,null,(v,got,size) => { lastGot = got; });
            Need(r.Outcome == UpdateFeed.Staged && r.Fresh && r.Version == Rc2 && r.Error == null,"a signed newer rc feed staged: " + r.Outcome + " " + r.Line);
            Need(r.Line.Contains("Indica 0.3.0 RC.2") && lastGot == bench.Release.Zip.Length,"Indica display version and progress: " + r.Line + " got " + lastGot);
            var seen = server.Seen;
            Need(seen.Count == 2 && seen[0].Path == bench.Release.FeedPath("rc") && seen[1].Path == bench.Release.PayloadPath,"only the Indica feed and payload asked: " + String.Join(", ",seen.Select(s => s.Path)));
            Need(seen.All(s => !s.Private && s.Agent == "Indica/" + Product.Version),"no credential/cookie and Indica user agent only: " + String.Join(", ",seen.Select(s => s.Agent)));
            var record = bench.Store.Load();
            Need(record != null && record.state == "staged" && record.tag == "v" + Rc2 && record.from == Current,"staged record");
            string manifestPath = Path.Combine(bench.Store.Folder("v" + Rc2),KeptVersion.StagedName);
            var manifest = UpdateManifest.Open(File.ReadAllText(manifestPath),Rc2);
            Need(manifest.product == "indica" && manifest.channel == "rc" && manifest.version == Rc2 && manifest.files.Count == bench.Release.Files.Count,"staged Indica manifest: " + manifest.product + "/" + manifest.channel);
            Need(bench.Release.Files.All(p => manifest.files.Any(f => f.path == p.Key && f.size == p.Value.Length && f.sha256 == Sha(p.Value))),"manifest hashes match payload");
            Need(record.removed.SequenceEqual(new[]{ "old-only.txt" }),"removed old file, Setup preserved: " + String.Join(", ",record.removed));
            string stagedManifest = Path.Combine(record.staged,UpdateManifest.Local(UpdateManifest.FileList));
            Need(File.Exists(stagedManifest) && File.Exists(Path.Combine(record.staged,UpdateManifest.Local(ProductNames.Launcher))),"staged files present");
            Need(!File.Exists(Path.Combine(record.staged,UpdateManifest.Local("shared.dll"))) && !File.Exists(Path.Combine(record.staged,UpdateManifest.Local(ProductNames.Setup))),"unchanged and Setup not staged");
            server.Forget();
            var again = bench.Check(server,"rc",Current,false);
            Need(again.Outcome == UpdateFeed.Staged && !again.Fresh && server.Seen.Count == 1 && server.Seen[0].Path == bench.Release.FeedPath("rc"),"already staged: only the feed asked again");
            string outcome = Updater.Run(bench.Store,"v" + Rc2,0,folder => { Updater.Confirm(bench.Store,Rc2); return Wait(); },TimeSpan.FromSeconds(30));
            Need(outcome == "confirmed","existing transaction confirms: " + outcome);
            foreach (var pair in bench.Release.Files) {
                string file = Path.Combine(bench.Install,UpdateManifest.Local(pair.Key));
                Need(File.Exists(file) && File.ReadAllBytes(file).SequenceEqual(pair.Value),"applied file " + pair.Key);
            }
            Need(!File.Exists(Path.Combine(bench.Install,"old-only.txt")) && File.Exists(Path.Combine(bench.Install,ProductNames.Setup)) && File.ReadAllText(Path.Combine(bench.Install,"user.toml")) == "mine","applied transaction keeps Setup and user files, removes retired managed file");
            // Once applied, the same feed offers nothing newer.
            var afters = bench.Check(server,"rc",Rc2,true);
            Need(afters.Outcome == UpdateFeed.Current,"same version then current: " + afters.Outcome);
        }
    }

    static string SeedInstall(string root,Dictionary<string,byte[]> files) {
        if (Directory.Exists(root)) Files.RemoveTree(root);
        Directory.CreateDirectory(root);
        foreach (var pair in files) {
            string file = Path.Combine(root,UpdateManifest.Local(pair.Key));
            Directory.CreateDirectory(Path.GetDirectoryName(file));
            File.WriteAllBytes(file,pair.Value);
        }
        return root;
    }
    static void CheckInstall(string install,Dictionary<string,byte[]> files,string what) {
        foreach (var pair in files) {
            string file = Path.Combine(install,UpdateManifest.Local(pair.Key));
            Need(File.Exists(file) && File.ReadAllBytes(file).SequenceEqual(pair.Value),what + ": file " + pair.Key);
        }
    }
    static void StableUpgrade(string root) {
        using (new Saved()) {
            Environment.SetEnvironmentVariable(UpdateFeed.Switch,null);
            Environment.SetEnvironmentVariable("COROQ_UPDATE_ISOLATION",null);
            string baseDir = Path.Combine(root,"stable-upgrade");
            if (Directory.Exists(baseDir)) Files.RemoveTree(baseDir);
            var oldFiles = Tree("0.3.0-rc.2",false);
            string install = SeedInstall(Path.Combine(baseDir,"install"),oldFiles);
            File.WriteAllText(Path.Combine(install,"user.toml"),"mine");
            string decoy = Directory.CreateDirectory(Path.Combine(baseDir,"decoys","Coroq")).FullName;
            File.WriteAllText(Path.Combine(decoy,"settings"),"keep");
            var release = Make(new Published { Version = Stable, Channel = "stable", Files = Tree(Stable,true) });
            var store = new UpdateStore(Path.Combine(baseDir,"updates"),install);
            using (var server = Serve(release,"stable")) {
                var r = UpdateFeed.Check(new UpdateFeed.Options { Source = UpdateSource.Parse(server.Prefix + "feed/stable/latest.json",true), Store = store,
                    Current = "0.3.0-rc.2", Channel = "stable", Manual = true, Home = null });
                Need(r.Outcome == UpdateFeed.Staged && r.Fresh && r.Version == Stable && r.Error == null && r.Line.Contains("Indica 0.3.0"),"stable 0.3.0 staged over rc.2: " + r.Outcome + " " + r.Line);
                Need(server.Seen.Count == 2 && server.Seen[0].Path == release.FeedPath("stable") && server.Seen[1].Path == release.PayloadPath,"stable upgrade asked only the stable feed and payload: " + String.Join(",",server.Seen.Select(s => s.Path)));
                var record = store.Load();
                Need(record != null && record.tag == "v" + Stable && record.from == "0.3.0-rc.2" && record.removed.Contains("old-only.txt"),"stable upgrade record names the rc.2 source and retires old-only.txt");
                string outcome = Updater.Run(store,"v" + Stable,0,delegate { Updater.Confirm(store,Stable); return Wait(); },TimeSpan.FromSeconds(30));
                Need(outcome == "confirmed","stable upgrade applied and confirmed: " + outcome);
                CheckInstall(install,release.Files,"stable upgrade");
                Need(!File.Exists(Path.Combine(install,"old-only.txt")) && File.Exists(Path.Combine(install,ProductNames.Setup)),"stable upgrade removes old-only.txt and keeps Setup");
                Need(File.ReadAllText(Path.Combine(install,"user.toml")) == "mine" && File.ReadAllText(Path.Combine(decoy,"settings")) == "keep","stable upgrade keeps user and decoy files");
            }
            string rollback = SeedInstall(Path.Combine(baseDir,"rollback-install"),Tree("0.3.0-rc.2",false));
            File.WriteAllText(Path.Combine(rollback,"user.toml"),"mine");
            string rollbackDecoy = Directory.CreateDirectory(Path.Combine(baseDir,"rollback-decoys","Kelvaroq")).FullName;
            File.WriteAllText(Path.Combine(rollbackDecoy,"settings"),"keep");
            var rollbackStore = new UpdateStore(Path.Combine(baseDir,"rollback-updates"),rollback);
            using (var server = Serve(release,"stable")) {
                var r = UpdateFeed.Check(new UpdateFeed.Options { Source = UpdateSource.Parse(server.Prefix + "feed/stable/latest.json",true), Store = rollbackStore,
                    Current = "0.3.0-rc.2", Channel = "stable", Manual = true, Home = null });
                Need(r.Outcome == UpdateFeed.Staged && r.Fresh,"stable rollback fixture staged: " + r.Outcome + " " + r.Line);
                string outcome = Updater.Run(rollbackStore,"v" + Stable,0,delegate {
                    return Process.Start(new ProcessStartInfo(Path.Combine(Environment.SystemDirectory,"cmd.exe"),"/c exit 1") { UseShellExecute = false, CreateNoWindow = true });
                },TimeSpan.FromSeconds(15));
                Need(outcome == "rolledback","a stable update whose new launcher fails is rolled back: " + outcome);
                CheckInstall(rollback,Tree("0.3.0-rc.2",false),"stable rollback");
                Need(File.ReadAllText(Path.Combine(rollback,"user.toml")) == "mine" && File.ReadAllText(Path.Combine(rollbackDecoy,"settings")) == "keep","stable rollback keeps user and decoy files");
                Need(!Directory.Exists(Updater.Incoming(rollback)),"stable rollback leaves no incoming folder");
            }
        }
        Console.WriteLine("updateFeed: stable 0.3.0 upgrade from rc.2 stages/applies in place, retires old-only.txt, keeps Setup, user files and decoys, and rolls back on a failed start");
    }

    static void ChannelsAndOrdering(string root) {
        using (new Saved()) {
            Environment.SetEnvironmentVariable(UpdateFeed.Switch,null);
            Environment.SetEnvironmentVariable("COROQ_UPDATE_ISOLATION",null);
            var stableRelease = Make(new Published { Version = "0.3.3", Files = Tree("0.3.3",true) });
            var stableBench = new Bench(Path.Combine(root,"stable"),stableRelease);
            using (var server = Serve(stableBench.Release,"stable")) {
                var r = stableBench.Check(server,"stable","0.3.1",true);
                Need(r.Outcome == UpdateFeed.Staged && r.Version == "0.3.3","stable channel stages a stable 0.x release: " + r.Outcome + " " + r.Line);
            }
            var rc = Make(new Published { Version = "0.3.0-rc.1", Files = Tree("0.3.0-rc.1",true) });
            var bench = new Bench(Path.Combine(root,"order"),new Published { Version = Rc2, Files = Tree(Rc2,true) });
            using (var server = Serve(bench.Release,"rc")) {
                var same = bench.Check(server,"rc",Rc2,true);
                Need(same.Outcome == UpdateFeed.Current && server.Seen.Count == 1 && same.Error == null,"same version is current: " + same.Line);
            }
            using (var server = Serve(rc,"rc")) {
                var old = bench.Check(server,"rc","0.3.0-rc.2",true);
                Need(old.Outcome == UpdateFeed.Current && server.Seen.Count == 1,"an older rc is not offered as downgrade: " + old.Line);
            }
            var stableOnWrong = Make(new Published { Version = "0.3.0", Files = Tree("0.3.0",true) });
            using (var server = Serve(stableOnWrong,"rc")) {
                server.Forget();
                var r = bench.Check(server,"rc","0.3.0-rc.1",true);
                Need(r.Outcome == UpdateFeed.Refused && r.Error != null && r.Error.Message == "updateUntrusted" && server.Seen.Count == 1,"stable version on rc feed refused before download: " + r.Line);
            }
            var rcOnStable = Make(new Published { Version = "0.3.0-rc.2", Files = Tree("0.3.0-rc.2",true) });
            using (var server = Serve(rcOnStable,"stable")) {
                var r = bench.Check(server,"stable","0.3.0",true);
                Need(r.Outcome == UpdateFeed.Refused && r.Error != null && server.Seen.Count == 1,"prerelease on stable feed refused before download: " + r.Line);
            }
            UpdateFeedChecks.Server wrongChannel = null;
            using (wrongChannel = new Server(asked => asked.Path == bench.Release.FeedPath("rc") ? Answer.Json(FeedJson(wrongChannel,bench.Release,"stable")) : null)) {
                var r = bench.Check(wrongChannel,"rc","0.3.0-rc.1",true);
                Need(r.Outcome == UpdateFeed.Refused && r.Error != null && r.Line.Contains("channel"),"feed channel mismatch refused: " + r.Line);
            }
            var upstream = Make(new Published { Version = "1.5.0", Files = Tree("1.5.0",true) });
            using (var server = Serve(upstream,"stable")) {
                server.Forget();
                var r = bench.Check(server,"stable","0.3.0",true);
                Need(r.Outcome == UpdateFeed.Refused && r.Error != null && r.Error.Message == "updateUntrusted" && server.Seen.Count == 1 && !server.Seen.Any(s => s.Path.Contains(".zip")),"upstream 1.5.0 feed refused: " + r.Line);
            }
            var stableAfterRc = Make(new Published { Version = "0.3.0", Files = Tree("0.3.0",true) });
            using (var server = Serve(stableAfterRc,"stable")) {
                var r = bench.Check(server,"stable","0.3.0-rc.2",true);
                Need(r.Outcome == UpdateFeed.Staged && r.Version == "0.3.0","stable version is newer than rc.2 when the stable channel is chosen: " + r.Outcome + " " + r.Line);
            }
            var oldStable = new Bench(Path.Combine(root,"upstream"),stableRelease,false);
            using (var server = Serve(stableRelease,"stable")) {
                var r = oldStable.Check(server,"stable","1.5.0",true);
                Need(r.Outcome == UpdateFeed.Current && server.Seen.Count == 1,"an upstream 1.5.0 current version is never downgraded to 0.3.x: " + r.Line);
            }
        }
    }

    static void Statuses(string root) {
        using (new Saved()) {
            Environment.SetEnvironmentVariable(UpdateFeed.Switch,null);
            Environment.SetEnvironmentVariable("COROQ_UPDATE_ISOLATION",null);
            var bench = new Bench(Path.Combine(root,"status"),new Published { Version = Rc2, Files = Tree(Rc2,true) });
            var release = bench.Release;
            Func<Func<Request,Answer>,FeedResult> check = extra => {
                using (var server = Serve(release,"rc",extra)) {
                    var got = bench.Check(server,"rc",Current,true);
                    if (got.Outcome == UpdateFeed.Refused) Need(bench.Store.Load() == null,"refused update wrote a journal");
                    return got;
                }
            };
            var r = check(a => a.Path == release.FeedPath("rc") ? Answer.Missing() : null);
            Need(r.Outcome == UpdateFeed.Unreachable && r.Cause == UpdateFeed.Hidden && r.Error == null && r.Line.Contains("404"),"feed 404 unavailable/hidden: " + r.Outcome + " " + r.Line);
            r = check(a => a.Path == release.FeedPath("rc") ? new Answer { Status = 500, Body = new byte[0] } : null);
            Need(r.Outcome == UpdateFeed.Unreachable && r.Cause == UpdateFeed.Server,"feed 500 server: " + r.Outcome + " " + r.Cause);
            r = check(a => a.Path == release.FeedPath("rc") ? new Answer { Status = 429, Body = new byte[0], RetryAfter = "7" } : null);
            Need(r.Outcome == UpdateFeed.Unreachable && r.Cause == UpdateFeed.Crowded && r.Until > DateTime.UtcNow.AddSeconds(3),"feed 429 paused: " + r.Outcome + " " + r.Cause + " " + r.Until);
            r = check(a => a.Path == release.FeedPath("rc") ? new Answer { Status = 401, Body = new byte[0] } : null);
            Need(r.Outcome == UpdateFeed.Unreachable && r.Cause == UpdateFeed.Login,"feed 401 login: " + r.Outcome + " " + r.Cause);
            r = check(a => a.Path == release.FeedPath("rc") ? new Answer { Status = 304, Body = new byte[0] } : null);
            Need(r.Outcome == UpdateFeed.Refused && r.Error != null && r.Error.Message == "updateUntrusted","feed 304 never accepted unverified: " + r.Outcome + " " + r.Line);
            bool redirected = false;
            using (var redirectServer = NewServer((srv,a) => {
                if (a.Path == release.FeedPath("rc")) return Answer.Moved(srv.Prefix + "redirected");
                if (a.Path == "/redirected") { redirected = true; return Answer.Json(FeedJson(srv,release,"rc")); }
                return null;
            })) {
                r = bench.Check(redirectServer,"rc",Current,true);
            }
            Need(r.Outcome == UpdateFeed.Refused && r.Error != null && !redirected,"feed redirect refused without following: " + r.Line);
            r = check(a => a.Path == release.FeedPath("rc") ? new Answer { Body = new byte[IndicaUpdate.MaxFeedBytes + 1], Chunked = true } : null);
            Need(r.Outcome == UpdateFeed.Refused && r.Error != null,"oversize feed refused: " + r.Line);
            r = check(a => a.Path == release.FeedPath("rc") ? Answer.Bytes(new byte[]{ 0xff, 0xfe }) : null);
            Need(r.Outcome == UpdateFeed.Refused && r.Error != null && r.Error.Message == "updateUntrusted","non-UTF8 feed refused: " + r.Line);
            // Non-200 / payload failures.
            using (var server = NewServer((srv,asked) => asked.Path == release.FeedPath("rc") ? Answer.Json(FeedJson(srv,release,"rc")) : null)) {
                var missing = bench.Check(server,"rc",Current,true);
                Need(missing.Outcome == UpdateFeed.Absent && missing.Line.Contains("without its payload"),"payload 404 absent: " + missing.Outcome + " " + missing.Line);
                Need(bench.Store.Load() == null,"absent payload left no journal");
            }
            using (var server = NewServer((srv,asked) => asked.Path == release.FeedPath("rc") ? Answer.Json(FeedJson(srv,release,"rc")) : asked.Path == release.PayloadPath ? new Answer { Status = 500, Body = new byte[0] } : null)) {
                var bad = bench.Check(server,"rc",Current,true);
                Need(bad.Outcome == UpdateFeed.Unreachable && bad.Cause == UpdateFeed.Server,"payload 500 unreachable: " + bad.Outcome + " " + bad.Cause + " " + bad.Line);
                Need(bench.Store.Load() == null,"payload 500 left no journal");
            }
        }
    }

    static void PayloadChecks(string root) {
        using (new Saved()) {
            Environment.SetEnvironmentVariable(UpdateFeed.Switch,null);
            Environment.SetEnvironmentVariable("COROQ_UPDATE_ISOLATION",null);
            var bench = new Bench(Path.Combine(root,"payload"),new Published { Version = Rc2, Files = Tree(Rc2,true) });
            var release = bench.Release;
            // SHA mismatch, same length.
            byte[] corrupt = (byte[])release.Zip.Clone(); corrupt[corrupt.Length - 1] ^= 1;
            using (var server = NewServer((srv,asked) => asked.Path == release.FeedPath("rc") ? Answer.Json(FeedJson(srv,release,"rc")) : asked.Path == release.PayloadPath ? Answer.Bytes(corrupt) : null)) {
                var r = bench.Check(server,"rc",Current,true);
                Need(r.Outcome == UpdateFeed.Refused && r.Error != null && r.Error.Message == "updateUntrusted" && r.Line.Contains("SHA-256"),"payload SHA mismatch refused: " + r.Line);
                Need(bench.Store.Load() == null && !Directory.Exists(Path.Combine(bench.Store.Folder("v" + Rc2),"staged")),"SHA mismatch left no staging");
            }
            // Wrong Content-Length.
            using (var server = NewServer((srv,asked) => asked.Path == release.FeedPath("rc") ? Answer.Json(FeedJson(srv,release,"rc")) : asked.Path == release.PayloadPath ? Answer.Bytes(release.Zip.Take(release.Zip.Length - 10).ToArray()) : null)) {
                var r = bench.Check(server,"rc",Current,true);
                Need(r.Outcome == UpdateFeed.Refused && r.Error != null && r.Error.Message == "updateUntrusted","payload size mismatch refused: " + r.Line);
            }
            // Chunked oversize.
            using (var server = NewServer((srv,asked) => asked.Path == release.FeedPath("rc") ? Answer.Json(FeedJson(srv,release,"rc")) : asked.Path == release.PayloadPath ? new Answer { Chunked = true, Body = release.Zip.Concat(new byte[]{ 0 }).ToArray(), Type = "application/octet-stream" } : null)) {
                var r = bench.Check(server,"rc",Current,true);
                Need(r.Outcome == UpdateFeed.Refused && r.Error != null,"chunked payload over signed size refused: " + r.Line);
            }
            // Beyond launcher limit.
            using (var server = Serve(release)) {
                var r = bench.Check(server,"rc",Current,true,release.Zip.Length - 1);
                Need(r.Outcome == UpdateFeed.Refused && r.Error != null && server.Seen.Count == 1,"payload over limit refused before download: " + r.Line);
            }
            // Payload redirect to another host refused; no second connection.
            using (var server = NewServer((srv,asked) => asked.Path == release.FeedPath("rc") ? Answer.Json(FeedJson(srv,release,"rc")) : asked.Path == release.PayloadPath ? Answer.Moved("http://127.0.0.1:9/elsewhere.zip") : null)) {
                var r = bench.Check(server,"rc",Current,true);
                Need(r.Outcome == UpdateFeed.Refused && r.Error != null && r.Line.Contains("redirect"),"payload redirect to another origin refused: " + r.Line);
            }
            // Same-origin loopback redirect followed.
            using (var server = NewServer((srv,asked) => {
                if (asked.Path == release.FeedPath("rc")) return Answer.Json(FeedJson(srv,release,"rc"));
                if (asked.Path == release.PayloadPath) return Answer.Moved(srv.Prefix + "moved/" + IndicaUpdate.PayloadAsset);
                if (asked.Path == "/moved/" + IndicaUpdate.PayloadAsset) return Answer.Bytes(release.Zip);
                return null;
            })) {
                var r = bench.Check(server,"rc",Current,true);
                Need(r.Outcome == UpdateFeed.Staged && r.Fresh,"one same-origin test redirect followed: " + r.Outcome + " " + r.Line);
                Need(server.Seen.Count == 3,"feed + redirect + payload only: " + server.Seen.Count);
            }
            // Missing manifest, unlisted entry, escaping path.
            var missingManifest = Tree(Rc2,true); missingManifest.Remove(UpdateManifest.FileList);
            BadPackage(Path.Combine(root,"bad-nomanifest"),release,missingManifest,"missing manifest");
            var unlisted = Tree(Rc2,true); unlisted["extra.dll"] = Text("not listed");
            BadPackage(Path.Combine(root,"bad-extra"),release,unlisted,"extra file");
            var escape = Tree(Rc2,true); escape["../escape.dll"] = Text("escape");
            BadPackage(Path.Combine(root,"bad-escape"),release,escape,"escaping path");
            // Stopped download: nothing staged; next check starts again.
            var stopped = new Bench(Path.Combine(root,"stopped"),new Published { Version = Rc2, Files = Tree(Rc2,true) });
            using (var server = Serve(stopped.Release)) {
                int stoppedCount = 0;
                var r = stopped.Check(server,"rc",Current,true,UpdateFeed.MostPackage,() => ++stoppedCount > 1);
                Need(r.Outcome == UpdateFeed.Stopped && stopped.Store.Load() == null,"stopped download leaves nothing staged: " + r.Outcome + " " + r.Line);
                server.Forget();
                var next = stopped.Check(server,"rc",Current,true);
                Need(next.Outcome == UpdateFeed.Staged && server.Seen.Count == 2,"next check restarts the download: " + next.Line);
            }
        }
    }
    static void BadPackage(string root,Published template,Dictionary<string,byte[]> files,string what) {
        var release = new Published { Version = template.Version, Tag = "v" + template.Version, Channel = template.Channel ?? IndicaUpdate.DefaultChannel(template.Version), Notes = "notes", Files = files, Zip = ZipOf(files) };
        var bench = new Bench(root,release,false);
        foreach (var pair in Tree(Current,false)) {
            string file = Path.Combine(bench.Install,UpdateManifest.Local(pair.Key));
            Directory.CreateDirectory(Path.GetDirectoryName(file));
            File.WriteAllBytes(file,pair.Value);
        }
        using (var server = Serve(release)) {
            var r = bench.Check(server,"rc",Current,true);
            Need(r.Outcome == UpdateFeed.Refused && r.Error != null && r.Error.Message == "updatePackage","unsafe package refused (" + what + "): " + r.Line);
            Need(bench.Store.Load() == null && !Directory.Exists(Path.Combine(bench.Store.Folder("v" + Rc2),"staged")),"unsafe package left nothing (" + what + ")");
        }
    }

    static void OffAndState(string root) {
        using (new Saved()) {
            var bench = new Bench(Path.Combine(root,"off"),new Published { Version = Rc2, Files = Tree(Rc2,true) });
            using (var server = Serve(bench.Release)) {
                Environment.SetEnvironmentVariable(UpdateFeed.Switch,"0");
                var r = bench.Check(server,"rc",Current,true);
                Need(r.Outcome == UpdateFeed.Off && server.Seen.Count == 0,"COROQ_LAUNCHER_UPDATES=0 makes no request: " + r.Outcome);
                Environment.SetEnvironmentVariable(UpdateFeed.Switch,null);
                server.Forget();
                string source = Environment.GetEnvironmentVariable(UpdateSource.Variable);
                try {
                    Environment.SetEnvironmentVariable(UpdateSource.Variable,server.Prefix + "feed/rc/latest.json");
                    var current = UpdateSource.Current;
                    Need(current != null && current.Loopback,"loopback override active");
                } finally { Environment.SetEnvironmentVariable(UpdateSource.Variable,source); }
                // A relative/invalid source turns off rather than contacting upstream.
                var off = UpdateFeed.Check(new UpdateFeed.Options { Source = null, Store = bench.Store, Current = Current, Channel = "rc", Manual = true });
                Need(off.Outcome == UpdateFeed.Off,"no source is off");
                var badChannel = UpdateFeed.Check(new UpdateFeed.Options { Source = bench.Source(server,"rc"), Store = bench.Store, Current = Current, Channel = "beta", Manual = true });
                Need(badChannel.Outcome == UpdateFeed.Refused && badChannel.Error != null && server.Seen.Count == 0,"unknown channel refused with no request");
            }
        }
    }

    static void LocaleStrings() {
        foreach (string code in Locale.Codes) {
            var locale = new Locale(code);
            foreach (string key in new[]{ "updateAvailable","updateUpToDate","updateReadyTitle","updateDownloading","updatePreparing","updateAnnounced","updateUnreachable","updateKeeps","updatePackage","updateUntrusted","updateFolderUnwritable","updateClosed","updateClosedSetup","updateClosedMove","updateNotInstalled","updateRolledBack","updatedTitle","repairUnlisted","repairAbsent","repairRefused" }) {
                string text = locale.T(key,"0.3.0 RC.2","0.3.0 RC.1","x");
                Need(!String.IsNullOrEmpty(text) && !text.Contains("{") && text.IndexOf("Coroq",StringComparison.OrdinalIgnoreCase) < 0,code + "." + key + " still mentions Coroq or has a bad format: " + text);
            }
            var untrusted = locale.Error(new Problem("updateUntrusted"));
            Need(untrusted.IndexOf("Indica",StringComparison.OrdinalIgnoreCase) >= 0 || untrusted.IndexOf("authentic",StringComparison.OrdinalIgnoreCase) >= 0 || code != "en",code + " untrusted error is not Indica-specific: " + untrusted);
        }
    }

    internal static void Run(string root) {
        using (new Saved()) {
            Ed25519Vector();
            Sources();
            StrictFeed();
            GoodStaging(root);
            StableUpgrade(root);
            ChannelsAndOrdering(root);
            Statuses(root);
            PayloadChecks(root);
            OffAndState(root);
            LocaleStrings();
        }
        Console.WriteLine("updateFeed: RFC8032 Ed25519 + strict schema-2 signed feed, exact Indica host/path allowlist, stable/rc channels, rc.2 > rc.1, upstream 1.x refused, loopback signed feed staged and applied by the 1.5.0 transaction, all negative cases fail closed");
    }

    sealed class ToolServer : IDisposable {
        readonly HttpListener listener;
        readonly byte[] feed, payload, corrupt;
        readonly string payloadPath;
        readonly List<string> seen = new List<string>();
        readonly Thread loop;
        volatile bool closing;
        internal int Port;
        internal ToolServer(Uri payloadUrl,byte[] feed,byte[] payload) {
            if (payloadUrl.Scheme != "http" || payloadUrl.Host != "127.0.0.1" || payloadUrl.Port <= 0) throw new InvalidOperationException("stable production-key fixture needs an http://127.0.0.1:<port>/... payload_url for the local full-flow check (" + payloadUrl.AbsoluteUri + ")");
            Port = payloadUrl.Port; payloadPath = payloadUrl.AbsolutePath;
            this.feed = feed; this.payload = payload;
            corrupt = (byte[])payload.Clone();
            if (corrupt.Length == 0) throw new InvalidOperationException("fixture payload is empty");
            corrupt[corrupt.Length / 2] ^= 1;
            listener = new HttpListener();
            listener.Prefixes.Add("http://127.0.0.1:" + Port.ToString(CultureInfo.InvariantCulture) + "/");
            try { listener.Start(); }
            catch (HttpListenerException e) { throw new InvalidOperationException("cannot listen on 127.0.0.1:" + Port + " for the production-key fixture (choose a free port and sign the fixture with it): " + e.Message); }
            loop = new Thread(Accept) { IsBackground = true, Name = "indica-fixture-server" };
            loop.Start();
        }
        void Accept() {
            while (!closing) {
                HttpListenerContext context;
                try { context = listener.GetContext(); }
                catch (Exception e) { if (e is HttpListenerException || e is ObjectDisposedException || e is InvalidOperationException) return; throw; }
                ThreadPool.QueueUserWorkItem(delegate { Answer(context); });
            }
        }
        void Answer(HttpListenerContext context) {
            try {
                string path = context.Request.Url.AbsolutePath;
                lock (seen) seen.Add(path);
                byte[] body = null; string type = "application/json";
                if (path.EndsWith("/latest.json",StringComparison.Ordinal)) body = feed;
                else if (path == payloadPath) { body = Corrupt ? corrupt : payload; type = "application/octet-stream"; }
                context.Response.StatusCode = body == null ? 404 : 200;
                context.Response.ContentType = type;
                if (body != null) { context.Response.ContentLength64 = body.Length; context.Response.OutputStream.Write(body,0,body.Length); }
                context.Response.Close();
            } catch (Exception e) { if (!(e is HttpListenerException || e is ObjectDisposedException || e is IOException)) throw; }
        }
        internal bool Corrupt;
        internal string[] Seen { get { lock (seen) return seen.ToArray(); } }
        internal void Forget() { lock (seen) seen.Clear(); }
        public void Dispose() {
            closing = true;
            try { listener.Stop(); } catch (ObjectDisposedException) {}
            try { listener.Close(); } catch (ObjectDisposedException) {}
        }
    }

    static string TamperedSignature(byte[] body) {
        string text = Encoding.UTF8.GetString(body);
        Match m = Regex.Match(text,"(\"signature\"\\s*:\\s*\")([0-9a-f]{128})(\")");
        if (!m.Success) throw new InvalidOperationException("fixture latest.json has no canonical signature field");
        string sig = m.Groups[2].Value;
        char last = sig[sig.Length - 1] == '0' ? '1' : '0';
        return text.Substring(0,m.Groups[2].Index) + sig.Substring(0,sig.Length - 1) + last + text.Substring(m.Groups[2].Index + sig.Length);
    }

    static void ToolStable(string root,string dir,string channel,byte[] body,SignedFeed feed) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("indicaProductionFixture: " + what); };
        need(Product.Version == "0.3.3" && Product.DisplayVersion == "0.3.3","this stable binary is Indica 0.3.3 (" + Product.Version + "/" + Product.DisplayVersion + ")");
        need(feed.Channel == "stable" && feed.Version == "0.3.3","fixture must be a signed stable 0.3.3 feed (" + feed.Channel + "/" + feed.Version + ")");
        string payloadFile = Path.Combine(dir,"payload.zip");
        need(File.Exists(payloadFile),"fixture payload.zip is missing");
        byte[] payload = File.ReadAllBytes(payloadFile);
        need(payload.Length == feed.PayloadSize && Sha(payload) == feed.PayloadSha256,"fixture payload matches the signed size and SHA-256 (" + payload.Length + " bytes, " + Sha(payload) + ")");
        var localSource = UpdateSource.Parse("http://127.0.0.1:" + feed.PayloadUrl.Port.ToString(CultureInfo.InvariantCulture) + "/feed/stable/latest.json",true);
        need(localSource != null && localSource.Loopback,"stable fixture loopback test source for production-key refusals");
        SignedFeed wrongFeed; Problem wrongProblem; string wrongWhy;
        bool wrongOk = IndicaUpdate.Read(body,localSource,"rc",out wrongFeed,out wrongProblem,out wrongWhy);
        need(!wrongOk && wrongProblem != null && wrongProblem.Message == "updateUntrusted","signed stable feed is refused when requested as rc (" + (wrongWhy ?? "accepted") + ")");
        Problem sigProblem; string sigWhy; SignedFeed sigFeed;
        byte[] tampered = Encoding.UTF8.GetBytes(TamperedSignature(body));
        bool sigOk = IndicaUpdate.Read(tampered,localSource,"stable",out sigFeed,out sigProblem,out sigWhy);
        need(!sigOk && sigProblem != null && sigProblem.Message == "updateUntrusted","tampered signature is refused (" + (sigWhy ?? "accepted") + ")");
        Console.WriteLine("indicaProductionFixture: production-key signed stable feed verified: version=" + feed.Version + " bytes=" + payload.Length + " payload_sha256=" + feed.PayloadSha256 + "; tampered signature and wrong channel refused");

        string work = Path.Combine(root,"production-stable");
        if (Directory.Exists(work)) Files.RemoveTree(work);
        Directory.CreateDirectory(work);
        using (new Saved()) using (var server = new ToolServer(feed.PayloadUrl,body,payload)) {
            UpdateSource.TestRun = true; UpdateSource.TestKeyPublicHex = null;
            Environment.SetEnvironmentVariable(UpdateSource.Variable,null);
            Environment.SetEnvironmentVariable(UpdateFeed.Switch,null);
            Environment.SetEnvironmentVariable("COROQ_UPDATE_ISOLATION",null);
            var source = UpdateSource.Parse("http://127.0.0.1:" + server.Port.ToString(CultureInfo.InvariantCulture) + "/feed/stable/latest.json",true);
            need(source != null && source.Loopback && source.AcceptsChannel("stable") && source.AcceptsChannel("rc"),"loopback stable test source");
            string install = Directory.CreateDirectory(Path.Combine(work,"install")).FullName;
            File.WriteAllText(Path.Combine(install,"user.toml"),"mine");
            var store = new UpdateStore(Path.Combine(work,"updates"),install);
            var available = UpdateFeed.Check(new UpdateFeed.Options { Source = source, Store = store, Current = "0.3.1", Channel = "stable", Manual = false,
                Fetch = delegate(string version,bool assisted) { return false; } });
            need(available.Outcome == UpdateFeed.Available && available.Version == "0.3.3" && available.Error == null,"update available detection without download: " + available.Outcome + " " + available.Line);
            string[] seen = server.Seen;
            need(seen.Length == 1 && seen[0] == "/feed/stable/latest.json" && store.Load() == null,"available check asked only the stable feed (" + String.Join(",",seen) + ")");
            server.Forget();
            long lastProgress = 0;
            var staged = UpdateFeed.Check(new UpdateFeed.Options { Source = source, Store = store, Current = "0.3.1", Channel = "stable", Manual = true,
                Progress = (version,got,size) => { lastProgress = got; } });
            need(staged.Outcome == UpdateFeed.Staged && staged.Fresh && staged.Version == "0.3.3" && staged.Error == null && staged.Line.Contains("Indica 0.3.3"),"signed stable update downloaded and staged: " + staged.Outcome + " " + staged.Line);
            need(lastProgress == payload.Length,"download progress reached the signed payload size (" + lastProgress + " of " + payload.Length + ")");
            seen = server.Seen;
            need(seen.Length == 2 && seen[0] == "/feed/stable/latest.json" && seen[1] == feed.PayloadUrl.AbsolutePath,"download asked only the signed feed and payload (" + String.Join(",",seen) + ")");
            var record = store.Load();
            need(record != null && record.state == "staged" && record.tag == "v0.3.3" && record.from == "0.3.1","staged update record");
            string manifestPath = Path.Combine(store.Folder("v0.3.3"),KeptVersion.StagedName);
            var manifest = UpdateManifest.Open(File.ReadAllText(manifestPath),"0.3.3");
            need(manifest != null && manifest.product == "indica" && manifest.channel == "stable" && manifest.version == "0.3.3" && manifest.files.Count > 0,"staged stable manifest (" + (manifest == null ? "unreadable" : manifest.product + "/" + manifest.channel + "/" + manifest.version + " files=" + manifest.files.Count) + ")");
            foreach (var file in manifest.files) {
                string stagedFile = Path.Combine(record.staged,UpdateManifest.Local(file.path));
                need(File.Exists(stagedFile) && Updater.HashFile(stagedFile) == file.sha256,"staged file hash: " + file.path);
            }
            string outcome = Updater.Run(store,"v0.3.3",0,delegate { Updater.Confirm(store,"0.3.3"); return Wait(); },TimeSpan.FromSeconds(30));
            need(outcome == "confirmed","stable update applied and confirmed (" + outcome + ")");
            var done = store.Load();
            need(done != null && (done.state == "done" || done.state == "confirmed"),"stable update record completed (" + (done == null ? "none" : done.state) + ")");
            foreach (var file in manifest.files) {
                string applied = Path.Combine(install,UpdateManifest.Local(file.path));
                need(File.Exists(applied) && new FileInfo(applied).Length == file.size && Updater.HashFile(applied) == file.sha256,"applied file hash: " + file.path);
            }
            need(File.ReadAllText(Path.Combine(install,"user.toml")) == "mine","apply kept the user file");
            Console.WriteLine("indicaProductionFixture: production-key stable update available -> download -> size/SHA -> stage -> apply verified (" + manifest.files.Count + " files)");

            server.Forget();
            var current = UpdateFeed.Check(new UpdateFeed.Options { Source = source, Store = store, Current = "0.3.3", Channel = "stable", Manual = true });
            need(current.Outcome == UpdateFeed.Current && current.Version == null && current.Error == null,"current 0.3.3 stable version is a no-op: " + current.Outcome + " " + current.Line);
            seen = server.Seen;
            need(seen.Length == 1 && seen[0] == "/feed/stable/latest.json","current-version check asked only the stable feed (" + String.Join(",",seen) + ")");
            Console.WriteLine("indicaProductionFixture: current-version 0.3.3 no-op verified (feed only, no download)");

            server.Corrupt = true; server.Forget();
            var badInstall = Directory.CreateDirectory(Path.Combine(work,"bad-install")).FullName;
            var badStore = new UpdateStore(Path.Combine(work,"bad-updates"),badInstall);
            var badPayload = UpdateFeed.Check(new UpdateFeed.Options { Source = source, Store = badStore, Current = "0.3.1", Channel = "stable", Manual = true });
            need(badPayload.Outcome == UpdateFeed.Refused && badPayload.Error != null && badPayload.Error.Message == "updateUntrusted" && badPayload.Line.Contains("SHA-256"),"tampered payload refused before staging: " + badPayload.Outcome + " " + badPayload.Error + " " + badPayload.Line);
            need(badStore.Load() == null && !Directory.Exists(Path.Combine(badStore.Folder("v0.3.3"),"staged")),"tampered payload left no staging");
            server.Corrupt = false;
            Console.WriteLine("indicaProductionFixture: tampered payload refused by signed SHA-256 before staging");

            server.Forget();
            var wrongSource = UpdateSource.Parse("http://127.0.0.1:" + server.Port.ToString(CultureInfo.InvariantCulture) + "/feed/rc/latest.json",true);
            var wrongInstall = Directory.CreateDirectory(Path.Combine(work,"wrong-install")).FullName;
            var wrongStore = new UpdateStore(Path.Combine(work,"wrong-updates"),wrongInstall);
            var wrongChannel = UpdateFeed.Check(new UpdateFeed.Options { Source = wrongSource, Store = wrongStore, Current = "0.3.0-rc.2", Channel = "rc", Manual = true });
            need(wrongChannel.Outcome == UpdateFeed.Refused && wrongChannel.Error != null && wrongChannel.Error.Message == "updateUntrusted" && wrongChannel.Line.Contains("channel"),"stable feed offered on rc channel is refused: " + wrongChannel.Outcome + " " + wrongChannel.Line);
            seen = server.Seen;
            need(seen.Length == 1 && seen[0] == "/feed/rc/latest.json" && wrongStore.Load() == null,"wrong-channel refusal asked only the feed and staged nothing (" + String.Join(",",seen) + ")");
            Console.WriteLine("indicaProductionFixture: wrong-channel feed refused before download");
        }
        Console.WriteLine("indicaProductionFixture: STABLE PRODUCTION-KEY GATE PASSED: channel=stable version=0.3.3 payload_bytes=" + payload.Length + " payload_sha256=" + feed.PayloadSha256 + " available=yes stage_apply=yes current_noop=yes tampered_payload_refused=yes tampered_signature_refused=yes wrong_channel_refused=yes");
    }

    static UpdateSource FixtureSource(byte[] body) {
        Match m = Regex.Match(Encoding.UTF8.GetString(body),"\"payload_url\"\\s*:\\s*\"http://127\\.0\\.0\\.1:(\\d{1,5})/");
        if (!m.Success) return UpdateSource.Production();
        return UpdateSource.Parse("http://127.0.0.1:" + m.Groups[1].Value + "/feed/stable/latest.json",true);
    }

    internal static void Tool(string root) {
        string dir = Environment.GetEnvironmentVariable("INDICA_SIGNED_FEED_FIXTURE");
        if (String.IsNullOrEmpty(dir)) { Console.WriteLine("indicaProductionFixture: no production-key signed fixture folder given (INDICA_SIGNED_FEED_FIXTURE); skipped"); return; }
        string channel = File.ReadAllText(Path.Combine(dir,"channel.txt")).Trim();
        byte[] body = File.ReadAllBytes(Path.Combine(dir,"latest.json"));
        using (new Saved()) {
            UpdateSource.TestKeyPublicHex = null;
            SignedFeed feed; Problem problem; string why;
            UpdateSource fixtureSource = FixtureSource(body);
            Need(fixtureSource != null,"fixture loopback source parsed from payload_url");
            bool ok = IndicaUpdate.Read(body,fixtureSource,channel,out feed,out problem,out why);
            Need(ok && feed != null && feed.Channel == channel,"production-key signed fixture accepted by the embedded public key: " + (why ?? "ok") + " version=" + (feed == null ? "-" : feed.Version));
            Console.WriteLine("indicaProductionFixture: production-key signed feed verified with embedded public key: channel=" + feed.Channel + " version=" + feed.Version + " size=" + feed.PayloadSize);
            if (channel == "stable") ToolStable(root,dir,channel,body,feed);
            else if (File.Exists(Path.Combine(dir,"current.txt"))) {
                string current = File.ReadAllText(Path.Combine(dir,"current.txt")).Trim();
                ReleaseNumber now = ReleaseNumber.Parse(current);
                Need(now != null && feed.Number > now,"production fixture offers a newer semantic version than current (" + current + " -> " + feed.Version + ")");
            }
        }
    }
}

internal sealed partial class Shell {
    internal static void UpdateFeedShellChecks(string root) {
        const string suite = "updateFeedShell";
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException(suite + ": " + what); };
        UiContext();
        bool still = Motion.Still; Motion.Still = true;
        string versionBefore = Product.VersionForTests;
        Product.VersionForTests = UpdateFeedChecks.Current;
        try {
            using (new UpdateFeedChecks.Saved()) {
                Environment.SetEnvironmentVariable(UpdateFeed.Switch,null);
                Environment.SetEnvironmentVariable("COROQ_UPDATE_ISOLATION",null);
                string updates = Path.Combine(root,"shell-updates"), home = Directory.CreateDirectory(Path.Combine(root,"shell-home")).FullName;
                Updater.RootForTests = updates;
                var bench = new UpdateFeedChecks.Bench(Path.Combine(root,"shell-install"),new UpdateFeedChecks.Published { Version = UpdateFeedChecks.Rc2, Files = UpdateFeedChecks.Tree(UpdateFeedChecks.Rc2,true) });
                using (var server = UpdateFeedChecks.Serve(bench.Release,"rc")) {
                    Environment.SetEnvironmentVariable(UpdateSource.Variable,server.Prefix + "feed/rc/latest.json");
                    var shell = ShellIn(home,new Preferences { onboarded = true, language = "en", updateChecks = true, updateDownload = true });
                    shell.RaiseEvent(new RoutedEventArgs(FrameworkElement.LoadedEvent));
                    Pump(() => shell.feedResult != null && !shell.feedRunning,30000);
                    need(shell.feedResult != null && shell.feedResult.Outcome == UpdateFeed.Staged && shell.feedReady == UpdateFeedChecks.Rc2,
                        "a signed rc update staged at start (" + (shell.feedResult == null ? "none" : shell.feedResult.Outcome + ": " + shell.feedResult.Line) + ")");
                    need(shell.UpdateWaiting == "0.3.0 RC.2","the update waiting shows the Indica display version: " + shell.UpdateWaiting);
                    string title = shell.T("updateReadyTitle","0.3.0 RC.2");
                    need(LogicalTexts(shell.toastHost).Any(t => t.Contains(title)),"the ready toast names Indica 0.3.0 RC.2: " + title + " / " + String.Join(" | ",LogicalTexts(shell.toastHost)));
                    need(server.Seen.All(s => s.Agent == "Indica/" + Product.Version),"the shell check uses the Indica user agent: " + String.Join(", ",server.Seen.Select(s => s.Agent)));
                    need(UpdateFeed.ChannelFor(Product.Version,shell.prefs) == IndicaUpdate.DefaultChannel(Product.Version),"the default channel follows the build version");
                    string asked = null;
                    UpdateFeed.HelperProbe = (s,tag) => { asked = tag; return true; };
                    shell.playing = true;
                    need(!shell.FeedRestart() && asked == null,"during a game the update waits");
                    shell.playing = false;
                    need(shell.FeedRestart() && asked == "v" + UpdateFeedChecks.Rc2,"after the game the helper gets the staged tag (" + (asked ?? "none") + ")");
                    shell.page = "settings"; shell.section = "updates"; shell.current = null;
                    shell.RenderPage(false); Pump(() => false,200);
                    Func<string,RadioButton> choice = key => Logical(shell.stage).OfType<RadioButton>().FirstOrDefault(c => (c.Content as string) == shell.T(key));
                    need(choice("updateChannel.stable") != null && choice("updateChannel.rc") != null && choice("updateChannel.rc").IsChecked == true,"Updates page offers Stable and RC channels, with RC selected for the RC build");
                    shell.Close();
                }
                Product.VersionForTests = UpdateFeedChecks.Stable;
                string stableUpdates = Path.Combine(root,"shell-updates-stable"), stableHome = Directory.CreateDirectory(Path.Combine(root,"shell-home-stable")).FullName;
                Updater.RootForTests = stableUpdates;
                var stableRelease = UpdateFeedChecks.Make(new UpdateFeedChecks.Published { Version = UpdateFeedChecks.Stable, Channel = "stable", Files = UpdateFeedChecks.Tree(UpdateFeedChecks.Stable,true) });
                using (var server = UpdateFeedChecks.Serve(stableRelease,"stable")) {
                    Environment.SetEnvironmentVariable(UpdateSource.Variable,server.Prefix + "feed/stable/latest.json");
                    var shell = ShellIn(stableHome,new Preferences { onboarded = true, language = "en", updateChecks = true, updateDownload = true });
                    shell.RaiseEvent(new RoutedEventArgs(FrameworkElement.LoadedEvent));
                    Pump(() => shell.feedResult != null && !shell.feedRunning,30000);
                    need(shell.feedResult != null && shell.feedResult.Outcome == UpdateFeed.Current && shell.feedResult.Version == null,
                        "a stable 0.3.0 build sees the signed stable 0.3.0 feed as current (" + (shell.feedResult == null ? "none" : shell.feedResult.Outcome + ": " + shell.feedResult.Line) + ")");
                    need(server.Seen.Count == 1 && server.Seen[0].Path == "/feed/stable/latest.json" && server.Seen[0].Agent == "Indica/0.3.0",
                        "stable build defaults to the stable channel and asks only its feed (" + String.Join(", ",server.Seen.Select(s => s.Path + " " + s.Agent)) + ")");
                    need(IndicaUpdate.DefaultChannel(Product.Version) == "stable" && UpdateFeed.ChannelFor(Product.Version,shell.prefs) == "stable","stable 0.3.0 selects the stable channel by default");
                    shell.page = "settings"; shell.section = "updates"; shell.current = null;
                    shell.RenderPage(false); Pump(() => false,200);
                    Func<string,RadioButton> stableChoice = key => Logical(shell.stage).OfType<RadioButton>().FirstOrDefault(c => (c.Content as string) == shell.T(key));
                    need(stableChoice("updateChannel.stable") != null && stableChoice("updateChannel.stable").IsChecked == true && stableChoice("updateChannel.rc") != null && stableChoice("updateChannel.rc").IsChecked != true,
                        "Updates page selects Stable for a stable build");
                    shell.Close();
                }
            }
        } finally { Motion.Still = still; Product.VersionForTests = versionBefore; }
        Console.WriteLine("updateFeedShell: signed rc feed stages at start with 0.3.0 RC.2 shown, stable 0.3.0 defaults to the Stable channel and checks only the stable feed as current, helper only after the game closes, Stable/RC choices in every language");
    }
}
}
