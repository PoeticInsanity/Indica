// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Net;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;

namespace Coroq {
internal sealed class UpdateSource {
    internal const string Default = "https://git.gtahub.st/InternalEXE/coroq";
    internal const string Variable = "COROQ_UPDATE_SOURCE";
    static readonly Regex Part = new Regex(@"\A[A-Za-z0-9][A-Za-z0-9._-]{0,99}\z");
    internal readonly Uri Root;
    internal readonly string Owner, Repo, Text;
    internal readonly bool Overridden;
    UpdateSource(Uri root,string owner,string repo,bool overridden) {
        Root = root; Owner = owner; Repo = repo; Overridden = overridden;
        Text = root.GetLeftPart(UriPartial.Authority) + "/" + owner + "/" + repo;
    }

    internal static bool TestRun;
    internal static bool ForTests { get { return TestRun || Product.TestHeadless; } }

    internal static UpdateSource Parse(string text,bool overridden) {
        if (String.IsNullOrWhiteSpace(text) || text.Length > 300) return null;
        Uri url;
        if (!Uri.TryCreate(text.Trim(),UriKind.Absolute,out url)) return null;
        bool secure = url.Scheme == Uri.UriSchemeHttps, local = url.Scheme == Uri.UriSchemeHttp && url.IsLoopback;
        if (!(secure || local) || url.UserInfo.Length > 0 || url.Query.Length > 0 || url.Fragment.Length > 0) return null;
        if (url.HostNameType != UriHostNameType.Dns && url.HostNameType != UriHostNameType.IPv4 && url.HostNameType != UriHostNameType.IPv6) return null;
        var parts = url.AbsolutePath.Trim('/').Split('/');
        if (parts.Length != 2 || !parts.All(p => Part.IsMatch(p))) return null;
        return new UpdateSource(new Uri(url.GetLeftPart(UriPartial.Authority) + "/"),parts[0],parts[1],overridden);
    }

    internal static UpdateSource Current {
        get {
            string asked = Environment.GetEnvironmentVariable(Variable);
            if (!String.IsNullOrWhiteSpace(asked)) {
                var mine = Parse(asked,true);
                return mine == null || (ForTests && !mine.Root.IsLoopback) ? null : mine;
            }
            return ForTests ? null : Parse(Default,false);
        }
    }

    internal Uri Releases(bool latest) {
        return new Uri(Root,"api/v1/repos/" + Owner + "/" + Repo + (latest ? "/releases/latest" : "/releases?draft=false&limit=20"));
    }
    internal bool SameOrigin(Uri url) {
        return url != null && url.IsAbsoluteUri && url.Scheme == Root.Scheme && String.Equals(url.Host,Root.Host,StringComparison.OrdinalIgnoreCase) &&
            url.Port == Root.Port && url.UserInfo.Length == 0 && url.Fragment.Length == 0;
    }
    internal bool Api(Uri url) {
        return SameOrigin(url) && url.AbsolutePath.StartsWith("/api/v1/repos/" + Owner + "/" + Repo + "/releases",StringComparison.OrdinalIgnoreCase);
    }
    internal bool Asset(Uri url) {
        if (!SameOrigin(url)) return false;
        string path = url.AbsolutePath, repo = "/" + Owner + "/" + Repo + "/";
        return path.StartsWith(repo + "releases/download/",StringComparison.OrdinalIgnoreCase) || path.StartsWith(repo + "raw/",StringComparison.OrdinalIgnoreCase) ||
            path.StartsWith("/attachments/",StringComparison.OrdinalIgnoreCase) || path.StartsWith("/api/v1/repos" + repo + "releases/",StringComparison.OrdinalIgnoreCase);
    }
    internal bool Redirect(Uri url) { return SameOrigin(url); }
}

internal static class UpdateHttp {
    internal const int Hops = 5;
    internal sealed class Failure : Exception {
        internal readonly string Kind;
        internal readonly int Status;
        internal Failure(string kind,int status,string detail) : base(detail) { Kind = kind; Status = status; }
    }
    internal sealed class Reply {
        internal int Status;
        internal byte[] Body;
        internal string Tag, Modified;
    }

