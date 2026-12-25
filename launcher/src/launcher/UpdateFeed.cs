// Copyright (C) 2026 the Indica contributors.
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
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;

namespace Coroq {
internal sealed class UpdateSource {
    internal const string Variable = "COROQ_UPDATE_SOURCE";
    internal static bool TestRun;
    internal static string TestKeyPublicHex;
    readonly bool loopback;
    readonly Uri feed;
    readonly string fixedChannel;
    internal readonly bool Overridden;

    UpdateSource(bool loopback,Uri feed,string fixedChannel,bool overridden) {
        this.loopback = loopback; this.feed = feed; this.fixedChannel = fixedChannel; Overridden = overridden;
    }
    internal static bool ForTests { get { return TestRun || Product.TestHeadless; } }
    internal static UpdateSource Production() { return new UpdateSource(false,null,null,false); }

    internal static UpdateSource Parse(string text,bool overridden) {
        if (String.IsNullOrWhiteSpace(text) || text.Length > 512 || text != text.Trim()) return null;
        Uri url;
        if (!Uri.TryCreate(text,UriKind.Absolute,out url)) return null;
        if (url.UserInfo.Length > 0 || url.Query.Length > 0 || url.Fragment.Length > 0) return null;
        if (url.Scheme == Uri.UriSchemeHttps) {
            if (url.IsDefaultPort && text == IndicaUpdate.FeedUrl("stable")) return new UpdateSource(false,url,"stable",overridden);
            if (url.IsDefaultPort && text == IndicaUpdate.FeedUrl("rc")) return new UpdateSource(false,url,"rc",overridden);
            return null;
        }
        if (url.Scheme != Uri.UriSchemeHttp || url.Host != "127.0.0.1" || url.Port <= 0 || url.Port > 65535 || url.AbsolutePath.Length <= 1) return null;
        if (text.IndexOf('?') >= 0 || text.IndexOf('#') >= 0 || text.IndexOf('@') >= 0) return null;
        return new UpdateSource(true,url,null,overridden);
    }

    internal static UpdateSource Current {
        get {
            UpdateSource source = Production();
            string asked = Environment.GetEnvironmentVariable(Variable);
            if (!String.IsNullOrWhiteSpace(asked)) {
                source = Parse(asked,true);
                if (source == null) return null;
            }
            if (ForTests && !source.loopback) return null;
            if (source.loopback && !TestRun) return null;
            return source;
        }
    }

    internal bool Loopback { get { return loopback; } }
    internal bool AcceptsChannel(string channel) {
        if (!IndicaUpdate.IsChannel(channel)) return false;
        return fixedChannel == null || fixedChannel == channel;
    }
    internal Uri FeedUri(string channel) {
        if (!AcceptsChannel(channel)) return null;
        if (loopback) return feed;
        return new Uri(IndicaUpdate.FeedUrl(fixedChannel ?? channel));
    }
    internal string Text(string channel) {
        Uri url = FeedUri(channel);
        return url == null ? "(no Indica update feed for this channel)" : url.AbsoluteUri;
    }
    internal byte[] TestPublicKey() {
        string hex = TestRun && TestKeyPublicHex != null ? TestKeyPublicHex : IndicaUpdate.PublicKeyHex;
        byte[] key = IndicaUpdate.HexBytes(hex);
        if (key == null || key.Length != 32) throw new InvalidOperationException("update public key");
        return key;
    }
    internal bool IsLoopbackUrl(Uri url) {
        return loopback && url != null && url.IsAbsoluteUri && url.Scheme == Uri.UriSchemeHttp && url.Host == "127.0.0.1" &&
            url.Port == feed.Port && url.UserInfo.Length == 0 && url.Fragment.Length == 0;
    }
    internal bool AcceptsPayloadUrl(Uri url,string version) {
        if (url == null || !url.IsAbsoluteUri || url.UserInfo.Length > 0 || url.Fragment.Length > 0) return false;
        if (loopback) return IsLoopbackUrl(url) && String.IsNullOrEmpty(url.Query) && url.AbsolutePath.Length > 1;
        string expected = IndicaUpdate.PayloadUrl(version);
        if (expected == null) return false;
        return url.Scheme == Uri.UriSchemeHttps && url.IsDefaultPort && url.Host == "github.com" && String.Equals(url.AbsoluteUri,expected,StringComparison.Ordinal);
    }
    static bool IsGitHubAssetHost(Uri url) {
        if (url == null || !url.IsAbsoluteUri || url.Scheme != Uri.UriSchemeHttps || !url.IsDefaultPort || url.UserInfo.Length > 0 || url.Fragment.Length > 0) return false;
        string host = url.Host;
        if (host != "release-assets.githubusercontent.com" && host != "objects.githubusercontent.com") return false;
        if (url.AbsolutePath.Length <= 1 || url.AbsolutePath.Contains("..")) return false;
        return true;
    }
    internal bool AcceptsPayloadHop(Uri url,int hop,SignedFeed feed) {
        if (hop == 0) return AcceptsPayloadUrl(url,feed.Version);
        if (loopback) return hop <= 2 && IsLoopbackUrl(url) && String.IsNullOrEmpty(url.Query) && url.AbsolutePath.Length > 1;
        return hop == 1 && IsGitHubAssetHost(url);
    }
}

internal static class UpdateHttp {
    internal const int Hops = 2, PayloadHops = 1;
    internal static readonly TimeSpan LongestPause = TimeSpan.FromHours(12);
    internal sealed class Failure : Exception {
        internal readonly string Kind;
        internal readonly int Status;
        internal readonly DateTime Until;
        internal Failure(string kind,int status,string detail,DateTime until = default(DateTime)) : base(detail) { Kind = kind; Status = status; Until = until; }
    }
    sealed class Pause {
        internal string Place;
        internal int Status;
        internal DateTime Since, Until;
    }
    static readonly List<Pause> pauses = new List<Pause>();