    static HttpWebRequest Open(Uri url,int timeout,int stall) {
        if (url.Scheme != Uri.UriSchemeHttps && !(url.Scheme == Uri.UriSchemeHttp && url.IsLoopback)) throw new Failure("place",0,url.Scheme);
        var request = WebRequest.Create(url) as HttpWebRequest;
        if (request == null) throw new Failure("network",0,"not an HTTP request");
        request.Method = "GET";
        request.AllowAutoRedirect = false;
        request.Timeout = timeout;
        request.ReadWriteTimeout = stall;
        request.UserAgent = ProductNames.Product + "/" + Product.Version;
        request.Credentials = null;
        request.UseDefaultCredentials = false;
        request.PreAuthenticate = false;
        request.CookieContainer = null;
        request.AutomaticDecompression = DecompressionMethods.None;
        request.CachePolicy = new System.Net.Cache.RequestCachePolicy(System.Net.Cache.RequestCacheLevel.NoCacheNoStore);
        return request;
    }
    static HttpWebResponse Send(HttpWebRequest request) {
        try { return (HttpWebResponse)request.GetResponse(); }
        catch (WebException e) {
            var response = e.Response as HttpWebResponse;
            if (response != null) return response;
            throw new Failure(e.Status == WebExceptionStatus.Timeout ? "timeout" : "network",0,e.Status.ToString());
        }
        catch (InvalidOperationException e) { throw new Failure("network",0,e.GetType().Name); }
        catch (NotSupportedException e) { throw new Failure("network",0,e.GetType().Name); }
        catch (IOException e) { throw new Failure("network",0,e.GetType().Name); }
    }
    static HttpWebResponse Follow(Uri url,Func<Uri,bool> allowed,Func<Uri,bool> redirect,int timeout,int stall,Action<HttpWebRequest> setup) {
        for (int hop = 0; ; hop++) {
            if (!(hop == 0 ? allowed(url) : redirect(url) && allowed(url))) throw new Failure("place",0,url.GetLeftPart(UriPartial.Authority));
            var request = Open(url,timeout,stall);
            if (setup != null) setup(request);
            var response = Send(request);
            int code = (int)response.StatusCode;
            if (code != 301 && code != 302 && code != 303 && code != 307 && code != 308) return response;
            string location = response.Headers[HttpResponseHeader.Location];
            response.Close();
            Uri next;
            if (hop >= Hops || location == null || !Uri.TryCreate(url,location,out next)) throw new Failure("redirect",code,"redirect");
            url = next;
        }
    }
    static int Chunk(Stream input,byte[] buffer) {
        try { return input.Read(buffer,0,buffer.Length); }
        catch (IOException e) { throw new Failure("network",0,e.GetType().Name); }
        catch (WebException e) { throw new Failure("network",0,e.Status.ToString()); }
        catch (ObjectDisposedException e) { throw new Failure("network",0,e.GetType().Name); }
    }

    internal static Reply Get(Uri url,int limit,string tag,string modified,Func<Uri,bool> allowed,Func<Uri,bool> redirect) {
        using (var response = Follow(url,allowed,redirect,15000,15000,request => {
            request.Accept = "application/json";
            if (!String.IsNullOrEmpty(tag)) request.Headers[HttpRequestHeader.IfNoneMatch] = tag;
            DateTime since;
            if (!String.IsNullOrEmpty(modified) && DateTime.TryParse(modified,CultureInfo.InvariantCulture,DateTimeStyles.AdjustToUniversal | DateTimeStyles.AssumeUniversal,out since))
                request.IfModifiedSince = since;
        })) {
            int code = (int)response.StatusCode;
            var reply = new Reply { Status = code, Tag = response.Headers[HttpResponseHeader.ETag], Modified = response.Headers[HttpResponseHeader.LastModified] };
            if (code == 304) return reply;
            if (code != 200) throw new Failure("status",code,"HTTP " + code.ToString(CultureInfo.InvariantCulture));
            if (response.ContentLength > limit) throw new Failure("size",code,response.ContentLength.ToString(CultureInfo.InvariantCulture) + " bytes");
            using (var input = response.GetResponseStream())
            using (var memory = new MemoryStream()) {
                var buffer = new byte[16384];
                for (int n; (n = Chunk(input,buffer)) > 0; ) {
                    if (memory.Length + n > limit) throw new Failure("size",code,"over " + limit.ToString(CultureInfo.InvariantCulture) + " bytes");
                    memory.Write(buffer,0,n);
                }
                reply.Body = memory.ToArray();
            }
            return reply;
        }
    }