    static bool Allowed(Uri url) {
        return url != null && url.IsAbsoluteUri && (url.Scheme == Uri.UriSchemeHttps || (url.Scheme == Uri.UriSchemeHttp && url.Host == "127.0.0.1"));
    }
    static HttpWebRequest Open(Uri url,int timeout,int stall) {
        if (!Allowed(url)) throw new Failure("place",0,url == null ? "no address" : url.Scheme);
        var now = DateTime.UtcNow;
        Pause asked;
        lock (pauses) asked = pauses.FirstOrDefault(p => p.Place == url.Authority && p.Since <= now && now < p.Until);
        if (asked != null) throw Refusal(asked.Status,asked.Until);
        var request = WebRequest.Create(url) as HttpWebRequest;
        if (request == null) throw new Failure("network",0,"not an HTTP request");
        request.Method = "GET";
        request.AllowAutoRedirect = false;
        request.Timeout = timeout;
        request.ReadWriteTimeout = stall;
        request.UserAgent = "Indica/" + Product.Version;
        request.Credentials = null;
        request.UseDefaultCredentials = false;
        request.PreAuthenticate = false;
        request.CookieContainer = null;
        request.AutomaticDecompression = DecompressionMethods.None;
        request.CachePolicy = new System.Net.Cache.RequestCachePolicy(System.Net.Cache.RequestCacheLevel.NoCacheNoStore);
        return request;
    }
    static Failure Refusal(int code,DateTime until) {
        return new Failure("status",code,"HTTP " + code.ToString(CultureInfo.InvariantCulture) + (until == default(DateTime) ? "" : ", not to be asked before " + until.ToString("u",CultureInfo.InvariantCulture)),until);
    }
    static Failure Refusal(HttpWebResponse response) {
        int code = (int)response.StatusCode;
        var now = DateTime.UtcNow;
        var asked = code == 429 || code == 503 ? PauseOf(response.Headers[HttpResponseHeader.RetryAfter],response.Headers[HttpResponseHeader.Date]) : TimeSpan.Zero;
        if (asked <= TimeSpan.Zero) return Refusal(code,default(DateTime));
        string place = response.ResponseUri.Authority;
        lock (pauses) {
            pauses.RemoveAll(p => p.Place == place || p.Until <= now);
            pauses.Add(new Pause { Place = place, Status = code, Since = now, Until = now + asked });
        }
        return Refusal(code,now + asked);
    }
    static bool Dated(string text,out DateTime at) {
        return DateTime.TryParseExact(text,"r",CultureInfo.InvariantCulture,DateTimeStyles.AssumeUniversal | DateTimeStyles.AdjustToUniversal,out at);
    }
    internal static TimeSpan PauseOf(string retryAfter,string date) {
        long seconds;
        if (!Int64.TryParse(retryAfter,NumberStyles.None,CultureInfo.InvariantCulture,out seconds)) {
            DateTime until, now;
            if (!Dated(retryAfter,out until)) return TimeSpan.Zero;
            seconds = (long)(until - (Dated(date,out now) ? now : DateTime.UtcNow)).TotalSeconds;
        }
        return TimeSpan.FromSeconds(Math.Max(0,Math.Min(seconds,(long)LongestPause.TotalSeconds)));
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
    static bool Redirect(int code) { return code == 301 || code == 302 || code == 303 || code == 307 || code == 308; }
    static int Chunk(Stream input,byte[] buffer) {
        try { return input.Read(buffer,0,buffer.Length); }
        catch (IOException e) { throw new Failure("network",0,e.GetType().Name); }
        catch (WebException e) { throw new Failure("network",0,e.Status.ToString()); }
        catch (ObjectDisposedException e) { throw new Failure("network",0,e.GetType().Name); }
    }

    // Feed: one GET of the exact allowlisted URL, no redirects, bounded body.
    internal static byte[] GetFeed(Uri url,int limit) {
        using (var response = Send(Open(url,15000,15000))) {
            int code = (int)response.StatusCode;
            var refusal = Redirect(code) ? new Failure("redirect",code,"redirect") : code == 304 ? new Failure("status",304,"not modified") : code != 200 ? Refusal(response) : null;
            if (refusal != null) throw refusal;
            if (response.ContentLength > limit) throw new Failure("size",code,response.ContentLength.ToString(CultureInfo.InvariantCulture) + " bytes");
            using (var input = response.GetResponseStream())
            using (var memory = new MemoryStream()) {
                var buffer = new byte[16384];
                for (int n; (n = Chunk(input,buffer)) > 0; ) {
                    if (memory.Length + n > limit) throw new Failure("size",code,"over " + limit.ToString(CultureInfo.InvariantCulture) + " bytes");
                    memory.Write(buffer,0,n);
                }
                return memory.ToArray();
            }
        }
    }

    internal static void Download(UpdateSource source,SignedFeed feed,string file,long most,Action<long,long> progress,Func<bool> stop) {
        if (feed.PayloadSize > most || feed.PayloadSize > IndicaUpdate.MaxPayloadBytes)
            throw new Failure("size",0,"the update payload is larger than this launcher accepts (" + feed.PayloadSize.ToString(CultureInfo.InvariantCulture) + " bytes)");
        string part = file + ".part";
        Files.NoLinks(part);
        try {
            if (File.Exists(part)) File.Delete(part);
            Uri url = feed.PayloadUrl;
            int hop = 0, redirects = 0;
            while (true) {
                if (!source.AcceptsPayloadHop(url,hop,feed)) throw new Failure("redirect",0,"the payload address is not allowed");
                var request = Open(url,30000,60000);
                using (var response = Send(request)) {
                    int code = (int)response.StatusCode;
                    if (Redirect(code)) {
                        string location = response.Headers[HttpResponseHeader.Location];
                        Uri next;
                        if (location == null || !Uri.TryCreate(url,location,out next)) throw new Failure("redirect",code,"redirect");
                        int limit = source.Loopback ? 2 : PayloadHops;
                        if (redirects >= limit || !source.AcceptsPayloadHop(next,hop + 1,feed)) throw new Failure("redirect",code,"redirect");
                        url = next; hop++; redirects++;
                        continue;
                    }
                    if (code != 200) throw Refusal(response);
                    long declared = response.ContentLength;
                    if (declared >= 0 && declared != feed.PayloadSize)
                        throw new Failure("size",code,declared.ToString(CultureInfo.InvariantCulture) + " bytes, the signed feed says " + feed.PayloadSize.ToString(CultureInfo.InvariantCulture));
                    long total = 0, last = 0;
                    var since = Stopwatch.StartNew();
                    using (var input = response.GetResponseStream())
                    using (var output = new FileStream(part,FileMode.Create,FileAccess.Write,FileShare.None)) {
                        var buffer = new byte[65536];
                        for (int n; (n = Chunk(input,buffer)) > 0; ) {
                            if (stop != null && stop()) throw new Failure("stopped",0,"stopped");
                            total += n;
                            if (total > feed.PayloadSize) throw new Failure("size",code,"over " + feed.PayloadSize.ToString(CultureInfo.InvariantCulture) + " bytes");
                            output.Write(buffer,0,n);
                            if (progress != null && (total == feed.PayloadSize || total - last >= (256 << 10) || since.ElapsedMilliseconds >= 250)) {
                                last = total; since.Restart();
                                progress(total,feed.PayloadSize);
                            }
                        }
                        output.Flush(true);
                    }
                    if (total != feed.PayloadSize) throw new Failure("short",code,total.ToString(CultureInfo.InvariantCulture) + " of " + feed.PayloadSize.ToString(CultureInfo.InvariantCulture) + " bytes");
                    if (progress != null && total != last) progress(total,feed.PayloadSize);
                    break;
                }
            }
            string sha = Updater.HashFile(part);
            if (!IndicaUpdate.IsLowerHex(sha,64) || !String.Equals(sha,feed.PayloadSha256,StringComparison.Ordinal))
                throw new Failure("hash",0,"the update payload does not match its signed SHA-256");
            if (File.Exists(file)) File.Delete(file);
            File.Move(part,file);
        } catch {
            Drop(part);
            throw;
        }
    }
    internal static void Drop(string file) { try { if (File.Exists(file)) File.Delete(file); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; } }
}

internal sealed class FeedResult {
    internal string Outcome, Version, Line, NotesLine, Cause;
    internal Exception Error;
    internal string Whole;
    internal long Have;
    internal bool Fresh, Notes;
    internal DateTime When, Until;
}

internal static class UpdateFeed {
    internal const string Switch = "COROQ_LAUNCHER_UPDATES";
    internal const string Off = "off", Unreachable = "unreachable", Current = "current", Staged = "staged", Refused = "refused", Unwritable = "unwritable",
        Skipped = "skipped", Absent = "absent", Busy = "busy", Available = "available", Stopped = "stopped";
    internal const string Offline = "offline", Slow = "slow", Insecure = "insecure", Login = "login", Hidden = "hidden", Crowded = "crowded", Server = "server", Answer = "answer", Undone = "undone", Left = "left", Held = "updateHeld";
    internal static readonly string[] Causes = { Offline,Slow,Insecure,Login,Hidden,Crowded,Server,Answer };
    internal const long MostPackage = 4L << 30;
    internal static readonly TimeSpan Every = TimeSpan.FromMinutes(10), Refocus = TimeSpan.FromMinutes(1), MissesApart = TimeSpan.FromMinutes(5);
    internal const int MostMisses = 6;
    internal static bool Enabled { get { return Product.Enabled(Switch); } }
    internal static string PackageName(string version) { return "Indica-" + version + "-update.zip"; }
    static int running;