    static bool Range(string header,out long start,out long total) {
        start = total = -1;
        var m = header == null ? null : Regex.Match(header,@"\Abytes ([0-9]{1,19})-([0-9]{1,19})/([0-9]{1,19}|\*)\z");
        if (m == null || !m.Success || !Int64.TryParse(m.Groups[1].Value,NumberStyles.None,CultureInfo.InvariantCulture,out start)) return false;
        if (m.Groups[3].Value != "*" && !Int64.TryParse(m.Groups[3].Value,NumberStyles.None,CultureInfo.InvariantCulture,out total)) return false;
        return true;
    }

    internal static bool Resumed;
    internal static void Download(Uri url,string file,long size,Func<Uri,bool> allowed,Func<Uri,bool> redirect,Action<long> progress,Func<bool> stop) {
        string part = file + ".part";
        Files.NoLinks(part);
        long have = File.Exists(part) ? new FileInfo(part).Length : 0;
        if (have > size) { File.Delete(part); have = 0; }
        Resumed = false;
        for (int attempt = 0; have < size; attempt++) {
            long from = have;
            using (var response = Follow(url,allowed,redirect,30000,60000,request => { if (from > 0) request.AddRange(from); })) {
                int code = (int)response.StatusCode;
                if (code == 416 && from > 0 && attempt == 0) { File.Delete(part); have = 0; continue; }
                bool partial = code == 206 && from > 0;
                if (code != 200 && !partial) throw new Failure("status",code,"HTTP " + code.ToString(CultureInfo.InvariantCulture));
                if (partial) {
                    long start, total;
                    if (!Range(response.Headers[HttpResponseHeader.ContentRange],out start,out total) || start != from) throw new Failure("network",code,"range");
                    if (total > size) throw new Failure("size",code,total.ToString(CultureInfo.InvariantCulture) + " bytes");
                    if (total >= 0 && total != size) throw new Failure("short",code,total.ToString(CultureInfo.InvariantCulture) + " bytes");
                    Resumed = true;
                } else from = 0;
                long expected = size - from;
                if (response.ContentLength > expected) throw new Failure("size",code,(from + response.ContentLength).ToString(CultureInfo.InvariantCulture) + " bytes");
                using (var input = response.GetResponseStream())
                using (var output = new FileStream(part,partial ? FileMode.Append : FileMode.Create,FileAccess.Write,FileShare.None)) {
                    var buffer = new byte[65536];
                    long written = 0;
                    for (int n; (n = Chunk(input,buffer)) > 0; ) {
                        if (stop != null && stop()) throw new Failure("stopped",code,"stopped");
                        if (written + n > expected) throw new Failure("size",code,"over " + size.ToString(CultureInfo.InvariantCulture) + " bytes");
                        output.Write(buffer,0,n);
                        written += n;
                        if (progress != null) progress(from + written);
                    }
                }
                have = new FileInfo(part).Length;
                if (have < size) throw new Failure("short",code,have.ToString(CultureInfo.InvariantCulture) + " of " + size.ToString(CultureInfo.InvariantCulture) + " bytes");
            }
        }
        if (File.Exists(file)) File.Delete(file);
        File.Move(part,file);
    }
}

internal sealed class FeedAsset {
    internal string Name, Url, Type;
    internal long Size;
}

internal sealed class FeedRelease {
    internal string Tag;
    internal bool Pre, Draft;
    internal readonly List<FeedAsset> Assets = new List<FeedAsset>();
    internal ReleaseNumber Number { get { return Release.Number(Tag); } }
    internal string Version { get { var n = Number; return n == null ? null : n.ToString(); } }
    internal string Channel {
        get {
            var n = Number;
            if (n == null || n.ToString() != Tag.Substring(1)) return null;
            if (!Pre) return n.Pre == null ? "stable" : null;
            return n.Pre != null ? "testers" : "beta";
        }
    }
    internal FeedAsset Asset(string name) {
        var found = Assets.Where(a => a.Name == name).ToList();
        return found.Count == 1 ? found[0] : null;
    }