    internal static string ChannelFor(string version,bool preview) { return IndicaUpdate.DefaultChannel(version); }
    internal static string ChannelFor(string version,Preferences prefs) {
        if (prefs != null && IndicaUpdate.IsChannel(prefs.updateChannel)) return prefs.updateChannel;
        return ChannelFor(version,false);
    }
    internal static bool Accepts(string channel,string release) { return IndicaUpdate.IsChannel(channel) && channel == release; }

    internal sealed class Options {
        internal UpdateSource Source;
        internal UpdateStore Store;
        internal string Current, Channel, Home;
        internal bool Manual, Preview;
        internal long Most = MostPackage;
        internal Action<string,long,long> Progress;
        internal Func<bool> Stop;
        internal Func<string,bool,bool> Fetch;
        internal Action<string> Downloaded;
    }

    static FeedResult Done(FeedResult r,string outcome,string version,string line,Exception error = null) {
        r.Outcome = outcome; r.Version = version; r.Line = line; r.Error = error;
        return r;
    }
    static FeedResult Failed(FeedResult r,UpdateHttp.Failure e,string version,string line) {
        r.Cause = CauseOf(e); r.Until = e.Until;
        return Done(r,Unreachable,version,line);
    }
    static string Why(UpdateHttp.Failure e) { return e.Kind == "status" ? e.Message : e.Kind + ", " + e.Message; }
    internal static string CauseOf(UpdateHttp.Failure e) {
        switch (e.Kind) {
            case "login": return Login;
            case "timeout": return Slow;
            case "network": return e.Message == "TrustFailure" || e.Message == "SecureChannelFailure" ? Insecure : Offline;
            case "short": return Offline;
            case "status":
                if (e.Status == 401 || e.Status == 403) return Login;
                if (e.Status == 404) return Hidden;
                if (e.Status == 407) return Offline;
                if (e.Status == 429 || e.Status == 503 || e.Until != default(DateTime)) return Crowded;
                return e.Status >= 500 ? Server : Answer;
            default: return Answer;
        }
    }
    static void Drop(string file) { UpdateHttp.Drop(file); }