    internal const int MostReleases = 50, MostAssets = 64;
    static string Word(IDictionary<string,object> d,string key) { object v; return d.TryGetValue(key,out v) ? v as string : null; }
    static bool Flag(IDictionary<string,object> d,string key) { object v; return d.TryGetValue(key,out v) && v is bool && (bool)v; }
    static long Number64(IDictionary<string,object> d,string key) {
        object v;
        if (!d.TryGetValue(key,out v) || v == null) return 0;
        try { return v is string ? 0 : Convert.ToInt64(v,CultureInfo.InvariantCulture); }
        catch (Exception e) { if (e is FormatException || e is InvalidCastException || e is OverflowException) return 0; throw; }
    }
    internal static List<FeedRelease> Parse(byte[] body) {
        var text = new UTF8Encoding(false,true).GetString(body);
        object doc = Files.Json.DeserializeObject(text);
        var items = doc is IDictionary<string,object> ? new List<object> { doc } : doc is IList ? ((IList)doc).Cast<object>().ToList() : null;
        if (items == null) throw new InvalidOperationException("not a release");
        var found = new List<FeedRelease>();
        foreach (var item in items.Take(MostReleases)) {
            var d = item as IDictionary<string,object>;
            if (d == null) continue;
            var release = new FeedRelease { Tag = Word(d,"tag_name"), Pre = Flag(d,"prerelease"), Draft = Flag(d,"draft") };
            if (release.Tag == null) continue;
            object assets;
            if (d.TryGetValue("assets",out assets) && assets is IList)
                foreach (var a in ((IList)assets).Cast<object>().Take(MostAssets)) {
                    var ad = a as IDictionary<string,object>;
                    if (ad == null || Word(ad,"name") == null || Word(ad,"browser_download_url") == null) continue;
                    release.Assets.Add(new FeedAsset { Name = Word(ad,"name"), Url = Word(ad,"browser_download_url"), Type = Word(ad,"type"), Size = Number64(ad,"size") });
                }
            found.Add(release);
        }
        return found;
    }
}

internal sealed class FeedState {
    public int format { get; set; }
    public string source { get; set; }
    public string channel { get; set; }
    public string launcher { get; set; }
    public string etag { get; set; }
    public string modified { get; set; }
    public string outcome { get; set; }
    public string when { get; set; }
    internal const string FileName = "feed.json";
    internal static string PathIn(UpdateStore store) { return Path.Combine(store.Root,FileName); }
    internal static FeedState Load(UpdateStore store) {
        try {
            string text = Files.ReadOptional(PathIn(store),65536);
            var s = text == null ? null : Files.Json.Deserialize<FeedState>(text);
            return s != null && s.format == 1 ? s : null;
        } catch (Exception e) {
            if (Diagnostics.Unavailable(e) || e is ArgumentException || e is InvalidOperationException || e is InvalidDataException) return null;
            throw;
        }
    }
    internal void Save(UpdateStore store) {
        try { Files.WriteAtomic(PathIn(store),Files.Json.Serialize(this)); }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
    }
}

internal sealed class FeedResult {
    internal string Outcome, Version, Line;
    internal Exception Error;
    internal bool Fresh;
    internal DateTime When;
}

internal static class UpdateFeed {
    internal const string Switch = "COROQ_LAUNCHER_UPDATES", ManifestName = "coroq-update.json";
    internal const string Off = "off", Unreachable = "unreachable", Current = "current", Staged = "staged", Refused = "refused", Unwritable = "unwritable",
        Skipped = "skipped", Absent = "absent", Busy = "busy";
    internal const int ApiLimit = 1 << 20;
    internal static readonly TimeSpan Every = TimeSpan.FromMinutes(10), Refocus = TimeSpan.FromMinutes(1);
    internal static bool Enabled { get { return Product.Enabled(Switch); } }
    static int running;