    internal static FeedResult Check(Options o) {
        var result = new FeedResult { When = DateTime.UtcNow };
        if (!Enabled || o == null || o.Source == null || o.Store == null || ReleaseNumber.Parse(o.Current) == null) return Done(result,Off,null,"off");
        if (!IndicaUpdate.IsChannel(o.Channel)) return Done(result,Refused,result.Version,"refused: the update channel is not valid",new Problem("updateUntrusted"));
        if (Interlocked.CompareExchange(ref running,1,0) != 0) return Done(result,Busy,null,"a check is already running");
        try { return Run(o,result); }
        catch (Problem e) {
            if (e.Message == "updatesUnavailable") return Done(result,Off,null,"off (" + e.Message + ")");
            return Done(result,Refused,result.Version,"refused: " + e.Message + (e.Args.Length > 0 ? " (" + String.Join(", ",e.Args) + ")" : ""),e);
        }
        catch (Exception e) {
            if (!(e is IOException || e is UnauthorizedAccessException || e is InvalidDataException)) throw;
            return Done(result,Refused,result.Version,"could not be prepared (" + e.GetType().Name + ": " + Files.Reason(e) + ")",new Problem(e is InvalidDataException ? "updatePackage" : Held));
        }
        finally { Interlocked.Exchange(ref running,0); }
    }