    internal static string ChannelFor(string version,bool preview) {
        if (Product.Tester) return "testers";
        string word = Shell.ChannelOf(version);
        if (word == "testers") return "testers";
        return word == "beta" || preview ? "beta" : "stable";
    }
    internal static bool Accepts(string channel,string release) {
        if (release == null) return false;
        if (channel == "testers") return true;
        if (channel == "beta") return release != "testers";
        return release == "stable";
    }

    internal sealed class Options {
        internal UpdateSource Source;
        internal UpdateStore Store;
        internal string Current, Channel;
        internal bool Manual;
        internal Action<string,long,long> Progress;
        internal Func<bool> Stop;
    }

    static FeedResult Done(FeedResult r,string outcome,string version,string line,Exception error = null) {
        r.Outcome = outcome; r.Version = version; r.Line = line; r.Error = error;
        return r;
    }
    static string Why(UpdateHttp.Failure e) { return e.Kind == "status" ? e.Message : e.Kind + ", " + e.Message; }

    internal static FeedResult Check(Options o) {
        var result = new FeedResult { When = DateTime.UtcNow };
        if (!Enabled || o.Source == null || o.Store == null || ReleaseNumber.Parse(o.Current) == null) return Done(result,Off,null,"off");
        if (Interlocked.CompareExchange(ref running,1,0) != 0) return Done(result,Busy,null,"a check is already running");
        try { return Run(o,result); }
        catch (Problem e) {
            if (e.Message == "updatesUnavailable") return Done(result,Off,null,"off (" + e.Message + ")");
            return Done(result,Refused,result.Version,"refused: " + e.Message,e);
        }
        catch (Exception e) {
            if (!(e is IOException || e is UnauthorizedAccessException || e is InvalidDataException)) throw;
            return Done(result,Refused,result.Version,"could not be prepared (" + e.GetType().Name + ": " + Files.Reason(e) + ")",new Problem("updatePackage"));
        }
        finally { Interlocked.Exchange(ref running,0); }
    }