    static FeedResult Run(Options o,FeedResult result) {
        var current = ReleaseNumber.Parse(o.Current);
        if (!o.Source.AcceptsChannel(o.Channel))
            return Done(result,Refused,null,"refused: the configured Indica update source is not the " + o.Channel + " feed",new Problem("updateUntrusted"));
        byte[] body;
        try { body = UpdateHttp.GetFeed(o.Source.FeedUri(o.Channel),IndicaUpdate.MaxFeedBytes); }
        catch (UpdateHttp.Failure e) {
            if (e.Kind == "redirect" || e.Kind == "place" || e.Kind == "size" || e.Kind == "login" || (e.Kind == "status" && e.Status == 304))
                return Done(result,Refused,null,"the Indica update feed was refused (" + Why(e) + ")",new Problem("updateUntrusted"));
            return Failed(result,e,null,"no Indica update feed reachable for " + o.Channel + " (" + Why(e) + ")");
        }
        SignedFeed feed;
        Problem problem;
        string why;
        if (!IndicaUpdate.Read(body,o.Source,o.Channel,out feed,out problem,out why))
            return Done(result,Refused,null,"refused: " + why,problem);
        if (!(feed.Number > current))
            return Done(result,Current,null,"up to date (Indica " + IndicaUpdate.Display(o.Current) + ", " + o.Channel + "; the signed feed offers Indica " + IndicaUpdate.Display(feed.Version) + ")");
        string version = feed.Version, tag = "v" + version, shown = IndicaUpdate.Display(version);
        result.Version = version;
        var known = o.Store.Load();
        if (known != null && known.tag == tag && known.state == "staged" && known.from == o.Current && o.Store.Ready(tag) != null)
            return Done(result,Staged,version,"Indica " + shown + " is downloaded and checked");
        if (known != null && (known.state == "applying" || known.state == "applied")) return Done(result,Skipped,version,"an update is being applied");
        string aside = known != null && known.tag == tag && known.reason != "damaged" && (known.state == "rolledback" || known.state == "reported") ? Undone :
            KeptVersion.Left(o.Store,o.Current) == version ? Left : null;
        if (VersionSwitch.Underway(o.Store)) return Done(result,Skipped,version,"a switch to a kept version is under way");
        try { o.Store.Replaceable(); }
        catch (Problem e) { return Done(result,Unwritable,version,"Indica " + shown + " is out, but the installation folder cannot be updated (" + String.Join(", ",e.Args) + ")",e); }
        if (!(o.Fetch == null ? o.Manual || aside == null : o.Fetch(version,aside != null))) {
            result.Cause = aside; result.Have = 0;
            return Done(result,Available,version,"Indica " + shown + (aside == Undone ? " was undone after it started" : aside == Left ? " was left for " + IndicaUpdate.Display(o.Current) : " is out") +
                "; its download waits for the player");
        }
        o.Store.Begin(tag);
        string downloads = Path.Combine(o.Store.Folder(tag),"download");
        Files.NoLinks(downloads);
        if (Directory.Exists(downloads)) Files.RemoveTree(downloads);
        Directory.CreateDirectory(downloads);
        string zip = Path.Combine(downloads,IndicaUpdate.PayloadAsset);
        try {
            UpdateHttp.Download(o.Source,feed,zip,Math.Min(o.Most,IndicaUpdate.MaxPayloadBytes),
                o.Progress == null ? (Action<long,long>)null : (got,size) => o.Progress(version,got,size),o.Stop);
        } catch (UpdateHttp.Failure e) {
            if (e.Kind == "stopped") return Done(result,Stopped,version,"the download of Indica " + shown + " was stopped; the next check starts it again");
            if (e.Kind == "hash" || e.Kind == "size" || e.Kind == "redirect" || e.Kind == "place")
                return Done(result,Refused,version,"the update payload of Indica " + shown + " was refused (" + Why(e) + ")",new Problem("updateUntrusted"));
            if (e.Kind == "status" && e.Status == 404)
                return Done(result,Absent,version,"Indica " + shown + " is announced in the signed feed without its payload on the release page");
            return Failed(result,e,version,"the update payload of Indica " + shown + " is not downloaded yet (" + Why(e) + "); the next check tries again");
        }
        if (o.Downloaded != null) o.Downloaded(zip);
        UpdateRecord record;
        try { record = Stage(o,feed,zip); }
        catch (UpdateHttp.Failure e) {
            if (e.Kind != "stopped") throw;
            result.Have = 0;
            return Done(result,Stopped,version,"Indica " + shown + " is downloaded, but its files were not all prepared; the next check goes on");
        } catch (Exception e) {
            if (!Diagnostics.Unavailable(e) && !(e is InvalidDataException)) throw;
            try { Files.RemoveTree(Path.Combine(o.Store.Folder(tag),"staged")); } catch (Exception kept) { if (!Diagnostics.Unavailable(kept)) throw; }
            Drop(zip);
            if (!(e is InvalidDataException || (e is Problem && e.Message == "updatePackage"))) throw;
            return Done(result,Refused,version,"the update payload of Indica " + shown + " is not an Indica update package",new Problem("updatePackage"));
        }
        try { Files.RemoveTree(downloads); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        result.Fresh = true;
        int count = record.removed.Count + Directory.GetFiles(record.staged,"*",SearchOption.AllDirectories).Length - 1;
        return Done(result,Staged,version,"Indica " + shown + " downloaded and checked (" + IndicaUpdate.PayloadAsset + "): " +
            count.ToString(CultureInfo.InvariantCulture) + " file(s) to change at the restart");
    }

    static UpdateRecord Stage(Options o,SignedFeed feed,string zip) {
        Action pause = () => { if (o.Stop != null && o.Stop()) throw new UpdateHttp.Failure("stopped",0,"stopped"); };
        string version = feed.Version, tag = "v" + version, folder = o.Store.Folder(tag), staged = Path.Combine(folder,"staged"), install = o.Store.Install;
        Files.NoLinks(staged);
        if (Directory.Exists(staged)) Files.RemoveTree(staged);
        Directory.CreateDirectory(staged);
        var manifest = new UpdateManifest { format = 1, product = UpdateManifest.Product, channel = feed.Channel, version = version, files = new List<UpdateFile>() };
        var fresh = new List<string>();
        using (var stream = File.OpenRead(zip))
        using (var archive = new ZipArchive(stream,ZipArchiveMode.Read)) {
            var entries = new Dictionary<string,ZipArchiveEntry>(Files.Names);
            long total = 0;
            foreach (var entry in archive.Entries) {
                if (entry.FullName.EndsWith("/",StringComparison.Ordinal)) continue;
                if (!UpdateManifest.SafePath(entry.FullName) || entries.ContainsKey(entry.FullName) || entries.Count >= UpdateManifest.MostFiles ||
                    entry.Length < 0 || entry.Length > UpdateManifest.MostFile) throw new Problem("updatePackage");
                entries[entry.FullName] = entry;
                total += entry.Length;
            }
            ZipArchiveEntry inventory;
            if (total > UpdateManifest.MostTotal || !entries.TryGetValue(UpdateManifest.FileList,out inventory) || inventory.FullName != UpdateManifest.FileList)
                throw new Problem("updatePackage");
            var listed = Listed(inventory);
            if (listed == null || listed.Count != entries.Count || !listed.All(entries.ContainsKey)) throw new Problem("updatePackage");
            var names = entries.Keys.OrderBy(n => n,StringComparer.Ordinal).ToList();
            var same = new Dictionary<string,UpdateFile>(Files.Names);
            foreach (string name in names) {
                ZipArchiveEntry entry;
                var have = new FileInfo(Path.Combine(install,UpdateManifest.Local(name)));
                if (!have.Exists || !entries.TryGetValue(name,out entry) || have.Length != entry.Length) continue;
                pause();
                string mine = Updater.HashFile(have.FullName);
                if (Copy(entry,null) == mine) same[name] = new UpdateFile { path = name, size = have.Length, sha256 = mine };
            }
            long bytes = names.Where(n => !same.ContainsKey(n)).Sum(n => entries[n].Length);
            Updater.Room(staged,bytes);
            foreach (string name in names) {
                UpdateFile file;
                if (!same.TryGetValue(name,out file)) {
                    pause();
                    string target = Path.Combine(staged,UpdateManifest.Local(name));
                    Directory.CreateDirectory(Path.GetDirectoryName(target));
                    file = new UpdateFile { path = name, size = entries[name].Length };
                    try { file.sha256 = Copy(entries[name],target); }
                    catch (IOException e) { if (!Files.DiskFull(e)) throw; throw Updater.NoRoom(staged,bytes + FormerFolders.Margin); }
                    fresh.Add(UpdateManifest.Local(name));
                }
                manifest.files.Add(file);
            }
        }
        if (!manifest.Valid()) throw new Problem("updatePackage");
        foreach (string program in Updater.Programs) {
            string mine = Path.Combine(install,program), theirs = Path.Combine(staged,program);
            if (!File.Exists(mine) || !File.Exists(theirs)) continue;
            string signer = Updater.Signer(mine);
            if (signer != null && signer != Updater.Signer(theirs)) throw new Problem("updatePackage");
        }
        Files.WriteAtomic(Path.Combine(folder,KeptVersion.StagedName),Files.Json.Serialize(manifest));
        string taken = fresh.FirstOrDefault(f => !File.Exists(Path.Combine(staged,f)));
        if (taken != null) throw new FileNotFoundException(taken + " was taken away once unpacked");
        var kept = new HashSet<string>(manifest.files.Select(f => UpdateManifest.Local(f.path)),Files.Names);
        var record = new UpdateRecord { tag = tag, from = o.Current, install = install, staged = staged, backup = UpdateStore.Backup(install,o.Current), state = "staged",
            replaced = fresh.Where(f => File.Exists(Path.Combine(install,f))).ToList(), added = fresh.Where(f => !File.Exists(Path.Combine(install,f))).ToList(),
            removed = Updater.Shipped(install).Where(x => !kept.Contains(x) && !Files.Names.Equals(x,ProductNames.Setup) && File.Exists(Path.Combine(install,x))).ToList() };
        o.Store.Publish(record);
        return record;
    }
    static HashSet<string> Listed(ZipArchiveEntry inventory) {
        if (inventory.Length > (1 << 20)) return null;
        string text;
        using (var input = inventory.Open())
        using (var memory = new MemoryStream()) {
            var buffer = new byte[16384];
            for (int n; (n = input.Read(buffer,0,buffer.Length)) > 0; ) {
                if (memory.Length + n > inventory.Length) return null;
                memory.Write(buffer,0,n);
            }
            try { text = new UTF8Encoding(false,true).GetString(memory.ToArray()).TrimStart('\uFEFF'); }
            catch (DecoderFallbackException) { return null; }
        }
        object files;
        try {
            var doc = Files.Json.DeserializeObject(text) as IDictionary<string,object>;
            if (doc == null || !doc.TryGetValue("files",out files) || !(files is IList)) return null;
        } catch (Exception e) { if (e is ArgumentException || e is InvalidOperationException) return null; throw; }
        var names = new HashSet<string>(Files.Names);
        foreach (var item in (IList)files) {
            var name = item as string;
            if (name == null || !UpdateManifest.SafePath(name) || !names.Add(name)) return null;
        }
        return names;
    }
    internal static string Copy(ZipArchiveEntry entry,string target) {
        using (var input = entry.Open())
        using (var output = target == null ? Stream.Null : new FileStream(target,FileMode.CreateNew,FileAccess.Write,FileShare.None))
        using (var sha = System.Security.Cryptography.SHA256.Create()) {
            var buffer = new byte[65536];
            long total = 0;
            for (int n; (n = input.Read(buffer,0,buffer.Length)) > 0; ) {
                total += n;
                if (total > entry.Length) throw new Problem("updatePackage");
                sha.TransformBlock(buffer,0,n,null,0);
                output.Write(buffer,0,n);
            }
            sha.TransformFinalBlock(buffer,0,0);
            if (total != entry.Length) throw new Problem("updatePackage");
            return BitConverter.ToString(sha.Hash).Replace("-","").ToLowerInvariant();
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
        var start = new ProcessStartInfo(helper,"--apply-update \"" + store.Install + "\" " + Process.GetCurrentProcess().Id.ToString(CultureInfo.InvariantCulture) + " " + tag) {
            UseShellExecute = false, CreateNoWindow = true, WorkingDirectory = store.Helper };
        start.EnvironmentVariables.Remove("COROQ_UPDATE_TEST");
        Product.Isolate(start);
        Process.Start(start).Dispose();
    }
}
}