    static FeedResult Run(Options o,FeedResult result) {
        var current = ReleaseNumber.Parse(o.Current);
        var state = FeedState.Load(o.Store);
        bool same = !o.Manual && state != null && state.source == o.Source.Text && state.channel == o.Channel && state.launcher == o.Current && state.outcome == Current;
        UpdateHttp.Reply reply;
        try { reply = UpdateHttp.Get(o.Source.Releases(o.Channel == "stable"),ApiLimit,same ? state.etag : null,same ? state.modified : null,o.Source.Api,o.Source.Redirect); }
        catch (UpdateHttp.Failure e) { return Done(result,Unreachable,null,"no update reachable at " + o.Source.Text + " (" + Why(e) + ")"); }
        if (reply.Status == 304) return Done(result,Current,null,"up to date (" + o.Current + ", " + o.Channel + ", not modified)");
        List<FeedRelease> releases;
        try { releases = FeedRelease.Parse(reply.Body); }
        catch (Exception e) {
            if (!(e is ArgumentException || e is InvalidOperationException || e is DecoderFallbackException)) throw;
            return Done(result,Unreachable,null,"the answer of " + o.Source.Text + " is not a release list");
        }
        var best = releases.Where(r => !r.Draft && Accepts(o.Channel,r.Channel) && r.Number > current).OrderByDescending(r => r.Number).FirstOrDefault();
        if (best == null) {
            Remember(o,reply,Current);
            return Done(result,Current,null,"up to date (" + o.Current + ", " + o.Channel + ")");
        }
        string version = best.Version, tag = "v" + version;
        result.Version = version;
        var known = o.Store.Load();
        if (known != null && known.tag == tag && known.state == "staged" && o.Store.Ready(tag) != null) return Done(result,Staged,version,"Coroq " + version + " is downloaded and checked");
        if (known != null && (known.state == "applying" || known.state == "applied")) return Done(result,Skipped,version,"an update is being applied");
        if (known != null && known.tag == tag && !o.Manual && (known.state == "rolledback" || known.state == "reported"))
            return Done(result,Skipped,version,"Coroq " + version + " was undone after it started; it is downloaded again only from Check now");
        if (VersionSwitch.Underway(o.Store)) return Done(result,Skipped,version,"a switch to a kept version is under way");
        try { Files.Probe(o.Store.Install,"updateFolderUnwritable"); }
        catch (Problem e) { return Done(result,Unwritable,version,"Coroq " + version + " is out, but the installation folder is not writable",e); }

        var signed = best.Asset(ManifestName);
        if (signed == null) return Done(result,Absent,version,"Coroq " + version + " is published without " + ManifestName);
        Uri at;
        if (!Uri.TryCreate(signed.Url,UriKind.Absolute,out at) || !o.Source.Asset(at))
            return Done(result,Refused,version,"the update information of Coroq " + version + " is not on " + o.Source.Text,new Problem("updateUntrusted"));
        if (signed.Size > UpdateManifest.MaxText) return Done(result,Refused,version,"the update information of Coroq " + version + " is too large",new Problem("updateUntrusted"));
        string text;
        try { text = new UTF8Encoding(false,true).GetString(UpdateHttp.Get(at,UpdateManifest.MaxText,null,null,o.Source.Asset,o.Source.Redirect).Body); }
        catch (UpdateHttp.Failure e) {
            if (e.Kind == "size" || e.Kind == "place" || e.Kind == "redirect")
                return Done(result,Refused,version,"the update information of Coroq " + version + " was refused (" + Why(e) + ")",new Problem("updateUntrusted"));
            return Done(result,Unreachable,version,"the update information of Coroq " + version + " is not reachable (" + Why(e) + ")");
        }
        catch (DecoderFallbackException) { return Done(result,Refused,version,"the update information of Coroq " + version + " is not text",new Problem("updateUntrusted")); }
        UpdateManifest m;
        try { m = UpdateManifest.OpenOnline(text,version); }
        catch (Problem e) { return Done(result,Refused,version,"the update information of Coroq " + version + " does not carry valid k1 and pq1 signatures",e); }
        if (m.channel != best.Channel)
            return Done(result,Refused,version,"Coroq " + version + " is signed for the " + m.channel + " channel, published as " + best.Channel,new Problem("updateUntrusted"));
        if (Expired(m,DateTime.UtcNow)) return Done(result,Refused,version,"the update information of Coroq " + version + " has expired",new Problem("updateUntrusted"));
        if (m.minimum_launcher != null && Release.Number("v" + m.minimum_launcher) > current)
            return Done(result,Absent,version,"Coroq " + version + " installs over " + m.minimum_launcher + " or later only");
        if (!InRollout(o.Store,m)) {
            Remember(o,reply,Current);
            return Done(result,Current,null,"Coroq " + version + " is offered to " + m.rollout.ToString(CultureInfo.InvariantCulture) + " % of installations; not this one yet");
        }
        if (m.package == null || m.installer != null || m.package.path.Contains("/"))
            return Done(result,Refused,version,"the update information of Coroq " + version + " names no package",new Problem("updatePackage"));
        var package = best.Asset(m.package.path);
        if (package == null) return Done(result,Absent,version,"Coroq " + version + " is published without " + m.package.path);
        Uri from;
        if (!Uri.TryCreate(package.Url,UriKind.Absolute,out from) || !o.Source.Asset(from))
            return Done(result,Refused,version,"the package of Coroq " + version + " is not on " + o.Source.Text,new Problem("updatePackage"));
        if (package.Size > m.package.size)
            return Done(result,Refused,version,"the package of Coroq " + version + " is larger than its signed size",new Problem("updatePackage"));

        o.Store.Begin(tag);
        string folder = o.Store.Folder(tag), downloads = Path.Combine(folder,"download");
        Files.NoLinks(downloads);
        Directory.CreateDirectory(downloads);
        string zip = Path.Combine(downloads,m.package.path);
        if (File.Exists(zip) && (new FileInfo(zip).Length != m.package.size || Updater.HashFile(zip) != m.package.sha256)) File.Delete(zip);
        if (!File.Exists(zip)) {
            try {
                UpdateHttp.Download(from,zip,m.package.size,o.Source.Asset,o.Source.Redirect,
                    o.Progress == null ? (Action<long>)null : got => o.Progress(version,got,m.package.size),o.Stop);
            } catch (UpdateHttp.Failure e) {
                if (e.Kind == "size" || e.Kind == "place" || e.Kind == "redirect") {
                    try { File.Delete(zip + ".part"); } catch (Exception again) { if (!Diagnostics.Unavailable(again)) throw; }
                    return Done(result,Refused,version,"the package of Coroq " + version + " was refused (" + Why(e) + ")",new Problem("updatePackage"));
                }
                return Done(result,Unreachable,version,"the package of Coroq " + version + " is not downloaded yet (" + Why(e) + "); the next check resumes it");
            }
        }
        if (new FileInfo(zip).Length != m.package.size || Updater.HashFile(zip) != m.package.sha256) {
            File.Delete(zip);
            return Done(result,Refused,version,"the package of Coroq " + version + " does not match its signed SHA-256",new Problem("updatePackage"));
        }
        var record = Stage(o.Store,m,text,zip,tag,o.Current);
        try { File.Delete(zip); Directory.Delete(downloads); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        result.Fresh = true;
        return Done(result,Staged,version,"Coroq " + version + " downloaded and checked: " + (record.removed.Count + Directory.GetFiles(record.staged,"*",SearchOption.AllDirectories).Length - 1).ToString(CultureInfo.InvariantCulture) + " file(s) to change at the restart");
    }

    static void Remember(Options o,UpdateHttp.Reply reply,string outcome) {
        new FeedState { format = 1, source = o.Source.Text, channel = o.Channel, launcher = o.Current, outcome = outcome, etag = reply.Tag, modified = reply.Modified,
            when = DateTime.UtcNow.ToString("o",CultureInfo.InvariantCulture) }.Save(o.Store);
    }
    internal static bool Expired(UpdateManifest m,DateTime now) {
        DateTime until;
        return m.expires != null && (!DateTime.TryParse(m.expires,CultureInfo.InvariantCulture,DateTimeStyles.AdjustToUniversal | DateTimeStyles.AssumeUniversal,out until) || until < now);
    }
    static bool InRollout(UpdateStore store,UpdateManifest m) {
        if (m.rollout >= 100) return true;
        using (var sha = SHA256.Create())
            return BitConverter.ToUInt32(sha.ComputeHash(Encoding.UTF8.GetBytes(store.Root.ToUpperInvariant() + "|" + m.version)),0) % 100 < (uint)m.rollout;
    }

    static UpdateRecord Stage(UpdateStore store,UpdateManifest m,string text,string zip,string tag,string current) {
        string folder = store.Folder(tag), staged = Path.Combine(folder,"staged"), install = store.Install;
        Files.NoLinks(staged);
        if (Directory.Exists(staged)) Files.RemoveTree(staged);
        Directory.CreateDirectory(staged);
        var listed = new HashSet<string>(Files.Names);
        using (var stream = File.OpenRead(zip))
        using (var archive = new ZipArchive(stream,ZipArchiveMode.Read)) {
            var entries = new Dictionary<string,ZipArchiveEntry>(StringComparer.Ordinal);
            foreach (var entry in archive.Entries) {
                if (entry.FullName.EndsWith("/",StringComparison.Ordinal)) continue;
                if (entries.ContainsKey(entry.FullName)) throw new Problem("updatePackage");
                entries[entry.FullName] = entry;
            }
            foreach (var f in m.files) {
                string local = UpdateManifest.Local(f.path);
                listed.Add(local);
                string have = Path.Combine(install,local);
                if (File.Exists(have) && new FileInfo(have).Length == f.size && Updater.HashFile(have) == f.sha256) continue;
                ZipArchiveEntry entry;
                if (!entries.TryGetValue(f.path,out entry) || entry.Length != f.size) throw new Problem("updatePackage");
                string target = Path.Combine(staged,local);
                Directory.CreateDirectory(Path.GetDirectoryName(target));
                Extract(entry,target,f);
            }
        }
        foreach (string program in Updater.Programs) {
            string mine = Path.Combine(install,program), theirs = Path.Combine(staged,program);
            if (!File.Exists(mine) || !File.Exists(theirs)) continue;
            string signer = Updater.Signer(mine);
            if (signer != null && signer != Updater.Signer(theirs)) throw new Problem("updatePackage");
        }
        Files.WriteAtomic(Path.Combine(folder,KeptVersion.StagedName),text);
        var record = new UpdateRecord { tag = tag, from = current, install = install, staged = staged, backup = Path.Combine(install,".coroq-backup-" + current), state = "staged",
            removed = Updater.Shipped(install).Where(x => !listed.Contains(x) && File.Exists(Path.Combine(install,x))).ToList() };
        store.Publish(record);
        return record;
    }
    static void Extract(ZipArchiveEntry entry,string target,UpdateFile f) {
        using (var input = entry.Open())
        using (var output = new FileStream(target,FileMode.CreateNew,FileAccess.Write,FileShare.None))
        using (var sha = SHA256.Create()) {
            var buffer = new byte[65536];
            long total = 0;
            for (int n; (n = input.Read(buffer,0,buffer.Length)) > 0; ) {
                total += n;
                if (total > f.size) throw new Problem("updatePackage");
                sha.TransformBlock(buffer,0,n,null,0);
                output.Write(buffer,0,n);
            }
            sha.TransformFinalBlock(buffer,0,0);
            if (total != f.size || BitConverter.ToString(sha.Hash).Replace("-","").ToLowerInvariant() != f.sha256) throw new Problem("updatePackage");
        }
    }

    internal static Func<UpdateStore,string,bool> HelperProbe;
    internal static void StartHelper(UpdateStore store,string tag) {
        if (store.Ready(tag) == null) throw new Problem("updatePackage");
        if (HelperProbe != null && HelperProbe(store,tag)) return;
        string helper = Path.Combine(store.Helper,ProductNames.Desktop);
        Files.NoLinks(store.Helper);
        Directory.CreateDirectory(store.Helper);
        File.Copy(Process.GetCurrentProcess().MainModule.FileName,helper,true);
        string pq = Path.Combine(Product.Base,"coroq_pq.dll");
        if (File.Exists(pq)) File.Copy(pq,Path.Combine(store.Helper,"coroq_pq.dll"),true);
        var start = new ProcessStartInfo(helper,"--apply-update \"" + store.Install + "\" " + Process.GetCurrentProcess().Id.ToString(CultureInfo.InvariantCulture) + " " + tag) {
            UseShellExecute = false, CreateNoWindow = true, WorkingDirectory = store.Helper };
        start.EnvironmentVariables.Remove("COROQ_UPDATE_TEST");
        Product.Isolate(start);
        Process.Start(start).Dispose();
    }
}
}
